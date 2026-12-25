use bh_routes::discovery::{RouteConfigError, RouteFilesUpdate};
use crate::state::AppState;
use tauri::{Emitter, Manager, State};

pub(super) fn configured_route_files(app: &tauri::AppHandle) -> Result<Vec<String>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    bh_config::load(&dir)
        .map(|c| c.routes.files)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_routes(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<Vec<bh_routes::routes::RouteFileStatus>, String> {
    let files = configured_route_files(&app)?;
    Ok(state.refresh_routes(&files, false).await)
}

#[tauri::command]
pub async fn reload_routes(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<Vec<bh_routes::routes::RouteFileStatus>, String> {
    let files = configured_route_files(&app)?;
    Ok(state.refresh_routes(&files, true).await)
}

#[tauri::command]
pub async fn set_route_enabled(
    state: State<'_, AppState>,
    key: String,
    enabled: bool,
) -> Result<(), String> {
    bh_routes::routes::set_enabled(&state.routes, key, enabled);
    Ok(())
}

#[tauri::command]
pub async fn set_all_routes_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    bh_routes::routes::set_all_enabled(&state.routes, enabled);
    Ok(())
}

#[tauri::command]
pub async fn routes_health(
    state: State<'_, AppState>,
) -> Result<std::collections::BTreeMap<String, bh_routes::routes::Health>, String> {
    Ok(bh_routes::routes::health(&state.routes).await)
}

#[tauri::command]
pub async fn discover_routes(
    address: String,
    environment: Option<String>,
) -> Result<bh_routes::discovery::DiscoveryResult, bh_routes::discovery::DiscoverFailure> {
    bh_routes::discovery::discover(&address, environment.as_deref()).await
}

fn config_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, RouteConfigError> {
    app.path()
        .app_local_data_dir()
        .map_err(|e| RouteConfigError::Config {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn connect_route_file(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    path: String,
    replaces: Vec<String>,
) -> Result<RouteFilesUpdate, RouteConfigError> {
    let dir = config_dir(&app)?;
    let (update, config) = state.connect_route_file(&dir, &path, &replaces).await?;
    let _ = app.emit("config-changed", &config);
    Ok(update)
}

#[tauri::command]
pub async fn remove_route_file(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    path: String,
) -> Result<RouteFilesUpdate, RouteConfigError> {
    let dir = config_dir(&app)?;
    let (update, config) = state.remove_route_file(&dir, &path).await?;
    let _ = app.emit("config-changed", &config);
    Ok(update)
}
