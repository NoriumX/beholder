use bh_config::{self as config, ConfigError, UiConfig};
use crate::routes::{self, Health};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(2);
const DISCOVERY_BODY_CAP: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DiscoveredFile {
    pub id: String,
    pub label: String,
    pub path: String,
    pub hint: Option<String>,
    pub routes: usize,
    pub up: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DiscoveryResult {
    pub name: String,
    pub address: String,
    pub files: Vec<DiscoveredFile>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DiscoverFailure {
    InvalidAddress { message: String },
    Unreachable { message: String },
    InvalidResponse { message: String },
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RouteConfigError {
    InvalidFile { message: String },
    Config { message: String },
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RouteFilesUpdate {
    pub files: Vec<String>,
    pub name: String,
    pub reset: Vec<String>,
}

pub async fn document(address: &str) -> Result<(String, bh_core::Discovery), DiscoverFailure> {
    let Some(base) = bh_core::discovery_base(address) else {
        return Err(DiscoverFailure::InvalidAddress {
            message: format!("`{address}` is not a local address"),
        });
    };
    let body = fetch(&format!("{base}{}", bh_core::DISCOVERY_PATH)).await?;
    let text = std::str::from_utf8(&body).map_err(unreachable)?;
    serde_json::from_str::<serde::de::IgnoredAny>(text).map_err(unreachable)?;
    let document =
        bh_core::parse_discovery(text).map_err(|e| DiscoverFailure::InvalidResponse {
            message: e.to_string(),
        })?;
    Ok((base, document))
}

pub async fn check_fixture(target: &str, environment: &str, fixture: &str) -> Result<(), String> {
    check_fixture_reads(target, environment, fixture, &[]).await
}

pub async fn check_fixture_reads(target: &str, environment: &str, fixture: &str, reads: &[bh_core::routes::PostRead]) -> Result<(), String> {
    check_run_fixture(target, environment, fixture, reads, None, None).await
}

fn check_scope(data: &serde_json::Value, run: Option<&str>) -> Result<(), String> {
    if let Some(id) = run {
        if data["version"] != 2 || data["runId"] != id || data["pending"].as_u64() != Some(0) {
            return Err("Expected this run's version 2 evidence with an empty queue.".into());
        }
    } else if data["version"] != 1 {
        return Err("Expected version 1 evidence for this fixture.".into());
    }
    Ok(())
}

pub async fn check_run_fixture(
    target: &str,
    environment: &str,
    fixture: &str,
    reads: &[bh_core::routes::PostRead],
    run: Option<&str>,
    revisions: Option<&BTreeMap<String, String>>,
) -> Result<(), String> {
    inventory(target, environment, fixture, reads, run, revisions).await.map(|_| ())
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct DraftState {
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none", rename = "runId")]
    pub run_id: Option<String>,
    pub revision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing: Option<DraftRouting>,
    #[serde(default, rename = "canIsolate", skip_serializing_if = "std::ops::Not::not")]
    pub can_isolate: bool,
    orders: u64,
    outbox: u64,
    pending: u64,
    enqueued: u64,
}

#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum DraftRouting {
    OrderEvents,
    DraftOnly,
}

impl DraftState {
    pub async fn isolate(&self, target: &str) -> Result<(), String> {
        self.require_empty()?;
        let run = self.run_id.as_deref().filter(|id| !id.is_empty()).ok_or("Missing draft run")?;
        if self.routing != Some(DraftRouting::OrderEvents) || !self.can_isolate {
            return Err("The local fixture does not offer isolation for this run.".into());
        }
        let base = bh_core::discovery_base(target).ok_or("Expected a loopback fixture provider")?;
        let body = request_run(reqwest::Method::POST, &format!("{base}/.well-known/beholder-lab/draft-only"), Some(run))
            .await.map_err(|_| "Could not confirm draft isolation. Check the local fixture before retrying.")?;
        let reply: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "Invalid isolation receipt")?;
        if reply["version"] != 2 || reply["runId"] != run || reply["routing"] != "draft-only" {
            return Err("The fixture did not confirm isolated routing for this run.".into());
        }
        Ok(())
    }

    pub fn require_empty(&self) -> Result<(), String> {
        let Self { orders, outbox, pending, enqueued, .. } = *self;
        if [orders, outbox, pending, enqueued] != [0; 4] {
            return Err(format!("Expected zero draft writes. Found {orders} orders, {outbox} outbox rows, {pending} pending and {enqueued} enqueued."));
        }
        Ok(())
    }
}

pub async fn read_draft(
    target: &str,
    environment: &str,
    fixture: &str,
    reads: &[bh_core::routes::PostRead],
    revision: &str,
    revisions: Option<&BTreeMap<String, String>>,
) -> Result<DraftState, String> {
    read_run_draft(target, environment, fixture, reads, revision, revisions, None).await
}

pub async fn read_run_draft(
    target: &str,
    environment: &str,
    fixture: &str,
    reads: &[bh_core::routes::PostRead],
    revision: &str,
    revisions: Option<&BTreeMap<String, String>>,
    run: Option<&str>,
) -> Result<DraftState, String> {
    let mut data = inventory(target, environment, fixture, reads, run, revisions).await?;
    let mut state: DraftState = serde_json::from_value(data["draft"].take())
        .map_err(|_| "Missing or invalid draft revision or counters.")?;
    if state.revision != revision || revision.is_empty() {
        return Err("The draft revision differs from the catalog.".into());
    }
    state.run_id = run.map(str::to_owned);
    Ok(state)
}

async fn inventory(
    target: &str,
    environment: &str,
    fixture: &str,
    reads: &[bh_core::routes::PostRead],
    run: Option<&str>,
    revisions: Option<&BTreeMap<String, String>>,
) -> Result<serde_json::Value, String> {
    let base = bh_core::discovery_base(target).ok_or("Expected a loopback fixture provider")?;
    let body = scoped_request(reqwest::Method::GET, &format!("{base}/.well-known/beholder-lab"), run, run.map(|_| fixture)).await
        .map_err(|_| "Local data is unavailable or has changed. Check the Lab environment before running.")?;
    let data: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "Invalid Lab inventory")?;
    check_scope(&data, run)?;
    if data["environment"] != environment || data["fixture"] != fixture || data["ready"] != true {
        return Err(format!("Expected a ready {fixture} fixture in {environment}"));
    }
    if revisions.is_some_and(|pins| data["serviceRevisions"] != serde_json::json!(pins)) {
        return Err("Missing or mismatched service revisions. Check the local fixture and catalog.".into());
    }
    for read in reads {
        let expected = serde_json::json!(read);
        if !data["postReads"].as_array().is_some_and(|allowed| allowed.contains(&expected)) {
            return Err(format!("The fixture does not declare POST {} on {} as a read", read.path, read.service));
        }
    }
    Ok(data)
}

pub async fn simulation_count(
    target: &str,
    environment: &str,
    fixture: &str,
    endpoint: &bh_core::routes::PostEndpoint,
) -> Result<u64, String> {
    run_receipts(target, environment, fixture, endpoint, None, None).await
}

pub async fn run_receipts(
    target: &str,
    environment: &str,
    fixture: &str,
    endpoint: &bh_core::routes::PostEndpoint,
    run: Option<&str>,
    receipt: Option<&str>,
) -> Result<u64, String> {
    let expected = receipt.map_or(ReceiptCheck::Reserve, ReceiptCheck::Match);
    Ok(check_receiver(target, environment, fixture, endpoint, run, expected).await?.accepted)
}

pub enum ReceiptCheck<'a> {
    Reserve,
    Match(&'a str),
    Cancel,
    Cancelled,
}

pub struct ReceiverState {
    pub accepted: u64,
    pub can_cancel: bool,
}

pub async fn check_receiver(
    target: &str,
    environment: &str,
    fixture: &str,
    endpoint: &bh_core::routes::PostEndpoint,
    run: Option<&str>,
    expected: ReceiptCheck<'_>,
) -> Result<ReceiverState, String> {
    let base = bh_core::discovery_base(target).ok_or("Expected a loopback simulation receiver")?;
    let url = format!("{base}{}", bh_core::routes::SIMULATION_PATH);
    let cancelling = matches!(expected, ReceiptCheck::Cancel | ReceiptCheck::Cancelled);
    if matches!(expected, ReceiptCheck::Cancel) {
        let id = run.filter(|id| crate::share::is_uuid(id)).ok_or("Missing simulation run ID")?;
        let body = request_run(reqwest::Method::POST, &format!("{url}/cancel"), Some(id)).await
            .map_err(|_| "The receiver did not confirm cancellation. Check for an accepted submission.")?;
        let reply: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "Invalid cancellation response")?;
        if reply["runId"] != id || reply["cancelled"] != true {
            return Err("Cancellation did not match the selected run.".into());
        }
    }
    let body = fetch_run(&url, run).await
        .map_err(|_| "Local simulation receiver unavailable")?;
    let data: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "Invalid simulation response")?;
    check_scope(&data, run)?;
    if data["ready"] != true || data["environment"] != environment ||
        data["fixture"] != fixture || data["service"] != endpoint.service || data["path"] != endpoint.path {
        return Err("The local simulation receiver does not match this fixture and POST path".into());
    }
    let count = data["accepted"].as_u64().ok_or("Missing simulation receipt count")?;
    if run.is_some() {
        let valid = match expected {
            ReceiptCheck::Match(id) => count == 1 && crate::share::is_uuid(id) && data["receiptId"] == id,
            ReceiptCheck::Reserve | ReceiptCheck::Cancel | ReceiptCheck::Cancelled => count == 0 && data.get("receiptId").is_some_and(serde_json::Value::is_null),
        };
        let correct_state = data.get("cancelled").map_or(!cancelling, |v| v == cancelling);
        if !valid || !correct_state {
            return Err("Simulation receipt does not match this run's intercepted response.".into());
        }
    }
    Ok(ReceiverState { accepted: count, can_cancel: run.is_some() && data["canCancel"] == true && data["cancelled"] == false })
}

pub async fn read_delivery(
    target: &str, environment: &str, fixture: &str, endpoint: &bh_core::routes::PostEndpoint, run: &str,
) -> Result<serde_json::Value, String> {
    let base = bh_core::discovery_base(target).ok_or("Expected a loopback delivery probe")?;
    if !crate::share::is_uuid(run) {
        return Err("Invalid delivery run ID".into());
    }
    let url = format!("{base}{}/delivery", bh_core::routes::SIMULATION_PATH);
    let body = fetch_run(&url, Some(run)).await.map_err(|_| "Delivery probe unavailable")?;
    let mut data: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "Invalid delivery evidence")?;
    if data["version"] != 2 || data["ready"] != true || data["runId"] != run || data["environment"] != environment
        || data["fixture"] != fixture || data["service"] != endpoint.service || data["path"] != endpoint.path || !data["delivery"].is_object() {
        return Err("Delivery evidence does not match this run, fixture and endpoint".into());
    }
    Ok(data["delivery"].take())
}

pub async fn discover(address: &str, environment: Option<&str>) -> Result<DiscoveryResult, DiscoverFailure> {
    let (base, document) = document(address).await?;
    let mut files = Vec::with_capacity(document.files.len());
    for file in document.files {
        if environment.is_some_and(|id| id != file.id) {
            continue;
        }
        let loaded = routes::load_file(&file.path).await;
        let up = routes::probe_all(&loaded.routes)
            .await
            .values()
            .filter(|health| **health == Health::Up)
            .count();
        files.push(DiscoveredFile {
            id: file.id,
            label: file.label,
            path: file.path,
            hint: file.hint,
            routes: loaded.routes.len(),
            up,
            error: loaded.error,
        });
    }
    Ok(DiscoveryResult {
        name: document.name,
        address: base,
        files,
    })
}

fn unreachable(error: impl std::fmt::Display) -> DiscoverFailure {
    DiscoverFailure::Unreachable {
        message: error.to_string(),
    }
}

async fn fetch(url: &str) -> Result<Vec<u8>, DiscoverFailure> {
    fetch_run(url, None).await
}

async fn fetch_run(url: &str, run: Option<&str>) -> Result<Vec<u8>, DiscoverFailure> {
    request_run(reqwest::Method::GET, url, run).await
}

async fn request_run(method: reqwest::Method, url: &str, run: Option<&str>) -> Result<Vec<u8>, DiscoverFailure> {
    scoped_request(method, url, run, None).await
}

async fn scoped_request(method: reqwest::Method, url: &str, run: Option<&str>, fixture: Option<&str>) -> Result<Vec<u8>, DiscoverFailure> {
    let client = reqwest::Client::builder()
        .timeout(DISCOVERY_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .map_err(unreachable)?;
    let mut request = client.request(method, url);
    if let Some(id) = run {
        request = request.header(bh_proxy::guard::LAB_RUN, id);
        if let Some(name) = fixture {
            request = request.header("x-beholder-lab-fixture", name);
        }
    }
    let mut response = request.send().await.map_err(unreachable)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(unreachable(response.status()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
        if body.len() + chunk.len() > DISCOVERY_BODY_CAP {
            return Err(DiscoverFailure::InvalidResponse {
                message: "discovery document is larger than 64 KiB".into(),
            });
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub async fn connect(
    dir: &Path,
    path: &str,
    replaces: &[String],
) -> Result<(RouteFilesUpdate, UiConfig), RouteConfigError> {
    let loaded = routes::load_file(path).await;
    if let Some(message) = loaded.error {
        return Err(RouteConfigError::InvalidFile { message });
    }
    update(dir, loaded.name, |current| {
        let mut next: Vec<String> = current
            .iter()
            .filter(|file| *file == path || !replaces.contains(file))
            .cloned()
            .collect();
        if !next.iter().any(|file| file == path) {
            next.push(path.to_string());
        }
        next
    })
}

pub fn remove(dir: &Path, path: &str) -> Result<(RouteFilesUpdate, UiConfig), RouteConfigError> {
    update(dir, String::new(), |current| {
        current
            .iter()
            .filter(|file| *file != path)
            .cloned()
            .collect()
    })
}

fn update(
    dir: &Path,
    name: String,
    change: impl FnOnce(&[String]) -> Vec<String>,
) -> Result<(RouteFilesUpdate, UiConfig), RouteConfigError> {
    let failed = |e: ConfigError| RouteConfigError::Config {
        message: e.to_string(),
    };
    let mut next: Vec<String> = Vec::new();
    let mut reset: Vec<String> = Vec::new();
    let (config, _) = config::update(dir, |config| {
        next = change(&config.routes.files);
        let removed = config.routes.files.iter().filter(|f| !next.contains(f));
        let added = next.iter().filter(|f| !config.routes.files.contains(f));
        for file in removed.chain(added) {
            if !reset.contains(file) {
                reset.push(file.clone());
            }
        }
        config.routes.files = next.clone();
    })
    .map_err(failed)?;
    Ok((
        RouteFilesUpdate {
            files: next,
            name,
            reset,
        },
        config,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    struct Server {
        address: String,
        requests: Arc<std::sync::Mutex<Vec<String>>>,
        hits: Arc<AtomicUsize>,
    }

    async fn serve(response: Vec<u8>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let hits = Arc::new(AtomicUsize::new(0));
        let (seen, count) = (requests.clone(), hits.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                let mut buffer = [0u8; 2048];
                let n = stream.read(&mut buffer).await.unwrap_or(0);
                seen.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buffer[..n]).into_owned());
                let _ = stream.write_all(&response).await;
                let _ = stream.shutdown().await;
            }
        });
        Server {
            address,
            requests,
            hits,
        }
    }

    fn http(status: &str, headers: &str, body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    fn ok(body: &str) -> Vec<u8> {
        http("200 OK", "content-type: application/json\r\n", body)
    }

    #[tokio::test]
    async fn delivery_is_read_only_and_bound_to_one_receiver_run() {
        let endpoint = bh_core::routes::PostEndpoint { service: "cart".into(), path: "/submit".into() };
        let id = crate::share::new_uuid();
        let data = serde_json::json!({
            "version":2, "ready":true, "environment":"local", "fixture":"draft",
            "runId":id, "service":"cart", "path":"/submit", "delivery":{"database":{}}
        });
        let server = serve(ok(&data.to_string())).await;
        let read = |id| read_delivery(&server.address, "local", "draft", &endpoint, id);
        assert_eq!(read(&id).await.unwrap(), data["delivery"]);
        assert!(read(&crate::share::new_uuid()).await.is_err());
        let calls = server.requests.lock().unwrap();
        assert!(calls[0].starts_with("GET /.well-known/beholder-lab/simulate/delivery "));
        assert!(calls[0].contains(&format!("x-beholder-lab-run: {id}")));
    }

    #[tokio::test]
    async fn cancellation_rechecks_the_same_empty_queue_and_rejects_a_receipt() {
        let endpoint = bh_core::routes::PostEndpoint { service: "cart".into(), path: "/cart/submit".into() };
        let id = crate::share::new_uuid();
        let mut data = serde_json::json!({
            "version":2, "environment":"demo", "fixture":"draft", "service":"cart", "path":endpoint.path,
            "ready":true, "runId":id, "pending":0, "accepted":0, "receiptId":null, "canCancel":true, "cancelled":false
        });
        let initial = serve(ok(&data.to_string())).await;
        let check = |target, expected| check_receiver(target, "demo", "draft", &endpoint, Some(&id), expected);
        assert!(check(&initial.address, ReceiptCheck::Reserve).await.unwrap().can_cancel);
        assert!(check(&initial.address, ReceiptCheck::Cancel).await.is_err());
        data["cancelled"] = serde_json::json!(true);
        let done = serve(ok(&data.to_string())).await;
        assert!(check(&done.address, ReceiptCheck::Cancel).await.is_ok());
        {
            let requests = done.requests.lock().unwrap();
            assert!(requests[0].starts_with("POST /.well-known/beholder-lab/simulate/cancel "));
            assert!(requests[1].starts_with("GET /.well-known/beholder-lab/simulate "));
            assert!(requests.iter().all(|r| r.contains(&format!("x-beholder-lab-run: {id}"))));
        }
        assert!(check(&done.address, ReceiptCheck::Reserve).await.is_err());
        for (key, value) in [
            ("pending", serde_json::json!(1)), ("accepted", serde_json::json!(1)),
            ("receiptId", serde_json::json!(crate::share::new_uuid())), ("runId", serde_json::json!(crate::share::new_uuid())),
        ] {
            let mut bad = data.clone();
            bad[key] = value;
            let server = serve(ok(&bad.to_string())).await;
            assert!(check_receiver(&server.address, "demo", "draft", &endpoint, Some(&id), ReceiptCheck::Cancel).await.is_err());
        }
    }

    #[tokio::test]
    async fn scoped_evidence_requires_a_clean_queue_and_the_exact_intercepted_receipt() {
        let endpoint = bh_core::routes::PostEndpoint { service: "cart".into(), path: "/cart/submit".into() };
        let run = crate::share::new_uuid();
        let receipt = crate::share::new_uuid();
        let mut data = serde_json::json!({
            "version":2, "environment":"demo", "fixture":"draft", "service":"cart", "path":endpoint.path,
            "ready":true, "runId":run, "pending":0, "accepted":0, "receiptId":null
        });
        let server = serve(ok(&data.to_string())).await;
        let initial = run_receipts(&server.address, "demo", "draft", &endpoint, Some(&run), None).await;
        assert_eq!(initial.unwrap(), 0);
        assert!(server.requests.lock().unwrap()[0].contains(&format!("x-beholder-lab-run: {run}")));
        data["receiptId"] = serde_json::json!(receipt);
        data["accepted"] = serde_json::json!(1);
        let complete = serve(ok(&data.to_string())).await;
        assert!(run_receipts(&complete.address, "demo", "draft", &endpoint, Some(&run), None).await.is_err());
        assert_eq!(run_receipts(&complete.address, "demo", "draft", &endpoint, Some(&run), Some(&receipt)).await.unwrap(), 1);
        for (field, value) in [
            ("version", serde_json::json!(1)), ("pending", serde_json::json!(1)),
            ("runId", serde_json::json!(crate::share::new_uuid())), ("pending", serde_json::Value::Null),
            ("receiptId", serde_json::json!(crate::share::new_uuid())), ("accepted", serde_json::json!(2)),
        ] {
            let mut invalid = data.clone();
            invalid[field] = value;
            let server = serve(ok(&invalid.to_string())).await;
            assert!(run_receipts(&server.address, "demo", "draft", &endpoint, Some(&run), Some(&receipt)).await.is_err());
            if matches!(field, "version" | "pending" | "runId") {
                assert!(check_run_fixture(&server.address, "demo", "draft", &[], Some(&run), None).await.is_err());
            }
        }
    }

    #[tokio::test]
    async fn simulation_requires_a_matching_local_receiver_and_receipt_count() {
        let server = serve(ok(r#"{"version":1,"ready":true,"environment":"demo","fixture":"v1","service":"shop","path":"/shop/submit","accepted":2}"#)).await;
        let mut endpoint = bh_core::routes::PostEndpoint { service: "shop".into(), path: "/shop/submit".into() };
        assert_eq!(simulation_count(&server.address, "demo", "v1", &endpoint).await.unwrap(), 2);
        assert!(simulation_count(&server.address, "other", "v1", &endpoint).await.is_err());
        endpoint.path.push_str("/extra");
        assert!(simulation_count(&server.address, "demo", "v1", &endpoint).await.is_err());
        assert!(simulation_count("http://example.invalid", "demo", "v1", &endpoint).await.is_err());
    }

    #[tokio::test]
    async fn scoped_fixture_selection_is_checked_against_the_provider() {
        let run = crate::share::new_uuid();
        let data = serde_json::json!({"version":2,"runId":run,"pending":0,"environment":"demo","fixture":"wrong","ready":true});
        let server = serve(ok(&data.to_string())).await;
        assert!(check_run_fixture(&server.address, "demo", "sample-queue", &[], Some(&run), None).await.is_err());
        assert!(server.requests.lock().unwrap()[0].to_lowercase().contains("x-beholder-lab-fixture: sample-queue"));
    }

    #[tokio::test]
    async fn pinned_services_require_an_exact_inventory_without_echoing_the_response() {
        let pins = BTreeMap::from([("cart".into(), "r1".into())]);
        let mut data = serde_json::json!({"version":1,"ready":true,"environment":"shop","fixture":"draft"});
        for services in [serde_json::Value::Null, serde_json::json!({"cart":1}), serde_json::json!({"cart":"r1","other":"r2"})] {
            data["serviceRevisions"] = services;
            let server = serve(ok(&data.to_string())).await;
            let error = check_run_fixture(&server.address, "shop", "draft", &[], None, Some(&pins)).await.unwrap_err();
            assert!(error.contains("service revisions"));
            assert!(!error.contains("other"));
        }
    }

    #[tokio::test]
    async fn post_reads_must_be_advertised_by_the_live_fixture() {
        let server = serve(ok(r#"{"version":1,"environment":"demo","fixture":"v1","ready":true,"postReads":[{"service":"catalog","path":"/query"}]}"#)).await;
        let mut read = bh_core::routes::PostRead { service: "catalog".into(), path: "/query".into() };
        assert!(check_fixture_reads(&server.address, "demo", "v1", &[read.clone()]).await.is_ok());
        read.service = "orders".into();
        assert!(check_fixture_reads(&server.address, "demo", "v1", &[read]).await.is_err());
    }

    #[tokio::test]
    async fn draft_evidence_requires_the_pinned_revision_and_all_four_zero_counts() {
        let data = serde_json::json!({
            "version":1, "environment":"lab", "fixture":"cart", "ready":true,
            "draft":{"revision":"v2", "orders":0, "outbox":0, "pending":0, "enqueued":0, "other":"omit"}
        });
        let server = serve(ok(&data.to_string())).await;
        let state = read_draft(&server.address, "lab", "cart", &[], "v2", None).await.unwrap();
        state.require_empty().unwrap();
        assert_eq!(serde_json::to_value(state).unwrap(), serde_json::json!({
            "revision":"v2", "orders":0, "outbox":0, "pending":0, "enqueued":0
        }));
        assert!(read_draft(&server.address, "lab", "cart", &[], "v1", None).await.is_err());
        let read = bh_core::routes::PostRead { service:"cart".into(), path:"/lookup".into() };
        assert!(read_draft(&server.address, "lab", "cart", &[read], "v2", None).await.is_err());
        for field in ["orders", "outbox", "pending", "enqueued"] {
            for value in [serde_json::json!(1), serde_json::json!("0"), serde_json::Value::Null] {
                let mut dirty = data.clone();
                dirty["draft"][field] = value;
                let server = serve(ok(&dirty.to_string())).await;
                let error = read_draft(&server.address, "lab", "cart", &[], "v2", None).await
                    .and_then(|s| s.require_empty()).unwrap_err();
                assert!(!error.contains("omit"));
            }
        }
        let missing = serve(ok(r#"{"version":1,"environment":"lab","fixture":"cart","ready":true}"#)).await;
        assert!(read_draft(&missing.address, "lab", "cart", &[], "v2", None).await.is_err());
        assert!(check_fixture(&missing.address, "lab", "cart").await.is_ok());
    }

    #[tokio::test]
    async fn isolation_requires_an_empty_opted_in_scope_and_a_matching_receipt() {
        let mut state: DraftState = serde_json::from_value(serde_json::json!({
            "revision":"v1","orders":0,"outbox":0,"pending":0,"enqueued":0,"routing":"order-events"
        })).unwrap();
        let server = serve(ok(r#"{"version":2,"runId":"one","routing":"draft-only"}"#)).await;
        assert!(state.isolate(&server.address).await.is_err());
        state.run_id = Some("one".into());
        assert!(state.isolate(&server.address).await.is_err());
        state.can_isolate = true;
        state.enqueued = 1;
        assert!(state.isolate(&server.address).await.is_err());
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        state.enqueued = 0;
        assert!(state.isolate("https://example.invalid").await.is_err());
        state.isolate(&server.address).await.unwrap();
        let request = server.requests.lock().unwrap()[0].to_lowercase();
        assert!(request.starts_with("post /.well-known/beholder-lab/draft-only "));
        assert!(request.contains("x-beholder-lab-run: one\r\n"));
        state.run_id = Some("other".into());
        assert!(state.isolate(&server.address).await.is_err());
        let redirect = serve(http("307 Redirect", &format!("location: {}\r\n", server.address), "")).await;
        assert!(state.isolate(&redirect.address).await.is_err());
        assert_eq!(server.hits.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn scoped_draft_only_trusts_a_matching_version_two_inventory() {
        let mut data = serde_json::json!({
            "version":2, "environment":"lab", "fixture":"cart", "ready":true, "runId":"one", "pending":0,
            "draft":{"revision":"v2", "orders":0, "outbox":0, "pending":0, "enqueued":1, "runId":"foreign"}
        });
        let server = serve(ok(&data.to_string())).await;
        let state = read_run_draft(&server.address, "lab", "cart", &[], "v2", None, Some("one")).await.unwrap();
        assert!(server.requests.lock().unwrap()[0].to_lowercase().contains("x-beholder-lab-run: one\r\n"));
        assert_eq!(state.run_id.as_deref(), Some("one"));
        assert!(state.require_empty().is_err());
        for (field, value) in [("version", serde_json::json!(1)), ("runId", serde_json::json!("two")), ("pending", serde_json::json!(1))] {
            let old = std::mem::replace(&mut data[field], value);
            let server = serve(ok(&data.to_string())).await;
            assert!(read_run_draft(&server.address, "lab", "cart", &[], "v2", None, Some("one")).await.is_err());
            data[field] = old;
        }
    }

    #[tokio::test]
    async fn requires_a_live_matching_fixture_and_environment() {
        let server = serve(ok(r#"{"version":1,"environment":"br-s4","fixture":"cart-v1","ready":true}"#)).await;
        assert!(check_fixture(&server.address, "br-s4", "cart-v1").await.is_ok());
        assert!(server.requests.lock().unwrap()[0].starts_with("GET /.well-known/beholder-lab "));
        assert!(check_fixture(&server.address, "br", "cart-v1").await.is_err());
        assert!(check_fixture(&server.address, "br-s4", "cart-v2").await.is_err());
        let dirty = serve(ok(r#"{"version":1,"environment":"br-s4","fixture":"cart-v1","ready":false}"#)).await;
        assert!(check_fixture(&dirty.address, "br-s4", "cart-v1").await.is_err());
        assert!(check_fixture("http://other.invalid:8222", "br", "cart").await.is_err());
    }

    fn document(files: serde_json::Value) -> String {
        serde_json::json!({ "version": 1, "name": "local stack", "files": files }).to_string()
    }

    fn one_file() -> String {
        document(serde_json::json!([{ "id": "dev", "label": "Dev", "path": "/abs/missing.json" }]))
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-discovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn route_file(dir: &Path, name: &str, ports: &[u16]) -> String {
        let routes: Vec<_> = ports
            .iter()
            .enumerate()
            .map(|(i, port)| {
                serde_json::json!({
                    "id": format!("route{i}"),
                    "match": { "pathPrefix": format!("/v1/{i}") },
                    "target": format!("http://127.0.0.1:{port}")
                })
            })
            .collect();
        let path = dir.join(name);
        let body = serde_json::json!({ "version": 1, "name": name, "routes": routes });
        std::fs::write(&path, body.to_string()).unwrap();
        path.display().to_string()
    }

    fn closed_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn configure(dir: &Path, files: &[&String]) {
        let mut cfg = config::UiConfig::default();
        cfg.theme = "carbon".into();
        cfg.metro.port = 9100;
        cfg.apks.list_url = "https://example.com/list".into();
        cfg.routes.files = files.iter().map(|f| f.to_string()).collect();
        config::write_config(dir, &cfg).unwrap();
    }

    fn raw_config(dir: &Path) -> String {
        std::fs::read_to_string(config::config_path(dir)).unwrap()
    }

    #[tokio::test]
    async fn discovers_files_with_their_route_and_running_counts() {
        let dir = scratch("counts");
        let answering = serve(http("503 Service Unavailable", "", "")).await;
        let answering_port = answering
            .address
            .rsplit(':')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let hung = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hung_port = hung.local_addr().unwrap().port();
        let good = route_file(
            &dir,
            "dev.json",
            &[answering_port, hung_port, closed_port()],
        );
        let invalid = dir.join("invalid.json").display().to_string();
        std::fs::write(&invalid, r#"{"version":2}"#).unwrap();
        let missing = dir.join("missing.json").display().to_string();
        let server = serve(ok(&document(serde_json::json!([
            { "id": "dev", "label": "Dev", "path": good, "hint": "make dev" },
            { "id": "staging", "label": "Staging", "path": invalid },
            { "id": "other", "label": "Other", "path": missing }
        ]))))
        .await;

        let scoped = discover(&server.address, Some("staging")).await.unwrap();
        assert_eq!(scoped.files.len(), 1);
        assert_eq!(scoped.files[0].id, "staging");
        assert!(discover(&server.address, Some("absent")).await.unwrap().files.is_empty());
        assert_eq!(answering.hits.load(Ordering::SeqCst), 0);
        let found = discover(&format!("{}/", server.address), None).await.unwrap();

        assert_eq!(found.name, "local stack");
        assert_eq!(found.address, server.address);
        assert_eq!(
            found.files[0],
            DiscoveredFile {
                id: "dev".into(),
                label: "Dev".into(),
                path: good,
                hint: Some("make dev".into()),
                routes: 3,
                up: 1,
                error: None,
            }
        );
        assert_eq!(
            found.files[1].error.as_deref(),
            Some("unsupported route file version 2 (supported: 1)")
        );
        assert_eq!((found.files[1].routes, found.files[1].up), (0, 0));
        assert!(found.files[2]
            .error
            .as_ref()
            .unwrap()
            .starts_with("cannot read route file"));
        assert!(server.requests.lock().unwrap()[0]
            .starts_with("GET /.well-known/beholder-routes HTTP/1.1\r\n"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn rejects_non_local_addresses_without_a_request() {
        for address in ["http://example.com:80", "https://localhost:8090", "nope"] {
            assert!(
                matches!(
                    discover(address, None).await,
                    Err(DiscoverFailure::InvalidAddress { .. })
                ),
                "{address}"
            );
        }
    }

    #[tokio::test]
    async fn reports_nothing_answered_for_refused_non_200_and_non_json() {
        let refused = format!("http://127.0.0.1:{}", closed_port());
        let missing = serve(http("404 Not Found", "", &one_file())).await;
        let created = serve(http("201 Created", "", &one_file())).await;
        let html = serve(ok("<html></html>")).await;
        for address in [
            refused,
            missing.address.clone(),
            created.address.clone(),
            html.address.clone(),
        ] {
            assert!(
                matches!(
                    discover(&address, None).await,
                    Err(DiscoverFailure::Unreachable { .. })
                ),
                "{address}"
            );
        }
    }

    #[tokio::test]
    async fn does_not_follow_redirects() {
        let target = serve(ok(&one_file())).await;
        let location = format!(
            "location: {}/.well-known/beholder-routes\r\n",
            target.address
        );
        let server = serve(http("302 Found", &location, "")).await;
        assert!(matches!(
            discover(&server.address, None).await,
            Err(DiscoverFailure::Unreachable { .. })
        ));
        assert_eq!(server.hits.load(Ordering::SeqCst), 1);
        assert_eq!(target.hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn gives_up_after_two_seconds() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let held = tokio::spawn(async move {
            let mut streams = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                streams.push(stream);
            }
        });
        let started = Instant::now();
        let result = discover(&address, None).await;
        let elapsed = started.elapsed();
        held.abort();
        assert!(matches!(result, Err(DiscoverFailure::Unreachable { .. })));
        assert!(elapsed >= Duration::from_millis(1900), "{elapsed:?}");
        assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    }

    #[tokio::test]
    async fn caps_the_response_body_at_64_kib() {
        let padded = |size: usize| {
            let body = one_file();
            format!("{body}{}", " ".repeat(size - body.len()))
        };
        let exact = serve(ok(&padded(64 * 1024))).await;
        assert!(discover(&exact.address, None).await.is_ok());

        let sized = serve(ok(&padded(64 * 1024 + 1))).await;
        let unsized_body = format!(
            "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{}",
            padded(80 * 1024)
        );
        let streamed = serve(unsized_body.into_bytes()).await;
        for address in [sized.address.clone(), streamed.address.clone()] {
            assert_eq!(
                discover(&address, None).await,
                Err(DiscoverFailure::InvalidResponse {
                    message: "discovery document is larger than 64 KiB".into()
                })
            );
        }
    }

    #[tokio::test]
    async fn reports_an_invalid_document_with_its_message() {
        let server = serve(ok(r#"{"version":2}"#)).await;
        assert_eq!(
            discover(&server.address, None).await,
            Err(DiscoverFailure::InvalidResponse {
                message: "unsupported discovery version 2 (supported: 1)".into()
            })
        );
    }

    #[test]
    fn failures_serialize_with_a_kind() {
        assert_eq!(
            serde_json::to_value(DiscoverFailure::InvalidResponse {
                message: "m".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "invalidResponse", "message": "m" })
        );
        assert_eq!(
            serde_json::to_value(RouteConfigError::InvalidFile {
                message: "m".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "invalidFile", "message": "m" })
        );
    }

    #[tokio::test]
    async fn connecting_an_environment_replaces_its_siblings_only() {
        let dir = scratch("siblings");
        let own = route_file(&dir, "own.json", &[4000]);
        let dev = route_file(&dir, "dev.json", &[4001]);
        let staging = route_file(&dir, "staging.json", &[4002]);
        let last = route_file(&dir, "last.json", &[4003]);
        configure(&dir, &[&own, &dev, &last]);

        let siblings = [dev.clone(), staging.clone()];
        let (update, cfg) = connect(&dir, &staging, &siblings).await.unwrap();

        let expected = vec![own.clone(), last.clone(), staging.clone()];
        assert_eq!(update.files, expected);
        assert_eq!(update.name, "staging.json");
        assert_eq!(update.reset, vec![dev.clone(), staging.clone()]);
        assert_eq!(cfg.routes.files, expected);
        let saved = config::load(&dir).unwrap();
        assert_eq!(saved, cfg);
        assert_eq!(saved.theme, "carbon");
        assert_eq!(saved.metro.port, 9100);
        assert_eq!(saved.apks.list_url, "https://example.com/list");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn connecting_a_file_appends_it_once() {
        let dir = scratch("once");
        let a = route_file(&dir, "a.json", &[4000]);
        let b = route_file(&dir, "b.json", &[4001]);
        configure(&dir, &[&a]);

        connect(&dir, &b, &[]).await.unwrap();
        let before = raw_config(&dir);
        let (update, _) = connect(&dir, &b, &[]).await.unwrap();

        assert_eq!(update.files, vec![a.clone(), b.clone()]);
        assert!(update.reset.is_empty());
        assert_eq!(raw_config(&dir), before);

        let (kept, _) = connect(&dir, &a, &[a.clone(), b.clone()]).await.unwrap();
        assert_eq!(kept.files, vec![a]);
        assert_eq!(kept.reset, vec![b]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn an_invalid_file_changes_nothing() {
        let dir = scratch("invalid");
        let a = route_file(&dir, "a.json", &[4000]);
        let bad = dir.join("bad.json").display().to_string();
        std::fs::write(&bad, r#"{"version":2}"#).unwrap();
        configure(&dir, &[&a]);
        let before = raw_config(&dir);

        let result = connect(&dir, &bad, std::slice::from_ref(&a)).await;

        assert_eq!(
            result.unwrap_err(),
            RouteConfigError::InvalidFile {
                message: "unsupported route file version 2 (supported: 1)".into()
            }
        );
        assert_eq!(raw_config(&dir), before);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn an_unreadable_config_is_never_overwritten() {
        let dir = scratch("broken-config");
        let a = route_file(&dir, "a.json", &[4000]);
        let broken = "theme = \"carbon\"\n[routes\n";
        std::fs::write(config::config_path(&dir), broken).unwrap();

        let connected = connect(&dir, &a, &[]).await.unwrap_err();
        let removed = remove(&dir, &a).unwrap_err();

        for error in [connected, removed] {
            assert!(
                matches!(&error, RouteConfigError::Config { message } if message.starts_with("parse error")),
                "{error:?}"
            );
        }
        assert_eq!(raw_config(&dir), broken);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn connecting_creates_a_missing_config() {
        let dir = scratch("new-config");
        let a = route_file(&dir, "a.json", &[4000]);
        let app = dir.join("app");
        connect(&app, &a, &[]).await.unwrap();
        assert_eq!(config::load(&app).unwrap().routes.files, vec![a]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn removing_drops_one_path_and_keeps_the_rest() {
        let dir = scratch("remove");
        let (a, b, c) = (
            "/a.json".to_string(),
            "/b.json".to_string(),
            "/c.json".to_string(),
        );
        configure(&dir, &[&a, &b, &c]);

        let (update, _) = remove(&dir, &b).unwrap();

        assert_eq!(update.files, vec![a.clone(), c.clone()]);
        assert_eq!(update.reset, vec![b]);
        let saved = config::load(&dir).unwrap();
        assert_eq!(saved.routes.files, vec![a.clone(), c.clone()]);
        assert_eq!(saved.theme, "carbon");

        let before = raw_config(&dir);
        let (unchanged, _) = remove(&dir, "/gone.json").unwrap();
        assert!(unchanged.reset.is_empty());
        assert_eq!(raw_config(&dir), before);
        std::fs::remove_dir_all(&dir).ok();
    }
}
