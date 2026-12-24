use crate::state::AppState;
use bh_core::share::ShareLink;
use bh_routes::share::{self, JoinProgress, JoinStart, ShareFailure, SharePreview, ShareStatus};
use bh_core::share::Held;
use tauri::{Emitter, Manager, State};

pub const EVENT: &str = "share-changed";

fn config_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, ShareFailure> {
    app.path().app_local_data_dir().map_err(ShareFailure::config)
}

fn identity(state: &AppState, dir: &std::path::Path) -> Result<share::Identity, ShareFailure> {
    let mut identity = state.share.identity().unwrap_or_else(|| {
        let identity = share::load_identity(dir);
        state.share.set_identity(identity.clone());
        identity
    });
    if identity.device_key.is_none() {
        let key = share::ensure_device_key(dir)?;
        state.share.set_device_key(&key);
        identity.device_key = Some(key);
    }
    Ok(identity)
}

fn manager(app: &tauri::AppHandle) -> Option<std::sync::Arc<share::ShareManager>> {
    app.try_state::<AppState>().map(|state| state.share.clone())
}

pub async fn announce(app: &tauri::AppHandle) {
    if let Some(manager) = manager(app) {
        let _ = app.emit(EVENT, &manager.status(false).await);
    }
}

pub async fn reload_from_config(app: tauri::AppHandle, dir: std::path::PathBuf) {
    let (Some(manager), Ok(config)) = (manager(&app), bh_config::load_share(&dir)) else {
        return;
    };
    if manager.configure(&config).await {
        announce(&app).await;
    }
}

pub async fn refresh(app: &tauri::AppHandle) {
    if let Some(manager) = manager(app) {
        if manager.poll().await {
            announce(app).await;
        }
    }
}

pub async fn run(app: tauri::AppHandle) {
    let Ok(dir) = app.path().app_local_data_dir() else {
        return;
    };
    if let Some(manager) = manager(&app) {
        manager.set_identity(share::load_identity(&dir));
        manager.set_cache_dir(dir.clone());
    }
    reload_from_config(app.clone(), dir).await;
    loop {
        tokio::time::sleep(share::POLL_INTERVAL).await;
        refresh(&app).await;
    }
}

#[tauri::command]
pub async fn preview_share(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    link: String,
) -> Result<SharePreview, ShareFailure> {
    let parsed = share::parse_link(&link)?;
    let who = identity(&state, &config_dir(&app)?)?;
    share::preview(&parsed, &who).await
}

fn finish_join(
    app: &tauri::AppHandle,
    dir: &std::path::Path,
    link: &ShareLink,
    held: Held,
    country: Option<String>,
) -> Result<(), ShareFailure> {
    let Some(state) = app.try_state::<AppState>() else {
        return Ok(());
    };
    let chosen = held
        .manifest
        .gateway(country.as_deref())
        .map(|gateway| gateway.country.clone());
    let canonical = link.endpoint().root_url();
    bh_config::update_share(dir, |config| {
        config.link = canonical.clone();
        config.country = chosen.clone();
        config.enabled = true;
    })
    .map_err(ShareFailure::config)?;
    state.share.adopt(link, held, chosen, true);
    Ok(())
}

async fn drive_join(app: tauri::AppHandle, dir: std::path::PathBuf, id: u64) {
    let Some(manager) = manager(&app) else {
        return;
    };
    loop {
        tokio::time::sleep(share::JOIN_POLL_INTERVAL).await;
        match manager.poll_join(id).await {
            JoinProgress::Waiting => {}
            JoinProgress::Approved { link, country, held } => {
                let _ = finish_join(&app, &dir, &link, *held, country);
                announce(&app).await;
                return;
            }
            JoinProgress::Denied(_) => {
                announce(&app).await;
                return;
            }
            JoinProgress::Stale => return,
        }
    }
}

#[tauri::command]
pub async fn join_share(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    link: String,
    country: Option<String>,
) -> Result<ShareStatus, ShareFailure> {
    let dir = config_dir(&app)?;
    let parsed = share::parse_link(&link)?;
    let who = identity(&state, &dir)?;
    let held = share::fetch_for_join(&parsed.endpoint(), &who).await?;
    let chosen = held
        .manifest
        .gateway(country.as_deref())
        .map(|gateway| gateway.country.clone());
    match state.share.request_join(&parsed, held, chosen.clone()).await? {
        JoinStart::Approved(held) => finish_join(&app, &dir, &parsed, held, chosen)?,
        JoinStart::Waiting(id) => {
            tauri::async_runtime::spawn(drive_join(app.clone(), dir, id));
        }
        JoinStart::Denied => {}
    }
    let status = state.share.status(false).await;
    let _ = app.emit(EVENT, &status);
    Ok(status)
}

#[tauri::command]
pub async fn cancel_join(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<(), ShareFailure> {
    state.share.cancel_join();
    announce(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn leave_share(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<(), ShareFailure> {
    let dir = config_dir(&app)?;
    bh_config::update_share(&dir, |config| {
        config.link.clear();
        config.country = None;
    })
    .map_err(ShareFailure::config)?;
    state.share.leave();
    announce(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn set_share_enabled(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    enabled: bool,
) -> Result<(), ShareFailure> {
    let dir = config_dir(&app)?;
    bh_config::update_share(&dir, |config| config.enabled = enabled)
        .map_err(ShareFailure::config)?;
    state.share.set_enabled(enabled);
    announce(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn set_share_country(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    country: String,
) -> Result<(), ShareFailure> {
    let dir = config_dir(&app)?;
    state.share.set_country(&country)?;
    bh_config::update_share(&dir, |config| config.country = Some(country.clone()))
        .map_err(ShareFailure::config)?;
    announce(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn share_status(
    state: State<'_, AppState>,
    health: Option<bool>,
) -> Result<ShareStatus, ShareFailure> {
    Ok(state.share.status(health.unwrap_or(false)).await)
}
