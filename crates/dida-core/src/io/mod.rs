pub mod backup;
pub mod ics;
pub mod ticktick_csv;

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::db::DidaDb;
use crate::error::Result;
use crate::models::TaskStatus;
use crate::recurrence::{MonthlyMode, RecurrenceRule};

pub use backup::{
    export_full_backup_json, import_full_backup_json, run_auto_rolling_backup, AutoBackupOutcome,
    BackupRestoreMode, BackupRestoreSummary,
};
pub use ics::{import_ics, preview_ics};
pub use ticktick_csv::{import_ticktick_csv, preview_ticktick_csv};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPreview {
    pub format: String,
    pub list_names: Vec<String>,
    pub total_items: usize,
    pub subtask_count: usize,
    pub duplicate_count: usize,
    pub sample_titles: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportResult {
    pub imported_lists: usize,
    pub imported_tasks: usize,
    pub imported_subtasks: usize,
    pub skipped_duplicates: usize,
    pub warnings: Vec<String>,
}

pub(crate) type DupKey = (String, Option<String>, Option<String>, Option<i64>);

pub(crate) fn strip_utf8_bom(raw: &str) -> &str {
    raw.strip_prefix('\u{feff}').unwrap_or(raw)
}

pub(crate) fn make_dup_key(
    title: &str,
    list_id: Option<&str>,
    start_date: Option<&str>,
    start_at: Option<i64>,
) -> DupKey {
    (
        title.trim().to_string(),
        list_id.map(str::to_string),
        start_date.map(str::to_string),
        start_at,
    )
}

pub(crate) fn load_existing_dup_map(conn: &Connection) -> Result<HashMap<DupKey, String>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, list_id, start_date, start_at
         FROM tasks
         WHERE deleted_at IS NULL",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<i64>>(4)?,
        ))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (id, title, list_id, start_date, start_at) = row?;
        let key = (title.trim().to_string(), list_id, start_date, start_at);
        map.entry(key).or_insert(id);
    }
    Ok(map)
}

pub(crate) fn load_active_list_name_map(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT id, name FROM lists WHERE deleted_at IS NULL")?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    let mut map = HashMap::new();
    for row in rows {
        let (id, name) = row?;
        map.entry(name.trim().to_lowercase()).or_insert(id);
    }
    Ok(map)
}

pub(crate) fn resolve_or_create_folder_in_tx(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    folder_name: &str,
    cache: &mut HashMap<String, String>,
    now: i64,
) -> Result<String> {
    let trimmed = folder_name.trim();
    let lower = trimmed.to_lowercase();
    if let Some(id) = cache.get(&lower) {
        return Ok(id.clone());
    }
    let existing: Option<String> = tx
        .query_row(
            "SELECT id FROM list_folders WHERE LOWER(name) = ?1 AND deleted_at IS NULL LIMIT 1",
            [lower.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        cache.insert(lower, id.clone());
        return Ok(id);
    }
    let id = Uuid::now_v7().to_string();
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO list_folders (id, name, sort_order, is_collapsed, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, 0, 0, ?3, ?3, NULL)",
        params![id, trimmed, now],
    )?;
    let patch = json!({
        "id": id,
        "name": trimmed,
        "sort_order": 0,
        "is_collapsed": false,
        "created_at": now,
        "updated_at": now,
        "deleted_at": Value::Null,
    })
    .to_string();
    DidaDb::record_sync_op(tx, device_id, hlc, "list_folder", &id, &patch)?;
    cache.insert(lower, id.clone());
    Ok(id)
}

pub(crate) fn resolve_or_create_list_in_tx(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    list_name: &str,
    folder_name: Option<&str>,
    folder_cache: &mut HashMap<String, String>,
    list_cache: &mut HashMap<String, String>,
    now: i64,
) -> Result<(String, bool)> {
    let trimmed = list_name.trim();
    let lower = trimmed.to_lowercase();
    if let Some(id) = list_cache.get(&lower) {
        return Ok((id.clone(), false));
    }
    let existing: Option<String> = tx
        .query_row(
            "SELECT id FROM lists WHERE LOWER(name) = ?1 AND deleted_at IS NULL LIMIT 1",
            [lower.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        list_cache.insert(lower, id.clone());
        return Ok((id, false));
    }
    let folder_id = match folder_name {
        Some(fname) => Some(resolve_or_create_folder_in_tx(
            tx,
            device_id,
            alloc_hlc,
            fname,
            folder_cache,
            now,
        )?),
        None => None,
    };
    let id = Uuid::now_v7().to_string();
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO lists (id, folder_id, name, color, icon, sort_order, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, NULL, NULL, 0, ?4, ?4, NULL)",
        params![id, folder_id, trimmed, now],
    )?;
    let patch = json!({
        "id": id,
        "folder_id": folder_id,
        "name": trimmed,
        "color": Value::Null,
        "icon": Value::Null,
        "sort_order": 0,
        "created_at": now,
        "updated_at": now,
        "deleted_at": Value::Null,
    })
    .to_string();
    DidaDb::record_sync_op(tx, device_id, hlc, "list", &id, &patch)?;
    list_cache.insert(lower, id.clone());
    Ok((id, true))
}

pub(crate) fn mark_task_done_in_tx(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    task_id: &str,
    completed_at: i64,
    now: i64,
) -> Result<()> {
    let hlc = alloc_hlc();
    tx.execute(
        "UPDATE tasks SET status = 'done', completed_at = ?1, updated_at = ?2 WHERE id = ?3",
        params![completed_at, now, task_id],
    )?;
    let patch = json!({
        "status": TaskStatus::Done.as_str(),
        "completed_at": completed_at,
        "updated_at": now,
    })
    .to_string();
    DidaDb::record_sync_op(tx, device_id, hlc, "task", task_id, &patch)?;
    Ok(())
}

pub(crate) fn resolve_local_ms(naive: NaiveDateTime, zone: Tz) -> i64 {
    if let Some(dt) = zone.from_local_datetime(&naive).earliest() {
        return dt.timestamp_millis();
    }
    for mins in 1..=180 {
        let shifted = naive + Duration::minutes(mins);
        if let Some(dt) = zone.from_local_datetime(&shifted).earliest() {
            return dt.timestamp_millis();
        }
    }
    naive.and_utc().timestamp_millis()
}

pub(crate) fn parse_compact_date(raw: &str) -> Option<NaiveDate> {
    if raw.len() != 8 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    NaiveDate::parse_from_str(raw, "%Y%m%d").ok()
}

pub(crate) fn parse_compact_naive_datetime(raw: &str) -> Option<NaiveDateTime> {
    if let Ok(dt) = NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%S") {
        return Some(dt);
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M") {
        return Some(dt);
    }
    if let Some(date) = parse_compact_date(raw) {
        return Some(date.and_time(NaiveTime::from_hms_opt(0, 0, 0)?));
    }
    None
}

pub(crate) fn parse_rrule_string(
    raw: &str,
    start_date: Option<NaiveDate>,
) -> std::result::Result<Option<RecurrenceRule>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let body = match trimmed.get(..6) {
        Some(prefix) if prefix.eq_ignore_ascii_case("RRULE:") => &trimmed[6..],
        _ => trimmed,
    };
    if body.trim().is_empty() {
        return Ok(None);
    }

    let mut freq: Option<String> = None;
    let mut interval: u32 = 1;
    let mut byday: Option<String> = None;
    let mut bymonthday: Option<u8> = None;
    let mut bymonth: Option<u8> = None;

    for part in body.split(';') {
        let entry = part.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((k, v)) = entry.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_uppercase();
        let val = v.trim();
        match key.as_str() {
            "FREQ" => freq = Some(val.to_ascii_uppercase()),
            "INTERVAL" => {
                interval = val
                    .parse::<u32>()
                    .map_err(|_| format!("invalid RRULE INTERVAL '{val}'"))?;
                if interval == 0 {
                    return Err("RRULE INTERVAL must be >= 1".into());
                }
            }
            "BYDAY" => byday = Some(val.to_ascii_uppercase()),
            "BYMONTHDAY" => {
                let first = val.split(',').next().unwrap_or(val).trim();
                let parsed = first
                    .parse::<i8>()
                    .map_err(|_| format!("invalid RRULE BYMONTHDAY '{first}'"))?;
                if (1..=31).contains(&parsed) {
                    bymonthday = Some(parsed as u8);
                } else {
                    return Err(format!("unsupported RRULE BYMONTHDAY '{first}'"));
                }
            }
            "BYMONTH" => {
                let first = val.split(',').next().unwrap_or(val).trim();
                let parsed = first
                    .parse::<u8>()
                    .map_err(|_| format!("invalid RRULE BYMONTH '{first}'"))?;
                if (1..=12).contains(&parsed) {
                    bymonth = Some(parsed);
                } else {
                    return Err(format!("unsupported RRULE BYMONTH '{first}'"));
                }
            }
            _ => {}
        }
    }

    let Some(freq_str) = freq else {
        return Err(format!("missing FREQ in RRULE '{trimmed}'"));
    };

    let rule = match freq_str.as_str() {
        "DAILY" => RecurrenceRule::Daily { interval },
        "WEEKLY" => {
            let mut weekdays = Vec::new();
            if let Some(raw_days) = byday {
                for tok in raw_days.split(',') {
                    let t = tok.trim();
                    if !t.is_ascii() {
                        return Err(format!("invalid RRULE BYDAY token '{t}'"));
                    }
                    let code = if t.len() >= 2 { &t[t.len() - 2..] } else { t };
                    if let Some(wd) = parse_ics_weekday(code) {
                        if !weekdays.contains(&wd) {
                            weekdays.push(wd);
                        }
                    } else {
                        return Err(format!("invalid RRULE BYDAY token '{t}'"));
                    }
                }
            }
            if weekdays.is_empty() {
                let default_wd = start_date
                    .map(|d| d.weekday().number_from_monday() as u8)
                    .unwrap_or(1);
                weekdays.push(default_wd);
            }
            weekdays.sort_unstable();
            RecurrenceRule::Weekly { interval, weekdays }
        }
        "MONTHLY" => {
            let mode = if let Some(raw_days) = byday {
                let first = raw_days.split(',').next().unwrap_or("").trim();
                if !first.is_ascii() {
                    return Err(format!("invalid RRULE monthly BYDAY '{first}'"));
                }
                if first.len() > 2 {
                    let (ord_str, code) = first.split_at(first.len() - 2);
                    let nth = ord_str
                        .parse::<i8>()
                        .map_err(|_| format!("invalid RRULE monthly BYDAY '{first}'"))?;
                    let weekday = parse_ics_weekday(code)
                        .ok_or_else(|| format!("invalid RRULE monthly weekday '{code}'"))?;
                    MonthlyMode::NthWeekday { nth, weekday }
                } else {
                    let day = bymonthday
                        .or_else(|| start_date.map(|d| d.day() as u8))
                        .unwrap_or(1);
                    MonthlyMode::DayOfMonth(day)
                }
            } else {
                let day = bymonthday
                    .or_else(|| start_date.map(|d| d.day() as u8))
                    .unwrap_or(1);
                MonthlyMode::DayOfMonth(day)
            };
            RecurrenceRule::Monthly { interval, mode }
        }
        "YEARLY" => {
            let month = bymonth
                .or_else(|| start_date.map(|d| d.month() as u8))
                .unwrap_or(1);
            let day = bymonthday
                .or_else(|| start_date.map(|d| d.day() as u8))
                .unwrap_or(1);
            RecurrenceRule::Yearly {
                interval,
                month,
                day,
            }
        }
        other => {
            return Err(format!("unsupported RRULE FREQ '{other}'"));
        }
    };

    rule.validate().map_err(|e| e.to_string())?;
    Ok(Some(rule))
}

fn parse_ics_weekday(code: &str) -> Option<u8> {
    match code {
        "MO" => Some(1),
        "TU" => Some(2),
        "WE" => Some(3),
        "TH" => Some(4),
        "FR" => Some(5),
        "SA" => Some(6),
        "SU" => Some(7),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rrule_string_handles_non_ascii_without_panicking() {
        for raw in [
            "a每星期",
            "RRULE:FREQ=WEEKLY;BYDAY=周一",
            "FREQ=WEEKLY;BYDAY=周A",
            "FREQ=MONTHLY;BYDAY=第2周",
            "FREQ=MONTHLY;BYDAY=1周",
            "每周一",
        ] {
            assert!(
                parse_rrule_string(raw, None).is_err(),
                "expected Err for non-ASCII RRULE input {raw:?}"
            );
        }
    }
}
