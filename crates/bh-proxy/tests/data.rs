use bh_core::TrafficEvent;
use bh_proxy::{mocks, ActiveRoutes, HostRules, HostStats, MetroBypass, Mock, ProxyHandle, SharedRoutes, Unknown};
use serde_json::json;
use std::sync::{Arc, Mutex, RwLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const HOST: &str = "qa.example.test";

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

struct Phone {
    handle: ProxyHandle,
    stats: Arc<HostStats>,
    sink: Arc<bh_core::RecordingSink>,
    client: reqwest::Client,
}

async fn phone(ca: &bh_ca::Ca, routes: &SharedRoutes, rules: HostRules) -> Phone {
    let stats = Arc::new(HostStats::default());
    let sink = Arc::new(bh_core::RecordingSink::default());
    let handle = bh_proxy::start_mitm_with_stats(
        0, ca, 2_000_000, sink.clone(), MetroBypass { port: 8081, enabled: false }, Arc::new(RwLock::new(rules)), stats.clone(), routes.clone(),
    )
    .await
    .unwrap();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
        .add_root_certificate(reqwest::Certificate::from_pem(ca.cert_pem.as_bytes()).unwrap())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();
    Phone { handle, stats, sink, client }
}

impl Phone {
    fn load(&self, name: &str, answers: serde_json::Value) {
        let answers: Vec<Mock> = serde_json::from_value(answers).unwrap();
        self.stats.data.load(name, vec![HOST.into()], answers).unwrap();
    }

    async fn get(&self, path: &str) -> (u16, String) {
        let response = self.client.get(format!("https://{HOST}{path}")).send().await.unwrap();
        (response.status().as_u16(), response.text().await.unwrap())
    }
}

fn shared(port: u16) -> SharedRoutes {
    let file = bh_core::parse_route_file(&format!(
        r#"{{"version":1,"name":"local","routes":[{{"id":"orders","match":{{"pathPrefix":"/orders"}},"target":"http://127.0.0.1:{port}"}}]}}"#
    ))
    .unwrap();
    let mut routes = ActiveRoutes { routes: file.routes, enabled: ["orders".to_string()].into(), ..Default::default() };
    let global: Mock = serde_json::from_value(json!({"id":"global","method":"GET","path":"/client","body":{"from":"global"}})).unwrap();
    mocks::put(&mut routes.mocks, global).unwrap();
    Arc::new(RwLock::new(routes))
}

#[tokio::test]
async fn two_phones_answer_the_same_request_with_their_own_data() {
    let (port, seen) = upstream().await;
    let ca = bh_ca::generate_ca().unwrap();
    let routes = shared(port);
    let (a, b, plain) = (
        phone(&ca, &routes, HostRules::default()).await,
        phone(&ca, &routes, HostRules::default()).await,
        phone(&ca, &routes, HostRules::default()).await,
    );
    a.load("healthy", json!([{"id":"client","method":"GET","path":"/client","body":{"debt":0}}]));
    b.load("in-debt", json!([{"id":"client","method":"GET","path":"/client","body":{"debt":90}}]));

    let answers = tokio::join!(a.get("/client"), b.get("/client"), plain.get("/client"));
    assert_eq!(answers.0, (200, r#"{"debt":0}"#.into()));
    assert_eq!(answers.1, (200, r#"{"debt":90}"#.into()));
    assert_eq!(answers.2, (200, r#"{"from":"global"}"#.into()));

    assert_eq!(a.get("/orders/1").await, (200, "real".into()));
    assert_eq!(*seen.lock().unwrap(), 1);
    assert!(a.stats.data.report().unwrap().unknown.is_empty());

    a.stats.data.clear().unwrap();
    assert_eq!(a.get("/client").await.1, r#"{"from":"global"}"#);
    assert_eq!(b.get("/client").await.1, r#"{"debt":90}"#);
    for phone in [a, b, plain] {
        phone.handle.stop().await;
    }
}

#[tokio::test]
async fn an_undeclared_request_is_noted_and_never_sent() {
    let ca = bh_ca::generate_ca().unwrap();
    let phone = phone(&ca, &shared(1), HostRules::default()).await;
    phone.load("base", json!([{"id":"client","method":"GET","path":"/client","body":{}}]));

    let (status, body) = phone.get("/prices?client=private-id").await;
    assert_eq!((status, body.as_str()), (501, "Beholder has no data declared for this request"));
    let report = phone.stats.data.report().unwrap();
    assert_eq!(report.unknown, [Unknown { method: "GET".into(), host: HOST.into(), path: "/prices".into() }]);
    assert_eq!(report.unused, ["client"]);
    let failed = phone.sink.events.lock().unwrap().iter().any(|e| matches!(e, TrafficEvent::ExchangeFailed { error, .. } if error.contains("no data declared")));
    assert!(failed);
    phone.handle.stop().await;
}

#[tokio::test]
async fn a_host_that_is_not_intercepted_cannot_reach_the_real_server_unseen() {
    let ca = bh_ca::generate_ca().unwrap();
    let rules = HostRules { bypass: vec![HOST.into()], ..Default::default() };
    let phone = phone(&ca, &shared(1), rules).await;
    phone.load("base", json!([]));
    assert!(phone.client.get(format!("https://{HOST}/client")).send().await.is_err());
    assert_eq!(phone.stats.data.report().unwrap().unknown, [Unknown { method: "CONNECT".into(), host: HOST.into(), path: String::new() }]);
    phone.handle.stop().await;
}
