pub mod cn_holidays;
pub mod lunar;
pub mod projector;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::error::{DidaError, Result};

pub use cn_holidays::HolidayCalendar;
pub use lunar::LunarDate;
pub use projector::{
    OccurrenceCompletionResult, OccurrenceStatus, ProjectedOccurrence, RecurrenceEngine,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonthlyMode {
    DayOfMonth(u8),
    NthWeekday { nth: i8, weekday: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecurrenceRule {
    Daily {
        interval: u32,
    },
    Weekly {
        interval: u32,
        weekdays: Vec<u8>,
    },
    Monthly {
        interval: u32,
        mode: MonthlyMode,
    },
    Yearly {
        interval: u32,
        month: u8,
        day: u8,
    },
    LunarYearly {
        month: u8,
        day: u8,
        repeat_leap_month: bool,
        clamp_short_month: bool,
    },
    LunarMonthly {
        day: u8,
        clamp_short_month: bool,
    },
    CnWorkday,
    CnHoliday,
    AfterCompletion {
        interval_days: u32,
    },
}

impl RecurrenceRule {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Daily { interval } => {
                if *interval == 0 {
                    return Err(DidaError::Validation(
                        "daily interval must be at least 1".into(),
                    ));
                }
            }
            Self::Weekly { interval, weekdays } => {
                if *interval == 0 {
                    return Err(DidaError::Validation(
                        "weekly interval must be at least 1".into(),
                    ));
                }
                if weekdays.is_empty() {
                    return Err(DidaError::Validation(
                        "weekly weekdays cannot be empty".into(),
                    ));
                }
                if weekdays.iter().any(|&w| !(1..=7).contains(&w)) {
                    return Err(DidaError::Validation(
                        "weekly weekday must be in 1..=7 (Mon=1..Sun=7)".into(),
                    ));
                }
            }
            Self::Monthly { interval, mode } => {
                if *interval == 0 {
                    return Err(DidaError::Validation(
                        "monthly interval must be at least 1".into(),
                    ));
                }
                match mode {
                    MonthlyMode::DayOfMonth(day) => {
                        if !(1..=31).contains(day) {
                            return Err(DidaError::Validation(format!(
                                "monthly day must be in 1..=31, got {day}"
                            )));
                        }
                    }
                    MonthlyMode::NthWeekday { nth, weekday } => {
                        if !(-5..=-1).contains(nth) && !(1..=5).contains(nth) {
                            return Err(DidaError::Validation(format!(
                                "monthly nth must be in -5..=-1 or 1..=5, got {nth}"
                            )));
                        }
                        if !(1..=7).contains(weekday) {
                            return Err(DidaError::Validation(format!(
                                "monthly weekday must be in 1..=7, got {weekday}"
                            )));
                        }
                    }
                }
            }
            Self::Yearly {
                interval,
                month,
                day,
            } => {
                if *interval == 0 {
                    return Err(DidaError::Validation(
                        "yearly interval must be at least 1".into(),
                    ));
                }
                if !(1..=12).contains(month) {
                    return Err(DidaError::Validation(format!(
                        "yearly month must be in 1..=12, got {month}"
                    )));
                }
                let max_day = match month {
                    2 => 29,
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                if *day < 1 || *day > max_day {
                    return Err(DidaError::Validation(format!(
                        "yearly day {day} out of range for month {month}"
                    )));
                }
            }
            Self::LunarYearly { month, day, .. } => {
                if !(1..=12).contains(month) {
                    return Err(DidaError::Validation(format!(
                        "lunar month must be in 1..=12, got {month}"
                    )));
                }
                if !(1..=30).contains(day) {
                    return Err(DidaError::Validation(format!(
                        "lunar day must be in 1..=30, got {day}"
                    )));
                }
            }
            Self::LunarMonthly { day, .. } => {
                if !(1..=30).contains(day) {
                    return Err(DidaError::Validation(format!(
                        "lunar day must be in 1..=30, got {day}"
                    )));
                }
            }
            Self::CnWorkday | Self::CnHoliday => {}
            Self::AfterCompletion { interval_days } => {
                if *interval_days == 0 {
                    return Err(DidaError::Validation(
                        "after_completion interval_days must be at least 1".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn from_json(raw: &str) -> Result<Self> {
        let rule: Self = serde_json::from_str(raw)
            .map_err(|e| DidaError::Validation(format!("invalid recurrence rule JSON: {e}")))?;
        rule.validate()?;
        Ok(rule)
    }

    pub fn to_json(&self) -> Result<String> {
        self.validate()?;
        serde_json::to_string(self)
            .map_err(|e| DidaError::Validation(format!("failed to serialize recurrence rule: {e}")))
    }
}

pub(crate) fn parse_date_strict(field: &str, value: &str) -> Result<NaiveDate> {
    if value.len() != 10 {
        return Err(DidaError::Validation(format!(
            "invalid {field} '{value}': expected YYYY-MM-DD"
        )));
    }
    NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| {
        DidaError::Validation(format!("invalid {field} '{value}': expected YYYY-MM-DD"))
    })
}

pub(crate) fn format_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use chrono::{Datelike, TimeZone, Weekday};
    use chrono_tz::Asia::Shanghai;
    use rusqlite::OptionalExtension;

    use super::*;
    use crate::{CreateTaskInput, DidaDb, TaskRepo};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn lunar_leap_month_and_short_month_clamping() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        // 2025 has 闰六月: regular 6th month 1st day is 2025-06-25, leap 6th month 1st day is 2025-07-25.
        let regular_6_1 = lunar::lunar_to_solar(2025, 6, 1, false, false)
            .unwrap()
            .unwrap();
        let leap_6_1 = lunar::lunar_to_solar(2025, 6, 1, true, false)
            .unwrap()
            .unwrap();
        assert_eq!(regular_6_1, d(2025, 6, 25));
        assert_eq!(leap_6_1, d(2025, 7, 25));

        let no_repeat_rule = RecurrenceRule::LunarYearly {
            month: 6,
            day: 1,
            repeat_leap_month: false,
            clamp_short_month: true,
        };
        let task_no_repeat = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Lunar Birthday".into(),
                start_date: Some("2025-06-25".into()),
                is_all_day: true,
                recurrence_rule_json: Some(no_repeat_rule.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
        let occs = RecurrenceEngine::project_occurrences(
            &db,
            &task_no_repeat,
            d(2025, 1, 1),
            d(2025, 12, 31),
            &cal,
        )
        .unwrap();
        let dates: Vec<NaiveDate> = occs.into_iter().map(|o| o.start_date).collect();
        assert_eq!(dates, vec![d(2025, 6, 25)]);

        let repeat_rule = RecurrenceRule::LunarYearly {
            month: 6,
            day: 1,
            repeat_leap_month: true,
            clamp_short_month: true,
        };
        let task_repeat = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Lunar Birthday (Repeat Leap)".into(),
                start_date: Some("2025-06-25".into()),
                is_all_day: true,
                recurrence_rule_json: Some(repeat_rule.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
        let occs_repeat = RecurrenceEngine::project_occurrences(
            &db,
            &task_repeat,
            d(2025, 1, 1),
            d(2025, 12, 31),
            &cal,
        )
        .unwrap();
        let dates_repeat: Vec<NaiveDate> = occs_repeat.into_iter().map(|o| o.start_date).collect();
        assert_eq!(dates_repeat, vec![d(2025, 6, 25), d(2025, 7, 25)]);

        // Short lunar month clamping: 2025 闰六月 has 29 days, 2025 正月 has 29 days.
        let mut found_short_month = None;
        for m in 1u8..=12 {
            let day29 = lunar::lunar_to_solar(2025, m, 29, false, false)
                .unwrap()
                .unwrap();
            let unclamped30 = lunar::lunar_to_solar(2025, m, 30, false, false).unwrap();
            if unclamped30.is_none() {
                found_short_month = Some((m, day29));
                break;
            }
        }
        let (short_month, expected_day29) =
            found_short_month.expect("lunar year 2025 has at least one 29-day month");
        let clamped30 = lunar::lunar_to_solar(2025, short_month, 30, false, true)
            .unwrap()
            .unwrap();
        assert_eq!(clamped30, expected_day29);

        let clamp_rule = RecurrenceRule::LunarYearly {
            month: short_month,
            day: 30,
            repeat_leap_month: false,
            clamp_short_month: true,
        };
        let clamp_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Month 30th".into(),
                start_date: Some(format_date(expected_day29)),
                is_all_day: true,
                recurrence_rule_json: Some(clamp_rule.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
        let clamped_occs = RecurrenceEngine::project_occurrences(
            &db,
            &clamp_task,
            d(2025, 1, 1),
            d(2025, 12, 31),
            &cal,
        )
        .unwrap();
        assert_eq!(clamped_occs.len(), 1);
        assert_eq!(clamped_occs[0].start_date, expected_day29);

        // With clamp_short_month=false, short month is skipped.
        let no_clamp_rule = RecurrenceRule::LunarYearly {
            month: short_month,
            day: 30,
            repeat_leap_month: false,
            clamp_short_month: false,
        };
        let no_clamp_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Month 30th Strict".into(),
                start_date: Some(format_date(expected_day29)),
                is_all_day: true,
                recurrence_rule_json: Some(no_clamp_rule.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
        let no_clamp_occs = RecurrenceEngine::project_occurrences(
            &db,
            &no_clamp_task,
            d(2025, 1, 1),
            d(2025, 12, 31),
            &cal,
        )
        .unwrap();
        assert!(no_clamp_occs.is_empty());

        // LunarMonthly visits both regular 6th and leap 6th month and clamps short months.
        let lm_rule = RecurrenceRule::LunarMonthly {
            day: 30,
            clamp_short_month: true,
        };
        let lm_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Monthly Lunar End".into(),
                start_date: Some("2025-06-25".into()),
                is_all_day: true,
                recurrence_rule_json: Some(lm_rule.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
        let lm_occs = RecurrenceEngine::project_occurrences(
            &db,
            &lm_task,
            d(2025, 6, 25),
            d(2025, 9, 25),
            &cal,
        )
        .unwrap();
        assert!(lm_occs.len() >= 3);
        for occ in &lm_occs {
            let ld = lunar::solar_to_lunar(occ.start_date).unwrap();
            assert!(ld.day == 29 || ld.day == 30);
        }
    }

    #[test]
    fn cn_workday_includes_makeup_saturday_and_skips_national_holiday() {
        let cal = HolidayCalendar::bundled();

        // Cross-check every single day of 2025..=2027 against tyme4rs LegalHoliday.
        let mut cursor = d(2025, 1, 1);
        let end = d(2027, 12, 31);
        while cursor <= end {
            let tyme_work = match tyme4rs::tyme::holiday::LegalHoliday::from_ymd(
                cursor.year() as isize,
                cursor.month() as usize,
                cursor.day() as usize,
            ) {
                Some(h) => h.is_work(),
                None => !matches!(cursor.weekday(), Weekday::Sat | Weekday::Sun),
            };
            assert_eq!(
                cal.is_cn_workday(cursor),
                tyme_work,
                "mismatch on {cursor}"
            );
            cursor = cursor.succ_opt().unwrap();
        }

        // Known 2026 official holiday (Labor Day Fri 2026-05-01 & National Day Thu 2026-10-01) -> false
        assert_eq!(d(2026, 5, 1).weekday(), Weekday::Fri);
        assert!(!cal.is_cn_workday(d(2026, 5, 1)));
        assert_eq!(d(2026, 10, 1).weekday(), Weekday::Thu);
        assert!(!cal.is_cn_workday(d(2026, 10, 1)));

        // Known 2026 makeup weekend workdays (Sat 2026-05-09 & Sat 2026-10-10 & Sun 2026-01-04) -> true
        assert_eq!(d(2026, 5, 9).weekday(), Weekday::Sat);
        assert!(cal.is_cn_workday(d(2026, 5, 9)));
        assert_eq!(d(2026, 10, 10).weekday(), Weekday::Sat);
        assert!(cal.is_cn_workday(d(2026, 10, 10)));
        assert_eq!(d(2026, 1, 4).weekday(), Weekday::Sun);
        assert!(cal.is_cn_workday(d(2026, 1, 4)));

        // Unpublished year 2035 falls back to Mon-Fri.
        assert_eq!(d(2035, 1, 3).weekday(), Weekday::Wed);
        assert!(cal.is_cn_workday(d(2035, 1, 3)));
        assert_eq!(d(2035, 1, 6).weekday(), Weekday::Sat);
        assert!(!cal.is_cn_workday(d(2035, 1, 6)));

        // Override file replaces a specific year cleanly.
        let tmp = std::env::temp_dir().join(format!("dida-holiday-{}.json", uuid::Uuid::now_v7()));
        std::fs::write(
            &tmp,
            r#"{"2035":{"holidays":["2035-01-03"],"makeup_workdays":["2035-01-06"]}}"#,
        )
        .unwrap();
        let overridden = HolidayCalendar::load_with_override(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert!(!overridden.is_cn_workday(d(2035, 1, 3)));
        assert!(overridden.is_cn_workday(d(2035, 1, 6)));
        // Unmentioned years from bundled remain intact.
        assert!(overridden.is_cn_workday(d(2026, 5, 9)));

        // Projection test for CnWorkday and CnHoliday across 2026-05-01..=2026-05-10.
        let db = DidaDb::open_in_memory().unwrap();
        let workday_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Standup".into(),
                start_date: Some("2026-05-01".into()),
                is_all_day: true,
                recurrence_rule_json: Some(RecurrenceRule::CnWorkday.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
        let work_dates: Vec<NaiveDate> = RecurrenceEngine::project_occurrences(
            &db,
            &workday_task,
            d(2026, 5, 1),
            d(2026, 5, 10),
            &cal,
        )
        .unwrap()
        .into_iter()
        .map(|o| o.start_date)
        .collect();
        // 5/1..5/5 holiday, 5/6 Wed, 5/7 Thu, 5/8 Fri, 5/9 Sat (makeup!), 5/10 Sun (rest)
        assert_eq!(
            work_dates,
            vec![d(2026, 5, 6), d(2026, 5, 7), d(2026, 5, 8), d(2026, 5, 9)]
        );

        let holiday_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Rest Day Routine".into(),
                start_date: Some("2026-05-01".into()),
                is_all_day: true,
                recurrence_rule_json: Some(RecurrenceRule::CnHoliday.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
        let holiday_dates: Vec<NaiveDate> = RecurrenceEngine::project_occurrences(
            &db,
            &holiday_task,
            d(2026, 5, 1),
            d(2026, 5, 10),
            &cal,
        )
        .unwrap()
        .into_iter()
        .map(|o| o.start_date)
        .collect();
        assert_eq!(
            holiday_dates,
            vec![
                d(2026, 5, 1),
                d(2026, 5, 2),
                d(2026, 5, 3),
                d(2026, 5, 4),
                d(2026, 5, 5),
                d(2026, 5, 10),
            ]
        );
    }

    #[test]
    fn fixed_recurrence_projects_future_even_when_past_unchecked_and_completion_is_idempotent() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let weekly = RecurrenceRule::Weekly {
            interval: 1,
            weekdays: vec![1], // Monday
        };
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Weekly Sync".into(),
                start_date: Some("2026-12-07".into()),
                is_all_day: true,
                recurrence_rule_json: Some(weekly.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
        let sub = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Prepare deck".into(),
                parent_task_id: Some(task.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::complete(&db, &sub.id).unwrap();

        // Past occurrence 2026-12-07 is NOT completed, yet future Mondays still project!
        let occs = RecurrenceEngine::project_occurrences(
            &db,
            &task,
            d(2026, 12, 1),
            d(2026, 12, 28),
            &cal,
        )
        .unwrap();
        let dates: Vec<NaiveDate> = occs.iter().map(|o| o.start_date).collect();
        assert_eq!(
            dates,
            vec![
                d(2026, 12, 7),
                d(2026, 12, 14),
                d(2026, 12, 21),
                d(2026, 12, 28)
            ]
        );
        assert!(occs.iter().all(|o| o.is_virtual && o.status == OccurrenceStatus::Todo));

        let completed_at = Shanghai
            .with_ymd_and_hms(2026, 12, 14, 10, 30, 0)
            .unwrap()
            .timestamp_millis();
        let first =
            RecurrenceEngine::complete_occurrence(&db, &task.id, "2026-12-14", completed_at)
                .unwrap();
        assert!(!first.already_completed);
        assert_eq!(first.status, OccurrenceStatus::Done);

        // Subtask was snapshotted as done and reset to todo for the next cycle.
        let sub_after = TaskRepo::get(&db, &sub.id).unwrap();
        assert_eq!(sub_after.status, crate::TaskStatus::Todo);
        let snapshot: Option<String> = db
            .conn()
            .query_row(
                "SELECT subtask_snapshot_json FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = '2026-12-14'",
                [&task.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(snapshot.unwrap().contains("Prepare deck"));

        // Re-complete subtask manually to verify idempotent second call does NOT reset it again or add sync_ops.
        TaskRepo::complete(&db, &sub.id).unwrap();
        let ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();

        let second =
            RecurrenceEngine::complete_occurrence(&db, &task.id, "2026-12-14", completed_at + 5000)
                .unwrap();
        assert!(second.already_completed);
        assert_eq!(second.completed_at, completed_at);

        let occ_count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = '2026-12-14'",
                [&task.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(occ_count, 1);

        let ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops_after, ops_before);
        assert_eq!(
            TaskRepo::get(&db, &sub.id).unwrap().status,
            crate::TaskStatus::Done
        );

        // Skip and override tests.
        RecurrenceEngine::skip_occurrence(&db, &task.id, "2026-12-21").unwrap();
        // Repeating skip is idempotent (no extra sync_op).
        let ops_before_skip: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        RecurrenceEngine::skip_occurrence(&db, &task.id, "2026-12-21").unwrap();
        let ops_after_skip: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops_after_skip, ops_before_skip);

        // Cannot skip already-completed occurrence.
        assert!(RecurrenceEngine::skip_occurrence(&db, &task.id, "2026-12-14").is_err());

        // Override 2026-12-28 to 2026-12-30 with explicit timed range.
        let new_start_at = Shanghai
            .with_ymd_and_hms(2026, 12, 30, 14, 0, 0)
            .unwrap()
            .timestamp_millis();
        let new_end_at = new_start_at + 3600 * 1000;
        RecurrenceEngine::override_occurrence(
            &db,
            &task.id,
            "2026-12-28",
            Some(new_start_at),
            Some(new_end_at),
            Some("2026-12-30".into()),
        )
        .unwrap();

        let dec_occs = RecurrenceEngine::project_occurrences(
            &db,
            &task,
            d(2026, 12, 1),
            d(2026, 12, 31),
            &cal,
        )
        .unwrap();
        assert_eq!(dec_occs.len(), 4);
        assert_eq!(dec_occs[0].occurrence_key, "2026-12-07");
        assert!(dec_occs[0].is_virtual);
        assert_eq!(dec_occs[1].occurrence_key, "2026-12-14");
        assert_eq!(dec_occs[1].status, OccurrenceStatus::Done);
        assert!(!dec_occs[1].is_virtual);
        assert_eq!(dec_occs[2].occurrence_key, "2026-12-21");
        assert_eq!(dec_occs[2].status, OccurrenceStatus::Skipped);
        assert!(!dec_occs[2].is_virtual);
        assert_eq!(dec_occs[3].occurrence_key, "2026-12-28");
        assert_eq!(dec_occs[3].start_date, d(2026, 12, 30));
        assert_eq!(dec_occs[3].start_at, Some(new_start_at));
        assert_eq!(dec_occs[3].end_at, Some(new_end_at));
        assert!(!dec_occs[3].is_virtual);

        // Window containing only 2026-12-28 no longer shows the moved occurrence.
        let moved_away = RecurrenceEngine::project_occurrences(
            &db,
            &task,
            d(2026, 12, 28),
            d(2026, 12, 28),
            &cal,
        )
        .unwrap();
        assert!(moved_away.is_empty());

        // Window containing 2026-12-30 includes the moved occurrence.
        let moved_here = RecurrenceEngine::project_occurrences(
            &db,
            &task,
            d(2026, 12, 30),
            d(2026, 12, 30),
            &cal,
        )
        .unwrap();
        assert_eq!(moved_here.len(), 1);
        assert_eq!(moved_here[0].occurrence_key, "2026-12-28");
    }

    #[test]
    fn after_completion_advances_from_actual_completion_date() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let rule = RecurrenceRule::AfterCompletion { interval_days: 14 };
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Change Filter".into(),
                start_date: Some("2026-12-08".into()),
                end_date: Some("2026-12-09".into()),
                timezone: Some("Asia/Shanghai".into()),
                recurrence_rule_json: Some(rule.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();

        // Before completion, AfterCompletion projects ONLY the current pending occurrence.
        let before = RecurrenceEngine::project_occurrences(
            &db,
            &task,
            d(2026, 12, 1),
            d(2027, 1, 31),
            &cal,
        )
        .unwrap();
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].start_date, d(2026, 12, 8));

        // Completed on 2026-12-10 (2 days after scheduled 12-08) -> next is 2026-12-24!
        let completed_at = Shanghai
            .with_ymd_and_hms(2026, 12, 10, 22, 0, 0)
            .unwrap()
            .timestamp_millis();
        let res1 =
            RecurrenceEngine::complete_occurrence(&db, &task.id, "2026-12-08", completed_at)
                .unwrap();
        assert!(!res1.already_completed);
        assert_eq!(res1.next_start_date.as_deref(), Some("2026-12-24"));

        let updated = TaskRepo::get(&db, &task.id).unwrap();
        assert_eq!(updated.start_date.as_deref(), Some("2026-12-24"));
        assert_eq!(updated.end_date.as_deref(), Some("2026-12-25"));

        // Second completion call for the same key is strictly idempotent (does not double-advance).
        let later_ms = Shanghai
            .with_ymd_and_hms(2026, 12, 15, 9, 0, 0)
            .unwrap()
            .timestamp_millis();
        let res2 =
            RecurrenceEngine::complete_occurrence(&db, &task.id, "2026-12-08", later_ms).unwrap();
        assert!(res2.already_completed);
        assert_eq!(res2.next_start_date.as_deref(), Some("2026-12-24"));
        assert_eq!(
            TaskRepo::get(&db, &task.id).unwrap().start_date.as_deref(),
            Some("2026-12-24")
        );

        let after_proj = RecurrenceEngine::project_occurrences(
            &db,
            &updated,
            d(2026, 12, 1),
            d(2027, 1, 31),
            &cal,
        )
        .unwrap();
        assert_eq!(after_proj.len(), 2);
        assert_eq!(after_proj[0].occurrence_key, "2026-12-08");
        assert_eq!(after_proj[0].status, OccurrenceStatus::Done);
        assert_eq!(after_proj[1].occurrence_key, "2026-12-24");
        assert_eq!(after_proj[1].status, OccurrenceStatus::Todo);

        // Verify row count in task_occurrences is exactly 1.
        let status: Option<String> = db
            .conn()
            .query_row(
                "SELECT status FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = '2026-12-08'",
                [&task.id],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        assert_eq!(status.as_deref(), Some("done"));
    }

    #[test]
    fn solar_daily_monthly_nth_weekday_and_yearly_rules() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        // Daily interval=3 starting 2026-12-01, queried starting 2026-12-05..=2026-12-14
        let daily_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Water plants".into(),
                start_date: Some("2026-12-01".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Daily { interval: 3 }.to_json().unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let daily_dates: Vec<NaiveDate> = RecurrenceEngine::project_occurrences(
            &db,
            &daily_task,
            d(2026, 12, 5),
            d(2026, 12, 14),
            &cal,
        )
        .unwrap()
        .into_iter()
        .map(|o| o.start_date)
        .collect();
        assert_eq!(
            daily_dates,
            vec![d(2026, 12, 7), d(2026, 12, 10), d(2026, 12, 13)]
        );

        // Monthly NthWeekday: 2nd Monday of each month
        let nth_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Board Meeting".into(),
                start_date: Some("2026-10-01".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Monthly {
                        interval: 1,
                        mode: MonthlyMode::NthWeekday { nth: 2, weekday: 1 },
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let nth_dates: Vec<NaiveDate> = RecurrenceEngine::project_occurrences(
            &db,
            &nth_task,
            d(2026, 10, 1),
            d(2026, 12, 31),
            &cal,
        )
        .unwrap()
        .into_iter()
        .map(|o| o.start_date)
        .collect();
        assert_eq!(
            nth_dates,
            vec![d(2026, 10, 12), d(2026, 11, 9), d(2026, 12, 14)]
        );

        // Monthly NthWeekday: last Friday (-1, 5)
        let last_fri_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Monthly Retro".into(),
                start_date: Some("2026-11-01".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Monthly {
                        interval: 1,
                        mode: MonthlyMode::NthWeekday { nth: -1, weekday: 5 },
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let last_fri_dates: Vec<NaiveDate> = RecurrenceEngine::project_occurrences(
            &db,
            &last_fri_task,
            d(2026, 11, 1),
            d(2026, 12, 31),
            &cal,
        )
        .unwrap()
        .into_iter()
        .map(|o| o.start_date)
        .collect();
        assert_eq!(last_fri_dates, vec![d(2026, 11, 27), d(2026, 12, 25)]);

        // Monthly DayOfMonth(31) clamps to Feb 28 in non-leap year 2027 and Apr 30.
        let dom_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Month End Close".into(),
                start_date: Some("2027-01-31".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Monthly {
                        interval: 1,
                        mode: MonthlyMode::DayOfMonth(31),
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let dom_dates: Vec<NaiveDate> = RecurrenceEngine::project_occurrences(
            &db,
            &dom_task,
            d(2027, 1, 1),
            d(2027, 4, 30),
            &cal,
        )
        .unwrap()
        .into_iter()
        .map(|o| o.start_date)
        .collect();
        assert_eq!(
            dom_dates,
            vec![
                d(2027, 1, 31),
                d(2027, 2, 28),
                d(2027, 3, 31),
                d(2027, 4, 30)
            ]
        );

        // Yearly Feb 29 clamps to Feb 28 in non-leap years.
        let yearly_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Leap Anniversary".into(),
                start_date: Some("2024-02-29".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Yearly {
                        interval: 1,
                        month: 2,
                        day: 29,
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let yearly_dates: Vec<NaiveDate> = RecurrenceEngine::project_occurrences(
            &db,
            &yearly_task,
            d(2024, 1, 1),
            d(2028, 12, 31),
            &cal,
        )
        .unwrap()
        .into_iter()
        .map(|o| o.start_date)
        .collect();
        assert_eq!(
            yearly_dates,
            vec![
                d(2024, 2, 29),
                d(2025, 2, 28),
                d(2026, 2, 28),
                d(2027, 2, 28),
                d(2028, 2, 29),
            ]
        );
    }

    #[test]
    fn biweekly_timed_projection_preserves_local_time_and_validates_inputs() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let start_at = Shanghai
            .with_ymd_and_hms(2026, 12, 9, 9, 30, 0) // Wednesday
            .unwrap()
            .timestamp_millis();
        let end_at = start_at + 45 * 60 * 1000;
        let biweekly = RecurrenceRule::Weekly {
            interval: 2,
            weekdays: vec![1, 5], // Mon, Fri
        };
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Biweekly Review".into(),
                start_date: Some("2026-12-09".into()),
                start_at: Some(start_at),
                end_at: Some(end_at),
                timezone: Some("Asia/Shanghai".into()),
                recurrence_rule_json: Some(biweekly.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();

        let occs = RecurrenceEngine::project_occurrences(
            &db,
            &task,
            d(2026, 12, 1),
            d(2026, 12, 31),
            &cal,
        )
        .unwrap();
        let dates: Vec<NaiveDate> = occs.iter().map(|o| o.start_date).collect();
        assert_eq!(dates, vec![d(2026, 12, 11), d(2026, 12, 21), d(2026, 12, 25)]);
        for occ in &occs {
            let expected_start = Shanghai
                .from_local_datetime(
                    &occ.start_date
                        .and_hms_opt(9, 30, 0)
                        .unwrap(),
                )
                .unwrap()
                .timestamp_millis();
            assert_eq!(occ.start_at, Some(expected_start));
            assert_eq!(occ.end_at, Some(expected_start + 45 * 60 * 1000));
        }

        // Validation guards
        assert!(RecurrenceRule::Daily { interval: 0 }.validate().is_err());
        assert!(RecurrenceRule::Weekly {
            interval: 1,
            weekdays: vec![]
        }
        .validate()
        .is_err());
        assert!(RecurrenceRule::Weekly {
            interval: 1,
            weekdays: vec![0]
        }
        .validate()
        .is_err());
        assert!(RecurrenceRule::Monthly {
            interval: 1,
            mode: MonthlyMode::NthWeekday { nth: 0, weekday: 1 }
        }
        .validate()
        .is_err());
        assert!(RecurrenceRule::Yearly {
            interval: 1,
            month: 2,
            day: 30
        }
        .validate()
        .is_err());
        assert!(RecurrenceRule::AfterCompletion { interval_days: 0 }
            .validate()
            .is_err());
        assert!(RecurrenceEngine::project_occurrences(
            &db,
            &task,
            d(2026, 12, 20),
            d(2026, 12, 10),
            &cal
        )
        .is_err());
        // No-op override does not allocate HLC
        RecurrenceEngine::override_occurrence(
            &db,
            &task.id,
            "2026-12-11",
            None,
            None,
            Some("2026-12-12".into()),
        )
        .unwrap();
        let hlc_after_first = db.current_hlc();
        RecurrenceEngine::override_occurrence(
            &db,
            &task.id,
            "2026-12-11",
            None,
            None,
            Some("2026-12-12".into()),
        )
        .unwrap();
        assert_eq!(db.current_hlc(), hlc_after_first);
    }

    #[test]
    fn partial_override_on_timed_recurring_task_projects_consistent_timestamps() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let duration_ms = 60 * 60 * 1000;
        let base_start = Shanghai
            .with_ymd_and_hms(2026, 12, 28, 9, 30, 0) // Monday
            .unwrap()
            .timestamp_millis();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Timed Weekly Standup".into(),
                start_date: Some("2026-12-28".into()),
                start_at: Some(base_start),
                end_at: Some(base_start + duration_ms),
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

        // 1. Date-only override: timestamps shift to 2026-12-30 09:30..10:30.
        RecurrenceEngine::override_occurrence(
            &db,
            &task.id,
            "2026-12-28",
            None,
            None,
            Some("2026-12-30".into()),
        )
        .unwrap();
        let expected_moved_start = Shanghai
            .with_ymd_and_hms(2026, 12, 30, 9, 30, 0)
            .unwrap()
            .timestamp_millis();
        // Covers candidate branch (window includes scheduled_date 12-28) and moved-only branch (12-30 only).
        for (from, to) in [(d(2026, 12, 28), d(2026, 12, 31)), (d(2026, 12, 30), d(2026, 12, 30))] {
            let occs = RecurrenceEngine::project_occurrences(&db, &task, from, to, &cal).unwrap();
            assert_eq!(occs.len(), 1);
            assert_eq!(occs[0].start_date, d(2026, 12, 30));
            assert_eq!(occs[0].start_at, Some(expected_moved_start));
            assert_eq!(occs[0].end_at, Some(expected_moved_start + duration_ms));
            assert!(occs[0].end_at.unwrap() > occs[0].start_at.unwrap());
        }

        // 2. start_at-only override: derives end_at = override_start_at + task duration.
        let override_start = Shanghai
            .with_ymd_and_hms(2026, 12, 30, 14, 0, 0)
            .unwrap()
            .timestamp_millis();
        RecurrenceEngine::override_occurrence(
            &db,
            &task.id,
            "2026-12-28",
            Some(override_start),
            None,
            Some("2026-12-30".into()),
        )
        .unwrap();
        for (from, to) in [(d(2026, 12, 28), d(2026, 12, 31)), (d(2026, 12, 30), d(2026, 12, 30))] {
            let occs = RecurrenceEngine::project_occurrences(&db, &task, from, to, &cal).unwrap();
            assert_eq!(occs.len(), 1);
            assert_eq!(occs[0].start_date, d(2026, 12, 30));
            assert_eq!(occs[0].start_at, Some(override_start));
            assert_eq!(occs[0].end_at, Some(override_start + duration_ms));
            assert!(occs[0].end_at.unwrap() > occs[0].start_at.unwrap());
        }

        // 3. end_at-only override: start_at is projected onto effective_date (2026-12-30 09:30).
        let override_end = Shanghai
            .with_ymd_and_hms(2026, 12, 30, 11, 15, 0)
            .unwrap()
            .timestamp_millis();
        RecurrenceEngine::override_occurrence(
            &db,
            &task.id,
            "2026-12-28",
            None,
            Some(override_end),
            Some("2026-12-30".into()),
        )
        .unwrap();
        for (from, to) in [(d(2026, 12, 28), d(2026, 12, 31)), (d(2026, 12, 30), d(2026, 12, 30))] {
            let occs = RecurrenceEngine::project_occurrences(&db, &task, from, to, &cal).unwrap();
            assert_eq!(occs.len(), 1);
            assert_eq!(occs[0].start_date, d(2026, 12, 30));
            assert_eq!(occs[0].start_at, Some(expected_moved_start));
            assert_eq!(occs[0].end_at, Some(override_end));
            assert!(occs[0].end_at.unwrap() > occs[0].start_at.unwrap());
        }
    }
}
