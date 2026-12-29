mod lab;
mod metrics;

use serde::Serialize;
use serde_json::{json, Value};
use std::sync::LazyLock;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Capabilities,
    Devices,
    Apps,
    Avds,
    CreateAvd,
    CopyAvd,
    LaunchAvd,
    Health,
    StartCapture,
    StopCapture,
    StartConsole,
    StopConsole,
    Routes,
    RouteSet,
    RoutesReload,
    Mocks,
    MockSet,
    MockEnable,
    MockRemove,
    Hosts,
    HostSet,
    Apks,
    ApkInstall,
    Doctor,
    LabProgress,
    LabReady,
    LabContext,
    LabDiscover,
    LabSuggest,
    LabValidate,
    LabPropose,
    LabRepair,
    LabImpact,
    LabRepository,
    LabDiagnose,
    LabCoverage,
    LabCompare,
    LabAudit,
    Act,
    LabTest,
    LabMatrix,
    LabRows,
    LabSuite,
    LabSaveSuite,
    Databases,
    Schema,
    Preview,
    Apply,
    ScreenRequests,
    MetricReport(&'static str),
}

#[derive(Debug, Serialize)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    #[serde(rename = "inputSchema")]
    pub input: Value,
    #[serde(skip)]
    pub action: Option<Action>,
    #[serde(skip)]
    pub permission: Option<&'static str>,
}

fn validate_object(schema: &Value, args: &Value) -> Result<(), String> {
    let object = args.as_object().ok_or("arguments must be an object")?;
    for key in schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !object.contains_key(key) {
            return Err(format!("missing field: {key}"));
        }
    }
    if let Some(options) = schema["oneOf"].as_array() {
        let matches = options
            .iter()
            .filter(|option| {
                option["required"][0]
                    .as_str()
                    .is_some_and(|key| object.contains_key(key))
            })
            .count();
        if matches != 1 {
            return Err("choose one of suite, scenarios, test or matrix per assignment".into());
        }
    }
    for (key, value) in object {
        let field = &schema["properties"][key];
        if !valid(field, value) {
            return Err(format!("invalid field: {key}"));
        }
    }
    Ok(())
}

fn valid(field: &Value, value: &Value) -> bool {
    if field["enum"]
        .as_array()
        .is_some_and(|choices| !choices.contains(value))
    {
        return false;
    }
    match field["type"].as_str() {
        Some("string") => value
            .as_str()
            .is_some_and(|s| !s.trim().is_empty() && !s.contains('\0')),
        Some("integer") => value.as_i64().is_some_and(|n| {
            n >= field["minimum"].as_i64().unwrap_or(0) && n <= field["maximum"].as_i64().unwrap_or(i64::MAX)
        }),
        Some("number") => value.as_f64().is_some_and(|n| n >= 0.0),
        Some("boolean") => value.is_boolean(),
        Some("object") if field["properties"].is_object() => validate_object(field, value).is_ok(),
        Some("object") => value.is_object(),
        Some("array") => value.as_array().is_some_and(|items| {
            items.len() <= field["maxItems"].as_u64().unwrap_or(u64::MAX) as usize
                && items.len() >= field["minItems"].as_u64().unwrap_or(0) as usize
                && items.iter().all(|item| valid(&field["items"], item))
        }),
        _ => false,
    }
}

impl Tool {
    pub fn validate(&self, args: &Value) -> Result<(), String> {
        validate_object(&self.input, args)?;
        if matches!(self.name, "beholder_metrics" | "beholder_insights" | "beholder_assets") {
            let range = args.get("from_ms").is_some() || args.get("to_ms").is_some();
            if usize::from(range) + usize::from(args.get("screen").is_some()) + usize::from(args.get("last_ms").is_some()) > 1 {
                return Err("Choose one of screen, last_ms or a time range".into());
            }
            if args["to_ms"].as_f64().is_some_and(|end| end <= args["from_ms"].as_f64().unwrap_or(0.0)) {
                return Err("to_ms must be greater than from_ms".into());
            }
        }
        if self.name == "beholder_lab_stop" && args.as_object().map(|o| o.len()) != Some(1) {
            return Err("pass either serial or all=true".into());
        }
        Ok(())
    }
}

pub fn tool(name: &str) -> Option<&'static Tool> {
    catalog().iter().find(|t| t.name == name)
}

pub fn catalog() -> &'static [Tool] {
    static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
        let text = json!({"type":"string","minLength":1});
        let flag = json!({"type":"boolean"});
        let target = json!({"serial":text,"pkg":text,"db":text});
        let mut tools = vec![
        Tool {
            name: "beholder_focus",
            description: "Current target, capture, app, counts and pins. Call beholder_capabilities to discover available controls.",
            input: json!({"type": "object", "properties": {}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_requests",
            description: "Compact request lines (id method path status ms). Default: failures plus pinned, newest window of 50. Pass serial to see only the requests captured from that device (several devices can be captured at once); without it every captured device is included.",
            input: json!({"type": "object", "properties": {"status": {"type": "string", "enum": ["failed", "all"], "default": "failed"}, "search": {"type": "string"}, "host": {"type": "string"}, "serial": {"type": "string"}, "since_id": {"type": "integer", "default": 0}, "limit": {"type": "integer", "default": 50}}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_request",
            description: "Full detail of one exchange by id, bodies truncated by default.",
            input: json!({"type": "object", "properties": {"id": {"type": "integer"}, "body": {"type": "string", "enum": ["truncated", "full"], "default": "truncated"}}, "required": ["id"], "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_console",
            description: "Recent logcat lines from the current console buffer. Crash lines bypass the minimum level.",
            input: json!({"type": "object", "properties": {"level": {"type": "string", "enum": ["Verbose", "Debug", "Info", "Warn", "Error", "Fatal"]}, "search": {"type": "string"}, "limit": {"type": "integer", "default": 100}}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_to_curl",
            description: "cURL replay command for one exchange by id.",
            input: json!({"type": "object", "properties": {"id": {"type": "integer"}}, "required": ["id"], "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_locate",
            description: "Locate where this request's endpoint appears in the current repo (ripgrep over cwd), returns file:line matches.",
            input: json!({"type": "object", "properties": {"id": {"type": "integer"}}, "required": ["id"], "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_metrics",
            description: "Measurements of the capture session, the same numbers the Metrics view shows. network: response time percentiles, answers, bytes, hosts, slowest endpoints with slowest_id. app: memory, CPU by thread, late frames, launch times, crashes, freezes and JS errors, read from one device (pass serial when several are captured). screens: time to load, requests, bytes, late frames and memory change per visit. findings: duplicate, polling, refetch, burst, uncompressed and failing calls, each with a fix, the avoidable bytes and request_ids to open with beholder_request. Times are milliseconds from started_at, bytes are bytes. Narrow with one of screen, last_ms or from_ms and to_ms; findings, screens and visits always cover the whole session. Failures include retry_id and retry_status for a matching successful GET. Use beholder_insights for compact views, beholder_assets for cache evidence, beholder_session_map for transitions and beholder_compare for saved sessions.",
            input: json!({"type": "object", "properties": {"serial": {"type": "string", "description": "Device serial or emulator name."}, "screen": {"type": "string", "description": "Only the visits to this screen, named as in screens."}, "last_ms": {"type": "number", "minimum": 0, "description": "Only the most recent part of the session."}, "from_ms": {"type": "number", "minimum": 0}, "to_ms": {"type": "number", "minimum": 0}, "series": {"type": "boolean", "default": false, "description": "Add 120 points over time for response time, bytes, requests in flight, memory, CPU and late frames."}}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_snapshots",
            description: "List saved metric sessions, their IDs, builds, coverage, baseline and totals. Pass IDs to beholder_compare or beholder_snapshot.",
            input: json!({"type": "object", "properties": {}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_snapshot",
            description: "Read one saved session by ID, including available app measurements, traffic, image and cache totals, coverage and baseline status.",
            input: json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"], "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_db_query",
            description: "Run a read-only SQL query (SELECT only; writes rejected) against a pulled device-DB snapshot. Only databases pulled while Beholder ran the agent bridge are available.",
            input: json!({"type": "object", "properties": {"serial": {"type": "string"}, "pkg": {"type": "string"}, "db": {"type": "string"}, "sql": {"type": "string", "description": "SELECT statement"}}, "required": ["serial", "pkg", "db", "sql"], "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_db_pull",
            description: "List an app's databases on the device (omit db), or pull a fresh snapshot of one (pass db) so beholder_db_query can read it. Reads only; the device copy is never changed. Needs adb root, su or a debuggable app.",
            input: json!({"type": "object", "properties": {"serial": {"type": "string"}, "pkg": {"type": "string"}, "db": {"type": "string"}}, "required": ["serial", "pkg"], "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_lab",
            description: "The test lab folder set under [lab] in config.toml: its Argent e2e tests, their data (matrices/*.toml, each with a test, an app and [[rows]] of vars), environments, suites and action catalogs (catalog/*.toml) with reusable steps, feature scenarios and their run modes, each with a summary of its last run (counts and failed steps with reason and screenshot). Active runs are listed under runs, one per device serial (several devices can run at once), each with its phase, step and results so far. Pass row (and matrix when the row name repeats) or test to get every step of that last run with the requests each step sent and, when it failed, what the screen showed and any crash (evidence). A row var is a fixed string or a live rule Beholder resolves before each run: { live = 'label', db = 'app.db', sql = 'select ...' } takes the first cell of the query on a fresh database pull, { live = 'label', request = '/path', pick = 'items.0.id' } reads the newest captured response. To add data that meets a condition, find it with beholder_db_pull, beholder_db_query and beholder_requests, then use beholder_lab_set_rows with all rows to retain.",
            input: json!({"type": "object", "properties": {"matrix": {"type": "string", "description": "matrix file, e.g. shop-catalog"}, "row": {"type": "string"}, "test": {"type": "string", "description": "test path, e.g. .argent/e2e/app/flow.yaml"}}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_lab_run",
            description: "Start parallel Lab runs on online devices in one environment. Requires [agent].lab_runs. Choose exactly one selector per device. Use rows only with matrix. Repeating a suite across devices splits its scenarios. Environment guards stay enforced. Poll beholder_lab_progress.",
            input: json!({"type": "object", "properties": {"environment": {"type": "string", "description": "environment file, e.g. environments/qa.toml"}, "assignments": {"type": "array", "minItems": 1, "items": {"type": "object", "properties": {"serial": {"type": "string"}, "suite": {"type": "string"}, "scenarios": {"type": "array", "items": {"type": "string"}, "minItems": 1}, "test": {"type": "string"}, "matrix": {"type": "string"}, "rows": {"type": "array", "items": {"type": "string"}}}, "required": ["serial"], "oneOf": [{"required": ["suite"]}, {"required": ["scenarios"]}, {"required": ["test"]}, {"required": ["matrix"]}], "additionalProperties": false}}}, "required": ["environment", "assignments"], "additionalProperties": false}),
            action: None,
            permission: Some("lab_runs"),
        },
        Tool {
            name: "beholder_lab_stop",
            description: "Stop one active Lab run by serial, or explicitly pass all=true to stop all. Requires [agent].lab_runs.",
            input: json!({"type": "object", "properties": {"serial": {"type": "string", "minLength": 1}, "all": {"type": "boolean", "enum": [true]}}, "minProperties": 1, "maxProperties": 1, "additionalProperties": false}),
            action: None,
            permission: Some("lab_runs"),
        },
        Tool {
            name: "beholder_screenmap",
            description: "Screen map of an app, built from taps and screen views and grown across capture sessions: its screens with the path of each screenshot (shot), the element tapped for each transition, elements tapped and not tapped per screen, and the steps from launch to each screen whose path is known. Defaults to the live app, or pass app for another mapped app; an app with no map is an error.",
            input: json!({"type": "object", "properties": {"app": {"type": "string"}}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_uitree",
            description: "Current UI tree of a device screen: one line per meaningful node (class, resource id, text, content description, normalized tap point @(x,y) and flags), indented by nesting. Defaults to the target selected in Beholder, or pass serial. Pass screenshot=true to also save a PNG of the screen and get its path.",
            input: json!({"type": "object", "properties": {"serial": {"type": "string"}, "screenshot": {"type": "boolean", "default": false}}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_screenmaps",
            description: "Lists the apps that have a screen map and the most recent capture sessions. Call it to find the app name for beholder_screenmap.",
            input: json!({"type": "object", "properties": {}, "additionalProperties": false}),
            action: None,
            permission: None,
        },
        Tool {
            name: "beholder_capabilities",
            description: "Check bridge permissions, blocked tools, Lab availability, capture and manual mapping status. Call this first.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::Capabilities),
            permission: None,
        },
        Tool {
            name: "beholder_devices",
            description: "List ADB devices, connection states, serials and active Lab assignments.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::Devices),
            permission: None,
        },
        Tool {
            name: "beholder_apps",
            description: "List installed app packages and running process IDs on the selected device.",
            input: json!({"type":"object","properties":{"serial":text},"additionalProperties":false,"required":["serial"]}),
            action: Some(Action::Apps),
            permission: None,
        },
        Tool {
            name: "beholder_emulators",
            description: "List configured Android emulators and available simultaneous boot slots. Set provisioning=true to include installed images and hardware profiles.",
            input: json!({"type":"object","properties":{"provisioning":flag},"additionalProperties":false}),
            action: Some(Action::Avds),
            permission: None,
        },
        Tool {
            name: "beholder_emulator_create",
            description: "Create an emulator using an installed image package and hardware profile. Requires \"emulators\" in [agent].controls.",
            input: json!({"type":"object","properties":{"name":text,"image":text,"profile":text},"additionalProperties":false,"required":["name", "image", "profile"]}),
            action: Some(Action::CreateAvd),
            permission: Some("emulators"),
        },
        Tool {
            name: "beholder_emulator_duplicate",
            description: "Duplicate a stopped emulator, including its saved state. Requires \"emulators\" in [agent].controls.",
            input: json!({"type":"object","properties":{"name":text},"additionalProperties":false,"required":["name"]}),
            action: Some(Action::CopyAvd),
            permission: Some("emulators"),
        },
        Tool {
            name: "beholder_emulator_launch",
            description: "Launch a configured emulator. Poll beholder_emulators or beholder_devices for its serial. Requires \"emulators\" in [agent].controls.",
            input: json!({"type":"object","properties":{"name":text},"additionalProperties":false,"required":["name"]}),
            action: Some(Action::LaunchAvd),
            permission: Some("emulators"),
        },
        Tool {
            name: "beholder_capture_health",
            description: "Check the current primary capture and device proxy.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::Health),
            permission: None,
        },
        Tool {
            name: "beholder_capture_start",
            description: "Start capture on one device when idle. May install the capture CA and set a proxy. Screen mapping remains off. Requires \"capture\" in [agent].controls.",
            input: json!({"type":"object","properties":{"serial":text,"pkg":text},"additionalProperties":false,"required":["serial"]}),
            action: Some(Action::StartCapture),
            permission: Some("capture"),
        },
        Tool {
            name: "beholder_capture_stop",
            description: "Stop primary capture only if its serial matches. Requires \"capture\" in [agent].controls.",
            input: json!({"type":"object","properties":{"serial":text},"additionalProperties":false,"required":["serial"]}),
            action: Some(Action::StopCapture),
            permission: Some("capture"),
        },
        Tool {
            name: "beholder_console_start",
            description: "Start logcat for a device using the default Android buffers. Requires \"console\" in [agent].controls.",
            input: json!({"type":"object","properties":{"serial":text},"additionalProperties":false,"required":["serial"]}),
            action: Some(Action::StartConsole),
            permission: Some("console"),
        },
        Tool {
            name: "beholder_console_stop",
            description: "Stop logcat on the specified device. Requires \"console\" in [agent].controls.",
            input: json!({"type":"object","properties":{"serial":text},"additionalProperties":false,"required":["serial"]}),
            action: Some(Action::StopConsole),
            permission: Some("console"),
        },
        Tool {
            name: "beholder_routes",
            description: "List configured route keys and enabled state.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::Routes),
            permission: None,
        },
        Tool {
            name: "beholder_route_set",
            description: "Enable or disable one existing route by key outside active Lab runs. Requires \"routes\" in [agent].controls.",
            input: json!({"type":"object","properties":{"key":text,"enabled":flag},"additionalProperties":false,"required":["key", "enabled"]}),
            action: Some(Action::RouteSet),
            permission: Some("routes"),
        },
        Tool {
            name: "beholder_routes_reload",
            description: "Read the configured route files again and list the routes, outside active Lab runs. Use it after a route file changes on disk. Requires \"routes\" in [agent].controls.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::RoutesReload),
            permission: Some("routes"),
        },
        Tool {
            name: "beholder_mocks",
            description: "List the mocks that answer requests in place of the real service, with how many requests each one answered.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::Mocks),
            permission: None,
        },
        Tool {
            name: "beholder_mock_set",
            description: "Add a mock, or replace the one with the same id, outside active Lab runs. Beholder answers a matching request itself with status and the JSON body; requests that match no mock go on as before. path is the request path without query and * matches any text. body_contains narrows the match to requests whose body holds that text, such as a client id, and query to requests that carry those names with those exact values. then lists the answers for the requests after the first one, and the last one repeats, so a mock can fail once and then recover; each device goes through them on its own. devices limits the mock to those emulator names or serials, and without it every device gets it. group is a label to turn related mocks on together in the app. Turning a mock on turns off another one for the same request and device. lost drops the connection instead of answering. In body, {{today}}, {{today+1}} and {{today-7}} become dates as YYYY-MM-DD. Mocks win over routes, start enabled unless enabled is false, and are saved, so they are still there after Beholder restarts. Requires \"mocks\" in [agent].controls.",
            input: json!({"type":"object","properties":{"id":text,"method":text,"path":text,"host":text,"body_contains":text,"query":{"type":"object","additionalProperties":text},"status":{"type":"integer"},"body":{"type":"object"},"delay_ms":{"type":"integer","minimum":0,"maximum":60000},"lost":flag,"then":{"type":"array","maxItems":20,"items":{"type":"object","properties":{"status":{"type":"integer"},"body":{"type":"object"},"delay_ms":{"type":"integer","minimum":0,"maximum":60000},"lost":flag},"additionalProperties":false}},"devices":{"type":"array","maxItems":50,"items":text},"group":text,"enabled":flag},"additionalProperties":false,"required":["id","method","path","body"]}),
            action: Some(Action::MockSet),
            permission: Some("mocks"),
        },
        Tool {
            name: "beholder_mock_enable",
            description: "Turn one mock on or off by id without losing its definition, outside active Lab runs. A mock that is off answers nothing. Requires \"mocks\" in [agent].controls.",
            input: json!({"type":"object","properties":{"id":text,"enabled":flag},"additionalProperties":false,"required":["id", "enabled"]}),
            action: Some(Action::MockEnable),
            permission: Some("mocks"),
        },
        Tool {
            name: "beholder_mock_remove",
            description: "Remove the mock with this id, or every mock when id is left out, outside active Lab runs. Requires \"mocks\" in [agent].controls.",
            input: json!({"type":"object","properties":{"id":text},"additionalProperties":false}),
            action: Some(Action::MockRemove),
            permission: Some("mocks"),
        },
        Tool {
            name: "beholder_hosts",
            description: "Inspect host rules and hit counts.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::Hosts),
            permission: None,
        },
        Tool {
            name: "beholder_host_set",
            description: "Enable or disable an existing host rule outside active Lab runs. Requires \"hosts\" in [agent].controls.",
            input: json!({"type":"object","properties":{"host":text,"enabled":flag},"additionalProperties":false,"required":["host", "enabled"]}),
            action: Some(Action::HostSet),
            permission: Some("hosts"),
        },
        Tool {
            name: "beholder_apks",
            description: "List APK filenames and sizes from the Beholder downloads folder.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::Apks),
            permission: None,
        },
        Tool {
            name: "beholder_apk_install",
            description: "Install an existing local APK by filename on a device. Never uninstalls an app. Requires \"apks\" in [agent].controls.",
            input: json!({"type":"object","properties":{"serial":text,"name":text},"additionalProperties":false,"required":["serial", "name"]}),
            action: Some(Action::ApkInstall),
            permission: Some("apks"),
        },
        Tool {
            name: "beholder_doctor",
            description: "Run device diagnostics without applying fixes. Omit serial for host diagnostics. Requires \"doctor\" in [agent].controls.",
            input: json!({"type":"object","properties":{"serial":text},"additionalProperties":false}),
            action: Some(Action::Doctor),
            permission: Some("doctor"),
        },
        Tool {
            name: "beholder_lab_progress",
            description: "Read lightweight per-device Lab status without scanning test files.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::LabProgress),
            permission: None,
        },
        Tool {
            name: "beholder_act",
            description: "Send one guarded tap on an Android emulator. Require exact before and expected text for one field ID. Optional order checks use captured JSON and scoped SQLite counts. Requires lab_act in controls and lab_runs enabled. Never retry an inconclusive action.",
            input: json!({"type":"object","properties":{"serial":text,"pkg":text,"tap":text,"field":text,"before":text,"expect":text,
                "order":{"type":"object","properties":{"id":text,"host":text,"path":text,"db":text},"required":["id","host","path","db"],"additionalProperties":false}},
                "required":["serial","pkg","tap","field","before","expect"],"additionalProperties":false}),
            action: Some(Action::Act),
            permission: Some("lab_act"),
        },
        Tool {
            name: "beholder_lab_ready",
            description: "Check Lab prerequisites for an environment and a device.",
            input: json!({"type":"object","properties":{"serial":text,"environment":text},"additionalProperties":false,"required":["serial", "environment"]}),
            action: Some(Action::LabReady),
            permission: None,
        },
        Tool {
            name: "beholder_lab_create_test",
            description: "Create a new test in the configured Lab folder. Requires \"lab_edit\" in [agent].controls.",
            input: json!({"type":"object","properties":{"name":text,"pkg":text},"additionalProperties":false,"required":["name"]}),
            action: Some(Action::LabTest),
            permission: Some("lab_edit"),
        },
        Tool {
            name: "beholder_lab_create_matrix",
            description: "Create a matrix for an existing test in the configured Lab. Requires \"lab_edit\" in [agent].controls.",
            input: json!({"type":"object","properties":{"name":text,"test":text},"additionalProperties":false,"required":["name", "test"]}),
            action: Some(Action::LabMatrix),
            permission: Some("lab_edit"),
        },
        Tool {
            name: "beholder_lab_set_rows",
            description: "Replace the rows in a matrix with named rows and their vars. Requires \"lab_edit\" in [agent].controls.",
            input: json!({"type":"object","properties":{"file":text,"rows":{"type":"array","minItems":1,"items":{"type":"object","properties":{"name":text,"vars":{"type":"object"}},"required":["name"],"additionalProperties":false}}},"additionalProperties":false,"required":["file", "rows"]}),
            action: Some(Action::LabRows),
            permission: Some("lab_edit"),
        },
        Tool {
            name: "beholder_lab_create_suite",
            description: "Create a new suite in the configured Lab. Requires \"lab_edit\" in [agent].controls.",
            input: json!({"type":"object","properties":{"name":text},"additionalProperties":false,"required":["name"]}),
            action: Some(Action::LabSuite),
            permission: Some("lab_edit"),
        },
        Tool {
            name: "beholder_lab_save_suite",
            description: "Set the ordered scenarios in an existing Lab suite. Requires \"lab_edit\" in [agent].controls.",
            input: json!({"type":"object","properties":{"file":text,"scenarios":{"type":"array","minItems":1,"items":{"type":"string"}}},"additionalProperties":false,"required":["file", "scenarios"]}),
            action: Some(Action::LabSaveSuite),
            permission: Some("lab_edit"),
        },
        Tool {
            name: "beholder_db_snapshots",
            description: "List registered database snapshots by serial, package and database name.",
            input: json!({"type":"object","properties":{},"additionalProperties":false}),
            action: Some(Action::Databases),
            permission: None,
        },
        Tool {
            name: "beholder_db_schema",
            description: "List tables, counts and fields of a pulled database snapshot.",
            input: json!({"type":"object","properties":target,"additionalProperties":false,"required":["serial", "pkg", "db"]}),
            action: Some(Action::Schema),
            permission: None,
        },
        Tool {
            name: "beholder_db_preview",
            description: "Preview one INSERT, UPDATE or DELETE on a previously pulled snapshot. Returns a short-lived review ID. No changes persist. Requires \"database\" in [agent].controls.",
            input: json!({"type":"object","properties":{"serial":text,"pkg":text,"db":text,"sql":text},"additionalProperties":false,"required":["serial", "pkg", "db", "sql"]}),
            action: Some(Action::Preview),
            permission: Some("database"),
        },
        Tool {
            name: "beholder_db_apply",
            description: "Apply the reviewed row changes once on the same target, without replacing the file or restarting the app. Pull again after success. Requires \"database\" in [agent].controls.",
            input: json!({"type":"object","properties":{"serial":text,"pkg":text,"db":text,"review_id":text},"additionalProperties":false,"required":["serial", "pkg", "db", "review_id"]}),
            action: Some(Action::Apply),
            permission: Some("database"),
        },
        Tool {
            name: "beholder_screen_requests",
            description: "Read requests associated with a screen of the active map. Recording is controlled by the user.",
            input: json!({"type":"object","properties":{"screen":text,"app":text},"additionalProperties":false,"required":["screen"]}),
            action: Some(Action::ScreenRequests),
            permission: None,
        },
        ];
        tools.extend(metrics::tools());
        tools.extend(lab::tools());
        tools
    });
    &TOOLS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_accepts_its_time_filters() {
        let metrics = tool("beholder_metrics").unwrap();
        assert!(metrics.validate(&json!({ "last_ms": 60000, "series": true })).is_ok());
        assert!(metrics.validate(&json!({ "from_ms": 1500.5, "to_ms": 9000.0 })).is_ok());
        assert_eq!(metrics.validate(&json!({ "last_ms": -1 })).unwrap_err(), "invalid field: last_ms");
        assert!(metrics.validate(&json!({ "last_ms": "60000" })).is_err());
    }

    #[test]
    fn metrics_tools_validate_scopes_and_keep_changes_separate() {
        for name in ["beholder_metrics", "beholder_assets", "beholder_insights"] {
            let t = tool(name).unwrap();
            assert!(t.validate(&json!({"screen":"Home","last_ms":10})).is_err());
            assert!(t.validate(&json!({"from_ms":10,"to_ms":10})).is_err());
            assert!(t.validate(&json!({"serial":"device","screen":"Home"})).is_ok());
            assert_eq!(t.permission, None);
        }
        let assets = tool("beholder_assets").unwrap();
        assert!(assets.validate(&json!({"filter":"large","limit":20})).is_ok());
        assert!(assets.validate(&json!({"filter":"unknown"})).is_err());
        assert!(assets.validate(&json!({"limit":0})).is_err());
        assert!(assets.validate(&json!({"limit":101})).is_err());
        assert!(tool("beholder_compare").unwrap().validate(&json!({"before":"s1","after":"s2"})).is_ok());
        assert_eq!(tool("beholder_save_snapshot").unwrap().permission, Some("metrics_write"));
        assert_eq!(tool("beholder_set_baseline").unwrap().permission, Some("metrics_write"));
        let delete = tool("beholder_delete_snapshot").unwrap();
        assert_eq!(delete.permission, Some("metrics_delete"));
        assert!(delete.validate(&json!({"id":"s1"})).is_err());
        assert!(delete.validate(&json!({"id":"s1","confirm":false})).is_err());
    }

    #[test]
    fn rejects_empty_ambiguous_and_malformed_lab_targets() {
        let stop = tool("beholder_lab_stop").unwrap();
        for args in [
            json!({}),
            json!({"all":false}),
            json!({"serial":null}),
            json!({"serial":" "}),
            json!({"serial":"a","all":true}),
            json!({"serial":123}),
        ] {
            assert!(stop.validate(&args).is_err());
        }
        assert!(stop.validate(&json!({"serial":"emu"})).is_ok());
        assert!(stop.validate(&json!({"all":true})).is_ok());
        let run = tool("beholder_lab_run").unwrap();
        for assignment in [
            json!({"serial":"a"}),
            json!({"suite":"s"}),
            json!({"serial":"a","matrix":"m","test":"t"}),
            json!({"serial":"a","suite":"s","extra":true}),
        ] {
            assert!(run
                .validate(&json!({"environment":"qa","assignments":[assignment]}))
                .is_err());
        }
        let edit = tool("beholder_lab_set_rows").unwrap();
        for row in [
            json!({}),
            json!({"name":"ok","vars":[]}),
            json!({"name":"ok","values":{}}),
        ] {
            assert!(edit.validate(&json!({"file":"m","rows":[row]})).is_err());
        }
    }
}
