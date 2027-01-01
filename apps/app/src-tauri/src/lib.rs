use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager};
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[cfg(not(target_os = "android"))]
use faro_core::FaroDb;
use faro_core::HolidayCalendar;

#[cfg(target_os = "android")]
pub use faro_ffi::android_jni::*;

pub mod commands;
#[cfg(desktop)]
pub mod desktop_win;
#[cfg(desktop)]
pub mod ipc_server;
pub mod reminders;
pub mod sync_service;
#[cfg(desktop)]
pub mod tray;
pub mod windows;

use commands::{AppState, FocusRuntimeSnapshot};
#[cfg(desktop)]
use ipc_server::IpcServer;
use reminders::OngoingReminders;
#[cfg(desktop)]
use reminders::ReminderWorker;
use sync_service::SyncService;
#[cfg(desktop)]
use windows::TrayLifecycle;

#[cfg(desktop)]
struct IpcServerState(Mutex<Option<IpcServer>>);

#[cfg(desktop)]
impl IpcServerState {
    fn shutdown(&self) {
        if let Ok(mut guard) = self.0.lock() {
            guard.take();
        }
    }
}

#[cfg(desktop)]
struct ReminderWorkerState(Mutex<Option<ReminderWorker>>);

#[cfg(desktop)]
impl ReminderWorkerState {
    fn shutdown(&self) {
        if let Ok(mut guard) = self.0.lock() {
            if let Some(mut worker) = guard.take() {
                worker.shutdown();
            }
        }
    }
}

#[cfg(desktop)]
pub(crate) struct DesktopMcpHostOps {
    pub(crate) app_handle: tauri::AppHandle,
    pub(crate) sounds_dir: PathBuf,
}

#[cfg(desktop)]
impl faro_core::McpHostOps for DesktopMcpHostOps {
    fn get_autostart(&self) -> faro_core::Result<bool> {
        desktop_win::autostart_is_enabled().map_err(faro_core::FaroError::Validation)
    }

    fn set_autostart(&self, enabled: bool) -> faro_core::Result<bool> {
        let actual =
            desktop_win::set_autostart(enabled).map_err(faro_core::FaroError::Validation)?;
        let app_clone = self.app_handle.clone();
        tauri::async_runtime::spawn(async move {
            tray::sync_autostart_check(&app_clone, actual);
        });
        Ok(actual)
    }

    fn import_custom_sound_from_path(
        &self,
        source_path: &str,
    ) -> faro_core::Result<(String, String)> {
        commands::import_custom_sound_from_disk_path(&self.sounds_dir, source_path)
    }
}

#[cfg(desktop)]
fn app_data_dir() -> Result<PathBuf, String> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return Ok(PathBuf::from(appdata).join("Faro"));
        }
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(home).join(".config").join("Faro"));
    }
    Err("cannot determine application data directory".into())
}

#[cfg(desktop)]
fn resolve_db_path() -> Result<PathBuf, String> {
    if let Some(env_path) = std::env::var_os("FARO_DB_PATH").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(env_path));
    }
    Ok(app_data_dir()?.join("faro.db"))
}

#[cfg(mobile)]
fn resolve_db_path(app: &tauri::App) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("failed to resolve mobile app_data_dir: {err}"))?;
    std::fs::create_dir_all(&dir).map_err(|err| {
        format!(
            "failed to create mobile app_data_dir '{}': {err}",
            dir.display()
        )
    })?;
    Ok(dir.join("faro.db"))
}

#[cfg(desktop)]
fn resolve_ipc_file_path() -> Result<PathBuf, String> {
    if let Some(env_path) = std::env::var_os("FARO_IPC_FILE").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(env_path));
    }
    Ok(app_data_dir()?.join("ipc.json"))
}

#[cfg(desktop)]
pub fn should_start_silent_from_args<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().any(|arg| {
        let a = arg.as_ref().trim();
        a.eq_ignore_ascii_case("--silent") || a.eq_ignore_ascii_case("--minimized")
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }

    let app = builder
        .setup(|app| {
            #[cfg(desktop)]
            let db_path = resolve_db_path()?;
            #[cfg(mobile)]
            let db_path = resolve_db_path(app)?;

            #[cfg(target_os = "android")]
            let db = faro_ffi::api::open_shared_db(&db_path)?;
            #[cfg(not(target_os = "android"))]
            let db = Arc::new(FaroDb::open(&db_path)?);
            let _ = faro_core::AiHubRepo::recover_interrupted_proposals(&db);
            let sounds_dir = db_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.join("sounds"))
                .unwrap_or_else(|| PathBuf::from("sounds"));
            let cal = Arc::new(HolidayCalendar::bundled());

            #[cfg(desktop)]
            if let Ok(exe) = std::env::current_exe() {
                let _ = faro_core::SettingsRepo::save_desktop_exe_path(
                    &db,
                    &exe.to_string_lossy(),
                );
            }

            #[cfg(target_os = "android")]
            {
                let app_handle_for_ffi = app.handle().clone();
                faro_ffi::api::register_mutation_listener(Arc::new(move || {
                    let _ = app_handle_for_ffi.emit("faro://data-changed", ());
                }));
            }

            #[cfg(desktop)]
            let enable_daemons = reminders::should_spawn_background_daemons();
            #[cfg(mobile)]
            let enable_daemons = false;

            let app_handle_for_sync = app.handle().clone();
            let on_remote_applied = Arc::new(move || {
                let _ = app_handle_for_sync.emit("faro://data-changed", ());
                let _ = app_handle_for_sync.emit("faro://widget-style-changed", ());
                reminders::notify_worker(&app_handle_for_sync);
            });
            let sync_service = Arc::new(SyncService::start(
                Arc::clone(&db),
                on_remote_applied,
                enable_daemons,
            ));

            #[cfg(desktop)]
            let server = {
                let ipc_path = resolve_ipc_file_path()?;
                let app_handle = app.handle().clone();
                let sync_for_ipc = Arc::clone(&sync_service);
                let db_for_ipc = Arc::clone(&db);
                let host_ops = Arc::new(DesktopMcpHostOps {
                    app_handle: app.handle().clone(),
                    sounds_dir: sounds_dir.clone(),
                });
                let on_mutated = Arc::new(move |signals: ipc_server::IpcMutationSignals| {
                    if signals.data_changed {
                        let _ = app_handle.emit("faro://data-changed", ());
                    }
                    if signals.sync_changed {
                        sync_for_ipc.sync_revocations_and_notify();
                    }
                    if signals.appearance_changed {
                        let _ = app_handle.emit("faro://widget-style-changed", ());
                        let app_for_backdrop = app_handle.clone();
                        let db_for_backdrop = Arc::clone(&db_for_ipc);
                        tauri::async_runtime::spawn(async move {
                            if let Some(win) =
                                app_for_backdrop.get_webview_window(windows::MAIN_WINDOW_LABEL)
                            {
                                windows::apply_main_backdrop_from_db(&win, &db_for_backdrop);
                            }
                        });
                    }
                    if signals.reminders_changed {
                        reminders::notify_worker(&app_handle);
                    }
                });

                IpcServer::start(
                    ipc_path,
                    Arc::clone(&db),
                    Arc::clone(&cal),
                    sync_service.webdav_sync_lock(),
                    host_ops,
                    on_mutated,
                )?
            };

            let initial_focus_runtime = commands::hydrate_focus_runtime_from_db(
                &db,
                &FocusRuntimeSnapshot::default(),
            )
            .unwrap_or_default();

            #[cfg(desktop)]
            app.manage(TrayLifecycle::new());
            app.manage(AppState {
                db: Arc::clone(&db),
                cal: Arc::clone(&cal),
                sync_service: Arc::clone(&sync_service),
                sounds_dir,
                active_alert: Mutex::new(None),
                ongoing_reminders: Mutex::new(OngoingReminders::new()),
                focus_runtime: Mutex::new(initial_focus_runtime),
            });
            #[cfg(desktop)]
            app.manage(IpcServerState(Mutex::new(Some(server))));

            #[cfg(mobile)]
            {
                if app.get_webview_window("main").is_none() {
                    tauri::WebviewWindowBuilder::new(
                        app,
                        "main",
                        tauri::WebviewUrl::App("index.html".into()),
                    )
                    .build()?;
                }
            }

            #[cfg(desktop)]
            {
                if let Err(err) = tray::setup_tray(app.handle(), Arc::clone(&db)) {
                    eprintln!("[faro] warning: failed to initialize system tray: {err}");
                }

                let start_silent = should_start_silent_from_args(std::env::args().skip(1));
                if !start_silent {
                    if let Err(err) = windows::ensure_main_window(app.handle()) {
                        eprintln!("[faro] warning: failed to create main window: {err}");
                    }
                } else {
                    desktop_win::trim_working_set();
                }

                if enable_daemons {
                    if let Ok(backup_dir) = app_data_dir().map(|d| d.join("backups")) {
                        let db_for_backup = Arc::clone(&db);
                        let today_date = chrono::Local::now().format("%Y-%m-%d").to_string();
                        let _ = std::thread::Builder::new()
                            .name("faro-auto-backup".into())
                            .spawn(move || {
                                if let Err(err) = faro_core::run_auto_rolling_backup(
                                    &db_for_backup,
                                    &backup_dir,
                                    &today_date,
                                    7,
                                ) {
                                    eprintln!("[faro] warning: auto rolling backup failed: {err}");
                                }
                            });
                    }
                }

                let worker = if enable_daemons {
                    let shortcut =
                        Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
                    let app_for_hotkey = app.handle().clone();
                    let db_for_hotkey = Arc::clone(&db);
                    if let Err(err) =
                        app.global_shortcut()
                            .on_shortcut(shortcut, move |_app, _sc, event| {
                                if event.state() == ShortcutState::Pressed {
                                    let app_clone = app_for_hotkey.clone();
                                    let db_clone = Arc::clone(&db_for_hotkey);
                                    tauri::async_runtime::spawn(async move {
                                        let _ =
                                            windows::toggle_quick_capture(&app_clone, &db_clone);
                                    });
                                }
                            })
                    {
                        eprintln!(
                            "[faro-app] warning: failed to register Ctrl+Alt+Space global shortcut: {err}"
                        );
                    }
                    let started = ReminderWorker::start(
                        app.handle().clone(),
                        Arc::clone(&db),
                        Arc::clone(&cal),
                    );
                    app.manage(started.notifier());
                    Some(started)
                } else {
                    None
                };
                app.manage(ReminderWorkerState(Mutex::new(worker)));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::lists_all,
            commands::list_create,
            commands::list_update,
            commands::list_delete,
            commands::tags_list,
            commands::tasks_list,
            commands::task_get,
            commands::task_create,
            commands::task_update,
            commands::task_complete,
            commands::task_uncomplete,
            commands::task_delete,
            commands::task_restore,
            commands::occurrence_complete,
            commands::occurrence_skip,
            commands::occurrence_override,
            commands::calendar_range,
            commands::eisenhower_list,
            commands::habits_status,
            commands::habit_create,
            commands::habit_update,
            commands::habit_archive,
            commands::habit_checkin,
            commands::focus_start,
            commands::focus_switch_mode,
            commands::focus_finish,
            commands::focus_stats,
            commands::undo_history,
            commands::undo_batch,
            commands::theme_get,
            commands::theme_save,
            commands::theme_export_json,
            commands::theme_import_json,
            commands::local_appearance_get,
            commands::local_appearance_save,
            commands::quick_capture_parse,
            commands::quick_capture_submit,
            commands::backup_export_json,
            commands::backup_import_json,
            commands::import_ticktick_csv_preview,
            commands::import_ticktick_csv,
            commands::import_ics_preview,
            commands::import_ics,
            commands::widget_list_state,
            commands::widget_toggle,
            commands::widget_set_locked,
            commands::widget_save_geometry,
            commands::quick_capture_toggle,
            commands::window_apply_backdrop,
            commands::autostart_get,
            commands::autostart_set,
            commands::reminder_snooze,
            commands::reminder_dismiss,
            commands::reminder_test,
            commands::reminder_active_alert,
            commands::reminder_start_focus,
            commands::device_reminder_policy_get,
            commands::device_reminder_policy_set,
            commands::focus_runtime_get,
            commands::focus_runtime_sync,
            commands::sync_status,
            commands::sync_recovery_code_export,
            commands::sync_recovery_code_import,
            commands::sync_pairing_start,
            commands::sync_pairing_cancel,
            commands::sync_devices_list,
            commands::sync_device_revoke,
            commands::sync_webdav_get,
            commands::sync_webdav_save,
            commands::sync_webdav_test,
            commands::sync_webdav_sync_now,
            commands::sync_lan_client_status,
            commands::sync_lan_pair_with_host,
            commands::sync_lan_unpair,
            commands::sync_lan_sync_now,
            commands::economy_summary,
            commands::economy_ledger_list,
            commands::economy_claim_icebreaker,
            commands::economy_claim_task_completion,
            commands::economy_record_task_failure,
            commands::economy_reverse_task_failure,
            commands::wish_list,
            commands::wish_create,
            commands::wish_update,
            commands::wish_delete,
            commands::wish_lock_t3,
            commands::wish_redeem,
            commands::task_attach_prep,
            commands::task_diagnose,
            commands::reminder_start_icebreaker,
            commands::memory_focus_brief,
            commands::memory_list,
            commands::memory_upsert,
            commands::memory_update,
            commands::memory_delete,
            commands::brain_dump_add,
            commands::brain_dump_list,
            commands::brain_dump_resolve,
            commands::brain_dump_dismiss,
            commands::mcp_config_get,
            commands::mcp_config_save,
            commands::ai_provider_get,
            commands::ai_provider_save,
            commands::ai_scout_task,
            commands::ai_organize_brain_dump,
            commands::settings_catalog_get,
            commands::app_preferences_get,
            commands::app_preferences_save,
            commands::app_preferences_reset,
            commands::device_reminder_settings_get,
            commands::device_reminder_settings_save,
            commands::device_reminder_settings_reset,
            commands::reminder_sound_import,
            commands::reminder_sound_read_data_url,
            commands::reminder_sound_clear,
            commands::ai_hub_status_get,
            commands::ai_write_policy_set,
            commands::ai_request_create,
            commands::ai_request_list,
            commands::ai_request_cancel,
            commands::ai_proposal_list,
            commands::ai_proposal_accept,
            commands::ai_proposal_accept_all,
            commands::ai_proposal_reject,
            commands::ai_activity_list,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Faro Tauri application");

    app.run(|app_handle, event| match event {
        #[cfg(desktop)]
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } => {
            if label == windows::MAIN_WINDOW_LABEL {
                desktop_win::trim_working_set();
            }
        }
        #[cfg(desktop)]
        tauri::RunEvent::ExitRequested { api, .. } => {
            if let Some(lifecycle) = app_handle.try_state::<TrayLifecycle>() {
                if lifecycle.should_prevent_exit() {
                    api.prevent_exit();
                    desktop_win::trim_working_set();
                }
            }
        }
        tauri::RunEvent::Exit => {
            #[cfg(desktop)]
            if let Some(worker_state) = app_handle.try_state::<ReminderWorkerState>() {
                worker_state.shutdown();
            }
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.sync_service.shutdown();
            }
            #[cfg(desktop)]
            if let Some(ipc_state) = app_handle.try_state::<IpcServerState>() {
                ipc_state.shutdown();
            }
        }
        _ => {}
    });
}

#[cfg(all(test, feature = "custom-protocol"))]
mod custom_protocol_tests {
    use tauri::utils::assets::AssetKey;

    #[test]
    fn custom_protocol_embeds_frontend_index_html() {
        let context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let index_asset = context
            .assets()
            .get(&AssetKey::from("index.html"))
            .expect("custom-protocol build must embed apps/app/dist/index.html");
        let index_html =
            std::str::from_utf8(index_asset.as_ref()).expect("index.html must be valid UTF-8");
        assert!(
            index_html.contains("<title>Faro · 澄屿</title>"),
            "embedded index.html should contain Faro · 澄屿 title"
        );

        let widget_asset = context
            .assets()
            .get(&AssetKey::from("widget.html"))
            .expect("custom-protocol build must embed apps/app/dist/widget.html");
        let widget_html =
            std::str::from_utf8(widget_asset.as_ref()).expect("widget.html must be valid UTF-8");
        assert!(
            widget_html.contains("<title>Faro"),
            "embedded widget.html should contain Faro title"
        );
    }

    #[cfg(desktop)]
    #[test]
    fn silent_startup_flag_detection_handles_silent_and_minimized() {
        assert!(!crate::should_start_silent_from_args::<[&str; 0], &str>([]));
        assert!(crate::should_start_silent_from_args(["--silent"]));
        assert!(crate::should_start_silent_from_args(["--minimized"]));
        assert!(crate::should_start_silent_from_args(["--foo", "--SILENT"]));
        assert!(!crate::should_start_silent_from_args(["--verbose"]));
    }
}
