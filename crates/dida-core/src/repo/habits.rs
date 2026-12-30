use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate, Utc};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::recurrence::parse_date_strict;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HabitSection {
    Morning,
    Afternoon,
    Evening,
    #[default]
    Anytime,
}

impl HabitSection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Morning => "morning",
            Self::Afternoon => "afternoon",
            Self::Evening => "evening",
            Self::Anytime => "anytime",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "morning" => Ok(Self::Morning),
            "afternoon" => Ok(Self::Afternoon),
            "evening" => Ok(Self::Evening),
            "anytime" => Ok(Self::Anytime),
            _ => Err(DidaError::Validation(format!(
                "invalid habit section: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HabitFrequency {
    Daily,
    Weekdays(Vec<u8>),
    TimesPerWeek(u8),
}

impl Default for HabitFrequency {
    fn default() -> Self {
        Self::Daily
    }
}

impl HabitFrequency {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Daily => Ok(()),
            Self::Weekdays(days) => {
                if days.is_empty() {
                    return Err(DidaError::Validation(
                        "habit weekdays cannot be empty".into(),
                    ));
                }
                if days.iter().any(|&d| !(1..=7).contains(&d)) {
                    return Err(DidaError::Validation(
                        "habit weekday must be in 1..=7 (Mon=1..Sun=7)".into(),
                    ));
                }
                Ok(())
            }
            Self::TimesPerWeek(target) => {
                if !(1..=7).contains(target) {
                    return Err(DidaError::Validation(format!(
                        "habit times_per_week must be in 1..=7, got {target}"
                    )));
                }
                Ok(())
            }
        }
    }

    fn normalized(self) -> Result<Self> {
        self.validate()?;
        Ok(match self {
            Self::Weekdays(mut days) => {
                days.sort_unstable();
                days.dedup();
                Self::Weekdays(days)
            }
            other => other,
        })
    }

    pub fn to_json(&self) -> Result<String> {
        self.validate()?;
        serde_json::to_string(self).map_err(|e| {
            DidaError::Validation(format!("failed to serialize habit frequency: {e}"))
        })
    }

    pub fn from_json(raw: &str) -> Result<Self> {
        let freq: Self = serde_json::from_str(raw)
            .map_err(|e| DidaError::Validation(format!("invalid habit frequency JSON: {e}")))?;
        freq.validate()?;
        Ok(freq)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Habit {
    pub id: String,
    pub name: String,
    pub section: HabitSection,
    pub frequency: HabitFrequency,
    pub target_count: u32,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub reminder_time: Option<String>,
    pub sort_order: i64,
    pub is_archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateHabitInput {
    pub name: String,
    pub section: HabitSection,
    pub frequency: HabitFrequency,
    pub target_count: u32,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub reminder_time: Option<String>,
    pub sort_order: i64,
}

impl Default for CreateHabitInput {
    fn default() -> Self {
        Self {
            name: String::new(),
            section: HabitSection::Anytime,
            frequency: HabitFrequency::Daily,
            target_count: 1,
            color: None,
            icon: None,
            reminder_time: None,
            sort_order: 0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateHabitInput {
    pub name: Option<String>,
    pub section: Option<HabitSection>,
    pub frequency: Option<HabitFrequency>,
    pub target_count: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::models::deserialize_double_option"
    )]
    pub color: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::models::deserialize_double_option"
    )]
    pub icon: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::models::deserialize_double_option"
    )]
    pub reminder_time: Option<Option<String>>,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HabitStatusItem {
    pub habit: Habit,
    pub today_count: u32,
    pub completed: bool,
    pub current_streak: u32,
}

pub struct HabitRepo;

impl HabitRepo {
    pub fn create(db: &DidaDb, input: CreateHabitInput) -> Result<Habit> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(DidaError::Validation("habit name cannot be empty".into()));
        }
        if input.target_count < 1 {
            return Err(DidaError::Validation(
                "habit target_count must be at least 1".into(),
            ));
        }
        let frequency = input.frequency.normalized()?;
        let frequency_json = frequency.to_json()?;
        validate_hhmm_opt(input.reminder_time.as_deref())?;

        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();

        db.with_immediate_tx(|tx| {
            let hlc = db.next_hlc();
            tx.execute(
                "INSERT INTO habits (
                    id, name, section, frequency_json, target_count,
                    color, icon, reminder_time, sort_order, is_archived,
                    created_at, updated_at, deleted_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?10, NULL)",
                params![
                    id,
                    name,
                    input.section.as_str(),
                    frequency_json,
                    i64::from(input.target_count),
                    input.color,
                    input.icon,
                    input.reminder_time,
                    input.sort_order,
                    now,
                ],
            )?;

            let patch = json!({
                "id": id,
                "name": name,
                "section": input.section.as_str(),
                "frequency_json": frequency_json,
                "target_count": input.target_count,
                "color": input.color,
                "icon": input.icon,
                "reminder_time": input.reminder_time,
                "sort_order": input.sort_order,
                "is_archived": false,
                "created_at": now,
                "updated_at": now,
                "deleted_at": Value::Null,
            })
            .to_string();
            DidaDb::record_sync_op(tx, db.device_id(), hlc, "habit", &id, &patch)?;

            Ok(Habit {
                id,
                name: name.to_string(),
                section: input.section,
                frequency,
                target_count: input.target_count,
                color: input.color,
                icon: input.icon,
                reminder_time: input.reminder_time,
                sort_order: input.sort_order,
                is_archived: false,
                created_at: now,
                updated_at: now,
                deleted_at: None,
            })
        })
    }

    pub fn list(db: &DidaDb, include_archived: bool) -> Result<Vec<Habit>> {
        let conn = db.conn();
        Self::list_with_conn(&conn, include_archived)
    }

    pub(crate) fn list_with_conn(conn: &Connection, include_archived: bool) -> Result<Vec<Habit>> {
        let sql = if include_archived {
            "SELECT id, name, section, frequency_json, target_count, color, icon, reminder_time, sort_order, is_archived, created_at, updated_at, deleted_at
             FROM habits
             WHERE deleted_at IS NULL
             ORDER BY sort_order ASC, created_at ASC, id ASC"
        } else {
            "SELECT id, name, section, frequency_json, target_count, color, icon, reminder_time, sort_order, is_archived, created_at, updated_at, deleted_at
             FROM habits
             WHERE deleted_at IS NULL AND is_archived = 0
             ORDER BY sort_order ASC, created_at ASC, id ASC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([], map_habit_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().collect()
    }

    pub fn update(db: &DidaDb, id: &str, input: UpdateHabitInput) -> Result<Habit> {
        Self::update_with_archived(db, id, input, None)
    }

    pub(crate) fn update_with_archived(
        db: &DidaDb,
        id: &str,
        input: UpdateHabitInput,
        is_archived: Option<bool>,
    ) -> Result<Habit> {
        let now = Utc::now().timestamp_millis();
        let mut next_hlc_val = db.peek_next_hlc();
        let mut last_used_hlc: Option<i64> = None;
        let mut alloc_hlc = || {
            let h = next_hlc_val;
            next_hlc_val += 1;
            last_used_hlc = Some(h);
            h
        };

        let habit = db.with_immediate_tx(|tx| {
            let mut habit = Self::update_in_tx(tx, db.device_id(), &mut alloc_hlc, id, input, now)?;
            if let Some(archived) = is_archived {
                habit = Self::set_archived_in_tx(tx, db.device_id(), &mut alloc_hlc, id, archived, now)?;
            }
            Ok(habit)
        })?;
        if let Some(last) = last_used_hlc {
            db.commit_hlc(last);
        }
        Ok(habit)
    }

    fn update_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: &mut impl FnMut() -> i64,
        id: &str,
        input: UpdateHabitInput,
        now: i64,
    ) -> Result<Habit> {
        let mut habit = fetch_habit_row(tx, id)?;
        if habit.deleted_at.is_some() {
            return Err(DidaError::Validation(format!(
                "cannot update deleted habit {id}"
            )));
        }

        let mut patch = Map::new();

        if let Some(name) = input.name {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(DidaError::Validation("habit name cannot be empty".into()));
            }
            patch.insert("name".into(), json!(trimmed));
            habit.name = trimmed.to_string();
        }

        if let Some(section) = input.section {
            patch.insert("section".into(), json!(section.as_str()));
            habit.section = section;
        }

        if let Some(frequency) = input.frequency {
            let normalized = frequency.normalized()?;
            let frequency_json = normalized.to_json()?;
            patch.insert("frequency_json".into(), json!(frequency_json));
            habit.frequency = normalized;
        }

        if let Some(target_count) = input.target_count {
            if target_count < 1 {
                return Err(DidaError::Validation(
                    "habit target_count must be at least 1".into(),
                ));
            }
            patch.insert("target_count".into(), json!(target_count));
            habit.target_count = target_count;
        }

        if let Some(color) = input.color {
            patch.insert("color".into(), json!(color));
            habit.color = color;
        }

        if let Some(icon) = input.icon {
            patch.insert("icon".into(), json!(icon));
            habit.icon = icon;
        }

        if let Some(reminder_time) = input.reminder_time {
            validate_hhmm_opt(reminder_time.as_deref())?;
            patch.insert("reminder_time".into(), json!(reminder_time));
            habit.reminder_time = reminder_time;
        }

        if let Some(sort_order) = input.sort_order {
            patch.insert("sort_order".into(), json!(sort_order));
            habit.sort_order = sort_order;
        }

        if patch.is_empty() {
            return Ok(habit);
        }

        let hlc = alloc_hlc();
        let frequency_json = habit.frequency.to_json()?;
        habit.updated_at = now;
        patch.insert("updated_at".into(), json!(now));

        tx.execute(
            "UPDATE habits
             SET name = ?1, section = ?2, frequency_json = ?3, target_count = ?4,
                 color = ?5, icon = ?6, reminder_time = ?7, sort_order = ?8, updated_at = ?9
             WHERE id = ?10",
            params![
                habit.name,
                habit.section.as_str(),
                frequency_json,
                i64::from(habit.target_count),
                habit.color,
                habit.icon,
                habit.reminder_time,
                habit.sort_order,
                now,
                id,
            ],
        )?;

        DidaDb::record_sync_op(
            tx,
            device_id,
            hlc,
            "habit",
            id,
            &Value::Object(patch).to_string(),
        )?;

        Ok(habit)
    }

    pub fn archive(db: &DidaDb, id: &str) -> Result<Habit> {
        Self::set_archived(db, id, true)
    }

    pub(crate) fn set_archived(db: &DidaDb, id: &str, archived: bool) -> Result<Habit> {
        let now = Utc::now().timestamp_millis();
        let mut next_hlc_val = db.peek_next_hlc();
        let mut last_used_hlc: Option<i64> = None;
        let mut alloc_hlc = || {
            let h = next_hlc_val;
            next_hlc_val += 1;
            last_used_hlc = Some(h);
            h
        };
        let habit = db.with_immediate_tx(|tx| {
            Self::set_archived_in_tx(tx, db.device_id(), &mut alloc_hlc, id, archived, now)
        })?;
        if let Some(last) = last_used_hlc {
            db.commit_hlc(last);
        }
        Ok(habit)
    }

    fn set_archived_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: &mut impl FnMut() -> i64,
        id: &str,
        archived: bool,
        now: i64,
    ) -> Result<Habit> {
        let mut habit = fetch_habit_row(tx, id)?;
        if habit.deleted_at.is_some() {
            let verb = if archived { "archive" } else { "unarchive" };
            return Err(DidaError::Validation(format!(
                "cannot {verb} deleted habit {id}"
            )));
        }
        if habit.is_archived == archived {
            return Ok(habit);
        }

        let hlc = alloc_hlc();
        habit.is_archived = archived;
        habit.updated_at = now;

        tx.execute(
            "UPDATE habits SET is_archived = ?1, updated_at = ?2 WHERE id = ?3",
            params![i64::from(archived), now, id],
        )?;
        let patch = json!({
            "is_archived": archived,
            "updated_at": now,
        })
        .to_string();
        DidaDb::record_sync_op(tx, device_id, hlc, "habit", id, &patch)?;

        Ok(habit)
    }

    pub fn checkin(
        db: &DidaDb,
        habit_id: &str,
        date: &str,
        delta: i32,
    ) -> Result<HabitStatusItem> {
        let target_date = parse_date_strict("log_date", date)?;
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            let habit = fetch_habit_row(tx, habit_id)?;
            if habit.deleted_at.is_some() {
                return Err(DidaError::Validation(format!(
                    "cannot check in deleted habit {habit_id}"
                )));
            }
            if habit.is_archived {
                return Err(DidaError::Validation(format!(
                    "cannot check in archived habit {habit_id}"
                )));
            }

            let existing: Option<(i64, i64, Option<i64>)> = tx
                .query_row(
                    "SELECT count, completed, deleted_at
                     FROM habit_logs
                     WHERE habit_id = ?1 AND log_date = ?2",
                    params![habit_id, date],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;

            let (current_count, current_completed, has_active_row) = match existing {
                Some((count, completed, None)) => (count, completed != 0, true),
                _ => (0, false, false),
            };

            let new_count_i64 = (current_count + i64::from(delta)).max(0);
            let new_count = u32::try_from(new_count_i64).map_err(|_| {
                DidaError::Validation(format!("habit count overflow: {new_count_i64}"))
            })?;
            let completed = new_count >= habit.target_count;

            let is_noop = (!has_active_row && delta <= 0)
                || (has_active_row && new_count_i64 == current_count && completed == current_completed);

            if !is_noop {
                let hlc = db.next_hlc();
                tx.execute(
                    "INSERT INTO habit_logs (
                        habit_id, log_date, count, completed, note, created_at, updated_at, deleted_at
                    ) VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?5, NULL)
                    ON CONFLICT(habit_id, log_date) DO UPDATE SET
                        count = excluded.count,
                        completed = excluded.completed,
                        updated_at = excluded.updated_at,
                        deleted_at = NULL",
                    params![habit_id, date, i64::from(new_count), i64::from(completed), now],
                )?;

                let patch = json!({
                    "habit_id": habit_id,
                    "log_date": date,
                    "count": new_count,
                    "completed": completed,
                    "updated_at": now,
                    "deleted_at": Value::Null,
                })
                .to_string();
                DidaDb::record_sync_op(
                    tx,
                    db.device_id(),
                    hlc,
                    "habit_log",
                    &format!("{habit_id}:{date}"),
                    &patch,
                )?;
            }

            let completed_dates = load_completed_dates_for_habit(tx, habit_id, date)?;
            let current_streak = compute_streak(&habit.frequency, target_date, &completed_dates);

            Ok(HabitStatusItem {
                habit,
                today_count: new_count,
                completed,
                current_streak,
            })
        })
    }

    pub fn status_for_date(db: &DidaDb, date: &str) -> Result<Vec<HabitStatusItem>> {
        let conn = db.conn();
        Self::status_for_date_with_conn(&conn, date)
    }

    pub(crate) fn status_for_date_with_conn(
        conn: &Connection,
        date: &str,
    ) -> Result<Vec<HabitStatusItem>> {
        let target_date = parse_date_strict("date", date)?;
        let habits = Self::list_with_conn(conn, false)?;
        if habits.is_empty() {
            return Ok(Vec::new());
        }

        let habit_ids: Vec<String> = habits.iter().map(|h| h.id.clone()).collect();
        let logs = load_logs_up_to_date(conn, &habit_ids, date)?;

        let mut items = Vec::with_capacity(habits.len());
        for habit in habits {
            let entry = logs.get(&habit.id);
            let (today_count, completed) = entry
                .and_then(|e| e.today.as_ref())
                .map(|&(c, done)| (c, done))
                .unwrap_or((0, false));
            let empty_set = HashSet::new();
            let completed_dates = entry.map(|e| &e.completed_dates).unwrap_or(&empty_set);
            let current_streak = compute_streak(&habit.frequency, target_date, completed_dates);

            items.push(HabitStatusItem {
                habit,
                today_count,
                completed,
                current_streak,
            });
        }

        Ok(items)
    }
}

struct HabitLogSummary {
    today: Option<(u32, bool)>,
    completed_dates: HashSet<NaiveDate>,
}

fn fetch_habit_row(tx: &Transaction<'_>, id: &str) -> Result<Habit> {
    let row = tx
        .query_row(
            "SELECT id, name, section, frequency_json, target_count, color, icon, reminder_time, sort_order, is_archived, created_at, updated_at, deleted_at
             FROM habits
             WHERE id = ?1",
            [id],
            map_habit_row,
        )
        .optional()?;
    match row {
        Some(res) => res,
        None => Err(DidaError::NotFound(format!("habit {id}"))),
    }
}

fn map_habit_row(row: &Row<'_>) -> rusqlite::Result<Result<Habit>> {
    let section_raw: String = row.get(2)?;
    let freq_raw: String = row.get(3)?;
    let target_raw: i64 = row.get(4)?;
    let res = (|| -> Result<Habit> {
        let target_count = u32::try_from(target_raw)
            .map_err(|_| DidaError::Validation(format!("invalid target_count: {target_raw}")))?;
        Ok(Habit {
            id: row.get(0)?,
            name: row.get(1)?,
            section: HabitSection::parse(&section_raw)?,
            frequency: HabitFrequency::from_json(&freq_raw)?,
            target_count,
            color: row.get(5)?,
            icon: row.get(6)?,
            reminder_time: row.get(7)?,
            sort_order: row.get(8)?,
            is_archived: row.get::<_, i64>(9)? != 0,
            created_at: row.get(10)?,
            updated_at: row.get(11)?,
            deleted_at: row.get(12)?,
        })
    })();
    Ok(res)
}

fn load_completed_dates_for_habit(
    tx: &Transaction<'_>,
    habit_id: &str,
    up_to_date: &str,
) -> Result<HashSet<NaiveDate>> {
    let mut stmt = tx.prepare(
        "SELECT log_date
         FROM habit_logs
         WHERE habit_id = ?1 AND deleted_at IS NULL AND completed != 0 AND log_date <= ?2",
    )?;
    let rows = stmt
        .query_map(params![habit_id, up_to_date], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut dates = HashSet::with_capacity(rows.len());
    for raw in rows {
        dates.insert(parse_date_strict("log_date", &raw)?);
    }
    Ok(dates)
}

fn load_logs_up_to_date(
    conn: &rusqlite::Connection,
    habit_ids: &[String],
    date: &str,
) -> Result<HashMap<String, HabitLogSummary>> {
    let placeholders = vec!["?"; habit_ids.len()].join(", ");
    let sql = format!(
        "SELECT habit_id, log_date, count, completed
         FROM habit_logs
         WHERE habit_id IN ({placeholders})
           AND deleted_at IS NULL
           AND log_date <= ?"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut binds: Vec<rusqlite::types::Value> = habit_ids
        .iter()
        .cloned()
        .map(rusqlite::types::Value::Text)
        .collect();
    binds.push(rusqlite::types::Value::Text(date.to_string()));

    let mut map: HashMap<String, HabitLogSummary> = HashMap::new();
    let rows = stmt.query_map(params_from_iter(binds.iter()), |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)? != 0,
        ))
    })?;
    for row in rows {
        let (habit_id, log_date, count_raw, completed) = row?;
        let count = u32::try_from(count_raw)
            .map_err(|_| DidaError::Validation(format!("invalid habit log count: {count_raw}")))?;
        let entry = map.entry(habit_id).or_insert_with(|| HabitLogSummary {
            today: None,
            completed_dates: HashSet::new(),
        });
        if log_date == date {
            entry.today = Some((count, completed));
        }
        if completed {
            entry
                .completed_dates
                .insert(parse_date_strict("log_date", &log_date)?);
        }
    }
    Ok(map)
}

fn compute_streak(
    frequency: &HabitFrequency,
    target_date: NaiveDate,
    completed_dates: &HashSet<NaiveDate>,
) -> u32 {
    match frequency {
        HabitFrequency::Daily => compute_daily_or_weekdays_streak(target_date, None, completed_dates),
        HabitFrequency::Weekdays(days) => {
            compute_daily_or_weekdays_streak(target_date, Some(days), completed_dates)
        }
        HabitFrequency::TimesPerWeek(target) => {
            compute_times_per_week_streak(target_date, *target, completed_dates)
        }
    }
}

/// Walks scheduled dates backward from `target_date`.
/// Allows `target_date` itself to remain pending so an active streak is not
/// zeroed out before the current day ends; missing any earlier scheduled date
/// breaks the streak immediately.
fn compute_daily_or_weekdays_streak(
    target_date: NaiveDate,
    weekdays: Option<&[u8]>,
    completed_dates: &HashSet<NaiveDate>,
) -> u32 {
    let Some(&min_date) = completed_dates.iter().min() else {
        return 0;
    };
    let mut streak = 0u32;
    let mut cursor = target_date;
    while cursor >= min_date {
        let scheduled = match weekdays {
            None => true,
            Some(days) => days.contains(&(cursor.weekday().number_from_monday() as u8)),
        };
        if scheduled {
            if completed_dates.contains(&cursor) {
                streak += 1;
            } else if cursor != target_date {
                break;
            }
        }
        match cursor.pred_opt() {
            Some(prev) => cursor = prev,
            None => break,
        }
    }
    streak
}

/// Walks ISO weeks (Mon..Sun) backward from `target_date`'s week.
/// Allows the current week to remain in progress without zeroing out an active streak.
fn compute_times_per_week_streak(
    target_date: NaiveDate,
    target: u8,
    completed_dates: &HashSet<NaiveDate>,
) -> u32 {
    if completed_dates.is_empty() {
        return 0;
    }
    let mut counts_by_week: HashMap<NaiveDate, u32> = HashMap::new();
    for &d in completed_dates {
        let ws = iso_week_start(d);
        *counts_by_week.entry(ws).or_insert(0) += 1;
    }
    let Some(&min_week) = counts_by_week.keys().min() else {
        return 0;
    };
    let current_week = iso_week_start(target_date);
    let mut streak = 0u32;
    let mut week = current_week;
    let needed = u32::from(target);
    while week >= min_week {
        if counts_by_week.get(&week).copied().unwrap_or(0) >= needed {
            streak += 1;
        } else if week != current_week {
            break;
        }
        match week.checked_sub_signed(Duration::days(7)) {
            Some(prev) => week = prev,
            None => break,
        }
    }
    streak
}

fn iso_week_start(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

fn validate_hhmm_opt(raw: Option<&str>) -> Result<()> {
    let Some(time) = raw else {
        return Ok(());
    };
    let bytes = time.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return Err(DidaError::Validation(format!(
            "invalid habit reminder_time '{time}': expected HH:MM"
        )));
    }
    let hour: u32 = time[0..2].parse().map_err(|_| {
        DidaError::Validation(format!(
            "invalid habit reminder_time '{time}': expected HH:MM"
        ))
    })?;
    let minute: u32 = time[3..5].parse().map_err(|_| {
        DidaError::Validation(format!(
            "invalid habit reminder_time '{time}': expected HH:MM"
        ))
    })?;
    if hour > 23 || minute > 59 {
        return Err(DidaError::Validation(format!(
            "invalid habit reminder_time '{time}': expected 00:00..=23:59"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CreateTaskInput, DidaDb, DidaError, TaskFilter, TaskRepo};

    #[test]
    fn missed_habit_yesterday_never_shows_as_overdue_and_tracks_streak() {
        let db = DidaDb::open_in_memory().unwrap();
        let habit = HabitRepo::create(
            &db,
            CreateHabitInput {
                name: "Drink Water".into(),
                section: HabitSection::Morning,
                frequency: HabitFrequency::Daily,
                target_count: 2,
                color: Some("#38BDF8".into()),
                icon: Some("droplet".into()),
                reminder_time: Some("08:00".into()),
                sort_order: 1,
            },
        )
        .unwrap();
        assert_eq!(uuid::Uuid::parse_str(&habit.id).unwrap().get_version_num(), 7);
        assert_eq!(habit.section, HabitSection::Morning);
        assert_eq!(habit.target_count, 2);

        // Missed yesterday (2026-12-24): today (2026-12-25) shows completed=false, streak=0,
        // and TaskRepo::list(Today) remains completely empty.
        let statuses = HabitRepo::status_for_date(&db, "2026-12-25").unwrap();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].habit.id, habit.id);
        assert_eq!(statuses[0].today_count, 0);
        assert!(!statuses[0].completed);
        assert_eq!(statuses[0].current_streak, 0);
        assert!(TaskRepo::list(&db, TaskFilter::today("2026-12-25")).unwrap().is_empty());

        // Check in once today (count=1/2) -> still incomplete, streak=0
        let partial = HabitRepo::checkin(&db, &habit.id, "2026-12-25", 1).unwrap();
        assert_eq!(partial.today_count, 1);
        assert!(!partial.completed);
        assert_eq!(partial.current_streak, 0);

        // Check in second time today (count=2/2) -> completed=true, streak=1
        let done = HabitRepo::checkin(&db, &habit.id, "2026-12-25", 1).unwrap();
        assert_eq!(done.today_count, 2);
        assert!(done.completed);
        assert_eq!(done.current_streak, 1);

        // Tasks table remains completely untouched by habit creation and check-ins.
        assert!(TaskRepo::list(&db, TaskFilter::today("2026-12-25")).unwrap().is_empty());
        assert!(TaskRepo::list(&db, TaskFilter::inbox()).unwrap().is_empty());
        assert!(TaskRepo::list(&db, TaskFilter::all()).unwrap().is_empty());

        // Even with a real task created for another day, missed habit never leaks into Today.
        TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Future task".into(),
                start_date: Some("2026-12-28".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(TaskRepo::list(&db, TaskFilter::today("2026-12-25")).unwrap().is_empty());

        // Negative delta clamps at 0 and flips completed back to false.
        let reverted = HabitRepo::checkin(&db, &habit.id, "2026-12-25", -1).unwrap();
        assert_eq!(reverted.today_count, 1);
        assert!(!reverted.completed);
        assert_eq!(reverted.current_streak, 0);

        let clamped = HabitRepo::checkin(&db, &habit.id, "2026-12-25", -5).unwrap();
        assert_eq!(clamped.today_count, 0);
        assert!(!clamped.completed);
    }

    #[test]
    fn weekdays_and_times_per_week_streaks_and_future_isolation() {
        let db = DidaDb::open_in_memory().unwrap();

        // Mon/Wed/Fri = [1, 3, 5]
        let mw_habit = HabitRepo::create(
            &db,
            CreateHabitInput {
                name: "Strength Training".into(),
                section: HabitSection::Evening,
                frequency: HabitFrequency::Weekdays(vec![5, 1, 3]),
                target_count: 1,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(mw_habit.frequency, HabitFrequency::Weekdays(vec![1, 3, 5]));

        // Check in Mon 2026-12-21 and Wed 2026-12-23
        HabitRepo::checkin(&db, &mw_habit.id, "2026-12-21", 1).unwrap();
        HabitRepo::checkin(&db, &mw_habit.id, "2026-12-23", 1).unwrap();

        // Thu 2026-12-24 (unscheduled) retains streak=2; Fri 2026-12-25 (scheduled, still today) retains 2 until done -> 3
        let thu = HabitRepo::status_for_date(&db, "2026-12-24").unwrap();
        let mw_thu = thu.iter().find(|s| s.habit.id == mw_habit.id).unwrap();
        assert_eq!(mw_thu.current_streak, 2);

        let fri_done = HabitRepo::checkin(&db, &mw_habit.id, "2026-12-25", 1).unwrap();
        assert_eq!(fri_done.current_streak, 3);

        // Historical query for Tue 2026-12-22 must NOT see Wed/Fri future logs -> streak=1
        let tue = HabitRepo::status_for_date(&db, "2026-12-22").unwrap();
        let mw_tue = tue.iter().find(|s| s.habit.id == mw_habit.id).unwrap();
        assert_eq!(mw_tue.current_streak, 1);

        // Missing Mon 2026-12-28 means on Tue 2026-12-29 the streak is reset to 0.
        let tue_next = HabitRepo::status_for_date(&db, "2026-12-29").unwrap();
        let mw_tue_next = tue_next.iter().find(|s| s.habit.id == mw_habit.id).unwrap();
        assert_eq!(mw_tue_next.current_streak, 0);

        // TimesPerWeek(2): meet target in week of Dec 14-20 and Dec 21-27
        let flex = HabitRepo::create(
            &db,
            CreateHabitInput {
                name: "Long Read".into(),
                section: HabitSection::Anytime,
                frequency: HabitFrequency::TimesPerWeek(2),
                target_count: 1,
                ..Default::default()
            },
        )
        .unwrap();
        HabitRepo::checkin(&db, &flex.id, "2026-12-15", 1).unwrap();
        HabitRepo::checkin(&db, &flex.id, "2026-12-19", 1).unwrap();
        HabitRepo::checkin(&db, &flex.id, "2026-12-22", 1).unwrap();
        // Current week only has 1/2 so far, previous week met 2/2 -> streak=1
        let mid_week = HabitRepo::status_for_date(&db, "2026-12-23").unwrap();
        let flex_mid = mid_week.iter().find(|s| s.habit.id == flex.id).unwrap();
        assert_eq!(flex_mid.current_streak, 1);
        // Complete 2nd check-in of week Dec 21-27 -> streak=2
        let flex_done = HabitRepo::checkin(&db, &flex.id, "2026-12-24", 1).unwrap();
        assert_eq!(flex_done.current_streak, 2);
        // Miss entire week Dec 28-Jan 3 -> on Mon Jan 4 streak=0
        let after_miss = HabitRepo::status_for_date(&db, "2027-01-04").unwrap();
        let flex_reset = after_miss.iter().find(|s| s.habit.id == flex.id).unwrap();
        assert_eq!(flex_reset.current_streak, 0);
    }

    #[test]
    fn habit_crud_archive_validation_and_sync_ops() {
        let db = DidaDb::open_in_memory().unwrap();
        assert!(matches!(
            HabitRepo::create(
                &db,
                CreateHabitInput {
                    name: "  ".into(),
                    ..Default::default()
                }
            ),
            Err(DidaError::Validation(_))
        ));
        assert!(matches!(
            HabitRepo::create(
                &db,
                CreateHabitInput {
                    name: "Bad target".into(),
                    target_count: 0,
                    ..Default::default()
                }
            ),
            Err(DidaError::Validation(_))
        ));
        assert!(matches!(
            HabitRepo::create(
                &db,
                CreateHabitInput {
                    name: "Bad weekday".into(),
                    frequency: HabitFrequency::Weekdays(vec![0]),
                    ..Default::default()
                }
            ),
            Err(DidaError::Validation(_))
        ));
        assert!(matches!(
            HabitRepo::create(
                &db,
                CreateHabitInput {
                    name: "Bad times".into(),
                    frequency: HabitFrequency::TimesPerWeek(8),
                    ..Default::default()
                }
            ),
            Err(DidaError::Validation(_))
        ));
        assert!(matches!(
            HabitRepo::create(
                &db,
                CreateHabitInput {
                    name: "Bad reminder".into(),
                    reminder_time: Some("25:00".into()),
                    ..Default::default()
                }
            ),
            Err(DidaError::Validation(_))
        ));

        let habit = HabitRepo::create(
            &db,
            CreateHabitInput {
                name: "Stretch".into(),
                section: HabitSection::Afternoon,
                frequency: HabitFrequency::Daily,
                target_count: 1,
                ..Default::default()
            },
        )
        .unwrap();

        let updated = HabitRepo::update(
            &db,
            &habit.id,
            UpdateHabitInput {
                name: Some("Mobility Stretch".into()),
                section: Some(HabitSection::Evening),
                reminder_time: Some(Some("21:30".into())),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.name, "Mobility Stretch");
        assert_eq!(updated.section, HabitSection::Evening);
        assert_eq!(updated.reminder_time.as_deref(), Some("21:30"));

        // No-op update does not emit a sync_op.
        let ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        HabitRepo::update(&db, &habit.id, UpdateHabitInput::default()).unwrap();
        let ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops_after, ops_before);

        // No-op checkins (delta <= 0 with no existing row) do not emit sync_ops.
        let noop_checkin = HabitRepo::checkin(&db, &habit.id, "2026-12-25", 0).unwrap();
        assert_eq!(noop_checkin.today_count, 0);
        let neg_noop_checkin = HabitRepo::checkin(&db, &habit.id, "2026-12-25", -1).unwrap();
        assert_eq!(neg_noop_checkin.today_count, 0);
        let ops_after_noop: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops_after_noop, ops_before);

        // Archive hides habit from default list and status_for_date, keeps history in include_archived list.
        let archived = HabitRepo::archive(&db, &habit.id).unwrap();
        assert!(archived.is_archived);
        assert!(HabitRepo::list(&db, false).unwrap().is_empty());
        assert_eq!(HabitRepo::list(&db, true).unwrap().len(), 1);
        assert!(HabitRepo::status_for_date(&db, "2026-12-25").unwrap().is_empty());
        assert!(matches!(
            HabitRepo::checkin(&db, &habit.id, "2026-12-25", 1),
            Err(DidaError::Validation(_))
        ));

        // Repeat archive is a no-op (no extra sync_op).
        let ops_before_rearchive: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        HabitRepo::archive(&db, &habit.id).unwrap();
        let ops_after_rearchive: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops_after_rearchive, ops_before_rearchive);

        // Check sync_op count: create + update + archive == 3
        assert_eq!(ops_after_rearchive, 3);
    }
}
