use bh_core::TrafficEvent;
use bh_proxy::{mocks, ActiveRoutes, MetroBypass, Mock, SharedRoutes};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn upstream() -> (u16, Arc<Mutex<usize>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(0));
    let count = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            *count.lock().unwrap() += 1;
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nreal").await;
        }
    });
    (port, seen)
}

#[tokio::test]
async fn a_mock_answers_https_requests_before_routes_and_the_rest_pass_through() {
    let (port, seen) = upstream().await;
    let file = bh_core::parse_route_file(&format!(
        r#"{{"version":1,"name":"local","routes":[{{"id":"orders","match":{{"pathPrefix":"/edb-02"}},"target":"http://127.0.0.1:{port}"}}]}}"#
    ))
    .unwrap();
    let routes: SharedRoutes = Arc::new(std::sync::RwLock::new(ActiveRoutes {
        routes: file.routes,
        enabled: ["orders".to_string()].into(),
        ..Default::default()
    }));
    let mock: Mock = serde_json::from_value(serde_json::json!({
        "id": "complementary",
        "method": "POST",
        "path": "/edb-02/v1/orders/getOrderTracking",
        "body_contains": "7110312371",
        "status": 201,
        "body": {"orders": [{"status": "Criado", "delivery": "{{today+1}}"}]}
    }))
    .unwrap();
    mocks::put(&mut routes.write().unwrap().mocks, mock).unwrap();

    let ca = bh_ca::generate_ca().unwrap();
    let sink = Arc::new(bh_core::RecordingSink::default());
    let handle = bh_proxy::start_mitm(0, &ca, 2_000_000, sink.clone(), MetroBypass { port: 8081, enabled: false }, Vec::new(), routes.clone())
        .await
        .unwrap();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
        .add_root_certificate(reqwest::Certificate::from_pem(ca.cert_pem.as_bytes()).unwrap())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();
    let ask = |client_id: &'static str| {
        let request = client
            .post("https://qa.example.test/edb-02/v1/orders/getOrderTracking?x=1")
            .body(format!(r#"{{"clients":["{client_id}"]}}"#));
        async move { request.send().await.unwrap() }
    };

    let mocked = ask("7110312371").await;
    assert_eq!(mocked.status(), 201);
    assert_eq!(mocked.headers()["x-beholder-mock"], "complementary");
    assert_eq!(mocked.headers()["content-type"], "application/json");
    let tomorrow = chrono::Local::now().date_naive().succ_opt().unwrap().format("%Y-%m-%d").to_string();
    assert_eq!(mocked.text().await.unwrap(), format!(r#"{{"orders":[{{"delivery":"{tomorrow}","status":"Criado"}}]}}"#));
    assert_eq!(*seen.lock().unwrap(), 0);

    assert_eq!(ask("1").await.text().await.unwrap(), "real");
    assert_eq!(mocks::remove(&mut routes.write().unwrap().mocks, Some("complementary")), 1);
    assert_eq!(ask("7110312371").await.text().await.unwrap(), "real");
    assert_eq!(*seen.lock().unwrap(), 2);

    let events = sink.events.lock().unwrap().clone();
    let routed: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            TrafficEvent::ExchangeStarted { request, .. } => Some(request.routed.as_ref().map(|r| r.route_id.clone()).unwrap_or_default()),
            _ => None,
        })
        .collect();
    assert_eq!(routed, ["mock:complementary", "orders", "orders"]);
    let completed: Vec<(u16, bool)> = events
        .iter()
        .filter_map(|e| match e {
            TrafficEvent::ExchangeCompleted { response, .. } => {
                Some((response.status, response.headers.iter().any(|h| h.name == "x-beholder-mock")))
            }
            _ => None,
        })
        .collect();
    assert_eq!(completed, [(201, true), (200, false), (200, false)]);
    handle.stop().await;
}

#[tokio::test]
async fn a_mock_can_drop_the_connection_and_then_recover() {
    let mock: Mock = serde_json::from_value(serde_json::json!({
        "id": "drops", "method": "POST", "path": "/client", "lost": true, "then": [{"status": 500, "body": {}}, {"body": {"ok": true}}]
    }))
    .unwrap();
    let routes = SharedRoutes::default();
    mocks::put(&mut routes.write().unwrap().mocks, mock).unwrap();
    let ca = bh_ca::generate_ca().unwrap();
    let sink = Arc::new(bh_core::RecordingSink::default());
    let handle = bh_proxy::start_mitm(0, &ca, 2_000_000, sink.clone(), MetroBypass { port: 8081, enabled: false }, Vec::new(), routes).await.unwrap();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
        .add_root_certificate(reqwest::Certificate::from_pem(ca.cert_pem.as_bytes()).unwrap())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();
    let send = || client.post("https://qa.example.test/client").body("{}").send();
    assert!(send().await.is_err());
    assert_eq!(send().await.unwrap().status(), 500);
    assert_eq!(send().await.unwrap().text().await.unwrap(), r#"{"ok":true}"#);
    let lost = sink.events.lock().unwrap().iter()
        .filter(|e| matches!(e, TrafficEvent::ExchangeFailed { error, .. } if error == "connection lost by mock drops")).count();
    assert_eq!(lost, 1);
    handle.stop().await;
}
