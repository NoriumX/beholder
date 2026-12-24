use hudsucker::certificate_authority::CertificateAuthority;
use hudsucker::hyper::http::uri::Authority;
use hudsucker::rcgen::{Certificate, CertificateParams, DnType, KeyPair, SerialNumber};
use hudsucker::rustls::crypto::aws_lc_rs;
use hudsucker::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use hudsucker::rustls::ServerConfig;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DAY: u64 = 24 * 60 * 60;
const LEAF_LIFETIME: Duration = Duration::from_secs(90 * DAY);
const BACKDATE: Duration = Duration::from_secs(DAY);
const CACHE_CAPACITY: usize = 1_000;

pub struct LeafAuthority {
    key_pair: KeyPair,
    ca_cert: Certificate,
    cache: Mutex<HashMap<Authority, Arc<ServerConfig>>>,
    serial: AtomicU64,
}

impl LeafAuthority {
    pub fn new(key_pair: KeyPair, ca_cert: Certificate) -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self {
            key_pair,
            ca_cert,
            cache: Mutex::default(),
            serial: AtomicU64::new(seed),
        }
    }

    fn server_config(&self, authority: &Authority) -> ServerConfig {
        let mut params = CertificateParams::new(vec![authority.host().to_string()])
            .expect("host is not a valid certificate name");
        params.serial_number = Some(SerialNumber::from(
            self.serial.fetch_add(1, Ordering::Relaxed),
        ));
        let not_before = SystemTime::now() - BACKDATE;
        params.not_before = not_before.into();
        params.not_after = (not_before + LEAF_LIFETIME).into();
        params
            .distinguished_name
            .push(DnType::CommonName, authority.host());

        let cert = params
            .signed_by(&self.key_pair, &self.ca_cert, &self.key_pair)
            .expect("failed to sign certificate");
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(self.key_pair.serialize_der()));

        let mut config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("failed to set protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert.into()], key)
            .expect("failed to build server config");
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        config
    }
}

impl CertificateAuthority for LeafAuthority {
    async fn gen_server_config(&self, authority: &Authority) -> Arc<ServerConfig> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(config) = cache.get(authority) {
            return config.clone();
        }
        if cache.len() >= CACHE_CAPACITY {
            cache.clear();
        }
        let config = Arc::new(self.server_config(authority));
        cache.insert(authority.clone(), config.clone());
        config
    }
}
