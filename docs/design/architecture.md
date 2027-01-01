# Faro · 澄屿 基础架构设计文档

> **状态**：已落地并演进至 `0.8.0`  
> **适用范围**：核心引擎（`faro-core`）、Android JNI 桥接（`faro-ffi`）、命令行与 MCP（`faro-cli`）、桌面与移动端壳（`faro-app`）

---

## 1. 设计背景与目标

**Faro · 澄屿** 是一套**离线优先、免 VPN、零海外云、零服务器运维**的跨端个人效率套件，覆盖 Windows 桌面端、小米澎湃 OS 4（HyperOS 4）手机 / 平板端，以及面向外部 AI Agent 的本地 CLI 与 MCP 接口。

核心设计目标：
- **本地 SQLite WAL 单一事实源**：所有任务、日程、重复规则、专注记录、习惯、心愿、记忆与本地设置统一存储在设备端 SQLite（WAL 模式），无海外云或 Google 日历依赖。
- **完整日程与任务模型**：统一待办与时间块（收集箱 / 今天 / 最近 7 天 / 自定义清单 / 四象限）、嵌套子任务树、多节点混合提醒、公历/农历/中国法定工作日与按完成日顺延重复、独立习惯模块、计划 vs 实际联动番茄钟。
- **100% 本地提醒与端到端加密同步**：Windows 与澎湃 OS 4 均纯本地触发；同 Wi-Fi 下以 Windows 为局域网主机自动发现并加密实时同步（`ChaCha20-Poly1305`），可选标准 WebDAV（兼容坚果云）作为外网同步与云备份兜底。
- **AI Agent 一等公民**：零内置聊天框、零应用内 AI 联网依赖，通过纯 Rust `faro` CLI 与 `faro-mcp` 让外部私人 Agent 安全、透明、可撤销地读写日程与配置。
- **极致轻量与可定制视觉**：后台静默零 WebView2 进程、Android 单 `arm64-v8a` 单 `.so` 合并链接、通透毛玻璃/液态玻璃主题与低开销纯 GPU 合成动效。

---

## 2. 技术选型与仓库结构

采用 **Tauri v2 + Rust 共享核心 + React 19 / TypeScript 前端 + Kotlin 原生小组件与闹钟** 架构：

```text
.
├── crates/
│   ├── faro-core/          # 共享核心库：SQLite WAL、迁移、重复/农历/节假日、提醒、经济、记忆、MCP、E2EE 同步、设置目录
│   ├── faro-ffi/           # Android 单 .so 静态合并 JNI 桥接层（22 个原生导出函数，共享 Arc<FaroDb>）
│   └── faro-cli/           # 原生命令行与纯 Rust MCP stdio 代理入口（faro.exe）
├── apps/app/
│   ├── src/                # React 19 + TypeScript + Tailwind v4 + Motion 统一前端（桌面与触控响应）
│   └── src-tauri/          # Tauri v2 壳：Win32 无焦点提醒/托盘/悬浮胶囊/宿主 HTTP + Android 原生 Kotlin/XML
├── scripts/
│   └── build-android-apk.ps1  # Windows 本地 CLI 一键交叉编译、v2 签名与验签 arm64-v8a APK
├── skills/faro-agent/      # 外部 AI Agent 调用指南（SKILL.md）
└── docs/design/            # 架构与演进设计文档
```

### 关键架构决策
1. **Android 原生小组件与闹钟免唤醒 WebView**：`AlarmReceiver`、`StrongAlarmActivity`、`NotificationActionReceiver`、`CalendarSyncManager` 及三款原生桌面小组件通过 `faro-ffi`（`libfaro_app_lib.so`）直接调用 `faro-core` 操作共享 `Arc<FaroDb>`，零 WebView 冷启动、零业务逻辑重复，并自动推进重复规则与写入同步 OpLog。
2. **跨平台 TLS 与单 `.so` 控体积**：Windows 端使用 `native-tls`（Schannel），Android 端使用纯 Rust `rustls`；`faro-ffi` 作为 `rlib` 静态合并进 `libfaro_app_lib.so`，避免重复打包 SQLite、`chrono-tz` 与 `tyme4rs`。
3. **跨平台存储隔离**：Windows 默认数据目录为 `%APPDATA%\Faro\faro.db`，Android 为 `context.applicationContext.dataDir` 下的 `faro.db`，与 Tauri `app_data_dir()` 完全一致；签名包名为 `com.faro.app`。

---

## 3. 核心数据模型与领域规则

所有主键使用 `UUIDv7`（或时间有序 ID），时间戳存 UTC 毫秒整数（`i64`），同时保留本地浮点日期字符串（`YYYY-MM-DD`）用于全天任务与跨时区不变的重复日程。

### 3.1 统一任务与嵌套子任务（`tasks` / `lists` / `tags`）
- 无日期/时间的记录作为纯待办，附加 `start_date` / `due_date` 或 `start_at`~`end_at` 后自动投影进日历视图。
- 子任务是自引用的一等公民 `tasks` 记录（`parent_task_id`、`root_task_id`、`depth`），天然支持独立起止时间、提醒、优先级、标签、专注绑定与同步。
- 四象限默认动态映射：`important = (priority >= 2)`，`urgent = (今日到期 / 已逾期 / 24h 内或 #紧急)`，并保留 `quadrant_override` 手动覆写。

### 3.2 重复引擎与历史实例（`recurrence_rule` / `task_occurrences`）
- 支持公历标准周期、农历（`tyme4rs`，无三十默认取廿九、闰月默认不重复）、中国法定工作日与调休（`CN_WORKDAY` / `CN_HOLIDAY`）以及按完成日顺延（`AFTER_COMPLETION`）。
- 固定周期重复在窗口内动态投影，即使上一期漏勾，下一期依然照常提醒；通过确定性联合键 `(task_id, occurrence_key)` 记录完成/跳过与单次改期覆写，确保多端离线重复勾选幂等合并。

### 3.3 独立习惯（`habits` / `habit_logs`）与番茄专注（`focus_sessions`）
- 习惯独立建表、独立通知通道，按 `morning / afternoon / evening / anytime` 编排，永不产生红字逾期堆积。
- 番茄专注支持倒计时（到点可转心流正计时）与纯正计时，每次有效记录自动写入 `focus_sessions`，支持日/周视图「计划 vs 实际」对照展示。

### 3.4 本地提醒与澎湃 OS 4 保活
- 单任务支持多节点提醒与 `soft` / `strong` / `ongoing` 模式；通知栏与弹窗均支持完成、专注、5 分钟破冰与稍后提醒（二次稍后默认自动升强提醒）。
- Android 端强提醒采用 `setAlarmClock` + `FullScreenIntent`，配合 `BOOT_COMPLETED` / `TIME_CHANGED` 重排、HyperOS 权限自检引导（精准闹钟、通知与锁屏、自启动/后台弹出、无限制省电），并支持单设备独立提醒策略（全部 / 仅轻提醒 / 静音）。

---

## 4. 离线优先双向 E2EE 同步

- **OpLog + HLC 字段级 LWW**：所有业务变更在同一 SQLite 事务内写入状态表与 `sync_ops`（`op_id`、`hlc_ts`、`device_id`、`entity_type`、`entity_id`、`patch_json`），删除使用墓碑 `deleted_at`。离线多端并发修改同一任务的不同字段可无损合并。
- **局域网星型主通道**：Windows 端（含托盘静默态）提供本地同步服务并通过 mDNS（`_faro._tcp.local.`）广播；配对二维码协议为 `faro://pair?...`（6 位码经 KDF `faro-pair-v1:` 派生密钥做 AEAD 握手），传输全程采用 `ChaCha20-Poly1305` 端到端加密。
- **Android 锁屏 Wi-Fi 感知同步**：仅在连接已配对家用 Wi-Fi 时运行轻量 `SyncForegroundService` 维持低功耗 WebSocket，变更推达后通过 `faro-ffi` 落库并立即重排闹钟与刷新桌面小组件。
- **可选 WebDAV 兜底通道**：默认关闭，按设备隔离加密增量分片（`.faroenc`）写入远端 `/Faro/sync/`，友好兼容坚果云等标准 WebDAV 服务。

---

## 5. 数据导入导出与本地备份

- 支持滴答清单 CSV 导入、标准 `.ics`（`VEVENT` / `VTODO` 与 `RRULE`）导入导出，以及全量版本化 JSON 备份与恢复（`faro-backup-YYYY-MM-DD.json`）。
- 桌面端启动时自动滚动生成本地 JSON 备份，仅保留最近 7 份，密钥、API Key 与本机设备专属路径严格隔离不写入同步或明文导出。
