use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};

pub const DEFAULT_MIN_PERSIST_SEC: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusMode {
    Countdown,
    Countup,
}

impl FocusMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Countdown => "countdown",
            Self::Countup => "countup",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "countdown" => Ok(Self::Countdown),
            "countup" => Ok(Self::Countup),
            _ => Err(FaroError::Validation(format!(
                "invalid focus mode: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusSession {
    pub id: String,
    pub task_id: Option<String>,
    pub title: String,
    pub mode: FocusMode,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub duration_sec: Option<i64>,
    pub note: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskFocusStat {
    pub task_id: Option<String>,
    pub title: String,
    pub session_count: u64,
    pub total_duration_sec: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusStats {
    pub session_count: u64,
    pub total_duration_sec: i64,
    pub countdown_duration_sec: i64,
    pub countup_duration_sec: i64,
    pub by_task: Vec<TaskFocusStat>,
}

pub struct FocusRepo;

impl FocusRepo {
    pub fn start(
        db: &FaroDb,
        task_id: Option<&str>,
        title: &str,
        mode: FocusMode,
        started_at_ms: i64,
    ) -> Result<FocusSession> {
        db.with_immediate_tx(|tx| Self::start_in_tx(db, tx, task_id, title, mode, started_at_ms))
    }

    pub fn start_in_tx(
        db: &FaroDb,
        tx: &Transaction<'_>,
        task_id: Option<&str>,
        title: &str,
        mode: FocusMode,
        started_at_ms: i64,
    ) -> Result<FocusSession> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err(FaroError::Validation(
                "focus session title cannot be empty".into(),
            ));
        }

        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();

        if let Some(tid) = task_id {
            ensure_active_task(tx, tid)?;
        }
        let hlc = db.next_hlc();

        tx.execute(
            "INSERT INTO focus_sessions (
                id, task_id, title, mode, started_at, ended_at, duration_sec, note,
                created_at, updated_at, deleted_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, NULL, ?6, ?6, NULL)",
            params![id, task_id, trimmed, mode.as_str(), started_at_ms, now],
        )?;

        let patch = json!({
            "id": id,
            "task_id": task_id,
            "title": trimmed,
            "mode": mode.as_str(),
            "started_at": started_at_ms,
            "ended_at": Value::Null,
            "duration_sec": Value::Null,
            "note": Value::Null,
            "created_at": now,
            "updated_at": now,
            "deleted_at": Value::Null,
        })
        .to_string();
        FaroDb::record_sync_op(tx, db.device_id(), hlc, "focus_session", &id, &patch)?;

        Ok(FocusSession {
            id,
            task_id: task_id.map(str::to_string),
            title: trimmed.to_string(),
            mode,
            started_at: started_at_ms,
            ended_at: None,
            duration_sec: None,
            note: None,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        })
    }

    pub fn switch_mode(db: &FaroDb, session_id: &str, mode: FocusMode) -> Result<FocusSession> {
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            let mut session = fetch_session_row(tx, session_id)?;
            if session.deleted_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot switch mode on deleted focus session {session_id}"
                )));
            }
            if session.ended_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot switch mode on finished focus session {session_id}"
                )));
            }
            if session.mode == mode {
                return Ok(session);
            }

            let hlc = db.next_hlc();
            session.mode = mode;
            session.updated_at = now;

            tx.execute(
                "UPDATE focus_sessions SET mode = ?1, updated_at = ?2 WHERE id = ?3",
                params![mode.as_str(), now, session_id],
            )?;
            let patch = json!({
                "mode": mode.as_str(),
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, db.device_id(), hlc, "focus_session", session_id, &patch)?;

            Ok(session)
        })
    }

    pub fn finish(
        db: &FaroDb,
        session_id: &str,
        ended_at_ms: i64,
        min_persist_sec: u32,
        note: Option<&str>,
    ) -> Result<Option<FocusSession>> {
        db.with_immediate_tx(|tx| {
            Self::finish_in_tx(db, tx, session_id, ended_at_ms, min_persist_sec, note)
        })
    }

    pub fn finish_in_tx(
        db: &FaroDb,
        tx: &Transaction<'_>,
        session_id: &str,
        ended_at_ms: i64,
        min_persist_sec: u32,
        note: Option<&str>,
    ) -> Result<Option<FocusSession>> {
        let now = Utc::now().timestamp_millis();
        let mut session = fetch_session_row(tx, session_id)?;
        if session.deleted_at.is_some() {
            return Err(FaroError::Validation(format!(
                "cannot finish deleted focus session {session_id}"
            )));
        }
        if session.ended_at.is_some() {
            return Err(FaroError::Validation(format!(
                "focus session {session_id} is already finished"
            )));
        }
        if ended_at_ms < session.started_at {
            return Err(FaroError::Validation(format!(
                "ended_at ({ended_at_ms}) cannot be before started_at ({})",
                session.started_at
            )));
        }

        let duration_sec = (ended_at_ms - session.started_at) / 1000;
        let hlc = db.next_hlc();

        if duration_sec < i64::from(min_persist_sec) {
            tx.execute(
                "UPDATE focus_sessions SET deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
                params![hlc, now, session_id],
            )?;
            let patch = json!({
                "deleted_at": hlc,
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(
                tx,
                db.device_id(),
                hlc,
                "focus_session",
                session_id,
                &patch,
            )?;
            return Ok(None);
        }

        session.ended_at = Some(ended_at_ms);
        session.duration_sec = Some(duration_sec);
        session.note = note.map(str::to_string);
        session.updated_at = now;

        tx.execute(
            "UPDATE focus_sessions
             SET ended_at = ?1, duration_sec = ?2, note = ?3, updated_at = ?4
             WHERE id = ?5",
            params![ended_at_ms, duration_sec, note, now, session_id],
        )?;
        let patch = json!({
            "ended_at": ended_at_ms,
            "duration_sec": duration_sec,
            "note": note,
            "updated_at": now,
        })
        .to_string();
        FaroDb::record_sync_op(tx, db.device_id(), hlc, "focus_session", session_id, &patch)?;

        Ok(Some(session))
    }

    pub fn list_range(db: &FaroDb, from_ms: i64, to_ms: i64) -> Result<Vec<FocusSession>> {
        let conn = db.conn();
        Self::list_range_with_conn(&conn, from_ms, to_ms)
    }

    pub(crate) fn list_range_with_conn(
        conn: &Connection,
        from_ms: i64,
        to_ms: i64,
    ) -> Result<Vec<FocusSession>> {
        if to_ms < from_ms {
            return Err(FaroError::Validation(format!(
                "to_ms ({to_ms}) cannot be before from_ms ({from_ms})"
            )));
        }
        if to_ms == from_ms {
            return Ok(Vec::new());
        }

        let mut stmt = conn.prepare(
            "SELECT id, task_id, title, mode, started_at, ended_at, duration_sec, note,
                    created_at, updated_at, deleted_at
             FROM focus_sessions
             WHERE deleted_at IS NULL
               AND ended_at IS NOT NULL
               AND started_at < ?2
               AND ended_at > ?1
             ORDER BY started_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map(params![from_ms, to_ms], map_session_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().collect()
    }

    pub fn stats(db: &FaroDb, from_ms: i64, to_ms: i64) -> Result<FocusStats> {
        if to_ms < from_ms {
            return Err(FaroError::Validation(format!(
                "to_ms ({to_ms}) cannot be before from_ms ({from_ms})"
            )));
        }
        if to_ms == from_ms {
            return Ok(FocusStats::default());
        }

        let conn = db.conn();
        let mut stmt = conn.prepare(
            "SELECT f.task_id, COALESCE(t.title, f.title), f.mode, f.started_at, f.ended_at
             FROM focus_sessions f
             LEFT JOIN tasks t ON t.id = f.task_id
             WHERE f.deleted_at IS NULL
               AND f.ended_at IS NOT NULL
               AND f.started_at < ?2
               AND f.ended_at > ?1
             ORDER BY f.started_at ASC, f.id ASC",
        )?;
        let rows = stmt
            .query_map(params![from_ms, to_ms], |row| {
                let task_id: Option<String> = row.get(0)?;
                let title: String = row.get(1)?;
                let mode_raw: String = row.get(2)?;
                let started_at: i64 = row.get(3)?;
                let ended_at: i64 = row.get(4)?;
                Ok(FocusMode::parse(&mode_raw).map(|mode| (task_id, title, mode, started_at, ended_at)))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut stats = FocusStats::default();
        let mut task_map: HashMap<Option<String>, TaskFocusStat> = HashMap::new();

        for row in rows {
            let (task_id, resolved_title, mode, started_at, ended_at) = row?;
            let clamped_start = started_at.max(from_ms);
            let clamped_end = ended_at.min(to_ms);
            let overlap_sec = (clamped_end - clamped_start).max(0) / 1000;

            stats.session_count += 1;
            stats.total_duration_sec += overlap_sec;
            match mode {
                FocusMode::Countdown => stats.countdown_duration_sec += overlap_sec,
                FocusMode::Countup => stats.countup_duration_sec += overlap_sec,
            }

            let entry = task_map
                .entry(task_id.clone())
                .or_insert_with(|| TaskFocusStat {
                    task_id,
                    title: resolved_title,
                    session_count: 0,
                    total_duration_sec: 0,
                });
            entry.session_count += 1;
            entry.total_duration_sec += overlap_sec;
        }

        let mut by_task: Vec<TaskFocusStat> = task_map.into_values().collect();
        by_task.sort_by(|a, b| {
            b.total_duration_sec
                .cmp(&a.total_duration_sec)
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.task_id.cmp(&b.task_id))
        });
        stats.by_task = by_task;

        Ok(stats)
    }
}

fn ensure_active_task(tx: &Transaction<'_>, task_id: &str) -> Result<()> {
    let deleted_at: Option<Option<i64>> = tx
        .query_row(
            "SELECT deleted_at FROM tasks WHERE id = ?1",
            [task_id],
            |row| row.get(0),
        )
        .optional()?;
    match deleted_at {
        Some(None) => Ok(()),
        Some(Some(_)) => Err(FaroError::Validation(format!("task {task_id} is deleted"))),
        None => Err(FaroError::NotFound(format!("task {task_id}"))),
    }
}

fn fetch_session_row(tx: &Transaction<'_>, id: &str) -> Result<FocusSession> {
    let row = tx
        .query_row(
            "SELECT id, task_id, title, mode, started_at, ended_at, duration_sec, note,
                    created_at, updated_at, deleted_at
             FROM focus_sessions
             WHERE id = ?1",
            [id],
            map_session_row,
        )
        .optional()?;
    match row {
        Some(res) => res,
        None => Err(FaroError::NotFound(format!("focus session {id}"))),
    }
}

fn map_session_row(row: &Row<'_>) -> rusqlite::Result<Result<FocusSession>> {
    let mode_raw: String = row.get(3)?;
    let res = (|| -> Result<FocusSession> {
        Ok(FocusSession {
            id: row.get(0)?,
            task_id: row.get(1)?,
            title: row.get(2)?,
            mode: FocusMode::parse(&mode_raw)?,
            started_at: row.get(4)?,
            ended_at: row.get(5)?,
            duration_sec: row.get(6)?,
            note: row.get(7)?,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
            deleted_at: row.get(10)?,
        })
    })();
    Ok(res)
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::{CreateTaskInput, FaroDb, FaroError, TaskRepo, UpdateTaskInput};

    fn utc_ms(y: i32, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        Utc.with_ymd_and_hms(y, m, d, hh, mm, ss)
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn cross_midnight_focus_session_appears_on_both_days_and_filters_sub_minute_sessions() {
        let db = FaroDb::open_in_memory().unwrap();
        let task = TaskRepo::create(&db, CreateTaskInput::title("Deep Work")).unwrap();

        let start = utc_ms(2026, 12, 25, 23, 40, 0);
        let end = utc_ms(2026, 12, 26, 0, 25, 0);

        let started = FocusRepo::start(
            &db,
            Some(&task.id),
            "Write core engine",
            FocusMode::Countdown,
            start,
        )
        .unwrap();
        assert_eq!(uuid::Uuid::parse_str(&started.id).unwrap().get_version_num(), 7);
        assert_eq!(started.mode, FocusMode::Countdown);
        assert!(started.ended_at.is_none());

        let switched = FocusRepo::switch_mode(&db, &started.id, FocusMode::Countup).unwrap();
        assert_eq!(switched.mode, FocusMode::Countup);

        let finished = FocusRepo::finish(
            &db,
            &started.id,
            end,
            DEFAULT_MIN_PERSIST_SEC,
            Some("Flow state"),
        )
        .unwrap()
        .expect("45-minute session must persist");
        assert_eq!(finished.duration_sec, Some(2700));
        assert_eq!(finished.ended_at, Some(end));
        assert_eq!(finished.mode, FocusMode::Countup);
        assert_eq!(finished.note.as_deref(), Some("Flow state"));

        let dec25_from = utc_ms(2026, 12, 25, 0, 0, 0);
        let dec26_from = utc_ms(2026, 12, 26, 0, 0, 0);
        let dec27_from = utc_ms(2026, 12, 27, 0, 0, 0);

        let dec25 = FocusRepo::list_range(&db, dec25_from, dec26_from).unwrap();
        let dec26 = FocusRepo::list_range(&db, dec26_from, dec27_from).unwrap();
        assert_eq!(dec25.len(), 1);
        assert_eq!(dec26.len(), 1);
        assert_eq!(dec25[0].id, finished.id);
        assert_eq!(dec26[0].id, finished.id);
        assert_eq!(dec25[0].duration_sec, Some(2700));
        assert_eq!(dec26[0].duration_sec, Some(2700));

        // Stats clamp overlap to requested range so Dec 25 (20m) + Dec 26 (25m) == 2700s (no double-counting).
        let dec25_stats = FocusRepo::stats(&db, dec25_from, dec26_from).unwrap();
        let dec26_stats = FocusRepo::stats(&db, dec26_from, dec27_from).unwrap();
        assert_eq!(dec25_stats.session_count, 1);
        assert_eq!(dec25_stats.total_duration_sec, 1200);
        assert_eq!(dec25_stats.countup_duration_sec, 1200);
        assert_eq!(dec25_stats.countdown_duration_sec, 0);
        assert_eq!(dec26_stats.session_count, 1);
        assert_eq!(dec26_stats.total_duration_sec, 1500);
        assert_eq!(dec25_stats.total_duration_sec + dec26_stats.total_duration_sec, 2700);

        // Session lasting 30s with min_persist_sec=60 returns Ok(None) and is discarded.
        let short_start = utc_ms(2026, 12, 26, 10, 0, 0);
        let short = FocusRepo::start(&db, None, "Quick test", FocusMode::Countdown, short_start)
            .unwrap();
        let discarded = FocusRepo::finish(&db, &short.id, short_start + 30_000, 60, None).unwrap();
        assert!(discarded.is_none());

        let dec26_after = FocusRepo::list_range(&db, dec26_from, dec27_from).unwrap();
        assert_eq!(dec26_after.len(), 1);
        assert_eq!(dec26_after[0].id, finished.id);

        let active_count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM focus_sessions WHERE ended_at IS NULL AND deleted_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active_count, 0);

        // Discarded session cannot be switched or finished again.
        assert!(matches!(
            FocusRepo::switch_mode(&db, &short.id, FocusMode::Countup),
            Err(FaroError::Validation(_))
        ));
        assert!(matches!(
            FocusRepo::finish(&db, &short.id, short_start + 120_000, 60, None),
            Err(FaroError::Validation(_))
        ));
    }

    #[test]
    fn focus_stats_aggregates_modes_and_tasks_and_respects_boundaries() {
        let db = FaroDb::open_in_memory().unwrap();
        let task_a = TaskRepo::create(&db, CreateTaskInput::title("Task A")).unwrap();
        let task_b = TaskRepo::create(&db, CreateTaskInput::title("Task B")).unwrap();

        let s1_start = utc_ms(2026, 12, 25, 9, 0, 0);
        let s1 = FocusRepo::start(&db, Some(&task_a.id), "A1", FocusMode::Countdown, s1_start)
            .unwrap();
        FocusRepo::finish(&db, &s1.id, s1_start + 1500 * 1000, 60, None).unwrap();

        let s2_start = utc_ms(2026, 12, 25, 11, 0, 0);
        let s2 = FocusRepo::start(&db, Some(&task_a.id), "A2", FocusMode::Countup, s2_start)
            .unwrap();
        FocusRepo::finish(&db, &s2.id, s2_start + 900 * 1000, 60, None).unwrap();

        let s3_start = utc_ms(2026, 12, 25, 14, 0, 0);
        let s3 = FocusRepo::start(&db, Some(&task_b.id), "B1", FocusMode::Countdown, s3_start)
            .unwrap();
        FocusRepo::finish(&db, &s3.id, s3_start + 1800 * 1000, 60, None).unwrap();

        // Session ending exactly at midnight 2026-12-26 00:00 belongs only to Dec 25, not Dec 26.
        let boundary_start = utc_ms(2026, 12, 25, 23, 0, 0);
        let boundary_end = utc_ms(2026, 12, 26, 0, 0, 0);
        let s4 = FocusRepo::start(&db, None, "Free flow", FocusMode::Countup, boundary_start)
            .unwrap();
        FocusRepo::finish(&db, &s4.id, boundary_end, 60, None).unwrap();

        let dec25_from = utc_ms(2026, 12, 25, 0, 0, 0);
        let dec26_from = utc_ms(2026, 12, 26, 0, 0, 0);
        let dec27_from = utc_ms(2026, 12, 27, 0, 0, 0);

        let dec26 = FocusRepo::list_range(&db, dec26_from, dec27_from).unwrap();
        assert!(dec26.is_empty());

        let stats = FocusRepo::stats(&db, dec25_from, dec26_from).unwrap();
        assert_eq!(stats.session_count, 4);
        assert_eq!(stats.total_duration_sec, 1500 + 900 + 1800 + 3600);
        assert_eq!(stats.countdown_duration_sec, 1500 + 1800);
        assert_eq!(stats.countup_duration_sec, 900 + 3600);
        assert_eq!(stats.by_task.len(), 3);
        assert_eq!(stats.by_task[0].task_id, None);
        assert_eq!(stats.by_task[0].title, "Free flow");
        assert_eq!(stats.by_task[0].total_duration_sec, 3600);
        assert_eq!(stats.by_task[1].task_id.as_deref(), Some(task_a.id.as_str()));
        assert_eq!(stats.by_task[1].title, "Task A");
        assert_eq!(stats.by_task[1].session_count, 2);
        assert_eq!(stats.by_task[1].total_duration_sec, 2400);
        assert_eq!(stats.by_task[2].task_id.as_deref(), Some(task_b.id.as_str()));
        assert_eq!(stats.by_task[2].title, "Task B");
        assert_eq!(stats.by_task[2].total_duration_sec, 1800);

        // Renaming the linked task updates TaskFocusStat.title in stats().
        TaskRepo::update(
            &db,
            &task_a.id,
            UpdateTaskInput {
                title: Some("Task A Renamed".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let renamed_stats = FocusRepo::stats(&db, dec25_from, dec26_from).unwrap();
        assert_eq!(
            renamed_stats.by_task[1].task_id.as_deref(),
            Some(task_a.id.as_str())
        );
        assert_eq!(renamed_stats.by_task[1].title, "Task A Renamed");
    }

    #[test]
    fn focus_validation_and_sync_ops() {
        let db = FaroDb::open_in_memory().unwrap();
        let t0 = utc_ms(2026, 12, 25, 10, 0, 0);

        assert!(matches!(
            FocusRepo::start(&db, None, "   ", FocusMode::Countdown, t0),
            Err(FaroError::Validation(_))
        ));
        assert!(matches!(
            FocusRepo::start(&db, Some("missing"), "Work", FocusMode::Countdown, t0),
            Err(FaroError::NotFound(_))
        ));

        let session = FocusRepo::start(&db, None, "Sprint", FocusMode::Countdown, t0).unwrap();
        assert!(matches!(
            FocusRepo::finish(&db, &session.id, t0 - 1, 60, None),
            Err(FaroError::Validation(_))
        ));

        // Same-mode switch is a no-op (no extra sync_op).
        let ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        FocusRepo::switch_mode(&db, &session.id, FocusMode::Countdown).unwrap();
        let ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops_after, ops_before);

        FocusRepo::finish(&db, &session.id, t0 + 120_000, 60, None).unwrap();
        assert!(matches!(
            FocusRepo::finish(&db, &session.id, t0 + 240_000, 60, None),
            Err(FaroError::Validation(_))
        ));
        assert!(matches!(
            FocusRepo::switch_mode(&db, &session.id, FocusMode::Countup),
            Err(FaroError::Validation(_))
        ));
        assert!(matches!(
            FocusRepo::list_range(&db, t0 + 100, t0),
            Err(FaroError::Validation(_))
        ));

        // 2 sync_ops: start + finish
        let total_ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total_ops, 2);
    }
}
