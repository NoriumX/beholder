use crate::batch::{BatchSink, DeviceEvent};
use crate::state::{AgentState, AppState, GuardianHandle};
use bh_core::{TrafficEvent, TrafficSink};
use bh_device::ProxyConfigurator;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{Emitter, Manager};

pub struct SerialSink {
    inner: Arc<BatchSink>,
    store: Option<Arc<bh_agent::AgentStore>>,
    serial: String,
    device: String,
}

impl SerialSink {
    pub fn new(inner: Arc<BatchSink>, store: Option<Arc<bh_agent::AgentStore>>, serial: &str, avd: Option<&str>) -> Self {
        let device = avd.unwrap_or(serial).to_string();
        if let Some(store) = &store {
            store.name_device(serial, &device);
        }
        SerialSink { inner, store, serial: serial.to_string(), device }
    }
}

impl TrafficSink for SerialSink {
    fn emit(&self, event: TrafficEvent) {
        if let (Some(store), TrafficEvent::ExchangeStarted { id, .. }) = (&self.store, &event) {
            store.tag_exchange(*id, &self.serial);
        }
        self.inner.send(DeviceEvent { event, device: self.device.clone() });
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Owner {
    Person,
    Lab,
}

#[derive(Debug)]
pub struct Registry<T> {
    map: HashMap<String, (T, Vec<Owner>)>,
}

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Registry { map: HashMap::new() }
    }
}

impl<T> Registry<T> {
    pub fn get(&self, key: &str) -> Option<&T> {
        self.map.get(key).map(|(value, _)| value)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &T)> {
        self.map.iter().map(|(key, (value, _))| (key, value))
    }

    pub fn owned_by(&self, owner: Owner) -> Vec<String> {
        self.map.iter().filter(|(_, (_, owners))| owners.contains(&owner)).map(|(key, _)| key.clone()).collect()
    }

    pub fn join(&mut self, key: &str, owner: Owner) -> Option<&T> {
        let (value, owners) = self.map.get_mut(key)?;
        if owner == Owner::Lab || !owners.contains(&owner) {
            owners.push(owner);
        }
        Some(value)
    }

    pub fn insert(&mut self, key: &str, value: T, owner: Owner) {
        self.map.insert(key.to_string(), (value, vec![owner]));
    }

    pub fn held_by(&self, owner: Owner, key: &str) -> bool {
        self.map.get(key).is_some_and(|(_, owners)| owners.contains(&owner))
    }

    pub fn reopen(&mut self, key: &str, value: T, owner: Owner, person: bool) {
        self.insert(key, value, owner);
        if person {
            self.join(key, Owner::Person);
        }
    }

    pub fn leave(&mut self, key: &str, owner: Owner) -> Option<T> {
        let (_, owners) = self.map.get_mut(key)?;
        let at = owners.iter().position(|o| *o == owner)?;
        owners.remove(at);
        if owners.is_empty() {
            return self.remove(key);
        }
        None
    }

    pub fn remove(&mut self, key: &str) -> Option<T> {
        self.map.remove(key).map(|(value, _)| value)
    }
}

pub struct Session {
    pub port: u16,
    pub stats: Arc<bh_proxy::HostStats>,
    pub companion: bool,
    pub device: String,
    pub package: Option<String>,
    started_at: u64,
    proxy: Option<bh_proxy::ProxyHandle>,
    guardian: Option<GuardianHandle>,
    tunnel: Option<crate::metro::MetroTaskHandle>,
    metro_port: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MainCapture {
    pub device: String,
    pub started_at: u64,
}

#[derive(Default)]
pub struct Sessions {
    pub secondary: tokio::sync::Mutex<Registry<Session>>,
    pub main: std::sync::Mutex<Option<MainCapture>>,
    primary_leases: std::sync::Mutex<usize>,
    pub profiles: std::sync::Mutex<Vec<(String, u16)>>,
    pub checkout: std::sync::Mutex<std::collections::HashSet<String>>,
}

impl Sessions {
    pub fn primary_in_use(&self) -> bool {
        *self.primary_leases.lock().unwrap_or_else(|e| e.into_inner()) > 0
    }

    fn primary_join(&self) {
        *self.primary_leases.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    }

    fn primary_leave(&self) {
        let mut leases = self.primary_leases.lock().unwrap_or_else(|e| e.into_inner());
        *leases = leases.saturating_sub(1);
    }

    pub fn set_main(&self, device: String) {
        *self.main.lock().unwrap_or_else(|e| e.into_inner()) = Some(MainCapture { device, started_at: crate::batch::now_ms() });
    }

    pub fn main_capture(&self) -> Option<MainCapture> {
        self.main.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn profile(&self, serial: &str) -> Option<String> {
        self.profiles.lock().unwrap_or_else(|e| e.into_inner())
            .iter().find(|(_, port)| serial == format!("emulator-{port}")).map(|(avd, _)| avd.clone())
    }

    pub fn owns_profile(&self, serial: &str) -> bool {
        self.profile(serial).is_some()
    }

    fn checking_out(&self, serial: &str) -> bool {
        self.checkout.lock().unwrap_or_else(|e| e.into_inner()).contains(serial)
    }

    pub async fn lab_in_use(&self) -> bool {
        self.primary_in_use() || !self.profiles.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
            || !self.secondary.lock().await.owned_by(Owner::Lab).is_empty()
            || !self.checkout.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    pub async fn lab_serves(&self, serial: &str) -> bool {
        self.owns_profile(serial) || self.checking_out(serial)
            || self.secondary.lock().await.owned_by(Owner::Lab).iter().any(|s| s == serial)
    }

    pub async fn serves(&self, serial: &str) -> bool {
        self.owns_profile(serial) || self.checking_out(serial) || self.secondary.lock().await.contains(serial)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DeviceSession {
    pub serial: String,
    pub device: String,
    pub port: Option<u16>,
    pub package: Option<String>,
    pub started_at: u64,
    pub main: bool,
    pub capturing: bool,
    pub testing: bool,
    pub test: Option<String>,
    pub mapping: bool,
}

fn run_device(run: &Value) -> Option<&str> {
    ["device", "serial"].iter().find_map(|key| run[*key].as_str().filter(|s| !s.is_empty()))
}

pub fn testing(runs: &[Value], serial: &str) -> bool {
    runs.iter().any(|run| run["done"] != true && run_device(run) == Some(serial))
}

fn add_runs(sessions: &mut Vec<DeviceSession>, runs: &[Value], profile: impl Fn(&str) -> Option<String>) {
    for run in runs.iter().filter(|run| run["done"] != true) {
        let named = |key: &str| run[key].as_str().filter(|s| !s.is_empty()).map(str::to_string);
        let Some(serial) = run_device(run).map(str::to_string) else { continue };
        let at = sessions.iter().position(|s| s.serial == serial).unwrap_or_else(|| {
            let avd = profile(&serial);
            sessions.push(DeviceSession {
                capturing: avd.is_some(),
                device: avd.unwrap_or_else(|| serial.clone()),
                serial,
                port: None,
                package: None,
                started_at: 0,
                main: false,
                testing: true,
                test: None,
                mapping: false,
            });
            sessions.len() - 1
        });
        let session = &mut sessions[at];
        session.testing = true;
        session.test = named("test").or_else(|| named("matrix"));
        session.started_at = run["startedAt"].as_u64().unwrap_or(session.started_at);
    }
}

pub async fn list(app: &tauri::AppHandle) -> Vec<DeviceSession> {
    let Some(state) = app.try_state::<AppState>() else { return Vec::new() };
    let mut sessions = Vec::new();
    let port = state.proxy.lock().await.as_ref().map(|p| p.port);
    let serial = state.active_serial.lock().await.clone();
    if let (Some(port), Some(serial), Some(main)) = (port, serial, state.sessions.main_capture()) {
        sessions.push(DeviceSession {
            serial,
            device: main.device,
            port: Some(port),
            package: state.capture_package.lock().await.clone(),
            started_at: main.started_at,
            main: true,
            capturing: true,
            testing: false,
            test: None,
            mapping: false,
        });
    }
    let mut others: Vec<DeviceSession> = state.sessions.secondary.lock().await.iter().map(|(serial, session)| DeviceSession {
        serial: serial.clone(),
        device: session.device.clone(),
        port: Some(session.port),
        package: session.package.clone(),
        started_at: session.started_at,
        main: false,
        capturing: true,
        testing: false,
        test: None,
        mapping: false,
    }).collect();
    others.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| a.serial.cmp(&b.serial)));
    sessions.extend(others);
    if let Some(agent) = app.try_state::<AgentState>() {
        add_runs(&mut sessions, &agent.store.lab_run_list(), |serial| state.sessions.profile(serial));
        let mapped = agent.store.mapping_device();
        for session in &mut sessions {
            session.mapping = mapped.as_deref() == Some(&session.serial);
        }
    }
    sessions
}

#[tauri::command]
pub async fn device_sessions(app: tauri::AppHandle) -> Result<Vec<DeviceSession>, String> {
    Ok(list(&app).await)
}

pub async fn watch(app: tauri::AppHandle) {
    let mut last = Vec::new();
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let now = list(&app).await;
        if now != last {
            if let Some(agent) = app.try_state::<AgentState>() {
                agent.store.set_capture(now.iter().any(|s| s.capturing));
            }
            let _ = app.emit("device-sessions", ());
            last = now;
        }
    }
}

fn still_serves(runner: &dyn bh_device::CommandRunner, serial: &str, device: &str, port: u16, (cert, pem): (&str, &str)) -> bool {
    if !bh_device::is_emulator_serial(serial) {
        return true;
    }
    if crate::commands::avd_name(runner, serial).is_some_and(|name| name != device && device != serial) {
        return false;
    }
    let adb = bh_device::AdbDevice::new(runner, serial);
    let proxied = adb.current_proxy().map_or(true, |proxy| proxy.is_some_and(|proxy| proxy.ends_with(&format!(":{port}"))));
    proxied && adb.is_cert_trusted(cert, pem).unwrap_or(true)
}

pub async fn check_serves(app: &tauri::AppHandle, state: &AppState, serial: &str, device: &str, port: u16) -> bool {
    let Ok(runner) = state.get_runner().await else { return true };
    let Ok(dir) = app.path().app_local_data_dir() else { return true };
    let (serial, device) = (serial.to_string(), device.to_string());
    tokio::task::spawn_blocking(move || {
        bh_capture::start::load_ca(&dir)
            .map_or(true, |(ca, cert)| still_serves(runner.as_ref(), &serial, &device, port, (&cert, &ca.cert_pem)))
    })
    .await
    .unwrap_or(true)
}

pub async fn stats(state: &AppState, serial: &str) -> Option<Arc<bh_proxy::HostStats>> {
    if let Some(session) = state.sessions.secondary.lock().await.get(serial) {
        return Some(session.stats.clone());
    }
    let main = state.proxy.lock().await.is_some() && state.active_serial.lock().await.as_deref() == Some(serial);
    main.then(|| state.host_stats.clone())
}

pub struct CaptureLease {
    pub serial: String,
    pub stats: Arc<bh_proxy::HostStats>,
    primary: bool,
}

pub struct LeaseGuard<'a> {
    app: &'a tauri::AppHandle,
    lease: Option<CaptureLease>,
}

impl<'a> LeaseGuard<'a> {
    pub fn new(app: &'a tauri::AppHandle, lease: Option<CaptureLease>) -> Self {
        LeaseGuard { app, lease }
    }

    pub fn lease(&self) -> Option<&CaptureLease> {
        self.lease.as_ref()
    }
}

impl Drop for LeaseGuard<'_> {
    fn drop(&mut self) {
        if let Some(lease) = self.lease.take() {
            tauri::async_runtime::block_on(release(self.app, lease));
        }
    }
}

pub async fn lease(app: &tauri::AppHandle, serial: &str) -> Result<CaptureLease, String> {
    let state = app.try_state::<AppState>().ok_or("app state is not ready")?;
    let _capturing = state.capture_lock.lock().await;
    if state.sessions.owns_profile(serial) {
        return Err(format!("Lab has reserved {serial} for a clean install."));
    }
    if crate::commands::capture::keep_main(&state, app, serial).await? {
        state.sessions.primary_join();
        return Ok(CaptureLease { serial: serial.into(), stats: state.host_stats.clone(), primary: true });
    }
    let stats = open(app, &state, serial, Owner::Lab, None, None).await?.0;
    Ok(CaptureLease { serial: serial.into(), stats, primary: false })
}

pub async fn open(
    app: &tauri::AppHandle, state: &AppState, serial: &str, owner: Owner, mut package: Option<String>, body_cap: Option<usize>,
) -> Result<(Arc<bh_proxy::HostStats>, u16), String> {
    let mut person = false;
    let known = state.sessions.secondary.lock().await.get(serial)
        .map(|s| (s.device.clone(), s.port, s.stats.guard.simulating()));
    if let Some((device, port, simulating)) = known {
        if simulating || check_serves(app, state, serial, &device, port).await {
            if let Some(session) = state.sessions.secondary.lock().await.join(serial, owner) {
                return Ok((session.stats.clone(), session.port));
            }
        }
        let held = state.sessions.secondary.lock().await.held_by(Owner::Person, serial);
        let previous = end(app, state, serial).await;
        let runner = state.get_runner().await.map_err(|e| e.to_string())?;
        if crate::commands::device_names(&runner, serial).await.last() == Some(&device) {
            person = held;
            package = package.or(previous);
        }
    }
    let session = start_secondary(app, state, serial, package, body_cap).await?;
    let opened = (session.stats.clone(), session.port);
    state.sessions.secondary.lock().await.reopen(serial, session, owner, person);
    Ok(opened)
}

pub async fn release(app: &tauri::AppHandle, lease: CaptureLease) {
    let Some(state) = app.try_state::<AppState>() else { return };
    if lease.primary {
        state.sessions.primary_leave();
        return;
    }
    let _capturing = state.capture_lock.lock().await;
    let same = state.sessions.secondary.lock().await.get(&lease.serial).is_some_and(|s| Arc::ptr_eq(&s.stats, &lease.stats));
    if same {
        if let Err(e) = close(app, &state, &lease.serial, Owner::Lab).await {
            eprintln!("{e}");
        }
    }
}

pub async fn close(app: &tauri::AppHandle, state: &AppState, serial: &str, owner: Owner) -> Result<(), String> {
    let ended = state.sessions.secondary.lock().await.leave(serial, owner);
    match ended {
        Some(session) => stop_secondary(app, state, serial, session).await,
        None => Ok(()),
    }
}

pub async fn end(app: &tauri::AppHandle, state: &AppState, serial: &str) -> Option<String> {
    let session = state.sessions.secondary.lock().await.remove(serial)?;
    let package = session.package.clone();
    if let Err(e) = stop_secondary(app, state, serial, session).await {
        eprintln!("{e}");
    }
    package
}

pub async fn end_all(app: &tauri::AppHandle, state: &AppState) {
    let serials: Vec<String> = state.sessions.secondary.lock().await.iter().map(|(serial, _)| serial.clone()).collect();
    for serial in serials {
        end(app, state, &serial).await;
    }
}

pub async fn companions(state: &AppState) -> Vec<String> {
    let mut serials: Vec<String> = state.sessions.secondary.lock().await.iter()
        .filter(|(_, session)| session.companion).map(|(serial, _)| serial.clone()).collect();
    if *state.companion.lock().await {
        serials.extend(state.active_serial.lock().await.clone());
    }
    serials
}

async fn start_secondary(
    app: &tauri::AppHandle, state: &AppState, serial: &str, package: Option<String>, body_cap: Option<usize>,
) -> Result<Session, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (ca, filename) = bh_capture::start::load_ca(&dir)?;
    bh_capture::start::install_ca(runner.clone(), serial, filename, ca.cert_pem.clone()).await?;
    let port = bh_capture::start::pick_port(None)?;
    let cfg = bh_config::load(&dir).ok();
    let metro_cfg = cfg.as_ref().map(|c| c.metro.clone()).unwrap_or_default();
    if state.routes.read().unwrap_or_else(|e| e.into_inner()).routes.is_empty() {
        let files = cfg.as_ref().map(|c| c.routes.files.clone()).unwrap_or_default();
        state.refresh_routes(&files, true).await;
        state.route_leases.lock().unwrap_or_else(|e| e.into_inner()).reapply(&state.routes);
    }
    state.apply_host_rules(&cfg.map(|c| c.proxy).unwrap_or_default());
    let stats = Arc::new(bh_proxy::HostStats::default());
    let names = crate::commands::device_names(&runner, serial).await;
    let store = app.try_state::<AgentState>().map(|a| a.store.clone());
    let device = names.last().cloned().unwrap_or_else(|| serial.to_string());
    let sink = Arc::new(SerialSink::new(state.current_sink(), store, serial, Some(&device)));
    stats.set_device(names);
    let metro = bh_capture::start::metro_bypass(metro_cfg.port, metro_cfg.capture);
    let handle = bh_proxy::start_mitm_with_stats(
        port,
        &ca,
        bh_capture::start::body_cap(body_cap),
        sink,
        metro,
        state.host_rules.clone(),
        stats.clone(),
        state.routes.clone(),
    )
    .await
    .map_err(|e| e.to_string())?;
    let setup_runner = runner.clone();
    let setup_dir = dir.clone();
    let setup_serial = serial.to_string();
    let metro_port = metro.port;
    let setup_package = package.clone();
    let setup = tokio::task::spawn_blocking(move || {
        bh_capture::start::set_up_device_or_release(setup_runner.as_ref(), &setup_dir, &setup_serial, port, metro_port, setup_package, true, None)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let companion = match setup {
        Ok(bh_capture::start::DeviceSetup::Companion) => true,
        Ok(bh_capture::start::DeviceSetup::Proxy) => false,
        Err(e) => {
            handle.stop().await;
            return Err(e);
        }
    };
    let args = bh_capture::guardian::Args { serial: serial.to_string(), dir: dir.clone(), ports: vec![port, metro_port], companion };
    let guardian = match GuardianHandle::spawn(&args) {
        Ok(handle) => Some(handle),
        Err(e) => {
            eprintln!("could not start the device guardian for {serial}: {e}");
            None
        }
    };
    let tunnel = (!bh_device::is_emulator_serial(serial))
        .then(|| crate::metro::spawn_tunnel_task(runner.clone(), serial.to_string(), port, metro_port));
    Ok(Session { port, stats, companion, device, package, started_at: crate::batch::now_ms(), proxy: Some(handle), guardian, tunnel, metro_port })
}

async fn stop_secondary(app: &tauri::AppHandle, state: &AppState, serial: &str, mut session: Session) -> Result<(), String> {
    crate::commands::capture::stop_mapping(state, app, serial).await;
    if let Some(guardian) = session.guardian.take() {
        guardian.stop();
    }
    if let Some(tunnel) = session.tunnel.take() {
        tunnel.stop().await;
    }
    if let Some(proxy) = session.proxy.take() {
        proxy.stop().await;
    }
    let dir = app.path().app_local_data_dir().ok();
    let mut stopped = Ok(());
    if let Ok(runner) = state.get_runner().await {
        if session.companion {
            stopped = bh_capture::companion_session::stop(runner.as_ref(), dir.as_deref(), serial);
        }
        bh_capture::proxy_restore::release_device_ports(runner.as_ref(), dir.as_deref(), serial, &[session.port, session.metro_port]);
    }
    stopped
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_session_ends_when_its_last_owner_leaves() {
        let mut registry: Registry<u16> = Registry::default();
        assert!(registry.join("a", Owner::Lab).is_none());
        registry.insert("a", 9000, Owner::Lab);
        registry.insert("b", 9001, Owner::Lab);
        assert_eq!(registry.join("a", Owner::Lab), Some(&9000));
        assert_eq!(registry.leave("a", Owner::Lab), None);
        assert!(registry.contains("a"));
        assert_eq!(registry.leave("a", Owner::Lab), Some(9000));
        assert!(!registry.contains("a"));
        assert!(registry.contains("b"));
        assert_eq!(registry.leave("missing", Owner::Lab), None);
    }

    #[test]
    fn a_lab_run_leaves_the_capture_of_a_person_running() {
        let mut registry: Registry<u16> = Registry::default();
        registry.insert("a", 9000, Owner::Person);
        registry.join("a", Owner::Person);
        registry.join("a", Owner::Lab);
        assert_eq!(registry.owned_by(Owner::Lab), ["a"]);
        assert_eq!(registry.leave("a", Owner::Lab), None);
        assert!(registry.owned_by(Owner::Lab).is_empty());
        assert_eq!(registry.leave("a", Owner::Lab), None);
        assert_eq!(registry.leave("a", Owner::Person), Some(9000));
    }

    #[test]
    fn reopening_a_capture_for_a_lab_run_keeps_the_person_who_had_it() {
        let mut registry: Registry<u16> = Registry::default();
        registry.insert("a", 9000, Owner::Person);
        registry.join("a", Owner::Lab);
        let kept = registry.held_by(Owner::Person, "a");
        registry.remove("a");
        registry.reopen("a", 9001, Owner::Lab, kept);
        assert_eq!(registry.leave("a", Owner::Lab), None);
        assert_eq!(registry.get("a"), Some(&9001));
        assert_eq!(registry.leave("a", Owner::Person), Some(9001));
        registry.reopen("a", 9002, Owner::Lab, false);
        assert_eq!(registry.leave("a", Owner::Lab), Some(9002));
        registry.reopen("a", 9003, Owner::Person, true);
        assert_eq!(registry.leave("a", Owner::Person), Some(9003));
    }

    #[test]
    fn primary_leases_count_up_and_down() {
        let sessions = Sessions::default();
        assert!(!sessions.primary_in_use());
        sessions.primary_join();
        sessions.primary_join();
        sessions.primary_leave();
        assert!(sessions.primary_in_use());
        sessions.primary_leave();
        sessions.primary_leave();
        assert!(!sessions.primary_in_use());
    }

    fn emulator(avd: &str, proxy: &str, cert: &str) -> bh_device::FakeRunner {
        let runner = bh_device::FakeRunner::new();
        runner.enqueue_ok(&format!("{avd}\nOK\n"));
        runner.enqueue_ok(proxy);
        runner.enqueue_ok(cert);
        runner
    }

    #[test]
    fn a_capture_does_not_serve_another_emulator_on_the_same_port() {
        let serves = |runner: &bh_device::FakeRunner| still_serves(runner, "emulator-5554", "Pixel_9", 9000, ("ca.0", "PEM"));
        assert!(serves(&emulator("Pixel_9", "10.0.2.2:9000", "PEM")));
        assert!(!serves(&emulator("Pixel_10", "10.0.2.2:9000", "PEM")));
        assert!(!serves(&emulator("Pixel_9", ":0", "PEM")));
        assert!(!serves(&emulator("Pixel_9", "10.0.2.2:9001", "PEM")));
        assert!(still_serves(&bh_device::FakeRunner::new(), "R5CT91", "R5CT91", 9000, ("ca.0", "PEM")));
    }

    #[test]
    fn a_capture_does_not_serve_an_emulator_that_lost_its_certificate() {
        let restarted = bh_device::FakeRunner::new();
        restarted.enqueue_ok("Pixel_9\nOK\n");
        restarted.enqueue_ok("10.0.2.2:9000");
        restarted.enqueue_fail("cat: /system/etc/security/cacerts/ca.0: No such file or directory");
        assert!(!still_serves(&restarted, "emulator-5554", "Pixel_9", 9000, ("ca.0", "PEM")));
    }

    fn capture(serial: &str, device: &str) -> DeviceSession {
        DeviceSession {
            serial: serial.into(), device: device.into(), port: Some(9000), package: None, started_at: 5,
            main: true, capturing: true, testing: false, test: None, mapping: false,
        }
    }

    #[test]
    fn a_device_is_testing_only_while_its_own_run_goes_on() {
        let runs = [
            json!({ "device": "emulator-5554", "serial": "emulator-5554" }),
            json!({ "device": "emulator-5556", "done": true }),
            json!({ "serial": "R5CT91" }),
            json!({ "device": null }),
        ];
        assert!(testing(&runs, "emulator-5554"));
        assert!(testing(&runs, "R5CT91"));
        assert!(!testing(&runs, "emulator-5556"));
        assert!(!testing(&runs, "emulator-5558"));
    }

    #[test]
    fn a_running_test_marks_its_device() {
        let mut sessions = vec![capture("emulator-5554", "Pixel_9"), capture("emulator-5556", "Pixel_10")];
        let runs = [
            json!({ "device": "emulator-5556", "test": "shop/pay.yaml", "startedAt": 70 }),
            json!({ "device": "emulator-5554", "test": "shop/old.yaml", "done": true }),
            json!({ "device": null, "serial": "" }),
            json!({ "device": "emulator-5558", "matrix": "matrices/a.toml", "test": null, "startedAt": 80 }),
            json!({ "serial": "R5CT91", "startedAt": 90 }),
        ];
        add_runs(&mut sessions, &runs, |serial| (serial == "emulator-5558").then(|| "Clean".into()));
        let seen: Vec<_> = sessions.iter()
            .map(|s| (s.device.as_str(), s.capturing, s.testing, s.test.as_deref(), s.started_at)).collect();
        assert_eq!(seen, [
            ("Pixel_9", true, false, None, 5),
            ("Pixel_10", true, true, Some("shop/pay.yaml"), 70),
            ("Clean", true, true, Some("matrices/a.toml"), 80),
            ("R5CT91", false, true, None, 90),
        ]);
    }
}
