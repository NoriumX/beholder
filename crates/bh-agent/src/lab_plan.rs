use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const PROFILES: &str = "profiles";
pub const PLANS: &str = "plans";

fn locate(dir: &Path, kind: &str, file: &str) -> Result<(String, PathBuf), String> {
    if kind != PROFILES && kind != PLANS {
        return Err(format!("unknown Lab file: {kind}"));
    }
    let name = file.strip_prefix(kind).and_then(|f| f.strip_prefix('/')).unwrap_or(file);
    let name = name.strip_suffix(".toml").unwrap_or(name);
    if !crate::lab_env::safe(name) {
        return Err(format!("Use letters, numbers, - and _ in the name: {name:?}"));
    }
    let rel = format!("{kind}/{name}.toml");
    let path = dir.join(&rel);
    Ok((rel, path))
}

pub fn load(dir: &Path, kind: &str, file: &str) -> Result<Value, String> {
    let (rel, path) = locate(dir, kind, file)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
    let mut value: Value = toml::from_str(&text).map_err(|e| format!("{rel}: {e}"))?;
    value["file"] = json!(rel);
    Ok(value)
}

pub fn list(dir: &Path, kind: &str) -> (Vec<Value>, Vec<Value>) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join(kind))
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|ext| ext == "toml"));
    files.sort();
    let (mut found, mut problems) = (Vec::new(), Vec::new());
    for path in files {
        let rel = path.strip_prefix(dir).unwrap_or(&path).display().to_string();
        match load(dir, kind, &rel) {
            Ok(value) => found.push(value),
            Err(error) => problems.push(json!({ "file": rel, "error": error })),
        }
    }
    (found, problems)
}

fn validate(kind: &str, value: &Value) -> Result<(), String> {
    if kind == PLANS {
        let filled = |key: &str| value[key].as_array().is_some_and(|items| !items.is_empty() && items.iter().all(Value::is_string));
        return filled("tests").then_some(()).ok_or("Choose at least one test to save.".into());
    }
    if let Some(sign_in) = value["sign_in"].as_str() {
        crate::lab::valid_test_name(sign_in)?;
    }
    Ok(())
}

pub fn save(dir: &Path, kind: &str, file: &str, value: &Value, create: bool) -> Result<String, String> {
    let (rel, path) = locate(dir, kind, file)?;
    if create && path.exists() {
        return Err(format!("{rel} already exists"));
    }
    let mut value = crate::lab_env::strip_empty(value).unwrap_or_else(|| json!({}));
    if let Some(map) = value.as_object_mut() {
        map.remove("file");
    }
    validate(kind, &value)?;
    let text = toml::to_string(&value).map_err(|e| format!("{rel}: {e}"))?;
    std::fs::create_dir_all(dir.join(kind)).and_then(|_| std::fs::write(&path, text)).map_err(|e| format!("{rel}: {e}"))?;
    Ok(rel)
}

pub fn delete(dir: &Path, kind: &str, file: &str) -> Result<(), String> {
    let (rel, path) = locate(dir, kind, file)?;
    std::fs::remove_file(path).map_err(|e| format!("{rel}: {e}"))
}

pub fn with_profile(env: Value, profile: &Value) -> Value {
    let mut env = if env.is_object() { env } else { json!({}) };
    for key in ["avd", "sign_in"] {
        if profile[key].as_str().is_some_and(|v| !v.is_empty()) {
            env[key] = profile[key].clone();
        }
    }
    let vars = crate::lab_env::merge_vars(&env, &profile["vars"]);
    if !vars.is_null() {
        env["vars"] = vars;
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-lab-plan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn profiles_and_plans_are_files_you_can_create_edit_and_delete() {
        let dir = lab("files");
        let seller = json!({ "role": "Seller", "country": "BR", "avd": "", "vars": { "client": "7" } });
        let file = save(&dir, PROFILES, "seller-br", &seller, true).unwrap();
        assert_eq!(file, "profiles/seller-br.toml");
        assert!(save(&dir, PROFILES, "seller-br", &seller, true).unwrap_err().contains("already exists"));
        save(&dir, PROFILES, &file, &json!({ "file": file, "role": "Buyer" }), false).unwrap();
        assert_eq!(list(&dir, PROFILES).0, [json!({ "role": "Buyer", "file": file })]);

        assert!(save(&dir, PLANS, "smoke", &json!({ "tests": [] }), true).is_err());
        let plan = json!({ "tests": ["suites/smoke.toml"], "environments": ["environments/qa.toml"], "profiles": [file] });
        assert_eq!(save(&dir, PLANS, "smoke", &plan, true).unwrap(), "plans/smoke.toml");
        assert_eq!(load(&dir, PLANS, "smoke").unwrap()["profiles"], json!([file]));
        delete(&dir, PLANS, "smoke").unwrap();
        assert!(list(&dir, PLANS).0.is_empty());

        for bad in ["../x", "a/b", "-a", ""] {
            assert!(save(&dir, PROFILES, bad, &seller, true).is_err());
        }
        assert!(load(&dir, "runs", "x").is_err());
        std::fs::write(dir.join("profiles/broken.toml"), "role =").unwrap();
        assert_eq!(list(&dir, PROFILES).1[0]["file"], "profiles/broken.toml");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_profile_changes_only_what_it_sets() {
        let env = json!({ "app": "a.b", "avd": "QA", "sign_in": ".argent/e2e/in.yaml", "vars": { "client": "1", "qty": "2" } });
        assert_eq!(with_profile(env.clone(), &json!({ "role": "Seller", "avd": "" })), env);
        let merged = with_profile(env, &json!({ "avd": "Tablet", "vars": { "client": "7" } }));
        assert_eq!((&merged["avd"], &merged["sign_in"]), (&json!("Tablet"), &json!(".argent/e2e/in.yaml")));
        assert_eq!(merged["vars"], json!({ "client": "7", "qty": "2" }));
        assert_eq!(with_profile(Value::Null, &json!({ "avd": "Tablet" })), json!({ "avd": "Tablet" }));
    }
}
