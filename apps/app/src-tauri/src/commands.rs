use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use faro_core::{
    compute_quadrant, export_full_backup_json, generate_random_hex, import_full_backup_json,
    import_ics as core_import_ics, import_ticktick_csv as core_import_ticktick_csv,
    parse_quick_capture, preview_ics, preview_ticktick_csv, AgentMemory, AiAcceptAllOutcome,
    AiDumpCandidate, AiHubRepo, AiHubStatus, AiProposal, AiProposalAcceptOutcome,
    AiProviderPreset, AiProviderPublicConfig, AiProviderRepo, AiRequest, AiRequestKind,
    AiScoutResult, AiWritePolicy, AppPreferences,
    BackupRestoreMode, BackupRestoreSummary, BatchUndoEntry, BrainDumpItem,
    BrainDumpResolveResult, BrainDumpStatus, CalendarRangeData, CreateHabitInput, CreateListInput,
    CreateTaskInput, CreateWishInput, DeviceRegistry, DeviceReminderPolicy,
    DeviceReminderPolicyRepo, DeviceReminderSettings, DiagnoseAction, FaroDb, FaroError,
    DueReminder, EconomyRepo, EconomySummary, FocusBrief, FocusMode, FocusRepo, FocusSession,
    FocusStats, Habit, HabitFrequency, HabitRepo, HabitSection, HabitStatusItem, HolidayCalendar,
    ImportPreview, ImportResult, LanClientConfigRepo, LanSyncClient, LedgerEntry, List, ListRepo,
    ListTree, LocalAppearanceConfig, LootDropResult, TaskFailureResult, McpPublicConfig, MemoryRepo,
    OccurrenceCompletionResult, PairedDevice, PairingSessionPublic, PlanningEngine, Priority,
    Quadrant, QuickCaptureDraft, RecurrenceEngine, ReminderMode, ReminderScheduler,
    ReminderSoundPreset, ResistanceLevel, SettingsCatalogEntry, SettingsRepo, TagWithCount, Task, TaskFilter,
    TaskReminderInput, TaskRepo, ThemeConfig, ThemeRepo, UndoSummary, UpdateHabitInput,
    UpdateListInput, UpdateTaskInput, UpdateWishInput, VaultCrypto, VaultKey, WebDavConfigRepo,
    WebDavPublicConfig, WebDavSyncAdapter, WebDavSyncSummary, Wish, WishRedeemResult,
    DEFAULT_MIN_PERSIST_SEC, MAX_CUSTOM_SOUND_BYTES, MCP_ACCESS_CONFIG_META_KEY,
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
    pub resistance_level: Option<ResistanceLevel>,
    #[serde(default)]
    pub postpone_days: Option<i64>,
    #[serde(default)]
    pub ice_broken: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub ice_broken_at: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub micro_step_0: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub prep_draft_md: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub waiting_reason: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub reminder_message: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub reward_points: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub estimated_minutes: Option<Option<i64>>,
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
            resistance_level: patch.resistance_level,
            postpone_days: patch.postpone_days,
            ice_broken: patch.ice_broken,
            ice_broken_at: patch.ice_broken_at,
            micro_step_0: patch.micro_step_0,
            prep_draft_md: patch.prep_draft_md,
            waiting_reason: patch.waiting_reason,
            reminder_message: patch.reminder_message,
            reward_points: patch.reward_points,
            estimated_minutes: patch.estimated_minutes,
            failed_at: None,
            completion_outcome: None,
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
    pub db: Arc<FaroDb>,
    pub cal: Arc<HolidayCalendar>,
    pub sync_service: Arc<SyncService>,
    pub sounds_dir: PathBuf,
    pub active_alert: Mutex<Option<DueReminder>>,
    pub ongoing_reminders: Mutex<OngoingReminders>,
    pub focus_runtime: Mutex<FocusRuntimeSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EisenhowerTaskItem {
    pub task: Task,
    pub quadrant: Quadrant,
}

fn err_to_string(err: FaroError) -> String {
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
        Err(FaroError::NotFound(_)) => Ok(None),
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
pub fn task_uncomplete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Task, String> {
    let task = TaskRepo::uncomplete(&state.db, &id).map_err(err_to_string)?;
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
    db: &FaroDb,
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
    let _ = app.emit("faro://widget-style-changed", ());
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
    let _ = app.emit("faro://widget-style-changed", ());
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
    let _ = app.emit("faro://widget-style-changed", ());
    Ok(saved)
}

fn resolve_tz_arg(tz: Option<String>) -> String {
    tz.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(reminders::resolve_default_tz)
}

fn emit_local_data_changed(app: &AppHandle) {
    let _ = app.emit("faro://data-changed", ());
}

fn emit_data_changed(app: &AppHandle) {
    let _ = app.emit("faro://data-changed", ());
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
    db: &FaroDb,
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
    let default_focus = SettingsRepo::load_preferences(db)
        .map(|p| p.default_focus_minutes)
        .unwrap_or(25);
    let safe_target_minutes = target_minutes
        .filter(|&m| m > 0)
        .unwrap_or(default_focus)
        .clamp(1, 180);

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
                    Ok(_) | Err(FaroError::NotFound(_)) => {}
                    Err(FaroError::Validation(msg))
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
    let _ = app.emit("faro://focus-sync", &snapshot);
    emit_data_changed(&app);
    #[cfg(desktop)]
    if let Err(err) = windows::open_or_toggle_widget(&app, &state.db, "capsule", Some(true)) {
        eprintln!("[faro-app] warning: failed to open capsule widget: {err}");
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
    db: &FaroDb,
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
    let _ = app.emit("faro://focus-sync", &snapshot);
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

pub(crate) fn load_lan_client_status(db: &FaroDb) -> Result<LanClientStatusResponse, String> {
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
                "Faro Client".to_string()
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
        let _ = app.emit("faro://widget-style-changed", ());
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
        let _ = app.emit("faro://widget-style-changed", ());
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
        let _ = app.emit("faro://widget-style-changed", ());
    }
    Ok(summary)
}

// =============================================================================
// Economy, Wishes, Prep, Diagnosis & 5-Min Icebreaker
// =============================================================================

#[tauri::command]
pub fn economy_summary(
    state: State<'_, AppState>,
    today_date: String,
) -> Result<EconomySummary, String> {
    EconomyRepo::get_summary(&state.db, &today_date).map_err(err_to_string)
}

#[tauri::command]
pub fn economy_ledger_list(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<LedgerEntry>, String> {
    EconomyRepo::list_ledger(&state.db, limit.unwrap_or(50)).map_err(err_to_string)
}

#[tauri::command]
pub fn economy_claim_icebreaker(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    today_date: String,
) -> Result<LootDropResult, String> {
    let res = EconomyRepo::claim_icebreaker_reward(&state.db, &task_id, &today_date)
        .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(res)
}

#[tauri::command]
pub fn economy_claim_task_completion(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    today_date: String,
) -> Result<LootDropResult, String> {
    let res = EconomyRepo::claim_task_completion_reward(&state.db, &task_id, &today_date, None)
        .map_err(err_to_string)?;
    clear_active_alert_for_task(&state, &task_id, None);
    reminders::prune_ongoing_for_task(&app, &state, &task_id, None);
    emit_data_changed(&app);
    Ok(res)
}

#[tauri::command]
pub fn economy_record_task_failure(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    today_date: String,
    occurrence_key: Option<String>,
) -> Result<TaskFailureResult, String> {
    let res = EconomyRepo::record_task_failure(
        &state.db,
        &task_id,
        &today_date,
        occurrence_key.as_deref(),
    )
    .map_err(err_to_string)?;
    clear_active_alert_for_task(&state, &task_id, occurrence_key.as_deref());
    reminders::prune_ongoing_for_task(&app, &state, &task_id, occurrence_key.as_deref());
    emit_data_changed(&app);
    Ok(res)
}

#[tauri::command]
pub fn economy_reverse_task_failure(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    today_date: String,
    occurrence_key: Option<String>,
) -> Result<Option<LedgerEntry>, String> {
    let res = EconomyRepo::reverse_task_failure(
        &state.db,
        &task_id,
        &today_date,
        occurrence_key.as_deref(),
    )
    .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(res)
}

#[tauri::command]
pub fn wish_list(
    state: State<'_, AppState>,
    include_archived: Option<bool>,
) -> Result<Vec<Wish>, String> {
    EconomyRepo::list_wishes(&state.db, include_archived.unwrap_or(false)).map_err(err_to_string)
}

#[tauri::command]
pub fn wish_create(
    app: AppHandle,
    state: State<'_, AppState>,
    input: CreateWishInput,
) -> Result<Wish, String> {
    let wish = EconomyRepo::create_wish(&state.db, input).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(wish)
}

#[tauri::command]
pub fn wish_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    input: UpdateWishInput,
) -> Result<Wish, String> {
    let wish = EconomyRepo::update_wish(&state.db, &id, input).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(wish)
}

#[tauri::command]
pub fn wish_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    EconomyRepo::delete_wish(&state.db, &id).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(true)
}

#[tauri::command]
pub fn wish_lock_t3(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Wish, String> {
    let wish = EconomyRepo::lock_t3_wish(&state.db, &id).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(wish)
}

#[tauri::command]
pub fn wish_redeem(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    today_date: String,
) -> Result<WishRedeemResult, String> {
    let trimmed_date = today_date.trim();
    if !trimmed_date.is_empty() {
        parse_naive_date("today_date", trimmed_date)?;
    }
    let mut res = EconomyRepo::redeem_wish(&state.db, &id).map_err(err_to_string)?;
    if !trimmed_date.is_empty() {
        res.summary = EconomyRepo::get_summary(&state.db, trimmed_date).map_err(err_to_string)?;
    }
    emit_data_changed(&app);
    Ok(res)
}

#[tauri::command]
pub fn task_attach_prep(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    micro_step_0: Option<String>,
    prep_draft_md: Option<String>,
    resistance_level: Option<ResistanceLevel>,
) -> Result<Task, String> {
    let task = TaskRepo::attach_prep(
        &state.db,
        &task_id,
        micro_step_0,
        prep_draft_md,
        resistance_level,
    )
    .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(task)
}

#[tauri::command]
pub fn task_diagnose(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    action: DiagnoseAction,
    detail: Option<String>,
) -> Result<Task, String> {
    let task = TaskRepo::diagnose(&state.db, &task_id, action, detail).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(task)
}

pub(crate) fn start_icebreaker_in_db(
    db: &FaroDb,
    focus_runtime: &Mutex<FocusRuntimeSnapshot>,
    fire_key: &str,
    task_id: &str,
    occurrence_key: &str,
    reminder_id: &str,
    title: &str,
) -> Result<FocusRuntimeSnapshot, String> {
    let has_full_reminder_identity = fire_key.starts_with("test::")
        || (!fire_key.trim().is_empty()
            && !task_id.trim().is_empty()
            && !occurrence_key.trim().is_empty()
            && !reminder_id.trim().is_empty());

    let default_icebreaker = SettingsRepo::load_preferences(db)
        .map(|p| p.default_icebreaker_minutes)
        .unwrap_or(5)
        .clamp(1, 30);

    if has_full_reminder_identity {
        let (_session, snapshot) = start_focus_for_reminder_in_db(
            db,
            focus_runtime,
            fire_key,
            task_id,
            occurrence_key,
            reminder_id,
            title,
            Some(default_icebreaker),
        )?;
        return Ok(snapshot);
    }

    let now_ms = Utc::now().timestamp_millis();
    let resolved_task_id = {
        let t = task_id.trim();
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    };
    let resolved_title = {
        let trimmed = title.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else if let Some(tid) = resolved_task_id {
            TaskRepo::get(db, tid)
                .map(|t| t.title)
                .unwrap_or_else(|_| "5 分钟破冰".to_string())
        } else {
            "5 分钟破冰".to_string()
        }
    };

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
                    Ok(_) | Err(FaroError::NotFound(_)) => {}
                    Err(FaroError::Validation(msg))
                        if msg.contains("already finished")
                            || msg.contains("deleted focus session") => {}
                    Err(err) => return Err(err),
                }
            }
            FocusRepo::start_in_tx(
                db,
                tx,
                resolved_task_id,
                &resolved_title,
                FocusMode::Countdown,
                now_ms,
            )
        })
        .map_err(err_to_string)?;

    let next_ts = now_ms.max(guard.updated_at_ms.saturating_add(1));
    let snapshot = FocusRuntimeSnapshot {
        active_session_id: Some(session.id.clone()),
        task_id: session.task_id.clone(),
        title: session.title.clone(),
        mode: FocusMode::Countdown,
        phase: "focus".to_string(),
        target_minutes: default_icebreaker,
        started_at_ms: Some(now_ms),
        is_running: true,
        updated_at_ms: next_ts,
        break_kind: None,
        break_target_minutes: None,
    };
    *guard = snapshot.clone();
    Ok(snapshot)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn reminder_start_icebreaker(
    app: AppHandle,
    state: State<'_, AppState>,
    fire_key: String,
    task_id: String,
    occurrence_key: String,
    reminder_id: String,
    title: String,
) -> Result<FocusRuntimeSnapshot, String> {
    let snapshot = start_icebreaker_in_db(
        &state.db,
        &state.focus_runtime,
        &fire_key,
        &task_id,
        &occurrence_key,
        &reminder_id,
        &title,
    )?;
    if !fire_key.trim().is_empty() {
        clear_active_alert_if_match(&state, &fire_key);
        reminders::remove_ongoing_and_refresh_tooltip(&app, &state, &fire_key);
    }
    let _ = app.emit("faro://focus-sync", &snapshot);
    let _ = app.emit("focus-runtime-changed", &snapshot);
    emit_data_changed(&app);
    #[cfg(desktop)]
    if let Err(err) = windows::open_or_toggle_widget(&app, &state.db, "capsule", Some(true)) {
        eprintln!("[faro-app] warning: failed to open capsule widget: {err}");
    }
    Ok(snapshot)
}

// =============================================================================
// Memory Hub, Brain Dump, MCP & AI Provider
// =============================================================================

#[tauri::command]
pub fn memory_focus_brief(
    state: State<'_, AppState>,
    today_date: String,
) -> Result<FocusBrief, String> {
    let tz = reminders::resolve_default_tz();
    MemoryRepo::build_focus_brief(&state.db, &today_date, &tz).map_err(err_to_string)
}

#[tauri::command]
pub fn memory_list(
    state: State<'_, AppState>,
    include_muted: Option<bool>,
) -> Result<Vec<AgentMemory>, String> {
    MemoryRepo::list_memories(&state.db, include_muted.unwrap_or(false)).map_err(err_to_string)
}

#[tauri::command]
pub fn memory_upsert(
    app: AppHandle,
    state: State<'_, AppState>,
    topic: String,
    summary: String,
    source_agent: Option<String>,
) -> Result<AgentMemory, String> {
    let source = source_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("user");
    let mem = MemoryRepo::upsert_memory(&state.db, &topic, &summary, source)
        .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(mem)
}

#[tauri::command]
pub fn memory_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    topic: Option<String>,
    summary: Option<String>,
    muted: Option<bool>,
) -> Result<AgentMemory, String> {
    let mem = MemoryRepo::update_memory(&state.db, &id, topic, summary, muted)
        .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(mem)
}

#[tauri::command]
pub fn memory_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    MemoryRepo::delete_memory(&state.db, &id).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(true)
}

#[tauri::command]
pub fn brain_dump_add(
    app: AppHandle,
    state: State<'_, AppState>,
    raw_text: String,
    source: Option<String>,
) -> Result<BrainDumpItem, String> {
    let src = source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("quick_capture");
    let item = MemoryRepo::add_brain_dump(&state.db, &raw_text, src).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(item)
}

#[tauri::command]
pub fn brain_dump_list(
    state: State<'_, AppState>,
    status: Option<String>,
) -> Result<Vec<BrainDumpItem>, String> {
    match status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        None | Some("all") => MemoryRepo::list_brain_dumps(&state.db, true).map_err(err_to_string),
        Some("pending") => MemoryRepo::list_brain_dumps(&state.db, false).map_err(err_to_string),
        Some(other) => {
            let target = BrainDumpStatus::parse(other).map_err(err_to_string)?;
            let all = MemoryRepo::list_brain_dumps(&state.db, true).map_err(err_to_string)?;
            Ok(all.into_iter().filter(|item| item.status == target).collect())
        }
    }
}

#[tauri::command]
pub fn brain_dump_resolve(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    tasks: Option<Vec<CreateTaskInput>>,
    today_date: String,
) -> Result<BrainDumpResolveResult, String> {
    let trimmed_date = today_date.trim();
    if !trimmed_date.is_empty() {
        parse_naive_date("today_date", trimmed_date)?;
    }
    let tz = reminders::resolve_default_tz();
    let res = MemoryRepo::resolve_brain_dump(&state.db, &id, tasks, &tz, "user")
        .map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(res)
}

#[tauri::command]
pub fn brain_dump_dismiss(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<BrainDumpItem, String> {
    let item = MemoryRepo::dismiss_brain_dump(&state.db, &id).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(item)
}

pub(crate) fn save_mcp_config_granular(
    db: &FaroDb,
    enabled: bool,
    rotate_read_token: Option<bool>,
    rotate_read_write_token: Option<bool>,
    webhook_url: Option<String>,
) -> Result<McpPublicConfig, String> {
    let rot_read = rotate_read_token.unwrap_or(false);
    let rot_rw = rotate_read_write_token.unwrap_or(false);
    let webhook_arg = webhook_url.map(|raw| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    });

    if rot_read == rot_rw {
        return MemoryRepo::save_mcp_config(db, enabled, rot_read, webhook_arg)
            .map_err(err_to_string);
    }

    // First update enabled / webhook_url and ensure initial tokens exist when enabling.
    MemoryRepo::save_mcp_config(db, enabled, false, webhook_arg).map_err(err_to_string)?;
    let mut cfg = MemoryRepo::load_mcp_config(db).map_err(err_to_string)?;
    if rot_read {
        cfg.read_token = generate_random_hex(32).map_err(err_to_string)?;
    }
    if rot_rw {
        cfg.read_write_token = generate_random_hex(32).map_err(err_to_string)?;
    }
    let serialized = serde_json::to_string(&cfg)
        .map_err(|e| format!("failed to serialize mcp_access_config: {e}"))?;
    let now = Utc::now().timestamp_millis();
    // Device-local only: never emit sync_ops or advance HLC.
    db.with_immediate_tx(|tx| {
        tx.execute(
            "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?3, NULL)
             ON CONFLICT(key) DO UPDATE SET
                 value = excluded.value,
                 updated_at = excluded.updated_at,
                 deleted_at = NULL",
            (MCP_ACCESS_CONFIG_META_KEY, serialized.as_str(), now),
        )?;
        Ok(())
    })
    .map_err(err_to_string)?;
    Ok(cfg.to_public(true))
}

#[tauri::command]
pub fn mcp_config_get(
    state: State<'_, AppState>,
    reveal_tokens: Option<bool>,
) -> Result<McpPublicConfig, String> {
    MemoryRepo::load_mcp_public_config(&state.db, reveal_tokens.unwrap_or(false))
        .map_err(err_to_string)
}

#[tauri::command]
pub fn mcp_config_save(
    state: State<'_, AppState>,
    enabled: bool,
    rotate_read_token: Option<bool>,
    rotate_read_write_token: Option<bool>,
    webhook_url: Option<String>,
) -> Result<McpPublicConfig, String> {
    save_mcp_config_granular(
        &state.db,
        enabled,
        rotate_read_token,
        rotate_read_write_token,
        webhook_url,
    )
}

#[tauri::command]
pub fn ai_provider_get(state: State<'_, AppState>) -> Result<AiProviderPublicConfig, String> {
    AiProviderRepo::load_public(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn ai_provider_save(
    state: State<'_, AppState>,
    enabled: bool,
    preset: AiProviderPreset,
    base_url: String,
    model: String,
    api_key: Option<String>,
    clear_api_key: Option<bool>,
) -> Result<AiProviderPublicConfig, String> {
    let clear_key = clear_api_key.unwrap_or(false);
    let effective_key = if clear_key {
        None
    } else {
        api_key.filter(|k| !k.trim().is_empty())
    };
    AiProviderRepo::save_partial(
        &state.db,
        Some(enabled),
        Some(preset),
        Some(base_url),
        Some(model),
        effective_key,
        clear_key,
    )
    .map_err(err_to_string)
}

#[tauri::command]
pub async fn ai_scout_task(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
    apply_to_task: Option<bool>,
) -> Result<AiScoutResult, String> {
    let db = Arc::clone(&state.db);
    let should_apply = apply_to_task.unwrap_or(true);
    let tid = task_id.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let scout = AiProviderRepo::scout_task(&db, &tid).map_err(err_to_string)?;
        if should_apply {
            TaskRepo::attach_prep(
                &db,
                &tid,
                Some(scout.micro_step_0.clone()),
                Some(scout.prep_draft_md.clone()),
                Some(scout.suggested_resistance),
            )
            .map_err(err_to_string)?;
        }
        Ok::<AiScoutResult, String>(scout)
    })
    .await
    .map_err(|err| format!("AI scout task failed: {err}"))??;

    if should_apply {
        emit_data_changed(&app);
    }
    Ok(result)
}

#[tauri::command]
pub async fn ai_organize_brain_dump(
    state: State<'_, AppState>,
    dump_id: String,
    today_date: String,
) -> Result<Vec<AiDumpCandidate>, String> {
    let trimmed_date = today_date.trim().to_string();
    let now_ms = if trimmed_date.is_empty() {
        Utc::now().timestamp_millis()
    } else {
        let d = parse_naive_date("today_date", &trimmed_date)?;
        d.and_hms_opt(12, 0, 0)
            .expect("valid noon")
            .and_utc()
            .timestamp_millis()
    };
    let tz = reminders::resolve_default_tz();
    let db = Arc::clone(&state.db);

    tauri::async_runtime::spawn_blocking(move || {
        let dump = MemoryRepo::list_brain_dumps(&db, true)
            .map_err(err_to_string)?
            .into_iter()
            .find(|item| item.id == dump_id)
            .ok_or_else(|| format!("brain dump '{dump_id}' not found"))?;
        let (candidates, _used_ai) =
            AiProviderRepo::organize_dump(&db, &dump.raw_text, now_ms, &tz)
                .map_err(err_to_string)?;
        Ok::<Vec<AiDumpCandidate>, String>(candidates)
    })
    .await
    .map_err(|err| format!("AI brain dump organize task failed: {err}"))?
}

// =============================================================================
// Preferences, Device Reminder Settings & Custom Sound Storage
// =============================================================================

const ALLOWED_SOUND_EXTS: &[&str] = &["mp3", "wav", "ogg", "m4a", "flac"];
const BASE64_TABLE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn sound_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "mp3" => Some("audio/mpeg"),
        "wav" => Some("audio/wav"),
        "ogg" => Some("audio/ogg"),
        "m4a" => Some("audio/mp4"),
        "flac" => Some("audio/flac"),
        _ => None,
    }
}

fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(BASE64_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(BASE64_TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64_TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(BASE64_TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn decode_base64_byte(b: u8) -> Result<u8, String> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(format!("invalid base64 character: 0x{b:02x}")),
    }
}

pub(crate) fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    let max_b64_len = ((MAX_CUSTOM_SOUND_BYTES + 2) / 3) * 4;
    if cleaned.len() > max_b64_len {
        return Err(format!(
            "custom sound exceeds maximum allowed size of {} bytes",
            MAX_CUSTOM_SOUND_BYTES
        ));
    }
    if cleaned.len() % 4 != 0 {
        return Err("invalid base64 length".into());
    }
    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    for (idx, chunk) in cleaned.chunks_exact(4).enumerate() {
        let is_last = idx + 1 == cleaned.len() / 4;
        let pad_count = chunk.iter().rev().take_while(|&&b| b == b'=').count();
        if pad_count > 2 || (pad_count > 0 && !is_last) {
            return Err("invalid base64 padding".into());
        }
        let v0 = decode_base64_byte(chunk[0])?;
        let v1 = decode_base64_byte(chunk[1])?;
        let v2 = if chunk[2] == b'=' {
            0
        } else {
            decode_base64_byte(chunk[2])?
        };
        let v3 = if chunk[3] == b'=' {
            0
        } else {
            decode_base64_byte(chunk[3])?
        };
        out.push((v0 << 2) | (v1 >> 4));
        if chunk[2] != b'=' {
            out.push((v1 << 4) | (v2 >> 2));
        }
        if chunk[3] != b'=' {
            out.push((v2 << 6) | v3);
        }
    }
    Ok(out)
}

fn remove_custom_sound_files(sounds_dir: &Path, keep_filename: Option<&str>) {
    for ext in ALLOWED_SOUND_EXTS {
        let candidate = format!("custom.{ext}");
        if keep_filename.is_some_and(|keep| keep.eq_ignore_ascii_case(&candidate)) {
            continue;
        }
        let path = sounds_dir.join(candidate);
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn write_custom_sound_atomic(
    sounds_dir: &Path,
    ext: &str,
    raw_bytes: &[u8],
) -> Result<String, String> {
    std::fs::create_dir_all(sounds_dir)
        .map_err(|err| format!("failed to create sounds directory: {err}"))?;
    let stored_filename = format!("custom.{ext}");
    let target_path = sounds_dir.join(&stored_filename);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = sounds_dir.join(format!(".custom.{}.{nanos}.tmp", std::process::id()));

    let write_res = (|| -> Result<(), std::io::Error> {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(raw_bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("failed to write custom sound file: {err}"));
    }
    if let Err(err) = std::fs::rename(&tmp_path, &target_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("failed to finalize custom sound file: {err}"));
    }
    Ok(stored_filename)
}

pub fn import_custom_sound_bytes(
    sounds_dir: &Path,
    db: &FaroDb,
    filename: &str,
    raw_bytes: &[u8],
) -> Result<DeviceReminderSettings, String> {
    let clean_name = SettingsRepo::validate_custom_sound_filename(filename).map_err(err_to_string)?;
    let ext = Path::new(&clean_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| ALLOWED_SOUND_EXTS.contains(&e.as_str()))
        .ok_or_else(|| "unsupported audio format; expected mp3|wav|ogg|m4a|flac".to_string())?;
    if raw_bytes.is_empty() {
        return Err("custom sound file cannot be empty".into());
    }
    if raw_bytes.len() > MAX_CUSTOM_SOUND_BYTES {
        return Err(format!(
            "custom sound file exceeds maximum size of {} bytes",
            MAX_CUSTOM_SOUND_BYTES
        ));
    }

    let mut settings = SettingsRepo::load_device_reminder_settings(db).map_err(err_to_string)?;
    let previous_file = settings.custom_sound_file.clone();
    let stored_filename = write_custom_sound_atomic(sounds_dir, &ext, raw_bytes)?;
    settings.custom_sound_file = Some(stored_filename.clone());
    settings.custom_sound_name = Some(clean_name);
    match SettingsRepo::save_device_reminder_settings(db, &settings) {
        Ok(saved) => {
            remove_custom_sound_files(sounds_dir, Some(&stored_filename));
            Ok(saved)
        }
        Err(err) => {
            if previous_file
                .as_deref()
                .is_none_or(|prev| !prev.eq_ignore_ascii_case(&stored_filename))
            {
                let _ = std::fs::remove_file(sounds_dir.join(&stored_filename));
            }
            Err(err_to_string(err))
        }
    }
}

pub fn import_custom_sound_from_disk_path(
    sounds_dir: &Path,
    source_path: &str,
) -> faro_core::Result<(String, String)> {
    let trimmed = SettingsRepo::validate_local_import_path(source_path)?;
    let path = Path::new(trimmed);
    let display_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| FaroError::Validation("invalid custom sound filename".into()))?
        .to_string();
    let clean_name = SettingsRepo::validate_custom_sound_filename(&display_name)?;
    let ext = Path::new(&clean_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| ALLOWED_SOUND_EXTS.contains(&e.as_str()))
        .ok_or_else(|| {
            FaroError::Validation(
                "unsupported audio format; expected mp3|wav|ogg|m4a|flac".into(),
            )
        })?;

    let meta = std::fs::metadata(path).map_err(|err| {
        FaroError::Validation(format!("failed to inspect custom sound file: {err}"))
    })?;
    if !meta.is_file() {
        return Err(FaroError::Validation(
            "custom sound source path must be a regular file".into(),
        ));
    }
    if meta.len() == 0 {
        return Err(FaroError::Validation(
            "custom sound file cannot be empty".into(),
        ));
    }
    if meta.len() > MAX_CUSTOM_SOUND_BYTES as u64 {
        return Err(FaroError::Validation(format!(
            "custom sound file exceeds maximum size of {} bytes",
            MAX_CUSTOM_SOUND_BYTES
        )));
    }

    let file = std::fs::File::open(path).map_err(|err| {
        FaroError::Validation(format!("failed to open custom sound file: {err}"))
    })?;
    let mut raw_bytes = Vec::new();
    file.take((MAX_CUSTOM_SOUND_BYTES as u64) + 1)
        .read_to_end(&mut raw_bytes)
        .map_err(|err| FaroError::Validation(format!("failed to read custom sound file: {err}")))?;
    if raw_bytes.is_empty() {
        return Err(FaroError::Validation(
            "custom sound file cannot be empty".into(),
        ));
    }
    if raw_bytes.len() > MAX_CUSTOM_SOUND_BYTES {
        return Err(FaroError::Validation(format!(
            "custom sound file exceeds maximum size of {} bytes",
            MAX_CUSTOM_SOUND_BYTES
        )));
    }

    let stored_filename = write_custom_sound_atomic(sounds_dir, &ext, &raw_bytes)
        .map_err(FaroError::Validation)?;
    Ok((stored_filename, clean_name))
}

pub fn read_custom_sound_data_url(
    sounds_dir: &Path,
    db: &FaroDb,
) -> Result<Option<String>, String> {
    let settings = SettingsRepo::load_device_reminder_settings(db).map_err(err_to_string)?;
    let Some(file_name) = settings.custom_sound_file.as_deref() else {
        return Ok(None);
    };
    let valid_name = SettingsRepo::validate_custom_sound_filename(file_name).map_err(err_to_string)?;
    let ext = Path::new(&valid_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let mime = sound_mime_for_ext(&ext)
        .ok_or_else(|| format!("unsupported custom sound extension: {ext}"))?;
    let path = sounds_dir.join(&valid_name);
    if !path.exists() {
        return Ok(None);
    }
    let file = std::fs::File::open(&path)
        .map_err(|err| format!("failed to open custom sound file: {err}"))?;
    let mut raw_bytes = Vec::new();
    file.take((MAX_CUSTOM_SOUND_BYTES as u64) + 1)
        .read_to_end(&mut raw_bytes)
        .map_err(|err| format!("failed to read custom sound file: {err}"))?;
    if raw_bytes.is_empty() {
        return Ok(None);
    }
    if raw_bytes.len() > MAX_CUSTOM_SOUND_BYTES {
        return Err(format!(
            "custom sound file exceeds maximum size of {} bytes",
            MAX_CUSTOM_SOUND_BYTES
        ));
    }
    Ok(Some(format!(
        "data:{mime};base64,{}",
        encode_base64(&raw_bytes)
    )))
}

pub fn clear_custom_sound(
    sounds_dir: &Path,
    db: &FaroDb,
) -> Result<DeviceReminderSettings, String> {
    let mut settings = SettingsRepo::load_device_reminder_settings(db).map_err(err_to_string)?;
    settings.custom_sound_file = None;
    settings.custom_sound_name = None;
    if settings.sound_preset == ReminderSoundPreset::Custom {
        settings.sound_preset = ReminderSoundPreset::ChimeSoft;
    }
    if settings.strong_sound_preset == ReminderSoundPreset::Custom {
        settings.strong_sound_preset = ReminderSoundPreset::AlarmPulse;
    }
    let saved = SettingsRepo::save_device_reminder_settings(db, &settings).map_err(err_to_string)?;
    if sounds_dir.exists() {
        remove_custom_sound_files(sounds_dir, None);
    }
    Ok(saved)
}

fn emit_local_reminder_settings_changed(app: &AppHandle) {
    let _ = app.emit("faro://widget-style-changed", ());
    let _ = app.emit("faro://data-changed", ());
    reminders::notify_worker(app);
}

#[tauri::command]
pub fn settings_catalog_get() -> Vec<SettingsCatalogEntry> {
    faro_core::settings_catalog()
}

#[tauri::command]
pub fn app_preferences_get(state: State<'_, AppState>) -> Result<AppPreferences, String> {
    SettingsRepo::load_preferences(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn app_preferences_save(
    app: AppHandle,
    state: State<'_, AppState>,
    prefs: AppPreferences,
) -> Result<AppPreferences, String> {
    let saved = SettingsRepo::save_preferences(&state.db, &prefs).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(saved)
}

#[tauri::command]
pub fn app_preferences_reset(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppPreferences, String> {
    let saved = SettingsRepo::reset_preferences(&state.db).map_err(err_to_string)?;
    emit_data_changed(&app);
    Ok(saved)
}

#[tauri::command]
pub fn device_reminder_settings_get(
    state: State<'_, AppState>,
) -> Result<DeviceReminderSettings, String> {
    SettingsRepo::load_device_reminder_settings(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn device_reminder_settings_save(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: DeviceReminderSettings,
) -> Result<DeviceReminderSettings, String> {
    let saved = SettingsRepo::save_device_reminder_settings(&state.db, &settings)
        .map_err(err_to_string)?;
    emit_local_reminder_settings_changed(&app);
    Ok(saved)
}

#[tauri::command]
pub fn device_reminder_settings_reset(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DeviceReminderSettings, String> {
    let saved = SettingsRepo::reset_device_reminder_settings(&state.db).map_err(err_to_string)?;
    emit_local_reminder_settings_changed(&app);
    Ok(saved)
}

#[tauri::command]
pub fn reminder_sound_import(
    app: AppHandle,
    state: State<'_, AppState>,
    filename: String,
    bytes_base64: String,
) -> Result<DeviceReminderSettings, String> {
    let raw_bytes = decode_base64(&bytes_base64)?;
    let saved = import_custom_sound_bytes(&state.sounds_dir, &state.db, &filename, &raw_bytes)?;
    emit_local_reminder_settings_changed(&app);
    Ok(saved)
}

#[tauri::command]
pub fn reminder_sound_read_data_url(state: State<'_, AppState>) -> Result<Option<String>, String> {
    read_custom_sound_data_url(&state.sounds_dir, &state.db)
}

#[tauri::command]
pub fn reminder_sound_clear(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DeviceReminderSettings, String> {
    let saved = clear_custom_sound(&state.sounds_dir, &state.db)?;
    emit_local_reminder_settings_changed(&app);
    Ok(saved)
}

fn emit_ai_proposal_signals(
    app: &AppHandle,
    db: &Arc<FaroDb>,
    mutated: bool,
    sync_changed: bool,
    appearance_changed: bool,
    reminders_changed: bool,
) {
    if mutated {
        let _ = app.emit("faro://data-changed", ());
    }
    if sync_changed {
        if let Some(state) = app.try_state::<AppState>() {
            state.sync_service.notify_local_change();
        }
    }
    if appearance_changed {
        let _ = app.emit("faro://widget-style-changed", ());
        #[cfg(desktop)]
        {
            let app_for_backdrop = app.clone();
            let db_for_backdrop = Arc::clone(db);
            tauri::async_runtime::spawn(async move {
                if let Some(win) =
                    app_for_backdrop.get_webview_window(windows::MAIN_WINDOW_LABEL)
                {
                    windows::apply_main_backdrop_from_db(&win, &db_for_backdrop);
                }
            });
        }
        #[cfg(not(desktop))]
        let _ = db;
    }
    if reminders_changed {
        reminders::notify_worker(app);
    }
}

#[tauri::command]
pub fn ai_hub_status_get(state: State<'_, AppState>) -> Result<AiHubStatus, String> {
    AiHubRepo::get_status(&state.db).map_err(err_to_string)
}

#[tauri::command]
pub fn ai_write_policy_set(
    app: AppHandle,
    state: State<'_, AppState>,
    policy: AiWritePolicy,
) -> Result<AiWritePolicy, String> {
    let saved = AiHubRepo::set_write_policy(&state.db, policy).map_err(err_to_string)?;
    emit_local_data_changed(&app);
    Ok(saved)
}

#[tauri::command]
pub fn ai_request_create(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    kind: Option<AiRequestKind>,
    context_json: Option<serde_json::Value>,
) -> Result<AiRequest, String> {
    let resolved_kind = kind.unwrap_or(AiRequestKind::Request);
    let source = match resolved_kind {
        AiRequestKind::Request => "ai_hub",
        AiRequestKind::Dump => "quick_capture",
    };
    let req = AiHubRepo::create_request(&state.db, &text, resolved_kind, source, context_json)
        .map_err(err_to_string)?;
    if resolved_kind == AiRequestKind::Dump {
        emit_data_changed(&app);
    } else {
        emit_local_data_changed(&app);
    }
    Ok(req)
}

#[tauri::command]
pub fn ai_request_list(
    state: State<'_, AppState>,
    kind: Option<AiRequestKind>,
    status: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<AiRequest>, String> {
    AiHubRepo::list_requests(&state.db, kind, status.as_deref(), limit.unwrap_or(50))
        .map_err(err_to_string)
}

#[tauri::command]
pub fn ai_request_cancel(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<AiRequest, String> {
    let req = AiHubRepo::cancel_request(&state.db, &id).map_err(err_to_string)?;
    emit_local_data_changed(&app);
    Ok(req)
}

#[tauri::command]
pub fn ai_proposal_list(
    state: State<'_, AppState>,
    status: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<AiProposal>, String> {
    AiHubRepo::list_proposals(&state.db, status.as_deref(), limit.unwrap_or(50))
        .map_err(err_to_string)
}

#[tauri::command]
pub fn ai_proposal_accept(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<AiProposalAcceptOutcome, String> {
    #[cfg(desktop)]
    let host = crate::DesktopMcpHostOps {
        app_handle: app.clone(),
        sounds_dir: state.sounds_dir.clone(),
    };
    #[cfg(not(desktop))]
    let host = faro_core::NoopMcpHostOps;

    let outcome = AiHubRepo::accept_proposal(&state.db, &host, &id).map_err(err_to_string)?;
    if outcome.applied {
        emit_ai_proposal_signals(
            &app,
            &state.db,
            outcome.mutated,
            outcome.sync_changed,
            outcome.appearance_changed,
            outcome.reminders_changed,
        );
    } else {
        emit_local_data_changed(&app);
    }
    Ok(outcome)
}

#[tauri::command]
pub fn ai_proposal_accept_all(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AiAcceptAllOutcome, String> {
    #[cfg(desktop)]
    let host = crate::DesktopMcpHostOps {
        app_handle: app.clone(),
        sounds_dir: state.sounds_dir.clone(),
    };
    #[cfg(not(desktop))]
    let host = faro_core::NoopMcpHostOps;

    let mut any_applied = false;
    let mut any_mutated = false;
    let mut any_sync = false;
    let mut any_appearance = false;
    let mut any_reminders = false;
    let mut any_outcome = false;

    let res = AiHubRepo::accept_all_proposals_with_hook(&state.db, &host, |o| {
        any_outcome = true;
        if o.applied {
            any_applied = true;
            any_mutated |= o.mutated;
            any_sync |= o.sync_changed;
            any_appearance |= o.appearance_changed;
            any_reminders |= o.reminders_changed;
        }
    });

    if any_applied {
        emit_ai_proposal_signals(
            &app,
            &state.db,
            any_mutated || any_applied,
            any_sync,
            any_appearance,
            any_reminders,
        );
    } else if any_outcome {
        emit_local_data_changed(&app);
    }

    res.map_err(err_to_string)
}

#[tauri::command]
pub fn ai_proposal_reject(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<AiProposal, String> {
    let prop = AiHubRepo::reject_proposal(&state.db, &id).map_err(err_to_string)?;
    emit_local_data_changed(&app);
    Ok(prop)
}

#[tauri::command]
pub fn ai_activity_list(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<BatchUndoEntry>, String> {
    AiHubRepo::list_ai_activity(&state.db, limit.unwrap_or(50)).map_err(err_to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use faro_core::{LanSyncClient, TaskView};

    #[test]
    fn persist_theme_and_notify_pushes_theme_change_live_over_ws() {
        let host_db = Arc::new(FaroDb::open_in_memory().unwrap());
        let client_db = Arc::new(FaroDb::open_in_memory().unwrap());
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
                "quadrant_override": null,
                "reward_points": 45,
                "estimated_minutes": null
            }"#,
        )
        .unwrap();
        assert_eq!(task_patch.start_date, Some(None));
        assert_eq!(task_patch.end_date, Some(Some("2026-12-30".to_string())));
        assert_eq!(task_patch.quadrant_override, Some(None));
        assert_eq!(task_patch.reward_points, Some(Some(45)));
        assert_eq!(task_patch.estimated_minutes, Some(None));
        assert_eq!(task_patch.list_id, None);
        assert_eq!(task_patch.recurrence_rule_json, None);

        let update_input: UpdateTaskInput = task_patch.into();
        assert_eq!(update_input.reward_points, Some(Some(45)));
        assert_eq!(update_input.estimated_minutes, Some(None));

        let omitted_patch: UpdateTaskPatch = serde_json::from_str(r#"{"title": "keep"}"#).unwrap();
        let omitted_input: UpdateTaskInput = omitted_patch.into();
        assert_eq!(omitted_input.reward_points, None);
        assert_eq!(omitted_input.estimated_minutes, None);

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
        let db = FaroDb::open_in_memory().unwrap();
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
        let db = FaroDb::open_in_memory().unwrap();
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
        let db = FaroDb::open_in_memory().unwrap();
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
            "faro-hydrate-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = FaroDb::open(&dir.join("faro.db")).unwrap();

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
        let db = FaroDb::open_in_memory().unwrap();
        let unpaired = load_lan_client_status(&db).unwrap();
        assert!(!unpaired.paired);
        assert_eq!(unpaired.host_device_id, None);
        assert_eq!(unpaired.host_addr, None);

        let secret_token = "super-secret-lan-bearer-token-99999";
        faro_core::LanClientConfigRepo::save(
            &db,
            &faro_core::LanClientConfig {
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

        faro_core::LanClientConfigRepo::clear(&db).unwrap();
        let after_clear = load_lan_client_status(&db).unwrap();
        assert!(!after_clear.paired);
    }

    #[test]
    fn save_mcp_config_granular_rotates_individual_tokens_without_sync_ops() {
        let db = FaroDb::open_in_memory().unwrap();
        let initial = save_mcp_config_granular(&db, true, None, None, None).unwrap();
        assert!(initial.enabled);
        let r1 = initial.read_token.clone().unwrap();
        let rw1 = initial.read_write_token.clone().unwrap();

        // Rotate read_token only -> read_write_token stays unchanged
        let rot_r = save_mcp_config_granular(&db, true, Some(true), Some(false), None).unwrap();
        assert_ne!(rot_r.read_token.as_deref(), Some(r1.as_str()));
        assert_eq!(rot_r.read_write_token.as_deref(), Some(rw1.as_str()));

        // Rotate read_write_token only -> read_token stays unchanged
        let r2 = rot_r.read_token.clone().unwrap();
        let rot_rw = save_mcp_config_granular(
            &db,
            true,
            Some(false),
            Some(true),
            Some("http://127.0.0.1:9000/hook".into()),
        )
        .unwrap();
        assert_eq!(rot_rw.read_token.as_deref(), Some(r2.as_str()));
        assert_ne!(rot_rw.read_write_token.as_deref(), Some(rw1.as_str()));
        assert_eq!(
            rot_rw.webhook_url.as_deref(),
            Some("http://127.0.0.1:9000/hook")
        );

        let ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops, 0, "MCP local config must never emit sync_ops");
    }

    #[test]
    fn start_icebreaker_in_db_sets_5_minute_countdown_for_reminder_and_direct_task() {
        let db = FaroDb::open_in_memory().unwrap();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "写架构方案".into(),
                resistance_level: ResistanceLevel::L3,
                ..Default::default()
            },
        )
        .unwrap();
        let focus_runtime = Mutex::new(FocusRuntimeSnapshot::default());

        // Direct task launch (empty fire_key) starts 5-minute countdown bound to task
        let snap = start_icebreaker_in_db(
            &db,
            &focus_runtime,
            "",
            &task.id,
            "",
            "",
            "写架构方案",
        )
        .unwrap();
        assert!(snap.is_running);
        assert_eq!(snap.target_minutes, 5);
        assert_eq!(snap.task_id.as_deref(), Some(task.id.as_str()));
        assert_eq!(snap.title, "写架构方案");
        assert!(snap.active_session_id.is_some());
    }

    #[test]
    fn sound_import_validates_extension_size_and_roundtrips_data_url() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sounds_dir =
            std::env::temp_dir().join(format!("faro-sound-test-{}-{nanos}", std::process::id()));
        let db = FaroDb::open_in_memory().unwrap();

        // Reject bad extension, empty payload, path traversal, and oversized payload (> 5 MB)
        assert!(import_custom_sound_bytes(&sounds_dir, &db, "bad.exe", b"mz").is_err());
        assert!(import_custom_sound_bytes(&sounds_dir, &db, "empty.mp3", b"").is_err());
        assert!(import_custom_sound_bytes(&sounds_dir, &db, "../evil.mp3", b"abc").is_err());
        assert!(import_custom_sound_bytes(&sounds_dir, &db, "sub/ding.mp3", b"abc").is_err());
        let too_big = vec![0u8; MAX_CUSTOM_SOUND_BYTES + 1];
        assert!(import_custom_sound_bytes(&sounds_dir, &db, "big.mp3", &too_big).is_err());

        // Import valid MP3 bytes and read back data URL
        let mp3_bytes = b"ID3test-mp3-audio";
        let saved =
            import_custom_sound_bytes(&sounds_dir, &db, "MorningChime.MP3", mp3_bytes).unwrap();
        assert_eq!(saved.custom_sound_file.as_deref(), Some("custom.mp3"));
        assert_eq!(saved.custom_sound_name.as_deref(), Some("MorningChime.MP3"));
        assert!(sounds_dir.join("custom.mp3").exists());

        let data_url = read_custom_sound_data_url(&sounds_dir, &db)
            .unwrap()
            .expect("data url must exist");
        assert!(
            data_url.starts_with("data:audio/mpeg;base64,"),
            "unexpected data url prefix: {data_url}"
        );
        let decoded = decode_base64(data_url.strip_prefix("data:audio/mpeg;base64,").unwrap())
            .unwrap();
        assert_eq!(decoded, mp3_bytes);

        // Importing a WAV replaces previous custom.mp3 after DB commit
        let wav_bytes = b"RIFFtest-wav";
        let saved_wav = import_custom_sound_bytes(&sounds_dir, &db, "Bell.wav", wav_bytes).unwrap();
        assert_eq!(saved_wav.custom_sound_file.as_deref(), Some("custom.wav"));
        assert!(!sounds_dir.join("custom.mp3").exists());
        assert!(sounds_dir.join("custom.wav").exists());
        let wav_url = read_custom_sound_data_url(&sounds_dir, &db)
            .unwrap()
            .expect("wav data url must exist");
        assert!(wav_url.starts_with("data:audio/wav;base64,"));

        // Standalone write_custom_sound_atomic must NOT delete existing custom.* files
        let standalone = write_custom_sound_atomic(&sounds_dir, "ogg", b"OggStest").unwrap();
        assert_eq!(standalone, "custom.ogg");
        assert!(sounds_dir.join("custom.wav").exists());
        assert!(sounds_dir.join("custom.ogg").exists());

        // DB save failure must keep existing custom.wav intact and remove orphan custom.flac
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_settings_update BEFORE UPDATE ON app_meta
                 WHEN NEW.key = 'device_reminder_settings'
                 BEGIN
                     SELECT RAISE(ABORT, 'simulated settings write failure');
                 END;",
            )
            .unwrap();
        assert!(import_custom_sound_bytes(&sounds_dir, &db, "Broken.flac", b"fLaCtest").is_err());
        assert!(sounds_dir.join("custom.wav").exists());
        assert!(!sounds_dir.join("custom.flac").exists());
        db.conn()
            .execute_batch("DROP TRIGGER fail_settings_update;")
            .unwrap();

        // Clear removes file and resets Custom presets back to defaults
        let mut custom_cfg = saved_wav;
        custom_cfg.sound_preset = ReminderSoundPreset::Custom;
        custom_cfg.strong_sound_preset = ReminderSoundPreset::Custom;
        SettingsRepo::save_device_reminder_settings(&db, &custom_cfg).unwrap();

        let cleared = clear_custom_sound(&sounds_dir, &db).unwrap();
        assert_eq!(cleared.custom_sound_file, None);
        assert_eq!(cleared.custom_sound_name, None);
        assert_eq!(cleared.sound_preset, ReminderSoundPreset::ChimeSoft);
        assert_eq!(cleared.strong_sound_preset, ReminderSoundPreset::AlarmPulse);
        assert!(!sounds_dir.join("custom.wav").exists());
        assert!(!sounds_dir.join("custom.ogg").exists());
        assert_eq!(read_custom_sound_data_url(&sounds_dir, &db).unwrap(), None);

        // Parent-directory traversal, UNC, Win32 device, URI, and NUL paths must be rejected before touching disk.
        for bad_path in [
            "../../evil.wav",
            "sounds\\..\\evil.wav",
            "C:/a/../b.wav",
            r"\\server\share\a.wav",
            r"\\?\C:\a.wav",
            r"\\.\pipe\x",
            "//host/share/a.wav",
            "http://x/a.wav",
            "file:///a.wav",
            "C:\\sounds\\a.wav\0evil",
        ] {
            assert!(
                import_custom_sound_from_disk_path(&sounds_dir, bad_path).is_err(),
                "expected unsafe path to be rejected: {bad_path}"
            );
        }

        let _ = std::fs::remove_dir_all(&sounds_dir);
    }
}
