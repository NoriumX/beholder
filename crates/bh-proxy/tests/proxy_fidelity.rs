use bh_core::types::{BodyCapture, HttpResponse, TrafficEvent, WsEvent};
use bh_core::RecordingSink;
use futures::{SinkExt, StreamExt};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

const CAP: usize = 64;

async fn start_proxy(sink: Arc<RecordingSink>) -> bh_proxy::ProxyHandle {
    let ca = bh_ca::generate_ca().unwrap();
    bh_proxy::start_mitm(
        0,
        &ca,
        CAP,
        sink,
        bh_proxy::MetroBypass {
            port: 8081,
            enabled: false,
        },
        Vec::new(),
        Default::default(),
    )
    .await
    .unwrap()
}

async fn read_head(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

async fn spawn_upstream<F, Fut>(handler: F) -> u16
where
    F: Fn(TcpStream) -> Fut + Send + Sync + Clone + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            if let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(handler.clone()(stream));
            }
        }
    });
    port
}

async fn raw_via_proxy(proxy: u16, request: &str) -> Vec<u8> {
    let mut client = TcpStream::connect(("127.0.0.1", proxy)).await.unwrap();
    client.write_all(request.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), client.read_to_end(&mut out)).await;
    out
}

fn head_text(raw: &[u8]) -> String {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| p + 4)
        .unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).to_lowercase()
}

fn events_of(sink: &RecordingSink) -> Vec<TrafficEvent> {
    sink.events.lock().unwrap().clone()
}

async fn wait_until<F: Fn(&[TrafficEvent]) -> bool>(sink: &RecordingSink, pred: F) -> bool {
    for _ in 0..200 {
        if pred(&events_of(sink)) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    false
}

fn started_id(events: &[TrafficEvent], path: &str) -> Option<u64> {
    events.iter().find_map(|e| match e {
        TrafficEvent::ExchangeStarted { id, request } if request.path == path => Some(*id),
        _ => None,
    })
}

fn completed(events: &[TrafficEvent], id: u64) -> Option<HttpResponse> {
    events.iter().find_map(|e| match e {
        TrafficEvent::ExchangeCompleted { id: i, response, .. } if *i == id => {
            Some(response.clone())
        }
        _ => None,
    })
}

fn failed(events: &[TrafficEvent], id: u64) -> bool {
    events
        .iter()
        .any(|e| matches!(e, TrafficEvent::ExchangeFailed { id: i, .. } if *i == id))
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn numbers_text() -> String {
    (0..3000)
        .map(|n| format!("n{n}"))
        .collect::<Vec<_>>()
        .join(",")
}

#[tokio::test]
async fn s1_truncated_response_body_fails_exchange() {
    let up = spawn_upstream(|mut s| async move {
        let _ = read_head(&mut s).await;
        s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: 1000\r\nconnection: close\r\n\r\n0123456789")
            .await
            .unwrap();
        s.flush().await.unwrap();
    })
    .await;
    let sink = Arc::new(RecordingSink::default());
    let handle = start_proxy(sink.clone()).await;

    let req = format!(
        "GET http://127.0.0.1:{up}/trunc HTTP/1.1\r\nhost: 127.0.0.1:{up}\r\nconnection: close\r\n\r\n"
    );
    let raw = raw_via_proxy(handle.port, &req).await;
    assert!(
        head_text(&raw).starts_with("http/1.1 502"),
        "client head: {}",
        head_text(&raw)
    );

    assert!(wait_until(&sink, |e| started_id(e, "/trunc").is_some_and(|id| failed(e, id) || completed(e, id).is_some())).await);
    let events = events_of(&sink);
    let id = started_id(&events, "/trunc").unwrap();
    assert!(failed(&events, id), "expected ExchangeFailed");
    assert!(completed(&events, id).is_none(), "must not complete");
    handle.stop().await;
}

#[tokio::test]
async fn s1_truncated_request_body_fails_exchange() {
    let up = spawn_upstream(|mut s| async move {
        let _ = read_head(&mut s).await;
        s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok")
            .await
            .unwrap();
    })
    .await;
    let sink = Arc::new(RecordingSink::default());
    let handle = start_proxy(sink.clone()).await;

    let mut client = TcpStream::connect(("127.0.0.1", handle.port)).await.unwrap();
    let req = format!(
        "POST http://127.0.0.1:{up}/reqtrunc HTTP/1.1\r\nhost: 127.0.0.1:{up}\r\ncontent-length: 100\r\n\r\n12345"
    );
    client.write_all(req.as_bytes()).await.unwrap();
    client.shutdown().await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(3), client.read_to_end(&mut out)).await;

    tokio::time::sleep(Duration::from_millis(300)).await;
    let events = events_of(&sink);
    if let Some(id) = started_id(&events, "/reqtrunc") {
        assert!(completed(&events, id).is_none(), "must not complete");
        assert!(failed(&events, id), "expected ExchangeFailed");
    } else {
        panic!("no ExchangeStarted");
    }
    handle.stop().await;
}

#[tokio::test]
async fn s2_head_keeps_upstream_content_length_and_get_gains_none() {
    let heads: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = heads.clone();
    let up = spawn_upstream(move |mut s| {
        let seen = seen.clone();
        async move {
            let head = read_head(&mut s).await;
            seen.lock().unwrap().push(head.clone());
            if head.starts_with("HEAD") {
                s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: 12345\r\nconnection: close\r\n\r\n")
                    .await
                    .unwrap();
            } else if head.contains("/nocontent") {
                s.write_all(b"HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n")
                    .await
                    .unwrap();
            } else {
                s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok")
                    .await
                    .unwrap();
            }
        }
    })
    .await;
    let sink = Arc::new(RecordingSink::default());
    let handle = start_proxy(sink.clone()).await;

    let raw = raw_via_proxy(
        handle.port,
        &format!("HEAD http://127.0.0.1:{up}/head HTTP/1.1\r\nhost: 127.0.0.1:{up}\r\nconnection: close\r\n\r\n"),
    )
    .await;
    let head = head_text(&raw);
    assert!(head.contains("content-length: 12345"), "head response: {head}");

    let raw = raw_via_proxy(
        handle.port,
        &format!("GET http://127.0.0.1:{up}/get HTTP/1.1\r\nhost: 127.0.0.1:{up}\r\nconnection: close\r\n\r\n"),
    )
    .await;
    assert!(String::from_utf8_lossy(&raw).ends_with("ok"));
    let get_head = heads
        .lock()
        .unwrap()
        .iter()
        .find(|h| h.contains("/get"))
        .cloned()
        .unwrap()
        .to_lowercase();
    assert!(
        !get_head.contains("content-length"),
        "upstream saw: {get_head}"
    );

    let raw = raw_via_proxy(
        handle.port,
        &format!("GET http://127.0.0.1:{up}/nocontent HTTP/1.1\r\nhost: 127.0.0.1:{up}\r\nconnection: close\r\n\r\n"),
    )
    .await;
    let head = head_text(&raw);
    assert!(head.starts_with("http/1.1 204"), "204 head: {head}");
    assert!(!head.contains("content-length"), "204 head: {head}");
    handle.stop().await;
}

async fn serve_chunked_gzip(mut s: TcpStream) {
    let head = read_head(&mut s).await;
    let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
    let plain = numbers_text();
    let body = if path.ends_with("/small") {
        gzip(b"{\"ok\":true}")
    } else {
        gzip(plain.as_bytes())
    };
    s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-encoding: gzip\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n")
        .await
        .unwrap();
    for piece in body.chunks(50) {
        s.write_all(format!("{:x}\r\n", piece.len()).as_bytes())
            .await
            .unwrap();
        s.write_all(piece).await.unwrap();
        s.write_all(b"\r\n").await.unwrap();
        s.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    s.write_all(b"0\r\n\r\n").await.unwrap();
}

fn capture_of(events: &[TrafficEvent], path: &str) -> Option<BodyCapture> {
    let id = started_id(events, path)?;
    completed(events, id)?.body
}

#[tokio::test]
async fn s3_chunked_compressed_over_cap_decodes_prefix() {
    let up = spawn_upstream(serve_chunked_gzip).await;
    let sink = Arc::new(RecordingSink::default());
    let handle = start_proxy(sink.clone()).await;

    for path in ["/big", "/small"] {
        let raw = raw_via_proxy(
            handle.port,
            &format!("GET http://127.0.0.1:{up}{path} HTTP/1.1\r\nhost: 127.0.0.1:{up}\r\nconnection: close\r\n\r\n"),
        )
        .await;
        assert!(head_text(&raw).starts_with("http/1.1 200"));
    }
    assert!(wait_until(&sink, |e| capture_of(e, "/big").is_some() && capture_of(e, "/small").is_some()).await);
    let events = events_of(&sink);

    let big = capture_of(&events, "/big").unwrap();
    assert!(!big.is_binary, "capture: {big:?}");
    assert!(big.truncated);
    assert_eq!(big.text.len(), CAP);
    assert!(big.text.starts_with("n0,n1,n2,n3"), "text: {}", big.text);
    assert!(big.wire_size.is_some());

    let small = capture_of(&events, "/small").unwrap();
    assert_eq!(small.text, "{\"ok\":true}");
    assert!(!small.truncated);
    handle.stop().await;
}

#[tokio::test]
async fn s4_websocket_single_open_shared_id_close_and_101_exchange() {
    let up = spawn_upstream(|s| async move {
        let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
        while let Some(Ok(msg)) = ws.next().await {
            if msg.is_text() {
                ws.send(msg).await.unwrap();
            } else if msg.is_close() {
                break;
            }
        }
    })
    .await;
    let sink = Arc::new(RecordingSink::default());
    let handle = start_proxy(sink.clone()).await;

    let mut client = TcpStream::connect(("127.0.0.1", handle.port)).await.unwrap();
    let req = format!(
        "GET http://127.0.0.1:{up}/ws HTTP/1.1\r\nhost: 127.0.0.1:{up}\r\nconnection: Upgrade\r\nupgrade: websocket\r\nsec-websocket-version: 13\r\nsec-websocket-key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    client.write_all(req.as_bytes()).await.unwrap();
    let head = read_head(&mut client).await;
    assert!(head.starts_with("HTTP/1.1 101"), "head: {head}");
    let mut ws = WebSocketStream::from_raw_socket(client, Role::Client, None).await;
    ws.send(Message::text("hello")).await.unwrap();
    let echoed = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(echoed.into_text().unwrap(), "hello");
    ws.close(None).await.unwrap();
    drop(ws);

    let has_closed = |e: &[TrafficEvent]| {
        e.iter()
            .any(|x| matches!(x, TrafficEvent::Ws(WsEvent::Closed { .. })))
    };
    let closed_seen = wait_until(&sink, has_closed).await;
    let events = events_of(&sink);

    let opened: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            TrafficEvent::Ws(WsEvent::Opened { id, .. }) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(opened.len(), 1, "opened: {opened:?}");
    let frame_ids: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            TrafficEvent::Ws(WsEvent::Frame { id, .. }) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(frame_ids.len(), 2);
    assert!(frame_ids.iter().all(|i| *i == opened[0]), "frames: {frame_ids:?}");
    assert!(closed_seen, "no Closed event");
    let closed: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            TrafficEvent::Ws(WsEvent::Closed { id, .. }) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(closed, vec![opened[0]]);

    let id = started_id(&events, "/ws").expect("upgrade exchange started");
    let res = completed(&events, id).expect("upgrade exchange completed");
    assert_eq!(res.status, 101);
    handle.stop().await;
}
