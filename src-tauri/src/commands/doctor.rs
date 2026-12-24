use crate::state::AppState;
use bh_device::{DeviceScanner, DeviceState};
use tauri::{Emitter, Manager, State};
use super::capture::capture_stop;
use super::port_alive;

#[tauri::command]
pub async fn run_doctor(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
) -> Result<Vec<bh_device::DoctorCheck>, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let ca_installed = bh_ca::load_or_create(&dir).ok().and_then(|ca| {
        bh_ca::system_cert_filename(&ca.cert_pem).ok().map(|name| {
            bh_device::AdbDevice::new(runner.as_ref(), &serial)
                .is_cert_trusted(&name, &ca.cert_pem)
                .unwrap_or(false)
        })
    });
    let active_port = state.proxy.lock().await.as_ref().map(|h| h.port);
    let checks = bh_device::run_checks(
        runner.as_ref(),
        &serial,
        ca_installed,
        &port_alive,
        active_port,
    );
    Ok(checks)
}

#[tauri::command]
pub async fn apply_doctor_fix(
    state: State<'_, AppState>,
    serial: String,
    fix: String,
) -> Result<(), String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let fix_id = match fix.as_str() {
        "clear_proxy" => bh_device::FixId::ClearProxy,
        "disable_airplane" => bh_device::FixId::DisableAirplane,
        "clear_private_dns" => bh_device::FixId::ClearPrivateDns,
        "sync_clock" => bh_device::FixId::SyncClock,
        "reboot" => bh_device::FixId::Reboot,
        other => return Err(format!("unknown fix: {other}")),
    };
    bh_device::apply_basic_fix(runner.as_ref(), &serial, fix_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn full_cleanup(state: State<'_, AppState>, app: tauri::AppHandle) -> Result<(), String> {
    if state.sessions.lab_in_use().await {
        return Err("Lab runs are capturing. Stop them before a full cleanup.".into());
    }
    let stopped = capture_stop(state.clone(), app.clone(), None).await;
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    {
        let scanner = bh_device::AdbScanner::new(runner.as_ref());
        let online: Vec<String> = scanner
            .list()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|d| d.state == DeviceState::Online)
            .map(|d| d.serial)
            .collect();
        let _capturing = state.capture_lock.lock().await;
        bh_capture::companion_session::sweep(runner.as_ref(), &dir, &online, &[]);
    }
    if let Ok(ca) = bh_ca::load_or_create(&dir) {
        if let Ok(name) = bh_ca::system_cert_filename(&ca.cert_pem) {
            let serials = {
                let scanner = bh_device::AdbScanner::new(runner.as_ref());
                scanner.list().map_err(|e| e.to_string())?
            };
            let mut failures = Vec::new();
            for d in serials.into_iter().filter(|d| d.state == DeviceState::Online) {
                if let Err(e) = bh_device::remove_system_ca(runner.as_ref(), &d.serial, &name) {
                    if !d.is_emulator {
                        failures.push(format!("{}: {e}", d.serial));
                    }
                }
            }
            if !failures.is_empty() {
                return Err(format!(
                    "certificate not removed from every device:\n{}",
                    failures.join("\n")
                ));
            }
        }
    }
    stopped
}

#[tauri::command]
pub async fn run_host_doctor() -> Result<Vec<bh_device::host_doctor::HostCheck>, String> {
    tokio::task::spawn_blocking(|| {
        let paths = bh_device::host_doctor::HostPaths::detect();
        Ok(bh_device::host_doctor::run_checks(&paths))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn apply_host_fix(app: tauri::AppHandle, fix: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let paths = bh_device::host_doctor::HostPaths::detect();
        let runner = bh_device::host_bootstrap::RealHostRunner;
        let cache = std::env::temp_dir().join("beholder-setup");
        let mut log = |line: &str| {
            let _ = app.emit("install-log", line.to_string());
        };
        let result = match fix.as_str() {
            "install_android_studio" => bh_device::host_bootstrap::install_studio(
                &runner,
                &paths.studio_app,
                &cache,
                &mut log,
            ),
            "init_sdk_dir" => std::fs::create_dir_all(&paths.sdk_root)
                .map_err(|e| bh_device::DeviceError::Other(e.to_string())),
            "install_cmdline_tools" => bh_device::host_bootstrap::install_cmdline_tools(
                &runner,
                &paths.sdk_root,
                &cache,
                &mut log,
            ),
            "install_sdk_packages" => {
                let java = paths.java_home();
                bh_device::host_bootstrap::install_sdk_packages(
                    &runner,
                    &paths.sdk_root,
                    java.as_deref(),
                    &mut log,
                )
            }
            "write_shell_env" => {
                let home = std::env::var("HOME").map_err(|e| e.to_string())?;
                bh_device::host_bootstrap::write_shell_env(
                    &std::path::Path::new(&home).join(".zshrc"),
                    &paths.sdk_root,
                )
            }
            other => Err(bh_device::DeviceError::Other(format!("unknown fix: {other}"))),
        };
        result.map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn preview_shell_env() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(|| {
        let paths = bh_device::host_doctor::HostPaths::detect();
        Ok(bh_device::host_bootstrap::shell_env_lines(&paths.sdk_root))
    })
    .await
    .map_err(|e| e.to_string())?
}
