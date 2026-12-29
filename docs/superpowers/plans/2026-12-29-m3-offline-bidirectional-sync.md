# M3 Offline-First Bidirectional Sync Engine Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver M3 offline-first bidirectional sync across `dida-core`, `dida-cli`, and the Windows Tauri desktop app: deterministic Field-Level LWW OpLog merge with HLC and tombstones, 256-bit `vault_key` + recovery code + ChaCha20-Poly1305 AEAD end-to-end encryption, same-Wi-Fi star-topology LAN sync server/client (HTTP + WebSocket live push + mDNS `_didalike._tcp.local.` + QR/6-digit single-use pairing + device revocation), optional standard WebDAV (Jianguoyun-compatible) encrypted sync adapter, CLI `dida sync` commands, and Settings Hub "同步" tab.

**Architecture:** Extend `dida-core` with additive SQLite migration `0003` (`sync_field_clocks`, `sync_paired_devices`, `sync_peers`, `sync_tag_aliases`) and a `sync` module tree (`crypto`, `engine`, `pairing`, `mdns`, `lan_server`, `lan_client`, `webdav`). Use local SQLite `sync_ops.rowid` as the host pull cursor so offline late-arriving ops in a 1-Host + N-Client star topology are never skipped by HLC watermarks, while Field-Level LWW resolves concurrent edits via `(hlc_ts, device_id)`. Wire `LanSyncServer` (with live WebSocket broadcast on GUI/CLI mutations) and optional periodic WebDAV sync into `apps/app/src-tauri`, expose `dida sync` in `dida-cli`, and add a "同步" tab in `SettingsAppearanceModal.tsx`.

**Tech Stack:** Rust (`dida-core`, `dida-cli`, `dida-app`), SQLite WAL (`rusqlite`), `chacha20poly1305`, `sha2`, `base64`, `getrandom`, `tungstenite` (pure-Rust WebSocket without TLS; AEAD inside payload), `mdns-sd` (pure-Rust mDNS), `qrcode` (pure-Rust SVG + Unicode QR), `ureq` (`native-tls` on Windows for zero OpenSSL/MSVC build issues), `quick-xml`, React 19, TypeScript, Tailwind CSS v4, Vitest + Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-25-didalike-design.md` (Sections 7, 8, 9.3, 11, 12).

## Global Constraints

- **Toolchain & offline parity:** Build on Windows `stable-x86_64-pc-windows-gnu` (prepend `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"`); zero VPN, zero Google Calendar, zero Google FCM, zero OpenSSL/MSVC-only C dependencies anywhere.
- **SQLite & Sync invariants:** All synced domain mutations run inside `DidaDb::with_immediate_tx`, allocate monotonic `hlc` inside the transaction AFTER validation/no-op checks, record `sync_ops`, and update `sync_field_clocks`. Device-local metadata (`device_id`, `schema_version`, `local_appearance_config`, `reminder_fires`, `sync_vault_key`, `sync_webdav_config`, `sync_paired_devices`, `sync_peers`, `sync_tag_aliases`) MUST NEVER record `sync_ops` or advance HLC, and incoming remote `app_meta` ops MUST ONLY permit `entity_id == "theme_config"`.
- **End-to-end encryption & auth:** All LAN sync exchanges/pushes and all WebDAV uploaded blobs MUST be authenticated and encrypted with 256-bit `vault_key` using `ChaCha20-Poly1305` AEAD with fresh random 96-bit nonces and domain-separated AAD; zero plaintext user data may cross LAN sync endpoints or WebDAV storage.
- **Star-topology & arrival-sequence cursors:** Host pull cursors use strictly increasing local arrival sequence (`sync_ops.rowid`), NEVER `hlc_ts`, so late-arriving offline ops from Phone A are always relayed to Tablet B.
- **Zero-panic background services:** mDNS advertisement, LAN TCP listener, and background WebDAV sync MUST handle port/firewall/network failures gracefully (log warning or fallback port) and respect `DIDA_DISABLE_BACKGROUND_DAEMONS=1` / `DIDA_DISABLE_MDNS=1` in tests; all threads MUST terminate cleanly on `RunEvent::Exit` / `Drop`.
- **Appearance & M1/M2 compatibility:** Keep `"appearance"` as the default tab of `SettingsAppearanceModal.tsx`, keep all M1/M2 commands, tests, and standalone `custom-protocol` asset embedding (`index.html` + `widget.html`) passing with zero regressions.

## Review Focus

1. **Field-Level LWW concurrent edits, deterministic tie-breaking & tombstone non-resurrection:** Device A marks a task `done` while Device B concurrently edits `notes_md` -> both converge to `done` + new `notes_md`; equal `hlc_ts` tie on same field resolves deterministically by `device_id`; Device A soft-deletes while Device B concurrently edits `title` -> task stays deleted (`deleted_at IS NOT NULL`) and is never resurrected -> pinned in Task 1 tests.
2. **Star-topology late-arriving offline op (1 Host + 2 Clients):** Phone A goes offline and edits at `hlc = T1`; Windows edits at `hlc = T2 > T1`; Tablet B syncs past `T2`; Phone A reconnects and pushes `T1` -> Tablet B MUST receive Phone A's `T1` op on next pull/push via `sync_ops.rowid` cursor -> pinned in Task 2 tests.
3. **Offline duplicate active tag name collision (`idx_tags_name_active`) & out-of-order FK batch safety:** Device A and Device B independently create active tag `#工作` with different UUIDs and attach tasks to it; syncing MUST converge both devices to the deterministic canonical tag UUID without hitting `UNIQUE constraint failed: tags.name`, preserving tags on both tasks; out-of-order batch containing child tasks/lists/tags commits cleanly -> pinned in Task 1 tests.
4. **Security boundaries (AEAD tamper rejection, device revocation kick, pairing brute-force lockout, remote `app_meta` whitelist):** 1-byte ciphertext/AAD tamper fails decryption; revoking a paired device immediately rejects HTTP (401) and closes its live WebSocket; 5 invalid pairing code attempts lock out the pairing session; remote `app_meta` ops for `device_id`/`local_appearance_config`/`sync_vault_key` are rejected -> pinned in Task 1 & Task 2 tests.
5. **WebDAV Jianguoyun quirks & zero plaintext leakage:** `PROPFIND` XML with `D:`/`d:`/default namespaces and percent-encoded paths parses cleanly; concurrent 2-device WebDAV sync encountering `412 Precondition Failed` on manifest retries and merges without losing either device's ops; `429 Too Many Requests` backs off cleanly; zero plaintext titles/notes appear in uploaded WebDAV bytes -> pinned in Task 3 tests.

---

### Task 1: Migration `0003`, Vault Crypto (`ChaCha20-Poly1305`) & Field-Level LWW OpLog Merge Engine (`dida-core`)

**Files:**
- Modify: `crates/dida-core/Cargo.toml` (add `chacha20poly1305 = "0.10"`, `sha2 = "0.10"`, `base64 = "0.23"`, `getrandom = "0.4"`)
- Create: `crates/dida-core/src/migrations/0003_m3_sync_engine.sql`
- Create: `crates/dida-core/src/sync/mod.rs`
- Create: `crates/dida-core/src/sync/crypto.rs`
- Create: `crates/dida-core/src/sync/engine.rs`
- Modify: `crates/dida-core/src/db.rs` (bump `SCHEMA_VERSION` to `3`, run `0003` + backfill `sync_field_clocks` from existing `sync_ops`, maintain `sync_field_clocks` inside `record_sync_op`, add `observe_hlc`)
- Modify: `crates/dida-core/src/error.rs` (add `Sync(String)` and `Unauthorized(String)` variants)
- Modify: `crates/dida-core/src/ipc_protocol.rs` (handle new `DidaError` variants in `IpcExecOutcome::from_error`)
- Modify: `crates/dida-core/src/lib.rs` (export `sync` module & key public types)

**Interfaces:**
- Consumes: `DidaDb`, `DidaError`, `Result`, existing SQLite tables (`list_folders`, `lists`, `tasks`, `tags`, `task_tags`, `task_reminders`, `task_occurrences`, `habits`, `habit_logs`, `focus_sessions`, `app_meta`, `sync_ops`), `THEME_CONFIG_META_KEY`.
- Produces:
  - `DidaDb::observe_hlc(&self, remote_hlc: i64)`
  - `VaultKey` (32-byte key with `generate()`, `from_bytes([u8; 32])`, `as_bytes() -> &[u8; 32]`, `fingerprint() -> String`, `to_recovery_code() -> String`, `from_recovery_code(code: &str) -> Result<VaultKey>`)
  - `EncryptedEnvelope { pub version: u8, pub nonce_b64: String, pub ciphertext_b64: String, pub aad: String }`
  - `VaultCrypto::ensure_vault_key(db: &DidaDb) -> Result<VaultKey>`
  - `VaultCrypto::set_vault_key(db: &DidaDb, key: &VaultKey) -> Result<()>`
  - `VaultCrypto::encrypt_bytes(key: &VaultKey, aad: &str, plaintext: &[u8]) -> Result<EncryptedEnvelope>`
  - `VaultCrypto::decrypt_bytes(key: &VaultKey, expected_aad: &str, env: &EncryptedEnvelope) -> Result<Vec<u8>>`
  - `VaultCrypto::encrypt_json<T: Serialize>(key: &VaultKey, aad: &str, value: &T) -> Result<EncryptedEnvelope>`
  - `VaultCrypto::decrypt_json<T: DeserializeOwned>(key: &VaultKey, expected_aad: &str, env: &EncryptedEnvelope) -> Result<T>`
  - `hash_token_sha256(token: &str) -> String`, `constant_time_eq(a: &[u8], b: &[u8]) -> bool`, `generate_random_hex(bytes: usize) -> Result<String>`
  - `SyncOpRecord { pub seq: i64, pub op_id: String, pub device_id: String, pub entity_type: String, pub entity_id: String, pub patch_json: String, pub hlc_ts: i64 }`
  - `SyncApplyReport { pub applied: usize, pub skipped_duplicates: usize, pub ignored_stale_fields: usize, pub rejected_ops: usize, pub max_hlc_seen: i64, pub affected_entities: usize }`
  - `SyncEngine::list_ops_since(db: &DidaDb, since_seq: i64, limit: usize) -> Result<(Vec<SyncOpRecord>, i64)>`
  - `SyncEngine::latest_seq(db: &DidaDb) -> Result<i64>`
  - `SyncEngine::apply_remote_ops(db: &DidaDb, ops: &[SyncOpRecord]) -> Result<SyncApplyReport>`

- [ ] **Step 1: Add crypto dependencies and write migration `0003_m3_sync_engine.sql`**

Create `0003_m3_sync_engine.sql` with:
- `sync_field_clocks (entity_type TEXT NOT NULL, entity_id TEXT NOT NULL, field_name TEXT NOT NULL, hlc_ts INTEGER NOT NULL, device_id TEXT NOT NULL, PRIMARY KEY (entity_type, entity_id, field_name))`
- `sync_paired_devices (device_id TEXT PRIMARY KEY, device_name TEXT NOT NULL, platform TEXT NOT NULL, token_hash TEXT NOT NULL, paired_at INTEGER NOT NULL, last_seen_at INTEGER, last_sync_seq INTEGER NOT NULL DEFAULT 0, revoked_at INTEGER)`
- `sync_peers (peer_id TEXT PRIMARY KEY, peer_kind TEXT NOT NULL CHECK (peer_kind IN ('lan_host', 'webdav')), endpoint TEXT NOT NULL, last_pulled_seq INTEGER NOT NULL DEFAULT 0, last_pushed_seq INTEGER NOT NULL DEFAULT 0, last_sync_at INTEGER, last_error TEXT)`
- `sync_tag_aliases (remote_tag_id TEXT PRIMARY KEY, canonical_tag_id TEXT NOT NULL)`
- `CREATE INDEX IF NOT EXISTS idx_sync_ops_device_hlc ON sync_ops(device_id, hlc_ts);`

Wire migration `0003` into `db.rs` (`SCHEMA_VERSION = 3`) with idempotent upgrade from v2 -> v3 that backfills `sync_field_clocks` from any pre-existing `sync_ops` rows in `(hlc_ts ASC, device_id ASC, op_id ASC)` order, and update `DidaDb::record_sync_op` to upsert `sync_field_clocks` for each top-level key in `patch_json` when `(hlc_ts, device_id)` is strictly greater. Add `DidaDb::observe_hlc(&self, remote_hlc: i64)`.

- [ ] **Step 2: Write failing unit tests covering crypto, recovery codes, Field-Level LWW, tie-breaking, tombstones, tag collision, FK ordering, and `app_meta` whitelist**

Pin Review Focus #1, #3, #4:
- `upgrades_v2_database_to_v3_and_backfills_field_clocks_idempotently` (in `db.rs`)
- `vault_key_recovery_code_roundtrips_and_rejects_typos` (`crypto.rs`)
- `aead_roundtrip_and_rejects_tampered_ciphertext_wrong_key_or_wrong_aad` (Review Focus #4, `crypto.rs`)
- `vault_key_storage_never_emits_sync_ops_or_advances_hlc` (`crypto.rs`)
- `field_level_lww_merges_concurrent_status_and_notes_without_overwrite` (Review Focus #1, `engine.rs`)
- `field_level_lww_breaks_equal_hlc_ties_deterministically_by_device_id` (Review Focus #1, `engine.rs`)
- `tombstone_delete_prevents_resurrection_on_concurrent_edit_and_allows_newer_restore` (Review Focus #1, `engine.rs`)
- `concurrent_same_name_tags_converge_to_canonical_uuid_without_unique_error` (Review Focus #3, `engine.rs`)
- `out_of_order_batch_with_list_parent_child_reminder_occurrence_habit_focus_and_theme_converges_cleanly` (Review Focus #3, `engine.rs`)
- `apply_remote_ops_is_idempotent_advances_hlc_and_rejects_local_app_meta_keys` (Review Focus #4, `engine.rs`)

- [ ] **Step 3: Run targeted tests to verify RED**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core`
Expected: FAIL (missing modules/symbols).

- [ ] **Step 4: Implement `sync/crypto.rs`, `sync/engine.rs`, `sync/mod.rs`, `db.rs`, `error.rs`, `ipc_protocol.rs`, `lib.rs`**

- `crypto.rs`:
  - `VaultKey` recovery code format: `"DIDA1-" + 4-char grouped URL-safe/uppercase Base32 (no padding) encoding 32-byte key + 2-byte SHA-256 checksum` (accepts lowercase, whitespace, and optional dashes on parse; validates checksum strictly).
  - `ChaCha20Poly1305` with fresh 12-byte random nonce from `getrandom::fill` and `Payload { msg, aad: aad.as_bytes() }`.
  - Persist `vault_key` in `app_meta` under `"sync_vault_key"` inside `with_immediate_tx` WITHOUT writing `sync_ops` or touching HLC.
- `engine.rs`:
  - Entity apply order rank: `list_folder (0) -> list (1) -> task (2, roots/shallow before deep children) -> tag (3) -> task_tag (4) -> task_reminder (5) -> task_occurrence (6) -> habit (7) -> habit_log (8) -> focus_session (9) -> app_meta (10)`. Within each rank sort by `(hlc_ts, device_id, op_id)`.
  - For every supported table, define explicit allowlisted column descriptors (mapping JSON field -> SQLite column + value coercion for bool `0/1`, integer, text, nullable) so arbitrary JSON keys can never inject SQL.
  - Upsert missing rows cleanly (synthesizing safe defaults for non-null columns when a partial op arrives before create, and updating winning fields via `sync_field_clocks`).
  - Handle composite entity IDs (`task_tag`: `"{task_id}:{tag_id}"`, `task_occurrence`: `"{task_id}:{occurrence_key}"`, `habit_log`: `"{habit_id}:{log_date}"`) via `split_once(':')` (also fallback to `patch["task_id"]` / `patch["habit_id"]`).
  - Resolve `tag` active-name collision deterministically (`canonical = min(existing_id, remote_id)`), update `sync_tag_aliases`, remap `task_tags` (using `INSERT OR IGNORE` + soft-deleting losing duplicate row), and resolve `sync_tag_aliases` when applying `task_tag` ops.
  - Reject any `app_meta` op where `entity_id != THEME_CONFIG_META_KEY` (increment `rejected_ops`, do not insert into `sync_ops`).
  - Insert each accepted op into `sync_ops` (`INSERT OR IGNORE`) preserving original `(op_id, device_id, entity_type, entity_id, patch_json, hlc_ts)` and call `db.observe_hlc(max_hlc_seen)`.

- [ ] **Step 5: Run tests to verify GREEN and commit**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core`
Expected: PASS (0 failures).

```bash
git add Cargo.lock crates/dida-core
git commit -m "feat(core): add migration 0003, ChaCha20-Poly1305 vault crypto, and Field-Level LWW sync engine"
```

---

### Task 2: Pairing Protocol, QR SVG Generator, mDNS Discovery & Star-Topology LAN Sync Server + Client (`dida-core`)

**Files:**
- Modify: `crates/dida-core/Cargo.toml` (add `tungstenite = { version = "0.26", default-features = false, features = ["handshake"] }`, `mdns-sd = "0.13"`, `qrcode = { version = "0.14", default-features = false }`)
- Create: `crates/dida-core/src/sync/pairing.rs`
- Create: `crates/dida-core/src/sync/mdns.rs`
- Create: `crates/dida-core/src/sync/lan_server.rs`
- Create: `crates/dida-core/src/sync/lan_client.rs`
- Modify: `crates/dida-core/src/sync/mod.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Consumes: Task 1 (`VaultKey`, `VaultCrypto`, `EncryptedEnvelope`, `SyncOpRecord`, `SyncApplyReport`, `SyncEngine`, `hash_token_sha256`, `constant_time_eq`, `generate_random_hex`).
- Produces:
  - `MDNS_SERVICE_TYPE: &str = "_didalike._tcp.local."`
  - `PairedDevice { pub device_id: String, pub device_name: String, pub platform: String, pub paired_at: i64, pub last_seen_at: Option<i64>, pub last_sync_seq: i64, pub revoked_at: Option<i64> }`
  - `PairingSessionPublic { pub session_id: String, pub code_6: String, pub host_device_id: String, pub host_name: String, pub host_addresses: Vec<String>, pub port: u16, pub expires_at_ms: i64, pub qr_payload: String, pub qr_svg: String, pub qr_ascii: String }`
  - `DeviceRegistry::list_devices(db: &DidaDb, include_revoked: bool) -> Result<Vec<PairedDevice>>`
  - `DeviceRegistry::revoke_device(db: &DidaDb, device_id: &str) -> Result<bool>`
  - `DeviceRegistry::verify_device(db: &DidaDb, device_id: &str, token: &str) -> Result<PairedDevice>`
  - `PairingManager`: `start_session(...) -> Result<PairingSessionPublic>`, `active_session() -> Option<PairingSessionPublic>`, `cancel_session()`, `redeem_pairing(db, req) -> Result<PairingRedeemResponse>` (single-use, TTL 5m, max 5 failed attempts lockout).
  - `LanSyncServerConfig { pub bind_addr: String, pub host_name: String, pub enable_mdns: bool }`
  - `LanSyncStatus { pub running: bool, pub port: u16, pub host_addresses: Vec<String>, pub mdns_service: String, pub mdns_active: bool, pub connected_ws_devices: Vec<String>, pub active_pairing: Option<PairingSessionPublic> }`
  - `LanSyncServer`:
    - `start(db: Arc<DidaDb>, config: LanSyncServerConfig, on_remote_applied: Arc<dyn Fn() + Send + Sync>) -> Result<Self>`
    - `port(&self) -> u16`
    - `status(&self) -> LanSyncStatus`
    - `start_pairing(&self) -> Result<PairingSessionPublic>`
    - `cancel_pairing(&self)`
    - `revoke_device(&self, device_id: &str) -> Result<bool>` (revokes in DB AND immediately closes active WS connections for that device!)
    - `notify_local_change(&self)` (pushes newly added ops encrypted with `VaultKey` to all connected WS peers)
    - `shutdown(&mut self)` (also called on `Drop`)
  - `LanSyncClient`:
    - `pair_with_host(db: &DidaDb, host_addr: &str, code_6: &str, secret: Option<&str>, device_name: &str, platform: &str) -> Result<PairedHostResult>`
    - `sync_once(db: &DidaDb, host_addr: &str, device_token: &str) -> Result<LanSyncSummary>`
    - `connect_ws(db: Arc<DidaDb>, host_addr: &str, device_token: &str, on_remote_applied: Arc<dyn Fn() + Send + Sync>) -> Result<LanWsClientHandle>`
  - `DiscoveredHost { pub instance_name: String, pub host_device_id: String, pub host_name: String, pub addresses: Vec<String>, pub port: u16 }`
  - `discover_lan_hosts(timeout_ms: u64) -> Result<Vec<DiscoveredHost>>`

- [ ] **Step 1: Write failing unit & multi-device integration tests for pairing, security boundaries, HTTP exchange, WebSocket broadcast, and star-topology late-arriving offline ops**

Pin Review Focus #2 and #4:
- `pairing_generates_valid_6digit_code_and_qr_svg_and_locks_out_after_5_failed_attempts` (Review Focus #4, `pairing.rs`)
- `pairing_is_single_use_and_transfers_vault_key_and_device_token_encrypted` (`pairing.rs`)
- `lan_sync_two_devices_converge_concurrent_edits_over_encrypted_http` (`lan_server.rs`)
- `star_topology_late_arriving_offline_op_from_phone_a_reaches_tablet_b_via_seq_cursor` (Review Focus #2, `lan_server.rs`)
- `lan_ws_realtime_broadcast_delivers_host_and_peer_changes_within_1s_and_kicks_revoked_device` (Review Focus #4, `lan_server.rs`)
- `lan_server_rejects_unauthenticated_wrong_token_and_tampered_ciphertext` (Review Focus #4, `lan_server.rs`)

- [ ] **Step 2: Run targeted tests to verify RED**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core sync::`
Expected: FAIL.

- [ ] **Step 3: Implement `pairing.rs`, `mdns.rs`, `lan_server.rs`, `lan_client.rs`**

- `pairing.rs`:
  - Derive 32-byte pairing AEAD key via `SHA256("didalike-pair-v1:" || host_device_id || ":" || code_6 || ":" || secret_or_empty)`.
  - QR payload JSON/URI: `didalike://pair?v=1&host=<first_ip>&port=<port>&code=<code_6>&secret=<secret_b64>&hid=<host_device_id>&name=<urlencoded_name>`. Render `qr_svg` with `qrcode::QrCode::new` + `svg::Color`, and `qr_ascii` with `unicode::Dense1x2`.
  - Enforce 5-minute TTL, single-use consumption, and max 5 failed attempts before expiring session.
  - `DeviceRegistry` persists paired devices in `sync_paired_devices` with SHA-256 hashed tokens and zero `sync_ops`.
- `mdns.rs`:
  - Wrap `mdns_sd::ServiceDaemon` advertising `_didalike._tcp.local.` with TXT properties `v=1`, `device_id`, `name`. Skip cleanly if `DIDA_DISABLE_MDNS=1` or bind fails (return `mdns_active = false` without erroring server startup).
  - Enumerate local non-loopback IPv4 LAN addresses cleanly (with `127.0.0.1` fallback if no LAN NIC active).
- `lan_server.rs`:
  - Single `TcpListener` accepting connections in worker threads; reads initial HTTP request head cleanly:
    - If `GET /sync/v1/ws` with `Upgrade: websocket`: verify `X-Dida-Device-Id` + `Authorization: Bearer <token>` against `DeviceRegistry::verify_device` BEFORE completing RFC 6455 handshake (`tungstenite::accept_hdr` or manual Sec-WebSocket-Accept + `WebSocket::from_raw_socket(..., Role::Server, None)` so we never double-read the HTTP headers!).
    - Maintain `WsHub` of connected `(device_id, conn_id) -> mpsc::Sender<WsOutbound>` with a writer thread or non-blocking poll loop per connection so `notify_local_change()` and `revoke_device()` act immediately without deadlocks!
    - On `POST /sync/v1/exchange`: authenticate device, decrypt `EncryptedEnvelope` with `VaultKey` (`aad = "lan:exchange"`), apply client ops (triggering `on_remote_applied` + broadcasting to OTHER connected WS devices!), fetch ops `seq > since_seq` (filtering out ops originating solely from the caller when `op.device_id == caller_device_id`? Wait: filter out `op_id`s just pushed OR let `SyncEngine` dedup, returning ops with `seq > since_seq` and `op.device_id != caller_device_id` plus `latest_seq`), encrypt response and send.
    - Clean shutdown: set `AtomicBool`, wake listener via loopback connect, send Close frames to WS clients, shut down mDNS daemon, join accept thread.
- `lan_client.rs`:
  - Minimal std `TcpStream` HTTP/1.1 client for `/sync/v1/info`, `/sync/v1/pair`, `/sync/v1/exchange` (no external HTTP dependency needed for LAN plaintext-transport + AEAD-payload!) and `tungstenite` WS client for `/sync/v1/ws` that listens for encrypted `WsServerMsg::PushOps`, decrypts with `VaultKey`, applies via `SyncEngine::apply_remote_ops`, updates `sync_peers`, and invokes `on_remote_applied`.

- [ ] **Step 4: Run tests to verify GREEN and commit**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core`
Expected: PASS (0 failures).

```bash
git add Cargo.lock crates/dida-core
git commit -m "feat(core): add pairing QR/6-digit flow, mDNS discovery, and encrypted LAN sync server/client"
```

---

### Task 3: Standard WebDAV Encrypted Sync Adapter (Jianguoyun-Compatible) (`dida-core`)

**Files:**
- Modify: `crates/dida-core/Cargo.toml` (add `ureq = { version = "3", default-features = false, features = ["native-tls", "gzip"] }`, `quick-xml = "0.37"`, `url = "2"`)
- Create: `crates/dida-core/src/sync/webdav.rs`
- Modify: `crates/dida-core/src/sync/mod.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Consumes: Task 1 (`VaultKey`, `VaultCrypto`, `EncryptedEnvelope`, `SyncOpRecord`, `SyncApplyReport`, `SyncEngine`).
- Produces:
  - `WEBDAV_CONFIG_META_KEY: &str = "sync_webdav_config"`
  - `WebDavConfig { pub enabled: bool, pub base_url: String, pub username: String, pub password: String, pub remote_root: String, pub auto_sync_interval_sec: u64 }`
  - `WebDavPublicConfig { pub enabled: bool, pub base_url: String, pub username: String, pub has_password: bool, pub remote_root: String, pub auto_sync_interval_sec: u64, pub last_sync_at: Option<i64>, pub last_error: Option<String> }`
  - `WebDavSyncSummary { pub uploaded_ops: usize, pub downloaded_chunks: usize, pub applied_ops: usize, pub skipped_duplicates: usize, pub manifest_retries: usize, pub synced_at_ms: i64 }`
  - `WebDavTransport` trait (`mkcol`, `propfind_children`, `get`, `put`, `delete`) + `HttpWebDavTransport` (real HTTP/HTTPS via `ureq` + Basic Auth + `If-Match` / `ETag` + `429`/`503` bounded backoff).
  - `WebDavConfigRepo::load(db: &DidaDb) -> Result<WebDavConfig>`
  - `WebDavConfigRepo::load_public(db: &DidaDb) -> Result<WebDavPublicConfig>`
  - `WebDavConfigRepo::save(db: &DidaDb, config: &WebDavConfig) -> Result<WebDavPublicConfig>` (device-local, NEVER writes `sync_ops` or advances HLC!)
  - `WebDavSyncAdapter::test_connection(config: &WebDavConfig) -> Result<()>`
  - `WebDavSyncAdapter::sync_now(db: &DidaDb, config: &WebDavConfig) -> Result<WebDavSyncSummary>`
  - `WebDavSyncAdapter::sync_with_transport(db: &DidaDb, remote_root: &str, transport: &dyn WebDavTransport) -> Result<WebDavSyncSummary>`

- [ ] **Step 1: Write failing tests covering Jianguoyun XML namespaces, 2-device WebDAV convergence, `412` optimistic lock retry, `429` backoff, and zero plaintext leakage**

Pin Review Focus #5:
- `propfind_parser_handles_uppercase_lowercase_default_namespaces_and_percent_encoding` (`webdav.rs`)
- `webdav_two_devices_converge_concurrent_edits_with_zero_plaintext_on_server` (Review Focus #5: run against a real local loopback mock HTTP WebDAV server supporting `PROPFIND`/`MKCOL`/`GET`/`PUT`+`ETag`+`If-Match`, asserting NO task title/notes appear in stored server bytes!)
- `webdav_handles_412_manifest_conflict_and_429_rate_limit_backoff_cleanly` (Review Focus #5)
- `webdav_config_storage_never_emits_sync_ops_and_validates_url` (`webdav.rs`)

- [ ] **Step 2: Run targeted tests to verify RED**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core sync::webdav`
Expected: FAIL.

- [ ] **Step 3: Implement `crates/dida-core/src/sync/webdav.rs`**

- Remote structure under `remote_root` (default `"/DidaLike/sync"`):
  - `<root>/devices/<device_id>/chunk-<from_seq>-<to_seq>-<uuid7>.didaenc` (immutable per-device encrypted batch; AAD `"webdav:chunk:<device_id>:<filename>"`).
  - `<root>/manifest.didaenc` (encrypted JSON listing `device_chunks: BTreeMap<String, Vec<String>>`, updated with `If-Match` when an ETag exists, retrying up to 3 times on `412 Precondition Failed` by re-reading and union-merging chunk lists!).
  - On pull: read `manifest.didaenc` (if present) AND fallback/reconcile with `PROPFIND` over `<root>/devices/` and each peer `<device_id>` directory so chunks uploaded even when manifest write conflicted are never lost! Track already-ingested chunk keys in local `sync_peers` (or local `app_meta` `"sync_webdav_ingested_chunks"`) so each remote chunk is downloaded & decrypted at most once.
  - On push: gather all local ops with `seq > last_pushed_seq` (excluding ops already originating from other devices if already synced? Or pushing all ops generated by `db.device_id()` with `seq > last_pushed_seq` so per-device directories strictly own their own device's ops — zero duplicate re-upload!). Batch them into ONE chunk file per sync cycle!
  - `HttpWebDavTransport`: `ureq` with Basic Auth header (`base64`), `Depth: 1` for `PROPFIND`, `quick-xml` parser matching local tag names (`multistatus`, `response`, `href`, `resourcetype`, `collection`, `getetag`) regardless of XML prefix, `429`/`503` retry with capped delay (respecting `Retry-After` up to 2s in sync call / configurable retry backoff).

- [ ] **Step 4: Run tests to verify GREEN and commit**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core`
Expected: PASS (0 failures).

```bash
git add Cargo.lock crates/dida-core
git commit -m "feat(core): add Jianguoyun-compatible encrypted WebDAV sync adapter"
```

---

### Task 4: CLI `dida sync` Subcommands & IPC Protocol Extensions (`dida-core` + `dida-cli`)

**Files:**
- Modify: `crates/dida-core/src/ipc_protocol.rs` (add `IpcCommand::SyncStatus`, `SyncRecoveryCodeExport`, `SyncRecoveryCodeImport`, `SyncDevicesList`, `SyncDeviceRevoke`, `SyncWebDavConfig`, `SyncWebDavTest`, `SyncNow`, `SyncLanPair`, `SyncLanExchange`)
- Modify: `crates/dida-cli/src/commands.rs` (add `dida sync` subcommand group)
- Modify: `crates/dida-cli/tests/cli_integration.rs` (integration tests for `dida sync` commands including live LAN pair + sync between two isolated DBs and WebDAV sync against loopback mock!)

**Interfaces:**
- Consumes: Task 1–3 (`VaultCrypto`, `DeviceRegistry`, `LanSyncClient`, `WebDavConfigRepo`, `WebDavSyncAdapter`, `SyncEngine`).
- Produces:
  - CLI commands:
    - `dida sync status [--json]`
    - `dida sync recovery-code [--show | --import <CODE>] [--json]`
    - `dida sync devices [--revoke <DEVICE_ID>] [--json]`
    - `dida sync lan pair --host <HOST:PORT> --code <CODE> [--secret <SECRET>] [--name <NAME>] [--json]`
    - `dida sync lan sync --host <HOST:PORT> [--json]`
    - `dida sync webdav config [--enable|--disable] [--url <URL>] [--username <U>] [--password <P>] [--root <PATH>] [--interval <SEC>] [--json]`
    - `dida sync webdav test [--json]`
    - `dida sync now [--json]`

- [ ] **Step 1: Write failing CLI integration tests in `crates/dida-cli/tests/cli_integration.rs`**

Tests:
- `cli_sync_status_and_recovery_code_roundtrip` (verifies `dida sync status --json` hides full vault key, `dida sync recovery-code --show --json` exports valid code, and `dida sync recovery-code --import <CODE> --json` imports into a second DB with matching fingerprint, while invalid code exits with code `2`).
- `cli_sync_lan_pair_sync_and_revoke_end_to_end` (starts real `LanSyncServer` on loopback for DB A, runs `dida.exe --db <DB_B> sync lan pair ...` then `dida.exe --db <DB_B> sync lan sync ...`, verifies tasks bidirectionally converge, then revokes DB B on DB A via `dida.exe --db <DB_A> sync devices --revoke ...`).
- `cli_sync_webdav_config_and_sync_now` (configures loopback WebDAV URL via `dida sync webdav config`, verifies `dida sync webdav test` and `dida sync now` succeed and mask password in `dida sync status`).

- [ ] **Step 2: Run CLI tests to verify RED**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-cli`
Expected: FAIL.

- [ ] **Step 3: Implement `IpcCommand` sync variants and `dida-cli` `sync` command tree**

- Wire all `IpcCommand::Sync*` variants cleanly in `crates/dida-core/src/ipc_protocol.rs` (setting `mutated: true` whenever remote ops were applied or recovery code / device revocation changed local state).
- Store paired LAN host connection info (`endpoint`, `device_token` encrypted or stored locally in `app_meta` `"sync_lan_client_config"`) on `SyncLanPair` so subsequent `dida sync lan sync` works seamlessly without re-entering tokens!
- Implement `Sync` subcommand in `crates/dida-cli/src/commands.rs` with clean human-readable output and `--json` envelope output.

- [ ] **Step 4: Run tests to verify GREEN and commit**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core -p dida-cli`
Expected: PASS (0 failures).

```bash
git add crates/dida-core crates/dida-cli
git commit -m "feat(core,cli): add dida sync CLI commands and IPC sync handlers"
```

---

### Task 5: Windows Tauri Background LAN Sync Server, Live Broadcast Hooks & Sync Commands (`apps/app/src-tauri` + `api.ts`)

**Files:**
- Create: `apps/app/src-tauri/src/sync_service.rs`
- Modify: `apps/app/src-tauri/src/commands.rs` (wire `notify_local_change()` into `emit_data_changed`, add 11 sync Tauri commands)
- Modify: `apps/app/src-tauri/src/lib.rs` (start `SyncService` in `.setup`, wire `IpcServer` `on_mutated` -> emit + LAN broadcast, shut down `SyncService` cleanly on `RunEvent::Exit`, register sync commands)
- Modify: `apps/app/src/lib/api.ts` (typed bindings for all M3 sync commands & types)

**Interfaces:**
- Consumes: Task 1–3 (`LanSyncServer`, `LanSyncStatus`, `PairingSessionPublic`, `PairedDevice`, `VaultCrypto`, `WebDavConfig`, `WebDavPublicConfig`, `WebDavConfigRepo`, `WebDavSyncAdapter`, `WebDavSyncSummary`).
- Produces:
  - `SyncService`: manages `Option<LanSyncServer>` + optional periodic WebDAV sync thread (respecting `DIDA_DISABLE_BACKGROUND_DAEMONS=1`), exposes `notify_local_change()`, `status(db)`, `start_pairing()`, `cancel_pairing()`, `revoke_device(db, device_id)`, `shutdown()`.
  - Tauri commands:
    - `sync_status() -> Result<DesktopSyncStatus, String>` (`device_id`, `vault_fingerprint`, `lan: LanSyncStatus`, `paired_devices: Vec<PairedDevice>`, `webdav: WebDavPublicConfig`, `pending_ops: i64`)
    - `sync_recovery_code_export() -> Result<String, String>`
    - `sync_recovery_code_import(code: String) -> Result<DesktopSyncStatus, String>`
    - `sync_pairing_start() -> Result<PairingSessionPublic, String>`
    - `sync_pairing_cancel() -> Result<(), String>`
    - `sync_devices_list() -> Result<Vec<PairedDevice>, String>`
    - `sync_device_revoke(device_id: String) -> Result<bool, String>`
    - `sync_webdav_get() -> Result<WebDavPublicConfig, String>`
    - `sync_webdav_save(input: WebDavConfigInput) -> Result<WebDavPublicConfig, String>`
    - `sync_webdav_test(input: Option<WebDavConfigInput>) -> Result<(), String>`
    - `sync_webdav_sync_now() -> Result<WebDavSyncSummary, String>`

- [ ] **Step 1: Write failing unit tests in `apps/app/src-tauri/src/sync_service.rs`**

Tests:
- `sync_service_starts_lan_server_broadcasts_local_changes_and_shuts_down_cleanly` (verifies calling `notify_local_change()` pushes newly created local task to a connected `LanSyncClient` WS client, and `shutdown()` releases listener cleanly).
- `webdav_config_input_preserves_existing_password_when_omitted_on_update` (verifies saving WebDAV URL/interval without re-typing password preserves the stored password cleanly!).

- [ ] **Step 2: Run `cargo test -p dida-app` to verify RED**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-app`
Expected: FAIL.

- [ ] **Step 3: Implement `sync_service.rs`, update `commands.rs`, `lib.rs`, and `apps/app/src/lib/api.ts`**

- `sync_service.rs`:
  - `SyncService::start(db, on_remote_applied, enable_daemons)`: binds `LanSyncServer` on `0.0.0.0:<port>` (reads optional `DIDA_LAN_SYNC_PORT` env or defaults to `47821` with fallback to `0` if port busy!), enables mDNS unless `DIDA_DISABLE_MDNS=1`, spawns lightweight periodic WebDAV sync thread (sleeps in short 1s intervals checking stop flag so shutdown is instant!).
  - When `WebDavConfigInput.password` is `None` or empty AND `clear_password` is false, keep existing persisted password from `WebDavConfigRepo::load(db)`!
- `commands.rs` & `lib.rs`:
  - In `emit_data_changed(app)`: emit `"dida://data-changed"` AND call `sync_service.notify_local_change()` so EVERY GUI edit instantly reaches connected Android/LAN devices!
  - In `IpcServer` `on_mutated`: emit `"dida://data-changed"` AND call `sync_service.notify_local_change()` so EVERY AI Agent CLI edit instantly reaches connected Android/LAN devices!
  - On `RunEvent::Exit`: call `sync_service.shutdown()` before `ipc_state.shutdown()`.
- `apps/app/src/lib/api.ts`: add TypeScript interfaces (`DesktopSyncStatus`, `LanSyncStatus`, `PairingSessionPublic`, `PairedDevice`, `WebDavPublicConfig`, `WebDavConfigInput`, `WebDavSyncSummary`) and `api.sync*` methods.

- [ ] **Step 4: Run Rust tests & TS typecheck to verify GREEN and commit**

Run:
- `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test --workspace`
- `cd apps/app && npx tsc --noEmit`
Expected: PASS (0 failures, 0 TS errors).

```bash
git add apps/app/src-tauri apps/app/src/lib/api.ts
git commit -m "feat(app): integrate background LAN sync server, WebDAV worker, and sync Tauri commands"
```

---

### Task 6: Settings Hub `"同步"` Tab (`SettingsSyncTab.tsx`), `SKILL.md` Update & Full Verification

**Files:**
- Create: `apps/app/src/components/SettingsSyncTab.tsx`
- Modify: `apps/app/src/components/SettingsAppearanceModal.tsx` (add `"sync"` tab `"同步"` between `"桌面与提醒"` and `"导入与备份"`, keeping `"appearance"` as default tab!)
- Create: `apps/app/src/components/__tests__/SettingsSyncTab.test.tsx`
- Modify: `skills/dida-agent/SKILL.md` (document M3 `dida sync` commands)

**Interfaces:**
- Consumes: Task 5 `api.syncStatus`, `api.syncPairingStart`, `api.syncPairingCancel`, `api.syncDeviceRevoke`, `api.syncRecoveryCodeExport`, `api.syncRecoveryCodeImport`, `api.syncWebdavSave`, `api.syncWebdavTest`, `api.syncWebdavSyncNow`, `useAppStore`.
- Produces: Complete user-facing sync management UI inside Settings Hub + updated `SKILL.md`.

- [ ] **Step 1: Write failing Vitest tests in `apps/app/src/components/__tests__/SettingsSyncTab.test.tsx`**

Tests:
- `SettingsAppearanceModal opens Sync tab displaying LAN status, paired devices, and starts/cancels QR + 6-digit pairing session`
- `SettingsSyncTab revokes a paired device and refreshes list`
- `SettingsSyncTab reveals/imports vault recovery code and handles invalid checksum errors`
- `SettingsSyncTab applies Jianguoyun preset, saves WebDAV settings, tests connection, and runs Sync Now refreshing appStore`

- [ ] **Step 2: Run Vitest to verify RED**

Run in `apps/app`: `npx vitest run src/components/__tests__/SettingsSyncTab.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement `SettingsSyncTab.tsx`, wire into `SettingsAppearanceModal.tsx`, and update `skills/dida-agent/SKILL.md`**

- `SettingsSyncTab.tsx`:
  - Matches `SettingsDesktopTab.tsx` / `SettingsBackupTab.tsx` glassmorphism styling (`var(--radius-control)`, `var(--accent)`, `var(--border-subtle)`).
  - **LAN Sync & Pairing card**: shows live LAN server pill (`运行中 · 端口 XXXX` / `_didalike._tcp.local.`), local Device ID, connected WS count, **"生成配对二维码 / 6 位码"** button -> renders sanitized SVG QR via `<img src="data:image/svg+xml;charset=utf-8,..." />` (ZERO `dangerouslySetInnerHTML` XSS risk!), big monospace 6-digit code with copy button, live remaining countdown timer, and cancel/regenerate actions.
  - **Paired Devices list**: lists each `PairedDevice` with platform label, last seen time, and `"移除授权"` button.
  - **Vault Key Recovery Code card**: shows short fingerprint, masked by default with **"显示恢复码"** button (`syncRecoveryCodeExport`), copy button, and collapsible **"导入恢复码"** form with confirmation notice (`syncRecoveryCodeImport`).
  - **WebDAV Cloud Sync card**: Enable toggle, **"填入坚果云地址"** quick button (`https://dav.jianguoyun.com/dav/`), URL / Username / App Password (shows `"已保存（留空保持不变）"` placeholder when `has_password === true`) / Remote Root inputs, **"保存配置"**, **"测试连接"**, and **"立即同步"** (refreshes `appStore` + `themeStore` on applied ops!).
- Update `skills/dida-agent/SKILL.md` with a concise "Sync Commands (`dida sync`)" section documenting `status`, `recovery-code`, `devices`, `lan pair/sync`, `webdav config/test`, and `now`.

- [ ] **Step 4: Run full frontend + Rust + custom-protocol verification and commit**

Run:
- `cd apps/app && npx tsc --noEmit && npx vitest run && npm run build`
- `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test --workspace && cargo test -p dida-app --features custom-protocol`
Expected: ALL tests pass (0 failures, 0 TS errors).

```bash
git add apps/app skills/dida-agent/SKILL.md
git commit -m "feat(app,skills): add Settings Sync tab with QR/6-digit pairing, recovery code, and WebDAV controls"
```
