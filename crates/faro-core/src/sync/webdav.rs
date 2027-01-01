use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as B64_STANDARD, Engine as _};
use chrono::Utc;
use quick_xml::events::Event;
use quick_xml::Reader;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use ureq::http::{Method, Request};
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;
use url::Url;
use uuid::Uuid;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::sync::crypto::{EncryptedEnvelope, VaultCrypto};
use crate::sync::engine::{
    compact_excluded_ranges, merge_excluded_ranges, seq_in_ranges, SyncEngine, SyncOpRecord,
};

pub const WEBDAV_CONFIG_META_KEY: &str = "sync_webdav_config";
pub const WEBDAV_INGESTED_CHUNKS_META_KEY: &str = "sync_webdav_ingested_chunks";
pub const WEBDAV_EXCLUDED_SEQS_META_KEY: &str = "sync_webdav_excluded_seqs";
pub const DEFAULT_WEBDAV_REMOTE_ROOT: &str = "/Faro/sync";
pub const DEFAULT_WEBDAV_SYNC_INTERVAL_SEC: u64 = 300;

pub(crate) const WEBDAV_PEER_ID: &str = "webdav";
const WEBDAV_MANIFEST_FILENAME: &str = "manifest.faroenc";
const WEBDAV_MANIFEST_AAD: &str = "webdav:manifest";
const WEBDAV_PAYLOAD_VERSION: u8 = 1;
const MIN_SYNC_INTERVAL_SEC: u64 = 30;
const MAX_SYNC_INTERVAL_SEC: u64 = 86_400;
const MAX_RATE_LIMIT_RETRIES: usize = 3;
const MAX_RETRY_AFTER_SECS: u64 = 2;
const MAX_MANIFEST_RETRIES: usize = 3;
const OP_FETCH_BATCH_SIZE: usize = 5000;
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RESPONSE_BYTES: u64 = 64 * 1024 * 1024;
const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getetag/></d:prop></d:propfind>"#;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavConfig {
    pub enabled: bool,
    pub base_url: String,
    pub username: String,
    pub password: String,
    pub remote_root: String,
    pub auto_sync_interval_sec: u64,
}

impl Default for WebDavConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: String::new(),
            username: String::new(),
            password: String::new(),
            remote_root: DEFAULT_WEBDAV_REMOTE_ROOT.to_string(),
            auto_sync_interval_sec: DEFAULT_WEBDAV_SYNC_INTERVAL_SEC,
        }
    }
}

impl std::fmt::Debug for WebDavConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebDavConfig")
            .field("enabled", &self.enabled)
            .field("base_url", &self.base_url)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .field("remote_root", &self.remote_root)
            .field("auto_sync_interval_sec", &self.auto_sync_interval_sec)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavPublicConfig {
    pub enabled: bool,
    pub base_url: String,
    pub username: String,
    pub has_password: bool,
    pub remote_root: String,
    pub auto_sync_interval_sec: u64,
    pub last_sync_at: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavSyncSummary {
    pub uploaded_ops: usize,
    pub downloaded_chunks: usize,
    pub applied_ops: usize,
    pub skipped_duplicates: usize,
    pub manifest_retries: usize,
    pub synced_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub etag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebDavGetResult {
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebDavPutOutcome {
    Saved { etag: Option<String> },
    PreconditionFailed,
}

pub trait WebDavTransport: Send + Sync {
    fn mkcol(&self, rel_path: &str) -> Result<()>;
    fn propfind_children(&self, rel_path: &str) -> Result<Vec<WebDavEntry>>;
    fn get(&self, rel_path: &str) -> Result<Option<WebDavGetResult>>;
    fn put(
        &self,
        rel_path: &str,
        bytes: &[u8],
        if_match: Option<&str>,
    ) -> Result<WebDavPutOutcome>;
    fn delete(&self, rel_path: &str) -> Result<()>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WebDavChunkPayload {
    version: u8,
    device_id: String,
    from_seq: i64,
    to_seq: i64,
    created_at_ms: i64,
    ops: Vec<SyncOpRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WebDavManifest {
    version: u8,
    updated_at_ms: i64,
    device_chunks: BTreeMap<String, Vec<String>>,
}

impl Default for WebDavManifest {
    fn default() -> Self {
        Self {
            version: WEBDAV_PAYLOAD_VERSION,
            updated_at_ms: 0,
            device_chunks: BTreeMap::new(),
        }
    }
}

struct HttpRawResponse {
    status: u16,
    etag: Option<String>,
    body: Vec<u8>,
}

pub struct HttpWebDavTransport {
    agent: Agent,
    base_url: Url,
    base_segments: Vec<String>,
    base_path: String,
    auth_header: Option<String>,
}

impl HttpWebDavTransport {
    pub fn new(config: &WebDavConfig) -> Result<Self> {
        let normalized_url = validate_base_url(&config.base_url, true)?;
        let base_url = Url::parse(&normalized_url)
            .map_err(|e| FaroError::Validation(format!("invalid WebDAV base_url: {e}")))?;

        let base_segments: Vec<String> = base_url
            .path_segments()
            .map(|segs| {
                segs.filter(|s| !s.is_empty())
                    .map(percent_decode_utf8)
                    .collect()
            })
            .unwrap_or_default();
        let base_path = if base_segments.is_empty() {
            String::new()
        } else {
            format!("/{}", base_segments.join("/"))
        };

        let auth_header = if !config.username.is_empty() || !config.password.is_empty() {
            let user = config.username.trim();
            if user.chars().any(char::is_control) || config.password.chars().any(char::is_control) {
                return Err(FaroError::Validation(
                    "WebDAV credentials must not contain control characters".into(),
                ));
            }
            let encoded = B64_STANDARD.encode(format!("{user}:{}", config.password).as_bytes());
            Some(format!("Basic {encoded}"))
        } else {
            None
        };

        #[cfg(not(target_os = "android"))]
        let tls_provider = TlsProvider::NativeTls;
        #[cfg(target_os = "android")]
        let tls_provider = TlsProvider::Rustls;
        let tls = TlsConfig::builder()
            .provider(tls_provider)
            .build();
        // Direct connections avoid accidental local dead-proxy interception (e.g. loopback tests
        // and domestic Jianguoyun endpoints).
        let agent: Agent = Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            .proxy(None)
            .timeout_global(Some(HTTP_TIMEOUT))
            .build()
            .into();

        Ok(Self {
            agent,
            base_url,
            base_segments,
            base_path,
            auth_header,
        })
    }

    fn build_request_url(&self, rel_path: &str, trailing_slash: bool) -> Result<(String, String)> {
        let mut url = self.base_url.clone();
        let clean_rel = validate_relative_path(rel_path)?;
        {
            let mut segs = url.path_segments_mut().map_err(|_| {
                FaroError::Validation("WebDAV base_url cannot be used as a path base".into())
            })?;
            segs.clear();
            for s in &self.base_segments {
                segs.push(s);
            }
            for s in clean_rel.split('/').filter(|s| !s.is_empty()) {
                segs.push(s);
            }
            if trailing_slash {
                segs.push("");
            }
        }
        let full_path = normalize_path_str(url.path());
        Ok((url.to_string(), full_path))
    }

    fn send_with_retry(
        &self,
        method: &str,
        rel_path: &str,
        trailing_slash: bool,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<(HttpRawResponse, String)> {
        let (url_str, full_path) = self.build_request_url(rel_path, trailing_slash)?;
        let http_method = Method::from_bytes(method.as_bytes())
            .map_err(|e| FaroError::Sync(format!("invalid HTTP method '{method}': {e}")))?;

        for attempt in 0..=MAX_RATE_LIMIT_RETRIES {
            let mut builder = Request::builder().method(http_method.clone()).uri(&url_str);
            if let Some(ref auth) = self.auth_header {
                builder = builder.header("Authorization", auth.as_str());
            }
            for (k, v) in headers {
                builder = builder.header(*k, *v);
            }

            let mut resp = match body {
                Some(bytes) => {
                    let req = builder
                        .body(bytes.to_vec())
                        .map_err(|e| FaroError::Sync(format!("failed to build request: {e}")))?;
                    self.agent.run(req)
                }
                None => {
                    let req = builder
                        .body(())
                        .map_err(|e| FaroError::Sync(format!("failed to build request: {e}")))?;
                    self.agent.run(req)
                }
            }
            .map_err(|e| FaroError::Sync(format!("WebDAV {method} {rel_path} failed: {e}")))?;

            let status = resp.status().as_u16();
            if status == 429 || status == 503 {
                if attempt < MAX_RATE_LIMIT_RETRIES {
                    let retry_after = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok());
                    let delay = compute_retry_delay(retry_after, attempt);
                    if !delay.is_zero() {
                        thread::sleep(delay);
                    }
                    continue;
                }
                return Err(FaroError::Sync(format!(
                    "WebDAV {method} {rel_path} rate limited (HTTP {status}) after {MAX_RATE_LIMIT_RETRIES} retries"
                )));
            }

            let etag = resp
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            let resp_body = resp
                .body_mut()
                .with_config()
                .limit(MAX_RESPONSE_BYTES)
                .read_to_vec()
                .map_err(|e| {
                    FaroError::Sync(format!(
                        "failed to read WebDAV response for {method} {rel_path}: {e}"
                    ))
                })?;

            return Ok((
                HttpRawResponse {
                    status,
                    etag,
                    body: resp_body,
                },
                full_path,
            ));
        }

        Err(FaroError::Sync(format!(
            "WebDAV {method} {rel_path} exhausted retry attempts"
        )))
    }
}

impl WebDavTransport for HttpWebDavTransport {
    fn mkcol(&self, rel_path: &str) -> Result<()> {
        let clean = validate_relative_path(rel_path)?;
        if clean == "/" {
            return Ok(());
        }
        let (resp, _) = self.send_with_retry("MKCOL", &clean, true, &[], None)?;
        match resp.status {
            200 | 201 | 204 | 301 | 405 => Ok(()),
            401 | 403 => Err(FaroError::Unauthorized(format!(
                "WebDAV MKCOL {clean} rejected (HTTP {})",
                resp.status
            ))),
            409 => Err(FaroError::Sync(format!(
                "WebDAV MKCOL {clean} failed: parent collection missing (HTTP 409)"
            ))),
            other => Err(FaroError::Sync(format!(
                "WebDAV MKCOL {clean} failed (HTTP {other})"
            ))),
        }
    }

    fn propfind_children(&self, rel_path: &str) -> Result<Vec<WebDavEntry>> {
        let (resp, full_path) = self.send_with_retry(
            "PROPFIND",
            rel_path,
            true,
            &[
                ("Depth", "1"),
                ("Content-Type", "application/xml; charset=utf-8"),
            ],
            Some(PROPFIND_BODY.as_bytes()),
        )?;
        match resp.status {
            200 | 207 => {
                let xml = std::str::from_utf8(&resp.body).map_err(|e| {
                    FaroError::Sync(format!("invalid UTF-8 in PROPFIND XML response: {e}"))
                })?;
                let mut entries = parse_propfind_xml(xml, &full_path)?;
                for entry in &mut entries {
                    entry.path = strip_base_prefix(&entry.path, &self.base_path);
                }
                Ok(entries)
            }
            404 => Ok(Vec::new()),
            401 | 403 => Err(FaroError::Unauthorized(format!(
                "WebDAV PROPFIND {rel_path} rejected (HTTP {})",
                resp.status
            ))),
            other => Err(FaroError::Sync(format!(
                "WebDAV PROPFIND {rel_path} failed (HTTP {other})"
            ))),
        }
    }

    fn get(&self, rel_path: &str) -> Result<Option<WebDavGetResult>> {
        let (resp, _) = self.send_with_retry("GET", rel_path, false, &[], None)?;
        match resp.status {
            200..=299 => Ok(Some(WebDavGetResult {
                bytes: resp.body,
                etag: resp.etag,
            })),
            404 => Ok(None),
            401 | 403 => Err(FaroError::Unauthorized(format!(
                "WebDAV GET {rel_path} rejected (HTTP {})",
                resp.status
            ))),
            other => Err(FaroError::Sync(format!(
                "WebDAV GET {rel_path} failed (HTTP {other})"
            ))),
        }
    }

    fn put(
        &self,
        rel_path: &str,
        bytes: &[u8],
        if_match: Option<&str>,
    ) -> Result<WebDavPutOutcome> {
        let mut headers = vec![("Content-Type", "application/octet-stream")];
        if let Some(etag) = if_match {
            headers.push(("If-Match", etag));
        }
        let (resp, _) = self.send_with_retry("PUT", rel_path, false, &headers, Some(bytes))?;
        match resp.status {
            200..=299 => Ok(WebDavPutOutcome::Saved { etag: resp.etag }),
            412 => Ok(WebDavPutOutcome::PreconditionFailed),
            401 | 403 => Err(FaroError::Unauthorized(format!(
                "WebDAV PUT {rel_path} rejected (HTTP {})",
                resp.status
            ))),
            other => Err(FaroError::Sync(format!(
                "WebDAV PUT {rel_path} failed (HTTP {other})"
            ))),
        }
    }

    fn delete(&self, rel_path: &str) -> Result<()> {
        let (resp, _) = self.send_with_retry("DELETE", rel_path, false, &[], None)?;
        match resp.status {
            200 | 202 | 204 | 404 => Ok(()),
            401 | 403 => Err(FaroError::Unauthorized(format!(
                "WebDAV DELETE {rel_path} rejected (HTTP {})",
                resp.status
            ))),
            other => Err(FaroError::Sync(format!(
                "WebDAV DELETE {rel_path} failed (HTTP {other})"
            ))),
        }
    }
}

pub struct WebDavConfigRepo;

impl WebDavConfigRepo {
    pub fn load(db: &FaroDb) -> Result<WebDavConfig> {
        let raw: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [WEBDAV_CONFIG_META_KEY],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            None => Ok(WebDavConfig::default()),
            Some(s) => serde_json::from_str(&s)
                .map_err(|e| FaroError::Sync(format!("invalid WebDAV config json: {e}"))),
        }
    }

    pub fn load_public(db: &FaroDb) -> Result<WebDavPublicConfig> {
        let cfg = Self::load(db)?;
        let (_, last_sync_at, last_error) = load_webdav_peer_state(db)?;
        Ok(WebDavPublicConfig {
            enabled: cfg.enabled,
            base_url: cfg.base_url,
            username: cfg.username,
            has_password: !cfg.password.is_empty(),
            remote_root: cfg.remote_root,
            auto_sync_interval_sec: cfg.auto_sync_interval_sec,
            last_sync_at,
            last_error,
        })
    }

    pub fn save(db: &FaroDb, config: &WebDavConfig) -> Result<WebDavPublicConfig> {
        let base_url = validate_base_url(&config.base_url, config.enabled)?;
        let remote_root = normalize_remote_root(&config.remote_root)?;
        let auto_sync_interval_sec = config
            .auto_sync_interval_sec
            .clamp(MIN_SYNC_INTERVAL_SEC, MAX_SYNC_INTERVAL_SEC);
        let normalized = WebDavConfig {
            enabled: config.enabled,
            base_url,
            username: config.username.trim().to_string(),
            password: config.password.clone(),
            remote_root,
            auto_sync_interval_sec,
        };
        let encoded = serde_json::to_string(&normalized)
            .map_err(|e| FaroError::Sync(format!("failed to encode WebDAV config: {e}")))?;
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
                params![WEBDAV_CONFIG_META_KEY, encoded, now],
            )?;
            Ok(())
        })?;
        Self::load_public(db)
    }
}

pub struct WebDavSyncAdapter;

impl WebDavSyncAdapter {
    pub fn test_connection(config: &WebDavConfig) -> Result<()> {
        validate_base_url(&config.base_url, true)?;
        if config.username.trim().is_empty() || config.password.is_empty() {
            return Err(FaroError::Validation(
                "WebDAV username and password are required".into(),
            ));
        }
        let remote_root = normalize_remote_root(&config.remote_root)?;
        let transport = HttpWebDavTransport::new(config)?;
        ensure_dir_hierarchy(&transport, &remote_root)?;
        transport.propfind_children(&remote_root)?;
        Ok(())
    }

    pub fn sync_now(db: &FaroDb, config: &WebDavConfig) -> Result<WebDavSyncSummary> {
        let endpoint = config.base_url.trim();
        let transport = match HttpWebDavTransport::new(config) {
            Ok(t) => t,
            Err(e) => {
                let _ = record_webdav_error(db, endpoint, &e.to_string());
                return Err(e);
            }
        };
        Self::sync_with_transport(db, &config.remote_root, endpoint, &transport)
    }

    pub fn sync_with_transport(
        db: &FaroDb,
        remote_root: &str,
        endpoint: &str,
        transport: &dyn WebDavTransport,
    ) -> Result<WebDavSyncSummary> {
        match sync_with_transport_inner(db, remote_root, endpoint, transport) {
            Ok(summary) => Ok(summary),
            Err(e) => {
                let _ = record_webdav_error(db, endpoint, &e.to_string());
                Err(e)
            }
        }
    }
}

fn sync_with_transport_inner(
    db: &FaroDb,
    remote_root: &str,
    endpoint: &str,
    transport: &dyn WebDavTransport,
) -> Result<WebDavSyncSummary> {
    let root = normalize_remote_root(remote_root)?;
    let vault_key = VaultCrypto::ensure_vault_key(db)?;
    let local_device_id = db.device_id();
    let (last_pushed_seq, _, _) = load_webdav_peer_state(db)?;
    let mut excluded_ranges = load_excluded_seqs(db)?;

    let devices_dir = format!("{root}/devices");
    let local_dir = format!("{devices_dir}/{local_device_id}");
    let manifest_path = format!("{root}/{WEBDAV_MANIFEST_FILENAME}");

    // Ensure full collection hierarchy step-by-step via MKCOL.
    ensure_dir_hierarchy(transport, &root)?;
    transport.mkcol(&devices_dir)?;
    transport.mkcol(&local_dir)?;

    // Snapshot ALL pending local + LAN-relayed ops (excluding WebDAV-pulled seq ranges)
    // BEFORE pulling remote WebDAV chunks in this cycle.
    let (pending_ops, snapshot_max_seq) =
        collect_pending_relay_ops(db, last_pushed_seq, &excluded_ranges)?;

    let mut summary = WebDavSyncSummary::default();

    // Read current encrypted manifest (if present).
    let (mut manifest, mut manifest_etag) = match transport.get(&manifest_path)? {
        Some(res) => {
            let parsed = decrypt_manifest(&vault_key, &res.bytes)?;
            (parsed, res.etag)
        }
        None => (WebDavManifest::default(), None),
    };

    // Collect remote chunks from both manifest and PROPFIND discovery.
    let mut remote_chunks: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (dev_id, files) in &manifest.device_chunks {
        if dev_id == local_device_id || !is_safe_path_segment(dev_id) {
            continue;
        }
        for fname in files {
            if is_safe_chunk_filename(fname) {
                remote_chunks
                    .entry(dev_id.clone())
                    .or_default()
                    .insert(fname.clone());
            }
        }
    }

    let mut discovered_unlisted_remote = false;
    let device_entries = transport.propfind_children(&devices_dir)?;
    for dev_entry in device_entries {
        if !dev_entry.is_dir
            || dev_entry.name == local_device_id
            || !is_safe_path_segment(&dev_entry.name)
        {
            continue;
        }
        let dev_dir = format!("{devices_dir}/{}", dev_entry.name);
        let child_entries = transport.propfind_children(&dev_dir)?;
        for child in child_entries {
            if child.is_dir || !is_safe_chunk_filename(&child.name) {
                continue;
            }
            let in_manifest = manifest
                .device_chunks
                .get(&dev_entry.name)
                .map(|v| v.iter().any(|f| f == &child.name))
                .unwrap_or(false);
            if !in_manifest {
                discovered_unlisted_remote = true;
            }
            remote_chunks
                .entry(dev_entry.name.clone())
                .or_default()
                .insert(child.name);
        }
    }

    // Download and decrypt ALL un-ingested remote chunks across ALL remote devices first,
    // failing before modifying the DB if any chunk fails decryption or validation.
    let mut ingested = load_ingested_chunks(db)?;
    let mut downloaded_chunks: Vec<(String, Vec<SyncOpRecord>)> = Vec::new();
    for (dev_id, filenames) in &remote_chunks {
        for filename in filenames {
            let chunk_key = format!("{dev_id}/{filename}");
            if ingested.contains(&chunk_key) {
                continue;
            }
            let chunk_path = format!("{devices_dir}/{dev_id}/{filename}");
            let Some(get_res) = transport.get(&chunk_path)? else {
                continue;
            };
            let env: EncryptedEnvelope = serde_json::from_slice(&get_res.bytes).map_err(|e| {
                FaroError::Sync(format!(
                    "invalid encrypted envelope for WebDAV chunk {chunk_key}: {e}"
                ))
            })?;
            let aad = chunk_aad(dev_id, filename);
            let payload: WebDavChunkPayload =
                VaultCrypto::decrypt_json(&vault_key, &aad, &env).map_err(|_| {
                    FaroError::Sync(format!(
                        "failed to decrypt WebDAV chunk {chunk_key} — verify recovery code / vault key matches"
                    ))
                })?;
            if payload.version != WEBDAV_PAYLOAD_VERSION {
                return Err(FaroError::Sync(format!(
                    "unsupported WebDAV chunk version {} in {chunk_key}",
                    payload.version
                )));
            }
            // Validate uploader folder matches payload.device_id; individual ops inside
            // payload.ops retain their original authoring device_id for LAN->WebDAV relay.
            if payload.device_id != *dev_id {
                return Err(FaroError::Sync(format!(
                    "WebDAV chunk device_id mismatch in {chunk_key}"
                )));
            }
            downloaded_chunks.push((chunk_key, payload.ops));
        }
    }

    // Apply ALL downloaded remote ops together in ONE global topological transaction so
    // cross-device parent-child FKs resolve regardless of lexicographic device_id order.
    if !downloaded_chunks.is_empty() {
        let chunk_count = downloaded_chunks.len();
        let mut all_remote_ops = Vec::new();
        let mut new_chunk_keys = Vec::with_capacity(chunk_count);
        for (chunk_key, ops) in downloaded_chunks {
            new_chunk_keys.push(chunk_key);
            all_remote_ops.extend(ops);
        }
        let report = SyncEngine::apply_remote_ops(db, &all_remote_ops)?;
        for key in new_chunk_keys {
            ingested.insert(key);
        }
        merge_excluded_ranges(&mut excluded_ranges, report.inserted_seq_range);
        save_ingested_and_excluded(db, &ingested, &excluded_ranges)?;
        summary.downloaded_chunks += chunk_count;
        summary.applied_ops += report.applied;
        summary.skipped_duplicates += report.skipped_duplicates;
    }

    // Batch all pending local + LAN-relayed ops into ONE immutable encrypted chunk PUT per sync cycle.
    let mut uploaded_filename: Option<String> = None;
    let mut new_pushed_seq = last_pushed_seq.max(snapshot_max_seq);
    if !pending_ops.is_empty() {
        let from_seq = pending_ops.first().map(|o| o.seq).unwrap_or(0);
        let to_seq = pending_ops.last().map(|o| o.seq).unwrap_or(0);
        let filename = format!(
            "chunk-{from_seq:012}-{to_seq:012}-{}.faroenc",
            Uuid::now_v7()
        );
        let payload = WebDavChunkPayload {
            version: WEBDAV_PAYLOAD_VERSION,
            device_id: local_device_id.to_string(),
            from_seq,
            to_seq,
            created_at_ms: Utc::now().timestamp_millis(),
            ops: pending_ops,
        };
        let aad = chunk_aad(local_device_id, &filename);
        let env = VaultCrypto::encrypt_json(&vault_key, &aad, &payload)?;
        let chunk_bytes = serde_json::to_vec(&env)
            .map_err(|e| FaroError::Sync(format!("failed to encode WebDAV chunk: {e}")))?;
        let chunk_path = format!("{local_dir}/{filename}");
        match transport.put(&chunk_path, &chunk_bytes, None)? {
            WebDavPutOutcome::Saved { .. } => {
                summary.uploaded_ops = payload.ops.len();
                new_pushed_seq = new_pushed_seq.max(to_seq);
                uploaded_filename = Some(filename);
            }
            WebDavPutOutcome::PreconditionFailed => {
                return Err(FaroError::Sync(format!(
                    "unexpected 412 conflict uploading immutable chunk {chunk_path}"
                )));
            }
        }
    }

    // Update manifest.faroenc with optimistic locking (If-Match + bounded 412 retries).
    if uploaded_filename.is_some() || discovered_unlisted_remote {
        let mut retry_count = 0usize;
        loop {
            merge_manifest_chunks(
                &mut manifest,
                &remote_chunks,
                local_device_id,
                uploaded_filename.as_deref(),
            );
            manifest.version = WEBDAV_PAYLOAD_VERSION;
            manifest.updated_at_ms = Utc::now().timestamp_millis();
            let env = VaultCrypto::encrypt_json(&vault_key, WEBDAV_MANIFEST_AAD, &manifest)?;
            let manifest_bytes = serde_json::to_vec(&env)
                .map_err(|e| FaroError::Sync(format!("failed to encode WebDAV manifest: {e}")))?;

            match transport.put(&manifest_path, &manifest_bytes, manifest_etag.as_deref()) {
                Ok(WebDavPutOutcome::Saved { .. }) => break,
                Ok(WebDavPutOutcome::PreconditionFailed) => {
                    if retry_count >= MAX_MANIFEST_RETRIES {
                        // Immutable chunk is already persisted and discoverable via PROPFIND.
                        break;
                    }
                    retry_count += 1;
                    summary.manifest_retries += 1;
                    let latest_opt = match transport.get(&manifest_path) {
                        Ok(opt) => opt,
                        Err(FaroError::Sync(_)) | Err(FaroError::Io(_)) => {
                            // Immutable chunk is already persisted and discoverable via PROPFIND.
                            break;
                        }
                        Err(err) => return Err(err),
                    };
                    match latest_opt {
                        Some(latest) => {
                            manifest = decrypt_manifest(&vault_key, &latest.bytes)?;
                            manifest_etag = latest.etag;
                        }
                        None => {
                            manifest = WebDavManifest::default();
                            manifest_etag = None;
                        }
                    }
                }
                Err(FaroError::Sync(_)) | Err(FaroError::Io(_)) => {
                    // Immutable chunk is already persisted and discoverable via PROPFIND.
                    break;
                }
                Err(err) => return Err(err),
            }
        }
    }

    let now = Utc::now().timestamp_millis();
    compact_excluded_ranges(&mut new_pushed_seq, &mut excluded_ranges, None);
    record_webdav_success_and_excluded(db, endpoint, new_pushed_seq, now, &excluded_ranges)?;
    summary.synced_at_ms = now;
    Ok(summary)
}

pub fn parse_propfind_xml(xml: &str, queried_path: &str) -> Result<Vec<WebDavEntry>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);

    let norm_queried = normalize_path_str(queried_path);
    let mut entries = Vec::new();
    let mut stack: Vec<String> = Vec::new();

    let mut in_response = false;
    let mut cur_href = String::new();
    let mut cur_is_dir = false;
    let mut cur_etag_buf = String::new();
    let mut cur_etag: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local_name_lower(e.name().as_ref());
                if name == "response" {
                    in_response = true;
                    cur_href.clear();
                    cur_is_dir = false;
                    cur_etag_buf.clear();
                    cur_etag = None;
                } else if in_response
                    && name == "collection"
                    && stack.last().map(String::as_str) == Some("resourcetype")
                {
                    cur_is_dir = true;
                } else if in_response && name == "getetag" {
                    cur_etag_buf.clear();
                }
                stack.push(name);
            }
            Ok(Event::Empty(e)) => {
                let name = local_name_lower(e.name().as_ref());
                if in_response
                    && name == "collection"
                    && stack.last().map(String::as_str) == Some("resourcetype")
                {
                    cur_is_dir = true;
                }
            }
            Ok(Event::Text(e)) => {
                if in_response {
                    let unescaped = e.unescape().map_err(|err| {
                        FaroError::Sync(format!("invalid XML text in PROPFIND response: {err}"))
                    })?;
                    match stack.last().map(String::as_str) {
                        Some("href") => cur_href.push_str(&unescaped),
                        Some("getetag") => cur_etag_buf.push_str(&unescaped),
                        _ => {}
                    }
                }
            }
            Ok(Event::CData(e)) => {
                if in_response {
                    let text = String::from_utf8_lossy(e.as_ref());
                    match stack.last().map(String::as_str) {
                        Some("href") => cur_href.push_str(&text),
                        Some("getetag") => cur_etag_buf.push_str(&text),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = local_name_lower(e.name().as_ref());
                if let Some(pos) = stack.iter().rposition(|t| t == &name) {
                    stack.truncate(pos);
                }
                if in_response && name == "getetag" {
                    let trimmed = cur_etag_buf.trim();
                    if !trimmed.is_empty() {
                        cur_etag = Some(trimmed.to_string());
                    }
                    cur_etag_buf.clear();
                } else if name == "response" && in_response {
                    let trimmed_href = cur_href.trim();
                    if !trimmed_href.is_empty() {
                        let norm_path = normalize_path_str(trimmed_href);
                        if norm_path != norm_queried {
                            if let Some(entry_name) =
                                norm_path.rsplit('/').find(|s| !s.is_empty())
                            {
                                entries.push(WebDavEntry {
                                    name: entry_name.to_string(),
                                    path: norm_path,
                                    is_dir: cur_is_dir,
                                    etag: cur_etag.take(),
                                });
                            }
                        }
                    }
                    in_response = false;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(FaroError::Sync(format!(
                    "failed to parse WebDAV PROPFIND XML: {e}"
                )));
            }
            _ => {}
        }
    }

    Ok(entries)
}

fn decrypt_manifest(
    vault_key: &crate::sync::crypto::VaultKey,
    bytes: &[u8],
) -> Result<WebDavManifest> {
    let env: EncryptedEnvelope = serde_json::from_slice(bytes).map_err(|e| {
        FaroError::Sync(format!("invalid encrypted envelope for WebDAV manifest: {e}"))
    })?;
    let manifest: WebDavManifest = VaultCrypto::decrypt_json(vault_key, WEBDAV_MANIFEST_AAD, &env)
        .map_err(|_| {
            FaroError::Sync(
                "failed to decrypt WebDAV manifest — verify recovery code / vault key matches"
                    .into(),
            )
        })?;
    if manifest.version != WEBDAV_PAYLOAD_VERSION {
        return Err(FaroError::Sync(format!(
            "unsupported WebDAV manifest version: {}",
            manifest.version
        )));
    }
    Ok(manifest)
}

fn merge_manifest_chunks(
    manifest: &mut WebDavManifest,
    remote_chunks: &BTreeMap<String, BTreeSet<String>>,
    local_device_id: &str,
    uploaded_filename: Option<&str>,
) {
    let mut merged: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (dev_id, files) in &manifest.device_chunks {
        if !is_safe_path_segment(dev_id) {
            continue;
        }
        let set = merged.entry(dev_id.clone()).or_default();
        for f in files {
            if is_safe_chunk_filename(f) {
                set.insert(f.clone());
            }
        }
    }
    for (dev_id, files) in remote_chunks {
        let set = merged.entry(dev_id.clone()).or_default();
        for f in files {
            set.insert(f.clone());
        }
    }
    if let Some(fname) = uploaded_filename {
        merged
            .entry(local_device_id.to_string())
            .or_default()
            .insert(fname.to_string());
    }
    manifest.device_chunks = merged
        .into_iter()
        .map(|(dev_id, files)| (dev_id, files.into_iter().collect()))
        .collect();
}

fn collect_pending_relay_ops(
    db: &FaroDb,
    since_seq: i64,
    excluded_ranges: &[(i64, i64)],
) -> Result<(Vec<SyncOpRecord>, i64)> {
    let mut all_ops = Vec::new();
    let mut cursor = since_seq;
    loop {
        let (batch, next_cursor) =
            SyncEngine::list_ops_since(db, cursor, OP_FETCH_BATCH_SIZE)?;
        let count = batch.len();
        for op in batch {
            if !seq_in_ranges(op.seq, excluded_ranges) {
                all_ops.push(op);
            }
        }
        cursor = next_cursor;
        if count < OP_FETCH_BATCH_SIZE {
            break;
        }
    }
    Ok((all_ops, cursor))
}

fn ensure_dir_hierarchy(transport: &dyn WebDavTransport, remote_root: &str) -> Result<()> {
    let mut current = String::new();
    for seg in remote_root.split('/').filter(|s| !s.is_empty()) {
        current.push('/');
        current.push_str(seg);
        transport.mkcol(&current)?;
    }
    Ok(())
}

fn chunk_aad(device_id: &str, filename: &str) -> String {
    format!("webdav:chunk:{device_id}:{filename}")
}

fn validate_base_url(raw: &str, required: bool) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return if required {
            Err(FaroError::Validation("WebDAV base_url cannot be empty".into()))
        } else {
            Ok(String::new())
        };
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(FaroError::Validation(
            "WebDAV base_url must not contain whitespace or control characters".into(),
        ));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|e| FaroError::Validation(format!("invalid WebDAV base_url: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(FaroError::Validation(
            "WebDAV base_url must use http:// or https://".into(),
        ));
    }
    let host = match parsed.host_str() {
        Some(h) if !h.is_empty() => h,
        _ => return Err(FaroError::Validation("WebDAV base_url must include a valid host".into())),
    };
    if parsed.scheme() == "http" {
        let hl = host.trim_matches(|c| c == '[' || c == ']').to_ascii_lowercase();
        if hl != "localhost" && hl != "127.0.0.1" && hl != "::1" {
            return Err(FaroError::Validation(
                "WebDAV base_url must use https:// for non-local hosts (http:// is only allowed for localhost/127.0.0.1/::1)".into(),
            ));
        }
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(FaroError::Validation(
            "WebDAV base_url must not contain embedded credentials; use username/password fields instead"
                .into(),
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(FaroError::Validation(
            "WebDAV base_url must not contain query parameters or fragments".into(),
        ));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

fn normalize_remote_root(raw: &str) -> Result<String> {
    if raw.chars().any(char::is_control) {
        return Err(FaroError::Validation(
            "WebDAV remote_root must not contain control characters".into(),
        ));
    }
    if raw.contains('\\') {
        return Err(FaroError::Validation(
            "WebDAV remote_root must use '/' separators".into(),
        ));
    }
    let mut segs = Vec::new();
    for seg in raw.trim().split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(FaroError::Validation(
                "WebDAV remote_root must not contain '..' path segments".into(),
            ));
        }
        segs.push(seg);
    }
    if segs.is_empty() {
        Ok(DEFAULT_WEBDAV_REMOTE_ROOT.to_string())
    } else {
        Ok(format!("/{}", segs.join("/")))
    }
}

fn validate_relative_path(raw: &str) -> Result<String> {
    if raw.chars().any(char::is_control) || raw.contains('\\') {
        return Err(FaroError::Validation(
            "WebDAV path contains invalid characters".into(),
        ));
    }
    let mut segs = Vec::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(FaroError::Validation(
                "WebDAV path must not contain '..' segments".into(),
            ));
        }
        segs.push(seg);
    }
    if segs.is_empty() {
        Ok("/".to_string())
    } else {
        Ok(format!("/{}", segs.join("/")))
    }
}

fn is_safe_path_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && !seg.contains('/')
        && !seg.contains('\\')
        && !seg.chars().any(char::is_control)
}

fn is_safe_chunk_filename(name: &str) -> bool {
    is_safe_path_segment(name) && name.ends_with(".faroenc")
}

fn local_name_lower(raw: &[u8]) -> String {
    let slice = match raw.iter().rposition(|&b| b == b':') {
        Some(idx) => &raw[idx + 1..],
        None => raw,
    };
    String::from_utf8_lossy(slice).to_ascii_lowercase()
}

fn normalize_path_str(raw: &str) -> String {
    let parsed_path = if raw.starts_with("http://") || raw.starts_with("https://") {
        Url::parse(raw)
            .map(|u| u.path().to_string())
            .unwrap_or_else(|_| raw.split(['?', '#']).next().unwrap_or(raw).to_string())
    } else {
        raw.split(['?', '#']).next().unwrap_or(raw).to_string()
    };
    let decoded = percent_decode_utf8(&parsed_path);
    let segs: Vec<&str> = decoded.split('/').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", segs.join("/"))
    }
}

fn strip_base_prefix(full_path: &str, base_path: &str) -> String {
    if base_path.is_empty() {
        return full_path.to_string();
    }
    if full_path == base_path {
        return "/".to_string();
    }
    if let Some(rest) = full_path.strip_prefix(base_path) {
        if rest.starts_with('/') {
            return rest.to_string();
        }
    }
    full_path.to_string()
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn compute_retry_delay(retry_after: Option<&str>, attempt: usize) -> Duration {
    if let Some(raw) = retry_after {
        if let Ok(secs) = raw.trim().parse::<u64>() {
            return Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS));
        }
    }
    const BACKOFF_MS: [u64; 3] = [50, 150, 350];
    let ms = BACKOFF_MS[attempt.min(BACKOFF_MS.len() - 1)];
    Duration::from_millis(ms)
}

fn load_ingested_chunks(db: &FaroDb) -> Result<BTreeSet<String>> {
    let raw: Option<String> = db
        .conn()
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
            [WEBDAV_INGESTED_CHUNKS_META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    match raw {
        None => Ok(BTreeSet::new()),
        Some(s) => serde_json::from_str(&s).map_err(|e| {
            FaroError::Sync(format!("invalid ingested WebDAV chunks metadata: {e}"))
        }),
    }
}

fn load_excluded_seqs(db: &FaroDb) -> Result<Vec<(i64, i64)>> {
    let raw: Option<String> = db
        .conn()
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
            [WEBDAV_EXCLUDED_SEQS_META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    match raw {
        None => Ok(Vec::new()),
        Some(s) => serde_json::from_str(&s).map_err(|e| {
            FaroError::Sync(format!("invalid WebDAV excluded seqs metadata: {e}"))
        }),
    }
}

fn save_ingested_and_excluded(
    db: &FaroDb,
    ingested: &BTreeSet<String>,
    excluded_ranges: &[(i64, i64)],
) -> Result<()> {
    let encoded_ingested = serde_json::to_string(ingested).map_err(|e| {
        FaroError::Sync(format!("failed to encode ingested WebDAV chunks: {e}"))
    })?;
    let encoded_excluded = serde_json::to_string(excluded_ranges).map_err(|e| {
        FaroError::Sync(format!("failed to encode WebDAV excluded seqs: {e}"))
    })?;
    let now = Utc::now().timestamp_millis();
    // Device-local sync state: never emits sync_ops or advances HLC.
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?3, NULL)
             ON CONFLICT(key) DO UPDATE SET
                 value = excluded.value,
                 updated_at = excluded.updated_at,
                 deleted_at = NULL",
            params![WEBDAV_INGESTED_CHUNKS_META_KEY, encoded_ingested, now],
        )?;
        tx.execute(
            "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?3, NULL)
             ON CONFLICT(key) DO UPDATE SET
                 value = excluded.value,
                 updated_at = excluded.updated_at,
                 deleted_at = NULL",
            params![WEBDAV_EXCLUDED_SEQS_META_KEY, encoded_excluded, now],
        )?;
        Ok(())
    })
}

fn load_webdav_peer_state(db: &FaroDb) -> Result<(i64, Option<i64>, Option<String>)> {
    let row: Option<(i64, Option<i64>, Option<String>)> = db
        .conn()
        .query_row(
            "SELECT last_pushed_seq, last_sync_at, last_error FROM sync_peers WHERE peer_id = ?1",
            [WEBDAV_PEER_ID],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row.unwrap_or((0, None, None)))
}

fn record_webdav_success_and_excluded(
    db: &FaroDb,
    endpoint: &str,
    new_pushed_seq: i64,
    synced_at_ms: i64,
    excluded_ranges: &[(i64, i64)],
) -> Result<()> {
    let encoded_excluded = serde_json::to_string(excluded_ranges).map_err(|e| {
        FaroError::Sync(format!("failed to encode WebDAV excluded seqs: {e}"))
    })?;
    // Device-local tables: never emit sync_ops or advance HLC.
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?3, NULL)
             ON CONFLICT(key) DO UPDATE SET
                 value = excluded.value,
                 updated_at = excluded.updated_at,
                 deleted_at = NULL",
            params![WEBDAV_EXCLUDED_SEQS_META_KEY, encoded_excluded, synced_at_ms],
        )?;
        tx.execute(
            "INSERT INTO sync_peers
             (peer_id, peer_kind, endpoint, last_pulled_seq, last_pushed_seq, last_sync_at, last_error)
             VALUES (?1, 'webdav', ?2, 0, ?3, ?4, NULL)
             ON CONFLICT(peer_id) DO UPDATE SET
                 peer_kind = 'webdav',
                 endpoint = excluded.endpoint,
                 last_pushed_seq = MAX(sync_peers.last_pushed_seq, excluded.last_pushed_seq),
                 last_sync_at = excluded.last_sync_at,
                 last_error = NULL",
            params![WEBDAV_PEER_ID, endpoint, new_pushed_seq, synced_at_ms],
        )?;
        Ok(())
    })
}

fn record_webdav_error(db: &FaroDb, endpoint: &str, err_msg: &str) -> Result<()> {
    // Device-local table: never emits sync_ops or advances HLC, and never advances last_pushed_seq.
    db.conn().execute(
        "INSERT INTO sync_peers
         (peer_id, peer_kind, endpoint, last_pulled_seq, last_pushed_seq, last_sync_at, last_error)
         VALUES (?1, 'webdav', ?2, 0, 0, NULL, ?3)
         ON CONFLICT(peer_id) DO UPDATE SET
             peer_kind = 'webdav',
             endpoint = excluded.endpoint,
             last_error = excluded.last_error",
        params![WEBDAV_PEER_ID, endpoint, err_msg],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    use base64::engine::general_purpose::STANDARD as B64_STANDARD;
    use rusqlite::OptionalExtension;

    use crate::models::{CreateTaskInput, UpdateTaskInput};
    use crate::repo::TaskRepo;
    use crate::sync::crypto::{EncryptedEnvelope, VaultCrypto, VaultKey};

    #[derive(Clone)]
    struct StoredBlob {
        bytes: Vec<u8>,
        etag: String,
    }

    struct MockDavState {
        expected_auth: String,
        dirs: BTreeSet<String>,
        files: HashMap<String, StoredBlob>,
        etag_seq: u64,
        rate_limit_remaining: usize,
        conflict_hook: Option<Box<dyn Fn(&mut MockDavState) + Send>>,
    }

    impl MockDavState {
        fn next_etag(&mut self) -> String {
            self.etag_seq += 1;
            format!("\"etag-{}\"", self.etag_seq)
        }
    }

    struct MockWebDavServer {
        base_url: String,
        state: Arc<Mutex<MockDavState>>,
        stop: Arc<AtomicBool>,
        requests: Arc<AtomicUsize>,
        thread: Option<JoinHandle<()>>,
    }

    impl MockWebDavServer {
        fn start(base_prefix: &str, user: &str, pass: &str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let port = listener.local_addr().unwrap().port();
            let expected_auth = format!(
                "Basic {}",
                B64_STANDARD.encode(format!("{user}:{pass}").as_bytes())
            );
            let mut dirs = BTreeSet::new();
            dirs.insert("/".to_string());
            let clean_prefix = base_prefix.trim_end_matches('/');
            if !clean_prefix.is_empty() {
                dirs.insert(clean_prefix.to_string());
            }

            let state = Arc::new(Mutex::new(MockDavState {
                expected_auth,
                dirs,
                files: HashMap::new(),
                etag_seq: 0,
                rate_limit_remaining: 0,
                conflict_hook: None,
            }));
            let stop = Arc::new(AtomicBool::new(false));
            let requests = Arc::new(AtomicUsize::new(0));

            let s_state = Arc::clone(&state);
            let s_stop = Arc::clone(&stop);
            let s_requests = Arc::clone(&requests);
            let thread = thread::spawn(move || {
                while !s_stop.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            handle_mock_request(&mut stream, &s_state, &s_requests);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });

            Self {
                base_url: format!("http://127.0.0.1:{port}{clean_prefix}"),
                state,
                stop,
                requests,
                thread: Some(thread),
            }
        }
    }

    impl Drop for MockWebDavServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(h) = self.thread.take() {
                let _ = h.join();
            }
        }
    }

    fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let header_end = loop {
            let n = stream.read(&mut tmp).ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos;
            }
        };
        let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
        let mut body = buf[header_end + 4..].to_vec();
        let mut lines = head.split("\r\n");
        let req_line = lines.next()?;
        let mut parts = req_line.split_whitespace();
        let method = parts.next()?.to_string();
        let raw_target = parts.next()?.to_string();
        let mut headers = HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let content_len = headers
            .get("content-length")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        while body.len() < content_len {
            let n = stream.read(&mut tmp).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&tmp[..n]);
        }
        body.truncate(content_len);
        Some((method, raw_target, headers, body))
    }

    fn write_http_response(
        stream: &mut TcpStream,
        status: u16,
        reason: &str,
        extra_headers: &[(&str, &str)],
        body: &[u8],
    ) {
        let mut resp = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (k, v) in extra_headers {
            resp.push_str(&format!("{k}: {v}\r\n"));
        }
        resp.push_str("\r\n");
        let _ = stream.write_all(resp.as_bytes());
        if !body.is_empty() {
            let _ = stream.write_all(body);
        }
        let _ = stream.flush();
    }

    fn mock_norm_path(raw: &str) -> String {
        let path_only = raw.split('?').next().unwrap_or(raw);
        let decoded = simple_percent_decode(path_only);
        let trimmed = decoded.trim_end_matches('/');
        if trimmed.is_empty() {
            "/".to_string()
        } else {
            trimmed.to_string()
        }
    }

    fn simple_percent_decode(s: &str) -> String {
        let bytes = s.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).to_string()
    }

    fn hex_val(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }

    fn parent_path(p: &str) -> String {
        match p.rfind('/') {
            Some(0) | None => "/".to_string(),
            Some(idx) => p[..idx].to_string(),
        }
    }

    fn handle_mock_request(
        stream: &mut TcpStream,
        state: &Arc<Mutex<MockDavState>>,
        requests: &Arc<AtomicUsize>,
    ) {
        let Some((method, target, headers, body)) = read_http_request(stream) else {
            return;
        };
        requests.fetch_add(1, Ordering::Relaxed);
        let path = mock_norm_path(&target);
        let mut st = state.lock().unwrap();

        let auth = headers.get("authorization").map(String::as_str).unwrap_or("");
        if auth != st.expected_auth {
            write_http_response(stream, 401, "Unauthorized", &[], b"unauthorized");
            return;
        }

        if st.rate_limit_remaining > 0 {
            st.rate_limit_remaining -= 1;
            write_http_response(
                stream,
                429,
                "Too Many Requests",
                &[("Retry-After", "0")],
                b"slow down",
            );
            return;
        }

        match method.as_str() {
            "MKCOL" => {
                if st.dirs.contains(&path) {
                    write_http_response(stream, 405, "Method Not Allowed", &[], b"exists");
                } else if !st.dirs.contains(&parent_path(&path)) {
                    write_http_response(stream, 409, "Conflict", &[], b"missing parent");
                } else {
                    st.dirs.insert(path);
                    write_http_response(stream, 201, "Created", &[], b"");
                }
            }
            "PROPFIND" => {
                if !st.dirs.contains(&path) && !st.files.contains_key(&path) {
                    write_http_response(stream, 404, "Not Found", &[], b"");
                    return;
                }
                let mut xml = String::from(
                    r#"<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:">"#,
                );
                let self_href = if st.dirs.contains(&path) && path != "/" {
                    format!("{path}/")
                } else {
                    path.clone()
                };
                xml.push_str(&format!(
                    "<D:response><D:href>{self_href}</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
                ));
                if st.dirs.contains(&path) {
                    for dir in &st.dirs {
                        if *dir != path && parent_path(dir) == path {
                            xml.push_str(&format!(
                                "<D:response><D:href>{dir}/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
                            ));
                        }
                    }
                    for (fpath, blob) in &st.files {
                        if parent_path(fpath) == path {
                            xml.push_str(&format!(
                                "<D:response><D:href>{fpath}</D:href><D:propstat><D:prop><D:resourcetype/><D:getetag>{}</D:getetag></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
                                blob.etag
                            ));
                        }
                    }
                }
                xml.push_str("</D:multistatus>");
                write_http_response(
                    stream,
                    207,
                    "Multi-Status",
                    &[("Content-Type", "application/xml; charset=utf-8")],
                    xml.as_bytes(),
                );
            }
            "GET" => {
                if let Some(blob) = st.files.get(&path) {
                    let etag = blob.etag.clone();
                    let bytes = blob.bytes.clone();
                    write_http_response(stream, 200, "OK", &[("ETag", &etag)], &bytes);
                } else {
                    write_http_response(stream, 404, "Not Found", &[], b"");
                }
            }
            "PUT" => {
                if !st.dirs.contains(&parent_path(&path)) {
                    write_http_response(stream, 409, "Conflict", &[], b"missing parent");
                    return;
                }
                if path.ends_with("/manifest.faroenc") {
                    if let Some(hook) = st.conflict_hook.take() {
                        hook(&mut st);
                    }
                }
                if let Some(if_match) = headers.get("if-match") {
                    let current = st.files.get(&path).map(|b| b.etag.as_str());
                    if current != Some(if_match.as_str()) {
                        write_http_response(stream, 412, "Precondition Failed", &[], b"mismatch");
                        return;
                    }
                }
                let etag = st.next_etag();
                let is_new = !st.files.contains_key(&path);
                st.files.insert(
                    path,
                    StoredBlob {
                        bytes: body,
                        etag: etag.clone(),
                    },
                );
                if is_new {
                    write_http_response(stream, 201, "Created", &[("ETag", &etag)], b"");
                } else {
                    write_http_response(stream, 204, "No Content", &[("ETag", &etag)], b"");
                }
            }
            "DELETE" => {
                if st.files.remove(&path).is_some() || st.dirs.remove(&path) {
                    write_http_response(stream, 204, "No Content", &[], b"");
                } else {
                    write_http_response(stream, 404, "Not Found", &[], b"");
                }
            }
            _ => {
                write_http_response(stream, 405, "Method Not Allowed", &[], b"");
            }
        }
    }

    #[test]
    fn propfind_parser_handles_uppercase_lowercase_default_namespaces_and_percent_encoding() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:">
  <D:response>
    <D:href>/dav/Faro/sync/devices/</D:href>
    <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
  </D:response>
  <d:response xmlns:d="DAV:">
    <d:href>/dav/Faro/sync/devices/%E4%B8%AD%E6%96%87%20%E8%AE%BE%E5%A4%87/</d:href>
    <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype><d:getetag>"dir-1"</d:getetag></d:prop></d:propstat>
  </d:response>
  <dav:response xmlns:dav="DAV:">
    <dav:href>https://dav.jianguoyun.com/dav/Faro/sync/devices/chunk-0001.faroenc</dav:href>
    <dav:propstat><dav:prop><dav:resourcetype/><dav:getetag>"abc-123"</dav:getetag></dav:prop></dav:propstat>
  </dav:response>
  <response xmlns="DAV:">
    <href>/dav/Faro/sync/devices/default-ns%20file.faroenc</href>
    <propstat><prop><resourcetype/><getetag>W/"xyz"</getetag></prop></propstat>
  </response>
</D:multistatus>"#;

        let entries = parse_propfind_xml(xml, "/dav/Faro/sync/devices").unwrap();
        assert_eq!(entries.len(), 3);

        assert_eq!(entries[0].name, "中文 设备");
        assert_eq!(entries[0].path, "/dav/Faro/sync/devices/中文 设备");
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].etag.as_deref(), Some("\"dir-1\""));

        assert_eq!(entries[1].name, "chunk-0001.faroenc");
        assert_eq!(entries[1].path, "/dav/Faro/sync/devices/chunk-0001.faroenc");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].etag.as_deref(), Some("\"abc-123\""));

        assert_eq!(entries[2].name, "default-ns file.faroenc");
        assert_eq!(entries[2].path, "/dav/Faro/sync/devices/default-ns file.faroenc");
        assert!(!entries[2].is_dir);
        assert_eq!(entries[2].etag.as_deref(), Some("W/\"xyz\""));
    }

    #[test]
    fn webdav_two_devices_converge_concurrent_edits_with_zero_plaintext_on_server() {
        let server = MockWebDavServer::start("/dav", "alice@example.com", "app-secret-pw");
        let cfg = WebDavConfig {
            enabled: true,
            base_url: server.base_url.clone(),
            username: "alice@example.com".into(),
            password: "app-secret-pw".into(),
            remote_root: "/Faro/sync".into(),
            auto_sync_interval_sec: 300,
        };

        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();
        let vault_key = VaultKey::generate().unwrap();
        VaultCrypto::set_vault_key(&db_a, &vault_key).unwrap();
        VaultCrypto::set_vault_key(&db_b, &vault_key).unwrap();

        let task = TaskRepo::create(
            &db_a,
            CreateTaskInput {
                title: "Secret Tax Filing 2026".into(),
                notes_md: "initial confidential notes".into(),
                ..Default::default()
            },
        )
        .unwrap();

        // Initial push A -> pull B
        let sum_a1 = WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();
        assert!(sum_a1.uploaded_ops >= 1);
        let sum_b1 = WebDavSyncAdapter::sync_now(&db_b, &cfg).unwrap();
        assert_eq!(sum_b1.downloaded_chunks, 1);
        assert_eq!(
            TaskRepo::get(&db_b, &task.id).unwrap().title,
            "Secret Tax Filing 2026"
        );

        // Concurrent offline edits to different fields of the same task.
        TaskRepo::update(
            &db_a,
            &task.id,
            UpdateTaskInput {
                title: Some("Updated Tax Title A".into()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::update(
            &db_b,
            &task.id,
            UpdateTaskInput {
                notes_md: Some("Confidential Notes B".into()),
                ..Default::default()
            },
        )
        .unwrap();

        WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();
        WebDavSyncAdapter::sync_now(&db_b, &cfg).unwrap();
        WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();

        let a_final = TaskRepo::get(&db_a, &task.id).unwrap();
        let b_final = TaskRepo::get(&db_b, &task.id).unwrap();
        assert_eq!(a_final.title, "Updated Tax Title A");
        assert_eq!(a_final.notes_md, "Confidential Notes B");
        assert_eq!(b_final.title, "Updated Tax Title A");
        assert_eq!(b_final.notes_md, "Confidential Notes B");

        // Zero plaintext allowed anywhere in server blobs or paths!
        let st = server.state.lock().unwrap();
        assert!(!st.files.is_empty());
        let forbidden = [
            "Secret Tax Filing 2026",
            "initial confidential notes",
            "Updated Tax Title A",
            "Confidential Notes B",
            "Tax Filing",
            "Confidential",
        ];
        for (path, blob) in &st.files {
            let text = String::from_utf8_lossy(&blob.bytes);
            for needle in forbidden {
                assert!(
                    !path.contains(needle) && !text.contains(needle),
                    "plaintext leaked on WebDAV server in {path}: {needle}"
                );
            }
        }
        drop(st);

        // Check sync_peers row on device A
        let (peer_kind, last_sync_at, last_error): (String, Option<i64>, Option<String>) = db_a
            .conn()
            .query_row(
                "SELECT peer_kind, last_sync_at, last_error FROM sync_peers WHERE peer_id = 'webdav'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(peer_kind, "webdav");
        assert!(last_sync_at.is_some());
        assert!(last_error.is_none());

        // Idempotent resync uploads nothing and downloads nothing
        let sum_a_idle = WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();
        assert_eq!(sum_a_idle.uploaded_ops, 0);
        assert_eq!(sum_a_idle.downloaded_chunks, 0);
    }

    #[test]
    fn webdav_handles_412_manifest_conflict_and_429_rate_limit_backoff_cleanly() {
        let server = MockWebDavServer::start("/dav", "user", "pass");
        let cfg = WebDavConfig {
            enabled: true,
            base_url: server.base_url.clone(),
            username: "user".into(),
            password: "pass".into(),
            remote_root: "/Faro/sync".into(),
            auto_sync_interval_sec: 300,
        };

        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();
        let vault_key = VaultKey::generate().unwrap();
        VaultCrypto::set_vault_key(&db_a, &vault_key).unwrap();
        VaultCrypto::set_vault_key(&db_b, &vault_key).unwrap();

        // Seed initial manifest on server with empty device_chunks (ETag "etag-1").
        {
            let mut st = server.state.lock().unwrap();
            for dir in [
                "/dav/Faro",
                "/dav/Faro/sync",
                "/dav/Faro/sync/devices",
                &format!("/dav/Faro/sync/devices/{}", db_b.device_id()),
            ] {
                st.dirs.insert(dir.to_string());
            }
            let empty_manifest = serde_json::json!({
                "version": 1,
                "updated_at_ms": 1,
                "device_chunks": {}
            });
            let env = VaultCrypto::encrypt_json(&vault_key, WEBDAV_MANIFEST_AAD, &empty_manifest)
                .unwrap();
            let etag = st.next_etag();
            st.files.insert(
                "/dav/Faro/sync/manifest.faroenc".into(),
                StoredBlob {
                    bytes: serde_json::to_vec(&env).unwrap(),
                    etag,
                },
            );
        }

        // Prepare Device B's real chunk payload, injected during Device A's manifest PUT.
        let task_b = TaskRepo::create(
            &db_b,
            CreateTaskInput {
                title: "From Device B during conflict".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let (ops_b, _) =
            crate::sync::engine::SyncEngine::list_device_ops_since(&db_b, db_b.device_id(), 0, 100)
                .unwrap();
        let b_filename = format!("chunk-000000000001-000000000001-{}.faroenc", uuid::Uuid::now_v7());
        let b_chunk_payload = serde_json::json!({
            "version": 1,
            "device_id": db_b.device_id(),
            "from_seq": 1,
            "to_seq": ops_b.last().unwrap().seq,
            "created_at_ms": 2,
            "ops": ops_b,
        });
        let b_aad = format!("webdav:chunk:{}:{b_filename}", db_b.device_id());
        let b_env = VaultCrypto::encrypt_json(&vault_key, &b_aad, &b_chunk_payload).unwrap();
        let b_chunk_bytes = serde_json::to_vec(&b_env).unwrap();
        let b_dev_id = db_b.device_id().to_string();
        let b_fname_clone = b_filename.clone();
        let vk_clone = vault_key.clone();

        {
            let mut st = server.state.lock().unwrap();
            st.conflict_hook = Some(Box::new(move |st| {
                let b_path = format!("/dav/Faro/sync/devices/{b_dev_id}/{b_fname_clone}");
                let c_etag = st.next_etag();
                st.files.insert(
                    b_path,
                    StoredBlob {
                        bytes: b_chunk_bytes.clone(),
                        etag: c_etag,
                    },
                );
                let updated_manifest = serde_json::json!({
                    "version": 1,
                    "updated_at_ms": 2,
                    "device_chunks": {
                        b_dev_id.clone(): [b_fname_clone.clone()]
                    }
                });
                let env =
                    VaultCrypto::encrypt_json(&vk_clone, WEBDAV_MANIFEST_AAD, &updated_manifest)
                        .unwrap();
                let m_etag = st.next_etag();
                st.files.insert(
                    "/dav/Faro/sync/manifest.faroenc".into(),
                    StoredBlob {
                        bytes: serde_json::to_vec(&env).unwrap(),
                        etag: m_etag,
                    },
                );
            }));
        }

        // Device A creates a local task and syncs: first manifest PUT gets 412, retry merges both!
        TaskRepo::create(
            &db_a,
            CreateTaskInput {
                title: "From Device A".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let summary = WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();
        assert!(
            summary.manifest_retries >= 1,
            "expected manifest retry on 412, got {summary:?}"
        );

        // Final manifest on server MUST include BOTH devices' chunks!
        let st = server.state.lock().unwrap();
        let final_blob = st.files.get("/dav/Faro/sync/manifest.faroenc").unwrap();
        let final_env: EncryptedEnvelope = serde_json::from_slice(&final_blob.bytes).unwrap();
        let final_manifest: serde_json::Value =
            VaultCrypto::decrypt_json(&vault_key, WEBDAV_MANIFEST_AAD, &final_env).unwrap();
        let dev_chunks = final_manifest["device_chunks"].as_object().unwrap();
        assert!(
            dev_chunks.contains_key(db_a.device_id()),
            "missing device A chunk in merged manifest: {final_manifest}"
        );
        assert!(
            dev_chunks.contains_key(db_b.device_id()),
            "missing device B chunk in merged manifest: {final_manifest}"
        );
        assert!(dev_chunks[db_b.device_id()]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some(b_filename.as_str())));
        drop(st);

        // Subsequent sync pulls B's newly visible chunk cleanly.
        let sum2 = WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();
        assert_eq!(sum2.downloaded_chunks, 1);
        assert_eq!(
            TaskRepo::get(&db_a, &task_b.id).unwrap().title,
            "From Device B during conflict"
        );

        // Part B: Verify HttpWebDavTransport retries 429 Too Many Requests with Retry-After: 0.
        {
            let mut st = server.state.lock().unwrap();
            st.rate_limit_remaining = 2;
        }
        let reqs_before = server.requests.load(Ordering::Relaxed);
        let transport = HttpWebDavTransport::new(&cfg).unwrap();
        let got = transport.get("/Faro/sync/manifest.faroenc").unwrap();
        assert!(got.is_some());
        assert_eq!(server.requests.load(Ordering::Relaxed) - reqs_before, 3);
    }

    #[test]
    fn webdav_config_storage_never_emits_sync_ops_and_validates_url() {
        let db = FaroDb::open_in_memory().unwrap();
        let hlc_before = db.current_hlc();

        let default_cfg = WebDavConfigRepo::load(&db).unwrap();
        assert!(!default_cfg.enabled);
        assert_eq!(default_cfg.remote_root, "/Faro/sync");
        assert_eq!(default_cfg.auto_sync_interval_sec, 300);

        // Reject invalid URLs and traversal remote_root
        for bad in [
            WebDavConfig {
                enabled: true,
                base_url: "".into(),
                ..Default::default()
            },
            WebDavConfig {
                enabled: true,
                base_url: "ftp://example.com/dav".into(),
                ..Default::default()
            },
            WebDavConfig {
                enabled: false,
                base_url: "not a url".into(),
                ..Default::default()
            },
            WebDavConfig {
                enabled: true,
                base_url: "https://dav.jianguoyun.com/dav\r\nX-Bad: 1".into(),
                ..Default::default()
            },
            WebDavConfig {
                enabled: true,
                base_url: "https://alice:secret@dav.jianguoyun.com/dav".into(),
                ..Default::default()
            },
            WebDavConfig {
                enabled: true,
                base_url: "https://alice@dav.jianguoyun.com/dav".into(),
                ..Default::default()
            },
            WebDavConfig {
                enabled: true,
                base_url: "https://:secret@dav.jianguoyun.com/dav".into(),
                ..Default::default()
            },
            WebDavConfig {
                enabled: true,
                base_url: "https://dav.jianguoyun.com/dav".into(),
                remote_root: "/Faro/../secret".into(),
                ..Default::default()
            },
            WebDavConfig {
                enabled: true,
                base_url: "https://dav.jianguoyun.com/dav".into(),
                remote_root: "/Faro/bad\nroot".into(),
                ..Default::default()
            },
        ] {
            assert!(
                matches!(WebDavConfigRepo::save(&db, &bad), Err(FaroError::Validation(_))),
                "expected validation error for {bad:?}"
            );
        }

        // Valid save normalizes remote_root and clamps interval
        let cfg = WebDavConfig {
            enabled: true,
            base_url: "https://dav.jianguoyun.com/dav".into(),
            username: "me@example.com".into(),
            password: "super-secret-password".into(),
            remote_root: "Faro/custom/".into(),
            auto_sync_interval_sec: 5,
        };
        let debug_str = format!("{cfg:?}");
        assert!(
            !debug_str.contains("super-secret-password"),
            "Debug leaked password: {debug_str}"
        );

        let public = WebDavConfigRepo::save(&db, &cfg).unwrap();
        assert!(public.enabled);
        assert!(public.has_password);
        assert_eq!(public.remote_root, "/Faro/custom");
        assert_eq!(public.auto_sync_interval_sec, 30);

        let clamped_high = WebDavConfigRepo::save(
            &db,
            &WebDavConfig {
                auto_sync_interval_sec: 999_999,
                ..cfg.clone()
            },
        )
        .unwrap();
        assert_eq!(clamped_high.auto_sync_interval_sec, 86_400);

        let loaded = WebDavConfigRepo::load(&db).unwrap();
        assert_eq!(loaded.password, "super-secret-password");
        assert_eq!(loaded.remote_root, "/Faro/custom");

        // Zero sync_ops, zero field clocks, unchanged HLC
        assert_eq!(db.current_hlc(), hlc_before);
        let ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        let clocks: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_field_clocks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops, 0);
        assert_eq!(clocks, 0);

        // test_connection rejects empty URL/credentials
        assert!(matches!(
            WebDavSyncAdapter::test_connection(&WebDavConfig::default()),
            Err(FaroError::Validation(_))
        ));
        assert!(matches!(
            WebDavSyncAdapter::test_connection(&WebDavConfig {
                enabled: true,
                base_url: "https://dav.jianguoyun.com/dav".into(),
                username: "".into(),
                password: "".into(),
                ..Default::default()
            }),
            Err(FaroError::Validation(_))
        ));
    }

    #[test]
    fn webdav_rejects_wrong_vault_key_without_marking_chunk_ingested() {
        let server = MockWebDavServer::start("/dav", "user", "pass");
        let cfg = WebDavConfig {
            enabled: true,
            base_url: server.base_url.clone(),
            username: "user".into(),
            password: "pass".into(),
            remote_root: "/Faro/sync".into(),
            auto_sync_interval_sec: 300,
        };

        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();
        let key_a = VaultKey::generate().unwrap();
        let wrong_key = VaultKey::generate().unwrap();
        VaultCrypto::set_vault_key(&db_a, &key_a).unwrap();
        VaultCrypto::set_vault_key(&db_b, &wrong_key).unwrap();

        let task = TaskRepo::create(
            &db_a,
            CreateTaskInput {
                title: "Encrypted Task A".into(),
                ..Default::default()
            },
        )
        .unwrap();
        WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();

        // Case 1: manifest decrypt fails with wrong key
        let err = WebDavSyncAdapter::sync_now(&db_b, &cfg).unwrap_err();
        let msg = err.to_string().to_lowercase();
        assert!(
            msg.contains("decrypt") && msg.contains("vault key"),
            "expected clear decrypt error, got: {err}"
        );
        let ingested_after_manifest_fail: Option<String> = db_b
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [WEBDAV_INGESTED_CHUNKS_META_KEY],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert!(ingested_after_manifest_fail.is_none());

        // Case 2: remove manifest so chunk discovery runs directly — chunk decrypt still fails
        // without marking the chunk ingested!
        {
            let mut st = server.state.lock().unwrap();
            st.files.remove("/dav/Faro/sync/manifest.faroenc");
        }
        let err2 = WebDavSyncAdapter::sync_now(&db_b, &cfg).unwrap_err();
        assert!(
            err2.to_string().to_lowercase().contains("decrypt"),
            "expected clear chunk decrypt error, got: {err2}"
        );
        let ingested_after_chunk_fail: Option<String> = db_b
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [WEBDAV_INGESTED_CHUNKS_META_KEY],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert!(ingested_after_chunk_fail.is_none());

        let last_err: Option<String> = db_b
            .conn()
            .query_row(
                "SELECT last_error FROM sync_peers WHERE peer_id = 'webdav'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(last_err.is_some());

        // Fix recovery code / vault key on Device B -> re-sync succeeds cleanly!
        VaultCrypto::set_vault_key(&db_b, &key_a).unwrap();
        let sum = WebDavSyncAdapter::sync_now(&db_b, &cfg).unwrap();
        assert_eq!(sum.downloaded_chunks, 1);
        assert_eq!(
            TaskRepo::get(&db_b, &task.id).unwrap().title,
            "Encrypted Task A"
        );
        let cleared_err: Option<String> = db_b
            .conn()
            .query_row(
                "SELECT last_error FROM sync_peers WHERE peer_id = 'webdav'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(cleared_err.is_none());
    }

    #[test]
    fn webdav_transient_manifest_failure_after_chunk_put_avoids_duplicate_reupload() {
        enum ManifestFault {
            PutSync500,
            PutUnauthorized,
        }

        struct FaultyManifestTransport {
            inner: HttpWebDavTransport,
            fault: ManifestFault,
            triggered: AtomicBool,
        }

        impl WebDavTransport for FaultyManifestTransport {
            fn mkcol(&self, rel_path: &str) -> Result<()> {
                self.inner.mkcol(rel_path)
            }

            fn propfind_children(&self, rel_path: &str) -> Result<Vec<WebDavEntry>> {
                self.inner.propfind_children(rel_path)
            }

            fn get(&self, rel_path: &str) -> Result<Option<WebDavGetResult>> {
                self.inner.get(rel_path)
            }

            fn put(
                &self,
                rel_path: &str,
                bytes: &[u8],
                if_match: Option<&str>,
            ) -> Result<WebDavPutOutcome> {
                if rel_path.ends_with("/manifest.faroenc") {
                    self.triggered.store(true, Ordering::Release);
                    return match self.fault {
                        ManifestFault::PutSync500 => Err(FaroError::Sync(
                            "WebDAV PUT /Faro/sync/manifest.faroenc failed (HTTP 500)".into(),
                        )),
                        ManifestFault::PutUnauthorized => Err(FaroError::Unauthorized(
                            "WebDAV PUT /Faro/sync/manifest.faroenc rejected (HTTP 401)".into(),
                        )),
                    };
                }
                self.inner.put(rel_path, bytes, if_match)
            }

            fn delete(&self, rel_path: &str) -> Result<()> {
                self.inner.delete(rel_path)
            }
        }

        let server = MockWebDavServer::start("/dav", "user", "pass");
        let cfg = WebDavConfig {
            enabled: true,
            base_url: server.base_url.clone(),
            username: "user".into(),
            password: "pass".into(),
            remote_root: "/Faro/sync".into(),
            auto_sync_interval_sec: 300,
        };

        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();
        let vault_key = VaultKey::generate().unwrap();
        VaultCrypto::set_vault_key(&db_a, &vault_key).unwrap();
        VaultCrypto::set_vault_key(&db_b, &vault_key).unwrap();

        let task_a = TaskRepo::create(
            &db_a,
            CreateTaskInput {
                title: "Persisted despite manifest 500".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let faulty = FaultyManifestTransport {
            inner: HttpWebDavTransport::new(&cfg).unwrap(),
            fault: ManifestFault::PutSync500,
            triggered: AtomicBool::new(false),
        };
        let sum1 = WebDavSyncAdapter::sync_with_transport(
            &db_a,
            &cfg.remote_root,
            &cfg.base_url,
            &faulty,
        )
        .unwrap();
        assert!(faulty.triggered.load(Ordering::Acquire));
        assert!(sum1.uploaded_ops >= 1);

        // Exactly one chunk file exists for Device A and last_pushed_seq advanced.
        let chunk_count_after_first = {
            let st = server.state.lock().unwrap();
            let prefix = format!("/dav/Faro/sync/devices/{}/", db_a.device_id());
            st.files.keys().filter(|k| k.starts_with(&prefix)).count()
        };
        assert_eq!(chunk_count_after_first, 1);

        let pushed_seq: i64 = db_a
            .conn()
            .query_row(
                "SELECT last_pushed_seq FROM sync_peers WHERE peer_id = 'webdav'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(pushed_seq > 0);

        // Second sync must NOT re-upload a duplicate chunk.
        let sum2 = WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();
        assert_eq!(sum2.uploaded_ops, 0);
        let chunk_count_after_second = {
            let st = server.state.lock().unwrap();
            let prefix = format!("/dav/Faro/sync/devices/{}/", db_a.device_id());
            st.files.keys().filter(|k| k.starts_with(&prefix)).count()
        };
        assert_eq!(chunk_count_after_second, 1);

        // Device B still discovers and applies Device A's chunk via PROPFIND.
        let sum_b = WebDavSyncAdapter::sync_now(&db_b, &cfg).unwrap();
        assert_eq!(sum_b.downloaded_chunks, 1);
        assert_eq!(
            TaskRepo::get(&db_b, &task_a.id).unwrap().title,
            "Persisted despite manifest 500"
        );

        // Hard auth errors during manifest PUT must still propagate.
        TaskRepo::create(
            &db_a,
            CreateTaskInput {
                title: "Auth error propagates".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let unauth = FaultyManifestTransport {
            inner: HttpWebDavTransport::new(&cfg).unwrap(),
            fault: ManifestFault::PutUnauthorized,
            triggered: AtomicBool::new(false),
        };
        let err = WebDavSyncAdapter::sync_with_transport(
            &db_a,
            &cfg.remote_root,
            &cfg.base_url,
            &unauth,
        )
        .unwrap_err();
        assert!(matches!(err, FaroError::Unauthorized(_)), "got {err:?}");
    }

    #[test]
    fn webdav_global_topological_apply_restores_cross_device_fks_when_device_b_sorts_before_a() {
        use crate::models::{CreateListInput, ReminderMode, TaskReminderInput};
        use crate::recurrence::{RecurrenceEngine, RecurrenceRule};
        use crate::repo::{
            CreateHabitInput, FocusMode, FocusRepo, HabitFrequency, HabitRepo, HabitSection,
            ListRepo, DEFAULT_MIN_PERSIST_SEC,
        };

        let server = MockWebDavServer::start("/dav", "user", "pass");
        let cfg = WebDavConfig {
            enabled: true,
            base_url: server.base_url.clone(),
            username: "user".into(),
            password: "pass".into(),
            remote_root: "/Faro/sync".into(),
            auto_sync_interval_sec: 300,
        };

        // Guarantee lexicographic ordering device_id_B < device_id_A so B's chunks appear first in BTreeMap!
        let d1 = FaroDb::open_in_memory().unwrap();
        let d2 = FaroDb::open_in_memory().unwrap();
        let (db_b, db_a) = if d1.device_id() < d2.device_id() {
            (d1, d2)
        } else {
            (d2, d1)
        };
        assert!(
            db_b.device_id() < db_a.device_id(),
            "test requires device_id_B < device_id_A"
        );

        let vault_key = VaultKey::generate().unwrap();
        let recovery_code = vault_key.to_recovery_code();
        VaultCrypto::set_vault_key(&db_a, &vault_key).unwrap();
        VaultCrypto::set_vault_key(&db_b, &vault_key).unwrap();

        // Device A creates list, recurring parent task, and habit -> pushes to WebDAV.
        let list_a = ListRepo::create_list(
            &db_a,
            CreateListInput {
                name: "Project Alpha".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let parent_a = TaskRepo::create(
            &db_a,
            CreateTaskInput {
                title: "Parent Recurring Task".into(),
                list_id: Some(list_a.id.clone()),
                start_date: Some("2026-12-25".into()),
                recurrence_rule_json: Some(
                    RecurrenceRule::Daily { interval: 1 }.to_json().unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let habit_a = HabitRepo::create(
            &db_a,
            CreateHabitInput {
                name: "Morning Run".into(),
                section: HabitSection::Morning,
                frequency: HabitFrequency::Daily,
                target_count: 1,
                color: Some("#10b981".into()),
                icon: None,
                reminder_time: None,
                sort_order: 0,
            },
        )
        .unwrap();
        let sum_a = WebDavSyncAdapter::sync_now(&db_a, &cfg).unwrap();
        assert!(sum_a.uploaded_ops >= 3);

        // Device B pulls A, then creates subtask, reminder, occurrence, tag link, habit_log, and focus_session referencing A!
        WebDavSyncAdapter::sync_now(&db_b, &cfg).unwrap();

        let subtask_b = TaskRepo::create(
            &db_b,
            CreateTaskInput {
                title: "Subtask From B".into(),
                parent_task_id: Some(parent_a.id.clone()),
                list_id: Some(list_a.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::update(
            &db_b,
            &parent_a.id,
            UpdateTaskInput {
                tags: Some(vec!["cross-dev".into()]),
                reminders: Some(vec![TaskReminderInput {
                    offset_minutes: Some(-15),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }]),
                ..Default::default()
            },
        )
        .unwrap();
        RecurrenceEngine::complete_occurrence(&db_b, &parent_a.id, "2026-12-25", 1_700_000_100_000)
            .unwrap();
        HabitRepo::checkin(&db_b, &habit_a.id, "2026-12-25", 1).unwrap();
        let focus_b = FocusRepo::start(
            &db_b,
            Some(parent_a.id.as_str()),
            "Deep work on parent",
            FocusMode::Countdown,
            1_700_000_000_000,
        )
        .unwrap();
        FocusRepo::finish(
            &db_b,
            &focus_b.id,
            1_700_001_500_000,
            DEFAULT_MIN_PERSIST_SEC,
            Some("done"),
        )
        .unwrap();

        let sum_b = WebDavSyncAdapter::sync_now(&db_b, &cfg).unwrap();
        assert!(sum_b.uploaded_ops >= 6);
        let expected_total_ops = sum_a.uploaded_ops + sum_b.uploaded_ops;

        // Fresh Device C imports recovery code and runs WebDAV sync ONCE.
        let db_c = FaroDb::open_in_memory().unwrap();
        let imported_key = VaultKey::from_recovery_code(&recovery_code).unwrap();
        VaultCrypto::set_vault_key(&db_c, &imported_key).unwrap();

        let sum_c = WebDavSyncAdapter::sync_now(&db_c, &cfg).unwrap();
        assert_eq!(sum_c.downloaded_chunks, 2);
        assert_eq!(
            sum_c.applied_ops, expected_total_ops,
            "every single op from both A and B must apply with zero rejections"
        );
        assert_eq!(sum_c.skipped_duplicates, 0);

        // Verify ALL cross-device FKs and child records on Device C!
        let parent_c = TaskRepo::get(&db_c, &parent_a.id).unwrap();
        assert_eq!(parent_c.list_id.as_deref(), Some(list_a.id.as_str()));
        assert_eq!(parent_c.tags, vec!["cross-dev".to_string()]);
        assert_eq!(parent_c.reminders.len(), 1);
        assert_eq!(parent_c.reminders[0].offset_minutes, Some(-15));

        let subtask_c = TaskRepo::get(&db_c, &subtask_b.id).unwrap();
        assert_eq!(
            subtask_c.parent_task_id.as_deref(),
            Some(parent_a.id.as_str()),
            "subtask parent_task_id must NOT be nulled"
        );
        assert_eq!(
            subtask_c.root_task_id.as_deref(),
            Some(parent_a.id.as_str()),
            "subtask root_task_id must NOT be nulled"
        );
        assert_eq!(subtask_c.depth, 1);
        assert_eq!(subtask_c.list_id.as_deref(), Some(list_a.id.as_str()));

        let occ_status: String = db_c
            .conn()
            .query_row(
                "SELECT status FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = '2026-12-25'",
                [parent_a.id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(occ_status, "done");

        let habit_log_count: i64 = db_c
            .conn()
            .query_row(
                "SELECT count FROM habit_logs WHERE habit_id = ?1 AND log_date = '2026-12-25'",
                [habit_a.id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(habit_log_count, 1);

        let focus_task_id: Option<String> = db_c
            .conn()
            .query_row(
                "SELECT task_id FROM focus_sessions WHERE id = ?1",
                [focus_b.id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(focus_task_id.as_deref(), Some(parent_a.id.as_str()));
    }

    #[test]
    fn hybrid_lan_and_webdav_relays_ops_both_ways_without_reupload_loops() {
        use crate::sync::lan_client::LanSyncClient;
        use crate::sync::lan_server::{LanSyncServer, LanSyncServerConfig};

        let dav_server = MockWebDavServer::start("/dav", "user", "pass");
        let dav_cfg = WebDavConfig {
            enabled: true,
            base_url: dav_server.base_url.clone(),
            username: "user".into(),
            password: "pass".into(),
            remote_root: "/Faro/sync".into(),
            auto_sync_interval_sec: 300,
        };

        let win_host = Arc::new(FaroDb::open_in_memory().unwrap());
        let phone = FaroDb::open_in_memory().unwrap();
        let tablet = FaroDb::open_in_memory().unwrap();

        let mut lan_server = LanSyncServer::start(
            Arc::clone(&win_host),
            LanSyncServerConfig {
                bind_addr: "127.0.0.1:0".into(),
                host_name: "Windows Host".into(),
                enable_mdns: false,
            },
            Arc::new(|| {}),
        )
        .unwrap();
        let lan_addr = format!("127.0.0.1:{}", lan_server.port());

        // Pair Phone with Windows Host over LAN (Phone receives Host's vault key).
        let session = lan_server.start_pairing().unwrap();
        let paired = LanSyncClient::pair_with_host(
            &phone,
            &lan_addr,
            &session.code_6,
            None,
            "Phone",
            "android",
        )
        .unwrap();

        // Tablet imports the same vault key via recovery code (WebDAV-only device).
        let vault_key = VaultCrypto::ensure_vault_key(&win_host).unwrap();
        VaultCrypto::set_vault_key(&tablet, &vault_key).unwrap();

        // Direction 1: Phone -> LAN -> Windows -> WebDAV -> Tablet.
        let t_phone = TaskRepo::create(&phone, CreateTaskInput::title("Task From Phone")).unwrap();
        let lan_s1 = LanSyncClient::sync_once(&phone, &lan_addr, &paired.device_token).unwrap();
        assert_eq!(lan_s1.pushed_ops, 1);
        assert_eq!(
            TaskRepo::get(&win_host, &t_phone.id).unwrap().title,
            "Task From Phone"
        );

        let dav_win1 = WebDavSyncAdapter::sync_now(&win_host, &dav_cfg).unwrap();
        assert_eq!(
            dav_win1.uploaded_ops, 1,
            "Windows must relay Phone's LAN-originated op to WebDAV"
        );

        let dav_tab1 = WebDavSyncAdapter::sync_now(&tablet, &dav_cfg).unwrap();
        assert_eq!(dav_tab1.downloaded_chunks, 1);
        assert_eq!(dav_tab1.applied_ops, 1);
        assert_eq!(
            TaskRepo::get(&tablet, &t_phone.id).unwrap().title,
            "Task From Phone"
        );

        // Re-syncing Windows and Tablet MUST upload 0 duplicate ops (no re-upload loop!).
        let dav_win_idle = WebDavSyncAdapter::sync_now(&win_host, &dav_cfg).unwrap();
        assert_eq!(dav_win_idle.uploaded_ops, 0);
        assert_eq!(dav_win_idle.downloaded_chunks, 0);
        let dav_tab_idle = WebDavSyncAdapter::sync_now(&tablet, &dav_cfg).unwrap();
        assert_eq!(dav_tab_idle.uploaded_ops, 0);
        assert_eq!(dav_tab_idle.downloaded_chunks, 0);

        // Direction 2: Tablet -> WebDAV -> Phone -> LAN -> Windows (no echo loop!).
        let t_tablet =
            TaskRepo::create(&tablet, CreateTaskInput::title("Task From Tablet")).unwrap();
        let dav_tab2 = WebDavSyncAdapter::sync_now(&tablet, &dav_cfg).unwrap();
        assert_eq!(dav_tab2.uploaded_ops, 1);

        let dav_phone = WebDavSyncAdapter::sync_now(&phone, &dav_cfg).unwrap();
        assert!(dav_phone.applied_ops >= 1);
        assert_eq!(
            TaskRepo::get(&phone, &t_tablet.id).unwrap().title,
            "Task From Tablet"
        );

        let lan_s2 = LanSyncClient::sync_once(&phone, &lan_addr, &paired.device_token).unwrap();
        assert_eq!(
            lan_s2.pushed_ops, 1,
            "Phone must relay Tablet's WebDAV-originated op to Windows Host over LAN"
        );
        assert_eq!(
            TaskRepo::get(&win_host, &t_tablet.id).unwrap().title,
            "Task From Tablet"
        );

        // Subsequent LAN sync from Phone pushes 0 duplicate ops.
        let lan_idle = LanSyncClient::sync_once(&phone, &lan_addr, &paired.device_token).unwrap();
        assert_eq!(lan_idle.pushed_ops, 0);
        assert_eq!(lan_idle.applied_ops, 0);

        lan_server.shutdown();
    }
}
