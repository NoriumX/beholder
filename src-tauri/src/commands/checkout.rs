use super::restore::{execute, lab_script, pilot};
use crate::state::{AgentState, AppState};
use bh_agent::AgentStore;
use bh_core::{RecordingSink, TrafficEvent};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::{Arc, RwLock};
use tauri::{ipc::Channel, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fleet {
    pin: String,
    serials: Vec<String>,
}

struct Capture {
    proxy: bh_proxy::ProxyHandle,
    sink: Arc<RecordingSink>,
    scope: String,
}

impl Capture {
    async fn start(message: &Value) -> Result<Self, String> {
        let port = message["port"]
            .as_u64()
            .filter(|p| (1024..=65535).contains(p) && *p != 5037)
            .ok_or("Invalid service port")?;
        let scope = message["scope"]
            .as_str()
            .filter(|s| s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
            .ok_or("Invalid checkout session")?;
        let target = format!("http://127.0.0.1:{port}");
        let paths = [
            "session".into(),
            format!("catalog/{scope}"),
            format!("payment/{scope}"),
        ];
        let routes = bh_core::parse_route_file(&json!({"name":"checkout","version":1,"routes":
            paths.iter().enumerate().map(|(i,path)|json!({"id": format!("read-{i}"), "match":{"pathPrefix":format!("/{path}")},
                "target":target, "stripPrefix":false})).collect::<Vec<_>>()
        }).to_string()).map_err(|e| e.to_string())?.routes;
        let stats = Arc::new(bh_proxy::HostStats::default());
        stats.guard.catalog(vec![], Some(&routes));
        let table = bh_proxy::ActiveRoutes {
            enabled: routes.iter().map(|r| r.key.clone()).collect(),
            routes,
            share: None,
            mocks: Vec::new(),
        };
        let sink = Arc::new(RecordingSink::default());
        let ca = bh_ca::generate_ca().map_err(|e| e.to_string())?;
        let proxy = bh_proxy::start_mitm_with_stats(
            0,
            &ca,
            256,
            sink.clone(),
            bh_proxy::MetroBypass {
                port: 8081,
                enabled: false,
            },
            Default::default(),
            stats,
            Arc::new(RwLock::new(table)),
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(Self {
            proxy,
            sink,
            scope: scope.into(),
        })
    }

    async fn finish(self, row: &mut Value) -> Result<(), String> {
        self.proxy.stop().await;
        if row["status"] != "passed" {
            return Ok(());
        }
        let mut expected = vec![("/session".to_owned(), 200)];
        let messages = row["events"].as_array().ok_or("Missing service history")?;
        if row["receipts"].as_u64() != Some(messages.len() as u64) || messages.is_empty() {
            return Err("Missing checkout receipts".into());
        }
        for event in messages {
            let path = event["path"].as_str().ok_or("Missing checkout path")?;
            let url = format!("/{path}/{}", self.scope);
            if path == "payment" {
                for _ in 0..row["dropped"]
                    .as_u64()
                    .filter(|n| *n <= 100)
                    .ok_or("Invalid interruption count")?
                {
                    expected.push((url.clone(), 0));
                }
            }
            expected.push((
                url,
                event["status"].as_u64().ok_or("Missing checkout status")?,
            ));
        }
        let events = self.sink.events.lock().unwrap_or_else(|e| e.into_inner());
        if events.len() != 2 * expected.len() {
            return Err("Capture and service request counts differ".into());
        }
        for (pair, (path, status)) in events.chunks_exact(2).zip(&expected) {
            let TrafficEvent::ExchangeStarted { id, request } = &pair[0] else {
                return Err("Missing checkout request".into());
            };
            let matches = match &pair[1] {
                TrafficEvent::ExchangeCompleted {
                    id: end, response, ..
                } => id == end && u64::from(response.status) == *status,
                TrafficEvent::ExchangeFailed { id: end, .. } => id == end && *status == 0,
                _ => false,
            };
            if request.method != "GET"
                || &request.path != path
                || request.routed.is_none()
                || !matches
            {
                return Err("Captured request or response does not match this device".into());
            }
        }
        row["captured"] = json!(expected.len());
        Ok(())
    }
}

fn configure_preview(cmd: &mut Command, pair: &bh_config::LabPreview) -> Result<(), String> {
    let port = pair.adb_port;
    if !std::path::Path::new(&pair.fleet).is_absolute() || port < 1024 || port == 5037 {
        return Err("Set an absolute fleet path and a private ADB port in [lab.preview].".into());
    }
    cmd.env("BEHOLDER_LAB_FLEET", &pair.fleet)
        .env("ADB_SERVER_SOCKET", format!("tcp:127.0.0.1:{port}"))
        .env("ANDROID_ADB_SERVER_PORT", port.to_string());
    Ok(())
}

fn preview_command(app: &tauri::AppHandle) -> Result<Command, String> {
    let mut cmd = lab_script(app, "preview.mjs")?;
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let config = bh_config::load(&dir).map_err(|_| "Check the Lab settings in config.toml.")?;
    if let Some(pair) = config.lab.preview {
        configure_preview(&mut cmd, &pair)?;
    }
    Ok(cmd)
}

#[tauri::command]
pub async fn lab_checkout_fleet(
    app: tauri::AppHandle,
    preview: Option<bool>,
) -> Result<Value, String> {
    if preview == Some(true) {
        let mut cmd = preview_command(&app)?;
        cmd.arg("fleet");
        return execute(cmd, || false).await;
    }
    let resources = app.path().resource_dir().map_err(|e| e.to_string())?;
    execute(pilot(&app, "fleet", &resources)?, || false).await
}

fn stop(store: &AgentStore, serial: &str, job: &str) {
    store.update_lab_run_at(serial, |run| {
        if run["checkout"] == job && run["done"] != true {
            run["stopped"] = true.into();
        }
    });
}

#[tauri::command]
pub fn lab_checkout_stop(agent: State<'_, AgentState>, serial: String, job: String) {
    stop(&agent.store, &serial, &job);
}

struct Batch<'a> {
    preview: bool,
    store: &'a AgentStore,
    sessions: &'a crate::sessions::Sessions,
    active: HashMap<String, Option<Capture>>,
}

impl Batch<'_> {
    fn release(&mut self, serial: &str) {
        if self.active.remove(serial).is_some() {
            self.sessions
                .checkout
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(serial);
            self.store.finish_lab_run(serial);
        }
    }
}

impl Drop for Batch<'_> {
    fn drop(&mut self) {
        for serial in self.active.keys().cloned().collect::<Vec<_>>() {
            self.release(&serial);
        }
    }
}

async fn send(input: &mut tokio::process::ChildStdin, value: Value) -> Result<(), String> {
    input
        .write_all(format!("{value}\n").as_bytes())
        .await
        .map_err(|e| e.to_string())
}

async fn drive(
    batch: &mut Batch<'_>,
    mut cmd: Command,
    notify: impl Fn(Value),
) -> Result<Value, String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut stopping = HashSet::new();
    let mut finished = Vec::new();
    let mut report = None;
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(80));
    loop {
        let line = tokio::select! {
            line = lines.next_line() => line.map_err(|e| e.to_string())?,
            _ = tick.tick() => {
                for serial in batch.active.keys() {
                    if (batch.store.lab_run_stopped(serial) || batch.store.mapping_session().is_some()) && stopping.insert(serial.clone()) {
                        send(&mut input, json!({"serial": serial})).await?;
                    }
                }
                continue;
            }
        };
        let Some(line) = line else { break };
        let mut msg: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        if msg["phase"] == "Summary" {
            if !batch.active.is_empty() {
                return Err("Incomplete checkout report".into());
            }
            msg["results"] = json!(finished);
            report = Some(msg);
            continue;
        }
        let serial = msg["serial"]
            .as_str()
            .ok_or("Missing checkout serial")?
            .to_owned();
        let slot = batch
            .active
            .get_mut(&serial)
            .ok_or("Unreserved checkout device")?;
        match msg["phase"].as_str() {
            Some("Preview") if batch.preview => {
                let phase = match msg["step"].as_u64() {
                    Some(0) => "Preparing local sign-in",
                    Some(1) => "Checking synthetic identity",
                    Some(2) => "Reading catalog",
                    Some(3) => "Checking payment preview",
                    _ => return Err("Invalid preview stage".into()),
                };
                batch
                    .store
                    .update_lab_run_at(&serial, |run| run["phase"] = json!(phase));
                notify(msg);
            }
            Some("Capture") if !batch.preview && slot.is_none() => {
                let reply = match Capture::start(&msg).await {
                    Ok(capture) => {
                        let port = capture.proxy.port;
                        *slot = Some(capture);
                        json!({"serial":serial,"port":port})
                    }
                    Err(error) => json!({"serial":serial,"error":error}),
                };
                send(&mut input, reply).await?;
            }
            Some("Running") if slot.is_some() => {
                batch
                    .store
                    .update_lab_run_at(&serial, |run| run["phase"] = json!("Running checkout"));
                notify(msg);
            }
            Some("Finished") => {
                let check = match slot.take() {
                    Some(capture) => capture.finish(&mut msg).await,
                    None if batch.preview && msg["status"] == "passed" => {
                        if msg["step"] == 4
                            && msg["receipts"] == 2
                            && msg["elapsedMs"].as_u64().is_some()
                        {
                            Ok(())
                        } else {
                            Err("Incomplete preview evidence".into())
                        }
                    }
                    None if msg["status"] == "passed" => Err("Missing device capture".into()),
                    None => Ok(()),
                };
                if let Err(error) = check {
                    msg["status"] = json!("failed");
                    msg["error"] = json!(error);
                }
                if msg["status"] == "passed" && batch.store.lab_run_stopped(&serial) {
                    msg["status"] = json!("stopped");
                }
                batch.release(&serial);
                finished.push(msg.clone());
                notify(msg);
            }
            _ => return Err("Invalid checkout progress".into()),
        }
    }
    let result = child.wait_with_output().await.map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned());
    }
    report.ok_or_else(|| "Checkout ended without a report".into())
}

fn reserve<'a>(
    store: &'a AgentStore,
    sessions: &'a crate::sessions::Sessions,
    fleet: &Fleet,
    job: &str,
    preview: bool,
) -> Result<Batch<'a>, String> {
    if job.len() != 36
        || fleet.pin.len() != 64
        || fleet.serials.len() != if preview { 2 } else { 4 }
        || fleet.serials.iter().collect::<HashSet<_>>().len() != fleet.serials.len()
        || fleet.serials.iter().any(|s| {
            !s.strip_prefix("emulator-")
                .is_some_and(|port| port.parse::<u16>().is_ok())
        })
    {
        return Err("Reopen the checkout fleet.".into());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let label = if preview {
        "Synthetic checkout"
    } else {
        "Draft checkout"
    };
    store.try_start_lab_runs(
        fleet
            .serials
            .iter()
            .map(|s| {
                (
                    Some(s.clone()),
                    json!({
                        "phase":"Preparing checkout","checkout":job,"row":label,"startedAt":now,
                        "step":0,"queue":[],"total":1,"results":[]
                    }),
                )
            })
            .collect(),
    )?;
    sessions
        .checkout
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend(fleet.serials.iter().cloned());
    Ok(Batch {
        preview,
        store,
        sessions,
        active: fleet.serials.iter().map(|s| (s.clone(), None)).collect(),
    })
}

#[tauri::command]
pub async fn lab_checkout_run(
    app: tauri::AppHandle,
    agent: State<'_, AgentState>,
    state: State<'_, AppState>,
    fleet: Fleet,
    job: String,
    progress: Channel<Value>,
    preview: Option<bool>,
) -> Result<Value, String> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("lab-checkouts");
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let preview = preview == Some(true);
    let mut cmd = if preview {
        let mut cmd = preview_command(&app)?;
        cmd.arg("run").arg(&root);
        cmd
    } else {
        pilot(&app, "parallel", &root)?
    };
    cmd.arg(serde_json::to_string(&fleet).map_err(|e| e.to_string())?);
    let mut batch = {
        let _lock = state.capture_lock.lock().await;
        if agent.store.mapping_session().is_some() {
            return Err("Stop Screen Map recording before starting checkout.".into());
        }
        for serial in &fleet.serials {
            if state.sessions.serves(serial).await
                || state.active_serial.lock().await.as_ref() == Some(serial)
            {
                return Err(format!("Capture already active on {serial}."));
            }
        }
        reserve(&agent.store, &state.sessions, &fleet, &job, preview)?
    };
    let result = drive(&mut batch, cmd, |msg| {
        let _ = progress.send(msg);
    })
    .await;
    for capture in batch.active.values_mut().filter_map(Option::take) {
        capture.proxy.stop().await;
    }
    let mut report = result?;
    if preview {
        report["verified"] = json!(verified_preview(&report));
    }
    let dir = std::path::Path::new(report["out"].as_str().ok_or("Missing output directory")?);
    if dir.parent() != Some(root.as_path()) {
        return Err("Unknown checkout output folder".into());
    }
    if preview {
        std::fs::create_dir(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create_new(dir.join("summary.json")).map_err(|e| e.to_string())?;
    serde_json::to_writer(file, &report).map_err(|e| e.to_string())?;
    Ok(report)
}

fn verified_preview(report: &Value) -> bool {
    let shared = &report["shared"];
    report["kind"] == "synthetic-preview"
        && report["overlapMs"].as_u64().is_some_and(|ms| ms > 0)
        && shared["received"] == 4
        && ["queued", "unmatched", "refused", "tickets", "sessions"]
            .iter()
            .all(|k| shared[*k] == 0)
        && report["results"].as_array().is_some_and(|rows| {
            rows.len() == 2
                && rows[0]["serial"] != rows[1]["serial"]
                && rows
                    .iter()
                    .all(|r| r["status"] == "passed" && r["step"] == 4 && r["receipts"] == 2)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_pins_only_the_child_to_a_private_loopback_server() {
        let mut cmd = Command::new("node");
        let mut pair = bh_config::LabPreview {
            fleet: std::env::temp_dir().join("pair.json").display().to_string(),
            adb_port: 5037,
        };
        for port in [0, 80, 5037] {
            pair.adb_port = port;
            assert!(configure_preview(&mut cmd, &pair).is_err());
        }
        pair.adb_port = 41234;
        let absolute = std::mem::replace(&mut pair.fleet, "pair.json".into());
        assert!(configure_preview(&mut cmd, &pair).is_err());
        assert_eq!(cmd.as_std().get_envs().count(), 0);
        pair.fleet = absolute;
        configure_preview(&mut cmd, &pair).unwrap();
        let env: HashMap<_, _> = cmd.as_std().get_envs()
            .map(|(k, v)| (k.to_str().unwrap(), v.unwrap().to_str().unwrap()))
            .collect();
        assert_eq!(env["BEHOLDER_LAB_FLEET"], pair.fleet);
        assert_eq!(env["ADB_SERVER_SOCKET"], "tcp:127.0.0.1:41234");
        assert_eq!(env["ANDROID_ADB_SERVER_PORT"], "41234");
    }

    #[test]
    fn preview_requires_overlapping_sessions_and_independent_receipts() {
        let report = json!({
            "kind":"synthetic-preview","overlapMs":72,
            "shared":{"queued":0,"tickets":0,"sessions":0,"unmatched":0,"refused":0,"received":4},
            "results":[
                {"serial":"emulator-5640","status":"passed","step":4,"receipts":2},
                {"serial":"emulator-5642","status":"passed","step":4,"receipts":2}
            ]
        });
        assert!(verified_preview(&report));
        for (path, value) in [
            ("/overlapMs", json!(0)),
            ("/results/0/status", json!("stopped")),
            ("/results/1/receipts", json!(1)),
            ("/results/1/serial", json!("emulator-5640")),
            ("/shared/queued", json!(1)),
            ("/shared/received", json!(3)),
            ("/shared/sessions", json!(1)),
        ] {
            let mut changed = report.clone();
            *changed.pointer_mut(path).unwrap() = value;
            assert!(!verified_preview(&changed), "{path}");
        }
    }

    #[test]
    fn preview_reserves_only_two_distinct_devices_and_releases_them_on_drop() {
        let store = AgentStore::new(Default::default());
        let sessions = crate::sessions::Sessions::default();
        let mut fleet = Fleet {
            pin: "a".repeat(64),
            serials: vec!["emulator-5640".into(); 2],
        };
        let id = bh_routes::share::new_uuid();
        assert!(reserve(&store, &sessions, &fleet, &id, true).is_err());
        fleet.serials[1] = "emulator-5642".into();
        assert!(reserve(&store, &sessions, &fleet, &id, false).is_err());
        let batch = reserve(&store, &sessions, &fleet, &id, true).unwrap();
        stop(&store, &fleet.serials[0], &id);
        assert!(store.lab_run_stopped(&fleet.serials[0]));
        assert!(!store.lab_run_stopped(&fleet.serials[1]));
        drop(batch);
        assert_eq!(store.active_lab_runs(), 0);
    }

    #[tokio::test]
    async fn stop_and_release_apply_only_to_the_matching_job_and_serial() {
        let store = AgentStore::new(Default::default());
        let sessions = crate::sessions::Sessions::default();
        let fleet = Fleet {
            pin: "a".repeat(64),
            serials: (0..4)
                .map(|i| format!("emulator-{}", 5640 + 2 * i))
                .collect(),
        };
        let id = bh_routes::share::new_uuid();
        assert!(reserve(&store, &sessions, &fleet, &id, true).is_err());
        let mut batch = reserve(&store, &sessions, &fleet, &id, false).unwrap();
        let first = &fleet.serials[0];
        assert!(reserve(&store, &sessions, &fleet, &id, false).is_err());
        stop(&store, first, "stale");
        assert!(!store.lab_run_stopped(first));
        stop(&store, first, &id);
        assert!(store.lab_run_stopped(first));
        batch.release(first);
        assert_eq!(store.active_lab_runs(), 3);
        assert!(!sessions.serves(first).await);
        for other in &fleet.serials[1..] {
            assert!(sessions.serves(other).await && !store.lab_run_stopped(other));
        }
        store.try_start_lab_run(Some(first), json!({})).unwrap();
        stop(&store, first, &id);
        drop(batch);
        assert!(store.device_busy(first) && !store.lab_run_stopped(first));
        assert!(!sessions.any_in_use().await);
    }

    #[tokio::test]
    async fn capture_matches_the_session_and_rejects_crossed_paths() {
        use tokio::io::AsyncReadExt;
        let service = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let scope = bh_routes::share::new_uuid();
        let msg = json!({"scope":scope, "port":service.local_addr().unwrap().port()});
        let capture = Capture::start(&msg).await.unwrap();
        let base = format!("http://127.0.0.1:{}", capture.proxy.port);
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap();
        let task = tokio::spawn(async move {
            for path in ["/session".to_owned(), format!("/catalog/{scope}")] {
                let (mut conn, _) = service.accept().await.unwrap();
                let mut bytes = [0; 1024];
                let n = conn.read(&mut bytes).await.unwrap();
                assert!(String::from_utf8_lossy(&bytes[..n]).starts_with(&format!("GET {path} ")));
                conn.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                )
                .await
                .unwrap();
            }
        });
        for path in [
            "session".to_string(),
            format!("catalog/{}", msg["scope"].as_str().unwrap()),
        ] {
            assert_eq!(
                client
                    .get(format!("{base}/{path}"))
                    .send()
                    .await
                    .unwrap()
                    .status(),
                200
            );
        }
        task.await.unwrap();
        let mut row =
            json!({"status":"passed","receipts":1,"events":[{"path":"catalog","status":200}]});
        capture.finish(&mut row).await.unwrap();
        assert_eq!(row["captured"], 2);
        let other = Capture::start(&msg).await.unwrap();
        assert_eq!(
            client
                .get(format!(
                    "http://127.0.0.1:{}/catalog/other",
                    other.proxy.port
                ))
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        assert!(other.finish(&mut row).await.is_err());
    }
}
