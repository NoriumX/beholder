#[cfg(test)]
mod exploration_tests {
    use super::explore::{inspect,traffic};
    use serde_json::json;

    #[test]
    fn excludes_background_traffic_from_screen_steps() {
        let routes = vec![serde_json::from_value(json!({
            "id":"data", "match":{"host":"sample.test","pathPrefix":"/data"}, "target":"http://127.0.0.1:3000"
        })).unwrap()];
        let requests = vec![
            json!({"host":"os.test","path":"/data","failed":true}),
            json!({"host":"sample.test","path":"/database","status":500}),
            json!({"host":"sample.test","path":"/data","status":200}),
            json!({"host":"sample.test","path":"/data/id","status":401}),
        ];
        assert_eq!(traffic(&requests,&routes),(2,1));
    }
    use bh_screenmap::tree::UiNode;

    #[test]
    fn only_taps_unique_approved_enabled_controls_in_the_app() {
        let button = |id:&str| UiNode { package:"dev.example".into(), resource_id:format!("dev.example:id/{id}"),
            class:"android.widget.Button".into(),text:"private value".into(),clickable:true,enabled:true,bounds:[10,10,50,30],..Default::default() };
        let mut foreign = button("next");
        foreign.package = "system".into();
        let mut field = button("field");
        field.class = "android.widget.EditText".into();
        let mut nodes = vec![foreign,button("other"),button("send"),button("next"),field];
        assert!(inspect(&nodes,"dev.example",&["next"],&["send"]).targets.is_empty());
        for (index,node) in nodes.iter_mut().enumerate() {
            let y = index as i32 * 50;
            node.bounds = [10,y+10,50,y+30];
        }
        let check = |nodes: &[UiNode]| inspect(nodes,"dev.example",&["next","send","field"],&["send"]);
        let screen = check(&nodes);
        assert_eq!(screen.targets,vec![(30,170)]);
        assert_eq!((screen.forms,screen.protected,screen.unknown),(1,1,1));
        let mut repeated = nodes;
        repeated.push(button("next"));
        assert!(check(&repeated).targets.is_empty());
        assert_ne!(check(&repeated).key,screen.key);
    }
}

pub(super) mod explore;
mod outbox;
mod slot;

use bh_agent::lab_catalog::{Business, Connectivity, Exercise, FreshInstall};
use serde_json::{Value, json};
use bh_device::{find_aapt, AdbScanner, CommandRunner, DeviceScanner, RealSdkRunner};
use std::time::{Duration, Instant};
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::Manager;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(super) struct Install {
    spec: FreshInstall,
    pub(super) instance: String,
    package: String,
    version: String,
    path: PathBuf,
    digest: String,
}

fn verify_apk(badging: &str, package: &str, version: &str, code: u32) -> Result<(), String> {
    let line = badging
        .lines()
        .find(|line| line.starts_with("package:"))
        .ok_or("Missing APK metadata")?;
    let field = |name: &str| {
        line.split_once(&format!(" {name}='"))
            .and_then(|(_, tail)| tail.split_once("'"))
            .map(|(v, _)| v)
    };
    if field("name") != Some(package)
        || field("versionName") != Some(version)
        || field("versionCode") != Some(code.to_string().as_str())
    {
        return Err(format!(
            "Expected {package} {version} (build {code}). Choose the matching APK."
        ));
    }
    Ok(())
}

fn adb(runner: &dyn CommandRunner, serial: &str, args: &[&str]) -> Result<String, String> {
    let mut command = vec!["-s", serial];
    command.extend(args);
    let output = runner.run(&command).map_err(|e| e.to_string())?;
    if !output.success {
        return Err(format!(
            "adb {}: {}{}",
            command.join(" "),
            output.stdout,
            output.stderr
        ));
    }
    Ok(output.stdout)
}

fn check_profile_available(runner: &dyn CommandRunner, serial: &str, avd: &str) -> Result<(), String> {
    match adb(runner, serial, &["emu", "avd", "name"]) {
        Ok(name) if name.lines().next() == Some(avd) => Err(format!(
            "Close {avd} before a fresh run. Its current session was left untouched."
        )),
        Ok(_) => Ok(()),
        Err(error) => {
            std::thread::sleep(Duration::from_millis(750));
            if runner.run(&["devices"]).is_ok_and(|out| {
                out.success && out.stdout.starts_with("List of devices attached")
                    && !out.stdout.lines().any(|line| line.split_whitespace().next() == Some(serial))
            }) {
                return Ok(());
            }
            Err(error)
        }
    }
}

fn verify_device(runner: &dyn CommandRunner, serial: &str, avd: &str, instance: &str) -> Result<(), String> {
    if serial
        .strip_prefix("emulator-")
        .and_then(|s| s.parse::<u16>().ok())
        .is_none()
    {
        return Err("A fresh install requires an Android emulator".into());
    }
    let name = adb(runner, serial, &["emu", "avd", "name"])?;
    if name.lines().next() != Some(avd) {
        return Err(format!(
            "Expected emulator {avd}. adb -s {serial} emu avd name: {name}"
        ));
    }
    let id = adb(runner, serial, &["emu", "avd", "id"])?;
    if id.lines().next() != Some(instance) {
        return Err(format!("Expected Lab instance {instance}. adb -s {serial} emu avd id: {id}"));
    }
    Ok(())
}

const NOTIFICATIONS: &str = "android.permission.POST_NOTIFICATIONS";

fn check_permission(runner: &dyn CommandRunner, serial: &str, package: &str, granted: bool) -> Result<(), String> {
    let dump = adb(runner, serial, &["shell", "dumpsys", "package", package])?;
    let row = dump.lines().map(str::trim).find(|line| line.starts_with(&format!("{NOTIFICATIONS}: granted="))).unwrap_or_default();
    if !row.starts_with(&format!("{NOTIFICATIONS}: granted={granted}")) {
        return Err(format!("Expected notifications granted={granted}. adb -s {serial} shell dumpsys package {package}: {row}"));
    }
    Ok(())
}

fn launcher(runner: &dyn CommandRunner, serial: &str, package: &str) -> Result<String, String> {
    let adb = |args: &[&str]| adb(runner, serial, args);
    let resolved = adb(&["shell", "cmd", "package", "resolve-activity", "--brief",
        "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", "-p", package])?;
    let component = resolved.lines().last().map(str::trim).unwrap_or_default();
    if !component.split_once('/').is_some_and(|(owner, activity)| owner == package
        && !activity.is_empty() && activity.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))) {
        return Err(format!("Expected a launcher for {package}. adb shell cmd package resolve-activity: {resolved}"));
    }
    Ok(component.to_owned())
}

fn health_event(package: &str, line: &str) -> Option<&'static str> {
    let (kind, fields) = line.split_once(": [")?;
    let process = fields.split(',').nth(2)?.trim().split(':').next()?;
    if process != package { return None; }
    match kind.split_whitespace().last()?.rsplit('/').next()? {
        "am_crash" => Some("Crash"),
        "am_anr" => Some("ANR"),
        _ => None,
    }
}

fn check_proxy(runner: &dyn CommandRunner, serial: &str, port: u16) -> Result<(), String> {
    let value = adb(runner, serial, &["shell", "settings", "get", "global", "http_proxy"])?;
    if value.trim() != format!("10.0.2.2:{port}") {
        return Err(format!("Expected Beholder capture. adb -s {serial} shell settings get global http_proxy: {value}"));
    }
    Ok(())
}

const NETWORK_STATUS: &str = r#"dumpsys connectivity | awk '/Active default network:/ {id=$NF} /NetworkAgentInfo/ && id && index($0,"network{"id"}") {print id, /[& ]VALIDATED[& ]/, (/ni[{]WIFI CONNECTED/ ? "wifi" : "other")}'"#;
const EMULATOR_WIFI: &str = r#"cmd wifi status | awk '/^Wifi is connected to "AndroidWifi"$/ {print "AndroidWifi"}'"#;
const LOCAL_PROBES: &str = r#"dumpsys network_stack | awk '/^[0-9]+ - / {id=$1} $3 ~ /^PROBE_HTTPS?$/ && $4 ~ /^http:\/\/10[.]0[.]2[.]2:[0-9]+\/[a-zA-Z0-9_.\/-]*generate_204$/ && $6 ~ /^ret=[0-9]+$/ {print id, $3, $4, $6}' | head -2"#;

const ANDROID_CONFIGURATION: &str = r#"dumpsys -t 2 activity activities | sed -n 's/^ *mGlobalConfig=//p' | sort -u | grep . || cmd activity get-config | sed -n 's/^config: //p'"#;

fn wait_for_configuration(mut sample: impl FnMut() -> Result<(Duration, String), String>) -> Result<(), String> {
    let mut previous = String::new();
    let mut since = Duration::ZERO;
    loop {
        let (elapsed, current) = sample()?;
        if elapsed >= Duration::from_secs(12) {
            return Err("Android configuration did not stabilize before launch".into());
        }
        if current.trim().is_empty() || current != previous {
            previous = current;
            since = elapsed;
        } else if elapsed.saturating_sub(since) >= Duration::from_millis(1500) {
            return Ok(());
        }
    }
}

fn validated(status: &str, probes: &str, url: &str, previous_network: Option<u32>) -> Option<Connectivity> {
    let (network, transport @ ("1 wifi" | "1 other")) = status.trim().split_once(' ')? else { return None };
    let response = |kind: &str| {
        let prefix = format!("{network} {kind} {url} ret=");
        probes.lines().find_map(|line| line.strip_prefix(&prefix))?.parse().ok()
    };
    let proof = Connectivity {
        previous_network,
        network: network.parse().ok()?,
        wifi: transport == "1 wifi",
        http: response("PROBE_HTTP")?,
        https: response("PROBE_HTTPS")?,
    };
    proof.verified().then_some(proof)
}

impl Install {
    pub(super) fn capture(
        &self,
        app: &tauri::AppHandle,
        runner: Arc<bh_device::RealRunner>,
        serial: &str,
        selection: &super::catalog::Selection,
        rules: Vec<bh_proxy::GuardRule>,
    ) -> Result<(bh_proxy::ProxyHandle, Arc<bh_proxy::HostStats>), String> {
        let state = app.state::<crate::state::AppState>();
        let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
        let config = bh_config::load(&dir).map_err(|e| e.to_string())?;
        let ca = bh_ca::generate_ca().map_err(|e| e.to_string())?;
        let filename = bh_ca::system_cert_filename(&ca.cert_pem).map_err(|e| e.to_string())?;
        verify_device(runner.as_ref(), serial, &self.spec.avd, &self.instance)?;
        tauri::async_runtime::block_on(bh_capture::start::install_ca(
            runner.clone(), serial, filename, ca.cert_pem.clone(),
        ))?;
        let (routes, stats) = selection.private_capture(
            &state.routes.read().unwrap_or_else(|e| e.into_inner()), rules,
        )?;
        let sink = crate::sessions::SerialSink::new(
            state.current_sink(), Some(app.state::<crate::state::AgentState>().store.clone()), serial, Some(&self.spec.avd),
        );
        app.state::<crate::state::AgentState>().store.lab_build(serial, &self.package, &self.version, self.spec.version_code);
        let hosts = crate::commands::host_rules::effective_rules(&config.proxy);
        let proxy = tauri::async_runtime::block_on(bh_proxy::start_mitm_with_stats(
            0, &ca, bh_capture::start::body_cap(None), Arc::new(sink),
            bh_capture::start::metro_bypass(config.metro.port, config.metro.capture),
            Arc::new(std::sync::RwLock::new(hosts)), stats.clone(), routes,
        )).map_err(|e| e.to_string())?;
        if let Err(error) = self.attach_proxy(runner.as_ref(), serial, proxy.port) {
            tauri::async_runtime::block_on(proxy.stop());
            return Err(error);
        }
        Ok((proxy, stats))
    }

    fn attach_proxy(&self, runner: &dyn CommandRunner, serial: &str, port: u16) -> Result<(), String> {
        verify_device(runner, serial, &self.spec.avd, &self.instance)?;
        let proxy = format!("10.0.2.2:{port}");
        adb(runner, serial, &["shell", "settings", "put", "global", "http_proxy", &proxy])?;
        check_proxy(runner, serial, port)
    }

    pub(super) fn simulate_connectivity(
        &self,
        runner: &dyn CommandRunner,
        serial: &str,
        port: u16,
        url: &str,
        stopped: impl Fn() -> bool,
    ) -> Result<Connectivity, String> {
        verify_device(runner, serial, &self.spec.avd, &self.instance)?;
        check_proxy(runner, serial, port)?;
        if stopped() {
            return Err("stopped".into());
        }
        let initial = adb(runner, serial, &["shell", NETWORK_STATUS])?;
        let previous = initial.split_whitespace().next().map(str::parse).transpose()
            .map_err(|_| format!("adb -s {serial} shell {NETWORK_STATUS}: {initial}"))?;
        let restart = if initial.trim_end().ends_with(" wifi") {
            let wifi = adb(runner, serial, &["shell", EMULATOR_WIFI])?;
            if wifi.trim() != "AndroidWifi" {
                return Err("Use the emulator's default AndroidWifi network for simulated connectivity. No network settings were changed.".into());
            }
            "svc wifi disable && sleep 2 && svc wifi enable && sleep 2 && cmd wifi connect-network AndroidWifi open"
        } else {
            "svc data disable && sleep 5 && svc data enable"
        };
        for key in ["captive_portal_http_url", "captive_portal_https_url"] {
            adb(runner, serial, &["shell", "settings", "put", "global", key, url])?;
        }
        adb(runner, serial, &["shell", restart])?;
        let start = Instant::now();
        loop {
            if stopped() {
                return Err("stopped".into());
            }
            let status = adb(runner, serial, &["shell", NETWORK_STATUS])?;
            let probes = adb(runner, serial, &["shell", LOCAL_PROBES])?;
            if let Some(proof) = validated(&status, &probes, url, previous) {
                check_proxy(runner, serial, port)?;
                return Ok(proof);
            }
            if start.elapsed() >= Duration::from_secs(45) {
                return Err(format!("Android did not validate both local probes. adb -s {serial} shell {NETWORK_STATUS}: {status}\nadb -s {serial} shell {LOCAL_PROBES}: {probes}"));
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    pub(super) fn prepare(
        dir: &Path,
        spec: &FreshInstall,
        package: &str,
        version: &str,
    ) -> Result<Self, String> {
        let root = dir.canonicalize().map_err(|e| e.to_string())?;
        let path = root
            .join(&spec.apk)
            .canonicalize()
            .map_err(|e| format!("{}: {e}", spec.apk))?;
        if path.parent() != Some(root.as_path()) || !path.is_file() {
            return Err("The APK must be in the Beholder library".into());
        }
        let digest = bh_agent::lab::baseline::file_revision(&path)
            .map_err(|e| format!("Cannot read the selected APK: {e}"))?;
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        let aapt =
            find_aapt(sdk.sdk_root()).ok_or("Install Android build tools to verify the APK")?;
        let output = Command::new(aapt)
            .args(["dump", "badging"])
            .arg(&path)
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "aapt dump badging: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        verify_apk(
            &String::from_utf8_lossy(&output.stdout),
            package,
            version,
            spec.version_code,
        )?;
        Ok(Self {
            spec: spec.clone(),
            instance: bh_routes::share::new_uuid(),
            package: package.into(),
            version: version.into(),
            path,
            digest,
        })
    }

    pub(super) fn install(&self, runner: &dyn CommandRunner, serial: &str) -> Result<(), String> {
        verify_device(runner, serial, &self.spec.avd, &self.instance)?;
        for package in &self.spec.required_packages {
            let list = adb(runner, serial, &["shell", "pm", "list", "packages", "-e", package])?;
            let expected = format!("package:{package}");
            if !list.lines().any(|line| line.trim() == expected) {
                return Err(format!("{} needs {package} enabled before installation. adb -s {serial} shell pm list packages -e {package}: {list}", self.spec.avd));
            }
        }
        let packages = adb(
            runner,
            serial,
            &["shell", "pm", "list", "packages", "-u", &self.package],
        )?;
        if !packages.trim().is_empty() {
            return Err(format!("Use a clean profile. No data was cleared. adb -s {serial} shell pm list packages -u {}: {packages}", self.package));
        }
        let path = self.path.to_str().ok_or("Invalid APK filename")?;
        let result = adb(runner, serial, &["install", "-R", path])?;
        if !result.lines().any(|line| line.trim() == "Success") {
            return Err(format!("adb -s {serial} install -R: {result}"));
        }
        let dump = adb(
            runner,
            serial,
            &["shell", "dumpsys", "package", &self.package],
        )?;
        let version = format!("versionName={}", self.version);
        let code = format!("versionCode={}", self.spec.version_code);
        if !dump.lines().any(|l| l.trim() == version)
            || !dump
                .lines()
                .any(|l| l.split_whitespace().next() == Some(code.as_str()))
        {
            return Err(format!(
                "Installed build differs from {} ({})",
                self.version, self.spec.version_code
            ));
        }
        let command = super::context::apk_command(&self.package);
        let installed = adb(runner, serial, &["shell", &command])?;
        let digest = installed.trim();
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Could not read the installed APK's SHA-256. Check the emulator and retry.".into());
        }
        if !digest.eq_ignore_ascii_case(&self.digest) {
            return Err("The installed APK's SHA-256 differs from the selected file. Check the APK library and retry.".into());
        }
        for permission in &self.spec.grant {
            adb(runner, serial, &["shell", "pm", "grant", &self.package, permission])?;
        }
        if let Some(exercise @ (Exercise::Denied | Exercise::Granted)) = self.spec.exercise {
            let grant = exercise == Exercise::Granted;
            adb(runner, serial, &["shell", "pm", if grant { "grant" } else { "revoke" }, &self.package, NOTIFICATIONS])?;
            check_permission(runner, serial, &self.package, grant)?;
        }
        if let Some(point) = &self.spec.location {
            let result = adb(runner, serial, &[
                "emu", "geo", "fix", &point.longitude.to_string(), &point.latitude.to_string(),
            ])?;
            if result.trim() != "OK" {
                return Err(format!("adb -s {serial} emu geo fix: {result}"));
            }
        }
        Ok(())
    }

    pub(super) fn exercise(&self, runner: &Arc<bh_device::RealRunner>, serial: &str, business: &Business, result: &mut Value) {
        let Some(kind) = self.spec.exercise else { return };
        let device = runner.as_ref();
        let app = self.package.as_str();
        let run = |args: &[&str]| adb(device, serial, args);
        let verify = || verify_device(device, serial, &self.spec.avd, &self.instance);
        let check = || -> Result<(), String> {
            verify()?;
            match kind {
                Exercise::Granted | Exercise::Denied => return check_permission(device, serial, app, kind == Exercise::Granted),
                Exercise::Rotate => {
                    run(&["shell", "wm", "user-rotation", "lock", "1"])?;
                    let start = Instant::now();
                    loop {
                        let display = run(&["shell", "dumpsys", "window", "displays"])?;
                        if display.lines().any(|l| l.contains("mRotation=ROTATION_90") || l.contains("mCurrentRotation=ROTATION_90")) { break; }
                        if start.elapsed() > Duration::from_secs(6) {
                            let evidence = display.lines().filter(|l| l.contains("Rotation=")).take(4).collect::<Vec<_>>();
                            return Err(format!("Expected landscape. adb -s {serial} shell dumpsys window displays: {evidence:?}"));
                        }
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
                Exercise::Resume | Exercise::Restart => {
                    let component = launcher(device, serial, app)?;
                    let previous = run(&["shell", "pidof", app])?;
                    if kind == Exercise::Restart {
                        run(&["shell", "am", "force-stop", app])?;
                    } else {
                        run(&["shell", "input", "keyevent", "KEYCODE_HOME"])?;
                        std::thread::sleep(Duration::from_millis(700));
                        if super::catalog::foreground(&run(&["shell", "dumpsys", "activity", "activities"])?, app) {
                            return Err("The app did not enter the background.".into());
                        }
                    }
                    verify()?;
                    let launch = run(&["shell", "am", "start", "-W", "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER",
                        "-f", "0x10200000", "-n", &component])?;
                    let next = run(&["shell", "pidof", app])?;
                    if !launch.lines().any(|s| s.trim() == "Status: ok") || previous.trim().parse::<u32>().is_err() ||
                        next.trim().parse::<u32>().is_err() || (previous.trim() == next.trim()) != (kind == Exercise::Resume) {
                        return Err(format!("Unexpected process transition. adb shell am start: {launch} adb shell pidof {app}: {previous} -> {next}"));
                    }
                }
            }
            let start = Instant::now();
            loop {
                let xml = crate::taps::hierarchy_xml(runner, serial)?;
                if business.final_screen(app, &bh_screenmap::tree::parse_tree(&xml)) { return Ok(()); }
                if start.elapsed() > Duration::from_secs(10) { return Err("The final Android controls or values changed.".into()); }
                std::thread::sleep(Duration::from_millis(350));
            }
        };
        let checked = (result["ok"] == true).then(check);
        let health = verify().and_then(|_| run(&["logcat", "-b", "events", "-d", "-v", "tag", "am_crash:I", "am_anr:I", "*:S"]));
        let status = health.as_ref().ok().map(|events| events.lines().find_map(|l| health_event(app, l)).unwrap_or("Healthy"));
        result["androidExercise"] = json!({"kind":kind,"verified":checked.as_ref().and_then(|r| r.as_ref().ok()).is_some(),"health":status});
        if let Some(error) = checked.and_then(Result::err).or_else(|| health.err()) {
            *result = super::catalog::failed_report(result.take(), "android", &error);
        }
    }

    pub(super) fn wait_for_android(&self, runner: &dyn CommandRunner, serial: &str, stopped: impl Fn() -> bool) -> Result<(), String> {
        let start = Instant::now();
        wait_for_configuration(|| {
            std::thread::sleep(Duration::from_millis(250));
            if stopped() {
                return Err("stopped".into());
            }
            let current = adb(runner, serial, &["shell", ANDROID_CONFIGURATION])?;
            Ok((start.elapsed(), current))
        })?;
        verify_device(runner, serial, &self.spec.avd, &self.instance)
    }

    pub(super) fn report(
        &self,
        out: &Path,
        began: u64,
        device: Value,
        stopped: bool,
        error: Option<&str>,
        connectivity: Option<Connectivity>,
    ) -> Result<Value, String> {
        let ended = super::now_ms();
        let path = out.join("run.json");
        let mut report: Value = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if stopped {
                    let mut skipped = super::skipped_report("Stopped by user", began as f64);
                    skipped["durationMs"] = json!(ended.saturating_sub(began));
                    skipped
                } else {
                    super::unrun_report(error.unwrap_or("Missing test report"), began as f64, ended as f64)
                }
            }
            Err(e) => return Err(e.to_string()),
        };
        if !report.is_object() {
            return Err("Invalid clean install report".into());
        }
        if stopped || error.is_some() {
            report["ok"] = json!(false);
        }
        report["attempt"] = json!({
            "id": self.instance, "profile": self.spec.avd, "serial": device,
            "startedAt": began, "finishedAt": ended,
            "status": if stopped { "stopped" } else if report["ok"] == true { "passed" } else { "failed" },
        });
        if let Some(proof) = connectivity {
            report["attempt"]["connectivity"] = json!(proof);
        }
        if let Some(reason) = error.filter(|_| !stopped) {
            report["attempt"]["error"] = json!(reason);
        }
        let latest = out.join("latest");
        std::fs::write(out.join("run.tmp"), report.to_string())
            .and_then(|_| std::fs::rename(out.join("run.tmp"), path))
            .and_then(|_| std::fs::write(&latest, &self.instance))
            .and_then(|_| std::fs::rename(latest, out.parent().unwrap().join("latest")))
            .map_err(|e| format!("Cannot save clean install report: {e}"))?;
        Ok(report)
    }

    pub(super) fn with_device(
        &self,
        app: &tauri::AppHandle,
        runner: &dyn CommandRunner,
        store: &bh_agent::LabSlot,
        run: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        let devices = AdbScanner::new(runner).list().map_err(|e| e.to_string())?;
        let avd = &self.spec.avd;
        let state = app.state::<crate::state::AppState>();
        for device in devices.iter().filter(|d| d.is_emulator && !state.sessions.owns_profile(&d.serial)) {
            check_profile_available(runner, &device.serial, avd)?;
        }
        if store.stopped() {
            return Err("stopped".into());
        }
        let slot = tauri::async_runtime::block_on(async {
            let _lock = state.capture_lock.lock().await;
            let slot = slot::Slot::reserve(&state.sessions, avd, &devices)?;
            let serial = format!("emulator-{}", slot.0);
            if state.active_serial.lock().await.as_ref() == Some(&serial)
                || state.sessions.secondary.lock().await.contains(&serial)
                || state.sessions.checkout.lock().unwrap_or_else(|e| e.into_inner()).contains(&serial)
            {
                return Err(format!("Capture already active on {serial}."));
            }
            Ok::<_, String>(slot)
        })?;
        let port = slot.0;
        let serial = format!("emulator-{port}");
        store.update_lab_run(|r| r["device"] = json!(serial));
        let gpu = crate::commands::devices::emulator_gpu(app)?;
        let mut child = crate::profile::start(avd, port, &self.instance, gpu)?;
        let result = super::guarded(|| {
            let start = Instant::now();
            loop {
                if store.stopped() {
                    return Err("stopped".into());
                }
                if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                    return Err(format!("Beholder could not start {avd} on {serial} ({status})"));
                }
                if bh_device::AdbDevice::new(runner, &serial).boot_completed().unwrap_or(false) {
                    verify_device(runner, &serial, avd, &self.instance)?;
                    return run(&serial);
                }
                if start.elapsed() >= Duration::from_secs(240) {
                    return Err(format!("{avd} did not finish booting within 4 minutes"));
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        let close = child.wait_with_output().map_err(|e| e.to_string()).and_then(|out| {
            if out.status.success() {
                return Ok(());
            }
            Err(format!("Temporary profile {avd}: {}", String::from_utf8_lossy(&out.stderr).trim()))
        });
        match (result, close) {
            (Err(error), Err(cleanup)) => Err(format!("{error}. {cleanup}")),
            (result, Ok(_)) => result,
            (_, Err(error)) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_device::FakeRunner;

    #[test]
    fn profile_check_only_ignores_disconnected_emulators_after_confirmed_removal() {
        let runner = FakeRunner::new();
        let serial = "emulator-5556";
        runner.enqueue_fail("Connection refused");
        runner.enqueue_ok("List of devices attached\nemulator-5558 device\n");
        assert!(check_profile_available(&runner, serial, "Lab").is_ok());
        runner.enqueue_fail("Connection refused");
        runner.enqueue_ok("List of devices attached\nemulator-5556 offline\n");
        assert!(check_profile_available(&runner, serial, "Lab").unwrap_err().contains("Connection refused"));
        runner.enqueue_fail("Connection refused");
        runner.enqueue_fail("Unavailable");
        assert!(check_profile_available(&runner, serial, "Lab").is_err());
        runner.enqueue_ok("Lab\nOK\n");
        assert!(check_profile_available(&runner, serial, "Lab").is_err());
        runner.enqueue_ok("Other\nOK\n");
        assert!(check_profile_available(&runner, serial, "Lab").is_ok());
    }

    #[test]
    fn android_configuration_must_stay_quiet_after_the_last_change() {
        let mut samples = [(0, "day"), (1000, "night"), (1500, "day"), (2999, "day"), (3000, "day")].into_iter();
        wait_for_configuration(|| {
            let (ms, config) = samples.next().unwrap();
            Ok((Duration::from_millis(ms), config.to_owned()))
        }).unwrap();
        assert!(samples.next().is_none());
    }

    #[test]
    fn android_configuration_cannot_pass_on_missing_cancelled_or_expired_samples() {
        let mut samples = [(0, "day"), (1500, ""), (2000, "day"), (12_000, "day")].into_iter();
        let error = wait_for_configuration(|| {
            let (ms, config) = samples.next().unwrap();
            Ok((Duration::from_millis(ms), config.to_owned()))
        }).unwrap_err();
        assert!(error.contains("did not stabilize"));
        assert_eq!(wait_for_configuration(|| Err("stopped".into())).unwrap_err(), "stopped");
    }

    #[test]
    fn clean_attempts_keep_separate_results_even_when_stopped_before_boot() {
        let root = std::env::temp_dir().join(bh_routes::share::new_uuid());
        let mut install = installer();
        let first = root.join(&install.instance);
        std::fs::create_dir_all(&first).unwrap();
        std::fs::write(first.join("run.json"), r#"{"ok":true,"passed":3}"#).unwrap();
        let proof = Connectivity { previous_network: Some(100), network: 101, wifi: true, http: 204, https: 204 };
        let finalized = install.report(&first, 10, json!("emulator-5554"), false, None, Some(proof)).unwrap();
        let read = |out: &Path| serde_json::from_slice::<Value>(&std::fs::read(out.join("run.json")).unwrap()).unwrap();
        let passed = read(&first);
        assert_eq!(finalized, passed);
        assert_eq!(passed["attempt"]["status"], "passed");
        assert_eq!(passed["passed"], 3);
        assert_eq!(passed["attempt"]["connectivity"], json!({
            "previousNetwork":100, "network":101, "wifi":true, "http":204, "https":204
        }));
        install.instance = "run-2".into();
        let second = root.join(&install.instance);
        std::fs::create_dir(&second).unwrap();
        install.report(&second, 20, Value::Null, true, Some("stopped"), None).unwrap();
        assert!(read(&second)["attempt"].get("connectivity").is_none());
        assert_eq!(read(&second)["attempt"]["status"], "stopped");
        assert_eq!(read(&second)["ok"], false);
        assert_eq!(read(&second)["errored"], 0);
        assert_eq!(std::fs::read_to_string(root.join("latest")).unwrap(), "run-2");
        assert_eq!(read(&first), passed);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn android_health_uses_only_the_installed_process_and_current_events() {
        let app = "dev.example.demo";
        assert_eq!(health_event(app, "I/am_crash: [0,20,dev.example.demo,42,x]"), Some("Crash"));
        assert_eq!(health_event(app, "am_crash: [0,20,dev.example.demo,42,x]"), Some("Crash"));
        assert_eq!(health_event(app, "am_anr: [0,20,dev.example.demo:worker,42,x]"), Some("ANR"));
        assert_eq!(health_event(app, "am_anr: [0,20,dev.example.demo2,42,x]"), None);
        assert_eq!(health_event(app, "am_start: [0,20,dev.example.demo,42,x]"), None);
    }

    fn installer() -> Install {
        Install {
            instance: "run-1".into(),
            spec: FreshInstall {
                exercise: None,
                avd: "Sample".into(),
                apk: "demo.apk".into(),
                version_code: 12,
                grant: vec![],
                required_packages: vec![],
                location: None,
                outbox: None,
            },
            package: "com.example.demo".into(),
            version: "1.2".into(),
            path: "demo.apk".into(),
            digest: "a".repeat(64),
        }
    }

    #[test]
    fn reconnects_emulator_wifi_and_rejects_probes_from_the_previous_network() {
        let runner = FakeRunner::new();
        let url = "http://10.0.2.2:7000/shop/.well-known/beholder-lab/generate_204";
        let probes = |id| format!("{id} PROBE_HTTPS {url} ret=204\n{id} PROBE_HTTP {url} ret=204");
        for reply in [
            "Sample\nOK", "run-1\nOK", "10.0.2.2:9000", "100 1 wifi", "AndroidWifi",
            "", "", "", "100 1 wifi", &probes(100), "101 1 wifi", &probes(101), "10.0.2.2:9000",
        ] {
            runner.enqueue_ok(reply);
        }
        let proof = installer().simulate_connectivity(&runner, "emulator-5554", 9000, url, || false).unwrap();
        assert!(proof.wifi);
        assert_eq!(proof.previous_network, Some(100));
        assert_eq!(proof.network, 101);
        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls.len(), 13);
        assert!(calls[7][3].contains("cmd wifi connect-network AndroidWifi open"));
        assert!(!calls.iter().any(|call| call.join(" ").contains("svc data")));
    }

    #[test]
    fn leaves_custom_wifi_untouched() {
        let runner = FakeRunner::new();
        for reply in ["Sample\nOK", "run-1\nOK", "10.0.2.2:9000", "100 0 wifi", ""] {
            runner.enqueue_ok(reply);
        }
        let error = installer().simulate_connectivity(&runner, "emulator-5554", 9000, "unused", || false).unwrap_err();
        assert!(error.contains("AndroidWifi"));
        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls.len(), 5);
        assert_eq!(calls[4][3], EMULATOR_WIFI);
    }

    #[test]
    fn local_probes_require_both_responses_and_the_active_network() {
        let url = "http://10.0.2.2:7000/shop/.well-known/beholder-lab/generate_204";
        let one = format!("101 PROBE_HTTPS {url} ret=204");
        let both = format!("{one}\n101 PROBE_HTTP {url} ret=204");
        assert!(!validated("101 1 other\n", &both, url, None).unwrap().wifi);
        assert!(validated("101 0 other", &both, url, None).is_none());
        assert!(validated("101 1 other", &one, url, None).is_none());
        assert!(validated("101 1 other", &both.replacen("204\n", "403\n", 1), url, None).is_none());
        assert!(validated("102 1 other", &both, url, None).is_none());
        assert!(validated("101 1 other", &both.replacen("101 ", "102 ", 1), url, None).is_none());
        assert!(validated("101 1 other", &both, "http://10.0.2.2:7001", None).is_none());
        let runner = FakeRunner::new();
        for reply in ["Sample\nOK", "run-1\nOK", "10.0.2.2:9000", "100 0 other", "", "", "", "101 1 other", &both, "10.0.2.2:9000"] {
            runner.enqueue_ok(reply);
        }
        installer().simulate_connectivity(&runner, "emulator-5554", 9000, url, || false).unwrap();
        let calls = runner.calls.lock().unwrap();
        assert!(calls[6][3].contains("svc data disable"));
        for (index, key) in [(4, "captive_portal_http_url"), (5, "captive_portal_https_url")] {
            assert_eq!(calls[index][..], ["-s", "emulator-5554", "shell", "settings", "put", "global", key, url]);
        }
    }

    #[test]
    fn outbox_never_reads_a_reused_serial() {
        let runner = FakeRunner::new();
        let mut install = installer();
        let guard = bh_proxy::RequestGuard::default();
        assert!(install.outbox(&runner, "emulator-5554", &guard).is_none());
        install.spec.outbox = Some(bh_agent::lab_catalog::Outbox { database: "app.db".into(), table: "pending".into(), restart_client: false });
        runner.enqueue_ok("Sample\nOK");
        runner.enqueue_ok("different-run\nOK");
        let audit = install.outbox(&runner, "emulator-5554", &guard).unwrap();
        assert!(audit.read().unwrap_err().contains("different-run"));
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn outbox_waits_for_table_creation_but_preserves_other_read_errors() {
        let mut install = installer();
        install.spec.outbox = Some(bh_agent::lab_catalog::Outbox {
            database: "app.db".into(), table: "pending".into(), restart_client: false,
        });
        let guard = bh_proxy::RequestGuard::default();
        for (error, retry) in [("Error: in prepare, no such table: pending", true), ("permission denied", false)] {
            let runner = FakeRunner::new();
            runner.enqueue_ok("Sample");
            runner.enqueue_ok("run-1");
            runner.enqueue_fail(error);
            for reply in ["Sample", "run-1", "0"] {
                runner.enqueue_ok(reply);
            }
            let audit = install.outbox(&runner, "emulator-5554", &guard).unwrap();
            let (_done, stop) = std::sync::mpsc::channel();
            let result = audit.initial(&stop);
            if retry {
                assert_eq!(result.unwrap(), Some(0));
                assert_eq!(runner.calls.lock().unwrap().len(), 6);
            } else {
                assert!(result.unwrap_err().contains(error));
                assert_eq!(runner.calls.lock().unwrap().len(), 3);
            }
        }
    }

    #[test]
    fn relaunch_requires_the_same_instance_a_pending_row_and_a_new_process() {
        let mut install = installer();
        install.spec.outbox = Some(bh_agent::lab_catalog::Outbox {
            database: "app.db".into(), table: "pending".into(), restart_client: true,
        });
        let guard = bh_proxy::RequestGuard::default();
        let main = "com.example.demo/.MainActivity";
        for (instance, rows, component, pid, ok, count) in [
            ("other", "1", main, "20", false, 2),
            ("run-1", "0", main, "20", false, 7),
            ("run-1", "1", "other.app/.Main", "20", false, 8),
            ("run-1", "1", "com.example.demo/.Main;ls", "20", false, 8),
            ("run-1", "1", main, "10", false, 12),
            ("run-1", "1", main, "20", true, 12),
        ] {
            let runner = FakeRunner::new();
            for reply in ["Sample", instance, "10", "", "Sample", instance, rows, component,
                "Sample", instance, "Status: ok", pid] {
                runner.enqueue_ok(reply);
            }
            let audit = install.outbox(&runner, "emulator-5554", &guard).unwrap();
            assert_eq!(audit.relaunch().is_ok(), ok);
            let calls = runner.calls.lock().unwrap();
            assert!(calls.iter().all(|c| c[..2] == ["-s", "emulator-5554"]));
            assert_eq!(calls.len(), count);
            if count > 2 {
                assert_eq!(calls[3][2..], ["shell", "am", "force-stop", "com.example.demo"]);
            }
            if ok {
                assert_eq!(calls[10][2..], ["shell", "am", "start", "-W", "-n", main]);
            }
        }
    }

    #[test]
    fn only_the_verified_instance_receives_the_private_proxy() {
        let runner = FakeRunner::new();
        let app = installer();
        for reply in ["Sample\nOK", "other", "Sample\nOK", "run-1", "", "10.0.2.2:9100"] {
            runner.enqueue_ok(reply);
        }
        assert!(app.attach_proxy(&runner, "emulator-5554", 9000).is_err());
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
        let error = app.attach_proxy(&runner, "emulator-5554", 9000).unwrap_err();
        assert!(error.contains("http_proxy: 10.0.2.2:9100"));
        assert_eq!(runner.calls.lock().unwrap()[4], ["-s", "emulator-5554", "shell", "settings", "put", "global", "http_proxy", "10.0.2.2:9000"]);
    }

    #[test]
    fn a_mismatched_proxy_stops_before_changing_connectivity() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("Sample\nOK");
        runner.enqueue_ok("run-1\nOK");
        runner.enqueue_ok("10.0.2.2:9001");
        let err = installer().simulate_connectivity(&runner, "emulator-5554", 9000, "unused", || false).unwrap_err();
        assert!(err.contains("10.0.2.2:9001"));
        assert_eq!(runner.calls.lock().unwrap().len(), 3);
    }

    #[test]
    fn checks_full_build_identity() {
        let line = "package: name='com.example.demo' versionCode='12' versionName='1.2'";
        assert!(verify_apk(line, "com.example.demo", "1.2", 12).is_ok());
        assert!(verify_apk(line, "com.example.demo", "1.2", 1).is_err());
        assert!(verify_apk(line, "com.example.demo", "1.21", 12).is_err());
        assert!(verify_apk(line, "com.example", "1.2", 12).is_err());
    }

    #[test]
    fn leaves_physical_devices_and_existing_installs_alone() {
        let runner = FakeRunner::new();
        let app = installer();
        assert!(app.install(&runner, "usb").is_err());
        runner.enqueue_ok("Other\nOK");
        assert!(app.install(&runner, "emulator-5554").is_err());
        runner.enqueue_ok("Sample\r\nOK");
        runner.enqueue_ok("run-1\r\nOK");
        runner.enqueue_ok("package:com.example.demo");
        assert!(app.install(&runner, "emulator-5554").is_err());
        assert_eq!(runner.calls.lock().unwrap().len(), 4);
    }

    #[test]
    fn refuses_a_replacement_with_the_same_profile_and_serial() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("Sample\nOK");
        runner.enqueue_ok("different-run\nOK");
        let error = installer().install(&runner, "emulator-5554").unwrap_err();
        assert!(error.contains("adb -s emulator-5554 emu avd id: different-run"));
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn requires_exact_enabled_packages_before_installing() {
        let mut app = installer();
        app.spec.required_packages.push("com.example.maps".into());
        let runner = FakeRunner::new();
        runner.enqueue_ok("Sample\nOK");
        runner.enqueue_ok("run-1\nOK");
        runner.enqueue_ok("package:com.example.maps.extra\n");
        let err = app.install(&runner, "emulator-5554").unwrap_err();
        assert!(err.contains("needs com.example.maps enabled"));
        assert!(err.contains("package:com.example.maps.extra"));
        assert_eq!(runner.calls.lock().unwrap().len(), 3);
    }

    #[test]
    fn a_matching_version_cannot_hide_an_unverified_apk() {
        let mut app = installer();
        app.spec.grant.push("android.permission.CAMERA".into());
        for (digest, reason) in [("", "read"), ("invalid", "read"), (&"b".repeat(64), "differs")] {
            let runner = FakeRunner::new();
            for output in ["Sample\nOK", "run-1\nOK", "", "Success", "versionCode=12\nversionName=1.2", digest] {
                runner.enqueue_ok(output);
            }
            let error = app.install(&runner, "emulator-5554").unwrap_err();
            assert!(error.contains("SHA-256") && error.contains(reason), "{error}");
            let calls = runner.calls.lock().unwrap();
            assert_eq!(calls.len(), 6);
            assert_eq!(&calls[5][..3], ["-s", "emulator-5554", "shell"]);
            assert!(calls[5][3].contains("pm path com.example.demo"));
            assert!(calls[5][3].contains("sha256sum"));
        }
    }

    #[test]
    fn sets_a_location_on_the_temporary_emulator_in_longitude_first_order() {
        let mut app = installer();
        app.spec.required_packages.push("com.example.maps".into());
        app.spec.location = Some(bh_agent::lab_catalog::Location { latitude: -23.5, longitude: -46.6 });
        for response in ["OK\r\n", "KO: missing GPS"] {
            let runner = FakeRunner::new();
            for output in ["Sample\nOK", "run-1\nOK", "package:com.example.maps", "", "Success", "versionCode=12\nversionName=1.2", &app.digest, response] {
                runner.enqueue_ok(output);
            }
            assert_eq!(app.install(&runner, "emulator-5554").is_ok(), response.trim() == "OK");
            assert_eq!(&runner.calls.lock().unwrap()[7][..], ["-s", "emulator-5554", "emu", "geo", "fix", "-46.6", "-23.5"]);
        }
    }

    #[test]
    fn installs_without_replacement_and_checks_the_installed_code() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("Sample\nOK");
        runner.enqueue_ok("run-1\nOK");
        runner.enqueue_ok("");
        runner.enqueue_ok("Success\n");
        runner.enqueue_ok("versionCode=120 minSdk=26\nversionName=1.2");
        assert!(installer().install(&runner, "emulator-5554").is_err());
        assert_eq!(
            &runner.calls.lock().unwrap()[3][2..],
            ["install", "-R", "demo.apk"]
        );
    }
}
