use chrono::{Duration, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::planning::conflicts::{
    day_bounds_ms, parse_hhmm, parse_tz, projected_timed_blocks, resolve_local_dt_ms,
};
use crate::recurrence::HolidayCalendar;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSlot {
    pub start_at: i64,
    pub end_at: i64,
    pub duration_minutes: u32,
}

#[allow(clippy::too_many_arguments)]
pub fn find_free_slots(
    db: &FaroDb,
    from: NaiveDate,
    to: NaiveDate,
    work_start_hhmm: &str,
    work_end_hhmm: &str,
    min_minutes: u32,
    tz: &str,
    cal: &HolidayCalendar,
) -> Result<Vec<TimeSlot>> {
    if from > to {
        return Err(FaroError::Validation(format!(
            "find_free_slots from ({from}) cannot be after to ({to})"
        )));
    }
    let zone = parse_tz(tz)?;
    let (ws_h, ws_m) = parse_hhmm("work_start_hhmm", work_start_hhmm)?;
    let (we_h, we_m) = parse_hhmm("work_end_hhmm", work_end_hhmm)?;
    if (we_h, we_m) <= (ws_h, ws_m) {
        return Err(FaroError::Validation(format!(
            "work_end_hhmm ('{work_end_hhmm}') must be after work_start_hhmm ('{work_start_hhmm}')"
        )));
    }

    let work_start = NaiveTime::from_hms_opt(ws_h, ws_m, 0).expect("validated HH:MM");
    let work_end = NaiveTime::from_hms_opt(we_h, we_m, 0).expect("validated HH:MM");
    let min_ms = i64::from(min_minutes) * 60_000;

    let range_start_ms = day_bounds_ms(from, zone)?.0;
    let range_end_ms = day_bounds_ms(to, zone)?.1;

    let conn = db.conn();
    let busy_blocks =
        projected_timed_blocks(&conn, from, to, range_start_ms, range_end_ms, None, cal)?;

    let mut free_slots = Vec::new();
    let mut cursor_date = from;
    while cursor_date <= to {
        let win_start = resolve_local_dt_ms(cursor_date, work_start, zone);
        let win_end = resolve_local_dt_ms(cursor_date, work_end, zone);

        if win_end > win_start {
            let mut clamped: Vec<(i64, i64)> = busy_blocks
                .iter()
                .filter_map(|b| {
                    if b.start_at < win_end && b.end_at > win_start {
                        Some((b.start_at.max(win_start), b.end_at.min(win_end)))
                    } else {
                        None
                    }
                })
                .collect();

            clamped.sort_unstable();
            let mut merged: Vec<(i64, i64)> = Vec::with_capacity(clamped.len());
            for (s, e) in clamped {
                if let Some(last) = merged.last_mut() {
                    if s <= last.1 {
                        last.1 = last.1.max(e);
                        continue;
                    }
                }
                merged.push((s, e));
            }

            let mut cursor = win_start;
            for (bs, be) in merged {
                if bs > cursor {
                    let dur_ms = bs - cursor;
                    if dur_ms > 0 && dur_ms >= min_ms {
                        free_slots.push(TimeSlot {
                            start_at: cursor,
                            end_at: bs,
                            duration_minutes: (dur_ms / 60_000) as u32,
                        });
                    }
                }
                cursor = cursor.max(be);
            }
            if win_end > cursor {
                let dur_ms = win_end - cursor;
                if dur_ms > 0 && dur_ms >= min_ms {
                    free_slots.push(TimeSlot {
                        start_at: cursor,
                        end_at: win_end,
                        duration_minutes: (dur_ms / 60_000) as u32,
                    });
                }
            }
        }

        cursor_date += Duration::days(1);
    }

    Ok(free_slots)
}
