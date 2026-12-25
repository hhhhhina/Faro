use std::collections::HashMap;

use chrono::{NaiveTime, Utc};
use chrono_tz::Tz;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::models::{ReminderMode, TaskFilter};
use crate::planning::conflicts::{ms_to_local_date, parse_hhmm, parse_tz, resolve_local_dt_ms};
use crate::recurrence::{HolidayCalendar, OccurrenceStatus, RecurrenceEngine};
use crate::repo::TaskRepo;

const MS_PER_MINUTE: i64 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueReminder {
    pub fire_key: String,
    pub task_id: String,
    pub occurrence_key: String,
    pub reminder_id: String,
    pub title: String,
    pub mode: ReminderMode,
    pub fire_at_ms: i64,
    pub start_at: Option<i64>,
    pub start_date: Option<String>,
    pub is_all_day: bool,
}

struct FireState {
    fired_at: Option<i64>,
    snooze_until: Option<i64>,
    dismissed_at: Option<i64>,
}

pub struct ReminderScheduler;

impl ReminderScheduler {
    pub fn poll_due(
        db: &DidaDb,
        cal: &HolidayCalendar,
        now_ms: i64,
        lookback_ms: i64,
        tz: &str,
    ) -> Result<Vec<DueReminder>> {
        if lookback_ms < 0 {
            return Err(DidaError::Validation(
                "lookback_ms cannot be negative".into(),
            ));
        }
        let zone = parse_tz(tz)?;
        let window_start = now_ms.saturating_sub(lookback_ms);
        let today = ms_to_local_date(now_ms, zone);
        let from_date = today.pred_opt().unwrap_or(today);
        let to_date = today.succ_opt().unwrap_or(today);

        let conn = db.conn();
        let tasks = TaskRepo::list_with_conn(
            &conn,
            TaskFilter {
                include_done: false,
                include_deleted: false,
                ..Default::default()
            },
        )?;
        let fires = load_fire_states(&conn)?;

        let mut due = Vec::new();
        for task in tasks {
            if task.reminders.is_empty() {
                continue;
            }
            let task_zone = task
                .timezone
                .as_deref()
                .and_then(|s| s.parse::<Tz>().ok())
                .unwrap_or(zone);

            let occurrences = RecurrenceEngine::project_occurrences_with_conn(
                &conn, &task, from_date, to_date, cal,
            )?;
            for occ in occurrences {
                if occ.status != OccurrenceStatus::Todo {
                    continue;
                }
                let start_date_str = occ.start_date.format("%Y-%m-%d").to_string();

                for reminder in &task.reminders {
                    if reminder.deleted_at.is_some() {
                        continue;
                    }
                    let offset_ms = reminder
                        .offset_minutes
                        .unwrap_or(0)
                        .saturating_mul(MS_PER_MINUTE);
                    let scheduled_fire_at_ms =
                        if let Some(fixed_time) = reminder.effective_fixed_time(task.is_all_day) {
                            let (hour, minute) = parse_hhmm("reminder fixed_time", fixed_time)?;
                            let time = NaiveTime::from_hms_opt(hour, minute, 0).ok_or_else(|| {
                                DidaError::Validation(format!(
                                    "invalid reminder fixed_time '{fixed_time}'"
                                ))
                            })?;
                            resolve_local_dt_ms(occ.start_date, time, task_zone)
                                .saturating_add(offset_ms)
                        } else if let Some(start_at) = occ.start_at {
                            start_at.saturating_add(offset_ms)
                        } else {
                            continue;
                        };

                    let fire_key =
                        format!("{}::{}::{}", task.id, occ.occurrence_key, reminder.id);
                    let effective_fire_at_ms = match fires.get(&fire_key) {
                        Some(state) if state.dismissed_at.is_some() => continue,
                        Some(state) if state.snooze_until.is_some() => {
                            let snooze_until = state.snooze_until.expect("checked is_some");
                            if now_ms < snooze_until {
                                continue;
                            }
                            snooze_until
                        }
                        Some(state) if state.fired_at.is_some() => continue,
                        _ => {
                            if scheduled_fire_at_ms < window_start || scheduled_fire_at_ms > now_ms {
                                continue;
                            }
                            scheduled_fire_at_ms
                        }
                    };

                    due.push(DueReminder {
                        fire_key,
                        task_id: task.id.clone(),
                        occurrence_key: occ.occurrence_key.clone(),
                        reminder_id: reminder.id.clone(),
                        title: task.title.clone(),
                        mode: reminder.mode,
                        fire_at_ms: effective_fire_at_ms,
                        start_at: occ.start_at,
                        start_date: Some(start_date_str.clone()),
                        is_all_day: task.is_all_day,
                    });
                }
            }
        }

        due.sort_by(|a, b| {
            a.fire_at_ms
                .cmp(&b.fire_at_ms)
                .then_with(|| a.fire_key.cmp(&b.fire_key))
        });
        Ok(due)
    }

    pub fn mark_fired(
        db: &DidaDb,
        fire_key: &str,
        task_id: &str,
        occurrence_key: &str,
        reminder_id: &str,
        fired_at_ms: i64,
    ) -> Result<()> {
        validate_fire_identity(fire_key, task_id, occurrence_key, reminder_id)?;
        // Device-local only: never allocate HLC or insert into sync_ops.
        db.conn().execute(
            "INSERT INTO reminder_fires (
                fire_key, task_id, occurrence_key, reminder_id,
                fired_at, snooze_until, dismissed_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, ?5)
             ON CONFLICT(fire_key) DO UPDATE SET
                fired_at = excluded.fired_at,
                snooze_until = NULL,
                updated_at = excluded.updated_at",
            params![fire_key, task_id, occurrence_key, reminder_id, fired_at_ms],
        )?;
        Ok(())
    }

    pub fn snooze(
        db: &DidaDb,
        fire_key: &str,
        task_id: &str,
        occurrence_key: &str,
        reminder_id: &str,
        snooze_until_ms: i64,
    ) -> Result<()> {
        validate_fire_identity(fire_key, task_id, occurrence_key, reminder_id)?;
        let updated_at = Utc::now().timestamp_millis();
        // Device-local only: never allocate HLC or insert into sync_ops.
        db.conn().execute(
            "INSERT INTO reminder_fires (
                fire_key, task_id, occurrence_key, reminder_id,
                fired_at, snooze_until, dismissed_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, NULL, ?5, NULL, ?6)
             ON CONFLICT(fire_key) DO UPDATE SET
                fired_at = CASE WHEN reminder_fires.dismissed_at IS NULL THEN NULL ELSE reminder_fires.fired_at END,
                snooze_until = CASE WHEN reminder_fires.dismissed_at IS NULL THEN excluded.snooze_until ELSE NULL END,
                updated_at = excluded.updated_at",
            params![
                fire_key,
                task_id,
                occurrence_key,
                reminder_id,
                snooze_until_ms,
                updated_at
            ],
        )?;
        Ok(())
    }

    pub fn dismiss(
        db: &DidaDb,
        fire_key: &str,
        task_id: &str,
        occurrence_key: &str,
        reminder_id: &str,
        dismissed_at_ms: i64,
    ) -> Result<()> {
        validate_fire_identity(fire_key, task_id, occurrence_key, reminder_id)?;
        // Device-local only: never allocate HLC or insert into sync_ops.
        db.conn().execute(
            "INSERT INTO reminder_fires (
                fire_key, task_id, occurrence_key, reminder_id,
                fired_at, snooze_until, dismissed_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, NULL, NULL, ?5, ?5)
             ON CONFLICT(fire_key) DO UPDATE SET
                dismissed_at = excluded.dismissed_at,
                snooze_until = NULL,
                updated_at = excluded.updated_at",
            params![
                fire_key,
                task_id,
                occurrence_key,
                reminder_id,
                dismissed_at_ms
            ],
        )?;
        Ok(())
    }
}

fn validate_fire_identity(
    fire_key: &str,
    task_id: &str,
    occurrence_key: &str,
    reminder_id: &str,
) -> Result<()> {
    if fire_key.trim().is_empty()
        || task_id.trim().is_empty()
        || occurrence_key.trim().is_empty()
        || reminder_id.trim().is_empty()
    {
        return Err(DidaError::Validation(
            "reminder fire identity fields cannot be empty".into(),
        ));
    }
    Ok(())
}

fn load_fire_states(conn: &Connection) -> Result<HashMap<String, FireState>> {
    let mut stmt = conn.prepare(
        "SELECT fire_key, fired_at, snooze_until, dismissed_at FROM reminder_fires",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                FireState {
                    fired_at: row.get(1)?,
                    snooze_until: row.get(2)?,
                    dismissed_at: row.get(3)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use chrono_tz::Asia::Shanghai;

    use super::*;
    use crate::{
        CreateTaskInput, DidaDb, RecurrenceEngine, RecurrenceRule, ReminderMode,
        TaskReminderInput, TaskRepo,
    };

    fn sh_ms(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        Shanghai
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .single()
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn reminder_scheduler_polls_timed_and_all_day_reminders_and_deduplicates_fires() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        // 1. All-day task with default fixed_time ("09:00")
        let all_day = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "All-day bill".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        // 2. Recurring timed task with offset_minutes = -15 (starts at 10:00 -> fires at 09:45)
        let timed = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Daily standup".into(),
                is_all_day: false,
                start_date: Some("2026-12-24".into()),
                start_at: Some(sh_ms(2026, 12, 24, 10, 0)),
                end_at: Some(sh_ms(2026, 12, 24, 10, 30)),
                timezone: Some("Asia/Shanghai".into()),
                recurrence_rule_json: Some(RecurrenceRule::Daily { interval: 1 }.to_json().unwrap()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(-15),
                    fixed_time: None,
                    mode: ReminderMode::Strong,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        // 3. Done task and skipped occurrence must never emit reminders
        let done_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Completed".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some("09:00".into()),
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::complete(&db, &done_task.id).unwrap();

        let skipped = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Skipped occ".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                timezone: Some("Asia/Shanghai".into()),
                recurrence_rule_json: Some(RecurrenceRule::Daily { interval: 1 }.to_json().unwrap()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some("09:00".into()),
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        RecurrenceEngine::skip_occurrence(&db, &skipped.id, "2026-12-25").unwrap();

        let sync_ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        let hlc_before = db.current_hlc();

        // At 08:59 -> nothing due
        let early = ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 8, 59),
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap();
        assert!(early.is_empty());

        // At 09:00 -> all-day default 09:00 reminder due
        let due_900 = ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 9, 0),
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap();
        assert_eq!(due_900.len(), 1);
        let r_all = &due_900[0];
        assert_eq!(r_all.task_id, all_day.id);
        assert_eq!(r_all.occurrence_key, "2026-12-25");
        assert_eq!(
            r_all.fire_key,
            format!("{}::2026-12-25::{}", all_day.id, all_day.reminders[0].id)
        );
        assert_eq!(r_all.fire_at_ms, sh_ms(2026, 12, 25, 9, 0));
        assert!(r_all.is_all_day);

        // mark_fired prevents re-poll
        ReminderScheduler::mark_fired(
            &db,
            &r_all.fire_key,
            &r_all.task_id,
            &r_all.occurrence_key,
            &r_all.reminder_id,
            sh_ms(2026, 12, 25, 9, 0),
        )
        .unwrap();
        assert!(ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 9, 5),
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap()
        .is_empty());

        // snooze hides until snooze_until_ms, then re-emits once
        let snooze_until = sh_ms(2026, 12, 25, 9, 15);
        ReminderScheduler::snooze(
            &db,
            &r_all.fire_key,
            &r_all.task_id,
            &r_all.occurrence_key,
            &r_all.reminder_id,
            snooze_until,
        )
        .unwrap();
        assert!(ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 9, 14),
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap()
        .is_empty());
        let re_emitted = ReminderScheduler::poll_due(
            &db,
            &cal,
            snooze_until,
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap();
        assert_eq!(re_emitted.len(), 1);
        assert_eq!(re_emitted[0].fire_key, r_all.fire_key);

        ReminderScheduler::mark_fired(
            &db,
            &r_all.fire_key,
            &r_all.task_id,
            &r_all.occurrence_key,
            &r_all.reminder_id,
            snooze_until,
        )
        .unwrap();
        assert!(ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 9, 16),
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap()
        .is_empty());

        // At 09:45 -> recurring timed task's 2026-12-25 occurrence fires (10:00 - 15m)
        let due_945 = ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 9, 45),
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap();
        assert_eq!(due_945.len(), 1);
        let r_timed = &due_945[0];
        assert_eq!(r_timed.task_id, timed.id);
        assert_eq!(r_timed.occurrence_key, "2026-12-25");
        assert_eq!(r_timed.mode, ReminderMode::Strong);
        assert_eq!(r_timed.fire_at_ms, sh_ms(2026, 12, 25, 9, 45));
        assert_eq!(r_timed.start_at, Some(sh_ms(2026, 12, 25, 10, 0)));
        assert!(!r_timed.is_all_day);

        // dismiss suppresses permanently (even if snooze is called afterwards)
        ReminderScheduler::dismiss(
            &db,
            &r_timed.fire_key,
            &r_timed.task_id,
            &r_timed.occurrence_key,
            &r_timed.reminder_id,
            sh_ms(2026, 12, 25, 9, 46),
        )
        .unwrap();
        ReminderScheduler::snooze(
            &db,
            &r_timed.fire_key,
            &r_timed.task_id,
            &r_timed.occurrence_key,
            &r_timed.reminder_id,
            sh_ms(2026, 12, 25, 9, 47),
        )
        .unwrap();
        assert!(ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 9, 50),
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap()
        .is_empty());

        // Device-local guarantee: zero sync_ops written and HLC unchanged
        let sync_ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops_after, sync_ops_before);
        assert_eq!(db.current_hlc(), hlc_before);
    }

    #[test]
    fn reminder_scheduler_handles_cross_midnight_offset_and_fixed_time_override() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        // Starts 00:10 on 2026-12-26 with offset -15m -> fires at 23:55 on 2026-12-25
        let midnight_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Midnight deploy".into(),
                is_all_day: false,
                start_date: Some("2026-12-26".into()),
                start_at: Some(sh_ms(2026, 12, 26, 0, 10)),
                end_at: Some(sh_ms(2026, 12, 26, 0, 30)),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(-15),
                    fixed_time: None,
                    mode: ReminderMode::Ongoing,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        let due = ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 23, 55),
            600_000,
            "Asia/Shanghai",
        )
        .unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].task_id, midnight_task.id);
        assert_eq!(due[0].fire_at_ms, sh_ms(2026, 12, 25, 23, 55));
        assert_eq!(due[0].mode, ReminderMode::Ongoing);
    }
}
