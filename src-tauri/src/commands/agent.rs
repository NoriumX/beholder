use std::path::Path;
use tauri::{Emitter, Manager, State};

#[tauri::command(async)]
pub fn metrics_report(
    agent: State<'_, crate::state::AgentState>,
    device: Option<String>,
    screen: Option<String>,
    range: Option<(f64, f64)>,
    last_ms: Option<f64>,
) -> Result<bh_agent::metrics::Report, String> {
    agent.store.metrics(&bh_agent::metrics::Query { device, screen, range, last_ms, series: true })
}

#[tauri::command]
pub fn metrics_clear(agent: State<'_, crate::state::AgentState>) {
    agent.store.clear_metrics();
}

#[tauri::command]
pub fn agent_pin_request(agent: State<'_, crate::state::AgentState>, id: u64) -> Result<(), String> {
    agent.store.pin_request(id);
    Ok(())
}

#[tauri::command]
pub fn agent_sync_snapshots(
    agent: State<'_, crate::state::AgentState>,
    list: String,
) -> Result<(), String> {
    let parsed: serde_json::Value =
        serde_json::from_str(&list).map_err(|e| format!("invalid snapshots json: {e}"))?;
    agent.store.set_snapshots(parsed);
    Ok(())
}

#[tauri::command]
pub fn agent_unpin_request(
    agent: State<'_, crate::state::AgentState>,
    id: u64,
) -> Result<(), String> {
    agent.store.unpin_request(id);
    Ok(())
}

#[tauri::command]
pub fn agent_pin_log(
    agent: State<'_, crate::state::AgentState>,
    line: bh_console::LogLine,
) -> Result<(), String> {
    agent.store.pin_log(line);
    Ok(())
}

#[tauri::command]
pub fn agent_clear_pins(agent: State<'_, crate::state::AgentState>) -> Result<(), String> {
    agent.store.clear_pins();
    Ok(())
}

#[tauri::command]
pub fn agent_set_focus_app(
    agent: State<'_, crate::state::AgentState>,
    package: Option<String>,
) -> Result<(), String> {
    agent.store.set_focus_app(package);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AgentConnectionsStatus {
    pub enabled: bool,
    pub active: u64,
    pub last_seen_ms: Option<u64>,
    pub total: u64,
    pub recent: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct AgentBridgeStatus {
    pub enabled: bool,
    pub port: Option<u16>,
    pub discovery_path: String,
    pub focus_app: Option<String>,
    pub pins_count: u64,
    pub mcp_command: String,
    pub permissions: Vec<String>,
    pub tools: Vec<bh_agent::ToolSpec>,
    pub connections: AgentConnectionsStatus,
}

const AGENT_RECENT_WINDOW_MS: u64 = 60_000;

fn host_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn connections_status(
    conn: bh_agent::AgentConnections,
    enabled: bool,
    now_ms: u64,
) -> AgentConnectionsStatus {
    let recent = enabled
        && (conn.active > 0
            || conn
                .last_seen_ms
                .map_or(false, |seen| now_ms.saturating_sub(seen) < AGENT_RECENT_WINDOW_MS));
    AgentConnectionsStatus {
        enabled,
        active: conn.active,
        last_seen_ms: conn.last_seen_ms,
        total: conn.total,
        recent,
    }
}

fn set_permission(
    dir: &Path,
    permission: &str,
    allowed: bool,
) -> Result<(bh_config::UiConfig, bool), String> {
    if !bh_agent::catalog().iter().any(|tool| tool.permission == Some(permission)) {
        return Err("Unknown agent permission".into());
    }
    bh_config::update(dir, |config| {
        let agent = &mut config.agent;
        if permission == "lab_runs" {
            agent.lab_runs = allowed;
        } else if !allowed {
            agent.controls.retain(|name| name != permission);
        } else if !agent.controls.iter().any(|name| name == permission) {
            agent.controls.push(permission.into());
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn agent_set_permission(
    app: tauri::AppHandle,
    permission: String,
    allowed: bool,
) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (config, changed) = set_permission(&dir, &permission, allowed)?;
    if changed {
        let _ = app.emit("config-changed", &config);
    }
    Ok(())
}

#[tauri::command]
pub async fn agent_set_enabled(
    app: tauri::AppHandle,
    agent: State<'_, crate::state::AgentState>,
    enabled: bool,
) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (cfg, changed) = bh_config::update(&dir, |c| c.agent.enabled = enabled)
        .map_err(|e| e.to_string())?;
    sync_enabled(&agent, &cfg.agent).await?;
    if changed {
        let _ = app.emit("config-changed", &cfg);
    }
    Ok(())
}

pub(crate) async fn sync_enabled(
    agent: &crate::state::AgentState, cfg: &bh_config::AgentConfig,
) -> Result<(), String> {
    let mut server = agent.server.lock().await;
    if cfg.enabled {
        if server.is_none() {
            let handle = bh_agent::serve_with(
                agent.store.clone(),
                &cfg.bind,
                &agent.token,
                Some(bh_agent::discovery_path()),
            )
            .await
            .map_err(|e| e.to_string())?;
            *server = Some(handle);
        }
    } else if let Some(handle) = server.take() {
        handle.shutdown().await;
        let _ = std::fs::remove_file(bh_agent::discovery_path());
    }
    Ok(())
}

#[tauri::command]
pub async fn agent_bridge_status(
    app: tauri::AppHandle,
    agent: State<'_, crate::state::AgentState>,
) -> Result<AgentBridgeStatus, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let saved = bh_config::load(&dir).map_err(|e| e.to_string())?.agent;
    let server = agent.server.lock().await;
    let enabled = server.is_some();
    Ok(AgentBridgeStatus {
        enabled,
        port: server.as_ref().map(|h| h.port),
        discovery_path: bh_agent::discovery_path().display().to_string(),
        focus_app: agent.store.focus_app(),
        pins_count: agent.store.pins_count() as u64,
        mcp_command: resolve_mcp_binary(),
        permissions: bh_agent::tools::configured_permissions(saved.controls, saved.lab_runs),
        tools: bh_agent::catalog().to_vec(),
        connections: connections_status(agent.store.connections(), enabled, host_now_ms()),
    })
}

pub fn spawn_agent_connections_task(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(agent_connections_loop(app));
}

async fn agent_connections_loop(app: tauri::AppHandle) {
    let mut last: Option<AgentConnectionsStatus> = None;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let Some(agent) = app.try_state::<crate::state::AgentState>() else {
            continue;
        };
        let enabled = agent.server.lock().await.is_some();
        let status = connections_status(agent.store.connections(), enabled, host_now_ms());
        if last.as_ref() != Some(&status) {
            let _ = app.emit("agent-connections", &status);
            last = Some(status);
        }
    }
}

fn resolve_mcp_binary() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("beholder-mcp");
            if sibling.is_file() {
                return sibling.display().to_string();
            }
            let sibling_exe = dir.join("beholder-mcp.exe");
            if sibling_exe.is_file() {
                return sibling_exe.display().to_string();
            }
        }
    }
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    for profile in ["release", "debug"] {
        let candidate = target.join(profile).join("beholder-mcp");
        if candidate.is_file() {
            return candidate
                .canonicalize()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| candidate.display().to_string());
        }
    }
    "beholder-mcp".into()
}

#[tauri::command]
pub async fn agent_mcp_config() -> Result<String, String> {
    let snippet = serde_json::json!({
        "mcpServers": {
            "beholder": { "command": resolve_mcp_binary() }
        }
    });
    serde_json::to_string_pretty(&snippet).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct ScreenMapApps {
    pub apps: Vec<bh_agent::AppSummary>,
    pub sessions: Vec<bh_agent::SessionRow>,
}

#[tauri::command]
pub async fn screenmap_apps(agent: State<'_, crate::state::AgentState>) -> Result<ScreenMapApps, String> {
    let store = agent.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (apps, sessions) = store.screenmap_apps();
        ScreenMapApps { apps, sessions }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn screenmap_current(
    agent: State<'_, crate::state::AgentState>,
    app: Option<String>,
) -> Result<bh_agent::ScreenMapStatus, String> {
    let store = agent.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.screenmap_status(app.as_deref()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn screenmap_save(
    handle: tauri::AppHandle,
    agent: State<'_, crate::state::AgentState>,
    path: String,
    app: Option<String>,
) -> Result<String, String> {
    let store = agent.store.clone();
    let screens = handle.path().app_local_data_dir().ok().map(|dir| crate::screenshots::screens_dir(&dir));
    tauri::async_runtime::spawn_blocking(move || {
        let map = store.screenmap_status(app.as_deref()).map;
        let saved = bh_screenmap::save(std::path::Path::new(&path), map).map_err(|e| e.to_string())?;
        if let Some(dir) = screens {
            let names = saved.map.screens.iter().map(|s| s.name.as_str());
            bh_screenmap::screens::export(&dir, &saved.map.app, names, &saved.path).map_err(|e| e.to_string())?;
        }
        Ok(saved.path.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn screenmap_reset(
    handle: tauri::AppHandle,
    agent: State<'_, crate::state::AgentState>,
    app: String,
) -> Result<(), String> {
    let store = agent.store.clone();
    let screens = handle.path().app_local_data_dir().ok().map(|dir| crate::screenshots::screens_dir(&dir));
    tauri::async_runtime::spawn_blocking(move || {
        store.screenmap_reset(&app)?;
        if let Some(dir) = screens {
            let folder = bh_screenmap::screens::screen_file(&dir, &app, "x");
            if let Some(folder) = folder.parent().filter(|f| f.starts_with(&dir) && *f != dir) {
                match std::fs::remove_dir_all(folder) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("cannot remove {}: {e}", folder.display())),
                }
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn screenmap_requests(
    agent: State<'_, crate::state::AgentState>,
    app: String,
    screen: String,
) -> Result<Vec<u64>, String> {
    let store = agent.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.screenmap_requests(&app, &screen))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn screenmap_screen(app: tauri::AppHandle, map_app: String, name: String) -> Result<Option<String>, String> {
    use base64::Engine;
    let dir = crate::screenshots::screens_dir(&app.path().app_local_data_dir().map_err(|e| e.to_string())?);
    Ok(bh_screenmap::screens::read(&dir, &map_app, &name)
        .map(|bytes| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
}

#[cfg(test)]
mod tests {
    use super::{connections_status, set_permission, AgentConnectionsStatus};

    #[test]
    fn toggling_permissions_only_updates_the_selected_grant() {
        let dir = std::env::temp_dir().join(bh_agent::generate_token());
        std::fs::create_dir_all(&dir).unwrap();
        let file = bh_config::config_path(&dir);
        let initial = "# team settings\n[agent]\nenabled = false\ncontrols = ['console', 'future']\n[lab]\ndir = 'lab'\n";
        std::fs::write(&file, initial).unwrap();
        for invalid in ["", "*", "unknown", "enabled"] {
            assert!(set_permission(&dir, invalid, true).is_err());
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), initial);
        assert!(set_permission(&dir, "database", true).unwrap().1);
        assert!(!set_permission(&dir, "database", true).unwrap().1);
        let (next, _) = set_permission(&dir, "lab_runs", true).unwrap();
        assert_eq!(next.agent.controls, ["console", "future", "database"]);
        assert!(!next.agent.enabled);
        assert!(next.agent.lab_runs);
        set_permission(&dir, "console", false).unwrap();
        set_permission(&dir, "lab_runs", false).unwrap();
        let saved = bh_config::load(&dir).unwrap();
        assert!(!saved.agent.lab_runs);
        assert_eq!(saved.agent.controls, ["future", "database"]);
        assert_eq!(saved.lab.dir.as_deref(), Some("lab"));
        assert!(std::fs::read_to_string(file).unwrap().contains("# team settings"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    use bh_agent::AgentConnections;

    #[test]
    fn connections_status_marks_in_flight_and_recent_activity() {
        let now = 10_000_000;
        let in_flight = AgentConnections {
            active: 2,
            last_seen_ms: Some(now - 500),
            total: 7,
        };
        assert_eq!(
            connections_status(in_flight, true, now),
            AgentConnectionsStatus {
                enabled: true,
                active: 2,
                last_seen_ms: Some(now - 500),
                total: 7,
                recent: true,
            }
        );
        let fresh = AgentConnections { active: 0, last_seen_ms: Some(now - 30_000), total: 7 };
        assert!(connections_status(fresh, true, now).recent);
    }

    #[test]
    fn connections_status_expires_stale_activity() {
        let now = 10_000_000;
        let stale = AgentConnections { active: 0, last_seen_ms: Some(now - 61_000), total: 7 };
        let status = connections_status(stale, true, now);
        assert!(!status.recent);
        assert_eq!(status.total, 7);
    }

    #[test]
    fn connections_status_never_reports_recent_when_disabled() {
        let now = 10_000_000;
        let live = AgentConnections { active: 1, last_seen_ms: Some(now), total: 1 };
        assert!(!connections_status(live, false, now).recent);
    }

    #[test]
    fn connections_status_defaults_to_not_recent_without_activity() {
        let status = connections_status(AgentConnections::default(), true, 10_000_000);
        assert!(!status.recent);
        assert_eq!(status.last_seen_ms, None);
    }
}
