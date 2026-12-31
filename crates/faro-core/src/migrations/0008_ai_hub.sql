-- Faro: AI Hub — extend brain_dump_queue with request fields and add device-local ai_proposals.

CREATE TABLE brain_dump_queue_v8 (
    id TEXT PRIMARY KEY,
    raw_text TEXT NOT NULL,
    source TEXT NOT NULL DEFAULT 'quick_capture',
    kind TEXT NOT NULL DEFAULT 'dump' CHECK (kind IN ('dump', 'request')),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'claimed', 'done', 'rejected', 'cancelled', 'processed', 'dismissed')),
    context_json TEXT,
    result_summary TEXT,
    batch_id TEXT,
    result_task_ids_json TEXT,
    created_at INTEGER NOT NULL,
    claimed_at INTEGER,
    done_at INTEGER,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

INSERT INTO brain_dump_queue_v8 (
    id, raw_text, source, kind, status, result_task_ids_json, created_at, updated_at, deleted_at
)
SELECT
    id, raw_text, source, 'dump', status, result_task_ids_json, created_at, updated_at, deleted_at
FROM brain_dump_queue;

DROP TABLE brain_dump_queue;
ALTER TABLE brain_dump_queue_v8 RENAME TO brain_dump_queue;

CREATE INDEX IF NOT EXISTS idx_brain_dump_status
    ON brain_dump_queue(status, created_at) WHERE deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS ai_proposals (
    id TEXT PRIMARY KEY,
    request_id TEXT,
    tool TEXT NOT NULL,
    args_json TEXT NOT NULL,
    summary TEXT NOT NULL,
    expected_state_json TEXT,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'applying', 'accepted', 'rejected', 'stale')),
    stale_reason TEXT,
    created_at INTEGER NOT NULL,
    decided_at INTEGER,
    batch_id TEXT
);

CREATE INDEX IF NOT EXISTS idx_ai_proposals_status
    ON ai_proposals(status, created_at);
