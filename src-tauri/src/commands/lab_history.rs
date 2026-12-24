use crate::state::AgentState;
use bh_agent::lab::baseline::revision;
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SAMPLES: usize = 2000;

fn sample(line: &[u8]) -> Option<Value> {
    let entry: Value = serde_json::from_slice(line).ok()?;
    let context = &entry["runContext"];
    let layout = &context["layout"];
    let driver = &context["driver"];
    let present = |v: &Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
    let verified = entry["baselineVerified"] == true
        && present(&context["fixture"]) && present(&entry["serviceProfile"]);
    let comparable = [
        &entry["device"],
        &context["testRevision"],
        &context["apk"],
        &driver["name"],
        &driver["version"],
    ]
    .into_iter()
    .all(present)
        && ["width", "height", "densityDpi"]
            .iter()
            .all(|k| layout[*k].as_u64().is_some_and(|v| v > 0));
    let profile = (comparable && entry["baselineVerified"] != false).then(|| revision(&json!([
        entry["device"], context, entry["cleanInstall"], entry["serviceProfile"], entry["capture"], verified
    ]).to_string()));
    let start = context["appStart"].as_str().filter(|s| matches!(*s, "warm" | "cold"));
    let test = entry["test"].as_str()?;
    let scenario = entry["scenario"].as_str()?;
    let scope = if scenario.starts_with("catalog/") {
        let path = Path::new(test);
        let folder = path.parent()?;
        if path.file_name()? != "plan.yaml" {
            return None;
        }
        if bh_routes::share::is_uuid(folder.file_name()?.to_str()?) {
            folder.parent()?.to_str()?
        } else {
            folder.to_str()?
        }
    } else {
        test
    };
    Some(json!({
        "scenario":scenario, "row":entry["row"].as_str()?, "scope":scope,
        "at":entry["at"].as_u64()?, "ms":entry["ms"].as_u64()?, "ok":entry["ok"].as_bool()?,
        "revision":context["testRevision"].as_str(), "profile":profile,
        "appStart":start, "cleanInstall":entry["cleanInstall"].as_bool(),
        "scenarioAt":entry["scenarioAt"].as_u64(), "scenarioMs":entry["scenarioMs"].as_u64(),
        "requests":entry["requests"].as_u64(),
        "cpuPercent":entry["resources"]["cpuPercent"].as_f64().filter(|v| *v >= 0.0),
        "peakRssBytes":entry["resources"]["peakRssBytes"].as_u64().filter(|v| *v > 0),
        "blocked":entry["incomplete"] == true || matches!(entry["failureClass"].as_str(), Some("setup" | "driver")),
        "verified":verified, "partial":!verified || !present(&context["activeBundle"])
    }))
}

fn recent(mut file: impl Read + Seek) -> std::io::Result<Vec<Value>> {
    let size = file.seek(SeekFrom::End(0))?;
    let start = size.saturating_sub(MAX_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(size - start).read_to_end(&mut bytes)?;
    let mut lines = bytes.split(|b| *b == b'\n');
    if start > 0 {
        lines.next();
    }
    let mut result = lines
        .rev()
        .filter(|line| line.len() <= 16384)
        .filter_map(sample)
        .take(MAX_SAMPLES)
        .collect::<Vec<_>>();
    result.sort_by_key(|v| std::cmp::Reverse(v["at"].as_u64()));
    Ok(result)
}

fn read(dir: &Path) -> Result<Vec<Value>, String> {
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    let path = root.join("runs/history.jsonl");
    match path.canonicalize() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Ok(actual) if actual == path && actual.is_file() => (),
        _ => return Err("Expected a history file inside the current Lab folder.".into()),
    }
    std::fs::File::open(path)
        .and_then(recent)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn lab_history(
    agent: tauri::State<'_, AgentState>,
    dir: String,
) -> Result<Vec<Value>, String> {
    let root = agent
        .store
        .lab_path()
        .filter(|p| p == Path::new(&dir))
        .ok_or("Lab folder changed")?;
    tauri::async_runtime::spawn_blocking(move || read(&root))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn entry(at: u64) -> Value {
        json!({
            "at":at, "ms":100, "ok":true, "test":"case.yaml", "scenario":"case.yaml", "row":"case.yaml",
            "device":"private-device", "vars":{"input":"do-not-return"},
            "runContext":{"testRevision":"revision", "apk":"build", "layout":{"width":360,"height":720,"densityDpi":320},
                "driver":{"name":"argent","version":"1"}}
        })
    }

    #[test]
    fn newest_first_skips_partial_lines_and_never_returns_payloads_or_device_names() {
        let input = format!("{}\ninvalid\n{}\n{{", entry(1), entry(3));
        let rows = recent(Cursor::new(input)).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["at"], 3);
        assert_eq!(rows[0]["partial"], true);
        assert_eq!(rows[0]["profile"], rows[1]["profile"]);
        let text = json!(rows).to_string();
        for field in ["private-device", "do-not-return", "build"] {
            assert!(!text.contains(field));
        }
        let long = format!("{}\n{}", "x".repeat(MAX_BYTES as usize), entry(9));
        assert_eq!(recent(Cursor::new(long)).unwrap().len(), 1);
    }

    #[test]
    fn only_verified_pins_and_fixtures_make_a_full_comparison() {
        let mut v = entry(10);
        v["runContext"]["activeBundle"] = json!("bundle");
        v["runContext"]["fixture"] = json!("demo");
        v["serviceProfile"] = json!("v1");
        let project = |v: &Value| sample(v.to_string().as_bytes()).unwrap();
        let legacy = project(&v);
        assert_eq!(legacy["partial"], true);
        v["baselineVerified"] = json!(true);
        let verified = project(&v);
        assert_eq!(verified["verified"], true);
        assert_eq!(verified["partial"], false);
        assert_ne!(verified["profile"], legacy["profile"]);
        v["runContext"]["fixture"] = json!("other");
        assert_ne!(verified["profile"], project(&v)["profile"]);
        v["baselineVerified"] = json!(false);
        assert!(project(&v)["profile"].is_null());
        v["baselineVerified"] = json!(true);
        v["serviceProfile"] = Value::Null;
        assert_eq!(project(&v)["verified"], false);
    }

    #[test]
    fn separates_launch_and_service_profiles_and_only_exports_summary_fields() {
        let mut v = entry(10);
        v["runContext"]["appStart"] = json!("warm");
        v["serviceProfile"] = json!("redacted");
        v["scenarioAt"] = json!(22);
        v["scenarioMs"] = json!(70);
        v["requests"] = json!(0);
        v["resources"] = json!({"cpuPercent": 0.0, "peakRssBytes": 8192, "pid": "redacted"});
        v["cleanInstall"] = json!(false);
        let project = |v: &Value| sample(v.to_string().as_bytes()).unwrap();
        let first = project(&v);
        assert_eq!(first["appStart"], "warm");
        assert_eq!(first["scenarioAt"], 22);
        assert_eq!(first["scenarioMs"], 70);
        assert_eq!(first["requests"], 0);
        assert_eq!(first["cpuPercent"], 0.0);
        assert_eq!(first["peakRssBytes"], 8192);
        assert!(!first.to_string().contains("redacted"));
        for (path, value) in [("/runContext/appStart", json!("cold")), ("/serviceProfile", json!("other")), ("/cleanInstall", json!(true))] {
            let mut other = v.clone();
            *other.pointer_mut(path).unwrap() = value;
            assert_ne!(first["profile"], project(&other)["profile"]);
        }
        v["failureClass"] = json!("driver");
        assert_eq!(project(&v)["blocked"], true);
    }

    #[test]
    fn separates_different_devices_builds_and_catalog_scopes() {
        let mut v = entry(1);
        v["runContext"]["fixture"] = Value::Null;
        v["runContext"]["activeBundle"] = Value::Null;
        let project = |v: &Value| sample(v.to_string().as_bytes()).unwrap();
        let first = project(&v);
        for key in [
            "/device",
            "/runContext/apk",
            "/runContext/fixture",
            "/runContext/driver/version",
            "/runContext/activeBundle",
        ] {
            let mut next = v.clone();
            *next.pointer_mut(key).unwrap() = json!("changed");
            assert_ne!(project(&next)["profile"], first["profile"]);
        }
        v["runContext"]["apk"] = Value::Null;
        assert!(project(&v)["profile"].is_null());
        v["scenario"] = json!("catalog/cart.toml");
        v["test"] = json!(format!(
            "runs/_catalog/cart/send/scope/{}/plan.yaml",
            bh_routes::share::new_uuid()
        ));
        assert_eq!(project(&v)["scope"], "runs/_catalog/cart/send/scope");
    }
}
