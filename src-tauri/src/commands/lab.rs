use crate::state::{AgentState, AppState};
use bh_agent::lab::{baseline, RunContext};
use bh_agent::{AgentStore, LabSlot};
use bh_device::{CommandRunner, DeviceScanner, DeviceState, RealRunner, RealSdkRunner};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

pub mod catalog;
mod context;
mod fresh;
pub mod queue;
pub mod replay;
mod resources;
mod shots;

fn argent_program() -> Vec<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    vec![shell, "-lic".into(), "exec argent \"$@\"".into(), "argent".into()]
}

#[derive(Debug, Default, Clone, Deserialize)]
struct GuardRequest {
    method: String,
    path: String,
    host: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
struct GuardOptions {
    #[serde(default)]
    local_only: bool,
    #[serde(default)]
    allow_writes: bool,
    #[serde(default)]
    requests: Vec<GuardRequest>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct RunOptions {
    avd: Option<String>,
    apk: Option<String>,
    app: Option<String>,
    #[serde(default)]
    clear_data: bool,
    setup: Option<String>,
    #[serde(default)]
    grant: Vec<String>,
    #[serde(default)]
    sync_clock: bool,
    #[serde(default)]
    quiet_device: bool,
    #[serde(default)]
    checkpoint: bool,
    #[serde(default)]
    capture: bool,
    #[serde(default)]
    wait_updates: bool,
    #[serde(default)]
    guard: GuardOptions,
    #[serde(default)]
    routes: Vec<String>,
    mocks: Option<String>,
    #[serde(skip)]
    answers: Vec<bh_proxy::Mock>,
    #[serde(skip)]
    setup_of: bh_agent::lab::SetupOf,
    #[serde(skip)]
    sqlite: Option<bh_config::LabSqlite>,
    #[serde(skip)]
    baseline: Option<catalog::Baseline>,
    #[serde(skip)]
    business: Option<bh_agent::lab_catalog::Business>,
    #[serde(skip)]
    fresh: Option<(fresh::Install, catalog::Selection)>,
    #[serde(skip)]
    campaign: Option<super::lab_history::Campaign>,
    #[serde(skip)]
    contract: Option<String>,
}

impl RunOptions {
    fn guard_rules(&self) -> Vec<bh_proxy::GuardRule> {
        if self.guard.allow_writes {
            return Vec::new();
        }
        self.guard
            .requests
            .iter()
            .map(|r| bh_proxy::GuardRule { method: r.method.clone(), path: r.path.clone(), host: r.host.clone().filter(|h| !h.is_empty()) })
            .collect()
    }
}

struct Job {
    scenario: String,
    row: String,
    test: String,
    vars: Value,
    out: PathBuf,
    options: RunOptions,
    group: Option<String>,
    continue_on_failure: bool,
    variant: Option<PathBuf>,
}

#[derive(Default)]
struct Prepared {
    installed: Option<String>,
    updated: Option<String>,
    signed_in: Option<String>,
}

impl Prepared {
    fn app_reset(&mut self) {
        self.updated = None;
        self.signed_in = None;
    }
}

fn lab_dir(store: &AgentStore) -> Result<PathBuf, String> {
    store.lab_path().ok_or_else(|| "no lab folder: choose one in the Lab view".into())
}

fn some(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

#[tauri::command]
pub fn lab_ci_pair() -> Option<Vec<String>> {
    let mut args = std::env::args().skip(1);
    (args.next().as_deref() == Some("--lab-regression")).then(|| args.collect())
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegressionSummary {
    attempts: [u64; 4],
    overlaps: [u64; 2],
}

#[tauri::command]
pub async fn lab_ci_finish(app: tauri::AppHandle, agent: State<'_, AgentState>, summary: Option<RegressionSummary>) -> Result<(), String> {
    if lab_ci_pair().is_none() {
        return Err("Start Beholder with --lab-regression first.".into());
    }
    while agent.store.active_lab_runs() != 0 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    println!("BEHOLDER_RESULT {}", json!(summary));
    app.exit(if summary.is_some() { 0 } else { 1 });
    Ok(())
}

#[tauri::command]
pub async fn lab_read(agent: State<'_, AgentState>) -> Result<Value, String> {
    let store = agent.store.clone();
    tauri::async_runtime::spawn_blocking(move || store.lab().unwrap_or(Value::Null))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn lab_progress(agent: State<'_, AgentState>) -> Value {
    agent.store.lab_progress().unwrap_or(Value::Null)
}

#[tauri::command]
pub async fn lab_set_dir(app: tauri::AppHandle, dir: String) -> Result<(), String> {
    if !Path::new(&dir).is_dir() {
        return Err(format!("{dir} is not a folder"));
    }
    let config_dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let (next, changed) = bh_config::update(&config_dir, |c| c.lab.dir = Some(dir)).map_err(|e| e.to_string())?;
    if changed {
        let _ = app.emit("config-changed", &next);
    }
    Ok(())
}

#[tauri::command]
pub fn lab_create_matrix(agent: State<'_, AgentState>, name: String, test: String) -> Result<String, String> {
    bh_agent::lab::create_matrix(&lab_dir(&agent.store)?, &name, &test)
}

#[tauri::command]
pub fn lab_create_suite(agent: State<'_, AgentState>, name: String) -> Result<String, String> {
    bh_agent::lab_suite::create(&lab_dir(&agent.store)?, &name)
}

#[tauri::command]
pub fn lab_save_suite(agent: State<'_, AgentState>, file: String, scenarios: Vec<String>) -> Result<String, String> {
    bh_agent::lab_suite::save(&lab_dir(&agent.store)?, &file, &scenarios)
}

#[tauri::command]
pub fn lab_delete_suite(agent: State<'_, AgentState>, file: String) -> Result<(), String> {
    bh_agent::lab_suite::delete(&lab_dir(&agent.store)?, &file)
}

#[tauri::command]
pub fn lab_delete_matrix(agent: State<'_, AgentState>, file: String) -> Result<(), String> {
    bh_agent::lab::delete_matrix(&lab_dir(&agent.store)?, &file)
}

#[tauri::command]
pub fn lab_set_rows(agent: State<'_, AgentState>, file: String, rows: Vec<Value>) -> Result<(), String> {
    bh_agent::lab::set_rows(&lab_dir(&agent.store)?, &file, &rows)
}

#[tauri::command]
pub fn lab_create_test(agent: State<'_, AgentState>, name: String, app: Option<String>) -> Result<String, String> {
    bh_agent::lab::create_test(&lab_dir(&agent.store)?, &name, app.as_deref())
}

#[tauri::command]
pub fn lab_create_map_test(
    agent: State<'_, AgentState>,
    name: String,
    app: String,
    path: Vec<bh_agent::lab::Checkpoint>,
) -> Result<String, String> {
    bh_agent::lab::create_map_test(&lab_dir(&agent.store)?, &name, &app, &path)
}

#[tauri::command]
pub fn lab_make_value(agent: State<'_, AgentState>, test: String, literal: String, name: String) -> Result<(), String> {
    bh_agent::lab::make_value(&lab_dir(&agent.store)?, &test, &literal, &name)
}

#[tauri::command]
pub fn lab_delete_test(agent: State<'_, AgentState>, test: String) -> Result<(), String> {
    bh_agent::lab::delete_test(&lab_dir(&agent.store)?, &test)
}

#[tauri::command]
pub fn lab_open(agent: State<'_, AgentState>, path: String) -> Result<(), String> {
    let dir = lab_dir(&agent.store)?;
    let target = if path.is_empty() {
        dir
    } else {
        if path.split('/').any(|part| part.is_empty() || part == "..") {
            return Err(format!("invalid path: {path}"));
        }
        dir.join(path)
    };
    tauri_plugin_opener::open_path(&target, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn lab_artifact(agent: State<'_, AgentState>, path: String) -> Result<String, String> {
    use base64::Engine;
    let dir = lab_dir(&agent.store)?.canonicalize().map_err(|e| e.to_string())?;
    let file = Path::new(&path).canonicalize().map_err(|e| format!("{path}: {e}"))?;
    if !file.starts_with(&dir) || file.extension().is_none_or(|ext| ext != "png") {
        return Err(format!("{path} is not an image inside the lab folder"));
    }
    let bytes = std::fs::read(&file).map_err(|e| format!("{path}: {e}"))?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[tauri::command]
pub fn lab_stop(
    agent: State<'_, AgentState>,
    serial: Option<String>,
    run_id: Option<u64>,
) -> Result<(), String> {
    let pids = match (run_id, serial.as_deref()) {
        (Some(id), None) => agent.store.stop_selected_run(id, None)?.into_iter().collect(),
        (None, serial) => agent.store.stop_lab_runs(serial)?,
        _ => return Err("Choose a single stop target.".into()),
    };
    for pid in pids {
        bh_agent::lab::stop(pid);
    }
    Ok(())
}

#[derive(Debug, Default, Clone)]
struct RunRequest {
    matrix: Option<String>,
    matrices: Option<Vec<String>>,
    suite: Option<String>,
    test: Option<String>,
    rows: Vec<String>,
    serial: Option<String>,
    options: Option<Value>,
    environment: Option<String>,
    profile: Option<String>,
    allow_writes: Option<bool>,
}

struct Plan {
    jobs: Vec<Job>,
    base: RunOptions,
    serial: Option<String>,
    running: Value,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    serial: String,
    matrix: Option<String>,
    matrices: Option<Vec<String>>,
    suite: Option<String>,
    test: Option<String>,
    #[serde(default)]
    rows: Vec<String>,
    environment: Option<String>,
    options: Option<Value>,
    allow_writes: Option<bool>,
}

fn needs_capture(base: &RunOptions, jobs: &[Job]) -> bool {
    base.fresh.is_none() && (base.capture || base.guard.local_only || !base.guard_rules().is_empty() || !base.routes.is_empty() || some(&base.mocks).is_some() || jobs.iter().any(|j| j.options.wait_updates))
}

fn is_exclusive(base: &RunOptions, jobs: &[Job]) -> bool {
    base.fresh.is_some() || jobs.iter().any(|j| j.scenario.starts_with("catalog/"))
}

fn protect_suite(dir: &Path, suite: &str, environment: Option<&str>, options: Option<&Value>, writes: bool) -> Result<(), String> {
    let Some(file) = bh_agent::lab_suite::environment(dir, suite) else { return Ok(()) };
    let required = bh_agent::lab_env::load(dir, &file)?;
    let guard = &required["guard"];
    let guarded = guard["allow_writes"] != true && guard["requests"].as_array().is_some_and(|v| !v.is_empty());
    if !guarded && guard["local_only"] != true && required["mocks"].is_null() && required["routes"].is_null() {
        return Ok(());
    }
    let chosen = environment.unwrap_or(&file).trim_start_matches("environments/").trim_end_matches(".toml");
    if file != format!("environments/{chosen}.toml") || (guarded && writes)
        || options.is_some_and(|o| ["guard", "routes", "mocks", "app"].iter().any(|k| !o[*k].is_null() && o[*k] != required[*k]))
    {
        return Err(format!("{suite} requires the protections in {file}. Run it separately in that environment."));
    }
    Ok(())
}

fn plan_run(dir: &Path, request: RunRequest) -> Result<Plan, String> {
    let RunRequest { matrix, matrices, suite, test, rows, serial, options, environment, profile, allow_writes } = request;
    if let Some(file) = &suite {
        protect_suite(dir, file, environment.as_deref(), options.as_ref(), allow_writes == Some(true))?;
    }
    let env_file = match environment {
        Some(e) => Some(e).filter(|e| !e.is_empty()),
        None => matrix
            .as_deref()
            .and_then(|m| bh_agent::lab::matrix_environment(dir, m))
            .or_else(|| suite.as_deref().and_then(|s| bh_agent::lab_suite::environment(dir, s))),
    };
    let setup_of = bh_agent::lab::SetupOf::new(dir, env_file.as_deref(), profile.as_deref());
    let column = profile.as_ref().map(|profile| json!({ "environment": env_file.as_deref().unwrap_or_default(), "profile": profile }));
    let mut env = env_file.map(|f| bh_agent::lab_env::load(dir, &f)).transpose()?;
    if let Some(profile) = profile.as_deref().filter(|p| !p.is_empty()) {
        let profile = bh_agent::lab_plan::load(dir, bh_agent::lab_plan::PROFILES, profile)?;
        env = Some(bh_agent::lab_plan::with_profile(env.unwrap_or(Value::Null), &profile));
    }
    let request = options.unwrap_or(Value::Null);
    let resolve = |scenario: Option<&str>| -> Result<RunOptions, String> {
        let env_app = env.as_ref().is_some_and(|e| e["app"].is_string());
        let matrix_run = scenario.filter(|s| !env_app && s.starts_with("matrices/")).and_then(|m| bh_agent::lab::matrix_app(dir, m)).map_or(Value::Null, |app| json!({ "app": app }));
        let merged = bh_agent::lab_env::run_options(env.as_ref(), &[&matrix_run, &request], allow_writes.filter(|a| *a));
        let mut options: RunOptions = serde_json::from_value(merged).map_err(|e| format!("invalid run options: {e}"))?;
        options.setup_of = setup_of.clone();
        if let Some(setup) = some(&options.setup) {
            bh_agent::lab::valid_test(dir, setup)?;
        }
        if let Some(app) = some(&options.app) {
            bh_agent::lab::valid_app(app)?;
        }
        if (options.clear_data || !options.grant.is_empty() || options.wait_updates) && some(&options.app).is_none() {
            return Err("set the app package to clear its data, grant permissions or wait for app updates".into());
        }
        Ok(options)
    };
    let env_vars = env.clone().unwrap_or(Value::Null);
    let mut all = matrices.unwrap_or_default();
    if let (true, Some(suite)) = (all.is_empty(), &suite) {
        all.extend(bh_agent::lab_suite::scenarios(dir, suite)?);
    }
    let scenarios: Vec<(String, Option<Vec<String>>)> = match (&matrix, &test) {
        _ if !all.is_empty() => all.into_iter().map(|s| (s, None)).collect(),
        (Some(matrix), _) => vec![(matrix.clone(), Some(rows))],
        (None, Some(test)) => vec![(test.clone(), None)],
        (None, None) => return Err("nothing to run".into()),
    };
    let base = resolve(scenarios.first().map(|(s, _)| s.as_str()))?;
    let mut jobs = Vec::new();
    for (scenario, rows) in &scenarios {
        let options = resolve(Some(scenario))?;
        if scenarios.len() > 1 && some(&options.setup) == Some(scenario.as_str()) {
            continue;
        }
        jobs.extend(match behind_first_test(dir, scenario)? {
            Some((folder, suite)) if options.checkpoint => suite_jobs(dir, &suite, folder, &env_vars, &options)?,
            _ => scenario_jobs(dir, scenario, rows.as_deref(), &env_vars, options)?,
        });
    }
    if let Some(column) = &column {
        let named = |key: &str| column[key].as_str().unwrap_or_default();
        let place = |out: &Path| bh_agent::lab::column_out(dir, out, named("environment"), named("profile"));
        for job in &mut jobs {
            job.out = place(&job.out);
            job.variant = job.variant.as_deref().map(place);
        }
    }
    let first = jobs.first().ok_or("no rows to run")?;
    let mut claims: Vec<String> = jobs.iter().map(|j| j.out.display().to_string()).collect();
    claims.sort();
    claims.dedup();
    let running = json!({
        "matrix": first.scenario.starts_with("matrices/").then_some(&first.scenario),
        "suite": suite,
        "test": test,
        "row": first.row,
        "queue": [],
        "results": [],
        "total": jobs.len(),
        "step": 0,
        "phase": "Preparing",
        "startedAt": now_ms(),
        "exclusive": is_exclusive(&base, &jobs),
        "claims": claims,
        "column": column,
        "environment": setup_of.environment,
    });
    Ok(Plan { jobs, base, serial, running })
}

fn configured_lab(app: &tauri::AppHandle) -> Result<bh_config::LabConfig, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    bh_config::load(&dir).map(|c| c.lab).map_err(|e| e.to_string())
}

fn configure_job(dir: &Path, job: &mut Job, lab: &bh_config::LabConfig) -> Result<(), String> {
    job.options.sqlite = lab.sqlite.clone();
    if let Some(config) = &lab.comparison {
        let context = context::for_test(dir, &job.test, &job.options, &Value::Null);
        if context.app.as_ref() == Some(&config.app) {
            job.options.baseline = Some(catalog::Baseline::comparison(config)?);
        }
    }
    Ok(())
}

fn mock_group(mocks: &[bh_proxy::mocks::ActiveMock], group: Option<&str>) -> Result<Vec<bh_proxy::Mock>, String> {
    let Some(group) = group else { return Ok(Vec::new()) };
    let found: Vec<bh_proxy::Mock> = mocks.iter().map(|m| &m.mock).filter(|m| m.group.as_deref() == Some(group))
        .map(|m| bh_proxy::Mock { enabled: true, ..m.clone() }).collect();
    if found.is_empty() {
        return Err(format!("There are no mocks in the group \"{group}\". Add one in Mocks or change the environment."));
    }
    Ok(found)
}

async fn missing_routes(app: &tauri::AppHandle, state: &AppState, wanted: &[String]) -> Vec<String> {
    let missing = crate::route_lease::missing(&state.routes, wanted);
    if missing.is_empty() || state.route_leases.lock().unwrap_or_else(|e| e.into_inner()).holders() != 0 {
        return missing;
    }
    if let Ok(files) = super::routes::configured_route_files(app) {
        state.refresh_routes(&files, true).await;
    }
    crate::route_lease::missing(&state.routes, wanted)
}

fn services_loaded(missing: &[String]) -> Result<(), String> {
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!("Services not loaded: {}. Their requests would go to the real server. Add their file in Routes or change the environment.", missing.join(", ")))
}

async fn ready(app: &tauri::AppHandle, state: &AppState, plan: &Plan) -> Result<(), String> {
    services_loaded(&missing_routes(app, state, &plan.base.routes).await)?;
    let active = state.routes.read().unwrap_or_else(|e| e.into_inner());
    if plan.base.guard.local_only && active.routes.iter().any(|r| plan.base.routes.contains(&r.id) && bh_core::parse_target(&r.target).is_none()) {
        return Err("Local only requires services on this computer.".into());
    }
    mock_group(&active.mocks, some(&plan.base.mocks)).map(drop)
}

struct RunMocks<'a>(Option<&'a bh_proxy::DataSession>);

impl RunMocks<'_> {
    fn answer_with(&self, options: &RunOptions) -> Result<(), String> {
        let name = some(&options.mocks).unwrap_or_default();
        self.0.map_or(Ok(()), |data| data.only(name, options.answers.clone()))
    }
}

impl Drop for RunMocks<'_> {
    fn drop(&mut self) {
        if let Some(data) = self.0 {
            data.clear();
        }
    }
}

async fn begin(app: tauri::AppHandle, state: &AppState, store: Arc<AgentStore>, dir: PathBuf, mut plans: Vec<Plan>) -> Result<Vec<std::thread::JoinHandle<()>>, String> {
    let lab = configured_lab(&app)?;
    for plan in &plans {
        ready(&app, state, plan).await.map_err(|e| plan_error(plan, e))?;
    }
    for job in plans.iter_mut().flat_map(|p| &mut p.jobs) {
        configure_job(&dir, job, &lab)?;
        job.options.answers = mock_group(&state.routes.read().unwrap_or_else(|e| e.into_inner()).mocks, some(&job.options.mocks))?;
    }
    let runner = state.get_runner().await.ok();
    let held = {
        let mut leases = state.route_leases.lock().unwrap_or_else(|e| e.into_inner());
        let mut batch: Option<std::collections::BTreeSet<&String>> = None;
        for plan in plans.iter().filter(|p| needs_capture(&p.base, &p.jobs)) {
            leases.check(&plan.base.routes).map_err(|e| plan_error(plan, e))?;
            let set: std::collections::BTreeSet<&String> = plan.base.routes.iter().collect();
            if batch.as_ref().is_some_and(|first| *first != set) {
                return Err(plan_error(plan, "runs started together must use the same routes".into()));
            }
            batch = Some(set);
        }
        let starts = plans.iter().map(|p| (p.serial.clone(), p.running.clone())).collect();
        store.try_start_lab_runs(starts)?;
        plans
            .iter()
            .map(|plan| needs_capture(&plan.base, &plan.jobs) && leases.acquire(&state.routes, &plan.base.routes).is_ok())
            .collect::<Vec<bool>>()
    };
    Ok(plans.into_iter().zip(held)
        .map(|(plan, held)| launch_jobs(app.clone(), store.clone(), dir.clone(), runner.clone(), plan.jobs, plan.serial, plan.base, None, held))
        .collect())
}

fn plan_error(plan: &Plan, error: String) -> String {
    match &plan.serial {
        Some(serial) => format!("{serial}: {error}"),
        None => error,
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn lab_run(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    matrix: Option<String>,
    matrices: Option<Vec<String>>,
    suite: Option<String>,
    test: Option<String>,
    rows: Vec<String>,
    serial: Option<String>,
    options: Option<Value>,
    environment: Option<String>,
    profile: Option<String>,
    allow_writes: Option<bool>,
) -> Result<(), String> {
    let store = agent.store.clone();
    let dir = lab_dir(&store)?;
    let serial = serial.filter(|s| !s.is_empty());
    let plan = plan_run(&dir, RunRequest { matrix, matrices, suite, test, rows, serial, options, environment, profile, allow_writes })?;
    begin(app, &state, store, dir, vec![plan]).await.map(drop)
}

#[tauri::command]
pub async fn lab_run_parallel(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    assignments: Vec<Assignment>,
) -> Result<(), String> {
    let store = agent.store.clone();
    let dir = lab_dir(&store)?;
    if assignments.is_empty() {
        return Err("nothing to run".into());
    }
    let mut seen = std::collections::HashSet::new();
    let mut plans = Vec::new();
    for a in assignments {
        let serial = a.serial.trim().to_string();
        if serial.is_empty() {
            return Err("every assignment needs a device serial".into());
        }
        if !seen.insert(serial.clone()) {
            return Err(format!("{serial} is assigned more than once"));
        }
        let request = RunRequest {
            matrix: a.matrix,
            matrices: a.matrices.filter(|m| !m.is_empty()),
            suite: a.suite,
            test: a.test,
            rows: a.rows,
            serial: Some(serial.clone()),
            options: a.options,
            environment: a.environment,
            profile: None,
            allow_writes: a.allow_writes,
        };
        let mut plan = plan_run(&dir, request).map_err(|e| format!("{serial}: {e}"))?;
        plan.base.avd = None;
        plans.push(plan);
    }
    if plans.len() > 1 {
        if let Some(plan) = plans.iter().find(|p| p.running["exclusive"] == true) {
            let serial = plan.serial.clone().unwrap_or_default();
            return Err(format!("{serial}: clean emulator and catalog runs need the whole app to themselves; run them alone"));
        }
    }
    begin(app, &state, store, dir, plans).await.map(drop)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentRun {
    environment: String,
    assignments: Vec<AgentAssignment>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentAssignment {
    serial: String,
    suite: Option<String>,
    scenarios: Option<Vec<String>>,
    test: Option<String>,
    matrix: Option<String>,
    #[serde(default)]
    rows: Vec<String>,
}

fn agent_assignments(request: Value) -> Result<Vec<Assignment>, String> {
    let run: AgentRun = serde_json::from_value(request).map_err(|e| format!("invalid lab run: {e}"))?;
    if run.environment.trim().is_empty() {
        return Err("pass an environment: it names the requests that stay blocked".into());
    }
    if run.assignments.is_empty() {
        return Err("pass at least one assignment".into());
    }
    for a in &run.assignments {
        let selectors = [a.matrix.is_some(), a.suite.is_some(), a.test.is_some(), a.scenarios.is_some()];
        if selectors.iter().filter(|v| **v).count() != 1
            || (!a.rows.is_empty() && a.matrix.is_none())
            || a.scenarios.as_ref().is_some_and(|s| s.is_empty())
            || a.serial.trim().is_empty()
            || a.matrix.iter().chain(&a.suite).chain(&a.test).chain(&a.rows)
                .chain(a.scenarios.iter().flatten()).any(|s| s.trim().is_empty())
        {
            return Err("Each device needs a serial and exactly one of suite, scenarios, test or matrix. Only matrix accepts rows.".into());
        }
    }
    let assign = |a: AgentAssignment| {
        let (matrix, matrices) = match a.matrix {
            Some(matrix) if a.rows.is_empty() => (None, Some(vec![matrix])),
            matrix => (matrix, a.scenarios),
        };
        Assignment { serial: a.serial, matrix, matrices, suite: a.suite, test: a.test, rows: a.rows, environment: Some(run.environment.clone()), ..Default::default() }
    };
    Ok(run.assignments.into_iter().map(assign).collect())
}

fn split_agent_suites(dir: &Path, assignments: &mut [Assignment]) -> Result<(), String> {
    let mut groups = std::collections::BTreeMap::<String, Vec<usize>>::new();
    for (i, a) in assignments.iter().enumerate() {
        if let Some(suite) = &a.suite {
            protect_suite(dir, suite, a.environment.as_deref(), None, false)?;
            groups.entry(suite.clone()).or_default().push(i);
        }
    }
    for (suite, indices) in groups {
        if indices.len() < 2 { continue; }
        let scenarios = bh_agent::lab_suite::scenarios(dir, &suite)?;
        if scenarios.len() < indices.len() {
            return Err(format!("{suite} has fewer scenarios than assigned devices"));
        }
        for (position, scenario) in scenarios.into_iter().enumerate() {
            let slot = indices[position % indices.len()];
            assignments[slot].matrices.get_or_insert_with(Vec::new).push(scenario);
        }
    }
    Ok(())
}

pub fn run_for_agent(app: &tauri::AppHandle, request: Value) -> Result<(), String> {
    let mut assignments = agent_assignments(request)?;
    split_agent_suites(&lab_dir(&app.state::<AgentState>().store)?, &mut assignments)?;
    tauri::async_runtime::block_on(lab_run_parallel(app.clone(), app.state(), app.state(), assignments))?;
    let _ = app.emit("agent-changed", "lab");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn launch_jobs(
    app: tauri::AppHandle,
    store: Arc<AgentStore>,
    dir: PathBuf,
    runner: Option<Arc<RealRunner>>,
    jobs: Vec<Job>,
    serial: Option<String>,
    base: RunOptions,
    previous: Option<std::collections::HashSet<String>>,
    routes_held: bool,
) -> std::thread::JoinHandle<()> {
    let exclusive = is_exclusive(&base, &jobs);
    std::thread::spawn(move || {
        let store = LabSlot::new(store, serial.as_deref());
        let began = now_ms();
        let mut connectivity = None;
        let outcome = match (&base.fresh, &runner) {
            (Some((install, selected)), Some(adb)) => {
                phase(&store, "Booting a temporary emulator".into());
                install.with_device(&app, adb.as_ref(), &store, |target| {
                    if stopped(&store) {
                        return Ok(());
                    }
                    phase(&store, "Starting local capture".into());
                    let (proxy, stats) = install.capture(&app, adb.clone(), target, selected, base.guard_rules())?;
                    let result = guarded(|| {
                        if stopped(&store) {
                            return Ok(());
                        }
                        phase(&store, "Checking the emulator and installing the APK".into());
                        install.install(adb.as_ref(), target)?;
                        if let Some(url) = base.baseline.as_ref().and_then(|b| b.connectivity.as_deref()) {
                            phase(&store, "Verifying simulated Android connectivity".into());
                            connectivity = Some(install.simulate_connectivity(
                                adb.as_ref(), target, proxy.port, url, || stopped(&store),
                            )?);
                        }
                        phase(&store, "Waiting for Android configuration to stabilize".into());
                        install.wait_for_android(adb.as_ref(), target, || stopped(&store))?;
                        run_jobs(&store, &dir, runner.clone(), Some(target), &jobs, Some(&stats), Some(&stats.data))
                    });
                    tauri::async_runtime::block_on(proxy.stop());
                    result
                })
            }
            (Some(_), None) => Err("Missing Android tools for fresh install".into()),
            (None, _) => guarded(|| execute(&app, &store, &dir, runner, &jobs, serial, &base)),
        };
        if let Some((install, _)) = &base.fresh {
            let mut device = Value::Null;
            let mut stopped = false;
            store.update_lab_run(|r| {
                r["finishing"] = json!(true);
                device = r["device"].clone();
                stopped = r["stopped"] == true;
            });
            let report = install.report(
                &jobs[0].out, began, device.clone(), stopped, outcome.as_ref().err().map(String::as_str), connectivity,
            ).unwrap_or_else(|error| {
                store.update_lab_run(|r| r["error"] = json!(error));
                Value::Null
            });
            let failure = if stopped || outcome.is_err() || report["attempt"]["id"] != install.instance { Some("setup") }
                else if report["ok"] != true { baseline::classify(&report).or(Some("unknown")) } else { None };
            let entry = history_entry(&jobs[0], &report, device.as_str(), began, now_ms(), &report["runContext"], failure);
            if let Err(error) = bh_agent::lab::log_run(&dir, &entry) {
                store.update_lab_run(|r| r["error"] = json!(format!("Cannot save run history: {error}")));
            }
        }
        if let Some(state) = app.try_state::<AppState>() {
            if routes_held {
                state.route_leases.lock().unwrap_or_else(|e| e.into_inner()).release(&state.routes);
            }
            if let Some(previous) = previous {
                state.routes.write().unwrap_or_else(|e| e.into_inner()).enabled = previous;
            }
            if base.fresh.is_none() && exclusive && (!base.guard.requests.is_empty() || base.wait_updates || state.host_stats.guard.local_only()) {
                state.host_stats.guard.clear();
            }
        }
        if let Err(error) = outcome {
            store.update_lab_run(|r| {
                if r["stopped"] != true {
                    r["error"] = json!(error);
                }
            });
        }
        store.finish();
    })
}

fn sign_in_failed(mut run: Value, setup: &str, context: &RunContext) -> Value {
    run["signIn"] = json!(setup);
    run["runContext"] = json!(context);
    baseline::diagnose(&mut run);
    run
}

fn sign_in_error(run: &Value) -> Option<String> {
    let setup = run["signIn"].as_str()?;
    let reason = run["steps"].as_array().into_iter().flatten()
        .find(|s| matches!(s["status"].as_str(), Some("fail" | "error")))
        .and_then(|s| s["reason"].as_str()?.lines().next());
    Some(format!("Could not sign in with {setup}: {}", reason.unwrap_or("it did not pass")))
}

fn guarded(run: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Err("the lab run stopped unexpectedly".into()))
}

fn behind_first_test<'a>(dir: &Path, test: &'a str) -> Result<Option<(&'a str, bh_agent::lab::ArgentSuite)>, String> {
    let Some((folder, _)) = test.rsplit_once('/').filter(|(_, name)| name.ends_with(".yaml")) else { return Ok(None) };
    let Some(mut suite) = bh_agent::lab::argent_suite(dir, folder)? else { return Ok(None) };
    if suite.tests.iter().position(|t| t == test).is_none_or(|at| at == 0) {
        return Ok(None);
    }
    suite.tests.truncate(1);
    suite.tests.push(test.to_string());
    Ok(Some((folder, suite)))
}

fn suite_jobs(dir: &Path, suite: &bh_agent::lab::ArgentSuite, group: &str, env_vars: &Value, options: &RunOptions) -> Result<Vec<Job>, String> {
    let mut jobs = Vec::new();
    for test in &suite.tests {
        let mut options = options.clone();
        if !jobs.is_empty() {
            options.clear_data = false;
            options.grant.clear();
        }
        for mut job in scenario_jobs(dir, test, None, env_vars, options)? {
            job.group = Some(group.to_string());
            job.continue_on_failure = suite.continue_on_failure;
            jobs.push(job);
        }
    }
    Ok(jobs)
}

fn scenario_jobs(dir: &Path, scenario: &str, rows: Option<&[String]>, env_vars: &Value, options: RunOptions) -> Result<Vec<Job>, String> {
    let job = |row: &str, test: String, vars: Value, out: PathBuf| Job {
        scenario: scenario.to_string(),
        row: row.to_string(),
        test,
        vars: bh_agent::lab_env::merge_vars(env_vars, &vars),
        out,
        options: options.clone(),
        group: None,
        continue_on_failure: false,
        variant: None,
    };
    if let Some(suite) = bh_agent::lab::argent_suite(dir, scenario)? {
        return suite_jobs(dir, &suite, scenario.trim_end_matches('/'), env_vars, &options);
    }
    if scenario.starts_with("matrices/") {
        let names = match rows {
            Some(rows) => rows.to_vec(),
            None => bh_agent::lab::matrix_rows(dir, scenario)?,
        };
        let mut jobs = Vec::new();
        for row in &names {
            let (test, vars, out) = bh_agent::lab::matrix_row(dir, scenario, row)?;
            let Some(suite) = bh_agent::lab::argent_suite(dir, &test)? else {
                jobs.push(job(row, test, vars, out));
                continue;
            };
            let vars = json!({ "vars": bh_agent::lab_env::merge_vars(env_vars, &vars) });
            for mut job in suite_jobs(dir, &suite, &format!("{} ({row})", test.trim_end_matches('/')), &vars, &options)? {
                job.scenario = scenario.to_string();
                job.row = row.clone();
                job.out = out.join(Path::new(&job.test).file_stem().unwrap_or_default());
                job.variant = Some(out.clone());
                jobs.push(job);
            }
        }
        return Ok(jobs);
    }
    bh_agent::lab::valid_test(dir, scenario)?;
    let mut only = job(scenario, scenario.to_string(), Value::Null, bh_agent::lab::test_run_dir(dir, scenario));
    if some(&only.options.setup) == Some(scenario) {
        only.options.setup = None;
    }
    Ok(vec![only])
}

fn stopped(store: &LabSlot) -> bool {
    store.stopped()
}

fn phase(store: &LabSlot, text: String) {
    store.update_lab_run(|r| r["phase"] = json!(text));
}

fn execute(
    app: &tauri::AppHandle,
    store: &LabSlot,
    dir: &Path,
    runner: Option<Arc<RealRunner>>,
    jobs: &[Job],
    serial: Option<String>,
    base: &RunOptions,
) -> Result<(), String> {
    let guard = base.guard_rules();
    let needs_adb = some(&base.avd).is_some()
        || jobs.iter().any(|j| {
            let o = &j.options;
            some(&o.apk).is_some() || o.clear_data || !o.grant.is_empty() || o.wait_updates
        })
        || base.sync_clock
        || base.quiet_device
        || base.checkpoint
        || base.capture
        || base.guard.local_only
        || !guard.is_empty()
        || !base.routes.is_empty()
        || some(&base.mocks).is_some();
    let runner = match (runner, needs_adb) {
        (Some(runner), _) => Some(runner),
        (None, true) => return Err("adb was not found; install the Android SDK platform tools".into()),
        (None, false) => None,
    };
    let mut serial = serial;
    let chosen_avd = match (&runner, serial.as_deref()) {
        (Some(runner), Some(target)) => crate::commands::emu_avd_name(runner, target),
        _ => None,
    };
    let avd = some(&base.avd).filter(|avd| !chosen_avd.as_deref().is_some_and(|name| same_avd(name, avd)));
    if let (Some(avd), Some(runner)) = (avd, &runner) {
        phase(store, format!("Booting {avd}"));
        let booted = boot_avd(app, &|| stopped(store), runner, avd)?;
        if store.device_taken(&booted) {
            return Err(format!("{booted} is already used by another lab run"));
        }
        serial = Some(booted);
        store.update_lab_run(|r| r["device"] = json!(serial));
    }
    if stopped(store) {
        return Ok(());
    }
    if base.checkpoint && !serial.as_deref().is_some_and(bh_device::is_emulator_serial) {
        return Err("choose an emulator; only an emulator can go back to a saved state before each test".into());
    }
    if base.sync_clock {
        if let (Some(runner), Some(target)) = (&runner, serial.as_deref()) {
            phase(store, "Checking the device clock".into());
            sync_clock(runner, target)?;
        }
    }
    let exclusive = is_exclusive(base, jobs);
    let mut lease = None;
    if needs_capture(base, jobs) {
        let target = serial.clone().ok_or("choose a device or an emulator to capture its traffic")?;
        phase(store, "Starting capture".into());
        if exclusive || store.active_lab_runs() <= 1 {
            tauri::async_runtime::block_on(crate::commands::capture::ensure_capture(app, &target, exclusive))?;
        }
        if !exclusive {
            lease = Some(tauri::async_runtime::block_on(crate::sessions::lease(app, &target))?);
        }
    }
    let lease = crate::sessions::LeaseGuard::new(app, lease);
    let state = app.try_state::<AppState>();
    if let Some(state) = &state {
        state.route_leases.lock().unwrap_or_else(|e| e.into_inner()).reapply(&state.routes);
    }
    let stats = match lease.lease() {
        Some(held) => Some(held.stats.clone()),
        None => state.as_ref().filter(|_| exclusive).map(|s| s.host_stats.clone()),
    };
    if !jobs.first().is_some_and(|job| job.scenario.starts_with("catalog/")) {
        if let Some(stats) = &stats {
            if base.guard.local_only {
                stats.guard.isolate(base.routes.clone(), guard);
            } else {
                stats.guard.set(guard);
            }
        }
    }
    let quiet = match (&runner, serial.as_deref()) {
        (Some(runner), Some(target)) if base.quiet_device => {
            phase(store, "Quieting the device".into());
            let previous = bh_device::quiet_device(runner.as_ref(), target).map_err(|e| e.to_string())?;
            Some((runner.clone(), target.to_string(), previous))
        }
        _ => None,
    };
    let seen = stats.clone().or_else(|| tauri::async_runtime::block_on(crate::sessions::stats(state.as_ref()?, serial.as_deref()?)));
    let result = run_jobs(store, dir, runner.clone(), serial.as_deref(), jobs, stats.as_deref(), seen.as_deref().map(|s| &s.data));
    if let (true, Some(runner), Some(target)) = (base.checkpoint, &runner, serial.as_deref()) {
        let _ = bh_device::drop_checkpoint(runner.as_ref(), target);
    }
    if let Some((runner, target, previous)) = quiet {
        if let Err(error) = bh_device::restore_device(runner.as_ref(), &target, &previous) {
            warn(store, format!("Could not put the device settings back: {error}"));
        }
    }
    if let Some(held) = lease.lease() {
        if base.guard.local_only || !base.guard.requests.is_empty() || base.wait_updates {
            held.stats.guard.clear();
        }
    }
    result
}

fn run_jobs(
    store: &LabSlot,
    dir: &Path,
    runner: Option<Arc<RealRunner>>,
    serial: Option<&str>,
    jobs: &[Job],
    stats: Option<&bh_proxy::HostStats>,
    data: Option<&bh_proxy::DataSession>,
) -> Result<(), String> {
    let mocks = RunMocks(data);
    let program = argent_program();
    let version = argent_status()["version"].clone();
    let mut prepared = Prepared::default();
    let mut broken: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
    let mut checkpoint: Option<&str> = None;
    let mut at_checkpoint = false;
    for (index, job) in jobs.iter().enumerate() {
        if stopped(store) {
            return Ok(());
        }
        let mut context = context::for_test(dir, &job.test, &job.options, &version);
        if let Some(why) = job.group.as_deref().and_then(|g| broken.get(g)) {
            let reason = format!("skipped because {why}");
            write_skipped(&job.out, &reason, now_ms(), &context);
            record_skipped(store, job, &reason);
            merge_variant(jobs, index);
            continue;
        }
        let queue: Vec<&str> = jobs[index + 1..].iter().filter(|j| j.scenario == job.scenario).map(|j| j.row.as_str()).collect();
        let matrix = job.scenario.starts_with("matrices/").then_some(&job.scenario);
        store.update_lab_run(|r| {
            r["matrix"] = json!(matrix);
            r["test"] = json!((matrix.is_none() || job.variant.is_some()).then_some(&job.test));
            r["row"] = json!(job.row);
            r["queue"] = json!(queue);
            r["index"] = json!(index);
            r["step"] = json!(0);
            r["startedAt"] = json!(now_ms());
        });
        mocks.answer_with(&job.options)?;
        let began = now_ms();
        let saved = checkpoint.is_some() && checkpoint == job.group.as_deref();
        let start = match (saved && !at_checkpoint, &runner, serial) {
            (true, Some(runner), Some(target)) => go_back(store, &program, runner, target),
            _ => Ok(()),
        };
        at_checkpoint = false;
        let mut outcome = start.and_then(|()| run_job(store, dir, &program, runner.as_ref(), serial, stats, job, &mut prepared, &mut context));
        let lost = if saved && matches!(&outcome, Ok(run) if run["ok"] != true) && !stopped(store) { lost_screen(&job.out) } else { None };
        if let (Some(reason), Some(device), Some(target)) = (lost, &runner, serial) {
            warn(store, format!("{}: {reason}. Ran it again from the starting point.", job.test));
            context = context::for_test(dir, &job.test, &job.options, &version);
            mocks.answer_with(&job.options)?;
            outcome = go_back(store, &program, device, target)
                .and_then(|()| run_job(store, dir, &program, runner.as_ref(), serial, stats, job, &mut prepared, &mut context));
        }
        if stopped(store) {
            return Ok(());
        }
        let log_now = index != 0 || job.options.fresh.is_none();
        let (report, error) = match outcome {
            Ok(report) => {
                let error = sign_in_error(&report);
                (report, error)
            }
            Err(JobError::Fatal(error)) => {
                write_fatal(&job.out, &error, began, &context);
                record(store, job, false, Some(&error));
                merge_variant(&jobs[..=index], index);
                if log_now {
                    let _ = bh_agent::lab::log_run(dir, &history_entry(job, &Value::Null, serial, began, now_ms(), &context, Some("unknown")));
                }
                return Err(error);
            }
            Err(JobError::Failed(error)) => {
                write_unrun(&job.out, &error, began, &context);
                (Value::Null, Some(error))
            }
        };
        let ok = report["ok"] == true;
        record(store, job, ok, error.as_deref());
        merge_variant(jobs, index);
        let failure = if ok {
            None
        } else if error.is_some() {
            Some("setup")
        } else {
            baseline::classify(&report).or(Some("unknown"))
        };
        let measured = if error.is_some() { &Value::Null } else { &report };
        if log_now {
            let _ = bh_agent::lab::log_run(dir, &history_entry(job, measured, serial, began, now_ms(), &context, failure));
        }
        let Some(group) = job.group.as_deref() else { continue };
        let waiting = tests_prepared(jobs, index);
        if !ok && (waiting > 0 || !job.continue_on_failure) {
            broken.insert(group, format!("an earlier test in {group} failed"));
        }
        if let (true, true, Some(runner), Some(target)) = (ok, waiting > 1, &runner, serial) {
            phase(store, "Saving the starting point".into());
            match bh_device::save_checkpoint(runner.as_ref(), target) {
                Ok(()) => (checkpoint, at_checkpoint) = (Some(group), true),
                Err(error) => {
                    broken.insert(group, format!("the starting point could not be saved: {error}"));
                }
            }
        }
    }
    Ok(())
}

fn tests_prepared(jobs: &[Job], index: usize) -> usize {
    let job = &jobs[index];
    let same = |other: &&Job| other.group == job.group;
    if !job.options.checkpoint || job.group.is_none() || jobs[..index].last().as_ref().is_some_and(same) {
        return 0;
    }
    jobs[index + 1..].iter().take_while(same).count()
}

fn history_entry(job: &Job, report: &Value, serial: Option<&str>, began: u64, ended: u64, context: &impl serde::Serialize, failure: Option<&str>) -> Value {
    let requests = report["steps"].as_array().filter(|_| job.options.capture && report["trafficTruncated"] != true)
        .map(|steps| steps.iter().filter_map(|s| s["requests"].as_array()).map(Vec::len).sum::<usize>());
    json!({
        "at": began, "ms": ended.saturating_sub(began), "ok": report["ok"] == true,
        "test": job.test, "scenario": job.scenario, "row": job.row, "device": serial, "runContext": context,
        "campaign":job.options.campaign, "contract":job.options.contract, "installProfile":report["attempt"]["profile"],
        "failureLayer":report["businessChecks"].as_array().and_then(|checks| checks.iter()
            .filter(|c| c["status"] == "failed").min_by_key(|c| match c["layer"].as_str() {
                Some("Queue") => 0, Some("HTTP") => 1, _ => 2,
            })).and_then(|check| check["layer"].as_str()),
        "failureClass": failure, "incomplete": report["businessIncomplete"] == true || report["trafficTruncated"] == true,
        "scenarioAt": report["startedAt"].as_u64(), "scenarioMs": report["durationMs"].as_u64(),
        "requests": requests, "cleanInstall": job.options.fresh.is_some(), "capture": job.options.capture,
        "resources": report["resources"],
        "baselineVerified": report["baseline"]["verifiedAfter"].as_bool(),
        "serviceProfile": job.options.baseline.as_ref().and_then(catalog::Baseline::service_profile)
    })
}

fn merge_variant(jobs: &[Job], index: usize) {
    let Some(variant) = &jobs[index].variant else { return };
    let same = |job: &&Job| job.variant.as_ref() == Some(variant);
    if jobs[index + 1..].iter().any(|job| same(&job)) {
        return;
    }
    let tests: Vec<(&str, &Path)> = jobs.iter().filter(same).map(|job| (job.test.as_str(), job.out.as_path())).collect();
    if let Err(error) = bh_agent::lab::merge_runs(variant, &tests) {
        eprintln!("lab report {}: {error}", variant.display());
    }
}

fn record_skipped(store: &LabSlot, job: &Job, reason: &str) {
    store.update_lab_run(|r| {
        if let Some(results) = r["results"].as_array_mut() {
            results.push(json!({ "scenario": job.scenario, "row": job.row, "test": job.test, "group": job.group, "ok": false, "skipped": true, "error": reason }));
        }
    });
}

fn write_skipped(out: &Path, reason: &str, at: u64, context: &RunContext) {
    let mut run = skipped_report(reason, at as f64);
    run["runContext"] = json!(context);
    if std::fs::create_dir_all(out).is_ok() {
        let _ = std::fs::write(out.join("run.json"), serde_json::to_string_pretty(&run).unwrap_or_default());
    }
}

fn skipped_report(reason: &str, at: f64) -> Value {
    json!({
        "ok": false,
        "passed": 0,
        "failed": 0,
        "errored": 0,
        "skipped": 1,
        "startedAt": at,
        "durationMs": 0,
        "steps": [{ "index": 0, "kind": "prepare", "target": "before the test", "status": "skip", "reason": reason, "startedAt": at }],
    })
}

enum JobError {
    Failed(String),
    Fatal(String),
}

fn record(store: &LabSlot, job: &Job, ok: bool, error: Option<&str>) {
    store.update_lab_run(|r| {
        if let Some(results) = r["results"].as_array_mut() {
            results.push(json!({ "scenario": job.scenario, "row": job.row, "test": job.test, "group": job.group, "ok": ok, "error": error }));
        }
    });
}

fn warn(store: &LabSlot, text: String) {
    store.update_lab_run(|r| match r["warnings"].as_array_mut() {
        Some(list) => list.push(json!(text)),
        None => r["warnings"] = json!([text]),
    });
}

#[allow(clippy::too_many_arguments)]
fn run_job(
    store: &LabSlot,
    dir: &Path,
    program: &[String],
    runner: Option<&Arc<RealRunner>>,
    serial: Option<&str>,
    stats: Option<&bh_proxy::HostStats>,
    job: &Job,
    prepared: &mut Prepared,
    context: &mut RunContext,
) -> Result<Value, JobError> {
    let options = &job.options;
    let app_id = some(&options.app);
    if let (Some(apk), Some(runner)) = (some(&options.apk), runner) {
        if prepared.installed.as_deref() != Some(apk) {
            let target = serial.ok_or(JobError::Fatal("choose a device or an emulator to install the app on".into()))?;
            let name = Path::new(apk).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            phase(store, format!("Installing {name}"));
            crate::commands::apks::install_blocking(runner, target, apk).map_err(JobError::Fatal)?;
            prepared.installed = Some(apk.to_string());
            prepared.app_reset();
        }
    }
    if let (true, Some(app_id), Some(runner), Some(target)) = (options.clear_data, app_id, runner, serial) {
        phase(store, format!("Clearing {app_id}"));
        let out = runner.run(&["-s", target, "shell", "pm", "clear", app_id]).map_err(|e| JobError::Fatal(e.to_string()))?;
        if !out.stdout.contains("Success") {
            return Err(JobError::Fatal(format!("adb -s {target} shell pm clear {app_id}: {}", out.stdout.trim())));
        }
        prepared.app_reset();
    }
    if let (Some(app_id), Some(runner), Some(target)) = (app_id, runner, serial) {
        for permission in &options.grant {
            phase(store, format!("Granting {}", permission.rsplit('.').next().unwrap_or(permission)));
            let out = runner.run(&["-s", target, "shell", "pm", "grant", app_id, permission]).map_err(|e| JobError::Fatal(e.to_string()))?;
            if !out.success {
                warn(store, format!("adb -s {target} shell pm grant {app_id} {permission}: {} {}", out.stdout.trim(), out.stderr.trim()));
            }
        }
    }
    if let (true, Some(app_id), Some(runner), Some(target), Some(stats)) = (options.wait_updates, app_id, runner, serial, stats) {
        if prepared.updated.as_deref() != Some(app_id) {
            wait_for_updates(store, runner, target, app_id, &stats.guard).map_err(JobError::Failed)?;
            prepared.updated = Some(app_id.to_string());
        }
    }
    if stopped(store) {
        return Ok(Value::Null);
    }
    if let Some(setup) = some(&options.setup) {
        if prepared.signed_in.as_deref() != app_id.or(Some("")) {
            phase(store, "Signing in".into());
            let out = job.out.join("_sign-in");
            let started = now_ms();
            let shots = shots::Shots::new(&out, runner, serial);
            let mut setup_context = context::for_test(dir, setup, options, &context.driver["version"]);
            let mut result = argent(store, dir, program, setup, &fixed_vars(&job.vars), &out, serial, runner, &mut setup_context, false, shots, None).map_err(JobError::Fatal)?;
            if stopped(store) {
                return Ok(Value::Null);
            }
            if result["ok"] != true {
                bh_agent::lab_data::attach_traffic(store, &mut result, serial, context.app.as_deref(), started as f64, now_ms() as f64, None);
                let failed_screen = result.as_object_mut().and_then(|r| r.remove("failedScreen"));
                if let Some((adb, target)) = runner.zip(serial) {
                    result["evidence"] = evidence(store, adb.as_ref(), target, failed_screen, started);
                }
                let result = sign_in_failed(result, setup, context);
                let report = serde_json::to_vec_pretty(&result).map_err(|e| JobError::Fatal(e.to_string()))?;
                std::fs::write(job.out.join("run.json"), report).map_err(|e| JobError::Fatal(e.to_string()))?;
                return Ok(result);
            }
            prepared.signed_in = Some(app_id.unwrap_or("").to_string());
        }
    }
    let catalog = job.scenario.starts_with("catalog/");
    if let Some(stats) = stats {
        if (catalog && options.capture) || options.guard.local_only {
            let hits = stats.guard.take_hits();
            if !hits.is_empty() {
                return Err(JobError::Failed("A protected request was attempted during preparation. Navigation stopped.".into()));
            }
        } else if !catalog {
            stats.guard.take_hits();
        }
    }
    let vars = if bh_agent::lab_data::has_live(&job.vars) {
        phase(store, "Looking up live data".into());
        bh_agent::lab_data::resolve(store, serial.unwrap_or_default(), app_id.unwrap_or_default(), &job.vars).map_err(JobError::Failed)?
    } else {
        job.vars.clone()
    };
    if let Some(baseline) = &options.baseline {
        let began = now_ms();
        let fresh = options.fresh.as_ref().map(|(_, selected)| selected);
        if fresh.is_some() {
            phase(store, "Rechecking local services before launch".into());
        }
        if let Err(reason) = tauri::async_runtime::block_on(baseline.recheck_before_steps(fresh)) {
            write_unrun(&job.out, &reason, began, context);
            return Err(JobError::Fatal(reason));
        }
    }
    let sqlite = context::sqlite(options, context);
    let rows = |spec| {
        let Some((adb, target)) = runner.zip(serial) else { return Value::Null };
        context::rows(spec, adb.as_ref(), target).unwrap_or_else(|error| {
            warn(store, error);
            Value::Null
        })
    };
    let before = sqlite.map(rows);
    if stopped(store) {
        return Ok(Value::Null);
    }
    phase(store, "Running".into());
    let started = now_ms() as f64;
    let mut audit = match (&options.fresh, runner, serial, stats) {
        (Some((install, _)), Some(adb), Some(target), Some(stats)) => install.outbox(adb.as_ref(), target, &stats.guard),
        _ => None,
    };
    let shots = if catalog { None } else { shots::Shots::new(&job.out, runner, serial) };
    let drive = || argent(store, dir, program, &job.test, &vars, &job.out, serial, runner, context, options.fresh.is_some(), shots, options.business.as_ref());
    let result = match &mut audit {
        Some(audit) => audit.observe(drive),
        None => drive(),
    };
    if catalog && !options.capture {
        return result.map_err(JobError::Fatal);
    }
    let mut result = result.map_err(JobError::Fatal)?;
    if let (Some((install, _)), Some(adb), Some(target), Some(business)) = (&options.fresh, runner, serial, &options.business) {
        if !stopped(store) { install.exercise(adb, target, business, &mut result); }
    }
    let ended = now_ms() as f64;
    if let Some(spec) = sqlite {
        let mut matches = None;
        let after = if stopped(store) {
            Value::Null
        } else if let (Some(filter), Some((adb, target))) = (options.business.as_ref().and_then(|b| b.sqlite_filter()), runner.zip(serial)) {
            match bh_db::device_dbs::read_counts(adb.as_ref(), target, &spec.app, &spec.database, &spec.table, Some(filter)) {
                Ok(Some((total, count))) => { matches = count; json!(total) }
                Ok(None) => json!("missing"),
                Err(error) => { warn(store, error.to_string()); Value::Null }
            }
        } else {
            rows(spec)
        };
        result["runContext"]["sqlite"] = json!({
            "database": spec.database, "table": spec.table, "before": before, "after": after
        });
        if let Some(count) = matches {
            result["runContext"]["sqlite"]["matches"] = json!(count);
        }
    }
    if let (Some(business), Some(adb), Some(target), Some(app)) = (&options.business, runner, serial, app_id) {
        if business.needs_frames() && context.app_start == Some("cold") && context.active_bundle.is_some() && !stopped(store) {
            if let Ok(out) = adb.run(&["-s", target, "shell", "dumpsys", "-t", "3", "gfxinfo", app]) {
                if out.success {
                    result["resources"]["latePercent"] = json!(resources::late_percent(&out.stdout));
                } else {
                    warn(store, format!("adb -s {target} shell dumpsys -t 3 gfxinfo {app}: {}{}", out.stdout, out.stderr));
                }
            }
        }
    }
    bh_agent::lab_data::attach_traffic(store, &mut result, serial, context.app.as_deref(), started, ended, options.business.as_ref());
    let failed_screen = result.as_object_mut().and_then(|r| r.remove("failedScreen"));
    let verification = if let Some(baseline) = &options.baseline {
        phase(store, "Verifying local data".into());
        tauri::async_runtime::block_on(baseline.check(stats.map(|s| &s.guard), || store.stopped()))
    } else {
        Ok(catalog::Verification::Fixture)
    };
    if let Some(baseline) = options.baseline.as_ref().filter(|b| b.checks_delivery()) {
        phase(store, "Checking orders, queue and late retries".into());
        tauri::async_runtime::block_on(baseline.audit_delivery(stats.map(|s| &s.guard), &verification, &mut result));
    }
    let hits = stats.map(|s| s.guard.take_hits()).unwrap_or_default();
    if (catalog || options.guard.local_only) && !hits.is_empty() {
        result = catalog::blocked_report(result, &hits);
    }
    let verdict = options.baseline.as_ref().map(|b| b.annotate(&mut result, &verification)).transpose();
    if let Some(audit) = audit {
        phase(store, "Checking Android outbox".into());
        audit.finish(&mut result);
    }
    let evidence = match (runner, serial) {
        (Some(runner), Some(target)) if !catalog && result["ok"] != true && !stopped(store) => {
            evidence(store, runner.as_ref(), target, failed_screen, started as u64)
        }
        _ => Value::Null,
    };
    if !hits.is_empty() || (catalog && stats.is_some()) {
        result["guard"] = json!(hits);
    }
    if !evidence.is_null() {
        result["evidence"] = evidence;
    }
    if let Some(business) = &options.business {
        business.review(&mut result);
    }
    baseline::diagnose(&mut result);
    let report = serde_json::to_vec_pretty(&result).map_err(|e| JobError::Fatal(e.to_string()))?;
    std::fs::write(job.out.join("run.json"), report).map_err(|e| JobError::Fatal(e.to_string()))?;
    if (catalog || options.guard.local_only) && !hits.is_empty() {
        return Err(JobError::Fatal(catalog::BLOCKED.into()));
    }
    verdict.map_err(JobError::Fatal)?;
    Ok(result)
}

fn evidence(store: &LabSlot, runner: &dyn CommandRunner, serial: &str, failed_screen: Option<Value>, since: u64) -> Value {
    phase(store, "Saving what the screen shows".into());
    let screen = failed_screen.map_or_else(|| store.ui_tree(Some(serial), false), Ok);
    failure_evidence(screen, crash_lines(runner, serial, since))
}

fn failure_evidence(tree: Result<Value, String>, crashes: Vec<String>) -> Value {
    let screen: Vec<String> = match tree {
        Ok(tree) => tree["nodes"].as_array().into_iter().flatten().filter_map(|n| n.as_str()).filter(|n| on_screen(n)).map(str::to_owned).collect(),
        Err(error) => vec![error],
    };
    let mut evidence = json!({ "screen": screen });
    if !crashes.is_empty() {
        evidence["crashes"] = json!(crashes);
    }
    evidence
}

fn on_screen(node: &str) -> bool {
    if node.contains("id=com.android.systemui:") {
        return false;
    }
    let at = node.rsplit_once("@(").and_then(|(_, rest)| rest.split_once(')')).and_then(|(at, _)| at.split_once(','));
    at.is_none_or(|(x, y)| [x, y].iter().all(|v| v.parse::<f64>().is_ok_and(|v| (0.0..=1.0).contains(&v))))
}

const CRASH_LINES: usize = 60;

fn crash_lines(runner: &dyn bh_device::CommandRunner, serial: &str, since_ms: u64) -> Vec<String> {
    let skew = bh_device::clock_skew_secs(runner, serial, (now_ms() / 1000) as i64).unwrap_or(0);
    let since = format!("{}.000", since_ms as i64 / 1000 + skew);
    let Ok(out) = runner.run(&["-s", serial, "logcat", "-b", "crash", "-d", "-v", "brief", "-t", &since]) else { return Vec::new() };
    out.stdout.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("---------")).take(CRASH_LINES).map(str::to_owned).collect()
}

#[derive(Debug, PartialEq)]
enum UpdateState {
    Checking,
    Downloading,
    Downloaded,
    Applied,
    Current,
    Absent,
    Unknown,
}

fn update_available(body: &str) -> Option<bool> {
    let data: Value = serde_json::from_str(body).ok()?;
    data.pointer("/update_info/is_available")?.as_bool()
}

fn update_state(paths: &[String], offered: Option<bool>, elapsed: u64, since_check: Option<u64>) -> UpdateState {
    let first = paths.iter().position(|p| p.ends_with("/codepush/update_check") || p.ends_with("/codepush/report_status/download"));
    let Some(first) = first else {
        return if elapsed >= 30 { UpdateState::Absent } else { UpdateState::Checking };
    };
    let current = &paths[first..];
    if current.iter().any(|p| p.ends_with("/codepush/report_status/deploy")) {
        UpdateState::Applied
    } else if current.iter().any(|p| p.ends_with("/codepush/report_status/download")) {
        UpdateState::Downloaded
    } else {
        match offered {
            Some(true) => UpdateState::Downloading,
            Some(false) => UpdateState::Current,
            None if since_check.is_some_and(|s| s >= 30) => UpdateState::Unknown,
            None => UpdateState::Checking,
        }
    }
}

fn latest_offer(store: &AgentStore, began: u64, serial: &str) -> Option<bool> {
    use bh_agent::store::{ReqQuery, StatusFilter};
    let query = ReqQuery {
        status: StatusFilter::All,
        search: Some("/codepush/update_check".into()),
        limit: 1,
        serial: Some(serial.to_string()),
        ..Default::default()
    };
    let exchange = store.query_requests(&query).pop()?;
    if exchange.request.started_at < began as f64 {
        return None;
    }
    let response = exchange.response.filter(|r| r.status == 200)?;
    let body = response.body.filter(|b| !b.truncated && !b.is_binary)?;
    update_available(&body.text)
}

fn wait_for_updates(store: &LabSlot, runner: &Arc<RealRunner>, serial: &str, app_id: &str, guard: &bh_proxy::RequestGuard) -> Result<(), String> {
    let launch = |runner: &Arc<RealRunner>| {
        let _ = runner.run(&["-s", serial, "shell", "am", "force-stop", app_id]);
        let _ = runner.run(&["-s", serial, "shell", "monkey", "-p", app_id, "-c", "android.intent.category.LAUNCHER", "1"]);
    };
    let began = now_ms();
    guard.watch();
    phase(store, "Checking for app updates".into());
    launch(runner);
    let start = std::time::Instant::now();
    let mut checked_at = None;
    let mut downloaded_at = None;
    let mut relaunched = false;
    let mut offered = None;
    let outcome = loop {
        if stopped(store) {
            break Ok(None);
        }
        let elapsed = start.elapsed().as_secs();
        let seen = guard.seen();
        if seen.iter().any(|p| p.ends_with("/codepush/update_check")) {
            checked_at.get_or_insert(elapsed);
            if offered.is_none() {
                offered = latest_offer(store, began, serial);
                if offered == Some(true) {
                    phase(store, "Downloading an app update".into());
                }
            }
        }
        match update_state(&seen, offered, elapsed, checked_at.map(|at| elapsed - at)) {
            UpdateState::Applied => {
                phase(store, "Waiting for the updated app to restart".into());
                std::thread::sleep(std::time::Duration::from_secs(3));
                break Ok(Some("applied"));
            }
            UpdateState::Current => break Ok(Some("no update")),
            UpdateState::Absent => break Ok(Some("no CodePush requests")),
            UpdateState::Unknown => {
                warn(store, "Could not read the app update check. Continuing after 30 seconds.".into());
                break Ok(Some("unknown"));
            }
            UpdateState::Downloaded => {
                if downloaded_at.is_none() {
                    phase(store, "Waiting for the app to apply the update".into());
                }
                let at = downloaded_at.get_or_insert(elapsed);
                if !relaunched && elapsed - *at >= 20 {
                    launch(runner);
                    relaunched = true;
                }
            }
            UpdateState::Checking | UpdateState::Downloading => {}
        }
        if elapsed >= 120 {
            break Err(format!("{app_id} did not finish its update within 2 minutes. No test steps ran."));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    guard.unwatch();
    store.update_lab_run(|r| r["update"] = json!(outcome.as_ref().ok().copied().flatten()));
    outcome.map(|_| ())
}

fn fixed_vars(vars: &Value) -> Value {
    match vars.as_object() {
        Some(vars) => Value::Object(vars.iter().filter(|(_, v)| !v.is_object()).map(|(k, v)| (k.clone(), v.clone())).collect()),
        None => Value::Null,
    }
}

fn write_unrun(out: &Path, error: &str, began: u64, context: &RunContext) {
    let mut run = unrun_report(error, began as f64, now_ms() as f64);
    baseline::diagnose(&mut run);
    run["runContext"] = json!(context);
    if std::fs::create_dir_all(out).is_ok() {
        let _ = std::fs::write(out.join("run.json"), serde_json::to_string_pretty(&run).unwrap_or_default());
    }
}

fn write_fatal(out: &Path, error: &str, began: u64, context: &RunContext) {
    let saved = std::fs::read_to_string(out.join("run.json")).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
    if saved.is_none_or(|run| run["startedAt"].as_f64().is_some_and(|at| at < began as f64)) {
        write_unrun(out, error, began, context);
    }
}

fn unrun_report(error: &str, began: f64, ended: f64) -> Value {
    json!({
        "ok": false,
        "passed": 0,
        "failed": 0,
        "errored": 1,
        "skipped": 0,
        "startedAt": began,
        "durationMs": ended - began,
        "steps": [{ "index": 0, "kind": "prepare", "target": "before the test", "status": "error", "reason": error, "startedAt": began }],
    })
}

fn sync_clock(runner: &Arc<RealRunner>, serial: &str) -> Result<(), String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
    let skew = bh_device::doctor::clock_skew_secs(runner.as_ref(), serial, now.as_secs() as i64);
    if skew.is_some_and(|s| s.abs() > 60) {
        bh_device::doctor::sync_clock(runner.as_ref(), serial, now.as_millis() as i64).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn argent(
    store: &LabSlot,
    dir: &Path,
    program: &[String],
    test: &str,
    vars: &Value,
    out: &Path,
    serial: Option<&str>,
    runner: Option<&Arc<RealRunner>>,
    context: &mut RunContext,
    fresh: bool,
    mut shots: Option<shots::Shots>,
    business: Option<&bh_agent::lab_catalog::Business>,
) -> Result<Value, String> {
    let device = runner.zip(serial);
    let mut marker = device.and_then(|(adb, target)| context::observe(context, adb.as_ref(), target));
    let after_launch = fresh && marker.is_none();
    let boundary = match device {
        Some((adb, target)) if after_launch => context::launch_boundary(context, adb.as_ref(), target),
        _ => context::Boundary::Running,
    };
    let mut failed_screen = Value::Null;
    store.update_lab_run(|r| {
        r["stepFailure"] = Value::Null;
        r["trail"] = json!([]);
    });
    let began = now_ms();
    let monitor = device.and_then(|(adb, target)| resources::Monitor::start(adb, target, context.app.as_deref()?));
    let mut audit = business.and_then(|b| b.label_audit());
    let watched = serial.zip(business).filter(|(_,b)| b.watches_requests() && context.app.is_some());
    let mut poll = || {
        let (target, checks) = watched?;
        if store.stopped() { return None; }
        store.lab_network_failure(target, began, checks)
    };
    let result = bh_agent::lab::run_watched(
        dir,
        program,
        test,
        vars,
        out,
        serial,
        context,
        &mut |p| {
            store.report_step(p);
            if let Some(shots) = &mut shots {
                let trail = shots.after(p);
                store.update_lab_run(|r| r["trail"] = json!(trail));
            }
            if after_launch && marker.is_none() {
                marker = device.and_then(|(adb, target)| context::first_screen(context, adb.as_ref(), target, p));
            }
            if p["kind"] == "await" && p["status"] == "pass" {
                if let (Some(audit), Some((adb, target)), Some(app)) =
                    (audit.as_mut().filter(|a| !a.complete()), device, context.app.as_deref()) {
                    match crate::taps::hierarchy_xml(adb, target) {
                        Ok(xml) => audit.observe(app, &bh_screenmap::tree::parse_tree(&xml)),
                        Err(error) => warn(store, error),
                    }
                }
            }
            if failed_screen.is_null() && matches!(p["status"].as_str(), Some("fail" | "error")) {
                failed_screen = serial.and_then(|serial| store.ui_tree(Some(serial), false).ok()).unwrap_or_default();
            }
        },
        &mut |pid| store.update_lab_run(|r| r["pid"] = json!(pid)),
        if watched.is_some() { Some(&mut poll) } else { None },
    );
    store.update_lab_run(|r| r["pid"] = Value::Null);
    if stopped(store) {
        return Ok(result.unwrap_or_else(|_| {
            let mut report = skipped_report("Stopped by user", began as f64);
            report["device"] = json!(serial);
            report["durationMs"] = json!(now_ms().saturating_sub(began));
            report["runContext"] = json!(context);
            report["steps"][0]["kind"] = json!("interrupted");
            report["steps"][0]["target"] = json!("Test interrupted");
            report
        }));
    }
    let mut result = result?;
    if let Some(audit) = audit {
        result["accessibility"] = audit.summary();
    }
    if let Some(shots) = shots {
        shots.attach(&mut result);
    }
    let resources = monitor.and_then(|m| m.finish(&result));
    if let (Some((adb, target)), Some(before)) = (device, marker) {
        context::confirm(context, adb.as_ref(), target, before, boundary);
    }
    if let Some(resources) = resources {
        result["resources"] = resources;
    }
    if context.active_bundle.is_some() || context.bundle_after_launch.is_some() || result["resources"].is_object() {
        result["runContext"] = json!(context);
        std::fs::write(out.join("run.json"), result.to_string()).map_err(|e| e.to_string())?;
    }
    if !failed_screen.is_null() {
        result["failedScreen"] = failed_screen;
    }
    Ok(result)
}

fn go_back(store: &LabSlot, program: &[String], runner: &Arc<RealRunner>, target: &str) -> Result<(), JobError> {
    phase(store, "Going back to the starting point".into());
    bh_device::load_checkpoint(runner.as_ref(), target)
        .map_err(|e| JobError::Failed(format!("could not go back to the starting point: {e}")))?;
    let waiting = std::time::Instant::now();
    while !argent_answers(program, target) {
        if stopped(store) || waiting.elapsed() >= std::time::Duration::from_secs(30) {
            return Err(JobError::Failed(format!(
                "Argent could not read the screen of {target} within 30 seconds of going back to the starting point"
            )));
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Ok(())
}

fn lost_screen(out: &Path) -> Option<String> {
    let run: Value = serde_json::from_str(&std::fs::read_to_string(out.join("run.json")).ok()?).ok()?;
    let step = run["steps"].as_array()?.iter().find(|s| matches!(s["status"].as_str(), Some("fail" | "error")))?;
    let reason = step["reason"].as_str()?;
    (reason.contains("argent android helper is unavailable") || reason.contains("the UI tree was unreadable"))
        .then(|| reason.to_string())
}

fn same_avd(name: &str, avd: &str) -> bool {
    name == avd
        || name
            .strip_prefix(avd)
            .and_then(|rest| rest.strip_prefix('_'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn argent_answers(program: &[String], serial: &str) -> bool {
    let Some((bin, base)) = program.split_first() else {
        return false;
    };
    std::process::Command::new(bin)
        .args(base)
        .args(["run", "describe", "--udid", serial, "--json"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn emulator_serial(runner: &Arc<RealRunner>, avd: &str) -> Option<String> {
    let devices = bh_device::AdbScanner::new(runner.as_ref()).list().ok()?;
    devices
        .into_iter()
        .filter(|d| d.is_emulator && d.state == DeviceState::Online)
        .find(|d| super::emu_avd_name(runner, &d.serial).is_some_and(|name| name.eq_ignore_ascii_case(avd)))
        .map(|d| d.serial)
}

fn boot_avd(app: &tauri::AppHandle, stopped: &dyn Fn() -> bool, runner: &Arc<RealRunner>, avd: &str) -> Result<String, String> {
    let mut launch = None;
    if emulator_serial(runner, avd).is_none() {
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        launch = Some(bh_device::launch_emulator_detached(&sdk, avd, super::devices::emulator_gpu(app)?).map_err(|e| e.to_string())?);
    }
    let start = std::time::Instant::now();
    loop {
        if stopped() {
            return Err("stopped".into());
        }
        if let Some(serial) = emulator_serial(runner, avd) {
            if bh_device::AdbDevice::new(runner.as_ref(), &serial).boot_completed().unwrap_or(false) {
                return Ok(serial);
            }
        }
        if let Some(reason) = launch.as_ref().and_then(bh_device::EmulatorLaunch::failure) {
            return Err(format!("{avd} closed while it was starting: {reason}"));
        }
        if start.elapsed() >= std::time::Duration::from_secs(240) {
            return Err(format!("{avd} did not finish booting within 4 minutes"));
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

const MIN_ARGENT: (u64, u64) = (0, 38);

fn strip_escapes(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\u{1b}', Some(']')) => {
                while let Some(c) = chars.next() {
                    if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            ('\u{1b}', Some('[')) => {
                chars.next();
                while chars.next().is_some_and(|c| !c.is_ascii_alphabetic()) {}
            }
            (c, _) if c.is_control() && c != '\n' => {}
            (c, _) => out.push(c),
        }
    }
    out
}

fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.')).find_map(|word| {
        let parts: Vec<u64> = word.split('.').map(str::parse).collect::<Result<_, _>>().ok()?;
        (parts.len() >= 2).then(|| (parts[0], parts[1], parts.get(2).copied().unwrap_or(0)))
    })
}

fn argent_status() -> Value {
    let mut command = std::process::Command::new(&argent_program()[0]);
    command.args(&argent_program()[1..]).arg("--version").stdin(std::process::Stdio::null());
    let shown = format!("{} -lic 'argent --version'", argent_program()[0]);
    match command.output() {
        Ok(out) => {
            let text = strip_escapes(&format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
            let version = out.status.success().then(|| parse_version(&text)).flatten();
            let current = version.is_some_and(|(major, minor, _)| (major, minor) >= MIN_ARGENT);
            json!({
                "found": version.is_some(),
                "ok": current,
                "version": version.map(|(a, b, c)| format!("{a}.{b}.{c}")),
                "minimum": format!("{}.{}", MIN_ARGENT.0, MIN_ARGENT.1),
                "command": shown,
                "output": text.trim().lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"),
            })
        }
        Err(e) => json!({ "found": false, "ok": false, "version": null, "minimum": format!("{}.{}", MIN_ARGENT.0, MIN_ARGENT.1), "command": shown, "output": e.to_string() }),
    }
}

#[tauri::command]
pub async fn lab_argent() -> Value {
    tauri::async_runtime::spawn_blocking(argent_status).await.unwrap_or(Value::Null)
}

#[tauri::command]
pub async fn lab_init(app: tauri::AppHandle, dir: String) -> Result<(), String> {
    let path = PathBuf::from(&dir);
    std::fs::create_dir_all(&path).map_err(|e| format!("{dir}: {e}"))?;
    bh_agent::lab_env::init(&path)?;
    lab_set_dir(app, dir).await
}

#[tauri::command]
pub fn lab_create_environment(agent: State<'_, AgentState>, name: String, app: String, environment: Option<Value>) -> Result<String, String> {
    bh_agent::lab_env::create(&lab_dir(&agent.store)?, &name, &app, environment.as_ref())
}

#[tauri::command]
pub fn lab_save_environment(agent: State<'_, AgentState>, file: String, environment: Value) -> Result<String, String> {
    bh_agent::lab_env::save(&lab_dir(&agent.store)?, &file, &environment)
}

#[tauri::command]
pub fn lab_delete_environment(agent: State<'_, AgentState>, file: String) -> Result<(), String> {
    bh_agent::lab_env::delete(&lab_dir(&agent.store)?, &file)
}

#[tauri::command]
pub fn lab_save_file(agent: State<'_, AgentState>, kind: String, file: String, value: Value, create: bool) -> Result<String, String> {
    bh_agent::lab_plan::save(&lab_dir(&agent.store)?, &kind, &file, &value, create)
}

#[tauri::command]
pub fn lab_delete_file(agent: State<'_, AgentState>, kind: String, file: String) -> Result<(), String> {
    bh_agent::lab_plan::delete(&lab_dir(&agent.store)?, &kind, &file)
}

#[tauri::command]
pub fn lab_set_secret(agent: State<'_, AgentState>, name: String, value: String) -> Result<(), String> {
    bh_agent::lab_env::set_secret(&lab_dir(&agent.store)?, &name, &value)
}

#[tauri::command]
pub fn lab_set_matrix_environment(agent: State<'_, AgentState>, file: String, environment: Option<String>) -> Result<(), String> {
    bh_agent::lab::set_matrix_environment(&lab_dir(&agent.store)?, &file, environment.as_deref())
}

fn check(id: &str, title: &str, ok: bool, detail: String) -> Value {
    json!({ "id": id, "title": title, "ok": ok, "detail": detail })
}

#[tauri::command]
pub async fn lab_ready(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    environment: String,
    serial: Option<String>,
) -> Result<Vec<Value>, String> {
    let dir = lab_dir(&agent.store)?;
    let env = bh_agent::lab_env::load(&dir, &environment)?;
    let runner = state.get_runner().await.ok();
    let lab = agent.store.lab().unwrap_or(Value::Null);
    let mut checks = tauri::async_runtime::spawn_blocking(move || readiness(&dir, &env, &lab, runner, serial)).await.map_err(|e| e.to_string())?;
    let wanted: Vec<String> = bh_agent::lab_env::load(&lab_dir(&agent.store)?, &environment)?["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    if !wanted.is_empty() {
        let missing = missing_routes(&app, &state, &wanted).await;
        checks.push(check(
            "routes",
            "Routes",
            missing.is_empty(),
            if missing.is_empty() { format!("{} turned on during the run", wanted.join(", ")) } else { format!("Not loaded: {}; add its file in Routes", missing.join(", ")) },
        ));
    }
    Ok(checks)
}

fn readiness(dir: &Path, env: &Value, lab: &Value, runner: Option<Arc<RealRunner>>, serial: Option<String>) -> Vec<Value> {
    let mut checks = Vec::new();
    let argent = argent_status();
    checks.push(check(
        "argent",
        "Test robot",
        argent["ok"] == true,
        match argent["version"].as_str() {
            Some(v) if argent["ok"] == true => format!("Argent {v}"),
            Some(v) => format!("Argent {v} is older than {}; run npm i -g @swmansion/argent@latest", argent["minimum"].as_str().unwrap_or("")),
            None => format!("Argent was not found: {}", argent["output"].as_str().unwrap_or("")),
        },
    ));
    let avd = env["avd"].as_str().filter(|a| !a.is_empty());
    let online = |s: &str| runner.as_ref().is_some_and(|r| bh_device::AdbDevice::new(r.as_ref(), s).boot_completed().unwrap_or(false));
    let target = match (avd, &runner) {
        (Some(avd), Some(r)) => emulator_serial(r, avd),
        _ => serial.clone().filter(|s| online(s)),
    };
    checks.push(match (avd, &target, &runner) {
        (_, _, None) => check("device", "Device", false, "adb was not found; install the Android SDK platform tools".into()),
        (Some(avd), None, _) => check("device", "Device", true, format!("{} boots when the run starts", avd.replace('_', " "))),
        (_, Some(s), _) => check("device", "Device", true, format!("{s} is online")),
        (None, None, _) => check("device", "Device", false, "Start an emulator in Emulators or choose one for this environment".into()),
    });
    let app = env["app"].as_str().unwrap_or_default();
    match env["apk"].as_str().filter(|a| !a.is_empty()) {
        Some(apk) if apk.starts_with("http") => checks.push(check("app", "App", true, "Downloaded and installed when the run starts".into())),
        Some(apk) => {
            let name = Path::new(apk).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            checks.push(check("app", "App", Path::new(apk).is_file(), if Path::new(apk).is_file() { format!("{name} is installed when the run starts") } else { format!("{apk} does not exist") }));
        }
        None => {
            let installed = match (&runner, &target) {
                (Some(r), Some(s)) => r.run(&["-s", s, "shell", "pm", "path", app]).map(|o| o.stdout.contains("package:")).unwrap_or(false),
                _ => false,
            };
            checks.push(check("app", "App", installed, if installed { format!("{app} is installed") } else { format!("{app} is not installed; pick an APK for this environment") }));
        }
    }
    let set: Vec<&str> = lab["secretsSet"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let file = env["file"].as_str().unwrap_or_default();
    let needed: Vec<String> = lab["environments"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["file"] == file)
        .and_then(|e| e["secretsNeeded"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let missing: Vec<&String> = needed.iter().filter(|n| !set.contains(&n.as_str())).collect();
    checks.push(check(
        "account",
        "Test account",
        missing.is_empty(),
        if needed.iter().any(|name| !bh_agent::lab_env::valid_secret_name(name)) {
            "An unsupported key name needs attention in Test account".into()
        } else if needed.is_empty() {
            "No secrets needed".into()
        } else if missing.is_empty() {
            format!("{} set", needed.join(", "))
        } else {
            format!("Missing {}", missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))
        },
    ));
    if let Some(sign_in) = env["sign_in"].as_str() {
        let exists = dir.join(sign_in).is_file();
        checks.push(check("sign_in", "Starts signed in", exists, if exists { sign_in.trim_start_matches(".argent/e2e/").into() } else { format!("{sign_in} does not exist") }));
    }
    if let (Some(r), Some(s)) = (&runner, &target) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let skew = bh_device::doctor::clock_skew_secs(r.as_ref(), s, now);
        let fine = skew.is_none_or(|k| k.abs() <= 60);
        let synced = env["sync_clock"] == true;
        checks.push(check(
            "clock",
            "Device clock",
            fine || synced,
            match skew {
                Some(k) if !fine && synced => format!("{}; synced when the run starts", bh_device::doctor::describe_clock_skew(k)),
                Some(k) if !fine => format!("{}; turn on Sync clock", bh_device::doctor::describe_clock_skew(k)),
                _ => "In sync".into(),
            },
        ));
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn suite_dir(name: &str, config: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-lab-cmd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join(".argent/e2e/app/flow");
        std::fs::create_dir_all(&folder).unwrap();
        for test in ["a", "b", "c"] {
            std::fs::write(folder.join(format!("{test}.yaml")), "version: 2\n").unwrap();
        }
        std::fs::write(folder.join("suite.config.yaml"), config).unwrap();
        dir
    }

    #[test]
    fn an_argent_suite_folder_becomes_ordered_grouped_jobs() {
        let dir = suite_dir("expand", "tests: [c, a]\n");
        let jobs = scenario_jobs(&dir, ".argent/e2e/app/flow", None, &Value::Null, RunOptions::default()).unwrap();
        let tests: Vec<&str> = jobs.iter().map(|j| j.test.as_str()).collect();
        assert_eq!(tests, vec![".argent/e2e/app/flow/c.yaml", ".argent/e2e/app/flow/a.yaml"]);
        assert!(jobs.iter().all(|j| j.group.as_deref() == Some(".argent/e2e/app/flow") && !j.continue_on_failure));
        std::fs::write(dir.join(".argent/e2e/app/flow/suite.config.yaml"), "continueOnFailure: true\n").unwrap();
        let jobs = scenario_jobs(&dir, ".argent/e2e/app/flow/", None, &Value::Null, RunOptions::default()).unwrap();
        assert_eq!(jobs.len(), 3);
        assert!(jobs.iter().all(|j| j.continue_on_failure));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_suite_folder_prepares_the_app_only_before_its_first_test() {
        let dir = suite_dir("prepare", "tests: [a, b, c]\n");
        let options = RunOptions { clear_data: true, wait_updates: true, grant: vec!["android.permission.CAMERA".into()], ..Default::default() };
        let jobs = scenario_jobs(&dir, ".argent/e2e/app/flow", None, &Value::Null, options.clone()).unwrap();
        assert_eq!(jobs.iter().map(|j| (j.options.clear_data, j.options.grant.len())).collect::<Vec<_>>(), vec![(true, 1), (false, 0), (false, 0)]);
        let alone = scenario_jobs(&dir, ".argent/e2e/app/flow/b.yaml", None, &Value::Null, options).unwrap();
        assert!(alone[0].options.clear_data);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_single_test_runs_behind_the_first_test_of_its_folder() {
        let dir = suite_dir("behind", "tests: [a, b]\n");
        let planned = |test: &str, checkpoint: bool| {
            let request = RunRequest { test: Some(format!(".argent/e2e/app/flow/{test}.yaml")), options: Some(json!({ "checkpoint": checkpoint })), ..Default::default() };
            let plan = plan_run(&dir, request).unwrap();
            plan.jobs.iter().map(|j| j.test.rsplit('/').next().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(planned("b", true), ["a.yaml", "b.yaml"]);
        assert_eq!(planned("b", false), ["b.yaml"]);
        assert_eq!(planned("a", true), ["a.yaml"]);
        assert_eq!(planned("c", true), ["c.yaml"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_a_lost_argent_helper_makes_a_test_run_again() {
        let dir = std::env::temp_dir().join(format!("bh-lost-screen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |reason: &str| {
            let run = json!({ "steps": [{ "status": "pass" }, { "status": "fail", "reason": reason }] });
            std::fs::write(dir.join("run.json"), run.to_string()).unwrap();
        };
        write("could not read the UI tree: the argent android helper is unavailable: [AndroidDevtools:emulator-5554] Service is currently terminating");
        assert!(lost_screen(&dir).is_some_and(|r| r.contains("Service is currently terminating")));
        write("could not evaluate the condition — the UI tree was unreadable for the final 12312ms of the window: com.argent.androiddevtools.SnapshotInstrumentation$HelperTimeoutException: Helper worker timed out after 12000 ms for method: getHierarchy");
        assert!(lost_screen(&dir).is_some_and(|r| r.contains("HelperTimeoutException")));
        write("an element matching id=\"txt_pd_related_promos_empty\" was still visible");
        assert_eq!(lost_screen(&dir), None);
        std::fs::remove_file(dir.join("run.json")).unwrap();
        assert_eq!(lost_screen(&dir), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_copy_of_the_environment_emulator_counts_as_that_emulator() {
        assert!(same_avd("Shop_QA_E2E", "Shop_QA_E2E"));
        assert!(same_avd("Shop_QA_E2E_2", "Shop_QA_E2E"));
        assert!(same_avd("Shop_QA_E2E_12", "Shop_QA_E2E"));
        assert!(!same_avd("Shop_QA_E2E_", "Shop_QA_E2E"));
        assert!(!same_avd("Shop_QA_E2E_b", "Shop_QA_E2E"));
        assert!(!same_avd("Shop_QA", "Shop_QA_E2E"));
        assert!(!same_avd("Pixel_9", "Shop_QA_E2E"));
    }

    #[test]
    fn argent_is_asked_to_read_the_screen_of_the_device() {
        let program = |script: &str| vec!["/bin/sh".to_string(), "-c".into(), script.into(), "sh".into()];
        assert!(argent_answers(&program(r#"[ "$*" = "run describe --udid emulator-5554 --json" ]"#), "emulator-5554"));
        assert!(!argent_answers(&program("exit 1"), "emulator-5554"));
        assert!(!argent_answers(&[], "emulator-5554"));
    }

    #[test]
    fn only_the_first_test_of_each_folder_run_prepares_the_starting_point() {
        let dir = suite_dir("checkpoint", "tests: [a, b, c]\n");
        std::fs::create_dir_all(dir.join("matrices")).unwrap();
        std::fs::write(dir.join("matrices/flow.toml"), "test = \".argent/e2e/app/flow\"\n[[rows]]\nname = \"one\"\nvars = { qty = \"1\" }\n[[rows]]\nname = \"two\"\nvars = { qty = \"2\" }\n").unwrap();
        let prepared = |scenario: &str, checkpoint: bool| {
            let options = bh_agent::lab_env::run_options(Some(&json!({ "checkpoint": checkpoint })), &[], None);
            let jobs = scenario_jobs(&dir, scenario, None, &Value::Null, serde_json::from_value(options).unwrap()).unwrap();
            (0..jobs.len()).map(|i| tests_prepared(&jobs, i)).collect::<Vec<_>>()
        };
        assert_eq!(prepared(".argent/e2e/app/flow", true), [2, 0, 0]);
        assert_eq!(prepared("matrices/flow.toml", true), [2, 0, 0, 2, 0, 0]);
        assert_eq!(prepared(".argent/e2e/app/flow", false), [0, 0, 0]);
        assert_eq!(prepared(".argent/e2e/app/flow/b.yaml", true), [0]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_profile_runs_on_top_of_its_environment_and_keeps_its_own_results() {
        let dir = suite_dir("profile", "tests: [a]\n");
        std::fs::create_dir_all(dir.join("environments")).unwrap();
        std::fs::write(dir.join("environments/qa.toml"), "app = \"com.example.app\"\navd = \"QA\"\n[vars]\nclient = \"1\"\n").unwrap();
        let seller = json!({ "role": "Seller", "avd": "Tablet", "vars": { "client": "7" } });
        bh_agent::lab_plan::save(&dir, "profiles", "seller", &seller, true).unwrap();
        let test = ".argent/e2e/app/flow/a.yaml";
        let plan = |profile: Option<&str>| plan_run(&dir, RunRequest {
            test: Some(test.into()), environment: Some("environments/qa.toml".into()), profile: profile.map(String::from), ..Default::default()
        });
        let before = plan(None).unwrap();
        assert_eq!((before.jobs[0].out.clone(), before.running["column"].clone()), (dir.join("runs/_tests/app__flow__a"), Value::Null));
        let own = plan(Some("")).unwrap();
        assert_eq!((own.base.avd.as_deref(), own.jobs[0].out.clone()), (Some("QA"), dir.join("runs/_on/qa/-/_tests/app__flow__a")));
        let seller = plan(Some("profiles/seller.toml")).unwrap();
        assert_eq!((seller.base.avd.as_deref(), &seller.jobs[0].vars["client"]), (Some("Tablet"), &json!("7")));
        assert_eq!(seller.jobs[0].out, dir.join("runs/_on/qa/seller/_tests/app__flow__a"));
        assert_eq!(seller.running["column"], json!({ "environment": "environments/qa.toml", "profile": "profiles/seller.toml" }));
        assert_ne!(own.running["claims"], seller.running["claims"]);
        assert!(plan(Some("gone")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_run_answers_only_with_the_mocks_of_its_environment() {
        let mock = |id: &str, group: Option<&str>, enabled: bool| {
            let mock: bh_proxy::Mock = serde_json::from_value(json!({ "id": id, "method": "GET", "path": "/v1/orders", "group": group, "enabled": enabled })).unwrap();
            bh_proxy::mocks::ActiveMock::new(mock)
        };
        let saved = [mock("mine", None, true), mock("empty", Some("No orders"), false), mock("other", Some("Late"), true)];
        assert!(mock_group(&saved, None).unwrap().is_empty());
        let picked = mock_group(&saved, Some("No orders")).unwrap();
        assert_eq!(picked.iter().map(|m| (m.id.as_str(), m.enabled)).collect::<Vec<_>>(), [("empty", true)]);
        assert!(mock_group(&saved, Some("Gone")).unwrap_err().contains("\"Gone\""));

        let stats = bh_proxy::HostStats::default();
        let run = RunMocks(Some(&stats.data));
        run.answer_with(&RunOptions { mocks: Some("No orders".into()), answers: picked, ..Default::default() }).unwrap();
        assert_eq!(stats.data.report().unwrap().unused, ["empty"]);
        run.answer_with(&RunOptions::default()).unwrap();
        assert_eq!(stats.data.report().unwrap().name, "");
        drop(run);
        assert_eq!(stats.data.report(), None);
        assert!(needs_capture(&RunOptions { mocks: Some("No orders".into()), ..Default::default() }, &[]));
    }

    #[test]
    fn a_run_never_starts_with_a_service_that_is_not_loaded() {
        assert!(services_loaded(&[]).is_ok());
        let error = services_loaded(&["cart".into(), "session".into()]).unwrap_err();
        assert!(error.contains("cart, session") && error.contains("real server") && error.contains("Routes"));
    }

    #[test]
    fn protected_suites_cannot_drop_routes_or_write_guards_on_override() {
        let dir = suite_dir("suite-guard", "tests: [a]\n");
        for folder in ["suites", "environments"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let file = "suites/cart.toml";
        std::fs::write(dir.join(file), "environment='qa'\nscenarios=['.argent/e2e/app/flow']").unwrap();
        std::fs::write(dir.join("environments/qa.toml"), "app='dev.sample'\nroutes=['stock']\n[[guard.requests]]\nmethod='POST'\npath='/*'").unwrap();
        std::fs::write(dir.join("environments/open.toml"), "app='dev.sample'").unwrap();
        let plan = |env: &str| plan_run(&dir, RunRequest { suite: Some(file.into()), environment: Some(env.into()), ..Default::default() });
        assert!(plan("qa").is_ok());
        assert!(plan("environments/qa.toml").is_ok());
        assert!(plan("open").is_err());
        assert!(plan("").is_err());
        let mut tasks = agent_assignments(json!({"environment":"open","assignments":[
            {"serial":"one","suite":file},{"serial":"two","suite":file}
        ]})).unwrap();
        assert!(split_agent_suites(&dir, &mut tasks).unwrap_err().contains("qa"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_suite_runs_in_the_environment_it_names_unless_another_is_passed() {
        let dir = suite_dir("suite-env", "tests: [a]\n");
        std::fs::create_dir_all(dir.join("suites")).unwrap();
        std::fs::create_dir_all(dir.join("environments")).unwrap();
        std::fs::write(dir.join("suites/cart.toml"), "environment = \"qa\"\nscenarios = [\".argent/e2e/app/flow\"]\n").unwrap();
        std::fs::write(dir.join("environments/qa.toml"), "app = \"com.example.app\"\ncapture = true\n").unwrap();
        let plan = |environment: Option<&str>| plan_run(&dir, RunRequest { suite: Some("suites/cart.toml".into()), environment: environment.map(String::from), ..Default::default() });
        assert!(plan(None).unwrap().base.capture);
        assert!(!plan(Some("")).unwrap().base.capture);
        std::fs::remove_file(dir.join("environments/qa.toml")).unwrap();
        assert!(plan(None).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_matrix_over_a_suite_folder_runs_the_whole_folder_per_variant() {
        let dir = suite_dir("variants", "tests: [a, b]\n");
        std::fs::create_dir_all(dir.join("matrices")).unwrap();
        std::fs::write(dir.join("matrices/flow.toml"), "test = \".argent/e2e/app/flow\"\n[[rows]]\nname = \"one\"\nvars = { qty = \"1\" }\n[[rows]]\nname = \"two\"\nvars = { qty = \"2\" }\n").unwrap();
        let env = json!({ "vars": { "qty": "0", "client": "7" } });
        let options = RunOptions { clear_data: true, ..Default::default() };
        let jobs = scenario_jobs(&dir, "matrices/flow.toml", None, &env, options.clone()).unwrap();
        let seen: Vec<(&str, &str, &str, bool)> = jobs.iter().map(|j| (j.row.as_str(), j.test.as_str(), j.vars["qty"].as_str().unwrap(), j.options.clear_data)).collect();
        assert_eq!(seen, vec![
            ("one", ".argent/e2e/app/flow/a.yaml", "1", true),
            ("one", ".argent/e2e/app/flow/b.yaml", "1", false),
            ("two", ".argent/e2e/app/flow/a.yaml", "2", true),
            ("two", ".argent/e2e/app/flow/b.yaml", "2", false),
        ]);
        assert!(jobs.iter().all(|j| j.scenario == "matrices/flow.toml" && j.vars["client"] == "7"));
        assert_eq!(jobs[3].out, dir.join("runs/flow/two/b"));
        assert_ne!(jobs[1].group, jobs[2].group);
        let only = scenario_jobs(&dir, "matrices/flow.toml", Some(&["two".to_string()]), &env, options).unwrap();
        assert_eq!(only.len(), 2);

        std::fs::create_dir_all(&jobs[0].out).unwrap();
        std::fs::write(jobs[0].out.join("run.json"), r#"{"ok":true,"passed":1,"steps":[]}"#).unwrap();
        merge_variant(&jobs, 0);
        assert!(!dir.join("runs/flow/one/run.json").exists());
        let context = RunContext::new(&dir, &jobs[1].test);
        write_skipped(&jobs[1].out, "earlier failed", 5, &context);
        merge_variant(&jobs, 1);
        let merged: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("runs/flow/one/run.json")).unwrap()).unwrap();
        assert_eq!((&merged["ok"], &merged["passed"], &merged["skipped"]), (&json!(false), &json!(1), &json!(1)));
        assert!(merged["runContexts"][0]["runContext"].is_null());
        assert_eq!(merged["runContexts"][1], json!({ "test": jobs[1].test, "runContext": context }));
        assert_eq!(history_entry(&jobs[1], &Value::Null, None, 5, 6, &context, None)["runContext"], json!(context));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn agent_suite_scenarios_are_assigned_once_across_devices() {
        let dir = suite_dir("agent-shard", "tests: [a]\n");
        std::fs::create_dir_all(dir.join("suites")).unwrap();
        std::fs::write(dir.join("suites/shop.toml"), "scenarios = ['a','b','c']").unwrap();
        let mut assignments = agent_assignments(json!({"environment":"qa","assignments":[
            {"serial":"one","suite":"shop"},{"serial":"two","suite":"shop"}
        ]})).unwrap();
        split_agent_suites(&dir, &mut assignments).unwrap();
        assert_eq!(assignments[0].matrices.as_ref().unwrap(), &["a","c"]);
        assert_eq!(assignments[1].matrices.as_ref().unwrap(), &["b"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_agent_names_the_environment_and_cannot_let_writes_through() {
        let request = |extra: Value| {
            let mut assignment = json!({ "serial": "emulator-5554" });
            assignment.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            json!({ "environment": "environments/qa.toml", "assignments": [assignment] })
        };
        for bad in [json!({}), json!({"matrix":"a","test":"b"}), json!({"suite":"a","scenarios":["b"]}), json!({"test":"a","rows":["x"]}), json!({"scenarios":[]})] {
            assert!(agent_assignments(request(bad)).is_err());
        }
        let all_rows = agent_assignments(request(json!({ "matrix": "matrices/cart.toml" }))).unwrap();
        assert_eq!((&all_rows[0].matrix, all_rows[0].matrices.as_deref()), (&None, Some(&["matrices/cart.toml".to_string()][..])));
        assert_eq!(all_rows[0].environment.as_deref(), Some("environments/qa.toml"));
        let one_row = agent_assignments(request(json!({ "matrix": "matrices/cart.toml", "rows": ["one"] }))).unwrap();
        assert_eq!((one_row[0].matrix.as_deref(), &one_row[0].rows), (Some("matrices/cart.toml"), &vec!["one".to_string()]));
        for extra in [json!({ "allow_writes": true }), json!({ "allowWrites": true }), json!({ "options": { "guard": {} } })] {
            assert!(agent_assignments(request(extra)).unwrap_err().contains("unknown field"));
        }
        assert!(agent_assignments(json!({ "assignments": [] })).unwrap_err().contains("environment"));
        assert!(agent_assignments(json!({ "environment": " ", "assignments": [] })).is_err());
    }

    #[test]
    fn a_failure_keeps_the_screen_and_the_crash_since_the_test_started() {
        let runner = bh_device::FakeRunner::new();
        let device_now = now_ms() / 1000 + 100;
        runner.enqueue_ok(&format!("{device_now}\n"));
        runner.enqueue_ok("--------- beginning of crash\nE/AndroidRuntime( 1): FATAL EXCEPTION: main\n\n");
        let crashes = crash_lines(&runner, "emulator-5554", 5_000_000);
        assert_eq!(crashes, vec!["E/AndroidRuntime( 1): FATAL EXCEPTION: main"]);
        let since: i64 = runner.calls.lock().unwrap()[1].last().unwrap().trim_end_matches(".000").parse().unwrap();
        assert!((5099..=5101).contains(&since), "{since}");
        let tree = json!({ "nodes": [
            "ImageView id=com.android.systemui:id/wifi @(0.9,0.02)",
            "Button id=go text=\"Pay @(now)\" @(0.500,0.924) clickable",
            "TextView id=below @(0.500,1.093)",
            "Group",
        ] });
        let evidence = failure_evidence(Ok(tree), crashes);
        assert_eq!(evidence, json!({ "screen": ["Button id=go text=\"Pay @(now)\" @(0.500,0.924) clickable", "Group"], "crashes": ["E/AndroidRuntime( 1): FATAL EXCEPTION: main"] }));
        assert_eq!(failure_evidence(Err("device offline".into()), Vec::new()), json!({ "screen": ["device offline"] }));
    }

    #[test]
    fn suite_comparison_is_scoped_to_the_configured_app_and_rejects_unpinned_services() {
        let mut config = bh_config::LabConfig {
            comparison: Some(bh_config::LabComparison {
                app: "dev.sample".into(), target: "http://127.0.0.1:9000".into(), environment: "demo".into(),
                fixture: "cart-v1".into(), service_revisions: [("cart".into(), "v1".into())].into(),
            }),
            ..Default::default()
        };
        let dir = Path::new(".");
        let mut job = job_for("case", RunOptions { app: Some("dev.other".into()), ..Default::default() });
        configure_job(dir, &mut job, &config).unwrap();
        assert!(job.options.baseline.is_none());
        job.options.app = Some("dev.sample".into());
        configure_job(dir, &mut job, &config).unwrap();
        let context = context::for_test(dir, &job.test, &job.options, &json!("1"));
        assert_eq!(context.fixture.as_deref(), Some("cart-v1"));
        let entry = |job: &Job| history_entry(job, &json!({"baseline":{"verifiedAfter":true}}), None, 1, 2, &context, None);
        let first = entry(&job);
        assert_eq!(first["baselineVerified"], true);
        assert!(first["serviceProfile"].is_string());
        config.comparison.as_mut().unwrap().service_revisions.insert("cart".into(), "v2".into());
        configure_job(dir, &mut job, &config).unwrap();
        assert_ne!(entry(&job)["serviceProfile"], first["serviceProfile"]);
        config.comparison.as_mut().unwrap().target = "https://example.invalid".into();
        assert!(configure_job(dir, &mut job, &config).is_err());
        let c = config.comparison.as_mut().unwrap();
        c.target = "http://127.0.0.1:9000".into();
        c.service_revisions.clear();
        assert!(configure_job(dir, &mut job, &config).is_err());
    }

    #[test]
    fn history_separates_driver_and_job_time_without_recording_request_details() {
        let context = RunContext::new(Path::new("."), "missing.yaml");
        let mut job = job_for("case", RunOptions::default());
        let mut report = json!({"startedAt": 20, "durationMs": 50, "ok": true,
            "steps": [{"requests": ["GET /private 200"]}, {"requests": ["POST /private 201"]}]});
        let entry = |job: &Job, report: &Value| history_entry(job, report, None, 10, 90, &context, None);
        assert!(entry(&job, &report)["requests"].is_null());
        job.options.capture = true;
        let sample = entry(&job, &report);
        assert_eq!(sample["ms"], 80);
        assert_eq!(sample["scenarioMs"], 50);
        assert_eq!(sample["requests"], 2);
        assert!(!sample.to_string().contains("/private"));
        report["trafficTruncated"] = json!(true);
        assert!(entry(&job, &report)["requests"].is_null());
    }

    fn job_for(scenario: &str, options: RunOptions) -> Job {
        Job { scenario: scenario.into(), row: "r".into(), test: "t".into(), vars: Value::Null, out: PathBuf::new(), options, group: None, continue_on_failure: false, variant: None }
    }

    #[test]
    fn capture_guard_and_routes_no_longer_make_a_run_exclusive() {
        let guard = GuardOptions { local_only: false, allow_writes: false, requests: vec![GuardRequest { method: "POST".into(), path: "/x".into(), host: None }] };
        let base = RunOptions { capture: true, wait_updates: true, routes: vec!["r".into()], guard, ..Default::default() };
        let jobs = vec![job_for(".argent/e2e/a.yaml", base.clone())];
        assert!(!is_exclusive(&base, &jobs));
        assert!(is_exclusive(&base, &[job_for("catalog/x.toml", base.clone())]));
    }

    #[test]
    fn a_failed_sign_in_stays_in_the_report_of_its_own_test() {
        let dir = std::env::temp_dir().join(format!("bh-sign-in-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Arc::new(AgentStore::new(Default::default()));
        store.try_start_lab_run(None, json!({ "results": [] })).unwrap();
        let slot = LabSlot::new(store, None);
        let result = json!({ "event": "result", "data": { "ok": false, "passed": 1, "failed": 1, "errored": 0, "skipped": 0, "startedAt": 5, "durationMs": 9, "steps": [
            { "index": 0, "kind": "launch", "status": "pass" },
            { "index": 1, "kind": "await", "target": "visible id=home", "status": "fail", "reason": "no element matched id=home\nseen 3 times" },
        ] } });
        let program = vec!["/bin/sh".to_string(), "-c".into(), format!("printf '%s\\n' '{result}'"), "sh".into()];
        let options = RunOptions { setup: Some(".argent/e2e/sign-in.yaml".into()), ..Default::default() };
        for name in ["cart", "order"] {
            let mut job = job_for(&format!(".argent/e2e/{name}.yaml"), options.clone());
            job.out = dir.join("runs").join(name);
            let mut context = RunContext::new(&dir, &job.test);
            let report = run_job(&slot, &dir, &program, None, None, None, &job, &mut Prepared::default(), &mut context).unwrap_or_else(|_| panic!("the sign-in failure was not kept"));
            let saved: Value = serde_json::from_str(&std::fs::read_to_string(job.out.join("run.json")).unwrap()).unwrap();
            assert_eq!(saved, report);
            assert_eq!((&saved["signIn"], &saved["failureClass"]), (&json!(".argent/e2e/sign-in.yaml"), &json!("setup")));
            assert_eq!((&saved["steps"][1]["target"], &saved["runContext"]), (&json!("visible id=home"), &json!(context)));
            assert!(job.out.join("_sign-in/run.json").is_file());
            assert_eq!(sign_in_error(&report).unwrap(), "Could not sign in with .argent/e2e/sign-in.yaml: no element matched id=home");
        }
        assert_eq!(sign_in_error(&json!({ "ok": false })), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_panicking_run_becomes_an_error_instead_of_unwinding() {
        let result = guarded(|| panic!("boom"));
        assert_eq!(result.unwrap_err(), "the lab run stopped unexpectedly");
        assert!(guarded(|| Ok(())).is_ok());
    }

    #[test]
    fn only_capturing_runs_hold_routes() {
        assert!(!needs_capture(&RunOptions::default(), &[]));
        assert!(needs_capture(&RunOptions { capture: true, ..Default::default() }, &[]));
        assert!(needs_capture(&RunOptions { routes: vec!["r".into()], ..Default::default() }, &[]));
    }

    #[test]
    fn a_stopped_driver_without_a_verdict_retains_its_traffic() {
        let store = Arc::new(AgentStore::new(Default::default()));
        store.try_start_lab_run(Some("a"), json!({"stopped":true})).unwrap();
        let slot = LabSlot::new(store, Some("a"));
        let dir = std::env::temp_dir().join(bh_routes::share::new_uuid());
        let mut context = RunContext::new(&dir, "plan.yaml");
        let mut run = argent(&slot, &dir, &[], "plan.yaml", &Value::Null, &dir, Some("a"), None, &mut context, false, None, None).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(run["skipped"], 1);
        assert_eq!(run["passed"], 0);
        assert_eq!(run["device"], "a");
        let start = run["startedAt"].as_f64().unwrap();
        bh_agent::lab_data::attach_requests(&mut run, &[(start, "GET /session 200".into())]);
        assert_eq!(run["steps"][0]["requests"], json!(["GET /session 200"]));
        assert_eq!(baseline::classify(&run), None);
    }

    #[test]
    fn a_skipped_test_reports_skip_not_error() {
        let report = skipped_report("earlier failed", 5.0);
        assert_eq!(report["ok"], false);
        assert_eq!(report["skipped"], 1);
        assert_eq!(report["errored"], 0);
        assert_eq!(report["steps"][0]["status"], "skip");
    }

    #[test]
    fn a_slow_update_keeps_the_test_waiting_past_the_old_deadline() {
        let check = "/v0.1/public/codepush/update_check".to_string();
        let deploy = "/v0.1/public/codepush/report_status/deploy".to_string();
        let download = "/v0.1/public/codepush/report_status/download".to_string();
        let mut paths = vec![deploy.clone(), check.clone()];
        let available = update_available(r#"{"update_info":{"is_available":true}}"#);
        assert_eq!(update_state(&paths, available, 24, Some(13)), UpdateState::Downloading);
        paths.push(download);
        assert_eq!(update_state(&paths, available, 25, Some(14)), UpdateState::Downloaded);
        paths.extend([deploy, check]);
        assert_eq!(update_state(&paths, available, 27, Some(16)), UpdateState::Applied);
    }

    #[test]
    fn only_an_explicit_negative_check_skips_the_grace_period() {
        let paths = vec!["/codepush/update_check".to_string()];
        let no = update_available(r#"{"update_info":{"is_available":false}}"#);
        assert_eq!(update_state(&paths, no, 5, Some(1)), UpdateState::Current);
        assert_eq!(update_state(&paths, update_available("truncated"), 5, Some(1)), UpdateState::Checking);
        assert_eq!(update_state(&paths, None, 39, Some(30)), UpdateState::Unknown);
        assert_eq!(update_state(&[], None, 30, None), UpdateState::Absent);
        assert_eq!(update_state(&["/codepush/report_status/download".into()], None, 40, None), UpdateState::Downloaded);
    }

    #[test]
    fn reads_argent_versions() {
        assert_eq!(parse_version("0.38.0\n"), Some((0, 38, 0)));
        assert_eq!(parse_version("argent v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("zsh: command not found: argent"), None);
        let noisy = "\u{1b}]633;P;PromptType=oh-my-zsh\u{7}\u{1b}]633;P;HasRichCommandDetection=True\u{7}\u{1b}[0m0.38.0\n";
        assert_eq!(strip_escapes(noisy), "0.38.0\n");
        assert_eq!(parse_version(&strip_escapes(noisy)), Some((0, 38, 0)));
    }

    #[test]
    fn a_data_set_that_cannot_start_reports_why() {
        let out = std::env::temp_dir().join(format!("bh-unrun-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let context = RunContext::new(&out, "test.yaml");
        write_unrun(&out, "binary_range (CodePush): no captured response", 1000, &context);
        let run: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(out.join("run.json")).unwrap()).unwrap();
        assert_eq!(run["ok"], false);
        assert_eq!(run["steps"][0]["status"], "error");
        assert_eq!(run["steps"][0]["reason"], "binary_range (CodePush): no captured response");
        assert_eq!(run["runContext"], json!(context));
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_fatal_error_replaces_the_old_result_but_not_the_report_of_the_same_run() {
        let out = std::env::temp_dir().join(format!("bh-fatal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let context = RunContext::new(&out, "test.yaml");
        let file = out.join("run.json");
        let saved = || serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap();
        std::fs::write(&file, json!({ "ok": true, "startedAt": 900 }).to_string()).unwrap();
        write_fatal(&out, "install failed", 1000, &context);
        assert_eq!((&saved()["ok"], &saved()["steps"][0]["reason"]), (&json!(false), &json!("install failed")));
        std::fs::write(&file, json!({ "ok": false, "startedAt": 1200, "guard": ["POST /orders"] }).to_string()).unwrap();
        write_fatal(&out, "a request was blocked", 1000, &context);
        assert_eq!(saved()["guard"], json!(["POST /orders"]));
        std::fs::remove_dir_all(&out).unwrap();
    }
}
