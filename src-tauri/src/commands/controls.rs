use super::{apks, capture, console, db, devices, doctor, host_rules, lab, routes};
use crate::state::{AgentState, AppState, ConsoleState};
use bh_agent::tools::Action;
use bh_device::ApkInstaller;
use serde_json::{json, Value};
use std::path::Path;
use tauri::{Emitter, Listener, Manager};

struct ReportWindow(tokio::sync::watch::Receiver<bool>);

impl ReportWindow {
    async fn ready(&self) -> Result<(), String> {
        let mut ready = self.0.clone();
        tokio::time::timeout(std::time::Duration::from_secs(10), ready.wait_for(|v| *v))
            .await.map_err(|_| "Beholder is still starting. Open Beholder and retry.")?
            .map_err(|_| "Beholder window closed.")?;
        Ok(())
    }
}

const MOCKS_FILE: &str = "mocks.json";

pub(super) fn change_mocks<T>(app: &tauri::AppHandle, state: &AppState, change: impl FnOnce(&mut Vec<bh_proxy::ActiveMock>) -> Result<T, String>) -> Result<T, String> {
    let path = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join(MOCKS_FILE);
    let mut table = state.routes.write().map_err(|e| e.to_string())?;
    let result = change(&mut table.mocks)?;
    bh_proxy::mocks::save(&path, &table.mocks).map_err(|e| format!("The change is active until Beholder quits, but {e}"))?;
    Ok(result)
}

pub fn connect(app: &tauri::AppHandle) {
    let (ready, window) = tokio::sync::watch::channel(false);
    app.manage(ReportWindow(window));
    app.listen("agent-report-ready", move |_| {
        ready.send_replace(true);
    });
    app.manage(lab::catalog::Proposals::default());
    let handle = app.clone();
    let Ok(dir) = app.path().app_local_data_dir() else {
        return;
    };
    app.state::<AppState>().routes.write().unwrap_or_else(|e| e.into_inner()).mocks = bh_proxy::mocks::load(&dir.join(MOCKS_FILE));
    let store = &app.state::<AgentState>().store;
    store.bridge.connect(
        move || {
            bh_config::load(&dir)
                .ok()
                .filter(|c| c.agent.enabled)
                .map(|c| c.agent.controls)
                .unwrap_or_default()
        },
        move |action, args| {
            let result = tauri::async_runtime::block_on(execute(&handle, action, args))?;
            let resource = match action {
                Action::LabPropose
                | Action::LabSuggest
                | Action::LabRepair
                | Action::LabTest
                | Action::LabMatrix
                | Action::LabRows
                | Action::LabSuite
                | Action::LabSaveSuite => Some("lab"),
                Action::CreateAvd | Action::CopyAvd | Action::LaunchAvd => Some("avds"),
                Action::HostSet => Some("host-rules"),
                Action::RoutesReload => Some("routes"),
                Action::ApkInstall => Some("console-apps"),
                Action::MockSet | Action::MockEnable | Action::MockRemove => Some("mocks"),
                _ => None,
            };
            if let Some(key) = resource {
                let _ = handle.emit("agent-changed", key);
            }
            Ok(result)
        },
    );
}

fn apk_path(dir: &Path, name: &str) -> Result<String, String> {
    let path = Path::new(name);
    if path.file_name().and_then(|n| n.to_str()) != Some(name)
        || path.extension().and_then(|e| e.to_str()) != Some("apk")
    {
        return Err("Choose a local APK filename".into());
    }
    let file = dir.join(path);
    if file.is_symlink() || !file.is_file() {
        return Err("APK is missing or is a symbolic link".into());
    }
    Ok(file.display().to_string())
}

async fn desktop_report(app: &tauri::AppHandle, area: &str, kind: &str, args: Value) -> Result<Value, String> {
    app.state::<ReportWindow>().ready().await?;
    let reply = format!("{area}-report-{}", bh_agent::generate_token());
    let (send, receive) = tokio::sync::oneshot::channel();
    let listener = app.once(reply.clone(), move |e| {
        let _ = send.send(serde_json::from_str::<Value>(e.payload()).ok());
    });
    let result = async {
        app.emit_to("main", "agent-report", json!({"area":area,"kind":kind,"args":args,"reply":reply}))
            .map_err(|_| "Beholder window is unavailable")?;
        let answer = tokio::time::timeout(std::time::Duration::from_secs(15), receive)
            .await.map_err(|_| "Desktop report timed out. Open Beholder and retry.")?
            .ok().flatten().ok_or("Invalid desktop report response")?;
        if let Some(error) = answer["error"].as_str() {
            return Err(error.to_owned());
        }
        answer.get("report").cloned().ok_or_else(|| "No desktop report returned".into())
    }.await;
    app.unlisten(listener);
    result
}

async fn execute(app: &tauri::AppHandle, op: Action, args: Value) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let agent = app.state::<AgentState>();
    let store = &agent.store;
    let serial = args["serial"].as_str().unwrap_or_default();
    let text = |key: &str| -> String { args[key].as_str().unwrap_or_default().into() };
    let package = args["pkg"].as_str().map(str::to_owned);
    let enabled = || args["enabled"].as_bool().ok_or("missing boolean enabled");
    let name = || text("name");
    if !serial.is_empty()
        && (serial.starts_with('-')
            || !serial
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:-[]".contains(&b)))
    {
        return Err("Invalid device serial".into());
    }
    if matches!(
        op,
        Action::LabTest
            | Action::LabMatrix
            | Action::LabRows
            | Action::LabSuite
            | Action::LabSaveSuite
            | Action::HostSet
            | Action::RouteSet
            | Action::RoutesReload
            | Action::MockSet
            | Action::MockEnable
            | Action::MockRemove
    ) && store.active_lab_runs() != 0
    {
        return Err("Wait for active Lab runs to finish before changing this resource.".into());
    }
    if matches!(op, Action::ApkInstall | Action::Apply) && store.device_busy(serial) {
        return Err("A Lab run is using the selected device.".into());
    }
    match op {
        Action::Devices => {
            let mut list = json!(devices::list_devices(state).await?);
            for item in list.as_array_mut().into_iter().flatten() {
                item["lab_busy"] =
                    json!(store.device_busy(item["serial"].as_str().unwrap_or_default()));
            }
            let console = app.state::<ConsoleState>();
            let logcat = console
                .session
                .lock()
                .await
                .as_ref()
                .map(|s| s.serial.clone());
            Ok(json!({"devices":list,"logcat":logcat}))
        }
        Action::Apps => Ok(json!(console::console_apps(state, serial.into()).await?)),
        Action::Avds => {
            let mut result = json!({"emulators":devices::list_avds(state).await?, "launch_slots":devices::emulator_launch_slots().await});
            if args["provisioning"] == true {
                result["images"] = json!(devices::list_images(Some(true)).await?);
                result["profiles"] = json!(devices::list_device_profiles().await?);
            }
            Ok(result)
        }
        Action::CreateAvd => {
            let image = text("image");
            let profile = text("profile");
            if !devices::list_images(Some(true))
                .await?
                .iter()
                .any(|entry| entry.pkg == image)
                || !devices::list_device_profiles().await?.contains(&profile)
            {
                return Err("Choose an installed image and profile from beholder_emulators with provisioning=true".into());
            }
            devices::create_avd(name(), image, profile).await?;
            Ok(json!({"created":name()}))
        }
        Action::LaunchAvd | Action::CopyAvd => {
            let avd = devices::list_avds(state.clone())
                .await?
                .into_iter()
                .find(|a| a.name == name())
                .ok_or("Unknown emulator name")?;
            if avd.running {
                return Err("This emulator is already running".into());
            }
            if op == Action::CopyAvd {
                Ok(json!({"created":devices::duplicate_avd(state,avd.name).await?}))
            } else {
                devices::launch_avd(app.clone(), avd.name).await?;
                Ok(json!({"launching":name()}))
            }
        }
        Action::Health => Ok(json!(capture::capture_health(state, app.clone(), Some(serial.to_string()).filter(|s| !s.is_empty())).await?)),
        Action::StartCapture | Action::StopCapture => {
            if let Some(pkg) = package.as_deref() {
                bh_agent::lab::valid_app(pkg)?;
            }
            let port =
                capture::agent_capture(app, serial, op == Action::StartCapture, package).await?;
            Ok(json!({"serial":serial,"port":port,"capture":port.is_some()}))
        }
        Action::StartConsole | Action::StopConsole => {
            let log = app.state::<ConsoleState>();
            if op == Action::StartConsole {
                console::start(&state, &log, serial.into(), vec![], false).await?;
            } else {
                let mut session = log.session.lock().await;
                if !session.as_ref().is_some_and(|s| s.serial == serial) {
                    return Err("The selected device is not streaming logs".into());
                }
                if let Some(handle) = session.take() {
                    handle.stop();
                }
            }
            let event = json!({"serial":serial,"running":op==Action::StartConsole});
            let _ = app.emit("agent-console", &event);
            Ok(event)
        }
        Action::Routes | Action::RoutesReload => {
            let routes = if op == Action::RoutesReload {
                if state.route_leases.lock().map_err(|e| e.to_string())?.holders() != 0 {
                    return Err("Lab is managing these routes".into());
                }
                routes::reload_routes(state, app.clone()).await?
            } else {
                routes::list_routes(state, app.clone()).await?
            };
            Ok(json!(routes.iter().flat_map(|f| &f.routes).map(|r|json!({"key":r.key,"id":r.id,"enabled":r.enabled,"host":r.host,"path_prefix":r.path_prefix})).collect::<Vec<_>>()))
        }
        Action::RouteSet => {
            let key = text("key");
            let enabled = enabled()?;
            {
                let leases = state.route_leases.lock().map_err(|e| e.to_string())?;
                if leases.holders() != 0 {
                    return Err("Lab is managing these routes".into());
                }
                let mut table = state.routes.write().map_err(|e| e.to_string())?;
                let route = table
                    .routes
                    .iter()
                    .find(|r| r.key == key)
                    .ok_or("Unknown route key")?;
                if enabled {
                    if let Some(other) = table.routes.iter().find(|r| {
                        r.key != key
                            && table.enabled.contains(&r.key)
                            && r.matcher
                                .host
                                .as_deref()
                                .unwrap_or_default()
                                .eq_ignore_ascii_case(
                                    route.matcher.host.as_deref().unwrap_or_default(),
                                )
                            && r.matcher
                                .path_prefix
                                .eq_ignore_ascii_case(&route.matcher.path_prefix)
                    }) {
                        return Err(format!(
                            "Disable {} first. It uses the same host and prefix.",
                            other.key
                        ));
                    }
                    table.enabled.insert(key.clone());
                } else {
                    table.enabled.remove(&key);
                }
            }
            let event = json!({"key":key,"enabled":enabled});
            let _ = app.emit("agent-route", &event);
            Ok(event)
        }
        Action::Mocks => Ok(bh_proxy::mocks::list(&state.routes.read().map_err(|e| e.to_string())?.mocks)),
        Action::MockSet => {
            let mut mock: bh_proxy::Mock = serde_json::from_value(args).map_err(|e| e.to_string())?;
            mock.method = mock.method.to_ascii_uppercase();
            let event = json!({"id":mock.id,"enabled":mock.enabled});
            change_mocks(app, &state, |mocks| bh_proxy::mocks::put(mocks, mock))?;
            Ok(event)
        }
        Action::MockEnable => {
            let (id, enabled) = (text("id"), enabled()?);
            change_mocks(app, &state, |mocks| bh_proxy::mocks::set_enabled(mocks, &id, enabled))?;
            Ok(json!({"id":id,"enabled":enabled}))
        }
        Action::MockRemove => {
            let removed = change_mocks(app, &state, |mocks| Ok(bh_proxy::mocks::remove(mocks, args["id"].as_str())))?;
            Ok(json!({"removed":removed}))
        }
        Action::Hosts => Ok(json!(host_rules::host_rules(app.clone(), state).await?)),
        Action::HostSet => {
            let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
            let host = text("host");
            let enabled = enabled()?;
            let mut found = false;
            let (config, changed) = bh_config::update(&dir, |cfg| {
                if let Some(rule) = cfg.proxy.rules.iter_mut().find(|r| r.host == host) {
                    rule.enabled = enabled;
                    found = true;
                }
            })
            .map_err(|e| e.to_string())?;
            if !found {
                return Err("Unknown host rule".into());
            }
            state.apply_host_rules(&config.proxy);
            if changed {
                let _ = app.emit("config-changed", &config);
            }
            Ok(json!({"host":host,"enabled":enabled}))
        }
        Action::Apks => Ok(json!(apks::list_local_apks(app.clone())
            .await?
            .into_iter()
            .filter(|f| f.name.ends_with(".apk"))
            .map(|f| json!({"name":f.name,"size_bytes":f.size_bytes}))
            .collect::<Vec<_>>())),
        Action::ApkInstall => {
            let path = apk_path(&crate::apks::resolve_apks_dir(app)?, &name())?;
            let runner = state.get_runner().await.map_err(|e| e.to_string())?;
            bh_device::AdbDevice::new(runner.as_ref(), serial)
                .install_apk(&path)
                .map_err(|e| e.to_string())?;
            Ok(json!({"installed":name(),"serial":serial}))
        }
        Action::Doctor if serial.is_empty() => Ok(json!(doctor::run_host_doctor().await?)),
        Action::Doctor => Ok(json!(
            doctor::run_doctor(state, app.clone(), serial.into()).await?
        )),
        Action::Act => bh_agent::act::execute(store, args),
        Action::MetricReport(kind) => desktop_report(app, "metrics", kind, args).await,
        Action::LabCoverage => desktop_report(app, "lab", "coverage", args).await,
        Action::LabCompare => desktop_report(app, "lab", "compare", args).await,
        Action::LabAudit => desktop_report(app, "lab", "audit", args).await,
        Action::LabDiagnose => desktop_report(app, "lab", "diagnose", args).await,
        Action::LabImpact => desktop_report(app, "lab", "impact", args).await,
        Action::LabRepository => desktop_report(app, "lab", "repository", args).await,
        Action::LabRepair => {
            let root = store.lab_path().ok_or("Configure [lab].dir first")?;
            let source = desktop_report(app, "lab", "repair", args).await?;
            if source["dir"].as_str().map(std::path::Path::new) != Some(&root) || store.lab_path().as_ref() != Some(&root) {
                return Err("Lab folder changed. Refresh coverage.".into());
            }
            app.state::<lab::catalog::Proposals>().handle(&root, op, source)
        }
        Action::LabContext | Action::LabValidate | Action::LabPropose | Action::LabDiscover | Action::LabSuggest => {
            let root = store.lab_path().ok_or("Configure [lab].dir first")?;
            app.state::<lab::catalog::Proposals>().handle(&root, op, args)
        }
        Action::LabReady => Ok(json!(
            lab::lab_ready(app.clone(), state, agent, text("environment"), Some(serial.into())).await?
        )),
        Action::LabTest => Ok(json!({"file":lab::lab_create_test(agent,name(),package)?})),
        Action::LabMatrix => Ok(json!({"file":lab::lab_create_matrix(agent,name(),text("test"))?})),
        Action::LabSuite => Ok(json!({"file":lab::lab_create_suite(agent,name())?})),
        Action::LabSaveSuite => {
            let scenarios =
                serde_json::from_value(args["scenarios"].clone()).map_err(|e| e.to_string())?;
            Ok(json!({"file":lab::lab_save_suite(agent,text("file"),scenarios)?}))
        }
        Action::LabRows => {
            let rows = serde_json::from_value(args["rows"].clone()).map_err(|e| e.to_string())?;
            lab::lab_set_rows(agent, text("file"), rows)?;
            Ok(json!({"updated":text("file")}))
        }
        Action::Preview | Action::Apply => {
            let sessions = app.state::<db::EditSessions>();
            let target = (serial.to_owned(), text("pkg"), text("db"));
            if op == Action::Preview {
                return sessions.preview(store, target, &text("sql"));
            }
            let runner = state.get_runner().await.map_err(|e| e.to_string())?;
            let count =
                sessions.apply_review(store, runner.as_ref(), target, &text("review_id"))?;
            let update = json!({"serial":serial,"pkg":text("pkg"),"db":text("db"),"applied":count,"pull_required":true});
            let _ = app.emit("agent-db-applied", &update);
            Ok(update)
        }
        Action::Capabilities
        | Action::LabProgress
        | Action::Databases
        | Action::Schema
        | Action::ScreenRequests => Err("Handled by the bridge".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn early_reports_wait_for_the_listener_and_late_reports_do_not_miss_readiness() {
        let (sender, receiver) = tokio::sync::watch::channel(false);
        let window = ReportWindow(receiver);
        let early = window.ready();
        tokio::pin!(early);
        assert!(tokio::time::timeout(std::time::Duration::from_millis(10), &mut early).await.is_err());
        sender.send_replace(true);
        early.await.unwrap();
        window.ready().await.unwrap();
    }

    #[test]
    fn installs_only_regular_apks_inside_the_download_directory() {
        let dir = std::env::temp_dir().join(bh_agent::generate_token());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("shop.apk"), b"fixture").unwrap();
        assert!(apk_path(&dir, "shop.apk").is_ok());
        for bad in [
            "../shop.apk",
            "/shop.apk",
            "a/../shop.apk",
            "missing.apk",
            "shop.txt",
        ] {
            assert!(apk_path(&dir, bad).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("shop.apk"), dir.join("link.apk")).unwrap();
            assert!(apk_path(&dir, "link.apk").is_err());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
