use std::collections::HashSet;
use std::path::{Component, Path};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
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
    #[serde(default = "default_true")]
    pub penalty_enabled: bool,
}

fn default_true() -> bool {
    true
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
            penalty_enabled: true,
        }
    }
}

impl AppPreferences {
    pub fn normalized(&self) -> Result<Self> {
        let title_tpl = self.reminder_title_template.trim();
        if title_tpl.is_empty() {
            return Err(FaroError::Validation(
                "reminder_title_template cannot be empty".into(),
            ));
        }
        if title_tpl.chars().count() > MAX_REMINDER_TITLE_TEMPLATE_CHARS {
            return Err(FaroError::Validation(format!(
                "reminder_title_template cannot exceed {MAX_REMINDER_TITLE_TEMPLATE_CHARS} chars"
            )));
        }

        let body_tpl = self.reminder_body_template.trim();
        if body_tpl.chars().count() > MAX_REMINDER_BODY_TEMPLATE_CHARS {
            return Err(FaroError::Validation(format!(
                "reminder_body_template cannot exceed {MAX_REMINDER_BODY_TEMPLATE_CHARS} chars"
            )));
        }

        let mut seen = HashSet::new();
        let mut presets = Vec::with_capacity(self.reminder_snooze_presets.len());
        for &mins in &self.reminder_snooze_presets {
            if !(MIN_SNOOZE_MINUTES..=MAX_SNOOZE_MINUTES).contains(&mins) {
                return Err(FaroError::Validation(format!(
                    "reminder_snooze_presets value {mins} must be in {MIN_SNOOZE_MINUTES}..={MAX_SNOOZE_MINUTES}"
                )));
            }
            if seen.insert(mins) {
                presets.push(mins);
            }
        }
        if presets.is_empty() || presets.len() > MAX_SNOOZE_PRESETS {
            return Err(FaroError::Validation(format!(
                "reminder_snooze_presets must have 1..={MAX_SNOOZE_PRESETS} deduplicated entries"
            )));
        }

        if !(5..=180).contains(&self.default_focus_minutes) {
            return Err(FaroError::Validation(format!(
                "default_focus_minutes ({}) must be in 5..=180",
                self.default_focus_minutes
            )));
        }
        if !(1..=60).contains(&self.default_break_minutes) {
            return Err(FaroError::Validation(format!(
                "default_break_minutes ({}) must be in 1..=60",
                self.default_break_minutes
            )));
        }
        if !(1..=30).contains(&self.default_icebreaker_minutes) {
            return Err(FaroError::Validation(format!(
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
            penalty_enabled: self.penalty_enabled,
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
                return Err(FaroError::Validation(format!(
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
            return Err(FaroError::Validation(format!(
                "android_calendar_reminder_minutes ({}) must be in 0..=1440",
                self.android_calendar_reminder_minutes
            )));
        }

        if !(7..=90).contains(&self.android_calendar_sync_horizon_days) {
            return Err(FaroError::Validation(format!(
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsLevel {
    Common,
    Advanced,
    AiTuned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsFieldKind {
    Bool,
    Enum,
    Range,
    Text,
    StringList,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsCatalogOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsCatalogEntry {
    pub key: String,
    pub section: String,
    pub label: String,
    pub description: String,
    pub group: String,
    pub level: SettingsLevel,
    pub kind: SettingsFieldKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SettingsCatalogOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
}

fn opt(value: &str, label: &str) -> SettingsCatalogOption {
    SettingsCatalogOption {
        value: value.to_string(),
        label: label.to_string(),
    }
}

fn sound_preset_options() -> Vec<SettingsCatalogOption> {
    vec![
        opt("chime_soft", "澄屿柔铃"),
        opt("bell_crisp", "清脆风铃"),
        opt("marimba", "木琴节拍"),
        opt("zen_bowl", "静心颂钵"),
        opt("alarm_pulse", "紧迫脉冲"),
        opt("custom", "本地自定义音频"),
        opt("silent", "静音"),
    ]
}

#[allow(clippy::too_many_arguments)]
fn entry(
    section: &str,
    key: &str,
    label: &str,
    description: &str,
    group: &str,
    level: SettingsLevel,
    kind: SettingsFieldKind,
    options: Vec<SettingsCatalogOption>,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
    unit: Option<&str>,
    platform: Option<&str>,
) -> SettingsCatalogEntry {
    SettingsCatalogEntry {
        key: key.to_string(),
        section: section.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        group: group.to_string(),
        level,
        kind,
        options,
        min,
        max,
        step,
        unit: unit.map(str::to_string),
        platform: platform.map(str::to_string),
    }
}

pub fn settings_catalog() -> Vec<SettingsCatalogEntry> {
    use SettingsFieldKind::*;
    use SettingsLevel::*;

    vec![
        // ---- Appearance: theme ----
        entry(
            "theme",
            "preset_id",
            "主题预设",
            "同步应用的基础色板与默认风格预设",
            "appearance",
            Advanced,
            Enum,
            vec![
                opt("mist-light", "晨雾白"),
                opt("obsidian-dark", "黑曜玻璃"),
                opt("sky-gray", "晴空浅灰"),
                opt("warm-paper", "暖纸护眼"),
                opt("sage-glass", "森绿通透"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "theme",
            "color_mode",
            "明暗模式",
            "切换浅色、深色或自动跟随系统外观",
            "appearance",
            Common,
            Enum,
            vec![
                opt("system", "跟随系统"),
                opt("light", "浅色"),
                opt("dark", "深色"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "theme",
            "accent_color",
            "强调色",
            "主按钮、高亮标签与光学折射的主色调（#RRGGBB）",
            "appearance",
            Common,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "theme",
            "glass_style",
            "玻璃质感",
            "选择通透液态玻璃或柔和毛玻璃表面",
            "appearance",
            Common,
            Enum,
            vec![opt("liquid", "液态玻璃"), opt("frosted", "柔和毛玻璃")],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "theme",
            "ambient_mode",
            "动态氛围背景",
            "控制底层 GPU 光影氛围纹理模式",
            "appearance",
            Advanced,
            Enum,
            vec![
                opt("silk", "丝绸流光"),
                opt("aurora", "极光纱幕"),
                opt("dots", "静谧点阵"),
                opt("minimal", "极简纯色"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "theme",
            "corner_radius",
            "圆角风格",
            "调整卡片与输入控件的圆角弧度",
            "appearance",
            Advanced,
            Enum,
            vec![
                opt("sharp", "利落"),
                opt("standard", "标准"),
                opt("rounded", "圆润"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "theme",
            "density",
            "界面密度",
            "切换紧凑信息密度或舒展留白间距",
            "appearance",
            Advanced,
            Enum,
            vec![opt("compact", "紧凑"), opt("comfortable", "舒展")],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "theme",
            "font_scale",
            "内容字号缩放",
            "仅缩放任务正文与阅读文字，保持按钮与框架稳定",
            "appearance",
            Advanced,
            Range,
            vec![],
            Some(0.85),
            Some(1.35),
            Some(0.05),
            Some("×"),
            None,
        ),
        // ---- Appearance: local_appearance (device-local, never synced) ----
        entry(
            "local_appearance",
            "background_image_path",
            "本机壁纸路径",
            "仅本机生效的背景图片路径或安全图片 Data URI",
            "appearance",
            Advanced,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "local_appearance",
            "background_blur_px",
            "背景模糊半径",
            "调整玻璃面板后方的模糊强度",
            "appearance",
            Advanced,
            Range,
            vec![],
            Some(0.0),
            Some(100.0),
            Some(1.0),
            Some("px"),
            None,
        ),
        entry(
            "local_appearance",
            "background_dim_opacity",
            "壁纸暗色遮罩",
            "在壁纸上方叠加遮罩以提升前景文字可读性",
            "appearance",
            Advanced,
            Range,
            vec![],
            Some(0.0),
            Some(1.0),
            Some(0.01),
            None,
            None,
        ),
        entry(
            "local_appearance",
            "window_opacity",
            "窗口不透明度",
            "控制主窗口表层的整体通透度（仅本机）",
            "appearance",
            Advanced,
            Range,
            vec![],
            Some(0.35),
            Some(1.0),
            Some(0.01),
            None,
            None,
        ),
        entry(
            "local_appearance",
            "sidebar_mode",
            "侧边栏形态",
            "选择桌面端展开、贴边收缩或悬浮胶囊导航",
            "appearance",
            Advanced,
            Enum,
            vec![
                opt("expanded", "展开"),
                opt("collapsed", "收缩"),
                opt("capsule", "胶囊悬浮"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "local_appearance",
            "home_layout",
            "今天主页布局",
            "切换驾驶舱列表或气泡画布布局（仅本机）",
            "appearance",
            Advanced,
            Enum,
            vec![opt("cockpit", "驾驶舱"), opt("bubbles", "气泡画布")],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "local_appearance",
            "home_bubble_order",
            "气泡排列顺序",
            "自定义气泡画布的项目顺序（逗号分隔，最多 20 项，仅本机）",
            "appearance",
            AiTuned,
            StringList,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        // ---- Appearance: preferences ----
        entry(
            "preferences",
            "animation_level",
            "动效强度",
            "调节页面切换、翻页与弹层的弹簧动效强度",
            "appearance",
            Common,
            Enum,
            vec![
                opt("smooth", "丝滑流畅"),
                opt("vivid", "炫酷景深"),
                opt("minimal", "极简轻动效"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "desk_calendar_mode",
            "台历卡默认形态",
            "在今天视图台历卡片中默认展示单日大数字或月历",
            "appearance",
            Advanced,
            Enum,
            vec![opt("day", "大数字（一页一天）"), opt("month", "小数字（一页一月）")],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "calendar_default_mode",
            "日历默认视图",
            "打开日历页时默认进入日、周或月视图",
            "appearance",
            Advanced,
            Enum,
            vec![opt("day", "日视图"), opt("week", "周视图"), opt("month", "月视图")],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "calendar_show_lunar",
            "显示农历信息",
            "在台历卡与日历网格中显示农历日期与节气",
            "appearance",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "penalty_enabled",
            "失败惩罚与拖延减半",
            "开启后，标记未完成/失败会按比例扣分；截止后完成的任务奖励减半（向下取整）",
            "reminders",
            Common,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        // ---- Reminders & defaults: preferences ----
        entry(
            "preferences",
            "sound_effects_enabled",
            "界面反馈音效",
            "启用完成任务、奖励掉落等轻柔音效",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "reminder_snooze_presets",
            "稍后提醒预设",
            "自定义稍后菜单中的分钟选项（逗号分隔，1–6 项）",
            "reminders",
            Advanced,
            StringList,
            vec![],
            None,
            None,
            None,
            Some("分钟"),
            None,
        ),
        entry(
            "preferences",
            "reminder_auto_escalate_on_snooze",
            "推迟后自动升级强提醒",
            "轻提醒被推迟后，下次到点自动升级为强提醒",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "reminder_title_template",
            "提醒标题模板",
            "支持 {{任务名}} {{时间}} {{日期}} {{清单}} {{优先级}} 等变量",
            "reminders",
            AiTuned,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "reminder_body_template",
            "提醒正文模板",
            "支持 {{自定义语}} {{第0步}} {{抗拒度}} {{日期}} {{时间}} 等变量",
            "reminders",
            AiTuned,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "default_focus_minutes",
            "默认专注时长",
            "发起番茄专注或从提醒开跑时的默认分钟数",
            "reminders",
            Advanced,
            Range,
            vec![],
            Some(5.0),
            Some(180.0),
            Some(1.0),
            Some("分钟"),
            None,
        ),
        entry(
            "preferences",
            "default_break_minutes",
            "默认短休时长",
            "每轮专注结束后的默认休息分钟数",
            "reminders",
            Advanced,
            Range,
            vec![],
            Some(1.0),
            Some(60.0),
            Some(1.0),
            Some("分钟"),
            None,
        ),
        entry(
            "preferences",
            "default_icebreaker_minutes",
            "默认破冰时长",
            "单步破冰隧道与“先试几分钟”按钮的默认时长",
            "reminders",
            Advanced,
            Range,
            vec![],
            Some(1.0),
            Some(30.0),
            Some(1.0),
            Some("分钟"),
            None,
        ),
        entry(
            "preferences",
            "default_task_priority",
            "新任务默认优先级",
            "未手动指定或未通过自然语言识别时采用的优先级",
            "reminders",
            Advanced,
            Enum,
            vec![
                opt("none", "无"),
                opt("low", "低"),
                opt("medium", "中"),
                opt("high", "高"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "default_task_resistance",
            "新任务默认抗拒度",
            "用于任务起步难度与奖励系数计算",
            "reminders",
            Advanced,
            Enum,
            vec![
                opt("l1", "L1 顺手"),
                opt("l2", "L2 精英"),
                opt("l3", "L3 Boss"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "default_task_reminder_mode",
            "新任务默认提醒模式",
            "新增提醒时默认选用的强度等级",
            "reminders",
            Advanced,
            Enum,
            vec![
                opt("soft", "轻提醒"),
                opt("strong", "强提醒"),
                opt("ongoing", "常驻"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "default_all_day_reminder_time",
            "全天任务默认提醒时刻",
            "24 小时制 HH:MM（例如 09:00）",
            "reminders",
            Advanced,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "preferences",
            "default_task_list_id",
            "新任务默认清单 ID",
            "留空时默认归入收集箱（无清单）",
            "reminders",
            Advanced,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        // ---- Reminders: device-local reminder_settings ----
        entry(
            "reminder_settings",
            "policy",
            "本机提醒策略",
            "控制本设备接收全部提醒、仅轻提醒或静音",
            "reminders",
            Common,
            Enum,
            vec![
                opt("all", "全部提醒"),
                opt("soft_only", "仅轻提醒"),
                opt("silent", "静音"),
            ],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "reminder_settings",
            "sound_preset",
            "轻提醒提示音",
            "选择内置柔和音色、自定义音频或静音",
            "reminders",
            Common,
            Enum,
            sound_preset_options(),
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "reminder_settings",
            "sound_volume",
            "提示音音量",
            "控制本机提醒与试听音量（0%–100%）",
            "reminders",
            Common,
            Range,
            vec![],
            Some(0.0),
            Some(1.0),
            Some(0.05),
            None,
            None,
        ),
        entry(
            "reminder_settings",
            "strong_sound_preset",
            "强提醒提示音",
            "强提醒与升级闹钟使用的提示音",
            "reminders",
            Advanced,
            Enum,
            sound_preset_options(),
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "reminder_settings",
            "custom_sound_file",
            "自定义音频文件名",
            "由本机音频导入管理的单段文件名",
            "reminders",
            AiTuned,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "reminder_settings",
            "custom_sound_name",
            "自定义音频显示名",
            "界面中展示的自定义提示音名称",
            "reminders",
            AiTuned,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            None,
        ),
        entry(
            "reminder_settings",
            "windows_popup_enabled",
            "桌面右下角卡片总开关",
            "开启后允许弹出 Faro 玻璃提醒卡片",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("windows"),
        ),
        entry(
            "reminder_settings",
            "windows_popup_for_soft",
            "轻提醒使用卡片",
            "轻提醒到点时弹出右下角玻璃卡片",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("windows"),
        ),
        entry(
            "reminder_settings",
            "windows_popup_for_strong",
            "强提醒使用卡片",
            "强提醒到点时弹出右下角玻璃卡片",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("windows"),
        ),
        entry(
            "reminder_settings",
            "windows_system_toast_enabled",
            "Windows 系统通知总开关",
            "开启后允许发送系统通知中心横幅",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("windows"),
        ),
        entry(
            "reminder_settings",
            "windows_system_toast_for_soft",
            "轻提醒发送系统通知",
            "轻提醒到点时写入 Windows 通知中心",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("windows"),
        ),
        entry(
            "reminder_settings",
            "windows_system_toast_for_strong",
            "强提醒发送系统通知",
            "强提醒到点时同时写入 Windows 通知中心",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("windows"),
        ),
        entry(
            "reminder_settings",
            "windows_popup_steal_focus",
            "弹窗自动抢占焦点",
            "默认关闭以免打断当前键盘输入",
            "reminders",
            AiTuned,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("windows"),
        ),
        entry(
            "reminder_settings",
            "windows_soft_popup_auto_close_sec",
            "轻提醒自动关闭秒数",
            "设为 0 表示不自动关闭；否则为 5–300 秒",
            "reminders",
            AiTuned,
            Range,
            vec![],
            Some(0.0),
            Some(300.0),
            Some(5.0),
            Some("秒"),
            Some("windows"),
        ),
        entry(
            "reminder_settings",
            "android_local_alarm_enabled",
            "Android 本地精确闹钟",
            "使用应用本地闹钟与锁屏全屏提醒卡片",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("android"),
        ),
        entry(
            "reminder_settings",
            "android_calendar_sync_enabled",
            "同步到系统日历",
            "将任务镜像写入手机系统日历以接管提醒",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("android"),
        ),
        entry(
            "reminder_settings",
            "android_calendar_id",
            "目标系统日历 ID",
            "留空自动选择手机主日历",
            "reminders",
            Advanced,
            Text,
            vec![],
            None,
            None,
            None,
            None,
            Some("android"),
        ),
        entry(
            "reminder_settings",
            "android_calendar_reminder_minutes",
            "系统日历提前提醒",
            "写入系统日历事件时默认提前多少分钟提醒",
            "reminders",
            Advanced,
            Range,
            vec![],
            Some(0.0),
            Some(1440.0),
            Some(5.0),
            Some("分钟"),
            Some("android"),
        ),
        entry(
            "reminder_settings",
            "android_calendar_sync_all_day",
            "系统日历同步全天任务",
            "开启后将全天日程也写入所选系统日历",
            "reminders",
            Advanced,
            Bool,
            vec![],
            None,
            None,
            None,
            None,
            Some("android"),
        ),
        entry(
            "reminder_settings",
            "android_calendar_sync_horizon_days",
            "系统日历同步跨度",
            "向前同步多少天内的日程到系统日历",
            "reminders",
            Advanced,
            Range,
            vec![],
            Some(7.0),
            Some(90.0),
            Some(1.0),
            Some("天"),
            Some("android"),
        ),
    ]
}

pub struct SettingsRepo;

impl SettingsRepo {
    pub fn load_preferences(db: &FaroDb) -> Result<AppPreferences> {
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
                    FaroError::Validation(format!(
                        "corrupt {APP_PREFERENCES_META_KEY} metadata: {err}"
                    ))
                })?
                .normalized(),
            None => Ok(AppPreferences::default()),
        }
    }

    pub fn save_preferences(db: &FaroDb, prefs: &AppPreferences) -> Result<AppPreferences> {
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
            FaroError::Validation(format!("failed to serialize app preferences: {err}"))
        })?;
        upsert_meta(tx, APP_PREFERENCES_META_KEY, &serialized, now)?;
        let patch = json!({
            "key": APP_PREFERENCES_META_KEY,
            "value": serialized,
            "updated_at": now,
            "deleted_at": serde_json::Value::Null,
        })
        .to_string();
        FaroDb::record_sync_op(
            tx,
            device_id,
            hlc,
            "app_meta",
            APP_PREFERENCES_META_KEY,
            &patch,
        )?;
        Ok(normalized)
    }

    pub fn reset_preferences(db: &FaroDb) -> Result<AppPreferences> {
        Self::save_preferences(db, &AppPreferences::default())
    }

    pub fn load_device_reminder_settings(db: &FaroDb) -> Result<DeviceReminderSettings> {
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
        db: &FaroDb,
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
            FaroError::Validation(format!(
                "failed to serialize device reminder settings: {err}"
            ))
        })?;
        let policy_serialized = serde_json::to_string(&normalized.policy).map_err(|err| {
            FaroError::Validation(format!("failed to serialize device reminder policy: {err}"))
        })?;
        // Device-local settings must never allocate HLC timestamps or write into sync_ops.
        upsert_meta(tx, DEVICE_REMINDER_SETTINGS_META_KEY, &serialized, now)?;
        upsert_meta(tx, DEVICE_REMINDER_POLICY_META_KEY, &policy_serialized, now)?;
        Ok(normalized)
    }

    pub fn reset_device_reminder_settings(db: &FaroDb) -> Result<DeviceReminderSettings> {
        Self::save_device_reminder_settings(db, &DeviceReminderSettings::default())
    }

    pub fn load_desktop_exe_path(db: &FaroDb) -> Result<Option<String>> {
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

    pub fn save_desktop_exe_path(db: &FaroDb, path: &str) -> Result<String> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Err(FaroError::Validation(
                "desktop_exe_path cannot be empty".into(),
            ));
        }
        if trimmed.contains('\0') {
            return Err(FaroError::Validation(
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

    pub fn path_contains_parent_dir(raw: &str) -> bool {
        if Path::new(raw)
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return true;
        }
        // Also catch mixed '/' and '\' parent-traversal segments across platforms.
        raw.split(['/', '\\']).any(|seg| seg == "..")
    }

    pub fn validate_local_import_path(raw: &str) -> Result<&str> {
        if raw.contains('\0') {
            return Err(FaroError::Validation(
                "local import path cannot contain NUL bytes".into(),
            ));
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(FaroError::Validation(
                "local import path cannot be empty".into(),
            ));
        }
        if trimmed.starts_with("//")
            || trimmed.starts_with(r"\\")
            || trimmed.starts_with("/\\")
            || trimmed.starts_with("\\/")
        {
            return Err(FaroError::Validation(
                "local import path cannot be a UNC or device path".into(),
            ));
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("ftp://")
            || lower.starts_with("file://")
        {
            return Err(FaroError::Validation(
                "local import path must be a local file path, not a URI".into(),
            ));
        }
        if Self::path_contains_parent_dir(trimmed) {
            return Err(FaroError::Validation(
                "local import path cannot contain parent-directory traversal ('..')".into(),
            ));
        }
        Ok(trimmed)
    }

    pub fn validate_custom_sound_filename(name: &str) -> Result<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(FaroError::Validation(
                "custom_sound_file cannot be empty".into(),
            ));
        }
        if trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains('\0')
            || trimmed.contains(':')
            || trimmed.contains("..")
        {
            return Err(FaroError::Validation(format!(
                "invalid custom_sound_file '{trimmed}': must be a single filename without path traversal"
            )));
        }
        let path = Path::new(trimmed);
        let mut components = path.components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(_)), None) => {}
            _ => {
                return Err(FaroError::Validation(format!(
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
            return Err(FaroError::Validation(format!(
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
        return Err(FaroError::Validation(format!(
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
    use crate::error::FaroError;
    use crate::reminders::DeviceReminderPolicyRepo;

    #[test]
    fn preferences_validation_and_sync_ops() {
        let db = FaroDb::open_in_memory().unwrap();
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
                    Err(FaroError::Validation(_))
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
            penalty_enabled: true,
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
        let db = FaroDb::open_in_memory().unwrap();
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
                    Err(FaroError::Validation(_))
                ),
                "expected rejection for filename {bad_name:?}"
            );
        }
        assert_eq!(
            SettingsRepo::validate_custom_sound_filename("my_chime.FLAC").unwrap(),
            "my_chime.FLAC"
        );

        // Local import path validation blocks UNC, Win32 device paths, URIs, NUL, and '..'.
        for bad_path in [
            "",
            "   ",
            r"\\server\share\a.wav",
            r"\\?\C:\a.wav",
            r"\\.\pipe\x",
            "//host/share/a.wav",
            r"/\host\share\a.wav",
            r"\/host/share/a.wav",
            "../a.wav",
            r"sounds\..\a.wav",
            "http://x/a.wav",
            "HTTPS://x/a.wav",
            "ftp://x/a.wav",
            "file:///a.wav",
            "FILE:///C:/a.wav",
            "C:\\sounds\\a.wav\0evil",
        ] {
            assert!(
                matches!(
                    SettingsRepo::validate_local_import_path(bad_path),
                    Err(FaroError::Validation(_))
                ),
                "expected rejection for local import path {bad_path:?}"
            );
        }
        for good_path in [
            r"C:\sounds\bell.wav",
            "  C:/sounds/bell.wav  ",
            "/tmp/bell.wav",
            "sounds/bell.wav",
        ] {
            assert_eq!(
                SettingsRepo::validate_local_import_path(good_path).unwrap(),
                good_path.trim()
            );
        }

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
                Err(FaroError::Validation(_))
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

    #[test]
    fn settings_catalog_covers_all_configurable_fields_with_valid_metadata() {
        let catalog = settings_catalog();
        assert!(!catalog.is_empty());

        let mut seen = HashSet::new();
        for entry in &catalog {
            assert!(!entry.key.trim().is_empty(), "catalog key must be non-empty");
            assert!(
                seen.insert((entry.section.as_str(), entry.key.as_str())),
                "duplicate catalog entry {}.{}",
                entry.section,
                entry.key
            );
            assert!(
                matches!(
                    entry.section.as_str(),
                    "theme" | "local_appearance" | "preferences" | "reminder_settings"
                ),
                "unexpected section {}",
                entry.section
            );
            assert!(
                matches!(entry.group.as_str(), "appearance" | "reminders"),
                "unexpected group {} for {}.{}",
                entry.group,
                entry.section,
                entry.key
            );
            assert!(!entry.label.trim().is_empty(), "empty label for {}", entry.key);
            assert!(
                !entry.description.trim().is_empty(),
                "empty description for {}",
                entry.key
            );
            assert!(
                matches!(
                    entry.platform.as_deref(),
                    None | Some("windows") | Some("android")
                ),
                "unexpected platform {:?} for {}",
                entry.platform,
                entry.key
            );
            match entry.kind {
                SettingsFieldKind::Enum => {
                    assert!(
                        entry.options.len() >= 2,
                        "enum {}.{} must have >= 2 options",
                        entry.section,
                        entry.key
                    );
                    for opt in &entry.options {
                        assert!(!opt.value.trim().is_empty());
                        assert!(!opt.label.trim().is_empty());
                    }
                }
                SettingsFieldKind::Range => {
                    let min = entry.min.expect("range must define min");
                    let max = entry.max.expect("range must define max");
                    let step = entry.step.expect("range must define step");
                    assert!(min < max, "range {}.{} min < max", entry.section, entry.key);
                    assert!(step > 0.0, "range {}.{} step > 0", entry.section, entry.key);
                }
                SettingsFieldKind::Bool | SettingsFieldKind::Text | SettingsFieldKind::StringList => {}
            }
        }

        // Governance cap: <= 5 Common entries per group.
        for group in ["appearance", "reminders"] {
            let common_count = catalog
                .iter()
                .filter(|e| e.group == group && e.level == SettingsLevel::Common)
                .count();
            assert!(
                common_count <= 5,
                "group {group} has {common_count} common entries (must be <= 5)"
            );
        }

        // Ensure complete coverage of all non-secret configurable fields.
        let theme_val = serde_json::to_value(crate::theme::ThemeConfig::default()).unwrap();
        for key in theme_val.as_object().unwrap().keys() {
            if key == "visible_modules" {
                assert!(
                    !seen.contains(&("theme", key.as_str())),
                    "visible_modules must be excluded from UI catalog"
                );
                continue;
            }
            assert!(
                seen.contains(&("theme", key.as_str())),
                "missing theme field '{key}' in settings_catalog"
            );
        }

        let local_val =
            serde_json::to_value(crate::theme::LocalAppearanceConfig::default()).unwrap();
        for key in local_val.as_object().unwrap().keys() {
            if key == "widget_styles" {
                assert!(
                    !seen.contains(&("local_appearance", key.as_str())),
                    "widget_styles must be excluded from settings_catalog"
                );
                continue;
            }
            assert!(
                seen.contains(&("local_appearance", key.as_str())),
                "missing local_appearance field '{key}' in settings_catalog"
            );
        }

        let prefs_val = serde_json::to_value(AppPreferences::default()).unwrap();
        for key in prefs_val.as_object().unwrap().keys() {
            assert!(
                seen.contains(&("preferences", key.as_str())),
                "missing preferences field '{key}' in settings_catalog"
            );
        }

        let rem_val = serde_json::to_value(DeviceReminderSettings::default()).unwrap();
        for key in rem_val.as_object().unwrap().keys() {
            assert!(
                seen.contains(&("reminder_settings", key.as_str())),
                "missing reminder_settings field '{key}' in settings_catalog"
            );
        }
    }
}
