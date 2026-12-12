use bh_device::{apply_basic_fix, run_checks, run_checks_at, sync_clock, CheckStatus, FixId};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

struct ScriptedRunner {
    outputs: Mutex<VecDeque<bh_device::Output>>,
}

impl ScriptedRunner {
    fn push(&self, stdout: &str, success: bool) {
        self.outputs.lock().unwrap().push_back(bh_device::Output {
            stdout: stdout.into(),
            stderr: String::new(),
            success,
        });
    }
}

impl bh_device::CommandRunner for ScriptedRunner {
    fn run(&self, _args: &[&str]) -> Result<bh_device::Output, bh_device::DeviceError> {
        Ok(self
            .outputs
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(bh_device::Output {
                stdout: String::new(),
                stderr: String::new(),
                success: false,
            }))
    }
}

#[test]
fn detects_dead_proxy_and_offers_fix() {
    let runner = Arc::new(ScriptedRunner {
        outputs: Mutex::new(VecDeque::new()),
    });
    runner.push("1\n", true);
    runner.push("uid=0(root)\n", true);
    runner.push("userdebug\n", true);
    runner.push("1\n", true);
    runner.push("0\n", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("10.0.2.2:59999\n", true);
    runner.push("off\n", true);

    let always_dead = |_: u16| false;
    let checks = run_checks(runner.as_ref(), "emulator-5554", None, &always_dead, None);
    let proxy = checks.iter().find(|c| c.id == "proxy").unwrap();
    assert_eq!(proxy.status, CheckStatus::Fail);
    assert!(proxy.detail.contains("dead port"));
    assert_eq!(proxy.fix, Some(FixId::ClearProxy));
}

#[test]
fn installed_ca_does_not_hide_partial_android_connectivity() {
    for (network, last_probe, warn) in [
        ("PARTIAL_CONNECTIVITY", "PROBE_HTTPS https://example.invalid/ Trust anchor for certification path not found.", true),
        ("VALIDATED", "PROBE_HTTPS https://example.invalid/ Trust anchor for certification path not found.", false),
        ("PARTIAL_CONNECTIVITY", "PROBE_HTTPS https://example.invalid/ ret=204", false),
        ("PARTIAL_CONNECTIVITY", "2026-01-01T11:02 PROBE_HTTPS ret=204\n2026-01-01T11:01 PROBE_HTTPS Trust anchor for certification path not found.", false),
        ("PARTIAL_CONNECTIVITY", "2026-01-01T11:02 PROBE_HTTPS Trust anchor for certification path not found.\n2026-01-01T11:01 PROBE_HTTPS ret=204", true),
    ] {
        let runner = ScriptedRunner { outputs: Mutex::new(VecDeque::new()) };
        for output in ["1", "uid=0(root)", "userdebug", "1", "0", "", "", "", "10.0.2.2:43127", "off", "1000000"] {
            runner.push(output, true);
        }
        runner.push(&format!("NetworkAgentInfo{{network{{101}} CONNECTED INTERNET&{network}}}"), true);
        runner.push(last_probe, true);
        let checks = run_checks_at(&runner, "emulator-5554", Some(true), &|_| true, Some(43127), 1_000_000);
        let ca = checks.iter().find(|c| c.id == "ca").unwrap();
        assert_eq!(ca.status == CheckStatus::Warn, warn);
        if warn {
            assert!(ca.detail.contains("Trust anchor for certification path not found"));
            assert!(!ca.detail.contains("example.invalid"));
            assert_eq!(ca.fix, None);
        }
    }
}

#[test]
fn healthy_emulator_all_ok() {
    let runner = Arc::new(ScriptedRunner {
        outputs: Mutex::new(VecDeque::new()),
    });
    runner.push("1\n", true);
    runner.push("uid=0(root)\n", true);
    runner.push("userdebug\n", true);
    runner.push("1\n", true);
    runner.push("0\n", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("null\n", true);
    runner.push("off\n", true);

    runner.push("1000030\n", true);

    let always_alive = |_: u16| true;
    let checks = run_checks_at(
        runner.as_ref(),
        "emulator-5554",
        Some(true),
        &always_alive,
        None,
        1_000_000,
    );
    assert!(
        checks.iter().all(|c| c.status == CheckStatus::Ok),
        "{:?}",
        checks
    );
    assert_eq!(checks.len(), 10);
    let clock = checks.iter().find(|c| c.id == "clock").unwrap();
    assert_eq!(clock.title, "Device clock");
    assert_eq!(clock.detail, "Device clock matches this computer");
    assert_eq!(clock.fix, None);
}

#[test]
fn own_active_proxy_is_ok() {
    let runner = Arc::new(ScriptedRunner {
        outputs: Mutex::new(VecDeque::new()),
    });
    runner.push("1\n", true);
    runner.push("uid=0(root)\n", true);
    runner.push("userdebug\n", true);
    runner.push("1\n", true);
    runner.push("0\n", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("10.0.2.2:43127\n", true);
    runner.push("off\n", true);

    let always_alive = |_: u16| true;
    let checks = run_checks(
        runner.as_ref(),
        "emulator-5554",
        None,
        &always_alive,
        Some(43127),
    );
    let proxy = checks.iter().find(|c| c.id == "proxy").unwrap();
    assert_eq!(proxy.status, CheckStatus::Ok);
    assert!(proxy.detail.contains("Beholder proxy active"));
}

#[test]
fn dns_warn_with_ip_ok() {
    let runner = Arc::new(ScriptedRunner {
        outputs: Mutex::new(VecDeque::new()),
    });
    runner.push("1\n", true);
    runner.push("uid=2000(shell)\n", true);
    runner.push("userdebug\n", true);
    runner.push("1\n", true);
    runner.push("0\n", true);
    runner.push("", true);
    runner.push("", false);
    runner.push("", true);
    runner.push("null\n", true);
    runner.push("hostname\n", true);

    let always_alive = |_: u16| true;
    let checks = run_checks(runner.as_ref(), "emulator-5554", None, &always_alive, None);
    let dns = checks.iter().find(|c| c.id == "internet_dns").unwrap();
    assert_eq!(dns.status, CheckStatus::Warn);
    let pdns = checks.iter().find(|c| c.id == "private_dns").unwrap();
    assert_eq!(pdns.fix, Some(FixId::ClearPrivateDns));
}

#[test]
fn user_build_fails_root_check() {
    let runner = Arc::new(ScriptedRunner {
        outputs: Mutex::new(VecDeque::new()),
    });
    runner.push("1\n", true);
    runner.push("uid=2000(shell)\n", true);
    runner.push("user\n", true);
    runner.push("0\n", true);
    runner.push("0\n", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("null\n", true);
    runner.push("off\n", true);

    let always_alive = |_: u16| true;
    let checks = run_checks(runner.as_ref(), "emulator-5554", None, &always_alive, None);
    let root = checks.iter().find(|c| c.id == "root").unwrap();
    assert_eq!(root.status, CheckStatus::Fail);
    assert!(root.detail.contains("refuses root"));
}

#[test]
fn shell_user_on_debuggable_image_is_ok() {
    let runner = Arc::new(ScriptedRunner {
        outputs: Mutex::new(VecDeque::new()),
    });
    runner.push("1\n", true);
    runner.push("uid=2000(shell)\n", true);
    runner.push("userdebug\n", true);
    runner.push("1\n", true);
    runner.push("0\n", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("", true);
    runner.push("null\n", true);
    runner.push("off\n", true);

    let always_alive = |_: u16| true;
    let checks = run_checks(runner.as_ref(), "emulator-5554", None, &always_alive, None);
    let root = checks.iter().find(|c| c.id == "root").unwrap();
    assert_eq!(root.status, CheckStatus::Ok);
    assert!(root.detail.contains("will root on capture"));
}

#[test]
fn clear_proxy_fix_neutralizes_legacy_and_deletes_granular_keys() {
    let runner = bh_device::FakeRunner::new();
    runner.enqueue_ok("");
    runner.enqueue_ok("");
    runner.enqueue_ok("");
    runner.enqueue_ok("");
    apply_basic_fix(&runner, "emulator-5554", FixId::ClearProxy).unwrap();
    let calls = runner.calls.lock().unwrap();
    let joined: Vec<String> = calls.iter().map(|c| c.join(" ")).collect();
    assert_eq!(
        joined[0],
        "-s emulator-5554 shell settings put global http_proxy :0"
    );
    assert!(joined.contains(&"-s emulator-5554 shell settings delete global global_http_proxy_host".to_string()));
    assert!(joined.contains(&"-s emulator-5554 shell settings delete global global_http_proxy_port".to_string()));
    assert!(joined.contains(&"-s emulator-5554 shell settings delete global global_http_proxy_exclusion_list".to_string()));
}

fn phone_runner(root_lines: &[&str], tail: &[(&str, bool)]) -> ScriptedRunner {
    let runner = ScriptedRunner {
        outputs: Mutex::new(VecDeque::new()),
    };
    runner.push("1\n", true);
    for line in root_lines {
        runner.push(line, !line.is_empty());
    }
    for (stdout, success) in tail {
        runner.push(stdout, *success);
    }
    runner
}

#[test]
fn phone_without_root_warns_and_skips_the_emulator_host_ping() {
    let runner = phone_runner(
        &["uid=2000(shell)\n", ""],
        &[("0\n", true), ("", true), ("", true), ("null\n", true), ("off\n", true)],
    );
    let checks = run_checks(&runner, "R5CT91", None, &|_| true, None);
    let root = checks.iter().find(|c| c.id == "root").unwrap();
    assert_eq!(root.status, CheckStatus::Warn);
    assert!(root.detail.contains("user certificates"));
    assert!(checks.iter().all(|c| c.id != "host"));
    let tunnel = checks.iter().find(|c| c.id == "tunnel").unwrap();
    assert_eq!(tunnel.status, CheckStatus::Ok);
    assert!(tunnel.detail.contains("created when capture starts"));
    assert!(checks.iter().all(|c| !c.detail.contains("Emulator")), "{checks:?}");
}

#[test]
fn phone_with_su_passes_the_root_check() {
    let runner = phone_runner(&["uid=2000(shell)\n", "/system/bin/su\n"], &[]);
    let checks = run_checks(&runner, "R5CT91", None, &|_| true, None);
    let root = checks.iter().find(|c| c.id == "root").unwrap();
    assert_eq!(root.status, CheckStatus::Ok);
    assert!(root.detail.contains("su"));
}

#[test]
fn phone_with_missing_tunnel_fails_while_capturing() {
    let runner = phone_runner(
        &["uid=2000(shell)\n", ""],
        &[
            ("0\n", true),
            ("", true),
            ("", true),
            ("", true),
            ("127.0.0.1:43127\n", true),
            ("off\n", true),
        ],
    );
    let checks = run_checks(&runner, "R5CT91", None, &|_| true, Some(43127));
    let tunnel = checks.iter().find(|c| c.id == "tunnel").unwrap();
    assert_eq!(tunnel.status, CheckStatus::Fail);
}

#[test]
fn phone_dead_loopback_proxy_offers_fix() {
    let runner = phone_runner(
        &["uid=2000(shell)\n", ""],
        &[("0\n", true), ("", true), ("", true), ("127.0.0.1:59999\n", true), ("off\n", true)],
    );
    let checks = run_checks(&runner, "R5CT91", None, &|_| false, None);
    let proxy = checks.iter().find(|c| c.id == "proxy").unwrap();
    assert_eq!(proxy.status, CheckStatus::Fail);
    assert_eq!(proxy.fix, Some(FixId::ClearProxy));
    assert!(proxy.detail.contains("dead port"));
}

fn clock_checks(device_reply: Option<&str>, host_epoch: i64) -> Vec<bh_device::DoctorCheck> {
    let runner = ScriptedRunner {
        outputs: Mutex::new(VecDeque::new()),
    };
    for _ in 0..10 {
        runner.push("", true);
    }
    match device_reply {
        Some(out) => runner.push(out, true),
        None => runner.push("", false),
    }
    run_checks_at(&runner, "emulator-5554", None, &|_| true, None, host_epoch)
}

fn clock_of(checks: &[bh_device::DoctorCheck]) -> &bh_device::DoctorCheck {
    checks.iter().find(|c| c.id == "clock").unwrap()
}

#[test]
fn a_clock_hours_behind_fails_with_a_human_difference_and_a_fix() {
    let host = 1_000_000;
    let checks = clock_checks(Some(&format!("{}\n", host - (3 * 3600 + 9 * 60 + 20))), host);
    let clock = clock_of(&checks);
    assert_eq!(clock.status, CheckStatus::Fail);
    assert_eq!(
        clock.detail,
        "Device clock is 3 h 9 min behind this computer; HTTPS certificates will be rejected"
    );
    assert_eq!(clock.fix, Some(FixId::SyncClock));
}

#[test]
fn a_clock_ahead_says_ahead() {
    let checks = clock_checks(Some("1000300\n"), 1_000_000);
    let clock = clock_of(&checks);
    assert_eq!(clock.status, CheckStatus::Fail);
    assert_eq!(
        clock.detail,
        "Device clock is 5 min ahead of this computer; HTTPS certificates will be rejected"
    );
}

#[test]
fn sixty_seconds_of_difference_still_passes_and_sixty_one_fails() {
    assert_eq!(clock_of(&clock_checks(Some("999940\n"), 1_000_000)).status, CheckStatus::Ok);
    assert_eq!(clock_of(&clock_checks(Some("1000060\n"), 1_000_000)).status, CheckStatus::Ok);
    assert_eq!(clock_of(&clock_checks(Some("999939\n"), 1_000_000)).status, CheckStatus::Fail);
}

#[test]
fn an_unreadable_device_clock_is_a_warning_not_a_pass() {
    for reply in [None, Some("not a number\n")] {
        let checks = clock_checks(reply, 1_000_000);
        let clock = clock_of(&checks);
        assert_eq!(clock.status, CheckStatus::Warn);
        assert_eq!(clock.detail, "Cannot read the device clock");
        assert_eq!(clock.fix, None);
    }
}

#[test]
fn the_clock_check_reads_the_epoch_with_date() {
    let runner = bh_device::FakeRunner::new();
    runner.enqueue_ok("1000000\n");
    let skew = bh_device::clock_skew_secs(&runner, "emulator-5554", 1_000_000);
    assert_eq!(skew, Some(0));
    let calls = runner.calls.lock().unwrap().clone();
    assert_eq!(calls, vec![vec!["-s", "emulator-5554", "shell", "date +%s"]]);
}

#[test]
fn sync_clock_enables_auto_time_then_sets_the_host_time() {
    let runner = bh_device::FakeRunner::new();
    runner.enqueue_ok("");
    runner.enqueue_ok("");
    sync_clock(&runner, "emulator-5554", 1_765_000_123_456).unwrap();
    let calls = runner.calls.lock().unwrap().clone();
    assert_eq!(
        calls,
        vec![
            vec!["-s", "emulator-5554", "shell", "settings put global auto_time 1"],
            vec!["-s", "emulator-5554", "shell", "cmd alarm set-time 1765000123456"],
        ]
    );
}

#[test]
fn sync_clock_reports_the_raw_adb_output_on_failure() {
    let runner = bh_device::FakeRunner::new();
    runner.enqueue_ok("");
    runner.enqueue_fail("Error: permission denied");
    let err = sync_clock(&runner, "R5CT91", 5).unwrap_err().to_string();
    assert!(err.contains("cmd alarm set-time 5"), "{err}");
    assert!(err.contains("Error: permission denied"), "{err}");
}

#[test]
fn the_sync_fix_goes_through_apply_basic_fix() {
    let runner = bh_device::FakeRunner::new();
    runner.enqueue_ok("");
    runner.enqueue_ok("");
    apply_basic_fix(&runner, "emulator-5554", FixId::SyncClock).unwrap();
    let calls = runner.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0][3], "settings put global auto_time 1");
    assert!(calls[1][3].starts_with("cmd alarm set-time "));
}
