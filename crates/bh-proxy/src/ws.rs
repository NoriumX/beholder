use crate::handler::{is_metro_destination, now_ms};
use crate::MetroBypass;
use bh_core::types::*;
use bh_core::TrafficSink;
use hudsucker::{tokio_tungstenite::tungstenite::Message, WebSocketContext, WebSocketHandler};
use futures::{Sink, SinkExt, Stream, StreamExt};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

type ConnKey = (SocketAddr, String);

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct RecordingWsHandler {
    sink: Arc<dyn TrafficSink>,
    cap: usize,
    metro: MetroBypass,
    next_conn: &'static AtomicU64,
    next_seq: Arc<AtomicU64>,
    open: Arc<Mutex<HashMap<ConnKey, u64>>>,
    conn: Option<u64>,
}

fn conn_key(ctx: &WebSocketContext) -> ConnKey {
    match ctx {
        WebSocketContext::ClientToServer { src, dst, .. } => (*src, dst.to_string()),
        WebSocketContext::ServerToClient { src, dst, .. } => (*dst, src.to_string()),
    }
}

impl RecordingWsHandler {
    pub fn new(sink: Arc<dyn TrafficSink>, cap: usize, metro: MetroBypass) -> Self {
        RecordingWsHandler {
            sink,
            cap,
            metro,
            next_conn: &NEXT_CONN,
            next_seq: Arc::new(AtomicU64::new(1)),
            open: Arc::new(Mutex::new(HashMap::new())),
            conn: None,
        }
    }

    fn ensure_conn(&mut self, ctx: &WebSocketContext, url: String) -> u64 {
        if let Some(id) = self.conn {
            return id;
        }
        let key = conn_key(ctx);
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let id = match open.get(&key) {
            Some(id) => *id,
            None => {
                let id = self.next_conn.fetch_add(1, Ordering::SeqCst);
                open.insert(key, id);
                self.sink.emit(TrafficEvent::Ws(WsEvent::Opened {
                    id,
                    url,
                    opened_at: now_ms(),
                }));
                id
            }
        };
        self.conn = Some(id);
        id
    }

    fn close_conn(&self, ctx: &WebSocketContext) {
        let removed = self
            .open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&conn_key(ctx));
        if let Some(id) = removed {
            self.sink.emit(TrafficEvent::Ws(WsEvent::Closed {
                id,
                code: None,
                reason: None,
            }));
        }
    }
}

fn context_target(ctx: &WebSocketContext) -> (WsDirection, hudsucker::hyper::Uri) {
    match ctx {
        WebSocketContext::ClientToServer { dst, .. } => (WsDirection::Sent, dst.clone()),
        WebSocketContext::ServerToClient { src, .. } => (WsDirection::Received, src.clone()),
    }
}

impl WebSocketHandler for RecordingWsHandler {
    async fn handle_websocket(
        mut self,
        ctx: WebSocketContext,
        mut stream: impl Stream<Item = Result<Message, hudsucker::tokio_tungstenite::tungstenite::Error>>
            + Unpin
            + Send
            + 'static,
        mut sink: impl Sink<Message, Error = hudsucker::tokio_tungstenite::tungstenite::Error>
            + Unpin
            + Send
            + 'static,
    ) {
        let (_, target) = context_target(&ctx);
        let tracked = !is_metro_destination(&target, self.metro);
        if tracked {
            self.ensure_conn(&ctx, target.to_string());
        }
        while let Some(message) = stream.next().await {
            match message {
                Ok(message) => {
                    let Some(message) = self.handle_message(&ctx, message).await else {
                        continue;
                    };
                    let _ = sink.send(message).await;
                }
                Err(_) => {
                    let _ = sink.send(Message::Close(None)).await;
                    break;
                }
            }
        }
        if tracked {
            self.close_conn(&ctx);
        }
    }

    async fn handle_message(&mut self, ctx: &WebSocketContext, msg: Message) -> Option<Message> {
        let (direction, url, peer) = match ctx {
            WebSocketContext::ClientToServer { dst, .. } => {
                (WsDirection::Sent, dst.to_string(), dst.clone())
            }
            WebSocketContext::ServerToClient { src, .. } => {
                (WsDirection::Received, src.to_string(), src.clone())
            }
        };
        if is_metro_destination(&peer, self.metro) {
            return Some(msg);
        }
        let conn_id = self.ensure_conn(ctx, url);
        let payload = match &msg {
            Message::Text(t) => {
                BodyCapture::from_bytes(t.as_bytes(), Some("text/plain".into()), self.cap)
            }
            Message::Binary(b) => {
                BodyCapture::from_bytes(b, Some("application/octet-stream".into()), self.cap)
            }
            _ => return Some(msg),
        };
        let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
        self.sink.emit(TrafficEvent::Ws(WsEvent::Frame {
            id: conn_id,
            seq,
            direction,
            payload,
            at: now_ms(),
        }));
        Some(msg)
    }
}
