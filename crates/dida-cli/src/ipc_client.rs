use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use dida_core::{
    execute_ipc_command_with_host, CliEnvelope, DidaDb, DidaError, HolidayCalendar, IpcCommand,
    IpcExecOutcome, IpcExecRequest, McpHostOps, SettingsRepo, MAX_CUSTOM_SOUND_BYTES,
};

const ALLOWED_CUSTOM_SOUND_EXTS: &[&str] = &["mp3", "wav", "ogg", "m4a", "flac"];

pub(crate) struct CliMcpHostOps {
    db_path: PathBuf,
    desktop_exe_path: Option<PathBuf>,
}

impl CliMcpHostOps {
    pub(crate) fn from_db(db_path: PathBuf, db: &DidaDb) -> Self {
        let desktop_exe_path = SettingsRepo::load_desktop_exe_path(db)
            .ok()
            .flatten()
            .map(PathBuf::from);
        Self {
            db_path,
            desktop_exe_path,
        }
    }

    #[cfg(test)]
    fn with_paths(db_path: PathBuf, desktop_exe_path: Option<PathBuf>) -> Self {
        Self {
            db_path,
            desktop_exe_path,
        }
    }
}

fn is_cli_executable(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| {
            let lower = n.to_ascii_lowercase();
            lower == "faro.exe" || lower == "dida.exe" || lower == "faro" || lower == "dida"
        })
        .unwrap_or(false)
}

#[cfg(any(target_os = "windows", test))]
fn resolve_desktop_exe_for_autostart(
    stored_path: Option<&Path>,
    current_exe: Option<&Path>,
) -> dida_core::Result<PathBuf> {
    if let Some(p) = stored_path {
        if p.is_file() && !is_cli_executable(p) {
            return Ok(p.to_path_buf());
        }
    }
    if let Some(cur) = current_exe {
        if let Some(parent) = cur.parent() {
            let sibling = parent.join("FaroApp.exe");
            if sibling.is_file() && !is_cli_executable(&sibling) {
                return Ok(sibling);
            }
        }
    }
    Err(DidaError::Validation(
        "cannot locate FaroApp.exe for autostart; launch FaroApp.exe once first (faro.exe CLI is never registered)".into(),
    ))
}

#[cfg(target_os = "windows")]
mod win_autostart {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
    };

    const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const FARO_VALUE_NAME: &str = "Faro";
    const LEGACY_VALUE_NAME: &str = "DidaLike";
    const REG_SZ_TYPE: u32 = 1;
    const REG_EXPAND_SZ_TYPE: u32 = 2;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn query_value_exists(hkey: HKEY, name: &str) -> Result<bool, String> {
        let name_w = to_wide(name);
        let mut data_len: u32 = 0;
        let mut value_type: u32 = 0;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                std::ptr::null_mut(),
                &mut value_type,
                std::ptr::null_mut(),
                &mut data_len,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(format!(
                "failed to query autostart registry value '{name}' (code {status})"
            ));
        }
        Ok(matches!(value_type, REG_SZ_TYPE | REG_EXPAND_SZ_TYPE) && data_len > 2)
    }

    fn delete_value_if_exists(hkey: HKEY, name: &str) -> Result<(), String> {
        let name_w = to_wide(name);
        let status = unsafe { RegDeleteValueW(hkey, name_w.as_ptr()) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(format!(
                "failed to delete autostart registry value '{name}' (code {status})"
            ));
        }
        Ok(())
    }

    pub fn get_autostart() -> Result<bool, String> {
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
        let faro_res = query_value_exists(hkey, FARO_VALUE_NAME);
        let enabled = match faro_res {
            Ok(true) => Ok(true),
            Ok(false) => query_value_exists(hkey, LEGACY_VALUE_NAME),
            Err(err) => Err(err),
        };
        unsafe {
            RegCloseKey(hkey);
        }
        enabled
    }

    pub fn set_autostart(enabled: bool, desktop_exe: Option<&Path>) -> Result<bool, String> {
        let key_w = to_wide(RUN_KEY_PATH);
        let mut hkey: HKEY = std::ptr::null_mut();
        if enabled {
            let exe = desktop_exe
                .ok_or_else(|| "missing FaroApp.exe path for autostart".to_string())?;
            if super::is_cli_executable(exe) {
                return Err("refusing to register CLI executable for autostart".into());
            }
            let command = format!("\"{}\" --silent", exe.to_string_lossy());
            let name_w = to_wide(FARO_VALUE_NAME);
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
            let cleanup_res = if set_status == ERROR_SUCCESS {
                delete_value_if_exists(hkey, LEGACY_VALUE_NAME)
            } else {
                Ok(())
            };
            unsafe {
                RegCloseKey(hkey);
            }
            if set_status != ERROR_SUCCESS {
                return Err(format!(
                    "failed to write autostart registry value (code {set_status})"
                ));
            }
            cleanup_res?;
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
            let r1 = delete_value_if_exists(hkey, FARO_VALUE_NAME);
            let r2 = delete_value_if_exists(hkey, LEGACY_VALUE_NAME);
            unsafe {
                RegCloseKey(hkey);
            }
            r1?;
            r2?;
            Ok(false)
        }
    }
}

impl McpHostOps for CliMcpHostOps {
    fn get_autostart(&self) -> dida_core::Result<bool> {
        #[cfg(target_os = "windows")]
        {
            win_autostart::get_autostart().map_err(DidaError::Validation)
        }
        #[cfg(not(target_os = "windows"))]
        {
            Ok(false)
        }
    }

    fn set_autostart(&self, enabled: bool) -> dida_core::Result<bool> {
        #[cfg(target_os = "windows")]
        {
            if enabled {
                let current_exe = std::env::current_exe().ok();
                let exe = resolve_desktop_exe_for_autostart(
                    self.desktop_exe_path.as_deref(),
                    current_exe.as_deref(),
                )?;
                win_autostart::set_autostart(true, Some(&exe)).map_err(DidaError::Validation)
            } else {
                win_autostart::set_autostart(false, None).map_err(DidaError::Validation)
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = enabled;
            Err(DidaError::Validation(
                "autostart control is only supported on Windows".into(),
            ))
        }
    }

    fn import_custom_sound_from_path(&self, source_path: &str) -> dida_core::Result<(String, String)> {
        let trimmed = source_path.trim();
        if trimmed.is_empty() {
            return Err(DidaError::Validation(
                "custom sound path cannot be empty".into(),
            ));
        }
        let src = Path::new(trimmed);
        let meta = std::fs::metadata(src).map_err(|e| {
            DidaError::Validation(format!("cannot read custom sound file '{trimmed}': {e}"))
        })?;
        if !meta.is_file() {
            return Err(DidaError::Validation(format!(
                "custom sound path '{trimmed}' is not a regular file"
            )));
        }
        if meta.len() == 0 {
            return Err(DidaError::Validation(
                "custom sound file cannot be empty".into(),
            ));
        }
        if meta.len() > MAX_CUSTOM_SOUND_BYTES as u64 {
            return Err(DidaError::Validation(format!(
                "custom sound file exceeds {} MB limit",
                MAX_CUSTOM_SOUND_BYTES / (1024 * 1024)
            )));
        }

        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !ALLOWED_CUSTOM_SOUND_EXTS.contains(&ext.as_str()) {
            return Err(DidaError::Validation(format!(
                "unsupported custom sound extension '.{ext}': expected mp3|wav|ogg|m4a|flac"
            )));
        }
        let original_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("custom")
            .to_string();

        let stored_name = SettingsRepo::validate_custom_sound_filename(&format!("custom.{ext}"))?;
        let sounds_dir = self
            .db_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("sounds");
        std::fs::create_dir_all(&sounds_dir)?;

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp_path = sounds_dir.join(format!(".custom.{}.{nanos}.tmp", std::process::id()));
        let target_path = sounds_dir.join(&stored_name);

        let write_res = (|| -> std::io::Result<()> {
            let data = std::fs::read(src)?;
            if data.len() > MAX_CUSTOM_SOUND_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "custom sound file exceeds maximum size",
                ));
            }
            let mut f = std::fs::File::create(&tmp_path)?;
            f.write_all(&data)?;
            f.sync_all()?;
            Ok(())
        })();
        if let Err(err) = write_res {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(DidaError::Io(err));
        }
        if let Err(err) = std::fs::rename(&tmp_path, &target_path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(DidaError::Io(err));
        }

        if let Ok(entries) = std::fs::read_dir(&sounds_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p == target_path {
                    continue;
                }
                let stem = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase());
                if stem.as_deref() == Some("custom") {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }

        Ok((stored_name, original_name))
    }
}

const HEALTH_TIMEOUT: Duration = Duration::from_millis(100);
const EXEC_CONNECT_TIMEOUT: Duration = Duration::from_millis(100);
const EXEC_IO_TIMEOUT: Duration = Duration::from_secs(10);
const SYNC_EXEC_IO_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;

fn exec_io_timeout(command: &IpcCommand) -> Duration {
    match command {
        IpcCommand::SyncLanPair { .. }
        | IpcCommand::SyncLanSync { .. }
        | IpcCommand::SyncWebDavTest
        | IpcCommand::SyncNow => SYNC_EXEC_IO_TIMEOUT,
        _ => EXEC_IO_TIMEOUT,
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct IpcConnectionInfo {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

enum IpcAttempt {
    Handled(IpcExecOutcome),
    Unavailable,
}

pub fn execute_command(db_override: Option<&Path>, command: IpcCommand) -> IpcExecOutcome {
    let explicit_db =
        db_override.is_some() || std::env::var_os("DIDA_DB_PATH").is_some_and(|v| !v.is_empty());

    if let Some(ipc_path) = resolve_ipc_file_path(explicit_db) {
        let req = IpcExecRequest {
            command: command.clone(),
        };
        if let IpcAttempt::Handled(outcome) = try_ipc_exec(&ipc_path, &req) {
            return outcome;
        }
    }

    let db_path = match resolve_db_path(db_override) {
        Ok(p) => p,
        Err(msg) => {
            return IpcExecOutcome {
                envelope: CliEnvelope::err_msg(msg),
                mutated: false,
                exit_code: 1,
            };
        }
    };

    let db = match DidaDb::open(&db_path) {
        Ok(db) => db,
        Err(err) => {
            return IpcExecOutcome {
                envelope: CliEnvelope::err_msg(format!("failed to open database: {err}")),
                mutated: false,
                exit_code: 1,
            };
        }
    };
    let cal = HolidayCalendar::bundled();
    let host_ops = CliMcpHostOps::from_db(db_path, &db);
    execute_ipc_command_with_host(&db, &cal, command, &host_ops)
}

fn app_data_dir() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return Some(PathBuf::from(appdata).join("DidaLike"));
        }
    }
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|home| PathBuf::from(home).join(".config").join("DidaLike"))
}

pub(crate) fn resolve_db_path(db_override: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = db_override {
        return Ok(path.to_path_buf());
    }
    if let Some(env_path) = std::env::var_os("DIDA_DB_PATH") {
        if !env_path.is_empty() {
            return Ok(PathBuf::from(env_path));
        }
    }
    app_data_dir()
        .map(|d| d.join("dida.db"))
        .ok_or_else(|| "cannot determine default database path; pass --db or set DIDA_DB_PATH".into())
}

fn resolve_ipc_file_path(explicit_db: bool) -> Option<PathBuf> {
    if let Some(env_path) = std::env::var_os("DIDA_IPC_FILE") {
        if !env_path.is_empty() {
            return Some(PathBuf::from(env_path));
        }
    }
    if explicit_db {
        return None;
    }
    app_data_dir().map(|d| d.join("ipc.json"))
}

fn is_healthy_app_response(status: u16, body: &[u8]) -> bool {
    status == 200
        && serde_json::from_slice::<serde_json::Value>(body)
            .map(|val| {
                val["ok"] == true
                    && matches!(val["app"].as_str(), Some("faro") | Some("didalike"))
            })
            .unwrap_or(false)
}

fn probe_ipc_server(ipc_path: &Path) -> Option<IpcConnectionInfo> {
    let raw = std::fs::read_to_string(ipc_path).ok()?;
    let info: IpcConnectionInfo = serde_json::from_str(&raw).ok()?;
    if info.port == 0 || info.token.trim().is_empty() {
        return None;
    }

    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));
    // Probe GET /health with strict 100ms connect + IO timeout.
    let health_stream = TcpStream::connect_timeout(&addr, HEALTH_TIMEOUT).ok()?;
    let health_ok = send_on_stream(
        health_stream,
        info.port,
        "GET",
        "/health",
        None,
        None,
        HEALTH_TIMEOUT,
    )
    .map(|(status, body)| is_healthy_app_response(status, &body))
    .unwrap_or(false);
    if health_ok {
        Some(info)
    } else {
        None
    }
}

pub fn forward_mcp_via_ipc(
    db_override: Option<&Path>,
    req: &serde_json::Value,
) -> Option<Option<serde_json::Value>> {
    let explicit_db =
        db_override.is_some() || std::env::var_os("DIDA_DB_PATH").is_some_and(|v| !v.is_empty());
    let ipc_path = resolve_ipc_file_path(explicit_db)?;
    let info = probe_ipc_server(&ipc_path)?;
    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));

    let body = serde_json::to_vec(req).ok()?;
    let mcp_stream = TcpStream::connect_timeout(&addr, EXEC_CONNECT_TIMEOUT).ok()?;
    let req_id = req.get("id").cloned().unwrap_or(serde_json::Value::Null);

    let (status, resp_body) = match send_on_stream(
        mcp_stream,
        info.port,
        "POST",
        "/mcp",
        Some(&info.token),
        Some(&body),
        EXEC_IO_TIMEOUT,
    ) {
        Ok(res) => res,
        Err(err) => {
            return Some(Some(serde_json::json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {
                    "code": -32603,
                    "message": format!("IPC MCP request failed: {err}")
                }
            })));
        }
    };

    if status == 202 {
        return Some(None);
    }
    if status == 200 {
        return Some(Some(
            serde_json::from_slice::<serde_json::Value>(&resp_body).unwrap_or_else(|err| {
                serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": {
                        "code": -32603,
                        "message": format!("invalid IPC MCP response (HTTP 200): {err}")
                    }
                })
            }),
        ));
    }

    Some(Some(
        serde_json::from_slice::<serde_json::Value>(&resp_body).unwrap_or_else(|_| {
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {
                    "code": -32603,
                    "message": format!("IPC MCP HTTP {status}: {}", String::from_utf8_lossy(&resp_body))
                }
            })
        }),
    ))
}

fn try_ipc_exec(ipc_path: &Path, request: &IpcExecRequest) -> IpcAttempt {
    let Some(info) = probe_ipc_server(ipc_path) else {
        return IpcAttempt::Unavailable;
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));

    let body = match serde_json::to_vec(request) {
        Ok(bytes) => bytes,
        Err(err) => {
            return IpcAttempt::Handled(IpcExecOutcome {
                envelope: CliEnvelope::err_msg(format!("failed to serialize IPC request: {err}")),
                mutated: false,
                exit_code: 1,
            });
        }
    };

    // Connect before sending POST /v1/exec; only fall back if TCP connect itself fails
    // so we never double-execute a write after transmitting it to a live server.
    let exec_stream = match TcpStream::connect_timeout(&addr, EXEC_CONNECT_TIMEOUT) {
        Ok(s) => s,
        Err(_) => return IpcAttempt::Unavailable,
    };

    let (status, resp_body) = match send_on_stream(
        exec_stream,
        info.port,
        "POST",
        "/v1/exec",
        Some(&info.token),
        Some(&body),
        exec_io_timeout(&request.command),
    ) {
        Ok(res) => res,
        Err(err) => {
            return IpcAttempt::Handled(IpcExecOutcome {
                envelope: CliEnvelope::err_msg(format!("IPC request failed: {err}")),
                mutated: false,
                exit_code: 1,
            });
        }
    };

    match serde_json::from_slice::<CliEnvelope<serde_json::Value>>(&resp_body) {
        Ok(envelope) => {
            let exit_code = match status {
                200..=299 => {
                    if envelope.ok {
                        0
                    } else {
                        2
                    }
                }
                400 | 404 | 409 | 422 => 2,
                _ => 1,
            };
            IpcAttempt::Handled(IpcExecOutcome {
                envelope,
                mutated: false,
                exit_code,
            })
        }
        Err(err) => IpcAttempt::Handled(IpcExecOutcome {
            envelope: CliEnvelope::err_msg(format!(
                "invalid IPC response (HTTP {status}): {err}"
            )),
            mutated: false,
            exit_code: 1,
        }),
    }
}

fn send_on_stream(
    mut stream: TcpStream,
    port: u16,
    method: &str,
    path: &str,
    bearer_token: Option<&str>,
    body: Option<&[u8]>,
    io_timeout: Duration,
) -> std::io::Result<(u16, Vec<u8>)> {
    stream.set_read_timeout(Some(io_timeout))?;
    stream.set_write_timeout(Some(io_timeout))?;
    let _ = stream.set_nodelay(true);

    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n"
    );
    if let Some(token) = bearer_token {
        req.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some(payload) = body {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    req.push_str("\r\n");

    stream.write_all(req.as_bytes())?;
    if let Some(payload) = body {
        stream.write_all(payload)?;
    }
    stream.flush()?;

    let mut raw = Vec::new();
    stream
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 > MAX_RESPONSE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "HTTP response exceeds maximum size",
        ));
    }
    parse_http_response(&raw)
}

fn parse_http_response(raw: &[u8]) -> std::io::Result<(u16, Vec<u8>)> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "missing HTTP header terminator"))?;
    let header_text = std::str::from_utf8(&raw[..header_end])
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "non-UTF-8 HTTP headers"))?;
    let mut lines = header_text.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid HTTP status line"))?;

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            let key = name.trim().to_ascii_lowercase();
            let v = val.trim();
            if key == "content-length" {
                content_length = v.parse().ok();
            } else if key == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }

    let body_bytes = &raw[header_end + 4..];
    let body = if chunked {
        decode_chunked(body_bytes)?
    } else if let Some(len) = content_length {
        if body_bytes.len() < len {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "truncated HTTP body",
            ));
        }
        body_bytes[..len].to_vec()
    } else {
        body_bytes.to_vec()
    };

    Ok((status, body))
}

fn decode_chunked(mut data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = data
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid chunked encoding"))?;
        let size_str = std::str::from_utf8(&data[..line_end])
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid chunk size"))?;
        let size_hex = size_str.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid chunk hex size"))?;
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "truncated chunk body",
            ));
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_io_timeout_extends_only_for_network_sync_commands() {
        let network_cmds = [
            IpcCommand::SyncLanPair {
                host: "127.0.0.1:8080".into(),
                code_6: "123456".into(),
                secret: None,
                device_name: "CLI".into(),
                platform: "windows".into(),
            },
            IpcCommand::SyncLanSync { host: None },
            IpcCommand::SyncWebDavTest,
            IpcCommand::SyncNow,
        ];
        for cmd in &network_cmds {
            assert_eq!(exec_io_timeout(cmd), Duration::from_secs(60));
        }

        let local_cmds = [
            IpcCommand::SyncStatus,
            IpcCommand::SyncDevicesList {
                include_revoked: false,
            },
            IpcCommand::SyncWebDavConfig {
                enabled: None,
                base_url: None,
                username: None,
                password: None,
                clear_password: false,
                remote_root: None,
                auto_sync_interval_sec: None,
            },
            IpcCommand::Tags,
        ];
        for cmd in &local_cmds {
            assert_eq!(exec_io_timeout(cmd), Duration::from_secs(10));
        }
    }

    #[test]
    fn health_check_accepts_faro_and_legacy_didalike() {
        assert!(is_healthy_app_response(
            200,
            br#"{"ok":true,"app":"faro"}"#
        ));
        assert!(is_healthy_app_response(
            200,
            br#"{"ok":true,"app":"didalike"}"#
        ));
        assert!(!is_healthy_app_response(
            200,
            br#"{"ok":true,"app":"other"}"#
        ));
        assert!(!is_healthy_app_response(
            500,
            br#"{"ok":true,"app":"faro"}"#
        ));
    }

    #[test]
    fn autostart_exe_resolution_prefers_faro_app_and_rejects_cli() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("faro-autostart-unit-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let faro_cli = dir.join("faro.exe");
        let dida_cli = dir.join("dida.exe");
        let faro_app = dir.join("FaroApp.exe");
        std::fs::write(&faro_cli, b"cli").unwrap();
        std::fs::write(&dida_cli, b"cli").unwrap();

        // When only faro.exe exists (no FaroApp.exe), must fail and NEVER pick faro.exe.
        assert!(resolve_desktop_exe_for_autostart(Some(&faro_cli), Some(&faro_cli)).is_err());
        assert!(resolve_desktop_exe_for_autostart(Some(&dida_cli), Some(&faro_cli)).is_err());

        // When sibling FaroApp.exe exists, resolves it cleanly.
        std::fs::write(&faro_app, b"app").unwrap();
        let resolved =
            resolve_desktop_exe_for_autostart(Some(&faro_cli), Some(&faro_cli)).unwrap();
        assert_eq!(resolved, faro_app);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_sound_import_validates_and_replaces_previous_extension() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("faro-sound-unit-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("dida.db");
        let host = CliMcpHostOps::with_paths(db_path, None);

        let wav = dir.join("bell.wav");
        std::fs::write(&wav, b"RIFFfakewav").unwrap();
        let (stored1, orig1) = host
            .import_custom_sound_from_path(wav.to_str().unwrap())
            .unwrap();
        assert_eq!(stored1, "custom.wav");
        assert_eq!(orig1, "bell.wav");
        assert!(dir.join("sounds").join("custom.wav").is_file());

        let mp3 = dir.join("chime.MP3");
        std::fs::write(&mp3, b"ID3fakemp3").unwrap();
        let (stored2, orig2) = host
            .import_custom_sound_from_path(mp3.to_str().unwrap())
            .unwrap();
        assert_eq!(stored2, "custom.mp3");
        assert_eq!(orig2, "chime.MP3");
        assert!(dir.join("sounds").join("custom.mp3").is_file());
        assert!(!dir.join("sounds").join("custom.wav").exists());

        let bad_ext = dir.join("evil.exe");
        std::fs::write(&bad_ext, b"MZ").unwrap();
        assert!(host
            .import_custom_sound_from_path(bad_ext.to_str().unwrap())
            .is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
