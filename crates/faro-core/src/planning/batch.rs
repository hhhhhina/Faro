use std::collections::{BTreeMap, BTreeSet};

use chrono::{Duration, NaiveDate, Utc};
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::db::FaroDb;
use crate::error::{ConflictInfo, FaroError, Result};
use crate::models::{CreateTaskInput, TaskStatus, UpdateTaskInput};
use crate::planning::conflicts::{detect_conflicts_with_conn, ms_to_local_date, parse_tz};
use crate::recurrence::{HolidayCalendar, RecurrenceEngine};
use crate::repo::TaskRepo;
use crate::settings::{AppPreferences, DeviceReminderSettings, SettingsRepo};
use crate::theme::{LocalAppearanceConfig, ThemeConfig, ThemeRepo};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BatchOp {
    Add(CreateTaskInput),
    Update {
        id: String,
        patch: UpdateTaskInput,
    },
    Done {
        id: String,
        occurrence_key: Option<String>,
    },
    Reschedule {
        id: String,
        start_at: Option<i64>,
        end_at: Option<i64>,
        start_date: Option<String>,
    },
    Delete {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchResult {
    pub batch_id: Option<String>,
    pub dry_run: bool,
    pub applied_ids: Vec<String>,
    pub conflicts: Vec<ConflictInfo>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoSummary {
    pub batch_id: String,
    pub source: String,
    pub summary: String,
    pub restored_task_count: usize,
    pub restored_occurrence_count: usize,
    pub undone_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchUndoEntry {
    pub batch_id: String,
    pub source: String,
    pub summary: String,
    pub undone_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct SettingsBeforeSnap {
    #[serde(default)]
    theme: Option<ThemeConfig>,
    #[serde(default)]
    local_appearance: Option<LocalAppearanceConfig>,
    #[serde(default)]
    preferences: Option<AppPreferences>,
    #[serde(default)]
    reminder_settings: Option<DeviceReminderSettings>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct BatchSnapshot {
    #[serde(default)]
    tasks: Vec<TaskRowSnap>,
    #[serde(default)]
    tags: Vec<TagRowSnap>,
    #[serde(default)]
    task_tags: Vec<TaskTagRowSnap>,
    #[serde(default)]
    task_reminders: Vec<TaskReminderRowSnap>,
    #[serde(default)]
    task_occurrences: Vec<TaskOccurrenceRowSnap>,
    #[serde(default)]
    settings_before: Option<SettingsBeforeSnap>,
}

fn default_snap_resistance_level() -> String {
    "l1".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TaskRowSnap {
    id: String,
    parent_task_id: Option<String>,
    root_task_id: Option<String>,
    depth: i64,
    list_id: Option<String>,
    title: String,
    notes_md: String,
    priority: i64,
    status: String,
    quadrant_override: Option<i64>,
    is_all_day: i64,
    start_date: Option<String>,
    end_date: Option<String>,
    start_at: Option<i64>,
    end_at: Option<i64>,
    timezone: Option<String>,
    recurrence_rule_json: Option<String>,
    sort_order: i64,
    completed_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
    #[serde(default = "default_snap_resistance_level")]
    resistance_level: String,
    #[serde(default)]
    postpone_days: i64,
    #[serde(default)]
    ice_broken: i64,
    #[serde(default)]
    ice_broken_at: Option<i64>,
    #[serde(default)]
    micro_step_0: Option<String>,
    #[serde(default)]
    prep_draft_md: Option<String>,
    #[serde(default)]
    waiting_reason: Option<String>,
    #[serde(default)]
    reminder_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TagRowSnap {
    id: String,
    name: String,
    color: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TaskTagRowSnap {
    task_id: String,
    tag_id: String,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TaskReminderRowSnap {
    id: String,
    task_id: String,
    offset_minutes: Option<i64>,
    fixed_time: Option<String>,
    mode: String,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TaskOccurrenceRowSnap {
    task_id: String,
    occurrence_key: String,
    status: String,
    completed_at: Option<i64>,
    override_start_date: Option<String>,
    override_start_at: Option<i64>,
    override_end_at: Option<i64>,
    subtask_snapshot_json: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Default)]
struct SnapshotTracker {
    before_tasks: BTreeMap<String, Option<TaskRowSnap>>,
    before_tags: BTreeMap<String, Option<TagRowSnap>>,
    before_task_tags: BTreeMap<(String, String), Option<TaskTagRowSnap>>,
    before_reminders: BTreeMap<String, Option<TaskReminderRowSnap>>,
    before_occurrences: BTreeMap<(String, String), Option<TaskOccurrenceRowSnap>>,
    touched_task_ids: BTreeSet<String>,
    touched_tag_ids: BTreeSet<String>,
    touched_task_tag_keys: BTreeSet<(String, String)>,
    touched_reminder_ids: BTreeSet<String>,
    touched_occurrence_keys: BTreeSet<(String, String)>,
}

impl SnapshotTracker {
    fn record_task_before(&mut self, tx: &Transaction<'_>, task_id: &str) -> Result<()> {
        self.touched_task_ids.insert(task_id.to_string());
        if !self.before_tasks.contains_key(task_id) {
            let snap = fetch_task_snap(tx, task_id)?;
            self.before_tasks.insert(task_id.to_string(), snap);
        }
        Ok(())
    }

    fn record_subtree_before(&mut self, tx: &Transaction<'_>, root_id: &str) -> Result<Vec<String>> {
        let ids = load_subtree_ids(tx, root_id)?;
        for id in &ids {
            self.record_task_before(tx, id)?;
        }
        Ok(ids)
    }

    fn record_task_tags_before(&mut self, tx: &Transaction<'_>, task_id: &str) -> Result<()> {
        for snap in fetch_task_tag_snaps_for_task(tx, task_id)? {
            let key = (snap.task_id.clone(), snap.tag_id.clone());
            self.touched_task_tag_keys.insert(key.clone());
            self.before_task_tags.entry(key).or_insert(Some(snap));
        }
        Ok(())
    }

    fn record_task_tags_after(&mut self, tx: &Transaction<'_>, task_id: &str) -> Result<()> {
        for snap in fetch_task_tag_snaps_for_task(tx, task_id)? {
            let key = (snap.task_id.clone(), snap.tag_id.clone());
            self.touched_task_tag_keys.insert(key.clone());
            self.before_task_tags.entry(key).or_insert(None);
        }
        Ok(())
    }

    fn record_reminders_before(&mut self, tx: &Transaction<'_>, task_id: &str) -> Result<()> {
        for snap in fetch_reminder_snaps_for_task(tx, task_id)? {
            let id = snap.id.clone();
            self.touched_reminder_ids.insert(id.clone());
            self.before_reminders.entry(id).or_insert(Some(snap));
        }
        Ok(())
    }

    fn record_reminders_after(&mut self, tx: &Transaction<'_>, task_id: &str) -> Result<()> {
        for snap in fetch_reminder_snaps_for_task(tx, task_id)? {
            let id = snap.id.clone();
            self.touched_reminder_ids.insert(id.clone());
            self.before_reminders.entry(id).or_insert(None);
        }
        Ok(())
    }

    fn record_tags_by_names_before(&mut self, tx: &Transaction<'_>, raw_tags: &[String]) -> Result<()> {
        for raw in raw_tags {
            let cleaned = raw.trim().trim_start_matches('#').trim();
            if cleaned.is_empty() {
                continue;
            }
            for snap in fetch_tag_snaps_by_name(tx, cleaned)? {
                let id = snap.id.clone();
                self.touched_tag_ids.insert(id.clone());
                self.before_tags.entry(id).or_insert(Some(snap));
            }
        }
        Ok(())
    }

    fn record_tags_by_names_after(&mut self, tx: &Transaction<'_>, raw_tags: &[String]) -> Result<()> {
        for raw in raw_tags {
            let cleaned = raw.trim().trim_start_matches('#').trim();
            if cleaned.is_empty() {
                continue;
            }
            for snap in fetch_tag_snaps_by_name(tx, cleaned)? {
                let id = snap.id.clone();
                self.touched_tag_ids.insert(id.clone());
                self.before_tags.entry(id).or_insert(None);
            }
        }
        Ok(())
    }

    fn record_occurrence_before(
        &mut self,
        tx: &Transaction<'_>,
        task_id: &str,
        occurrence_key: &str,
    ) -> Result<()> {
        let key = (task_id.to_string(), occurrence_key.to_string());
        self.touched_occurrence_keys.insert(key.clone());
        if !self.before_occurrences.contains_key(&key) {
            let snap = fetch_occurrence_snap(tx, task_id, occurrence_key)?;
            self.before_occurrences.insert(key, snap);
        }
        Ok(())
    }

    fn finalize(self, tx: &Transaction<'_>) -> Result<(BatchSnapshot, BatchSnapshot)> {
        let mut before = BatchSnapshot::default();
        let mut after = BatchSnapshot::default();

        for id in &self.touched_task_ids {
            if let Some(Some(snap)) = self.before_tasks.get(id) {
                before.tasks.push(snap.clone());
            }
            if let Some(snap) = fetch_task_snap(tx, id)? {
                after.tasks.push(snap);
            }
        }

        for id in &self.touched_tag_ids {
            if let Some(Some(snap)) = self.before_tags.get(id) {
                before.tags.push(snap.clone());
            }
            if let Some(snap) = fetch_tag_snap_by_id(tx, id)? {
                after.tags.push(snap);
            }
        }

        for key in &self.touched_task_tag_keys {
            if let Some(Some(snap)) = self.before_task_tags.get(key) {
                before.task_tags.push(snap.clone());
            }
            if let Some(snap) = fetch_task_tag_snap(tx, &key.0, &key.1)? {
                after.task_tags.push(snap);
            }
        }

        for id in &self.touched_reminder_ids {
            if let Some(Some(snap)) = self.before_reminders.get(id) {
                before.task_reminders.push(snap.clone());
            }
            if let Some(snap) = fetch_reminder_snap_by_id(tx, id)? {
                after.task_reminders.push(snap);
            }
        }

        for key in &self.touched_occurrence_keys {
            if let Some(Some(snap)) = self.before_occurrences.get(key) {
                before.task_occurrences.push(snap.clone());
            }
            if let Some(snap) = fetch_occurrence_snap(tx, &key.0, &key.1)? {
                after.task_occurrences.push(snap);
            }
        }

        Ok((before, after))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn execute_batch(
    db: &FaroDb,
    ops: Vec<BatchOp>,
    source: &str,
    summary: &str,
    dry_run: bool,
    strict: bool,
    tz: &str,
    cal: &HolidayCalendar,
) -> Result<BatchResult> {
    let source = source.trim();
    if source.is_empty() {
        return Err(FaroError::Validation("batch source cannot be empty".into()));
    }
    let zone = parse_tz(tz)?;

    if ops.is_empty() {
        return Ok(BatchResult {
            batch_id: None,
            dry_run,
            applied_ids: Vec::new(),
            conflicts: Vec::new(),
            warnings: vec!["no operations to apply".into()],
        });
    }

    let device_id = db.device_id().to_string();
    let mut conn = db.conn();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

    // Provisional monotonic HLC allocator: only committed to db.hlc_clock after tx.commit().
    let mut next_hlc_val = db.peek_next_hlc();
    let mut last_used_hlc: Option<i64> = None;
    let mut alloc_hlc = || {
        let h = next_hlc_val;
        next_hlc_val += 1;
        last_used_hlc = Some(h);
        h
    };

    let mut tracker = SnapshotTracker::default();
    let mut applied_ids = Vec::with_capacity(ops.len());
    let mut conflicts = Vec::new();
    let mut warnings = Vec::new();

    for op in ops {
        match op {
            BatchOp::Add(input) => {
                tracker.record_tags_by_names_before(&tx, &input.tags)?;
                let raw_tags = input.tags.clone();
                let task = TaskRepo::create_in_tx(&tx, &device_id, &mut alloc_hlc, input)?;

                tracker.touched_task_ids.insert(task.id.clone());
                tracker.before_tasks.entry(task.id.clone()).or_insert(None);
                tracker.record_task_tags_after(&tx, &task.id)?;
                tracker.record_reminders_after(&tx, &task.id)?;
                tracker.record_tags_by_names_after(&tx, &raw_tags)?;

                if !task.is_all_day {
                    if let (Some(s), Some(e)) = (task.start_at, task.end_at) {
                        if e > s {
                            conflicts.extend(detect_conflicts_with_conn(
                                &tx,
                                s,
                                e,
                                Some(&task.id),
                                tz,
                                cal,
                            )?);
                        }
                    }
                }
                applied_ids.push(task.id);
            }
            BatchOp::Update { id, patch } => {
                let schedule_changed = patch.start_at.is_some()
                    || patch.end_at.is_some()
                    || patch.is_all_day.is_some()
                    || patch.start_date.is_some()
                    || patch.recurrence_rule_json.is_some();

                let raw_tags = patch.tags.clone();
                let subtree_ids = tracker.record_subtree_before(&tx, &id)?;
                for sid in &subtree_ids {
                    tracker.record_reminders_before(&tx, sid)?;
                }
                tracker.record_task_tags_before(&tx, &id)?;
                if let Some(ref tags) = raw_tags {
                    tracker.record_tags_by_names_before(&tx, tags)?;
                }

                let task = TaskRepo::update_in_tx(&tx, &device_id, &mut alloc_hlc, &id, patch)?;

                tracker.record_task_tags_after(&tx, &id)?;
                tracker.record_reminders_after(&tx, &id)?;
                if let Some(ref tags) = raw_tags {
                    tracker.record_tags_by_names_after(&tx, tags)?;
                }

                if schedule_changed && task.status == TaskStatus::Todo && !task.is_all_day {
                    if let (Some(s), Some(e)) = (task.start_at, task.end_at) {
                        if e > s {
                            conflicts.extend(detect_conflicts_with_conn(
                                &tx,
                                s,
                                e,
                                Some(&task.id),
                                tz,
                                cal,
                            )?);
                        }
                    }
                }
                applied_ids.push(task.id);
            }
            BatchOp::Done { id, occurrence_key } => {
                match occurrence_key {
                    Some(key) => {
                        let subtree_ids = tracker.record_subtree_before(&tx, &id)?;
                        tracker.record_occurrence_before(&tx, &id, &key)?;
                        let completed_at = Utc::now().timestamp_millis();
                        let res = RecurrenceEngine::complete_occurrence_in_tx(
                            &tx,
                            &device_id,
                            &mut alloc_hlc,
                            &id,
                            &key,
                            completed_at,
                        )?;
                        // Keep all subtree ids tracked in case subtask reset updated them.
                        for sid in subtree_ids {
                            tracker.touched_task_ids.insert(sid);
                        }
                        if res.already_completed {
                            warnings.push(format!(
                                "occurrence {id}:{key} was already completed"
                            ));
                        }
                        applied_ids.push(id);
                    }
                    None => {
                        let current = TaskRepo::get_with_conn(&tx, &id)?;
                        if current.recurrence_rule_json.is_some() {
                            let key = RecurrenceEngine::resolve_pending_occurrence_key_with_conn(
                                &tx,
                                &current,
                                Utc::now().timestamp_millis(),
                                tz,
                                cal,
                            )?;
                            let subtree_ids = tracker.record_subtree_before(&tx, &id)?;
                            tracker.record_occurrence_before(&tx, &id, &key)?;
                            let completed_at = Utc::now().timestamp_millis();
                            let res = RecurrenceEngine::complete_occurrence_in_tx(
                                &tx,
                                &device_id,
                                &mut alloc_hlc,
                                &id,
                                &key,
                                completed_at,
                            )?;
                            for sid in subtree_ids {
                                tracker.touched_task_ids.insert(sid);
                            }
                            if res.already_completed {
                                warnings.push(format!(
                                    "occurrence {id}:{key} was already completed"
                                ));
                            }
                            applied_ids.push(id);
                        } else {
                            tracker.record_task_before(&tx, &id)?;
                            let task =
                                TaskRepo::complete_in_tx(&tx, &device_id, &mut alloc_hlc, &id)?;
                            applied_ids.push(task.id);
                        }
                    }
                }
            }
            BatchOp::Reschedule {
                id,
                start_at,
                end_at,
                start_date,
            } => {
                let current = TaskRepo::get_with_conn(&tx, &id)?;
                if current.deleted_at.is_some() {
                    return Err(FaroError::Validation(format!(
                        "cannot reschedule deleted task {id}"
                    )));
                }
                if current.is_all_day && (start_at.is_some() || end_at.is_some()) {
                    warnings.push(format!(
                        "task {id} is marked all-day; start_at/end_at updated without changing is_all_day"
                    ));
                }

                let mut patch = UpdateTaskInput::default();
                let only_start_date =
                    start_date.is_some() && start_at.is_none() && end_at.is_none();
                if start_at.is_some() {
                    patch.start_at = Some(start_at);
                }
                if end_at.is_some() {
                    patch.end_at = Some(end_at);
                } else if let (Some(new_s), Some(old_s), Some(old_e)) =
                    (start_at, current.start_at, current.end_at)
                {
                    patch.end_at = Some(Some(new_s.saturating_add(old_e.saturating_sub(old_s))));
                }

                let effective_tz_opt = current.timezone.as_deref().or(Some(tz));
                let effective_tz = current
                    .timezone
                    .as_deref()
                    .and_then(|s| parse_tz(s).ok())
                    .unwrap_or(zone);

                let resolved_new_start_date = match start_date {
                    Some(sd) => Some(sd),
                    None => match (start_at, current.start_date.is_some()) {
                        (Some(new_s), true) => {
                            Some(ms_to_local_date(new_s, effective_tz).format("%Y-%m-%d").to_string())
                        }
                        _ => None,
                    },
                };

                if let Some(new_sd) = resolved_new_start_date {
                    if let Ok(new_s_date) = NaiveDate::parse_from_str(&new_sd, "%Y-%m-%d") {
                        let old_anchor = current
                            .start_date
                            .as_deref()
                            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                            .or_else(|| current.start_at.map(|s| ms_to_local_date(s, effective_tz)));

                        if let Some(old_s) = old_anchor {
                            let delta = (new_s_date - old_s).num_days();
                            if delta != 0 {
                                if let Some(old_e) = current
                                    .end_date
                                    .as_deref()
                                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                                {
                                    patch.end_date = Some(Some(
                                        (old_e + Duration::days(delta))
                                            .format("%Y-%m-%d")
                                            .to_string(),
                                    ));
                                }
                                if only_start_date
                                    && !current.is_all_day
                                    && (current.start_at.is_some() || current.end_at.is_some())
                                {
                                    let (shifted_s, shifted_e) =
                                        crate::recurrence::projector::project_timestamps(
                                            old_s,
                                            new_s_date,
                                            current.start_at,
                                            current.end_at,
                                            effective_tz_opt,
                                        );
                                    if current.start_at.is_some() {
                                        patch.start_at = Some(shifted_s);
                                    }
                                    if current.end_at.is_some() {
                                        patch.end_at = Some(shifted_e);
                                    }
                                }
                            }
                        }
                    }
                    patch.start_date = Some(Some(new_sd));
                }

                tracker.record_task_before(&tx, &id)?;
                tracker.record_reminders_before(&tx, &id)?;
                let task = TaskRepo::update_in_tx(&tx, &device_id, &mut alloc_hlc, &id, patch)?;
                tracker.record_reminders_after(&tx, &id)?;

                if task.status == TaskStatus::Todo && !task.is_all_day {
                    if let (Some(s), Some(e)) = (task.start_at, task.end_at) {
                        if e > s {
                            conflicts.extend(detect_conflicts_with_conn(
                                &tx,
                                s,
                                e,
                                Some(&task.id),
                                tz,
                                cal,
                            )?);
                        }
                    }
                }
                applied_ids.push(task.id);
            }
            BatchOp::Delete { id } => {
                let subtree_ids = tracker.record_subtree_before(&tx, &id)?;
                for sid in &subtree_ids {
                    tracker.record_reminders_before(&tx, sid)?;
                }
                let deleted_ids = TaskRepo::soft_delete_in_tx(&tx, &device_id, &mut alloc_hlc, &id)?;
                for did in deleted_ids {
                    tracker.touched_task_ids.insert(did.clone());
                    tracker.record_reminders_after(&tx, &did)?;
                }
                applied_ids.push(id);
            }
        }
    }

    if dry_run {
        tx.rollback()?;
        return Ok(BatchResult {
            batch_id: None,
            dry_run: true,
            applied_ids,
            conflicts,
            warnings,
        });
    }

    if strict && !conflicts.is_empty() {
        tx.rollback()?;
        return Err(FaroError::Conflict(conflicts));
    }

    let (before_snap, after_snap) = tracker.finalize(&tx)?;
    let before_json = serde_json::to_string(&before_snap)
        .map_err(|e| FaroError::Validation(format!("failed to serialize before snapshot: {e}")))?;
    let after_json = serde_json::to_string(&after_snap)
        .map_err(|e| FaroError::Validation(format!("failed to serialize after snapshot: {e}")))?;

    let batch_id = Uuid::now_v7().to_string();
    let now = Utc::now().timestamp_millis();
    tx.execute(
        "INSERT INTO batch_undo_logs (
            batch_id, source, summary, before_json, after_json, undone_at, created_at, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?6, NULL)",
        params![batch_id, source, summary.trim(), before_json, after_json, now],
    )?;

    tx.commit()?;
    if let Some(last) = last_used_hlc {
        db.commit_hlc(last);
    }

    Ok(BatchResult {
        batch_id: Some(batch_id),
        dry_run: false,
        applied_ids,
        conflicts,
        warnings,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn record_settings_undo_batch(
    db: &FaroDb,
    source: &str,
    summary: &str,
    before_theme: Option<ThemeConfig>,
    before_local: Option<LocalAppearanceConfig>,
    before_prefs: Option<AppPreferences>,
    before_reminders: Option<DeviceReminderSettings>,
) -> Result<String> {
    db.with_immediate_tx(|tx| {
        record_settings_undo_batch_in_tx(
            tx,
            source,
            summary,
            before_theme,
            before_local,
            before_prefs,
            before_reminders,
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn record_settings_undo_batch_in_tx(
    tx: &Transaction<'_>,
    source: &str,
    summary: &str,
    before_theme: Option<ThemeConfig>,
    before_local: Option<LocalAppearanceConfig>,
    before_prefs: Option<AppPreferences>,
    before_reminders: Option<DeviceReminderSettings>,
) -> Result<String> {
    let source = source.trim();
    if source.is_empty() {
        return Err(FaroError::Validation("batch source cannot be empty".into()));
    }
    let before = BatchSnapshot {
        settings_before: Some(SettingsBeforeSnap {
            theme: before_theme,
            local_appearance: before_local,
            preferences: before_prefs,
            reminder_settings: before_reminders,
        }),
        ..BatchSnapshot::default()
    };
    let after = BatchSnapshot::default();
    let before_json = serde_json::to_string(&before)
        .map_err(|e| FaroError::Validation(format!("failed to serialize before snapshot: {e}")))?;
    let after_json = serde_json::to_string(&after)
        .map_err(|e| FaroError::Validation(format!("failed to serialize after snapshot: {e}")))?;
    let batch_id = Uuid::now_v7().to_string();
    let now = Utc::now().timestamp_millis();
    tx.execute(
        "INSERT INTO batch_undo_logs (
            batch_id, source, summary, before_json, after_json, undone_at, created_at, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?6, NULL)",
        params![batch_id, source, summary.trim(), before_json, after_json, now],
    )?;
    Ok(batch_id)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_create_task_with_subtasks(
    db: &FaroDb,
    parent_input: CreateTaskInput,
    subtask_titles: Vec<String>,
    source: &str,
    summary: &str,
    tz: &str,
    cal: &HolidayCalendar,
) -> Result<(String, String, Vec<String>)> {
    let source = source.trim();
    if source.is_empty() {
        return Err(FaroError::Validation("batch source cannot be empty".into()));
    }
    let _ = parse_tz(tz)?;

    let device_id = db.device_id().to_string();
    let mut conn = db.conn();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

    let mut next_hlc_val = db.peek_next_hlc();
    let mut last_used_hlc: Option<i64> = None;
    let mut alloc_hlc = || {
        let h = next_hlc_val;
        next_hlc_val += 1;
        last_used_hlc = Some(h);
        h
    };

    let mut tracker = SnapshotTracker::default();
    let mut record_create = |input: CreateTaskInput| -> Result<crate::models::Task> {
        tracker.record_tags_by_names_before(&tx, &input.tags)?;
        let raw_tags = input.tags.clone();
        let task = TaskRepo::create_in_tx(&tx, &device_id, &mut alloc_hlc, input)?;
        tracker.touched_task_ids.insert(task.id.clone());
        tracker.before_tasks.entry(task.id.clone()).or_insert(None);
        tracker.record_task_tags_after(&tx, &task.id)?;
        tracker.record_reminders_after(&tx, &task.id)?;
        tracker.record_tags_by_names_after(&tx, &raw_tags)?;
        if !task.is_all_day {
            if let (Some(s), Some(e)) = (task.start_at, task.end_at) {
                if e > s {
                    let _ = detect_conflicts_with_conn(&tx, s, e, Some(&task.id), tz, cal)?;
                }
            }
        }
        Ok(task)
    };

    let parent = record_create(parent_input)?;
    let mut subtask_ids = Vec::with_capacity(subtask_titles.len());
    for (idx, st) in subtask_titles.into_iter().enumerate() {
        let sub = record_create(CreateTaskInput {
            title: st,
            parent_task_id: Some(parent.id.clone()),
            list_id: parent.list_id.clone(),
            timezone: Some(tz.to_string()),
            sort_order: idx as i64,
            ..Default::default()
        })?;
        subtask_ids.push(sub.id);
    }

    let (before_snap, after_snap) = tracker.finalize(&tx)?;
    let before_json = serde_json::to_string(&before_snap)
        .map_err(|e| FaroError::Validation(format!("failed to serialize before snapshot: {e}")))?;
    let after_json = serde_json::to_string(&after_snap)
        .map_err(|e| FaroError::Validation(format!("failed to serialize after snapshot: {e}")))?;

    let batch_id = Uuid::now_v7().to_string();
    let now = Utc::now().timestamp_millis();
    tx.execute(
        "INSERT INTO batch_undo_logs (
            batch_id, source, summary, before_json, after_json, undone_at, created_at, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?6, NULL)",
        params![batch_id, source, summary.trim(), before_json, after_json, now],
    )?;

    tx.commit()?;
    if let Some(last) = last_used_hlc {
        db.commit_hlc(last);
    }
    Ok((batch_id, parent.id, subtask_ids))
}

pub fn undo_batch(db: &FaroDb, batch_id: Option<&str>) -> Result<UndoSummary> {
    let now = Utc::now().timestamp_millis();
    let device_id = db.device_id().to_string();

    db.with_immediate_tx(|tx| {
        let row: Option<(String, String, String, String, String, Option<i64>)> = match batch_id {
            Some(id) => tx
                .query_row(
                    "SELECT batch_id, source, summary, before_json, after_json, undone_at
                     FROM batch_undo_logs
                     WHERE batch_id = ?1 AND deleted_at IS NULL",
                    [id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    },
                )
                .optional()?,
            None => tx
                .query_row(
                    "SELECT batch_id, source, summary, before_json, after_json, undone_at
                     FROM batch_undo_logs
                     WHERE deleted_at IS NULL AND undone_at IS NULL
                     ORDER BY created_at DESC, rowid DESC
                     LIMIT 1",
                    [],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    },
                )
                .optional()?,
        };

        let (resolved_id, source, summary, before_json, after_json, undone_at) = match row {
            None => {
                let msg = match batch_id {
                    Some(id) => format!("batch {id}"),
                    None => "no undoable batch found".into(),
                };
                return Err(FaroError::NotFound(msg));
            }
            Some(r) => r,
        };

        if undone_at.is_some() {
            return Err(FaroError::AlreadyUndone(resolved_id));
        }

        let before: BatchSnapshot = serde_json::from_str(&before_json).map_err(|e| {
            FaroError::Validation(format!("corrupt before_json in batch {resolved_id}: {e}"))
        })?;
        let after: BatchSnapshot = serde_json::from_str(&after_json).map_err(|e| {
            FaroError::Validation(format!("corrupt after_json in batch {resolved_id}: {e}"))
        })?;

        let mut lazy_hlc: Option<i64> = None;
        let mut alloc_hlc = || *lazy_hlc.get_or_insert_with(|| db.next_hlc());
        let mut restored_task_count = 0usize;
        let mut restored_occurrence_count = 0usize;

        // 1. Restore pre-existing tasks (ascending depth so parents precede children)
        let mut before_tasks = before.tasks.clone();
        before_tasks.sort_by_key(|t| t.depth);
        let before_task_ids: BTreeSet<&str> =
            before_tasks.iter().map(|t| t.id.as_str()).collect();
        for snap in &before_tasks {
            let current = fetch_task_snap(tx, &snap.id)?;
            if task_snap_semantically_eq(current.as_ref(), snap) {
                continue;
            }
            restore_task_snap(tx, &device_id, alloc_hlc(), snap, now)?;
            restored_task_count += 1;
        }

        // Soft-delete tasks newly created by the batch (skip if already deleted in the same batch)
        for snap in &after.tasks {
            if !before_task_ids.contains(snap.id.as_str()) && snap.deleted_at.is_none() {
                let hlc = alloc_hlc();
                tx.execute(
                    "UPDATE tasks SET status = 'deleted', deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
                    params![hlc, now, snap.id],
                )?;
                let patch = json!({
                    "status": TaskStatus::Deleted.as_str(),
                    "deleted_at": hlc,
                    "updated_at": now,
                })
                .to_string();
                FaroDb::record_sync_op(tx, &device_id, hlc, "task", &snap.id, &patch)?;
                restored_task_count += 1;
            }
        }

        // 2. Restore pre-existing tags
        let before_tag_ids: BTreeSet<&str> = before.tags.iter().map(|t| t.id.as_str()).collect();
        for snap in &before.tags {
            let current = fetch_tag_snap_by_id(tx, &snap.id)?;
            if tag_snap_semantically_eq(current.as_ref(), snap) {
                continue;
            }
            restore_tag_snap(tx, &device_id, alloc_hlc(), snap, now)?;
        }

        // 3. Restore pre-existing task_tags and soft-delete newly created task_tags
        let before_tt_keys: BTreeSet<(&str, &str)> = before
            .task_tags
            .iter()
            .map(|tt| (tt.task_id.as_str(), tt.tag_id.as_str()))
            .collect();
        for snap in &before.task_tags {
            let current = fetch_task_tag_snap(tx, &snap.task_id, &snap.tag_id)?;
            if current.as_ref().map(|c| c.deleted_at) == Some(snap.deleted_at) {
                continue;
            }
            restore_task_tag_snap(tx, &device_id, alloc_hlc(), snap, now)?;
        }
        for snap in &after.task_tags {
            if !before_tt_keys.contains(&(snap.task_id.as_str(), snap.tag_id.as_str())) {
                let hlc = alloc_hlc();
                tx.execute(
                    "UPDATE task_tags SET deleted_at = ?1, updated_at = ?2 WHERE task_id = ?3 AND tag_id = ?4",
                    params![hlc, now, snap.task_id, snap.tag_id],
                )?;
                let patch = json!({
                    "task_id": snap.task_id,
                    "tag_id": snap.tag_id,
                    "deleted_at": hlc,
                    "updated_at": now,
                })
                .to_string();
                FaroDb::record_sync_op(
                    tx,
                    &device_id,
                    hlc,
                    "task_tag",
                    &format!("{}:{}", snap.task_id, snap.tag_id),
                    &patch,
                )?;
            }
        }

        // 4. Soft-delete newly created tags only if no active task_tags still reference them
        for snap in &after.tags {
            if !before_tag_ids.contains(snap.id.as_str()) {
                let ref_count: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM task_tags WHERE tag_id = ?1 AND deleted_at IS NULL",
                    [snap.id.as_str()],
                    |r| r.get(0),
                )?;
                if ref_count == 0 {
                    let hlc = alloc_hlc();
                    tx.execute(
                        "UPDATE tags SET deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
                        params![hlc, now, snap.id],
                    )?;
                    let patch = json!({
                        "deleted_at": hlc,
                        "updated_at": now,
                    })
                    .to_string();
                    FaroDb::record_sync_op(tx, &device_id, hlc, "tag", &snap.id, &patch)?;
                }
            }
        }

        // 5. Restore pre-existing reminders and soft-delete newly created reminders
        let before_rem_ids: BTreeSet<&str> =
            before.task_reminders.iter().map(|r| r.id.as_str()).collect();
        for snap in &before.task_reminders {
            let current = fetch_reminder_snap_by_id(tx, &snap.id)?;
            if reminder_snap_semantically_eq(current.as_ref(), snap) {
                continue;
            }
            restore_reminder_snap(tx, &device_id, alloc_hlc(), snap, now)?;
        }
        for snap in &after.task_reminders {
            if !before_rem_ids.contains(snap.id.as_str()) {
                let hlc = alloc_hlc();
                tx.execute(
                    "UPDATE task_reminders SET deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
                    params![hlc, now, snap.id],
                )?;
                let patch = json!({
                    "deleted_at": hlc,
                    "updated_at": now,
                })
                .to_string();
                FaroDb::record_sync_op(tx, &device_id, hlc, "task_reminder", &snap.id, &patch)?;
            }
        }

        // 6. Restore pre-existing occurrences and soft-delete newly created occurrences
        let before_occ_keys: BTreeSet<(&str, &str)> = before
            .task_occurrences
            .iter()
            .map(|o| (o.task_id.as_str(), o.occurrence_key.as_str()))
            .collect();
        for snap in &before.task_occurrences {
            let current = fetch_occurrence_snap(tx, &snap.task_id, &snap.occurrence_key)?;
            if occurrence_snap_semantically_eq(current.as_ref(), snap) {
                continue;
            }
            restore_occurrence_snap(tx, &device_id, alloc_hlc(), snap, now)?;
            restored_occurrence_count += 1;
        }
        for snap in &after.task_occurrences {
            if !before_occ_keys.contains(&(snap.task_id.as_str(), snap.occurrence_key.as_str())) {
                let hlc = alloc_hlc();
                tx.execute(
                    "UPDATE task_occurrences SET deleted_at = ?1, updated_at = ?2 WHERE task_id = ?3 AND occurrence_key = ?4",
                    params![hlc, now, snap.task_id, snap.occurrence_key],
                )?;
                let patch = json!({
                    "task_id": snap.task_id,
                    "occurrence_key": snap.occurrence_key,
                    "deleted_at": hlc,
                    "updated_at": now,
                })
                .to_string();
                FaroDb::record_sync_op(
                    tx,
                    &device_id,
                    hlc,
                    "task_occurrence",
                    &format!("{}:{}", snap.task_id, snap.occurrence_key),
                    &patch,
                )?;
                restored_occurrence_count += 1;
            }
        }

        // 7. Restore optional settings snapshots (synced emit sync_ops; local never do)
        if let Some(settings) = before.settings_before {
            if let Some(ref theme) = settings.theme {
                ThemeRepo::save_theme_in_tx(tx, &device_id, alloc_hlc(), theme, now)?;
            }
            if let Some(ref local) = settings.local_appearance {
                ThemeRepo::save_local_appearance_in_tx(tx, local, now)?;
            }
            if let Some(ref prefs) = settings.preferences {
                SettingsRepo::save_preferences_in_tx(tx, &device_id, alloc_hlc(), prefs, now)?;
            }
            if let Some(ref rem) = settings.reminder_settings {
                SettingsRepo::save_device_reminder_settings_in_tx(tx, rem, now)?;
            }
        }

        tx.execute(
            "UPDATE batch_undo_logs SET undone_at = ?1, updated_at = ?1 WHERE batch_id = ?2",
            params![now, resolved_id],
        )?;

        Ok(UndoSummary {
            batch_id: resolved_id,
            source,
            summary,
            restored_task_count,
            restored_occurrence_count,
            undone_at: now,
        })
    })
}

pub fn list_undo_history(db: &FaroDb, limit: u32) -> Result<Vec<BatchUndoEntry>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT batch_id, source, summary, undone_at, created_at, updated_at
         FROM batch_undo_logs
         WHERE deleted_at IS NULL
         ORDER BY created_at DESC, rowid DESC
         LIMIT ?1",
    )?;
    let rows = stmt
        .query_map([i64::from(limit)], |r| {
            Ok(BatchUndoEntry {
                batch_id: r.get(0)?,
                source: r.get(1)?,
                summary: r.get(2)?,
                undone_at: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn task_snap_semantically_eq(current: Option<&TaskRowSnap>, before: &TaskRowSnap) -> bool {
    let Some(c) = current else { return false };
    c.parent_task_id == before.parent_task_id
        && c.root_task_id == before.root_task_id
        && c.depth == before.depth
        && c.list_id == before.list_id
        && c.title == before.title
        && c.notes_md == before.notes_md
        && c.priority == before.priority
        && c.status == before.status
        && c.quadrant_override == before.quadrant_override
        && c.is_all_day == before.is_all_day
        && c.start_date == before.start_date
        && c.end_date == before.end_date
        && c.start_at == before.start_at
        && c.end_at == before.end_at
        && c.timezone == before.timezone
        && c.recurrence_rule_json == before.recurrence_rule_json
        && c.sort_order == before.sort_order
        && c.completed_at == before.completed_at
        && c.deleted_at == before.deleted_at
        && c.resistance_level == before.resistance_level
        && c.postpone_days == before.postpone_days
        && c.ice_broken == before.ice_broken
        && c.ice_broken_at == before.ice_broken_at
        && c.micro_step_0 == before.micro_step_0
        && c.prep_draft_md == before.prep_draft_md
        && c.waiting_reason == before.waiting_reason
        && c.reminder_message == before.reminder_message
}

fn tag_snap_semantically_eq(current: Option<&TagRowSnap>, before: &TagRowSnap) -> bool {
    let Some(c) = current else { return false };
    c.name == before.name && c.color == before.color && c.deleted_at == before.deleted_at
}

fn reminder_snap_semantically_eq(
    current: Option<&TaskReminderRowSnap>,
    before: &TaskReminderRowSnap,
) -> bool {
    let Some(c) = current else { return false };
    c.task_id == before.task_id
        && c.offset_minutes == before.offset_minutes
        && c.fixed_time == before.fixed_time
        && c.mode == before.mode
        && c.deleted_at == before.deleted_at
}

fn occurrence_snap_semantically_eq(
    current: Option<&TaskOccurrenceRowSnap>,
    before: &TaskOccurrenceRowSnap,
) -> bool {
    let Some(c) = current else { return false };
    c.status == before.status
        && c.completed_at == before.completed_at
        && c.override_start_date == before.override_start_date
        && c.override_start_at == before.override_start_at
        && c.override_end_at == before.override_end_at
        && c.subtask_snapshot_json == before.subtask_snapshot_json
        && c.deleted_at == before.deleted_at
}

fn restore_task_snap(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    snap: &TaskRowSnap,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO tasks (
            id, parent_task_id, root_task_id, depth, list_id, title, notes_md,
            priority, status, quadrant_override, is_all_day, start_date, end_date,
            start_at, end_at, timezone, recurrence_rule_json, sort_order,
            completed_at, created_at, updated_at, deleted_at,
            resistance_level, postpone_days, ice_broken, ice_broken_at,
            micro_step_0, prep_draft_md, waiting_reason, reminder_message
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7,
            ?8, ?9, ?10, ?11, ?12, ?13,
            ?14, ?15, ?16, ?17, ?18,
            ?19, ?20, ?21, ?22,
            ?23, ?24, ?25, ?26,
            ?27, ?28, ?29, ?30
        )
        ON CONFLICT(id) DO UPDATE SET
            parent_task_id = excluded.parent_task_id,
            root_task_id = excluded.root_task_id,
            depth = excluded.depth,
            list_id = excluded.list_id,
            title = excluded.title,
            notes_md = excluded.notes_md,
            priority = excluded.priority,
            status = excluded.status,
            quadrant_override = excluded.quadrant_override,
            is_all_day = excluded.is_all_day,
            start_date = excluded.start_date,
            end_date = excluded.end_date,
            start_at = excluded.start_at,
            end_at = excluded.end_at,
            timezone = excluded.timezone,
            recurrence_rule_json = excluded.recurrence_rule_json,
            sort_order = excluded.sort_order,
            completed_at = excluded.completed_at,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at,
            resistance_level = excluded.resistance_level,
            postpone_days = excluded.postpone_days,
            ice_broken = excluded.ice_broken,
            ice_broken_at = excluded.ice_broken_at,
            micro_step_0 = excluded.micro_step_0,
            prep_draft_md = excluded.prep_draft_md,
            waiting_reason = excluded.waiting_reason,
            reminder_message = excluded.reminder_message",
        params![
            snap.id,
            snap.parent_task_id,
            snap.root_task_id,
            snap.depth,
            snap.list_id,
            snap.title,
            snap.notes_md,
            snap.priority,
            snap.status,
            snap.quadrant_override,
            snap.is_all_day,
            snap.start_date,
            snap.end_date,
            snap.start_at,
            snap.end_at,
            snap.timezone,
            snap.recurrence_rule_json,
            snap.sort_order,
            snap.completed_at,
            snap.created_at,
            now,
            snap.deleted_at,
            snap.resistance_level,
            snap.postpone_days,
            snap.ice_broken,
            snap.ice_broken_at,
            snap.micro_step_0,
            snap.prep_draft_md,
            snap.waiting_reason,
            snap.reminder_message,
        ],
    )?;
    let patch = json!({
        "id": snap.id,
        "parent_task_id": snap.parent_task_id,
        "root_task_id": snap.root_task_id,
        "depth": snap.depth,
        "list_id": snap.list_id,
        "title": snap.title,
        "notes_md": snap.notes_md,
        "priority": snap.priority,
        "status": snap.status,
        "quadrant_override": snap.quadrant_override,
        "is_all_day": snap.is_all_day != 0,
        "start_date": snap.start_date,
        "end_date": snap.end_date,
        "start_at": snap.start_at,
        "end_at": snap.end_at,
        "timezone": snap.timezone,
        "recurrence_rule_json": snap.recurrence_rule_json,
        "sort_order": snap.sort_order,
        "completed_at": snap.completed_at,
        "updated_at": now,
        "deleted_at": snap.deleted_at,
        "resistance_level": snap.resistance_level,
        "postpone_days": snap.postpone_days,
        "ice_broken": snap.ice_broken != 0,
        "ice_broken_at": snap.ice_broken_at,
        "micro_step_0": snap.micro_step_0,
        "prep_draft_md": snap.prep_draft_md,
        "waiting_reason": snap.waiting_reason,
        "reminder_message": snap.reminder_message,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "task", &snap.id, &patch)?;
    Ok(())
}

fn restore_tag_snap(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    snap: &TagRowSnap,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO tags (id, name, color, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
            name = excluded.name,
            color = excluded.color,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at",
        params![snap.id, snap.name, snap.color, snap.created_at, now, snap.deleted_at],
    )?;
    let patch = json!({
        "id": snap.id,
        "name": snap.name,
        "color": snap.color,
        "updated_at": now,
        "deleted_at": snap.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "tag", &snap.id, &patch)?;
    Ok(())
}

fn restore_task_tag_snap(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    snap: &TaskTagRowSnap,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO task_tags (task_id, tag_id, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(task_id, tag_id) DO UPDATE SET
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at",
        params![snap.task_id, snap.tag_id, snap.created_at, now, snap.deleted_at],
    )?;
    let patch = json!({
        "task_id": snap.task_id,
        "tag_id": snap.tag_id,
        "updated_at": now,
        "deleted_at": snap.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(
        tx,
        device_id,
        hlc,
        "task_tag",
        &format!("{}:{}", snap.task_id, snap.tag_id),
        &patch,
    )?;
    Ok(())
}

fn restore_reminder_snap(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    snap: &TaskReminderRowSnap,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO task_reminders (
            id, task_id, offset_minutes, fixed_time, mode, created_at, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
        ON CONFLICT(id) DO UPDATE SET
            task_id = excluded.task_id,
            offset_minutes = excluded.offset_minutes,
            fixed_time = excluded.fixed_time,
            mode = excluded.mode,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at",
        params![
            snap.id,
            snap.task_id,
            snap.offset_minutes,
            snap.fixed_time,
            snap.mode,
            snap.created_at,
            now,
            snap.deleted_at,
        ],
    )?;
    let patch = json!({
        "id": snap.id,
        "task_id": snap.task_id,
        "offset_minutes": snap.offset_minutes,
        "fixed_time": snap.fixed_time,
        "mode": snap.mode,
        "updated_at": now,
        "deleted_at": snap.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "task_reminder", &snap.id, &patch)?;
    Ok(())
}

fn restore_occurrence_snap(
    tx: &Transaction<'_>,
    device_id: &str,
    hlc: i64,
    snap: &TaskOccurrenceRowSnap,
    now: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO task_occurrences (
            task_id, occurrence_key, status, completed_at,
            override_start_date, override_start_at, override_end_at,
            subtask_snapshot_json, created_at, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        ON CONFLICT(task_id, occurrence_key) DO UPDATE SET
            status = excluded.status,
            completed_at = excluded.completed_at,
            override_start_date = excluded.override_start_date,
            override_start_at = excluded.override_start_at,
            override_end_at = excluded.override_end_at,
            subtask_snapshot_json = excluded.subtask_snapshot_json,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at",
        params![
            snap.task_id,
            snap.occurrence_key,
            snap.status,
            snap.completed_at,
            snap.override_start_date,
            snap.override_start_at,
            snap.override_end_at,
            snap.subtask_snapshot_json,
            snap.created_at,
            now,
            snap.deleted_at,
        ],
    )?;
    let patch = json!({
        "task_id": snap.task_id,
        "occurrence_key": snap.occurrence_key,
        "status": snap.status,
        "completed_at": snap.completed_at,
        "override_start_date": snap.override_start_date,
        "override_start_at": snap.override_start_at,
        "override_end_at": snap.override_end_at,
        "subtask_snapshot_json": snap.subtask_snapshot_json,
        "updated_at": now,
        "deleted_at": snap.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(
        tx,
        device_id,
        hlc,
        "task_occurrence",
        &format!("{}:{}", snap.task_id, snap.occurrence_key),
        &patch,
    )?;
    Ok(())
}

fn load_subtree_ids(tx: &Transaction<'_>, root_id: &str) -> Result<Vec<String>> {
    let mut stmt = tx.prepare(
        "WITH RECURSIVE subtree(id) AS (
            SELECT id FROM tasks WHERE id = ?1
            UNION
            SELECT t.id FROM tasks t
            JOIN subtree s ON t.parent_task_id = s.id
        )
        SELECT id FROM subtree",
    )?;
    let ids = stmt
        .query_map([root_id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ids)
}

fn fetch_task_snap(tx: &Transaction<'_>, id: &str) -> Result<Option<TaskRowSnap>> {
    tx.query_row(
        "SELECT id, parent_task_id, root_task_id, depth, list_id, title, notes_md,
                priority, status, quadrant_override, is_all_day, start_date, end_date,
                start_at, end_at, timezone, recurrence_rule_json, sort_order,
                completed_at, created_at, updated_at, deleted_at,
                resistance_level, postpone_days, ice_broken, ice_broken_at,
                micro_step_0, prep_draft_md, waiting_reason, reminder_message
         FROM tasks WHERE id = ?1",
        [id],
        |r| {
            Ok(TaskRowSnap {
                id: r.get(0)?,
                parent_task_id: r.get(1)?,
                root_task_id: r.get(2)?,
                depth: r.get(3)?,
                list_id: r.get(4)?,
                title: r.get(5)?,
                notes_md: r.get(6)?,
                priority: r.get(7)?,
                status: r.get(8)?,
                quadrant_override: r.get(9)?,
                is_all_day: r.get(10)?,
                start_date: r.get(11)?,
                end_date: r.get(12)?,
                start_at: r.get(13)?,
                end_at: r.get(14)?,
                timezone: r.get(15)?,
                recurrence_rule_json: r.get(16)?,
                sort_order: r.get(17)?,
                completed_at: r.get(18)?,
                created_at: r.get(19)?,
                updated_at: r.get(20)?,
                deleted_at: r.get(21)?,
                resistance_level: r.get(22)?,
                postpone_days: r.get(23)?,
                ice_broken: r.get(24)?,
                ice_broken_at: r.get(25)?,
                micro_step_0: r.get(26)?,
                prep_draft_md: r.get(27)?,
                waiting_reason: r.get(28)?,
                reminder_message: r.get(29)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

fn fetch_tag_snap_by_id(tx: &Transaction<'_>, id: &str) -> Result<Option<TagRowSnap>> {
    tx.query_row(
        "SELECT id, name, color, created_at, updated_at, deleted_at FROM tags WHERE id = ?1",
        [id],
        |r| {
            Ok(TagRowSnap {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
                deleted_at: r.get(5)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

fn fetch_tag_snaps_by_name(tx: &Transaction<'_>, name: &str) -> Result<Vec<TagRowSnap>> {
    let mut stmt = tx.prepare(
        "SELECT id, name, color, created_at, updated_at, deleted_at FROM tags WHERE name = ?1",
    )?;
    let rows = stmt
        .query_map([name], |r| {
            Ok(TagRowSnap {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
                deleted_at: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn fetch_task_tag_snap(
    tx: &Transaction<'_>,
    task_id: &str,
    tag_id: &str,
) -> Result<Option<TaskTagRowSnap>> {
    tx.query_row(
        "SELECT task_id, tag_id, created_at, updated_at, deleted_at
         FROM task_tags WHERE task_id = ?1 AND tag_id = ?2",
        params![task_id, tag_id],
        |r| {
            Ok(TaskTagRowSnap {
                task_id: r.get(0)?,
                tag_id: r.get(1)?,
                created_at: r.get(2)?,
                updated_at: r.get(3)?,
                deleted_at: r.get(4)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

fn fetch_task_tag_snaps_for_task(
    tx: &Transaction<'_>,
    task_id: &str,
) -> Result<Vec<TaskTagRowSnap>> {
    let mut stmt = tx.prepare(
        "SELECT task_id, tag_id, created_at, updated_at, deleted_at
         FROM task_tags WHERE task_id = ?1",
    )?;
    let rows = stmt
        .query_map([task_id], |r| {
            Ok(TaskTagRowSnap {
                task_id: r.get(0)?,
                tag_id: r.get(1)?,
                created_at: r.get(2)?,
                updated_at: r.get(3)?,
                deleted_at: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn fetch_reminder_snap_by_id(
    tx: &Transaction<'_>,
    id: &str,
) -> Result<Option<TaskReminderRowSnap>> {
    tx.query_row(
        "SELECT id, task_id, offset_minutes, fixed_time, mode, created_at, updated_at, deleted_at
         FROM task_reminders WHERE id = ?1",
        [id],
        |r| {
            Ok(TaskReminderRowSnap {
                id: r.get(0)?,
                task_id: r.get(1)?,
                offset_minutes: r.get(2)?,
                fixed_time: r.get(3)?,
                mode: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
                deleted_at: r.get(7)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

fn fetch_reminder_snaps_for_task(
    tx: &Transaction<'_>,
    task_id: &str,
) -> Result<Vec<TaskReminderRowSnap>> {
    let mut stmt = tx.prepare(
        "SELECT id, task_id, offset_minutes, fixed_time, mode, created_at, updated_at, deleted_at
         FROM task_reminders WHERE task_id = ?1",
    )?;
    let rows = stmt
        .query_map([task_id], |r| {
            Ok(TaskReminderRowSnap {
                id: r.get(0)?,
                task_id: r.get(1)?,
                offset_minutes: r.get(2)?,
                fixed_time: r.get(3)?,
                mode: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
                deleted_at: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn fetch_occurrence_snap(
    tx: &Transaction<'_>,
    task_id: &str,
    occurrence_key: &str,
) -> Result<Option<TaskOccurrenceRowSnap>> {
    tx.query_row(
        "SELECT task_id, occurrence_key, status, completed_at,
                override_start_date, override_start_at, override_end_at,
                subtask_snapshot_json, created_at, updated_at, deleted_at
         FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = ?2",
        params![task_id, occurrence_key],
        |r| {
            Ok(TaskOccurrenceRowSnap {
                task_id: r.get(0)?,
                occurrence_key: r.get(1)?,
                status: r.get(2)?,
                completed_at: r.get(3)?,
                override_start_date: r.get(4)?,
                override_start_at: r.get(5)?,
                override_end_at: r.get(6)?,
                subtask_snapshot_json: r.get(7)?,
                created_at: r.get(8)?,
                updated_at: r.get(9)?,
                deleted_at: r.get(10)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recurrence::RecurrenceRule;
    use crate::TaskFilter;

    #[test]
    fn batch_done_without_occurrence_key_completes_occurrence_and_keeps_recurring_master_todo() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let recurring = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Daily Review".into(),
                start_date: Some("2026-12-25".into()),
                is_all_day: true,
                timezone: Some("Asia/Shanghai".into()),
                recurrence_rule_json: Some(
                    RecurrenceRule::Daily { interval: 1 }.to_json().unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();

        let res = execute_batch(
            &db,
            vec![BatchOp::Done {
                id: recurring.id.clone(),
                occurrence_key: None,
            }],
            "cli",
            "complete recurring without key",
            false,
            false,
            "Asia/Shanghai",
            &cal,
        )
        .unwrap();
        assert!(res.batch_id.is_some());

        let master = TaskRepo::get(&db, &recurring.id).unwrap();
        assert_eq!(master.status, TaskStatus::Todo);
        assert!(master.completed_at.is_none());

        let occ_count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM task_occurrences WHERE task_id = ?1 AND status = 'done' AND deleted_at IS NULL",
                [recurring.id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(occ_count, 1);

        // Undoing the batch restores the occurrence cleanly while keeping master todo.
        undo_batch(&db, res.batch_id.as_deref()).unwrap();
        let occ_after_undo: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM task_occurrences WHERE task_id = ?1 AND status = 'done' AND deleted_at IS NULL",
                [recurring.id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(occ_after_undo, 0);
        assert_eq!(
            TaskRepo::get(&db, &recurring.id).unwrap().status,
            TaskStatus::Todo
        );

        // Unanchored recurring task without occurrence_key returns Validation error.
        let unanchored = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "No Start Date".into(),
                recurrence_rule_json: Some(
                    RecurrenceRule::Daily { interval: 1 }.to_json().unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let err = execute_batch(
            &db,
            vec![BatchOp::Done {
                id: unanchored.id.clone(),
                occurrence_key: None,
            }],
            "cli",
            "unanchored done",
            false,
            false,
            "Asia/Shanghai",
            &cal,
        )
        .unwrap_err();
        assert!(matches!(err, FaroError::Validation(_)));
        assert_eq!(TaskRepo::list(&db, TaskFilter::all()).unwrap().len(), 2);
    }

    #[test]
    fn settings_undo_batch_restores_theme_prefs_and_local_settings() {
        use crate::planning::PlanningEngine;
        use crate::reminders::DeviceReminderPolicy;
        use crate::settings::{AppPreferences, DeviceReminderSettings, SettingsRepo};
        use crate::theme::{LocalAppearanceConfig, ThemeConfig, ThemeRepo};

        let db = FaroDb::open_in_memory().unwrap();
        let before_theme = ThemeRepo::load_theme(&db).unwrap();
        let before_local = ThemeRepo::load_local_appearance(&db).unwrap();
        let before_prefs = SettingsRepo::load_preferences(&db).unwrap();
        let before_rem = SettingsRepo::load_device_reminder_settings(&db).unwrap();

        let batch_id = PlanningEngine::record_settings_undo_batch(
            &db,
            "mcp",
            "adjust settings",
            Some(before_theme.clone()),
            Some(before_local.clone()),
            Some(before_prefs.clone()),
            Some(before_rem.clone()),
        )
        .unwrap();

        ThemeRepo::save_theme(&db, &ThemeConfig::from_preset("obsidian-dark").unwrap()).unwrap();
        ThemeRepo::save_local_appearance(
            &db,
            &LocalAppearanceConfig {
                background_blur_px: 42.0,
                ..LocalAppearanceConfig::default()
            },
        )
        .unwrap();
        SettingsRepo::save_preferences(
            &db,
            &AppPreferences {
                default_focus_minutes: 50,
                ..AppPreferences::default()
            },
        )
        .unwrap();
        SettingsRepo::save_device_reminder_settings(
            &db,
            &DeviceReminderSettings {
                policy: DeviceReminderPolicy::Silent,
                ..DeviceReminderSettings::default()
            },
        )
        .unwrap();

        let sync_before_undo: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();

        undo_batch(&db, Some(&batch_id)).unwrap();
        assert_eq!(ThemeRepo::load_theme(&db).unwrap(), before_theme);
        assert_eq!(ThemeRepo::load_local_appearance(&db).unwrap(), before_local);
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap(), before_prefs);
        assert_eq!(
            SettingsRepo::load_device_reminder_settings(&db).unwrap(),
            before_rem
        );

        let sync_meta_ids: Vec<String> = {
            let conn = db.conn();
            let mut stmt = conn
                .prepare("SELECT entity_id FROM sync_ops WHERE entity_type = 'app_meta'")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        };
        assert!(!sync_meta_ids.iter().any(|id| id == "local_appearance_config"));
        assert!(!sync_meta_ids.iter().any(|id| id == "device_reminder_settings"));
        assert!(!sync_meta_ids.iter().any(|id| id == "device_reminder_policy"));
        let sync_after_undo: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_after_undo, sync_before_undo + 2);
    }
}
