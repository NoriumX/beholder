mod apks;
mod batch;
mod commands;
mod console;
mod metro;
pub mod profile;
mod route_lease;
mod sampler;
mod sessions;
mod screenshots;
mod state;
mod taps;
mod window_blur;

use std::sync::Arc;
use tauri::Manager;

struct LazyRunner(std::sync::OnceLock<Result<bh_device::RealRunner, String>>);

impl bh_device::CommandRunner for LazyRunner {
    fn run(&self, args: &[&str]) -> Result<bh_device::Output, bh_device::DeviceError> {
        let runner = self
            .0
            .get_or_init(|| bh_device::RealRunner::discover().map_err(|e| e.to_string()));
        match runner {
            Ok(runner) => runner.run(args),
            Err(e) => Err(bh_device::DeviceError::Other(e.clone())),
        }
    }
}

pub fn run_guardian(args: impl IntoIterator<Item = String>) -> i32 {
    let args = match bh_capture::guardian::parse_args(args) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}\n{}", bh_capture::guardian::USAGE);
            return 2;
        }
    };
    let runner = LazyRunner(std::sync::OnceLock::new());
    bh_capture::guardian::run(std::io::stdin().lock(), &runner, &args);
    0
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(commands::canvas::video::Streams::default())
        .manage(commands::canvas::control::Controls::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            tauri::async_runtime::spawn(commands::capture::retry_companion_stops(app.handle().clone()));
            let agent_cfg = app
                .path()
                .app_local_data_dir()
                .ok()
                .and_then(|dir| bh_config::load(&dir).ok())
                .map(|c| c.agent)
                .unwrap_or_default();
            let agent_store = Arc::new(bh_agent::AgentStore::new(bh_agent::AgentLimits {
                ring_requests: agent_cfg.ring_requests,
                console_lines: agent_cfg.console_lines,
                max_body_chars: agent_cfg.max_body_chars,
            }));
            let db_edits = commands::db::EditSessions::default();
            app.manage(db_edits.clone());
            if let Ok(cache) = app.path().app_cache_dir() {
                let root = cache.join("db-snapshots");
                let runner = LazyRunner(std::sync::OnceLock::new());
                agent_store.set_db_puller(move |serial, pkg, db| match db {
                    Some(db) => db_edits.agent_pull(serial, pkg, db, || {
                        bh_db::pull_snapshot(&runner, serial, pkg, db, &root).map_err(|e| e.to_string())
                    })
                        .and_then(|info| serde_json::to_value(info).map_err(|e| e.to_string())),
                    None => bh_db::list_databases(&runner, serial, pkg)
                        .map_err(|e| e.to_string())
                        .and_then(|files| serde_json::to_value(files).map_err(|e| e.to_string())),
                });
            }
            if let Ok(cache) = app.path().app_cache_dir() {
                let shots = cache.join("uitree");
                let runner: std::sync::OnceLock<Result<Arc<bh_device::RealRunner>, String>> = std::sync::OnceLock::new();
                agent_store.set_ui_tree_reader(move |serial, screenshot| {
                    let runner = runner
                        .get_or_init(|| bh_device::RealRunner::discover().map(Arc::new).map_err(|e| e.to_string()))
                        .clone()?;
                    let roots = commands::uitree::read_tree(&runner, serial)?;
                    let shot = screenshot
                        .then(|| {
                            std::fs::create_dir_all(&shots).ok()?;
                            let file = shots.join(format!("{}.png", serial.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "_")));
                            commands::uitree::save_screen(runner.as_ref(), serial, &file)?;
                            Some(file.to_string_lossy().into_owned())
                        })
                        .flatten();
                    Ok((roots, shot))
                });
            }
            if let Ok(dir) = app.path().app_local_data_dir() {
                let config_dir = dir.clone();
                agent_store.set_lab_dir(move || {
                    let configured = bh_config::load(&config_dir).ok()?.lab.dir?;
                    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
                    match (configured.strip_prefix("~/"), home) {
                        (Some(rest), Some(home)) => Some(home.join(rest)),
                        _ => Some(std::path::PathBuf::from(configured)),
                    }
                });
            }
            if let Ok(dir) = app.path().app_local_data_dir() {
                let handle = app.handle().clone();
                agent_store.set_lab_runner(
                    move || bh_config::load(&dir).is_ok_and(|c| c.agent.enabled && c.agent.lab_runs),
                    move |request| commands::lab::run_for_agent(&handle, request),
                );
            }
            if let Ok(dir) = app.path().app_local_data_dir() {
                agent_store.set_screenmap_dir(dir.join("screenmap").join("maps"));
                let screens = screenshots::screens_dir(&dir);
                let handle = app.handle().clone();
                let gate = Arc::new(screenshots::CaptureGate::default());
                let cached: Arc<std::sync::Mutex<Option<(std::time::Instant, bh_screenmap::Options)>>> =
                    Arc::new(std::sync::Mutex::new(None));
                let options = move || {
                    let mut slot = cached.lock().unwrap();
                    match slot.as_ref() {
                        Some((at, options)) if at.elapsed() < std::time::Duration::from_secs(1) => options.clone(),
                        _ => {
                            let options = bh_config::load(&dir).map(|c| c.screenmap).unwrap_or_default();
                            *slot = Some((std::time::Instant::now(), options.clone()));
                            options
                        }
                    }
                };
                let hook_store = Arc::downgrade(&agent_store);
                agent_store.set_screen_hook(move |name, epoch| {
                    let Some(hook_store) = hook_store.upgrade() else { return };
                    if hook_store.mapping_session() != Some(epoch) { return; }
                    let (handle, screens, app_id) = (handle.clone(), screens.clone(), hook_store.screenmap_app());
                    let gate = gate.clone();
                    tauri::async_runtime::spawn(async move {
                        let Some(state) = handle.try_state::<state::AppState>() else { return };
                        if let Some(task) = state.taps.lock().await.as_ref() {
                            if hook_store.mapping_session() != Some(epoch) { return; }
                            task.poke();
                        }
                        let Some(serial) = hook_store.mapping_device() else { return };
                        if hook_store.mapping_session() != Some(epoch) || !gate.admit(&name, std::time::Instant::now()) {
                            return;
                        }
                        let _ = tauri::async_runtime::spawn_blocking(move || {
                            let runner = bh_device::RealRunner::discover().map_err(|e| e.to_string())?;
                            if hook_store.mapping_session() != Some(epoch) { return Err("Mapping stopped".into()); }
                            let saved = screenshots::capture(&runner, &serial, &screens, &app_id, &name)?;
                            for _ in 0..20 {
                                if hook_store.mapping_session() != Some(epoch) || !app_id.is_empty() || screenshots::adopt(&screens, &hook_store.screenmap_app(), &name) {
                                    break;
                                }
                                std::thread::sleep(std::time::Duration::from_millis(500));
                            }
                            Ok::<_, String>(saved)
                        })
                        .await;
                    });
                });
                agent_store.set_screenmap_options(options);
            }
            let agent_token = bh_agent::generate_token();
            let mut agent_server = None;
            if agent_cfg.enabled {
                let store = agent_store.clone();
                let bind = agent_cfg.bind.clone();
                let token = agent_token.clone();
                match tauri::async_runtime::block_on(bh_agent::serve_with(
                    store,
                    &bind,
                    &token,
                    Some(bh_agent::discovery_path()),
                )) {
                    Ok(handle) => agent_server = Some(handle),
                    Err(e) => eprintln!("agent api failed: {e}"),
                }
            }
            let sink =
                Arc::new(batch::BatchSink::spawn(app.handle().clone(), Some(agent_store.clone())));
            app.manage(state::AppState::new(sink));
            let console_sink = Arc::new(console::ConsoleBatchSink::spawn(
                app.handle().clone(),
                Some(agent_store.clone()),
            ));
            app.manage(state::ConsoleState::new(console_sink));
            app.manage(state::AgentState {
                store: agent_store,
                server: tokio::sync::Mutex::new(agent_server),
                token: agent_token,
            });
            commands::controls::connect(app.handle());
            commands::agent::spawn_agent_connections_task(app.handle().clone());
            tauri::async_runtime::spawn(commands::share::run(app.handle().clone()));
            tauri::async_runtime::spawn(sessions::watch(app.handle().clone()));
            tauri::async_runtime::spawn(sampler::run(app.handle().clone()));

            let handle = app.handle().clone();
            std::thread::spawn(move || {
                if let Ok(dir) = handle.path().app_local_data_dir() {
                    spawn_config_watcher(handle.clone(), dir);
                }
            });

            #[cfg(target_os = "macos")]
            let window_cfg = app
                .path()
                .app_local_data_dir()
                .ok()
                .and_then(|dir| bh_config::load(&dir).ok())
                .map(|c| c.window)
                .unwrap_or_default();

            #[cfg(target_os = "macos")]
            {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_title("");
                    let radius = if window_cfg.sidebar_opacity.unwrap_or(100) < 100 {
                        window_cfg
                            .blur_radius
                            .unwrap_or(0)
                            .min(window_blur::MAX_RADIUS)
                    } else {
                        0
                    };
                    if let Err(e) = window_blur::set_window_blur(window, radius) {
                        eprintln!("window blur unavailable: {e}");
                    }
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::devices::adb_status,
            commands::apks::list_apks,
            commands::apks::test_apks_list_url,
            commands::apks::set_apks_config,
            commands::apks::download_apk,
            commands::apks::install_apk,
            commands::apks::apk_package,
            commands::apks::apks_download_dir,
            commands::apks::list_local_apks,
            commands::apks::reveal_apks_dir,
            commands::apks::reveal_apk,
            commands::apks::delete_apk,
            commands::apks::clear_apks_source,
            commands::devices::list_devices,
            commands::devices::current_proxy,
            commands::devices::list_avds,
            commands::devices::emulator_launch_slots,
            commands::devices::launch_avd,
            commands::devices::resolve_serial_for_avd,
            commands::devices::wait_booted,
            commands::devices::list_images,
            commands::devices::list_device_profiles,
            commands::devices::install_image,
            commands::doctor::run_host_doctor,
            commands::doctor::apply_host_fix,
            commands::doctor::preview_shell_env,
            commands::devices::create_avd,
            commands::devices::duplicate_avd,
            commands::devices::probe_device,
            commands::devices::push_user_ca,
            commands::devices::open_security_settings,
            commands::devices::install_system_ca,
            commands::doctor::run_doctor,
            commands::doctor::apply_doctor_fix,
            commands::devices::clear_stale_proxies,
            commands::capture::capture_start,
            commands::capture::screenmap_set_recording,
            commands::capture::screenmap_recording,
            commands::capture::capture_stop,
            commands::capture::capture_health,
            sessions::device_sessions,
            commands::capture::capture_restart,
            commands::host_rules::host_rules,
            commands::host_rules::set_host_rules,
            commands::doctor::full_cleanup,
            commands::mocks::mocks_read,
            commands::mocks::mocks_save,
            commands::mocks::mocks_enable,
            commands::mocks::mocks_remove,
            commands::routes::list_routes,
            commands::routes::reload_routes,
            commands::routes::set_route_enabled,
            commands::routes::set_all_routes_enabled,
            commands::routes::routes_health,
            commands::routes::discover_routes,
            commands::routes::connect_route_file,
            commands::routes::remove_route_file,
            commands::share::preview_share,
            commands::share::join_share,
            commands::share::cancel_join,
            commands::share::leave_share,
            commands::share::set_share_enabled,
            commands::share::set_share_country,
            commands::share::share_status,
            commands::export::format_curl,
            commands::agent::screenmap_apps,
            commands::crawl::screenmap_import_crawl,
            commands::lab::lab_ci_pair,
            commands::lab::lab_ci_finish,
            commands::lab::lab_read,
            commands::lab_history::lab_history,
            commands::lab_history::lab_export_report,
            commands::lab::replay::lab_replay_trace,
            commands::checkout::lab_checkout_fleet,
            commands::checkout::lab_checkout_run,
            commands::checkout::lab_checkout_stop,
            commands::restore::lab_saved_states,
            commands::restore::lab_restore_state,
            commands::restore::lab_restore_stop,
            commands::lab::replay::lab_trace_yaml,
            commands::lab::replay::lab_case_recording,
            commands::lab::replay::lab_case_document,
            commands::lab::replay::lab_case_run,
            commands::lab::replay::lab_case_replay,
            commands::lab::replay::lab_case_stop,
            commands::lab::replay::lab_case_export,
            commands::lab::replay::lab_review_export,
            commands::lab::replay::lab_retry_fixture,
            commands::lab::replay::lab_retry_export,
            commands::lab::lab_progress,
            commands::lab::catalog::lab_catalog_check,
            commands::lab::catalog::lab_catalog_create,
            commands::lab::catalog::lab_catalog_save,
            commands::lab::catalog::lab_requirements,
            commands::lab::catalog::proposals::lab_discover,
            commands::lab::catalog::proposals::lab_proposals,
            commands::lab::catalog::proposals::lab_proposal_review,
            commands::lab::catalog::lab_catalog_run,
            commands::lab::catalog::lab_explore_apk,
            commands::lab::catalog::lab_changed_builds,
            commands::lab::lab_run,
            commands::lab::lab_run_parallel,
            commands::lab::queue::lab_run_columns,
            commands::canvas::canvas_devices,
            commands::canvas::canvas_frame,
            commands::canvas::canvas_observe,
            commands::canvas::canvas_stop_run,
            commands::canvas::control::canvas_preview_tap,
            commands::canvas::control::canvas_confirm_tap,
            commands::canvas::control::canvas_cancel_tap,
            commands::canvas::video::canvas_video,
            commands::canvas::video::canvas_video_feedback,
            commands::uitree::ui_tree,
            commands::lab::lab_stop,
            commands::lab::lab_set_dir,
            commands::lab::lab_create_matrix,
            commands::lab::lab_delete_matrix,
            commands::lab::lab_set_rows,
            commands::lab::lab_create_test,
            commands::lab::lab_create_map_test,
            commands::lab::lab_make_value,
            commands::lab::lab_delete_test,
            commands::lab::lab_open,
            commands::lab::lab_artifact,
            commands::lab::lab_argent,
            commands::lab::lab_init,
            commands::lab::lab_ready,
            commands::lab::lab_create_environment,
            commands::lab::lab_save_environment,
            commands::lab::lab_delete_environment,
            commands::lab::lab_create_suite,
            commands::lab::lab_save_suite,
            commands::lab::lab_delete_suite,
            commands::lab::lab_save_file,
            commands::lab::lab_delete_file,
            commands::lab::lab_set_secret,
            commands::lab::lab_set_matrix_environment,
            commands::agent::screenmap_current,
            commands::agent::screenmap_save,
            commands::agent::screenmap_reset,
            commands::agent::screenmap_requests,
            commands::agent::screenmap_screen,
            commands::export::export_har,
            commands::export::export_postman,
            commands::export::export_bruno_folder,
            commands::config::get_config,
            commands::config::set_config,
            commands::config::set_lab_panels,
            commands::config::set_accent_color,
            commands::config::reveal_config,
            commands::console::console_start,
            commands::console::console_stop,
            commands::console::console_set_filter,
            commands::console::console_apps,
            commands::console::console_clear_buffer,
            commands::console::console_export,
            commands::console::console_shell_start,
            commands::console::console_shell_stop,
            commands::console::console_shell_input,
            commands::console::console_shell_resize,
            commands::agent::metrics_report,
            commands::agent::metrics_clear,
            commands::agent::agent_pin_request,
            commands::agent::agent_unpin_request,
            commands::agent::agent_pin_log,
            commands::agent::agent_clear_pins,
            commands::agent::agent_sync_snapshots,
            commands::agent::agent_set_focus_app,
            commands::agent::agent_set_enabled,
            commands::agent::agent_set_permission,
            commands::agent::agent_bridge_status,
            commands::agent::agent_mcp_config,
            commands::db::list_app_databases,
            commands::db::pull_database_snapshot,
            commands::db::delete_snapshot,
            commands::db::database_tables,
            commands::db::database_schema,
            commands::db::database_table_rows,
            commands::db::run_db_query,
            commands::db::run_db_mutation,
            commands::db::apply_db_to_device,
            commands::db::reveal_snapshot,
            commands::db::export_snapshot,
            commands::db::export_query_text,
            window_blur::set_window_blur
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            tauri::async_runtime::block_on(async {
                let state = app_handle.state::<state::AppState>();
                state.stop_guardian().await;
                sessions::end_all(app_handle, &state).await;
                if let Some(metro_task) = state.metro_task.lock().await.take() {
                    metro_task.stop().await;
                }
                if let Some(tunnel_task) = state.tunnel_task.lock().await.take() {
                    tunnel_task.stop().await;
                }
                let port = state.proxy.lock().await.as_ref().map(|h| h.port);
                let through_companion = *state.companion.lock().await;
                let serial = state.active_serial.lock().await.clone();
                if let Some(serial) = serial {
                    if let Ok(runner) = bh_device::RealRunner::discover() {
                        let dir = app_handle.path().app_local_data_dir().ok();
                        if through_companion {
                            if let Err(e) =
                                bh_capture::companion_session::stop(&runner, dir.as_deref(), &serial)
                            {
                                eprintln!("{e}");
                            }
                        }
                        let metro_port = dir
                            .as_deref()
                            .and_then(|d| bh_config::load(d).ok())
                            .map(|cfg| cfg.metro.port);
                        let ports: Vec<u16> = port.into_iter().chain(metro_port).collect();
                        bh_capture::proxy_restore::release_device_ports(&runner, dir.as_deref(), &serial, &ports);
                    }
                }
                if let Some(console) = app_handle.try_state::<state::ConsoleState>() {
                    if let Some(handle) = console.session.lock().await.take() {
                        handle.stop();
                    }
                    if let Some(slot) = console.shell.lock().await.take() {
                        slot.handle.kill();
                    }
                }
            });
        }
    });
}

fn spawn_config_watcher(app: tauri::AppHandle, dir: std::path::PathBuf) {
    use notify::Watcher;
    use tauri::Emitter;

    let (tx, rx) = std::sync::mpsc::channel();
    let Ok(mut watcher) = notify::recommended_watcher(move |res: Result<notify::Event, _>| {
        if let Ok(event) = res {
            if event.kind.is_modify() || event.kind.is_create() {
                let _ = tx.send(());
            }
        }
    }) else {
        return;
    };
    if watcher
        .watch(&dir, notify::RecursiveMode::NonRecursive)
        .is_err()
    {
        return;
    }

    loop {
        if rx.recv().is_err() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        while rx.try_recv().is_ok() {}
        if let Ok(config) = bh_config::load(&dir) {
            if let Some(state) = app.try_state::<state::AppState>() {
                state.apply_host_rules(&config.proxy);
            }
            if let Some(agent) = app.try_state::<state::AgentState>() {
                let _ = tauri::async_runtime::block_on(commands::agent::sync_enabled(&agent, &config.agent));
            }
            let _ = app.emit("config-changed", &config);
            tauri::async_runtime::spawn(commands::share::reload_from_config(
                app.clone(),
                dir.clone(),
            ));
        }
    }
}
