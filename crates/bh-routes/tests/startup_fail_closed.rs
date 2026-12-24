use bh_core::share::ShareLink;
use bh_core::{RecordingSink, TrafficEvent};
use bh_proxy::{MetroBypass, SharedRoutes};
use bh_routes::share::{Identity, ShareManager};
use bh_routes::share_cache;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn manifest() -> String {
    serde_json::json!({
        "protocol": 2,
        "kind": "beholder-share",
        "reach": "lan",
        "shareId": "b3f1c2d4e5f60718",
        "name": "qa-bug-4412",
        "revision": 3,
        "expiresAt": "2099-01-01T00:00:00Z",
        "gateways": [{
            "country": "mx",
            "basePath": "/mx",
            "routes": [
                { "id": "carrito", "pathPrefix": "/v1/micro-carrito" },
                { "id": "storage", "pathPrefix": "/v1/storage" }
            ]
        }]
    })
    .to_string()
}

struct Listener {
    port: u16,
    connections: Arc<Mutex<usize>>,
}

async fn real_destination() -> Listener {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let connections = Arc::new(Mutex::new(0usize));
    let count = connections.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            *count.lock().unwrap() += 1;
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let _ = socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nreal")
                .await;
        }
    });
    Listener { port, connections }
}

fn closed_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn proxy_through(table: SharedRoutes) -> (bh_proxy::ProxyHandle, reqwest::Client, Arc<RecordingSink>) {
    let ca = bh_ca::generate_ca().unwrap();
    let sink = Arc::new(RecordingSink::default());
    let handle = bh_proxy::start_mitm(
        0,
        &ca,
        2_000_000,
        sink.clone(),
        MetroBypass {
            port: 8081,
            enabled: false,
        },
        Vec::new(),
        table,
    )
    .await
    .unwrap();
    let cert = reqwest::Certificate::from_pem(ca.cert_pem.as_bytes()).unwrap();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
        .add_root_certificate(cert)
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();
    (handle, client, sink)
}

fn seed_cache(dir: &std::path::Path, endpoint: &bh_core::share::ShareEndpoint) {
    let manifest = bh_core::share::parse_manifest(manifest().as_bytes()).unwrap();
    share_cache::store(
        dir,
        endpoint,
        &bh_core::share::Held {
            manifest,
            offset_ms: 0,
        },
        0,
    );
}

const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

async fn start_app(dir: &std::path::Path, with_cache: bool) -> (ShareManager, SharedRoutes) {
    start_app_on(dir, with_cache, closed_port()).await
}

async fn start_app_on(
    dir: &std::path::Path,
    with_cache: bool,
    gateway: u16,
) -> (ShareManager, SharedRoutes) {
    let link = ShareLink::lan("127.0.0.1".parse().unwrap(), gateway, TOKEN);
    if with_cache {
        seed_cache(dir, &link.endpoint());
    }
    let table = SharedRoutes::default();
    let manager = ShareManager::new(table.clone());
    manager.set_identity(Identity {
        id: "6f1c2c1e-0000-4000-8000-000000000001".into(),
        name: "Test-Machine".into(),
        device_name: "Test Machine".into(),
        device_key: Some(KEY.into()),
    });
    manager.set_cache_dir(dir.to_path_buf());
    let config = bh_config::ShareConfig {
        link: format!("http://10.0.0.1:{gateway}/{TOKEN}"),
        country: Some("mx".into()),
        enabled: true,
        device_key: Some(KEY.into()),
    };
    manager.configure_parsed(&config, Ok(link)).await;
    (manager, table)
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bh-startup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn a_cached_share_with_an_unreachable_gateway_never_sends_its_prefixes_to_the_real_destination() {
    let dir = scratch("cached");
    let real = real_destination().await;
    let (_manager, table) = start_app(&dir, true).await;
    let (handle, client, sink) = proxy_through(table).await;

    for path in ["/v1/micro-carrito/api/cart", "/v1/storage/blob"] {
        let resp = client
            .get(format!("http://127.0.0.1:{}{path}", real.port))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 502, "{path}");
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(*real.connections.lock().unwrap(), 0);
    let failed = sink
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, TrafficEvent::ExchangeFailed { .. }))
        .count();
    assert_eq!(failed, 2);
    handle.stop().await;
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn without_a_cache_there_is_nothing_to_protect_and_other_paths_reach_the_destination() {
    let dir = scratch("uncached");
    let real = real_destination().await;
    let (_manager, table) = start_app(&dir, false).await;
    let (handle, client, _sink) = proxy_through(table).await;
    let resp = client
        .get(format!("http://127.0.0.1:{}/v1/other", real.port))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(*real.connections.lock().unwrap(), 1);
    handle.stop().await;
    std::fs::remove_dir_all(&dir).ok();
}

struct Gateway {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
}

#[derive(Clone, Copy)]
enum Join {
    Approved,
    Denied,
    Unknown,
}

async fn gateway(join: Join) -> Gateway {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let line = request.lines().next().unwrap_or_default().to_string();
                log.lock().unwrap().push(request);
                let (status, body) = if line.contains("/.well-known/beholder-share/join") {
                    match join {
                        Join::Approved => ("200 OK", r#"{"status":"approved"}"#.to_string()),
                        Join::Denied => ("403 Forbidden", r#"{"error":"denied"}"#.to_string()),
                        Join::Unknown => ("404 Not Found", r#"{"error":"unknown_device"}"#.to_string()),
                    }
                } else if line.contains("/.well-known/beholder-share") {
                    ("200 OK", manifest())
                } else {
                    ("200 OK", "shared".to_string())
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\nbeholder-share: b3f1c2d4e5f60718\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    Gateway { port, requests }
}

#[tokio::test]
async fn a_removed_device_keeps_blocking_the_cached_prefixes_after_a_restart() {
    for join in [Join::Denied, Join::Unknown] {
        let dir = scratch("removed");
        let real = real_destination().await;
        let gateway = gateway(join).await;
        let (manager, table) = start_app_on(&dir, true, gateway.port).await;
        let status = manager.status(false).await;
        assert_eq!(status.state, Some("denied"));
        assert_eq!(status.deny_reason, Some("removed"));
        assert!(share_cache::path(&dir).exists());
        let (handle, client, _sink) = proxy_through(table).await;
        for path in ["/v1/micro-carrito/api/cart", "/v1/storage/blob"] {
            let resp = client
                .get(format!("http://127.0.0.1:{}{path}", real.port))
                .send()
                .await
                .unwrap();
            assert_eq!(resp.status(), 502, "{path}");
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert_eq!(*real.connections.lock().unwrap(), 0);
        let proxied = gateway
            .requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.contains("/mx/v1/"))
            .count();
        assert_eq!(proxied, 0);
        handle.stop().await;
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[tokio::test]
async fn an_approved_device_resumes_after_a_restart_and_sends_its_key_to_the_gateway_only() {
    let dir = scratch("approved");
    let real = real_destination().await;
    let gateway = gateway(Join::Approved).await;
    let (manager, table) = start_app_on(&dir, true, gateway.port).await;
    assert_eq!(manager.status(false).await.state, Some("joined"));
    let (handle, client, sink) = proxy_through(table).await;
    let resp = client
        .get(format!("http://127.0.0.1:{}/v1/storage/blob", real.port))
        .header("beholder-device-key", "spoofed")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.text().await.unwrap(), "shared");
    assert_eq!(*real.connections.lock().unwrap(), 0);
    let proxied = gateway
        .requests
        .lock()
        .unwrap()
        .iter()
        .find(|r| r.contains("/mx/v1/storage/blob"))
        .cloned()
        .unwrap()
        .to_ascii_lowercase();
    assert!(proxied.contains(&format!("\r\nbeholder-device-key: {KEY}\r\n")), "{proxied}");
    assert!(!proxied.contains("spoofed"));
    let dump = format!("{:?}", sink.events.lock().unwrap());
    assert!(!dump.contains(KEY) && !dump.contains(TOKEN), "{dump}");
    handle.stop().await;
    std::fs::remove_dir_all(&dir).ok();
}
