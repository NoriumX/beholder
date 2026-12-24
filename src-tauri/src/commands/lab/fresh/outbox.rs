use super::{CommandRunner, Duration, Install, Instant, Value, json, verify_device};
use bh_agent::lab_catalog::Outbox;
use bh_proxy::RequestGuard;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};

pub(in crate::commands::lab) struct Audit<'a> {
    install: &'a Install,
    spec: &'a Outbox,
    runner: &'a dyn CommandRunner,
    serial: &'a str,
    guard: &'a RequestGuard,
    before: Option<u64>,
    during: Option<u64>,
    relaunched: bool,
    error: Option<String>,
}

impl Install {
    pub(in crate::commands::lab) fn outbox<'a>(
        &'a self, runner: &'a dyn CommandRunner, serial: &'a str, guard: &'a RequestGuard,
    ) -> Option<Audit<'a>> {
        Some(Audit {
            install: self, spec: self.spec.outbox.as_ref()?, runner, serial, guard,
            before: None, during: None, relaunched: false, error: None,
        })
    }
}

impl Audit<'_> {
    pub(super) fn read(&self) -> Result<Option<u64>, String> {
        verify_device(self.runner, self.serial, &self.install.spec.avd, &self.install.instance)?;
        bh_db::device_dbs::read_table_count(
            self.runner, self.serial, &self.install.package, &self.spec.database, &self.spec.table,
        ).map_err(|e| e.to_string())
    }

    pub fn observe<T>(&mut self, drive: impl FnOnce() -> T) -> T {
        std::thread::scope(|scope| {
            let (done, stop) = mpsc::channel();
            scope.spawn(move || self.error = self.sample(stop).err());
            let result = drive();
            drop(done);
            result
        })
    }

    pub(super) fn initial(&self, stop: &Receiver<()>) -> Result<Option<u64>, String> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let missing = format!("no such table: {}", self.spec.table);
        loop {
            match self.read() {
                Err(error) if error.trim_end().ends_with(&missing) && Instant::now() < deadline => {
                    if !matches!(stop.recv_timeout(Duration::from_millis(120)), Err(RecvTimeoutError::Timeout))
                        || self.guard.simulation_started() {
                        return Err(error);
                    }
                }
                result => return result,
            }
        }
    }

    fn sample(&mut self, stop: Receiver<()>) -> Result<(), String> {
        while matches!(stop.recv_timeout(Duration::from_millis(120)), Err(RecvTimeoutError::Timeout)) {
            if self.guard.simulation_status().is_some() {
                break;
            }
            if self.guard.simulation_started() {
                let count = self.read()?;
                if self.guard.simulation_status().is_none() {
                    self.during = count;
                }
                break;
            }
            if self.before.is_none() {
                let count = self.initial(&stop)?;
                if !self.guard.simulation_started() {
                    self.before = count;
                }
            }
        }
        if self.spec.restart_client {
            if self.before != Some(0) || self.during != Some(1) {
                return Err("Expected an empty outbox and one pending row before restart.".into());
            }
            while matches!(stop.recv_timeout(Duration::from_millis(100)), Err(RecvTimeoutError::Timeout)) {
                if self.guard.lookup_interrupted() {
                    self.relaunch()?;
                    self.relaunched = true;
                    return Ok(());
                }
            }
            return Err("The run ended before the interrupted status lookup and client restart.".into());
        }
        Ok(())
    }

    pub(super) fn relaunch(&self) -> Result<(), String> {
        let package = self.install.package.as_str();
        let verify = || verify_device(self.runner, self.serial, &self.install.spec.avd, &self.install.instance);
        let adb = |args: &[&str]| super::adb(self.runner, self.serial, args);
        let pid = || adb(&["shell", "pidof", package]);
        verify()?;
        let old = pid()?;
        if old.trim().parse::<u32>().is_err() {
            return Err(format!("Expected one app process. adb shell pidof {package}: {old}"));
        }
        adb(&["shell", "am", "force-stop", package])?;
        let rows = self.read()?;
        if rows != Some(1) {
            return Err(format!("Expected one pending row while the app was stopped. Observed {rows:?}"));
        }
        let resolved = adb(&["shell", "cmd", "package", "resolve-activity", "--brief",
            "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", "-p", package])?;
        let component = resolved.lines().last().map(str::trim).unwrap_or_default();
        if !component.split_once('/').is_some_and(|(owner, activity)| owner == package
            && !activity.is_empty() && activity.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))) {
            return Err(format!("Expected a launcher for {package}. adb shell cmd package resolve-activity: {resolved}"));
        }
        verify()?;
        let output = adb(&["shell", "am", "start", "-W", "-n", component])?;
        let new = pid()?;
        if !output.lines().any(|s| s.trim() == "Status: ok") || new.trim().parse::<u32>().is_err() || new.trim() == old.trim() {
            return Err(format!("Expected a new app process. adb shell am start: {output} adb shell pidof {package}: {new}"));
        }
        Ok(())
    }

    fn after_response(&self) -> Result<Option<u64>, String> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let count = if self.guard.simulation_status().is_some() { self.read()? } else { None };
            if count == Some(0) || Instant::now() >= deadline || !self.guard.simulation_started() {
                return Ok(count);
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    pub fn finish(self, report: &mut Value) {
        let (after, error) = match self.error {
            Some(error) => (None, Some(error)),
            None => match self.after_response() {
                Ok(count) => (count, None),
                Err(error) => (None, Some(error)),
            },
        };
        annotate(report, self.before, self.during, after, error);
        if self.spec.restart_client {
            report["androidOutbox"]["relaunched"] = json!(self.relaunched);
        }
    }
}

fn annotate(report: &mut Value, before: Option<u64>, during: Option<u64>, after: Option<u64>, error: Option<String>) {
    let error = error.or_else(|| match (before, during, after) {
        (Some(0), Some(1), Some(0)) => None,
        (Some(_), Some(_), Some(_)) => Some("Expected 0, 1 and 0 pending rows in the Android outbox.".into()),
        _ => Some("Incomplete Android outbox readings. Check the table and delay the simulated response.".into()),
    });
    report["androidOutbox"] = json!({
        "before": before, "during": during, "after": after, "verified": error.is_none(), "error": error,
    });
    if let Some(reason) = error {
        *report = super::super::catalog::failed_report(report.take(), "outbox", &reason);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_empty_pending_empty_cycle_verifies_the_outbox() {
        for (before, during, after, verified) in [
            (Some(0), Some(1), Some(0), true),
            (None, Some(1), Some(0), false),
            (Some(0), None, Some(0), false),
            (Some(0), Some(1), None, false),
            (Some(1), Some(1), Some(0), false),
            (Some(0), Some(0), Some(0), false),
            (Some(0), Some(2), Some(0), false),
            (Some(0), Some(1), Some(1), false),
        ] {
            let mut report = json!({"ok":true, "steps":[], "baseline":{"simulation":{"verified":true}}});
            annotate(&mut report, before, during, after, None);
            assert_eq!(report["androidOutbox"]["verified"], verified);
            assert_eq!(report["ok"], verified);
            assert_eq!(report["baseline"]["simulation"]["verified"], true);
            if !verified {
                assert_eq!(report["steps"][0]["kind"], "outbox");
            }
        }
    }
}
