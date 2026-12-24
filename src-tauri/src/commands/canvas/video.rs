use super::connected;
use crate::state::AppState;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::{Channel, Response};
use tauri::State;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{oneshot, Semaphore};

const WINDOW: usize = 4;

struct Stream {
    serial: String,
    credits: Arc<Semaphore>,
    _cancel: oneshot::Sender<()>,
}

#[derive(Default)]
pub struct Streams(Mutex<HashMap<u32, Stream>>);

impl Streams {
    fn begin(
        &self,
        id: u32,
        serial: &str,
    ) -> Result<(Arc<Semaphore>, oneshot::Receiver<()>), String> {
        let mut streams = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if streams.contains_key(&id) {
            return Err("Video session already active".into());
        }
        streams.retain(|_, stream| stream.serial != serial);
        if streams.len() >= 2 {
            return Err("Canvas supports two live screens".into());
        }
        let (cancel, stopped) = oneshot::channel();
        let credits = Arc::new(Semaphore::new(WINDOW));
        streams.insert(
            id,
            Stream {
                serial: serial.to_owned(),
                credits: credits.clone(),
                _cancel: cancel,
            },
        );
        Ok((credits, stopped))
    }

    fn feedback(&self, id: u32, stop: bool) {
        let mut streams = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if stop {
            streams.remove(&id);
        } else if let Some(stream) = streams.get(&id) {
            if stream.credits.available_permits() < WINDOW {
                stream.credits.add_permits(1);
            }
        }
    }
}

#[tauri::command]
pub fn canvas_video_feedback(streams: State<'_, Streams>, id: u32, stop: bool) {
    streams.feedback(id, stop);
}

async fn stream(
    path: &Path,
    serial: &str,
    transport: &str,
    output: Channel<Response>,
    credits: Arc<Semaphore>,
) -> Result<(), String> {
    if !connected(path, serial, transport).await? {
        return Err("Emulator disconnected".into());
    }
    let args = [
        "-t",
        transport,
        "shell",
        "-T",
        "screenrecord",
        "--output-format=h264",
        "--bit-rate",
        "2M",
        "--time-limit",
        "0",
        "-",
    ];
    let mut child = Command::new(path)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdout = child.stdout.take().ok_or("No video output")?;
    let mut buffer = vec![0; 65536];
    loop {
        let permit = tokio::time::timeout(Duration::from_secs(5), credits.acquire())
            .await
            .map_err(|_| "Video viewer is not responding")?
            .map_err(|e| e.to_string())?;
        let size = tokio::time::timeout(Duration::from_secs(8), stdout.read(&mut buffer))
            .await
            .map_err(|_| "No video data for 8 seconds")?
            .map_err(|e| e.to_string())?;
        if size == 0 {
            let result = child.wait_with_output().await.map_err(|e| e.to_string())?;
            return Err(format!(
                "adb {} ended ({})\n{}",
                args.join(" "),
                result.status,
                String::from_utf8_lossy(&result.stderr).trim()
            ));
        }
        permit.forget();
        output
            .send(Response::new(buffer[..size].to_vec()))
            .map_err(|e| e.to_string())?;
    }
}

#[tauri::command]
pub async fn canvas_video(
    state: State<'_, AppState>,
    streams: State<'_, Streams>,
    serial: String,
    transport: String,
    output: Channel<Response>,
) -> Result<(), String> {
    let id = output.id();
    let (credits, stopped) = streams.begin(id, &serial)?;
    let result = tokio::select! {
        _ = stopped => Ok(()),
        result = async {
            let runner = state.get_runner().await.map_err(|e| e.to_string())?;
            stream(runner.adb_path(), &serial, &transport, output, credits).await
        } => result,
    };
    streams.feedback(id, true);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn replacing_a_view_cancels_only_its_old_stream() {
        let streams = Streams::default();
        let (_, old) = streams.begin(10, "a").unwrap();
        let (_, mut other) = streams.begin(11, "b").unwrap();
        assert!(streams.begin(12, "c").is_err());
        let (credits, mut current) = streams.begin(13, "a").unwrap();
        assert!(old.await.is_err());
        credits.acquire().await.unwrap().forget();
        streams.feedback(10, false);
        streams.feedback(10, true);
        assert_eq!(credits.available_permits(), WINDOW - 1);
        streams.feedback(13, false);
        streams.feedback(13, false);
        assert_eq!(credits.available_permits(), WINDOW);
        assert_eq!(current.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        streams.feedback(13, true);
        assert!(current.await.is_err());
        assert_eq!(other.try_recv(), Err(oneshot::error::TryRecvError::Empty));
    }
}
