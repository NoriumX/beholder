use super::{baseline, fixed_value, Delivery, Mode, Module, Scenario};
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
    within_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sqlite {
    database: String,
    table: String,
    before: Value,
    after: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    method: String,
    path: String,
    status: u16,
    count: u32,
}

impl Expect {
    pub(super) fn covers_draft(&self) -> bool {
        self.sqlite.is_some() && !self.requests.is_empty() && !self.screens.is_empty()
    }

    pub(super) fn validate(&self, module: &Module, case: &Scenario) -> Result<(), String> {
        if case.mode == Mode::Inspect && module.services().and_then(|s| s.fixture.as_ref()).is_none() {
            return Err("Business expectations need navigation or a captured fixture".into());
        }
        if self.within_ms == Some(0) || (self.within_ms.is_none() && self.sqlite.is_none() && self.requests.is_empty() && self.screens.is_empty()) {
            return Err("Declare a business check and use a positive time limit".into());
        }
        if let Some(db) = &self.sqlite {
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
    text: usize,
    guarded: bool,
    draft: bool,
    simulation: bool,
    delivery: Option<Delivery>,
    outbox: bool,
    restart_client: bool,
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
        let captured = run["trafficTruncated"] != true;
        for (index, rule) in self.requests.iter().enumerate() {
            let mut seen = 0;
            let mut statuses = BTreeSet::new();
            for line in steps.iter().filter_map(|s| s["requests"].as_array()).flatten().filter_map(Value::as_str) {
                let mut parts = line.splitn(3, ' ');
                if parts.next() == Some(&rule.method) && parts.next() == Some(&rule.path) {
                    seen += 1;
                    statuses.insert(parts.next().and_then(|s| s.parse::<u16>().ok()).filter(|n| (100..=599).contains(n)));
                }
            }
            let label = format!("{} #{}", rule.method, index + 1);
            let expected = format!("HTTP {} × {}", rule.status, rule.count);
            let actual = (captured && seen > 0).then(|| match statuses.first() {
                Some(Some(code)) if statuses.len() == 1 => format!("HTTP {code} × {seen}"),
                _ if statuses.len() > 1 => format!("Mixed × {seen}"),
                _ => format!("No response × {seen}"),
            });
            checks.push(Check::new("HTTP", &label, &expected, actual.as_deref(), seen == rule.count && statuses.len() == 1 && statuses.contains(&Some(rule.status))));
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
