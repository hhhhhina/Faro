use std::sync::{Arc, Mutex};

use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use tauri::State;

use dida_core::{
    compute_quadrant, BatchUndoEntry, CalendarRangeData, CreateHabitInput, CreateListInput,
    CreateTaskInput, DidaDb, DidaError, FocusMode, FocusRepo, FocusSession, FocusStats, Habit,
    HabitRepo, HabitStatusItem, HolidayCalendar, List, ListRepo, ListTree, LocalAppearanceConfig,
    OccurrenceCompletionResult, PlanningEngine, Quadrant, RecurrenceEngine, Task, TaskFilter,
    TaskRepo, ThemeConfig, ThemeRepo, UndoSummary, UpdateHabitInput, UpdateListInput,
    UpdateTaskInput, DEFAULT_MIN_PERSIST_SEC,
};

pub struct AppState {
    pub db: Arc<Mutex<DidaDb>>,
    pub cal: Arc<HolidayCalendar>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EisenhowerTaskItem {
    pub task: Task,
    pub quadrant: Quadrant,
}

fn lock_db<'a>(state: &'a State<'_, AppState>) -> Result<std::sync::MutexGuard<'a, DidaDb>, String> {
    state
        .db
        .lock()
        .map_err(|_| "database mutex poisoned".to_string())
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
    let db = lock_db(&state)?;
    ListRepo::list_all(&db).map_err(err_to_string)
}

#[tauri::command]
pub fn list_create(state: State<'_, AppState>, input: CreateListInput) -> Result<List, String> {
    let db = lock_db(&state)?;
    ListRepo::create_list(&db, input).map_err(err_to_string)
}

#[tauri::command]
pub fn list_update(
    state: State<'_, AppState>,
    id: String,
    input: UpdateListInput,
) -> Result<List, String> {
    let db = lock_db(&state)?;
    ListRepo::update_list(&db, &id, input).map_err(err_to_string)
}

#[tauri::command]
pub fn list_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let db = lock_db(&state)?;
    ListRepo::delete_list(&db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn tasks_list(state: State<'_, AppState>, filter: TaskFilter) -> Result<Vec<Task>, String> {
    let db = lock_db(&state)?;
    TaskRepo::list(&db, filter).map_err(err_to_string)
}

#[tauri::command]
pub fn task_create(state: State<'_, AppState>, input: CreateTaskInput) -> Result<Task, String> {
    let db = lock_db(&state)?;
    TaskRepo::create(&db, input).map_err(err_to_string)
}

#[tauri::command]
pub fn task_update(
    state: State<'_, AppState>,
    id: String,
    input: UpdateTaskInput,
) -> Result<Task, String> {
    let db = lock_db(&state)?;
    TaskRepo::update(&db, &id, input).map_err(err_to_string)
}

#[tauri::command]
pub fn task_complete(state: State<'_, AppState>, id: String) -> Result<Task, String> {
    let db = lock_db(&state)?;
    TaskRepo::complete(&db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn task_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let db = lock_db(&state)?;
    TaskRepo::soft_delete(&db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn task_restore(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let db = lock_db(&state)?;
    TaskRepo::restore(&db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn occurrence_complete(
    state: State<'_, AppState>,
    task_id: String,
    occurrence_key: String,
    completed_at_ms: Option<i64>,
) -> Result<OccurrenceCompletionResult, String> {
    let db = lock_db(&state)?;
    let completed_at = completed_at_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    RecurrenceEngine::complete_occurrence(&db, &task_id, &occurrence_key, completed_at)
        .map_err(err_to_string)
}

#[tauri::command]
pub fn occurrence_skip(
    state: State<'_, AppState>,
    task_id: String,
    occurrence_key: String,
) -> Result<(), String> {
    let db = lock_db(&state)?;
    RecurrenceEngine::skip_occurrence(&db, &task_id, &occurrence_key).map_err(err_to_string)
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
    let db = lock_db(&state)?;
    RecurrenceEngine::override_occurrence(
        &db,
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
    let db = lock_db(&state)?;
    PlanningEngine::calendar_range(&db, from_date, to_date, &tz, &state.cal).map_err(err_to_string)
}

#[tauri::command]
pub fn eisenhower_list(
    state: State<'_, AppState>,
    now_ms: Option<i64>,
    tz: String,
) -> Result<Vec<EisenhowerTaskItem>, String> {
    let now = now_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    let db = lock_db(&state)?;
    let tasks = TaskRepo::list(
        &db,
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
    let db = lock_db(&state)?;
    HabitRepo::status_for_date(&db, &date).map_err(err_to_string)
}

#[tauri::command]
pub fn habit_create(state: State<'_, AppState>, input: CreateHabitInput) -> Result<Habit, String> {
    let db = lock_db(&state)?;
    HabitRepo::create(&db, input).map_err(err_to_string)
}

#[tauri::command]
pub fn habit_update(
    state: State<'_, AppState>,
    id: String,
    input: UpdateHabitInput,
) -> Result<Habit, String> {
    let db = lock_db(&state)?;
    HabitRepo::update(&db, &id, input).map_err(err_to_string)
}

#[tauri::command]
pub fn habit_archive(state: State<'_, AppState>, id: String) -> Result<Habit, String> {
    let db = lock_db(&state)?;
    HabitRepo::archive(&db, &id).map_err(err_to_string)
}

#[tauri::command]
pub fn habit_checkin(
    state: State<'_, AppState>,
    habit_id: String,
    date: String,
    delta: i32,
) -> Result<HabitStatusItem, String> {
    let db = lock_db(&state)?;
    HabitRepo::checkin(&db, &habit_id, &date, delta).map_err(err_to_string)
}

#[tauri::command]
pub fn focus_start(
    state: State<'_, AppState>,
    task_id: Option<String>,
    title: String,
    mode: FocusMode,
    started_at_ms: Option<i64>,
) -> Result<FocusSession, String> {
    let db = lock_db(&state)?;
    let started_at = started_at_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    FocusRepo::start(&db, task_id.as_deref(), &title, mode, started_at).map_err(err_to_string)
}

#[tauri::command]
pub fn focus_switch_mode(
    state: State<'_, AppState>,
    session_id: String,
    mode: FocusMode,
) -> Result<FocusSession, String> {
    let db = lock_db(&state)?;
    FocusRepo::switch_mode(&db, &session_id, mode).map_err(err_to_string)
}

#[tauri::command]
pub fn focus_finish(
    state: State<'_, AppState>,
    session_id: String,
    ended_at_ms: Option<i64>,
    min_persist_sec: Option<u32>,
    note: Option<String>,
) -> Result<Option<FocusSession>, String> {
    let db = lock_db(&state)?;
    let ended_at = ended_at_ms.unwrap_or_else(|| Utc::now().timestamp_millis());
    let min_sec = min_persist_sec.unwrap_or(DEFAULT_MIN_PERSIST_SEC);
    FocusRepo::finish(&db, &session_id, ended_at, min_sec, note.as_deref()).map_err(err_to_string)
}

#[tauri::command]
pub fn focus_stats(
    state: State<'_, AppState>,
    from_ms: i64,
    to_ms: i64,
) -> Result<FocusStats, String> {
    let db = lock_db(&state)?;
    FocusRepo::stats(&db, from_ms, to_ms).map_err(err_to_string)
}

#[tauri::command]
pub fn undo_history(
    state: State<'_, AppState>,
    limit: Option<u32>,
) -> Result<Vec<BatchUndoEntry>, String> {
    let db = lock_db(&state)?;
    PlanningEngine::list_undo_history(&db, limit.unwrap_or(20)).map_err(err_to_string)
}

#[tauri::command]
pub fn undo_batch(
    state: State<'_, AppState>,
    batch_id: Option<String>,
) -> Result<UndoSummary, String> {
    let db = lock_db(&state)?;
    PlanningEngine::undo_batch(&db, batch_id.as_deref()).map_err(err_to_string)
}

#[tauri::command]
pub fn theme_get(state: State<'_, AppState>) -> Result<ThemeConfig, String> {
    let db = lock_db(&state)?;
    ThemeRepo::load_theme(&db).map_err(err_to_string)
}

#[tauri::command]
pub fn theme_save(state: State<'_, AppState>, config: ThemeConfig) -> Result<ThemeConfig, String> {
    let db = lock_db(&state)?;
    ThemeRepo::save_theme(&db, &config).map_err(err_to_string)
}

#[tauri::command]
pub fn theme_export_json(state: State<'_, AppState>) -> Result<String, String> {
    let db = lock_db(&state)?;
    ThemeRepo::load_theme(&db)
        .map(|cfg| cfg.export_json())
        .map_err(err_to_string)
}

#[tauri::command]
pub fn theme_import_json(state: State<'_, AppState>, raw: String) -> Result<ThemeConfig, String> {
    let cfg = ThemeConfig::import_json(&raw).map_err(err_to_string)?;
    let db = lock_db(&state)?;
    ThemeRepo::save_theme(&db, &cfg).map_err(err_to_string)
}

#[tauri::command]
pub fn local_appearance_get(state: State<'_, AppState>) -> Result<LocalAppearanceConfig, String> {
    let db = lock_db(&state)?;
    ThemeRepo::load_local_appearance(&db).map_err(err_to_string)
}

#[tauri::command]
pub fn local_appearance_save(
    state: State<'_, AppState>,
    config: LocalAppearanceConfig,
) -> Result<LocalAppearanceConfig, String> {
    let db = lock_db(&state)?;
    ThemeRepo::save_local_appearance(&db, &config).map_err(err_to_string)
}
