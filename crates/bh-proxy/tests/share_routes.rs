use bh_core::share::{ShareEndpoint, ShareRouting, SharePrefix};
use bh_core::{HttpRequest, RoutedTo, TrafficEvent};
use bh_proxy::{ActiveRoutes, MetroBypass, ProxyHandle, SharedRoutes};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct Upstream {
    port: u16,
    received: Arc<Mutex<Vec<String>>>,
}

impl Upstream {
    async fn start(name: &'static str) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = received.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let log = log.clone();
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut buf = [0u8; 4096];
                    while !complete(&data) {
                        match socket.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => data.extend_from_slice(&buf[..n]),
                        }
                    }
                    log.lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&data).into_owned());
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        name.len(),
                        name
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                });
            }
        });
        Upstream { port, received }
    }

    fn only_request(&self) -> String {
        let received = self.received.lock().unwrap();
        assert_eq!(received.len(), 1, "{received:?}");
        received[0].clone()
    }

    fn is_untouched(&self) -> bool {
        self.received.lock().unwrap().is_empty()
    }
}

fn complete(data: &[u8]) -> bool {
    let text = String::from_utf8_lossy(data).to_ascii_lowercase();
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return false;
    };
    let expected = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    body.len() >= expected
}

fn closed_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn routing(gateway_port: u16, unreachable: bool) -> ShareRouting {
    let endpoint = ShareEndpoint {
        authority: format!("127.0.0.1:{gateway_port}"),
        secure: false,
        token: TOKEN.into(),
    };
    ShareRouting {
        authority: endpoint.authority.clone(),
        root: endpoint.root_path(),
        base_path: "/mx".into(),
        prefixes: vec![
            SharePrefix {
                id: "carrito".into(),
                prefix: "/v1/Micro-Carrito".into(),
            },
            SharePrefix {
                id: "storage".into(),
                prefix: "/v1/storage".into(),
            },
        ],
        unreachable,
        denied: false,
        secure: false,
        client_id: "6f1c2c1e-0000-4000-8000-000000000001".into(),
        client_name: "Test-Machine".into(),
        device_key: KEY.into(),
    }
}

const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct Harness {
    handle: ProxyHandle,
    client: reqwest::Client,
    sink: Arc<bh_core::RecordingSink>,
    routes: SharedRoutes,
}

impl Harness {
    async fn start(share: Option<ShareRouting>, local_orders_port: Option<u16>) -> Self {
        let mut active = ActiveRoutes {
            share,
            ..Default::default()
        };
        if let Some(port) = local_orders_port {
            let file = bh_core::parse_route_file(&format!(
                r#"{{"version":1,"name":"local","routes":[{{"id":"local-carrito","match":{{"pathPrefix":"/v1/micro-carrito"}},"target":"http://127.0.0.1:{port}"}}]}}"#
            ))
            .unwrap();
            active.enabled = file.routes.iter().map(|r| r.key.clone()).collect();
            active.routes = file.routes;
        }
        let routes: SharedRoutes = Arc::new(std::sync::RwLock::new(active));
        let ca = bh_ca::generate_ca().unwrap();
        let sink = Arc::new(bh_core::RecordingSink::default());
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
            routes.clone(),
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
        Harness {
            handle,
            client,
            sink,
            routes,
        }
    }

    fn requests(&self) -> Vec<HttpRequest> {
        self.sink
            .events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                TrafficEvent::ExchangeStarted { request, .. } => Some(request.clone()),
                _ => None,
            })
            .collect()
    }
}

#[tokio::test]
async fn shared_prefix_goes_to_the_gateway_with_the_path_appended_whole() {
    let gateway = Upstream::start("shared-carrito").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), None).await;

    let url = format!(
        "http://127.0.0.1:{}/v1/micro-carrito/api/Cart?x=1&y=2",
        real.port
    );
    let resp = harness
        .client
        .post(&url)
        .header("authorization", "Bearer test-token")
        .header("content-type", "text/plain")
        .body("payload")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "shared-carrito");

    let received = gateway.only_request();
    let lower = received.to_ascii_lowercase();
    assert!(
        received.starts_with(&format!(
            "POST /{TOKEN}/mx/v1/micro-carrito/api/Cart?x=1&y=2 HTTP/1.1\r\n"
        )),
        "{received}"
    );
    assert!(
        lower.contains(&format!("\r\nhost: 127.0.0.1:{}\r\n", gateway.port)),
        "{received}"
    );
    assert!(lower.contains("\r\nauthorization: bearer test-token\r\n"), "{received}");
    assert!(
        lower.contains("\r\nbeholder-client-id: 6f1c2c1e-0000-4000-8000-000000000001\r\n"),
        "{received}"
    );
    assert!(lower.contains("\r\nbeholder-client: test-machine\r\n"), "{received}");
    assert!(received.ends_with("\r\n\r\npayload"), "{received}");
    assert!(real.is_untouched());
    harness.handle.stop().await;
}

#[tokio::test]
async fn the_recorded_exchange_names_the_route_but_never_the_token() {
    let gateway = Upstream::start("shared").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), None).await;
    let url = format!("http://127.0.0.1:{}/v1/storage/blob", real.port);
    harness.client.get(&url).send().await.unwrap();

    let requests = harness.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].routed,
        Some(RoutedTo {
            route_id: "storage".into(),
            target: format!("127.0.0.1:{} (shared)", gateway.port),
        })
    );
    assert_eq!(requests[0].url, url);
    let dump = format!("{:?}", harness.sink.events.lock().unwrap());
    assert!(!dump.contains(TOKEN), "{dump}");
    harness.handle.stop().await;
}

#[tokio::test]
async fn client_headers_set_by_the_app_are_replaced() {
    let gateway = Upstream::start("shared").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), None).await;
    let url = format!("http://127.0.0.1:{}/v1/storage/blob", real.port);
    harness
        .client
        .get(&url)
        .header("beholder-client", "spoof")
        .header("beholder-client-id", "spoof-id")
        .send()
        .await
        .unwrap();
    let lower = gateway.only_request().to_ascii_lowercase();
    assert!(lower.contains("\r\nbeholder-client: test-machine\r\n"), "{lower}");
    assert!(!lower.contains("spoof"), "{lower}");
    harness.handle.stop().await;
}

#[tokio::test]
async fn a_share_match_wins_over_a_local_route_for_the_same_prefix() {
    let gateway = Upstream::start("shared").await;
    let local = Upstream::start("local").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), Some(local.port)).await;
    let url = format!("http://127.0.0.1:{}/v1/micro-carrito/x", real.port);
    let text = harness.client.get(&url).send().await.unwrap().text().await.unwrap();
    assert_eq!(text, "shared");
    assert!(local.is_untouched());
    assert!(real.is_untouched());
    harness.handle.stop().await;
}

#[tokio::test]
async fn paths_outside_the_share_keep_their_behavior() {
    let gateway = Upstream::start("shared").await;
    let local = Upstream::start("local").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), Some(local.port)).await;
    let url = format!("http://127.0.0.1:{}/v1/micro-carritoX/x", real.port);
    let text = harness.client.get(&url).send().await.unwrap().text().await.unwrap();
    assert_eq!(text, "real");
    assert!(gateway.is_untouched());
    assert!(local.is_untouched());
    assert_eq!(harness.requests()[0].routed, None);
    harness.handle.stop().await;
}

#[tokio::test]
async fn an_ended_share_falls_through_to_local_routes_and_the_real_destination() {
    let gateway = Upstream::start("shared").await;
    let local = Upstream::start("local").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), Some(local.port)).await;
    harness.routes.write().unwrap().share = None;

    let carrito = format!("http://127.0.0.1:{}/v1/micro-carrito/x", real.port);
    let text = harness.client.get(&carrito).send().await.unwrap().text().await.unwrap();
    assert_eq!(text, "local");
    let storage = format!("http://127.0.0.1:{}/v1/storage/x", real.port);
    let text = harness.client.get(&storage).send().await.unwrap().text().await.unwrap();
    assert_eq!(text, "real");
    assert!(gateway.is_untouched());
    harness.handle.stop().await;
}

#[tokio::test]
async fn toggling_the_share_applies_to_the_next_request() {
    let gateway = Upstream::start("shared").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(None, None).await;
    let url = format!("http://127.0.0.1:{}/v1/storage/x", real.port);
    let send = || async { harness.client.get(&url).send().await.unwrap().text().await.unwrap() };
    assert_eq!(send().await, "real");
    harness.routes.write().unwrap().share = Some(routing(gateway.port, false));
    assert_eq!(send().await, "shared");
    harness.routes.write().unwrap().share = None;
    assert_eq!(send().await, "real");
    harness.handle.stop().await;
}

#[tokio::test]
async fn not_reachable_fails_like_a_down_local_target_and_never_reaches_the_real_destination() {
    let real = Upstream::start("real").await;
    let local = Upstream::start("local").await;
    let harness = Harness::start(Some(routing(closed_port(), true)), Some(local.port)).await;
    let url = format!("http://127.0.0.1:{}/v1/micro-carrito/x", real.port);
    let resp = harness.client.get(&url).send().await.unwrap();
    assert_eq!(resp.status(), 502);
    assert!(real.is_untouched());
    assert!(local.is_untouched());

    let events = harness.sink.events.lock().unwrap().clone();
    assert!(
        matches!(
            events.as_slice(),
            [
                TrafficEvent::ExchangeStarted { id: started, .. },
                TrafficEvent::ExchangeFailed { id: failed, error },
            ] if started == failed && !error.is_empty() && !error.contains(TOKEN)
        ),
        "{events:?}"
    );
    harness.handle.stop().await;
}

#[tokio::test]
async fn a_share_match_with_an_unusable_link_fails_closed() {
    let real = Upstream::start("real").await;
    let local = Upstream::start("local").await;
    let mut share = routing(closed_port(), false);
    share.authority = "not a host".into();
    let harness = Harness::start(Some(share), Some(local.port)).await;
    let url = format!("http://127.0.0.1:{}/v1/micro-carrito/x", real.port);
    let resp = harness.client.get(&url).send().await.unwrap();
    assert_eq!(resp.status(), 502);
    assert!(real.is_untouched());
    assert!(local.is_untouched());
    let dump = format!("{:?}", harness.sink.events.lock().unwrap());
    assert!(dump.contains("shared environment link is invalid"), "{dump}");
    assert!(!dump.contains(TOKEN), "{dump}");
    harness.handle.stop().await;
}

#[tokio::test]
async fn a_dead_gateway_marked_reachable_fails_without_leaking_the_token() {
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(closed_port(), false)), None).await;
    let url = format!("http://127.0.0.1:{}/v1/storage/x", real.port);
    let resp = harness.client.get(&url).send().await.unwrap();
    assert_eq!(resp.status(), 502);
    assert!(real.is_untouched());
    let dump = format!("{:?}", harness.sink.events.lock().unwrap());
    assert!(!dump.contains(TOKEN), "{dump}");
    harness.handle.stop().await;
}

#[tokio::test]
async fn websocket_upgrades_on_shared_prefixes_are_refused_not_sent_to_the_real_destination() {
    let gateway = Upstream::start("shared").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), None).await;

    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", harness.handle.port))
        .await
        .unwrap();
    let request = format!(
        "GET http://127.0.0.1:{port}/v1/storage/hub HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        port = real.port
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = [0u8; 1024];
    let n = stream.read(&mut buf).await.unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).starts_with("HTTP/1.1 502"));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(real.is_untouched());
    assert!(gateway.is_untouched());
    harness.handle.stop().await;
}

#[tokio::test]
async fn the_device_key_is_sent_to_the_gateway_replacing_the_apps_and_never_recorded() {
    let gateway = Upstream::start("shared").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), None).await;
    let url = format!("http://127.0.0.1:{}/v1/storage/blob", real.port);
    harness
        .client
        .get(&url)
        .header("beholder-device-key", "spoofed-by-the-app")
        .send()
        .await
        .unwrap();
    let received = gateway.only_request();
    let lower = received.to_ascii_lowercase();
    assert!(lower.contains(&format!("\r\nbeholder-device-key: {KEY}\r\n")), "{received}");
    assert_eq!(lower.matches("beholder-device-key").count(), 1, "{received}");
    assert!(!lower.contains("spoofed-by-the-app"));
    let dump = format!("{:?}", harness.sink.events.lock().unwrap());
    assert!(!dump.contains(KEY), "{dump}");
    assert!(real.is_untouched());
    harness.handle.stop().await;
}

#[tokio::test]
async fn a_request_outside_the_share_never_gets_the_device_key() {
    let gateway = Upstream::start("shared").await;
    let real = Upstream::start("real").await;
    let harness = Harness::start(Some(routing(gateway.port, false)), None).await;
    let url = format!("http://127.0.0.1:{}/v1/other", real.port);
    harness.client.get(&url).send().await.unwrap();
    let received = real.only_request().to_ascii_lowercase();
    assert!(!received.contains("beholder-device-key") && !received.contains(KEY), "{received}");
    assert!(gateway.is_untouched());
    harness.handle.stop().await;
}

#[tokio::test]
async fn a_denied_share_fails_closed_without_reaching_the_gateway_or_the_real_destination() {
    let gateway = Upstream::start("shared").await;
    let real = Upstream::start("real").await;
    let local = Upstream::start("local").await;
    let mut denied = routing(gateway.port, false);
    denied.denied = true;
    let harness = Harness::start(Some(denied), Some(local.port)).await;
    for path in ["/v1/storage/blob", "/v1/micro-carrito/x"] {
        let url = format!("http://127.0.0.1:{}{path}", real.port);
        let resp = harness.client.get(&url).send().await.unwrap();
        assert_eq!(resp.status(), 502, "{path}");
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(gateway.is_untouched() && real.is_untouched() && local.is_untouched());
    let events = harness.sink.events.lock().unwrap().clone();
    let errors: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            TrafficEvent::ExchangeFailed { error, .. } => Some(error.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(errors.len(), 2);
    assert!(errors.iter().all(|e| e.contains("no longer approved") && !e.contains(TOKEN) && !e.contains(KEY)));
    harness.handle.stop().await;
}

#[tokio::test]
async fn a_secure_share_is_spoken_to_over_tls_and_never_downgraded() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let n = socket.read(&mut buf).await.unwrap_or(0);
            log.lock().unwrap().extend_from_slice(&buf[..n]);
        }
    });
    let real = Upstream::start("real").await;
    let mut secure = routing(port, false);
    secure.secure = true;
    let harness = Harness::start(Some(secure), None).await;
    let url = format!("http://127.0.0.1:{}/v1/storage/blob", real.port);
    let resp = harness.client.get(&url).send().await.unwrap();
    assert_eq!(resp.status(), 502);
    let bytes = seen.lock().unwrap().clone();
    assert!(!bytes.is_empty());
    assert_eq!(bytes[0], 0x16, "first bytes were not a TLS handshake");
    let text = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
    assert!(!text.contains("get /") && !text.contains("beholder-device-key"));
    assert!(real.is_untouched());
    harness.handle.stop().await;
}
