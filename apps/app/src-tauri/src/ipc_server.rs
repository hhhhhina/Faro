use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use faro_core::{
    execute_ipc_command_with_signals, handle_mcp_request_with_meta, CliEnvelope, FaroDb,
    HolidayCalendar, IpcCommand, IpcExecRequest, McpHostOps, McpScope, MemoryRepo,
};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const CONN_IO_TIMEOUT: Duration = Duration::from_secs(15);
const SHUTDOWN_CONNECT_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IpcMutationSignals {
    pub data_changed: bool,
    pub sync_changed: bool,
    pub appearance_changed: bool,
    pub reminders_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcConnectionInfo {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

pub struct IpcServer {
    port: u16,
    token: String,
    pid: u32,
    ipc_file_path: PathBuf,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl IpcServer {
    pub fn start(
        ipc_file_path: PathBuf,
        db: Arc<FaroDb>,
        cal: Arc<HolidayCalendar>,
        webdav_sync_lock: Arc<Mutex<()>>,
        host_ops: Arc<dyn McpHostOps + Send + Sync>,
        on_mutated: Arc<dyn Fn(IpcMutationSignals) + Send + Sync>,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let token = generate_token()?;
        let pid = std::process::id();

        let info = IpcConnectionInfo {
            port,
            token: token.clone(),
            pid,
        };
        write_ipc_file_atomic(&ipc_file_path, &info)?;

        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_worker = Arc::clone(&shutdown);
        let token_worker = token.clone();

        let accept_thread = thread::Builder::new()
            .name("faro-ipc-server".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if shutdown_worker.load(Ordering::Acquire) {
                        break;
                    }
                    let stream = match incoming {
                        Ok(s) => s,
                        Err(err) => {
                            if shutdown_worker.load(Ordering::Acquire) {
                                break;
                            }
                            if err.kind() == io::ErrorKind::WouldBlock {
                                continue;
                            }
                            continue;
                        }
                    };
                    if shutdown_worker.load(Ordering::Acquire) {
                        break;
                    }

                    let expected = token_worker.clone();
                    let db_ref = Arc::clone(&db);
                    let cal_ref = Arc::clone(&cal);
                    let sync_lock_ref = Arc::clone(&webdav_sync_lock);
                    let host_ref = Arc::clone(&host_ops);
                    let cb_ref = Arc::clone(&on_mutated);

                    thread::spawn(move || {
                        let _ = handle_connection(
                            stream,
                            &expected,
                            &db_ref,
                            &cal_ref,
                            &sync_lock_ref,
                            &host_ref,
                            &cb_ref,
                        );
                    });
                }
            });

        let accept_thread = match accept_thread {
            Ok(handle) => handle,
            Err(err) => {
                remove_ipc_file_if_owned(&ipc_file_path, pid, &token);
                return Err(err);
            }
        };

        Ok(Self {
            port,
            token,
            pid,
            ipc_file_path,
            shutdown,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn ipc_file_path(&self) -> &Path {
        &self.ipc_file_path
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let _ = TcpStream::connect_timeout(&addr, SHUTDOWN_CONNECT_TIMEOUT);
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
        remove_ipc_file_if_owned(&self.ipc_file_path, self.pid, &self.token);
    }
}

fn generate_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|err| io::Error::other(format!("failed to generate IPC token: {err}")))?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    Ok(out)
}

fn write_ipc_file_atomic(path: &Path, info: &IpcConnectionInfo) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;

    let payload = serde_json::to_vec_pretty(info)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let tmp_name = format!(
        ".ipc.{}.{}.tmp",
        info.pid,
        info.port
    );
    let tmp_path = parent.join(tmp_name);

    let write_res = (|| -> io::Result<()> {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(&payload)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

fn remove_ipc_file_if_owned(path: &Path, pid: u32, token: &str) {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(_) => return,
    };
    let info: IpcConnectionInfo = match serde_json::from_str(&raw) {
        Ok(info) => info,
        Err(_) => return,
    };
    if info.pid == pid && info.token == token {
        let _ = std::fs::remove_file(path);
    }
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    authorization: Option<String>,
    body: Vec<u8>,
}

fn handle_connection(
    mut stream: TcpStream,
    expected_token: &str,
    db: &Arc<FaroDb>,
    cal: &Arc<HolidayCalendar>,
    webdav_sync_lock: &Arc<Mutex<()>>,
    host_ops: &Arc<dyn McpHostOps + Send + Sync>,
    on_mutated: &Arc<dyn Fn(IpcMutationSignals) + Send + Sync>,
) -> io::Result<()> {
    stream.set_read_timeout(Some(CONN_IO_TIMEOUT))?;
    stream.set_write_timeout(Some(CONN_IO_TIMEOUT))?;
    let _ = stream.set_nodelay(true);

    let req = match read_http_request(&mut stream) {
        Ok(req) => req,
        Err(msg) => {
            return write_envelope(
                &mut stream,
                400,
                "Bad Request",
                &CliEnvelope::<serde_json::Value>::err_msg(msg),
            );
        }
    };

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/health") => write_json(
            &mut stream,
            200,
            "OK",
            br#"{"ok":true,"app":"faro"}"#,
        ),
        ("POST", "/v1/exec") => {
            if !is_authorized(req.authorization.as_deref(), expected_token) {
                return write_envelope(
                    &mut stream,
                    401,
                    "Unauthorized",
                    &CliEnvelope::<serde_json::Value>::err_msg("unauthorized"),
                );
            }

            let exec_req: IpcExecRequest = match serde_json::from_slice(&req.body) {
                Ok(parsed) => parsed,
                Err(err) => {
                    return write_envelope(
                        &mut stream,
                        400,
                        "Bad Request",
                        &CliEnvelope::<serde_json::Value>::err_msg(format!(
                            "invalid IPC request: {err}"
                        )),
                    );
                }
            };

            let is_sync_now = matches!(exec_req.command, IpcCommand::SyncNow);
            let (outcome, signals) = if is_sync_now {
                let _guard = webdav_sync_lock.lock().unwrap_or_else(|e| e.into_inner());
                execute_ipc_command_with_signals(db, cal, exec_req.command, host_ops.as_ref())
            } else {
                execute_ipc_command_with_signals(db, cal, exec_req.command, host_ops.as_ref())
            };

            if signals.data_changed {
                on_mutated(IpcMutationSignals {
                    data_changed: signals.data_changed,
                    sync_changed: signals.sync_changed,
                    appearance_changed: signals.appearance_changed,
                    reminders_changed: signals.reminders_changed,
                });
            }

            let (status, reason) = if outcome.exit_code == 1 {
                (500, "Internal Server Error")
            } else {
                (200, "OK")
            };
            write_envelope(&mut stream, status, reason, &outcome.envelope)
        }
        ("POST", "/mcp") => {
            let Some(scope) = resolve_mcp_scope(db, req.authorization.as_deref(), expected_token)
            else {
                let err_body = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": serde_json::Value::Null,
                    "error": {
                        "code": -32001,
                        "message": "unauthorized"
                    }
                });
                let bytes = serde_json::to_vec(&err_body).unwrap_or_default();
                return write_json(&mut stream, 401, "Unauthorized", &bytes);
            };

            let rpc_req: serde_json::Value = match serde_json::from_slice(&req.body) {
                Ok(parsed) => parsed,
                Err(err) => {
                    let err_body = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": serde_json::Value::Null,
                        "error": {
                            "code": -32700,
                            "message": format!("Parse error: {err}")
                        }
                    });
                    let bytes = serde_json::to_vec(&err_body).unwrap_or_default();
                    return write_json(&mut stream, 400, "Bad Request", &bytes);
                }
            };

            let outcome = handle_mcp_request_with_meta(db, scope, rpc_req, host_ops.as_ref());
            if outcome.mutated {
                on_mutated(IpcMutationSignals {
                    data_changed: true,
                    sync_changed: outcome.sync_changed,
                    appearance_changed: outcome.appearance_changed,
                    reminders_changed: outcome.reminders_changed,
                });
            }

            match outcome.response {
                Some(resp) => {
                    let body = serde_json::to_vec(&resp)
                        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
                    write_json(&mut stream, 200, "OK", &body)
                }
                None => write_empty(&mut stream, 202, "Accepted"),
            }
        }
        (_, "/health") | (_, "/v1/exec") | (_, "/mcp") => write_envelope(
            &mut stream,
            405,
            "Method Not Allowed",
            &CliEnvelope::<serde_json::Value>::err_msg("method not allowed"),
        ),
        _ => write_envelope(
            &mut stream,
            404,
            "Not Found",
            &CliEnvelope::<serde_json::Value>::err_msg("not found"),
        ),
    }
}

fn extract_bearer_token(header: Option<&str>) -> Option<&str> {
    let raw = header?.trim();
    let (scheme, rest) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let provided = rest.trim();
    if provided.is_empty() {
        None
    } else {
        Some(provided)
    }
}

fn is_authorized(header: Option<&str>, expected_token: &str) -> bool {
    let Some(provided) = extract_bearer_token(header) else {
        return false;
    };
    constant_time_eq(provided.as_bytes(), expected_token.as_bytes())
}

fn resolve_mcp_scope(db: &FaroDb, header: Option<&str>, ipc_token: &str) -> Option<McpScope> {
    let presented = extract_bearer_token(header)?;
    if let Ok(Some(scope)) = MemoryRepo::verify_mcp_token(db, presented) {
        return Some(scope);
    }
    if constant_time_eq(presented.as_bytes(), ipc_token.as_bytes()) {
        return Some(McpScope::ReadWrite);
    }
    None
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let ab = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= usize::from(ab ^ bb);
    }
    diff == 0
}

fn read_http_request(stream: &mut TcpStream) -> Result<ParsedHttpRequest, String> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];

    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err("HTTP headers exceed maximum size".into());
        }
        let n = stream
            .read(&mut chunk)
            .map_err(|err| format!("failed to read HTTP request: {err}"))?;
        if n == 0 {
            return Err("unexpected EOF while reading HTTP headers".into());
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    if header_end > MAX_HEADER_BYTES {
        return Err("HTTP headers exceed maximum size".into());
    }

    let header_text = std::str::from_utf8(&buf[..header_end])
        .map_err(|_| "HTTP headers must be valid UTF-8".to_string())?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| "missing HTTP request line".to_string())?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| "missing HTTP method".to_string())?
        .to_string();
    let target = parts
        .next()
        .ok_or_else(|| "missing HTTP request target".to_string())?;
    let path = target.split('?').next().unwrap_or(target).to_string();

    let mut authorization: Option<String> = None;
    let mut content_length: Option<usize> = None;
    let mut chunked = false;

    for line in lines {
        let Some((name, val)) = line.split_once(':') else {
            continue;
        };
        let key = name.trim().to_ascii_lowercase();
        let value = val.trim();
        match key.as_str() {
            "authorization" => authorization = Some(value.to_string()),
            "content-length" => {
                let len = value
                    .parse::<usize>()
                    .map_err(|_| "invalid Content-Length header".to_string())?;
                if len > MAX_BODY_BYTES {
                    return Err("HTTP body exceeds maximum size".into());
                }
                content_length = Some(len);
            }
            "transfer-encoding" => {
                if value.to_ascii_lowercase().contains("chunked") {
                    chunked = true;
                }
            }
            _ => {}
        }
    }

    let mut body_buf = buf.split_off(header_end + 4);
    let body = if chunked {
        read_chunked_body(stream, &mut body_buf)?
    } else if let Some(len) = content_length {
        while body_buf.len() < len {
            let remaining = len - body_buf.len();
            let to_read = remaining.min(chunk.len());
            let n = stream
                .read(&mut chunk[..to_read])
                .map_err(|err| format!("failed to read HTTP body: {err}"))?;
            if n == 0 {
                return Err("truncated HTTP request body".into());
            }
            body_buf.extend_from_slice(&chunk[..n]);
        }
        body_buf.truncate(len);
        body_buf
    } else {
        Vec::new()
    };

    Ok(ParsedHttpRequest {
        method,
        path,
        authorization,
        body,
    })
}

fn read_chunked_body(stream: &mut TcpStream, pending: &mut Vec<u8>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut read_buf = [0u8; 4096];

    loop {
        let line_end = loop {
            if let Some(pos) = pending.windows(2).position(|w| w == b"\r\n") {
                break pos;
            }
            if pending.len() > MAX_HEADER_BYTES {
                return Err("chunk header exceeds maximum size".into());
            }
            let n = stream
                .read(&mut read_buf)
                .map_err(|err| format!("failed to read chunk size: {err}"))?;
            if n == 0 {
                return Err("unexpected EOF in chunked body".into());
            }
            pending.extend_from_slice(&read_buf[..n]);
        };

        let size_line = std::str::from_utf8(&pending[..line_end])
            .map_err(|_| "invalid chunk size encoding".to_string())?;
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| "invalid chunk hex size".to_string())?;
        pending.drain(..line_end + 2);

        if size == 0 {
            return Ok(out);
        }
        if out.len().saturating_add(size) > MAX_BODY_BYTES {
            return Err("chunked HTTP body exceeds maximum size".into());
        }

        let needed = size + 2;
        while pending.len() < needed {
            let n = stream
                .read(&mut read_buf)
                .map_err(|err| format!("failed to read chunk body: {err}"))?;
            if n == 0 {
                return Err("truncated chunk body".into());
            }
            pending.extend_from_slice(&read_buf[..n]);
        }
        if &pending[size..needed] != b"\r\n" {
            return Err("missing CRLF after chunk payload".into());
        }
        out.extend_from_slice(&pending[..size]);
        pending.drain(..needed);
    }
}

fn write_envelope<T: Serialize>(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    envelope: &CliEnvelope<T>,
) -> io::Result<()> {
    let body = serde_json::to_vec(envelope)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    write_json(stream, status, reason, &body)
}

fn write_json(stream: &mut TcpStream, status: u16, reason: &str, body: &[u8]) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn write_empty(stream: &mut TcpStream, status: u16, reason: &str) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(header.as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use faro_core::{
        BatchOp, CliEnvelope, CreateTaskInput, IpcCommand, IpcExecRequest, TaskFilter, TaskRepo,
    };

    use super::*;

    fn temp_ipc_path(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("faro-ipc-test-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("ipc.json")
    }

    fn send_raw_http(
        port: u16,
        method: &str,
        path: &str,
        bearer_token: Option<&str>,
        body: Option<&[u8]>,
    ) -> (u16, Vec<u8>) {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();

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
        stream.write_all(req.as_bytes()).unwrap();
        if let Some(payload) = body {
            stream.write_all(payload).unwrap();
        }
        stream.flush().unwrap();

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let header_end = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("missing HTTP header terminator");
        let header_text = std::str::from_utf8(&raw[..header_end]).unwrap();
        let status: u16 = header_text
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let body = raw[header_end + 4..].to_vec();
        (status, body)
    }

    #[test]
    fn ipc_server_rejects_unauthorized_and_executes_authorized_batch_triggering_callback() {
        let ipc_path = temp_ipc_path("auth-batch");
        let db = Arc::new(FaroDb::open_in_memory().unwrap());
        let cal = Arc::new(HolidayCalendar::bundled());
        let changes = Arc::new(AtomicUsize::new(0));
        let changes_cb = Arc::clone(&changes);

        let server = IpcServer::start(
            ipc_path.clone(),
            Arc::clone(&db),
            Arc::clone(&cal),
            Arc::new(Mutex::new(())),
            Arc::new(faro_core::NoopMcpHostOps),
            Arc::new(move |_sig| {
                changes_cb.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .expect("ipc server must start");

        // ipc.json written with exact faro-cli schema & 256-bit hex token
        let raw_info = std::fs::read_to_string(&ipc_path).expect("ipc.json must exist");
        let info: IpcConnectionInfo = serde_json::from_str(&raw_info).expect("valid ipc.json");
        assert_eq!(info.port, server.port());
        assert_eq!(info.token, server.token());
        assert_eq!(info.pid, std::process::id());
        assert_eq!(info.token.len(), 64);
        assert!(info.token.bytes().all(|b| b.is_ascii_hexdigit()));

        // GET /health matches faro-cli probe without auth
        let (health_status, health_body) = send_raw_http(info.port, "GET", "/health", None, None);
        assert_eq!(health_status, 200);
        let health_json: serde_json::Value = serde_json::from_slice(&health_body).unwrap();
        assert_eq!(health_json["ok"], true);
        assert_eq!(health_json["app"], "faro");

        let batch_req = IpcExecRequest {
            command: IpcCommand::Batch {
                ops: vec![BatchOp::Add(CreateTaskInput {
                    title: "下午茶评审与架构同步".into(),
                    start_date: Some("2026-12-25".into()),
                    timezone: Some("Asia/Shanghai".into()),
                    ..Default::default()
                })],
                summary: "cli batch".into(),
                dry_run: false,
                strict: false,
                tz: "Asia/Shanghai".into(),
            },
        };
        let batch_bytes = serde_json::to_vec(&batch_req).unwrap();

        // Missing Bearer token -> 401
        let (unauth_status, unauth_body) =
            send_raw_http(info.port, "POST", "/v1/exec", None, Some(&batch_bytes));
        assert_eq!(unauth_status, 401);
        let unauth_env: CliEnvelope<serde_json::Value> =
            serde_json::from_slice(&unauth_body).unwrap();
        assert!(!unauth_env.ok);
        assert_eq!(changes.load(Ordering::SeqCst), 0);

        // Wrong Bearer token -> 401
        let (wrong_status, wrong_body) = send_raw_http(
            info.port,
            "POST",
            "/v1/exec",
            Some("deadbeef"),
            Some(&batch_bytes),
        );
        assert_eq!(wrong_status, 401);
        let wrong_env: CliEnvelope<serde_json::Value> =
            serde_json::from_slice(&wrong_body).unwrap();
        assert!(!wrong_env.ok);
        assert_eq!(changes.load(Ordering::SeqCst), 0);

        // Token prefix / suffix mismatch -> 401
        let extended = format!("{}0", info.token);
        let (ext_status, _) = send_raw_http(
            info.port,
            "POST",
            "/v1/exec",
            Some(&extended),
            Some(&batch_bytes),
        );
        assert_eq!(ext_status, 401);
        assert_eq!(changes.load(Ordering::SeqCst), 0);

        // Authorized batch -> 200, ok=true, callback fired once, UTF-8 Chinese persisted
        let (ok_status, ok_body) = send_raw_http(
            info.port,
            "POST",
            "/v1/exec",
            Some(&info.token),
            Some(&batch_bytes),
        );
        assert_eq!(ok_status, 200);
        let ok_env: CliEnvelope<serde_json::Value> = serde_json::from_slice(&ok_body).unwrap();
        assert!(ok_env.ok, "expected ok envelope, got {ok_env:?}");
        assert!(ok_env.batch_id.is_some());
        assert_eq!(changes.load(Ordering::SeqCst), 1);

        {
            let tasks = TaskRepo::list(&db, TaskFilter::all()).unwrap();
            assert_eq!(tasks.len(), 1);
            assert_eq!(tasks[0].title, "下午茶评审与架构同步");
        }

        // Read-only command does not trigger on_mutated
        let list_req = IpcExecRequest {
            command: IpcCommand::List {
                view: None,
                date: None,
                list: None,
                tag: None,
                priority: None,
                include_done: false,
                include_deleted: false,
                tz: "Asia/Shanghai".into(),
            },
        };
        let list_bytes = serde_json::to_vec(&list_req).unwrap();
        let (list_status, list_body) = send_raw_http(
            info.port,
            "POST",
            "/v1/exec",
            Some(&info.token),
            Some(&list_bytes),
        );
        assert_eq!(list_status, 200);
        let list_env: CliEnvelope<serde_json::Value> = serde_json::from_slice(&list_body).unwrap();
        assert!(list_env.ok);
        assert_eq!(list_env.data.unwrap().as_array().unwrap().len(), 1);
        assert_eq!(changes.load(Ordering::SeqCst), 1);

        // dry_run batch does not trigger on_mutated
        let dry_req = IpcExecRequest {
            command: IpcCommand::Batch {
                ops: vec![BatchOp::Add(CreateTaskInput::title("preview only"))],
                summary: "dry run".into(),
                dry_run: true,
                strict: false,
                tz: "Asia/Shanghai".into(),
            },
        };
        let dry_bytes = serde_json::to_vec(&dry_req).unwrap();
        let (dry_status, dry_body) = send_raw_http(
            info.port,
            "POST",
            "/v1/exec",
            Some(&info.token),
            Some(&dry_bytes),
        );
        assert_eq!(dry_status, 200);
        let dry_env: CliEnvelope<serde_json::Value> = serde_json::from_slice(&dry_body).unwrap();
        assert!(dry_env.ok);
        assert_eq!(changes.load(Ordering::SeqCst), 1);

        // Drop removes ipc.json cleanly
        drop(server);
        assert!(!ipc_path.exists(), "ipc.json must be removed on Drop");
        let _ = std::fs::remove_dir_all(ipc_path.parent().unwrap());
    }

    #[test]
    fn ipc_server_matches_faro_cli_wire_format_and_preserves_non_zero_errors() {
        let ipc_path = temp_ipc_path("wire");
        let db = Arc::new(FaroDb::open_in_memory().unwrap());
        let cal = Arc::new(HolidayCalendar::bundled());
        let changes = Arc::new(AtomicUsize::new(0));
        let changes_cb = Arc::clone(&changes);

        let server = IpcServer::start(
            ipc_path.clone(),
            Arc::clone(&db),
            Arc::clone(&cal),
            Arc::new(Mutex::new(())),
            Arc::new(faro_core::NoopMcpHostOps),
            Arc::new(move |_sig| {
                changes_cb.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .unwrap();

        // Invalid JSON body -> HTTP 400 with CliEnvelope
        let (bad_status, bad_body) = send_raw_http(
            server.port(),
            "POST",
            "/v1/exec",
            Some(server.token()),
            Some(b"{not-json"),
        );
        assert_eq!(bad_status, 400);
        let bad_env: CliEnvelope<serde_json::Value> = serde_json::from_slice(&bad_body).unwrap();
        assert!(!bad_env.ok);

        // Method / path handling
        let (method_status, _) = send_raw_http(server.port(), "GET", "/v1/exec", None, None);
        assert_eq!(method_status, 405);
        let (not_found_status, _) = send_raw_http(server.port(), "GET", "/nope", None, None);
        assert_eq!(not_found_status, 404);

        // Unknown task Show -> HTTP 200 with ok=false (matches ipc_client exit_code=2 mapping)
        let missing_req = IpcExecRequest {
            command: IpcCommand::Show {
                id: "nonexistent-id".into(),
            },
        };
        let missing_bytes = serde_json::to_vec(&missing_req).unwrap();
        let (miss_status, miss_body) = send_raw_http(
            server.port(),
            "POST",
            "/v1/exec",
            Some(server.token()),
            Some(&missing_bytes),
        );
        assert_eq!(miss_status, 200);
        let miss_env: CliEnvelope<serde_json::Value> = serde_json::from_slice(&miss_body).unwrap();
        assert!(!miss_env.ok);
        assert_eq!(changes.load(Ordering::SeqCst), 0);

        // Replacing ipc.json with another instance's ownership prevents Drop from deleting it
        let replacement = IpcConnectionInfo {
            port: 9999,
            token: "other-instance-token".into(),
            pid: std::process::id().wrapping_add(1),
        };
        std::fs::write(&ipc_path, serde_json::to_vec(&replacement).unwrap()).unwrap();
        drop(server);
        assert!(ipc_path.exists(), "Drop must not delete a newer instance's ipc.json");
        let _ = std::fs::remove_dir_all(ipc_path.parent().unwrap());
    }

    #[test]
    fn ipc_server_preserves_double_option_null_clears_over_http() {
        use faro_core::{CreateListInput, ListRepo, RecurrenceRule, UpdateTaskInput};

        let ipc_path = temp_ipc_path("null-clear");
        let db = Arc::new(FaroDb::open_in_memory().unwrap());
        let cal = Arc::new(HolidayCalendar::bundled());
        let list = ListRepo::create_list(
            &db,
            CreateListInput {
                name: "Work".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Recurring Work Task".into(),
                list_id: Some(list.id.clone()),
                notes_md: "keep notes".into(),
                start_date: Some("2026-12-25".into()),
                recurrence_rule_json: Some(
                    RecurrenceRule::Daily { interval: 1 }.to_json().unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();

        let changes = Arc::new(AtomicUsize::new(0));
        let changes_cb = Arc::clone(&changes);
        let server = IpcServer::start(
            ipc_path.clone(),
            Arc::clone(&db),
            Arc::clone(&cal),
            Arc::new(Mutex::new(())),
            Arc::new(faro_core::NoopMcpHostOps),
            Arc::new(move |_sig| {
                changes_cb.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .unwrap();

        let update_req = IpcExecRequest {
            command: IpcCommand::Update {
                id: task.id.clone(),
                patch: UpdateTaskInput {
                    list_id: Some(None),
                    recurrence_rule_json: Some(None),
                    ..Default::default()
                },
                list_name: None,
                dry_run: false,
                strict: false,
                tz: "Asia/Shanghai".into(),
            },
        };
        let bytes = serde_json::to_vec(&update_req).unwrap();
        let (status, body) = send_raw_http(
            server.port(),
            "POST",
            "/v1/exec",
            Some(server.token()),
            Some(&bytes),
        );
        assert_eq!(status, 200);
        let env: CliEnvelope<serde_json::Value> = serde_json::from_slice(&body).unwrap();
        assert!(env.ok, "expected ok envelope, got {env:?}");
        assert_eq!(changes.load(Ordering::SeqCst), 1);

        let updated = TaskRepo::get(&db, &task.id).unwrap();
        assert!(updated.list_id.is_none(), "expected list_id cleared to None");
        assert!(
            updated.recurrence_rule_json.is_none(),
            "expected recurrence_rule_json cleared to None"
        );
        assert_eq!(updated.notes_md, "keep notes");

        drop(server);
        let _ = std::fs::remove_dir_all(ipc_path.parent().unwrap());
    }

    #[test]
    fn ipc_server_serializes_sync_now_with_webdav_sync_lock() {
        let ipc_path = temp_ipc_path("sync-now-lock");
        let db = Arc::new(FaroDb::open_in_memory().unwrap());
        let cal = Arc::new(HolidayCalendar::bundled());
        let sync_lock = Arc::new(Mutex::new(()));

        let server = IpcServer::start(
            ipc_path.clone(),
            Arc::clone(&db),
            Arc::clone(&cal),
            Arc::clone(&sync_lock),
            Arc::new(faro_core::NoopMcpHostOps),
            Arc::new(|_sig| {}),
        )
        .unwrap();

        let held = sync_lock.lock().unwrap();
        let port = server.port();
        let token = server.token().to_string();
        let start = std::time::Instant::now();

        let handle = std::thread::spawn(move || {
            let req = IpcExecRequest {
                command: IpcCommand::SyncNow,
            };
            let bytes = serde_json::to_vec(&req).unwrap();
            let (status, body) = send_raw_http(port, "POST", "/v1/exec", Some(&token), Some(&bytes));
            (status, body, start.elapsed())
        });

        // Hold lock for 120ms so SyncNow must block until release.
        std::thread::sleep(Duration::from_millis(120));
        drop(held);

        let (status, body, elapsed) = handle.join().unwrap();
        assert_eq!(status, 200);
        let env: CliEnvelope<serde_json::Value> = serde_json::from_slice(&body).unwrap();
        assert!(!env.ok, "unconfigured SyncNow returns validation error envelope");
        assert!(
            elapsed >= Duration::from_millis(100),
            "SyncNow must wait for webdav_sync_lock before executing, elapsed={elapsed:?}"
        );

        drop(server);
        let _ = std::fs::remove_dir_all(ipc_path.parent().unwrap());
    }

    #[test]
    fn ipc_server_mcp_endpoint_enforces_token_scopes_and_triggers_on_mutated() {
        let ipc_path = temp_ipc_path("mcp-endpoint");
        let db = Arc::new(FaroDb::open_in_memory().unwrap());
        let cal = Arc::new(HolidayCalendar::bundled());
        let changes = Arc::new(AtomicUsize::new(0));
        let changes_cb = Arc::clone(&changes);

        let mcp_cfg = MemoryRepo::save_mcp_config(&db, true, false, None).unwrap();
        let read_token = mcp_cfg.read_token.expect("read_token generated");
        let rw_token = mcp_cfg.read_write_token.expect("read_write_token generated");

        let server = IpcServer::start(
            ipc_path.clone(),
            Arc::clone(&db),
            Arc::clone(&cal),
            Arc::new(Mutex::new(())),
            Arc::new(faro_core::NoopMcpHostOps),
            Arc::new(move |_sig| {
                changes_cb.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .unwrap();

        let init_req = serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        }))
        .unwrap();

        // Missing or wrong token -> 401
        let (st_no_auth, _) = send_raw_http(server.port(), "POST", "/mcp", None, Some(&init_req));
        assert_eq!(st_no_auth, 401);
        let (st_bad_auth, _) = send_raw_http(
            server.port(),
            "POST",
            "/mcp",
            Some("wrong-token"),
            Some(&init_req),
        );
        assert_eq!(st_bad_auth, 401);

        // Notification -> 202 Accepted, no mutation
        let notif = serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .unwrap();
        let (st_notif, body_notif) = send_raw_http(
            server.port(),
            "POST",
            "/mcp",
            Some(&read_token),
            Some(&notif),
        );
        assert_eq!(st_notif, 202);
        assert!(body_notif.is_empty());
        assert_eq!(changes.load(Ordering::SeqCst), 0);

        // Read token succeeds on read tool get_focus_brief
        let read_call = serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "get_focus_brief", "arguments": { "date": "2026-12-30" } }
        }))
        .unwrap();
        let (st_read, body_read) = send_raw_http(
            server.port(),
            "POST",
            "/mcp",
            Some(&read_token),
            Some(&read_call),
        );
        assert_eq!(st_read, 200);
        let read_json: serde_json::Value = serde_json::from_slice(&body_read).unwrap();
        assert_eq!(read_json["result"]["isError"], false);
        assert_eq!(changes.load(Ordering::SeqCst), 0);

        // Read token rejected on write tool create_task with -32003 and no mutation
        let write_call = serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "create_task",
                "arguments": { "title": "MCP 创建任务", "resistance_level": "l3", "source_agent": "test-mcp" }
            }
        }))
        .unwrap();
        let (st_denied, body_denied) = send_raw_http(
            server.port(),
            "POST",
            "/mcp",
            Some(&read_token),
            Some(&write_call),
        );
        assert_eq!(st_denied, 200);
        let denied_json: serde_json::Value = serde_json::from_slice(&body_denied).unwrap();
        assert_eq!(denied_json["error"]["code"], -32003);
        assert_eq!(changes.load(Ordering::SeqCst), 0);

        // ReadWrite token succeeds on create_task and fires on_mutated()
        let (st_ok, body_ok) = send_raw_http(
            server.port(),
            "POST",
            "/mcp",
            Some(&rw_token),
            Some(&write_call),
        );
        assert_eq!(st_ok, 200);
        let ok_json: serde_json::Value = serde_json::from_slice(&body_ok).unwrap();
        assert_eq!(ok_json["result"]["isError"], false);
        assert_eq!(changes.load(Ordering::SeqCst), 1);

        let tasks = TaskRepo::list(&db, TaskFilter::all()).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "MCP 创建任务");

        // Local IPC token also authenticates /mcp with ReadWrite scope (even if MCP is disabled)
        MemoryRepo::save_mcp_config(&db, false, false, None).unwrap();
        let (st_rw_disabled, _) = send_raw_http(
            server.port(),
            "POST",
            "/mcp",
            Some(&rw_token),
            Some(&read_call),
        );
        assert_eq!(st_rw_disabled, 401);

        let mem_call = serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "upsert_memory",
                "arguments": { "topic": "pace", "summary": "偏好上午处理 L3 任务", "source_agent": "ipc-fallback" }
            }
        }))
        .unwrap();
        let (st_ipc, body_ipc) = send_raw_http(
            server.port(),
            "POST",
            "/mcp",
            Some(server.token()),
            Some(&mem_call),
        );
        assert_eq!(st_ipc, 200);
        let ipc_json: serde_json::Value = serde_json::from_slice(&body_ipc).unwrap();
        assert_eq!(ipc_json["result"]["isError"], false);
        assert_eq!(changes.load(Ordering::SeqCst), 2);

        drop(server);
        let _ = std::fs::remove_dir_all(ipc_path.parent().unwrap());
    }

    #[test]
    fn mcp_local_setting_mutation_triggers_hot_reload_even_with_zero_sync_ops() {
        let ipc_path = temp_ipc_path("mcp-local-hot-reload");
        let db = Arc::new(FaroDb::open_in_memory().unwrap());
        let cal = Arc::new(HolidayCalendar::bundled());
        let signals_log = Arc::new(Mutex::new(Vec::<IpcMutationSignals>::new()));
        let signals_cb = Arc::clone(&signals_log);

        let mcp_cfg = MemoryRepo::save_mcp_config(&db, true, false, None).unwrap();
        let rw_token = mcp_cfg.read_write_token.expect("read_write_token generated");

        let server = IpcServer::start(
            ipc_path.clone(),
            Arc::clone(&db),
            Arc::clone(&cal),
            Arc::new(Mutex::new(())),
            Arc::new(faro_core::NoopMcpHostOps),
            Arc::new(move |sig| {
                signals_cb.lock().unwrap().push(sig);
            }),
        )
        .unwrap();

        let sync_ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops_before, 0);

        let req_bytes = serde_json::to_vec(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "update_settings",
                "arguments": {
                    "local_appearance": { "sidebar_mode": "collapsed" },
                    "reminder_settings": { "windows_system_toast_enabled": false },
                    "source_agent": "test-mcp"
                }
            }
        }))
        .unwrap();
        let (status, body) = send_raw_http(
            server.port(),
            "POST",
            "/mcp",
            Some(&rw_token),
            Some(&req_bytes),
        );
        assert_eq!(status, 200);
        let resp: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(resp["result"]["isError"], false, "unexpected response: {resp}");

        let sync_ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops_after, 0, "device-local settings must emit 0 sync_ops");

        let recorded = signals_log.lock().unwrap().clone();
        assert_eq!(
            recorded,
            vec![IpcMutationSignals {
                data_changed: true,
                sync_changed: false,
                appearance_changed: true,
                reminders_changed: true,
            }]
        );

        drop(server);
        let _ = std::fs::remove_dir_all(ipc_path.parent().unwrap());
    }

    #[test]
    fn ipc_v1_exec_task_diagnose_and_dump_resolve_set_reminders_changed() {
        let ipc_path = temp_ipc_path("v1-reminders-changed");
        let db = Arc::new(FaroDb::open_in_memory().unwrap());
        let cal = Arc::new(HolidayCalendar::bundled());
        let signals_log = Arc::new(Mutex::new(Vec::<IpcMutationSignals>::new()));
        let signals_cb = Arc::clone(&signals_log);

        let task = TaskRepo::create(&db, CreateTaskInput::title("拖延任务")).unwrap();
        let dump = MemoryRepo::add_brain_dump(&db, "明天给设计发邮件", "test").unwrap();

        let server = IpcServer::start(
            ipc_path.clone(),
            Arc::clone(&db),
            Arc::clone(&cal),
            Arc::new(Mutex::new(())),
            Arc::new(faro_core::NoopMcpHostOps),
            Arc::new(move |sig| {
                signals_cb.lock().unwrap().push(sig);
            }),
        )
        .unwrap();

        let diag_bytes = serde_json::to_vec(&IpcExecRequest {
            command: IpcCommand::TaskDiagnose {
                id: task.id,
                action: faro_core::DiagnoseAction::MoveWaiting,
                detail: Some("等待回复".into()),
            },
        })
        .unwrap();
        let (st_diag, body_diag) = send_raw_http(
            server.port(),
            "POST",
            "/v1/exec",
            Some(server.token()),
            Some(&diag_bytes),
        );
        assert_eq!(st_diag, 200);
        let env_diag: CliEnvelope<serde_json::Value> = serde_json::from_slice(&body_diag).unwrap();
        assert!(env_diag.ok, "unexpected TaskDiagnose envelope: {env_diag:?}");

        let resolve_bytes = serde_json::to_vec(&IpcExecRequest {
            command: IpcCommand::DumpResolve {
                id: dump.id,
                tasks: Some(vec![CreateTaskInput::title("给设计发邮件")]),
                tz: "Asia/Shanghai".into(),
                source_agent: Some("test-cli".into()),
            },
        })
        .unwrap();
        let (st_res, body_res) = send_raw_http(
            server.port(),
            "POST",
            "/v1/exec",
            Some(server.token()),
            Some(&resolve_bytes),
        );
        assert_eq!(st_res, 200);
        let env_res: CliEnvelope<serde_json::Value> = serde_json::from_slice(&body_res).unwrap();
        assert!(env_res.ok, "unexpected DumpResolve envelope: {env_res:?}");

        let recorded = signals_log.lock().unwrap().clone();
        assert_eq!(
            recorded,
            vec![
                IpcMutationSignals {
                    data_changed: true,
                    sync_changed: true,
                    appearance_changed: false,
                    reminders_changed: true,
                },
                IpcMutationSignals {
                    data_changed: true,
                    sync_changed: true,
                    appearance_changed: false,
                    reminders_changed: true,
                },
            ]
        );

        drop(server);
        let _ = std::fs::remove_dir_all(ipc_path.parent().unwrap());
    }

    #[test]
    fn ipc_ai_hub_signals_skip_sync_wake_and_propagate_actual_proposal_flags() {
        use faro_core::{AiHubRepo, AiWritePolicy};

        let ipc_path = temp_ipc_path("v1-ai-hub-signals");
        let db = Arc::new(FaroDb::open_in_memory().unwrap());
        let cal = Arc::new(HolidayCalendar::bundled());
        let signals_log = Arc::new(Mutex::new(Vec::<IpcMutationSignals>::new()));
        let signals_cb = Arc::clone(&signals_log);

        let server = IpcServer::start(
            ipc_path.clone(),
            Arc::clone(&db),
            Arc::clone(&cal),
            Arc::new(Mutex::new(())),
            Arc::new(faro_core::NoopMcpHostOps),
            Arc::new(move |sig| {
                signals_cb.lock().unwrap().push(sig);
            }),
        )
        .unwrap();

        let post_cmd = |command: IpcCommand| {
            let bytes = serde_json::to_vec(&IpcExecRequest { command }).unwrap();
            let (st, body) =
                send_raw_http(server.port(), "POST", "/v1/exec", Some(server.token()), Some(&bytes));
            assert_eq!(st, 200);
            let env: CliEnvelope<serde_json::Value> = serde_json::from_slice(&body).unwrap();
            assert!(env.ok, "unexpected error: {env:?}");
            env
        };

        post_cmd(IpcCommand::AiPolicySet {
            policy: AiWritePolicy::Approve,
        });
        let req_env = post_cmd(IpcCommand::AiRequestAdd {
            text: "测试".into(),
            kind: None,
            source: None,
            context_json: None,
        });
        let req_id = req_env.data.unwrap()["id"].as_str().unwrap().to_string();
        post_cmd(IpcCommand::AiRequestCancel { id: req_id });

        let p_rej = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &serde_json::json!({ "title": "不执行" }),
            "创建任务：不执行",
            None,
        )
        .unwrap();
        post_cmd(IpcCommand::AiProposalReject { id: p_rej.id });

        let p_task = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &serde_json::json!({ "title": "普通任务" }),
            "创建任务：普通任务",
            None,
        )
        .unwrap();
        post_cmd(IpcCommand::AiProposalAccept { id: p_task.id });

        let recorded = signals_log.lock().unwrap().clone();
        assert_eq!(
            recorded,
            vec![
                IpcMutationSignals {
                    data_changed: true,
                    sync_changed: false,
                    appearance_changed: false,
                    reminders_changed: false,
                },
                IpcMutationSignals {
                    data_changed: true,
                    sync_changed: false,
                    appearance_changed: false,
                    reminders_changed: false,
                },
                IpcMutationSignals {
                    data_changed: true,
                    sync_changed: false,
                    appearance_changed: false,
                    reminders_changed: false,
                },
                IpcMutationSignals {
                    data_changed: true,
                    sync_changed: false,
                    appearance_changed: false,
                    reminders_changed: false,
                },
                IpcMutationSignals {
                    data_changed: true,
                    sync_changed: true,
                    appearance_changed: false,
                    reminders_changed: false,
                },
            ]
        );

        drop(server);
        let _ = std::fs::remove_dir_all(ipc_path.parent().unwrap());
    }
}
