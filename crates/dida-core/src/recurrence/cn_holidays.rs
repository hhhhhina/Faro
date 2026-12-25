use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use chrono::{Datelike, NaiveDate, Weekday};
use serde::Deserialize;

use crate::error::{DidaError, Result};
use crate::recurrence::parse_date_strict;

const BUNDLED_HOLIDAYS_JSON: &str = include_str!("../../data/cn_holidays.json");

#[derive(Debug, Clone, Default)]
struct YearSchedule {
    holidays: HashSet<NaiveDate>,
    makeup_workdays: HashSet<NaiveDate>,
}

#[derive(Debug, Deserialize)]
struct RawYearSchedule {
    #[serde(default)]
    holidays: Vec<String>,
    #[serde(default)]
    makeup_workdays: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct HolidayCalendar {
    years: HashMap<i32, YearSchedule>,
}

impl HolidayCalendar {
    pub fn bundled() -> Self {
        let years = parse_calendar_json(BUNDLED_HOLIDAYS_JSON)
            .expect("bundled cn_holidays.json must be valid");
        Self { years }
    }

    pub fn load_with_override(path: &Path) -> Result<Self> {
        let mut calendar = Self::bundled();
        let raw = std::fs::read_to_string(path)?;
        let overrides = parse_calendar_json(&raw)?;
        for (year, schedule) in overrides {
            calendar.years.insert(year, schedule);
        }
        Ok(calendar)
    }

    pub fn is_cn_workday(&self, date: NaiveDate) -> bool {
        if let Some(schedule) = self.years.get(&date.year()) {
            if schedule.makeup_workdays.contains(&date) {
                return true;
            }
            if schedule.holidays.contains(&date) {
                return false;
            }
        }
        is_weekday_mon_fri(date)
    }

    pub fn is_cn_holiday(&self, date: NaiveDate) -> bool {
        !self.is_cn_workday(date)
    }

    pub fn is_statutory_holiday(&self, date: NaiveDate) -> bool {
        self.years
            .get(&date.year())
            .is_some_and(|schedule| schedule.holidays.contains(&date))
    }

    pub fn has_year(&self, year: i32) -> bool {
        self.years.contains_key(&year)
    }
}

fn is_weekday_mon_fri(date: NaiveDate) -> bool {
    !matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
}

fn parse_calendar_json(raw: &str) -> Result<HashMap<i32, YearSchedule>> {
    let parsed: BTreeMap<String, RawYearSchedule> = serde_json::from_str(raw)
        .map_err(|e| DidaError::Validation(format!("invalid cn_holidays JSON: {e}")))?;

    let mut result = HashMap::with_capacity(parsed.len());
    for (year_key, raw_schedule) in parsed {
        let year: i32 = year_key.parse().map_err(|_| {
            DidaError::Validation(format!("invalid holiday calendar year key '{year_key}'"))
        })?;
        let mut holidays = HashSet::with_capacity(raw_schedule.holidays.len());
        for s in raw_schedule.holidays {
            let date = parse_date_strict("holiday date", &s)?;
            if date.year() != year {
                return Err(DidaError::Validation(format!(
                    "holiday date '{s}' does not belong to year {year}"
                )));
            }
            holidays.insert(date);
        }

        let mut makeup_workdays = HashSet::with_capacity(raw_schedule.makeup_workdays.len());
        for s in raw_schedule.makeup_workdays {
            let date = parse_date_strict("makeup_workday date", &s)?;
            if date.year() != year {
                return Err(DidaError::Validation(format!(
                    "makeup_workday date '{s}' does not belong to year {year}"
                )));
            }
            if holidays.contains(&date) {
                return Err(DidaError::Validation(format!(
                    "date '{s}' cannot be both a holiday and a makeup workday"
                )));
            }
            makeup_workdays.insert(date);
        }

        result.insert(
            year,
            YearSchedule {
                holidays,
                makeup_workdays,
            },
        );
    }

    Ok(result)
}
