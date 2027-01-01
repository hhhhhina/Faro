import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

export type Priority = "none" | "low" | "medium" | "high";
export type TaskStatus = "todo" | "done" | "deleted";
export type ReminderMode = "soft" | "strong" | "ongoing";
export type DeskCalendarMode = "day" | "month";
export type AnimationLevel = "smooth" | "vivid" | "minimal";
export type CalendarDefaultMode = "day" | "week" | "month";
export type ReminderSoundPreset =
  | "chime_soft"
  | "bell_crisp"
  | "marimba"
  | "zen_bowl"
  | "alarm_pulse"
  | "custom"
  | "silent";
export type Quadrant =
  | "q1_important_urgent"
  | "q2_important_not_urgent"
  | "q3_not_important_urgent"
  | "q4_neither";

export type ResistanceLevel = "l1" | "l2" | "l3";
export type DiagnoseAction =
  | "split_smaller"
  | "move_waiting"
  | "swap_2min"
  | "swap_two_min"
  | "send_to_cold";

export type WishTier = "t1" | "t2" | "t3";
export type WishStatus = "active" | "locked_t3" | "redeemed" | "archived";
export type LootRarity = "common" | "rare" | "epic";
export type BrainDumpStatus = "pending" | "processed" | "dismissed";
export type AiProviderPreset = "deepseek" | "siliconflow" | "ollama" | "custom";

export interface ListFolder {
  id: string;
  name: string;
  sort_order: number;
  is_collapsed: boolean;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface List {
  id: string;
  folder_id: string | null;
  name: string;
  color: string | null;
  icon: string | null;
  sort_order: number;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface ListTree {
  folders: ListFolder[];
  lists: List[];
}

export interface CreateListInput {
  folder_id?: string | null;
  name: string;
  color?: string | null;
  icon?: string | null;
  sort_order?: number;
}

export interface UpdateListInput {
  folder_id?: string | null;
  name?: string;
  color?: string | null;
  icon?: string | null;
  sort_order?: number;
}

export interface Tag {
  id: string;
  name: string;
  color: string | null;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface TagWithCount {
  name: string;
  color: string | null;
  task_count: number;
}

export interface TaskReminder {
  id: string;
  task_id: string;
  offset_minutes: number | null;
  fixed_time: string | null;
  mode: ReminderMode;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface TaskReminderInput {
  offset_minutes?: number | null;
  fixed_time?: string | null;
  mode: ReminderMode;
}

export interface Task {
  id: string;
  parent_task_id: string | null;
  root_task_id: string | null;
  depth: number;
  list_id: string | null;
  title: string;
  notes_md: string;
  priority: Priority;
  status: TaskStatus;
  quadrant_override: Quadrant | null;
  is_all_day: boolean;
  start_date: string | null;
  end_date: string | null;
  start_at: number | null;
  end_at: number | null;
  timezone: string | null;
  recurrence_rule_json: string | null;
  sort_order: number;
  completed_at: number | null;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
  resistance_level?: ResistanceLevel;
  postpone_days?: number;
  ice_broken?: boolean;
  ice_broken_at?: number | null;
  micro_step_0?: string | null;
  prep_draft_md?: string | null;
  waiting_reason?: string | null;
  reminder_message?: string | null;
  reward_points?: number | null;
  estimated_minutes?: number | null;
  failed_at?: number | null;
  completion_outcome?: string | null;
  tags: string[];
  reminders: TaskReminder[];
}

export interface CreateTaskInput {
  title: string;
  parent_task_id?: string | null;
  list_id?: string | null;
  notes_md?: string;
  priority?: Priority;
  quadrant_override?: Quadrant | null;
  is_all_day?: boolean;
  start_date?: string | null;
  end_date?: string | null;
  start_at?: number | null;
  end_at?: number | null;
  timezone?: string | null;
  recurrence_rule_json?: string | null;
  sort_order?: number;
  resistance_level?: ResistanceLevel;
  micro_step_0?: string | null;
  prep_draft_md?: string | null;
  waiting_reason?: string | null;
  reminder_message?: string | null;
  reward_points?: number | null;
  estimated_minutes?: number | null;
  tags?: string[];
  reminders?: TaskReminderInput[];
}

/**
 * Patch payload for `task_update`.
 * - Omit a key (`undefined`): keep the existing value unchanged.
 * - Pass `null` for a nullable field: explicitly clear the field in SQLite.
 */
export interface UpdateTaskInput {
  title?: string;
  parent_task_id?: string | null;
  list_id?: string | null;
  notes_md?: string;
  priority?: Priority;
  quadrant_override?: Quadrant | null;
  is_all_day?: boolean;
  start_date?: string | null;
  end_date?: string | null;
  start_at?: number | null;
  end_at?: number | null;
  timezone?: string | null;
  recurrence_rule_json?: string | null;
  sort_order?: number;
  resistance_level?: ResistanceLevel;
  postpone_days?: number;
  ice_broken?: boolean;
  ice_broken_at?: number | null;
  micro_step_0?: string | null;
  prep_draft_md?: string | null;
  waiting_reason?: string | null;
  reminder_message?: string | null;
  reward_points?: number | null;
  estimated_minutes?: number | null;
  tags?: string[];
  reminders?: TaskReminderInput[];
}

export type TaskView =
  | "inbox"
  | { today: { date: string } }
  | { next7_days: { from_date: string } }
  | "completed"
  | "trash";

export interface TaskFilter {
  view?: TaskView | null;
  list_id?: string | null;
  tag?: string | null;
  priority?: Priority | null;
  parent_task_id?: string | null;
  include_done?: boolean;
  include_deleted?: boolean;
  timezone?: string | null;
}

export type OccurrenceStatus = "todo" | "done" | "skipped";

export interface ProjectedOccurrence {
  task_id: string;
  occurrence_key: string;
  start_date: string;
  start_at: number | null;
  end_at: number | null;
  status: OccurrenceStatus;
  is_virtual: boolean;
}

export interface OccurrenceCompletionResult {
  task_id: string;
  occurrence_key: string;
  status: OccurrenceStatus;
  completed_at: number;
  already_completed: boolean;
  next_start_date: string | null;
  next_start_at: number | null;
  next_end_at: number | null;
}

export interface EisenhowerTaskItem {
  task: Task;
  quadrant: Quadrant;
}

export type HabitSection = "morning" | "afternoon" | "evening" | "anytime";

export type HabitFrequency =
  | "daily"
  | { weekdays: number[] }
  | { times_per_week: number };

export interface Habit {
  id: string;
  name: string;
  section: HabitSection;
  frequency: HabitFrequency;
  target_count: number;
  color: string | null;
  icon: string | null;
  reminder_time: string | null;
  sort_order: number;
  is_archived: boolean;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface CreateHabitInput {
  name: string;
  section: HabitSection;
  frequency: HabitFrequency;
  target_count: number;
  color?: string | null;
  icon?: string | null;
  reminder_time?: string | null;
  sort_order?: number;
}

export interface UpdateHabitInput {
  name?: string;
  section?: HabitSection;
  frequency?: HabitFrequency;
  target_count?: number;
  color?: string | null;
  icon?: string | null;
  reminder_time?: string | null;
  sort_order?: number;
}

export interface HabitStatusItem {
  habit: Habit;
  today_count: number;
  completed: boolean;
  current_streak: number;
}

export type FocusMode = "countdown" | "countup";

export interface FocusSession {
  id: string;
  task_id: string | null;
  title: string;
  mode: FocusMode;
  started_at: number;
  ended_at: number | null;
  duration_sec: number | null;
  note: string | null;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface TaskFocusStat {
  task_id: string | null;
  title: string;
  session_count: number;
  total_duration_sec: number;
}

export interface FocusStats {
  session_count: number;
  total_duration_sec: number;
  countdown_duration_sec: number;
  countup_duration_sec: number;
  by_task: TaskFocusStat[];
}

export interface CalendarRangeData {
  scheduled_items: ProjectedOccurrence[];
  all_day_items: ProjectedOccurrence[];
  focus_sessions: FocusSession[];
  habit_strips: Record<string, HabitStatusItem[]>;
}

export interface BatchUndoEntry {
  batch_id: string;
  source: string;
  summary: string;
  undone_at: number | null;
  created_at: number;
  updated_at: number;
}

export interface UndoSummary {
  batch_id: string;
  source: string;
  summary: string;
  restored_task_count: number;
  restored_occurrence_count: number;
  undone_at: number;
}

export type ColorMode = "light" | "dark" | "system";
export type CornerRadius = "sharp" | "standard" | "rounded";
export type Density = "compact" | "comfortable";
export type GlassStyle = "liquid" | "frosted";
export type AmbientMode = "silk" | "aurora" | "dots" | "minimal";

export interface VisibleModules {
  today: boolean;
  next_7_days: boolean;
  calendar: boolean;
  eisenhower: boolean;
  habits: boolean;
  pomodoro: boolean;
}

export interface ThemePreset {
  id: string;
  name: string;
  color_mode: ColorMode;
  accent_color: string;
  surface_bg: string;
  card_bg: string;
  text_primary: string;
  text_secondary: string;
  corner_radius: CornerRadius;
  density: Density;
}

export interface ThemeConfig {
  preset_id: string;
  color_mode: ColorMode;
  accent_color: string;
  corner_radius: CornerRadius;
  font_scale: number;
  density: Density;
  visible_modules: VisibleModules;
  glass_style?: GlassStyle;
  ambient_mode?: AmbientMode;
}

export interface WidgetStyle {
  opacity: number;
  blur_px: number;
  x: number | null;
  y: number | null;
  width: number | null;
  height: number | null;
  locked: boolean;
}

export type SidebarMode = "expanded" | "collapsed" | "capsule";
export type HomeLayout = "cockpit" | "bubbles";

export type SettingsLevel = "common" | "advanced" | "ai_tuned";
export type SettingsFieldKind = "bool" | "enum" | "range" | "text" | "string_list";

export interface SettingsCatalogOption {
  value: string;
  label: string;
}

export interface SettingsCatalogEntry {
  key: string;
  section: "theme" | "local_appearance" | "preferences" | "reminder_settings";
  label: string;
  description: string;
  group: "appearance" | "reminders";
  level: SettingsLevel;
  kind: SettingsFieldKind;
  options?: SettingsCatalogOption[];
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  platform?: "windows" | "android";
}

export interface LocalAppearanceConfig {
  background_image_path: string | null;
  background_blur_px: number;
  background_dim_opacity: number;
  window_opacity: number;
  widget_styles: Record<string, WidgetStyle>;
  sidebar_mode?: SidebarMode;
  home_layout?: HomeLayout;
  home_bubble_order?: string[];
}

export interface QuickCaptureDraft {
  title: string;
  start_date: string | null;
  end_date: string | null;
  start_at: number | null;
  end_at: number | null;
  is_all_day: boolean;
  priority: Priority;
  tags: string[];
}

export type BackupRestoreMode = "merge" | "replace";

export interface BackupRestoreSummary {
  folders: number;
  lists: number;
  tasks: number;
  habits: number;
  habit_logs: number;
  focus_sessions: number;
  theme_restored: boolean;
}

export interface ImportPreview {
  format: string;
  list_names: string[];
  total_items: number;
  subtask_count: number;
  duplicate_count: number;
  sample_titles: string[];
  warnings: string[];
}

export interface ImportResult {
  imported_lists: number;
  imported_tasks: number;
  imported_subtasks: number;
  skipped_duplicates: number;
  warnings: string[];
}

export type WidgetKind = "capsule" | "quick-capture" | "strong-alert";

export type DeviceReminderPolicy = "all" | "soft_only" | "silent";

export interface WidgetRuntimeInfo {
  kind: string;
  label: string;
  title: string;
  open: boolean;
  locked: boolean;
  opacity: number;
  blur_px: number;
  x: number | null;
  y: number | null;
  width: number;
  height: number;
}

export interface DueReminder {
  fire_key: string;
  task_id: string;
  occurrence_key: string;
  reminder_id: string;
  title: string;
  mode: ReminderMode;
  fire_at_ms: number;
  start_at: number | null;
  start_date: string | null;
  is_all_day: boolean;
  snooze_count: number;
  escalated_strong: boolean;
  reminder_message?: string | null;
  list_name?: string | null;
  priority?: Priority;
  resistance_level?: ResistanceLevel;
  micro_step_0?: string | null;
  rendered_title?: string;
  rendered_body?: string;
}

export interface AppPreferences {
  desk_calendar_mode: DeskCalendarMode;
  animation_level: AnimationLevel;
  reminder_title_template: string;
  reminder_body_template: string;
  reminder_snooze_presets: number[];
  reminder_auto_escalate_on_snooze: boolean;
  default_focus_minutes: number;
  default_break_minutes: number;
  default_icebreaker_minutes: number;
  default_task_priority: Priority;
  default_task_resistance: ResistanceLevel;
  default_task_reminder_mode: ReminderMode;
  default_all_day_reminder_time: string;
  default_task_list_id: string | null;
  sound_effects_enabled: boolean;
  calendar_default_mode: CalendarDefaultMode;
  calendar_show_lunar: boolean;
  penalty_enabled?: boolean;
}

export interface DeviceReminderSettings {
  policy: DeviceReminderPolicy;
  windows_popup_enabled: boolean;
  windows_popup_for_soft: boolean;
  windows_popup_for_strong: boolean;
  windows_system_toast_enabled: boolean;
  windows_system_toast_for_soft: boolean;
  windows_system_toast_for_strong: boolean;
  windows_popup_steal_focus: boolean;
  windows_soft_popup_auto_close_sec: number | null;
  sound_preset: ReminderSoundPreset;
  strong_sound_preset: ReminderSoundPreset;
  sound_volume: number;
  custom_sound_file: string | null;
  custom_sound_name: string | null;
  android_local_alarm_enabled: boolean;
  android_calendar_sync_enabled: boolean;
  android_calendar_id: number | null;
  android_calendar_reminder_minutes: number;
  android_calendar_sync_all_day: boolean;
  android_calendar_sync_horizon_days: number;
}

const SOUND_PRESET_CATALOG_OPTIONS: SettingsCatalogOption[] = [
  { value: "chime_soft", label: "澄屿柔铃" },
  { value: "bell_crisp", label: "清脆风铃" },
  { value: "marimba", label: "木琴节拍" },
  { value: "zen_bowl", label: "静心颂钵" },
  { value: "alarm_pulse", label: "紧迫脉冲" },
  { value: "custom", label: "本地自定义音频" },
  { value: "silent", label: "静音" },
];

export const DEFAULT_SETTINGS_CATALOG: SettingsCatalogEntry[] = [
  {
    key: "preset_id",
    section: "theme",
    label: "主题预设",
    description: "同步应用的基础色板与默认风格预设",
    group: "appearance",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "mist-light", label: "晨雾白" },
      { value: "obsidian-dark", label: "黑曜玻璃" },
      { value: "sky-gray", label: "晴空浅灰" },
      { value: "warm-paper", label: "暖纸护眼" },
      { value: "sage-glass", label: "森绿通透" },
    ],
  },
  {
    key: "color_mode",
    section: "theme",
    label: "明暗模式",
    description: "切换浅色、深色或自动跟随系统外观",
    group: "appearance",
    level: "common",
    kind: "enum",
    options: [
      { value: "system", label: "跟随系统" },
      { value: "light", label: "浅色" },
      { value: "dark", label: "深色" },
    ],
  },
  {
    key: "accent_color",
    section: "theme",
    label: "强调色",
    description: "主按钮、高亮标签与光学折射的主色调（#RRGGBB）",
    group: "appearance",
    level: "common",
    kind: "text",
  },
  {
    key: "glass_style",
    section: "theme",
    label: "玻璃质感",
    description: "选择通透液态玻璃或柔和毛玻璃表面",
    group: "appearance",
    level: "common",
    kind: "enum",
    options: [
      { value: "liquid", label: "液态玻璃" },
      { value: "frosted", label: "柔和毛玻璃" },
    ],
  },
  {
    key: "ambient_mode",
    section: "theme",
    label: "动态氛围背景",
    description: "控制底层 GPU 光影氛围纹理模式",
    group: "appearance",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "silk", label: "丝绸流光" },
      { value: "aurora", label: "极光纱幕" },
      { value: "dots", label: "静谧点阵" },
      { value: "minimal", label: "极简纯色" },
    ],
  },
  {
    key: "corner_radius",
    section: "theme",
    label: "圆角风格",
    description: "调整卡片与输入控件的圆角弧度",
    group: "appearance",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "sharp", label: "利落" },
      { value: "standard", label: "标准" },
      { value: "rounded", label: "圆润" },
    ],
  },
  {
    key: "density",
    section: "theme",
    label: "界面密度",
    description: "切换紧凑信息密度或舒展留白间距",
    group: "appearance",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "compact", label: "紧凑" },
      { value: "comfortable", label: "舒展" },
    ],
  },
  {
    key: "font_scale",
    section: "theme",
    label: "内容字号缩放",
    description: "仅缩放任务正文与阅读文字，保持按钮与框架稳定",
    group: "appearance",
    level: "advanced",
    kind: "range",
    min: 0.85,
    max: 1.35,
    step: 0.05,
    unit: "×",
  },
  {
    key: "background_image_path",
    section: "local_appearance",
    label: "本机壁纸路径",
    description: "仅本机生效的背景图片路径或安全图片 Data URI",
    group: "appearance",
    level: "advanced",
    kind: "text",
  },
  {
    key: "background_blur_px",
    section: "local_appearance",
    label: "背景模糊半径",
    description: "调整玻璃面板后方的模糊强度",
    group: "appearance",
    level: "advanced",
    kind: "range",
    min: 0,
    max: 100,
    step: 1,
    unit: "px",
  },
  {
    key: "background_dim_opacity",
    section: "local_appearance",
    label: "壁纸暗色遮罩",
    description: "在壁纸上方叠加遮罩以提升前景文字可读性",
    group: "appearance",
    level: "advanced",
    kind: "range",
    min: 0,
    max: 1,
    step: 0.01,
  },
  {
    key: "window_opacity",
    section: "local_appearance",
    label: "窗口不透明度",
    description: "控制主窗口表层的整体通透度（仅本机）",
    group: "appearance",
    level: "advanced",
    kind: "range",
    min: 0.35,
    max: 1,
    step: 0.01,
  },
  {
    key: "sidebar_mode",
    section: "local_appearance",
    label: "侧边栏形态",
    description: "选择桌面端展开、贴边收缩或悬浮胶囊导航",
    group: "appearance",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "expanded", label: "展开" },
      { value: "collapsed", label: "收缩" },
      { value: "capsule", label: "胶囊悬浮" },
    ],
  },
  {
    key: "home_layout",
    section: "local_appearance",
    label: "今天主页布局",
    description: "切换驾驶舱列表或气泡画布布局（仅本机）",
    group: "appearance",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "cockpit", label: "驾驶舱" },
      { value: "bubbles", label: "气泡画布" },
    ],
  },
  {
    key: "home_bubble_order",
    section: "local_appearance",
    label: "气泡排列顺序",
    description: "自定义气泡画布的项目顺序（逗号分隔，最多 20 项，仅本机）",
    group: "appearance",
    level: "ai_tuned",
    kind: "string_list",
  },
  {
    key: "animation_level",
    section: "preferences",
    label: "动效强度",
    description: "调节页面切换、翻页与弹层的弹簧动效强度",
    group: "appearance",
    level: "common",
    kind: "enum",
    options: [
      { value: "smooth", label: "丝滑流畅" },
      { value: "vivid", label: "炫酷景深" },
      { value: "minimal", label: "极简轻动效" },
    ],
  },
  {
    key: "desk_calendar_mode",
    section: "preferences",
    label: "台历卡默认形态",
    description: "在今天视图台历卡片中默认展示单日大数字或月历",
    group: "appearance",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "day", label: "大数字（一页一天）" },
      { value: "month", label: "小数字（一页一月）" },
    ],
  },
  {
    key: "calendar_default_mode",
    section: "preferences",
    label: "日历默认视图",
    description: "打开日历页时默认进入日、周或月视图",
    group: "appearance",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "day", label: "日视图" },
      { value: "week", label: "周视图" },
      { value: "month", label: "月视图" },
    ],
  },
  {
    key: "calendar_show_lunar",
    section: "preferences",
    label: "显示农历信息",
    description: "在台历卡与日历网格中显示农历日期与节气",
    group: "appearance",
    level: "advanced",
    kind: "bool",
  },
  {
    key: "sound_effects_enabled",
    section: "preferences",
    label: "界面反馈音效",
    description: "启用完成任务、奖励掉落等轻柔音效",
    group: "reminders",
    level: "advanced",
    kind: "bool",
  },
  {
    key: "reminder_snooze_presets",
    section: "preferences",
    label: "稍后提醒预设",
    description: "自定义稍后菜单中的分钟选项（逗号分隔，1–6 项）",
    group: "reminders",
    level: "advanced",
    kind: "string_list",
    unit: "分钟",
  },
  {
    key: "reminder_auto_escalate_on_snooze",
    section: "preferences",
    label: "推迟后自动升级强提醒",
    description: "轻提醒被推迟后，下次到点自动升级为强提醒",
    group: "reminders",
    level: "advanced",
    kind: "bool",
  },
  {
    key: "reminder_title_template",
    section: "preferences",
    label: "提醒标题模板",
    description: "支持 {{任务名}} {{时间}} {{日期}} {{清单}} {{优先级}} 等变量",
    group: "reminders",
    level: "ai_tuned",
    kind: "text",
  },
  {
    key: "reminder_body_template",
    section: "preferences",
    label: "提醒正文模板",
    description: "支持 {{自定义语}} {{第0步}} {{抗拒度}} {{日期}} {{时间}} 等变量",
    group: "reminders",
    level: "ai_tuned",
    kind: "text",
  },
  {
    key: "default_focus_minutes",
    section: "preferences",
    label: "默认专注时长",
    description: "发起番茄专注或从提醒开跑时的默认分钟数",
    group: "reminders",
    level: "advanced",
    kind: "range",
    min: 5,
    max: 180,
    step: 1,
    unit: "分钟",
  },
  {
    key: "default_break_minutes",
    section: "preferences",
    label: "默认短休时长",
    description: "每轮专注结束后的默认休息分钟数",
    group: "reminders",
    level: "advanced",
    kind: "range",
    min: 1,
    max: 60,
    step: 1,
    unit: "分钟",
  },
  {
    key: "default_icebreaker_minutes",
    section: "preferences",
    label: "默认破冰时长",
    description: "单步破冰隧道与“先试几分钟”按钮的默认时长",
    group: "reminders",
    level: "advanced",
    kind: "range",
    min: 1,
    max: 30,
    step: 1,
    unit: "分钟",
  },
  {
    key: "default_task_priority",
    section: "preferences",
    label: "新任务默认优先级",
    description: "未手动指定或未通过自然语言识别时采用的优先级",
    group: "reminders",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "none", label: "无" },
      { value: "low", label: "低" },
      { value: "medium", label: "中" },
      { value: "high", label: "高" },
    ],
  },
  {
    key: "default_task_resistance",
    section: "preferences",
    label: "新任务默认抗拒度",
    description: "用于任务起步难度与奖励系数计算",
    group: "reminders",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "l1", label: "L1 顺手" },
      { value: "l2", label: "L2 精英" },
      { value: "l3", label: "L3 Boss" },
    ],
  },
  {
    key: "default_task_reminder_mode",
    section: "preferences",
    label: "新任务默认提醒模式",
    description: "新增提醒时默认选用的强度等级",
    group: "reminders",
    level: "advanced",
    kind: "enum",
    options: [
      { value: "soft", label: "轻提醒" },
      { value: "strong", label: "强提醒" },
      { value: "ongoing", label: "常驻" },
    ],
  },
  {
    key: "default_all_day_reminder_time",
    section: "preferences",
    label: "全天任务默认提醒时刻",
    description: "24 小时制 HH:MM（例如 09:00）",
    group: "reminders",
    level: "advanced",
    kind: "text",
  },
  {
    key: "default_task_list_id",
    section: "preferences",
    label: "新任务默认清单 ID",
    description: "留空时默认归入收集箱（无清单）",
    group: "reminders",
    level: "advanced",
    kind: "text",
  },
  {
    key: "policy",
    section: "reminder_settings",
    label: "本机提醒策略",
    description: "控制本设备接收全部提醒、仅轻提醒或静音",
    group: "reminders",
    level: "common",
    kind: "enum",
    options: [
      { value: "all", label: "全部提醒" },
      { value: "soft_only", label: "仅轻提醒" },
      { value: "silent", label: "静音" },
    ],
  },
  {
    key: "sound_preset",
    section: "reminder_settings",
    label: "轻提醒提示音",
    description: "选择内置柔和音色、自定义音频或静音",
    group: "reminders",
    level: "common",
    kind: "enum",
    options: SOUND_PRESET_CATALOG_OPTIONS,
  },
  {
    key: "sound_volume",
    section: "reminder_settings",
    label: "提示音音量",
    description: "控制本机提醒与试听音量（0%–100%）",
    group: "reminders",
    level: "common",
    kind: "range",
    min: 0,
    max: 1,
    step: 0.05,
  },
  {
    key: "strong_sound_preset",
    section: "reminder_settings",
    label: "强提醒提示音",
    description: "强提醒与升级闹钟使用的提示音",
    group: "reminders",
    level: "advanced",
    kind: "enum",
    options: SOUND_PRESET_CATALOG_OPTIONS,
  },
  {
    key: "custom_sound_file",
    section: "reminder_settings",
    label: "自定义音频文件名",
    description: "由本机音频导入管理的单段文件名",
    group: "reminders",
    level: "ai_tuned",
    kind: "text",
  },
  {
    key: "custom_sound_name",
    section: "reminder_settings",
    label: "自定义音频显示名",
    description: "界面中展示的自定义提示音名称",
    group: "reminders",
    level: "ai_tuned",
    kind: "text",
  },
  {
    key: "windows_popup_enabled",
    section: "reminder_settings",
    label: "桌面右下角卡片总开关",
    description: "开启后允许弹出 Faro 玻璃提醒卡片",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "windows",
  },
  {
    key: "windows_popup_for_soft",
    section: "reminder_settings",
    label: "轻提醒使用卡片",
    description: "轻提醒到点时弹出右下角玻璃卡片",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "windows",
  },
  {
    key: "windows_popup_for_strong",
    section: "reminder_settings",
    label: "强提醒使用卡片",
    description: "强提醒到点时弹出右下角玻璃卡片",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "windows",
  },
  {
    key: "windows_system_toast_enabled",
    section: "reminder_settings",
    label: "Windows 系统通知总开关",
    description: "开启后允许发送系统通知中心横幅",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "windows",
  },
  {
    key: "windows_system_toast_for_soft",
    section: "reminder_settings",
    label: "轻提醒发送系统通知",
    description: "轻提醒到点时写入 Windows 通知中心",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "windows",
  },
  {
    key: "windows_system_toast_for_strong",
    section: "reminder_settings",
    label: "强提醒发送系统通知",
    description: "强提醒到点时同时写入 Windows 通知中心",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "windows",
  },
  {
    key: "windows_popup_steal_focus",
    section: "reminder_settings",
    label: "弹窗自动抢占焦点",
    description: "默认关闭以免打断当前键盘输入",
    group: "reminders",
    level: "ai_tuned",
    kind: "bool",
    platform: "windows",
  },
  {
    key: "windows_soft_popup_auto_close_sec",
    section: "reminder_settings",
    label: "轻提醒自动关闭秒数",
    description: "设为 0 表示不自动关闭；否则为 5–300 秒",
    group: "reminders",
    level: "ai_tuned",
    kind: "range",
    min: 0,
    max: 300,
    step: 5,
    unit: "秒",
    platform: "windows",
  },
  {
    key: "android_local_alarm_enabled",
    section: "reminder_settings",
    label: "Android 本地精确闹钟",
    description: "使用应用本地闹钟与锁屏全屏提醒卡片",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "android",
  },
  {
    key: "android_calendar_sync_enabled",
    section: "reminder_settings",
    label: "同步到系统日历",
    description: "将任务镜像写入手机系统日历以接管提醒",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "android",
  },
  {
    key: "android_calendar_id",
    section: "reminder_settings",
    label: "目标系统日历 ID",
    description: "留空自动选择手机主日历",
    group: "reminders",
    level: "advanced",
    kind: "text",
    platform: "android",
  },
  {
    key: "android_calendar_reminder_minutes",
    section: "reminder_settings",
    label: "系统日历提前提醒",
    description: "写入系统日历事件时默认提前多少分钟提醒",
    group: "reminders",
    level: "advanced",
    kind: "range",
    min: 0,
    max: 1440,
    step: 5,
    unit: "分钟",
    platform: "android",
  },
  {
    key: "android_calendar_sync_all_day",
    section: "reminder_settings",
    label: "系统日历同步全天任务",
    description: "开启后将全天日程也写入所选系统日历",
    group: "reminders",
    level: "advanced",
    kind: "bool",
    platform: "android",
  },
  {
    key: "android_calendar_sync_horizon_days",
    section: "reminder_settings",
    label: "系统日历同步跨度",
    description: "向前同步多少天内的日程到系统日历",
    group: "reminders",
    level: "advanced",
    kind: "range",
    min: 7,
    max: 90,
    step: 1,
    unit: "天",
    platform: "android",
  },
];

export const DEFAULT_APP_PREFERENCES: AppPreferences = {
  desk_calendar_mode: "day",
  animation_level: "smooth",
  reminder_title_template: "Faro 提醒 · {{任务名}}",
  reminder_body_template: "{{自定义语}}",
  reminder_snooze_presets: [10, 20, 30, 60],
  reminder_auto_escalate_on_snooze: true,
  default_focus_minutes: 25,
  default_break_minutes: 5,
  default_icebreaker_minutes: 5,
  default_task_priority: "none",
  default_task_resistance: "l1",
  default_task_reminder_mode: "soft",
  default_all_day_reminder_time: "09:00",
  default_task_list_id: null,
  sound_effects_enabled: true,
  calendar_default_mode: "week",
  calendar_show_lunar: true,
};

export const DEFAULT_DEVICE_REMINDER_SETTINGS: DeviceReminderSettings = {
  policy: "all",
  windows_popup_enabled: true,
  windows_popup_for_soft: true,
  windows_popup_for_strong: true,
  windows_system_toast_enabled: true,
  windows_system_toast_for_soft: true,
  windows_system_toast_for_strong: false,
  windows_popup_steal_focus: false,
  windows_soft_popup_auto_close_sec: null,
  sound_preset: "chime_soft",
  strong_sound_preset: "alarm_pulse",
  sound_volume: 0.8,
  custom_sound_file: null,
  custom_sound_name: null,
  android_local_alarm_enabled: true,
  android_calendar_sync_enabled: false,
  android_calendar_id: null,
  android_calendar_reminder_minutes: 10,
  android_calendar_sync_all_day: true,
  android_calendar_sync_horizon_days: 30,
};

export interface FocusRuntimeSnapshot {
  active_session_id: string | null;
  task_id: string | null;
  title: string;
  mode: FocusMode;
  phase: string;
  target_minutes: number;
  started_at_ms: number | null;
  is_running: boolean;
  updated_at_ms: number;
  break_kind?: string | null;
  break_target_minutes?: number | null;
}

export interface PairedDevice {
  device_id: string;
  device_name: string;
  platform: string;
  paired_at: number;
  last_seen_at: number | null;
  last_sync_seq: number;
  revoked_at: number | null;
}

export interface PairingSessionPublic {
  session_id: string;
  code_6: string;
  host_device_id: string;
  host_name: string;
  host_addresses: string[];
  port: number;
  expires_at_ms: number;
  qr_payload: string;
  qr_svg: string;
  qr_ascii: string;
}

export interface LanSyncStatus {
  running: boolean;
  port: number;
  host_addresses: string[];
  mdns_service: string;
  mdns_active: boolean;
  connected_ws_devices: string[];
  active_pairing: PairingSessionPublic | null;
}

export interface WebDavPublicConfig {
  enabled: boolean;
  base_url: string;
  username: string;
  has_password: boolean;
  remote_root: string;
  auto_sync_interval_sec: number;
  last_sync_at: number | null;
  last_error: string | null;
}

export interface WebDavConfigInput {
  enabled: boolean;
  base_url: string;
  username: string;
  password?: string | null;
  clear_password?: boolean;
  remote_root: string;
  auto_sync_interval_sec: number;
}

export interface WebDavSyncSummary {
  uploaded_ops: number;
  downloaded_chunks: number;
  applied_ops: number;
  skipped_duplicates: number;
  manifest_retries: number;
  synced_at_ms: number;
}

export interface DesktopSyncStatus {
  device_id: string;
  vault_fingerprint: string;
  latest_seq: number;
  lan: LanSyncStatus;
  paired_devices: PairedDevice[];
  webdav: WebDavPublicConfig;
}

export interface LanClientStatus {
  paired: boolean;
  host_device_id: string | null;
  host_addr: string | null;
}

export interface LanPairResult {
  paired: boolean;
  host_device_id: string;
  host_addr: string;
  applied_ops: number;
}

export interface LanClientSyncResult {
  paired: boolean;
  pushed_ops: number;
  pulled_ops: number;
  applied_ops: number;
  latest_host_seq: number;
}

export interface Wish {
  id: string;
  tier: WishTier;
  title: string;
  cost: number;
  status: WishStatus;
  action_url: string | null;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface CreateWishInput {
  tier: WishTier;
  title: string;
  cost: number;
  action_url?: string | null;
}

export interface UpdateWishInput {
  tier?: WishTier;
  title?: string;
  cost?: number;
  status?: WishStatus;
  action_url?: string | null;
}

export interface LedgerEntry {
  id: string;
  task_id: string | null;
  wish_id: string | null;
  kind: string;
  rarity: LootRarity;
  spend_delta: number;
  dream_delta: number;
  pending_hold: number;
  note: string | null;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface EconomySummary {
  spend_balance: number;
  dream_balance: number;
  pending_hold_balance: number;
  wip_open_count: number;
  wip_overloaded: boolean;
  today_combo_count: number;
  today_l1_quick_count: number;
  locked_t3_wish: Wish | null;
  t3_progress_pct: number;
}

export interface LootDropResult {
  entry: LedgerEntry;
  released_entry: LedgerEntry | null;
  rarity: LootRarity;
  spend_awarded: number;
  dream_awarded: number;
  held_in_bag: number;
  released_from_bag: number;
  combo_count: number;
  wip_overloaded: boolean;
  is_late?: boolean;
  penalty_applied?: boolean;
  summary: EconomySummary;
}

export interface TaskFailureResult {
  entry: LedgerEntry;
  penalty_applied: number;
  penalty_enabled: boolean;
  occurrence_key: string | null;
  summary: EconomySummary;
}

export interface WishRedeemResult {
  wish: Wish;
  entry: LedgerEntry;
  summary: EconomySummary;
}

export interface AgentMemory {
  id: string;
  topic: string;
  summary: string;
  source_agent: string;
  muted: boolean;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface MemoryUpdateInput {
  topic?: string;
  summary?: string;
  muted?: boolean;
}

export interface BrainDumpItem {
  id: string;
  raw_text: string;
  source: string;
  status: BrainDumpStatus;
  result_task_ids: string[];
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
}

export interface BrainDumpResolveResult {
  dump: BrainDumpItem;
  tasks: Task[];
  batch_id: string | null;
  already_processed: boolean;
}

export interface ObjectiveFacts {
  avg_focus_minutes_per_session: number;
  total_focus_minutes_7d: number;
  completed_tasks_7d: number;
  top_postponed_tags: Array<[string, number]>;
  peak_icebreaker_hour: number | null;
  resistance_distribution_7d: { l1: number; l2: number; l3: number };
}

export interface BriefTaskItem {
  id: string;
  title: string;
  priority: Priority;
  resistance_level?: ResistanceLevel;
  postpone_days?: number;
  ice_broken?: boolean;
  start_date: string | null;
  micro_step_0?: string | null;
  has_prep_draft?: boolean;
  waiting_reason?: string | null;
  tags: string[];
}

export interface FocusBrief {
  date: string;
  brief_text: string;
  focus_tasks: BriefTaskItem[];
  stuck_tasks: BriefTaskItem[];
  pending_dumps_count: number;
  pending_dumps: BrainDumpItem[];
  pending_requests?: number;
  pending_proposals?: number;
  facts: ObjectiveFacts;
  active_memories: AgentMemory[];
  economy: EconomySummary;
}

export type AiWritePolicy = "auto" | "approve";

export interface AiLastSeen {
  agent_name: string;
  seen_at: number;
  calls_today: number;
  day_key: string;
}

export type AiRequestKind = "dump" | "request";

export type AiRequestStatus =
  | "pending"
  | "claimed"
  | "done"
  | "rejected"
  | "cancelled"
  | "processed"
  | "dismissed";

export interface AiRequest {
  id: string;
  text: string;
  source: string;
  kind: AiRequestKind;
  status: AiRequestStatus;
  context_json: Record<string, unknown> | null;
  result_summary: string | null;
  batch_id: string | null;
  created_at: number;
  claimed_at: number | null;
  done_at: number | null;
  updated_at: number;
}

export type AiProposalStatus =
  | "pending"
  | "applying"
  | "accepted"
  | "rejected"
  | "stale";

export interface AiProposal {
  id: string;
  request_id: string | null;
  tool: string;
  args: Record<string, unknown>;
  summary: string;
  status: AiProposalStatus;
  stale_reason: string | null;
  created_at: number;
  decided_at: number | null;
  batch_id: string | null;
}

export interface AiHubStatus {
  write_policy: AiWritePolicy;
  last_seen: AiLastSeen | null;
  pending_requests: number;
  pending_proposals: number;
  tool_count: number;
}

export interface AiProposalAcceptOutcome {
  proposal: AiProposal;
  applied: boolean;
  mutated: boolean;
  sync_changed: boolean;
  appearance_changed: boolean;
  reminders_changed: boolean;
  result: Record<string, unknown> | null;
}

export interface AiAcceptAllOutcome {
  accepted: number;
  stale: number;
  outcomes: AiProposalAcceptOutcome[];
}

const FALLBACK_AI_HUB_STATE: {
  policy: AiWritePolicy;
  lastSeen: AiLastSeen | null;
  requests: AiRequest[];
  proposals: AiProposal[];
  activity: BatchUndoEntry[];
  nextId: number;
} = {
  policy: "auto",
  lastSeen: null,
  requests: [],
  proposals: [],
  activity: [],
  nextId: 1,
};

function buildFallbackAiHubStatus(): AiHubStatus {
  return {
    write_policy: FALLBACK_AI_HUB_STATE.policy,
    last_seen: FALLBACK_AI_HUB_STATE.lastSeen,
    pending_requests: FALLBACK_AI_HUB_STATE.requests.filter(
      (r) => r.kind === "request" && r.status === "pending",
    ).length,
    pending_proposals: FALLBACK_AI_HUB_STATE.proposals.filter(
      (p) => p.status === "pending",
    ).length,
    tool_count: 40,
  };
}

export interface McpPublicConfig {
  enabled: boolean;
  has_read_token: boolean;
  has_read_write_token: boolean;
  read_token_masked: string;
  read_write_token_masked: string;
  read_token: string | null;
  read_write_token: string | null;
  webhook_url: string | null;
}

export interface McpConfigSaveInput {
  enabled: boolean;
  rotateReadToken?: boolean;
  rotateReadWriteToken?: boolean;
  webhookUrl?: string | null;
}

export interface AiProviderPublicConfig {
  enabled: boolean;
  preset: AiProviderPreset;
  base_url: string;
  model: string;
  has_api_key: boolean;
}

export interface AiProviderSaveInput {
  enabled: boolean;
  preset: AiProviderPreset;
  baseUrl: string;
  model: string;
  apiKey?: string;
  clearApiKey?: boolean;
}

export interface AiScoutResult {
  micro_step_0: string;
  prep_draft_md: string;
  suggested_resistance: ResistanceLevel;
  used_ai: boolean;
}

export interface AiDumpCandidate {
  title: string;
  resistance_level: ResistanceLevel;
  start_date: string | null;
  tags: string[];
  micro_step_0: string | null;
}

export type MonthlyMode =
  | { day_of_month: number }
  | { nth_weekday: { nth: number; weekday: number } };

export type RecurrenceRule =
  | { type: "daily"; interval: number }
  | { type: "weekly"; interval: number; weekdays: number[] }
  | { type: "monthly"; interval: number; mode: MonthlyMode }
  | { type: "yearly"; interval: number; month: number; day: number }
  | {
      type: "lunar_yearly";
      month: number;
      day: number;
      repeat_leap_month: boolean;
      clamp_short_month: boolean;
    }
  | { type: "lunar_monthly"; day: number; clamp_short_month: boolean }
  | { type: "cn_workday" }
  | { type: "cn_holiday" }
  | { type: "after_completion"; interval_days: number };

function stripUndefined<T extends object>(obj: T): T {
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(obj)) {
    if (value !== undefined) {
      out[key] = value;
    }
  }
  return out as T;
}

/** Preserves explicit `null` (clear field) while stripping `undefined` (leave unchanged). */
export function buildTaskUpdatePatch(patch: UpdateTaskInput): UpdateTaskInput {
  return stripUndefined(patch);
}

/** Builds a normalized CreateTaskInput with Rust-required non-optional defaults filled in. */
export function buildCreateTaskInput(input: CreateTaskInput): Required<Pick<CreateTaskInput, "title" | "notes_md" | "priority" | "is_all_day" | "sort_order" | "tags" | "reminders">> & CreateTaskInput {
  return {
    ...input,
    notes_md: input.notes_md ?? "",
    priority: input.priority ?? "none",
    is_all_day: input.is_all_day ?? true,
    sort_order: input.sort_order ?? 0,
    tags: input.tags ?? [],
    reminders: input.reminders ?? [],
  };
}

/** Builds a normalized TaskFilter with Rust-required boolean defaults filled in. */
export function normalizeTaskFilter(filter: TaskFilter = {}): TaskFilter {
  return {
    view: filter.view ?? null,
    list_id: filter.list_id ?? null,
    tag: filter.tag ?? null,
    priority: filter.priority ?? null,
    parent_task_id: filter.parent_task_id ?? null,
    include_done: filter.include_done ?? false,
    include_deleted: filter.include_deleted ?? false,
    timezone: filter.timezone ?? null,
  };
}

export const createTaskFilter = {
  inbox: (timezone?: string): TaskFilter =>
    normalizeTaskFilter({ view: "inbox", timezone: timezone ?? null }),
  today: (date: string, timezone?: string): TaskFilter =>
    normalizeTaskFilter({ view: { today: { date } }, timezone: timezone ?? null }),
  next7Days: (fromDate: string, timezone?: string): TaskFilter =>
    normalizeTaskFilter({
      view: { next7_days: { from_date: fromDate } },
      timezone: timezone ?? null,
    }),
  list: (listId: string, timezone?: string): TaskFilter =>
    normalizeTaskFilter({ list_id: listId, timezone: timezone ?? null }),
  tag: (tag: string, timezone?: string): TaskFilter =>
    normalizeTaskFilter({ tag, timezone: timezone ?? null }),
  completed: (timezone?: string): TaskFilter =>
    normalizeTaskFilter({
      view: "completed",
      include_done: true,
      timezone: timezone ?? null,
    }),
  trash: (timezone?: string): TaskFilter =>
    normalizeTaskFilter({
      view: "trash",
      include_deleted: true,
      timezone: timezone ?? null,
    }),
};

export function hasTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    "__TAURI_INTERNALS__" in (window as unknown as Record<string, unknown>)
  );
}

export async function onDataChanged(callback: () => void): Promise<() => void> {
  if (!hasTauriRuntime()) {
    return () => {};
  }
  const unlisten: UnlistenFn = await listen("faro://data-changed", () => {
    callback();
  });
  return () => {
    unlisten();
  };
}

export async function onFocusSync(
  callback: (snapshot: FocusRuntimeSnapshot) => void,
): Promise<() => void> {
  if (!hasTauriRuntime()) {
    return () => {};
  }
  const unlisten: UnlistenFn = await listen<FocusRuntimeSnapshot>(
    "faro://focus-sync",
    (event) => {
      callback(event.payload);
    },
  );
  return () => {
    unlisten();
  };
}

export async function onStrongAlert(
  callback: (reminder: DueReminder) => void,
): Promise<() => void> {
  if (!hasTauriRuntime()) {
    return () => {};
  }
  const unlisten: UnlistenFn = await listen<DueReminder>(
    "faro://strong-alert",
    (event) => {
      callback(event.payload);
    },
  );
  return () => {
    unlisten();
  };
}

export async function onWidgetStyleChanged(
  callback: (kind: string) => void,
): Promise<() => void> {
  if (!hasTauriRuntime()) {
    return () => {};
  }
  const unlisten: UnlistenFn = await listen<string>(
    "faro://widget-style-changed",
    (event) => {
      callback(event.payload);
    },
  );
  return () => {
    unlisten();
  };
}

export async function onNavBack(callback: () => void): Promise<() => void> {
  if (!hasTauriRuntime()) {
    return () => {};
  }
  const unlisten: UnlistenFn = await listen("faro://nav-back", () => {
    callback();
  });
  return () => {
    unlisten();
  };
}

export async function onNavForward(callback: () => void): Promise<() => void> {
  if (!hasTauriRuntime()) {
    return () => {};
  }
  const unlisten: UnlistenFn = await listen("faro://nav-forward", () => {
    callback();
  });
  return () => {
    unlisten();
  };
}

export const windowControls = {
  async minimize(): Promise<void> {
    if (!hasTauriRuntime()) return;
    await getCurrentWindow().minimize();
  },
  async toggleMaximize(): Promise<void> {
    if (!hasTauriRuntime()) return;
    await getCurrentWindow().toggleMaximize();
  },
  async close(): Promise<void> {
    if (!hasTauriRuntime()) return;
    await getCurrentWindow().close();
  },
};

const PREFS_STORAGE_KEY = "faro:app-preferences";
const REMINDER_SETTINGS_STORAGE_KEY = "faro:device-reminder-settings";
const CUSTOM_SOUND_STORAGE_KEY = "faro:custom-reminder-sound";
const fallbackMemoryStore = new Map<string, string>();

const SOUND_MIME_BY_EXT: Record<string, string> = {
  mp3: "audio/mpeg",
  wav: "audio/wav",
  ogg: "audio/ogg",
  m4a: "audio/mp4",
  flac: "audio/flac",
};

function readFallbackStorage(key: string): string | null {
  if (typeof window !== "undefined") {
    try {
      const storage = window.localStorage;
      if (storage && typeof storage.getItem === "function") {
        return storage.getItem(key);
      }
    } catch {
      // Fall through to in-memory store.
    }
  }
  return fallbackMemoryStore.get(key) ?? null;
}

function writeFallbackStorage(key: string, value: string | null): void {
  if (typeof window !== "undefined") {
    try {
      const storage = window.localStorage;
      if (
        storage &&
        typeof storage.setItem === "function" &&
        typeof storage.removeItem === "function"
      ) {
        if (value === null) {
          storage.removeItem(key);
        } else {
          storage.setItem(key, value);
        }
        return;
      }
    } catch {
      // Fall through to in-memory store.
    }
  }
  if (value === null) {
    fallbackMemoryStore.delete(key);
  } else {
    fallbackMemoryStore.set(key, value);
  }
}

function readFallbackPreferences(): AppPreferences {
  const raw = readFallbackStorage(PREFS_STORAGE_KEY);
  if (raw) {
    try {
      const parsed = JSON.parse(raw) as Partial<AppPreferences>;
      return {
        ...DEFAULT_APP_PREFERENCES,
        ...parsed,
        reminder_snooze_presets: Array.isArray(parsed.reminder_snooze_presets)
          ? [...parsed.reminder_snooze_presets]
          : [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
      };
    } catch {
      // Ignore corrupt preview data.
    }
  }
  return {
    ...DEFAULT_APP_PREFERENCES,
    reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
  };
}

function readFallbackReminderSettings(): DeviceReminderSettings {
  const raw = readFallbackStorage(REMINDER_SETTINGS_STORAGE_KEY);
  if (raw) {
    try {
      const parsed = JSON.parse(raw) as Partial<DeviceReminderSettings>;
      const vol = typeof parsed.sound_volume === "number" ? parsed.sound_volume : 0.8;
      return {
        ...DEFAULT_DEVICE_REMINDER_SETTINGS,
        ...parsed,
        sound_volume: Number.isFinite(vol) ? Math.min(1, Math.max(0, vol)) : 0.8,
      };
    } catch {
      // Ignore corrupt preview data.
    }
  }
  return { ...DEFAULT_DEVICE_REMINDER_SETTINGS };
}

function soundMimeForFilename(filename: string): string {
  const dotIdx = filename.lastIndexOf(".");
  const ext = dotIdx >= 0 ? filename.slice(dotIdx + 1).toLowerCase() : "";
  return SOUND_MIME_BY_EXT[ext] ?? "application/octet-stream";
}

export const api = {
  listsAll: (): Promise<ListTree> => invoke<ListTree>("lists_all"),
  listCreate: (input: CreateListInput): Promise<List> =>
    invoke<List>("list_create", {
      input: {
        folder_id: input.folder_id ?? null,
        name: input.name,
        color: input.color ?? null,
        icon: input.icon ?? null,
        sort_order: input.sort_order ?? 0,
      },
    }),
  listUpdate: (id: string, input: UpdateListInput): Promise<List> =>
    invoke<List>("list_update", { id, input: stripUndefined(input) }),
  listDelete: (id: string): Promise<void> => invoke<void>("list_delete", { id }),
  tagsList: (): Promise<TagWithCount[]> => invoke<TagWithCount[]>("tags_list"),

  tasksList: (filter: TaskFilter): Promise<Task[]> =>
    invoke<Task[]>("tasks_list", { filter: normalizeTaskFilter(filter) }),
  taskGet: (id: string): Promise<Task | null> =>
    invoke<Task | null>("task_get", { id }),
  taskCreate: (input: CreateTaskInput): Promise<Task> =>
    invoke<Task>("task_create", { input: buildCreateTaskInput(input) }),
  taskUpdate: (id: string, input: UpdateTaskInput): Promise<Task> =>
    invoke<Task>("task_update", { id, input: buildTaskUpdatePatch(input) }),
  taskComplete: (id: string): Promise<Task> =>
    invoke<Task>("task_complete", { id }),
  taskUncomplete: (id: string): Promise<Task> =>
    invoke<Task>("task_uncomplete", { id }),
  taskDelete: (id: string): Promise<void> => invoke<void>("task_delete", { id }),
  taskRestore: (id: string): Promise<void> => invoke<void>("task_restore", { id }),

  occurrenceComplete: (
    taskId: string,
    occurrenceKey?: string | null,
    completedAtMs?: number | null,
    tz?: string | null,
  ): Promise<OccurrenceCompletionResult> =>
    invoke<OccurrenceCompletionResult>("occurrence_complete", {
      taskId,
      occurrenceKey: occurrenceKey ?? null,
      completedAtMs: completedAtMs ?? null,
      tz: tz ?? null,
    }),
  occurrenceSkip: (taskId: string, occurrenceKey: string): Promise<void> =>
    invoke<void>("occurrence_skip", { taskId, occurrenceKey }),
  occurrenceOverride: (
    taskId: string,
    occurrenceKey: string,
    newStartAt?: number | null,
    newEndAt?: number | null,
    newStartDate?: string | null,
  ): Promise<void> =>
    invoke<void>("occurrence_override", {
      taskId,
      occurrenceKey,
      newStartAt: newStartAt ?? null,
      newEndAt: newEndAt ?? null,
      newStartDate: newStartDate ?? null,
    }),

  calendarRange: (from: string, to: string, tz: string): Promise<CalendarRangeData> =>
    invoke<CalendarRangeData>("calendar_range", { from, to, tz }),
  eisenhowerList: (
    nowMs: number | null | undefined,
    tz: string,
  ): Promise<EisenhowerTaskItem[]> =>
    invoke<EisenhowerTaskItem[]>("eisenhower_list", {
      nowMs: nowMs ?? null,
      tz,
    }),

  habitsStatus: (date: string): Promise<HabitStatusItem[]> =>
    invoke<HabitStatusItem[]>("habits_status", { date }),
  habitCreate: (input: CreateHabitInput): Promise<Habit> =>
    invoke<Habit>("habit_create", {
      input: {
        name: input.name,
        section: input.section,
        frequency: input.frequency,
        target_count: input.target_count,
        color: input.color ?? null,
        icon: input.icon ?? null,
        reminder_time: input.reminder_time ?? null,
        sort_order: input.sort_order ?? 0,
      },
    }),
  habitUpdate: (id: string, input: UpdateHabitInput): Promise<Habit> =>
    invoke<Habit>("habit_update", { id, input: stripUndefined(input) }),
  habitArchive: (id: string): Promise<Habit> =>
    invoke<Habit>("habit_archive", { id }),
  habitCheckin: (
    habitId: string,
    date: string,
    delta: number,
  ): Promise<HabitStatusItem> =>
    invoke<HabitStatusItem>("habit_checkin", { habitId, date, delta }),

  focusStart: (
    taskId: string | null | undefined,
    title: string,
    mode: FocusMode,
    startedAtMs?: number | null,
  ): Promise<FocusSession> =>
    invoke<FocusSession>("focus_start", {
      taskId: taskId ?? null,
      title,
      mode,
      startedAtMs: startedAtMs ?? null,
    }),
  focusSwitchMode: (sessionId: string, mode: FocusMode): Promise<FocusSession> =>
    invoke<FocusSession>("focus_switch_mode", { sessionId, mode }),
  focusFinish: (
    sessionId: string,
    endedAtMs?: number | null,
    minPersistSec?: number | null,
    note?: string | null,
  ): Promise<FocusSession | null> =>
    invoke<FocusSession | null>("focus_finish", {
      sessionId,
      endedAtMs: endedAtMs ?? null,
      minPersistSec: minPersistSec ?? null,
      note: note ?? null,
    }),
  focusStats: (fromMs: number, toMs: number): Promise<FocusStats> =>
    invoke<FocusStats>("focus_stats", { fromMs, toMs }),

  undoHistory: (limit?: number | null): Promise<BatchUndoEntry[]> =>
    invoke<BatchUndoEntry[]>("undo_history", { limit: limit ?? 20 }),
  undoBatch: (batchId?: string | null): Promise<UndoSummary> =>
    invoke<UndoSummary>("undo_batch", { batchId: batchId ?? null }),

  themeGet: (): Promise<ThemeConfig> => invoke<ThemeConfig>("theme_get"),
  themeSave: (config: ThemeConfig): Promise<ThemeConfig> =>
    invoke<ThemeConfig>("theme_save", { config }),
  themeExportJson: (): Promise<string> => invoke<string>("theme_export_json"),
  themeImportJson: (raw: string): Promise<ThemeConfig> =>
    invoke<ThemeConfig>("theme_import_json", { raw }),

  localAppearanceGet: (): Promise<LocalAppearanceConfig> =>
    invoke<LocalAppearanceConfig>("local_appearance_get"),
  localAppearanceSave: (
    config: LocalAppearanceConfig,
  ): Promise<LocalAppearanceConfig> =>
    invoke<LocalAppearanceConfig>("local_appearance_save", { config }),

  quickCaptureParse: (
    raw: string,
    tz?: string | null,
  ): Promise<QuickCaptureDraft> =>
    invoke<QuickCaptureDraft>("quick_capture_parse", {
      raw,
      tz: tz ?? null,
    }),
  quickCaptureSubmit: (
    raw: string,
    listId?: string | null,
    tz?: string | null,
  ): Promise<Task> =>
    invoke<Task>("quick_capture_submit", {
      raw,
      listId: listId ?? null,
      tz: tz ?? null,
    }),
  quickCaptureToggle: (): Promise<void> => invoke<void>("quick_capture_toggle"),

  backupExportJson: (): Promise<string> => invoke<string>("backup_export_json"),
  backupImportJson: (
    raw: string,
    mode: BackupRestoreMode,
  ): Promise<BackupRestoreSummary> =>
    invoke<BackupRestoreSummary>("backup_import_json", { raw, mode }),
  importTicktickCsvPreview: (raw: string): Promise<ImportPreview> =>
    invoke<ImportPreview>("import_ticktick_csv_preview", { raw }),
  importTicktickCsv: (
    raw: string,
    skipDuplicates: boolean,
  ): Promise<ImportResult> =>
    invoke<ImportResult>("import_ticktick_csv", { raw, skipDuplicates }),
  importIcsPreview: (
    raw: string,
    targetListId?: string | null,
  ): Promise<ImportPreview> =>
    invoke<ImportPreview>("import_ics_preview", {
      raw,
      targetListId: targetListId ?? null,
    }),
  importIcs: (
    raw: string,
    targetListId: string | null | undefined,
    skipDuplicates: boolean,
  ): Promise<ImportResult> =>
    invoke<ImportResult>("import_ics", {
      raw,
      targetListId: targetListId ?? null,
      skipDuplicates,
    }),

  widgetListState: (): Promise<WidgetRuntimeInfo[]> =>
    invoke<WidgetRuntimeInfo[]>("widget_list_state"),
  widgetToggle: (
    kind: string,
    open?: boolean | null,
  ): Promise<WidgetRuntimeInfo> =>
    invoke<WidgetRuntimeInfo>("widget_toggle", { kind, open: open ?? null }),
  widgetSetLocked: (
    kind: string,
    locked: boolean,
  ): Promise<WidgetRuntimeInfo> =>
    invoke<WidgetRuntimeInfo>("widget_set_locked", { kind, locked }),
  widgetSaveGeometry: (
    kind: string,
    x: number,
    y: number,
    width: number,
    height: number,
  ): Promise<void> =>
    invoke<void>("widget_save_geometry", { kind, x, y, width, height }),

  windowApplyBackdrop: (isDark: boolean, glassStyle: GlassStyle): Promise<void> =>
    invoke<void>("window_apply_backdrop", { isDark, glassStyle }),

  autostartGet: (): Promise<boolean> => invoke<boolean>("autostart_get"),
  autostartSet: (enabled: boolean): Promise<boolean> =>
    invoke<boolean>("autostart_set", { enabled }),

  reminderSnooze: (
    fireKey: string,
    taskId: string,
    occurrenceKey: string,
    reminderId: string,
    minutes: number,
  ): Promise<void> =>
    invoke<void>("reminder_snooze", {
      fireKey,
      taskId,
      occurrenceKey,
      reminderId,
      minutes,
    }),
  reminderDismiss: (
    fireKey: string,
    taskId: string,
    occurrenceKey: string,
    reminderId: string,
  ): Promise<void> =>
    invoke<void>("reminder_dismiss", {
      fireKey,
      taskId,
      occurrenceKey,
      reminderId,
    }),
  reminderTest: (mode: ReminderMode): Promise<void> =>
    invoke<void>("reminder_test", { mode }),
  reminderActiveAlert: (): Promise<DueReminder | null> =>
    invoke<DueReminder | null>("reminder_active_alert"),
  reminderStartFocus: (
    fireKey: string,
    taskId: string,
    occurrenceKey: string,
    reminderId: string,
    title: string,
    targetMinutes?: number,
  ): Promise<FocusSession> =>
    invoke<FocusSession>("reminder_start_focus", {
      fireKey,
      taskId,
      occurrenceKey,
      reminderId,
      title,
      targetMinutes: targetMinutes ?? null,
    }),
  deviceReminderPolicyGet: (): Promise<DeviceReminderPolicy> =>
    invoke<DeviceReminderPolicy>("device_reminder_policy_get"),
  deviceReminderPolicySet: (
    policy: DeviceReminderPolicy,
  ): Promise<DeviceReminderPolicy> =>
    invoke<DeviceReminderPolicy>("device_reminder_policy_set", { policy }),

  focusRuntimeGet: (): Promise<FocusRuntimeSnapshot> =>
    invoke<FocusRuntimeSnapshot>("focus_runtime_get"),
  focusRuntimeSync: (snapshot: FocusRuntimeSnapshot): Promise<void> =>
    invoke<void>("focus_runtime_sync", { snapshot }),

  syncStatus: (): Promise<DesktopSyncStatus> =>
    invoke<DesktopSyncStatus>("sync_status"),
  syncRecoveryCodeExport: (): Promise<string> =>
    invoke<string>("sync_recovery_code_export"),
  syncRecoveryCodeImport: (code: string): Promise<DesktopSyncStatus> =>
    invoke<DesktopSyncStatus>("sync_recovery_code_import", { code }),
  syncPairingStart: (): Promise<PairingSessionPublic> =>
    invoke<PairingSessionPublic>("sync_pairing_start"),
  syncPairingCancel: (): Promise<void> => invoke<void>("sync_pairing_cancel"),
  syncDevicesList: (): Promise<PairedDevice[]> =>
    invoke<PairedDevice[]>("sync_devices_list"),
  syncDeviceRevoke: (deviceId: string): Promise<boolean> =>
    invoke<boolean>("sync_device_revoke", { deviceId }),
  syncWebdavGet: (): Promise<WebDavPublicConfig> =>
    invoke<WebDavPublicConfig>("sync_webdav_get"),
  syncWebdavSave: (input: WebDavConfigInput): Promise<WebDavPublicConfig> =>
    invoke<WebDavPublicConfig>("sync_webdav_save", { input: stripUndefined(input) }),
  syncWebdavTest: (input?: WebDavConfigInput | null): Promise<void> =>
    invoke<void>("sync_webdav_test", {
      input: input ? stripUndefined(input) : null,
    }),
  syncWebdavSyncNow: (): Promise<WebDavSyncSummary> =>
    invoke<WebDavSyncSummary>("sync_webdav_sync_now"),
  syncLanClientStatus: (): Promise<LanClientStatus> =>
    invoke<LanClientStatus>("sync_lan_client_status"),
  syncLanPairWithHost: (
    hostAddr: string,
    code6: string,
    deviceName?: string | null,
    secret?: string | null,
  ): Promise<LanPairResult> =>
    invoke<LanPairResult>("sync_lan_pair_with_host", {
      hostAddr,
      code6,
      deviceName: deviceName ?? null,
      secret: secret ?? null,
    }),
  syncLanUnpair: (): Promise<boolean> => invoke<boolean>("sync_lan_unpair"),
  syncLanSyncNow: (): Promise<LanClientSyncResult> =>
    invoke<LanClientSyncResult>("sync_lan_sync_now"),

  // Economy, Wish Pool, Icebreaker & Diagnosis
  economySummary: (todayDate: string): Promise<EconomySummary> =>
    invoke<EconomySummary>("economy_summary", { todayDate }),
  economyLedgerList: (limit?: number): Promise<LedgerEntry[]> =>
    invoke<LedgerEntry[]>("economy_ledger_list", { limit }),
  economyClaimIcebreaker: (
    taskId: string,
    todayDate: string,
  ): Promise<LootDropResult> =>
    invoke<LootDropResult>("economy_claim_icebreaker", { taskId, todayDate }),
  economyClaimTaskCompletion: (
    taskId: string,
    todayDate: string,
  ): Promise<LootDropResult> =>
    invoke<LootDropResult>("economy_claim_task_completion", {
      taskId,
      todayDate,
    }),
  economyRecordTaskFailure: (
    taskId: string,
    todayDate: string,
    occurrenceKey?: string | null,
  ): Promise<TaskFailureResult> =>
    invoke<TaskFailureResult>("economy_record_task_failure", {
      taskId,
      todayDate,
      occurrenceKey: occurrenceKey ?? null,
    }),
  economyReverseTaskFailure: (
    taskId: string,
    todayDate: string,
    occurrenceKey?: string | null,
  ): Promise<LedgerEntry | null> =>
    invoke<LedgerEntry | null>("economy_reverse_task_failure", {
      taskId,
      todayDate,
      occurrenceKey: occurrenceKey ?? null,
    }),

  wishList: (includeArchived?: boolean): Promise<Wish[]> =>
    invoke<Wish[]>("wish_list", { includeArchived }),
  wishCreate: (input: CreateWishInput): Promise<Wish> =>
    invoke<Wish>("wish_create", {
      input: {
        tier: input.tier,
        title: input.title,
        cost: input.cost,
        action_url: input.action_url ?? null,
      },
    }),
  wishUpdate: (id: string, input: UpdateWishInput): Promise<Wish> =>
    invoke<Wish>("wish_update", { id, input: stripUndefined(input) }),
  wishDelete: (id: string): Promise<void> => invoke<void>("wish_delete", { id }),
  wishLockT3: (id: string): Promise<Wish> =>
    invoke<Wish>("wish_lock_t3", { id }),
  wishRedeem: (id: string, todayDate: string): Promise<WishRedeemResult> =>
    invoke<WishRedeemResult>("wish_redeem", { id, todayDate }),

  taskAttachPrep: (
    taskId: string,
    microStep0?: string | null,
    prepDraftMd?: string | null,
    resistanceLevel?: ResistanceLevel | null,
  ): Promise<Task> =>
    invoke<Task>("task_attach_prep", {
      taskId,
      microStep0: microStep0 ?? null,
      prepDraftMd: prepDraftMd ?? null,
      resistanceLevel: resistanceLevel ?? null,
    }),
  taskDiagnose: (
    taskId: string,
    action: DiagnoseAction,
    detail?: string | null,
  ): Promise<Task> =>
    invoke<Task>("task_diagnose", {
      taskId,
      action: action === "swap_2min" ? "swap_two_min" : action,
      detail: detail ?? null,
    }),
  reminderStartIcebreaker: (
    fireKey: string,
    taskId: string,
    occurrenceKey: string,
    reminderId: string,
    title: string,
  ): Promise<FocusRuntimeSnapshot> =>
    invoke<FocusRuntimeSnapshot>("reminder_start_icebreaker", {
      fireKey,
      taskId,
      occurrenceKey,
      reminderId,
      title,
    }),

  // Memory, Brain Dump, BYOA MCP & Optional Single-Shot AI
  memoryFocusBrief: (todayDate: string): Promise<FocusBrief> =>
    invoke<FocusBrief>("memory_focus_brief", { todayDate }),
  memoryList: (includeMuted?: boolean): Promise<AgentMemory[]> =>
    invoke<AgentMemory[]>("memory_list", { includeMuted }),
  memoryUpsert: (
    topic: string,
    summary: string,
    sourceAgent?: string,
  ): Promise<AgentMemory> =>
    invoke<AgentMemory>("memory_upsert", { topic, summary, sourceAgent }),
  memoryUpdate: (id: string, patch: MemoryUpdateInput): Promise<AgentMemory> =>
    invoke<AgentMemory>("memory_update", { id, ...stripUndefined(patch) }),
  memoryDelete: (id: string): Promise<void> =>
    invoke<void>("memory_delete", { id }),

  brainDumpAdd: (rawText: string, source?: string): Promise<BrainDumpItem> =>
    invoke<BrainDumpItem>("brain_dump_add", { rawText, source }),
  brainDumpList: (status?: BrainDumpStatus): Promise<BrainDumpItem[]> =>
    invoke<BrainDumpItem[]>("brain_dump_list", { status }),
  brainDumpResolve: (
    id: string,
    tasks: CreateTaskInput[],
    todayDate: string,
  ): Promise<BrainDumpResolveResult> =>
    invoke<BrainDumpResolveResult>("brain_dump_resolve", {
      id,
      tasks: tasks.map(buildCreateTaskInput),
      todayDate,
    }),
  brainDumpDismiss: (id: string): Promise<BrainDumpItem> =>
    invoke<BrainDumpItem>("brain_dump_dismiss", { id }),

  mcpConfigGet: (revealTokens?: boolean): Promise<McpPublicConfig> =>
    invoke<McpPublicConfig>("mcp_config_get", { revealTokens }),
  mcpConfigSave: (input: McpConfigSaveInput): Promise<McpPublicConfig> =>
    invoke<McpPublicConfig>("mcp_config_save", { ...stripUndefined(input) }),

  aiProviderGet: (): Promise<AiProviderPublicConfig> =>
    invoke<AiProviderPublicConfig>("ai_provider_get"),
  aiProviderSave: (
    input: AiProviderSaveInput,
  ): Promise<AiProviderPublicConfig> =>
    invoke<AiProviderPublicConfig>("ai_provider_save", {
      ...stripUndefined(input),
    }),
  aiScoutTask: (
    taskId: string,
    applyToTask?: boolean,
  ): Promise<AiScoutResult> =>
    invoke<AiScoutResult>("ai_scout_task", { taskId, applyToTask }),
  aiOrganizeBrainDump: (
    dumpId: string,
    todayDate: string,
  ): Promise<AiDumpCandidate[]> =>
    invoke<AiDumpCandidate[]>("ai_organize_brain_dump", { dumpId, todayDate }),

  // Settings Catalog, App Preferences, Device Reminder Settings & Custom Sound Storage
  settingsCatalogGet: async (): Promise<SettingsCatalogEntry[]> => {
    if (!hasTauriRuntime()) return DEFAULT_SETTINGS_CATALOG;
    return invoke<SettingsCatalogEntry[]>("settings_catalog_get");
  },
  appPreferencesGet: async (): Promise<AppPreferences> => {
    if (!hasTauriRuntime()) return readFallbackPreferences();
    return invoke<AppPreferences>("app_preferences_get");
  },
  appPreferencesSave: async (prefs: AppPreferences): Promise<AppPreferences> => {
    if (!hasTauriRuntime()) {
      const saved: AppPreferences = {
        ...DEFAULT_APP_PREFERENCES,
        ...prefs,
        reminder_snooze_presets: [...new Set(prefs.reminder_snooze_presets)],
      };
      writeFallbackStorage(PREFS_STORAGE_KEY, JSON.stringify(saved));
      return saved;
    }
    return invoke<AppPreferences>("app_preferences_save", { prefs });
  },
  appPreferencesReset: async (): Promise<AppPreferences> => {
    if (!hasTauriRuntime()) {
      const saved: AppPreferences = {
        ...DEFAULT_APP_PREFERENCES,
        reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
      };
      writeFallbackStorage(PREFS_STORAGE_KEY, JSON.stringify(saved));
      return saved;
    }
    return invoke<AppPreferences>("app_preferences_reset");
  },

  deviceReminderSettingsGet: async (): Promise<DeviceReminderSettings> => {
    if (!hasTauriRuntime()) return readFallbackReminderSettings();
    return invoke<DeviceReminderSettings>("device_reminder_settings_get");
  },
  deviceReminderSettingsSave: async (
    settings: DeviceReminderSettings,
  ): Promise<DeviceReminderSettings> => {
    if (!hasTauriRuntime()) {
      const vol = Number.isFinite(settings.sound_volume)
        ? Math.min(1, Math.max(0, settings.sound_volume))
        : 0.8;
      const saved: DeviceReminderSettings = {
        ...DEFAULT_DEVICE_REMINDER_SETTINGS,
        ...settings,
        sound_volume: vol,
      };
      writeFallbackStorage(REMINDER_SETTINGS_STORAGE_KEY, JSON.stringify(saved));
      return saved;
    }
    return invoke<DeviceReminderSettings>("device_reminder_settings_save", {
      settings,
    });
  },
  deviceReminderSettingsReset: async (): Promise<DeviceReminderSettings> => {
    if (!hasTauriRuntime()) {
      const saved: DeviceReminderSettings = { ...DEFAULT_DEVICE_REMINDER_SETTINGS };
      writeFallbackStorage(REMINDER_SETTINGS_STORAGE_KEY, JSON.stringify(saved));
      return saved;
    }
    return invoke<DeviceReminderSettings>("device_reminder_settings_reset");
  },

  reminderSoundImport: async (
    filename: string,
    bytesBase64: string,
  ): Promise<DeviceReminderSettings> => {
    if (!hasTauriRuntime()) {
      const dataUrl = `data:${soundMimeForFilename(filename)};base64,${bytesBase64}`;
      writeFallbackStorage(CUSTOM_SOUND_STORAGE_KEY, dataUrl);
      const saved: DeviceReminderSettings = {
        ...readFallbackReminderSettings(),
        sound_preset: "custom",
        custom_sound_file: filename,
        custom_sound_name: filename,
      };
      writeFallbackStorage(REMINDER_SETTINGS_STORAGE_KEY, JSON.stringify(saved));
      return saved;
    }
    return invoke<DeviceReminderSettings>("reminder_sound_import", {
      filename,
      bytesBase64,
    });
  },
  reminderSoundReadDataUrl: async (): Promise<string | null> => {
    if (!hasTauriRuntime()) return readFallbackStorage(CUSTOM_SOUND_STORAGE_KEY);
    return invoke<string | null>("reminder_sound_read_data_url");
  },
  reminderSoundClear: async (): Promise<DeviceReminderSettings> => {
    if (!hasTauriRuntime()) {
      writeFallbackStorage(CUSTOM_SOUND_STORAGE_KEY, null);
      const prev = readFallbackReminderSettings();
      const saved: DeviceReminderSettings = {
        ...prev,
        sound_preset: prev.sound_preset === "custom" ? "chime_soft" : prev.sound_preset,
        strong_sound_preset:
          prev.strong_sound_preset === "custom"
            ? "alarm_pulse"
            : prev.strong_sound_preset,
        custom_sound_file: null,
        custom_sound_name: null,
      };
      writeFallbackStorage(REMINDER_SETTINGS_STORAGE_KEY, JSON.stringify(saved));
      return saved;
    }
    return invoke<DeviceReminderSettings>("reminder_sound_clear");
  },

  // AI Hub (Requests, Proposals, Policy & Activity)
  aiHubStatusGet: async (): Promise<AiHubStatus> => {
    if (!hasTauriRuntime()) return buildFallbackAiHubStatus();
    return invoke<AiHubStatus>("ai_hub_status_get");
  },
  aiWritePolicySet: async (policy: AiWritePolicy): Promise<AiHubStatus> => {
    if (!hasTauriRuntime()) {
      FALLBACK_AI_HUB_STATE.policy = policy;
      return buildFallbackAiHubStatus();
    }
    await invoke<AiWritePolicy>("ai_write_policy_set", { policy });
    return invoke<AiHubStatus>("ai_hub_status_get");
  },
  aiRequestCreate: async (
    text: string,
    kind?: AiRequestKind,
    contextJson?: Record<string, unknown> | null,
  ): Promise<AiRequest> => {
    const resolvedKind: AiRequestKind = kind ?? "request";
    if (!hasTauriRuntime()) {
      const now = Date.now();
      const item: AiRequest = {
        id: `local-req-${FALLBACK_AI_HUB_STATE.nextId++}`,
        text: text.trim(),
        source: resolvedKind === "dump" ? "quick_capture" : "ai_hub",
        kind: resolvedKind,
        status: "pending",
        context_json: contextJson ?? null,
        result_summary: null,
        batch_id: null,
        created_at: now,
        claimed_at: null,
        done_at: null,
        updated_at: now,
      };
      FALLBACK_AI_HUB_STATE.requests = [item, ...FALLBACK_AI_HUB_STATE.requests];
      return item;
    }
    return invoke<AiRequest>("ai_request_create", {
      text,
      kind: resolvedKind,
      contextJson: contextJson ?? null,
    });
  },
  aiRequestList: async (opts?: {
    kind?: AiRequestKind;
    status?: string;
    limit?: number;
  }): Promise<AiRequest[]> => {
    if (!hasTauriRuntime()) {
      const limit = opts?.limit ?? 50;
      return FALLBACK_AI_HUB_STATE.requests
        .filter((r) => (!opts?.kind || r.kind === opts.kind))
        .filter((r) => (!opts?.status || opts.status === "all" || r.status === opts.status))
        .slice(0, limit);
    }
    return invoke<AiRequest[]>("ai_request_list", {
      kind: opts?.kind ?? null,
      status: opts?.status ?? null,
      limit: opts?.limit ?? 50,
    });
  },
  aiRequestCancel: async (id: string): Promise<AiRequest> => {
    if (!hasTauriRuntime()) {
      const now = Date.now();
      const found = FALLBACK_AI_HUB_STATE.requests.find((r) => r.id === id);
      if (!found) {
        throw new Error(`request not found: ${id}`);
      }
      const updated: AiRequest = { ...found, status: "cancelled", updated_at: now };
      FALLBACK_AI_HUB_STATE.requests = FALLBACK_AI_HUB_STATE.requests.map((r) =>
        r.id === id ? updated : r,
      );
      return updated;
    }
    return invoke<AiRequest>("ai_request_cancel", { id });
  },
  aiProposalList: async (opts?: {
    status?: string;
    limit?: number;
  }): Promise<AiProposal[]> => {
    if (!hasTauriRuntime()) {
      const limit = opts?.limit ?? 50;
      return FALLBACK_AI_HUB_STATE.proposals
        .filter((p) => (!opts?.status || opts.status === "all" || p.status === opts.status))
        .slice(0, limit);
    }
    return invoke<AiProposal[]>("ai_proposal_list", {
      status: opts?.status ?? null,
      limit: opts?.limit ?? 50,
    });
  },
  aiProposalAccept: async (id: string): Promise<AiProposalAcceptOutcome> => {
    if (!hasTauriRuntime()) {
      const found = FALLBACK_AI_HUB_STATE.proposals.find((p) => p.id === id);
      if (!found) {
        throw new Error(`proposal not found: ${id}`);
      }
      const now = Date.now();
      const updated: AiProposal = { ...found, status: "accepted", decided_at: now };
      FALLBACK_AI_HUB_STATE.proposals = FALLBACK_AI_HUB_STATE.proposals.map((p) =>
        p.id === id ? updated : p,
      );
      return {
        proposal: updated,
        applied: true,
        mutated: false,
        sync_changed: false,
        appearance_changed: false,
        reminders_changed: false,
        result: null,
      };
    }
    return invoke<AiProposalAcceptOutcome>("ai_proposal_accept", { id });
  },
  aiProposalAcceptAll: async (): Promise<AiAcceptAllOutcome> => {
    if (!hasTauriRuntime()) {
      const now = Date.now();
      const outcomes: AiProposalAcceptOutcome[] = [];
      FALLBACK_AI_HUB_STATE.proposals = FALLBACK_AI_HUB_STATE.proposals.map((p) => {
        if (p.status !== "pending") return p;
        const updated: AiProposal = { ...p, status: "accepted", decided_at: now };
        outcomes.push({
          proposal: updated,
          applied: true,
          mutated: false,
          sync_changed: false,
          appearance_changed: false,
          reminders_changed: false,
          result: null,
        });
        return updated;
      });
      return { accepted: outcomes.length, stale: 0, outcomes };
    }
    return invoke<AiAcceptAllOutcome>("ai_proposal_accept_all");
  },
  aiProposalReject: async (id: string): Promise<AiProposal> => {
    if (!hasTauriRuntime()) {
      const found = FALLBACK_AI_HUB_STATE.proposals.find((p) => p.id === id);
      if (!found) {
        throw new Error(`proposal not found: ${id}`);
      }
      const updated: AiProposal = { ...found, status: "rejected", decided_at: Date.now() };
      FALLBACK_AI_HUB_STATE.proposals = FALLBACK_AI_HUB_STATE.proposals.map((p) =>
        p.id === id ? updated : p,
      );
      return updated;
    }
    return invoke<AiProposal>("ai_proposal_reject", { id });
  },
  aiActivityList: async (limit?: number): Promise<BatchUndoEntry[]> => {
    if (!hasTauriRuntime()) {
      return FALLBACK_AI_HUB_STATE.activity.slice(0, limit ?? 50);
    }
    return invoke<BatchUndoEntry[]>("ai_activity_list", { limit: limit ?? 50 });
  },
};
