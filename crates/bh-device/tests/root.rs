use bh_device::{AdbDevice, FakeRunner};

#[test]
fn root_waits_and_retries_when_adbd_drops_the_connection() {
    let runner = FakeRunner::new();
    runner.enqueue_fail("adb: unable to connect for root: closed");
    runner.enqueue_ok("");
    runner.enqueue_ok("restarting adbd as root");
    runner.enqueue_ok("");
    AdbDevice::new(&runner, "emulator-5554").root().unwrap();
    let calls: Vec<String> = runner
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|c| c.join(" "))
        .collect();
    assert_eq!(
        calls,
        [
            "-s emulator-5554 root",
            "-s emulator-5554 wait-for-device",
            "-s emulator-5554 root",
            "-s emulator-5554 wait-for-device"
        ]
    );
}

#[test]
fn root_gives_up_after_three_dropped_connections() {
    let runner = FakeRunner::new();
    for _ in 0..2 {
        runner.enqueue_fail("adb: unable to connect for root: closed");
        runner.enqueue_ok("");
    }
    runner.enqueue_fail("adb: unable to connect for root: closed");
    let err = AdbDevice::new(&runner, "emulator-5554")
        .root()
        .unwrap_err()
        .to_string();
    assert!(err.contains("unable to connect for root"), "{err}");
    assert_eq!(runner.calls.lock().unwrap().len(), 5);
}

#[test]
fn root_does_not_retry_a_production_build() {
    let runner = FakeRunner::new();
    runner.enqueue_fail("adbd cannot run as root in production builds");
    assert!(AdbDevice::new(&runner, "emulator-5554").root().is_err());
    assert_eq!(runner.calls.lock().unwrap().len(), 1);
}
