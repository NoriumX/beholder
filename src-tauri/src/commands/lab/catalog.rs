mod delivery;
pub mod proposals;
pub use proposals::Proposals;

use super::{lab_dir, launch_jobs, now_ms, GuardRequest, Job, RunOptions};
use crate::state::{AgentState, AppState};
use bh_agent::lab_catalog::{self, Addition, Services};
use bh_agent::{AgentStore, LabSlot};
use bh_core::Route;
use bh_device::CommandRunner;
use bh_routes::discovery::{check_receiver, check_run_fixture, document, read_run_draft, run_receipts, DiscoverFailure, DraftState, ReceiptCheck};
use bh_routes::routes::{connectivity_probe, load_file, probe_required, Health, LoadedFile};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use tauri::{Manager, State};

pub(super) const BLOCKED: &str = "A protected request was attempted. Check the draft before continuing.";

pub(super) fn blocked_report(mut report: Value, hits: &[String]) -> Value {
    report["guard"] = json!(hits);
    failed_report(report, "guard", BLOCKED)
}

pub(super) fn failed_report(mut report: Value, kind: &str, reason: &str) -> Value {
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
    pub(super) fixture: String,
    service_revisions: Option<BTreeMap<String, String>>,
    draft: Option<DraftState>,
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
    run: Option<String>,
    can_cancel: bool,
    delivery: Option<lab_catalog::Delivery>,
    receiver_instance: Option<String>,
}

#[derive(Debug)]
pub(super) enum Verification {
    Fixture,
    Draft(DraftState),
    Receipt(String),
    Recovered(String),
    Cancelled,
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
    pub(super) fn comparison(config: &bh_config::LabComparison) -> Result<Self, String> {
        bh_agent::lab::valid_app(&config.app)?;
        if bh_core::discovery_base(&config.target).is_none()
            || config.environment.trim().is_empty() || config.fixture.trim().is_empty()
            || config.service_revisions.is_empty()
            || config.service_revisions.iter().any(|(k, v)| k.trim().is_empty() || v.trim().is_empty())
        {
            return Err("Expected a loopback target, environment, fixture and pinned service revisions in [lab.comparison]".into());
        }
        Ok(Self {
            target: config.target.clone(), environment: config.environment.clone(), fixture: config.fixture.clone(),
            service_revisions: Some(config.service_revisions.clone()), reads: Vec::new(),
            draft: None, connectivity: None, simulation: None, version: None,
        })
    }

    pub(super) fn service_profile(&self) -> Option<String> {
        self.service_revisions.as_ref().map(|pins| {
            bh_agent::lab::baseline::revision(&json!([
                self.environment, self.fixture, self.draft.as_ref().map(|d| &d.revision), pins
            ]).to_string())
        })
    }

    async fn read_draft(&self, draft: &DraftState) -> Result<DraftState, String> {
        let current = read_run_draft(&self.target, &self.environment, &self.fixture, &self.reads, &draft.revision,
            self.service_revisions.as_ref(), draft.run_id.as_deref()).await?;
        if current.routing != draft.routing {
            return Err("Draft routing changed. Verify the local service before retrying.".into());
        }
        Ok(current)
    }

    async fn isolate_draft(&mut self) -> Result<(), String> {
        use bh_routes::discovery::DraftRouting;
        let mut expected = self.draft.clone().ok_or("Missing draft baseline.")?;
        if self.service_revisions.is_none() || expected.run_id.is_none() {
            return Err("Draft isolation requires a pinned, run-scoped fixture.".into());
        }
        if expected.routing != Some(DraftRouting::DraftOnly) {
            expected.isolate(&self.target).await?;
            expected.routing = Some(DraftRouting::DraftOnly);
        }
        let current = self.read_draft(&expected).await?;
        current.require_empty()?;
        self.draft = Some(current);
        Ok(())
    }

    pub(super) async fn recheck_before_steps(&self, fresh: Option<&Selection>) -> Result<(), String> {
        if let Some(selected) = fresh {
            require_healthy(&selected.routes, &self.environment).await?;
        }
        if self.draft.is_none() && (self.service_revisions.is_some() || (fresh.is_some() && self.simulation.is_none())) {
            let run = self.simulation.as_ref().and_then(|s| s.run.as_deref());
            check_run_fixture(&self.target, &self.environment, &self.fixture, &self.reads, run, self.service_revisions.as_ref()).await?;
        }
        if let Some(draft) = &self.draft {
            self.read_draft(draft).await?.require_empty()?;
        }
        Ok(())
    }

    pub(super) async fn check(
        &self,
        guard: Option<&bh_proxy::RequestGuard>,
        stopped: impl Fn() -> bool,
    ) -> Result<Verification, String> {
        if let Some(draft) = &self.draft {
            return self.read_draft(draft).await.map(Verification::Draft);
        }
        let run = self.simulation.as_ref().and_then(|s| s.run.as_deref());
        if let Some(sim) = &self.simulation {
            let guard = guard.ok_or("Missing local simulation guard")?;
            for _ in 0..20 {
                if guard.simulation_status().is_some() || (sim.can_cancel && stopped()) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            if sim.can_cancel && stopped() && run.and_then(|id| guard.simulation_receipt(id)).is_none() {
                check_receiver(&sim.target, &self.environment, &self.fixture, &sim.endpoint, run, ReceiptCheck::Cancel).await?;
                check_run_fixture(&self.target, &self.environment, &self.fixture, &self.reads, run, self.service_revisions.as_ref()).await?;
                return Ok(Verification::Cancelled);
            }
        }
        check_run_fixture(&self.target, &self.environment, &self.fixture, &self.reads, run, self.service_revisions.as_ref()).await?;
        if let Some(sim) = &self.simulation {
            if sim.receiver_instance.is_some() {
                let id = run.and_then(|run| guard?.recovered_receipt(run))
                    .ok_or("Missing a scoped status receipt after an interrupted POST.")?;
                check_receiver(&sim.target, &self.environment, &self.fixture, &sim.endpoint, run, ReceiptCheck::Match(&id)).await?;
                return Ok(Verification::Recovered(id));
            }
            let receipt = run.and_then(|id| guard?.simulation_receipt(id));
            if run.is_some() && receipt.is_none() {
                return Err("Missing a simulation receipt for this run's intercepted POST.".into());
            }
            let after = run_receipts(&sim.target, &self.environment, &self.fixture, &sim.endpoint, run, receipt.as_deref()).await?;
            sim.verify(after, guard.and_then(bh_proxy::RequestGuard::simulation_status))?;
            if let Some(id) = receipt {
                return Ok(Verification::Receipt(id));
            }
        }
        Ok(Verification::Fixture)
    }

    pub(super) fn annotate(&self, report: &mut Value, status: &Result<Verification, String>) -> Result<(), String> {
        let verdict = match status {
            Ok(Verification::Draft(after)) => after.require_empty(),
            Ok(_) => Ok(()),
            Err(reason) => Err(reason.clone()),
        };
        report["baseline"] = json!({
            "environment": self.environment, "fixture": self.fixture,
            "versionName": self.version, "verifiedAfter": verdict.is_ok()
        });
        if self.connectivity.is_some() {
            report["baseline"]["androidConnectivity"] = json!("simulated");
        }
        if let Some(pins) = &self.service_revisions {
            report["baseline"]["serviceRevisions"] = json!(pins);
        }
        if let Some(before) = &self.draft {
            let after = if let Ok(Verification::Draft(state)) = status { Some(state) } else { None };
            report["baseline"]["draft"] = json!({ "before": before, "after": after });
        }
        if let Some(sim) = &self.simulation {
            let recovered = matches!(status, Ok(Verification::Recovered(_)));
            let matched = recovered || matches!(status, Ok(Verification::Receipt(_))) || sim.run.is_none() && status.is_ok();
            report["baseline"]["simulation"] = json!({
                "path": sim.endpoint.path,
                "verified": matched && report["guard"].as_array().is_none_or(Vec::is_empty)
            });
            let evidence = &mut report["baseline"]["simulation"];
            if let Some(run) = &sim.run {
                evidence["runId"] = json!(run);
                if recovered {
                    evidence["viaStatus"] = json!(true);
                }
                if status.is_ok() && (matched || matches!(status, Ok(Verification::Cancelled))) {
                    let receipt = if let Ok(Verification::Receipt(id) | Verification::Recovered(id)) = status { Some(id) } else { None };
                    evidence["receiptId"] = json!(receipt);
                    evidence["accepted"] = json!(u8::from(receipt.is_some()));
                    evidence["cancelled"] = json!(receipt.is_none());
                    evidence["pending"] = json!(0);
                }
            }
        }
        if let Err(reason) = &verdict {
            *report = failed_report(report.take(), "fixture", reason);
        }
        verdict
    }
}

#[derive(Debug, Clone)]
pub(super) struct Selection {
    label: String,
    routes: Vec<Route>,
    baseline: Option<Baseline>,
}

impl Selection {
    fn draft_run(&self) -> Option<&str> {
        self.baseline.as_ref()?.draft.as_ref()?.run_id.as_deref()
    }

    fn configure(&self, guard: &bh_proxy::RequestGuard, rules: Vec<bh_proxy::GuardRule>, local: bool) {
        let reads = self.baseline.as_ref().map(|b| b.reads.as_slice()).unwrap_or_default();
        let simulation = self.baseline.as_ref().and_then(|b| b.simulation.as_ref());
        guard.catalog_run(
            rules, local.then_some(self.routes.as_slice()), reads,
            simulation.map(|s| &s.endpoint), simulation.and_then(|s| s.run.as_deref()).or_else(|| self.draft_run()),
        );
        if simulation.is_some_and(|s| s.receiver_instance.is_some()) {
            guard.expect_receiver_restart();
        }
    }

    pub(super) fn private_capture(
        &self,
        active: &bh_proxy::ActiveRoutes,
        rules: Vec<bh_proxy::GuardRule>,
    ) -> Result<(bh_proxy::SharedRoutes, Arc<bh_proxy::HostStats>), String> {
        verify(active, self)?;
        if self.baseline.is_none() || self.routes.is_empty() {
            return Err("A clean install requires verified local services.".into());
        }
        let stats = Arc::new(bh_proxy::HostStats::default());
        self.configure(&stats.guard, rules, true);
        let routes = bh_proxy::ActiveRoutes {
            routes: self.routes.clone(),
            enabled: self.routes.iter().map(|r| r.key.clone()).collect(),
            ..Default::default()
        };
        Ok((Arc::new(std::sync::RwLock::new(routes)), stats))
    }
}

struct CatalogReservation(Option<LabSlot>);

impl CatalogReservation {
    fn hand_off(mut self) {
        self.0.take();
    }
}

impl Drop for CatalogReservation {
    fn drop(&mut self) {
        if let Some(slot) = self.0.take() {
            slot.finish();
        }
    }
}

async fn reserve_catalog(
    store: &Arc<AgentStore>,
    serial: &str,
    mut run: Value,
    setup: impl std::future::Future<Output = Result<Option<Selection>, String>>,
) -> Result<(CatalogReservation, Option<Selection>), String> {
    run["exclusive"] = json!(run["profile"].is_null());
    store.try_start_lab_run(Some(serial), run)?;
    let reservation = CatalogReservation(Some(LabSlot::new(store.clone(), Some(serial))));
    let selection = setup.await?;
    if selection.as_ref().and_then(|s| s.baseline.as_ref()).and_then(|b| b.simulation.as_ref())
        .is_some_and(|s| !s.can_cancel)
    {
        store.require_exclusive_lab_run(serial)?;
    }
    if store.lab_run_stopped(serial) {
        return Err("Catalog run stopped during setup.".into());
    }
    Ok((reservation, selection))
}

fn connected(files: &[LoadedFile], name: &str) -> Result<LoadedFile, String> {
    let mut found = files.iter().filter(|file| file.name == name);
    let file = found.next().ok_or_else(|| format!("Connect the {name} route file in Routes."))?;
    if found.next().is_some() {
        return Err(format!("More than one connected route file is named {name}. Choose a unique name."));
    }
    if let Some(error) = &file.error {
        return Err(error.clone());
    }
    Ok(file.clone())
}

async fn local_file(file: LoadedFile) -> Result<LoadedFile, String> {
    let current = load_file(&file.path).await;
    if current.error.is_some() || current.name != file.name || current.routes != file.routes {
        return Err(format!("{} changed. Review and reload the file in Routes.", file.name));
    }
    Ok(file)
}

fn check_protection(spec: &Services, blocked: &[String]) -> Result<(), String> {
    if let Some(sim) = spec.fixture.as_ref().and_then(|f| f.simulate_post.as_ref()) {
        if blocked.iter().any(|rule| bh_proxy::guard::path_matches(&rule.to_ascii_lowercase(), &sim.path.to_ascii_lowercase())) {
            return Err("The simulated POST conflicts with a protected path. Check the module before running.".into());
        }
    }
    Ok(())
}

async fn resolve(app: &tauri::AppHandle, module: &lab_catalog::Module, spec: &Services, address: &str) -> Result<Selection, String> {
    check_protection(spec, &module.block)?;
    let state = app.state::<AppState>();
    crate::commands::routes::list_routes(state.clone(), app.clone()).await?;
    let loaded = if module.local.is_some() {
        let file = {
            let catalog = state.route_catalog.lock().await;
            let files = catalog.as_ref().ok_or("Connect a local route file in Routes.")?;
            connected(&files.files, &spec.environment)?
        };
        local_file(file).await?
    } else {
        external_file(address, spec).await?
    };
    check_services(loaded, spec, module.local.is_some(), &state.routes).await
}

async fn external_file(address: &str, spec: &Services) -> Result<LoadedFile, String> {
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
    Ok(LoadedFile { name: file.label.clone(), ..loaded })
}

async fn require_healthy(routes: &[Route], environment: &str) -> Result<(), String> {
    let health = probe_required(routes).await;
    let down: Vec<_> = routes
        .iter()
        .filter(|r| health.get(&r.key) != Some(&Health::Up))
        .map(|r| r.id.as_str())
        .collect();
    if !down.is_empty() {
        return Err(format!("{environment} failed local health checks for {}", down.join(", ")));
    }
    Ok(())
}

async fn check_services(loaded: LoadedFile, spec: &Services, local: bool, active: &bh_proxy::SharedRoutes) -> Result<Selection, String> {
    let mut routes = Vec::new();
    let mut missing = Vec::new();
    for id in &spec.services {
        match loaded.routes.iter().find(|route| route.id == *id) {
            Some(route) => routes.push(route.clone()),
            None => missing.push(id.as_str()),
        }
    }
    if !missing.is_empty() {
        return Err(format!("{} has {} of {} required routes. Missing {}.", loaded.name,
            routes.len(), spec.services.len(), missing.join(", ")));
    }
    verify_routes(&active.read().unwrap_or_else(|e| e.into_inner()), &loaded.name, &routes)?;
    require_healthy(&routes, &loaded.name).await?;
    let baseline = if let Some(fixture) = &spec.fixture {
        let provider = routes.iter().find(|r| r.id == fixture.service).ok_or("Unknown fixture provider")?;
        for read in fixture.post_reads.iter().chain(&fixture.simulate_post) {
            if !routes.iter().any(|r| r.id == read.service && bh_core::prefix_matches(&r.matcher.path_prefix, &read.path)) {
                return Err(format!("{} is outside the {} route", read.path, read.service));
            }
        }
        let run = (local && (fixture.simulate_post.is_some() || fixture.scoped_draft)).then(bh_routes::share::new_uuid);
        let draft = if let Some(revision) = &fixture.draft_revision {
            if !local || fixture.simulate_post.is_some() {
                return Err("Draft checks require local routes without a simulated submission".into());
            }
            let state = read_run_draft(&provider.target, &spec.environment, &fixture.id, &fixture.post_reads,
                revision, fixture.service_revisions.as_ref(), run.as_deref()).await?;
            state.require_empty()?;
            Some(state)
        } else {
            check_run_fixture(&provider.target, &spec.environment, &fixture.id, &fixture.post_reads, run.as_deref(), fixture.service_revisions.as_ref()).await?;
            None
        };
        let connectivity = match &fixture.connectivity_service {
            Some(service) => Some(connectivity_probe(&routes, service).await?),
            None => None,
        };
        let simulation = if let Some(endpoint) = &fixture.simulate_post {
            let target = &routes.iter().find(|r| r.id == endpoint.service).ok_or("Missing simulation route")?.target;
            let initial = check_receiver(target, &spec.environment, &fixture.id, endpoint, run.as_deref(), ReceiptCheck::Reserve).await?;
            let mut simulation = Simulation {
                target: target.clone(), endpoint: endpoint.clone(), before: initial.accepted, run, can_cancel: initial.can_cancel,
                delivery: fixture.delivery.clone(), receiver_instance: None,
            };
            if simulation.delivery.is_some() {
                simulation.check_empty(&spec.environment, &fixture.id).await?;
            }
            Some(simulation)
        } else {
            None
        };
        let baseline = Baseline {
            target: provider.target.clone(),
            environment: spec.environment.clone(),
            fixture: fixture.id.clone(),
            service_revisions: fixture.service_revisions.clone(),
            draft,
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
        label: loaded.name,
        routes,
        baseline,
    })
}

fn verify(active: &bh_proxy::ActiveRoutes, selection: &Selection) -> Result<(), String> {
    verify_routes(active, &selection.label, &selection.routes)
}

fn verify_routes(active: &bh_proxy::ActiveRoutes, label: &str, routes: &[Route]) -> Result<(), String> {
    if active.share.is_some() {
        return Err("Disconnect the shared stack before using local catalog routes.".into());
    }
    let missing: Vec<_> = routes.iter().filter(|route| !active.routes.contains(route)).map(|route| route.id.as_str()).collect();
    if !missing.is_empty() {
        return Err(format!("Connect {label} or reload its route file. Missing or changed routes include {}.", missing.join(", ")));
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
    let spec = module.services().ok_or("No services declared")?;
    let selection = resolve(&app, &module, spec, &address).await?;
    crate::commands::routes::list_routes(state.clone(), app).await?;
    verify(&state.routes.read().unwrap_or_else(|e| e.into_inner()), &selection)?;
    Ok(selection.label)
}

#[tauri::command]
pub fn lab_requirements(agent: State<'_, AgentState>, dir: String, revision: Option<String>, requirements: Option<Value>,
    approve: Option<String>, proposal_revision: Option<String>, quarantine: Option<Value>) -> Result<Value, String> {
    use lab_catalog::requirements;
    let root = lab_dir(&agent.store)?;
    if root.to_str() != Some(&dir) { return Err("Lab changed. Reload the plan.".into()); }
    if requirements.is_some() || approve.is_some() || quarantine.is_some() {
        if agent.store.active_lab_runs() != 0 { return Err("Wait for active Lab runs to finish.".into()); }
        let rev = revision.as_deref().ok_or("Review the current plan first.")?;
        if let Some(holds) = quarantine {
            return requirements::quarantine(&root,rev,holds);
        }
        if let Some(data) = requirements {
            return requirements::save(&root, rev, data);
        }
        if let Some(id) = approve {
            requirements::approve(&root, rev, &id, proposal_revision.as_deref().ok_or("Review this proposal first.")?)?;
        }
    }
    requirements::read(&root)
}

#[tauri::command]
pub fn lab_catalog_create(agent: State<'_, AgentState>, id: String, name: String, package: String) -> Result<String, String> {
    lab_catalog::create(&lab_dir(&agent.store)?, &id, &name, &package)
}

#[tauri::command]
pub fn lab_catalog_save(agent: State<'_, AgentState>, proposals: State<'_, Proposals>, file: String,
    revision: String, addition: Addition, proposal_id: Option<String>) -> Result<(), String> {
    let root = lab_dir(&agent.store)?;
    if let Some(id) = proposal_id {
        if agent.store.active_lab_runs() != 0 { return Err("Wait for active Lab runs to finish.".into()); }
        return proposals.resolve(&root, &id, Some((&file, &revision, addition)));
    }
    lab_catalog::append(&root, &file, &revision, addition)
}

pub(super) fn foreground(dump: &str, package: &str) -> bool {
    dump.lines()
        .filter(|line| line.contains("topResumedActivity") || line.contains("mResumedActivity"))
        .find_map(|line| line.split_whitespace().find_map(|word| word.split_once('/')))
        .is_some_and(|(name, _)| name == package)
}

fn installed_version(dump: &str) -> Option<&str> {
    dump.lines().find_map(|line| line.trim().strip_prefix("versionName="))
}

fn changed_builds(root: &std::path::Path, catalog: &Value) -> Vec<String> {
    let root = root.canonicalize().ok();
    let mut cache = BTreeMap::new();
    let mut changed = Vec::new();
    for module in catalog.as_array().into_iter().flatten() {
        let (Some(file), Some(name)) = (module["file"].as_str(), module["fresh_install"]["apk"].as_str()) else { continue };
        for case in module["scenarios"].as_array().into_iter().flatten() {
            let (Some(id), Some(previous)) = (case["id"].as_str(), case["last"]["runContext"]["apk"].as_str()) else { continue };
            let current = cache.entry(name).or_insert_with(|| {
                let dir = root.as_ref()?;
                let path = dir.join(name).canonicalize().ok()?;
                if path.parent() != Some(dir.as_path()) || !path.is_file() { return None; }
                bh_agent::lab::baseline::file_revision(&path).ok()
            });
            if current.as_deref() != Some(previous) {
                changed.push(format!("{file}#{id}"));
            }
        }
    }
    changed
}

#[tauri::command]
pub async fn lab_changed_builds(app: tauri::AppHandle, agent: State<'_, AgentState>, dir: String) -> Result<Vec<String>, String> {
    let lab = lab_dir(&agent.store)?;
    if lab.to_str() != Some(&dir) { return Err("Lab changed. Reload the plan.".into()); }
    let root = crate::apks::resolve_apks_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || changed_builds(&root, &json!(lab_catalog::list(&lab).0)))
        .await.map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn lab_explore_apk(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    dir: String,
    file: String,
    revision: String,
    scenario: String,
    plan_revision: String,
    seconds: Option<u64>,
    width: Option<u32>,
    reference: Option<bool>,
) -> Result<Value, String> {
    let store = agent.store.clone();
    let root = lab_dir(&store)?;
    if root.to_str() != Some(&dir) || lab_catalog::requirements::scheduled(&root, &plan_revision, &file, &scenario, &revision)? {
        return Err("Select a linked clean case in the current Lab.".into());
    }
    let module = lab_catalog::load(&root, &file, &revision)?;
    module.exploration_controls(&scenario)?;
    let inputs=module.exploration_inputs(&scenario)?;
    let seconds=seconds.unwrap_or_default();
    let width=width.unwrap_or_default();
    let reference=reference.unwrap_or_default();
    super::fresh::explore::limits(seconds,width)?;
    if reference && seconds>0 {return Err("Capture a reference separately from stress.".into());}
    if lab_catalog::requirements::is_quarantined(&root,&plan_revision,&file,&scenario,&revision)? {
        return Err("Release the case before exploring it.".into());
    }
    let spec = module.services().ok_or("Missing draft services")?;
    let plans = module.plans(&root, &file, std::slice::from_ref(&scenario))?;
    let sqlite = configured_target(&module.app, &plans, super::configured_lab(&app)?.sqlite)?
        .filter(|s| s.app == module.app);
    let mut install = super::fresh::Install::prepare(
        &crate::apks::resolve_apks_dir(&app)?, module.fresh_install.as_ref().ok_or("Select a clean APK")?,
        &module.app, module.version_name.as_deref().ok_or("Missing version")?,
    )?;
    let run = json!({"phase":"Exploring APK","row":scenario,"step":0,"startedAt":now_ms(),"queue":[],"results":[],"total":1});
    let (reservation, selection) = reserve_catalog(&store, "", run, async {
        resolve(&app,&module,spec,"").await.map(Some)
    }).await?;
    let selected = selection.ok_or("Missing local services")?;
    crate::commands::routes::list_routes(state.clone(),app.clone()).await?;
    install.instance = selected.draft_run().ok_or("Missing isolated draft")?.to_owned();
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let slot = reservation.0.as_ref().ok_or("Lab reservation expired")?;
        let controls = module.exploration_controls(&scenario)?;
        let rules = module.block.iter().map(|p| bh_proxy::GuardRule { path:p.clone(), method:"*".into(), host:None }).collect();
        let mut graph = Value::Null;
        install.with_device(&app, runner.as_ref(), slot, |serial| {
            if slot.stopped() { return Err("Stopped".into()); }
            let (proxy, stats) = install.capture(&app, runner.clone(), serial, &selected, rules)?;
            let outcome = super::guarded(|| {
                install.install(runner.as_ref(),serial)?;
                let baseline = selected.baseline.as_ref().ok_or("Missing baseline")?;
                if let Some(url) = baseline.connectivity.as_deref() {
                    install.simulate_connectivity(runner.as_ref(),serial,proxy.port,url,|| slot.stopped())?;
                }
                install.wait_for_android(runner.as_ref(),serial,|| slot.stopped())?;
                tauri::async_runtime::block_on(baseline.recheck_before_steps(Some(&selected)))?;
                let condition=module.contract(&scenario);
                graph = install.explore(&runner,serial,slot,controls,&stats.guard,baseline,&selected.routes,sqlite.as_ref(),
                    &inputs,&root,&condition,width,seconds,reference)?;
                Ok(())
            });
            tauri::async_runtime::block_on(proxy.stop());
            outcome
        })?;
        Ok::<_, String>(graph)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn lab_catalog_run(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    file: String,
    revision: String,
    scenarios: Vec<String>,
    regression_dir: Option<String>,
    plan_revision: Option<String>,
    campaign: Option<crate::commands::lab_history::Campaign>,
    regression_partner: Option<String>,
    regression_peer: Option<String>,
    approve_draft: Option<bool>,
    proposal_id: Option<String>,
    proposals: State<'_, Proposals>,
    address: String,
    serial: String,
) -> Result<Option<String>, String> {
    let store = agent.store.clone();
    let dir = lab_dir(&store)?;
    let mut module = lab_catalog::load(&dir, &file, &revision)?;
    if let Some(expected) = &regression_dir {
        if dir.to_str() != Some(expected.as_str()) || scenarios.len() != 1 || proposal_id.is_some()
            || approve_draft == Some(true) || !module.can_schedule(&scenarios[0])
            || (regression_partner.is_some() && regression_peer.is_some())
        {
            return Err("Schedule one eligible draft per profile in the original Lab.".into());
        }
    } else if regression_partner.is_some() || regression_peer.is_some() {
        return Err("Select the original Lab for a scheduled pair.".into());
    }
    if campaign.as_ref().is_some_and(|c| !c.valid() || plan_revision.is_none()) {
        return Err("Invalid campaign metadata.".into());
    }
    if let Some(plan) = plan_revision {
        if regression_dir.is_none() || regression_partner.is_some() || regression_peer.is_some() {
            return Err("Choose a single scheduled plan case.".into());
        }
        let probe = lab_catalog::requirements::scheduled(&dir, &plan, &file, &scenarios[0], &revision)?;
        let held=lab_catalog::requirements::is_quarantined(&dir,&plan,&file,&scenarios[0],&revision)?;
        if held != campaign.as_ref().is_some_and(|c|c.mode=="quarantine") {
            return Err("Run quarantined cases separately.".into());
        }
        if campaign.as_ref().is_some_and(|c| (c.mode == "probes") != probe) {
            return Err("Keep fault probes separate from regression campaigns.".into());
        }
    }
    let proposal = if let Some(id) = proposal_id.as_deref() {
        if approve_draft != Some(true) || scenarios.len() != 1 || store.active_lab_runs() != 0 {
            return Err("Approve one repair while Lab is idle.".into());
        }
        let pending = proposals.approved(&dir, id, &file, &revision)?;
        Some((id, pending.prepare(&dir, &mut module, &scenarios[0])?))
    } else { None };
    let mut plans = module.plans(&dir, &file, &scenarios)?;
    let isolate = module.draft_only(&scenarios[0]);
    if isolate != approve_draft.unwrap_or(false) {
        return Err("Review draft isolation and approve this clean install in Lab.".into());
    }
    let offline = module.services().is_some_and(|c| c.fixture.is_some());
    let mut options = RunOptions {
        contract: campaign.as_ref().map(|_| module.contract(&scenarios[0])),
        campaign,
        app: Some(module.app.clone()),
        ..RunOptions::default()
    };
    let spec = if offline || plans.iter().any(|plan| plan.navigate) {
        options.sqlite = configured_target(&module.app, &plans, super::configured_lab(&app)?.sqlite)?;
        Some(module.services().ok_or("Missing navigation services")?)
    } else {
        None
    };
    let mut run = json!({
        "catalog": file, "row": scenarios[0], "step": 0, "phase": "Preparing",
        "queue": &scenarios[1..], "results": [], "total": plans.len(), "startedAt": now_ms(), "device": serial,
    });
    if regression_dir.is_some() {
        run["regression"] = json!({"partner": regression_partner, "peer": regression_peer});
    }
    let serial = if let Some(fresh) = &module.fresh_install {
        run["device"] = Value::Null;
        if module.parallel_install() {
            run["profile"] = json!(fresh.avd);
            run["claims"] = json!([file]);
            format!("profile:{}", fresh.avd.to_ascii_lowercase())
        } else {
            String::new()
        }
    } else {
        serial
    };
    let (reservation, mut selection) = reserve_catalog(&store, &serial, run, async {
        match spec {
            Some(spec) => resolve(&app, &module, spec, &address).await.map(Some),
            None => Ok(None),
        }
    }).await?;
    if let Some(selection) = &selection {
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
    }
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    if let Some(spec) = &module.fresh_install {
        let mut selected = selection.take().ok_or("Missing local services for a clean install")?;
        verify(&state.routes.read().unwrap_or_else(|e| e.into_inner()), &selected)?;
        let root = crate::apks::resolve_apks_dir(&app)?;
        let mut install = super::fresh::Install::prepare(
            &root, spec, &module.app, module.version_name.as_deref().ok_or("Missing app version")?,
        )?;
        if isolate {
            if store.lab_run_stopped(&serial) { return Err("Run stopped before draft isolation.".into()); }
            if let Some((id, _)) = &proposal {
                proposals.approved(&dir, id, &file, &revision)?;
            }
            lab_catalog::load(&dir, &file, &revision)?;
            let baseline = selected.baseline.as_mut().ok_or("Missing local draft fixture.")?;
            baseline.isolate_draft().await?;
            baseline.version = module.version_name.clone();
            options.baseline = Some(baseline.clone());
            if let Some((id, scenario)) = proposal {
                lab_catalog::append(&dir, &file, &revision, Addition::Scenario(scenario))?;
                proposals.resolve(&dir, id, None)?;
            }
        }
        if let Some(id) = selected.draft_run() {
            install.instance = id.to_owned();
        }
        plans[0].out.push(&install.instance);
        options.fresh = Some((install, selected));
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
                options: RunOptions { business: Some(plan.business.clone()), ..options.clone() },
                group: None,
                continue_on_failure: false,
                variant: None,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if store.lab_run_stopped(&serial) {
        return Err("Catalog run stopped during setup.".into());
    }
    store.update_lab_run_at(&serial, |run| run["test"] = json!(jobs[0].test));
    let prepare = || -> Result<Option<HashSet<String>>, String> {
        for plan in plans {
            std::fs::create_dir_all(&plan.out)
                .and_then(|_| std::fs::write(plan.out.join("plan.yaml"), &plan.yaml))
                .map_err(|e| e.to_string())?;
        }
        let Some(selection) = selection else { return Ok(None) };
        let mut active = state.routes.write().unwrap_or_else(|e| e.into_inner());
        verify(&active, &selection)?;
        selection.configure(&state.host_stats.guard, options.guard_rules(), offline || module.local.is_some());
        let keys = selection.routes.iter().map(|r| r.key.clone()).collect();
        Ok(Some(std::mem::replace(&mut active.enabled, keys)))
    };
    let previous = prepare()?;
    let attempt = regression_dir.and_then(|_| options.fresh.as_ref().map(|(install, _)| install.instance.clone()));
    if let Some(id) = &attempt {
        store.update_lab_run_at(&serial, |run| run["regression"]["id"] = json!(id));
    }
    launch_jobs(app, store, dir, Some(runner), jobs, Some(serial), options, previous, false);
    reservation.hand_off();
    Ok(attempt)
}

fn configured_target(app: &str, plans: &[lab_catalog::Plan], sqlite: Option<bh_config::LabSqlite>) -> Result<Option<bh_config::LabSqlite>, String> {
    for (database, table) in plans.iter().filter_map(|plan| plan.business.sqlite_target()) {
        if !sqlite.as_ref().is_some_and(|s| s.app == app && s.database == database && s.table == table) {
            return Err("SQLite expectation must match the app, database and table in [lab.sqlite] before running".into());
        }
    }
    Ok(sqlite)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_replaced_or_missing_apks_with_unchanged_filenames() {
        let dir=std::env::temp_dir().join(bh_routes::share::new_uuid());
        std::fs::create_dir(&dir).unwrap();
        let path=dir.join("local.apk");
        std::fs::write(&path,b"first").unwrap();
        let digest=bh_agent::lab::baseline::file_revision(&path).unwrap();
        let catalog=json!([{"file":"catalog/a.toml","fresh_install":{"apk":"local.apk"},"scenarios":[
            {"id":"first","last":{"runContext":{"apk":digest}}}]}]);
        assert!(changed_builds(&dir,&catalog).is_empty());
        std::fs::write(&path,b"second").unwrap();
        assert_eq!(changed_builds(&dir,&catalog),["catalog/a.toml#first"]);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(changed_builds(&dir,&catalog),["catalog/a.toml#first"]);
        std::fs::remove_dir(dir).unwrap();
    }

    fn attached(file: &LoadedFile) -> bh_proxy::SharedRoutes {
        Arc::new(std::sync::RwLock::new(bh_proxy::ActiveRoutes {
            routes: file.routes.clone(), ..Default::default()
        }))
    }

    #[tokio::test]
    async fn catalog_reserves_before_reading_shared_state_and_releases_on_failure() {
        let store = Arc::new(AgentStore::new(Default::default()));
        let spec = Services { environment: "local".into(), services: vec!["cart".into()], fixture: None };
        let (first, _) = reserve_catalog(&store, "one", json!({}), async { Ok(None) }).await.unwrap();
        let attempt = || reserve_catalog(&store, "two", json!({}), async { external_file("", &spec).await.map(|_| None) });
        assert!(attempt().await.err().unwrap().contains("already in progress"));
        assert_eq!(store.active_lab_runs(), 1);
        drop(first);
        assert!(!attempt().await.err().unwrap().contains("already in progress"));
        assert_eq!(store.active_lab_runs(), 0);
        let (next, _) = reserve_catalog(&store, "two", json!({}), async { Ok(None) }).await.unwrap();
        next.hand_off();
        assert_eq!(store.active_lab_runs(), 1);
        store.finish_lab_run("two");
    }

    #[tokio::test]
    async fn cancelling_discovery_releases_the_catalog_reservation() {
        let store = Arc::new(AgentStore::new(Default::default()));
        let spec = Services { environment: "local".into(), services: vec!["cart".into()], fixture: None };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let mut setup = Box::pin(reserve_catalog(&store, "one", json!({}), async { external_file(&address, &spec).await.map(|_| None) }));
        tokio::select! {
            connection = listener.accept() => { connection.unwrap(); }
            _ = &mut setup => panic!("discovery finished without a response"),
            _ = tokio::time::sleep(std::time::Duration::from_secs(3)) => panic!("discovery did not start"),
        }
        assert_eq!(store.active_lab_runs(), 1);
        drop(setup);
        assert_eq!(store.active_lab_runs(), 0);
    }

    #[test]
    fn one_new_receipt_is_required_even_after_a_passing_ui_check() {
        let simulation = Simulation {
            target: "http://127.0.0.1:5000".into(),
            endpoint: bh_core::routes::PostEndpoint { service: "shop".into(), path: "/shop/submit".into() },
            before: 3,
            run: None,
            can_cancel: false,
            delivery: None, receiver_instance: None,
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
            service_revisions: None,
            draft: None,
            reads: vec![],
            connectivity: Some("http://10.0.2.2:8123/probe".into()),
            simulation: None,
            version: Some("2.0".into()),
        };
        let mut report = json!({"ok": true, "steps": [], "failed": 0});
        baseline.annotate(&mut report, &Ok(Verification::Fixture)).unwrap();
        assert_eq!(report["ok"], true);
        assert_eq!(report["baseline"]["verifiedAfter"], true);
        assert_eq!(report["baseline"]["androidConnectivity"], "simulated");
        let mut report = blocked_report(report, &["POST /orders".into()]);
        baseline.annotate(&mut report, &Err("Changed inventory".into())).unwrap_err();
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
    fn sqlite_checks_require_the_configured_app_and_table_before_dispatch() {
        let module: lab_catalog::Module = toml::from_str(r#"
            version = 1
            app = "dev.example.shop"
            name = "Shop"
            block = ["/orders"]
            local = {environment="demo", services=["cart"]}
            actions = [{id="next", name="Advance", from="cart", to="draft", steps=[{visible="go",tap=true},{visible="summary"}]}]
            [[scenarios]]
            id = "draft"
            name = "Save"
            feature = "Cart"
            requires = "Open cart"
            mode = "navigate"
            actions = ["next"]
            expect = {sqlite={database="cart.db",table="items",before=0,after=1}}
        "#).unwrap();
        let plans = module.plans(std::path::Path::new("."), "catalog/cart.toml", &["draft".into()]).unwrap();
        let mut db = bh_config::LabSqlite { app: module.app.clone(), database: "cart.db".into(), table: "items".into() };
        assert!(configured_target(&module.app, &plans, None).is_err());
        assert!(configured_target("dev.example.other", &plans, Some(db.clone())).is_err());
        assert!(configured_target(&module.app, &plans, Some(db.clone())).is_ok());
        db.table = "orders".into();
        assert!(configured_target(&module.app, &plans, Some(db)).is_err());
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
        let spec: Services = serde_json::from_value(json!({
            "environment":"lab", "services":["shop"], "fixture":{
                "id":"demo", "service":"shop", "simulate_post":{"service":"shop","path":"/shop/submit"}
            }
        })).unwrap();
        let error = check_protection(&spec, &["/Shop/*".into()]).unwrap_err();
        assert!(error.contains("protected path"));
    }

    #[test]
    fn clean_installs_keep_routes_and_blocked_requests_private_without_a_simulation() {
        let routes = bh_core::parse_route_file(r#"{"version":1,"name":"shop","routes":[
            {"id":"cart","match":{"pathPrefix":"/cart"},"target":"http://127.0.0.1:9000"},
            {"id":"extra","match":{"pathPrefix":"/extra"},"target":"http://127.0.0.1:9001"}
        ]}"#).unwrap().routes;
        let selected = Selection {
            label: "shop".into(), routes: vec![routes[0].clone()],
            baseline: Some(Baseline {
                target: routes[0].target.clone(), environment: "shop".into(), fixture: "demo".into(),
                service_revisions: None,
                reads: vec![], draft: None, connectivity: None, simulation: None, version: None,
            }),
        };
        let mut active = bh_proxy::ActiveRoutes {
            enabled: [routes[1].key.clone()].into(), routes, ..Default::default()
        };
        let mock = serde_json::from_value(json!({
            "id":"preview", "method":"GET", "path":"/cart", "body":{"source":"mock"}
        })).unwrap();
        bh_proxy::mocks::put(&mut active.mocks, mock).unwrap();
        let rule = bh_proxy::GuardRule { method: "*".into(), host: None, path: "/cart/write".into() };
        let (table, first) = selected.private_capture(&active, vec![rule.clone()]).unwrap();
        let (_, second) = selected.private_capture(&active, vec![rule]).unwrap();
        assert_eq!(active.enabled, [active.routes[1].key.clone()].into());
        active.routes.clear();
        assert!(selected.private_capture(&active, vec![]).is_err());
        let table = table.read().unwrap();
        assert_eq!(active.mocks.len(), 1);
        assert!(table.mocks.is_empty());
        assert_eq!(table.routes, selected.routes);
        assert_eq!(table.enabled, [selected.routes[0].key.clone()].into());
        assert!(first.guard.local_only() && second.guard.local_only());
        assert!(first.guard.check("POST", "shop.invalid", "/cart/write").is_some());
        assert!(second.guard.take_hits().is_empty());
        assert_eq!(first.guard.take_hits(), ["POST /cart/write"]);
    }

    #[tokio::test]
    async fn clean_setup_rejects_a_fixture_that_changed_during_boot() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = format!("http://{}", listener.local_addr().unwrap());
        let routes = bh_core::parse_route_file(&json!({
            "version":1, "name":"shop", "routes":[
                {"id":"cart","match":{"pathPrefix":"/cart"},"target":target,"health":"/health"}
            ]
        }).to_string()).unwrap().routes;
        let spec = serde_json::from_value(json!({
            "environment":"shop","services":["cart"],"fixture":{"id":"demo","service":"cart","service_revisions":{"cart":"v1"}}
        })).unwrap();
        let server = tokio::spawn(async move {
            for (ready, build) in [(true, "v1"), (true, "v2"), (false, "v1")] {
                for path in ["/health", "/.well-known/beholder-lab"] {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    let mut buf = [0; 1024];
                    let size = stream.read(&mut buf).await.unwrap();
                    assert!(String::from_utf8_lossy(&buf[..size]).starts_with(&format!("GET {path} ")));
                    let body = json!({"version":1,"environment":"shop","fixture":"demo","ready":ready,"serviceRevisions":{"cart":build}}).to_string();
                    let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    stream.write_all(response.as_bytes()).await.unwrap();
                }
            }
        });
        let loaded = LoadedFile { path: String::new(), name: "shop".into(), error: None, routes };
        let selected = check_services(loaded.clone(), &spec, true, &attached(&loaded)).await.unwrap();
        let baseline = selected.baseline.as_ref().unwrap();
        let error = baseline.recheck_before_steps(Some(&selected)).await.unwrap_err();
        assert!(error.contains("service revisions"));
        assert!(baseline.recheck_before_steps(Some(&selected)).await.is_err());
        server.await.unwrap();
        let error = baseline.recheck_before_steps(Some(&selected)).await.unwrap_err();
        assert!(error.contains("failed local health checks for cart"));
    }

    #[tokio::test]
    async fn draft_evidence_rechecks_the_provider_and_fails_a_drained_write() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = format!("http://{}", socket.local_addr().unwrap());
        let file = bh_core::parse_route_file(&json!({
            "version":1,"name":"local","routes":[
                {"id":"cart","match":{"pathPrefix":"/cart"},"target":target,"health":"/health"}
            ]
        }).to_string()).unwrap();
        let loaded = LoadedFile { path: String::new(), name: file.name, error: None, routes: file.routes };
        let spec: Services = serde_json::from_value(json!({
            "environment":"local","services":["cart"],
            "fixture":{"id":"demo","service":"cart","draft_revision":"shop-v2","service_revisions":{"cart":"v1"}}
        })).unwrap();
        let server = tokio::spawn(async move {
            for i in 0..5 {
                let (mut stream, _) = socket.accept().await.unwrap();
                let mut buf = [0; 2048];
                let n = stream.read(&mut buf).await.unwrap();
                let path = if i == 0 { "/health" } else { "/.well-known/beholder-lab" };
                assert!(String::from_utf8_lossy(&buf[..n]).starts_with(&format!("GET {path} ")));
                let body = json!({
                    "version":1,"environment":"local","fixture":"demo","ready":true,
                    "serviceRevisions":{"cart":if i == 4 { "v2" } else { "v1" }},
                    "draft":{"revision":"shop-v2","orders":0,"outbox":0,"pending":0,"enqueued":u8::from(i == 3)}
                }).to_string();
                let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let baseline = check_services(loaded.clone(), &spec, true, &attached(&loaded)).await.unwrap().baseline.unwrap();
        let mut report = json!({"ok":true,"steps":[],"failed":0});
        baseline.annotate(&mut report, &baseline.check(None, || false).await).unwrap();
        assert_eq!(report["baseline"]["draft"]["before"]["revision"], "shop-v2");
        assert_eq!(report["baseline"]["serviceRevisions"]["cart"], "v1");
        assert_eq!(report["baseline"]["draft"]["after"]["enqueued"], 0);
        assert_eq!(report["baseline"]["verifiedAfter"], true);
        baseline.annotate(&mut report, &baseline.check(None, || false).await).unwrap_err();
        assert_eq!(report["ok"], false);
        assert_eq!(report["baseline"]["verifiedAfter"], false);
        assert_eq!(report["baseline"]["draft"]["after"]["enqueued"], 1);
        assert!(report["steps"][0]["reason"].as_str().unwrap().contains("1 enqueued"));
        let error = baseline.check(None, || false).await.unwrap_err();
        assert!(error.contains("service revisions"));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn four_local_runs_share_one_receiver_without_sharing_receipts() {
        use bh_proxy::guard::{LAB_RECEIPT, LAB_RUN};
        use std::time::Duration;
        use tokio::io::{AsyncBufReadExt, BufReader};

        let mut receiver = tokio::process::Command::new("node")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/lab-pilot/receiver.mjs"))
            .stdout(std::process::Stdio::piped()).kill_on_drop(true).spawn().unwrap();
        let mut lines = BufReader::new(receiver.stdout.take().unwrap()).lines();
        let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await.unwrap().unwrap().unwrap();
        let file = bh_core::parse_route_file(&line).unwrap();
        let loaded = LoadedFile { path: String::new(), name: file.name, error: None, routes: file.routes };
        let shared = Arc::new(std::sync::RwLock::new(bh_proxy::ActiveRoutes {
            routes: loaded.routes.clone(), enabled: ["unrelated".to_owned()].into(), ..Default::default()
        }));
        let spec: Services = serde_json::from_value(json!({
            "environment":"checkout-preview", "services":["cart"],
            "fixture":{"id":"draft-v1", "service":"cart", "simulate_post":{"service":"cart", "path":"/cart/submit"}}
        })).unwrap();
        let submit = || async {
            let selection = check_services(loaded.clone(), &spec, true, &attached(&loaded)).await.unwrap();
            let (routes, stats) = selection.private_capture(&shared.read().unwrap(), vec![]).unwrap();
            let baseline = selection.baseline.unwrap();
            let handle = bh_proxy::start_mitm_with_stats(
                0, &bh_ca::generate_ca().unwrap(), 1024, Arc::new(bh_core::RecordingSink::default()),
                bh_proxy::MetroBypass { port: 8081, enabled: false }, Default::default(), stats.clone(), routes,
            ).await.unwrap();
            let client = reqwest::Client::builder().timeout(Duration::from_secs(5))
                .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
                .build().unwrap();
            let post = || client.post("http://demo.invalid/cart/submit")
                .header(LAB_RUN, "untrusted").header(LAB_RECEIPT, "untrusted").body(r#"{"orderId":"demo-42"}"#);
            let response = post().send().await.unwrap();
            assert_eq!(response.status(), 200);
            assert!(!response.headers().contains_key(LAB_RUN));
            assert!(!response.headers().contains_key(LAB_RECEIPT));
            baseline.check(Some(&stats.guard), || false).await.unwrap();
            assert_eq!(post().send().await.unwrap().status(), 403);
            handle.stop().await;
            (baseline, stats)
        };
        let (a, b, c, d) = tokio::join!(submit(), submit(), submit(), submit());
        assert_eq!(shared.read().unwrap().enabled, ["unrelated".to_owned()].into());
        let runs = [a, b, c, d];
        let mut receipts = HashSet::new();
        for (i, (baseline, stats)) in runs.iter().enumerate() {
            let mut report = json!({});
            let proof = baseline.check(Some(&stats.guard), || true).await;
            baseline.annotate(&mut report, &proof).unwrap();
            let run = report["baseline"]["simulation"]["runId"].as_str().unwrap();
            let receipt = stats.guard.simulation_receipt(run).unwrap();
            assert_eq!(report["baseline"]["simulation"]["receiptId"], receipt);
            assert_eq!(report["baseline"]["simulation"]["pending"], 0);
            assert_eq!(report["baseline"]["simulation"]["accepted"], 1);
            assert!(receipts.insert(receipt));
            let foreign = &runs[(i + 1) % runs.len()].1.guard;
            assert!(baseline.check(Some(foreign), || false).await.unwrap_err().contains("receipt"));
        }
        let selected = check_services(loaded.clone(), &spec, true, &attached(&loaded)).await.unwrap();
        let (_, stats) = selected.private_capture(&shared.read().unwrap(), vec![]).unwrap();
        let baseline = selected.baseline.unwrap();
        let mut stopped = json!({"ok":false});
        baseline.annotate(&mut stopped, &baseline.check(Some(&stats.guard), || true).await).unwrap();
        let proof = &stopped["baseline"]["simulation"];
        assert_eq!(proof["cancelled"], true);
        assert_eq!(proof["verified"], false);
        assert_eq!(proof["accepted"], 0);
        assert_eq!(proof["pending"], 0);
        assert!(proof["receiptId"].is_null());
        receiver.kill().await.unwrap();
    }

    #[tokio::test]
    async fn lists_all_missing_routes_before_probing_any_service() {
        let loaded = LoadedFile { path: String::new(), name: "Lab".into(), error: None, routes: vec![] };
        let spec = Services { environment: "Lab".into(), services: vec!["cart".into(), "stock".into()], fixture: None };
        let error = check_services(loaded.clone(), &spec, true, &attached(&loaded)).await.err().unwrap();
        assert!(error.contains("0 of 2"));
        assert!(error.contains("cart, stock"));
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
            for url in ["/health", bh_core::DISCOVERY_PATH, "/health", bh_core::DISCOVERY_PATH] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = [0; 2048];
                let n = stream.read(&mut buf).await.unwrap();
                assert!(String::from_utf8_lossy(&buf[..n]).starts_with(&format!("GET {url} ")));
                let body = if url == "/health" { "ok" } else { &discovery };
                let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let spec = Services {
            environment: "br".into(),
            services: vec!["cart".into()],
            fixture: None,
        };
        let file = load_file(path.to_str().unwrap()).await;
        let attached = connected(std::slice::from_ref(&file), "Shop").unwrap();
        assert!(connected(&[], "Shop").is_err());
        assert!(connected(&[file.clone(), file.clone()], "Shop").is_err());
        let inactive = bh_proxy::SharedRoutes::default();
        let error = check_services(file.clone(), &spec, true, &inactive).await.err().unwrap();
        assert!(error.contains("Missing or changed routes include cart"));
        let active = self::attached(&file);
        let direct = check_services(local_file(attached).await.unwrap(), &spec, true, &active).await.unwrap();
        assert_eq!(direct.label, "Shop");
        let selected = check_services(external_file(&address, &spec).await.unwrap(), &spec, false, &active).await.unwrap();
        assert_eq!(selected.routes, direct.routes);
        assert_eq!(selected.routes.len(), 1);
        assert_eq!(selected.routes[0].id, "cart");
        local["routes"][0]["target"] = json!("http://127.0.0.1:1");
        std::fs::write(&path, local.to_string()).unwrap();
        assert!(local_file(file).await.unwrap_err().contains("changed"));
        assert!(external_file(&address, &spec).await.unwrap_err().contains("differ"));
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
        assert!(verify(&active, &selected).unwrap_err().contains("cart"));
        active.routes[0] = route;
        active.routes[0].target = "http://127.0.0.1:11000".into();
        assert!(verify(&active, &selected).is_err());
    }
}
