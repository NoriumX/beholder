use crate::runner::{CommandRunner, DeviceError, Output};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixId {
    ClearProxy,
    DisableAirplane,
    ClearPrivateDns,
    SyncClock,
    Reboot,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DoctorCheck {
    pub id: String,
    pub title: String,
    pub status: CheckStatus,
    pub detail: String,
    pub fix: Option<FixId>,
}

fn sh(runner: &dyn CommandRunner, serial: &str, cmd: &str) -> Output {
    runner.run(&["-s", serial, "shell", cmd]).unwrap_or(Output {
        stdout: String::new(),
        stderr: String::new(),
        success: false,
    })
}

fn getprop(runner: &dyn CommandRunner, serial: &str, prop: &str) -> String {
    sh(runner, serial, &format!("getprop {prop}"))
        .stdout
        .trim()
        .to_string()
}

fn probe_trust_warning(runner: &dyn CommandRunner, serial: &str) -> Option<String> {
    let networks = sh(runner, serial, "dumpsys connectivity | grep 'NetworkAgentInfo{'");
    if !networks.success || !networks.stdout.lines().any(|line| line.contains("PARTIAL_CONNECTIVITY")) {
        return None;
    }
    let probes = sh(runner, serial, "dumpsys network_stack | grep PROBE_HTTPS");
    if !probes.success {
        return None;
    }
    let latest = probes.stdout.lines().filter(|line| line.contains("PROBE_HTTPS"))
        .max_by_key(|line| line.split_whitespace().next())?;
    let error = "Trust anchor for certification path not found";
    latest.contains(error).then(|| format!(
        "The CA is installed, but Android reports partial connectivity. Latest HTTPS probe: {error}. Check network validation before signing in."
    ))
}

pub fn parse_proxy_value(raw: &str) -> Option<(String, u16)> {
    let v = raw.trim();
    if v.is_empty() || v == "null" || v == ":0" {
        return None;
    }
    let (host, port) = v.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    Some((host.to_string(), port))
}

fn tunnel_check(
    runner: &dyn CommandRunner,
    serial: &str,
    active_proxy_port: Option<u16>,
) -> DoctorCheck {
    let (status, detail) = match active_proxy_port {
        None => (CheckStatus::Ok, "adb reverse is created when capture starts".to_string()),
        Some(port) => match crate::AdbDevice::new(runner, serial).has_reverse(port) {
            Ok(true) => (CheckStatus::Ok, format!("adb reverse tcp:{port} is active")),
            Ok(false) => (CheckStatus::Fail, format!("adb reverse tcp:{port} is missing")),
            Err(e) => (CheckStatus::Fail, e.to_string()),
        },
    };
    DoctorCheck {
        id: "tunnel".into(),
        title: "Tunnel to your Mac".into(),
        status,
        detail,
        fix: None,
    }
}

pub const CLOCK_TOLERANCE_SECS: i64 = 60;

pub fn host_now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn device_epoch(runner: &dyn CommandRunner, serial: &str) -> Option<i64> {
    let out = sh(runner, serial, "date +%s");
    if !out.success {
        return None;
    }
    out.stdout.trim().parse().ok()
}

pub fn clock_skew_secs(runner: &dyn CommandRunner, serial: &str, host_epoch_secs: i64) -> Option<i64> {
    device_epoch(runner, serial).map(|device| device - host_epoch_secs)
}

pub fn describe_clock_skew(skew_secs: i64) -> String {
    let direction = if skew_secs < 0 { "behind" } else { "ahead of" };
    let abs = skew_secs.unsigned_abs();
    let (hours, minutes) = (abs / 3600, abs % 3600 / 60);
    let span = match (hours, minutes) {
        (0, 0) => format!("{abs} s"),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    };
    format!("{span} {direction} this computer")
}

fn clock_check(runner: &dyn CommandRunner, serial: &str, host_epoch_secs: i64) -> DoctorCheck {
    let (status, detail, fix) = match clock_skew_secs(runner, serial, host_epoch_secs) {
        None => (
            CheckStatus::Warn,
            "Cannot read the device clock".to_string(),
            None,
        ),
        Some(skew) if skew.abs() <= CLOCK_TOLERANCE_SECS => (
            CheckStatus::Ok,
            "Device clock matches this computer".to_string(),
            None,
        ),
        Some(skew) => (
            CheckStatus::Fail,
            format!(
                "Device clock is {}; HTTPS certificates will be rejected",
                describe_clock_skew(skew)
            ),
            Some(FixId::SyncClock),
        ),
    };
    DoctorCheck {
        id: "clock".into(),
        title: "Device clock".into(),
        status,
        detail,
        fix,
    }
}

pub fn sync_clock(
    runner: &dyn CommandRunner,
    serial: &str,
    host_millis: i64,
) -> Result<(), DeviceError> {
    let alarm = format!("cmd alarm set-time {host_millis}");
    for cmd in ["settings put global auto_time 1", alarm.as_str()] {
        let out = runner.run(&["-s", serial, "shell", cmd])?;
        if !out.success {
            return Err(DeviceError::Other(format!(
                "clock sync failed ({cmd}): {} {}",
                out.stdout.trim(),
                out.stderr.trim()
            )));
        }
    }
    Ok(())
}

pub fn run_checks(
    runner: &dyn CommandRunner,
    serial: &str,
    ca_installed: Option<bool>,
    port_alive: &dyn Fn(u16) -> bool,
    active_proxy_port: Option<u16>,
) -> Vec<DoctorCheck> {
    run_checks_at(
        runner,
        serial,
        ca_installed,
        port_alive,
        active_proxy_port,
        host_now_millis() / 1000,
    )
}

pub fn run_checks_at(
    runner: &dyn CommandRunner,
    serial: &str,
    ca_installed: Option<bool>,
    port_alive: &dyn Fn(u16) -> bool,
    active_proxy_port: Option<u16>,
    host_epoch_secs: i64,
) -> Vec<DoctorCheck> {
    let mut checks = Vec::new();
    let is_emulator = crate::is_emulator_serial(serial);
    let target = if is_emulator { "Emulator" } else { "Device" };

    let boot = getprop(runner, serial, "sys.boot_completed");
    checks.push(DoctorCheck {
        id: "boot".into(),
        title: "Boot completed".into(),
        status: if boot == "1" {
            CheckStatus::Ok
        } else {
            CheckStatus::Fail
        },
        detail: if boot == "1" {
            "Android is fully booted".into()
        } else {
            format!("{target} is still booting — wait and re-run")
        },
        fix: None,
    });

    let id_out = sh(runner, serial, "id").stdout;
    let is_root = id_out.contains("uid=0");
    let root_status = if is_emulator {
        let build_type = getprop(runner, serial, "ro.build.type");
        let debuggable = getprop(runner, serial, "ro.debuggable") == "1";
        if is_root {
            (CheckStatus::Ok, "adbd is running as root".to_string())
        } else if debuggable && build_type != "user" {
            (
                CheckStatus::Ok,
                format!("Image is {build_type} — adbd will root on capture start"),
            )
        } else {
            (
                CheckStatus::Fail,
                "Image refuses root (user build) — recreate this AVD with a google_apis image"
                    .to_string(),
            )
        }
    } else if is_root {
        (CheckStatus::Ok, "adbd is running as root".to_string())
    } else if sh(runner, serial, "command -v su").success {
        (
            CheckStatus::Ok,
            "su is available — Beholder can install a system certificate".to_string(),
        )
    } else {
        (
            CheckStatus::Warn,
            "no root: HTTPS is limited to apps that trust user certificates".to_string(),
        )
    };
    checks.push(DoctorCheck {
        id: "root".into(),
        title: "Root access".into(),
        status: root_status.0,
        detail: root_status.1,
        fix: None,
    });

    let airplane_raw = sh(runner, serial, "settings get global airplane_mode_on")
        .stdout
        .trim()
        .to_string();
    checks.push(DoctorCheck {
        id: "airplane".into(),
        title: "Radio on".into(),
        status: if airplane_raw == "1" {
            CheckStatus::Fail
        } else {
            CheckStatus::Ok
        },
        detail: if airplane_raw == "1" {
            "Airplane mode is ON — no connectivity until disabled".into()
        } else {
            "Airplane mode off".into()
        },
        fix: if airplane_raw == "1" {
            Some(FixId::DisableAirplane)
        } else {
            None
        },
    });

    let ip_ok = sh(runner, serial, "ping -c 1 -W 3 8.8.8.8").success;
    checks.push(DoctorCheck {
        id: "internet_ip".into(),
        title: "Internet (raw IP)".into(),
        status: if ip_ok {
            CheckStatus::Ok
        } else {
            CheckStatus::Fail
        },
        detail: if ip_ok {
            format!("{target} reaches 8.8.8.8")
        } else {
            if is_emulator {
                "No raw IP connectivity — check your Mac's network or the AVD network settings".into()
            } else {
                "No raw IP connectivity — check the phone network".into()
            }
        },
        fix: None,
    });

    let dns_ok = sh(runner, serial, "ping -c 1 -W 3 google.com").success;
    checks.push(DoctorCheck {
        id: "internet_dns".into(),
        title: "DNS resolution".into(),
        status: if dns_ok {
            CheckStatus::Ok
        } else if ip_ok {
            CheckStatus::Warn
        } else {
            CheckStatus::Fail
        },
        detail: if dns_ok {
            "DNS resolves google.com".into()
        } else if ip_ok {
            "IP works but DNS fails — often private DNS or a stale proxy".into()
        } else {
            "Cannot test DNS without IP connectivity".into()
        },
        fix: None,
    });

    if is_emulator {
        let host_ok = sh(runner, serial, "ping -c 1 -W 2 10.0.2.2").success;
        checks.push(DoctorCheck {
            id: "host".into(),
            title: "Host reachable (10.0.2.2)".into(),
            status: if host_ok {
                CheckStatus::Ok
            } else {
                CheckStatus::Fail
            },
            detail: if host_ok {
                "Emulator reaches your Mac — Beholder proxy endpoint is reachable".into()
            } else {
                "Emulator cannot reach your Mac (10.0.2.2)".into()
            },
            fix: None,
        });
    } else {
        checks.push(tunnel_check(runner, serial, active_proxy_port));
    }

    let device = crate::AdbDevice::new(runner, serial);
    let parsed = crate::ProxyConfigurator::current_proxy(&device)
        .ok()
        .flatten()
        .and_then(|proxy| parse_proxy_value(&proxy));
    let (status, detail, fix) = match (&parsed, active_proxy_port) {
        (None, _) => (CheckStatus::Ok, "No proxy set".to_string(), None),
        (Some((host, port)), Some(own)) if *port == own => (
            CheckStatus::Ok,
            format!("Beholder proxy active ({}:{})", host, port),
            None,
        ),
        (Some((host, port)), _) => {
            let own_host = if is_emulator { "10.0.2.2" } else { "127.0.0.1" };
            if host == own_host && !port_alive(*port) {
                (
                    CheckStatus::Fail,
                    format!(
                        "Proxy {}:{} points to a dead port on your Mac — this kills all {} internet. Likely a leftover session.",
                        host, port, target.to_lowercase()
                    ),
                    Some(FixId::ClearProxy),
                )
            } else {
                (
                    CheckStatus::Warn,
                    format!(
                        "Proxy {}:{} set by another tool — Beholder cannot capture through it",
                        host, port
                    ),
                    Some(FixId::ClearProxy),
                )
            }
        }
    };
    checks.push(DoctorCheck {
        id: "proxy".into(),
        title: "HTTP proxy".into(),
        status,
        detail,
        fix,
    });

    let private_dns = sh(runner, serial, "settings get global private_dns_mode")
        .stdout
        .trim()
        .to_string();
    let pdns_off = private_dns == "off" || private_dns == "null" || private_dns.is_empty();
    checks.push(DoctorCheck {
        id: "private_dns".into(),
        title: "Private DNS".into(),
        status: if pdns_off {
            CheckStatus::Ok
        } else {
            CheckStatus::Warn
        },
        detail: if pdns_off {
            "Off".into()
        } else {
            format!("Private DNS is '{private_dns}' — encrypted DNS can hide traffic from Beholder")
        },
        fix: if pdns_off {
            None
        } else {
            Some(FixId::ClearPrivateDns)
        },
    });

    let clock = clock_check(runner, serial, host_epoch_secs);
    if let Some(installed) = ca_installed {
        let captured = parsed.as_ref().is_some_and(|(host, port)| {
            host == "10.0.2.2" && Some(*port) == active_proxy_port
        });
        let warning = if installed && is_emulator && captured {
            probe_trust_warning(runner, serial)
        } else {
            None
        };
        checks.push(DoctorCheck {
            id: "ca".into(),
            title: "Beholder CA".into(),
            status: if installed && warning.is_none() { CheckStatus::Ok } else { CheckStatus::Warn },
            detail: if let Some(detail) = warning {
                detail
            } else if installed {
                "CA trusted by the system store".into()
            } else {
                "CA not installed — HTTPS bodies won't be visible (reinstalled on next capture start)".into()
            },
            fix: None,
        });
    }

    checks.push(clock);

    checks
}

pub fn apply_basic_fix(
    runner: &dyn CommandRunner,
    serial: &str,
    fix: FixId,
) -> Result<(), DeviceError> {
    let cmd = match fix {
        FixId::ClearProxy => {
            let device = crate::AdbDevice::new(runner, serial);
            return crate::ProxyConfigurator::clear_proxy(&device);
        }
        FixId::DisableAirplane => "cmd connectivity airplane-mode disable",
        FixId::ClearPrivateDns => "settings put global private_dns_mode off",
        FixId::SyncClock => return sync_clock(runner, serial, host_now_millis()),
        FixId::Reboot => "reboot",
    };
    let out = runner.run(&["-s", serial, "shell", cmd])?;
    if !out.success {
        if fix == FixId::DisableAirplane {
            runner.run(&[
                "-s",
                serial,
                "shell",
                "settings put global airplane_mode_on 0",
            ])?;
            runner.run(&[
                "-s",
                serial,
                "shell",
                "am broadcast -a android.intent.action.AIRPLANE_MODE --ez state false",
            ])?;
            return Ok(());
        }
        return Err(DeviceError::Other(format!(
            "fix {:?} failed: {}",
            fix,
            out.stderr.trim()
        )));
    }
    Ok(())
}
