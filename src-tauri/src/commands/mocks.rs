use super::controls::change_mocks;
use crate::state::{AgentState, AppState};
use bh_data::Answer;
use bh_proxy::mocks;
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::State;

#[derive(Serialize)]
pub struct MockEntry {
    #[serde(flatten)]
    answer: Answer,
    hits: u64,
}

fn allow_change(store: &bh_agent::AgentStore) -> Result<(), String> {
    if store.active_lab_runs() != 0 {
        return Err("Wait for the Lab run to finish before changing mocks.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn mocks_read(state: State<'_, AppState>) -> Result<Vec<MockEntry>, String> {
    let table = state.routes.read().map_err(|e| e.to_string())?;
    Ok(table.mocks.iter().map(|m| MockEntry { answer: Answer::from(&m.mock), hits: m.hits.load(Ordering::Relaxed) }).collect())
}

#[tauri::command]
pub fn mock_save(app: tauri::AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, mock: Answer) -> Result<(), String> {
    allow_change(&agent.store)?;
    let mock = mock.mock(None)?;
    change_mocks(&app, &state, |list| mocks::put(list, mock))
}

#[tauri::command]
pub fn mock_enable(app: tauri::AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, id: String, enabled: bool) -> Result<(), String> {
    allow_change(&agent.store)?;
    change_mocks(&app, &state, |list| mocks::set_enabled(list, &id, enabled))
}

#[tauri::command]
pub fn mock_remove(app: tauri::AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, id: String) -> Result<(), String> {
    allow_change(&agent.store)?;
    change_mocks(&app, &state, |list| {
        mocks::remove(list, Some(&id));
        Ok(())
    })
}

#[tauri::command]
pub fn mocks_off(app: tauri::AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>) -> Result<(), String> {
    allow_change(&agent.store)?;
    change_mocks(&app, &state, |list| {
        list.iter_mut().for_each(|m| m.mock.enabled = false);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mocks_do_not_change_under_a_lab_run() {
        let store = std::sync::Arc::new(bh_agent::AgentStore::new(Default::default()));
        assert!(allow_change(&store).is_ok());
        store.try_start_lab_run(Some("emulator-5640"), serde_json::json!({})).unwrap();
        assert!(allow_change(&store).unwrap_err().contains("Lab run"));
        store.finish_lab_run("emulator-5640");
        assert!(allow_change(&store).is_ok());
    }
}
