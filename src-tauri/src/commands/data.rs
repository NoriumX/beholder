use crate::state::{AgentState, AppState};
use bh_data::{Answer, Data, BASE};
use serde::Serialize;
use std::path::PathBuf;
use tauri::State;

#[derive(Serialize)]
pub struct DataFolder {
    dir: Option<String>,
    #[serde(flatten)]
    data: Data,
}

#[derive(Serialize)]
pub struct DataInUse {
    serial: String,
    stale: bool,
    #[serde(flatten)]
    report: bh_proxy::DataReport,
}

fn folder(agent: &AgentState) -> Result<PathBuf, String> {
    agent.store.lab_path().ok_or_else(|| "Choose a Lab folder first. Data files live inside it.".into())
}

fn state_of(name: &str) -> Option<&str> {
    (name != BASE).then_some(name)
}

fn refresh(session: &bh_proxy::DataSession, dir: &std::path::Path, edited: Option<&str>) -> Result<(), String> {
    let Some(name) = session.report().map(|r| r.name) else { return Ok(()) };
    if edited.is_some_and(|edited| edited != name) {
        return Ok(());
    }
    let (hosts, answers) = bh_data::resolve(dir, state_of(&name))?;
    session.update(hosts, answers)
}

fn allow_change(agent: &AgentState) -> Result<(), String> {
    if agent.store.active_lab_runs() != 0 {
        return Err("Wait for the Lab run to finish before changing the data on this phone.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn data_read(agent: State<'_, AgentState>) -> Result<DataFolder, String> {
    let Some(dir) = agent.store.lab_path() else {
        return Ok(DataFolder { dir: None, data: Data::default() });
    };
    tauri::async_runtime::spawn_blocking(move || DataFolder { data: bh_data::load(&dir), dir: Some(dir.display().to_string()) })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn data_in_use(app: State<'_, AppState>, agent: State<'_, AgentState>) -> Result<Option<DataInUse>, String> {
    let Some(report) = app.host_stats.data.report() else { return Ok(None) };
    let Some(serial) = app.active_serial.lock().await.clone() else { return Ok(None) };
    let fresh = folder(&agent).and_then(|dir| bh_data::resolve(&dir, state_of(&report.name)));
    let stale = !fresh.is_ok_and(|(hosts, answers)| app.host_stats.data.holds(&hosts, &answers));
    Ok(Some(DataInUse { serial, stale, report }))
}

#[tauri::command]
pub async fn data_use(app: State<'_, AppState>, agent: State<'_, AgentState>, state: Option<String>) -> Result<(), String> {
    allow_change(&agent)?;
    let _capturing = app.capture_lock.lock().await;
    if app.active_serial.lock().await.is_none() {
        return Err("Start a capture first. The data is used on the phone that is being captured.".into());
    }
    let (hosts, answers) = bh_data::resolve(&folder(&agent)?, state.as_deref())?;
    app.host_stats.data.load(state.as_deref().unwrap_or(BASE), hosts, answers)
}

#[tauri::command]
pub async fn data_stop(app: State<'_, AppState>, agent: State<'_, AgentState>) -> Result<(), String> {
    allow_change(&agent)?;
    app.host_stats.data.clear();
    Ok(())
}

#[tauri::command]
pub async fn data_save_hosts(app: State<'_, AppState>, agent: State<'_, AgentState>, hosts: Vec<String>) -> Result<(), String> {
    allow_change(&agent)?;
    let dir = folder(&agent)?;
    bh_data::save_hosts(&dir, &hosts)?;
    refresh(&app.host_stats.data, &dir, None)
}

#[tauri::command]
pub async fn data_save_answer(
    app: State<'_, AppState>,
    agent: State<'_, AgentState>,
    state: Option<String>,
    answer: Answer,
) -> Result<(), String> {
    allow_change(&agent)?;
    let dir = folder(&agent)?;
    bh_data::save_answer(&dir, state.as_deref(), &answer)?;
    refresh(&app.host_stats.data, &dir, state.as_deref())
}

#[tauri::command]
pub async fn data_remove_answer(app: State<'_, AppState>, agent: State<'_, AgentState>, state: Option<String>, id: String) -> Result<(), String> {
    allow_change(&agent)?;
    let dir = folder(&agent)?;
    bh_data::remove_answer(&dir, state.as_deref(), &id)?;
    refresh(&app.host_stats.data, &dir, state.as_deref())
}

#[tauri::command]
pub async fn data_create_state(agent: State<'_, AgentState>, title: String, group: String, about: String) -> Result<String, String> {
    bh_data::create_state(&folder(&agent)?, &title, &group, &about)
}

#[tauri::command]
pub async fn data_delete_state(app: State<'_, AppState>, agent: State<'_, AgentState>, name: String) -> Result<(), String> {
    if app.host_stats.data.report().is_some_and(|r| r.name == name) {
        return Err("This state is in use. Stop using it before deleting it.".into());
    }
    bh_data::delete_state(&folder(&agent)?, &name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_reaches_the_phone_that_uses_that_state_or_the_base() {
        let dir = std::env::temp_dir().join(format!("bh-data-commands-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        bh_data::save_hosts(&dir, &["qa.example.test".into()]).unwrap();
        let answer: Answer = serde_json::from_value(serde_json::json!({"id":"orders","method":"GET","path":"/orders","json":"[1]"})).unwrap();
        bh_data::save_answer(&dir, None, &answer).unwrap();
        let empty = bh_data::create_state(&dir, "Empty", "", "").unwrap();
        bh_data::save_answer(&dir, Some(&empty), &Answer { json: "[]".into(), ..answer.clone() }).unwrap();

        let session = bh_proxy::DataSession::default();
        let held = |state: Option<&str>| {
            let (hosts, answers) = bh_data::resolve(&dir, state).unwrap();
            session.holds(&hosts, &answers)
        };
        refresh(&session, &dir, None).unwrap();
        assert!(session.report().is_none());

        let (hosts, answers) = bh_data::resolve(&dir, Some(&empty)).unwrap();
        session.load(&empty, hosts, answers).unwrap();
        bh_data::save_answer(&dir, Some(&empty), &Answer { status: 404, ..answer.clone() }).unwrap();
        assert!(!held(Some(&empty)));
        refresh(&session, &dir, Some("other")).unwrap();
        assert!(!held(Some(&empty)));
        refresh(&session, &dir, Some(&empty)).unwrap();
        assert!(held(Some(&empty)));

        bh_data::save_answer(&dir, None, &Answer { id: "flags".into(), path: "/flags".into(), ..answer }).unwrap();
        refresh(&session, &dir, None).unwrap();
        assert!(held(Some(&empty)) && !held(None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
