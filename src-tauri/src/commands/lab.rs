use crate::state::{AgentState, AppState};
use bh_agent::{AgentStore, LabSlot};
use bh_device::{CommandRunner, DeviceScanner, DeviceState, RealRunner, RealSdkRunner};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

pub mod catalog;
mod fresh;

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
    capture: bool,
    #[serde(default)]
    wait_updates: bool,
    #[serde(default)]
    guard: GuardOptions,
    #[serde(default)]
    routes: Vec<String>,
    #[serde(skip)]
    baseline: Option<catalog::Baseline>,
    #[serde(skip)]
    fresh: Option<fresh::Install>,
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
}

fn lab_dir(store: &AgentStore) -> Result<PathBuf, String> {
    store.lab_path().ok_or_else(|| "no lab folder: choose one in the Lab view".into())
}

fn some(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

#[tauri::command]
pub fn lab_read(agent: State<'_, AgentState>) -> Value {
    agent.store.lab().unwrap_or(Value::Null)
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
pub fn lab_stop(agent: State<'_, AgentState>, serial: Option<String>) -> Result<(), String> {
    for pid in agent.store.stop_lab_runs(serial.as_deref())? {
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
    base.fresh.is_none() && (base.capture || !base.guard_rules().is_empty() || !base.routes.is_empty() || jobs.iter().any(|j| j.options.wait_updates))
}

fn is_exclusive(base: &RunOptions, jobs: &[Job]) -> bool {
    base.fresh.is_some() || jobs.iter().any(|j| j.scenario.starts_with("catalog/"))
}

fn plan_run(dir: &Path, request: RunRequest) -> Result<Plan, String> {
    let RunRequest { matrix, matrices, suite, test, rows, serial, options, environment, allow_writes } = request;
    let env_file = match environment {
        Some(e) => Some(e).filter(|e| !e.is_empty()),
        None => matrix.as_deref().and_then(|m| bh_agent::lab::matrix_environment(dir, m)),
    };
    let env = env_file.map(|f| bh_agent::lab_env::load(dir, &f)).transpose()?;
    let request = options.unwrap_or(Value::Null);
    let resolve = |scenario: Option<&str>| -> Result<RunOptions, String> {
        let env_app = env.as_ref().is_some_and(|e| e["app"].is_string());
        let matrix_run = scenario.filter(|s| !env_app && s.starts_with("matrices/")).and_then(|m| bh_agent::lab::matrix_app(dir, m)).map_or(Value::Null, |app| json!({ "app": app }));
        let merged = bh_agent::lab_env::run_options(env.as_ref(), &[&matrix_run, &request], allow_writes.filter(|a| *a));
        let options: RunOptions = serde_json::from_value(merged).map_err(|e| format!("invalid run options: {e}"))?;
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
        jobs.extend(scenario_jobs(dir, scenario, rows.as_deref(), &env_vars, options)?);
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
    });
    Ok(Plan { jobs, base, serial, running })
}

async fn begin(app: tauri::AppHandle, state: &AppState, store: Arc<AgentStore>, dir: PathBuf, plans: Vec<Plan>) -> Result<(), String> {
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
    for (plan, held) in plans.into_iter().zip(held) {
        launch_jobs(app.clone(), store.clone(), dir.clone(), runner.clone(), plan.jobs, plan.serial, plan.base, None, held);
    }
    Ok(())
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
    allow_writes: Option<bool>,
) -> Result<(), String> {
    let store = agent.store.clone();
    let dir = lab_dir(&store)?;
    let serial = serial.filter(|s| !s.is_empty());
    let plan = plan_run(&dir, RunRequest { matrix, matrices, suite, test, rows, serial, options, environment, allow_writes })?;
    begin(app, &state, store, dir, vec![plan]).await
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
    begin(app, &state, store, dir, plans).await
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
) {
    let exclusive = is_exclusive(&base, &jobs);
    std::thread::spawn(move || {
        let store = LabSlot::new(store, serial.as_deref());
        let outcome = match (&base.fresh, &runner) {
            (Some(install), Some(adb)) => {
                phase(&store, "Booting a temporary emulator".into());
                install.with_device(adb.as_ref(), || stopped(&store), |target| {
                    if stopped(&store) {
                        return Ok(());
                    }
                    store.update_lab_run(|r| r["device"] = json!(target));
                    phase(&store, "Starting local capture".into());
                    let port = tauri::async_runtime::block_on(super::capture::start_fresh(&app, target))?;
                    let _ = app.emit("lab-capture-started", json!({ "serial": target, "port": port }));
                    let result = (|| {
                        if stopped(&store) {
                            return Ok(());
                        }
                        phase(&store, "Checking the emulator and installing the APK".into());
                        install.install(adb.as_ref(), target)?;
                        if let Some(url) = base.baseline.as_ref().and_then(|b| b.connectivity.as_deref()) {
                            phase(&store, "Verifying simulated Android connectivity".into());
                            install.simulate_connectivity(adb.as_ref(), target, port, url, || stopped(&store))?;
                        }
                        guarded(|| execute(&app, &store, &dir, runner.clone(), &jobs, Some(target.into()), &base))
                    })();
                    let cleanup = tauri::async_runtime::block_on(super::capture::stop_fresh(&app, target, port));
                    result.and(cleanup)
                })
            }
            (Some(_), None) => Err("Missing Android tools for fresh install".into()),
            (None, _) => guarded(|| execute(&app, &store, &dir, runner, &jobs, serial, &base)),
        };
        if let Some(state) = app.try_state::<AppState>() {
            if routes_held {
                state.route_leases.lock().unwrap_or_else(|e| e.into_inner()).release(&state.routes);
            }
            if let Some(previous) = previous {
                state.routes.write().unwrap_or_else(|e| e.into_inner()).enabled = previous;
            }
            if exclusive && (!base.guard.requests.is_empty() || base.wait_updates || state.host_stats.guard.local_only()) {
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
    });
}

fn setup_out(dir: &Path, setup: &str, serial: Option<&str>) -> PathBuf {
    let out = bh_agent::lab::test_run_dir(dir, setup);
    match serial {
        Some(serial) => out.join(serial.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect::<String>()),
        None => out,
    }
}

fn guarded(run: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Err("the lab run stopped unexpectedly".into()))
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
    };
    if let Some(suite) = bh_agent::lab::argent_suite(dir, scenario)? {
        let mut jobs = Vec::new();
        for test in &suite.tests {
            for mut job in scenario_jobs(dir, test, None, env_vars, options.clone())? {
                job.group = Some(scenario.trim_end_matches('/').to_string());
                job.continue_on_failure = suite.continue_on_failure;
                jobs.push(job);
            }
        }
        return Ok(jobs);
    }
    if scenario.starts_with("matrices/") {
        let names = match rows {
            Some(rows) => rows.to_vec(),
            None => bh_agent::lab::matrix_rows(dir, scenario)?,
        };
        return names
            .iter()
            .map(|row| bh_agent::lab::matrix_row(dir, scenario, row).map(|(test, vars, out)| job(row, test, vars, out)))
            .collect();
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
        || base.capture
        || !guard.is_empty()
        || !base.routes.is_empty();
    let runner = match (runner, needs_adb) {
        (Some(runner), _) => Some(runner),
        (None, true) => return Err("adb was not found; install the Android SDK platform tools".into()),
        (None, false) => None,
    };
    let mut serial = serial;
    if let (Some(avd), Some(runner)) = (some(&base.avd), &runner) {
        phase(store, format!("Booting {avd}"));
        let booted = boot_avd(store, runner, avd)?;
        if store.device_taken(&booted) {
            return Err(format!("{booted} is already used by another lab run"));
        }
        serial = Some(booted);
        store.update_lab_run(|r| r["device"] = json!(serial));
    }
    if stopped(store) {
        return Ok(());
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
        let main_free = store.active_lab_runs() <= 1
            && app.try_state::<AppState>().is_some_and(|s| tauri::async_runtime::block_on(async { s.proxy.lock().await.is_none() }));
        if exclusive || main_free {
            if let Some(port) = tauri::async_runtime::block_on(crate::commands::capture::ensure_capture(app, &target))? {
                let _ = app.emit("lab-capture-started", json!({ "serial": target, "port": port }));
            }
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
            stats.guard.set(guard);
        }
    }
    let result = run_jobs(store, dir, runner, serial.as_deref(), jobs, stats.as_deref());
    if let Some(held) = lease.lease() {
        if !base.guard.requests.is_empty() || base.wait_updates {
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
) -> Result<(), String> {
    let program = argent_program();
    let mut installed: Option<String> = None;
    let mut signed_in: Option<String> = None;
    let mut broken: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for (index, job) in jobs.iter().enumerate() {
        if stopped(store) {
            return Ok(());
        }
        if let Some(group) = job.group.as_deref().filter(|g| broken.contains(g)) {
            let reason = format!("skipped because an earlier test in {group} failed");
            write_skipped(&job.out, &reason, now_ms());
            record_skipped(store, job, &reason);
            continue;
        }
        let queue: Vec<&str> = jobs[index + 1..].iter().filter(|j| j.scenario == job.scenario).map(|j| j.row.as_str()).collect();
        let matrix = job.scenario.starts_with("matrices/").then_some(&job.scenario);
        store.update_lab_run(|r| {
            r["matrix"] = json!(matrix);
            r["test"] = json!(matrix.is_none().then_some(&job.test));
            r["row"] = json!(job.row);
            r["queue"] = json!(queue);
            r["index"] = json!(index);
            r["step"] = json!(0);
            r["startedAt"] = json!(now_ms());
        });
        let began = now_ms();
        let outcome = run_job(store, dir, &program, runner.as_ref(), serial, stats, job, &mut installed, &mut signed_in);
        if stopped(store) {
            return Ok(());
        }
        let (ok, error) = match outcome {
            Ok(ok) => (ok, None),
            Err(JobError::Fatal(error)) => {
                record(store, job, false, Some(&error));
                return Err(error);
            }
            Err(JobError::Failed(error)) => {
                write_unrun(&job.out, &error, began);
                (false, Some(error))
            }
        };
        record(store, job, ok, error.as_deref());
        if let (false, false, Some(group)) = (ok, job.continue_on_failure, job.group.as_deref()) {
            broken.insert(group);
        }
    }
    Ok(())
}

fn record_skipped(store: &LabSlot, job: &Job, reason: &str) {
    store.update_lab_run(|r| {
        if let Some(results) = r["results"].as_array_mut() {
            results.push(json!({ "scenario": job.scenario, "row": job.row, "group": job.group, "ok": false, "skipped": true, "error": reason }));
        }
    });
}

fn write_skipped(out: &Path, reason: &str, at: u64) {
    let run = skipped_report(reason, at as f64);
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
            results.push(json!({ "scenario": job.scenario, "row": job.row, "group": job.group, "ok": ok, "error": error }));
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
    installed: &mut Option<String>,
    signed_in: &mut Option<String>,
) -> Result<bool, JobError> {
    let options = &job.options;
    let app_id = some(&options.app);
    if let (Some(apk), Some(runner)) = (some(&options.apk), runner) {
        if installed.as_deref() != Some(apk) {
            let target = serial.ok_or(JobError::Fatal("choose a device or an emulator to install the app on".into()))?;
            let name = Path::new(apk).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            phase(store, format!("Installing {name}"));
            crate::commands::apks::install_blocking(runner, target, apk).map_err(JobError::Fatal)?;
            *installed = Some(apk.to_string());
            *signed_in = None;
        }
    }
    if let (true, Some(app_id), Some(runner), Some(target)) = (options.clear_data, app_id, runner, serial) {
        phase(store, format!("Clearing {app_id}"));
        let out = runner.run(&["-s", target, "shell", "pm", "clear", app_id]).map_err(|e| JobError::Fatal(e.to_string()))?;
        if !out.stdout.contains("Success") {
            return Err(JobError::Fatal(format!("adb -s {target} shell pm clear {app_id}: {}", out.stdout.trim())));
        }
        *signed_in = None;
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
        wait_for_updates(store, runner, target, app_id, &stats.guard).map_err(JobError::Failed)?;
    }
    if stopped(store) {
        return Ok(false);
    }
    if let Some(setup) = some(&options.setup) {
        if signed_in.as_deref() != app_id.or(Some("")) {
            phase(store, "Signing in".into());
            let out = setup_out(dir, setup, serial);
            let result = argent(store, dir, program, setup, &fixed_vars(&job.vars), &out, serial).map_err(JobError::Fatal)?;
            if stopped(store) {
                return Ok(false);
            }
            if result["ok"] != true {
                return Err(JobError::Failed(format!("sign-in test {setup} failed; its report is in {}", out.display())));
            }
            *signed_in = Some(app_id.unwrap_or("").to_string());
        }
    }
    let catalog = job.scenario.starts_with("catalog/");
    if let Some(stats) = stats {
        if catalog && options.capture {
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
    phase(store, "Running".into());
    let started = now_ms() as f64;
    let result = argent(store, dir, program, &job.test, &vars, &job.out, serial);
    if catalog && !options.capture {
        return result.map(|report| report["ok"] == true).map_err(JobError::Fatal);
    }
    let mut result = result.map_err(JobError::Fatal)?;
    let verification = if let Some(baseline) = &options.baseline {
        phase(store, "Verifying local data".into());
        tauri::async_runtime::block_on(baseline.check(stats.map(|s| &s.guard)))
    } else {
        Ok(())
    };
    let hits = stats.map(|s| s.guard.take_hits()).unwrap_or_default();
    if catalog && !hits.is_empty() {
        result = catalog::blocked_report(result, &hits);
    }
    if let Some(baseline) = &options.baseline {
        baseline.annotate(&mut result, &verification);
    }
    if catalog && (!hits.is_empty() || options.baseline.is_some()) {
        std::fs::write(job.out.join("run.json"), result.to_string()).map_err(|e| JobError::Fatal(e.to_string()))?;
    }
    if catalog && !hits.is_empty() {
        return Err(JobError::Fatal(catalog::BLOCKED.into()));
    }
    verification.map_err(JobError::Fatal)?;
    let requests = bh_agent::lab_data::requests_since(store, started, serial);
    annotate_run(&job.out, &hits, &requests);
    Ok(result["ok"] == true)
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
                    let _ = runner.run(&["-s", serial, "shell", "am", "force-stop", app_id]);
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

fn write_unrun(out: &Path, error: &str, began: u64) {
    let run = unrun_report(error, began as f64, now_ms() as f64);
    if std::fs::create_dir_all(out).is_ok() {
        let _ = std::fs::write(out.join("run.json"), serde_json::to_string_pretty(&run).unwrap_or_default());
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

fn annotate_run(out: &Path, hits: &[String], requests: &[(f64, String)]) {
    let path = out.join("run.json");
    let Ok(mut run) = std::fs::read_to_string(&path).map_err(|_| ()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|_| ())) else {
        return;
    };
    if !hits.is_empty() {
        run["guard"] = json!(hits);
    }
    bh_agent::lab_data::attach_requests(&mut run, requests);
    if let Ok(text) = serde_json::to_string_pretty(&run) {
        let _ = std::fs::write(path, text);
    }
}

fn sync_clock(runner: &Arc<RealRunner>, serial: &str) -> Result<(), String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
    let skew = bh_device::doctor::clock_skew_secs(runner.as_ref(), serial, now.as_secs() as i64);
    if skew.is_some_and(|s| s.abs() > 60) {
        bh_device::doctor::sync_clock(runner.as_ref(), serial, now.as_millis() as i64).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn argent(
    store: &LabSlot,
    dir: &Path,
    program: &[String],
    test: &str,
    vars: &Value,
    out: &Path,
    serial: Option<&str>,
) -> Result<Value, String> {
    let result = bh_agent::lab::run_test(
        dir,
        program,
        test,
        vars,
        out,
        serial,
        &mut |p| {
            let step = p["index"].as_u64().map(|i| i + 1).unwrap_or(0);
            store.update_lab_run(|r| {
                r["step"] = json!(step);
                r["target"] = p["target"].clone();
            });
        },
        &mut |pid| store.update_lab_run(|r| r["pid"] = json!(pid)),
    );
    store.update_lab_run(|r| r["pid"] = Value::Null);
    if stopped(store) {
        return Ok(Value::Null);
    }
    result
}

fn emulator_serial(runner: &Arc<RealRunner>, avd: &str) -> Option<String> {
    let devices = bh_device::AdbScanner::new(runner.as_ref()).list().ok()?;
    devices
        .into_iter()
        .filter(|d| d.is_emulator && d.state == DeviceState::Online)
        .find(|d| super::emu_avd_name(runner, &d.serial).is_some_and(|name| name.eq_ignore_ascii_case(avd)))
        .map(|d| d.serial)
}

fn boot_avd(store: &LabSlot, runner: &Arc<RealRunner>, avd: &str) -> Result<String, String> {
    if emulator_serial(runner, avd).is_none() {
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        bh_device::launch_emulator_detached(&sdk, avd).map_err(|e| e.to_string())?;
    }
    let start = std::time::Instant::now();
    loop {
        if stopped(store) {
            return Err("stopped".into());
        }
        if let Some(serial) = emulator_serial(runner, avd) {
            if bh_device::AdbDevice::new(runner.as_ref(), &serial).boot_completed().unwrap_or(false) {
                return Ok(serial);
            }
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
pub fn lab_create_environment(agent: State<'_, AgentState>, name: String, app: String) -> Result<String, String> {
    bh_agent::lab_env::create(&lab_dir(&agent.store)?, &name, &app)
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
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    environment: String,
    serial: Option<String>,
) -> Result<Vec<Value>, String> {
    let dir = lab_dir(&agent.store)?;
    let env = bh_agent::lab_env::load(&dir, &environment)?;
    let runner = state.get_runner().await.ok();
    let lab = agent.store.lab().unwrap_or(Value::Null);
    let loaded: Vec<String> = state.routes.read().unwrap_or_else(|e| e.into_inner()).routes.iter().map(|r| r.id.clone()).collect();
    let mut checks = tauri::async_runtime::spawn_blocking(move || readiness(&dir, &env, &lab, runner, serial)).await.map_err(|e| e.to_string())?;
    let wanted: Vec<String> = bh_agent::lab_env::load(&lab_dir(&agent.store)?, &environment)?["routes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    if !wanted.is_empty() {
        let missing: Vec<&str> = wanted.iter().filter(|id| !loaded.contains(id)).map(String::as_str).collect();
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
        (None, None, _) => check("device", "Device", false, "Pick a device in the top bar or set an emulator for this environment".into()),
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

    fn suite_dir(name: &str, config: &str) -> PathBuf {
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

    fn job_for(scenario: &str, options: RunOptions) -> Job {
        Job { scenario: scenario.into(), row: "r".into(), test: "t".into(), vars: Value::Null, out: PathBuf::new(), options, group: None, continue_on_failure: false }
    }

    #[test]
    fn capture_guard_and_routes_no_longer_make_a_run_exclusive() {
        let guard = GuardOptions { allow_writes: false, requests: vec![GuardRequest { method: "POST".into(), path: "/x".into(), host: None }] };
        let base = RunOptions { capture: true, wait_updates: true, routes: vec!["r".into()], guard, ..Default::default() };
        let jobs = vec![job_for(".argent/e2e/a.yaml", base.clone())];
        assert!(!is_exclusive(&base, &jobs));
        assert!(is_exclusive(&base, &[job_for("catalog/x.toml", base.clone())]));
    }

    #[test]
    fn setup_reports_are_kept_per_device() {
        let dir = Path::new("/lab");
        let a = setup_out(dir, ".argent/e2e/login.yaml", Some("emulator-5554"));
        let b = setup_out(dir, ".argent/e2e/login.yaml", Some("192.168.1.5:5555"));
        assert_ne!(a, b);
        assert!(a.ends_with("emulator-5554") && b.ends_with("192_168_1_5_5555"));
        assert_eq!(setup_out(dir, ".argent/e2e/login.yaml", None), bh_agent::lab::test_run_dir(dir, ".argent/e2e/login.yaml"));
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
        write_unrun(&out, "binary_range (CodePush): no captured response", 1000);
        let run: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(out.join("run.json")).unwrap()).unwrap();
        assert_eq!(run["ok"], false);
        assert_eq!(run["steps"][0]["status"], "error");
        assert_eq!(run["steps"][0]["reason"], "binary_range (CodePush): no captured response");
        let _ = std::fs::remove_dir_all(&out);
    }
}
