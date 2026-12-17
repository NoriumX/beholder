use crate::state::AppState;
pub use bh_capture::CaptureCheck;
use std::sync::Arc;
use tauri::{Emitter, Manager, State};
use super::emu_avd_name;

fn allow_capture_change(guard: &bh_proxy::RequestGuard) -> Result<(), String> {
    if guard.simulating() {
        return Err("Stop the Lab simulation before changing capture.".into());
    }
    Ok(())
}

async fn allow_manual_change(state: &AppState, serial: Option<&str>) -> Result<(), String> {
    if state.sessions.primary_in_use() {
        return Err("Lab runs are using the current capture. Stop them before changing it.".into());
    }
    if let Some(serial) = serial {
        if state.sessions.serves(serial).await {
            return Err(format!("A Lab run is capturing {serial}. Stop it before capturing from here."));
        }
    }
    Ok(())
}

pub(super) async fn agent_capture(
    app: &tauri::AppHandle, serial: &str, start: bool, package: Option<String>,
) -> Result<Option<u16>, String> {
    let state = app.state::<AppState>();
    let _capturing = state.capture_lock.lock().await;
    allow_capture_change(&state.host_stats.guard)?;
    allow_manual_change(&state, Some(serial)).await?;
    let current = state.active_serial.lock().await.clone();
    let port = if start {
        if current.is_some() || state.proxy.lock().await.is_some() {
            return Err("Capture is already active. Stop the active device first.".into());
        }
        Some(start_capture(&state, app, serial, None, None, package.clone()).await?)
    } else {
        if current.as_deref() != Some(serial) {
            return Err("The requested device is not the active capture.".into());
        }
        stop_capture(&state, app).await?;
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
    port: Option<u16>,
    body_cap: Option<usize>,
    package: Option<String>,
) -> Result<u16, String> {
    let _capturing = state.capture_lock.lock().await;
    allow_capture_change(&state.host_stats.guard)?;
    allow_manual_change(&state, Some(&serial)).await?;
    start_capture(&state, &app, &serial, port, body_cap, package).await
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
        let active = if *state.companion.lock().await {
            state.active_serial.lock().await.clone()
        } else {
            None
        };
        let _ = tauri::async_runtime::spawn_blocking(move || {
            bh_capture::companion_session::retry_pending(runner.as_ref(), &dir, active.as_deref())
        })
        .await;
    }
}

pub(crate) async fn ensure_capture(app: &tauri::AppHandle, serial: &str) -> Result<Option<u16>, String> {
    let state = app.try_state::<AppState>().ok_or("app state is not ready")?;
    let _capturing = state.capture_lock.lock().await;
    let active = state.active_serial.lock().await.clone();
    if state.proxy.lock().await.is_some() && active.as_deref() == Some(serial) {
        return Ok(None);
    }
    allow_capture_change(&state.host_stats.guard)?;
    start_capture(&state, app, serial, None, None, None).await.map(Some)
}

pub(super) async fn start_fresh(app: &tauri::AppHandle, serial: &str) -> Result<u16, String> {
    let state = app.try_state::<AppState>().ok_or("app state is not ready")?;
    let _capturing = state.capture_lock.lock().await;
    if state.proxy.lock().await.is_some() {
        return Err("Stop the current capture before starting a clean emulator.".into());
    }
    start_capture(&state, app, serial, None, None, None).await
}

pub(super) async fn stop_fresh(app: &tauri::AppHandle, serial: &str, port: u16) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("app state is not ready")?;
    let _capturing = state.capture_lock.lock().await;
    let current = state.active_serial.lock().await.clone();
    let active_port = state.proxy.lock().await.as_ref().map(|handle| handle.port);
    if current.as_deref() != Some(serial) || active_port != Some(port) {
        return Err("Capture changed during the run. Check the local environment.".into());
    }
    stop_capture(&state, app).await
}

const COMPANION_RETRY: std::time::Duration = std::time::Duration::from_secs(3);

async fn start_capture(
    state: &AppState,
    app: &tauri::AppHandle,
    serial: &str,
    port: Option<u16>,
    body_cap: Option<usize>,
    package: Option<String>,
) -> Result<u16, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (ca, filename) = bh_capture::start::load_ca(&dir)?;

    bh_capture::start::install_ca(runner.clone(), serial, filename, ca.cert_pem.clone()).await?;

    let port = bh_capture::start::pick_port(port)?;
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
    let metro = bh_capture::start::metro_bypass(metro_cfg.port, metro_cfg.capture);
    let handle = bh_proxy::start_mitm_with_stats(
        port,
        &ca,
        cap,
        Arc::new(crate::sessions::SerialSink::new(
            state.current_sink(),
            app.try_state::<crate::state::AgentState>().map(|a| a.store.clone()),
            serial,
        )),
        metro,
        state.host_rules.clone(),
        state.host_stats.clone(),
        state.routes.clone(),
    )
    .await
    .map_err(|e| e.to_string())?;

    stop_mapping(state, app).await;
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
    if let Some(agent) = app.try_state::<crate::state::AgentState>() {
        agent.store.set_target(Some(serial.to_string()), avd);
        agent.store.set_capture(true);
    }
    *state.capture_package.lock().await = tap_package;
    state.proxy.lock().await.replace(handle);
    *state.metro_task.lock().await = Some(metro_task);
    Ok(port)
}

async fn stop_mapping(state: &AppState, app: &tauri::AppHandle) {
    let Some(agent) = app.try_state::<crate::state::AgentState>() else { return };
    if agent.store.mapping_session().is_some() {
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
    port: Option<u16>,
) -> Result<(), String> {
    let _capturing = state.capture_lock.lock().await;
    if !enabled {
        stop_mapping(&state, &app).await;
        return Ok(());
    }
    let agent = app.state::<crate::state::AgentState>();
    let serial = state.active_serial.lock().await.clone().ok_or("Start capture before mapping.")?;
    if port.is_none() || state.proxy.lock().await.as_ref().map(|p| p.port) != port {
        return Err("Capture changed. Check the active device before starting mapping.".into());
    }
    if agent.store.mapping_session().is_some() {
        return Ok(());
    }
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let taps = bh_config::load(&dir).map(|c| c.screenmap.taps).unwrap_or(true);
    agent.store.screenmap_begin(&serial, state.capture_package.lock().await.clone());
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
) -> Result<(), String> {
    let _capturing = state.capture_lock.lock().await;
    allow_capture_change(&state.host_stats.guard)?;
    allow_manual_change(&state, None).await?;
    stop_capture(&state, &app).await
}

async fn stop_capture(state: &AppState, app: &tauri::AppHandle) -> Result<(), String> {
    stop_mapping(state, app).await;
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
) -> Result<Vec<CaptureCheck>, String> {
    let port = state.proxy.lock().await.as_ref().map(|h| h.port);
    let Some(port) = port else {
        return Ok(vec![bh_capture::checks::stopped_check()]);
    };

    let sink = state.current_sink();
    let sink_status = bh_capture::checks::sink_check(sink.alive());

    let proxy_status = bh_capture::checks::proxy_listener_check(port).await;

    let serial = state.active_serial.lock().await.clone();
    let through_companion = *state.companion.lock().await;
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
    allow_capture_change(&state.host_stats.guard)?;
    allow_manual_change(&state, Some(&serial)).await?;
    stop_capture(&state, &app).await?;
    state.restart_sink(&app);
    start_capture(&state, &app, &serial, None, body_cap, package).await
}

#[cfg(test)]
mod tests {
    use super::*;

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
