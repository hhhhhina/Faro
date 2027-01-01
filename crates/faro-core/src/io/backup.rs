use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::io::strip_utf8_bom;
use crate::models::{Priority, Quadrant, ReminderMode, ResistanceLevel, TaskStatus};
use crate::recurrence::{parse_date_strict, OccurrenceStatus, RecurrenceRule};
use crate::repo::{FocusMode, HabitFrequency, HabitSection};
use crate::settings::{AppPreferences, APP_PREFERENCES_META_KEY, MAX_REMINDER_MESSAGE_CHARS};
use crate::theme::{ThemeConfig, THEME_CONFIG_META_KEY};

pub const BACKUP_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupRestoreMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRestoreSummary {
    pub folders: usize,
    pub lists: usize,
    pub tasks: usize,
    pub habits: usize,
    pub habit_logs: usize,
    pub focus_sessions: usize,
    pub theme_restored: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupPayload {
    schema_version: u32,
    exported_at_ms: i64,
    #[serde(default)]
    folders: Vec<FolderRow>,
    #[serde(default)]
    lists: Vec<ListRow>,
    #[serde(default)]
    tasks: Vec<TaskRow>,
    #[serde(default)]
    tags: Vec<TagRow>,
    #[serde(default)]
    task_tags: Vec<TaskTagRow>,
    #[serde(default)]
    task_reminders: Vec<TaskReminderRow>,
    #[serde(default)]
    task_occurrences: Vec<TaskOccurrenceRow>,
    #[serde(default)]
    habits: Vec<HabitRow>,
    #[serde(default)]
    habit_logs: Vec<HabitLogRow>,
    #[serde(default)]
    focus_sessions: Vec<FocusSessionRow>,
    #[serde(default)]
    theme_config: Option<ThemeConfig>,
    #[serde(default)]
    app_preferences: Option<AppPreferences>,
    #[serde(default)]
    brain_dump_queue: Vec<BrainDumpRow>,
    #[serde(default)]
    ai_proposals: Vec<AiProposalRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BrainDumpRow {
    id: String, raw_text: String, source: String, kind: String, status: String,
    #[serde(default)] context_json: Option<String>,
    #[serde(default)] result_summary: Option<String>,
    #[serde(default)] batch_id: Option<String>,
    #[serde(default)] result_task_ids_json: Option<String>,
    created_at: i64,
    #[serde(default)] claimed_at: Option<i64>,
    #[serde(default)] done_at: Option<i64>,
    updated_at: i64,
    #[serde(default)] deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AiProposalRow {
    id: String,
    #[serde(default)] request_id: Option<String>,
    tool: String, args_json: String, summary: String,
    #[serde(default)] expected_state_json: Option<String>,
    status: String,
    #[serde(default)] stale_reason: Option<String>,
    created_at: i64,
    #[serde(default)] decided_at: Option<i64>,
    #[serde(default)] batch_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FolderRow {
    id: String,
    name: String,
    sort_order: i64,
    is_collapsed: bool,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ListRow {
    id: String,
    folder_id: Option<String>,
    name: String,
    color: Option<String>,
    icon: Option<String>,
    sort_order: i64,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

fn default_backup_resistance_level() -> String {
    "l1".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TaskRow {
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
    is_all_day: bool,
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
    #[serde(default = "default_backup_resistance_level")]
    resistance_level: String,
    #[serde(default)]
    postpone_days: i64,
    #[serde(default)]
    ice_broken: bool,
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
    #[serde(default)]
    reward_points: Option<i64>,
    #[serde(default)]
    estimated_minutes: Option<i64>,
    #[serde(default)]
    failed_at: Option<i64>,
    #[serde(default)]
    completion_outcome: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TagRow {
    id: String,
    name: String,
    color: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TaskTagRow {
    task_id: String,
    tag_id: String,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TaskReminderRow {
    id: String,
    task_id: String,
    offset_minutes: Option<i64>,
    fixed_time: Option<String>,
    mode: String,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TaskOccurrenceRow {
    task_id: String,
    occurrence_key: String,
    status: String,
    completed_at: Option<i64>,
    override_start_date: Option<String>,
    override_start_at: Option<i64>,
    override_end_at: Option<i64>,
    subtask_snapshot_json: Option<String>,
    #[serde(default)]
    failed_at: Option<i64>,
    #[serde(default)]
    completion_outcome: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HabitRow {
    id: String,
    name: String,
    section: String,
    frequency_json: String,
    target_count: i64,
    color: Option<String>,
    icon: Option<String>,
    reminder_time: Option<String>,
    sort_order: i64,
    is_archived: bool,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HabitLogRow {
    habit_id: String,
    log_date: String,
    count: i64,
    completed: bool,
    note: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FocusSessionRow {
    id: String,
    task_id: Option<String>,
    title: String,
    mode: String,
    started_at: i64,
    ended_at: Option<i64>,
    duration_sec: Option<i64>,
    note: Option<String>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
}

pub fn export_full_backup_json(db: &FaroDb) -> Result<String> {
    let conn = db.conn();

    let folders = {
        let mut stmt = conn.prepare(
            "SELECT id, name, sort_order, is_collapsed, created_at, updated_at, deleted_at
             FROM list_folders
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(FolderRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    sort_order: r.get(2)?,
                    is_collapsed: r.get::<_, i64>(3)? != 0,
                    created_at: r.get(4)?,
                    updated_at: r.get(5)?,
                    deleted_at: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let lists = {
        let mut stmt = conn.prepare(
            "SELECT id, folder_id, name, color, icon, sort_order, created_at, updated_at, deleted_at
             FROM lists
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ListRow {
                    id: r.get(0)?,
                    folder_id: r.get(1)?,
                    name: r.get(2)?,
                    color: r.get(3)?,
                    icon: r.get(4)?,
                    sort_order: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                    deleted_at: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let tasks = {
        let mut stmt = conn.prepare(
            "SELECT id, parent_task_id, root_task_id, depth, list_id, title, notes_md,
                    priority, status, quadrant_override, is_all_day, start_date, end_date,
                    start_at, end_at, timezone, recurrence_rule_json, sort_order,
                    completed_at, created_at, updated_at, deleted_at,
                    resistance_level, postpone_days, ice_broken, ice_broken_at,
                    micro_step_0, prep_draft_md, waiting_reason, reminder_message,
                    reward_points, estimated_minutes, failed_at, completion_outcome
             FROM tasks
             ORDER BY depth ASC, sort_order ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TaskRow {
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
                    is_all_day: r.get::<_, i64>(10)? != 0,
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
                    ice_broken: r.get::<_, i64>(24)? != 0,
                    ice_broken_at: r.get(25)?,
                    micro_step_0: r.get(26)?,
                    prep_draft_md: r.get(27)?,
                    waiting_reason: r.get(28)?,
                    reminder_message: r.get(29)?,
                    reward_points: r.get(30)?,
                    estimated_minutes: r.get(31)?,
                    failed_at: r.get(32)?,
                    completion_outcome: r.get(33)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let tags = {
        let mut stmt = conn.prepare(
            "SELECT id, name, color, created_at, updated_at, deleted_at
             FROM tags
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TagRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    color: r.get(2)?,
                    created_at: r.get(3)?,
                    updated_at: r.get(4)?,
                    deleted_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let task_tags = {
        let mut stmt = conn.prepare(
            "SELECT task_id, tag_id, created_at, updated_at, deleted_at
             FROM task_tags
             ORDER BY task_id ASC, tag_id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TaskTagRow {
                    task_id: r.get(0)?,
                    tag_id: r.get(1)?,
                    created_at: r.get(2)?,
                    updated_at: r.get(3)?,
                    deleted_at: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let task_reminders = {
        let mut stmt = conn.prepare(
            "SELECT id, task_id, offset_minutes, fixed_time, mode, created_at, updated_at, deleted_at
             FROM task_reminders
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TaskReminderRow {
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
        rows
    };

    let task_occurrences = {
        let mut stmt = conn.prepare(
            "SELECT task_id, occurrence_key, status, completed_at,
                    override_start_date, override_start_at, override_end_at,
                    subtask_snapshot_json, created_at, updated_at, deleted_at, failed_at, completion_outcome
             FROM task_occurrences
             ORDER BY task_id ASC, occurrence_key ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TaskOccurrenceRow {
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
                    failed_at: r.get(11)?,
                    completion_outcome: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let habits = {
        let mut stmt = conn.prepare(
            "SELECT id, name, section, frequency_json, target_count, color, icon,
                    reminder_time, sort_order, is_archived, created_at, updated_at, deleted_at
             FROM habits
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(HabitRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    section: r.get(2)?,
                    frequency_json: r.get(3)?,
                    target_count: r.get(4)?,
                    color: r.get(5)?,
                    icon: r.get(6)?,
                    reminder_time: r.get(7)?,
                    sort_order: r.get(8)?,
                    is_archived: r.get::<_, i64>(9)? != 0,
                    created_at: r.get(10)?,
                    updated_at: r.get(11)?,
                    deleted_at: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let habit_logs = {
        let mut stmt = conn.prepare(
            "SELECT habit_id, log_date, count, completed, note, created_at, updated_at, deleted_at
             FROM habit_logs
             ORDER BY habit_id ASC, log_date ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(HabitLogRow {
                    habit_id: r.get(0)?,
                    log_date: r.get(1)?,
                    count: r.get(2)?,
                    completed: r.get::<_, i64>(3)? != 0,
                    note: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                    deleted_at: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let focus_sessions = {
        let mut stmt = conn.prepare(
            "SELECT id, task_id, title, mode, started_at, ended_at, duration_sec, note,
                    created_at, updated_at, deleted_at
             FROM focus_sessions
             ORDER BY started_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(FocusSessionRow {
                    id: r.get(0)?,
                    task_id: r.get(1)?,
                    title: r.get(2)?,
                    mode: r.get(3)?,
                    started_at: r.get(4)?,
                    ended_at: r.get(5)?,
                    duration_sec: r.get(6)?,
                    note: r.get(7)?,
                    created_at: r.get(8)?,
                    updated_at: r.get(9)?,
                    deleted_at: r.get(10)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    let raw_theme: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
            [THEME_CONFIG_META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    let theme_config = raw_theme
        .map(|raw| {
            serde_json::from_str::<ThemeConfig>(&raw)
                .map_err(|e| FaroError::Validation(format!("corrupt theme_config metadata: {e}")))?
                .normalized()
        })
        .transpose()?;

    let raw_prefs: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
            [APP_PREFERENCES_META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    let app_preferences = raw_prefs
        .map(|raw| {
            serde_json::from_str::<AppPreferences>(&raw)
                .map_err(|e| {
                    FaroError::Validation(format!("corrupt app_preferences metadata: {e}"))
                })?
                .normalized()
        })
        .transpose()?;

    let payload = BackupPayload {
        schema_version: BACKUP_SCHEMA_VERSION,
        exported_at_ms: Utc::now().timestamp_millis(),
        folders,
        lists,
        tasks,
        tags,
        task_tags,
        task_reminders,
        task_occurrences,
        brain_dump_queue: {
            let mut st = conn.prepare("SELECT id,raw_text,source,kind,status,context_json,result_summary,batch_id,result_task_ids_json,created_at,claimed_at,done_at,updated_at,deleted_at FROM brain_dump_queue ORDER BY created_at ASC,id ASC")?;
            let rows = st.query_map([], |r| Ok(BrainDumpRow { id:r.get(0)?,raw_text:r.get(1)?,source:r.get(2)?,kind:r.get(3)?,status:r.get(4)?,context_json:r.get(5)?,result_summary:r.get(6)?,batch_id:r.get(7)?,result_task_ids_json:r.get(8)?,created_at:r.get(9)?,claimed_at:r.get(10)?,done_at:r.get(11)?,updated_at:r.get(12)?,deleted_at:r.get(13)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        },
        ai_proposals: {
            let mut st = conn.prepare("SELECT id,request_id,tool,args_json,summary,expected_state_json,status,stale_reason,created_at,decided_at,batch_id FROM ai_proposals ORDER BY created_at ASC,id ASC")?;
            let rows = st.query_map([], |r| Ok(AiProposalRow { id:r.get(0)?,request_id:r.get(1)?,tool:r.get(2)?,args_json:r.get(3)?,summary:r.get(4)?,expected_state_json:r.get(5)?,status:r.get(6)?,stale_reason:r.get(7)?,created_at:r.get(8)?,decided_at:r.get(9)?,batch_id:r.get(10)? }))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        },
        habits,
        habit_logs,
        focus_sessions,
        theme_config,
        app_preferences,
    };

    serde_json::to_string_pretty(&payload)
        .map_err(|e| FaroError::Validation(format!("failed to serialize backup JSON: {e}")))
}

pub fn import_full_backup_json(
    db: &FaroDb,
    raw_json: &str,
    mode: BackupRestoreMode,
) -> Result<BackupRestoreSummary> {
    let payload: BackupPayload = serde_json::from_str(strip_utf8_bom(raw_json))
        .map_err(|e| FaroError::Validation(format!("invalid backup JSON: {e}")))?;

    let ordered_task_indices = validate_backup(&payload)?;
    let normalized_theme = payload
        .theme_config
        .as_ref()
        .map(ThemeConfig::normalized)
        .transpose()?;
    let normalized_prefs = payload
        .app_preferences
        .as_ref()
        .map(AppPreferences::normalized)
        .transpose()?;

    if mode == BackupRestoreMode::Replace {
        if let Some(db_path) = db.db_path() {
            let backup_dir = db_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.join("backups"))
                .unwrap_or_else(|| PathBuf::from("backups"));
            std::fs::create_dir_all(&backup_dir)?;
            let name = format!("faro-pre-replace-{}-{}.json", Utc::now().format("%Y%m%dT%H%M%SZ"), uuid::Uuid::now_v7());
            let snap = export_full_backup_json(db)?;
            write_atomic_synced(&backup_dir.join(name), snap.as_bytes())?;
        }
    }

    let now = Utc::now().timestamp_millis();
    let device_id = db.device_id().to_string();

    db.with_immediate_tx(|tx| {
        validate_backup_refs_in_tx(tx, &payload, mode)?;

        let mut next_hlc = db.peek_next_hlc();
        let mut used_hlc = false;
        let mut alloc_hlc = || {
            let h = next_hlc;
            next_hlc = next_hlc.saturating_add(1);
            used_hlc = true;
            h
        };

        if mode == BackupRestoreMode::Replace {
            clear_synced_tables(
                tx,
                &device_id,
                &mut alloc_hlc,
                normalized_theme.is_none(),
                normalized_prefs.is_none(),
            )?;
            if !payload.brain_dump_queue.is_empty() || !payload.ai_proposals.is_empty() {
                tx.execute("DELETE FROM ai_proposals", [])?;
                tx.execute("DELETE FROM brain_dump_queue", [])?;
            }
        }

        let mut summary = BackupRestoreSummary {
            folders: 0,
            lists: 0,
            tasks: 0,
            habits: 0,
            habit_logs: 0,
            focus_sessions: 0,
            theme_restored: false,
        };

        for row in &payload.folders {
            if upsert_folder(tx, &device_id, &mut alloc_hlc, row, mode)? {
                summary.folders += 1;
            }
        }
        for row in &payload.lists {
            if upsert_list(tx, &device_id, &mut alloc_hlc, row, mode)? {
                summary.lists += 1;
            }
        }
        for idx in ordered_task_indices {
            let row = &payload.tasks[idx];
            if upsert_task(tx, &device_id, &mut alloc_hlc, row, mode)? {
                summary.tasks += 1;
            }
        }

        let mut tag_id_remap: HashMap<String, String> = HashMap::new();
        for row in &payload.tags {
            upsert_tag(tx, &device_id, &mut alloc_hlc, row, mode, &mut tag_id_remap)?;
        }
        for row in &payload.task_tags {
            let mapped_tag_id = tag_id_remap
                .get(&row.tag_id)
                .map(String::as_str)
                .unwrap_or(&row.tag_id);
            upsert_task_tag(tx, &device_id, &mut alloc_hlc, row, mapped_tag_id, mode)?;
        }
        for row in &payload.task_reminders {
            upsert_task_reminder(tx, &device_id, &mut alloc_hlc, row, mode)?;
        }
        for row in &payload.task_occurrences {
            upsert_task_occurrence(tx, &device_id, &mut alloc_hlc, row, mode)?;
        }
        for row in &payload.habits {
            if upsert_habit(tx, &device_id, &mut alloc_hlc, row, mode)? {
                summary.habits += 1;
            }
        }
        for row in &payload.habit_logs {
            if upsert_habit_log(tx, &device_id, &mut alloc_hlc, row, mode)? {
                summary.habit_logs += 1;
            }
        }
        for row in &payload.focus_sessions {
            if upsert_focus_session(tx, &device_id, &mut alloc_hlc, row, mode)? {
                summary.focus_sessions += 1;
            }
        }
        let verb = if mode == BackupRestoreMode::Replace { "INSERT OR REPLACE" } else { "INSERT OR IGNORE" };
        let bd_sql = format!("{verb} INTO brain_dump_queue (id,raw_text,source,kind,status,context_json,result_summary,batch_id,result_task_ids_json,created_at,claimed_at,done_at,updated_at,deleted_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)");
        for r in &payload.brain_dump_queue {
            tx.execute(&bd_sql, params![r.id,r.raw_text,r.source,r.kind,r.status,r.context_json,r.result_summary,r.batch_id,r.result_task_ids_json,r.created_at,r.claimed_at,r.done_at,r.updated_at,r.deleted_at])?;
        }
        let ap_sql = format!("{verb} INTO ai_proposals (id,request_id,tool,args_json,summary,expected_state_json,status,stale_reason,created_at,decided_at,batch_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)");
        for r in &payload.ai_proposals {
            tx.execute(&ap_sql, params![r.id,r.request_id,r.tool,r.args_json,r.summary,r.expected_state_json,r.status,r.stale_reason,r.created_at,r.decided_at,r.batch_id])?;
        }

        if let Some(theme) = normalized_theme {
            let serialized = serde_json::to_string(&theme).map_err(|e| {
                FaroError::Validation(format!("failed to serialize theme_config: {e}"))
            })?;
            let hlc = alloc_hlc();
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![THEME_CONFIG_META_KEY, serialized, now],
            )?;
            let patch = json!({
                "key": THEME_CONFIG_META_KEY,
                "value": serialized,
                "updated_at": now,
                "deleted_at": serde_json::Value::Null,
            })
            .to_string();
            FaroDb::record_sync_op(
                tx,
                &device_id,
                hlc,
                "app_meta",
                THEME_CONFIG_META_KEY,
                &patch,
            )?;
            summary.theme_restored = true;
        }

        if let Some(prefs) = normalized_prefs {
            let hlc = alloc_hlc();
            crate::settings::SettingsRepo::save_preferences_in_tx(
                tx,
                &device_id,
                hlc,
                &prefs,
                now,
            )?;
        }

        if used_hlc {
            db.commit_hlc(next_hlc - 1);
        }
        Ok(summary)
    })
}

fn validate_backup(payload: &BackupPayload) -> Result<Vec<usize>> {
    if payload.schema_version != BACKUP_SCHEMA_VERSION {
        return Err(FaroError::Validation(format!(
            "unsupported backup schema_version {}, expected {}",
            payload.schema_version, BACKUP_SCHEMA_VERSION
        )));
    }
    for task in &payload.tasks {
        if task.title.trim().is_empty() {
            return Err(FaroError::Validation(format!(
                "backup task '{}' has empty title",
                task.id
            )));
        }
        Priority::from_i64(task.priority)?;
        TaskStatus::parse(&task.status)?;
        ResistanceLevel::parse(&task.resistance_level)?;
        if task.postpone_days < 0 {
            return Err(FaroError::Validation(format!(
                "backup task '{}' has negative postpone_days",
                task.id
            )));
        }
        if let Some(msg) = task.reminder_message.as_deref() {
            if msg.chars().count() > MAX_REMINDER_MESSAGE_CHARS {
                return Err(FaroError::Validation(format!(
                    "backup task '{}' reminder_message exceeds {MAX_REMINDER_MESSAGE_CHARS} chars",
                    task.id
                )));
            }
        }
        if let Some(q) = task.quadrant_override {
            Quadrant::from_i64(q)?;
        }
        if let Some(sd) = task.start_date.as_deref() {
            parse_date_strict("start_date", sd)?;
        }
        if let Some(ed) = task.end_date.as_deref() {
            parse_date_strict("end_date", ed)?;
        }
        if let Some(raw_rule) = task.recurrence_rule_json.as_deref() {
            RecurrenceRule::from_json(raw_rule)?;
        }
    }
    for rem in &payload.task_reminders {
        ReminderMode::parse(&rem.mode)?;
    }
    for occ in &payload.task_occurrences {
        OccurrenceStatus::parse(&occ.status)?;
    }
    for habit in &payload.habits {
        if habit.name.trim().is_empty() {
            return Err(FaroError::Validation(format!(
                "backup habit '{}' has empty name",
                habit.id
            )));
        }
        HabitSection::parse(&habit.section)?;
        HabitFrequency::from_json(&habit.frequency_json)?;
        if habit.target_count < 1 {
            return Err(FaroError::Validation(format!(
                "backup habit '{}' target_count must be >= 1",
                habit.id
            )));
        }
    }
    for log in &payload.habit_logs {
        parse_date_strict("log_date", &log.log_date)?;
        if log.count < 0 {
            return Err(FaroError::Validation(format!(
                "backup habit_log '{}:{}' count cannot be negative",
                log.habit_id, log.log_date
            )));
        }
    }
    for session in &payload.focus_sessions {
        FocusMode::parse(&session.mode)?;
    }
    topo_sort_tasks(&payload.tasks)
}

fn topo_sort_tasks(tasks: &[TaskRow]) -> Result<Vec<usize>> {
    let mut by_id = HashMap::with_capacity(tasks.len());
    for (idx, task) in tasks.iter().enumerate() {
        if by_id.insert(task.id.as_str(), idx).is_some() {
            return Err(FaroError::Validation(format!(
                "duplicate task id '{}' in backup",
                task.id
            )));
        }
    }
    let mut state = vec![0u8; tasks.len()]; // 0 = unvisited, 1 = visiting, 2 = done
    let mut order = Vec::with_capacity(tasks.len());

    fn visit(
        idx: usize,
        tasks: &[TaskRow],
        by_id: &HashMap<&str, usize>,
        state: &mut [u8],
        order: &mut Vec<usize>,
    ) -> Result<()> {
        match state[idx] {
            2 => return Ok(()),
            1 => {
                return Err(FaroError::Validation(format!(
                    "cycle detected in backup tasks at '{}'",
                    tasks[idx].id
                )));
            }
            _ => {}
        }
        state[idx] = 1;
        if let Some(pid) = tasks[idx].parent_task_id.as_deref() {
            if let Some(&pidx) = by_id.get(pid) {
                visit(pidx, tasks, by_id, state, order)?;
            }
        }
        if let Some(rid) = tasks[idx].root_task_id.as_deref() {
            if rid != tasks[idx].id {
                if let Some(&ridx) = by_id.get(rid) {
                    visit(ridx, tasks, by_id, state, order)?;
                }
            }
        }
        state[idx] = 2;
        order.push(idx);
        Ok(())
    }

    for idx in 0..tasks.len() {
        visit(idx, tasks, &by_id, &mut state, &mut order)?;
    }
    Ok(order)
}

fn load_ids(tx: &Transaction<'_>, table: &str) -> Result<HashSet<String>> {
    let sql = format!("SELECT id FROM {table}");
    let mut stmt = tx.prepare(&sql)?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut set = HashSet::new();
    for row in rows {
        set.insert(row?);
    }
    Ok(set)
}

fn load_task_parents(tx: &Transaction<'_>) -> Result<HashMap<String, (Option<String>, i64)>> {
    let mut stmt = tx.prepare("SELECT id, parent_task_id, updated_at FROM tasks")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (id, parent_id, updated_at) = row?;
        map.insert(id, (parent_id, updated_at));
    }
    Ok(map)
}

fn detect_parent_cycles(parents: &HashMap<&str, Option<&str>>) -> Result<()> {
    let mut state: HashMap<&str, u8> = HashMap::with_capacity(parents.len());
    for &start_id in parents.keys() {
        if state.get(start_id).copied().unwrap_or(0) != 0 {
            continue;
        }
        let mut chain = Vec::new();
        let mut current = Some(start_id);
        while let Some(id) = current {
            match state.get(id).copied().unwrap_or(0) {
                2 => break,
                1 => {
                    return Err(FaroError::Validation(format!(
                        "cycle detected in merged task parent hierarchy at '{id}'"
                    )));
                }
                _ => {
                    state.insert(id, 1);
                    chain.push(id);
                    current = parents.get(id).copied().flatten();
                }
            }
        }
        for id in chain {
            state.insert(id, 2);
        }
    }
    Ok(())
}

fn validate_backup_refs_in_tx(
    tx: &Transaction<'_>,
    payload: &BackupPayload,
    mode: BackupRestoreMode,
) -> Result<()> {
    let mut folder_ids: HashSet<&str> = payload.folders.iter().map(|r| r.id.as_str()).collect();
    let mut list_ids: HashSet<&str> = payload.lists.iter().map(|r| r.id.as_str()).collect();
    let mut task_ids: HashSet<&str> = payload.tasks.iter().map(|r| r.id.as_str()).collect();
    let mut tag_ids: HashSet<&str> = payload.tags.iter().map(|r| r.id.as_str()).collect();
    let mut habit_ids: HashSet<&str> = payload.habits.iter().map(|r| r.id.as_str()).collect();

    let (ext_folders, ext_lists, ext_task_parents, ext_tags, ext_habits) =
        if mode == BackupRestoreMode::Merge {
            (
                load_ids(tx, "list_folders")?,
                load_ids(tx, "lists")?,
                load_task_parents(tx)?,
                load_ids(tx, "tags")?,
                load_ids(tx, "habits")?,
            )
        } else {
            (
                HashSet::new(),
                HashSet::new(),
                HashMap::new(),
                HashSet::new(),
                HashSet::new(),
            )
        };
    folder_ids.extend(ext_folders.iter().map(String::as_str));
    list_ids.extend(ext_lists.iter().map(String::as_str));
    task_ids.extend(ext_task_parents.keys().map(String::as_str));
    tag_ids.extend(ext_tags.iter().map(String::as_str));
    habit_ids.extend(ext_habits.iter().map(String::as_str));

    for list in &payload.lists {
        if let Some(fid) = list.folder_id.as_deref() {
            if !folder_ids.contains(fid) {
                return Err(FaroError::Validation(format!(
                    "backup list '{}' references missing folder '{}'",
                    list.id, fid
                )));
            }
        }
    }
    for task in &payload.tasks {
        if let Some(lid) = task.list_id.as_deref() {
            if !list_ids.contains(lid) {
                return Err(FaroError::Validation(format!(
                    "backup task '{}' references missing list '{}'",
                    task.id, lid
                )));
            }
        }
        if let Some(pid) = task.parent_task_id.as_deref() {
            if !task_ids.contains(pid) {
                return Err(FaroError::Validation(format!(
                    "backup task '{}' references missing parent_task_id '{}'",
                    task.id, pid
                )));
            }
        }
        if let Some(rid) = task.root_task_id.as_deref() {
            if !task_ids.contains(rid) {
                return Err(FaroError::Validation(format!(
                    "backup task '{}' references missing root_task_id '{}'",
                    task.id, rid
                )));
            }
        }
    }
    for link in &payload.task_tags {
        if !task_ids.contains(link.task_id.as_str()) {
            return Err(FaroError::Validation(format!(
                "backup task_tag references missing task '{}'",
                link.task_id
            )));
        }
        if !tag_ids.contains(link.tag_id.as_str()) {
            return Err(FaroError::Validation(format!(
                "backup task_tag references missing tag '{}'",
                link.tag_id
            )));
        }
    }
    for rem in &payload.task_reminders {
        if !task_ids.contains(rem.task_id.as_str()) {
            return Err(FaroError::Validation(format!(
                "backup reminder '{}' references missing task '{}'",
                rem.id, rem.task_id
            )));
        }
    }
    for occ in &payload.task_occurrences {
        if !task_ids.contains(occ.task_id.as_str()) {
            return Err(FaroError::Validation(format!(
                "backup occurrence '{}:{}' references missing task",
                occ.task_id, occ.occurrence_key
            )));
        }
    }
    for log in &payload.habit_logs {
        if !habit_ids.contains(log.habit_id.as_str()) {
            return Err(FaroError::Validation(format!(
                "backup habit_log '{}:{}' references missing habit",
                log.habit_id, log.log_date
            )));
        }
    }
    for session in &payload.focus_sessions {
        if let Some(tid) = session.task_id.as_deref() {
            if !task_ids.contains(tid) {
                return Err(FaroError::Validation(format!(
                    "backup focus_session '{}' references missing task '{}'",
                    session.id, tid
                )));
            }
        }
    }
    if mode == BackupRestoreMode::Merge {
        let mut effective_parents: HashMap<&str, Option<&str>> = ext_task_parents
            .iter()
            .map(|(id, (pid, _))| (id.as_str(), pid.as_deref()))
            .collect();
        for task in &payload.tasks {
            let existing_updated_at = ext_task_parents.get(&task.id).map(|(_, ts)| *ts);
            if should_apply_merge(existing_updated_at, task.updated_at) {
                effective_parents.insert(task.id.as_str(), task.parent_task_id.as_deref());
            }
        }
        detect_parent_cycles(&effective_parents)?;
    }
    Ok(())
}

fn emit_tombstones_for_query(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    entity_type: &str,
    sql: &str,
) -> Result<()> {
    let ids = {
        let mut stmt = tx.prepare(sql)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    for id in ids {
        let hlc = alloc_hlc();
        let patch = json!({ "deleted_at": hlc }).to_string();
        FaroDb::record_sync_op(tx, device_id, hlc, entity_type, &id, &patch)?;
    }
    Ok(())
}

fn clear_synced_tables(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    clear_theme: bool,
    clear_prefs: bool,
) -> Result<()> {
    for (entity_type, sql) in [
        (
            "task_tag",
            "SELECT task_id || ':' || tag_id FROM task_tags WHERE deleted_at IS NULL",
        ),
        (
            "task_reminder",
            "SELECT id FROM task_reminders WHERE deleted_at IS NULL",
        ),
        (
            "task_occurrence",
            "SELECT task_id || ':' || occurrence_key FROM task_occurrences WHERE deleted_at IS NULL",
        ),
        (
            "focus_session",
            "SELECT id FROM focus_sessions WHERE deleted_at IS NULL",
        ),
        (
            "habit_log",
            "SELECT habit_id || ':' || log_date FROM habit_logs WHERE deleted_at IS NULL",
        ),
        ("habit", "SELECT id FROM habits WHERE deleted_at IS NULL"),
        ("task", "SELECT id FROM tasks WHERE deleted_at IS NULL"),
        ("tag", "SELECT id FROM tags WHERE deleted_at IS NULL"),
        ("list", "SELECT id FROM lists WHERE deleted_at IS NULL"),
        (
            "list_folder",
            "SELECT id FROM list_folders WHERE deleted_at IS NULL",
        ),
    ] {
        emit_tombstones_for_query(tx, device_id, alloc_hlc, entity_type, sql)?;
    }

    if clear_theme {
        let has_active_theme: Option<String> = tx
            .query_row(
                "SELECT key FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [THEME_CONFIG_META_KEY],
                |r| r.get(0),
            )
            .optional()?;
        if has_active_theme.is_some() {
            let hlc = alloc_hlc();
            let patch = json!({ "deleted_at": hlc }).to_string();
            FaroDb::record_sync_op(
                tx,
                device_id,
                hlc,
                "app_meta",
                THEME_CONFIG_META_KEY,
                &patch,
            )?;
        }
    }

    if clear_prefs {
        let has_active_prefs: Option<String> = tx
            .query_row(
                "SELECT key FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [APP_PREFERENCES_META_KEY],
                |r| r.get(0),
            )
            .optional()?;
        if has_active_prefs.is_some() {
            let hlc = alloc_hlc();
            let patch = json!({ "deleted_at": hlc }).to_string();
            FaroDb::record_sync_op(
                tx,
                device_id,
                hlc,
                "app_meta",
                APP_PREFERENCES_META_KEY,
                &patch,
            )?;
        }
    }

    tx.execute_batch(
        "DELETE FROM task_tags;
         DELETE FROM task_reminders;
         DELETE FROM task_occurrences;
         DELETE FROM focus_sessions;
         DELETE FROM habit_logs;
         DELETE FROM habits;
         UPDATE tasks SET parent_task_id = NULL, root_task_id = NULL;
         DELETE FROM tasks;
         DELETE FROM tags;
         DELETE FROM lists;
         DELETE FROM list_folders;",
    )?;
    if clear_theme {
        tx.execute(
            "DELETE FROM app_meta WHERE key = ?1",
            [THEME_CONFIG_META_KEY],
        )?;
    }
    if clear_prefs {
        tx.execute(
            "DELETE FROM app_meta WHERE key = ?1",
            [APP_PREFERENCES_META_KEY],
        )?;
    }
    Ok(())
}

fn should_apply_merge(existing_updated_at: Option<i64>, incoming_updated_at: i64) -> bool {
    match existing_updated_at {
        None => true,
        Some(prev) => incoming_updated_at > prev,
    }
}

fn upsert_folder(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &FolderRow,
    mode: BackupRestoreMode,
) -> Result<bool> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM list_folders WHERE id = ?1",
                [row.id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(false);
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO list_folders (id, name, sort_order, is_collapsed, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name,
             sort_order = excluded.sort_order,
             is_collapsed = excluded.is_collapsed,
             created_at = excluded.created_at,
             updated_at = excluded.updated_at,
             deleted_at = excluded.deleted_at",
        params![
            row.id,
            row.name,
            row.sort_order,
            i64::from(row.is_collapsed),
            row.created_at,
            row.updated_at,
            row.deleted_at
        ],
    )?;
    let patch = json!({
        "id": row.id,
        "name": row.name,
        "sort_order": row.sort_order,
        "is_collapsed": row.is_collapsed,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "list_folder", &row.id, &patch)?;
    Ok(true)
}

fn upsert_list(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &ListRow,
    mode: BackupRestoreMode,
) -> Result<bool> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM lists WHERE id = ?1",
                [row.id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(false);
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO lists (id, folder_id, name, color, icon, sort_order, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(id) DO UPDATE SET
             folder_id = excluded.folder_id,
             name = excluded.name,
             color = excluded.color,
             icon = excluded.icon,
             sort_order = excluded.sort_order,
             created_at = excluded.created_at,
             updated_at = excluded.updated_at,
             deleted_at = excluded.deleted_at",
        params![
            row.id,
            row.folder_id,
            row.name,
            row.color,
            row.icon,
            row.sort_order,
            row.created_at,
            row.updated_at,
            row.deleted_at
        ],
    )?;
    let patch = json!({
        "id": row.id,
        "folder_id": row.folder_id,
        "name": row.name,
        "color": row.color,
        "icon": row.icon,
        "sort_order": row.sort_order,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "list", &row.id, &patch)?;
    Ok(true)
}

fn upsert_task(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &TaskRow,
    mode: BackupRestoreMode,
) -> Result<bool> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM tasks WHERE id = ?1",
                [row.id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(false);
        }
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
            ?8, ?9, ?10, ?11, ?12, ?13,
            ?14, ?15, ?16, ?17, ?18,
            ?19, ?20, ?21, ?22,
            ?23, ?24, ?25, ?26,
            ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34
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
            created_at = excluded.created_at,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at,
            resistance_level = excluded.resistance_level,
            postpone_days = excluded.postpone_days,
            ice_broken = excluded.ice_broken,
            ice_broken_at = excluded.ice_broken_at,
            micro_step_0 = excluded.micro_step_0,
            prep_draft_md = excluded.prep_draft_md,
            waiting_reason = excluded.waiting_reason,
            reminder_message = excluded.reminder_message,
            reward_points = excluded.reward_points,
            estimated_minutes = excluded.estimated_minutes,
            failed_at = excluded.failed_at,
            completion_outcome = excluded.completion_outcome",
        params![
            row.id,
            row.parent_task_id,
            row.root_task_id,
            row.depth,
            row.list_id,
            row.title,
            row.notes_md,
            row.priority,
            row.status,
            row.quadrant_override,
            i64::from(row.is_all_day),
            row.start_date,
            row.end_date,
            row.start_at,
            row.end_at,
            row.timezone,
            row.recurrence_rule_json,
            row.sort_order,
            row.completed_at,
            row.created_at,
            row.updated_at,
            row.deleted_at,
            row.resistance_level,
            row.postpone_days,
            i64::from(row.ice_broken),
            row.ice_broken_at,
            row.micro_step_0,
            row.prep_draft_md,
            row.waiting_reason,
            row.reminder_message,
            row.reward_points,
            row.estimated_minutes,
            row.failed_at,
            row.completion_outcome
        ],
    )?;
    let patch = json!({
        "id": row.id,
        "parent_task_id": row.parent_task_id,
        "root_task_id": row.root_task_id,
        "depth": row.depth,
        "list_id": row.list_id,
        "title": row.title,
        "notes_md": row.notes_md,
        "priority": row.priority,
        "status": row.status,
        "quadrant_override": row.quadrant_override,
        "is_all_day": row.is_all_day,
        "start_date": row.start_date,
        "end_date": row.end_date,
        "start_at": row.start_at,
        "end_at": row.end_at,
        "timezone": row.timezone,
        "recurrence_rule_json": row.recurrence_rule_json,
        "sort_order": row.sort_order,
        "completed_at": row.completed_at,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
        "resistance_level": row.resistance_level,
        "postpone_days": row.postpone_days,
        "ice_broken": row.ice_broken,
        "ice_broken_at": row.ice_broken_at,
        "micro_step_0": row.micro_step_0,
        "prep_draft_md": row.prep_draft_md,
        "waiting_reason": row.waiting_reason,
        "reminder_message": row.reminder_message,
        "reward_points": row.reward_points,
        "estimated_minutes": row.estimated_minutes,
        "failed_at": row.failed_at,
        "completion_outcome": row.completion_outcome,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "task", &row.id, &patch)?;
    Ok(true)
}

fn upsert_tag(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &TagRow,
    mode: BackupRestoreMode,
    tag_id_remap: &mut HashMap<String, String>,
) -> Result<()> {
    if mode == BackupRestoreMode::Merge {
        let existing_by_id: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM tags WHERE id = ?1",
                [row.id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prev) = existing_by_id {
            if !should_apply_merge(Some(prev), row.updated_at) {
                return Ok(());
            }
        }
        if row.deleted_at.is_none() {
            let existing_active_by_name: Option<String> = tx
                .query_row(
                    "SELECT id FROM tags WHERE name = ?1 AND deleted_at IS NULL AND id != ?2",
                    params![row.name, row.id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(existing_id) = existing_active_by_name {
                tag_id_remap.insert(row.id.clone(), existing_id);
                return Ok(());
            }
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO tags (id, name, color, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name,
             color = excluded.color,
             created_at = excluded.created_at,
             updated_at = excluded.updated_at,
             deleted_at = excluded.deleted_at",
        params![
            row.id,
            row.name,
            row.color,
            row.created_at,
            row.updated_at,
            row.deleted_at
        ],
    )?;
    let patch = json!({
        "id": row.id,
        "name": row.name,
        "color": row.color,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "tag", &row.id, &patch)?;
    Ok(())
}

fn upsert_task_tag(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &TaskTagRow,
    tag_id: &str,
    mode: BackupRestoreMode,
) -> Result<()> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM task_tags WHERE task_id = ?1 AND tag_id = ?2",
                params![row.task_id, tag_id],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(());
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO task_tags (task_id, tag_id, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(task_id, tag_id) DO UPDATE SET
             created_at = excluded.created_at,
             updated_at = excluded.updated_at,
             deleted_at = excluded.deleted_at",
        params![row.task_id, tag_id, row.created_at, row.updated_at, row.deleted_at],
    )?;
    let patch = json!({
        "task_id": row.task_id,
        "tag_id": tag_id,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(
        tx,
        device_id,
        hlc,
        "task_tag",
        &format!("{}:{tag_id}", row.task_id),
        &patch,
    )?;
    Ok(())
}

fn upsert_task_reminder(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &TaskReminderRow,
    mode: BackupRestoreMode,
) -> Result<()> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM task_reminders WHERE id = ?1",
                [row.id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(());
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO task_reminders (id, task_id, offset_minutes, fixed_time, mode, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
             task_id = excluded.task_id,
             offset_minutes = excluded.offset_minutes,
             fixed_time = excluded.fixed_time,
             mode = excluded.mode,
             created_at = excluded.created_at,
             updated_at = excluded.updated_at,
             deleted_at = excluded.deleted_at",
        params![
            row.id,
            row.task_id,
            row.offset_minutes,
            row.fixed_time,
            row.mode,
            row.created_at,
            row.updated_at,
            row.deleted_at
        ],
    )?;
    let patch = json!({
        "id": row.id,
        "task_id": row.task_id,
        "offset_minutes": row.offset_minutes,
        "fixed_time": row.fixed_time,
        "mode": row.mode,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "task_reminder", &row.id, &patch)?;
    Ok(())
}

fn upsert_task_occurrence(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &TaskOccurrenceRow,
    mode: BackupRestoreMode,
) -> Result<()> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = ?2",
                params![row.task_id, row.occurrence_key],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(());
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO task_occurrences (
            task_id, occurrence_key, status, completed_at,
            override_start_date, override_start_at, override_end_at,
            subtask_snapshot_json, created_at, updated_at, deleted_at, failed_at, completion_outcome
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
        ON CONFLICT(task_id, occurrence_key) DO UPDATE SET
            status = excluded.status,
            completed_at = excluded.completed_at,
            override_start_date = excluded.override_start_date,
            override_start_at = excluded.override_start_at,
            override_end_at = excluded.override_end_at,
            subtask_snapshot_json = excluded.subtask_snapshot_json,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at,
            failed_at = excluded.failed_at,
            completion_outcome = excluded.completion_outcome",
        params![
            row.task_id,
            row.occurrence_key,
            row.status,
            row.completed_at,
            row.override_start_date,
            row.override_start_at,
            row.override_end_at,
            row.subtask_snapshot_json,
            row.created_at,
            row.updated_at,
            row.deleted_at,
            row.failed_at,
            row.completion_outcome
        ],
    )?;
    let patch = json!({
        "task_id": row.task_id,
        "occurrence_key": row.occurrence_key,
        "status": row.status,
        "completed_at": row.completed_at,
        "override_start_date": row.override_start_date,
        "override_start_at": row.override_start_at,
        "override_end_at": row.override_end_at,
        "subtask_snapshot_json": row.subtask_snapshot_json,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(
        tx,
        device_id,
        hlc,
        "task_occurrence",
        &format!("{}:{}", row.task_id, row.occurrence_key),
        &patch,
    )?;
    Ok(())
}

fn upsert_habit(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &HabitRow,
    mode: BackupRestoreMode,
) -> Result<bool> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM habits WHERE id = ?1",
                [row.id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(false);
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO habits (
            id, name, section, frequency_json, target_count, color, icon,
            reminder_time, sort_order, is_archived, created_at, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
        ON CONFLICT(id) DO UPDATE SET
            name = excluded.name,
            section = excluded.section,
            frequency_json = excluded.frequency_json,
            target_count = excluded.target_count,
            color = excluded.color,
            icon = excluded.icon,
            reminder_time = excluded.reminder_time,
            sort_order = excluded.sort_order,
            is_archived = excluded.is_archived,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at",
        params![
            row.id,
            row.name,
            row.section,
            row.frequency_json,
            row.target_count,
            row.color,
            row.icon,
            row.reminder_time,
            row.sort_order,
            i64::from(row.is_archived),
            row.created_at,
            row.updated_at,
            row.deleted_at
        ],
    )?;
    let patch = json!({
        "id": row.id,
        "name": row.name,
        "section": row.section,
        "frequency_json": row.frequency_json,
        "target_count": row.target_count,
        "color": row.color,
        "icon": row.icon,
        "reminder_time": row.reminder_time,
        "sort_order": row.sort_order,
        "is_archived": row.is_archived,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "habit", &row.id, &patch)?;
    Ok(true)
}

fn upsert_habit_log(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &HabitLogRow,
    mode: BackupRestoreMode,
) -> Result<bool> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM habit_logs WHERE habit_id = ?1 AND log_date = ?2",
                params![row.habit_id, row.log_date],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(false);
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO habit_logs (habit_id, log_date, count, completed, note, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(habit_id, log_date) DO UPDATE SET
             count = excluded.count,
             completed = excluded.completed,
             note = excluded.note,
             created_at = excluded.created_at,
             updated_at = excluded.updated_at,
             deleted_at = excluded.deleted_at",
        params![
            row.habit_id,
            row.log_date,
            row.count,
            i64::from(row.completed),
            row.note,
            row.created_at,
            row.updated_at,
            row.deleted_at
        ],
    )?;
    let patch = json!({
        "habit_id": row.habit_id,
        "log_date": row.log_date,
        "count": row.count,
        "completed": row.completed,
        "note": row.note,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(
        tx,
        device_id,
        hlc,
        "habit_log",
        &format!("{}:{}", row.habit_id, row.log_date),
        &patch,
    )?;
    Ok(true)
}

fn upsert_focus_session(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: &mut impl FnMut() -> i64,
    row: &FocusSessionRow,
    mode: BackupRestoreMode,
) -> Result<bool> {
    if mode == BackupRestoreMode::Merge {
        let existing: Option<i64> = tx
            .query_row(
                "SELECT updated_at FROM focus_sessions WHERE id = ?1",
                [row.id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        if !should_apply_merge(existing, row.updated_at) {
            return Ok(false);
        }
    }
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO focus_sessions (
            id, task_id, title, mode, started_at, ended_at, duration_sec, note,
            created_at, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        ON CONFLICT(id) DO UPDATE SET
            task_id = excluded.task_id,
            title = excluded.title,
            mode = excluded.mode,
            started_at = excluded.started_at,
            ended_at = excluded.ended_at,
            duration_sec = excluded.duration_sec,
            note = excluded.note,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at",
        params![
            row.id,
            row.task_id,
            row.title,
            row.mode,
            row.started_at,
            row.ended_at,
            row.duration_sec,
            row.note,
            row.created_at,
            row.updated_at,
            row.deleted_at
        ],
    )?;
    let patch = json!({
        "id": row.id,
        "task_id": row.task_id,
        "title": row.title,
        "mode": row.mode,
        "started_at": row.started_at,
        "ended_at": row.ended_at,
        "duration_sec": row.duration_sec,
        "note": row.note,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "deleted_at": row.deleted_at,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "focus_session", &row.id, &patch)?;
    Ok(true)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoBackupOutcome {
    pub written: bool,
    pub path: PathBuf,
    pub pruned: usize,
}

const AUTO_BACKUP_PREFIX: &str = "faro-auto-";
const AUTO_BACKUP_SUFFIX: &str = ".json";

/// Writes at most one full JSON snapshot per calendar day (`faro-auto-YYYY-MM-DD.json`) atomically
/// into `backup_dir` and retains only the newest `max_keep` auto-backups (default 7).
pub fn write_atomic_synced(target_path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let parent = target_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let fname = target_path.file_name().and_then(|n| n.to_str()).unwrap_or("backup.json");
    let tmp_path = parent.join(format!(".{fname}.{}.tmp", uuid::Uuid::now_v7()));
    let wr = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = wr { let _ = std::fs::remove_file(&tmp_path); return Err(e.into()); }
    if let Err(e) = std::fs::rename(&tmp_path, target_path) { let _ = std::fs::remove_file(&tmp_path); return Err(e.into()); }
    Ok(())
}

/// Never mutates the database or emits `sync_ops`.
pub fn run_auto_rolling_backup(
    db: &FaroDb,
    backup_dir: &Path,
    today_date: &str,
    max_keep: usize,
) -> Result<AutoBackupOutcome> {
    parse_date_strict("today_date", today_date)?;
    std::fs::create_dir_all(backup_dir)?;

    let target_name = format!("{AUTO_BACKUP_PREFIX}{today_date}{AUTO_BACKUP_SUFFIX}");
    let target_path = backup_dir.join(&target_name);
    let mut written = false;

    if !target_path.exists() {
        let payload = export_full_backup_json(db)?;
        write_atomic_synced(&target_path, payload.as_bytes())?;
        written = true;
    }

    let mut auto_files: Vec<(String, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(backup_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(AUTO_BACKUP_PREFIX)
            && name.ends_with(AUTO_BACKUP_SUFFIX)
            && name.len() == AUTO_BACKUP_PREFIX.len() + 10 + AUTO_BACKUP_SUFFIX.len()
        {
            auto_files.push((name, entry.path()));
        }
    }
    auto_files.sort_by(|a, b| a.0.cmp(&b.0));

    let keep = max_keep.max(1);
    let mut pruned = 0usize;
    if auto_files.len() > keep {
        let remove_count = auto_files.len() - keep;
        for (_, path) in auto_files.into_iter().take(remove_count) {
            if std::fs::remove_file(&path).is_ok() {
                pruned += 1;
            }
        }
    }

    Ok(AutoBackupOutcome {
        written,
        path: target_path,
        pruned,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::models::{
        CreateListInput, CreateTaskInput, Priority, ReminderMode, TaskFilter, TaskReminderInput,
    };
    use crate::recurrence::{RecurrenceEngine, RecurrenceRule};
    use crate::repo::{
        CreateHabitInput, FocusMode, FocusRepo, HabitFrequency, HabitRepo, HabitSection, ListRepo,
        TaskRepo,
    };
    use crate::theme::{
        ColorMode, CornerRadius, Density, LocalAppearanceConfig, ThemeConfig, ThemeRepo,
        VisibleModules, WidgetStyle,
    };

    #[test]
    fn full_backup_export_and_restore_roundtrips_all_entities_in_replace_and_merge_modes() {
        let src = FaroDb::open_in_memory().unwrap();
        let folder = ListRepo::create_folder(&src, "工作目录", 1).unwrap();
        let list = ListRepo::create_list(
            &src,
            CreateListInput {
                folder_id: Some(folder.id.clone()),
                name: "项目".into(),
                color: Some("#3b82f6".into()),
                icon: Some("briefcase".into()),
                sort_order: 2,
            },
        )
        .unwrap();

        let parent = TaskRepo::create(
            &src,
            CreateTaskInput {
                title: "季度规划".into(),
                list_id: Some(list.id.clone()),
                notes_md: "重要笔记".into(),
                priority: Priority::High,
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                recurrence_rule_json: Some(
                    RecurrenceRule::Daily { interval: 1 }.to_json().unwrap(),
                ),
                tags: vec!["规划".into(), "Q4".into()],
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(-15),
                    fixed_time: Some("09:00".into()),
                    mode: ReminderMode::Strong,
                }],
                reminder_message: Some("带好年度 OKR 表格".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let child = TaskRepo::create(
            &src,
            CreateTaskInput {
                title: "撰写大纲".into(),
                parent_task_id: Some(parent.id.clone()),
                list_id: Some(list.id.clone()),
                priority: Priority::Medium,
                ..Default::default()
            },
        )
        .unwrap();
        let completed_at = Utc
            .with_ymd_and_hms(2026, 12, 25, 10, 0, 0)
            .unwrap()
            .timestamp_millis();
        RecurrenceEngine::complete_occurrence(&src, &parent.id, "2026-12-25", completed_at)
            .unwrap();

        let habit = HabitRepo::create(
            &src,
            CreateHabitInput {
                name: "晨间喝水".into(),
                section: HabitSection::Morning,
                frequency: HabitFrequency::Daily,
                target_count: 2,
                color: Some("#10b981".into()),
                icon: Some("water".into()),
                reminder_time: Some("08:00".into()),
                sort_order: 1,
            },
        )
        .unwrap();
        HabitRepo::checkin(&src, &habit.id, "2026-12-25", 2).unwrap();

        let focus_start = Utc
            .with_ymd_and_hms(2026, 12, 25, 9, 0, 0)
            .unwrap()
            .timestamp_millis();
        let focus = FocusRepo::start(
            &src,
            Some(&parent.id),
            "深度规划",
            FocusMode::Countdown,
            focus_start,
        )
        .unwrap();
        FocusRepo::finish(&src, &focus.id, focus_start + 1500 * 1000, 60, Some("专注")).unwrap();

        let theme = ThemeConfig {
            preset_id: "obsidian-dark".into(),
            color_mode: ColorMode::Dark,
            accent_color: "#6366f1".into(),
            corner_radius: CornerRadius::Rounded,
            font_scale: 1.1,
            density: Density::Compact,
            visible_modules: VisibleModules {
                eisenhower: false,
                ..VisibleModules::default()
            },
            ..ThemeConfig::default()
        };
        ThemeRepo::save_theme(&src, &theme).unwrap();
        let prefs = crate::settings::AppPreferences {
            default_focus_minutes: 35,
            default_all_day_reminder_time: "08:15".into(),
            ..crate::settings::AppPreferences::default()
        };
        crate::settings::SettingsRepo::save_preferences(&src, &prefs).unwrap();

        let mut src_widgets = BTreeMap::new();
        src_widgets.insert(
            "today".into(),
            WidgetStyle {
                opacity: 0.7,
                blur_px: 16.0,
                x: Some(50),
                y: Some(60),
                width: Some(320),
                height: Some(480),
                locked: true,
            },
        );
        let src_local = LocalAppearanceConfig {
            background_image_path: Some(r"C:\src\wallpaper.png".into()),
            background_blur_px: 20.0,
            background_dim_opacity: 0.3,
            window_opacity: 0.85,
            widget_styles: src_widgets,
            ..LocalAppearanceConfig::default()
        };
        ThemeRepo::save_local_appearance(&src, &src_local).unwrap();
        crate::memory::MemoryRepo::save_mcp_config(&src, true, true, None).unwrap();
        crate::ai_provider::AiProviderRepo::save(
            &src,
            &crate::ai_provider::AiProviderConfig {
                enabled: true,
                preset: crate::ai_provider::AiProviderPreset::Deepseek,
                base_url: "https://api.deepseek.com/v1".into(),
                model: "deepseek-chat".into(),
                api_key: "sk-super-secret-backup-check".into(),
            },
        )
        .unwrap();

        let exported = export_full_backup_json(&src).unwrap();
        assert!(!exported.contains("wallpaper.png"));
        assert!(!exported.contains("local_appearance_config"));
        assert!(!exported.contains("mcp_access_config"));
        assert!(!exported.contains("ai_provider_config"));
        assert!(!exported.contains("sk-super-secret-backup-check"));
        assert!(!exported.contains("device_id"));

        // Restore in Replace mode into a fresh DB that has its own device_id, local appearance, and stale task.
        let dst = FaroDb::open_in_memory().unwrap();
        let dst_device_id = dst.device_id().to_string();
        let dst_local = LocalAppearanceConfig {
            background_image_path: Some(r"D:\dst\local-bg.jpg".into()),
            background_blur_px: 10.0,
            background_dim_opacity: 0.2,
            window_opacity: 0.95,
            widget_styles: BTreeMap::new(),
            sidebar_mode: crate::theme::SidebarMode::Capsule,
            ..LocalAppearanceConfig::default()
        };
        ThemeRepo::save_local_appearance(&dst, &dst_local).unwrap();
        let stale = TaskRepo::create(&dst, CreateTaskInput::title("Stale Task")).unwrap();

        let replace_summary =
            import_full_backup_json(&dst, &exported, BackupRestoreMode::Replace).unwrap();
        assert_eq!(replace_summary.folders, 1);
        assert_eq!(replace_summary.lists, 1);
        assert_eq!(replace_summary.tasks, 2);
        assert_eq!(replace_summary.habits, 1);
        assert_eq!(replace_summary.habit_logs, 1);
        assert_eq!(replace_summary.focus_sessions, 1);
        assert!(replace_summary.theme_restored);

        // Local metadata must remain intact.
        assert_eq!(dst.device_id(), dst_device_id);
        assert_eq!(ThemeRepo::load_local_appearance(&dst).unwrap(), dst_local);
        assert_eq!(ThemeRepo::load_theme(&dst).unwrap(), theme);
        assert_eq!(crate::settings::SettingsRepo::load_preferences(&dst).unwrap(), prefs);
        assert!(TaskRepo::get(&dst, &stale.id).is_err());

        // All synced entities restored intact.
        let tree = ListRepo::list_all(&dst).unwrap();
        assert_eq!(tree.folders.len(), 1);
        assert_eq!(tree.folders[0].name, "工作目录");
        assert_eq!(tree.lists.len(), 1);
        assert_eq!(tree.lists[0].name, "项目");
        assert_eq!(
            tree.lists[0].folder_id.as_deref(),
            Some(tree.folders[0].id.as_str())
        );

        let restored_parent = TaskRepo::get(&dst, &parent.id).unwrap();
        assert_eq!(restored_parent.title, "季度规划");
        assert_eq!(restored_parent.priority, Priority::High);
        assert_eq!(restored_parent.tags, vec!["Q4".to_string(), "规划".to_string()]);
        assert_eq!(restored_parent.reminders.len(), 1);
        assert_eq!(restored_parent.reminders[0].mode, ReminderMode::Strong);
        assert_eq!(
            restored_parent.reminder_message.as_deref(),
            Some("带好年度 OKR 表格")
        );

        let restored_child = TaskRepo::get(&dst, &child.id).unwrap();
        assert_eq!(
            restored_child.parent_task_id.as_deref(),
            Some(parent.id.as_str())
        );
        assert_eq!(restored_child.depth, 1);

        let occ_count: i64 = dst
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = '2026-12-25' AND status = 'done'",
                [&parent.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(occ_count, 1);

        let statuses = HabitRepo::status_for_date(&dst, "2026-12-25").unwrap();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].habit.name, "晨间喝水");
        assert_eq!(statuses[0].today_count, 2);
        assert!(statuses[0].completed);

        let sessions = FocusRepo::list_range(&dst, focus_start - 1000, focus_start + 2_000_000)
            .unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].title, "深度规划");
        assert_eq!(sessions[0].duration_sec, Some(1500));

        let sync_ops: i64 = dst
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert!(sync_ops >= 9);

        // Merge mode preserves existing unrelated tasks and merges overlapping tag names cleanly.
        let merge_dst = FaroDb::open_in_memory().unwrap();
        let existing = TaskRepo::create(
            &merge_dst,
            CreateTaskInput {
                title: "Keep Me".into(),
                tags: vec!["规划".into()],
                ..Default::default()
            },
        )
        .unwrap();
        let merge_summary =
            import_full_backup_json(&merge_dst, &exported, BackupRestoreMode::Merge).unwrap();
        assert_eq!(merge_summary.tasks, 2);
        assert!(TaskRepo::get(&merge_dst, &existing.id).is_ok());
        let all_tasks = TaskRepo::list(
            &merge_dst,
            TaskFilter {
                include_done: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(all_tasks.len(), 3);
    }

    #[test]
    fn backup_restore_rejects_bad_schema_and_cycles_without_advancing_hlc() {
        let db = FaroDb::open_in_memory().unwrap();
        let hlc_before = db.current_hlc();

        let bad_ver = r#"{"schema_version":2,"exported_at_ms":0}"#;
        assert!(matches!(
            import_full_backup_json(&db, bad_ver, BackupRestoreMode::Replace),
            Err(FaroError::Validation(_))
        ));
        assert_eq!(db.current_hlc(), hlc_before);

        let cyclic = json!({
            "schema_version": 1,
            "exported_at_ms": 0,
            "tasks": [
                {
                    "id": "t1", "parent_task_id": "t2", "root_task_id": "t2", "depth": 1,
                    "list_id": null, "title": "A", "notes_md": "", "priority": 0,
                    "status": "todo", "quadrant_override": null, "is_all_day": false,
                    "start_date": null, "end_date": null, "start_at": null, "end_at": null,
                    "timezone": null, "recurrence_rule_json": null, "sort_order": 0,
                    "completed_at": null, "created_at": 1, "updated_at": 1, "deleted_at": null
                },
                {
                    "id": "t2", "parent_task_id": "t1", "root_task_id": "t1", "depth": 1,
                    "list_id": null, "title": "B", "notes_md": "", "priority": 0,
                    "status": "todo", "quadrant_override": null, "is_all_day": false,
                    "start_date": null, "end_date": null, "start_at": null, "end_at": null,
                    "timezone": null, "recurrence_rule_json": null, "sort_order": 0,
                    "completed_at": null, "created_at": 1, "updated_at": 1, "deleted_at": null
                }
            ]
        });
        assert!(matches!(
            import_full_backup_json(&db, &cyclic.to_string(), BackupRestoreMode::Replace),
            Err(FaroError::Validation(_))
        ));
        assert_eq!(db.current_hlc(), hlc_before);
    }

    #[test]
    fn merge_mode_rejects_cross_db_parent_cycle_without_writes_or_hlc_bump() {
        let db = FaroDb::open_in_memory().unwrap();
        let task_a = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "A".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let task_b = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "B".into(),
                parent_task_id: Some(task_a.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        let hlc_before = db.current_hlc();

        // Incoming backup updates A so its parent becomes B (newer updated_at wins),
        // creating cycle A -> B -> A across existing DB row B and incoming row A.
        let cross_cycle = json!({
            "schema_version": 1,
            "exported_at_ms": 0,
            "tasks": [
                {
                    "id": task_a.id, "parent_task_id": task_b.id, "root_task_id": task_b.id, "depth": 1,
                    "list_id": null, "title": "A updated", "notes_md": "", "priority": 0,
                    "status": "todo", "quadrant_override": null, "is_all_day": false,
                    "start_date": null, "end_date": null, "start_at": null, "end_at": null,
                    "timezone": null, "recurrence_rule_json": null, "sort_order": 0,
                    "completed_at": null, "created_at": task_a.created_at, "updated_at": task_a.updated_at + 10_000, "deleted_at": null
                }
            ]
        });

        let err = import_full_backup_json(&db, &cross_cycle.to_string(), BackupRestoreMode::Merge)
            .unwrap_err();
        assert!(matches!(err, FaroError::Validation(_)));
        assert_eq!(db.current_hlc(), hlc_before);
        let reloaded_a = TaskRepo::get(&db, &task_a.id).unwrap();
        assert_eq!(reloaded_a.parent_task_id, None);
        assert_eq!(reloaded_a.title, "A");
    }

    #[test]
    fn replace_mode_emits_tombstone_sync_ops_for_removed_rows_and_preserves_local_state() {
        let db = FaroDb::open_in_memory().unwrap();
        let dev_id = db.device_id().to_string();
        let folder = ListRepo::create_folder(&db, "Old Folder", 0).unwrap();
        let list = ListRepo::create_list(
            &db,
            CreateListInput {
                folder_id: Some(folder.id.clone()),
                name: "Old List".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Old Task".into(),
                list_id: Some(list.id.clone()),
                tags: vec!["old-tag".into()],
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(-10),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                start_date: Some("2026-12-25".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Daily { interval: 1 }.to_json().unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        RecurrenceEngine::complete_occurrence(&db, &task.id, "2026-12-25", 1_700_000_000_000)
            .unwrap();
        let habit = HabitRepo::create(
            &db,
            CreateHabitInput {
                name: "Old Habit".into(),
                ..Default::default()
            },
        )
        .unwrap();
        HabitRepo::checkin(&db, &habit.id, "2026-12-25", 1).unwrap();
        let session = FocusRepo::start(
            &db,
            Some(&task.id),
            "Old Focus",
            FocusMode::Countdown,
            1_700_000_000_000,
        )
        .unwrap();
        ThemeRepo::save_theme(&db, &ThemeConfig::from_preset("obsidian-dark").unwrap()).unwrap();

        let local = LocalAppearanceConfig {
            background_image_path: Some(r"D:\keep-me.png".into()),
            ..LocalAppearanceConfig::default()
        };
        ThemeRepo::save_local_appearance(&db, &local).unwrap();
        db.conn()
            .execute(
                "INSERT INTO reminder_fires (fire_key, task_id, occurrence_key, reminder_id, fired_at, updated_at)
                 VALUES ('fk-1', ?1, '2026-12-25', 'r-1', 1234, 1234)",
                [&task.id],
            )
            .unwrap();

        let max_hlc_before: i64 = db
            .conn()
            .query_row("SELECT MAX(hlc_ts) FROM sync_ops", [], |r| r.get(0))
            .unwrap();

        let empty_backup = r#"{"schema_version":1,"exported_at_ms":0}"#;
        let summary =
            import_full_backup_json(&db, empty_backup, BackupRestoreMode::Replace).unwrap();
        assert_eq!(summary.tasks, 0);
        assert!(!summary.theme_restored);

        // Verify local-only state is untouched.
        assert_eq!(db.device_id(), dev_id);
        let schema_ver: String = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(schema_ver, "9");
        assert_eq!(ThemeRepo::load_local_appearance(&db).unwrap(), local);
        let fire_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM reminder_fires", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fire_count, 1);

        // Verify tombstone sync_ops were recorded for every removed active synced entity.
        let conn = db.conn();
        let mut stmt = conn
            .prepare(
                "SELECT entity_type, entity_id, patch_json, hlc_ts
                 FROM sync_ops
                 WHERE hlc_ts > ?1
                 ORDER BY hlc_ts ASC",
            )
            .unwrap();
        let tombstones: Vec<(String, String, String, i64)> = stmt
            .query_map([max_hlc_before], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();

        let entity_types: std::collections::HashSet<&str> =
            tombstones.iter().map(|t| t.0.as_str()).collect();
        for expected_type in [
            "list_folder",
            "list",
            "task",
            "tag",
            "task_tag",
            "task_reminder",
            "task_occurrence",
            "habit",
            "habit_log",
            "focus_session",
            "app_meta",
        ] {
            assert!(
                entity_types.contains(expected_type),
                "missing tombstone for entity_type '{expected_type}': {tombstones:?}"
            );
        }
        assert!(tombstones.iter().any(|(t, id, _, _)| t == "task" && id == &task.id));
        assert!(tombstones.iter().any(|(t, id, _, _)| t == "focus_session" && id == &session.id));
        assert!(tombstones
            .iter()
            .any(|(t, id, _, _)| t == "app_meta" && id == THEME_CONFIG_META_KEY));

        let mut prev_hlc = max_hlc_before;
        for (_, _, patch, hlc) in &tombstones {
            assert!(*hlc > prev_hlc, "tombstone HLC must be strictly monotonic");
            prev_hlc = *hlc;
            let parsed: serde_json::Value = serde_json::from_str(patch).unwrap();
            assert_eq!(parsed["deleted_at"], json!(*hlc));
        }
    }

    #[test]
    fn auto_rolling_backup_writes_once_per_day_and_prunes_beyond_max_keep() {
        let db = FaroDb::open_in_memory().unwrap();
        TaskRepo::create(&db, CreateTaskInput::title("Auto backup task")).unwrap();
        let hlc_before = db.current_hlc();

        let dir = std::env::temp_dir().join(format!("faro-autobackup-{}", uuid::Uuid::now_v7()));
        let first = run_auto_rolling_backup(&db, &dir, "2026-12-21", 3).unwrap();
        assert!(first.written);
        assert_eq!(first.pruned, 0);
        assert!(first.path.exists());
        assert_eq!(db.current_hlc(), hlc_before);

        // Second call on same date is a clean no-op
        let repeat = run_auto_rolling_backup(&db, &dir, "2026-12-21", 3).unwrap();
        assert!(!repeat.written);
        assert_eq!(repeat.pruned, 0);

        // Add 3 more days -> oldest day (2026-12-21) pruned to keep max 3
        assert!(run_auto_rolling_backup(&db, &dir, "2026-12-22", 3).unwrap().written);
        assert!(run_auto_rolling_backup(&db, &dir, "2026-12-23", 3).unwrap().written);
        let fourth = run_auto_rolling_backup(&db, &dir, "2026-12-24", 3).unwrap();
        assert!(fourth.written);
        assert_eq!(fourth.pruned, 1);

        let mut remaining: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        remaining.sort();
        assert_eq!(
            remaining,
            vec![
                "faro-auto-2026-12-22.json",
                "faro-auto-2026-12-23.json",
                "faro-auto-2026-12-24.json",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_roundtrip_preserves_scoring_failure_late_and_ai_tables() {
        let src = FaroDb::open_in_memory().unwrap();
        let now = 1_767_225_600_000_i64;
        let task = TaskRepo::create(
            &src, CreateTaskInput {
                title: "Scored Task".to_string(),
                reward_points: Some(55),
                estimated_minutes: Some(90),
                ..Default::default()
            })
            .unwrap();
        src.conn().execute(
            "UPDATE tasks SET failed_at = ?1, completion_outcome = 'failed' WHERE id = ?2",
            params![now, task.id],
        ).unwrap();
        src.conn().execute(
            "INSERT INTO task_occurrences (task_id,occurrence_key,status,failed_at,completion_outcome,created_at,updated_at) VALUES (?1,'2027-01-02','todo',?2,'failed',?2,?2)",
            params![task.id, now],
        ).unwrap();
        src.conn().execute(
            "INSERT INTO brain_dump_queue (id,raw_text,source,kind,status,created_at,updated_at) VALUES ('bd-1','hello','cli','dump','done',?1,?1)",
            params![now],
        ).unwrap();
        src.conn().execute(
            "INSERT INTO ai_proposals (id,request_id,tool,args_json,summary,status,created_at) VALUES ('ap-1','bd-1','tasks.create','{}','sum','accepted',?1)",
            params![now],
        ).unwrap();

        let json_str = export_full_backup_json(&src).unwrap();
        let dst = FaroDb::open_in_memory().unwrap();
        import_full_backup_json(&dst, &json_str, BackupRestoreMode::Replace).unwrap();

        let (pts, mins, failed_at, outcome): (Option<i64>, Option<i64>, Option<i64>, Option<String>) = dst.conn().query_row(
            "SELECT reward_points, estimated_minutes, failed_at, completion_outcome FROM tasks WHERE id = ?1",
            params![task.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).unwrap();
        assert_eq!(pts, Some(55));
        assert_eq!(mins, Some(90));
        assert_eq!(failed_at, Some(now));
        assert_eq!(outcome.as_deref(), Some("failed"));

        let (occ_failed, occ_outcome): (Option<i64>, Option<String>) = dst.conn().query_row(
            "SELECT failed_at, completion_outcome FROM task_occurrences WHERE task_id = ?1 AND occurrence_key = '2027-01-02'",
            params![task.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        assert_eq!(occ_failed, Some(now));
        assert_eq!(occ_outcome.as_deref(), Some("failed"));

        let bd_count: i64 = dst.conn().query_row("SELECT COUNT(*) FROM brain_dump_queue WHERE id = 'bd-1'", [], |r| r.get(0)).unwrap();
        let ap_count: i64 = dst.conn().query_row("SELECT COUNT(*) FROM ai_proposals WHERE id = 'ap-1'", [], |r| r.get(0)).unwrap();
        assert_eq!(bd_count, 1);
        assert_eq!(ap_count, 1);
    }
}
