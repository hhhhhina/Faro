use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{Duration, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::{params, params_from_iter, types::Value as SqlValue, Connection, OptionalExtension, Row, Transaction};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::models::{
    CreateTaskInput, DiagnoseAction, Priority, Quadrant, ReminderMode, ResistanceLevel,
    TagWithCount, Task, TaskFilter, TaskReminder, TaskReminderInput, TaskStatus, TaskView,
    UpdateTaskInput,
};
use crate::settings::{SettingsRepo, MAX_REMINDER_MESSAGE_CHARS};

pub struct TaskRepo;

impl TaskRepo {
    pub fn create(db: &FaroDb, input: CreateTaskInput) -> Result<Task> {
        db.with_immediate_tx(|tx| Self::create_in_tx(tx, db.device_id(), || db.next_hlc(), input))
    }

    pub(crate) fn create_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: impl FnOnce() -> i64,
        input: CreateTaskInput,
    ) -> Result<Task> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(FaroError::Validation("task title cannot be empty".into()));
        }
        validate_date_opt("start_date", input.start_date.as_deref())?;
        validate_date_opt("end_date", input.end_date.as_deref())?;
        validate_date_range(input.start_date.as_deref(), input.end_date.as_deref())?;
        validate_time_range(input.start_at, input.end_at)?;
        validate_timezone_opt(input.timezone.as_deref())?;
        if let Some(raw) = input.recurrence_rule_json.as_deref() {
            crate::recurrence::RecurrenceRule::from_json(raw)?;
        }
        for reminder in &input.reminders {
            validate_hhmm_opt(reminder.fixed_time.as_deref())?;
        }
        if input.postpone_days < 0 {
            return Err(FaroError::Validation(
                "postpone_days cannot be negative".into(),
            ));
        }
        let reminder_message = normalize_reminder_message(input.reminder_message)?;
        let normalized_tags = normalize_tags(&input.tags)?;

        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();

        let (root_task_id, depth) = match input.parent_task_id.as_deref() {
            Some(parent_id) => {
                let parent = fetch_active_parent_info(tx, parent_id)?;
                let root = parent.root_task_id.unwrap_or(parent.id);
                (Some(root), parent.depth + 1)
            }
            None => (None, 0),
        };

        if let Some(list_id) = input.list_id.as_deref() {
            ensure_active_list(tx, list_id)?;
        }
        let hlc = alloc_hlc();

        tx.execute(
            "INSERT INTO tasks (
                id, parent_task_id, root_task_id, depth, list_id, title, notes_md,
                priority, status, quadrant_override, is_all_day, start_date, end_date,
                start_at, end_at, timezone, recurrence_rule_json, sort_order,
                completed_at, created_at, updated_at, deleted_at,
                resistance_level, postpone_days, ice_broken, ice_broken_at,
                micro_step_0, prep_draft_md, waiting_reason, reminder_message,
                reward_points, estimated_minutes, failed_at, completion_outcome
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, 'todo', ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16, ?17,
                NULL, ?18, ?18, NULL,
                ?19, ?20, ?21, ?22,
                ?23, ?24, ?25, ?26,
                ?27, ?28, NULL, NULL
            )",
            params![
                id,
                input.parent_task_id,
                root_task_id,
                depth,
                input.list_id,
                title,
                input.notes_md,
                input.priority.as_i64(),
                input.quadrant_override.map(Quadrant::as_i64),
                i64::from(input.is_all_day),
                input.start_date,
                input.end_date,
                input.start_at,
                input.end_at,
                input.timezone,
                input.recurrence_rule_json,
                input.sort_order,
                now,
                input.resistance_level.as_str(),
                input.postpone_days,
                i64::from(input.ice_broken),
                input.ice_broken_at,
                input.micro_step_0,
                input.prep_draft_md,
                input.waiting_reason,
                reminder_message,
                input.reward_points.map(|v| v.clamp(1, 500)),
                input.estimated_minutes.map(|v| v.clamp(0, 480)),
            ],
        )?;

        let patch = json!({
            "id": id,
            "parent_task_id": input.parent_task_id,
            "root_task_id": root_task_id,
            "depth": depth,
            "list_id": input.list_id,
            "title": title,
            "notes_md": input.notes_md,
            "priority": input.priority.as_i64(),
            "status": TaskStatus::Todo.as_str(),
            "quadrant_override": input.quadrant_override.map(Quadrant::as_i64),
            "is_all_day": input.is_all_day,
            "start_date": input.start_date,
            "end_date": input.end_date,
            "start_at": input.start_at,
            "end_at": input.end_at,
            "timezone": input.timezone,
            "recurrence_rule_json": input.recurrence_rule_json,
            "sort_order": input.sort_order,
            "completed_at": Value::Null,
            "created_at": now,
            "updated_at": now,
            "deleted_at": Value::Null,
            "resistance_level": input.resistance_level.as_str(),
            "postpone_days": input.postpone_days,
            "ice_broken": input.ice_broken,
            "ice_broken_at": input.ice_broken_at,
            "micro_step_0": input.micro_step_0,
            "prep_draft_md": input.prep_draft_md,
            "waiting_reason": input.waiting_reason,
            "reminder_message": reminder_message,
            "reward_points": input.reward_points.map(|v| v.clamp(1, 500)),
            "estimated_minutes": input.estimated_minutes.map(|v| v.clamp(0, 480)),
            "failed_at": serde_json::Value::Null,
            "completion_outcome": serde_json::Value::Null,
        })
        .to_string();
        FaroDb::record_sync_op(tx, device_id, hlc, "task", &id, &patch)?;

        let tags = sync_task_tags(tx, device_id, hlc, &id, &normalized_tags, now)?;
        let default_all_day_time = if input.is_all_day
            && input.reminders.iter().any(|r| r.fixed_time.is_none())
        {
            SettingsRepo::load_preferences_with_conn(tx)?.default_all_day_reminder_time
        } else {
            String::new()
        };
        let reminders = insert_reminders(
            tx,
            device_id,
            hlc,
            &id,
            &input.reminders,
            input.is_all_day,
            &default_all_day_time,
            now,
        )?;

        Ok(Task {
            id,
            parent_task_id: input.parent_task_id,
            root_task_id,
            depth,
            list_id: input.list_id,
            title: title.to_string(),
            notes_md: input.notes_md,
            priority: input.priority,
            status: TaskStatus::Todo,
            quadrant_override: input.quadrant_override,
            is_all_day: input.is_all_day,
            start_date: input.start_date,
            end_date: input.end_date,
            start_at: input.start_at,
            end_at: input.end_at,
            timezone: input.timezone,
            recurrence_rule_json: input.recurrence_rule_json,
            sort_order: input.sort_order,
            completed_at: None,
            created_at: now,
            updated_at: now,
            deleted_at: None,
            resistance_level: input.resistance_level,
            postpone_days: input.postpone_days,
            ice_broken: input.ice_broken,
            ice_broken_at: input.ice_broken_at,
            micro_step_0: input.micro_step_0,
            prep_draft_md: input.prep_draft_md,
            waiting_reason: input.waiting_reason,
            reminder_message,
            reward_points: input.reward_points.map(|v| v.clamp(1, 500)),
            estimated_minutes: input.estimated_minutes.map(|v| v.clamp(0, 480)),
            failed_at: None,
            completion_outcome: None,
            tags,
            reminders,
        })
    }

    pub fn update(db: &FaroDb, id: &str, input: UpdateTaskInput) -> Result<Task> {
        db.with_immediate_tx(|tx| Self::update_in_tx(tx, db.device_id(), || db.next_hlc(), id, input))
    }

    pub(crate) fn update_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: impl FnOnce() -> i64,
        id: &str,
        input: UpdateTaskInput,
    ) -> Result<Task> {
        let now = Utc::now().timestamp_millis();

        let mut task = fetch_task_row(tx, id)?;
        if task.deleted_at.is_some() {
            return Err(FaroError::Validation(format!(
                "cannot update deleted task {id}"
            )));
        }

        let old_is_all_day = task.is_all_day;
        let old_effective_date = effective_schedule_date(&task);
        let schedule_touched = input.start_date.is_some() || input.start_at.is_some();
        let explicit_postpone_days = input.postpone_days;
        let mut patch = Map::new();
        let mut reparented = false;

        if let Some(new_parent_opt) = input.parent_task_id {
            if new_parent_opt != task.parent_task_id {
                match new_parent_opt.as_deref() {
                    Some(new_parent_id) => {
                        let new_parent = ensure_no_cycle_and_fetch_parent(tx, id, new_parent_id)?;
                        task.parent_task_id = Some(new_parent.id.clone());
                        task.root_task_id = Some(new_parent.root_task_id.unwrap_or(new_parent.id));
                        task.depth = new_parent.depth + 1;
                    }
                    None => {
                        task.parent_task_id = None;
                        task.root_task_id = None;
                        task.depth = 0;
                    }
                }
                patch.insert("parent_task_id".into(), json!(task.parent_task_id));
                patch.insert("root_task_id".into(), json!(task.root_task_id));
                patch.insert("depth".into(), json!(task.depth));
                reparented = true;
            }
        }

        if let Some(list_id) = input.list_id {
            if let Some(lid) = list_id.as_deref() {
                ensure_active_list(tx, lid)?;
            }
            patch.insert("list_id".into(), json!(list_id));
            task.list_id = list_id;
        }

        if let Some(title) = input.title {
            let trimmed = title.trim();
            if trimmed.is_empty() {
                return Err(FaroError::Validation("task title cannot be empty".into()));
            }
            patch.insert("title".into(), json!(trimmed));
            task.title = trimmed.to_string();
        }

        if let Some(notes_md) = input.notes_md {
            patch.insert("notes_md".into(), json!(notes_md));
            task.notes_md = notes_md;
        }

        if let Some(priority) = input.priority {
            patch.insert("priority".into(), json!(priority.as_i64()));
            task.priority = priority;
        }

        if let Some(quadrant_override) = input.quadrant_override {
            patch.insert(
                "quadrant_override".into(),
                json!(quadrant_override.map(Quadrant::as_i64)),
            );
            task.quadrant_override = quadrant_override;
        }

        if let Some(is_all_day) = input.is_all_day {
            patch.insert("is_all_day".into(), json!(is_all_day));
            task.is_all_day = is_all_day;
        }

        if let Some(start_date) = input.start_date {
            validate_date_opt("start_date", start_date.as_deref())?;
            patch.insert("start_date".into(), json!(start_date));
            task.start_date = start_date;
        }

        if let Some(end_date) = input.end_date {
            validate_date_opt("end_date", end_date.as_deref())?;
            patch.insert("end_date".into(), json!(end_date));
            task.end_date = end_date;
        }
        validate_date_range(task.start_date.as_deref(), task.end_date.as_deref())?;

        if let Some(start_at) = input.start_at {
            patch.insert("start_at".into(), json!(start_at));
            task.start_at = start_at;
        }

        if let Some(end_at) = input.end_at {
            patch.insert("end_at".into(), json!(end_at));
            task.end_at = end_at;
        }
        validate_time_range(task.start_at, task.end_at)?;

        if let Some(timezone) = input.timezone {
            validate_timezone_opt(timezone.as_deref())?;
            patch.insert("timezone".into(), json!(timezone));
            task.timezone = timezone;
        }

        if let Some(recurrence_rule_json) = input.recurrence_rule_json {
            if let Some(raw) = recurrence_rule_json.as_deref() {
                crate::recurrence::RecurrenceRule::from_json(raw)?;
            }
            patch.insert("recurrence_rule_json".into(), json!(recurrence_rule_json));
            task.recurrence_rule_json = recurrence_rule_json;
        }

        if let Some(sort_order) = input.sort_order {
            patch.insert("sort_order".into(), json!(sort_order));
            task.sort_order = sort_order;
        }

        if let Some(resistance_level) = input.resistance_level {
            patch.insert("resistance_level".into(), json!(resistance_level.as_str()));
            task.resistance_level = resistance_level;
        }

        if let Some(postpone_days) = explicit_postpone_days {
            if postpone_days < 0 {
                return Err(FaroError::Validation(
                    "postpone_days cannot be negative".into(),
                ));
            }
            patch.insert("postpone_days".into(), json!(postpone_days));
            task.postpone_days = postpone_days;
        } else if task.status == TaskStatus::Todo && schedule_touched {
            let new_effective_date = effective_schedule_date(&task);
            if let (Some(old_d), Some(new_d)) = (old_effective_date, new_effective_date) {
                if new_d > old_d {
                    task.postpone_days = task.postpone_days.saturating_add(1);
                    patch.insert("postpone_days".into(), json!(task.postpone_days));
                }
            }
        }

        if let Some(ice_broken) = input.ice_broken {
            patch.insert("ice_broken".into(), json!(ice_broken));
            task.ice_broken = ice_broken;
        }

        if let Some(ice_broken_at) = input.ice_broken_at {
            patch.insert("ice_broken_at".into(), json!(ice_broken_at));
            task.ice_broken_at = ice_broken_at;
        }

        if let Some(micro_step_0) = input.micro_step_0 {
            patch.insert("micro_step_0".into(), json!(micro_step_0));
            task.micro_step_0 = micro_step_0;
        }

        if let Some(prep_draft_md) = input.prep_draft_md {
            patch.insert("prep_draft_md".into(), json!(prep_draft_md));
            task.prep_draft_md = prep_draft_md;
        }

        if let Some(waiting_reason) = input.waiting_reason {
            patch.insert("waiting_reason".into(), json!(waiting_reason));
            task.waiting_reason = waiting_reason;
        }

        if let Some(reminder_message_opt) = input.reminder_message {
            let normalized_msg = normalize_reminder_message(reminder_message_opt)?;
            patch.insert("reminder_message".into(), json!(normalized_msg));
            task.reminder_message = normalized_msg;
        }
        if let Some(rp_opt) = input.reward_points {
            let n = rp_opt.map(|v| v.clamp(1, 500));
            patch.insert("reward_points".into(), json!(n));
            task.reward_points = n;
        }
        if let Some(em_opt) = input.estimated_minutes {
            let n = em_opt.map(|v| v.clamp(0, 480));
            patch.insert("estimated_minutes".into(), json!(n));
            task.estimated_minutes = n;
        }
        if let Some(fa_opt) = input.failed_at {
            patch.insert("failed_at".into(), json!(fa_opt));
            task.failed_at = fa_opt;
        }
        if let Some(co_opt) = input.completion_outcome {
            patch.insert("completion_outcome".into(), json!(co_opt));
            task.completion_outcome = co_opt;
        }

        let normalized_tags = input.tags.as_deref().map(normalize_tags).transpose()?;
        if let Some(new_reminders) = input.reminders.as_deref() {
            for reminder in new_reminders {
                validate_hhmm_opt(reminder.fixed_time.as_deref())?;
            }
        }

        let needs_write = !patch.is_empty() || normalized_tags.is_some() || input.reminders.is_some();
        let hlc = needs_write.then(alloc_hlc);

        if !patch.is_empty() {
            let hlc = hlc.expect("hlc allocated when patch is non-empty");
            task.updated_at = now;
            patch.insert("updated_at".into(), json!(now));

            tx.execute(
                "UPDATE tasks SET
                    parent_task_id = ?1,
                    root_task_id = ?2,
                    depth = ?3,
                    list_id = ?4,
                    title = ?5,
                    notes_md = ?6,
                    priority = ?7,
                    quadrant_override = ?8,
                    is_all_day = ?9,
                    start_date = ?10,
                    end_date = ?11,
                    start_at = ?12,
                    end_at = ?13,
                    timezone = ?14,
                    recurrence_rule_json = ?15,
                    sort_order = ?16,
                    resistance_level = ?17,
                    postpone_days = ?18,
                    ice_broken = ?19,
                    ice_broken_at = ?20,
                    micro_step_0 = ?21,
                    prep_draft_md = ?22,
                    waiting_reason = ?23,
                    reminder_message = ?24,
                    reward_points = ?25,
                    estimated_minutes = ?26,
                    failed_at = ?27,
                    completion_outcome = ?28,
                    updated_at = ?29
                 WHERE id = ?30",
                params![
                    task.parent_task_id,
                    task.root_task_id,
                    task.depth,
                    task.list_id,
                    task.title,
                    task.notes_md,
                    task.priority.as_i64(),
                    task.quadrant_override.map(Quadrant::as_i64),
                    i64::from(task.is_all_day),
                    task.start_date,
                    task.end_date,
                    task.start_at,
                    task.end_at,
                    task.timezone,
                    task.recurrence_rule_json,
                    task.sort_order,
                    task.resistance_level.as_str(),
                    task.postpone_days,
                    i64::from(task.ice_broken),
                    task.ice_broken_at,
                    task.micro_step_0,
                    task.prep_draft_md,
                    task.waiting_reason,
                    task.reminder_message,
                    task.reward_points,
                    task.estimated_minutes,
                    task.failed_at,
                    task.completion_outcome,
                    now,
                    id,
                ],
            )?;

            FaroDb::record_sync_op(
                tx,
                device_id,
                hlc,
                "task",
                id,
                &Value::Object(patch).to_string(),
            )?;

            if reparented {
                let subtree_root = task.root_task_id.as_deref().unwrap_or(&task.id);
                recompute_descendant_tree(tx, device_id, hlc, &task.id, subtree_root, task.depth, now)?;
            }
        }

        if let Some(normalized) = normalized_tags {
            let hlc = hlc.expect("hlc allocated when tags are updated");
            task.tags = sync_task_tags(tx, device_id, hlc, id, &normalized, now)?;
        } else {
            task.tags = load_tags_for_task(tx, id)?;
        }

        if let Some(new_reminders) = input.reminders {
            let hlc = hlc.expect("hlc allocated when reminders are updated");
            soft_delete_active_reminders(tx, device_id, hlc, id, now)?;
            let default_all_day_time = if task.is_all_day
                && new_reminders.iter().any(|r| r.fixed_time.is_none())
            {
                SettingsRepo::load_preferences_with_conn(tx)?.default_all_day_reminder_time
            } else {
                String::new()
            };
            task.reminders = insert_reminders(
                tx,
                device_id,
                hlc,
                id,
                &new_reminders,
                task.is_all_day,
                &default_all_day_time,
                now,
            )?;
        } else {
            if task.is_all_day && !old_is_all_day {
                let hlc = hlc.expect("hlc allocated when is_all_day changes");
                let default_all_day_time =
                    SettingsRepo::load_preferences_with_conn(tx)?.default_all_day_reminder_time;
                backfill_all_day_reminder_defaults(
                    tx,
                    device_id,
                    hlc,
                    id,
                    &default_all_day_time,
                    now,
                )?;
            }
            task.reminders = load_reminders_for_task(tx, id)?;
        }

        Ok(task)
    }

    pub fn get(db: &FaroDb, id: &str) -> Result<Task> {
        let conn = db.conn();
        Self::get_with_conn(&conn, id)
    }

    pub(crate) fn get_with_conn(conn: &Connection, id: &str) -> Result<Task> {
        let mut task = fetch_task_row(conn, id)?;
        task.tags = load_tags_for_task(conn, id)?;
        task.reminders = load_reminders_for_task(conn, id)?;
        Ok(task)
    }

    pub fn list(db: &FaroDb, filter: TaskFilter) -> Result<Vec<Task>> {
        let conn = db.conn();
        Self::list_with_conn(&conn, filter)
    }

    pub(crate) fn list_with_conn(conn: &Connection, filter: TaskFilter) -> Result<Vec<Task>> {
        let mut clauses: Vec<String> = Vec::new();
        let mut binds: Vec<SqlValue> = Vec::new();
        let mut date_cutoff: Option<NaiveDate> = None;
        let mut projection_window: Option<(NaiveDate, NaiveDate)> = None;

        match &filter.view {
            Some(TaskView::Inbox) => {
                clauses.push("t.deleted_at IS NULL".into());
                clauses.push("t.status = 'todo'".into());
                clauses.push("t.list_id IS NULL".into());
            }
            Some(TaskView::Today { date }) => {
                let target = parse_date_strict("today date", date)?;
                date_cutoff = Some(target);
                projection_window = Some((target, target));
                clauses.push("t.deleted_at IS NULL".into());
                clauses.push("t.status = 'todo'".into());
                let idx = binds.len() + 1;
                binds.push(SqlValue::Text(date.clone()));
                clauses.push(format!(
                    "(
                        (t.start_date IS NOT NULL AND t.start_date <= ?{idx})
                        OR (t.end_date IS NOT NULL AND t.end_date <= ?{idx})
                        OR (t.start_date IS NULL AND t.end_date IS NULL AND t.start_at IS NOT NULL)
                    )"
                ));
            }
            Some(TaskView::Next7Days { from_date }) => {
                let start = parse_date_strict("from_date", from_date)?;
                let end = start + Duration::days(6);
                let end_str = end.format("%Y-%m-%d").to_string();
                date_cutoff = Some(end);
                projection_window = Some((start, end));
                clauses.push("t.deleted_at IS NULL".into());
                clauses.push("t.status = 'todo'".into());
                let idx = binds.len() + 1;
                binds.push(SqlValue::Text(end_str));
                clauses.push(format!(
                    "(
                        (t.start_date IS NOT NULL AND t.start_date <= ?{idx})
                        OR (t.end_date IS NOT NULL AND t.end_date <= ?{idx})
                        OR (t.start_date IS NULL AND t.end_date IS NULL AND t.start_at IS NOT NULL)
                    )"
                ));
            }
            Some(TaskView::Completed) => {
                clauses.push("t.deleted_at IS NULL".into());
                clauses.push("t.status = 'done'".into());
            }
            Some(TaskView::Trash) => {
                clauses.push("t.deleted_at IS NOT NULL".into());
            }
            None => {
                if !filter.include_deleted {
                    clauses.push("t.deleted_at IS NULL".into());
                }
                if !filter.include_done {
                    if filter.include_deleted {
                        clauses.push("t.status != 'done'".into());
                    } else {
                        clauses.push("t.status = 'todo'".into());
                    }
                }
            }
        }

        if let Some(list_id) = filter.list_id {
            let idx = binds.len() + 1;
            binds.push(SqlValue::Text(list_id));
            clauses.push(format!("t.list_id = ?{idx}"));
        }

        if let Some(priority) = filter.priority {
            let idx = binds.len() + 1;
            binds.push(SqlValue::Integer(priority.as_i64()));
            clauses.push(format!("t.priority = ?{idx}"));
        }

        if let Some(parent_opt) = filter.parent_task_id {
            match parent_opt {
                Some(parent_id) => {
                    let idx = binds.len() + 1;
                    binds.push(SqlValue::Text(parent_id));
                    clauses.push(format!("t.parent_task_id = ?{idx}"));
                }
                None => clauses.push("t.parent_task_id IS NULL".into()),
            }
        }

        if let Some(tag) = filter.tag {
            let normalized = normalize_single_tag(&tag)?;
            let idx = binds.len() + 1;
            binds.push(SqlValue::Text(normalized));
            clauses.push(format!(
                "EXISTS (
                    SELECT 1 FROM task_tags tt
                    JOIN tags tg ON tg.id = tt.tag_id
                    WHERE tt.task_id = t.id
                      AND tt.deleted_at IS NULL
                      AND tg.deleted_at IS NULL
                      AND tg.name = ?{idx}
                )"
            ));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        let sql = format!(
            "SELECT
                t.id, t.parent_task_id, t.root_task_id, t.depth, t.list_id, t.title, t.notes_md,
                t.priority, t.status, t.quadrant_override, t.is_all_day, t.start_date, t.end_date,
                t.start_at, t.end_at, t.timezone, t.recurrence_rule_json, t.sort_order,
                t.completed_at, t.created_at, t.updated_at, t.deleted_at,
                t.resistance_level, t.postpone_days, t.ice_broken, t.ice_broken_at,
                t.micro_step_0, t.prep_draft_md, t.waiting_reason, t.reminder_message, t.reward_points, t.estimated_minutes, t.failed_at, t.completion_outcome
             FROM tasks t
             {where_sql}
             ORDER BY
                t.sort_order ASC,
                COALESCE(t.start_date, '9999-12-31') ASC,
                COALESCE(t.start_at, 9223372036854775807) ASC,
                t.created_at ASC,
                t.id ASC"
        );

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params_from_iter(binds.iter()), map_task_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut tasks = Vec::with_capacity(rows.len());
        let holiday_cal = projection_window.map(|_| crate::recurrence::HolidayCalendar::bundled());
        for row in rows {
            let task = row?;
            if let Some(cutoff) = date_cutoff {
                if task.start_date.is_none() && task.end_date.is_none() {
                    if let Some(start_at) = task.start_at {
                        let local = timestamp_to_local_date(
                            start_at,
                            task.timezone.as_deref(),
                            filter.timezone.as_deref(),
                        );
                        if local > cutoff {
                            continue;
                        }
                    }
                }
            }
            if let (Some((win_from, win_to)), Some(ref cal), Some(rule_json)) = (
                projection_window,
                &holiday_cal,
                task.recurrence_rule_json.as_deref(),
            ) {
                let rule = crate::recurrence::RecurrenceRule::from_json(rule_json)?;
                if !matches!(rule, crate::recurrence::RecurrenceRule::AfterCompletion { .. }) {
                    let occs = crate::recurrence::RecurrenceEngine::project_occurrences_with_conn(
                        conn, &task, win_from, win_to, cal,
                    )?;
                    if !occs
                        .iter()
                        .any(|o| o.status == crate::recurrence::OccurrenceStatus::Todo)
                    {
                        continue;
                    }
                }
            }
            tasks.push(task);
        }

        if tasks.is_empty() {
            return Ok(tasks);
        }

        let ids: Vec<String> = tasks.iter().map(|t| t.id.clone()).collect();
        let mut tags_map = load_tags_batch(conn, &ids)?;
        let mut reminders_map = load_reminders_batch(conn, &ids)?;
        for task in &mut tasks {
            if let Some(tags) = tags_map.remove(&task.id) {
                task.tags = tags;
            }
            if let Some(reminders) = reminders_map.remove(&task.id) {
                task.reminders = reminders;
            }
        }

        Ok(tasks)
    }

    pub fn complete(db: &FaroDb, id: &str) -> Result<Task> {
        db.with_immediate_tx(|tx| Self::complete_in_tx(tx, db.device_id(), || db.next_hlc(), id))
    }

    pub(crate) fn complete_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: impl FnOnce() -> i64,
        id: &str,
    ) -> Result<Task> {
        let now = Utc::now().timestamp_millis();

        let mut task = fetch_task_row(tx, id)?;
        if task.deleted_at.is_some() {
            return Err(FaroError::Validation(format!(
                "cannot complete deleted task {id}"
            )));
        }
        if task.status != TaskStatus::Done {
            let hlc = alloc_hlc();
            task.status = TaskStatus::Done;
            task.completed_at = Some(now);
            task.failed_at = None;
            task.completion_outcome = Some("on_time".to_string());
            task.updated_at = now;
            tx.execute(
                "UPDATE tasks SET status = 'done', completed_at = ?1, failed_at = NULL, completion_outcome = 'on_time', updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            let patch = json!({
                "status": TaskStatus::Done.as_str(),
                "completed_at": now,
                "failed_at": serde_json::Value::Null,
                "completion_outcome": "on_time",
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, device_id, hlc, "task", id, &patch)?;
        }

        task.tags = load_tags_for_task(tx, id)?;
        task.reminders = load_reminders_for_task(tx, id)?;
        Ok(task)
    }

    pub fn uncomplete(db: &FaroDb, id: &str) -> Result<Task> {
        db.with_immediate_tx(|tx| Self::uncomplete_in_tx(tx, db.device_id(), || db.next_hlc(), id))
    }

    pub(crate) fn uncomplete_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: impl FnOnce() -> i64,
        id: &str,
    ) -> Result<Task> {
        let now = Utc::now().timestamp_millis();

        let mut task = fetch_task_row(tx, id)?;
        if task.deleted_at.is_some() {
            return Err(FaroError::NotFound(format!("task {id}")));
        }
        if task.status != TaskStatus::Todo {
            let hlc = alloc_hlc();
            task.status = TaskStatus::Todo;
            task.completed_at = None;
            task.failed_at = None;
            task.completion_outcome = None;
            task.updated_at = now;
            tx.execute(
                "UPDATE tasks SET status = 'todo', completed_at = NULL, failed_at = NULL, completion_outcome = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            let patch = json!({
                "status": TaskStatus::Todo.as_str(),
                "completed_at": serde_json::Value::Null,
                "failed_at": serde_json::Value::Null,
                "completion_outcome": serde_json::Value::Null,
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, device_id, hlc, "task", id, &patch)?;
        }

        task.tags = load_tags_for_task(tx, id)?;
        task.reminders = load_reminders_for_task(tx, id)?;
        Ok(task)
    }

    pub fn soft_delete(db: &FaroDb, id: &str) -> Result<()> {
        db.with_immediate_tx(|tx| {
            Self::soft_delete_in_tx(tx, db.device_id(), || db.next_hlc(), id)?;
            Ok(())
        })
    }

    pub(crate) fn soft_delete_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: impl FnOnce() -> i64,
        id: &str,
    ) -> Result<Vec<String>> {
        let now = Utc::now().timestamp_millis();

        let deleted_at: Option<Option<i64>> = tx
            .query_row(
                "SELECT deleted_at FROM tasks WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?;

        match deleted_at {
            None => return Err(FaroError::NotFound(format!("task {id}"))),
            Some(Some(_)) => return Ok(Vec::new()),
            Some(None) => {}
        }

        let hlc = alloc_hlc();
        let mut stmt = tx.prepare(
            "WITH RECURSIVE subtree(id) AS (
                SELECT id FROM tasks WHERE id = ?1 AND deleted_at IS NULL
                UNION ALL
                SELECT t.id FROM tasks t
                JOIN subtree s ON t.parent_task_id = s.id
                WHERE t.deleted_at IS NULL
            )
            SELECT id FROM subtree",
        )?;
        let ids = stmt
            .query_map([id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);

        for task_id in &ids {
            tx.execute(
                "UPDATE tasks SET status = 'deleted', deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
                params![hlc, now, task_id],
            )?;
            let patch = json!({
                "status": TaskStatus::Deleted.as_str(),
                "deleted_at": hlc,
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, device_id, hlc, "task", task_id, &patch)?;

            soft_delete_active_reminders(tx, device_id, hlc, task_id, now)?;
        }

        Ok(ids)
    }

    pub fn restore(db: &FaroDb, id: &str) -> Result<()> {
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            let row: Option<(Option<String>, Option<i64>)> = tx
                .query_row(
                    "SELECT parent_task_id, deleted_at FROM tasks WHERE id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;

            let (parent_task_id, parent_deleted_at) = match row {
                None => return Err(FaroError::NotFound(format!("task {id}"))),
                Some((_, None)) => return Ok(()),
                Some((pid, Some(ts))) => (pid, ts),
            };

            if let Some(pid) = parent_task_id.as_deref() {
                let parent_del: Option<Option<i64>> = tx
                    .query_row(
                        "SELECT deleted_at FROM tasks WHERE id = ?1",
                        [pid],
                        |row| row.get(0),
                    )
                    .optional()?;
                if matches!(parent_del, Some(Some(_))) {
                    return Err(FaroError::Validation(format!(
                        "cannot restore subtask {id} while parent task {pid} is deleted"
                    )));
                }
            }

            let hlc = db.next_hlc();

            let mut stmt = tx.prepare(
                "WITH RECURSIVE subtree(id, completed_at, list_id) AS (
                    SELECT id, completed_at, list_id FROM tasks WHERE id = ?1 AND deleted_at = ?2
                    UNION ALL
                    SELECT t.id, t.completed_at, t.list_id FROM tasks t
                    JOIN subtree s ON t.parent_task_id = s.id
                    WHERE t.deleted_at = ?2
                )
                SELECT id, completed_at, list_id FROM subtree",
            )?;
            let to_restore = stmt
                .query_map(params![id, parent_deleted_at], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);

            for (task_id, completed_at, list_id) in &to_restore {
                let restored_status = if completed_at.is_some() {
                    TaskStatus::Done
                } else {
                    TaskStatus::Todo
                };
                let detach_list = match list_id.as_deref() {
                    Some(lid) => {
                        let list_del: Option<Option<i64>> = tx
                            .query_row(
                                "SELECT deleted_at FROM lists WHERE id = ?1",
                                [lid],
                                |row| row.get(0),
                            )
                            .optional()?;
                        !matches!(list_del, Some(None))
                    }
                    None => false,
                };
                if detach_list {
                    tx.execute(
                        "UPDATE tasks SET status = ?1, list_id = NULL, deleted_at = NULL, updated_at = ?2 WHERE id = ?3",
                        params![restored_status.as_str(), now, task_id],
                    )?;
                    let patch = json!({
                        "status": restored_status.as_str(),
                        "list_id": Value::Null,
                        "deleted_at": Value::Null,
                        "updated_at": now,
                    })
                    .to_string();
                    FaroDb::record_sync_op(tx, db.device_id(), hlc, "task", task_id, &patch)?;
                } else {
                    tx.execute(
                        "UPDATE tasks SET status = ?1, deleted_at = NULL, updated_at = ?2 WHERE id = ?3",
                        params![restored_status.as_str(), now, task_id],
                    )?;
                    let patch = json!({
                        "status": restored_status.as_str(),
                        "deleted_at": Value::Null,
                        "updated_at": now,
                    })
                    .to_string();
                    FaroDb::record_sync_op(tx, db.device_id(), hlc, "task", task_id, &patch)?;
                }

                restore_matching_reminders(tx, db.device_id(), hlc, task_id, parent_deleted_at, now)?;
            }

            Ok(())
        })
    }

    pub fn list_tags(db: &FaroDb) -> Result<Vec<TagWithCount>> {
        let conn = db.conn();
        Self::list_tags_with_conn(&conn)
    }

    pub fn attach_prep(
        db: &FaroDb,
        task_id: &str,
        micro_step_0: Option<String>,
        prep_draft_md: Option<String>,
        resistance_level: Option<ResistanceLevel>,
    ) -> Result<Task> {
        let mut patch = UpdateTaskInput::default();
        if let Some(step) = micro_step_0 {
            let trimmed = step.trim();
            patch.micro_step_0 = Some(if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            });
        }
        if let Some(draft) = prep_draft_md {
            patch.prep_draft_md = Some(if draft.trim().is_empty() {
                None
            } else {
                Some(draft)
            });
        }
        if let Some(level) = resistance_level {
            patch.resistance_level = Some(level);
        }
        Self::update(db, task_id, patch)
    }

    pub fn diagnose(
        db: &FaroDb,
        task_id: &str,
        action: DiagnoseAction,
        detail: Option<String>,
    ) -> Result<Task> {
        let device_id = db.device_id().to_string();
        db.with_immediate_tx(|tx| {
            let existing = Self::get_with_conn(tx, task_id)?;
            if existing.deleted_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot diagnose deleted task {task_id}"
                )));
            }
            let cleaned_detail = detail
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let mut patch = UpdateTaskInput::default();
            let mut subtask_to_create: Option<CreateTaskInput> = None;

            match action {
                DiagnoseAction::SplitSmaller => {
                    let step = cleaned_detail.clone().unwrap_or_else(|| {
                        format!("先完成「{}」最小的第 1 步（5分钟）", existing.title)
                    });
                    patch.micro_step_0 = Some(Some(step.clone()));

                    let active_subtasks: i64 = tx.query_row(
                        "SELECT COUNT(*) FROM tasks WHERE parent_task_id = ?1 AND deleted_at IS NULL",
                        [task_id],
                        |r| r.get(0),
                    )?;
                    if cleaned_detail.is_some() || active_subtasks == 0 {
                        subtask_to_create = Some(CreateTaskInput {
                            title: step,
                            parent_task_id: Some(existing.id.clone()),
                            list_id: existing.list_id.clone(),
                            start_date: existing.start_date.clone(),
                            timezone: existing.timezone.clone(),
                            resistance_level: ResistanceLevel::L1,
                            ..Default::default()
                        });
                    }
                }
                DiagnoseAction::MoveWaiting => {
                    let reason = cleaned_detail.unwrap_or_else(|| "等待外部条件".into());
                    patch.waiting_reason = Some(Some(reason));
                    patch.start_date = Some(None);
                    patch.end_date = Some(None);
                    patch.start_at = Some(None);
                    patch.end_at = Some(None);
                    patch.is_all_day = Some(false);
                    patch.postpone_days = Some(0);
                    let mut tags = existing.tags.clone();
                    if !tags.iter().any(|t| t == "等待") {
                        tags.push("等待".into());
                    }
                    patch.tags = Some(tags);
                }
                DiagnoseAction::SwapTwoMin => {
                    let step = cleaned_detail
                        .unwrap_or_else(|| "打开文档并写下标题或列出 3 个要点（2分钟）".into());
                    patch.micro_step_0 = Some(Some(step));
                    patch.resistance_level = Some(ResistanceLevel::L2);
                }
                DiagnoseAction::SendToCold => {
                    let reason = match cleaned_detail {
                        Some(d) if d == "冷宫" => "冷宫".to_string(),
                        Some(d) => format!("冷宫：{d}"),
                        None => "冷宫".to_string(),
                    };
                    patch.waiting_reason = Some(Some(reason));
                    patch.start_date = Some(None);
                    patch.end_date = Some(None);
                    patch.start_at = Some(None);
                    patch.end_at = Some(None);
                    patch.is_all_day = Some(false);
                    patch.postpone_days = Some(0);
                    let mut tags = existing.tags.clone();
                    if !tags.iter().any(|t| t == "冷宫") {
                        tags.push("冷宫".into());
                    }
                    patch.tags = Some(tags);
                }
            }

            let updated = Self::update_in_tx(tx, &device_id, || db.next_hlc(), task_id, patch)?;
            if let Some(sub_input) = subtask_to_create {
                Self::create_in_tx(tx, &device_id, || db.next_hlc(), sub_input)?;
            }
            if action == DiagnoseAction::SendToCold {
                let _ = crate::economy::release_loot_bag_if_eligible_in_tx(
                    tx,
                    &device_id,
                    || db.next_hlc(),
                    Some(task_id),
                    None,
                )?;
            }
            Ok(updated)
        })
    }

    pub(crate) fn list_tags_with_conn(conn: &Connection) -> Result<Vec<TagWithCount>> {
        let mut stmt = conn.prepare(
            "SELECT tg.name, tg.color, COUNT(DISTINCT t.id) AS task_count
             FROM tags tg
             JOIN task_tags tt ON tt.tag_id = tg.id AND tt.deleted_at IS NULL
             JOIN tasks t ON t.id = tt.task_id AND t.deleted_at IS NULL AND t.status = 'todo'
             WHERE tg.deleted_at IS NULL
             GROUP BY tg.id, tg.name, tg.color
             HAVING COUNT(DISTINCT t.id) > 0
             ORDER BY task_count DESC, LOWER(tg.name) ASC, tg.name ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(TagWithCount {
                    name: row.get(0)?,
                    color: row.get(1)?,
                    task_count: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

struct ParentInfo {
    id: String,
    parent_task_id: Option<String>,
    root_task_id: Option<String>,
    depth: i64,
}

fn fetch_active_parent_info(tx: &Transaction<'_>, parent_id: &str) -> Result<ParentInfo> {
    let row: Option<(String, Option<String>, Option<String>, i64, Option<i64>)> = tx
        .query_row(
            "SELECT id, parent_task_id, root_task_id, depth, deleted_at FROM tasks WHERE id = ?1",
            [parent_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()?;

    match row {
        None => Err(FaroError::NotFound(format!("parent task {parent_id}"))),
        Some((_, _, _, _, Some(_))) => Err(FaroError::Validation(format!(
            "parent task {parent_id} is deleted"
        ))),
        Some((id, parent_task_id, root_task_id, depth, None)) => Ok(ParentInfo {
            id,
            parent_task_id,
            root_task_id,
            depth,
        }),
    }
}

fn ensure_no_cycle_and_fetch_parent(
    tx: &Transaction<'_>,
    task_id: &str,
    new_parent_id: &str,
) -> Result<ParentInfo> {
    if new_parent_id == task_id {
        return Err(FaroError::Validation(
            "task cannot be its own parent".into(),
        ));
    }

    let new_parent = fetch_active_parent_info(tx, new_parent_id)?;
    let mut visited = HashSet::new();
    visited.insert(task_id.to_string());
    let mut cursor = new_parent.parent_task_id.clone();

    while let Some(ancestor_id) = cursor {
        if ancestor_id == task_id {
            return Err(FaroError::Validation(format!(
                "circular parent_task_id detected for task {task_id}"
            )));
        }
        if !visited.insert(ancestor_id.clone()) {
            return Err(FaroError::Validation(
                "existing parent hierarchy contains a cycle".into(),
            ));
        }
        let next: Option<Option<String>> = tx
            .query_row(
                "SELECT parent_task_id FROM tasks WHERE id = ?1",
                [ancestor_id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        cursor = next.flatten();
    }

    Ok(new_parent)
}

fn recompute_descendant_tree(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    moved_id: &str,
    new_root_id: &str,
    moved_depth: i64,
    now: i64,
) -> Result<()> {
    let mut queue = VecDeque::new();
    queue.push_back((moved_id.to_string(), moved_depth));

    while let Some((parent_id, parent_depth)) = queue.pop_front() {
        let child_depth = parent_depth + 1;
        let mut stmt = tx.prepare(
            "SELECT id, root_task_id, depth FROM tasks WHERE parent_task_id = ?1",
        )?;
        let children = stmt
            .query_map([parent_id.as_str()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);

        for (child_id, old_root, old_depth) in children {
            if old_root.as_deref() != Some(new_root_id) || old_depth != child_depth {
                tx.execute(
                    "UPDATE tasks SET root_task_id = ?1, depth = ?2, updated_at = ?3 WHERE id = ?4",
                    params![new_root_id, child_depth, now, child_id],
                )?;
                let patch = json!({
                    "root_task_id": new_root_id,
                    "depth": child_depth,
                    "updated_at": now,
                })
                .to_string();
                FaroDb::record_sync_op(tx, device_id, hlc, "task", &child_id, &patch)?;
            }
            queue.push_back((child_id, child_depth));
        }
    }

    Ok(())
}

fn ensure_active_list(tx: &Transaction<'_>, list_id: &str) -> Result<()> {
    let deleted_at: Option<Option<i64>> = tx
        .query_row(
            "SELECT deleted_at FROM lists WHERE id = ?1",
            [list_id],
            |row| row.get(0),
        )
        .optional()?;
    match deleted_at {
        Some(None) => Ok(()),
        Some(Some(_)) => Err(FaroError::Validation(format!("list {list_id} is deleted"))),
        None => Err(FaroError::NotFound(format!("list {list_id}"))),
    }
}

fn fetch_task_row(conn: &Connection, id: &str) -> Result<Task> {
    let row = conn
        .query_row(
            "SELECT
                id, parent_task_id, root_task_id, depth, list_id, title, notes_md,
                priority, status, quadrant_override, is_all_day, start_date, end_date,
                start_at, end_at, timezone, recurrence_rule_json, sort_order,
                completed_at, created_at, updated_at, deleted_at,
                resistance_level, postpone_days, ice_broken, ice_broken_at,
                micro_step_0, prep_draft_md, waiting_reason, reminder_message, reward_points, estimated_minutes, failed_at, completion_outcome
             FROM tasks
             WHERE id = ?1",
            [id],
            map_task_row,
        )
        .optional()?;
    match row {
        Some(res) => res,
        None => Err(FaroError::NotFound(format!("task {id}"))),
    }
}

fn map_task_row(row: &Row<'_>) -> rusqlite::Result<Result<Task>> {
    let priority_raw: i64 = row.get(7)?;
    let status_raw: String = row.get(8)?;
    let quadrant_raw: Option<i64> = row.get(9)?;
    let resistance_raw: String = row.get(22)?;
    let task_res = (|| -> Result<Task> {
        Ok(Task {
            id: row.get(0)?,
            parent_task_id: row.get(1)?,
            root_task_id: row.get(2)?,
            depth: row.get(3)?,
            list_id: row.get(4)?,
            title: row.get(5)?,
            notes_md: row.get(6)?,
            priority: Priority::from_i64(priority_raw)?,
            status: TaskStatus::parse(&status_raw)?,
            quadrant_override: quadrant_raw.map(Quadrant::from_i64).transpose()?,
            is_all_day: row.get::<_, i64>(10)? != 0,
            start_date: row.get(11)?,
            end_date: row.get(12)?,
            start_at: row.get(13)?,
            end_at: row.get(14)?,
            timezone: row.get(15)?,
            recurrence_rule_json: row.get(16)?,
            sort_order: row.get(17)?,
            completed_at: row.get(18)?,
            created_at: row.get(19)?,
            updated_at: row.get(20)?,
            deleted_at: row.get(21)?,
            resistance_level: ResistanceLevel::parse(&resistance_raw)?,
            postpone_days: row.get(23)?,
            ice_broken: row.get::<_, i64>(24)? != 0,
            ice_broken_at: row.get(25)?,
            micro_step_0: row.get(26)?,
            prep_draft_md: row.get(27)?,
            waiting_reason: row.get(28)?,
            reminder_message: row.get(29)?,
            reward_points: row.get(30)?,
            estimated_minutes: row.get(31)?,
            failed_at: row.get(32)?,
            completion_outcome: row.get(33)?,
            tags: Vec::new(),
            reminders: Vec::new(),
        })
    })();
    Ok(task_res)
}

fn effective_schedule_date(task: &Task) -> Option<NaiveDate> {
    if let Some(sd) = task.start_date.as_deref() {
        if let Ok(d) = NaiveDate::parse_from_str(sd, "%Y-%m-%d") {
            return Some(d);
        }
    }
    task.start_at
        .map(|ms| timestamp_to_local_date(ms, task.timezone.as_deref(), None))
}

fn sync_task_tags(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    task_id: &str,
    normalized_tags: &[String],
    now: i64,
) -> Result<Vec<String>> {
    let mut desired_ids = HashSet::new();
    for name in normalized_tags {
        let existing_id: Option<String> = tx
            .query_row(
                "SELECT id FROM tags WHERE name = ?1 AND deleted_at IS NULL",
                [name.as_str()],
                |row| row.get(0),
            )
            .optional()?;

        let tag_id = match existing_id {
            Some(id) => id,
            None => {
                let id = Uuid::now_v7().to_string();
                tx.execute(
                    "INSERT INTO tags (id, name, color, created_at, updated_at, deleted_at)
                     VALUES (?1, ?2, NULL, ?3, ?3, NULL)",
                    params![id, name, now],
                )?;
                let patch = json!({
                    "id": id,
                    "name": name,
                    "color": Value::Null,
                    "created_at": now,
                    "updated_at": now,
                    "deleted_at": Value::Null,
                })
                .to_string();
                FaroDb::record_sync_op(tx, device_id, hlc, "tag", &id, &patch)?;
                id
            }
        };

        let existing_link: Option<Option<i64>> = tx
            .query_row(
                "SELECT deleted_at FROM task_tags WHERE task_id = ?1 AND tag_id = ?2",
                params![task_id, tag_id],
                |row| row.get(0),
            )
            .optional()?;

        if !matches!(existing_link, Some(None)) {
            tx.execute(
                "INSERT INTO task_tags (task_id, tag_id, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(task_id, tag_id) DO UPDATE SET updated_at = excluded.updated_at, deleted_at = NULL",
                params![task_id, tag_id, now],
            )?;
            let patch = json!({
                "task_id": task_id,
                "tag_id": tag_id,
                "updated_at": now,
                "deleted_at": Value::Null,
            })
            .to_string();
            FaroDb::record_sync_op(
                tx,
                device_id,
                hlc,
                "task_tag",
                &format!("{task_id}:{tag_id}"),
                &patch,
            )?;
        }

        desired_ids.insert(tag_id);
    }

    let mut stmt = tx.prepare(
        "SELECT tag_id FROM task_tags WHERE task_id = ?1 AND deleted_at IS NULL",
    )?;
    let current_ids = stmt
        .query_map([task_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    for tag_id in current_ids {
        if !desired_ids.contains(&tag_id) {
            tx.execute(
                "UPDATE task_tags SET deleted_at = ?1, updated_at = ?1 WHERE task_id = ?2 AND tag_id = ?3",
                params![now, task_id, tag_id],
            )?;
            let patch = json!({
                "task_id": task_id,
                "tag_id": tag_id,
                "updated_at": now,
                "deleted_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(
                tx,
                device_id,
                hlc,
                "task_tag",
                &format!("{task_id}:{tag_id}"),
                &patch,
            )?;
        }
    }

    Ok(normalized_tags.to_vec())
}

fn insert_reminders(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    task_id: &str,
    inputs: &[TaskReminderInput],
    is_all_day: bool,
    default_all_day_time: &str,
    now: i64,
) -> Result<Vec<TaskReminder>> {
    let mut created = Vec::with_capacity(inputs.len());
    for item in inputs {
        let id = Uuid::now_v7().to_string();
        let resolved_fixed_time = match &item.fixed_time {
            Some(ft) => Some(ft.clone()),
            None if is_all_day => Some(default_all_day_time.to_string()),
            None => None,
        };
        tx.execute(
            "INSERT INTO task_reminders (
                id, task_id, offset_minutes, fixed_time, mode, created_at, updated_at, deleted_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, NULL)",
            params![
                id,
                task_id,
                item.offset_minutes,
                resolved_fixed_time,
                item.mode.as_str(),
                now,
            ],
        )?;
        let patch = json!({
            "id": id,
            "task_id": task_id,
            "offset_minutes": item.offset_minutes,
            "fixed_time": resolved_fixed_time,
            "mode": item.mode.as_str(),
            "created_at": now,
            "updated_at": now,
            "deleted_at": Value::Null,
        })
        .to_string();
        FaroDb::record_sync_op(tx, device_id, hlc, "task_reminder", &id, &patch)?;

        created.push(TaskReminder {
            id,
            task_id: task_id.to_string(),
            offset_minutes: item.offset_minutes,
            fixed_time: resolved_fixed_time,
            mode: item.mode,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        });
    }
    Ok(created)
}

fn backfill_all_day_reminder_defaults(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    task_id: &str,
    default_all_day_time: &str,
    now: i64,
) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT id FROM task_reminders
         WHERE task_id = ?1 AND deleted_at IS NULL AND fixed_time IS NULL",
    )?;
    let ids = stmt
        .query_map([task_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    for reminder_id in ids {
        tx.execute(
            "UPDATE task_reminders SET fixed_time = ?1, updated_at = ?2 WHERE id = ?3",
            params![default_all_day_time, now, reminder_id],
        )?;
        let patch = json!({
            "fixed_time": default_all_day_time,
            "updated_at": now,
        })
        .to_string();
        FaroDb::record_sync_op(tx, device_id, hlc, "task_reminder", &reminder_id, &patch)?;
    }
    Ok(())
}

fn normalize_reminder_message(raw: Option<String>) -> Result<Option<String>> {
    let Some(text) = raw else {
        return Ok(None);
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_REMINDER_MESSAGE_CHARS {
        return Err(FaroError::Validation(format!(
            "reminder_message cannot exceed {MAX_REMINDER_MESSAGE_CHARS} chars"
        )));
    }
    Ok(Some(trimmed.to_string()))
}

fn soft_delete_active_reminders(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    task_id: &str,
    now: i64,
) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT id FROM task_reminders WHERE task_id = ?1 AND deleted_at IS NULL",
    )?;
    let ids = stmt
        .query_map([task_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    for reminder_id in ids {
        tx.execute(
            "UPDATE task_reminders SET deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
            params![hlc, now, reminder_id],
        )?;
        let patch = json!({ "deleted_at": hlc, "updated_at": now }).to_string();
        FaroDb::record_sync_op(tx, device_id, hlc, "task_reminder", &reminder_id, &patch)?;
    }
    Ok(())
}

fn restore_matching_reminders(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    task_id: &str,
    deleted_at: i64,
    now: i64,
) -> Result<()> {
    let mut stmt = tx.prepare(
        "SELECT id FROM task_reminders WHERE task_id = ?1 AND deleted_at = ?2",
    )?;
    let ids = stmt
        .query_map(params![task_id, deleted_at], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    for reminder_id in ids {
        tx.execute(
            "UPDATE task_reminders SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2",
            params![now, reminder_id],
        )?;
        let patch = json!({ "deleted_at": Value::Null, "updated_at": now }).to_string();
        FaroDb::record_sync_op(tx, device_id, hlc, "task_reminder", &reminder_id, &patch)?;
    }
    Ok(())
}

fn load_tags_for_task(conn: &Connection, task_id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT tg.name
         FROM task_tags tt
         JOIN tags tg ON tg.id = tt.tag_id
         WHERE tt.task_id = ?1 AND tt.deleted_at IS NULL AND tg.deleted_at IS NULL
         ORDER BY tg.name ASC",
    )?;
    let tags = stmt
        .query_map([task_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(tags)
}

fn load_tags_batch(conn: &Connection, task_ids: &[String]) -> Result<HashMap<String, Vec<String>>> {
    let placeholders = vec!["?"; task_ids.len()].join(", ");
    let sql = format!(
        "SELECT tt.task_id, tg.name
         FROM task_tags tt
         JOIN tags tg ON tg.id = tt.tag_id
         WHERE tt.task_id IN ({placeholders})
           AND tt.deleted_at IS NULL
           AND tg.deleted_at IS NULL
         ORDER BY tg.name ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    let rows = stmt.query_map(params_from_iter(task_ids.iter()), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (task_id, tag_name) = row?;
        map.entry(task_id).or_default().push(tag_name);
    }
    Ok(map)
}

fn load_reminders_for_task(conn: &Connection, task_id: &str) -> Result<Vec<TaskReminder>> {
    let mut stmt = conn.prepare(
        "SELECT id, task_id, offset_minutes, fixed_time, mode, created_at, updated_at, deleted_at
         FROM task_reminders
         WHERE task_id = ?1 AND deleted_at IS NULL
         ORDER BY created_at ASC, id ASC",
    )?;
    let rows = stmt
        .query_map([task_id], map_reminder_row)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    rows.into_iter().collect()
}

fn load_reminders_batch(
    conn: &Connection,
    task_ids: &[String],
) -> Result<HashMap<String, Vec<TaskReminder>>> {
    let placeholders = vec!["?"; task_ids.len()].join(", ");
    let sql = format!(
        "SELECT id, task_id, offset_minutes, fixed_time, mode, created_at, updated_at, deleted_at
         FROM task_reminders
         WHERE task_id IN ({placeholders}) AND deleted_at IS NULL
         ORDER BY created_at ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut map: HashMap<String, Vec<TaskReminder>> = HashMap::new();
    let rows = stmt.query_map(params_from_iter(task_ids.iter()), map_reminder_row)?;
    for row in rows {
        let reminder = row??;
        map.entry(reminder.task_id.clone())
            .or_default()
            .push(reminder);
    }
    Ok(map)
}

fn map_reminder_row(row: &Row<'_>) -> rusqlite::Result<Result<TaskReminder>> {
    let mode_raw: String = row.get(4)?;
    let res = (|| -> Result<TaskReminder> {
        Ok(TaskReminder {
            id: row.get(0)?,
            task_id: row.get(1)?,
            offset_minutes: row.get(2)?,
            fixed_time: row.get(3)?,
            mode: ReminderMode::parse(&mode_raw)?,
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
            deleted_at: row.get(7)?,
        })
    })();
    Ok(res)
}

fn normalize_single_tag(raw: &str) -> Result<String> {
    let cleaned = raw.trim().trim_start_matches('#').trim();
    if cleaned.is_empty() {
        return Err(FaroError::Validation("tag name cannot be empty".into()));
    }
    Ok(cleaned.to_string())
}

fn normalize_tags(tags: &[String]) -> Result<Vec<String>> {
    let mut set = HashSet::new();
    let mut out = Vec::new();
    for raw in tags {
        let cleaned = normalize_single_tag(raw)?;
        if set.insert(cleaned.clone()) {
            out.push(cleaned);
        }
    }
    out.sort();
    Ok(out)
}

fn parse_date_strict(field: &str, value: &str) -> Result<NaiveDate> {
    if value.len() != 10 {
        return Err(FaroError::Validation(format!(
            "invalid {field} '{value}': expected YYYY-MM-DD"
        )));
    }
    NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| {
        FaroError::Validation(format!("invalid {field} '{value}': expected YYYY-MM-DD"))
    })
}

fn validate_date_opt(field: &str, value: Option<&str>) -> Result<()> {
    if let Some(date) = value {
        parse_date_strict(field, date)?;
    }
    Ok(())
}

fn validate_date_range(start: Option<&str>, end: Option<&str>) -> Result<()> {
    if let (Some(s), Some(e)) = (start, end) {
        if e < s {
            return Err(FaroError::Validation(format!(
                "end_date '{e}' cannot be before start_date '{s}'"
            )));
        }
    }
    Ok(())
}

fn validate_time_range(start_at: Option<i64>, end_at: Option<i64>) -> Result<()> {
    if let (Some(s), Some(e)) = (start_at, end_at) {
        if e < s {
            return Err(FaroError::Validation(format!(
                "end_at ({e}) cannot be before start_at ({s})"
            )));
        }
    }
    Ok(())
}

fn validate_timezone_opt(tz: Option<&str>) -> Result<()> {
    if let Some(name) = tz {
        name.parse::<Tz>()
            .map_err(|_| FaroError::Validation(format!("invalid timezone '{name}'")))?;
    }
    Ok(())
}

fn validate_hhmm_opt(raw: Option<&str>) -> Result<()> {
    let Some(time) = raw else {
        return Ok(());
    };
    let bytes = time.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return Err(FaroError::Validation(format!(
            "invalid reminder fixed_time '{time}': expected HH:MM"
        )));
    }
    let hour: u32 = time[0..2].parse().map_err(|_| {
        FaroError::Validation(format!(
            "invalid reminder fixed_time '{time}': expected HH:MM"
        ))
    })?;
    let minute: u32 = time[3..5].parse().map_err(|_| {
        FaroError::Validation(format!(
            "invalid reminder fixed_time '{time}': expected HH:MM"
        ))
    })?;
    if hour > 23 || minute > 59 {
        return Err(FaroError::Validation(format!(
            "invalid reminder fixed_time '{time}': expected 00:00..=23:59"
        )));
    }
    Ok(())
}

fn timestamp_to_local_date(
    timestamp_ms: i64,
    task_tz: Option<&str>,
    filter_tz: Option<&str>,
) -> NaiveDate {
    let dt_utc = Utc
        .timestamp_millis_opt(timestamp_ms)
        .single()
        .unwrap_or_else(Utc::now);
    let tz = task_tz
        .and_then(|s| s.parse::<Tz>().ok())
        .or_else(|| filter_tz.and_then(|s| s.parse::<Tz>().ok()))
        .unwrap_or(chrono_tz::UTC);
    dt_utc.with_timezone(&tz).date_naive()
}

#[cfg(test)]
mod tests {
    use crate::{
        CreateTaskInput, FaroDb, FaroError, Priority, Quadrant, ReminderMode, TaskFilter,
        TaskReminderInput, TaskRepo, TaskStatus, UpdateTaskInput, DEFAULT_ALL_DAY_REMINDER_TIME,
    };

    #[test]
    fn nested_subtask_has_independent_schedule_and_blocks_circular_reparent() {
        let db = FaroDb::open_in_memory().unwrap();
        let parent = TaskRepo::create(&db, CreateTaskInput::title("Launch v1")).unwrap();
        let child = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Write docs".into(),
                parent_task_id: Some(parent.id.clone()),
                start_date: Some("2026-12-26".into()),
                priority: Priority::High,
                reminders: vec![
                    TaskReminderInput {
                        offset_minutes: Some(-60),
                        fixed_time: None,
                        mode: ReminderMode::Soft,
                    },
                    TaskReminderInput {
                        offset_minutes: Some(0),
                        fixed_time: None,
                        mode: ReminderMode::Strong,
                    },
                ],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(child.depth, 1);
        assert_eq!(child.root_task_id.as_deref(), Some(parent.id.as_str()));
        assert_eq!(child.reminders.len(), 2);

        // Review Focus #1: circular re-parenting A -> B -> A must fail
        let err = TaskRepo::update(
            &db,
            &parent.id,
            UpdateTaskInput {
                parent_task_id: Some(Some(child.id.clone())),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, FaroError::Validation(_)));

        // Review Focus #1: deleting parent cascades soft-delete to child so no orphan remains in Today
        TaskRepo::soft_delete(&db, &parent.id).unwrap();
        assert!(TaskRepo::list(&db, TaskFilter::today("2026-12-26"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn reparenting_recomputes_root_and_depth_and_blocks_multi_hop_cycles() {
        let db = FaroDb::open_in_memory().unwrap();
        let a = TaskRepo::create(&db, CreateTaskInput::title("A")).unwrap();
        let b = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "B".into(),
                parent_task_id: Some(a.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let c = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "C".into(),
                parent_task_id: Some(b.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(c.depth, 2);
        assert_eq!(c.root_task_id.as_deref(), Some(a.id.as_str()));

        // Self-cycle A -> A
        let err_self = TaskRepo::update(
            &db,
            &a.id,
            UpdateTaskInput {
                parent_task_id: Some(Some(a.id.clone())),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err_self, FaroError::Validation(_)));

        // Multi-hop cycle A -> B -> C -> A
        let err_cycle = TaskRepo::update(
            &db,
            &a.id,
            UpdateTaskInput {
                parent_task_id: Some(Some(c.id.clone())),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err_cycle, FaroError::Validation(_)));

        // Move subtree B (with child C) to a new root X
        let x = TaskRepo::create(&db, CreateTaskInput::title("X")).unwrap();
        let b_moved = TaskRepo::update(
            &db,
            &b.id,
            UpdateTaskInput {
                parent_task_id: Some(Some(x.id.clone())),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(b_moved.depth, 1);
        assert_eq!(b_moved.root_task_id.as_deref(), Some(x.id.as_str()));

        let c_moved = TaskRepo::get(&db, &c.id).unwrap();
        assert_eq!(c_moved.depth, 2);
        assert_eq!(c_moved.root_task_id.as_deref(), Some(x.id.as_str()));

        // Promote B to root
        let b_root = TaskRepo::update(
            &db,
            &b.id,
            UpdateTaskInput {
                parent_task_id: Some(None),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(b_root.depth, 0);
        assert!(b_root.root_task_id.is_none());

        let c_under_b = TaskRepo::get(&db, &c.id).unwrap();
        assert_eq!(c_under_b.depth, 1);
        assert_eq!(c_under_b.root_task_id.as_deref(), Some(b.id.as_str()));
    }

    #[test]
    fn soft_delete_and_restore_cascade_only_matching_descendants_and_preserve_done_status() {
        let db = FaroDb::open_in_memory().unwrap();
        let parent = TaskRepo::create(&db, CreateTaskInput::title("Parent")).unwrap();
        let pre_deleted_child = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Pre-deleted child".into(),
                parent_task_id: Some(parent.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let done_child = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Done child".into(),
                parent_task_id: Some(parent.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let active_child = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Active child".into(),
                parent_task_id: Some(parent.id.clone()),
                start_date: Some("2026-12-26".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: Some("10:00".into()),
                    mode: ReminderMode::Strong,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        TaskRepo::complete(&db, &done_child.id).unwrap();
        TaskRepo::soft_delete(&db, &pre_deleted_child.id).unwrap();
        let replaced_reminder_id = active_child.reminders[0].id.clone();
        TaskRepo::update(
            &db,
            &active_child.id,
            UpdateTaskInput {
                reminders: Some(vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: Some("11:30".into()),
                    mode: ReminderMode::Strong,
                }]),
                ..Default::default()
            },
        )
        .unwrap();
        // No sleep: monotonic HLC deleted_at stamps distinguish same-millisecond deletes
        TaskRepo::soft_delete(&db, &parent.id).unwrap();

        let p_del = TaskRepo::get(&db, &parent.id).unwrap();
        let pre_del_ts = TaskRepo::get(&db, &pre_deleted_child.id)
            .unwrap()
            .deleted_at
            .unwrap();
        let parent_del_ts = p_del.deleted_at.unwrap();
        assert!(parent_del_ts > pre_del_ts);
        let replaced_del_ts: i64 = db
            .conn()
            .query_row(
                "SELECT deleted_at FROM task_reminders WHERE id = ?1",
                [replaced_reminder_id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert!(parent_del_ts > replaced_del_ts);
        assert_eq!(p_del.status, TaskStatus::Deleted);
        assert_eq!(
            TaskRepo::get(&db, &active_child.id).unwrap().status,
            TaskStatus::Deleted
        );
        assert_eq!(
            TaskRepo::get(&db, &done_child.id).unwrap().status,
            TaskStatus::Deleted
        );
        assert_eq!(TaskRepo::list(&db, TaskFilter::trash()).unwrap().len(), 4);

        // Restoring a child while parent is still deleted must fail validation
        let err = TaskRepo::restore(&db, &active_child.id).unwrap_err();
        assert!(matches!(err, FaroError::Validation(_)));

        // Restoring parent brings back parent, active_child (as todo + latest reminder only),
        // done_child (as done), while keeping pre_deleted_child and replaced reminder deleted.
        TaskRepo::restore(&db, &parent.id).unwrap();

        let p_rest = TaskRepo::get(&db, &parent.id).unwrap();
        assert_eq!(p_rest.status, TaskStatus::Todo);
        assert!(p_rest.deleted_at.is_none());

        let c_active = TaskRepo::get(&db, &active_child.id).unwrap();
        assert_eq!(c_active.status, TaskStatus::Todo);
        assert!(c_active.deleted_at.is_none());
        assert_eq!(c_active.reminders.len(), 1);
        assert_eq!(c_active.reminders[0].fixed_time.as_deref(), Some("11:30"));
        assert_ne!(c_active.reminders[0].id, replaced_reminder_id);
        let old_reminder_deleted: Option<i64> = db
            .conn()
            .query_row(
                "SELECT deleted_at FROM task_reminders WHERE id = ?1",
                [replaced_reminder_id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(old_reminder_deleted, Some(replaced_del_ts));

        let c_done = TaskRepo::get(&db, &done_child.id).unwrap();
        assert_eq!(c_done.status, TaskStatus::Done);
        assert!(c_done.deleted_at.is_none());
        assert!(c_done.completed_at.is_some());

        let c_pre = TaskRepo::get(&db, &pre_deleted_child.id).unwrap();
        assert_eq!(c_pre.status, TaskStatus::Deleted);
        assert_eq!(c_pre.deleted_at, Some(pre_del_ts));
    }

    #[test]
    fn validation_failures_do_not_advance_hlc_and_back_to_back_deletes_have_distinct_deleted_at() {
        use crate::{CreateListInput, ListRepo, UpdateListInput};

        let db = FaroDb::open_in_memory().unwrap();
        let parent = TaskRepo::create(&db, CreateTaskInput::title("Parent")).unwrap();
        let child = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Child".into(),
                parent_task_id: Some(parent.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let list = ListRepo::create_list(
            &db,
            CreateListInput {
                name: "Inbox Alt".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let hlc_before = db.current_hlc();

        assert!(ListRepo::create_folder(&db, "  ", 0).is_err());
        assert!(ListRepo::create_list(
            &db,
            CreateListInput {
                name: "Bad folder".into(),
                folder_id: Some("missing".into()),
                ..Default::default()
            },
        )
        .is_err());
        assert!(ListRepo::update_list(
            &db,
            &list.id,
            UpdateListInput {
                name: Some("".into()),
                ..Default::default()
            },
        )
        .is_err());
        assert!(ListRepo::update_list(&db, &list.id, UpdateListInput::default()).is_ok());
        assert!(ListRepo::delete_list(&db, "missing-list").is_err());
        assert!(TaskRepo::create(&db, CreateTaskInput::title("")).is_err());
        assert!(TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Missing parent".into(),
                parent_task_id: Some("missing-parent".into()),
                ..Default::default()
            },
        )
        .is_err());
        assert!(TaskRepo::update(
            &db,
            &parent.id,
            UpdateTaskInput {
                parent_task_id: Some(Some(child.id.clone())),
                ..Default::default()
            },
        )
        .is_err());
        assert!(TaskRepo::update(
            &db,
            &parent.id,
            UpdateTaskInput {
                tags: Some(vec!["#".into()]),
                ..Default::default()
            },
        )
        .is_err());
        assert!(TaskRepo::update(
            &db,
            &parent.id,
            UpdateTaskInput {
                reminders: Some(vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some("99:00".into()),
                    mode: ReminderMode::Soft,
                }]),
                ..Default::default()
            },
        )
        .is_err());
        assert!(TaskRepo::update(&db, &parent.id, UpdateTaskInput::default()).is_ok());
        assert!(TaskRepo::complete(&db, "missing-task").is_err());
        assert!(TaskRepo::soft_delete(&db, "missing-task").is_err());
        assert!(TaskRepo::restore(&db, "missing-task").is_err());
        assert!(TaskRepo::restore(&db, &parent.id).is_ok());

        assert_eq!(db.current_hlc(), hlc_before);

        // Back-to-back soft-deletes without sleep get strictly increasing HLC deleted_at stamps
        let t1 = TaskRepo::create(&db, CreateTaskInput::title("T1")).unwrap();
        let t2 = TaskRepo::create(&db, CreateTaskInput::title("T2")).unwrap();
        TaskRepo::soft_delete(&db, &t1.id).unwrap();
        TaskRepo::soft_delete(&db, &t2.id).unwrap();
        let d1 = TaskRepo::get(&db, &t1.id).unwrap().deleted_at.unwrap();
        let d2 = TaskRepo::get(&db, &t2.id).unwrap().deleted_at.unwrap();
        assert!(d2 > d1);

        // Deleting already-deleted task is a no-op and does not advance HLC
        let hlc_after_deletes = db.current_hlc();
        TaskRepo::soft_delete(&db, &t2.id).unwrap();
        assert_eq!(db.current_hlc(), hlc_after_deletes);
        assert_eq!(TaskRepo::get(&db, &t2.id).unwrap().deleted_at, Some(d2));
    }

    #[test]
    fn all_day_task_reminders_default_to_0900_and_allow_override() {
        let db = FaroDb::open_in_memory().unwrap();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "All day review".into(),
                is_all_day: true,
                start_date: Some("2026-12-26".into()),
                reminders: vec![
                    TaskReminderInput {
                        offset_minutes: None,
                        fixed_time: None,
                        mode: ReminderMode::Soft,
                    },
                    TaskReminderInput {
                        offset_minutes: Some(-30),
                        fixed_time: None,
                        mode: ReminderMode::Ongoing,
                    },
                    TaskReminderInput {
                        offset_minutes: None,
                        fixed_time: Some("08:15".into()),
                        mode: ReminderMode::Strong,
                    },
                ],
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(task.reminders.len(), 3);
        assert_eq!(
            task.reminders[0].fixed_time.as_deref(),
            Some(DEFAULT_ALL_DAY_REMINDER_TIME)
        );
        assert_eq!(task.reminders[1].fixed_time.as_deref(), Some("09:00"));
        assert_eq!(task.reminders[1].offset_minutes, Some(-30));
        assert_eq!(task.reminders[2].fixed_time.as_deref(), Some("08:15"));
        assert_eq!(task.reminders[0].effective_fixed_time(true), Some("09:00"));

        // Toggling a timed task to all-day backfills existing NULL fixed_time reminders to 09:00
        let timed = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Timed task".into(),
                is_all_day: false,
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(-15),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        assert!(timed.reminders[0].fixed_time.is_none());
        assert_eq!(timed.reminders[0].effective_fixed_time(false), None);
        assert_eq!(timed.reminders[0].effective_fixed_time(true), Some("09:00"));

        let converted = TaskRepo::update(
            &db,
            &timed.id,
            UpdateTaskInput {
                is_all_day: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            converted.reminders[0].fixed_time.as_deref(),
            Some(DEFAULT_ALL_DAY_REMINDER_TIME)
        );
    }

    #[test]
    fn tags_smart_views_validation_and_sync_ops_work_end_to_end() {
        let db = FaroDb::open_in_memory().unwrap();
        let t1 = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Urgent task".into(),
                start_date: Some("2026-12-25".into()),
                priority: Priority::High,
                quadrant_override: Some(Quadrant::Q2ImportantNotUrgent),
                tags: vec!["#紧急".into(), "work".into(), "work".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(t1.tags, vec!["work", "紧急"]);
        assert_eq!(t1.quadrant_override, Some(Quadrant::Q2ImportantNotUrgent));

        let overdue = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Overdue task".into(),
                start_date: Some("2026-12-20".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let future = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Next week task".into(),
                start_date: Some("2026-12-30".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let far = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Far future task".into(),
                start_date: Some("2027-01-15".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let today_ids: Vec<_> = TaskRepo::list(&db, TaskFilter::today("2026-12-25"))
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert!(today_ids.contains(&t1.id));
        assert!(today_ids.contains(&overdue.id));
        assert!(!today_ids.contains(&future.id));
        assert!(!today_ids.contains(&far.id));

        let seven_day_ids: Vec<_> = TaskRepo::list(&db, TaskFilter::next_7_days("2026-12-25"))
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert!(seven_day_ids.contains(&t1.id));
        assert!(seven_day_ids.contains(&overdue.id));
        assert!(seven_day_ids.contains(&future.id));
        assert!(!seven_day_ids.contains(&far.id));

        // Update tags replaces previous set and supports tag filtering
        let t1_upd = TaskRepo::update(
            &db,
            &t1.id,
            UpdateTaskInput {
                tags: Some(vec!["focus".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(t1_upd.tags, vec!["focus"]);
        assert_eq!(
            TaskRepo::list(
                &db,
                TaskFilter {
                    tag: Some("#focus".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .len(),
            1
        );

        // Complete task moves it to Completed view
        TaskRepo::complete(&db, &overdue.id).unwrap();
        assert_eq!(TaskRepo::list(&db, TaskFilter::completed()).unwrap().len(), 1);
        let deleted_and_todo = TaskRepo::list(
            &db,
            TaskFilter {
                include_done: false,
                include_deleted: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(deleted_and_todo.iter().all(|t| t.status != TaskStatus::Done));

        // Every mutating transaction wrote sync_ops
        let sync_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert!(sync_count >= 6);

        // Validation errors
        assert!(matches!(
            TaskRepo::create(&db, CreateTaskInput::title("   ")).unwrap_err(),
            FaroError::Validation(_)
        ));
        assert!(matches!(
            TaskRepo::create(
                &db,
                CreateTaskInput {
                    title: "Bad date".into(),
                    start_date: Some("2026-13-40".into()),
                    ..Default::default()
                },
            )
            .unwrap_err(),
            FaroError::Validation(_)
        ));
        assert!(matches!(
            TaskRepo::create(
                &db,
                CreateTaskInput {
                    title: "Bad time range".into(),
                    start_at: Some(2000),
                    end_at: Some(1000),
                    ..Default::default()
                },
            )
            .unwrap_err(),
            FaroError::Validation(_)
        ));
        assert!(matches!(
            TaskRepo::create(
                &db,
                CreateTaskInput {
                    title: "Bad reminder".into(),
                    reminders: vec![TaskReminderInput {
                        offset_minutes: None,
                        fixed_time: Some("25:99".into()),
                        mode: ReminderMode::Soft,
                    }],
                    ..Default::default()
                },
            )
            .unwrap_err(),
            FaroError::Validation(_)
        ));
    }

    #[test]
    fn monday_only_recurring_task_completed_on_monday_is_hidden_on_tuesday() {
        use crate::recurrence::{RecurrenceEngine, RecurrenceRule};

        let db = FaroDb::open_in_memory().unwrap();
        let weekly_monday = RecurrenceRule::Weekly {
            interval: 1,
            weekdays: vec![1],
        };
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Monday Standup".into(),
                start_date: Some("2026-12-28".into()),
                is_all_day: true,
                recurrence_rule_json: Some(weekly_monday.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();

        // Visible on Monday before completion
        let mon_before = TaskRepo::list(&db, TaskFilter::today("2026-12-28")).unwrap();
        assert_eq!(mon_before.len(), 1);

        // Complete Monday occurrence
        RecurrenceEngine::complete_occurrence(&db, &task.id, "2026-12-28", 1_766_900_000_000)
            .unwrap();

        // Hidden on Monday after completion and hidden on Tuesday (no overdue flash)
        assert!(TaskRepo::list(&db, TaskFilter::today("2026-12-28"))
            .unwrap()
            .is_empty());
        assert!(TaskRepo::list(&db, TaskFilter::today("2026-12-29"))
            .unwrap()
            .is_empty());

        // Still visible in Next7Days starting Tuesday because next Monday 2027-01-04 is pending
        let next7 = TaskRepo::list(&db, TaskFilter::next_7_days("2026-12-29")).unwrap();
        assert_eq!(next7.len(), 1);
        assert_eq!(next7[0].id, task.id);

        // Hidden in Next7Days window covering Tue..Sun only if skipped or no todo occurrence in window
        let next_week_check = TaskRepo::list(&db, TaskFilter::today("2027-01-04")).unwrap();
        assert_eq!(next_week_check.len(), 1);
    }

    #[test]
    fn invalid_recurrence_rule_json_is_rejected_on_create_and_update() {
        let db = FaroDb::open_in_memory().unwrap();
        for bad in ["{}", r#"{"type":"daily","interval":0}"#, "not-json"] {
            let err = TaskRepo::create(
                &db,
                CreateTaskInput {
                    title: "Invalid Repeat".into(),
                    recurrence_rule_json: Some(bad.into()),
                    ..Default::default()
                },
            )
            .unwrap_err();
            assert!(
                matches!(err, FaroError::Validation(_)),
                "expected Validation error for {bad}, got {err:?}"
            );
        }

        let valid = TaskRepo::create(&db, CreateTaskInput::title("Valid Task")).unwrap();
        for bad in ["{}", r#"{"type":"daily","interval":0}"#, "not-json"] {
            let err = TaskRepo::update(
                &db,
                &valid.id,
                UpdateTaskInput {
                    recurrence_rule_json: Some(Some(bad.into())),
                    ..Default::default()
                },
            )
            .unwrap_err();
            assert!(
                matches!(err, FaroError::Validation(_)),
                "expected Validation error on update for {bad}, got {err:?}"
            );
        }
    }

    #[test]
    fn restoring_task_whose_list_was_deleted_detaches_list_id_to_inbox() {
        use crate::{CreateListInput, ListRepo};

        let db = FaroDb::open_in_memory().unwrap();
        let list = ListRepo::create_list(
            &db,
            CreateListInput {
                name: "Temp Project".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Project Task".into(),
                list_id: Some(list.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::soft_delete(&db, &task.id).unwrap();
        ListRepo::delete_list(&db, &list.id).unwrap();

        TaskRepo::restore(&db, &task.id).unwrap();
        let restored = TaskRepo::get(&db, &task.id).unwrap();
        assert_eq!(restored.status, TaskStatus::Todo);
        assert!(restored.list_id.is_none());

        let inbox_ids: Vec<String> = TaskRepo::list(&db, TaskFilter::inbox())
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert!(inbox_ids.contains(&task.id));

        let sync_patch: String = db
            .conn()
            .query_row(
                "SELECT patch_json FROM sync_ops WHERE entity_type = 'task' AND entity_id = ?1 ORDER BY hlc_ts DESC, rowid DESC LIMIT 1",
                [task.id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        let patch_val: serde_json::Value = serde_json::from_str(&sync_patch).unwrap();
        assert!(patch_val.get("list_id").is_some_and(|v| v.is_null()));
    }

    #[test]
    fn list_tags_counts_active_todo_tasks_and_excludes_deleted_and_done() {
        let db = FaroDb::open_in_memory().unwrap();
        let _t1 = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "A".into(),
                tags: vec!["工作".into(), "beta".into()],
                ..Default::default()
            },
        )
        .unwrap();
        let _t2 = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "B".into(),
                tags: vec!["工作".into(), "Alpha".into()],
                ..Default::default()
            },
        )
        .unwrap();
        let done_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Done".into(),
                tags: vec!["工作".into(), "archived".into()],
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::complete(&db, &done_task.id).unwrap();

        let deleted_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Deleted".into(),
                tags: vec!["beta".into(), "ghost".into()],
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::soft_delete(&db, &deleted_task.id).unwrap();

        let tags = TaskRepo::list_tags(&db).unwrap();
        assert_eq!(tags.len(), 3);
        assert_eq!(tags[0].name, "工作");
        assert_eq!(tags[0].task_count, 2);
        assert_eq!(tags[1].name, "Alpha");
        assert_eq!(tags[1].task_count, 1);
        assert_eq!(tags[2].name, "beta");
        assert_eq!(tags[2].task_count, 1);
    }

    #[test]
    fn postpone_days_auto_increments_on_forward_reschedule_and_diagnose_actions_work() {
        use crate::{DiagnoseAction, ResistanceLevel};

        let db = FaroDb::open_in_memory().unwrap();
        let t = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "写季度报告".into(),
                start_date: Some("2026-12-25".into()),
                resistance_level: ResistanceLevel::L3,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(t.postpone_days, 0);

        // Moving strictly forward increments postpone_days and emits sync_op
        let moved1 = TaskRepo::update(
            &db,
            &t.id,
            UpdateTaskInput {
                start_date: Some(Some("2026-12-26".into())),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(moved1.postpone_days, 1);

        let moved2 = TaskRepo::update(
            &db,
            &t.id,
            UpdateTaskInput {
                start_date: Some(Some("2026-12-28".into())),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(moved2.postpone_days, 2);

        // Moving earlier does NOT increment
        let earlier = TaskRepo::update(
            &db,
            &t.id,
            UpdateTaskInput {
                start_date: Some(Some("2026-12-27".into())),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(earlier.postpone_days, 2);

        // attach_prep sets micro_step_0 & prep_draft_md
        let prepped = TaskRepo::attach_prep(
            &db,
            &t.id,
            Some("打开文档写 3 个一级标题".into()),
            Some("## 提纲\n1. 目标\n2. 关键成果".into()),
            None,
        )
        .unwrap();
        assert_eq!(prepped.micro_step_0.as_deref(), Some("打开文档写 3 个一级标题"));
        assert!(prepped.prep_draft_md.as_deref().unwrap().contains("## 提纲"));

        // Diagnose SplitSmaller creates first subtask and updates micro_step_0
        let split = TaskRepo::diagnose(
            &db,
            &t.id,
            DiagnoseAction::SplitSmaller,
            Some("收集本周核心指标截图".into()),
        )
        .unwrap();
        assert_eq!(split.micro_step_0.as_deref(), Some("收集本周核心指标截图"));
        let children = TaskRepo::list(
            &db,
            TaskFilter {
                parent_task_id: Some(Some(t.id.clone())),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].title, "收集本周核心指标截图");

        // Diagnose SwapTwoMin sets micro_step_0 and lowers resistance to L2
        let swapped = TaskRepo::diagnose(&db, &t.id, DiagnoseAction::SwapTwoMin, None).unwrap();
        assert_eq!(swapped.resistance_level, ResistanceLevel::L2);
        assert!(swapped.micro_step_0.is_some());

        // Diagnose MoveWaiting clears dates, attaches 等待 tag, sets waiting_reason
        let waiting = TaskRepo::diagnose(
            &db,
            &t.id,
            DiagnoseAction::MoveWaiting,
            Some("等财务部提供数据".into()),
        )
        .unwrap();
        assert_eq!(waiting.waiting_reason.as_deref(), Some("等财务部提供数据"));
        assert_eq!(waiting.start_date, None);
        assert!(waiting.tags.contains(&"等待".to_string()));
        assert_eq!(waiting.postpone_days, 0);

        // Diagnose SendToCold sets waiting_reason = "冷宫", clears dates, resets postpone_days, attaches 冷宫 tag
        let t2 = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "可有可无的杂事".into(),
                start_date: Some("2026-12-25".into()),
                postpone_days: 3,
                ..Default::default()
            },
        )
        .unwrap();
        let cold = TaskRepo::diagnose(&db, &t2.id, DiagnoseAction::SendToCold, None).unwrap();
        assert_eq!(cold.waiting_reason.as_deref(), Some("冷宫"));
        assert_eq!(cold.start_date, None);
        assert_eq!(cold.postpone_days, 0);
        assert!(cold.tags.contains(&"冷宫".to_string()));
    }

    #[test]
    fn uncomplete_restores_todo_emits_null_completed_at_is_idempotent_and_rejects_deleted() {
        let db = FaroDb::open_in_memory().unwrap();
        let created = TaskRepo::create(&db, CreateTaskInput::title("待重开任务")).unwrap();
        let done = TaskRepo::complete(&db, &created.id).unwrap();
        assert_eq!(done.status, TaskStatus::Done);
        assert!(done.completed_at.is_some());

        // (a) uncomplete restores status = Todo and completed_at = None.
        let reopened = TaskRepo::uncomplete(&db, &created.id).unwrap();
        assert_eq!(reopened.status, TaskStatus::Todo);
        assert_eq!(reopened.completed_at, None);

        // (b) emitted sync_op patch contains "completed_at": null.
        let latest_patch: String = db
            .conn()
            .query_row(
                "SELECT patch_json FROM sync_ops
                 WHERE entity_type = 'task' AND entity_id = ?1
                 ORDER BY hlc_ts DESC LIMIT 1",
                [&created.id],
                |r| r.get(0),
            )
            .unwrap();
        let patch_val: serde_json::Value = serde_json::from_str(&latest_patch).unwrap();
        assert_eq!(patch_val["status"], "todo");
        assert!(patch_val.get("completed_at").is_some_and(|v| v.is_null()));

        // (c) calling uncomplete on an already-todo task is idempotent (0 extra sync_ops, same HLC).
        let sync_ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        let hlc_before = db.current_hlc();
        let again = TaskRepo::uncomplete(&db, &created.id).unwrap();
        assert_eq!(again.status, TaskStatus::Todo);
        assert_eq!(again.completed_at, None);
        let sync_ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops_after, sync_ops_before);
        assert_eq!(db.current_hlc(), hlc_before);

        // (d) calling uncomplete on a soft-deleted task returns FaroError::NotFound.
        TaskRepo::soft_delete(&db, &created.id).unwrap();
        let err = TaskRepo::uncomplete(&db, &created.id).unwrap_err();
        assert!(
            matches!(err, FaroError::NotFound(_)),
            "expected NotFound for deleted task, got {err:?}"
        );
    }
}
