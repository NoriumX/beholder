use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub fn classify(run: &Value) -> Option<&'static str> {
    if run["ok"] != false {
        return None;
    }
    let steps = run["steps"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if !steps.is_empty() && steps.iter().all(|s| s["status"] == "skip") {
        return None;
    }
    if run["guard"].as_array().is_some_and(|hits| !hits.is_empty())
        || run["baseline"]["verifiedAfter"] == false
    {
        return Some("unknown");
    }
    if run["signIn"].is_string() {
        return Some("setup");
    }
    let Some(step) = steps
        .iter()
        .find(|s| matches!(s["status"].as_str(), Some("error" | "fail")))
    else {
        return Some("unknown");
    };
    if step["kind"] == "prepare" {
        return Some("setup");
    }
    let reason = step["reason"].as_str().unwrap_or_default();
    if reason.starts_with("argent android helper is unavailable")
        || reason.starts_with("the UI tree was unreadable")
        || (reason.starts_with("could not read the UI tree:") && reason.contains("UiAutomation"))
    {
        return Some("driver");
    }
    if step["kind"] == "assert"
        && step["status"] == "fail"
        && reason.starts_with("element matched ")
        && reason.contains(" but its text was ")
        && reason.contains(" (wanted to equal ")
    {
        return Some("product");
    }
    Some("unknown")
}

pub fn diagnose(run: &mut Value) {
    if let Some(class) = classify(run) {
        run["failureClass"] = json!(class);
    }
}

pub fn revision(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

pub fn file_revision(path: &std::path::Path) -> std::io::Result<String> {
    let mut digest = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}

pub fn review(mut run: Value, current: Option<&str>) -> Value {
    if run.is_object() {
        diagnose(&mut run);
        if let (Some(current), Some(previous)) =
            (current, run["runContext"]["testRevision"].as_str())
        {
            run["revisionMatches"] = json!(previous == current);
        }
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_revisions_cover_the_entire_file() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert_eq!(
            file_revision(&path).unwrap(),
            revision(include_str!("../../Cargo.toml"))
        );
    }

    #[test]
    fn triage_separates_mismatches_from_preparation_and_unreadable_screens() {
        let mut run = json!({"ok":false,"steps":[{"kind":"prepare","status":"error"}]});
        assert_eq!(classify(&run), Some("setup"));
        run["steps"][0] =
            json!({"kind":"tap","status":"error","reason":"the UI tree was unreadable after 5s"});
        assert_eq!(classify(&run), Some("driver"));
        run["steps"][0] = json!({"kind":"assert","status":"fail","reason":"target not found"});
        assert_eq!(classify(&run), Some("unknown"));
        run["steps"][0]["reason"] =
            json!(r#"element matched id="price" but its text was "50" (wanted to equal "100")"#);
        assert_eq!(classify(&run), Some("product"));
        run["signIn"] = json!(".argent/e2e/sign-in.yaml");
        assert_eq!(classify(&run), Some("setup"));
        run["baseline"] = json!({"verifiedAfter":false});
        assert_eq!(classify(&run), Some("unknown"));
        run["steps"][0]["status"] = json!("skip");
        assert_eq!(classify(&run), None);
        assert_eq!(classify(&json!({"ok":true})), None);
    }

    #[test]
    fn a_ui_automation_connection_failure_is_a_driver_issue_even_during_an_assertion() {
        let error = "could not read the UI tree: java.util.concurrent.ExecutionException: java.lang.IllegalStateException: Cannot call disconnect() while connecting UiAutomation";
        let run = json!({"ok":false,"steps":[{"kind":"assert","status":"fail","reason":error},{"kind":"tap","status":"skip"}]});
        assert_eq!(classify(&run), Some("driver"));
    }

    #[test]
    fn historical_runs_preserve_verdict_and_only_match_the_recorded_revision() {
        let run = json!({"ok":true,"runContext":{"testRevision":revision("first")}});
        assert_eq!(
            review(run.clone(), Some(&revision("first")))["revisionMatches"],
            true
        );
        let old = review(run, Some(&revision("second")));
        assert_eq!(old["revisionMatches"], false);
        assert_eq!(old["ok"], true);
        assert!(review(json!({"ok":true}), Some("x"))["revisionMatches"].is_null());
        assert!(review(Value::Null, None).is_null());
    }
}
