use super::*;

const MAX_DEVICES: usize = 4;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    environment: String,
    #[serde(default)]
    profile: String,
    apk: Option<String>,
}

struct Waiting {
    index: usize,
    column: Column,
    avd: Option<String>,
}

#[derive(Debug, PartialEq)]
enum Device {
    Running(String),
    Boot(String),
}

fn next_wave(waiting: &[Waiting], running: &[(String, String)]) -> Vec<(usize, Device)> {
    waiting.iter().map(|w| wave_of(waiting, &w.column.environment, running)).find(|wave| !wave.is_empty()).unwrap_or_default()
}

fn wave_of(waiting: &[Waiting], environment: &str, running: &[(String, String)]) -> Vec<(usize, Device)> {
    let together = || waiting.iter().filter(|w| w.column.environment == environment);
    let mut wave: Vec<(usize, Device)> = Vec::new();
    let mut used: Vec<&str> = Vec::new();
    let mut booting: Vec<&str> = Vec::new();
    for item in together().filter(|w| w.avd.is_some()).chain(together().filter(|w| w.avd.is_none())) {
        if wave.len() == MAX_DEVICES {
            break;
        }
        let free = |fits: &dyn Fn(&str) -> bool| running.iter().find(|(serial, name)| !used.contains(&serial.as_str()) && fits(name));
        let found = match item.avd.as_deref() {
            Some(avd) => free(&|name| name == avd).or_else(|| free(&|name| same_avd(name, avd))),
            None => free(&|_| true),
        };
        match (found, item.avd.as_deref()) {
            (Some((serial, _)), _) => {
                used.push(serial);
                wave.push((item.index, Device::Running(serial.clone())));
            }
            (None, Some(avd)) if !booting.contains(&avd) && !running.iter().any(|(_, name)| same_avd(name, avd)) => {
                booting.push(avd);
                wave.push((item.index, Device::Boot(avd.to_string())));
            }
            _ => {}
        }
    }
    wave.sort_by_key(|(index, _)| *index);
    wave
}

fn expand(dir: &Path, tests: &[String]) -> Result<Vec<String>, String> {
    let mut scenarios: Vec<String> = Vec::new();
    for test in tests {
        let found = if test.starts_with("suites/") { bh_agent::lab_suite::scenarios(dir, test)? } else { vec![test.clone()] };
        for scenario in found {
            if !scenarios.contains(&scenario) {
                scenarios.push(scenario);
            }
        }
    }
    (!scenarios.is_empty()).then_some(scenarios).ok_or("These tests are empty. Add a test first.".into())
}

fn plan_column(dir: &Path, tests: &[String], column: &Column, serial: Option<String>) -> Result<Plan, String> {
    for suite in tests.iter().filter(|file| file.starts_with("suites/")) {
        protect_suite(dir, suite, Some(&column.environment), None, false)?;
    }
    plan_run(dir, RunRequest {
        matrices: Some(expand(dir, tests)?),
        serial,
        environment: Some(column.environment.clone()),
        profile: Some(column.profile.clone()),
        options: some(&column.apk).map(|apk| json!({ "apk": apk })),
        ..Default::default()
    })
}

fn running_emulators(runner: &Arc<RealRunner>) -> Vec<(String, String)> {
    let devices = bh_device::AdbScanner::new(runner.as_ref()).list().unwrap_or_default();
    devices.into_iter()
        .filter(|d| d.is_emulator && d.state == DeviceState::Online)
        .filter_map(|d| crate::commands::emu_avd_name(runner, &d.serial).map(|name| (d.serial, name)))
        .collect()
}

fn mark(store: &AgentStore, index: usize, change: Value) {
    store.update_lab_queue(|queue| {
        for (key, value) in change.as_object().into_iter().flatten() {
            queue["columns"][index][key] = value.clone();
        }
    });
}

fn finish(store: &AgentStore, index: usize, error: Option<String>) {
    mark(store, index, json!({ "state": "done", "error": error }));
}

fn run_error(store: &AgentStore, serial: &str) -> Option<String> {
    store.lab_run_list().iter()
        .find(|run| run["serial"] == serial && run["done"] == true && run["stopped"] != true)
        .and_then(|run| run["error"].as_str().map(str::to_owned))
}

fn finish_each(store: &AgentStore, threads: Vec<std::thread::JoinHandle<()>>, ran: Vec<(usize, String)>) {
    std::thread::scope(|scope| {
        for (thread, (index, serial)) in threads.into_iter().zip(ran) {
            scope.spawn(move || {
                let _ = thread.join();
                finish(store, index, run_error(store, &serial));
            });
        }
    });
}

fn work(app: &tauri::AppHandle, store: &Arc<AgentStore>, dir: &Path, tests: &[String], mut waiting: Vec<Waiting>) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("app state is not ready")?;
    let runner = tauri::async_runtime::block_on(state.get_runner()).map_err(|e| e.to_string())?;
    while !waiting.is_empty() && !store.lab_queue_stopped() {
        let wave = next_wave(&waiting, &running_emulators(&runner));
        if wave.is_empty() {
            return Err("No emulator is running. Start one or choose one in the profile.".into());
        }
        let mut started = Vec::new();
        for (index, device) in wave {
            let at = waiting.iter().position(|w| w.index == index).ok_or("the queue changed")?;
            let item = waiting.remove(at);
            let serial = match device {
                Device::Running(serial) => Ok(serial),
                Device::Boot(avd) => {
                    mark(store, index, json!({ "state": "starting" }));
                    boot_avd(app, &|| store.lab_queue_stopped(), &runner, &avd)
                }
            };
            if store.lab_queue_stopped() {
                return Ok(());
            }
            match serial.and_then(|serial| Ok((plan_column(dir, tests, &item.column, Some(serial.clone()))?, serial))) {
                Ok((mut plan, serial)) => {
                    plan.base.avd = None;
                    mark(store, index, json!({ "state": "running", "serial": serial, "total": plan.jobs.len() }));
                    started.push((index, serial, plan));
                }
                Err(error) => finish(store, index, Some(error)),
            }
        }
        if started.is_empty() {
            continue;
        }
        let (ran, plans): (Vec<(usize, String)>, Vec<Plan>) = started.into_iter().map(|(index, serial, plan)| ((index, serial), plan)).unzip();
        match tauri::async_runtime::block_on(begin(app.clone(), &state, store.clone(), dir.to_path_buf(), plans)) {
            Ok(threads) => {
                if store.lab_queue_stopped() {
                    store.stop_lab_runs(None)?.into_iter().for_each(bh_agent::lab::stop);
                }
                finish_each(store, threads, ran);
            }
            Err(error) => ran.into_iter().for_each(|(index, _)| finish(store, index, Some(error.clone()))),
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn lab_run_columns(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    agent: State<'_, AgentState>,
    tests: Vec<String>,
    columns: Vec<Column>,
) -> Result<(), String> {
    let store = agent.store.clone();
    let dir = lab_dir(&store)?;
    if columns.is_empty() {
        return Err("Choose at least one environment and one profile.".into());
    }
    let mut waiting = Vec::new();
    let mut listed = Vec::new();
    for (index, column) in columns.into_iter().enumerate() {
        let plan = plan_column(&dir, &tests, &column, None)?;
        if plan.running["exclusive"] == true {
            return Err("These tests need the whole app to themselves. Run them from the Library.".into());
        }
        ready(&app, &state, &plan).await?;
        let avd = some(&plan.base.avd).map(str::to_owned);
        listed.push(json!({
            "environment": column.environment, "profile": column.profile, "avd": avd, "state": "waiting", "total": plan.jobs.len()
        }));
        waiting.push(Waiting { index, column, avd });
    }
    store.start_lab_queue(json!({ "startedAt": now_ms(), "tests": tests, "columns": listed }))?;
    std::thread::spawn(move || {
        let outcome = guarded(|| work(&app, &store, &dir, &tests, waiting));
        store.update_lab_queue(|queue| {
            queue["done"] = json!(true);
            queue["endedAt"] = json!(now_ms());
            if let (Err(error), false) = (outcome, queue["stopped"] == true) {
                queue["error"] = json!(error);
            }
        });
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(items: &[(&str, Option<&str>)]) -> Vec<Waiting> {
        items.iter().enumerate().map(|(index, (environment, avd))| Waiting {
            index,
            column: Column { environment: environment.to_string(), ..Default::default() },
            avd: avd.map(String::from),
        }).collect()
    }

    fn on(serial: &str) -> Device {
        Device::Running(serial.into())
    }

    fn up(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(serial, name)| (serial.to_string(), name.to_string())).collect()
    }

    #[test]
    fn profiles_on_different_emulators_run_at_the_same_time() {
        let list = waiting(&[("qa", Some("Phone")), ("qa", Some("Tablet")), ("clean", Some("Fold"))]);
        let running = up(&[("emulator-5554", "Tablet")]);
        assert_eq!(next_wave(&list, &running), [(0, Device::Boot("Phone".into())), (1, on("emulator-5554"))]);
        assert_eq!(next_wave(&list[2..], &running), [(2, Device::Boot("Fold".into()))]);
        assert!(next_wave(&[], &running).is_empty());
    }

    #[test]
    fn profiles_on_the_same_emulator_take_turns_unless_a_copy_is_running() {
        let list = waiting(&[("qa", Some("Phone")), ("qa", Some("Phone"))]);
        assert_eq!(next_wave(&list, &[]), [(0, Device::Boot("Phone".into()))]);
        assert_eq!(next_wave(&list, &up(&[("emulator-5554", "Phone")])), [(0, on("emulator-5554"))]);
        let copies = up(&[("emulator-5556", "Phone_2"), ("emulator-5554", "Phone")]);
        assert_eq!(next_wave(&list, &copies), [(0, on("emulator-5554")), (1, on("emulator-5556"))]);
    }

    #[test]
    fn any_emulator_takes_a_running_one_that_nobody_named() {
        let list = waiting(&[("qa", None), ("qa", Some("Phone")), ("qa", None)]);
        let running = up(&[("emulator-5554", "Phone"), ("emulator-5556", "Tablet")]);
        assert_eq!(next_wave(&list, &running), [(0, on("emulator-5556")), (1, on("emulator-5554"))]);
        assert!(next_wave(&waiting(&[("qa", None)]), &[]).is_empty());
        assert_eq!(next_wave(&waiting(&[("qa", None), ("clean", Some("Fold"))]), &[]), [(1, Device::Boot("Fold".into()))]);
    }

    #[test]
    fn a_wave_uses_at_most_four_emulators() {
        let list = waiting(&[("qa", Some("A")), ("qa", Some("B")), ("qa", Some("C")), ("qa", Some("D")), ("qa", Some("E"))]);
        assert_eq!(next_wave(&list, &[]).len(), MAX_DEVICES);
    }

    #[test]
    fn a_column_is_done_when_its_own_tests_end() {
        let store = AgentStore::new(Default::default());
        store.start_lab_queue(json!({ "columns": [{ "state": "running" }, { "state": "running" }] })).unwrap();
        let states = || {
            let mut seen = Vec::new();
            store.update_lab_queue(|queue| seen = queue["columns"].as_array().unwrap().iter().map(|c| c["state"].as_str().unwrap().to_string()).collect());
            seen
        };
        let (release, held) = std::sync::mpsc::channel::<()>();
        let slow = std::thread::spawn(move || { let _ = held.recv(); });
        let fast = std::thread::spawn(|| {});
        std::thread::scope(|scope| {
            scope.spawn(|| finish_each(&store, vec![slow, fast], vec![(0, "emulator-5554".into()), (1, "emulator-5556".into())]));
            let start = std::time::Instant::now();
            while states()[1] != "done" && start.elapsed() < std::time::Duration::from_secs(3) {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let early = states();
            release.send(()).unwrap();
            assert_eq!(early, ["running", "done"]);
        });
        assert_eq!(states(), ["done", "done"]);
    }

    #[test]
    fn queued_suites_keep_local_only_before_expansion() {
        let dir = super::super::tests::suite_dir("queue-local", "tests: [a]\n");
        for folder in ["suites", "environments"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        std::fs::write(dir.join("suites/sample.toml"), "scenarios=['.argent/e2e/app/flow']\nenvironment='local'").unwrap();
        std::fs::write(dir.join("environments/local.toml"), "app='dev.sample'\n[guard]\nlocal_only=true").unwrap();
        let files = ["suites/sample.toml".into()];
        let plan = |name: &str| plan_column(&dir, &files, &Column { environment: name.into(), ..Default::default() }, None);
        assert!(plan("local").unwrap().base.guard.local_only);
        assert!(plan("").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn suites_and_tests_become_one_list_without_repeats() {
        let dir = std::env::temp_dir().join(format!("bh-lab-queue-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("suites")).unwrap();
        std::fs::write(dir.join("suites/cart.toml"), "scenarios = ['a.yaml', 'b.yaml']").unwrap();
        std::fs::write(dir.join("suites/empty.toml"), "").unwrap();
        let all = expand(&dir, &["suites/cart.toml".into(), "b.yaml".into(), "c.yaml".into()]).unwrap();
        assert_eq!(all, ["a.yaml", "b.yaml", "c.yaml"]);
        assert!(expand(&dir, &["suites/empty.toml".into()]).is_err());
        assert!(expand(&dir, &["suites/gone.toml".into()]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
