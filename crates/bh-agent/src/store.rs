use bh_core::types::{HttpExchange, Timing, TrafficEvent};
use bh_console::LogLine;
use serde_json::{json, Value};
use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub struct AgentLimits {
    pub ring_requests: usize,
    pub console_lines: usize,
    pub max_body_chars: usize,
}

impl Default for AgentLimits {
    fn default() -> Self {
        AgentLimits { ring_requests: 5000, console_lines: 200, max_body_chars: 2048 }
    }
}

#[derive(Default)]
pub struct Focus {
    pub serial: Option<String>,
    pub avd: Option<String>,
    pub capture_on: bool,
    pub app: Option<String>,
}

#[derive(Clone)]
pub enum StatusFilter {
    Failed,
    All,
}

impl Default for StatusFilter {
    fn default() -> Self {
        StatusFilter::Failed
    }
}

impl StatusFilter {
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("all") => StatusFilter::All,
            _ => StatusFilter::Failed,
        }
    }
}

#[derive(Clone)]
pub struct ReqQuery {
    pub status: StatusFilter,
    pub search: Option<String>,
    pub host: Option<String>,
    pub since_id: u64,
    pub limit: usize,
    pub serial: Option<String>,
}

impl Default for ReqQuery {
    fn default() -> Self {
        ReqQuery { status: StatusFilter::Failed, search: None, host: None, since_id: 0, limit: 50, serial: None }
    }
}

#[derive(Clone)]
pub struct ConsoleQuery {
    pub min_level: Option<String>,
    pub search: Option<String>,
    pub limit: usize,
}

impl Default for ConsoleQuery {
    fn default() -> Self {
        ConsoleQuery { min_level: None, search: None, limit: 100 }
    }
}

pub fn is_failed(ex: &HttpExchange) -> bool {
    match &ex.response {
        Some(r) => r.status >= 400,
        None => ex.error.is_some(),
    }
}

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize)]
pub struct SessionTotals {
    pub count: u64,
    pub failed: u64,
    pub wire_bytes_in: u64,
    pub bytes_out: u64,
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct DomainStat {
    pub host: String,
    pub count: u64,
    pub failed: u64,
    pub wire_bytes_in: u64,
    pub bytes_out: u64,
    pub p95_ms: Option<u64>,
}

fn wire_bytes_in(ex: &HttpExchange) -> u64 {
    ex.response
        .as_ref()
        .and_then(|r| r.body.as_ref())
        .map(|b| b.wire_size.unwrap_or(b.size) as u64)
        .unwrap_or(0)
}

fn percentile(sorted: &[u64], p: u64) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = ((p as f64 / 100.0) * sorted.len() as f64).ceil() as usize;
    Some(sorted[rank.saturating_sub(1).min(sorted.len() - 1)])
}

pub fn top_domains<'a>(
    exchanges: impl IntoIterator<Item = &'a HttpExchange>,
    limit: usize,
) -> Vec<DomainStat> {
    use std::collections::BTreeMap;
    let mut acc: BTreeMap<String, (u64, u64, u64, u64, Vec<u64>)> = BTreeMap::new();
    for ex in exchanges {
        let entry = acc.entry(ex.request.host.clone()).or_default();
        entry.0 += 1;
        if is_failed(ex) {
            entry.1 += 1;
        }
        entry.2 += wire_bytes_in(ex);
        entry.3 += ex.request.body.as_ref().map(|b| b.size as u64).unwrap_or(0);
        if let Some(t) = ex.timing.total_ms {
            entry.4.push(t);
        }
    }
    let mut rows: Vec<DomainStat> = acc
        .into_iter()
        .map(|(host, mut e)| {
            e.4.sort_unstable();
            DomainStat {
                host,
                count: e.0,
                failed: e.1,
                wire_bytes_in: e.2,
                bytes_out: e.3,
                p95_ms: percentile(&e.4, 95),
            }
        })
        .collect();
    rows.sort_by(|a, b| b.wire_bytes_in.cmp(&a.wire_bytes_in).then(a.host.cmp(&b.host)));
    rows.truncate(limit);
    rows
}

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize)]
pub struct AgentConnections {
    pub active: u64,
    pub last_seen_ms: Option<u64>,
    pub total: u64,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

type ScreenmapOptions = Box<dyn Fn() -> bh_screenmap::Options + Send + Sync>;
type ScreenHook = Box<dyn Fn(String, u64) + Send + Sync>;
type LabDir = Box<dyn Fn() -> Option<PathBuf> + Send + Sync>;
type DbPuller = Box<dyn Fn(&str, &str, Option<&str>) -> Result<Value, String> + Send + Sync>;
type LabRunner = (Box<dyn Fn() -> bool + Send + Sync>, Box<dyn Fn(Value) -> Result<(), String> + Send + Sync>);
pub type UiTreeRead = (Vec<bh_screenmap::tree::UiNode>, Option<String>);
type UiTreeReader = Box<dyn Fn(&str, bool) -> Result<UiTreeRead, String> + Send + Sync>;

const SOURCE_TTL: std::time::Duration = std::time::Duration::from_secs(10);

struct SourceRead {
    project: String,
    at: std::time::Instant,
    result: Result<bh_screenmap::ScreenMap, String>,
}

const EVENT_CAP: usize = 50_000;
const EVENT_SLACK: usize = 500;
const MAX_SESSION_ROWS: usize = 20;
const SHOTS: usize = 5;

fn stored_shots(screens: &std::path::Path, map: &bh_screenmap::ScreenMap) -> Vec<String> {
    let mut seen: Vec<&bh_screenmap::Screen> = map
        .screens
        .iter()
        .filter(|s| bh_screenmap::screens::screen_file(screens, &map.app, &s.name).is_file())
        .collect();
    seen.sort_by(|a, b| b.last_seen.cmp(&a.last_seen).then(a.name.cmp(&b.name)));
    seen.into_iter().take(SHOTS).map(|s| s.name.clone()).collect()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenMapStatus {
    pub map: bh_screenmap::ScreenMap,
    pub project_error: Option<String>,
    pub steps: std::collections::BTreeMap<String, Vec<String>>,
    pub arrivals: std::collections::BTreeMap<String, bh_screenmap::Arrival>,
    pub live: bool,
    pub session_started_at: Option<u64>,
    pub tap_error: Option<String>,
    pub signal_warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSummary {
    pub app: String,
    pub screens: usize,
    pub transitions: usize,
    pub elements: usize,
    pub sessions: usize,
    pub last_seen: u64,
    pub live: bool,
    pub shots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRow {
    pub app: String,
    pub id: u64,
    pub started_at: u64,
    pub ended_at: u64,
    pub device: String,
    pub new_screens: u64,
    pub new_taps: u64,
}

struct ScreenSession {
    id: u64,
    device: String,
    package: Option<String>,
    events: Vec<bh_screenmap::Event>,
    case_start: Option<(u64,usize)>,
    base: Option<bh_screenmap::ScreenMap>,
    base_loaded: bool,
    dirty: bool,
    fixed_app: Option<String>,
    unmapped_taps: u64,
    app_session: Option<i64>,
    version: u64,
    live: Option<LiveCache>,
}

struct LiveCache {
    version: u64,
    app: String,
    map: bh_screenmap::ScreenMap,
}

#[derive(Default)]
struct ScreenState {
    session: Option<ScreenSession>,
    noted: Option<String>,
    clock: f64,
    tap_error: Option<String>,
}

fn resolve_app(state: &ScreenState, configured: String, focus: Option<String>) -> String {
    if let Some(app) = state.session.as_ref().and_then(|s| s.fixed_app.clone()) {
        return app;
    }
    let package = state.session.as_ref().and_then(|s| s.package.clone());
    [Some(configured), package, focus, state.noted.clone()]
        .into_iter()
        .flatten()
        .find(|app| !app.is_empty())
        .unwrap_or_default()
}

const WARNING_TAPS: usize = 5;
const WARNING_SPAN_MS: f64 = 15_000.0;

fn signal_warning(session: &ScreenSession, app: &str) -> Option<String> {
    use bh_screenmap::Event;
    if session.events.iter().any(|event| matches!(event, Event::Screen { .. })) {
        return None;
    }
    let check = "check signal_host, signal_path and type_value under [screenmap] in config.toml";
    if app.is_empty() && session.unmapped_taps >= WARNING_TAPS as u64 {
        return Some(format!(
            "No screen views arrived since the capture started and the app is unknown, so {} taps were not mapped. Set app under [screenmap] in config.toml, and {check}",
            session.unmapped_taps
        ));
    }
    let taps: Vec<f64> = session
        .events
        .iter()
        .filter_map(|event| match event {
            Event::Tap { time, .. } | Event::Miss { time, .. } => Some(*time),
            _ => None,
        })
        .collect();
    let span = taps.iter().cloned().fold(f64::NAN, f64::max) - taps.iter().cloned().fold(f64::NAN, f64::min);
    let settled = taps.len() >= WARNING_TAPS || span >= WARNING_SPAN_MS;
    settled.then(|| {
        format!(
            "No screen views arrived since the capture started. Taps go to the screen recognized from its elements, or under \"{}\". To name the screens, {check}",
            bh_screenmap::PROVISIONAL
        )
    })
}

fn trim_events(events: &mut Vec<bh_screenmap::Event>) {
    let mut excess = events.len().saturating_sub(EVENT_CAP);
    if excess == 0 {
        return;
    }
    events.retain(|event| {
        if excess > 0 && matches!(event, bh_screenmap::Event::Snapshot { .. }) {
            excess -= 1;
            false
        } else {
            true
        }
    });
    if excess > 0 {
        events.drain(..excess);
    }
}

fn empty_map(app: &str) -> bh_screenmap::ScreenMap {
    bh_screenmap::ScreenMap {
        version: 2,
        app: app.to_string(),
        generated_at: now_ms(),
        screens: Vec::new(),
        transitions: Vec::new(),
        sessions: Vec::new(),
    }
}

fn load_base(session: &mut ScreenSession, dir: Option<&std::path::Path>, app: &str) {
    if session.base_loaded {
        return;
    }
    session.base_loaded = true;
    session.version += 1;
    session.base = dir.and_then(|dir| bh_screenmap::persist::load(dir, app).ok().flatten());
}

#[cfg(test)]
thread_local! {
    static LIVE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn live_map(session: &mut ScreenSession, app: &str) -> bh_screenmap::ScreenMap {
    if let Some(cached) = session.live.as_ref().filter(|c| c.version == session.version && c.app == app) {
        let now = now_ms();
        let mut map = cached.map.clone();
        map.generated_at = now;
        for row in map.sessions.iter_mut().filter(|row| row.id == session.id) {
            row.ended_at = now;
        }
        return map;
    }
    let map = build_live_map(session, app);
    session.live = Some(LiveCache { version: session.version, app: app.to_string(), map: map.clone() });
    map
}

fn build_live_map(session: &ScreenSession, app: &str) -> bh_screenmap::ScreenMap {
    #[cfg(test)]
    LIVE_BUILDS.with(|builds| builds.set(builds.get() + 1));
    let info = bh_screenmap::SessionInfo {
        id: session.id,
        ended_at: now_ms(),
        device: session.device.clone(),
    };
    let observed = bh_screenmap::observe_known(&session.events, app, &info, session.base.as_ref());
    let base = session.base.clone().unwrap_or_else(|| empty_map(app));
    bh_screenmap::add(base, observed)
}

fn start_lab_run(runs: &mut Vec<(String, Value)>, serial: Option<&str>, mut running: Value) -> Result<(), String> {
    let key = serial.unwrap_or("");
    let active = |run: &Value| run["done"] != true;
    let name = |key: &str| if key.is_empty() { "the default device".to_string() } else { key.to_string() };
    if runs.iter().any(|(k, r)| k == key && active(r)) {
        return Err(if key.is_empty() {
            "a lab run is already in progress".into()
        } else {
            format!("a lab run is already in progress on {key}")
        });
    }
    let exclusive = key.is_empty() || running["exclusive"] == true;
    if let Some((k, _)) = runs.iter().find(|(k, r)| active(r) && (exclusive || k.is_empty() || r["exclusive"] == true)) {
        return Err(format!(
            "a lab run is already in progress on {}; runs that use capture or no chosen device cannot overlap with other runs",
            name(k)
        ));
    }
    let claims: Vec<&str> = running["claims"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let profile = running["profile"].is_string();
    if profile && runs.iter().filter(|(_, r)| active(r)).count() >= 2 {
        return Err("Lab can run two clean installs at a time".into());
    }
    for (k, r) in runs.iter().filter(|(_, r)| active(r)) {
        if profile != r["profile"].is_string() {
            return Err("A clean install can overlap only with another eligible local clean install".into());
        }
        if let Some(claim) = r["claims"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|c| claims.contains(c)) {
            return Err(format!("{claim} is already running on {}", name(k)));
        }
    }
    let others_active = runs.iter().any(|(_, r)| active(r));
    let schedule = &running["regression"];
    if let Some(peer) = schedule["peer"].as_str() {
        let (_, first) = runs.iter_mut().find(|(_, r)| active(r) && r["stopped"] != true && r["finishing"] != true
            && r["regression"]["id"] == peer && r["regression"]["partner"].is_string()
            && r["regression"]["partner"] == running["catalog"])
            .ok_or("The scheduled partner is no longer available.")?;
        first["regression"]["partner"] = Value::Null;
    } else if others_active && (schedule.is_object() || runs.iter().any(|(_, r)| active(r) && r["regression"].is_object())) {
        return Err("Start a regression in an idle Lab and wait for it to finish.".into());
    }
    runs.retain(|(k, r)| k != key && (others_active || active(r)));
    if !key.is_empty() && !profile {
        running["serial"] = Value::from(key);
    }
    static NEXT_RUN: AtomicU64 = AtomicU64::new(1);
    running["runId"] = Value::from(NEXT_RUN.fetch_add(1, Ordering::Relaxed));
    runs.push((key.to_string(), running));
    Ok(())
}

fn lab_observation(run: &Value) -> Value {
    let mut observation = json!({});
    for key in ["runId", "serial", "device", "startedAt", "matrix", "test", "suite", "catalog", "row", "phase",
                "step", "target", "stepFailure", "done", "stopped", "error", "warnings", "results"] {
        if let Some(value) = run.get(key) {
            observation[key] = value.clone();
        }
    }
    observation
}

fn mark_stopping(run: &mut Value) -> Option<u32> {
    run["stopped"] = Value::Bool(true);
    run["phase"] = Value::from("Stopping");
    run["pid"].as_u64().map(|p| p as u32)
}

pub struct LabSlot {
    store: std::sync::Arc<AgentStore>,
    key: String,
}

impl LabSlot {
    pub fn new(store: std::sync::Arc<AgentStore>, serial: Option<&str>) -> Self {
        LabSlot { store, key: serial.unwrap_or("").to_string() }
    }

    pub fn update_lab_run(&self, update: impl FnOnce(&mut Value)) {
        self.store.update_lab_run_at(&self.key, update);
    }

    pub fn report_step(&self, progress: &Value) {
        let step = progress["index"].as_u64().map(|i| i + 1).unwrap_or(0);
        self.update_lab_run(|run| {
            run["step"] = json!(step);
            run["target"] = progress["target"].clone();
            if matches!(progress["status"].as_str(), Some("fail" | "error")) {
                run["stepFailure"] = json!({ "step": step, "reason": progress["reason"] });
            }
        });
    }

    pub fn stopped(&self) -> bool {
        self.store.lab_run_stopped(&self.key)
    }

    pub fn device_taken(&self, serial: &str) -> bool {
        self.store.lab_device_taken(&self.key, serial)
    }

    pub fn finish(&self) {
        self.store.finish_lab_run(&self.key);
    }
}

impl std::ops::Deref for LabSlot {
    type Target = AgentStore;

    fn deref(&self) -> &AgentStore {
        &self.store
    }
}

pub struct AgentStore {
    pub bridge: crate::tools::Bridge,
    screenmap_options: Mutex<ScreenmapOptions>,
    screen_hook: Mutex<Option<ScreenHook>>,
    mapping_epoch: AtomicU64,
    db_puller: Mutex<Option<DbPuller>>,
    lab_runner: Mutex<Option<LabRunner>>,
    ui_tree_reader: Mutex<Option<UiTreeReader>>,
    lab_dir: Mutex<Option<LabDir>>,
    lab_runs: Mutex<Vec<(String, Value)>>,
    lab_queue: Mutex<Value>,
    recent_lab_runs: Mutex<VecDeque<Value>>,
    screenmap_source: Mutex<Option<SourceRead>>,
    screenmap_dir: Mutex<Option<PathBuf>>,
    screenmap_state: Mutex<ScreenState>,
    pub limits: AgentLimits,
    focus: Mutex<Focus>,
    exchanges: Mutex<VecDeque<HttpExchange>>,
    exchange_serials: Mutex<std::collections::HashMap<u64, String>>,
    pinned_req: Mutex<BTreeSet<u64>>,
    pinned_logs: Mutex<Vec<LogLine>>,
    console: Mutex<VecDeque<LogLine>>,
    session: Mutex<SessionTotals>,
    snapshots: Mutex<Vec<Value>>,
    databases: Mutex<Vec<Value>>,
    connections: Mutex<AgentConnections>,
}

impl AgentStore {
    pub fn new(limits: AgentLimits) -> Self {
        AgentStore {
            bridge: Default::default(),
            screenmap_options: Mutex::new(Box::new(bh_screenmap::Options::default)),
            screen_hook: Mutex::new(None),
            mapping_epoch: AtomicU64::new(0),
            db_puller: Mutex::new(None),
            lab_runner: Mutex::new(None),
            ui_tree_reader: Mutex::new(None),
            lab_dir: Mutex::new(None),
            lab_runs: Mutex::new(Vec::new()),
            lab_queue: Mutex::new(Value::Null),
            recent_lab_runs: Mutex::new(VecDeque::new()),
            screenmap_source: Mutex::new(None),
            screenmap_dir: Mutex::new(None),
            screenmap_state: Mutex::new(ScreenState::default()),
            limits,
            focus: Mutex::new(Focus::default()),
            exchanges: Mutex::new(VecDeque::new()),
            exchange_serials: Mutex::new(std::collections::HashMap::new()),
            pinned_req: Mutex::new(BTreeSet::new()),
            pinned_logs: Mutex::new(Vec::new()),
            console: Mutex::new(VecDeque::new()),
            session: Mutex::new(SessionTotals::default()),
            snapshots: Mutex::new(Vec::new()),
            databases: Mutex::new(Vec::new()),
            connections: Mutex::new(AgentConnections::default()),
        }
    }

    pub(crate) fn screenmap_options(&self) -> bh_screenmap::Options {
        (self.screenmap_options.lock().unwrap())()
    }

    pub fn set_screenmap_options(
        &self,
        options: impl Fn() -> bh_screenmap::Options + Send + Sync + 'static,
    ) {
        *self.screenmap_options.lock().unwrap() = Box::new(options);
    }

    pub fn set_screen_hook(&self, hook: impl Fn(String, u64) + Send + Sync + 'static) {
        *self.screen_hook.lock().unwrap() = Some(Box::new(hook));
    }

    pub fn set_lab_dir(&self, dir: impl Fn() -> Option<PathBuf> + Send + Sync + 'static) {
        *self.lab_dir.lock().unwrap() = Some(Box::new(dir));
    }

    pub fn lab_path(&self) -> Option<PathBuf> {
        self.lab_dir.lock().unwrap().as_ref().and_then(|dir| dir())
    }

    pub fn lab(&self) -> Option<Value> {
        let mut lab = crate::lab::read(&self.lab_path()?);
        self.attach_lab_runs(&mut lab);
        Some(lab)
    }

    pub fn lab_progress(&self) -> Option<Value> {
        let mut progress = serde_json::json!({ "dir": self.lab_path()?.display().to_string() });
        self.attach_lab_runs(&mut progress);
        Some(progress)
    }

    pub fn lab_run_list(&self) -> Vec<Value> {
        let mut lab = json!({});
        self.attach_lab_runs(&mut lab);
        match lab["runs"].take() {
            Value::Array(runs) => runs,
            _ => Vec::new(),
        }
    }

    fn attach_lab_runs(&self, lab: &mut Value) {
        let runs = self.lab_runs.lock().unwrap_or_else(|e| e.into_inner());
        let listed: Vec<Value> = runs
            .iter()
            .map(|(key, run)| {
                let mut run = run.clone();
                run["serial"] = if key.is_empty() || run["profile"].is_string() { run["device"].clone() } else { Value::from(key.as_str()) };
                run
            })
            .collect();
        lab["running"] = runs
            .iter()
            .position(|(key, _)| key.is_empty())
            .or(if runs.is_empty() { None } else { Some(0) })
            .map_or(Value::Null, |i| listed[i].clone());
        lab["runs"] = Value::Array(listed);
        drop(runs);
        let queue = self.lab_queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.is_object() {
            lab["queue"] = queue.clone();
        }
    }

    pub fn start_lab_queue(&self, queue: Value) -> Result<(), String> {
        let mut current = self.lab_queue.lock().unwrap_or_else(|e| e.into_inner());
        if self.active_lab_runs() > 0 || current.is_object() && current["done"] != true {
            return Err("Lab is already running tests. Stop it or wait for it to finish.".into());
        }
        *current = queue;
        Ok(())
    }

    pub fn update_lab_queue(&self, update: impl FnOnce(&mut Value)) {
        let mut queue = self.lab_queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.is_object() {
            update(&mut queue);
        }
    }

    pub fn lab_queue_stopped(&self) -> bool {
        self.lab_queue.lock().unwrap_or_else(|e| e.into_inner())["stopped"] == true
    }

    pub fn try_start_lab_run(&self, serial: Option<&str>, running: Value) -> Result<(), String> {
        self.try_start_lab_runs(vec![(serial.map(str::to_owned), running)])
    }

    pub fn require_exclusive_lab_run(&self, key: &str) -> Result<(), String> {
        let mut runs = self.lab_runs.lock().unwrap_or_else(|e| e.into_inner());
        if runs.iter().any(|(k, r)| k != key && r["done"] != true) {
            return Err("This receiver cannot cancel individual submissions. Run it separately.".into());
        }
        let (_, run) = runs.iter_mut().find(|(k, r)| k == key && r["done"] != true).ok_or("Lab run ended")?;
        run["exclusive"] = json!(true);
        Ok(())
    }

    pub fn try_start_lab_runs(&self, starts: Vec<(Option<String>, Value)>) -> Result<(), String> {
        let queue = self.lab_queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.is_object() && queue["done"] != true && starts.iter().any(|(_, running)| running["column"].is_null()) {
            return Err("Lab is already running tests. Stop it or wait for it to finish.".into());
        }
        let mut guard = self.lab_runs.lock().unwrap_or_else(|e| e.into_inner());
        let mut staged = guard.clone();
        for (serial, running) in starts {
            start_lab_run(&mut staged, serial.as_deref(), running)?;
        }
        *guard = staged;
        Ok(())
    }

    pub fn update_lab_run_at(&self, key: &str, update: impl FnOnce(&mut Value)) {
        if let Some((_, running)) = self.lab_runs.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|(k, _)| k == key) {
            update(running);
        }
    }

    pub fn active_lab_runs(&self) -> usize {
        self.lab_runs.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(_, r)| r["done"] != true).count()
    }

    pub fn device_busy(&self, serial: &str) -> bool {
        self.lab_runs.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(key, run)| {
            run["done"] != true && (key.is_empty() || key == serial || run["device"] == serial)
        })
    }

    pub fn lab_device_taken(&self, own_key: &str, serial: &str) -> bool {
        self.lab_runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|(k, r)| k != own_key && r["done"] != true && (k == serial || r["device"] == serial))
    }

    pub fn lab_run_stopped(&self, key: &str) -> bool {
        self.lab_runs.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(k, r)| k == key && r["stopped"] == true)
    }

    pub fn observed_lab_run(&self, serial: &str, since_ms: u64) -> Option<Value> {
        let runs = self.lab_runs.lock().unwrap_or_else(|e| e.into_inner());
        let recent = self.recent_lab_runs.lock().unwrap_or_else(|e| e.into_inner());
        runs.iter().map(|(_, run)| run).chain(recent.iter())
            .filter(|run| run["serial"].as_str().or_else(|| run["device"].as_str()) == Some(serial))
            .filter(|run| run["device"].is_null() || run["device"] == serial)
            .filter(|run| run["startedAt"].as_u64().is_some_and(|at| at > since_ms))
            .max_by_key(|run| run["startedAt"].as_u64())
            .map(lab_observation)
    }

    pub fn finish_lab_run(&self, key: &str) {
        let mut runs = self.lab_runs.lock().unwrap_or_else(|e| e.into_inner());
        let Some(at) = runs.iter().position(|(k, _)| k == key) else { return };
        if runs[at].1["phase"] == "canvas" {
            runs.remove(at);
            return;
        }
        let run = &mut runs[at].1;
        if let Some(serial) = run["serial"].as_str().or_else(|| run["device"].as_str()) {
            let mut recent = self.recent_lab_runs.lock().unwrap_or_else(|e| e.into_inner());
            let mut observed = lab_observation(run);
            observed["serial"] = json!(serial);
            observed["done"] = Value::Bool(true);
            recent.retain(|r| r["serial"] != serial);
            recent.push_front(observed);
            recent.truncate(8);
        }
        if !run["error"].is_null() || run["stopped"] == true {
            run["done"] = Value::Bool(true);
            run["pid"] = Value::Null;
        } else {
            runs.remove(at);
        }
    }

    pub fn stop_observed_run(&self, serial: &str, run_id: u64, started_at: u64) -> Result<Option<u32>, String> {
        self.stop_selected_run(run_id, Some((serial, started_at)))
    }

    pub fn stop_selected_run(&self, run_id: u64, observed: Option<(&str, u64)>) -> Result<Option<u32>, String> {
        let mut runs = self.lab_runs.lock().unwrap_or_else(|e| e.into_inner());
        let (_, run) = runs.iter_mut().find(|(key, run)| {
            run["runId"] == run_id && run["done"] != true && run["stopped"] != true && run["finishing"] != true
                && observed.is_none_or(|(s, started_at)| {
                    !s.is_empty() && (key == s || (key.is_empty() || run["profile"].is_string()) && run["device"] == s)
                        && (run["device"].is_null() || run["device"] == s)
                        && run["startedAt"] == started_at
                })
        }).ok_or("The selected Lab run changed or finished. Check the device again.")?;
        Ok(mark_stopping(run))
    }

    pub fn stop_lab_runs(&self, serial: Option<&str>) -> Result<Vec<u32>, String> {
        if serial.is_none() {
            self.update_lab_queue(|queue| if queue["done"] != true { queue["stopped"] = Value::Bool(true) });
        }
        let mut runs = self.lab_runs.lock().unwrap_or_else(|e| e.into_inner());
        if serial.is_some_and(|s| s.trim().is_empty()) {
            return Err("pass a nonempty device serial".into());
        }
        let wanted = serial;
        let on = |key: &str, run: &Value, serial: &str| key == serial || run["device"] == serial;
        if let Some(wanted) = wanted {
            if !runs.iter().any(|(k, r)| r["done"] != true && r["finishing"] != true && on(k, r, wanted)) {
                return Err(format!("no lab run is in progress on {wanted}"));
            }
        }
        let mut pids = Vec::new();
        for (key, run) in runs.iter_mut() {
            if run["done"] == true || run["finishing"] == true || wanted.is_some_and(|w| !on(key, run, w)) {
                continue;
            }
            pids.extend(mark_stopping(run));
        }
        Ok(pids)
    }

    pub fn set_lab_runner(
        &self,
        allowed: impl Fn() -> bool + Send + Sync + 'static,
        runner: impl Fn(Value) -> Result<(), String> + Send + Sync + 'static,
    ) {
        *self.lab_runner.lock().unwrap() = Some((Box::new(allowed), Box::new(runner)));
    }

    pub fn lab_runs_allowed(&self) -> bool {
        self.lab_runner.lock().unwrap().as_ref().is_some_and(|(allowed, _)| allowed())
    }

    pub fn start_lab(&self, request: Value) -> Result<(), String> {
        let guard = self.lab_runner.lock().unwrap();
        let (_, runner) = guard.as_ref().ok_or("lab runs are not available in this build")?;
        runner(request)
    }

    pub fn set_db_puller(
        &self,
        puller: impl Fn(&str, &str, Option<&str>) -> Result<Value, String> + Send + Sync + 'static,
    ) {
        *self.db_puller.lock().unwrap() = Some(Box::new(puller));
    }

    pub fn pull_database(&self, serial: &str, pkg: &str, db: Option<&str>) -> Result<Value, String> {
        let guard = self.db_puller.lock().unwrap();
        let puller = guard.as_ref().ok_or("database pulls are not available in this build")?;
        let result = puller(serial, pkg, db)?;
        if let (Some(db), Some(path)) = (db, result.get("local_path").and_then(Value::as_str)) {
            drop(guard);
            self.register_database(serial, pkg, db, path);
        }
        Ok(result)
    }

    pub fn set_ui_tree_reader(
        &self,
        reader: impl Fn(&str, bool) -> Result<UiTreeRead, String> + Send + Sync + 'static,
    ) {
        *self.ui_tree_reader.lock().unwrap() = Some(Box::new(reader));
    }

    pub fn ui_tree(&self, serial: Option<&str>, screenshot: bool) -> Result<Value, String> {
        let serial = match serial.filter(|s| !s.is_empty()) {
            Some(serial) => serial.to_string(),
            None => self
                .focus
                .lock()
                .unwrap()
                .serial
                .clone()
                .ok_or("no target selected in Beholder: pass serial")?,
        };
        let guard = self.ui_tree_reader.lock().unwrap();
        let reader = guard.as_ref().ok_or("the UI tree is not available in this build")?;
        let (roots, shot) = reader(&serial, screenshot)?;
        drop(guard);
        let mut packages: Vec<&str> = roots.iter().map(|n| n.package.as_str()).filter(|p| !p.is_empty()).collect();
        packages.dedup();
        let nodes = crate::format::ui_lines(&roots);
        let mut out = json!({ "serial": serial, "packages": packages, "count": nodes.len(), "nodes": nodes });
        if screenshot {
            out["screenshot"] = match shot {
                Some(shot) => Value::String(shot),
                None => Value::String("screenshot failed: adb exec-out screencap -p returned no PNG".into()),
            };
        }
        Ok(out)
    }

    pub fn set_screenmap_dir(&self, dir: PathBuf) {
        *self.screenmap_dir.lock().unwrap() = Some(dir);
    }

    pub fn screenmap_screens_dir(&self, app: &str) -> Option<PathBuf> {
        let maps = self.screenmap_dir.lock().unwrap().clone()?;
        let screens = maps.parent()?.join("screens");
        bh_screenmap::screens::screen_file(&screens, app, "").parent().map(PathBuf::from)
    }

    pub fn screenmap_begin(&self, device: &str, package: Option<String>) {
        self.screenmap_end();
        let package = package.filter(|p| !p.is_empty());
        let fixed_app = (package.is_none() && device.starts_with("emulator-"))
            .then(|| self.screenmap_options().app)
            .filter(|app| !app.trim().is_empty());
        let mut state = self.screenmap_state.lock().unwrap();
        state.session = Some(ScreenSession {
            id: now_ms(),
            device: device.to_string(),
            package: package.or_else(|| fixed_app.clone()),
            events: Vec::new(),
            case_start: None,
            base: None,
            base_loaded: false,
            dirty: false,
            fixed_app,
            unmapped_taps: 0,
            app_session: None,
            version: 0,
            live: None,
        });
        state.noted = None;
        state.tap_error = None;
        self.mapping_epoch.fetch_add(1, Ordering::Release);
    }

    pub fn mapping_session(&self) -> Option<u64> {
        let epoch = self.mapping_epoch.load(Ordering::Acquire);
        (epoch % 2 == 1).then_some(epoch)
    }

    pub fn mapping_device(&self) -> Option<String> {
        self.mapping_session()?;
        self.screenmap_state.lock().unwrap().session.as_ref().map(|s| s.device.clone())
    }

    pub fn screenmap_end(&self) {
        if self.mapping_session().is_none() {
            return;
        }
        self.mapping_epoch.fetch_add(1, Ordering::Release);
        self.screenmap_flush();
        self.screenmap_state.lock().unwrap().session = None;
    }

    pub fn case_recording(&self, epoch: Option<u64>, since: Option<u64>) -> Result<Value, String> {
        use bh_screenmap::{Event, Kind};
        let mut state = self.screenmap_state.lock().unwrap();
        let current = self.mapping_session().ok_or("Start mapping on a selected app first")?;
        if epoch.is_some_and(|id| id != current) {
            return Err("The mapping session changed. Start a new recording.".into());
        }
        if let Some(error) = &state.tap_error {
            return Err(error.clone());
        }
        let session = state.session.as_mut().ok_or("No active mapping session")?;
        let package = session.package.as_deref().filter(|pkg| !pkg.is_empty()).ok_or("Select a single app for capture")?;
        if since.is_none() {
            session.case_start = Some((session.version, session.events.len()));
        }
        let (first, offset) = session.case_start.filter(|(version,_)| since.is_none_or(|n| n == *version))
            .ok_or("Recording history changed. Start a new case.")?;
        let mut taps = Vec::new();
        let mut tap_candidates = Vec::new();
        let mut candidates = BTreeSet::new();
        for (index, event) in session.events[offset..].iter().enumerate() {
            match event {
                Event::Tap { element, .. } if element.kind == Kind::TestId => {
                    taps.push(Some(&element.id));
                    tap_candidates.push(Vec::new());
                }
                Event::Tap { time, .. } | Event::Miss { time, .. } | Event::Unlocated { time } => {
                    taps.push(None);
                    let options = match session.events[..offset + index].last() {
                        Some(Event::Snapshot { time: observed, elements })
                            if observed <= time && !matches!(event, Event::Unlocated { .. }) => elements.iter()
                            .filter(|e| e.kind == Kind::TestId)
                            .take(256).map(|e| &e.id).collect(),
                        _ => Vec::new(),
                    };
                    tap_candidates.push(options);
                }
                Event::Snapshot { elements, .. } => {
                    for element in elements.iter().filter(|e| e.kind == Kind::TestId) {
                        if candidates.len() < 256 {
                            candidates.insert(&element.id);
                        }
                    }
                }
                Event::Restart { .. } => return Err("The app restarted during recording".into()),
                Event::Screen { .. } => {}
            }
            if taps.len() > 128 {
                return Err("Record up to 128 taps per case".into());
            }
        }
        let mut final_candidates = BTreeSet::new();
        if let Some(Event::Snapshot { elements, .. }) = session.events[offset..].last().filter(|_| !taps.is_empty()) {
            for element in elements.iter().filter(|e| matches!(e.kind, Kind::TestId | Kind::ReadOnlyId)) {
                final_candidates.insert(&element.id);
                if final_candidates.len() == 256 {
                    break;
                }
            }
        }
        Ok(json!({"epoch":current, "since":first, "serial":session.device, "app":package,
            "taps":taps, "tapCandidates":tap_candidates, "candidates":candidates, "finalCandidates":final_candidates}))
    }

    pub fn screenmap_push(&self, event: bh_screenmap::Event) {
        let mut state = self.screenmap_state.lock().unwrap();
        if let Some(session) = state.session.as_mut() {
            session.events.push(event);
            session.version += 1;
            session.dirty = true;
            if session.events.len() > EVENT_CAP + EVENT_SLACK {
                session.case_start = None;
                trim_events(&mut session.events);
            }
        }
    }

    pub fn screenmap_note_package(&self, package: &str) {
        let mut state = self.screenmap_state.lock().unwrap();
        let in_app = state.session.as_ref().is_some_and(|session| {
            session.events.iter().any(|event| matches!(event, bh_screenmap::Event::Screen { .. }))
        });
        if in_app && !package.is_empty() {
            state.noted = Some(package.to_string());
        }
    }

    pub fn screenmap_note_app(&self, package: &str) {
        let mut state = self.screenmap_state.lock().unwrap();
        if state.session.is_some() && !package.is_empty() {
            state.noted = Some(package.to_string());
        }
    }

    pub fn screenmap_note_unmapped_tap(&self) {
        if let Some(session) = self.screenmap_state.lock().unwrap().session.as_mut() {
            session.unmapped_taps += 1;
        }
    }

    pub fn screenmap_set_clock(&self, device_minus_host_ms: f64) {
        self.screenmap_state.lock().unwrap().clock = device_minus_host_ms;
    }

    pub fn screenmap_clock(&self) -> f64 {
        self.screenmap_state.lock().unwrap().clock
    }

    pub fn screenmap_set_tap_error(&self, error: Option<String>) {
        self.screenmap_state.lock().unwrap().tap_error = error;
    }

    pub fn screenmap_app(&self) -> String {
        let configured = (self.screenmap_options.lock().unwrap())().app;
        let focus = self.focus_app();
        let state = self.screenmap_state.lock().unwrap();
        resolve_app(&state, configured, focus)
    }

    pub fn screenmap_flush(&self) {
        let dir = self.screenmap_dir.lock().unwrap().clone();
        let configured = (self.screenmap_options.lock().unwrap())().app;
        let focus = self.focus_app();
        let mut state = self.screenmap_state.lock().unwrap();
        let app = resolve_app(&state, configured, focus);
        let Some(session) = state.session.as_mut() else { return };
        if !session.dirty || app.is_empty() {
            return;
        }
        session.fixed_app = Some(app.clone());
        let Some(dir) = dir else {
            session.dirty = false;
            return;
        };
        let before = session.events.len();
        trim_events(&mut session.events);
        if session.events.len() != before {
            session.case_start = None;
            session.version += 1;
        }
        load_base(session, Some(&dir), &app);
        let merged = live_map(session, &app);
        if bh_screenmap::persist::store(&dir, &merged).is_ok() {
            session.dirty = false;
        }
    }

    pub fn screenmap(&self) -> bh_screenmap::ScreenMap {
        self.screenmap_status(None).map
    }

    pub fn screenmap_status(&self, app: Option<&str>) -> ScreenMapStatus {
        let options = self.screenmap_options();
        let focus = self.focus_app();
        let dir = self.screenmap_dir.lock().unwrap().clone();
        let mut state = self.screenmap_state.lock().unwrap();
        let current = resolve_app(&state, options.app.clone(), focus);
        let live_app = state.session.is_some().then(|| current.clone());
        let (tap_error, session_started_at) =
            (state.tap_error.clone(), state.session.as_ref().map(|s| s.id));
        let warning = state.session.as_ref().and_then(|session| signal_warning(session, &current));
        let target = match app {
            Some(app) => app.to_string(),
            None => match &live_app {
                Some(live) => live.clone(),
                None => dir
                    .as_deref()
                    .and_then(|dir| {
                        bh_screenmap::persist::list(dir).into_iter().max_by_key(|m| m.generated_at)
                    })
                    .map(|m| m.app)
                    .unwrap_or_else(|| current.clone()),
            },
        };
        let is_live = live_app.as_deref() == Some(target.as_str());
        let map = match state.session.as_mut().filter(|_| is_live) {
            Some(session) => {
                load_base(session, dir.as_deref(), &target);
                live_map(session, &target)
            }
            None => dir
                .as_deref()
                .and_then(|dir| bh_screenmap::persist::load(dir, &target).ok().flatten())
                .unwrap_or_else(|| empty_map(&target)),
        };
        drop(state);
        let configured = !options.app.is_empty() && options.app == target;
        let declared = options
            .project
            .as_deref()
            .filter(|p| !p.is_empty())
            .filter(|_| is_live || configured)
            .map(|p| self.declared(p));
        let (map, project_error) = match declared {
            Some(Ok(declared)) => (bh_screenmap::merge(declared, map), None),
            Some(Err(error)) => (map, Some(error)),
            None => (map, None),
        };
        let bh_screenmap::Navigation { steps, arrivals } = bh_screenmap::navigation(&map);
        ScreenMapStatus {
            map,
            project_error,
            steps,
            arrivals,
            live: is_live,
            session_started_at: session_started_at.filter(|_| is_live),
            tap_error: tap_error.filter(|_| is_live),
            signal_warning: warning.filter(|_| is_live),
        }
    }

    pub fn screenmap_apps(&self) -> (Vec<AppSummary>, Vec<SessionRow>) {
        let options = self.screenmap_options();
        let focus = self.focus_app();
        let dir = self.screenmap_dir.lock().unwrap().clone();
        let mut maps = dir.as_deref().map(bh_screenmap::persist::list).unwrap_or_default();
        let mut state = self.screenmap_state.lock().unwrap();
        let current = resolve_app(&state, options.app, focus);
        let mut live_app = None;
        if let Some(session) = state.session.as_mut() {
            if !current.is_empty() {
                load_base(session, dir.as_deref(), &current);
                let live = live_map(session, &current);
                maps.retain(|m| m.app != current);
                maps.push(live);
                live_app = Some(current);
            }
        }
        drop(state);
        let screens = dir.as_deref().and_then(|dir| dir.parent()).map(|root| root.join("screens"));
        let mut apps = Vec::new();
        let mut rows = Vec::new();
        for map in &maps {
            apps.push(AppSummary {
                app: map.app.clone(),
                screens: map.screens.iter().filter(|s| s.visits > 0).count(),
                transitions: map.transitions.iter().filter(|t| t.count > 0).count(),
                elements: map.screens.iter().flat_map(|s| &s.elements).filter(|e| e.taps > 0).count(),
                sessions: map.sessions.len(),
                last_seen: map.screens.iter().map(|s| s.last_seen).max().unwrap_or(0),
                live: live_app.as_deref() == Some(map.app.as_str()),
                shots: screens.as_deref().map(|screens| stored_shots(screens, map)).unwrap_or_default(),
            });
            rows.extend(map.sessions.iter().map(|s| SessionRow {
                app: map.app.clone(),
                id: s.id,
                started_at: s.started_at,
                ended_at: s.ended_at,
                device: s.device.clone(),
                new_screens: s.new_screens,
                new_taps: s.new_taps,
            }));
        }
        apps.sort_by(|a, b| b.live.cmp(&a.live).then(b.last_seen.cmp(&a.last_seen)).then(a.app.cmp(&b.app)));
        rows.sort_by(|a, b| b.started_at.cmp(&a.started_at).then(a.app.cmp(&b.app)));
        rows.truncate(MAX_SESSION_ROWS);
        (apps, rows)
    }

    pub fn screenmap_reset(&self, app: &str) -> Result<(), String> {
        if let Some(dir) = self.screenmap_dir.lock().unwrap().clone() {
            bh_screenmap::persist::remove(&dir, app).map_err(|e| e.to_string())?;
        }
        let configured = (self.screenmap_options.lock().unwrap())().app;
        let focus = self.focus_app();
        let mut state = self.screenmap_state.lock().unwrap();
        let current = resolve_app(&state, configured, focus);
        if current == app {
            if let Some(session) = state.session.as_mut() {
                session.events.clear();
                session.case_start = None;
                session.version += 1;
                session.base = None;
                session.base_loaded = true;
                session.dirty = false;
            }
        }
        Ok(())
    }

    pub fn screenmap_requests(&self, app: &str, screen: &str) -> Vec<u64> {
        let rule = (self.screenmap_options.lock().unwrap())().rule;
        let current = self.screenmap_app();
        let (windows, clock, device) = {
            let state = self.screenmap_state.lock().unwrap();
            let Some(session) = state.session.as_ref() else { return Vec::new() };
            if current.is_empty() || current != app {
                return Vec::new();
            }
            let mut marks: Vec<(f64, &str)> = session
                .events
                .iter()
                .filter_map(|event| match event {
                    bh_screenmap::Event::Screen { time, name } => Some((*time, name.as_str())),
                    _ => None,
                })
                .collect();
            marks.sort_by(|a, b| a.0.total_cmp(&b.0));
            let windows: Vec<(f64, f64)> = marks
                .iter()
                .enumerate()
                .filter(|(_, (_, name))| *name == screen)
                .map(|(i, (time, _))| (*time, marks.get(i + 1).map(|next| next.0).unwrap_or(f64::INFINITY)))
                .collect();
            (windows, state.clock, session.device.clone())
        };
        if windows.is_empty() {
            return Vec::new();
        }
        let serials = self.exchange_serials.lock().unwrap_or_else(|e| e.into_inner());
        self.exchanges
            .lock()
            .unwrap()
            .iter()
            .filter(|ex| serials.get(&ex.id).is_none_or(|serial| *serial == device))
            .filter(|ex| bh_screenmap::signals(&ex.request, &rule).is_empty())
            .filter(|ex| {
                let at = ex.request.started_at + clock;
                windows.iter().any(|(from, to)| at >= *from && at < *to)
            })
            .map(|ex| ex.id)
            .collect()
    }

    fn declared(&self, project: &str) -> Result<bh_screenmap::ScreenMap, String> {
        let mut cache = self.screenmap_source.lock().unwrap();
        if let Some(read) = cache.as_ref().filter(|r| r.project == project && r.at.elapsed() < SOURCE_TTL) {
            return read.result.clone();
        }
        let result = bh_screenmap::source::read_project(std::path::Path::new(project));
        *cache = Some(SourceRead {
            project: project.to_string(),
            at: std::time::Instant::now(),
            result: result.clone(),
        });
        result
    }

    pub fn agent_conn_open(&self) {
        let mut c = self.connections.lock().unwrap();
        c.active += 1;
        c.total += 1;
        c.last_seen_ms = Some(now_ms());
    }

    pub fn agent_conn_close(&self) {
        let mut c = self.connections.lock().unwrap();
        c.active = c.active.saturating_sub(1);
    }

    pub fn connections(&self) -> AgentConnections {
        self.connections.lock().unwrap().clone()
    }

    pub fn register_database(&self, serial: &str, pkg: &str, db: &str, path: &str) {
        let mut list = self.databases.lock().unwrap();
        list.retain(|v| {
            !(v.get("serial").and_then(Value::as_str) == Some(serial)
                && v.get("pkg").and_then(Value::as_str) == Some(pkg)
                && v.get("db").and_then(Value::as_str) == Some(db))
        });
        list.push(serde_json::json!({
            "serial": serial,
            "pkg": pkg,
            "db": db,
            "path": path,
        }));
    }

    pub fn unregister_database(&self, serial: &str, pkg: &str, db: &str) {
        self.databases.lock().unwrap().retain(|v| {
            !(v.get("serial").and_then(Value::as_str) == Some(serial)
                && v.get("pkg").and_then(Value::as_str) == Some(pkg)
                && v.get("db").and_then(Value::as_str) == Some(db))
        });
    }

    pub fn database_path(&self, serial: &str, pkg: &str, db: &str) -> Option<String> {
        self.databases
            .lock()
            .unwrap()
            .iter()
            .find(|v| {
                v.get("serial").and_then(Value::as_str) == Some(serial)
                    && v.get("pkg").and_then(Value::as_str) == Some(pkg)
                    && v.get("db").and_then(Value::as_str) == Some(db)
            })
            .and_then(|v| v.get("path").and_then(Value::as_str))
            .map(|p| p.to_string())
    }

    pub fn databases_json(&self) -> Value {
        let list = self.databases.lock().unwrap();
        let rows: Vec<Value> = list
            .iter()
            .map(|v| {
                serde_json::json!({
                    "serial": v.get("serial").cloned().unwrap_or(Value::Null),
                    "pkg": v.get("pkg").cloned().unwrap_or(Value::Null),
                    "db": v.get("db").cloned().unwrap_or(Value::Null),
                })
            })
            .collect();
        serde_json::json!({ "databases": rows })
    }

    pub fn set_snapshots(&self, list: Value) {
        let list = match list {
            Value::Array(items) => items,
            _ => Vec::new(),
        };
        *self.snapshots.lock().unwrap() = list;
    }

    pub fn snapshots_json(&self) -> Value {
        let list = self.snapshots.lock().unwrap();
        let rows: Vec<Value> = list
            .iter()
            .map(|s| {
                serde_json::json!({
                    "id": s.get("id").cloned().unwrap_or(Value::Null),
                    "label": s.get("label").cloned().unwrap_or(Value::Null),
                    "created_at": s.get("createdAt").cloned().unwrap_or(Value::Null),
                    "count": s.get("totals").and_then(|t| t.get("count")).cloned().unwrap_or(Value::Null),
                    "wire_bytes_in": s.get("totals").and_then(|t| t.get("wireBytesIn")).cloned().unwrap_or(Value::Null),
                    "coverage": s.get("coverage").cloned().unwrap_or(Value::Null),
                })
            })
            .collect();
        serde_json::json!({ "snapshots": rows })
    }

    pub fn snapshot_detail(&self, id: &str) -> Option<Value> {
        self.snapshots
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.get("id").and_then(Value::as_str) == Some(id))
            .cloned()
    }

    pub fn set_target(&self, serial: Option<String>, avd: Option<String>) {
        let mut f = self.focus.lock().unwrap();
        f.serial = serial;
        f.avd = avd;
    }

    pub fn capture_on(&self) -> bool {
        self.focus.lock().unwrap().capture_on
    }

    pub fn set_capture(&self, on: bool) {
        self.focus.lock().unwrap().capture_on = on;
    }

    pub fn set_focus_app(&self, package: Option<String>) {
        self.focus.lock().unwrap().app = package;
    }

    pub fn focus_app(&self) -> Option<String> {
        self.focus.lock().unwrap().app.clone()
    }

    pub fn pins_count(&self) -> usize {
        let requests = self.pinned_req.lock().unwrap().len();
        let logs = self.pinned_logs.lock().unwrap().len();
        requests + logs
    }

    pub fn pin_request(&self, id: u64) {
        self.pinned_req.lock().unwrap().insert(id);
    }

    pub fn unpin_request(&self, id: u64) {
        self.pinned_req.lock().unwrap().remove(&id);
    }

    pub fn pin_log(&self, line: LogLine) {
        let mut p = self.pinned_logs.lock().unwrap();
        if !p.iter().any(|l| l.ts_ms == line.ts_ms && l.message == line.message) {
            p.push(line);
        }
    }

    pub fn clear_pins(&self) {
        self.pinned_req.lock().unwrap().clear();
        self.pinned_logs.lock().unwrap().clear();
    }

    fn record_signals(&self, request: &bh_core::types::HttpRequest, epoch: u64, serial: Option<&str>) {
        if let Some(serial) = serial {
            let state = self.screenmap_state.lock().unwrap();
            if !state.session.as_ref().is_some_and(|session| session.device == serial) {
                return;
            }
        }
        let options = self.screenmap_options();
        let restarts = bh_screenmap::app_sessions(request, &options.rule);
        let signals = bh_screenmap::kept(bh_screenmap::signals(request, &options.rule), &options.ignore);
        if restarts.is_empty() && signals.is_empty() {
            return;
        }
        let newest = signals.iter().max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, name)| name.clone());
        let mut state = self.screenmap_state.lock().unwrap();
        if self.mapping_session() != Some(epoch) {
            return;
        }
        let Some(session) = state.session.as_mut() else { return };
        for (time, id) in restarts {
            let previous = session.app_session.replace(id);
            if previous.is_some_and(|previous| previous != id) {
                session.events.push(bh_screenmap::Event::Restart { time });
                session.version += 1;
                session.dirty = true;
            }
        }
        for (time, name) in signals {
            session.events.push(bh_screenmap::Event::Screen { time, name });
            session.version += 1;
            session.dirty = true;
        }
        if session.events.len() > EVENT_CAP + EVENT_SLACK {
            session.case_start = None;
            trim_events(&mut session.events);
        }
        drop(state);
        if let Some(name) = newest {
            if let Some(hook) = self.screen_hook.lock().unwrap().as_ref() {
                hook(name, epoch);
            }
        }
    }

    pub fn tag_exchange(&self, id: u64, serial: &str) {
        self.exchange_serials.lock().unwrap_or_else(|e| e.into_inner()).insert(id, serial.to_string());
    }

    pub fn ingest_traffic(&self, ev: &TrafficEvent) {
        match ev {
            TrafficEvent::ExchangeStarted { id, request } => {
                let mut serials = self.exchange_serials.lock().unwrap_or_else(|e| e.into_inner());
                let mut q = self.exchanges.lock().unwrap();
                q.push_back(HttpExchange {
                    id: *id,
                    request: request.clone(),
                    response: None,
                    error: None,
                    timing: Timing::default(),
                    protocol: String::new(),
                });
                while q.len() > self.limits.ring_requests {
                    if let Some(old) = q.pop_front() {
                        serials.remove(&old.id);
                    }
                }
                drop(q);
                let mapping = self.mapping_session().map(|epoch| (epoch, serials.get(id).cloned()));
                drop(serials);
                {
                    let mut st = self.session.lock().unwrap();
                    st.count += 1;
                    st.bytes_out += request.body.as_ref().map(|b| b.size as u64).unwrap_or(0);
                }
                if let Some((epoch, serial)) = mapping {
                    self.record_signals(request, epoch, serial.as_deref());
                }
            }
            TrafficEvent::ExchangeCompleted { id, response, timing, protocol } => {
                let mut q = self.exchanges.lock().unwrap();
                if let Some(ex) = q.iter_mut().rev().find(|e| e.id == *id) {
                    if ex.response.is_none() {
                        let mut st = self.session.lock().unwrap();
                        st.wire_bytes_in +=
                            response.body.as_ref().map(|b| b.wire_size.unwrap_or(b.size) as u64).unwrap_or(0);
                        if response.status >= 400 {
                            st.failed += 1;
                        }
                    }
                    ex.response = Some(response.clone());
                    ex.timing = timing.clone();
                    ex.protocol = protocol.clone();
                }
            }
            TrafficEvent::ExchangeFailed { id, error } => {
                let mut q = self.exchanges.lock().unwrap();
                if let Some(ex) = q.iter_mut().rev().find(|e| e.id == *id) {
                    if ex.response.is_none() && ex.error.is_none() {
                        self.session.lock().unwrap().failed += 1;
                    }
                    ex.error = Some(error.clone());
                }
            }
            TrafficEvent::Ws(_) => {}
        }
    }

    pub fn session_totals(&self) -> SessionTotals {
        self.session.lock().unwrap().clone()
    }

    pub fn metrics_json(&self) -> Value {
        let q = self.exchanges.lock().unwrap();
        let st = self.session.lock().unwrap();
        serde_json::json!({
            "session": {
                "count": st.count,
                "failed": st.failed,
                "wire_bytes_in": st.wire_bytes_in,
                "bytes_out": st.bytes_out,
            },
            "window": {
                "count": q.len(),
                "domains": top_domains(q.iter(), 10),
            }
        })
    }

    pub fn ingest_console(&self, line: &LogLine) {
        let mut q = self.console.lock().unwrap();
        q.push_back(line.clone());
        while q.len() > self.limits.console_lines {
            q.pop_front();
        }
    }

    pub fn query_requests(&self, q: &ReqQuery) -> Vec<HttpExchange> {
        let serials = self.exchange_serials.lock().unwrap_or_else(|e| e.into_inner());
        let queue = self.exchanges.lock().unwrap();
        let pinned = self.pinned_req.lock().unwrap();
        let search = q.search.as_deref().map(|s| s.to_lowercase());
        let mut out: Vec<&HttpExchange> = Vec::new();
        for e in queue.iter().rev() {
            if out.len() >= q.limit {
                break;
            }
            if let Some(serial) = &q.serial {
                if serials.get(&e.id) != Some(serial) {
                    continue;
                }
            }
            if let Some(s) = &search {
                if !e.request.url.to_lowercase().contains(s.as_str()) {
                    continue;
                }
            }
            if let Some(h) = &q.host {
                if &e.request.host != h {
                    continue;
                }
            }
            let pinned_hit = pinned.contains(&e.id);
            let include = match q.status {
                StatusFilter::All => e.id > q.since_id,
                StatusFilter::Failed => (is_failed(e) && e.id > q.since_id) || pinned_hit,
            };
            if include {
                out.push(e);
            }
        }
        out.reverse();
        out.into_iter().cloned().collect()
    }

    pub fn observed_requests(&self, serial: &str, since_ms: u64, limit: usize) -> Vec<Value> {
        let serials = self.exchange_serials.lock().unwrap_or_else(|e| e.into_inner());
        let queue = self.exchanges.lock().unwrap();
        queue.iter().rev()
            .filter(|ex| ex.request.started_at > since_ms as f64 && serials.get(&ex.id).is_some_and(|s| s == serial))
            .take(limit)
            .map(|ex| {
                let path = ex.request.path.split(['?', '#']).next().unwrap_or_default();
                json!({
                    "id": ex.id,
                    "startedAt": ex.request.started_at,
                    "method": ex.request.method,
                    "host": ex.request.host,
                    "path": path,
                    "status": ex.response.as_ref().map(|r| r.status),
                    "failed": ex.error.is_some(),
                    "duration": ex.timing.total_ms,
                })
            })
            .collect()
    }

    pub fn request_detail(&self, id: u64) -> Option<HttpExchange> {
        self.exchanges.lock().unwrap().iter().rev().find(|e| e.id == id).cloned()
    }

    pub fn console_lines(&self, q: &ConsoleQuery) -> Vec<String> {
        let queue = self.console.lock().unwrap();
        let min_rank = q.min_level.as_deref().and_then(level_rank);
        let search = q.search.as_deref().map(|s| s.to_lowercase());
        let mut out: Vec<String> = Vec::new();
        for l in queue.iter().rev() {
            if out.len() >= q.limit {
                break;
            }
            let matches_level = l.is_crash
                || min_rank.map_or(true, |min| {
                    level_rank(&format!("{:?}", l.level)).map_or(true, |r| r >= min)
                });
            if !matches_level {
                continue;
            }
            if let Some(s) = &search {
                if !l.message.to_lowercase().contains(s.as_str()) {
                    continue;
                }
            }
            out.push(crate::format::log_line(l));
        }
        out.reverse();
        out
    }

    pub fn focus(&self) -> Value {
        let f = self.focus.lock().unwrap();
        if f.serial.is_none() {
            return json!({
                "no_target": true,
                "hint": "Select a target emulator in Beholder and start capture."
            });
        }
        let q = self.exchanges.lock().unwrap();
        let pinned = self.pinned_req.lock().unwrap();
        let logs = self.pinned_logs.lock().unwrap();
        let target = match (&f.serial, &f.avd) {
            (Some(s), Some(a)) => format!("{s} ({a})"),
            (Some(s), None) => s.clone(),
            _ => String::new(),
        };
        json!({
            "target": target,
            "capture": f.capture_on,
            "app": f.app,
            "requests": q.len(),
            "failures": q.iter().filter(|e| is_failed(e)).count(),
            "pinned_requests": q.iter().filter(|e| pinned.contains(&e.id))
                .map(crate::format::compact_line).collect::<Vec<_>>(),
            "pinned_logs": logs.iter().map(crate::format::log_line).collect::<Vec<_>>(),
        })
    }
}

fn level_rank(name: &str) -> Option<u8> {
    match name.to_lowercase().as_str() {
        "verbose" | "v" => Some(0),
        "debug" | "d" => Some(1),
        "info" | "i" => Some(2),
        "warn" | "w" => Some(3),
        "error" | "e" => Some(4),
        "fatal" | "f" => Some(5),
        _ => None,
    }
}

#[cfg(test)]
fn log_line(msg: &str) -> bh_console::LogLine {
    bh_console::LogLine {
        ts_ms: 1,
        level: bh_console::LogLevel::Warn,
        pid: 1,
        tid: 1,
        tag: "Test".into(),
        buffer: bh_console::LogBuffer::Main,
        message: msg.into(),
        is_crash: false,
        repeat_count: 1,
    }
}

#[cfg(test)]
mod tests {
    fn run(extra: Value) -> Value {
        let mut run = json!({ "results": [], "step": 0 });
        for (k, v) in extra.as_object().into_iter().flatten() {
            run[k] = v.clone();
        }
        run
    }

    #[test]
    fn progress_contains_only_the_folder_and_current_runs() {
        let store = AgentStore::new(AgentLimits::default());
        store.set_lab_dir(|| Some("example-lab".into()));
        store.try_start_lab_run(Some("emulator-5554"), run(json!({}))).unwrap();
        store.try_start_lab_run(Some("emulator-5556"), run(json!({}))).unwrap();
        let progress = store.lab_progress().unwrap();
        assert_eq!(progress.as_object().unwrap().len(), 3);
        assert_eq!(progress["dir"], "example-lab");
        assert_eq!(progress["running"], progress["runs"][0]);
        assert_eq!(progress["runs"][1]["serial"], "emulator-5556");
        store.finish_lab_run("emulator-5554");
        assert_eq!(store.lab_progress().unwrap()["running"]["serial"], "emulator-5556");
    }

    #[test]
    fn emulator_recording_requires_an_explicit_app_and_pins_it_for_the_session() {
        let store = named("");
        store.set_focus_app(Some("dev.example".into()));
        store.screenmap_begin("emulator-5554", None);
        assert!(store.case_recording(None, None).is_err());

        let store = named("dev.example");
        store.screenmap_begin("emulator-5554", None);
        let start = store.case_recording(None, None).unwrap();
        assert_eq!(start["app"], "dev.example");
        store.set_screenmap_options(|| bh_screenmap::Options { app: "dev.other".into(), ..Default::default() });
        assert_eq!(store.screenmap_app(), "dev.example");
        let end = store.case_recording(start["epoch"].as_u64(), start["since"].as_u64()).unwrap();
        assert_eq!(end["app"], "dev.example");
        store.screenmap_begin("emulator-5554", None);
        assert_eq!(store.case_recording(None, None).unwrap()["app"], "dev.other");
        store.screenmap_begin("phone", None);
        assert!(store.case_recording(None, None).is_err());
    }

    #[test]
    fn a_case_observes_only_new_taps_in_its_original_mapping_session() {
        use bh_screenmap::{Event, Kind, Seen};
        let store=AgentStore::new(AgentLimits::default());
        assert!(store.case_recording(None,None).is_err());
        store.screenmap_begin("emulator-5554",Some("dev.example".into()));
        store.screenmap_push(Event::Miss{time:0.,x:0.,y:0.});
        let start=store.case_recording(None,None).unwrap();
        let poll=|| store.case_recording(start["epoch"].as_u64(),start["since"].as_u64());
        let element=Seen{id:"add".into(),kind:Kind::TestId,bounds:[0.;4]};
        store.screenmap_push(Event::Snapshot{time:1.,elements:vec![element.clone()]});
        store.screenmap_push(Event::Tap{time:2.,element});
        store.screenmap_push(Event::Miss{time:3.,x:0.,y:0.});
        store.screenmap_push(Event::Unlocated { time: 4. });
        let draft=poll().unwrap();
        assert_eq!(draft["taps"],json!(["add",null,null]));
        assert_eq!(draft["candidates"],json!(["add"]));
        store.screenmap_begin("emulator-5556",Some("dev.example".into()));
        assert!(poll().is_err());
    }

    #[test]
    fn a_missing_target_can_only_use_clickable_ids_from_the_preceding_screen() {
        use bh_screenmap::{Event, Kind, Seen};
        let store = AgentStore::new(AgentLimits::default());
        store.screenmap_begin("emulator-5554", Some("dev.example".into()));
        let open = Seen { id: "open".into(), kind: Kind::TestId, bounds: [0.; 4] };
        let title = Seen { id: "title".into(), kind: Kind::ReadOnlyId, bounds: [0.; 4] };
        let snapshot = |time| Event::Snapshot { time, elements: vec![open.clone(), title.clone()] };
        let miss = |time| Event::Miss { time, x: 0., y: 0. };
        store.screenmap_push(snapshot(1.));
        let start = store.case_recording(None, None).unwrap();
        store.screenmap_push(miss(2.));
        store.screenmap_push(miss(3.));
        store.screenmap_push(snapshot(5.));
        store.screenmap_push(miss(4.));
        store.screenmap_push(snapshot(6.));
        store.screenmap_push(Event::Unlocated { time: 7. });
        store.screenmap_push(snapshot(8.));
        store.screenmap_push(Event::Screen { time: 9., name: "New".into() });
        store.screenmap_push(miss(10.));
        store.screenmap_push(Event::Snapshot { time: 11., elements: vec![title] });
        let read = store.case_recording(start["epoch"].as_u64(), start["since"].as_u64()).unwrap();
        assert_eq!(read["tapCandidates"], json!([["open"], [], [], [], []]));
        assert_eq!(read["finalCandidates"], json!(["title"]));
    }

    #[test]
    fn a_recorded_action_can_only_assert_the_last_screen_after_a_tap() {
        use bh_screenmap::{Event, Kind, Seen};
        let store = AgentStore::new(AgentLimits::default());
        store.screenmap_begin("emulator-5554", Some("dev.example".into()));
        let start = store.case_recording(None, None).unwrap();
        let read = || store.case_recording(start["epoch"].as_u64(), start["since"].as_u64()).unwrap();
        let element = Seen { id: "open".into(), kind: Kind::TestId, bounds: [0.; 4] };
        store.screenmap_push(Event::Snapshot { time: 1., elements: vec![element.clone()] });
        store.screenmap_push(Event::Tap { time: 2., element: element.clone() });
        assert_eq!(read()["finalCandidates"], json!([]));
        store.screenmap_push(Event::Snapshot { time: 3., elements: vec![Seen { id: "title".into(), ..element }] });
        assert_eq!(read()["candidates"], json!(["open", "title"]));
        assert_eq!(read()["finalCandidates"], json!(["title"]));
        store.screenmap_push(Event::Screen { time: 4., name: "Other".into() });
        assert_eq!(read()["finalCandidates"], json!([]));
    }

    #[test]
    fn lab_runs_overlap_only_on_different_serials() {
        let s = AgentStore::new(AgentLimits::default());
        s.try_start_lab_run(Some("emulator-5554"), run(json!({}))).unwrap();
        s.try_start_lab_run(Some("emulator-5556"), run(json!({}))).unwrap();
        let err = s.try_start_lab_run(Some("emulator-5554"), run(json!({}))).unwrap_err();
        assert!(err.contains("emulator-5554"));
        assert!(s.try_start_lab_run(None, run(json!({}))).is_err());
        s.update_lab_run_at("emulator-5556", |r| r["phase"] = json!("Running"));
        s.finish_lab_run("emulator-5554");
        s.finish_lab_run("emulator-5556");
        assert!(s.lab_runs.lock().unwrap().is_empty());
        s.try_start_lab_run(None, run(json!({}))).unwrap();
        assert!(s.try_start_lab_run(Some("emulator-5554"), run(json!({}))).is_err());
    }

    #[test]
    fn a_capture_run_is_exclusive_and_claims_cannot_overlap() {
        let s = AgentStore::new(AgentLimits::default());
        s.try_start_lab_run(Some("a"), run(json!({ "claims": ["t1"] }))).unwrap();
        assert!(s.try_start_lab_run(Some("b"), run(json!({ "exclusive": true }))).is_err());
        let err = s.try_start_lab_run(Some("b"), run(json!({ "claims": ["t1"] }))).unwrap_err();
        assert!(err.contains("t1") && err.contains('a'));
        s.try_start_lab_run(Some("b"), run(json!({ "claims": ["t2"] }))).unwrap();
        s.finish_lab_run("a");
        s.finish_lab_run("b");
        s.try_start_lab_run(Some("a"), run(json!({ "exclusive": true }))).unwrap();
        assert!(s.try_start_lab_run(Some("b"), run(json!({}))).is_err());
    }

    #[test]
    fn a_lab_queue_waits_for_an_idle_lab_and_stops_with_every_run() {
        let store = AgentStore::new(AgentLimits::default());
        store.set_lab_dir(|| Some(std::path::PathBuf::from("/nowhere")));
        assert!(store.lab_progress().unwrap()["queue"].is_null());
        store.try_start_lab_run(Some("a"), json!({})).unwrap();
        assert!(store.start_lab_queue(json!({ "columns": [{}] })).is_err());
        store.finish_lab_run("a");
        store.start_lab_queue(json!({ "columns": [{}] })).unwrap();
        assert!(store.start_lab_queue(json!({})).is_err());
        assert!(store.try_start_lab_run(Some("b"), json!({})).is_err());
        store.try_start_lab_run(Some("a"), json!({ "column": {} })).unwrap();
        store.stop_lab_runs(Some("a")).unwrap();
        assert!(!store.lab_queue_stopped());
        store.stop_lab_runs(None).unwrap();
        assert!(store.lab_queue_stopped());
        store.update_lab_queue(|queue| queue["done"] = json!(true));
        store.finish_lab_run("a");
        assert_eq!(store.lab_progress().unwrap()["queue"]["stopped"], true);
        store.try_start_lab_run(Some("b"), json!({})).unwrap();
        store.finish_lab_run("b");
        store.start_lab_queue(json!({ "columns": [] })).unwrap();
        assert!(!store.lab_queue_stopped());
    }

    #[test]
    fn stopping_targets_one_serial_or_all_and_failed_runs_stay_listed() {
        let s = AgentStore::new(AgentLimits::default());
        s.try_start_lab_run(Some("a"), run(json!({}))).unwrap();
        s.try_start_lab_run(Some("b"), run(json!({}))).unwrap();
        s.update_lab_run_at("a", |r| r["pid"] = json!(11));
        s.update_lab_run_at("b", |r| r["pid"] = json!(22));
        assert!(s.stop_lab_runs(Some("c")).is_err());
        assert!(s.stop_lab_runs(Some("")).is_err());
        assert!(!s.lab_run_stopped("a") && !s.lab_run_stopped("b"));
        assert_eq!(s.stop_lab_runs(Some("a")).unwrap(), vec![11]);
        assert!(s.lab_run_stopped("a") && !s.lab_run_stopped("b"));
        assert_eq!(s.stop_lab_runs(None).unwrap().len(), 2);
        s.finish_lab_run("a");
        s.finish_lab_run("b");
        let runs = s.lab_runs.lock().unwrap();
        assert_eq!(runs.len(), 2);
        assert!(runs.iter().all(|(_, r)| r["done"] == true));
        drop(runs);
        s.try_start_lab_run(Some("a"), run(json!({}))).unwrap();
        s.try_start_lab_run(Some("b"), run(json!({}))).unwrap();
        s.stop_lab_runs(Some("b")).unwrap();
        s.finish_lab_run("b");
        s.try_start_lab_run(Some("c"), run(json!({}))).unwrap();
        assert_eq!(s.lab_runs.lock().unwrap().len(), 3);
    }

    #[test]
    fn boot_cancellation_survives_assignment_and_rejects_a_replacement() {
        let store = AgentStore::new(AgentLimits::default());
        store.set_lab_dir(|| Some("lab".into()));
        let start = || {
            store.try_start_lab_run(Some(""), run(json!({"device":"", "startedAt":10}))).unwrap();
            store.lab_progress().unwrap()["running"]["runId"].as_u64().unwrap()
        };
        let first = start();
        assert!(store.stop_lab_runs(Some("")).is_err());
        assert_eq!(store.stop_selected_run(first, None), Ok(None));
        assert!(store.lab_run_stopped(""));
        store.finish_lab_run("");
        let second = start();
        store.update_lab_run_at("", |r| {
            r["device"] = json!("emulator-5554");
            r["startedAt"] = json!(20);
        });
        assert!(store.stop_selected_run(first, None).is_err());
        assert!(!store.lab_run_stopped(""));
        assert_eq!(store.stop_selected_run(second, None), Ok(None));
        assert!(store.lab_run_stopped(""));
    }

    #[test]
    fn a_receiver_without_scoped_cancellation_never_shares_a_live_run() {
        let store = AgentStore::new(AgentLimits::default());
        let start = |key| store.try_start_lab_run(Some(key), run(json!({"profile": key})));
        start("a").unwrap();
        start("b").unwrap();
        assert!(store.require_exclusive_lab_run("b").is_err());
        store.finish_lab_run("b");
        store.require_exclusive_lab_run("a").unwrap();
        assert!(start("b").is_err());
    }

    #[test]
    fn scheduled_installs_reserve_only_the_selected_live_pair() {
        let store = AgentStore::new(AgentLimits::default());
        let start = |key, file, regression: Value| store.try_start_lab_run(Some(key), run(json!({
            "profile": key, "catalog": file, "claims": [file], "regression": regression,
        })));
        let peer = || json!({"peer":"attempt-a"});
        assert!(start("b", "cart", peer()).is_err());
        start("a", "shop", json!({"partner":"cart"})).unwrap();
        assert!(start("b", "cart", peer()).is_err());
        store.update_lab_run_at("a", |r| r["regression"]["id"] = json!("attempt-a"));
        assert!(start("b", "cart", Value::Null).is_err());
        assert!(start("b", "cart", json!({})).is_err());
        assert!(start("b", "cart", json!({"peer":"stale"})).is_err());
        assert!(start("b", "other", peer()).is_err());
        start("b", "cart", peer()).unwrap();
        store.finish_lab_run("b");
        assert!(start("b", "cart", peer()).is_err());
        store.update_lab_run_at("a", |r| r["regression"]["partner"] = json!("cart"));
        store.update_lab_run_at("a", |r| r["stopped"] = json!(true));
        assert!(start("b", "cart", peer()).is_err());
        store.finish_lab_run("a");
        start("a", "shop", json!({"id":"attempt-a"})).unwrap();
        assert!(start("b", "cart", peer()).is_err());
        store.finish_lab_run("a");
        start("a", "shop", Value::Null).unwrap();
        assert!(start("b", "cart", json!({})).is_err());
    }

    #[test]
    fn clean_installs_reserve_two_profiles_and_stop_only_the_matching_attempt() {
        let store = AgentStore::new(AgentLimits::default());
        store.set_lab_dir(|| Some("lab".into()));
        let start = |key, module| store.try_start_lab_run(Some(key), run(json!({
            "profile": key, "catalog": module, "claims": [module], "startedAt": 10,
        })));
        start("profile:a", "shop").unwrap();
        assert!(start("profile:a", "cart").is_err());
        assert!(start("profile:b", "shop").is_err());
        assert!(store.try_start_lab_run(Some("other"), run(json!({}))).is_err());
        start("profile:b", "cart").unwrap();
        assert!(start("profile:c", "browse").is_err());
        let progress = store.lab_progress().unwrap();
        assert!(progress["runs"][0]["serial"].is_null());
        let id = progress["runs"][0]["runId"].as_u64().unwrap();
        for (key, serial, pid) in [("profile:a", "emulator-5554", 11), ("profile:b", "emulator-5556", 12)] {
            store.update_lab_run_at(key, |r| {
                r["device"] = json!(serial);
                r["pid"] = json!(pid);
            });
        }
        assert_eq!(store.lab_progress().unwrap()["runs"][1]["serial"], "emulator-5556");
        assert_eq!(store.observed_lab_run("emulator-5554", 1).unwrap()["runId"], id);
        assert!(store.stop_observed_run("emulator-5556", id, 10).is_err());
        assert_eq!(store.stop_observed_run("emulator-5554", id, 10), Ok(Some(11)));
        assert!(start("profile:c", "browse").is_err());
        store.finish_lab_run("profile:a");
        start("profile:a", "shop").unwrap();
        assert!(store.stop_selected_run(id, None).is_err());
        assert!(!store.lab_run_stopped("profile:b"));
        assert_eq!(store.active_lab_runs(), 2);
    }

    #[test]
    fn stopping_cannot_change_a_report_being_saved() {
        let store = AgentStore::new(AgentLimits::default());
        store.try_start_lab_run(Some("a"), run(json!({"startedAt":10, "finishing":true}))).unwrap();
        let id = store.observed_lab_run("a", 1).unwrap()["runId"].as_u64().unwrap();
        assert!(store.stop_selected_run(id, None).is_err());
        assert!(store.stop_lab_runs(Some("a")).is_err());
        assert!(store.stop_lab_runs(None).unwrap().is_empty());
        assert!(!store.lab_run_stopped("a"));
    }

    #[test]
    fn canvas_stop_only_reaches_the_observed_job_once() {
        let store = AgentStore::new(AgentLimits::default());
        let job = || run(json!({"startedAt":10,"pid":11}));
        store.try_start_lab_run(Some("a"), job()).unwrap();
        store.try_start_lab_run(Some("b"), job()).unwrap();
        let id = store.observed_lab_run("a", 1).unwrap()["runId"].as_u64().unwrap();
        assert!(store.stop_observed_run("b", id, 10).is_err());
        assert!(store.stop_observed_run("a", id, 9).is_err());
        assert_eq!(store.stop_observed_run("a", id, 10), Ok(Some(11)));
        assert!(store.stop_observed_run("a", id, 10).is_err());
        assert!(store.lab_run_stopped("a") && !store.lab_run_stopped("b"));
        store.finish_lab_run("a");
        store.try_start_lab_run(Some("a"), job()).unwrap();
        assert!(store.stop_observed_run("a", id, 10).is_err());
        assert!(!store.lab_run_stopped("a"));
    }

    #[test]
    fn a_batch_start_is_all_or_nothing() {
        let s = AgentStore::new(AgentLimits::default());
        s.try_start_lab_run(Some("b"), run(json!({}))).unwrap();
        let batch = vec![(Some("a".to_string()), run(json!({}))), (Some("b".to_string()), run(json!({})))];
        assert!(s.try_start_lab_runs(batch).is_err());
        assert_eq!(s.lab_runs.lock().unwrap().len(), 1);
        let batch = vec![(Some("a".to_string()), run(json!({}))), (Some("c".to_string()), run(json!({})))];
        s.try_start_lab_runs(batch).unwrap();
        assert_eq!(s.lab_runs.lock().unwrap().len(), 3);
        let dup = vec![(Some("d".to_string()), run(json!({}))), (Some("d".to_string()), run(json!({})))];
        assert!(s.try_start_lab_runs(dup).is_err());
    }

    #[test]
    fn requests_are_tagged_by_serial_and_filterable() {
        let s = AgentStore::new(AgentLimits::default());
        let started = |id: u64, path: &str| TrafficEvent::ExchangeStarted { id, request: req(id, path) };
        s.tag_exchange(1, "a");
        s.tag_exchange(2, "b");
        s.ingest_traffic(&started(1, "/one"));
        s.ingest_traffic(&started(2, "/two"));
        s.ingest_traffic(&started(3, "/three"));
        let all = ReqQuery { status: StatusFilter::All, ..ReqQuery::default() };
        assert_eq!(s.query_requests(&all).len(), 3);
        let only_b = ReqQuery { status: StatusFilter::All, serial: Some("b".into()), ..ReqQuery::default() };
        let rows = s.query_requests(&only_b);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 2);
    }

    #[test]
    fn observation_survives_lab_completion_without_keeping_a_run_active() {
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        let slot = LabSlot::new(store.clone(), Some("a"));
        store.try_start_lab_run(Some("a"), run(json!({
            "startedAt": 12, "queue": ["next"], "results": [{"ok": false}]
        }))).unwrap();
        slot.report_step(&json!({"index":1, "status":"fail", "target":"price", "reason":"Expected 100"}));
        assert_eq!(store.observed_lab_run("a", 10).unwrap()["step"], 2);
        store.finish_lab_run("a");
        assert!(store.lab_runs.lock().unwrap().is_empty());
        let done = store.observed_lab_run("a", 10).unwrap();
        assert_eq!(done["done"], true);
        assert_eq!(done["results"][0]["ok"], false);
        assert_eq!(done["stepFailure"], json!({"step": 2, "reason": "Expected 100"}));
        store.try_start_lab_run(Some("a"), json!({"phase": "canvas"})).unwrap();
        assert!(store.device_busy("a"));
        assert!(store.try_start_lab_run(Some("a"), json!({})).is_err());
        store.finish_lab_run("a");
        assert_eq!(store.observed_lab_run("a", 10), Some(done.clone()));
        assert!(done.get("queue").is_none());
        assert!(store.observed_lab_run("b", 10).is_none());
        assert!(store.observed_lab_run("a", 12).is_none());
        store.try_start_lab_run(None, run(json!({"device": "a", "startedAt": 20}))).unwrap();
        assert_eq!(store.observed_lab_run("a", 10).unwrap()["startedAt"], 20);
        store.finish_lab_run("");
        assert_eq!(store.observed_lab_run("a", 12).unwrap()["startedAt"], 20);
        store.try_start_lab_run(Some("a"), run(json!({"device":"b","startedAt":30}))).unwrap();
        assert!(store.observed_lab_run("a", 20).is_none());
    }

    #[test]
    fn observations_exclude_unassigned_other_and_pre_attachment_traffic() {
        let store = AgentStore::new(AgentLimits::default());
        for (id, serial) in [(1, "a"), (2, "b"), (3, "a"), (4, "a")] {
            store.tag_exchange(id, serial);
        }
        for id in 1..=5 {
            let mut request = req(id, "/price?private=1");
            request.started_at = id as f64;
            store.ingest_traffic(&TrafficEvent::ExchangeStarted { id, request });
        }
        let rows = store.observed_requests("a", 1, 20);
        assert_eq!(rows.iter().map(|r| r["id"].as_u64().unwrap()).collect::<Vec<_>>(), [4, 3]);
        assert_eq!(rows[0]["path"], "/price");
        assert!(rows[0].get("body").is_none());
        assert_eq!(store.observed_requests("a", 1, 1), rows[..1]);
    }

    #[test]
    fn default_run_blocks_device_changes_until_it_finishes() {
        let s = AgentStore::new(AgentLimits::default());
        s.try_start_lab_run(None, run(json!({}))).unwrap();
        assert!(s.device_busy("emulator-5554"));
        s.finish_lab_run("");
        assert!(!s.device_busy("emulator-5554"));
    }

    #[test]
    fn a_device_is_taken_by_another_active_run_only() {
        let s = AgentStore::new(AgentLimits::default());
        s.try_start_lab_run(Some("a"), run(json!({}))).unwrap();
        s.try_start_lab_run(Some("b"), run(json!({}))).unwrap();
        s.update_lab_run_at("b", |r| r["device"] = json!("emulator-5554"));
        assert_eq!(s.active_lab_runs(), 2);
        assert!(s.lab_device_taken("a", "emulator-5554"));
        assert!(!s.lab_device_taken("b", "emulator-5554"));
        assert!(s.lab_device_taken("b", "a"));
        assert!(!s.lab_device_taken("a", "a"));
        s.finish_lab_run("b");
        assert!(!s.lab_device_taken("a", "emulator-5554"));
    }

    #[test]
    fn a_slot_updates_only_its_own_run() {
        let s = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        s.try_start_lab_run(Some("a"), run(json!({}))).unwrap();
        s.try_start_lab_run(Some("b"), run(json!({}))).unwrap();
        let slot = LabSlot::new(s.clone(), Some("b"));
        slot.update_lab_run(|r| r["phase"] = json!("Running"));
        let runs = s.lab_runs.lock().unwrap();
        assert_eq!(runs[0].1["phase"], Value::Null);
        assert_eq!(runs[1].1["phase"], "Running");
        assert_eq!(runs[1].1["serial"], "b");
    }

    use super::*;
    use bh_core::types::{BodyCapture, HttpRequest};

    fn req(_id: u64, path: &str) -> HttpRequest {
        HttpRequest {
            method: "POST".into(),
            url: format!("https://a.dev{path}"),
            host: "a.dev".into(),
            path: path.into(),
            headers: vec![],
            body: None,
            started_at: 1_700_000_000_000.0,
            routed: None,
        }
    }

    fn started(id: u64, path: &str) -> TrafficEvent {
        TrafficEvent::ExchangeStarted { id, request: req(id, path) }
    }

    fn completed(id: u64, status: u16) -> TrafficEvent {
        TrafficEvent::ExchangeCompleted {
            id,
            response: bh_core::types::HttpResponse {
                status,
                headers: vec![],
                body: Some(BodyCapture::from_bytes(b"{}", Some("application/json".into()), 1024)),
                ended_at: 1_700_000_000_100.0,
            },
            timing: bh_core::types::Timing { ttfb_ms: Some(10), download_ms: Some(5), total_ms: Some(50) },
            protocol: "http/1.1".into(),
        }
    }

    #[test]
    fn ingest_and_metrics_do_not_deadlock() {
        let s = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        let n = 20_000u64;
        for id in 0..n {
            s.ingest_traffic(&started(id, "/x"));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let a = s.clone();
        let tx_a = tx.clone();
        std::thread::spawn(move || {
            for id in 0..n {
                a.ingest_traffic(&completed(id, 500));
            }
            tx_a.send(()).ok();
        });
        let b = s.clone();
        std::thread::spawn(move || {
            for _ in 0..n {
                b.metrics_json();
            }
            tx.send(()).ok();
        });
        for _ in 0..2 {
            rx.recv_timeout(std::time::Duration::from_secs(20)).expect("deadlock");
        }
    }

    #[test]
    fn screen_hook_receives_only_screen_views_from_the_active_session() {
        let s = AgentStore::new(AgentLimits::default());
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        s.set_screen_hook(move |name, epoch| sink.lock().unwrap().push((name, epoch)));
        s.screenmap_begin("a", None);
        let epoch = s.mapping_session().unwrap();
        s.ingest_traffic(&started(1, "/login"));
        s.ingest_traffic(&completed(1, 200));
        s.ingest_traffic(&signal(2, "HOME", 1000.0));
        assert_eq!(*seen.lock().unwrap(), vec![("HOME".to_string(), epoch)]);
        s.screenmap_end();
        assert!(s.mapping_session().is_none());
        s.screenmap_begin("a", None);
        assert_ne!(s.mapping_session(), Some(epoch));
    }

    #[test]
    fn screenmap_adds_the_screens_declared_in_the_project() {
        let root = std::env::temp_dir().join(format!("bh-agent-project-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Nav.tsx"), "export const N = () => <S.Screen name=\"Declared\" />;").unwrap();
        let s = AgentStore::new(AgentLimits::default());
        let project = root.display().to_string();
        s.set_screenmap_options(move || bh_screenmap::Options {
            app: "com.app".into(),
            project: Some(project.clone()),
            ..Default::default()
        });
        let status = s.screenmap_status(None);
        assert_eq!(status.project_error, None);
        assert_eq!(status.map.screens[0].name, "Declared");
        assert_eq!(status.map.screens[0].navigator.as_deref(), Some("Nav"));
        assert!(status.map.generated_at > 0);
        assert_eq!(s.screenmap().screens.len(), 1);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn screenmap_reports_an_unreadable_project_and_keeps_the_traffic_map() {
        let s = AgentStore::new(AgentLimits::default());
        s.set_screenmap_options(|| bh_screenmap::Options {
            app: "com.app".into(),
            project: Some("/definitely/not/here".into()),
            ..Default::default()
        });
        let status = s.screenmap_status(None);
        assert!(status.project_error.unwrap().contains("/definitely/not/here"));
        assert!(status.map.screens.is_empty());
        let json = serde_json::to_value(s.screenmap_status(None)).unwrap();
        assert!(json["projectError"].is_string());
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-agent-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn signal(id: u64, screen: &str, at: f64) -> TrafficEvent {
        let body = format!(
            r#"{{"events":[{{"event_type":"screen_viewed","event_properties":{{"title":"{screen}"}},"time":{at}}}]}}"#
        );
        TrafficEvent::ExchangeStarted {
            id,
            request: HttpRequest {
                method: "POST".into(),
                url: "https://api2.amplitude.com/2/httpapi".into(),
                host: "api2.amplitude.com".into(),
                path: "/2/httpapi".into(),
                headers: vec![],
                body: Some(BodyCapture::from_bytes(body.as_bytes(), None, 4096)),
                started_at: at,
                routed: None,
            },
        }
    }

    fn element(id: &str) -> bh_screenmap::Seen {
        bh_screenmap::Seen { id: id.into(), kind: bh_screenmap::Kind::TestId, bounds: [0.1, 0.1, 0.2, 0.1] }
    }

    fn named(app: &str) -> AgentStore {
        let s = AgentStore::new(AgentLimits::default());
        let app = app.to_string();
        s.set_screenmap_options(move || bh_screenmap::Options { app: app.clone(), ..Default::default() });
        s
    }

    fn visits(map: &bh_screenmap::ScreenMap, name: &str) -> u64 {
        map.screens.iter().find(|s| s.name == name).map(|s| s.visits).unwrap_or(0)
    }

    #[test]
    fn mapping_ignores_background_traffic_and_other_devices() {
        let s = named("com.app");
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        s.set_screen_hook(move |name, _| sink.lock().unwrap().push(name));
        s.set_capture(true);
        s.ingest_traffic(&signal(1, "OFF", 1000.0));
        assert!(seen.lock().unwrap().is_empty());
        s.screenmap_begin("a", None);
        s.tag_exchange(2, "b");
        s.ingest_traffic(&signal(2, "OTHER", 2000.0));
        s.tag_exchange(3, "a");
        s.ingest_traffic(&signal(3, "HOME", 3000.0));
        let map = s.screenmap_status(None).map;
        assert_eq!(visits(&map, "OTHER"), 0);
        assert_eq!(visits(&map, "HOME"), 1);
        s.screenmap_end();
        s.ingest_traffic(&signal(4, "AFTER", 4000.0));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn signals_during_a_session_become_screens() {
        let s = named("com.app");
        s.screenmap_begin("emulator-5554", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.ingest_traffic(&signal(2, "CART", 2000.0));
        let status = s.screenmap_status(None);
        assert!(status.live);
        assert_eq!(status.session_started_at, s.screenmap_status(None).session_started_at);
        assert_eq!(visits(&status.map, "HOME"), 1);
        assert_eq!(visits(&status.map, "CART"), 1);
        assert_eq!(status.map.transitions.len(), 1);
        assert_eq!(status.map.sessions[0].device, "emulator-5554");
        assert!(status.steps.contains_key("CART"));
    }

    fn in_session(event: TrafficEvent, session: u64) -> TrafficEvent {
        let TrafficEvent::ExchangeStarted { id, mut request } = event else { unreachable!() };
        let text = request.body.as_ref().unwrap().text.replace(r#""time":"#, &format!(r#""session_id":{session},"time":"#));
        request.body = Some(BodyCapture::from_bytes(text.as_bytes(), None, 4096));
        TrafficEvent::ExchangeStarted { id, request }
    }

    #[test]
    fn a_new_app_session_id_breaks_the_transition() {
        let s = named("com.app");
        s.screenmap_begin("emulator-5554", None);
        s.ingest_traffic(&in_session(signal(1, "HOME", 1000.0), 1));
        s.ingest_traffic(&in_session(signal(2, "CART", 2000.0), 1));
        s.ingest_traffic(&in_session(signal(3, "SPLASH", 3000.0), 2));
        let status = s.screenmap_status(None);
        let pairs: Vec<_> = status.map.transitions.iter().map(|t| (t.from.as_str(), t.to.as_str())).collect();
        assert_eq!(pairs, [("HOME", "CART")]);
        assert_eq!(visits(&status.map, "SPLASH"), 1);
    }

    #[test]
    fn the_missing_signal_warning_waits_for_several_taps() {
        let s = named("com.app");
        s.screenmap_begin("emulator-5554", None);
        let tap = |time: f64| bh_screenmap::Event::Tap { time, element: element("go") };
        s.screenmap_push(tap(1000.0));
        assert_eq!(s.screenmap_status(None).signal_warning, None);
        s.screenmap_push(tap(17_000.0));
        assert!(s.screenmap_status(None).signal_warning.unwrap().contains("No screen views arrived"));
    }

    #[test]
    fn nothing_is_recorded_without_a_session() {
        let dir = scratch("nosession");
        let s = named("com.app");
        s.set_screenmap_dir(dir.clone());
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.screenmap_push(bh_screenmap::Event::Screen { time: 1.0, name: "X".into() });
        s.screenmap_flush();
        let status = s.screenmap_status(None);
        assert!(!status.live);
        assert!(status.map.screens.is_empty());
        assert!(!dir.exists());
        s.screenmap_begin("d", None);
        s.screenmap_end();
        s.ingest_traffic(&signal(2, "HOME", 2000.0));
        assert!(s.screenmap_status(None).map.screens.is_empty());
    }

    #[test]
    fn two_sessions_add_up_on_disk_and_in_the_status() {
        let dir = scratch("twosessions");
        let s = named("com.app");
        s.set_screenmap_dir(dir.clone());
        s.screenmap_begin("emu", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.screenmap_end();
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.screenmap_begin("emu", None);
        s.ingest_traffic(&signal(2, "HOME", 5000.0));
        let live = s.screenmap_status(None);
        assert_eq!(visits(&live.map, "HOME"), 2);
        assert_eq!(live.map.sessions.len(), 2);
        s.screenmap_end();
        let stored = bh_screenmap::persist::load(&dir, "com.app").unwrap().unwrap();
        assert_eq!(visits(&stored, "HOME"), 2);
        assert_eq!(stored.sessions.len(), 2);
        let after = s.screenmap_status(None);
        assert!(!after.live);
        assert_eq!(visits(&after.map, "HOME"), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn flushing_twice_changes_nothing() {
        let dir = scratch("flushtwice");
        let s = named("com.app");
        s.set_screenmap_dir(dir.clone());
        s.screenmap_begin("emu", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.screenmap_flush();
        let first = bh_screenmap::persist::load(&dir, "com.app").unwrap().unwrap();
        s.screenmap_flush();
        s.screenmap_push(bh_screenmap::Event::Screen { time: 2000.0, name: "CART".into() });
        s.screenmap_flush();
        s.screenmap_flush();
        let second = bh_screenmap::persist::load(&dir, "com.app").unwrap().unwrap();
        assert_eq!(visits(&first, "HOME"), 1);
        assert_eq!(visits(&second, "HOME"), 1);
        assert_eq!(visits(&second, "CART"), 1);
        assert_eq!(second.sessions.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn app_identity_follows_the_documented_order_and_sticks_after_a_flush() {
        let configured = named("com.configured");
        configured.set_focus_app(Some("com.focus".into()));
        configured.screenmap_begin("d", Some("com.package".into()));
        assert_eq!(configured.screenmap_app(), "com.configured");

        let s = named("");
        s.set_focus_app(Some("com.focus".into()));
        s.screenmap_begin("d", Some("com.package".into()));
        assert_eq!(s.screenmap_app(), "com.package");

        let s = named("");
        s.set_focus_app(Some("com.focus".into()));
        s.screenmap_begin("d", None);
        assert_eq!(s.screenmap_app(), "com.focus");

        let s = named("");
        s.screenmap_begin("d", None);
        assert_eq!(s.screenmap_app(), "");
        s.screenmap_note_package("com.launcher");
        assert_eq!(s.screenmap_app(), "");
        s.ingest_traffic(&signal(1, "HOME", 1.0));
        s.screenmap_note_package("com.noted");
        assert_eq!(s.screenmap_app(), "com.noted");
        s.screenmap_flush();
        s.set_focus_app(Some("com.other".into()));
        s.screenmap_note_package("com.later");
        assert_eq!(s.screenmap_app(), "com.noted");
        assert_eq!(s.screenmap_status(None).map.app, "com.noted");
    }

    #[test]
    fn a_stored_app_that_is_not_live_is_served_from_disk() {
        let dir = scratch("stored");
        let s = named("com.live");
        s.set_screenmap_dir(dir.clone());
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.screenmap_end();
        let other = named("com.other");
        other.set_screenmap_dir(dir.clone());
        other.screenmap_begin("d", None);
        other.ingest_traffic(&signal(1, "LOGIN", 1000.0));
        let status = other.screenmap_status(Some("com.live"));
        assert!(!status.live);
        assert_eq!(status.session_started_at, None);
        assert_eq!(status.map.app, "com.live");
        assert_eq!(visits(&status.map, "HOME"), 1);
        assert_eq!(visits(&status.map, "LOGIN"), 0);
        assert!(other.screenmap_status(None).live);
        assert_eq!(bh_screenmap::persist::list(&dir).len(), 1);
        other.screenmap_end();
        let latest = other.screenmap_status(None);
        assert_eq!(latest.map.app, "com.other");
        let empty = other.screenmap_status(Some("com.unknown"));
        assert_eq!(empty.map.version, 2);
        assert!(empty.map.screens.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apps_and_session_rows_are_listed_newest_first() {
        let dir = scratch("apps");
        let s = named("com.one");
        s.set_screenmap_dir(dir.clone());
        s.screenmap_begin("d1", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.screenmap_push(bh_screenmap::Event::Snapshot { time: 1100.0, elements: vec![element("a")] });
        s.screenmap_push(bh_screenmap::Event::Tap { time: 1200.0, element: element("a") });
        s.ingest_traffic(&signal(2, "CART", 1500.0));
        s.screenmap_end();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let t = named("com.two");
        t.set_screenmap_dir(dir.clone());
        t.screenmap_begin("d2", None);
        t.ingest_traffic(&signal(3, "LOGIN", 9000.0));
        let (apps, rows) = t.screenmap_apps();
        assert_eq!(apps.len(), 2);
        let one = apps.iter().find(|a| a.app == "com.one").unwrap();
        assert_eq!((one.screens, one.transitions, one.elements, one.sessions), (2, 1, 1, 1));
        assert!(!one.live);
        assert!(one.shots.is_empty());
        let two = apps.iter().find(|a| a.app == "com.two").unwrap();
        assert!(two.live);
        assert_eq!(two.screens, 1);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].app.as_str(), rows[0].device.as_str()), ("com.two", "d2"));
        assert_eq!(rows[1].app, "com.one");
        assert_eq!(rows[1].new_taps, 1);
        assert!(rows[0].started_at >= rows[1].started_at);
        let json = serde_json::to_value(&rows[0]).unwrap();
        assert!(json["startedAt"].is_u64() && json["newScreens"].is_u64());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apps_list_their_stored_screenshots() {
        let root = scratch("shots");
        let dir = root.join("maps");
        let s = named("com.one");
        s.set_screenmap_dir(dir.clone());
        s.screenmap_begin("d1", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.ingest_traffic(&signal(2, "CART", 2000.0));
        s.screenmap_end();
        let screens = root.join("screens");
        for name in ["HOME", "CART"] {
            let file = bh_screenmap::screens::screen_file(&screens, "com.one", name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, b"png").unwrap();
        }
        let (apps, _) = s.screenmap_apps();
        assert_eq!(apps[0].shots, vec!["CART".to_string(), "HOME".to_string()]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn polling_an_unchanged_session_does_not_rebuild_the_live_map() {
        let s = named("com.app");
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.ingest_traffic(&signal(2, "CART", 2000.0));
        let builds = || LIVE_BUILDS.with(|b| b.get());
        let first = s.screenmap_status(None);
        let after_first = builds();
        for _ in 0..5 {
            let polled = s.screenmap_status(None);
            assert_eq!(polled.map.screens, first.map.screens);
            assert_eq!(polled.map.transitions, first.map.transitions);
        }
        assert_eq!(builds(), after_first);
        s.ingest_traffic(&signal(3, "LOGIN", 3000.0));
        let changed = s.screenmap_status(None);
        assert_eq!(builds(), after_first + 1);
        assert_eq!(visits(&changed.map, "LOGIN"), 1);
    }

    #[test]
    fn a_reset_invalidates_the_cached_live_map() {
        let s = named("com.app");
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        assert_eq!(visits(&s.screenmap_status(None).map, "HOME"), 1);
        s.screenmap_reset("com.app").unwrap();
        assert_eq!(visits(&s.screenmap_status(None).map, "HOME"), 0);
    }

    #[test]
    fn reset_removes_the_file_and_clears_a_live_session() {
        let dir = scratch("reset");
        let s = named("com.app");
        s.set_screenmap_dir(dir.clone());
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.screenmap_flush();
        assert!(bh_screenmap::persist::map_file(&dir, "com.app").exists());
        s.screenmap_reset("com.app").unwrap();
        assert!(!bh_screenmap::persist::map_file(&dir, "com.app").exists());
        let status = s.screenmap_status(None);
        assert!(status.live);
        assert!(status.map.screens.is_empty());
        s.ingest_traffic(&signal(2, "CART", 2000.0));
        s.screenmap_flush();
        let stored = bh_screenmap::persist::load(&dir, "com.app").unwrap().unwrap();
        assert_eq!(visits(&stored, "CART"), 1);
        assert_eq!(visits(&stored, "HOME"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn plain(id: u64, at: f64) -> TrafficEvent {
        TrafficEvent::ExchangeStarted {
            id,
            request: HttpRequest {
                method: "GET".into(),
                url: "https://a.dev/x".into(),
                host: "a.dev".into(),
                path: "/x".into(),
                headers: vec![],
                body: None,
                started_at: at,
                routed: None,
            },
        }
    }

    #[test]
    fn requests_are_scoped_to_the_visit_window_of_the_screen() {
        let s = named("com.app");
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.ingest_traffic(&plain(10, 1500.0));
        s.ingest_traffic(&plain(11, 1900.0));
        s.ingest_traffic(&signal(2, "CART", 2000.0));
        s.ingest_traffic(&plain(12, 2500.0));
        assert_eq!(s.screenmap_requests("com.app", "HOME"), vec![10, 11]);
        assert_eq!(s.screenmap_requests("com.app", "CART"), vec![12]);
        assert!(s.screenmap_requests("com.app", "NOPE").is_empty());
    }

    #[test]
    fn two_visits_to_the_same_screen_both_count() {
        let s = named("com.app");
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.ingest_traffic(&plain(10, 1100.0));
        s.ingest_traffic(&signal(2, "CART", 2000.0));
        s.ingest_traffic(&plain(11, 2100.0));
        s.ingest_traffic(&signal(3, "HOME", 3000.0));
        s.ingest_traffic(&plain(12, 3100.0));
        assert_eq!(s.screenmap_requests("com.app", "HOME"), vec![10, 12]);
    }

    #[test]
    fn requests_apply_the_device_clock_offset() {
        let s = named("com.app");
        s.screenmap_begin("d", None);
        s.screenmap_set_clock(500.0);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.ingest_traffic(&signal(2, "CART", 2000.0));
        s.ingest_traffic(&plain(10, 600.0));
        s.ingest_traffic(&plain(11, 1600.0));
        assert_eq!(s.screenmap_requests("com.app", "HOME"), vec![10]);
        assert_eq!(s.screenmap_requests("com.app", "CART"), vec![11]);
    }

    #[test]
    fn requests_come_only_from_the_mapped_device() {
        let s = named("com.app");
        s.screenmap_begin("a", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.tag_exchange(10, "a");
        s.ingest_traffic(&plain(10, 1100.0));
        s.tag_exchange(11, "b");
        s.ingest_traffic(&plain(11, 1200.0));
        assert_eq!(s.screenmap_requests("com.app", "HOME"), vec![10]);
    }

    #[test]
    fn requests_exclude_the_signal_requests_themselves() {
        let s = named("com.app");
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.ingest_traffic(&plain(10, 1100.0));
        s.ingest_traffic(&signal(2, "HOME", 1200.0));
        assert_eq!(s.screenmap_requests("com.app", "HOME"), vec![10]);
    }

    #[test]
    fn requests_are_empty_for_other_apps_and_without_a_session() {
        let s = named("com.app");
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.ingest_traffic(&plain(10, 1100.0));
        assert!(s.screenmap_requests("com.app", "HOME").is_empty());
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(2, "HOME", 2000.0));
        s.ingest_traffic(&plain(11, 2100.0));
        assert!(s.screenmap_requests("com.other", "HOME").is_empty());
        assert_eq!(s.screenmap_requests("com.app", "HOME"), vec![11]);
    }

    #[test]
    fn declared_screens_are_merged_only_into_the_configured_or_live_app() {
        let root = scratch("declared");
        let dir = scratch("declared-maps");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Nav.tsx"), "export const N = () => <S.Screen name=\"Declared\" />;").unwrap();
        let project = root.display().to_string();
        let s = AgentStore::new(AgentLimits::default());
        s.set_screenmap_dir(dir.clone());
        s.set_screenmap_options(move || bh_screenmap::Options {
            app: "com.configured".into(),
            project: Some(project.clone()),
            ..Default::default()
        });
        s.screenmap_begin("d", None);
        s.ingest_traffic(&signal(1, "HOME", 1000.0));
        s.screenmap_end();
        let other = named("com.other");
        let project = root.display().to_string();
        other.set_screenmap_dir(dir.clone());
        other.set_screenmap_options(move || bh_screenmap::Options {
            app: "com.other".into(),
            project: Some(project.clone()),
            ..Default::default()
        });
        let configured = other.screenmap_status(Some("com.configured"));
        assert!(configured.map.screens.iter().all(|s| s.name != "Declared"));
        other.screenmap_begin("d", None);
        let live = other.screenmap_status(None);
        assert!(live.map.screens.iter().any(|s| s.name == "Declared"));
        let stored = other.screenmap_status(Some("com.configured"));
        assert!(stored.map.screens.iter().all(|s| s.name != "Declared"));
        assert_eq!(visits(&stored.map, "HOME"), 1);
        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_event_log_drops_the_oldest_snapshots_first() {
        let mut events: Vec<bh_screenmap::Event> = Vec::new();
        events.push(bh_screenmap::Event::Screen { time: 0.0, name: "HOME".into() });
        for at in 1..=(EVENT_CAP + 10) {
            events.push(bh_screenmap::Event::Snapshot { time: at as f64, elements: vec![] });
        }
        trim_events(&mut events);
        assert_eq!(events.len(), EVENT_CAP);
        assert!(matches!(events[0], bh_screenmap::Event::Screen { .. }));
        assert!(matches!(&events[1], bh_screenmap::Event::Snapshot { time, .. } if *time == 12.0));
    }

    #[test]
    fn tap_error_and_clock_are_kept_for_the_live_session() {
        let s = named("com.app");
        assert_eq!(s.screenmap_clock(), 0.0);
        s.screenmap_set_clock(-1234.5);
        assert_eq!(s.screenmap_clock(), -1234.5);
        s.screenmap_begin("d", None);
        s.screenmap_set_tap_error(Some("adb: closed".into()));
        let status = s.screenmap_status(None);
        assert_eq!(status.tap_error.as_deref(), Some("adb: closed"));
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["live"], true);
        assert!(json["sessionStartedAt"].is_u64());
    }

    #[test]
    fn ingest_assembles_exchange() {
        let s = AgentStore::new(AgentLimits::default());
        s.ingest_traffic(&started(1, "/login"));
        s.ingest_traffic(&completed(1, 200));
        let q = ReqQuery { status: StatusFilter::All, ..ReqQuery::default() };
        let all = s.query_requests(&q);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].response.as_ref().unwrap().status, 200);
    }

    fn started_with_body(id: u64, size: usize) -> TrafficEvent {
        TrafficEvent::ExchangeStarted {
            id,
            request: HttpRequest {
                body: Some(BodyCapture::from_bytes(&vec![b'a'; size], None, 4096)),
                ..req(id, "/upload")
            },
        }
    }

    #[test]
    fn session_totals_accumulate_with_idempotence() {
        let s = AgentStore::new(AgentLimits::default());
        s.ingest_traffic(&started_with_body(1, 25));
        s.ingest_traffic(&started(2, "/ok"));
        s.ingest_traffic(&completed(1, 200));
        s.ingest_traffic(&completed(1, 200));
        s.ingest_traffic(&completed(2, 500));
        s.ingest_traffic(&TrafficEvent::ExchangeFailed { id: 2, error: "late".into() });
        let st = s.session_totals();
        assert_eq!(st.count, 2);
        assert_eq!(st.failed, 1);
        assert_eq!(st.wire_bytes_in, 4);
        assert_eq!(st.bytes_out, 25);
    }

    #[test]
    fn failed_event_counts_once_without_response() {
        let s = AgentStore::new(AgentLimits::default());
        s.ingest_traffic(&started(3, "/crash"));
        s.ingest_traffic(&TrafficEvent::ExchangeFailed { id: 3, error: "reset".into() });
        s.ingest_traffic(&TrafficEvent::ExchangeFailed { id: 3, error: "dup".into() });
        assert_eq!(s.session_totals().failed, 1);
    }

    #[test]
    fn snapshots_roundtrip_and_compact() {
        let s = AgentStore::new(AgentLimits::default());
        assert_eq!(s.snapshots_json()["snapshots"].as_array().unwrap().len(), 0);
        s.set_snapshots(serde_json::json!([
            {"id":"s1","label":"L","createdAt":5,"totals":{"wireBytesIn":10,"count":2},"domains":[],"coverage":{"captured":2,"total":2}},
            {"id":"s2","label":"M","createdAt":6,"totals":{"wireBytesIn":20,"count":3},"domains":[],"coverage":{"captured":3,"total":3}}
        ]));
        let arr = s.snapshots_json()["snapshots"].as_array().unwrap().clone();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["id"], "s1");
        assert_eq!(arr[0]["wire_bytes_in"], 10);
        assert_eq!(arr[0]["count"], 2);
        let detail = s.snapshot_detail("s2").unwrap();
        assert_eq!(detail["label"], "M");
        assert!(s.snapshot_detail("nope").is_none());
    }

    #[test]
    fn database_registry_roundtrip() {
        let s = AgentStore::new(AgentLimits::default());
        assert_eq!(s.databases_json()["databases"].as_array().unwrap().len(), 0);
        s.register_database("emu-1", "com.app", "cache.db", "/tmp/one.db");
        s.register_database("emu-1", "com.app", "users.db", "/tmp/two.db");
        s.register_database("emu-1", "com.app", "cache.db", "/tmp/new.db");
        let rows = s.databases_json()["databases"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.get("path").is_none()));
        assert_eq!(
            s.database_path("emu-1", "com.app", "cache.db").as_deref(),
            Some("/tmp/new.db")
        );
        s.unregister_database("emu-1", "com.app", "cache.db");
        assert!(s.database_path("emu-1", "com.app", "cache.db").is_none());
        assert_eq!(
            s.database_path("emu-1", "com.app", "users.db").as_deref(),
            Some("/tmp/two.db")
        );
    }

    #[test]
    fn top_domains_orders_by_wire_bytes_then_host() {
        let mk = |host: &str, wire: u64, status: u16, total: u64| HttpExchange {
            id: 0,
            request: HttpRequest {
                method: "GET".into(),
                url: format!("https://{host}/p"),
                host: host.into(),
                path: "/p".into(),
                headers: vec![],
                body: None,
                started_at: 0.0,
                routed: None,
            },
            response: Some(bh_core::types::HttpResponse {
                status,
                headers: vec![],
                body: Some(BodyCapture::from_bytes(&vec![b'x'; wire as usize], None, 4096)),
                ended_at: 1.0,
            }),
            error: None,
            timing: bh_core::types::Timing { ttfb_ms: None, download_ms: None, total_ms: Some(total) },
            protocol: String::new(),
        };
        let rows = vec![
            mk("big.com", 500, 200, 10),
            mk("big.com", 100, 500, 300),
            mk("small.com", 50, 200, 20),
            mk("small.com", 50, 200, 40),
        ];
        let top = top_domains(rows.iter(), 10);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].host, "big.com");
        assert_eq!(top[0].wire_bytes_in, 600);
        assert_eq!(top[0].failed, 1);
        assert_eq!(top[0].p95_ms, Some(300));
        assert_eq!(top[1].host, "small.com");
        assert_eq!(top[1].p95_ms, Some(40));
        assert!(top_domains(rows.iter(), 1).len() == 1);
    }

    #[test]
    fn failed_filter_returns_failures_and_pins() {
        let s = AgentStore::new(AgentLimits::default());
        s.ingest_traffic(&started(1, "/ok"));
        s.ingest_traffic(&completed(1, 200));
        s.ingest_traffic(&started(2, "/bad"));
        s.ingest_traffic(&completed(2, 500));
        s.ingest_traffic(&started(3, "/crash"));
        s.ingest_traffic(&TrafficEvent::ExchangeFailed { id: 3, error: "reset".into() });
        s.ingest_traffic(&started(4, "/pinned-ok"));
        s.ingest_traffic(&completed(4, 200));
        s.pin_request(4);
        let q = ReqQuery { status: StatusFilter::Failed, ..ReqQuery::default() };
        let got: Vec<u64> = s.query_requests(&q).iter().map(|e| e.id).collect();
        assert_eq!(got, vec![2, 3, 4]);
    }

    #[test]
    fn ring_evicts_oldest() {
        let s = AgentStore::new(AgentLimits { ring_requests: 3, ..Default::default() });
        for id in 1..=5 {
            s.ingest_traffic(&started(id, "/x"));
        }
        let q = ReqQuery { status: StatusFilter::All, ..ReqQuery::default() };
        let got: Vec<u64> = s.query_requests(&q).iter().map(|e| e.id).collect();
        assert_eq!(got, vec![3, 4, 5]);
    }

    #[test]
    fn search_filters_by_url_case_insensitive() {
        let s = AgentStore::new(AgentLimits::default());
        s.ingest_traffic(&started(1, "/Login/Do"));
        let q = ReqQuery { status: StatusFilter::All, search: Some("login".into()), ..ReqQuery::default() };
        assert_eq!(s.query_requests(&q).len(), 1);
    }

    #[test]
    fn focus_reports_counts_and_pins() {
        let s = AgentStore::new(AgentLimits::default());
        s.set_target(Some("emulator-5554".into()), Some("Pixel_7".into()));
        s.set_capture(true);
        s.ingest_traffic(&started(1, "/bad"));
        s.ingest_traffic(&completed(1, 401));
        s.pin_request(1);
        let f = s.focus();
        assert_eq!(f["target"], "emulator-5554 (Pixel_7)");
        assert_eq!(f["capture"], true);
        assert_eq!(f["requests"], 1);
        assert_eq!(f["failures"], 1);
        assert_eq!(f["pinned_requests"][0].as_str().unwrap(), "#1 POST /bad 401 50ms");
    }

    #[test]
    fn focus_without_target_sets_flag() {
        let s = AgentStore::new(AgentLimits::default());
        let f = s.focus();
        assert_eq!(f["no_target"], true);
    }

    #[test]
    fn console_tail_keeps_last_lines() {
        let s = AgentStore::new(AgentLimits { console_lines: 2, ..Default::default() });
        for i in 0..3 {
            s.ingest_console(&log_line(&format!("m{i}")));
        }
        let lines = s.console_lines(&ConsoleQuery::default());
        assert_eq!(lines.len(), 2);
        assert!(lines[1].contains("m2"));
    }

    #[test]
    fn clear_pins_empties() {
        let s = AgentStore::new(AgentLimits::default());
        s.set_target(Some("emu".into()), None);
        s.ingest_traffic(&started(1, "/x"));
        s.pin_request(1);
        s.clear_pins();
        let f = s.focus();
        assert_eq!(f["pinned_requests"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn connection_tracker_counts_active_and_total() {
        let s = AgentStore::new(AgentLimits::default());
        assert_eq!(s.connections(), AgentConnections::default());
        let before = now_ms();
        s.agent_conn_open();
        s.agent_conn_open();
        let c = s.connections();
        assert_eq!(c.active, 2);
        assert_eq!(c.total, 2);
        assert!(c.last_seen_ms.unwrap() >= before);
        s.agent_conn_close();
        assert_eq!(s.connections().active, 1);
        assert_eq!(s.connections().total, 2);
    }

    #[test]
    fn connection_close_never_underflows() {
        let s = AgentStore::new(AgentLimits::default());
        s.agent_conn_close();
        s.agent_conn_close();
        assert_eq!(s.connections().active, 0);
    }

    #[test]
    fn last_seen_updates_on_each_connection() {
        let s = AgentStore::new(AgentLimits::default());
        let first = s.connections().last_seen_ms;
        s.agent_conn_open();
        let second = s.connections().last_seen_ms;
        assert!(second >= first);
    }

    #[test]
    fn screens_dir_follows_the_maps_dir_and_the_screenshot_folder_name() {
        let s = AgentStore::new(AgentLimits::default());
        assert_eq!(s.screenmap_screens_dir("com.a"), None);
        let root = std::env::temp_dir().join(format!("bh-agent-shots-{}", std::process::id()));
        s.set_screenmap_dir(root.join("maps"));
        assert_eq!(
            s.screenmap_screens_dir("com.a"),
            Some(root.join("screens").join(bh_screenmap::screens::key("com.a")))
        );
        assert_eq!(s.screenmap_screens_dir(""), Some(root.join("screens").join("_")));
    }
}
