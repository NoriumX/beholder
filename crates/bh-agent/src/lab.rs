use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};
use toml_edit::{ArrayOfTables, DocumentMut, InlineTable, Item, Table, value};

pub mod baseline;

const E2E: &str = ".argent/e2e/";

fn tests_under(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            tests_under(root, &path, out);
        } else if path.extension().is_some_and(|ext| ext == "yaml") && path.file_name().is_some_and(|name| name != "suite.config.yaml" && name != "suite.config.yml") {
            out.push(path.strip_prefix(root).unwrap_or(&path).display().to_string());
        }
    }
}

fn safe(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') && !name.contains("..")
}

fn matrix_path(dir: &Path, file: &str) -> Result<(String, PathBuf), String> {
    let name = file.strip_prefix("matrices/").unwrap_or(file);
    let name = name.strip_suffix(".toml").unwrap_or(name);
    if !safe(name) {
        return Err(format!("invalid matrix name: {file}"));
    }
    let rel = format!("matrices/{name}.toml");
    let path = dir.join(&rel);
    Ok((rel, path))
}

fn test_path(dir: &Path, test: &str) -> Result<PathBuf, String> {
    let inner = test.strip_prefix(E2E).and_then(|t| t.strip_suffix(".yaml")).ok_or(format!("invalid test path: {test}"))?;
    if !inner.split('/').all(safe) {
        return Err(format!("invalid test path: {test}"));
    }
    if !Path::new(test).components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("invalid test path: {test}"));
    }
    Ok(dir.join(test))
}

fn row_dir(dir: &Path, matrix_file: &str, row: &str) -> PathBuf {
    let stem = Path::new(matrix_file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    dir.join("runs").join(stem).join(row)
}

pub fn test_run_dir(dir: &Path, test: &str) -> PathBuf {
    let slug = test.trim_start_matches(E2E).trim_end_matches(".yaml").replace('/', "__");
    dir.join("runs").join("_tests").join(slug)
}

const NO_NAME: &str = "-";

fn stem(file: &str) -> &str {
    match file.rsplit('/').next().unwrap_or(file).trim_end_matches(".toml") {
        "" => NO_NAME,
        name => name,
    }
}

pub fn column_out(dir: &Path, out: &Path, environment: &str, profile: &str) -> PathBuf {
    let runs = dir.join("runs");
    let rest = out.strip_prefix(&runs).unwrap_or(out);
    runs.join("_on").join(stem(environment)).join(stem(profile)).join(rest)
}

fn columns(dir: &Path) -> Vec<(String, String)> {
    let inside = |path: &Path| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(path)
            .map(|entries| entries.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        names.sort();
        names
    };
    let on = dir.join("runs").join("_on");
    inside(&on).into_iter().flat_map(|env| inside(&on.join(&env)).into_iter().map(move |profile| (env.clone(), profile)).collect::<Vec<_>>()).collect()
}

fn reviewed(dir: &Path, out: &Path, revision: Option<&str>) -> Value {
    let mut run = baseline::review(last_run(out), revision);
    if setup_changed(dir, &run) {
        run["revisionMatches"] = json!(false);
    }
    run
}

fn attach_results(dir: &Path, item: &mut Value, out: &Path, columns: &[(String, String)], revision: Option<&str>) {
    let file = |kind: &str, name: &str| if name == NO_NAME { String::new() } else { format!("{kind}/{name}.toml") };
    let started = |result: &Value| result["last"]["startedAt"].as_f64().unwrap_or_default();
    let mut results: Vec<Value> = columns
        .iter()
        .map(|(env, profile)| json!({ "environment": file("environments", env), "profile": file("profiles", profile), "last": reviewed(dir, &column_out(dir, out, env, profile), revision) }))
        .filter(|result| !result["last"].is_null())
        .collect();
    let own = reviewed(dir, out, revision);
    if !own.is_null() {
        let environment = [&own["runContext"], &own["runContexts"][0]["runContext"]].into_iter().find_map(|c| c["environment"].as_str()).unwrap_or_default();
        let own = json!({ "environment": environment, "profile": "", "last": own });
        match results.iter_mut().find(|r| r["environment"] == own["environment"] && r["profile"] == "") {
            Some(result) if started(result) < started(&own) => *result = own,
            Some(_) => {}
            None => results.push(own),
        }
    }
    item["last"] = results.iter().max_by(|a, b| started(a).total_cmp(&started(b))).map_or(Value::Null, |r| r["last"].clone());
    if !results.is_empty() {
        item["results"] = json!(results);
    }
}

fn last_run(out: &Path) -> Value {
    std::fs::read_to_string(out.join("run.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null)
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupOf {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_revision: Option<String>,
}

impl SetupOf {
    pub fn new(dir: &Path, environment: Option<&str>, profile: Option<&str>) -> Self {
        let file = |kind: &str, name: Option<&str>| name.filter(|n| !n.is_empty()).map(|n| format!("{kind}/{}.toml", stem(n)));
        let (environment, profile) = (file("environments", environment), file("profiles", profile));
        let setup_revision = environment.as_deref().map(|env| setup_revision(dir, env, profile.as_deref().unwrap_or_default()));
        Self { environment, profile, setup_revision }
    }
}

fn without_name(text: &str) -> String {
    let mut top = true;
    text.split_inclusive('\n')
        .filter(|line| {
            top &= !line.starts_with('[');
            !top || line.split_once('=').is_none_or(|(key, _)| key.trim() != "name")
        })
        .collect()
}

fn setup_revision(dir: &Path, environment: &str, profile: &str) -> String {
    let text = |file: &str| if file.is_empty() { String::new() } else { without_name(&std::fs::read_to_string(dir.join(file)).unwrap_or_default()) };
    baseline::revision(&format!("{}\0{}", text(environment), text(profile)))
}

fn setup_changed(dir: &Path, run: &Value) -> bool {
    let file = |context: &Value, key: &str| context[key].as_str().unwrap_or_default().to_string();
    let before = |context: &Value| context["setupRevision"].as_str()
        .is_some_and(|r| r != setup_revision(dir, &file(context, "environment"), &file(context, "profile")));
    before(&run["runContext"]) || run["runContexts"].as_array().into_iter().flatten().any(|c| before(&c["runContext"]))
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunContext {
    #[serde(flatten)]
    pub setup: SetupOf,
    #[serde(skip)]
    pub app: Option<String>,
    pub test_revision: Option<String>,
    pub apk: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_start: Option<&'static str>,
    pub active_bundle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_after_launch: Option<String>,
    pub fixture: Option<String>,
    pub layout: Value,
    pub driver: Value,
}

impl RunContext {
    pub fn new(dir: &Path, test: &str) -> Self {
        let source = Path::new(test).components().all(|part| matches!(part, Component::Normal(_)))
            .then(|| std::fs::read_to_string(dir.join(test)).ok()).flatten();
        Self {
            setup: SetupOf::default(),
            app: source.as_deref().and_then(|text| test_info(text)["app"].as_str().map(str::to_owned)),
            test_revision: source.as_deref().map(baseline::revision),
            apk: None,
            app_start: None,
            active_bundle: None,
            bundle_after_launch: None,
            fixture: None,
            layout: Value::Null,
            driver: json!({ "name": "argent", "version": null }),
        }
    }
}

pub fn merge_runs(out: &Path, tests: &[(&str, &Path)]) -> Result<(), String> {
    let runs: Vec<(&str, Value)> = tests.iter().map(|(test, dir)| (*test, last_run(dir))).filter(|(_, run)| !run.is_null()).collect();
    let (Some((_, first)), Some((_, last))) = (runs.first(), runs.last()) else { return Ok(()) };
    let number = |run: &Value, key: &str| run[key].as_f64().unwrap_or_default();
    let mut steps = Vec::new();
    for (test, run) in &runs {
        for step in run["steps"].as_array().into_iter().flatten() {
            let mut step = step.clone();
            step["index"] = json!(steps.len());
            step["test"] = json!(test);
            steps.push(step);
        }
    }
    let mut merged = json!({
        "ok": runs.len() == tests.len() && runs.iter().all(|(_, run)| run["ok"] == true),
        "startedAt": first["startedAt"],
        "durationMs": number(last, "startedAt") + number(last, "durationMs") - number(first, "startedAt"),
        "steps": steps,
    });
    if runs.iter().any(|(_, run)| !run["runContext"].is_null()) {
        merged["runContexts"] = runs.iter().map(|(test, run)| json!({ "test": test, "runContext": run["runContext"] })).collect();
    }
    for key in ["passed", "failed", "errored", "skipped"] {
        merged[key] = json!(runs.iter().filter_map(|(_, run)| run[key].as_u64()).sum::<u64>());
    }
    for key in ["device", "vars", "evidence"] {
        if let Some((_, run)) = runs.iter().find(|(_, run)| !run[key].is_null()) {
            merged[key] = run[key].clone();
        }
    }
    if let Some((_, run)) = runs.iter().find(|(_, run)| run["ok"] != true).filter(|(_, run)| run["signIn"].is_string()) {
        merged["signIn"] = run["signIn"].clone();
    }
    let guard: Vec<&Value> = runs.iter().filter_map(|(_, run)| run["guard"].as_array()).flatten().collect();
    if !guard.is_empty() {
        merged["guard"] = json!(guard);
    }
    baseline::diagnose(&mut merged);
    let text = serde_json::to_string_pretty(&merged).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(out).and_then(|_| std::fs::write(out.join("run.json"), text)).map_err(|e| e.to_string())
}

pub fn log_run(dir: &Path, entry: &Value) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir.join("runs"))?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("runs").join("history.jsonl"))?;
    file.write_all(format!("{entry}\n").as_bytes())
}

pub fn stop(pid: u32) {
    let group = format!("-{pid}");
    let _ = std::process::Command::new("kill").args(["-TERM", &group]).status();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        let _ = std::process::Command::new("kill").args(["-KILL", &group]).status();
    });
}

pub fn matrix_row(dir: &Path, matrix_file: &str, row: &str) -> Result<(String, Value, PathBuf), String> {
    if !safe(row) {
        return Err(format!("invalid row name: {row}"));
    }
    let (rel, path) = matrix_path(dir, matrix_file)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
    let matrix: Value = toml::from_str(&text).map_err(|e| format!("{rel}: {e}"))?;
    let test = matrix["test"].as_str().ok_or(format!("{rel} has no test"))?.to_string();
    let vars = matrix["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["name"] == row))
        .ok_or(format!("{rel} has no row {row}"))?["vars"]
        .clone();
    Ok((test, vars, row_dir(dir, &rel, row)))
}

#[allow(clippy::too_many_arguments)]
pub fn run_test(
    dir: &Path,
    program: &[String],
    test: &str,
    vars: &Value,
    out: &Path,
    serial: Option<&str>,
    context: &RunContext,
    progress: &mut dyn FnMut(&Value),
    on_spawn: &mut dyn FnMut(u32),
) -> Result<Value, String> {
    run_watched(dir, program, test, vars, out, serial, context, progress, on_spawn, None)
}

#[allow(clippy::too_many_arguments)]
pub fn run_watched(
    dir: &Path,
    program: &[String],
    test: &str,
    vars: &Value,
    out: &Path,
    serial: Option<&str>,
    context: &RunContext,
    progress: &mut dyn FnMut(&Value),
    on_spawn: &mut dyn FnMut(u32),
    mut watch: Option<&mut dyn FnMut() -> Option<String>>,
) -> Result<Value, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let (bin, base) = program.split_first().ok_or("no argent program")?;
    let mut command = std::process::Command::new(bin);
    command.args(base).args(["e2e", "run", test, "--json-stream", "--output"]).arg(out).current_dir(dir);
    if let Some(serial) = serial {
        command.args(["--device", serial]);
    }
    for (name, value) in vars.as_object().into_iter().flatten() {
        let value = value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string());
        command.arg("--var").arg(format!("{name}={value}"));
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let began = now();
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start argent: {e}"))?;
    on_spawn(child.id());
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stderr) = stderr {
            let _ = std::io::Read::read_to_string(&mut stderr, &mut text);
        }
        text
    });
    let mut result = None;
    if let Some(stdout) = child.stdout.take() {
        use std::sync::mpsc::{sync_channel, RecvTimeoutError};
        let (tx, rx) = sync_channel(32);
        std::thread::spawn(move || {
            for line in std::io::BufRead::lines(std::io::BufReader::new(stdout)).map_while(Result::ok) {
                let Some(start) = line.find('{') else { continue };
                let Ok(event) = serde_json::from_str::<Value>(line[start..].trim()) else { continue };
                if tx.send(event).is_err() { break; }
            }
        });
        let mut steps = Vec::<Value>::new();
        loop {
            let event = match rx.recv_timeout(std::time::Duration::from_millis(150)) {
                Ok(event) => event,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    if result.is_some() { continue; }
                    let Some(reason) = watch.as_mut().and_then(|poll| poll()) else { continue };
                    if child.try_wait().ok().flatten().is_some() { continue; }
                    let ended = now();
                    let at = steps.last().and_then(|s| Some(s["startedAt"].as_u64()? + s["durationMs"].as_u64()?))
                        .unwrap_or(began).min(ended);
                    let failure = json!({"index":steps.len(),"kind":"network","status":"fail","reason":reason,
                        "startedAt":at,"durationMs":ended-at,"target":"Response check"});
                    let _ = child.kill();
                    progress(&failure);
                    steps.push(failure);
                    result = Some(json!({"ok":false,"device":serial,"startedAt":began,"durationMs":ended.saturating_sub(began),
                        "passed":steps.iter().filter(|s|s["status"]=="pass").count(),"failed":1,"errored":0,"skipped":0,"steps":steps}));
                    break;
                }
            };
            match event["event"].as_str() {
                Some("progress") => {
                    let step = &event["data"];
                    if watch.is_some() && step["status"] == "pass" { steps.push(step.clone()); }
                    progress(step);
                }
                Some("result") => result = Some(event["data"].clone()),
                _ => {}
            }
        }
    }
    let _ = child.wait();
    let errors = errors.join().unwrap_or_default();
    let mut result = result.ok_or_else(|| {
        let tail: Vec<&str> = errors.lines().rev().take(5).collect();
        format!("argent gave no result: {}", tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
    })?;
    result["vars"] = vars.clone();
    result["runContext"] = json!(context);
    baseline::diagnose(&mut result);
    let json = serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?;
    std::fs::write(out.join("run.json"), json).map_err(|e| e.to_string())?;
    Ok(result)
}

pub fn run_row(
    dir: &Path,
    program: &[String],
    matrix_file: &str,
    row: &str,
    serial: Option<&str>,
    mut progress: impl FnMut(&Value),
) -> Result<Value, String> {
    let (test, vars, out) = matrix_row(dir, matrix_file, row)?;
    run_test(dir, program, &test, &vars, &out, serial, &RunContext::new(dir, &test), &mut progress, &mut |_| {})
}

fn unquote(value: &str) -> String {
    if value.trim().starts_with('"') {
        if let Ok(decoded) = serde_json::from_str::<String>(value.trim()) {
            return decoded;
        }
    }
    value.trim().trim_matches('"').trim_matches('\'').to_string()
}

pub fn test_info(text: &str) -> Value {
    let mut vars: Vec<(String, String, bool)> = Vec::new();
    let mut add = |name: &str, default: String, secret: bool| {
        if !vars.iter().any(|(n, _, _)| n == name) {
            vars.push((name.to_string(), default, secret));
        }
    };
    let mut in_vars = false;
    let mut app = None;
    for line in text.lines() {
        if line == "vars:" {
            in_vars = true;
            continue;
        }
        if in_vars {
            match line.strip_prefix("  ").and_then(|l| l.split_once(':')) {
                Some((name, value)) if !name.starts_with(' ') && !name.trim().is_empty() => {
                    let value = unquote(value);
                    let secret = value.starts_with("{{secret:");
                    add(name.trim(), if secret { String::new() } else { value }, secret);
                    continue;
                }
                _ if line.starts_with(' ') || line.is_empty() => continue,
                _ => in_vars = false,
            }
        }
        if app.is_none() {
            if let Some(rest) = line.trim_start().strip_prefix("- launch:") {
                let pkg = unquote(rest);
                if valid_package(&pkg) {
                    app = Some(pkg);
                }
            }
        }
    }
    let mut rest = text;
    while let Some(at) = rest.find("{{var:") {
        rest = &rest[at + 6..];
        let end = rest.find("}}").unwrap_or(rest.len());
        let inner = &rest[..end];
        let (name, default) = inner.split_once("??").map(|(n, d)| (n.trim(), unquote(d))).unwrap_or((inner.trim(), String::new()));
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            add(name, default, false);
        }
    }
    let steps = text
        .split_once("\nsteps:")
        .or_else(|| text.strip_prefix("steps:").map(|rest| ("", rest)))
        .map_or(0, |(_, rest)| rest.lines().take_while(|l| l.is_empty() || l.starts_with(' ') || l.starts_with('-') || l.trim() == "[]").filter(|l| l.trim_start().starts_with("- ")).filter(|l| l.len() - l.trim_start().len() <= 2).count());
    json!({
        "vars": vars.into_iter().map(|(name, default, secret)| json!({ "name": name, "default": default, "secret": secret })).collect::<Vec<_>>(),
        "app": app,
        "steps": steps,
    })
}

fn execution_prerequisite(text: &str) -> Option<String> {
    let mut lines = text.lines();
    let first = lines.find_map(|line| line.strip_prefix("executionPrerequisite:"))?.trim();
    let mut parts = Vec::new();
    if !matches!(first, ">" | ">-" | "|" | "|-" | "") {
        parts.push(first);
    }
    parts.extend(lines.take_while(|line| line.starts_with(' ') || line.is_empty()).map(str::trim).filter(|s| !s.is_empty() && !s.starts_with('#')));
    let value = unquote(&parts.join(" "));
    (!value.is_empty() && !value.contains("{{secret:")).then_some(value)
}

pub fn read(dir: &Path) -> Value {
    let mut paths = Vec::new();
    tests_under(dir, &dir.join(".argent").join("e2e"), &mut paths);
    let columns = columns(dir);
    let tests: Vec<Value> = paths
        .iter()
        .map(|path| {
            let source = std::fs::read_to_string(dir.join(path)).ok();
            let revision = source.as_deref().map(baseline::revision);
            let text = source.unwrap_or_default();
            let info = test_info(&text);
            let mut test = json!({
                "path": path, "revision": revision, "vars": info["vars"], "app": info["app"],
                "steps": info["steps"], "values": test_values(&text), "plan": test_plan(&text),
                "prerequisite": execution_prerequisite(&text),
            });
            attach_results(dir, &mut test, &test_run_dir(dir, path), &columns, revision.as_deref());
            test
        })
        .collect();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("matrices"))
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    files.retain(|path| path.extension().is_some_and(|ext| ext == "toml"));
    files.sort();
    let mut matrices = Vec::new();
    let mut problems = Vec::new();
    for path in files {
        let name = path.strip_prefix(dir).unwrap_or(&path).display().to_string();
        let parsed = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| toml::from_str::<Value>(&text).map_err(|e| e.to_string()));
        match parsed {
            Ok(mut matrix) => {
                let revision = tests.iter().find(|item| item["path"] == matrix["test"]).and_then(|item| item["revision"].as_str());
                if let Some(rows) = matrix["rows"].as_array_mut() {
                    for row in rows {
                        let out = row_dir(dir, &name, row["name"].as_str().unwrap_or_default());
                        attach_results(dir, row, &out, &columns, revision);
                    }
                }
                if matrix.get("run").is_some() {
                    problems.push(json!({ "file": name, "error": "[run] settings are no longer read; set them in an environment" }));
                }
                matrix["file"] = Value::from(name);
                matrices.push(matrix);
            }
            Err(error) => problems.push(json!({ "file": name, "error": error })),
        }
    }
    let (mut environments, env_problems) = crate::lab_env::list(dir);
    problems.extend(env_problems);
    for env in &mut environments {
        env["secretsNeeded"] = json!(crate::lab_env::secrets_needed(dir, env, &[]));
    }
    let (suites, suite_problems) = crate::lab_suite::list(dir);
    problems.extend(suite_problems);
    let (profiles, profile_problems) = crate::lab_plan::list(dir, crate::lab_plan::PROFILES);
    problems.extend(profile_problems);
    let (plans, plan_problems) = crate::lab_plan::list(dir, crate::lab_plan::PLANS);
    problems.extend(plan_problems);
    let (catalog, catalog_problems) = crate::lab_catalog::list(dir);
    problems.extend(catalog_problems);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    json!({
        "dir": dir.display().to_string(),
        "tests": tests,
        "matrices": matrices,
        "environments": environments,
        "suites": suites,
        "profiles": profiles,
        "plans": plans,
        "catalog": catalog,
        "secretsSet": crate::lab_env::secrets_set(dir, home.as_deref()),
        "problems": problems,
    })
}

fn run_summary(last: &Value) -> Value {
    if last.is_null() {
        return Value::Null;
    }
    let failures: Vec<Value> = last["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|step| step["status"] == "fail" || step["status"] == "error")
        .map(|step| {
            let mut failure = json!({
                "index": step["index"],
                "kind": step["kind"],
                "target": step["target"],
                "reason": step["reason"],
                "shutdown": step["shutdown"].as_bool().unwrap_or(false),
                "screen": step["artifacts"]["screen"],
            });
            if !step["test"].is_null() {
                failure["test"] = step["test"].clone();
            }
            failure
        })
        .collect();
    let mut summary = json!({ "failures": failures });
    for key in ["ok", "passed", "failed", "skipped", "errored", "shutdownFailed", "durationMs", "startedAt", "device", "vars", "runContext", "runContexts", "failureClass", "revisionMatches", "signIn"] {
        if !last[key].is_null() {
            summary[key] = last[key].clone();
        }
    }
    summary
}

fn summarize_item(item: &mut Value) {
    item["last"] = run_summary(&item["last"]);
    for result in item.get_mut("results").and_then(Value::as_array_mut).into_iter().flatten() {
        result["last"] = run_summary(&result["last"]);
    }
}

pub fn summarize(lab: &mut Value) {
    for module in lab.get_mut("catalog").and_then(Value::as_array_mut).into_iter().flatten() {
        for scenario in module["scenarios"].as_array_mut().into_iter().flatten() {
            scenario["last"] = run_summary(&scenario["last"]);
        }
    }
    for test in lab["tests"].as_array_mut().into_iter().flatten() {
        summarize_item(test);
    }
    for matrix in lab["matrices"].as_array_mut().into_iter().flatten() {
        for row in matrix["rows"].as_array_mut().into_iter().flatten() {
            summarize_item(row);
        }
    }
}

pub fn run_detail(lab: &Value, matrix: Option<&str>, row: Option<&str>, test: Option<&str>) -> Result<Value, String> {
    if let Some(test) = test {
        return lab["tests"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["path"] == test)
            .map(|t| t["last"].clone())
            .ok_or(format!("no test {test} in the lab"));
    }
    let row = row.ok_or("pass row or test")?;
    let found: Vec<&Value> = lab["matrices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| matrix.is_none_or(|f| m["file"] == f || m["file"] == format!("matrices/{f}") || m["file"] == format!("matrices/{f}.toml")))
        .flat_map(|m| m["rows"].as_array().into_iter().flatten())
        .filter(|r| r["name"] == row)
        .collect();
    match found.as_slice() {
        [one] => Ok(one["last"].clone()),
        [] => Err(format!("no row {row} in the lab")),
        _ => Err(format!("row {row} is in more than one matrix, pass matrix")),
    }
}

fn edit_matrix(dir: &Path, file: &str, change: impl FnOnce(&mut DocumentMut) -> Result<(), String>) -> Result<(), String> {
    let (rel, path) = matrix_path(dir, file)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("{rel}: {e}"))?;
    change(&mut doc)?;
    std::fs::write(&path, doc.to_string()).map_err(|e| format!("{rel}: {e}"))
}

pub fn create_matrix(dir: &Path, name: &str, test: &str) -> Result<String, String> {
    let (rel, path) = matrix_path(dir, name)?;
    test_path(dir, test)?;
    if path.exists() {
        return Err(format!("{rel} already exists"));
    }
    std::fs::create_dir_all(dir.join("matrices")).map_err(|e| e.to_string())?;
    let mut doc = DocumentMut::new();
    doc["test"] = value(test);
    let mut row = Table::new();
    row["name"] = value("default");
    let mut rows = ArrayOfTables::new();
    rows.push(row);
    doc["rows"] = Item::ArrayOfTables(rows);
    std::fs::write(&path, doc.to_string()).map_err(|e| format!("{rel}: {e}"))?;
    Ok(rel)
}

pub fn delete_matrix(dir: &Path, file: &str) -> Result<(), String> {
    let (rel, path) = matrix_path(dir, file)?;
    std::fs::remove_file(path).map_err(|e| format!("{rel}: {e}"))
}

pub fn set_rows(dir: &Path, file: &str, rows: &[Value]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    let mut tables = ArrayOfTables::new();
    for row in rows {
        let name = row["name"].as_str().unwrap_or_default();
        if !safe(name) {
            return Err(format!("invalid row name: {name:?}"));
        }
        if !seen.insert(name) {
            return Err(format!("duplicate row name: {name}"));
        }
        let mut table = Table::new();
        table["name"] = value(name);
        let mut vars = InlineTable::new();
        for (key, val) in row["vars"].as_object().into_iter().flatten() {
            match val.as_object() {
                Some(rule) => {
                    let mut inline = InlineTable::new();
                    for (k, v) in rule {
                        inline.insert(k, v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()).into());
                    }
                    vars.insert(key, inline.into());
                }
                None => {
                    vars.insert(key, val.as_str().map(str::to_owned).unwrap_or_else(|| val.to_string()).into());
                }
            }
        }
        if !vars.is_empty() {
            table["vars"] = value(vars);
        }
        tables.push(table);
    }
    edit_matrix(dir, file, |doc| {
        doc["rows"] = Item::ArrayOfTables(tables);
        Ok(())
    })
}


fn valid_package(app: &str) -> bool {
    !app.is_empty() && app.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

pub fn create_test(dir: &Path, name: &str, app: Option<&str>) -> Result<String, String> {
    let body = match app.filter(|a| !a.is_empty()) {
        Some(app) if valid_package(app) => format!("version: 2\nsteps:\n  - launch: {app}\n"),
        Some(app) => return Err(format!("invalid package name: {app}")),
        None => "version: 2\nsteps: []\n".to_string(),
    };
    write_test(dir, name, &body)
}

fn write_test(dir: &Path, name: &str, body: &str) -> Result<String, String> {
    use std::io::Write;
    let rel = format!("{E2E}{}.yaml", name.trim_matches('/').trim_end_matches(".yaml"));
    let path = test_path(dir, &rel)?;
    if path.file_name().is_some_and(|n| n == "suite.config.yaml") {
        return Err("suite.config.yaml is reserved for suites".into());
    }
    std::fs::create_dir_all(path.parent().unwrap_or(dir)).map_err(|e| e.to_string())?;
    let mut file = std::fs::File::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("{rel} already exists"),
        _ => format!("{rel}: {e}"),
    })?;
    file.write_all(body.as_bytes()).map_err(|e| format!("{rel}: {e}"))?;
    Ok(rel)
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
pub enum TapTarget {
    Id(String),
    Text { text: String },
}

#[derive(serde::Deserialize)]
pub struct Checkpoint {
    pub visible: String,
    pub tap: Option<TapTarget>,
    pub equals: Option<String>,
}

pub(crate) fn fixed_value(value: &str) -> Result<String, String> {
    if value.trim().is_empty() || value.contains("{{") || value.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
        return Err("Use a nonempty single line without template expressions".into());
    }
    Ok(quoted(value))
}

pub fn create_map_test(dir: &Path, name: &str, app: &str, path: &[Checkpoint]) -> Result<String, String> {
    valid_app(app)?;
    if !app.contains('.') || !app.split('.').all(|part| part.starts_with(|c: char| c.is_ascii_alphabetic())) {
        return Err("Enter the Android app package".into());
    }
    if path.is_empty() || path.last().is_some_and(|step| step.tap.is_some()) {
        return Err("End the path with a visible element check".into());
    }
    let mut body = format!("version: 2\nsteps:\n  - launch: {app}\n");
    for step in path {
        let id = fixed_value(&step.visible)?;
        body.push_str(&format!("  - await: {{ visible: {{ id: {id} }} }}\n  - await: {{ idle: true }}\n"));
        if let Some(expected) = &step.equals {
            let expected = fixed_value(expected)?;
            body.push_str(&format!("  - assert: {{ text: {{ in: {{ id: {id} }}, equals: {expected} }} }}\n"));
        }
        if let Some(tap) = &step.tap {
            let (key, value) = match tap {
                TapTarget::Id(id) => ("id", id),
                TapTarget::Text { text } => ("text", text),
            };
            body.push_str(&format!("  - tap: {{ {key}: {} }}\n", fixed_value(value)?));
        }
    }
    write_test(dir, name, &body)
}

pub fn delete_test(dir: &Path, test: &str) -> Result<(), String> {
    let path = test_path(dir, test)?;
    let users: Vec<String> = read(dir)["matrices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["test"] == test)
        .filter_map(|m| m["file"].as_str().map(str::to_owned))
        .collect();
    if !users.is_empty() {
        return Err(format!("{test} is used by {}", users.join(", ")));
    }
    std::fs::remove_file(path).map_err(|e| format!("{test}: {e}"))
}

fn literal_spans(text: &str) -> Vec<(usize, usize, String, bool)> {
    let mut spans = Vec::new();
    let mut offset = 0;
    let mut in_steps = false;
    let mut typing = false;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let trimmed = line.trim_start();
        if !line.starts_with(' ') && !line.starts_with('-') && !trimmed.is_empty() {
            in_steps = trimmed.starts_with("steps:");
            continue;
        }
        if !in_steps || trimmed.starts_with('#') {
            continue;
        }
        if let Some(step) = trimmed.strip_prefix("- ") {
            typing = step.trim_start().starts_with("type:");
        }
        let mut from = 0;
        while let Some((at, key)) = ["text:", "equals:"].iter().filter_map(|k| line[from..].find(k).map(|f| (from + f, k.len()))).min() {
            from = at + key;
            if at > 0 && !matches!(line.as_bytes()[at - 1], b' ' | b'{' | b'\t') {
                continue;
            }
            let rest = &line[from..];
            let begin = from + rest.len() - rest.trim_start_matches(' ').len();
            let rest = &line[begin..];
            let len = match rest.chars().next() {
                Some('{' | '[') => continue,
                Some('"') => {
                    let mut values = serde_json::Deserializer::from_str(rest).into_iter::<String>();
                    if !matches!(values.next(), Some(Ok(_))) {
                        continue;
                    }
                    values.byte_offset()
                }
                Some('\'') => rest[1..].find('\'').map_or(rest.len(), |end| end + 2),
                _ => rest.find([',', '}', '\n']).unwrap_or(rest.len()),
            };
            from = begin + len;
            let raw = rest[..len].trim_end();
            let literal = unquote(raw);
            if !literal.is_empty() && !literal.contains("{{") {
                spans.push((start + begin, start + begin + raw.len(), literal, typing));
            }
        }
    }
    spans
}

const DIRECTIVES: [&str; 19] = [
    "launch", "tap", "long-press", "swipe", "type", "scroll-to", "pinch", "rotate", "fold", "system-settings", "await", "assert", "wait", "snapshot", "run", "script", "when", "echo",
    "tool",
];

struct StepLine<'a> {
    start: usize,
    kind: &'a str,
}

fn step_lines(text: &str) -> (Vec<StepLine<'_>>, usize) {
    let mut steps = Vec::new();
    let mut offset = 0;
    let mut in_steps = false;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let trimmed = line.trim_start();
        if !line.starts_with(' ') && !line.starts_with('-') && !trimmed.is_empty() && !trimmed.starts_with('#') {
            if in_steps {
                return (steps, start);
            }
            in_steps = trimmed.starts_with("steps:");
            continue;
        }
        let kind = trimmed.strip_prefix("- ").and_then(|step| step.split_once(':')).map(|(kind, _)| kind.trim());
        if let Some(kind) = kind.filter(|k| in_steps && DIRECTIVES.contains(k)) {
            steps.push(StepLine { start, kind });
        }
    }
    (steps, offset)
}

fn plan_id(line: &str) -> Option<String> {
    let (_, rest) = line.split_once("{ id: ")?;
    let id = if rest.starts_with('"') {
        serde_json::Deserializer::from_str(rest).into_iter::<String>().next()?.ok()?
    } else if let Some(quoted) = rest.strip_prefix('\'') {
        quoted.split_once('\'')?.0.to_string()
    } else {
        rest.split([',', '}']).next()?.trim().to_string()
    };
    (!id.is_empty() && !id.contains("{{") && !id.starts_with(['{', '['])).then_some(id)
}

fn test_plan(text: &str) -> Vec<Value> {
    let (steps, _) = step_lines(text);
    steps.into_iter().map(|step| {
        let line = text[step.start..].lines().next().unwrap_or_default().trim();
        let kind = match line {
            "- await: { idle: true }" => "idle",
            s if s.starts_with("- await: { visible:") => "visible",
            s if s.starts_with("- assert: { text:") => "text",
            _ => step.kind,
        };
        json!({ "kind": kind, "id": plan_id(line) })
    }).collect()
}

fn role(kind: &str) -> &'static str {
    match kind {
        "type" => "typed",
        "tap" | "long-press" | "scroll-to" | "swipe" | "pinch" | "rotate" => "picked",
        "await" | "assert" | "when" => "checked",
        _ => "passed",
    }
}

fn may_change(literal: &str) -> bool {
    literal.chars().any(|c| c.is_ascii_digit()) && literal.chars().filter(|c| c.is_alphabetic()).count() <= 3
}

type ValueUse<'a> = (String, &'a str, String, Vec<(usize, &'a str)>);

pub fn test_values(text: &str) -> Vec<Value> {
    let (steps, end) = step_lines(text);
    let mut values: Vec<ValueUse> = test_info(text)["vars"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| {
            let kind = if v["secret"] == true { "secret" } else { "var" };
            (v["name"].as_str().unwrap_or_default().to_string(), kind, v["default"].as_str().unwrap_or_default().to_string(), Vec::new())
        })
        .collect();
    let mut add = |at: usize, name: &str, kind: &'static str| {
        let Some(step) = steps.iter().rposition(|s| s.start <= at) else { return };
        let found = values.iter().position(|(n, k, _, _)| n == name && (*k == kind || (kind == "var" && *k == "secret")));
        let index = found.unwrap_or_else(|| {
            values.push((name.to_string(), kind, String::new(), Vec::new()));
            values.len() - 1
        });
        let usage = (step, role(steps[step].kind));
        if !values[index].3.contains(&usage) {
            values[index].3.push(usage);
        }
    };
    let mut offset = 0;
    for line in text[..end].split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if line.trim_start().starts_with('#') {
            continue;
        }
        for (open, kind) in [("{{var:", "var"), ("{{secret:", "secret"), ("{{output:", "output")] {
            for (at, _) in line.match_indices(open) {
                let inner = &line[at + open.len()..];
                let name = inner[..inner.find("}}").unwrap_or(inner.len())].split("??").next().unwrap_or_default().trim();
                if !name.is_empty() {
                    add(start + at, name, kind);
                }
            }
        }
    }
    for (begin, _, literal, _) in literal_spans(text) {
        if begin < end {
            add(begin, &literal, "text");
        }
    }
    values
        .into_iter()
        .map(|(name, kind, default, uses)| {
            let moving = kind == "text" && uses.iter().all(|(_, role)| *role == "checked") && may_change(&name);
            let uses: Vec<Value> = uses.into_iter().map(|(step, role)| json!({ "step": step, "role": role })).collect();
            json!({ "name": name, "kind": kind, "default": default, "moving": moving, "uses": uses })
        })
        .collect()
}

fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn make_value(dir: &Path, test: &str, literal: &str, name: &str) -> Result<(), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("value names use letters, numbers and underscores: {name:?}"));
    }
    let path = test_path(dir, test)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{test}: {e}"))?;
    if test_info(&text)["vars"].as_array().into_iter().flatten().any(|v| v["name"] == name) {
        return Err(format!("{test} already has a value called {name}"));
    }
    let spans: Vec<_> = literal_spans(&text).into_iter().filter(|(_, _, l, _)| l == literal).collect();
    if spans.is_empty() {
        return Err(format!("{literal:?} is not in {test}"));
    }
    let mut next = text.clone();
    for (begin, end, _, _) in spans.iter().rev() {
        next.replace_range(begin..end, &quoted(&format!("{{{{var:{name}}}}}")));
    }
    let entry = format!("  {name}: {}\n", quoted(literal));
    next = match next.find("\nvars:\n").map(|at| at + 7).or_else(|| next.starts_with("vars:\n").then_some(6)) {
        Some(at) => format!("{}{entry}{}", &next[..at], &next[at..]),
        None => {
            let at = next.find("\nsteps:").map_or(0, |at| at + 1);
            format!("{}vars:\n{entry}{}", &next[..at], &next[at..])
        }
    };
    std::fs::write(&path, next).map_err(|e| format!("{test}: {e}"))
}

pub fn set_matrix_environment(dir: &Path, file: &str, environment: Option<&str>) -> Result<(), String> {
    edit_matrix(dir, file, |doc| {
        match environment.filter(|e| !e.is_empty()) {
            Some(env) => doc["environment"] = value(env.trim_start_matches("environments/").trim_end_matches(".toml")),
            None => {
                doc.remove("environment");
            }
        }
        Ok(())
    })
}

pub fn matrix_rows(dir: &Path, file: &str) -> Result<Vec<String>, String> {
    let (rel, path) = matrix_path(dir, file)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
    let matrix: Value = toml::from_str(&text).map_err(|e| format!("{rel}: {e}"))?;
    Ok(matrix["rows"].as_array().into_iter().flatten().filter_map(|r| r["name"].as_str().map(str::to_owned)).collect())
}

pub fn matrix_app(dir: &Path, file: &str) -> Option<String> {
    let (_, path) = matrix_path(dir, file).ok()?;
    let matrix: Value = toml::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    matrix["app"].as_str().map(str::to_owned)
}

pub fn matrix_environment(dir: &Path, file: &str) -> Option<String> {
    let (_, path) = matrix_path(dir, file).ok()?;
    let matrix: Value = toml::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    matrix["environment"].as_str().map(str::to_owned)
}

pub fn valid_test_name(test: &str) -> Result<(), String> {
    test_path(Path::new(""), test).map(|_| ())
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArgentSuite {
    pub tests: Vec<String>,
    pub continue_on_failure: bool,
}

fn config_scalar(value: &str) -> String {
    let value = value.trim();
    for quote in ['"', '\''] {
        if let Some(rest) = value.strip_prefix(quote) {
            if let Some(end) = rest.find(quote) {
                return rest[..end].to_string();
            }
        }
    }
    let value = match value.find(" #") {
        Some(at) => &value[..at],
        None => value,
    };
    value.trim().to_string()
}

fn config_flag(value: &str) -> Result<bool, String> {
    match config_scalar(value).as_str() {
        "true" | "True" | "TRUE" => Ok(true),
        "false" | "False" | "FALSE" | "" => Ok(false),
        other => Err(format!("continueOnFailure must be true or false, not {other}")),
    }
}

fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut previous = ' ';
    for (at, c) in line.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"') | (None, '\'') => quote = Some(c),
            (None, '#') if previous.is_whitespace() => return &line[..at],
            _ => {}
        }
        previous = c;
    }
    line
}

fn flow_items(text: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => {
                quote = None;
                current.push(c);
            }
            (Some(_), c) => current.push(c),
            (None, '"') | (None, '\'') => {
                quote = Some(c);
                current.push(c);
            }
            (None, ',') => items.push(std::mem::take(&mut current)),
            (None, c) => current.push(c),
        }
    }
    items.push(current);
    items.iter().map(|i| config_scalar(i)).filter(|i| !i.is_empty()).collect()
}

fn suite_config(text: &str) -> Result<(Option<Vec<String>>, bool), String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut tests: Option<Vec<String>> = None;
    let mut continue_on_failure = false;
    let mut in_tests = false;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" || trimmed == "..." {
            continue;
        }
        if line.starts_with(char::is_whitespace) || trimmed.starts_with('-') {
            if in_tests {
                if let Some(item) = trimmed.strip_prefix('-') {
                    tests.get_or_insert_with(Vec::new).push(config_scalar(item));
                }
            }
            continue;
        }
        in_tests = false;
        let Some((key, rest)) = trimmed.split_once(':') else { continue };
        let rest = rest.trim();
        match key.trim() {
            "tests" => {
                let list = tests.get_or_insert_with(Vec::new);
                if let Some(first) = rest.strip_prefix('[') {
                    let mut flow = first.to_string();
                    while !flow.contains(']') {
                        let Some(next) = lines.next() else { return Err("tests: the list is not closed with ]".into()) };
                        flow.push('\n');
                        flow.push_str(next);
                    }
                    let inner = flow.split(']').next().unwrap_or("");
                    let inner: String = inner.lines().map(strip_comment).collect::<Vec<_>>().join(" ");
                    list.extend(flow_items(&inner));
                } else {
                    in_tests = rest.is_empty() || rest.starts_with('#');
                }
            }
            "continueOnFailure" => continue_on_failure = config_flag(rest)?,
            _ => {}
        }
    }
    Ok((tests, continue_on_failure))
}

fn suite_config_file(folder: &Path) -> Option<PathBuf> {
    ["suite.config.yaml", "suite.config.yml"].iter().map(|name| folder.join(name)).find(|p| p.is_file())
}

pub fn argent_suite(dir: &Path, entry: &str) -> Result<Option<ArgentSuite>, String> {
    let entry = entry.trim_end_matches('/');
    let Some(inner) = entry.strip_prefix(E2E) else { return Ok(None) };
    if inner.is_empty() || !inner.split('/').all(safe) {
        return Ok(None);
    }
    let folder = dir.join(entry);
    let Some(config) = suite_config_file(&folder) else { return Ok(None) };
    let text = std::fs::read_to_string(&config).map_err(|e| format!("{entry}: {e}"))?;
    let (listed, continue_on_failure) = suite_config(&text).map_err(|e| format!("{entry}: {e}"))?;
    let names: Vec<String> = match listed {
        Some(listed) => listed.into_iter().map(|t| t.strip_suffix(".yaml").unwrap_or(&t).to_string()).collect(),
        None => {
            let mut files: Vec<String> = std::fs::read_dir(&folder)
                .map(|entries| entries.flatten().map(|e| e.path()).collect::<Vec<_>>())
                .unwrap_or_default()
                .into_iter()
                .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext == "yaml") && p.file_name().is_some_and(|n| n != "suite.config.yaml" && n != "suite.config.yml"))
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .collect();
            files.sort();
            files
        }
    };
    if names.is_empty() {
        return Err(format!("{entry} has no tests"));
    }
    let mut tests = Vec::new();
    for name in names {
        let test = format!("{entry}/{name}.yaml");
        test_path(dir, &test).map_err(|_| format!("{entry}: invalid test name {name}"))?;
        if !dir.join(&test).is_file() {
            return Err(format!("{entry}: {name}.yaml does not exist"));
        }
        tests.push(test);
    }
    Ok(Some(ArgentSuite { tests, continue_on_failure }))
}

pub fn valid_test(dir: &Path, test: &str) -> Result<(), String> {
    test_path(dir, test).map(|_| ())
}

pub fn valid_app(app: &str) -> Result<(), String> {
    if valid_package(app) { Ok(()) } else { Err(format!("invalid package name: {app}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_argent_suite_folder_expands_in_config_order_or_file_order() {
        let dir = std::env::temp_dir().join(format!("bh-lab-argent-suite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join(".argent/e2e/app/flow");
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(folder.join(format!("{name}.yaml")), "version: 2\n").unwrap();
        }
        std::fs::write(folder.join("suite.config.yaml"), "tests:\n  - c\n  - a.yaml # first\ncontinueOnFailure: true\n").unwrap();
        let suite = argent_suite(&dir, ".argent/e2e/app/flow/").unwrap().unwrap();
        assert_eq!(suite.tests, vec![".argent/e2e/app/flow/c.yaml", ".argent/e2e/app/flow/a.yaml"]);
        assert!(suite.continue_on_failure);
        std::fs::write(folder.join("suite.config.yaml"), "tests: [b, a]\n").unwrap();
        let suite = argent_suite(&dir, ".argent/e2e/app/flow").unwrap().unwrap();
        assert_eq!(suite.tests, vec![".argent/e2e/app/flow/b.yaml", ".argent/e2e/app/flow/a.yaml"]);
        assert!(!suite.continue_on_failure);
        std::fs::write(folder.join("suite.config.yaml"), "name: flow\n").unwrap();
        let suite = argent_suite(&dir, ".argent/e2e/app/flow").unwrap().unwrap();
        assert_eq!(suite.tests.len(), 3);
        assert!(suite.tests[0].ends_with("/a.yaml") && suite.tests[2].ends_with("/c.yaml"));
        std::fs::write(folder.join("suite.config.yaml"), "tests: [missing]\n").unwrap();
        assert!(argent_suite(&dir, ".argent/e2e/app/flow").is_err());
        assert_eq!(argent_suite(&dir, ".argent/e2e/app").unwrap(), None);
        assert_eq!(argent_suite(&dir, "../etc").unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_reports_of_a_suite_folder_merge_into_one_for_its_variant() {
        let out = std::env::temp_dir().join(format!("bh-lab-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let write = |name: &str, run: Value| {
            std::fs::create_dir_all(out.join(name)).unwrap();
            std::fs::write(out.join(name).join("run.json"), run.to_string()).unwrap();
        };
        write("a", json!({ "ok": true, "passed": 2, "startedAt": 1000, "durationMs": 500, "device": "emulator-5554", "vars": { "qty": "3" }, "steps": [{ "index": 0, "status": "pass" }, { "index": 1, "status": "pass" }] }));
        write("b", json!({ "ok": false, "passed": 1, "failed": 1, "startedAt": 2000, "durationMs": 700, "guard": ["POST /orders"], "evidence": { "screen": ["x"] }, "steps": [{ "index": 0, "status": "fail", "reason": "gone" }] }));
        let (a, b, c) = (out.join("a"), out.join("b"), out.join("c"));
        merge_runs(&out, &[("a.yaml", &a), ("b.yaml", &b)]).unwrap();
        let run = last_run(&out);
        assert_eq!((run["ok"].as_bool(), run["passed"].as_u64(), run["failed"].as_u64()), (Some(false), Some(3), Some(1)));
        assert_eq!((run["startedAt"].as_f64(), run["durationMs"].as_f64()), (Some(1000.0), Some(1700.0)));
        assert_eq!((&run["device"], &run["vars"]["qty"], &run["guard"][0], &run["evidence"]["screen"][0]), (&json!("emulator-5554"), &json!("3"), &json!("POST /orders"), &json!("x")));
        assert_eq!(run_summary(&run)["failures"][0], json!({ "index": 2, "kind": null, "target": null, "reason": "gone", "shutdown": false, "screen": null, "test": "b.yaml" }));
        merge_runs(&out, &[("a.yaml", &a), ("c.yaml", &c)]).unwrap();
        assert_eq!(last_run(&out)["ok"], false);
        std::fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn every_run_adds_a_line_to_the_history() {
        let dir = std::env::temp_dir().join(format!("bh-lab-history-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for ok in [true, false] {
            log_run(&dir, &json!({ "test": "a.yaml", "ok": ok })).unwrap();
        }
        let text = std::fs::read_to_string(dir.join("runs/history.jsonl")).unwrap();
        assert_eq!(text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["ok"].clone()).collect::<Vec<_>>(), vec![json!(true), json!(false)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn suite_config_edge_cases_are_parsed_or_rejected() {
        let dir = std::env::temp_dir().join(format!("bh-lab-argent-edge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join(".argent/e2e/flow");
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(folder.join(format!("{name}.yaml")), "version: 2\n").unwrap();
        }
        let tests = |config: &str| {
            std::fs::write(folder.join("suite.config.yaml"), config).unwrap();
            argent_suite(&dir, ".argent/e2e/flow")
        };
        assert!(tests("tests: []\n").is_err());
        assert!(tests("tests:\ncontinueOnFailure: true\n").is_err());
        assert!(tests("tests: [a,\n  c\n]\n").unwrap().unwrap().tests.ends_with(&[".argent/e2e/flow/c.yaml".to_string()]));
        let multi = tests("tests: [\n  c, # last\n  a,\n]\n").unwrap().unwrap();
        assert_eq!(multi.tests, vec![".argent/e2e/flow/c.yaml", ".argent/e2e/flow/a.yaml"]);
        assert!(tests("tests: [a,\n").is_err());
        for flag in ["True", "TRUE", "true"] {
            assert!(tests(&format!("tests: [a]\ncontinueOnFailure: {flag}\n")).unwrap().unwrap().continue_on_failure);
        }
        assert!(!tests("tests: [a]\ncontinueOnFailure: False\n").unwrap().unwrap().continue_on_failure);
        assert!(tests("tests: [a]\ncontinueOnFailure: maybe\n").is_err());
        assert!(tests("\u{feff}---\ntests: [b]\n").unwrap().unwrap().tests == vec![".argent/e2e/flow/b.yaml".to_string()]);
        assert_eq!(suite_config("tests: [\"a #1\", 'b']\n").unwrap().0.unwrap(), vec!["a #1", "b"]);
        assert_eq!(suite_config("tests:\n  - \"a #1\" # note\n").unwrap().0.unwrap(), vec!["a #1"]);
        std::fs::remove_file(folder.join("suite.config.yaml")).unwrap();
        std::fs::write(folder.join("suite.config.yml"), "tests: [b]\n").unwrap();
        assert_eq!(argent_suite(&dir, ".argent/e2e/flow").unwrap().unwrap().tests.len(), 1);
        let mut listed = Vec::new();
        tests_under(&dir, &dir.join(".argent/e2e"), &mut listed);
        assert!(listed.iter().all(|p| !p.contains("suite.config")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lists_tests_and_matrices_and_reports_broken_matrices() {
        let dir = std::env::temp_dir().join(format!("bh-lab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".argent/e2e/app/flow")).unwrap();
        std::fs::create_dir_all(dir.join("matrices")).unwrap();
        std::fs::write(dir.join(".argent/e2e/app/flow/add.yaml"), "version: 2\n").unwrap();
        std::fs::write(dir.join(".argent/e2e/app/flow/suite.config.yaml"), "tests: [add]\n").unwrap();
        std::fs::write(
            dir.join("matrices/add.toml"),
            "test = \".argent/e2e/app/flow/add.yaml\"\n[[rows]]\nname = \"one\"\nvars = { product = \"0\" }\n",
        )
        .unwrap();
        std::fs::write(dir.join("matrices/broken.toml"), "test = \n").unwrap();
        let lab = read(&dir);
        assert_eq!(lab["tests"][0]["path"], ".argent/e2e/app/flow/add.yaml");
        assert_eq!(lab["tests"][0]["last"], Value::Null);
        assert_eq!(lab["matrices"][0]["file"], "matrices/add.toml");
        assert_eq!(lab["matrices"][0]["rows"][0]["vars"]["product"], "0");
        assert_eq!(lab["problems"][0]["file"], "matrices/broken.toml");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn summary_keeps_counts_and_failed_steps_and_detail_returns_the_full_run() {
        let last = json!({
            "ok": false, "passed": 1, "failed": 1, "skipped": 1, "device": "emulator-5554",
            "steps": [
                { "index": 0, "kind": "tap", "status": "pass" },
                { "index": 1, "kind": "await", "status": "fail", "target": "visible id=x", "reason": "no element", "artifacts": { "screen": "/s.png" } },
                { "index": 2, "kind": "tap", "status": "skip" }
            ]
        });
        let full = json!({
            "tests": [{ "path": "t.yaml", "last": null }],
            "matrices": [
                { "file": "matrices/a.toml", "rows": [{ "name": "one", "last": last }] },
                { "file": "matrices/b.toml", "rows": [{ "name": "one", "last": null }, { "name": "two", "last": null }] }
            ]
        });
        let mut lab = full.clone();
        summarize(&mut lab);
        let summary = &lab["matrices"][0]["rows"][0]["last"];
        assert_eq!(summary["failed"], 1);
        assert!(summary.get("steps").is_none());
        assert_eq!(summary["failures"], json!([{ "index": 1, "kind": "await", "target": "visible id=x", "reason": "no element", "shutdown": false, "screen": "/s.png" }]));
        assert_eq!(lab["matrices"][1]["rows"][0]["last"], Value::Null);
        assert_eq!(run_detail(&full, Some("a"), Some("one"), None).unwrap()["steps"].as_array().unwrap().len(), 3);
        assert!(run_detail(&full, None, Some("one"), None).unwrap_err().contains("more than one matrix"));
        assert_eq!(run_detail(&full, None, Some("two"), None).unwrap(), Value::Null);
        assert!(run_detail(&full, None, Some("nope"), None).is_err());
        assert_eq!(run_detail(&full, None, None, Some("t.yaml")).unwrap(), Value::Null);
        assert!(run_detail(&full, None, None, None).is_err());
    }

    #[test]
    fn a_row_runs_with_its_vars_and_its_result_shows_on_the_next_read() {
        let dir = std::env::temp_dir().join(format!("bh-lab-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("matrices")).unwrap();
        std::fs::write(
            dir.join("matrices/add.toml"),
            "test = \"t.yaml\"\n[[rows]]\nname = \"one\"\nvars = { product = \"3\" }\n",
        )
        .unwrap();
        let script = r#"printf '\033]633;P\a'; echo "{\"event\":\"progress\",\"data\":{\"index\":0,\"status\":\"pass\"}}"; echo "{\"event\":\"result\",\"data\":{\"ok\":true,\"args\":\"$*\"}}""#;
        let program = vec!["sh".to_string(), "-c".to_string(), script.to_string(), "argent".to_string()];
        let mut seen = Vec::new();
        let result = run_row(&dir, &program, "matrices/add.toml", "one", Some("emulator-5554"), |p| seen.push(p.clone())).unwrap();
        assert_eq!(seen, vec![json!({ "index": 0, "status": "pass" })]);
        let args = result["args"].as_str().unwrap();
        assert!(args.starts_with("e2e run t.yaml --json-stream --output "), "{args}");
        assert!(args.ends_with("--device emulator-5554 --var product=3"), "{args}");
        let lab = read(&dir);
        assert_eq!(lab["matrices"][0]["rows"][0]["last"]["ok"], true);
        assert_eq!(lab["matrices"][0]["rows"][0]["last"]["vars"]["product"], "3");
        assert!(run_row(&dir, &program, "../add.toml", "one", None, |_| {}).is_err());
        assert!(run_row(&dir, &program, "add.toml", "missing", None, |_| {}).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_matrix_links_to_an_environment_and_lists_its_rows() {
        let dir = std::env::temp_dir().join(format!("bh-lab-envlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".argent/e2e")).unwrap();
        std::fs::write(dir.join(".argent/e2e/t.yaml"), "steps: []\n").unwrap();
        let file = create_matrix(&dir, "cart", ".argent/e2e/t.yaml").unwrap();
        set_matrix_environment(&dir, &file, Some("environments/shop-qa-mx.toml")).unwrap();
        assert_eq!(matrix_environment(&dir, &file).as_deref(), Some("shop-qa-mx"));
        assert_eq!(matrix_rows(&dir, &file).unwrap(), vec!["default"]);
        set_matrix_environment(&dir, &file, None).unwrap();
        assert_eq!(matrix_environment(&dir, &file), None);
    }

    #[test]
    fn lab_shows_the_required_starting_state_of_recorded_fragments() {
        let dir = std::env::temp_dir().join(format!("bh-lab-prerequisite-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".argent/e2e")).unwrap();
        let path = dir.join(".argent/e2e/review.yaml");
        std::fs::write(&path, "version: 2\nsteps: []\nexecutionPrerequisite: Open the cart\n  at the last step.\n").unwrap();
        assert_eq!(read(&dir)["tests"][0]["prerequisite"], "Open the cart at the last step.");
        std::fs::write(&path, "executionPrerequisite: \"Choose a customer\"\nsteps: []\n").unwrap();
        assert_eq!(read(&dir)["tests"][0]["prerequisite"], "Choose a customer");
        std::fs::write(&path, "steps: []\n").unwrap();
        assert_eq!(read(&dir)["tests"][0]["prerequisite"], Value::Null);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_test_declares_its_vars_defaults_and_app() {
        let text = "version: 2\nvars:\n  category: \"1\"\n  password: \"{{secret:PW}}\"\nrequires:\n  platform: android\nsteps:\n  - launch: com.example.app\n  - tap: { id: \"cat_{{var:category}}\" }\n  - tap: { id: \"p_{{var:product ?? 0}}\" }\n  - type: { text: \"{{var:category}}\" }\n";
        let info = test_info(text);
        assert_eq!(
            info["vars"],
            json!([
                { "name": "category", "default": "1", "secret": false },
                { "name": "password", "default": "", "secret": true },
                { "name": "product", "default": "0", "secret": false },
            ])
        );
        assert_eq!(info["app"], "com.example.app");
        assert_eq!(info["steps"], 4);
        assert_eq!(test_info("version: 2\nsteps: []\n"), json!({ "vars": [], "app": null, "steps": 0 }));
        assert_eq!(test_info("steps:\n- launch: a.b\n- tap: { id: x }\n")["steps"], 2);
    }

    #[test]
    fn a_test_lists_its_values_with_the_steps_that_use_them() {
        let text = "version: 2\nvars:\n  client: \"16\"\n  password: \"{{secret:PW}}\"\n  spare: \"x\"\nsteps:\n  - launch: a.b\n  - when: { visible: { id: login } }\n    steps:\n      - type:\n          into: { id: pass }\n          text: \"{{var:password}}\"\n  - type: { into: { id: search }, text: \"{{var:client}}\" }\n  # tap: { text: \"{{var:client}}\" }\n  - assert: { text: { in: { id: row }, equals: \"{{var:client}}\" } }\n  - tap: { text: \"Save\" }\n  - assert: { text: { in: { id: visits }, equals: \"1 de 64\" } }\n  - tap: { id: \"{{output:order.id ?? none}}\" }\nshutdown:\n  - tap: { text: \"Close\" }\n";
        let use_of = |step: usize, role: &str| json!({ "step": step, "role": role });
        assert_eq!(
            test_values(text),
            vec![
                json!({ "name": "client", "kind": "var", "default": "16", "moving": false, "uses": [use_of(3, "typed"), use_of(4, "checked")] }),
                json!({ "name": "password", "kind": "secret", "default": "", "moving": false, "uses": [use_of(2, "typed")] }),
                json!({ "name": "spare", "kind": "var", "default": "x", "moving": false, "uses": [] }),
                json!({ "name": "order.id", "kind": "output", "default": "", "moving": false, "uses": [use_of(7, "picked")] }),
                json!({ "name": "Save", "kind": "text", "default": "", "moving": false, "uses": [use_of(5, "picked")] }),
                json!({ "name": "1 de 64", "kind": "text", "default": "", "moving": true, "uses": [use_of(6, "checked")] }),
            ]
        );
    }

    #[test]
    fn a_text_in_a_test_becomes_a_value_every_step_uses() {
        let dir = std::env::temp_dir().join(format!("bh-lab-value-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".argent/e2e")).unwrap();
        let test = ".argent/e2e/order.yaml";
        let text = "version: 2\nsteps:\n  - launch: com.example.app\n  - tap: { id: txt_client }\n  # tap: { text: \"Skip\" }\n  - await: { visible: { text: \"Ana, Perez\" } }\n  - tap: { text: \"Ana, Perez\" }\n  - type: { into: { id: qty }, text: \"12\" }\n  - type:\n      into: { id: note }\n      text: urgent\n  - type: { text: \"{{var:qty}}\" }\n  - assert: { text: { in: { id: total }, equals: \"12\" } }\n  - assert: { text: { in: { id: name }, matches: '^A' } }\n";
        std::fs::write(dir.join(test), text).unwrap();
        make_value(&dir, test, "Ana, Perez", "client").unwrap();
        let next = std::fs::read_to_string(dir.join(test)).unwrap();
        assert_eq!(next, "version: 2\nvars:\n  client: \"Ana, Perez\"\nsteps:\n  - launch: com.example.app\n  - tap: { id: txt_client }\n  # tap: { text: \"Skip\" }\n  - await: { visible: { text: \"{{var:client}}\" } }\n  - tap: { text: \"{{var:client}}\" }\n  - type: { into: { id: qty }, text: \"12\" }\n  - type:\n      into: { id: note }\n      text: urgent\n  - type: { text: \"{{var:qty}}\" }\n  - assert: { text: { in: { id: total }, equals: \"12\" } }\n  - assert: { text: { in: { id: name }, matches: '^A' } }\n");
        assert_eq!(test_info(&next)["vars"][0], json!({ "name": "client", "default": "Ana, Perez", "secret": false }));
        make_value(&dir, test, "urgent", "note").unwrap();
        let next = std::fs::read_to_string(dir.join(test)).unwrap();
        assert!(next.starts_with("version: 2\nvars:\n  note: \"urgent\"\n  client: \"Ana, Perez\"\nsteps:"));
        assert!(next.contains("      text: \"{{var:note}}\"\n"));
        make_value(&dir, test, "12", "qty_total").unwrap();
        let next = std::fs::read_to_string(dir.join(test)).unwrap();
        assert!(next.contains("text: \"{{var:qty_total}}\" }\n  - type:\n      into: { id: note }\n      text: \"{{var:note}}\"\n  - type: { text: \"{{var:qty}}\" }\n  - assert: { text: { in: { id: total }, equals: \"{{var:qty_total}}\" } }"));
        assert!(make_value(&dir, test, "txt_client", "other").is_err());
        assert!(make_value(&dir, test, "12", "client").is_err());
        assert!(make_value(&dir, test, "12", "bad name").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_lists_static_selectors_without_typed_values_or_template_expressions() {
        let plan = test_plan(concat!(
            "steps:\n  - tap: { id: cart }\n",
            "  - await: { visible: { id: 'order' } }\n",
            "  - type: { into: { id: \"input\" }, text: \"example\" }\n",
            "  - tap: { id: \"row_{{var:item}}\" }\n",
        ));
        assert_eq!(plan[0]["id"], "cart");
        assert_eq!(plan[1]["id"], "order");
        assert_eq!(plan[2], json!({ "kind": "type", "id": "input" }));
        assert_eq!(plan[3]["id"], Value::Null);
    }

    #[test]
    fn map_tests_check_each_screen_and_preserve_the_expected_text() {
        let dir = std::env::temp_dir().join(format!("bh-map-test-{}", std::process::id()));
        let path = [
            Checkpoint { visible: "home".into(), tap: Some(TapTarget::Id("go: #1".into())), equals: None },
            Checkpoint { visible: "cart".into(), tap: None, equals: Some("Size \"M\"".into()) },
        ];
        let test = create_map_test(&dir, "shop/cart", "com.example.shop", &path).unwrap();
        assert!(create_map_test(&dir, "shop/cart", "com.example.shop", &path[..1]).is_err());
        assert!(create_map_test(&dir, "shop/cart", "com.example.shop", &path[1..]).is_err());
        let body = std::fs::read_to_string(dir.join(&test)).unwrap();
        assert_eq!(body, concat!(
            "version: 2\nsteps:\n  - launch: com.example.shop\n",
            "  - await: { visible: { id: \"home\" } }\n  - await: { idle: true }\n",
            "  - tap: { id: \"go: #1\" }\n",
            "  - await: { visible: { id: \"cart\" } }\n  - await: { idle: true }\n",
            "  - assert: { text: { in: { id: \"cart\" }, equals: \"Size \\\"M\\\"\" } }\n"
        ));
        let lab = read(&dir);
        let stored = &lab["tests"][0];
        assert_eq!(stored["path"], test);
        assert_eq!(stored["steps"], 7);
        assert_eq!(stored["plan"][3], json!({"kind": "tap", "id": "go: #1"}));
        assert_eq!(stored["plan"][4], json!({"kind": "visible", "id": "cart"}));
        assert_eq!(stored["values"][0]["name"], "Size \"M\"");
        make_value(&dir, &test, "Size \"M\"", "size").unwrap();
        assert!(std::fs::read_to_string(dir.join(&test)).unwrap().contains("equals: \"{{var:size}}\" } }"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn map_tests_tap_a_literal_label_between_checks() {
        let dir = std::env::temp_dir().join(format!("bh-map-label-{}", std::process::id()));
        let path: Vec<Checkpoint> = serde_json::from_value(json!([
            { "visible": "title", "tap": { "text": "Brasil" } },
            { "visible": "title", "equals": "Selecione seu país" }
        ])).unwrap();
        let test = create_map_test(&dir, "language", "com.example.shop", &path).unwrap();
        let body = std::fs::read_to_string(dir.join(&test)).unwrap();
        assert!(body.contains("  - tap: { text: \"Brasil\" }\n  - await: { visible: { id: \"title\" } }"));
        assert_eq!(test_values(&body)[0]["uses"][0], json!({"step": 3, "role": "picked"}));
        let bad: Vec<Checkpoint> = serde_json::from_value(json!([
            { "visible": "title", "tap": { "text": "{{var:label}}" } },
            { "visible": "title" }
        ])).unwrap();
        assert!(create_map_test(&dir, "bad", "com.example.shop", &bad).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn map_tests_require_a_package_and_literal_checkpoints() {
        let dir = std::env::temp_dir().join(format!("bh-bad-map-test-{}", std::process::id()));
        let check = |value: &str| Checkpoint { visible: value.into(), tap: None, equals: None };
        assert!(create_map_test(&dir, "test", "a.b", &[]).is_err());
        assert!(create_map_test(&dir, "test", "", &[check("home")]).is_err());
        for id in [" ", "line\nbreak", "{{var:x}}"] {
            assert!(create_map_test(&dir, "test", "a.b", &[check(id)]).is_err());
        }
        for name in ["../test", "app/suite.config"] {
            assert!(create_map_test(&dir, name, "a.b", &[check("home")]).is_err());
        }
        assert!(!dir.exists());
    }

    #[test]
    fn matrices_and_tests_are_created_edited_and_deleted_on_disk() {
        let dir = std::env::temp_dir().join(format!("bh-lab-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let test = create_test(&dir, "app/login", Some("com.example.app")).unwrap();
        assert_eq!(test, ".argent/e2e/app/login.yaml");
        assert_eq!(std::fs::read_to_string(dir.join(&test)).unwrap(), "version: 2\nsteps:\n  - launch: com.example.app\n");
        assert!(create_test(&dir, "app/login", None).is_err());
        assert!(create_test(&dir, "../escape", None).is_err());
        assert!(create_test(&dir, "x", Some("bad;pkg")).is_err());

        let file = create_matrix(&dir, "login", &test).unwrap();
        assert_eq!(file, "matrices/login.toml");
        assert!(create_matrix(&dir, "login", &test).is_err());
        assert!(create_matrix(&dir, "../x", &test).is_err());
        assert_eq!(read(&dir)["matrices"][0]["rows"][0]["name"], "default");

        let live = json!({ "live": "with debt", "db": "app.db", "sql": "select id from clients" });
        set_rows(&dir, &file, &[json!({ "name": "es", "vars": { "lang": "es", "client": live } }), json!({ "name": "en" })]).unwrap();
        let lab = read(&dir);
        let matrix = &lab["matrices"][0];
        assert_eq!(matrix["rows"][0]["vars"]["lang"], "es");
        assert_eq!(matrix["rows"][0]["vars"]["client"], live);
        assert_eq!(matrix["rows"][1]["name"], "en");
        assert_eq!(lab["problems"], json!([]));
        std::fs::write(dir.join(&file), format!("{}\n[run]\nclear_data = true\n", std::fs::read_to_string(dir.join(&file)).unwrap())).unwrap();
        assert!(read(&dir)["problems"][0]["error"].as_str().unwrap().contains("[run]"));
        assert!(set_rows(&dir, &file, &[json!({ "name": "a" }), json!({ "name": "a" })]).is_err());
        assert!(set_rows(&dir, &file, &[json!({ "name": "a b" })]).is_err());

        assert!(delete_test(&dir, &test).unwrap_err().contains("matrices/login.toml"));
        delete_matrix(&dir, &file).unwrap();
        delete_test(&dir, &test).unwrap();
        let lab = read(&dir);
        assert_eq!(lab["matrices"], json!([]));
        assert_eq!(lab["tests"], json!([]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_environment_and_profile_keeps_its_own_result() {
        let dir = std::env::temp_dir().join(format!("bh-lab-columns-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".argent/e2e")).unwrap();
        let test = ".argent/e2e/flow.yaml";
        std::fs::write(dir.join(test), "version: 2\n").unwrap();
        let file = create_matrix(&dir, "flow", test).unwrap();
        let write = |out: &Path, at: f64, ok: bool| {
            std::fs::create_dir_all(out).unwrap();
            std::fs::write(out.join("run.json"), json!({ "ok": ok, "startedAt": at }).to_string()).unwrap();
        };
        let (alone, row) = (test_run_dir(&dir, test), row_dir(&dir, &file, "default"));
        write(&alone, 1.0, true);
        let seller = column_out(&dir, &alone, "environments/qa.toml", "profiles/seller.toml");
        assert_eq!(seller, dir.join("runs/_on/qa/seller/_tests/flow"));
        write(&seller, 3.0, false);
        write(&column_out(&dir, &alone, "qa", ""), 2.0, true);
        write(&column_out(&dir, &row, "", "seller"), 5.0, true);

        let mut lab = read(&dir);
        let flow = &lab["tests"][0];
        assert_eq!((&flow["last"]["ok"], &flow["last"]["startedAt"]), (&json!(false), &json!(3.0)));
        let seen: Vec<(&str, &str, bool)> = flow["results"].as_array().unwrap().iter()
            .map(|r| (r["environment"].as_str().unwrap(), r["profile"].as_str().unwrap(), r["last"]["ok"] == true)).collect();
        assert_eq!(seen, [("environments/qa.toml", "", true), ("environments/qa.toml", "profiles/seller.toml", false), ("", "", true)]);
        let row = &lab["matrices"][0]["rows"][0];
        assert_eq!((&row["last"]["startedAt"], &row["results"][0]["environment"]), (&json!(5.0), &json!("")));
        summarize(&mut lab);
        assert_eq!(lab["tests"][0]["results"][1]["last"]["ok"], false);
        std::fs::create_dir_all(dir.join("environments")).unwrap();
        std::fs::write(dir.join("environments/qa.toml"), "app = 'a.b'\n").unwrap();
        let context = SetupOf::new(&dir, Some("qa"), Some("profiles/seller.toml"));
        assert_eq!((context.environment.as_deref(), context.profile.as_deref()), (Some("environments/qa.toml"), Some("profiles/seller.toml")));
        std::fs::write(seller.join("run.json"), json!({ "ok": true, "startedAt": 6.0, "runContext": context }).to_string()).unwrap();
        let changed = |dir: &Path| read(dir)["tests"][0]["results"][1]["last"]["revisionMatches"] == false;
        assert!(!changed(&dir));
        std::fs::write(dir.join("environments/qa.toml"), "app = 'a.b'\nname = 'Shop without stock'\n").unwrap();
        assert!(!changed(&dir));
        std::fs::write(dir.join("environments/qa.toml"), "app = 'a.b'\n[vars]\nname = 'Ana'\n").unwrap();
        assert!(changed(&dir));
        std::fs::write(dir.join("environments/qa.toml"), "app = 'a.b'\napk = '/new.apk'\n").unwrap();
        assert!(changed(&dir));
        let library = SetupOf::new(&dir, Some("qa"), None);
        std::fs::write(alone.join("run.json"), json!({ "ok": true, "startedAt": 9.0, "runContext": library }).to_string()).unwrap();
        assert!(read(&dir)["tests"][0]["last"]["revisionMatches"].is_null());
        std::fs::write(dir.join("environments/qa.toml"), "app = 'a.b'\n").unwrap();
        assert_eq!(read(&dir)["tests"][0]["last"]["revisionMatches"], false);
        assert!(lab["tests"][0]["results"][1]["last"]["steps"].is_null());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_library_run_stays_in_the_environment_it_used() {
        let dir = std::env::temp_dir().join(format!("bh-lab-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".argent/e2e")).unwrap();
        let test = ".argent/e2e/flow.yaml";
        std::fs::write(dir.join(test), "version: 2\n").unwrap();
        let write = |out: &Path, run: Value| {
            std::fs::create_dir_all(out).unwrap();
            std::fs::write(out.join("run.json"), run.to_string()).unwrap();
        };
        let seen = || -> Vec<(String, String, f64)> {
            read(&dir)["tests"][0]["results"].as_array().unwrap().iter()
                .map(|r| (r["environment"].as_str().unwrap().into(), r["profile"].as_str().unwrap().into(), r["last"]["startedAt"].as_f64().unwrap())).collect()
        };
        let row = |env: &str, profile: &str, at: f64| (env.to_string(), profile.to_string(), at);
        let alone = test_run_dir(&dir, test);
        write(&alone, json!({ "ok": true, "startedAt": 1.0, "runContext": { "environment": "environments/shop.toml" } }));
        write(&column_out(&dir, &alone, "empty", "seller"), json!({ "ok": false, "startedAt": 2.0 }));
        let empty = row("environments/empty.toml", "profiles/seller.toml", 2.0);
        assert_eq!(seen(), [empty.clone(), row("environments/shop.toml", "", 1.0)]);
        assert_eq!(read(&dir)["tests"][0]["last"]["startedAt"], 2.0);

        write(&column_out(&dir, &alone, "shop", ""), json!({ "ok": true, "startedAt": 3.0 }));
        assert_eq!(seen(), [empty.clone(), row("environments/shop.toml", "", 3.0)]);
        write(&alone, json!({ "ok": true, "startedAt": 4.0, "runContexts": [{ "test": test, "runContext": { "environment": "environments/shop.toml" } }] }));
        assert_eq!(seen(), [empty, row("environments/shop.toml", "", 4.0)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn lab_watch_can_interrupt_a_silent_driver_and_retain_progress() {
        let dir = std::env::temp_dir().join(format!("bh-network-watch-{}",std::process::id()));
        let script = r#"echo '{"event":"progress","data":{"index":0,"kind":"launch","status":"pass"}}'
exec sleep 8"#;
        let program = vec!["sh".to_string(),"-c".to_string(),script.into(),"argent".into()];
        let began = std::time::Instant::now();
        let report = run_watched(&dir,&program,"test",&Value::Null,&dir,Some("demo"),&RunContext::new(&dir,"test"),
            &mut |_| {},&mut |_| {},Some(&mut || (began.elapsed().as_millis()>200).then(||"GET #1 · HTTP 500".into()))).unwrap();
        assert!(began.elapsed().as_secs()<4);
        assert_eq!(report["ok"],false);
        assert_eq!(report["steps"][0]["status"],"pass");
        assert_eq!(report["steps"][1]["kind"],"network");
        assert_eq!(report["steps"][1]["reason"],"GET #1 · HTTP 500");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_test_runs_on_its_own_and_reports_its_process() {
        let dir = std::env::temp_dir().join(format!("bh-lab-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let test = ".argent/e2e/flow.yaml";
        let script = r#"echo "{\"event\":\"result\",\"data\":{\"ok\":false}}""#;
        let program = vec!["sh".to_string(), "-c".to_string(), script.to_string(), "argent".to_string()];
        std::fs::create_dir_all(dir.join(".argent/e2e")).unwrap();
        std::fs::write(dir.join(test), "version: 2\n").unwrap();
        let mut pid = 0;
        let context = RunContext::new(&dir, test);
        run_test(&dir, &program, test, &Value::Null, &test_run_dir(&dir, test), None, &context, &mut |_| {}, &mut |p| pid = p).unwrap();
        assert!(pid > 0);
        let lab = read(&dir);
        let last = &lab["tests"][0]["last"];
        assert_eq!(last["ok"], false);
        assert_eq!(last["runContext"], json!(context));
        assert_eq!(run_summary(last)["runContext"], json!(context));
        assert_eq!(context.test_revision.as_ref().unwrap().len(), 64);
        std::fs::write(dir.join(test), "version: 2\nsteps: []\n").unwrap();
        assert_ne!(context.test_revision, RunContext::new(&dir, test).test_revision);
        assert_eq!(last["revisionMatches"], true);
        assert_eq!(last["failureClass"], "unknown");
        assert_eq!(read(&dir)["tests"][0]["last"]["revisionMatches"], false);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
