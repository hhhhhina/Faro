use chrono::{Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::Connection;

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::models::TaskFilter;
use crate::recurrence::{HolidayCalendar, OccurrenceStatus, RecurrenceEngine};
use crate::repo::TaskRepo;

pub use crate::error::ConflictInfo;

#[derive(Debug, Clone)]
pub(crate) struct TimedBlock {
    pub task_id: String,
    pub title: String,
    pub start_at: i64,
    pub end_at: i64,
}

pub fn detect_conflicts(
    db: &DidaDb,
    start_at: i64,
    end_at: i64,
    exclude_task_id: Option<&str>,
    tz: &str,
    cal: &HolidayCalendar,
) -> Result<Vec<ConflictInfo>> {
    let conn = db.conn();
    detect_conflicts_with_conn(&conn, start_at, end_at, exclude_task_id, tz, cal)
}

pub(crate) fn detect_conflicts_with_conn(
    conn: &Connection,
    start_at: i64,
    end_at: i64,
    exclude_task_id: Option<&str>,
    tz: &str,
    cal: &HolidayCalendar,
) -> Result<Vec<ConflictInfo>> {
    if end_at < start_at {
        return Err(DidaError::Validation(format!(
            "end_at ({end_at}) cannot be before start_at ({start_at})"
        )));
    }
    let zone = parse_tz(tz)?;
    if end_at == start_at {
        return Ok(Vec::new());
    }

    let from_date = ms_to_local_date(start_at, zone);
    // Use end_at - 1 because intervals are half-open [start_at, end_at).
    let to_date = ms_to_local_date(end_at.saturating_sub(1), zone);

    let blocks = projected_timed_blocks(conn, from_date, to_date, start_at, end_at, exclude_task_id, cal)?;
    let mut conflicts = Vec::new();
    for block in blocks {
        if let Some((overlap_start, overlap_end)) =
            interval_overlap(start_at, end_at, block.start_at, block.end_at)
        {
            conflicts.push(ConflictInfo {
                existing_task_id: block.task_id,
                existing_title: block.title,
                overlap_start,
                overlap_end,
            });
        }
    }

    conflicts.sort_by(|a, b| {
        a.overlap_start
            .cmp(&b.overlap_start)
            .then_with(|| a.overlap_end.cmp(&b.overlap_end))
            .then_with(|| a.existing_task_id.cmp(&b.existing_task_id))
    });
    Ok(conflicts)
}

/// Half-open overlap check: `[a_start, a_end)` and `[b_start, b_end)`.
/// Back-to-back intervals (`a_end == b_start` or `b_end == a_start`) and empty
/// intervals (`start >= end`) return `None`.
pub(crate) fn interval_overlap(
    a_start: i64,
    a_end: i64,
    b_start: i64,
    b_end: i64,
) -> Option<(i64, i64)> {
    if a_start >= a_end || b_start >= b_end {
        return None;
    }
    if a_start < b_end && b_start < a_end {
        Some((a_start.max(b_start), a_end.min(b_end)))
    } else {
        None
    }
}

/// Collects all active (`status = 'todo'`, not deleted), non-all-day timed blocks
/// with strictly positive duration (`end_at > start_at`) overlapping `[range_start_ms, range_end_ms)`.
/// Pads projection dates by ±1 day to catch cross-midnight blocks and timezone offsets.
pub(crate) fn projected_timed_blocks(
    conn: &Connection,
    from: NaiveDate,
    to: NaiveDate,
    range_start_ms: i64,
    range_end_ms: i64,
    exclude_task_id: Option<&str>,
    cal: &HolidayCalendar,
) -> Result<Vec<TimedBlock>> {
    let padded_from = from.pred_opt().unwrap_or(from);
    let padded_to = to.succ_opt().unwrap_or(to);

    let tasks = TaskRepo::list_with_conn(
        conn,
        TaskFilter {
            include_done: false,
            include_deleted: false,
            ..Default::default()
        },
    )?;

    let mut blocks = Vec::new();
    for task in tasks {
        if task.is_all_day {
            continue;
        }
        if exclude_task_id == Some(task.id.as_str()) {
            continue;
        }
        if task.start_at.is_none() || task.end_at.is_none() {
            continue;
        }

        let is_recurring = task.recurrence_rule_json.is_some();
        let occs = RecurrenceEngine::project_occurrences_with_conn(
            conn,
            &task,
            padded_from,
            padded_to,
            cal,
        )?;

        if occs.is_empty()
            && !is_recurring
            && !crate::recurrence::projector::has_stored_occurrence(conn, &task.id)?
        {
            if let (Some(s), Some(e)) = (task.start_at, task.end_at) {
                if interval_overlap(s, e, range_start_ms, range_end_ms).is_some() {
                    blocks.push(TimedBlock {
                        task_id: task.id,
                        title: task.title,
                        start_at: s,
                        end_at: e,
                    });
                }
            }
            continue;
        }

        for occ in occs {
            if occ.status != OccurrenceStatus::Todo {
                continue;
            }
            if let (Some(s), Some(e)) = (occ.start_at, occ.end_at) {
                if interval_overlap(s, e, range_start_ms, range_end_ms).is_some() {
                    blocks.push(TimedBlock {
                        task_id: task.id.clone(),
                        title: task.title.clone(),
                        start_at: s,
                        end_at: e,
                    });
                }
            }
        }
    }

    Ok(blocks)
}

pub(crate) fn parse_tz(tz: &str) -> Result<Tz> {
    tz.parse::<Tz>()
        .map_err(|_| DidaError::Validation(format!("invalid timezone '{tz}'")))
}

pub(crate) fn parse_hhmm(field: &str, raw: &str) -> Result<(u32, u32)> {
    let bytes = raw.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return Err(DidaError::Validation(format!(
            "invalid {field} '{raw}': expected HH:MM"
        )));
    }
    let hour: u32 = raw[0..2].parse().map_err(|_| {
        DidaError::Validation(format!("invalid {field} '{raw}': expected HH:MM"))
    })?;
    let minute: u32 = raw[3..5].parse().map_err(|_| {
        DidaError::Validation(format!("invalid {field} '{raw}': expected HH:MM"))
    })?;
    if hour > 23 || minute > 59 {
        return Err(DidaError::Validation(format!(
            "invalid {field} '{raw}': expected 00:00..=23:59"
        )));
    }
    Ok((hour, minute))
}

pub(crate) fn resolve_local_dt_ms(date: NaiveDate, time: NaiveTime, tz: Tz) -> i64 {
    let naive = date.and_time(time);
    if let Some(dt) = tz.from_local_datetime(&naive).earliest() {
        return dt.timestamp_millis();
    }
    // DST spring-forward gap: advance minute-by-minute (up to 3h) to first valid local instant.
    for mins in 1..=180 {
        let shifted = naive + Duration::minutes(mins);
        if let Some(dt) = tz.from_local_datetime(&shifted).earliest() {
            return dt.timestamp_millis();
        }
    }
    naive.and_utc().timestamp_millis()
}

pub(crate) fn day_bounds_ms(date: NaiveDate, tz: Tz) -> Result<(i64, i64)> {
    let midnight = NaiveTime::from_hms_opt(0, 0, 0).expect("valid midnight");
    let next_date = date
        .succ_opt()
        .ok_or_else(|| DidaError::Validation(format!("date overflow after {date}")))?;
    Ok((
        resolve_local_dt_ms(date, midnight, tz),
        resolve_local_dt_ms(next_date, midnight, tz),
    ))
}

pub(crate) fn ms_to_local_date(timestamp_ms: i64, tz: Tz) -> NaiveDate {
    let dt_utc = Utc
        .timestamp_millis_opt(timestamp_ms)
        .single()
        .unwrap_or_else(Utc::now);
    dt_utc.with_timezone(&tz).date_naive()
}
