use crate::batch::{BatchSink, DeviceEvent};
use crate::state::{AgentState, AppState, GuardianHandle};
use bh_core::{TrafficEvent, TrafficSink};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::Manager;

pub struct SerialSink {
    inner: Arc<BatchSink>,
    store: Option<Arc<bh_agent::AgentStore>>,
    serial: String,
    device: String,
}

impl SerialSink {
    pub fn new(inner: Arc<BatchSink>, store: Option<Arc<bh_agent::AgentStore>>, serial: &str, avd: Option<&str>) -> Self {
        SerialSink { inner, store, serial: serial.to_string(), device: avd.unwrap_or(serial).to_string() }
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

#[derive(Debug)]
pub struct Registry<T> {
    map: HashMap<String, (T, usize)>,
}

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Registry { map: HashMap::new() }
    }
}

impl<T> Registry<T> {
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn contains(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    pub fn join(&mut self, key: &str) -> Option<&T> {
        let entry = self.map.get_mut(key)?;
        entry.1 += 1;
        Some(&entry.0)
    }

    pub fn insert(&mut self, key: &str, value: T) {
        self.map.insert(key.to_string(), (value, 1));
    }

    pub fn leave(&mut self, key: &str) -> Option<T> {
        let entry = self.map.get_mut(key)?;
        entry.1 -= 1;
        if entry.1 == 0 {
            return self.map.remove(key).map(|(value, _)| value);
        }
        None
    }

    #[cfg(test)]
    pub fn refs(&self, key: &str) -> usize {
        self.map.get(key).map_or(0, |e| e.1)
    }
}

pub struct Session {
    pub port: u16,
    pub stats: Arc<bh_proxy::HostStats>,
    proxy: Option<bh_proxy::ProxyHandle>,
    guardian: Option<GuardianHandle>,
    tunnel: Option<crate::metro::MetroTaskHandle>,
    companion: bool,
    metro_port: u16,
}

#[derive(Default)]
pub struct Sessions {
    pub secondary: tokio::sync::Mutex<Registry<Session>>,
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

    pub fn owns_profile(&self, serial: &str) -> bool {
        self.profiles.lock().unwrap_or_else(|e| e.into_inner())
            .iter().any(|(_, port)| serial == format!("emulator-{port}"))
    }

    pub async fn any_in_use(&self) -> bool {
        self.primary_in_use() || !self.profiles.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
            || !self.secondary.lock().await.is_empty() || !self.checkout.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    pub async fn serves(&self, serial: &str) -> bool {
        self.owns_profile(serial) || self.secondary.lock().await.contains(serial) || self.checkout.lock().unwrap_or_else(|e| e.into_inner()).contains(serial)
    }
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
    if state.active_serial.lock().await.as_deref() == Some(serial) {
        if state.proxy.lock().await.is_some() {
            state.sessions.primary_join();
            return Ok(CaptureLease { serial: serial.into(), stats: state.host_stats.clone(), primary: true });
        }
    }
    let mut registry = state.sessions.secondary.lock().await;
    if let Some(session) = registry.join(serial) {
        return Ok(CaptureLease { serial: serial.into(), stats: session.stats.clone(), primary: false });
    }
    let session = start_secondary(app, &state, serial).await?;
    let lease = CaptureLease { serial: serial.into(), stats: session.stats.clone(), primary: false };
    registry.insert(serial, session);
    Ok(lease)
}

pub async fn release(app: &tauri::AppHandle, lease: CaptureLease) {
    let Some(state) = app.try_state::<AppState>() else { return };
    if lease.primary {
        state.sessions.primary_leave();
        return;
    }
    let _capturing = state.capture_lock.lock().await;
    let ended = state.sessions.secondary.lock().await.leave(&lease.serial);
    if let Some(session) = ended {
        stop_secondary(app, &state, &lease.serial, session).await;
    }
}

async fn start_secondary(app: &tauri::AppHandle, state: &AppState, serial: &str) -> Result<Session, String> {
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
    let sink = Arc::new(SerialSink::new(state.current_sink(), store, serial, names.get(1).map(String::as_str)));
    stats.set_device(names);
    let metro = bh_capture::start::metro_bypass(metro_cfg.port, metro_cfg.capture);
    let handle = bh_proxy::start_mitm_with_stats(
        port,
        &ca,
        bh_capture::start::body_cap(None),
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
    let setup = tokio::task::spawn_blocking(move || {
        bh_capture::start::set_up_device_or_release(setup_runner.as_ref(), &setup_dir, &setup_serial, port, metro_port, None, true, None)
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
    Ok(Session { port, stats, proxy: Some(handle), guardian, tunnel, companion, metro_port })
}

async fn stop_secondary(app: &tauri::AppHandle, state: &AppState, serial: &str, mut session: Session) {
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
    if let Ok(runner) = state.get_runner().await {
        if session.companion {
            let _ = bh_capture::companion_session::stop(runner.as_ref(), dir.as_deref(), serial);
        }
        bh_capture::proxy_restore::release_device_ports(runner.as_ref(), dir.as_deref(), serial, &[session.port, session.metro_port]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_shared_by_serial_and_ends_with_its_last_holder() {
        let mut registry: Registry<u16> = Registry::default();
        assert!(registry.is_empty());
        assert!(registry.join("a").is_none());
        registry.insert("a", 9000);
        registry.insert("b", 9001);
        assert_eq!(registry.join("a"), Some(&9000));
        assert_eq!(registry.refs("a"), 2);
        assert_eq!(registry.leave("a"), None);
        assert!(registry.contains("a"));
        assert_eq!(registry.leave("a"), Some(9000));
        assert!(!registry.contains("a"));
        assert!(registry.contains("b"));
        assert_eq!(registry.leave("missing"), None);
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
}
