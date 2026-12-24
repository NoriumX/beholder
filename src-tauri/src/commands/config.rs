use tauri::{Emitter, Manager};

#[tauri::command]
pub async fn get_config(app: tauri::AppHandle) -> Result<bh_config::UiConfig, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    bh_config::load(&dir).map_err(|e| e.to_string())
}

fn save_settings(
    dir: &std::path::Path,
    config: bh_config::UiConfig,
) -> Result<bh_config::UiConfig, String> {
    bh_config::update(dir, |current| {
        *current = bh_config::UiConfig {
            agent: current.agent.clone(),
            lab: bh_config::LabConfig {
                hidden_panels: current.lab.hidden_panels.clone(),
                ..config.lab
            },
            ..config
        };
    })
    .map(|(config, _)| config)
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_lab_panels(app: tauri::AppHandle, hidden: Vec<bh_config::LabPanel>) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (next, changed) = bh_config::update(&dir, |c| c.lab.hidden_panels = hidden)
        .map_err(|e| e.to_string())?;
    if changed {
        let _ = app.emit("config-changed", &next);
    }
    Ok(())
}

#[tauri::command]
pub async fn set_config(
    app: tauri::AppHandle,
    config: bh_config::UiConfig,
) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let config = save_settings(&dir, config)?;
    let _ = app.emit("config-changed", &config);
    Ok(())
}

#[tauri::command]
pub async fn set_accent_color(app: tauri::AppHandle, color: Option<String>) -> Result<(), String> {
    let normalized = bh_config::normalize_accent_color(color.as_deref())?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (next, changed) = bh_config::update(&dir, |c| c.colors.accent = normalized)
        .map_err(|e| e.to_string())?;
    if changed {
        let _ = app.emit("config-changed", &next);
    }
    Ok(())
}

#[tauri::command]
pub async fn reveal_config(app: tauri::AppHandle) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let path = bh_config::config_path(&dir);
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn saving_appearance_preserves_newer_agent_permissions() {
        let dir = std::env::temp_dir().join(bh_agent::generate_token());
        let mut appearance = bh_config::load(&dir).unwrap();
        bh_config::update(&dir, |c| {
            c.lab.hidden_panels = vec![bh_config::LabPanel::Agent];
            c.agent.enabled = false;
            c.agent.controls = vec!["capture".into()];
        }).unwrap();
        appearance.ui_font_size = 15;
        super::save_settings(&dir, appearance).unwrap();
        let saved = bh_config::load(&dir).unwrap();
        assert_eq!(saved.ui_font_size, 15);
        assert_eq!(saved.lab.hidden_panels, [bh_config::LabPanel::Agent]);
        assert!(!saved.agent.enabled);
        assert_eq!(saved.agent.controls, ["capture"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
