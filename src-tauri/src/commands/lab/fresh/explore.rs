use super::{adb, launcher, verify_device, Install};
use crate::commands::lab::{
    catalog::{self, Baseline, Verification},
    now_ms,
};
use bh_device::CommandRunner;
use bh_screenmap::tree::{parse_tree, UiNode};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Screen {
    pub key: String,
    pub targets: Vec<(i32, i32)>,
    pub forms: usize,
    pub protected: usize,
    pub unknown: usize,
    buttons: usize,
    ids: Vec<String>,
    labels: Vec<[i32; 4]>,
    hit_sizes: Vec<i32>,
    unnamed: usize,
    unfocusable: usize,
    fields: BTreeMap<String, (i32, i32, bool, String)>,
}

pub(super) fn inspect(
    nodes: &[UiNode],
    package: &str,
    allowed: &[&str],
    protected: &[&str],
) -> Screen {
    let mut screen = Screen::default();
    let mut stack: Vec<_> = nodes.iter().collect();
    let mut visible = Vec::new();
    let prefix = format!("{package}:id/");
    while let Some(node) = stack.pop() {
        stack.extend(&node.children);
        if node.package != package {
            continue;
        }
        let id = node.resource_id.strip_prefix(&prefix).unwrap_or_default();
        screen.key.push_str(&format!(
            "{}:{id}:{}:{};",
            node.class, node.enabled, node.checked
        ));
        visible.push((id, node));
    }
    for &(id, node) in &visible {
        let form = node.class.ends_with("EditText");
        let [l, t, r, b] = node.bounds;
        if node.enabled && (node.clickable || form) {
            screen
                .hit_sizes
                .push(r.saturating_sub(l).min(b.saturating_sub(t)));
            screen.unnamed += usize::from(
                node.text.trim().is_empty()
                    && node.content_desc.trim().is_empty()
                    && !node
                        .children
                        .iter()
                        .any(|c| !c.text.trim().is_empty() || !c.content_desc.trim().is_empty()),
            );
            screen.unfocusable += usize::from(!node.focusable);
        }
        if node.enabled && !node.text.is_empty() && !form {
            screen.labels.push(node.bounds);
        }
        if form {
            screen.forms += 1;
        }
        if node.class.ends_with("Button") || node.clickable {
            screen.buttons += 1;
        }
        if protected.contains(&id) {
            screen.protected += 1;
            continue;
        }
        if !node.enabled || (!node.clickable && !form) {
            continue;
        }
        let [left, top, right, bottom] = node.bounds;
        let x = left.midpoint(right);
        let y = top.midpoint(bottom);
        if (allowed.contains(&id) || form)
            && !id.is_empty()
            && left >= 0
            && top >= 0
            && left < right
            && top < bottom
            && visible.iter().filter(|(key, _)| *key == id).count() == 1
            && !visible.iter().any(|(key, other)| {
                let [l, t, r, b] = other.bounds;
                *key != id
                    && (other.clickable || protected.contains(key))
                    && l <= x
                    && x < r
                    && t <= y
                    && y < b
            })
        {
            if form {
                screen
                    .fields
                    .insert(id.into(), (x, y, node.focused, node.text.clone()));
            } else {
                screen.targets.push((x, y));
                screen.ids.push(id.to_string());
            }
        } else if !form {
            screen.unknown += 1;
        }
    }
    let mut order: Vec<_> = screen.ids.drain(..).zip(screen.targets.drain(..)).collect();
    order.sort_by_key(|(id, _)| allowed.iter().position(|s| s == id));
    (screen.ids, screen.targets) = order.into_iter().unzip();
    screen
}

impl Screen {
    pub(super) fn issues(&self, dpi: u32) -> (usize, usize, usize) {
        let small = self
            .hit_sizes
            .iter()
            .filter(|size| i64::from(**size) * 160 < 48 * i64::from(dpi))
            .count();
        (small, self.unnamed, self.unfocusable)
    }
}

#[derive(Default)]
struct Walk {
    visited: BTreeSet<(String, String)>,
    parents: Vec<String>,
    returning: Option<String>,
}

#[derive(Debug, PartialEq)]
enum Next {
    Tap(usize),
    Back,
    End,
    Stop,
}

impl Walk {
    fn next(&mut self, key: &str, ids: &[&str]) -> Next {
        if self.returning.take().is_some_and(|s| s != key) {
            return Next::Stop;
        }
        if self.parents.last().is_some_and(|s| s == key) {
            self.parents.pop();
        }
        let mut available = ids
            .iter()
            .enumerate()
            .filter(|(_, id)| !self.visited.contains(&(key.into(), id.to_string())));
        if let Some((i, id)) = available.next() {
            if available.next().is_some() {
                self.parents.push(key.into());
            }
            self.visited.insert((key.into(), id.to_string()));
            return Next::Tap(i);
        }
        self.returning = self.parents.pop();
        if self.returning.is_some() {
            Next::Back
        } else {
            Next::End
        }
    }
}

pub(in crate::commands::lab) fn limits(seconds: u64, width: u32) -> Result<(), String> {
    if !matches!(seconds, 0 | 60 | 1800 | 3600 | 7200) || !matches!(width, 0 | 720 | 1080) {
        return Err("Choose a supported stress duration and emulator size.".into());
    }
    Ok(())
}

fn growth(values: &[u64]) -> Option<(i64, bool)> {
    if values.len() < 8 {
        return None;
    }
    let n = values.len() / 4;
    let floor = |part: &[u64]| *part.iter().min().unwrap();
    let first = floor(&values[..n]);
    if first == 0 {
        return None;
    }
    let last = floor(&values[values.len() - n..]);
    let change = ((last as f64 / first as f64 - 1.) * 100.).round() as i64;
    let middle = floor(&values[n..2 * n]);
    let late = floor(&values[2 * n..3 * n]);
    Some((
        change,
        change >= 20 && first < middle && middle < late && late <= last,
    ))
}

fn capture(
    device: &dyn CommandRunner,
    serial: &str,
    screen: &Screen,
) -> Result<(Vec<u8>, usize), String> {
    let file =
        std::env::temp_dir().join(format!("beholder-audit-{}", bh_routes::share::new_uuid()));
    let result = (|| {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        opts.open(&file).map_err(|e| e.to_string())?;
        let raw = device
            .run_to_file(&["-s", serial, "exec-out", "screencap -p"], &file)
            .map_err(|e| e.to_string())?;
        if !raw.success {
            return Err(format!("adb exec-out screencap -p: {}", raw.stderr));
        }
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        bh_screenmap::screens::audit_frame(&bytes, &screen.labels)
    })();
    let _ = std::fs::remove_file(file);
    result
}

fn visual(dir: &Path, key: &str, frames: &[Vec<u8>], reference: bool) -> Result<Value, String> {
    let file = dir.join(format!(".visual-{key}"));
    if reference {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut out = opts
            .open(&file)
            .map_err(|e| format!("Reference already exists or cannot be created: {e}"))?;
        for frame in frames {
            out.write_all(frame).map_err(|e| e.to_string())?;
        }
        return Ok(json!({"state":"reference captured"}));
    }
    let meta = match file.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(json!({"state":"reference needed"}))
        }
        Err(e) => return Err(e.to_string()),
    };
    if !meta.is_file() || meta.len() > 1024 * 1024 || frames.is_empty() {
        return Err("Invalid visual reference.".into());
    }
    let data = std::fs::read(file).map_err(|e| e.to_string())?;
    if data.len() != frames.len() * frames[0].len() {
        return Ok(json!({"state":"incompatible screen sequence"}));
    }
    let mut worst = 0.0_f64;
    let mut changed = 0;
    for (base, current) in data.chunks_exact(frames[0].len()).zip(frames) {
        let percent = bh_screenmap::screens::pixel_change(base, current)
            .ok_or("Incompatible screen sizes")?;
        worst = worst.max(percent);
        if percent > 0.5 {
            changed += 1;
        }
    }
    Ok(
        json!({"state":if changed>0{"review changes"}else{"matched"},"worst":worst,"changed":changed,"compared":frames.len()}),
    )
}

pub(super) fn traffic(requests: &[Value], routes: &[bh_core::Route]) -> (usize, usize) {
    let enabled = routes.iter().map(|r| r.key.clone()).collect();
    let mut count = 0;
    let mut errors = 0;
    for request in requests {
        let (Some(host), Some(path)) = (request["host"].as_str(), request["path"].as_str()) else {
            continue;
        };
        if bh_core::routes::resolve(routes, &enabled, host, path).is_none() {
            continue;
        }
        count += 1;
        if request["failed"] == true || request["status"].as_u64().is_some_and(|v| v >= 400) {
            errors += 1;
        }
    }
    (count, errors)
}

impl Install {
    pub(in crate::commands::lab) fn explore(
        &self,
        runner: &Arc<bh_device::RealRunner>,
        serial: &str,
        slot: &bh_agent::LabSlot,
        controls: (Vec<&str>, Vec<&str>),
        guard: &bh_proxy::RequestGuard,
        baseline: &Baseline,
        routes: &[bh_core::Route],
        sqlite: Option<&bh_config::LabSqlite>,
        inputs: &BTreeMap<String, String>,
        dir: &Path,
        contract: &str,
        width: u32,
        seconds: u64,
        reference: bool,
    ) -> Result<Value, String> {
        let device = runner.as_ref();
        let verify = || {
            if slot.stopped() {
                return Err("Stopped".into());
            }
            if !guard.take_hits().is_empty() {
                return Err(catalog::BLOCKED.into());
            }
            verify_device(device, serial, &self.spec.avd, &self.instance)
        };
        let snapshot = || {
            verify()?;
            let tree = parse_tree(&crate::taps::hierarchy_xml(runner, serial)?);
            Ok::<_, String>(inspect(&tree, &self.package, &controls.0, &controls.1))
        };
        let shell = |args: &[&str]| adb(device, serial, args);
        let foreground = || {
            verify()?;
            let dump = shell(&["shell", "dumpsys", "activity", "activities"])?;
            if !catalog::foreground(&dump, &self.package) {
                return Err("App left the foreground.".to_string());
            }
            Ok(())
        };
        verify()?;
        if width != 0 {
            let size = if width == 720 {
                "720x1280"
            } else {
                "1080x1920"
            };
            shell(&["shell", "wm", "size", size])?;
            self.wait_for_android(device, serial, || slot.stopped())?;
        }
        let api = shell(&["shell", "getprop", "ro.build.version.sdk"])?
            .trim()
            .parse::<u32>()
            .map_err(|_| "Unknown API level")?;
        let size = shell(&["shell", "wm", "size"])?;
        let density = shell(&["shell", "wm", "density"])?;
        let dpi = density
            .split_whitespace()
            .last()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n > 0)
            .ok_or("Unknown display density")?;
        let (w, h) = size
            .split_whitespace()
            .last()
            .and_then(|s| s.split_once('x'))
            .ok_or("Unknown display size")?;
        let (w, h) = (
            w.parse::<u32>().map_err(|_| "Invalid width")?,
            h.parse::<u32>().map_err(|_| "Invalid height")?,
        );
        if width != 0 && width != w {
            return Err(format!(
                "Display override failed. adb shell wm size: {size}"
            ));
        }
        let locale = shell(&["shell", "getprop", "persist.sys.locale"])?;
        let key = bh_agent::lab::baseline::revision(
            &json!([contract, api, w, h, dpi, locale, inputs]).to_string(),
        );
        let mut walk = Walk::default();
        let mut frames = Vec::new();
        let mut previous = None;
        let started = Instant::now();
        let mut since = now_ms();
        verify()?;
        let component = launcher(device, serial, &self.package)?;
        adb(
            device,
            serial,
            &["shell", "am", "start", "-W", "-n", &component],
        )?;
        let mut seen = Vec::new();
        let mut screens = Vec::new();
        let mut stop = "Exploration limit";
        while screens.len() < 32 && started.elapsed() < Duration::from_secs(180) {
            let wait = Instant::now();
            let screen = loop {
                let screen = snapshot()?;
                if !screen.key.is_empty()
                    && (screen.buttons + screen.forms > 0 && previous.as_ref() != Some(&screen.key)
                        || wait.elapsed() >= Duration::from_secs(5))
                {
                    break screen;
                }
                if wait.elapsed() >= Duration::from_secs(10) {
                    return Err("No app hierarchy available.".into());
                }
                std::thread::sleep(Duration::from_millis(250));
            };
            verify()?;
            let rows = if let Some(db) = sqlite {
                bh_db::device_dbs::read_counts(
                    device,
                    serial,
                    &self.package,
                    &db.database,
                    &db.table,
                    None,
                )
                .map_err(|e| e.to_string())?
                .map(|r| r.0)
            } else {
                None
            };
            let Verification::Draft(after) =
                tauri::async_runtime::block_on(baseline.check(Some(guard), || slot.stopped()))?
            else {
                return Err("Missing draft evidence".into());
            };
            let draft = json!(after);
            let observed = slot.observed_requests(serial, since, 1001);
            if observed.len() > 1000 {
                return Err("Too much traffic to attribute to this step.".into());
            }
            let (requests, errors) = traffic(&observed, routes);
            let again = seen.iter().position(|key| key == &screen.key);
            foreground()?;
            let (frame, low) = capture(device, serial, &screen)?;
            frames.push(frame);
            let (small, unnamed, unfocusable) = screen.issues(dpi);
            screens.push(json!({"screen":again.unwrap_or(seen.len()) + 1,"buttons":screen.buttons,"forms":screen.forms,
                "protected":screen.protected,"unexplored":screen.unknown + screen.targets.len(),"requests":requests,"errors":errors,
                "small":small,"unnamed":unnamed,"unfocusable":unfocusable,"lowContrast":low,"rows":rows,"enqueued":draft["enqueued"]}));
            verify()?;
            if after.require_empty().is_err() {
                stop = "Draft changed · review queue and database";
                break;
            }
            if again.is_none() {
                seen.push(screen.key.clone());
            }
            previous = Some(screen.key.clone());
            let ids: Vec<_> = screen.ids.iter().map(String::as_str).collect();
            let next = walk.next(&screen.key, &ids);
            let left = ids
                .iter()
                .filter(|id| !walk.visited.contains(&(screen.key.clone(), id.to_string())))
                .count();
            screens.last_mut().unwrap()["unexplored"] = json!(screen.unknown + left);
            if screens.len() == 32 || started.elapsed() >= Duration::from_secs(180) {
                break;
            }
            if screen.forms > 0 {
                if screen.forms != screen.fields.len()
                    || screen.fields.keys().any(|id| !inputs.contains_key(id))
                {
                    stop = "Unapproved or ambiguous form";
                    break;
                }
                for (id, (x, y, _, _)) in &screen.fields {
                    let input = &inputs[id];
                    let fresh = snapshot()?;
                    if fresh.key != screen.key
                        || !fresh.fields.get(id).is_some_and(|f| f.0 == *x && f.1 == *y)
                    {
                        return Err("Form moved before input.".into());
                    }
                    if fresh.fields[id].3 == *input {
                        continue;
                    }
                    foreground()?;
                    shell(&["shell", "input", "tap", &x.to_string(), &y.to_string()])?;
                    let focused = snapshot()?;
                    if !focused.fields.get(id).is_some_and(|f| f.2) {
                        return Err("Numeric field did not receive focus.".into());
                    }
                    foreground()?;
                    shell(&["shell", "input", "text", input])?;
                    if !snapshot()?.fields.get(id).is_some_and(|f| f.3 == *input) {
                        return Err("Numeric input was not confirmed.".into());
                    }
                }
                screens.last_mut().unwrap()["filled"] = json!(screen.fields.len());
            }
            let (x, y) = match next {
                Next::Tap(i) => screen.targets[i],
                Next::Back => {
                    foreground()?;
                    since = now_ms();
                    shell(&["shell", "input", "keyevent", "KEYCODE_BACK"])?;
                    screens.last_mut().unwrap()["back"] = json!(true);
                    continue;
                }
                Next::Stop => {
                    stop = "Unexpected return screen";
                    break;
                }
                Next::End => {
                    stop = "No approved navigation left";
                    break;
                }
            };
            let current = snapshot()?;
            if current.key != screen.key
                || current.targets != screen.targets
                || current.ids != screen.ids
            {
                stop = "Controls changed";
                break;
            }
            let dump = adb(
                device,
                serial,
                &["shell", "dumpsys", "activity", "activities"],
            )?;
            if !catalog::foreground(&dump, &self.package) {
                stop = "App left the foreground";
                break;
            }
            verify()?;
            since = now_ms();
            adb(
                device,
                serial,
                &["shell", "input", "tap", &x.to_string(), &y.to_string()],
            )?;
            screens.last_mut().unwrap()["tap"] = json!(true);
            slot.update_lab_run(|r| r["step"] = json!(screens.len()));
        }
        verify()?;
        let complete =
            stop == "No approved navigation left" && screens.iter().all(|s| s["errors"] == 0);
        let visual = if complete {
            visual(dir, &key, &frames, reference)?
        } else {
            json!({"state":"incomplete navigation"})
        };
        let mut report =
            json!({"screens":screens,"stop":stop,"width":w,"height":h,"api":api,"visual":visual});
        if seconds > 0 {
            if !complete {
                return Err("Stress requires a completed guarded journey.".into());
            }
            let command = format!(
                r#"p=$(pidof {}); case "$p" in ""|*[!0-9]*) exit 1;; esac; getconf CLK_TCK && getconf PAGESIZE && cat /proc/$p/stat"#,
                self.package
            );
            let sample = || {
                let output = shell(&["shell", &command])?;
                crate::commands::lab::resources::process_sample(&output)
                    .ok_or_else(|| "Cannot verify process memory.".to_owned())
            };
            let start = Instant::now();
            let (identity, first) = sample()?;
            let mut values = vec![first];
            let mut checkpoints = vec![];
            let mut cycle = 0;
            while start.elapsed().as_secs() < seconds {
                slot.update_lab_run(|r| {
                    r["phase"] = json!(format!(
                        "Stress · {} / {seconds} s · {cycle} cycles",
                        start.elapsed().as_secs()
                    ))
                });
                foreground()?;
                shell(&["shell", "input", "keyevent", "KEYCODE_HOME"])?;
                std::thread::sleep(Duration::from_millis(450));
                verify()?;
                if catalog::foreground(
                    &shell(&["shell", "dumpsys", "activity", "activities"])?,
                    &self.package,
                ) {
                    return Err("App did not enter the background.".into());
                }
                shell(&[
                    "shell",
                    "am",
                    "start",
                    "-W",
                    "-f",
                    "0x10200000",
                    "-n",
                    &component,
                ])?;
                foreground()?;
                let current = snapshot()?;
                if previous.as_ref() != Some(&current.key) {
                    return Err("The last screen changed during stress.".into());
                }
                let (process, rss) = sample()?;
                if process != identity {
                    return Err("App restarted during stress.".into());
                }
                values.push(rss);
                cycle += 1;
                tauri::async_runtime::block_on(baseline.recheck_before_steps(None))?;
                let elapsed = start.elapsed().as_secs();
                if [1800, 3600, 7200]
                    .get(checkpoints.len())
                    .is_some_and(|limit| elapsed >= *limit)
                {
                    checkpoints
                        .push(json!({"seconds":elapsed,"growth":growth(&values),"cycles":cycle}));
                }
                let delay = if seconds == 60 { 2 } else { 12 };
                for _ in 0..delay {
                    if slot.stopped() {
                        return Err("Stress stopped.".into());
                    }
                    if start.elapsed().as_secs() >= seconds {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            verify()?;
            tauri::async_runtime::block_on(baseline.recheck_before_steps(None))?;
            let (change, suspected) =
                growth(&values).ok_or("Too few process samples to estimate sustained growth.")?;
            report["endurance"] = json!({"cycles":cycle,"seconds":start.elapsed().as_secs(),"growth":change,"suspected":suspected,
                "peakRssBytes":values.iter().max(),"checkpoints":checkpoints});
        }
        Ok(report)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_baselines_are_explicit_local_and_never_overwritten() {
        let root=std::env::temp_dir().join(bh_routes::share::new_uuid());
        std::fs::create_dir(&root).unwrap();
        let data=vec![vec![0,0,0]];
        assert_eq!(visual(&root,"key",&data,false).unwrap()["state"],"reference needed");
        assert!(visual(&root,"key",&data,true).is_ok());
        assert!(visual(&root,"key",&data,true).is_err());
        assert_eq!(visual(&root,"key",&data,false).unwrap()["state"],"matched");
        assert_eq!(visual(&root,"key",&[vec![255,255,255]],false).unwrap()["changed"],1);
        assert_eq!(visual(&root,"key",&[vec![0,0,0]],false).unwrap()["changed"],0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn revisits_only_with_new_targets_and_returns_to_known_parents() {
        let mut walk = Walk::default();
        assert_eq!(walk.next("home", &["one", "two"]), Next::Tap(0));
        assert_eq!(walk.next("child", &[]), Next::Back);
        assert_eq!(walk.next("home", &["one", "two"]), Next::Tap(1));
        assert_eq!(walk.next("home", &["one", "two"]), Next::End);
        let mut other = Walk::default();
        assert_eq!(other.next("home", &["one", "two"]), Next::Tap(0));
        assert_eq!(other.next("child", &[]), Next::Back);
        assert_eq!(other.next("unknown", &["one"]), Next::Stop);
    }

    #[test]
    fn detects_growth_only_after_consistent_samples_in_a_single_process() {
        assert_eq!(growth(&[10, 10, 10]), None);
        assert_eq!(growth(&[20, 20, 23, 26, 29, 30, 30, 30]), Some((50, true)));
        assert_eq!(growth(&[20, 20, 50, 22, 19, 20, 20, 20]), Some((0, false)));
        for n in [60, 1800, 3600, 7200] {
            assert!(limits(n, 720).is_ok());
        }
        for (n, w) in [(1, 720), (8000, 1080), (600, 100), (0, 4000)] {
            assert!(limits(n, w).is_err());
        }
    }

    #[test]
    fn counts_tiny_unnamed_or_unfocusable_controls_without_leaking_labels() {
        let nodes = vec![UiNode {
            package: "example".into(),
            bounds: [20, 40, 60, 80],
            enabled: true,
            clickable: true,
            ..Default::default()
        }];
        let screen = inspect(&nodes, "example", &[], &[]);
        assert_eq!(screen.issues(320), (1, 1, 1));
    }
}
