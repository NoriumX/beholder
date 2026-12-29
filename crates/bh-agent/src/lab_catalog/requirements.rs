use super::{identifier, parse, path, revision, source, Exercise};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

static EDIT: Mutex<()> = Mutex::new(());
const LIMIT: usize = 256 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    requirements: Vec<Requirement>,
    #[serde(default)]
    variations: Vec<Variation>,
    #[serde(default)]
    quarantine: Vec<Hold>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    #[serde(rename="ref")]
    case: String,
    revision: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Variation {
    from: String,
    title: String,
    fixture: String,
    layer: Option<String>,
    probe: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    id: String,
    title: String,
    priority: String,
    cases: Vec<String>,
    expected: Option<String>,
    generate: Option<Recipe>,
    #[serde(default)]
    probe: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Recipe {
    from: String,
    exercise: Option<Exercise>,
    fixture: Option<String>,
    retry_path: Option<String>,
    apk: Option<String>,
    version_code: Option<u32>,
    version_name: Option<String>,
    #[serde(default)]
    values: std::collections::BTreeMap<String,String>,
}

fn reference<'a>(dir: &Path, reference: &'a str) -> Result<(&'a str, &'a str), String> {
    let (file, id) = reference.split_once('#').ok_or("Use catalog/file.toml#scenario")?;
    path(dir, file)?;
    identifier(id)?;
    Ok((file, id))
}

fn generate(dir: &Path, recipe: &Recipe) -> Result<(Value, String), String> {
    let (file, id) = reference(dir, &recipe.from)?;
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    let seed = root.join(file);
    if seed.canonicalize().ok().as_ref() != Some(&seed) {
        return Err("Choose a local catalog file inside Lab.".into());
    }
    let mut module = parse(&source(dir, file)?)?;
    if !module.can_schedule(id) {
        return Err("Choose a pinned, isolated clean install with draft checks.".into());
    }
    module.scenarios.retain(|case| case.id == id);
    let case = &mut module.scenarios[0];
    for (key,value) in &recipe.values {
        let steps = module.actions.iter().filter(|a| case.actions.contains(&a.id)).flat_map(|a| &a.steps);
        let typed = steps.clone().any(|step| step.type_var.as_ref() == Some(key));
        let output = steps.clone().any(|step| step.equals_var.as_ref() == Some(key));
        if typed == output || !case.values.contains_key(key) || value.trim().is_empty() || value.len()>80 ||
            value.chars().any(char::is_control) || (typed && !super::numeric_input(value)) {
            return Err("Use declared numeric inputs and distinct expected output variables.".into());
        }
        case.values.insert(key.clone(),value.clone());
    }
    let fresh = module.fresh_install.as_mut().unwrap();
    if fresh.exercise.is_some() {
        return Err("Generate from the original draft.".into());
    }
    fresh.exercise = recipe.exercise;
    if matches!(recipe.exercise, Some(Exercise::Denied | Exercise::Granted)) {
        fresh.grant.retain(|p| p != "android.permission.POST_NOTIFICATIONS");
    }
    if let Some(apk) = &recipe.apk {
        fresh.apk = apk.clone();
        if let Some(code) = recipe.version_code { fresh.version_code = code; }
        if recipe.version_name.is_some() { module.version_name.clone_from(&recipe.version_name); }
    }
    if let Some(fixture) = &recipe.fixture {
        module.local.as_mut().unwrap().fixture.as_mut().unwrap().id = fixture.clone();
    }
    if let Some(path) = &recipe.retry_path {
        module.scenarios[0].expect.as_mut().unwrap().retry(path)?;
    }
    let mut text = toml::to_string(&module).map_err(|e| e.to_string())?;
    let name = format!("plan-{}", revision(&text));
    module.name = format!("{} · {}", module.name, &name[5..11]);
    text = toml::to_string(&module).map_err(|e| e.to_string())?;
    if !parse(&text)?.can_schedule(id) { return Err("Invalid generated draft.".into()); }
    let file = format!("catalog/{name}.toml");
    Ok((json!({"file":file,"scenario":id,"revision":revision(&text)}), text))
}

fn document(dir: &Path, text: &str) -> Result<(Value, Document), String> {
    if text.len() > LIMIT { return Err("Requirements exceed 256 KiB.".into()); }
    let value = if text.is_empty() { json!({"version":1,"requirements":[]}) }
        else { serde_json::from_str(text).map_err(|e| e.to_string())? };
    let doc: Document = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    if doc.version != 1 || doc.requirements.len() > 200 { return Err("Use version 1 and up to 200 requirements.".into()); }
    let mut held = BTreeSet::new();
    for h in &doc.quarantine {
        reference(dir,&h.case)?;
        if h.reason.trim().is_empty() || h.reason.len()>160 || h.reason.chars().any(char::is_control)
            || h.revision.is_empty() || !held.insert(&h.case) || held.len()>200 {
            return Err("Choose distinct cases with a revision and a short quarantine reason.".into());
        }
    }
    let layer = |value:&Option<String>| value.as_deref().is_none_or(|s|matches!(s,"UI"|"HTTP"|"SQLite"|"SQL"|"Events"|"Queue"|"Recovery"));
    let mut variations = BTreeSet::new();
    for v in &doc.variations {
        reference(dir, &v.from)?;
        identifier(&v.fixture)?;
        if !layer(&v.layer) || !variations.insert((&v.from, &v.fixture)) || v.title.trim().is_empty() || v.title.len() > 240 || variations.len() > 200 {
            return Err("Use up to 200 distinct named fixture variations.".into());
        }
    }
    let mut ids = BTreeSet::new();
    for r in &doc.requirements {
        identifier(&r.id)?;
        if !layer(&r.expected) || (r.expected.is_some() && !r.probe) || !ids.insert(r.id.to_lowercase()) || r.title.trim().is_empty() || r.title.len() > 240 ||
            !matches!(r.priority.as_str(), "high" | "normal" | "low") || r.cases.len() > 100 {
            return Err("Use unique IDs, short titles, high/normal/low priority and up to 100 cases.".into());
        }
        for case in &r.cases { reference(dir, case)?; }
        if let Some(g) = &r.generate {
            reference(dir, &g.from)?;
            if let Some(f) = &g.fixture {
                identifier(f)?;
                if doc.variations.iter().any(|v| v.from == g.from && v.fixture == *f && v.probe != r.probe) {
                    return Err("Keep the expected outcome of the selected variation.".into());
                }
            }
            if g.retry_path.is_some() && g.fixture.is_none() ||
                g.apk.is_none() && (g.version_name.is_some() || g.version_code.is_some() || (g.exercise.is_none() && g.fixture.is_none() && g.values.is_empty())) ||
                g.apk.as_ref().is_some_and(|name| name.contains(['/', '\\']) || name.starts_with('.') || !name.ends_with(".apk")) {
                return Err("Choose a local APK, Android exercise or named fixture. Recovery requires a fixture.".into());
            }
        } else if r.probe {
            return Err("Fault probes require a generated variant.".into());
        }
    }
    Ok((value, doc))
}

fn current(dir: &Path) -> Result<String, String> {
    let file = dir.join("requirements.json");
    match file.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Ok(m) if m.is_file() && (1..=LIMIT as u64).contains(&m.len()) => fs::read_to_string(file).map_err(|e| e.to_string()),
        _ => Err("Use a regular, nonempty requirements.json inside Lab, up to 256 KiB.".into())
    }
}

pub fn read(dir: &Path) -> Result<Value, String> {
    let text = current(dir)?;
    let (mut value, doc) = document(dir, &text)?;
    let mut proposals = json!({});
    for r in doc.requirements {
        if let Some(g) = r.generate {
            proposals[&r.id] = generate(dir, &g).map(|p| p.0).unwrap_or_else(|error| json!({"error":error}));
        }
    }
    value["proposals"] = proposals;
    value["revision"] = json!(revision(&text));
    Ok(value)
}

fn check(dir: &Path, expected: &str) -> Result<String, String> {
    let text = current(dir)?;
    if revision(&text) != expected { return Err("Requirements changed. Refresh Lab first.".into()); }
    Ok(text)
}

fn write_new(file: &Path, text: &str) -> Result<(), String> {
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut out = opts.open(file).map_err(|e| e.to_string())?;
    out.write_all(text.as_bytes()).and_then(|_| out.sync_all()).map_err(|e| e.to_string())
}

pub fn save(dir: &Path, expected: &str, requirements: Value) -> Result<Value, String> {
    update(dir,expected,"requirements",requirements)
}

pub fn quarantine(dir:&Path,expected:&str,holds:Value)->Result<Value,String>{
    update(dir,expected,"quarantine",holds)
}

pub fn is_quarantined(dir:&Path,expected:&str,file:&str,id:&str,revision:&str)->Result<bool,String>{
    let (_,doc)=document(dir,&check(dir,expected)?)?;
    let key=format!("{file}#{id}");
    Ok(doc.quarantine.iter().any(|h|h.case==key && h.revision==revision))
}

fn update(dir:&Path,expected:&str,field:&str,items:Value)->Result<Value,String>{
    let _edit = EDIT.lock().map_err(|e| e.to_string())?;
    let previous = check(dir, expected)?;
    let (mut value, _) = document(dir, &previous)?;
    value[field] = items;
    let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    let (_,doc) = document(dir,&text)?;
    if field=="quarantine" {
        for h in doc.quarantine {
            let (file,id)=reference(dir,&h.case)?;
            if scheduled(dir,expected,file,id,&h.revision)? || !super::load(dir,file,&h.revision)?.can_schedule(id) {
                return Err("Quarantine requires a linked clean draft.".into());
            }
        }
    }
    let file = dir.join("requirements.json");
    if check(dir, expected)?.is_empty() {
        write_new(&file, &text)?;
    } else {
        let tmp = dir.join(format!(".requirements-{}", crate::generate_token()));
        write_new(&tmp, &text)?;
        if let Err(e) = check(dir, expected).and_then(|_| fs::rename(&tmp, file).map_err(|e| e.to_string())) {
            let _ = fs::remove_file(tmp);
            return Err(e);
        }
    }
    read(dir)
}

pub fn approve(dir: &Path, expected: &str, id: &str, revision: &str) -> Result<(), String> {
    let _edit = EDIT.lock().map_err(|e| e.to_string())?;
    let (_, doc) = document(dir, &check(dir, expected)?)?;
    let recipe = doc.requirements.iter().find(|r| r.id == id).and_then(|r| r.generate.as_ref()).ok_or("No proposal")?;
    let (proposal, text) = generate(dir, recipe)?;
    if proposal["revision"] != revision { return Err("The source changed. Review the proposal again.".into()); }
    write_new(&path(dir, proposal["file"].as_str().unwrap())?, &text)
}

pub fn scheduled(dir: &Path, expected: &str, file: &str, id: &str, revision: &str) -> Result<bool, String> {
    let (_, doc) = document(dir, &check(dir, expected)?)?;
    let key = format!("{file}#{id}");
    let mut found = false;
    for r in doc.requirements {
        if r.cases.contains(&key) {
            if r.probe { return Ok(true); }
            found = true;
        }
        if let Some(recipe) = r.generate {
            if let Ok((p, _)) = generate(dir, &recipe) {
                if p["file"] == file && p["scenario"] == id && p["revision"] == revision {
                    if r.probe { return Ok(true); }
                    found = true;
                }
            }
        }
    }
    if found { Ok(false) } else { Err("Review the current requirements before running this case.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_only_the_build_keeps_the_comparison_contract() {
        let mut module = parse(include_str!("../../../../docs/public/lab/preview.toml")).unwrap();
        let before = module.contract("preview");
        module.fresh_install.as_mut().unwrap().apk = "another.apk".into();
        module.fresh_install.as_mut().unwrap().version_code = 5;
        module.version_name = Some("2.0".into());
        assert_eq!(before,module.contract("preview"));
        module.block.push("/other*".into());
        assert_ne!(before,module.contract("preview"));
    }

    #[test]
    fn variation_suggestions_survive_review_and_reject_unknown_fields() {
        let dir = lab();
        let file = dir.join("requirements.json");
        let mut doc = json!({"version":1,"requirements":[],"variations":[{"title":"Expired","from":"catalog/preview.toml#preview","fixture":"sample-expired","probe":true}]});
        fs::write(&file,doc.to_string()).unwrap();
        let current = read(&dir).unwrap();
        assert_eq!(save(&dir,current["revision"].as_str().unwrap(),json!([])).unwrap()["variations"],doc["variations"]);
        doc["variations"][0]["command"] = json!("unknown");
        fs::write(file,doc.to_string()).unwrap();
        assert!(read(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn guarded_inputs_are_bound_to_typing_and_output_variables() {
        let dir = lab();
        let source = include_str!("../../../../docs/public/lab/preview.toml")
            .replace("steps = [{ visible = \"sign_in\"", "steps = [{ visible = \"quantity\", type_var = \"qty\" }, { visible = \"decision\", equals_var = \"result\" }, { visible = \"sign_in\"")
            .replace("mode = \"navigate\"","mode = \"navigate\"\nvalues = {qty = \"2\", result = \"Accepted\"}");
        fs::write(dir.join("catalog/form.toml"),source).unwrap();
        let recipe=|values:Value|serde_json::from_value::<Recipe>(json!({"from":"catalog/form.toml#preview","values":values})).unwrap();
        let (_,text)=generate(&dir,&recipe(json!({"qty":"1","result":"Rejected"}))).unwrap();
        let module=parse(&text).unwrap();
        assert_eq!(module.scenarios[0].values["qty"],"1");
        assert_eq!(module.exploration_inputs("preview").unwrap().get("quantity").unwrap(),"1");
        for values in [json!({"qty":"1; submit"}),json!({"unknown":"1"}), json!({"result":"on\nnew line"})] {
            assert!(generate(&dir,&recipe(values)).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn quarantine_requires_a_live_revision_and_a_reason_and_survives_edits() {
        let dir=lab();
        let source=source(&dir,"catalog/preview.toml").unwrap();
        let rev=revision(&source);
        let r=save(&dir,read(&dir).unwrap()["revision"].as_str().unwrap(),json!([{"id":"test","title":"Test","priority":"normal","cases":["catalog/preview.toml#preview"]}])).unwrap();
        let old=r["revision"].as_str().unwrap();
        let policy=|revision:&str,reason:&str|json!([{"ref":"catalog/preview.toml#preview","revision":revision,"reason":reason}]);
        assert!(quarantine(&dir,old,policy("stale","reason")).is_err());
        assert!(quarantine(&dir,old,policy(&rev," ")).is_err());
        let result=quarantine(&dir,old,policy(&rev,"investigate")).unwrap();
        assert!(quarantine(&dir,old,json!([])).is_err());
        let changed=save(&dir,result["revision"].as_str().unwrap(),r["requirements"].clone()).unwrap();
        assert_eq!(changed["quarantine"],policy(&rev,"investigate"));
        assert!(is_quarantined(&dir,changed["revision"].as_str().unwrap(),"catalog/preview.toml","preview",&rev).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    fn lab() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(crate::generate_token());
        std::fs::create_dir_all(dir.join("catalog")).unwrap();
        std::fs::write(dir.join("catalog/preview.toml"), include_str!("../../../../docs/public/lab/preview.toml")).unwrap();
        dir
    }

    #[test]
    fn generates_only_reviewed_clean_cases_without_overwriting_changes() {
        let dir = lab();
        let original = read(&dir).unwrap();
        let cases = json!([
            {"id":"gap","title":"Gap","priority":"high","cases":[]},
            {"id":"life","title":"Resume","priority":"normal","cases":[],
             "generate":{"from":"catalog/preview.toml#preview","exercise":"resume"}},
            {"id":"retry","title":"Retry","priority":"high","cases":[],
             "generate":{"from":"catalog/preview.toml#preview","fixture":"sample-recovery","retryPath":"/preview"}}
        ]);
        let rev = original["revision"].as_str().unwrap();
        let review = save(&dir, rev, cases.clone()).unwrap();
        assert!(save(&dir, rev, cases).is_err());
        let rev = review["revision"].as_str().unwrap();
        for id in ["life","retry"] {
            let p = &review["proposals"][id];
            let file = p["file"].as_str().unwrap();
            let expected = p["revision"].as_str().unwrap();
            assert!(!dir.join(file).exists());
            assert!(approve(&dir, rev, id, "stale").is_err());
            approve(&dir, rev, id, expected).unwrap();
            assert!(approve(&dir, rev, id, expected).is_err());
            let module = super::super::load(&dir, file, expected).unwrap();
            assert!(module.can_schedule("preview"));
            let case = super::super::describe(&dir, file).unwrap();
            assert_eq!(case["inspect_only"][0], "submit");
            if id == "retry" {
                assert_eq!(case["scenarios"][0]["expect"]["requests"][5]["retry_status"], 503);
            } else {
                assert_eq!(case["fresh_install"]["exercise"], "resume");
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_duplicate_requirements_unsafe_paths_and_unknown_actions() {
        let dir = lab();
        let initial = read(&dir).unwrap();
        let rev = initial["revision"].as_str().unwrap();
        let item = json!({"id":"gap","title":"Gap","priority":"high","cases":[]});
        assert!(save(&dir, rev, json!([item,item])).is_err());
        for bad in [json!({"cases":["../file#x"]}), json!({"generate":{"from":"catalog/preview.toml#preview","exercise":"shell"}})] {
            let mut row = item.clone();
            row.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone());
            assert!(save(&dir, rev, json!([row])).is_err());
        }
        assert_eq!(read(&dir).unwrap(), initial);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
