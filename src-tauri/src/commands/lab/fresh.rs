use bh_agent::lab_catalog::FreshInstall;
use bh_device::{find_aapt, AdbScanner, CommandRunner, DeviceScanner, RealSdkRunner};
use std::time::{Duration, Instant};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub(super) struct Install {
    spec: FreshInstall,
    package: String,
    version: String,
    path: PathBuf,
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

fn verify_device(runner: &dyn CommandRunner, serial: &str, avd: &str) -> Result<(), String> {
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
    Ok(())
}

const NETWORK_STATUS: &str = r#"dumpsys connectivity | awk '/Active default network:/ {id=$NF} /NetworkAgentInfo/ && id && index($0,"network{"id"}") {print id, /[& ]VALIDATED[& ]/}'"#;
const LOCAL_PROBES: &str = r#"dumpsys network_stack | awk '/^[0-9]+ - / {id=$1} $3 ~ /^PROBE_HTTPS?$/ && $4 ~ /^http:\/\/10[.]0[.]2[.]2:[0-9]+\/[a-zA-Z0-9_.\/-]*generate_204$/ && $6 ~ /^ret=[0-9]+$/ {print id, $3, $4, $6}' | head -2"#;

fn validated(status: &str, probes: &str, url: &str) -> bool {
    let Some(network) = status.trim().strip_suffix(" 1") else { return false };
    ["PROBE_HTTP", "PROBE_HTTPS"].iter().all(|kind| {
        let expected = format!("{network} {kind} {url} ret=204");
        probes.lines().any(|line| line == expected)
    })
}

impl Install {
    pub(super) fn simulate_connectivity(
        &self,
        runner: &dyn CommandRunner,
        serial: &str,
        port: u16,
        url: &str,
        stopped: impl Fn() -> bool,
    ) -> Result<(), String> {
        verify_device(runner, serial, &self.spec.avd)?;
        let check_proxy = || {
            let value = adb(runner, serial, &["shell", "settings", "get", "global", "http_proxy"])?;
            if value.trim() != format!("10.0.2.2:{port}") {
                return Err(format!("Expected Beholder capture. adb -s {serial} shell settings get global http_proxy: {value}"));
            }
            Ok(())
        };
        check_proxy()?;
        if stopped() {
            return Err("stopped".into());
        }
        for key in ["captive_portal_http_url", "captive_portal_https_url"] {
            adb(runner, serial, &["shell", "settings", "put", "global", key, url])?;
        }
        adb(runner, serial, &["shell", "svc data disable && sleep 5 && svc data enable"])?;
        let start = Instant::now();
        loop {
            if stopped() {
                return Err("stopped".into());
            }
            let status = adb(runner, serial, &["shell", NETWORK_STATUS])?;
            let probes = adb(runner, serial, &["shell", LOCAL_PROBES])?;
            if validated(&status, &probes, url) {
                return check_proxy();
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
            package: package.into(),
            version: version.into(),
            path,
        })
    }

    pub(super) fn install(&self, runner: &dyn CommandRunner, serial: &str) -> Result<(), String> {
        verify_device(runner, serial, &self.spec.avd)?;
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
        for permission in &self.spec.grant {
            adb(runner, serial, &["shell", "pm", "grant", &self.package, permission])?;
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

    pub(super) fn with_device<T>(
        &self,
        app: &tauri::AppHandle,
        runner: &dyn CommandRunner,
        stopped: impl Fn() -> bool,
        run: impl FnOnce(&str) -> Result<T, String>,
    ) -> Result<T, String> {
        let devices = AdbScanner::new(runner).list().map_err(|e| e.to_string())?;
        let avd = &self.spec.avd;
        for device in devices.iter().filter(|d| d.is_emulator) {
            if adb(runner, &device.serial, &["emu", "avd", "name"])?
                .lines()
                .next()
                == Some(avd)
            {
                return Err(format!(
                    "Close {avd} before a fresh run. Its current session was left untouched."
                ));
            }
        }
        let port = (5554..=5584)
            .step_by(2)
            .find(|p| {
                !devices.iter().any(|d| d.serial == format!("emulator-{p}"))
                    && TcpListener::bind(("127.0.0.1", *p)).is_ok()
                    && TcpListener::bind(("127.0.0.1", *p + 1)).is_ok()
            })
            .ok_or("No free emulator port")?;
        let sdk = RealSdkRunner::discover().map_err(|e| e.to_string())?;
        let serial = format!("emulator-{port}");
        let gpu = crate::commands::devices::emulator_gpu(app)?;
        let mut child = bh_device::avd::launch_temporary_emulator(&sdk, avd, port, gpu)
            .map_err(|e| e.to_string())?;
        let mut owned = false;
        let result = (|| {
            let start = Instant::now();
            loop {
                if stopped() {
                    return Err("stopped".into());
                }
                if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                    return Err(format!("Beholder could not start {avd} on {serial} ({status})"));
                }
                if bh_device::AdbDevice::new(runner, &serial).boot_completed().unwrap_or(false) {
                    verify_device(runner, &serial, avd)?;
                    owned = true;
                    return run(&serial);
                }
                if start.elapsed() >= Duration::from_secs(240) {
                    return Err(format!("{avd} did not finish booting within 4 minutes"));
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        })();
        let close = if owned && matches!(child.try_wait(), Ok(None)) {
            verify_device(runner, &serial, avd)
                .and_then(|_| adb(runner, &serial, &["emu", "kill"]))
                .map(|_| ())
        } else {
            Ok(())
        };
        if !owned || close.is_err() {
            let _ = child.kill();
        }
        std::thread::spawn(move || { let _ = child.wait(); });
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

    fn installer() -> Install {
        Install {
            spec: FreshInstall {
                avd: "Sample".into(),
                apk: "demo.apk".into(),
                version_code: 12,
                grant: vec![],
                required_packages: vec![],
                location: None,
            },
            package: "com.example.demo".into(),
            version: "1.2".into(),
            path: "demo.apk".into(),
        }
    }

    #[test]
    fn local_probes_require_both_responses_and_the_active_network() {
        let url = "http://10.0.2.2:7000/shop/.well-known/beholder-lab/generate_204";
        let one = format!("101 PROBE_HTTPS {url} ret=204");
        let both = format!("{one}\n101 PROBE_HTTP {url} ret=204");
        assert!(validated("101 1\n", &both, url));
        assert!(!validated("101 0", &both, url));
        assert!(!validated("101 1", &one, url));
        assert!(!validated("101 1", &both.replacen("204\n", "403\n", 1), url));
        assert!(!validated("102 1", &both, url));
        assert!(!validated("101 1", &both.replacen("101 ", "102 ", 1), url));
        assert!(!validated("101 1", &both, "http://10.0.2.2:7001"));
        let runner = FakeRunner::new();
        for reply in ["Sample\nOK", "10.0.2.2:9000", "", "", "", "101 1", &both, "10.0.2.2:9000"] {
            runner.enqueue_ok(reply);
        }
        installer().simulate_connectivity(&runner, "emulator-5554", 9000, url, || false).unwrap();
        let calls = runner.calls.lock().unwrap();
        for (index, key) in [(2, "captive_portal_http_url"), (3, "captive_portal_https_url")] {
            assert_eq!(calls[index][..], ["-s", "emulator-5554", "shell", "settings", "put", "global", key, url]);
        }
    }

    #[test]
    fn a_mismatched_proxy_stops_before_changing_connectivity() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("Sample\nOK");
        runner.enqueue_ok("10.0.2.2:9001");
        let err = installer().simulate_connectivity(&runner, "emulator-5554", 9000, "unused", || false).unwrap_err();
        assert!(err.contains("10.0.2.2:9001"));
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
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
        runner.enqueue_ok("package:com.example.demo");
        assert!(app.install(&runner, "emulator-5554").is_err());
        assert_eq!(runner.calls.lock().unwrap().len(), 3);
    }

    #[test]
    fn requires_exact_enabled_packages_before_installing() {
        let mut app = installer();
        app.spec.required_packages.push("com.example.maps".into());
        let runner = FakeRunner::new();
        runner.enqueue_ok("Sample\nOK");
        runner.enqueue_ok("package:com.example.maps.extra\n");
        let err = app.install(&runner, "emulator-5554").unwrap_err();
        assert!(err.contains("needs com.example.maps enabled"));
        assert!(err.contains("package:com.example.maps.extra"));
        assert_eq!(runner.calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn sets_a_location_on_the_temporary_emulator_in_longitude_first_order() {
        let mut app = installer();
        app.spec.required_packages.push("com.example.maps".into());
        app.spec.location = Some(bh_agent::lab_catalog::Location { latitude: -23.5, longitude: -46.6 });
        for response in ["OK\r\n", "KO: missing GPS"] {
            let runner = FakeRunner::new();
            for output in ["Sample\nOK", "package:com.example.maps", "", "Success", "versionCode=12\nversionName=1.2", response] {
                runner.enqueue_ok(output);
            }
            assert_eq!(app.install(&runner, "emulator-5554").is_ok(), response.trim() == "OK");
            assert_eq!(&runner.calls.lock().unwrap()[5][..], ["-s", "emulator-5554", "emu", "geo", "fix", "-46.6", "-23.5"]);
        }
    }

    #[test]
    fn installs_without_replacement_and_checks_the_installed_code() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("Sample\nOK");
        runner.enqueue_ok("");
        runner.enqueue_ok("Success\n");
        runner.enqueue_ok("versionCode=120 minSdk=26\nversionName=1.2");
        assert!(installer().install(&runner, "emulator-5554").is_err());
        assert_eq!(
            &runner.calls.lock().unwrap()[2][2..],
            ["install", "-R", "demo.apk"]
        );
    }
}
