use crate::{CommandRunner, DeviceError};

const SETTINGS: [(&str, &str); 4] = [
    ("global", "window_animation_scale"),
    ("global", "transition_animation_scale"),
    ("global", "animator_duration_scale"),
    ("secure", "stylus_handwriting_enabled"),
];

fn shell(runner: &dyn CommandRunner, serial: &str, cmd: &str) -> Result<String, DeviceError> {
    let out = runner.run(&["-s", serial, "shell", cmd])?;
    if !out.success {
        return Err(DeviceError::Other(format!("{cmd}: {} {}", out.stdout.trim(), out.stderr.trim())));
    }
    Ok(out.stdout.trim().to_string())
}

pub fn quiet_device(runner: &dyn CommandRunner, serial: &str) -> Result<Vec<String>, DeviceError> {
    let mut previous = Vec::new();
    for (space, key) in SETTINGS {
        previous.push(shell(runner, serial, &format!("settings get {space} {key}"))?);
    }
    for (space, key) in SETTINGS {
        shell(runner, serial, &format!("settings put {space} {key} 0"))?;
    }
    Ok(previous)
}

pub fn restore_device(runner: &dyn CommandRunner, serial: &str, previous: &[String]) -> Result<(), DeviceError> {
    for ((space, key), value) in SETTINGS.iter().zip(previous) {
        match value.parse::<f64>() {
            Ok(value) => shell(runner, serial, &format!("settings put {space} {key} {value}"))?,
            Err(_) => shell(runner, serial, &format!("settings delete {space} {key}"))?,
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeRunner;

    fn commands(runner: &FakeRunner) -> Vec<String> {
        runner.calls.lock().unwrap().iter().map(|c| c[3].clone()).collect()
    }

    #[test]
    fn a_quiet_device_keeps_its_old_settings_to_put_them_back() {
        let runner = FakeRunner::new();
        for reply in ["1.0\n", "0.5\n", "null\n", "1\n", "", "", "", ""] {
            runner.enqueue_ok(reply);
        }
        let previous = quiet_device(&runner, "emulator-5554").unwrap();
        assert_eq!(previous, vec!["1.0", "0.5", "null", "1"]);
        assert_eq!(
            commands(&runner)[4..],
            [
                "settings put global window_animation_scale 0",
                "settings put global transition_animation_scale 0",
                "settings put global animator_duration_scale 0",
                "settings put secure stylus_handwriting_enabled 0"
            ]
        );

        let runner = FakeRunner::new();
        for _ in 0..4 {
            runner.enqueue_ok("");
        }
        restore_device(&runner, "emulator-5554", &previous).unwrap();
        assert_eq!(
            commands(&runner),
            [
                "settings put global window_animation_scale 1",
                "settings put global transition_animation_scale 0.5",
                "settings delete global animator_duration_scale",
                "settings put secure stylus_handwriting_enabled 1"
            ]
        );
    }

    #[test]
    fn a_refused_setting_reports_the_raw_output() {
        let runner = FakeRunner::new();
        runner.enqueue_fail("java.lang.SecurityException");
        let error = quiet_device(&runner, "R5CT91").unwrap_err().to_string();
        assert!(error.contains("settings get global window_animation_scale") && error.contains("SecurityException"), "{error}");
    }
}
