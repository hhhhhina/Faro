use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use uuid::Uuid;

use crate::error::Result;

const SCHEMA_VERSION: i64 = 1;
const INIT_SQL: &str = include_str!("migrations/0001_init.sql");
const BOOTSTRAP_META_SQL: &str = "
CREATE TABLE IF NOT EXISTS app_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);";

pub struct DidaDb {
    conn: Mutex<Connection>,
    device_id: String,
    hlc_clock: AtomicI64,
}

impl DidaDb {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        // Pragmas must run outside a transaction for foreign_keys and journal_mode to take effect.
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;

        let (device_id, max_hlc) = {
            let tx = conn.transaction()?;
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
            if current_version < SCHEMA_VERSION {
                tx.execute_batch(INIT_SQL)?;
                tx.execute(
                    "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                     VALUES ('schema_version', ?1, ?2, ?2, NULL)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at, deleted_at = NULL",
                    params![SCHEMA_VERSION.to_string(), now],
                )?;
            }

            let device_id = match tx
                .query_row(
                    "SELECT value FROM app_meta WHERE key = 'device_id' AND deleted_at IS NULL",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            {
                Some(existing) => existing,
                None => {
                    let generated = Uuid::now_v7().to_string();
                    tx.execute(
                        "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                         VALUES ('device_id', ?1, ?2, ?2, NULL)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at, deleted_at = NULL",
                        params![generated, now],
                    )?;
                    generated
                }
            };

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
        })
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn next_hlc(&self) -> i64 {
        let now = Utc::now().timestamp_millis();
        let mut current = self.hlc_clock.load(Ordering::Relaxed);
        loop {
            let next = if now > current { now } else { current + 1 };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_file_db_with_wal_foreign_keys_and_all_tables() {
        let dir = std::env::temp_dir().join(format!("dida-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("dida.db");
        let db = DidaDb::open(&db_path).unwrap();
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
        ] {
            assert!(db.table_exists(table).unwrap(), "missing table {table}");
        }
        // Re-opening runs migrations idempotently and preserves device_id
        let dev1 = db.device_id().to_string();
        assert!(uuid::Uuid::parse_str(&dev1).is_ok());
        assert_eq!(
            uuid::Uuid::parse_str(&dev1).unwrap().get_version_num(),
            7
        );
        drop(db);
        let db2 = DidaDb::open(&db_path).unwrap();
        assert_eq!(db2.device_id(), dev1);
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hlc_is_strictly_monotonic_and_sync_op_records_in_tx() {
        let db = DidaDb::open_in_memory().unwrap();
        let t1 = db.next_hlc();
        let t2 = db.next_hlc();
        assert!(t2 > t1);

        let mut conn = db.conn();
        let tx = conn.transaction().unwrap();
        DidaDb::record_sync_op(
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
        let dir = std::env::temp_dir().join(format!("dida-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("dida.db");
        let db = DidaDb::open(&db_path).unwrap();
        let future_hlc = db.next_hlc() + 60_000;

        {
            let mut conn = db.conn();
            let tx = conn.transaction().unwrap();
            DidaDb::record_sync_op(&tx, db.device_id(), future_hlc, "task", "rolled-back", "{}")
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
            DidaDb::record_sync_op(&tx, db.device_id(), future_hlc, "task", "committed", "{}")
                .unwrap();
            tx.commit().unwrap();
        }
        drop(db);

        let db2 = DidaDb::open(&db_path).unwrap();
        assert!(db2.next_hlc() > future_hlc);
        drop(db2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_enforces_foreign_keys_and_composite_primary_keys() {
        let db = DidaDb::open_in_memory().unwrap();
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
}
