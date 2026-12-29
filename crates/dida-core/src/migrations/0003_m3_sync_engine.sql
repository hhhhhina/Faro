-- DidaLike M3: field-level LWW clocks, paired devices, sync peers, and tag alias convergence.

CREATE TABLE IF NOT EXISTS sync_field_clocks (
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    field_name TEXT NOT NULL,
    hlc_ts INTEGER NOT NULL,
    device_id TEXT NOT NULL,
    PRIMARY KEY (entity_type, entity_id, field_name)
);

-- Device-local only: paired LAN client tokens (stored as SHA-256 hex hashes).
CREATE TABLE IF NOT EXISTS sync_paired_devices (
    device_id TEXT PRIMARY KEY,
    device_name TEXT NOT NULL,
    platform TEXT NOT NULL,
    token_hash TEXT NOT NULL,
    paired_at INTEGER NOT NULL,
    last_seen_at INTEGER,
    last_sync_seq INTEGER NOT NULL DEFAULT 0,
    revoked_at INTEGER
);

-- Device-local only: peer sync cursors and status.
CREATE TABLE IF NOT EXISTS sync_peers (
    peer_id TEXT PRIMARY KEY,
    peer_kind TEXT NOT NULL CHECK (peer_kind IN ('lan_host', 'webdav')),
    endpoint TEXT NOT NULL,
    last_pulled_seq INTEGER NOT NULL DEFAULT 0,
    last_pushed_seq INTEGER NOT NULL DEFAULT 0,
    last_sync_at INTEGER,
    last_error TEXT
);

-- Device-local only: maps losing duplicate tag IDs to canonical tag IDs.
CREATE TABLE IF NOT EXISTS sync_tag_aliases (
    remote_tag_id TEXT PRIMARY KEY,
    canonical_tag_id TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sync_ops_device_hlc ON sync_ops(device_id, hlc_ts);
