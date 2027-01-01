use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::Utc;
use rusqlite::{
    params, Connection, ErrorCode, OptionalExtension, Transaction, TransactionBehavior,
};
use uuid::Uuid;

use crate::error::Result;

const SCHEMA_VERSION: i64 = 9;
const INIT_SQL: &str = include_str!("migrations/0001_init.sql");
const MIGRATION_0002_SQL: &str = include_str!("migrations/0002_indexes_and_reminders.sql");
const MIGRATION_0003_SQL: &str = include_str!("migrations/0003_sync_engine.sql");
const MIGRATION_0004_SQL: &str = include_str!("migrations/0004_reminder_escalation.sql");
const MIGRATION_0005_SQL: &str = include_str!("migrations/0005_icebreaker_and_economy.sql");
const MIGRATION_0006_SQL: &str = include_str!("migrations/0006_memory_and_brain_dump.sql");
const MIGRATION_0007_SQL: &str = include_str!("migrations/0007_task_reminder_message.sql");
const MIGRATION_0008_SQL: &str = include_str!("migrations/0008_ai_hub.sql");
const MIGRATION_0009_SQL: &str = include_str!("migrations/0009_economy_scoring_and_penalty.sql");
const BOOTSTRAP_META_SQL: &str = "
CREATE TABLE IF NOT EXISTS app_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);";

pub struct FaroDb {
    conn: Mutex<Connection>,
    device_id: String,
    hlc_clock: AtomicI64,
    db_path: Option<PathBuf>,
}

impl FaroDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        let mut db = Self::init(conn)?;
        db.db_path = Some(path.to_path_buf());
        Ok(db)
    }

    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        // Set busy_timeout first and enable foreign_keys outside transactions.
        // Switching a brand-new DB to WAL acquires SHARED -> EXCLUSIVE and can return
        // SQLITE_BUSY immediately (bypassing busy_timeout) when two openers race,
        // so retry the journal_mode switch with a short backoff.
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;",
        )?;
        let wal_deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match conn.pragma_update(None, "journal_mode", "WAL") {
                Ok(()) => break,
                Err(rusqlite::Error::SqliteFailure(err, _))
                    if matches!(err.code, ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
                        && Instant::now() < wal_deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e.into()),
            }
        }

        let (device_id, max_hlc) = {
            // Acquire the write lock up front so concurrent cold-opens serialize cleanly.
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(BOOTSTRAP_META_SQL)?;

            let current_version: i64 = tx
                .query_row(
                    "SELECT value FROM app_meta WHERE key = 'schema_version' AND deleted_at IS NULL",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0);

            let now = Utc::now().timestamp_millis();
            if current_version < 1 {
                tx.execute_batch(INIT_SQL)?;
            }
            if current_version < 2 {
                tx.execute_batch(MIGRATION_0002_SQL)?;
            }
            if current_version < 3 {
                tx.execute_batch(MIGRATION_0003_SQL)?;
                backfill_sync_field_clocks(&tx)?;
            }
            if current_version < 4 {
                tx.execute_batch(MIGRATION_0004_SQL)?;
            }
            if current_version < 5 {
                tx.execute_batch(MIGRATION_0005_SQL)?;
            }
            if current_version < 6 {
                tx.execute_batch(MIGRATION_0006_SQL)?;
            }
            if current_version < 7 {
                tx.execute_batch(MIGRATION_0007_SQL)?;
            }
            if current_version < 8 {
                tx.execute_batch(MIGRATION_0008_SQL)?;
            }
            if current_version < 9 {
                tx.execute_batch(MIGRATION_0009_SQL)?;
            }
            if current_version < SCHEMA_VERSION {
                tx.execute(
                    "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                     VALUES ('schema_version', ?1, ?2, ?2, NULL)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at, deleted_at = NULL",
                    params![SCHEMA_VERSION.to_string(), now],
                )?;
            }

            let generated = Uuid::now_v7().to_string();
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES ('device_id', ?1, ?2, ?2, NULL)
                 ON CONFLICT(key) DO NOTHING",
                params![generated, now],
            )?;
            let device_id: String = tx.query_row(
                "SELECT value FROM app_meta WHERE key = 'device_id'",
                [],
                |row| row.get(0),
            )?;

            let max_hlc: i64 = tx.query_row(
                "SELECT COALESCE(MAX(hlc_ts), 0) FROM sync_ops",
                [],
                |row| row.get(0),
            )?;

            tx.commit()?;
            (device_id, max_hlc)
        };

        Ok(Self {
            conn: Mutex::new(conn),
            device_id,
            hlc_clock: AtomicI64::new(max_hlc),
            db_path: None,
        })
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn with_immediate_tx<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Transaction<'_>) -> Result<T>,
    {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = f(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn next_hlc(&self) -> i64 {
        let now = Utc::now().timestamp_millis();
        let mut current = self.hlc_clock.load(Ordering::Relaxed);
        loop {
            let next = if now > current {
                now
            } else {
                current.saturating_add(1)
            };
            match self.hlc_clock.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return next,
                Err(actual) => current = actual,
            }
        }
    }

    pub(crate) fn peek_next_hlc(&self) -> i64 {
        let now = Utc::now().timestamp_millis();
        let current = self.hlc_clock.load(Ordering::Relaxed);
        if now > current {
            now
        } else {
            current.saturating_add(1)
        }
    }

    pub(crate) fn commit_hlc(&self, last_used_hlc: i64) {
        self.hlc_clock.fetch_max(last_used_hlc, Ordering::AcqRel);
    }

    pub fn observe_hlc(&self, remote_hlc: i64) {
        self.hlc_clock.fetch_max(remote_hlc, Ordering::AcqRel);
    }

    #[cfg(test)]
    pub(crate) fn current_hlc(&self) -> i64 {
        self.hlc_clock.load(Ordering::Relaxed)
    }

    pub fn record_sync_op(
        tx: &Transaction<'_>,
        device_id: &str,
        hlc_ts: i64,
        entity_type: &str,
        entity_id: &str,
        patch_json: &str,
    ) -> Result<()> {
        let op_id = Uuid::now_v7().to_string();
        tx.execute(
            "INSERT INTO sync_ops (op_id, device_id, entity_type, entity_id, patch_json, hlc_ts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![op_id, device_id, entity_type, entity_id, patch_json, hlc_ts],
        )?;
        update_sync_field_clocks_for_patch(tx, entity_type, entity_id, patch_json, hlc_ts, device_id)?;
        Ok(())
    }

    pub fn journal_mode(&self) -> Result<String> {
        let mode: String = self
            .conn()
            .pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        Ok(mode)
    }

    pub fn foreign_keys_enabled(&self) -> Result<bool> {
        let enabled: i64 = self
            .conn()
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
        Ok(enabled != 0)
    }

    pub fn table_exists(&self, table: &str) -> Result<bool> {
        let count: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }
}

pub(crate) fn upsert_field_clock(
    tx: &Transaction<'_>,
    entity_type: &str,
    entity_id: &str,
    field_name: &str,
    hlc_ts: i64,
    device_id: &str,
) -> Result<()> {
    tx.execute(
        "INSERT INTO sync_field_clocks (entity_type, entity_id, field_name, hlc_ts, device_id)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(entity_type, entity_id, field_name) DO UPDATE SET
             hlc_ts = excluded.hlc_ts,
             device_id = excluded.device_id
         WHERE excluded.hlc_ts > sync_field_clocks.hlc_ts
            OR (excluded.hlc_ts = sync_field_clocks.hlc_ts
                AND excluded.device_id > sync_field_clocks.device_id)",
        params![entity_type, entity_id, field_name, hlc_ts, device_id],
    )?;
    Ok(())
}

fn update_sync_field_clocks_for_patch(
    tx: &Transaction<'_>,
    entity_type: &str,
    entity_id: &str,
    patch_json: &str,
    hlc_ts: i64,
    device_id: &str,
) -> Result<()> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(patch_json)
    else {
        return Ok(());
    };
    for field_name in map.keys() {
        upsert_field_clock(tx, entity_type, entity_id, field_name, hlc_ts, device_id)?;
    }
    Ok(())
}

fn backfill_sync_field_clocks(tx: &Transaction<'_>) -> Result<()> {
    let ops: Vec<(String, String, String, i64, String)> = {
        let mut stmt = tx.prepare(
            "SELECT entity_type, entity_id, patch_json, hlc_ts, device_id
             FROM sync_ops
             ORDER BY hlc_ts ASC, device_id ASC, op_id ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    for (entity_type, entity_id, patch_json, hlc_ts, device_id) in ops {
        update_sync_field_clocks_for_patch(
            tx,
            &entity_type,
            &entity_id,
            &patch_json,
            hlc_ts,
            &device_id,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_file_db_with_wal_foreign_keys_and_all_tables() {
        let dir = std::env::temp_dir().join(format!("faro-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("faro.db");
        let db = FaroDb::open(&db_path).unwrap();
        assert_eq!(db.journal_mode().unwrap().to_lowercase(), "wal");
        assert!(db.foreign_keys_enabled().unwrap());
        for table in [
            "list_folders",
            "lists",
            "tasks",
            "tags",
            "task_tags",
            "task_reminders",
            "task_occurrences",
            "habits",
            "habit_logs",
            "focus_sessions",
            "batch_undo_logs",
            "sync_ops",
            "app_meta",
            "reminder_fires",
            "sync_field_clocks",
            "sync_paired_devices",
            "sync_peers",
            "sync_tag_aliases",
            "wishes",
            "reward_ledger",
            "agent_memories",
            "brain_dump_queue",
        ] {
            assert!(db.table_exists(table).unwrap(), "missing table {table}");
        }
        for index in [
            "idx_task_tags_tag",
            "idx_sync_ops_device_hlc",
            "idx_reward_ledger_created_at",
            "idx_reward_ledger_task_id",
        ] {
            let idx_count: i64 = db
                .conn()
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                    [index],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(idx_count, 1, "missing index {index}");
        }
        let schema_version: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(schema_version, "9");
        // Re-opening runs migrations idempotently and preserves device_id
        let dev1 = db.device_id().to_string();
        assert!(uuid::Uuid::parse_str(&dev1).is_ok());
        assert_eq!(
            uuid::Uuid::parse_str(&dev1).unwrap().get_version_num(),
            7
        );
        drop(db);
        let db2 = FaroDb::open(&db_path).unwrap();
        assert_eq!(db2.device_id(), dev1);
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hlc_is_strictly_monotonic_and_sync_op_records_in_tx() {
        let db = FaroDb::open_in_memory().unwrap();
        let t1 = db.next_hlc();
        let t2 = db.next_hlc();
        assert!(t2 > t1);

        let mut conn = db.conn();
        let tx = conn.transaction().unwrap();
        FaroDb::record_sync_op(
            &tx,
            db.device_id(),
            t1,
            "task",
            "task-1",
            r#"{"title":"hello"}"#,
        )
        .unwrap();
        tx.commit().unwrap();

        let (op_id, device_id, entity_type, entity_id, patch_json, hlc_ts): (
            String,
            String,
            String,
            String,
            String,
            i64,
        ) = conn
            .query_row(
                "SELECT op_id, device_id, entity_type, entity_id, patch_json, hlc_ts FROM sync_ops",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(uuid::Uuid::parse_str(&op_id).unwrap().get_version_num(), 7);
        assert_eq!(device_id, db.device_id());
        assert_eq!(entity_type, "task");
        assert_eq!(entity_id, "task-1");
        assert_eq!(patch_json, r#"{"title":"hello"}"#);
        assert_eq!(hlc_ts, t1);
    }

    #[test]
    fn sync_op_rolls_back_with_transaction_and_hlc_persists_across_reopen() {
        let dir = std::env::temp_dir().join(format!("faro-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("faro.db");
        let db = FaroDb::open(&db_path).unwrap();
        let future_hlc = db.next_hlc() + 60_000;

        {
            let mut conn = db.conn();
            let tx = conn.transaction().unwrap();
            FaroDb::record_sync_op(&tx, db.device_id(), future_hlc, "task", "rolled-back", "{}")
                .unwrap();
            // Drop without commit -> rollback
        }

        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);

        {
            let mut conn = db.conn();
            let tx = conn.transaction().unwrap();
            FaroDb::record_sync_op(&tx, db.device_id(), future_hlc, "task", "committed", "{}")
                .unwrap();
            tx.commit().unwrap();
        }
        drop(db);

        let db2 = FaroDb::open(&db_path).unwrap();
        assert!(db2.next_hlc() > future_hlc);
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_enforces_foreign_keys_and_composite_primary_keys() {
        let db = FaroDb::open_in_memory().unwrap();
        let conn = db.conn();
        let now = 1_700_000_000_000_i64;

        // Invalid parent_task_id fails FK constraint
        let err = conn.execute(
            "INSERT INTO tasks (id, parent_task_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            rusqlite::params!["t1", "missing-parent", "Subtask", now],
        );
        assert!(err.is_err());

        // Self-referencing task + composite PK on task_occurrences
        conn.execute(
            "INSERT INTO tasks (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            rusqlite::params!["root", "Root", now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tasks (id, parent_task_id, root_task_id, depth, title, created_at, updated_at) VALUES (?1, ?2, ?2, 1, ?3, ?4, ?4)",
            rusqlite::params!["child", "root", "Child", now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_occurrences (task_id, occurrence_key, status, created_at, updated_at) VALUES ('root', '2026-12-25', 'done', ?1, ?1)",
            [now],
        )
        .unwrap();
        assert!(conn
            .execute(
                "INSERT INTO task_occurrences (task_id, occurrence_key, status, created_at, updated_at) VALUES ('root', '2026-12-25', 'todo', ?1, ?1)",
                [now],
            )
            .is_err());

        // Composite PK on habit_logs
        conn.execute(
            "INSERT INTO habits (id, name, frequency_json, created_at, updated_at) VALUES ('h1', 'Water', '{}', ?1, ?1)",
            [now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO habit_logs (habit_id, log_date, count, completed, created_at, updated_at) VALUES ('h1', '2026-12-25', 1, 0, ?1, ?1)",
            [now],
        )
        .unwrap();
        assert!(conn
            .execute(
                "INSERT INTO habit_logs (habit_id, log_date, count, completed, created_at, updated_at) VALUES ('h1', '2026-12-25', 2, 1, ?1, ?1)",
                [now],
            )
            .is_err());
    }

    #[test]
    fn concurrent_cold_open_shares_device_id_and_migrates_once() {
        let dir = std::env::temp_dir().join(format!("faro-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("concurrent.db");
        let thread_count = 8;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(thread_count));

        let handles: Vec<_> = (0..thread_count)
            .map(|_| {
                let path = db_path.clone();
                let b = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    b.wait();
                    let db = FaroDb::open(&path).expect("concurrent FaroDb::open should succeed");
                    assert_eq!(db.journal_mode().unwrap().to_lowercase(), "wal");
                    assert!(db.foreign_keys_enabled().unwrap());
                    db.device_id().to_string()
                })
            })
            .collect();

        let ids: Vec<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let first = &ids[0];
        assert_eq!(uuid::Uuid::parse_str(first).unwrap().get_version_num(), 7);
        assert!(ids.iter().all(|id| id == first), "divergent device_ids: {ids:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrades_v1_database_to_v2_idempotently() {
        let dir = std::env::temp_dir().join(format!("faro-v1-upgrade-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("faro.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(BOOTSTRAP_META_SQL).unwrap();
            conn.execute_batch(INIT_SQL).unwrap();
            let now = 1_700_000_000_000_i64;
            conn.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES ('schema_version', '1', ?1, ?1, NULL)",
                [now],
            )
            .unwrap();
        }

        let db = FaroDb::open(&db_path).unwrap();
        assert!(db.table_exists("reminder_fires").unwrap());
        let idx_exists: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_task_tags_tag'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx_exists, 1);
        let ver: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ver, "9");
        for table in [
            "sync_field_clocks",
            "sync_paired_devices",
            "sync_peers",
            "sync_tag_aliases",
            "wishes",
            "reward_ledger",
            "agent_memories",
            "brain_dump_queue",
        ] {
            assert!(db.table_exists(table).unwrap(), "missing table {table}");
        }
        drop(db);

        let db2 = FaroDb::open(&db_path).unwrap();
        assert!(db2.table_exists("reminder_fires").unwrap());
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrades_v2_database_to_v3_and_backfills_field_clocks_idempotently() {
        let dir = std::env::temp_dir().join(format!("faro-v2-upgrade-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("faro.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(BOOTSTRAP_META_SQL).unwrap();
            conn.execute_batch(INIT_SQL).unwrap();
            conn.execute_batch(MIGRATION_0002_SQL).unwrap();
            let now = 1_700_000_000_000_i64;
            conn.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES ('schema_version', '2', ?1, ?1, NULL)",
                [now],
            )
            .unwrap();
            // Seed out-of-order sync_ops including an equal-HLC tie to verify deterministic backfill.
            conn.execute(
                "INSERT INTO sync_ops (op_id, device_id, entity_type, entity_id, patch_json, hlc_ts)
                 VALUES ('op-1', 'dev-a', 'task', 't1', '{\"title\":\"old\",\"notes_md\":\"from-a\"}', 100)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sync_ops (op_id, device_id, entity_type, entity_id, patch_json, hlc_ts)
                 VALUES ('op-2', 'dev-b', 'task', 't1', '{\"title\":\"tie-win\"}', 200)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO sync_ops (op_id, device_id, entity_type, entity_id, patch_json, hlc_ts)
                 VALUES ('op-3', 'dev-a', 'task', 't1', '{\"title\":\"tie-lose\",\"priority\":2}', 200)",
                [],
            )
            .unwrap();
        }

        let db = FaroDb::open(&db_path).unwrap();
        for table in [
            "sync_field_clocks",
            "sync_paired_devices",
            "sync_peers",
            "sync_tag_aliases",
        ] {
            assert!(db.table_exists(table).unwrap(), "missing table {table}");
        }
        let idx_exists: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_sync_ops_device_hlc'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx_exists, 1);

        let ver: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ver, "9");

        let read_clock = |field: &str| -> (i64, String) {
            db.conn()
                .query_row(
                    "SELECT hlc_ts, device_id FROM sync_field_clocks
                     WHERE entity_type = 'task' AND entity_id = 't1' AND field_name = ?1",
                    [field],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap()
        };
        assert_eq!(read_clock("title"), (200, "dev-b".to_string()));
        assert_eq!(read_clock("notes_md"), (100, "dev-a".to_string()));
        assert_eq!(read_clock("priority"), (200, "dev-a".to_string()));
        drop(db);

        // Re-opening is idempotent and preserves clocks.
        let db2 = FaroDb::open(&db_path).unwrap();
        let clock_count: i64 = db2
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_field_clocks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(clock_count, 3);
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrades_v3_database_to_v4_with_snooze_count_idempotently() {
        let dir = std::env::temp_dir().join(format!("faro-v3-upgrade-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("faro.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(BOOTSTRAP_META_SQL).unwrap();
            conn.execute_batch(INIT_SQL).unwrap();
            conn.execute_batch(MIGRATION_0002_SQL).unwrap();
            conn.execute_batch(MIGRATION_0003_SQL).unwrap();
            let now = 1_700_000_000_000_i64;
            conn.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES ('schema_version', '3', ?1, ?1, NULL)",
                [now],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO reminder_fires (
                    fire_key, task_id, occurrence_key, reminder_id,
                    fired_at, snooze_until, dismissed_at, updated_at
                 ) VALUES ('t1::2026-12-25::r1', 't1', '2026-12-25', 'r1', ?1, NULL, NULL, ?1)",
                [now],
            )
            .unwrap();
        }

        let db = FaroDb::open(&db_path).unwrap();
        let ver: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ver, "9");
        let snooze_count: i64 = db
            .conn()
            .query_row(
                "SELECT snooze_count FROM reminder_fires WHERE fire_key = 't1::2026-12-25::r1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(snooze_count, 0);
        db.conn()
            .execute(
                "UPDATE reminder_fires SET snooze_count = 2 WHERE fire_key = 't1::2026-12-25::r1'",
                [],
            )
            .unwrap();
        drop(db);

        // Re-opening must be idempotent and preserve existing snooze_count values.
        let db2 = FaroDb::open(&db_path).unwrap();
        let snooze_count_after: i64 = db2
            .conn()
            .query_row(
                "SELECT snooze_count FROM reminder_fires WHERE fire_key = 't1::2026-12-25::r1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(snooze_count_after, 2);
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrades_v4_database_to_v6_idempotently() {
        let dir = std::env::temp_dir().join(format!("faro-v4-upgrade-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("faro.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(BOOTSTRAP_META_SQL).unwrap();
            conn.execute_batch(INIT_SQL).unwrap();
            conn.execute_batch(MIGRATION_0002_SQL).unwrap();
            conn.execute_batch(MIGRATION_0003_SQL).unwrap();
            conn.execute_batch(MIGRATION_0004_SQL).unwrap();
            let now = 1_700_000_000_000_i64;
            conn.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES ('schema_version', '4', ?1, ?1, NULL)",
                [now],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO tasks (id, title, created_at, updated_at) VALUES ('t-legacy', 'Legacy Task', ?1, ?1)",
                [now],
            )
            .unwrap();
        }

        let db = FaroDb::open(&db_path).unwrap();
        let ver: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ver, "9");

        for table in ["wishes", "reward_ledger", "agent_memories", "brain_dump_queue"] {
            assert!(db.table_exists(table).unwrap(), "missing table {table}");
        }

        let (res_lvl, postpone_days, ice_broken, ice_broken_at, micro_step_0, prep_draft_md, waiting_reason): (
            String,
            i64,
            i64,
            Option<i64>,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = db
            .conn()
            .query_row(
                "SELECT resistance_level, postpone_days, ice_broken, ice_broken_at, micro_step_0, prep_draft_md, waiting_reason
                 FROM tasks WHERE id = 't-legacy'",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(res_lvl, "l1");
        assert_eq!(postpone_days, 0);
        assert_eq!(ice_broken, 0);
        assert_eq!(ice_broken_at, None);
        assert_eq!(micro_step_0, None);
        assert_eq!(prep_draft_md, None);
        assert_eq!(waiting_reason, None);
        let reminder_message: Option<String> = db
            .conn()
            .query_row(
                "SELECT reminder_message FROM tasks WHERE id = 't-legacy'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(reminder_message, None);

        db.conn()
            .execute(
                "UPDATE tasks SET resistance_level = 'l3', postpone_days = 2, ice_broken = 1, reminder_message = '带好证件' WHERE id = 't-legacy'",
                [],
            )
            .unwrap();
        drop(db);

        // Re-opening is idempotent and preserves anti-procrastination, memory, and reminder message column values.
        let db2 = FaroDb::open(&db_path).unwrap();
        let (res_lvl2, postpone2, ice2, rem_msg2): (String, i64, i64, Option<String>) = db2
            .conn()
            .query_row(
                "SELECT resistance_level, postpone_days, ice_broken, reminder_message FROM tasks WHERE id = 't-legacy'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(res_lvl2, "l3");
        assert_eq!(postpone2, 2);
        assert_eq!(ice2, 1);
        assert_eq!(rem_msg2.as_deref(), Some("带好证件"));
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrades_v7_database_to_v8_preserving_brain_dumps_and_adding_ai_proposals() {
        let dir = std::env::temp_dir().join(format!("faro-v7-upgrade-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("faro.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(BOOTSTRAP_META_SQL).unwrap();
            conn.execute_batch(INIT_SQL).unwrap();
            conn.execute_batch(MIGRATION_0002_SQL).unwrap();
            conn.execute_batch(MIGRATION_0003_SQL).unwrap();
            conn.execute_batch(MIGRATION_0004_SQL).unwrap();
            conn.execute_batch(MIGRATION_0005_SQL).unwrap();
            conn.execute_batch(MIGRATION_0006_SQL).unwrap();
            conn.execute_batch(MIGRATION_0007_SQL).unwrap();
            let now = 1_700_000_000_000_i64;
            conn.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES ('schema_version', '7', ?1, ?1, NULL)",
                [now],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO brain_dump_queue (id, raw_text, source, status, result_task_ids_json, created_at, updated_at, deleted_at)
                 VALUES ('d-pending', 'pending dump', 'quick_capture', 'pending', NULL, ?1, ?1, NULL),
                        ('d-processed', 'processed dump', 'mcp', 'processed', '[\"t1\"]', ?1, ?1, NULL),
                        ('d-dismissed', 'dismissed dump', 'quick_capture', 'dismissed', NULL, ?1, ?1, NULL)",
                [now],
            )
            .unwrap();
        }

        let db = FaroDb::open(&db_path).unwrap();
        let ver: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ver, "9");
        assert!(db.table_exists("ai_proposals").unwrap());

        let preserved: Vec<(String, String, String)> = {
            let conn = db.conn();
            let mut stmt = conn
                .prepare("SELECT id, kind, status FROM brain_dump_queue ORDER BY id ASC")
                .unwrap();
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        };
        assert_eq!(
            preserved,
            vec![
                ("d-dismissed".to_string(), "dump".to_string(), "dismissed".to_string()),
                ("d-pending".to_string(), "dump".to_string(), "pending".to_string()),
                ("d-processed".to_string(), "dump".to_string(), "processed".to_string()),
            ]
        );

        let now = 1_700_000_001_000_i64;
        for (id, status) in [
            ("r-claimed", "claimed"),
            ("r-done", "done"),
            ("r-cancelled", "cancelled"),
        ] {
            db.conn()
                .execute(
                    "INSERT INTO brain_dump_queue (id, raw_text, source, kind, status, created_at, updated_at)
                     VALUES (?1, 'req text', 'ai_hub', 'request', ?2, ?3, ?3)",
                    params![id, status, now],
                )
                .unwrap();
        }
        drop(db);

        // Re-opening is idempotent and keeps both dumps and requests intact.
        let db2 = FaroDb::open(&db_path).unwrap();
        let total: i64 = db2
            .conn()
            .query_row("SELECT COUNT(*) FROM brain_dump_queue", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total, 6);
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
