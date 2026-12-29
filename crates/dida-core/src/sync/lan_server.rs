use std::io::{self, Cursor, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::{CloseFrame, Role, WebSocket};
use tungstenite::Message;

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::sync::crypto::{EncryptedEnvelope, VaultCrypto};
use crate::sync::engine::{SyncEngine, SyncOpRecord};
use crate::sync::mdns::{local_ipv4_addresses, MdnsAdvertiser, MDNS_SERVICE_TYPE};
use crate::sync::pairing::{
    DeviceRegistry, PairingManager, PairingRedeemRequest, PairingSessionPublic,
    DEFAULT_PAIRING_TTL_MS,
};

pub const SYNC_PROTOCOL_VERSION: u32 = 1;
pub const EXCHANGE_AAD: &str = "lan:exchange";
pub const WS_AAD: &str = "lan:ws";
pub const DEFAULT_EXCHANGE_LIMIT: usize = 500;
pub(crate) const MAX_HTTP_HEADER_BYTES: usize = 32 * 1024;
pub(crate) const MAX_HTTP_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_EXCHANGE_LIMIT: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncInfoResponse {
    pub app: String,
    pub protocol_version: u32,
    pub host_device_id: String,
    pub host_name: String,
    pub pairing_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncExchangeRequest {
    pub since_seq: i64,
    pub ops: Vec<SyncOpRecord>,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncExchangeResponse {
    pub ops: Vec<SyncOpRecord>,
    pub latest_seq: i64,
    pub applied: usize,
    pub host_device_id: String,
    #[serde(default)]
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServerMessage {
    PushOps {
        ops: Vec<SyncOpRecord>,
        latest_seq: i64,
    },
    Ack {
        applied: usize,
        latest_seq: i64,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientMessage {
    PushOps { ops: Vec<SyncOpRecord> },
    PullSince { since_seq: i64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanSyncServerConfig {
    pub bind_addr: String,
    pub host_name: String,
    pub enable_mdns: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanSyncStatus {
    pub running: bool,
    pub port: u16,
    pub host_addresses: Vec<String>,
    pub mdns_service: String,
    pub mdns_active: bool,
    pub connected_ws_devices: Vec<String>,
    pub active_pairing: Option<PairingSessionPublic>,
}

pub(crate) struct PrefixedStream {
    prefix: Cursor<Vec<u8>>,
    inner: TcpStream,
}

impl PrefixedStream {
    pub(crate) fn new(prefix: Vec<u8>, inner: TcpStream) -> Self {
        Self {
            prefix: Cursor::new(prefix),
            inner,
        }
    }
}

impl Read for PrefixedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.prefix.read(buf)?;
        if n > 0 {
            return Ok(n);
        }
        self.inner.read(buf)
    }
}

impl Write for PrefixedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(crate) fn read_http_head<R: Read>(reader: &mut R) -> Result<(String, Vec<u8>)> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(pos) = find_subsequence(&buf, b"\r\n\r\n") {
            let head = std::str::from_utf8(&buf[..pos])
                .map_err(|e| DidaError::Sync(format!("invalid HTTP header utf-8: {e}")))?
                .to_string();
            let leftover = buf[pos + 4..].to_vec();
            return Ok((head, leftover));
        }
        if buf.len() >= MAX_HTTP_HEADER_BYTES {
            return Err(DidaError::Sync("HTTP headers exceed maximum size".into()));
        }
        let n = reader.read(&mut chunk)?;
        if n == 0 {
            return Err(DidaError::Sync("unexpected EOF reading HTTP headers".into()));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

pub(crate) fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub(crate) fn find_header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

pub(crate) fn parse_headers(lines: impl Iterator<Item = impl AsRef<str>>) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    for line in lines {
        let line = line.as_ref();
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    headers
}

enum WsControlMsg {
    SendText(String),
    Kick(String),
    Shutdown,
}

struct WsClientEntry {
    conn_id: u64,
    device_id: String,
    last_sent_seq: i64,
    tx: mpsc::Sender<WsControlMsg>,
}

struct WsHub {
    next_conn_id: AtomicU64,
    clients: Mutex<Vec<WsClientEntry>>,
}

impl WsHub {
    fn new() -> Self {
        Self {
            next_conn_id: AtomicU64::new(1),
            clients: Mutex::new(Vec::new()),
        }
    }

    fn register(
        &self,
        device_id: String,
        initial_seq: i64,
        tx: mpsc::Sender<WsControlMsg>,
    ) -> u64 {
        let conn_id = self.next_conn_id.fetch_add(1, Ordering::Relaxed);
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        clients.push(WsClientEntry {
            conn_id,
            device_id,
            last_sent_seq: initial_seq,
            tx,
        });
        conn_id
    }

    fn unregister(&self, conn_id: u64) {
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|c| c.conn_id != conn_id);
    }

    fn connected_device_ids(&self) -> Vec<String> {
        let clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        let mut ids: Vec<String> = clients.iter().map(|c| c.device_id.clone()).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    fn snapshot(&self) -> Vec<(u64, String, i64, mpsc::Sender<WsControlMsg>)> {
        let clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        clients
            .iter()
            .map(|c| (c.conn_id, c.device_id.clone(), c.last_sent_seq, c.tx.clone()))
            .collect()
    }

    fn advance_seq(&self, conn_id: u64, seq: i64) {
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = clients.iter_mut().find(|c| c.conn_id == conn_id) {
            if seq > entry.last_sent_seq {
                entry.last_sent_seq = seq;
            }
        }
    }

    fn kick_device(&self, device_id: &str, reason: &str) {
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        let mut i = 0;
        while i < clients.len() {
            if clients[i].device_id == device_id {
                let entry = clients.swap_remove(i);
                let _ = entry.tx.send(WsControlMsg::Kick(reason.to_string()));
            } else {
                i += 1;
            }
        }
    }

    fn shutdown_all(&self) {
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        for entry in clients.drain(..) {
            let _ = entry.tx.send(WsControlMsg::Shutdown);
        }
    }
}

struct BroadcastState {
    inner: Mutex<(u64, bool)>,
    cvar: Condvar,
}

impl BroadcastState {
    fn new() -> Self {
        Self {
            inner: Mutex::new((0, false)),
            cvar: Condvar::new(),
        }
    }

    fn notify(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.0 = guard.0.wrapping_add(1);
        self.cvar.notify_all();
    }

    fn signal_shutdown(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.1 = true;
        self.cvar.notify_all();
    }

    fn wait_for_change(&self, last_seen: u64) -> Option<u64> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        while guard.0 == last_seen && !guard.1 {
            guard = self.cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
        if guard.1 {
            None
        } else {
            Some(guard.0)
        }
    }
}

struct WorkerTracker {
    count: Mutex<usize>,
    zero: Condvar,
}

impl WorkerTracker {
    fn new() -> Self {
        Self {
            count: Mutex::new(0),
            zero: Condvar::new(),
        }
    }

    fn enter(self: &Arc<Self>) -> WorkerGuard {
        let mut count = self.count.lock().unwrap_or_else(|e| e.into_inner());
        *count += 1;
        WorkerGuard(Arc::clone(self))
    }

    fn wait_idle(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut count = self.count.lock().unwrap_or_else(|e| e.into_inner());
        while *count > 0 {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            if remaining.is_zero() {
                break;
            }
            let (next, _) = self
                .zero
                .wait_timeout(count, remaining)
                .unwrap_or_else(|e| e.into_inner());
            count = next;
        }
    }
}

struct WorkerGuard(Arc<WorkerTracker>);

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        let mut count = self.0.count.lock().unwrap_or_else(|e| e.into_inner());
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.0.zero.notify_all();
        }
    }
}

struct ServerContext {
    db: Arc<DidaDb>,
    host_name: String,
    pairing: Arc<PairingManager>,
    ws_hub: Arc<WsHub>,
    broadcaster: Arc<BroadcastState>,
    shutdown_flag: Arc<AtomicBool>,
    on_remote_applied: Arc<dyn Fn() + Send + Sync>,
}

pub struct LanSyncServer {
    ctx: Arc<ServerContext>,
    port: u16,
    host_addresses: Vec<String>,
    mdns: MdnsAdvertiser,
    workers: Arc<WorkerTracker>,
    accept_thread: Option<JoinHandle<()>>,
    broadcast_thread: Option<JoinHandle<()>>,
    running: bool,
}

impl LanSyncServer {
    pub fn start(
        db: Arc<DidaDb>,
        config: LanSyncServerConfig,
        on_remote_applied: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self> {
        VaultCrypto::ensure_vault_key(&db)?;
        let listener = TcpListener::bind(&config.bind_addr)?;
        let local_addr = listener.local_addr()?;
        let port = local_addr.port();
        listener.set_nonblocking(true)?;

        let host_addresses = match local_addr.ip() {
            IpAddr::V4(v4) if v4.is_unspecified() => local_ipv4_addresses(),
            IpAddr::V6(v6) if v6.is_unspecified() => local_ipv4_addresses(),
            ip => vec![ip.to_string()],
        };

        let mdns = if config.enable_mdns {
            MdnsAdvertiser::start(db.device_id(), &config.host_name, port, &host_addresses)
        } else {
            MdnsAdvertiser::inactive()
        };

        let ctx = Arc::new(ServerContext {
            db,
            host_name: config.host_name,
            pairing: Arc::new(PairingManager::new()),
            ws_hub: Arc::new(WsHub::new()),
            broadcaster: Arc::new(BroadcastState::new()),
            shutdown_flag: Arc::new(AtomicBool::new(false)),
            on_remote_applied,
        });
        let workers = Arc::new(WorkerTracker::new());

        let b_ctx = Arc::clone(&ctx);
        let broadcast_thread = thread::Builder::new()
            .name("dida-lan-broadcast".into())
            .spawn(move || broadcast_loop(b_ctx))
            .map_err(|e| DidaError::Sync(format!("failed to spawn broadcast thread: {e}")))?;

        let a_ctx = Arc::clone(&ctx);
        let a_workers = Arc::clone(&workers);
        let accept_thread = thread::Builder::new()
            .name("dida-lan-accept".into())
            .spawn(move || accept_loop(listener, a_ctx, a_workers))
            .map_err(|e| DidaError::Sync(format!("failed to spawn accept thread: {e}")))?;

        Ok(Self {
            ctx,
            port,
            host_addresses,
            mdns,
            workers,
            accept_thread: Some(accept_thread),
            broadcast_thread: Some(broadcast_thread),
            running: true,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn status(&self) -> LanSyncStatus {
        LanSyncStatus {
            running: self.running,
            port: self.port,
            host_addresses: self.host_addresses.clone(),
            mdns_service: MDNS_SERVICE_TYPE.to_string(),
            mdns_active: self.mdns.is_active(),
            connected_ws_devices: self.ctx.ws_hub.connected_device_ids(),
            active_pairing: self.ctx.pairing.active_session(),
        }
    }

    pub fn start_pairing(&self) -> Result<PairingSessionPublic> {
        self.ctx.pairing.start_session(
            self.ctx.db.device_id(),
            &self.ctx.host_name,
            self.host_addresses.clone(),
            self.port,
            DEFAULT_PAIRING_TTL_MS,
        )
    }

    pub fn cancel_pairing(&self) {
        self.ctx.pairing.cancel_session();
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<bool> {
        let revoked = DeviceRegistry::revoke_device(&self.ctx.db, device_id)?;
        self.ctx.ws_hub.kick_device(device_id, "device revoked");
        Ok(revoked)
    }

    pub fn notify_local_change(&self) {
        self.ctx.broadcaster.notify();
    }

    pub fn sync_revocations_and_notify(&self) {
        for device_id in self.ctx.ws_hub.connected_device_ids() {
            match DeviceRegistry::is_device_active(&self.ctx.db, &device_id) {
                Ok(true) => {}
                Ok(false) => self.ctx.ws_hub.kick_device(&device_id, "device revoked"),
                Err(e) => eprintln!("[dida-sync] revocation check error for {device_id}: {e}"),
            }
        }
        self.notify_local_change();
    }

    pub fn shutdown(&mut self) {
        if !self.running {
            return;
        }
        self.running = false;
        self.mdns.stop();
        self.ctx.shutdown_flag.store(true, Ordering::Release);
        self.ctx.broadcaster.signal_shutdown();
        self.ctx.ws_hub.shutdown_all();

        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.broadcast_thread.take() {
            let _ = handle.join();
        }
        self.workers.wait_idle(Duration::from_secs(2));
    }
}

impl Drop for LanSyncServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn accept_loop(listener: TcpListener, ctx: Arc<ServerContext>, workers: Arc<WorkerTracker>) {
    while !ctx.shutdown_flag.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                let c_ctx = Arc::clone(&ctx);
                let guard = workers.enter();
                let spawned = thread::Builder::new()
                    .name("dida-lan-conn".into())
                    .spawn(move || {
                        let _guard = guard;
                        if let Err(e) = handle_connection(stream, c_ctx) {
                            if !matches!(e, DidaError::Io(_)) {
                                eprintln!("[dida-sync] connection error: {e}");
                            }
                        }
                    });
                if let Err(e) = spawned {
                    eprintln!("[dida-sync] failed to spawn connection thread: {e}");
                }
            }
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                if !ctx.shutdown_flag.load(Ordering::Acquire) {
                    eprintln!("[dida-sync] accept error: {e}");
                    thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }
}

fn broadcast_loop(ctx: Arc<ServerContext>) {
    let mut last_seen = 0u64;
    while let Some(next_version) = ctx.broadcaster.wait_for_change(last_seen) {
        last_seen = next_version;
        if ctx.shutdown_flag.load(Ordering::Acquire) {
            break;
        }
        if let Err(e) = broadcast_pending_ops(&ctx) {
            eprintln!("[dida-sync] broadcast error: {e}");
        }
    }
}

fn broadcast_pending_ops(ctx: &ServerContext) -> Result<()> {
    let mut clients = ctx.ws_hub.snapshot();
    if clients.is_empty() {
        return Ok(());
    }
    let vault_key = VaultCrypto::ensure_vault_key(&ctx.db)?;

    // Skip any client revoked out-of-band before sending new encrypted frames.
    let mut active_clients = Vec::with_capacity(clients.len());
    for client in clients.drain(..) {
        if DeviceRegistry::is_device_active(&ctx.db, &client.1).unwrap_or(false) {
            active_clients.push(client);
        } else {
            ctx.ws_hub.kick_device(&client.1, "device revoked");
        }
    }
    if active_clients.is_empty() {
        return Ok(());
    }

    let mut min_cursor = active_clients
        .iter()
        .map(|c| c.2)
        .min()
        .unwrap_or(0)
        .max(0);

    loop {
        if ctx.shutdown_flag.load(Ordering::Acquire) {
            break;
        }
        let (ops, page_cursor) =
            SyncEngine::list_ops_since(&ctx.db, min_cursor, DEFAULT_EXCHANGE_LIMIT)?;
        if ops.is_empty() {
            break;
        }
        let page_len = ops.len();

        for (conn_id, device_id, last_sent_seq, tx) in &mut active_clients {
            if page_cursor <= *last_sent_seq {
                continue;
            }
            let filtered: Vec<SyncOpRecord> = ops
                .iter()
                .filter(|op| op.seq > *last_sent_seq && op.device_id != *device_id)
                .cloned()
                .collect();
            if filtered.is_empty() {
                *last_sent_seq = page_cursor;
                ctx.ws_hub.advance_seq(*conn_id, page_cursor);
                continue;
            }

            let msg = WsServerMessage::PushOps {
                ops: filtered,
                latest_seq: page_cursor,
            };
            let env = VaultCrypto::encrypt_json(&vault_key, WS_AAD, &msg)?;
            let text = serde_json::to_string(&env)
                .map_err(|e| DidaError::Sync(format!("ws json encode error: {e}")))?;
            if tx.send(WsControlMsg::SendText(text)).is_ok() {
                *last_sent_seq = page_cursor;
                ctx.ws_hub.advance_seq(*conn_id, page_cursor);
            }
        }

        if page_cursor <= min_cursor || page_len < DEFAULT_EXCHANGE_LIMIT {
            break;
        }
        min_cursor = page_cursor;
    }

    Ok(())
}

fn handle_connection(mut stream: TcpStream, ctx: Arc<ServerContext>) -> Result<()> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let (head, leftover) = read_http_head(&mut stream)?;
    let mut lines = head.split("\r\n");
    let Some(req_line) = lines.next() else {
        write_json_response(&mut stream, 400, "Bad Request", &json!({ "error": "empty request" }))?;
        return Ok(());
    };
    let mut parts = req_line.split_whitespace();
    let (Some(method), Some(raw_target)) = (parts.next(), parts.next()) else {
        write_json_response(
            &mut stream,
            400,
            "Bad Request",
            &json!({ "error": "malformed request line" }),
        )?;
        return Ok(());
    };
    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (raw_target, None),
    };
    let headers = parse_headers(lines);

    match (method, path) {
        ("GET", "/sync/v1/info") => {
            let info = SyncInfoResponse {
                app: "didalike".to_string(),
                protocol_version: SYNC_PROTOCOL_VERSION,
                host_device_id: ctx.db.device_id().to_string(),
                host_name: ctx.host_name.clone(),
                pairing_active: ctx.pairing.active_session().is_some(),
            };
            write_json_response(&mut stream, 200, "OK", &info)?;
        }
        ("POST", "/sync/v1/pair") => {
            let body = match read_http_body(&mut stream, &headers, leftover) {
                Ok(b) => b,
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({ "error": e.to_string() }),
                    )?;
                    return Ok(());
                }
            };
            let req: PairingRedeemRequest = match serde_json::from_slice(&body) {
                Ok(r) => r,
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({ "error": format!("invalid pair payload: {e}") }),
                    )?;
                    return Ok(());
                }
            };
            match ctx.pairing.redeem_pairing(&ctx.db, req) {
                Ok(resp) => write_json_response(&mut stream, 200, "OK", &resp)?,
                Err(DidaError::Unauthorized(msg)) => {
                    write_json_response(&mut stream, 401, "Unauthorized", &json!({ "error": msg }))?
                }
                Err(DidaError::Validation(msg)) => {
                    write_json_response(&mut stream, 400, "Bad Request", &json!({ "error": msg }))?
                }
                Err(e) => write_json_response(
                    &mut stream,
                    500,
                    "Internal Server Error",
                    &json!({ "error": e.to_string() }),
                )?,
            }
        }
        ("POST", "/sync/v1/exchange") => {
            let device_id = match authenticate_request(&ctx.db, &headers) {
                Ok(id) => id,
                Err(msg) => {
                    write_json_response(&mut stream, 401, "Unauthorized", &json!({ "error": msg }))?;
                    return Ok(());
                }
            };
            let body = match read_http_body(&mut stream, &headers, leftover) {
                Ok(b) => b,
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({ "error": e.to_string() }),
                    )?;
                    return Ok(());
                }
            };
            let env: EncryptedEnvelope = match serde_json::from_slice(&body) {
                Ok(e) => e,
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({ "error": format!("invalid encrypted envelope: {e}") }),
                    )?;
                    return Ok(());
                }
            };
            let vault_key = VaultCrypto::ensure_vault_key(&ctx.db)?;
            let req: SyncExchangeRequest =
                match VaultCrypto::decrypt_json(&vault_key, EXCHANGE_AAD, &env) {
                    Ok(r) => r,
                    Err(e) => {
                        write_json_response(
                            &mut stream,
                            401,
                            "Unauthorized",
                            &json!({ "error": format!("envelope authentication failed: {e}") }),
                        )?;
                        return Ok(());
                    }
                };

            let report = SyncEngine::apply_remote_ops(&ctx.db, &req.ops)?;
            if report.applied > 0 {
                (ctx.on_remote_applied)();
                ctx.broadcaster.notify();
            }

            let since_seq = req.since_seq.max(0);
            let limit = if req.limit == 0 {
                DEFAULT_EXCHANGE_LIMIT
            } else {
                req.limit.min(MAX_EXCHANGE_LIMIT)
            };
            let (raw_ops, cursor) = SyncEngine::list_ops_since(&ctx.db, since_seq, limit)?;
            let raw_len = raw_ops.len();
            let host_latest = SyncEngine::latest_seq(&ctx.db)?;
            let has_more = raw_len == limit && cursor < host_latest;
            let ops: Vec<SyncOpRecord> = raw_ops
                .into_iter()
                .filter(|op| op.device_id != device_id)
                .collect();

            DeviceRegistry::touch_device_seen(&ctx.db, &device_id, cursor)?;

            let resp = SyncExchangeResponse {
                ops,
                latest_seq: cursor,
                applied: report.applied,
                host_device_id: ctx.db.device_id().to_string(),
                has_more,
            };
            let resp_env = VaultCrypto::encrypt_json(&vault_key, EXCHANGE_AAD, &resp)?;
            write_json_response(&mut stream, 200, "OK", &resp_env)?;
        }
        ("GET", "/sync/v1/ws") => {
            let device_id = match authenticate_request(&ctx.db, &headers) {
                Ok(id) => id,
                Err(msg) => {
                    write_json_response(&mut stream, 401, "Unauthorized", &json!({ "error": msg }))?;
                    return Ok(());
                }
            };
            let upgrade_ok = find_header_value(&headers, "Upgrade")
                .map(|v| v.eq_ignore_ascii_case("websocket"))
                .unwrap_or(false);
            let Some(ws_key) = find_header_value(&headers, "Sec-WebSocket-Key") else {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({ "error": "missing Sec-WebSocket-Key" }),
                )?;
                return Ok(());
            };
            if !upgrade_ok {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({ "error": "expected Upgrade: websocket" }),
                )?;
                return Ok(());
            }
            let requested_since = match parse_ws_since_seq(&headers, query) {
                Ok(v) => v,
                Err(msg) => {
                    write_json_response(&mut stream, 400, "Bad Request", &json!({ "error": msg }))?;
                    return Ok(());
                }
            };
            handle_ws_session(stream, leftover, ws_key, device_id, requested_since, ctx)?;
        }
        _ => {
            write_json_response(
                &mut stream,
                404,
                "Not Found",
                &json!({ "error": "endpoint not found" }),
            )?;
        }
    }

    Ok(())
}

fn parse_ws_since_seq(
    headers: &[(String, String)],
    query: Option<&str>,
) -> std::result::Result<Option<i64>, String> {
    let raw = find_header_value(headers, "X-Dida-Since-Seq").or_else(|| {
        query.and_then(|q| {
            q.split('&')
                .find_map(|pair| pair.strip_prefix("since_seq="))
        })
    });
    match raw {
        None => Ok(None),
        Some(val) => val
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| format!("invalid since_seq value: {val}")),
    }
}

fn handle_ws_session(
    mut stream: TcpStream,
    leftover: Vec<u8>,
    ws_key: &str,
    device_id: String,
    requested_since: Option<i64>,
    ctx: Arc<ServerContext>,
) -> Result<()> {
    let accept = derive_accept_key(ws_key.as_bytes());
    let latest_seq = SyncEngine::latest_seq(&ctx.db)?;
    let initial_seq = match requested_since {
        Some(seq) => seq.clamp(0, latest_seq),
        None => latest_seq,
    };
    let (tx, rx) = mpsc::channel::<WsControlMsg>();
    let conn_id = ctx.ws_hub.register(device_id.clone(), initial_seq, tx);

    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    if let Err(e) = stream
        .write_all(handshake.as_bytes())
        .and_then(|_| stream.flush())
    {
        ctx.ws_hub.unregister(conn_id);
        return Err(e.into());
    }

    if initial_seq < latest_seq {
        ctx.broadcaster.notify();
    }

    stream.set_read_timeout(Some(Duration::from_millis(50)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let prefixed = PrefixedStream::new(leftover, stream);
    let mut ws = WebSocket::from_raw_socket(prefixed, Role::Server, None);

    let result = run_ws_server_loop(&mut ws, &rx, &device_id, &ctx);
    ctx.ws_hub.unregister(conn_id);
    result
}

fn run_ws_server_loop(
    ws: &mut WebSocket<PrefixedStream>,
    rx: &mpsc::Receiver<WsControlMsg>,
    device_id: &str,
    ctx: &ServerContext,
) -> Result<()> {
    loop {
        while let Ok(ctrl) = rx.try_recv() {
            match ctrl {
                WsControlMsg::SendText(text) => {
                    if ws.send(Message::Text(text.into())).is_err() {
                        return Ok(());
                    }
                }
                WsControlMsg::Kick(reason) => {
                    let _ = ws.close(Some(CloseFrame {
                        code: CloseCode::Policy,
                        reason: reason.into(),
                    }));
                    let _ = ws.flush();
                    return Ok(());
                }
                WsControlMsg::Shutdown => {
                    let _ = ws.close(Some(CloseFrame {
                        code: CloseCode::Away,
                        reason: "server shutdown".into(),
                    }));
                    let _ = ws.flush();
                    return Ok(());
                }
            }
        }

        if ctx.shutdown_flag.load(Ordering::Acquire) {
            let _ = ws.close(Some(CloseFrame {
                code: CloseCode::Away,
                reason: "server shutdown".into(),
            }));
            let _ = ws.flush();
            return Ok(());
        }

        match ws.read() {
            Ok(Message::Text(text)) => {
                if !DeviceRegistry::is_device_active(&ctx.db, device_id).unwrap_or(false) {
                    let _ = ws.close(Some(CloseFrame {
                        code: CloseCode::Policy,
                        reason: "device revoked".into(),
                    }));
                    let _ = ws.flush();
                    return Ok(());
                }
                let vault_key = VaultCrypto::ensure_vault_key(&ctx.db)?;
                let env: EncryptedEnvelope = match serde_json::from_str(&text) {
                    Ok(e) => e,
                    Err(e) => {
                        send_ws_error(ws, &vault_key, &format!("invalid envelope: {e}"));
                        continue;
                    }
                };
                let client_msg: WsClientMessage =
                    match VaultCrypto::decrypt_json(&vault_key, WS_AAD, &env) {
                        Ok(m) => m,
                        Err(e) => {
                            send_ws_error(ws, &vault_key, &format!("decryption failed: {e}"));
                            continue;
                        }
                    };
                match client_msg {
                    WsClientMessage::PushOps { ops } => {
                        let report = SyncEngine::apply_remote_ops(&ctx.db, &ops)?;
                        if report.applied > 0 {
                            (ctx.on_remote_applied)();
                            ctx.broadcaster.notify();
                        }
                        let latest_seq = SyncEngine::latest_seq(&ctx.db)?;
                        DeviceRegistry::touch_device_seen(&ctx.db, device_id, latest_seq)?;
                        let ack = WsServerMessage::Ack {
                            applied: report.applied,
                            latest_seq,
                        };
                        let ack_env = VaultCrypto::encrypt_json(&vault_key, WS_AAD, &ack)?;
                        let ack_json = serde_json::to_string(&ack_env)
                            .map_err(|e| DidaError::Sync(format!("ws json encode error: {e}")))?;
                        if ws.send(Message::Text(ack_json.into())).is_err() {
                            return Ok(());
                        }
                    }
                    WsClientMessage::PullSince { since_seq } => {
                        let mut cursor = since_seq.max(0);
                        loop {
                            let (raw_ops, next_cursor) = SyncEngine::list_ops_since(
                                &ctx.db,
                                cursor,
                                DEFAULT_EXCHANGE_LIMIT,
                            )?;
                            if raw_ops.is_empty() {
                                break;
                            }
                            let raw_len = raw_ops.len();
                            let filtered: Vec<SyncOpRecord> = raw_ops
                                .into_iter()
                                .filter(|op| op.device_id != device_id)
                                .collect();
                            if !filtered.is_empty() {
                                let push = WsServerMessage::PushOps {
                                    ops: filtered,
                                    latest_seq: next_cursor,
                                };
                                let push_env =
                                    VaultCrypto::encrypt_json(&vault_key, WS_AAD, &push)?;
                                let push_json = serde_json::to_string(&push_env).map_err(|e| {
                                    DidaError::Sync(format!("ws json encode error: {e}"))
                                })?;
                                if ws.send(Message::Text(push_json.into())).is_err() {
                                    return Ok(());
                                }
                            }
                            if next_cursor <= cursor || raw_len < DEFAULT_EXCHANGE_LIMIT {
                                break;
                            }
                            cursor = next_cursor;
                        }
                    }
                }
            }
            Ok(Message::Ping(payload)) => {
                if ws.send(Message::Pong(payload)).is_err() {
                    return Ok(());
                }
            }
            Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => {}
            Ok(Message::Binary(_)) => {
                if let Ok(vault_key) = VaultCrypto::ensure_vault_key(&ctx.db) {
                    send_ws_error(ws, &vault_key, "binary frames unsupported");
                }
            }
            Ok(Message::Close(_)) => return Ok(()),
            Err(tungstenite::Error::Io(ref e))
                if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) =>
            {
                continue;
            }
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                return Ok(());
            }
            Err(_) => return Ok(()),
        }
    }
}

fn send_ws_error(
    ws: &mut WebSocket<PrefixedStream>,
    vault_key: &crate::sync::crypto::VaultKey,
    message: &str,
) {
    let msg = WsServerMessage::Error {
        message: message.to_string(),
    };
    if let Ok(env) = VaultCrypto::encrypt_json(vault_key, WS_AAD, &msg) {
        if let Ok(text) = serde_json::to_string(&env) {
            let _ = ws.send(Message::Text(text.into()));
        }
    }
}

fn authenticate_request(db: &DidaDb, headers: &[(String, String)]) -> std::result::Result<String, String> {
    let device_id = find_header_value(headers, "X-Dida-Device-Id")
        .ok_or_else(|| "missing X-Dida-Device-Id header".to_string())?;
    let auth = find_header_value(headers, "Authorization")
        .ok_or_else(|| "missing Authorization header".to_string())?;
    let token = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))
        .ok_or_else(|| "expected Bearer authorization".to_string())?;
    let verified = DeviceRegistry::verify_device(db, device_id, token)
        .map_err(|e| e.to_string())?;
    Ok(verified.device_id)
}

fn read_http_body(
    stream: &mut TcpStream,
    headers: &[(String, String)],
    mut leftover: Vec<u8>,
) -> Result<Vec<u8>> {
    let content_length: usize = find_header_value(headers, "Content-Length")
        .unwrap_or("0")
        .parse()
        .map_err(|_| DidaError::Sync("invalid Content-Length header".into()))?;
    if content_length > MAX_HTTP_BODY_BYTES {
        return Err(DidaError::Sync("HTTP request body too large".into()));
    }
    if leftover.len() > content_length {
        leftover.truncate(content_length);
        return Ok(leftover);
    }
    let remaining = content_length - leftover.len();
    if remaining > 0 {
        let mut rest = vec![0u8; remaining];
        stream.read_exact(&mut rest)?;
        leftover.extend_from_slice(&rest);
    }
    Ok(leftover)
}

fn write_json_response<T: Serialize>(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    payload: &T,
) -> Result<()> {
    let body = serde_json::to_vec(payload)
        .map_err(|e| DidaError::Sync(format!("response json encode error: {e}")))?;
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use base64::{engine::general_purpose::STANDARD as B64_STANDARD, Engine as _};
    use serde_json::json;

    use crate::models::{CreateTaskInput, Priority, UpdateTaskInput};
    use crate::repo::TaskRepo;
    use crate::sync::crypto::{EncryptedEnvelope, VaultCrypto};
    use crate::sync::engine::SyncEngine;
    use crate::sync::lan_client::{LanClientConfigRepo, LanSyncClient};
    use crate::sync::pairing::DeviceRegistry;

    fn start_test_host() -> (Arc<DidaDb>, LanSyncServer, Arc<AtomicUsize>, String) {
        let host_db = Arc::new(DidaDb::open_in_memory().unwrap());
        let applied_hits = Arc::new(AtomicUsize::new(0));
        let hits_cb = Arc::clone(&applied_hits);
        let server = LanSyncServer::start(
            Arc::clone(&host_db),
            LanSyncServerConfig {
                bind_addr: "127.0.0.1:0".into(),
                host_name: "Test Host".into(),
                enable_mdns: false,
            },
            Arc::new(move || {
                hits_cb.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();
        let addr = format!("127.0.0.1:{}", server.port());
        (host_db, server, applied_hits, addr)
    }

    fn pair_device(
        server: &LanSyncServer,
        host_addr: &str,
        client_db: &DidaDb,
        name: &str,
        platform: &str,
    ) -> String {
        let session = server.start_pairing().unwrap();
        let paired = LanSyncClient::pair_with_host(
            client_db,
            host_addr,
            &session.code_6,
            None,
            name,
            platform,
        )
        .unwrap();
        paired.device_token
    }

    fn raw_post_exchange(
        host_addr: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> (u16, String) {
        let mut stream = TcpStream::connect(host_addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut req = format!(
            "POST /sync/v1/exchange HTTP/1.1\r\nHost: {host_addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(body);
        stream.write_all(req.as_bytes()).unwrap();
        stream.flush().unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status: u16 = head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        (status, resp_body.to_string())
    }

    #[test]
    fn lan_sync_two_devices_converge_concurrent_edits_over_encrypted_http() {
        let (host_db, mut server, applied_hits, host_addr) = start_test_host();
        let phone_db = DidaDb::open_in_memory().unwrap();
        let token = pair_device(&server, &host_addr, &phone_db, "Phone", "android");

        // Pairing config is device-local and must never emit sync_ops.
        assert!(LanClientConfigRepo::load(&phone_db).unwrap().is_some());
        assert_eq!(SyncEngine::latest_seq(&phone_db).unwrap(), 0);

        // Host creates a shared task, Phone pulls it.
        let task = TaskRepo::create(&host_db, CreateTaskInput::title("Initial")).unwrap();
        let s1 = LanSyncClient::sync_once(&phone_db, &host_addr, &token).unwrap();
        assert_eq!(s1.pulled_ops, 1);
        assert_eq!(s1.applied_ops, 1);
        assert_eq!(TaskRepo::get(&phone_db, &task.id).unwrap().title, "Initial");

        // Concurrent disjoint field edits: Host edits title, Phone edits priority + notes_md.
        TaskRepo::update(
            &host_db,
            &task.id,
            UpdateTaskInput {
                title: Some("Host Title".into()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::update(
            &phone_db,
            &task.id,
            UpdateTaskInput {
                priority: Some(Priority::High),
                notes_md: Some("Phone notes".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let s2 = LanSyncClient::sync_once(&phone_db, &host_addr, &token).unwrap();
        assert_eq!(s2.pushed_ops, 1);
        assert_eq!(s2.applied_ops, 1);
        assert!(applied_hits.load(Ordering::Relaxed) >= 1);

        // Both Host and Phone converge on all three updated fields.
        let host_task = TaskRepo::get(&host_db, &task.id).unwrap();
        let phone_task = TaskRepo::get(&phone_db, &task.id).unwrap();
        assert_eq!(host_task.title, "Host Title");
        assert_eq!(host_task.priority, Priority::High);
        assert_eq!(host_task.notes_md, "Phone notes");
        assert_eq!(phone_task.title, "Host Title");
        assert_eq!(phone_task.priority, Priority::High);
        assert_eq!(phone_task.notes_md, "Phone notes");

        server.shutdown();
    }

    #[test]
    fn star_topology_late_arriving_offline_op_from_phone_a_reaches_tablet_b_via_seq_cursor() {
        let (host_db, mut server, _hits, host_addr) = start_test_host();
        let phone_a = DidaDb::open_in_memory().unwrap();
        let tablet_b = DidaDb::open_in_memory().unwrap();
        let tok_a = pair_device(&server, &host_addr, &phone_a, "Phone A", "android");
        let tok_b = pair_device(&server, &host_addr, &tablet_b, "Tablet B", "ios");

        // Seed shared task on Host and sync to both peers.
        let task = TaskRepo::create(&host_db, CreateTaskInput::title("Shared")).unwrap();
        LanSyncClient::sync_once(&phone_a, &host_addr, &tok_a).unwrap();
        LanSyncClient::sync_once(&tablet_b, &host_addr, &tok_b).unwrap();

        // Phone A edits notes_md offline at T1 (strictly lower HLC than Host's T2).
        TaskRepo::update(
            &phone_a,
            &task.id,
            UpdateTaskInput {
                notes_md: Some("from-phone-offline-T1".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let t1 = phone_a.current_hlc();

        // Host edits title at T2 > T1.
        host_db.observe_hlc(t1 + 50_000);
        TaskRepo::update(
            &host_db,
            &task.id,
            UpdateTaskInput {
                title: Some("host-T2".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let t2 = host_db.current_hlc();
        assert!(t2 > t1);

        // Tablet B syncs past T2 BEFORE Phone A reconnects.
        let b1 = LanSyncClient::sync_once(&tablet_b, &host_addr, &tok_b).unwrap();
        assert_eq!(TabletTaskTitle(&tablet_b, &task.id), "host-T2");
        assert!(b1.latest_host_seq >= 2);

        // Phone A reconnects later and pushes its older T1 edit.
        let a1 = LanSyncClient::sync_once(&phone_a, &host_addr, &tok_a).unwrap();
        assert_eq!(a1.pushed_ops, 1);
        assert_eq!(
            TaskRepo::get(&host_db, &task.id).unwrap().notes_md,
            "from-phone-offline-T1"
        );

        // Tablet B syncs again and MUST receive Phone A's late-arriving T1 edit!
        let b2 = LanSyncClient::sync_once(&tablet_b, &host_addr, &tok_b).unwrap();
        assert_eq!(b2.pulled_ops, 1);
        assert_eq!(b2.applied_ops, 1);
        let b_task = TaskRepo::get(&tablet_b, &task.id).unwrap();
        assert_eq!(b_task.title, "host-T2");
        assert_eq!(b_task.notes_md, "from-phone-offline-T1");

        server.shutdown();
    }

    #[allow(non_snake_case)]
    fn TabletTaskTitle(db: &DidaDb, id: &str) -> String {
        TaskRepo::get(db, id).unwrap().title
    }

    #[test]
    fn lan_ws_realtime_broadcast_delivers_host_and_peer_changes_within_1s_and_kicks_revoked_device()
    {
        let (host_db, mut server, _hits, host_addr) = start_test_host();
        let phone_a = Arc::new(DidaDb::open_in_memory().unwrap());
        let tablet_b = Arc::new(DidaDb::open_in_memory().unwrap());
        let tok_a = pair_device(&server, &host_addr, &phone_a, "Phone A", "android");
        let tok_b = pair_device(&server, &host_addr, &tablet_b, "Tablet B", "ios");

        let a_hits = Arc::new(AtomicUsize::new(0));
        let b_hits = Arc::new(AtomicUsize::new(0));
        let a_hits_cb = Arc::clone(&a_hits);
        let b_hits_cb = Arc::clone(&b_hits);

        let mut ws_a = LanSyncClient::connect_ws(
            Arc::clone(&phone_a),
            &host_addr,
            &tok_a,
            Arc::new(move || {
                a_hits_cb.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();
        let mut ws_b = LanSyncClient::connect_ws(
            Arc::clone(&tablet_b),
            &host_addr,
            &tok_b,
            Arc::new(move || {
                b_hits_cb.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();

        assert!(ws_a.is_connected());
        assert!(ws_b.is_connected());
        assert_eq!(server.status().connected_ws_devices.len(), 2);

        // 1. Host local mutation -> notify_local_change() must be non-blocking (<1ms) and reach both peers <1s.
        let host_task = TaskRepo::create(&host_db, CreateTaskInput::title("Host Live")).unwrap();
        let notify_start = Instant::now();
        server.notify_local_change();
        assert!(
            notify_start.elapsed() < Duration::from_millis(50),
            "notify_local_change must return promptly without blocking"
        );

        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            if a_hits.load(Ordering::Relaxed) >= 1 && b_hits.load(Ordering::Relaxed) >= 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(
            TaskRepo::get(&phone_a, &host_task.id).unwrap().title,
            "Host Live"
        );
        assert_eq!(
            TaskRepo::get(&tablet_b, &host_task.id).unwrap().title,
            "Host Live"
        );

        // 2. Phone A mutation pushed to Host arrives at Tablet B via WS in <1s.
        let peer_task = TaskRepo::create(&phone_a, CreateTaskInput::title("Phone Live")).unwrap();
        LanSyncClient::sync_once(&phone_a, &host_addr, &tok_a).unwrap();

        let deadline2 = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline2 {
            if TaskRepo::get(&tablet_b, &peer_task.id).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(
            TaskRepo::get(&tablet_b, &peer_task.id).unwrap().title,
            "Phone Live"
        );

        // 3. Revoke Phone A -> kicks active WS immediately and rejects subsequent HTTP with 401.
        assert!(server.revoke_device(phone_a.device_id()).unwrap());
        let kick_deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < kick_deadline && ws_a.is_connected() {
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(!ws_a.is_connected(), "revoked device WS must be disconnected");
        assert!(ws_b.is_connected(), "other device WS must stay connected");

        let post_revoke = LanSyncClient::sync_once(&phone_a, &host_addr, &tok_a);
        assert!(matches!(post_revoke, Err(DidaError::Unauthorized(_))));

        // Also test sync_revocations_and_notify for out-of-band DB revocation of Tablet B.
        DeviceRegistry::revoke_device(&host_db, tablet_b.device_id()).unwrap();
        server.sync_revocations_and_notify();
        let kick_b_deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < kick_b_deadline && ws_b.is_connected() {
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(!ws_b.is_connected());

        ws_a.close();
        ws_b.close();
        server.shutdown();
    }

    #[test]
    fn lan_server_rejects_unauthenticated_wrong_token_and_tampered_ciphertext() {
        let (host_db, mut server, _hits, host_addr) = start_test_host();
        let phone_db = DidaDb::open_in_memory().unwrap();
        let token = pair_device(&server, &host_addr, &phone_db, "Phone", "android");
        let vault_key = VaultCrypto::ensure_vault_key(&host_db).unwrap();
        let ops_before: i64 = host_db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();

        let valid_req = SyncExchangeRequest {
            since_seq: 0,
            ops: vec![SyncOpRecord {
                seq: 1,
                op_id: "tamper-op".into(),
                device_id: phone_db.device_id().to_string(),
                entity_type: "task".into(),
                entity_id: "bad-task".into(),
                patch_json: json!({
                    "id": "bad-task",
                    "title": "Should not land",
                    "notes_md": "",
                    "priority": 0,
                    "status": "todo",
                    "is_all_day": false,
                    "depth": 0,
                    "sort_order": 0,
                    "created_at": 1,
                    "updated_at": 1,
                    "deleted_at": null
                })
                .to_string(),
                hlc_ts: 1,
            }],
            limit: 100,
        };
        let env = VaultCrypto::encrypt_json(&vault_key, EXCHANGE_AAD, &valid_req).unwrap();
        let env_json = serde_json::to_string(&env).unwrap();

        // Missing auth -> 401
        let (st1, _) = raw_post_exchange(&host_addr, &[], &env_json);
        assert_eq!(st1, 401);

        // Wrong token -> 401
        let (st2, _) = raw_post_exchange(
            &host_addr,
            &[
                ("X-Dida-Device-Id", phone_db.device_id()),
                ("Authorization", "Bearer wrong-token"),
            ],
            &env_json,
        );
        assert_eq!(st2, 401);

        // Tampered ciphertext -> 400 or 401
        let mut tampered: EncryptedEnvelope = env.clone();
        let mut ct = B64_STANDARD.decode(&tampered.ciphertext_b64).unwrap();
        ct[0] ^= 0xff;
        tampered.ciphertext_b64 = B64_STANDARD.encode(ct);
        let auth_hdr = format!("Bearer {token}");
        let (st3, _) = raw_post_exchange(
            &host_addr,
            &[
                ("X-Dida-Device-Id", phone_db.device_id()),
                ("Authorization", &auth_hdr),
            ],
            &serde_json::to_string(&tampered).unwrap(),
        );
        assert!(matches!(st3, 400 | 401), "expected 400 or 401, got {st3}");

        // Zero DB mutation on host
        let ops_after: i64 = host_db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops_after, ops_before);
        assert!(TaskRepo::get(&host_db, "bad-task").is_err());

        server.shutdown();
    }

    #[test]
    fn lan_ws_streams_preexisting_backlog_and_live_ops_without_skipping_seq() {
        let (host_db, mut server, _hits, host_addr) = start_test_host();
        let client_db = Arc::new(DidaDb::open_in_memory().unwrap());
        let token = pair_device(&server, &host_addr, &client_db, "Phone", "android");

        // Create pre-existing backlog ops on Host BEFORE connect_ws (client last_pulled_seq = 0).
        let t1 = TaskRepo::create(&host_db, CreateTaskInput::title("Backlog 1")).unwrap();
        let t2 = TaskRepo::create(&host_db, CreateTaskInput::title("Backlog 2")).unwrap();

        let hits = Arc::new(AtomicUsize::new(0));
        let hits_cb = Arc::clone(&hits);
        let mut ws = LanSyncClient::connect_ws(
            Arc::clone(&client_db),
            &host_addr,
            &token,
            Arc::new(move || {
                hits_cb.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();

        // Create a live op right after connect_ws.
        let t3 = TaskRepo::create(&host_db, CreateTaskInput::title("Live 3")).unwrap();
        server.notify_local_change();

        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            if TaskRepo::get(&client_db, &t1.id).is_ok()
                && TaskRepo::get(&client_db, &t2.id).is_ok()
                && TaskRepo::get(&client_db, &t3.id).is_ok()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        assert_eq!(TaskRepo::get(&client_db, &t1.id).unwrap().title, "Backlog 1");
        assert_eq!(TaskRepo::get(&client_db, &t2.id).unwrap().title, "Backlog 2");
        assert_eq!(TaskRepo::get(&client_db, &t3.id).unwrap().title, "Live 3");

        let host_latest = SyncEngine::latest_seq(&host_db).unwrap();
        let (pulled_seq, _pushed_seq): (i64, i64) = client_db
            .conn()
            .query_row(
                "SELECT last_pulled_seq, last_pushed_seq FROM sync_peers WHERE peer_id = ?1",
                [host_db.device_id()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(pulled_seq, host_latest);

        // Follow-up HTTP sync finds zero skipped ops.
        let summary = LanSyncClient::sync_once(&client_db, &host_addr, &token).unwrap();
        assert_eq!(summary.pulled_ops, 0);
        assert_eq!(summary.applied_ops, 0);

        ws.close();
        server.shutdown();
    }

    #[test]
    fn sync_once_cursor_update_is_monotonic_and_never_regresses_sync_peers() {
        let (host_db, mut server, _hits, host_addr) = start_test_host();
        let client_db = DidaDb::open_in_memory().unwrap();
        let token = pair_device(&server, &host_addr, &client_db, "Tablet", "ios");

        // Advance host + client with a real sync_once first.
        let task = TaskRepo::create(&host_db, CreateTaskInput::title("Seed")).unwrap();
        let s1 = LanSyncClient::sync_once(&client_db, &host_addr, &token).unwrap();
        assert_eq!(s1.pulled_ops, 1);
        assert_eq!(TaskRepo::get(&client_db, &task.id).unwrap().title, "Seed");

        // Simulate concurrent WS / peer cursor advance beyond what an in-flight sync_once observed.
        client_db
            .conn()
            .execute(
                "UPDATE sync_peers SET last_pulled_seq = 999, last_pushed_seq = 888 WHERE peer_id = ?1",
                [host_db.device_id()],
            )
            .unwrap();

        // Stale cursor commit from sync_once MUST NOT regress either cursor.
        crate::sync::lan_client::advance_lan_peer_cursors(
            &client_db,
            host_db.device_id(),
            &host_addr,
            1,
            0,
            Some(1_700_000_000_000),
        )
        .unwrap();

        let (pulled, pushed): (i64, i64) = client_db
            .conn()
            .query_row(
                "SELECT last_pulled_seq, last_pushed_seq FROM sync_peers WHERE peer_id = ?1",
                [host_db.device_id()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(pulled, 999);
        assert_eq!(pushed, 888);

        // Explicit re-pairing resets cursors back to (0, 0).
        let _new_tok = pair_device(&server, &host_addr, &client_db, "Tablet", "ios");
        let (reset_pulled, reset_pushed): (i64, i64) = client_db
            .conn()
            .query_row(
                "SELECT last_pulled_seq, last_pushed_seq FROM sync_peers WHERE peer_id = ?1",
                [host_db.device_id()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((reset_pulled, reset_pushed), (0, 0));

        server.shutdown();
    }
}
