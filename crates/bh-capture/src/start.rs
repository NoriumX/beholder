use bh_device::{CommandRunner, ProxyConfigurator};
use std::path::Path;
use std::sync::Arc;

pub const COMPANION_ATTEMPTS: u32 = 30;
pub const COMPANION_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);
pub const DEFAULT_BODY_CAP: usize = 256 * 1024;

pub enum DeviceSetup {
    Companion,
    Proxy,
}

pub fn load_ca(dir: &Path) -> Result<(bh_ca::Ca, String), String> {
    let ca = bh_ca::load_or_create(dir).map_err(|e| e.to_string())?;
    let filename = bh_ca::system_cert_filename(&ca.cert_pem).map_err(|e| e.to_string())?;
    Ok((ca, filename))
}

pub async fn install_ca(
    runner: Arc<dyn CommandRunner>,
    serial: &str,
    filename: String,
    cert_pem: String,
) -> Result<(), String> {
    let cert_serial = serial.to_string();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        bh_device::ensure_system_ca(runner.as_ref(), &cert_serial, &filename, &cert_pem)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(())
}

pub fn pick_port(port: Option<u16>) -> Result<u16, String> {
    match port {
        Some(p) => Ok(p),
        None => Ok(std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map_err(|e| e.to_string())?
            .port()),
    }
}

pub fn body_cap(body_cap: Option<usize>) -> usize {
    body_cap.unwrap_or(DEFAULT_BODY_CAP)
}

pub fn metro_bypass(port: u16, capture_metro: bool) -> bh_proxy::MetroBypass {
    bh_proxy::MetroBypass {
        port,
        enabled: !capture_metro,
    }
}

pub fn sync_emulator_clock(
    runner: &dyn CommandRunner,
    serial: &str,
    host_millis: i64,
) -> Option<String> {
    if !bh_device::is_emulator_serial(serial) {
        return None;
    }
    let skew = bh_device::clock_skew_secs(runner, serial, host_millis / 1000)?;
    if skew.abs() <= bh_device::CLOCK_TOLERANCE_SECS {
        return None;
    }
    bh_device::sync_clock(runner, serial, host_millis)
        .err()
        .map(|e| e.to_string())
}

pub fn set_up_device(
    runner: &dyn CommandRunner,
    dir: &Path,
    serial: &str,
    port: u16,
    metro_port: u16,
    package: Option<String>,
) -> Result<DeviceSetup, String> {
    if let Some(e) = sync_emulator_clock(runner, serial, bh_device::host_now_millis()) {
        eprintln!("emulator clock not synced for {serial}: {e}");
    }
    let device = bh_device::AdbDevice::new(runner, serial);
    let companion_package = match package {
        Some(package) if !bh_device::is_emulator_serial(serial) => {
            let version =
                bh_device::companion::installed_version(runner, serial).map_err(|e| e.to_string())?;
            bh_device::companion::use_companion(serial, version.as_deref(), Some(&package))
                .then_some(package)
        }
        _ => None,
    };
    if crate::companion_session::recorded(dir).contains(serial) {
        let _ = crate::companion_session::stop(runner, Some(dir), serial);
    }
    if !bh_device::is_emulator_serial(serial) {
        device.reverse(port).map_err(|e| e.to_string())?;
        let _ = device.reverse(metro_port);
    }
    if let Some(package) = companion_package {
        crate::proxy_restore::release_device(runner, Some(dir), serial, None);
        crate::companion_session::record(dir, serial)
            .map_err(|e| format!("cannot save the companion session: {e}"))?;
        if let Err(e) = bh_device::companion::start(
            runner,
            serial,
            &package,
            port,
            COMPANION_ATTEMPTS,
            COMPANION_INTERVAL,
        ) {
            let _ = crate::companion_session::stop(runner, Some(dir), serial);
            let _ = device.remove_reverse(port);
            return Err(e.to_string());
        }
        return Ok(DeviceSetup::Companion);
    }
    let current = device.current_proxy().map_err(|e| e.to_string())?;
    let previous = crate::proxy_restore::previous_to_save(
        current.as_deref(),
        crate::proxy_restore::lookup(dir, serial),
    );
    crate::proxy_restore::remember(dir, serial, previous)
        .map_err(|e| format!("cannot save the current device proxy: {e}"))?;
    device
        .set_proxy(crate::hosts::proxy_host(serial), port)
        .map_err(|e| e.to_string())?;
    Ok(DeviceSetup::Proxy)
}

pub fn set_up_device_or_release(
    runner: &dyn CommandRunner,
    dir: &Path,
    serial: &str,
    port: u16,
    metro_port: u16,
    package: Option<String>,
    was_active: bool,
    previous_port: Option<u16>,
) -> Result<DeviceSetup, String> {
    let result = set_up_device(runner, dir, serial, port, metro_port, package);
    if result.is_err() && was_active {
        let ports: Vec<u16> = previous_port
            .into_iter()
            .chain([port, metro_port])
            .collect();
        crate::proxy_restore::release_device_ports(runner, Some(dir), serial, &ports);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failing_start(was_active: bool) -> (bh_device::FakeRunner, std::path::PathBuf, Result<DeviceSetup, String>) {
        let dir = std::env::temp_dir().join(format!(
            "beholder-start-{}-{was_active}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        crate::proxy_restore::remember(&dir, "R5CT91", Some("corp:3128".into())).unwrap();
        let runner = bh_device::FakeRunner::new();
        runner.enqueue_fail("error: device offline");
        for _ in 0..4 {
            runner.enqueue_ok("");
        }
        let result =
            set_up_device_or_release(&runner, &dir, "R5CT91", 9000, 8081, None, was_active, Some(8080));
        (runner, dir, result)
    }

    #[test]
    fn a_failed_restart_on_the_active_phone_restores_the_proxy_and_tunnels() {
        let (runner, dir, result) = failing_start(true);
        assert!(result.is_err());
        let calls = runner.calls.lock().unwrap().clone();
        let joined: Vec<String> = calls.iter().map(|c| c.join(" ")).collect();
        assert!(joined.iter().any(|c| c.contains("http_proxy corp:3128")), "{joined:?}");
        for port in ["8080", "9000", "8081"] {
            assert!(
                joined.iter().any(|c| c.ends_with(&format!("reverse --remove tcp:{port}"))),
                "{port} {joined:?}"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_first_start_leaves_the_device_untouched() {
        let (runner, dir, result) = failing_start(false);
        assert!(result.is_err());
        assert_eq!(runner.calls.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_explicit_port_is_kept() {
        assert_eq!(pick_port(Some(8123)).unwrap(), 8123);
    }

    #[test]
    fn a_missing_port_picks_a_free_one() {
        assert_ne!(pick_port(None).unwrap(), 0);
    }

    #[test]
    fn body_cap_defaults_to_256_kib() {
        assert_eq!(body_cap(None), 256 * 1024);
        assert_eq!(body_cap(Some(10)), 10);
    }

    #[test]
    fn metro_is_bypassed_unless_it_is_captured() {
        assert!(metro_bypass(8081, false).enabled);
        assert!(!metro_bypass(8081, true).enabled);
        assert_eq!(metro_bypass(8081, true).port, 8081);
    }

    fn joined(runner: &bh_device::FakeRunner) -> Vec<String> {
        runner.calls.lock().unwrap().iter().map(|c| c.join(" ")).collect()
    }

    #[test]
    fn a_skewed_emulator_clock_is_synced_before_anything_else() {
        let runner = bh_device::FakeRunner::new();
        runner.enqueue_ok("1000000\n");
        runner.enqueue_ok("");
        runner.enqueue_ok("");
        let warning = sync_emulator_clock(&runner, "emulator-5554", 1_100_000_000);
        assert_eq!(warning, None);
        assert_eq!(
            joined(&runner),
            vec![
                "-s emulator-5554 shell date +%s",
                "-s emulator-5554 shell settings put global auto_time 1",
                "-s emulator-5554 shell cmd alarm set-time 1100000000",
            ]
        );
    }

    #[test]
    fn a_matching_emulator_clock_only_reads_the_time() {
        let runner = bh_device::FakeRunner::new();
        runner.enqueue_ok("1099999990\n");
        assert_eq!(sync_emulator_clock(&runner, "emulator-5554", 1_100_000_000_000), None);
        assert_eq!(joined(&runner), vec!["-s emulator-5554 shell date +%s"]);
    }

    #[test]
    fn a_failed_sync_is_returned_as_a_warning_with_the_raw_output() {
        let runner = bh_device::FakeRunner::new();
        runner.enqueue_ok("1000\n");
        runner.enqueue_fail("Error: denied");
        let warning = sync_emulator_clock(&runner, "emulator-5554", 1_100_000_000_000).unwrap();
        assert!(warning.contains("Error: denied"), "{warning}");
    }

    #[test]
    fn a_physical_phone_clock_is_never_touched() {
        let runner = bh_device::FakeRunner::new();
        assert_eq!(sync_emulator_clock(&runner, "R5CT91", 1_100_000_000_000), None);
        assert!(joined(&runner).is_empty());
    }

    #[test]
    fn an_unreadable_emulator_clock_changes_nothing() {
        let runner = bh_device::FakeRunner::new();
        runner.enqueue_fail("error: closed");
        assert_eq!(sync_emulator_clock(&runner, "emulator-5554", 1_100_000_000_000), None);
        assert_eq!(joined(&runner).len(), 1);
    }
}
