use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn suite_path(dir: &Path, file: &str) -> Result<(String, PathBuf), String> {
    let name = file.strip_prefix("suites/").unwrap_or(file);
    let name = name.strip_suffix(".toml").unwrap_or(name);
    if name.is_empty() || name.starts_with('-') || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("invalid suite name: {file}"));
    }
    let rel = format!("suites/{name}.toml");
    let path = dir.join(&rel);
    Ok((rel, path))
}

pub fn scenarios(dir: &Path, file: &str) -> Result<Vec<String>, String> {
    let (rel, path) = suite_path(dir, file)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
    let suite: Value = toml::from_str(&text).map_err(|e| format!("{rel}: {e}"))?;
    Ok(suite["scenarios"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect())
}

pub fn list(dir: &Path) -> (Vec<Value>, Vec<Value>) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("suites"))
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|ext| ext == "toml"));
    files.sort();
    let (mut suites, mut problems) = (Vec::new(), Vec::new());
    for path in files {
        let rel = path.strip_prefix(dir).unwrap_or(&path).display().to_string();
        match scenarios(dir, &rel) {
            Ok(list) => suites.push(json!({ "file": rel, "scenarios": list })),
            Err(error) => problems.push(json!({ "file": rel, "error": error })),
        }
    }
    (suites, problems)
}

fn valid_scenario(dir: &Path, scenario: &str) -> Result<(), String> {
    if scenario.starts_with("matrices/") {
        crate::lab::matrix_rows(dir, scenario).map(|_| ())
    } else if let Some(suite) = crate::lab::argent_suite(dir, scenario)? {
        (!suite.tests.is_empty()).then_some(()).ok_or(format!("{scenario} has no tests"))
    } else {
        crate::lab::valid_test(dir, scenario)?;
        dir.join(scenario).is_file().then_some(()).ok_or(format!("{scenario} does not exist"))
    }
}

pub fn save(dir: &Path, file: &str, list: &[String]) -> Result<String, String> {
    let (rel, path) = suite_path(dir, file)?;
    for scenario in list {
        valid_scenario(dir, scenario)?;
    }
    std::fs::create_dir_all(dir.join("suites")).map_err(|e| e.to_string())?;
    let text = toml::to_string(&json!({ "scenarios": list })).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("{rel}: {e}"))?;
    Ok(rel)
}

pub fn create(dir: &Path, name: &str) -> Result<String, String> {
    let (rel, path) = suite_path(dir, name)?;
    if path.exists() {
        return Err(format!("{rel} already exists"));
    }
    save(dir, &rel, &[])
}

pub fn delete(dir: &Path, file: &str) -> Result<(), String> {
    let (rel, path) = suite_path(dir, file)?;
    std::fs::remove_file(path).map_err(|e| format!("{rel}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suite_lists_tests_and_variants_and_rejects_unknown_ones() {
        let dir = std::env::temp_dir().join(format!("bh-lab-suite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".argent/e2e")).unwrap();
        std::fs::write(dir.join(".argent/e2e/order.yaml"), "version: 2\nsteps: []\n").unwrap();
        let matrix = crate::lab::create_matrix(&dir, "cart", ".argent/e2e/order.yaml").unwrap();
        let file = create(&dir, "smoke").unwrap();
        assert_eq!(file, "suites/smoke.toml");
        assert!(create(&dir, "smoke").is_err());
        save(&dir, &file, &[matrix.clone(), ".argent/e2e/order.yaml".into()]).unwrap();
        assert_eq!(scenarios(&dir, &file).unwrap(), vec![matrix, ".argent/e2e/order.yaml".to_string()]);
        assert!(save(&dir, &file, &[".argent/e2e/missing.yaml".into()]).is_err());
        assert!(save(&dir, &file, &["matrices/missing.toml".into()]).is_err());
        std::fs::create_dir_all(dir.join(".argent/e2e/flow")).unwrap();
        std::fs::write(dir.join(".argent/e2e/flow/one.yaml"), "version: 2\n").unwrap();
        std::fs::write(dir.join(".argent/e2e/flow/suite.config.yaml"), "tests: [one]\n").unwrap();
        save(&dir, &file, &[".argent/e2e/flow".into()]).unwrap();
        assert_eq!(scenarios(&dir, &file).unwrap(), vec![".argent/e2e/flow".to_string()]);
        assert!(create(&dir, "../x").is_err());
        let (suites, problems) = list(&dir);
        assert_eq!(suites.len(), 1);
        assert!(problems.is_empty());
        delete(&dir, &file).unwrap();
        assert!(list(&dir).0.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
