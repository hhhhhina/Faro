use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use dida_core::{DidaDb, DueReminder, ThemeRepo, WidgetStyle};

use crate::{desktop_win, tray};

pub const MAIN_WINDOW_LABEL: &str = "main";
pub const TOGGLEABLE_WIDGET_KINDS: [&str; 4] = ["today", "calendar", "habits", "capsule"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetLayer {
    Desktop,
    AlwaysOnTop,
    Spotlight,
    Alert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetDescriptor {
    pub kind: &'static str,
    pub label: &'static str,
    pub url: &'static str,
    pub title: &'static str,
    pub default_width: u32,
    pub default_height: u32,
    pub layer: WidgetLayer,
    pub resizable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetRuntimeInfo {
    pub kind: String,
    pub label: String,
    pub title: String,
    pub open: bool,
    pub locked: bool,
    pub opacity: f64,
    pub blur_px: f64,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
}

/// Tracks whether the application should exit when the last window (e.g., `"main"`) closes.
/// Closing `"main"` destroys its WebView2 instance to release RAM while keeping the tray alive;
/// only explicit tray quit flips `allow_exit` to `true`.
pub struct TrayLifecycle {
    allow_exit: AtomicBool,
}

impl Default for TrayLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl TrayLifecycle {
    pub fn new() -> Self {
        Self {
            allow_exit: AtomicBool::new(false),
        }
    }

    pub fn is_exit_allowed(&self) -> bool {
        self.allow_exit.load(Ordering::Acquire)
    }

    pub fn allow_exit(&self) {
        self.allow_exit.store(true, Ordering::Release);
    }

    pub fn should_prevent_exit(&self) -> bool {
        !self.is_exit_allowed()
    }
}

pub fn resolve_widget_descriptor(kind: &str) -> Result<WidgetDescriptor, String> {
    match kind {
        "today" => Ok(WidgetDescriptor {
            kind: "today",
            label: "widget-today",
            url: "widget.html?kind=today",
            title: "DidaLike · 今日待办",
            default_width: 340,
            default_height: 480,
            layer: WidgetLayer::Desktop,
            resizable: true,
        }),
        "calendar" => Ok(WidgetDescriptor {
            kind: "calendar",
            label: "widget-calendar",
            url: "widget.html?kind=calendar",
            title: "DidaLike · 日历",
            default_width: 420,
            default_height: 420,
            layer: WidgetLayer::Desktop,
            resizable: true,
        }),
        "habits" => Ok(WidgetDescriptor {
            kind: "habits",
            label: "widget-habits",
            url: "widget.html?kind=habits",
            title: "DidaLike · 习惯打卡",
            default_width: 340,
            default_height: 380,
            layer: WidgetLayer::Desktop,
            resizable: true,
        }),
        "capsule" => Ok(WidgetDescriptor {
            kind: "capsule",
            label: "widget-capsule",
            url: "widget.html?kind=capsule",
            title: "DidaLike · 番茄胶囊",
            default_width: 260,
            default_height: 64,
            layer: WidgetLayer::AlwaysOnTop,
            resizable: false,
        }),
        "quick-capture" => Ok(WidgetDescriptor {
            kind: "quick-capture",
            label: "quick-capture",
            url: "widget.html?kind=quick-capture",
            title: "DidaLike · 快速添加",
            default_width: 560,
            default_height: 140,
            layer: WidgetLayer::Spotlight,
            resizable: false,
        }),
        "strong-alert" => Ok(WidgetDescriptor {
            kind: "strong-alert",
            label: "strong-alert",
            url: "widget.html?kind=alert",
            title: "DidaLike · 强提醒",
            default_width: 420,
            default_height: 260,
            layer: WidgetLayer::Alert,
            resizable: false,
        }),
        other => Err(format!("unknown widget kind: {other}")),
    }
}

fn info_from_style(desc: WidgetDescriptor, style: &WidgetStyle, open: bool) -> WidgetRuntimeInfo {
    WidgetRuntimeInfo {
        kind: desc.kind.to_string(),
        label: desc.label.to_string(),
        title: desc.title.to_string(),
        open,
        locked: style.locked,
        opacity: style.opacity,
        blur_px: style.blur_px,
        x: style.x,
        y: style.y,
        width: style.width.unwrap_or(desc.default_width),
        height: style.height.unwrap_or(desc.default_height),
    }
}

fn attach_desktop_layer(win: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    {
        if let Ok(hwnd) = win.hwnd() {
            desktop_win::attach_widget_to_desktop(hwnd.0 as isize);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = win;
    }
}

pub fn ensure_main_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    if let Some(win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return Ok(win);
    }

    let win = WebviewWindowBuilder::new(
        app,
        MAIN_WINDOW_LABEL,
        WebviewUrl::App("index.html".into()),
    )
    .title("DidaLike")
    .inner_size(1240.0, 820.0)
    .min_inner_size(900.0, 600.0)
    .decorations(false)
    .transparent(true)
    .resizable(true)
    .center()
    .shadow(true)
    .build()
    .map_err(|err| format!("failed to create main window: {err}"))?;

    let _ = win.set_focus();
    Ok(win)
}

pub fn is_widget_open(app: &AppHandle, kind: &str) -> bool {
    let Ok(desc) = resolve_widget_descriptor(kind) else {
        return false;
    };
    app.get_webview_window(desc.label)
        .and_then(|win| win.is_visible().ok())
        .unwrap_or(false)
}

pub fn list_widgets_state(app: &AppHandle, db: &DidaDb) -> Result<Vec<WidgetRuntimeInfo>, String> {
    let appearance = ThemeRepo::load_local_appearance(db).map_err(|err| err.to_string())?;
    let default_style = WidgetStyle::default();
    let mut items = Vec::with_capacity(TOGGLEABLE_WIDGET_KINDS.len());
    for kind in TOGGLEABLE_WIDGET_KINDS {
        let desc = resolve_widget_descriptor(kind)?;
        let style = appearance.widget_styles.get(kind).unwrap_or(&default_style);
        let open = app
            .get_webview_window(desc.label)
            .and_then(|win| win.is_visible().ok())
            .unwrap_or(false);
        items.push(info_from_style(desc, style, open));
    }
    Ok(items)
}

pub fn open_or_toggle_widget(
    app: &AppHandle,
    db: &DidaDb,
    kind: &str,
    open: Option<bool>,
) -> Result<WidgetRuntimeInfo, String> {
    let desc = resolve_widget_descriptor(kind)?;
    let appearance = ThemeRepo::load_local_appearance(db).map_err(|err| err.to_string())?;
    let style = appearance
        .widget_styles
        .get(desc.kind)
        .cloned()
        .unwrap_or_default();

    let existing = app.get_webview_window(desc.label);
    let currently_open = existing
        .as_ref()
        .and_then(|win| win.is_visible().ok())
        .unwrap_or(false);
    let should_open = open.unwrap_or(!currently_open);

    if !should_open {
        if let Some(win) = existing {
            if desc.layer == WidgetLayer::Spotlight {
                let _ = win.hide();
            } else {
                let _ = win.close();
            }
        }
        tray::sync_widget_check(app, desc.kind, false);
        return Ok(info_from_style(desc, &style, false));
    }

    if let Some(win) = existing {
        let _ = win.show();
        let _ = win.unminimize();
        match desc.layer {
            WidgetLayer::Desktop => {
                attach_desktop_layer(&win);
                let _ = win.set_ignore_cursor_events(style.locked);
            }
            WidgetLayer::AlwaysOnTop | WidgetLayer::Spotlight | WidgetLayer::Alert => {
                let _ = win.set_focus();
            }
        }
        tray::sync_widget_check(app, desc.kind, true);
        return Ok(info_from_style(desc, &style, true));
    }

    let width = style.width.unwrap_or(desc.default_width);
    let height = style.height.unwrap_or(desc.default_height);
    let always_on_top = matches!(
        desc.layer,
        WidgetLayer::AlwaysOnTop | WidgetLayer::Spotlight | WidgetLayer::Alert
    );

    let mut builder = WebviewWindowBuilder::new(app, desc.label, WebviewUrl::App(desc.url.into()))
        .title(desc.title)
        .inner_size(f64::from(width), f64::from(height))
        .decorations(false)
        .transparent(true)
        .resizable(desc.resizable)
        .shadow(desc.layer != WidgetLayer::Desktop)
        .skip_taskbar(true)
        .always_on_top(always_on_top);

    match desc.layer {
        WidgetLayer::Spotlight | WidgetLayer::Alert => {
            builder = builder.center();
        }
        WidgetLayer::Desktop | WidgetLayer::AlwaysOnTop => {
            if let (Some(x), Some(y)) = (style.x, style.y) {
                builder = builder.position(f64::from(x), f64::from(y));
            }
        }
    }

    let win = builder
        .build()
        .map_err(|err| format!("failed to open widget window '{}': {err}", desc.label))?;

    desktop_win::apply_soft_vibrancy(&win);

    match desc.layer {
        WidgetLayer::Desktop => {
            attach_desktop_layer(&win);
            if style.locked {
                let _ = win.set_ignore_cursor_events(true);
            }
        }
        WidgetLayer::Spotlight => {
            let win_for_event = win.clone();
            win.on_window_event(move |event| {
                if let WindowEvent::Focused(false) = event {
                    let _ = win_for_event.hide();
                }
            });
            let _ = win.set_focus();
        }
        WidgetLayer::Alert => {
            let app_for_alert = app.clone();
            win.on_window_event(move |event| {
                if matches!(event, WindowEvent::Destroyed) {
                    if let Some(state) = app_for_alert.try_state::<crate::commands::AppState>() {
                        if let Ok(mut guard) = state.active_alert.lock() {
                            *guard = None;
                        }
                    }
                }
            });
            let _ = win.set_focus();
        }
        WidgetLayer::AlwaysOnTop => {}
    }

    if TOGGLEABLE_WIDGET_KINDS.contains(&desc.kind) {
        let app_for_destroy = app.clone();
        let kind_owned = desc.kind;
        win.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed) {
                tray::sync_widget_check(&app_for_destroy, kind_owned, false);
            }
        });
    }

    tray::sync_widget_check(app, desc.kind, true);
    Ok(info_from_style(desc, &style, true))
}

pub fn toggle_quick_capture(app: &AppHandle, db: &DidaDb) -> Result<(), String> {
    open_or_toggle_widget(app, db, "quick-capture", None).map(|_| ())
}

pub fn open_strong_alert(
    app: &AppHandle,
    db: &DidaDb,
    payload: &DueReminder,
) -> Result<(), String> {
    open_or_toggle_widget(app, db, "strong-alert", Some(true))?;
    let _ = app.emit("dida://strong-alert", payload);
    Ok(())
}

pub fn set_widget_locked(
    app: &AppHandle,
    db: &DidaDb,
    kind: &str,
    locked: bool,
) -> Result<WidgetRuntimeInfo, String> {
    let desc = resolve_widget_descriptor(kind)?;
    let mut appearance = ThemeRepo::load_local_appearance(db).map_err(|err| err.to_string())?;
    let style = appearance
        .widget_styles
        .entry(desc.kind.to_string())
        .or_default();
    style.locked = locked;
    let updated_style = style.clone();
    ThemeRepo::save_local_appearance(db, &appearance).map_err(|err| err.to_string())?;

    let mut open = false;
    if let Some(win) = app.get_webview_window(desc.label) {
        open = win.is_visible().unwrap_or(false);
        if desc.layer == WidgetLayer::Desktop {
            let _ = win.set_ignore_cursor_events(locked);
        }
    }
    let _ = app.emit("dida://widget-style-changed", desc.kind);
    Ok(info_from_style(desc, &updated_style, open))
}

pub fn save_widget_geometry(
    app: &AppHandle,
    db: &DidaDb,
    kind: &str,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let desc = resolve_widget_descriptor(kind)?;
    let mut appearance = ThemeRepo::load_local_appearance(db).map_err(|err| err.to_string())?;
    let style = appearance
        .widget_styles
        .entry(desc.kind.to_string())
        .or_default();
    style.x = Some(x);
    style.y = Some(y);
    style.width = Some(width);
    style.height = Some(height);
    ThemeRepo::save_local_appearance(db, &appearance).map_err(|err| err.to_string())?;
    let _ = app.emit("dida://widget-style-changed", desc.kind);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_lifecycle_prevents_exit_on_main_close_and_allows_exit_only_after_explicit_quit() {
        let lifecycle = TrayLifecycle::new();
        assert!(!lifecycle.is_exit_allowed());
        assert!(lifecycle.should_prevent_exit());

        lifecycle.allow_exit();
        assert!(lifecycle.is_exit_allowed());
        assert!(!lifecycle.should_prevent_exit());
    }

    #[test]
    fn widget_kind_maps_to_expected_label_url_and_default_dimensions() {
        let cases = [
            ("today", "widget-today", "widget.html?kind=today", 340, 480, WidgetLayer::Desktop, true),
            ("calendar", "widget-calendar", "widget.html?kind=calendar", 420, 420, WidgetLayer::Desktop, true),
            ("habits", "widget-habits", "widget.html?kind=habits", 340, 380, WidgetLayer::Desktop, true),
            ("capsule", "widget-capsule", "widget.html?kind=capsule", 260, 64, WidgetLayer::AlwaysOnTop, false),
            ("quick-capture", "quick-capture", "widget.html?kind=quick-capture", 560, 140, WidgetLayer::Spotlight, false),
            ("strong-alert", "strong-alert", "widget.html?kind=alert", 420, 260, WidgetLayer::Alert, false),
        ];

        for (kind, label, url, w, h, layer, resizable) in cases {
            let desc = resolve_widget_descriptor(kind).expect("descriptor must resolve");
            assert_eq!(desc.kind, kind);
            assert_eq!(desc.label, label);
            assert_eq!(desc.url, url);
            assert_eq!(desc.default_width, w);
            assert_eq!(desc.default_height, h);
            assert_eq!(desc.layer, layer);
            assert_eq!(desc.resizable, resizable);
        }

        assert!(resolve_widget_descriptor("unknown").is_err());
    }
}
