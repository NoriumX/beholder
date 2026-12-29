use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

const SECRETS: &str = ".argent/secrets.env";

pub(crate) fn safe(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && !name.starts_with('-')
}

fn env_path(dir: &Path, file: &str) -> Result<(String, PathBuf), String> {
    let name = file.strip_prefix("environments/").unwrap_or(file);
    let name = name.strip_suffix(".toml").unwrap_or(name);
    if !safe(name) {
        return Err(format!("invalid environment name: {file}"));
    }
    let rel = format!("environments/{name}.toml");
    let path = dir.join(&rel);
    Ok((rel, path))
}

pub fn load(dir: &Path, file: &str) -> Result<Value, String> {
    let (rel, path) = env_path(dir, file)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
    let mut env: Value = toml::from_str(&text).map_err(|e| format!("{rel}: {e}"))?;
    env["file"] = Value::from(rel);
    Ok(env)
}

pub fn list(dir: &Path) -> (Vec<Value>, Vec<Value>) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("environments"))
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    files.retain(|path| path.extension().is_some_and(|ext| ext == "toml"));
    files.sort();
    let mut envs = Vec::new();
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(dir).unwrap_or(&path).display().to_string();
        match load(dir, &rel) {
            Ok(env) => envs.push(env),
            Err(error) => problems.push(json!({ "file": rel, "error": error })),
        }
    }
    (envs, problems)
}

pub(crate) fn strip_empty(value: &Value) -> Option<Value> {
    match value {
        Value::Null => None,
        Value::String(s) if s.is_empty() => None,
        Value::Array(items) => {
            let items: Vec<Value> = items.iter().filter_map(strip_empty).collect();
            (!items.is_empty()).then_some(Value::Array(items))
        }
        Value::Object(map) => {
            let map: Map<String, Value> = map.iter().filter_map(|(k, v)| strip_empty(v).map(|v| (k.clone(), v))).collect();
            (!map.is_empty()).then_some(Value::Object(map))
        }
        other => Some(other.clone()),
    }
}

fn validate(env: &Value, existing: &[Value]) -> Result<(), String> {
    let app = env["app"].as_str().unwrap_or_default();
    crate::lab::valid_app(app)?;
    for (key, kind) in [("grant", "permission"), ("secrets", "secret")] {
        for item in env[key].as_array().into_iter().flatten() {
            let text = item.as_str().unwrap_or_default();
            if kind == "secret" && !valid_secret_name(text) && !existing.contains(item) {
                return Err("Use a key name starting with a letter or underscore. Enter the user ID as its value.".into());
            }
            if kind == "permission" && (text.is_empty() || !text.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')) {
                return Err(format!("invalid {kind}: {text:?}"));
            }
        }
    }
    if let Some(sign_in) = env["sign_in"].as_str() {
        crate::lab::valid_test_name(sign_in)?;
    }
    for rule in env["guard"]["requests"].as_array().into_iter().flatten() {
        let method = rule["method"].as_str().unwrap_or_default();
        let path = rule["path"].as_str().unwrap_or_default();
        if method != "*" && (method.is_empty() || !method.chars().all(|c| c.is_ascii_alphabetic())) {
            return Err(format!("invalid guard method: {method:?}"));
        }
        if !path.starts_with('/') || path.chars().any(char::is_whitespace) {
            return Err(format!("guard paths start with / and have no spaces: {path:?}"));
        }
    }
    Ok(())
}

pub fn save(dir: &Path, file: &str, env: &Value) -> Result<String, String> {
    let (rel, path) = env_path(dir, file)?;
    let mut env = strip_empty(env).unwrap_or_else(|| json!({}));
    if let Some(map) = env.as_object_mut() {
        map.remove("file");
    }
    let previous = load(dir, file).ok();
    let existing = previous.as_ref().and_then(|e| e["secrets"].as_array()).map_or(&[][..], Vec::as_slice);
    validate(&env, existing)?;
    let text = toml::to_string(&env).map_err(|e| format!("{rel}: {e}"))?;
    std::fs::create_dir_all(dir.join("environments")).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("{rel}: {e}"))?;
    Ok(rel)
}

pub fn create(dir: &Path, name: &str, app: &str, settings: Option<&Value>) -> Result<String, String> {
    let (rel, path) = env_path(dir, name)?;
    if path.exists() {
        return Err(format!("{rel} already exists"));
    }
    save(dir, &rel, settings.unwrap_or(&json!({ "app": app, "clear_data": true, "sync_clock": true })))
}

pub fn delete(dir: &Path, file: &str) -> Result<(), String> {
    let (rel, path) = env_path(dir, file)?;
    std::fs::remove_file(path).map_err(|e| format!("{rel}: {e}"))
}

pub fn valid_secret_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
        && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

pub fn secret_refs(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("{{secret:") {
        rest = &rest[at + 9..];
        let name = rest[..rest.find("}}").unwrap_or(rest.len())].trim();
        if valid_secret_name(name) && !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    names
}

pub fn secrets_needed(dir: &Path, env: &Value, tests: &[String]) -> Vec<String> {
    let mut names: Vec<String> = env["secrets"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_owned)).collect();
    let files = env["sign_in"].as_str().into_iter().map(str::to_owned).chain(tests.iter().cloned());
    for test in files {
        for name in std::fs::read_to_string(dir.join(&test)).map(|t| secret_refs(&t)).unwrap_or_default() {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn names_in(path: &Path, prefix: &str) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            let key = key.trim().trim_start_matches("export ").trim();
            let name = key.strip_prefix(prefix)?;
            (!value.trim().is_empty() && valid_secret_name(name)).then(|| name.to_string())
        })
        .collect()
}

pub fn secrets_set(dir: &Path, home: Option<&Path>) -> Vec<String> {
    let mut names: Vec<String> = std::env::vars().filter_map(|(k, v)| k.strip_prefix("ARGENT_SECRET_").filter(|_| !v.is_empty()).map(str::to_owned)).collect();
    names.extend(names_in(&dir.join(SECRETS), ""));
    names.extend(names_in(&dir.join(".env.local"), "ARGENT_SECRET_"));
    names.extend(names_in(&dir.join(".env"), "ARGENT_SECRET_"));
    if let Some(home) = home {
        names.extend(names_in(&home.join(".argent/secrets.env"), ""));
    }
    names.sort();
    names.dedup();
    names
}

pub fn set_secret(dir: &Path, name: &str, value: &str) -> Result<(), String> {
    if !valid_secret_name(name) {
        return Err("Start the key name with A-Z or _. Use only A-Z, 0-9 and _.".into());
    }
    if value.contains('\n') || value.contains('\r') {
        return Err("a secret cannot contain a line break".into());
    }
    let path = dir.join(SECRETS);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .filter_map(|line| match line.split_once('=') {
            Some((key, _)) if key.trim() == name => {
                found = true;
                (!value.is_empty()).then(|| format!("{name}={value}"))
            }
            _ => Some(line.to_string()),
        })
        .collect();
    if !found && !value.is_empty() {
        lines.push(format!("{name}={value}"));
    }
    std::fs::create_dir_all(dir.join(".argent")).map_err(|e| e.to_string())?;
    let body = if lines.is_empty() { String::new() } else { format!("{}\n", lines.join("\n")) };
    std::fs::write(&path, body).map_err(|e| format!("{SECRETS}: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    ignore_secrets(dir)
}

pub fn ignore_secrets(dir: &Path) -> Result<(), String> {
    let path = dir.join(".gitignore");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if text.lines().any(|line| line.trim() == SECRETS || line.trim() == format!("/{SECRETS}")) {
        return Ok(());
    }
    let sep = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    std::fs::write(&path, format!("{text}{sep}{SECRETS}\n")).map_err(|e| format!(".gitignore: {e}"))
}

pub fn init(dir: &Path) -> Result<(), String> {
    for sub in [".argent/e2e", "matrices", "environments"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| format!("{sub}: {e}"))?;
    }
    ignore_secrets(dir)
}

pub fn merge_vars(env: &Value, row: &Value) -> Value {
    let mut vars = env["vars"].as_object().cloned().unwrap_or_default();
    for (key, val) in row.as_object().into_iter().flatten() {
        vars.insert(key.clone(), val.clone());
    }
    if vars.is_empty() { Value::Null } else { Value::Object(vars) }
}

pub fn run_options(env: Option<&Value>, layers: &[&Value], allow_writes: Option<bool>) -> Value {
    let mut options = json!({});
    if let Some(env) = env {
        for key in ["app", "apk", "avd", "clear_data", "grant", "sync_clock", "quiet_device", "checkpoint", "capture", "wait_updates", "guard", "routes", "mocks"] {
            if !env[key].is_null() {
                options[key] = env[key].clone();
            }
        }
        if !env["sign_in"].is_null() {
            options["setup"] = env["sign_in"].clone();
        }
    }
    for (key, val) in layers.iter().flat_map(|l| l.as_object().into_iter().flatten()) {
        match val {
            Value::Null => {}
            Value::String(s) if s.is_empty() => {
                options.as_object_mut().map(|o| o.remove(key));
            }
            other => options[key] = other.clone(),
        }
    }
    if let Some(env) = env.filter(|e| e["guard"]["local_only"] == true) {
        options["guard"] = env["guard"].clone();
    }
    if let Some(allow) = allow_writes {
        options["guard"]["allow_writes"] = json!(allow);
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("bh-lab-env-{}-{id}", std::process::id()));
            match std::fs::create_dir(&dir) {
                Ok(()) => return dir,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create test environment: {e}"),
            }
        }
    }

    #[test]
    fn parallel_tests_use_distinct_lab_directories() {
        let start = std::sync::Barrier::new(8);
        let dirs = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8).map(|_| scope.spawn(|| {
                start.wait();
                lab()
            })).collect();
            workers.into_iter().map(|w| w.join().unwrap()).collect::<std::collections::HashSet<_>>()
        });
        assert_eq!(dirs.len(), 8);
        for dir in dirs {
            std::fs::remove_dir(dir).unwrap();
        }
    }

    #[test]
    fn an_environment_round_trips_and_drops_empty_values() {
        let dir = lab();
        let file = create(&dir, "shop-qa-mx", "com.example.shop", None).unwrap();
        assert_eq!(file, "environments/shop-qa-mx.toml");
        let env = json!({
            "app": "com.example.shop",
            "apk": "",
            "role": "preseller",
            "vars": { "country": "MX" },
            "grant": ["android.permission.CAMERA"],
            "guard": { "allow_writes": false, "requests": [{ "method": "POST", "path": "/orders/*" }] },
        });
        save(&dir, &file, &env).unwrap();
        let loaded = load(&dir, "shop-qa-mx").unwrap();
        assert_eq!(loaded["role"], "preseller");
        assert_eq!(loaded["vars"]["country"], "MX");
        assert_eq!(loaded["guard"]["requests"][0]["path"], "/orders/*");
        assert!(loaded.get("apk").is_none());
        assert_eq!(list(&dir).0.len(), 1);
        assert!(create(&dir, "shop-qa-mx", "com.example.shop", None).is_err());
        let guarded = json!({ "app": "com.example.shop", "guard": { "allow_writes": false, "requests": [{ "method": "POST", "path": "/*order*" }] } });
        assert_eq!(load(&dir, &create(&dir, "guarded", "com.example.shop", Some(&guarded)).unwrap()).unwrap()["guard"], guarded["guard"]);
        assert!(create(&dir, "broken", "com.example.shop", Some(&json!({ "app": "com.example.shop", "secrets": ["123"] }))).is_err());
        assert!(!dir.join("environments/broken.toml").exists());
        assert!(save(&dir, &file, &json!({ "app": "bad app" })).is_err());
        assert!(save(&dir, &file, &json!({ "app": "a.b", "guard": { "requests": [{ "method": "POST", "path": "orders" }] } })).is_err());
        assert!(env_path(&dir, "../x").is_err());
    }

    #[test]
    fn secrets_are_written_without_exposing_values_and_ignored_by_git() {
        let dir = lab();
        std::fs::write(dir.join(".gitignore"), "runs/").unwrap();
        set_secret(&dir, "SHOP_MX_USER", "qa@example.com").unwrap();
        set_secret(&dir, "SHOP_MX_PASSWORD", "one").unwrap();
        set_secret(&dir, "SHOP_MX_PASSWORD", "two").unwrap();
        let text = std::fs::read_to_string(dir.join(SECRETS)).unwrap();
        assert_eq!(text, "SHOP_MX_USER=qa@example.com\nSHOP_MX_PASSWORD=two\n");
        assert_eq!(std::fs::read_to_string(dir.join(".gitignore")).unwrap(), "runs/\n.argent/secrets.env\n");
        let set = secrets_set(&dir, None);
        assert!(set.contains(&"SHOP_MX_USER".to_string()) && set.contains(&"SHOP_MX_PASSWORD".to_string()));
        set_secret(&dir, "SHOP_MX_USER", "").unwrap();
        assert!(!secrets_set(&dir, None).contains(&"SHOP_MX_USER".to_string()));
        assert!(set_secret(&dir, "lower", "x").is_err());
        assert!(set_secret(&dir, "A", "x\ny").is_err());
    }

    #[test]
    fn numeric_account_ids_are_not_argent_secret_names() {
        let dir = lab();
        for name in ["123456", "1USER"] {
            let error = set_secret(&dir, name, "unused").unwrap_err();
            assert!(!error.contains(name));
            assert!(save(&dir, "qa", &json!({"app": "com.example.app", "secrets": [name]})).is_err());
        }
        assert!(valid_secret_name("QA_USER_2"));
        assert!(valid_secret_name("_QA"));
        assert!(!dir.join(SECRETS).exists());
        std::fs::create_dir_all(dir.join("environments")).unwrap();
        std::fs::write(dir.join("environments/qa.toml"), "app = 'com.example.app'\nsecrets = ['123456']\n").unwrap();
        let legacy = load(&dir, "qa").unwrap();
        save(&dir, "qa", &legacy).unwrap();
        assert_eq!(load(&dir, "qa").unwrap()["secrets"], legacy["secrets"]);
        assert!(save(&dir, "qa", &json!({"app": "com.example.app", "secrets": ["123457"]})).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn needed_secrets_come_from_the_environment_and_its_scenarios() {
        let dir = lab();
        std::fs::create_dir_all(dir.join(".argent/e2e")).unwrap();
        std::fs::write(dir.join(".argent/e2e/sign-in.yaml"), "vars:\n  user: \"{{secret:U}}\"\n  pw: \"{{secret:P}}\"\n").unwrap();
        std::fs::write(dir.join(".argent/e2e/cart.yaml"), "steps:\n  - type: { text: \"{{secret:P}} {{secret:EXTRA}}\" }\n").unwrap();
        let env = json!({ "app": "a.b", "secrets": ["U"], "sign_in": ".argent/e2e/sign-in.yaml" });
        assert_eq!(secrets_needed(&dir, &env, &[".argent/e2e/cart.yaml".into()]), vec!["U", "P", "EXTRA"]);
    }

    #[test]
    fn row_vars_win_over_environment_vars() {
        let env = json!({ "vars": { "country": "MX", "lang": "es" } });
        assert_eq!(merge_vars(&env, &json!({ "lang": "en" })), json!({ "country": "MX", "lang": "en" }));
        assert_eq!(merge_vars(&json!({}), &Value::Null), Value::Null);
    }

    #[test]
    fn run_options_cannot_disable_local_isolation() {
        let env = json!({"guard":{"local_only":true}});
        let options = run_options(Some(&env), &[&json!({"guard":{"allow_writes":false}})], None);
        assert_eq!(options["guard"]["local_only"], true);
    }

    #[test]
    fn matrix_run_options_override_the_environment() {
        let env = json!({ "app": "a.b", "apk": "/x.apk", "clear_data": true, "sign_in": ".argent/e2e/s.yaml", "role": "preseller",
            "guard": { "allow_writes": false, "requests": [{ "method": "POST", "path": "/o/*" }] } });
        let options = run_options(Some(&env), &[&json!({ "apk": "/y.apk", "avd": "", "clear_data": false })], Some(true));
        assert_eq!(options["apk"], "/y.apk");
        assert_eq!(options["clear_data"], false);
        assert_eq!(options["setup"], ".argent/e2e/s.yaml");
        assert_eq!(options["guard"]["allow_writes"], true);
        assert_eq!(options["guard"]["requests"][0]["path"], "/o/*");
        assert!(options.get("avd").is_none() && options.get("role").is_none());
        assert_eq!(run_options(None, &[&json!({ "app": "c.d" })], None), json!({ "app": "c.d" }));
        assert_eq!(run_options(Some(&env), &[], None)["guard"]["allow_writes"], false);
    }

    #[test]
    fn the_environment_names_the_mocks_that_answer() {
        let env = json!({ "app": "a.b", "mocks": "No orders" });
        assert_eq!(run_options(Some(&env), &[], None)["mocks"], "No orders");
        let dir = lab();
        save(&dir, "qa", &env).unwrap();
        assert_eq!(load(&dir, "qa").unwrap()["mocks"], "No orders");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_empty_override_switches_off_what_the_environment_sets() {
        let env = json!({ "app": "a.b", "apk": "/x.apk", "sign_in": ".argent/e2e/s.yaml" });
        let matrix = json!({ "setup": "", "apk": "/y.apk" });
        let request = json!({ "apk": "" });
        let options = run_options(Some(&env), &[&matrix, &request], None);
        assert!(options.get("setup").is_none() && options.get("apk").is_none());
        assert_eq!(options["app"], "a.b");
    }

    #[test]
    fn init_creates_the_lab_layout() {
        let dir = lab();
        init(&dir).unwrap();
        assert!(dir.join(".argent/e2e").is_dir() && dir.join("matrices").is_dir() && dir.join("environments").is_dir());
        assert!(std::fs::read_to_string(dir.join(".gitignore")).unwrap().contains(SECRETS));
    }
}
