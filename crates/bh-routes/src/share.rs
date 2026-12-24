use crate::device::{self, is_device_key};
use crate::routes::Health;
use crate::share_cache::{self, Loaded};
use bh_core::share::{
    self, classify_join, classify_response, client_name, join_step, parse_share_link, transition,
    DenyReason, EndReason, Held, JoinAnswer, JoinCall, JoinStep, LinkError, Manifest, Observation,
    Reach, ShareEndpoint, ShareLink, ShareRouting, ShareState, CLIENT_ID_HEADER,
    CLIENT_NAME_HEADER, DEVICE_KEY_HEADER, DEVICE_NAME_MAX, JOIN_PATH, MANIFEST_BODY_CAP,
    MANIFEST_PATH, SHARE_HEADER,
};
use bh_proxy::SharedRoutes;
use serde::Serialize;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const POLL_INTERVAL: Duration = Duration::from_secs(15);
pub const JOIN_POLL_INTERVAL: Duration = Duration::from_secs(2);
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(3);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);
const JOIN_BODY_CAP: usize = 4 * 1024;

static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();

fn client() -> Option<&'static reqwest::Client> {
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .pool_max_idle_per_host(0)
                .build()
                .ok()
        })
        .as_ref()
}

#[derive(Clone, PartialEq, Eq)]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub device_name: String,
    pub device_key: Option<String>,
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("device_name", &self.device_name)
            .field(
                "device_key",
                &self.device_key.as_deref().map(device::mask_device_key),
            )
            .finish()
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn random_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    hasher.write_u32(std::process::id());
    hasher.finish()
}

pub fn new_uuid() -> String {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&random_u64().to_le_bytes());
    bytes[8..].copy_from_slice(&random_u64().to_le_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

pub fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

fn machine_name() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_default()
}

pub fn device_name(raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).collect();
    let name: String = cleaned.trim().chars().take(DEVICE_NAME_MAX).collect();
    let name = name.trim().to_string();
    if name.is_empty() {
        "Beholder".to_string()
    } else {
        name
    }
}

pub fn load_identity(dir: &Path) -> Identity {
    let path = dir.join("client-id");
    let id = std::fs::read_to_string(&path)
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| is_uuid(text))
        .unwrap_or_else(|| {
            let id = new_uuid();
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&path, &id);
            id
        });
    let machine = machine_name();
    Identity {
        id,
        name: client_name(&machine),
        device_name: device_name(&machine),
        device_key: bh_config::load_share(dir)
            .ok()
            .and_then(|share| share.device_key)
            .filter(|key| is_device_key(key)),
    }
}

pub fn ensure_device_key(dir: &Path) -> Result<String, ShareFailure> {
    let mut generated = None;
    let (config, _) = bh_config::update_share(dir, |config| {
        if !config.device_key.as_deref().is_some_and(is_device_key) {
            generated = device::generate_device_key();
            config.device_key = generated.clone();
        }
    })
    .map_err(ShareFailure::config)?;
    config
        .device_key
        .filter(|key| is_device_key(key))
        .ok_or_else(|| ShareFailure::config("could not create a device key"))
}

struct Reply {
    status: u16,
    share: Option<String>,
    date: Option<String>,
    body: Vec<u8>,
    too_large: bool,
}

fn describe(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "timed out".into()
    } else if error.is_connect() {
        "connection failed".into()
    } else {
        "request failed".into()
    }
}

struct Call<'a> {
    post: Option<String>,
    path: &'a str,
    timeout: Duration,
    cap: usize,
}

async fn request(
    endpoint: &ShareEndpoint,
    identity: &Identity,
    call: Call<'_>,
) -> Result<Reply, String> {
    let client = client().ok_or_else(|| "http client unavailable".to_string())?;
    let url = format!("{}{}", endpoint.root_url(), call.path);
    let mut builder = match call.post {
        Some(_) => client.post(url),
        None => client.get(url),
    }
    .timeout(call.timeout)
    .header(CLIENT_ID_HEADER, &identity.id)
    .header(CLIENT_NAME_HEADER, &identity.name);
    if let Some(key) = identity
        .device_key
        .as_deref()
        .and_then(|key| reqwest::header::HeaderValue::from_str(key).ok())
    {
        let mut key = key;
        key.set_sensitive(true);
        builder = builder.header(DEVICE_KEY_HEADER, key);
    }
    if let Some(body) = call.post {
        builder = builder
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body);
    }
    let mut response = builder.send().await.map_err(|e| describe(&e))?;
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let (status, share, date) = (response.status().as_u16(), header(SHARE_HEADER), header("date"));
    let mut body = Vec::new();
    let mut too_large = false;
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > call.cap {
                    too_large = true;
                    break;
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) => return Err(describe(&e)),
        }
    }
    Ok(Reply {
        status,
        share,
        date,
        body,
        too_large,
    })
}

fn get(path: &str, timeout: Duration, cap: usize) -> Call<'_> {
    Call {
        post: None,
        path,
        timeout,
        cap,
    }
}

pub async fn fetch_observation(endpoint: &ShareEndpoint, identity: &Identity) -> Observation {
    let local = now_ms();
    match request(endpoint, identity, get(MANIFEST_PATH, MANIFEST_TIMEOUT, MANIFEST_BODY_CAP)).await {
        Err(reason) => Observation::Failure {
            reason,
            unsupported: false,
        },
        Ok(reply) if reply.too_large => Observation::Failure {
            reason: "manifest is larger than 64 KiB".into(),
            unsupported: false,
        },
        Ok(reply) => classify_response(
            reply.status,
            reply.share.as_deref(),
            &reply.body,
            reply.date.as_deref(),
            local,
        ),
    }
}

pub async fn join_call(
    endpoint: &ShareEndpoint,
    identity: &Identity,
    share_id: &str,
    post: bool,
) -> JoinAnswer {
    let Some(key) = identity.device_key.as_deref() else {
        return JoinAnswer::Failure("no device key".into());
    };
    let body = post.then(|| {
        serde_json::json!({ "deviceKey": key, "name": identity.device_name }).to_string()
    });
    let call = Call {
        post: body,
        path: JOIN_PATH,
        timeout: MANIFEST_TIMEOUT,
        cap: JOIN_BODY_CAP,
    };
    match request(endpoint, identity, call).await {
        Err(reason) => JoinAnswer::Failure(reason),
        Ok(reply) if reply.too_large => JoinAnswer::Failure("answer is too large".into()),
        Ok(reply) => classify_join(
            if post { JoinCall::Post } else { JoinCall::Get },
            reply.status,
            reply.share.as_deref(),
            share_id,
            &reply.body,
        ),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShareRouteStatus {
    pub id: String,
    pub path_prefix: String,
    pub health: Option<Health>,
}

async fn probe_route(
    endpoint: &ShareEndpoint,
    identity: &Identity,
    base_path: &str,
    prefix: &str,
    health: Option<&str>,
) -> Health {
    let path = format!("{base_path}{prefix}{}", health.unwrap_or(""));
    match request(endpoint, identity, get(&path, HEALTH_TIMEOUT, 0)).await {
        Ok(reply) if reply.share.is_some() && !matches!(reply.status, 401 | 403 | 502) => Health::Up,
        _ => Health::Down,
    }
}

async fn probe_gateway(
    endpoint: &ShareEndpoint,
    identity: &Identity,
    gateway: &share::Gateway,
) -> Vec<ShareRouteStatus> {
    let mut probes = tokio::task::JoinSet::new();
    for (index, route) in gateway.routes.iter().enumerate() {
        let (endpoint, identity) = (endpoint.clone(), identity.clone());
        let (base, prefix, health) = (
            gateway.base_path.clone(),
            route.path_prefix.clone(),
            route.health.clone(),
        );
        probes.spawn(async move {
            (
                index,
                probe_route(&endpoint, &identity, &base, &prefix, health.as_deref()).await,
            )
        });
    }
    let mut results = vec![Health::Down; gateway.routes.len()];
    while let Some(done) = probes.join_next().await {
        if let Ok((index, health)) = done {
            results[index] = health;
        }
    }
    gateway
        .routes
        .iter()
        .zip(results)
        .map(|(route, health)| ShareRouteStatus {
            id: route.id.clone(),
            path_prefix: route.path_prefix.clone(),
            health: Some(health),
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ShareFailure {
    InvalidLink { message: String },
    NotPrivate { message: String },
    NotReachable { message: String },
    Ended { message: String },
    Unsupported { message: String },
    Busy { message: String },
    Config { message: String },
}

impl ShareFailure {
    pub fn config(message: impl ToString) -> Self {
        ShareFailure::Config {
            message: message.to_string(),
        }
    }
}

impl From<LinkError> for ShareFailure {
    fn from(error: LinkError) -> Self {
        let message = error.to_string();
        match error {
            LinkError::Shape => ShareFailure::InvalidLink { message },
            LinkError::NotPrivate => ShareFailure::NotPrivate { message },
        }
    }
}

fn failure_from(observation: Observation) -> ShareFailure {
    match observation {
        Observation::Gone(EndReason::Expired) => ShareFailure::Ended {
            message: "This share has ended".into(),
        },
        Observation::Gone(EndReason::Stopped) => ShareFailure::Ended {
            message: "This link no longer works. Ask your teammate for a new one".into(),
        },
        Observation::Denied(_) => ShareFailure::NotReachable {
            message: "Can't reach the shared environment (not approved)".into(),
        },
        Observation::Failure {
            reason,
            unsupported: true,
        } => ShareFailure::Unsupported { message: reason },
        Observation::Failure { reason, .. } => ShareFailure::NotReachable {
            message: format!("Can't reach the shared environment ({reason})"),
        },
        Observation::Manifest { .. } => ShareFailure::NotReachable {
            message: "Unexpected answer".into(),
        },
    }
}

fn join_failure(answer: JoinAnswer) -> ShareFailure {
    match answer {
        JoinAnswer::Gone(EndReason::Expired) => ShareFailure::Ended {
            message: "This share has ended".into(),
        },
        JoinAnswer::Gone(EndReason::Stopped) => ShareFailure::Ended {
            message: "This link no longer works. Ask your teammate for a new one".into(),
        },
        JoinAnswer::TooMany => ShareFailure::Busy {
            message: "The host has too many requests waiting. Try again in a minute".into(),
        },
        JoinAnswer::Failure(reason) => ShareFailure::NotReachable {
            message: format!("Can't reach the shared environment ({reason})"),
        },
        _ => ShareFailure::NotReachable {
            message: "Unexpected answer".into(),
        },
    }
}

pub async fn fetch_for_join(
    endpoint: &ShareEndpoint,
    identity: &Identity,
) -> Result<Held, ShareFailure> {
    match fetch_observation(endpoint, identity).await {
        Observation::Manifest { manifest, offset_ms } => {
            let held = Held { manifest, offset_ms };
            if held.expired_at(now_ms()) {
                return Err(failure_from(Observation::Gone(EndReason::Expired)));
            }
            Ok(held)
        }
        other => Err(failure_from(other)),
    }
}

pub fn parse_link(text: &str) -> Result<ShareLink, ShareFailure> {
    parse_share_link(text).map_err(ShareFailure::from)
}

fn reach_name(secure: bool) -> &'static str {
    if secure {
        Reach::Internet.as_str()
    } else {
        Reach::Lan.as_str()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewGateway {
    pub country: String,
    pub routes: Vec<ShareRouteStatus>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharePreview {
    pub name: String,
    pub description: String,
    pub host: String,
    pub address: String,
    pub reach: &'static str,
    pub expires_at_ms: i64,
    pub remaining_ms: i64,
    pub gateways: Vec<PreviewGateway>,
}

pub async fn preview(link: &ShareLink, identity: &Identity) -> Result<SharePreview, ShareFailure> {
    let endpoint = link.endpoint();
    let held = fetch_for_join(&endpoint, identity).await?;
    let manifest = &held.manifest;
    let gateways = manifest
        .gateways
        .iter()
        .map(|gateway| PreviewGateway {
            country: gateway.country.clone(),
            routes: gateway
                .routes
                .iter()
                .map(|route| ShareRouteStatus {
                    id: route.id.clone(),
                    path_prefix: route.path_prefix.clone(),
                    health: None,
                })
                .collect(),
        })
        .collect();
    Ok(SharePreview {
        name: manifest.name.clone(),
        description: manifest.description.clone(),
        host: manifest.host.clone(),
        address: endpoint.masked(),
        reach: reach_name(endpoint.secure),
        expires_at_ms: manifest.expires_at_ms,
        remaining_ms: held.remaining_ms(now_ms()),
        gateways,
    })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JoinStatus {
    pub state: &'static str,
    pub name: String,
    pub host: String,
    pub reach: &'static str,
    pub code: String,
    pub deny_reason: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ShareStatus {
    pub joined: bool,
    pub config_error: Option<String>,
    pub state: Option<&'static str>,
    pub end_reason: Option<&'static str>,
    pub deny_reason: Option<&'static str>,
    pub reason: Option<String>,
    pub enabled: bool,
    pub country: Option<String>,
    pub countries: Vec<String>,
    pub name: String,
    pub description: String,
    pub host: String,
    pub address: String,
    pub reach: Option<&'static str>,
    pub expires_at_ms: Option<i64>,
    pub remaining_ms: Option<i64>,
    pub routes: Vec<ShareRouteStatus>,
    pub join: Option<JoinStatus>,
}

#[derive(Clone, Default)]
struct Display {
    name: String,
    description: String,
    host: String,
}

struct Active {
    endpoint: ShareEndpoint,
    country: Option<String>,
    enabled: bool,
    state: ShareState,
    display: Display,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Waiting,
    Denied(DenyReason),
}

struct Attempt {
    id: u64,
    link: ShareLink,
    country: Option<String>,
    share_id: String,
    display: Display,
    started_ms: i64,
    outcome: Outcome,
}

#[derive(Default)]
struct Inner {
    identity: Option<Identity>,
    cache_dir: Option<PathBuf>,
    active: Option<Active>,
    attempt: Option<Attempt>,
    attempts: u64,
    config_error: Option<String>,
    generation: u64,
    version: u64,
}

pub struct ShareManager {
    table: SharedRoutes,
    inner: Mutex<Inner>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JoinStart {
    Approved(Held),
    Waiting(u64),
    Denied,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JoinProgress {
    Waiting,
    Approved {
        link: ShareLink,
        country: Option<String>,
        held: Box<Held>,
    },
    Denied(DenyReason),
    Stale,
}

fn display_of(manifest: &Manifest) -> Display {
    Display {
        name: manifest.name.clone(),
        description: manifest.description.clone(),
        host: manifest.host.clone(),
    }
}

impl Inner {
    fn bump(&mut self) {
        self.generation += 1;
        self.version += 1;
    }
}

impl ShareManager {
    pub fn new(table: SharedRoutes) -> Self {
        ShareManager {
            table,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn sync_table(&self, inner: &Inner) {
        let routing = inner.active.as_ref().filter(|a| a.enabled).and_then(|a| {
            let identity = inner.identity.as_ref()?;
            ShareRouting::build(
                &a.endpoint,
                &a.state,
                a.country.as_deref(),
                &identity.id,
                &identity.name,
                identity.device_key.as_deref().unwrap_or_default(),
            )
        });
        self.table.write().unwrap_or_else(|e| e.into_inner()).share = routing;
    }

    pub fn set_identity(&self, identity: Identity) {
        let mut inner = self.lock();
        inner.identity = Some(identity);
        self.sync_table(&inner);
    }

    pub fn set_device_key(&self, key: &str) {
        let mut inner = self.lock();
        if let Some(identity) = inner.identity.as_mut() {
            if identity.device_key.as_deref() != Some(key) {
                identity.device_key = Some(key.to_string());
                self.sync_table(&inner);
            }
        }
    }

    pub fn set_cache_dir(&self, dir: PathBuf) {
        self.lock().cache_dir = Some(dir);
    }

    pub fn identity(&self) -> Option<Identity> {
        self.lock().identity.clone()
    }

    pub fn version(&self) -> u64 {
        self.lock().version
    }

    pub fn adopt(&self, link: &ShareLink, held: Held, country: Option<String>, enabled: bool) {
        let mut inner = self.lock();
        let display = display_of(&held.manifest);
        if let Some(dir) = inner.cache_dir.as_deref() {
            share_cache::store(dir, &link.endpoint(), &held, now_ms());
        }
        inner.active = Some(Active {
            endpoint: link.endpoint(),
            country,
            enabled,
            state: ShareState::Joined(held),
            display,
        });
        inner.attempt = None;
        inner.config_error = None;
        inner.bump();
        self.sync_table(&inner);
    }

    pub fn leave(&self) {
        let mut inner = self.lock();
        if let Some(dir) = inner.cache_dir.as_deref() {
            share_cache::remove(dir);
        }
        inner.active = None;
        inner.attempt = None;
        inner.config_error = None;
        inner.bump();
        self.sync_table(&inner);
    }

    pub async fn request_join(
        &self,
        link: &ShareLink,
        held: Held,
        country: Option<String>,
    ) -> Result<JoinStart, ShareFailure> {
        let identity = self
            .identity()
            .ok_or_else(|| ShareFailure::config("identity is not ready"))?;
        let endpoint = link.endpoint();
        let share_id = held.manifest.share_id.clone();
        let answer = join_call(&endpoint, &identity, &share_id, true).await;
        match answer {
            JoinAnswer::Approved => Ok(JoinStart::Approved(held)),
            JoinAnswer::Pending => {
                let id = self.begin_attempt(link, &held, country.clone(), Outcome::Waiting);
                Ok(JoinStart::Waiting(id))
            }
            JoinAnswer::Denied => {
                self.begin_attempt(link, &held, country, Outcome::Denied(DenyReason::Denied));
                Ok(JoinStart::Denied)
            }
            other => Err(join_failure(other)),
        }
    }

    fn begin_attempt(
        &self,
        link: &ShareLink,
        held: &Held,
        country: Option<String>,
        outcome: Outcome,
    ) -> u64 {
        let mut inner = self.lock();
        inner.attempts += 1;
        let id = inner.attempts;
        inner.attempt = Some(Attempt {
            id,
            link: link.clone(),
            country,
            share_id: held.manifest.share_id.clone(),
            display: display_of(&held.manifest),
            started_ms: now_ms(),
            outcome,
        });
        inner.version += 1;
        id
    }

    pub fn cancel_join(&self) {
        let mut inner = self.lock();
        if inner.attempt.take().is_some() {
            inner.version += 1;
        }
    }

    pub async fn poll_join(&self, id: u64) -> JoinProgress {
        let (link, share_id, started, identity, country) = {
            let inner = self.lock();
            match (inner.attempt.as_ref(), inner.identity.clone()) {
                (Some(a), Some(identity)) if a.id == id && a.outcome == Outcome::Waiting => (
                    a.link.clone(),
                    a.share_id.clone(),
                    a.started_ms,
                    identity,
                    a.country.clone(),
                ),
                _ => return JoinProgress::Stale,
            }
        };
        let endpoint = link.endpoint();
        let answer = join_call(&endpoint, &identity, &share_id, false).await;
        let step = join_step(started, &answer, now_ms());
        let held = match step {
            JoinStep::Approved => match fetch_for_join(&endpoint, &identity).await {
                Ok(held) => Some(held),
                Err(_) => {
                    return if now_ms() - started >= bh_core::share::JOIN_TIMEOUT_MS {
                        self.finish_attempt(id, DenyReason::Expired)
                    } else {
                        JoinProgress::Waiting
                    }
                }
            },
            _ => None,
        };
        match (step, held) {
            (JoinStep::Approved, Some(held)) => {
                let inner = self.lock();
                if inner.attempt.as_ref().map(|a| a.id) != Some(id) {
                    return JoinProgress::Stale;
                }
                JoinProgress::Approved {
                    link,
                    country,
                    held: Box::new(held),
                }
            }
            (JoinStep::Denied(reason), _) => self.finish_attempt(id, reason),
            _ => JoinProgress::Waiting,
        }
    }

    fn finish_attempt(&self, id: u64, reason: DenyReason) -> JoinProgress {
        let mut inner = self.lock();
        match inner.attempt.as_mut() {
            Some(attempt) if attempt.id == id => {
                attempt.outcome = Outcome::Denied(reason);
                inner.version += 1;
                JoinProgress::Denied(reason)
            }
            _ => JoinProgress::Stale,
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut inner = self.lock();
        if let Some(active) = inner.active.as_mut() {
            active.enabled = enabled;
        }
        inner.bump();
        self.sync_table(&inner);
    }

    pub fn set_country(&self, country: &str) -> Result<(), ShareFailure> {
        let mut inner = self.lock();
        let active = inner
            .active
            .as_mut()
            .ok_or_else(|| ShareFailure::config("not joined"))?;
        let known = active
            .state
            .held()
            .is_some_and(|h| h.manifest.gateways.iter().any(|g| g.country == country));
        if !known {
            return Err(ShareFailure::config("this share does not serve that country"));
        }
        active.country = Some(country.to_string());
        inner.bump();
        self.sync_table(&inner);
        Ok(())
    }

    pub async fn configure(&self, config: &bh_config::ShareConfig) -> bool {
        self.configure_parsed(config, parse_share_link(&config.link)).await
    }

    pub async fn configure_parsed(
        &self,
        config: &bh_config::ShareConfig,
        parsed: Result<ShareLink, LinkError>,
    ) -> bool {
        let before = self.version();
        if let Some(key) = config.device_key.as_deref().filter(|key| is_device_key(key)) {
            self.set_device_key(key);
        }
        let parsed = config.joined().then_some(parsed);
        let fetch = {
            let mut inner = self.lock();
            match parsed {
                None => {
                    if let Some(dir) = inner.cache_dir.as_deref() {
                        share_cache::remove(dir);
                    }
                    if inner.active.is_some() || inner.config_error.is_some() {
                        inner.active = None;
                        inner.config_error = None;
                        inner.bump();
                    }
                    false
                }
                Some(Err(error)) => {
                    inner.active = None;
                    inner.config_error = Some(format!("[share] link in config.toml: {error}"));
                    inner.bump();
                    false
                }
                Some(Ok(link)) => {
                    inner.config_error = None;
                    let endpoint = link.endpoint();
                    let dir = inner.cache_dir.clone();
                    let cached = |endpoint: &ShareEndpoint| match dir.as_deref() {
                        Some(dir) => share_cache::load(dir, endpoint, now_ms()),
                        None => Loaded::Absent,
                    };
                    let same = inner
                        .active
                        .as_ref()
                        .is_some_and(|a| a.endpoint == endpoint);
                    if same {
                        let needs_cache = inner.active.as_ref().is_some_and(|a| {
                            matches!(a.state, ShareState::NotReachable { held: None, .. })
                        });
                        let loaded = if needs_cache { cached(&endpoint) } else { Loaded::Absent };
                        let mut changed = false;
                        let mut refetch = false;
                        if let Some(active) = inner.active.as_mut() {
                            let country = config.country.clone().or_else(|| active.country.clone());
                            if active.enabled != config.enabled || active.country != country {
                                active.enabled = config.enabled;
                                active.country = country;
                                changed = true;
                            }
                            match loaded {
                                Loaded::Held(held) => {
                                    active.display = display_of(&held.manifest);
                                    active.state = ShareState::NotReachable {
                                        held: Some(held),
                                        reason: "checking".into(),
                                    };
                                    changed = true;
                                    refetch = true;
                                }
                                Loaded::Expired => {
                                    active.state = ShareState::Ended(EndReason::Expired);
                                    changed = true;
                                }
                                Loaded::Absent | Loaded::Discarded => {}
                            }
                        }
                        if changed {
                            inner.version += 1;
                            if refetch {
                                inner.generation += 1;
                            }
                        }
                        refetch
                    } else {
                        let loaded = cached(&endpoint);
                        let (state, display, refetch) = match loaded {
                            Loaded::Held(held) => {
                                let display = display_of(&held.manifest);
                                (
                                    ShareState::NotReachable {
                                        held: Some(held),
                                        reason: "checking".into(),
                                    },
                                    display,
                                    true,
                                )
                            }
                            Loaded::Expired => {
                                (ShareState::Ended(EndReason::Expired), Display::default(), false)
                            }
                            Loaded::Absent | Loaded::Discarded => (
                                ShareState::NotReachable {
                                    held: None,
                                    reason: "checking".into(),
                                },
                                Display::default(),
                                true,
                            ),
                        };
                        inner.active = Some(Active {
                            endpoint,
                            country: config.country.clone(),
                            enabled: config.enabled,
                            state,
                            display,
                        });
                        inner.bump();
                        refetch
                    }
                }
            }
        };
        {
            let inner = self.lock();
            self.sync_table(&inner);
        }
        if fetch {
            self.poll().await;
        }
        self.version() != before
    }

    pub async fn poll(&self) -> bool {
        let (endpoint, identity, generation) = {
            let inner = self.lock();
            let (Some(active), Some(identity)) = (inner.active.as_ref(), inner.identity.clone())
            else {
                return false;
            };
            if active.state.terminal() {
                return false;
            }
            (active.endpoint.clone(), identity, inner.generation)
        };
        let mut observation = fetch_observation(&endpoint, &identity).await;
        if let Observation::Manifest { manifest, .. } = &observation {
            let answer = join_call(&endpoint, &identity, &manifest.share_id, false).await;
            if matches!(answer, JoinAnswer::Denied | JoinAnswer::Unknown) {
                observation = Observation::Denied(DenyReason::Removed);
            }
        }
        let mut inner = self.lock();
        if inner.generation != generation {
            return false;
        }
        let Some(active) = inner.active.as_mut() else {
            return false;
        };
        let now = now_ms();
        let next = transition(&active.state, observation, now);
        if next == active.state {
            return false;
        }
        if let Some(held) = next.held() {
            active.display = display_of(&held.manifest);
        }
        let endpoint = active.endpoint.clone();
        let previous = active.state.held().cloned();
        let ended = matches!(next, ShareState::Ended(_));
        let joined = match &next {
            ShareState::Joined(held) => Some(held.clone()),
            _ => None,
        };
        active.state = next;
        if let Some(dir) = inner.cache_dir.as_deref() {
            if ended {
                share_cache::remove(dir);
            } else if let Some(held) = joined.as_ref() {
                if share_cache::should_store(previous.as_ref(), held) {
                    share_cache::store(dir, &endpoint, held, now);
                }
            }
        }
        inner.version += 1;
        self.sync_table(&inner);
        true
    }

    pub async fn status(&self, with_health: bool) -> ShareStatus {
        let (mut status, probe) = {
            let inner = self.lock();
            let join = inner.attempt.as_ref().map(|attempt| JoinStatus {
                state: match attempt.outcome {
                    Outcome::Waiting => "awaitingApproval",
                    Outcome::Denied(_) => "denied",
                },
                name: attempt.display.name.clone(),
                host: attempt.display.host.clone(),
                reach: reach_name(attempt.link.secure),
                code: inner
                    .identity
                    .as_ref()
                    .and_then(|i| i.device_key.as_deref())
                    .map(|key| device::pairing_code(key, &attempt.share_id))
                    .unwrap_or_default(),
                deny_reason: match attempt.outcome {
                    Outcome::Denied(reason) => Some(reason.as_str()),
                    Outcome::Waiting => None,
                },
            });
            let Some(active) = inner.active.as_ref() else {
                return ShareStatus {
                    config_error: inner.config_error.clone(),
                    enabled: true,
                    join,
                    ..ShareStatus::default()
                };
            };
            let held = active.state.held();
            let gateway = held.and_then(|h| h.manifest.gateway(active.country.as_deref()));
            let (state, end_reason, deny_reason, reason) = match &active.state {
                ShareState::Joined(_) => ("joined", None, None, None),
                ShareState::NotReachable { reason, .. } => {
                    ("notReachable", None, None, Some(reason.clone()))
                }
                ShareState::Ended(EndReason::Expired) => ("ended", Some("expired"), None, None),
                ShareState::Ended(EndReason::Stopped) => ("ended", Some("stopped"), None, None),
                ShareState::Denied { reason, .. } => ("denied", None, Some(reason.as_str()), None),
            };
            let status = ShareStatus {
                joined: true,
                config_error: None,
                state: Some(state),
                end_reason,
                deny_reason,
                reason,
                enabled: active.enabled,
                country: gateway.map(|g| g.country.clone()),
                countries: held
                    .map(|h| h.manifest.gateways.iter().map(|g| g.country.clone()).collect())
                    .unwrap_or_default(),
                name: active.display.name.clone(),
                description: active.display.description.clone(),
                host: active.display.host.clone(),
                address: active.endpoint.masked(),
                reach: Some(reach_name(active.endpoint.secure)),
                expires_at_ms: held.map(|h| h.manifest.expires_at_ms),
                remaining_ms: held.map(|h| h.remaining_ms(now_ms())),
                routes: gateway
                    .map(|g| {
                        g.routes
                            .iter()
                            .map(|r| ShareRouteStatus {
                                id: r.id.clone(),
                                path_prefix: r.path_prefix.clone(),
                                health: None,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                join,
            };
            let probe = match (with_health, gateway, inner.identity.clone()) {
                (true, Some(gateway), Some(identity))
                    if matches!(active.state, ShareState::Joined(_)) =>
                {
                    Some((active.endpoint.clone(), identity, gateway.clone()))
                }
                _ => None,
            };
            (status, probe)
        };
        if let Some((endpoint, identity, gateway)) = probe {
            status.routes = probe_gateway(&endpoint, &identity, &gateway).await;
        }
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_core::share::SharePrefix;
    use crate::device;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const SHARE_ID: &str = "b3f1c2d4e5f60718";

    type Handler = Arc<dyn Fn(&str) -> Vec<u8> + Send + Sync>;

    struct Gateway {
        port: u16,
        requests: Arc<Mutex<Vec<String>>>,
        handler: Arc<Mutex<Handler>>,
    }

    impl Gateway {
        async fn start(handler: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> Self {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let handler: Arc<Mutex<Handler>> = Arc::new(Mutex::new(Arc::new(handler)));
            let (log, current) = (requests.clone(), handler.clone());
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    let (log, current) = (log.clone(), current.clone());
                    tokio::spawn(async move {
                        let mut buffer = [0u8; 4096];
                        let n = stream.read(&mut buffer).await.unwrap_or(0);
                        let text = String::from_utf8_lossy(&buffer[..n]).into_owned();
                        log.lock().unwrap().push(text.clone());
                        let handler = current.lock().unwrap().clone();
                        let _ = stream.write_all(&handler(&text)).await;
                        let _ = stream.shutdown().await;
                    });
                }
            });
            Gateway {
                port,
                requests,
                handler,
            }
        }

        fn endpoint(&self) -> ShareEndpoint {
            ShareEndpoint {
                authority: format!("127.0.0.1:{}", self.port),
                secure: false,
                token: TOKEN.into(),
            }
        }

        fn script(&self, handler: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) {
            *self.handler.lock().unwrap() = Arc::new(handler);
        }

        fn lines(&self) -> Vec<String> {
            self.requests
                .lock()
                .unwrap()
                .iter()
                .map(|r| r.lines().next().unwrap_or_default().to_string())
                .collect()
        }
    }

    fn reply(status: &str, headers: &str, body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    fn manifest_body(revision: u64, expires: &str) -> String {
        serde_json::json!({
            "protocol": 2,
            "kind": "beholder-share",
            "reach": "lan",
            "shareId": SHARE_ID,
            "name": "qa-bug-4412",
            "description": "Cart total wrong",
            "host": "Javiers-MacBook",
            "revision": revision,
            "expiresAt": expires,
            "gateways": [
                {
                    "country": "mx",
                    "basePath": "/mx",
                    "routes": [
                        { "id": "carrito", "pathPrefix": "/v1/micro-carrito", "health": "/health" },
                        { "id": "storage", "pathPrefix": "/v1/storage" }
                    ]
                },
                {
                    "country": "br",
                    "basePath": "/br",
                    "routes": [{ "id": "carrito", "pathPrefix": "/v1/micro-carrito" }]
                }
            ]
        })
        .to_string()
    }

    fn iso(offset_ms: i64) -> String {
        let ms = now_ms() + offset_ms;
        let (days, secs) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000) / 1000);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
            secs / 3600,
            secs % 3600 / 60,
            secs % 60
        )
    }

    fn future() -> String {
        iso(2 * 3_600_000)
    }

    fn past() -> String {
        iso(-2 * 3_600_000)
    }

    fn gateway_json(revision: u64, expires: String) -> impl Fn(&str) -> Vec<u8> + Send + Sync {
        move |request: &str| {
            let line = request.lines().next().unwrap_or_default();
            if line.contains(MANIFEST_PATH) {
                reply(
                    "200 OK",
                    &format!("content-type: application/json\r\nbeholder-share: {SHARE_ID}\r\n"),
                    &manifest_body(revision, &expires),
                )
            } else if line.contains("/mx/v1/storage") {
                reply("502 Bad Gateway", &format!("beholder-share: {SHARE_ID}\r\n"), "{}")
            } else {
                reply("200 OK", &format!("beholder-share: {SHARE_ID}\r\n"), "ok")
            }
        }
    }

    const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn identity() -> Identity {
        Identity {
            id: "6f1c2c1e-0000-4000-8000-000000000001".into(),
            name: "Test-Machine".into(),
            device_name: "Test Machine".into(),
            device_key: Some(KEY.into()),
        }
    }

    fn closed() -> ShareEndpoint {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        ShareEndpoint {
            authority: format!("127.0.0.1:{port}"),
            secure: false,
            token: TOKEN.into(),
        }
    }

    async fn manager(endpoint: &ShareEndpoint) -> (ShareManager, SharedRoutes) {
        let table = SharedRoutes::default();
        let manager = ShareManager::new(table.clone());
        manager.set_identity(identity());
        let observation = fetch_observation(endpoint, &identity()).await;
        let Observation::Manifest { manifest, offset_ms } = observation else {
            panic!("{observation:?}");
        };
        let link = ShareLink::lan("10.0.0.1".parse().unwrap(), 1, TOKEN);
        manager.adopt(&link, Held { manifest, offset_ms }, Some("mx".into()), true);
        manager.force_endpoint(endpoint.clone());
        (manager, table)
    }

    impl ShareManager {
        fn force_endpoint(&self, endpoint: ShareEndpoint) {
            let mut inner = self.lock();
            if let Some(active) = inner.active.as_mut() {
                active.endpoint = endpoint;
            }
            self.sync_table(&inner);
        }

        fn state_key(&self) -> &'static str {
            match self.lock().active.as_ref().map(|a| &a.state) {
                Some(ShareState::Joined(_)) => "joined",
                Some(ShareState::NotReachable { .. }) => "notReachable",
                Some(ShareState::Ended(EndReason::Expired)) => "expired",
                Some(ShareState::Ended(EndReason::Stopped)) => "stopped",
                Some(ShareState::Denied { .. }) => "denied",
                None => "none",
            }
        }
    }

    fn routing(table: &SharedRoutes) -> Option<ShareRouting> {
        table.read().unwrap().share.clone()
    }

    #[tokio::test]
    async fn the_manifest_request_carries_the_token_path_and_both_client_headers() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let observation = fetch_observation(&gateway.endpoint(), &identity()).await;
        assert!(matches!(observation, Observation::Manifest { .. }));
        let request = gateway.requests.lock().unwrap()[0].clone();
        let lower = request.to_ascii_lowercase();
        assert!(
            request.starts_with(&format!("GET /{TOKEN}/.well-known/beholder-share HTTP/1.1")),
            "{request}"
        );
        assert!(lower.contains("\r\nbeholder-client-id: 6f1c2c1e-0000-4000-8000-000000000001\r\n"));
        assert!(lower.contains("\r\nbeholder-client: test-machine\r\n"));
    }

    #[tokio::test]
    async fn the_date_header_sets_the_clock_offset() {
        let gateway = Gateway::start(|request: &str| {
            let _ = request;
            reply(
                "200 OK",
                &format!("beholder-share: {SHARE_ID}\r\ndate: Wed, 09 Dec 2026 10:30:00 GMT\r\n"),
                &manifest_body(1, "2026-12-09T18:30:00.000Z"),
            )
        })
        .await;
        match fetch_observation(&gateway.endpoint(), &identity()).await {
            Observation::Manifest { offset_ms, manifest } => {
                let expected = 1_796_812_200_000 - now_ms();
                assert!((offset_ms - expected).abs() < 5_000, "{offset_ms} {expected}");
                assert_eq!(manifest.expires_at_ms, 1_796_841_000_000);
            }
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let gateway = Gateway::start(|_| {
            reply("302 Found", "location: http://127.0.0.1:9/elsewhere\r\n", "")
        })
        .await;
        let observation = fetch_observation(&gateway.endpoint(), &identity()).await;
        assert!(matches!(observation, Observation::Failure { .. }), "{observation:?}");
        assert_eq!(gateway.lines().len(), 1);
    }

    #[tokio::test]
    async fn manifests_over_64_kib_are_rejected() {
        let big = "x".repeat(MANIFEST_BODY_CAP + 10);
        let gateway = Gateway::start(move |_| {
            reply("200 OK", &format!("beholder-share: {SHARE_ID}\r\n"), &big)
        })
        .await;
        match fetch_observation(&gateway.endpoint(), &identity()).await {
            Observation::Failure { reason, .. } => assert!(reason.contains("64 KiB"), "{reason}"),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn status_codes_map_to_the_lifecycle_table() {
        let gateway = Gateway::start(|_| reply("410 Gone", &format!("beholder-share: {SHARE_ID}\r\n"), "{}")).await;
        assert_eq!(
            fetch_observation(&gateway.endpoint(), &identity()).await,
            Observation::Gone(EndReason::Expired)
        );
        gateway.script(|_| reply("404 Not Found", "", ""));
        assert_eq!(
            fetch_observation(&gateway.endpoint(), &identity()).await,
            Observation::Gone(EndReason::Stopped)
        );
        gateway.script(|_| reply("500 Internal Server Error", "", ""));
        assert!(matches!(
            fetch_observation(&gateway.endpoint(), &identity()).await,
            Observation::Failure { .. }
        ));
    }

    #[tokio::test]
    async fn connection_failures_never_mention_the_token_or_the_url() {
        match fetch_observation(&closed(), &identity()).await {
            Observation::Failure { reason, .. } => {
                assert!(!reason.contains(TOKEN), "{reason}");
                assert!(!reason.contains("127.0.0.1"), "{reason}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn a_gateway_that_never_answers_times_out_after_three_seconds() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                open.push(stream);
            }
        });
        let endpoint = ShareEndpoint {
            authority: format!("127.0.0.1:{port}"),
            secure: false,
            token: TOKEN.into(),
        };
        let started = std::time::Instant::now();
        let observation = fetch_observation(&endpoint, &identity()).await;
        let elapsed = started.elapsed();
        assert!(matches!(observation, Observation::Failure { .. }));
        assert!(elapsed >= Duration::from_millis(2900) && elapsed < Duration::from_secs(5), "{elapsed:?}");
    }

    #[tokio::test]
    async fn joined_installs_routing_for_the_chosen_country() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        let routing = routing(&table).unwrap();
        assert_eq!(routing.base_path, "/mx");
        assert_eq!(routing.prefixes.len(), 2);
        assert!(!routing.unreachable);
        assert_eq!(routing.client_name, "Test-Machine");

        manager.set_country("br").unwrap();
        let routing = self::routing(&table).unwrap();
        assert_eq!(routing.base_path, "/br");
        assert_eq!(
            routing.prefixes,
            vec![SharePrefix {
                id: "carrito".into(),
                prefix: "/v1/micro-carrito".into()
            }]
        );
        assert!(manager.set_country("zz").is_err());
    }

    #[tokio::test]
    async fn disabling_removes_routing_and_enabling_restores_it() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        manager.set_enabled(false);
        assert!(routing(&table).is_none());
        assert!(!manager.status(false).await.enabled);
        manager.set_enabled(true);
        assert!(routing(&table).is_some());
    }

    #[tokio::test]
    async fn not_reachable_keeps_forwarding_marked_unreachable_then_recovers() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        gateway.script(|_| reply("500 Internal Server Error", "", ""));
        assert!(manager.poll().await);
        assert_eq!(manager.state_key(), "notReachable");
        let routing_state = routing(&table).unwrap();
        assert!(routing_state.unreachable);
        assert_eq!(routing_state.prefixes.len(), 2);
        let status = manager.status(false).await;
        assert_eq!(status.state, Some("notReachable"));
        assert_eq!(status.reason.as_deref(), Some("unexpected status 500"));

        gateway.script(gateway_json(4, future()));
        assert!(manager.poll().await);
        assert_eq!(manager.state_key(), "joined");
        assert!(!routing(&table).unwrap().unreachable);
    }

    #[tokio::test]
    async fn gone_answers_end_the_share_and_remove_routing() {
        for (script_status, key, reason) in [
            ("410 Gone", "expired", Some("expired")),
            ("404 Not Found", "stopped", Some("stopped")),
        ] {
            let gateway = Gateway::start(gateway_json(3, future())).await;
            let (manager, table) = manager(&gateway.endpoint()).await;
            let headers = if script_status.starts_with("410") {
                format!("beholder-share: {SHARE_ID}\r\n")
            } else {
                String::new()
            };
            let status_line = script_status.to_string();
            gateway.script(move |_| reply(&status_line, &headers, ""));
            assert!(manager.poll().await);
            assert_eq!(manager.state_key(), key);
            assert!(routing(&table).is_none());
            let status = manager.status(false).await;
            assert_eq!(status.state, Some("ended"));
            assert_eq!(status.end_reason, reason);
            assert_eq!(status.name, "qa-bug-4412");
            assert!(!manager.poll().await);
            assert_eq!(gateway.lines().len(), 2);
        }
    }

    #[tokio::test]
    async fn not_reachable_ends_once_the_last_known_expiry_passed() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        {
            let mut inner = manager.lock();
            let active = inner.active.as_mut().unwrap();
            if let ShareState::Joined(held) = &mut active.state {
                held.manifest.expires_at_ms = now_ms() - 1_000;
                held.offset_ms = 0;
            }
        }
        gateway.script(|_| reply("500 Internal Server Error", "", ""));
        assert!(manager.poll().await);
        assert_eq!(manager.state_key(), "expired");
        assert!(routing(&table).is_none());
    }

    #[tokio::test]
    async fn a_higher_revision_replaces_the_routes() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        gateway.script(|request: &str| {
            let _ = request;
            let mut body: serde_json::Value = serde_json::from_str(&manifest_body(4, "2099-01-01T00:00:00Z")).unwrap();
            body["gateways"][0]["routes"] = serde_json::json!([{ "id": "extra", "pathPrefix": "/v1/extra" }]);
            reply(
                "200 OK",
                &format!("beholder-share: {SHARE_ID}\r\n"),
                &body.to_string(),
            )
        });
        assert!(manager.poll().await);
        let routing = routing(&table).unwrap();
        assert_eq!(routing.prefixes.len(), 1);
        assert_eq!(routing.prefixes[0].id, "extra");
    }

    #[tokio::test]
    async fn status_probes_each_route_through_the_gateway_health_path() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, _) = manager(&gateway.endpoint()).await;
        let status = manager.status(true).await;
        assert_eq!(status.state, Some("joined"));
        assert_eq!(status.countries, ["mx", "br"]);
        assert_eq!(status.country.as_deref(), Some("mx"));
        assert_eq!(status.host, "Javiers-MacBook");
        assert!(!status.address.contains(TOKEN));
        assert_eq!(status.address, format!("{} \u{b7} \u{2026}cdef", gateway.endpoint().authority));
        assert_eq!(
            status.routes,
            vec![
                ShareRouteStatus {
                    id: "carrito".into(),
                    path_prefix: "/v1/micro-carrito".into(),
                    health: Some(Health::Up)
                },
                ShareRouteStatus {
                    id: "storage".into(),
                    path_prefix: "/v1/storage".into(),
                    health: Some(Health::Down)
                },
            ]
        );
        let lines = gateway.lines();
        assert!(lines.iter().any(|l| l.starts_with(&format!("GET /{TOKEN}/mx/v1/micro-carrito/health "))), "{lines:?}");
        assert!(lines.iter().any(|l| l.starts_with(&format!("GET /{TOKEN}/mx/v1/storage "))), "{lines:?}");
        let serialized = serde_json::to_string(&status).unwrap();
        assert!(!serialized.contains(TOKEN));
    }

    #[tokio::test]
    async fn a_route_answering_without_the_share_header_is_down() {
        let gateway = Gateway::start(|request: &str| {
            if request.contains(MANIFEST_PATH) {
                reply(
                    "200 OK",
                    &format!("beholder-share: {SHARE_ID}\r\n"),
                    &manifest_body(1, "2099-01-01T00:00:00Z"),
                )
            } else {
                reply("200 OK", "", "stranger")
            }
        })
        .await;
        let (manager, _) = manager(&gateway.endpoint()).await;
        let status = manager.status(true).await;
        assert!(status.routes.iter().all(|r| r.health == Some(Health::Down)));
    }

    #[tokio::test]
    async fn joining_fetches_the_manifest_and_every_gateway_can_be_probed() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let held = fetch_for_join(&gateway.endpoint(), &identity()).await.unwrap();
        assert_eq!(held.manifest.name, "qa-bug-4412");
        let endpoint = gateway.endpoint();
        let mut gateways = Vec::new();
        for g in &held.manifest.gateways {
            gateways.push(probe_gateway(&endpoint, &identity(), g).await);
        }
        assert_eq!(gateways.len(), 2);
        assert_eq!(gateways[1][0].health, Some(Health::Up));
    }

    #[tokio::test]
    async fn joining_fails_with_specific_kinds() {
        let gone = Gateway::start(|_| reply("410 Gone", &format!("beholder-share: {SHARE_ID}\r\n"), "{}")).await;
        assert!(matches!(
            fetch_for_join(&gone.endpoint(), &identity()).await,
            Err(ShareFailure::Ended { .. })
        ));
        let expired = Gateway::start(gateway_json(1, past())).await;
        assert!(matches!(
            fetch_for_join(&expired.endpoint(), &identity()).await,
            Err(ShareFailure::Ended { .. })
        ));
        assert!(matches!(
            fetch_for_join(&closed(), &identity()).await,
            Err(ShareFailure::NotReachable { .. })
        ));
        let newer = Gateway::start(|_| {
            let body = manifest_body(1, "2099-01-01T00:00:00Z").replace("\"protocol\":2", "\"protocol\":3");
            reply("200 OK", &format!("beholder-share: {SHARE_ID}\r\n"), &body)
        })
        .await;
        match fetch_for_join(&newer.endpoint(), &identity()).await {
            Err(ShareFailure::Unsupported { message }) => {
                assert_eq!(message, "unsupported share protocol 3 (supported: 2)")
            }
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn link_errors_use_the_specific_messages() {
        assert_eq!(
            parse_link("hello").unwrap_err(),
            ShareFailure::InvalidLink {
                message: "This is not a share link from Cockpit".into()
            }
        );
        assert_eq!(
            parse_link(&format!("http://8.8.8.8:80/{TOKEN}")).unwrap_err(),
            ShareFailure::NotPrivate {
                message: "Share links only work on your local network or through a Cockpit internet link".into()
            }
        );
    }

    #[tokio::test]
    async fn configure_follows_the_config_without_refetching_unchanged_links() {
        let table = SharedRoutes::default();
        let manager = ShareManager::new(table.clone());
        manager.set_identity(identity());
        let blank = bh_config::ShareConfig::default();
        assert!(!manager.configure(&blank).await);
        assert!(!manager.status(false).await.joined);

        let bad = bh_config::ShareConfig {
            link: "nonsense".into(),
            ..Default::default()
        };
        assert!(manager.configure(&bad).await);
        let status = manager.status(false).await;
        assert!(!status.joined);
        let error = status.config_error.unwrap();
        assert!(error.contains("not a share link"), "{error}");
        assert!(!error.contains("nonsense"));
    }

    #[tokio::test]
    async fn configure_reports_a_change_only_when_something_changed() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        let link = format!("http://10.0.0.1:1/{TOKEN}");
        let same = bh_config::ShareConfig {
            link: link.clone(),
            country: Some("mx".into()),
            enabled: true,
            device_key: Some(KEY.into()),
        };
        manager.force_endpoint(parse_link(&link).unwrap().endpoint());
        assert!(!manager.configure(&same).await);
        let off = bh_config::ShareConfig {
            enabled: false,
            ..same.clone()
        };
        assert!(manager.configure(&off).await);
        assert!(routing(&table).is_none());
        assert!(!manager.configure(&off).await);
        assert!(manager.configure(&same).await);
        assert!(routing(&table).is_some());
    }

    #[tokio::test]
    async fn leaving_clears_everything() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        manager.leave();
        assert!(routing(&table).is_none());
        assert!(!manager.status(false).await.joined);
    }

    #[test]
    fn identity_is_a_stable_uuid_persisted_outside_config_toml() {
        let dir = std::env::temp_dir().join(format!("bh-share-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = load_identity(&dir);
        assert!(is_uuid(&first.id), "{}", first.id);
        assert_eq!(&first.id[14..15], "4");
        let second = load_identity(&dir);
        assert_eq!(first.id, second.id);
        assert!(first.name.len() <= 64 && first.name.chars().all(|c| (' '..='~').contains(&c)));
        assert!(!dir.join("config.toml").exists());
        std::fs::write(dir.join("client-id"), "garbage").unwrap();
        let third = load_identity(&dir);
        assert!(is_uuid(&third.id));
        assert_ne!(third.id, "garbage");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn generated_uuids_differ() {
        assert_ne!(new_uuid(), new_uuid());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-share-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn link_for(endpoint: &ShareEndpoint) -> ShareLink {
        let (host, port) = endpoint.authority.split_once(':').unwrap();
        ShareLink::lan(host.parse().unwrap(), port.parse().unwrap(), &endpoint.token)
    }

    fn joined_config() -> bh_config::ShareConfig {
        bh_config::ShareConfig {
            link: format!("http://10.0.0.1:1/{TOKEN}"),
            country: Some("mx".into()),
            enabled: true,
            device_key: Some(KEY.into()),
        }
    }

    fn held_for(revision: u64, expires: &str) -> Held {
        Held {
            manifest: bh_core::share::parse_manifest(manifest_body(revision, expires).as_bytes()).unwrap(),
            offset_ms: 0,
        }
    }

    fn started(dir: &Path) -> (ShareManager, SharedRoutes) {
        let table = SharedRoutes::default();
        let manager = ShareManager::new(table.clone());
        manager.set_identity(identity());
        manager.set_cache_dir(dir.to_path_buf());
        (manager, table)
    }

    #[tokio::test]
    async fn startup_with_a_cache_and_an_unreachable_gateway_holds_the_routes_and_fails_closed() {
        let dir = scratch("startup");
        let endpoint = closed();
        share_cache::store(&dir, &endpoint, &held_for(3, &future()), now_ms());
        let (manager, table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert_eq!(manager.state_key(), "notReachable");
        let routing = routing(&table).expect("routing installed");
        assert!(routing.unreachable);
        assert_eq!(routing.base_path, "/mx");
        assert!(routing.resolve("/v1/micro-carrito/x").is_some());
        assert!(routing.resolve("/v1/storage/x").is_some());
        let status = manager.status(false).await;
        assert_eq!(status.routes.len(), 2);
        assert_eq!(status.name, "qa-bug-4412");
        assert!(share_cache::path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn startup_without_a_cache_has_no_routes_to_protect_and_keeps_polling() {
        let dir = scratch("nocache");
        let endpoint = closed();
        let (manager, table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert_eq!(manager.state_key(), "notReachable");
        assert!(routing(&table).unwrap().prefixes.is_empty());
        let status = manager.status(false).await;
        assert!(status.countries.is_empty() && status.routes.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_cache_from_another_link_is_ignored_and_removed() {
        let dir = scratch("other");
        let other = ShareEndpoint {
            authority: "10.1.1.1:11900".into(),
            secure: false,
            token: TOKEN.into(),
        };
        share_cache::store(&dir, &other, &held_for(3, &future()), now_ms());
        let endpoint = closed();
        let (manager, table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert!(routing(&table).unwrap().prefixes.is_empty());
        assert!(!share_cache::path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn an_expired_cache_ends_the_share_and_is_removed() {
        let dir = scratch("expired");
        let endpoint = closed();
        share_cache::store(&dir, &endpoint, &held_for(3, &past()), now_ms());
        let (manager, table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert_eq!(manager.state_key(), "expired");
        assert!(routing(&table).is_none());
        assert!(!share_cache::path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn the_stored_clock_offset_decides_expiry() {
        let dir = scratch("offset");
        let endpoint = closed();
        let mut held = held_for(3, &future());
        held.offset_ms = 3 * 3_600_000;
        share_cache::store(&dir, &endpoint, &held, now_ms());
        let (manager, _table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert_eq!(manager.state_key(), "expired");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn corrupt_and_oversized_caches_are_ignored_and_removed() {
        let endpoint = closed();
        for (name, bytes) in [
            ("garbage", b"not json".to_vec()),
            ("empty-object", b"{}".to_vec()),
            ("oversized", vec![b' '; 300 * 1024]),
        ] {
            let dir = scratch(name);
            std::fs::write(share_cache::path(&dir), &bytes).unwrap();
            let (manager, table) = started(&dir);
            manager
                .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
                .await;
            assert!(routing(&table).unwrap().prefixes.is_empty(), "{name}");
            assert!(!share_cache::path(&dir).exists(), "{name}");
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[tokio::test]
    async fn a_tampered_manifest_in_the_cache_is_never_trusted() {
        let dir = scratch("tampered");
        let endpoint = closed();
        share_cache::store(&dir, &endpoint, &held_for(3, &future()), now_ms());
        let text = std::fs::read_to_string(share_cache::path(&dir)).unwrap();
        std::fs::write(share_cache::path(&dir), text.replace("/v1/storage", "/v1/../storage")).unwrap();
        let (manager, table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert!(routing(&table).unwrap().prefixes.is_empty());
        assert!(!share_cache::path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn joining_writes_the_cache_without_the_token_or_the_link() {
        let dir = scratch("join");
        let endpoint = closed();
        let (manager, _table) = started(&dir);
        manager.adopt(&link_for(&endpoint), held_for(3, &future()), Some("mx".into()), true);
        let bytes = std::fs::read(share_cache::path(&dir)).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(TOKEN), "{text}");
        assert!(!text.contains(&endpoint.authority), "{text}");
        assert!(!text.contains("http://"), "{text}");
        assert!(matches!(
            share_cache::load(&dir, &endpoint, now_ms()),
            Loaded::Held(_)
        ));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn leaving_deletes_the_cache() {
        let dir = scratch("leave");
        let endpoint = closed();
        let (manager, _table) = started(&dir);
        manager.adopt(&link_for(&endpoint), held_for(3, &future()), Some("mx".into()), true);
        assert!(share_cache::path(&dir).exists());
        manager.leave();
        assert!(!share_cache::path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn clearing_the_link_in_the_config_deletes_the_cache() {
        let dir = scratch("cleared");
        let endpoint = closed();
        let (manager, _table) = started(&dir);
        manager.adopt(&link_for(&endpoint), held_for(3, &future()), Some("mx".into()), true);
        manager.configure(&bh_config::ShareConfig::default()).await;
        assert!(!share_cache::path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn the_cache_is_deleted_when_the_share_ends() {
        let dir = scratch("ended");
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let endpoint = gateway.endpoint();
        let (manager, _table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert_eq!(manager.state_key(), "joined");
        assert!(share_cache::path(&dir).exists());
        gateway.script(|_| reply("404 Not Found", "", ""));
        assert!(manager.poll().await);
        assert_eq!(manager.state_key(), "stopped");
        assert!(!share_cache::path(&dir).exists());

        let dir = scratch("ended-expired");
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, _table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&gateway.endpoint())))
            .await;
        assert!(share_cache::path(&dir).exists());
        gateway.script(|_| reply("410 Gone", &format!("beholder-share: {SHARE_ID}\r\n"), "{}"));
        manager.poll().await;
        assert_eq!(manager.state_key(), "expired");
        assert!(!share_cache::path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_higher_revision_replaces_the_cache_and_a_lower_one_does_not() {
        let dir = scratch("revisions");
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let endpoint = gateway.endpoint();
        let (manager, _table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        let revision = || match share_cache::load(&dir, &endpoint, now_ms()) {
            Loaded::Held(held) => held.manifest.revision,
            other => panic!("{other:?}"),
        };
        assert_eq!(revision(), 3);
        gateway.script(gateway_json(5, future()));
        manager.poll().await;
        assert_eq!(revision(), 5);
        gateway.script(gateway_json(2, future()));
        manager.poll().await;
        assert_eq!(revision(), 5);
        gateway.script(gateway_json(5, future()));
        manager.poll().await;
        assert_eq!(revision(), 5);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_cached_start_recovers_once_the_gateway_answers() {
        let dir = scratch("recover");
        let gateway = Gateway::start(gateway_json(4, future())).await;
        let endpoint = gateway.endpoint();
        share_cache::store(&dir, &endpoint, &held_for(3, &future()), now_ms());
        let (manager, table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert_eq!(manager.state_key(), "joined");
        assert!(!routing(&table).unwrap().unreachable);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn join_handler(
        post: &'static str,
        poll: Arc<Mutex<&'static str>>,
        revision: u64,
    ) -> impl Fn(&str) -> Vec<u8> + Send + Sync {
        move |request: &str| {
            let line = request.lines().next().unwrap_or_default();
            let hdr = format!("beholder-share: {SHARE_ID}\r\n");
            if line.starts_with("POST ") && line.contains(JOIN_PATH) {
                return match post {
                    "pending" => reply("202 Accepted", &hdr, r#"{"status":"pending"}"#),
                    "approved" => reply("200 OK", &hdr, r#"{"status":"approved"}"#),
                    "denied" => reply("403 Forbidden", &hdr, r#"{"error":"denied"}"#),
                    "busy" => reply("429 Too Many Requests", &hdr, r#"{"error":"too_many_requests"}"#),
                    _ => reply("400 Bad Request", &hdr, r#"{"error":"bad_request"}"#),
                };
            }
            if line.contains(JOIN_PATH) {
                return match *poll.lock().unwrap() {
                    "pending" => reply("200 OK", &hdr, r#"{"status":"pending"}"#),
                    "approved" => reply("200 OK", &hdr, r#"{"status":"approved"}"#),
                    "denied" => reply("403 Forbidden", &hdr, r#"{"error":"denied"}"#),
                    _ => reply("404 Not Found", &hdr, r#"{"error":"unknown_device"}"#),
                };
            }
            if line.contains(MANIFEST_PATH) {
                return reply(
                    "200 OK",
                    &format!("content-type: application/json\r\n{hdr}"),
                    &manifest_body(revision, "2099-01-01T00:00:00Z"),
                );
            }
            reply("200 OK", &hdr, "ok")
        }
    }

    fn manager_for(gateway: &Gateway) -> (ShareManager, SharedRoutes, ShareLink) {
        let table = SharedRoutes::default();
        let manager = ShareManager::new(table.clone());
        manager.set_identity(identity());
        let link = link_for(&gateway.endpoint());
        (manager, table, link)
    }

    async fn held_of(gateway: &Gateway) -> Held {
        fetch_for_join(&gateway.endpoint(), &identity()).await.unwrap()
    }

    #[tokio::test]
    async fn every_request_to_the_share_root_carries_the_device_key() {
        let poll = Arc::new(Mutex::new("pending"));
        let gateway = Gateway::start(join_handler("pending", poll, 1)).await;
        let endpoint = gateway.endpoint();
        fetch_observation(&endpoint, &identity()).await;
        join_call(&endpoint, &identity(), SHARE_ID, true).await;
        join_call(&endpoint, &identity(), SHARE_ID, false).await;
        probe_route(&endpoint, &identity(), "/mx", "/v1/storage", None).await;
        let requests = gateway.requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 4);
        for request in requests {
            let lower = request.to_ascii_lowercase();
            assert!(lower.contains(&format!("\r\nbeholder-device-key: {KEY}\r\n")), "{lower}");
        }
    }

    #[tokio::test]
    async fn no_key_header_is_sent_before_a_key_exists() {
        let gateway = Gateway::start(gateway_json(1, future())).await;
        let mut anonymous = identity();
        anonymous.device_key = None;
        fetch_observation(&gateway.endpoint(), &anonymous).await;
        let request = gateway.requests.lock().unwrap()[0].to_ascii_lowercase();
        assert!(!request.contains("beholder-device-key"), "{request}");
        assert_eq!(
            join_call(&gateway.endpoint(), &anonymous, SHARE_ID, true).await,
            JoinAnswer::Failure("no device key".into())
        );
    }

    #[tokio::test]
    async fn the_join_post_sends_the_key_and_the_device_name_as_json() {
        let poll = Arc::new(Mutex::new("pending"));
        let gateway = Gateway::start(join_handler("pending", poll, 1)).await;
        let answer = join_call(&gateway.endpoint(), &identity(), SHARE_ID, true).await;
        assert_eq!(answer, JoinAnswer::Pending);
        let request = gateway.requests.lock().unwrap()[0].clone();
        assert!(
            request.starts_with(&format!("POST /{TOKEN}/.well-known/beholder-share/join HTTP/1.1")),
            "{request}"
        );
        assert!(request.to_ascii_lowercase().contains("content-type: application/json"));
        let body = request.split("\r\n\r\n").nth(1).unwrap();
        let json: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(json["deviceKey"], KEY);
        assert_eq!(json["name"], "Test Machine");
    }

    #[test]
    fn device_names_are_trimmed_to_64_chars_and_never_empty() {
        assert_eq!(device_name("Javier\u{2019}s MacBook\n"), "Javier\u{2019}s MacBook");
        assert_eq!(device_name(&"a".repeat(100)).chars().count(), 64);
        assert_eq!(device_name("  "), "Beholder");
        assert_eq!(device_name(""), "Beholder");
        assert_eq!(device_name("  x  "), "x");
    }

    #[test]
    fn the_key_never_shows_in_debug_output_or_status() {
        let debug = format!("{:?}", identity());
        assert!(!debug.contains(KEY), "{debug}");
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let manager = ShareManager::new(SharedRoutes::default());
        manager.set_identity(identity());
        let status = rt.block_on(manager.status(false));
        assert!(!serde_json::to_string(&status).unwrap().contains(KEY));
    }

    #[tokio::test]
    async fn the_proxy_table_carries_the_key_and_never_prints_it() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (_manager, table) = manager(&gateway.endpoint()).await;
        let routing = routing(&table).unwrap();
        assert_eq!(routing.device_key, KEY);
        assert!(!format!("{routing:?}").contains(KEY));
    }

    #[tokio::test]
    async fn a_pending_join_waits_then_is_approved_and_adopted() {
        let poll = Arc::new(Mutex::new("pending"));
        let gateway = Gateway::start(join_handler("pending", poll.clone(), 2)).await;
        let (manager, table, link) = manager_for(&gateway);
        let held = held_of(&gateway).await;
        let start = manager.request_join(&link, held, Some("mx".into())).await.unwrap();
        let JoinStart::Waiting(id) = start else {
            panic!("{start:?}");
        };
        let status = manager.status(false).await;
        assert!(!status.joined);
        let join = status.join.unwrap();
        assert_eq!(join.state, "awaitingApproval");
        assert_eq!(join.name, "qa-bug-4412");
        assert_eq!(join.host, "Javiers-MacBook");
        assert_eq!(join.reach, "lan");
        assert_eq!(join.code, device::pairing_code(KEY, SHARE_ID));
        assert_eq!(join.code.len(), 6);
        assert!(routing(&table).is_none());

        assert_eq!(manager.poll_join(id).await, JoinProgress::Waiting);
        assert!(routing(&table).is_none());
        *poll.lock().unwrap() = "approved";
        let JoinProgress::Approved { link, country, held } = manager.poll_join(id).await else {
            panic!("not approved");
        };
        assert_eq!(country.as_deref(), Some("mx"));
        manager.adopt(&link, *held, country, true);
        assert_eq!(manager.state_key(), "joined");
        assert!(manager.status(false).await.join.is_none());
        assert!(routing(&table).is_some());
    }

    #[tokio::test]
    async fn an_already_approved_device_joins_at_once() {
        let gateway = Gateway::start(join_handler("approved", Arc::new(Mutex::new("approved")), 2)).await;
        let (manager, _table, link) = manager_for(&gateway);
        let held = held_of(&gateway).await;
        let start = manager.request_join(&link, held, None).await.unwrap();
        assert!(matches!(start, JoinStart::Approved(_)));
        assert!(manager.status(false).await.join.is_none());
    }

    #[tokio::test]
    async fn a_denied_post_is_a_terminal_attempt_that_never_routes() {
        let gateway = Gateway::start(join_handler("denied", Arc::new(Mutex::new("denied")), 2)).await;
        let (manager, table, link) = manager_for(&gateway);
        let held = held_of(&gateway).await;
        assert_eq!(
            manager.request_join(&link, held, None).await.unwrap(),
            JoinStart::Denied
        );
        let join = manager.status(false).await.join.unwrap();
        assert_eq!(join.state, "denied");
        assert_eq!(join.deny_reason, Some("denied"));
        assert!(routing(&table).is_none());
        manager.cancel_join();
        assert!(manager.status(false).await.join.is_none());
    }

    #[tokio::test]
    async fn a_denial_while_waiting_and_a_forgotten_request_end_the_attempt() {
        for (answer, reason) in [("denied", "denied"), ("unknown", "expired")] {
            let poll = Arc::new(Mutex::new("pending"));
            let gateway = Gateway::start(join_handler("pending", poll.clone(), 2)).await;
            let (manager, _table, link) = manager_for(&gateway);
            let held = held_of(&gateway).await;
            let JoinStart::Waiting(id) = manager.request_join(&link, held, None).await.unwrap() else {
                panic!("not waiting");
            };
            *poll.lock().unwrap() = answer;
            assert!(matches!(manager.poll_join(id).await, JoinProgress::Denied(_)));
            let join = manager.status(false).await.join.unwrap();
            assert_eq!((join.state, join.deny_reason), ("denied", Some(reason)));
            assert_eq!(manager.poll_join(id).await, JoinProgress::Stale);
        }
    }

    #[tokio::test]
    async fn a_waiting_join_times_out_after_ten_minutes() {
        let poll = Arc::new(Mutex::new("pending"));
        let gateway = Gateway::start(join_handler("pending", poll, 2)).await;
        let (manager, _table, link) = manager_for(&gateway);
        let held = held_of(&gateway).await;
        let JoinStart::Waiting(id) = manager.request_join(&link, held, None).await.unwrap() else {
            panic!("not waiting");
        };
        manager.lock().attempt.as_mut().unwrap().started_ms = now_ms() - bh_core::share::JOIN_TIMEOUT_MS - 1;
        assert_eq!(manager.poll_join(id).await, JoinProgress::Denied(DenyReason::Expired));
        assert_eq!(manager.status(false).await.join.unwrap().deny_reason, Some("expired"));
    }

    #[tokio::test]
    async fn cancelling_stops_the_attempt_and_stales_the_poller() {
        let poll = Arc::new(Mutex::new("pending"));
        let gateway = Gateway::start(join_handler("pending", poll, 2)).await;
        let (manager, _table, link) = manager_for(&gateway);
        let held = held_of(&gateway).await;
        let JoinStart::Waiting(id) = manager.request_join(&link, held, None).await.unwrap() else {
            panic!("not waiting");
        };
        let before = manager.version();
        manager.cancel_join();
        assert!(manager.version() > before);
        assert!(manager.status(false).await.join.is_none());
        assert_eq!(manager.poll_join(id).await, JoinProgress::Stale);
    }

    #[tokio::test]
    async fn join_failures_map_to_specific_kinds() {
        let busy = Gateway::start(join_handler("busy", Arc::new(Mutex::new("pending")), 2)).await;
        let (manager, _t, link) = manager_for(&busy);
        let held = held_of(&busy).await;
        assert!(matches!(
            manager.request_join(&link, held, None).await,
            Err(ShareFailure::Busy { .. })
        ));
        let bad = Gateway::start(join_handler("bad", Arc::new(Mutex::new("pending")), 2)).await;
        let (manager, _t, link) = manager_for(&bad);
        let held = held_of(&bad).await;
        assert!(matches!(
            manager.request_join(&link, held, None).await,
            Err(ShareFailure::NotReachable { .. })
        ));
        assert!(manager.status(false).await.join.is_none());
    }

    #[tokio::test]
    async fn removal_is_noticed_by_the_poll_and_the_prefixes_fail_closed() {
        let poll = Arc::new(Mutex::new("approved"));
        let gateway = Gateway::start(join_handler("approved", poll.clone(), 3)).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        assert!(!manager.poll().await);
        assert_eq!(manager.state_key(), "joined");
        *poll.lock().unwrap() = "denied";
        assert!(manager.poll().await);
        assert_eq!(manager.state_key(), "denied");
        let routing = routing(&table).unwrap();
        assert!(routing.denied);
        assert_eq!(routing.prefixes.len(), 2);
        let status = manager.status(false).await;
        assert_eq!((status.state, status.deny_reason), (Some("denied"), Some("removed")));
        assert!(status.joined);
        assert!(!manager.poll().await);
        *poll.lock().unwrap() = "approved";
        assert!(!manager.poll().await);
        assert_eq!(manager.state_key(), "denied");
    }

    #[tokio::test]
    async fn a_manifest_401_approval_required_also_removes_the_device() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        gateway.script(|_| {
            reply(
                "401 Unauthorized",
                &format!("beholder-share: {SHARE_ID}\r\n"),
                r#"{"error":"approval_required"}"#,
            )
        });
        assert!(manager.poll().await);
        assert_eq!(manager.state_key(), "denied");
        assert!(routing(&table).unwrap().denied);
    }

    #[tokio::test]
    async fn a_denied_share_keeps_its_cache_so_a_restart_stays_closed() {
        let dir = scratch("denied-cache");
        let poll = Arc::new(Mutex::new("approved"));
        let gateway = Gateway::start(join_handler("approved", poll.clone(), 3)).await;
        let endpoint = gateway.endpoint();
        let (manager, _table) = started(&dir);
        manager
            .configure_parsed(&joined_config(), Ok(link_for(&endpoint)))
            .await;
        assert_eq!(manager.state_key(), "joined");
        *poll.lock().unwrap() = "denied";
        manager.poll().await;
        assert_eq!(manager.state_key(), "denied");
        assert!(share_cache::path(&dir).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_new_device_key_in_the_config_reaches_the_routing_table() {
        let gateway = Gateway::start(gateway_json(3, future())).await;
        let (manager, table) = manager(&gateway.endpoint()).await;
        let other = "b".repeat(64);
        manager.set_device_key(&other);
        assert_eq!(routing(&table).unwrap().device_key, other);
    }

    #[test]
    fn ensuring_a_device_key_creates_it_once_and_keeps_it() {
        let dir = scratch("ensure-key");
        let first = ensure_device_key(&dir).unwrap();
        assert!(is_device_key(&first));
        assert_eq!(ensure_device_key(&dir).unwrap(), first);
        assert_eq!(load_identity(&dir).device_key.as_deref(), Some(first.as_str()));
        let raw = std::fs::read_to_string(dir.join("config.toml")).unwrap();
        assert!(raw.contains(&first));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn identity_without_a_stored_key_has_none_and_creates_no_config() {
        let dir = scratch("identity-no-key");
        assert_eq!(load_identity(&dir).device_key, None);
        assert!(!dir.join("config.toml").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn the_preview_lists_services_without_probing_them() {
        let poll = Arc::new(Mutex::new("pending"));
        let gateway = Gateway::start(join_handler("pending", poll, 2)).await;
        let preview = preview(&link_for(&gateway.endpoint()), &identity()).await.unwrap();
        assert_eq!(preview.reach, "lan");
        assert_eq!(preview.gateways.len(), 2);
        assert!(preview.gateways[0].routes.iter().all(|r| r.health.is_none()));
        let lines = gateway.lines();
        assert!(lines.iter().all(|l| !l.contains("/mx/v1/")), "{lines:?}");
        assert!(!serde_json::to_string(&preview).unwrap().contains(KEY));
    }

    #[tokio::test]
    async fn a_route_answering_401_is_down_not_up() {
        let gateway = Gateway::start(|_| {
            reply(
                "401 Unauthorized",
                &format!("beholder-share: {SHARE_ID}\r\n"),
                r#"{"error":"approval_required"}"#,
            )
        })
        .await;
        assert_eq!(
            probe_route(&gateway.endpoint(), &identity(), "/mx", "/v1/x", None).await,
            Health::Down
        );
    }
}
