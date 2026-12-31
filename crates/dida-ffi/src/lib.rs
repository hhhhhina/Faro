pub mod api {
    use std::collections::HashMap;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, OnceLock, Weak};

    use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
    use chrono_tz::Tz;
    use dida_core::{
        parse_quick_capture, render_reminder_text, CreateTaskInput, DeviceReminderPolicy,
        DeviceReminderPolicyRepo, DiagnoseAction, DidaDb, DidaError, DueReminder, EconomyRepo,
        FocusMode, FocusRepo, HabitRepo, HolidayCalendar, LanClientConfigRepo, LanSyncClient,
        OccurrenceStatus, PlanningEngine, RecurrenceEngine, ReminderMode, ReminderScheduler,
        ReminderTemplateContext, Result, SettingsRepo, TaskFilter, TaskRepo, TaskStatus, TaskView,
        VaultCrypto, DEFAULT_MIN_PERSIST_SEC,
    };
    use serde::Serialize;
    use serde_json::json;

    const MS_PER_MINUTE: i64 = 60_000;
    const MAX_WIDGET_TODAY_ITEMS: usize = 12;
    const MAX_CALENDAR_DAY_TITLES: usize = 3;
    const MAX_CALENDAR_DESCRIPTION_CHARS: usize = 1000;

    struct DbCache {
        last: Option<(PathBuf, Arc<DidaDb>)>,
        active: HashMap<PathBuf, Weak<DidaDb>>,
    }

    static DB_CACHE: OnceLock<Mutex<DbCache>> = OnceLock::new();
    static MUTATION_LISTENER: OnceLock<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>> =
        OnceLock::new();

    pub fn register_mutation_listener(cb: Arc<dyn Fn() + Send + Sync>) {
        let slot = MUTATION_LISTENER.get_or_init(|| Mutex::new(None));
        let mut guard = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(cb);
    }

    fn notify_mutation() {
        let cb = MUTATION_LISTENER.get().and_then(|slot| {
            slot.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        });
        if let Some(cb) = cb {
            cb();
        }
    }

    fn normalize_db_path(path: &Path) -> PathBuf {
        if let (Some(parent), Some(file_name)) = (path.parent(), path.file_name()) {
            let parent_dir = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            if let Ok(canon_parent) = std::fs::canonicalize(parent_dir) {
                return canon_parent.join(file_name);
            }
        }
        path.to_path_buf()
    }

    pub fn open_shared_db(path: &Path) -> Result<Arc<DidaDb>> {
        if path.as_os_str().is_empty() {
            return Err(DidaError::Validation("db_path cannot be empty".into()));
        }
        let normalized = normalize_db_path(path);
        let cache = DB_CACHE.get_or_init(|| {
            Mutex::new(DbCache {
                last: None,
                active: HashMap::new(),
            })
        });
        let mut guard = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((cached_path, cached_db)) = guard.last.as_ref() {
            if cached_path == &normalized {
                return Ok(Arc::clone(cached_db));
            }
        }
        if let Some(existing) = guard.active.get(&normalized).and_then(Weak::upgrade) {
            guard.last = Some((normalized, Arc::clone(&existing)));
            return Ok(existing);
        }
        guard.active.retain(|_, weak| weak.strong_count() > 0);
        let db = Arc::new(DidaDb::open(&normalized)?);
        guard
            .active
            .insert(normalized.clone(), Arc::downgrade(&db));
        guard.last = Some((normalized, Arc::clone(&db)));
        Ok(db)
    }

    #[derive(Debug, Clone, Serialize)]
    struct WidgetTaskItem {
        id: String,
        title: String,
        priority: i64,
        is_overdue: bool,
        time_label: Option<String>,
        is_recurring: bool,
        occurrence_key: Option<String>,
    }

    #[derive(Debug, Clone, Serialize)]
    struct WidgetCalendarDay {
        date: String,
        day_num: u32,
        weekday: &'static str,
        count: usize,
        titles: Vec<String>,
    }

    #[derive(Debug, Clone, Serialize)]
    struct WidgetHabitItem {
        id: String,
        name: String,
        section: &'static str,
        today_count: u32,
        target_count: u32,
        completed: bool,
        current_streak: u32,
    }

    #[derive(Debug, Clone, Serialize)]
    struct CalendarSyncEvent {
        occ_key: String,
        task_id: String,
        occurrence_key: String,
        title: String,
        rendered_title: String,
        rendered_body: String,
        description: String,
        start_ms: i64,
        end_ms: i64,
        is_all_day: bool,
        timezone: String,
        reminder_offsets_minutes: Vec<u32>,
    }

    fn parse_hhmm_strict(raw: &str) -> Option<NaiveTime> {
        let bytes = raw.trim().as_bytes();
        if bytes.len() != 5
            || bytes[2] != b':'
            || !bytes[0].is_ascii_digit()
            || !bytes[1].is_ascii_digit()
            || !bytes[3].is_ascii_digit()
            || !bytes[4].is_ascii_digit()
        {
            return None;
        }
        let hour = u32::from(bytes[0] - b'0') * 10 + u32::from(bytes[1] - b'0');
        let min = u32::from(bytes[3] - b'0') * 10 + u32::from(bytes[4] - b'0');
        NaiveTime::from_hms_opt(hour, min, 0)
    }

    fn build_calendar_description(
        rendered_body: &str,
        micro_step_0: Option<&str>,
        notes_md: &str,
    ) -> String {
        let mut parts: Vec<&str> = Vec::with_capacity(3);
        for candidate in [
            rendered_body.trim(),
            micro_step_0.map(str::trim).unwrap_or(""),
            notes_md.trim(),
        ] {
            if !candidate.is_empty() && !parts.contains(&candidate) {
                parts.push(candidate);
            }
        }
        parts
            .join("\n\n")
            .chars()
            .take(MAX_CALENDAR_DESCRIPTION_CHARS)
            .collect()
    }

    fn compute_calendar_reminder_offsets(
        task: &dida_core::Task,
        occ_start_date: NaiveDate,
        start_ms: i64,
        task_zone: Tz,
        default_offset_minutes: u32,
    ) -> Vec<u32> {
        let active: Vec<_> = task
            .reminders
            .iter()
            .filter(|r| r.deleted_at.is_none())
            .collect();
        if active.is_empty() {
            return vec![default_offset_minutes];
        }
        let mut offsets = Vec::with_capacity(active.len());
        for reminder in active {
            let mins: u32 = if let Some(ref ft) = reminder.fixed_time {
                if let Some(time) = parse_hhmm_strict(ft) {
                    let fire_ms = resolve_local_dt_ms(occ_start_date, time, task_zone)
                        .saturating_add(
                            reminder
                                .offset_minutes
                                .unwrap_or(0)
                                .saturating_mul(MS_PER_MINUTE),
                        );
                    if fire_ms < start_ms {
                        let diff_min = (start_ms - fire_ms) / MS_PER_MINUTE;
                        u32::try_from(diff_min.max(0)).unwrap_or(u32::MAX)
                    } else {
                        0
                    }
                } else {
                    0
                }
            } else if let Some(offset) = reminder.offset_minutes {
                if offset < 0 {
                    u32::try_from(offset.unsigned_abs()).unwrap_or(u32::MAX)
                } else {
                    0
                }
            } else {
                0
            };
            offsets.push(mins);
        }
        offsets.sort_unstable();
        offsets.dedup();
        offsets
    }

    fn ok_json<T: Serialize>(data: T) -> String {
        json!({ "ok": true, "data": data }).to_string()
    }

    fn err_json(msg: impl Into<String>) -> String {
        json!({ "ok": false, "error": msg.into() }).to_string()
    }

    /// Wraps an FFI API handler in a JSON envelope (`{"ok":...}`).
    ///
    /// Note: workspace `[profile.release]` intentionally keeps `panic = "abort"`
    /// for minimal APK footprint; `catch_unwind` guards debug/test builds while
    /// all untrusted inputs return `Result` errors without panicking.
    pub(crate) fn wrap_json<T, F>(f: F) -> String
    where
        T: Serialize,
        F: FnOnce() -> Result<T>,
    {
        match catch_unwind(AssertUnwindSafe(f)) {
            Ok(Ok(data)) => ok_json(data),
            Ok(Err(err)) => err_json(err.to_string()),
            Err(payload) => {
                let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "native panic".to_string()
                };
                err_json(format!("panic: {msg}"))
            }
        }
    }

    fn open_cached_db(db_path: &str) -> Result<Arc<DidaDb>> {
        let trimmed = db_path.trim();
        if trimmed.is_empty() {
            return Err(DidaError::Validation("db_path cannot be empty".into()));
        }
        open_shared_db(Path::new(trimmed))
    }

    fn parse_tz(tz: &str) -> Result<Tz> {
        tz.trim()
            .parse::<Tz>()
            .map_err(|_| DidaError::Validation(format!("invalid timezone '{tz}'")))
    }

    fn parse_date_strict(label: &str, raw: &str) -> Result<NaiveDate> {
        let s = raw.trim();
        if s.len() != 10 {
            return Err(DidaError::Validation(format!(
                "invalid {label} '{raw}': expected YYYY-MM-DD"
            )));
        }
        NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| {
            DidaError::Validation(format!("invalid {label} '{raw}': expected YYYY-MM-DD"))
        })
    }

    fn policy_str(policy: DeviceReminderPolicy) -> &'static str {
        match policy {
            DeviceReminderPolicy::All => "all",
            DeviceReminderPolicy::SoftOnly => "soft_only",
            DeviceReminderPolicy::Silent => "silent",
        }
    }

    fn parse_policy(raw: &str) -> Result<DeviceReminderPolicy> {
        match raw.trim() {
            "all" => Ok(DeviceReminderPolicy::All),
            "soft_only" => Ok(DeviceReminderPolicy::SoftOnly),
            "silent" => Ok(DeviceReminderPolicy::Silent),
            other => Err(DidaError::Validation(format!(
                "invalid device reminder policy '{other}': expected all, soft_only, or silent"
            ))),
        }
    }

    fn resolve_local_dt_ms(date: NaiveDate, time: NaiveTime, zone: Tz) -> i64 {
        let naive = date.and_time(time);
        match zone.from_local_datetime(&naive) {
            chrono::LocalResult::Single(dt) => dt.timestamp_millis(),
            chrono::LocalResult::Ambiguous(first, _) => first.timestamp_millis(),
            chrono::LocalResult::None => {
                // Step forward up to 3 hours across a spring-forward DST gap.
                for minutes in 1..=180 {
                    let candidate = naive + Duration::minutes(minutes);
                    if let chrono::LocalResult::Single(dt) = zone.from_local_datetime(&candidate) {
                        return dt.timestamp_millis();
                    }
                }
                naive.and_utc().timestamp_millis()
            }
        }
    }

    fn day_bounds_ms(date: NaiveDate, zone: Tz) -> (i64, i64) {
        let midnight = NaiveTime::from_hms_opt(0, 0, 0).expect("valid midnight");
        let start_ms = resolve_local_dt_ms(date, midnight, zone);
        let next_date = date.succ_opt().unwrap_or(date);
        let end_ms = resolve_local_dt_ms(next_date, midnight, zone);
        (start_ms, end_ms)
    }

    fn ms_to_local_dt(ts_ms: i64, zone: Tz) -> Option<DateTime<Tz>> {
        DateTime::from_timestamp_millis(ts_ms).map(|dt| dt.with_timezone(&zone))
    }

    fn cn_weekday(date: NaiveDate) -> &'static str {
        match date.weekday() {
            Weekday::Mon => "周一",
            Weekday::Tue => "周二",
            Weekday::Wed => "周三",
            Weekday::Thu => "周四",
            Weekday::Fri => "周五",
            Weekday::Sat => "周六",
            Weekday::Sun => "周日",
        }
    }

    pub fn init(db_path: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let vault_fingerprint = VaultCrypto::ensure_vault_key(&db)?.fingerprint();
            Ok(json!({
                "device_id": db.device_id(),
                "vault_fingerprint": vault_fingerprint,
            }))
        })
    }

    pub fn list_upcoming_reminders(db_path: &str, horizon_ms: i64, tz: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let settings = SettingsRepo::load_device_reminder_settings(&db)?;
            let prefs = SettingsRepo::load_preferences(&db)?;
            let policy = settings.policy;
            let reminders = if policy == DeviceReminderPolicy::Silent {
                Vec::<DueReminder>::new()
            } else {
                let cal = HolidayCalendar::bundled();
                let now_ms = Utc::now().timestamp_millis();
                let mut list =
                    ReminderScheduler::list_upcoming(&db, &cal, now_ms, horizon_ms, tz)?;
                if policy == DeviceReminderPolicy::SoftOnly {
                    for r in &mut list {
                        if r.mode == ReminderMode::Strong || r.escalated_strong {
                            r.mode = ReminderMode::Soft;
                            r.escalated_strong = false;
                        }
                    }
                }
                list
            };
            Ok(json!({
                "policy": policy_str(policy),
                "android_local_alarm_enabled": settings.android_local_alarm_enabled,
                "snooze_presets": prefs.reminder_snooze_presets,
                "auto_escalate_on_snooze": prefs.reminder_auto_escalate_on_snooze,
                "default_focus_minutes": prefs.default_focus_minutes,
                "default_icebreaker_minutes": prefs.default_icebreaker_minutes,
                "strong_sound_preset": settings.strong_sound_preset,
                "custom_sound_file": settings.custom_sound_file,
                "sound_volume": settings.sound_volume,
                "reminders": reminders,
            }))
        })
    }

    pub fn get_device_reminder_settings_json(db_path: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            SettingsRepo::load_device_reminder_settings(&db)
        })
    }

    pub fn list_calendar_sync_events_json(db_path: &str, horizon_days: i64, tz: &str) -> String {
        wrap_json(|| {
            let zone = parse_tz(tz)?;
            let db = open_cached_db(db_path)?;
            let settings = SettingsRepo::load_device_reminder_settings(&db)?;
            let effective_horizon: u32 = if horizon_days <= 0 {
                settings.android_calendar_sync_horizon_days.clamp(7, 90)
            } else {
                u32::try_from(horizon_days.clamp(7, 90)).unwrap_or(90)
            };

            if !settings.android_calendar_sync_enabled {
                return Ok(json!({
                    "enabled": false,
                    "calendar_id": settings.android_calendar_id,
                    "sync_all_day": settings.android_calendar_sync_all_day,
                    "horizon_days": effective_horizon,
                    "events": [],
                }));
            }

            let prefs = SettingsRepo::load_preferences(&db)?;

            let today = Utc::now().with_timezone(&zone).date_naive();
            let to_date = today + Duration::days(i64::from(effective_horizon));
            let cal = HolidayCalendar::bundled();

            let list_names: HashMap<String, String> = {
                let conn = db.conn();
                let mut stmt = conn.prepare("SELECT id, name FROM lists WHERE deleted_at IS NULL")?;
                let rows = stmt
                    .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                rows.into_iter().collect()
            };

            let tasks = TaskRepo::list(
                &db,
                TaskFilter {
                    include_done: false,
                    include_deleted: false,
                    ..Default::default()
                },
            )?;

            let mut events = Vec::new();
            for task in tasks {
                if task.status != TaskStatus::Todo || task.deleted_at.is_some() {
                    continue;
                }
                if !settings.android_calendar_sync_all_day && task.is_all_day {
                    continue;
                }
                if task.start_date.is_none() && task.start_at.is_none() {
                    continue;
                }

                let task_zone = task
                    .timezone
                    .as_deref()
                    .and_then(|s| s.parse::<Tz>().ok())
                    .unwrap_or(zone);
                let list_name = task
                    .list_id
                    .as_deref()
                    .and_then(|id| list_names.get(id))
                    .map(String::as_str);

                let occs = RecurrenceEngine::project_occurrences(&db, &task, today, to_date, &cal)?;
                for occ in occs {
                    if occ.status != OccurrenceStatus::Todo {
                        continue;
                    }
                    let (start_ms, end_ms, event_tz, time_label) = if task.is_all_day {
                        let start_utc = occ
                            .start_date
                            .and_hms_opt(0, 0, 0)
                            .expect("valid midnight")
                            .and_utc()
                            .timestamp_millis();
                        let next_day = occ.start_date.succ_opt().unwrap_or(occ.start_date);
                        let end_utc = next_day
                            .and_hms_opt(0, 0, 0)
                            .expect("valid midnight")
                            .and_utc()
                            .timestamp_millis();
                        (start_utc, end_utc, "UTC".to_string(), String::new())
                    } else {
                        let Some(sa) = occ.start_at else {
                            continue;
                        };
                        let ea = occ
                            .end_at
                            .filter(|&e| e > sa)
                            .unwrap_or_else(|| sa.saturating_add(30 * MS_PER_MINUTE));
                        let label = ms_to_local_dt(sa, task_zone)
                            .map(|dt| dt.format("%H:%M").to_string())
                            .unwrap_or_default();
                        (sa, ea, task_zone.name().to_string(), label)
                    };

                    let date_label = occ.start_date.format("%Y-%m-%d").to_string();
                    let (rendered_title, rendered_body) = render_reminder_text(
                        &prefs,
                        &ReminderTemplateContext {
                            title: &task.title,
                            time_label: &time_label,
                            date_label: &date_label,
                            list_name,
                            priority: task.priority,
                            resistance_level: task.resistance_level,
                            micro_step_0: task.micro_step_0.as_deref(),
                            reminder_message: task.reminder_message.as_deref(),
                        },
                    );
                    let description = build_calendar_description(
                        &rendered_body,
                        task.micro_step_0.as_deref(),
                        &task.notes_md,
                    );
                    let reminder_offsets_minutes = compute_calendar_reminder_offsets(
                        &task,
                        occ.start_date,
                        start_ms,
                        task_zone,
                        settings.android_calendar_reminder_minutes,
                    );
                    let occ_key = format!("{}::{}", task.id, occ.occurrence_key);
                    events.push(CalendarSyncEvent {
                        occ_key,
                        task_id: task.id.clone(),
                        occurrence_key: occ.occurrence_key,
                        title: task.title.clone(),
                        rendered_title,
                        rendered_body,
                        description,
                        start_ms,
                        end_ms,
                        is_all_day: task.is_all_day,
                        timezone: event_tz,
                        reminder_offsets_minutes,
                    });
                }
            }

            events.sort_by(|a, b| {
                a.start_ms
                    .cmp(&b.start_ms)
                    .then_with(|| a.occ_key.cmp(&b.occ_key))
            });

            Ok(json!({
                "enabled": settings.android_calendar_sync_enabled,
                "calendar_id": settings.android_calendar_id,
                "sync_all_day": settings.android_calendar_sync_all_day,
                "horizon_days": effective_horizon,
                "events": events,
            }))
        })
    }

    pub fn mark_reminder_fired(
        db_path: &str,
        fire_key: &str,
        task_id: &str,
        occ_key: &str,
        reminder_id: &str,
        fired_at_ms: i64,
    ) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            ReminderScheduler::mark_fired(
                &db,
                fire_key,
                task_id,
                occ_key,
                reminder_id,
                fired_at_ms,
            )?;
            Ok(json!({
                "fire_key": fire_key,
                "fired_at_ms": fired_at_ms,
            }))
        })
    }

    pub fn snooze_reminder(
        db_path: &str,
        fire_key: &str,
        task_id: &str,
        occ_key: &str,
        reminder_id: &str,
        minutes: i64,
    ) -> String {
        wrap_json(|| {
            if minutes <= 0 {
                return Err(DidaError::Validation(
                    "snooze minutes must be greater than 0".into(),
                ));
            }
            let offset_ms = minutes
                .checked_mul(MS_PER_MINUTE)
                .ok_or_else(|| DidaError::Validation("snooze minutes overflow".into()))?;
            let now_ms = Utc::now().timestamp_millis();
            let snooze_until_ms = now_ms
                .checked_add(offset_ms)
                .ok_or_else(|| DidaError::Validation("snooze_until_ms overflow".into()))?;
            let db = open_cached_db(db_path)?;
            ReminderScheduler::snooze(
                &db,
                fire_key,
                task_id,
                occ_key,
                reminder_id,
                snooze_until_ms,
            )?;
            notify_mutation();
            Ok(json!({
                "snooze_until_ms": snooze_until_ms,
                "next_escalated_strong": true,
            }))
        })
    }

    pub fn dismiss_reminder(
        db_path: &str,
        fire_key: &str,
        task_id: &str,
        occ_key: &str,
        reminder_id: &str,
        dismissed_at_ms: i64,
    ) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            ReminderScheduler::dismiss(
                &db,
                fire_key,
                task_id,
                occ_key,
                reminder_id,
                dismissed_at_ms,
            )?;
            notify_mutation();
            Ok(json!({
                "fire_key": fire_key,
                "dismissed_at_ms": dismissed_at_ms,
            }))
        })
    }

    pub fn complete_task_or_occurrence(
        db_path: &str,
        task_id: &str,
        occ_key: &str,
        tz: &str,
    ) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let task = TaskRepo::get(&db, task_id)?;
            if task.recurrence_rule_json.is_some() {
                let now_ms = Utc::now().timestamp_millis();
                let cal = HolidayCalendar::bundled();
                let resolved_occ_key = if occ_key.trim().is_empty() {
                    RecurrenceEngine::resolve_pending_occurrence_key(&db, task_id, now_ms, tz, &cal)?
                } else {
                    occ_key.trim().to_string()
                };
                let result =
                    RecurrenceEngine::complete_occurrence(&db, task_id, &resolved_occ_key, now_ms)?;
                notify_mutation();
                Ok(json!({
                    "kind": "occurrence",
                    "task_id": task_id,
                    "occurrence_key": resolved_occ_key,
                    "result": result,
                }))
            } else {
                let completed = TaskRepo::complete(&db, task_id)?;
                notify_mutation();
                Ok(json!({
                    "kind": "task",
                    "task_id": task_id,
                    "task": completed,
                }))
            }
        })
    }

    pub fn start_focus_from_reminder(
        db_path: &str,
        fire_key: &str,
        task_id: &str,
        occ_key: &str,
        reminder_id: &str,
        title: &str,
    ) -> String {
        wrap_json(|| {
            let is_test = fire_key.starts_with("test::");
            if !is_test
                && (fire_key.trim().is_empty()
                    || task_id.trim().is_empty()
                    || occ_key.trim().is_empty()
                    || reminder_id.trim().is_empty())
            {
                return Err(DidaError::Validation(
                    "reminder fire identity fields cannot be empty".into(),
                ));
            }
            let db = open_cached_db(db_path)?;
            let prefs = SettingsRepo::load_preferences(&db)?;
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

            let session = db.with_immediate_tx(|tx| {
                let open_sessions: Vec<(String, i64)> = {
                    let mut stmt = tx.prepare(
                        "SELECT id, started_at
                         FROM focus_sessions
                         WHERE ended_at IS NULL AND deleted_at IS NULL",
                    )?;
                    let rows = stmt
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    rows
                };
                for (prev_id, prev_started_at) in open_sessions {
                    let finish_at_ms = now_ms.max(prev_started_at);
                    FocusRepo::finish_in_tx(
                        &db,
                        tx,
                        &prev_id,
                        finish_at_ms,
                        DEFAULT_MIN_PERSIST_SEC,
                        None,
                    )?;
                }

                let new_session = FocusRepo::start_in_tx(
                    &db,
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
                        occ_key,
                        reminder_id,
                        now_ms,
                    )?;
                }

                Ok(new_session)
            })?;

            notify_mutation();
            Ok(json!({
                "session": session,
                "target_minutes": prefs.default_focus_minutes,
            }))
        })
    }

    pub fn widget_today_snapshot(db_path: &str, date: &str, tz: &str) -> String {
        wrap_json(|| {
            let target_date = parse_date_strict("date", date)?;
            let date_str = target_date.format("%Y-%m-%d").to_string();
            let zone = parse_tz(tz)?;
            let cal = HolidayCalendar::bundled();
            let db = open_cached_db(db_path)?;

            let tasks = TaskRepo::list(
                &db,
                TaskFilter {
                    view: Some(TaskView::Today {
                        date: date_str.clone(),
                    }),
                    timezone: Some(tz.to_string()),
                    ..Default::default()
                },
            )?;

            let mut sortable: Vec<(bool, i64, i64, WidgetTaskItem)> =
                Vec::with_capacity(tasks.len());
            for task in tasks {
                let task_zone = task
                    .timezone
                    .as_deref()
                    .and_then(|s| s.parse::<Tz>().ok())
                    .unwrap_or(zone);
                let is_recurring = task.recurrence_rule_json.is_some();

                let (is_overdue, occurrence_key, effective_start_at) = if is_recurring {
                    let occs = RecurrenceEngine::project_occurrences(
                        &db,
                        &task,
                        target_date,
                        target_date,
                        &cal,
                    )?;
                    if let Some(occ) = occs
                        .into_iter()
                        .find(|o| o.status == OccurrenceStatus::Todo)
                    {
                        (
                            occ.start_date < target_date,
                            Some(occ.occurrence_key),
                            occ.start_at.or(task.start_at),
                        )
                    } else {
                        let overdue = task
                            .start_date
                            .as_deref()
                            .map(|d| d < date_str.as_str())
                            .unwrap_or(false);
                        (overdue, None, task.start_at)
                    }
                } else {
                    let due_anchor = task.end_date.as_deref().or(task.start_date.as_deref());
                    let overdue = if let Some(anchor) = due_anchor {
                        anchor < date_str.as_str()
                    } else if let Some(sa) = task.start_at {
                        ms_to_local_dt(sa, task_zone)
                            .map(|dt| dt.date_naive() < target_date)
                            .unwrap_or(false)
                    } else {
                        false
                    };
                    (overdue, None, task.start_at)
                };

                let time_label = if task.is_all_day {
                    None
                } else {
                    effective_start_at
                        .and_then(|ms| ms_to_local_dt(ms, task_zone))
                        .map(|dt| dt.format("%H:%M").to_string())
                };
                let priority = task.priority.as_i64();
                let sort_time = effective_start_at.unwrap_or(i64::MAX);

                sortable.push((
                    is_overdue,
                    priority,
                    sort_time,
                    WidgetTaskItem {
                        id: task.id,
                        title: task.title,
                        priority,
                        is_overdue,
                        time_label,
                        is_recurring,
                        occurrence_key,
                    },
                ));
            }

            sortable.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.2.cmp(&b.2))
                    .then_with(|| a.3.title.cmp(&b.3.title))
                    .then_with(|| a.3.id.cmp(&b.3.id))
            });

            let overdue_count = sortable.iter().filter(|e| e.0).count();
            let today_count = sortable.len() - overdue_count;
            let items: Vec<WidgetTaskItem> = sortable
                .into_iter()
                .take(MAX_WIDGET_TODAY_ITEMS)
                .map(|e| e.3)
                .collect();

            let (day_start_ms, day_end_ms) = day_bounds_ms(target_date, zone);
            let done_today_count: usize = {
                let conn = db.conn();
                let done_tasks: i64 = conn.query_row(
                    "SELECT COUNT(*)
                     FROM tasks
                     WHERE deleted_at IS NULL
                       AND status = 'done'
                       AND completed_at >= ?1
                       AND completed_at < ?2",
                    [day_start_ms, day_end_ms],
                    |r| r.get(0),
                )?;
                let done_occs: i64 = conn.query_row(
                    "SELECT COUNT(*)
                     FROM task_occurrences o
                     JOIN tasks t ON t.id = o.task_id
                     WHERE o.deleted_at IS NULL
                       AND t.deleted_at IS NULL
                       AND o.status = 'done'
                       AND o.completed_at >= ?1
                       AND o.completed_at < ?2",
                    [day_start_ms, day_end_ms],
                    |r| r.get(0),
                )?;
                usize::try_from(done_tasks.saturating_add(done_occs).max(0)).unwrap_or(0)
            };

            Ok(json!({
                "date": date_str,
                "overdue_count": overdue_count,
                "today_count": today_count,
                "done_today_count": done_today_count,
                "items": items,
            }))
        })
    }

    pub fn widget_calendar_snapshot(db_path: &str, date: &str, tz: &str) -> String {
        wrap_json(|| {
            let start = parse_date_strict("date", date)?;
            let end = start + Duration::days(6);
            let date_str = start.format("%Y-%m-%d").to_string();
            let zone = parse_tz(tz)?;
            let cal = HolidayCalendar::bundled();
            let db = open_cached_db(db_path)?;

            let range = PlanningEngine::calendar_range(&db, start, end, tz, &cal)?;
            let tasks = TaskRepo::list(
                &db,
                TaskFilter {
                    include_done: true,
                    include_deleted: false,
                    timezone: Some(tz.to_string()),
                    ..Default::default()
                },
            )?;
            let task_map: HashMap<String, (String, Option<NaiveDate>, bool, Tz)> = tasks
                .into_iter()
                .map(|t| {
                    let end_date = t
                        .end_date
                        .as_deref()
                        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
                    let is_recurring = t.recurrence_rule_json.is_some();
                    let task_zone = t
                        .timezone
                        .as_deref()
                        .and_then(|s| s.parse::<Tz>().ok())
                        .unwrap_or(zone);
                    (t.id, (t.title, end_date, is_recurring, task_zone))
                })
                .collect();

            let mut day_titles: HashMap<NaiveDate, Vec<String>> = HashMap::new();
            for occ in range
                .all_day_items
                .into_iter()
                .chain(range.scheduled_items.into_iter())
            {
                if occ.status != OccurrenceStatus::Todo {
                    continue;
                }
                let Some((title, task_end_date, is_recurring, task_zone)) =
                    task_map.get(&occ.task_id)
                else {
                    continue;
                };
                let occ_end_date = match (occ.start_at, occ.end_at) {
                    (Some(sa), Some(ea)) if ea > sa => ms_to_local_dt(ea.saturating_sub(1), *task_zone)
                        .map(|dt| dt.date_naive())
                        .unwrap_or(occ.start_date)
                        .max(occ.start_date),
                    _ if !*is_recurring => task_end_date
                        .map(|ed| ed.max(occ.start_date))
                        .unwrap_or(occ.start_date),
                    _ => occ.start_date,
                };
                let range_start = occ.start_date.max(start);
                let range_end = occ_end_date.min(end);
                if range_start <= range_end {
                    let mut d = range_start;
                    while d <= range_end {
                        day_titles.entry(d).or_default().push(title.clone());
                        match d.succ_opt() {
                            Some(next) => d = next,
                            None => break,
                        }
                    }
                }
            }

            let mut days = Vec::with_capacity(7);
            for offset in 0..7 {
                let d = start + Duration::days(offset);
                let all_titles = day_titles.remove(&d).unwrap_or_default();
                let count = all_titles.len();
                let titles = all_titles
                    .into_iter()
                    .take(MAX_CALENDAR_DAY_TITLES)
                    .collect();
                days.push(WidgetCalendarDay {
                    date: d.format("%Y-%m-%d").to_string(),
                    day_num: d.day(),
                    weekday: cn_weekday(d),
                    count,
                    titles,
                });
            }

            let month_label = format!("{}年{:02}月", start.year(), start.month());
            Ok(json!({
                "date": date_str,
                "month_label": month_label,
                "days": days,
            }))
        })
    }

    pub fn widget_habits_snapshot(db_path: &str, date: &str) -> String {
        wrap_json(|| {
            let target_date = parse_date_strict("date", date)?;
            let date_str = target_date.format("%Y-%m-%d").to_string();
            let db = open_cached_db(db_path)?;
            let statuses = HabitRepo::status_for_date(&db, &date_str)?;
            let total_count = statuses.len();
            let completed_count = statuses.iter().filter(|s| s.completed).count();
            let items: Vec<WidgetHabitItem> = statuses
                .into_iter()
                .map(|s| WidgetHabitItem {
                    id: s.habit.id,
                    name: s.habit.name,
                    section: s.habit.section.as_str(),
                    today_count: s.today_count,
                    target_count: s.habit.target_count,
                    completed: s.completed,
                    current_streak: s.current_streak,
                })
                .collect();

            Ok(json!({
                "date": date_str,
                "completed_count": completed_count,
                "total_count": total_count,
                "items": items,
            }))
        })
    }

    pub fn habit_checkin(db_path: &str, habit_id: &str, date: &str, delta: i32) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let status = HabitRepo::checkin(&db, habit_id, date, delta)?;
            notify_mutation();
            Ok(status)
        })
    }

    pub fn quick_add_task(db_path: &str, raw: &str, tz: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let now_ms = Utc::now().timestamp_millis();
            let draft = parse_quick_capture(raw, now_ms, tz)?;
            let created = TaskRepo::create(
                &db,
                CreateTaskInput {
                    title: draft.title,
                    start_date: draft.start_date,
                    end_date: draft.end_date,
                    start_at: draft.start_at,
                    end_at: draft.end_at,
                    is_all_day: draft.is_all_day,
                    priority: draft.priority,
                    tags: draft.tags,
                    timezone: Some(tz.to_string()),
                    ..Default::default()
                },
            )?;
            notify_mutation();
            Ok(created)
        })
    }

    pub fn get_device_reminder_policy(db_path: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let policy = DeviceReminderPolicyRepo::load(&db)?;
            Ok(json!({ "policy": policy_str(policy) }))
        })
    }

    pub fn set_device_reminder_policy(db_path: &str, policy: &str) -> String {
        wrap_json(|| {
            let parsed = parse_policy(policy)?;
            let db = open_cached_db(db_path)?;
            let saved = DeviceReminderPolicyRepo::save(&db, parsed)?;
            notify_mutation();
            Ok(json!({ "policy": policy_str(saved) }))
        })
    }

    pub fn lan_sync_once(db_path: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let Some(cfg) = LanClientConfigRepo::load(&db)? else {
                return Ok(json!({
                    "paired": false,
                    "applied_ops": 0,
                }));
            };
            let summary = LanSyncClient::sync_once(&db, &cfg.host_addr, &cfg.device_token)?;
            if summary.applied_ops > 0 {
                notify_mutation();
            }
            Ok(json!({
                "paired": true,
                "pushed_ops": summary.pushed_ops,
                "pulled_ops": summary.pulled_ops,
                "applied_ops": summary.applied_ops,
                "latest_host_seq": summary.latest_host_seq,
            }))
        })
    }

    pub fn get_lan_client_status(db_path: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let cfg = LanClientConfigRepo::load(&db)?;
            // Never expose device_token over FFI/JNI.
            Ok(json!({
                "paired": cfg.is_some(),
                "host_device_id": cfg.as_ref().map(|c| c.host_device_id.clone()),
                "host_addr": cfg.as_ref().map(|c| c.host_addr.clone()),
            }))
        })
    }

    pub fn get_wish_summary_json(db_path: &str, today_date: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            EconomyRepo::get_summary(&db, today_date)
        })
    }

    pub fn start_icebreaker_5m(db_path: &str, task_id: &str, title: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let prefs = SettingsRepo::load_preferences(&db)?;
            let target_minutes = prefs.default_icebreaker_minutes;
            let fallback_title = format!("{target_minutes} 分钟破冰");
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
                    TaskRepo::get(&db, tid)
                        .map(|t| t.title)
                        .unwrap_or_else(|_| fallback_title.clone())
                } else {
                    fallback_title
                }
            };

            let session = db.with_immediate_tx(|tx| {
                let open_sessions: Vec<(String, i64)> = {
                    let mut stmt = tx.prepare(
                        "SELECT id, started_at
                         FROM focus_sessions
                         WHERE ended_at IS NULL AND deleted_at IS NULL",
                    )?;
                    let rows = stmt
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    rows
                };
                for (prev_id, prev_started_at) in open_sessions {
                    let finish_at_ms = now_ms.max(prev_started_at);
                    FocusRepo::finish_in_tx(
                        &db,
                        tx,
                        &prev_id,
                        finish_at_ms,
                        DEFAULT_MIN_PERSIST_SEC,
                        None,
                    )?;
                }

                FocusRepo::start_in_tx(
                    &db,
                    tx,
                    resolved_task_id,
                    &resolved_title,
                    FocusMode::Countdown,
                    now_ms,
                )
            })?;

            notify_mutation();
            Ok(json!({
                "session": session,
                "target_minutes": target_minutes,
            }))
        })
    }

    pub fn diagnose_task(db_path: &str, task_id: &str, action: &str, detail: &str) -> String {
        wrap_json(|| {
            let tid = task_id.trim();
            if tid.is_empty() {
                return Err(DidaError::Validation("task_id cannot be empty".into()));
            }
            let parsed_action = match action.trim().to_ascii_lowercase().as_str() {
                "swap_2min" => DiagnoseAction::SwapTwoMin,
                other => DiagnoseAction::parse(other)?,
            };
            let detail_opt = {
                let trimmed = detail.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            };
            let db = open_cached_db(db_path)?;
            let updated = TaskRepo::diagnose(&db, tid, parsed_action, detail_opt)?;
            notify_mutation();
            Ok(json!({ "task": updated }))
        })
    }

    pub fn get_wip_status(db_path: &str, today_date: &str) -> String {
        wrap_json(|| {
            let db = open_cached_db(db_path)?;
            let summary = EconomyRepo::get_summary(&db, today_date)?;
            Ok(json!({
                "wip_open_count": summary.wip_open_count,
                "wip_overloaded": summary.wip_overloaded,
                "pending_hold_balance": summary.pending_hold_balance,
            }))
        })
    }
}

#[cfg(target_os = "android")]
pub mod android_jni {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use jni::objects::{JClass, JString};
    use jni::sys::{jint, jlong, jstring};
    use jni::JNIEnv;

    use crate::api;

    fn get_str(env: &mut JNIEnv<'_>, value: &JString<'_>, field: &str) -> Result<String, String> {
        if value.is_null() {
            return Err(format!("null JNI string argument: {field}"));
        }
        env.get_string(value)
            .map(|s| s.into())
            .map_err(|err| format!("failed to read JNI string '{field}': {err}"))
    }

    /// Executes a JNI handler and returns a UTF-8 JSON envelope string.
    ///
    /// Clears any pending Java exception (e.g., from `env.get_string`) before
    /// allocating the return `jstring`. Note: workspace `[profile.release]`
    /// intentionally keeps `panic = "abort"` for minimal APK footprint;
    /// `catch_unwind` guards debug/test builds while all untrusted inputs
    /// return `Result` errors without panicking.
    fn return_json(env: &mut JNIEnv<'_>, f: impl FnOnce(&mut JNIEnv<'_>) -> Result<String, String>) -> jstring {
        let json = match catch_unwind(AssertUnwindSafe(|| f(env))) {
            Ok(Ok(payload)) => payload,
            Ok(Err(msg)) => serde_json::json!({ "ok": false, "error": msg }).to_string(),
            Err(_) => serde_json::json!({ "ok": false, "error": "native JNI panic" }).to_string(),
        };
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        match env.new_string(json) {
            Ok(jstr) => jstr.into_raw(),
            Err(_) => std::ptr::null_mut(),
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeInit<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            Ok(api::init(&db_path))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeListUpcomingReminders<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        horizon_ms: jlong,
        tz: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let tz = get_str(env, &tz, "tz")?;
            Ok(api::list_upcoming_reminders(&db_path, horizon_ms, &tz))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeMarkReminderFired<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        fire_key: JString<'local>,
        task_id: JString<'local>,
        occ_key: JString<'local>,
        reminder_id: JString<'local>,
        fired_at_ms: jlong,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let fire_key = get_str(env, &fire_key, "fireKey")?;
            let task_id = get_str(env, &task_id, "taskId")?;
            let occ_key = get_str(env, &occ_key, "occKey")?;
            let reminder_id = get_str(env, &reminder_id, "reminderId")?;
            Ok(api::mark_reminder_fired(
                &db_path,
                &fire_key,
                &task_id,
                &occ_key,
                &reminder_id,
                fired_at_ms,
            ))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeSnoozeReminder<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        fire_key: JString<'local>,
        task_id: JString<'local>,
        occ_key: JString<'local>,
        reminder_id: JString<'local>,
        minutes: jlong,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let fire_key = get_str(env, &fire_key, "fireKey")?;
            let task_id = get_str(env, &task_id, "taskId")?;
            let occ_key = get_str(env, &occ_key, "occKey")?;
            let reminder_id = get_str(env, &reminder_id, "reminderId")?;
            Ok(api::snooze_reminder(
                &db_path,
                &fire_key,
                &task_id,
                &occ_key,
                &reminder_id,
                minutes,
            ))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeDismissReminder<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        fire_key: JString<'local>,
        task_id: JString<'local>,
        occ_key: JString<'local>,
        reminder_id: JString<'local>,
        dismissed_at_ms: jlong,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let fire_key = get_str(env, &fire_key, "fireKey")?;
            let task_id = get_str(env, &task_id, "taskId")?;
            let occ_key = get_str(env, &occ_key, "occKey")?;
            let reminder_id = get_str(env, &reminder_id, "reminderId")?;
            Ok(api::dismiss_reminder(
                &db_path,
                &fire_key,
                &task_id,
                &occ_key,
                &reminder_id,
                dismissed_at_ms,
            ))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeCompleteTaskOrOccurrence<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        task_id: JString<'local>,
        occ_key: JString<'local>,
        tz: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let task_id = get_str(env, &task_id, "taskId")?;
            let occ_key = get_str(env, &occ_key, "occKey")?;
            let tz = get_str(env, &tz, "tz")?;
            Ok(api::complete_task_or_occurrence(&db_path, &task_id, &occ_key, &tz))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeStartFocusFromReminder<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        fire_key: JString<'local>,
        task_id: JString<'local>,
        occ_key: JString<'local>,
        reminder_id: JString<'local>,
        title: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let fire_key = get_str(env, &fire_key, "fireKey")?;
            let task_id = get_str(env, &task_id, "taskId")?;
            let occ_key = get_str(env, &occ_key, "occKey")?;
            let reminder_id = get_str(env, &reminder_id, "reminderId")?;
            let title = get_str(env, &title, "title")?;
            Ok(api::start_focus_from_reminder(
                &db_path,
                &fire_key,
                &task_id,
                &occ_key,
                &reminder_id,
                &title,
            ))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeWidgetTodaySnapshot<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        date: JString<'local>,
        tz: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let date = get_str(env, &date, "date")?;
            let tz = get_str(env, &tz, "tz")?;
            Ok(api::widget_today_snapshot(&db_path, &date, &tz))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeWidgetCalendarSnapshot<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        date: JString<'local>,
        tz: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let date = get_str(env, &date, "date")?;
            let tz = get_str(env, &tz, "tz")?;
            Ok(api::widget_calendar_snapshot(&db_path, &date, &tz))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeWidgetHabitsSnapshot<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        date: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let date = get_str(env, &date, "date")?;
            Ok(api::widget_habits_snapshot(&db_path, &date))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeHabitCheckin<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        habit_id: JString<'local>,
        date: JString<'local>,
        delta: jint,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let habit_id = get_str(env, &habit_id, "habitId")?;
            let date = get_str(env, &date, "date")?;
            Ok(api::habit_checkin(&db_path, &habit_id, &date, delta))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeQuickAddTask<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        raw: JString<'local>,
        tz: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let raw = get_str(env, &raw, "raw")?;
            let tz = get_str(env, &tz, "tz")?;
            Ok(api::quick_add_task(&db_path, &raw, &tz))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeGetDeviceReminderPolicy<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            Ok(api::get_device_reminder_policy(&db_path))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeSetDeviceReminderPolicy<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        policy: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let policy = get_str(env, &policy, "policy")?;
            Ok(api::set_device_reminder_policy(&db_path, &policy))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeLanSyncOnce<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            Ok(api::lan_sync_once(&db_path))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeGetLanClientStatus<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            Ok(api::get_lan_client_status(&db_path))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeGetWishSummaryJson<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        today_date: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let today_date = get_str(env, &today_date, "todayDate")?;
            Ok(api::get_wish_summary_json(&db_path, &today_date))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeStartIcebreaker5m<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        task_id: JString<'local>,
        title: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let task_id = get_str(env, &task_id, "taskId")?;
            let title = get_str(env, &title, "title")?;
            Ok(api::start_icebreaker_5m(&db_path, &task_id, &title))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeDiagnoseTask<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        task_id: JString<'local>,
        action: JString<'local>,
        detail: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let task_id = get_str(env, &task_id, "taskId")?;
            let action = get_str(env, &action, "action")?;
            let detail = get_str(env, &detail, "detail")?;
            Ok(api::diagnose_task(&db_path, &task_id, &action, &detail))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeGetWipStatus<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        today_date: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let today_date = get_str(env, &today_date, "todayDate")?;
            Ok(api::get_wip_status(&db_path, &today_date))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeGetDeviceReminderSettingsJson<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            Ok(api::get_device_reminder_settings_json(&db_path))
        })
    }

    #[no_mangle]
    pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_nativeListCalendarSyncEventsJson<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        db_path: JString<'local>,
        horizon_days: jlong,
        tz: JString<'local>,
    ) -> jstring {
        return_json(&mut env, |env| {
            let db_path = get_str(env, &db_path, "dbPath")?;
            let tz = get_str(env, &tz, "tz")?;
            Ok(api::list_calendar_sync_events_json(&db_path, horizon_days, &tz))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use chrono::{Duration, Utc};
    use chrono_tz::Asia::Shanghai;
    use dida_core::{
        CreateHabitInput, CreateTaskInput, DidaDb, FocusMode, FocusRepo, HabitFrequency,
        HabitRepo, HabitSection, LanSyncClient, LanSyncServer, LanSyncServerConfig, Priority,
        RecurrenceRule, ReminderMode, TaskFilter, TaskReminderInput, TaskRepo,
    };
    use serde_json::Value;

    use crate::api;

    struct TempDb {
        dir: PathBuf,
        path: String,
    }

    impl TempDb {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("dida-ffi-test-{}", uuid::Uuid::now_v7()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("dida.db").to_string_lossy().into_owned();
            Self { dir, path }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn parse_ok(raw: &str) -> Value {
        let v: Value = serde_json::from_str(raw).expect("response must be valid JSON");
        assert_eq!(v["ok"], true, "expected ok=true, got: {raw}");
        v["data"].clone()
    }

    fn parse_err(raw: &str) -> String {
        let v: Value = serde_json::from_str(raw).expect("response must be valid JSON");
        assert_eq!(v["ok"], false, "expected ok=false, got: {raw}");
        v["error"].as_str().expect("error must be string").to_string()
    }

    fn sync_op_count(db: &DidaDb) -> i64 {
        db.conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn ffi_init_and_reminder_policy_roundtrip_without_sync_ops() {
        let tmp = TempDb::new();

        let init_data = parse_ok(&api::init(&tmp.path));
        let device_id = init_data["device_id"].as_str().unwrap();
        let fingerprint = init_data["vault_fingerprint"].as_str().unwrap();
        assert!(!device_id.is_empty());
        assert!(uuid::Uuid::parse_str(device_id).is_ok());
        assert!(!fingerprint.is_empty());

        let db = DidaDb::open(std::path::Path::new(&tmp.path)).unwrap();
        assert_eq!(db.device_id(), device_id);
        let ops_before = sync_op_count(&db);
        assert_eq!(ops_before, 0);

        let initial_policy = parse_ok(&api::get_device_reminder_policy(&tmp.path));
        assert_eq!(initial_policy["policy"], "all");

        let soft_policy = parse_ok(&api::set_device_reminder_policy(&tmp.path, "soft_only"));
        assert_eq!(soft_policy["policy"], "soft_only");
        assert_eq!(
            parse_ok(&api::get_device_reminder_policy(&tmp.path))["policy"],
            "soft_only"
        );

        let silent_policy = parse_ok(&api::set_device_reminder_policy(&tmp.path, "silent"));
        assert_eq!(silent_policy["policy"], "silent");
        assert_eq!(
            parse_ok(&api::get_device_reminder_policy(&tmp.path))["policy"],
            "silent"
        );

        let err_msg = parse_err(&api::set_device_reminder_policy(&tmp.path, "invalid_mode"));
        assert!(!err_msg.is_empty());

        // Device-local policy must never emit sync_ops.
        assert_eq!(sync_op_count(&db), ops_before);
    }

    #[test]
    fn ffi_snooze_escalates_upcoming_reminder_to_strong_and_respects_soft_only_and_silent_policies() {
        let tmp = TempDb::new();
        parse_ok(&api::init(&tmp.path));
        let db = DidaDb::open(std::path::Path::new(&tmp.path)).unwrap();

        let tz = "Asia/Shanghai";
        let now_ms = Utc::now().timestamp_millis();
        let start_ms = now_ms + 30 * 60_000;
        let start_local = chrono::DateTime::from_timestamp_millis(start_ms)
            .unwrap()
            .with_timezone(&Shanghai);
        let start_date = start_local.format("%Y-%m-%d").to_string();

        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "吃药提醒".into(),
                is_all_day: false,
                start_date: Some(start_date.clone()),
                start_at: Some(start_ms),
                end_at: Some(start_ms + 15 * 60_000),
                timezone: Some(tz.into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        let ops_before = sync_op_count(&db);
        let reminder_id = task.reminders[0].id.clone();
        let fire_key = format!("{}::{}::{}", task.id, start_date, reminder_id);

        // Before snooze: soft reminder under "all" policy.
        let upcoming_before =
            parse_ok(&api::list_upcoming_reminders(&tmp.path, 3 * 3_600_000, tz));
        assert_eq!(upcoming_before["policy"], "all");
        let list_before = upcoming_before["reminders"].as_array().unwrap();
        assert_eq!(list_before.len(), 1);
        assert_eq!(list_before[0]["mode"], "soft");
        assert_eq!(list_before[0]["escalated_strong"], false);
        assert_eq!(list_before[0]["snooze_count"], 0);

        // Invalid snooze minutes rejected.
        assert!(!parse_err(&api::snooze_reminder(
            &tmp.path,
            &fire_key,
            &task.id,
            &start_date,
            &reminder_id,
            0
        ))
        .is_empty());

        // Mark fired and snooze 10 minutes -> escalates to strong.
        parse_ok(&api::mark_reminder_fired(
            &tmp.path,
            &fire_key,
            &task.id,
            &start_date,
            &reminder_id,
            now_ms,
        ));
        let snoozed = parse_ok(&api::snooze_reminder(
            &tmp.path,
            &fire_key,
            &task.id,
            &start_date,
            &reminder_id,
            10,
        ));
        assert_eq!(snoozed["next_escalated_strong"], true);
        assert!(snoozed["snooze_until_ms"].as_i64().unwrap() > now_ms);

        // Under "all": escalated_strong = true, mode = "strong".
        let upcoming_all = parse_ok(&api::list_upcoming_reminders(&tmp.path, 3 * 3_600_000, tz));
        assert_eq!(upcoming_all["policy"], "all");
        let rem_all = &upcoming_all["reminders"].as_array().unwrap()[0];
        assert_eq!(rem_all["mode"], "strong");
        assert_eq!(rem_all["escalated_strong"], true);
        assert_eq!(rem_all["snooze_count"], 1);

        // Under "soft_only": downgraded to soft, escalated_strong = false.
        parse_ok(&api::set_device_reminder_policy(&tmp.path, "soft_only"));
        let upcoming_soft = parse_ok(&api::list_upcoming_reminders(&tmp.path, 3 * 3_600_000, tz));
        assert_eq!(upcoming_soft["policy"], "soft_only");
        let rem_soft = &upcoming_soft["reminders"].as_array().unwrap()[0];
        assert_eq!(rem_soft["mode"], "soft");
        assert_eq!(rem_soft["escalated_strong"], false);

        // Under "silent": empty reminders array.
        parse_ok(&api::set_device_reminder_policy(&tmp.path, "silent"));
        let upcoming_silent =
            parse_ok(&api::list_upcoming_reminders(&tmp.path, 3 * 3_600_000, tz));
        assert_eq!(upcoming_silent["policy"], "silent");
        assert!(upcoming_silent["reminders"].as_array().unwrap().is_empty());

        // Restore "all" and dismiss -> no longer returned.
        parse_ok(&api::set_device_reminder_policy(&tmp.path, "all"));
        parse_ok(&api::dismiss_reminder(
            &tmp.path,
            &fire_key,
            &task.id,
            &start_date,
            &reminder_id,
            now_ms + 1_000,
        ));
        let upcoming_dismissed =
            parse_ok(&api::list_upcoming_reminders(&tmp.path, 3 * 3_600_000, tz));
        assert!(upcoming_dismissed["reminders"].as_array().unwrap().is_empty());

        // None of mark_fired / snooze / dismiss / policy ops emit sync_ops.
        assert_eq!(sync_op_count(&db), ops_before);
    }

    #[test]
    fn ffi_start_focus_from_reminder_closes_prior_session_and_dismisses_atomically() {
        let tmp = TempDb::new();
        parse_ok(&api::init(&tmp.path));
        let db = DidaDb::open(std::path::Path::new(&tmp.path)).unwrap();
        let tz = "Asia/Shanghai";

        let now_ms = Utc::now().timestamp_millis();
        let start_ms = now_ms + 20 * 60_000;
        let start_date = chrono::DateTime::from_timestamp_millis(start_ms)
            .unwrap()
            .with_timezone(&Shanghai)
            .format("%Y-%m-%d")
            .to_string();

        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "写方案".into(),
                start_date: Some(start_date.clone()),
                start_at: Some(start_ms),
                end_at: Some(start_ms + 30 * 60_000),
                timezone: Some(tz.into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: None,
                    mode: ReminderMode::Strong,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        let reminder_id = task.reminders[0].id.clone();
        let fire_key = format!("{}::{}::{}", task.id, start_date, reminder_id);

        // Create a prior open focus session started 120s ago so it persists upon finish.
        let prior = FocusRepo::start(
            &db,
            None,
            "旧专注任务",
            FocusMode::Countup,
            now_ms - 120_000,
        )
        .unwrap();

        let data = parse_ok(&api::start_focus_from_reminder(
            &tmp.path,
            &fire_key,
            &task.id,
            &start_date,
            &reminder_id,
            "写方案",
        ));
        let new_session_id = data["session"]["id"].as_str().unwrap();
        assert_eq!(data["session"]["task_id"], task.id);
        assert_eq!(data["session"]["title"], "写方案");
        assert_eq!(data["session"]["mode"], "countdown");
        assert!(data["session"]["ended_at"].is_null());

        // Prior session is finished (not open).
        let (prior_ended, prior_deleted): (Option<i64>, Option<i64>) = db
            .conn()
            .query_row(
                "SELECT ended_at, deleted_at FROM focus_sessions WHERE id = ?1",
                [&prior.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(prior_ended.is_some());
        assert!(prior_deleted.is_none());

        // Only the new session remains open.
        let open_ids: Vec<String> = {
            let conn = db.conn();
            let mut stmt = conn
                .prepare("SELECT id FROM focus_sessions WHERE ended_at IS NULL AND deleted_at IS NULL")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(open_ids, vec![new_session_id.to_string()]);

        // Reminder is dismissed.
        let dismissed_at: Option<i64> = db
            .conn()
            .query_row(
                "SELECT dismissed_at FROM reminder_fires WHERE fire_key = ?1",
                [&fire_key],
                |r| r.get(0),
            )
            .unwrap();
        assert!(dismissed_at.is_some());

        let upcoming = parse_ok(&api::list_upcoming_reminders(&tmp.path, 3 * 3_600_000, tz));
        assert!(upcoming["reminders"].as_array().unwrap().is_empty());
    }

    #[test]
    fn ffi_widget_snapshots_habit_checkin_and_quick_add_work_end_to_end() {
        let tmp = TempDb::new();
        parse_ok(&api::init(&tmp.path));
        let db = DidaDb::open(std::path::Path::new(&tmp.path)).unwrap();
        let tz = "Asia/Shanghai";

        let today = Utc::now().with_timezone(&Shanghai).date_naive();
        let today_str = today.format("%Y-%m-%d").to_string();
        let yesterday_str = (today - Duration::days(1)).format("%Y-%m-%d").to_string();

        // Seed overdue task, today high-priority task, and recurring daily task.
        let overdue = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "逾期任务".into(),
                is_all_day: true,
                start_date: Some(yesterday_str.clone()),
                priority: Priority::Low,
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        let _quick_task = parse_ok(&api::quick_add_task(
            &tmp.path,
            "今天 15:00 评审需求 !高 #工作",
            tz,
        ));
        assert_eq!(_quick_task["title"], "评审需求");
        assert_eq!(_quick_task["priority"], "high");

        let recurring = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "每日打卡".into(),
                is_all_day: true,
                start_date: Some(yesterday_str.clone()),
                priority: Priority::Medium,
                timezone: Some(tz.into()),
                recurrence_rule_json: Some(RecurrenceRule::Daily { interval: 1 }.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();

        let done_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "已完成任务".into(),
                is_all_day: true,
                start_date: Some(today_str.clone()),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        parse_ok(&api::complete_task_or_occurrence(
            &tmp.path,
            &done_task.id,
            "",
            tz,
        ));

        // Today snapshot checks counts, sorting (overdue first), and recurring occurrence_key.
        let today_snap = parse_ok(&api::widget_today_snapshot(&tmp.path, &today_str, tz));
        assert_eq!(today_snap["date"], today_str);
        assert_eq!(today_snap["overdue_count"], 1);
        assert_eq!(today_snap["today_count"], 2);
        assert_eq!(today_snap["done_today_count"], 1);
        let items = today_snap["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["id"], overdue.id);
        assert_eq!(items[0]["is_overdue"], true);
        assert_eq!(items[1]["title"], "评审需求");
        assert_eq!(items[1]["priority"], 3);
        assert_eq!(items[1]["time_label"], "15:00");
        assert_eq!(items[2]["id"], recurring.id);
        assert_eq!(items[2]["is_recurring"], true);
        assert_eq!(items[2]["occurrence_key"], today_str);

        // Complete recurring occurrence -> drops from today snapshot and increments done_today_count.
        parse_ok(&api::complete_task_or_occurrence(
            &tmp.path,
            &recurring.id,
            &today_str,
            tz,
        ));
        let today_after = parse_ok(&api::widget_today_snapshot(&tmp.path, &today_str, tz));
        assert_eq!(today_after["today_count"], 1);
        assert_eq!(today_after["done_today_count"], 2);

        // Multi-day all-day task starting before `today_str` must appear across every overlapping day.
        let end_plus_2 = (today + Duration::days(2)).format("%Y-%m-%d").to_string();
        TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "跨天出差".into(),
                is_all_day: true,
                start_date: Some(yesterday_str.clone()),
                end_date: Some(end_plus_2),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        // Calendar snapshot covers 7 days with Chinese month label.
        let cal_snap = parse_ok(&api::widget_calendar_snapshot(&tmp.path, &today_str, tz));
        assert_eq!(cal_snap["date"], today_str);
        let month_label = cal_snap["month_label"].as_str().unwrap();
        assert!(month_label.contains('年') && month_label.contains('月'));
        let days = cal_snap["days"].as_array().unwrap();
        assert_eq!(days.len(), 7);
        assert_eq!(days[0]["date"], today_str);
        assert!(days[0]["count"].as_u64().unwrap() >= 2);
        assert!(days[0]["titles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "评审需求"));
        for idx in 0..=2 {
            assert!(
                days[idx]["titles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == "跨天出差"),
                "expected multi-day task on day index {idx}: {:?}",
                days[idx]
            );
        }
        assert!(
            !days[3]["titles"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "跨天出差"),
            "did not expect multi-day task on day index 3: {:?}",
            days[3]
        );

        // Habits snapshot & checkin.
        let habit = HabitRepo::create(
            &db,
            CreateHabitInput {
                name: "喝水".into(),
                section: HabitSection::Morning,
                frequency: HabitFrequency::Daily,
                target_count: 2,
                ..Default::default()
            },
        )
        .unwrap();
        let habits_before = parse_ok(&api::widget_habits_snapshot(&tmp.path, &today_str));
        assert_eq!(habits_before["total_count"], 1);
        assert_eq!(habits_before["completed_count"], 0);

        parse_ok(&api::habit_checkin(&tmp.path, &habit.id, &today_str, 1));
        let checked_done = parse_ok(&api::habit_checkin(&tmp.path, &habit.id, &today_str, 1));
        assert_eq!(checked_done["today_count"], 2);
        assert_eq!(checked_done["completed"], true);

        let habits_after = parse_ok(&api::widget_habits_snapshot(&tmp.path, &today_str));
        assert_eq!(habits_after["completed_count"], 1);
        let h_item = &habits_after["items"].as_array().unwrap()[0];
        assert_eq!(h_item["id"], habit.id);
        assert_eq!(h_item["name"], "喝水");
        assert_eq!(h_item["section"], "morning");
        assert_eq!(h_item["today_count"], 2);
        assert_eq!(h_item["target_count"], 2);
        assert_eq!(h_item["completed"], true);
        assert_eq!(h_item["current_streak"], 1);
    }

    #[test]
    fn ffi_lan_client_status_redacts_token_and_lan_sync_once_converges_with_host() {
        let tmp = TempDb::new();
        parse_ok(&api::init(&tmp.path));

        // Unpaired status & sync_once.
        let unpaired_status = parse_ok(&api::get_lan_client_status(&tmp.path));
        assert_eq!(unpaired_status["paired"], false);
        assert!(unpaired_status["host_device_id"].is_null());
        assert!(unpaired_status["host_addr"].is_null());

        let unpaired_sync = parse_ok(&api::lan_sync_once(&tmp.path));
        assert_eq!(unpaired_sync["paired"], false);
        assert_eq!(unpaired_sync["applied_ops"], 0);

        // Start loopback LAN host.
        let host_db = Arc::new(DidaDb::open_in_memory().unwrap());
        let applied_hits = Arc::new(AtomicUsize::new(0));
        let hits_cb = Arc::clone(&applied_hits);
        let server = LanSyncServer::start(
            Arc::clone(&host_db),
            LanSyncServerConfig {
                bind_addr: "127.0.0.1:0".into(),
                host_name: "FFI Host".into(),
                enable_mdns: false,
            },
            Arc::new(move || {
                hits_cb.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();
        let host_addr = format!("127.0.0.1:{}", server.port());
        let pairing = server.start_pairing().unwrap();

        let client_db = DidaDb::open(std::path::Path::new(&tmp.path)).unwrap();
        let paired = LanSyncClient::pair_with_host(
            &client_db,
            &host_addr,
            &pairing.code_6,
            None,
            "Android Phone",
            "android",
        )
        .unwrap();
        let secret_token = paired.device_token;

        // Status reports paired info and NEVER leaks device_token.
        let status_raw = api::get_lan_client_status(&tmp.path);
        assert!(
            !status_raw.contains(&secret_token),
            "device_token leaked in status JSON: {status_raw}"
        );
        assert!(!status_raw.contains("device_token"));
        let status = parse_ok(&status_raw);
        assert_eq!(status["paired"], true);
        assert_eq!(status["host_device_id"], host_db.device_id());
        assert_eq!(status["host_addr"], host_addr);

        // Host creates a task; FFI lan_sync_once pulls it into client DB.
        let remote_task =
            TaskRepo::create(&host_db, CreateTaskInput::title("来自桌面端")).unwrap();
        let sync_res = parse_ok(&api::lan_sync_once(&tmp.path));
        assert_eq!(sync_res["paired"], true);
        assert!(sync_res["pulled_ops"].as_u64().unwrap() >= 1);
        assert!(sync_res["applied_ops"].as_u64().unwrap() >= 1);
        assert!(sync_res["latest_host_seq"].as_i64().unwrap() >= 1);

        let local_tasks = TaskRepo::list(&client_db, TaskFilter::all()).unwrap();
        assert!(local_tasks
            .iter()
            .any(|t| t.id == remote_task.id && t.title == "来自桌面端"));
    }

    static LISTENER_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn ffi_open_shared_db_returns_same_arc_and_mutation_listener_fires() {
        let _listener_guard = LISTENER_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = TempDb::new();
        let path_direct = std::path::Path::new(&tmp.path);
        let path_alias = tmp.dir.join(".").join("dida.db");

        let shared_a = api::open_shared_db(path_direct).unwrap();
        let shared_b = api::open_shared_db(&path_alias).unwrap();
        assert!(
            Arc::ptr_eq(&shared_a, &shared_b),
            "normalized alias paths must share the exact same Arc<DidaDb>"
        );

        let hits = Arc::new(AtomicUsize::new(0));
        let hits_cb = Arc::clone(&hits);
        api::register_mutation_listener(Arc::new(move || {
            hits_cb.fetch_add(1, Ordering::SeqCst);
        }));

        // Subsequent FFI API call uses the exact same DB handle and fires mutation listener.
        let before_quick_add = hits.load(Ordering::SeqCst);
        let created = parse_ok(&api::quick_add_task(
            path_alias.to_str().unwrap(),
            "测试共享句柄",
            "Asia/Shanghai",
        ));
        let created_id = created["id"].as_str().unwrap().to_string();
        assert!(
            hits.load(Ordering::SeqCst) > before_quick_add,
            "quick_add_task must invoke registered mutation listener"
        );

        // Verify shared_a immediately sees the task created via FFI and stays pointer-identical.
        let fetched = TaskRepo::get(&shared_a, &created_id).unwrap();
        assert_eq!(fetched.title, "测试共享句柄");
        let shared_c = api::open_shared_db(path_direct).unwrap();
        assert!(Arc::ptr_eq(&shared_a, &shared_c));

        let before_complete = hits.load(Ordering::SeqCst);
        parse_ok(&api::complete_task_or_occurrence(
            &tmp.path,
            &created_id,
            "",
            "Asia/Shanghai",
        ));
        assert!(
            hits.load(Ordering::SeqCst) > before_complete,
            "complete_task_or_occurrence must invoke registered mutation listener"
        );

        let before_policy = hits.load(Ordering::SeqCst);
        parse_ok(&api::set_device_reminder_policy(&tmp.path, "soft_only"));
        assert!(
            hits.load(Ordering::SeqCst) > before_policy,
            "set_device_reminder_policy must invoke registered mutation listener"
        );
    }

    #[test]
    fn ffi_widget_today_snapshot_does_not_flag_active_multi_day_all_day_task_as_overdue() {
        let tmp = TempDb::new();
        let db = api::open_shared_db(std::path::Path::new(&tmp.path)).unwrap();
        let tz = "Asia/Shanghai";

        let today = Utc::now().with_timezone(&Shanghai).date_naive();
        let today_str = today.format("%Y-%m-%d").to_string();
        let yesterday_str = (today - Duration::days(1)).format("%Y-%m-%d").to_string();
        let tomorrow_str = (today + Duration::days(1)).format("%Y-%m-%d").to_string();

        let active_multi = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "跨天研发冲刺".into(),
                is_all_day: true,
                start_date: Some(yesterday_str),
                end_date: Some(tomorrow_str),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        let snap = parse_ok(&api::widget_today_snapshot(&tmp.path, &today_str, tz));
        assert_eq!(snap["overdue_count"], 0);
        assert_eq!(snap["today_count"], 1);
        let items = snap["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], active_multi.id);
        assert_eq!(items[0]["is_overdue"], false);
    }

    #[test]
    fn ffi_m5_wish_summary_icebreaker_diagnose_and_wip_status_work_end_to_end() {
        use dida_core::{CreateWishInput, EconomyRepo, ResistanceLevel, WishTier};

        let _listener_guard = LISTENER_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = TempDb::new();
        let db = api::open_shared_db(std::path::Path::new(&tmp.path)).unwrap();
        let today = "2026-12-30";

        let hits = Arc::new(AtomicUsize::new(0));
        let hits_cb = Arc::clone(&hits);
        api::register_mutation_listener(Arc::new(move || {
            hits_cb.fetch_add(1, Ordering::SeqCst);
        }));

        // Lock a T3 dream wish
        let t3 = EconomyRepo::create_wish(
            &db,
            CreateWishInput {
                tier: WishTier::T3,
                title: "人体工学椅".into(),
                cost: 100,
                action_url: None,
            },
        )
        .unwrap();
        EconomyRepo::lock_t3_wish(&db, &t3.id).unwrap();

        // Create 4 L3 tasks and break ice on all 4 -> WIP=4 (overloaded) with loot bag hold
        let mut ids = Vec::new();
        for idx in 1..=4 {
            let t = TaskRepo::create(
                &db,
                CreateTaskInput {
                    title: format!("攻坚任务 {idx}"),
                    resistance_level: ResistanceLevel::L3,
                    ..Default::default()
                },
            )
            .unwrap();
            EconomyRepo::claim_icebreaker_reward(&db, &t.id, today).unwrap();
            ids.push(t.id);
        }

        // 1. nativeGetWishSummaryJson
        let summary = parse_ok(&api::get_wish_summary_json(&tmp.path, today));
        assert!(summary["spend_balance"].as_i64().unwrap() > 0);
        assert!(summary["dream_balance"].as_i64().unwrap() > 0);
        assert!(summary["t3_progress_pct"].as_u64().unwrap() > 0);
        assert_eq!(summary["wip_open_count"], 4);
        assert_eq!(summary["wip_overloaded"], true);
        assert_eq!(summary["locked_t3_wish"]["title"], "人体工学椅");

        // 2. nativeGetWipStatus
        let wip_before = parse_ok(&api::get_wip_status(&tmp.path, today));
        assert_eq!(wip_before["wip_open_count"], 4);
        assert_eq!(wip_before["wip_overloaded"], true);
        assert!(wip_before["pending_hold_balance"].as_i64().unwrap() > 0);

        // 3. nativeStartIcebreaker5m starts a 5-min countdown session and notifies listener
        let before_ice = hits.load(Ordering::SeqCst);
        let ice = parse_ok(&api::start_icebreaker_5m(&tmp.path, &ids[0], "攻坚任务 1"));
        assert!(hits.load(Ordering::SeqCst) > before_ice);
        assert_eq!(ice["target_minutes"], 5);
        assert_eq!(ice["session"]["task_id"], ids[0]);
        assert_eq!(ice["session"]["mode"], "countdown");
        assert!(ice["session"]["ended_at"].is_null());

        // 4. nativeDiagnoseTask supports swap_2min alias and send_to_cold (releases loot bag!)
        let before_diag = hits.load(Ordering::SeqCst);
        let diag1 = parse_ok(&api::diagnose_task(
            &tmp.path,
            &ids[0],
            "swap_2min",
            "先写下 3 个标题",
        ));
        assert!(hits.load(Ordering::SeqCst) > before_diag);
        assert_eq!(diag1["task"]["micro_step_0"], "先写下 3 个标题");
        assert_eq!(diag1["task"]["resistance_level"], "l2");

        let diag2 = parse_ok(&api::diagnose_task(&tmp.path, &ids[3], "send_to_cold", ""));
        assert!(diag2["task"]["waiting_reason"]
            .as_str()
            .unwrap()
            .starts_with("冷宫"));

        let wip_after = parse_ok(&api::get_wip_status(&tmp.path, today));
        assert_eq!(wip_after["wip_open_count"], 3);
        assert_eq!(wip_after["wip_overloaded"], false);
        assert_eq!(wip_after["pending_hold_balance"], 0);
    }

    #[test]
    fn ffi_device_reminder_settings_and_upcoming_metadata_roundtrip() {
        use chrono::TimeZone;
        use dida_core::{
            AppPreferences, DeviceReminderPolicy, DeviceReminderSettings, ReminderSoundPreset,
            SettingsRepo,
        };

        let tmp = TempDb::new();
        parse_ok(&api::init(&tmp.path));
        let db = DidaDb::open(std::path::Path::new(&tmp.path)).unwrap();
        let tz = "Asia/Shanghai";

        let prefs = AppPreferences {
            reminder_title_template: "待办提醒 · {{任务名}}".into(),
            reminder_body_template: "{{自定义语}}".into(),
            reminder_snooze_presets: vec![5, 15, 45],
            reminder_auto_escalate_on_snooze: false,
            default_focus_minutes: 40,
            default_icebreaker_minutes: 3,
            ..AppPreferences::default()
        };
        SettingsRepo::save_preferences(&db, &prefs).unwrap();

        let ops_before = sync_op_count(&db);
        let settings = DeviceReminderSettings {
            policy: DeviceReminderPolicy::All,
            android_local_alarm_enabled: true,
            android_calendar_sync_enabled: true,
            android_calendar_id: Some(7),
            android_calendar_reminder_minutes: 15,
            android_calendar_sync_all_day: false,
            android_calendar_sync_horizon_days: 45,
            strong_sound_preset: ReminderSoundPreset::Custom,
            custom_sound_file: Some("alarm.mp3".into()),
            sound_volume: 0.65,
            ..DeviceReminderSettings::default()
        };
        SettingsRepo::save_device_reminder_settings(&db, &settings).unwrap();
        assert_eq!(sync_op_count(&db), ops_before);

        let loaded = parse_ok(&api::get_device_reminder_settings_json(&tmp.path));
        assert_eq!(loaded["policy"], "all");
        assert_eq!(loaded["android_local_alarm_enabled"], true);
        assert_eq!(loaded["android_calendar_sync_enabled"], true);
        assert_eq!(loaded["android_calendar_id"], 7);
        assert_eq!(loaded["android_calendar_reminder_minutes"], 15);
        assert_eq!(loaded["android_calendar_sync_all_day"], false);
        assert_eq!(loaded["android_calendar_sync_horizon_days"], 45);
        assert_eq!(loaded["strong_sound_preset"], "custom");
        assert_eq!(loaded["custom_sound_file"], "alarm.mp3");
        assert!((loaded["sound_volume"].as_f64().unwrap() - 0.65).abs() < 1e-6);

        let now_ms = Utc::now().timestamp_millis();
        let start_ms = now_ms + 30 * 60_000;
        let start_date = Shanghai
            .timestamp_millis_opt(start_ms)
            .single()
            .unwrap()
            .format("%Y-%m-%d")
            .to_string();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "提交周报".into(),
                start_date: Some(start_date.clone()),
                start_at: Some(start_ms),
                end_at: Some(start_ms + 30 * 60_000),
                timezone: Some(tz.into()),
                reminder_message: Some("先列出本周 3 条成果".into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: None,
                    mode: ReminderMode::Strong,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        let upcoming = parse_ok(&api::list_upcoming_reminders(&tmp.path, 3 * 3_600_000, tz));
        assert_eq!(upcoming["policy"], "all");
        assert_eq!(upcoming["android_local_alarm_enabled"], true);
        assert_eq!(upcoming["snooze_presets"], serde_json::json!([5, 15, 45]));
        assert_eq!(upcoming["auto_escalate_on_snooze"], false);
        assert_eq!(upcoming["default_focus_minutes"], 40);
        assert_eq!(upcoming["default_icebreaker_minutes"], 3);
        assert_eq!(upcoming["strong_sound_preset"], "custom");
        assert_eq!(upcoming["custom_sound_file"], "alarm.mp3");
        assert!((upcoming["sound_volume"].as_f64().unwrap() - 0.65).abs() < 1e-6);
        let rem = &upcoming["reminders"].as_array().unwrap()[0];
        assert_eq!(rem["rendered_title"], "待办提醒 · 提交周报");
        assert_eq!(rem["rendered_body"], "先列出本周 3 条成果");

        // Dynamic focus / icebreaker durations read from AppPreferences.
        let fire_key = format!("{}::{}::{}", task.id, start_date, task.reminders[0].id);
        let focus = parse_ok(&api::start_focus_from_reminder(
            &tmp.path,
            &fire_key,
            &task.id,
            &start_date,
            &task.reminders[0].id,
            "提交周报",
        ));
        assert_eq!(focus["target_minutes"], 40);

        let ice = parse_ok(&api::start_icebreaker_5m(&tmp.path, &task.id, "提交周报"));
        assert_eq!(ice["target_minutes"], 3);

        // Silent policy still returns top-level metadata with empty reminders.
        parse_ok(&api::set_device_reminder_policy(&tmp.path, "silent"));
        let silent = parse_ok(&api::list_upcoming_reminders(&tmp.path, 3 * 3_600_000, tz));
        assert_eq!(silent["policy"], "silent");
        assert!(silent["reminders"].as_array().unwrap().is_empty());
        assert_eq!(silent["default_focus_minutes"], 40);
        assert_eq!(silent["default_icebreaker_minutes"], 3);
        assert_eq!(silent["strong_sound_preset"], "custom");
    }

    #[test]
    fn ffi_list_calendar_sync_events_projects_dated_tasks_with_reminder_offsets_and_respects_all_day_flag()
    {
        use chrono::{Datelike, TimeZone};
        use dida_core::{DeviceReminderSettings, SettingsRepo};

        let tmp = TempDb::new();
        parse_ok(&api::init(&tmp.path));
        let db = DidaDb::open(std::path::Path::new(&tmp.path)).unwrap();
        let tz = "Asia/Shanghai";

        let settings = DeviceReminderSettings {
            android_local_alarm_enabled: false,
            android_calendar_sync_enabled: true,
            android_calendar_id: Some(42),
            android_calendar_reminder_minutes: 12,
            android_calendar_sync_all_day: true,
            android_calendar_sync_horizon_days: 14,
            ..DeviceReminderSettings::default()
        };
        SettingsRepo::save_device_reminder_settings(&db, &settings).unwrap();

        let upcoming = parse_ok(&api::list_upcoming_reminders(&tmp.path, 3_600_000, tz));
        assert_eq!(upcoming["android_local_alarm_enabled"], false);

        let today = Utc::now().with_timezone(&Shanghai).date_naive();
        let tomorrow = today + Duration::days(1);
        let today_str = today.format("%Y-%m-%d").to_string();
        let tomorrow_str = tomorrow.format("%Y-%m-%d").to_string();
        let timed_start = Shanghai
            .with_ymd_and_hms(tomorrow.year(), tomorrow.month(), tomorrow.day(), 10, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();

        // 1. Timed task with offset reminders (-30, -10, dup -10) and description pieces.
        let t_offsets = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "项目评审".into(),
                start_date: Some(tomorrow_str.clone()),
                start_at: Some(timed_start),
                end_at: None, // should fallback to +30 min
                timezone: Some(tz.into()),
                reminder_message: Some("带好演示文档".into()),
                micro_step_0: Some("打开 PPT".into()),
                notes_md: "详细议程备注".into(),
                reminders: vec![
                    TaskReminderInput {
                        offset_minutes: Some(-30),
                        fixed_time: None,
                        mode: ReminderMode::Soft,
                    },
                    TaskReminderInput {
                        offset_minutes: Some(-10),
                        fixed_time: None,
                        mode: ReminderMode::Strong,
                    },
                    TaskReminderInput {
                        offset_minutes: Some(-10),
                        fixed_time: None,
                        mode: ReminderMode::Soft,
                    },
                ],
                ..Default::default()
            },
        )
        .unwrap();

        // 2. Timed task with no reminders -> default [12].
        let t_default_rem = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "无提醒会议".into(),
                start_date: Some(tomorrow_str.clone()),
                start_at: Some(timed_start + 2 * 3_600_000),
                end_at: Some(timed_start + 3 * 3_600_000),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        // 3. Timed task with fixed-time reminder 09:30 before 10:00 -> [30].
        let t_fixed = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "固定时刻任务".into(),
                start_date: Some(tomorrow_str.clone()),
                start_at: Some(timed_start),
                end_at: Some(timed_start + 45 * 60_000),
                timezone: Some(tz.into()),
                reminders: vec![TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some("09:30".into()),
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();

        // 4. All-day task -> UTC midnight bounds.
        let t_all_day = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "交房租".into(),
                is_all_day: true,
                start_date: Some(tomorrow_str.clone()),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        // 5. Completed, deleted, and undated tasks -> excluded.
        let t_done = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "已完成任务".into(),
                is_all_day: true,
                start_date: Some(today_str.clone()),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::complete(&db, &t_done.id).unwrap();

        let t_deleted = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "已删除任务".into(),
                is_all_day: true,
                start_date: Some(today_str.clone()),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::soft_delete(&db, &t_deleted.id).unwrap();

        TaskRepo::create(&db, CreateTaskInput::title("无日期任务")).unwrap();

        // Call with horizon_days <= 0 to use settings.android_calendar_sync_horizon_days (14).
        let payload = parse_ok(&api::list_calendar_sync_events_json(&tmp.path, 0, tz));
        assert_eq!(payload["enabled"], true);
        assert_eq!(payload["calendar_id"], 42);
        assert_eq!(payload["sync_all_day"], true);
        assert_eq!(payload["horizon_days"], 14);

        let events = payload["events"].as_array().unwrap();
        assert_eq!(events.len(), 4);
        assert!(!events
            .iter()
            .any(|e| e["task_id"] == t_done.id || e["task_id"] == t_deleted.id));

        let ev_offsets = events.iter().find(|e| e["task_id"] == t_offsets.id).unwrap();
        assert_eq!(ev_offsets["occ_key"], format!("{}::{}", t_offsets.id, tomorrow_str));
        assert_eq!(ev_offsets["start_ms"], timed_start);
        assert_eq!(ev_offsets["end_ms"], timed_start + 30 * 60_000);
        assert_eq!(ev_offsets["is_all_day"], false);
        assert_eq!(ev_offsets["reminder_offsets_minutes"], serde_json::json!([10, 30]));
        let desc = ev_offsets["description"].as_str().unwrap();
        assert!(desc.contains("带好演示文档"));
        assert!(desc.contains("打开 PPT"));
        assert!(desc.contains("详细议程备注"));

        let ev_default = events
            .iter()
            .find(|e| e["task_id"] == t_default_rem.id)
            .unwrap();
        assert_eq!(ev_default["reminder_offsets_minutes"], serde_json::json!([12]));

        let ev_fixed = events.iter().find(|e| e["task_id"] == t_fixed.id).unwrap();
        assert_eq!(ev_fixed["reminder_offsets_minutes"], serde_json::json!([30]));

        let ev_all_day = events.iter().find(|e| e["task_id"] == t_all_day.id).unwrap();
        let expected_utc_start = tomorrow.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis();
        let expected_utc_end = (tomorrow + Duration::days(1))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis();
        assert_eq!(ev_all_day["is_all_day"], true);
        assert_eq!(ev_all_day["timezone"], "UTC");
        assert_eq!(ev_all_day["start_ms"], expected_utc_start);
        assert_eq!(ev_all_day["end_ms"], expected_utc_end);
        assert_eq!(ev_all_day["reminder_offsets_minutes"], serde_json::json!([12]));

        // Toggle android_calendar_sync_all_day = false and pass horizon_days = 5 (clamps to 7).
        let mut no_all_day = settings.clone();
        no_all_day.android_calendar_sync_all_day = false;
        SettingsRepo::save_device_reminder_settings(&db, &no_all_day).unwrap();
        let payload2 = parse_ok(&api::list_calendar_sync_events_json(&tmp.path, 5, tz));
        assert_eq!(payload2["sync_all_day"], false);
        assert_eq!(payload2["horizon_days"], 7);
        let events2 = payload2["events"].as_array().unwrap();
        assert_eq!(events2.len(), 3);
        assert!(!events2.iter().any(|e| e["is_all_day"] == true));

        // Upper clamp to 90.
        let payload_hi = parse_ok(&api::list_calendar_sync_events_json(&tmp.path, 120, tz));
        assert_eq!(payload_hi["horizon_days"], 90);

        // Short-circuit to empty events when android_calendar_sync_enabled is false.
        let mut disabled = no_all_day;
        disabled.android_calendar_sync_enabled = false;
        SettingsRepo::save_device_reminder_settings(&db, &disabled).unwrap();
        let payload_off = parse_ok(&api::list_calendar_sync_events_json(&tmp.path, 0, tz));
        assert_eq!(payload_off["enabled"], false);
        assert_eq!(payload_off["calendar_id"], 42);
        assert_eq!(payload_off["sync_all_day"], false);
        assert_eq!(payload_off["horizon_days"], 14);
        assert_eq!(payload_off["events"].as_array().unwrap().len(), 0);
    }
}
