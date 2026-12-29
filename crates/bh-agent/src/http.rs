use crate::store::{AgentStore, ConsoleQuery, ReqQuery, StatusFilter};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

pub struct ServerHandle {
    pub port: u16,
    shutdown: Arc<Notify>,
    task: Option<JoinHandle<()>>,
}

impl ServerHandle {
    pub async fn shutdown(mut self) {
        self.shutdown.notify_one();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

pub fn discovery_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".beholder").join("agent.json")
}

pub fn generate_token() -> String {
    let mut hex = String::with_capacity(64);
    for i in 0..4u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        h.write_u64(nanos ^ (i << 32) ^ (std::process::id() as u64));
        let _ = h.write(&i.to_le_bytes());
        hex.push_str(&format!("{:016x}", h.finish()));
    }
    hex
}

pub async fn serve(store: Arc<AgentStore>, bind: &str, token: &str) -> std::io::Result<u16> {
    Ok(serve_with(store, bind, token, Some(discovery_path())).await?.port)
}

pub async fn serve_with(
    store: Arc<AgentStore>,
    bind: &str,
    token: &str,
    discovery: Option<PathBuf>,
) -> std::io::Result<ServerHandle> {
    let listener = TcpListener::bind(bind).await?;
    let port = listener.local_addr()?.port();
    if let Some(path) = discovery {
        write_discovery(path, port, token)?;
    }
    let token = token.to_string();
    let shutdown = Arc::new(Notify::new());
    let task = {
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown.notified() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { continue };
                        let store = store.clone();
                        let token = token.clone();
                        tokio::spawn(async move {
                            let _ = handle(stream, store, token).await;
                        });
                    }
                }
            }
        })
    };
    Ok(ServerHandle {
        port,
        shutdown,
        task: Some(task),
    })
}

fn write_discovery(path: PathBuf, port: u16, token: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = json!({ "port": port, "token": token }).to_string();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    std::io::Write::write_all(&mut file, body.as_bytes())?;
    Ok(())
}

struct ConnGuard(Arc<AgentStore>);

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.agent_conn_close();
    }
}

async fn handle(mut stream: TcpStream, store: Arc<AgentStore>, token: String) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 64 * 1024 {
            break;
        }
    }
    let header_end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .unwrap_or(buf.len());
    let head_text = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head_text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let expected = format!("Bearer {token}");
    let auth_ok = lines.any(|l| {
        l.split_once(':')
            .map(|(k, v)| k.trim().eq_ignore_ascii_case("authorization") && v.trim() == expected)
            .unwrap_or(false)
    });
    let _guard = auth_ok.then(|| {
        store.agent_conn_open();
        ConnGuard(store.clone())
    });
    let content_length = head_text
        .lines()
        .find_map(|l| {
            l.split_once(':').and_then(|(k, v)| {
                k.trim()
                    .eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse::<usize>().ok())?
            })
        })
        .unwrap_or(0);
    let mut body_bytes = buf[header_end..].to_vec();
    let capped = content_length.min(64 * 1024);
    while body_bytes.len() < capped {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&chunk[..n]);
    }
    body_bytes.truncate(capped);
    let body_text = String::from_utf8_lossy(&body_bytes).into_owned();
    let (status, body) = if !auth_ok {
        (401, json!({ "error": "unauthorized" }))
    } else if method == "GET" && matches!(target.split('?').next(), Some("/screenmap" | "/screenmap/apps" | "/uitree" | "/lab")) {
        let store = store.clone();
        tokio::task::spawn_blocking(move || route(&store, &target))
            .await
            .unwrap_or_else(|_| (500, json!({ "error": "internal" })))
    } else if method == "GET" {
        route(&store, &target)
    } else if method == "POST" {
        route_post(&store, &target, &body_text).await
    } else {
        (405, json!({ "error": "method_not_allowed" }))
    };
    respond(stream, status, &body).await
}

async fn route_post(store: &Arc<AgentStore>, target: &str, body: &str) -> (u16, Value) {
    let path = target.split('?').next().unwrap_or(&target);
    match path {
        route if route.starts_with("/tools/") => {
            let Ok(args) = serde_json::from_str::<Value>(body) else {
                return (400, json!({"error":"invalid_json"}));
            };
            let name = route["/tools/".len()..].to_owned();
            let store = store.clone();
            tokio::task::spawn_blocking(move || store.bridge.call(&store, &name, args))
                .await
                .unwrap_or_else(|_| (500, json!({"error":"internal"})))
        }
        "/db/query" => {
            let store = store.clone();
            let body = body.to_string();
            tokio::task::spawn_blocking(move || route_db_query(&store, &body))
                .await
                .unwrap_or_else(|_| (500, json!({ "error": "internal" })))
        }
        "/db/pull" => {
            let store = store.clone();
            let body = body.to_string();
            tokio::task::spawn_blocking(move || route_db_pull(&store, &body))
                .await
                .unwrap_or_else(|_| (500, json!({ "error": "internal" })))
        }
        "/lab/run" | "/lab/stop" => {
            let store = store.clone();
            let (path, body) = (path.to_string(), body.to_string());
            tokio::task::spawn_blocking(move || route_lab_control(&store, &path, &body))
                .await
                .unwrap_or_else(|_| (500, json!({ "error": "internal" })))
        }
        _ => (404, json!({ "error": "not_found" })),
    }
}

fn route_lab_control(store: &AgentStore, path: &str, body: &str) -> (u16, Value) {
    if !store.lab_runs_allowed() {
        return (403, json!({ "error": "agents cannot control lab runs: the person using Beholder allows it with lab_runs = true under [agent] in config.toml" }));
    }
    let Ok(request) = serde_json::from_str::<Value>(body) else {
        return (400, json!({ "error": "invalid_json" }));
    };
    let outcome = if path == "/lab/run" {
        store.start_lab(request)
    } else {
        if let Err(error) = beholder_mcp::tool("beholder_lab_stop").unwrap().validate(&request) {
            return (400, json!({"error": error}));
        }
        store.stop_lab_runs(request["serial"].as_str()).map(|pids| pids.into_iter().for_each(crate::lab::stop))
    };
    match outcome {
        Ok(()) => (200, json!({ "ok": true })),
        Err(error) => (400, json!({ "error": error })),
    }
}

fn route_db_pull(store: &AgentStore, body: &str) -> (u16, Value) {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return (400, json!({ "error": "invalid_json" })),
    };
    let field = |name: &str| parsed.get(name).and_then(Value::as_str).filter(|s| !s.is_empty());
    let (Some(serial), Some(pkg)) = (field("serial"), field("pkg")) else {
        return (400, json!({ "error": "missing_field" }));
    };
    match store.pull_database(serial, pkg, field("db")) {
        Ok(result) => (200, result),
        Err(e) => (400, json!({ "error": e })),
    }
}

fn route_db_query(store: &AgentStore, body: &str) -> (u16, Value) {
    let parsed: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return (400, json!({ "error": "invalid_json" })),
    };
    let field = |name: &str| -> Option<&str> { parsed.get(name).and_then(Value::as_str) };
    let (Some(serial), Some(pkg), Some(db), Some(sql)) =
        (field("serial"), field("pkg"), field("db"), field("sql"))
    else {
        return (400, json!({ "error": "missing_field" }));
    };
    let Some(path) = store.database_path(serial, pkg, db) else {
        return (404, json!({ "error": "unknown_database" }));
    };
    match bh_db::open_snapshot(std::path::Path::new(&path)) {
        Ok(conn) => match bh_db::run_query(&conn, sql) {
            Ok(result) => (
                200,
                serde_json::to_value(result).unwrap_or(Value::Null),
            ),
            Err(e) => (400, json!({ "error": e.to_string() })),
        },
        Err(e) => (500, json!({ "error": e.to_string() })),
    }
}

async fn respond(mut stream: TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let payload = body.to_string();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(payload.as_bytes()).await?;
    stream.shutdown().await?;
    Ok(())
}

fn route(store: &AgentStore, target: &str) -> (u16, Value) {
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, parse_query(q)),
        None => (target, HashMap::new()),
    };
    match path {
        "/focus" => (200, store.focus()),
        "/metrics" => match metrics_query(&query).and_then(|asked| store.metrics(&asked)) {
            Ok(report) => (200, json!(report)),
            Err(error) => (400, json!({ "error": error })),
        },
        "/lab" => match store.lab() {
            Some(mut lab) => {
                let param = |name: &str| query.get(name).map(|s| s.as_str()).filter(|s| !s.is_empty());
                if param("row").is_some() || param("test").is_some() {
                    match crate::lab::run_detail(&lab, param("matrix"), param("row"), param("test")) {
                        Ok(last) => (200, json!({ "last": last })),
                        Err(error) => (404, json!({ "error": error })),
                    }
                } else {
                    crate::lab::summarize(&mut lab);
                    (200, lab)
                }
            }
            None => (404, json!({ "error": "no lab: set dir under [lab] in config.toml" })),
        },
        "/uitree" => {
            let screenshot = query.get("screenshot").is_some_and(|v| v == "true" || v == "1");
            match store.ui_tree(query.get("serial").map(|s| s.as_str()), screenshot) {
                Ok(tree) => (200, tree),
                Err(error) => (400, json!({ "error": error })),
            }
        }
        "/screenmap" => screenmap_json(store, query.get("app").map(|s| s.as_str())),
        "/screenmap/apps" => {
            let (apps, sessions) = store.screenmap_apps();
            (200, json!({ "apps": apps, "sessions": sessions }))
        }
        "/snapshots" => (200, store.snapshots_json()),
        p if p.starts_with("/snapshots/") => {
            let id = pct_decode(p.trim_start_matches("/snapshots/"));
            match (id.is_empty(), store.snapshot_detail(&id)) {
                (false, Some(detail)) => (200, detail),
                _ => (404, json!({ "error": "not_found" })),
            }
        }
        "/requests" => {
            let q = ReqQuery {
                status: StatusFilter::parse(query.get("status").map(|s| s.as_str())),
                search: query.get("search").cloned(),
                host: query.get("host").cloned(),
                since_id: query.get("since_id").and_then(|v| v.parse().ok()).unwrap_or(0),
                limit: query.get("limit").and_then(|v| v.parse().ok()).unwrap_or(50),
                serial: query.get("serial").cloned().filter(|s| !s.is_empty()),
            };
            let rows = store.query_requests(&q);
            let lines: Vec<String> = rows.iter().map(crate::format::compact_line).collect();
            (200, json!({ "lines": lines, "count": rows.len() }))
        }
        p if p.starts_with("/requests/") => {
            let id = match p.trim_start_matches("/requests/").parse::<u64>() {
                Ok(i) => i,
                Err(_) => return (400, json!({ "error": "bad_id" })),
            };
            match store.request_detail(id) {
                Some(ex) => {
                    let full = query.get("body").map(|b| b == "full").unwrap_or(false);
                    (200, detail_json(&ex, full, store.limits.max_body_chars))
                }
                None => (404, json!({ "error": "not_found" })),
            }
        }
        "/console" => {
            let q = ConsoleQuery {
                min_level: query.get("level").cloned(),
                search: query.get("search").cloned(),
                limit: query.get("limit").and_then(|v| v.parse().ok()).unwrap_or(100),
            };
            (200, json!({ "lines": store.console_lines(&q) }))
        }
        "/curl" => {
            let id = query.get("id").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            match store.request_detail(id) {
                Some(ex) => (200, json!({ "curl": bh_core::to_curl(&ex) })),
                None => (404, json!({ "error": "not_found" })),
            }
        }
        _ => (404, json!({ "error": "not_found" })),
    }
}

fn screenmap_json(store: &AgentStore, app: Option<&str>) -> (u16, Value) {
    let status = store.screenmap_status(app);
    if app.is_some() && !status.live && status.map.screens.is_empty() && status.map.sessions.is_empty() {
        let (apps, _) = store.screenmap_apps();
        let known: Vec<String> = apps.into_iter().map(|a| a.app).collect();
        return (404, json!({ "error": format!("no screen map for {}; mapped apps: {}", status.map.app, if known.is_empty() { "none".to_string() } else { known.join(", ") }) }));
    }
    let dir = store.screenmap_screens_dir(&status.map.app);
    let screenshots = dir
        .as_ref()
        .map(|p| Value::String(p.to_string_lossy().into_owned()))
        .unwrap_or(Value::Null);
    let mut value = serde_json::to_value(&status.map).unwrap_or(Value::Null);
    if let (Some(dir), Some(screens)) = (dir.as_ref(), value.get_mut("screens").and_then(Value::as_array_mut)) {
        for screen in screens {
            let name = screen["name"].as_str().unwrap_or_default();
            let file = dir.join(format!("{}.png", bh_screenmap::screens::key(name)));
            screen["shot"] = if file.is_file() { Value::String(file.to_string_lossy().into_owned()) } else { Value::Null };
        }
    }
    if let Some(object) = value.as_object_mut() {
        object.insert("steps".into(), serde_json::to_value(&status.steps).unwrap_or(Value::Null));
        object.insert("screenshots".into(), screenshots);
        if let Some(warning) = &status.signal_warning {
            object.insert("warning".into(), Value::String(warning.clone()));
        }
    }
    (200, value)
}

pub fn detail_json(ex: &bh_core::types::HttpExchange, full: bool, max_chars: usize) -> Value {
    let mut v = serde_json::to_value(ex).unwrap_or(Value::Null);
    if full {
        return v;
    }
    for key in ["request", "response"] {
        let Some(body) = v.get_mut(key).and_then(|k| k.get_mut("body")) else { continue };
        let (text, size) = (
            body.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            body.get("size").and_then(Value::as_u64).unwrap_or(0),
        );
        if text.chars().count() > max_chars {
            let cut: String = text.chars().take(max_chars).collect();
            body["text"] = Value::String(format!("{cut}\n[truncated, {size} bytes total]"));
        }
    }
    v
}

fn metrics_query(query: &HashMap<String, String>) -> Result<crate::metrics::Query, String> {
    let text = |name: &str| query.get(name).filter(|v| !v.is_empty());
    let number = |name: &str| {
        text(name)
            .map(|v| v.parse::<f64>().ok().filter(|n| n.is_finite()).ok_or(format!("{name} must be a number")))
            .transpose()
    };
    let (from, to) = (number("from_ms")?, number("to_ms")?);
    let range = (from.is_some() || to.is_some()).then(|| (from.unwrap_or(0.0), to.unwrap_or(f64::MAX)));
    Ok(crate::metrics::Query {
        device: text("serial").cloned(),
        screen: text("screen").cloned(),
        range,
        last_ms: number("last_ms")?,
        series: text("series").is_some_and(|v| v == "true"),
    })
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            Some((pct_decode(k), pct_decode(v)))
        })
        .collect()
}

fn pct_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let h = (bytes[i + 1] as char).to_digit(16);
                let l = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (h, l) {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            _ => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{AgentLimits, AgentStore};
    use bh_core::types::{HttpRequest, TrafficEvent};
    use serde_json::Value;

    fn store_with_one() -> std::sync::Arc<AgentStore> {
        let s = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        s.set_target(Some("emu".into()), None);
        s.ingest_traffic(&TrafficEvent::ExchangeStarted {
            id: 7,
            request: HttpRequest {
                method: "GET".into(),
                url: "https://a.dev/x".into(),
                host: "a.dev".into(),
                path: "/x".into(),
                headers: vec![],
                body: None,
                started_at: 1.0,
                routed: None,
            },
        });
        s
    }

    async fn get(port: u16, token: &str, path: &str) -> (u16, Value) {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n");
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let text = String::from_utf8_lossy(&buf);
        let status: u16 = text.split_whitespace().nth(1).unwrap().parse().unwrap();
        let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
        (status, serde_json::from_str(body).unwrap())
    }

    #[tokio::test]
    async fn rejects_missing_token() {
        let store = store_with_one();
        let server = serve_with(store, "127.0.0.1:0", "tok", None).await.unwrap();
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", server.port)).await.unwrap();
        use tokio::io::AsyncWriteExt;
        stream.write_all(b"GET /focus HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").await.unwrap();
        let mut buf = Vec::new();
        use tokio::io::AsyncReadExt;
        stream.read_to_end(&mut buf).await.unwrap();
        let text = String::from_utf8_lossy(&buf);
        assert!(text.starts_with("HTTP/1.1 401"));
        server.shutdown().await;
    }

    #[tokio::test]
    async fn focus_ok_with_token() {
        let store = store_with_one();
        let server = serve_with(store, "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = get(server.port, "tok", "/focus").await;
        assert_eq!(status, 200);
        assert_eq!(body["target"], "emu");
        assert_eq!(body["requests"], 1);
        server.shutdown().await;
    }

    #[tokio::test]
    async fn metrics_route_reports_the_session_and_rejects_bad_ranges() {
        let store = store_with_one();
        let server = serve_with(store, "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = get(server.port, "tok", "/metrics").await;
        assert_eq!(status, 200);
        assert_eq!(body["session"]["count"], 1);
        assert_eq!(body["network"]["pending"], 1);
        assert_eq!(body["network"]["hosts"][0]["host"], "a.dev");
        assert!(body["series"].is_null());
        let (_, body) = get(server.port, "tok", "/metrics?series=true&last_ms=5000").await;
        assert_eq!(body["series"]["in_flight"].as_array().unwrap().len(), 120);
        let (status, body) = get(server.port, "tok", "/metrics?from_ms=soon").await;
        assert_eq!((status, body["error"].as_str().unwrap()), (400, "from_ms must be a number"));
        let (status, body) = get(server.port, "tok", "/metrics?screen=HOME").await;
        assert_eq!(status, 400);
        assert!(body["error"].as_str().unwrap().contains("screens seen: none"));
        server.shutdown().await;
    }

    #[tokio::test]
    async fn snapshots_routes_list_and_detail() {
        let store = store_with_one();
        store.set_snapshots(serde_json::json!([
            {"id":"s1","label":"L","createdAt":5,"totals":{"wireBytesIn":10,"count":1},"domains":[],"coverage":{"captured":1,"total":1}}
        ]));
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = get(server.port, "tok", "/snapshots").await;
        assert_eq!(status, 200);
        assert_eq!(body["snapshots"][0]["id"], "s1");
        let (status, body) = get(server.port, "tok", "/snapshots/s1").await;
        assert_eq!(status, 200);
        assert_eq!(body["label"], "L");
        store.set_snapshots(json!([{"id":"snap 2"}]));
        assert_eq!(get(server.port, "tok", "/snapshots/snap%202").await.0, 200);
        let (status, _) = get(server.port, "tok", "/snapshots/zz").await;
        assert_eq!(status, 404);
        server.shutdown().await;
    }

    fn temp_db(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-agent-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let _ = std::fs::remove_file(&path);
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE t(a INTEGER); INSERT INTO t VALUES (1); INSERT INTO t VALUES (2);",
        )
        .unwrap();
        path
    }

    async fn post(port: u16, token: &str, path: &str, body: &str) -> (u16, Value) {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let text = String::from_utf8_lossy(&buf);
        let status: u16 = text.split_whitespace().nth(1).unwrap().parse().unwrap();
        let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
        (status, serde_json::from_str(body).unwrap())
    }

    #[tokio::test]
    async fn db_pull_route_pulls_then_the_snapshot_is_queryable() {
        let path = temp_db("agent-pull.db");
        let store = store_with_one();
        let local = path.to_str().unwrap().to_string();
        store.set_db_puller(move |_, _, db| match db {
            Some(_) => Ok(json!({ "local_path": local.clone() })),
            None => Ok(json!([{ "name": "q.db" }])),
        });
        let server = serve_with(store, "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = post(server.port, "tok", "/db/pull", r#"{"serial":"emu-1","pkg":"com.app"}"#).await;
        assert_eq!(status, 200);
        assert_eq!(body[0]["name"], "q.db");
        let (status, _) = post(server.port, "tok", "/db/pull", r#"{"serial":"emu-1","pkg":"com.app","db":"q.db"}"#).await;
        assert_eq!(status, 200);
        let (status, body) = post(
            server.port,
            "tok",
            "/db/query",
            r#"{"serial":"emu-1","pkg":"com.app","db":"q.db","sql":"SELECT * FROM t"}"#,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["row_count"], 2);
    }

    #[tokio::test]
    async fn db_pull_route_reports_a_build_without_a_puller() {
        let server = serve_with(store_with_one(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = post(server.port, "tok", "/db/pull", r#"{"serial":"emu-1","pkg":"com.app"}"#).await;
        assert_eq!(status, 400);
        assert!(body["error"].as_str().unwrap().contains("not available"));
    }

    #[tokio::test]
    async fn db_query_route_runs_select_and_rejects_writes() {
        let path = temp_db("agent-query.db");
        let store = store_with_one();
        store.register_database("emu-1", "com.app", "q.db", path.to_str().unwrap());
        let server = serve_with(store, "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = post(
            server.port,
            "tok",
            "/db/query",
            r#"{"serial":"emu-1","pkg":"com.app","db":"q.db","sql":"SELECT * FROM t"}"#,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["columns"][0], "a");
        assert_eq!(body["row_count"], 2);
        let (status, body) = post(
            server.port,
            "tok",
            "/db/query",
            r#"{"serial":"emu-1","pkg":"com.app","db":"q.db","sql":"DELETE FROM t"}"#,
        )
        .await;
        assert_eq!(status, 400);
        assert!(body["error"].is_string());
        let (status, _) = post(
            server.port,
            "tok",
            "/db/query",
            r#"{"serial":"emu-1","pkg":"com.app","db":"nope.db","sql":"SELECT 1"}"#,
        )
        .await;
        assert_eq!(status, 404);
        server.shutdown().await;
    }

    #[tokio::test]
    async fn requests_detail_and_curl_routes() {
        let store = store_with_one();
        let server = serve_with(store, "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, _) = get(server.port, "tok", "/requests").await;
        assert_eq!(status, 200);
        let (status, detail) = get(server.port, "tok", "/requests/7").await;
        assert_eq!(status, 200);
        assert_eq!(detail["request"]["path"], "/x");
        let (status, _) = get(server.port, "tok", "/curl?id=7").await;
        assert_eq!(status, 200);
        let (status, body) = get(server.port, "tok", "/requests/999").await;
        assert_eq!(status, 404);
        assert_eq!(body["error"], "not_found");
        server.shutdown().await;
    }

    #[tokio::test]
    async fn shutdown_stops_accepting_connections() {
        let store = store_with_one();
        let server = serve_with(store, "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, _) = get(server.port, "tok", "/focus").await;
        assert_eq!(status, 200);
        let port = server.port;
        server.shutdown().await;
        let attempted = tokio::net::TcpStream::connect(("127.0.0.1", port)).await;
        assert!(attempted.is_err());
    }

    #[tokio::test]
    async fn authorized_connections_are_tracked() {
        let store = store_with_one();
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, _) = get(server.port, "tok", "/focus").await;
        assert_eq!(status, 200);
        let (status, _) = get(server.port, "tok", "/metrics").await;
        assert_eq!(status, 200);
        let c = store.connections();
        assert_eq!(c.total, 2);
        assert_eq!(c.active, 0);
        assert!(c.last_seen_ms.is_some());
        server.shutdown().await;
    }

    #[tokio::test]
    async fn unauthorized_probes_are_not_counted_as_agents() {
        let store = store_with_one();
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", server.port)).await.unwrap();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        stream
            .write_all(b"GET /focus HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer wrong\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let c = store.connections();
        assert_eq!(c.total, 0);
        assert_eq!(c.active, 0);
        assert!(c.last_seen_ms.is_none());
        server.shutdown().await;
    }

    #[tokio::test]
    async fn connection_counter_released_after_body_read_error() {
        let store = store_with_one();
        let handle = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        use tokio::io::AsyncWriteExt;
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", handle.port)).await.unwrap();
        let req = "POST /db/query HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer tok\r\nContent-Length: 100\r\n\r\nab";
        stream.write_all(req.as_bytes()).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        stream.set_linger(Some(std::time::Duration::ZERO)).unwrap();
        drop(stream);
        let mut active = u64::MAX;
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            active = store.connections().active as u64;
            if active == 0 {
                break;
            }
        }
        assert_eq!(store.connections().total, 1);
        assert_eq!(active, 0);
        handle.shutdown().await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn discovery_file_is_private_and_tightened_when_preexisting() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("bh-agent-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fresh = dir.join("fresh.json");
        write_discovery(fresh.clone(), 1, "tok").unwrap();
        assert_eq!(std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o600);
        let old = dir.join("old.json");
        std::fs::write(&old, "x").unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_discovery(old.clone(), 1, "tok").unwrap();
        assert_eq!(std::fs::metadata(&old).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn discovery_file_lifecycle_across_disable_and_reenable() {
        let dir = std::env::temp_dir().join(format!("bh-agent-disc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let discovery = dir.join("agent.json");
        let store = store_with_one();
        let first = serve_with(store.clone(), "127.0.0.1:0", "tok", Some(discovery.clone()))
            .await
            .unwrap();
        assert!(discovery.exists());
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&discovery).unwrap()).unwrap();
        assert_eq!(raw["port"].as_u64(), Some(first.port as u64));
        assert_eq!(raw["token"], "tok");

        first.shutdown().await;
        std::fs::remove_file(&discovery).unwrap();
        assert!(!discovery.exists());

        let second = serve_with(store, "127.0.0.1:0", "tok", Some(discovery.clone()))
            .await
            .unwrap();
        assert!(discovery.exists());
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&discovery).unwrap()).unwrap();
        assert_eq!(raw["port"].as_u64(), Some(second.port as u64));
        assert_eq!(raw["token"], "tok");
        let (status, _) = get(second.port, "tok", "/focus").await;
        assert_eq!(status, 200);
        second.shutdown().await;
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn screenmap_route_maps_the_captured_signals() {
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        store.set_focus_app(Some("com.focus.app".into()));
        store.screenmap_begin("emulator-5554", None);
        let body = r#"{"events":[{"event_type":"screen_viewed","event_properties":{"title":"HOME"},"time":1}]}"#;
        let request = |path: &str, host: &str, at: f64, body: Option<&str>| HttpRequest {
            method: "GET".into(),
            url: format!("https://{host}{path}"),
            host: host.into(),
            path: path.into(),
            headers: vec![],
            body: body.map(|b| bh_core::types::BodyCapture::from_bytes(b.as_bytes(), None, 4096)),
            started_at: at,
            routed: None,
        };
        for (id, request) in [
            request("/2/httpapi", "api2.amplitude.com", 1.0, Some(body)),
            request("/v1/items/42", "a.dev", 2.0, None),
            request("/v1/other", "b.dev", 3.0, None),
        ]
        .into_iter()
        .enumerate()
        {
            store.ingest_traffic(&TrafficEvent::ExchangeStarted { id: id as u64, request });
        }
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, map) = get(server.port, "tok", "/screenmap").await;
        assert_eq!(status, 200);
        assert_eq!(map["version"], 2);
        assert_eq!(map["app"], "com.focus.app");
        assert!(map["generatedAt"].as_u64().unwrap() > 0);
        assert_eq!(map["screens"][0]["name"], "HOME");
        assert!(map["screens"][0].get("calls").is_none());

        store.set_screenmap_options(|| bh_screenmap::Options {
            app: "com.configured".into(),
            hosts: vec!["a.dev".into()],
            ..Default::default()
        });
        let (_, map) = get(server.port, "tok", "/screenmap").await;
        assert_eq!(map["app"], "com.configured");
        assert_eq!(map["screens"][0]["name"], "HOME");
        server.shutdown().await;
    }

    fn stored_map(app: &str, started: u64) -> bh_screenmap::ScreenMap {
        serde_json::from_value(json!({
            "version": 2,
            "app": app,
            "generatedAt": started,
            "screens": [
                { "name": "HOME", "navigator": null, "visits": 1, "firstSeen": 10, "lastSeen": 10,
                  "elements": [{ "id": "btn_next", "kind": "testId", "taps": 1, "bounds": null }] },
                { "name": "DETAIL", "navigator": null, "visits": 1, "firstSeen": 20, "lastSeen": 20, "elements": [] }
            ],
            "transitions": [
                { "from": "HOME", "to": "DETAIL", "count": 1, "declared": false,
                  "via": [{ "element": "btn_next", "count": 1 }] }
            ],
            "sessions": [
                { "id": started, "startedAt": started, "endedAt": started + 5, "device": "emu",
                  "newScreens": 2, "newTaps": 1 }
            ]
        }))
        .unwrap()
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("bh-agent-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("maps")).unwrap();
        root
    }

    #[tokio::test]
    async fn screenmap_route_serves_a_stored_app_with_steps_and_screenshots() {
        let root = scratch("sm-app");
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        store.set_screenmap_dir(root.join("maps"));
        bh_screenmap::persist::store(&root.join("maps"), &stored_map("com.stored.app", 100)).unwrap();
        bh_screenmap::persist::store(&root.join("maps"), &stored_map("com.other", 200)).unwrap();
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, map) = get(server.port, "tok", "/screenmap?app=com.stored.app").await;
        assert_eq!(status, 200);
        assert_eq!(map["version"], 2);
        assert_eq!(map["app"], "com.stored.app");
        assert_eq!(map["screens"][0]["name"], "HOME");
        assert_eq!(map["steps"]["DETAIL"][1], "tap btn_next");
        let expected = root.join("screens").join(bh_screenmap::screens::key("com.stored.app"));
        assert_eq!(map["screenshots"], expected.to_string_lossy().as_ref());
        std::fs::create_dir_all(&expected).unwrap();
        let home = expected.join(format!("{}.png", bh_screenmap::screens::key("HOME")));
        std::fs::write(&home, b"png").unwrap();
        let (_, map) = get(server.port, "tok", "/screenmap?app=com.stored.app").await;
        assert_eq!(map["screens"][0]["shot"], home.to_string_lossy().as_ref());
        assert!(map["screens"][1]["shot"].is_null());
        let (_, newest) = get(server.port, "tok", "/screenmap").await;
        assert_eq!(newest["app"], "com.other");
        let (_, encoded) = get(server.port, "tok", "/screenmap?app=com%2Estored%2Eapp").await;
        assert_eq!(encoded["app"], "com.stored.app");
        server.shutdown().await;
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn screenmap_route_unknown_app_is_not_found_and_names_the_mapped_apps() {
        let root = scratch("sm-unknown");
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        store.set_screenmap_dir(root.join("maps"));
        bh_screenmap::persist::store(&root.join("maps"), &stored_map("com.stored.app", 100)).unwrap();
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = get(server.port, "tok", "/screenmap?app=com.nope").await;
        assert_eq!(status, 404);
        assert_eq!(body["error"], "no screen map for com.nope; mapped apps: com.stored.app");
        server.shutdown().await;
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn uitree_route_lists_nodes_of_the_target_and_reports_reader_errors() {
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = get(server.port, "tok", "/uitree").await;
        assert_eq!(status, 400);
        assert_eq!(body["error"], "no target selected in Beholder: pass serial");
        let (status, body) = get(server.port, "tok", "/uitree?serial=emu").await;
        assert_eq!(status, 400);
        assert_eq!(body["error"], "the UI tree is not available in this build");
        store.set_target(Some("emu".into()), None);
        store.set_ui_tree_reader(|serial, screenshot| {
            if serial != "emu" {
                return Err(format!("adb: device '{serial}' not found"));
            }
            let node = bh_screenmap::tree::UiNode {
                class: "android.widget.Button".into(),
                resource_id: "btn_go".into(),
                package: "com.app".into(),
                bounds: [0, 0, 100, 100],
                enabled: true,
                clickable: true,
                ..Default::default()
            };
            Ok((vec![node], screenshot.then(|| "/tmp/emu.png".to_string())))
        });
        let (status, body) = get(server.port, "tok", "/uitree").await;
        assert_eq!(status, 200);
        assert_eq!(body["serial"], "emu");
        assert_eq!(body["packages"], json!(["com.app"]));
        assert_eq!(body["nodes"], json!(["Button id=btn_go @(0.500,0.500) clickable"]));
        assert!(body.get("screenshot").is_none());
        let (_, body) = get(server.port, "tok", "/uitree?screenshot=true").await;
        assert_eq!(body["screenshot"], "/tmp/emu.png");
        let (status, body) = get(server.port, "tok", "/uitree?serial=other").await;
        assert_eq!(status, 400);
        assert_eq!(body["error"], "adb: device 'other' not found");
        server.shutdown().await;
    }

    #[tokio::test]
    async fn tool_endpoints_enforce_auth_and_module_grants() {
        let store = store_with_one();
        store.bridge.connect(Vec::new, |_,_| panic!("not authorized"));
        let server = serve_with(store, "127.0.0.1:0", "tok", None).await.unwrap();
        let path = "/tools/beholder_capabilities";
        assert_eq!(post(server.port,"wrong",path,"{}").await.0,401);
        let (status, result) = post(server.port,"tok",path,"{}").await;
        assert_eq!(status,200);
        assert_eq!(result["blocked"]["beholder_capture_stop"],"capture");
        assert_eq!(post(server.port,"tok","/tools/beholder_capture_stop",r#"{"serial":"emu"}"#).await.0,403);
        assert_eq!(post(server.port,"tok","/tools/beholder_devices","not-json").await.0,400);
        server.shutdown().await;
    }

    #[tokio::test]
    async fn stopping_multiple_runs_requires_an_explicit_all_flag() {
        let store = store_with_one();
        store.set_lab_runner(|| true, |_| Ok(()));
        for serial in ["a", "b"] {
            store.try_start_lab_run(Some(serial), json!({})).unwrap();
        }
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        for args in [json!({}), json!({"all":false}), json!({"serial":null}), json!({"serial":123}), json!({"serial":""}), json!({"serial":"  "}), json!({"serial":"a","all":true}), json!({"device":"a"})] {
            let (status, _) = post(server.port, "tok", "/lab/stop", &args.to_string()).await;
            assert_eq!(status, 400, "{args}");
            assert!(!store.lab_run_stopped("a") && !store.lab_run_stopped("b"));
        }
        assert_eq!(post(server.port, "tok", "/lab/stop", r#"{"serial":"a"}"#).await.0, 200);
        assert!(store.lab_run_stopped("a") && !store.lab_run_stopped("b"));
        assert_eq!(post(server.port, "tok", "/lab/stop", r#"{"all":true}"#).await.0, 200);
        assert!(store.lab_run_stopped("b"));
        server.shutdown().await;
    }

    #[tokio::test]
    async fn agents_control_lab_runs_only_when_the_config_allows_it() {
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, _) = post(server.port, "tok", "/lab/run", "{}").await;
        assert_eq!(status, 403);
        let allowed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (gate, log) = (allowed.clone(), seen.clone());
        store.set_lab_runner(
            move || gate.load(std::sync::atomic::Ordering::SeqCst),
            move |request| {
                log.lock().unwrap().push(request.clone());
                if request["environment"].is_null() { Err("pass the environment".into()) } else { Ok(()) }
            },
        );
        for path in ["/lab/run", "/lab/stop"] {
            let (status, body) = post(server.port, "tok", path, r#"{"environment":"e"}"#).await;
            assert_eq!(status, 403);
            assert!(body["error"].as_str().unwrap().contains("lab_runs = true"));
        }
        assert!(seen.lock().unwrap().is_empty());
        allowed.store(true, std::sync::atomic::Ordering::SeqCst);
        let (status, body) = post(server.port, "tok", "/lab/run", r#"{"environment":"e"}"#).await;
        assert_eq!((status, &body["ok"]), (200, &json!(true)));
        assert_eq!(seen.lock().unwrap().as_slice(), [json!({ "environment": "e" })]);
        let (status, body) = post(server.port, "tok", "/lab/run", "{}").await;
        assert_eq!((status, &body["error"]), (400, &json!("pass the environment")));
        let (status, _) = post(server.port, "tok", "/lab/run", "not json").await;
        assert_eq!(status, 400);
        server.shutdown().await;
    }

    #[tokio::test]
    async fn lab_route_summarizes_runs_and_serves_one_run_in_full() {
        let root = scratch("lab");
        let run_dir = root.join("runs").join("add").join("one");
        std::fs::create_dir_all(root.join("matrices")).unwrap();
        std::fs::create_dir_all(&run_dir).unwrap();
        std::fs::write(root.join("matrices/add.toml"), "test = \"t.yaml\"\n[[rows]]\nname = \"one\"\nvars = { p = \"1\" }\n").unwrap();
        std::fs::write(
            run_dir.join("run.json"),
            r#"{"ok":false,"failed":1,"steps":[{"index":0,"kind":"tap","status":"fail","reason":"gone"},{"index":1,"kind":"tap","status":"skip"}]}"#,
        )
        .unwrap();
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        let dir = root.clone();
        store.set_lab_dir(move || Some(dir.clone()));
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, lab) = get(server.port, "tok", "/lab").await;
        assert_eq!(status, 200);
        let last = &lab["matrices"][0]["rows"][0]["last"];
        assert_eq!(last["failed"], 1);
        assert!(last.get("steps").is_none());
        assert_eq!(last["failures"][0]["reason"], "gone");
        let (status, detail) = get(server.port, "tok", "/lab?matrix=add&row=one").await;
        assert_eq!(status, 200);
        assert_eq!(detail["last"]["steps"].as_array().unwrap().len(), 2);
        let (status, body) = get(server.port, "tok", "/lab?row=nope").await;
        assert_eq!(status, 404);
        assert_eq!(body["error"], "no row nope in the lab");
        server.shutdown().await;
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test]
    async fn screenmap_route_screenshots_is_null_without_a_dir() {
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        store.set_focus_app(Some("com.focus.app".into()));
        store.screenmap_begin("emulator-5554", None);
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, map) = get(server.port, "tok", "/screenmap").await;
        assert_eq!(status, 200);
        assert_eq!(map["app"], "com.focus.app");
        assert!(map["steps"].is_object());
        assert!(map["screenshots"].is_null());
        server.shutdown().await;
    }

    #[tokio::test]
    async fn screenmap_apps_route_lists_apps_and_sessions() {
        let root = scratch("sm-apps");
        let store = std::sync::Arc::new(AgentStore::new(AgentLimits::default()));
        store.set_screenmap_dir(root.join("maps"));
        let mut older = stored_map("com.older", 100);
        older.screens.iter_mut().for_each(|s| s.last_seen = 50);
        let mut newer = stored_map("com.newer", 300);
        newer.screens.iter_mut().for_each(|s| s.last_seen = 400);
        bh_screenmap::persist::store(&root.join("maps"), &older).unwrap();
        bh_screenmap::persist::store(&root.join("maps"), &newer).unwrap();
        let server = serve_with(store.clone(), "127.0.0.1:0", "tok", None).await.unwrap();
        let (status, body) = get(server.port, "tok", "/screenmap/apps").await;
        assert_eq!(status, 200);
        assert_eq!(body["apps"][0]["app"], "com.newer");
        assert_eq!(body["apps"][1]["app"], "com.older");
        assert_eq!(body["apps"][0]["screens"], 2);
        assert_eq!(body["apps"][0]["live"], false);
        assert_eq!(body["sessions"][0]["app"], "com.newer");
        assert_eq!(body["sessions"][0]["startedAt"], 300);
        assert_eq!(body["sessions"][1]["app"], "com.older");
        server.shutdown().await;
        std::fs::remove_dir_all(&root).ok();
    }
}
