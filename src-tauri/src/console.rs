use bh_console::{ConsoleEvent, ConsoleSink, ShellSink};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

type SessionEvent = (u64, Arc<str>, ConsoleEvent);

#[derive(Serialize)]
struct ConsoleBatch {
    session: u64,
    serial: Arc<str>,
    events: Vec<ConsoleEvent>,
}

fn add(batches: &mut Vec<ConsoleBatch>, session: u64, serial: &Arc<str>, event: ConsoleEvent) {
    match batches.last_mut() {
        Some(batch) if batch.session == session => batch.events.push(event),
        _ => batches.push(ConsoleBatch { session, serial: serial.clone(), events: vec![event] }),
    }
}

pub struct ConsoleBatchSink {
    tx: tokio::sync::mpsc::UnboundedSender<SessionEvent>,
    last: Arc<AtomicU64>,
}

struct SessionSink {
    tx: tokio::sync::mpsc::UnboundedSender<SessionEvent>,
    last: Arc<AtomicU64>,
    session: u64,
    serial: Arc<str>,
}

impl ConsoleBatchSink {
    pub fn spawn(app: AppHandle, agent: Option<Arc<bh_agent::AgentStore>>) -> Self {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SessionEvent>();
        tauri::async_runtime::spawn(async move {
            let mut buffer: Vec<ConsoleBatch> = vec![];
            let mut tick = tokio::time::interval(Duration::from_millis(50));
            loop {
                tokio::select! {
                    maybe = rx.recv() => {
                        match maybe {
                            Some((session, serial, e)) => {
                                if let Some(a) = agent.as_ref() {
                                    if let ConsoleEvent::Line(l) = &e {
                                        a.ingest_console(l);
                                    }
                                }
                                add(&mut buffer, session, &serial, e);
                            }
                            None => {
                                for batch in &buffer {
                                    let _ = app.emit("console-batch", batch);
                                }
                                break;
                            }
                        }
                    }
                    _ = tick.tick() => {
                        for batch in buffer.drain(..) {
                            let _ = app.emit("console-batch", &batch);
                        }
                    }
                }
            }
        });
        ConsoleBatchSink { tx, last: Arc::default() }
    }

    pub fn session(&self, serial: &str) -> Arc<dyn ConsoleSink> {
        let session = self.last.fetch_add(1, Ordering::SeqCst) + 1;
        Arc::new(SessionSink { tx: self.tx.clone(), last: self.last.clone(), session, serial: serial.into() })
    }
}

impl ConsoleSink for SessionSink {
    fn emit(&self, event: ConsoleEvent) {
        if self.last.load(Ordering::SeqCst) == self.session {
            let _ = self.tx.send((self.session, self.serial.clone(), event));
        }
    }
}

enum ShellEvent {
    Bytes(String),
    Exit(Option<u32>),
}

#[derive(Serialize)]
struct ShellExitPayload {
    code: Option<u32>,
}

pub struct ShellBatchSink {
    tx: tokio::sync::mpsc::UnboundedSender<ShellEvent>,
    pub done: Arc<Notify>,
}

impl ShellBatchSink {
    pub fn spawn(app: AppHandle) -> Arc<Self> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ShellEvent>();
        let done = Arc::new(Notify::new());
        let task_done = done.clone();
        tauri::async_runtime::spawn(async move {
            let mut buffer: Vec<String> = vec![];
            let mut pending_exit: Option<Option<u32>> = None;
            let mut exit_emitted = false;
            let mut tick = tokio::time::interval(Duration::from_millis(50));
            loop {
                tokio::select! {
                    maybe = rx.recv() => {
                        match maybe {
                            Some(ShellEvent::Bytes(chunk)) => buffer.push(chunk),
                            Some(ShellEvent::Exit(code)) => pending_exit = Some(code),
                            None => {
                                if pending_exit.is_none() && !exit_emitted {
                                    pending_exit = Some(None);
                                }
                                break;
                            }
                        }
                    }
                    _ = tick.tick() => {
                        if !buffer.is_empty() {
                            let _ = app.emit("console-shell-bytes", &buffer);
                            buffer.clear();
                        }
                        if let Some(code) = pending_exit.take() {
                            let _ = app.emit("console-shell-exit", &ShellExitPayload { code });
                            exit_emitted = true;
                        }
                    }
                }
            }
            if !buffer.is_empty() {
                let _ = app.emit("console-shell-bytes", &buffer);
            }
            if let Some(code) = pending_exit.take() {
                let _ = app.emit("console-shell-exit", &ShellExitPayload { code });
            }
            task_done.notify_one();
        });
        Arc::new(ShellBatchSink { tx, done })
    }
}

impl ShellSink for ShellBatchSink {
    fn bytes(&self, chunk: String) {
        let _ = self.tx.send(ShellEvent::Bytes(chunk));
    }

    fn exit(&self, code: Option<u32>) {
        let _ = self.tx.send(ShellEvent::Exit(code));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_console::LogStatus;

    #[test]
    fn a_replaced_session_goes_quiet() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = ConsoleBatchSink { tx, last: Arc::default() };
        let first = sink.session("emulator-5554");
        first.emit(ConsoleEvent::Status(LogStatus::Streaming));
        let second = sink.session("emulator-5556");
        first.emit(ConsoleEvent::Status(LogStatus::Stopped));
        second.emit(ConsoleEvent::Status(LogStatus::Streaming));
        let got: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).map(|(session, serial, _)| (session, serial.to_string())).collect();
        assert_eq!(got, [(1, "emulator-5554".to_string()), (2, "emulator-5556".to_string())]);
    }

    #[test]
    fn a_batch_never_mixes_two_sessions() {
        let status = || ConsoleEvent::Status(LogStatus::Streaming);
        let mut batches = Vec::new();
        for (session, serial) in [(1, "a"), (1, "a"), (2, "b"), (2, "b")] {
            add(&mut batches, session, &Arc::from(serial), status());
        }
        let sizes: Vec<_> = batches.iter().map(|b| (b.session, b.serial.to_string(), b.events.len())).collect();
        assert_eq!(sizes, [(1, "a".to_string(), 2), (2, "b".to_string(), 2)]);
    }
}
