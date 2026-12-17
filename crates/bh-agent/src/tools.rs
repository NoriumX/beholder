use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
}

pub const TOOL_CATALOG: &[ToolSpec] = &[
    ToolSpec {
        name: "beholder_focus",
        description: "Current Beholder focus: active target, capture state, request/failure counts, pinned items. Call this first.",
    },
    ToolSpec {
        name: "beholder_requests",
        description: "Compact request lines (id method path status ms). Default: failures plus pinned, newest window of 50. Pass serial to see only the requests captured from that device (several devices can be captured at once); without it every captured device is included.",
    },
    ToolSpec {
        name: "beholder_request",
        description: "Full detail of one exchange by id, bodies truncated by default.",
    },
    ToolSpec {
        name: "beholder_console",
        description: "Recent console (logcat) lines of the focus app, crashes always included.",
    },
    ToolSpec {
        name: "beholder_to_curl",
        description: "cURL replay command for one exchange by id.",
    },
    ToolSpec {
        name: "beholder_locate",
        description: "Locate where this request's endpoint appears in the current repo (ripgrep over cwd), returns file:line matches.",
    },
    ToolSpec {
        name: "beholder_metrics",
        description: "Session traffic metrics: lifetime totals (requests, failures, downloaded/uploaded wire bytes) plus top domains in the visible window with p95 latency. Call to answer data-usage or slowness questions.",
    },
    ToolSpec {
        name: "beholder_snapshots",
        description: "List saved metric snapshots (id, label, request count, downloaded bytes). Compare two via beholder_snapshot detail.",
    },
    ToolSpec {
        name: "beholder_snapshot",
        description: "Full detail of one saved metric snapshot by id: totals and per-domain breakdown.",
    },
    ToolSpec {
        name: "beholder_db_query",
        description: "Run a read-only SQL query (SELECT only; writes rejected) against a pulled device-DB snapshot. Only databases pulled while Beholder ran the agent bridge are available.",
    },
    ToolSpec {
        name: "beholder_db_pull",
        description: "List an app's databases on the device (omit db), or pull a fresh snapshot of one (pass db) so beholder_db_query can read it. Reads only; the device copy is never changed. Needs adb root, su or a debuggable app.",
    },
    ToolSpec {
        name: "beholder_lab",
        description: "The test lab folder set under [lab] in config.toml: its Argent e2e tests, their data (matrices/*.toml, each with a test, an app and [[rows]] of vars), environments, suites and action catalogs (catalog/*.toml) with reusable steps, feature scenarios and their run modes, each with a summary of its last run (counts and failed steps with reason and screenshot). Active runs are listed under runs, one per device serial (several devices can run at once), each with its phase, step and results so far. Pass row (and matrix when the row name repeats) or test to get every step of that last run with the requests each step sent and, when it failed, what the screen showed and any crash (evidence). A row var is a fixed string or a live rule Beholder resolves before each run: { live = 'label', db = 'app.db', sql = 'select ...' } takes the first cell of the query on a fresh database pull, { live = 'label', request = '/path', pick = 'items.0.id' } reads the newest captured response. To add data that meets a condition, find it with beholder_db_pull, beholder_db_query and beholder_requests, then write the rule into the matrix file.",
    },
    ToolSpec {
        name: "beholder_lab_run",
        description: "Start test lab runs on devices that are already online, one assignment per device, all in one environment. It works only when the person using Beholder set lab_runs = true under [agent] in config.toml. Each assignment takes a serial and one of: suite (suites/*.toml), scenarios (tests, suite folders and matrices, run in order), test, or matrix (add rows to run only some variants). The requests the environment blocks stay blocked; an agent cannot let them through. It returns as soon as the runs start: call beholder_lab to follow them under runs, then pass test, or matrix and row, to read a failure with its steps, what the screen showed and any crash.",
    },
    ToolSpec {
        name: "beholder_lab_stop",
        description: "Stop the test lab run of one device (serial), or every active run when serial is missing. It works only when lab_runs = true under [agent] in config.toml.",
    },
    ToolSpec {
        name: "beholder_screenmap",
        description: "Screen map of an app, built from taps and screen views and grown across capture sessions: its screens with the path of each screenshot (shot), the element tapped for each transition, elements tapped and not tapped per screen, and the steps from launch to each screen whose path is known. Defaults to the live app, or pass app for another mapped app; an app with no map is an error.",
    },
    ToolSpec {
        name: "beholder_uitree",
        description: "Current UI tree of a device screen: one line per meaningful node (class, resource id, text, content description, normalized tap point @(x,y) and flags), indented by nesting. Defaults to the target selected in Beholder, or pass serial. Pass screenshot=true to also save a PNG of the screen and get its path.",
    },
    ToolSpec {
        name: "beholder_screenmaps",
        description: "Lists the apps that have a screen map and the most recent capture sessions. Call it to find the app name for beholder_screenmap.",
    },
];

pub fn catalog() -> &'static [ToolSpec] {
    TOOL_CATALOG
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEHOLDER_MCP_MAIN: &str = include_str!("../../beholder-mcp/src/main.rs");

    fn quoted_tool_names(source: &str) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        let mut rest = source;
        while let Some(pos) = rest.find("\"beholder_") {
            let after = &rest[pos + 1..];
            let Some(end) = after.find('"') else { break };
            names.push(&after[..end]);
            rest = &rest[pos + 1 + end..];
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    #[test]
    fn catalog_is_not_empty_and_names_are_unique() {
        let names: Vec<&str> = TOOL_CATALOG.iter().map(|t| t.name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert!(!TOOL_CATALOG.is_empty());
        assert_eq!(names.len(), sorted.len());
    }

    #[test]
    fn catalog_names_match_the_stdio_mcp_dispatch() {
        let dispatch = quoted_tool_names(BEHOLDER_MCP_MAIN);
        let mut catalog_names: Vec<&str> = TOOL_CATALOG.iter().map(|t| t.name).collect();
        catalog_names.sort_unstable();
        assert_eq!(catalog_names, dispatch);
    }

    #[test]
    fn catalog_descriptions_match_the_stdio_mcp_descriptor() {
        for tool in TOOL_CATALOG {
            assert!(
                BEHOLDER_MCP_MAIN.contains(tool.description),
                "description drifted for {}",
                tool.name
            );
        }
    }

    #[test]
    fn catalog_serializes_name_and_description() {
        let json = serde_json::to_value(catalog()).unwrap();
        let first = &json.as_array().unwrap()[0];
        assert_eq!(first["name"], "beholder_focus");
        assert!(first["description"].as_str().unwrap().contains("focus"));
    }
}
