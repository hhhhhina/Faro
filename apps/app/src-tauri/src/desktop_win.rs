use tauri::WebviewWindow;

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

/// Chooses the top-level desktop owner HWND for `GWLP_HWNDPARENT`.
/// Win32 expects a top-level owner (`Progman` or the `WorkerW` hosting `SHELLDLL_DefView`),
/// never the child `SHELLDLL_DefView` window itself.
pub fn choose_desktop_owner_hwnd(
    shelldll_under_progman: bool,
    progman_hwnd: isize,
    worker_w_host_hwnd: isize,
) -> isize {
    if shelldll_under_progman && progman_hwnd != 0 {
        progman_hwnd
    } else if worker_w_host_hwnd != 0 {
        worker_w_host_hwnd
    } else {
        progman_hwnd
    }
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
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::Once;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, FindWindowW, GetWindowLongPtrW, SetWindowLongPtrW,
        SetWindowPos, GWLP_HWNDPARENT, GWL_EXSTYLE, HWND_BOTTOM, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE_NAME: &str = "DidaLike";
    const AUMID_KEY_PATH: &str = r"Software\Classes\AppUserModelId\com.didalike.app";
    const AUMID_DISPLAY_NAME: &str = "DidaLike";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static REGISTER_AUMID: Once = Once::new();

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    struct DesktopSearch {
        shelldll_class: Vec<u16>,
        host_hwnd: HWND,
    }

    unsafe extern "system" fn enum_find_shelldll_host(hwnd: HWND, lparam: isize) -> i32 {
        let search = lparam as *mut DesktopSearch;
        if search.is_null() {
            return 0;
        }
        let found_child = FindWindowExW(
            hwnd,
            std::ptr::null_mut(),
            (*search).shelldll_class.as_ptr(),
            std::ptr::null(),
        );
        if !found_child.is_null() {
            (*search).host_hwnd = hwnd;
            return 0;
        }
        1
    }

    fn find_desktop_owner() -> HWND {
        unsafe {
            let progman_class = to_wide("Progman");
            let shelldll_class = to_wide("SHELLDLL_DefView");
            let progman = FindWindowW(progman_class.as_ptr(), std::ptr::null());
            let shelldll_under_progman = !progman.is_null()
                && !FindWindowExW(
                    progman,
                    std::ptr::null_mut(),
                    shelldll_class.as_ptr(),
                    std::ptr::null(),
                )
                .is_null();

            let worker_w_host = if shelldll_under_progman {
                std::ptr::null_mut()
            } else {
                let mut search = DesktopSearch {
                    shelldll_class,
                    host_hwnd: std::ptr::null_mut(),
                };
                EnumWindows(
                    Some(enum_find_shelldll_host),
                    &mut search as *mut DesktopSearch as isize,
                );
                search.host_hwnd
            };

            super::choose_desktop_owner_hwnd(
                shelldll_under_progman,
                progman as isize,
                worker_w_host as isize,
            ) as HWND
        }
    }

    pub fn attach_widget_to_desktop(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        let target = hwnd as HWND;
        let owner = find_desktop_owner();
        unsafe {
            if !owner.is_null() {
                SetWindowLongPtrW(target, GWLP_HWNDPARENT, owner as isize);
            }
            let ex_style = GetWindowLongPtrW(target, GWL_EXSTYLE);
            let next_style = (ex_style | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(target, GWL_EXSTYLE, next_style);
            SetWindowPos(
                target,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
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

    pub fn autostart_is_enabled() -> Result<bool, String> {
        let key_w = to_wide(RUN_KEY_PATH);
        let name_w = to_wide(RUN_VALUE_NAME);
        let mut hkey: HKEY = std::ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_READ, &mut hkey) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(format!("failed to open autostart registry key (code {status})"));
        }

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
        unsafe {
            RegCloseKey(hkey);
        }
        if query_status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if query_status != ERROR_SUCCESS {
            return Err(format!(
                "failed to query autostart registry value (code {query_status})"
            ));
        }
        Ok(super::is_autostart_registry_value_valid(value_type, data_len))
    }

    pub fn set_autostart(enabled: bool) -> Result<bool, String> {
        let key_w = to_wide(RUN_KEY_PATH);
        let name_w = to_wide(RUN_VALUE_NAME);
        let mut hkey: HKEY = std::ptr::null_mut();

        if enabled {
            let exe = std::env::current_exe()
                .map_err(|err| format!("failed to resolve executable path: {err}"))?;
            let command = format!("\"{}\"", exe.to_string_lossy());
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
            let del_status = unsafe { RegDeleteValueW(hkey, name_w.as_ptr()) };
            unsafe {
                RegCloseKey(hkey);
            }
            if del_status != ERROR_SUCCESS && del_status != ERROR_FILE_NOT_FOUND {
                return Err(format!(
                    "failed to delete autostart registry value (code {del_status})"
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
$xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$($env:DIDA_TOAST_TITLE)</text><text>$($env:DIDA_TOAST_BODY)</text></binding></visual></toast>")
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('com.didalike.app').Show($toast)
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
            .env("DIDA_TOAST_TITLE", safe_title)
            .env("DIDA_TOAST_BODY", safe_body)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub fn attach_widget_to_desktop(_hwnd: isize) {}

    pub fn autostart_is_enabled() -> Result<bool, String> {
        Ok(false)
    }

    pub fn set_autostart(_enabled: bool) -> Result<bool, String> {
        Ok(false)
    }

    pub fn show_windows_toast(_title: &str, _body: &str) {}
}

pub use imp::{attach_widget_to_desktop, autostart_is_enabled, set_autostart, show_windows_toast};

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
    fn choose_desktop_owner_prefers_top_level_progman_or_worker_w_host() {
        // When SHELLDLL_DefView is directly under Progman (Win11 24H2+), return Progman.
        assert_eq!(choose_desktop_owner_hwnd(true, 100, 200), 100);
        // When SHELLDLL_DefView is under WorkerW (Win10/Win11), return hosting WorkerW.
        assert_eq!(choose_desktop_owner_hwnd(false, 100, 200), 200);
        // Fallback to Progman if no WorkerW host was found.
        assert_eq!(choose_desktop_owner_hwnd(false, 100, 0), 100);
        assert_eq!(choose_desktop_owner_hwnd(true, 0, 200), 200);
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
}
