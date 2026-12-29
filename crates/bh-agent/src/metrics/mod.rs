mod audit;
mod evidence;
pub use evidence::{Asset, Failure};
pub mod device;
mod report;
#[cfg(test)]
mod tests;

pub use audit::Finding;
pub use report::*;

use bh_core::types::{BodyCapture, Header, HttpRequest, HttpResponse, Timing};
use device::{AppEvent, Reading, Sample};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

const MAX_ROWS: usize = 20_000;
const MAX_SAMPLES: usize = 20_000;
const MAX_EVENTS: usize = 500;
const MAX_MARKS: usize = 5_000;
const CLOCK_READINGS: usize = 8;
const CLOCK_STEP_MS: f64 = 250.0;
const CLOCK_JUMP_MS: f64 = 10_000.0;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionTotals {
    pub count: u64,
    pub failed: u64,
    pub wire_bytes_in: u64,
    pub bytes_out: u64,
}

impl SessionTotals {
    fn add(&mut self, other: &SessionTotals) {
        self.count += other.count;
        self.failed += other.failed;
        self.wire_bytes_in += other.wire_bytes_in;
        self.bytes_out += other.bytes_out;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Json,
    Text,
    Image,
    Video,
    Audio,
    Other,
}

impl Kind {
    const ALL: [Kind; 6] = [Kind::Json, Kind::Text, Kind::Image, Kind::Video, Kind::Audio, Kind::Other];

    fn of(mime: &str) -> Kind {
        let mime = mime.to_ascii_lowercase();
        if mime.contains("json") {
            Kind::Json
        } else if mime.starts_with("image/") {
            Kind::Image
        } else if mime.starts_with("video/") || mime.contains("mpegurl") {
            Kind::Video
        } else if mime.starts_with("audio/") {
            Kind::Audio
        } else if mime.starts_with("text/") || mime.contains("javascript") || mime.contains("xml") {
            Kind::Text
        } else {
            Kind::Other
        }
    }

    fn compresses(self) -> bool {
        matches!(self, Kind::Json | Kind::Text)
    }
}

#[derive(Debug, Clone)]
struct Row {
    id: u64,
    device: usize,
    t: f64,
    end: Option<f64>,
    ms: Option<u64>,
    wait: u64,
    down: u64,
    status: u16,
    failed: bool,
    method: String,
    host: String,
    path: String,
    url: u64,
    body: Option<u64>,
    mime: String,
    policy: &'static str,
    wire: u64,
    decoded: u64,
    up: u64,
    kind: Kind,
    compressed: bool,
    max_age: Option<u64>,
    signal: bool,
}

impl Row {
    fn repeats(&self, previous: &Self) -> bool {
        self.status == 200 && previous.status == 200 && self.wire > 0
            && previous.end.is_some_and(|end| end <= self.t)
            && previous.policy != "no-store" && self.policy != "no-store"
            && self.body.is_some() && self.body == previous.body
    }

    fn endpoint(&self) -> (&str, &str, &str) {
        (&self.method, &self.host, &self.path)
    }
}

#[derive(Debug, Clone)]
struct Mark {
    device: usize,
    batch_lead: f64,
    clock: usize,
    at: f64,
    name: String,
}

#[derive(Debug, Default)]
struct Clock {
    offsets: Vec<f64>,
    recent: VecDeque<f64>,
}

impl Clock {
    fn current(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    fn offset(&self, clock: usize) -> f64 {
        self.offsets.get(clock).copied().unwrap_or(0.0)
    }

    fn read(&mut self, seen: f64, restarted: bool) -> f64 {
        let moved = restarted || self.offsets.last().is_some_and(|last| (seen - last).abs() > CLOCK_JUMP_MS);
        if moved {
            self.recent.clear();
        }
        self.recent.push_back(seen);
        if self.recent.len() > CLOCK_READINGS {
            self.recent.pop_front();
        }
        let lowest = self.recent.iter().copied().fold(f64::INFINITY, f64::min);
        let steady = self.recent.len() == CLOCK_READINGS;
        match self.offsets.last_mut() {
            Some(last) if !moved && !(steady && lowest > *last + CLOCK_STEP_MS) => *last = last.min(lowest),
            _ => self.offsets.push(lowest),
        }
        self.offset(self.current())
    }
}

#[derive(Debug, Default)]
struct Device {
    build: Option<Build>,
    name: String,
    serial: String,
    totals: SessionTotals,
    clock: Clock,
    note: Option<String>,
    last: Option<Reading>,
}

#[derive(Default)]
pub struct Recorder {
    devices: Vec<Device>,
    names: HashMap<String, String>,
    builds: HashMap<String, Build>,
    rows: VecDeque<Row>,
    marks: Vec<Mark>,
    samples: VecDeque<Sample>,
    events: VecDeque<AppEvent>,
}

fn hash(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn header<'a>(headers: &'a [Header], name: &str) -> Option<&'a str> {
    headers.iter().find(|h| h.name.eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

fn max_age(headers: &[Header]) -> Option<u64> {
    let value = header(headers, "cache-control")?.to_ascii_lowercase();
    if value.contains("no-store") || value.contains("no-cache") {
        return None;
    }
    value
        .split(',')
        .find_map(|part| part.trim().strip_prefix("max-age=")?.parse().ok())
        .filter(|age| *age > 0)
}

fn is_id(part: &str) -> bool {
    let hex = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit());
    let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let uuid = || {
        let groups: Vec<&str> = part.split('-').collect();
        groups.len() == 5 && groups.iter().zip([8, 4, 4, 4, 12]).all(|(g, n)| g.len() == n && hex(g))
    };
    digits || (part.len() >= 16 && hex(part)) || uuid()
}

pub fn fold_path(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<String> = path
        .split('/')
        .map(|part| match part.rsplit_once('.') {
            _ if is_id(part) => ":id".to_string(),
            Some((stem, ext)) if is_id(stem) => format!(":id.{ext}"),
            _ => part.to_string(),
        })
        .collect();
    parts.join("/")
}

fn body_hash(body: &BodyCapture) -> u64 {
    hash((body.size, &body.text, &body.data_b64))
}

impl Recorder {
    fn device(&mut self, serial: &str) -> usize {
        let name = self.names.get(serial).cloned().unwrap_or_else(|| serial.to_string());
        if let Some(at) = self.devices.iter().position(|d| d.name == name) {
            if self.devices[at].serial != serial {
                self.devices[at].serial = serial.to_string();
            }
            return at;
        }
        self.devices.push(Device { name, serial: serial.to_string(), ..Default::default() });
        self.devices.len() - 1
    }

    pub fn name_device(&mut self, serial: &str, name: &str) {
        self.names.insert(serial.to_string(), name.to_string());
        self.builds.remove(serial);
    }

    pub fn lab_build(&mut self, serial: &str, package: &str, version: &str, code: u32) {
        self.builds.insert(serial.into(), Build { package: package.into(), version: version.into(), code });
    }

    pub fn clear(&mut self) {
        *self = Recorder { names: std::mem::take(&mut self.names), builds: std::mem::take(&mut self.builds), ..Default::default() };
    }

    pub fn totals(&self) -> SessionTotals {
        let mut sum = SessionTotals::default();
        self.devices.iter().for_each(|d| sum.add(&d.totals));
        sum
    }

    pub fn started(&mut self, id: u64, request: &HttpRequest, serial: Option<&str>, signals: Option<Vec<(f64, String)>>) {
        let device = self.device(serial.unwrap_or_default());
        let build = self.builds.get(serial.unwrap_or_default());
        let d = &mut self.devices[device];
        if d.totals.count == 0 {
            d.build = build.cloned();
        } else if d.build.as_ref() != build {
            d.build = None;
        }
        let up = request.body.as_ref().map_or(0, |b| b.size as u64);
        self.devices[device].totals.count += 1;
        self.devices[device].totals.bytes_out += up;
        self.rows.push_back(Row {
            id,
            device,
            t: request.started_at,
            end: None,
            ms: None,
            wait: 0,
            down: 0,
            status: 0,
            failed: false,
            method: request.method.clone(),
            host: request.host.clone(),
            path: fold_path(&request.path),
            url: hash((&request.method, &request.url)),
            body: None,
            mime: String::new(),
            policy: "missing",
            wire: 0,
            decoded: 0,
            up,
            kind: Kind::Other,
            compressed: false,
            max_age: None,
            signal: signals.is_some(),
        });
        if self.rows.len() > MAX_ROWS {
            self.rows.pop_front();
        }
        let clock = self.devices[device].clock.current();
        let signals = signals.unwrap_or_default();
        let batch_lead = signals.iter().map(|(at, _)| at - request.started_at).fold(f64::NEG_INFINITY, f64::max);
        for (at, name) in signals {
            if !self.marks.iter().rev().any(|m| m.device == device && m.at == at && m.name == name) {
                self.marks.push(Mark { device, clock, at, name, batch_lead });
            }
        }
        if self.marks.len() > MAX_MARKS {
            self.marks.sort_by(|a, b| a.at.total_cmp(&b.at));
            self.marks.drain(..MAX_MARKS / 10);
        }
    }

    pub fn completed(&mut self, id: u64, response: &HttpResponse, timing: &Timing) {
        let Some(row) = self.rows.iter_mut().rev().find(|r| r.id == id) else { return };
        let body = response.body.as_ref();
        let mime = body.and_then(|b| b.mime.as_deref()).or_else(|| header(&response.headers, "content-type"));
        let mime = mime.unwrap_or_default();
        let wire = body.map_or(0, |b| b.wire_size.unwrap_or(b.size) as u64);
        let failed = response.status >= 400;
        let totals = &mut self.devices[row.device].totals;
        totals.wire_bytes_in = totals.wire_bytes_in + wire - row.wire;
        totals.failed = totals.failed + u64::from(failed) - u64::from(row.failed);
        let streams = response.status == 101 || mime.starts_with("text/event-stream");
        row.ms = timing.total_ms.filter(|_| !streams);
        row.wait = timing.ttfb_ms.unwrap_or(0);
        row.down = timing.download_ms.unwrap_or(0);
        row.end = Some(timing.total_ms.map_or(response.ended_at, |ms| row.t + ms as f64));
        row.status = response.status;
        row.failed = failed;
        row.wire = wire;
        row.decoded = body.map_or(0, |b| b.size as u64);
        row.body = body.filter(|b| !b.truncated && (!b.is_binary || b.data_b64.is_some())).map(body_hash);
        row.mime = mime.split(';').next().unwrap_or_default().trim().chars().take(96).collect::<String>().to_ascii_lowercase();
        row.kind = Kind::of(mime);
        row.compressed = header(&response.headers, "content-encoding")
            .is_some_and(|v| !v.trim().is_empty() && !v.trim().eq_ignore_ascii_case("identity"));
        row.max_age = max_age(&response.headers);
        row.policy = evidence::cache_policy(&response.headers, row.max_age);
    }

    pub fn failed(&mut self, id: u64, at: f64) {
        let Some(row) = self.rows.iter_mut().rev().find(|r| r.id == id) else { return };
        if !row.failed {
            self.devices[row.device].totals.failed += 1;
        }
        row.failed = true;
        row.end = row.end.or(Some(at));
    }

    pub fn reading(&mut self, serial: &str, mut reading: Reading) {
        let at = self.device(serial);
        let device = &mut self.devices[at];
        let restarted = device.last.as_ref().is_some_and(|last| reading.total < last.total);
        reading.at = reading.device_clock - device.clock.read(reading.device_clock - reading.at, restarted);
        device.note = None;
        let sample = Sample::between(at, device.last.as_ref(), &reading);
        device.last = Some(reading);
        self.samples.push_back(sample);
        if self.samples.len() > MAX_SAMPLES {
            self.samples.pop_front();
        }
    }

    pub fn app_note(&mut self, serial: &str, note: &str) {
        let at = self.device(serial);
        self.devices[at].note = Some(note.to_string());
    }

    pub fn app_event(&mut self, serial: &str, mut event: AppEvent) {
        event.device = self.device(serial);
        event.clock = self.devices[event.device].clock.current();
        let twin = self.events.iter().rev().take(8).any(|e| {
            e.device == event.device && e.kind == event.kind && (e.at - event.at).abs() < 5.0
        });
        if twin {
            return;
        }
        self.events.push_back(event);
        if self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
    }
}
