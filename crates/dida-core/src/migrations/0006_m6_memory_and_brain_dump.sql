-- DidaLike M6: Semantic agent memories and async brain dump queue.

CREATE TABLE IF NOT EXISTS agent_memories (
    id TEXT PRIMARY KEY,
    topic TEXT NOT NULL,
    summary TEXT NOT NULL,
    source_agent TEXT NOT NULL,
    muted INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS brain_dump_queue (
    id TEXT PRIMARY KEY,
    raw_text TEXT NOT NULL,
    source TEXT NOT NULL DEFAULT 'quick_capture',
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'processed', 'dismissed')),
    result_task_ids_json TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_agent_memories_topic
    ON agent_memories(topic) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_brain_dump_status
    ON brain_dump_queue(status, created_at) WHERE deleted_at IS NULL;
