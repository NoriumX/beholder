use super::controls::change_mocks;
use crate::state::{AgentState, AppState};
use bh_data::Answer;
use bh_proxy::{mocks, Mock};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Serialize, Deserialize)]
pub struct SavedMock {
    #[serde(flatten)]
    answer: Answer,
    #[serde(default)]
    devices: Vec<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    hits: u64,
}

impl SavedMock {
    fn mock(self) -> Result<Mock, String> {
        let mock = Mock { devices: self.devices, group: self.group, ..self.answer.mock(None)? };
        mock.validate()?;
        Ok(mock)
    }
}

fn allow_change(store: &bh_agent::AgentStore) -> Result<(), String> {
    if store.active_lab_runs() != 0 {
        return Err("Wait for the Lab run to finish before changing mocks.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn mocks_read(state: State<'_, AppState>) -> Result<Vec<SavedMock>, String> {
    let table = state.routes.read().map_err(|e| e.to_string())?;
    Ok(table.mocks.iter().map(|m| SavedMock {
        answer: Answer::from(&m.mock),
        devices: m.mock.devices.clone(),
        group: m.mock.group.clone(),
        hits: m.hits(),
    }).collect())
}

#[tauri::command]
pub fn mocks_save(app: tauri::AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, mocks: Vec<SavedMock>) -> Result<(), String> {
    allow_change(&agent.store)?;
    let ready = mocks.into_iter().map(SavedMock::mock).collect::<Result<Vec<_>, _>>()?;
    change_mocks(&app, &state, |list| ready.into_iter().try_for_each(|mock| mocks::put(list, mock)))
}

#[tauri::command]
pub fn mocks_enable(app: tauri::AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, ids: Vec<String>, enabled: bool) -> Result<(), String> {
    allow_change(&agent.store)?;
    change_mocks(&app, &state, |list| ids.iter().try_for_each(|id| mocks::set_enabled(list, id, enabled)))
}

#[tauri::command]
pub fn mocks_remove(app: tauri::AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, ids: Vec<String>) -> Result<(), String> {
    allow_change(&agent.store)?;
    change_mocks(&app, &state, |list| {
        ids.iter().for_each(|id| {
            mocks::remove(list, Some(id));
        });
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mocks_do_not_change_under_a_lab_run() {
        let store = std::sync::Arc::new(bh_agent::AgentStore::new(Default::default()));
        assert!(allow_change(&store).is_ok());
        store.try_start_lab_run(Some("emulator-5640"), json!({})).unwrap();
        assert!(allow_change(&store).unwrap_err().contains("Lab run"));
        store.finish_lab_run("emulator-5640");
        assert!(allow_change(&store).is_ok());
    }

    #[test]
    fn takes_what_the_screen_sends() {
        let sent = json!({
            "id": "v1-orders", "method": "GET", "path": "/v1/orders", "query": {}, "host": null, "body_contains": null,
            "status": 200, "json": "{\"orders\": []}", "lost": false, "then": [], "enabled": true,
            "devices": ["Pixel_9_QA"], "group": "No orders", "hits": 3
        });
        let mock = serde_json::from_value::<SavedMock>(sent.clone()).unwrap().mock().unwrap();
        assert_eq!((mock.devices, mock.group.as_deref(), mock.body), (vec!["Pixel_9_QA".to_string()], Some("No orders"), json!({"orders": []})));
        let mut bad = sent;
        bad["group"] = json!("");
        assert!(serde_json::from_value::<SavedMock>(bad).unwrap().mock().unwrap_err().contains("group"));
    }
}
