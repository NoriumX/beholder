use crate::batch::BatchSink;
use crate::console::{ConsoleBatchSink, ShellBatchSink};
use bh_console::{LogFilter, SessionHandle, ShellHandle};
use bh_device::RealRunner;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use tauri::Manager;
use tokio::sync::Mutex as AsyncMutex;

type RouteChange = Result<
    (bh_routes::discovery::RouteFilesUpdate, bh_config::UiConfig),
    bh_routes::discovery::RouteConfigError,
>;

pub struct GuardianHandle {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
}

impl GuardianHandle {
    pub fn spawn(args: &bh_capture::guardian::Args) -> std::io::Result<Self> {
        use std::process::{Command, Stdio};
        let exe = std::env::current_exe()?;
        let mut child = Command::new(exe)
            .arg(bh_capture::guardian::FLAG)
            .args(bh_capture::guardian::spawn_args(args))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take();
        Ok(GuardianHandle { child, stdin })
    }

    pub fn stop(mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            use std::io::Write;
            let _ = writeln!(stdin, "{}", bh_capture::guardian::STOP_LINE);
            let _ = stdin.flush();
        }
        std::thread::spawn(move || {
            let _ = self.child.wait();
        });
    }
}

pub struct AppState {
    runner: AsyncMutex<Option<Arc<RealRunner>>>,
    pub proxy: AsyncMutex<Option<bh_proxy::ProxyHandle>>,
    pub sink: StdMutex<Arc<BatchSink>>,
    pub active_serial: AsyncMutex<Option<String>>,
    pub capture_package: AsyncMutex<Option<String>>,
    pub metro_task: AsyncMutex<Option<crate::metro::MetroTaskHandle>>,
    pub tunnel_task: AsyncMutex<Option<crate::metro::MetroTaskHandle>>,
    pub companion: AsyncMutex<bool>,
    pub guardian: AsyncMutex<Option<GuardianHandle>>,
    pub taps: AsyncMutex<Option<crate::taps::TapTask>>,
    pub capture_lock: AsyncMutex<()>,
    pub sessions: crate::sessions::Sessions,
    pub route_leases: StdMutex<crate::route_lease::RouteLeases>,
    pub routes: bh_proxy::SharedRoutes,
    pub host_rules: bh_proxy::SharedHostRules,
    pub host_stats: Arc<bh_proxy::HostStats>,
    pub route_catalog: AsyncMutex<Option<bh_routes::routes::RouteCatalog>>,
    pub share: Arc<bh_routes::share::ShareManager>,
}

impl AppState {
    pub fn new(sink: Arc<BatchSink>) -> Self {
        let routes = bh_proxy::SharedRoutes::default();
        AppState {
            runner: AsyncMutex::new(None),
            proxy: AsyncMutex::new(None),
            sink: StdMutex::new(sink),
            active_serial: AsyncMutex::new(None),
            capture_package: AsyncMutex::new(None),
            metro_task: AsyncMutex::new(None),
            tunnel_task: AsyncMutex::new(None),
            companion: AsyncMutex::new(false),
            guardian: AsyncMutex::new(None),
            taps: AsyncMutex::new(None),
            capture_lock: AsyncMutex::new(()),
            sessions: crate::sessions::Sessions::default(),
            route_leases: StdMutex::new(crate::route_lease::RouteLeases::default()),
            share: Arc::new(bh_routes::share::ShareManager::new(routes.clone())),
            routes,
            host_rules: bh_proxy::SharedHostRules::default(),
            host_stats: Arc::new(bh_proxy::HostStats::default()),
            route_catalog: AsyncMutex::new(None),
        }
    }

    pub async fn stop_taps(&self) {
        let task = self.taps.lock().await.take();
        if let Some(task) = task {
            let _ = tokio::task::spawn_blocking(move || task.stop()).await;
        }
    }

    pub async fn stop_guardian(&self) {
        if let Some(guardian) = self.guardian.lock().await.take() {
            guardian.stop();
        }
    }

    pub async fn start_guardian(
        &self,
        serial: &str,
        dir: &std::path::Path,
        ports: Vec<u16>,
        companion: bool,
    ) {
        let args = bh_capture::guardian::Args {
            serial: serial.to_string(),
            dir: dir.to_path_buf(),
            ports,
            companion,
        };
        match GuardianHandle::spawn(&args) {
            Ok(handle) => {
                self.stop_guardian().await;
                *self.guardian.lock().await = Some(handle);
            }
            Err(e) => eprintln!("could not start the device guardian: {e}"),
        }
    }

    pub fn apply_host_rules(&self, proxy: &bh_config::ProxyConfig) {
        let effective = crate::commands::host_rules::effective_rules(proxy);
        *self.host_rules.write().unwrap_or_else(|e| e.into_inner()) = effective;
    }

    pub fn current_sink(&self) -> Arc<BatchSink> {
        self.sink.lock().unwrap().clone()
    }

    pub fn restart_sink(&self, app: &tauri::AppHandle) -> Arc<BatchSink> {
        let agent = app
            .try_state::<AgentState>()
            .map(|a: tauri::State<AgentState>| a.store.clone());
        let sink = Arc::new(BatchSink::spawn(app.clone(), agent));
        *self.sink.lock().unwrap() = sink.clone();
        sink
    }

    pub async fn refresh_routes(
        &self,
        paths: &[String],
        force: bool,
    ) -> Vec<bh_routes::routes::RouteFileStatus> {
        let mut catalog = self.route_catalog.lock().await;
        bh_routes::routes::refresh(&self.routes, &mut catalog, paths, force).await;
        bh_routes::routes::snapshot(&self.routes, &catalog)
    }

    pub async fn connect_route_file(
        &self,
        dir: &std::path::Path,
        path: &str,
        replaces: &[String],
    ) -> RouteChange {
        let mut catalog = self.route_catalog.lock().await;
        let (update, config) = bh_routes::discovery::connect(dir, path, replaces).await?;
        bh_routes::routes::apply(&self.routes, &mut catalog, &update.files, &update.reset).await;
        Ok((update, config))
    }

    pub async fn remove_route_file(&self, dir: &std::path::Path, path: &str) -> RouteChange {
        let mut catalog = self.route_catalog.lock().await;
        let (update, config) = bh_routes::discovery::remove(dir, path)?;
        bh_routes::routes::apply(&self.routes, &mut catalog, &update.files, &update.reset).await;
        Ok((update, config))
    }

    pub async fn get_runner(&self) -> Result<Arc<RealRunner>, bh_device::DeviceError> {
        let mut guard = self.runner.lock().await;
        if let Some(r) = guard.as_ref() {
            return Ok(r.clone());
        }
        let runner = Arc::new(RealRunner::discover()?);
        *guard = Some(runner.clone());
        Ok(runner)
    }
}

pub struct ShellSlot {
    pub handle: ShellHandle,
    pub sink: Arc<ShellBatchSink>,
    pub dead_reported: bool,
}

pub struct ConsoleState {
    pub sink: Arc<ConsoleBatchSink>,
    pub session: AsyncMutex<Option<SessionHandle>>,
    pub filter: AsyncMutex<LogFilter>,
    pub shell: AsyncMutex<Option<ShellSlot>>,
}

impl ConsoleState {
    pub fn new(sink: Arc<ConsoleBatchSink>) -> Self {
        ConsoleState {
            sink,
            session: AsyncMutex::new(None),
            filter: AsyncMutex::new(LogFilter::default()),
            shell: AsyncMutex::new(None),
        }
    }
}

pub struct AgentState {
    pub store: Arc<bh_agent::AgentStore>,
    pub server: AsyncMutex<Option<bh_agent::ServerHandle>>,
    pub token: String,
}
