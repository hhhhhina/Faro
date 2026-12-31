use chrono::{Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use rusqlite::OptionalExtension;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::io::{
    load_existing_dup_map, make_dup_key, mark_task_done_in_tx, parse_compact_date,
    parse_compact_naive_datetime, parse_rrule_string, resolve_local_ms, strip_utf8_bom,
    ImportPreview, ImportResult,
};
use crate::models::{CreateTaskInput, Priority, TaskStatus};
use crate::repo::TaskRepo;

#[derive(Debug, Clone)]
struct ParsedIcsItem {
    title: String,
    notes_md: String,
    priority: Priority,
    status: TaskStatus,
    is_all_day: bool,
    start_date: Option<String>,
    end_date: Option<String>,
    start_at: Option<i64>,
    end_at: Option<i64>,
    timezone: Option<String>,
    recurrence_rule_json: Option<String>,
    completed_at: Option<i64>,
    tags: Vec<String>,
}

#[derive(Debug, Clone)]
struct IcsTemporal {
    is_all_day: bool,
    date: NaiveDate,
    ms: Option<i64>,
    timezone: Option<String>,
}

struct ParsedIcs {
    items: Vec<ParsedIcsItem>,
    warnings: Vec<String>,
}

pub fn preview_ics(
    db: &FaroDb,
    raw_ics: &str,
    target_list_id: Option<&str>,
) -> Result<ImportPreview> {
    let list_name = resolve_target_list_name(db, target_list_id)?;
    let parsed = parse_ics(raw_ics);
    let mut dup_map = load_existing_dup_map(&db.conn())?;

    let mut duplicate_count = 0usize;
    let mut sample_titles = Vec::new();
    for item in &parsed.items {
        if sample_titles.len() < 10 {
            sample_titles.push(item.title.clone());
        }
        let key = make_dup_key(
            &item.title,
            target_list_id,
            item.start_date.as_deref(),
            item.start_at,
        );
        if dup_map.contains_key(&key) {
            duplicate_count += 1;
        } else {
            dup_map.insert(key, String::new());
        }
    }

    Ok(ImportPreview {
        format: "ics".into(),
        list_names: list_name.into_iter().collect(),
        total_items: parsed.items.len(),
        subtask_count: 0,
        duplicate_count,
        sample_titles,
        warnings: parsed.warnings,
    })
}

pub fn import_ics(
    db: &FaroDb,
    raw_ics: &str,
    target_list_id: Option<&str>,
    skip_duplicates: bool,
) -> Result<ImportResult> {
    let _ = resolve_target_list_name(db, target_list_id)?;
    let parsed = parse_ics(raw_ics);
    let now = Utc::now().timestamp_millis();
    let device_id = db.device_id().to_string();

    db.with_immediate_tx(|tx| {
        let mut dup_map = load_existing_dup_map(tx)?;
        let mut next_hlc = db.peek_next_hlc();
        let mut used_hlc = false;
        let mut alloc_hlc = || {
            let h = next_hlc;
            next_hlc += 1;
            used_hlc = true;
            h
        };

        let mut imported_tasks = 0usize;
        let mut skipped_duplicates = 0usize;

        for item in &parsed.items {
            let key = make_dup_key(
                &item.title,
                target_list_id,
                item.start_date.as_deref(),
                item.start_at,
            );
            if skip_duplicates && dup_map.contains_key(&key) {
                skipped_duplicates += 1;
                continue;
            }
            let created = TaskRepo::create_in_tx(
                tx,
                &device_id,
                &mut alloc_hlc,
                CreateTaskInput {
                    title: item.title.clone(),
                    parent_task_id: None,
                    list_id: target_list_id.map(str::to_string),
                    notes_md: item.notes_md.clone(),
                    priority: item.priority,
                    quadrant_override: None,
                    is_all_day: item.is_all_day,
                    start_date: item.start_date.clone(),
                    end_date: item.end_date.clone(),
                    start_at: item.start_at,
                    end_at: item.end_at,
                    timezone: item.timezone.clone(),
                    recurrence_rule_json: item.recurrence_rule_json.clone(),
                    sort_order: 0,
                    tags: item.tags.clone(),
                    reminders: Vec::new(),
                    ..Default::default()
                },
            )?;
            if item.status == TaskStatus::Done {
                mark_task_done_in_tx(
                    tx,
                    &device_id,
                    &mut alloc_hlc,
                    &created.id,
                    item.completed_at.unwrap_or(now),
                    now,
                )?;
            }
            dup_map.entry(key).or_insert(created.id);
            imported_tasks += 1;
        }

        if used_hlc {
            db.commit_hlc(next_hlc - 1);
        }

        Ok(ImportResult {
            imported_lists: 0,
            imported_tasks,
            imported_subtasks: 0,
            skipped_duplicates,
            warnings: parsed.warnings,
        })
    })
}

fn resolve_target_list_name(db: &FaroDb, target_list_id: Option<&str>) -> Result<Option<String>> {
    let Some(list_id) = target_list_id else {
        return Ok(None);
    };
    let name: Option<String> = db
        .conn()
        .query_row(
            "SELECT name FROM lists WHERE id = ?1 AND deleted_at IS NULL",
            [list_id],
            |r| r.get(0),
        )
        .optional()?;
    match name {
        Some(n) => Ok(Some(n)),
        None => Err(FaroError::NotFound(format!("list '{list_id}'"))),
    }
}

fn unfold_ics_lines(raw_ics: &str) -> Vec<String> {
    let text = strip_utf8_bom(raw_ics);
    let mut lines: Vec<String> = Vec::new();
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(prev) = lines.last_mut() {
                prev.push_str(rest);
                continue;
            }
        }
        if !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    lines
}

#[derive(Default)]
struct ComponentBuilder {
    is_event: bool,
    summary: Option<String>,
    description: Option<String>,
    dtstart: Option<IcsTemporal>,
    dtend: Option<IcsTemporal>,
    due: Option<IcsTemporal>,
    priority: Priority,
    status: TaskStatus,
    completed_at: Option<i64>,
    categories: Vec<String>,
    rrule: Option<String>,
}

fn parse_ics(raw_ics: &str) -> ParsedIcs {
    let lines = unfold_ics_lines(raw_ics);
    let mut items = Vec::new();
    let mut warnings = Vec::new();
    let mut current: Option<ComponentBuilder> = None;
    let mut nested_depth = 0usize;

    for line in lines {
        let Some((name, params, value)) = parse_property_line(&line) else {
            continue;
        };

        if name == "BEGIN" {
            let kind = value.trim().to_ascii_uppercase();
            if current.is_some() {
                nested_depth += 1;
            } else if kind == "VEVENT" || kind == "VTODO" {
                current = Some(ComponentBuilder {
                    is_event: kind == "VEVENT",
                    ..Default::default()
                });
            }
            continue;
        }
        if name == "END" {
            if nested_depth > 0 {
                nested_depth -= 1;
            } else if let Some(builder) = current.take() {
                if let Some(item) = finalize_component(builder, &mut warnings) {
                    items.push(item);
                }
            }
            continue;
        }

        if nested_depth > 0 {
            continue;
        }
        let Some(builder) = current.as_mut() else {
            continue;
        };

        match name.as_str() {
            "SUMMARY" => builder.summary = Some(unescape_ics_text(value)),
            "DESCRIPTION" => builder.description = Some(unescape_ics_text(value)),
            "DTSTART" => {
                match parse_ics_temporal(value, &params, &mut warnings) {
                    Ok(t) => builder.dtstart = Some(t),
                    Err(e) => warnings.push(format!("invalid DTSTART '{value}': {e}")),
                }
            }
            "DTEND" => {
                match parse_ics_temporal(value, &params, &mut warnings) {
                    Ok(t) => builder.dtend = Some(t),
                    Err(e) => warnings.push(format!("invalid DTEND '{value}': {e}")),
                }
            }
            "DUE" => {
                match parse_ics_temporal(value, &params, &mut warnings) {
                    Ok(t) => builder.due = Some(t),
                    Err(e) => warnings.push(format!("invalid DUE '{value}': {e}")),
                }
            }
            "COMPLETED" => {
                if let Ok(t) = parse_ics_temporal(value, &params, &mut warnings) {
                    builder.completed_at = t.ms;
                }
            }
            "PRIORITY" => {
                builder.priority = match value.trim().parse::<u8>() {
                    Ok(1..=4) => Priority::High,
                    Ok(5) => Priority::Medium,
                    Ok(6..=9) => Priority::Low,
                    _ => Priority::None,
                };
            }
            "STATUS" => {
                let st = value.trim().to_ascii_uppercase();
                builder.status = if st == "COMPLETED" {
                    TaskStatus::Done
                } else {
                    TaskStatus::Todo
                };
            }
            "CATEGORIES" => {
                for cat in split_unescaped_commas(value) {
                    let cleaned = unescape_ics_text(&cat).trim().to_string();
                    if !cleaned.is_empty() && !builder.categories.contains(&cleaned) {
                        builder.categories.push(cleaned);
                    }
                }
            }
            "RRULE" => builder.rrule = Some(value.trim().to_string()),
            _ => {}
        }
    }

    ParsedIcs { items, warnings }
}

fn finalize_component(
    builder: ComponentBuilder,
    warnings: &mut Vec<String>,
) -> Option<ParsedIcsItem> {
    let title = builder.summary.unwrap_or_default().trim().to_string();
    if title.is_empty() {
        warnings.push("skipped iCalendar item with empty SUMMARY".into());
        return None;
    }

    let (start_opt, end_opt) = if builder.is_event {
        (builder.dtstart, builder.dtend)
    } else {
        match (builder.dtstart, builder.due) {
            (Some(s), d) => (Some(s), d),
            (None, Some(d)) => (Some(d), None),
            (None, None) => (None, None),
        }
    };

    let is_all_day = start_opt
        .as_ref()
        .map(|s| s.is_all_day)
        .unwrap_or(false);
    let start_date = start_opt
        .as_ref()
        .map(|s| s.date.format("%Y-%m-%d").to_string());
    let start_at = if is_all_day {
        None
    } else {
        start_opt.as_ref().and_then(|s| s.ms)
    };
    let timezone = start_opt.as_ref().and_then(|s| s.timezone.clone());

    let mut end_date: Option<String> = None;
    let mut end_at: Option<i64> = None;
    if let Some(end_t) = end_opt {
        if is_all_day && end_t.is_all_day {
            if let Some(start_t) = start_opt.as_ref() {
                // RFC 5545 DTEND;VALUE=DATE on VEVENT is exclusive.
                let inclusive = if builder.is_event && end_t.date > start_t.date {
                    end_t.date - Duration::days(1)
                } else {
                    end_t.date
                };
                if inclusive > start_t.date {
                    end_date = Some(inclusive.format("%Y-%m-%d").to_string());
                }
            }
        } else if !is_all_day {
            if let (Some(sa), Some(ea)) = (start_at, end_t.ms) {
                if ea >= sa {
                    end_at = Some(ea);
                    end_date = Some(end_t.date.format("%Y-%m-%d").to_string());
                } else {
                    warnings.push(format!(
                        "end time precedes start time for '{title}'; dropping end time"
                    ));
                }
            }
        }
    }

    let start_naive_date = start_opt.as_ref().map(|s| s.date);
    let recurrence_rule_json = match builder.rrule {
        Some(raw) => match parse_rrule_string(&raw, start_naive_date) {
            Ok(Some(rule)) => rule.to_json().ok(),
            Ok(None) => None,
            Err(err) => {
                warnings.push(format!(
                    "unsupported RRULE '{raw}' for '{title}': {err}"
                ));
                None
            }
        },
        None => None,
    };

    Some(ParsedIcsItem {
        title,
        notes_md: builder.description.unwrap_or_default(),
        priority: builder.priority,
        status: builder.status,
        is_all_day,
        start_date,
        end_date,
        start_at,
        end_at,
        timezone,
        recurrence_rule_json,
        completed_at: builder.completed_at,
        tags: builder.categories,
    })
}

fn parse_property_line(line: &str) -> Option<(String, Vec<(String, String)>, &str)> {
    let mut in_quotes = false;
    let mut colon_pos = None;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                colon_pos = Some(idx);
                break;
            }
            _ => {}
        }
    }
    let pos = colon_pos?;
    let head = &line[..pos];
    let value = &line[pos + 1..];

    let parts = split_unquoted_semicolons(head);
    let name = parts.first()?.trim().to_ascii_uppercase();
    let mut params = Vec::new();
    for p in parts.into_iter().skip(1) {
        if let Some((k, v)) = p.split_once('=') {
            let cleaned_val = v.trim().trim_matches('"').to_string();
            params.push((k.trim().to_ascii_uppercase(), cleaned_val));
        }
    }
    Some((name, params, value))
}

fn split_unquoted_semicolons(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut in_quotes = false;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => {
                out.push(&s[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn split_unescaped_commas(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut escaped = false;
    for ch in s.chars() {
        if escaped {
            buf.push('\\');
            buf.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ',' {
            out.push(std::mem::take(&mut buf));
        } else {
            buf.push(ch);
        }
    }
    if escaped {
        buf.push('\\');
    }
    out.push(buf);
    out
}

fn unescape_ics_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_ics_temporal(
    raw_value: &str,
    params: &[(String, String)],
    warnings: &mut Vec<String>,
) -> std::result::Result<IcsTemporal, String> {
    let val = raw_value.trim();
    let is_value_date = params
        .iter()
        .any(|(k, v)| k == "VALUE" && v.eq_ignore_ascii_case("DATE"));
    let tzid = params
        .iter()
        .find(|(k, _)| k == "TZID")
        .map(|(_, v)| v.as_str());

    if is_value_date || (val.len() == 8 && val.bytes().all(|b| b.is_ascii_digit())) {
        let date = parse_compact_date(val)
            .ok_or_else(|| format!("expected YYYYMMDD date, got '{val}'"))?;
        return Ok(IcsTemporal {
            is_all_day: true,
            date,
            ms: None,
            timezone: None,
        });
    }

    if let Some(utc_body) = val.strip_suffix('Z').or_else(|| val.strip_suffix('z')) {
        let naive = parse_compact_naive_datetime(utc_body)
            .ok_or_else(|| format!("expected YYYYMMDDTHHMMSSZ, got '{val}'"))?;
        let ms = naive.and_utc().timestamp_millis();
        return Ok(IcsTemporal {
            is_all_day: false,
            date: naive.date(),
            ms: Some(ms),
            timezone: Some("UTC".into()),
        });
    }

    let naive = parse_compact_naive_datetime(val)
        .ok_or_else(|| format!("expected YYYYMMDDTHHMMSS, got '{val}'"))?;
    if let Some(tz_name) = tzid {
        match tz_name.parse::<Tz>() {
            Ok(zone) => {
                let ms = resolve_local_ms(naive, zone);
                return Ok(IcsTemporal {
                    is_all_day: false,
                    date: naive.date(),
                    ms: Some(ms),
                    timezone: Some(tz_name.to_string()),
                });
            }
            Err(_) => {
                warnings.push(format!("unknown TZID '{tz_name}'; interpreting '{val}' as UTC"));
            }
        }
    }

    Ok(IcsTemporal {
        is_all_day: false,
        date: naive.date(),
        ms: Some(naive.and_utc().timestamp_millis()),
        timezone: Some("UTC".into()),
    })
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use chrono_tz::Asia::Shanghai;

    use super::*;
    use crate::models::{CreateListInput, Priority, TaskFilter, TaskStatus};
    use crate::recurrence::RecurrenceRule;
    use crate::repo::{ListRepo, TaskRepo};

    #[test]
    fn ics_importer_handles_folded_lines_vevent_vtodo_all_day_tzid_and_rrule() {
        let db = FaroDb::open_in_memory().unwrap();
        let target_list = ListRepo::create_list(
            &db,
            CreateListInput {
                name: "Calendar".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let raw_ics = concat!(
            "BEGIN:VCALENDAR\r\n",
            "VERSION:2.0\r\n",
            "PRODID:-//Test//EN\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:evt-1\r\n",
            "SUMMARY:Design\\, Review\\; Session\r\n",
            "DESCRIPTION:First line of a very long folded\r\n",
            " description\\nSecond line\r\n",
            "DTSTART;TZID=Asia/Shanghai:20261225T140000\r\n",
            "DTEND;TZID=Asia/Shanghai:20261225T153000\r\n",
            "PRIORITY:2\r\n",
            "BEGIN:VALARM\r\n",
            "ACTION:DISPLAY\r\n",
            "DESCRIPTION:Alarm should be ignored\r\n",
            "TRIGGER:-PT15M\r\n",
            "END:VALARM\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:evt-2\r\n",
            "SUMMARY:Holiday Party\r\n",
            "DTSTART;VALUE=DATE:20261226\r\n",
            "DTEND;VALUE=DATE:20261227\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VTODO\r\n",
            "UID:todo-1\r\n",
            "SUMMARY:Daily Water\r\n",
            "DUE:20261228T080000Z\r\n",
            "CATEGORIES:health,daily\r\n",
            "PRIORITY:5\r\n",
            "STATUS:COMPLETED\r\n",
            "RRULE:FREQ=DAILY;INTERVAL=2\r\n",
            "END:VTODO\r\n",
            "END:VCALENDAR\r\n"
        );

        let preview = preview_ics(&db, raw_ics, Some(&target_list.id)).unwrap();
        assert_eq!(preview.format, "ics");
        assert_eq!(preview.total_items, 3);
        assert_eq!(preview.subtask_count, 0);
        assert_eq!(preview.duplicate_count, 0);
        assert_eq!(preview.list_names, vec!["Calendar".to_string()]);

        let res = import_ics(&db, raw_ics, Some(&target_list.id), true).unwrap();
        assert_eq!(res.imported_lists, 0);
        assert_eq!(res.imported_tasks, 3);
        assert_eq!(res.imported_subtasks, 0);
        assert_eq!(res.skipped_duplicates, 0);

        let tasks = TaskRepo::list(
            &db,
            TaskFilter {
                include_done: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(tasks.len(), 3);

        let review = tasks
            .iter()
            .find(|t| t.title == "Design, Review; Session")
            .unwrap();
        assert_eq!(review.list_id.as_deref(), Some(target_list.id.as_str()));
        assert_eq!(
            review.notes_md,
            "First line of a very long foldeddescription\nSecond line"
        );
        assert_eq!(review.priority, Priority::High);
        assert!(!review.is_all_day);
        assert_eq!(
            review.start_at,
            Some(
                Shanghai
                    .with_ymd_and_hms(2026, 12, 25, 14, 0, 0)
                    .unwrap()
                    .timestamp_millis()
            )
        );
        assert_eq!(
            review.end_at,
            Some(
                Shanghai
                    .with_ymd_and_hms(2026, 12, 25, 15, 30, 0)
                    .unwrap()
                    .timestamp_millis()
            )
        );

        let party = tasks.iter().find(|t| t.title == "Holiday Party").unwrap();
        assert!(party.is_all_day);
        assert_eq!(party.start_date.as_deref(), Some("2026-12-26"));
        assert!(party.start_at.is_none());

        let todo = tasks.iter().find(|t| t.title == "Daily Water").unwrap();
        assert_eq!(todo.status, TaskStatus::Done);
        assert_eq!(todo.priority, Priority::Medium);
        assert_eq!(todo.tags, vec!["daily".to_string(), "health".to_string()]);
        assert_eq!(
            todo.start_at,
            Some(
                Utc.with_ymd_and_hms(2026, 12, 28, 8, 0, 0)
                    .unwrap()
                    .timestamp_millis()
            )
        );
        assert_eq!(
            RecurrenceRule::from_json(todo.recurrence_rule_json.as_deref().unwrap()).unwrap(),
            RecurrenceRule::Daily { interval: 2 }
        );

        // Second import skips duplicates.
        let res2 = import_ics(&db, raw_ics, Some(&target_list.id), true).unwrap();
        assert_eq!(res2.imported_tasks, 0);
        assert_eq!(res2.skipped_duplicates, 3);
    }
}
