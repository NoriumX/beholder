use crate::store::{AgentStore, ReqQuery, StatusFilter};
use serde_json::{Map, Value, json};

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

pub fn attach_traffic(store: &AgentStore, run: &mut Value, serial: Option<&str>, app: Option<&str>, from_ms: f64, to_ms: f64, business: Option<&crate::lab_catalog::Business>) {
    let Some(serial) = serial.filter(|s| !s.is_empty()) else { return };
    if run["device"].as_str().is_some_and(|device| device != serial) {
        return;
    }
    let query = ReqQuery { status: StatusFilter::All, search: None, host: None, since_id: 0, limit: 2000, serial: Some(serial.into()) };
    let options = store.screenmap_options();
    let matching = options.app.is_empty() || Some(options.app.as_str()) == app;
    let mut requests = Vec::new();
    let mut mocked = Vec::new();
    let mut screens = Vec::new();
    let mut previous = None;
    let mut segment = 0;
    let scoped = run["device"] == serial && app.is_some_and(|app| !app.is_empty());
    let mut exchanges = store.query_requests(&query);
    if exchanges.len() == query.limit && exchanges.iter().all(|e| e.request.started_at >= from_ms) {
        run["trafficTruncated"] = json!(true);
    }
    exchanges.retain(|e| (from_ms..=to_ms).contains(&e.request.started_at));
    if let Some(checks) = business.filter(|_| scoped) {
        let first = run["steps"][0]["startedAt"].as_f64().unwrap_or(f64::MAX);
        let end = run["startedAt"].as_f64().unwrap_or_default() + run["durationMs"].as_f64().unwrap_or_default();
        exchanges.retain(|e| (first..=end).contains(&e.request.started_at));
        checks.check_json(run, &exchanges);
    }
    exchanges.reverse();
    exchanges.sort_by(|a, b| a.request.started_at.total_cmp(&b.request.started_at));
    for exchange in exchanges {
        let status = business.filter(|_| scoped).and_then(|checks| checks.request_outcome(&exchange, to_ms));
        let request = exchange.request;
        let at = request.started_at;
        let status = status.unwrap_or_else(|| exchange.response.map_or_else(|| exchange.error.unwrap_or_else(|| "pending".into()), |r| r.status.to_string()));
        let line = format!("{} {} {status}", request.method, request.path);
        if let Some(id) = request.routed.as_ref().and_then(|r| r.route_id.strip_prefix("mock:")) {
            mocked.push((at, (line.clone(), id.to_string())));
        }
        requests.push((at, line));
        if !matching {
            continue;
        }
        let Some(batch) = bh_screenmap::signal_batch(&request, &options.rule) else { continue };
        let views = bh_screenmap::kept(batch.views, &options.ignore);
        let sequence = match (scoped, batch.single_session, views.as_slice()) {
            (true, Some(session), [(time, _)]) if *time > 0.0 => {
                if !previous.is_some_and(|(id, last, received)| {
                    id == session && *time > last && *time - last <= bh_screenmap::GAP_MS && at > received
                }) {
                    segment += 1;
                }
                previous = Some((session, *time, at));
                Some(segment)
            }
            _ => {
                previous = None;
                None
            }
        };
        screens.extend(views.into_iter().map(|(_, name)| (at, (name, sequence))));
    }
    attach_requests(run, &requests);
    for_step(run, &mocked, |step, answers| {
        step["mocks"] = answers.iter().map(|(line, id)| (line.clone(), json!(id))).collect::<Map<_, _>>().into();
    });
    for_step(run, &screens, |step, views| {
        step["screens"] = json!(views.iter().map(|(name, _)| name).collect::<Vec<_>>());
        if let [(_, Some(segment))] = views {
            step["screenSegment"] = json!(segment);
        }
    });
}

pub fn attach_requests(run: &mut Value, requests: &[(f64, String)]) {
    for_step(run, requests, |step, lines| step["requests"] = json!(lines));
}

fn for_step<T>(run: &mut Value, events: &[(f64, T)], mut attach: impl FnMut(&mut Value, &[&T])) {
    let end = run["startedAt"].as_f64().unwrap_or(0.0) + run["durationMs"].as_f64().unwrap_or(0.0);
    let Some(steps) = run["steps"].as_array_mut() else { return };
    let starts: Vec<f64> = steps.iter().map(|s| s["startedAt"].as_f64().unwrap_or(f64::MAX)).collect();
    for (i, step) in steps.iter_mut().enumerate() {
        let to = starts.get(i + 1).copied().unwrap_or(end).min(end);
        let inside: Vec<_> = events.iter().filter(|(at, _)| *at >= starts[i] && (*at < to || (i + 1 == starts.len() && *at <= to))).map(|(_, r)| r).collect();
        if !inside.is_empty() {
            attach(step, &inside);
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
    fn lab_links_screen_signals_by_arrival_on_the_selected_device_only() {
        let store = store();
        store.set_screenmap_options(|| bh_screenmap::Options {
            app: "dev.sample".into(), ignore: vec!["Ignore".into()], ..Default::default()
        });
        for (id, serial, at, name) in [(1, "one", 9., "Old"), (2, "two", 13., "Other"), (3, "one", 15., "Review"), (4, "one", 16., "Ignore"), (5, "one", 19., "Late")] {
            let text = json!({"events":[{"event_type":"screen_viewed","time":4000,"event_properties":{"title":name}}]}).to_string();
            let request = HttpRequest {
                method: "POST".into(), host: "api2.amplitude.com".into(), path: "/2/httpapi".into(),
                url: "https://api2.amplitude.com/2/httpapi?private".into(), headers: vec![], started_at: at, routed: Default::default(),
                body: Some(BodyCapture { mime: None, size: 0, wire_size: None, truncated: false, text, is_binary: false, data_b64: None }),
            };
            store.tag_exchange(id, serial);
            store.ingest_traffic(&TrafficEvent::ExchangeStarted { id, request });
        }
        let report = json!({"device":"one","startedAt":8,"durationMs":12,"steps":[{"startedAt":8},{"startedAt":15}]});
        let audit = |serial, app| {
            let mut run = report.clone();
            attach_traffic(&store, &mut run, serial, Some(app), 10., 18., None);
            run
        };
        let run = audit(Some("one"), "dev.sample");
        assert_eq!(run["steps"][0], report["steps"][0]);
        assert_eq!(run["steps"][1]["screens"], json!(["Review"]));
        assert_eq!(run["steps"][1]["requests"], json!(["POST /2/httpapi pending", "POST /2/httpapi pending"]));
        assert!(audit(Some("one"), "dev.other")["steps"][1]["screens"].is_null());
        assert_eq!(audit(None, "dev.sample"), report);
        assert_eq!(audit(Some("two"), "dev.sample"), report);
    }

    #[test]
    fn a_mocked_answer_names_its_mock() {
        let store = store();
        for (id, at, path, routed) in [(1, 12., "/v1/payments", Some("mock:payment-fails")), (2, 13., "/v1/orders", Some("orders")), (3, 14., "/v1/cart", None)] {
            let request = HttpRequest {
                method: "GET".into(), host: "qa.example.test".into(), path: path.into(), url: format!("https://qa.example.test{path}"),
                headers: vec![], started_at: at, body: None,
                routed: routed.map(|id| bh_core::types::RoutedTo { route_id: id.into(), target: "x".into() }),
            };
            store.tag_exchange(id, "one");
            store.ingest_traffic(&TrafficEvent::ExchangeStarted { id, request });
        }
        let mut run = json!({"device":"one","startedAt":10,"durationMs":10,"steps":[{"startedAt":10}]});
        attach_traffic(&store, &mut run, Some("one"), None, 10., 20., None);
        assert_eq!(run["steps"][0]["mocks"], json!({ "GET /v1/payments pending": "payment-fails" }));
        assert_eq!(run["steps"][0]["requests"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn navigation_requires_individual_ordered_signals_in_one_device_session() {
        let store = store();
        store.set_screenmap_options(|| bh_screenmap::Options { ignore: vec!["Hidden".into()], ..Default::default() });
        let view = |name: &str, time: u64, session: i64| json!({
            "event_type":"screen_viewed", "time":time, "session_id":session, "event_properties":{"title":name}
        });
        let events = [
            vec![view("A", 1, 123456)], vec![view("B", 2, 123456)], vec![view("C", 3, 987654)],
            vec![view("B", 2, 987654)], vec![view("Hidden", 3, 987654)], vec![view("A", 4, 987654)],
            vec![view("B", 5, 987654), view("C", 6, 987654)], vec![view("A", 7, 987654)],
            vec![view("B", 8, -1)], vec![view("C", 9, 987654)], vec![view("A", 70000, 987654)],
        ];
        let steps: Vec<_> = (0..events.len()).map(|i| json!({"startedAt":i})).collect();
        for (i, batch) in events.into_iter().enumerate() {
            let request = HttpRequest {
                method: "POST".into(), host: "api2.amplitude.com".into(), path: "/2/httpapi".into(),
                url: String::new(), headers: vec![], started_at: i as f64, routed: Default::default(),
                body: Some(BodyCapture::from_bytes(json!({"events":batch}).to_string().as_bytes(), None, 4096)),
            };
            store.tag_exchange(i as u64 + 1, "one");
            store.ingest_traffic(&TrafficEvent::ExchangeStarted { id: i as u64 + 1, request });
        }
        let mut run = json!({"device":"one","startedAt":0,"durationMs":12,"steps":steps});
        attach_traffic(&store, &mut run, Some("one"), Some("dev.sample"), 0., 12., None);
        let segments: Vec<_> = run["steps"].as_array().unwrap().iter().map(|s| &s["screenSegment"]).collect();
        assert_eq!(json!(segments), json!([1,1,2,3,null,4,null,5,null,6,7]));
        assert_eq!(run["steps"][6]["screens"], json!(["B","C"]));
        assert!(!run.to_string().contains("123456"));
        assert!(!run.to_string().contains("987654"));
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
