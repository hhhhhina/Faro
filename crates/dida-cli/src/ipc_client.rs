use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use dida_core::{
    execute_ipc_command, CliEnvelope, DidaDb, HolidayCalendar, IpcCommand, IpcExecOutcome,
    IpcExecRequest,
};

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
    execute_ipc_command(&db, &cal, command)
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

fn try_ipc_exec(ipc_path: &Path, request: &IpcExecRequest) -> IpcAttempt {
    let raw = match std::fs::read_to_string(ipc_path) {
        Ok(s) => s,
        Err(_) => return IpcAttempt::Unavailable,
    };
    let info: IpcConnectionInfo = match serde_json::from_str(&raw) {
        Ok(info) => info,
        Err(_) => return IpcAttempt::Unavailable,
    };
    if info.port == 0 || info.token.trim().is_empty() {
        return IpcAttempt::Unavailable;
    }

    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));

    // Probe GET /health with strict 100ms connect + IO timeout.
    let health_stream = match TcpStream::connect_timeout(&addr, HEALTH_TIMEOUT) {
        Ok(s) => s,
        Err(_) => return IpcAttempt::Unavailable,
    };
    let health_ok = send_on_stream(
        health_stream,
        info.port,
        "GET",
        "/health",
        None,
        None,
        HEALTH_TIMEOUT,
    )
    .map(|(status, body)| {
        status == 200
            && serde_json::from_slice::<serde_json::Value>(&body)
                .map(|val| val["ok"] == true && val["app"] == "didalike")
                .unwrap_or(false)
    })
    .unwrap_or(false);
    if !health_ok {
        return IpcAttempt::Unavailable;
    }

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
}
