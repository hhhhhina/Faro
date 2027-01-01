use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::models::{Task, TaskStatus};
use crate::recurrence::cn_holidays::HolidayCalendar;
use crate::recurrence::lunar::{project_lunar_monthly, project_lunar_yearly};
use crate::recurrence::{format_date, parse_date_strict, MonthlyMode, RecurrenceRule};

const MS_PER_DAY: i64 = 86_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OccurrenceStatus {
    Todo,
    Done,
    Skipped,
}

impl OccurrenceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Done => "done",
            Self::Skipped => "skipped",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "todo" => Ok(Self::Todo),
            "done" => Ok(Self::Done),
            "skipped" => Ok(Self::Skipped),
            _ => Err(FaroError::Validation(format!(
                "invalid occurrence status: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedOccurrence {
    pub task_id: String,
    pub occurrence_key: String,
    pub start_date: NaiveDate,
    pub start_at: Option<i64>,
    pub end_at: Option<i64>,
    pub status: OccurrenceStatus,
    pub is_virtual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccurrenceCompletionResult {
    pub task_id: String,
    pub occurrence_key: String,
    pub status: OccurrenceStatus,
    pub completed_at: i64,
    pub already_completed: bool,
    pub next_start_date: Option<String>,
    pub next_start_at: Option<i64>,
    pub next_end_at: Option<i64>,
}

#[derive(Debug, Serialize)]
struct SubtaskSnapshotEntry {
    id: String,
    title: String,
    status: String,
    completed_at: Option<i64>,
}

struct StoredOccurrence {
    occurrence_key: String,
    status: OccurrenceStatus,
    override_start_date: Option<String>,
    override_start_at: Option<i64>,
    override_end_at: Option<i64>,
}

struct TaskScheduleRow {
    id: String,
    start_date: Option<String>,
    end_date: Option<String>,
    start_at: Option<i64>,
    end_at: Option<i64>,
    timezone: Option<String>,
    recurrence_rule_json: Option<String>,
    deleted_at: Option<i64>,
}

pub struct RecurrenceEngine;

impl RecurrenceEngine {
    pub fn project_occurrences(
        db: &FaroDb,
        task: &Task,
        from: NaiveDate,
        to: NaiveDate,
        cal: &HolidayCalendar,
    ) -> Result<Vec<ProjectedOccurrence>> {
        let conn = db.conn();
        Self::project_occurrences_with_conn(&conn, task, from, to, cal)
    }

    pub(crate) fn project_occurrences_with_conn(
        conn: &Connection,
        task: &Task,
        from: NaiveDate,
        to: NaiveDate,
        cal: &HolidayCalendar,
    ) -> Result<Vec<ProjectedOccurrence>> {
        if from > to {
            return Err(FaroError::Validation(format!(
                "projection from date ({from}) cannot be after to date ({to})"
            )));
        }

        let rule = task
            .recurrence_rule_json
            .as_deref()
            .map(RecurrenceRule::from_json)
            .transpose()?;

        let mut stored = load_stored_occurrences(conn, &task.id)?;
        let anchor = resolve_anchor_date(
            task.start_date.as_deref(),
            task.start_at,
            task.timezone.as_deref(),
        )?;

        let mut results = Vec::new();
        if let Some(anchor_date) = anchor {
            let candidates = match rule.as_ref() {
                None | Some(RecurrenceRule::AfterCompletion { .. }) => {
                    if anchor_date >= from && anchor_date <= to {
                        vec![anchor_date]
                    } else {
                        Vec::new()
                    }
                }
                Some(r) => generate_rule_dates(r, anchor_date, from, to, cal)?,
            };

            for scheduled_date in candidates {
                let key = format_date(scheduled_date);

                if let Some(row) = stored.remove(&key) {
                    let effective_date = match row.override_start_date.as_deref() {
                        Some(raw) => parse_date_strict("override_start_date", raw)?,
                        None => scheduled_date,
                    };
                    if effective_date >= from && effective_date <= to {
                        let (start_at, end_at) = resolve_override_timestamps(
                            Some(anchor_date),
                            effective_date,
                            task,
                            row.override_start_at,
                            row.override_end_at,
                        );
                        results.push(ProjectedOccurrence {
                            task_id: task.id.clone(),
                            occurrence_key: key,
                            start_date: effective_date,
                            start_at,
                            end_at,
                            status: row.status,
                            is_virtual: false,
                        });
                    }
                } else {
                    let (proj_start_at, proj_end_at) = project_timestamps(
                        anchor_date,
                        scheduled_date,
                        task.start_at,
                        task.end_at,
                        task.timezone.as_deref(),
                    );
                    results.push(ProjectedOccurrence {
                        task_id: task.id.clone(),
                        occurrence_key: key,
                        start_date: scheduled_date,
                        start_at: proj_start_at,
                        end_at: proj_end_at,
                        status: OccurrenceStatus::Todo,
                        is_virtual: true,
                    });
                }
            }
        }

        // Include persisted occurrences not already emitted above (e.g. historical
        // AfterCompletion records or occurrences overridden into the requested window).
        for (_, row) in stored {
            let scheduled_date = parse_date_strict("occurrence_key", &row.occurrence_key)?;
            let effective_date = match row.override_start_date.as_deref() {
                Some(raw) => parse_date_strict("override_start_date", raw)?,
                None => scheduled_date,
            };
            if effective_date >= from && effective_date <= to {
                let (start_at, end_at) = resolve_override_timestamps(
                    anchor,
                    effective_date,
                    task,
                    row.override_start_at,
                    row.override_end_at,
                );
                results.push(ProjectedOccurrence {
                    task_id: task.id.clone(),
                    occurrence_key: row.occurrence_key,
                    start_date: effective_date,
                    start_at,
                    end_at,
                    status: row.status,
                    is_virtual: false,
                });
            }
        }

        results.sort_by(|a, b| {
            a.start_date
                .cmp(&b.start_date)
                .then_with(|| {
                    a.start_at
                        .unwrap_or(i64::MAX)
                        .cmp(&b.start_at.unwrap_or(i64::MAX))
                })
                .then_with(|| a.occurrence_key.cmp(&b.occurrence_key))
        });

        Ok(results)
    }

    pub fn complete_occurrence(
        db: &FaroDb,
        task_id: &str,
        occurrence_key: &str,
        completed_at_ms: i64,
    ) -> Result<OccurrenceCompletionResult> {
        db.with_immediate_tx(|tx| {
            Self::complete_occurrence_in_tx(
                tx,
                db.device_id(),
                || db.next_hlc(),
                task_id,
                occurrence_key,
                completed_at_ms,
            )
        })
    }

    pub fn resolve_pending_occurrence_key(
        db: &FaroDb,
        task_id: &str,
        reference_ms: i64,
        tz: &str,
        cal: &HolidayCalendar,
    ) -> Result<String> {
        let conn = db.conn();
        let task = crate::repo::TaskRepo::get_with_conn(&conn, task_id)?;
        Self::resolve_pending_occurrence_key_with_conn(&conn, &task, reference_ms, tz, cal)
    }

    pub(crate) fn resolve_pending_occurrence_key_with_conn(
        conn: &Connection,
        task: &Task,
        reference_ms: i64,
        tz: &str,
        cal: &HolidayCalendar,
    ) -> Result<String> {
        let fallback_zone: Tz = tz
            .parse()
            .map_err(|_| FaroError::Validation(format!("invalid timezone '{tz}'")))?;
        let task_zone = task
            .timezone
            .as_deref()
            .and_then(|s| s.parse::<Tz>().ok())
            .unwrap_or(fallback_zone);
        let today = timestamp_to_local_date(reference_ms, Some(task_zone.name()));
        let anchor = task
            .start_date
            .as_deref()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            .or_else(|| {
                task.start_at
                    .map(|ms| timestamp_to_local_date(ms, Some(task_zone.name())))
            });

        let Some(anchor_date) = anchor else {
            return Err(FaroError::Validation(
                "recurring task requires --occurrence YYYY-MM-DD".into(),
            ));
        };

        // 1. Earliest pending occurrence in [anchor, today] (capped to 3650 days lookback).
        let lookback_from = anchor_date.max(
            today
                .checked_sub_signed(Duration::days(3650))
                .unwrap_or(anchor_date),
        );
        if lookback_from <= today {
            if let Some(occ) =
                Self::project_occurrences_with_conn(conn, task, lookback_from, today, cal)?
                    .into_iter()
                    .find(|o| o.status == OccurrenceStatus::Todo)
            {
                return Ok(occ.occurrence_key);
            }
        }

        // 2. Next upcoming pending occurrence in [today, today + 366] (respecting anchor).
        let lookahead_to = today
            .checked_add_signed(Duration::days(366))
            .unwrap_or(today);
        let lookahead_from = today.max(anchor_date);
        if lookahead_from <= lookahead_to {
            if let Some(occ) =
                Self::project_occurrences_with_conn(conn, task, lookahead_from, lookahead_to, cal)?
                    .into_iter()
                    .find(|o| o.status == OccurrenceStatus::Todo)
            {
                return Ok(occ.occurrence_key);
            }
        }

        // 3. Fallback to explicit start_date / anchor date.
        Ok(task
            .start_date
            .clone()
            .unwrap_or_else(|| format_date(anchor_date)))
    }

    pub(crate) fn complete_occurrence_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: impl FnOnce() -> i64,
        task_id: &str,
        occurrence_key: &str,
        completed_at_ms: i64,
    ) -> Result<OccurrenceCompletionResult> {
        parse_date_strict("occurrence_key", occurrence_key)?;
        let now = Utc::now().timestamp_millis();

        let task = fetch_active_task_schedule(tx, task_id)?;
        let rule = task
            .recurrence_rule_json
            .as_deref()
            .map(RecurrenceRule::from_json)
            .transpose()?;

        let existing: Option<(String, Option<i64>, Option<i64>)> = tx
            .query_row(
                "SELECT status, completed_at, deleted_at
                 FROM task_occurrences
                 WHERE task_id = ?1 AND occurrence_key = ?2",
                params![task_id, occurrence_key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;

        if let Some((status_raw, existing_completed_at, None)) = existing {
            if OccurrenceStatus::parse(&status_raw)? == OccurrenceStatus::Done {
                return Ok(OccurrenceCompletionResult {
                    task_id: task.id,
                    occurrence_key: occurrence_key.to_string(),
                    status: OccurrenceStatus::Done,
                    completed_at: existing_completed_at.unwrap_or(completed_at_ms),
                    already_completed: true,
                    next_start_date: task.start_date,
                    next_start_at: task.start_at,
                    next_end_at: task.end_at,
                });
            }
        }

        let hlc = alloc_hlc();
        let subtask_snapshot_json = if rule.is_some() {
            snapshot_and_reset_subtasks(tx, device_id, hlc, task_id, now)?
        } else {
            None
        };

        tx.execute(
            "INSERT INTO task_occurrences (
                task_id, occurrence_key, status, completed_at, subtask_snapshot_json,
                created_at, updated_at, deleted_at
            ) VALUES (?1, ?2, 'done', ?3, ?4, ?5, ?5, NULL)
            ON CONFLICT(task_id, occurrence_key) DO UPDATE SET
                status = 'done',
                completed_at = excluded.completed_at,
                subtask_snapshot_json = excluded.subtask_snapshot_json,
                updated_at = excluded.updated_at,
                deleted_at = NULL",
            params![
                task_id,
                occurrence_key,
                completed_at_ms,
                subtask_snapshot_json,
                now
            ],
        )?;

        let entity_id = occurrence_entity_id(task_id, occurrence_key);
        let occ_patch = json!({
            "task_id": task_id,
            "occurrence_key": occurrence_key,
            "status": OccurrenceStatus::Done.as_str(),
            "completed_at": completed_at_ms,
            "subtask_snapshot_json": subtask_snapshot_json,
            "updated_at": now,
            "deleted_at": Value::Null,
        })
        .to_string();
        FaroDb::record_sync_op(
            tx,
            device_id,
            hlc,
            "task_occurrence",
            &entity_id,
            &occ_patch,
        )?;

        let (next_start_date, next_start_at, next_end_at) = match rule {
            Some(RecurrenceRule::AfterCompletion { interval_days }) => {
                advance_after_completion(
                    tx,
                    device_id,
                    hlc,
                    &task,
                    interval_days,
                    completed_at_ms,
                    now,
                )?
            }
            _ => (task.start_date, task.start_at, task.end_at),
        };

        Ok(OccurrenceCompletionResult {
            task_id: task.id,
            occurrence_key: occurrence_key.to_string(),
            status: OccurrenceStatus::Done,
            completed_at: completed_at_ms,
            already_completed: false,
            next_start_date,
            next_start_at,
            next_end_at,
        })
    }

    pub fn skip_occurrence(db: &FaroDb, task_id: &str, occurrence_key: &str) -> Result<()> {
        parse_date_strict("occurrence_key", occurrence_key)?;
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            let _task = fetch_active_task_schedule(tx, task_id)?;
            let existing: Option<(String, Option<i64>)> = tx
                .query_row(
                    "SELECT status, deleted_at FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = ?2",
                    params![task_id, occurrence_key],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;

            if let Some((status_raw, None)) = existing {
                match OccurrenceStatus::parse(&status_raw)? {
                    OccurrenceStatus::Skipped => return Ok(()),
                    OccurrenceStatus::Done => {
                        return Err(FaroError::Validation(format!(
                            "cannot skip already completed occurrence {task_id}:{occurrence_key}"
                        )));
                    }
                    OccurrenceStatus::Todo => {}
                }
            }

            let hlc = db.next_hlc();
            tx.execute(
                "INSERT INTO task_occurrences (
                    task_id, occurrence_key, status, completed_at,
                    created_at, updated_at, deleted_at
                ) VALUES (?1, ?2, 'skipped', NULL, ?3, ?3, NULL)
                ON CONFLICT(task_id, occurrence_key) DO UPDATE SET
                    status = 'skipped',
                    completed_at = NULL,
                    updated_at = excluded.updated_at,
                    deleted_at = NULL",
                params![task_id, occurrence_key, now],
            )?;

            let entity_id = occurrence_entity_id(task_id, occurrence_key);
            let patch = json!({
                "task_id": task_id,
                "occurrence_key": occurrence_key,
                "status": OccurrenceStatus::Skipped.as_str(),
                "completed_at": Value::Null,
                "updated_at": now,
                "deleted_at": Value::Null,
            })
            .to_string();
            FaroDb::record_sync_op(
                tx,
                db.device_id(),
                hlc,
                "task_occurrence",
                &entity_id,
                &patch,
            )?;

            Ok(())
        })
    }

    pub fn override_occurrence(
        db: &FaroDb,
        task_id: &str,
        occurrence_key: &str,
        new_start_at: Option<i64>,
        new_end_at: Option<i64>,
        new_start_date: Option<String>,
    ) -> Result<()> {
        parse_date_strict("occurrence_key", occurrence_key)?;
        if let Some(ref date) = new_start_date {
            parse_date_strict("new_start_date", date)?;
        }
        if let (Some(s), Some(e)) = (new_start_at, new_end_at) {
            if e < s {
                return Err(FaroError::Validation(format!(
                    "new_end_at ({e}) cannot be before new_start_at ({s})"
                )));
            }
        }
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            let _task = fetch_active_task_schedule(tx, task_id)?;
            let existing: Option<(Option<String>, Option<i64>, Option<i64>, Option<i64>)> = tx
                .query_row(
                    "SELECT override_start_date, override_start_at, override_end_at, deleted_at
                     FROM task_occurrences
                     WHERE task_id = ?1 AND occurrence_key = ?2",
                    params![task_id, occurrence_key],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?;

            if let Some((cur_date, cur_start_at, cur_end_at, None)) = existing {
                if cur_date == new_start_date
                    && cur_start_at == new_start_at
                    && cur_end_at == new_end_at
                {
                    return Ok(());
                }
            }

            let hlc = db.next_hlc();
            tx.execute(
                "INSERT INTO task_occurrences (
                    task_id, occurrence_key, status,
                    override_start_date, override_start_at, override_end_at,
                    created_at, updated_at, deleted_at
                ) VALUES (?1, ?2, 'todo', ?3, ?4, ?5, ?6, ?6, NULL)
                ON CONFLICT(task_id, occurrence_key) DO UPDATE SET
                    override_start_date = excluded.override_start_date,
                    override_start_at = excluded.override_start_at,
                    override_end_at = excluded.override_end_at,
                    updated_at = excluded.updated_at,
                    deleted_at = NULL",
                params![
                    task_id,
                    occurrence_key,
                    new_start_date,
                    new_start_at,
                    new_end_at,
                    now
                ],
            )?;

            let entity_id = occurrence_entity_id(task_id, occurrence_key);
            let patch = json!({
                "task_id": task_id,
                "occurrence_key": occurrence_key,
                "override_start_date": new_start_date,
                "override_start_at": new_start_at,
                "override_end_at": new_end_at,
                "updated_at": now,
                "deleted_at": Value::Null,
            })
            .to_string();
            FaroDb::record_sync_op(
                tx,
                db.device_id(),
                hlc,
                "task_occurrence",
                &entity_id,
                &patch,
            )?;

            Ok(())
        })
    }
}

fn generate_rule_dates(
    rule: &RecurrenceRule,
    anchor: NaiveDate,
    from: NaiveDate,
    to: NaiveDate,
    cal: &HolidayCalendar,
) -> Result<Vec<NaiveDate>> {
    let effective_from = from.max(anchor);
    if effective_from > to {
        return Ok(Vec::new());
    }

    match rule {
        RecurrenceRule::Daily { interval } => {
            let step = i64::from(*interval);
            let diff = (effective_from - anchor).num_days();
            let rem = diff.rem_euclid(step);
            let first_offset = if rem == 0 {
                diff
            } else {
                diff.saturating_add(step - rem)
            };
            let mut cursor = match Duration::try_days(first_offset)
                .and_then(|d| anchor.checked_add_signed(d))
            {
                Some(d) => d,
                None => return Ok(Vec::new()),
            };
            let step_dur = match Duration::try_days(step) {
                Some(d) => d,
                None => return Ok(Vec::new()),
            };
            let mut out = Vec::new();
            while cursor <= to {
                out.push(cursor);
                match cursor.checked_add_signed(step_dur) {
                    Some(next) => cursor = next,
                    None => break,
                }
            }
            Ok(out)
        }
        RecurrenceRule::Weekly { interval, weekdays } => {
            let step_weeks = i64::from(*interval);
            let mut sorted_days = weekdays.clone();
            sorted_days.sort_unstable();
            sorted_days.dedup();

            let anchor_mon = match anchor
                .checked_sub_signed(Duration::days(i64::from(anchor.weekday().num_days_from_monday())))
            {
                Some(d) => d,
                None => return Ok(Vec::new()),
            };
            let start_mon = match effective_from.checked_sub_signed(Duration::days(i64::from(
                effective_from.weekday().num_days_from_monday(),
            ))) {
                Some(d) => d,
                None => return Ok(Vec::new()),
            };
            let weeks_diff = (start_mon - anchor_mon).num_days() / 7;
            let rem = weeks_diff.rem_euclid(step_weeks);
            let first_week_offset = if rem == 0 {
                weeks_diff
            } else {
                weeks_diff.saturating_add(step_weeks - rem)
            };

            let mut week_mon = match first_week_offset
                .checked_mul(7)
                .and_then(Duration::try_days)
                .and_then(|d| anchor_mon.checked_add_signed(d))
            {
                Some(d) => d,
                None => return Ok(Vec::new()),
            };
            let step_dur = step_weeks.checked_mul(7).and_then(Duration::try_days);
            let mut out = Vec::new();
            while week_mon <= to {
                for &wd in &sorted_days {
                    if let Some(date) = week_mon.checked_add_signed(Duration::days(i64::from(wd - 1))) {
                        if date >= effective_from && date <= to {
                            out.push(date);
                        }
                    }
                }
                match step_dur.and_then(|d| week_mon.checked_add_signed(d)) {
                    Some(next) => week_mon = next,
                    None => break,
                }
            }
            Ok(out)
        }
        RecurrenceRule::Monthly { interval, mode } => {
            let step = i64::from(*interval);
            let anchor_ym = i64::from(anchor.year()) * 12 + i64::from(anchor.month() - 1);
            let from_ym =
                i64::from(effective_from.year()) * 12 + i64::from(effective_from.month() - 1);
            let to_ym = i64::from(to.year()) * 12 + i64::from(to.month() - 1);

            let diff = from_ym - anchor_ym;
            let rem = diff.rem_euclid(step);
            let mut ym = anchor_ym + if rem == 0 { diff } else { diff + (step - rem) };

            let mut out = Vec::new();
            while ym <= to_ym {
                let year = ym.div_euclid(12) as i32;
                let month = (ym.rem_euclid(12) + 1) as u32;
                if let Some(date) = resolve_monthly_date(year, month, *mode) {
                    if date >= effective_from && date <= to {
                        out.push(date);
                    }
                }
                ym += step;
            }
            Ok(out)
        }
        RecurrenceRule::Yearly {
            interval,
            month,
            day,
        } => {
            let step = i64::from(*interval);
            let anchor_year = i64::from(anchor.year());
            let from_year = i64::from(effective_from.year());
            let to_year = i64::from(to.year());

            let diff = from_year - anchor_year;
            let rem = diff.rem_euclid(step);
            let mut year = anchor_year + if rem == 0 { diff } else { diff + (step - rem) };

            let mut out = Vec::new();
            while year <= to_year {
                let y = year as i32;
                let m = u32::from(*month);
                let max_day = days_in_solar_month(y, m);
                let resolved_day = u32::from(*day).min(max_day);
                if let Some(date) = NaiveDate::from_ymd_opt(y, m, resolved_day) {
                    if date >= effective_from && date <= to {
                        out.push(date);
                    }
                }
                year += step;
            }
            Ok(out)
        }
        RecurrenceRule::LunarYearly {
            month,
            day,
            repeat_leap_month,
            clamp_short_month,
        } => project_lunar_yearly(
            anchor,
            from,
            to,
            *month,
            *day,
            *repeat_leap_month,
            *clamp_short_month,
        ),
        RecurrenceRule::LunarMonthly {
            day,
            clamp_short_month,
        } => project_lunar_monthly(anchor, from, to, *day, *clamp_short_month),
        RecurrenceRule::CnWorkday => {
            let mut out = Vec::new();
            let mut cursor = effective_from;
            while cursor <= to {
                if cal.is_cn_workday(cursor) {
                    out.push(cursor);
                }
                match cursor.succ_opt() {
                    Some(next) => cursor = next,
                    None => break,
                }
            }
            Ok(out)
        }
        RecurrenceRule::CnHoliday => {
            let mut out = Vec::new();
            let mut cursor = effective_from;
            while cursor <= to {
                if cal.is_cn_holiday(cursor) {
                    out.push(cursor);
                }
                match cursor.succ_opt() {
                    Some(next) => cursor = next,
                    None => break,
                }
            }
            Ok(out)
        }
        RecurrenceRule::AfterCompletion { .. } => Ok(vec![anchor]),
    }
}

fn resolve_monthly_date(year: i32, month: u32, mode: MonthlyMode) -> Option<NaiveDate> {
    let month_len = days_in_solar_month(year, month);
    match mode {
        MonthlyMode::DayOfMonth(day) => {
            let resolved = u32::from(day).min(month_len);
            NaiveDate::from_ymd_opt(year, month, resolved)
        }
        MonthlyMode::NthWeekday { nth, weekday } => {
            let target_wd = u32::from(weekday);
            if nth > 0 {
                let first = NaiveDate::from_ymd_opt(year, month, 1)?;
                let first_wd = first.weekday().number_from_monday();
                let delta = (target_wd + 7 - first_wd) % 7;
                let day = 1 + delta + 7 * ((nth - 1) as u32);
                if day <= month_len {
                    NaiveDate::from_ymd_opt(year, month, day)
                } else {
                    None
                }
            } else {
                let last = NaiveDate::from_ymd_opt(year, month, month_len)?;
                let last_wd = last.weekday().number_from_monday();
                let back = (last_wd + 7 - target_wd) % 7;
                let total_back = back + 7 * ((-nth - 1) as u32);
                if total_back < month_len {
                    NaiveDate::from_ymd_opt(year, month, month_len - total_back)
                } else {
                    None
                }
            }
        }
    }
}

fn days_in_solar_month(year: i32, month: u32) -> u32 {
    let next_month_first = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    next_month_first
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(28)
}

fn advance_after_completion(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    task: &TaskScheduleRow,
    interval_days: u32,
    completed_at_ms: i64,
    now: i64,
) -> Result<(Option<String>, Option<i64>, Option<i64>)> {
    let completion_date = timestamp_to_local_date(completed_at_ms, task.timezone.as_deref());
    let next_date = Duration::try_days(i64::from(interval_days))
        .and_then(|d| completion_date.checked_add_signed(d))
        .ok_or_else(|| {
            FaroError::Validation(format!(
                "after_completion interval_days ({interval_days}) overflows valid calendar date"
            ))
        })?;
    let next_start_date_str = format_date(next_date);

    let old_anchor = resolve_anchor_date(
        task.start_date.as_deref(),
        task.start_at,
        task.timezone.as_deref(),
    )?;

    let next_end_date = match (task.start_date.as_deref(), task.end_date.as_deref()) {
        (Some(s), Some(e)) => {
            let old_s = parse_date_strict("start_date", s)?;
            let old_e = parse_date_strict("end_date", e)?;
            let span = old_e - old_s;
            let end_d = next_date.checked_add_signed(span).ok_or_else(|| {
                FaroError::Validation(format!(
                    "after_completion end_date overflows valid calendar date for interval_days ({interval_days})"
                ))
            })?;
            Some(format_date(end_d))
        }
        _ => task.end_date.clone(),
    };

    let (next_start_at, next_end_at) = match old_anchor {
        Some(anchor) => project_timestamps(
            anchor,
            next_date,
            task.start_at,
            task.end_at,
            task.timezone.as_deref(),
        ),
        None => (task.start_at, task.end_at),
    };

    let final_start_date = if task.start_date.is_some() || task.start_at.is_none() {
        Some(next_start_date_str)
    } else {
        None
    };

    tx.execute(
        "UPDATE tasks
         SET start_date = ?1, end_date = ?2, start_at = ?3, end_at = ?4, updated_at = ?5
         WHERE id = ?6",
        params![
            final_start_date,
            next_end_date,
            next_start_at,
            next_end_at,
            now,
            task.id
        ],
    )?;

    let patch = json!({
        "start_date": final_start_date,
        "end_date": next_end_date,
        "start_at": next_start_at,
        "end_at": next_end_at,
        "updated_at": now,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "task", &task.id, &patch)?;

    Ok((final_start_date, next_start_at, next_end_at))
}

fn snapshot_and_reset_subtasks(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    task_id: &str,
    now: i64,
) -> Result<Option<String>> {
    let mut stmt = tx.prepare(
        "WITH RECURSIVE descendants(id, depth, sort_order) AS (
            SELECT id, depth, sort_order
            FROM tasks
            WHERE parent_task_id = ?1 AND deleted_at IS NULL
            UNION ALL
            SELECT t.id, t.depth, t.sort_order
            FROM tasks t
            JOIN descendants d ON t.parent_task_id = d.id
            WHERE t.deleted_at IS NULL
        )
        SELECT t.id, t.title, t.status, t.completed_at
        FROM tasks t
        JOIN descendants d ON t.id = d.id
        ORDER BY d.depth ASC, d.sort_order ASC, t.id ASC",
    )?;
    let rows = stmt
        .query_map([task_id], |row| {
            Ok(SubtaskSnapshotEntry {
                id: row.get(0)?,
                title: row.get(1)?,
                status: row.get(2)?,
                completed_at: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    if rows.is_empty() {
        return Ok(None);
    }

    let snapshot_json = serde_json::to_string(&rows)
        .map_err(|e| FaroError::Validation(format!("failed to serialize subtask snapshot: {e}")))?;

    for entry in &rows {
        if entry.status == TaskStatus::Done.as_str() {
            tx.execute(
                "UPDATE tasks SET status = 'todo', completed_at = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, entry.id],
            )?;
            let patch = json!({
                "status": TaskStatus::Todo.as_str(),
                "completed_at": Value::Null,
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, device_id, hlc, "task", &entry.id, &patch)?;
        }
    }

    Ok(Some(snapshot_json))
}

fn load_stored_occurrences(
    conn: &Connection,
    task_id: &str,
) -> Result<HashMap<String, StoredOccurrence>> {
    let mut stmt = conn.prepare(
        "SELECT occurrence_key, status, override_start_date, override_start_at, override_end_at
         FROM task_occurrences
         WHERE task_id = ?1 AND deleted_at IS NULL",
    )?;
    let rows = stmt
        .query_map([task_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<i64>>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut map = HashMap::with_capacity(rows.len());
    for (occurrence_key, status_raw, override_start_date, override_start_at, override_end_at) in
        rows
    {
        let status = OccurrenceStatus::parse(&status_raw)?;
        map.insert(
            occurrence_key.clone(),
            StoredOccurrence {
                occurrence_key,
                status,
                override_start_date,
                override_start_at,
                override_end_at,
            },
        );
    }
    Ok(map)
}

fn fetch_active_task_schedule(tx: &Transaction<'_>, task_id: &str) -> Result<TaskScheduleRow> {
    let row = tx
        .query_row(
            "SELECT id, start_date, end_date, start_at, end_at, timezone, recurrence_rule_json, deleted_at
             FROM tasks
             WHERE id = ?1",
            [task_id],
            |r| {
                Ok(TaskScheduleRow {
                    id: r.get(0)?,
                    start_date: r.get(1)?,
                    end_date: r.get(2)?,
                    start_at: r.get(3)?,
                    end_at: r.get(4)?,
                    timezone: r.get(5)?,
                    recurrence_rule_json: r.get(6)?,
                    deleted_at: r.get(7)?,
                })
            },
        )
        .optional()?;

    match row {
        None => Err(FaroError::NotFound(format!("task {task_id}"))),
        Some(t) if t.deleted_at.is_some() => Err(FaroError::Validation(format!(
            "cannot modify occurrence of deleted task {task_id}"
        ))),
        Some(t) => Ok(t),
    }
}

fn resolve_anchor_date(
    start_date: Option<&str>,
    start_at: Option<i64>,
    timezone: Option<&str>,
) -> Result<Option<NaiveDate>> {
    if let Some(raw) = start_date {
        return parse_date_strict("start_date", raw).map(Some);
    }
    Ok(start_at.map(|ts| timestamp_to_local_date(ts, timezone)))
}

fn resolve_override_timestamps(
    anchor: Option<NaiveDate>,
    effective_date: NaiveDate,
    task: &Task,
    override_start_at: Option<i64>,
    override_end_at: Option<i64>,
) -> (Option<i64>, Option<i64>) {
    let (proj_start_at, proj_end_at) = match anchor {
        Some(anchor_date) => project_timestamps(
            anchor_date,
            effective_date,
            task.start_at,
            task.end_at,
            task.timezone.as_deref(),
        ),
        None => (None, None),
    };

    let start_at = override_start_at.or(proj_start_at);
    let end_at = match (override_start_at, override_end_at) {
        (_, Some(oe)) => Some(oe),
        (Some(os), None) => match (task.start_at, task.end_at) {
            (Some(s), Some(e)) => Some(os.saturating_add(e.saturating_sub(s))),
            _ => None,
        },
        (None, None) => proj_end_at,
    };

    (start_at, end_at)
}

pub(crate) fn has_stored_occurrence(conn: &Connection, task_id: &str) -> Result<bool> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM task_occurrences WHERE task_id = ?1 AND deleted_at IS NULL LIMIT 1",
            [task_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(exists.is_some())
}

pub(crate) fn project_timestamps(
    anchor: NaiveDate,
    target: NaiveDate,
    start_at: Option<i64>,
    end_at: Option<i64>,
    timezone: Option<&str>,
) -> (Option<i64>, Option<i64>) {
    let delta_days = (target - anchor).num_days();
    let proj_start = start_at.map(|s| shift_timestamp_by_days(s, delta_days, timezone));
    let proj_end = match (start_at, end_at, proj_start) {
        (Some(s), Some(e), Some(ps)) => Some(ps.saturating_add(e.saturating_sub(s))),
        (None, Some(e), _) => Some(shift_timestamp_by_days(e, delta_days, timezone)),
        _ => None,
    };
    (proj_start, proj_end)
}

fn shift_timestamp_by_days(timestamp_ms: i64, delta_days: i64, timezone: Option<&str>) -> i64 {
    if delta_days == 0 {
        return timestamp_ms;
    }
    if let Some(tz) = timezone.and_then(|s| s.parse::<Tz>().ok()) {
        if let Some(dt_utc) = Utc.timestamp_millis_opt(timestamp_ms).single() {
            let local = dt_utc.with_timezone(&tz);
            if let Some(target_date) =
                Duration::try_days(delta_days).and_then(|d| local.date_naive().checked_add_signed(d))
            {
                let target_naive = target_date.and_time(local.time());
                let mapped = tz
                    .from_local_datetime(&target_naive)
                    .earliest()
                    .or_else(|| tz.from_local_datetime(&target_naive).latest());
                if let Some(dt) = mapped {
                    return dt.timestamp_millis();
                }
            }
        }
    }
    timestamp_ms.saturating_add(delta_days.saturating_mul(MS_PER_DAY))
}

fn timestamp_to_local_date(timestamp_ms: i64, task_tz: Option<&str>) -> NaiveDate {
    let dt_utc = Utc
        .timestamp_millis_opt(timestamp_ms)
        .single()
        .unwrap_or(chrono::DateTime::UNIX_EPOCH);
    let tz = task_tz
        .and_then(|s| s.parse::<Tz>().ok())
        .unwrap_or(chrono_tz::UTC);
    dt_utc.with_timezone(&tz).date_naive()
}

fn occurrence_entity_id(task_id: &str, occurrence_key: &str) -> String {
    format!("{task_id}:{occurrence_key}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CreateTaskInput, FaroDb, FaroError, TaskRepo};

    #[test]
    fn extreme_u32_intervals_do_not_panic() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let daily_extreme = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Extreme Daily".into(),
                start_date: Some("2026-12-25".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Daily { interval: u32::MAX }
                        .to_json()
                        .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let occs = RecurrenceEngine::project_occurrences(
            &db,
            &daily_extreme,
            NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(),
            NaiveDate::from_ymd_opt(2027, 1, 5).unwrap(),
            &cal,
        )
        .unwrap();
        assert!(occs.is_empty());

        let weekly_extreme = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Extreme Weekly".into(),
                start_date: Some("2026-12-25".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Weekly {
                        interval: u32::MAX,
                        weekdays: vec![5],
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let w_occs = RecurrenceEngine::project_occurrences(
            &db,
            &weekly_extreme,
            NaiveDate::from_ymd_opt(2026, 12, 26).unwrap(),
            NaiveDate::from_ymd_opt(2027, 1, 5).unwrap(),
            &cal,
        )
        .unwrap();
        assert!(w_occs.is_empty());

        let after_extreme = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Extreme AfterCompletion".into(),
                start_date: Some("2026-12-25".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::AfterCompletion {
                        interval_days: u32::MAX,
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let err = RecurrenceEngine::complete_occurrence(
            &db,
            &after_extreme.id,
            "2026-12-25",
            Utc::now().timestamp_millis(),
        )
        .unwrap_err();
        assert!(matches!(err, FaroError::Validation(_)));
    }

    #[test]
    fn resolve_pending_occurrence_picks_upcoming_monday_when_checked_on_sunday() {
        use chrono_tz::Asia::Shanghai;

        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        // Monday-only recurring task starting Monday 2026-12-28 (checked on Sunday 2026-12-27)
        let future_mon = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Monday Sync".into(),
                start_date: Some("2026-12-28".into()),
                is_all_day: true,
                timezone: Some("Asia/Shanghai".into()),
                recurrence_rule_json: Some(
                    RecurrenceRule::Weekly {
                        interval: 1,
                        weekdays: vec![1],
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();

        let sunday_ms = Shanghai
            .with_ymd_and_hms(2026, 12, 27, 10, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();

        let key_future = RecurrenceEngine::resolve_pending_occurrence_key(
            &db,
            &future_mon.id,
            sunday_ms,
            "Asia/Shanghai",
            &cal,
        )
        .unwrap();
        assert_eq!(key_future, "2026-12-28");

        // Also when anchored on prior Monday 2026-12-21 that is already completed -> picks next Monday 2026-12-28
        let ongoing_mon = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Ongoing Monday Sync".into(),
                start_date: Some("2026-12-21".into()),
                is_all_day: true,
                timezone: Some("Asia/Shanghai".into()),
                recurrence_rule_json: Some(
                    RecurrenceRule::Weekly {
                        interval: 1,
                        weekdays: vec![1],
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        RecurrenceEngine::complete_occurrence(&db, &ongoing_mon.id, "2026-12-21", sunday_ms)
            .unwrap();

        let key_next = RecurrenceEngine::resolve_pending_occurrence_key(
            &db,
            &ongoing_mon.id,
            sunday_ms,
            "Asia/Shanghai",
            &cal,
        )
        .unwrap();
        assert_eq!(key_next, "2026-12-28");
    }
}
