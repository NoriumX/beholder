use super::{lab_dir, AgentState};
use crate::commands::restore::{execute, lab_script};
use bh_engine::{replay_recording, Decision, Plan};
use serde::Deserialize;
use tauri::State;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    file: String,
    revision: String,
    scenario: String,
}

fn evaluate(document: &str, selected: Option<Plan>) -> Result<Decision, String> {
    replay_recording(document.as_bytes(), selected)
}

#[tauri::command]
pub async fn lab_trace_yaml(document: String) -> Result<String, String> {
    bh_engine::yaml::trace(&document)
}

#[tauri::command]
pub async fn lab_replay_trace(
    agent: State<'_, AgentState>,
    document: String,
    catalog: Option<Selection>,
) -> Result<Decision, String> {
    if document.len() > bh_engine::LIMIT {
        return Err("Trace exceeds 4 MiB".into());
    }
    let selected = match catalog {
        Some(selection) => {
            let dir = lab_dir(&agent.store)?;
            Some(
                bh_agent::lab_catalog::load(&dir, &selection.file, &selection.revision)?
                    .replay_plan(&selection.scenario)?,
            )
        }
        None => None,
    };
    evaluate(&document, selected)
}

#[tauri::command]
pub fn lab_case_recording(
    agent: State<'_, AgentState>,
    epoch: Option<u64>,
    since: Option<u64>,
) -> Result<serde_json::Value, String> {
    agent.store.case_recording(epoch, since)
}

#[tauri::command]
pub async fn lab_case_document(document: String) -> Result<serde_json::Value, String> {
    let plan = match bh_engine::yaml::plan(&document) {
        Ok(plan) => plan,
        Err(error) => {
            let normalized = bh_engine::yaml::trace(&document)?;
            let trace: bh_engine::Trace = serde_json::from_str(&normalized).map_err(|_| error)?;
            trace.plan
        }
    };
    let file = bh_engine::yaml::write_plan(&plan)?;
    Ok(serde_json::json!({"plan":plan,"file":file}))
}

#[tauri::command]
pub async fn lab_case_replay(document: String, recording: String) -> Result<Decision, String> {
    let plan = bh_engine::yaml::plan(&document)?;
    let normalized = bh_engine::yaml::trace(&recording)?;
    match serde_json::from_str::<bh_engine::Trace>(&normalized) {
        Ok(mut trace) => {
            trace.plan = plan;
            bh_engine::replay(&trace)
        }
        Err(_) => bh_engine::replay_recording(normalized.as_bytes(), Some(plan)),
    }
}

#[tauri::command]
pub async fn lab_case_run(
    agent: State<'_, AgentState>,
    document: String,
    serial: String,
    app: String,
) -> Result<bh_engine::Run, String> {
    let plan = bh_engine::yaml::plan(&document)?;
    let store = agent.store.clone();
    tokio::task::spawn_blocking(move || {
        if store.mapping_session().is_some() {
            return Err("Stop Screen Map recording before using the live driver".into());
        }
        let mut driver = bh_engine::argent::Argent::new(&serial, &app)?;
        store.try_start_lab_run(Some(&serial), serde_json::json!({"phase":"case"}))?;
        let result = bh_engine::drive_until_stopped(plan, &mut driver, || {
            store.lab_run_stopped(&serial) || store.mapping_session().is_some()
        });
        store.finish_lab_run(&serial);
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn lab_case_stop(agent: State<'_, AgentState>, serial: String) {
    agent.store.update_lab_run_at(&serial, |run| {
        if run["phase"] == "case" {
            run["stopped"] = true.into();
        }
    });
}

#[tauri::command]
pub async fn lab_case_export(app: tauri::AppHandle, document: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let plan = bh_engine::yaml::plan(&document)?;
    let text = bh_engine::yaml::write_plan(&plan)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name("case.yaml")
        .add_filter("YAML", &["yaml", "yml"])
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    if !matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("yaml" | "yml")
    ) {
        return Err("Choose a YAML filename".into());
    }
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
pub async fn lab_retry_fixture(app: tauri::AppHandle, lost: u8) -> Result<serde_json::Value, String> {
    run_retry(lab_script(&app, "retry.mjs")?, lost).await
}

async fn run_retry(mut command: tokio::process::Command, lost: u8) -> Result<serde_json::Value, String> {
    if !(1..=3).contains(&lost) {
        return Err("Choose one to three interruptions.".into());
    }
    command.env_remove("NODE_OPTIONS").env_remove("NODE_PATH").arg(lost.to_string());
    tokio::time::timeout(std::time::Duration::from_secs(15), execute(command, || false))
        .await
        .map_err(|_| "Local retry fixture timed out.")?
        .map_err(|_| "Verify Node 24 with SQLite and access to loopback.".into())
}

#[tauri::command]
pub async fn lab_retry_export(app: tauri::AppHandle, lost: u8) -> Result<bool, String> {
    if !(1..=3).contains(&lost) {
        return Err("Choose one to three interruptions.".into());
    }
    let case = serde_json::json!({"version":1,"kind":"retry-fixture","lost":lost,"expectedRows":1});
    export(app, case.to_string(), "retry.json", "json").await
}

#[tauri::command]
pub async fn lab_review_export(app: tauri::AppHandle, document: String) -> Result<bool, String> {
    if document.len() > 24 * 1024 * 1024 {
        return Err("Review exceeds 24 MiB".into());
    }
    export(app, document, "comparison.html", "html").await
}

async fn export(app: tauri::AppHandle, document: String, name: &str, extension: &str) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(name)
        .add_filter(extension.to_uppercase(), &[extension])
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    save_review(&path, &document, extension)?;
    Ok(true)
}

fn save_review(path: &std::path::Path, document: &str, extension: &str) -> Result<(), String> {
    use std::io::Write;
    if path.extension().and_then(|s| s.to_str()) != Some(extension) {
        return Err(format!("Choose a .{extension} filename"));
    }
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path)
        .and_then(|mut file| file.write_all(document.as_bytes()))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_engine::Verdict;

    #[test]
    fn comparison_export_never_overwrites_a_review() {
        let file = std::env::temp_dir()
            .join(bh_agent::generate_token())
            .with_extension("html");
        assert!(save_review(&file.with_extension("js"), "invalid", "html").is_err());
        assert!(save_review(&file, "invalid", "json").is_err());
        save_review(&file, "first", "html").unwrap();
        assert!(save_review(&file, "second", "html").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");
        std::fs::remove_file(file).unwrap();
    }

    #[tokio::test]
    async fn synthetic_retry_checks_real_http_interruptions_and_independent_sqlite_counts() {
        let fixture = |lost| {
            let mut command = tokio::process::Command::new("node");
            command.arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/lab-pilot/retry.mjs"));
            run_retry(command, lost)
        };
        assert!(fixture(0).await.is_err());
        assert!(fixture(4).await.is_err());
        let (first, last) = tokio::join!(fixture(1), fixture(3));
        for (lost, result) in [(1, first.unwrap()), (3, last.unwrap())] {
            assert_eq!(result["control"]["rows"], serde_json::json!([1]));
            for strategy in ["perRequest", "perId"] {
                let trial = &result[strategy];
                assert_eq!(trial["requests"], lost + 1);
                assert_eq!(trial["interruptions"], lost);
                assert_eq!(trial["receiptMatched"], true);
                for i in 0..=lost {
                    assert_eq!(trial["rows"][i], if strategy == "perId" { 1 } else { i + 1 });
                }
            }
        }
    }

    #[tokio::test]
    async fn the_editor_preserves_the_order_check_when_replaying_evidence() {
        let source = include_str!("../../../../crates/bh-engine/tests/traces/order.json");
        let doc = lab_case_document(source.into()).await.unwrap();
        let yaml = doc["file"].as_str().unwrap();
        let result = lab_case_replay(yaml.to_string(), source.into())
            .await
            .unwrap();
        assert_eq!(result.verdict, Verdict::Fail);
        assert_eq!(result.timeline[0].committed, Some(2));
        let changed = lab_case_replay(
            yaml.replace("tap: \"submit\"", "tap: \"next\""),
            source.into(),
        )
        .await
        .unwrap();
        assert_eq!(changed.reason, "Unexpected input or target");
    }

    #[test]
    fn desktop_replays_the_same_traces_as_the_cli() {
        for (document, expected) in [
            (
                include_str!("../../../../crates/bh-engine/tests/traces/cart.json"),
                Verdict::Pass,
            ),
            (
                include_str!("../../../../crates/bh-engine/tests/traces/already-met.json"),
                Verdict::Fail,
            ),
            (
                include_str!("../../../../crates/bh-engine/tests/traces/split.json"),
                Verdict::Fail,
            ),
        ] {
            let embedded = evaluate(document, None).unwrap();
            assert_eq!(embedded.verdict, expected);
            let mut value: serde_json::Value = serde_json::from_str(document).unwrap();
            let plan =
                serde_json::from_value(value.as_object_mut().unwrap().remove("plan").unwrap())
                    .unwrap();
            let selected = evaluate(&value.to_string(), Some(plan)).unwrap();
            assert_eq!(embedded, selected);
        }
    }
}
