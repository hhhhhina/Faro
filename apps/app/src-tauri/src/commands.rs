use std::sync::{Arc, Mutex};

use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use tauri::{AppHandle, Emitter, State};

use dida_core::{
    compute_quadrant, export_full_backup_json, import_full_backup_json,
    import_ics as core_import_ics, import_ticktick_csv as core_import_ticktick_csv,
    parse_quick_capture, preview_ics, preview_ticktick_csv, BackupRestoreMode,
    BackupRestoreSummary, BatchUndoEntry, CalendarRangeData, CreateHabitInput, CreateListInput,
    CreateTaskInput, DidaDb, DidaError, DueReminder, FocusMode, FocusRepo, FocusSession,
    FocusStats, Habit, HabitFrequency, HabitRepo, HabitSection, HabitStatusItem, HolidayCalendar,
    ImportPreview, ImportResult, List, ListRepo, ListTree, LocalAppearanceConfig,
    OccurrenceCompletionResult, PlanningEngine, Priority, Quadrant, QuickCaptureDraft,
    RecurrenceEngine, ReminderMode, ReminderScheduler, TagWithCount, Task, TaskFilter,
    TaskReminderInput, TaskRepo, ThemeConfig, ThemeRepo, UndoSummary, UpdateHabitInput,
    UpdateListInput, UpdateTaskInput, DEFAULT_MIN_PERSIST_SEC,
};

use crate::reminders::{self, OngoingReminders};
use crate::windows::{self, WidgetRuntimeInfo};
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
        }
    }
}

pub struct AppState {
    pub db: Arc<DidaDb>,
    pub cal: Arc<HolidayCalendar>,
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
pub fn list_create(state: State<'_, AppState>, input: CreateListInput) -> Result<List, String> {
    ListRepo::create_list(&state.db, input).map_err(err_to_string)
}

#[tauri::command]
pub fn list_update(
    state: State<'_, AppState>,
    id: String,
    input: UpdateListPatch,
) -> Result<List, String> {
    ListRepo::update_list(&state.db, &id, input.into()).map_err(err_to_string)
}

#[tauri::command]
pub fn list_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    ListRepo::delete_list(&state.db, &id).map_err(err_to_string)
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
pub fn task_create(state: State<'_, AppState>, input: CreateTaskInput) -> Result<Task, String> {
    TaskRepo::create(&state.db, input).map_err(err_to_string)
}

#[tauri::command]
pub fn task_update(
    state: State<'_, AppState>,
    id: String,
    input: UpdateTaskPatch,
) -> Result<Task, String> {
    TaskRepo::update(&state.db, &id, input.into()).map_err(err_to_string)
}

#[tauri::command]
pub fn task_complete(state: State<'_, AppState>, id: String) -> Result<Task, String> {
    TaskRepo::complete(&state.db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn task_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    TaskRepo::soft_delete(&state.db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn task_restore(state: State<'_, AppState>, id: String) -> Result<(), String> {
    TaskRepo::restore(&state.db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn occurrence_complete(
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
    RecurrenceEngine::complete_occurrence(&state.db, &task_id, &resolved_key, completed_at)
        .map_err(err_to_string)
}

#[tauri::command]
pub fn occurrence_skip(
    state: State<'_, AppState>,
    task_id: String,
    occurrence_key: String,
) -> Result<(), String> {
    RecurrenceEngine::skip_occurrence(&state.db, &task_id, &occurrence_key).map_err(err_to_string)
}

#[tauri::command]
pub fn occurrence_override(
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
    .map_err(err_to_string)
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
pub fn habit_create(state: State<'_, AppState>, input: CreateHabitInput) -> Result<Habit, String> {
    HabitRepo::create(&state.db, input).map_err(err_to_string)
}

#[tauri::command]
pub fn habit_update(
    state: State<'_, AppState>,
    id: String,
    input: UpdateHabitPatch,
) -> Result<Habit, String> {
    HabitRepo::update(&state.db, &id, input.into()).map_err(err_to_string)
}

#[tauri::command]
pub fn habit_archive(state: State<'_, AppState>, id: String) -> Result<Habit, String> {
    HabitRepo::archive(&state.db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn habit_checkin(
    state: State<'_, AppState>,
    habit_id: String,
    date: String,
    delta: i32,
) -> Result<HabitStatusItem, String> {
    HabitRepo::checkin(&state.db, &habit_id, &date, delta).map_err(err_to_string)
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
    state: State<'_, AppState>,
    session_id: String,
    ended_at_ms: Option<i64>,
    min_persist_sec: Option<u32>,
    note: Option<String>,
) -> Result<Option<FocusSession>, String> {
    let ended_at = ended_at_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    let min_sec = min_persist_sec.unwrap_or(DEFAULT_MIN_PERSIST_SEC);
    FocusRepo::finish(&state.db, &session_id, ended_at, min_sec, note.as_deref())
        .map_err(err_to_string)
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
    state: State<'_, AppState>,
    batch_id: Option<String>,
) -> Result<UndoSummary, String> {
    PlanningEngine::undo_batch(&state.db, batch_id.as_deref()).map_err(err_to_string)
}

#[tauri::command]
pub fn theme_get(state: State<'_, AppState>) -> Result<ThemeConfig, String> {
    ThemeRepo::load_theme(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn theme_save(state: State<'_, AppState>, config: ThemeConfig) -> Result<ThemeConfig, String> {
    ThemeRepo::save_theme(&state.db, &config).map_err(err_to_string)
}

#[tauri::command]
pub fn theme_export_json(state: State<'_, AppState>) -> Result<String, String> {
    ThemeRepo::load_theme(&state.db)
        .map(|cfg| cfg.export_json())
        .map_err(err_to_string)
}

#[tauri::command]
pub fn theme_import_json(state: State<'_, AppState>, raw: String) -> Result<ThemeConfig, String> {
    let cfg = ThemeConfig::import_json(&raw).map_err(err_to_string)?;
    ThemeRepo::save_theme(&state.db, &cfg).map_err(err_to_string)
}

#[tauri::command]
pub fn local_appearance_get(state: State<'_, AppState>) -> Result<LocalAppearanceConfig, String> {
    ThemeRepo::load_local_appearance(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn local_appearance_save(
    state: State<'_, AppState>,
    config: LocalAppearanceConfig,
) -> Result<LocalAppearanceConfig, String> {
    ThemeRepo::save_local_appearance(&state.db, &config).map_err(err_to_string)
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
}

fn clear_active_alert_if_match(state: &AppState, fire_key: &str) {
    if let Ok(mut guard) = state.active_alert.lock() {
        if guard.as_ref().is_some_and(|alert| alert.fire_key == fire_key) {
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
pub fn widget_list_state(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<WidgetRuntimeInfo>, String> {
    windows::list_widgets_state(&app, &state.db)
}

#[tauri::command]
pub fn widget_toggle(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    open: Option<bool>,
) -> Result<WidgetRuntimeInfo, String> {
    windows::open_or_toggle_widget(&app, &state.db, &kind, open)
}

#[tauri::command]
pub fn widget_set_locked(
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
pub fn quick_capture_toggle(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    windows::toggle_quick_capture(&app, &state.db)
}

#[tauri::command]
pub fn autostart_get() -> Result<bool, String> {
    desktop_win::autostart_is_enabled()
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let actual = desktop_win::set_autostart(enabled)?;
    tray::sync_autostart_check(&app, actual);
    Ok(actual)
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
    Ok(())
}

#[tauri::command]
pub fn reminder_test(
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

#[tauri::command]
pub fn focus_runtime_get(state: State<'_, AppState>) -> Result<FocusRuntimeSnapshot, String> {
    state
        .focus_runtime
        .lock()
        .map(|guard| guard.clone())
        .map_err(|_| "failed to lock focus_runtime state".to_string())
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
        *guard = snapshot.clone();
    }
    let _ = app.emit("dida://focus-sync", &snapshot);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dida_core::TaskView;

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
}
