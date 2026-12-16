use crate::store::{AgentStore, ReqQuery, StatusFilter};
use serde_json::{Value, json};

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

pub fn pick(value: &Value, path: &str) -> Option<String> {
    let mut at = value;
    for key in path.split('.').filter(|k| !k.is_empty()) {
        at = match key.parse::<usize>() {
            Ok(index) if at.is_array() => at.get(index)?,
            _ => at.get(key)?,
        };
    }
    text(at)
}

fn from_db(store: &AgentStore, serial: &str, app: &str, db: &str, sql: &str) -> Result<String, String> {
    store.pull_database(serial, app, Some(db))?;
    let path = store.database_path(serial, app, db).ok_or(format!("{db} was not pulled"))?;
    let conn = bh_db::open_snapshot(std::path::Path::new(&path)).map_err(|e| e.to_string())?;
    let result = bh_db::run_query(&conn, sql).map_err(|e| e.to_string())?;
    result.rows.first().and_then(|row| row.first()).and_then(text).ok_or(format!("no rows in {db}"))
}

fn from_response(store: &AgentStore, serial: &str, request: &str, path: &str) -> Result<String, String> {
    let query = ReqQuery { status: StatusFilter::All, search: Some(request.to_string()), host: None, since_id: 0, limit: 20, serial: Some(serial.to_string()).filter(|s| !s.is_empty()) };
    store
        .query_requests(&query)
        .iter()
        .filter_map(|e| e.response.as_ref()?.body.as_ref())
        .filter_map(|body| serde_json::from_str::<Value>(&body.text).ok())
        .find_map(|body| pick(&body, path))
        .ok_or(format!("no captured response of {request} has {path}"))
}

pub fn resolve(store: &AgentStore, serial: &str, app: &str, vars: &Value) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for (name, value) in vars.as_object().into_iter().flatten() {
        let resolved = match value {
            Value::Object(rule) => {
                let field = |key: &str| rule.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
                let label = field("live").unwrap_or(name);
                let found = match (field("db"), field("sql"), field("request"), field("pick")) {
                    (Some(db), Some(sql), _, _) => from_db(store, serial, app, db, sql),
                    (_, _, Some(request), Some(path)) => from_response(store, serial, request, path),
                    _ => Err("needs db and sql, or request and pick".to_string()),
                };
                found.map_err(|e| format!("{name} ({label}): {e}"))?
            }
            other => text(other).unwrap_or_default(),
        };
        out.insert(name.clone(), json!(resolved));
    }
    Ok(Value::Object(out))
}

pub fn requests_since(store: &AgentStore, from_ms: f64, serial: Option<&str>) -> Vec<(f64, String)> {
    let query = ReqQuery { status: StatusFilter::All, search: None, host: None, since_id: 0, limit: 2000, serial: serial.map(String::from) };
    let mut out: Vec<(f64, String)> = store
        .query_requests(&query)
        .iter()
        .filter(|e| e.request.started_at >= from_ms)
        .map(|e| {
            let status = e.response.as_ref().map_or_else(|| e.error.clone().unwrap_or_else(|| "pending".into()), |r| r.status.to_string());
            (e.request.started_at, format!("{} {} {status}", e.request.method, e.request.path))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

pub fn attach_requests(run: &mut Value, requests: &[(f64, String)]) {
    let end = run["startedAt"].as_f64().unwrap_or(0.0) + run["durationMs"].as_f64().unwrap_or(0.0);
    let Some(steps) = run["steps"].as_array_mut() else { return };
    let starts: Vec<f64> = steps.iter().map(|s| s["startedAt"].as_f64().unwrap_or(f64::MAX)).collect();
    for (i, step) in steps.iter_mut().enumerate() {
        let to = starts.get(i + 1).copied().unwrap_or(end).max(starts[i]);
        let inside: Vec<&String> = requests.iter().filter(|(at, _)| *at >= starts[i] && (*at < to || (i + 1 == starts.len() && *at <= to))).map(|(_, r)| r).collect();
        if !inside.is_empty() {
            step["requests"] = json!(inside);
        }
    }
}

pub fn has_live(vars: &Value) -> bool {
    vars.as_object().is_some_and(|vars| vars.values().any(Value::is_object))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::AgentLimits;
    use bh_core::types::{BodyCapture, HttpRequest, HttpResponse, Timing, TrafficEvent};

    fn store() -> AgentStore {
        AgentStore::new(AgentLimits::default())
    }

    #[test]
    fn a_path_picks_into_objects_and_arrays() {
        let body = json!({ "items": [{ "id": 42, "name": "Ana" }] });
        assert_eq!(pick(&body, "items.0.id").as_deref(), Some("42"));
        assert_eq!(pick(&body, "items.0.name").as_deref(), Some("Ana"));
        assert_eq!(pick(&body, "items.3.id"), None);
    }

    #[test]
    fn each_request_lands_on_the_step_that_was_running() {
        let mut run = json!({ "startedAt": 1000.0, "durationMs": 300.0, "steps": [
            { "index": 0, "startedAt": 1000.0 },
            { "index": 1, "startedAt": 1100.0 },
            { "index": 2, "startedAt": 1200.0 },
        ]});
        let requests = vec![(1050.0, "GET /a 200".to_string()), (1150.0, "POST /orders 403".to_string()), (1160.0, "GET /b 200".to_string()), (1300.0, "GET /c 200".to_string()), (1400.0, "GET /late 200".to_string())];
        attach_requests(&mut run, &requests);
        assert_eq!(run["steps"][0]["requests"], json!(["GET /a 200"]));
        assert_eq!(run["steps"][1]["requests"], json!(["POST /orders 403", "GET /b 200"]));
        assert_eq!(run["steps"][2]["requests"], json!(["GET /c 200"]));
    }

    #[test]
    fn a_live_value_comes_from_the_device_database() {
        let path = std::env::temp_dir().join(format!("bh-lab-data-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE clients(id TEXT, debt INTEGER); INSERT INTO clients VALUES ('C-1', 0), ('C-2', 50);")
            .unwrap();
        let store = store();
        let local = path.to_string_lossy().into_owned();
        store.set_db_puller(move |_, _, _| Ok(json!({ "local_path": local.clone() })));
        let vars = json!({
            "client": { "live": "with debt", "db": "app.db", "sql": "select id from clients where debt > 0" },
            "qty": "2",
        });
        assert!(has_live(&vars));
        assert_eq!(resolve(&store, "emu", "com.app", &vars).unwrap(), json!({ "client": "C-2", "qty": "2" }));
        let none = json!({ "client": { "live": "blocked", "db": "app.db", "sql": "select id from clients where debt > 99" } });
        assert_eq!(resolve(&store, "emu", "com.app", &none).unwrap_err(), "client (blocked): no rows in app.db");
        assert!(!has_live(&json!({ "qty": "2" })));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_live_value_comes_from_a_captured_response() {
        let store = store();
        let request = HttpRequest {
            method: "GET".into(),
            url: "https://api.dev/v1/customers?page=1".into(),
            host: "api.dev".into(),
            path: "/v1/customers".into(),
            headers: vec![],
            body: None,
            started_at: 1.0,
            routed: Default::default(),
        };
        store.tag_exchange(1, "emu");
        store.ingest_traffic(&TrafficEvent::ExchangeStarted { id: 1, request });
        let body = BodyCapture { mime: Some("application/json".into()), size: 0, wire_size: None, truncated: false, text: r#"{"items":[{"id":"C-9"}]}"#.into(), is_binary: false, data_b64: None };
        let response = HttpResponse { status: 200, headers: vec![], body: Some(body), ended_at: 2.0 };
        store.ingest_traffic(&TrafficEvent::ExchangeCompleted { id: 1, response, timing: Timing::default(), protocol: "h2".into() });
        let vars = json!({ "client": { "request": "/v1/customers", "pick": "items.0.id" } });
        assert_eq!(resolve(&store, "emu", "com.app", &vars).unwrap(), json!({ "client": "C-9" }));
        assert!(resolve(&store, "other", "com.app", &vars).is_err());
        let missing = json!({ "client": { "request": "/v1/orders", "pick": "id" } });
        assert!(resolve(&store, "emu", "com.app", &missing).unwrap_err().contains("/v1/orders"));
    }
}
