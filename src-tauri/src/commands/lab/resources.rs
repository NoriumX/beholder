use super::now_ms;
use bh_device::{CommandRunner, RealRunner};
use serde_json::{json, Value};
use std::sync::{mpsc, Arc};
use std::time::Duration;

pub(super) fn late_percent(output: &str) -> Option<f64> {
    for field in ["Total frames rendered", "Janky frames"] {
        if output.lines().filter(|line| line.split_once(':').is_some_and(|(name, _)| name.trim() == field)).count() != 1 {
            return None;
        }
    }
    let frames = bh_agent::metrics::device::parse_frames(output.lines())?;
    (frames.total >= 30 && frames.late <= frames.total)
        .then(|| frames.late as f64 * 100.0 / frames.total as f64)
}

struct Sample {
    at: u64,
    process: (u32, u64),
    cpu_ms: f64,
    rss_bytes: u64,
}

fn parse(at: u64, output: &str) -> Option<Sample> {
    let mut lines = output.lines();
    let hz = lines.next()?.parse::<u32>().ok().filter(|n| *n > 0)?;
    let page = lines.next()?.parse::<u64>().ok().filter(|n| *n > 0)?;
    let (name, fields) = lines.next()?.rsplit_once(") ")?;
    let pid = name.split_once(" (")?.0.parse().ok()?;
    let fields: Vec<_> = fields.split_ascii_whitespace().collect();
    let number = |i: usize| fields.get(i)?.parse::<u64>().ok();
    let ticks = number(11)?.checked_add(number(12)?)?;
    Some(Sample {
        at,
        process: (pid, number(19)?),
        cpu_ms: ticks as f64 * 1000.0 / f64::from(hz),
        rss_bytes: number(21)?.checked_mul(page).filter(|n| *n > 0)?,
    })
}

pub(super) fn process_sample(output:&str)->Option<((u32,u64),u64)>{
    let sample=parse(now_ms(),output)?;
    Some((sample.process,sample.rss_bytes))
}

fn summarize(samples: impl Iterator<Item = Sample>, report: &Value) -> Option<Value> {
    let start = report["startedAt"].as_u64()?;
    let end = start.checked_add(report["durationMs"].as_u64()?)?;
    let mut samples = samples.filter(|s| (start..=end).contains(&s.at));
    let mut prev = samples.next()?;
    let mut peak = prev.rss_bytes;
    let (mut cpu, mut elapsed, mut count) = (0.0, 0, 1);
    for s in samples {
        if s.process == prev.process && s.cpu_ms >= prev.cpu_ms && s.at > prev.at {
            cpu += s.cpu_ms - prev.cpu_ms;
            elapsed += s.at - prev.at;
        }
        count += 1;
        peak = peak.max(s.rss_bytes);
        prev = s;
    }
    let percent = (elapsed > 0).then(|| (cpu * 1000.0 / elapsed as f64).round() / 10.0);
    Some(
        json!({"cpuPercent": percent, "peakRssBytes": peak, "samples": count, "observedMs": elapsed}),
    )
}

pub(super) struct Monitor {
    stop: mpsc::Sender<()>,
    samples: mpsc::Receiver<Sample>,
}

impl Monitor {
    pub(super) fn start(adb: &Arc<RealRunner>, serial: &str, app: &str) -> Option<Self> {
        bh_agent::lab::valid_app(app).ok()?;
        let command = format!(
            r#"p=$(pidof {app}); case "$p" in ""|*[!0-9]*) exit 1;; esac; getconf CLK_TCK && getconf PAGESIZE && cat /proc/$p/stat"#
        );
        let (stop, wait) = mpsc::channel();
        let (send, samples) = mpsc::channel();
        let adb = adb.clone();
        let serial = serial.to_owned();
        std::thread::Builder::new()
            .spawn(move || loop {
                let at = now_ms();
                if let Ok(out) = adb.run(&["-s", &serial, "shell", &command]) {
                    if let Some(sample) = out.success.then(|| parse(at, &out.stdout)).flatten() {
                        if send.send(sample).is_err() {
                            break;
                        }
                    }
                }
                if !matches!(
                    wait.recv_timeout(Duration::from_millis(250)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            })
            .ok()?;
        Some(Self { stop, samples })
    }

    pub(super) fn finish(self, report: &Value) -> Option<Value> {
        drop(self.stop);
        summarize(self.samples.try_iter(), report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_enough_frames_and_a_late_count() {
        assert_eq!(late_percent("Total frames rendered: 40\nJanky frames: 2"), Some(5.0));
        assert_eq!(late_percent("Total frames rendered: 29\nJanky frames: 0"), None);
        assert_eq!(late_percent("Total frames rendered: 40"), None);
        assert_eq!(late_percent("Total frames rendered: 40\nTotal frames rendered: 40\nJanky frames: 2"), None);
    }

    #[test]
    fn uses_device_units_and_only_counts_intervals_inside_one_process_and_run() {
        let read = |at, start, ticks, pages| {
            parse(at, &format!("250\n16384\n4 (with ) space) S 1 2 3 4 5 6 7 8 9 10 {ticks} 5 0 0 0 0 1 0 {start} 0 {pages}")).unwrap()
        };
        let report = json!({"startedAt": 100, "durationMs": 500});
        let samples = [
            read(50, 3, 0, 300),
            read(100, 3, 10, 50),
            read(300, 3, 35, 80),
            read(400, 4, 100, 70),
            read(600, 4, 150, 10),
            read(610, 4, 800, 100),
        ];
        assert_eq!(
            summarize(samples.into_iter(), &report).unwrap(),
            json!({
                "cpuPercent":75.0, "peakRssBytes":80*16384, "samples":4, "observedMs":400
            })
        );
        assert!(parse(0, "100\n4096\npermission denied").is_none());
        assert!(summarize(std::iter::empty(), &report).is_none());
        assert!(
            summarize(std::iter::once(read(120, 4, 1, 50)), &report).unwrap()["cpuPercent"]
                .is_null()
        );
    }
}
