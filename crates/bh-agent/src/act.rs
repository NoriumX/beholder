use crate::AgentStore;
use bh_engine::argent::Argent;
use bh_engine::effects::{Effects, OrderCheck, Receipt, Request, RowCount};
use bh_engine::{drive, replay, Driver, Observation, Plan};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    serial: String,
    pkg: String,
    tap: String,
    field: String,
    before: String,
    expect: String,
    order: Option<Order>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Order {
    id: String,
    db: String,
    host: String,
    path: String,
}

struct Reservation<'a>(&'a AgentStore, &'a str);

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.0.finish_lab_run(self.1);
    }
}

fn rows(store: &AgentStore, input: &Input, order: &Order) -> Result<u64, String> {
    if order.db.starts_with('.')
        || !order
            .db
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || order.db.is_empty()
    {
        return Err("Choose a database filename".into());
    }
    let pulled = store.pull_database(&input.serial, &input.pkg, Some(&order.db))?;
    let path = pulled["local_path"]
        .as_str()
        .ok_or("No fresh database snapshot")?;
    let db = bh_db::open_snapshot_rw(Path::new(path)).map_err(|e| e.to_string())?;
    db.query_row(
        "SELECT count(*) FROM orders WHERE order_id = ?1",
        [&order.id],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

fn captured(store: &AgentStore, input: &Input) -> bool {
    let focus = store.focus();
    focus["capture"] == true
        && focus["app"] == input.pkg
        && focus["target"]
            .as_str()
            .and_then(|s| s.split_whitespace().next())
            == Some(&input.serial)
}

fn observe(
    store: &AgentStore,
    input: &Input,
    order: &Order,
    start: u64,
    after: Option<RowCount>,
) -> Effects {
    let entries = store.observed_requests(&input.serial, start, 501);
    let mut complete = entries.len() < 501 && captured(store, input);
    let mut requests = Vec::new();
    for entry in entries {
        if entry["host"] != order.host {
            continue;
        }
        let Some(exchange) = entry["id"].as_u64().and_then(|id| store.request_detail(id)) else {
            complete = false;
            continue;
        };
        let req = exchange.request;
        let body = req
            .body
            .filter(|b| !b.truncated && !b.is_binary)
            .and_then(|b| serde_json::from_str::<Value>(&b.text).ok());
        let order_id = body.and_then(|v| v["orderId"].as_str().map(str::to_string));
        let path = req
            .path
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .to_string();
        if path == order.path && req.method == "POST" && order_id.is_none() {
            complete = false;
        }
        let receipt = exchange.response.and_then(|response| {
            let data = response.body.filter(|b| !b.truncated && !b.is_binary)?;
            let body: Value = serde_json::from_str(&data.text).ok()?;
            Some(Receipt {
                at_ms: (response.ended_at as u64).saturating_sub(start),
                order_id: body["orderId"].as_str()?.into(),
                id: body["receiptId"].as_str()?.into(),
                accepted: (200..300).contains(&response.status) && body["accepted"].as_bool()?,
            })
        });
        requests.push(Request {
            at_ms: (req.started_at as u64).saturating_sub(start),
            method: req.method,
            path,
            order_id,
            receipt,
        });
    }
    Effects {
        app: input.pkg.clone(),
        complete,
        requests,
        before: Some(RowCount {
            at_ms: 0,
            order_id: order.id.clone(),
            rows: 0,
        }),
        after,
    }
}

fn plan(input: &Input) -> Result<Plan, String> {
    if input.before == input.expect || input.field.trim().is_empty() {
        return Err("Specify a field and two distinct text values".into());
    }
    let key = format!("text.{}", input.field);
    serde_json::from_value(json!({
        "name":"Inspect one action","mode":"regression","deadlineMs":5000,
        "before":{(key.clone()):input.before},"steps":[{"action":{"tap":input.tap}}],
        "expect":{(key):input.expect}
    }))
    .map_err(|e| e.to_string())
}

pub fn execute(store: &AgentStore, args: Value) -> Result<Value, String> {
    let input: Input = serde_json::from_value(args).map_err(|e| e.to_string())?;
    if !store.lab_runs_allowed() {
        return Err("Lab runs are disabled".into());
    }
    let mut driver = Argent::new(&input.serial, &input.pkg)?;
    let plan = plan(&input)?;
    driver.preflight(&plan)?;
    store.try_start_lab_run(
        Some(&input.serial),
        json!({"phase":"act","exclusive":input.order.is_some()}),
    )?;
    let _reservation = Reservation(store, &input.serial);
    if let Some(order) = &input.order {
        if !captured(store, &input)
            || !order.path.starts_with('/')
            || order.id.trim().is_empty()
            || order.host.trim().is_empty()
        {
            return Err(
                "Select the app and start capture on this emulator before auditing an order".into(),
            );
        }
        if rows(store, &input, order)? != 0 {
            return Err("The order existed before input".into());
        }
    }
    if store.lab_run_stopped(&input.serial) || !store.lab_runs_allowed() {
        return Err("Lab run stopped".into());
    }
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64;
    let start = Instant::now();
    let mut result = drive(plan, &mut driver)?;
    if let (Some(order), Some(attempt)) = (&input.order, result.trace.attempts.first_mut()) {
        let until = start + Duration::from_millis(attempt.at_ms + result.trace.plan.deadline_ms);
        result.trace.plan.steps[0].order = Some(OrderCheck {
            app: input.pkg.clone(),
            id: order.id.clone(),
            path: order.path.clone(),
            idempotent: false,
            noise: vec![],
        });
        let after = rows(store, &input, order).map(|rows| RowCount {
            at_ms: start.elapsed().as_millis() as u64,
            order_id: order.id.clone(),
            rows,
        });
        match after {
            Ok(snapshot) => {
                if attempt.ack == bh_engine::Ack::Confirmed && result.trace.complete {
                    match driver.observe(until) {
                        Ok(facts) => attempt.observations.push(Observation {
                            at_ms: start.elapsed().as_millis() as u64,
                            facts,
                        }),
                        Err(e) => {
                            result.trace.complete = false;
                            result.diagnostic = Some(e);
                        }
                    }
                }
                attempt.effects = Some(observe(store, &input, order, epoch, Some(snapshot)));
            }
            Err(e) => {
                result.trace.complete = false;
                result.diagnostic = Some(e);
            }
        }
        result.decision = replay(&result.trace)?;
    }
    Ok(json!(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> Value {
        json!({"serial":"emulator-5554","pkg":"dev.example","tap":"add","field":"total","before":"1","expect":"2","order":{"id":"test","host":"example.invalid","db":"cart.db","path":"/orders"}})
    }

    #[test]
    fn no_action_with_a_busy_device_missing_capture_or_missing_grant() {
        let store = AgentStore::new(crate::AgentLimits::default());
        assert!(execute(&store, input()).unwrap_err().contains("disabled"));
        store.set_lab_runner(|| true, |_| Ok(()));
        store
            .try_start_lab_run(Some("emulator-5554"), json!({}))
            .unwrap();
        assert!(execute(&store, input()).unwrap_err().contains("already"));
        store.finish_lab_run("emulator-5554");
        assert!(execute(&store, input()).unwrap_err().contains("capture"));
        assert_eq!(store.active_lab_runs(), 0);
    }

    #[test]
    fn capture_matches_the_serial_host_and_receipt_without_copying_payloads() {
        use bh_core::types::{BodyCapture, HttpRequest, HttpResponse, Timing, TrafficEvent};
        let store = AgentStore::new(crate::AgentLimits::default());
        let input: Input = serde_json::from_value(input()).unwrap();
        let order = input.order.as_ref().unwrap();
        store.set_target(Some(input.serial.clone()), None);
        store.set_focus_app(Some(input.pkg.clone()));
        store.set_capture(true);
        let body = |v: Value| {
            Some(BodyCapture::from_bytes(
                v.to_string().as_bytes(),
                Some("application/json".into()),
                1000,
            ))
        };
        for (id, serial, host) in [
            (1, input.serial.as_str(), order.host.as_str()),
            (2, "other", &order.host),
            (3, input.serial.as_str(), "other.invalid"),
        ] {
            store.tag_exchange(id, serial);
            store.ingest_traffic(&TrafficEvent::ExchangeStarted {
                id,
                request: HttpRequest {
                    method: "POST".into(),
                    url: "https://example.invalid/orders".into(),
                    host: host.into(),
                    path: "/orders?private=1".into(),
                    headers: vec![],
                    body: body(json!({"orderId":"test","extra":"discard"})),
                    started_at: 1015.,
                    routed: None,
                },
            });
            store.ingest_traffic(&TrafficEvent::ExchangeCompleted {
                id,
                response: HttpResponse {
                    status: 201,
                    headers: vec![],
                    body: body(json!({"orderId":"test","receiptId":"receipt","accepted":true})),
                    ended_at: 1050.,
                },
                timing: Timing::default(),
                protocol: "http".into(),
            });
        }
        let audit = observe(&store, &input, order, 1000, None);
        assert!(audit.complete);
        assert_eq!(audit.requests.len(), 1);
        let request = &audit.requests[0];
        assert_eq!(request.path, "/orders");
        assert_eq!(request.at_ms, 15);
        let receipt = request.receipt.as_ref().unwrap();
        assert!(receipt.accepted);
        assert_eq!(receipt.at_ms, 50);
        assert!(!json!(audit).to_string().contains("discard"));
        store.set_capture(false);
        assert!(!observe(&store, &input, order, 1000, None).complete);
    }

    #[test]
    fn scopes_counts_to_one_order_and_refuses_database_paths() {
        let store = AgentStore::new(crate::AgentLimits::default());
        let mut input: Input = serde_json::from_value(input()).unwrap();
        let mut order = input.order.take().unwrap();
        let dir = std::env::temp_dir().join(format!(
            "bh-act-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let db = rusqlite::Connection::open(&dir).unwrap();
        db.execute_batch(
            "CREATE TABLE orders(order_id TEXT); INSERT INTO orders VALUES('test'),('other');",
        )
        .unwrap();
        let path = dir.clone();
        store.set_db_puller(move |_, _, _| Ok(json!({"local_path":path})));
        assert_eq!(rows(&store, &input, &order).unwrap(), 1);
        order.id = "missing".into();
        assert_eq!(rows(&store, &input, &order).unwrap(), 0);
        order.db = "../other".into();
        assert!(rows(&store, &input, &order).is_err());
        drop(db);
        std::fs::remove_file(dir).unwrap();
    }
}
