use std::collections::HashSet;
use std::path::{Component, Path};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::models::{Priority, ReminderMode, ResistanceLevel};
use crate::planning::conflicts::parse_hhmm;
use crate::reminders::{DeviceReminderPolicy, DEVICE_REMINDER_POLICY_META_KEY};
use crate::theme::{read_meta_json, upsert_meta, validate_finite_and_clamp};

pub const APP_PREFERENCES_META_KEY: &str = "app_preferences";
pub const DEVICE_REMINDER_SETTINGS_META_KEY: &str = "device_reminder_settings";
pub const DESKTOP_EXE_PATH_META_KEY: &str = "desktop_exe_path";
pub const MAX_CUSTOM_SOUND_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_REMINDER_MESSAGE_CHARS: usize = 500;

const MAX_REMINDER_TITLE_TEMPLATE_CHARS: usize = 120;
const MAX_REMINDER_BODY_TEMPLATE_CHARS: usize = 300;
const MAX_SNOOZE_PRESETS: usize = 6;
const MIN_SNOOZE_MINUTES: u32 = 1;
const MAX_SNOOZE_MINUTES: u32 = 1440;
const ALLOWED_CUSTOM_SOUND_EXTS: &[&str] = &["mp3", "wav", "ogg", "m4a", "flac"];

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeskCalendarMode {
    #[default]
    Day,
    Month,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationLevel {
    #[default]
    Smooth,
    Vivid,
    Minimal,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarDefaultMode {
    Day,
    #[default]
    Week,
    Month,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderSoundPreset {
    #[default]
    ChimeSoft,
    BellCrisp,
    Marimba,
    ZenBowl,
    AlarmPulse,
    Custom,
    Silent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreferences {
    pub desk_calendar_mode: DeskCalendarMode,
    pub animation_level: AnimationLevel,
    pub reminder_title_template: String,
    pub reminder_body_template: String,
    pub reminder_snooze_presets: Vec<u32>,
    pub reminder_auto_escalate_on_snooze: bool,
    pub default_focus_minutes: u32,
    pub default_break_minutes: u32,
    pub default_icebreaker_minutes: u32,
    pub default_task_priority: Priority,
    pub default_task_resistance: ResistanceLevel,
    pub default_task_reminder_mode: ReminderMode,
    pub default_all_day_reminder_time: String,
    pub default_task_list_id: Option<String>,
    pub sound_effects_enabled: bool,
    pub calendar_default_mode: CalendarDefaultMode,
    pub calendar_show_lunar: bool,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            desk_calendar_mode: DeskCalendarMode::Day,
            animation_level: AnimationLevel::Smooth,
            reminder_title_template: "Faro 提醒 · {{任务名}}".to_string(),
            reminder_body_template: "{{自定义语}}".to_string(),
            reminder_snooze_presets: vec![10, 20, 30, 60],
            reminder_auto_escalate_on_snooze: true,
            default_focus_minutes: 25,
            default_break_minutes: 5,
            default_icebreaker_minutes: 5,
            default_task_priority: Priority::None,
            default_task_resistance: ResistanceLevel::L1,
            default_task_reminder_mode: ReminderMode::Soft,
            default_all_day_reminder_time: "09:00".to_string(),
            default_task_list_id: None,
            sound_effects_enabled: true,
            calendar_default_mode: CalendarDefaultMode::Week,
            calendar_show_lunar: true,
        }
    }
}

impl AppPreferences {
    pub fn normalized(&self) -> Result<Self> {
        let title_tpl = self.reminder_title_template.trim();
        if title_tpl.is_empty() {
            return Err(DidaError::Validation(
                "reminder_title_template cannot be empty".into(),
            ));
        }
        if title_tpl.chars().count() > MAX_REMINDER_TITLE_TEMPLATE_CHARS {
            return Err(DidaError::Validation(format!(
                "reminder_title_template cannot exceed {MAX_REMINDER_TITLE_TEMPLATE_CHARS} chars"
            )));
        }

        let body_tpl = self.reminder_body_template.trim();
        if body_tpl.chars().count() > MAX_REMINDER_BODY_TEMPLATE_CHARS {
            return Err(DidaError::Validation(format!(
                "reminder_body_template cannot exceed {MAX_REMINDER_BODY_TEMPLATE_CHARS} chars"
            )));
        }

        let mut seen = HashSet::new();
        let mut presets = Vec::with_capacity(self.reminder_snooze_presets.len());
        for &mins in &self.reminder_snooze_presets {
            if !(MIN_SNOOZE_MINUTES..=MAX_SNOOZE_MINUTES).contains(&mins) {
                return Err(DidaError::Validation(format!(
                    "reminder_snooze_presets value {mins} must be in {MIN_SNOOZE_MINUTES}..={MAX_SNOOZE_MINUTES}"
                )));
            }
            if seen.insert(mins) {
                presets.push(mins);
            }
        }
        if presets.is_empty() || presets.len() > MAX_SNOOZE_PRESETS {
            return Err(DidaError::Validation(format!(
                "reminder_snooze_presets must have 1..={MAX_SNOOZE_PRESETS} deduplicated entries"
            )));
        }

        if !(5..=180).contains(&self.default_focus_minutes) {
            return Err(DidaError::Validation(format!(
                "default_focus_minutes ({}) must be in 5..=180",
                self.default_focus_minutes
            )));
        }
        if !(1..=60).contains(&self.default_break_minutes) {
            return Err(DidaError::Validation(format!(
                "default_break_minutes ({}) must be in 1..=60",
                self.default_break_minutes
            )));
        }
        if !(1..=30).contains(&self.default_icebreaker_minutes) {
            return Err(DidaError::Validation(format!(
                "default_icebreaker_minutes ({}) must be in 1..=30",
                self.default_icebreaker_minutes
            )));
        }

        let hhmm = self.default_all_day_reminder_time.trim();
        validate_strict_24h_hhmm("default_all_day_reminder_time", hhmm)?;

        let default_task_list_id = self
            .default_task_list_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        Ok(Self {
            desk_calendar_mode: self.desk_calendar_mode,
            animation_level: self.animation_level,
            reminder_title_template: title_tpl.to_string(),
            reminder_body_template: body_tpl.to_string(),
            reminder_snooze_presets: presets,
            reminder_auto_escalate_on_snooze: self.reminder_auto_escalate_on_snooze,
            default_focus_minutes: self.default_focus_minutes,
            default_break_minutes: self.default_break_minutes,
            default_icebreaker_minutes: self.default_icebreaker_minutes,
            default_task_priority: self.default_task_priority,
            default_task_resistance: self.default_task_resistance,
            default_task_reminder_mode: self.default_task_reminder_mode,
            default_all_day_reminder_time: hhmm.to_string(),
            default_task_list_id,
            sound_effects_enabled: self.sound_effects_enabled,
            calendar_default_mode: self.calendar_default_mode,
            calendar_show_lunar: self.calendar_show_lunar,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceReminderSettings {
    pub policy: DeviceReminderPolicy,
    pub windows_popup_enabled: bool,
    pub windows_popup_for_soft: bool,
    pub windows_popup_for_strong: bool,
    pub windows_system_toast_enabled: bool,
    pub windows_system_toast_for_soft: bool,
    pub windows_system_toast_for_strong: bool,
    pub windows_popup_steal_focus: bool,
    pub windows_soft_popup_auto_close_sec: Option<u32>,
    pub sound_preset: ReminderSoundPreset,
    pub strong_sound_preset: ReminderSoundPreset,
    pub sound_volume: f64,
    pub custom_sound_file: Option<String>,
    pub custom_sound_name: Option<String>,
    pub android_local_alarm_enabled: bool,
    pub android_calendar_sync_enabled: bool,
    pub android_calendar_id: Option<i64>,
    pub android_calendar_reminder_minutes: u32,
    pub android_calendar_sync_all_day: bool,
    pub android_calendar_sync_horizon_days: u32,
}

impl Default for DeviceReminderSettings {
    fn default() -> Self {
        Self {
            policy: DeviceReminderPolicy::All,
            windows_popup_enabled: true,
            windows_popup_for_soft: true,
            windows_popup_for_strong: true,
            windows_system_toast_enabled: true,
            windows_system_toast_for_soft: true,
            windows_system_toast_for_strong: false,
            windows_popup_steal_focus: false,
            windows_soft_popup_auto_close_sec: None,
            sound_preset: ReminderSoundPreset::ChimeSoft,
            strong_sound_preset: ReminderSoundPreset::AlarmPulse,
            sound_volume: 0.8,
            custom_sound_file: None,
            custom_sound_name: None,
            android_local_alarm_enabled: true,
            android_calendar_sync_enabled: false,
            android_calendar_id: None,
            android_calendar_reminder_minutes: 10,
            android_calendar_sync_all_day: true,
            android_calendar_sync_horizon_days: 30,
        }
    }
}

impl DeviceReminderSettings {
    pub fn normalized(&self) -> Result<Self> {
        let windows_soft_popup_auto_close_sec = match self.windows_soft_popup_auto_close_sec {
            None | Some(0) => None,
            Some(sec) if (5..=300).contains(&sec) => Some(sec),
            Some(sec) => {
                return Err(DidaError::Validation(format!(
                    "windows_soft_popup_auto_close_sec ({sec}) must be 0/None or in 5..=300"
                )));
            }
        };

        let sound_volume =
            validate_finite_and_clamp(self.sound_volume, 0.0, 1.0, "sound_volume")?;

        let custom_sound_file = self
            .custom_sound_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(SettingsRepo::validate_custom_sound_filename)
            .transpose()?;

        let custom_sound_name = self
            .custom_sound_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if self.android_calendar_reminder_minutes > 1440 {
            return Err(DidaError::Validation(format!(
                "android_calendar_reminder_minutes ({}) must be in 0..=1440",
                self.android_calendar_reminder_minutes
            )));
        }

        if !(7..=90).contains(&self.android_calendar_sync_horizon_days) {
            return Err(DidaError::Validation(format!(
                "android_calendar_sync_horizon_days ({}) must be in 7..=90",
                self.android_calendar_sync_horizon_days
            )));
        }

        Ok(Self {
            policy: self.policy,
            windows_popup_enabled: self.windows_popup_enabled,
            windows_popup_for_soft: self.windows_popup_for_soft,
            windows_popup_for_strong: self.windows_popup_for_strong,
            windows_system_toast_enabled: self.windows_system_toast_enabled,
            windows_system_toast_for_soft: self.windows_system_toast_for_soft,
            windows_system_toast_for_strong: self.windows_system_toast_for_strong,
            windows_popup_steal_focus: self.windows_popup_steal_focus,
            windows_soft_popup_auto_close_sec,
            sound_preset: self.sound_preset,
            strong_sound_preset: self.strong_sound_preset,
            sound_volume,
            custom_sound_file,
            custom_sound_name,
            android_local_alarm_enabled: self.android_local_alarm_enabled,
            android_calendar_sync_enabled: self.android_calendar_sync_enabled,
            android_calendar_id: self.android_calendar_id,
            android_calendar_reminder_minutes: self.android_calendar_reminder_minutes,
            android_calendar_sync_all_day: self.android_calendar_sync_all_day,
            android_calendar_sync_horizon_days: self.android_calendar_sync_horizon_days,
        })
    }
}

pub struct SettingsRepo;

impl SettingsRepo {
    pub fn load_preferences(db: &DidaDb) -> Result<AppPreferences> {
        let conn = db.conn();
        Self::load_preferences_with_conn(&conn)
    }

    pub(crate) fn load_preferences_with_conn(conn: &Connection) -> Result<AppPreferences> {
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [APP_PREFERENCES_META_KEY],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(json_str) => serde_json::from_str::<AppPreferences>(&json_str)
                .map_err(|err| {
                    DidaError::Validation(format!(
                        "corrupt {APP_PREFERENCES_META_KEY} metadata: {err}"
                    ))
                })?
                .normalized(),
            None => Ok(AppPreferences::default()),
        }
    }

    pub fn save_preferences(db: &DidaDb, prefs: &AppPreferences) -> Result<AppPreferences> {
        let normalized = prefs.normalized()?;
        let now = Utc::now().timestamp_millis();
        db.with_immediate_tx(|tx| {
            let hlc = db.next_hlc();
            Self::save_preferences_in_tx(tx, db.device_id(), hlc, &normalized, now)
        })
    }

    pub(crate) fn save_preferences_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        hlc: i64,
        prefs: &AppPreferences,
        now: i64,
    ) -> Result<AppPreferences> {
        let normalized = prefs.normalized()?;
        let serialized = serde_json::to_string(&normalized).map_err(|err| {
            DidaError::Validation(format!("failed to serialize app preferences: {err}"))
        })?;
        upsert_meta(tx, APP_PREFERENCES_META_KEY, &serialized, now)?;
        let patch = json!({
            "key": APP_PREFERENCES_META_KEY,
            "value": serialized,
            "updated_at": now,
            "deleted_at": serde_json::Value::Null,
        })
        .to_string();
        DidaDb::record_sync_op(
            tx,
            device_id,
            hlc,
            "app_meta",
            APP_PREFERENCES_META_KEY,
            &patch,
        )?;
        Ok(normalized)
    }

    pub fn reset_preferences(db: &DidaDb) -> Result<AppPreferences> {
        Self::save_preferences(db, &AppPreferences::default())
    }

    pub fn load_device_reminder_settings(db: &DidaDb) -> Result<DeviceReminderSettings> {
        match read_meta_json::<DeviceReminderSettings>(db, DEVICE_REMINDER_SETTINGS_META_KEY)? {
            Some(settings) => settings.normalized(),
            None => {
                let mut defaults = DeviceReminderSettings::default();
                if let Some(legacy_policy) =
                    read_meta_json::<DeviceReminderPolicy>(db, DEVICE_REMINDER_POLICY_META_KEY)?
                {
                    defaults.policy = legacy_policy;
                }
                Ok(defaults)
            }
        }
    }

    pub fn save_device_reminder_settings(
        db: &DidaDb,
        settings: &DeviceReminderSettings,
    ) -> Result<DeviceReminderSettings> {
        let normalized = settings.normalized()?;
        let now = Utc::now().timestamp_millis();
        // Device-local settings must never allocate HLC timestamps or write into sync_ops.
        db.with_immediate_tx(|tx| Self::save_device_reminder_settings_in_tx(tx, &normalized, now))
    }

    pub(crate) fn save_device_reminder_settings_in_tx(
        tx: &Transaction<'_>,
        settings: &DeviceReminderSettings,
        now: i64,
    ) -> Result<DeviceReminderSettings> {
        let normalized = settings.normalized()?;
        let serialized = serde_json::to_string(&normalized).map_err(|err| {
            DidaError::Validation(format!(
                "failed to serialize device reminder settings: {err}"
            ))
        })?;
        let policy_serialized = serde_json::to_string(&normalized.policy).map_err(|err| {
            DidaError::Validation(format!("failed to serialize device reminder policy: {err}"))
        })?;
        // Device-local settings must never allocate HLC timestamps or write into sync_ops.
        upsert_meta(tx, DEVICE_REMINDER_SETTINGS_META_KEY, &serialized, now)?;
        upsert_meta(tx, DEVICE_REMINDER_POLICY_META_KEY, &policy_serialized, now)?;
        Ok(normalized)
    }

    pub fn reset_device_reminder_settings(db: &DidaDb) -> Result<DeviceReminderSettings> {
        Self::save_device_reminder_settings(db, &DeviceReminderSettings::default())
    }

    pub fn load_desktop_exe_path(db: &DidaDb) -> Result<Option<String>> {
        let raw: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [DESKTOP_EXE_PATH_META_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()))
    }

    pub fn save_desktop_exe_path(db: &DidaDb, path: &str) -> Result<String> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Err(DidaError::Validation(
                "desktop_exe_path cannot be empty".into(),
            ));
        }
        if trimmed.contains('\0') {
            return Err(DidaError::Validation(
                "desktop_exe_path cannot contain NUL bytes".into(),
            ));
        }
        let now = Utc::now().timestamp_millis();
        // Device-local path must never allocate HLC timestamps or write into sync_ops.
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![DESKTOP_EXE_PATH_META_KEY, trimmed, now],
            )?;
            Ok(trimmed.to_string())
        })
    }

    pub fn validate_custom_sound_filename(name: &str) -> Result<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DidaError::Validation(
                "custom_sound_file cannot be empty".into(),
            ));
        }
        if trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains('\0')
            || trimmed.contains(':')
            || trimmed.contains("..")
        {
            return Err(DidaError::Validation(format!(
                "invalid custom_sound_file '{trimmed}': must be a single filename without path traversal"
            )));
        }
        let path = Path::new(trimmed);
        let mut components = path.components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(_)), None) => {}
            _ => {
                return Err(DidaError::Validation(format!(
                    "invalid custom_sound_file '{trimmed}': must be a single filename segment"
                )));
            }
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if stem.is_empty() || !ALLOWED_CUSTOM_SOUND_EXTS.contains(&ext.as_str()) {
            return Err(DidaError::Validation(format!(
                "invalid custom_sound_file '{trimmed}': expected extension in mp3|wav|ogg|m4a|flac"
            )));
        }
        Ok(trimmed.to_string())
    }
}

pub struct ReminderTemplateContext<'a> {
    pub title: &'a str,
    pub time_label: &'a str,
    pub date_label: &'a str,
    pub list_name: Option<&'a str>,
    pub priority: Priority,
    pub resistance_level: ResistanceLevel,
    pub micro_step_0: Option<&'a str>,
    pub reminder_message: Option<&'a str>,
}

pub fn render_reminder_text(
    prefs: &AppPreferences,
    ctx: &ReminderTemplateContext<'_>,
) -> (String, String) {
    let raw_title = substitute_template(&prefs.reminder_title_template, ctx);
    let mut title = cleanup_rendered_line(&raw_title);
    if title.is_empty() {
        let task_title = ctx.title.trim();
        title = if task_title.is_empty() {
            "Faro 提醒".to_string()
        } else {
            format!("Faro 提醒 · {task_title}")
        };
    }

    let custom_msg = ctx
        .reminder_message
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut body = if let Some(msg) = custom_msg {
        if !template_has_placeholder(&prefs.reminder_body_template, "自定义语") {
            msg.to_string()
        } else {
            cleanup_rendered_line(&substitute_template(&prefs.reminder_body_template, ctx))
        }
    } else {
        cleanup_rendered_line(&substitute_template(&prefs.reminder_body_template, ctx))
    };

    if body.is_empty() {
        let mut fallback_parts = Vec::new();
        let time_label = ctx.time_label.trim();
        if !time_label.is_empty() {
            fallback_parts.push(time_label);
        }
        if let Some(step) = ctx.micro_step_0.map(str::trim).filter(|s| !s.is_empty()) {
            fallback_parts.push(step);
        }
        body = if fallback_parts.is_empty() {
            "点击开始专注或推迟".to_string()
        } else {
            fallback_parts.join(" · ")
        };
    }

    (title, body)
}

fn validate_strict_24h_hhmm(field: &str, raw: &str) -> Result<()> {
    let bytes = raw.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes[0].is_ascii_digit()
        || !bytes[1].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes[4].is_ascii_digit()
    {
        return Err(DidaError::Validation(format!(
            "invalid {field} '{raw}': expected strict 24h HH:MM"
        )));
    }
    let _ = parse_hhmm(field, raw)?;
    Ok(())
}

fn priority_label(priority: Priority) -> &'static str {
    match priority {
        Priority::None => "无",
        Priority::Low => "低",
        Priority::Medium => "中",
        Priority::High => "高",
    }
}

fn resistance_label(level: ResistanceLevel) -> &'static str {
    match level {
        ResistanceLevel::L1 => "L1",
        ResistanceLevel::L2 => "L2",
        ResistanceLevel::L3 => "L3",
    }
}

fn template_has_placeholder(template: &str, name: &str) -> bool {
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("}}") {
            if after_open[..end].trim() == name {
                return true;
            }
            rest = &after_open[end + 2..];
        } else {
            break;
        }
    }
    false
}

fn substitute_template(template: &str, ctx: &ReminderTemplateContext<'_>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("}}") {
            let key = after_open[..end].trim();
            let replacement = match key {
                "任务名" => ctx.title.trim(),
                "时间" => ctx.time_label.trim(),
                "日期" => ctx.date_label.trim(),
                "清单" => ctx.list_name.unwrap_or("").trim(),
                "优先级" => priority_label(ctx.priority),
                "抗拒度" => resistance_label(ctx.resistance_level),
                "第0步" => ctx.micro_step_0.unwrap_or("").trim(),
                "自定义语" => ctx.reminder_message.unwrap_or("").trim(),
                _ => "",
            };
            out.push_str(replacement);
            rest = &after_open[end + 2..];
        } else {
            out.push_str("{{");
            rest = after_open;
        }
    }
    out.push_str(rest);
    out
}

fn cleanup_rendered_line(raw: &str) -> String {
    raw.split('·')
        .map(collapse_horizontal_spaces)
        .filter(|seg| !seg.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn collapse_horizontal_spaces(s: &str) -> String {
    let trimmed = s.trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_space = false;
    for ch in trimmed.chars() {
        if ch == ' ' || ch == '\t' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            prev_space = false;
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::DidaError;
    use crate::reminders::DeviceReminderPolicyRepo;

    #[test]
    fn preferences_validation_and_sync_ops() {
        let db = DidaDb::open_in_memory().unwrap();
        let defaults = SettingsRepo::load_preferences(&db).unwrap();
        assert_eq!(defaults, AppPreferences::default());
        assert_eq!(defaults.reminder_title_template, "Faro 提醒 · {{任务名}}");
        assert_eq!(defaults.reminder_body_template, "{{自定义语}}");
        assert_eq!(defaults.reminder_snooze_presets, vec![10, 20, 30, 60]);
        assert!(defaults.reminder_auto_escalate_on_snooze);
        assert_eq!(defaults.default_all_day_reminder_time, "09:00");
        assert_eq!(defaults.calendar_default_mode, CalendarDefaultMode::Week);
        assert!(defaults.calendar_show_lunar);

        let hlc_before = db.current_hlc();

        let bad_cases = [
            AppPreferences {
                reminder_title_template: "   ".into(),
                ..AppPreferences::default()
            },
            AppPreferences {
                reminder_title_template: "a".repeat(121),
                ..AppPreferences::default()
            },
            AppPreferences {
                reminder_body_template: "b".repeat(301),
                ..AppPreferences::default()
            },
            AppPreferences {
                reminder_snooze_presets: vec![],
                ..AppPreferences::default()
            },
            AppPreferences {
                reminder_snooze_presets: vec![0, 10],
                ..AppPreferences::default()
            },
            AppPreferences {
                reminder_snooze_presets: vec![10, 1441],
                ..AppPreferences::default()
            },
            AppPreferences {
                reminder_snooze_presets: vec![5, 10, 15, 20, 25, 30, 35],
                ..AppPreferences::default()
            },
            AppPreferences {
                default_focus_minutes: 4,
                ..AppPreferences::default()
            },
            AppPreferences {
                default_focus_minutes: 181,
                ..AppPreferences::default()
            },
            AppPreferences {
                default_break_minutes: 0,
                ..AppPreferences::default()
            },
            AppPreferences {
                default_break_minutes: 61,
                ..AppPreferences::default()
            },
            AppPreferences {
                default_icebreaker_minutes: 0,
                ..AppPreferences::default()
            },
            AppPreferences {
                default_icebreaker_minutes: 31,
                ..AppPreferences::default()
            },
            AppPreferences {
                default_all_day_reminder_time: "24:00".into(),
                ..AppPreferences::default()
            },
            AppPreferences {
                default_all_day_reminder_time: "9:00".into(),
                ..AppPreferences::default()
            },
            AppPreferences {
                default_all_day_reminder_time: "+1:00".into(),
                ..AppPreferences::default()
            },
        ];
        for (i, bad) in bad_cases.iter().enumerate() {
            assert!(
                matches!(
                    SettingsRepo::save_preferences(&db, bad),
                    Err(DidaError::Validation(_))
                ),
                "bad case {i} should fail validation"
            );
        }
        assert_eq!(db.current_hlc(), hlc_before);

        let prefs = AppPreferences {
            desk_calendar_mode: DeskCalendarMode::Month,
            animation_level: AnimationLevel::Vivid,
            reminder_title_template: "待办 · {{任务名}}".into(),
            reminder_body_template: "{{日期}} · {{自定义语}}".into(),
            reminder_snooze_presets: vec![5, 10, 10, 30],
            reminder_auto_escalate_on_snooze: false,
            default_focus_minutes: 45,
            default_break_minutes: 10,
            default_icebreaker_minutes: 3,
            default_task_priority: Priority::High,
            default_task_resistance: ResistanceLevel::L2,
            default_task_reminder_mode: ReminderMode::Strong,
            default_all_day_reminder_time: "08:30".into(),
            default_task_list_id: Some("   ".into()),
            sound_effects_enabled: false,
            calendar_default_mode: CalendarDefaultMode::Month,
            calendar_show_lunar: false,
        };
        let saved = SettingsRepo::save_preferences(&db, &prefs).unwrap();
        assert_eq!(saved.reminder_snooze_presets, vec![5, 10, 30]);
        assert_eq!(saved.default_task_list_id, None);
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap(), saved);
        assert!(db.current_hlc() > hlc_before);

        let sync_ops: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM sync_ops WHERE entity_type = 'app_meta' AND entity_id = ?1",
                [APP_PREFERENCES_META_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(sync_ops, 1);

        let reset = SettingsRepo::reset_preferences(&db).unwrap();
        assert_eq!(reset, AppPreferences::default());
        assert_eq!(
            SettingsRepo::load_preferences(&db).unwrap(),
            AppPreferences::default()
        );
    }

    #[test]
    fn device_reminder_settings_never_sync_and_compat_with_legacy_policy() {
        let db = DidaDb::open_in_memory().unwrap();
        let hlc_before = db.current_hlc();

        // Legacy policy exists before device_reminder_settings -> inherited on load.
        DeviceReminderPolicyRepo::save(&db, DeviceReminderPolicy::SoftOnly).unwrap();
        let inherited = SettingsRepo::load_device_reminder_settings(&db).unwrap();
        assert_eq!(inherited.policy, DeviceReminderPolicy::SoftOnly);
        assert!(inherited.windows_popup_enabled);
        assert!(inherited.windows_system_toast_enabled);
        assert!(!inherited.windows_popup_steal_focus);

        // Path traversal / bad extensions rejected.
        for bad_name in [
            "",
            "   ",
            "../evil.mp3",
            "dir/sound.wav",
            "dir\\sound.wav",
            "foo.exe",
            "foo.mp3\0bar",
            "C:sound.mp3",
            ".mp3",
            "..",
            "a..b.mp3",
        ] {
            assert!(
                matches!(
                    SettingsRepo::validate_custom_sound_filename(bad_name),
                    Err(DidaError::Validation(_))
                ),
                "expected rejection for filename {bad_name:?}"
            );
        }
        assert_eq!(
            SettingsRepo::validate_custom_sound_filename("my_chime.FLAC").unwrap(),
            "my_chime.FLAC"
        );

        // Range / NaN / inf checks.
        for bad_settings in [
            DeviceReminderSettings {
                sound_volume: f64::NAN,
                ..DeviceReminderSettings::default()
            },
            DeviceReminderSettings {
                sound_volume: f64::INFINITY,
                ..DeviceReminderSettings::default()
            },
            DeviceReminderSettings {
                windows_soft_popup_auto_close_sec: Some(4),
                ..DeviceReminderSettings::default()
            },
            DeviceReminderSettings {
                windows_soft_popup_auto_close_sec: Some(301),
                ..DeviceReminderSettings::default()
            },
            DeviceReminderSettings {
                android_calendar_reminder_minutes: 1441,
                ..DeviceReminderSettings::default()
            },
            DeviceReminderSettings {
                android_calendar_sync_horizon_days: 6,
                ..DeviceReminderSettings::default()
            },
            DeviceReminderSettings {
                android_calendar_sync_horizon_days: 91,
                ..DeviceReminderSettings::default()
            },
            DeviceReminderSettings {
                custom_sound_file: Some("../bad.wav".into()),
                ..DeviceReminderSettings::default()
            },
        ] {
            assert!(matches!(
                SettingsRepo::save_device_reminder_settings(&db, &bad_settings),
                Err(DidaError::Validation(_))
            ));
        }

        let updated = DeviceReminderSettings {
            policy: DeviceReminderPolicy::Silent,
            windows_popup_steal_focus: false,
            windows_soft_popup_auto_close_sec: Some(0),
            sound_preset: ReminderSoundPreset::Custom,
            sound_volume: 1.5,
            custom_sound_file: Some("bell_01.ogg".into()),
            custom_sound_name: Some("  清脆铃声  ".into()),
            android_calendar_sync_enabled: true,
            android_calendar_id: Some(7),
            android_calendar_reminder_minutes: 15,
            android_calendar_sync_all_day: false,
            android_calendar_sync_horizon_days: 60,
            ..DeviceReminderSettings::default()
        };
        let saved = SettingsRepo::save_device_reminder_settings(&db, &updated).unwrap();
        assert_eq!(saved.windows_soft_popup_auto_close_sec, None);
        assert!((saved.sound_volume - 1.0).abs() < f64::EPSILON);
        assert_eq!(saved.custom_sound_name.as_deref(), Some("清脆铃声"));
        assert_eq!(
            SettingsRepo::load_device_reminder_settings(&db).unwrap(),
            saved
        );
        assert_eq!(
            DeviceReminderPolicyRepo::load(&db).unwrap(),
            DeviceReminderPolicy::Silent
        );

        // Updating legacy DeviceReminderPolicyRepo keeps device_reminder_settings in sync.
        DeviceReminderPolicyRepo::save(&db, DeviceReminderPolicy::All).unwrap();
        assert_eq!(
            SettingsRepo::load_device_reminder_settings(&db)
                .unwrap()
                .policy,
            DeviceReminderPolicy::All
        );

        // Desktop exe path is also strictly device-local.
        assert_eq!(SettingsRepo::load_desktop_exe_path(&db).unwrap(), None);
        let exe = SettingsRepo::save_desktop_exe_path(&db, r"  D:\Faro\FaroApp.exe  ").unwrap();
        assert_eq!(exe, r"D:\Faro\FaroApp.exe");
        assert_eq!(
            SettingsRepo::load_desktop_exe_path(&db).unwrap().as_deref(),
            Some(r"D:\Faro\FaroApp.exe")
        );

        let reset = SettingsRepo::reset_device_reminder_settings(&db).unwrap();
        assert_eq!(reset, DeviceReminderSettings::default());

        let sync_ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops, 0);
        assert_eq!(db.current_hlc(), hlc_before);
    }

    #[test]
    fn render_reminder_text_handles_variables_override_and_fallbacks() {
        let prefs = AppPreferences {
            reminder_title_template: "Faro 提醒 · {{任务名}} · {{foo}}".into(),
            reminder_body_template:
                "{{日期}} · {{时间}} · {{清单}} · {{优先级}} · {{抗拒度}} · {{第0步}} · {{自定义语}} · {{unknown}}"
                    .into(),
            ..AppPreferences::default()
        };
        let ctx = ReminderTemplateContext {
            title: "写周报",
            time_label: "09:30",
            date_label: "2026-12-30",
            list_name: Some("工作"),
            priority: Priority::High,
            resistance_level: ResistanceLevel::L2,
            micro_step_0: Some("打开文档"),
            reminder_message: Some("别忘了附截图"),
        };
        let (title, body) = render_reminder_text(&prefs, &ctx);
        assert_eq!(title, "Faro 提醒 · 写周报");
        assert_eq!(
            body,
            "2026-12-30 · 09:30 · 工作 · 高 · L2 · 打开文档 · 别忘了附截图"
        );

        // Per-task reminder_message overrides body template when template lacks {{自定义语}}.
        let override_prefs = AppPreferences {
            reminder_title_template: "{{unknown_only}}".into(),
            reminder_body_template: "{{日期}} · {{时间}}".into(),
            ..AppPreferences::default()
        };
        let (fallback_title, overridden_body) = render_reminder_text(&override_prefs, &ctx);
        assert_eq!(fallback_title, "Faro 提醒 · 写周报");
        assert_eq!(overridden_body, "别忘了附截图");

        // Empty body after stripping falls back to [time_label, micro_step_0].
        let empty_ctx = ReminderTemplateContext {
            title: "喝水",
            time_label: "14:00",
            date_label: "2026-12-30",
            list_name: None,
            priority: Priority::None,
            resistance_level: ResistanceLevel::L1,
            micro_step_0: Some("拿起杯子"),
            reminder_message: None,
        };
        let (_, fb1) = render_reminder_text(&AppPreferences::default(), &empty_ctx);
        assert_eq!(fb1, "14:00 · 拿起杯子");

        // Spaced placeholder "{{ 自定义语 }}" matches trimmed lookup just like substitute_template.
        let spaced_prefs = AppPreferences {
            reminder_title_template: "提醒：{{ 任务名 }}".into(),
            reminder_body_template: "备注：{{ 自定义语 }}".into(),
            ..AppPreferences::default()
        };
        let (spaced_title, spaced_body) = render_reminder_text(&spaced_prefs, &ctx);
        assert_eq!(spaced_title, "提醒：写周报");
        assert_eq!(spaced_body, "备注：别忘了附截图");

        // Fully empty fallback.
        let bare_ctx = ReminderTemplateContext {
            title: "喝水",
            time_label: "",
            date_label: "2026-12-30",
            list_name: None,
            priority: Priority::None,
            resistance_level: ResistanceLevel::L1,
            micro_step_0: None,
            reminder_message: None,
        };
        let (_, fb2) = render_reminder_text(&AppPreferences::default(), &bare_ctx);
        assert_eq!(fb2, "点击开始专注或推迟");
    }
}
