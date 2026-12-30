# Faro · 澄屿 M7 设计规格书：AI 全量接管、双态日历、去侵入系统提醒与丝滑体验升级

> **日期**：2026-12-30  
> **状态**：已批准（待按实现计划推进落地）  
> **前置基线**：接续 M1–M6（`DEVLOG.md`、`7a27847`）  
> **核心红线**：**100% 离线优先 · 零 VPN / 零海外云 · 本地 SQLite WAL 单一事实源 · 极致轻量（Windows 静默托盘 WebView2 0 MB / Rust 宿主 $\le 11\text{ MB}$，Android 单 `.so` 签名 APK $\le 13\text{ MB}$）· 0 常驻 GPU/Canvas 显存膨胀 · AI Agent 一等公民**

---

## 一、背景与意图（Intent & Why）

经过 M1–M6 的建设，Faro 已经具备了离线加密同步、抗拖延心愿经济、纯 Rust MCP 网关和跨 Windows / 澎湃 OS 4 Android 的核心骨架。但在日常高频使用中，暴露出 6 类直接影响“愿不愿意每天打开”的体验断层：

1. **AI 控制面不完整**：外部 Agent（MCP / `faro` CLI）目前只有 12 个基础工具，既改不了外观/提醒/习惯/专注等任何设置，也无法完整执行任务编辑、删除、清单管理与撤销；且本机设置写入不会触发界面热刷新。
2. **主页台历功能单一**：`DeskCalendarCard` 只有单日大数字，切日翻页感较弱，无法一眼看清整月任务排布并点选跳转。
3. **个性化参数大量硬编码**：提醒标题/正文（甚至残留旧名 `DidaLike`）、稍后分钟数、默认专注/破冰时长、提示音等全部写死在代码中，用户和 AI 都无法按个人习惯微调。
4. **提醒弹窗侵占屏幕且缺少系统联动**：Windows 端无论轻重提醒都居中强抢焦点弹出，且轻提醒同时触发系统 Toast 和居中大窗造成双重打扰；Android 端尚未接入手机系统日历提醒。
5. **新建任务流程割裂**：主界面快添栏只能填标题、清单和优先级，其余全部细节必须先创建再点开右侧抽屉二次修改。
6. **切页与翻页动效单薄**：主视图切换缺少离场过渡与方向感，台历翻页缺乏物理折光质感。

M7 的目标是作为一次完整里程碑，一次性补齐上述全部短板，让 Faro 成为**既可被外部 AI 全量精细操控、又高度人性化且视觉动效丝滑克制**的跨端日常行动台。

---

## 二、目标、非目标与反目标

### 目标（Goals）
- **G1 — 外部 AI 全权掌控**：通过 `faro mcp`（stdio）、宿主 `POST /mcp`（Streamable HTTP）和 `faro` CLI，开放全应用设置读写重置（外观、本机外观、个性化偏好、提醒与系统同步策略、开机自启）及完整业务操作（任务全生命周期、清单、标签、习惯、日历/空闲时段、专注统计、心愿、记忆、倾倒盒、批量计划与撤销），且任意修改均秒级热刷新前端并通知提醒调度器。
- **G2 — 双态主页日历卡片**：主页今日视图顶部日历卡片支持「大数字（一页一天，3D 拟真翻页）」与「小数字（一页一月迷你月历，含农历/节假日与任务点）」一键切换并持久化偏好；小数字模式点击任意日期直接跳转至「日历 → 日视图」并定位该日。
- **G3 — 全量个性化设置**：提醒标题/正文模板（支持变量与单任务专属覆盖）、稍后预设档位、默认专注/休息/破冰时长、默认新建任务属性、动画强度档位、提醒音效与音量全部可调，且同步与本机配置严格分层。
- **G4 — 去侵入右下角提醒 + 系统同步**：Windows 提醒窗彻底取消居中抢焦点，改为右下角避开任务栏无激活滑入；Windows 系统通知与右下角卡片拆成独立开关；内置多套音效 + 支持本地音频导入 + 音量/静音试听；Android 端新增 `CalendarContract` 系统日历同步独立开关与权限引导。
- **G5 — 创建即配齐细节**：任务页新建栏升级为渐进式展开快添卡片（实时中文自然语言解析 + 常驻快捷芯片 + 原地展开备注/子任务/第 0 步/专属提醒语），并理顺全局快添与日历新建时间块交互。
- **G6 — 丝滑质感动效、交互理顺与 Faro 品牌彻底收口**：升级方向感知流体弹簧切页、3D 折光翻页、三档动画强度可调；全面清扫所有面向用户的旧称 `DidaLike` / `dida`（托盘菜单与悬浮提示、子窗口标题、Toast 通知、备份文件名、MCP 服务名、局域网默认设备名、配对链接协议、自启注册表项及 Agent Skill 文档），统一使用 **Faro · 澄屿 / `faro`**。

### 非目标（Non-Goals）
- **不在 App 内增加 AI 聊天框或内置自然语言指令栏**：明确坚持外部 BYOA MCP / CLI 路线，保持 App 本体极致轻量（用户 A1 决策）。
- **不引入云端推送或海外通知中继**：所有提醒与日历同步均在设备本地离线完成。
- **不引入 Android Jetpack Compose / Glance 或 WorkManager**：保持纯原生 Kotlin + `CalendarContract` + 既有 `AlarmManager` 轻量化架构。
- **同步与备份兼容说明**：为保证既有 Windows 本地数据库（`%APPDATA%\DidaLike\dida.db`）、Android 澎湃 OS 4 应用签名升级（`applicationId = com.didalike.app`）与现有 Rust crate 目录平滑无痛升级，底层物理存储路径与 crate 目录名保持向下兼容；**所有用户可见文案、新代码命名、通知、托盘、子窗口、备份导出文件名（`faro-backup-YYYY-MM-DD.json`）、配对协议（`faro://pair?...`，同时兼容解析旧链接）、MCP `serverInfo.name`（`"faro-mcp"`）、CLI 文档与 Skill（`skills/faro-agent/SKILL.md`）全部统一为 `Faro` / `faro`**。Windows 开机自启切换时自动写入 `"Faro"` 项并清理旧 `"DidaLike"` 项，防止重复自启。

### 反目标（Anti-Goals — 满足技术功能也算失败的情况）
- 提醒弹出时抢走用户当前前台软件（写作、代码、会议、游戏）的键盘焦点或挡住屏幕中央。
- 任何 AI 工具暴露或改写明文密钥（API Key、E2EE 恢复码、MCP Token、WebDAV 密码）。
- 将 Windows 本机音频路径或窗口透明度通过 M3 同步污染到 Android 手机（或反之）。
- 切页或翻页动效引入常驻 `requestAnimationFrame`、Canvas 或全屏 `filter: blur()` 导致 WebView2 GPU 显存回涨。
- Android 日历同步误修改或误删除用户在小米/系统日历里自己创建的原生事件。
- 产物超重（Windows 静默态 WebView2 进程 > 0 或宿主内存显著超 11 MB；Android APK 突破 13 MB）。

---

## 三、架构方案对比（Approaches）

在确立需求后评估了以下实现路线：

| 方案 | 核心思路 | 权衡与取舍 | 结论 |
| :--- | :--- | :--- | :--- |
| **方案 A（采用）** | **强类型双层设置（`app_meta` 同步/本机隔离）+ 完整强类型 MCP/CLI 工具集 + Windows Win32 无焦点右下角玻璃卡片 + Android `CalendarContract` 原生同步** | `dida-core`、`dida-cli`、`dida-ffi`、桌面端与 Android 原生层均需系统性扩展；但零跨端脏数据、AI Schema 严谨不易写坏配置、完整支持本地任意音频与交互破冰按钮、继续守住 9–13 MB 体积红线。 | **用户已确认采用** |
| **方案 B** | Windows 提醒放弃 WebView2 卡片、改用纯 WinRT 交互 Toast + COM 激活器；新设置单独拆 SQLite 表 | 弹提醒瞬间零 WebView2 开销，但 WinRT Toast 无法实现液态玻璃质感、按钮槽位放不下「专注 + 5 分钟破冰 + 4 档稍后 + 完成」、不支持播放用户导入的任意本地音频与右下角常驻强提醒，且 COM 激活器与新表增加体积和同步复杂度。 | 放弃 |
| **方案 C（已早期剔除）** | 通用无类型 `meta_get/meta_set` KV + 把专属提醒语塞入 `notes_md` + Android 靠导出 `.ics` 手动导入 | 实现省事，但 AI 缺乏校验极易写坏设置、无法自动同步手机系统日历，违背核心需求。 | 剔除 |

---

## 四、详细设计规格

### 模块 1：数据模型、Migration `0007` 与双层配置体系（`crates/dida-core`）

#### 1.1 Migration `0007_m7_task_reminder_message.sql`
- 升级 `SCHEMA_VERSION` 从 `6` → `7`。
- SQL：
  ```sql
  ALTER TABLE tasks ADD COLUMN reminder_message TEXT;
  ```
- 同步与备份接入：
  - `crates/dida-core/src/models.rs`：`Task`、`CreateTaskInput`、`UpdateTaskInput` 新增 `reminder_message: Option<String>`（`UpdateTaskInput` 使用既有 `deserialize_double_option` 支持显式清空为 `null`）。
  - `crates/dida-core/src/repo/tasks.rs`：全量 CRUD 与 Undo 快照支持 `reminder_message`（最大长度校验 500 字符，空白自动归一化为 `None`）。
  - `crates/dida-core/src/sync/engine.rs`：`TASK_SPEC` 增加 `ColSpec { name: "reminder_message", kind: ColKind::Text, nullable: true, is_pk: false }`，参与字段级 LWW + E2EE 同步。
  - `crates/dida-core/src/io/backup.rs`：`TaskRow` 新增 `#[serde(default)] reminder_message: Option<String>`，旧版 JSON 备份无缝向下兼容。
  - `crates/dida-core/src/reminders.rs`：`DueReminder` 新增以下展示上下文字段（均带 `#[serde(default)]`，保持向下兼容）：
    - `reminder_message: Option<String>`（任务专属提醒语）
    - `list_name: Option<String>`
    - `priority: Priority`
    - `resistance_level: ResistanceLevel`
    - `micro_step_0: Option<String>`
    - `rendered_title: String`（按全局模板 + 任务上下文渲染后的最终标题）
    - `rendered_body: String`（按全局模板 + 任务专属语渲染后的最终正文）

#### 1.2 跨端同步偏好：`AppPreferences`（`app_meta` key = `"app_preferences"`）
- 新增模块 `crates/dida-core/src/settings.rs`。
- 在 `crates/dida-core/src/sync/engine.rs` 将 `app_meta` 同步白名单扩展为 `["theme_config", "app_preferences"]`；其他任何本机键或密钥键依然严格拒绝同步。
- 在 `crates/dida-core/src/io/backup.rs` 的 `BackupPayload` 中新增 `#[serde(default)] app_preferences: Option<AppPreferences>`，随备份导出/恢复。
- 字段定义（全部带 `#[serde(default)]` 与 `normalized()` 严格范围校验）：

| 字段 | 类型 | 默认值 | 校验范围 / 枚举 |
| :--- | :--- | :--- | :--- |
| `desk_calendar_mode` | `DeskCalendarMode` | `"day"` | `"day"`（大数字一页一天）\| `"month"`（小数字一页一月） |
| `animation_level` | `AnimationLevel` | `"smooth"` | `"smooth"`（丝滑质感流）\| `"vivid"`（更强景深光影）\| `"minimal"`（极简轻动效） |
| `reminder_title_template` | `String` | `"Faro 提醒 · {{任务名}}"` | 非空，最大 120 字符 |
| `reminder_body_template` | `String` | `"{{自定义语}}"`（为空时自动回退 `"{{时间}} · {{第0步}}"` 拼接非空段） | 最大 300 字符 |
| `reminder_snooze_presets` | `Vec<u32>` | `[10, 20, 30, 60]` | 1–6 个去重正整数，每项 `1..=1440` |
| `reminder_auto_escalate_on_snooze` | `bool` | `true` | 二次稍后提醒是否自动升级强提醒 |
| `default_focus_minutes` | `u32` | `25` | `5..=180` |
| `default_break_minutes` | `u32` | `5` | `1..=60` |
| `default_icebreaker_minutes` | `u32` | `5` | `1..=30` |
| `default_task_priority` | `Priority` | `"none"` | `none \| low \| medium \| high` |
| `default_task_resistance` | `ResistanceLevel` | `"l1"` | `l1 \| l2 \| l3` |
| `default_task_reminder_mode` | `ReminderMode` | `"soft"` | `soft \| strong \| ongoing` |
| `default_all_day_reminder_time` | `String` | `"09:00"` | 严格 `HH:MM`（24 小时制） |
| `default_task_list_id` | `Option<String>` | `None` | 新建任务默认归属清单 ID（不存在时前端优雅回退为无清单） |
| `sound_effects_enabled` | `bool` | `true` | 完成/破冰/战利品微音效总开关 |
| `calendar_default_mode` | `CalendarDefaultMode` | `"week"` | `"day" \| "week" \| "month"` |
| `calendar_show_lunar` | `bool` | `true` | 日历是否默认展示农历与节假日 |

- **提醒文案模板渲染引擎（`render_reminder_text`）**：
  - 支持变量：`{{任务名}}`、`{{时间}}`（如 `15:00` 或 `全天`）、`{{日期}}`（`YYYY-MM-DD`）、`{{清单}}`、`{{优先级}}`、`{{抗拒度}}`（`L1`/`L2`/`L3`）、`{{第0步}}`、`{{自定义语}}`（任务的 `reminder_message`）。
  - `[我的默认决策]` 当单任务填写了 `reminder_message` 且 `reminder_body_template` 中未显式包含 `{{自定义语}}` 时，自动以 `task.reminder_message` 优先作为正文显示（确保单任务专属提醒语永远直观生效）；若模板未命中任何非空字段，则自动回退到 `"计划时间：{{时间}}"` 或 `"点击开始专注或推迟"`，绝不出现空白正文或残留 `{{...}}` 字面量。

#### 1.3 本机隔离设置：`DeviceReminderSettings`（`app_meta` key = `"device_reminder_settings"`）
- **绝不写入 `sync_ops`、绝不分配 HLC、绝不导出到备份**。
- 与既有 `device_reminder_policy` 保持双向兼容：首次加载若无 `device_reminder_settings`，自动从 `device_reminder_policy` 继承 `policy` 字段；保存 `device_reminder_settings` 时同步回写 `device_reminder_policy` 键，确保旧测试与旧逻辑零破坏。
- 字段定义：

| 字段 | 类型 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- |
| `policy` | `DeviceReminderPolicy` | `"all"` | `"all" \| "soft_only" \| "silent"` |
| `windows_popup_enabled` | `bool` | `true` | Windows 右下角玻璃卡片总开关 |
| `windows_popup_for_soft` | `bool` | `true` | 轻提醒是否弹出右下角卡片 |
| `windows_popup_for_strong` | `bool` | `true` | 强提醒是否弹出右下角卡片（常驻直到操作） |
| `windows_system_toast_enabled` | `bool` | `true` | Windows 系统通知（Toast）总开关 |
| `windows_system_toast_for_soft` | `bool` | `true` | 轻提醒是否发 Windows 系统通知 |
| `windows_system_toast_for_strong` | `bool` | `false` | 强提醒是否同时发 Windows 系统通知 |
| `windows_popup_steal_focus` | `bool` | `false` | 默认 `false`（严格不抢焦点）；仅用户手动开启时激活窗口 |
| `windows_soft_popup_auto_close_sec` | `Option<u32>` | `None` | `[我的默认决策]` 轻提醒右下角卡片自动收起秒数（`None` 或 `0` = 不自动关闭；可选 `5..=300`，防止错过重要提示，同时允许用户或 AI 设为例如 `15` 秒自动收起） |
| `sound_preset` | `ReminderSoundPreset` | `"chime_soft"` | 轻提醒音效：`chime_soft \| bell_crisp \| marimba \| zen_bowl \| alarm_pulse \| custom \| silent` |
| `strong_sound_preset` | `ReminderSoundPreset` | `"alarm_pulse"` | 强提醒音效：同上枚举 |
| `sound_volume` | `f64` | `0.8` | 校验范围 `0.0..=1.0` |
| `custom_sound_file` | `Option<String>` | `None` | 位于 `<app_data_dir>/sounds/` 内的安全单段文件名（禁止路径穿越） |
| `custom_sound_name` | `Option<String>` | `None` | 导入的原始展示名称（如 `morning.mp3`） |
| `android_local_alarm_enabled` | `bool` | `true` | Android 端 Faro 本地闹钟/通知总开关（与系统日历同步独立双开/单选，彻底防双响） |
| `android_calendar_sync_enabled` | `bool` | `false` | Android 系统日历同步总开关（需用户授权限后开启） |
| `android_calendar_id` | `Option<i64>` | `None` | 指定同步写入的系统日历 ID（`None` 自动选主可写日历；设置页支持下拉选择） |
| `android_calendar_reminder_minutes` | `u32` | `10` | 无独立提醒的任务写入手机系统日历时的默认提前提醒分钟数（`0..=1440`） |
| `android_calendar_sync_all_day` | `bool` | `true` | 全天任务是否同步到系统日历 |
| `android_calendar_sync_horizon_days` | `u32` | `30` | 向前投影同步天数（`7..=90`） |

- **提醒默认值与调度器联动**：
  - `[我的默认决策]` `default_all_day_reminder_time` 采用**创建时默认值 + 空值动态兜底**：`TaskRepo::create` 在新建全天任务且提醒未指定 `fixed_time` 时，读取 `app_preferences.default_all_day_reminder_time` 写入 `task_reminders.fixed_time`（不静默改动历史已建任务，并保持与旧同步端及既有单测 100% 兼容）；若遇到 `fixed_time IS NULL` 的全天提醒，`ReminderScheduler` 同样回退读取 `app_preferences.default_all_day_reminder_time`。
  - `ReminderScheduler` 读取 `app_preferences.reminder_auto_escalate_on_snooze` 控制二次稍后提醒是否升级为强提醒，并在构建 `DueReminder` 时自动填充 `rendered_title` / `rendered_body`。

---

### 模块 2：AI 全权掌控接口（外部 MCP + `faro` CLI，零 App 内聊天框）

#### 2.1 权限与安全边界（严格守住用户 A1 决策）
- **完全保护（不可经 MCP/CLI 读取明文或写入/轮换）**：
  - `sync_vault_key` / E2EE 恢复码（MCP 不提供导出/导入接口）
  - `ai_provider_config.api_key`
  - `mcp_access_config` 的 `read_token` / `read_write_token`
  - `sync_webdav_config.password`
- **全面开放（支持读 / 局部 Patch 写 / 按分区重置，支持 `Read` vs `ReadWrite` Token 隔离）**：
  - `theme`（`ThemeConfig` 全部字段，含预设应用、明暗、强调色、圆角、字号、密度、模块可见性、液态/毛玻璃风格、4 档氛围）
  - `local_appearance`（`LocalAppearanceConfig` 全部字段，含壁纸路径、模糊、压暗、窗口透明度、三态侧边栏、胶囊样式与锁定）
  - `preferences`（`AppPreferences` 全部字段）
  - `reminder_settings`（`DeviceReminderSettings` 全部字段，含导入本机音频文件路径 `import_custom_sound_path` 自动安全复制到 `<app_data_dir>/sounds/`）
  - `ai_provider_public`（**严格只读**：仅随 `get_settings` 返回脱敏状态 `{ enabled, preset, base_url, model, has_api_key }`，`update_settings` / `reset_settings` 明确拒绝修改 `ai_provider`，从根源杜绝通过篡改 `base_url` 转发窃取本机 `api_key`）
  - `autostart`（Windows 端可读写开机自启状态；`FaroApp.exe` 启动时将自身绝对路径写入本机 `app_meta` 键 `"desktop_exe_path"`，确保无论经宿主 `/mcp` 还是离线 `faro.exe mcp` / `faro settings set` 开启自启，均准确写入 `"<FaroApp.exe>" --silent` 到 `HKCU\...\Run\Faro` 并清理旧 `DidaLike` 项，绝不误写 `faro.exe`）
  - **全部业务实体**：任务（查/详情/建/改/删/恢复/完成/诊断/预备草稿/批量规划）、清单（查/建/改/删）、标签（查）、习惯（查/建/改/归档/打卡）、日历（范围查询/空闲时段）、专注（统计查询）、心愿（查/建/改/删/兑现）、记忆（查/写/改/删）、倾倒盒（查/写/整理）、撤销历史（查/一键回滚）。

#### 2.2 完整 MCP 工具清单（39 个强类型工具：`13 Read + 26 ReadWrite`，`crates/dida-core/src/mcp.rs`）

| 分类 | Read（13 个 · 只读 Scope 可调用） | ReadWrite（26 个 · 需读写 Scope） |
| :--- | :--- | :--- |
| **全局设置（3）** | `get_settings`（支持按 `sections` 过滤或全量返回，含 `ai_provider_public` 等敏感项只读脱敏摘要） | `update_settings`（支持 `theme` / `local_appearance` / `preferences` / `reminder_settings` / `autostart` 局部 JSON Merge Patch + 强类型校验）、`reset_settings`（按 section 恢复默认） |
| **任务与日程（9）** | `list_tasks`、`get_task` | `create_task`（支持完整字段：时间、全天、提醒列表、重复规则、专属提醒语、抗拒度、草稿、标签、初始子任务）、`update_task`、`delete_task`、`restore_task`、`complete_task`、`diagnose_task`、`attach_prep_draft` |
| **规划与日历（3）** | `get_calendar_range`、`find_free_slots` | `batch_plan`（原子执行批量增改完删，支持 `dry_run`、`strict` 冲突拦截与整批撤销） |
| **清单与标签（4）** | `list_lists`（同时返回文件夹与标签统计） | `create_list`、`update_list`、`delete_list` |
| **习惯（5）** | `list_habits`（含指定日期打卡状态与连击） | `create_habit`、`update_habit`、`archive_habit`、`checkin_habit` |
| **专注与心愿（6）** | `get_focus_stats`、`get_wish_summary` | `create_wish`、`update_wish`、`delete_wish`、`redeem_wish` |
| **记忆、倾倒盒与撤销（9）** | `get_focus_brief`、`list_memories`、`list_brain_dumps`、`list_undo_history` | `upsert_memory`、`update_memory`、`delete_memory`、`ingest_brain_dump`、`undo_batch` |

*(总计 39 个精确语义工具，覆盖 100% 非密钥应用配置与业务 CRUD；完全向后兼容既有 12 个工具的全部参数与返回结构。)*

#### 2.3 `faro mcp`（stdio）宿主代理、实时热刷新修复与设置变更撤销
- **`faro mcp`（stdio）智能代理宿主 IPC（`[我的默认决策]`）**：`run_mcp_stdio` 在未显式隔离 `--db` 时，优先探测运行中的 `ipc.json` 并将每条 JSON-RPC 请求转发至宿主 `POST /mcp`（使用本机 IPC Bearer Token），使外部 Agent 通过 stdio 修改任何设置或任务也能立刻触发桌面 UI 热刷新与提醒重排；仅当宿主未运行时无缝回退直连 SQLite。
- **修复 `handle_mcp_request` 返回值**：新增 `handle_mcp_request_with_meta(...) -> McpDispatchOutcome { response: Option<Value>, mutated: bool, appearance_changed: bool, reminders_changed: bool }`（保留原 `handle_mcp_request` 包装兼容单测）。
- **`ipc_server.rs` 联动**：不再仅靠 `SyncEngine::latest_seq` 判断变更！只要 `outcome.mutated == true`：
  - 推送 `dida://data-changed`；
  - 若 `appearance_changed`，推送 `dida://widget-style-changed` 并在主窗口存在时调用 `windows::apply_main_backdrop_from_db` 立即刷新 Windows 原生 Mica/Acrylic 玻璃；
  - 若 `reminders_changed`，立即调用 `reminders::notify_worker` 唤醒后台提醒线程按新配置重新排期。
- **本机/同步设置撤销**：`update_settings` / `reset_settings` 在修改设置前将旧设置快照写入局部可撤销批次（`undo_batches` 支持 `settings_patch` 快照回滚），让用户对 AI 改的任何设置都能一键点「撤销历史」还原！

#### 2.4 `faro` CLI 与 Agent Skill 同步扩展（严格保持既有 CLI 零破坏兼容）
- `crates/dida-cli` 新增与扩展子命令（全部支持 `--json` 且通过宿主 IPC 优先转发，不破坏既有 `faro list` 任务查询与 `faro add` / `faro update` 顶层命令）：
  - `faro settings get [--section theme|local|preferences|reminders|all]`
  - `faro settings set --json '<patch>'` / `--file <path>`（附常用快捷 flag：`--color-mode`、`--calendar-mode`、`--animation-level`、`--sound-preset`、`--win-toast`、`--win-popup`、`--autostart`）
  - `faro settings reset --section <name>`
  - `faro lists ls|add|update|delete`（使用复数 `lists` 管理自定义清单，与既有 `faro list` 任务列表零冲突）
  - `faro habits status|ls|add|update|archive|checkin`（扩展既有复数 `faro habits`，同时注册 `habit` 为隐藏别名）
  - 顶层 `faro add` / `faro update` 新增 `--reminder-message <TEXT>`；`faro task restore <ID>` 与既有 `attach-prep` / `diagnose` 并列。
- 同步迁移并更新 `skills/faro-agent/SKILL.md`（取代旧 `skills/dida-agent/SKILL.md`），文档与命令示例全部统一为 `faro`，完整列出 39 个 MCP 工具、设置 Schema 键名与 CLI 用法。

---

### 模块 3：主页双态日历卡片（大数字 ↔ 小数字）与直达日历日视图

#### 3.1 `DeskCalendarCard.tsx` 重构
- **顶部栏**：保留左端台历装订孔与状态标（`今日日历` / `日历预览`），右侧增加**紧凑液态分段切换胶囊**：
  - `大数字`（单日图标 + 文案）：一页一天
  - `小数字`（月格图标 + 文案）：一页一月
  - 切换时立刻更新本地状态并持久化到 `app_preferences.desk_calendar_mode`（防抖保存，支持 AI 远程切换后实时同步）。
- **大数字形态（一页一天）**：
  - 左侧超大字号日期数字（`tabular-nums`）、月份 + 星期、农历与法定节假日/调休徽标（复用法定节假日逻辑，清晰标注「休」「班」）。
  - 右侧完成进度圆环 + 「回今天」+ 左右翻页箭头 + 「查看日程」按钮（点此也直达日历日视图）。
  - 支持左右方向键 / 触控左右轻滑翻页。
  - **丝滑 3D 翻页动画**：见模块 6（拟真上铰链 3D 纸张翻转 + 动态折痕阴影 + 弹性落位）。
- **小数字形态（一页一月迷你月历）**：
  - 顶部显示 `YYYY年M月`、左右切月箭头、`回今天` 按钮和简短「点日期直达日程」提示。
  - 7 列紧凑网格（周一至周日，与 `MonthGrid` 一致），每格展示：
    - 公历日号（当天高亮强调色胶囊，非本月日期淡化）
    - 农历初一/节气/节假日微字（受 `calendar_show_lunar` 控制，极紧凑不拥挤）
    - 任务指示微点（按当月 `api.calendarRange(firstGridDate, lastGridDate, timezone)` 轻量化聚合：1–3 个微点或数量提示，反映当天有待办/已完成状态）
  - **点击交互（严格按 A2 决策）**：点击任意日期格立即调用：
    ```ts
    setActiveView({ key: "calendar", initialDate: clickedDate, initialMode: "day" })
    ```
  - 切月时使用方向感知的 3D 纸页横移翻页动画；大数字 ↔ 小数字切换使用平滑容器高度与透明度弹性过渡。

#### 3.2 `ActiveView` 与 `CalendarView.tsx` 联动升级
- `apps/app/src/stores/appStore.ts` 扩展：
  ```ts
  | { key: "calendar"; initialDate?: string; initialMode?: CalendarMode }
  ```
- `apps/app/src/components/calendar/CalendarView.tsx`：
  - 接收 `initialMode`（默认回退 `app_preferences.calendar_default_mode`）与 `initialDate`。
  - 当外部通过 `setActiveView({ key: "calendar", initialDate, initialMode: "day" })` 跳入时，同步更新 `mode` 与 `anchorDate`（即使当前已在日历页也能重新定位），并清晰高亮当日时间线与全天任务栏。

---

### 模块 4：Windows 右下角无焦点弹窗、自定义音效与跨端系统通知/日历同步

#### 4.1 Windows 右下角无焦点弹窗（`windows.rs` + `desktop_win.rs`）
- **定位计算（纯 Win32，零新依赖）**：
  - 在 `desktop_win.rs` 使用 `windows-sys` 调用 `SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rect, 0)` 获取主显示器可用工作区（物理像素，自动扣除底部/侧面任务栏区域）。
  - 结合当前窗口 DPI 缩放系数（`win.scale_factor()`）换算弹窗物理宽高，计算右下角坐标：
    `x = work_right - phys_w - (16 * scale)`, `y = work_bottom - phys_h - (16 * scale)`（并钳制不小于 `work_left` / `work_top`）。
- **无焦点弹出机制**：
  - 弹窗创建时默认 `.visible(false)`、`.always_on_top(true)`、`.skip_taskbar(true)`、`.decorations(false)`、`.transparent(true)`，**绝不调用 `.center()`**。
  - 若 `settings.windows_popup_steal_focus == false`（默认）：
    - 在 Win32 层为窗口扩展样式追加 `WS_EX_NOACTIVATE`（通过 `GetWindowLongPtrW(GWL_EXSTYLE)` + `SetWindowLongPtrW`）；
    - 使用 `SetWindowPos(hwnd, HWND_TOPMOST, x, y, phys_w, phys_h, SWP_NOACTIVATE | SWP_SHOWWINDOW)` 直接在右下角置顶呈现，**完全不抢夺前台应用焦点**，用户点击按钮时仍能正常响应交互！
  - 若窗口已经打开且来了新提醒：仅更新位置与事件负载（不抢焦点）。
- **视觉与动效（`StrongAlertWindow.tsx`）**：
  - 尺寸精简优雅：`400 × 310`（适应右下角通知卡片比例，内容紧凑无滚动溢出）。
  - 卡片入场动画：右侧/底部弹性滑入（`x: 24, y: 10, opacity: 0 → x: 0, y: 0, opacity: 1`）。
  - 展示内容：
    - 渲染后的自定义标题与正文（含专属提醒语 / 第 0 步提示）
    - 按钮完全驱动于 `AppPreferences`：「开始专注（`default_focus_minutes` 分钟）」「先试 `default_icebreaker_minutes` 分钟破冰」「稍后提醒（动态渲染 `reminder_snooze_presets` 按钮组）」「完成任务」「关闭提醒」
    - 轻提醒若设置了 `windows_soft_popup_auto_close_sec > 0`，显示一条柔和倒计时进度条，鼠标悬停自动暂停倒计时，结束自动关闭窗口（不标记完成、仅关闭当前卡片）。

#### 4.2 Windows 系统通知（Toast）与独立分发路由（`reminders.rs` + `desktop_win.rs`）
- **全面清理旧名残留**：将以下面向用户的历史 `DidaLike` / `dida` 标识全部统一为 `Faro` / `faro`：
  - 托盘：`tray.rs` 菜单项 `"退出 Faro · 澄屿"`、默认 Tooltip `"Faro · 澄屿"`；
  - 子窗口标题：`windows.rs` 统一为 `"Faro · 番茄胶囊"`、`"Faro · 快速添加"`、`"Faro · 日程提醒"`；
  - Windows Toast 与自启：`reminders.rs` 去除 `"DidaLike 提醒"` 改走自定义模板（默认 `"Faro 提醒 · {{任务名}}"`）；`desktop_win.rs` 自启注册表改用 `"Faro"` 并兼容清理旧 `"DidaLike"` 项；
  - 同步与备份：`SettingsBackupTab.tsx` 导出文件名改为 `faro-backup-YYYY-MM-DD.json`；默认设备名改为 `"Faro Desktop"` / `"Faro Client"`；局域网配对二维码改为 `faro://pair?...`（解析端同时兼容旧 `didalike://pair?...`）；
  - AI / MCP 与文档：`mcp.rs` `serverInfo.name` 改为 `"faro-mcp"`；新增/迁移 `skills/faro-agent/SKILL.md`，文档与示例命令全部使用 `faro`。
- `dispatch_due_reminder` 按 `DeviceReminderSettings` 路由：
  1. `policy == Silent` → 直接跳过。
  2. `effective_strong = (due.mode == Strong || due.escalated_strong) && policy != SoftOnly`。
  3. **Windows 系统 Toast**：当 `windows_system_toast_enabled && ((effective_strong && windows_system_toast_for_strong) || (!effective_strong && windows_system_toast_for_soft))` 时发送 WinRT Toast，标题取 `due.rendered_title`、正文取 `due.rendered_body`。
  4. **右下角交互卡片**：当 `windows_popup_enabled && ((effective_strong && windows_popup_for_strong) || (!effective_strong && windows_popup_for_soft))` 时弹出右下角窗口。
  5. `Ongoing` 模式继续更新托盘悬浮提示（使用 `"Faro · 澄屿"` 前缀）。

#### 4.3 完整自定义提醒音效体系（Win / Android 清晰分工）
- **内置 5 套纯 Web Audio 合成音效**（0 额外二进制体积，用于 **Windows 右下角弹窗**及双端设置页试听，支持音量 `0..1`）：
  1. `chime_soft`（澄屿柔铃 — 温和双音正弦泛音，轻提醒默认）
  2. `bell_crisp`（清脆风铃 — 明亮三连音短钟）
  3. `marimba`（木琴节拍 — 轻快上行三音）
  4. `zen_bowl`（静心颂钵 — 长余韵低频共鸣）
  5. `alarm_pulse`（紧迫脉冲 — 强提醒默认，清晰醒目不刺耳）
  - 另含 `silent`（静音）与 `custom`（已导入本地音频）。
- **本地音频文件导入与安全播放**：
  - 前端设置页通过 `<input type="file" accept=".mp3,.wav,.ogg,.m4a,.flac,audio/*">` 选择本地音频（≤ 5 MB），转为 Base64 调用 Tauri 命令 `reminder_sound_import(filename, bytes_base64)`。
  - Rust 侧校验扩展名白名单与大小上限，写入 `<app_data_dir>/sounds/custom.<ext>`（自动清理旧自定义音频，防止冗余堆积），更新 `device_reminder_settings.custom_sound_file` 与 `custom_sound_name`。
  - 另提供 `reminder_sound_read_data_url()` 返回 `data:audio/<mime>;base64,...`；在 `tauri.conf.json` CSP 增补 `media-src 'self' data: blob:`。Windows 弹窗与设置页「试听」按钮统一通过 HTML5 `Audio` 播放并应用 `sound_volume`（强提醒按间隔循环直到用户交互，轻提醒播一次）。
  - 同步提供 `reminder_sound_clear()` 删除本地音频并回退默认预设；AI 通过 `update_settings` 的 `import_custom_sound_path` 也可直接传入本机合法音频路径完成导入。
- **Android 端原生音频边界（按用户确认）**：
  - Android 锁屏强提醒（`StrongAlarmActivity.kt`）在 `strong_sound_preset == "custom"` 且本机存在 `<dataDir>/sounds/custom.<ext>` 时，使用原生 `MediaPlayer`（`USAGE_ALARM` + `setVolume(vol, vol)` + `isLooping = true`）播放用户导入的自定义音频；为 `silent` 时静音仅震动；其他预设回退系统原生闹钟铃声（`RingtoneManager.TYPE_ALARM`）。
  - Android 轻提醒沿用澎湃 OS 原生系统通知音，不在 Kotlin 侧构建冗余 PCM 合成器或重建通知渠道，守住 APK 轻量化红线；Android 设置页文案清晰标注上述分工。

#### 4.4 Android 澎湃 OS 4 系统日历提醒同步（`CalendarContract`）与原生闹钟全量对齐
- **权限配置**：
  - `apps/app/src-tauri/gen/android/app/src/main/AndroidManifest.xml` 新增：
    ```xml
    <uses-permission android:name="android.permission.READ_CALENDAR" />
    <uses-permission android:name="android.permission.WRITE_CALENDAR" />
    ```
  - `HyperOsHelper.kt` & `MainActivity.kt`：在 `getPermissionStatusJson()` 新增 `calendarGranted: Boolean`，提供 `requestCalendarPermissions()` 动态申请运行时权限（若已被永久拒绝则跳转应用详情页），并向 WebView 暴露 `listWritableCalendarsJson()` 与 `triggerCalendarSync()` 两个桥接方法供设置页选择目标日历账户与即时触发同步。
- **增量 FFI 接口（`crates/dida-ffi`）**：
  - 新增 2 个极轻量 JNI 接口（总数 `20 → 22`，体积增量可忽略），并扩展现有 `list_upcoming_reminders_json`：
    1. `get_device_reminder_settings_json(db_path)`：供 Kotlin 读取 `android_local_alarm_enabled`、`android_calendar_sync_*`、`strong_sound_preset`、`custom_sound_file`、`sound_volume` 与 `policy`。
    2. `list_calendar_sync_events_json(db_path, horizon_days, tz)`：投影未来 N 天**全部未完成的带日期/时间任务**（全天任务受 `android_calendar_sync_all_day` 控制；含重复实例、起止时间、全天标识、已渲染的自定义标题/正文与 `reminder_offsets_minutes: Vec<u32>` — 若任务自身配置了提醒则精确映射其提前分钟数，若无提醒则使用 `android_calendar_reminder_minutes` 默认提前量）。
    3. 扩展 `list_upcoming_reminders_json` 返回结构：透传 `rendered_title`、`rendered_body`、以及当前生效的 `snooze_presets`、`auto_escalate_on_snooze`、`default_focus_minutes`、`default_icebreaker_minutes` 与本地闹钟开关状态。
- **双通道独立防双响**：
  - `AlarmScheduler.kt` 与 `AlarmReceiver.kt` 遵守 `android_local_alarm_enabled`（独立于 `android_calendar_sync_enabled`）：当 `android_local_alarm_enabled == false` 时取消全部本地定时闹钟且不弹本地通知，用户可自由组合「仅本地闹钟 / 仅手机系统日历 / 两者双开」。
- **原生 `CalendarSyncManager.kt`**：
  - **严格所有权隔离**：所有由 Faro 写入的系统日历事件均设置 `Events.CUSTOM_APP_PACKAGE = context.packageName` 与 `Events.CUSTOM_APP_URI = "faro://occ/<taskId>::<occKey>"`，并在 `SharedPreferences("faro_calendar_sync")` 记录 `occKey -> systemEventId` 及内容哈希。
  - **目标日历选择**：优先使用 `device_reminder_settings.android_calendar_id`（用户可在设置页从 `listWritableCalendarsJson()` 列表中自选小米日历/本地日历/账户日历），为 `None` 或失效时自动回退主可写可见日历。
  - **幂等对齐算法**：
    - 仅查询 `CUSTOM_APP_PACKAGE = context.packageName` 的事件进行增删改比对，**绝不读取或修改用户其他日历事件**。
    - 对比新投影列表：新增的写入 `CalendarContract.Events` + `CalendarContract.Reminders`（按每条事件的 `reminder_offsets_minutes`）；哈希变化的更新事件与提醒；已完成/删除/移出窗口的仅删除对应 Faro 托管事件。
    - 用户关闭「同步到系统日历」开关时，立即清理所有 Faro 托管事件，不留垃圾日程。
  - **触发时机**：在 `DidaExecutors.io` 后台单线程串行执行（加防抖），于任务变更（`dida://data-changed`）、Wi-Fi 同步拉取、App 恢复前台、`BootReceiver` 及设置切换时触发。
- **Android 原生锁屏强提醒与通知栏全量动态对齐（按用户确认）**：
  - `AlarmScheduler.kt` 将 `rendered_title`、`rendered_body`、`snooze_presets`（整数数组）、`auto_escalate_on_snooze`、`default_focus_minutes`、`default_icebreaker_minutes` 写入 PendingIntent Extras。
  - 重构 `StrongAlarmActivity.kt` + `activity_strong_alarm.xml`：
    - 展示 `rendered_title` 与 `rendered_body`；
    - 稍后按钮容器改为动态流式/等宽生成（按 `snooze_presets` 1–6 项动态渲染，点击后按对应分钟数推迟）；
    - 按 `auto_escalate_on_snooze` 动态展示/隐藏「二次自动升级强提醒」提示；
    - 主按钮标注 `开始专注（{default_focus_minutes} 分钟）`，并新增**「先试 {default_icebreaker_minutes} 分钟破冰」**按钮（通过 FFI `start_icebreaker_5m` 扩展支持自定义分钟数并直达 App 专注页）；
    - 音频按上述规则支持 `MediaPlayer` 播放导入音频 + 音量控制。
  - `AlarmReceiver.kt` 通知栏同步使用 `rendered_title` / `rendered_body`，「稍后」快捷按钮取 `snooze_presets.first()`（默认 10 分钟）并按 `auto_escalate_on_snooze` 动态显示文案。

---

### 模块 5：创建任务即配齐全部细节（渐进式快添卡片 & 交互理顺）

#### 5.1 任务页渐进式展开快添卡片（`TaskListView.tsx` 拆出独立组件 `TaskComposerCard.tsx`）
- **默认态（一行简洁，不占列表空间）**：
  - 输入框支持实时防抖（150ms）调用 `api.quickCaptureParse`，自动识别中文日期、时段、优先级、`#标签` 并以可点击胶囊预览。
  - 用户一旦手动点选某个芯片（日期/时间/优先级/标签等），标记该字段为 `manualDirty`，后续继续打字修改标题时绝不被 NLP 覆盖！
- **快捷芯片工具条（输入框聚焦或点击图标即展开/常驻紧凑一行）**：
  - **日期与时间弹窗**：快捷按钮（今天 / 明天 / 后天 / 下周一 / 无日期）+ 日期选择器 + 全天开关 + 开始/结束时间选择。
  - **提醒弹窗**：无提醒 / 准时 / 提前 5·10·15·30·60 分钟 / 固定时刻 + 模式切换（轻提醒 / 强提醒 / 常驻）+ 支持添加多条提醒。
  - **重复规则**：直接复用既有 `CustomRecurrencePicker`。
  - **清单选择器**：带彩色圆点，默认继承当前清单视图或 `app_preferences.default_task_list_id`。
  - **优先级**：复用 `PriorityPicker`，默认继承 `app_preferences.default_task_priority`。
  - **抗拒度**：`L1 顺手 / L2 精英 / L3 Boss` 三态切换，默认继承 `app_preferences.default_task_resistance`。
  - **标签选择器**：点选已有标签或即时输入新标签。
  - **「更多细节」按钮**：点击后通过 `SmoothCollapse` 原地丝滑展开高级面板。
- **「更多细节」展开区**：
  - **专属提醒语（`reminder_message`）**：单行输入，提示「留空则使用全局提醒模板」。
  - **第 0 步破冰动作（`micro_step_0`）**：方便给 `L2/L3` 任务顺手写下最小启动步。
  - **备注（`notes_md`）**：多行紧凑 Markdown 文本区。
  - **初始子任务**：行内回车连续追加多条子任务草稿（可删改），主任务提交后立即连同子任务一并创建。
- **提交与复位**：
  - 按 `Enter`（备注多行框外）或点「添加」一次性提交完整 `CreateTaskInput`（含全部已选细节 + 初始子任务），成功后平滑复位表单、清空草稿并收起高级区。
- **详情抽屉 100% 对等**：`TaskDetailDrawer.tsx` 同步新增「专属提醒语」字段编辑，确保创建后与创建时字段完全一致。

#### 5.2 配套交互人性化打磨
- **全局快添窗（`QuickCaptureBar.tsx`）**：高度适度弹性适配，在底部芯片栏支持直接点击切换优先级、日期（今天/明天/清除）、默认提醒开关（准时轻/强提醒）与归属清单，不再“只能看不能调”。
- **日历拖拽新建时间块（`CalendarView.tsx`）**：拖拽松手后不再盲目以 `"新时间块"` 静默落库，改为弹出轻量锚定快添浮层（带已预填起止时间 + 标题输入框 + 提醒/优先级快捷芯片，回车创建、Esc 取消）。
- **设置中心分组清晰化（`SettingsAppearanceModal.tsx`）**：保持左侧固定窄导航清爽不拥挤，升级/微调为清晰分组：
  1. `外观与动效`（原外观 + 新增「动画强度档位」「主页日历默认形态」）
  2. `提醒与个性化`（原桌面与提醒升级：Win 右下角卡片/系统通知独立开关、不抢焦点开关、轻提醒自动收起、音效预设/本地音频导入/音量试听、全局提醒标题/正文模板编辑器与实时预览、稍后档位与默认专注/破冰/新建任务默认值；Android 端额外展示「系统日历同步」独立卡片与权限状态）
  3. `数据与同步`（保持既有局域网/WebDAV/备份/主题 JSON）
  4. `AI 与记忆`（保持既有记忆灯塔、BYOA MCP 网关说明更新为 39 工具全量控制、可选单点 AI）

---

### 模块 6：深度动效优化体系（丝滑质感流，0 常驻显存）

#### 6.1 三档动画强度与系统无障碍适配
- 读取 `app_preferences.animation_level`（叠加 `prefers-reduced-motion: reduce` 强制降级为 `minimal`）：
  - **`smooth`（默认 · 丝滑质感流）**：类 Apple / 澎湃 OS 流体弹簧曲线（`stiffness: 340, damping: 32, mass: 0.85`），干脆利落、无多余回弹晃动。
  - **`vivid`（炫酷视效）**：更显著的 3D 景深角度（`rotateX/Y`）、微视差位移动画、页折高光扫过与弹性阻尼。
  - **`minimal`（极简轻动效）**：仅保留 120ms 轻柔淡变，无位移与 3D 旋转，极致省电。
- 通过统一 `MotionProfile` 上下文或工具函数从 `useThemeStore` / `usePreferencesStore` 注入到 `MotionPrimitives.tsx`，**所有动画均只使用 GPU 合成属性（`transform`、`opacity`、`clip-path`）**，严禁对页面容器施加动画 `filter: blur()` 或常驻定时器。

#### 6.2 方向感知主视图切页（`App.tsx`）
- 为所有顶级视图定义稳定序位：
  `tasks (0) → calendar (1) → eisenhower (2) → pomodoro (3) → wishes (4) → completed (5) → trash (6)`。
- 记录上一次视图序位计算 `navDirection (-1 | 1)`：
  - 使用 `<AnimatePresence mode="wait" initial={false} custom={navDirection}>`（极快 110ms 离场 + 流体弹簧入场，避免双完整视图同时挂载引起的滚动条跳动或布局抖动）。
  - 入场/离场采用方向性微位移（`±20px`）+ 微景深缩放（`0.986 → 1`）+ 透明渐变；同属任务页内的范围切换（收集箱/今天/最近7天）保留内容区轻量化过渡与液态镜头滑块 `layoutId`。

#### 6.3 拟真 3D 日历翻页（`DeskPageFlip`）
- 升级 `DeskCalendarFlip`：
  - **大数字日翻页**：顶部装订轴作为 `transformOrigin: "50% 0%"`，在 `perspective: 1400px` 下执行真实翻折角度（`smooth`: ±16°, `vivid`: ±28°），叠加一层纯 CSS 瞬时高光/折痕暗影层（仅在翻页动画期间存在，随退出帧卸载），呈现纸张翻掀的顺滑体积感。
  - **小数字月历切月**：水平纸叠滑移 + 轻微纵深缩放（`translateX(±28px) scale(0.975)`），干脆利落。
  - **大数字 ↔ 小数字变形**：`AnimatePresence mode="wait"` + `layout` 平滑高度展开/收拢，不产生下方任务列表生硬跳变。

---

## 五、我的默认决策清单（供审阅确认）

以下非阻塞细节按合理默认落地，如有偏好可直接改：
1. **单任务专属提醒语优先级**：若某任务填了 `reminder_message` 而全局正文模板未写 `{{自定义语}}`，自动以任务专属提醒语优先作为正文，避免用户填了却看不到。
2. **轻提醒自动收起默认不强制关闭**：`windows_soft_popup_auto_close_sec` 默认 `None`（需手动点操作或关闭，防止离开工位错过），但设置页和 AI 均可自由改为 `10 / 15 / 30` 秒自动收起。
3. **本地导入音频体积与格式**：允许 `mp3 / wav / ogg / m4a / flac`，上限 `5 MB`，导入后拷贝到 `<app_data_dir>/sounds/`，确保原文件被移动删除后提醒依然响铃。
4. **AI 改设置的撤销方式**：复用现有「撤销历史」抽屉，将 AI 每次 `update_settings` / `reset_settings` 记录为一条可回滚批次（保存修改前完整 JSON 快照），一键恢复原状。
5. **日历拖拽新建时间块**：改为弹出轻量锚定快添浮层（自动带入拖拽出的起止时间），不再静默落库 `"新时间块"`。
6. **Faro 品牌收口范围**：全部用户可见界面、通知、托盘、子窗口、导出文件名、配对链接、MCP 服务名与 Skill 统一为 `Faro` / `faro`；但保留现有数据库目录与 Android `applicationId` 以实现无缝覆盖升级不丢数据（如果你希望连底层包名/目录/crate 名也整体重命名，可随时告诉我）。
7. **AI 安全防泄密护栏**：`ai_provider` 在 MCP 中保持严格只读（禁止通过改 `base_url` 转发窃取本机 `api_key`）。
8. **`faro mcp`（stdio）热刷新与离线自启路径**：stdio MCP 在 `FaroApp.exe` 运行时自动转发宿主 `/mcp` 实现界面秒级热刷新；`FaroApp.exe` 启动时记录本机自身路径，确保离线改开机自启绝不会误注册 `faro.exe`。
9. **全天默认提醒时刻不回溯扰动旧任务**：`default_all_day_reminder_time` 应用于新建全天任务与空值兜底，不会擅自挪动用户已经建好的旧任务时刻。
10. **CLI 零破坏兼容**：清单管理使用 `faro lists`（避开已有任务查询命令 `faro list`），习惯管理扩展既有 `faro habits`，顶层 `faro add` / `faro update` 保持原位。

---

## 六、留给实现阶段决定的细节（Left to the Builder）

- 5 套内置 Web Audio 合成音效的具体频率包络与时长微调。
- 渐进式快添卡片内各 Popover 的精确宽度、边距与窄屏（澎湃 OS 4 竖屏）响应式折叠断点。
- `CalendarSyncManager.kt` 内 `ContentResolver` 批量查询与哈希计算的内部辅助类拆分。
- 各层单元测试与集成测试的具体用例组织方式。

---

## 七、验收标准与体积/性能红线

1. **后端 & FFI & CLI 全绿**：
   - `dida-core`（含 Migration `0007`、`AppPreferences` 同步白名单、`DeviceReminderSettings` 隔离、`render_reminder_text`、39 个 MCP 工具读写/鉴权/撤销/安全边界测试）全通过；
   - `dida-ffi`（22 个 JNI 导出 + 日历同步投影与动态提醒元数据接口）全通过；
   - `dida-cli`（`faro settings/lists/habits` 新命令 + stdio MCP 宿主转发）全通过；
   - `dida-app --features custom-protocol`（右下角工作区坐标计算、无焦点窗口策略、Toast/Popup 独立路由、音频导入校验、MCP 本机设置热刷新）全通过。
2. **前端全绿**：`tsc --noEmit` 0 错误、`vitest run` 全通过、`vite build` 通过，覆盖双态日历切换与跳转日视图、渐进式快添与 NLP/手动防覆盖、动画强度与方向切换、设置中心全量新控件与右下角弹窗自定义模板/音效。
3. **跨端产物与资源红线**：
   - Windows `FaroApp.exe --silent` 静默启动保持 **WebView2 0 进程 / 0 MB**、Rust 宿主 Private **$\le 11\text{ MB}$**；
   - Windows 提醒弹窗确认出现在屏幕右下角任务栏上方且**不抢前台键盘焦点**；
   - Android 签名 `arm64-v8a` APK 稳控 **$\le 13\text{ MB}$**，`apksigner verify` 通过，**22 / 22** JNI 导出完整。
