use crate::state::AgentState;
use bh_agent::lab::baseline::revision;
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SAMPLES: usize = 2000;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Campaign {
    id: String,
    slot: u32,
    total: u32,
    round: u32,
    pub mode: String,
    max_ms: Option<u64>,
}

fn valid_scope(mode: &str) -> bool {
    matches!(mode, "all" | "affected" | "failed" | "high" | "unstable" | "probes" | "stability" | "changed" | "quarantine" | "matrix")
}

impl Campaign {
    pub fn valid(&self) -> bool {
        bh_routes::share::is_uuid(&self.id) && (1..=2_000_000).contains(&self.total)
            && (1..=self.total).contains(&self.slot) && (1..=self.slot.min(100)).contains(&self.round)
            && valid_scope(&self.mode)
            && self.max_ms.is_none_or(|ms| self.mode == "stability" && ms > 0)
    }
}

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
    let campaign = serde_json::from_value::<Campaign>(entry["campaign"].clone()).ok().filter(Campaign::valid);
    let conditions = (comparable && verified).then(|| revision(&json!([
        entry["installProfile"].as_str().unwrap_or_else(|| entry["device"].as_str().unwrap_or_default()),
        entry["contract"], driver, layout, context["appStart"], context["fixture"], entry["cleanInstall"], entry["capture"], entry["serviceProfile"]
    ]).to_string()));
    let failure = entry["failureLayer"].as_str().filter(|layer| matches!(*layer, "UI"|"HTTP"|"SQL"|"SQLite"|"Events"|"Queue"|"Recovery"));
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
    let mut result = json!({
        "scenario":scenario, "row":entry["row"].as_str()?, "scope":scope,
        "at":entry["at"].as_u64()?, "ms":entry["ms"].as_u64()?, "ok":entry["ok"].as_bool()?,
        "revision":context["testRevision"].as_str(), "profile":profile,
        "appStart":start, "cleanInstall":entry["cleanInstall"].as_bool(),
        "scenarioAt":entry["scenarioAt"].as_u64(), "scenarioMs":entry["scenarioMs"].as_u64(),
        "requests":entry["requests"].as_u64(),
        "cpuPercent":entry["resources"]["cpuPercent"].as_f64().filter(|v| *v >= 0.0),
        "peakRssBytes":entry["resources"]["peakRssBytes"].as_u64().filter(|v| *v > 0),
        "failureLayer":failure,
        "blocked":entry["incomplete"] == true || matches!(entry["failureClass"].as_str(), Some("setup" | "driver")),
        "verified":verified, "partial":!verified || !present(&context["activeBundle"])
    });
    if let Some(campaign) = campaign {
        let startup = start == Some("cold") && context["activeBundle"] == context["bundleAfterLaunch"]
            && context["activeBundle"].as_str().is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        if !startup { result["partial"] = json!(true); }
        result["campaign"] = json!(campaign);
        result["conditions"] = json!(conditions);
        result["build"] = json!(context["apk"].as_str().map(|apk| revision(&json!([apk,context["activeBundle"]]).to_string())));
    }
    Some(result)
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

const CSV_HEADER: &str = "campaign,case,round,scope,outcome,build,duration_ms,layer,slot";

fn export_report(root: &Path, csv: &str) -> Result<String, String> {
    use std::io::Write;
    let mut lines = csv.lines();
    if csv.len() > MAX_BYTES as usize || lines.next() != Some(CSV_HEADER) {
        return Err("Invalid report header or size.".into());
    }
    let mut count = 0;
    for line in lines {
        count += 1;
        let cells: Vec<_> = line.split(',').collect();
        if count > MAX_SAMPLES || cells.len() != 9
            || [0,1,2,5,6,8].iter().any(|&i| cells[i].is_empty() || !cells[i].bytes().all(|b| b.is_ascii_digit()) || cells[i].parse::<u64>().is_err())
            || !valid_scope(cells[3])
            || !matches!(cells[4], "passed" | "failed" | "blocked" | "triggered" | "missed")
            || !matches!(cells[7], "none" | "UI" | "HTTP" | "SQL" | "SQLite" | "Events" | "Queue" | "Recovery")
        {
            return Err("Only anonymous campaign measurements can be exported.".into());
        }
    }
    if count == 0 { return Err("No campaign attempts to export.".into()); }
    let name = format!("lab-report-{}.csv", bh_routes::share::new_uuid());
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let path = root.join(&name);
    let mut file = options.open(&path).map_err(|e| e.to_string())?;
    if let Err(err) = file.write_all(csv.as_bytes()) {
        let _ = std::fs::remove_file(path);
        return Err(err.to_string());
    }
    Ok(name)
}

#[tauri::command]
pub fn lab_export_report(agent: tauri::State<'_, AgentState>, dir: String, csv: String) -> Result<String, String> {
    let root = agent.store.lab_path().filter(|p| p == Path::new(&dir)).ok_or("Lab folder changed")?;
    export_report(&root, &csv)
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

    #[test]
    fn export_limits_csv_to_anonymous_campaign_evidence_and_new_files() {
        let root = std::env::temp_dir().join(bh_routes::share::new_uuid());
        std::fs::create_dir(&root).unwrap();
        let row = "1,2,1,all,passed,0,120,none,1";
        let csv = format!("{CSV_HEADER}\r\n{row}\r\n");
        let first = export_report(&root, &csv).unwrap();
        assert_eq!(std::fs::read_to_string(root.join(&first)).unwrap(), csv);
        assert_ne!(first, export_report(&root, &csv).unwrap());
        for invalid in ["", "private", "=SUM(1)", "1,2,1,all,passed,0,120,none,app"] {
            assert!(export_report(&root, &format!("{CSV_HEADER}\n{invalid}\n")).is_err());
        }
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn campaign_evidence_separates_builds_and_conditions_without_exporting_raw_ids() {
        let mut v = entry(1);
        v["baselineVerified"] = json!(true);
        v["runContext"]["fixture"] = json!("pinned");
        v["serviceProfile"] = json!("services");
        v["campaign"] = json!({"id":"00000000-0000-4000-8000-000000000004","slot":1,"round":1,"total":2,"mode":"stability"});
        v["failureLayer"] = json!("Queue");
        let project = |v: &Value| sample(v.to_string().as_bytes()).unwrap();
        v["contract"] = json!("reviewed");
        let first = project(&v);
        v["contract"] = json!("edited");
        assert_ne!(first["conditions"],project(&v)["conditions"]);
        v["contract"] = json!("reviewed");
        v["runContext"]["activeBundle"] = json!("a".repeat(64));
        v["runContext"]["bundleAfterLaunch"] = json!("b".repeat(64));
        assert_eq!(project(&v)["partial"],true);
        v["runContext"]["appStart"] = json!("cold");
        v["runContext"]["bundleAfterLaunch"] = json!("a".repeat(64));
        assert_eq!(project(&v)["partial"],false);
        v["runContext"]["appStart"] = Value::Null;
        assert_eq!(first["campaign"]["round"],1);
        assert_eq!(first["failureLayer"],"Queue");
        assert_ne!(first["build"],"build");
        v["runContext"]["apk"] = json!("second");
        assert_ne!(first["build"],project(&v)["build"]);
        assert_eq!(first["conditions"],project(&v)["conditions"]);
        v["runContext"]["fixture"] = json!("other");
        assert_ne!(first["conditions"],project(&v)["conditions"]);
        v["campaign"]["slot"] = json!(3);
        assert!(project(&v)["campaign"].is_null());
        v["campaign"]["slot"] = json!(1);
        v["campaign"]["id"] = json!("private-device");
        v["failureLayer"] = json!("private-device");
        assert!(!project(&v).to_string().contains("private-device"));
    }

    fn entry(at: u64) -> Value {
        json!({
            "at":at, "ms":100, "ok":true, "test":"case.yaml", "scenario":"case.yaml", "row":"case.yaml",
            "device":"private-device", "vars":{"input":"do-not-return"},
            "runContext":{"testRevision":"revision", "apk":"build", "layout":{"width":360,"height":720,"densityDpi":320},
                "driver":{"name":"argent","version":"1"}}
        })
    }

    #[test]
    fn paired_installs_keep_the_observed_layer_without_inventing_a_campaign() {
        let mut v = entry(2);
        v["ok"] = json!(false);
        v["cleanInstall"] = json!(true);
        v["failureLayer"] = json!("Queue");
        v["failureClass"] = json!("setup");
        v["baselineVerified"] = json!(false);
        let row = sample(v.to_string().as_bytes()).unwrap();
        assert_eq!(row["failureLayer"], "Queue");
        assert_eq!(row["blocked"], true);
        assert!(row.get("campaign").is_none());
        v["failureLayer"] = json!("unreviewed");
        assert!(sample(v.to_string().as_bytes()).unwrap()["failureLayer"].is_null());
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
