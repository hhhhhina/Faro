use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use tyme4rs::tyme::lunar::{LunarDay, LunarMonth, LunarYear};
use tyme4rs::tyme::solar::SolarDay;
use tyme4rs::tyme::Tyme;

use crate::error::{DidaError, Result};

pub const MIN_LUNAR_YEAR: i32 = 1900;
pub const MAX_LUNAR_YEAR: i32 = 2100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LunarDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub is_leap: bool,
}

pub fn solar_to_lunar(date: NaiveDate) -> Result<LunarDate> {
    let year = date.year();
    if !(MIN_LUNAR_YEAR..=MAX_LUNAR_YEAR).contains(&year) {
        return Err(DidaError::Validation(format!(
            "solar date {date} out of supported lunar range ({MIN_LUNAR_YEAR}..={MAX_LUNAR_YEAR})"
        )));
    }
    let solar = SolarDay::new(year as isize, date.month() as usize, date.day() as usize)
        .map_err(|e| DidaError::Validation(format!("invalid solar date {date}: {e}")))?;
    let lunar = solar.get_lunar_day();
    let lunar_month = lunar.get_lunar_month();
    Ok(LunarDate {
        year: lunar.get_year() as i32,
        month: lunar_month.get_month() as u8,
        day: lunar.get_day() as u8,
        is_leap: lunar_month.is_leap(),
    })
}

pub fn lunar_to_solar(
    lunar_year: i32,
    month: u8,
    day: u8,
    is_leap: bool,
    clamp_short_month: bool,
) -> Result<Option<NaiveDate>> {
    if !(MIN_LUNAR_YEAR..=MAX_LUNAR_YEAR).contains(&lunar_year) {
        return Err(DidaError::Validation(format!(
            "lunar year {lunar_year} out of supported range ({MIN_LUNAR_YEAR}..={MAX_LUNAR_YEAR})"
        )));
    }
    if !(1..=12).contains(&month) {
        return Err(DidaError::Validation(format!(
            "lunar month must be in 1..=12, got {month}"
        )));
    }
    if !(1..=30).contains(&day) {
        return Err(DidaError::Validation(format!(
            "lunar day must be in 1..=30, got {day}"
        )));
    }

    if is_leap && LunarYear::from_year(lunar_year as isize).get_leap_month() != month as usize {
        return Ok(None);
    }

    let month_value = if is_leap {
        -(month as isize)
    } else {
        month as isize
    };
    let lunar_month = LunarMonth::new(lunar_year as isize, month_value)
        .map_err(|e| DidaError::Validation(format!("invalid lunar month: {e}")))?;
    let day_count = lunar_month.get_day_count() as u8;
    let resolved_day = if day > day_count {
        if clamp_short_month {
            day_count
        } else {
            return Ok(None);
        }
    } else {
        day
    };

    let lunar_day = LunarDay::new(lunar_year as isize, month_value, resolved_day as usize)
        .map_err(|e| DidaError::Validation(format!("invalid lunar day: {e}")))?;
    let solar = lunar_day.get_solar_day();
    solar_day_to_naive(solar).map(Some)
}

pub fn resolve_lunar_yearly_dates(
    lunar_year: i32,
    month: u8,
    day: u8,
    repeat_leap_month: bool,
    clamp_short_month: bool,
) -> Result<Vec<NaiveDate>> {
    let mut dates = Vec::with_capacity(2);
    if let Some(regular) = lunar_to_solar(lunar_year, month, day, false, clamp_short_month)? {
        dates.push(regular);
    }
    if repeat_leap_month {
        if let Some(leap) = lunar_to_solar(lunar_year, month, day, true, clamp_short_month)? {
            dates.push(leap);
        }
    }
    Ok(dates)
}

pub fn project_lunar_yearly(
    anchor: NaiveDate,
    from: NaiveDate,
    to: NaiveDate,
    month: u8,
    day: u8,
    repeat_leap_month: bool,
    clamp_short_month: bool,
) -> Result<Vec<NaiveDate>> {
    let effective_from = from.max(anchor);
    if effective_from > to {
        return Ok(Vec::new());
    }

    let start_year = (solar_to_lunar(effective_from)?.year - 1).max(MIN_LUNAR_YEAR);
    let end_year = (solar_to_lunar(to)?.year + 1).min(MAX_LUNAR_YEAR);

    let mut out = Vec::new();
    for ly in start_year..=end_year {
        for date in
            resolve_lunar_yearly_dates(ly, month, day, repeat_leap_month, clamp_short_month)?
        {
            if date >= effective_from && date <= to {
                out.push(date);
            }
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

pub fn project_lunar_monthly(
    anchor: NaiveDate,
    from: NaiveDate,
    to: NaiveDate,
    day: u8,
    clamp_short_month: bool,
) -> Result<Vec<NaiveDate>> {
    if !(1..=30).contains(&day) {
        return Err(DidaError::Validation(format!(
            "lunar day must be in 1..=30, got {day}"
        )));
    }
    let effective_from = from.max(anchor);
    if effective_from > to {
        return Ok(Vec::new());
    }

    let start_lunar = solar_to_lunar(effective_from)?;
    let start_month_val = if start_lunar.is_leap {
        -(start_lunar.month as isize)
    } else {
        start_lunar.month as isize
    };
    let mut lm = LunarMonth::new(start_lunar.year as isize, start_month_val)
        .map_err(|e| DidaError::Validation(format!("invalid lunar month: {e}")))?
        .next(-1);

    let mut out = Vec::new();
    loop {
        let first_solar = solar_day_to_naive(lm.get_first_day().get_solar_day())?;
        if first_solar > to {
            break;
        }
        let year = lm.get_year() as i32;
        if year > MAX_LUNAR_YEAR {
            break;
        }
        if year >= MIN_LUNAR_YEAR {
            let day_count = lm.get_day_count() as u8;
            let resolved_day = if day > day_count {
                if clamp_short_month {
                    Some(day_count)
                } else {
                    None
                }
            } else {
                Some(day)
            };
            if let Some(d) = resolved_day {
                let lunar_day =
                    LunarDay::new(lm.get_year(), lm.get_month_value(), d as usize)
                        .map_err(|e| DidaError::Validation(format!("invalid lunar day: {e}")))?;
                let solar = solar_day_to_naive(lunar_day.get_solar_day())?;
                if solar >= effective_from && solar <= to {
                    out.push(solar);
                }
            }
        }
        lm = lm.next(1);
    }

    out.sort();
    out.dedup();
    Ok(out)
}

fn solar_day_to_naive(solar: SolarDay) -> Result<NaiveDate> {
    NaiveDate::from_ymd_opt(
        solar.get_year() as i32,
        solar.get_month() as u32,
        solar.get_day() as u32,
    )
    .ok_or_else(|| {
        DidaError::Validation(format!(
            "converted solar date out of range: {}-{}-{}",
            solar.get_year(),
            solar.get_month(),
            solar.get_day()
        ))
    })
}
