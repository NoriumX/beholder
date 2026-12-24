use bh_agent::lab_catalog::discovery::discover;
use bh_agent::lab_catalog::proposal::{context, Proposal};
use bh_agent::tools::Action;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Serialize)]
pub struct Pending {
    id: String,
    draft: Proposal,
}

#[derive(Default)]
pub struct Proposals(Mutex<(PathBuf, Vec<Pending>)>);

impl Proposals {
    pub fn handle(&self, root: &Path, op: Action, args: Value) -> Result<Value, String> {
        if op == Action::LabContext {
            return context(root, args["file"].as_str());
        }
        if matches!(op, Action::LabDiscover | Action::LabSuggest) {
            let file = args["file"].as_str().ok_or("Select a module.")?;
            let revision = args["revision"].as_str().ok_or("Select a revision.")?;
            let mut result = discover(root, file, revision, args["action"].as_str())?;
            if op == Action::LabSuggest {
                let ready: Vec<_> = result["candidates"].as_array().unwrap().iter()
                    .filter(|item| item["status"] == "ready").take(5)
                    .map(|item| serde_json::from_value::<Proposal>(item["draft"].clone()))
                    .collect::<Result<_, _>>().map_err(|_| "Invalid discovery draft.")?;
                result["pending"] = json!(self.enqueue(root, ready)?);
            }
            return Ok(result);
        }
        let draft = if op == Action::LabRepair {
            let get = |key: &str| args[key].as_str().ok_or("Missing local diagnosis.");
            Proposal::for_failure(root, get("file")?, get("revision")?, get("row")?, get("attempt")?)?
        } else {
            let mut draft: Proposal = serde_json::from_value(args).map_err(|_| "Invalid proposal fields or parameter types.")?;
            let verdict = draft.validate(root)?;
            if op == Action::LabValidate { return Ok(verdict); }
            draft
        };
        Ok(self.enqueue(root, vec![draft])?.remove(0))
    }

    fn enqueue(&self, root: &Path, drafts: Vec<Proposal>) -> Result<Vec<Value>, String> {
        if drafts.is_empty() { return Ok(Vec::new()); }
        let mut queue = self.0.lock().unwrap();
        if queue.0 != root {
            *queue = (root.to_owned(), Vec::new());
        }
        let mut next = Vec::new();
        let mut receipts = Vec::new();
        for draft in drafts {
            let id = match queue.1.iter().chain(&next).find(|item| item.draft == draft) {
                Some(item) => item.id.clone(),
                None => {
                    let id = bh_agent::generate_token();
                    next.push(Pending { id: id.clone(), draft });
                    id
                }
            };
            receipts.push(json!({"status":"pending","id":id}));
        }
        if queue.1.len() + next.len() > 32 {
            return Err("Review pending proposals in Lab first. The limit is 32.".into());
        }
        queue.1.extend(next);
        Ok(receipts)
    }
}

impl Proposals {
    pub(super) fn approved(&self, root: &Path, id: &str, file: &str, revision: &str) -> Result<Proposal, String> {
        let queue = self.0.lock().unwrap();
        queue.1.iter().find(|p| queue.0 == root && p.id == id && p.draft.file == file
            && p.draft.revision == revision && p.draft.service_repair.is_some())
            .map(|p| p.draft.clone()).ok_or("Review a current service repair in Lab.".into())
    }

    fn list(&self, root: &Path) -> Value {
        let queue = self.0.lock().unwrap();
        if queue.0 == root { json!(queue.1) } else { json!([]) }
    }

    pub fn resolve(&self, root: &Path, id: &str, save: Option<(&str, &str, super::Addition)>) -> Result<(), String> {
        let mut queue = self.0.lock().unwrap();
        let index = queue.1.iter().position(|p| p.id == id)
            .filter(|_| queue.0 == root).ok_or("Proposal expired. Refresh Lab.")?;
        if let Some((file, revision, addition)) = save {
            let draft = &queue.1[index].draft;
            if draft.service_repair.is_some() || file != draft.file || revision != draft.revision || !matches!(addition, super::Addition::Scenario(_)) {
                return Err("Review this proposal against the current catalog.".into());
            }
            super::lab_catalog::append(root, file, revision, addition)?;
        }
        queue.1.remove(index);
        Ok(())
    }

    fn refresh(&self, root: &Path, id: &str, revision: String) -> Result<(), String> {
        let mut queue = self.0.lock().unwrap();
        if queue.0 != root { return Err("Lab folder changed.".into()); }
        let entry = queue.1.iter_mut().find(|p| p.id == id).ok_or("Proposal expired.")?;
        let mut next = entry.draft.clone();
        if next.service_repair.is_some() { return Err("The catalog changed. Diagnose this case again.".into()); }
        next.revision = revision;
        next.validate(root)?;
        entry.draft = next;
        Ok(())
    }
}

#[tauri::command]
pub fn lab_discover(agent: tauri::State<'_, super::AgentState>, dir: String, file: String, revision: String, action: Option<String>) -> Result<Value, String> {
    let root = super::lab_dir(&agent.store)?;
    if root != Path::new(&dir) { return Err("Lab folder changed.".into()); }
    discover(&root, &file, &revision, action.as_deref())
}

#[tauri::command]
pub fn lab_proposals(agent: tauri::State<'_, super::AgentState>, proposals: tauri::State<'_, Proposals>, dir: String) -> Result<Value, String> {
    let root = super::lab_dir(&agent.store)?;
    if root != Path::new(&dir) { return Err("Lab folder changed.".into()); }
    Ok(proposals.list(&root))
}

#[tauri::command]
pub fn lab_proposal_review(agent: tauri::State<'_, super::AgentState>, proposals: tauri::State<'_, Proposals>,
    id: String, revision: Option<String>) -> Result<(), String> {
    let root = super::lab_dir(&agent.store)?;
    match revision {
        Some(current) => proposals.refresh(&root, &id, current),
        None => proposals.resolve(&root, &id, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_paths_are_validated_bounded_idempotent_and_never_saved() {
        let root = std::env::temp_dir().join(bh_agent::generate_token());
        let file = "catalog/demo.toml";
        std::fs::create_dir_all(root.join("catalog")).unwrap();
        let mut source = String::from("version=1\nname='Test'\napp='dev.example'\n");
        for i in 0..8 {
            source.push_str(&format!("[[actions]]\nid='check{i}'\nname='Check {i}'\nfrom='A'\nto='A'\nsteps=[{{visible='hidden'}}]\n"));
        }
        source.push_str("[[actions]]\nid='price'\nname='Price'\nfrom='A'\nto='A'\nsteps=[{visible='hidden',equals_var='amount'}]\n");
        std::fs::write(root.join(file), &source).unwrap();
        let revision = context(&root, None).unwrap()["modules"][0]["revision"].clone();
        let args = json!({"file":file,"revision":revision});
        let queue = Proposals::default();
        let preview = queue.handle(&root, Action::LabDiscover, args.clone()).unwrap();
        assert_eq!(preview["candidates"].as_array().unwrap().len(), 9);
        assert_eq!(queue.list(&root), json!([]));
        let blocked = queue.handle(&root, Action::LabSuggest, json!({"file":file,"revision":revision,"action":"price"})).unwrap();
        assert_eq!(blocked["pending"], json!([]));
        let result = queue.handle(&root, Action::LabSuggest, args.clone()).unwrap();
        assert_eq!(result["pending"].as_array().unwrap().len(), 5);
        assert_eq!(result, queue.handle(&root, Action::LabSuggest, args.clone()).unwrap());
        assert_eq!(queue.list(&root).as_array().unwrap().len(), 5);
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), source);
        std::fs::write(root.join(file), format!("{source}\n")).unwrap();
        assert!(queue.handle(&root, Action::LabSuggest, args).is_err());
        assert_eq!(queue.list(&root).as_array().unwrap().len(), 5);
    }

    #[test]
    fn queue_is_private_bounded_and_requires_current_local_review() {
        let root = std::env::temp_dir().join(bh_agent::generate_token());
        let file = "catalog/demo.toml";
        std::fs::create_dir_all(root.join("catalog")).unwrap();
        let source = r#"version = 1
name = "Demo"
app = "dev.example"
[[actions]]
id = "check"
name = "Check"
from = "Cart"
to = "Cart"
steps = [{visible = "total"}]
"#;
        std::fs::write(root.join(file), source).unwrap();
        let revision = || context(&root, None).unwrap()["modules"][0]["revision"].as_str().unwrap().to_string();
        let first = revision();
        let args = json!({"file":file,"revision":first,"actions":["check"],"name":"Review","requires":"Ready","feature":"Demo"});
        let queue = Proposals::default();
        queue.handle(&root, Action::LabValidate, args.clone()).unwrap();
        assert_eq!(queue.list(&root), json!([]));
        let receipt = queue.handle(&root, Action::LabPropose, args.clone()).unwrap();
        let id = receipt["id"].as_str().unwrap();
        assert_eq!(queue.handle(&root, Action::LabPropose, args.clone()).unwrap(), receipt);
        assert_eq!(queue.list(&root.join("other")),json!([]));
        assert!(queue.resolve(&root.join("other"), id, None).is_err());
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(),source);
        std::fs::write(root.join(file), format!("{source}\n")).unwrap();
        let case = || serde_json::from_value(json!({"scenario":{"id":"local","name":"Local edit","actions":["check"],
            "requires":"Ready","feature":"Demo","mode":"inspect"}})).unwrap();
        assert!(queue.resolve(&root,id,Some((file,&first,case()))).is_err());
        let current = revision();
        assert!(queue.resolve(&root,id,Some((file,&current,case()))).is_err());
        queue.refresh(&root,id,current.clone()).unwrap();
        queue.resolve(&root,id,Some((file,&current,case()))).unwrap();
        assert!(queue.resolve(&root,id,None).is_err());
        assert_eq!(queue.list(&root),json!([]));
        assert_eq!(context(&root,None).unwrap()["modules"][0]["scenarios"][0]["id"],"local");
        let mut next = args;
        next["revision"] = json!(revision());
        for i in 0..33 {
            next["name"] = json!(format!("Example {i}"));
            assert_eq!(queue.handle(&root, Action::LabPropose, next.clone()).is_ok(), i < 32);
        }
        let pending = queue.list(&root);
        queue.resolve(&root,pending[0]["id"].as_str().unwrap(),None).unwrap();
        assert_eq!(queue.list(&root).as_array().unwrap().len(),31);
    }
}
