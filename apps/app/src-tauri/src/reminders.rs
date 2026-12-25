use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::Utc;
use tauri::{AppHandle, Manager};

use dida_core::{DidaDb, DueReminder, HolidayCalendar, ReminderMode, ReminderScheduler};

use crate::commands::AppState;
use crate::{desktop_win, tray, windows};

const POLL_INTERVAL_SECS: u64 = 15;
const SLEEP_SLICE: Duration = Duration::from_millis(250);
const LOOKBACK_MS: i64 = 5 * 60 * 1000;

pub fn should_spawn_background_daemons_from_val(val: Option<&str>) -> bool {
    val != Some("1")
}

pub fn should_spawn_background_daemons() -> bool {
    let raw = std::env::var("DIDA_DISABLE_BACKGROUND_DAEMONS").ok();
    should_spawn_background_daemons_from_val(raw.as_deref())
}

pub fn resolve_default_tz() -> String {
    std::env::var("DIDA_TZ")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Asia/Shanghai".to_string())
}

pub struct ReminderWorker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl ReminderWorker {
    pub fn start(app: AppHandle, db: Arc<DidaDb>, cal: Arc<HolidayCalendar>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);

        let handle = thread::Builder::new()
            .name("dida-reminder-ticker".into())
            .spawn(move || {
                let mut ongoing_titles: Vec<String> = Vec::new();
                let ticks_per_poll = (POLL_INTERVAL_SECS * 1000) / SLEEP_SLICE.as_millis() as u64;

                while !stop_worker.load(Ordering::Acquire) {
                    let now_ms = Utc::now().timestamp_millis();
                    let tz = resolve_default_tz();
                    if let Ok(due_list) =
                        ReminderScheduler::poll_due(&db, &cal, now_ms, LOOKBACK_MS, &tz)
                    {
                        for due in due_list {
                            dispatch_due_reminder(&app, &db, &due, &mut ongoing_titles);
                            let _ = ReminderScheduler::mark_fired(
                                &db,
                                &due.fire_key,
                                &due.task_id,
                                &due.occurrence_key,
                                &due.reminder_id,
                                now_ms,
                            );
                        }
                    }

                    for _ in 0..ticks_per_poll {
                        if stop_worker.load(Ordering::Acquire) {
                            return;
                        }
                        thread::sleep(SLEEP_SLICE);
                    }
                }
            })
            .ok();

        Self { stop, handle }
    }

    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ReminderWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn dispatch_due_reminder(
    app: &AppHandle,
    db: &Arc<DidaDb>,
    due: &DueReminder,
    ongoing_titles: &mut Vec<String>,
) {
    match due.mode {
        ReminderMode::Soft => {
            desktop_win::show_windows_toast("DidaLike 提醒", &due.title);
        }
        ReminderMode::Strong => {
            if let Some(state) = app.try_state::<AppState>() {
                if let Ok(mut guard) = state.active_alert.lock() {
                    *guard = Some(due.clone());
                }
            }
            let app_for_ui = app.clone();
            let db_for_ui = Arc::clone(db);
            let due_for_ui = due.clone();
            let _ = app.run_on_main_thread(move || {
                let _ = windows::open_strong_alert(&app_for_ui, &db_for_ui, &due_for_ui);
            });
        }
        ReminderMode::Ongoing => {
            if !ongoing_titles.iter().any(|existing| existing == &due.title) {
                ongoing_titles.push(due.title.clone());
            }
            tray::update_ongoing_tooltip(app, ongoing_titles);
        }
    }
}

pub fn trigger_test_reminder(
    app: &AppHandle,
    db: &Arc<DidaDb>,
    mode: ReminderMode,
) -> Result<(), String> {
    let now_ms = Utc::now().timestamp_millis();
    let mode_tag = match mode {
        ReminderMode::Soft => "soft",
        ReminderMode::Strong => "strong",
        ReminderMode::Ongoing => "ongoing",
    };
    let sample = DueReminder {
        fire_key: format!("test::{mode_tag}::{now_ms}"),
        task_id: format!("test-task-{mode_tag}"),
        occurrence_key: "test".to_string(),
        reminder_id: format!("test-reminder-{mode_tag}"),
        title: "测试提醒：站起来活动一下，喝杯水".to_string(),
        mode,
        fire_at_ms: now_ms,
        start_at: Some(now_ms),
        start_date: None,
        is_all_day: false,
    };
    let mut ongoing = Vec::new();
    dispatch_due_reminder(app, db, &sample, &mut ongoing);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_daemons_disabled_only_when_env_is_one() {
        assert!(should_spawn_background_daemons_from_val(None));
        assert!(should_spawn_background_daemons_from_val(Some("")));
        assert!(should_spawn_background_daemons_from_val(Some("0")));
        assert!(!should_spawn_background_daemons_from_val(Some("1")));
    }
}
