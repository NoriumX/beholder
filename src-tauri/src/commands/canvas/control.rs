use super::{connected, AgentState, AppState};
use bh_agent::{AgentStore, LabSlot};
use bh_device::CommandRunner;
use bh_engine::argent::{Argent, TapTarget};
use bh_engine::{Ack, Action, Driver};
use serde::Deserialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{Manager, State, WebviewWindow};

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    serial: String,
    transport: String,
    since: u64,
    app: String,
    target: String,
}

#[derive(Clone)]
struct Grant {
    token: String,
    selection: Selection,
    until: Instant,
    target: TapTarget,
}

#[derive(Default, Clone)]
pub struct Controls(Arc<Mutex<Option<Grant>>>);

impl Controls {
    fn revoke(&self, token: &str) {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_some_and(|g| g.token == token) {
            *slot = None;
        }
    }

    fn check(&self, token: &str, selection: &Selection, consume: bool) -> Result<Grant, String> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let grant = slot
            .as_ref()
            .filter(|g| g.token == token && g.selection == *selection && Instant::now() < g.until)
            .ok_or("The preview expired or the selected device changed")?
            .clone();
        if consume {
            *slot = None;
        }
        Ok(grant)
    }
}

struct Reservation(LabSlot);

impl Drop for Reservation {
    fn drop(&mut self) {
        self.0.finish();
    }
}

fn reserve(
    store: Arc<AgentStore>,
    device: &Selection,
    frame: u64,
    now: u64,
) -> Result<Reservation, String> {
    if frame < device.since || frame > now || now - frame >= 3000 {
        return Err("Wait for a fresh screen".into());
    }
    if store.mapping_session().is_some() || store.device_busy(&device.serial) {
        return Err("Stop mapping or finish the active device run first".into());
    }
    store.try_start_lab_run(Some(&device.serial), serde_json::json!({"phase":"canvas"}))?;
    Ok(Reservation(LabSlot::new(store, Some(&device.serial))))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn available(slot: &LabSlot, device: &Selection, window: &WebviewWindow) -> Result<(), String> {
    let dir = window
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?;
    if !bh_config::load(&dir)
        .map_err(|e| e.to_string())?
        .lab
        .canvas_taps
    {
        return Err("Manual taps are disabled in config.toml".into());
    }
    if slot.stopped()
        || slot.device_taken(&device.serial)
        || slot.mapping_session().is_some()
        || !window.is_focused().unwrap_or(false)
    {
        return Err("Canvas no longer controls this device".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn canvas_preview_tap(
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    controls: State<'_, Controls>,
    window: WebviewWindow,
    device: Selection,
    frame: u64,
) -> Result<serde_json::Value, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    if !connected(runner.adb_path(), &device.serial, &device.transport).await? {
        return Err("The emulator connection changed".into());
    }
    let reservation = reserve(agent.store.clone(), &device, frame, now())?;
    let controls = controls.inner().clone();
    tokio::task::spawn_blocking(move || {
        available(&reservation.0, &device, &window)?;
        let mut driver = Argent::new(&device.serial, &device.app)?;
        driver.observe(Instant::now() + Duration::from_secs(5))?;
        let target = driver.target(&device.target)?;
        available(&reservation.0, &device, &window)?;
        let token = bh_agent::generate_token();
        let preview = serde_json::json!({"token":token,"label":target.label});
        *controls.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Grant {
            token,
            selection: device,
            target,
            until: Instant::now() + Duration::from_secs(10),
        });
        Ok(preview)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn canvas_cancel_tap(controls: State<'_, Controls>, token: String) {
    controls.revoke(&token);
}

#[tauri::command]
pub async fn canvas_confirm_tap(
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    controls: State<'_, Controls>,
    window: WebviewWindow,
    device: Selection,
    frame: u64,
    token: String,
) -> Result<(), String> {
    let controls = controls.inner().clone();
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let grant = controls.check(&token, &device, false)?;
    let reservation = reserve(agent.store.clone(), &device, frame, now())?;
    tokio::task::spawn_blocking(move || {
        let slot = &reservation.0;
        available(slot, &device, &window)?;
        let mut driver = Argent::new(&device.serial, &device.app)?;
        let until = grant.until.min(Instant::now() + Duration::from_secs(5));
        driver.observe(until)?;
        if driver.target(&device.target)? != grant.target {
            return Err("Target moved or changed. Preview it again.".into());
        }
        let ack = driver.send_checked(&Action::Tap(device.target.clone()), until, || {
            let serial = runner
                .run(&["-t", &device.transport, "get-serialno"])
                .map_err(|e| e.to_string())?;
            if !serial.success || serial.stdout.trim() != device.serial {
                return Err(format!(
                    "Emulator connection changed. adb -t {} get-serialno\n{}{}",
                    device.transport, serial.stdout, serial.stderr
                ));
            }
            if now().saturating_sub(frame) >= 3000 {
                return Err("The selected screen is stale. Preview it again.".into());
            }
            available(slot, &device, &window)?;
            controls.check(&token, &device, true)?;
            Ok(())
        })?;
        if ack != Ack::Confirmed {
            return Err("Unconfirmed tap. Inspect the device before sending another input.".into());
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection() -> Selection {
        Selection {
            serial: "emulator-5554".into(),
            transport: "12".into(),
            since: 10,
            app: "dev.example".into(),
            target: "add".into(),
        }
    }

    #[test]
    fn input_needs_a_fresh_frame_and_exclusive_access() {
        let store = Arc::new(AgentStore::new(bh_agent::AgentLimits::default()));
        let device = selection();
        for (frame, now) in [(9, 100), (101, 100), (10, 3010)] {
            assert!(reserve(store.clone(), &device, frame, now).is_err());
        }
        let slot = reserve(store.clone(), &device, 15, 100).unwrap();
        assert!(reserve(store.clone(), &device, 15, 100).is_err());
        drop(slot);
        assert!(!store.device_busy(&device.serial));
        store
            .try_start_lab_run(Some(&device.serial), serde_json::json!({"phase":"test"}))
            .unwrap();
        assert!(reserve(store.clone(), &device, 15, 100).is_err());
    }

    #[test]
    fn a_preview_cannot_be_transferred_reused_or_sent_after_revocation() {
        let controls = Controls::default();
        let device = selection();
        let issue = |until| {
            *controls.0.lock().unwrap() = Some(Grant {
                token: "first".into(),
                selection: device.clone(),
                until,
                target: TapTarget {
                    label: "Add".into(),
                    point: (0.5, 0.4),
                },
            });
        };
        let until = Instant::now() + Duration::from_secs(10);
        issue(until);
        for other in [
            Selection {
                transport: "13".into(),
                ..device.clone()
            },
            Selection {
                since: 20,
                ..device.clone()
            },
            Selection {
                serial: "emulator-5556".into(),
                ..device.clone()
            },
            Selection {
                target: "pay".into(),
                ..device.clone()
            },
            Selection {
                app: "dev.other".into(),
                ..device.clone()
            },
        ] {
            assert!(controls.check("first", &other, true).is_err());
        }
        controls.revoke("stale");
        assert!(controls.check("first", &device, false).is_ok());
        assert!(controls.check("first", &device, true).is_ok());
        assert!(controls.check("first", &device, true).is_err());
        issue(until);
        controls.revoke("first");
        assert!(controls.check("first", &device, true).is_err());
        issue(Instant::now());
        assert!(controls.check("first", &device, true).is_err());
    }
}
