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

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
    };

    const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE_NAME: &str = "DidaLike";
    const AUMID_KEY_PATH: &str = r"Software\Classes\AppUserModelId\com.didalike.app";
    const AUMID_DISPLAY_NAME: &str = "Faro · 澄屿";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static REGISTER_AUMID: Once = Once::new();

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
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
    pub fn autostart_is_enabled() -> Result<bool, String> {
        Ok(false)
    }

    pub fn set_autostart(_enabled: bool) -> Result<bool, String> {
        Ok(false)
    }

    pub fn show_windows_toast(_title: &str, _body: &str) {}
}

pub use imp::{autostart_is_enabled, set_autostart, show_windows_toast};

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
}
