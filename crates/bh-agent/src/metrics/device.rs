use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const LOG_FILTER: [&str; 6] = [
    "ActivityTaskManager:I",
    "ActivityManager:I",
    "AndroidRuntime:E",
    "DEBUG:F",
    "ReactNativeJS:E",
    "*:S",
];

pub const FOREGROUND: &str = "dumpsys activity activities | grep -m1 -E 'topResumedActivity|mResumedActivity'";

const TEXT_CAP: usize = 200;
const COLD_SLACK_MS: f64 = 3_000.0;

pub fn script(app: &str) -> String {
    format!(
        r#"a={app}; set -- $(pidof $a); p=$1
echo "@clock $(date +%s.%N)"
[ -n "$p" ] || exit 0
echo "@units $(getconf CLK_TCK) $(getconf PAGESIZE) $(nproc)"
echo @stat; cat /proc/$p/stat /proc/$p/task/*/stat 2>/dev/null
echo @memory; grep ^Pss: /proc/$p/smaps_rollup 2>/dev/null || run-as $a grep ^Pss: /proc/$p/smaps_rollup 2>/dev/null
echo @files; ls /proc/$p/fd 2>/dev/null | wc -l
echo @host; head -1 /proc/stat; grep -E '^Mem(Total|Available):' /proc/meminfo
echo @frames; dumpsys -t 3 gfxinfo $a 2>/dev/null | grep -E '^(Total frames rendered|Janky frames|HISTOGRAM):'
exit 0"#
    )
}

pub fn foreground_app(output: &str) -> Option<&str> {
    let (before, _) = output.split_once('/')?;
    before.rsplit(' ').next().filter(|app| app.contains('.'))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub at: f64,
    pub device_clock: f64,
    pub app: String,
    pub pid: u32,
    started: u64,
    cpu_ms: f64,
    threads: Vec<(u32, String, f64)>,
    memory: u64,
    exact: bool,
    files: Option<u32>,
    cores: u32,
    busy: u64,
    pub(super) total: u64,
    memory_total: u64,
    memory_available: u64,
    frames: Option<Frames>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frames {
    pub total: u64,
    pub late: u64,
    pub histogram: BTreeMap<u32, u64>,
}

pub fn device_clock(output: &str) -> Option<f64> {
    let stamp = output.lines().find_map(|l| l.strip_prefix("@clock "))?;
    let (seconds, fraction) = stamp.trim().split_once('.').unwrap_or((stamp.trim(), "0"));
    let fraction = format!("0.{fraction}").parse::<f64>().unwrap_or(0.0);
    Some((seconds.parse::<f64>().ok()? + fraction) * 1000.0)
}

fn thread_line(line: &str) -> Option<(u32, &str, Vec<&str>)> {
    let (tid, rest) = line.split_once(" (")?;
    let (name, fields) = rest.rsplit_once(") ")?;
    Some((tid.trim().parse().ok()?, name, fields.split_ascii_whitespace().collect()))
}

pub fn parse(at: f64, app: &str, output: &str) -> Option<Reading> {
    let device_clock = device_clock(output)?;
    let mut sections: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut section = "";
    for line in output.lines() {
        match line.strip_prefix('@') {
            Some(name) => section = name.trim(),
            None => sections.entry(section).or_default().push(line),
        }
    }
    let units: Vec<u64> = output
        .lines()
        .find_map(|l| l.strip_prefix("@units "))?
        .split_ascii_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    let [hz, page, cores] = units[..] else { return None };
    if hz == 0 {
        return None;
    }
    let lines = |name: &str| sections.get(name).into_iter().flatten().copied();
    let spent = |fields: &[&str]| -> Option<f64> {
        let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
        Some(ticks as f64 * 1000.0 / hz as f64)
    };
    let mut stats = lines("stat").filter_map(thread_line);
    let (pid, _, process) = stats.next()?;
    let threads = stats.filter_map(|(tid, name, fields)| Some((tid, name.to_string(), spent(&fields)?))).collect();
    let kb = |line: &str| line.split_ascii_whitespace().nth(1)?.parse::<u64>().ok().map(|n| n * 1024);
    let pss = lines("memory").find_map(kb).filter(|n| *n > 0);
    let rss = process.get(21)?.parse::<u64>().ok()?.checked_mul(page).filter(|n| *n > 0)?;
    let jiffies: Vec<u64> = lines("host")
        .find(|l| l.starts_with("cpu"))
        .into_iter()
        .flat_map(|l| l.split_ascii_whitespace().skip(1))
        .take(8)
        .filter_map(|n| n.parse().ok())
        .collect();
    let total: u64 = jiffies.iter().sum();
    let idle: u64 = jiffies.iter().skip(3).take(2).sum();
    let host = |name: &str| lines("host").find(|l| l.starts_with(name)).and_then(kb).unwrap_or(0);
    Some(Reading {
        at,
        device_clock,
        app: app.to_string(),
        pid,
        started: process.get(19)?.parse().ok()?,
        cpu_ms: spent(&process)?,
        threads,
        memory: pss.unwrap_or(rss),
        exact: pss.is_some(),
        files: lines("files").next().and_then(|n| n.trim().parse().ok()).filter(|n| *n > 0),
        cores: cores as u32,
        busy: total - idle,
        total,
        memory_total: host("MemTotal"),
        memory_available: host("MemAvailable"),
        frames: parse_frames(lines("frames")),
    })
}

pub fn parse_frames<'a>(lines: impl Iterator<Item = &'a str>) -> Option<Frames> {
    let mut frames = Frames::default();
    let mut found = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { continue };
        let first = || value.split_ascii_whitespace().next()?.parse::<u64>().ok();
        match name.trim() {
            "Total frames rendered" => {
                frames.total += first()?;
                found = true;
            }
            "Janky frames" => frames.late += first()?,
            "HISTOGRAM" => {
                for bucket in value.split_ascii_whitespace() {
                    if let Some((ms, count)) = bucket.split_once("ms=") {
                        if let (Ok(ms), Ok(count)) = (ms.parse(), count.parse::<u64>()) {
                            *frames.histogram.entry(ms).or_default() += count;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    found.then_some(frames)
}

impl Frames {
    fn since(&self, last: &Frames) -> Option<Frames> {
        let total = self.total.checked_sub(last.total)?;
        let late = self.late.checked_sub(last.late)?;
        let histogram = self
            .histogram
            .iter()
            .map(|(ms, n)| (*ms, n.saturating_sub(last.histogram.get(ms).copied().unwrap_or(0))))
            .filter(|(_, n)| *n > 0)
            .collect();
        Some(Frames { total, late, histogram })
    }

    pub fn add(&mut self, other: &Frames) {
        self.total += other.total;
        self.late += other.late;
        for (ms, n) in &other.histogram {
            *self.histogram.entry(*ms).or_default() += n;
        }
    }

    pub fn percentile(&self, p: f64) -> Option<u32> {
        let count: u64 = self.histogram.values().sum();
        let rank = ((p * count as f64).ceil() as u64).max(1);
        let mut seen = 0;
        self.histogram.iter().find_map(|(ms, n)| {
            seen += n;
            (seen >= rank).then_some(*ms)
        })
    }
}

pub fn thread_group(name: &str, main: bool) -> String {
    if main {
        return "Main".into();
    }
    match name {
        "mqt_js" | "mqt_v_js" => return "JS".into(),
        "RenderThread" => return "Render".into(),
        _ if name.starts_with("binder:") || name.starts_with("Binder:") => return "Binder".into(),
        _ => {}
    }
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '-' | '_' | '#' | ' ' | ':'));
    if base.is_empty() { name.to_string() } else { base.to_string() }
}

#[derive(Debug, Clone)]
pub struct Sample {
    pub(super) device: usize,
    pub(super) app: String,
    pub(super) from: f64,
    pub(super) to: f64,
    pub(super) cpu_ms: Option<f64>,
    pub(super) threads: Vec<(String, f64)>,
    pub(super) thread_count: usize,
    pub(super) memory: u64,
    pub(super) exact: bool,
    pub(super) files: Option<u32>,
    pub(super) frames: Option<Frames>,
    pub(super) cores: u32,
    pub(super) busy: Option<f64>,
    pub(super) memory_total: u64,
    pub(super) memory_available: u64,
}

impl Sample {
    pub(super) fn between(device: usize, last: Option<&Reading>, now: &Reading) -> Sample {
        let last = last.filter(|l| l.app == now.app && l.pid == now.pid && l.started == now.started && l.at < now.at);
        let mut threads: BTreeMap<String, f64> = BTreeMap::new();
        if let Some(last) = last {
            for (tid, name, ms) in &now.threads {
                let before = last.threads.iter().find(|(t, _, _)| t == tid).map_or(0.0, |(_, _, ms)| *ms);
                if *ms > before {
                    *threads.entry(thread_group(name, *tid == now.pid)).or_default() += ms - before;
                }
            }
        }
        let frames = match (last.and_then(|l| l.frames.as_ref()), &now.frames) {
            (Some(before), Some(frames)) => frames.since(before),
            _ => None,
        };
        let busy = last
            .filter(|l| now.total > l.total)
            .map(|l| now.busy.saturating_sub(l.busy) as f64 * 100.0 / (now.total - l.total) as f64);
        Sample {
            device,
            app: now.app.clone(),
            from: last.map_or(now.at, |l| l.at),
            to: now.at,
            cpu_ms: last.map(|l| (now.cpu_ms - l.cpu_ms).max(0.0)),
            threads: threads.into_iter().collect(),
            thread_count: now.threads.len(),
            memory: now.memory,
            exact: now.exact,
            files: now.files,
            frames,
            cores: now.cores,
            busy,
            memory_total: now.memory_total,
            memory_available: now.memory_available,
        }
    }

    pub(super) fn middle(&self) -> f64 {
        (self.from + self.to) / 2.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Start,
    Crash,
    NotResponding,
    JsError,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppEvent {
    pub(super) device: usize,
    pub(super) clock: usize,
    pub at: f64,
    pub app: Option<String>,
    pub kind: EventKind,
    pub text: String,
    pub ms: Option<u64>,
    pub cold: bool,
}

#[derive(Default)]
pub struct LogReader {
    launched: Option<(f64, String)>,
    crash: Option<AppEvent>,
}

struct Line<'a> {
    at: f64,
    level: &'a str,
    tag: &'a str,
    text: &'a str,
}

fn split_line(line: &str) -> Option<Line<'_>> {
    let mut rest = line.trim_start();
    let mut next = || {
        let (word, tail) = rest.split_once(char::is_whitespace)?;
        rest = tail.trim_start();
        Some(word)
    };
    let at = next()?.parse::<f64>().ok()? * 1000.0;
    next()?;
    next()?;
    let level = next()?;
    let (tag, text) = rest.split_once(':')?;
    Some(Line { at, level, tag: tag.trim(), text: text.strip_prefix(' ').unwrap_or(text) })
}

fn duration(text: &str) -> Option<u64> {
    let mut rest = text.trim().strip_prefix('+')?;
    let mut total = 0;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let n: u64 = rest[..digits].parse().ok()?;
        let unit = rest[digits..].find(|c: char| c.is_ascii_digit()).map_or(rest.len(), |end| digits + end);
        total += match rest[digits..unit].trim() {
            "ms" => n,
            "s" => n * 1_000,
            "m" => n * 60_000,
            _ => return None,
        };
        rest = &rest[unit..];
    }
    Some(total)
}

fn clip(text: &str) -> String {
    text.trim().chars().take(TEXT_CAP).collect()
}

impl LogReader {
    pub fn read(&mut self, line: &str) -> Option<AppEvent> {
        let Line { at, level, tag, text } = split_line(line)?;
        let event = |app: Option<&str>, kind, text: &str| AppEvent {
            device: 0,
            clock: 0,
            at,
            app: app.map(str::to_string),
            kind,
            text: clip(text),
            ms: None,
            cold: false,
        };
        if tag != "AndroidRuntime" && self.crash.is_some() {
            return self.crash.take();
        }
        match tag {
            "ActivityTaskManager" | "ActivityManager" => {
                if let Some(rest) = text.strip_prefix("Start proc ") {
                    let app = rest.split_once(':')?.1.split('/').next()?;
                    if rest.contains("activity") {
                        self.launched = Some((at, app.to_string()));
                    }
                    None
                } else if let Some(rest) = text.strip_prefix("Displayed ") {
                    let app = rest.split('/').next()?;
                    let ms = duration(&rest[rest.rfind('+')?..])?;
                    let cold = self.launched.take_if(|(from, name)| name == app && at - *from <= ms as f64 + COLD_SLACK_MS);
                    Some(AppEvent { ms: Some(ms), cold: cold.is_some(), ..event(Some(app), EventKind::Start, "") })
                } else if let Some(rest) = text.strip_prefix("ANR in ") {
                    Some(event(rest.split_ascii_whitespace().next(), EventKind::NotResponding, text))
                } else {
                    None
                }
            }
            "AndroidRuntime" => {
                if let Some(rest) = text.strip_prefix("Process: ") {
                    self.crash = Some(event(rest.split(',').next(), EventKind::Crash, ""));
                    return None;
                }
                let mut crash = self.crash.take()?;
                crash.text = clip(text);
                Some(crash)
            }
            "DEBUG" => {
                let app = text.split_once(">>> ")?.1.split_once(" <<<")?.0;
                Some(event(Some(app), EventKind::Crash, "Native crash"))
            }
            "ReactNativeJS" if level == "E" => Some(event(None, EventKind::JsError, text)),
            _ => None,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn output(clock: f64, ticks: [u64; 3], pss_kb: u64, frames: (u64, u64), histogram: &str) -> String {
        let fields = |utime: u64, rss: u64| format!("S 1 2 3 4 5 6 7 8 9 10 {utime} 0 0 0 0 0 1 0 77 0 {rss} 9");
        format!(
            "@clock {clock:.3}\n@units 100 4096 4\n@stat\n500 (m.shop) {}\n500 (m.shop) {}\n512 (mqt_v_js) {}\n\
             @memory\nPss:   {pss_kb} kB\n@files\n88\n@host\ncpu  {} 0 0 900 100 0 0 0 0 0\nMemTotal: 4000 kB\nMemAvailable: 1000 kB\n\
             @frames\nTotal frames rendered: {}\nJanky frames: {} (1.00%)\nHISTOGRAM: {histogram}\n",
            fields(ticks[0], 1000), fields(ticks[1], 1000), fields(ticks[2], 1000), ticks[0], frames.0, frames.1
        )
    }

    #[test]
    fn two_readings_give_cpu_threads_memory_and_new_frames() {
        let first = parse(0.0, "com.shop", &output(10.0, [100, 40, 60], 200, (100, 5), "5ms=95 40ms=5")).unwrap();
        let second = parse(2_000.0, "com.shop", &output(12.0, [200, 60, 140], 260, (160, 9), "5ms=151 40ms=8 300ms=1")).unwrap();
        let (first, second) = (Reading { at: 0.0, ..first }, Reading { at: 2_000.0, ..second });
        let sample = Sample::between(0, Some(&first), &second);
        assert_eq!(sample.cpu_ms, Some(1_000.0));
        assert_eq!(sample.threads, [("JS".to_string(), 800.0), ("Main".to_string(), 200.0)]);
        assert_eq!((sample.memory, sample.exact, sample.files), (260 * 1024, true, Some(88)));
        let frames = sample.frames.unwrap();
        assert_eq!((frames.total, frames.late), (60, 4));
        assert_eq!(frames.percentile(0.5), Some(5));
        assert_eq!(frames.percentile(1.0), Some(300));
        assert_eq!(sample.memory_available, 1000 * 1024);
    }

    #[test]
    fn a_process_without_memory_is_not_running() {
        let gone = output(10.0, [100, 40, 60], 0, (0, 0), "").replace(" 1000 9", " 0 9");
        assert!(parse(0.0, "com.shop", &gone).is_none());
    }

    #[test]
    fn a_restarted_app_starts_counting_again() {
        let first = parse(0.0, "com.shop", &output(10.0, [900, 40, 60], 200, (100, 5), "")).unwrap();
        let mut second = parse(0.0, "com.shop", &output(12.0, [20, 6, 14], 90, (3, 1), "")).unwrap();
        second.started = 99;
        let sample = Sample::between(0, Some(&first), &second);
        assert_eq!((sample.cpu_ms, sample.from), (None, sample.to));
        assert!(sample.frames.is_none());
    }

    #[test]
    fn a_closed_app_reads_only_the_clock() {
        assert!(parse(0.0, "com.shop", "@clock 12.500\n").is_none());
        assert_eq!(device_clock("@clock 12.500\n"), Some(12_500.0));
        assert_eq!(device_clock("@clock 12.%N\n"), Some(12_000.0));
    }

    #[test]
    fn memory_falls_back_to_resident_pages() {
        let output = output(10.0, [1, 1, 0], 0, (0, 0), "");
        let reading = parse(0.0, "com.shop", &output.replace("Pss:   0 kB\n", "")).unwrap();
        assert_eq!((reading.memory, reading.exact), (1000 * 4096, false));
    }

    #[test]
    fn foreground_app_is_read_from_both_android_formats() {
        let new = "  topResumedActivity=ActivityRecord{40655648 u0 com.shop/.MainActivity t2}";
        let old = "    mResumedActivity: ActivityRecord{1a2b u0 com.shop/com.shop.MainActivity t12}";
        assert_eq!(foreground_app(new), Some("com.shop"));
        assert_eq!(foreground_app(old), Some("com.shop"));
        assert_eq!(foreground_app(""), None);
    }

    #[test]
    fn thread_names_are_grouped_by_role() {
        assert_eq!(thread_group("m.shop", true), "Main");
        assert_eq!(thread_group("mqt_js", false), "JS");
        assert_eq!(thread_group("binder:500_3", false), "Binder");
        assert_eq!(thread_group("hwuiTask1", false), "hwuiTask");
        assert_eq!(thread_group("42", false), "42");
    }

    fn read(lines: &[&str]) -> Vec<AppEvent> {
        let mut reader = LogReader::default();
        lines.iter().filter_map(|l| reader.read(l)).collect()
    }

    #[test]
    fn log_lines_tell_cold_starts_from_warm_ones() {
        let events = read(&[
            "  100.000   600   700 I ActivityManager: Start proc 812:com.shop/u0a190 for next-top-activity {com.shop/com.shop.MainActivity}",
            "  101.900   600   650 I ActivityTaskManager: Displayed com.shop/.MainActivity for user 0: +1s840ms",
            "  140.000   600   650 I ActivityTaskManager: Displayed com.shop/.MainActivity: +310ms",
        ]);
        let seen: Vec<_> = events.iter().map(|e| (e.ms, e.cold)).collect();
        assert_eq!(seen, [(Some(1_840), true), (Some(310), false)]);
        assert_eq!(events[0].at, 101_900.0);
        assert_eq!(duration("+1m2s3ms"), Some(62_003));
    }

    #[test]
    fn log_lines_report_crashes_freezes_and_js_errors() {
        let events = read(&[
            "  1.0   812   812 E AndroidRuntime: FATAL EXCEPTION: main",
            "  1.0   812   812 E AndroidRuntime: Process: com.shop, PID: 812",
            "  1.0   812   812 E AndroidRuntime: java.lang.IllegalStateException: no cart",
            "  1.0   812   812 E AndroidRuntime: \tat com.shop.Cart.load(Cart.java:12)",
            "  2.0   600   700 E ActivityManager: ANR in com.shop (com.shop/.MainActivity)",
            "  3.0   812   901 E ReactNativeJS: TypeError: undefined is not a function",
            "  4.0   990   990 F DEBUG   : pid: 812, tid: 901, name: mqt_v_js  >>> com.shop <<<",
        ]);
        let seen: Vec<_> = events.iter().map(|e| (e.kind, e.app.as_deref(), e.text.as_str())).collect();
        assert_eq!(seen, [
            (EventKind::Crash, Some("com.shop"), "java.lang.IllegalStateException: no cart"),
            (EventKind::NotResponding, Some("com.shop"), "ANR in com.shop (com.shop/.MainActivity)"),
            (EventKind::JsError, None, "TypeError: undefined is not a function"),
            (EventKind::Crash, Some("com.shop"), "Native crash"),
        ]);
    }
}
