use bh_core::Route;
use bh_proxy::SharedRoutes;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;

const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);

static HEALTH_CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();

#[derive(Debug, Clone)]
pub struct LoadedFile {
    pub path: String,
    pub name: String,
    pub error: Option<String>,
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, Default)]
pub struct RouteCatalog {
    pub sources: Vec<String>,
    pub files: Vec<LoadedFile>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RouteStatus {
    pub key: String,
    pub id: String,
    pub path_prefix: String,
    pub host: Option<String>,
    pub target: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RouteFileStatus {
    pub path: String,
    pub name: String,
    pub error: Option<String>,
    pub routes: Vec<RouteStatus>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    Up,
    Down,
}

pub async fn refresh(
    table: &SharedRoutes,
    catalog: &mut Option<RouteCatalog>,
    paths: &[String],
    force: bool,
) {
    if !force && catalog.as_ref().is_some_and(|c| c.sources == paths) {
        return;
    }
    let mut files: Vec<LoadedFile> = Vec::new();
    for path in paths {
        if files.iter().all(|f| &f.path != path) {
            files.push(load_file(path).await);
        }
    }
    table.write().unwrap_or_else(|e| e.into_inner()).routes =
        files.iter().flat_map(|f| f.routes.clone()).collect();
    *catalog = Some(RouteCatalog {
        sources: paths.to_vec(),
        files,
    });
}

pub async fn load_file(path: &str) -> LoadedFile {
    let parsed = match tokio::fs::read_to_string(path).await {
        Ok(text) => bh_core::parse_route_file(&text).map_err(|e| e.to_string()),
        Err(e) => Err(format!("cannot read route file: {e}")),
    };
    match parsed {
        Ok(file) => LoadedFile {
            path: path.to_string(),
            name: file.name,
            error: None,
            routes: file
                .routes
                .into_iter()
                .map(|mut route| {
                    route.key = format!("{path}::{}", route.id);
                    route
                })
                .collect(),
        },
        Err(error) => LoadedFile {
            path: path.to_string(),
            name: std::path::Path::new(path)
                .file_name()
                .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned()),
            error: Some(error),
            routes: Vec::new(),
        },
    }
}

pub fn snapshot(table: &SharedRoutes, catalog: &Option<RouteCatalog>) -> Vec<RouteFileStatus> {
    let active = table.read().unwrap_or_else(|e| e.into_inner());
    catalog
        .iter()
        .flat_map(|c| &c.files)
        .map(|file| RouteFileStatus {
            path: file.path.clone(),
            name: file.name.clone(),
            error: file.error.clone(),
            routes: file
                .routes
                .iter()
                .map(|route| RouteStatus {
                    key: route.key.clone(),
                    id: route.id.clone(),
                    path_prefix: route.matcher.path_prefix.clone(),
                    host: route.matcher.host.clone(),
                    target: route.target.clone(),
                    enabled: active.enabled.contains(&route.key),
                })
                .collect(),
        })
        .collect()
}

pub fn set_enabled(table: &SharedRoutes, key: String, enabled: bool) {
    let mut active = table.write().unwrap_or_else(|e| e.into_inner());
    if enabled {
        active.enabled.insert(key);
    } else {
        active.enabled.remove(&key);
    }
}

pub fn set_all_enabled(table: &SharedRoutes, enabled: bool) {
    let mut active = table.write().unwrap_or_else(|e| e.into_inner());
    active.enabled = if enabled {
        active.routes.iter().map(|r| r.key.clone()).collect()
    } else {
        Default::default()
    };
}

pub async fn apply(
    table: &SharedRoutes,
    catalog: &mut Option<RouteCatalog>,
    paths: &[String],
    reset: &[String],
) {
    let prefixes: Vec<String> = reset.iter().map(|path| format!("{path}::")).collect();
    table
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .enabled
        .retain(|key| !prefixes.iter().any(|prefix| key.starts_with(prefix)));
    refresh(table, catalog, paths, true).await;
}

pub async fn health(table: &SharedRoutes) -> BTreeMap<String, Health> {
    let routes = table
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .routes
        .clone();
    probe_all(&routes).await
}

pub async fn probe_all(routes: &[Route]) -> BTreeMap<String, Health> {
    probe_routes(routes, false).await
}

pub async fn probe_required(routes: &[Route]) -> BTreeMap<String, Health> {
    probe_routes(routes, true).await
}

async fn probe_routes(routes: &[Route], require_success: bool) -> BTreeMap<String, Health> {
    let mut probes = tokio::task::JoinSet::new();
    for route in routes.iter().cloned() {
        probes.spawn(async move { (route.key.clone(), probe_status(&route, require_success).await) });
    }
    let mut report = BTreeMap::new();
    while let Some(done) = probes.join_next().await {
        if let Ok((key, health)) = done {
            report.insert(key, health);
        }
    }
    report
}

fn health_url(route: &Route) -> String {
    let path = match route.health.as_deref() {
        Some(path) if path.starts_with('/') => path.to_string(),
        Some(path) => format!("/{path}"),
        None => "/".to_string(),
    };
    format!("{}{path}", route.target.trim_end_matches('/'))
}

fn health_client() -> Option<&'static reqwest::Client> {
    HEALTH_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(HEALTH_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .pool_max_idle_per_host(0)
                .build()
                .ok()
        })
        .as_ref()
}

pub async fn connectivity_probe(routes: &[Route], service: &str) -> Result<String, String> {
    const PATH: &str = "/.well-known/beholder-lab/generate_204";
    let route = routes.iter().find(|r| r.id == service).ok_or("Missing connectivity service")?;
    let (_, port) = bh_core::parse_target(&route.target).ok_or("Expected a loopback connectivity service")?;
    let prefix = route.matcher.path_prefix.trim_end_matches('/');
    if !route.matcher.path_prefix.starts_with('/') || !prefix.split('/').skip(1).all(|part| {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    }) {
        return Err("Invalid connectivity route prefix".into());
    }
    let path = format!("{prefix}{PATH}");
    let keys = routes.iter().map(|r| r.key.clone()).collect();
    let resolved = bh_core::routes::resolve(routes, &keys, "10.0.2.2", &path);
    if !resolved.is_some_and(|r| r.route_id == service && r.path_and_query == PATH) {
        return Err("The connectivity probe must resolve to the selected local service".into());
    }
    let client = health_client().ok_or("Cannot start the local connectivity check")?;
    let response = client.get(format!("http://127.0.0.1:{port}{PATH}")).send().await
        .map_err(|_| format!("Cannot reach the local connectivity probe on {service}"))?;
    if response.status() != reqwest::StatusCode::NO_CONTENT {
        return Err(format!("Expected HTTP 204 from {service} for simulated connectivity, got {}", response.status()));
    }
    Ok(format!("http://10.0.2.2:{port}{path}"))
}

async fn probe_status(route: &Route, require_success: bool) -> Health {
    if bh_core::parse_target(&route.target).is_none() {
        return Health::Down;
    }
    let Some(client) = health_client() else {
        return Health::Down;
    };
    match client.get(health_url(route)).send().await {
        Ok(response) if !require_success || response.status().is_success()
            || (route.health.is_none() && response.status() == reqwest::StatusCode::NOT_FOUND) => Health::Up,
        _ => Health::Down,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-routes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &std::path::Path, name: &str, content: &str) -> String {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path.display().to_string()
    }

    fn file(name: &str, routes: &[(&str, u16)]) -> String {
        let routes: Vec<_> = routes
            .iter()
            .map(|(id, port)| {
                serde_json::json!({
                    "id": id,
                    "match": { "pathPrefix": format!("/v1/{id}") },
                    "target": format!("http://127.0.0.1:{port}")
                })
            })
            .collect();
        serde_json::json!({ "version": 1, "name": name, "routes": routes }).to_string()
    }

    fn enabled(table: &SharedRoutes) -> Vec<String> {
        let mut keys: Vec<_> = table.read().unwrap().enabled.iter().cloned().collect();
        keys.sort();
        keys
    }

    #[tokio::test]
    async fn loads_files_with_every_route_disabled_and_keyed_by_path() {
        let dir = scratch("load");
        let a = write(&dir, "a.json", &file("local stack", &[("orders", 4000)]));
        let b = write(&dir, "b.json", &file("second stack", &[("orders", 4001)]));
        let table = SharedRoutes::default();
        let mut catalog = None;
        refresh(&table, &mut catalog, &[a.clone(), b.clone()], true).await;

        let files = snapshot(&table, &catalog);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, a);
        assert_eq!(files[0].name, "local stack");
        assert_eq!(files[0].error, None);
        assert_eq!(
            files[0].routes,
            vec![RouteStatus {
                key: format!("{a}::orders"),
                id: "orders".into(),
                path_prefix: "/v1/orders".into(),
                host: None,
                target: "http://127.0.0.1:4000".into(),
                enabled: false,
            }]
        );
        assert_eq!(files[1].routes[0].key, format!("{b}::orders"));
        assert_eq!(table.read().unwrap().routes.len(), 2);
        assert!(enabled(&table).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn broken_files_are_listed_with_their_error_and_contribute_nothing() {
        let dir = scratch("broken");
        let good = write(&dir, "good.json", &file("local stack", &[("orders", 4000)]));
        let bad = write(&dir, "bad.json", "{ nope");
        let future = write(&dir, "future.json", r#"{"version":2}"#);
        let missing = dir.join("missing.json").display().to_string();
        let table = SharedRoutes::default();
        let mut catalog = None;
        let paths = [bad, future, missing, good];
        refresh(&table, &mut catalog, &paths, true).await;

        let files = snapshot(&table, &catalog);
        assert_eq!(files.len(), 4);
        assert_eq!(files[0].name, "bad.json");
        assert!(files[0]
            .error
            .as_ref()
            .unwrap()
            .starts_with("invalid route file"));
        assert_eq!(
            files[1].error.as_deref(),
            Some("unsupported route file version 2 (supported: 1)")
        );
        assert!(files[2]
            .error
            .as_ref()
            .unwrap()
            .starts_with("cannot read route file"));
        assert!(files[..3].iter().all(|f| f.routes.is_empty()));
        assert_eq!(files[3].routes.len(), 1);
        assert_eq!(table.read().unwrap().routes.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn rereads_only_when_forced_or_when_the_file_list_changes() {
        let dir = scratch("refresh");
        let a = write(&dir, "a.json", &file("first", &[("orders", 4000)]));
        let table = SharedRoutes::default();
        let mut catalog = None;
        refresh(&table, &mut catalog, std::slice::from_ref(&a), false).await;
        assert_eq!(snapshot(&table, &catalog)[0].name, "first");

        write(&dir, "a.json", &file("second", &[("orders", 4000)]));
        refresh(&table, &mut catalog, std::slice::from_ref(&a), false).await;
        assert_eq!(snapshot(&table, &catalog)[0].name, "first");
        refresh(&table, &mut catalog, std::slice::from_ref(&a), true).await;
        assert_eq!(snapshot(&table, &catalog)[0].name, "second");

        refresh(&table, &mut catalog, &[], false).await;
        assert!(snapshot(&table, &catalog).is_empty());
        assert!(table.read().unwrap().routes.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn repeated_paths_load_once() {
        let dir = scratch("repeat");
        let a = write(&dir, "a.json", &file("first", &[("orders", 4000)]));
        let table = SharedRoutes::default();
        let mut catalog = None;
        refresh(&table, &mut catalog, &[a.clone(), a], false).await;
        assert_eq!(snapshot(&table, &catalog).len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn toggles_survive_a_reload() {
        let dir = scratch("toggle");
        let a = write(
            &dir,
            "a.json",
            &file("s", &[("orders", 4000), ("catalog", 4001)]),
        );
        let table = SharedRoutes::default();
        let mut catalog = None;
        set_enabled(&table, format!("{a}::orders"), true);
        refresh(&table, &mut catalog, std::slice::from_ref(&a), true).await;
        let flags = |catalog: &Option<RouteCatalog>, table: &SharedRoutes| -> Vec<bool> {
            snapshot(table, catalog)[0]
                .routes
                .iter()
                .map(|r| r.enabled)
                .collect()
        };
        assert_eq!(flags(&catalog, &table), [true, false]);

        set_all_enabled(&table, true);
        assert_eq!(flags(&catalog, &table), [true, true]);
        set_enabled(&table, format!("{a}::orders"), false);
        assert_eq!(flags(&catalog, &table), [false, true]);
        refresh(&table, &mut catalog, std::slice::from_ref(&a), true).await;
        assert_eq!(flags(&catalog, &table), [false, true]);
        set_all_enabled(&table, false);
        assert!(enabled(&table).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    async fn answering(status: &'static str) -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0u8; 2048];
                let n = stream.read(&mut buffer).await.unwrap_or(0);
                seen.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buffer[..n]).into_owned());
                let response =
                    format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        (port, requests)
    }

    async fn hung() -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                open.push(stream);
            }
        });
        port
    }

    async fn closing() -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0u8; 2048];
                let _ = stream.read(&mut buffer).await;
                drop(stream);
            }
        });
        port
    }

    fn closed_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[tokio::test]
    async fn connectivity_requires_a_local_204_and_an_exact_forwarded_path() {
        let (port, seen) = answering("204 No Content").await;
        let mut config = route("config", &format!("http://127.0.0.1:{port}"), None);
        config.matcher.path_prefix = "/v1/config".into();
        let url = connectivity_probe(&[config.clone()], "config").await.unwrap();
        assert_eq!(url, format!("http://10.0.2.2:{port}/v1/config/.well-known/beholder-lab/generate_204"));
        assert!(seen.lock().unwrap()[0].starts_with("GET /.well-known/beholder-lab/generate_204 HTTP/"));
        for prefix in ["/v1/config?x", "/v1/../config", "/v1/config;echo"] {
            config.matcher.path_prefix = prefix.into();
            assert!(connectivity_probe(&[config.clone()], "config").await.is_err());
        }
        config.matcher.path_prefix = "/v1/config".into();
        config.strip_prefix = false;
        assert!(connectivity_probe(&[config.clone()], "config").await.is_err());
        config.strip_prefix = true;
        config.target = "http://example.invalid:80".into();
        assert!(connectivity_probe(&[config.clone()], "config").await.is_err());
        assert_eq!(seen.lock().unwrap().len(), 1);
        for status in ["200 OK", "302 Found", "409 Conflict"] {
            let (port, _) = answering(status).await;
            config.target = format!("http://127.0.0.1:{port}");
            assert!(connectivity_probe(&[config.clone()], "config").await.is_err());
        }
    }

    #[tokio::test]
    async fn required_services_need_success_not_just_an_http_response() {
        let mut services = Vec::new();
        for (key, status) in [("cart", "200 OK"), ("offline", "503 Unavailable"), ("missing", "404 Not Found")] {
            let (port, _) = answering(status).await;
            services.push(route(key, &format!("http://127.0.0.1:{port}"), Some("/health")));
        }
        let (port, _) = answering("404 Not Found").await;
        services.push(route("no-endpoint", &format!("http://127.0.0.1:{port}"), None));
        let report = probe_required(&services).await;
        assert_eq!(report["no-endpoint"], Health::Up);
        assert_eq!(report["cart"], Health::Up);
        assert_eq!(report["offline"], Health::Down);
        assert_eq!(report["missing"], Health::Down);
    }

    #[tokio::test]
    async fn health_reports_whether_each_target_answers_http() {
        let dir = scratch("health");
        let (ok, _) = answering("200 OK").await;
        let (failing, _) = answering("500 Internal Server Error").await;
        let (missing, _) = answering("404 Not Found").await;
        let a = write(
            &dir,
            "a.json",
            &file(
                "s",
                &[
                    ("orders", ok),
                    ("catalog", closed_port()),
                    ("billing", failing),
                    ("users", missing),
                    ("closing", closing().await),
                ],
            ),
        );
        let table = SharedRoutes::default();
        let mut catalog = None;
        refresh(&table, &mut catalog, std::slice::from_ref(&a), true).await;

        let report = health(&table).await;
        assert_eq!(report.get(&format!("{a}::orders")), Some(&Health::Up));
        assert_eq!(report.get(&format!("{a}::catalog")), Some(&Health::Down));
        assert_eq!(report.get(&format!("{a}::billing")), Some(&Health::Up));
        assert_eq!(report.get(&format!("{a}::users")), Some(&Health::Up));
        assert_eq!(report.get(&format!("{a}::closing")), Some(&Health::Down));
        assert_eq!(serde_json::to_string(&Health::Up).unwrap(), r#""up""#);
        assert_eq!(serde_json::to_string(&Health::Down).unwrap(), r#""down""#);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_target_that_accepts_but_never_answers_is_down_within_the_timeout() {
        let port = hung().await;
        let route = route("orders", &format!("http://127.0.0.1:{port}"), None);
        let started = Instant::now();
        let report = probe_all(std::slice::from_ref(&route)).await;
        assert_eq!(report.get("orders"), Some(&Health::Down));
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(1900), "{elapsed:?}");
        assert!(elapsed < Duration::from_secs(4), "{elapsed:?}");
    }

    #[tokio::test]
    async fn probes_the_health_path_or_the_root() {
        let (port, requests) = answering("200 OK").await;
        let target = format!("http://127.0.0.1:{port}");
        let routes = [
            route("with", &target, Some("/health")),
            route("without", &target, None),
        ];
        let report = probe_all(&routes).await;
        assert_eq!(report.get("with"), Some(&Health::Up));
        assert_eq!(report.get("without"), Some(&Health::Up));
        let mut lines: Vec<String> = requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.lines().next().unwrap_or_default().to_string())
            .collect();
        lines.sort();
        assert_eq!(lines, ["GET / HTTP/1.1", "GET /health HTTP/1.1"]);
    }

    #[tokio::test]
    async fn probes_run_in_parallel() {
        let routes: Vec<Route> = hung_routes(4).await;
        let started = Instant::now();
        let report = probe_all(&routes).await;
        assert!(report.values().all(|h| *h == Health::Down));
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{:?}",
            started.elapsed()
        );
    }

    async fn hung_routes(count: usize) -> Vec<Route> {
        let mut routes = Vec::new();
        for i in 0..count {
            let port = hung().await;
            routes.push(route(
                &format!("r{i}"),
                &format!("http://127.0.0.1:{port}"),
                None,
            ));
        }
        routes
    }

    fn route(key: &str, target: &str, health: Option<&str>) -> Route {
        Route {
            key: key.into(),
            id: key.into(),
            matcher: bh_core::RouteMatch {
                path_prefix: "/".into(),
                host: None,
            },
            target: target.into(),
            strip_prefix: true,
            health: health.map(Into::into),
        }
    }

    #[tokio::test]
    async fn applying_a_new_file_list_disables_the_routes_of_reset_files() {
        let dir = scratch("apply");
        let a = write(&dir, "a.json", &file("a", &[("orders", 4000)]));
        let b = write(&dir, "b.json", &file("b", &[("orders", 4001)]));
        let c = write(&dir, "c.json", &file("c", &[("orders", 4002)]));
        let table = SharedRoutes::default();
        let mut catalog = None;
        refresh(&table, &mut catalog, &[a.clone(), b.clone()], true).await;
        set_enabled(&table, format!("{a}::orders"), true);
        set_enabled(&table, format!("{b}::orders"), true);
        set_enabled(&table, format!("{c}::orders"), true);

        let paths = [a.clone(), c.clone()];
        apply(&table, &mut catalog, &paths, &[b, c]).await;

        assert_eq!(enabled(&table), [format!("{a}::orders")]);
        let files = snapshot(&table, &catalog);
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].name, "c");
        assert_eq!(table.read().unwrap().routes.len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }
}
