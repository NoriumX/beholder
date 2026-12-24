use super::*;
use std::collections::VecDeque;

pub fn discover(root: &Path, file: &str, revision: &str, focus: Option<&str>) -> Result<Value, String> {
    let module = load(root, file, revision).map_err(|_| "Catalog unavailable or changed. Refresh Lab context.")?;
    candidates(&module, file, revision, focus)
}

fn candidates(m: &Module, file: &str, revision: &str, focus: Option<&str>) -> Result<Value, String> {
    if focus.is_some_and(|id| !m.actions.iter().any(|a| a.id == id)) {
        return Err("Select a current action ID from Lab context.".into());
    }
    let used: BTreeSet<_> = m.scenarios.iter().flat_map(|s| &s.actions).collect();
    let edges: BTreeSet<_> = m
        .scenarios
        .iter()
        .flat_map(|s| s.actions.windows(2))
        .map(|w| (&w[0], &w[1]))
        .collect();
    let mut outgoing = BTreeMap::<_, Vec<_>>::new();
    let mut incoming = BTreeSet::new();
    let mut starts = BTreeSet::new();
    for a in &m.actions {
        outgoing.entry(&a.from).or_default().push(a);
        if a.from != a.to {
            incoming.insert(&a.to);
        }
        if m.scenarios.iter().any(|s| s.actions.first() == Some(&a.id)) {
            starts.insert(&a.from);
        }
    }
    if m.fresh_install.is_none() {
        if let Some(entry) = m.actions.iter().find(|a| Some(a.id.as_str()) == focus) {
            starts.insert(&entry.from);
        }
    }
    let mut paths = VecDeque::new();
    for state in outgoing.keys() {
        if starts.contains(state)
            || (!incoming.contains(state) && (m.fresh_install.is_none() || starts.is_empty()))
        {
            paths.push_back((*state, Vec::<&Action>::new()));
        }
    }
    let mut expanded = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut plans = Vec::new();
    let mut inspected = 0;
    let mut limited = false;
    while let Some((state, path)) = paths.pop_front() {
        let Some(next) = outgoing.get(state) else { continue };
        if path.len() == 64 {
            limited = true;
            continue;
        }
        for &action in next {
            if inspected >= 4096 || plans.len() == 12 {
                limited = true;
                break;
            }
            inspected += 1;
            if path.iter().any(|a| a.id == action.id) {
                continue;
            }
            let mut route = path.clone();
            route.push(action);
            if expanded.insert(&action.id) {
                paths.push_back((&action.to, route.clone()));
            }
            if focus.is_some_and(|id| !route.iter().any(|a| a.id == id)) {
                continue;
            }
            let reason = if !used.contains(&action.id) && seen.insert(&action.id) {
                "unusedAction"
            } else if path.last().is_some_and(|a| {
                used.contains(&a.id)
                    && used.contains(&action.id)
                    && !edges.contains(&(&a.id, &action.id))
                    && (a.from != a.to || action.from != action.to)
            }) {
                "newTransition"
            } else {
                continue;
            };
            plans.push(candidate(m, file, revision, &route, reason, starts.is_empty()));
        }
        if limited {
            break;
        }
    }
    let unreachable: Vec<_> = m
        .actions
        .iter()
        .filter(|a| !expanded.contains(&a.id))
        .map(|a| &a.id)
        .take(12)
        .collect();
    Ok(
        json!({"candidates":plans,"limited":limited,"actionCount":m.actions.len(),"usedActions":used.len(),
        "unreached":unreachable,"savedScenarios":m.scenarios.len()}),
    )
}

fn candidate(
    m: &Module,
    file: &str,
    revision: &str,
    route: &[&Action],
    reason: &str,
    unknown_start: bool,
) -> Value {
    let action = route[route.len() - 1];
    let mut keys = BTreeSet::new();
    let mut interactions = 0;
    let mut checks = 0;
    for step in route.iter().flat_map(|a| &a.steps) {
        keys.extend(step.type_var.iter().chain(&step.equals_var));
        if step.interacts() {
            interactions += 1;
        } else {
            checks += 1;
        }
    }
    let fresh = m.fresh_install.is_some();
    let navigation = fresh || interactions > 0;
    let start = &route[0].from;
    let draft = json!({
        "file":file,"revision":revision,"actions":route.iter().map(|a| &a.id).collect::<Vec<_>>(),
        "name":format!("{} · {}", start, action.name),"feature":action.to,"values":{},
        "requires":if fresh { format!("Clean install opening on {start}") } else { format!("Start on {start}") }
    });
    let status = if navigation && (m.services().is_none() || m.block.is_empty()) {
        "needsServices"
    } else if fresh && unknown_start {
        "needsReview"
    } else if !keys.is_empty() {
        "needsInput"
    } else if serde_json::from_value::<proposal::Proposal>(draft.clone()).is_ok_and(|mut p| p.check(m).is_ok()) {
        "ready"
    } else {
        "needsReview"
    };
    json!({"reason":reason,"status":status,"parameters":keys,"draft":draft,
        "freshInstall":fresh,"interactions":interactions,"checks":checks,"businessChecks":false})
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOP: &str = r#"
version = 1
name = "Shop"
app = "dev.sample"
block = ["/write"]
[local]
environment = "Demo"
services = ["cart"]
[[actions]]
id = "open"
name = "Open"
from = "Home"
to = "Cart"
steps = [{visible = "private_button", tap = true}, {visible = "cart"}]
[[actions]]
id = "price"
name = "Price"
from = "Cart"
to = "Cart"
steps = [{visible = "private_label", equals_var = "amount"}]
[[actions]]
id = "back"
name = "Return"
from = "Cart"
to = "Home"
steps = [{visible = "go", tap = true}, {visible = "home"}]
[[scenarios]]
id = "existing"
name = "Existing"
feature = "Cart"
requires = "Home"
mode = "navigate"
actions = ["open", "price"]
values = { amount = "private_value" }
"#;

    #[test]
    fn finds_an_unused_branch_without_repeating_saved_steps_or_exposing_values() {
        let m = parse(SHOP).unwrap();
        let result = candidates(&m, "catalog/shop.toml", "v1", None).unwrap();
        assert_eq!(result["usedActions"], 2);
        let items = result["candidates"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["draft"]["actions"], json!(["open", "back"]));
        assert_eq!(items[0]["interactions"], 2);
        assert_eq!(items[0]["checks"], 2);
        assert_eq!(items[0]["status"], "ready");
        assert_eq!(items[0]["businessChecks"], false);
        assert!(!result.to_string().contains("private"));
        assert!(!result.to_string().contains("dev.sample"));
        assert!(candidates(&m, "f", "v", Some("missing")).is_err());
    }

    #[test]
    fn surfaces_untried_transitions_and_missing_values_or_guards_without_guessing() {
        let source = SHOP
            .replace("actions = [\"open\", \"price\"]", "actions = [\"open\", \"back\"]")
            .replace("values = { amount = \"private_value\" }", "");
        let m = parse(&source).unwrap();
        let result = candidates(&m, "f", "v", None).unwrap();
        let price = &result["candidates"][0];
        assert_eq!(price["status"], "needsInput");
        assert_eq!(price["parameters"], json!(["amount"]));
        assert_eq!(price["draft"]["values"], json!({}));
        let single = SHOP.split("[[scenarios]]").next().unwrap();
        let blocked = parse(&single.replace("block = [\"/write\"]", "")).unwrap();
        assert_eq!(
            candidates(&blocked, "f", "v", Some("open")).unwrap()["candidates"][0]["status"],
            "needsServices"
        );
        let separate = SHOP.replace("actions = [\"open\", \"price\"]", "actions = [\"open\"]")
            .replace("values = {", "[[scenarios]]\nid='check'\nname='Check'\nfeature='Cart'\nrequires='Cart'\nmode='inspect'\nactions=['price']\nvalues = {");
        let joined = candidates(&parse(&separate).unwrap(), "f", "v", None).unwrap();
        assert!(joined["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["reason"] == "newTransition" && v["draft"]["actions"] == json!(["open", "price"])));
    }

    #[test]
    fn bounds_large_catalogs_and_reports_unknown_entry_points() {
        let single = SHOP.split("[[scenarios]]").next().unwrap();
        let cycle = candidates(&parse(single).unwrap(), "f", "v", None).unwrap();
        assert_eq!(cycle["unreached"], json!(["open", "price", "back"]));
        let mut source = single.split("[[actions]]").next().unwrap().to_owned();
        for n in 0..18 {
            source.push_str(&format!(
                "[[actions]]\nid='check{n}'\nname='Check'\nfrom='Cart'\nto='Cart'\nsteps=[{{visible='ok'}}]\n"
            ));
        }
        let result = candidates(&parse(&source).unwrap(), "f", "v", None).unwrap();
        assert_eq!(result["candidates"].as_array().unwrap().len(), 12);
        assert_eq!(result["limited"], true);
    }
}
