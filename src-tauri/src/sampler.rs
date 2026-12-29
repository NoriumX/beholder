use crate::state::{AgentState, AppState};
use bh_agent::metrics::device::{self, LogReader, Reading};
use bh_agent::AgentStore;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tauri::Manager;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

const EVERY: Duration = Duration::from_millis(2_500);
const LIMIT: Duration = Duration::from_secs(10);
const LOG_RETRY: Duration = Duration::from_secs(5);
const ERROR_CHARS: usize = 500;
const COMPANION: &str = "dev.beholder.app";

#[derive(Clone, PartialEq, Eq, Hash)]
struct Target {
    serial: String,
    package: Option<String>,
}

struct Follower {
    adb: PathBuf,
    store: Arc<AgentStore>,
    target: Target,
}

fn enabled(app: &tauri::AppHandle) -> bool {
    let dir = app.path().app_local_data_dir().ok();
    dir.and_then(|dir| bh_config::load(&dir).ok()).map_or(true, |config| config.metrics.sample_device)
}

pub async fn run(app: tauri::AppHandle) {
    let mut tasks: HashMap<Target, tokio::task::JoinHandle<()>> = HashMap::new();
    let mut tick = tokio::time::interval(EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let mut wanted: Vec<Target> = Vec::new();
        if enabled(&app) {
            let sessions = crate::sessions::list(&app).await;
            wanted.extend(
                sessions
                    .into_iter()
                    .filter(|s| s.capturing && !s.testing)
                    .map(|s| Target { serial: s.serial, package: s.package }),
            );
        }
        tasks.retain(|target, task| {
            let keep = wanted.contains(target);
            if !keep {
                task.abort();
            }
            keep
        });
        wanted.retain(|target| !tasks.contains_key(target));
        if wanted.is_empty() {
            continue;
        }
        let (Some(state), Some(agent)) = (app.try_state::<AppState>(), app.try_state::<AgentState>()) else { continue };
        let Ok(runner) = state.get_runner().await else { continue };
        for target in wanted {
            let follower =
                Follower { adb: runner.adb_path().clone(), store: agent.store.clone(), target: target.clone() };
            tasks.insert(target, tokio::spawn(async move { follower.run().await }));
        }
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
}

fn log_args(since_ms: f64) -> Vec<String> {
    let start = ["logcat", "-v", "epoch", "-b", "main,system,crash", "-T"].map(str::to_string);
    start.into_iter().chain([format!("{:.3}", since_ms / 1000.0)]).chain(device::LOG_FILTER.map(str::to_string)).collect()
}

fn is_listed(packages: &str, app: &str) -> bool {
    packages.lines().any(|line| line.trim().strip_prefix("package:") == Some(app))
}

impl Follower {
    async fn run(&self) {
        tokio::join!(self.sample(), self.read_log());
    }

    fn adb(&self) -> Command {
        let mut command = Command::new(&self.adb);
        command.args(["-s", &self.target.serial]).stdin(Stdio::null()).kill_on_drop(true);
        command
    }

    async fn shell(&self, script: &str) -> Result<String, String> {
        let output = tokio::time::timeout(LIMIT, self.adb().args(["shell", script]).output())
            .await
            .map_err(|_| format!("adb did not answer in {} seconds.", LIMIT.as_secs()))?
            .map_err(|e| format!("adb could not run: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if output.status.success() {
            return Ok(stdout);
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let text = if stderr.trim().is_empty() { stdout.as_str() } else { stderr.as_ref() };
        Err(text.trim().chars().take(ERROR_CHARS).collect())
    }

    async fn sample(&self) {
        let mut known: HashMap<String, bool> = HashMap::new();
        let mut last: Option<String> = None;
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match self.reading(&mut known, &mut last).await {
                Ok(reading) => self.store.app_reading(&self.target.serial, reading),
                Err(note) => self.store.app_note(&self.target.serial, &note),
            }
        }
    }

    async fn reading(&self, known: &mut HashMap<String, bool>, last: &mut Option<String>) -> Result<Reading, String> {
        let app = match &self.target.package {
            Some(package) => package.clone(),
            None => {
                if let Some(front) = self.front_app(known).await? {
                    *last = Some(front);
                }
                last.clone().ok_or("Open an installed app on the device to read its memory, CPU and frames.")?
            }
        };
        bh_agent::lab::valid_app(&app)?;
        let at = now_ms();
        let output = self.shell(&device::script(&app)).await?;
        device::parse(at, &app, &output).ok_or_else(|| format!("{app} is not running on the device."))
    }

    async fn front_app(&self, known: &mut HashMap<String, bool>) -> Result<Option<String>, String> {
        let output = self.shell(&format!("{}; true", device::FOREGROUND)).await?;
        let Some(app) = device::foreground_app(&output).filter(|app| *app != COMPANION) else { return Ok(None) };
        if !known.contains_key(app) {
            let installed = is_listed(&self.shell("pm list packages -3").await?, app);
            known.insert(app.to_string(), installed);
        }
        Ok(known[app].then(|| app.to_string()))
    }

    async fn read_log(&self) {
        let mut since = None;
        loop {
            if since.is_none() {
                since = self.shell("echo \"@clock $(date +%s.%N)\"").await.ok().and_then(|out| device::device_clock(&out));
            }
            if let Some(from) = since {
                since = Some(self.follow_log(from).await);
            }
            tokio::time::sleep(LOG_RETRY).await;
        }
    }

    async fn follow_log(&self, mut since: f64) -> f64 {
        let child = self.adb().args(log_args(since)).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let Ok(mut child) = child else { return since };
        let Some(stdout) = child.stdout.take() else { return since };
        let mut lines = BufReader::new(stdout).split(b'\n');
        let mut reader = LogReader::default();
        while let Ok(Some(line)) = lines.next_segment().await {
            if let Some(event) = reader.read(&String::from_utf8_lossy(&line)) {
                since = since.max(event.at);
                self.store.app_event(&self.target.serial, event);
            }
        }
        since
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_starts_at_the_device_clock_and_reads_only_app_events() {
        let args = log_args(1_766_900_000_250.0);
        assert_eq!(args[5..8], ["-T", "1766900000.250", "ActivityTaskManager:I"]);
        assert_eq!(args.last().unwrap(), "*:S");
    }

    #[test]
    fn only_an_exact_package_counts_as_installed() {
        let packages = "package:com.shop.beta\npackage:com.shop\r\n";
        assert!(is_listed(packages, "com.shop"));
        assert!(!is_listed(packages, "com.sho"));
    }
}
