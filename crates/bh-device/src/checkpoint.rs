use crate::{CommandRunner, DeviceError};
use std::time::Duration;

const ANSWER_TRIES: usize = 40;

fn snapshot(runner: &dyn CommandRunner, serial: &str, action: &str) -> Result<(), DeviceError> {
    let name = format!("beholder-{serial}");
    let out = runner.run(&["-s", serial, "emu", "avd", "snapshot", action, &name])?;
    if out.stdout.lines().any(|line| line.trim() == "OK") {
        return Ok(());
    }
    Err(DeviceError::Other(format!("adb -s {serial} emu avd snapshot {action} {name}: {} {}", out.stdout.trim(), out.stderr.trim())))
}

pub fn save_checkpoint(runner: &dyn CommandRunner, serial: &str) -> Result<(), DeviceError> {
    snapshot(runner, serial, "save")
}

pub fn load_checkpoint(runner: &dyn CommandRunner, serial: &str) -> Result<(), DeviceError> {
    snapshot(runner, serial, "load")?;
    for _ in 0..ANSWER_TRIES {
        let answered = runner.run(&["-s", serial, "shell", "getprop sys.boot_completed"]).is_ok_and(|out| out.stdout.trim() == "1");
        if answered {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(DeviceError::Other(format!("{serial} did not answer after going back to its saved state")))
}

pub fn drop_checkpoint(runner: &dyn CommandRunner, serial: &str) -> Result<(), DeviceError> {
    snapshot(runner, serial, "delete")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeRunner;

    #[test]
    fn going_back_waits_until_the_emulator_answers() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("OK\n");
        runner.enqueue_fail("error: device offline");
        runner.enqueue_ok("1\n");
        load_checkpoint(&runner, "emulator-5554").unwrap();
        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls[0], ["-s", "emulator-5554", "emu", "avd", "snapshot", "load", "beholder-emulator-5554"]);
        assert_eq!(calls.len(), 3);
    }

    #[test]
    fn a_refused_snapshot_is_an_error_even_though_adb_succeeds() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("KO: Device does not have the requested snapshot\n");
        let error = save_checkpoint(&runner, "emulator-5554").unwrap_err().to_string();
        assert!(error.contains("snapshot save") && error.contains("requested snapshot"), "{error}");
    }
}
