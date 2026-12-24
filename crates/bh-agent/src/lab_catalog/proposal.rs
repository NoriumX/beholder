use super::*;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub file: String,
    pub revision: String,
    name: String,
    #[serde(default)]
    feature: Option<String>,
    #[serde(default)]
    requires: Option<String>,
    actions: Vec<String>,
    #[serde(default)]
    values: BTreeMap<String, String>,
    template: Option<String>,
    #[serde(rename = "repairOf")]
    repair_of: Option<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none", rename = "serviceRepair")]
    pub service_repair: Option<Repair>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Repair {
    attempt: String,
    enqueued: u64,
}

pub(super) fn can_isolate(module: &Module, run: &Value) -> bool {
    let Some(services) = &module.local else { return false };
    let Some(fixture) = services.fixture.as_ref().filter(|f| f.scoped_draft) else { return false };
    let Some(pins) = &fixture.service_revisions else { return false };
    let Some(id) = attempt_id(run) else { return false };
    let baseline = &run["baseline"];
    let before = &baseline["draft"]["before"];
    let after = &baseline["draft"]["after"];
    run["ok"] == false && run["failed"] == 1 && run["revisionMatches"] == true
        && run["attempt"]["status"] == "failed" && run["guard"] == json!([])
        && run["steps"].as_array().is_some_and(|steps| steps.split_last().is_some_and(|(end, previous)|
            end["kind"] == "fixture" && end["status"] == "fail" && !previous.is_empty()
                && previous.iter().all(|step| step["status"] == "pass")))
        && baseline["environment"] == services.environment && baseline["fixture"] == fixture.id
        && baseline["serviceRevisions"] == json!(pins) && baseline["verifiedAfter"] == false
        && [before, after].iter().all(|s| s["runId"] == id && s["revision"].as_str() == fixture.draft_revision.as_deref()
            && s["routing"] == "order-events" && s["orders"] == 0 && s["outbox"] == 0 && s["pending"] == 0)
        && before["canIsolate"] == true && before["enqueued"] == 0 && after["enqueued"].as_u64().is_some_and(|n| n > 0)
        && run["businessIncomplete"] != true && run["businessChecks"].as_array().is_some_and(|checks|
            !checks.is_empty() && checks.iter().all(|c| c["status"] == "passed" || (c["layer"] == "Queue" && c["status"] == "failed")))
}

pub fn context(root: &Path, file: Option<&str>) -> Result<Value, String> {
    let (catalog, errors) = list(root);
    let modules: Vec<_> = catalog.iter().filter(|m| file.is_none_or(|f| m["file"] == f))
        .map(|m| {
            let actions: Vec<_> = m["actions"].as_array().into_iter().flatten().map(|a| {
                let steps = a["steps"].as_array().into_iter().flatten();
                let keys: BTreeSet<_> = steps.clone().flat_map(|s| [s["equals_var"].as_str(),s["type_var"].as_str()]).flatten().collect();
                json!({"id":a["id"],"name":a["name"],"from":a["from"],"to":a["to"],"parameters":keys,
                    "interaction": steps.into_iter().any(|s| s["tap"] == true || s["type_var"].is_string())})
            }).collect();
            let cases: Vec<_> = m["scenarios"].as_array().into_iter().flatten()
                .map(|s| json!({"id":s["id"],"actions":s["actions"],"mode":s["mode"],"businessChecks":s["expect"].is_object()})).collect();
            json!({"file":m["file"],"revision":m["revision"],"actions":actions,"scenarios":cases,"freshInstall":m["fresh_install"].is_object()})
        }).collect();
    if file.is_some() && modules.is_empty() {
        return Err("Unknown or invalid catalog. Refresh Lab.".into());
    }
    Ok(json!({"modules":modules,"invalidCatalogs":errors.len()}))
}

impl Proposal {
    pub fn for_failure(root: &Path, file: &str, revision: &str, row: &str, attempt: &str) -> Result<Self, String> {
        let module = load(root, file, revision)?;
        let case = module.scenarios.iter().find(|s| s.id == row).ok_or("Unknown scenario.")?;
        let data = describe(root, file)?;
        let last = &data["scenarios"].as_array().and_then(|cases| cases.iter().find(|c| c["id"] == row))
            .ok_or("Refresh the current scenario.")?["last"];
        if data["revision"] != revision || last["canIsolateDraft"] != true || attempt_id(last) != Some(attempt) {
            return Err("The current failure does not support automatic isolation. Refresh the diagnosis.".into());
        }
        let mut draft = Self {
            file: file.into(), revision: revision.into(), name: format!("{} · Draft only", case.name),
            feature: Some(case.feature.clone()), requires: Some("Clean install with draft-only event routing".into()),
            actions: case.actions.clone(), values: case.values.clone(), template: Some(row.into()), repair_of: Some(row.into()),
            service_repair: Some(Repair { attempt: attempt.into(), enqueued: last["baseline"]["draft"]["after"]["enqueued"]
                .as_u64().ok_or("Missing queue evidence.")? }),
        };
        draft.check(&module)?;
        Ok(draft)
    }

    pub fn prepare(&self, root: &Path, module: &mut Module, id: &str) -> Result<Scenario, String> {
        let evidence = self.service_repair.as_ref().ok_or("This proposal cannot change services.")?;
        let row = self.repair_of.as_deref().ok_or("Missing source scenario.")?;
        if self != &Self::for_failure(root, &self.file, &self.revision, row, &evidence.attempt)?
            || module.scenarios.iter().any(|s| s.id == id)
        {
            return Err("Review the current evidence before approving a separate scenario.".into());
        }
        let mut next = module.scenarios.iter().find(|s| s.id == row).ok_or("Unknown scenario.")?.clone();
        next.id = id.into();
        next.name.clone_from(&self.name);
        next.requires = self.requires.clone().ok_or("Missing routing prerequisite.")?;
        next.draft_only = true;
        module.compile(&next)?;
        module.scenarios.push(next.clone());
        Ok(next)
    }

    pub fn validate(&mut self, root: &Path) -> Result<Value, String> {
        let module = load(root, &self.file, &self.revision)
            .map_err(|_| "Catalog missing, invalid or changed. Refresh context and review again.")?;
        self.check(&module)
    }

    pub(super) fn check(&mut self, module: &Module) -> Result<Value, String> {
        if !(1..=64).contains(&self.actions.len()) || self.values.len() > 128 {
            return Err("Use 1–64 actions and at most 128 parameters.".into());
        }
        if let Some(id) = &self.repair_of {
            if self.template.as_ref().is_some_and(|t| t != id) {
                return Err("The repair must retain the original template.".into());
            }
            self.template = Some(id.clone());
        }
        let mut matches = module.scenarios.iter().filter(|s| s.actions == self.actions);
        let source = if let Some(id) = &self.template {
            Some(matches.find(|s| s.id == *id).ok_or("Use a template with the same ordered actions.")?)
        } else {
            let first = matches.next();
            if matches.next().is_some() {
                return Err("Choose a template. Multiple scenarios use this path.".into());
            }
            first
        };
        let feature = self.feature.clone().or_else(|| source.map(|s| s.feature.clone())).ok_or("Supply feature for a new path.")?;
        let requires = self.requires.clone().or_else(|| source.map(|s| s.requires.clone())).ok_or("Supply requires for a new path.")?;
        if self.service_repair.is_none() && self.repair_of.is_some() && source.is_some_and(|s| s.values == self.values && s.requires == requires) {
            return Err("A repair must change the starting condition or a parameter.".into());
        }
        for value in [&self.name, &feature, &requires].into_iter().chain(self.values.values()) {
            fixed_value(value)?;
            if value.len() > 2048 {
                return Err("Limit each field to 2048 bytes.".into());
            }
        }
        let mut navigate = module.fresh_install.is_some();
        let mut keys = BTreeSet::new();
        let mut previous = None;
        for id in &self.actions {
            let action = module.actions.iter().find(|a| a.id == *id).ok_or("Unknown action. Record missing interactions in Lab.")?;
            if previous.is_some_and(|state| state != &action.from) {
                return Err("Disconnected steps. Check the entry and exit states.".into());
            }
            previous = Some(&action.to);
            for step in &action.steps {
                navigate |= step.interacts();
                keys.extend(step.type_var.iter().chain(step.equals_var.iter()));
            }
        }
        if keys != self.values.keys().collect() {
            return Err("Supply exactly the parameters declared by the selected actions.".into());
        }
        let case = Scenario {
            draft_only: self.service_repair.is_some(),
            id: "draft".into(), name: self.name.clone(), feature, requires,
            mode: if navigate { Mode::Navigate } else { Mode::Inspect },
            actions: self.actions.clone(), values: self.values.clone(),
            expect: source.and_then(|s| s.expect.clone()),
        };
        module.compile(&case).map_err(|_| "The catalog rejected the scenario. Check the mode, services and expected results.")?;
        self.template = source.map(|s| s.id.clone());
        Ok(json!({"valid":true,"mode":case.mode,"template":self.template,"businessChecks":case.expect.is_some()}))
    }
}
