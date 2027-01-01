#[cfg(desktop)]
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
#[cfg(desktop)]
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
#[cfg(not(desktop))]
use tauri::{AppHandle, Emitter};

#[cfg(desktop)]
use faro_core::{FaroDb, DueReminder, SettingsRepo, ThemeRepo, WidgetStyle};
#[cfg(not(desktop))]
use faro_core::{FaroDb, ThemeRepo, WidgetStyle};

#[cfg(desktop)]
use crate::{desktop_win, tray};

#[cfg(desktop)]
pub const MAIN_WINDOW_LABEL: &str = "main";
pub const ALERT_WINDOW_LABEL: &str = "strong-alert";
pub const TOGGLEABLE_WIDGET_KINDS: [&str; 1] = ["capsule"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetLayer {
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
#[cfg(desktop)]
pub struct TrayLifecycle {
    allow_exit: AtomicBool,
}

#[cfg(desktop)]
impl Default for TrayLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(desktop)]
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
        "capsule" => Ok(WidgetDescriptor {
            kind: "capsule",
            label: "widget-capsule",
            url: "widget.html?kind=capsule",
            title: "Faro · 番茄胶囊",
            default_width: 204,
            default_height: 48,
            layer: WidgetLayer::AlwaysOnTop,
            resizable: false,
        }),
        "quick-capture" => Ok(WidgetDescriptor {
            kind: "quick-capture",
            label: "quick-capture",
            url: "widget.html?kind=quick-capture",
            title: "Faro · 快速添加",
            default_width: 560,
            default_height: 140,
            layer: WidgetLayer::Spotlight,
            resizable: false,
        }),
        "strong-alert" => Ok(WidgetDescriptor {
            kind: "strong-alert",
            label: "strong-alert",
            url: "widget.html?kind=alert",
            title: "Faro · 日程提醒",
            default_width: 360,
            default_height: 190,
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
        width: if desc.layer == WidgetLayer::Alert || !desc.resizable {
            desc.default_width
        } else {
            style.width.unwrap_or(desc.default_width)
        },
        height: if desc.layer == WidgetLayer::Alert || !desc.resizable {
            desc.default_height
        } else {
            style.height.unwrap_or(desc.default_height)
        },
    }
}

#[cfg(desktop)]
pub fn apply_main_backdrop_from_db(win: &WebviewWindow, db: &FaroDb) {
    let theme = ThemeRepo::load_theme(db).unwrap_or_default();
    let is_dark = matches!(theme.color_mode, faro_core::ColorMode::Dark);
    let glass_style = match theme.glass_style {
        faro_core::GlassStyle::Liquid => "liquid",
        faro_core::GlassStyle::Frosted => "frosted",
    };
    desktop_win::apply_window_backdrop(win, is_dark, glass_style);
}

#[cfg(desktop)]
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
    .title("Faro · 澄屿")
    .inner_size(1240.0, 820.0)
    .min_inner_size(900.0, 600.0)
    .decorations(false)
    .transparent(true)
    .resizable(true)
    .center()
    .shadow(true)
    .build()
    .map_err(|err| format!("failed to create main window: {err}"))?;

    if let Some(state) = app.try_state::<crate::commands::AppState>() {
        apply_main_backdrop_from_db(&win, &state.db);
    } else {
        desktop_win::apply_window_backdrop(&win, false, "liquid");
    }

    desktop_win::install_xbutton_nav_hook(&win);

    let _ = win.set_focus();
    Ok(win)
}

#[cfg(desktop)]
pub fn is_widget_open(app: &AppHandle, kind: &str) -> bool {
    let Ok(desc) = resolve_widget_descriptor(kind) else {
        return false;
    };
    app.get_webview_window(desc.label)
        .and_then(|win| win.is_visible().ok())
        .unwrap_or(false)
}

pub fn list_widgets_state(app: &AppHandle, db: &FaroDb) -> Result<Vec<WidgetRuntimeInfo>, String> {
    #[cfg(not(desktop))]
    {
        let _ = (app, db);
        return Ok(Vec::new());
    }
    #[cfg(desktop)]
    {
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
}

pub fn open_or_toggle_widget(
    app: &AppHandle,
    db: &FaroDb,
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

    #[cfg(not(desktop))]
    {
        let _ = (app, open);
        return Ok(info_from_style(desc, &style, false));
    }

    #[cfg(desktop)]
    {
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
            if desc.layer == WidgetLayer::Alert {
                let settings = SettingsRepo::load_device_reminder_settings(db).unwrap_or_default();
                desktop_win::position_and_show_alert_window(
                    &win,
                    desc.default_width,
                    desc.default_height,
                    settings.windows_popup_steal_focus,
                );
            } else {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
            tray::sync_widget_check(app, desc.kind, true);
            return Ok(info_from_style(desc, &style, true));
        }

        let (width, height) = if desc.layer == WidgetLayer::Alert || !desc.resizable {
            (desc.default_width, desc.default_height)
        } else {
            (
                style.width.unwrap_or(desc.default_width),
                style.height.unwrap_or(desc.default_height),
            )
        };

        let mut builder =
            WebviewWindowBuilder::new(app, desc.label, WebviewUrl::App(desc.url.into()))
                .title(desc.title)
                .inner_size(f64::from(width), f64::from(height))
                .decorations(false)
                .transparent(true)
                .resizable(desc.resizable)
                .shadow(desc.layer != WidgetLayer::AlwaysOnTop)
                .skip_taskbar(true)
                .always_on_top(true);

        match desc.layer {
            WidgetLayer::Spotlight => {
                builder = builder.center();
            }
            WidgetLayer::Alert => {
                builder = builder.visible(false);
            }
            WidgetLayer::AlwaysOnTop => {
                if let (Some(x), Some(y)) = (style.x, style.y) {
                    builder = builder.position(f64::from(x), f64::from(y));
                }
            }
        }

        let win = builder
            .build()
            .map_err(|err| format!("failed to open widget window '{}': {err}", desc.label))?;

        // Pill capsule uses pure transparent CSS liquid-pill (avoid rectangular Win32 acrylic square halo).
        if desc.layer != WidgetLayer::AlwaysOnTop {
            desktop_win::apply_soft_vibrancy(&win);
        }

        match desc.layer {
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
                let settings = SettingsRepo::load_device_reminder_settings(db).unwrap_or_default();
                desktop_win::position_and_show_alert_window(
                    &win,
                    width,
                    height,
                    settings.windows_popup_steal_focus,
                );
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
}

pub fn toggle_quick_capture(app: &AppHandle, db: &FaroDb) -> Result<(), String> {
    #[cfg(desktop)]
    {
        open_or_toggle_widget(app, db, "quick-capture", None).map(|_| ())
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, db);
        Ok(())
    }
}

#[cfg(desktop)]
pub fn open_reminder_alert(
    app: &AppHandle,
    db: &FaroDb,
    payload: &DueReminder,
) -> Result<(), String> {
    open_or_toggle_widget(app, db, "strong-alert", Some(true))?;
    let _ = app.emit("faro://strong-alert", payload);
    Ok(())
}

pub fn set_widget_locked(
    app: &AppHandle,
    db: &FaroDb,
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

    #[cfg(desktop)]
    let open = app
        .get_webview_window(desc.label)
        .and_then(|win| win.is_visible().ok())
        .unwrap_or(false);
    #[cfg(not(desktop))]
    let open = false;
    let _ = app.emit("faro://widget-style-changed", desc.kind);
    Ok(info_from_style(desc, &updated_style, open))
}

pub fn save_widget_geometry(
    app: &AppHandle,
    db: &FaroDb,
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
    let _ = app.emit("faro://widget-style-changed", desc.kind);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(desktop)]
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
        assert_eq!(TOGGLEABLE_WIDGET_KINDS, ["capsule"]);
        let cases = [
            ("capsule", "widget-capsule", "widget.html?kind=capsule", 204, 48, WidgetLayer::AlwaysOnTop, false),
            ("quick-capture", "quick-capture", "widget.html?kind=quick-capture", 560, 140, WidgetLayer::Spotlight, false),
            ("strong-alert", "strong-alert", "widget.html?kind=alert", 360, 190, WidgetLayer::Alert, false),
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

        for removed in ["today", "calendar", "habits", "unknown"] {
            assert!(
                resolve_widget_descriptor(removed).is_err(),
                "widget kind '{removed}' must be rejected"
            );
        }
    }

    #[test]
    fn widget_descriptors_use_faro_branding_and_bottom_right_alert_dimensions() {
        let capsule = resolve_widget_descriptor("capsule").unwrap();
        assert_eq!(capsule.title, "Faro · 番茄胶囊");
        let quick = resolve_widget_descriptor("quick-capture").unwrap();
        assert_eq!(quick.title, "Faro · 快速添加");
        let alert = resolve_widget_descriptor("strong-alert").unwrap();
        assert_eq!(alert.title, "Faro · 日程提醒");
        assert_eq!(alert.default_width, 360);
        assert_eq!(alert.default_height, 190);
        assert_eq!(alert.layer, WidgetLayer::Alert);
    }

    #[test]
    fn non_resizable_capsule_ignores_legacy_persisted_dimensions() {
        let capsule = resolve_widget_descriptor("capsule").unwrap();
        let legacy_style = WidgetStyle {
            x: Some(1447),
            y: Some(95),
            width: Some(260),
            height: Some(64),
            ..WidgetStyle::default()
        };
        let info = info_from_style(capsule, &legacy_style, true);
        assert_eq!(info.x, Some(1447));
        assert_eq!(info.y, Some(95));
        assert_eq!(info.width, 204);
        assert_eq!(info.height, 48);
    }
}
