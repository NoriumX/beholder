use serde::Serialize;
use serde_json::{json, Value};
use std::sync::{LazyLock, OnceLock};

pub use beholder_mcp::Action;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub permission: Option<&'static str>,
}

pub static TOOL_CATALOG: LazyLock<Vec<ToolSpec>> = LazyLock::new(|| {
    beholder_mcp::catalog()
        .iter()
        .map(|t| ToolSpec {
            name: t.name,
            description: t.description,
            permission: t.permission,
        })
        .collect()
});

pub fn catalog() -> &'static [ToolSpec] {
    &TOOL_CATALOG
}

type ReadPermissions = Box<dyn Fn() -> Vec<String> + Send + Sync>;
type Execute = Box<dyn Fn(Action, Value) -> Result<Value, String> + Send + Sync>;

fn additional_grant(action: Action) -> Option<&'static str> {
    match action {
        Action::LabRepair => Some("lab_reports"),
        Action::LabSuggest => Some("lab_plan"),
        _ => None,
    }
}

#[derive(Default)]
pub struct Bridge(OnceLock<(ReadPermissions, Execute)>);

pub fn configured_permissions(mut controls: Vec<String>, lab_runs: bool) -> Vec<String> {
    controls.retain(|name| {
        name != "lab_runs"
            && (name != "lab_act" || lab_runs)
            && catalog()
                .iter()
                .any(|t| t.permission == Some(name.as_str()))
    });
    if lab_runs {
        controls.push("lab_runs".into());
    }
    controls.sort();
    controls.dedup();
    controls
}

impl Bridge {
    pub fn connect(
        &self,
        permissions: impl Fn() -> Vec<String> + Send + Sync + 'static,
        execute: impl Fn(Action, Value) -> Result<Value, String> + Send + Sync + 'static,
    ) {
        let _ = self.0.set((Box::new(permissions), Box::new(execute)));
    }

    pub fn permissions(&self, lab_runs: bool) -> Vec<String> {
        let controls = self.0.get().map(|(read, _)| read()).unwrap_or_default();
        configured_permissions(controls, lab_runs)
    }

    pub(crate) fn call(&self, store: &crate::AgentStore, name: &str, args: Value) -> (u16, Value) {
        let Some(tool) = beholder_mcp::tool(name) else {
            return (404, json!({"error":"unknown tool"}));
        };
        let Some(action) = tool.action else {
            return (404, json!({"error":"unsupported tool route"}));
        };
        if let Err(error) = tool.validate(&args) {
            return (400, json!({"error":error}));
        }
        if let Some(module) = tool.permission {
            let allowed = self.permissions(store.lab_runs_allowed());
            if let Some(required) = additional_grant(action).filter(|grant| !allowed.iter().any(|key| key == grant)) {
                return (403, json!({"error":format!("This proposal requires {required} and {module}.")}));
            }
            if !allowed.iter().any(|key| key == module) {
                return (
                    403,
                    json!({"error":format!("The user must allow {module} in [agent].controls in config.toml")}),
                );
            }
        }
        let result = match action {
            Action::Capabilities => {
                let allowed = self.permissions(store.lab_runs_allowed());
                let blocked: Vec<_> = beholder_mcp::catalog()
                    .iter()
                    .filter_map(|t| {
                        if let Some(required) = t.action.and_then(additional_grant).filter(|grant| !allowed.iter().any(|key| key == grant)) {
                            return Some((t.name, required));
                        }
                        t.permission
                            .filter(|p| !allowed.iter().any(|key| key == p))
                            .map(|p| (t.name, p))
                    })
                    .collect();
                Ok(
                    json!({"permissions":allowed,"blocked":blocked.into_iter().collect::<std::collections::BTreeMap<_,_>>(),
                    "bridge_version":beholder_mcp::VERSION, "desktop_connected":self.0.get().is_some(), "lab_configured":store.lab_path().is_some(),
                    "mapping":store.mapping_session().is_some(), "capture":store.capture_on()}),
                )
            }
            Action::LabProgress => store
                .lab_progress()
                .ok_or_else(|| "Configure [lab].dir first".to_string()),
            Action::Databases => Ok(store.databases_json()),
            Action::Schema => {
                let field = |key: &str| args[key].as_str().unwrap_or_default();
                store
                    .database_path(field("serial"), field("pkg"), field("db"))
                    .ok_or_else(|| "Pull this database first".to_string())
                    .and_then(|path| {
                        bh_db::open_snapshot_rw(std::path::Path::new(&path))
                            .and_then(|db| bh_db::schema(&db))
                            .map(|tables| json!({"tables":tables}))
                            .map_err(|e| e.to_string())
                    })
            }
            Action::ScreenRequests => {
                let app = args["app"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| store.screenmap_app());
                Ok(
                    json!({"ids":store.screenmap_requests(&app,args["screen"].as_str().unwrap_or_default())}),
                )
            }
            _ => match self.0.get() {
                Some((_, execute)) => execute(action, args),
                None => Err("The desktop control bridge is unavailable".into()),
            },
        };
        match result {
            Ok(value) => (200, value),
            Err(error) => (400, json!({"error":error})),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_matches_every_stdio_schema_and_has_unique_names() {
        let mut seen = std::collections::HashSet::new();
        assert!(!catalog().is_empty());
        for t in catalog() {
            assert!(seen.insert(t.name));
            let descriptor = beholder_mcp::tool(t.name).unwrap();
            assert_eq!(descriptor.description, t.description);
            assert_eq!(descriptor.input["type"], "object");
            assert_eq!(descriptor.permission, t.permission);
        }
    }

    #[test]
    fn live_input_needs_both_grants_and_exact_arguments() {
        assert!(configured_permissions(vec!["lab_act".into()],false).is_empty());
        assert_eq!(configured_permissions(vec!["lab_act".into()],true),["lab_act","lab_runs"]);
        let tool=beholder_mcp::tool("beholder_act").unwrap();
        let mut args=json!({"serial":"emulator-5554","pkg":"dev.example","tap":"add","field":"total","before":"1","expect":"2"});
        assert!(tool.validate(&args).is_ok());
        args["order"]=json!({"db":"test.db","sql":"invalid"});
        assert!(tool.validate(&args).is_err());
        args.as_object_mut().unwrap().remove("order");
        args.as_object_mut().unwrap().remove("before");
        assert!(tool.validate(&args).is_err());
    }

    #[test]
    fn each_control_requires_its_own_grant_before_dispatch() {
        use std::sync::{Arc, Mutex};
        let store = crate::AgentStore::new(crate::AgentLimits::default());
        let grants = Arc::new(Mutex::new(Vec::new()));
        let current = grants.clone();
        store.bridge.connect(
            move || current.lock().unwrap().clone(),
            |action, _| Ok(json!(format!("{action:?}"))),
        );
        store.set_lab_runner(|| true, |_| Ok(()));
        let controls = [
            (
                "emulators",
                Action::CreateAvd,
                json!({"name":"a","image":"b","profile":"c"}),
            ),
            ("emulators", Action::CopyAvd, json!({"name":"a"})),
            ("emulators", Action::LaunchAvd, json!({"name":"a"})),
            ("capture", Action::StartCapture, json!({"serial":"a"})),
            ("capture", Action::StopCapture, json!({"serial":"a"})),
            ("metrics_write", Action::MetricReport("save_snapshot"), json!({})),
            ("metrics_write", Action::MetricReport("set_baseline"), json!({"id":"s1","enabled":true})),
            ("metrics_delete", Action::MetricReport("delete_snapshot"), json!({"id":"s1","confirm":true})),
            ("console", Action::StartConsole, json!({"serial":"a"})),
            ("console", Action::StopConsole, json!({"serial":"a"})),
            (
                "routes",
                Action::RouteSet,
                json!({"key":"a","enabled":false}),
            ),
            ("routes", Action::RoutesReload, json!({})),
            (
                "mocks",
                Action::MockSet,
                json!({"id":"a","method":"POST","path":"/a","body":{}}),
            ),
            ("mocks", Action::MockEnable, json!({"id":"a","enabled":false})),
            ("mocks", Action::MockRemove, json!({"id":"a"})),
            ("hosts", Action::HostSet, json!({"host":"a","enabled":true})),
            (
                "apks",
                Action::ApkInstall,
                json!({"serial":"a","name":"a.apk"}),
            ),
            ("doctor", Action::Doctor, json!({})),
            ("lab_act", Action::Act, json!({"serial":"emulator-5554","pkg":"dev.example","tap":"add","field":"total","before":"1","expect":"2"})),
            ("lab_reports", Action::LabCoverage, json!({})),
            ("lab_reports", Action::LabCompare, json!({"caseId":"case"})),
            ("lab_reports", Action::LabAudit, json!({"caseId":"case"})),
            ("lab_reports", Action::LabDiagnose, json!({"caseId":"case"})),
            ("lab_impact", Action::LabImpact, json!({"paths":["src/cart.ts"]})),
            ("lab_impact", Action::LabRepository, json!({"review":{},"clientLine":1,"serviceLine":2,"strategy":"per-id","retryLimit":1})),
            ("lab_plan", Action::LabContext, json!({})),
            ("lab_plan", Action::LabDiscover, json!({"file":"a","revision":"b"})),
            ("lab_propose", Action::LabSuggest, json!({"file":"a","revision":"b"})),
            ("lab_plan", Action::LabValidate, json!({"file":"a","revision":"b","name":"c","actions":["step"]})),
            ("lab_propose", Action::LabPropose, json!({"file":"a","revision":"b","name":"c","actions":["step"]})),
            ("lab_propose", Action::LabRepair, json!({"caseId":"case"})),
            ("lab_edit", Action::LabTest, json!({"name":"a"})),
            (
                "lab_edit",
                Action::LabMatrix,
                json!({"name":"a","test":"test"}),
            ),
            ("lab_edit", Action::LabSuite, json!({"name":"a"})),
            (
                "lab_edit",
                Action::LabRows,
                json!({"file":"a","rows":[{"name":"demo"}]}),
            ),
            (
                "lab_edit",
                Action::LabSaveSuite,
                json!({"file":"a","scenarios":["test"]}),
            ),
            (
                "database",
                Action::Preview,
                json!({"serial":"a","pkg":"example","db":"t","sql":"DELETE FROM t"}),
            ),
            (
                "database",
                Action::Apply,
                json!({"serial":"a","pkg":"example","db":"t","review_id":"review"}),
            ),
        ];
        let tools = beholder_mcp::catalog();
        assert_eq!(
            controls.len(),
            tools
                .iter()
                .filter(|t| t.action.is_some() && t.permission.is_some())
                .count()
        );
        for (module, action, args) in controls {
            let tool = tools.iter().find(|t| t.action == Some(action)).unwrap();
            assert_eq!(tool.permission, Some(module));
            let request = || store.bridge.call(&store, tool.name, args.clone());
            *grants.lock().unwrap() = tools
                .iter()
                .filter_map(|t| t.permission)
                .filter(|&m| m != module)
                .map(str::to_owned)
                .collect();
            assert_eq!(request().0, 403, "{}", tool.name);
            *grants.lock().unwrap() = vec![module.to_string()];
            if matches!(action, Action::LabRepair | Action::LabSuggest) {
                let required = if action == Action::LabRepair { "lab_reports" } else { "lab_plan" };
                assert_eq!(request().0, 403);
                let caps = store.bridge.call(&store, "beholder_capabilities", json!({})).1;
                assert_eq!(caps["blocked"][tool.name], required);
                grants.lock().unwrap().push(required.into());
            }
            assert_eq!(request(), (200, json!(format!("{action:?}"))));
            grants.lock().unwrap().clear();
            assert_eq!(request().0, 403);
        }
    }

    #[test]
    fn modules_default_to_denied_and_revocation_is_immediate() {
        use std::sync::{Arc, Mutex};
        let store = crate::AgentStore::new(crate::AgentLimits::default());
        let controls = Arc::new(Mutex::new(vec!["*".to_string(), "lab_runs".to_string()]));
        let enabled = controls.clone();
        store.bridge.connect(
            move || enabled.lock().unwrap().clone(),
            |op, _| {
                assert_eq!(op, Action::LaunchAvd);
                Ok(json!({"ok":true}))
            },
        );
        let call = |name, args| store.bridge.call(&store, name, args);
        let launch = || call("beholder_emulator_launch", json!({"name":"test"})).0;
        assert_eq!(launch(), 403);
        assert!(store.bridge.permissions(false).is_empty());
        let (_, status) = call("beholder_capabilities", json!({}));
        assert_eq!(status["blocked"]["beholder_lab_stop"], "lab_runs");
        assert_eq!(status["blocked"]["beholder_db_apply"], "database");
        controls.lock().unwrap().push("emulators".into());
        assert_eq!(launch(), 200);
        assert_eq!(
            call("beholder_capture_start", json!({"serial":"test"})).0,
            403
        );
        assert_eq!(
            call(
                "beholder_emulator_launch",
                json!({"name":"test","command":"extra"})
            )
            .0,
            400
        );
        assert_eq!(call("beholder_lab_stop", json!({"all":true})).0, 404);
        assert_eq!(call("beholder_set_config", json!({})).0, 404);
        controls.lock().unwrap().clear();
        assert_eq!(launch(), 403);
    }
}
