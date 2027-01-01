use std::collections::HashMap;

use chrono::{NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::models::{Priority, ReminderMode, ResistanceLevel, TaskFilter};
use crate::planning::conflicts::{ms_to_local_date, parse_hhmm, parse_tz, resolve_local_dt_ms};
use crate::recurrence::{HolidayCalendar, OccurrenceStatus, RecurrenceEngine};
use crate::repo::TaskRepo;
use crate::settings::{
    render_reminder_text, DeviceReminderSettings, ReminderTemplateContext, SettingsRepo,
    DEVICE_REMINDER_SETTINGS_META_KEY,
};

const MS_PER_MINUTE: i64 = 60_000;
const MS_PER_DAY: i64 = 86_400_000;

pub const SNOOZE_PRESET_MINUTES: [i64; 4] = [10, 20, 30, 60];
pub const DEVICE_REMINDER_POLICY_META_KEY: &str = "device_reminder_policy";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceReminderPolicy {
    #[default]
    All,
    SoftOnly,
    Silent,
}

pub struct DeviceReminderPolicyRepo;

impl DeviceReminderPolicyRepo {
    pub fn load(db: &FaroDb) -> Result<DeviceReminderPolicy> {
        let raw: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [DEVICE_REMINDER_POLICY_META_KEY],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(json_str) => serde_json::from_str::<DeviceReminderPolicy>(&json_str).map_err(
                |err| {
                    FaroError::Validation(format!(
                        "corrupt {DEVICE_REMINDER_POLICY_META_KEY} metadata: {err}"
                    ))
                },
            ),
            None => Ok(DeviceReminderPolicy::All),
        }
    }

    pub fn save(db: &FaroDb, policy: DeviceReminderPolicy) -> Result<DeviceReminderPolicy> {
        let serialized = serde_json::to_string(&policy).map_err(|err| {
            FaroError::Validation(format!("failed to serialize device reminder policy: {err}"))
        })?;
        let now = Utc::now().timestamp_millis();
        // Device-local policy must never allocate HLC timestamps or write into sync_ops.
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![DEVICE_REMINDER_POLICY_META_KEY, serialized, now],
            )?;
            let existing_settings: Option<String> = tx
                .query_row(
                    "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                    [DEVICE_REMINDER_SETTINGS_META_KEY],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(raw_settings) = existing_settings {
                let mut parsed: DeviceReminderSettings = serde_json::from_str(&raw_settings)
                    .map_err(|err| {
                        FaroError::Validation(format!(
                            "corrupt {DEVICE_REMINDER_SETTINGS_META_KEY} metadata: {err}"
                        ))
                    })?;
                parsed.policy = policy;
                let updated_json = serde_json::to_string(&parsed).map_err(|err| {
                    FaroError::Validation(format!(
                        "failed to serialize device reminder settings: {err}"
                    ))
                })?;
                tx.execute(
                    "UPDATE app_meta SET value = ?1, updated_at = ?2 WHERE key = ?3",
                    params![updated_json, now, DEVICE_REMINDER_SETTINGS_META_KEY],
                )?;
            }
            Ok(policy)
        })
    }
}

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
    #[serde(default)]
    pub snooze_count: u32,
    #[serde(default)]
    pub escalated_strong: bool,
    #[serde(default)]
    pub reminder_message: Option<String>,
    #[serde(default)]
    pub list_name: Option<String>,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub resistance_level: ResistanceLevel,
    #[serde(default)]
    pub micro_step_0: Option<String>,
    #[serde(default)]
    pub rendered_title: String,
    #[serde(default)]
    pub rendered_body: String,
}

struct FireState {
    fired_at: Option<i64>,
    snooze_until: Option<i64>,
    dismissed_at: Option<i64>,
    snooze_count: u32,
}

fn resolve_effective_mode(
    base_mode: ReminderMode,
    snooze_count: u32,
    auto_escalate_on_snooze: bool,
) -> (ReminderMode, bool) {
    if auto_escalate_on_snooze && snooze_count >= 1 {
        (ReminderMode::Strong, true)
    } else {
        (base_mode, false)
    }
}

fn compute_scheduled_fire_at_ms(
    reminder: &crate::models::TaskReminder,
    occ: &crate::recurrence::ProjectedOccurrence,
    is_all_day: bool,
    default_all_day_time: &str,
    task_zone: Tz,
) -> Result<Option<i64>> {
    let offset_ms = reminder
        .offset_minutes
        .unwrap_or(0)
        .saturating_mul(MS_PER_MINUTE);
    let fixed_time = reminder.fixed_time.as_deref().or(if is_all_day {
        Some(default_all_day_time)
    } else {
        None
    });
    if let Some(fixed_time) = fixed_time {
        let (hour, minute) = parse_hhmm("reminder fixed_time", fixed_time)?;
        let time = NaiveTime::from_hms_opt(hour, minute, 0).ok_or_else(|| {
            FaroError::Validation(format!("invalid reminder fixed_time '{fixed_time}'"))
        })?;
        Ok(Some(
            resolve_local_dt_ms(occ.start_date, time, task_zone).saturating_add(offset_ms),
        ))
    } else if let Some(start_at) = occ.start_at {
        Ok(Some(start_at.saturating_add(offset_ms)))
    } else {
        Ok(None)
    }
}

fn collect_reminders_in_window(
    db: &FaroDb,
    cal: &HolidayCalendar,
    window_start: i64,
    window_end: i64,
    from_date: chrono::NaiveDate,
    to_date: chrono::NaiveDate,
    zone: Tz,
    is_upcoming_mode: bool,
) -> Result<Vec<DueReminder>> {
    let conn = db.conn();
    let prefs = SettingsRepo::load_preferences_with_conn(&conn)?;
    let list_names = load_list_names(&conn)?;
    let tasks = TaskRepo::list_with_conn(
        &conn,
        TaskFilter {
            include_done: false,
            include_deleted: false,
            ..Default::default()
        },
    )?;
    let fires = load_fire_states(&conn)?;

    let mut items = Vec::new();
    for task in tasks {
        if task.reminders.is_empty() {
            continue;
        }
        let task_zone = task
            .timezone
            .as_deref()
            .and_then(|s| s.parse::<Tz>().ok())
            .unwrap_or(zone);
        let list_name = task
            .list_id
            .as_deref()
            .and_then(|id| list_names.get(id))
            .cloned();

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
                let Some(scheduled_fire_at_ms) = compute_scheduled_fire_at_ms(
                    reminder,
                    &occ,
                    task.is_all_day,
                    &prefs.default_all_day_reminder_time,
                    task_zone,
                )?
                else {
                    continue;
                };

                let fire_key = format!("{}::{}::{}", task.id, occ.occurrence_key, reminder.id);
                let (effective_fire_at_ms, snooze_count) = match fires.get(&fire_key) {
                    Some(state) if state.dismissed_at.is_some() => continue,
                    Some(state) if state.snooze_until.is_some() => {
                        let snooze_until = state.snooze_until.expect("checked is_some");
                        if is_upcoming_mode {
                            if snooze_until < window_start || snooze_until > window_end {
                                continue;
                            }
                        } else if window_end < snooze_until {
                            continue;
                        }
                        (snooze_until, state.snooze_count)
                    }
                    Some(state) if state.fired_at.is_some() => continue,
                    state_opt => {
                        if scheduled_fire_at_ms < window_start || scheduled_fire_at_ms > window_end
                        {
                            continue;
                        }
                        (
                            scheduled_fire_at_ms,
                            state_opt.map_or(0, |s| s.snooze_count),
                        )
                    }
                };

                let (mode, escalated_strong) = resolve_effective_mode(
                    reminder.mode,
                    snooze_count,
                    prefs.reminder_auto_escalate_on_snooze,
                );
                let display_ts = occ.start_at.unwrap_or(effective_fire_at_ms);
                let time_label = Utc
                    .timestamp_millis_opt(display_ts)
                    .single()
                    .or_else(|| Utc.timestamp_millis_opt(scheduled_fire_at_ms).single())
                    .map(|dt| dt.with_timezone(&task_zone).format("%H:%M").to_string())
                    .unwrap_or_else(|| "--:--".to_string());
                let (rendered_title, rendered_body) = render_reminder_text(
                    &prefs,
                    &ReminderTemplateContext {
                        title: &task.title,
                        time_label: &time_label,
                        date_label: &start_date_str,
                        list_name: list_name.as_deref(),
                        priority: task.priority,
                        resistance_level: task.resistance_level,
                        micro_step_0: task.micro_step_0.as_deref(),
                        reminder_message: task.reminder_message.as_deref(),
                    },
                );
                items.push(DueReminder {
                    fire_key,
                    task_id: task.id.clone(),
                    occurrence_key: occ.occurrence_key.clone(),
                    reminder_id: reminder.id.clone(),
                    title: task.title.clone(),
                    mode,
                    fire_at_ms: effective_fire_at_ms,
                    start_at: occ.start_at,
                    start_date: Some(start_date_str.clone()),
                    is_all_day: task.is_all_day,
                    snooze_count,
                    escalated_strong,
                    reminder_message: task.reminder_message.clone(),
                    list_name: list_name.clone(),
                    priority: task.priority,
                    resistance_level: task.resistance_level,
                    micro_step_0: task.micro_step_0.clone(),
                    rendered_title,
                    rendered_body,
                });
            }
        }
    }

    items.sort_by(|a, b| {
        a.fire_at_ms
            .cmp(&b.fire_at_ms)
            .then_with(|| a.fire_key.cmp(&b.fire_key))
    });
    Ok(items)
}

pub struct ReminderScheduler;

impl ReminderScheduler {
    pub fn poll_due(
        db: &FaroDb,
        cal: &HolidayCalendar,
        now_ms: i64,
        lookback_ms: i64,
        tz: &str,
    ) -> Result<Vec<DueReminder>> {
        if lookback_ms < 0 {
            return Err(FaroError::Validation(
                "lookback_ms cannot be negative".into(),
            ));
        }
        let zone = parse_tz(tz)?;
        let window_start = now_ms.saturating_sub(lookback_ms);
        let start_date = ms_to_local_date(window_start, zone);
        let today = ms_to_local_date(now_ms, zone);
        let from_date = start_date.pred_opt().unwrap_or(start_date);
        let to_date = today.succ_opt().unwrap_or(today);
        collect_reminders_in_window(db, cal, window_start, now_ms, from_date, to_date, zone, false)
    }

    pub fn list_upcoming(
        db: &FaroDb,
        cal: &HolidayCalendar,
        now_ms: i64,
        horizon_ms: i64,
        tz: &str,
    ) -> Result<Vec<DueReminder>> {
        if horizon_ms < 0 {
            return Err(FaroError::Validation(
                "horizon_ms cannot be negative".into(),
            ));
        }
        let zone = parse_tz(tz)?;
        let window_end = now_ms.saturating_add(horizon_ms);
        let today = ms_to_local_date(now_ms, zone);
        let from_date = today.pred_opt().unwrap_or(today);
        let whole_days = horizon_ms / MS_PER_DAY;
        let ceil_days = whole_days.saturating_add(i64::from(horizon_ms % MS_PER_DAY > 0));
        let span_days = ceil_days.saturating_add(1).clamp(1, 3650);
        let to_date = today
            .checked_add_signed(chrono::Duration::days(span_days))
            .unwrap_or(chrono::NaiveDate::MAX);
        collect_reminders_in_window(db, cal, now_ms, window_end, from_date, to_date, zone, true)
    }

    pub fn mark_fired(
        db: &FaroDb,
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
        db: &FaroDb,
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
                fired_at, snooze_until, dismissed_at, snooze_count, updated_at
             ) VALUES (?1, ?2, ?3, ?4, NULL, ?5, NULL, 1, ?6)
             ON CONFLICT(fire_key) DO UPDATE SET
                fired_at = CASE WHEN reminder_fires.dismissed_at IS NULL THEN NULL ELSE reminder_fires.fired_at END,
                snooze_until = CASE WHEN reminder_fires.dismissed_at IS NULL THEN excluded.snooze_until ELSE NULL END,
                snooze_count = CASE WHEN reminder_fires.dismissed_at IS NULL THEN reminder_fires.snooze_count + 1 ELSE reminder_fires.snooze_count END,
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
        db: &FaroDb,
        fire_key: &str,
        task_id: &str,
        occurrence_key: &str,
        reminder_id: &str,
        dismissed_at_ms: i64,
    ) -> Result<()> {
        db.with_immediate_tx(|tx| {
            Self::dismiss_in_tx(
                tx,
                fire_key,
                task_id,
                occurrence_key,
                reminder_id,
                dismissed_at_ms,
            )
        })
    }

    pub fn dismiss_in_tx(
        tx: &Transaction<'_>,
        fire_key: &str,
        task_id: &str,
        occurrence_key: &str,
        reminder_id: &str,
        dismissed_at_ms: i64,
    ) -> Result<()> {
        validate_fire_identity(fire_key, task_id, occurrence_key, reminder_id)?;
        // Device-local only: never allocate HLC or insert into sync_ops.
        tx.execute(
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
        return Err(FaroError::Validation(
            "reminder fire identity fields cannot be empty".into(),
        ));
    }
    Ok(())
}

fn load_list_names(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT id, name FROM lists WHERE deleted_at IS NULL")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().collect())
}

fn load_fire_states(conn: &Connection) -> Result<HashMap<String, FireState>> {
    let mut stmt = conn.prepare(
        "SELECT fire_key, fired_at, snooze_until, dismissed_at, snooze_count FROM reminder_fires",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                FireState {
                    fired_at: row.get(1)?,
                    snooze_until: row.get(2)?,
                    dismissed_at: row.get(3)?,
                    snooze_count: u32::try_from(row.get::<_, i64>(4)?.max(0)).unwrap_or(u32::MAX),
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
        CreateTaskInput, FaroDb, RecurrenceEngine, RecurrenceRule, ReminderMode,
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
        let db = FaroDb::open_in_memory().unwrap();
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
        let db = FaroDb::open_in_memory().unwrap();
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

    #[test]
    fn snoozed_soft_reminder_escalates_to_strong_on_second_fire_and_persists_zero_sync_ops() {
        assert_eq!(SNOOZE_PRESET_MINUTES, [10, 20, 30, 60]);
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "吃药提醒".into(),
                is_all_day: false,
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 9, 15)),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        let sync_ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        let hlc_before = db.current_hlc();

        // 1st fire: Soft, snooze_count = 0, escalated_strong = false
        let fire_1 = ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 9, 0),
            60_000,
            "Asia/Shanghai",
        )
        .unwrap();
        assert_eq!(fire_1.len(), 1);
        let r1 = &fire_1[0];
        assert_eq!(r1.task_id, task.id);
        assert_eq!(r1.mode, ReminderMode::Soft);
        assert_eq!(r1.snooze_count, 0);
        assert!(!r1.escalated_strong);

        ReminderScheduler::mark_fired(
            &db,
            &r1.fire_key,
            &r1.task_id,
            &r1.occurrence_key,
            &r1.reminder_id,
            sh_ms(2026, 12, 25, 9, 0),
        )
        .unwrap();

        // 1st snooze (10m): next fire escalates to Strong, snooze_count = 1, escalated_strong = true
        let snooze_1 = sh_ms(2026, 12, 25, 9, 10);
        ReminderScheduler::snooze(
            &db,
            &r1.fire_key,
            &r1.task_id,
            &r1.occurrence_key,
            &r1.reminder_id,
            snooze_1,
        )
        .unwrap();
        let fire_2 = ReminderScheduler::poll_due(&db, &cal, snooze_1, 60_000, "Asia/Shanghai")
            .unwrap();
        assert_eq!(fire_2.len(), 1);
        assert_eq!(fire_2[0].mode, ReminderMode::Strong);
        assert_eq!(fire_2[0].snooze_count, 1);
        assert!(fire_2[0].escalated_strong);

        // 2nd snooze (20m): stays Strong, snooze_count = 2, escalated_strong = true
        let snooze_2 = sh_ms(2026, 12, 25, 9, 30);
        ReminderScheduler::snooze(
            &db,
            &r1.fire_key,
            &r1.task_id,
            &r1.occurrence_key,
            &r1.reminder_id,
            snooze_2,
        )
        .unwrap();
        let fire_3 = ReminderScheduler::poll_due(&db, &cal, snooze_2, 60_000, "Asia/Shanghai")
            .unwrap();
        assert_eq!(fire_3.len(), 1);
        assert_eq!(fire_3[0].mode, ReminderMode::Strong);
        assert_eq!(fire_3[0].snooze_count, 2);
        assert!(fire_3[0].escalated_strong);

        // dismiss suppresses permanently
        ReminderScheduler::dismiss(
            &db,
            &r1.fire_key,
            &r1.task_id,
            &r1.occurrence_key,
            &r1.reminder_id,
            sh_ms(2026, 12, 25, 9, 31),
        )
        .unwrap();
        assert!(ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 9, 35),
            600_000,
            "Asia/Shanghai",
        )
        .unwrap()
        .is_empty());

        let sync_ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops_after, sync_ops_before);
        assert_eq!(db.current_hlc(), hlc_before);
    }

    #[test]
    fn list_upcoming_returns_scheduled_and_snoozed_escalated_reminders_within_horizon() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let soft_snoozed = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "已推迟轻提醒".into(),
                is_all_day: false,
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 9, 30)),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        let future_in_horizon = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "明天晨会".into(),
                is_all_day: false,
                start_date: Some("2026-12-26".into()),
                start_at: Some(sh_ms(2026, 12, 26, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 26, 9, 30)),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(-15),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        let outside_horizon = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "十天后任务".into(),
                is_all_day: true,
                start_date: Some("2027-01-05".into()),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some("09:00".into()),
                    mode: ReminderMode::Strong,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        let _ = outside_horizon;

        let already_fired = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "已触发未推迟".into(),
                is_all_day: false,
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 10, 0)),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        // Snooze the 09:00 task to 10:20
        let snooze_key = format!(
            "{}::2026-12-25::{}",
            soft_snoozed.id, soft_snoozed.reminders[0].id
        );
        ReminderScheduler::snooze(
            &db,
            &snooze_key,
            &soft_snoozed.id,
            "2026-12-25",
            &soft_snoozed.reminders[0].id,
            sh_ms(2026, 12, 25, 10, 20),
        )
        .unwrap();

        // Mark the 10:00 task fired (must be excluded)
        let fired_key = format!(
            "{}::2026-12-25::{}",
            already_fired.id, already_fired.reminders[0].id
        );
        ReminderScheduler::mark_fired(
            &db,
            &fired_key,
            &already_fired.id,
            "2026-12-25",
            &already_fired.reminders[0].id,
            sh_ms(2026, 12, 25, 10, 0),
        )
        .unwrap();

        let now = sh_ms(2026, 12, 25, 10, 0);
        let horizon_ms = 48 * 3_600 * 1_000;
        let upcoming =
            ReminderScheduler::list_upcoming(&db, &cal, now, horizon_ms, "Asia/Shanghai").unwrap();
        assert_eq!(upcoming.len(), 2);

        assert_eq!(upcoming[0].task_id, soft_snoozed.id);
        assert_eq!(upcoming[0].fire_at_ms, sh_ms(2026, 12, 25, 10, 20));
        assert_eq!(upcoming[0].mode, ReminderMode::Strong);
        assert_eq!(upcoming[0].snooze_count, 1);
        assert!(upcoming[0].escalated_strong);

        assert_eq!(upcoming[1].task_id, future_in_horizon.id);
        assert_eq!(upcoming[1].fire_at_ms, sh_ms(2026, 12, 26, 8, 45));
        assert_eq!(upcoming[1].mode, ReminderMode::Soft);
        assert_eq!(upcoming[1].snooze_count, 0);
        assert!(!upcoming[1].escalated_strong);
    }

    #[test]
    fn device_reminder_policy_roundtrips_without_sync_ops_or_hlc_advance() {
        let db = FaroDb::open_in_memory().unwrap();
        assert_eq!(DEVICE_REMINDER_POLICY_META_KEY, "device_reminder_policy");
        assert_eq!(
            DeviceReminderPolicyRepo::load(&db).unwrap(),
            DeviceReminderPolicy::All
        );

        let sync_ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        let hlc_before = db.current_hlc();

        assert_eq!(
            DeviceReminderPolicyRepo::save(&db, DeviceReminderPolicy::SoftOnly).unwrap(),
            DeviceReminderPolicy::SoftOnly
        );
        assert_eq!(
            DeviceReminderPolicyRepo::load(&db).unwrap(),
            DeviceReminderPolicy::SoftOnly
        );

        assert_eq!(
            DeviceReminderPolicyRepo::save(&db, DeviceReminderPolicy::Silent).unwrap(),
            DeviceReminderPolicy::Silent
        );
        assert_eq!(
            DeviceReminderPolicyRepo::load(&db).unwrap(),
            DeviceReminderPolicy::Silent
        );

        let sync_ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops_after, sync_ops_before);
        assert_eq!(db.current_hlc(), hlc_before);
    }

    #[test]
    fn scheduler_uses_preferences_default_time_escalation_and_renders_copy() {
        use crate::{
            AppPreferences, CreateListInput, ListRepo, Priority, ResistanceLevel, SettingsRepo,
        };

        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let prefs = AppPreferences {
            reminder_title_template: "待办 · {{清单}} · {{任务名}}".into(),
            reminder_body_template: "{{日期}} · {{时间}} · {{抗拒度}} · {{自定义语}}".into(),
            reminder_auto_escalate_on_snooze: false,
            default_all_day_reminder_time: "08:30".into(),
            ..AppPreferences::default()
        };
        SettingsRepo::save_preferences(&db, &prefs).unwrap();

        let list = ListRepo::create_list(
            &db,
            CreateListInput {
                name: "健康".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "晨间体检".into(),
                list_id: Some(list.id.clone()),
                priority: Priority::High,
                resistance_level: ResistanceLevel::L2,
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                timezone: Some("Asia/Shanghai".into()),
                reminder_message: Some("空腹抽血".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(task.reminders[0].fixed_time.as_deref(), Some("08:30"));

        // Due at 08:30 (not 09:00)
        let due = ReminderScheduler::poll_due(
            &db,
            &cal,
            sh_ms(2026, 12, 25, 8, 30),
            60_000,
            "Asia/Shanghai",
        )
        .unwrap();
        assert_eq!(due.len(), 1);
        let r = &due[0];
        assert_eq!(r.rendered_title, "待办 · 健康 · 晨间体检");
        assert_eq!(r.rendered_body, "2026-12-25 · 08:30 · L2 · 空腹抽血");
        assert_eq!(r.reminder_message.as_deref(), Some("空腹抽血"));
        assert_eq!(r.list_name.as_deref(), Some("健康"));
        assert_eq!(r.priority, Priority::High);
        assert_eq!(r.resistance_level, ResistanceLevel::L2);

        // With auto_escalate_on_snooze = false, snoozed Soft stays Soft.
        let snooze_ms = sh_ms(2026, 12, 25, 8, 40);
        ReminderScheduler::snooze(&db, &r.fire_key, &r.task_id, &r.occurrence_key, &r.reminder_id, snooze_ms)
            .unwrap();
        let after_snooze = ReminderScheduler::poll_due(&db, &cal, snooze_ms, 60_000, "Asia/Shanghai").unwrap();
        assert_eq!(after_snooze.len(), 1);
        assert_eq!(after_snooze[0].mode, ReminderMode::Soft);
        assert!(!after_snooze[0].escalated_strong);
        assert_eq!(after_snooze[0].snooze_count, 1);

        // When auto_escalate_on_snooze = true, it escalates to Strong.
        SettingsRepo::save_preferences(
            &db,
            &AppPreferences {
                reminder_auto_escalate_on_snooze: true,
                ..prefs
            },
        )
        .unwrap();
        let escalated = ReminderScheduler::poll_due(&db, &cal, snooze_ms, 60_000, "Asia/Shanghai").unwrap();
        assert_eq!(escalated[0].mode, ReminderMode::Strong);
        assert!(escalated[0].escalated_strong);
    }
}
