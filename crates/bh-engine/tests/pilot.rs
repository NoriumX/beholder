use bh_engine::pilot::pilot;
use serde_json::{json, Value};

fn study() -> Value {
    let mut pairs = vec![];
    for layout in ["compact", "wide"] {
        for n in 1..=30 {
            let mut run = json!({"id":format!("{layout}-{n}"),"fixture":"cart-v1","durationMs":n*100,"verdict":if n%3==0 {"fail"} else {"pass"},"wrongTarget":false,"duplicateInput":false});
            let reference = run.clone();
            run["id"] = json!(format!("new-{layout}-{n}"));
            pairs.push(json!({"case":if n%3==0 {"duplicate"}else{"healthy"},"layout":layout,"candidateFirst":n%2==0,"reference":reference,"candidate":run}));
        }
    }
    json!({"version":1,"authoringMs":1000,"repairMs":500,"expected":{"healthy":"pass","duplicate":"fail"},"pairs":pairs})
}

#[test]
fn requires_thirty_alternating_pairs_on_each_layout_and_reports_nearest_rank() {
    let mut s = study();
    let report = pilot(s.to_string().as_bytes()).unwrap();
    assert!(report.blockers.is_empty());
    let layout = &report.layouts["wide"];
    assert_eq!(layout.pairs, 30);
    assert_eq!(layout.candidate.p95_ms, 2900);
    assert_eq!(layout.reference.median_ms, 1550.);
    s["pairs"][0]["candidateFirst"] = json!(true);
    s["pairs"].as_array_mut().unwrap().pop();
    s["pairs"][1]["candidate"]["fixture"] = json!("different");
    let report = pilot(s.to_string().as_bytes()).unwrap();
    assert_eq!(report.blockers.len(), 3);
}

#[test]
fn a_single_seeded_false_pass_or_wrong_input_blocks_the_candidate() {
    for (key, value) in [
        ("verdict", json!("pass")),
        ("duplicateInput", json!(true)),
        ("wrongTarget", json!(true)),
        ("wrongTarget", Value::Null),
    ] {
        let mut s = study();
        s["pairs"][2]["candidate"][key] = value;
        let report = pilot(s.to_string().as_bytes()).unwrap();
        assert!(!report.blockers.is_empty(), "{key}");
        assert_eq!(
            report.layouts["compact"].candidate.false_passes,
            usize::from(key == "verdict")
        );
    }
}

#[test]
fn absent_measurements_cannot_pass_and_duplicate_run_ids_are_invalid() {
    let mut s = study();
    s["authoringMs"] = Value::Null;
    s["pairs"][0]["reference"]["verdict"] = json!("fail");
    let report = pilot(s.to_string().as_bytes()).unwrap();
    assert_eq!(report.layouts["compact"].reference.false_failures, 1);
    assert_eq!(report.blockers.len(), 1);
    s["pairs"][1]["candidate"]["id"] = s["pairs"][0]["reference"]["id"].clone();
    assert!(pilot(s.to_string().as_bytes()).is_err());
}
