# Faro · 澄屿 个性化配置、无打扰提醒与跨端日历同步

> **状态**：已落地并演进至 `0.8.0`  
> **核心模块**：`faro-core::settings`、`faro-core::reminders`、`apps/app/src-tauri`、`CalendarSyncManager.kt`

---

## 1. 双层配置隔离模型

所有配置均通过 SQLite `app_meta` 存储并严格划分为两层，杜绝跨端脏数据：

### 1.1 跨端同步偏好：`AppPreferences`（`app_meta` key = `"app_preferences"`）
- 纳入 E2EE 同步白名单（与 `theme_config` 并列）并随全量 JSON 备份导出/恢复。
- 涵盖：
  - 主页台历默认形态（`desk_calendar_mode`: `"day"` | `"month"`）、动画强度（`animation_level`: `"smooth"` | `"vivid"` | `"minimal"`）、日历默认视图（`calendar_default_mode`）与农历显示开关（`calendar_show_lunar`）。
  - 提醒标题/正文变量模板（`reminder_title_template` / `reminder_body_template`）、稍后预设列表（`reminder_snooze_presets`，1–6 项不重复 `1..=1440` 分钟）、二次稍后升强提醒开关（`reminder_auto_escalate_on_snooze`）。
  - 默认专注/休息/破冰时长（`default_focus_minutes` / `default_break_minutes` / `default_icebreaker_minutes`）、新建任务默认优先级/抗拒度/提醒模式/全天提醒时刻/默认清单、完成音效开关（`sound_effects_enabled`）。
- **变量模板引擎（`render_reminder_text`）**：支持 `{{任务名}}`、`{{时间}}`、`{{日期}}`、`{{清单}}`、`{{优先级}}`、`{{抗拒度}}`、`{{第0步}}`、`{{自定义语}}`；单任务专属 `reminder_message` 在模板未显式引用 `{{自定义语}}` 时自动优先作为正文显示，确保用户填写的专属提醒语不会丢失，且绝不输出空白正文或未替换占位符。

### 1.2 本机隔离设置：`DeviceReminderSettings`（`app_meta` key = `"device_reminder_settings"`）
- **绝不写入 `sync_ops`、绝不导出至跨端备份**，防止 Windows 本地音频路径、弹窗策略污染 Android 手机（或反之）。
- 涵盖：
  - 设备策略（`policy`: `"all"` | `"soft_only"` | `"silent"`）
  - Windows 分发通道开关：右下角玻璃卡片（总开关 / 轻提醒 / 强提醒）、系统 Toast（总开关 / 轻提醒 / 强提醒）、是否允许抢焦点（默认 `false`）、轻提醒自动收起秒数（`windows_soft_popup_auto_close_sec`）
  - 音效预设（`sound_preset` / `strong_sound_preset`）、音量（`sound_volume` `0.0..=1.0`）及本机导入音频元数据（`custom_sound_file` / `custom_sound_name`，文件位于 `<app_data_dir>/sounds/`）
  - Android 独立双通道：`android_local_alarm_enabled`、`android_calendar_sync_enabled`、`android_calendar_id`、`android_calendar_reminder_minutes`、`android_calendar_sync_all_day`、`android_calendar_sync_horizon_days`

---

## 2. 安全边界与设置撤销

- **只读与禁用字段**：`ai_provider` 在 MCP 与 CLI 写接口中严格只读（`get_settings` 仅返回脱敏状态），任何包含 `api_key`、`read_token`、`read_write_token`、`mcp_access_config`、`sync_vault_key`、`sync_webdav_config`、`recovery_code`、`password` 的写入请求均直接拒绝。
- **壁纸与音频路径校验**：禁止将本机壁纸设为远端 `http(s)://` URL；自定义音频仅允许 `mp3 / wav / ogg / m4a / flac`（≤ 5 MB），提交数据库成功后再清理旧文件，避免失败误删。
- **原子撤销与实时热刷新**：`update_settings` / `reset_settings` 在落库前记录完整旧快照至本地撤销批次（`settings_patch`），支持通过历史抽屉或 `undo_batch` 一键还原；变更后宿主返回 `McpDispatchOutcome` 元数据，精确触发前端数据刷新、Windows 原生 Mica/Acrylic 背景重算与提醒调度线程唤醒。
- **Windows 开机自启路径保护**：`FaroApp.exe` 启动时将自身绝对路径写入本机 `desktop_exe_path`，确保经 `faro.exe mcp` 或 CLI 开启自启时始终写入 `"<FaroApp.exe>" --silent` 至 `HKCU\...\Run\Faro`。

---

## 3. Windows 右下角无焦点提醒与自定义音效

- **避让任务栏与不抢焦点**：通过 Win32 `SystemParametersInfoW(SPI_GETWORKAREA)` 计算可用工作区物理坐标并结合 DPI 缩放定位右下角；默认注入 `WS_EX_NOACTIVATE` 并以 `SetWindowPos(..., SWP_NOACTIVATE | SWP_SHOWWINDOW)` 显示，绝不抢占前台键盘焦点。
- **独立双通道分发**：右下角卡片与 Windows 系统 Toast 独立受控，在 UI 中已收敛为清晰的「右下角卡片 / 系统通知 / 两者 / 静音」单选，细粒度轻/强开关保留于「高级」目录渲染。
- **5 套内置纯 Web Audio 音效 + 本地音频导入**：`chime_soft`、`bell_crisp`、`marimba`、`zen_bowl`、`alarm_pulse`（另含 `custom` 与 `silent`），零额外二进制体积；强提醒循环播放直至用户响应。

---

## 4. Android 系统日历同步与动态强提醒

- **权限与接口**：声明 `READ_CALENDAR` / `WRITE_CALENDAR`；`faro-ffi` 提供 `get_device_reminder_settings_json` 与 `list_calendar_sync_events_json`（共计 22 个 JNI 导出符号）。关闭系统日历同步时 FFI 直接短路返回空列表，避免唤醒或切前台时的无效投影。
- **所有权严格隔离（`CalendarSyncManager.kt`）**：所有托管事件均写入 `Events.CUSTOM_APP_PACKAGE = context.packageName` 与 `Events.CUSTOM_APP_URI = "faro://occ/<taskId>::<occKey>"`，并在本地保存内容哈希做幂等增删改；绝不读取、篡改或删除用户在系统日历中自建的事件。关闭同步开关时立即清理全部 Faro 托管事件。
- **双通道防双响**：`android_local_alarm_enabled` 与 `android_calendar_sync_enabled` 完全独立，支持仅本地闹钟、仅系统日历或双开组合。
- **动态锁屏强提醒（`StrongAlarmActivity.kt`）**：动态渲染模板标题/正文、稍后预设按钮组、自动升强提示与专注/破冰时长；当 `strong_sound_preset == "custom"` 且文件存在时通过 `MediaPlayer`（`USAGE_ALARM`）播放导入的本地音频。

---

## 5. 双形态主页日历与三档 GPU 动效

- **双形态台历卡片（`DeskCalendarCard.tsx`）**：支持「大数字（一页一天，上铰链 3D 翻折）」与「小数字（一页一月迷你月历，含农历/节假日与任务指示点）」一键切换并同步偏好；点击月历任意日期直达「日历 → 日视图」。
- **三档动画强度**：`smooth`（流体弹簧）、`vivid`（强化景深与折光阴影）、`minimal`（120ms 轻柔淡变，与 `prefers-reduced-motion` 自动对齐）。全程仅使用 GPU 合成属性（`transform` / `opacity` / `clip-path`），零常驻 `requestAnimationFrame` 或离屏全屏模糊。
