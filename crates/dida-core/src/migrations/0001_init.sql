-- DidaLike M1-M3 sync-ready SQLite schema
-- Primary keys: UUIDv7 strings; timestamps: UTC epoch ms (i64); floating dates: YYYY-MM-DD

CREATE TABLE IF NOT EXISTS list_folders (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_collapsed INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS lists (
    id TEXT PRIMARY KEY,
    folder_id TEXT REFERENCES list_folders(id) ON DELETE SET NULL,
    name TEXT NOT NULL,
    color TEXT,
    icon TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY,
    parent_task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    root_task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    depth INTEGER NOT NULL DEFAULT 0,
    list_id TEXT REFERENCES lists(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    notes_md TEXT NOT NULL DEFAULT '',
    priority INTEGER NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 3),
    status TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'done', 'deleted')),
    quadrant_override INTEGER CHECK (quadrant_override IS NULL OR quadrant_override BETWEEN 1 AND 4),
    is_all_day INTEGER NOT NULL DEFAULT 0,
    start_date TEXT,
    end_date TEXT,
    start_at INTEGER,
    end_at INTEGER,
    timezone TEXT,
    recurrence_rule_json TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    completed_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS tags (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    color TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_tags_name_active
    ON tags(name) WHERE deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS task_tags (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    PRIMARY KEY (task_id, tag_id)
);

CREATE TABLE IF NOT EXISTS task_reminders (
    id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    offset_minutes INTEGER,
    fixed_time TEXT,
    mode TEXT NOT NULL DEFAULT 'soft' CHECK (mode IN ('soft', 'strong', 'ongoing')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS task_occurrences (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    occurrence_key TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'done', 'skipped')),
    completed_at INTEGER,
    override_start_date TEXT,
    override_start_at INTEGER,
    override_end_at INTEGER,
    subtask_snapshot_json TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    PRIMARY KEY (task_id, occurrence_key)
);

CREATE TABLE IF NOT EXISTS habits (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    section TEXT NOT NULL DEFAULT 'anytime' CHECK (section IN ('morning', 'afternoon', 'evening', 'anytime')),
    frequency_json TEXT NOT NULL,
    target_count INTEGER NOT NULL DEFAULT 1 CHECK (target_count >= 1),
    color TEXT,
    icon TEXT,
    reminder_time TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_archived INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS habit_logs (
    habit_id TEXT NOT NULL REFERENCES habits(id) ON DELETE CASCADE,
    log_date TEXT NOT NULL,
    count INTEGER NOT NULL DEFAULT 0 CHECK (count >= 0),
    completed INTEGER NOT NULL DEFAULT 0,
    note TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    PRIMARY KEY (habit_id, log_date)
);

CREATE TABLE IF NOT EXISTS focus_sessions (
    id TEXT PRIMARY KEY,
    task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    mode TEXT NOT NULL CHECK (mode IN ('countdown', 'countup')),
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    duration_sec INTEGER,
    note TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS batch_undo_logs (
    batch_id TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    summary TEXT NOT NULL,
    before_json TEXT NOT NULL,
    after_json TEXT NOT NULL,
    undone_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS sync_ops (
    op_id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    patch_json TEXT NOT NULL,
    hlc_ts INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS app_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_tasks_parent ON tasks(parent_task_id) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_tasks_root ON tasks(root_task_id) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_tasks_list_status ON tasks(list_id, status) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_tasks_start_date ON tasks(start_date) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_tasks_start_at ON tasks(start_at, end_at) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_task_reminders_task ON task_reminders(task_id) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_focus_sessions_range ON focus_sessions(started_at, ended_at) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_sync_ops_hlc ON sync_ops(hlc_ts);
CREATE INDEX IF NOT EXISTS idx_sync_ops_entity ON sync_ops(entity_type, entity_id);
