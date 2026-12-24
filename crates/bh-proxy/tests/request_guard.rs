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

#[tokio::test]
async fn scoped_draft_reads_carry_only_their_own_run_to_the_shared_service() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap();
    let routes = bh_core::parse_route_file(&format!(
        r#"{{"version":1,"name":"lab","routes":[{{"id":"cart","match":{{"pathPrefix":"/cart"}},"target":"http://{target}"}}]}}"#
    )).unwrap().routes;
    let shared = Arc::new(std::sync::RwLock::new(bh_proxy::ActiveRoutes { routes: routes.clone(), ..Default::default() }));
    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut lines = BufReader::new(&mut socket).lines();
            let mut ids = vec![];
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.is_empty() { break; }
                if let Some(id) = line.to_lowercase().strip_prefix("x-beholder-lab-run: ") {
                    ids.push(id.to_owned());
                }
            }
            let body = ids.join(",");
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        }
    });
    let check = |run: &'static str, post: bool| {
        let shared = shared.clone();
        let stats = Arc::new(bh_proxy::HostStats::default());
        let read = bh_core::routes::PostRead { service: "cart".into(), path: "/cart/events".into() };
        stats.guard.catalog_run(vec![], Some(&routes), &[read], None, Some(run));
        async move {
            let handle = bh_proxy::start_mitm_with_stats(
                0, &bh_ca::generate_ca().unwrap(), 1024, Arc::new(bh_core::RecordingSink::default()),
                bh_proxy::MetroBypass { port: 8081, enabled: false }, Default::default(), stats, shared,
            ).await.unwrap();
            let client = reqwest::Client::builder().proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap()).build().unwrap();
            let request = if post { client.post("http://demo.invalid/cart/events") } else { client.get("http://demo.invalid/cart") };
            let response = request.header("x-beholder-lab-run", "foreign").send().await.unwrap();
            assert_eq!(response.text().await.unwrap(), run);
            assert_eq!(client.post("http://demo.invalid/cart/submit").send().await.unwrap().status(), 403);
            handle.stop().await;
        }
    };
    tokio::join!(check("one", false), check("two", true));
    server.await.unwrap();
}

#[tokio::test]
async fn shared_receiver_responses_stay_with_their_original_guard() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn receive(listener: &TcpListener, body: &[u8]) -> TcpStream {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(body) {
            let mut buf = [0; 1024];
            let n = socket.read(&mut buf).await.unwrap();
            assert!(n > 0 && request.len() < 4096);
            request.extend_from_slice(&buf[..n]);
        }
        assert!(request.starts_with(b"POST /.well-known/beholder-lab/simulate HTTP/1.1\r\n"));
        socket
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap();
    let file = bh_core::parse_route_file(&format!(
        r#"{{"version":1,"name":"lab","routes":[
            {{"id":"first","match":{{"pathPrefix":"/first"}},"target":"http://{target}"}},
            {{"id":"second","match":{{"pathPrefix":"/second"}},"target":"http://{target}"}}
        ]}}"#
    )).unwrap();
    let shared = Arc::new(std::sync::RwLock::new(bh_proxy::ActiveRoutes {
        routes: file.routes.clone(), ..Default::default()
    }));
    let start = |stats: Arc<bh_proxy::HostStats>, index: usize, run: &'static str| {
        let route = &file.routes[index];
        let endpoint = bh_core::routes::PostEndpoint { service: route.id.clone(), path: format!("/{}/submit", route.id) };
        stats.guard.catalog_run(vec![], Some(std::slice::from_ref(route)), &[], Some(&endpoint), Some(run));
        let routes = shared.clone();
        async move {
            let handle = bh_proxy::start_mitm_with_stats(
                0, &bh_ca::generate_ca().unwrap(), 1024, Arc::new(bh_core::RecordingSink::default()),
                bh_proxy::MetroBypass { port: 8081, enabled: false }, Default::default(), stats, routes,
            ).await?;
            let client = reqwest::Client::builder()
                .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap())
                .build().unwrap();
            Ok::<_, bh_proxy::ProxyError>((handle, client))
        }
    };
    let first = Arc::new(bh_proxy::HostStats::default());
    let second = Arc::new(bh_proxy::HostStats::default());
    let (a, client_a) = start(first.clone(), 0, "one").await.unwrap();
    let (b, client_b) = start(second.clone(), 1, "two").await.unwrap();
    shared.write().unwrap().routes[1].matcher.path_prefix = "/moved".into();
    assert!(start(Default::default(), 1, "stale").await.is_err());
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let first_url = "http://demo.invalid/first/submit";
        let second_url = "http://demo.invalid/second/submit";
        assert_eq!(client_b.post(first_url).send().await.unwrap().status(), 403);
        assert_eq!(client_a.post(second_url).send().await.unwrap().status(), 403);
        let pending_a = tokio::spawn(client_a.post(first_url).body(r#"{"id":1}"#).send());
        let mut slow = receive(&listener, br#"{"id":1}"#).await;
        let pending_b = tokio::spawn(client_b.post(second_url).body(r#"{"id":2}"#).send());
        let mut fast = receive(&listener, br#"{"id":2}"#).await;
        fast.write_all(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n").await.unwrap();
        assert_eq!(pending_b.await.unwrap().unwrap().status(), 503);
        assert_eq!(second.guard.simulation_status(), Some(503));
        assert_eq!(first.guard.simulation_status(), None);
        first.guard.clear();
        slow.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
        assert_eq!(pending_a.await.unwrap().unwrap().status(), 201);
        assert_eq!(first.guard.simulation_status(), None);
        assert_eq!(second.guard.simulation_status(), Some(503));
        let (c, client_c) = start(first.clone(), 0, "next").await.unwrap();
        assert_eq!(client_a.post(first_url).body("{}").send().await.unwrap().status(), 403);
        let pending = tokio::spawn(client_c.post(first_url).body("{}").send());
        let mut truncated = receive(&listener, b"{}").await;
        truncated.write_all(b"HTTP/1.1 200 OK\r\nx-beholder-lab-run: next\r\nx-beholder-lab-receipt: proof\r\nContent-Length: 20\r\n\r\n{}").await.unwrap();
        truncated.shutdown().await.unwrap();
        assert_eq!(pending.await.unwrap().unwrap().status(), 502);
        assert_eq!(first.guard.simulation_receipt("next"), None);
        c.stop().await;
    }).await.unwrap();
    a.stop().await;
    b.stop().await;
}

#[tokio::test]
async fn only_a_dropped_submission_allows_a_scoped_status_lookup() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap();
    let file = bh_core::parse_route_file(&format!(
        r#"{{"version":1,"name":"lab","routes":[
          {{"id":"shop","match":{{"pathPrefix":"/shop"}},"target":"http://{target}"}}
        ]}}"#
    )).unwrap();
    let stats = Arc::new(bh_proxy::HostStats::default());
    let endpoint = bh_core::routes::PostEndpoint { service: "shop".into(), path: "/shop/submit".into() };
    stats.guard.catalog_run(vec![], Some(&file.routes), &[], Some(&endpoint), Some("current"));
    stats.guard.expect_receiver_restart();
    let routes = Arc::new(std::sync::RwLock::new(bh_proxy::ActiveRoutes { routes: file.routes, ..Default::default() }));
    let handle = bh_proxy::start_mitm_with_stats(
        0, &bh_ca::generate_ca().unwrap(), 1024, Arc::new(bh_core::RecordingSink::default()),
        bh_proxy::MetroBypass { port: 8081, enabled: false }, Default::default(), stats.clone(), routes,
    ).await.unwrap();
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(3))
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{}", handle.port)).unwrap()).build().unwrap();
    let server = tokio::spawn(async move {
        for (method, suffix, reply) in [("POST", "", false), ("GET", "/status", false), ("GET", "/status", true)] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = vec![];
            while !request.ends_with(b"\r\n\r\n") {
                let mut buf = [0; 1024];
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0 && request.len() < 4096);
                request.extend_from_slice(&buf[..n]);
            }
            let head = String::from_utf8(request).unwrap();
            assert!(head.starts_with(&format!("{method} /.well-known/beholder-lab/simulate{suffix} HTTP/1.1")));
            assert!(head.to_ascii_lowercase().contains("x-beholder-lab-run: current"), "{head}");
            assert!(!head.contains("private"));
            if reply {
                socket.write_all(b"HTTP/1.1 200 OK\r\nx-beholder-lab-run: current\r\nx-beholder-lab-receipt: original\r\nContent-Length: 2\r\n\r\n{}").await.unwrap();
            }
        }
    });
    let url = "http://demo.invalid/shop/submit";
    let lookup = || client.get(format!("{url}/status?private")).header("x-beholder-lab-run", "private").send();
    assert_eq!(lookup().await.unwrap().status(), 403);
    assert_eq!(client.post(url).send().await.unwrap().status(), 502);
    assert_eq!(lookup().await.unwrap().status(), 502);
    assert_eq!(stats.guard.recovered_receipt("current"), None);
    let response = lookup().await.unwrap();
    assert_eq!(stats.guard.interrupted_lookups("current"), 1);
    assert_eq!(response.status(), 200);
    assert!(!response.headers().contains_key("x-beholder-lab-receipt"));
    assert!(!response.headers().contains_key("x-beholder-lab-run"));
    assert_eq!(stats.guard.simulation_status(), Some(502));
    assert_eq!(stats.guard.simulation_receipt("current"), None);
    assert_eq!(stats.guard.recovered_receipt("other"), None);
    assert_eq!(stats.guard.recovered_receipt("current").as_deref(), Some("original"));
    assert_eq!(client.post(url).send().await.unwrap().status(), 403);
    assert_eq!(stats.guard.take_hits(), ["POST /shop/submit"]);
    server.await.unwrap();
    handle.stop().await;
}

#[tokio::test]
async fn the_mocks_of_a_run_answer_before_the_guard_refuses() {
    let stats = Arc::new(bh_proxy::HostStats::default());
    stats.guard.set(vec![bh_proxy::GuardRule { method: "POST".into(), path: "/*order*".into(), host: None }]);
    let mock: bh_proxy::Mock = serde_json::from_value(serde_json::json!({ "id": "created", "method": "POST", "path": "/orders", "status": 201, "body": { "id": 7 } })).unwrap();
    stats.data.only("Orders", vec![mock]).unwrap();
    let ca = bh_ca::generate_ca().unwrap();
    let handle = bh_proxy::start_mitm_with_stats(
        0,
        &ca,
        2_000_000,
        Arc::new(bh_core::RecordingSink::default()),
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

    let mocked = client.post("http://shop.invalid/orders").body("{}").send().await.unwrap();
    assert_eq!(mocked.status(), 201);
    assert!(stats.guard.take_hits().is_empty());
    let other = client.post("http://shop.invalid/orders/9").body("{}").send().await.unwrap();
    assert_eq!(other.status(), 403);
    assert_eq!(stats.guard.take_hits(), ["POST /orders/9"]);
    handle.stop().await;
}
