mod business;
pub mod requirements;
pub mod discovery;
pub mod proposal;
mod replay;

pub use business::Business;

use crate::lab::{baseline, fixed_value, valid_app};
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
    pub cockpit: Option<Services>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local: Option<Services>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exercise: Option<Exercise>,
    pub avd: String,
    pub apk: String,
    pub version_code: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grant: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_packages: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outbox: Option<Outbox>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Exercise {
    Resume,
    Rotate,
    Restart,
    Denied,
    Granted,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Connectivity {
    pub previous_network: Option<u32>,
    pub network: u32,
    pub wifi: bool,
    pub http: u16,
    pub https: u16,
}

impl Connectivity {
    pub fn verified(&self) -> bool {
        self.network > 0 && Some(self.network) != self.previous_network && self.http == 204 && self.https == 204
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Outbox {
    pub database: String,
    pub table: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restart_client: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Services {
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
    pub service_revisions: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft_revision: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scoped_draft: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connectivity_service: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub post_reads: Vec<bh_core::routes::PostRead>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simulate_post: Option<bh_core::routes::PostEndpoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Delivery>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub order_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    pub observe_ms: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recover_after_commit: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restart_receiver: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restart_after_ack: bool,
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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Inspect,
    Navigate,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    draft_only: bool,
    name: String,
    feature: String,
    requires: String,
    pub mode: Mode,
    actions: Vec<String>,
    #[serde(default)]
    values: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expect: Option<business::Expect>,
}

pub struct Plan {
    pub yaml: String,
    pub out: PathBuf,
    pub navigate: bool,
    pub business: Business,
}

fn numeric_input(value:&str)->bool{
    let digits=value.strip_prefix('-').unwrap_or(value);
    !digits.is_empty() && digits.len()<=9 && digits.bytes().all(|b|b.is_ascii_digit())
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
    if module.local.is_some() && module.cockpit.is_some() {
        return Err("Choose either local routes or Cockpit discovery for this module".into());
    }
    valid_app(&module.app)?;
    fixed_value(&module.name)?;
    if let Some(version) = &module.version_name {
        fixed_value(version)?;
    }
    if let Some(fresh) = &module.fresh_install {
        identifier(&fresh.avd)?;
        fixed_value(&fresh.apk)?;
        if let Some(outbox) = &fresh.outbox {
            if module.local.as_ref().and_then(|s| s.fixture.as_ref()).and_then(|f| f.simulate_post.as_ref()).is_none() {
                return Err("An Android outbox check requires a local simulated submission".into());
            }
            if outbox.restart_client && !module.local.as_ref().and_then(|s| s.fixture.as_ref())
                .and_then(|f| f.delivery.as_ref()).is_some_and(|d| d.restart_after_ack) {
                return Err("An Android client restart requires restart_after_ack".into());
            }
            if outbox.database.is_empty() || outbox.database.len() > 255 || outbox.database.starts_with('.')
                || !outbox.database.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            {
                return Err("Use a database filename for the Android outbox".into());
            }
            identifier(&outbox.table).map_err(|_| "Invalid Android outbox table")?;
        }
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
        if fresh.version_code == 0 || module.version_name.is_none() || module.services().and_then(|c| c.fixture.as_ref()).is_none() {
            return Err("A fresh install requires version_name, version_code and a local fixture".into());
        }
    }
    if let Some(spec) = module.services() {
        if module.local.is_some() {
            fixed_value(&spec.environment)?;
        } else {
            identifier(&spec.environment)?;
        }
        if spec.services.is_empty() {
            return Err("Choose at least one local service".into());
        }
        let mut seen = BTreeSet::new();
        for id in &spec.services {
            identifier(id)?;
            if !seen.insert(id) {
                return Err(format!("Duplicate service {id}"));
            }
        }
        if let Some(fixture) = &spec.fixture {
            identifier(&fixture.id)?;
            if let Some(revisions) = &fixture.service_revisions {
                if !revisions.keys().eq(seen.iter().copied()) {
                    return Err("Pin one revision for each required service".into());
                }
                for build in revisions.values() {
                    identifier(build)?;
                }
            }
            if fixture.scoped_draft && (fixture.draft_revision.is_none() || module.fresh_install.is_none()) {
                return Err("Scoped drafts require a draft revision and a clean install".into());
            }
            if let Some(revision) = &fixture.draft_revision {
                identifier(revision)?;
                if module.local.is_none() || fixture.simulate_post.is_some() {
                    return Err("Draft checks require local routes without a simulated submission".into());
                }
            }
            if !spec.services.contains(&fixture.service) {
                return Err("The fixture provider must be a required local service".into());
            }
            if let Some(service) = &fixture.connectivity_service {
                if module.fresh_install.is_none() || !spec.services.contains(service) {
                    return Err("Simulated connectivity requires a fresh install and a selected local service".into());
                }
            }
            if let Some(delivery) = &fixture.delivery {
                if module.local.is_none() || fixture.simulate_post.is_none() {
                    return Err("Delivery checks require a local simulated submission".into());
                }
                identifier(&delivery.order_id)?;
                if !(1000..=15000).contains(&delivery.observe_ms) {
                    return Err("Use a 1000–15000 ms observation window".into());
                }
                if delivery.restart_after_ack && !delivery.restart_receiver {
                    return Err("A second interruption requires restart_receiver".into());
                }
                if delivery.restart_receiver {
                    if delivery.recover_after_commit || delivery.retry_after_ms.is_some()
                        || module.fresh_install.as_ref().and_then(|f| f.outbox.as_ref()).is_none() {
                        return Err("Receiver restart requires an Android outbox and excludes retries and worker interruption".into());
                    }
                } else if !delivery.retry_after_ms.is_some_and(|ms| (1..delivery.observe_ms).contains(&ms)) {
                    return Err("Use a positive retry delay shorter than the observation window".into());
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
                if !valid || !spec.services.contains(&read.service) {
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
        if module.fresh_install.as_ref().is_some_and(|f| f.exercise.is_some()) && !module.can_schedule(&case.id) {
            return Err("Android exercises require an isolated, guarded draft".into());
        }
    }
    Ok(module)
}

impl Module {
    pub fn draft_only(&self, id: &str) -> bool {
        self.scenarios.iter().any(|s| s.id == id && s.draft_only)
    }

    pub fn parallel_install(&self) -> bool {
        self.fresh_install.is_some() && self.local.as_ref().and_then(|s| s.fixture.as_ref())
            .is_some_and(|f| f.scoped_draft || (f.post_reads.is_empty() && f.draft_revision.is_none()))
    }

    pub fn contract(&self, id: &str) -> String {
        let expect = self.scenarios.iter().find(|s| s.id == id).and_then(|s| s.expect.as_ref());
        let profile = self.fresh_install.as_ref().map(|f| {
            json!([f.avd, f.exercise, f.location, f.grant, f.required_packages, f.outbox])
        });
        baseline::revision(&json!([self.app, self.block, self.inspect_only, self.local, expect, profile]).to_string())
    }

    pub fn exploration_inputs(&self,id:&str)->Result<BTreeMap<String,String>,String>{
        let case=self.scenarios.iter().find(|s|s.id==id).ok_or("Unknown draft")?;
        let mut inputs=BTreeMap::new();
        for step in self.actions.iter().filter(|a|case.actions.contains(&a.id)).flat_map(|a|&a.steps) {
            let Some(key)=&step.type_var else { continue; };
            let value=case.values.get(key).filter(|s|numeric_input(s)).ok_or("Exploration only types declared numeric test inputs.")?;
            if inputs.insert(step.visible.clone(),value.clone()).is_some() { return Err("Ambiguous form field".into()); }
        }
        Ok(inputs)
    }

    pub fn exploration_controls(&self, id: &str) -> Result<(Vec<&str>, Vec<&str>), String> {
        if !self.can_schedule(id) || self.fresh_install.as_ref().is_some_and(|f| f.exercise.is_some()) {
            return Err("Choose an isolated navigation draft without a lifecycle exercise.".into());
        }
        let case = self.scenarios.iter().find(|s| s.id == id).unwrap();
        let allowed = case.actions.iter().filter_map(|id| self.actions.iter().find(|a| &a.id==id))
            .flat_map(|a| &a.steps).filter(|s| s.tap && s.equals.is_none() && s.equals_var.is_none() && s.type_var.is_none())
            .map(|s| s.visible.as_str()).collect();
        Ok((allowed, self.inspect_only.iter().map(String::as_str).collect()))
    }

    pub fn can_schedule(&self, id: &str) -> bool {
        self.fresh_install.is_some() && !self.block.is_empty()
            && self.local.as_ref().and_then(|s| s.fixture.as_ref()).is_some_and(|f|
                f.scoped_draft && f.service_revisions.is_some() && f.simulate_post.is_none())
            && self.scenarios.iter().any(|s| s.id == id && !s.draft_only && s.mode == Mode::Navigate
                && s.expect.as_ref().is_some_and(business::Expect::covers_draft))
    }

    pub fn services(&self) -> Option<&Services> {
        self.local.as_ref().or(self.cockpit.as_ref())
    }

    fn compile(&self, case: &Scenario) -> Result<String, String> {
        identifier(&case.id)?;
        if case.draft_only && !self.local.as_ref().and_then(|s| s.fixture.as_ref())
            .is_some_and(|f| f.scoped_draft && f.service_revisions.is_some())
        {
            return Err("Draft isolation requires a scoped local fixture with pinned service revisions.".into());
        }
        if let Some(expect) = &case.expect {
            expect.validate(self, case)?;
        }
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
        if interacts && (self.services().is_none() || self.block.is_empty()) {
            return Err("Navigation requires local services and blocked request paths".into());
        }
        Ok(body)
    }

    pub fn plan(&self, dir: &Path, file: &str, id: &str) -> Result<Plan, String> {
        let case = self.scenarios.iter().find(|s| s.id == id).ok_or("Unknown catalog scenario")?;
        let yaml = self.compile(case)?;
        let mut scope = serde_json::to_string(&(&self.app, &self.block, &self.cockpit, &yaml)).map_err(|e| e.to_string())?;
        if let Some(local) = &self.local {
            scope.push_str(&serde_json::to_string(local).map_err(|e| e.to_string())?);
        }
        if let Some(version) = &self.version_name {
            scope.push_str(version);
        }
        if let Some(fresh) = &self.fresh_install {
            scope.push_str(&serde_json::to_string(fresh).map_err(|e| e.to_string())?);
        }
        if let Some(expect) = &case.expect {
            scope.push_str(&serde_json::to_string(expect).map_err(|e| e.to_string())?);
        }
        if case.draft_only {
            scope.push_str(":draft-only");
        }
        let file = path(dir, file)?;
        let out = dir
            .join("runs/_catalog")
            .join(file.file_stem().ok_or("Invalid module name")?)
            .join(id)
            .join(revision(&scope));
        Ok(Plan {
            business: Business::new(self, case, &yaml),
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

fn last_report(dir: &Path, out: &Path) -> Option<Value> {
    let folder = match std::fs::read_to_string(out.join("latest")) {
        Ok(id) if id.len() == 36 && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') => out.join(id),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => out.to_owned(),
        _ => return None,
    };
    let mut run: Value = serde_json::from_slice(&std::fs::read(folder.join("run.json")).ok()?).ok()?;
    if run.is_object() {
        run["folder"] = json!(folder.strip_prefix(dir).ok()?);
    }
    Some(run)
}

fn attempt_id(run: &Value) -> Option<&str> {
    let folder = Path::new(run["folder"].as_str()?).file_name()?;
    run["attempt"]["id"].as_str().filter(|id| folder == *id)
}

fn review_connectivity(run: &mut Value) -> bool {
    let attempt = &run["attempt"];
    let probes = &attempt["connectivity"];
    if attempt_id(run).is_none() || probes.get("previousNetwork").is_none()
        || !Connectivity::deserialize(probes).is_ok_and(|c| c.verified())
    {
        if !probes.is_null() {
            run["attempt"]["connectivity"] = Value::Null;
        }
        return false;
    }
    run["baseline"]["androidConnectivity"] == "simulated" && attempt["status"] == "passed"
}

fn review_fixture(run: &mut Value, services: &Services, draft_only: bool) {
    let Some(fixture) = &services.fixture else { return };
    let connectivity_ok = fixture.connectivity_service.is_none() || review_connectivity(run);
    if run["ok"] != true {
        return;
    }
    let baseline = &run["baseline"];
    let matching = baseline["verifiedAfter"] == true && baseline["environment"] == services.environment
        && baseline["fixture"] == fixture.id
        && fixture.service_revisions.as_ref().is_none_or(|pins| baseline["serviceRevisions"] == json!(pins));
    let draft_ok = fixture.draft_revision.as_ref().is_none_or(|revision| {
        ["before", "after"].iter().all(|key| {
            let state = &baseline["draft"][*key];
            let owned = !fixture.scoped_draft || attempt_id(run).is_some_and(|id| state["runId"] == id);
            owned && (!draft_only || state["routing"] == "draft-only")
                && state["revision"] == *revision && ["orders", "outbox", "pending", "enqueued"].iter()
                .all(|field| state[*field].as_u64() == Some(0))
        })
    });
    if matching && draft_ok && connectivity_ok {
        return;
    }
    run["ok"] = json!(false);
    run["failed"] = json!(run["failed"].as_u64().unwrap_or(0) + 1);
    if let Some(steps) = run["steps"].as_array_mut() {
        let (kind, reason) = if connectivity_ok {
            ("fixture", "Incomplete or mismatched fixture evidence. Rerun the scenario.")
        } else {
            ("prepare", "Missing or invalid Android connectivity evidence. Rerun the clean install.")
        };
        steps.push(json!({"kind":kind, "status":"fail", "index":steps.len(), "reason":reason}));
    }
}

fn describe(dir: &Path, file: &str) -> Result<Value, String> {
    let text = source(dir, file)?;
    let module = parse(&text)?;
    let mut result = serde_json::to_value(&module).map_err(|e| e.to_string())?;
    result["file"] = json!(file);
    result["parallelInstall"] = json!(module.parallel_install());
    result["regressions"] = json!(module.scenarios.iter().filter(|s| module.can_schedule(&s.id))
        .map(|s| &s.id).collect::<Vec<_>>());
    result["revision"] = json!(revision(&text));
    for (i, case) in module.scenarios.iter().enumerate() {
        let plan = module.plan(dir, file, &case.id)?;
        let mut last = last_report(dir, &plan.out).unwrap_or(Value::Null);
        if let Some(services) = module.services() {
            review_fixture(&mut last, services, case.draft_only);
        }
        plan.business.review(&mut last);
        let mut last = baseline::review(last, Some(&baseline::revision(&plan.yaml)));
        if last.is_object() {
            last["canIsolateDraft"] = json!(!case.draft_only && proposal::can_isolate(&module, &last));
        }
        result["scenarios"][i]["last"] = last;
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

    const RULES: &str = r#"
[scenarios.expect]
within_ms = 1000
sqlite = { database = "draft.db", table = "stages", before = "missing", after = 2 }
requests = [{ method = "GET", path = "/catalog", status = 200, count = 1 }]
screens = ["Cart", "Review"]
"#;

    fn watched_preview(extra: &str) -> Business {
        let source = format!("{SAMPLE}{RULES}").replace("count = 1", &format!("count = 1, timeout_ms = 1000{extra}"));
        parse(&source).unwrap().plan(Path::new("."), "catalog/demo.toml", "cart").unwrap().business
    }

    fn exchange(at: f64, status: Option<u16>, error: Option<&str>) -> bh_core::types::HttpExchange {
        use bh_core::types::*;
        HttpExchange {
            id: at as u64, request: HttpRequest { method: "GET".into(), url:"http://local.test/catalog".into(),
                host:"local.test".into(), path:"/catalog".into(), headers:vec![], body:None, started_at:at, routed:None },
            response:status.map(|status| HttpResponse {status, headers:vec![], body:None, ended_at:at+3.}),
            error:error.map(str::to_owned), timing:Timing::default(), protocol:"http".into()
        }
    }

    #[test]
    fn lab_watch_stops_only_qualifying_exchanges_and_does_not_guess_timeouts() {
        let plan = watched_preview("");
        for (status, error, now, expected) in [
            (None,None,1009.,None), (None,None,1010.,Some("Timeout")),
            (None,Some("connection closed before message completed"),11.,Some("Disconnected")),
            (None,Some("timed out"),11.,Some("Timeout")),
            (Some(500),None,15.,Some("HTTP 500")), (Some(200),None,1500.,None),
        ] {
            let mut e = exchange(10.,status,error);
            let reason = plan.network_failure(&[e.clone()], 5., now);
            assert_eq!(reason.as_deref(),expected.map(|s|format!("GET #1 · {s}")).as_deref());
            assert!(plan.network_failure(&[e.clone()],11.,now).is_none());
            e.request.path = "/other".into();
            assert!(plan.network_failure(&[e],5.,now).is_none());
        }
        let mut late = exchange(10.,Some(200),None);
        late.response.as_mut().unwrap().ended_at = 1011.;
        assert!(plan.network_failure(&[late],5.,1012.).is_some());
    }

    #[test]
    fn lab_watch_reports_specific_failures_and_keeps_pending_distinct() {
        let plan = watched_preview("");
        for (status,expected) in [("pending","Pending"),("timeout","Timeout"),
            ("client error: connection closed before message completed","Disconnected"),("500","HTTP 500")] {
            let mut result = json!({"ok":false,"steps":[{"requests":[format!("GET /catalog {status}")]}]});
            plan.review(&mut result);
            let check = result["businessChecks"].as_array().unwrap().iter().find(|c|c["label"]=="GET #1").unwrap();
            assert_eq!(check["observed"],format!("{expected} × 1"));
            assert_eq!(check["status"],"failed");
        }
    }

    #[test]
    fn lab_watch_requires_a_single_ordered_get_retry_and_checks_the_success_body() {
        use bh_core::types::BodyCapture;
        let plan = watched_preview(", retry_status = 503, response_json = { '/total' = 50 }");
        let first = exchange(10.,Some(503),None);
        let mut second = exchange(30.,Some(200),None);
        second.response.as_mut().unwrap().body = Some(BodyCapture::from_bytes(br#"{"total":50}"#,None,128));
        assert!(plan.network_failure(&[first.clone()],5.,16.).is_none());
        assert!(plan.network_failure(&[second.clone(), first.clone()],5.,40.).is_none());
        assert!(plan.network_failure(&[exchange(30.,Some(503),None),first.clone()],5.,40.).is_some());
        for (lines,expected) in [
            (vec!["GET /catalog 503","GET /catalog 200"],"passed"),
            (vec!["GET /catalog 200"],"failed"),
            (vec!["GET /catalog 200","GET /catalog 503"],"failed"),
            (vec!["GET /catalog 503","GET /catalog 200","GET /catalog 200"],"failed"),
        ] {
            let mut result = json!({"ok":true,"steps":[{"requests":lines}]});
            plan.check_json(&mut result,&[first.clone(),second.clone()]);
            assert_eq!(result["jsonChecks"]["0"]["response"],true);
            plan.review(&mut result);
            let check = result["businessChecks"].as_array().unwrap().iter().find(|c|c["label"]=="GET #1").unwrap();
            assert_eq!(check["status"],expected);
        }
        let config = format!("{SAMPLE}{RULES}").replace("count = 1", "count = 1, retry_status = 503");
        for bad in [config.replace("GET","POST"),config.replace("503","200"),config.replace("count = 1","count = 2"),
            config.replace("retry_status = 503","timeout_ms = 0")] {
            assert!(parse(&bad).is_err());
        }
    }

    #[test]
    fn lab_watch_requires_named_controls_on_every_requested_screen() {
        use bh_screenmap::tree::UiNode;
        let source = format!("{SAMPLE}{RULES}\nlabel_checks = [\"next\",\"total\"]");
        let plan = parse(&source).unwrap().plan(Path::new("."),"catalog/demo.toml","cart").unwrap();
        assert!(parse(&source.replace("[\"next\",\"total\"]","[\"absent\"]")).is_err());
        let button = |name:&str| UiNode {resource_id:"com.example.shop:id/next".into(),package:"com.example.shop".into(),
            enabled:true, clickable:true,text:name.into(),..Default::default()};
        for (label,complete,expected) in [("Next",true,"passed"),(" ",true,"failed"),("Next",false,"missing")] {
            let mut audit = plan.business.label_audit().unwrap();
            audit.observe("com.example.shop",&[button(label),UiNode {package:"other".into(),..button("")}]);
            if complete {
                audit.observe("com.example.shop",&[UiNode {resource_id:"total".into(),clickable:false,..button("50")}]);
            }
            let mut run=json!({"ok":true,"steps":[],"accessibility":audit.summary()});
            plan.business.review(&mut run);
            let check = run["businessChecks"].as_array().unwrap().iter().find(|c|c["label"]=="Unnamed controls").unwrap();
            assert_eq!(check["status"],expected);
            assert!(!run["accessibility"].to_string().contains("Next"));
        }
    }

    #[test]
    fn resource_limits_require_observations_and_reject_slow_or_janky_runs() {
        let source = format!("{SAMPLE}\n[scenarios.expect]\nmax_cpu_percent=150\nmax_rss_bytes=4096\nmax_late_percent=5");
        let plan = parse(&source).unwrap().plan(Path::new("."), "catalog/demo.toml", "cart").unwrap();
        for (cpu, rss, late, expected) in [(150,4096,json!(5),"passed"),(151,4096,json!(5),"failed"),
            (0,4097,json!(5),"failed"),(0,100,json!(6),"failed"),(0,100,Value::Null,"missing")] {
            let mut run = json!({"ok":true,"resources":{"cpuPercent":cpu,"peakRssBytes":rss,"latePercent":late}});
            plan.business.review(&mut run);
            let limits: Vec<_> = run["businessChecks"].as_array().unwrap().iter()
                .filter(|c| c["label"].as_str().unwrap().starts_with("App ")).collect();
            assert_eq!(limits.len(), 3);
            assert!(limits.iter().any(|c| c["status"] == expected));
            assert_eq!(limits.iter().all(|c| c["status"] == "passed"), expected == "passed");
        }
        assert!(parse(&source.replace("percent=5", "percent=105")).is_err());
    }

    #[test]
    fn catalog_accepts_only_valid_content_checks_and_requires_evidence() {
        let source = format!("{SAMPLE}{RULES}").replace("count = 1", "count = 1, request_json = { '/qty' = 2 }, response_json = { '/items/0/state' = 'ok' }")
            .replace("after = 2", "after = 2, column = 'state', equals = 'ready', matches = 1");
        let plan = parse(&source).unwrap().plan(Path::new("."), "catalog/demo.toml", "cart").unwrap();
        let mut run = json!({"ok":true,"steps":[{"requests":["GET /catalog 200"]}]});
        plan.business.review(&mut run);
        for label in ["Request JSON #1", "Response JSON #1", "Matching rows"] {
            assert!(run["businessChecks"].as_array().unwrap().iter().any(|c| c["label"] == label && c["status"] == "missing"));
        }
        for invalid in [source.replace("/qty", "qty"), source.replace("column = 'state'", "column = 'unsafe]'"), source.replace(", matches = 1", "")] {
            assert!(parse(&invalid).is_err());
        }
    }

    #[test]
    fn json_evidence_is_scoped_to_the_run_and_does_not_copy_values() {
        use bh_core::types::{BodyCapture, HttpRequest, HttpResponse, Timing, TrafficEvent};
        let source = format!("{SAMPLE}{RULES}").replace("count = 1",
            "count = 1, request_json = { '/qty' = 2 }, response_json = { '/items/0/state' = 'ok' }");
        let plan = parse(&source).unwrap().plan(Path::new("."), "catalog/demo.toml", "cart").unwrap();
        for (state, truncated, expected) in [("ok", false, json!(true)), ("wrong", false, json!(false)), ("ok", true, Value::Null)] {
            let store = crate::AgentStore::new(crate::AgentLimits::default());
            let body = |value: Value| BodyCapture::from_bytes(value.to_string().as_bytes(), None, 1024);
            let request = HttpRequest {
                method: "GET".into(), url: "https://example.test/catalog".into(), host: "example.test".into(),
                path: "/catalog".into(), headers: vec![], body: Some(body(json!({"qty":2}))), started_at: 12., routed: None,
            };
            let mut response = body(json!({"items":[{"state":state}], "note":"never-export"}));
            response.truncated = truncated;
            let response = HttpResponse { status: 200, headers: vec![], body: Some(response), ended_at: 13. };
            store.tag_exchange(1, "one");
            store.ingest_traffic(&TrafficEvent::ExchangeStarted { id: 1, request });
            store.ingest_traffic(&TrafficEvent::ExchangeCompleted { id: 1, response, timing: Timing::default(), protocol: "h2".into() });
            let observe = |device: &str| {
                let mut result = json!({"device":device,"startedAt":10,"durationMs":10,"steps":[{"startedAt":11}]});
                crate::lab_data::attach_traffic(&store, &mut result, Some(device), Some("dev.sample"), 10., 20., Some(&plan.business));
                result
            };
            let result = observe("one");
            assert_eq!(result["jsonChecks"]["0"]["request"], true);
            assert_eq!(result["jsonChecks"]["0"]["response"], expected);
            assert!(!result.to_string().contains("never-export"));
            assert!(observe("two")["jsonChecks"]["0"]["request"].is_null());
        }
    }

    #[test]
    fn the_synthetic_preview_requires_the_whole_path_before_review() {
        let source = include_str!("../../../docs/public/lab/preview.toml");
        let module = parse(source).unwrap();
        assert!(module.can_schedule("preview"));
        assert_eq!(module.services().unwrap().services.len(), 6);
        let plan = module.plan(Path::new("."), "catalog/preview.toml", "preview").unwrap();
        for stage in ["sign_in","signed_in","synced","summary","preview"] {
            assert!(plan.yaml.contains(stage));
        }
        assert!(parse(&source.replace("visible = \"preview\"", "visible = \"submit\", tap = true")).is_err());
    }

    #[test]
    fn offline_cart_examples_match_the_documented_verdicts() {
        use bh_engine::{replay_recording, Verdict};
        let module = parse(include_str!("../../../docs/public/lab/cart.toml")).unwrap();
        for (case, recording, verdict) in [
            ("read-total", include_str!("../../../docs/public/lab/total-pass.json"), Verdict::Pass),
            ("read-total", include_str!("../../../docs/public/lab/total-fail.json"), Verdict::Fail),
            ("read-total", include_str!("../../../docs/public/lab/total-missing.json"), Verdict::Inconclusive),
            ("open-cart", include_str!("../../../docs/public/lab/open-cart.json"), Verdict::Pass),
        ] {
            let plan = module.replay_plan(case).unwrap();
            let result = replay_recording(recording.as_bytes(), Some(plan)).unwrap();
            assert_eq!(result.verdict, verdict, "{case} · {}", result.reason);
        }
    }

    #[test]
    fn proposals_use_exact_catalog_paths_and_do_not_disclose_evidence() {
        let dir = std::env::temp_dir().join(crate::generate_token());
        std::fs::create_dir_all(dir.join("catalog")).unwrap();
        let file = "catalog/cart.toml";
        let source = format!("{SAMPLE}{RULES}");
        std::fs::write(dir.join(file), &source).unwrap();
        let info = proposal::context(&dir, None).unwrap();
        assert_eq!(info["modules"][0]["actions"][1]["parameters"], json!(["amount"]));
        for secret in ["com.example.shop", "draft.db", "An open cart", "submit", "br-s2"] {
            assert!(!info.to_string().contains(secret));
        }
        let draft = json!({"name":"Check discount","file":file,"revision":revision(&source),
            "actions":["next","verify"],"values":{"amount":"49"}});
        let validate = |args| serde_json::from_value::<proposal::Proposal>(args).unwrap().validate(&dir);
        assert_eq!(validate(draft.clone()).unwrap(), json!({"valid":true,"mode":"navigate","template":"cart","businessChecks":true}));
        let mut repair = draft.clone();
        repair["repairOf"] = json!("cart");
        assert_eq!(validate(repair.clone()).unwrap()["businessChecks"], true);
        repair["values"]["amount"] = json!("50");
        assert!(validate(repair.clone()).is_err());
        repair["requires"] = json!("A different fixture");
        repair["actions"] = json!(["verify"]);
        assert!(validate(repair).is_err());
        for (key, value) in [("actions", json!(["verify","next"])), ("actions",json!(["missing"])),
            ("values",json!({})), ("template",json!("unknown")), ("file",json!("../cart.toml")),
            ("values",json!({"amount":"{{value}}"})), ("revision",json!("old"))] {
            let mut bad = draft.clone();
            bad[key] = value;
            assert!(validate(bad).is_err());
        }
        assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(),source);
    }

    fn business_case() -> (Plan, Value) {
        let module = parse(&format!("{SAMPLE}{RULES}")).unwrap();
        let plan = module.plan(Path::new("."), "catalog/cart.toml", "cart").unwrap();
        let report = json!({
            "ok":true, "durationMs":1000, "failed":0, "guard":[],
            "runContext":{"testRevision":baseline::revision(&plan.yaml),
                "sqlite":{"database":"draft.db","table":"stages","before":"missing","after":2}},
            "steps":[
                {"kind":"await","status":"pass","screens":["Cart"],"screenSegment":1},
                {"kind":"assert","status":"pass","target":"private input"},
                {"kind":"await","status":"pass","requests":["GET /catalog 200","GET /catalog-extra 503"]},
                {"kind":"await","status":"pass","screens":["Review"],"screenSegment":1},
                {"kind":"assert","status":"pass"},{"kind":"await","status":"pass"}
            ]
        });
        (plan, report)
    }

    #[test]
    fn business_rules_are_validated_and_versioned_separately_from_driver_steps() {
        let (plan, _) = business_case();
        let changed = parse(&format!("{SAMPLE}{}", RULES.replace("1000", "1001"))).unwrap();
        let next = changed.plan(Path::new("."), "catalog/cart.toml", "cart").unwrap();
        assert_eq!(plan.yaml, next.yaml);
        assert_ne!(plan.out, next.out);
        assert_eq!(plan.business.sqlite_target(), Some(("draft.db", "stages")));
        let duplicate = RULES.replace("}]", "}, {method='GET',path='/catalog',status=500,count=1}]");
        assert!(parse(&format!("{SAMPLE}{duplicate}")).is_err());
        for (key, bad) in [("1000","0"), ("missing","unknown"), ("draft.db","../a"), ("200","999"),
            ("/catalog","/catalog?key="), ("count = 1","count = 0"), ("Review",""), ("within_ms","typo")] {
            assert!(parse(&format!("{SAMPLE}{}", RULES.replace(key, bad))).is_err(), "{key}");
        }
    }

    #[test]
    fn business_checks_match_exactly_and_omit_private_values() {
        let (plan, mut run) = business_case();
        plan.business.review(&mut run);
        assert_eq!(run["ok"], true);
        let checks = &run["businessChecks"];
        assert_eq!(checks.as_array().unwrap().len(), 9);
        assert!(checks.as_array().unwrap().iter().all(|c| c["status"] == "passed"));
        for value in ["private input", "/catalog", "draft.db", "Cart", "Review", "stages"] {
            assert!(!checks.to_string().contains(value));
        }
        for (path, change, layer, status) in [
            ("/durationMs", json!(1001), "UI", "failed"),
            ("/guard", Value::Null, "HTTP", "missing"),
            ("/steps/1/status", json!("fail"), "UI", "failed"),
            ("/runContext/testRevision", json!("other"), "UI", "failed"),
            ("/runContext/sqlite/before", json!(0), "SQLite", "failed"),
            ("/runContext/sqlite/after", json!(1), "SQLite", "failed"),
            ("/runContext/sqlite/after", json!("missing"), "SQLite", "failed"),
            ("/runContext/sqlite/after", Value::Null, "SQLite", "missing"),
            ("/runContext/sqlite/table", json!("other"), "SQLite", "missing"),
            ("/steps/2/requests", json!(["GET /catalog 404"]), "HTTP", "failed"),
            ("/steps/2/requests", json!(["GET /catalog 200","GET /catalog 500"]), "HTTP", "failed"),
            ("/steps/2/requests", json!(["GET /catalog-extra 200"]), "HTTP", "missing"),
            ("/steps/3/screens", json!(["Cart"]), "Events", "failed"),
            ("/steps/3/screenSegment", json!(2), "Events", "failed"),
            ("/steps/3/screenSegment", Value::Null, "Events", "missing"),
        ] {
            let mut changed = run.clone();
            *changed.pointer_mut(path).unwrap() = change;
            plan.business.review(&mut changed);
            plan.business.review(&mut changed);
            assert_eq!(changed["ok"], false, "{path}");
            assert_eq!(changed["failed"], 1);
            assert!(changed["businessChecks"].as_array().unwrap().iter().any(|c| c["layer"] == layer && c["status"] == status), "{path}");
        }
        run["trafficTruncated"] = json!(true);
        plan.business.review(&mut run);
        assert_eq!(run["ok"], false);
        assert_eq!(run["steps"][6]["reason"], "Business evidence incomplete");
    }

    #[test]
    fn recovery_rechecks_the_persisted_counts_even_with_verified_flags() {
        let (mut plan, mut run) = business_case();
        let spec = Delivery {
            order_id: "demo".into(), retry_after_ms: None, observe_ms: 6500,
            recover_after_commit: false, restart_receiver: true, restart_after_ack: true,
        };
        let mut module = parse(SAMPLE).unwrap();
        module.cockpit.as_mut().unwrap().fixture = Some(serde_json::from_value(json!({
            "id":"fixture", "service":"cart", "delivery":spec, "simulate_post":{"service":"cart","path":"/submit"}
        })).unwrap());
        plan.business = Business::new(&module, &module.scenarios[0], &plan.yaml);
        run["baseline"] = json!({"simulation":{"verified":true,"viaStatus":true}});
        run["delivery"] = json!({
            "verified":true, "before":0, "committed":1, "afterRecovery":1, "observedMs":6500,
            "externalQueue":{"pending":0,"enqueued":1,"acknowledged":1},
            "recovery":{"receiverExitCode":87,"pendingAtExit":1,"recoveryWrites":0,"acknowledgedAfter":1,
                "afterAck":{"receiverExitCode":88,"rows":1,"pending":0,"acknowledged":1,"interruptedLookups":1}}
        });
        plan.business.review(&mut run);
        assert_eq!(run["ok"], true);
        for path in ["/afterRecovery", "/recovery/recoveryWrites", "/externalQueue/acknowledged",
            "/recovery/afterAck/rows", "/recovery/afterAck/pending"] {
            let mut changed = run.clone();
            *changed["delivery"].pointer_mut(path).unwrap() = json!(2);
            plan.business.review(&mut changed);
            assert_eq!(changed["ok"], false, "{path}");
        }
    }

    #[test]
    fn offline_catalog_checks_preserve_the_target_and_group_final_observations() {
        use bh_engine::{Action, Fact};
        let plan = parse(SAMPLE).unwrap().replay_plan("cart").unwrap();
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].action, Action::Tap("next".into()));
        assert_eq!(plan.before["text.next"], Fact::Text("Next".into()));
        assert_eq!(plan.expect["visible.review"], Fact::Flag(true));
        assert_eq!(plan.expect["visible.submit"], Fact::Flag(true));
        assert_eq!(plan.expect["text.total"], Fact::Text("50".into()));
        assert!(parse(SAMPLE).unwrap().replay_plan("missing").is_err());
    }

    #[test]
    fn local_routes_are_independent_of_external_discovery() {
        let local = SAMPLE.replace("cockpit =", "local =");
        let plan = |text: &str| parse(text).unwrap().plan(Path::new("."), "catalog/shop.toml", "cart").unwrap();
        assert_eq!(plan(&local).yaml, plan(SAMPLE).yaml);
        assert_ne!(plan(&local).out, plan(SAMPLE).out);
        assert_ne!(plan(&local).out, plan(&local.replace("br-s2", "Cart preview")).out);
        assert!(parse(&format!("cockpit = {{ environment = 'demo', services = ['cart'] }}\n{local}")).is_err());
        assert!(parse(&local.replace("services = [\"cart\"]", "services = []")).is_err());
        assert!(parse(&local.replace("block = [\"/orders*\"]", "block = []")).is_err());
    }

    #[test]
    fn latest_attempt_replaces_only_the_catalog_preview() {
        let dir = std::env::temp_dir().join(format!("catalog-attempt-{}", std::process::id()));
        let out = dir.join("case");
        let id = "00000000-0000-4000-a000-000000000001";
        std::fs::create_dir_all(out.join(id)).unwrap();
        std::fs::write(out.join("run.json"), r#"{"ok":true}"#).unwrap();
        assert_eq!(last_report(&dir, &out).unwrap()["ok"], true);
        std::fs::write(out.join(id).join("run.json"), r#"{"ok":false,"folder":"../other"}"#).unwrap();
        std::fs::write(out.join("latest"), id).unwrap();
        let run = last_report(&dir, &out).unwrap();
        assert_eq!(run["ok"], false);
        assert_eq!(run["folder"], format!("case/{id}"));
        std::fs::write(out.join("latest"), "../other").unwrap();
        assert!(last_report(&dir, &out).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_driver_pass_cannot_replace_the_final_draft_check() {
        let dir = std::env::temp_dir().join(format!("catalog-guard-{}", std::process::id()));
        let file = "catalog/cart.toml";
        let source = SAMPLE.replace("cockpit =", "local =")
            .replace("services = [\"cart\"]", "services = ['cart'], fixture = { id = 'demo', service = 'cart', draft_revision = 'v1' }");
        let out = parse(&source).unwrap().plan(&dir, file, "cart").unwrap().out;
        std::fs::create_dir_all(dir.join("catalog")).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(dir.join(file), source).unwrap();
        let review = |report: &Value| {
            std::fs::write(out.join("run.json"), report.to_string()).unwrap();
            describe(&dir, file).unwrap()["scenarios"][0]["last"].clone()
        };
        let mut run = json!({"ok":true, "passed":1, "steps":[{"kind":"assert","status":"pass"}]});
        let incomplete = review(&run);
        assert_eq!(incomplete["ok"], false);
        assert_eq!(incomplete["steps"][1]["kind"], "fixture");
        let state = json!({"revision":"v1","orders":0,"outbox":0,"pending":0,"enqueued":0});
        run["baseline"] = json!({"environment":"br-s2","fixture":"demo","verifiedAfter":true,
            "draft":{"before":state,"after":state}});
        assert_eq!(review(&run)["ok"], true);
        let mut blocked = run.clone();
        blocked["guard"] = json!(["POST /orders"]);
        assert_eq!(review(&blocked)["ok"], false);
        for key in ["before", "after"] {
            for (field, value) in [("revision", json!("r2")), ("enqueued", json!(1)), ("orders", Value::Null)] {
                let mut changed = run.clone();
                changed["baseline"]["draft"][key][field] = value;
                assert_eq!(review(&changed)["ok"], false);
            }
        }
        run["baseline"]["fixture"] = json!("other");
        assert_eq!(review(&run)["ok"], false);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn draft_checks_are_local_exclusive_and_part_of_the_plan_revision() {
        let source = format!("fresh_install = {{ avd = 'Lab_1', apk = 'app.apk', version_code = 1 }}\nversion_name = '1'\n{SAMPLE}")
            .replace("cockpit =", "local =")
            .replace("services = [\"cart\"]", "services = ['cart'], fixture = { id = 'demo', service = 'cart', draft_revision = 'v1' }");
        let plan = |s: &str| parse(s).unwrap().plan(Path::new("."), "catalog/shop.toml", "cart").unwrap();
        assert!(!parse(&source).unwrap().parallel_install());
        assert_ne!(plan(&source).out, plan(&source.replace("'v1'", "'v2'")).out);
        assert!(parse(&source.replace("local =", "cockpit =")).is_err());
        assert!(parse(&source.replace("'v1'", "''")).is_err());
        assert!(parse(&source.replace("fixture = {", "fixture = { simulate_post = {service='cart', path='/submit'},")).is_err());
    }

    #[test]
    fn schedules_only_pinned_scoped_navigation_with_business_evidence() {
        let source = format!("fresh_install = {{ avd='Lab',apk='app.apk',version_code=1 }}\nversion_name='1'\n{SAMPLE}{RULES}")
            .replace("cockpit =", "local =")
            .replace("services = [\"cart\"]", "services=['cart'], fixture={id='demo',service='cart',scoped_draft=true,draft_revision='v1',service_revisions={cart='v1'}}");
        assert!(parse(&source).unwrap().can_schedule("cart"));
        for changed in [
            source.replace("scoped_draft=true,", ""),
            source.replace(",service_revisions={cart='v1'}", ""),
            source.replace(RULES, ""),
            source.replace("mode = \"navigate\"", "mode = \"navigate\"\ndraft_only = true"),
        ] {
            assert!(!parse(&changed).unwrap().can_schedule("cart"));
        }
    }

    #[test]
    fn service_repair_reuses_the_failure_and_expires_when_evidence_changes() {
        let dir = std::env::temp_dir().join(crate::generate_token());
        let file = "catalog/cart.toml";
        let source = format!("fresh_install = {{ avd='Lab',apk='app.apk',version_code=1 }}\nversion_name='1'\n{SAMPLE}\n[scenarios.expect]\nwithin_ms=25000")
            .replace("cockpit =", "local =")
            .replace("services = [\"cart\"]", "services=['cart'], fixture={id='demo',service='cart',scoped_draft=true,draft_revision='v1',service_revisions={cart='v1'}}");
        std::fs::create_dir_all(dir.join("catalog")).unwrap();
        std::fs::write(dir.join(file), &source).unwrap();
        let module = parse(&source).unwrap();
        let plan = module.plan(&dir, file, "cart").unwrap();
        let id = "12345678-1234-1234-1234-123456789012";
        let folder = plan.out.join(id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(plan.out.join("latest"), id).unwrap();
        let state = json!({"runId":id,"revision":"v1","orders":0,"outbox":0,"pending":0,"enqueued":0,"routing":"order-events","canIsolate":true});
        let mut report = json!({"ok":false,"failed":1,"guard":[],"attempt":{"id":id,"status":"failed"},
            "runContext":{"testRevision":baseline::revision(&plan.yaml)},"durationMs":100,
            "steps":[{"kind":"await","status":"pass"},{"kind":"await","status":"pass"},
                {"kind":"await","status":"pass"},{"kind":"await","status":"pass"},
                {"kind":"assert","status":"pass"},{"kind":"assert","status":"pass"},{"kind":"fixture","status":"fail"}],
            "baseline":{"verifiedAfter":false,"environment":"br-s2","fixture":"demo","serviceRevisions":{"cart":"v1"},
                "draft":{"before":state,"after":state}}});
        report["baseline"]["draft"]["after"]["enqueued"] = json!(1);
        let write = |data: &Value| std::fs::write(folder.join("run.json"), data.to_string()).unwrap();
        write(&report);
        let propose = || proposal::Proposal::for_failure(&dir, file, &revision(&source), "cart", id);
        let draft = propose().unwrap();
        let prepare = |id| draft.prepare(&dir, &mut parse(&source).unwrap(), id);
        assert!(prepare("cart").is_err());
        let mut original = json!(module.scenarios[0]);
        let next = json!(prepare("isolated").unwrap());
        for key in ["id","name","requires","draft_only"] { original[key] = next[key].clone(); }
        assert_eq!(next, original);
        assert_eq!(next["draft_only"], true);
        assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(), source);
        for (key, value) in [
            ("/guard", json!(["blocked"])), ("/attempt/status", json!("stopped")), ("/durationMs", json!(26000)),
            ("/baseline/draft/before/canIsolate", json!(false)), ("/baseline/draft/after/orders", json!(1)),
            ("/baseline/serviceRevisions/cart", json!("old")), ("/baseline/draft/after/runId", json!("other")),
            ("/baseline/draft/after/enqueued", json!(0)), ("/baseline/draft/after/routing", json!("draft-only")),
        ] {
            let mut changed = report.clone();
            *changed.pointer_mut(key).unwrap() = value;
            write(&changed);
            assert!(propose().is_err(), "{key}");
        }
        report["baseline"]["draft"]["after"]["enqueued"] = json!(2);
        write(&report);
        assert!(prepare("isolated").is_err());
    }

    #[test]
    fn scoped_drafts_bind_both_snapshots_to_the_clean_install() {
        let spec = "fresh_install = { avd = 'Lab_1', apk = 'app.apk', version_code = 1 }\nversion_name = '1'\n";
        let source = format!("{spec}{SAMPLE}").replace("cockpit =", "local =")
            .replace("services = [\"cart\"]", "services = ['cart'], fixture = { id = 'demo', service = 'cart', scoped_draft = true, draft_revision = 'v1', post_reads = [{ service = 'cart', path = '/events' }] }");
        let module = parse(&source).unwrap();
        assert!(module.parallel_install());
        assert!(parse(&source.replace(spec, "")).is_err());
        assert!(parse(&source.replace("draft_revision = 'v1',", "")).is_err());
        let legacy = parse(&source.replace("scoped_draft = true,", "")).unwrap();
        assert!(!legacy.parallel_install());
        let plan = |m: &Module| m.plan(Path::new("."), "catalog/shop.toml", "cart").unwrap();
        assert_ne!(plan(&module).out, plan(&legacy).out);
        let services = module.services().unwrap();
        let state = json!({"revision":"v1","runId":"one","orders":0,"outbox":0,"pending":0,"enqueued":0});
        let mut run = json!({"ok":true,"folder":"runs/one","attempt":{"id":"one"},
            "baseline":{"environment":services.environment,"fixture":"demo","verifiedAfter":true,
                "draft":{"before":state,"after":state}}});
        review_fixture(&mut run, services, false);
        assert_eq!(run["ok"], true);
        let isolated = source.replace("mode = \"navigate\"", "mode = \"navigate\"\ndraft_only = true");
        assert!(parse(&isolated).is_err());
        let pinned = isolated.replace("scoped_draft = true", "scoped_draft = true, service_revisions = {cart='v1'}");
        let repaired = parse(&pinned).unwrap();
        assert!(repaired.draft_only("cart"));
        assert_ne!(plan(&repaired).out, plan(&parse(&pinned.replace("draft_only = true", "")).unwrap()).out);
        let mut wrong = run.clone();
        review_fixture(&mut wrong, services, true);
        assert_eq!(wrong["ok"], false);
        for side in ["before", "after"] {
            run["baseline"]["draft"][side]["routing"] = json!("draft-only");
        }
        review_fixture(&mut run, services, true);
        assert_eq!(run["ok"], true);
        for path in ["/baseline/draft/before/runId", "/baseline/draft/after/runId", "/folder", "/attempt/id"] {
            let mut other = run.clone();
            *other.pointer_mut(path).unwrap() = json!("two");
            review_fixture(&mut other, services, false);
            assert_eq!(other["ok"], false);
        }
    }

    #[test]
    fn fresh_launch_is_versioned_and_bound_to_local_inputs() {
        let spec = "fresh_install = { avd = \"Lab_1\", apk = \"app.apk\", version_code = 12 }\nversion_name = \"1.2\"\n";
        let no_data = format!("{spec}{SAMPLE}");
        assert!(parse(&no_data).is_err());
        let text = no_data.replace("services = [\"cart\"]", "services = [\"cart\"], fixture = { id = \"demo-v1\", service = \"cart\" }");
        let plan = |src: &str| parse(src).unwrap().plan(Path::new("."), "catalog/shop.toml", "cart").unwrap();
        let cold = plan(&text);
        assert!(!parse(&text).unwrap().parallel_install());
        let local = text.replace("cockpit =", "local =");
        assert!(parse(&local).unwrap().parallel_install());
        assert!(!parse(&local.replace(spec, "")).unwrap().parallel_install());
        let submit = local.replace("fixture = {", "fixture = { simulate_post = {service='cart', path='/submit'},");
        assert!(parse(&submit).unwrap().parallel_install());
        let audited = submit.replace("version_code = 12", "version_code = 12, outbox = { database = 'app.db', table = 'pending' }");
        assert!(parse(&audited).unwrap().parallel_install());
        assert_ne!(plan(&submit).out, plan(&audited).out);
        assert_ne!(plan(&audited).out, plan(&audited.replace("pending", "retry")).out);
        assert!(parse(&audited.replace("local =", "cockpit =")).is_err());
        assert!(parse(&audited.replace("simulate_post = {service='cart', path='/submit'},", "")).is_err());
        assert!(parse(&audited.replace("app.db", "../app.db")).is_err());
        assert!(parse(&audited.replace("pending", "pending] WHERE 0")).is_err());
        let delivery = audited.replace("simulate_post =", "delivery = {order_id='sample', retry_after_ms=2000, observe_ms=6000}, simulate_post =");
        assert_ne!(plan(&audited).out, plan(&delivery).out);
        let recovery = delivery.replace("observe_ms=6000", "observe_ms=6000, recover_after_commit=true");
        assert_ne!(plan(&delivery).out, plan(&recovery).out);
        assert_eq!(plan(&delivery).out, plan(&recovery.replace("recover_after_commit=true", "recover_after_commit=false")).out);
        assert!(parse(&recovery.replace("recover_after_commit=true", "recover_after_commit='yes'")).is_err());
        let restart = delivery.replace("retry_after_ms=2000", "restart_receiver=true");
        assert_ne!(plan(&restart).out, plan(&recovery).out);
        let twice = restart.replace("restart_receiver=true", "restart_receiver=true, restart_after_ack=true");
        let relaunch = |s: &str| s.replace("table = 'pending'", "table = 'pending', restart_client=true");
        assert!(parse(&relaunch(&restart)).is_err());
        assert!(parse(&relaunch(&audited)).is_err());
        assert_ne!(plan(&relaunch(&twice)).out, plan(&twice).out);
        assert_eq!(plan(&relaunch(&twice).replace("restart_client=true", "restart_client=false")).out, plan(&twice).out);
        assert_ne!(plan(&twice).out, plan(&restart).out);
        assert_eq!(plan(&twice.replace("restart_after_ack=true", "restart_after_ack=false")).out, plan(&restart).out);
        assert!(parse(&delivery.replace("observe_ms=6000", "observe_ms=6000, restart_after_ack=true")).is_err());
        assert!(parse(&twice.replace("restart_after_ack=true", "restart_after_ack='yes'")).is_err());
        assert!(parse(&restart.replace("restart_receiver=true", "restart_receiver=false")).is_err());
        assert!(parse(&restart.replace("restart_receiver=true", "restart_receiver=true, retry_after_ms=1000")).is_err());
        assert!(parse(&restart.replace("restart_receiver=true", "restart_receiver=true, recover_after_commit=true")).is_err());
        assert!(parse(&restart.replace(", outbox = { database = 'app.db', table = 'pending' }", "")).is_err());
        assert!(parse(&delivery.replace("local =", "cockpit =")).is_err());
        assert!(parse(&delivery.replace("simulate_post = {service='cart', path='/submit'},", "")).is_err());
        for invalid in ["0", "2000", "15001"] {
            assert!(parse(&delivery.replace("6000", invalid)).is_err());
        }
        assert!(!parse(&submit.replace("local =", "cockpit =")).unwrap().parallel_install());
        for source in [&local, &submit] {
            let lookup = source.replace("fixture = {", "fixture = { post_reads = [{service='cart', path='/lookup'}],");
            assert!(!parse(&lookup).unwrap().parallel_install());
        }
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
    fn simulated_connectivity_requires_probes_from_this_attempt() {
        let services: Services = serde_json::from_value(json!({
            "environment":"shop", "services":["cart"],
            "fixture":{"id":"demo", "service":"cart", "connectivity_service":"cart"}
        })).unwrap();
        let mut run = json!({
            "ok":true, "steps":[], "folder":"runs/one",
            "baseline":{"verifiedAfter":true, "environment":"shop", "fixture":"demo", "androidConnectivity":"simulated"},
            "attempt":{"id":"one", "status":"passed"}
        });
        let reviewed = |mut result: Value| {
            review_fixture(&mut result, &services, false);
            result
        };
        let legacy = reviewed(run.clone());
        assert_eq!(legacy["ok"], false);
        assert_eq!(crate::lab::baseline::classify(&legacy), Some("setup"));
        run["attempt"]["connectivity"] = json!({"previousNetwork":100,"network":101,"wifi":true,"http":204,"https":204});
        assert_eq!(reviewed(run.clone())["ok"], true);
        let mut missing = run.clone();
        missing["attempt"]["connectivity"].as_object_mut().unwrap().remove("previousNetwork");
        assert_eq!(reviewed(missing)["ok"], false);
        let mut disconnected = run.clone();
        disconnected["attempt"]["connectivity"]["previousNetwork"] = Value::Null;
        assert_eq!(reviewed(disconnected)["ok"], true);
        for (key, value) in [("network", 100), ("http", 403), ("https", 200)] {
            let mut invalid = run.clone();
            invalid["attempt"]["connectivity"][key] = json!(value);
            let result = reviewed(invalid);
            assert_eq!(result["ok"], false);
            assert!(result["attempt"]["connectivity"].is_null());
        }
        run["attempt"]["status"] = json!("stopped");
        assert_eq!(reviewed(run.clone())["ok"], false);
        let mut stopped = run.clone();
        stopped["ok"] = json!(false);
        stopped["baseline"] = Value::Null;
        assert_eq!(reviewed(stopped.clone()), stopped);
        run["attempt"]["status"] = json!("passed");
        run["folder"] = json!("runs/two");
        assert_eq!(reviewed(run)["ok"], false);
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
    fn service_revisions_cover_the_exact_set_and_travel_with_the_report() {
        let base = SAMPLE.replace("services = [\"cart\"]", "services = ['cart', 'stock'], fixture = { id = 'demo', service = 'cart' }");
        let pin = |versions: &str| base.replace("service = 'cart'", &format!("service = 'cart', service_revisions = {{ {versions} }}"));
        for invalid in ["", "cart='v1'", "cart='v1', other='v2'", "cart='v1', stock=''", "cart='v1', stock='../file'"] {
            assert!(parse(&pin(invalid)).is_err());
        }
        let first = parse(&pin("cart='v1', stock='v2'")).unwrap();
        let second = parse(&pin("cart='v1', stock='v3'")).unwrap();
        let path = |m: &Module| m.plan(Path::new("."), "catalog/demo.toml", "cart").unwrap().out;
        assert_ne!(path(&first), path(&second));
        let mut run = json!({"ok":true,"steps":[],"baseline":{"verifiedAfter":true,"fixture":"demo","environment":"br-s2",
            "serviceRevisions":{"cart":"v1","stock":"v2"}}});
        review_fixture(&mut run, first.services().unwrap(), false);
        assert_eq!(run["ok"], true);
        review_fixture(&mut run, second.services().unwrap(), false);
        assert_eq!(run["ok"], false);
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
            draft_only: false,
            expect: None,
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
            draft_only: false,
            expect: None,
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
        for (yaml, matches) in [(&plan.yaml[..], true), ("other", false)] {
            let report = json!({"ok":true,"runContext":{"testRevision":crate::lab::baseline::revision(yaml)}});
            std::fs::write(plan.out.join("run.json"), report.to_string()).unwrap();
            let last = &describe(&dir, file).unwrap()["scenarios"][1]["last"];
            assert_eq!(last["revisionMatches"], matches);
            assert_eq!(last["ok"], true);
        }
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
