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

    let widget_today =
        CheckMenuItem::with_id(app, "widget-today", "今日待办小部件", true, false, None::<&str>)?;
    let widget_calendar =
        CheckMenuItem::with_id(app, "widget-calendar", "日历小部件", true, false, None::<&str>)?;
    let widget_habits =
        CheckMenuItem::with_id(app, "widget-habits", "习惯打卡小部件", true, false, None::<&str>)?;
    let widget_capsule =
        CheckMenuItem::with_id(app, "widget-capsule", "番茄悬浮胶囊", true, false, None::<&str>)?;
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
            match id {
                "open-main" => {
                    let _ = windows::ensure_main_window(app_handle);
                }
                "quick-capture" => {
                    let _ = windows::toggle_quick_capture(app_handle, &db);
                }
                "widget-today" => {
                    let _ = windows::open_or_toggle_widget(app_handle, &db, "today", None);
                }
                "widget-calendar" => {
                    let _ = windows::open_or_toggle_widget(app_handle, &db, "calendar", None);
                }
                "widget-habits" => {
                    let _ = windows::open_or_toggle_widget(app_handle, &db, "habits", None);
                }
                "widget-capsule" => {
                    let _ = windows::open_or_toggle_widget(app_handle, &db, "capsule", None);
                }
                "autostart" => {
                    let current = desktop_win::autostart_is_enabled().unwrap_or(false);
                    if let Ok(actual) = desktop_win::set_autostart(!current) {
                        sync_autostart_check(app_handle, actual);
                    }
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
}
