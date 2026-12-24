use bh_engine::{replay_json, replay_recording, yaml, Verdict};
use std::process::Command;

const PLAN: &str = include_str!("traces/quantity-plan.yaml");

#[test]
fn yaml_and_json_traces_and_the_cli_agree() {
    let yaml = yaml::trace(include_str!("traces/cart.yaml")).unwrap();
    let expected = replay_json(include_bytes!("traces/cart.json")).unwrap();
    assert_eq!(replay_json(yaml.as_bytes()).unwrap(), expected);
    let cli = Command::new(env!("CARGO_BIN_EXE_bh-engine"))
        .args(["replay", "tests/traces/cart.yaml"])
        .output()
        .unwrap();
    assert!(cli.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&cli.stdout).unwrap(),
        serde_json::json!(expected)
    );
}

#[test]
fn a_standalone_yaml_plan_supports_conditions_shared_actions_and_typed_text() {
    let plan = yaml::plan(PLAN).unwrap();
    let result =
        replay_recording(include_bytes!("traces/quantity-recording.json"), Some(plan)).unwrap();
    assert_eq!(
        (result.verdict, result.skipped, result.confirmed),
        (Verdict::Pass, 1, 2)
    );
    assert!(replay_recording(
        include_bytes!("traces/cart.json"),
        Some(yaml::plan(PLAN).unwrap())
    )
    .is_err());
    let cli = Command::new(env!("CARGO_BIN_EXE_bh-engine"))
        .args([
            "replay",
            "tests/traces/quantity-recording.json",
            "--plan",
            "tests/traces/quantity-plan.yaml",
        ])
        .output()
        .unwrap();
    assert_eq!(cli.status.code(), Some(0));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&cli.stdout).unwrap(),
        serde_json::json!(result)
    );
}

#[test]
fn malformed_or_ambiguous_yaml_never_silently_changes_a_check() {
    for text in [
        "a: 1\na: 2",
        "a: 1\n---\nb: 2",
        "a: &x 1\nb: *x",
        "x: !unsupported hello",
        "a: 0.1",
        "true: bad-key",
    ] {
        assert!(yaml::trace(text).is_err(), "{text}");
    }
    assert!(yaml::trace(&format!("{}0{}", "[".repeat(90), "]".repeat(90))).is_err());
    for text in [
        PLAN.replace("tap: dismiss", "tap: dismiss\n    run: update"),
        PLAN.replace("into: quantity", "into: 15"),
        PLAN.replace("type: \"2\"", "type: 2"),
    ] {
        assert!(yaml::plan(&text).is_err());
    }
}

#[test]
fn canonical_format_is_stable_and_preserves_order_checks_and_shared_flows() {
    let order: bh_engine::Trace = serde_json::from_str(include_str!("traces/order.json")).unwrap();
    for mut p in [
        order.plan,
        bh_engine::yaml::plan(include_str!("traces/quantity-plan.yaml")).unwrap(),
    ] {
        p.name = "Cart #1: \"new\"".into();
        p.steps[0].note = Some("First line\nCheck: true".into());
        let formatted = bh_engine::yaml::write_plan(&p).unwrap();
        let restored = bh_engine::yaml::plan(&formatted).unwrap();
        assert_eq!(serde_json::json!(restored), serde_json::json!(p));
        assert_eq!(bh_engine::yaml::write_plan(&restored).unwrap(), formatted);
    }
}
