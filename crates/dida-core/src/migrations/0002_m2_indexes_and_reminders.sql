-- DidaLike M2: tag index and local-only reminder fire state

CREATE INDEX IF NOT EXISTS idx_task_tags_tag ON task_tags(tag_id);

-- Device-local only: tracks fired, snoozed, and dismissed reminder occurrences.
-- Must never allocate HLC timestamps or write into sync_ops.
CREATE TABLE IF NOT EXISTS reminder_fires (
    fire_key TEXT PRIMARY KEY,
    task_id TEXT NOT NULL,
    occurrence_key TEXT NOT NULL,
    reminder_id TEXT NOT NULL,
    fired_at INTEGER,
    snooze_until INTEGER,
    dismissed_at INTEGER,
    updated_at INTEGER NOT NULL
);
