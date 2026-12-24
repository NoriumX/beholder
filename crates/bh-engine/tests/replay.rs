use bh_engine::{replay_json, Verdict};
use serde_json::{json, Value};
use std::process::Command;

fn cart() -> Value {
    serde_json::from_str(include_str!("traces/cart.json")).unwrap()
}

fn verdict(trace: &Value) -> Verdict {
    replay_json(&serde_json::to_vec(trace).unwrap())
        .unwrap()
        .verdict
}

#[test]
fn cli_and_embedded_engine_agree_on_the_two_false_passes_and_control() {
    for (file, code) in [("cart", 0), ("already-met", 1), ("split", 1)] {
        let path = format!("tests/traces/{file}.json");
        let decision = replay_json(&std::fs::read(&path).unwrap()).unwrap();
        let process = Command::new(env!("CARGO_BIN_EXE_bh-engine"))
            .args(["replay", &path])
            .output()
            .unwrap();
        assert_eq!(process.status.code(), Some(code));
        assert_eq!(
            serde_json::from_slice::<Value>(&process.stdout).unwrap(),
            json!(decision)
        );
    }
}

#[test]
fn an_ensure_can_already_be_satisfied_but_a_regression_needs_input() {
    let mut t = cart();
    t["plan"]["before"] = json!({"ready":true});
    t["initial"] = json!({"ready":true,"quantity":2,"total":100});
    t["attempts"] = json!([]);
    assert_eq!(verdict(&t), Verdict::Fail);
    t["plan"]["mode"] = json!("ensure");
    assert_eq!(verdict(&t), Verdict::Pass);
}

#[test]
fn missing_late_partial_and_uncertain_observations_cannot_pass() {
    let mut t = cart();
    t["attempts"][0]["ack"] = json!("unknown");
    let another = cart()["attempts"][0].clone();
    t["attempts"].as_array_mut().unwrap().push(another);
    assert_eq!(verdict(&t), Verdict::Inconclusive);
    for partial in [
        json!([]),
        json!([{"atMs":3101,"facts":{"quantity":2,"total":100}}]),
        json!([{"atMs":150,"facts":{"quantity":2}}]),
    ] {
        t = cart();
        t["attempts"][0]["observations"] = partial;
        assert_eq!(verdict(&t), Verdict::Inconclusive);
    }
    t = cart();
    t["complete"] = json!(false);
    assert_eq!(verdict(&t), Verdict::Inconclusive);
}

#[test]
fn optional_steps_require_explicit_evidence_and_flows_are_bounded() {
    let mut t = cart();
    t["plan"]["steps"] = json!([{"action":{"run":"increment"}}]);
    t["plan"]["flows"] = json!({"increment":[{"when":{"prompt":true},"action":{"tap":"dismiss"}},{"action":{"tap":"add"}}]});
    assert_eq!(verdict(&t), Verdict::Inconclusive);
    t["initial"]["prompt"] = json!(false);
    let d = replay_json(t.to_string().as_bytes()).unwrap();
    assert_eq!((d.verdict, d.skipped, d.confirmed), (Verdict::Pass, 1, 1));
    assert_eq!(d.alignment, [None, Some(1)]);
    t["initial"]["prompt"] = json!(true);
    assert_eq!(verdict(&t), Verdict::Fail);
    assert!(replay_json(t.to_string().as_bytes()).unwrap().alignment.is_empty());
    t["attempts"].as_array_mut().unwrap().insert(0, json!({
        "atMs": 10, "action": {"tap": "dismiss"}, "ack": "confirmed",
        "observations": [{"atMs":20,"facts":{"prompt":false}}]
    }));
    let taken = replay_json(t.to_string().as_bytes()).unwrap();
    assert_eq!(taken.verdict, Verdict::Pass);
    assert_eq!(taken.alignment, [Some(1), Some(2)]);
    t["plan"]["flows"]["increment"] = json!([{"action":{"run":"increment"}}]);
    assert!(replay_json(t.to_string().as_bytes()).is_err());
}

#[test]
fn no_missing_wrong_duplicate_or_unacknowledged_action_can_pass() {
    for ack in ["rejected", "confirmed"] {
        let mut t = cart();
        t["attempts"][0]["ack"] = json!(ack);
        if ack == "confirmed" {
            t["attempts"][0]["action"] = json!({"tap":"other"});
        }
        assert_eq!(verdict(&t), Verdict::Fail);
    }
    let mut t = cart();
    let duplicate = t["attempts"][0].clone();
    t["attempts"].as_array_mut().unwrap().push(duplicate);
    assert_eq!(verdict(&t), Verdict::Fail);
    t["attempts"] = json!([]);
    assert_eq!(verdict(&t), Verdict::Fail);
    t["complete"] = json!(false);
    assert_eq!(verdict(&t), Verdict::Inconclusive);
}

#[test]
fn invalid_inputs_are_rejected_without_echoing_trace_data() {
    let mut t = cart();
    t["attempts"][0]["observations"][1]["atMs"] = json!(80);
    assert!(replay_json(t.to_string().as_bytes()).is_err());
    t["private-field"] = json!("hidden");
    assert!(!replay_json(t.to_string().as_bytes())
        .unwrap_err()
        .contains("private-field"));
    assert!(replay_json(&vec![0; bh_engine::LIMIT + 1]).is_err());
    t = cart();
    t["version"] = json!(2);
    assert!(replay_json(t.to_string().as_bytes()).is_err());
}
