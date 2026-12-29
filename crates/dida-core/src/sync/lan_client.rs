use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64_STANDARD, Engine as _};
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::{Role, WebSocket};
use tungstenite::Message;

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::sync::crypto::{
    generate_random_hex, EncryptedEnvelope, VaultCrypto, VaultKey, SYNC_VAULT_KEY_META_KEY,
};
use crate::sync::engine::{
    compact_excluded_ranges, merge_excluded_ranges, seq_in_ranges, SyncEngine,
};
use crate::sync::lan_server::{
    find_header_value, find_subsequence, parse_headers, read_http_head, PrefixedStream,
    SyncExchangeRequest, SyncExchangeResponse, SyncInfoResponse, WsServerMessage,
    DEFAULT_EXCHANGE_LIMIT, EXCHANGE_AAD, MAX_HTTP_BODY_BYTES, WS_AAD,
};
use crate::sync::pairing::{
    derive_pairing_key, pair_resp_aad, PairingBundle, PairingRedeemInner, PairingRedeemRequest,
    PairingRedeemResponse, PAIR_REQ_AAD,
};

pub const LAN_CLIENT_CONFIG_META_KEY: &str = "sync_lan_client_config";
pub const LAN_EXCLUDED_SEQS_META_KEY: &str = "sync_lan_excluded_seqs";
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CHUNK_LINE_BYTES: usize = 4 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanClientConfig {
    pub host_device_id: String,
    pub host_addr: String,
    pub device_token: String,
}

impl std::fmt::Debug for LanClientConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LanClientConfig")
            .field("host_device_id", &self.host_device_id)
            .field("host_addr", &self.host_addr)
            .field("device_token", &"[REDACTED]")
            .finish()
    }
}

pub struct LanClientConfigRepo;

impl LanClientConfigRepo {
    pub fn load(db: &DidaDb) -> Result<Option<LanClientConfig>> {
        let raw: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [LAN_CLIENT_CONFIG_META_KEY],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            None => Ok(None),
            Some(s) => {
                let cfg: LanClientConfig = serde_json::from_str(&s).map_err(|e| {
                    DidaError::Sync(format!("invalid LAN client config json: {e}"))
                })?;
                Ok(Some(cfg))
            }
        }
    }

    pub fn save(db: &DidaDb, cfg: &LanClientConfig) -> Result<()> {
        let encoded = serde_json::to_string(cfg)
            .map_err(|e| DidaError::Sync(format!("failed to encode LAN client config: {e}")))?;
        let now = Utc::now().timestamp_millis();
        // Device-local config: never emits sync_ops or advances HLC.
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![LAN_CLIENT_CONFIG_META_KEY, encoded, now],
            )?;
            Ok(())
        })
    }

    pub fn clear(db: &DidaDb) -> Result<()> {
        // Device-local config: never emits sync_ops or advances HLC.
        db.conn().execute(
            "DELETE FROM app_meta WHERE key = ?1",
            [LAN_CLIENT_CONFIG_META_KEY],
        )?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedHostResult {
    pub host_device_id: String,
    pub host_addr: String,
    pub device_token: String,
    pub vault_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanSyncSummary {
    pub host_device_id: String,
    pub pushed_ops: usize,
    pub pulled_ops: usize,
    pub applied_ops: usize,
    pub skipped_duplicates: usize,
    pub latest_host_seq: i64,
}

pub struct LanWsClientHandle {
    connected: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LanWsClientHandle {
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn close(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        self.connected.store(false, Ordering::Release);
    }
}

impl Drop for LanWsClientHandle {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct LanSyncClient;

impl LanSyncClient {
    pub fn pair_with_host(
        db: &DidaDb,
        host_addr: &str,
        code_6: &str,
        secret: Option<&str>,
        device_name: &str,
        platform: &str,
    ) -> Result<PairedHostResult> {
        let addr = normalize_host_addr(host_addr)?;
        reject_header_crlf("device_id", db.device_id())?;
        let code = code_6.trim();
        let info = fetch_host_info(&addr)?;

        let client_nonce = generate_random_hex(16)?;
        let pair_key = derive_pairing_key(&info.host_device_id, code, secret);
        let inner = PairingRedeemInner {
            device_id: db.device_id().to_string(),
            device_name: device_name.to_string(),
            platform: platform.to_string(),
            client_nonce: client_nonce.clone(),
        };
        let encrypted_request = VaultCrypto::encrypt_json(&pair_key, PAIR_REQ_AAD, &inner)?;
        let req = PairingRedeemRequest {
            uses_secret: secret.is_some(),
            encrypted_request,
        };
        let req_bytes = serde_json::to_vec(&req)
            .map_err(|e| DidaError::Sync(format!("failed to encode pair request: {e}")))?;

        let (status, resp_body) = http_request(
            &addr,
            "POST",
            "/sync/v1/pair",
            &[("Content-Type", "application/json")],
            Some(&req_bytes),
        )?;
        if status == 401 || status == 403 {
            return Err(DidaError::Unauthorized(format!(
                "pairing rejected (HTTP {status}): {}",
                String::from_utf8_lossy(&resp_body)
            )));
        }
        if !(200..300).contains(&status) {
            return Err(DidaError::Sync(format!(
                "pairing failed (HTTP {status}): {}",
                String::from_utf8_lossy(&resp_body)
            )));
        }

        let resp: PairingRedeemResponse = serde_json::from_slice(&resp_body)
            .map_err(|e| DidaError::Sync(format!("invalid pair response: {e}")))?;
        let resp_aad = pair_resp_aad(&client_nonce);
        let bundle: PairingBundle =
            VaultCrypto::decrypt_json(&pair_key, &resp_aad, &resp.encrypted_bundle)?;
        if bundle.host_device_id != info.host_device_id {
            return Err(DidaError::Sync("pairing host_device_id mismatch".into()));
        }

        let vault_key = VaultKey::from_base64(&bundle.vault_key_b64)?;
        VaultCrypto::set_vault_key(db, &vault_key)?;
        LanClientConfigRepo::save(
            db,
            &LanClientConfig {
                host_device_id: bundle.host_device_id.clone(),
                host_addr: addr.clone(),
                device_token: bundle.device_token.clone(),
            },
        )?;
        upsert_lan_peer(db, &bundle.host_device_id, &addr, 0, 0, None, None)?;
        clear_lan_excluded_seqs_for_peer(db, &bundle.host_device_id)?;

        Ok(PairedHostResult {
            host_device_id: bundle.host_device_id,
            host_addr: addr,
            device_token: bundle.device_token,
            vault_fingerprint: vault_key.fingerprint(),
        })
    }

    pub fn sync_once(db: &DidaDb, host_addr: &str, device_token: &str) -> Result<LanSyncSummary> {
        let addr = normalize_host_addr(host_addr)?;
        reject_header_crlf("device_id", db.device_id())?;
        reject_header_crlf("device_token", device_token)?;
        let vault_key = load_installed_vault_key(db)?;
        let info = fetch_host_info(&addr)?;
        let host_device_id = info.host_device_id;

        let (mut pull_cursor, mut push_cursor) = load_peer_cursors(db, &host_device_id)?;
        let mut pushed_ops = 0usize;
        let mut pulled_ops = 0usize;
        let mut applied_ops = 0usize;
        let mut skipped_duplicates = 0usize;

        let auth_header = format!("Bearer {}", device_token.trim());
        let device_id_header = db.device_id().to_string();

        loop {
            let prev_pull_cursor = pull_cursor;
            let excluded = load_lan_excluded_seqs_for_peer(db, &host_device_id)?;
            let (raw_ops, scanned_cursor) =
                SyncEngine::list_ops_since(db, push_cursor, DEFAULT_EXCHANGE_LIMIT)?;
            let raw_count = raw_ops.len();
            let local_ops: Vec<_> = raw_ops
                .into_iter()
                .filter(|op| !seq_in_ranges(op.seq, &excluded) && op.device_id != host_device_id)
                .collect();
            let local_count = local_ops.len();

            let req = SyncExchangeRequest {
                since_seq: pull_cursor,
                ops: local_ops,
                limit: DEFAULT_EXCHANGE_LIMIT,
            };
            let env = VaultCrypto::encrypt_json(&vault_key, EXCHANGE_AAD, &req)?;
            let body = serde_json::to_vec(&env)
                .map_err(|e| DidaError::Sync(format!("failed to encode exchange request: {e}")))?;

            let (status, resp_body) = match http_request(
                &addr,
                "POST",
                "/sync/v1/exchange",
                &[
                    ("Content-Type", "application/json"),
                    ("X-Dida-Device-Id", &device_id_header),
                    ("Authorization", &auth_header),
                ],
                Some(&body),
            ) {
                Ok(v) => v,
                Err(e) => {
                    let _ = record_peer_error(db, &host_device_id, &addr, &e.to_string());
                    return Err(e);
                }
            };

            if status == 401 || status == 403 {
                let err_msg = format!("sync rejected (HTTP {status})");
                let _ = record_peer_error(db, &host_device_id, &addr, &err_msg);
                return Err(DidaError::Unauthorized(err_msg));
            }
            if !(200..300).contains(&status) {
                let err_msg = format!("sync exchange failed (HTTP {status})");
                let _ = record_peer_error(db, &host_device_id, &addr, &err_msg);
                return Err(DidaError::Sync(err_msg));
            }

            let resp_env: EncryptedEnvelope = serde_json::from_slice(&resp_body)
                .map_err(|e| DidaError::Sync(format!("invalid exchange envelope: {e}")))?;
            let resp: SyncExchangeResponse =
                VaultCrypto::decrypt_json(&vault_key, EXCHANGE_AAD, &resp_env)?;

            let report = SyncEngine::apply_remote_ops(db, &resp.ops)?;
            pushed_ops += local_count;
            pulled_ops += resp.ops.len();
            applied_ops += report.applied;
            skipped_duplicates += report.skipped_duplicates;
            push_cursor = scanned_cursor;
            if resp.latest_seq > pull_cursor {
                pull_cursor = resp.latest_seq;
            }

            let now = Utc::now().timestamp_millis();
            commit_lan_exchange_progress(
                db,
                &host_device_id,
                &addr,
                pull_cursor,
                &mut push_cursor,
                report.inserted_seq_range,
                now,
            )?;

            let more_to_push = raw_count == DEFAULT_EXCHANGE_LIMIT;
            let more_to_pull = resp.has_more && resp.latest_seq > prev_pull_cursor;
            if !more_to_push && !more_to_pull {
                break;
            }
        }

        Ok(LanSyncSummary {
            host_device_id,
            pushed_ops,
            pulled_ops,
            applied_ops,
            skipped_duplicates,
            latest_host_seq: pull_cursor,
        })
    }

    pub fn connect_ws(
        db: Arc<DidaDb>,
        host_addr: &str,
        device_token: &str,
        on_remote_applied: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<LanWsClientHandle> {
        let addr = normalize_host_addr(host_addr)?;
        reject_header_crlf("device_id", db.device_id())?;
        reject_header_crlf("device_token", device_token)?;
        let vault_key = load_installed_vault_key(&db)?;
        let info = fetch_host_info(&addr)?;
        let host_device_id = info.host_device_id;
        let (since_seq, _) = load_peer_cursors(&db, &host_device_id)?;

        let mut stream = connect_tcp(&addr, HTTP_TIMEOUT)?;
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(HTTP_TIMEOUT))?;
        stream.set_write_timeout(Some(HTTP_TIMEOUT))?;

        let mut key_bytes = [0u8; 16];
        getrandom::fill(&mut key_bytes)
            .map_err(|e| DidaError::Sync(format!("csprng error: {e}")))?;
        let ws_key = B64_STANDARD.encode(key_bytes);
        let req = format!(
            "GET /sync/v1/ws?since_seq={since_seq} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key}\r\nSec-WebSocket-Version: 13\r\nX-Dida-Device-Id: {}\r\nX-Dida-Since-Seq: {since_seq}\r\nAuthorization: Bearer {}\r\n\r\n",
            db.device_id(),
            device_token.trim(),
        );
        stream.write_all(req.as_bytes())?;
        stream.flush()?;

        let (head, leftover) = read_http_head(&mut stream)?;
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let status = parse_status_code(status_line)?;
        if status == 401 || status == 403 {
            return Err(DidaError::Unauthorized(format!(
                "websocket rejected (HTTP {status})"
            )));
        }
        if status != 101 {
            return Err(DidaError::Sync(format!(
                "unexpected websocket upgrade status: {status_line}"
            )));
        }
        let headers = parse_headers(lines);
        let expected_accept = derive_accept_key(ws_key.as_bytes());
        let actual_accept = find_header_value(&headers, "Sec-WebSocket-Accept").unwrap_or("");
        if actual_accept != expected_accept {
            return Err(DidaError::Sync(
                "invalid Sec-WebSocket-Accept response header".into(),
            ));
        }

        stream.set_read_timeout(Some(Duration::from_millis(50)))?;
        stream.set_write_timeout(Some(HTTP_TIMEOUT))?;
        let prefixed = PrefixedStream::new(leftover, stream);
        let mut ws = WebSocket::from_raw_socket(prefixed, Role::Client, None);

        let connected = Arc::new(AtomicBool::new(true));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let c_connected = Arc::clone(&connected);
        let c_stop = Arc::clone(&stop_flag);

        let thread = thread::Builder::new()
            .name("dida-lan-ws-client".into())
            .spawn(move || {
                run_ws_client_loop(
                    &mut ws,
                    &db,
                    &vault_key,
                    &host_device_id,
                    &addr,
                    &c_stop,
                    &on_remote_applied,
                );
                c_connected.store(false, Ordering::Release);
            })
            .map_err(|e| DidaError::Sync(format!("failed to spawn ws client thread: {e}")))?;

        Ok(LanWsClientHandle {
            connected,
            stop_flag,
            thread: Some(thread),
        })
    }
}

fn run_ws_client_loop(
    ws: &mut WebSocket<PrefixedStream>,
    db: &DidaDb,
    vault_key: &VaultKey,
    host_device_id: &str,
    host_addr: &str,
    stop_flag: &AtomicBool,
    on_remote_applied: &Arc<dyn Fn() + Send + Sync>,
) {
    loop {
        if stop_flag.load(Ordering::Acquire) {
            let _ = ws.close(None);
            let _ = ws.flush();
            break;
        }
        match ws.read() {
            Ok(Message::Text(text)) => {
                let Ok(env) = serde_json::from_str::<EncryptedEnvelope>(&text) else {
                    let _ = ws.close(None);
                    let _ = ws.flush();
                    break;
                };
                let Ok(msg) = VaultCrypto::decrypt_json::<WsServerMessage>(vault_key, WS_AAD, &env)
                else {
                    let _ = ws.close(None);
                    let _ = ws.flush();
                    break;
                };
                if let WsServerMessage::PushOps { ops, latest_seq } = msg {
                    if let Ok(report) = SyncEngine::apply_remote_ops(db, &ops) {
                        let now = Utc::now().timestamp_millis();
                        let _ = record_ws_pulled_progress(
                            db,
                            host_device_id,
                            host_addr,
                            latest_seq,
                            report.inserted_seq_range,
                            now,
                        );
                        if report.applied > 0 {
                            (on_remote_applied)();
                        }
                    }
                }
            }
            Ok(Message::Ping(payload)) => {
                if ws.send(Message::Pong(payload)).is_err() {
                    break;
                }
            }
            Ok(Message::Pong(_)) | Ok(Message::Frame(_)) | Ok(Message::Binary(_)) => {}
            Ok(Message::Close(_)) => break,
            Err(tungstenite::Error::Io(ref e))
                if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) =>
            {
                continue;
            }
            Err(_) => break,
        }
    }
}

fn load_installed_vault_key(db: &DidaDb) -> Result<VaultKey> {
    let raw: Option<String> = db
        .conn()
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
            [SYNC_VAULT_KEY_META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    match raw {
        Some(b64) => VaultKey::from_base64(&b64),
        None => Err(DidaError::Unauthorized(
            "device is not paired: missing vault key".into(),
        )),
    }
}

fn fetch_host_info(host_addr: &str) -> Result<SyncInfoResponse> {
    let (status, body) = http_request(host_addr, "GET", "/sync/v1/info", &[], None)?;
    if !(200..300).contains(&status) {
        return Err(DidaError::Sync(format!(
            "failed to fetch host info (HTTP {status})"
        )));
    }
    serde_json::from_slice(&body)
        .map_err(|e| DidaError::Sync(format!("invalid host info response: {e}")))
}

fn load_peer_cursors(db: &DidaDb, host_device_id: &str) -> Result<(i64, i64)> {
    let row: Option<(i64, i64)> = db
        .conn()
        .query_row(
            "SELECT last_pulled_seq, last_pushed_seq FROM sync_peers WHERE peer_id = ?1",
            [host_device_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.unwrap_or((0, 0)))
}

fn upsert_lan_peer(
    db: &DidaDb,
    host_device_id: &str,
    endpoint: &str,
    last_pulled_seq: i64,
    last_pushed_seq: i64,
    last_sync_at: Option<i64>,
    last_error: Option<&str>,
) -> Result<()> {
    // Device-local table: never emits sync_ops or advances HLC.
    db.conn().execute(
        "INSERT INTO sync_peers
         (peer_id, peer_kind, endpoint, last_pulled_seq, last_pushed_seq, last_sync_at, last_error)
         VALUES (?1, 'lan_host', ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(peer_id) DO UPDATE SET
             peer_kind = 'lan_host',
             endpoint = excluded.endpoint,
             last_pulled_seq = excluded.last_pulled_seq,
             last_pushed_seq = excluded.last_pushed_seq,
             last_sync_at = COALESCE(excluded.last_sync_at, sync_peers.last_sync_at),
             last_error = excluded.last_error",
        params![
            host_device_id,
            endpoint,
            last_pulled_seq,
            last_pushed_seq,
            last_sync_at,
            last_error
        ],
    )?;
    Ok(())
}

#[cfg(test)]
pub(crate) fn advance_lan_peer_cursors(
    db: &DidaDb,
    host_device_id: &str,
    endpoint: &str,
    last_pulled_seq: i64,
    last_pushed_seq: i64,
    last_sync_at: Option<i64>,
) -> Result<()> {
    db.with_immediate_tx(|tx| {
        advance_lan_peer_cursors_in_tx(
            tx,
            host_device_id,
            endpoint,
            last_pulled_seq,
            last_pushed_seq,
            last_sync_at,
        )
    })
}

fn advance_lan_peer_cursors_in_tx(
    tx: &Transaction<'_>,
    host_device_id: &str,
    endpoint: &str,
    last_pulled_seq: i64,
    last_pushed_seq: i64,
    last_sync_at: Option<i64>,
) -> Result<()> {
    // Device-local table: never emits sync_ops or advances HLC.
    // Monotonic update prevents an in-flight sync_once from regressing cursors advanced by WS.
    tx.execute(
        "INSERT INTO sync_peers
         (peer_id, peer_kind, endpoint, last_pulled_seq, last_pushed_seq, last_sync_at, last_error)
         VALUES (?1, 'lan_host', ?2, ?3, ?4, ?5, NULL)
         ON CONFLICT(peer_id) DO UPDATE SET
             peer_kind = 'lan_host',
             endpoint = excluded.endpoint,
             last_pulled_seq = MAX(sync_peers.last_pulled_seq, excluded.last_pulled_seq),
             last_pushed_seq = MAX(sync_peers.last_pushed_seq, excluded.last_pushed_seq),
             last_sync_at = COALESCE(excluded.last_sync_at, sync_peers.last_sync_at),
             last_error = NULL",
        params![
            host_device_id,
            endpoint,
            last_pulled_seq,
            last_pushed_seq,
            last_sync_at
        ],
    )?;
    Ok(())
}

fn load_lan_excluded_map_in_tx(
    tx: &Transaction<'_>,
) -> Result<BTreeMap<String, Vec<(i64, i64)>>> {
    let raw: Option<String> = tx
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
            [LAN_EXCLUDED_SEQS_META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    match raw {
        None => Ok(BTreeMap::new()),
        Some(s) => serde_json::from_str(&s)
            .map_err(|e| DidaError::Sync(format!("invalid LAN excluded seqs metadata: {e}"))),
    }
}

fn save_lan_excluded_map_in_tx(
    tx: &Transaction<'_>,
    map: &BTreeMap<String, Vec<(i64, i64)>>,
    now: i64,
) -> Result<()> {
    let encoded = serde_json::to_string(map)
        .map_err(|e| DidaError::Sync(format!("failed to encode LAN excluded seqs: {e}")))?;
    tx.execute(
        "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?3, NULL)
         ON CONFLICT(key) DO UPDATE SET
             value = excluded.value,
             updated_at = excluded.updated_at,
             deleted_at = NULL",
        params![LAN_EXCLUDED_SEQS_META_KEY, encoded, now],
    )?;
    Ok(())
}

fn load_lan_excluded_seqs_for_peer(db: &DidaDb, host_device_id: &str) -> Result<Vec<(i64, i64)>> {
    let raw: Option<String> = db
        .conn()
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
            [LAN_EXCLUDED_SEQS_META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    match raw {
        None => Ok(Vec::new()),
        Some(s) => {
            let map: BTreeMap<String, Vec<(i64, i64)>> = serde_json::from_str(&s).map_err(|e| {
                DidaError::Sync(format!("invalid LAN excluded seqs metadata: {e}"))
            })?;
            Ok(map.get(host_device_id).cloned().unwrap_or_default())
        }
    }
}

fn clear_lan_excluded_seqs_for_peer(db: &DidaDb, host_device_id: &str) -> Result<()> {
    let now = Utc::now().timestamp_millis();
    db.with_immediate_tx(|tx| {
        let mut map = load_lan_excluded_map_in_tx(tx)?;
        if map.remove(host_device_id).is_some() {
            save_lan_excluded_map_in_tx(tx, &map, now)?;
        }
        Ok(())
    })
}

fn commit_lan_exchange_progress(
    db: &DidaDb,
    host_device_id: &str,
    endpoint: &str,
    pull_cursor: i64,
    push_cursor: &mut i64,
    inserted_range: Option<(i64, i64)>,
    now: i64,
) -> Result<()> {
    // Device-local tables: never emit sync_ops or advance HLC.
    db.with_immediate_tx(|tx| {
        let mut map = load_lan_excluded_map_in_tx(tx)?;
        let entry = map.entry(host_device_id.to_string()).or_default();
        compact_excluded_ranges(push_cursor, entry, inserted_range);
        if entry.is_empty() {
            map.remove(host_device_id);
        }
        save_lan_excluded_map_in_tx(tx, &map, now)?;

        advance_lan_peer_cursors_in_tx(
            tx,
            host_device_id,
            endpoint,
            pull_cursor,
            *push_cursor,
            Some(now),
        )
    })
}

fn record_ws_pulled_progress(
    db: &DidaDb,
    host_device_id: &str,
    endpoint: &str,
    latest_seq: i64,
    inserted_range: Option<(i64, i64)>,
    now: i64,
) -> Result<()> {
    // Device-local tables: never emit sync_ops or advance HLC.
    db.with_immediate_tx(|tx| {
        if let Some(range) = inserted_range {
            let mut map = load_lan_excluded_map_in_tx(tx)?;
            let entry = map.entry(host_device_id.to_string()).or_default();
            merge_excluded_ranges(entry, Some(range));
            save_lan_excluded_map_in_tx(tx, &map, now)?;
        }
        tx.execute(
            "INSERT INTO sync_peers
             (peer_id, peer_kind, endpoint, last_pulled_seq, last_pushed_seq, last_sync_at, last_error)
             VALUES (?1, 'lan_host', ?2, ?3, 0, ?4, NULL)
             ON CONFLICT(peer_id) DO UPDATE SET
                 endpoint = excluded.endpoint,
                 last_pulled_seq = MAX(sync_peers.last_pulled_seq, excluded.last_pulled_seq),
                 last_sync_at = excluded.last_sync_at,
                 last_error = NULL",
            params![host_device_id, endpoint, latest_seq, now],
        )?;
        Ok(())
    })
}

fn record_peer_error(db: &DidaDb, host_device_id: &str, endpoint: &str, err: &str) -> Result<()> {
    db.conn().execute(
        "INSERT INTO sync_peers
         (peer_id, peer_kind, endpoint, last_pulled_seq, last_pushed_seq, last_sync_at, last_error)
         VALUES (?1, 'lan_host', ?2, 0, 0, NULL, ?3)
         ON CONFLICT(peer_id) DO UPDATE SET
             endpoint = excluded.endpoint,
             last_error = excluded.last_error",
        params![host_device_id, endpoint, err],
    )?;
    Ok(())
}

fn reject_header_crlf(field: &str, value: &str) -> Result<()> {
    if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return Err(DidaError::Validation(format!(
            "{field} must not contain CR/LF characters"
        )));
    }
    Ok(())
}

fn normalize_host_addr(raw: &str) -> Result<String> {
    reject_header_crlf("host_addr", raw)?;
    let trimmed = raw.trim();
    let without_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .or_else(|| trimmed.strip_prefix("ws://"))
        .or_else(|| trimmed.strip_prefix("wss://"))
        .unwrap_or(trimmed);
    let host_port = without_scheme
        .split('/')
        .next()
        .unwrap_or("")
        .trim();
    if host_port.is_empty() {
        return Err(DidaError::Validation("host_addr cannot be empty".into()));
    }
    if host_port.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(DidaError::Validation(
            "host_addr must not contain whitespace or control characters".into(),
        ));
    }
    Ok(host_port.to_string())
}

fn connect_tcp(host_addr: &str, timeout: Duration) -> Result<TcpStream> {
    let addrs = host_addr
        .to_socket_addrs()
        .map_err(|e| DidaError::Sync(format!("failed to resolve host {host_addr}: {e}")))?;
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(e) => last_err = Some(e),
        }
    }
    match last_err {
        Some(e) => Err(DidaError::Io(e)),
        None => Err(DidaError::Sync(format!("no addresses resolved for {host_addr}"))),
    }
}

fn http_request(
    host_addr: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<(u16, Vec<u8>)> {
    reject_header_crlf("host_addr", host_addr)?;
    reject_header_crlf("method", method)?;
    reject_header_crlf("path", path)?;
    for (k, v) in headers {
        reject_header_crlf("header name", k)?;
        reject_header_crlf("header value", v)?;
    }

    let mut stream = connect_tcp(host_addr, HTTP_TIMEOUT)?;
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(HTTP_TIMEOUT))?;
    stream.set_write_timeout(Some(HTTP_TIMEOUT))?;

    let payload = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host_addr}\r\nConnection: close\r\n"
    );
    if !payload.is_empty() || method == "POST" {
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes())?;
    if !payload.is_empty() {
        stream.write_all(payload)?;
    }
    stream.flush()?;

    let (head, mut leftover) = read_http_head(&mut stream)?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status = parse_status_code(status_line)?;
    let resp_headers = parse_headers(lines);

    let body_bytes = if find_header_value(&resp_headers, "Transfer-Encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        read_chunked_body(&mut stream, leftover)?
    } else if let Some(len_str) = find_header_value(&resp_headers, "Content-Length") {
        let content_len: usize = len_str
            .parse()
            .map_err(|_| DidaError::Sync("invalid response Content-Length".into()))?;
        if content_len > MAX_HTTP_BODY_BYTES {
            return Err(DidaError::Sync("HTTP response body too large".into()));
        }
        if leftover.len() > content_len {
            leftover.truncate(content_len);
        } else if leftover.len() < content_len {
            let remaining = (content_len - leftover.len()) as u64;
            let mut limited = Read::by_ref(&mut stream).take(remaining);
            let mut chunk = [0u8; 8192];
            while leftover.len() < content_len {
                let n = limited.read(&mut chunk)?;
                if n == 0 {
                    return Err(DidaError::Sync("truncated HTTP response body".into()));
                }
                leftover.extend_from_slice(&chunk[..n]);
            }
        }
        leftover
    } else {
        if leftover.len() > MAX_HTTP_BODY_BYTES {
            return Err(DidaError::Sync("HTTP response body too large".into()));
        }
        let max_additional = (MAX_HTTP_BODY_BYTES - leftover.len() + 1) as u64;
        let mut limited = Read::by_ref(&mut stream).take(max_additional);
        let mut chunk = [0u8; 8192];
        loop {
            let n = limited.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            leftover.extend_from_slice(&chunk[..n]);
            if leftover.len() > MAX_HTTP_BODY_BYTES {
                return Err(DidaError::Sync("HTTP response body too large".into()));
            }
        }
        leftover
    };

    Ok((status, body_bytes))
}

fn read_chunked_body(stream: &mut TcpStream, mut buf: Vec<u8>) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        let pos = loop {
            if let Some(pos) = find_subsequence(&buf, b"\r\n") {
                if pos > MAX_CHUNK_LINE_BYTES {
                    return Err(DidaError::Sync("chunk size header line too long".into()));
                }
                break pos;
            }
            if buf.len() > MAX_CHUNK_LINE_BYTES {
                return Err(DidaError::Sync("chunk size header line too long".into()));
            }
            let n = stream.read(&mut tmp)?;
            if n == 0 {
                return Err(DidaError::Sync("unexpected EOF reading chunk size".into()));
            }
            buf.extend_from_slice(&tmp[..n]);
        };
        let size_line = std::str::from_utf8(&buf[..pos])
            .map_err(|_| DidaError::Sync("invalid chunk size utf-8".into()))?;
        let hex_size = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex_size, 16)
            .map_err(|_| DidaError::Sync("invalid chunk size hex".into()))?;
        buf.drain(..pos + 2);
        if size == 0 {
            return Ok(out);
        }
        if out.len().saturating_add(size) > MAX_HTTP_BODY_BYTES {
            return Err(DidaError::Sync("chunked HTTP body too large".into()));
        }
        let needed = size
            .checked_add(2)
            .ok_or_else(|| DidaError::Sync("chunk size overflow".into()))?;
        while buf.len() < needed {
            let n = stream.read(&mut tmp)?;
            if n == 0 {
                return Err(DidaError::Sync("unexpected EOF reading chunk data".into()));
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        if &buf[size..needed] != b"\r\n" {
            return Err(DidaError::Sync(
                "missing trailing CRLF after chunk payload".into(),
            ));
        }
        out.extend_from_slice(&buf[..size]);
        buf.drain(..needed);
    }
}

fn parse_status_code(status_line: &str) -> Result<u16> {
    status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| DidaError::Sync(format!("malformed HTTP status line: {status_line}")))?
        .parse::<u16>()
        .map_err(|_| DidaError::Sync(format!("invalid HTTP status code: {status_line}")))
}
