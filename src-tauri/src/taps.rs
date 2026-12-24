use bh_agent::AgentStore;
use bh_device::{CommandRunner, RealRunner};
use bh_screenmap::touch::{self, Touches};
use bh_screenmap::ui::{self, Dump};
use bh_screenmap::{Event, Kind, Seen};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SETTLE_MS: f64 = 700.0;
const FLUSH_MS: f64 = 5000.0;
const HISTORY: usize = 8;
const RAW_LIMIT: usize = 500;
const POLL: Duration = Duration::from_millis(100);

fn host_now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.0
}

const PING_TIMEOUT: Duration = Duration::from_millis(300);
const HELPER_TIMEOUT: Duration = Duration::from_secs(5);

fn forwarded_ports(list: &str, serial: &str) -> Vec<u16> {
    list.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            if parts.next()? != serial {
                return None;
            }
            parts.next()?.strip_prefix("tcp:")?.parse().ok()
        })
        .collect()
}

fn helper_call(port: u16, method: &str) -> Option<serde_json::Value> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, PING_TIMEOUT).ok()?;
    let timeout = if method == "ping" { PING_TIMEOUT } else { HELPER_TIMEOUT };
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    let request = serde_json::json!({ "id": 1, "method": method, "params": {} });
    writeln!(stream, "{request}").ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str::<serde_json::Value>(&line).ok()?.get("result").cloned()
}

fn helper_xml(port: u16) -> Option<String> {
    helper_call(port, "getHierarchy")?.get("xml")?.as_str().map(str::to_string)
}

struct ArgentHelper {
    runner: Arc<RealRunner>,
    serial: String,
    port: Option<u16>,
    rejected: Vec<u16>,
}

impl ArgentHelper {
    fn hierarchy(&mut self) -> Option<String> {
        if let Some(port) = self.port {
            if let Some(xml) = helper_xml(port) {
                return Some(xml);
            }
            self.port = None;
        }
        let list = self.runner.run(&["-s", &self.serial, "forward", "--list"]).ok()?.stdout;
        for port in forwarded_ports(&list, &self.serial) {
            if self.rejected.contains(&port) {
                continue;
            }
            let Some(reply) = helper_call(port, "ping") else { continue };
            if reply.get("protocol").is_some() {
                self.port = Some(port);
                return helper_xml(port);
            }
            self.rejected.push(port);
        }
        None
    }
}

pub fn hierarchy_xml(runner: &Arc<RealRunner>, serial: &str) -> Result<String, String> {
    let mut helper = ArgentHelper {
        runner: runner.clone(),
        serial: serial.to_string(),
        port: None,
        rejected: Vec::new(),
    };
    if let Some(xml) = helper.hierarchy() {
        return Ok(xml);
    }
    let out = runner
        .run(&["-s", serial, "exec-out", "uiautomator", "dump", "/dev/tty"])
        .map_err(|e| e.to_string())?;
    if !out.success {
        return Err(raw_text(&out.stdout, &out.stderr));
    }
    if out.stdout.trim() == "Killed" {
        return Err("uiautomator dump was killed, another UI automation tool on the device (for example Argent) is holding the UI automation service: Killed".to_string());
    }
    Ok(out.stdout)
}

fn raw_text(stdout: &str, stderr: &str) -> String {
    let text = if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    text.trim().chars().take(RAW_LIMIT).collect()
}

struct Shot {
    started_at: f64,
    finished_at: f64,
    dump: Dump,
    recorded: bool,
}

struct Pending {
    time: f64,
    x: f32,
    y: f32,
    element: Seen,
}

pub struct Recorder<'a> {
    runner: &'a dyn CommandRunner,
    store: Arc<AgentStore>,
    serial: String,
    clock: Box<dyn Fn() -> f64 + 'a>,
    touches: Option<Touches>,
    offset: f64,
    history: VecDeque<Shot>,
    touched: Option<f64>,
    pending: Vec<Pending>,
    due: Option<f64>,
    retry_helper: Option<(f64, u8)>,
    last_flush: f64,
    idle: bool,
    setup_error: Option<String>,
    dump_error: Option<String>,
    helper: Option<Box<dyn FnMut() -> Option<String> + 'a>>,
}

impl<'a> Recorder<'a> {
    pub fn with_helper(mut self, helper: impl FnMut() -> Option<String> + 'a) -> Self {
        self.helper = Some(Box::new(helper));
        self
    }

    pub fn new(
        runner: &'a dyn CommandRunner,
        store: Arc<AgentStore>,
        serial: &str,
        clock: impl Fn() -> f64 + 'a,
    ) -> Self {
        let last_flush = clock();
        Recorder {
            runner,
            store,
            serial: serial.to_string(),
            clock: Box::new(clock),
            touches: None,
            offset: 0.0,
            history: VecDeque::new(),
            touched: None,
            pending: Vec::new(),
            due: None,
            retry_helper: None,
            last_flush,
            idle: false,
            setup_error: None,
            dump_error: None,
            helper: None,
        }
    }

    pub fn idle(&self) -> bool {
        self.idle
    }

    pub fn start(&mut self) {
        let probe = self.adb(&["shell", "getevent", "-p"]);
        let ranges = match probe {
            Ok(out) => touch::parse_all_ranges(&out),
            Err(e) => return self.give_up(format!("cannot read touch devices: {e}")),
        };
        if ranges.is_empty() {
            return self.give_up("no touch input device found on the device".into());
        }
        self.touches = Some(Touches::new(&ranges));
        let date = self.adb(&["shell", "date", "+%s%3N"]);
        let device_ms = match date.as_ref().map(|out| out.trim().parse::<i64>()) {
            Ok(Ok(ms)) => ms as f64,
            Ok(Err(_)) => {
                let raw = date.unwrap_or_default();
                return self.give_up(format!("cannot read the device clock: {}", raw.trim()));
            }
            Err(e) => return self.give_up(format!("cannot read the device clock: {e}")),
        };
        self.offset = device_ms - (self.clock)();
        self.store.screenmap_set_clock(self.offset);
        self.snapshot();
    }

    fn give_up(&mut self, error: String) {
        self.idle = true;
        self.setup_error = Some(error);
        self.publish_error();
    }

    fn adb(&self, args: &[&str]) -> Result<String, String> {
        let mut full = vec!["-s", self.serial.as_str()];
        full.extend_from_slice(args);
        match self.runner.run(&full) {
            Ok(out) if out.success => Ok(out.stdout),
            Ok(out) => Err(raw_text(&out.stdout, &out.stderr)),
            Err(e) => Err(e.to_string()),
        }
    }

    fn publish_error(&self) {
        let error = self.setup_error.clone().or_else(|| self.dump_error.clone());
        self.store.screenmap_set_tap_error(error);
    }

    fn accepts(&self, package: &str) -> bool {
        let app = self.store.screenmap_app();
        app.is_empty() || app == package
    }

    pub fn snapshot(&mut self) {
        let started_at = (self.clock)();
        self.retry_helper = None;
        let result = if let Some(dump) = self.helper_dump() {
            Ok(dump)
        } else if self.store.device_busy(&self.serial) {
            self.retry_helper = Some(((self.clock)() + SETTLE_MS, 3));
            Err("Screen Map is waiting for the Lab driver to share the UI tree".into())
        } else {
            self.uiautomator()
        };
        if self.helper.is_some() && result.as_ref().is_err_and(|error| error == "Killed" || error.ends_with(": Killed")) {
            self.retry_helper = Some(((self.clock)() + SETTLE_MS, 1));
        }
        self.record(started_at, result);
    }

    fn helper_dump(&mut self) -> Option<Dump> {
        self.helper.as_mut()?().and_then(|xml| ui::parse_dump(&xml))
    }

    fn uiautomator(&self) -> Result<Dump, String> {
        match self.runner.run(&[
            "-s",
            &self.serial,
            "exec-out",
            "uiautomator",
            "dump",
            "/dev/tty",
        ]) {
            Ok(out) if out.success => ui::parse_dump(&out.stdout).ok_or_else(|| {
                let raw = raw_text(&out.stdout, &out.stderr);
                if raw.trim() == "Killed" {
                    format!("uiautomator dump was killed, another UI automation tool on the device (for example Argent) is holding the UI automation service: {raw}")
                } else {
                    format!("unreadable UI dump: {raw}")
                }
            }),
            Ok(out) => Err(raw_text(&out.stdout, &out.stderr)),
            Err(e) => Err(e.to_string()),
        }
    }

    fn record(&mut self, started_at: f64, result: Result<Dump, String>) {
        let finished_at = (self.clock)();
        match result {
            Ok(dump) => {
                self.dump_error = None;
                self.store.screenmap_note_package(&dump.package);
                let recorded = self.store.screenmap_app() == dump.package;
                if recorded {
                    self.store.screenmap_push(Event::Snapshot {
                        time: finished_at + self.offset,
                        elements: ui::seen(&dump),
                    });
                }
                for tap in std::mem::take(&mut self.pending) {
                    let still = ui::resolve(&dump, tap.x, tap.y)
                        .is_some_and(|now| now.kind == tap.element.kind && now.id == tap.element.id);
                    self.store.screenmap_push(if still {
                        Event::Tap { time: tap.time, element: tap.element }
                    } else {
                        Event::Miss { time: tap.time, x: tap.x, y: tap.y }
                    });
                }
                self.history.push_back(Shot { started_at, finished_at, dump, recorded });
                while self.history.len() > HISTORY {
                    self.history.pop_front();
                }
            }
            Err(error) => self.dump_error = Some(error),
        }
        self.publish_error();
    }

    pub fn feed_line(&mut self, arrival: f64, line: &str) {
        let Some(contact) = self.touches.as_mut().and_then(|touches| touches.contact(line)) else {
            return;
        };
        self.due = Some(arrival + SETTLE_MS);
        let previous = self.touched.replace(arrival);
        let touch::Contact::Located(touch) = contact else {
            self.store.screenmap_push(Event::Unlocated { time: arrival + self.offset });
            return;
        };
        if !touch::is_tap(&touch) {
            return;
        }
        let Some(index) = self.history.iter().rposition(|shot| shot.finished_at <= arrival) else {
            self.store.screenmap_push(Event::Unlocated { time: arrival + self.offset });
            return;
        };
        let shot = &self.history[index];
        if !self.accepts(&shot.dump.package) {
            return;
        }
        let resolved = ui::resolve(&shot.dump, touch.x, touch.y);
        if self.store.screenmap_app().is_empty() {
            let own = resolved
                .as_ref()
                .is_some_and(|element| element.kind == Kind::TestId && !element.id.contains(':'));
            if !own {
                self.store.screenmap_note_unmapped_tap();
                return;
            }
            self.store.screenmap_note_app(&shot.dump.package);
        }
        if !shot.recorded {
            self.store.screenmap_push(Event::Snapshot {
                time: shot.finished_at + self.offset,
                elements: ui::seen(&shot.dump),
            });
            self.history[index].recorded = true;
        }
        let shot = &self.history[index];
        let time = arrival + self.offset;
        let stale = previous.is_some_and(|at| at >= shot.started_at);
        match resolved {
            Some(element) if stale => self.pending.push(Pending { time, x: touch.x, y: touch.y, element }),
            Some(element) => self.store.screenmap_push(Event::Tap { time, element }),
            None => self.store.screenmap_push(Event::Miss { time, x: touch.x, y: touch.y }),
        }
    }

    pub fn poke(&mut self, now: f64) {
        if !self.idle {
            self.due = Some(self.due.map_or(now, |due| due.min(now)));
        }
    }

    pub fn stream_ended(&mut self, detail: &str) {
        let detail = detail.trim();
        let error = if detail.is_empty() {
            "getevent stopped".to_string()
        } else {
            format!("getevent stopped: {detail}")
        };
        self.give_up(error);
    }

    pub fn tick(&mut self, now: f64) {
        if self.idle {
            return;
        }
        if self.due.is_some_and(|due| due <= now) {
            self.due = None;
            self.snapshot();
        } else if let Some((_, remaining)) = self.retry_helper.filter(|(due, _)| self.due.is_none() && *due <= now) {
            self.retry_helper = None;
            if let Some(dump) = self.helper_dump() {
                self.record(now, Ok(dump));
            } else if remaining > 1 && self.store.device_busy(&self.serial) {
                self.retry_helper = Some((now + SETTLE_MS, remaining - 1));
            }
        }
        if now - self.last_flush >= FLUSH_MS {
            self.last_flush = now;
            self.store.screenmap_flush();
        }
    }

    pub fn finish(&mut self) {
        for tap in std::mem::take(&mut self.pending) {
            self.store.screenmap_push(Event::Miss { time: tap.time, x: tap.x, y: tap.y });
        }
        self.store.screenmap_flush();
    }
}

enum Message {
    Line(f64, String),
    Ended(String),
    Poke,
}

pub struct TapTask {
    stop: Arc<AtomicBool>,
    tx: Sender<Message>,
    child: Arc<Mutex<Option<Child>>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl TapTask {
    pub fn spawn(store: Arc<AgentStore>, serial: String) -> Option<TapTask> {
        let runner = Arc::new(RealRunner::discover().ok()?);
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = {
            let (stop, child, tx) = (stop.clone(), child.clone(), tx.clone());
            std::thread::spawn(move || work(runner, store, serial, stop, child, tx, rx))
        };
        Some(TapTask {
            stop,
            tx,
            child,
            worker: Some(worker),
        })
    }

    pub fn poke(&self) {
        let _ = self.tx.send(Message::Poke);
    }

    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for TapTask {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn work(
    runner: Arc<RealRunner>,
    store: Arc<AgentStore>,
    serial: String,
    stop: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<Child>>>,
    tx: Sender<Message>,
    rx: Receiver<Message>,
) {
    let mut argent = ArgentHelper {
        runner: runner.clone(),
        serial: serial.clone(),
        port: None,
        rejected: Vec::new(),
    };
    let mut recorder =
        Recorder::new(runner.as_ref(), store, &serial, host_now_ms).with_helper(move || argent.hierarchy());
    recorder.start();
    if !recorder.idle() && !stop.load(Ordering::SeqCst) {
        match spawn_getevent(&runner, &serial) {
            Ok(mut child) => {
                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                let mut slot = child_slot.lock().unwrap();
                if stop.load(Ordering::SeqCst) {
                    let _ = child.kill();
                    let _ = child.wait();
                } else {
                    *slot = Some(child);
                    drop(slot);
                    if let Some(stdout) = stdout {
                        let tx = tx.clone();
                        std::thread::spawn(move || read_stream(stdout, stderr, tx));
                    }
                }
            }
            Err(e) => recorder.stream_ended(&e),
        }
    }
    while !stop.load(Ordering::SeqCst) {
        match rx.recv_timeout(POLL) {
            Ok(Message::Line(at, line)) => recorder.feed_line(at, &line),
            Ok(Message::Poke) => recorder.poke(host_now_ms()),
            Ok(Message::Ended(detail)) => {
                if !stop.load(Ordering::SeqCst) {
                    recorder.stream_ended(&detail);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if !stop.load(Ordering::SeqCst) {
            recorder.tick(host_now_ms());
        }
    }
    recorder.finish();
}

fn spawn_getevent(runner: &RealRunner, serial: &str) -> Result<Child, String> {
    Command::new(runner.adb_path())
        .args(["-s", serial, "shell", "getevent", "-lt"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start adb getevent: {e}"))
}

fn read_stream(
    stdout: std::process::ChildStdout,
    stderr: Option<std::process::ChildStderr>,
    tx: Sender<Message>,
) {
    let mut reader = BufReader::new(stdout);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let arrival = host_now_ms();
                let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                if tx.send(Message::Line(arrival, line)).is_err() {
                    return;
                }
            }
        }
    }
    let mut detail = String::new();
    if let Some(mut stderr) = stderr {
        let _ = std::io::Read::read_to_string(&mut stderr, &mut detail);
    }
    let _ = tx.send(Message::Ended(detail));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_agent::AgentLimits;
    use bh_device::FakeRunner;
    use std::cell::Cell;
    use std::rc::Rc;

    const PROBE: &str = "add device 2: /dev/input/event1\n  name:     \"virtio_input_multi_touch_1\"\n  events:\n    ABS (0003): 0035  : value 0, min 0, max 32767, fuzz 0, flat 0, resolution 0\n                0036  : value 0, min 0, max 32767, fuzz 0, flat 0, resolution 0\n";

    fn dump(package: &str) -> String {
        format!(
            r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="{package}" content-desc="" clickable="false" bounds="[0,0][1280,2856]"><node index="0" text="Catalog" resource-id="txt_catalog_title" class="android.widget.TextView" package="{package}" content-desc="" clickable="false" bounds="[316,1121][963,1227]" /><node index="2" text="" resource-id="btn_catalog_next" class="android.view.ViewGroup" package="{package}" content-desc="" clickable="true" bounds="[502,1879][779,2023]" /></node></hierarchy>UI hierchary dumped to: /dev/tty"#
        )
    }

    fn event(time: &str, code: &str, value: &str) -> String {
        format!("[{time:>17}] /dev/input/event1: EV_ABS       {code:<20} {value}")
    }

    fn touch(down: &str, x: &str, y: &str, up: &str) -> Vec<String> {
        vec![
            event(down, "ABS_MT_TRACKING_ID", "00000000"),
            event(down, "ABS_MT_POSITION_X", x),
            event(down, "ABS_MT_POSITION_Y", y),
            event(up, "ABS_MT_TRACKING_ID", "ffffffff"),
        ]
    }

    fn swipe() -> Vec<String> {
        vec![
            event("2.000000", "ABS_MT_TRACKING_ID", "00000000"),
            event("2.000000", "ABS_MT_POSITION_X", "00004000"),
            event("2.000000", "ABS_MT_POSITION_Y", "00002000"),
            event("2.100000", "ABS_MT_POSITION_X", "00004000"),
            event("2.100000", "ABS_MT_POSITION_Y", "00006000"),
            event("2.200000", "ABS_MT_TRACKING_ID", "ffffffff"),
        ]
    }

    fn store(app: &str) -> Arc<AgentStore> {
        let store = Arc::new(AgentStore::new(AgentLimits::default()));
        let app = app.to_string();
        store.set_screenmap_options(move || bh_screenmap::Options {
            app: app.clone(),
            ..Default::default()
        });
        store.screenmap_begin("emulator-5554", None);
        store
    }

    fn ready<'a>(
        runner: &'a FakeRunner,
        store: &Arc<AgentStore>,
        clock: &Rc<Cell<f64>>,
    ) -> Recorder<'a> {
        runner.enqueue_ok(PROBE);
        runner.enqueue_ok("1700000000500\n");
        runner.enqueue_ok(&dump("com.app"));
        let mut recorder = Recorder::new(runner, store.clone(), "emulator-5554", {
            let clock = clock.clone();
            move || clock.get()
        });
        recorder.start();
        recorder
    }

    fn start_clock() -> Rc<Cell<f64>> {
        Rc::new(Cell::new(1_700_000_000_000.0))
    }

    fn feed(recorder: &mut Recorder, arrival: f64, lines: &[String]) {
        for line in lines {
            recorder.feed_line(arrival, line);
        }
    }

    fn element_taps(store: &Arc<AgentStore>, screen: &str, id: &str) -> u64 {
        store
            .screenmap_status(None)
            .map
            .screens
            .iter()
            .find(|s| s.name == screen)
            .and_then(|s| s.elements.iter().find(|e| e.id == id))
            .map(|e| e.taps)
            .unwrap_or(0)
    }

    fn element_known(store: &Arc<AgentStore>, screen: &str, id: &str) -> bool {
        store
            .screenmap_status(None)
            .map
            .screens
            .iter()
            .find(|s| s.name == screen)
            .is_some_and(|s| s.elements.iter().any(|e| e.id == id))
    }

    fn open_screen(store: &Arc<AgentStore>, at: f64) {
        store.screenmap_push(Event::Screen {
            time: at,
            name: "HOME".into(),
        });
    }

    #[test]
    fn start_reads_the_touch_devices_the_device_clock_and_one_snapshot() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let recorder = ready(&runner, &store, &start_clock());
        assert!(!recorder.idle());
        let calls = runner.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![
                vec!["-s", "emulator-5554", "shell", "getevent", "-p"],
                vec!["-s", "emulator-5554", "shell", "date", "+%s%3N"],
                vec![
                    "-s",
                    "emulator-5554",
                    "exec-out",
                    "uiautomator",
                    "dump",
                    "/dev/tty"
                ],
            ]
        );
        assert_eq!(store.screenmap_clock(), 500.0);
        assert_eq!(store.screenmap_status(None).tap_error, None);
    }

    #[test]
    fn no_touch_device_sets_the_error_and_idles() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("add device 1: /dev/input/event0\n  events:\n    KEY (0001): 0074\n");
        let store = store("com.app");
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 0.0);
        recorder.start();
        assert!(recorder.idle());
        assert_eq!(runner.calls.lock().unwrap().len(), 1);
        let error = store.screenmap_status(None).tap_error.unwrap();
        assert!(error.contains("no touch input device"), "{error}");
        recorder.poke(10.0);
        recorder.tick(10_000.0);
        assert_eq!(runner.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_tap_resolves_against_the_snapshot_taken_before_it() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let mut recorder = ready(&runner, &store, &start_clock());
        open_screen(&store, 1_700_000_000_500.0);
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00003fe5", "0000349d", "5.050000"),
        );
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 1);
        assert!(element_known(&store, "HOME", "btn_catalog_next"));
    }

    fn unresolved(store: &Arc<AgentStore>, screen: &str) -> usize {
        store
            .screenmap_status(None)
            .map
            .screens
            .iter()
            .find(|s| s.name == screen)
            .map_or(0, |s| s.unresolved.len())
    }

    #[test]
    fn a_tap_on_nothing_identifiable_is_kept_as_unresolved() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let mut recorder = ready(&runner, &store, &start_clock());
        open_screen(&store, 1_700_000_000_500.0);
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00001000", "00001000", "5.050000"),
        );
        assert_eq!(unresolved(&store, "HOME"), 1);
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 0);
    }

    fn other_dump() -> String {
        dump("com.app").replace("txt_catalog_title", "txt_other_title")
    }

    #[test]
    fn a_fast_tap_is_kept_when_the_next_snapshot_still_shows_its_element() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let clock = start_clock();
        let mut recorder = ready(&runner, &store, &clock);
        open_screen(&store, 1_700_000_000_500.0);
        feed(&mut recorder, 1_700_000_001_000.0, &touch("5.000000", "00003fe5", "0000349d", "5.050000"));
        feed(&mut recorder, 1_700_000_001_300.0, &touch("5.300000", "00003fe5", "0000349d", "5.350000"));
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 1);
        runner.enqueue_ok(&dump("com.app"));
        clock.set(1_700_000_002_000.0);
        recorder.snapshot();
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 2);
        assert_eq!(unresolved(&store, "HOME"), 0);
    }

    #[test]
    fn a_fast_tap_is_unresolved_when_the_screen_changed_under_it() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let clock = start_clock();
        let mut recorder = ready(&runner, &store, &clock);
        open_screen(&store, 1_700_000_000_500.0);
        feed(&mut recorder, 1_700_000_001_000.0, &touch("5.000000", "00003fe5", "0000349d", "5.050000"));
        feed(&mut recorder, 1_700_000_001_300.0, &touch("5.300000", "00003fe5", "0000349d", "5.350000"));
        runner.enqueue_ok(&other_dump());
        clock.set(1_700_000_002_000.0);
        recorder.snapshot();
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 1);
        assert_eq!(unresolved(&store, "HOME"), 1);
    }

    #[test]
    fn a_fast_tap_with_no_later_snapshot_ends_unresolved() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let mut recorder = ready(&runner, &store, &start_clock());
        open_screen(&store, 1_700_000_000_500.0);
        feed(&mut recorder, 1_700_000_001_000.0, &touch("5.000000", "00003fe5", "0000349d", "5.050000"));
        feed(&mut recorder, 1_700_000_001_300.0, &touch("5.300000", "00003fe5", "0000349d", "5.350000"));
        recorder.finish();
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 1);
        assert_eq!(unresolved(&store, "HOME"), 1);
    }

    #[test]
    fn a_tap_while_another_app_is_on_screen_is_ignored() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let clock = start_clock();
        let mut recorder = ready(&runner, &store, &clock);
        open_screen(&store, 1_700_000_000_500.0);
        runner.enqueue_ok(&dump("com.other"));
        clock.set(1_700_000_000_800.0);
        recorder.snapshot();
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00003fe5", "0000349d", "5.050000"),
        );
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 0);
        assert_eq!(unresolved(&store, "HOME"), 0);
    }

    #[test]
    fn with_no_screen_view_a_tap_on_a_test_id_names_the_app_and_maps_provisionally() {
        let runner = FakeRunner::new();
        let store = store("");
        let clock = start_clock();
        let mut recorder = ready(&runner, &store, &clock);
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00003fe5", "0000349d", "5.050000"),
        );
        let status = store.screenmap_status(None);
        assert_eq!(status.map.app, "com.app");
        assert_eq!(element_taps(&store, bh_screenmap::PROVISIONAL, "txt_catalog_title"), 1);
        assert_eq!(status.signal_warning, None);
        runner.enqueue_ok(&dump("com.app"));
        clock.set(1_700_000_002_000.0);
        recorder.snapshot();
        feed(
            &mut recorder,
            1_700_000_017_000.0,
            &touch("21.000000", "00003fe5", "0000349d", "21.050000"),
        );
        let warning = store.screenmap_status(None).signal_warning.unwrap();
        assert!(warning.contains("or under \"(no screen view)\""), "{warning}");
    }

    #[test]
    fn the_tap_that_names_the_app_keeps_its_snapshot_for_recognition() {
        let runner = FakeRunner::new();
        let store = store("");
        let mut recorder = ready(&runner, &store, &start_clock());
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00003fe5", "0000349d", "5.050000"),
        );
        assert!(element_known(&store, bh_screenmap::PROVISIONAL, "btn_catalog_next"));
    }

    #[test]
    fn a_snapshot_taken_before_the_app_was_known_is_kept_once_a_tap_uses_it() {
        let runner = FakeRunner::new();
        let store = Arc::new(AgentStore::new(AgentLimits::default()));
        store.screenmap_begin("emulator-5554", None);
        let mut recorder = ready(&runner, &store, &start_clock());
        store.screenmap_note_app("com.app");
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00001000", "00001000", "5.050000"),
        );
        assert!(element_known(&store, bh_screenmap::PROVISIONAL, "btn_catalog_next"));
    }

    #[test]
    fn snapshots_come_from_the_argent_helper_when_it_answers() {
        let runner = FakeRunner::new();
        runner.enqueue_ok(PROBE);
        runner.enqueue_ok("1700000000500\n");
        let store = store("com.app");
        let helper_dump = format!(
            "<hierarchy><node package=\"com.android.systemui\" bounds=\"[0,0][1280,140]\" clickable=\"false\" text=\"\" resource-id=\"\" content-desc=\"\" />{}</hierarchy>",
            dump("com.app").split("<hierarchy rotation=\"0\">").nth(1).unwrap().split("</hierarchy>").next().unwrap()
        );
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 1_700_000_000_000.0)
            .with_helper(move || Some(helper_dump.clone()));
        recorder.start();
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
        open_screen(&store, 1_700_000_000_500.0);
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00003fe5", "0000349d", "5.050000"),
        );
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 1);
        assert_eq!(store.screenmap_status(None).tap_error, None);
    }

    #[test]
    fn forwarded_ports_are_read_for_the_device_only() {
        let list = "emulator-5554 tcp:55090 tcp:33381\nemulator-5556 tcp:6000 tcp:7000\nemulator-5554 localabstract:x tcp:1\n";
        assert_eq!(forwarded_ports(list, "emulator-5554"), [55090]);
    }

    #[test]
    fn with_no_screen_view_and_no_app_other_taps_are_counted_and_reported() {
        let runner = FakeRunner::new();
        let store = store("");
        let mut recorder = ready(&runner, &store, &start_clock());
        for _ in 0..5 {
            feed(
                &mut recorder,
                1_700_000_001_000.0,
                &touch("5.000000", "00001000", "00001000", "5.050000"),
            );
        }
        let status = store.screenmap_status(None);
        assert!(status.map.screens.is_empty());
        let warning = status.signal_warning.unwrap();
        assert!(warning.contains("the app is unknown, so 5 taps were not mapped"), "{warning}");
    }

    #[test]
    fn no_warning_once_a_screen_view_arrived() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let mut recorder = ready(&runner, &store, &start_clock());
        open_screen(&store, 1_700_000_000_500.0);
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00003fe5", "0000349d", "5.050000"),
        );
        assert_eq!(store.screenmap_status(None).signal_warning, None);
    }

    #[test]
    fn a_tap_before_any_snapshot_is_dropped() {
        let runner = FakeRunner::new();
        runner.enqueue_ok(PROBE);
        runner.enqueue_ok("1700000000500\n");
        runner.enqueue_fail("error: device offline");
        let store = store("com.app");
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || {
            1_700_000_000_000.0
        });
        recorder.start();
        open_screen(&store, 1_700_000_000_500.0);
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00003fe5", "0000349d", "5.050000"),
        );
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 0);
    }

    #[test]
    fn a_snapshot_finished_after_the_touch_does_not_resolve_it() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let clock = Rc::new(Cell::new(1_700_000_005_000.0));
        let mut recorder = ready(&runner, &store, &clock);
        open_screen(&store, 1_700_000_000_500.0);
        feed(
            &mut recorder,
            1_700_000_001_000.0,
            &touch("5.000000", "00003fe5", "0000349d", "5.050000"),
        );
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 0);
    }

    #[test]
    fn a_failed_dump_keeps_the_previous_snapshot_and_reports_the_raw_text() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let clock = start_clock();
        let mut recorder = ready(&runner, &store, &clock);
        runner.enqueue_fail("adb: device 'emulator-5554' not found");
        clock.set(1_700_000_002_000.0);
        recorder.snapshot();
        let error = store.screenmap_status(None).tap_error.unwrap();
        assert!(
            error.contains("device 'emulator-5554' not found"),
            "{error}"
        );
        open_screen(&store, 1_700_000_002_500.0);
        feed(
            &mut recorder,
            1_700_000_003_000.0,
            &touch("9.000000", "00003fe5", "0000349d", "9.050000"),
        );
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 1);
        runner.enqueue_ok(&dump("com.app"));
        recorder.snapshot();
        assert_eq!(store.screenmap_status(None).tap_error, None);
    }

    #[test]
    fn an_unparsable_dump_reports_its_text() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("ERROR: null root node returned by UiTestAutomationBridge.");
        let store = store("com.app");
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 0.0);
        recorder.snapshot();
        let error = store.screenmap_status(None).tap_error.unwrap();
        assert!(error.contains("null root node"), "{error}");
    }

    #[test]
    fn a_snapshot_of_another_package_is_ignored_when_the_app_is_known() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        runner.enqueue_ok(&dump("com.other"));
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || {
            1_700_000_000_000.0
        });
        open_screen(&store, 1.0);
        recorder.snapshot();
        assert!(!element_known(&store, "HOME", "btn_catalog_next"));
        runner.enqueue_ok(&dump("com.app"));
        recorder.snapshot();
        assert!(element_known(&store, "HOME", "btn_catalog_next"));
    }

    #[test]
    fn a_snapshot_names_the_app_only_after_a_screen_was_seen() {
        let runner = FakeRunner::new();
        let store = store("");
        runner.enqueue_ok(&dump("com.launcher"));
        runner.enqueue_ok(&dump("com.found"));
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 1.0);
        recorder.snapshot();
        assert_eq!(store.screenmap_app(), "");
        store.screenmap_push(Event::Screen { time: 1.0, name: "HOME".into() });
        recorder.snapshot();
        assert_eq!(store.screenmap_app(), "com.found");
    }

    #[test]
    fn a_swipe_produces_no_tap_but_schedules_a_snapshot() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let mut recorder = ready(&runner, &store, &start_clock());
        let before = runner.calls.lock().unwrap().len();
        open_screen(&store, 1_700_000_000_500.0);
        feed(&mut recorder, 1_700_000_001_000.0, &swipe());
        assert_eq!(element_taps(&store, "HOME", "txt_catalog_title"), 0);
        recorder.tick(1_700_000_001_300.0);
        assert_eq!(runner.calls.lock().unwrap().len(), before);
        runner.enqueue_ok(&dump("com.app"));
        recorder.tick(1_700_000_001_700.0);
        let calls = runner.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), before + 1);
        assert_eq!(
            calls.last().unwrap()[2..],
            ["exec-out", "uiautomator", "dump", "/dev/tty"]
        );
    }

    #[test]
    fn a_new_touch_restarts_the_wait_and_a_poke_snapshots_at_once() {
        let runner = FakeRunner::new();
        let store = store("com.app");
        let mut recorder = ready(&runner, &store, &start_clock());
        let before = runner.calls.lock().unwrap().len();
        feed(&mut recorder, 1_700_000_001_000.0, &swipe());
        feed(&mut recorder, 1_700_000_001_500.0, &swipe());
        recorder.tick(1_700_000_002_100.0);
        assert_eq!(runner.calls.lock().unwrap().len(), before);
        runner.enqueue_ok(&dump("com.app"));
        recorder.tick(1_700_000_002_300.0);
        assert_eq!(runner.calls.lock().unwrap().len(), before + 1);
        runner.enqueue_ok(&dump("com.app"));
        recorder.poke(1_700_000_003_000.0);
        recorder.tick(1_700_000_003_000.0);
        assert_eq!(runner.calls.lock().unwrap().len(), before + 2);
    }

    #[test]
    fn a_lab_device_waits_for_argent_without_competing_for_ui_automation() {
        let runner = FakeRunner::new();
        runner.enqueue_ok(&dump("com.app"));
        let store = store("com.app");
        store.try_start_lab_run(Some("emulator-5554"), serde_json::json!({})).unwrap();
        let attempts = Cell::new(0);
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 0.0)
            .with_helper(|| {
                attempts.set(attempts.get() + 1);
                (attempts.get() == 2).then(|| dump("com.app"))
            });
        recorder.snapshot();
        assert!(runner.calls.lock().unwrap().is_empty());
        recorder.tick(SETTLE_MS);
        assert_eq!(recorder.history.len(), 1);
        assert_eq!(store.screenmap_status(None).tap_error, None);
        let mut other = Recorder::new(&runner, store.clone(), "emulator-5556", || 0.0).with_helper(|| None);
        other.snapshot();
        assert_eq!(other.history.len(), 1);
        assert_eq!(runner.calls.lock().unwrap()[0][1], "emulator-5556");
        store.finish_lab_run("emulator-5554");
        runner.enqueue_ok(&dump("com.app"));
        recorder.snapshot();
        assert_eq!(runner.calls.lock().unwrap()[1][1], "emulator-5554");
    }

    #[test]
    fn a_cold_lab_helper_has_a_bounded_startup_window() {
        for ready_at in [Some(3), None] {
            let runner = FakeRunner::new();
            let store = store("com.app");
            store.try_start_lab_run(Some("emulator-5554"), serde_json::json!({})).unwrap();
            let attempts = Cell::new(0);
            let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 0.0)
                .with_helper(|| {
                    attempts.set(attempts.get() + 1);
                    (Some(attempts.get()) == ready_at).then(|| dump("com.app"))
                });
            recorder.snapshot();
            for i in 1..=6 {
                recorder.tick(SETTLE_MS * i as f64);
            }
            assert_eq!(attempts.get(), ready_at.unwrap_or(4));
            assert_eq!(recorder.history.len(), usize::from(ready_at.is_some()));
            assert!(runner.calls.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn a_killed_dump_retries_the_helper_once_without_another_touch() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("Killed \n");
        let store = store("com.app");
        let attempts = Cell::new(0);
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 0.0)
            .with_helper(|| {
                attempts.set(attempts.get() + 1);
                (attempts.get() == 2).then(|| dump("com.app"))
            });
        recorder.snapshot();
        assert!(store.screenmap_status(None).tap_error.is_some());
        recorder.tick(SETTLE_MS);
        assert_eq!(store.screenmap_status(None).tap_error, None);
        assert_eq!(recorder.history.len(), 1);
        recorder.tick(SETTLE_MS * 2.0);
        assert_eq!(attempts.get(), 2);
        assert_eq!(runner.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_missing_helper_does_not_keep_retrying_or_redump() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("Killed");
        let store = store("com.app");
        let attempts = Cell::new(0);
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 0.0)
            .with_helper(|| {
                attempts.set(attempts.get() + 1);
                None
            });
        recorder.snapshot();
        recorder.tick(SETTLE_MS - 1.0);
        assert_eq!(attempts.get(), 1);
        recorder.tick(SETTLE_MS);
        recorder.tick(SETTLE_MS * 2.0);
        assert_eq!(attempts.get(), 2);
        assert_eq!(runner.calls.lock().unwrap().len(), 1);
        assert!(store.screenmap_status(None).tap_error.is_some());
    }

    #[test]
    fn killed_dump_names_the_competing_automation_tool() {
        let store = Arc::new(AgentStore::new(AgentLimits::default()));
        store.screenmap_begin("emulator-5554", None);
        let runner = FakeRunner::new();
        runner.enqueue_ok("Killed \n");
        let mut recorder = Recorder::new(&runner, store.clone(), "emulator-5554", || 0.0);
        recorder.snapshot();
        let error = store.screenmap_status(None).tap_error.unwrap();
        assert!(error.contains("Argent"));
        assert!(error.ends_with("Killed"));
    }
}
