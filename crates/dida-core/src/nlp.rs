use chrono::{Datelike, Duration, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

use crate::error::{DidaError, Result};
use crate::models::Priority;
use crate::planning::conflicts::{ms_to_local_date, parse_hhmm, parse_tz, resolve_local_dt_ms};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickCaptureDraft {
    pub title: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub start_at: Option<i64>,
    pub end_at: Option<i64>,
    pub is_all_day: bool,
    pub priority: Priority,
    pub tags: Vec<String>,
}

pub fn parse_quick_capture(raw: &str, now_ms: i64, tz: &str) -> Result<QuickCaptureDraft> {
    let zone = parse_tz(tz)?;
    let today = ms_to_local_date(now_ms, zone);

    let mut parsed_date: Option<NaiveDate> = None;
    let mut parsed_time: Option<((u32, u32), Option<(u32, u32)>)> = None;
    let mut parsed_priority: Option<Priority> = None;
    let mut tags: Vec<String> = Vec::new();
    let mut title_tokens: Vec<&str> = Vec::new();

    for token in raw.split_whitespace() {
        if let Some(tag) = parse_tag_token(token) {
            if !tags.iter().any(|existing| existing == tag) {
                tags.push(tag.to_string());
            }
            continue;
        }
        if parsed_priority.is_none() {
            if let Some(prio) = parse_priority_token(token) {
                parsed_priority = Some(prio);
                continue;
            }
        }
        if parsed_date.is_none() {
            if let Some(date) = parse_date_token(token, today) {
                parsed_date = Some(date);
                continue;
            }
        }
        if parsed_time.is_none() {
            if let Some(time_spec) = parse_time_token(token) {
                parsed_time = Some(time_spec);
                continue;
            }
        }
        title_tokens.push(token);
    }

    let title = title_tokens.join(" ");
    if title.is_empty() {
        return Err(DidaError::Validation(
            "quick capture title cannot be empty".into(),
        ));
    }

    let (start_date, end_date, start_at, end_at, is_all_day) = match (parsed_date, parsed_time) {
        (opt_date, Some(((sh, sm), opt_end))) => {
            let date = opt_date.unwrap_or(today);
            let start_time = NaiveTime::from_hms_opt(sh, sm, 0)
                .ok_or_else(|| DidaError::Validation(format!("invalid start time {sh:02}:{sm:02}")))?;
            let start_ms = resolve_local_dt_ms(date, start_time, zone);
            let end_ms = match opt_end {
                Some((eh, em)) => {
                    let end_time = NaiveTime::from_hms_opt(eh, em, 0).ok_or_else(|| {
                        DidaError::Validation(format!("invalid end time {eh:02}:{em:02}"))
                    })?;
                    Some(resolve_local_dt_ms(date, end_time, zone))
                }
                None => None,
            };
            (
                Some(date.format("%Y-%m-%d").to_string()),
                None,
                Some(start_ms),
                end_ms,
                false,
            )
        }
        (Some(date), None) => (
            Some(date.format("%Y-%m-%d").to_string()),
            None,
            None,
            None,
            true,
        ),
        (None, None) => (None, None, None, None, false),
    };

    Ok(QuickCaptureDraft {
        title,
        start_date,
        end_date,
        start_at,
        end_at,
        is_all_day,
        priority: parsed_priority.unwrap_or(Priority::None),
        tags,
    })
}

fn parse_tag_token(token: &str) -> Option<&str> {
    let rest = token.strip_prefix('#')?;
    if rest.is_empty() || rest.starts_with('#') {
        return None;
    }
    Some(rest)
}

fn parse_priority_token(token: &str) -> Option<Priority> {
    match token {
        "!高" | "!3" => Some(Priority::High),
        "!中" | "!2" => Some(Priority::Medium),
        "!低" | "!1" => Some(Priority::Low),
        "!无" => Some(Priority::None),
        _ => match token.to_ascii_lowercase().as_str() {
            "p1" => Some(Priority::High),
            "p2" => Some(Priority::Medium),
            "p3" => Some(Priority::Low),
            _ => None,
        },
    }
}

fn parse_date_token(token: &str, today: NaiveDate) -> Option<NaiveDate> {
    match token {
        "今天" => return Some(today),
        "明天" => return today.checked_add_signed(Duration::days(1)),
        "后天" => return today.checked_add_signed(Duration::days(2)),
        "大后天" => return today.checked_add_signed(Duration::days(3)),
        _ => {}
    }

    if let Some(rest) = token.strip_prefix("下周") {
        let target_wd = parse_cn_weekday(rest)?;
        let today_wd = i64::from(today.weekday().num_days_from_monday());
        let delta = 7 - today_wd + target_wd;
        return today.checked_add_signed(Duration::days(delta));
    }

    if let Some(rest) = token.strip_prefix('周') {
        let target_wd = parse_cn_weekday(rest)?;
        let today_wd = i64::from(today.weekday().num_days_from_monday());
        let delta = if target_wd >= today_wd {
            target_wd - today_wd
        } else {
            7 - today_wd + target_wd
        };
        return today.checked_add_signed(Duration::days(delta));
    }

    if token.len() == 10 {
        return NaiveDate::parse_from_str(token, "%Y-%m-%d").ok();
    }

    None
}

fn parse_cn_weekday(raw: &str) -> Option<i64> {
    match raw {
        "一" => Some(0),
        "二" => Some(1),
        "三" => Some(2),
        "四" => Some(3),
        "五" => Some(4),
        "六" => Some(5),
        "日" | "天" => Some(6),
        _ => None,
    }
}

fn parse_time_token(token: &str) -> Option<((u32, u32), Option<(u32, u32)>)> {
    if let Some((start_raw, end_raw)) = token.split_once('-') {
        if end_raw.contains('-') {
            return None;
        }
        let start = parse_hhmm("time start", start_raw).ok()?;
        let end = parse_hhmm("time end", end_raw).ok()?;
        if end < start {
            return None;
        }
        return Some((start, Some(end)));
    }
    let start = parse_hhmm("time", token).ok()?;
    Some((start, None))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use chrono_tz::Asia::Shanghai;

    use super::*;
    use crate::error::DidaError;

    fn sh_ms(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        Shanghai
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .single()
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn quick_capture_parses_chinese_relative_dates_time_ranges_tags_and_priorities() {
        // Friday 2026-12-25 10:00 Asia/Shanghai
        let now_ms = sh_ms(2026, 12, 25, 10, 0);

        let d1 = parse_quick_capture("明天 15:00-16:30 整理周报 #工作 !高", now_ms, "Asia/Shanghai")
            .unwrap();
        assert_eq!(d1.title, "整理周报");
        assert_eq!(d1.start_date.as_deref(), Some("2026-12-26"));
        assert_eq!(d1.end_date, None);
        assert_eq!(d1.start_at, Some(sh_ms(2026, 12, 26, 15, 0)));
        assert_eq!(d1.end_at, Some(sh_ms(2026, 12, 26, 16, 30)));
        assert!(!d1.is_all_day);
        assert_eq!(d1.priority, Priority::High);
        assert_eq!(d1.tags, vec!["工作"]);

        let d2 = parse_quick_capture("后天 09:30 体检", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(d2.title, "体检");
        assert_eq!(d2.start_date.as_deref(), Some("2026-12-27"));
        assert_eq!(d2.start_at, Some(sh_ms(2026, 12, 27, 9, 30)));
        assert_eq!(d2.end_at, None);
        assert!(!d2.is_all_day);
        assert_eq!(d2.priority, Priority::None);
        assert!(d2.tags.is_empty());

        let d3 = parse_quick_capture("下周一 开会 !中", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(d3.title, "开会");
        assert_eq!(d3.start_date.as_deref(), Some("2026-12-28"));
        assert_eq!(d3.start_at, None);
        assert_eq!(d3.end_at, None);
        assert!(d3.is_all_day);
        assert_eq!(d3.priority, Priority::Medium);

        let d4 = parse_quick_capture("今天 买菜 #生活", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(d4.title, "买菜");
        assert_eq!(d4.start_date.as_deref(), Some("2026-12-25"));
        assert!(d4.is_all_day);
        assert_eq!(d4.tags, vec!["生活"]);

        let d5 = parse_quick_capture("大后天 周会 p1 #团队", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(d5.title, "周会");
        assert_eq!(d5.start_date.as_deref(), Some("2026-12-28"));
        assert_eq!(d5.priority, Priority::High);
        assert_eq!(d5.tags, vec!["团队"]);

        let d6 = parse_quick_capture("2027-01-05 复盘 !低 p3", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(d6.start_date.as_deref(), Some("2027-01-05"));
        assert_eq!(d6.priority, Priority::Low);
        assert_eq!(d6.title, "复盘 p3");

        let d7 = parse_quick_capture("周日 休息 !无", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(d7.start_date.as_deref(), Some("2026-12-27"));
        assert_eq!(d7.priority, Priority::None);
        assert_eq!(d7.title, "休息");

        let d8 = parse_quick_capture("周一 站会 !2", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(d8.start_date.as_deref(), Some("2026-12-28"));
        assert_eq!(d8.priority, Priority::Medium);
        assert_eq!(d8.title, "站会");
    }

    #[test]
    fn quick_capture_handles_time_only_inverted_range_url_hash_and_empty_title() {
        let now_ms = sh_ms(2026, 12, 25, 10, 0);

        let time_only =
            parse_quick_capture("15:00-16:30 评审 #工作", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(time_only.title, "评审");
        assert_eq!(time_only.start_date.as_deref(), Some("2026-12-25"));
        assert_eq!(time_only.start_at, Some(sh_ms(2026, 12, 25, 15, 0)));
        assert_eq!(time_only.end_at, Some(sh_ms(2026, 12, 25, 16, 30)));
        assert!(!time_only.is_all_day);
        assert_eq!(time_only.tags, vec!["工作"]);

        let inverted =
            parse_quick_capture("16:00-15:00 冲突测试", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(inverted.title, "16:00-15:00 冲突测试");
        assert_eq!(inverted.start_at, None);
        assert_eq!(inverted.end_at, None);
        assert_eq!(inverted.start_date, None);
        assert!(!inverted.is_all_day);

        let url_hash = parse_quick_capture(
            "查看 https://example.com#section #文档",
            now_ms,
            "Asia/Shanghai",
        )
        .unwrap();
        assert_eq!(url_hash.title, "查看 https://example.com#section");
        assert_eq!(url_hash.tags, vec!["文档"]);

        let empty_err = parse_quick_capture("!高 #工作", now_ms, "Asia/Shanghai").unwrap_err();
        assert!(matches!(empty_err, DidaError::Validation(_)));

        let blank_err = parse_quick_capture("   ", now_ms, "Asia/Shanghai").unwrap_err();
        assert!(matches!(blank_err, DidaError::Validation(_)));

        let bare_hash = parse_quick_capture("学习 C # #语言", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(bare_hash.title, "学习 C #");
        assert_eq!(bare_hash.tags, vec!["语言"]);
    }

    #[test]
    fn quick_capture_widget_placeholder_examples_parse_cleanly() {
        // Friday 2026-12-25 10:00 Asia/Shanghai
        let now_ms = sh_ms(2026, 12, 25, 10, 0);

        let today_widget =
            parse_quick_capture("明天 15:00 开会 !高 #工作", now_ms, "Asia/Shanghai").unwrap();
        assert_eq!(today_widget.title, "开会");
        assert_eq!(today_widget.start_date.as_deref(), Some("2026-12-26"));
        assert_eq!(today_widget.end_date, None);
        assert_eq!(today_widget.start_at, Some(sh_ms(2026, 12, 26, 15, 0)));
        assert_eq!(today_widget.end_at, None);
        assert!(!today_widget.is_all_day);
        assert_eq!(today_widget.priority, Priority::High);
        assert_eq!(today_widget.tags, vec!["工作"]);

        let quick_bar =
            parse_quick_capture("明天 15:00-16:00 开会 !高 #工作", now_ms, "Asia/Shanghai")
                .unwrap();
        assert_eq!(quick_bar.title, "开会");
        assert_eq!(quick_bar.start_date.as_deref(), Some("2026-12-26"));
        assert_eq!(quick_bar.end_date, None);
        assert_eq!(quick_bar.start_at, Some(sh_ms(2026, 12, 26, 15, 0)));
        assert_eq!(quick_bar.end_at, Some(sh_ms(2026, 12, 26, 16, 0)));
        assert!(!quick_bar.is_all_day);
        assert_eq!(quick_bar.priority, Priority::High);
        assert_eq!(quick_bar.tags, vec!["工作"]);
    }
}
