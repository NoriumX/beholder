use serde_json::{json, Value};
use std::io::{BufRead, Write};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PROTOCOL_VERSION: &str = "2024-11-05";

fn tools_descriptor() -> Value {
    json!({
        "tools": [
            {
                "name": "beholder_focus",
                "description": "Current Beholder focus: active target, capture state, request/failure counts, pinned items. Call this first.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "beholder_requests",
                "description": "Compact request lines (id method path status ms). Default: failures plus pinned, newest window of 50. Pass serial to see only the requests captured from that device (several devices can be captured at once); without it every captured device is included.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "status": { "type": "string", "enum": ["failed", "all"], "default": "failed" },
                        "search": { "type": "string" },
                        "host": { "type": "string" },
                        "serial": { "type": "string" },
                        "since_id": { "type": "integer", "default": 0 },
                        "limit": { "type": "integer", "default": 50 }
                    }
                }
            },
            {
                "name": "beholder_request",
                "description": "Full detail of one exchange by id, bodies truncated by default.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "integer" },
                        "body": { "type": "string", "enum": ["truncated", "full"], "default": "truncated" }
                    },
                    "required": ["id"]
                }
            },
            {
                "name": "beholder_console",
                "description": "Recent console (logcat) lines of the focus app, crashes always included.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "level": { "type": "string", "enum": ["Verbose", "Debug", "Info", "Warn", "Error", "Fatal"] },
                        "search": { "type": "string" },
                        "limit": { "type": "integer", "default": 100 }
                    }
                }
            },
            {
                "name": "beholder_to_curl",
                "description": "cURL replay command for one exchange by id.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "id": { "type": "integer" } },
                    "required": ["id"]
                }
            },
            {
                "name": "beholder_locate",
                "description": "Locate where this request's endpoint appears in the current repo (ripgrep over cwd), returns file:line matches.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "id": { "type": "integer" } },
                    "required": ["id"]
                }
            },
            {
                "name": "beholder_metrics",
                "description": "Session traffic metrics: lifetime totals (requests, failures, downloaded/uploaded wire bytes) plus top domains in the visible window with p95 latency. Call to answer data-usage or slowness questions.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "beholder_snapshots",
                "description": "List saved metric snapshots (id, label, request count, downloaded bytes). Compare two via beholder_snapshot detail.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "beholder_snapshot",
                "description": "Full detail of one saved metric snapshot by id: totals and per-domain breakdown.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"]
                }
            },
            {
                "name": "beholder_db_query",
                "description": "Run a read-only SQL query (SELECT only; writes rejected) against a pulled device-DB snapshot. Only databases pulled while Beholder ran the agent bridge are available.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "serial": { "type": "string" },
                        "pkg": { "type": "string" },
                        "db": { "type": "string" },
                        "sql": { "type": "string", "description": "SELECT statement" }
                    },
                    "required": ["serial", "pkg", "db", "sql"]
                }
            },
            {
                "name": "beholder_db_pull",
                "description": "List an app's databases on the device (omit db), or pull a fresh snapshot of one (pass db) so beholder_db_query can read it. Reads only; the device copy is never changed. Needs adb root, su or a debuggable app.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "serial": { "type": "string" },
                        "pkg": { "type": "string" },
                        "db": { "type": "string" }
                    },
                    "required": ["serial", "pkg"]
                }
            },
            {
                "name": "beholder_lab",
                "description": "The test lab folder set under [lab] in config.toml: its Argent e2e tests, their data (matrices/*.toml, each with a test, an app and [[rows]] of vars), environments, suites and action catalogs (catalog/*.toml) with reusable steps, feature scenarios and their run modes, each with a summary of its last run (counts and failed steps with reason and screenshot). Active runs are listed under runs, one per device serial (several devices can run at once), each with its phase, step and results so far. Pass row (and matrix when the row name repeats) or test to get every step of that last run with the requests each step sent and, when it failed, what the screen showed and any crash (evidence). A row var is a fixed string or a live rule Beholder resolves before each run: { live = 'label', db = 'app.db', sql = 'select ...' } takes the first cell of the query on a fresh database pull, { live = 'label', request = '/path', pick = 'items.0.id' } reads the newest captured response. To add data that meets a condition, find it with beholder_db_pull, beholder_db_query and beholder_requests, then write the rule into the matrix file.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "matrix": { "type": "string", "description": "matrix file, e.g. advisor-oe-plp" },
                        "row": { "type": "string" },
                        "test": { "type": "string", "description": "test path, e.g. .argent/e2e/app/flow.yaml" }
                    }
                }
            },
            {
                "name": "beholder_lab_run",
                "description": "Start test lab runs on devices that are already online, one assignment per device, all in one environment. It works only when the person using Beholder set lab_runs = true under [agent] in config.toml. Each assignment takes a serial and one of: suite (suites/*.toml), scenarios (tests, suite folders and matrices, run in order), test, or matrix (add rows to run only some variants). The requests the environment blocks stay blocked; an agent cannot let them through. It returns as soon as the runs start: call beholder_lab to follow them under runs, then pass test, or matrix and row, to read a failure with its steps, what the screen showed and any crash.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "environment": { "type": "string", "description": "environment file, e.g. environments/qa.toml" },
                        "assignments": {
                            "type": "array",
                            "minItems": 1,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "serial": { "type": "string" },
                                    "suite": { "type": "string" },
                                    "scenarios": { "type": "array", "items": { "type": "string" } },
                                    "test": { "type": "string" },
                                    "matrix": { "type": "string" },
                                    "rows": { "type": "array", "items": { "type": "string" } }
                                },
                                "required": ["serial"]
                            }
                        }
                    },
                    "required": ["environment", "assignments"]
                }
            },
            {
                "name": "beholder_lab_stop",
                "description": "Stop the test lab run of one device (serial), or every active run when serial is missing. It works only when lab_runs = true under [agent] in config.toml.",
                "inputSchema": { "type": "object", "properties": { "serial": { "type": "string" } } }
            },
            {
                "name": "beholder_screenmap",
                "description": "Screen map of an app, built from taps and screen views and grown across capture sessions: its screens with the path of each screenshot (shot), the element tapped for each transition, elements tapped and not tapped per screen, and the steps from launch to each screen whose path is known. Defaults to the live app, or pass app for another mapped app; an app with no map is an error.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "app": { "type": "string" } }
                }
            },
            {
                "name": "beholder_uitree",
                "description": "Current UI tree of a device screen: one line per meaningful node (class, resource id, text, content description, normalized tap point @(x,y) and flags), indented by nesting. Defaults to the target selected in Beholder, or pass serial. Pass screenshot=true to also save a PNG of the screen and get its path.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "serial": { "type": "string" },
                        "screenshot": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "beholder_screenmaps",
                "description": "Lists the apps that have a screen map and the most recent capture sessions. Call it to find the app name for beholder_screenmap.",
                "inputSchema": { "type": "object", "properties": {} }
            }
        ]
    })
}

async fn handle_message(method: &str, params: Option<Value>) -> Result<Value, Value> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "beholder-mcp", "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools_descriptor()),
        "tools/call" => {
            let params = params.unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match tool_call(name, &args).await {
                Ok(text) => Ok(json!({ "content": [{ "type": "text", "text": text }] })),
                Err(e) => Ok(json!({
                    "content": [{ "type": "text", "text": e }],
                    "isError": true
                })),
            }
        }
        _ => Err(json!({ "code": -32601, "message": "method_not_found" })),
    }
}

fn query_path(path: &str, args: &Value, keys: &[&str]) -> String {
    let pairs: Vec<String> = keys
        .iter()
        .filter_map(|key| {
            let value = args.get(*key).and_then(Value::as_str).filter(|v| !v.is_empty())?;
            Some(format!("{key}={}", encode(value)))
        })
        .collect();
    if pairs.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", pairs.join("&"))
    }
}

fn screenmap_path(args: &Value) -> String {
    match args.get("app").and_then(Value::as_str).filter(|a| !a.is_empty()) {
        Some(app) => format!("/screenmap?app={}", encode(app)),
        None => "/screenmap".to_string(),
    }
}

async fn tool_call(name: &str, args: &Value) -> Result<String, String> {
    let id = args.get("id").and_then(Value::as_i64).unwrap_or(0);
    match name {
        "beholder_focus" => api_get("/focus").await.map(|v| v.to_string()),
        "beholder_requests" => {
            let mut qs = Vec::new();
            if let Some(status) = args.get("status").and_then(Value::as_str) {
                qs.push(format!("status={status}"));
            }
            if let Some(search) = args.get("search").and_then(Value::as_str) {
                qs.push(format!("search={}", encode(search)));
            }
            if let Some(host) = args.get("host").and_then(Value::as_str) {
                qs.push(format!("host={}", encode(host)));
            }
            if let Some(serial) = args.get("serial").and_then(Value::as_str) {
                qs.push(format!("serial={}", encode(serial)));
            }
            if let Some(since) = args.get("since_id").and_then(Value::as_i64) {
                qs.push(format!("since_id={since}"));
            }
            if let Some(limit) = args.get("limit").and_then(Value::as_i64) {
                qs.push(format!("limit={limit}"));
            }
            let query = if qs.is_empty() { String::new() } else { format!("?{}", qs.join("&")) };
            api_get(&format!("/requests{query}")).await.map(|v| v.to_string())
        }
        "beholder_request" => {
            let body = args.get("body").and_then(Value::as_str).unwrap_or("truncated");
            api_get(&format!("/requests/{id}?body={body}")).await.map(|v| v.to_string())
        }
        "beholder_console" => {
            let mut qs = Vec::new();
            if let Some(level) = args.get("level").and_then(Value::as_str) {
                qs.push(format!("level={level}"));
            }
            if let Some(search) = args.get("search").and_then(Value::as_str) {
                qs.push(format!("search={}", encode(search)));
            }
            if let Some(limit) = args.get("limit").and_then(Value::as_i64) {
                qs.push(format!("limit={limit}"));
            }
            let query = if qs.is_empty() { String::new() } else { format!("?{}", qs.join("&")) };
            api_get(&format!("/console{query}")).await.map(|v| v.to_string())
        }
        "beholder_to_curl" => api_get(&format!("/curl?id={id}")).await.map(|v| v.to_string()),
        "beholder_locate" => locate(id).await.map(|v| v.to_string()),
        "beholder_metrics" => api_get("/metrics").await.map(|v| v.to_string()),
        "beholder_screenmap" => api_get(&screenmap_path(args)).await.map(|v| v.to_string()),
        "beholder_screenmaps" => api_get("/screenmap/apps").await.map(|v| v.to_string()),
        "beholder_snapshots" => api_get("/snapshots").await.map(|v| v.to_string()),
        "beholder_snapshot" => {
            let sid = args.get("id").and_then(Value::as_str).unwrap_or("");
            if sid.is_empty() {
                return Err("missing id".to_string());
            }
            api_get(&format!("/snapshots/{}", encode(sid)))
                .await
                .map(|v| v.to_string())
        }
        "beholder_db_query" => {
            let field = |name: &str| -> Result<&str, String> {
                args.get(name)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| format!("missing field: {name}"))
            };
            let payload = serde_json::json!({
                "serial": field("serial")?,
                "pkg": field("pkg")?,
                "db": field("db")?,
                "sql": field("sql")?,
            });
            api_post("/db/query", &payload).await.map(|v| v.to_string())
        }
        "beholder_lab" => api_get(&query_path("/lab", args, &["matrix", "row", "test"])).await.map(|v| v.to_string()),
        "beholder_lab_run" => api_post("/lab/run", args).await.map(|v| v.to_string()),
        "beholder_lab_stop" => api_post("/lab/stop", args).await.map(|v| v.to_string()),
        "beholder_uitree" => {
            let mut path = query_path("/uitree", args, &["serial"]);
            if args.get("screenshot").and_then(Value::as_bool) == Some(true) {
                path.push(if path.contains('?') { '&' } else { '?' });
                path.push_str("screenshot=true");
            }
            api_get(&path).await.map(|v| v.to_string())
        }
        "beholder_db_pull" => {
            let field = |name: &str| args.get(name).and_then(Value::as_str).filter(|s| !s.is_empty());
            let (Some(serial), Some(pkg)) = (field("serial"), field("pkg")) else {
                return Err("missing field: serial or pkg".to_string());
            };
            let mut payload = serde_json::json!({ "serial": serial, "pkg": pkg });
            if let Some(db) = field("db") {
                payload["db"] = Value::from(db);
            }
            api_post("/db/pull", &payload).await.map(|v| v.to_string())
        }
        _ => Err(format!("unknown tool: {name}")),
    }
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn discovery_path() -> std::path::PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    home.join(".beholder").join("agent.json")
}

fn read_discovery() -> Result<(u16, String), String> {
    let path = discovery_path();
    let raw = std::fs::read_to_string(&path).map_err(|_| "Beholder is not running. Start Beholder and retry.".to_string())?;
    let v: Value = serde_json::from_str(&raw).map_err(|_| "invalid Beholder discovery file".to_string())?;
    Ok((
        v.get("port").and_then(Value::as_u64).ok_or("invalid Beholder discovery file")? as u16,
        v.get("token").and_then(Value::as_str).ok_or("invalid Beholder discovery file")?.to_string(),
    ))
}

async fn api_get(path_and_query: &str) -> Result<Value, String> {
    let (port, token) = read_discovery()?;
    request(port, &token, path_and_query).await
}

async fn api_post(path: &str, body: &Value) -> Result<Value, String> {
    let (port, token) = read_discovery()?;
    let payload = serde_json::to_string(body).map_err(|e| e.to_string())?;
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|_| "Beholder is not running. Start Beholder and retry.".to_string())?;
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    read_response(stream).await
}

async fn request(port: u16, token: &str, path_and_query: &str) -> Result<Value, String> {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|_| "Beholder is not running. Start Beholder and retry.".to_string())?;
    let req = format!(
        "GET {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    read_response(stream).await
}

async fn read_response(
    mut stream: tokio::net::TcpStream,
) -> Result<Value, String> {
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "invalid response from Beholder".to_string())?;
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "invalid response from Beholder".to_string())?;
    if status != 200 {
        let detail = serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| body.to_string());
        return Err(format!("Beholder API error {status}: {detail}"));
    }
    serde_json::from_str(body).map_err(|_| "invalid response from Beholder".to_string())
}

fn stable_suffix(url: &str) -> String {
    let no_query = url.split('?').next().unwrap_or(url);
    let path = no_query
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(_, p)| p)
        .unwrap_or(no_query);
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let take = segs.len().min(3);
    segs[segs.len() - take..].join("/")
}

async fn locate(id: i64) -> Result<Value, String> {
    let detail = api_get(&format!("/requests/{id}?body=truncated")).await?;
    let url = detail
        .get("request")
        .and_then(|r| r.get("url"))
        .and_then(Value::as_str)
        .ok_or("request not found")?;
    let pattern = stable_suffix(url);
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    search_repo(&cwd, &pattern)
}

fn search_repo(cwd: &std::path::Path, pattern: &str) -> Result<Value, String> {
    let out = std::process::Command::new("rg")
        .args(["--line-number", "--no-heading", "-F", "-e", pattern])
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("rg is required for locate: {e}"))?;
    interpret_rg(
        out.status.code(),
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
        pattern,
    )
}

fn interpret_rg(code: Option<i32>, stdout_text: &str, stderr_text: &str, pattern: &str) -> Result<Value, String> {
    if !matches!(code, Some(0) | Some(1)) {
        let detail = stderr_text.trim();
        return Err(format!(
            "rg failed ({}): {}",
            code.map(|c| c.to_string()).unwrap_or_else(|| "signal".into()),
            if detail.is_empty() { "no output" } else { detail }
        ));
    }
    let matches: Vec<&str> = stdout_text.lines().take(20).collect();
    if matches.is_empty() {
        return Ok(json!({
            "pattern": pattern,
            "matches": [],
            "note": format!("no matches for '{pattern}' in the current repo")
        }));
    }
    Ok(json!({ "pattern": pattern, "matches": matches }))
}

async fn handle_line(line: &str) -> Option<Value> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
        return Some(json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": { "code": -32700, "message": "Parse error" }
        }));
    };
    let id = msg.get("id")?.clone();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("").to_string();
    let params = msg.get("params").cloned();
    Some(match handle_message(&method, params).await {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
    })
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let stdout = std::io::stdout();
    while let Some(line) = rx.recv().await {
        if let Some(out) = handle_line(&line).await {
            let mut lock = stdout.lock();
            let _ = writeln!(lock, "{out}");
            let _ = lock.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn malformed_json_line_gets_parse_error() {
        let out = handle_line("{not json").await.unwrap();
        assert_eq!(out["jsonrpc"], "2.0");
        assert!(out["id"].is_null());
        assert_eq!(out["error"]["code"], -32700);
        assert_eq!(out["error"]["message"], "Parse error");
    }

    #[test]
    fn rg_error_status_is_a_tool_error() {
        let err = interpret_rg(Some(2), "", "regex parse error", "a(b").unwrap_err();
        assert!(err.contains("regex parse error"));
        let ok = interpret_rg(Some(1), "", "", "zzz").unwrap();
        assert_eq!(ok["matches"], json!([]));
    }

    #[test]
    fn locate_search_uses_fixed_strings() {
        let dir = std::env::temp_dir().join(format!("bh-mcp-locate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "axb\nliteral a.b here\nf(x)\n").unwrap();
        let res = search_repo(&dir, "a.b").unwrap();
        let hits = res["matches"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].as_str().unwrap().contains("literal a.b"));
        let res = search_repo(&dir, "f(x").unwrap();
        assert_eq!(res["matches"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn initialize_returns_capabilities() {
        let res = handle_message("initialize", None).await.unwrap();
        assert_eq!(res["protocolVersion"], "2024-11-05");
        assert!(res["capabilities"]["tools"].is_object());
        assert_eq!(res["serverInfo"]["name"], "beholder-mcp");
    }

    #[tokio::test]
    async fn ping_returns_empty_object() {
        let res = handle_message("ping", None).await.unwrap();
        assert_eq!(res, json!({}));
    }

    #[tokio::test]
    async fn tools_list_has_seventeen_tools() {
        let res = handle_message("tools/list", None).await.unwrap();
        let tools = res["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 17);
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|t| t.get("name").and_then(Value::as_str))
            .collect();
        for expected in [
            "beholder_focus",
            "beholder_requests",
            "beholder_request",
            "beholder_console",
            "beholder_to_curl",
            "beholder_locate",
            "beholder_metrics",
            "beholder_snapshots",
            "beholder_snapshot",
            "beholder_db_query",
            "beholder_db_pull",
            "beholder_lab",
            "beholder_lab_run",
            "beholder_lab_stop",
            "beholder_screenmap",
            "beholder_screenmaps",
            "beholder_uitree",
        ] {
            assert!(names.contains(&expected), "missing tool: {expected}");
        }
    }

    #[tokio::test]
    async fn db_query_tool_requires_all_fields() {
        let res = handle_message(
            "tools/call",
            Some(json!({ "name": "beholder_db_query", "arguments": { "sql": "SELECT 1" } })),
        )
        .await
        .unwrap();
        assert_eq!(res["isError"], true);
        let text = res["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("missing field: serial"));
    }

    #[tokio::test]
    async fn unknown_method_returns_32601() {
        let err = handle_message("resources/list", None).await.unwrap_err();
        assert_eq!(err["code"], -32601);
    }

    #[tokio::test]
    async fn tools_call_unknown_tool_is_domain_error() {
        let res = handle_message("tools/call", Some(json!({ "name": "nope", "arguments": {} })))
            .await
            .unwrap();
        assert_eq!(res["isError"], true);
        assert_eq!(res["content"][0]["type"], "text");
        assert_eq!(res["content"][0]["text"], "unknown tool: nope");
    }

    #[test]
    fn screenmap_path_passes_the_app_encoded() {
        assert_eq!(screenmap_path(&json!({})), "/screenmap");
        assert_eq!(screenmap_path(&json!({ "app": "" })), "/screenmap");
        assert_eq!(screenmap_path(&json!({ "app": "com.a b" })), "/screenmap?app=com.a%20b");
    }

    #[test]
    fn query_path_encodes_present_args_only() {
        assert_eq!(query_path("/lab", &json!({}), &["matrix", "row"]), "/lab");
        assert_eq!(
            query_path("/lab", &json!({ "matrix": "a b", "row": "", "test": "x" }), &["matrix", "row"]),
            "/lab?matrix=a%20b"
        );
        assert_eq!(query_path("/lab", &json!({ "row": "one", "test": ".argent/e2e/t.yaml" }), &["row", "test"]), "/lab?row=one&test=.argent%2Fe2e%2Ft.yaml");
    }

    #[test]
    fn stable_suffix_drops_host_and_query() {
        assert_eq!(stable_suffix("https://a.dev/api/v2/login?x=1"), "api/v2/login");
        assert_eq!(stable_suffix("https://a.dev/health"), "health");
    }

    #[test]
    fn encode_escapes_reserved_chars() {
        assert_eq!(encode("a b/c~d"), "a%20b%2Fc~d");
    }

    #[tokio::test]
    async fn notifications_are_ignored() {
        let line = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert!(handle_line(line).await.is_none());
    }

    #[tokio::test]
    async fn handle_line_wraps_result_with_id() {
        let out = handle_line(r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#).await.unwrap();
        assert_eq!(out["jsonrpc"], "2.0");
        assert_eq!(out["id"], 7);
        assert_eq!(out["result"], json!({}));
    }

    #[tokio::test]
    async fn request_against_stub_server() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            assert!(req.starts_with("GET /focus"));
            assert!(req.contains("Authorization: Bearer tok"));
            let body = r#"{"target":"emu"}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            s.write_all(resp.as_bytes()).await.unwrap();
        });
        let v = request(port, "tok", "/focus").await.unwrap();
        assert_eq!(v["target"], "emu");
    }

    #[tokio::test]
    async fn request_maps_http_error_to_domain_error() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf).await;
            let body = r#"{"error":"not_found"}"#;
            let resp = format!("HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            s.write_all(resp.as_bytes()).await.unwrap();
        });
        let err = request(port, "tok", "/requests/999").await.unwrap_err();
        assert!(err.contains("404"), "unexpected error: {err}");
        assert!(err.contains("not_found"), "unexpected error: {err}");
    }
}
