use hudsucker::rcgen;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName};
use tokio_rustls::{TlsAcceptor, TlsConnector};

async fn spawn_localhost_tls_server() -> (u16, Vec<u8>, tokio::task::JoinHandle<()>) {
    let key_pair = rcgen::KeyPair::generate().unwrap();
    let params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap();
    let cert = params.self_signed(&key_pair).unwrap();
    let cert_der = cert.der().to_vec();

    let server_config = rustls::ServerConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(cert_der.clone())],
        PrivatePkcs8KeyDer::from(key_pair.serialize_der()).into(),
    )
    .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(server_config));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut tls = acceptor.accept(stream).await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = tls.read(&mut buf).await;
    });
    (port, cert_der, task)
}

fn client_trusting_only(cert_der: &[u8]) -> TlsConnector {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from(cert_der.to_vec())).unwrap();
    let config = rustls::ClientConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

async fn connect_tunnel(proxy_port: u16, host: &str, port: u16) -> tokio::net::TcpStream {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", proxy_port))
        .await
        .unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).await.unwrap();
        assert!(n > 0, "proxy closed connection during CONNECT");
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf);
    assert!(head.starts_with("HTTP/1.1 200"), "connect failed: {head}");
    stream
}

#[tokio::test]
async fn bypassed_host_relays_real_certificate() {
    let (server_port, cert_der, server) = spawn_localhost_tls_server().await;

    let ca = bh_ca::generate_ca().unwrap();
    let sink = Arc::new(bh_core::RecordingSink::default());
    let handle = bh_proxy::start_mitm(
        0,
        &ca,
        2_000_000,
        sink.clone(),
        bh_proxy::MetroBypass {
            port: 8081,
            enabled: false,
        },
        vec!["localhost".to_string()],
        Default::default(),
    )
    .await
    .unwrap();

    let tunnel = connect_tunnel(handle.port, "localhost", server_port).await;
    let mut tls = client_trusting_only(&cert_der)
        .connect(ServerName::try_from("localhost").unwrap(), tunnel)
        .await
        .unwrap();

    let peer = tls
        .get_ref()
        .1
        .peer_certificates()
        .unwrap()
        .first()
        .unwrap();
    assert_eq!(peer.as_ref(), cert_der.as_slice());
    tls.shutdown().await.unwrap();
    server.await.unwrap();

    handle.stop().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let events = sink.events.lock().unwrap();
    assert!(
        events.is_empty(),
        "expected no events for bypassed tunnel, got {}",
        events.len()
    );
}

#[tokio::test]
async fn non_bypassed_host_is_intercepted() {
    let (server_port, cert_der, _server) = spawn_localhost_tls_server().await;

    let ca = bh_ca::generate_ca().unwrap();
    let sink = Arc::new(bh_core::RecordingSink::default());
    let handle = bh_proxy::start_mitm(
        0,
        &ca,
        2_000_000,
        sink.clone(),
        bh_proxy::MetroBypass {
            port: 8081,
            enabled: false,
        },
        Vec::new(),
        Default::default(),
    )
    .await
    .unwrap();

    let tunnel = connect_tunnel(handle.port, "localhost", server_port).await;
    let result = client_trusting_only(&cert_der)
        .connect(ServerName::try_from("localhost").unwrap(), tunnel)
        .await;

    let err = result.err().expect("expected interception to break trust");
    assert!(
        err.to_string().contains("UnknownIssuer"),
        "expected unknown-issuer failure, got: {err}"
    );

    handle.stop().await;
}

async fn start_with_rules(
    rules: bh_proxy::SharedHostRules,
) -> (bh_proxy::ProxyHandle, Arc<bh_core::RecordingSink>) {
    let ca = bh_ca::generate_ca().unwrap();
    let sink = Arc::new(bh_core::RecordingSink::default());
    let handle = bh_proxy::start_mitm_with_rules(
        0,
        &ca,
        2_000_000,
        sink.clone(),
        bh_proxy::MetroBypass {
            port: 8081,
            enabled: false,
        },
        rules,
        Default::default(),
    )
    .await
    .unwrap();
    (handle, sink)
}

#[tokio::test]
async fn bypass_rule_added_while_running_applies_to_the_next_tunnel() {
    let (server_port, cert_der, server) = spawn_localhost_tls_server().await;
    let rules = bh_proxy::SharedHostRules::default();
    let (handle, _sink) = start_with_rules(rules.clone()).await;

    rules.write().unwrap().bypass = vec!["localhost".to_string()];

    let tunnel = connect_tunnel(handle.port, "localhost", server_port).await;
    let mut tls = client_trusting_only(&cert_der)
        .connect(ServerName::try_from("localhost").unwrap(), tunnel)
        .await
        .unwrap();
    tls.shutdown().await.unwrap();
    server.await.unwrap();
    handle.stop().await;
}

#[tokio::test]
async fn blocked_host_is_refused_without_reaching_upstream() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server_port = listener.local_addr().unwrap().port();
    let rules = bh_proxy::SharedHostRules::default();
    rules.write().unwrap().block = vec!["localhost".to_string()];
    let (handle, sink) = start_with_rules(rules).await;

    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", handle.port))
        .await
        .unwrap();
    let req = format!("CONNECT localhost:{server_port} HTTP/1.1\r\nHost: localhost:{server_port}\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 1024];
    let n = stream.read(&mut buf).await.unwrap();
    let head = String::from_utf8_lossy(&buf[..n]);
    assert!(head.starts_with("HTTP/1.1 403"), "expected 403, got: {head}");

    let reached = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
    assert!(reached.is_err(), "blocked host must not be dialed");

    handle.stop().await;
    assert!(sink.events.lock().unwrap().is_empty());
}

async fn start_with_stats(
    rules: bh_proxy::SharedHostRules,
    stats: Arc<bh_proxy::HostStats>,
) -> (bh_proxy::ProxyHandle, Arc<bh_core::RecordingSink>) {
    let ca = bh_ca::generate_ca().unwrap();
    let sink = Arc::new(bh_core::RecordingSink::default());
    let handle = bh_proxy::start_mitm_with_stats(
        0,
        &ca,
        2_000_000,
        sink.clone(),
        bh_proxy::MetroBypass {
            port: 8081,
            enabled: false,
        },
        rules,
        stats,
        Default::default(),
    )
    .await
    .unwrap();
    (handle, sink)
}

async fn relayed_real_certificate(proxy_port: u16) -> bool {
    let (server_port, cert_der, server) = spawn_localhost_tls_server().await;
    let tunnel = connect_tunnel(proxy_port, "localhost", server_port).await;
    let result = client_trusting_only(&cert_der)
        .connect(ServerName::try_from("localhost").unwrap(), tunnel)
        .await;
    match result {
        Ok(mut tls) => {
            tls.shutdown().await.unwrap();
            server.await.unwrap();
            true
        }
        Err(_) => {
            server.abort();
            false
        }
    }
}

async fn connect_status(proxy_port: u16, host: &str, port: u16) -> String {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", proxy_port))
        .await
        .unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 1024];
    let n = stream.read(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

#[tokio::test]
async fn enabled_skip_rule_relays_the_host_and_counts_the_hit() {
    let rules = bh_proxy::SharedHostRules::default();
    rules.write().unwrap().skip = vec!["LOCALHOST".to_string()];
    let stats = Arc::new(bh_proxy::HostStats::default());
    let (handle, sink) = start_with_stats(rules, stats.clone()).await;

    assert!(relayed_real_certificate(handle.port).await);
    assert_eq!(stats.hits("localhost"), 1);

    handle.stop().await;
    assert!(sink.events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn host_without_an_enabled_rule_is_captured_and_not_counted() {
    let rules = bh_proxy::SharedHostRules::default();
    let stats = Arc::new(bh_proxy::HostStats::default());
    let (handle, _sink) = start_with_stats(rules, stats.clone()).await;

    assert!(!relayed_real_certificate(handle.port).await);
    assert_eq!(stats.hits("localhost"), 0);

    handle.stop().await;
}

#[tokio::test]
async fn skip_rule_removed_while_running_captures_the_next_tunnel() {
    let rules = bh_proxy::SharedHostRules::default();
    rules.write().unwrap().skip = vec!["localhost".to_string()];
    let (handle, _sink) = start_with_stats(rules.clone(), Default::default()).await;

    assert!(relayed_real_certificate(handle.port).await);
    rules.write().unwrap().skip.clear();
    assert!(!relayed_real_certificate(handle.port).await);

    handle.stop().await;
}

#[tokio::test]
async fn tls_bypass_only_host_is_relayed_but_not_counted() {
    let rules = bh_proxy::SharedHostRules::default();
    rules.write().unwrap().bypass = vec!["localhost".to_string()];
    let stats = Arc::new(bh_proxy::HostStats::default());
    let (handle, _sink) = start_with_stats(rules, stats.clone()).await;

    assert!(relayed_real_certificate(handle.port).await);
    assert_eq!(stats.hits("localhost"), 0);

    handle.stop().await;
}

#[tokio::test]
async fn block_rule_returns_403_counts_hits_and_beats_skip() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server_port = listener.local_addr().unwrap().port();
    let rules = bh_proxy::SharedHostRules::default();
    {
        let mut guard = rules.write().unwrap();
        guard.skip = vec!["localhost".to_string()];
        guard.block = vec!["localhost".to_string()];
    }
    let stats = Arc::new(bh_proxy::HostStats::default());
    let (handle, _sink) = start_with_stats(rules.clone(), stats.clone()).await;

    let first = connect_status(handle.port, "localhost", server_port).await;
    let second = connect_status(handle.port, "localhost", server_port).await;
    assert!(first.starts_with("HTTP/1.1 403"), "got: {first}");
    assert!(second.starts_with("HTTP/1.1 403"), "got: {second}");
    assert_eq!(stats.hits("localhost"), 2);

    let reached = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
    assert!(reached.is_err(), "blocked host must not be dialed");

    rules.write().unwrap().block.clear();
    assert!(relayed_real_certificate(handle.port).await);
    assert_eq!(stats.hits("localhost"), 3);

    handle.stop().await;
}

#[tokio::test]
async fn counters_start_from_zero_after_reset() {
    let rules = bh_proxy::SharedHostRules::default();
    rules.write().unwrap().skip = vec!["localhost".to_string()];
    let stats = Arc::new(bh_proxy::HostStats::default());
    let (handle, _sink) = start_with_stats(rules, stats.clone()).await;

    assert!(relayed_real_certificate(handle.port).await);
    assert_eq!(stats.hits("localhost"), 1);
    stats.reset();
    assert_eq!(stats.hits("localhost"), 0);

    handle.stop().await;
}

#[tokio::test]
async fn host_whose_tunnels_never_complete_is_reported_after_the_age() {
    let rules = bh_proxy::SharedHostRules::default();
    let stats = Arc::new(bh_proxy::HostStats::with_failing_age(Duration::from_millis(300)));
    let (handle, _sink) = start_with_stats(rules.clone(), stats.clone()).await;

    for _ in 0..2 {
        assert!(!relayed_real_certificate(handle.port).await);
    }
    let current = rules.read().unwrap().clone();
    assert!(stats.suspected_cert_rejections(&current).is_empty());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(stats.suspected_cert_rejections(&current), vec!["localhost"]);

    rules.write().unwrap().skip = vec!["localhost".to_string()];
    let current = rules.read().unwrap().clone();
    assert!(stats.suspected_cert_rejections(&current).is_empty());

    handle.stop().await;
}
