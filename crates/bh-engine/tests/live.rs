use bh_engine::{drive, replay, yaml, Ack, Action, Driver, Facts, Plan, Verdict};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::process::Command;
use std::time::Instant;

struct Device {
    states: VecDeque<Facts>,
    taps: Vec<String>,
    uncertain: bool,
}

fn device(states: Vec<Value>) -> Device {
    Device {
        states: states
            .into_iter()
            .map(|v| serde_json::from_value(v).unwrap())
            .collect(),
        taps: vec![],
        uncertain: false,
    }
}

impl Driver for Device {
    fn preflight(&mut self, plan: &Plan) -> Result<(), String> {
        if plan
            .compile()?
            .iter()
            .any(|step| !matches!(step.action, Action::Tap(_)))
        {
            return Err("Unsupported input".into());
        }
        Ok(())
    }
    fn observe(&mut self, _: Instant) -> Result<Facts, String> {
        self.states.pop_front().ok_or("Disconnected".into())
    }
    fn send(&mut self, action: &Action, _: Instant) -> Result<Ack, String> {
        let Action::Tap(id) = action else { panic!() };
        self.taps.push(id.clone());
        if self.uncertain {
            Err("Input timed out".into())
        } else {
            Ok(Ack::Confirmed)
        }
    }
}

fn plan() -> Plan {
    yaml::plan(
        r#"
name: Check out
mode: regression
before: {quantity: 1}
steps:
  - tap: add
    expect: {quantity: 2, total: 100}
  - tap: dismiss
    when: {prompt: true}
  - tap: checkout
    before: {total: 100}
expect: {payment: true}
"#,
    )
    .unwrap()
}

fn initial() -> Value {
    json!({"quantity":1,"payment":false})
}
fn ready() -> Value {
    json!({"quantity":2,"total":100,"prompt":false})
}

#[test]
fn a_forbidden_state_fails_before_retry_and_survives_replay() {
    let source = r#"
name: Retry the catalog
mode: regression
before: {screen: Ready}
steps:
  - tap: lookup
    reject: {screen: Empty, status: 500}
    expect: {screen: Retry}
  - tap: retry
expect: {screen: Item}
"#;
    let p = yaml::plan(source).unwrap();
    let canonical = yaml::write_plan(&p).unwrap();
    let mut driver = device(vec![
        json!({"screen":"Ready"}),
        json!({"screen":"Empty","status":500}),
        json!({"screen":"Retry","status":500}),
        json!({"screen":"Item"}),
    ]);
    let mut run = drive(yaml::plan(&canonical).unwrap(), &mut driver).unwrap();
    assert_eq!(driver.taps, ["lookup"]);
    assert_eq!(run.decision.verdict, Verdict::Fail);
    assert_eq!(run.decision.step, Some(1));
    assert!(run.diagnostic.is_none());
    run.trace.attempts[0]
        .observations
        .push(bh_engine::Observation {
            at_ms: 20,
            facts: driver.states.pop_front().unwrap(),
        });
    assert_eq!(replay(&run.trace).unwrap(), run.decision);

    let mut driver = device(vec![
        json!({"screen":"Ready"}),
        json!({"screen":"Retry","status":500}),
        json!({"screen":"Item"}),
    ]);
    assert_eq!(
        drive(yaml::plan(source).unwrap(), &mut driver)
            .unwrap()
            .decision
            .verdict,
        Verdict::Pass
    );
    let mut driver = device(vec![json!({"screen":"Ready"}), json!({"screen":"Empty"})]);
    let unknown = drive(yaml::plan(source).unwrap(), &mut driver).unwrap();
    assert_eq!(unknown.decision.verdict, Verdict::Inconclusive);
    assert_eq!(driver.taps, ["lookup"]);
}

#[test]
fn polls_for_explicit_outcomes_without_resending_input() {
    let mut driver = device(vec![
        initial(),
        json!({"quantity":2,"total":50}),
        ready(),
        json!({"payment":false}),
        json!({"payment":true}),
    ]);
    let result = drive(plan(), &mut driver).unwrap();
    assert_eq!(driver.taps, ["add", "checkout"]);
    assert_eq!(result.decision.skipped, 1);
    assert_eq!(result.decision.verdict, Verdict::Pass);
    assert_eq!(replay(&result.trace).unwrap(), result.decision);
    assert!(result
        .trace
        .attempts
        .iter()
        .all(|a| a.observations.len() == 2));
}

#[test]
fn checks_all_capabilities_before_observation_or_input() {
    let mut driver = device(vec![initial()]);
    let plan = yaml::plan(include_str!("traces/quantity-plan.yaml")).unwrap();
    assert_eq!(drive(plan, &mut driver).unwrap_err(), "Unsupported input");
    assert!(driver.taps.is_empty());
    assert_eq!(driver.states.len(), 1);
    let result = Command::new(env!("CARGO_BIN_EXE_bh-engine"))
        .args([
            "live",
            "tests/traces/quantity-plan.yaml",
            "--serial",
            "emulator-5554",
            "--app",
            "dev.example",
        ])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(3));
    assert!(String::from_utf8(result.stdout)
        .unwrap()
        .contains("only supports taps"));
}

#[test]
fn unknown_input_is_inspected_once_and_never_retried() {
    let mut driver = device(vec![initial(), ready(), json!({"payment":true})]);
    driver.uncertain = true;
    let result = drive(plan(), &mut driver).unwrap();
    assert_eq!(result.diagnostic.as_deref(), Some("Input timed out"));
    assert_eq!(driver.taps, ["add"]);
    assert_eq!(result.trace.attempts[0].observations.len(), 1);
    assert_eq!(driver.states.len(), 1);
    assert_eq!(result.decision.verdict, Verdict::Inconclusive);
}

#[test]
fn missing_evidence_blocks_the_next_action_and_starting_at_goal_blocks_all_input() {
    let mut driver = device(vec![initial(), json!({"quantity":2})]);
    let result = drive(plan(), &mut driver).unwrap();
    assert_eq!(result.decision.verdict, Verdict::Inconclusive);
    assert_eq!(result.diagnostic.as_deref(), Some("Disconnected"));
    assert_eq!(driver.taps, ["add"]);
    let mut driver = device(vec![json!({"quantity":1,"payment":true})]);
    assert_eq!(
        drive(plan(), &mut driver).unwrap().decision.verdict,
        Verdict::Fail
    );
    assert!(driver.taps.is_empty());
}

#[test]
fn a_negative_step_cannot_advance_after_its_deadline() {
    let mut driver = device(vec![initial(), json!({"quantity":2,"total":50}), ready()]);
    let mut p = plan();
    p.deadline_ms = 80;
    let result = drive(p, &mut driver).unwrap();
    assert_eq!(result.decision.verdict, Verdict::Fail);
    assert_eq!(driver.taps, ["add"]);
    assert_eq!(driver.states.len(), 1);
}

#[test]
fn stopping_after_a_confirmed_tap_preserves_evidence_and_blocks_the_next_input() {
    let mut driver = device(vec![initial(), ready(), json!({"payment":true})]);
    let mut checks = 0;
    let result = bh_engine::drive_until_stopped(plan(), &mut driver, || {
        checks += 1;
        checks > 1
    })
    .unwrap();
    assert_eq!(driver.taps, ["add"]);
    assert_eq!(result.trace.attempts[0].observations.len(), 1);
    assert!(!result.trace.complete);
    assert_eq!(result.decision.verdict, Verdict::Inconclusive);
}
