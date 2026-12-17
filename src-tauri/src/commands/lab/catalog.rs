use super::{lab_dir, launch_jobs, now_ms, GuardRequest, Job, RunOptions};
use crate::state::{AgentState, AppState};
use bh_agent::lab_catalog::{self, Addition, Cockpit};
use bh_core::Route;
use bh_device::CommandRunner;
use bh_routes::discovery::{check_fixture_reads, document, simulation_count, DiscoverFailure};
use bh_routes::routes::{connectivity_probe, load_file, probe_required, Health};
use serde_json::{json, Value};
use std::collections::HashSet;
use tauri::State;

pub(super) const BLOCKED: &str = "A protected request was attempted. Check the draft before continuing.";

pub(super) fn blocked_report(mut report: Value, hits: &[String]) -> Value {
    report["guard"] = json!(hits);
    failed_report(report, "guard", BLOCKED)
}

fn failed_report(mut report: Value, kind: &str, reason: &str) -> Value {
    report["ok"] = json!(false);
    report["failed"] = json!(report["failed"].as_u64().unwrap_or(0) + 1);
    if let Some(steps) = report["steps"].as_array_mut() {
        steps.push(json!({"kind":kind, "status":"fail", "index":steps.len(), "reason":reason}));
    }
    report
}

#[derive(Debug, Clone)]
pub(super) struct Baseline {
    target: String,
    environment: String,
    fixture: String,
    reads: Vec<bh_core::routes::PostRead>,
    pub(super) connectivity: Option<String>,
    simulation: Option<Simulation>,
    version: Option<String>,
}

#[derive(Debug, Clone)]
struct Simulation {
    target: String,
    endpoint: bh_core::routes::PostEndpoint,
    before: u64,
}

impl Simulation {
    fn verify(&self, after: u64, status: Option<u16>) -> Result<(), String> {
        match status {
            None => return Err("Beholder did not observe a completed POST to the local simulation receiver.".into()),
            Some(200..=299) => (),
            Some(code) => return Err(format!("The local simulation receiver returned HTTP {code}.")),
        }
        if after.checked_sub(self.before) != Some(1) {
            return Err(format!("Expected one local simulation receipt. Count changed from {} to {after}.", self.before));
        }
        Ok(())
    }
}

impl Baseline {
    pub(super) async fn check(&self, guard: Option<&bh_proxy::RequestGuard>) -> Result<(), String> {
        if self.simulation.is_some() {
            let guard = guard.ok_or("Missing local simulation guard")?;
            for _ in 0..20 {
                if guard.simulation_status().is_some() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
        check_fixture_reads(&self.target, &self.environment, &self.fixture, &self.reads).await?;
        if let Some(sim) = &self.simulation {
            let after = simulation_count(&sim.target, &self.environment, &self.fixture, &sim.endpoint).await?;
            sim.verify(after, guard.and_then(bh_proxy::RequestGuard::simulation_status))?;
        }
        Ok(())
    }

    pub(super) fn annotate(&self, report: &mut Value, status: &Result<(), String>) {
        report["baseline"] = json!({
            "environment": self.environment, "fixture": self.fixture,
            "versionName": self.version, "verifiedAfter": status.is_ok()
        });
        if self.connectivity.is_some() {
            report["baseline"]["androidConnectivity"] = json!("simulated");
        }
        if let Some(sim) = &self.simulation {
            report["baseline"]["simulation"] = json!({
                "path": sim.endpoint.path,
                "verified": status.is_ok() && report["guard"].as_array().is_none_or(Vec::is_empty)
            });
        }
        if let Err(reason) = status {
            *report = failed_report(report.take(), "fixture", reason);
        }
    }
}

struct Selection {
    label: String,
    routes: Vec<Route>,
    baseline: Option<Baseline>,
}

async fn resolve(address: &str, spec: &Cockpit, blocked: &[String]) -> Result<Selection, String> {
    if let Some(sim) = spec.fixture.as_ref().and_then(|f| f.simulate_post.as_ref()) {
        if blocked.iter().any(|rule| bh_proxy::guard::path_matches(&rule.to_ascii_lowercase(), &sim.path.to_ascii_lowercase())) {
            return Err("The simulated POST conflicts with a protected path. Check the module before running.".into());
        }
    }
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
    let baseline = if let Some(fixture) = &spec.fixture {
        let provider = routes.iter().find(|r| r.id == fixture.service).ok_or("Unknown fixture provider")?;
        for read in fixture.post_reads.iter().chain(&fixture.simulate_post) {
            if !routes.iter().any(|r| r.id == read.service && bh_core::prefix_matches(&r.matcher.path_prefix, &read.path)) {
                return Err(format!("{} is outside the {} route", read.path, read.service));
            }
        }
        check_fixture_reads(&provider.target, &spec.environment, &fixture.id, &fixture.post_reads).await?;
        let connectivity = match &fixture.connectivity_service {
            Some(service) => Some(connectivity_probe(&routes, service).await?),
            None => None,
        };
        let simulation = if let Some(endpoint) = &fixture.simulate_post {
            let target = &routes.iter().find(|r| r.id == endpoint.service).ok_or("Missing simulation route")?.target;
            let before = simulation_count(target, &spec.environment, &fixture.id, endpoint).await?;
            Some(Simulation { target: target.clone(), endpoint: endpoint.clone(), before })
        } else {
            None
        };
        let baseline = Baseline {
            target: provider.target.clone(),
            environment: spec.environment.clone(),
            fixture: fixture.id.clone(),
            reads: fixture.post_reads.clone(),
            connectivity,
            simulation,
            version: None,
        };
        Some(baseline)
    } else {
        None
    };
    Ok(Selection {
        label: file.label.clone(),
        routes,
        baseline,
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
    let selection = resolve(&address, module.cockpit.as_ref().ok_or("No Cockpit services declared")?, &module.block).await?;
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

fn installed_version(dump: &str) -> Option<&str> {
    dump.lines().find_map(|line| line.trim().strip_prefix("versionName="))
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
    let store = agent.store.clone();
    let dir = lab_dir(&store)?;
    let module = lab_catalog::load(&dir, &file, &revision)?;
    let plans = module.plans(&dir, &file, &scenarios)?;
    let offline = module.cockpit.as_ref().is_some_and(|c| c.fixture.is_some());
    let mut options = RunOptions {
        app: Some(module.app.clone()),
        ..RunOptions::default()
    };
    let selection = if offline || plans.iter().any(|plan| plan.navigate) {
        let spec = module.cockpit.as_ref().ok_or("Missing Cockpit requirements")?;
        let selection = resolve(&address, spec, &module.block).await?;
        crate::commands::routes::list_routes(state.clone(), app.clone()).await?;
        options.capture = true;
        options.baseline = selection.baseline.clone().map(|mut baseline| {
            baseline.version = module.version_name.clone();
            baseline
        });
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
    if let Some(spec) = &module.fresh_install {
        if state.proxy.lock().await.is_some() {
            return Err("Stop the current capture before starting a clean emulator.".into());
        }
        let root = crate::apks::resolve_apks_dir(&app)?;
        options.fresh = Some(super::fresh::Install::prepare(
            &root, spec, &module.app, module.version_name.as_deref().ok_or("Missing app version")?,
        )?);
    } else {
        if serial.trim().is_empty() {
            return Err("Select an Android device".into());
        }
        if let Some(expected) = &module.version_name {
            let package = runner.run(&["-s", &serial, "shell", "dumpsys", "package", &module.app]).map_err(|e| e.to_string())?;
            if !package.success {
                return Err(format!("adb -s {serial} shell dumpsys package {}: {}", module.app, package.stderr));
            }
            let actual = installed_version(&package.stdout).unwrap_or("unknown");
            if actual != expected {
                return Err(format!("Expected {} {expected}, found {actual}", module.app));
            }
        }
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
                group: None,
                continue_on_failure: false,
                variant: None,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    store.try_start_lab_run(Some(&serial), json!({
        "exclusive": true, "catalog": file, "row": jobs[0].row, "test": jobs[0].test, "step": 0, "phase": "Preparing",
        "queue": &scenarios[1..], "results": [], "total": jobs.len(), "startedAt": now_ms(), "device": serial,
    }))?;
    let prepare = || -> Result<Option<HashSet<String>>, String> {
        for plan in plans {
            std::fs::create_dir_all(&plan.out)
                .and_then(|_| std::fs::write(plan.out.join("plan.yaml"), &plan.yaml))
                .map_err(|e| e.to_string())?;
        }
        let Some(selection) = selection else { return Ok(None) };
        let mut active = state.routes.write().unwrap_or_else(|e| e.into_inner());
        verify(&active, &selection)?;
        let keys = selection.routes.iter().map(|r| r.key.clone()).collect();
        let reads = options.baseline.as_ref().map(|b| b.reads.as_slice()).unwrap_or_default();
        let simulation = options.baseline.as_ref().and_then(|b| b.simulation.as_ref()).map(|s| &s.endpoint);
        state.host_stats.guard.catalog_fixture(options.guard_rules(), offline.then_some(selection.routes.as_slice()), reads, simulation);
        Ok(Some(std::mem::replace(&mut active.enabled, keys)))
    };
    let previous = prepare().inspect_err(|_| store.finish_lab_run(&serial))?;
    launch_jobs(app, store, dir, Some(runner), jobs, Some(serial), options, previous, false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_new_receipt_is_required_even_after_a_passing_ui_check() {
        let simulation = Simulation {
            target: "http://127.0.0.1:5000".into(),
            endpoint: bh_core::routes::PostEndpoint { service: "shop".into(), path: "/shop/submit".into() },
            before: 3,
        };
        assert!(simulation.verify(4, Some(200)).is_ok());
        assert!(simulation.verify(4, None).is_err());
        assert!(simulation.verify(4, Some(400)).is_err());
        for count in [0, 3, 5] {
            assert!(simulation.verify(count, Some(200)).is_err());
        }
    }

    #[test]
    fn a_changed_fixture_fails_the_report_and_keeps_existing_failures() {
        let baseline = Baseline {
            target: "http://127.0.0.1:8123".into(),
            environment: "br-s1".into(),
            fixture: "sample".into(),
            reads: vec![],
            connectivity: Some("http://10.0.2.2:8123/probe".into()),
            simulation: None,
            version: Some("2.0".into()),
        };
        let mut report = json!({"ok": true, "steps": [], "failed": 0});
        baseline.annotate(&mut report, &Ok(()));
        assert_eq!(report["ok"], true);
        assert_eq!(report["baseline"]["verifiedAfter"], true);
        assert_eq!(report["baseline"]["androidConnectivity"], "simulated");
        let mut report = blocked_report(report, &["POST /orders".into()]);
        baseline.annotate(&mut report, &Err("Changed inventory".into()));
        assert_eq!(report["ok"], false);
        assert_eq!(report["failed"], 2);
        assert_eq!(report["steps"][0]["kind"], "guard");
        assert_eq!(report["steps"][1]["reason"], "Changed inventory");
        assert_eq!(report["baseline"]["verifiedAfter"], false);
        assert_eq!(report["baseline"]["versionName"], "2.0");
    }

    #[test]
    fn reads_the_installed_version_without_matching_version_codes() {
        assert_eq!(installed_version(" versionCode=12\n versionName=2.1.0\n"), Some("2.1.0"));
        assert_eq!(installed_version("versionCode=12"), None);
    }

    #[test]
    fn a_protected_request_fails_an_otherwise_passing_run() {
        let report = blocked_report(json!({"ok":true,"steps":[{"kind":"await"}],"failed":0}), &["POST /orders".into()]);
        assert_eq!(report["ok"], false);
        assert_eq!(report["failed"], 1);
        assert_eq!(report["guard"][0], "POST /orders");
        assert_eq!(report["steps"][1]["reason"], BLOCKED);
    }

    #[tokio::test]
    async fn rejects_protected_simulation_paths_before_connecting() {
        let spec: Cockpit = serde_json::from_value(json!({
            "environment":"lab", "services":["shop"], "fixture":{
                "id":"demo", "service":"shop", "simulate_post":{"service":"shop","path":"/shop/submit"}
            }
        })).unwrap();
        let error = resolve("", &spec, &["/Shop/*".into()]).await.err().unwrap();
        assert!(error.contains("protected path"));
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
            fixture: None,
        };
        let selected = resolve(&address, &spec, &[]).await.unwrap();
        assert_eq!(selected.routes.len(), 1);
        assert_eq!(selected.routes[0].id, "cart");
        local["routes"][0]["target"] = json!("http://127.0.0.1:1");
        std::fs::write(&path, local.to_string()).unwrap();
        assert!(resolve(&address, &spec, &[]).await.err().unwrap().contains("differ"));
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
            baseline: None,
        };
        assert!(verify(&active, &selected).is_ok());
        active.routes[0].key = "mx.json::cart".into();
        assert!(verify(&active, &selected).is_err());
        active.routes[0] = route;
        active.routes[0].target = "http://127.0.0.1:11000".into();
        assert!(verify(&active, &selected).is_err());
    }
}
