use crate::state::AgentState;
use bh_agent::AgentStore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{Manager, State};
use tokio::process::Command;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    source: String,
    variant: String,
    serial: String,
    pin: String,
    job: String,
}

impl Selection {
    fn validate(&self) -> Result<(), String> {
        let case = |s: &str| matches!(s, "server" | "loss" | "control");
        if !case(&self.source)
            || !case(&self.variant)
            || (self.source == "server") != (self.variant == "server")
            || !bh_device::is_emulator_serial(&self.serial)
            || self.job.len() != 36
            || self.pin.len() != 64
            || !self.pin.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err("Reopen the saved draft and choose a compatible target.".into());
        }
        Ok(())
    }
}

pub(super) fn lab_script(app: &tauri::AppHandle, name: &str) -> Result<Command, String> {
    let bundled = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("lab-pilot").join(name);
    let script = if cfg!(debug_assertions) && !bundled.is_file() {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/lab-pilot").join(name)
    } else {
        bundled
    };
    if !script.is_file() {
        return Err("The bundled Lab script is unavailable.".into());
    }
    let mut command = Command::new("node");
    command.arg(script);
    Ok(command)
}

pub(super) fn pilot(app: &tauri::AppHandle, action: &str, dir: &Path) -> Result<Command, String> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("The selected run folder is unavailable.".into());
    }
    let mut command = lab_script(app, "states.mjs")?;
    command.arg(action).arg(dir);
    if std::env::var_os("BEHOLDER_ENGINE").is_none() {
        if let Ok(exe) = std::env::current_exe() {
            let engine = exe.with_file_name("bh-engine");
            if engine.is_file() {
                command.env("BEHOLDER_ENGINE", engine);
            }
        }
    }
    Ok(command)
}

pub(super) async fn execute(mut cmd: Command, stop: impl Fn() -> bool) -> Result<Value, String> {
    use std::process::Stdio;
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Cannot start the local Node checkout pilot. {e}"))?;
    let mut input = child.stdin.take();
    let mut task = std::pin::pin!(child.wait_with_output());
    let result = loop {
        tokio::select! {
            output = &mut task => break output.map_err(|e| e.to_string())?,
            _ = tokio::time::sleep(Duration::from_millis(100)), if input.is_some() => {
                if stop() {
                    drop(input.take());
                }
            }
        }
    };
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_string());
    }
    serde_json::from_slice(&result.stdout).map_err(|_| "Invalid checkout pilot response.".into())
}

#[tauri::command]
pub async fn lab_saved_states(app: tauri::AppHandle, dir: PathBuf) -> Result<Value, String> {
    execute(pilot(&app, "inspect", &dir)?, || false).await
}

async fn run(store: &AgentStore, selection: &Selection, cmd: Command) -> Result<Value, String> {
    selection.validate()?;
    if store.mapping_session().is_some() {
        return Err("Stop Screen Map recording before restoring a draft.".into());
    }
    let serial = &selection.serial;
    store.try_start_lab_run(
        Some(serial),
        json!({"phase":"restore", "exclusive":true, "job":selection.job}),
    )?;
    let result = execute(cmd, || {
        store.lab_run_stopped(serial) || store.mapping_session().is_some()
    })
    .await;
    store.finish_lab_run(serial);
    result
}

#[tauri::command]
pub async fn lab_restore_state(
    app: tauri::AppHandle,
    agent: State<'_, AgentState>,
    dir: PathBuf,
    selection: Selection,
) -> Result<Value, String> {
    let mut cmd = pilot(&app, "restore", &dir)?;
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("lab-restores");
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    cmd.arg(serde_json::to_string(&selection).map_err(|e| e.to_string())?)
        .arg(root);
    run(&agent.store, &selection, cmd).await
}

#[tauri::command]
pub fn lab_restore_stop(agent: State<'_, AgentState>, serial: String, job: String) {
    agent.store.update_lab_run_at(&serial, |run| {
        if run["phase"] == "restore" && run["job"] == job {
            run["stopped"] = true.into();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drafts_with_the_same_prefix_can_share_a_target() {
        let mut choice = Selection {
            source: "control".into(),
            variant: "loss".into(),
            serial: "emulator-5642".into(),
            pin: "a".repeat(64),
            job: "x".repeat(36),
        };
        choice.validate().unwrap();
        choice.variant = "server".into();
        assert!(choice.validate().is_err());
        choice.variant = "empty".into();
        assert!(choice.validate().is_err());
        choice.variant = "control".into();
        choice.serial = "physical".into();
        assert!(choice.validate().is_err());
    }

    #[tokio::test]
    async fn a_failed_launch_releases_only_its_own_reservation() {
        let store = AgentStore::new(Default::default());
        let choice = Selection {
            source: "control".into(),
            variant: "control".into(),
            serial: "emulator-5642".into(),
            pin: "a".repeat(64),
            job: "x".repeat(36),
        };
        store
            .try_start_lab_run(Some("emulator-5640"), json!({}))
            .unwrap();
        let missing = || Command::new("beholder-no-such-restore-runner");
        assert!(run(&store, &choice, missing())
            .await
            .unwrap_err()
            .contains("already in progress"));
        assert_eq!(store.active_lab_runs(), 1);
        store.finish_lab_run("emulator-5640");
        assert!(run(&store, &choice, missing())
            .await
            .unwrap_err()
            .contains("Cannot start"));
        assert_eq!(store.active_lab_runs(), 0);
    }
}
