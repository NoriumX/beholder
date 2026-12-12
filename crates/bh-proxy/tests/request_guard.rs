use std::sync::Arc;

#[tokio::test]
async fn a_guarded_request_is_refused_recorded_and_never_dialed() {
    let ca = bh_ca::generate_ca().unwrap();
    let sink = Arc::new(bh_core::RecordingSink::default());
    let stats = Arc::new(bh_proxy::HostStats::default());
    stats.guard.set(vec![bh_proxy::GuardRule {
        method: "POST".into(),
        path: "/orders/*".into(),
        host: None,
    }]);
    let handle = bh_proxy::start_mitm_with_stats(
        0,
        &ca,
        2_000_000,
        sink.clone(),
        bh_proxy::MetroBypass { port: 8081, enabled: false },
        Default::default(),
        stats.clone(),
        Default::default(),
    )
    .await
    .unwrap();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
        .build()
        .unwrap();

    let res = client.post("http://orders.invalid/orders/58213").body("{}").send().await.unwrap();
    assert_eq!(res.status(), 403);
    assert_eq!(res.text().await.unwrap(), "blocked by the Beholder Lab guard");
    let other = client.get("http://orders.invalid/orders/58213").send().await.unwrap();
    assert_eq!(other.status(), 502);

    handle.stop().await;
    assert_eq!(stats.guard.take_hits(), vec!["POST /orders/58213"]);
    let events = sink.events.lock().unwrap();
    assert!(events.iter().any(|e| matches!(e, bh_core::TrafficEvent::ExchangeStarted { request, .. } if request.method == "POST")));
    assert!(events.iter().any(|e| matches!(e, bh_core::TrafficEvent::ExchangeFailed { error, .. } if error == "blocked by the Lab guard: POST /orders/58213")));
}

#[tokio::test]
async fn a_request_sent_to_a_local_route_is_not_guarded() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = socket.read(&mut buf).await;
        let _ = socket.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 5\r\nConnection: close\r\n\r\nlocal").await;
    });
    let file = bh_core::parse_route_file(&format!(
        r#"{{"version":1,"name":"mocks","routes":[{{"id":"orders","match":{{"pathPrefix":"/orders"}},"target":"http://127.0.0.1:{port}"}}]}}"#
    ))
    .unwrap();
    let routes: bh_proxy::SharedRoutes = Arc::new(std::sync::RwLock::new(bh_proxy::ActiveRoutes {
        routes: file.routes,
        enabled: ["orders".to_string()].into(),
        ..Default::default()
    }));
    let stats = Arc::new(bh_proxy::HostStats::default());
    stats.guard.set(vec![bh_proxy::GuardRule { method: "*".into(), path: "/orders/*".into(), host: None }]);
    let handle = bh_proxy::start_mitm_with_stats(
        0,
        &bh_ca::generate_ca().unwrap(),
        2_000_000,
        Arc::new(bh_core::RecordingSink::default()),
        bh_proxy::MetroBypass { port: 8081, enabled: false },
        Default::default(),
        stats.clone(),
        routes,
    )
    .await
    .unwrap();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
        .build()
        .unwrap();

    let res = client.post("http://orders.invalid/orders/1").body("{}").send().await.unwrap();
    assert_eq!(res.status(), 201);
    assert_eq!(res.text().await.unwrap(), "local");
    let other = client.get("http://orders.invalid/other/orders/1").send().await.unwrap();
    assert_eq!(other.status(), 502);

    handle.stop().await;
    assert!(stats.guard.take_hits().is_empty());
}

#[tokio::test]
async fn only_explicit_local_post_reads_can_pass_and_blocks_win() {
    let file = bh_core::parse_route_file(
        r#"{"version":1,"name":"local","routes":[{"id":"catalog","match":{"pathPrefix":"/catalog"},"target":"http://127.0.0.1:1"}]}"#,
    ).unwrap();
    let stats = bh_proxy::HostStats::default();
    let path = "/catalog/query";
    let read = bh_core::routes::PostRead { service: "catalog".into(), path: path.into() };
    let route = bh_core::types::RoutedTo { route_id: "catalog".into(), target: file.routes[0].target.clone() };
    stats.guard.catalog_reads(vec![], Some(&file.routes), &[read.clone()]);
    assert!(stats.guard.check_route("POST", "example.invalid", path, Some(&route)).is_none());
    assert!(stats.guard.check_route("POST", "example.invalid", path, None).is_some());
    assert!(stats.guard.check_route("POST", "example.invalid", "/catalog/query/submit", Some(&route)).is_some());
    assert!(stats.guard.check_route("PUT", "example.invalid", path, Some(&route)).is_some());
    stats.guard.catalog_reads(vec![bh_proxy::GuardRule { method: "*".into(), path: "/catalog/*".into(), host: None }], Some(&file.routes), &[read]);
    assert!(stats.guard.check_route("POST", "example.invalid", path, Some(&route)).is_some());
    assert_eq!(stats.guard.take_hits(), ["POST /catalog/query"]);
}

#[tokio::test]
async fn offline_catalog_blocks_protected_local_calls_and_unrouted_reads() {
    let file = bh_core::parse_route_file(
        r#"{"version":1,"name":"local","routes":[{"id":"cart","match":{"pathPrefix":"/cart"},"target":"http://127.0.0.1:1"}]}"#,
    ).unwrap();
    let stats = Arc::new(bh_proxy::HostStats::default());
    stats.guard.catalog(vec![bh_proxy::GuardRule { method: "*".into(), path: "/cart/submit*".into(), host: None }], Some(&file.routes));
    let route = bh_core::types::RoutedTo { route_id: "cart".into(), target: file.routes[0].target.clone() };
    assert_eq!(stats.guard.check_route("GET", "shop.invalid", "/cart", Some(&route)), None);
    let other = bh_core::types::RoutedTo { target: "http://127.0.0.1:2".into(), ..route };
    assert!(stats.guard.check_route("GET", "shop.invalid", "/cart", Some(&other)).is_some());
    let routes = Arc::new(std::sync::RwLock::new(bh_proxy::ActiveRoutes {
        routes: file.routes, enabled: ["cart".to_string()].into(), ..Default::default()
    }));
    let handle = bh_proxy::start_mitm_with_stats(
        0, &bh_ca::generate_ca().unwrap(), 0, Arc::new(bh_core::RecordingSink::default()),
        bh_proxy::MetroBypass { port: 8081, enabled: false }, Default::default(), stats.clone(), routes,
    ).await.unwrap();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
        .build().unwrap();
    for request in [client.post("http://shop.invalid/cart/submit"), client.post("http://shop.invalid/cart"), client.get("http://shop.invalid/other")] {
        assert_eq!(request.send().await.unwrap().status(), 403);
    }
    assert_eq!(stats.guard.take_hits(), ["POST /cart/submit"]);
    stats.guard.clear();
    assert!(!stats.guard.local_only());
    handle.stop().await;
}

#[tokio::test]
async fn simulated_post_only_reaches_the_private_receiver_without_credentials() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let file = bh_core::parse_route_file(&format!(
        r#"{{"version":1,"name":"lab","routes":[{{"id":"shop","match":{{"pathPrefix":"/shop"}},"target":"http://127.0.0.1:{port}"}}]}}"#
    )).unwrap();
    let stats = Arc::new(bh_proxy::HostStats::default());
    let endpoint = bh_core::routes::PostEndpoint { service: "shop".into(), path: "/shop/submit".into() };
    assert!(!stats.guard.simulating());
    stats.guard.catalog_fixture(vec![], Some(&file.routes), &[], Some(&endpoint));
    assert!(stats.guard.simulating());
    let routes: bh_proxy::SharedRoutes = Arc::new(std::sync::RwLock::new(bh_proxy::ActiveRoutes {
        routes: file.routes.clone(), enabled: ["shop".to_owned()].into(), ..Default::default()
    }));
    let sink = Arc::new(bh_core::RecordingSink::default());
    let handle = bh_proxy::start_mitm_with_stats(
        0, &bh_ca::generate_ca().unwrap(), 1024, sink.clone(), bh_proxy::MetroBypass { port: 8081, enabled: false },
        Default::default(), stats.clone(), routes.clone(),
    ).await.unwrap();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
        .build().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut input = vec![];
        while !input.ends_with(b"{}") {
            let mut chunk = [0; 2048];
            let n = socket.read(&mut chunk).await.unwrap();
            assert!(n > 0);
            input.extend_from_slice(&chunk[..n]);
        }
        let text = String::from_utf8(input).unwrap();
        assert!(text.starts_with("POST /.well-known/beholder-lab/simulate HTTP/1.1"));
        assert!(!text.contains("private"));
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await.unwrap();
    });
    let url = "http://demo.invalid/shop/submit";
    let response = client.post(format!("{url}?private")).header("authorization", "private")
        .header("x-client", "private").body("{}").send().await.unwrap();
    assert_eq!(response.status(), 200);
    server.await.unwrap();
    assert!(sink.events.lock().unwrap().iter().any(|e| matches!(e, bh_core::TrafficEvent::ExchangeStarted { request, .. }
        if request.headers.is_empty() && request.body.is_none() && !request.url.contains("private"))));
    assert_eq!(client.post(url).body("private").send().await.unwrap().status(), 403);
    assert_eq!(stats.guard.simulation_status(), Some(200));
    assert_eq!(stats.guard.take_hits(), ["POST /shop/submit"]);
    stats.guard.catalog_fixture(vec![], Some(&file.routes), &[], Some(&endpoint));
    assert_eq!(stats.guard.simulation_status(), None);
    assert_eq!(client.post(format!("{url}/other")).send().await.unwrap().status(), 403);
    assert_eq!(client.put(url).send().await.unwrap().status(), 403);
    routes.write().unwrap().enabled.clear();
    assert_eq!(client.post(url).body("private").send().await.unwrap().status(), 403);
    assert!(sink.events.lock().unwrap().iter().all(|event| !matches!(event,
        bh_core::TrafficEvent::ExchangeStarted { request, .. } if request.body.is_some()
    )));
    routes.write().unwrap().enabled.insert("shop".into());
    assert_eq!(client.post(url).send().await.unwrap().status(), 502);
    stats.guard.catalog_fixture(vec![bh_proxy::GuardRule { method: "*".into(), path: "/shop/*".into(), host: None }],
        Some(&file.routes), &[], Some(&endpoint));
    assert_eq!(client.post(url).send().await.unwrap().status(), 403);
    handle.stop().await;
    stats.guard.clear();
    assert!(!stats.guard.simulating());
}
