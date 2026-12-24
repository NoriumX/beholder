pub use bh_apks::*;
use std::path::PathBuf;

pub fn resolve_apks_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let cfg = bh_config::load(&dir).map_err(|e| e.to_string())?;
    let default_dir = dir.join("apks");
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    effective_download_dir(&home, &default_dir, &cfg.apks)
}

pub async fn download_apk(
    app: &tauri::AppHandle,
    url: &str,
    name: &str,
    expected_size_bytes: Option<u64>,
) -> Result<String, String> {
    use tauri::Emitter;

    sanitize_file_name(name)?;
    let dir = resolve_apks_dir(app)?;
    bh_apks::download_apk(&dir, url, name, expected_size_bytes, |progress| {
        let _ = app.emit("apk-download-progress", progress);
    })
    .await
}
