#[cfg(desktop)]
use std::sync::{Arc, Condvar, Mutex};
#[cfg(not(desktop))]
use std::sync::Arc;
#[cfg(desktop)]
use std::thread::{self, JoinHandle};
#[cfg(desktop)]
use std::time::Duration;

#[cfg(desktop)]
use chrono::Utc;
#[cfg(desktop)]
use tauri::{AppHandle, Manager};
#[cfg(not(desktop))]
use tauri::AppHandle;

#[cfg(desktop)]
use faro_core::{
    render_reminder_text, DeviceReminderPolicy, DeviceReminderSettings, FaroDb, DueReminder,
    HolidayCalendar, Priority, ReminderMode, ReminderScheduler, ReminderTemplateContext,
    ResistanceLevel, SettingsRepo,
};
#[cfg(not(desktop))]
use faro_core::{DeviceReminderPolicy, DeviceReminderSettings, FaroDb, DueReminder, ReminderMode};

use crate::commands::AppState;
#[cfg(desktop)]
use crate::{desktop_win, tray, windows};

#[cfg(desktop)]
const IDLE_WAKE_MAX_MS: i64 = 60_000;
#[cfg(desktop)]
const MIN_WAKE_MS: i64 = 500;
#[cfg(desktop)]
const UPCOMING_SCAN_MS: i64 = 5 * 60 * 1000;
#[cfg(desktop)]
const LOOKBACK_MS: i64 = 5 * 60 * 1000;

/// Computes how long the background reminder worker should sleep on its `Condvar`:
/// wakes immediately when a reminder is due within `IDLE_WAKE_MAX_MS`, otherwise
/// sleeps silently up to 60s (woken early by `ReminderWorkerNotifier::notify()`).
pub fn compute_next_sleep_ms(next_fire_at_ms: Option<i64>, now_ms: i64) -> u64 {
    const MIN_MS: i64 = 500;
    const MAX_MS: i64 = 60_000;
    match next_fire_at_ms {
        Some(fire_ms) => fire_ms.saturating_sub(now_ms).clamp(MIN_MS, MAX_MS) as u64,
        None => MAX_MS as u64,
    }
}

pub fn should_spawn_background_daemons_from_val(val: Option<&str>) -> bool {
    val != Some("1")
}

pub fn should_spawn_background_daemons() -> bool {
    let raw = std::env::var("FARO_DISABLE_BACKGROUND_DAEMONS").ok();
    should_spawn_background_daemons_from_val(raw.as_deref())
}

pub fn resolve_default_tz() -> String {
    std::env::var("FARO_TZ")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Asia/Shanghai".to_string())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OngoingReminders {
    entries: Vec<(String, String)>, // (fire_key, title)
}

impl OngoingReminders {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert(&mut self, fire_key: String, title: String) -> bool {
        if let Some((_, existing_title)) = self.entries.iter_mut().find(|(k, _)| k == &fire_key) {
            if *existing_title == title {
                return false;
            }
            *existing_title = title;
            return true;
        }
        self.entries.push((fire_key, title));
        true
    }

    pub fn remove(&mut self, fire_key: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|(k, _)| k != fire_key);
        self.entries.len() != before
    }

    /// Removes ongoing reminder entries matching `task_id` (optionally scoped to `occurrence_key`).
    pub fn remove_by_task(&mut self, task_id: &str, occurrence_key: Option<&str>) -> bool {
        let prefix = match occurrence_key {
            Some(occ_key) => format!("{task_id}::{occ_key}::"),
            None => format!("{task_id}::"),
        };
        let before = self.entries.len();
        self.entries.retain(|(k, _)| !k.starts_with(&prefix));
        self.entries.len() != before
    }

    /// Replaces any prior synthetic `test::` ongoing entry without disturbing real active reminders.
    pub fn replace_test_entry(&mut self, fire_key: String, title: String) {
        self.entries.retain(|(k, _)| !k.starts_with("test::"));
        self.entries.push((fire_key, title));
    }

    pub fn titles(&self) -> Vec<String> {
        self.entries.iter().map(|(_, title)| title.clone()).collect()
    }
}

pub fn remove_ongoing_and_refresh_tooltip(app: &AppHandle, state: &AppState, fire_key: &str) {
    let updated_titles = match state.ongoing_reminders.lock() {
        Ok(mut guard) => {
            if guard.remove(fire_key) {
                Some(guard.titles())
            } else {
                None
            }
        }
        Err(_) => None,
    };
    if let Some(titles) = updated_titles {
        #[cfg(desktop)]
        tray::update_ongoing_tooltip(app, &titles);
        #[cfg(not(desktop))]
        let _ = (app, titles);
    }
}

pub fn prune_ongoing_for_task(
    app: &AppHandle,
    state: &AppState,
    task_id: &str,
    occurrence_key: Option<&str>,
) {
    let updated_titles = match state.ongoing_reminders.lock() {
        Ok(mut guard) => {
            if guard.remove_by_task(task_id, occurrence_key) {
                Some(guard.titles())
            } else {
                None
            }
        }
        Err(_) => None,
    };
    if let Some(titles) = updated_titles {
        #[cfg(desktop)]
        tray::update_ongoing_tooltip(app, &titles);
        #[cfg(not(desktop))]
        let _ = (app, titles);
    }
}

#[cfg(desktop)]
#[derive(Clone)]
pub struct ReminderWorkerNotifier {
    signal: Arc<(Mutex<(bool, u64)>, Condvar)>,
}

#[cfg(desktop)]
impl ReminderWorkerNotifier {
    pub fn notify(&self) {
        let (lock, cvar) = &*self.signal;
        if let Ok(mut guard) = lock.lock() {
            guard.1 = guard.1.wrapping_add(1);
            cvar.notify_all();
        }
    }
}

pub fn notify_worker(app: &AppHandle) {
    #[cfg(desktop)]
    if let Some(notifier) = app.try_state::<ReminderWorkerNotifier>() {
        notifier.notify();
    }
    #[cfg(not(desktop))]
    let _ = app;
}

#[cfg(desktop)]
pub struct ReminderWorker {
    signal: Arc<(Mutex<(bool, u64)>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

#[cfg(desktop)]
impl ReminderWorker {
    pub fn start(app: AppHandle, db: Arc<FaroDb>, cal: Arc<HolidayCalendar>) -> Self {
        let signal = Arc::new((Mutex::new((false, 0u64)), Condvar::new()));
        let worker_signal = Arc::clone(&signal);

        let handle = thread::Builder::new()
            .name("faro-reminder-ticker".into())
            .spawn(move || {
                let (lock, cvar) = &*worker_signal;

                loop {
                    let seen_gen = {
                        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.0 {
                            return;
                        }
                        guard.1
                    };

                    let now_ms = Utc::now().timestamp_millis();
                    let tz = resolve_default_tz();
                    match ReminderScheduler::poll_due(&db, &cal, now_ms, LOOKBACK_MS, &tz) {
                        Ok(due_list) => {
                            for due in due_list {
                                dispatch_due_reminder(&app, &db, &due);
                                if let Err(err) = ReminderScheduler::mark_fired(
                                    &db,
                                    &due.fire_key,
                                    &due.task_id,
                                    &due.occurrence_key,
                                    &due.reminder_id,
                                    now_ms,
                                ) {
                                    eprintln!(
                                        "[faro-app] warning: failed to mark reminder '{}' fired: {err}",
                                        due.fire_key
                                    );
                                }
                            }
                        }
                        Err(err) => {
                            eprintln!("[faro-app] warning: reminder poll failed: {err}");
                        }
                    }

                    let after_ms = Utc::now().timestamp_millis();
                    let next_fire = ReminderScheduler::list_upcoming(
                        &db,
                        &cal,
                        after_ms,
                        UPCOMING_SCAN_MS,
                        &tz,
                    )
                    .ok()
                    .and_then(|items| items.into_iter().map(|item| item.fire_at_ms).min());

                    let sleep_ms = compute_next_sleep_ms(next_fire, after_ms)
                        .clamp(MIN_WAKE_MS as u64, IDLE_WAKE_MAX_MS as u64);

                    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.0 {
                        return;
                    }
                    if guard.1 != seen_gen {
                        continue;
                    }
                    let _ = cvar.wait_timeout(guard, Duration::from_millis(sleep_ms));
                }
            })
            .ok();

        Self { signal, handle }
    }

    pub fn notifier(&self) -> ReminderWorkerNotifier {
        ReminderWorkerNotifier {
            signal: Arc::clone(&self.signal),
        }
    }

    pub fn shutdown(&mut self) {
        let (lock, cvar) = &*self.signal;
        if let Ok(mut guard) = lock.lock() {
            guard.0 = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(desktop)]
impl Drop for ReminderWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn apply_device_reminder_policy(
    policy: DeviceReminderPolicy,
    due: &DueReminder,
) -> Option<DueReminder> {
    match policy {
        DeviceReminderPolicy::Silent => None,
        DeviceReminderPolicy::SoftOnly => {
            let mut adjusted = due.clone();
            if adjusted.mode == ReminderMode::Strong || adjusted.escalated_strong {
                adjusted.mode = ReminderMode::Soft;
                adjusted.escalated_strong = false;
            }
            Some(adjusted)
        }
        DeviceReminderPolicy::All => Some(due.clone()),
    }
}

pub fn should_skip_soft_over_strong(
    existing_active: Option<&DueReminder>,
    alert_window_open: bool,
    incoming: &DueReminder,
) -> bool {
    if !alert_window_open {
        return false;
    }
    let incoming_is_soft = incoming.mode == ReminderMode::Soft && !incoming.escalated_strong;
    let existing_is_strong = existing_active
        .is_some_and(|active| active.mode == ReminderMode::Strong || active.escalated_strong);
    incoming_is_soft && existing_is_strong
}

#[cfg(desktop)]
fn open_alert_window(app: &AppHandle, db: &Arc<FaroDb>, due: &DueReminder) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut guard) = state.active_alert.lock() {
            let alert_window_open = app
                .get_webview_window(windows::ALERT_WINDOW_LABEL)
                .is_some();
            if should_skip_soft_over_strong(guard.as_ref(), alert_window_open, due) {
                return;
            }
            *guard = Some(due.clone());
        }
    }
    let app_for_ui = app.clone();
    let db_for_ui = Arc::clone(db);
    let due_for_ui = due.clone();
    // On Windows WebView2, building a new WebviewWindow MUST run off the main UI thread
    // to prevent CreateCoreWebView2Controller STA deadlocks.
    tauri::async_runtime::spawn(async move {
        if let Err(open_err) = windows::open_reminder_alert(&app_for_ui, &db_for_ui, &due_for_ui) {
            eprintln!("[faro-app] warning: failed to open reminder alert window: {open_err}");
        }
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsReminderDispatch {
    pub show_toast: bool,
    pub show_popup: bool,
    pub effective_due: DueReminder,
}

pub fn resolve_windows_dispatch(
    settings: &DeviceReminderSettings,
    due: &DueReminder,
) -> Option<WindowsReminderDispatch> {
    let effective_due = apply_device_reminder_policy(settings.policy, due)?;
    if effective_due.mode == ReminderMode::Ongoing {
        return Some(WindowsReminderDispatch {
            show_toast: false,
            show_popup: false,
            effective_due,
        });
    }
    let is_strong = effective_due.mode == ReminderMode::Strong || effective_due.escalated_strong;
    let show_toast = settings.windows_system_toast_enabled
        && if is_strong {
            settings.windows_system_toast_for_strong
        } else {
            settings.windows_system_toast_for_soft
        };
    let show_popup = settings.windows_popup_enabled
        && if is_strong {
            settings.windows_popup_for_strong
        } else {
            settings.windows_popup_for_soft
        };
    Some(WindowsReminderDispatch {
        show_toast,
        show_popup,
        effective_due,
    })
}

#[cfg(desktop)]
pub fn dispatch_due_reminder(app: &AppHandle, db: &Arc<FaroDb>, due: &DueReminder) {
    let settings = SettingsRepo::load_device_reminder_settings(db).unwrap_or_default();
    let Some(dispatch) = resolve_windows_dispatch(&settings, due) else {
        return;
    };
    let effective_due = dispatch.effective_due;

    if effective_due.mode == ReminderMode::Ongoing {
        let updated_titles = app.try_state::<AppState>().and_then(|state| {
            let mut guard = state.ongoing_reminders.lock().ok()?;
            if effective_due.fire_key.starts_with("test::") {
                guard.replace_test_entry(
                    effective_due.fire_key.clone(),
                    effective_due.title.clone(),
                );
                Some(guard.titles())
            } else if guard.upsert(effective_due.fire_key.clone(), effective_due.title.clone()) {
                Some(guard.titles())
            } else {
                None
            }
        });
        if let Some(titles) = updated_titles {
            tray::update_ongoing_tooltip(app, &titles);
        }
        return;
    }

    if dispatch.show_toast {
        let toast_title = if effective_due.rendered_title.trim().is_empty() {
            "Faro 提醒"
        } else {
            effective_due.rendered_title.trim()
        };
        let toast_body = if effective_due.rendered_body.trim().is_empty() {
            effective_due.title.as_str()
        } else {
            effective_due.rendered_body.trim()
        };
        desktop_win::show_windows_toast(toast_title, toast_body);
    }
    if dispatch.show_popup {
        open_alert_window(app, db, &effective_due);
    }
}

pub fn trigger_test_reminder(
    app: &AppHandle,
    db: &Arc<FaroDb>,
    mode: ReminderMode,
) -> Result<(), String> {
    #[cfg(not(desktop))]
    {
        let _ = (app, db, mode);
        return Ok(());
    }
    #[cfg(desktop)]
    {
        let now_ms = Utc::now().timestamp_millis();
        let mode_tag = match mode {
            ReminderMode::Soft => "soft",
            ReminderMode::Strong => "strong",
            ReminderMode::Ongoing => "ongoing",
        };
        let sample_title = "测试提醒：站起来活动一下，喝杯水";
        let local_now = chrono::Local::now();
        let time_label = local_now.format("%H:%M").to_string();
        let date_label = local_now.format("%Y-%m-%d").to_string();
        let prefs = SettingsRepo::load_preferences(db).unwrap_or_default();
        let sample_msg = "深呼吸，喝口温水再继续";
        let sample_step = "起身伸展 1 分钟";
        let (rendered_title, rendered_body) = render_reminder_text(
            &prefs,
            &ReminderTemplateContext {
                title: sample_title,
                time_label: &time_label,
                date_label: &date_label,
                list_name: Some("Faro"),
                priority: Priority::Medium,
                resistance_level: ResistanceLevel::L1,
                micro_step_0: Some(sample_step),
                reminder_message: Some(sample_msg),
            },
        );
        let sample = DueReminder {
            fire_key: format!("test::{mode_tag}::{now_ms}"),
            task_id: format!("test-task-{mode_tag}"),
            occurrence_key: "test".to_string(),
            reminder_id: format!("test-reminder-{mode_tag}"),
            title: sample_title.to_string(),
            mode,
            fire_at_ms: now_ms,
            start_at: Some(now_ms),
            start_date: Some(date_label),
            is_all_day: false,
            snooze_count: 0,
            escalated_strong: false,
            reminder_message: Some(sample_msg.to_string()),
            list_name: Some("Faro".to_string()),
            priority: Priority::Medium,
            resistance_level: ResistanceLevel::L1,
            micro_step_0: Some(sample_step.to_string()),
            rendered_title,
            rendered_body,
        };
        dispatch_due_reminder(app, db, &sample);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_next_sleep_ms_sleeps_60s_when_idle_and_snaps_to_upcoming_fire() {
        let now = 1_700_000_000_000;
        assert_eq!(compute_next_sleep_ms(None, now), 60_000);
        assert_eq!(compute_next_sleep_ms(Some(now + 120_000), now), 60_000);
        assert_eq!(compute_next_sleep_ms(Some(now + 12_345), now), 12_345);
        assert_eq!(compute_next_sleep_ms(Some(now + 100), now), 500);
        assert_eq!(compute_next_sleep_ms(Some(now - 5_000), now), 500);
    }

    #[test]
    fn background_daemons_disabled_only_when_env_is_one() {
        assert!(should_spawn_background_daemons_from_val(None));
        assert!(should_spawn_background_daemons_from_val(Some("")));
        assert!(should_spawn_background_daemons_from_val(Some("0")));
        assert!(!should_spawn_background_daemons_from_val(Some("1")));
    }

    #[test]
    fn ongoing_reminders_deduplicate_prune_and_test_entry_does_not_clobber_real_ones() {
        let mut tracker = OngoingReminders::new();
        assert!(tracker.upsert("k1".into(), "架构评审".into()));
        assert!(!tracker.upsert("k1".into(), "架构评审".into()));
        assert!(tracker.upsert("k2".into(), "发布检查".into()));
        assert_eq!(tracker.titles(), vec!["架构评审", "发布检查"]);

        // Updating title for existing fire_key updates in place without duplicating.
        assert!(tracker.upsert("k1".into(), "架构评审（更新）".into()));
        assert_eq!(tracker.titles(), vec!["架构评审（更新）", "发布检查"]);

        // Test ongoing reminder appends alongside real reminders without clobbering them.
        tracker.replace_test_entry("test::ongoing::1".into(), "测试提醒 1".into());
        assert_eq!(
            tracker.titles(),
            vec!["架构评审（更新）", "发布检查", "测试提醒 1"]
        );

        // Subsequent test reminder replaces only the prior synthetic entry.
        tracker.replace_test_entry("test::ongoing::2".into(), "测试提醒 2".into());
        assert_eq!(
            tracker.titles(),
            vec!["架构评审（更新）", "发布检查", "测试提醒 2"]
        );

        // Dismissing/snoozing prunes exact fire_key and leaves other entries intact.
        assert!(tracker.remove("k1"));
        assert!(!tracker.remove("k1"));
        assert_eq!(tracker.titles(), vec!["发布检查", "测试提醒 2"]);
        assert!(tracker.remove("test::ongoing::2"));
        assert!(tracker.remove("k2"));
        assert!(tracker.titles().is_empty());
        assert_eq!(tray::format_ongoing_tooltip(&tracker.titles()), "Faro · 澄屿");
    }

    #[test]
    fn ongoing_reminders_remove_by_task_scopes_to_task_and_occurrence() {
        let mut tracker = OngoingReminders::new();
        tracker.upsert("t1::2026-12-25::r1".into(), "晨会 25".into());
        tracker.upsert("t1::2026-12-26::r1".into(), "晨会 26".into());
        tracker.upsert("t10::2026-12-25::r1".into(), "无关任务".into());

        // Scoped to occurrence removes only that occurrence.
        assert!(tracker.remove_by_task("t1", Some("2026-12-25")));
        assert!(!tracker.remove_by_task("t1", Some("2026-12-25")));
        assert_eq!(tracker.titles(), vec!["晨会 26", "无关任务"]);

        // Scoped to task removes remaining entries for t1 without touching t10.
        assert!(tracker.remove_by_task("t1", None));
        assert!(!tracker.remove_by_task("t1", None));
        assert_eq!(tracker.titles(), vec!["无关任务"]);
    }

    #[test]
    fn apply_device_reminder_policy_handles_all_soft_only_and_silent() {
        let strong = DueReminder {
            fire_key: "t1::2026-12-25::r1".into(),
            task_id: "t1".into(),
            occurrence_key: "2026-12-25".into(),
            reminder_id: "r1".into(),
            title: "站会".into(),
            mode: ReminderMode::Strong,
            fire_at_ms: 1_700_000_000_000,
            start_at: Some(1_700_000_000_000),
            start_date: Some("2026-12-25".into()),
            is_all_day: false,
            snooze_count: 1,
            escalated_strong: true,
            reminder_message: None,
            list_name: None,
            priority: faro_core::Priority::None,
            resistance_level: faro_core::ResistanceLevel::L1,
            micro_step_0: None,
            rendered_title: String::new(),
            rendered_body: String::new(),
        };

        let all = apply_device_reminder_policy(DeviceReminderPolicy::All, &strong)
            .expect("All must emit reminder");
        assert_eq!(all.mode, ReminderMode::Strong);
        assert!(all.escalated_strong);
        assert_eq!(all.snooze_count, 1);

        let soft_only = apply_device_reminder_policy(DeviceReminderPolicy::SoftOnly, &strong)
            .expect("SoftOnly must emit downgraded soft reminder");
        assert_eq!(soft_only.mode, ReminderMode::Soft);
        assert!(!soft_only.escalated_strong);
        assert_eq!(soft_only.snooze_count, 1);

        assert!(apply_device_reminder_policy(DeviceReminderPolicy::Silent, &strong).is_none());
    }

    #[test]
    fn soft_alert_does_not_replace_active_strong_alert() {
        let strong = DueReminder {
            fire_key: "t1::2026-12-29::r1".into(),
            task_id: "t1".into(),
            occurrence_key: "2026-12-29".into(),
            reminder_id: "r1".into(),
            title: "重要强提醒".into(),
            mode: ReminderMode::Strong,
            fire_at_ms: 1_700_000_000_000,
            start_at: Some(1_700_000_000_000),
            start_date: Some("2026-12-29".into()),
            is_all_day: false,
            snooze_count: 0,
            escalated_strong: false,
            reminder_message: None,
            list_name: None,
            priority: faro_core::Priority::None,
            resistance_level: faro_core::ResistanceLevel::L1,
            micro_step_0: None,
            rendered_title: String::new(),
            rendered_body: String::new(),
        };
        let escalated = DueReminder {
            mode: ReminderMode::Soft,
            escalated_strong: true,
            ..strong.clone()
        };
        let soft = DueReminder {
            fire_key: "t2::2026-12-29::r2".into(),
            task_id: "t2".into(),
            occurrence_key: "2026-12-29".into(),
            reminder_id: "r2".into(),
            title: "普通轻提醒".into(),
            mode: ReminderMode::Soft,
            fire_at_ms: 1_700_000_001_000,
            start_at: Some(1_700_000_001_000),
            start_date: Some("2026-12-29".into()),
            is_all_day: false,
            snooze_count: 0,
            escalated_strong: false,
            reminder_message: None,
            list_name: None,
            priority: faro_core::Priority::None,
            resistance_level: faro_core::ResistanceLevel::L1,
            micro_step_0: None,
            rendered_title: String::new(),
            rendered_body: String::new(),
        };

        // Incoming soft alert must NOT silence/overwrite an open strong or escalated-strong alert.
        assert!(should_skip_soft_over_strong(Some(&strong), true, &soft));
        assert!(should_skip_soft_over_strong(Some(&escalated), true, &soft));

        // If the alert window is already closed, soft alert may open cleanly.
        assert!(!should_skip_soft_over_strong(Some(&strong), false, &soft));

        // Incoming strong or escalated alert may replace an active strong alert.
        assert!(!should_skip_soft_over_strong(Some(&strong), true, &strong));
        assert!(!should_skip_soft_over_strong(Some(&strong), true, &escalated));

        // Incoming soft or strong alert may replace an active soft alert.
        assert!(!should_skip_soft_over_strong(Some(&soft), true, &soft));
        assert!(!should_skip_soft_over_strong(Some(&soft), true, &strong));
    }

    #[test]
    fn resolve_windows_dispatch_honors_independent_toast_and_popup_switches() {
        let base_due = DueReminder {
            fire_key: "t1::2026-12-30::r1".into(),
            task_id: "t1".into(),
            occurrence_key: "2026-12-30".into(),
            reminder_id: "r1".into(),
            title: "站会".into(),
            mode: ReminderMode::Soft,
            fire_at_ms: 1_700_000_000_000,
            start_at: Some(1_700_000_000_000),
            start_date: Some("2026-12-30".into()),
            is_all_day: false,
            snooze_count: 0,
            escalated_strong: false,
            reminder_message: None,
            list_name: None,
            priority: faro_core::Priority::None,
            resistance_level: faro_core::ResistanceLevel::L1,
            micro_step_0: None,
            rendered_title: "Faro 提醒 · 站会".into(),
            rendered_body: "准备发言".into(),
        };
        let strong_due = DueReminder {
            mode: ReminderMode::Strong,
            ..base_due.clone()
        };
        let escalated_due = DueReminder {
            mode: ReminderMode::Soft,
            escalated_strong: true,
            ..base_due.clone()
        };
        let ongoing_due = DueReminder {
            mode: ReminderMode::Ongoing,
            ..base_due.clone()
        };

        // Defaults: soft -> toast + popup; strong/escalated -> popup only; ongoing -> neither
        let defaults = DeviceReminderSettings::default();
        let d_soft = resolve_windows_dispatch(&defaults, &base_due).unwrap();
        assert!(d_soft.show_toast);
        assert!(d_soft.show_popup);
        let d_strong = resolve_windows_dispatch(&defaults, &strong_due).unwrap();
        assert!(!d_strong.show_toast);
        assert!(d_strong.show_popup);
        let d_esc = resolve_windows_dispatch(&defaults, &escalated_due).unwrap();
        assert!(!d_esc.show_toast);
        assert!(d_esc.show_popup);
        let d_ongoing = resolve_windows_dispatch(&defaults, &ongoing_due).unwrap();
        assert!(!d_ongoing.show_toast);
        assert!(!d_ongoing.show_popup);

        // Toast only for soft, popup only for strong
        let split = DeviceReminderSettings {
            windows_popup_enabled: true,
            windows_popup_for_soft: false,
            windows_popup_for_strong: true,
            windows_system_toast_enabled: true,
            windows_system_toast_for_soft: true,
            windows_system_toast_for_strong: false,
            ..defaults.clone()
        };
        let sp_soft = resolve_windows_dispatch(&split, &base_due).unwrap();
        assert!(sp_soft.show_toast);
        assert!(!sp_soft.show_popup);
        let sp_strong = resolve_windows_dispatch(&split, &strong_due).unwrap();
        assert!(!sp_strong.show_toast);
        assert!(sp_strong.show_popup);

        // Master switches override per-mode flags
        let masters_off = DeviceReminderSettings {
            windows_popup_enabled: false,
            windows_popup_for_soft: true,
            windows_popup_for_strong: true,
            windows_system_toast_enabled: false,
            windows_system_toast_for_soft: true,
            windows_system_toast_for_strong: true,
            ..defaults.clone()
        };
        let m_strong = resolve_windows_dispatch(&masters_off, &strong_due).unwrap();
        assert!(!m_strong.show_toast);
        assert!(!m_strong.show_popup);

        // SoftOnly downgrades strong/escalated to soft flags
        let soft_only = DeviceReminderSettings {
            policy: DeviceReminderPolicy::SoftOnly,
            windows_popup_for_soft: false,
            windows_popup_for_strong: true,
            windows_system_toast_for_soft: true,
            windows_system_toast_for_strong: false,
            ..defaults.clone()
        };
        let so_strong = resolve_windows_dispatch(&soft_only, &strong_due).unwrap();
        assert_eq!(so_strong.effective_due.mode, ReminderMode::Soft);
        assert!(!so_strong.effective_due.escalated_strong);
        assert!(so_strong.show_toast);
        assert!(!so_strong.show_popup);

        // Silent returns None for all modes
        let silent = DeviceReminderSettings {
            policy: DeviceReminderPolicy::Silent,
            ..defaults
        };
        assert!(resolve_windows_dispatch(&silent, &base_due).is_none());
        assert!(resolve_windows_dispatch(&silent, &strong_due).is_none());
        assert!(resolve_windows_dispatch(&silent, &ongoing_due).is_none());
    }
}
