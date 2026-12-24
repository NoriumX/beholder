use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls;
use tokio_rustls::rustls::client::danger::ServerCertVerifier;
use tokio_rustls::rustls::client::WebPkiServerVerifier;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::TlsConnector;

const DAY: u64 = 24 * 60 * 60;

#[tokio::test]
async fn intercepted_certificate_stays_within_the_browser_lifetime_limit() {
    let ca = bh_ca::generate_ca().unwrap();
    let handle = bh_proxy::start_mitm(
        0,
        &ca,
        2_000_000,
        Arc::new(bh_core::RecordingSink::default()),
        bh_proxy::MetroBypass {
            port: 8081,
            enabled: false,
        },
        Vec::new(),
        Default::default(),
    )
    .await
    .unwrap();

    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", handle.port))
        .await
        .unwrap();
    stream
        .write_all(b"CONNECT example.test:443 HTTP/1.1\r\nHost: example.test:443\r\n\r\n")
        .await
        .unwrap();
    let mut head = [0u8; 1024];
    let n = stream.read(&mut head).await.unwrap();
    assert!(head[..n].starts_with(b"HTTP/1.1 200"));

    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(ca.cert_pem.as_bytes()).unwrap())
        .unwrap();
    let roots = Arc::new(roots);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots.clone())
        .with_no_client_auth();
    let name = ServerName::try_from("example.test").unwrap();
    let tls = TlsConnector::from(Arc::new(config))
        .connect(name.clone(), stream)
        .await
        .unwrap();
    let leaf = tls.get_ref().1.peer_certificates().unwrap()[0].clone();

    let verifier = WebPkiServerVerifier::builder_with_provider(roots, provider)
        .build()
        .unwrap();
    let later = UnixTime::since_unix_epoch(
        Duration::from_secs(UnixTime::now().as_secs() + 100 * DAY),
    );
    assert!(verifier
        .verify_server_cert(&leaf, &[], &name, &[], later)
        .is_err());

    handle.stop().await;
}
