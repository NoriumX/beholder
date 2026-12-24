pub mod persist;
pub mod screens;
pub mod source;
pub mod touch;
pub mod tree;
pub mod ui;

use bh_core::types::HttpRequest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    TestId,
    #[serde(skip)]
    ReadOnlyId,
    Desc,
    Text,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub id: String,
    pub kind: Kind,
    pub bounds: [f32; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignalRule {
    pub signal_host: String,
    pub signal_path: String,
    pub events: String,
    pub type_field: String,
    pub type_value: String,
    pub name_field: String,
    pub time_field: String,
    pub session_field: String,
}

impl Default for SignalRule {
    fn default() -> Self {
        SignalRule {
            signal_host: "api2.amplitude.com".into(),
            signal_path: "/2/httpapi".into(),
            events: "events".into(),
            type_field: "event_type".into(),
            type_value: "screen_viewed".into(),
            name_field: "event_properties.title".into(),
            time_field: "time".into(),
            session_field: "session_id".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub app: String,
    pub project: Option<String>,
    pub hosts: Vec<String>,
    pub taps: bool,
    pub ignore: Vec<String>,
    #[serde(flatten)]
    pub rule: SignalRule,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            app: String::new(),
            project: None,
            hosts: Vec::new(),
            taps: true,
            ignore: Vec::new(),
            rule: SignalRule::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScreenMap {
    pub version: u32,
    pub app: String,
    pub generated_at: u64,
    pub screens: Vec<Screen>,
    pub transitions: Vec<Transition>,
    pub sessions: Vec<Session>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Screen {
    pub name: String,
    pub navigator: Option<String>,
    pub visits: u64,
    pub first_seen: u64,
    pub last_seen: u64,
    pub elements: Vec<Element>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub read_only_ids: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Element {
    pub id: String,
    pub kind: Kind,
    pub taps: u64,
    pub bounds: Option<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Transition {
    pub from: String,
    pub to: String,
    pub count: u64,
    pub declared: bool,
    pub via: Vec<Via>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Via {
    pub element: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Session {
    pub id: u64,
    pub started_at: u64,
    pub ended_at: u64,
    pub device: String,
    pub new_screens: u64,
    pub new_taps: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Restart { time: f64 },
    Screen { time: f64, name: String },
    Tap { time: f64, element: Seen },
    Miss { time: f64, x: f32, y: f32 },
    Unlocated { time: f64 },
    Snapshot { time: f64, elements: Vec<Seen> },
}

impl Event {
    fn time(&self) -> f64 {
        match self {
            Event::Restart { time }
            | Event::Screen { time, .. }
            | Event::Tap { time, .. }
            | Event::Unlocated { time }
            | Event::Miss { time, .. }
            | Event::Snapshot { time, .. } => *time,
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Event::Restart { .. } => 0,
            Event::Screen { .. } => 1,
            Event::Snapshot { .. } => 2,
            Event::Tap { .. } | Event::Miss { .. } | Event::Unlocated { .. } => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: u64,
    pub ended_at: u64,
    pub device: String,
}

#[derive(Debug)]
pub struct Saved {
    pub path: PathBuf,
    pub map: ScreenMap,
}

const VERSION: u32 = 2;
const SUFFIX: &str = ".screenmap.json";
const VIA_WINDOW_MS: f64 = 10_000.0;
pub const GAP_MS: f64 = 60_000.0;
const UNRESOLVED_CAP: usize = 20;
pub const PROVISIONAL: &str = "(no screen view)";

#[derive(Debug, Error)]
pub enum SaveError {
    #[error("cannot access {0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("{0} is not a version 2 screen map, choose another file: {1}")]
    Foreign(PathBuf, String),
}

#[derive(Default)]
struct Accumulator {
    screens: BTreeMap<String, ScreenEntry>,
    transitions: BTreeMap<(String, String), TransitionEntry>,
    sessions: BTreeMap<u64, Session>,
}

#[derive(Default)]
struct ScreenEntry {
    navigator: Option<String>,
    visits: u64,
    first_seen: u64,
    last_seen: u64,
    elements: BTreeMap<(Kind, String), ElementEntry>,
    read_only_ids: BTreeSet<String>,
    unresolved: Vec<[f32; 2]>,
}

impl ScreenEntry {
    fn note(&mut self, elements: &[Seen]) {
        for element in elements {
            if element.kind == Kind::ReadOnlyId {
                self.read_only_ids.insert(element.id.clone());
                continue;
            }
            let held = self.elements.entry((element.kind, element.id.clone())).or_default();
            held.bounds = Some(element.bounds);
        }
    }

    fn miss(&mut self, point: [f32; 2]) {
        if !self.unresolved.contains(&point) {
            self.unresolved.push(point);
        }
        let excess = self.unresolved.len().saturating_sub(UNRESOLVED_CAP);
        self.unresolved.drain(..excess);
    }
}

#[derive(Default)]
struct ElementEntry {
    taps: u64,
    bounds: Option<[f32; 4]>,
}

#[derive(Default)]
struct TransitionEntry {
    count: u64,
    declared: bool,
    via: BTreeMap<String, u64>,
}

fn combine(sum: bool, a: u64, b: u64) -> u64 {
    if sum {
        a + b
    } else {
        a.max(b)
    }
}

impl Accumulator {
    fn seen(&mut self, name: &str, time: u64) {
        let entry = self.screens.entry(name.to_string()).or_default();
        if entry.first_seen == 0 || time < entry.first_seen {
            entry.first_seen = time;
        }
        entry.last_seen = entry.last_seen.max(time);
    }

    fn absorb(&mut self, map: ScreenMap, sum: bool) {
        for screen in map.screens {
            let entry = self.screens.entry(screen.name).or_default();
            entry.navigator = screen.navigator.or(entry.navigator.take());
            entry.visits = combine(sum, entry.visits, screen.visits);
            entry.first_seen = match (entry.first_seen, screen.first_seen) {
                (0, other) | (other, 0) => other,
                (a, b) => a.min(b),
            };
            entry.last_seen = entry.last_seen.max(screen.last_seen);
            entry.read_only_ids.extend(screen.read_only_ids);
            for element in screen.elements {
                let held = entry.elements.entry((element.kind, element.id)).or_default();
                held.taps = combine(sum, held.taps, element.taps);
                held.bounds = element.bounds.or(held.bounds);
            }
            for point in screen.unresolved {
                entry.miss(point);
            }
        }
        for transition in map.transitions {
            let entry = self.transitions.entry((transition.from, transition.to)).or_default();
            entry.count = combine(sum, entry.count, transition.count);
            entry.declared |= transition.declared;
            for via in transition.via {
                let count = entry.via.entry(via.element).or_default();
                *count = combine(sum, *count, via.count);
            }
        }
        for session in map.sessions {
            self.sessions.insert(session.id, session);
        }
    }

    fn finish(self, app: String, generated_at: u64) -> ScreenMap {
        let screens = self
            .screens
            .into_iter()
            .map(|(name, entry)| Screen {
                name,
                navigator: entry.navigator,
                visits: entry.visits,
                first_seen: entry.first_seen,
                last_seen: entry.last_seen,
                read_only_ids: entry.read_only_ids.into_iter()
                    .filter(|id| !entry.elements.contains_key(&(Kind::TestId, id.clone())))
                    .collect(),
                elements: entry
                    .elements
                    .into_iter()
                    .filter(|((kind, _), element)| element.taps > 0 || *kind == Kind::TestId)
                    .map(|((kind, id), element)| Element { id, kind, taps: element.taps, bounds: element.bounds })
                    .collect(),
                unresolved: entry.unresolved,
            })
            .collect();
        let transitions = self
            .transitions
            .into_iter()
            .map(|((from, to), entry)| Transition {
                from,
                to,
                count: entry.count,
                declared: entry.declared,
                via: entry.via.into_iter().map(|(element, count)| Via { element, count }).collect(),
            })
            .collect();
        ScreenMap {
            version: VERSION,
            app,
            generated_at,
            screens,
            transitions,
            sessions: self.sessions.into_values().collect(),
        }
    }
}

fn is_signal(request: &HttpRequest, rule: &SignalRule) -> bool {
    request.host.eq_ignore_ascii_case(&rule.signal_host) && request.path == rule.signal_path
}

fn lookup<'a>(value: &'a Value, dotted: &str) -> Option<&'a Value> {
    dotted.split('.').try_fold(value, |value, key| value.get(key))
}

pub fn kept(signals: Vec<(f64, String)>, ignore: &[String]) -> Vec<(f64, String)> {
    signals.into_iter().filter(|(_, name)| !ignore.iter().any(|ignored| ignored.trim() == name)).collect()
}

#[derive(Default)]
pub struct SignalBatch {
    pub views: Vec<(f64, String)>,
    pub single_session: Option<i64>,
}

pub fn signals(request: &HttpRequest, rule: &SignalRule) -> Vec<(f64, String)> {
    signal_batch(request, rule).map_or_else(Vec::new, |batch| batch.views)
}

pub fn signal_batch(request: &HttpRequest, rule: &SignalRule) -> Option<SignalBatch> {
    if !is_signal(request, rule) {
        return None;
    }
    let mut batch = SignalBatch::default();
    let Some(body) = request.body.as_ref() else { return Some(batch) };
    let Ok(data) = serde_json::from_str::<Value>(&body.text) else { return Some(batch) };
    let Some(items) = lookup(&data, &rule.events).and_then(Value::as_array) else { return Some(batch) };
    if let [item] = items.as_slice() {
        if !body.truncated {
            batch.single_session = lookup(item, &rule.session_field).and_then(Value::as_i64).filter(|id| *id > 0);
        }
    }
    for item in items {
        if lookup(item, &rule.type_field).and_then(Value::as_str) != Some(rule.type_value.as_str()) {
            continue;
        }
        let name = lookup(item, &rule.name_field).and_then(Value::as_str).map(str::trim);
        let time = lookup(item, &rule.time_field).and_then(Value::as_f64);
        if let (Some(name), Some(time)) = (name, time) {
            if !name.is_empty() {
                batch.views.push((time, name.to_string()));
            }
        }
    }
    Some(batch)
}

pub fn app_sessions(request: &HttpRequest, rule: &SignalRule) -> Vec<(f64, i64)> {
    if !is_signal(request, rule) {
        return Vec::new();
    }
    let Some(body) = request.body.as_ref() else { return Vec::new() };
    let Ok(body) = serde_json::from_str::<Value>(&body.text) else { return Vec::new() };
    let Some(items) = lookup(&body, &rule.events).and_then(Value::as_array) else { return Vec::new() };
    let mut sessions: Vec<(f64, i64)> = items
        .iter()
        .filter_map(|item| {
            let time = lookup(item, &rule.time_field).and_then(Value::as_f64)?;
            let session = lookup(item, &rule.session_field).and_then(Value::as_i64)?;
            Some((time, session))
        })
        .collect();
    sessions.sort_by(|a, b| a.0.total_cmp(&b.0));
    sessions
}

const RECOGNIZE_SHARE: f32 = 0.6;
const BELONG_SHARE: f32 = 0.5;

fn own_ids(elements: &[Seen]) -> Vec<&str> {
    elements
        .iter()
        .filter(|element| element.kind == Kind::TestId && !element.id.contains(':'))
        .map(|element| element.id.as_str())
        .collect()
}

fn belongs(map: &Accumulator, known: Option<&ScreenMap>, current: Option<&str>, elements: &[Seen]) -> bool {
    let ids = own_ids(elements);
    let Some(name) = current.filter(|_| ids.len() >= 2) else { return true };
    let accumulated = map.screens.get(name);
    let saved = known.and_then(|known| known.screens.iter().find(|screen| screen.name == name));
    let has = |id: &str| {
        accumulated.is_some_and(|screen| screen.elements.contains_key(&(Kind::TestId, id.to_string())))
            || saved.is_some_and(|screen| screen.elements.iter().any(|element| element.kind == Kind::TestId && element.id == id))
    };
    let empty = accumulated.is_none_or(|screen| screen.elements.is_empty()) && saved.is_none_or(|screen| screen.elements.is_empty());
    empty || ids.iter().filter(|id| has(id)).count() as f32 >= ids.len() as f32 * BELONG_SHARE
}

pub fn recognize(known: &ScreenMap, elements: &[Seen]) -> Option<String> {
    match best_matches(known, elements).as_slice() {
        [name] => Some(name.to_string()),
        _ => None,
    }
}

fn best_matches<'a>(known: &'a ScreenMap, elements: &[Seen]) -> Vec<&'a str> {
    let ids = own_ids(elements);
    if ids.len() < 2 {
        return Vec::new();
    }
    let mut best = 2;
    let mut matches = Vec::new();
    for screen in known.screens.iter().filter(|screen| screen.name != PROVISIONAL) {
        let shared = ids
            .iter()
            .filter(|id| screen.elements.iter().any(|element| element.kind == Kind::TestId && element.id == **id))
            .count();
        if shared < best || (shared as f32) < ids.len() as f32 * RECOGNIZE_SHARE {
            continue;
        }
        if shared > best {
            matches.clear();
            best = shared;
        }
        matches.push(screen.name.as_str());
    }
    matches
}

pub fn latest_screen(request: &HttpRequest, rule: &SignalRule) -> Option<String> {
    signals(request, rule).into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, name)| name)
}

fn millis(time: f64) -> u64 {
    time.max(0.0) as u64
}

pub fn observe(events: &[Event], app: &str, session: &SessionInfo) -> ScreenMap {
    observe_known(events, app, session, None)
}

pub fn observe_known(events: &[Event], app: &str, session: &SessionInfo, known: Option<&ScreenMap>) -> ScreenMap {
    observe_with(events, app, session, known, true)
}

fn observe_with(events: &[Event], app: &str, session: &SessionInfo, known: Option<&ScreenMap>, learn: bool) -> ScreenMap {
    let mut ordered: Vec<&Event> = events.iter().collect();
    ordered.sort_by(|a, b| a.time().total_cmp(&b.time()).then(a.rank().cmp(&b.rank())));

    let mut map = Accumulator::default();
    let mut current: Option<String> = None;
    let mut last_signal = 0.0;
    let mut tapped_since_signal = false;
    let mut last_tap: Option<(f64, String)> = None;
    let mut touched: Option<f64> = None;
    let mut held: Vec<&[Seen]> = Vec::new();
    let mut foreign = false;
    let named = ordered.iter().any(|event| matches!(event, Event::Screen { .. }));
    let first_screen = ordered.iter().position(|event| matches!(event, Event::Screen { .. })).unwrap_or(ordered.len());
    let touched_at = ordered[..first_screen].iter().find(|event| matches!(event, Event::Tap { .. } | Event::Miss { .. }));
    let recognized = touched_at.and_then(|first| {
        let shown = ordered[..first_screen].iter().rev().find_map(|event| match event {
            Event::Snapshot { time, elements } if *time <= first.time() => Some(elements),
            _ => None,
        })?;
        let matches = known.map(|map| best_matches(map, shown)).unwrap_or_default();
        let name = match matches.as_slice() {
            [name] => name.to_string(),
            [] => {
                let learned = (learn && named).then(|| observe_with(events, app, session, None, false))?;
                recognize(&learned, shown)?
            }
            _ => return None,
        };
        Some((first.time(), name))
    });
    if let Some((at, name)) = recognized {
        map.screens.entry(name.clone()).or_default().visits += 1;
        map.seen(&name, millis(at));
        current = Some(name);
    } else if let Some(first) = touched_at.filter(|_| !named) {
        let last = ordered.last().map_or(first.time(), |event| event.time());
        map.screens.entry(PROVISIONAL.to_string()).or_default().visits = 1;
        map.seen(PROVISIONAL, millis(first.time()));
        map.seen(PROVISIONAL, millis(last));
        current = Some(PROVISIONAL.to_string());
    }
    for event in ordered {
        if touched.is_some_and(|at| event.time() - at > VIA_WINDOW_MS) {
            touched = None;
            settle(&mut map, current.as_deref(), &mut held);
        }
        match event {
            Event::Restart { .. } => {
                settle(&mut map, current.as_deref(), &mut held);
                foreign = false;
                current = None;
                last_tap = None;
                touched = None;
                tapped_since_signal = false;
            }
            Event::Screen { time, name } => {
                if current.as_deref() != Some(name.as_str()) {
                    map.screens.entry(name.clone()).or_default().visits += 1;
                    if let Some(from) = &current {
                        if time - last_signal <= GAP_MS || tapped_since_signal {
                            let transition = map.transitions.entry((from.clone(), name.clone())).or_default();
                            transition.count += 1;
                            if let Some((_, element)) = last_tap.as_ref().filter(|(at, _)| time - at <= VIA_WINDOW_MS) {
                                *transition.via.entry(element.clone()).or_default() += 1;
                            }
                        }
                    }
                    current = Some(name.clone());
                    last_tap = None;
                    touched = None;
                    foreign = false;
                    settle(&mut map, current.as_deref(), &mut held);
                }
                map.seen(name, millis(*time));
                last_signal = *time;
                tapped_since_signal = false;
            }
            Event::Tap { time, element } => {
                settle(&mut map, current.as_deref(), &mut held);
                last_tap = Some((*time, element.id.clone()));
                tapped_since_signal = true;
                touched = Some(*time);
                if foreign {
                    continue;
                }
                let Some(screen) = current.as_ref().and_then(|name| map.screens.get_mut(name)) else { continue };
                let entry = screen.elements.entry((element.kind, element.id.clone())).or_default();
                entry.taps += 1;
                entry.bounds = Some(element.bounds);
            }
            Event::Unlocated { .. } => {
                last_tap = None;
            }
            Event::Miss { time, x, y } => {
                settle(&mut map, current.as_deref(), &mut held);
                last_tap = None;
                tapped_since_signal = true;
                touched = Some(*time);
                if foreign {
                    continue;
                }
                let Some(screen) = current.as_ref().and_then(|name| map.screens.get_mut(name)) else { continue };
                screen.miss([*x, *y]);
            }
            Event::Snapshot { time, elements } => {
                if belongs(&map, known, current.as_deref(), elements) {
                    foreign = false;
                    held.push(elements);
                    if touched.is_none() {
                        settle(&mut map, current.as_deref(), &mut held);
                    }
                    continue;
                }
                let Some(name) = known.and_then(|known| recognize(known, elements)).filter(|name| current.as_ref() != Some(name)) else {
                    foreign = true;
                    continue;
                };
                settle(&mut map, current.as_deref(), &mut held);
                map.screens.entry(name.clone()).or_default().visits += 1;
                if let Some(from) = &current {
                    let transition = map.transitions.entry((from.clone(), name.clone())).or_default();
                    transition.count += 1;
                    if let Some((_, element)) = last_tap.as_ref().filter(|(at, _)| time - at <= VIA_WINDOW_MS) {
                        *transition.via.entry(element.clone()).or_default() += 1;
                    }
                }
                map.seen(&name, millis(*time));
                if let Some(screen) = map.screens.get_mut(&name) {
                    screen.note(elements);
                }
                current = Some(name);
                last_tap = None;
                touched = None;
                foreign = false;
            }
        }
    }
    settle(&mut map, current.as_deref(), &mut held);

    let new_screens = map.screens.values().filter(|s| s.visits > 0).count() as u64;
    let new_taps = map.screens.values().flat_map(|s| s.elements.values()).filter(|e| e.taps > 0).count() as u64;
    map.sessions.insert(
        session.id,
        Session {
            id: session.id,
            started_at: session.id,
            ended_at: session.ended_at,
            device: session.device.clone(),
            new_screens,
            new_taps,
        },
    );
    map.finish(app.to_string(), session.ended_at)
}

fn settle(map: &mut Accumulator, current: Option<&str>, held: &mut Vec<&[Seen]>) {
    let mut screen = current.and_then(|name| map.screens.get_mut(name));
    for elements in held.drain(..) {
        if let Some(screen) = screen.as_deref_mut() {
            screen.note(elements);
        }
    }
}

fn is_new_screen(base: &ScreenMap, screen: &Screen) -> bool {
    screen.visits > 0 && !base.screens.iter().any(|b| b.name == screen.name && b.visits > 0)
}

fn is_new_tap(base: &ScreenMap, screen: &Screen, element: &Element) -> bool {
    element.taps > 0
        && !base.screens.iter().filter(|b| b.name == screen.name).any(|b| {
            b.elements.iter().any(|e| e.id == element.id && e.kind == element.kind && e.taps > 0)
        })
}

pub fn add(base: ScreenMap, mut session: ScreenMap) -> ScreenMap {
    let new_screens = session.screens.iter().filter(|s| is_new_screen(&base, s)).count() as u64;
    let new_taps = session
        .screens
        .iter()
        .map(|s| s.elements.iter().filter(|e| is_new_tap(&base, s, e)).count() as u64)
        .sum();
    for row in &mut session.sessions {
        row.new_screens = new_screens;
        row.new_taps = new_taps;
    }
    let app = if session.app.is_empty() { base.app.clone() } else { session.app.clone() };
    let generated_at = base.generated_at.max(session.generated_at);
    let mut map = Accumulator::default();
    map.absorb(base, true);
    map.absorb(session, true);
    map.finish(app, generated_at)
}

pub fn merge(previous: ScreenMap, next: ScreenMap) -> ScreenMap {
    let app = if next.app.is_empty() { previous.app.clone() } else { next.app.clone() };
    let generated_at = next.generated_at;
    let mut map = Accumulator::default();
    map.absorb(previous, false);
    map.absorb(next, false);
    map.finish(app, generated_at)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Arrival {
    pub from: String,
    pub tap: Option<String>,
}

#[derive(Default)]
pub struct Navigation {
    pub steps: BTreeMap<String, Vec<String>>,
    pub arrivals: BTreeMap<String, Arrival>,
}

pub fn steps(map: &ScreenMap) -> BTreeMap<String, Vec<String>> {
    navigation(map).steps
}

pub fn navigation(map: &ScreenMap) -> Navigation {
    let launch = if map.app.is_empty() { "launch app".to_string() } else { format!("launch {}", map.app) };
    let seen: Vec<&Transition> = map.transitions.iter().filter(|t| t.count > 0).collect();
    let mut result = Navigation::default();
    let seen_screens: Vec<&Screen> = map.screens.iter().filter(|s| s.first_seen > 0).collect();
    let roots: Vec<&Screen> = seen_screens
        .iter()
        .copied()
        .filter(|s| !seen.iter().any(|t| t.to == s.name && t.from != s.name))
        .collect();
    let pool = if roots.is_empty() { seen_screens } else { roots };
    let Some(entry) = pool
        .into_iter()
        .min_by(|a, b| a.first_seen.cmp(&b.first_seen).then_with(|| a.name.cmp(&b.name)))
    else {
        return result;
    };

    result.steps.insert(entry.name.clone(), vec![launch]);
    let mut queue = VecDeque::from([entry.name.clone()]);
    while let Some(from) = queue.pop_front() {
        let path = result.steps[&from].clone();
        for transition in seen.iter().filter(|t| t.from == from) {
            if result.steps.contains_key(&transition.to) {
                continue;
            }
            let tap = transition
                .via
                .iter()
                .max_by(|a, b| a.count.cmp(&b.count).then_with(|| b.element.cmp(&a.element)))
                .map(|via| via.element.clone());
            let step = tap.as_ref()
                .map(|id| format!("tap {id}"))
                .unwrap_or_else(|| format!("wait {}", transition.to));
            let mut next = path.clone();
            next.push(step);
            result.arrivals.insert(transition.to.clone(), Arrival { from: from.clone(), tap });
            result.steps.insert(transition.to.clone(), next);
            queue.push_back(transition.to.clone());
        }
    }
    result
}

fn screenmap_path(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("app");
    let stem = name.strip_suffix(".json").unwrap_or(name);
    let stem = stem.strip_suffix(".screenmap").unwrap_or(stem);
    path.with_file_name(format!("{stem}{SUFFIX}"))
}

fn read_existing(path: &Path) -> Result<Option<ScreenMap>, SaveError> {
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(SaveError::Io(path.into(), e)),
    };
    let foreign = |reason: String| SaveError::Foreign(path.into(), reason);
    let map: ScreenMap = serde_json::from_slice(&raw).map_err(|e| foreign(e.to_string()))?;
    if map.version != VERSION {
        return Err(foreign(format!("version {}", map.version)));
    }
    Ok(Some(map))
}

fn write_atomic(path: &Path, map: &ScreenMap) -> Result<(), SaveError> {
    let io = |e| SaveError::Io(path.into(), e);
    let mut body = serde_json::to_string_pretty(map).map_err(|e| io(e.into()))?;
    body.push('\n');
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&temporary, body)
        .and_then(|()| std::fs::rename(&temporary, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&temporary);
            io(e)
        })
}

pub fn save(path: &Path, map: ScreenMap) -> Result<Saved, SaveError> {
    let path = screenmap_path(path);
    let map = match read_existing(&path)? {
        Some(previous) => {
            let mut merged = merge(previous.clone(), map);
            let generated_at = std::mem::replace(&mut merged.generated_at, previous.generated_at);
            if merged == previous {
                return Ok(Saved { path, map: previous });
            }
            merged.generated_at = generated_at;
            merged
        }
        None => map,
    };
    write_atomic(&path, &map)?;
    Ok(Saved { path, map })
}

#[cfg(test)]
mod tests;
