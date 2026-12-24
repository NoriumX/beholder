use bh_device::CommandRunner;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MIN_GAP: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct CaptureGate {
    last: Mutex<HashMap<String, Instant>>,
}

impl CaptureGate {
    pub fn admit(&self, name: &str, now: Instant) -> bool {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        last.retain(|_, at| now.saturating_duration_since(*at) < MIN_GAP);
        if last.contains_key(name) {
            return false;
        }
        last.insert(name.to_string(), now);
        true
    }
}

pub fn screens_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("screenmap").join("screens")
}

pub fn capture(
    runner: &impl CommandRunner,
    serial: &str,
    dir: &Path,
    app: &str,
    name: &str,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let raw = dir.join(format!("capture.{}.{}.png", std::process::id(), bh_screenmap::screens::key(name)));
    let result = runner
        .run_to_file(&["-s", serial, "exec-out", "screencap -p"], &raw)
        .map_err(|e| e.to_string())
        .and_then(|out| if out.success { Ok(()) } else { Err(out.stderr) })
        .and_then(|()| std::fs::read(&raw).map_err(|e| e.to_string()))
        .and_then(|bytes| bh_screenmap::screens::store(dir, app, name, &bytes));
    let _ = std::fs::remove_file(&raw);
    result
}

pub fn adopt(dir: &Path, app: &str, name: &str) -> bool {
    let from = bh_screenmap::screens::screen_file(dir, "", name);
    let to = bh_screenmap::screens::screen_file(dir, app, name);
    if app.trim().is_empty() || !from.exists() {
        return false;
    }
    to.parent().is_some_and(|parent| std::fs::create_dir_all(parent).is_ok())
        && std::fs::rename(&from, &to).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_device::FakeRunner;

    #[test]
    fn the_gate_admits_one_capture_per_screen_per_gap() {
        let gate = CaptureGate::default();
        let start = Instant::now();
        assert!(gate.admit("HOME", start));
        assert!(!gate.admit("HOME", start + Duration::from_millis(500)));
        assert!(gate.admit("CART", start + Duration::from_millis(600)));
        assert!(gate.admit("HOME", start + MIN_GAP));
        assert!(!gate.admit("HOME", start + MIN_GAP + Duration::from_secs(1)));
    }

    #[test]
    fn the_gate_forgets_screens_after_the_gap() {
        let gate = CaptureGate::default();
        let start = Instant::now();
        for i in 0..100 {
            assert!(gate.admit(&format!("S{i}"), start));
        }
        assert!(gate.admit("LAST", start + MIN_GAP * 2));
        assert_eq!(gate.last.lock().unwrap().len(), 1);
    }

    #[test]
    fn adopt_moves_an_unnamed_screenshot_to_its_app() {
        let dir = std::env::temp_dir().join(format!("bh-adopt-{}", std::process::id()));
        let unnamed = bh_screenmap::screens::screen_file(&dir, "", "HOME");
        std::fs::create_dir_all(unnamed.parent().unwrap()).unwrap();
        std::fs::write(&unnamed, b"png").unwrap();
        assert!(!adopt(&dir, "", "HOME"));
        assert!(!adopt(&dir, "com.app", "CART"));
        assert!(adopt(&dir, "com.app", "HOME"));
        assert!(!unnamed.exists());
        assert_eq!(std::fs::read(bh_screenmap::screens::screen_file(&dir, "com.app", "HOME")).unwrap(), b"png");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn capture_asks_adb_for_a_screencap_of_the_device() {
        let dir = std::env::temp_dir().join(format!("bh-capture-{}", std::process::id()));
        let runner = FakeRunner::new();
        runner.enqueue_ok("not a png");
        assert!(capture(&runner, "emulator-5554", &dir, "app", "HOME").is_err());
        assert_eq!(
            runner.calls.lock().unwrap()[0],
            ["-s", "emulator-5554", "exec-out", "screencap -p"]
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
