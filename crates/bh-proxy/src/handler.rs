use crate::data::Answer;
use crate::decode::{decode_content_encoding, decode_content_encoding_prefix};
use crate::guard::{LAB_RECEIPT, LAB_RUN};
use crate::{host_matches, HostStats, MetroBypass, SharedHostRules, SharedRoutes};
use bh_core::types::*;
use bh_core::TrafficSink;
use futures::SinkExt;
use http_body::Body as HttpBodyTrait;
use http_body_util::{BodyExt, Full};
use hudsucker::{
    hyper::{header::HeaderValue, http::uri::Authority, HeaderMap, Request, Response, StatusCode},
    Body, Error, HttpContext, HttpHandler, RequestOrResponse,
};
use hudsucker::hyper_util::client::legacy::Error as ForwardError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

const ENCODED_PREFIX_MIN: usize = 1024 * 1024;

pub struct Shared {
    pub sink: Arc<dyn TrafficSink>,
    pub cap: usize,
    pub metro: MetroBypass,
    pub host_rules: SharedHostRules,
    pub host_stats: Arc<HostStats>,
    pub routes: SharedRoutes,
}

static NEXT_EXCHANGE: AtomicU64 = AtomicU64::new(1);

pub fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

#[derive(Clone)]
pub struct RecordingHttpHandler {
    shared: Arc<Shared>,
    pub(crate) run: Option<String>,
    current: Option<u64>,
    start: Option<Instant>,
    bypassing: bool,
    simulation: Option<crate::guard::SimulationResponse>,
}

impl RecordingHttpHandler {
    pub fn new(
        sink: Arc<dyn TrafficSink>,
        cap: usize,
        metro: MetroBypass,
        host_rules: SharedHostRules,
        host_stats: Arc<HostStats>,
        routes: SharedRoutes,
    ) -> Self {
        RecordingHttpHandler {
            shared: Arc::new(Shared {
                sink,
                cap,
                metro,
                host_rules,
                host_stats,
                routes,
            }),
            run: None,
            current: None,
            start: None,
            bypassing: false,
            simulation: None,
        }
    }
}

fn headers_to_domain(headers: &HeaderMap) -> Vec<Header> {
    headers
        .iter()
        .map(|(n, v)| Header {
            name: n.to_string(),
            value: String::from_utf8_lossy(v.as_bytes()).into_owned(),
        })
        .collect()
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .map(|v| v.to_str().unwrap_or_default().to_string())
}

fn take_receipt(headers: &mut HeaderMap, run: &str) -> Option<String> {
    let unique = headers.get_all(LAB_RUN).iter().count() == 1
        && headers.get_all(LAB_RECEIPT).iter().count() == 1;
    let echoed = headers.remove(LAB_RUN);
    let receipt = headers.remove(LAB_RECEIPT)?;
    if unique && echoed.as_ref().is_some_and(|value| value == run) {
        return receipt.to_str().ok().map(String::from);
    }
    None
}

fn rebuild_body(parts_headers: &mut HeaderMap, bytes: bytes::Bytes) -> Body {
    let was_chunked = parts_headers.remove("transfer-encoding").is_some();
    let needs_length =
        !bytes.is_empty() && (was_chunked || !parts_headers.contains_key("content-length"));
    if needs_length {
        if let Ok(len) = bytes.len().to_string().parse() {
            parts_headers.insert("content-length", len);
        }
    }
    Body::from(Full::new(bytes))
}

fn bad_gateway() -> Response<Body> {
    let mut res = Response::new(Body::empty());
    *res.status_mut() = StatusCode::BAD_GATEWAY;
    res
}

fn protocol_label(version: hudsucker::hyper::Version) -> String {
    match version {
        hudsucker::hyper::Version::HTTP_11 => "HTTP/1.1",
        hudsucker::hyper::Version::HTTP_2 => "HTTP/2.0",
        hudsucker::hyper::Version::HTTP_10 => "HTTP/1.0",
        _ => "HTTP",
    }
    .to_string()
}

pub(crate) fn rewrite_emulator_host(uri: &hudsucker::hyper::Uri) -> hudsucker::hyper::Uri {
    if uri.host() != Some("10.0.2.2") {
        return uri.clone();
    }
    let mut builder = hudsucker::hyper::Uri::builder();
    if let Some(scheme) = uri.scheme_str() {
        builder = builder.scheme(scheme);
    }
    let authority = match uri.port_u16() {
        Some(port) => format!("127.0.0.1:{port}"),
        None => "127.0.0.1".to_string(),
    };
    builder = builder.authority(authority);
    if let Some(pq) = uri.path_and_query() {
        builder = builder.path_and_query(pq.as_str());
    }
    builder.build().unwrap_or_else(|_| uri.clone())
}

pub(crate) fn is_metro_destination(uri: &hudsucker::hyper::Uri, metro: MetroBypass) -> bool {
    if !metro.enabled {
        return false;
    }
    let host = uri.host();
    let port = uri.port_u16();
    (host == Some("127.0.0.1") || host == Some("10.0.2.2")) && port == Some(metro.port)
}

fn host_in_bypass(host: Option<&str>, hosts: &[String]) -> bool {
    matching_pattern(host, hosts).is_some()
}

fn matching_pattern<'a>(host: Option<&str>, patterns: &'a [String]) -> Option<&'a str> {
    let host = host?;
    patterns
        .iter()
        .find(|p| host_matches(p, host))
        .map(String::as_str)
}

fn request_host(uri: &hudsucker::hyper::Uri, headers: &HeaderMap) -> Option<String> {
    match uri.host() {
        Some(host) => Some(host.to_string()),
        None => header_str(headers, "host")?
            .parse::<Authority>()
            .ok()
            .map(|a| a.host().to_string()),
    }
}

fn blocked() -> Response<Body> {
    let mut res = Response::new(Body::from("blocked by a Beholder host rule"));
    *res.status_mut() = StatusCode::FORBIDDEN;
    res
}

const MOCK_HEADER: &str = "x-beholder-mock";

fn guarded() -> Response<Body> {
    let mut res = Response::new(Body::from("blocked by the Beholder Lab guard"));
    *res.status_mut() = StatusCode::FORBIDDEN;
    res
}

fn undeclared() -> Response<Body> {
    let mut res = Response::new(Body::from("Beholder has no data declared for this request"));
    *res.status_mut() = StatusCode::NOT_IMPLEMENTED;
    res
}

fn dropped() -> Response<Body> {
    let cut = futures::stream::once(async { Err::<bytes::Bytes, _>(std::io::Error::from(std::io::ErrorKind::ConnectionReset)) });
    Response::new(Body::from_stream(cut))
}

fn guard_host(uri: &hudsucker::hyper::Uri, headers: &HeaderMap) -> String {
    request_host(uri, headers).unwrap_or_default()
}

fn bypasses_intercept(
    uri: &hudsucker::hyper::Uri,
    metro: MetroBypass,
    tls_hosts: &[String],
) -> bool {
    is_metro_destination(uri, metro) || host_in_bypass(uri.host(), tls_hosts)
}

fn apply_emulator_rewrite(uri: &mut hudsucker::hyper::Uri, headers: &mut HeaderMap) {
    let emulator_target = uri.host() == Some("10.0.2.2");
    *uri = rewrite_emulator_host(uri);
    if emulator_target {
        if let Some(value) = header_str(headers, "host")
            .as_deref()
            .and_then(rewrite_host_header_value)
        {
            if let Ok(v) = HeaderValue::from_str(&value) {
                headers.insert("host", v);
            }
        }
    }
}

fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    let has_token = |name: &str, token: &str| {
        header_str(headers, name).is_some_and(|value| {
            value
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case(token))
        })
    };
    has_token("connection", "upgrade") && has_token("upgrade", "websocket")
}

struct Forward {
    uri: hudsucker::hyper::Uri,
    host: HeaderValue,
    routed: RoutedTo,
    client: Option<(HeaderValue, HeaderValue)>,
    device_key: Option<HeaderValue>,
    failure: Option<&'static str>,
}

const SHARE_UNREACHABLE: &str = "shared environment is not reachable";
const SHARE_DENIED: &str = "this device is no longer approved on the shared environment";
const SHARE_WEBSOCKET: &str = "websockets are not supported through a shared environment";
const SHARE_INVALID: &str = "shared environment link is invalid, request was not sent";
const ROUTE_INVALID: &str = "route target is invalid, request was not sent";
const ROUTE_WEBSOCKET: &str = "websockets are not supported through a local route";

impl Forward {
    fn refused(uri: &hudsucker::hyper::Uri, routed: RoutedTo, failure: &'static str) -> Self {
        Forward {
            uri: uri.clone(),
            host: HeaderValue::from_static(""),
            routed,
            client: None,
            device_key: None,
            failure: Some(failure),
        }
    }
}

fn share_forward(
    share: &bh_core::share::ShareRouting,
    original: &hudsucker::hyper::Uri,
    path_and_query: &str,
    websocket: bool,
) -> Option<Forward> {
    let resolved = share.resolve(path_and_query)?;
    let routed = RoutedTo {
        route_id: resolved.route_id.clone(),
        target: resolved.target.clone(),
    };
    let built = resolved.authority.parse::<Authority>().ok().and_then(|authority| {
        let host = HeaderValue::from_str(authority.as_str()).ok()?;
        let uri = hudsucker::hyper::Uri::builder()
            .scheme(if share.secure { "https" } else { "http" })
            .authority(authority)
            .path_and_query(resolved.path_and_query.as_str())
            .build()
            .ok()?;
        Some((uri, host))
    });
    let Some((uri, host)) = built else {
        return Some(Forward::refused(original, routed, SHARE_INVALID));
    };
    let client = HeaderValue::from_str(&share.client_id)
        .ok()
        .zip(HeaderValue::from_str(&share.client_name).ok());
    let device_key = HeaderValue::from_str(&share.device_key)
        .ok()
        .filter(|_| !share.device_key.is_empty())
        .map(|mut value| {
            value.set_sensitive(true);
            value
        });
    let failure = if websocket {
        Some(SHARE_WEBSOCKET)
    } else if resolved.denied {
        Some(SHARE_DENIED)
    } else if resolved.unreachable {
        Some(SHARE_UNREACHABLE)
    } else {
        None
    };
    Some(Forward {
        uri,
        host,
        routed: RoutedTo {
            route_id: resolved.route_id,
            target: resolved.target,
        },
        client,
        device_key,
        failure,
    })
}

fn resolve_forward(
    routes: &SharedRoutes,
    uri: &hudsucker::hyper::Uri,
    headers: &HeaderMap,
) -> Option<Forward> {
    let websocket = is_websocket_upgrade(headers);
    let path_and_query = uri.path_and_query().map_or("/", |pq| pq.as_str());
    {
        let active = routes.read().unwrap_or_else(|e| e.into_inner());
        if let Some(share) = &active.share {
            if let Some(forward) = share_forward(share, uri, path_and_query, websocket) {
                return Some(forward);
            }
        }
    }
    let host = match uri.host() {
        Some(host) => host.to_string(),
        None => header_str(headers, "host")?
            .parse::<Authority>()
            .ok()?
            .host()
            .to_string(),
    };
    let resolved = {
        let active = routes.read().unwrap_or_else(|e| e.into_inner());
        bh_core::resolve(&active.routes, &active.enabled, &host, path_and_query)?
    };
    let routed = RoutedTo {
        route_id: resolved.route_id.clone(),
        target: resolved.target.clone(),
    };
    if websocket {
        return Some(Forward::refused(uri, routed, ROUTE_WEBSOCKET));
    }
    let built = bh_core::parse_target(&resolved.target).and_then(|_| {
        let target: hudsucker::hyper::Uri = resolved.target.parse().ok()?;
        let authority = target.authority()?.clone();
        let host = HeaderValue::from_str(authority.as_str()).ok()?;
        let uri = hudsucker::hyper::Uri::builder()
            .scheme("http")
            .authority(authority)
            .path_and_query(resolved.path_and_query.as_str())
            .build()
            .ok()?;
        Some((uri, host))
    });
    let Some((uri, host)) = built else {
        return Some(Forward::refused(uri, routed, ROUTE_INVALID));
    };
    Some(Forward {
        uri,
        host,
        routed,
        client: None,
        device_key: None,
        failure: None,
    })
}

fn rewrite_host_header_value(value: &str) -> Option<String> {
    let rest = value.strip_prefix("10.0.2.2")?;
    if rest.is_empty() || rest.starts_with(':') {
        Some(format!("127.0.0.1{rest}"))
    } else {
        None
    }
}

impl HttpHandler for RecordingHttpHandler {
    async fn handle_request(
        &mut self,
        _ctx: &HttpContext,
        req: Request<Body>,
    ) -> RequestOrResponse {
        if self.run != self.shared.host_stats.guard.simulation_run() {
            self.bypassing = true;
            return guarded().into();
        }
        let blocked_by = {
            let rules = self.shared.host_rules.read().unwrap_or_else(|e| e.into_inner());
            matching_pattern(req.uri().host(), &rules.block).map(str::to_string)
        };
        if let Some(pattern) = blocked_by {
            self.shared.host_stats.record_hit(&pattern);
            self.bypassing = true;
            return blocked().into();
        }
        if req.method() == hudsucker::hyper::Method::CONNECT {
            if self.shared.host_stats.guard.local_only() {
                let rules = self.shared.host_rules.read().unwrap_or_else(|e| e.into_inner());
                if bypasses_intercept(req.uri(), self.shared.metro, &rules.bypass)
                    || matching_pattern(req.uri().host(), &rules.skip).is_some() {
                    self.bypassing = true;
                    return guarded().into();
                }
            }
            let hidden = {
                let rules = self.shared.host_rules.read().unwrap_or_else(|e| e.into_inner());
                host_in_bypass(req.uri().host(), &rules.bypass) || matching_pattern(req.uri().host(), &rules.skip).is_some()
            };
            if hidden && self.shared.host_stats.data.refuse_hidden(req.uri().host().unwrap_or_default()) {
                self.bypassing = true;
                return undeclared().into();
            }
            let (mut parts, body) = req.into_parts();
            parts.uri = rewrite_emulator_host(&parts.uri);
            return Request::from_parts(parts, body).into();
        }
        let bypass = is_metro_destination(req.uri(), self.shared.metro);
        self.bypassing = bypass;
        if bypass {
            if self.shared.host_stats.guard.local_only() {
                return guarded().into();
            }
            let (mut parts, body) = req.into_parts();
            apply_emulator_rewrite(&mut parts.uri, &mut parts.headers);
            return Request::from_parts(parts, body).into();
        }
        if let Some(host) = request_host(req.uri(), req.headers()) {
            self.shared.host_stats.record_decrypted(&host);
        }
        let id = NEXT_EXCHANGE.fetch_add(1, Ordering::SeqCst);
        self.current = Some(id);
        self.simulation = None;
        self.start = Some(Instant::now());

        let (mut parts, body) = req.into_parts();
        let method = parts.method.to_string();
        let uri = parts.uri.clone();
        let url = if uri.host().is_some() {
            uri.to_string()
        } else {
            let host = header_str(&parts.headers, "host").unwrap_or_default();
            let pq = uri
                .path_and_query()
                .map(|pq| pq.as_str().to_string())
                .unwrap_or_else(|| "/".into());
            format!("https://{}{}", host, pq)
        };
        let host = uri
            .host()
            .map(|h| h.to_string())
            .unwrap_or_else(|| header_str(&parts.headers, "host").unwrap_or_default());
        let path = uri.path().to_string();
        if self.run.is_some() {
            parts.headers.remove(LAB_RUN);
        }
        let hdrs = headers_to_domain(&parts.headers);
        let mime = header_str(&parts.headers, "content-type");

        let collected = body.collect().await;
        let request_failed = collected.is_err();
        let mut sent = bytes::Bytes::new();
        let (body_capture, rebuilt_body) = match collected {
            Ok(collected) => {
                let bytes = collected.to_bytes();
                sent = bytes.clone();
                let cap_bytes = if bytes.len() > self.shared.cap {
                    bytes.slice(0..self.shared.cap)
                } else {
                    bytes.clone()
                };
                let capture = BodyCapture::from_bytes(&cap_bytes, mime, self.shared.cap);
                let rebuilt = rebuild_body(&mut parts.headers, bytes);
                (Some(capture), rebuilt)
            }
            Err(_) => (None, Body::empty()),
        };

        let forward = resolve_forward(&self.shared.routes, &uri, &parts.headers);
        let guard = &self.shared.host_stats.guard;
        let websocket = is_websocket_upgrade(&parts.headers);
        let device = self.shared.host_stats.device();
        let asked_host = guard_host(&uri, &parts.headers);
        let ask = crate::mocks::Ask {
            method: parts.method.as_str(), host: &asked_host, path: uri.path(), query: uri.query().unwrap_or_default(), body: &sent, device: &device,
        };
        let today = chrono::Local::now().date_naive();
        let answer = || self.shared.host_stats.data.answer(&ask, websocket, forward.is_some(), today);
        let own = match (self.run.is_none() && !request_failed && guard.only_refuses()).then(answer).flatten() {
            Some(Answer::Reply(reply)) => Some(reply),
            _ => None,
        };
        let destination = if own.is_some() {
            guard.saw(uri.path());
            Ok(crate::guard::Destination::Normal)
        } else {
            guard.destination(ask.method, ask.host, ask.path, forward.as_ref().map(|f| &f.routed), self.run.as_deref())
        };
        let lookup = matches!(destination, Ok(crate::guard::Destination::Status));
        let simulation = lookup || matches!(destination, Ok(crate::guard::Destination::Simulation));
        let redact = simulation || (destination.is_err() && (self.run.is_some() || self.shared.host_stats.guard.local_only()));
        let mut unknown = false;
        let mock = if own.is_some() {
            own
        } else if matches!(destination, Ok(crate::guard::Destination::Normal)) && !request_failed {
            match answer() {
                Some(Answer::Reply(reply)) => Some(reply),
                Some(Answer::Pass) => None,
                Some(Answer::Unknown) => {
                    unknown = true;
                    None
                }
                None if websocket => None,
                None => crate::mocks::reply(&self.shared.routes.read().unwrap_or_else(|e| e.into_inner()).mocks, &ask, today),
            }
        } else {
            None
        };
        let routed = match &mock {
            Some(mock) => Some(RoutedTo { route_id: format!("mock:{}", mock.id), target: "mock".into() }),
            None => forward.as_ref().map(|f| f.routed.clone()),
        };

        self.shared.sink.emit(TrafficEvent::ExchangeStarted {
            id,
            request: HttpRequest {
                method,
                url: if redact { url.split('?').next().unwrap_or_default().to_string() } else { url },
                host,
                path,
                headers: if redact { Vec::new() } else { hdrs },
                body: if redact { None } else { body_capture },
                started_at: now_ms(),
                routed,
            },
        });

        if let Err(line) = destination {
            self.shared.sink.emit(TrafficEvent::ExchangeFailed {
                id,
                error: format!("blocked by the Lab guard: {line}"),
            });
            self.bypassing = true;
            return guarded().into();
        }

        if unknown {
            self.shared.sink.emit(TrafficEvent::ExchangeFailed {
                id,
                error: "no data declared for this request, it was not sent".into(),
            });
            self.bypassing = true;
            return undeclared().into();
        }

        if let Some(mock) = mock.as_ref().filter(|m| m.lost) {
            self.shared.sink.emit(TrafficEvent::ExchangeFailed {
                id,
                error: format!("connection lost by mock {}", mock.id),
            });
            self.bypassing = true;
            return dropped().into();
        }

        if let Some(mock) = mock {
            let elapsed = self.start.map(|s| s.elapsed().as_millis() as u64);
            let mime = "application/json";
            self.shared.sink.emit(TrafficEvent::ExchangeCompleted {
                id,
                response: HttpResponse {
                    status: mock.status,
                    headers: vec![
                        Header { name: "content-type".into(), value: mime.into() },
                        Header { name: MOCK_HEADER.into(), value: mock.id.clone() },
                    ],
                    body: Some(BodyCapture::from_bytes(mock.body.as_bytes(), Some(mime.into()), self.shared.cap)),
                    ended_at: now_ms(),
                },
                timing: Timing { ttfb_ms: elapsed, download_ms: Some(0), total_ms: elapsed },
                protocol: protocol_label(parts.version),
            });
            self.bypassing = true;
            return Response::builder()
                .status(mock.status)
                .header("content-type", mime)
                .header(MOCK_HEADER, mock.id)
                .body(Body::from(mock.body))
                .unwrap_or_else(|_| bad_gateway())
                .into();
        }

        let route_failure = forward.as_ref().and_then(|f| f.failure);
        if !simulation && !request_failed && route_failure.is_none() && is_websocket_upgrade(&parts.headers) {
            let elapsed = self.start.map(|s| s.elapsed().as_millis() as u64);
            self.shared.sink.emit(TrafficEvent::ExchangeCompleted {
                id,
                response: HttpResponse {
                    status: StatusCode::SWITCHING_PROTOCOLS.as_u16(),
                    headers: vec![
                        Header {
                            name: "connection".into(),
                            value: "Upgrade".into(),
                        },
                        Header {
                            name: "upgrade".into(),
                            value: "websocket".into(),
                        },
                    ],
                    body: None,
                    ended_at: now_ms(),
                },
                timing: Timing {
                    ttfb_ms: elapsed,
                    download_ms: Some(0),
                    total_ms: elapsed,
                },
                protocol: protocol_label(parts.version),
            });
        }

        if request_failed {
            self.shared.sink.emit(TrafficEvent::ExchangeFailed {
                id,
                error: "request body read failed".to_string(),
            });
            return bad_gateway().into();
        }

        if let Some(error) = route_failure {
            self.shared.sink.emit(TrafficEvent::ExchangeFailed {
                id,
                error: error.to_string(),
            });
            return bad_gateway().into();
        }

        if simulation {
            let Some(route) = forward else { return guarded().into() };
            let base = route.routed.target.trim_end_matches('/');
            let suffix = if lookup { "/status" } else { "" };
            let Ok(target) = format!("{base}{}{suffix}", bh_core::routes::SIMULATION_PATH).parse::<hudsucker::hyper::Uri>() else {
                return guarded().into();
            };
            let Some(authority) = target.authority().and_then(|a| HeaderValue::from_str(a.as_str()).ok()) else {
                return guarded().into();
            };
            let guard = &self.shared.host_stats.guard;
            self.simulation = if lookup {
                guard.start_lookup(self.run.clone())
            } else {
                guard.start_simulation(uri.path(), self.run.clone())
            };
            if self.simulation.is_none() {
                self.shared.sink.emit(TrafficEvent::ExchangeFailed {
                    id,
                    error: if lookup { "No interrupted submission to check" } else { "The local simulation allows one submission per run" }.into(),
                });
                self.bypassing = true;
                return guarded().into();
            }
            parts.uri = target;
            parts.headers.clear();
            if let Some(run) = self.simulation.as_ref().and_then(|s| s.run.as_ref()) {
                let Ok(value) = HeaderValue::from_str(run) else { return guarded().into() };
                parts.headers.insert(LAB_RUN, value);
            }
            parts.headers.insert("host", authority);
            parts.headers.insert("content-type", HeaderValue::from_static("application/json"));
            return Request::from_parts(parts, if lookup { Body::empty() } else { rebuilt_body }).into();
        }
        match forward {
            Some(forward) => {
                if matches!(destination, Ok(crate::guard::Destination::DraftRead)) {
                    let Some(value) = self.run.as_deref().and_then(|id| HeaderValue::from_str(id).ok()) else { return guarded().into() };
                    parts.headers.insert(LAB_RUN, value);
                }
                parts.uri = forward.uri;
                parts.headers.insert("host", forward.host);
                if let Some((id, name)) = forward.client {
                    parts.headers.insert("beholder-client-id", id);
                    parts.headers.insert("beholder-client", name);
                }
                if let Some(key) = forward.device_key {
                    parts.headers.insert("beholder-device-key", key);
                }
            }
            None => apply_emulator_rewrite(&mut parts.uri, &mut parts.headers),
        }

        Request::from_parts(parts, rebuilt_body).into()
    }

    async fn handle_error(&mut self, _ctx: &HttpContext, err: ForwardError) -> Response<Body> {
        if let Some(response) = self.simulation.take() {
            let _ = response.result.set(crate::guard::SimulationResult::Interrupted);
        }
        if let Some(id) = self.current.filter(|_| !self.bypassing) {
            let mut error = err.to_string();
            let mut source = std::error::Error::source(&err);
            while let Some(cause) = source {
                error = format!("{error}: {cause}");
                source = cause.source();
            }
            let root = self
                .shared
                .routes
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .share
                .as_ref()
                .map(|share| share.root.trim_start_matches('/').to_string());
            if let Some(token) = root.filter(|token| !token.is_empty()) {
                error = error.replace(&token, "redacted");
            }
            self.shared
                .sink
                .emit(TrafficEvent::ExchangeFailed { id, error });
        }
        bad_gateway()
    }

    async fn handle_response(&mut self, _ctx: &HttpContext, res: Response<Body>) -> Response<Body> {
        if self.bypassing {
            return res;
        }
        let id = self.current.unwrap_or(0);
        let start = self.start;
        let ttfb_ms = start.map(|s| s.elapsed().as_millis() as u64);

        let (mut parts, mut body) = res.into_parts();
        let simulation = self.simulation.take().map(|response| {
            let receipt = response.run.as_deref().and_then(|run| take_receipt(&mut parts.headers, run));
            (response.result, receipt)
        });
        let mime = header_str(&parts.headers, "content-type");
        let encoding = header_str(&parts.headers, "content-encoding");
        let exact = HttpBodyTrait::size_hint(&body).exact();

        if !matches!(exact, Some(size) if size as usize <= 16 * 1024 * 1024) {
            let sink = self.shared.sink.clone();
            let cap = self.shared.cap;
            let status = parts.status.as_u16();
            let event_headers = headers_to_domain(&parts.headers);
            let protocol = protocol_label(parts.version);
            let (mut tx, rx) =
                futures::channel::mpsc::channel::<Result<bytes::Bytes, Error>>(32);
            let encoded = encoding.is_some();
            let keep = if encoded {
                cap.saturating_mul(8).max(ENCODED_PREFIX_MIN)
            } else {
                cap
            };
            tokio::spawn(async move {
                let mut prefix: Vec<u8> = Vec::new();
                let mut total = 0usize;
                let mut stream_error: Option<String> = None;
                while let Some(frame) = body.frame().await {
                    match frame {
                        Ok(f) => {
                            let data = match f.into_data() {
                                Ok(d) => d,
                                Err(_) => continue,
                            };
                            total += data.len();
                            if prefix.len() < keep {
                                let take = std::cmp::min(keep - prefix.len(), data.len());
                                prefix.extend_from_slice(&data[..take]);
                            }
                            if tx.send(Ok(data)).await.is_err() {
                                if simulation.is_some() {
                                    stream_error = Some("Simulation response interrupted".into());
                                }
                                break;
                            }
                        }
                        Err(e) => {
                            stream_error = Some(e.to_string());
                            let _ = tx.send(Err(e)).await;
                            break;
                        }
                    }
                }
                if let Some(error) = stream_error {
                    sink.emit(TrafficEvent::ExchangeFailed { id, error });
                    return;
                }
                if let Some((result, receipt)) = simulation {
                    let _ = result.set(crate::guard::SimulationResult::Response(status, receipt));
                }
                let capture = match decode_content_encoding_prefix(
                    &prefix,
                    encoding.as_deref(),
                ) {
                    Some(decoded) => {
                        let complete = total <= prefix.len();
                        let mut capture = BodyCapture::from_prefix(
                            &decoded[..decoded.len().min(cap)],
                            mime,
                            cap,
                            if complete { decoded.len() } else { decoded.len().max(cap + 1) },
                        )
                        .with_wire_size(total);
                        if !complete {
                            capture.truncated = true;
                        }
                        capture
                    }
                    None => BodyCapture::from_prefix(
                        &prefix[..prefix.len().min(cap)],
                        mime,
                        cap,
                        total,
                    ),
                };
                let total_ms = start.map(|s| s.elapsed().as_millis() as u64);
                let download_ms = total_ms.map(|t| t.saturating_sub(ttfb_ms.unwrap_or(0)));
                sink.emit(TrafficEvent::ExchangeCompleted {
                    id,
                    response: HttpResponse {
                        status,
                        headers: event_headers,
                        body: Some(capture),
                        ended_at: now_ms(),
                    },
                    timing: Timing {
                        ttfb_ms,
                        download_ms: Some(download_ms.unwrap_or(0)),
                        total_ms,
                    },
                    protocol,
                });
            });
            return Response::from_parts(parts, Body::from_stream(rx));
        }

        let collected = match body.collect().await {
            Ok(collected) => collected,
            Err(e) => {
                self.shared.sink.emit(TrafficEvent::ExchangeFailed {
                    id,
                    error: e.to_string(),
                });
                return bad_gateway();
            }
        };
        if let Some((result, receipt)) = simulation {
            let _ = result.set(crate::guard::SimulationResult::Response(parts.status.as_u16(), receipt));
        }
        let bytes = collected.to_bytes();
        let decoded =
            decode_content_encoding(&bytes, encoding.as_deref()).unwrap_or_else(|| bytes.to_vec());
        let body_capture =
            Some(BodyCapture::from_bytes(&decoded, mime, self.shared.cap).with_wire_size(bytes.len()));
        let final_body = rebuild_body(&mut parts.headers, bytes);

        let total_ms = start.map(|s| s.elapsed().as_millis() as u64);
        let download_ms = total_ms.map(|t| t.saturating_sub(ttfb_ms.unwrap_or(0)));

        self.shared.sink.emit(TrafficEvent::ExchangeCompleted {
            id,
            response: HttpResponse {
                status: parts.status.as_u16(),
                headers: headers_to_domain(&parts.headers),
                body: body_capture,
                ended_at: now_ms(),
            },
            timing: Timing {
                ttfb_ms,
                download_ms: Some(download_ms.unwrap_or(0)),
                total_ms,
            },
            protocol: protocol_label(parts.version),
        });

        Response::from_parts(parts, final_body)
    }

    async fn should_intercept(&mut self, _ctx: &HttpContext, req: &Request<Body>) -> bool {
        let skipped_by = {
            let rules = self.shared.host_rules.read().unwrap_or_else(|e| e.into_inner());
            if let Some(pattern) = matching_pattern(req.uri().host(), &rules.skip) {
                Some(pattern.to_string())
            } else if bypasses_intercept(req.uri(), self.shared.metro, &rules.bypass) {
                return false;
            } else {
                None
            }
        };
        if let Some(pattern) = skipped_by {
            self.shared.host_stats.record_hit(&pattern);
            return false;
        }
        if let Some(host) = req.uri().host() {
            self.shared.host_stats.record_connect(host);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(s: &str) -> hudsucker::hyper::Uri {
        s.parse().unwrap()
    }

    #[test]
    fn simulation_headers_are_private_and_must_be_unambiguous() {
        for (run, duplicate, valid) in [
            ("current", None, true), ("other", None, false),
            ("current", Some(LAB_RUN), false), ("current", Some(LAB_RECEIPT), false),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(LAB_RUN, HeaderValue::from_static(run));
            headers.insert(LAB_RECEIPT, HeaderValue::from_static("proof"));
            if let Some(name) = duplicate {
                headers.append(name, HeaderValue::from_static("extra"));
            }
            assert_eq!(take_receipt(&mut headers, "current").as_deref(), valid.then_some("proof"));
            assert!(headers.is_empty());
        }
    }

    #[test]
    fn rewrites_only_10_0_2_2_host() {
        assert_eq!(
            rewrite_emulator_host(&uri("http://10.0.2.2:8081/index.bundle?platform=android"))
                .to_string(),
            "http://127.0.0.1:8081/index.bundle?platform=android"
        );
        assert_eq!(
            rewrite_emulator_host(&uri("http://example.com/x?y=1")).to_string(),
            "http://example.com/x?y=1"
        );
        assert_eq!(
            rewrite_emulator_host(&uri("http://127.0.0.1:8081/status")).to_string(),
            "http://127.0.0.1:8081/status"
        );
    }

    #[test]
    fn preserves_port_path_query_and_default_port() {
        assert_eq!(
            rewrite_emulator_host(&uri("http://10.0.2.2/status")).to_string(),
            "http://127.0.0.1/status"
        );
        assert_eq!(
            rewrite_emulator_host(&uri("http://10.0.2.2:8081/a/b?c=d&e=f")).to_string(),
            "http://127.0.0.1:8081/a/b?c=d&e=f"
        );
    }

    #[test]
    fn rewrites_connect_authority_form() {
        assert_eq!(
            rewrite_emulator_host(&uri("10.0.2.2:8081")).to_string(),
            "127.0.0.1:8081"
        );
        assert_eq!(
            rewrite_emulator_host(&uri("example.com:443")).to_string(),
            "example.com:443"
        );
    }

    #[test]
    fn host_header_value_rewrites_only_exact_emulator_host() {
        assert_eq!(
            rewrite_host_header_value("10.0.2.2").as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(
            rewrite_host_header_value("10.0.2.2:8081").as_deref(),
            Some("127.0.0.1:8081")
        );
        assert_eq!(rewrite_host_header_value("example.com"), None);
        assert_eq!(rewrite_host_header_value("10.0.2.2.evil.com"), None);
    }

    #[test]
    fn metro_destination_matches_loopback_and_emulator_on_port() {
        let metro = MetroBypass {
            port: 8081,
            enabled: true,
        };
        assert!(is_metro_destination(
            &uri("http://127.0.0.1:8081/status"),
            metro
        ));
        assert!(is_metro_destination(
            &uri("http://10.0.2.2:8081/index.bundle?platform=android"),
            metro
        ));
        assert!(is_metro_destination(&uri("ws://127.0.0.1:8081/hmr"), metro));
        assert!(!is_metro_destination(
            &uri("http://127.0.0.1:8082/status"),
            metro
        ));
        assert!(!is_metro_destination(
            &uri("http://10.0.2.2:9999/status"),
            metro
        ));
        assert!(!is_metro_destination(
            &uri("http://example.com:8081/x"),
            metro
        ));
        assert!(!is_metro_destination(&uri("http://127.0.0.1/status"), metro));
        assert!(!is_metro_destination(
            &uri("http://localhost:8081/status"),
            metro
        ));
    }

    #[test]
    fn metro_destination_requires_enabled() {
        let metro = MetroBypass {
            port: 8081,
            enabled: false,
        };
        assert!(!is_metro_destination(
            &uri("http://127.0.0.1:8081/status"),
            metro
        ));
        assert!(!is_metro_destination(&uri("http://10.0.2.2:8081/x"), metro));
    }

    #[test]
    fn bypass_host_requires_exact_case_insensitive_match() {
        let hosts = vec!["google.com".to_string(), "LocalHost".to_string()];
        assert!(host_in_bypass(Some("google.com"), &hosts));
        assert!(host_in_bypass(Some("GOOGLE.com"), &hosts));
        assert!(host_in_bypass(Some("Google.COM"), &hosts));
        assert!(host_in_bypass(Some("localhost"), &hosts));
        assert!(host_in_bypass(Some("LOCALHOST"), &hosts));
    }

    #[test]
    fn bypass_host_rejects_subdomains_suffixes_and_missing_host() {
        let hosts = vec!["google.com".to_string()];
        assert!(!host_in_bypass(Some("www.google.com"), &hosts));
        assert!(!host_in_bypass(Some("evilgoogle.com"), &hosts));
        assert!(!host_in_bypass(Some("google.com.evil.com"), &hosts));
        assert!(!host_in_bypass(Some("www.google.com.evil.com"), &hosts));
        assert!(!host_in_bypass(None, &hosts));
        assert!(!host_in_bypass(Some("google.com"), &[]));
    }

    #[test]
    fn intercept_gate_decision_matrix() {
        let hosts = vec!["localhost".to_string()];
        let metro_on = MetroBypass {
            port: 8081,
            enabled: true,
        };
        let metro_off = MetroBypass {
            port: 8081,
            enabled: false,
        };

        assert!(bypasses_intercept(
            &uri("localhost:9443"),
            metro_off,
            &hosts
        ));
        assert!(bypasses_intercept(
            &uri("LOCALHOST:9443"),
            metro_off,
            &hosts
        ));
        assert!(bypasses_intercept(
            &uri("https://localhost/x"),
            metro_off,
            &hosts
        ));
        assert!(!bypasses_intercept(
            &uri("example.com:443"),
            metro_off,
            &hosts
        ));
        assert!(!bypasses_intercept(
            &uri("sub.localhost:443"),
            metro_off,
            &hosts
        ));

        let wild = vec!["*.b2clogin.com".to_string()];
        assert!(bypasses_intercept(
            &uri("Tenant.b2clogin.com:443"),
            metro_off,
            &wild
        ));
        assert!(!bypasses_intercept(&uri("b2clogin.com:443"), metro_off, &wild));
        assert!(!bypasses_intercept(
            &uri("evilb2clogin.com:443"),
            metro_off,
            &wild
        ));

        assert!(bypasses_intercept(&uri("127.0.0.1:8081"), metro_on, &[]));
        assert!(bypasses_intercept(&uri("10.0.2.2:8081"), metro_on, &[]));
        assert!(!bypasses_intercept(&uri("127.0.0.1:8081"), metro_off, &[]));
        assert!(!bypasses_intercept(&uri("127.0.0.1:8082"), metro_on, &[]));
        assert!(!bypasses_intercept(&uri("example.com:8081"), metro_on, &[]));
    }
}
