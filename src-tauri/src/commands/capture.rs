use crate::state::AppState;
pub use bh_capture::CaptureCheck;
use std::sync::Arc;
use tauri::{Emitter, Manager, State};
use super::emu_avd_name;
use crate::sessions::{Owner, Registry};

fn allow_capture_change(guard: &bh_proxy::RequestGuard) -> Result<(), String> {
    if guard.simulating() {
        return Err("Stop the Lab simulation before changing capture.".into());
    }
    Ok(())
}

async fn allow_manual_change(state: &AppState, app: &tauri::AppHandle, serial: &str) -> Result<(), String> {
    let runs = app.try_state::<crate::state::AgentState>().map(|agent| agent.store.lab_run_list()).unwrap_or_default();
    if crate::sessions::testing(&runs, serial) {
        return Err(format!("A Lab test is using {serial}. Wait for it to finish or stop it before changing this capture."));
    }
    let main = is_main(state, serial).await;
    if main {
        allow_capture_change(&state.host_stats.guard)?;
    }
    if state.sessions.lab_serves(serial).await || (main && state.sessions.primary_in_use()) {
        return Err(format!("A Lab run is capturing {serial}. Stop it before changing this capture."));
    }
    Ok(())
}

async fn is_main(state: &AppState, serial: &str) -> bool {
    state.active_serial.lock().await.as_deref() == Some(serial)
}

fn require_capture<T>(main: Option<&str>, others: &Registry<T>, serial: &str) -> Result<(), String> {
    if main == Some(serial) || others.contains(serial) {
        return Ok(());
    }
    Err(format!("Nothing is being captured on {serial}."))
}

async fn capturing_on(state: &AppState, serial: &str) -> Result<(), String> {
    let main = state.active_serial.lock().await.clone();
    require_capture(main.as_deref(), &*state.sessions.secondary.lock().await, serial)
}

async fn start_by_hand(
    state: &AppState, app: &tauri::AppHandle, serial: &str, body_cap: Option<usize>, package: Option<String>,
) -> Result<u16, String> {
    let main_busy = state.proxy.lock().await.is_some() && !is_main(state, serial).await;
    crate::sessions::end(app, state, serial).await;
    if main_busy {
        return crate::sessions::open(app, state, serial, Owner::Person, package, body_cap).await.map(|(_, port)| port);
    }
    start_capture(state, app, serial, body_cap, package).await
}

async fn stop_by_hand(state: &AppState, app: &tauri::AppHandle, serial: &str) -> Result<(), String> {
    allow_manual_change(state, app, serial).await?;
    if is_main(state, serial).await {
        return stop_capture(state, app).await;
    }
    crate::sessions::close(app, state, serial, Owner::Person).await
}

pub(super) async fn agent_capture(
    app: &tauri::AppHandle, serial: &str, start: bool, package: Option<String>,
) -> Result<Option<u16>, String> {
    let state = app.state::<AppState>();
    let _capturing = state.capture_lock.lock().await;
    allow_manual_change(&state, app, serial).await?;
    let active = capturing_on(&state, serial).await;
    let port = if start {
        if active.is_ok() {
            return Err(format!("Capture is already active on {serial}. Stop it first."));
        }
        Some(start_by_hand(&state, app, serial, None, package.clone()).await?)
    } else {
        active?;
        stop_by_hand(&state, app, serial).await?;
        None
    };
    let _ = app.emit("agent-capture", serde_json::json!({
        "serial":serial, "port":port, "package":package, "emulator":bh_device::is_emulator_serial(serial)
    }));
    Ok(port)
}

#[tauri::command]
pub async fn capture_start(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
    body_cap: Option<usize>,
    package: Option<String>,
) -> Result<u16, String> {
    let _capturing = state.capture_lock.lock().await;
    allow_manual_change(&state, &app, &serial).await?;
    start_by_hand(&state, &app, &serial, body_cap, package).await
}

pub(crate) async fn retry_companion_stops(app: tauri::AppHandle) {
    let mut tick = tokio::time::interval(COMPANION_RETRY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let Some(state) = app.try_state::<AppState>() else {
            continue;
        };
        let Ok(_capturing) = state.capture_lock.try_lock() else {
            continue;
        };
        let (Ok(dir), Ok(runner)) = (app.path().app_local_data_dir(), state.get_runner().await)
        else {
            continue;
        };
        let active = crate::sessions::companions(&state).await;
        let _ = tauri::async_runtime::spawn_blocking(move || {
            bh_capture::companion_session::retry_pending(runner.as_ref(), &dir, &active)
        })
        .await;
    }
}

fn takes_main<T>(exclusive: bool, main_running: bool, others: &Registry<T>, serial: &str) -> bool {
    exclusive || (!main_running && !others.contains(serial))
}

pub(crate) async fn ensure_capture(app: &tauri::AppHandle, serial: &str, exclusive: bool) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("app state is not ready")?;
    let _capturing = state.capture_lock.lock().await;
    let main_running = state.proxy.lock().await.is_some();
    if !takes_main(exclusive, main_running, &*state.sessions.secondary.lock().await, serial) {
        return Ok(());
    }
    if keep_main(&state, app, serial).await? {
        return Ok(());
    }
    allow_capture_change(&state.host_stats.guard)?;
    let package = crate::sessions::end(app, &state, serial).await;
    start_capture(&state, app, serial, None, package).await.map(drop)
}

pub(crate) async fn keep_main(state: &AppState, app: &tauri::AppHandle, serial: &str) -> Result<bool, String> {
    let port = state.proxy.lock().await.as_ref().map(|p| p.port);
    let Some(port) = port else { return Ok(false) };
    if !is_main(state, serial).await {
        return Ok(false);
    }
    let main = state.sessions.main_capture();
    if let Some(main) = main.filter(|_| !state.host_stats.guard.simulating()) {
        if !crate::sessions::check_serves(app, state, serial, &main.device, port).await {
            let package = state.capture_package.lock().await.clone();
            start_capture(state, app, serial, None, package).await?;
        }
    }
    Ok(true)
}

const COMPANION_RETRY: std::time::Duration = std::time::Duration::from_secs(3);

async fn start_capture(
    state: &AppState,
    app: &tauri::AppHandle,
    serial: &str,
    body_cap: Option<usize>,
    package: Option<String>,
) -> Result<u16, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (ca, filename) = bh_capture::start::load_ca(&dir)?;

    bh_capture::start::install_ca(runner.clone(), serial, filename, ca.cert_pem.clone()).await?;

    let port = bh_capture::start::pick_port(None)?;
    let cap = bh_capture::start::body_cap(body_cap);
    let cfg = bh_config::load(&dir).ok();
    let metro_cfg = cfg.as_ref().map(|c| c.metro.clone()).unwrap_or_default();
    let route_files = cfg
        .as_ref()
        .map(|c| c.routes.files.clone())
        .unwrap_or_default();
    state.refresh_routes(&route_files, true).await;
    super::share::refresh(app).await;
    state.apply_host_rules(&cfg.map(|c| c.proxy).unwrap_or_default());
    state.host_stats.reset();
    let names = super::device_names(&runner, serial).await;
    state.host_stats.set_device(names.clone());
    let metro = bh_capture::start::metro_bypass(metro_cfg.port, metro_cfg.capture);
    let handle = bh_proxy::start_mitm_with_stats(
        port,
        &ca,
        cap,
        Arc::new(crate::sessions::SerialSink::new(
            state.current_sink(),
            app.try_state::<crate::state::AgentState>().map(|a| a.store.clone()),
            serial,
            names.get(1).map(String::as_str),
        )),
        metro,
        state.host_rules.clone(),
        state.host_stats.clone(),
        state.routes.clone(),
    )
    .await
    .map_err(|e| e.to_string())?;

    let replaced = state.active_serial.lock().await.clone();
    if let Some(replaced) = replaced {
        stop_mapping(state, app, &replaced).await;
    }
    *state.capture_package.lock().await = None;
    let mut previous_port = None;
    if let Some(existing) = state.proxy.lock().await.take() {
        previous_port = Some(existing.port);
        existing.stop().await;
    }
    state.stop_guardian().await;
    if let Some(prev) = state.tunnel_task.lock().await.take() {
        prev.stop().await;
    }
    if std::mem::take(&mut *state.companion.lock().await) {
        if let Some(previous) = state.active_serial.lock().await.clone() {
            if let Err(e) = bh_capture::companion_session::stop(runner.as_ref(), Some(&dir), &previous)
            {
                eprintln!("{e}");
            }
        }
    }
    let mut was_active_serial = false;
    let previous_serial = {
        let mut active = state.active_serial.lock().await;
        if active.as_deref() == Some(serial) {
            was_active_serial = true;
            None
        } else {
            active.take()
        }
    };
    if let Some(previous) = previous_serial {
        let ports: Vec<u16> = previous_port.into_iter().chain(Some(metro_cfg.port)).collect();
        bh_capture::proxy_restore::release_device_ports(runner.as_ref(), Some(&dir), &previous, &ports);
    }
    if let Some(prev) = state.metro_task.lock().await.take() {
        prev.stop().await;
    }

    let tap_package = package.clone();
    let proxy_runner = runner.clone();
    let proxy_serial = serial.to_string();
    let metro_port = metro.port;
    let proxy_dir = dir.clone();
    let was_active = was_active_serial;
    let setup = tokio::task::spawn_blocking(
        move || -> Result<(Option<String>, bool), String> {
            match bh_capture::start::set_up_device_or_release(
                proxy_runner.as_ref(),
                &proxy_dir,
                &proxy_serial,
                port,
                metro_port,
                package,
                was_active,
                previous_port,
            )? {
                bh_capture::start::DeviceSetup::Companion => Ok((None, true)),
                bh_capture::start::DeviceSetup::Proxy => {
                    Ok((emu_avd_name(&proxy_runner, &proxy_serial), false))
                }
            }
        },
    )
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let (avd, through_companion) = match setup {
        Ok(done) => done,
        Err(e) => {
            handle.stop().await;
            *state.active_serial.lock().await = None;
            if let Some(agent) = app.try_state::<crate::state::AgentState>() {
                agent.store.set_capture(false);
            }
            return Err(e);
        }
    };
    *state.companion.lock().await = through_companion;
    state
        .start_guardian(serial, &dir, vec![port, metro_port], through_companion)
        .await;

    let metro_task = crate::metro::spawn_metro_task(app.clone());
    if !bh_device::is_emulator_serial(serial) {
        let task = crate::metro::spawn_tunnel_task(runner.clone(), serial.to_string(), port, metro_port);
        state.tunnel_task.lock().await.replace(task);
    }

    *state.active_serial.lock().await = Some(serial.to_string());
    state.sessions.set_main(names.last().cloned().unwrap_or_else(|| serial.to_string()));
    if let Some(agent) = app.try_state::<crate::state::AgentState>() {
        agent.store.set_target(Some(serial.to_string()), avd);
        agent.store.set_capture(true);
    }
    *state.capture_package.lock().await = tap_package;
    state.proxy.lock().await.replace(handle);
    *state.metro_task.lock().await = Some(metro_task);
    Ok(port)
}

pub(crate) async fn stop_mapping(state: &AppState, app: &tauri::AppHandle, serial: &str) {
    let Some(agent) = app.try_state::<crate::state::AgentState>() else { return };
    if agent.store.mapping_device().as_deref() == Some(serial) {
        state.stop_taps().await;
        agent.store.screenmap_end();
        let _ = app.emit("screenmap-recording", false);
    }
}

#[tauri::command]
pub fn screenmap_recording(agent: State<'_, crate::state::AgentState>) -> bool {
    agent.store.mapping_session().is_some()
}

#[tauri::command]
pub async fn screenmap_set_recording(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    enabled: bool,
    serial: Option<String>,
) -> Result<(), String> {
    let _capturing = state.capture_lock.lock().await;
    let agent = app.state::<crate::state::AgentState>();
    let mapped = agent.store.mapping_device();
    if !enabled {
        if let Some(mapped) = mapped {
            stop_mapping(&state, &app, &mapped).await;
        }
        return Ok(());
    }
    let serial = serial.ok_or("Choose a device to map.")?;
    match mapped {
        Some(mapped) if mapped == serial => return Ok(()),
        Some(mapped) => return Err(format!("Already mapping {mapped}. Stop that mapping first.")),
        None => {}
    }
    let package = if is_main(&state, &serial).await {
        state.capture_package.lock().await.clone()
    } else {
        state.sessions.secondary.lock().await.get(&serial).ok_or("Start capture before mapping.")?.package.clone()
    };
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let taps = bh_config::load(&dir).map(|c| c.screenmap.taps).unwrap_or(true);
    agent.store.screenmap_begin(&serial, package);
    if taps {
        let store = agent.store.clone();
        let task = tokio::task::spawn_blocking(move || crate::taps::TapTask::spawn(store, serial))
            .await
            .ok()
            .flatten();
        if task.is_none() {
            agent.store.screenmap_set_tap_error(Some("Could not start the tap recorder. Check adb.".into()));
        }
        *state.taps.lock().await = task;
    }
    let _ = app.emit("screenmap-recording", true);
    Ok(())
}

#[tauri::command]
pub async fn capture_stop(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: Option<String>,
) -> Result<(), String> {
    let _capturing = state.capture_lock.lock().await;
    if let Some(serial) = serial {
        capturing_on(&state, &serial).await?;
        return stop_by_hand(&state, &app, &serial).await;
    }
    let main = state.active_serial.lock().await.clone();
    let others = state.sessions.secondary.lock().await.owned_by(Owner::Person);
    let mut stopped = Ok(());
    for serial in main.into_iter().chain(others) {
        stopped = stopped.and(stop_by_hand(&state, &app, &serial).await);
    }
    stopped
}

async fn stop_capture(state: &AppState, app: &tauri::AppHandle) -> Result<(), String> {
    let active = state.active_serial.lock().await.clone();
    if let Some(active) = active {
        stop_mapping(state, app, &active).await;
    }
    *state.capture_package.lock().await = None;
    state.stop_guardian().await;
    if let Some(metro_task) = state.metro_task.lock().await.take() {
        metro_task.stop().await;
    }
    if let Some(tunnel_task) = state.tunnel_task.lock().await.take() {
        tunnel_task.stop().await;
    }
    let metro_port = app
        .path()
        .app_local_data_dir()
        .ok()
        .and_then(|dir| bh_config::load(&dir).ok())
        .map(|cfg| cfg.metro.port);
    let mut port = None;
    if let Some(handle) = state.proxy.lock().await.take() {
        port = Some(handle.port);
        handle.stop().await;
    }
    let through_companion = std::mem::take(&mut *state.companion.lock().await);
    let mut leftover = None;
    let serial = state.active_serial.lock().await.take();
    if let Some(serial) = serial {
        if state.host_stats.guard.simulating() {
            let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
            leftover = bh_capture::proxy_restore::forget(&dir, &serial).err().map(|err| err.to_string());
        } else if let Ok(runner) = state.get_runner().await {
            let dir = app.path().app_local_data_dir().ok();
            if through_companion {
                leftover =
                    bh_capture::companion_session::stop(runner.as_ref(), dir.as_deref(), &serial).err();
            }
            let ports: Vec<u16> = port.into_iter().chain(metro_port).collect();
            bh_capture::proxy_restore::release_device_ports(runner.as_ref(), dir.as_deref(), &serial, &ports);
        }
    }
    if let Some(agent) = app.try_state::<crate::state::AgentState>() {
        agent.store.set_capture(false);
    }
    match leftover {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[tauri::command]
pub async fn capture_health(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: Option<String>,
) -> Result<Vec<CaptureCheck>, String> {
    let main = state.active_serial.lock().await.clone();
    let serial = serial.or_else(|| main.clone());
    let found = if serial == main {
        let port = state.proxy.lock().await.as_ref().map(|h| h.port);
        port.zip(Some(*state.companion.lock().await))
    } else {
        let sessions = state.sessions.secondary.lock().await;
        serial.as_deref().and_then(|serial| sessions.get(serial)).map(|s| (s.port, s.companion))
    };
    let Some((port, through_companion)) = found else {
        return Ok(vec![bh_capture::checks::stopped_check()]);
    };

    let sink = state.current_sink();
    let sink_status = bh_capture::checks::sink_check(sink.alive());

    let proxy_status = bh_capture::checks::proxy_listener_check(port).await;

    let device_status = match serial.clone().filter(|_| through_companion) {
        Some(serial) => companion_check(&state, serial, port).await,
        None => device_proxy_check(&state, serial.as_deref(), port).await,
    };
    let mut checks = vec![sink_status, proxy_status, device_status];
    if let Some(serial) = serial.filter(|s| !bh_device::is_emulator_serial(s)) {
        let metro_port = app
            .path()
            .app_local_data_dir()
            .ok()
            .and_then(|dir| bh_config::load(&dir).ok())
            .map(|cfg| cfg.metro.port)
            .unwrap_or_else(|| bh_config::MetroConfig::default().port);
        checks.push(device_tunnel_check(&state, serial, port, metro_port).await);
    }

    Ok(checks)
}

async fn companion_check(state: &AppState, serial: String, port: u16) -> CaptureCheck {
    match state.get_runner().await {
        Ok(runner) => bh_capture::checks::companion_check(runner, serial, port).await,
        Err(e) => bh_capture::checks::runner_failed_check("companion", "Companion app", e.to_string()),
    }
}

async fn device_tunnel_check(
    state: &AppState,
    serial: String,
    port: u16,
    metro_port: u16,
) -> CaptureCheck {
    match state.get_runner().await {
        Ok(runner) => {
            bh_capture::checks::device_tunnel_check(runner, serial, port, metro_port).await
        }
        Err(e) => {
            bh_capture::checks::runner_failed_check("device-tunnel", "Device tunnel", e.to_string())
        }
    }
}

async fn device_proxy_check(
    state: &AppState,
    serial: Option<&str>,
    port: u16,
) -> CaptureCheck {
    let Some(serial) = serial else {
        return bh_capture::checks::unknown_target_check();
    };
    match state.get_runner().await {
        Ok(runner) => {
            bh_capture::checks::device_proxy_check(runner, serial.to_string(), port).await
        }
        Err(e) => {
            bh_capture::checks::runner_failed_check("device-proxy", "Device proxy", e.to_string())
        }
    }
}

#[tauri::command]
pub async fn capture_restart(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
    body_cap: Option<usize>,
    package: Option<String>,
) -> Result<u16, String> {
    let _capturing = state.capture_lock.lock().await;
    stop_by_hand(&state, &app, &serial).await?;
    state.restart_sink(&app);
    start_by_hand(&state, &app, &serial, body_cap, package).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_a_device_that_is_not_captured_says_so() {
        let mut others: Registry<u16> = Registry::default();
        others.insert("emulator-5556", 9001, Owner::Person);
        assert!(require_capture(Some("emulator-5554"), &others, "emulator-5554").is_ok());
        assert!(require_capture(None, &others, "emulator-5556").is_ok());
        let error = require_capture(Some("emulator-5554"), &others, "emulator-5558").unwrap_err();
        assert!(error.contains("emulator-5558"), "{error}");
    }

    #[test]
    fn a_normal_run_never_takes_the_main_capture_from_another_device() {
        let mut others: Registry<u16> = Registry::default();
        others.insert("emulator-5556", 9001, Owner::Person);
        assert!(takes_main(false, false, &others, "emulator-5554"));
        assert!(!takes_main(false, true, &others, "emulator-5554"));
        assert!(!takes_main(false, false, &others, "emulator-5556"));
        assert!(takes_main(true, true, &others, "emulator-5556"));
    }

    #[test]
    fn capture_changes_wait_for_simulation_teardown() {
        let guard = bh_proxy::RequestGuard::default();
        let endpoint = bh_core::routes::PostEndpoint { service: "cart".into(), path: "/cart/save".into() };
        guard.catalog_fixture(vec![], Some(&[]), &[], Some(&endpoint));
        assert!(allow_capture_change(&guard).is_err());
        guard.clear();
        assert!(allow_capture_change(&guard).is_ok());
    }
}
