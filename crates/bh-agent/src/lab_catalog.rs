use crate::lab::{fixed_value, valid_app};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    version: u8,
    pub name: String,
    pub app: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fresh_install: Option<FreshInstall>,
    pub cockpit: Option<Cockpit>,
    #[serde(default)]
    pub block: Vec<String>,
    #[serde(default)]
    inspect_only: Vec<String>,
    #[serde(default)]
    actions: Vec<Action>,
    #[serde(default)]
    scenarios: Vec<Scenario>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FreshInstall {
    pub avd: String,
    pub apk: String,
    pub version_code: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grant: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_packages: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cockpit {
    pub environment: String,
    pub services: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixture: Option<Fixture>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub id: String,
    pub service: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connectivity_service: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub post_reads: Vec<bh_core::routes::PostRead>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulate_post: Option<bh_core::routes::PostEndpoint>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    id: String,
    name: String,
    from: String,
    to: String,
    steps: Vec<Step>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Step {
    visible: String,
    equals: Option<String>,
    equals_var: Option<String>,
    type_var: Option<String>,
    #[serde(default)]
    tap: bool,
}

impl Step {
    fn interacts(&self) -> bool {
        self.tap || self.type_var.is_some()
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Inspect,
    Navigate,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub id: String,
    name: String,
    feature: String,
    requires: String,
    pub mode: Mode,
    actions: Vec<String>,
    #[serde(default)]
    values: BTreeMap<String, String>,
}

pub struct Plan {
    pub yaml: String,
    pub out: PathBuf,
    pub navigate: bool,
}

fn identifier(value: &str) -> Result<(), String> {
    if value.is_empty() || value.len() > 100 || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("Use 1–100 letters, numbers, dashes or underscores for IDs".into());
    }
    Ok(())
}

fn revision(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn path(dir: &Path, file: &str) -> Result<PathBuf, String> {
    let id = file
        .strip_prefix("catalog/")
        .and_then(|name| name.strip_suffix(".toml"))
        .ok_or("Invalid catalog path")?;
    identifier(id)?;
    Ok(dir.join(file))
}

fn parse(text: &str) -> Result<Module, String> {
    let module: Module = toml::from_str(text).map_err(|e| format!("Invalid catalog. {}", e.message()))?;
    if module.version != 1 {
        return Err("Expected catalog version 1".into());
    }
    valid_app(&module.app)?;
    fixed_value(&module.name)?;
    if let Some(version) = &module.version_name {
        fixed_value(version)?;
    }
    if let Some(fresh) = &module.fresh_install {
        identifier(&fresh.avd)?;
        fixed_value(&fresh.apk)?;
        for package in &fresh.required_packages {
            valid_app(package)?;
        }
        if let Some(location) = &fresh.location {
            if !(-90.0..=90.0).contains(&location.latitude) || !(-180.0..=180.0).contains(&location.longitude) {
                return Err("Use a latitude within ±90 and a longitude within ±180 degrees".into());
            }
        }
        for permission in &fresh.grant {
            let name = permission.strip_prefix("android.permission.").ok_or("Expected an Android permission")?;
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') {
                return Err("Invalid Android permission".into());
            }
        }
        if !fresh.apk.ends_with(".apk") || fresh.apk.contains(['/', '\\', ':']) || fresh.apk.starts_with('.') {
            return Err("Choose an APK filename from the local Beholder library".into());
        }
        if fresh.version_code == 0 || module.version_name.is_none() || module.cockpit.as_ref().and_then(|c| c.fixture.as_ref()).is_none() {
            return Err("A fresh install requires version_name, version_code and a local fixture".into());
        }
    }
    if let Some(cockpit) = &module.cockpit {
        identifier(&cockpit.environment)?;
        if cockpit.services.is_empty() {
            return Err("Choose at least one Cockpit service".into());
        }
        let mut seen = BTreeSet::new();
        for id in &cockpit.services {
            identifier(id)?;
            if !seen.insert(id) {
                return Err(format!("Duplicate service {id}"));
            }
        }
        if let Some(fixture) = &cockpit.fixture {
            identifier(&fixture.id)?;
            if !cockpit.services.contains(&fixture.service) {
                return Err("The fixture provider must be a required Cockpit service".into());
            }
            if let Some(service) = &fixture.connectivity_service {
                if module.fresh_install.is_none() || !cockpit.services.contains(service) {
                    return Err("Simulated connectivity requires a fresh install and a selected Cockpit service".into());
                }
            }
            if let Some(sim) = &fixture.simulate_post {
                if module.fresh_install.is_none() {
                    return Err("Simulated submissions require a disposable device so queued requests cannot outlive local capture".into());
                }
                if fixture.post_reads.contains(sim) {
                    return Err("A simulated POST cannot also be a read".into());
                }
            }
            for read in fixture.post_reads.iter().chain(&fixture.simulate_post) {
                let valid = read.path.strip_prefix('/').is_some_and(|path| path.split('/').all(|segment| {
                    !segment.is_empty() && segment.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                }));
                if !valid || !cockpit.services.contains(&read.service) {
                    return Err("A local POST requires a selected service and an exact path".into());
                }
            }
        }
    }
    for route in &module.block {
        fixed_value(route)?;
        if !route.starts_with('/') || route.contains(char::is_whitespace) {
            return Err("Blocked paths must start with / and contain no spaces".into());
        }
    }
    let mut ids = BTreeSet::new();
    for action in &module.actions {
        identifier(&action.id)?;
        if !ids.insert(&action.id) {
            return Err(format!("Duplicate action {}", action.id));
        }
        for name in [&action.name, &action.from, &action.to] {
            fixed_value(name)?;
        }
        if action.steps.last().is_none_or(Step::interacts) {
            return Err(format!("{} must end with a check", action.id));
        }
        for step in &action.steps {
            fixed_value(&step.visible)?;
            if let Some(literal) = &step.equals {
                fixed_value(literal)?;
            }
            for key in step.equals_var.iter().chain(step.type_var.iter()) {
                identifier(key)?;
            }
            if (step.equals.is_some() && step.equals_var.is_some()) || (step.tap && step.type_var.is_some()) {
                return Err(format!("{} has conflicting step options", action.id));
            }
            if step.interacts() && module.inspect_only.contains(&step.visible) {
                return Err(format!("{} cannot interact with a protected element", action.id));
            }
        }
    }
    let mut names = BTreeSet::new();
    for case in &module.scenarios {
        if !names.insert(&case.id) {
            return Err(format!("Duplicate scenario {}", case.id));
        }
        module.compile(case)?;
    }
    Ok(module)
}

impl Module {
    fn compile(&self, case: &Scenario) -> Result<String, String> {
        identifier(&case.id)?;
        fixed_value(&case.name)?;
        fixed_value(&case.feature)?;
        let requires = fixed_value(&case.requires)?;
        let mut body = String::from("version: 2\nrequires:\n  platform: android\n");
        if self.fresh_install.is_some() {
            if case.mode != Mode::Navigate {
                return Err("A fresh install must run as a navigation scenario".into());
            }
            body.push_str(&format!("steps:\n  - launch: {}\n", fixed_value(&self.app)?));
        } else {
            body.push_str(&format!("executionPrerequisite: {requires}\nsteps:\n"));
        }
        let mut state = None;
        let mut used = BTreeSet::new();
        let mut input = |name: &str| {
            used.insert(name.to_owned());
            fixed_value(case.values.get(name).ok_or_else(|| format!("{} needs a value for {name}", case.id))?)
        };
        let mut interacts = self.fresh_install.is_some();
        let mut settle = true;
        for id in &case.actions {
            let action = self.actions.iter().find(|a| a.id == *id).ok_or_else(|| format!("Unknown action {id}"))?;
            if state.is_some_and(|s| s != &action.from) {
                return Err(format!("{} cannot start {id} from the previous state. Expected {}", case.id, action.from));
            }
            state = Some(&action.to);
            for step in &action.steps {
                let target = fixed_value(&step.visible)?;
                body.push_str(&format!("  - await: {{ visible: {{ id: {target} }}, timeout: 25000 }}\n"));
                if settle {
                    body.push_str("  - await: { idle: true, timeout: 20000 }\n");
                }
                let expected = match &step.equals_var {
                    Some(key) => Some(input(key)?),
                    None => step.equals.as_deref().map(fixed_value).transpose()?,
                };
                if let Some(text) = expected {
                    body.push_str(&format!("  - assert: {{ text: {{ in: {{ id: {target} }}, equals: {text} }} }}\n"));
                }
                if step.tap {
                    body.push_str(&format!("  - tap: {{ id: {target} }}\n"));
                } else if let Some(key) = &step.type_var {
                    let text = input(key)?;
                    body.push_str(&format!("  - type: {{ into: {{ id: {target} }}, text: {text}, submit: false }}\n"));
                }
                settle = step.interacts();
                interacts |= settle;
            }
        }
        if case.actions.is_empty() {
            return Err("Choose at least one action".into());
        }
        if let Some(extra) = case.values.keys().find(|key| !used.contains(*key)) {
            return Err(format!("Unused value {extra}"));
        }
        if interacts != (case.mode == Mode::Navigate) {
            return Err(format!("{} mode does not match its actions", case.id));
        }
        if interacts && (self.cockpit.is_none() || self.block.is_empty()) {
            return Err("Navigation requires Cockpit services and blocked request paths".into());
        }
        Ok(body)
    }

    pub fn plan(&self, dir: &Path, file: &str, id: &str) -> Result<Plan, String> {
        let case = self.scenarios.iter().find(|s| s.id == id).ok_or("Unknown catalog scenario")?;
        let yaml = self.compile(case)?;
        let mut scope = serde_json::to_string(&(&self.app, &self.block, &self.cockpit, &yaml)).map_err(|e| e.to_string())?;
        if let Some(version) = &self.version_name {
            scope.push_str(version);
        }
        if let Some(fresh) = &self.fresh_install {
            scope.push_str(&serde_json::to_string(fresh).map_err(|e| e.to_string())?);
        }
        let file = path(dir, file)?;
        let out = dir
            .join("runs/_catalog")
            .join(file.file_stem().ok_or("Invalid module name")?)
            .join(id)
            .join(revision(&scope));
        Ok(Plan {
            yaml,
            out,
            navigate: case.mode == Mode::Navigate,
        })
    }

    pub fn plans(&self, dir: &Path, file: &str, ids: &[String]) -> Result<Vec<Plan>, String> {
        if ids.is_empty() || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            return Err("Select distinct catalog scenarios".into());
        }
        if ids.len() > 1 {
            let mut screen = None;
            for id in ids {
                let case = self.scenarios.iter().find(|s| s.id == *id).ok_or("Unknown catalog scenario")?;
                if case.mode != Mode::Inspect {
                    return Err("Run navigation scenarios individually".into());
                }
                for action in &case.actions {
                    let step = self.actions.iter().find(|a| a.id == *action).ok_or("Unknown catalog action")?;
                    if step.from != step.to || screen.is_some_and(|state| state != &step.from) {
                        return Err("Grouped checks must stay on the same screen".into());
                    }
                    screen = Some(&step.from);
                }
            }
        }
        ids.iter().map(|id| self.plan(dir, file, id)).collect()
    }
}

fn source(dir: &Path, file: &str) -> Result<String, String> {
    std::fs::read_to_string(path(dir, file)?).map_err(|e| e.to_string())
}

pub fn load(dir: &Path, file: &str, expected: &str) -> Result<Module, String> {
    let text = source(dir, file)?;
    if revision(&text) != expected {
        return Err("This catalog changed. Refresh Lab and review the new steps.".into());
    }
    parse(&text)
}

pub fn create(dir: &Path, id: &str, name: &str, app: &str) -> Result<String, String> {
    use std::io::Write;
    identifier(id)?;
    let file = format!("catalog/{id}.toml");
    let text = toml::to_string(&json!({ "version": 1, "name": name, "app": app })).map_err(|e| e.to_string())?;
    parse(&text)?;
    std::fs::create_dir_all(dir.join("catalog")).map_err(|e| e.to_string())?;
    let mut target = std::fs::File::create_new(path(dir, &file)?).map_err(|e| format!("{file}: {e}"))?;
    target.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(file)
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Addition {
    Scenario(Scenario),
    Action(Action),
}

pub fn append(dir: &Path, file: &str, expected: &str, addition: Addition) -> Result<(), String> {
    use std::io::Write;
    let mut text = source(dir, file)?;
    if revision(&text) != expected {
        return Err("This catalog changed. Refresh Lab before saving.".into());
    }
    let entry = match addition {
        Addition::Scenario(scenario) => toml::to_string(&BTreeMap::from([("scenarios", [scenario])])),
        Addition::Action(action) => toml::to_string(&BTreeMap::from([("actions", [action])])),
    }
    .map_err(|e| e.to_string())?;
    let extra = format!("\n{entry}");
    text.push_str(&extra);
    parse(&text)?;
    std::fs::OpenOptions::new()
        .append(true)
        .open(path(dir, file)?)
        .and_then(|mut f| f.write_all(extra.as_bytes()))
        .map_err(|e| e.to_string())
}

fn describe(dir: &Path, file: &str) -> Result<Value, String> {
    let text = source(dir, file)?;
    let module = parse(&text)?;
    let mut result = serde_json::to_value(&module).map_err(|e| e.to_string())?;
    result["file"] = json!(file);
    result["revision"] = json!(revision(&text));
    for (i, case) in module.scenarios.iter().enumerate() {
        let plan = module.plan(dir, file, &case.id)?;
        result["scenarios"][i]["last"] = std::fs::read_to_string(plan.out.join("run.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null);
    }
    Ok(result)
}

pub fn list(dir: &Path) -> (Vec<Value>, Vec<Value>) {
    let mut files: Vec<_> = std::fs::read_dir(dir.join("catalog"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".toml"))
        .collect();
    files.sort();
    let mut modules = Vec::new();
    let mut problems = Vec::new();
    for name in files {
        let file = format!("catalog/{name}");
        match describe(dir, &file) {
            Ok(module) => modules.push(module),
            Err(error) => problems.push(json!({ "file": file, "error": error })),
        }
    }
    (modules, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
version = 1
name = "Checkout"
app = "com.example.shop"
block = ["/orders*"]
inspect_only = ["submit"]
cockpit = { environment = "br-s2", services = ["cart"] }

[[actions]]
id = "next"
name = "Go to review"
from = "cart"
to = "review"
steps = [{ visible = "next", equals = "Next", tap = true }, { visible = "review" }]

[[actions]]
id = "verify"
name = "Check total"
from = "review"
to = "review"
steps = [{ visible = "total", equals_var = "amount" }, { visible = "submit" }]

[[scenarios]]
id = "cart"
name = "Check draft"
feature = "Review"
requires = "An open cart"
mode = "navigate"
actions = ["next", "verify"]
values = { amount = "50" }
"#;

    #[test]
    fn fresh_launch_is_versioned_and_bound_to_local_inputs() {
        let spec = "fresh_install = { avd = \"Lab_1\", apk = \"app.apk\", version_code = 12 }\nversion_name = \"1.2\"\n";
        let no_data = format!("{spec}{SAMPLE}");
        assert!(parse(&no_data).is_err());
        let text = no_data.replace("services = [\"cart\"]", "services = [\"cart\"], fixture = { id = \"demo-v1\", service = \"cart\" }");
        let plan = |src: &str| parse(src).unwrap().plan(Path::new("."), "catalog/shop.toml", "cart").unwrap();
        let cold = plan(&text);
        assert!(cold.yaml.contains("steps:\n  - launch: \"com.example.shop\"\n  - await:"));
        assert!(!cold.yaml.contains("executionPrerequisite:"));
        assert_ne!(cold.out, plan(&text.replace("app.apk", "other.apk")).out);
        let geo = text.replace("version_code = 12", "version_code = 12, required_packages = [\"com.example.maps\"], location = { latitude = -23.5, longitude = -46.6 }");
        assert_ne!(cold.out, plan(&geo).out);
        assert_ne!(plan(&geo).out, plan(&geo.replace("-23.5", "-23.6")).out);
        assert!(parse(&geo.replace("-23.5", "91.0")).is_err());
        assert!(parse(&geo.replace("-46.6", "nan")).is_err());
        assert!(parse(&geo.replace("com.example.maps", "bad argument")).is_err());
        assert!(parse(&text.replace("version_code = 12", "version_code = 12, grant = [\"android.permission.CAMERA extra\"]")).is_err());
        for bad in ["../app.apk", "/app.apk", "https://example.invalid/app.apk", "app.aab"] {
            assert!(parse(&text.replace("app.apk", bad)).is_err());
        }
        assert!(parse(&text.replace("version_code = 12", "version_code = 0")).is_err());
        assert!(parse(&text.replace("mode = \"navigate\"", "mode = \"inspect\"")).is_err());
    }

    #[test]
    fn navigation_checks_both_sides_and_stops_before_submission() {
        let m = parse(SAMPLE).unwrap();
        let plan = m.compile(&m.scenarios[0]).unwrap();
        assert_eq!(plan.matches("- tap:").count(), 1);
        assert_eq!(plan.matches("idle: true").count(), 2);
        assert!(plan.contains("equals: \"Next\""));
        assert!(plan.contains("equals: \"50\""));
        assert!(plan.ends_with("id: \"submit\" }, timeout: 25000 }\n"));
        assert!(!plan.contains("launch:"));
        assert!(plan.contains("executionPrerequisite: \"An open cart\""));
        let typed = parse(&SAMPLE.replace("tap = true", "type_var = \"amount\"")).unwrap();
        assert!(typed.compile(&typed.scenarios[0]).unwrap().contains("text: \"50\", submit: false"));
    }

    #[test]
    fn bad_chains_unsafe_actions_and_unresolved_data_are_rejected() {
        for (from, to) in [
            ("navigate", "inspect"),
            ("id = \"next\"", "id = \"verify\""),
            ("visible = \"next\"", "visible = \"submit\""),
            ("[\"next\", \"verify\"]", "[\"next\", \"missing\"]"),
            ("from = \"review\"", "from = \"home\""),
            ("amount = ", "typo = "),
            ("50", "{{secret:KEY}}"),
            ("50", "line\\nbreak"),
            ("tap = true", "tapp = true"),
            ("[\"/orders*\"]", "[]"),
            ("visible = \"review\"", "visible = \"review\", tap = true"),
            ("version = 1", "version = 2"),
            ("id = \"cart\"", "id = \"../outside\""),
        ] {
            assert!(parse(&SAMPLE.replace(from, to)).is_err(), "accepted {to}");
        }
        assert!(path(Path::new("."), "catalog/../outside.toml").is_err());
    }

    #[test]
    fn simulated_connectivity_requires_a_fresh_profile_and_a_selected_service() {
        let source = SAMPLE.replace("services = [\"cart\"]", r#"services = ["cart"], fixture = { id = "demo-v1", service = "cart", connectivity_service = "cart" }"#);
        assert!(parse(&source).is_err());
        let fresh = format!("fresh_install = {{ avd = \"Lab_1\", apk = \"app.apk\", version_code = 12 }}\nversion_name = \"1.2\"\n{source}");
        assert!(parse(&fresh).is_ok());
        assert!(parse(&fresh.replace("connectivity_service = \"cart\"", "connectivity_service = \"other\"")).is_err());
        let plan = |src: &str| parse(src).unwrap().plan(Path::new("."), "catalog/shop.toml", "cart").unwrap();
        assert_ne!(plan(&fresh).out, plan(&fresh.replace(", connectivity_service = \"cart\"", "")).out);
    }

    #[test]
    fn simulated_submissions_are_exact_and_isolated_from_reads() {
        let base = SAMPLE.replace("services = [\"cart\"]", r#"services = ["cart"], fixture = { id = "demo-v1", service = "cart", simulate_post = { service = "cart", path = "/cart/save" } }"#);
        assert!(parse(&base).is_err());
        let source = format!("fresh_install = {{ avd = \"Lab_1\", apk = \"app.apk\", version_code = 12 }}\nversion_name = \"1.2\"\n{base}");
        assert!(parse(&source).is_ok());
        assert!(parse(&source.replace("/cart/save", "/cart/*")).is_err());
        assert!(parse(&source.replace("simulate_post =", r#"post_reads = [{ service = "cart", path = "/cart/save" }], simulate_post ="#)).is_err());
    }

    #[test]
    fn pins_results_to_the_app_build_and_fixture() {
        let base = SAMPLE.replace("services = [\"cart\"]", "services = [\"cart\"], fixture = { id = \"demo-v1\", service = \"cart\" }");
        let location = |text: &str| parse(text).unwrap().plan(Path::new("."), "catalog/shop.toml", "cart").unwrap().out;
        assert_ne!(location(SAMPLE), location(&base));
        assert_ne!(location(&base), location(&format!("version_name = \"2.0\"\n{base}")));
        assert!(parse(&base.replace("service = \"cart\"", "service = \"missing\"")).is_err());
        let read = base.replace("demo-v1\",", "demo-v1\", post_reads = [{ service = \"cart\", path = \"/cart/items\" }],");
        assert_ne!(location(&base), location(&read));
        for path in ["/cart/*", "/cart/../orders", "/cart/a?x=b", "/cart//items", "/cart/%2f", "cart/items"] {
            assert!(parse(&read.replace("/cart/items", path)).is_err());
        }
    }

    #[test]
    fn grouped_checks_cannot_include_navigation_or_another_screen() {
        let mut module = parse(SAMPLE).unwrap();
        let check = |id: &str| Scenario {
            id: id.into(),
            feature: "Review".into(),
            name: "Inspect".into(),
            requires: "Open a draft".into(),
            mode: Mode::Inspect,
            actions: vec!["verify".into()],
            values: BTreeMap::from([("amount".into(), "50".into())]),
        };
        module.scenarios.extend([check("amount"), check("summary")]);
        let plans = |module: &Module, ids: &[&str]| {
            module.plans(
                Path::new("."),
                "catalog/shop.toml",
                &ids.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
        };
        let batch = plans(&module, &["amount", "summary"]).unwrap();
        assert_eq!(batch.len(), 2);
        assert!(batch.iter().all(|plan| !plan.navigate));
        assert_ne!(batch[0].out, batch[1].out);
        for ids in [&[][..], &["amount", "amount"], &["amount", "missing"], &["amount", "cart"]] {
            assert!(plans(&module, ids).is_err());
        }
        assert!(plans(&module, &["cart"]).unwrap()[0].navigate);
        let mut other = parse(SAMPLE).unwrap().actions.pop().unwrap();
        other.id = "other".into();
        other.from = "home".into();
        other.to = "home".into();
        module.actions.push(other);
        module.scenarios[2].actions = vec!["other".into()];
        assert!(plans(&module, &["amount", "summary"]).is_err());
    }

    #[test]
    fn composes_an_inspection_without_overwriting_or_reusing_stale_results() {
        let dir = std::env::temp_dir().join(format!(
            "bh-catalog-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let file = "catalog/shop.toml";
        std::fs::create_dir_all(dir.join("catalog")).unwrap();
        std::fs::write(dir.join(file), SAMPLE).unwrap();
        let scenario = || Scenario {
            id: "review".into(),
            feature: "Review".into(),
            name: "Inspect".into(),
            requires: "On review".into(),
            mode: Mode::Inspect,
            actions: vec!["verify".into()],
            values: BTreeMap::from([("amount".into(), "R$ 20".into())]),
        };
        append(&dir, file, &revision(SAMPLE), Addition::Scenario(scenario())).unwrap();
        assert!(append(&dir, file, &revision(SAMPLE), Addition::Scenario(scenario())).is_err());
        let s = source(&dir, file).unwrap();
        assert!(s.starts_with(SAMPLE));
        assert!(append(&dir, file, &revision(&s), Addition::Scenario(scenario())).is_err());
        let m = load(&dir, file, &revision(&s)).unwrap();
        let plan = m.plan(&dir, file, "review").unwrap();
        assert!(!plan.navigate);
        assert!(plan
            .yaml
            .lines()
            .filter(|l| l.starts_with("  - "))
            .all(|l| l.starts_with("  - await:") || l.starts_with("  - assert:")));
        std::fs::create_dir_all(&plan.out).unwrap();
        std::fs::write(plan.out.join("run.json"), r#"{"ok":true}"#).unwrap();
        assert_eq!(crate::lab::read(&dir)["catalog"][0]["scenarios"][1]["last"]["ok"], true);
        std::fs::write(dir.join(file), s.replace("R$ 20", "R$ 21")).unwrap();
        std::fs::write(dir.join("catalog/broken.toml"), "bad = [").unwrap();
        let (modules, problems) = list(&dir);
        assert_eq!(problems.len(), 1);
        assert_eq!(modules.len(), 1);
        assert!(modules[0]["scenarios"][1]["last"].is_null());
        let new = create(&dir, "new", "Draft", "com.example.shop").unwrap();
        assert!(create(&dir, "new", "Duplicate", "com.example.shop").is_err());
        let original = source(&dir, &new).unwrap();
        let action = parse(SAMPLE).unwrap().actions.pop().unwrap();
        append(&dir, &new, &revision(&original), Addition::Action(action)).unwrap();
        let updated = source(&dir, &new).unwrap();
        append(&dir, &new, &revision(&updated), Addition::Scenario(scenario())).unwrap();
        assert_eq!(describe(&dir, &new).unwrap()["scenarios"][0]["id"], "review");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
