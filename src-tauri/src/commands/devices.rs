use crate::state::AppState;
use bh_device::{
    accept_licenses,
    create_avd_with_stdin,
    launch_emulator_detached,
    AvdManager,
    DeviceScanner,
    DeviceState,
    ProxyConfigurator,
    RealSdkRunner,
    SdkTool,
};
use serde::Serialize;
use std::path::Path;
use tauri::{Emitter, Manager, State};
use super::{emu_avd_name, port_alive};

#[tauri::command]
pub async fn adb_status() -> Result<String, String> {
    bh_device::RealRunner::discover()
        .map(|r| r.adb_path().display().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_devices(state: State<'_, AppState>) -> Result<Vec<bh_device::Device>, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let scanner = bh_device::AdbScanner::new(runner.as_ref());
    scanner.list().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn current_proxy(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Option<String>, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let device = bh_device::AdbDevice::new(runner.as_ref(), &serial);
    ProxyConfigurator::current_proxy(&device).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_avds(state: State<'_, AppState>) -> Result<Vec<bh_device::AvdInfo>, String> {
    let runner = state.get_runner().await.ok();
    tokio::task::spawn_blocking(move || {
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        let manager = AvdManager::new(&sdk);
        let mut avds = manager.list_avds().map_err(|e| e.to_string())?;
        if let Some(runner) = runner {
            let scanner = bh_device::AdbScanner::new(runner.as_ref());
            if let Ok(devices) = scanner.list() {
                for d in devices
                    .iter()
                    .filter(|d| d.is_emulator && d.state == DeviceState::Online)
                {
                    if let Some(name) = emu_avd_name(&runner, &d.serial) {
                        if let Some(avd) =
                            avds.iter_mut().find(|a| a.name.eq_ignore_ascii_case(&name))
                        {
                            avd.running = true;
                            avd.serial = Some(d.serial.clone());
                        }
                    }
                }
            }
        }
        Ok(avds)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn resolve_serial_for_avd(
    state: State<'_, AppState>,
    name: String,
) -> Result<String, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let scanner = bh_device::AdbScanner::new(runner.as_ref());
        let devices = scanner.list().map_err(|e| e.to_string())?;
        for d in devices
            .iter()
            .filter(|d| d.is_emulator && d.state == DeviceState::Online)
        {
            if let Some(avd) = emu_avd_name(&runner, &d.serial) {
                if avd.eq_ignore_ascii_case(&name) {
                    return Ok(d.serial.clone());
                }
            }
        }
        Err("emulator is not visible to adb yet".into())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn wait_booted(state: State<'_, AppState>, serial: String) -> Result<(), String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    loop {
        let poll_runner = runner.clone();
        let poll_serial = serial.clone();
        let booted = tokio::task::spawn_blocking(move || {
            bh_device::AdbDevice::new(poll_runner.as_ref(), &poll_serial)
                .boot_completed()
                .unwrap_or(false)
        })
        .await
        .map_err(|e| e.to_string())?;
        if booted {
            return Ok(());
        }
        if start.elapsed() >= std::time::Duration::from_secs(180) {
            return Err("emulator did not finish booting within 3 minutes".into());
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}

pub(super) fn emulator_gpu(app: &tauri::AppHandle) -> Result<Option<&'static str>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let config = bh_config::load(&dir).map_err(|e| e.to_string())?;
    Ok(config.emulator.gpu.map(bh_config::EmulatorGpu::as_str))
}

fn launch_slots(cpus: usize, memory_ok: bool) -> usize {
    if cpus >= 6 && memory_ok { 2 } else { 1 }
}

#[cfg(target_os = "macos")]
fn has_boot_memory() -> bool {
    let Ok(out) = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize", "kern.memorystatus_vm_pressure_level"])
        .output()
    else {
        return false;
    };
    let values = String::from_utf8_lossy(&out.stdout);
    let mut lines = values.lines();
    let bytes = lines.next().and_then(|line| line.parse::<u64>().ok()).unwrap_or(0);
    out.status.success() && bytes >= 16 * 1024 * 1024 * 1024 && lines.next() == Some("1")
}

#[cfg(target_os = "linux")]
fn has_boot_memory() -> bool {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|info| {
            info.lines().find_map(|line| {
                line.strip_prefix("MemAvailable:")?.split_whitespace().next()?.parse::<u64>().ok()
            })
        })
        .is_some_and(|available_kib| available_kib >= 8 * 1024 * 1024)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn has_boot_memory() -> bool {
    true
}

#[tauri::command]
pub async fn emulator_launch_slots() -> usize {
    tokio::task::spawn_blocking(|| {
        let cpus = std::thread::available_parallelism().map(usize::from).unwrap_or(1);
        launch_slots(cpus, has_boot_memory())
    })
    .await
    .unwrap_or(1)
}

#[tauri::command]
pub async fn launch_avd(app: tauri::AppHandle, name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        launch_emulator_detached(&sdk, &name, emulator_gpu(&app)?).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_images(installed_only: Option<bool>) -> Result<Vec<bh_device::SystemImage>, String> {
    tokio::task::spawn_blocking(move || {
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        let manager = AvdManager::new(&sdk);
        manager.list_images(installed_only.unwrap_or(false)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_device_profiles() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || {
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        let manager = AvdManager::new(&sdk);
        manager.list_device_profiles().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn stream_process<F>(
    bin: &Path,
    args: &[&str],
    envs: &[(&str, String)],
    on_line: F,
) -> Result<(bool, String), String>
where
    F: Fn(&str) + Send + Sync + 'static,
{
    use tokio::io::AsyncReadExt;

    let mut child = tokio::process::Command::new(bin);
    child
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in envs {
        child.env(k, v);
    }
    let mut child = child
        .spawn()
        .map_err(|e| e.to_string())?;

    let mut stdout = child.stdout.take().ok_or("no stdout".to_string())?;
    let mut stderr = child.stderr.take().ok_or("no stderr".to_string())?;

    let on_out = std::sync::Arc::new(on_line);
    let on_err = on_out.clone();

    let emit_task = tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        let mut line: Vec<u8> = Vec::new();
        loop {
            match stdout.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for &b in &buf[..n] {
                        if b == b'\r' || b == b'\n' {
                            let s = String::from_utf8_lossy(&line).trim().to_string();
                            if !s.is_empty() {
                                on_out(&s);
                            }
                            line.clear();
                        } else {
                            line.push(b);
                        }
                    }
                }
            }
        }
    });

    let stderr_task = tokio::spawn(async move {
        let mut err_buf = [0u8; 4096];
        let mut err_all = String::new();
        let mut line: Vec<u8> = Vec::new();
        loop {
            match stderr.read(&mut err_buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    err_all.push_str(&String::from_utf8_lossy(&err_buf[..n]));
                    for &b in &err_buf[..n] {
                        if b == b'\r' || b == b'\n' {
                            let s = String::from_utf8_lossy(&line).trim().to_string();
                            if !s.is_empty() {
                                on_err(&s);
                            }
                            line.clear();
                        } else {
                            line.push(b);
                        }
                    }
                }
            }
        }
        err_all
    });

    let status = child.wait().await.map_err(|e| e.to_string())?;
    let _ = emit_task.await;
    let stderr = stderr_task.await.unwrap_or_default();

    Ok((status.success(), stderr))
}

async fn run_sdkmanager_streaming(
    app: &tauri::AppHandle,
    bin: &Path,
    args: &[&str],
    java_home: Option<&Path>,
) -> Result<bool, String> {
    let app_out = app.clone();
    let envs: Vec<(&str, String)> = match java_home {
        Some(p) => vec![("JAVA_HOME", p.display().to_string())],
        None => vec![],
    };
    let (ok, stderr) = stream_process(bin, args, &envs, move |line: &str| {
        let _ = app_out.emit("install-log", line.to_string());
    })
    .await?;

    if ok {
        Ok(true)
    } else if stderr.to_lowercase().contains("license") {
        Ok(false)
    } else {
        Err(if stderr.trim().is_empty() {
            "sdkmanager exited with an error".to_string()
        } else {
            stderr.trim().to_string()
        })
    }
}

#[tauri::command]
pub async fn install_image(app: tauri::AppHandle, pkg: String) -> Result<(), String> {
    let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
    let sdkmanager = sdk.tool_path(SdkTool::SdkManager).to_path_buf();
    let java_home = sdk.java_home().map(|p| p.to_path_buf());
    let _ = app.emit(
        "install-log",
        format!("installing {} (this can take a while)...", pkg),
    );

    match run_sdkmanager_streaming(&app, &sdkmanager, &[&pkg], java_home.as_deref()).await {
        Ok(true) => {
            let _ = app.emit("install-log", "done".to_string());
            Ok(())
        }
        Ok(false) => {
            let _ = app.emit("install-log", "accepting sdk licenses...");
            let licenses_bin = sdkmanager.clone();
            let licenses_java = java_home.clone();
            tokio::task::spawn_blocking(move || {
                accept_licenses(&licenses_bin, licenses_java.as_deref())
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
            match run_sdkmanager_streaming(&app, &sdkmanager, &[&pkg], java_home.as_deref()).await {
                Ok(true) => {
                    let _ = app.emit("install-log", "done".to_string());
                    Ok(())
                }
                Ok(false) => Err("license acceptance failed".to_string()),
                Err(e) => Err(e),
            }
        }
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn create_avd(name: String, pkg: String, profile: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        create_avd_with_stdin(
            sdk.tool_path(SdkTool::AvdManager),
            sdk.java_home(),
            &name,
            &pkg,
            &profile,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn duplicate_avd(state: State<'_, AppState>, name: String) -> Result<String, String> {
    let runner = state.get_runner().await.ok();
    tokio::task::spawn_blocking(move || {
        if let Some(runner) = runner {
            let devices = bh_device::AdbScanner::new(runner.as_ref()).list().unwrap_or_default();
            let running = devices
                .iter()
                .filter(|d| d.is_emulator && d.state == DeviceState::Online)
                .any(|d| emu_avd_name(&runner, &d.serial).as_deref() == Some(name.as_str()));
            if running {
                return Err(format!("Stop {name} before duplicating it, so the copy gets everything it saved."));
            }
        }
        bh_device::duplicate_avd(&name).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn clear_stale_proxies(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<u32, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let scanner = bh_device::AdbScanner::new(runner.as_ref());
    let devices = scanner.list().map_err(|e| e.to_string())?;
    let _capturing = state.capture_lock.lock().await;
    let active = state.proxy.lock().await.as_ref().map(|h| h.port);
    let online: Vec<String> = devices
        .iter()
        .filter(|d| d.state == DeviceState::Online)
        .map(|d| d.serial.clone())
        .collect();
    let capturing_companion = if *state.companion.lock().await {
        state.active_serial.lock().await.clone()
    } else {
        None
    };
    let mut cleared = bh_capture::companion_session::sweep(
        runner.as_ref(),
        &dir,
        &online,
        capturing_companion.as_deref(),
    );
    for d in devices.iter().filter(|d| d.state == DeviceState::Online) {
        let device = bh_device::AdbDevice::new(runner.as_ref(), &d.serial);
        if let Ok(Some(proxy)) = ProxyConfigurator::current_proxy(&device) {
            let saved = bh_capture::proxy_restore::lookup(&dir, &d.serial).is_some();
            if bh_capture::proxy_restore::is_stale(&d.serial, &proxy, active, &port_alive, saved) {
                bh_capture::proxy_restore::release_device(runner.as_ref(), Some(&dir), &d.serial, None);
                cleared += 1;
            }
        }
    }
    Ok(cleared)
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceReport {
    pub probe: bh_device::DeviceProbe,
    pub tiers: Vec<bh_device::TierStatus>,
    pub companion_desktop: bool,
}

#[tauri::command]
pub async fn probe_device(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
) -> Result<DeviceReport, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let ca = bh_ca::load_or_create(&dir).map_err(|e| e.to_string())?;
    let filename = bh_ca::system_cert_filename(&ca.cert_pem).map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let probe = bh_device::probe(runner.as_ref(), &serial, &filename, &ca.cert_pem)
            .map_err(|e| e.to_string())?;
        let tiers = bh_device::tiers(&probe);
        let companion_desktop = probe
            .companion_version
            .as_deref()
            .is_some_and(bh_device::companion::supports_desktop);
        Ok(DeviceReport {
            probe,
            tiers,
            companion_desktop,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn push_user_ca(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
) -> Result<(), String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let ca = bh_ca::load_or_create(&dir).map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        bh_device::AdbDevice::new(runner.as_ref(), &serial)
            .push_user_ca(&ca.cert_pem)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn open_security_settings(
    state: State<'_, AppState>,
    serial: String,
) -> Result<(), String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        bh_device::AdbDevice::new(runner.as_ref(), &serial)
            .open_security_settings()
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn install_system_ca(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
) -> Result<(), String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let ca = bh_ca::load_or_create(&dir).map_err(|e| e.to_string())?;
    let filename = bh_ca::system_cert_filename(&ca.cert_pem).map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        match bh_device::ensure_system_ca(runner.as_ref(), &serial, &filename, &ca.cert_pem) {
            Ok(bh_device::CaOutcome::Skipped) => {
                Err("no root available on this phone".to_string())
            }
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::{launch_slots, stream_process};
    use std::sync::Mutex;

    #[test]
    fn limits_simultaneous_boots_when_capacity_is_low() {
        assert_eq!(launch_slots(4, true), 1);
        assert_eq!(launch_slots(12, false), 1);
        assert_eq!(launch_slots(8, true), 2);
    }

    #[tokio::test]
    async fn streams_lines_split_on_cr_and_ln() {
        let lines = std::sync::Arc::new(Mutex::new(Vec::new()));
        let captured = lines.clone();
        let sink = move |l: &str| captured.lock().unwrap().push(l.to_string());
        let (ok, _stderr) = stream_process(
            std::path::Path::new("/bin/sh"),
            &["-c", "printf 'downloading 10%%\\rdownloading 50%%\\rwarning to stderr\\n' ; echo 'err line' >&2 ; exit 0"],
            &[],
            sink,
        )
        .await
        .unwrap();
        assert!(ok);
        let got = lines.lock().unwrap().clone();
        assert!(got.contains(&"downloading 10%".to_string()));
        assert!(got.contains(&"downloading 50%".to_string()));
        assert!(got.contains(&"warning to stderr".to_string()));
        assert!(got.contains(&"err line".to_string()));
    }

    #[tokio::test]
    async fn reports_failure_and_stderr() {
        let (_ok, stderr) = stream_process(
            std::path::Path::new("/bin/sh"),
            &["-c", "echo 'license not accepted' >&2 ; exit 1"],
            &[],
            |_| {},
        )
        .await
        .unwrap();
        assert!(stderr.contains("license not accepted"));
    }
}
