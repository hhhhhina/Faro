use tauri::WebviewWindow;

/// Navigation direction decoded from Win32 mouse side buttons or browser app commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDirection {
    Back,
    Forward,
}

/// Decodes Win32 `WM_XBUTTONUP` (`HIWORD(wparam)` `XBUTTON1=1` / `XBUTTON2=2`) and
/// `WM_APPCOMMAND` (`GET_APPCOMMAND_LPARAM(lparam)` `APPCOMMAND_BROWSER_BACKWARD=1` /
/// `APPCOMMAND_BROWSER_FORWARD=2`) into a navigation direction.
pub fn decode_nav_message(msg: u32, wparam: usize, lparam: isize) -> Option<NavDirection> {
    const WM_XBUTTONUP: u32 = 0x020C;
    const WM_APPCOMMAND: u32 = 0x0319;
    const XBUTTON1: u16 = 0x0001;
    const XBUTTON2: u16 = 0x0002;
    const FAPPCOMMAND_MASK: u16 = 0xF000;
    const APPCOMMAND_BROWSER_BACKWARD: u16 = 1;
    const APPCOMMAND_BROWSER_FORWARD: u16 = 2;

    match msg {
        WM_XBUTTONUP => match ((wparam >> 16) & 0xFFFF) as u16 {
            XBUTTON1 => Some(NavDirection::Back),
            XBUTTON2 => Some(NavDirection::Forward),
            _ => None,
        },
        WM_APPCOMMAND => {
            let cmd = (((lparam as usize) >> 16) as u16) & !FAPPCOMMAND_MASK;
            match cmd {
                APPCOMMAND_BROWSER_BACKWARD => Some(NavDirection::Back),
                APPCOMMAND_BROWSER_FORWARD => Some(NavDirection::Forward),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Escapes text for safe insertion into Windows Toast XML templates and strips invalid XML 1.0
/// control characters. Callers pass the escaped text via environment variables instead of
/// interpolating it into PowerShell source code.
pub fn escape_powershell_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if (ch as u32) < 0x20 && !matches!(ch, '\t' | '\n' | '\r') {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn apply_soft_vibrancy(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    {
        let _ = window_vibrancy::apply_acrylic(window, None);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
    }
}

/// Applies native OS glass vibrancy on the main desktop window.
/// On Windows 11 uses DWM Mica (zero drag/resize lag, real desktop wallpaper translucency);
/// falls back gracefully to Acrylic on Windows 10.
pub fn apply_window_backdrop(window: &WebviewWindow, is_dark: bool, glass_style: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = window_vibrancy::clear_acrylic(window);
        let _ = window_vibrancy::clear_mica(window);
        let applied_mica = window_vibrancy::apply_mica(window, Some(is_dark)).is_ok();
        if !applied_mica {
            let tint = match (is_dark, glass_style) {
                (true, "liquid") => Some((14, 18, 30, 125)),
                (true, _) => Some((18, 22, 32, 175)),
                (false, "liquid") => Some((244, 248, 255, 115)),
                (false, _) => Some((246, 248, 252, 170)),
            };
            let _ = window_vibrancy::apply_acrylic(window, tint);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, is_dark, glass_style);
    }
}

/// Releases unused physical memory pages back to Windows when the main UI window closes to tray.
pub fn trim_working_set() {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn SetProcessWorkingSetSize(
                h_process: *mut core::ffi::c_void,
                dw_minimum_working_set_size: usize,
                dw_maximum_working_set_size: usize,
            ) -> i32;
        }
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }
}

/// Computes the top-left position for a bottom-right alert window within the given work area,
/// leaving `margin` pixels from the bottom-right edges and clamping to `(work_left, work_top)`.
pub fn compute_bottom_right_position(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    win_w: i32,
    win_h: i32,
    margin: i32,
) -> (i32, i32) {
    let safe_margin = margin.max(0);
    let safe_w = win_w.max(0);
    let safe_h = win_h.max(0);
    let x = work_right
        .saturating_sub(safe_w)
        .saturating_sub(safe_margin)
        .max(work_left);
    let y = work_bottom
        .saturating_sub(safe_h)
        .saturating_sub(safe_margin)
        .max(work_top);
    (x, y)
}

/// Validates that the autostart registry entry is a non-empty string value (`REG_SZ` or
/// `REG_EXPAND_SZ`). A UTF-16 null-terminated empty string has byte length 2.
pub fn is_autostart_registry_value_valid(value_type: u32, data_len: u32) -> bool {
    const REG_SZ_VALUE: u32 = 1;
    const REG_EXPAND_SZ_VALUE: u32 = 2;
    matches!(value_type, REG_SZ_VALUE | REG_EXPAND_SZ_VALUE) && data_len > 2
}

#[cfg(target_os = "windows")]
mod imp {
    use std::collections::HashMap;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, Once, OnceLock};

    use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, LRESULT, RECT, WPARAM,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos,
        SystemParametersInfoW, GWLP_WNDPROC, GWL_EXSTYLE, HWND_TOPMOST, SPI_GETWORKAREA,
        SWP_NOACTIVATE, SWP_SHOWWINDOW, WM_NCDESTROY, WNDPROC, WS_EX_NOACTIVATE, WS_EX_TOPMOST,
    };

    struct NavHookEntry {
        orig_wndproc: isize,
        app: AppHandle,
    }

    static NAV_HOOKS: OnceLock<Mutex<HashMap<isize, NavHookEntry>>> = OnceLock::new();

    fn nav_hooks() -> &'static Mutex<HashMap<isize, NavHookEntry>> {
        NAV_HOOKS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    unsafe extern "system" fn nav_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let key = hwnd as isize;
        let nav_dir = if msg == WM_NCDESTROY {
            None
        } else {
            super::decode_nav_message(msg, wparam, lparam)
        };
        let (orig_wndproc, app_opt) = {
            let mut map = match nav_hooks().lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if msg == WM_NCDESTROY {
                let orig = map.remove(&key).map(|entry| entry.orig_wndproc).unwrap_or(0);
                (orig, None)
            } else {
                match map.get(&key) {
                    Some(entry) => (entry.orig_wndproc, nav_dir.map(|_| entry.app.clone())),
                    None => (0, None),
                }
            }
        };

        if msg == WM_NCDESTROY && orig_wndproc != 0 {
            if unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) } == nav_wndproc as *const () as isize {
                let _ = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig_wndproc) };
            }
        } else if let (Some(dir), Some(app)) = (nav_dir, app_opt) {
            let event = match dir {
                super::NavDirection::Back => "faro://nav-back",
                super::NavDirection::Forward => "faro://nav-forward",
            };
            tauri::async_runtime::spawn(async move {
                let _ = app.emit(event, ());
            });
            return 1;
        }

        if orig_wndproc != 0 {
            let prev: WNDPROC = unsafe {
                Some(core::mem::transmute::<
                    isize,
                    unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
                >(orig_wndproc))
            };
            unsafe { CallWindowProcW(prev, hwnd, msg, wparam, lparam) }
        } else {
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }

    pub fn install_xbutton_nav_hook(window: &WebviewWindow) {
        let Ok(tauri_hwnd) = window.hwnd() else {
            return;
        };
        let hwnd = tauri_hwnd.0 as HWND;
        let key = hwnd as isize;
        if key == 0 {
            return;
        }

        let orig_wndproc = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
        if orig_wndproc == 0 || orig_wndproc == nav_wndproc as *const () as isize {
            return;
        }

        {
            let mut map = match nav_hooks().lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if map.contains_key(&key) {
                return;
            }
            map.insert(
                key,
                NavHookEntry {
                    orig_wndproc,
                    app: window.app_handle().clone(),
                },
            );
        }

        let prev =
            unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, nav_wndproc as *const () as isize) };
        if prev == 0 {
            let mut map = match nav_hooks().lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            map.remove(&key);
        }
    }

    const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE_NAME: &str = "Faro";
    const AUMID_KEY_PATH: &str = r"Software\Classes\AppUserModelId\com.faro.app";
    const AUMID_DISPLAY_NAME: &str = "Faro · 澄屿";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static REGISTER_AUMID: Once = Once::new();

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn position_and_show_alert_window(
        window: &WebviewWindow,
        width_logical: u32,
        height_logical: u32,
        steal_focus: bool,
    ) {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let has_work_area = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                &mut rect as *mut RECT as *mut core::ffi::c_void,
                0,
            ) != 0
        };
        if !has_work_area || rect.right <= rect.left || rect.bottom <= rect.top {
            if let Ok(Some(monitor)) = window.primary_monitor().or_else(|_| window.current_monitor())
            {
                let pos = monitor.position();
                let size = monitor.size();
                rect = RECT {
                    left: pos.x,
                    top: pos.y,
                    right: pos.x.saturating_add(size.width as i32),
                    bottom: pos.y.saturating_add(size.height as i32),
                };
            } else {
                let _ = window.show();
                if steal_focus {
                    let _ = window.set_focus();
                }
                return;
            }
        }

        let raw_scale = window.scale_factor().unwrap_or(1.0);
        let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
            raw_scale
        } else {
            1.0
        };
        let phys_w = (f64::from(width_logical) * scale).round() as i32;
        let phys_h = (f64::from(height_logical) * scale).round() as i32;
        let margin = (16.0 * scale).round() as i32;
        let (x, y) = super::compute_bottom_right_position(
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            phys_w,
            phys_h,
            margin,
        );

        let Ok(tauri_hwnd) = window.hwnd() else {
            let _ = window.show();
            if steal_focus {
                let _ = window.set_focus();
            }
            return;
        };
        let hwnd = tauri_hwnd.0 as HWND;

        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next_ex_style = if steal_focus {
                (ex_style & !(WS_EX_NOACTIVATE as isize)) | (WS_EX_TOPMOST as isize)
            } else {
                ex_style | (WS_EX_NOACTIVATE as isize) | (WS_EX_TOPMOST as isize)
            };
            if next_ex_style != ex_style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex_style);
            }
            let flags = if steal_focus {
                SWP_SHOWWINDOW
            } else {
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            };
            SetWindowPos(hwnd, HWND_TOPMOST, x, y, phys_w, phys_h, flags);
        }

        if steal_focus {
            let _ = window.set_focus();
        }
    }

    fn ensure_toast_aumid_registered() {
        REGISTER_AUMID.call_once(|| {
            let key_w = to_wide(AUMID_KEY_PATH);
            let value_name_w = to_wide("DisplayName");
            let display_w = to_wide(AUMID_DISPLAY_NAME);
            let mut hkey: HKEY = std::ptr::null_mut();
            let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, key_w.as_ptr(), &mut hkey) };
            if status == ERROR_SUCCESS {
                let _ = unsafe {
                    RegSetValueExW(
                        hkey,
                        value_name_w.as_ptr(),
                        0,
                        REG_SZ,
                        display_w.as_ptr() as *const u8,
                        (display_w.len() * std::mem::size_of::<u16>()) as u32,
                    )
                };
                unsafe {
                    RegCloseKey(hkey);
                }
            }
        });
    }

    fn has_valid_run_value(hkey: HKEY, value_name: &str) -> Result<bool, String> {
        let name_w = to_wide(value_name);
        let mut data_len: u32 = 0;
        let mut value_type: u32 = 0;
        let query_status = unsafe {
            RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                std::ptr::null_mut(),
                &mut value_type,
                std::ptr::null_mut(),
                &mut data_len,
            )
        };
        if query_status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if query_status != ERROR_SUCCESS {
            return Err(format!(
                "failed to query autostart registry value '{value_name}' (code {query_status})"
            ));
        }
        Ok(super::is_autostart_registry_value_valid(value_type, data_len))
    }

    pub fn autostart_is_enabled() -> Result<bool, String> {
        let key_w = to_wide(RUN_KEY_PATH);
        let mut hkey: HKEY = std::ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_READ, &mut hkey) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(format!("failed to open autostart registry key (code {status})"));
        }

        let current = has_valid_run_value(hkey, RUN_VALUE_NAME);
        unsafe {
            RegCloseKey(hkey);
        }
        current
    }

    pub fn set_autostart(enabled: bool) -> Result<bool, String> {
        let key_w = to_wide(RUN_KEY_PATH);
        let name_w = to_wide(RUN_VALUE_NAME);
        let mut hkey: HKEY = std::ptr::null_mut();

        if enabled {
            let exe = std::env::current_exe()
                .map_err(|err| format!("failed to resolve executable path: {err}"))?;
            let command = format!("\"{}\" --silent", exe.to_string_lossy());
            let value_w = to_wide(&command);
            let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, key_w.as_ptr(), &mut hkey) };
            if status != ERROR_SUCCESS {
                return Err(format!("failed to open autostart registry key (code {status})"));
            }
            let set_status = unsafe {
                RegSetValueExW(
                    hkey,
                    name_w.as_ptr(),
                    0,
                    REG_SZ,
                    value_w.as_ptr() as *const u8,
                    (value_w.len() * std::mem::size_of::<u16>()) as u32,
                )
            };
            unsafe {
                RegCloseKey(hkey);
            }
            if set_status != ERROR_SUCCESS {
                return Err(format!(
                    "failed to write autostart registry value (code {set_status})"
                ));
            }
            Ok(true)
        } else {
            let status = unsafe {
                RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_SET_VALUE, &mut hkey)
            };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(false);
            }
            if status != ERROR_SUCCESS {
                return Err(format!("failed to open autostart registry key (code {status})"));
            }
            let del_current = unsafe { RegDeleteValueW(hkey, name_w.as_ptr()) };
            unsafe {
                RegCloseKey(hkey);
            }
            if del_current != ERROR_SUCCESS && del_current != ERROR_FILE_NOT_FOUND {
                return Err(format!(
                    "failed to delete autostart registry value (code {del_current})"
                ));
            }
            Ok(false)
        }
    }

    pub fn show_windows_toast(title: &str, body: &str) {
        ensure_toast_aumid_registered();
        let safe_title = super::escape_powershell_xml(title);
        let safe_body = super::escape_powershell_xml(body);
        const SCRIPT: &str = r#"try {
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime] | Out-Null
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$($env:FARO_TOAST_TITLE)</text><text>$($env:FARO_TOAST_BODY)</text></binding></visual></toast>")
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('com.faro.app').Show($toast)
} catch {}"#;

        let _ = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                SCRIPT,
            ])
            .env("FARO_TOAST_TITLE", safe_title)
            .env("FARO_TOAST_BODY", safe_body)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use tauri::WebviewWindow;

    pub fn position_and_show_alert_window(
        window: &WebviewWindow,
        _width_logical: u32,
        _height_logical: u32,
        steal_focus: bool,
    ) {
        let _ = window.show();
        if steal_focus {
            let _ = window.set_focus();
        }
    }

    pub fn autostart_is_enabled() -> Result<bool, String> {
        Ok(false)
    }

    pub fn set_autostart(_enabled: bool) -> Result<bool, String> {
        Ok(false)
    }

    pub fn show_windows_toast(_title: &str, _body: &str) {}

    pub fn install_xbutton_nav_hook(_window: &WebviewWindow) {}
}

pub use imp::{
    autostart_is_enabled, install_xbutton_nav_hook, position_and_show_alert_window,
    set_autostart, show_windows_toast,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_powershell_xml_safely_sanitizes_toast_title_and_body() {
        let raw = "周报 & <计划> \"A\" 'B' $(Get-Date)\u{0000}\u{0007}\n换行\t制表";
        let escaped = escape_powershell_xml(raw);
        assert_eq!(
            escaped,
            "周报 &amp; &lt;计划&gt; &quot;A&quot; &apos;B&apos; $(Get-Date)\n换行\t制表"
        );
        assert!(!escaped.contains('\u{0000}'));
        assert!(!escaped.contains('\u{0007}'));
    }

    #[test]
    fn autostart_registry_value_check_requires_non_empty_string_type() {
        // REG_SZ = 1, REG_EXPAND_SZ = 2
        assert!(is_autostart_registry_value_valid(1, 20));
        assert!(is_autostart_registry_value_valid(2, 20));
        assert!(!is_autostart_registry_value_valid(1, 2));
        assert!(!is_autostart_registry_value_valid(1, 0));
        assert!(!is_autostart_registry_value_valid(4, 20)); // REG_DWORD
        assert!(!is_autostart_registry_value_valid(3, 20)); // REG_BINARY
    }

    #[test]
    fn compute_bottom_right_position_respects_work_area_and_clamps() {
        // Standard 1920x1080 display with 40px bottom taskbar -> work area 0..1920, 0..1040
        assert_eq!(
            compute_bottom_right_position(0, 0, 1920, 1040, 400, 310, 16),
            (1504, 714)
        );
        // Taskbar docked on top (48px) and left (64px)
        assert_eq!(
            compute_bottom_right_position(64, 48, 1920, 1080, 400, 310, 16),
            (1504, 754)
        );
        // Tiny monitor / oversized alert clamps to work area top-left origin
        assert_eq!(
            compute_bottom_right_position(64, 48, 320, 260, 400, 310, 16),
            (64, 48)
        );
        // Negative margin treated as 0
        assert_eq!(
            compute_bottom_right_position(0, 0, 1000, 800, 400, 310, -10),
            (600, 490)
        );
    }

    #[test]
    fn xbutton_and_appcommand_decode_back_and_forward_cleanly() {
        const WM_XBUTTONUP_CODE: u32 = 0x020C;
        const WM_APPCOMMAND_CODE: u32 = 0x0319;
        const WM_LBUTTONUP_CODE: u32 = 0x0202;

        // XBUTTON1 (1) / XBUTTON2 (2) in HIWORD(wparam)
        assert_eq!(
            decode_nav_message(WM_XBUTTONUP_CODE, 1 << 16, 0),
            Some(NavDirection::Back)
        );
        assert_eq!(
            decode_nav_message(WM_XBUTTONUP_CODE, 2 << 16, 0),
            Some(NavDirection::Forward)
        );
        assert_eq!(decode_nav_message(WM_XBUTTONUP_CODE, 3 << 16, 0), None);
        assert_eq!(decode_nav_message(WM_LBUTTONUP_CODE, 1 << 16, 0), None);

        // APPCOMMAND_BROWSER_BACKWARD (1) / FORWARD (2) in HIWORD(lparam) & 0x0FFF (masking FAPPCOMMAND_MOUSE 0x8000)
        assert_eq!(
            decode_nav_message(WM_APPCOMMAND_CODE, 0, ((0x8000u32 | 1) << 16) as i32 as isize),
            Some(NavDirection::Back)
        );
        assert_eq!(
            decode_nav_message(WM_APPCOMMAND_CODE, 0, ((0x8000u32 | 2) << 16) as i32 as isize),
            Some(NavDirection::Forward)
        );
        // Volume mute / unrelated appcommand ignored
        assert_eq!(
            decode_nav_message(WM_APPCOMMAND_CODE, 0, ((0x8000u32 | 8) << 16) as i32 as isize),
            None
        );
    }
}
