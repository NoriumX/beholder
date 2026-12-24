use super::*;
use std::collections::BTreeMap;

const SETTLED: [&str; 5] = ["launch", "idle", "await", "assert", "wait"];
const ACTIONS: [&str; 6] = ["launch", "tap", "type", "tool", "scroll-to", "swipe"];

pub(super) struct Shots {
    dir: PathBuf,
    runner: Arc<RealRunner>,
    serial: String,
    last: Option<std::thread::JoinHandle<Option<(u64, PathBuf)>>>,
    taken: BTreeMap<u64, PathBuf>,
    seen: Vec<Value>,
}

fn grab(runner: &dyn CommandRunner, serial: &str, file: &Path) -> Result<(), String> {
    let raw = file.with_extension("raw");
    let saved = runner.run_to_file(&["-s", serial, "exec-out", "screencap -p"], &raw).map_err(|e| e.to_string())
        .and_then(|out| out.success.then_some(()).ok_or(out.stderr))
        .and_then(|()| std::fs::read(&raw).map_err(|e| e.to_string()))
        .and_then(|png| bh_screenmap::screens::thumbnail(&png, bh_screenmap::screens::THUMBNAIL_WIDTH))
        .and_then(|png| std::fs::write(file, png).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(raw);
    saved
}

fn settled(step: &Value) -> Option<u64> {
    let kind = step["kind"].as_str()?;
    (step["status"] == "pass" && SETTLED.contains(&kind)).then(|| step["index"].as_u64()).flatten()
}

fn acts(step: &Value) -> bool {
    step["status"] != "skip" && ACTIONS.contains(&step["kind"].as_str().unwrap_or_default())
}

fn trail(seen: &[Value], taken: &BTreeMap<u64, PathBuf>) -> Vec<PathBuf> {
    let Some(last) = seen.iter().rposition(acts) else { return vec![] };
    let mut steps = seen[..=last].to_vec();
    let current = steps[last]["index"].as_u64().and_then(|index| taken.get(&index));
    place(&mut steps, taken).into_iter().filter(|path| Some(path) != current).collect()
}

fn place(steps: &mut [Value], taken: &BTreeMap<u64, PathBuf>) -> Vec<PathBuf> {
    let mut used = Vec::new();
    let mut shown: Option<(usize, &PathBuf)> = None;
    for at in 0..steps.len() {
        let step = &steps[at];
        let failed = matches!(step["status"].as_str(), Some("fail" | "error"));
        if failed && !step["artifacts"]["screen"].is_null() {
            shown = None;
        }
        if acts(step) {
            if let Some((_, path)) = shown.take() {
                steps[at]["shot"] = json!(path);
                used.push(path.clone());
            }
        }
        if let Some(path) = steps[at]["index"].as_u64().and_then(|index| taken.get(&index)) {
            shown = Some((at, path));
        }
    }
    if let Some((at, path)) = shown {
        steps[at]["shot"] = json!(path);
        used.push(path.clone());
    }
    used
}

impl Shots {
    pub(super) fn new(out: &Path, runner: Option<&Arc<RealRunner>>, serial: Option<&str>) -> Option<Self> {
        let dir = out.join("screens");
        let _ = std::fs::remove_dir_all(&dir);
        let (runner, serial) = runner.zip(serial)?;
        std::fs::create_dir_all(&dir).ok()?;
        Some(Shots { dir, runner: runner.clone(), serial: serial.into(), last: None, taken: BTreeMap::new(), seen: vec![] })
    }

    fn collect(&mut self) {
        if let Some((index, path)) = self.last.take().and_then(|thread| thread.join().ok().flatten()) {
            self.taken.insert(index, path);
        }
    }

    pub(super) fn after(&mut self, step: &Value) -> Vec<PathBuf> {
        self.seen.push(step.clone());
        if self.last.as_ref().is_none_or(|thread| thread.is_finished()) {
            self.collect();
            if let Some(index) = settled(step) {
                let (runner, serial, file) = (self.runner.clone(), self.serial.clone(), self.dir.join(format!("{index}.png")));
                self.last = Some(std::thread::spawn(move || grab(runner.as_ref(), &serial, &file).ok().map(|()| (index, file))));
            }
        }
        trail(&self.seen, &self.taken)
    }

    pub(super) fn attach(mut self, run: &mut Value) {
        self.collect();
        let used = run["steps"].as_array_mut().map(|steps| place(steps, &self.taken)).unwrap_or_default();
        for path in self.taken.values().filter(|path| !used.contains(path)) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(index: u64, kind: &str, status: &str) -> Value {
        json!({ "index": index, "kind": kind, "status": status })
    }

    fn placed(steps: &mut [Value], taken: &[u64]) -> Vec<(u64, String)> {
        let taken = taken.iter().map(|i| (*i, PathBuf::from(format!("{i}.png")))).collect();
        let used = place(steps, &taken);
        let seen: Vec<(u64, String)> = steps.iter().filter_map(|s| Some((s["index"].as_u64()?, s["shot"].as_str()?.to_string()))).collect();
        assert_eq!(used.len(), seen.len());
        seen
    }

    #[test]
    fn each_action_keeps_the_last_screen_before_it_and_the_end_keeps_its_own() {
        let mut steps = [
            step(0, "launch", "pass"), step(1, "await", "pass"), step(2, "idle", "pass"), step(3, "tap", "pass"),
            step(4, "tap", "pass"), step(5, "await", "pass"), step(6, "echo", "pass"),
        ];
        assert_eq!(placed(&mut steps, &[0, 1, 2, 5]), [(3, "2.png".into()), (5, "5.png".into())]);
    }

    #[test]
    fn a_failing_step_with_its_own_screen_does_not_repeat_it() {
        let mut failed = step(3, "await", "fail");
        failed["artifacts"] = json!({ "screen": "/lab/failure.png" });
        let mut steps = [step(0, "await", "pass"), step(1, "tap", "pass"), step(2, "idle", "pass"), failed, step(4, "tap", "skip")];
        assert_eq!(placed(&mut steps, &[0, 2]), [(1, "0.png".into())]);
        let mut steps = [step(0, "await", "pass"), step(1, "tap", "fail"), step(2, "tap", "skip")];
        assert_eq!(placed(&mut steps, &[0]), [(1, "0.png".into())]);
    }

    #[test]
    fn the_live_trail_leaves_out_the_screen_the_test_is_on() {
        let taken: BTreeMap<u64, PathBuf> = [0, 2, 4].map(|i| (i, PathBuf::from(format!("{i}.png")))).into();
        let steps = [step(0, "launch", "pass"), step(1, "tap", "pass"), step(2, "await", "pass"), step(3, "tap", "pass"), step(4, "idle", "pass")];
        let at = |n: usize| trail(&steps[..n], &taken).iter().map(|p| p.display().to_string()).collect::<Vec<_>>();
        assert!(at(0).is_empty());
        assert!(at(1).is_empty());
        assert_eq!(at(2), ["0.png"]);
        assert_eq!(at(3), ["0.png"]);
        assert_eq!(at(5), ["0.png", "2.png"]);
    }

    #[test]
    fn only_a_settled_screen_is_worth_a_picture() {
        assert_eq!(settled(&step(4, "idle", "pass")), Some(4));
        for (kind, status) in [("tap", "pass"), ("await", "fail"), ("await", "skip"), ("echo", "pass")] {
            assert_eq!(settled(&step(1, kind, status)), None);
        }
    }

    #[test]
    fn a_picture_that_is_not_an_image_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("bh-shots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let runner = bh_device::FakeRunner::new();
        runner.enqueue_ok("not a png");
        assert!(grab(&runner, "emulator-5554", &dir.join("1.png")).is_err());
        assert_eq!(runner.calls.lock().unwrap()[0], ["-s", "emulator-5554", "exec-out", "screencap -p"]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
