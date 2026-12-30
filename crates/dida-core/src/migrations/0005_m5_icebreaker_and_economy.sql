-- DidaLike M5: Anti-procrastination icebreaker fields, wish tiers, and append-only reward ledger.

ALTER TABLE tasks ADD COLUMN resistance_level TEXT NOT NULL DEFAULT 'l1';
ALTER TABLE tasks ADD COLUMN postpone_days INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN ice_broken INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN ice_broken_at INTEGER;
ALTER TABLE tasks ADD COLUMN micro_step_0 TEXT;
ALTER TABLE tasks ADD COLUMN prep_draft_md TEXT;
ALTER TABLE tasks ADD COLUMN waiting_reason TEXT;

CREATE TABLE IF NOT EXISTS wishes (
    id TEXT PRIMARY KEY,
    tier TEXT NOT NULL CHECK (tier IN ('t1', 't2', 't3')),
    title TEXT NOT NULL,
    cost INTEGER NOT NULL CHECK (cost > 0),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'locked_t3', 'redeemed', 'archived')),
    action_url TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS reward_ledger (
    id TEXT PRIMARY KEY,
    task_id TEXT,
    wish_id TEXT,
    kind TEXT NOT NULL,
    rarity TEXT NOT NULL DEFAULT 'common',
    spend_delta INTEGER NOT NULL DEFAULT 0,
    dream_delta INTEGER NOT NULL DEFAULT 0,
    pending_hold INTEGER NOT NULL DEFAULT 0,
    note TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_reward_ledger_created_at
    ON reward_ledger(created_at) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_reward_ledger_task_id
    ON reward_ledger(task_id) WHERE deleted_at IS NULL;
