use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager};

use dida_core::{DidaDb, HolidayCalendar};

pub mod commands;
pub mod ipc_server;

use commands::AppState;
use ipc_server::IpcServer;

struct IpcServerState(Mutex<Option<IpcServer>>);

impl IpcServerState {
    fn shutdown(&self) {
        if let Ok(mut guard) = self.0.lock() {
            guard.take();
        }
    }
}

fn app_data_dir() -> Result<PathBuf, String> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return Ok(PathBuf::from(appdata).join("DidaLike"));
        }
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(home).join(".config").join("DidaLike"));
    }
    Err("cannot determine application data directory".into())
}

fn resolve_db_path() -> Result<PathBuf, String> {
    if let Some(env_path) = std::env::var_os("DIDA_DB_PATH").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(env_path));
    }
    Ok(app_data_dir()?.join("dida.db"))
}

fn resolve_ipc_file_path() -> Result<PathBuf, String> {
    if let Some(env_path) = std::env::var_os("DIDA_IPC_FILE").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(env_path));
    }
    Ok(app_data_dir()?.join("ipc.json"))
}

pub fn run() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let db_path = resolve_db_path()?;
            let ipc_path = resolve_ipc_file_path()?;

            let db = Arc::new(DidaDb::open(&db_path)?);
            let cal = Arc::new(HolidayCalendar::bundled());

            let app_handle = app.handle().clone();
            let on_mutated = Arc::new(move || {
                let _ = app_handle.emit("dida://data-changed", ());
            });

            let server = IpcServer::start(ipc_path, Arc::clone(&db), Arc::clone(&cal), on_mutated)?;

            app.manage(AppState { db, cal });
            app.manage(IpcServerState(Mutex::new(Some(server))));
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
        ])
        .build(tauri::generate_context!())
        .expect("error while building DidaLike Tauri application");

    app.run(|app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            if let Some(ipc_state) = app_handle.try_state::<IpcServerState>() {
                ipc_state.shutdown();
            }
        }
    });
}

#[cfg(all(test, feature = "custom-protocol"))]
mod custom_protocol_tests {
    use tauri::utils::assets::AssetKey;

    #[test]
    fn custom_protocol_embeds_frontend_index_html() {
        let context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let asset = context
            .assets()
            .get(&AssetKey::from("index.html"))
            .expect("custom-protocol build must embed apps/app/dist/index.html");
        let html = std::str::from_utf8(asset.as_ref()).expect("index.html must be valid UTF-8");
        assert!(
            html.contains("<title>DidaLike</title>"),
            "embedded index.html should contain DidaLike title"
        );
    }
}
