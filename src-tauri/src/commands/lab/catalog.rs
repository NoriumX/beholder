use super::{lab_dir, launch_jobs, now_ms, GuardRequest, Job, RunOptions};
use crate::state::{AgentState, AppState};
use bh_agent::lab_catalog::{self, Addition, Cockpit};
use bh_core::Route;
use bh_device::CommandRunner;
use bh_routes::discovery::{document, DiscoverFailure};
use bh_routes::routes::{load_file, probe_required, Health};
use serde_json::{json, Value};
use std::collections::HashSet;
use tauri::State;

pub(super) const BLOCKED: &str = "A protected request was attempted. Check the draft before continuing.";

pub(super) fn blocked_report(mut report: Value, hits: &[String]) -> Value {
    report["ok"] = json!(false);
    report["failed"] = json!(report["failed"].as_u64().unwrap_or(0) + 1);
    report["guard"] = json!(hits);
    if let Some(steps) = report["steps"].as_array_mut() {
        steps.push(json!({"kind":"guard", "status":"fail", "index":steps.len(), "reason":BLOCKED}));
    }
    report
}

struct Selection {
    label: String,
    routes: Vec<Route>,
}

async fn resolve(address: &str, spec: &Cockpit) -> Result<Selection, String> {
    let (_, discovery) = document(address).await.map_err(|e| match e {
        DiscoverFailure::InvalidAddress { message } | DiscoverFailure::InvalidResponse { message } => message,
        DiscoverFailure::Unreachable { .. } => "Cockpit is unavailable. Start it locally and check the address in Connect services.".to_string(),
    })?;
    let file = discovery
        .files
        .iter()
        .find(|f| f.id == spec.environment)
        .ok_or_else(|| format!("Cockpit did not advertise environment {}", spec.environment))?;
    let loaded = load_file(&file.path).await;
    if let Some(error) = loaded.error {
        return Err(error);
    }
    if file.services.is_none() {
        return Err("Update Cockpit to publish service details for Lab.".into());
    }
    if !file.matches_services(&loaded.routes) {
        return Err(format!(
            "{} routes differ from Cockpit. Regenerate the route file and reconnect it.",
            file.label
        ));
    }
    let routes: Vec<_> = spec
        .services
        .iter()
        .map(|id| {
            loaded
                .routes
                .iter()
                .find(|r| r.id == *id)
                .cloned()
                .ok_or_else(|| format!("{} has no service {id}", file.label))
        })
        .collect::<Result<_, _>>()?;
    let health = probe_required(&routes).await;
    let down: Vec<_> = routes
        .iter()
        .filter(|r| health.get(&r.key) != Some(&Health::Up))
        .map(|r| r.id.as_str())
        .collect();
    if !down.is_empty() {
        return Err(format!("{} failed local health checks for {}", file.label, down.join(", ")));
    }
    Ok(Selection {
        label: file.label.clone(),
        routes,
    })
}

fn verify(active: &bh_proxy::ActiveRoutes, selection: &Selection) -> Result<(), String> {
    if active.share.is_some() {
        return Err("Disconnect the shared stack before using local catalog routes.".into());
    }
    if !selection.routes.iter().all(|route| active.routes.contains(route)) {
        return Err(format!("Connect {} in Routes or reload its route file before running.", selection.label));
    }
    Ok(())
}

#[tauri::command]
pub async fn lab_catalog_check(
    app: tauri::AppHandle,
    agent: State<'_, AgentState>,
    state: State<'_, AppState>,
    file: String,
    revision: String,
    address: String,
) -> Result<String, String> {
    let module = lab_catalog::load(&lab_dir(&agent.store)?, &file, &revision)?;
    let selection = resolve(&address, module.cockpit.as_ref().ok_or("No Cockpit services declared")?).await?;
    crate::commands::routes::list_routes(state.clone(), app).await?;
    verify(&state.routes.read().unwrap_or_else(|e| e.into_inner()), &selection)?;
    Ok(selection.label)
}

#[tauri::command]
pub fn lab_catalog_create(agent: State<'_, AgentState>, id: String, name: String, package: String) -> Result<String, String> {
    lab_catalog::create(&lab_dir(&agent.store)?, &id, &name, &package)
}

#[tauri::command]
pub fn lab_catalog_save(agent: State<'_, AgentState>, file: String, revision: String, addition: Addition) -> Result<(), String> {
    lab_catalog::append(&lab_dir(&agent.store)?, &file, &revision, addition)
}

fn foreground(dump: &str, package: &str) -> bool {
    dump.lines()
        .filter(|line| line.contains("topResumedActivity") || line.contains("mResumedActivity"))
        .find_map(|line| line.split_whitespace().find_map(|word| word.split_once('/')))
        .is_some_and(|(name, _)| name == package)
}

#[tauri::command]
pub async fn lab_catalog_run(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    file: String,
    revision: String,
    scenarios: Vec<String>,
    address: String,
    serial: String,
) -> Result<(), String> {
    if serial.trim().is_empty() {
        return Err("Select an Android device".into());
    }
    let store = agent.store.clone();
    let dir = lab_dir(&store)?;
    let module = lab_catalog::load(&dir, &file, &revision)?;
    let plans = module.plans(&dir, &file, &scenarios)?;
    let mut options = RunOptions {
        app: Some(module.app.clone()),
        ..RunOptions::default()
    };
    let selection = if plans.iter().any(|plan| plan.navigate) {
        let spec = module.cockpit.as_ref().ok_or("Missing Cockpit requirements")?;
        let selection = resolve(&address, spec).await?;
        crate::commands::routes::list_routes(state.clone(), app.clone()).await?;
        options.capture = true;
        options.guard.requests = module
            .block
            .iter()
            .map(|path| GuardRequest {
                method: "*".into(),
                path: path.clone(),
                host: None,
            })
            .collect();
        Some(selection)
    } else {
        None
    };
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let dump = runner
        .run(&["-s", &serial, "shell", "dumpsys", "activity", "activities"])
        .map_err(|e| e.to_string())?;
    if !dump.success {
        return Err(format!(
            "adb -s {serial} shell dumpsys activity activities: {}{}",
            dump.stdout, dump.stderr
        ));
    }
    if !foreground(&dump.stdout, &module.app) {
        return Err(format!("Open {} on the selected Android device first.", module.app));
    }
    let jobs = plans
        .iter()
        .zip(&scenarios)
        .map(|(plan, id)| {
            let path = plan.out.join("plan.yaml");
            let test = path.strip_prefix(&dir).map_err(|e| e.to_string())?.to_string_lossy().into_owned();
            Ok(Job {
                scenario: file.clone(),
                row: id.clone(),
                test,
                vars: Value::Null,
                out: plan.out.clone(),
                options: options.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if !store.try_start_lab_run(json!({
        "catalog": file, "row": jobs[0].row, "test": jobs[0].test, "step": 0, "phase": "Preparing",
        "queue": &scenarios[1..], "results": [], "total": jobs.len(), "startedAt": now_ms(), "device": serial,
    })) {
        return Err("A lab run is already in progress".into());
    }
    let prepare = || -> Result<Option<HashSet<String>>, String> {
        for plan in plans {
            std::fs::create_dir_all(&plan.out)
                .and_then(|_| std::fs::write(plan.out.join("plan.yaml"), &plan.yaml))
                .map_err(|e| e.to_string())?;
        }
        let Some(selection) = selection else { return Ok(None) };
        let mut active = state.routes.write().unwrap_or_else(|e| e.into_inner());
        verify(&active, &selection)?;
        let keys = selection.routes.into_iter().map(|r| r.key).collect();
        state.host_stats.guard.set(options.guard_rules());
        Ok(Some(std::mem::replace(&mut active.enabled, keys)))
    };
    let previous = prepare().inspect_err(|_| store.finish_lab_run())?;
    launch_jobs(app, store, dir, Some(runner), jobs, Some(serial), options, previous);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_protected_request_fails_an_otherwise_passing_run() {
        let report = blocked_report(json!({"ok":true,"steps":[{"kind":"await"}],"failed":0}), &["POST /orders".into()]);
        assert_eq!(report["ok"], false);
        assert_eq!(report["failed"], 1);
        assert_eq!(report["guard"][0], "POST /orders");
        assert_eq!(report["steps"][1]["reason"], BLOCKED);
    }

    #[tokio::test]
    async fn resolves_only_the_required_local_services_and_rejects_stale_files() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let address = format!("http://127.0.0.1:{port}");
        let path = std::env::temp_dir().join(format!("bh-lab-{port}-{}.json", std::process::id()));
        let routes = json!([
            {"id":"cart","match":{"pathPrefix":"/cart"},"target":address,"health":"/health"},
            {"id":"other","match":{"pathPrefix":"/other"},"target":address,"health":"/unused"}
        ]);
        let mut local = json!({"name":"Shop","version":1,"routes":routes});
        std::fs::write(&path, local.to_string()).unwrap();
        let discovery = json!({"version":1,"name":"Stack","files":[
            {"id":"br","label":"BR","path":path,"services":routes}
        ]})
        .to_string();
        let server = tokio::spawn(async move {
            for url in [bh_core::DISCOVERY_PATH, "/health", bh_core::DISCOVERY_PATH] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = [0; 2048];
                let n = stream.read(&mut buf).await.unwrap();
                assert!(String::from_utf8_lossy(&buf[..n]).starts_with(&format!("GET {url} ")));
                let body = if url == "/health" { "ok" } else { &discovery };
                let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let spec = Cockpit {
            environment: "br".into(),
            services: vec!["cart".into()],
        };
        let selected = resolve(&address, &spec).await.unwrap();
        assert_eq!(selected.routes.len(), 1);
        assert_eq!(selected.routes[0].id, "cart");
        local["routes"][0]["target"] = json!("http://127.0.0.1:1");
        std::fs::write(&path, local.to_string()).unwrap();
        assert!(resolve(&address, &spec).await.err().unwrap().contains("differ"));
        server.await.unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn requires_the_selected_app_in_foreground() {
        let dump = "topResumedActivity=ActivityRecord{123 u0 com.store.app/.Main t1}";
        assert!(foreground(dump, "com.store.app"));
        assert!(!foreground(dump, "com.store"));
        assert!(!foreground("RecentTask com.store.app/.Main", "com.store.app"));
    }

    #[test]
    fn same_service_id_in_another_slot_or_changed_file_is_rejected() {
        let mut route: Route =
            serde_json::from_value(json!({"id":"cart","match":{"pathPrefix":"/cart"},"target":"http://127.0.0.1:10000"})).unwrap();
        route.key = "br.json::cart".into();
        let mut active = bh_proxy::ActiveRoutes {
            routes: vec![route.clone()],
            ..Default::default()
        };
        let selected = Selection {
            label: "BR".into(),
            routes: vec![route.clone()],
        };
        assert!(verify(&active, &selected).is_ok());
        active.routes[0].key = "mx.json::cart".into();
        assert!(verify(&active, &selected).is_err());
        active.routes[0] = route;
        active.routes[0].target = "http://127.0.0.1:11000".into();
        assert!(verify(&active, &selected).is_err());
    }
}
