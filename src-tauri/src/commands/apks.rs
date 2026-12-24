use crate::state::AppState;
use bh_device::{find_aapt, read_apk_package, ApkInstaller, RealSdkRunner};
use std::path::Path;
use tauri::{Emitter, Manager, State};

#[tauri::command]
pub async fn list_apks(app: tauri::AppHandle) -> Result<Vec<crate::apks::ApkEntry>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let cfg = bh_config::load(&dir).map_err(|e| e.to_string())?;
    if cfg.apks.list_url.trim().is_empty() {
        return Err(crate::apks::UNCONFIGURED_ERROR.to_string());
    }
    crate::apks::list_apks(&cfg.apks.list_url).await
}

#[tauri::command]
pub async fn test_apks_list_url(
    list_url: String,
) -> Result<crate::apks::TestApksListResult, String> {
    Ok(crate::apks::count_listed_apks(&list_url).await)
}

#[tauri::command]
pub async fn set_apks_config(app: tauri::AppHandle, list_url: String) -> Result<(), String> {
    let normalized = crate::apks::normalize_list_url(&list_url)?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (next, changed) = bh_config::update(&dir, |c| c.apks.list_url = normalized)
        .map_err(|e| e.to_string())?;
    if changed {
        let _ = app.emit("config-changed", &next);
    }
    Ok(())
}

#[tauri::command]
pub async fn clear_apks_source(app: tauri::AppHandle) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (next, changed) = bh_config::update(&dir, |c| c.apks.list_url.clear())
        .map_err(|e| e.to_string())?;
    if changed {
        let _ = app.emit("config-changed", &next);
    }
    Ok(())
}

#[tauri::command]
pub async fn download_apk(
    app: tauri::AppHandle,
    url: String,
    name: String,
    expected_size_bytes: Option<u64>,
) -> Result<String, String> {
    crate::apks::download_apk(&app, &url, &name, expected_size_bytes).await
}

#[tauri::command]
pub async fn install_apk(state: State<'_, AppState>, serial: String, path: String) -> Result<(), String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || install_blocking(runner.as_ref(), &serial, &path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn apk_package(path: String) -> Option<String> {
    tokio::task::spawn_blocking(move || {
        let aapt = find_aapt(RealSdkRunner::discover().ok()?.sdk_root())?;
        read_apk_package(&aapt, Path::new(&path)).ok()
    })
    .await
    .ok()
    .flatten()
}

pub(crate) fn install_blocking(runner: &bh_device::RealRunner, serial: &str, path: &str) -> Result<(), String> {
    let device = bh_device::AdbDevice::new(runner, serial);
    let package = RealSdkRunner::discover()
        .ok()
        .and_then(|sdk| find_aapt(sdk.sdk_root()))
        .and_then(|aapt| read_apk_package(&aapt, Path::new(&path)).ok());
    if let Some(package) = package {
        let _ = ApkInstaller::uninstall(&device, &package);
    }
    ApkInstaller::install_apk(&device, &path).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct ApksDirInfo {
    pub dir: String,
}

#[tauri::command]
pub async fn apks_download_dir(app: tauri::AppHandle) -> Result<ApksDirInfo, String> {
    let dir = crate::apks::resolve_apks_dir(&app)?;
    Ok(ApksDirInfo {
        dir: dir.to_string_lossy().to_string(),
    })
}

#[derive(serde::Serialize)]
pub struct LocalApk {
    pub name: String,
    pub size_bytes: u64,
    pub path: String,
}

#[tauri::command]
pub async fn list_local_apks(app: tauri::AppHandle) -> Result<Vec<LocalApk>, String> {
    let dir = crate::apks::resolve_apks_dir(&app)?;
    let mut files = Vec::new();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(e) => return Err(e.to_string()),
    };
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let meta = entry.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || bh_apks::is_partial_download(&entry.file_name().to_string_lossy()) {
            continue;
        }
        files.push(LocalApk {
            name: entry.file_name().to_string_lossy().to_string(),
            size_bytes: meta.len(),
            path: entry.path().to_string_lossy().to_string(),
        });
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

#[tauri::command]
pub async fn reveal_apks_dir(app: tauri::AppHandle) -> Result<(), String> {
    let dir = crate::apks::resolve_apks_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    tauri_plugin_opener::reveal_item_in_dir(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reveal_apk(app: tauri::AppHandle, name: String) -> Result<(), String> {
    let dir = crate::apks::resolve_apks_dir(&app)?;
    let safe = crate::apks::sanitize_file_name(&name)?;
    let path = dir.join(&safe);
    if !path.exists() {
        return Err(format!("local file not found: {name}"));
    }
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_apk(app: tauri::AppHandle, name: String) -> Result<(), String> {
    let dir = crate::apks::resolve_apks_dir(&app)?;
    let safe = crate::apks::sanitize_file_name(&name)?;
    let path = dir.join(&safe);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(format!("local file not found: {name}"))
        }
        Err(e) => Err(e.to_string()),
    }
}
