use bh_engine::{replay_json, Decision, Verdict::*};
use serde_json::{json, Value};

fn trace() -> Value {
    let mut value: Value = serde_json::from_str(include_str!("traces/order.json")).unwrap();
    value["attempts"][0]["effects"]["after"]["rows"] = json!(1);
    value
}

fn check(t: &Value) -> Decision {
    replay_json(t.to_string().as_bytes()).unwrap()
}

#[test]
fn delayed_commit_requires_a_receipt_and_ignores_background_traffic() {
    let mut t = trace();
    let result = check(&t);
    assert_eq!(result.verdict, Pass);
    let row = &result.timeline[0];
    assert_eq!(
        (
            row.observed,
            row.attempts,
            row.accepted,
            row.committed,
            row.linked
        ),
        (1, 1, 1, Some(1), true)
    );
    t["attempts"][0]["effects"]["requests"]
        .as_array_mut()
        .unwrap()
        .pop();
    let result = check(&t);
    assert_eq!(result.verdict, Fail);
    assert_eq!(result.timeline[0].attempts, 0);
    assert!(!result.timeline[0].linked);
}

#[test]
fn a_green_screen_cannot_hide_an_incomplete_or_stale_order() {
    for (path, value, verdict) in [
        ("/after/rows", json!(2), Fail),
        ("/after/rows", json!(0), Fail),
        ("/before/rows", json!(1), Fail),
        ("/before/orderId", json!("other"), Inconclusive),
        ("/after", Value::Null, Inconclusive),
        ("/after/atMs", json!(3101), Inconclusive),
        ("/after/atMs", json!(120), Inconclusive),
        ("/app", json!("other"), Inconclusive),
        ("/complete", json!(false), Inconclusive),
        ("/requests/2/receipt", Value::Null, Inconclusive),
        ("/requests/2/receipt/orderId", json!("other"), Inconclusive),
        ("/requests/2/receipt/accepted", json!(false), Fail),
        ("/requests/2/receipt/atMs", json!(1500), Inconclusive),
    ] {
        let mut t = trace();
        *t["attempts"][0]["effects"].pointer_mut(path).unwrap() = value;
        assert_eq!(check(&t).verdict, verdict, "{path}");
    }
}

#[test]
fn retries_require_one_receipt_one_commit_and_explicit_idempotency() {
    let mut t = trace();
    let events = t["attempts"][0]["effects"]["requests"]
        .as_array_mut()
        .unwrap();
    events.push(events[2].clone());
    assert_eq!(check(&t).verdict, Fail);
    t["plan"]["steps"][0]["order"]["idempotent"] = json!(true);
    assert_eq!(check(&t).verdict, Pass);
    t["attempts"][0]["effects"]["requests"][3]["receipt"]["id"] = json!("another");
    assert_eq!(check(&t).verdict, Fail);
    t["plan"]["steps"][0]["order"]["noise"] = json!(["/orders"]);
    assert!(replay_json(t.to_string().as_bytes()).is_err());
}

#[test]
fn matching_orders_cannot_be_hidden_by_a_step_boundary() {
    for at in [99, 1421] {
        let mut t = trace();
        let events = t["attempts"][0]["effects"]["requests"]
            .as_array_mut()
            .unwrap();
        let mut extra = events[2].clone();
        extra["atMs"] = json!(at);
        events.push(extra);
        let result = check(&t);
        assert_eq!(result.verdict, Inconclusive);
        assert!(!result.timeline[0].linked);
    }
}

#[test]
fn a_receipt_for_the_checked_order_on_another_request_cannot_pass() {
    for id in [json!("accepted-1"), json!("accepted-2")] {
        let mut t = trace();
        let events = &mut t["attempts"][0]["effects"]["requests"];
        events[1]["receipt"] = events[2]["receipt"].clone();
        events[1]["receipt"]["id"] = id;
        let result = check(&t);
        assert_eq!(result.verdict, Inconclusive);
        assert!(!result.timeline[0].linked);
    }
}

#[test]
fn background_receipts_cannot_reuse_the_linked_id_or_hide_an_unknown_post() {
    let mut t = trace();
    let requests = &mut t["attempts"][0]["effects"]["requests"];
    requests[1]["receipt"] = requests[2]["receipt"].clone();
    requests[1]["receipt"]["orderId"] = json!("cart-13");
    assert_eq!(check(&t).verdict, Inconclusive);
    t["attempts"][0]["effects"]["requests"][1]["receipt"]["id"] = json!("accepted-13");
    assert_eq!(check(&t).verdict, Pass);
    t["attempts"][0]["effects"]["requests"][1]["orderId"] = Value::Null;
    assert_eq!(check(&t).verdict, Inconclusive);
}

#[test]
fn a_receipt_cannot_confirm_two_orders_even_across_steps() {
    let mut t = trace();
    let mut step = t["plan"]["steps"][0].clone();
    let mut attempt = t["attempts"][0].clone();
    step["order"]["id"] = json!("cart-43");
    attempt["atMs"] = json!(1600);
    attempt["observations"] = json!([{"atMs":2100,"facts":{"screen":"Paid"}}]);
    let effects = &mut attempt["effects"];
    effects["before"] = json!({"atMs":1500,"orderId":"cart-43","rows":0});
    effects["after"] = json!({"atMs":2000,"orderId":"cart-43","rows":1});
    effects["requests"] = json!([{"atMs":1700,"method":"POST","path":"/orders","orderId":"cart-43",
        "receipt":{"atMs":1800,"orderId":"cart-43","id":"accepted-1","accepted":true}}]);
    t["plan"]["steps"].as_array_mut().unwrap().push(step);
    t["attempts"].as_array_mut().unwrap().push(attempt);
    let result = check(&t);
    assert_eq!(result.verdict, Inconclusive);
    assert_eq!(result.step, Some(2));
    assert!(!result.timeline[1].linked);
    t["attempts"][1]["effects"]["requests"][0]["receipt"]["id"] = json!("accepted-2");
    assert_eq!(check(&t).verdict, Pass);
    let mut early = t.clone();
    early["attempts"][0]["effects"]["requests"][1]["orderId"] = json!("cart-43");
    assert_eq!(check(&early).verdict, Inconclusive);
    t = serde_json::from_str(&t.to_string().replace("cart-43", "cart-42")).unwrap();
    assert_eq!(check(&t).verdict, Fail);
}

#[test]
fn live_ui_only_never_silently_drops_an_order_check() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_bh-engine"))
        .args([
            "live",
            "-",
            "--serial",
            "emulator-5554",
            "--app",
            "dev.example.cart",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = result;
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(trace()["plan"].to_string().as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.code(), Some(3));
    assert!(String::from_utf8(result.stdout)
        .unwrap()
        .contains("HTTP and SQLite"));
}
