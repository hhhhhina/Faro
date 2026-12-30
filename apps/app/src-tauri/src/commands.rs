use std::sync::{Arc, Mutex};

use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use dida_core::{
    compute_quadrant, export_full_backup_json, import_full_backup_json,
    import_ics as core_import_ics, import_ticktick_csv as core_import_ticktick_csv,
    parse_quick_capture, preview_ics, preview_ticktick_csv, BackupRestoreMode,
    BackupRestoreSummary, BatchUndoEntry, CalendarRangeData, CreateHabitInput, CreateListInput,
    CreateTaskInput, DeviceRegistry, DeviceReminderPolicy, DeviceReminderPolicyRepo, DidaDb,
    DidaError, DueReminder, FocusMode, FocusRepo,
    FocusSession, FocusStats, Habit, HabitFrequency, HabitRepo, HabitSection, HabitStatusItem,
    HolidayCalendar, ImportPreview, ImportResult, LanClientConfigRepo, LanSyncClient, List,
    ListRepo, ListTree,
    LocalAppearanceConfig, OccurrenceCompletionResult, PairedDevice, PairingSessionPublic,
    PlanningEngine, Priority, Quadrant, QuickCaptureDraft, RecurrenceEngine, ReminderMode,
    ReminderScheduler, TagWithCount, Task, TaskFilter, TaskReminderInput, TaskRepo, ThemeConfig,
    ThemeRepo, UndoSummary, UpdateHabitInput, UpdateListInput, UpdateTaskInput, VaultCrypto,
    VaultKey, WebDavConfigRepo, WebDavPublicConfig, WebDavSyncAdapter, WebDavSyncSummary,
    DEFAULT_MIN_PERSIST_SEC,
};

use crate::reminders::{self, OngoingReminders};
use crate::sync_service::{resolve_webdav_config, DesktopSyncStatus, SyncService, WebDavConfigInput};
use crate::windows::{self, WidgetRuntimeInfo};
#[cfg(desktop)]
use crate::{desktop_win, tray};

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateListPatch {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub folder_id: Option<Option<String>>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub color: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub icon: Option<Option<String>>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

impl From<UpdateListPatch> for UpdateListInput {
    fn from(patch: UpdateListPatch) -> Self {
        Self {
            folder_id: patch.folder_id,
            name: patch.name,
            color: patch.color,
            icon: patch.icon,
            sort_order: patch.sort_order,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateTaskPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub parent_task_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub list_id: Option<Option<String>>,
    #[serde(default)]
    pub notes_md: Option<String>,
    #[serde(default)]
    pub priority: Option<Priority>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub quadrant_override: Option<Option<Quadrant>>,
    #[serde(default)]
    pub is_all_day: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub start_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub end_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub start_at: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub end_at: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub timezone: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub recurrence_rule_json: Option<Option<String>>,
    #[serde(default)]
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub reminders: Option<Vec<TaskReminderInput>>,
}

impl From<UpdateTaskPatch> for UpdateTaskInput {
    fn from(patch: UpdateTaskPatch) -> Self {
        Self {
            title: patch.title,
            parent_task_id: patch.parent_task_id,
            list_id: patch.list_id,
            notes_md: patch.notes_md,
            priority: patch.priority,
            quadrant_override: patch.quadrant_override,
            is_all_day: patch.is_all_day,
            start_date: patch.start_date,
            end_date: patch.end_date,
            start_at: patch.start_at,
            end_at: patch.end_at,
            timezone: patch.timezone,
            recurrence_rule_json: patch.recurrence_rule_json,
            sort_order: patch.sort_order,
            tags: patch.tags,
            reminders: patch.reminders,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateHabitPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub section: Option<HabitSection>,
    #[serde(default)]
    pub frequency: Option<HabitFrequency>,
    #[serde(default)]
    pub target_count: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub color: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub icon: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub reminder_time: Option<Option<String>>,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

impl From<UpdateHabitPatch> for UpdateHabitInput {
    fn from(patch: UpdateHabitPatch) -> Self {
        Self {
            name: patch.name,
            section: patch.section,
            frequency: patch.frequency,
            target_count: patch.target_count,
            color: patch.color,
            icon: patch.icon,
            reminder_time: patch.reminder_time,
            sort_order: patch.sort_order,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusRuntimeSnapshot {
    pub active_session_id: Option<String>,
    pub task_id: Option<String>,
    pub title: String,
    pub mode: FocusMode,
    pub phase: String,
    pub target_minutes: u32,
    pub started_at_ms: Option<i64>,
    pub is_running: bool,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub break_kind: Option<String>,
    #[serde(default)]
    pub break_target_minutes: Option<u32>,
}

impl Default for FocusRuntimeSnapshot {
    fn default() -> Self {
        Self {
            active_session_id: None,
            task_id: None,
            title: String::new(),
            mode: FocusMode::Countdown,
            phase: "focus".to_string(),
            target_minutes: 25,
            started_at_ms: None,
            is_running: false,
            updated_at_ms: 0,
            break_kind: None,
            break_target_minutes: None,
        }
    }
}

pub struct AppState {
    pub db: Arc<DidaDb>,
    pub cal: Arc<HolidayCalendar>,
    pub sync_service: Arc<SyncService>,
    pub active_alert: Mutex<Option<DueReminder>>,
    pub ongoing_reminders: Mutex<OngoingReminders>,
    pub focus_runtime: Mutex<FocusRuntimeSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EisenhowerTaskItem {
    pub task: Task,
    pub quadrant: Quadrant,
}

fn err_to_string(err: DidaError) -> String {
    err.to_string()
}

fn parse_naive_date(field: &str, value: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .map_err(|err| format!("invalid {field} date '{value}': {err}"))
}

#[tauri::command]
pub fn lists_all(state: State<'_, AppState>) -> Result<ListTree, String> {
    ListRepo::list_all(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn list_create(
    app: AppHandle,
    state: State<'_, AppState>,
    input: CreateListInput,
) -> Result<List, String> {
    let list = ListRepo::create_list(&state.db, input).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(list)
}

#[tauri::command]
pub fn list_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    input: UpdateListPatch,
) -> Result<List, String> {
    let list = ListRepo::update_list(&state.db, &id, input.into()).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(list)
}

#[tauri::command]
pub fn list_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    ListRepo::delete_list(&state.db, &id).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn tags_list(state: State<'_, AppState>) -> Result<Vec<TagWithCount>, String> {
    TaskRepo::list_tags(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn tasks_list(state: State<'_, AppState>, filter: TaskFilter) -> Result<Vec<Task>, String> {
    TaskRepo::list(&state.db, filter).map_err(err_to_string)
}

#[tauri::command]
pub fn task_get(state: State<'_, AppState>, id: String) -> Result<Option<Task>, String> {
    match TaskRepo::get(&state.db, &id) {
        Ok(task) => Ok(Some(task)),
        Err(DidaError::NotFound(_)) => Ok(None),
        Err(err) => Err(err_to_string(err)),
    }
}

#[tauri::command]
pub fn task_create(
    app: AppHandle,
    state: State<'_, AppState>,
    input: CreateTaskInput,
) -> Result<Task, String> {
    let task = TaskRepo::create(&state.db, input).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(task)
}

#[tauri::command]
pub fn task_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    input: UpdateTaskPatch,
) -> Result<Task, String> {
    let task = TaskRepo::update(&state.db, &id, input.into()).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(task)
}

#[tauri::command]
pub fn task_complete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Task, String> {
    let task = TaskRepo::complete(&state.db, &id).map_err(err_to_string)?;
    clear_active_alert_for_task(&state, &id, None);
    reminders::prune_ongoing_for_task(&app, &state, &id, None);
    emit_data_changed(&app);
    Ok(task)
}

#[tauri::command]
pub fn task_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    TaskRepo::soft_delete(&state.db, &id).map_err(err_to_string)?;
    clear_active_alert_for_task(&state, &id, None);
    reminders::prune_ongoing_for_task(&app, &state, &id, None);
    emit_data_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn task_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    TaskRepo::restore(&state.db, &id).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn occurrence_complete(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    occurrence_key: Option<String>,
    completed_at_ms: Option<i64>,
    tz: Option<String>,
) -> Result<OccurrenceCompletionResult, String> {
    let completed_at = completed_at_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    let resolved_key = match occurrence_key {
        Some(key) if !key.trim().is_empty() => key,
        _ => {
            let tz_str = tz
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Asia/Shanghai");
            RecurrenceEngine::resolve_pending_occurrence_key(
                &state.db,
                &task_id,
                completed_at,
                tz_str,
                &state.cal,
            )
            .map_err(err_to_string)?
        }
    };
    let result = RecurrenceEngine::complete_occurrence(
        &state.db,
        &task_id,
        &resolved_key,
        completed_at,
    )
    .map_err(err_to_string)?;
    clear_active_alert_for_task(&state, &task_id, Some(&resolved_key));
    reminders::prune_ongoing_for_task(&app, &state, &task_id, Some(&resolved_key));
    emit_data_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn occurrence_skip(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    occurrence_key: String,
) -> Result<(), String> {
    RecurrenceEngine::skip_occurrence(&state.db, &task_id, &occurrence_key)
        .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn occurrence_override(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    occurrence_key: String,
    new_start_at: Option<i64>,
    new_end_at: Option<i64>,
    new_start_date: Option<String>,
) -> Result<(), String> {
    RecurrenceEngine::override_occurrence(
        &state.db,
        &task_id,
        &occurrence_key,
        new_start_at,
        new_end_at,
        new_start_date,
    )
    .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn calendar_range(
    state: State<'_, AppState>,
    from: String,
    to: String,
    tz: String,
) -> Result<CalendarRangeData, String> {
    let from_date = parse_naive_date("from", &from)?;
    let to_date = parse_naive_date("to", &to)?;
    PlanningEngine::calendar_range(&state.db, from_date, to_date, &tz, &state.cal)
        .map_err(err_to_string)
}

#[tauri::command]
pub fn eisenhower_list(
    state: State<'_, AppState>,
    now_ms: Option<i64>,
    tz: String,
) -> Result<Vec<EisenhowerTaskItem>, String> {
    let now = now_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    let tasks = TaskRepo::list(
        &state.db,
        TaskFilter {
            include_done: false,
            include_deleted: false,
            timezone: Some(tz.clone()),
            ..Default::default()
        },
    )
    .map_err(err_to_string)?;
    let items = tasks
        .into_iter()
        .map(|task| {
            let quadrant = compute_quadrant(&task, now, &tz);
            EisenhowerTaskItem { task, quadrant }
        })
        .collect();
    Ok(items)
}

#[tauri::command]
pub fn habits_status(
    state: State<'_, AppState>,
    date: String,
) -> Result<Vec<HabitStatusItem>, String> {
    HabitRepo::status_for_date(&state.db, &date).map_err(err_to_string)
}

#[tauri::command]
pub fn habit_create(
    app: AppHandle,
    state: State<'_, AppState>,
    input: CreateHabitInput,
) -> Result<Habit, String> {
    let habit = HabitRepo::create(&state.db, input).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(habit)
}

#[tauri::command]
pub fn habit_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    input: UpdateHabitPatch,
) -> Result<Habit, String> {
    let habit = HabitRepo::update(&state.db, &id, input.into()).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(habit)
}

#[tauri::command]
pub fn habit_archive(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Habit, String> {
    let habit = HabitRepo::archive(&state.db, &id).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(habit)
}

#[tauri::command]
pub fn habit_checkin(
    app: AppHandle,
    state: State<'_, AppState>,
    habit_id: String,
    date: String,
    delta: i32,
) -> Result<HabitStatusItem, String> {
    let status = HabitRepo::checkin(&state.db, &habit_id, &date, delta).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(status)
}

#[tauri::command]
pub fn focus_start(
    state: State<'_, AppState>,
    task_id: Option<String>,
    title: String,
    mode: FocusMode,
    started_at_ms: Option<i64>,
) -> Result<FocusSession, String> {
    let started_at = started_at_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    FocusRepo::start(&state.db, task_id.as_deref(), &title, mode, started_at).map_err(err_to_string)
}

#[tauri::command]
pub fn focus_switch_mode(
    state: State<'_, AppState>,
    session_id: String,
    mode: FocusMode,
) -> Result<FocusSession, String> {
    FocusRepo::switch_mode(&state.db, &session_id, mode).map_err(err_to_string)
}

#[tauri::command]
pub fn focus_finish(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    ended_at_ms: Option<i64>,
    min_persist_sec: Option<u32>,
    note: Option<String>,
) -> Result<Option<FocusSession>, String> {
    let ended_at = ended_at_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    let min_sec = min_persist_sec.unwrap_or(DEFAULT_MIN_PERSIST_SEC);
    let session = FocusRepo::finish(&state.db, &session_id, ended_at, min_sec, note.as_deref())
        .map_err(err_to_string)?;
    if session.is_some() {
        emit_data_changed(&app);
    }
    Ok(session)
}

#[tauri::command]
pub fn focus_stats(
    state: State<'_, AppState>,
    from_ms: i64,
    to_ms: i64,
) -> Result<FocusStats, String> {
    FocusRepo::stats(&state.db, from_ms, to_ms).map_err(err_to_string)
}

#[tauri::command]
pub fn undo_history(
    state: State<'_, AppState>,
    limit: Option<u32>,
) -> Result<Vec<BatchUndoEntry>, String> {
    PlanningEngine::list_undo_history(&state.db, limit.unwrap_or(20)).map_err(err_to_string)
}

#[tauri::command]
pub fn undo_batch(
    app: AppHandle,
    state: State<'_, AppState>,
    batch_id: Option<String>,
) -> Result<UndoSummary, String> {
    let summary =
        PlanningEngine::undo_batch(&state.db, batch_id.as_deref()).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(summary)
}

#[tauri::command]
pub fn theme_get(state: State<'_, AppState>) -> Result<ThemeConfig, String> {
    ThemeRepo::load_theme(&state.db).map_err(err_to_string)
}

fn persist_theme_and_notify(
    db: &DidaDb,
    sync_service: &SyncService,
    config: &ThemeConfig,
) -> Result<ThemeConfig, String> {
    let saved = ThemeRepo::save_theme(db, config).map_err(err_to_string)?;
    sync_service.notify_local_change();
    Ok(saved)
}

#[tauri::command]
pub fn theme_save(
    app: AppHandle,
    state: State<'_, AppState>,
    config: ThemeConfig,
) -> Result<ThemeConfig, String> {
    let saved = persist_theme_and_notify(&state.db, &state.sync_service, &config)?;
    let _ = app.emit("dida://widget-style-changed", ());
    Ok(saved)
}

#[tauri::command]
pub fn theme_export_json(state: State<'_, AppState>) -> Result<String, String> {
    ThemeRepo::load_theme(&state.db)
        .map(|cfg| cfg.export_json())
        .map_err(err_to_string)
}

#[tauri::command]
pub fn theme_import_json(
    app: AppHandle,
    state: State<'_, AppState>,
    raw: String,
) -> Result<ThemeConfig, String> {
    let cfg = ThemeConfig::import_json(&raw).map_err(err_to_string)?;
    let saved = persist_theme_and_notify(&state.db, &state.sync_service, &cfg)?;
    let _ = app.emit("dida://widget-style-changed", ());
    Ok(saved)
}

#[tauri::command]
pub fn local_appearance_get(state: State<'_, AppState>) -> Result<LocalAppearanceConfig, String> {
    ThemeRepo::load_local_appearance(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn local_appearance_save(
    app: AppHandle,
    state: State<'_, AppState>,
    config: LocalAppearanceConfig,
) -> Result<LocalAppearanceConfig, String> {
    let saved = ThemeRepo::save_local_appearance(&state.db, &config).map_err(err_to_string)?;
    let _ = app.emit("dida://widget-style-changed", ());
    Ok(saved)
}

fn resolve_tz_arg(tz: Option<String>) -> String {
    tz.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(reminders::resolve_default_tz)
}

fn emit_data_changed(app: &AppHandle) {
    let _ = app.emit("dida://data-changed", ());
    if let Some(state) = app.try_state::<AppState>() {
        state.sync_service.notify_local_change();
    }
    reminders::notify_worker(app);
}

fn clear_active_alert_if_match(state: &AppState, fire_key: &str) {
    if let Ok(mut guard) = state.active_alert.lock() {
        if guard.as_ref().is_some_and(|alert| alert.fire_key == fire_key) {
            *guard = None;
        }
    }
}

fn clear_active_alert_for_task(state: &AppState, task_id: &str, occurrence_key: Option<&str>) {
    if let Ok(mut guard) = state.active_alert.lock() {
        let matches = guard.as_ref().is_some_and(|alert| {
            alert.task_id == task_id
                && match occurrence_key {
                    Some(occ) => alert.occurrence_key == occ,
                    None => true,
                }
        });
        if matches {
            *guard = None;
        }
    }
}

#[tauri::command]
pub fn quick_capture_parse(raw: String, tz: Option<String>) -> Result<QuickCaptureDraft, String> {
    let now_ms = Utc::now().timestamp_millis();
    let tz_str = resolve_tz_arg(tz);
    parse_quick_capture(&raw, now_ms, &tz_str).map_err(err_to_string)
}

#[tauri::command]
pub fn quick_capture_submit(
    app: AppHandle,
    state: State<'_, AppState>,
    raw: String,
    list_id: Option<String>,
    tz: Option<String>,
) -> Result<Task, String> {
    let now_ms = Utc::now().timestamp_millis();
    let tz_str = resolve_tz_arg(tz);
    let draft = parse_quick_capture(&raw, now_ms, &tz_str).map_err(err_to_string)?;
    let task = TaskRepo::create(
        &state.db,
        CreateTaskInput {
            title: draft.title,
            list_id,
            priority: draft.priority,
            is_all_day: draft.is_all_day,
            start_date: draft.start_date,
            end_date: draft.end_date,
            start_at: draft.start_at,
            end_at: draft.end_at,
            timezone: Some(tz_str),
            tags: draft.tags,
            ..Default::default()
        },
    )
    .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(task)
}

#[tauri::command]
pub fn backup_export_json(state: State<'_, AppState>) -> Result<String, String> {
    export_full_backup_json(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn backup_import_json(
    app: AppHandle,
    state: State<'_, AppState>,
    raw: String,
    mode: BackupRestoreMode,
) -> Result<BackupRestoreSummary, String> {
    let summary = import_full_backup_json(&state.db, &raw, mode).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(summary)
}

#[tauri::command]
pub fn import_ticktick_csv_preview(
    state: State<'_, AppState>,
    raw: String,
) -> Result<ImportPreview, String> {
    preview_ticktick_csv(&state.db, &raw).map_err(err_to_string)
}

#[tauri::command]
pub fn import_ticktick_csv(
    app: AppHandle,
    state: State<'_, AppState>,
    raw: String,
    skip_duplicates: bool,
) -> Result<ImportResult, String> {
    let result =
        core_import_ticktick_csv(&state.db, &raw, skip_duplicates).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(result)
}

#[tauri::command]
pub fn import_ics_preview(
    state: State<'_, AppState>,
    raw: String,
    target_list_id: Option<String>,
) -> Result<ImportPreview, String> {
    preview_ics(&state.db, &raw, target_list_id.as_deref()).map_err(err_to_string)
}

#[tauri::command]
pub fn import_ics(
    app: AppHandle,
    state: State<'_, AppState>,
    raw: String,
    target_list_id: Option<String>,
    skip_duplicates: bool,
) -> Result<ImportResult, String> {
    let result = core_import_ics(&state.db, &raw, target_list_id.as_deref(), skip_duplicates)
        .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(result)
}

#[tauri::command]
pub async fn widget_list_state(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<WidgetRuntimeInfo>, String> {
    windows::list_widgets_state(&app, &state.db)
}

#[tauri::command]
pub async fn widget_toggle(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    open: Option<bool>,
) -> Result<WidgetRuntimeInfo, String> {
    windows::open_or_toggle_widget(&app, &state.db, &kind, open)
}

#[tauri::command]
pub async fn widget_set_locked(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    locked: bool,
) -> Result<WidgetRuntimeInfo, String> {
    windows::set_widget_locked(&app, &state.db, &kind, locked)
}

#[tauri::command]
pub fn widget_save_geometry(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<(), String> {
    windows::save_widget_geometry(&app, &state.db, &kind, x, y, width, height)
}

#[tauri::command]
pub async fn quick_capture_toggle(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    windows::toggle_quick_capture(&app, &state.db)
}

#[tauri::command]
pub async fn window_apply_backdrop(
    app: AppHandle,
    is_dark: bool,
    glass_style: String,
) -> Result<(), String> {
    #[cfg(desktop)]
    {
        if let Some(win) = app.get_webview_window(windows::MAIN_WINDOW_LABEL) {
            desktop_win::apply_window_backdrop(&win, is_dark, &glass_style);
        }
    }
    #[cfg(not(desktop))]
    let _ = (app, is_dark, glass_style);
    Ok(())
}

#[tauri::command]
pub fn autostart_get() -> Result<bool, String> {
    #[cfg(desktop)]
    {
        desktop_win::autostart_is_enabled()
    }
    #[cfg(not(desktop))]
    {
        Ok(false)
    }
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, enabled: bool) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        let actual = desktop_win::set_autostart(enabled)?;
        tray::sync_autostart_check(&app, actual);
        Ok(actual)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, enabled);
        Ok(false)
    }
}

#[tauri::command]
pub fn reminder_snooze(
    app: AppHandle,
    state: State<'_, AppState>,
    fire_key: String,
    task_id: String,
    occurrence_key: String,
    reminder_id: String,
    minutes: i64,
) -> Result<(), String> {
    if minutes <= 0 {
        return Err("snooze minutes must be positive".into());
    }
    let snooze_until_ms = Utc::now()
        .timestamp_millis()
        .saturating_add(minutes.saturating_mul(60_000));
    if !fire_key.starts_with("test::") {
        ReminderScheduler::snooze(
            &state.db,
            &fire_key,
            &task_id,
            &occurrence_key,
            &reminder_id,
            snooze_until_ms,
        )
        .map_err(err_to_string)?;
    }
    clear_active_alert_if_match(&state, &fire_key);
    reminders::remove_ongoing_and_refresh_tooltip(&app, &state, &fire_key);
    reminders::notify_worker(&app);
    Ok(())
}

#[tauri::command]
pub fn reminder_dismiss(
    app: AppHandle,
    state: State<'_, AppState>,
    fire_key: String,
    task_id: String,
    occurrence_key: String,
    reminder_id: String,
) -> Result<(), String> {
    let now_ms = Utc::now().timestamp_millis();
    if !fire_key.starts_with("test::") {
        ReminderScheduler::dismiss(&state.db, &fire_key, &task_id, &occurrence_key, &reminder_id, now_ms)
            .map_err(err_to_string)?;
    }
    clear_active_alert_if_match(&state, &fire_key);
    reminders::remove_ongoing_and_refresh_tooltip(&app, &state, &fire_key);
    reminders::notify_worker(&app);
    Ok(())
}

#[tauri::command]
pub async fn reminder_test(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: ReminderMode,
) -> Result<(), String> {
    reminders::trigger_test_reminder(&app, &state.db, mode)
}

#[tauri::command]
pub fn reminder_active_alert(state: State<'_, AppState>) -> Result<Option<DueReminder>, String> {
    state
        .active_alert
        .lock()
        .map(|guard| guard.clone())
        .map_err(|_| "failed to lock active_alert state".to_string())
}

#[allow(clippy::too_many_arguments)]
pub fn start_focus_for_reminder_in_db(
    db: &DidaDb,
    focus_runtime: &Mutex<FocusRuntimeSnapshot>,
    fire_key: &str,
    task_id: &str,
    occurrence_key: &str,
    reminder_id: &str,
    title: &str,
    target_minutes: Option<u32>,
) -> Result<(FocusSession, FocusRuntimeSnapshot), String> {
    let is_test = fire_key.starts_with("test::");
    if !is_test
        && (fire_key.trim().is_empty()
            || task_id.trim().is_empty()
            || occurrence_key.trim().is_empty()
            || reminder_id.trim().is_empty())
    {
        return Err("reminder fire identity fields cannot be empty".into());
    }

    let now_ms = Utc::now().timestamp_millis();
    let resolved_task_id = if is_test || task_id.trim().is_empty() {
        None
    } else {
        Some(task_id.trim())
    };
    let resolved_title = {
        let trimmed = title.trim();
        if !trimmed.is_empty() {
            trimmed
        } else if is_test {
            "专注测试"
        } else {
            "专注任务"
        }
    };
    let safe_target_minutes = target_minutes.unwrap_or(25).clamp(1, 180);

    // Hold focus_runtime before opening the DB write tx (consistent lock order: focus_runtime -> db).
    // All DB writes (finish prior active session + start new session + dismiss reminder) commit atomically.
    let mut guard = focus_runtime
        .lock()
        .map_err(|_| "failed to lock focus_runtime state".to_string())?;
    let prior_session_id = guard.active_session_id.clone();
    let prior_started_at = guard.started_at_ms;

    let session = db
        .with_immediate_tx(|tx| {
            if let Some(prev_id) = prior_session_id.as_deref() {
                let finish_at_ms = now_ms.max(prior_started_at.unwrap_or(now_ms));
                match FocusRepo::finish_in_tx(
                    db,
                    tx,
                    prev_id,
                    finish_at_ms,
                    DEFAULT_MIN_PERSIST_SEC,
                    None,
                ) {
                    Ok(_) | Err(DidaError::NotFound(_)) => {}
                    Err(DidaError::Validation(msg))
                        if msg.contains("already finished")
                            || msg.contains("deleted focus session") => {}
                    Err(err) => return Err(err),
                }
            }

            let new_session = FocusRepo::start_in_tx(
                db,
                tx,
                resolved_task_id,
                resolved_title,
                FocusMode::Countdown,
                now_ms,
            )?;

            if !is_test {
                ReminderScheduler::dismiss_in_tx(
                    tx,
                    fire_key,
                    task_id,
                    occurrence_key,
                    reminder_id,
                    now_ms,
                )?;
            }

            Ok(new_session)
        })
        .map_err(err_to_string)?;

    let next_ts = now_ms.max(guard.updated_at_ms.saturating_add(1));
    let snapshot = FocusRuntimeSnapshot {
        active_session_id: Some(session.id.clone()),
        task_id: session.task_id.clone(),
        title: session.title.clone(),
        mode: FocusMode::Countdown,
        phase: "focus".to_string(),
        target_minutes: safe_target_minutes,
        started_at_ms: Some(now_ms),
        is_running: true,
        updated_at_ms: next_ts,
        break_kind: None,
        break_target_minutes: None,
    };
    *guard = snapshot.clone();
    drop(guard);

    Ok((session, snapshot))
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn reminder_start_focus(
    app: AppHandle,
    state: State<'_, AppState>,
    fire_key: String,
    task_id: String,
    occurrence_key: String,
    reminder_id: String,
    title: String,
    target_minutes: Option<u32>,
) -> Result<FocusSession, String> {
    let (session, snapshot) = start_focus_for_reminder_in_db(
        &state.db,
        &state.focus_runtime,
        &fire_key,
        &task_id,
        &occurrence_key,
        &reminder_id,
        &title,
        target_minutes,
    )?;
    clear_active_alert_if_match(&state, &fire_key);
    reminders::remove_ongoing_and_refresh_tooltip(&app, &state, &fire_key);
    let _ = app.emit("dida://focus-sync", &snapshot);
    emit_data_changed(&app);
    #[cfg(desktop)]
    if let Err(err) = windows::open_or_toggle_widget(&app, &state.db, "capsule", Some(true)) {
        eprintln!("[dida-app] warning: failed to open capsule widget: {err}");
    }
    Ok(session)
}

#[tauri::command]
pub fn device_reminder_policy_get(
    state: State<'_, AppState>,
) -> Result<DeviceReminderPolicy, String> {
    DeviceReminderPolicyRepo::load(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn device_reminder_policy_set(
    app: AppHandle,
    state: State<'_, AppState>,
    policy: DeviceReminderPolicy,
) -> Result<DeviceReminderPolicy, String> {
    let saved = DeviceReminderPolicyRepo::save(&state.db, policy).map_err(err_to_string)?;
    reminders::notify_worker(&app);
    Ok(saved)
}

pub fn hydrate_focus_runtime_from_db(
    db: &DidaDb,
    current: &FocusRuntimeSnapshot,
) -> Result<FocusRuntimeSnapshot, String> {
    let open_row: Option<(String, Option<String>, String, String, i64, i64)> = {
        let conn = db.conn();
        let mut stmt = match conn.prepare(
            "SELECT id, task_id, title, mode, started_at, updated_at
             FROM focus_sessions
             WHERE ended_at IS NULL AND deleted_at IS NULL
             ORDER BY started_at DESC, updated_at DESC
             LIMIT 1",
        ) {
            Ok(stmt) => stmt,
            Err(_) => return Ok(current.clone()),
        };
        let mut rows = match stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        }) {
            Ok(rows) => rows,
            Err(_) => return Ok(current.clone()),
        };
        match rows.next() {
            Some(Ok(row)) => Some(row),
            None => None,
            // Preserve in-memory state on transient SQLite errors (e.g., SQLITE_BUSY).
            Some(Err(_)) => return Ok(current.clone()),
        }
    };

    let now_ms = chrono::Utc::now().timestamp_millis();
    if let Some((open_id, task_id, raw_title, mode_str, started_at, updated_at)) = open_row {
        if current.is_running
            && current.phase == "focus"
            && current.active_session_id.as_deref() == Some(open_id.as_str())
        {
            return Ok(current.clone());
        }

        let resolved_title = if !raw_title.trim().is_empty() {
            raw_title
        } else if let Some(tid) = task_id.as_deref() {
            db.conn()
                .query_row("SELECT title FROM tasks WHERE id = ?1", [tid], |r| r.get(0))
                .unwrap_or_else(|_| "专注任务".to_string())
        } else {
            "自由专注".to_string()
        };
        let mode = match mode_str.as_str() {
            "countup" => FocusMode::Countup,
            _ => FocusMode::Countdown,
        };
        let next_updated = now_ms
            .max(updated_at)
            .max(current.updated_at_ms.saturating_add(1));

        return Ok(FocusRuntimeSnapshot {
            active_session_id: Some(open_id),
            task_id,
            title: resolved_title,
            mode,
            phase: "focus".to_string(),
            target_minutes: current.target_minutes.max(1),
            started_at_ms: Some(started_at),
            is_running: true,
            updated_at_ms: next_updated,
            break_kind: None,
            break_target_minutes: None,
        });
    }

    // Only clear when pointing to a DB-backed focus session that was closed/deleted externally;
    // preserve purely in-memory break/idle states pushed via `focus_runtime_sync`.
    if current.active_session_id.is_some() {
        return Ok(FocusRuntimeSnapshot {
            active_session_id: None,
            task_id: None,
            title: String::new(),
            mode: current.mode,
            phase: "focus".to_string(),
            target_minutes: current.target_minutes.max(1),
            started_at_ms: None,
            is_running: false,
            updated_at_ms: now_ms.max(current.updated_at_ms.saturating_add(1)),
            break_kind: None,
            break_target_minutes: None,
        });
    }

    Ok(current.clone())
}

#[tauri::command]
pub fn focus_runtime_get(state: State<'_, AppState>) -> Result<FocusRuntimeSnapshot, String> {
    // Hold focus_runtime before querying SQLite (consistent lock order: focus_runtime -> db).
    let mut guard = state
        .focus_runtime
        .lock()
        .map_err(|_| "failed to lock focus_runtime state".to_string())?;
    let hydrated = hydrate_focus_runtime_from_db(&state.db, &guard)?;
    *guard = hydrated.clone();
    Ok(hydrated)
}

#[tauri::command]
pub fn focus_runtime_sync(
    app: AppHandle,
    state: State<'_, AppState>,
    snapshot: FocusRuntimeSnapshot,
) -> Result<(), String> {
    {
        let mut guard = state
            .focus_runtime
            .lock()
            .map_err(|_| "failed to lock focus_runtime state".to_string())?;
        if snapshot.updated_at_ms < guard.updated_at_ms {
            return Ok(());
        }
        *guard = snapshot.clone();
    }
    let _ = app.emit("dida://focus-sync", &snapshot);
    Ok(())
}

#[tauri::command]
pub fn sync_status(state: State<'_, AppState>) -> Result<DesktopSyncStatus, String> {
    state.sync_service.status(&state.db)
}

#[tauri::command]
pub fn sync_recovery_code_export(state: State<'_, AppState>) -> Result<String, String> {
    VaultCrypto::ensure_vault_key(&state.db)
        .map(|key| key.to_recovery_code())
        .map_err(err_to_string)
}

#[tauri::command]
pub fn sync_recovery_code_import(
    state: State<'_, AppState>,
    code: String,
) -> Result<DesktopSyncStatus, String> {
    let key = VaultKey::from_recovery_code(&code).map_err(err_to_string)?;
    VaultCrypto::set_vault_key(&state.db, &key).map_err(err_to_string)?;
    state.sync_service.on_vault_key_changed();
    state.sync_service.status(&state.db)
}

#[tauri::command]
pub fn sync_pairing_start(state: State<'_, AppState>) -> Result<PairingSessionPublic, String> {
    state.sync_service.start_pairing()
}

#[tauri::command]
pub fn sync_pairing_cancel(state: State<'_, AppState>) -> Result<(), String> {
    state.sync_service.cancel_pairing()
}

#[tauri::command]
pub fn sync_devices_list(state: State<'_, AppState>) -> Result<Vec<PairedDevice>, String> {
    DeviceRegistry::list_devices(&state.db, false).map_err(err_to_string)
}

#[tauri::command]
pub fn sync_device_revoke(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<bool, String> {
    state.sync_service.revoke_device(&state.db, &device_id)
}

#[tauri::command]
pub fn sync_webdav_get(state: State<'_, AppState>) -> Result<WebDavPublicConfig, String> {
    WebDavConfigRepo::load_public(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn sync_webdav_save(
    state: State<'_, AppState>,
    input: WebDavConfigInput,
) -> Result<WebDavPublicConfig, String> {
    let existing = WebDavConfigRepo::load(&state.db).map_err(err_to_string)?;
    let resolved = resolve_webdav_config(&existing, &input)?;
    WebDavConfigRepo::save(&state.db, &resolved).map_err(err_to_string)
}

#[tauri::command]
pub async fn sync_webdav_test(
    state: State<'_, AppState>,
    input: Option<WebDavConfigInput>,
) -> Result<(), String> {
    let cfg = match input {
        Some(input) => {
            let existing = WebDavConfigRepo::load(&state.db).map_err(err_to_string)?;
            resolve_webdav_config(&existing, &input)?
        }
        None => WebDavConfigRepo::load(&state.db).map_err(err_to_string)?,
    };
    tauri::async_runtime::spawn_blocking(move || {
        WebDavSyncAdapter::test_connection(&cfg).map_err(err_to_string)
    })
    .await
    .map_err(|err| format!("WebDAV connection test task failed: {err}"))?
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanClientStatusResponse {
    pub paired: bool,
    pub host_device_id: Option<String>,
    pub host_addr: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanPairResult {
    pub paired: bool,
    pub host_device_id: String,
    pub host_addr: String,
    pub applied_ops: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanClientSyncResult {
    pub paired: bool,
    pub pushed_ops: usize,
    pub pulled_ops: usize,
    pub applied_ops: usize,
    pub latest_host_seq: i64,
}

pub(crate) fn load_lan_client_status(db: &DidaDb) -> Result<LanClientStatusResponse, String> {
    let cfg = LanClientConfigRepo::load(db).map_err(err_to_string)?;
    // Never expose device_token over IPC.
    Ok(LanClientStatusResponse {
        paired: cfg.is_some(),
        host_device_id: cfg.as_ref().map(|c| c.host_device_id.clone()),
        host_addr: cfg.as_ref().map(|c| c.host_addr.clone()),
    })
}

#[tauri::command]
pub fn sync_lan_client_status(
    state: State<'_, AppState>,
) -> Result<LanClientStatusResponse, String> {
    load_lan_client_status(&state.db)
}

#[tauri::command]
pub async fn sync_lan_pair_with_host(
    app: AppHandle,
    state: State<'_, AppState>,
    host_addr: String,
    code_6: String,
    device_name: Option<String>,
    secret: Option<String>,
) -> Result<LanPairResult, String> {
    let trimmed_addr = host_addr.trim().to_string();
    if trimmed_addr.is_empty() {
        return Err("主机地址不能为空".to_string());
    }
    let trimmed_code = code_6.trim().to_string();
    if trimmed_code.len() != 6 || !trimmed_code.bytes().all(|b| b.is_ascii_digit()) {
        return Err("请输入 6 位数字配对码".to_string());
    }
    let resolved_name = device_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "android") {
                "Android Device".to_string()
            } else {
                "DidaLike Client".to_string()
            }
        });
    let resolved_secret = secret
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let platform = if cfg!(target_os = "android") {
        "android"
    } else {
        std::env::consts::OS
    };

    let db = Arc::clone(&state.db);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let paired = LanSyncClient::pair_with_host(
            &db,
            &trimmed_addr,
            &trimmed_code,
            resolved_secret.as_deref(),
            &resolved_name,
            platform,
        )
        .map_err(err_to_string)?;
        let applied_ops = LanSyncClient::sync_once(&db, &paired.host_addr, &paired.device_token)
            .map(|summary| summary.applied_ops)
            .unwrap_or(0);
        // Never leak device_token in IPC response.
        Ok::<LanPairResult, String>(LanPairResult {
            paired: true,
            host_device_id: paired.host_device_id,
            host_addr: paired.host_addr,
            applied_ops,
        })
    })
    .await
    .map_err(|err| format!("LAN pairing task failed: {err}"))??;

    if result.applied_ops > 0 {
        emit_data_changed(&app);
        let _ = app.emit("dida://widget-style-changed", ());
    }
    Ok(result)
}

#[tauri::command]
pub fn sync_lan_unpair(state: State<'_, AppState>) -> Result<bool, String> {
    LanClientConfigRepo::clear(&state.db).map_err(err_to_string)?;
    Ok(true)
}

#[tauri::command]
pub async fn sync_lan_sync_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LanClientSyncResult, String> {
    let cfg = LanClientConfigRepo::load(&state.db)
        .map_err(err_to_string)?
        .ok_or_else(|| "尚未配对局域网同步主机".to_string())?;
    let db = Arc::clone(&state.db);
    let summary = tauri::async_runtime::spawn_blocking(move || {
        LanSyncClient::sync_once(&db, &cfg.host_addr, &cfg.device_token).map_err(err_to_string)
    })
    .await
    .map_err(|err| format!("LAN sync task failed: {err}"))??;

    if summary.applied_ops > 0 {
        emit_data_changed(&app);
        let _ = app.emit("dida://widget-style-changed", ());
    }
    Ok(LanClientSyncResult {
        paired: true,
        pushed_ops: summary.pushed_ops,
        pulled_ops: summary.pulled_ops,
        applied_ops: summary.applied_ops,
        latest_host_seq: summary.latest_host_seq,
    })
}

#[tauri::command]
pub async fn sync_webdav_sync_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WebDavSyncSummary, String> {
    let db = Arc::clone(&state.db);
    let sync_service = Arc::clone(&state.sync_service);
    let summary =
        tauri::async_runtime::spawn_blocking(move || sync_service.webdav_sync_now(&db))
            .await
            .map_err(|err| format!("WebDAV sync task failed: {err}"))??;
    if summary.applied_ops > 0 {
        emit_data_changed(&app);
        let _ = app.emit("dida://widget-style-changed", ());
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use dida_core::{LanSyncClient, TaskView};

    #[test]
    fn persist_theme_and_notify_pushes_theme_change_live_over_ws() {
        let host_db = Arc::new(DidaDb::open_in_memory().unwrap());
        let client_db = Arc::new(DidaDb::open_in_memory().unwrap());
        let service = SyncService::start_with_bind_addr(
            Arc::clone(&host_db),
            "127.0.0.1:0",
            false,
            false,
            Arc::new(|| {}),
        );

        let port = service.lan_port().expect("LAN server must bind loopback");
        let host_addr = format!("127.0.0.1:{port}");
        let pairing = service.start_pairing().expect("start_pairing must succeed");
        let paired = LanSyncClient::pair_with_host(
            &client_db,
            &host_addr,
            &pairing.code_6,
            None,
            "Theme Test Client",
            "android",
        )
        .expect("pair_with_host must succeed");

        let client_applied = Arc::new(AtomicUsize::new(0));
        let client_cb = Arc::clone(&client_applied);
        let mut ws = LanSyncClient::connect_ws(
            Arc::clone(&client_db),
            &host_addr,
            &paired.device_token,
            Arc::new(move || {
                client_cb.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .expect("connect_ws must succeed");

        let reg_deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < reg_deadline {
            if service
                .status(&host_db)
                .unwrap()
                .lan
                .connected_ws_devices
                .iter()
                .any(|id| id == client_db.device_id())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        let mut updated = ThemeRepo::load_theme(&host_db).unwrap();
        updated.accent_color = "#123456".to_string();
        persist_theme_and_notify(&host_db, &service, &updated).unwrap();

        let deadline = Instant::now() + Duration::from_secs(1);
        let mut received = false;
        while Instant::now() < deadline {
            if client_applied.load(Ordering::SeqCst) > 0
                && ThemeRepo::load_theme(&client_db).unwrap().accent_color == "#123456"
            {
                received = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            received,
            "WS client must receive live theme_config sync op within 1s"
        );

        ws.close();
        service.shutdown();
    }

    #[test]
    fn update_patches_distinguish_omitted_from_explicit_null() {
        let task_patch: UpdateTaskPatch = serde_json::from_str(
            r#"{
                "start_date": null,
                "end_date": "2026-12-30",
                "quadrant_override": null
            }"#,
        )
        .unwrap();
        assert_eq!(task_patch.start_date, Some(None));
        assert_eq!(task_patch.end_date, Some(Some("2026-12-30".to_string())));
        assert_eq!(task_patch.quadrant_override, Some(None));
        assert_eq!(task_patch.list_id, None);
        assert_eq!(task_patch.recurrence_rule_json, None);

        let list_patch: UpdateListPatch =
            serde_json::from_str(r#"{"color": null}"#).unwrap();
        assert_eq!(list_patch.color, Some(None));
        assert_eq!(list_patch.folder_id, None);

        let habit_patch: UpdateHabitPatch =
            serde_json::from_str(r#"{"reminder_time": null}"#).unwrap();
        assert_eq!(habit_patch.reminder_time, Some(None));
        assert_eq!(habit_patch.color, None);
    }

    #[test]
    fn task_view_next7_days_serializes_as_next7_days() {
        let json = serde_json::to_string(&TaskView::Next7Days {
            from_date: "2026-12-25".to_string(),
        })
        .unwrap();
        assert_eq!(json, r#"{"next7_days":{"from_date":"2026-12-25"}}"#);
    }

    #[test]
    fn focus_runtime_snapshot_defaults_and_roundtrips_break_fields() {
        let legacy: FocusRuntimeSnapshot = serde_json::from_str(
            r#"{
                "active_session_id": null,
                "task_id": null,
                "title": "",
                "mode": "countdown",
                "phase": "break",
                "target_minutes": 25,
                "started_at_ms": 1000,
                "is_running": true,
                "updated_at_ms": 1001
            }"#,
        )
        .unwrap();
        assert_eq!(legacy.break_kind, None);
        assert_eq!(legacy.break_target_minutes, None);

        let full = FocusRuntimeSnapshot {
            break_kind: Some("long".to_string()),
            break_target_minutes: Some(15),
            ..legacy
        };
        let encoded = serde_json::to_string(&full).unwrap();
        let decoded: FocusRuntimeSnapshot = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.break_kind.as_deref(), Some("long"));
        assert_eq!(decoded.break_target_minutes, Some(15));
    }

    #[test]
    fn start_focus_for_reminder_in_db_binds_task_updates_runtime_and_dismisses() {
        let db = DidaDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "写周报".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some("09:00".into()),
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        let rem_id = task.reminders[0].id.clone();
        let fire_key = format!("{}::2026-12-25::{}", task.id, rem_id);
        let focus_runtime = Mutex::new(FocusRuntimeSnapshot::default());

        let (session, snapshot) = start_focus_for_reminder_in_db(
            &db,
            &focus_runtime,
            &fire_key,
            &task.id,
            "2026-12-25",
            &rem_id,
            "写周报",
            None,
        )
        .unwrap();

        assert_eq!(session.task_id.as_deref(), Some(task.id.as_str()));
        assert_eq!(session.title, "写周报");
        assert_eq!(session.mode, FocusMode::Countdown);
        assert_eq!(snapshot.active_session_id.as_deref(), Some(session.id.as_str()));
        assert_eq!(snapshot.task_id.as_deref(), Some(task.id.as_str()));
        assert_eq!(snapshot.phase, "focus");
        assert_eq!(snapshot.target_minutes, 25);
        assert!(snapshot.is_running);

        let dismissed: Option<i64> = db
            .conn()
            .query_row(
                "SELECT dismissed_at FROM reminder_fires WHERE fire_key = ?1",
                [&fire_key],
                |r| r.get(0),
            )
            .unwrap();
        assert!(dismissed.is_some());

        // Synthetic test:: reminder starts a free-focus session with task_id = None.
        let (test_session, test_snapshot) = start_focus_for_reminder_in_db(
            &db,
            &focus_runtime,
            "test::soft::123",
            "test-task-soft",
            "test",
            "test-reminder-soft",
            "",
            Some(15),
        )
        .unwrap();
        assert_eq!(test_session.task_id, None);
        assert_eq!(test_session.title, "专注测试");
        assert_eq!(test_snapshot.task_id, None);
        assert_eq!(test_snapshot.target_minutes, 15);
        assert!(test_snapshot.updated_at_ms > snapshot.updated_at_ms);

        // Dismissed real reminder no longer appears in upcoming.
        let upcoming = ReminderScheduler::list_upcoming(
            &db,
            &cal,
            Utc::now().timestamp_millis(),
            3_600_000,
            "Asia/Shanghai",
        )
        .unwrap();
        assert!(upcoming.is_empty());
    }

    #[test]
    fn start_focus_for_reminder_in_db_finishes_prior_active_session_without_orphaning() {
        let db = DidaDb::open_in_memory().unwrap();
        let task_a = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "任务 A".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                timezone: Some("Asia/Shanghai".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let task_b = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "任务 B".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some("09:00".into()),
                    mode: ReminderMode::Strong,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        // Case A: Prior session ran >= DEFAULT_MIN_PERSIST_SEC (180s) -> persisted with ended_at & duration_sec.
        let started_a = Utc::now().timestamp_millis() - 180_000;
        let session_a = FocusRepo::start(
            &db,
            Some(&task_a.id),
            "任务 A",
            FocusMode::Countdown,
            started_a,
        )
        .unwrap();
        let focus_runtime = Mutex::new(FocusRuntimeSnapshot {
            active_session_id: Some(session_a.id.clone()),
            task_id: Some(task_a.id.clone()),
            title: "任务 A".into(),
            mode: FocusMode::Countdown,
            phase: "focus".into(),
            target_minutes: 25,
            started_at_ms: Some(started_a),
            is_running: true,
            updated_at_ms: started_a,
            break_kind: None,
            break_target_minutes: None,
        });

        let rem_b_id = task_b.reminders[0].id.clone();
        let fire_key_b = format!("{}::2026-12-25::{}", task_b.id, rem_b_id);
        let (session_b, snap_b) = start_focus_for_reminder_in_db(
            &db,
            &focus_runtime,
            &fire_key_b,
            &task_b.id,
            "2026-12-25",
            &rem_b_id,
            "任务 B",
            None,
        )
        .unwrap();

        let (ended_a, dur_a, deleted_a): (Option<i64>, Option<i64>, Option<i64>) = db
            .conn()
            .query_row(
                "SELECT ended_at, duration_sec, deleted_at FROM focus_sessions WHERE id = ?1",
                [&session_a.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!(ended_a.is_some(), "prior >=60s session must be finished");
        assert!(dur_a.unwrap_or(0) >= 179, "elapsed duration must be saved");
        assert_eq!(deleted_a, None);
        assert_eq!(snap_b.active_session_id.as_deref(), Some(session_b.id.as_str()));

        // Case B: Switching again immediately (< DEFAULT_MIN_PERSIST_SEC) soft-deletes session_b instead of stranding it.
        let (session_c, snap_c) = start_focus_for_reminder_in_db(
            &db,
            &focus_runtime,
            "test::strong::456",
            "test-task-strong",
            "test",
            "test-reminder-strong",
            "紧急切换",
            Some(10),
        )
        .unwrap();
        let (ended_b, deleted_b): (Option<i64>, Option<i64>) = db
            .conn()
            .query_row(
                "SELECT ended_at, deleted_at FROM focus_sessions WHERE id = ?1",
                [&session_b.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(ended_b, None);
        assert!(deleted_b.is_some(), "short <60s prior session must be soft-deleted");

        let open_count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM focus_sessions WHERE ended_at IS NULL AND deleted_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(open_count, 1);
        assert_eq!(snap_c.active_session_id.as_deref(), Some(session_c.id.as_str()));
    }

    #[test]
    fn start_focus_for_reminder_in_db_rolls_back_atomically_on_invalid_fire_key_or_dismiss_failure() {
        let db = DidaDb::open_in_memory().unwrap();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "重要任务".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                timezone: Some("Asia/Shanghai".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some("09:00".into()),
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        let started_prior = Utc::now().timestamp_millis() - 120_000;
        let prior = FocusRepo::start(
            &db,
            Some(&task.id),
            "原有专注",
            FocusMode::Countdown,
            started_prior,
        )
        .unwrap();
        let initial_snap = FocusRuntimeSnapshot {
            active_session_id: Some(prior.id.clone()),
            task_id: Some(task.id.clone()),
            title: "原有专注".into(),
            mode: FocusMode::Countdown,
            phase: "focus".into(),
            target_minutes: 25,
            started_at_ms: Some(started_prior),
            is_running: true,
            updated_at_ms: started_prior,
            break_kind: None,
            break_target_minutes: None,
        };
        let focus_runtime = Mutex::new(initial_snap.clone());

        let sessions_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM focus_sessions", [], |r| r.get(0))
            .unwrap();
        let sync_ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();

        // 1. Invalid empty fire_key rejects cleanly before mutating DB or focus_runtime.
        let err = start_focus_for_reminder_in_db(
            &db,
            &focus_runtime,
            "",
            &task.id,
            "2026-12-25",
            &task.reminders[0].id,
            "重要任务",
            None,
        );
        assert!(err.is_err());

        let sessions_after_empty: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM focus_sessions", [], |r| r.get(0))
            .unwrap();
        let sync_ops_after_empty: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sessions_after_empty, sessions_before);
        assert_eq!(sync_ops_after_empty, sync_ops_before);
        assert_eq!(focus_runtime.lock().unwrap().clone(), initial_snap);

        // 2. DB failure during dismiss_in_tx rolls back both finish_in_tx and start_in_tx atomically.
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_dismiss_insert BEFORE INSERT ON reminder_fires
                 BEGIN
                     SELECT RAISE(ABORT, 'simulated dismiss failure');
                 END;",
            )
            .unwrap();
        let valid_key = format!("{}::2026-12-25::{}", task.id, task.reminders[0].id);
        let tx_err = start_focus_for_reminder_in_db(
            &db,
            &focus_runtime,
            &valid_key,
            &task.id,
            "2026-12-25",
            &task.reminders[0].id,
            "重要任务",
            None,
        );
        assert!(tx_err.is_err());

        let sessions_after_tx: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM focus_sessions", [], |r| r.get(0))
            .unwrap();
        let sync_ops_after_tx: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        let (prior_ended, prior_deleted): (Option<i64>, Option<i64>) = db
            .conn()
            .query_row(
                "SELECT ended_at, deleted_at FROM focus_sessions WHERE id = ?1",
                [&prior.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(sessions_after_tx, sessions_before);
        assert_eq!(sync_ops_after_tx, sync_ops_before);
        assert_eq!(prior_ended, None);
        assert_eq!(prior_deleted, None);
        assert_eq!(focus_runtime.lock().unwrap().clone(), initial_snap);
    }

    #[test]
    fn hydrate_focus_runtime_from_db_picks_up_external_open_session_and_preserves_memory_break() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "dida-hydrate-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = DidaDb::open(&dir.join("dida.db")).unwrap();

        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "深度写作".into(),
                ..Default::default()
            },
        )
        .unwrap();

        // Pure in-memory break state (no DB session) must stay untouched when DB has no open session.
        let break_snap = FocusRuntimeSnapshot {
            active_session_id: None,
            task_id: None,
            title: String::new(),
            mode: FocusMode::Countdown,
            phase: "break".to_string(),
            target_minutes: 25,
            started_at_ms: Some(1_735_000_000_000),
            is_running: true,
            updated_at_ms: 1_735_000_000_123,
            break_kind: Some("short".to_string()),
            break_target_minutes: Some(5),
        };
        let preserved = hydrate_focus_runtime_from_db(&db, &break_snap).unwrap();
        assert_eq!(preserved, break_snap);

        // Simulate Android JNI `startFocusFromReminder` writing directly to SQLite.
        let started_ms = chrono::Utc::now().timestamp_millis() - 5_000;
        let session = FocusRepo::start(
            &db,
            Some(&task.id),
            "深度写作",
            FocusMode::Countdown,
            started_ms,
        )
        .unwrap();

        let idle = FocusRuntimeSnapshot::default();
        let hydrated = hydrate_focus_runtime_from_db(&db, &idle).unwrap();
        assert!(hydrated.is_running);
        assert_eq!(hydrated.phase, "focus");
        assert_eq!(hydrated.active_session_id.as_deref(), Some(session.id.as_str()));
        assert_eq!(hydrated.task_id.as_deref(), Some(task.id.as_str()));
        assert_eq!(hydrated.title, "深度写作");
        assert_eq!(hydrated.started_at_ms, Some(started_ms));
        assert!(hydrated.updated_at_ms > idle.updated_at_ms);

        // When the DB session finishes externally, hydration reconciles back to idle.
        FocusRepo::finish(&db, &session.id, started_ms + 90_000, 60, None).unwrap();
        let cleared = hydrate_focus_runtime_from_db(&db, &hydrated).unwrap();
        assert!(!cleared.is_running);
        assert_eq!(cleared.active_session_id, None);
        assert!(cleared.updated_at_ms > hydrated.updated_at_ms);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_lan_client_status_redacts_device_token() {
        let db = DidaDb::open_in_memory().unwrap();
        let unpaired = load_lan_client_status(&db).unwrap();
        assert!(!unpaired.paired);
        assert_eq!(unpaired.host_device_id, None);
        assert_eq!(unpaired.host_addr, None);

        let secret_token = "super-secret-lan-bearer-token-99999";
        dida_core::LanClientConfigRepo::save(
            &db,
            &dida_core::LanClientConfig {
                host_device_id: "win-host-device-01".to_string(),
                host_addr: "192.168.1.88:47821".to_string(),
                device_token: secret_token.to_string(),
            },
        )
        .unwrap();

        let status = load_lan_client_status(&db).unwrap();
        assert!(status.paired);
        assert_eq!(status.host_device_id.as_deref(), Some("win-host-device-01"));
        assert_eq!(status.host_addr.as_deref(), Some("192.168.1.88:47821"));

        let serialized = serde_json::to_string(&status).unwrap();
        assert!(
            !serialized.contains(secret_token),
            "device_token leaked in serialized LanClientStatusResponse: {serialized}"
        );
        assert!(!serialized.contains("device_token"));

        dida_core::LanClientConfigRepo::clear(&db).unwrap();
        let after_clear = load_lan_client_status(&db).unwrap();
        assert!(!after_clear.paired);
    }
}
