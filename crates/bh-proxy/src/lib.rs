mod authority;
pub mod data;
pub mod decode;
pub mod guard;
pub mod handler;
pub mod mocks;
pub mod stats;
pub mod ws;

use authority::LeafAuthority;
use bh_ca::Ca;
use bh_core::Route;
use bh_core::share::ShareRouting;
use bh_core::TrafficSink;
use handler::RecordingHttpHandler;
use hudsucker::rcgen::{CertificateParams, KeyPair};
use hudsucker::rustls::crypto::aws_lc_rs;
use hudsucker::Proxy;
use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use thiserror::Error;
pub use data::{DataReport, DataSession, Unknown};
pub use guard::{GuardRule, RequestGuard};
pub use mocks::{ActiveMock, Mock, Reply};
pub use stats::HostStats;
use ws::RecordingWsHandler;

#[derive(Clone, Copy)]
pub struct MetroBypass {
    pub port: u16,
    pub enabled: bool,
}

#[derive(Debug, Default)]
pub struct ActiveRoutes {
    pub routes: Vec<Route>,
    pub enabled: HashSet<String>,
    pub share: Option<ShareRouting>,
    pub mocks: Vec<ActiveMock>,
}

pub type SharedRoutes = Arc<RwLock<ActiveRoutes>>;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct HostRules {
    pub bypass: Vec<String>,
    pub skip: Vec<String>,
    pub block: Vec<String>,
}

pub type SharedHostRules = Arc<RwLock<HostRules>>;

pub fn host_matches(pattern: &str, host: &str) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    let host = host.to_ascii_lowercase();
    match pattern.strip_prefix("*.") {
        Some(suffix) => host
            .strip_suffix(suffix)
            .is_some_and(|rest| rest.ends_with('.')),
        None => !pattern.is_empty() && pattern == host,
    }
}

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("bind failed: {0}")]
    Bind(String),
    #[error("ca setup failed: {0}")]
    Ca(String),
    #[error("proxy build failed: {0}")]
    Build(String),
}

pub struct ProxyHandle {
    pub port: u16,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    join: tokio::task::JoinHandle<Result<(), hudsucker::Error>>,
}

impl ProxyHandle {
    pub async fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        let mut join = self.join;
        tokio::select! {
            _ = &mut join => {}
            _ = tokio::time::sleep(std::time::Duration::from_millis(300)) => {
                join.abort();
                let _ = join.await;
            }
        }
    }
}

pub async fn start_mitm(
    port: u16,
    ca: &Ca,
    body_cap: usize,
    sink: Arc<dyn TrafficSink>,
    metro: MetroBypass,
    tls_bypass_hosts: Vec<String>,
    routes: SharedRoutes,
) -> Result<ProxyHandle, ProxyError> {
    let rules = Arc::new(RwLock::new(HostRules {
        bypass: tls_bypass_hosts,
        skip: Vec::new(),
        block: Vec::new(),
    }));
    start_mitm_with_rules(port, ca, body_cap, sink, metro, rules, routes).await
}

pub async fn start_mitm_with_rules(
    port: u16,
    ca: &Ca,
    body_cap: usize,
    sink: Arc<dyn TrafficSink>,
    metro: MetroBypass,
    host_rules: SharedHostRules,
    routes: SharedRoutes,
) -> Result<ProxyHandle, ProxyError> {
    start_mitm_with_stats(
        port,
        ca,
        body_cap,
        sink,
        metro,
        host_rules,
        Arc::new(HostStats::default()),
        routes,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn start_mitm_with_stats(
    port: u16,
    ca: &Ca,
    body_cap: usize,
    sink: Arc<dyn TrafficSink>,
    metro: MetroBypass,
    host_rules: SharedHostRules,
    host_stats: Arc<HostStats>,
    routes: SharedRoutes,
) -> Result<ProxyHandle, ProxyError> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))
        .await
        .map_err(|e| ProxyError::Bind(e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| ProxyError::Bind(e.to_string()))?
        .port();

    let key_pair = KeyPair::from_pem(&ca.key_pem).map_err(|e| ProxyError::Ca(e.to_string()))?;
    let ca_cert = CertificateParams::from_ca_cert_pem(&ca.cert_pem)
        .map_err(|e| ProxyError::Ca(e.to_string()))?
        .self_signed(&key_pair)
        .map_err(|e| ProxyError::Ca(e.to_string()))?;
    let authority = LeafAuthority::new(key_pair, ca_cert);

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let (run, routes) = host_stats.guard.capture_routes(routes)?;
    let mut handler = RecordingHttpHandler::new(sink.clone(), body_cap, metro, host_rules, host_stats, routes);
    handler.run = run;
    let proxy = Proxy::builder()
        .with_listener(listener)
        .with_ca(authority)
        .with_rustls_client(aws_lc_rs::default_provider())
        .with_http_handler(handler)
        .with_websocket_handler(RecordingWsHandler::new(sink, body_cap, metro))
        .with_graceful_shutdown(async {
            let _ = rx.await;
        })
        .build()
        .map_err(|e| ProxyError::Build(e.to_string()))?;

    let join = tokio::spawn(proxy.start());
    Ok(ProxyHandle {
        port,
        shutdown: Some(tx),
        join,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn starts_on_random_port_and_stops() {
        let ca = bh_ca::generate_ca().unwrap();
        let sink = Arc::new(bh_core::RecordingSink::default());
        let handle = start_mitm(
            0,
            &ca,
            1000,
            sink,
            MetroBypass {
                port: 8081,
                enabled: false,
            },
            Vec::new(),
            SharedRoutes::default(),
        )
        .await
        .unwrap();
        assert!(handle.port > 0);
        handle.stop().await;
    }
}
