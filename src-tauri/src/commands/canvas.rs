use super::uitree::png_size;
use crate::state::{AgentState, AppState};
use base64::Engine;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::State;
use tokio::process::Command;

pub mod video;
pub mod control;

#[derive(Debug, PartialEq, Serialize)]
pub struct Emulator {
    serial: String,
    transport: String,
    model: String,
}

fn parse_devices(output: &str) -> Vec<Emulator> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let serial = fields.next()?;
            serial.strip_prefix("emulator-")?.parse::<u16>().ok()?;
            if fields.next()? != "device" {
                return None;
            }
            let mut model = String::new();
            let mut transport = None;
            for field in fields {
                if let Some(name) = field.strip_prefix("model:") {
                    model = name.replace('_', " ");
                }
                if let Some(id) = field.strip_prefix("transport_id:") {
                    transport = id.parse::<u64>().ok().filter(|id| *id > 0);
                }
            }
            Some(Emulator {
                serial: serial.into(),
                transport: transport?.to_string(),
                model,
            })
        })
        .collect()
}

async fn adb(path: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new(path);
    cmd.args(args).kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(5), cmd.output())
        .await
        .map_err(|_| format!("adb {} timed out", args.join(" ")))?
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "adb {}\n{}{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(output.stdout)
}

async fn devices(path: &Path) -> Result<Vec<Emulator>, String> {
    let bytes = adb(path, &["devices", "-l"]).await?;
    Ok(parse_devices(&String::from_utf8_lossy(&bytes)))
}

async fn connected(path: &Path, serial: &str, transport: &str) -> Result<bool, String> {
    Ok(devices(path)
        .await?
        .iter()
        .any(|d| d.serial == serial && d.transport == transport))
}

#[tauri::command]
pub async fn canvas_observe(
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    serial: String,
    transport: String,
    since: u64,
) -> Result<Option<Value>, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    if !connected(runner.adb_path(), &serial, &transport).await? {
        return Ok(None);
    }
    Ok(Some(serde_json::json!({
        "run": agent.store.observed_lab_run(&serial, since),
        "requests": agent.store.observed_requests(&serial, since, 20),
    })))
}

#[tauri::command]
pub async fn canvas_stop_run(
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    serial: String,
    transport: String,
    run_id: u64,
    started_at: u64,
) -> Result<(), String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    if !connected(runner.adb_path(), &serial, &transport).await? {
        return Err("The emulator connection changed".into());
    }
    if let Some(pid) = agent.store.stop_observed_run(&serial, run_id, started_at)? {
        bh_agent::lab::stop(pid);
    }
    Ok(())
}

#[tauri::command]
pub async fn canvas_devices(state: State<'_, AppState>) -> Result<Vec<Emulator>, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    devices(runner.adb_path()).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    captured_at: u64,
    src: String,
    width: u32,
    height: u32,
    build: Option<String>,
    run: Option<Value>,
    requests: Vec<Value>,
}

async fn read_frame(
    path: &Path,
    serial: &str,
    transport: &str,
    get_build: bool,
) -> Result<Option<Frame>, String> {
    if !connected(path, serial, transport).await? {
        return Ok(None);
    }
    let build = if get_build {
        adb(
            path,
            &["-t", transport, "shell", "getprop", "ro.build.display.id"],
        )
        .await
        .ok()
        .map(|b| String::from_utf8_lossy(&b).trim().to_owned())
        .filter(|s| !s.is_empty())
    } else {
        None
    };
    let captured_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let bytes = adb(path, &["-t", transport, "exec-out", "screencap", "-p"]).await?;
    if !connected(path, serial, transport).await? {
        return Ok(None);
    }
    let (width, height) = png_size(&bytes).ok_or_else(|| {
        let output = String::from_utf8_lossy(&bytes[..bytes.len().min(500)]);
        format!("adb -t {transport} exec-out screencap -p returned an invalid image\n{output}")
    })?;
    let src = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    );
    Ok(Some(Frame {
        captured_at,
        src,
        width,
        height,
        build,
        run: None,
        requests: vec![],
    }))
}

#[tauri::command]
pub async fn canvas_frame(
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    serial: String,
    transport: String,
    since: u64,
    get_build: bool,
) -> Result<Option<Frame>, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let Some(mut frame) = read_frame(runner.adb_path(), &serial, &transport, get_build).await?
    else {
        return Ok(None);
    };
    frame.run = agent.store.observed_lab_run(&serial, since);
    frame.requests = agent.store.observed_requests(&serial, since, 20);
    Ok(Some(frame))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_online_emulators_with_a_transport_are_selectable() {
        let list = "List of devices attached\nphone device transport_id:3\nemulator-5554 offline transport_id:1\n\
            emulator-5556 device model:Pixel_6 transport_id:12\nemulator-5558 device\n\
            emulator-5560 device transport_id:0\nemulator-test device transport_id:8";
        assert_eq!(
            parse_devices(list),
            [Emulator {
                serial: "emulator-5556".into(),
                transport: "12".into(),
                model: "Pixel 6".into()
            }]
        );
    }
}
