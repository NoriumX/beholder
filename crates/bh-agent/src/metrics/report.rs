use super::audit::{audit, Finding};
use super::device::{EventKind, Frames, Sample};
use super::{Kind, Recorder, Row, SessionTotals};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub const SLOTS: usize = 120;
pub const BANDS: usize = 28;
const BAND_MIN_MS: f64 = 10.0;
const BAND_MAX_MS: f64 = 10_000.0;
const TOP: usize = 10;
const EVENTS: usize = 20;
const QUIET_MS: f64 = 700.0;
const GROWTH_SAMPLES: usize = 12;
const GROWTH_SPAN_MS: f64 = 60_000.0;
const SHORTEST_MS: f64 = 1_000.0;
const ENOUGH_FRAMES: u64 = 30;

#[derive(Debug, Clone, Default)]
pub struct Query {
    pub device: Option<String>,
    pub screen: Option<String>,
    pub range: Option<(f64, f64)>,
    pub last_ms: Option<f64>,
    pub series: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Build {
    pub package: String,
    pub version: String,
    pub code: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<Build>,
    pub started_at: f64,
    pub length_ms: f64,
    pub ranges: Vec<(f64, f64)>,
    pub devices: Vec<DeviceName>,
    pub session: SessionTotals,
    pub kept: usize,
    pub network: Network,
    pub app: Option<AppReport>,
    pub app_note: Option<String>,
    pub visits: Vec<Visit>,
    pub screens: Vec<ScreenStat>,
    pub findings: Vec<Finding>,
    pub series: Option<Series>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceName {
    pub name: String,
    pub serial: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Latency {
    pub p50: u64,
    pub p75: u64,
    pub p90: u64,
    pub p95: u64,
    pub p99: u64,
    pub max: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub part: usize,
    pub of: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Answers {
    pub success: usize,
    pub redirect: usize,
    #[serde(default)]
    pub revalidated: usize,
    pub rejected: usize,
    pub server: usize,
    pub none: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Network {
    pub count: usize,
    pub failed: usize,
    pub pending: usize,
    pub wire_bytes: u64,
    pub decoded_bytes: u64,
    pub sent_bytes: u64,
    pub latency: Option<Latency>,
    pub first_byte_ms: Option<u64>,
    pub peak_in_flight: u32,
    pub answers: Answers,
    pub compressed: Share,
    pub cacheable: Share,
    #[serde(default)]
    pub assets: Vec<super::Asset>,
    #[serde(default)]
    pub failures: Vec<super::Failure>,
    pub kinds: Vec<KindStat>,
    pub hosts: Vec<HostStat>,
    pub slowest: Vec<EndpointStat>,
    pub most_time: Vec<EndpointStat>,
    pub spread: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KindStat {
    pub kind: Kind,
    pub count: usize,
    pub wire_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostStat {
    pub host: String,
    pub count: usize,
    pub failed: usize,
    pub wire_bytes: u64,
    pub decoded_bytes: u64,
    pub sent_bytes: u64,
    pub p95_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EndpointStat {
    pub method: String,
    pub host: String,
    pub path: String,
    pub count: usize,
    pub failed: usize,
    pub wire_bytes: u64,
    pub wait_ms: u64,
    pub download_ms: u64,
    pub latency: Latency,
    pub slowest_id: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Visit {
    pub screen: String,
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenStat {
    pub screen: String,
    pub visits: usize,
    pub time_ms: f64,
    pub loaded_ms: Option<f64>,
    pub requests_per_visit: f64,
    pub wire_bytes_per_visit: u64,
    pub failed: usize,
    pub p95_ms: Option<u64>,
    pub late_frames: Option<f64>,
    pub cpu: Option<f64>,
    pub memory_change: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppReport {
    pub package: String,
    pub samples: usize,
    pub memory: Option<Memory>,
    pub cpu: Option<Cpu>,
    pub frames: Option<FrameStat>,
    pub threads: Option<usize>,
    pub open_files: Option<u32>,
    pub starts: Vec<Start>,
    pub crashes: usize,
    pub not_responding: usize,
    pub js_errors: usize,
    pub events: Vec<Event>,
    pub device: Option<Host>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub peak: u64,
    pub last: u64,
    pub lowest: u64,
    pub growth_per_minute: Option<f64>,
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cpu {
    pub average: f64,
    pub peak: f64,
    pub threads: Vec<Thread>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub name: String,
    pub percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameStat {
    pub total: u64,
    pub late: u64,
    pub p50_ms: Option<u32>,
    pub p95_ms: Option<u32>,
    pub slowest_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub at: f64,
    pub ms: u64,
    pub cold: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at: f64,
    pub kind: EventKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Host {
    pub cores: u32,
    pub busy: Option<f64>,
    pub memory_total: u64,
    pub memory_available: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub slot_ms: f64,
    pub p50: Vec<Option<u64>>,
    pub p95: Vec<Option<u64>>,
    pub wire_bytes: Vec<u64>,
    pub in_flight: Vec<u32>,
    pub heat: Vec<Vec<u32>>,
    pub memory: Vec<Option<u64>>,
    pub cpu: Vec<Option<f64>>,
    pub late_frames: Vec<Option<f64>>,
}

pub(super) fn at_rank(sorted: &[u64], p: f64) -> Option<u64> {
    let rank = (p * sorted.len() as f64).ceil() as usize;
    sorted.get(rank.saturating_sub(1)).copied()
}

fn sorted_ms<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Vec<u64> {
    let mut all: Vec<u64> = rows.into_iter().filter_map(|r| r.ms).collect();
    all.sort_unstable();
    all
}

fn latency(sorted: &[u64]) -> Option<Latency> {
    let at = |p| at_rank(sorted, p);
    Some(Latency { p50: at(0.5)?, p75: at(0.75)?, p90: at(0.9)?, p95: at(0.95)?, p99: at(0.99)?, max: at(1.0)? })
}

fn band(ms: u64) -> usize {
    let ms = (ms as f64).clamp(BAND_MIN_MS, BAND_MAX_MS);
    let ratio = (ms / BAND_MIN_MS).ln() / (BAND_MAX_MS / BAND_MIN_MS).ln();
    ((ratio * BANDS as f64) as usize).min(BANDS - 1)
}

fn tenth(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn within(ranges: &[(f64, f64)], at: f64) -> bool {
    ranges.is_empty() || ranges.iter().any(|(from, to)| at >= *from && at < *to)
}

struct Scope<'a> {
    rows: Vec<&'a Row>,
    samples: Vec<&'a Sample>,
    visits: Vec<Visit>,
    start: f64,
    end: f64,
    exact: bool,
}

impl Scope<'_> {
    fn memory(&self, sample: &Sample) -> Option<u64> {
        (sample.exact == self.exact).then_some(sample.memory)
    }
}

impl Recorder {
    pub fn report(&self, query: &Query) -> Result<Report, String> {
        let scope: Vec<usize> = match &query.device {
            Some(wanted) => {
                let by_name = self.devices.iter().position(|d| d.name == *wanted);
                by_name.or_else(|| self.devices.iter().position(|d| d.serial == *wanted)).into_iter().collect()
            }
            None => (0..self.devices.len()).collect(),
        };
        let mut session = SessionTotals::default();
        scope.iter().for_each(|d| session.add(&self.devices[*d].totals));
        let mut rows: Vec<&Row> = self.rows.iter().filter(|r| scope.contains(&r.device)).collect();
        rows.sort_by(|a, b| a.t.total_cmp(&b.t));
        let only = match scope[..] {
            [device] => Some(device),
            _ => None,
        };
        let mut samples: Vec<&Sample> = self.samples.iter().filter(|s| Some(s.device) == only).collect();
        let app = samples.last().map(|s| s.app.clone());
        samples.retain(|s| Some(&s.app) == app.as_ref());

        let starts = rows.first().map(|r| r.t).into_iter().chain(samples.first().map(|s| s.from));
        let start = starts.fold(f64::INFINITY, f64::min);
        let start = if start.is_finite() { start } else { 0.0 };
        let ends = rows.iter().map(|r| {
            let until = r.end.unwrap_or(r.t);
            if r.signal { until.max(r.t + 1.0) } else { until }
        }).chain(samples.iter().map(|s| s.to));
        let end = ends.fold(start + SHORTEST_MS, f64::max);
        let visits = only.map(|device| self.visits(device, start, end)).unwrap_or_default();
        let exact = samples.iter().any(|s| s.exact);
        let scope = Scope { rows, samples, visits, start, end, exact };

        let ranges = self.ranges(query, &scope)?;
        let picked: Vec<&Row> = scope.rows.iter().copied().filter(|r| within(&ranges, r.t - start)).collect();
        let findings = audit(&scope.rows, start);
        let many = self.devices.len() > 1 && only.is_none();
        let note = match only {
            Some(device) => self.devices[device].note.clone(),
            None => many.then(|| "Choose one device to see its app and screens.".to_string()),
        };
        Ok(Report {
            build: only.and_then(|d| self.devices[d].build.clone()),
            started_at: start,
            length_ms: (end - start).round(),
            devices: self.devices.iter().map(|d| DeviceName { name: d.name.clone(), serial: d.serial.clone() }).collect(),
            session,
            kept: scope.rows.len(),
            network: network(&picked, &ranges, start, end),
            app: only.zip(app).map(|(device, app)| self.app(device, app, &scope, &ranges)),
            app_note: note,
            screens: screens(&scope, &findings),
            series: query.series.then(|| series(&scope)),
            visits: scope.visits,
            findings,
            ranges,
        })
    }

    fn visits(&self, device: usize, start: f64, end: f64) -> Vec<Visit> {
        let clock = &self.devices[device].clock;
        let marks = self.marks.iter().filter(|m| m.device == device);
        let mut marks: Vec<(f64, &str)> = marks.map(|m| {
            let offset = clock.offset(m.clock);
            let offset = if clock.offsets.is_empty() && (0.0..=super::CLOCK_JUMP_MS).contains(&m.batch_lead) {
                m.batch_lead
            } else {
                offset
            };
            (m.at - offset, m.name.as_str())
        }).collect();
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));
        let earlier = marks.iter().filter(|(at, _)| *at <= start).count();
        marks.drain(..earlier.saturating_sub(1));
        let ends = marks.iter().skip(1).map(|m| m.0).chain([end]).collect::<Vec<_>>();
        marks
            .iter()
            .zip(ends)
            .map(|((from, screen), to)| Visit {
                screen: screen.to_string(),
                from: (from - start).max(0.0).round(),
                to: (to - start).min(end - start).round(),
            })
            .filter(|v| v.to > v.from)
            .collect()
    }

    fn ranges(&self, query: &Query, scope: &Scope) -> Result<Vec<(f64, f64)>, String> {
        let length = scope.end - scope.start;
        if [query.screen.is_some(), query.last_ms.is_some(), query.range.is_some()].into_iter().filter(|v| *v).count() > 1 {
            return Err("Choose one of screen, last_ms or a time range".into());
        }
        if query.range.is_some_and(|(from, to)| from < 0.0 || to <= from) || query.last_ms.is_some_and(|ms| ms < 0.0) {
            return Err("Invalid metrics time range".into());
        }
        if let Some(screen) = &query.screen {
            let ranges: Vec<_> = scope.visits.iter().filter(|v| v.screen == *screen).map(|v| (v.from, v.to)).collect();
            if ranges.is_empty() {
                let mut known: Vec<&str> = scope.visits.iter().map(|v| v.screen.as_str()).collect();
                known.sort_unstable();
                known.dedup();
                let known = if known.is_empty() { "none".to_string() } else { known.join(", ") };
                return Err(format!("no visits to {screen} in this session; screens seen: {known}"));
            }
            return Ok(ranges);
        }
        if let Some(last) = query.last_ms {
            return Ok(vec![((length - last).max(0.0), length + 1.0)]);
        }
        Ok(query.range.into_iter().collect())
    }

    fn app(&self, device: usize, package: String, scope: &Scope, ranges: &[(f64, f64)]) -> AppReport {
        let picked: Vec<&Sample> =
            scope.samples.iter().copied().filter(|s| within(ranges, s.middle() - scope.start)).collect();
        let clock = &self.devices[device].clock;
        let events: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.device == device && e.app.as_ref().is_none_or(|a| *a == package))
            .map(|e| ((e.at - clock.offset(e.clock) - scope.start).round(), e))
            .collect();
        let inside: Vec<_> = events.iter().filter(|(at, _)| within(ranges, *at)).collect();
        let count = |kind| inside.iter().filter(|(_, e)| e.kind == kind).count();
        let last = picked.last();
        AppReport {
            samples: picked.len(),
            memory: memory(&picked, scope),
            cpu: cpu(&picked),
            frames: frames(&picked).map(|f| FrameStat {
                total: f.total,
                late: f.late,
                p50_ms: f.percentile(0.5),
                p95_ms: f.percentile(0.95),
                slowest_ms: f.percentile(1.0),
            }),
            threads: last.map(|s| s.thread_count),
            open_files: last.and_then(|s| s.files),
            starts: events
                .iter()
                .filter_map(|(at, e)| Some(Start { at: *at, ms: e.ms?, cold: e.cold }))
                .collect(),
            crashes: count(EventKind::Crash),
            not_responding: count(EventKind::NotResponding),
            js_errors: count(EventKind::JsError),
            events: inside
                .iter()
                .rev()
                .filter(|(_, e)| e.kind != EventKind::Start)
                .take(EVENTS)
                .map(|(at, e)| Event { at: *at, kind: e.kind, text: e.text.clone() })
                .collect(),
            device: last.map(|s| Host {
                cores: s.cores,
                busy: s.busy.map(tenth),
                memory_total: s.memory_total,
                memory_available: s.memory_available,
            }),
            package,
        }
    }
}

fn memory(samples: &[&Sample], scope: &Scope) -> Option<Memory> {
    let samples: Vec<&Sample> = samples.iter().copied().filter(|s| scope.memory(s).is_some()).collect();
    let last = samples.last()?;
    let low = |part: &[&Sample]| part.iter().map(|s| s.memory).min().unwrap_or(0) as f64;
    let quarter = samples.len() / 4;
    let growth = (samples.len() >= GROWTH_SAMPLES && last.to - samples[0].to >= GROWTH_SPAN_MS).then(|| {
        let (early, late) = (&samples[quarter..quarter * 2], &samples[samples.len() - quarter..]);
        let minutes = (late[0].to - early[0].to) / 60_000.0;
        ((low(late) - low(early)) / minutes).round()
    });
    Some(Memory {
        peak: samples.iter().map(|s| s.memory).max()?,
        last: last.memory,
        lowest: samples.iter().map(|s| s.memory).min()?,
        growth_per_minute: growth,
        exact: scope.exact,
    })
}

fn cpu_share<'a>(samples: impl IntoIterator<Item = &'a Sample>) -> Option<f64> {
    let (spent, time) = samples
        .into_iter()
        .filter_map(|s| Some((s.cpu_ms?, s.to - s.from)))
        .fold((0.0, 0.0), |sum, (ms, time)| (sum.0 + ms, sum.1 + time));
    (time > 0.0).then(|| tenth(spent * 100.0 / time))
}

fn cpu(samples: &[&Sample]) -> Option<Cpu> {
    let average = cpu_share(samples.iter().copied())?;
    let time: f64 = samples.iter().filter(|s| s.cpu_ms.is_some()).map(|s| s.to - s.from).sum();
    let mut threads: BTreeMap<&str, f64> = BTreeMap::new();
    for (name, ms) in samples.iter().flat_map(|s| &s.threads) {
        *threads.entry(name).or_default() += ms;
    }
    let mut threads: Vec<Thread> =
        threads.into_iter().map(|(name, ms)| Thread { name: name.to_string(), percent: tenth(ms * 100.0 / time) }).collect();
    threads.sort_by(|a, b| b.percent.total_cmp(&a.percent));
    threads.truncate(TOP);
    let peak = samples.iter().filter_map(|s| cpu_share([*s])).fold(0.0, f64::max);
    Some(Cpu { average, peak, threads })
}

fn frames(samples: &[&Sample]) -> Option<Frames> {
    let mut sum: Option<Frames> = None;
    for frames in samples.iter().filter_map(|s| s.frames.as_ref()) {
        sum.get_or_insert_default().add(frames);
    }
    sum
}

fn late_share(frames: &Frames) -> Option<f64> {
    (frames.total >= ENOUGH_FRAMES).then(|| tenth(frames.late as f64 * 100.0 / frames.total as f64))
}

fn endpoint_stats(rows: &[&Row]) -> Vec<EndpointStat> {
    let mut groups: HashMap<_, Vec<&Row>> = HashMap::new();
    rows.iter().for_each(|r| groups.entry(r.endpoint()).or_default().push(r));
    groups
        .into_iter()
        .filter_map(|((method, host, path), rows)| {
            Some(EndpointStat {
                method: method.into(),
                host: host.into(),
                path: path.into(),
                count: rows.len(),
                failed: rows.iter().filter(|r| r.failed).count(),
                wire_bytes: rows.iter().map(|r| r.wire).sum(),
                wait_ms: rows.iter().map(|r| r.wait).sum(),
                download_ms: rows.iter().map(|r| r.down).sum(),
                latency: latency(&sorted_ms(rows.iter().copied()))?,
                slowest_id: rows.iter().filter(|r| r.ms.is_some()).max_by_key(|r| r.ms)?.id,
            })
        })
        .collect()
}

fn top<K: Ord>(mut all: Vec<EndpointStat>, key: impl Fn(&EndpointStat) -> K) -> Vec<EndpointStat> {
    all.sort_by(|a, b| key(b).cmp(&key(a)).then_with(|| (&a.host, &a.path, &a.method).cmp(&(&b.host, &b.path, &b.method))));
    all.truncate(TOP);
    all
}

fn network(rows: &[&Row], ranges: &[(f64, f64)], start: f64, end: f64) -> Network {
    let sorted = sorted_ms(rows.iter().copied());
    let mut hosts: HashMap<&str, Vec<&Row>> = HashMap::new();
    rows.iter().for_each(|r| hosts.entry(&r.host).or_default().push(r));
    let mut hosts: Vec<HostStat> = hosts
        .into_iter()
        .map(|(host, rows)| HostStat {
            host: host.to_string(),
            count: rows.len(),
            failed: rows.iter().filter(|r| r.failed).count(),
            wire_bytes: rows.iter().map(|r| r.wire).sum(),
            decoded_bytes: rows.iter().map(|r| r.decoded).sum(),
            sent_bytes: rows.iter().map(|r| r.up).sum(),
            p95_ms: at_rank(&sorted_ms(rows.iter().copied()), 0.95),
        })
        .collect();
    hosts.sort_by(|a, b| b.wire_bytes.cmp(&a.wire_bytes).then_with(|| a.host.cmp(&b.host)));
    let mut waits: Vec<u64> = rows.iter().filter(|r| r.ms.is_some()).map(|r| r.wait).collect();
    waits.sort_unstable();
    let mut spread = vec![0; BANDS];
    sorted.iter().for_each(|ms| spread[band(*ms)] += 1);
    let mut answers = Answers::default();
    for row in rows {
        match row.status {
            0 if row.end.is_none() => {}
            0 => answers.none += 1,
            304 => answers.revalidated += 1,
            300..=399 => answers.redirect += 1,
            400..=499 => answers.rejected += 1,
            500.. => answers.server += 1,
            _ => answers.success += 1,
        }
    }
    let texts = rows.iter().filter(|r| r.kind.compresses() && r.decoded > 1_000);
    let gets = rows.iter().filter(|r| r.method == "GET" && r.status == 200);
    let endpoints = endpoint_stats(rows);
    Network {
        count: rows.len(),
        failed: rows.iter().filter(|r| r.failed).count(),
        pending: rows.iter().filter(|r| r.end.is_none()).count(),
        wire_bytes: rows.iter().map(|r| r.wire).sum(),
        decoded_bytes: rows.iter().map(|r| r.decoded).sum(),
        sent_bytes: rows.iter().map(|r| r.up).sum(),
        latency: latency(&sorted),
        first_byte_ms: at_rank(&waits, 0.5),
        peak_in_flight: in_flight(rows, start, end)
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let width = (end - start) / SLOTS as f64;
                let (from, to) = (*i as f64 * width, (*i + 1) as f64 * width);
                ranges.is_empty() || ranges.iter().any(|r| r.0 < to && r.1 > from)
            })
            .map(|(_, n)| *n)
            .max()
            .unwrap_or(0),
        answers,
        compressed: Share { part: texts.clone().filter(|r| r.compressed).count(), of: texts.count() },
        assets: super::evidence::assets(rows),
        failures: super::evidence::failures(rows, start),
        cacheable: Share { part: gets.clone().filter(|r| r.max_age.is_some()).count(), of: gets.count() },
        kinds: Kind::ALL
            .into_iter()
            .map(|kind| {
                let of = rows.iter().filter(|r| r.kind == kind && r.wire > 0);
                KindStat { kind, count: of.clone().count(), wire_bytes: of.map(|r| r.wire).sum() }
            })
            .filter(|k| k.count > 0)
            .collect(),
        hosts,
        slowest: top(endpoints.clone(), |e| e.latency.p95),
        most_time: top(endpoints, |e| e.wait_ms + e.download_ms),
        spread,
    }
}

fn slot(at: f64, length: f64) -> usize {
    ((at / length * SLOTS as f64).max(0.0) as usize).min(SLOTS - 1)
}

fn in_flight(rows: &[&Row], start: f64, end: f64) -> Vec<u32> {
    let mut edges: Vec<(f64, i64)> = rows
        .iter()
        .flat_map(|r| [(r.t, 1), (r.end.unwrap_or(end).max(r.t + 1.0), -1)])
        .collect();
    edges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut peaks = vec![0; SLOTS];
    let (mut open, mut last) = (0i64, 0);
    for (at, step) in edges {
        let now = slot(at - start, end - start);
        for peak in peaks.iter_mut().take(now + 1).skip(last + 1) {
            *peak = open;
        }
        open += step;
        peaks[now] = peaks[now].max(open);
        last = now;
    }
    peaks.into_iter().map(|n| n.max(0) as u32).collect()
}

fn loaded_ms(visit: &Visit, rows: &[&Row], start: f64, polled: &[&str]) -> Option<f64> {
    let from = start + visit.from;
    let mut end = from;
    let inside = rows.iter().filter(|r| r.t >= from && r.t < start + visit.to && !r.signal);
    for row in inside.filter(|r| !polled.contains(&r.path.as_str())) {
        if row.t - end > QUIET_MS {
            break;
        }
        end = end.max(row.end.unwrap_or(row.t));
    }
    (end > from).then(|| (end - from).round())
}

fn screens(scope: &Scope, findings: &[Finding]) -> Vec<ScreenStat> {
    let polled: Vec<&str> = findings.iter().filter(|f| f.kind == "polling").map(|f| f.path.as_str()).collect();
    let mut groups: BTreeMap<&str, Vec<&Visit>> = BTreeMap::new();
    scope.visits.iter().for_each(|v| groups.entry(&v.screen).or_default().push(v));
    let mut all: Vec<ScreenStat> = groups
        .into_iter()
        .map(|(screen, visits)| {
            let ranges: Vec<(f64, f64)> = visits.iter().map(|v| (v.from, v.to)).collect();
            let rows: Vec<&Row> = scope
                .rows
                .iter()
                .copied()
                .filter(|r| !r.signal && within(&ranges, r.t - scope.start))
                .collect();
            let samples: Vec<&Sample> = scope
                .samples
                .iter()
                .copied()
                .filter(|s| within(&ranges, s.middle() - scope.start))
                .collect();
            let mut loads: Vec<f64> =
                visits.iter().filter_map(|v| loaded_ms(v, &scope.rows, scope.start, &polled)).collect();
            loads.sort_by(f64::total_cmp);
            let changes: Vec<i64> = visits.iter().filter_map(|v| memory_change(v, scope)).collect();
            ScreenStat {
                screen: screen.to_string(),
                visits: visits.len(),
                time_ms: ranges.iter().map(|(from, to)| to - from).sum(),
                loaded_ms: loads.get(loads.len() / 2).copied(),
                requests_per_visit: tenth(rows.len() as f64 / visits.len() as f64),
                wire_bytes_per_visit: rows.iter().map(|r| r.wire).sum::<u64>() / visits.len() as u64,
                failed: rows.iter().filter(|r| r.failed).count(),
                p95_ms: at_rank(&sorted_ms(rows.iter().copied()), 0.95),
                late_frames: frames(&samples).as_ref().and_then(late_share),
                cpu: cpu_share(samples.iter().copied()),
                memory_change: (!changes.is_empty()).then(|| changes.iter().sum::<i64>() / changes.len() as i64),
            }
        })
        .collect();
    all.sort_by(|a, b| b.loaded_ms.unwrap_or(-1.0).total_cmp(&a.loaded_ms.unwrap_or(-1.0)));
    all
}

fn memory_change(visit: &Visit, scope: &Scope) -> Option<i64> {
    let read = |at: f64| {
        let until = scope.samples.iter().rev().filter(|s| s.to - scope.start <= at);
        until.map(|s| scope.memory(s)).find_map(|n| Some(n? as i64))
    };
    let inside = scope.samples.iter().any(|s| (visit.from..visit.to).contains(&(s.to - scope.start)));
    if !inside {
        return None;
    }
    Some(read(visit.to)? - read(visit.from)?)
}

fn series(scope: &Scope) -> Series {
    let length = scope.end - scope.start;
    let mut ms: Vec<Vec<u64>> = vec![Vec::new(); SLOTS];
    let mut wire = vec![0; SLOTS];
    let mut heat = vec![vec![0; BANDS]; SLOTS];
    for row in &scope.rows {
        let at = slot(row.t - scope.start, length);
        wire[at] += row.wire;
        if let Some(took) = row.ms {
            ms[at].push(took);
            heat[at][band(took)] += 1;
        }
    }
    let near = |p: f64| -> Vec<Option<u64>> {
        (0..SLOTS)
            .map(|i| {
                let mut all: Vec<u64> = ms[i.saturating_sub(2)..(i + 3).min(SLOTS)].concat();
                all.sort_unstable();
                at_rank(&all, p)
            })
            .collect()
    };
    let mut covered: Vec<Vec<&Sample>> = vec![Vec::new(); SLOTS];
    for sample in &scope.samples {
        let (from, to) = (slot(sample.from - scope.start, length), slot(sample.to - scope.start, length));
        covered[from..=to].iter_mut().for_each(|slot| slot.push(sample));
    }
    Series {
        slot_ms: length / SLOTS as f64,
        p50: near(0.5),
        p95: near(0.95),
        wire_bytes: wire,
        in_flight: in_flight(&scope.rows, scope.start, scope.end),
        heat,
        memory: covered.iter().map(|s| s.iter().filter_map(|s| scope.memory(s)).max()).collect(),
        cpu: covered.iter().map(|s| cpu_share(s.iter().copied())).collect(),
        late_frames: covered.iter().map(|s| frames(s).as_ref().and_then(late_share)).collect(),
    }
}
