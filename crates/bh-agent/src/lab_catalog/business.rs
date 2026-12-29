use super::{baseline, fixed_value, Delivery, Mode, Module, Scenario};
use bh_core::types::HttpExchange;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Expect {
    sqlite: Option<Sqlite>,
    #[serde(default)]
    requests: Vec<Request>,
    #[serde(default)]
    screens: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    label_checks: Vec<String>,
    within_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_cpu_percent: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_rss_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_late_percent: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sqlite {
    database: String,
    table: String,
    before: Value,
    after: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    equals: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    matches: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    method: String,
    path: String,
    status: u16,
    count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_status: Option<u16>,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    request_json: serde_json::Map<String, Value>,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    response_json: serde_json::Map<String, Value>,
}

fn transport_error(message: &str) -> &'static str {
    let message = message.to_ascii_lowercase();
    if message == "pending" { return "Pending"; }
    if message.contains("timeout") || message.contains("timed out") { return "Timeout"; }
    if ["connection closed", "connection reset", "connection lost", "broken pipe", "unexpected eof", "disconnected"]
        .iter().any(|s| message.contains(s)) { return "Disconnected"; }
    "No response"
}

impl Request {
    fn matches(&self, e: &HttpExchange) -> bool {
        self.method == e.request.method && self.path == e.request.path
    }

    fn outcome(&self, e: &HttpExchange, now: f64) -> String {
        if let Some(error) = &e.error { return transport_error(error).into(); }
        let end = e.response.as_ref().map_or(now, |r| r.ended_at);
        if self.timeout_ms.is_some_and(|ms| end - e.request.started_at >= ms as f64) {
            return "Timeout".into();
        }
        e.response.as_ref().map_or_else(|| "Pending".into(), |r| r.status.to_string())
    }
}

impl Expect {
    pub(super) fn retry(&mut self, path: &str) -> Result<(), String> {
        let mut matches = self.requests.iter_mut().filter(|r| r.path == path && r.method == "GET");
        let request = matches.next().ok_or("Choose a declared GET for recovery.")?;
        if matches.next().is_some() || request.retry_status.is_some() || request.count != 1 {
            return Err("Recovery needs a single GET without a retry.".into());
        }
        request.retry_status = Some(503);
        Ok(())
    }

    pub(super) fn covers_draft(&self) -> bool {
        self.sqlite.is_some() && !self.requests.is_empty() && !self.screens.is_empty()
    }

    pub(super) fn validate(&self, module: &Module, case: &Scenario) -> Result<(), String> {
        if case.mode == Mode::Inspect && module.services().and_then(|s| s.fixture.as_ref()).is_none() {
            return Err("Business expectations need navigation or a captured fixture".into());
        }
        if self.max_late_percent.is_some_and(|p| p > 100) || self.max_rss_bytes == Some(0) {
            return Err("Use 0–100 for late frames and a positive memory budget.".into());
        }
        if self.within_ms == Some(0) || (self.within_ms.is_none() && self.sqlite.is_none() && self.requests.is_empty()
            && self.screens.is_empty() && self.label_checks.is_empty() && self.max_cpu_percent.is_none() && self.max_rss_bytes.is_none() && self.max_late_percent.is_none()) {
            return Err("Declare a business check and use a positive time limit".into());
        }
        let mut anchors = BTreeSet::new();
        for id in &self.label_checks {
            if !anchors.insert(id) || !module.actions.iter().filter(|a| case.actions.contains(&a.id))
                .flat_map(|a| &a.steps).any(|step| step.visible == *id) {
                return Err("Use distinct visible scenario controls as accessibility checkpoints.".into());
            }
        }
        if let Some(db) = &self.sqlite {
            match (&db.column, &db.equals, db.matches) {
                (None, None, None) => {}
                (Some(column), Some(value), Some(count)) if count <= db.after && value.len() <= 256 => super::identifier(column)?,
                _ => return Err("Set a SQLite column, expected text and matching row count together.".into()),
            }
            for name in [&db.database, &db.table] {
                if matches!(name.as_str(), "" | "." | "..") || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) {
                    return Err("Use a single SQLite database and table name".into());
                }
            }
            if db.before.as_u64().is_none() && db.before != "missing" {
                return Err("Expected an initial SQLite row count or 'missing'".into());
            }
        }
        let mut seen = BTreeSet::new();
        for r in &self.requests {
            if r.timeout_ms.is_some_and(|n| !(1..=300000).contains(&n)) {
                return Err("Use a response timeout between 1 and 300000 ms.".into());
            }
            if r.retry_status.is_some_and(|code| r.method != "GET" || r.count != 1 || !(200..300).contains(&r.status)
                || !matches!(code, 502 | 503 | 504)) {
                return Err("A recovery check needs one successful GET after HTTP 502, 503 or 504.".into());
            }
            for (path, value) in r.request_json.iter().chain(&r.response_json) {
                if !path.starts_with('/') || path.len() > 256 || path.split('~').skip(1).any(|s| !s.starts_with(['0','1']))
                    || !matches!(value, Value::Bool(_) | Value::Number(_) | Value::String(_)) {
                    return Err("Use a JSON pointer and a scalar expectation.".into());
                }
            }
            if !matches!(r.method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS")
                || !r.path.starts_with('/') || !r.path.bytes().all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
                || !(100..=599).contains(&r.status) || r.count == 0 || !seen.insert((&r.method, &r.path)) {
                return Err("Specify a unique method and exact path, HTTP status and positive request count".into());
            }
        }
        for name in &self.screens {
            fixed_value(name)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Business {
    expect: Option<Expect>,
    revision: String,
    visible: usize,
    exercise: Option<super::Exercise>,
    final_checks: Vec<(String, Option<String>)>,
    text: usize,
    guarded: bool,
    draft: bool,
    simulation: bool,
    delivery: Option<Delivery>,
    outbox: bool,
    restart_client: bool,
}

pub struct LabelAudit {
    remaining: BTreeSet<String>,
    unnamed: usize,
}

impl LabelAudit {
    pub fn complete(&self) -> bool {
        self.remaining.is_empty()
    }

    pub fn observe(&mut self, app: &str, roots: &[bh_screenmap::tree::UiNode]) {
        fn visit(node: &bh_screenmap::tree::UiNode, app: &str, remaining: &mut BTreeSet<String>, unnamed: &mut usize) -> bool {
            if !node.package.is_empty() && node.package != app { return false; }
            let id = node.resource_id.strip_prefix(&format!("{app}:id/")).unwrap_or(&node.resource_id);
            remaining.remove(id);
            let mut named = !node.text.trim().is_empty() || !node.content_desc.trim().is_empty();
            for child in &node.children {
                if visit(child, app, remaining, unnamed) && !child.clickable { named = true; }
            }
            if node.enabled && node.clickable && !named { *unnamed += 1; }
            named
        }
        let mut count = 0;
        let before = self.remaining.len();
        for root in roots.iter().filter(|n| n.package == app) {
            visit(root, app, &mut self.remaining, &mut count);
        }
        if self.remaining.len() < before { self.unnamed += count; }
    }

    pub fn summary(&self) -> Value {
        json!({"missing":self.remaining.len(),"unnamed":self.unnamed})
    }
}

#[derive(Serialize)]
struct Check {
    layer: &'static str,
    label: String,
    expected: String,
    observed: Option<String>,
    status: &'static str,
}

impl Check {
    fn new(layer: &'static str, label: &str, expected: impl ToString, observed: Option<impl ToString>, matches: bool) -> Self {
        Self {
            layer, label: label.into(), expected: expected.to_string(),
            observed: observed.as_ref().map(|v| v.to_string()),
            status: if observed.is_none() { "missing" } else if matches { "passed" } else { "failed" },
        }
    }

    fn count(layer: &'static str, label: &str, expected: u64, observed: Option<u64>) -> Self {
        Self::new(layer, label, expected, observed, observed == Some(expected))
    }

    fn verified(layer: &'static str, label: &str, value: &Value) -> Self {
        Self::new(layer, label, "Yes", value.as_bool().map(|v| if v { "Yes" } else { "No" }), value == true)
    }
}

impl Business {
    pub(super) fn new(module: &Module, case: &Scenario, yaml: &str) -> Self {
        let fixture = module.services().and_then(|s| s.fixture.as_ref());
        let outbox = module.fresh_install.as_ref().and_then(|f| f.outbox.as_ref());
        let steps = case.actions.iter().filter_map(|id| module.actions.iter().find(|a| a.id == *id)).flat_map(|a| &a.steps);
        Self {
            expect: case.expect.clone(),
            revision: baseline::revision(yaml),
            visible: steps.clone().count(),
            exercise: module.fresh_install.as_ref().and_then(|f| f.exercise),
            final_checks: steps.clone().rev().take_while(|s| !s.interacts()).map(|s|
                (s.visible.clone(), s.equals.clone().or_else(|| case.values.get(s.equals_var.as_ref()?).cloned()))).collect(),
            text: steps.filter(|s| s.equals.is_some() || s.equals_var.is_some()).count(),
            guarded: case.mode == Mode::Navigate || fixture.is_some(),
            draft: fixture.is_some_and(|f| f.draft_revision.is_some()),
            simulation: fixture.is_some_and(|f| f.simulate_post.is_some()),
            delivery: fixture.and_then(|f| f.delivery.clone()),
            outbox: outbox.is_some(),
            restart_client: outbox.is_some_and(|spec| spec.restart_client),
        }
    }

    pub fn sqlite_target(&self) -> Option<(&str, &str)> {
        self.expect.as_ref()?.sqlite.as_ref().map(|db| (db.database.as_str(), db.table.as_str()))
    }

    pub fn sqlite_filter(&self) -> Option<(&str, &str)> {
        let db = self.expect.as_ref()?.sqlite.as_ref()?;
        Some((db.column.as_deref()?, db.equals.as_deref()?))
    }

    pub fn final_screen(&self, app: &str, roots: &[bh_screenmap::tree::UiNode]) -> bool {
        fn contains(roots: &[bh_screenmap::tree::UiNode], app: &str, resource: &str, value: Option<&str>) -> bool {
            roots.iter().any(|node| (node.package == app && node.resource_id == resource &&
                value.is_none_or(|s| s == node.text)) || contains(&node.children, app, resource, value))
        }
        !self.final_checks.is_empty() && self.final_checks.iter().all(|(id, value)| {
            let resource = if id.contains(":id/") { id.clone() } else { format!("{app}:id/{id}") };
            contains(roots, app, &resource, value.as_deref())
        })
    }

    pub fn needs_frames(&self) -> bool {
        self.expect.as_ref().is_some_and(|e| e.max_late_percent.is_some())
    }

    pub fn label_audit(&self) -> Option<LabelAudit> {
        let anchors = &self.expect.as_ref()?.label_checks;
        (!anchors.is_empty()).then(|| LabelAudit { remaining: anchors.iter().cloned().collect(), unnamed: 0 })
    }

    pub fn watches_requests(&self) -> bool {
        self.expect.as_ref().is_some_and(|e| !e.requests.is_empty())
    }

    pub fn network_failure<'a>(&self, exchanges: impl IntoIterator<Item = &'a HttpExchange>, since: f64, now: f64) -> Option<String> {
        let exchanges: Vec<_> = exchanges.into_iter().filter(|e| e.request.started_at >= since).collect();
        for (index, rule) in self.expect.as_ref()?.requests.iter().enumerate() {
            let mut hits: Vec<_> = exchanges.iter().copied().filter(|e| rule.matches(e)).collect();
            hits.sort_by(|a,b| a.request.started_at.total_cmp(&b.request.started_at).then(a.id.cmp(&b.id)));
            for (i, e) in hits.into_iter().enumerate() {
                let expected = if i == 0 { rule.retry_status.unwrap_or(rule.status) } else { rule.status };
                let status = rule.outcome(e,now);
                if status == "Pending" { continue; }
                let problem = if i >= rule.count as usize + usize::from(rule.retry_status.is_some()) {
                    "Unexpected extra request".into()
                } else if let Ok(code) = status.parse::<u16>() {
                    if code == expected { continue; }
                    format!("HTTP {code}")
                } else { status };
                return Some(format!("{} #{} · {problem}",rule.method,index+1));
            }
        }
        None
    }

    pub(crate) fn request_outcome(&self, e: &HttpExchange, now: f64) -> Option<String> {
        self.expect.as_ref()?.requests.iter().find(|rule| rule.matches(e)).map(|rule| rule.outcome(e,now))
    }

    pub(crate) fn check_json(&self, run: &mut Value, exchanges: &[bh_core::types::HttpExchange]) {
        let Some(expect) = &self.expect else { return };
        for (index, rule) in expect.requests.iter().enumerate() {
            for (side, fields) in [("request", &rule.request_json), ("response", &rule.response_json)] {
                if fields.is_empty() { continue; }
                let mut count = 0;
                let mut matches = true;
                for exchange in exchanges.iter().filter(|e| rule.matches(e)) {
                    if rule.retry_status.is_some() && exchange.response.as_ref().is_some_and(|r| Some(r.status) == rule.retry_status) {
                        continue;
                    }
                    let body = if side == "request" { exchange.request.body.as_ref() }
                        else { exchange.response.as_ref().and_then(|r| r.body.as_ref()) };
                    let Some(json) = body.filter(|b| !b.truncated && !b.is_binary)
                        .and_then(|b| serde_json::from_str::<Value>(&b.text).ok()) else { continue };
                    count += 1;
                    matches &= fields.iter().all(|(path, value)| json.pointer(path) == Some(value));
                }
                run["jsonChecks"][index.to_string()][side] = json!((count == rule.count).then_some(matches));
            }
        }
    }

    pub fn review(&self, run: &mut Value) {
        if !run.is_object() {
            return;
        }
        let steps = run["steps"].as_array().map(Vec::as_slice).unwrap_or_default();
        let mut checks = vec![];
        for (kind, label, expected) in [("await", "Visible controls", self.visible), ("assert", "Text matches", self.text)] {
            if expected == 0 { continue; }
            let mut passed = 0;
            let mut failed = false;
            for step in steps.iter().filter(|s| s["kind"] == kind) {
                passed += u64::from(step["status"] == "pass");
                failed |= step["status"] == "fail";
            }
            let actual = (failed || passed >= expected as u64).then_some(passed);
            checks.push(Check::new("UI", label, expected, actual, !failed && passed == expected as u64));
        }
        if let Some(exercise) = self.exercise {
            let proof = &run["androidExercise"];
            let expected = json!(exercise);
            checks.push(Check::new("Recovery", "Android state", expected.as_str().unwrap(), proof["kind"].as_str(),
                proof["kind"] == expected && proof["verified"] == true));
            checks.push(Check::new("Recovery", "Process health", "Healthy", proof["health"].as_str(), proof["health"] == "Healthy"));
        }
        let hits = run["guard"].as_array().map_or(0, Vec::len);
        if self.guarded || hits > 0 {
            let monitored = run["guard"].is_array() || run["baseline"]["verifiedAfter"].is_boolean();
            checks.push(Check::count("HTTP", "Protected attempts", 0, monitored.then_some(hits as u64)));
        }
        if let Some(expect) = &self.expect {
            checks.push(Check::new("UI", "Scenario revision", "Current", run["runContext"]["testRevision"].as_str()
                .map(|r| if r == self.revision { "Current" } else { "Changed" }), run["runContext"]["testRevision"] == self.revision));
            expect.evaluate(run, steps, &mut checks);
        }
        let baseline = &run["baseline"];
        if self.draft {
            for (boundary, suffix) in [("before", "start"), ("after", "end")] {
                let state = &baseline["draft"][boundary];
                for (layer, key, label) in [("SQL", "orders", "Orders"), ("SQL", "outbox", "Outbox"),
                    ("Queue", "pending", "Pending"), ("Queue", "enqueued", "Enqueued")] {
                    checks.push(Check::count(layer, &format!("{label} · {suffix}"), 0, state[key].as_u64()));
                }
            }
        }
        if self.simulation {
            checks.push(Check::verified("HTTP", "Simulation verified", &baseline["simulation"]["verified"]));
        }
        if self.outbox {
            let db = &run["androidOutbox"];
            for (key, label, expected) in [("before", "Outbox · start", 0), ("during", "In flight", 1), ("after", "Outbox · end", 0)] {
                checks.push(Check::count("SQLite", label, expected, db[key].as_u64()));
            }
            checks.push(Check::verified("SQLite", "Outbox verified", &db["verified"]));
            if self.restart_client {
                checks.push(Check::verified("Recovery", "App relaunched", &db["relaunched"]));
            }
        }
        if let Some(spec) = &self.delivery {
            spec.evaluate(run, &mut checks);
        }
        let failed = checks.iter().any(|c| c.status == "failed");
        let missing = checks.iter().any(|c| c.status == "missing");
        run["businessChecks"] = json!(checks);
        let required = self.expect.is_some() || self.simulation || self.outbox || run["guard"].is_array();
        if run["ok"] == true && (failed || (missing && required)) {
            run["ok"] = json!(false);
            run["failed"] = json!(run["failed"].as_u64().unwrap_or(0) + 1);
            if let Some(steps) = run["steps"].as_array_mut() {
                let reason = if failed { "Business expectation failed" } else { "Business evidence incomplete" };
                steps.push(json!({"kind":"business", "status":"fail", "index":steps.len(), "reason":reason}));
            }
            run["businessIncomplete"] = json!(!failed);
        }
    }
}

impl Delivery {
    fn evaluate(&self, run: &Value, checks: &mut Vec<Check>) {
        let data = &run["delivery"];
        let queue = &data["externalQueue"];
        let recovery = &data["recovery"];
        let final_key = if self.restart_receiver { "afterRecovery" } else { "afterRetry" };
        let messages = if self.restart_receiver { 1 } else { 2 };
        checks.extend([
            Check::count("Queue", "Observation window (ms)", self.observe_ms, data["observedMs"].as_u64()),
            Check::count("SQL", "Orders · start", 0, data["before"].as_u64()),
            Check::count("SQL", "Committed orders", 1, data["committed"].as_u64()),
            Check::count("SQL", "Orders · end", 1, data[final_key].as_u64()),
            Check::count("Queue", "Pending", 0, queue["pending"].as_u64()),
            Check::count("Queue", "Acknowledged", messages, queue["acknowledged"].as_u64()),
            Check::count("Queue", "Enqueued", messages, queue["enqueued"].as_u64()),
            Check::verified("Queue", "Delivery verified", &data["verified"]),
        ]);
        if let Some(min) = self.retry_after_ms {
            for (label, value) in [("Android retry", &data["blockedAfterMs"]), ("Queue retry", &queue["retryAfterMs"])] {
                let ms = value.as_u64();
                checks.push(Check::new("Recovery", label, format!("{min}–{} ms", self.observe_ms), ms.map(|n| format!("{n} ms")),
                    ms.is_some_and(|n| (min..=self.observe_ms).contains(&n))));
            }
            checks.push(Check::count("Recovery", "Retry writes", 0, queue["retryWrites"].as_u64()));
        }
        if self.restart_receiver || self.recover_after_commit {
            let (key, code) = if self.restart_receiver { ("receiverExitCode", 87) } else { ("workerExitCode", 86) };
            checks.push(Check::count("Recovery", "First exit code", code, recovery[key].as_u64()));
            checks.push(Check::count("Recovery", "Pending at exit", 1, recovery["pendingAtExit"].as_u64()));
            checks.push(Check::count("Recovery", "Recovery writes", 0, recovery["recoveryWrites"].as_u64()));
            checks.push(Check::count("Recovery", "Acknowledged after", 1, recovery["acknowledgedAfter"].as_u64()));
        }
        if self.restart_receiver {
            checks.push(Check::verified("Recovery", "Receipt via lookup", &run["baseline"]["simulation"]["viaStatus"]));
        }
        if self.restart_after_ack {
            let at_exit = &recovery["afterAck"];
            checks.push(Check::count("Recovery", "Second exit code", 88, at_exit["receiverExitCode"].as_u64()));
            checks.push(Check::count("Recovery", "Second exit · orders", 1, at_exit["rows"].as_u64()));
            checks.push(Check::count("Recovery", "Second exit · pending", 0, at_exit["pending"].as_u64()));
            checks.push(Check::count("Recovery", "Second exit · ack", 1, at_exit["acknowledged"].as_u64()));
            let lookups = at_exit["interruptedLookups"].as_u64();
            checks.push(Check::new("Recovery", "Interrupted lookups", "≥ 1", lookups, lookups.is_some_and(|n| n > 0)));
        }
    }
}

impl Expect {
    fn evaluate(&self, run: &Value, steps: &[Value], checks: &mut Vec<Check>) {
        if !self.label_checks.is_empty() {
            let audit = &run["accessibility"];
            let count = audit["unnamed"].as_u64().filter(|n| *n > 0 || audit["missing"] == 0);
            checks.push(Check::count("UI", "Unnamed controls", 0, count));
        }
        for (key, label, limit) in [
            ("cpuPercent", "App CPU (%)", self.max_cpu_percent.map(f64::from)),
            ("peakRssBytes", "App peak RSS (bytes)", self.max_rss_bytes.map(|n| n as f64)),
            ("latePercent", "App late frames (%)", self.max_late_percent.map(f64::from)),
        ] {
            if let Some(max) = limit {
                let value = run["resources"][key].as_f64().filter(|n| *n >= 0.0);
                checks.push(Check::new("UI", label, format!("≤ {max}"), value, value.is_some_and(|n| n <= max)));
            }
        }
        if let Some(limit) = self.within_ms {
            let duration = run["durationMs"].as_f64().filter(|n| *n >= 0.0);
            checks.push(Check::new("UI", "Scenario time", format!("≤ {limit} ms"), duration.map(|n| format!("{n} ms")),
                duration.is_some_and(|n| n <= limit as f64)));
        }
        if let Some(spec) = &self.sqlite {
            let db = &run["runContext"]["sqlite"];
            let matches = db["database"] == spec.database && db["table"] == spec.table;
            let before = &db["before"];
            let reading = matches && (before.is_u64() || before == "missing");
            let rows = |v: &Value| if v == "missing" { "No database".to_owned() } else { v.to_string() };
            checks.push(Check::new("SQLite", "Rows · start", rows(&spec.before), reading.then(|| rows(before)), *before == spec.before));
            let after = &db["after"];
            let reading = matches && (after.is_u64() || after == "missing");
            checks.push(Check::new("SQLite", "Rows · end", spec.after, reading.then(|| rows(after)), after.as_u64() == Some(spec.after)));
        }
        if let Some(count) = self.sqlite.as_ref().and_then(|db| db.matches) {
            checks.push(Check::count("SQLite", "Matching rows", count, run["runContext"]["sqlite"]["matches"].as_u64()));
        }
        let captured = run["trafficTruncated"] != true;
        for (index, rule) in self.requests.iter().enumerate() {
            let mut statuses = Vec::new();
            for line in steps.iter().filter_map(|s| s["requests"].as_array()).flatten().filter_map(Value::as_str) {
                let mut parts = line.splitn(3, ' ');
                if parts.next() == Some(&rule.method) && parts.next() == Some(&rule.path) {
                    let raw = parts.next().unwrap_or_default();
                    statuses.push(raw.parse::<u16>().ok().filter(|n| (100..=599).contains(n))
                        .map_or_else(|| transport_error(raw).into(), |code| format!("HTTP {code}")));
                }
            }
            for (side, label, fields) in [("request", "Request", &rule.request_json), ("response", "Response", &rule.response_json)] {
                if !fields.is_empty() {
                    let observed = if captured { &run["jsonChecks"][index.to_string()][side] } else { &Value::Null };
                    checks.push(Check::verified("HTTP", &format!("{label} JSON #{}", index + 1), observed));
                }
            }
            let label = format!("{} #{}", rule.method, index + 1);
            let seen = statuses.len();
            let success = format!("HTTP {}", rule.status);
            let (expected, actual, matched) = if let Some(retry) = rule.retry_status {
                let expected = format!("HTTP {retry} → {success}");
                let actual = if seen > 2 { format!("{seen} requests") } else { statuses.join(" → ") };
                let matched = expected == actual;
                (expected, actual, matched)
            } else {
                let same = statuses.iter().all(|s| Some(s) == statuses.first());
                let status = statuses.first().filter(|_| same).map_or("Mixed", String::as_str);
                (format!("{success} × {}",rule.count), format!("{status} × {seen}"), status == success && seen == rule.count as usize)
            };
            checks.push(Check::new("HTTP", &label, expected, (captured && seen > 0).then_some(actual), matched));
        }
        if !self.screens.is_empty() {
            let mut names = Vec::new();
            let mut segments = BTreeSet::new();
            let mut scoped = captured;
            for step in steps {
                if let Some(views) = step["screens"].as_array().filter(|v| !v.is_empty()) {
                    scoped &= views.len() == 1 && step["screenSegment"].as_u64().is_some_and(|s| s > 0);
                    segments.insert(step["screenSegment"].as_u64());
                    names.extend(views.iter().filter_map(Value::as_str));
                }
            }
            let observed = (scoped && !names.is_empty()).then(|| if segments.len() != 1 { "Split session" }
                else if names == self.screens { "In order" } else { "Different" });
            checks.push(Check::new("Events", "Screen sequence", "In order", observed, observed == Some("In order")));
        }
    }
}
