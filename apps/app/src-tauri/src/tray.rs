use std::collections::HashMap;
use std::sync::Arc;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use dida_core::DidaDb;

use crate::windows::{self, TrayLifecycle};
use crate::desktop_win;

pub const TRAY_ID: &str = "main-tray";

pub struct TrayMenuState {
    widget_items: HashMap<&'static str, CheckMenuItem<Wry>>,
    autostart_item: CheckMenuItem<Wry>,
}

pub fn format_ongoing_tooltip(titles: &[String]) -> String {
    if titles.is_empty() {
        "DidaLike".to_string()
    } else {
        format!("DidaLike · {} 个进行中提醒: {}", titles.len(), titles.join("、"))
    }
}

pub fn widget_kind_from_menu_id(id: &str) -> Option<&'static str> {
    match id {
        "widget-today" => Some("today"),
        "widget-calendar" => Some("calendar"),
        "widget-habits" => Some("habits"),
        "widget-capsule" => Some("capsule"),
        _ => None,
    }
}

/// Resolves the tray `CheckMenuItem` state after a toggle command: keeps the returned actual state
/// on success, or reverts back to `fallback_actual` if the operation failed (since `muda` flips the
/// checkmark before invoking the menu handler).
pub fn resolve_check_state_after_toggle(
    result: Result<bool, &str>,
    fallback_actual: bool,
) -> bool {
    result.unwrap_or(fallback_actual)
}

pub fn sync_widget_check(app: &AppHandle, kind: &str, checked: bool) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        if let Some(item) = state.widget_items.get(kind) {
            let _ = item.set_checked(checked);
        }
    }
}

pub fn sync_autostart_check(app: &AppHandle, enabled: bool) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        let _ = state.autostart_item.set_checked(enabled);
    }
}

pub fn update_ongoing_tooltip(app: &AppHandle, titles: &[String]) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(format_ongoing_tooltip(titles)));
    }
}

pub fn setup_tray(app: &AppHandle, db: Arc<DidaDb>) -> Result<(), Box<dyn std::error::Error>> {
    let open_main = MenuItem::with_id(app, "open-main", "打开主窗口", true, None::<&str>)?;
    let quick_capture = MenuItem::with_id(
        app,
        "quick-capture",
        "快速添加 (Ctrl+Alt+Space)",
        true,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(app)?;

    let widget_today = CheckMenuItem::with_id(
        app,
        "widget-today",
        "今日待办小部件",
        true,
        windows::is_widget_open(app, "today"),
        None::<&str>,
    )?;
    let widget_calendar = CheckMenuItem::with_id(
        app,
        "widget-calendar",
        "日历小部件",
        true,
        windows::is_widget_open(app, "calendar"),
        None::<&str>,
    )?;
    let widget_habits = CheckMenuItem::with_id(
        app,
        "widget-habits",
        "习惯打卡小部件",
        true,
        windows::is_widget_open(app, "habits"),
        None::<&str>,
    )?;
    let widget_capsule = CheckMenuItem::with_id(
        app,
        "widget-capsule",
        "番茄悬浮胶囊",
        true,
        windows::is_widget_open(app, "capsule"),
        None::<&str>,
    )?;
    let sep2 = PredefinedMenuItem::separator(app)?;

    let initial_autostart = desktop_win::autostart_is_enabled().unwrap_or(false);
    let autostart_item =
        CheckMenuItem::with_id(app, "autostart", "开机自启", true, initial_autostart, None::<&str>)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "退出 DidaLike", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_main,
            &quick_capture,
            &sep1,
            &widget_today,
            &widget_calendar,
            &widget_habits,
            &widget_capsule,
            &sep2,
            &autostart_item,
            &sep3,
            &quit,
        ],
    )?;

    let mut widget_items = HashMap::new();
    widget_items.insert("today", widget_today);
    widget_items.insert("calendar", widget_calendar);
    widget_items.insert("habits", widget_habits);
    widget_items.insert("capsule", widget_capsule);

    app.manage(TrayMenuState {
        widget_items,
        autostart_item,
    });

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("DidaLike")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = windows::ensure_main_window(tray.app_handle());
            }
        })
        .on_menu_event(move |app_handle, event| {
            let id = event.id().as_ref();
            if let Some(kind) = widget_kind_from_menu_id(id) {
                let res = windows::open_or_toggle_widget(app_handle, &db, kind, None);
                if let Err(ref err) = res {
                    eprintln!("[dida-app] warning: failed to toggle widget '{kind}': {err}");
                }
                let fallback = windows::is_widget_open(app_handle, kind);
                let checked = resolve_check_state_after_toggle(
                    res.as_ref().map(|info| info.open).map_err(String::as_str),
                    fallback,
                );
                sync_widget_check(app_handle, kind, checked);
                return;
            }

            match id {
                "open-main" => {
                    if let Err(err) = windows::ensure_main_window(app_handle) {
                        eprintln!("[dida-app] warning: failed to open main window: {err}");
                    }
                }
                "quick-capture" => {
                    if let Err(err) = windows::toggle_quick_capture(app_handle, &db) {
                        eprintln!("[dida-app] warning: failed to toggle quick capture: {err}");
                    }
                }
                "autostart" => {
                    let current = desktop_win::autostart_is_enabled().unwrap_or(false);
                    let res = desktop_win::set_autostart(!current);
                    if let Err(ref err) = res {
                        eprintln!("[dida-app] warning: failed to update autostart: {err}");
                    }
                    let actual = resolve_check_state_after_toggle(
                        res.as_ref().copied().map_err(String::as_str),
                        current,
                    );
                    sync_autostart_check(app_handle, actual);
                }
                "quit" => {
                    if let Some(lifecycle) = app_handle.try_state::<TrayLifecycle>() {
                        lifecycle.allow_exit();
                    }
                    app_handle.exit(0);
                }
                _ => {}
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ongoing_tooltip_formats_idle_single_and_multiple_titles() {
        assert_eq!(format_ongoing_tooltip(&[]), "DidaLike");
        assert_eq!(
            format_ongoing_tooltip(&["架构评审".into()]),
            "DidaLike · 1 个进行中提醒: 架构评审"
        );
        assert_eq!(
            format_ongoing_tooltip(&["架构评审".into(), "发布检查".into()]),
            "DidaLike · 2 个进行中提醒: 架构评审、发布检查"
        );
    }

    #[test]
    fn tray_toggle_check_state_syncs_on_success_and_reverts_on_error() {
        assert!(resolve_check_state_after_toggle(Ok(true), false));
        assert!(!resolve_check_state_after_toggle(Ok(false), true));
        // Revert to fallback actual state when toggling fails
        assert!(!resolve_check_state_after_toggle(Err("boom"), false));
        assert!(resolve_check_state_after_toggle(Err("boom"), true));

        assert_eq!(widget_kind_from_menu_id("widget-today"), Some("today"));
        assert_eq!(widget_kind_from_menu_id("widget-calendar"), Some("calendar"));
        assert_eq!(widget_kind_from_menu_id("widget-habits"), Some("habits"));
        assert_eq!(widget_kind_from_menu_id("widget-capsule"), Some("capsule"));
        assert_eq!(widget_kind_from_menu_id("autostart"), None);
    }
}
