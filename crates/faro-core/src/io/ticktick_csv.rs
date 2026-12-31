use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use chrono_tz::Tz;
use csv::ReaderBuilder;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::io::{
    load_active_list_name_map, load_existing_dup_map, make_dup_key, mark_task_done_in_tx,
    parse_rrule_string, resolve_local_ms, resolve_or_create_list_in_tx, strip_utf8_bom,
    ImportPreview, ImportResult,
};
use crate::models::{CreateTaskInput, Priority, TaskStatus};
use crate::repo::TaskRepo;

#[derive(Debug, Clone)]
struct ParsedTickTickRow {
    folder_name: Option<String>,
    list_name: Option<String>,
    title: String,
    notes_md: String,
    tags: Vec<String>,
    priority: Priority,
    status: TaskStatus,
    is_all_day: bool,
    start_date: Option<String>,
    end_date: Option<String>,
    start_at: Option<i64>,
    end_at: Option<i64>,
    timezone: Option<String>,
    recurrence_rule_json: Option<String>,
    sort_order: i64,
    completed_at: Option<i64>,
    source_id: Option<String>,
    parent_source_id: Option<String>,
}

struct ParsedCsv {
    rows: Vec<ParsedTickTickRow>,
    resolved_parent_idx: Vec<Option<usize>>,
    order: Vec<usize>,
    warnings: Vec<String>,
}

pub fn preview_ticktick_csv(db: &FaroDb, raw_csv: &str) -> Result<ImportPreview> {
    let parsed = parse_ticktick_csv(raw_csv)?;
    let conn = db.conn();
    let list_map = load_active_list_name_map(&conn)?;
    let mut dup_map = load_existing_dup_map(&conn)?;

    let mut list_names = Vec::new();
    let mut seen_lists = HashSet::new();
    let mut subtask_count = 0usize;
    let mut duplicate_count = 0usize;
    let mut sample_titles = Vec::new();

    for &idx in &parsed.order {
        let row = &parsed.rows[idx];
        if let Some(name) = row.list_name.as_deref() {
            if seen_lists.insert(name.to_lowercase()) {
                list_names.push(name.to_string());
            }
        }
        if parsed.resolved_parent_idx[idx].is_some() {
            subtask_count += 1;
        }
        if sample_titles.len() < 10 {
            sample_titles.push(row.title.clone());
        }
        let existing_list_id = row
            .list_name
            .as_deref()
            .and_then(|name| list_map.get(&name.to_lowercase()).map(String::as_str));
        let key = make_dup_key(
            &row.title,
            existing_list_id,
            row.start_date.as_deref(),
            row.start_at,
        );
        if dup_map.contains_key(&key) {
            duplicate_count += 1;
        } else {
            dup_map.insert(key, String::new());
        }
    }

    Ok(ImportPreview {
        format: "ticktick_csv".into(),
        list_names,
        total_items: parsed.rows.len(),
        subtask_count,
        duplicate_count,
        sample_titles,
        warnings: parsed.warnings,
    })
}

pub fn import_ticktick_csv(
    db: &FaroDb,
    raw_csv: &str,
    skip_duplicates: bool,
) -> Result<ImportResult> {
    let parsed = parse_ticktick_csv(raw_csv)?;
    let now = Utc::now().timestamp_millis();
    let device_id = db.device_id().to_string();

    db.with_immediate_tx(|tx| {
        let mut dup_map = load_existing_dup_map(tx)?;
        let mut folder_cache = HashMap::new();
        let mut list_cache = HashMap::new();
        let mut source_to_task_id: HashMap<String, String> = HashMap::new();

        let mut next_hlc = db.peek_next_hlc();
        let mut used_hlc = false;
        let mut alloc_hlc = || {
            let h = next_hlc;
            next_hlc += 1;
            used_hlc = true;
            h
        };

        let mut imported_lists = 0usize;
        let mut imported_tasks = 0usize;
        let mut imported_subtasks = 0usize;
        let mut skipped_duplicates = 0usize;
        let mut warnings = parsed.warnings;

        // Topological order guarantees roots (pass 1) precede children by ascending depth (pass 2).
        for &idx in &parsed.order {
            let row = &parsed.rows[idx];
            let list_id = match row.list_name.as_deref() {
                Some(lname) => {
                    let (lid, created) = resolve_or_create_list_in_tx(
                        tx,
                        &device_id,
                        &mut alloc_hlc,
                        lname,
                        row.folder_name.as_deref(),
                        &mut folder_cache,
                        &mut list_cache,
                        now,
                    )?;
                    if created {
                        imported_lists += 1;
                    }
                    Some(lid)
                }
                None => None,
            };

            let key = make_dup_key(
                &row.title,
                list_id.as_deref(),
                row.start_date.as_deref(),
                row.start_at,
            );
            if skip_duplicates {
                if let Some(existing_id) = dup_map.get(&key) {
                    if let Some(src_id) = row.source_id.as_deref() {
                        source_to_task_id.insert(src_id.to_string(), existing_id.clone());
                    }
                    skipped_duplicates += 1;
                    continue;
                }
            }

            let parent_task_id = match parsed.resolved_parent_idx[idx] {
                Some(pidx) => parsed.rows[pidx]
                    .source_id
                    .as_deref()
                    .and_then(|psid| source_to_task_id.get(psid).cloned())
                    .or_else(|| {
                        warnings.push(format!(
                            "parent task unavailable for '{}'; imported as root task",
                            row.title
                        ));
                        None
                    }),
                None => None,
            };
            let is_subtask = parent_task_id.is_some();

            let input = CreateTaskInput {
                title: row.title.clone(),
                parent_task_id,
                list_id,
                notes_md: row.notes_md.clone(),
                priority: row.priority,
                quadrant_override: None,
                is_all_day: row.is_all_day,
                start_date: row.start_date.clone(),
                end_date: row.end_date.clone(),
                start_at: row.start_at,
                end_at: row.end_at,
                timezone: row.timezone.clone(),
                recurrence_rule_json: row.recurrence_rule_json.clone(),
                sort_order: row.sort_order,
                tags: row.tags.clone(),
                reminders: Vec::new(),
                ..Default::default()
            };
            let created = TaskRepo::create_in_tx(tx, &device_id, &mut alloc_hlc, input)?;
            if row.status == TaskStatus::Done {
                mark_task_done_in_tx(
                    tx,
                    &device_id,
                    &mut alloc_hlc,
                    &created.id,
                    row.completed_at.unwrap_or(now),
                    now,
                )?;
            }

            if let Some(src_id) = row.source_id.as_deref() {
                source_to_task_id.insert(src_id.to_string(), created.id.clone());
            }
            dup_map.entry(key).or_insert(created.id);

            imported_tasks += 1;
            if is_subtask {
                imported_subtasks += 1;
            }
        }

        if used_hlc {
            db.commit_hlc(next_hlc - 1);
        }

        Ok(ImportResult {
            imported_lists,
            imported_tasks,
            imported_subtasks,
            skipped_duplicates,
            warnings,
        })
    })
}

fn parse_ticktick_csv(raw_csv: &str) -> Result<ParsedCsv> {
    let text = strip_utf8_bom(raw_csv);
    let mut offset = 0usize;
    let mut header_start = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if !trimmed.is_empty() && row_has_title_header(trimmed) {
            header_start = Some(offset);
            break;
        }
        offset += line.len();
    }

    let Some(start) = header_start else {
        return Err(FaroError::Validation(
            "TickTick CSV header row containing 'Title' not found".into(),
        ));
    };

    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(text[start..].as_bytes());

    let headers = reader
        .headers()
        .map_err(|e| FaroError::Validation(format!("invalid TickTick CSV header: {e}")))?
        .clone();
    let col_map: HashMap<String, usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| (h.trim().to_ascii_lowercase(), i))
        .collect();

    let get_field = |rec: &csv::StringRecord, name: &str| -> String {
        col_map
            .get(&name.to_ascii_lowercase())
            .and_then(|&i| rec.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };

    let mut rows = Vec::new();
    let mut warnings = Vec::new();

    for (line_idx, result) in reader.records().enumerate() {
        let rec = result.map_err(|e| {
            FaroError::Validation(format!("invalid TickTick CSV row {}: {e}", line_idx + 1))
        })?;
        let title = get_field(&rec, "title");
        if title.is_empty() {
            continue;
        }

        let folder_name = non_empty(get_field(&rec, "folder name"));
        let list_name = non_empty(get_field(&rec, "list name"));
        let notes_md = get_field(&rec, "content");
        let tags: Vec<String> = get_field(&rec, "tags")
            .split(',')
            .map(|t| t.trim().trim_start_matches('#').trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();

        let tz_raw = get_field(&rec, "timezone");
        let (timezone, zone) = if tz_raw.is_empty() {
            (None, None)
        } else {
            match tz_raw.parse::<Tz>() {
                Ok(tz) => (Some(tz_raw), Some(tz)),
                Err(_) => {
                    warnings.push(format!(
                        "unknown timezone '{tz_raw}' for task '{title}'; ignoring timezone"
                    ));
                    (None, None)
                }
            }
        };

        let all_day_flag = parse_optional_bool(&get_field(&rec, "is all day"));
        let start_raw = get_field(&rec, "start date");
        let due_raw = get_field(&rec, "due date");
        let parsed_start = if start_raw.is_empty() {
            None
        } else {
            parse_ticktick_temporal(&start_raw, zone, &title, &mut warnings)
        };
        let parsed_due = if due_raw.is_empty() {
            None
        } else {
            parse_ticktick_temporal(&due_raw, zone, &title, &mut warnings)
        };

        let (eff_start, eff_due) = match (parsed_start, parsed_due) {
            (Some(s), d) => (Some(s), d),
            (None, Some(d)) => (Some(d), None),
            (None, None) => (None, None),
        };

        let has_time = eff_start.as_ref().is_some_and(|t| t.ms.is_some())
            || eff_due.as_ref().is_some_and(|t| t.ms.is_some());
        let is_all_day = all_day_flag.unwrap_or(!has_time && (eff_start.is_some() || eff_due.is_some()));

        let mut start_date = eff_start.as_ref().map(|t| t.date.format("%Y-%m-%d").to_string());
        let mut end_date = eff_due.as_ref().map(|t| t.date.format("%Y-%m-%d").to_string());
        let start_at = if is_all_day {
            None
        } else {
            eff_start.as_ref().and_then(|t| t.ms)
        };
        let mut end_at = if is_all_day {
            None
        } else {
            eff_due.as_ref().and_then(|t| t.ms)
        };

        if let (Some(sd), Some(ed)) = (start_date.as_deref(), end_date.as_deref()) {
            if ed < sd {
                warnings.push(format!(
                    "due date {ed} is before start date {sd} for '{title}'; dropping end date"
                ));
                end_date = None;
            }
        }
        if let (Some(sa), Some(ea)) = (start_at, end_at) {
            if ea < sa {
                warnings.push(format!(
                    "due time precedes start time for '{title}'; dropping end time"
                ));
                end_at = None;
            }
        }
        if start_date.is_none() && end_date.is_some() {
            start_date = end_date.take();
        }

        let priority = parse_ticktick_priority(&get_field(&rec, "priority"), &title, &mut warnings);
        let status = parse_ticktick_status(&get_field(&rec, "status"), &title, &mut warnings);
        let completed_at = non_empty(get_field(&rec, "completed time"))
            .and_then(|raw| parse_ticktick_temporal(&raw, zone, &title, &mut warnings))
            .and_then(|t| t.ms);

        let repeat_raw = get_field(&rec, "repeat");
        let start_naive_date = eff_start.as_ref().map(|t| t.date);
        let recurrence_rule_json = if repeat_raw.is_empty() {
            None
        } else {
            match parse_rrule_string(&repeat_raw, start_naive_date) {
                Ok(Some(rule)) => Some(rule.to_json()?),
                Ok(None) => None,
                Err(err) => {
                    warnings.push(format!(
                        "unsupported repeat rule '{repeat_raw}' for '{title}': {err}"
                    ));
                    None
                }
            }
        };

        let sort_order = get_field(&rec, "order").parse::<i64>().unwrap_or(0);
        let source_id = non_empty(get_field(&rec, "taskid"));
        let parent_source_id = non_empty(get_field(&rec, "parentid"));

        rows.push(ParsedTickTickRow {
            folder_name,
            list_name,
            title,
            notes_md,
            tags,
            priority,
            status,
            is_all_day,
            start_date,
            end_date,
            start_at,
            end_at,
            timezone,
            recurrence_rule_json,
            sort_order,
            completed_at,
            source_id,
            parent_source_id,
        });
    }

    let (resolved_parent_idx, order) = build_topological_order(&rows, &mut warnings);
    Ok(ParsedCsv {
        rows,
        resolved_parent_idx,
        order,
        warnings,
    })
}

fn row_has_title_header(line: &str) -> bool {
    let mut rdr = ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(line.as_bytes());
    if let Some(Ok(rec)) = rdr.records().next() {
        rec.iter().any(|field| field.trim().eq_ignore_ascii_case("title"))
    } else {
        false
    }
}

fn build_topological_order(
    rows: &[ParsedTickTickRow],
    warnings: &mut Vec<String>,
) -> (Vec<Option<usize>>, Vec<usize>) {
    let mut source_map: HashMap<&str, usize> = HashMap::new();
    for (idx, row) in rows.iter().enumerate() {
        if let Some(src_id) = row.source_id.as_deref() {
            source_map.entry(src_id).or_insert(idx);
        }
    }

    let mut resolved_parent: Vec<Option<usize>> = Vec::with_capacity(rows.len());
    for row in rows {
        match row.parent_source_id.as_deref() {
            Some(pid) => match source_map.get(pid) {
                Some(&pidx) => resolved_parent.push(Some(pidx)),
                None => {
                    warnings.push(format!(
                        "dangling parentId '{pid}' for task '{}'; imported as root task",
                        row.title
                    ));
                    resolved_parent.push(None);
                }
            },
            None => resolved_parent.push(None),
        }
    }

    // Phase 1: break all self-loops and cycles so resolved_parent is strictly acyclic.
    let mut state = vec![0u8; rows.len()]; // 0 = unvisited, 1 = active path, 2 = acyclic
    for i in 0..rows.len() {
        if state[i] == 2 {
            continue;
        }
        let mut path = Vec::new();
        let mut curr = Some(i);
        while let Some(idx) = curr {
            match state[idx] {
                2 => break,
                1 => {
                    warnings.push(format!(
                        "parentId cycle detected at task '{}'; breaking link to root",
                        rows[idx].title
                    ));
                    resolved_parent[idx] = None;
                    break;
                }
                _ => {
                    state[idx] = 1;
                    path.push(idx);
                    curr = resolved_parent[idx];
                }
            }
        }
        for idx in path {
            state[idx] = 2;
        }
    }

    // Phase 2: compute depths top-down from roots on the acyclic resolved_parent graph.
    let mut depths: Vec<Option<usize>> = vec![None; rows.len()];
    for i in 0..rows.len() {
        let mut chain = Vec::new();
        let mut curr = Some(i);
        let mut base_depth = 0usize;
        while let Some(idx) = curr {
            if let Some(d) = depths[idx] {
                base_depth = d + 1;
                break;
            }
            chain.push(idx);
            curr = resolved_parent[idx];
        }
        for (offset, &idx) in chain.iter().rev().enumerate() {
            depths[idx] = Some(base_depth + offset);
        }
    }

    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&idx| (depths[idx].unwrap_or(0), idx));
    (resolved_parent, order)
}

struct ParsedDateTime {
    date: NaiveDate,
    ms: Option<i64>,
}

fn parse_ticktick_temporal(
    raw: &str,
    zone: Option<Tz>,
    title: &str,
    warnings: &mut Vec<String>,
) -> Option<ParsedDateTime> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        let date = zone
            .map(|tz| dt.with_timezone(&tz).date_naive())
            .unwrap_or_else(|| dt.date_naive());
        return Some(ParsedDateTime {
            date,
            ms: Some(dt.timestamp_millis()),
        });
    }

    for fmt in [
        "%Y-%m-%dT%H:%M:%S%.f%z",
        "%Y-%m-%dT%H:%M:%S%z",
        "%Y-%m-%d %H:%M:%S%z",
        "%Y-%m-%dT%H:%M%z",
    ] {
        if let Ok(dt) = DateTime::parse_from_str(trimmed, fmt) {
            let date = zone
                .map(|tz| dt.with_timezone(&tz).date_naive())
                .unwrap_or_else(|| dt.date_naive());
            return Some(ParsedDateTime {
                date,
                ms: Some(dt.timestamp_millis()),
            });
        }
    }

    for fmt in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            let ms = match zone {
                Some(tz) => resolve_local_ms(naive, tz),
                None => naive.and_utc().timestamp_millis(),
            };
            return Some(ParsedDateTime {
                date: naive.date(),
                ms: Some(ms),
            });
        }
    }

    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Some(ParsedDateTime { date, ms: None });
    }

    warnings.push(format!("unrecognized date '{trimmed}' for task '{title}'"));
    None
}

fn parse_ticktick_priority(raw: &str, title: &str, warnings: &mut Vec<String>) -> Priority {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "0" | "none" => Priority::None,
        "1" | "low" => Priority::Low,
        "3" | "medium" => Priority::Medium,
        "5" | "high" => Priority::High,
        other => {
            warnings.push(format!(
                "unknown TickTick priority '{other}' for task '{title}'; defaulting to none"
            ));
            Priority::None
        }
    }
}

fn parse_ticktick_status(raw: &str, title: &str, warnings: &mut Vec<String>) -> TaskStatus {
    match raw.trim() {
        "" | "0" => TaskStatus::Todo,
        "2" => TaskStatus::Done,
        other => {
            warnings.push(format!(
                "unknown TickTick status '{other}' for task '{title}'; importing as todo"
            ));
            TaskStatus::Todo
        }
    }
}

fn parse_optional_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "y" => Some(true),
        "false" | "0" | "no" | "n" => Some(false),
        _ => None,
    }
}

fn non_empty(value: String) -> Option<String> {
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Priority, TaskFilter, TaskStatus};
    use crate::recurrence::RecurrenceRule;
    use crate::repo::{ListRepo, TaskRepo};

    #[test]
    fn ticktick_csv_skips_bom_and_metadata_preamble_and_links_out_of_order_parent_ids() {
        let db = FaroDb::open_in_memory().unwrap();
        let raw_csv = concat!(
            "\u{feff}\"Date: 2026-12-25+0800\"\r\n",
            "\"Version: 7.1\"\r\n",
            "\"Status: \"\r\n",
            "\"Note: TickTick export\"\r\n",
            "\r\n",
            "\"Folder Name\",\"List Name\",\"Title\",\"Kind\",\"Tags\",\"Content\",\"Is Check list\",\"Start Date\",\"Due Date\",\"Reminder\",\"Repeat\",\"Priority\",\"Status\",\"Created Time\",\"Completed Time\",\"Order\",\"Timezone\",\"Is All Day\",\"Is Floating\",\"Column Name\",\"Column Id\",\"View Mode\",\"taskId\",\"parentId\"\r\n",
            "\"WorkFolder\",\"Sprint\",\"Child Subtask\",\"TEXT\",\"sub, backend\",\"Subtask notes\",\"N\",\"2026-12-25T10:00:00+0800\",\"2026-12-25T11:00:00+0800\",\"\",\"\",\"3\",\"0\",\"2026-12-20T09:00:00+0800\",\"\",\"2\",\"Asia/Shanghai\",\"false\",\"false\",\"\",\"\",\"list\",\"child-1\",\"parent-1\"\r\n",
            "\"WorkFolder\",\"Sprint\",\"Parent Task\",\"TEXT\",\"plan, q4\",\"Parent notes\",\"N\",\"2026-12-25T09:00:00+0800\",\"2026-12-25T12:00:00+0800\",\"\",\"RRULE:FREQ=WEEKLY;BYDAY=MO,WE\",\"5\",\"0\",\"2026-12-19T09:00:00+0800\",\"\",\"1\",\"Asia/Shanghai\",\"false\",\"false\",\"\",\"\",\"list\",\"parent-1\",\"\"\r\n",
            "\"WorkFolder\",\"Sprint\",\"Low Completed\",\"TEXT\",\"archive\",\"Done item\",\"N\",\"2026-12-24\",\"\",\"\",\"\",\"1\",\"2\",\"2026-12-18T09:00:00+0800\",\"2026-12-24T18:00:00+0800\",\"3\",\"Asia/Shanghai\",\"true\",\"false\",\"\",\"\",\"list\",\"done-1\",\"\"\r\n",
            "\"\",\"\",\"Orphan Child\",\"TEXT\",\"\",\"No parent in file\",\"N\",\"2026-12-26\",\"\",\"\",\"\",\"0\",\"0\",\"2026-12-21T09:00:00+0800\",\"\",\"4\",\"\",\"true\",\"false\",\"\",\"\",\"list\",\"orphan-1\",\"missing-parent\"\r\n"
        );

        let preview = preview_ticktick_csv(&db, raw_csv).unwrap();
        assert_eq!(preview.format, "ticktick_csv");
        assert_eq!(preview.total_items, 4);
        assert_eq!(preview.subtask_count, 1);
        assert_eq!(preview.duplicate_count, 0);
        assert_eq!(preview.list_names, vec!["Sprint".to_string()]);
        assert!(!preview.warnings.is_empty());

        let res = import_ticktick_csv(&db, raw_csv, true).unwrap();
        assert_eq!(res.imported_lists, 1);
        assert_eq!(res.imported_tasks, 4);
        assert_eq!(res.imported_subtasks, 1);
        assert_eq!(res.skipped_duplicates, 0);
        assert!(!res.warnings.is_empty());

        let tree = ListRepo::list_all(&db).unwrap();
        assert_eq!(tree.lists.len(), 1);
        assert_eq!(tree.lists[0].name, "Sprint");

        let tasks = TaskRepo::list(
            &db,
            TaskFilter {
                include_done: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(tasks.len(), 4);

        let parent = tasks.iter().find(|t| t.title == "Parent Task").unwrap();
        assert_eq!(parent.priority, Priority::High);
        assert_eq!(parent.status, TaskStatus::Todo);
        assert_eq!(parent.tags, vec!["plan".to_string(), "q4".to_string()]);
        let rule = RecurrenceRule::from_json(parent.recurrence_rule_json.as_deref().unwrap())
            .unwrap();
        assert_eq!(
            rule,
            RecurrenceRule::Weekly {
                interval: 1,
                weekdays: vec![1, 3],
            }
        );

        let child = tasks.iter().find(|t| t.title == "Child Subtask").unwrap();
        assert_eq!(child.priority, Priority::Medium);
        assert_eq!(child.parent_task_id.as_deref(), Some(parent.id.as_str()));
        assert_eq!(child.depth, 1);
        assert_eq!(child.tags, vec!["backend".to_string(), "sub".to_string()]);

        let done_item = tasks.iter().find(|t| t.title == "Low Completed").unwrap();
        assert_eq!(done_item.priority, Priority::Low);
        assert_eq!(done_item.status, TaskStatus::Done);
        assert!(done_item.is_all_day);
        assert_eq!(done_item.start_date.as_deref(), Some("2026-12-24"));

        let orphan = tasks.iter().find(|t| t.title == "Orphan Child").unwrap();
        assert_eq!(orphan.priority, Priority::None);
        assert!(orphan.parent_task_id.is_none());
        assert!(orphan.list_id.is_none());

        // Second import skips duplicates.
        let res2 = import_ticktick_csv(&db, raw_csv, true).unwrap();
        assert_eq!(res2.imported_lists, 0);
        assert_eq!(res2.imported_tasks, 0);
        assert_eq!(res2.imported_subtasks, 0);
        assert_eq!(res2.skipped_duplicates, 4);
    }

    #[test]
    fn ticktick_csv_three_node_cycle_breaks_cleanly_and_orders_parents_before_children() {
        let db = FaroDb::open_in_memory().unwrap();
        // Cycle: n0 -> n1 -> n2 -> n0 (breaks at n0 -> None; n2 attaches to n0; n1 attaches to n2).
        let raw_csv = concat!(
            "\"Title\",\"Repeat\",\"taskId\",\"parentId\"\r\n",
            "\"Node 0\",\"a每星期\",\"n0\",\"n1\"\r\n",
            "\"Node 1\",\"RRULE:FREQ=WEEKLY;BYDAY=周一\",\"n1\",\"n2\"\r\n",
            "\"Node 2\",\"\",\"n2\",\"n0\"\r\n"
        );

        let res = import_ticktick_csv(&db, raw_csv, true).unwrap();
        assert_eq!(res.imported_tasks, 3);
        assert_eq!(res.imported_subtasks, 2);
        assert!(res.warnings.iter().any(|w| w.contains("cycle")));
        assert!(res.warnings.iter().any(|w| w.contains("a每星期")));
        assert!(res.warnings.iter().any(|w| w.contains("周一")));

        let tasks = TaskRepo::list(&db, TaskFilter::default()).unwrap();
        assert_eq!(tasks.len(), 3);
        let n0 = tasks.iter().find(|t| t.title == "Node 0").unwrap();
        let n2 = tasks.iter().find(|t| t.title == "Node 2").unwrap();
        let n1 = tasks.iter().find(|t| t.title == "Node 1").unwrap();

        assert!(n0.parent_task_id.is_none());
        assert_eq!(n0.depth, 0);
        assert_eq!(n2.parent_task_id.as_deref(), Some(n0.id.as_str()));
        assert_eq!(n2.depth, 1);
        assert_eq!(n1.parent_task_id.as_deref(), Some(n2.id.as_str()));
        assert_eq!(n1.depth, 2);
    }

    #[test]
    fn ticktick_csv_reimport_into_existing_list_skips_orphan_folder_and_leaves_hlc_unchanged() {
        let db = FaroDb::open_in_memory().unwrap();
        let existing_list = ListRepo::create_list(
            &db,
            crate::models::CreateListInput {
                name: "Sprint".into(),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::create(
            &db,
            crate::models::CreateTaskInput {
                title: "Existing Task".into(),
                list_id: Some(existing_list.id.clone()),
                start_date: Some("2026-12-25".into()),
                is_all_day: true,
                ..Default::default()
            },
        )
        .unwrap();

        let hlc_before = db.current_hlc();
        let ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();

        let raw_csv = concat!(
            "\"Folder Name\",\"List Name\",\"Title\",\"Start Date\",\"Is All Day\"\r\n",
            "\"OrphanFolder\",\"Sprint\",\"Existing Task\",\"2026-12-25\",\"true\"\r\n"
        );
        let res = import_ticktick_csv(&db, raw_csv, true).unwrap();
        assert_eq!(res.imported_lists, 0);
        assert_eq!(res.imported_tasks, 0);
        assert_eq!(res.skipped_duplicates, 1);

        let tree = ListRepo::list_all(&db).unwrap();
        assert!(tree.folders.is_empty(), "must not create orphaned folder");
        assert_eq!(tree.lists.len(), 1);
        assert!(tree.lists[0].folder_id.is_none());

        assert_eq!(db.current_hlc(), hlc_before);
        let ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops_after, ops_before);
    }
}
