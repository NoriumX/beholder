use super::{some, RunContext, RunOptions};
use bh_device::CommandRunner;
use serde_json::{json, Value};
use std::path::Path;

pub(super) fn for_test(
    dir: &Path,
    test: &str,
    options: &RunOptions,
    version: &Value,
) -> RunContext {
    let mut context = RunContext::new(dir, test);
    if let Some(app) = some(&options.app) {
        context.app = Some(app.to_owned());
    }
    context.fixture = options
        .baseline
        .as_ref()
        .map(|baseline| baseline.fixture.clone());
    context.driver["version"] = version.clone();
    context.setup = options.setup_of.clone();
    context
}

pub(super) fn sqlite<'a>(options: &'a RunOptions, context: &RunContext) -> Option<&'a bh_config::LabSqlite> {
    options.sqlite.as_ref().filter(|spec| {
        context.app.as_ref() == Some(&spec.app) && bh_agent::lab::valid_app(&spec.app).is_ok()
    })
}

pub(super) fn rows(spec: &bh_config::LabSqlite, runner: &dyn CommandRunner, serial: &str) -> Result<Value, String> {
    bh_db::device_dbs::read_table_count(runner, serial, &spec.app, &spec.database, &spec.table)
        .map(|rows| rows.map_or_else(|| json!("missing"), |count| json!(count)))
        .map_err(|e| e.to_string())
}

#[derive(Debug, PartialEq)]
pub(super) struct Bundle {
    pid: u32,
    started: u64,
    digest: String,
    startup: bool,
}

pub(super) enum Boundary {
    Running,
    FirstScreen,
    ColdLaunch,
}

pub(super) fn launch_boundary(context: &RunContext, runner: &dyn CommandRunner, serial: &str) -> Boundary {
    let Some(app) = context.app.as_deref().filter(|s| bh_agent::lab::valid_app(s).is_ok()) else {
        return Boundary::FirstScreen;
    };
    let command = format!("timeout 1 run-as {app} sh -c 'test ! -e files/beholder-startup-v1 && test ! -L files/beholder-startup-v1 && echo clear'");
    if context.app_start == Some("cold") && runner.run(&["-s", serial, "shell", &command])
        .is_ok_and(|out| out.success && out.stdout.trim() == "clear")
    {
        Boundary::ColdLaunch
    } else {
        Boundary::FirstScreen
    }
}

fn bundle_command(app: &str) -> String {
    format!(
        r#"p=$(pidof {app}); rc=$?; case "$p" in "") [ "$rc" = 1 ] && echo 'process cold' ;; *[!0-9]*) ;; *)
echo 'process warm'
if m=$(timeout 1 run-as {app} head -c 128 files/beholder-bundle-v1 2>/dev/null) && [ "${{#m}}" -lt 128 ]; then
kind=bundle
if s=$(timeout 1 run-as {app} head -c 128 files/beholder-startup-v1 2>/dev/null) && [ "$m" = "$s" ]; then kind=startup-bundle; fi
t=$(run-as {app} cat /proc/$p/stat 2>/dev/null | sed 's/.*) //' | cut -d ' ' -f 20)
printf '%s %s %s %s\n' "$kind" "$p" "$t" "$m"
fi;; esac; true"#
    )
}

fn parse_bundle(output: &str) -> Option<Bundle> {
    let mut lines = output.lines().skip_while(|s| !s.starts_with("bundle ") && !s.starts_with("startup-bundle "));
    let (kind, fields) = lines.next()?.split_once(' ')?;
    let parts: Vec<_> = fields.split_ascii_whitespace().collect();
    let [pid, started, reported_pid, reported_start, digest] = parts.as_slice() else {
        return None;
    };
    if lines.next().is_some()
        || pid != reported_pid
        || started != reported_start
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    Some(Bundle {
        pid: pid.parse().ok().filter(|p| *p > 0)?,
        started: started.parse().ok().filter(|t| *t > 0)?,
        digest: digest.to_ascii_lowercase(),
        startup: kind == "startup-bundle",
    })
}

fn current_bundle(
    context: &RunContext,
    runner: &dyn CommandRunner,
    serial: &str,
) -> Option<Bundle> {
    let app = context
        .app
        .as_deref()
        .filter(|app| bh_agent::lab::valid_app(app).is_ok())?;
    runner
        .run(&["-s", serial, "shell", &bundle_command(app)])
        .ok()
        .filter(|out| out.success)
        .and_then(|out| parse_bundle(&out.stdout))
}

pub(super) fn first_screen(
    context: &RunContext,
    runner: &dyn CommandRunner,
    serial: &str,
    step: &Value,
) -> Option<Bundle> {
    if step["index"] != 2 || step["kind"] != "idle" || step["status"] != "pass" {
        return None;
    }
    current_bundle(context, runner, serial)
}

pub(super) fn confirm(
    context: &mut RunContext,
    runner: &dyn CommandRunner,
    serial: &str,
    before: Bundle,
    boundary: Boundary,
) {
    context.active_bundle = None;
    context.bundle_after_launch = None;
    let Some(after) = current_bundle(context, runner, serial) else { return };
    if before.pid != after.pid || before.started != after.started || before.digest != after.digest {
        return;
    }
    if !matches!(boundary, Boundary::Running) {
        context.bundle_after_launch = Some(after.digest.clone());
    }
    if matches!(boundary, Boundary::Running)
        || (matches!(boundary, Boundary::ColdLaunch) && before.startup && after.startup)
    {
        context.active_bundle = Some(after.digest);
    }
}

pub(super) fn apk_command(app: &str) -> String {
    format!(
        r#"a=$(pm path {app} | head -n 1); case "$a" in package:/*) sha256sum "${{a#package:}}" | cut -d " " -f1;; esac"#
    )
}

pub(super) fn observe(
    context: &mut RunContext,
    runner: &dyn CommandRunner,
    serial: &str,
) -> Option<Bundle> {
    context.app_start = None;
    context.active_bundle = None;
    context.bundle_after_launch = None;
    let mut command = String::from("wm size; wm density");
    let app = context
        .app
        .as_deref()
        .filter(|app| bh_agent::lab::valid_app(app).is_ok());
    if let Some(app) = app {
        command.push_str("; ");
        command.push_str(&apk_command(app));
        command.push_str("; ");
        command.push_str(&bundle_command(app));
    }
    let output = runner
        .run(&["-s", serial, "shell", &command])
        .ok()
        .filter(|out| out.success)?;
    let field = |label: &str| {
        output
            .stdout
            .lines()
            .rev()
            .find_map(|line| line.trim().strip_prefix(label))
    };
    let size = field("Override size: ").or_else(|| field("Physical size: "));
    let density = field("Override density: ").or_else(|| field("Physical density: "));
    let number = |s: &str| s.parse::<u32>().ok().filter(|n| *n > 0);
    if let (Some((w, h)), Some(dpi)) = (
        size.and_then(|s| s.split_once('x')),
        density.and_then(number),
    ) {
        if let (Some(width), Some(height)) = (number(w), number(h)) {
            context.layout = json!({ "width": width, "height": height, "densityDpi": dpi });
        }
    }
    if app.is_some() {
        context.app_start = match field("process ") {
            Some("cold") => Some("cold"),
            Some("warm") => Some("warm"),
            _ => None,
        };
        context.apk = output
            .stdout
            .lines()
            .take_while(|s| !s.starts_with("bundle ") && !s.starts_with("startup-bundle "))
            .find(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned);
        return parse_bundle(&output.stdout);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_device::FakeRunner;

    #[test]
    fn catalog_actions_use_the_module_app_for_sqlite_observations() {
        let options = RunOptions {
            app: Some("dev.sample".into()),
            sqlite: Some(bh_config::LabSqlite {
                app: "dev.sample".into(), database: "draft.db".into(), table: "lines".into(),
            }),
            ..Default::default()
        };
        let mut ctx = for_test(Path::new("."), "catalog/plan.yaml", &options, &Value::Null);
        assert_eq!(sqlite(&options, &ctx).unwrap().table, "lines");
        ctx.app = Some("dev.other".into());
        assert!(sqlite(&options, &ctx).is_none());
    }

    #[test]
    fn sqlite_only_counts_the_configured_app_and_preserves_missing_and_failed_reads() {
        let runner = FakeRunner::new();
        let mut ctx = RunContext::new(Path::new("."), "missing.yaml");
        let options = RunOptions {
            sqlite: Some(bh_config::LabSqlite {
                app: "dev.sample".into(), database: "draft.db".into(), table: "stages".into(),
            }),
            ..Default::default()
        };
        assert!(sqlite(&options, &ctx).is_none());
        ctx.app = Some("dev.other".into());
        assert!(sqlite(&options, &ctx).is_none());
        ctx.app = Some("dev.sample".into());
        let spec = sqlite(&options, &ctx).unwrap();
        runner.enqueue_ok("missing");
        runner.enqueue_ok("0");
        runner.enqueue_fail("run-as failed");
        assert_eq!(rows(spec, &runner, "emulator-5580").unwrap(), "missing");
        assert_eq!(rows(spec, &runner, "emulator-5580").unwrap(), 0);
        assert!(rows(spec, &runner, "emulator-5580").unwrap_err().contains("run-as failed"));
        let calls = runner.calls.lock().unwrap();
        assert!(calls.iter().all(|args| args[1] == "emulator-5580" && args[4].contains("-readonly databases/draft.db")));
    }

    #[test]
    fn accepts_only_identical_process_and_bundle_evidence_at_both_boundaries() {
        let runner = FakeRunner::new();
        let mut ctx = RunContext::new(Path::new("."), "missing.yaml");
        ctx.app = Some("dev.beholder.probe".into());
        let digest = "b".repeat(64);
        let marker = format!("bundle 42 123 42 123 {digest}");
        for invalid in [
            format!("bundle 42 123 41 123 {digest}"),
            format!("bundle 42 123 42 122 {digest}"),
            format!("{marker}\n{marker}"),
            format!("{marker}\nextra"),
            "bundle 42 123 42 123 short".into(),
        ] {
            assert!(parse_bundle(&invalid).is_none());
        }
        for after in [
            marker.clone(),
            marker.replace("123", "456"),
            marker.replace(&digest, &"c".repeat(64)),
            String::new(),
        ] {
            runner.enqueue_ok(&marker);
            let before = observe(&mut ctx, &runner, "device").unwrap();
            assert!(ctx.active_bundle.is_none());
            runner.enqueue_ok(&after);
            confirm(&mut ctx, &runner, "device", before, Boundary::Running);
            assert_eq!(
                ctx.active_bundle.as_ref(),
                (after == marker).then_some(&digest)
            );
        }
    }

    #[test]
    fn cold_start_requires_a_new_entry_receipt_and_stable_process_at_both_checks() {
        let digest = "a".repeat(64);
        let marker = format!("bundle 42 123 42 123 {digest}");
        let receipt = format!("startup-bundle 42 123 42 123 {digest}");
        let step = json!({"index":2,"kind":"idle","status":"pass"});
        for (preflight, first, end, startup, screen) in [
            ("clear", &receipt, receipt.clone(), true, true),
            ("", &receipt, receipt.clone(), false, true),
            ("clear", &marker, receipt.clone(), false, true),
            ("clear", &receipt, marker.clone(), false, true),
            ("clear", &receipt, receipt.replace("42", "43"), false, false),
            ("clear", &receipt, receipt.replace("123", "124"), false, false),
            ("clear", &receipt, receipt.replace(&digest, &"f".repeat(64)), false, false),
            ("clear", &receipt, format!("{receipt}\n{marker}"), false, false),
        ] {
            let runner = FakeRunner::new();
            let mut ctx = RunContext::new(Path::new("."), "missing.yaml");
            ctx.app = Some("dev.sample".into());
            ctx.app_start = Some("cold");
            runner.enqueue_ok(preflight);
            let start = launch_boundary(&ctx, &runner, "device");
            runner.enqueue_ok(first);
            let before = first_screen(&ctx, &runner, "device", &step).unwrap();
            runner.enqueue_ok(&end);
            confirm(&mut ctx, &runner, "device", before, start);
            assert_eq!(ctx.active_bundle.as_ref(), startup.then_some(&digest));
            assert_eq!(ctx.bundle_after_launch.as_ref(), screen.then_some(&digest));
        }
    }

    #[test]
    fn cold_launch_verifies_the_first_idle_screen_without_claiming_startup() {
        let runner = FakeRunner::new();
        let mut ctx = RunContext::new(Path::new("."), "missing.yaml");
        ctx.app = Some("dev.sample".into());
        let digest = "e".repeat(64);
        let marker = format!("bundle 42 123 42 123 {digest}");
        for (index, kind, status) in [(0, "launch", "pass"), (2, "tap", "pass"), (2, "idle", "fail"), (5, "idle", "pass")] {
            let step = json!({"index":index,"kind":kind,"status":status});
            assert!(first_screen(&ctx, &runner, "device", &step).is_none());
        }
        assert!(runner.calls.lock().unwrap().is_empty());
        let step = json!({"index":2,"kind":"idle","status":"pass"});
        for end in [marker.clone(), marker.replace("123", "456"), String::new()] {
            runner.enqueue_ok(&marker);
            let first = first_screen(&ctx, &runner, "device", &step).unwrap();
            runner.enqueue_ok(&end);
            confirm(&mut ctx, &runner, "device", first, Boundary::FirstScreen);
            assert_eq!(ctx.bundle_after_launch.as_ref(), (end == marker).then_some(&digest));
            assert!(ctx.active_bundle.is_none());
        }
    }

    #[test]
    fn records_the_installed_base_and_effective_layout_on_the_selected_device() {
        let runner = FakeRunner::new();
        let hash = "a".repeat(64);
        runner.enqueue_ok(&format!("Physical size: 1080x2400\nOverride size: 824x1830\nPhysical density: 420\nOverride density: 320\n{hash}\n"));
        let options = RunOptions {
            app: Some("dev.beholder.probe".into()),
            ..Default::default()
        };
        let mut context = for_test(Path::new("."), "missing.yaml", &options, &json!("0.38.0"));
        observe(&mut context, &runner, "emulator-5580");
        let calls = runner.calls.lock().unwrap();
        assert_eq!(&calls[0][..3], &["-s", "emulator-5580", "shell"]);
        assert!(calls[0][3].contains("pm path dev.beholder.probe"));
        assert_eq!(context.apk, Some(hash));
        assert_eq!(
            context.layout,
            json!({ "width": 824, "height": 1830, "densityDpi": 320 })
        );
        assert_eq!(
            context.driver,
            json!({ "name": "argent", "version": "0.38.0" })
        );
        let report = json!(context);
        assert!(report.get("app").is_none());
        for key in ["activeBundle", "testRevision", "fixture"] {
            assert_eq!(report.get(key), Some(&Value::Null));
        }
    }

    #[test]
    fn start_state_uses_the_process_before_the_driver_and_never_guesses_from_a_missing_bundle() {
        let runner = FakeRunner::new();
        let mut ctx = RunContext::new(Path::new("."), "missing.yaml");
        ctx.app = Some("dev.sample".into());
        for (output, expected) in [("process warm", Some("warm")), ("process cold", Some("cold")), ("", None)] {
            runner.enqueue_ok(output);
            assert!(observe(&mut ctx, &runner, "device").is_none());
            assert_eq!(ctx.app_start, expected);
        }
    }

    #[test]
    fn invalid_packages_and_missing_device_evidence_remain_unknown() {
        let runner = FakeRunner::new();
        runner.enqueue_ok("Physical size: 1080x2400\nPhysical density: 420\n");
        let options = RunOptions {
            app: Some("bad; echo secret".into()),
            ..Default::default()
        };
        let mut context = for_test(Path::new("."), "../test.yaml", &options, &Value::Null);
        observe(&mut context, &runner, "device");
        assert_eq!(runner.calls.lock().unwrap()[0][3], "wm size; wm density");
        assert_eq!(context.layout["width"], 1080);
        assert!(context.apk.is_none());
        let mut other = RunContext::new(Path::new("."), "missing.yaml");
        runner.enqueue_fail("device offline");
        observe(&mut other, &runner, "device");
        assert!(other.layout.is_null());
    }
}
