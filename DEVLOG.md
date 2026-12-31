# 开发日志（DEVLOG）

记录 **Faro · 澄屿** 从初期原型到当前正式发行版的架构演进、功能更新与关键工程问题记录。

- 设计文档：[初始架构（M1–M4）](docs/superpowers/specs/2026-12-25-didalike-design.md) · [抗拖延与 MCP 记忆灯塔（M5–M6）](docs/superpowers/specs/2026-12-30-m5-m6-antiprocrastination-byoa-design.md) · [AI 全量控制与体验重构（M7）](docs/superpowers/specs/2026-12-30-m7-ai-control-ux-reminders-design.md)

---

## 版本总览

| 阶段 | 日期 | 关键提交 | 核心内容 |
| :--- | :--- | :--- | :--- |
| **M7（v0.7.0）** | 2026-12-31 | `40acb59` | 39 工具全量 MCP 控制、双形态主页日历、右下角无焦点提醒与自定义音效/模板、Android 系统日历同步、渐进式建任务、三档 GPU 动效与 Faro 品牌统一 |
| **M5–M6** | 2026-12-30 | `7a27847` | 更名 **Faro · 澄屿**、抗拖延破冰与双轨心愿经济、纯 Rust MCP 网关与记忆简报、`--silent` 零 WebView2 托盘启动、7 日自动本地滚动备份 |
| **M4.5 桌面优化** | 2026-12-30 | `195ea32` | 修复 Windows WebView2 悬浮窗死锁、重构液态玻璃/4 档纯 CSS 氛围、三态胶囊侧边栏、任务页集成习惯栏、显存与后台内存深度瘦身 |
| **M4** | 2026-12-29 | `1239ac9` | 小米澎湃 OS 4 轻量 Android 客户端（单 `arm64-v8a` `.so` + 原生桌面小组件）、Cloudy 视觉语言、提醒直连专注与二次稍后升强 |
| **M3** | 2026-12-29 | `d6f9388` | 离线优先双向 E2EE 同步（`ChaCha20-Poly1305` + 字段级 LWW/HLC）、mDNS 局域网同步与坚果云兼容 WebDAV 混合同步 |
| **M2** | 2026-12-26 | `fc66cbe` | 提醒调度器、中文自然语言快添与全局快添窗、滴答 CSV / `.ics` / JSON 备份导入导出、自定义重复规则与 3D 统计图 |
| **M1** | 2026-12-25 | `4a2b5d5` | 离线 SQLite WAL 核心、任务/日历/农历节假日/习惯/番茄钟工作台、毛玻璃主题与本地 CLI |

---

## 当前发行版实测（v0.7.0）

| 维度 | 实测指标 |
| :--- | :--- |
| **Windows 客户端** | `FaroApp.exe` **9.70 MB**；`--silent` 静默开机态 **0 个 WebView2 进程**，Rust 宿主 **Private 4.12 MB / 工作集 5.55 MB** |
| **Windows CLI / MCP** | `faro.exe` **5.84 MB**（零 Node 依赖，支持直连宿主 `POST /mcp` 热刷新或离线直连 SQLite） |
| **Android 澎湃 OS 4 APK** | `Faro-HyperOS4-arm64-release.apk` **13.0 MB**（13,628,552 B，v2 签名，单 `arm64-v8a` `.so`，22 个 JNI 接口） |
| **自动化测试** | **307 / 307 全部通过**（前端 Vitest 103 + Rust `dida-core` 132 / `dida-ffi` 10 / `dida-cli` 21 / `dida-app` 41） |

---

## M7 — AI 全量控制、双形态日历与无打扰提醒（2026-12-31 · `40acb59`）

### 新增与改进
- **双层设置架构与模板引擎**：新增 SQLite Migration `0007`（任务专属字段 `reminder_message`），将设置拆分为跨端同步的 `AppPreferences` 与严格留在本机的 `DeviceReminderSettings`；提醒标题与正文支持变量模板（`{{任务名}}`、`{{时间}}`、`{{日期}}`、`{{清单}}`、`{{优先级}}`、`{{抗拒度}}`、`{{第0步}}`、`{{自定义语}}`）。
- **外部 AI 全量控制（39 个 MCP 工具 + CLI 对齐）**：MCP 工具扩展至 **39 个**（13 个只读 + 26 个读写，`serverInfo.name = "faro-mcp"`），覆盖全部非密钥设置以及任务、清单、习惯、心愿、日历、记忆、倾倒盒 CRUD，所有写入均支持原子事务与一键撤销。`faro mcp` 在桌面宿主运行时自动代理至本地 `POST /mcp`，改动即时热刷新 UI 与提醒调度；严格屏蔽一切明文密钥与 `ai_provider` 写入，并禁止将本地壁纸设为远端 `http(s)://` 地址。
- **双形态主页日历与日视图直达**：主页台历卡片支持「大数字（一页一天 3D 翻页）」与「小数字（一页一月迷你月历，含农历与任务微点）」切换；点击月历日期直接跳至日历页对应日期的**日视图**。日历拖拽创建时间块改为弹出锚定确认浮层，不再静默落库默认标题。
- **Windows 右下角无焦点提醒与自定义音效**：使用 Win32 `SPI_GETWORKAREA` 避让任务栏定位右下角（`400×310`），启用 `WS_EX_NOACTIVATE` 防止抢占前台键盘焦点；右下角交互卡片与 Windows 系统 Toast 拆分为独立开关，支持轻提醒自动收起（悬停暂停）；内置 5 套 Web Audio 合成提示音并支持导入 ≤ 5 MB 本地音频、调节音量与试听。
- **Android 系统日历同步与动态强提醒**：`dida-ffi` 扩展至 22 个 JNI 接口；新增 `CalendarSyncManager`，基于 `CUSTOM_APP_PACKAGE` 严格隔离托管事件，提供「本地闹钟」与「同步到手机系统日历」独立开关（含可写日历选择）；重构锁屏强提醒 `StrongAlarmActivity`，动态读取模板文案、稍后档位、默认专注/破冰时长，支持 `MediaPlayer` 播放导入的本地铃声，锁屏或通知栏完成任务时同步刷新系统日历。
- **渐进式全细节建任务**：新增 `TaskComposerCard`，保留简洁单行与实时中文自然语言解析（手动修改的字段不会被防抖解析覆盖），可原地展开专属提醒语、第 0 步、备注与初始子任务；全局快添窗底部芯片支持直接点击调参。
- **三档 GPU 动效与品牌统一**：新增 `smooth / vivid / minimal` 三档动画强度，全程使用 `transform / opacity / clip-path` 合成属性，零常驻 Canvas/模糊开销；面向用户的窗口标题、托盘、通知、配对链接（`faro://pair?...`，兼容解析旧 `didalike://`）、备份文件（`faro-backup-YYYY-MM-DD.json`）、开机自启项（`Run\Faro`）与 Agent Skill（`skills/faro-agent/SKILL.md`）全面统一为 **Faro · 澄屿**。

### 关键细节修复
- 自定义音频导入与清除统一采用「先提交 SQLite、成功后清理旧文件」的顺序，避免数据库失败时误删磁盘音频。
- `TaskComposerCard` 在创建初始子任务中途失败时记录已创建的父任务 ID，重试时仅续建剩余子任务，防止生成重复父任务。
- 关闭 Android 系统日历同步时，FFI 侧直接短路返回空列表，避免在唤醒或切回前台时做无效的任务投影。

---

## M5–M6 — 品牌定型、抗拖延心愿经济与 BYOA MCP 记忆灯塔（2026-12-30 · `7a27847`）

### 新增与改进
- **品牌定型与多平台图标**：正式定名 **Faro · 澄屿**，桌面发行程序命名为 `FaroApp.exe`，命令行工具命名为 `faro.exe`（同时兼容保留旧数据目录与 `com.didalike.app` 包名，升级零数据迁移风险）；重制 Windows `.ico` 与 Android 澎湃 OS 4 自适应图标。
- **抗拖延破冰与双轨心愿经济（M5）**：新增 Migration `0005`，为任务引入 `L1 / L2 / L3` 抗拒度、跨日拖延悬赏、破冰第 0 步、预备草稿与 4 选 1 零愧疚诊断；新增「单步破冰隧道」与「心愿池」，基于只追加不可变账本实现自由消费池（`T1/T2`）与梦想镜像轨道（`T3`）分离，搭配温和的 WIP 暂存与递减软保底，并接入一次性 SVG/CSS 破盾与战利品微粒子动效。
- **BYOA MCP 记忆灯塔与可选单点 AI（M6）**：新增 Migration `0006`（`agent_memories` 与 `brain_dump_queue`），内置零 Node 依赖的纯 Rust JSON-RPC MCP 服务（`faro mcp` 与宿主 `POST /mcp`），提供 ≤ 200 字蒸馏简报 `get_focus_brief` 与任务预备草稿注入；支持可选配置国内 OpenAI 兼容接口（DeepSeek / 硅基流动）或本地 Ollama，在任务卡原地执行「AI 侦察破盾」与倾倒盒整理（默认关闭，无聊天框）。
- **静默托盘启动与每日自动备份**：桌面端支持 `FaroApp.exe --silent`（默认开机自启模式），启动时不创建 WebView2 进程，仅常驻数 MB Rust 宿主响应提醒、同步与 `POST /mcp`；启动时自动滚动落盘本地 JSON 备份并仅保留最近 7 份。

---

## M4.5 — 桌面体验打磨与内存治理（2026-12-30 · `195ea32`）

- **修复 Windows WebView2 窗口命令死锁**：在 Windows Tauri v2 下，同步命令在主 STA 线程内直接构建新 WebView 窗口会与 `CreateCoreWebView2Controller` 产生死锁，导致悬浮胶囊无响应及设置页卡在加载态。将全部窗口相关命令改为 `pub async fn`，并将托盘/快捷键/提醒回调中的窗口创建迁入 `tauri::async_runtime::spawn` 后彻底解决。
- **工作台与外观重构**：任务页顶部集成清单彩色胶囊与 `#标签` 筛选，右侧增加独立「每日习惯」栏；引入三态侧边栏（展开 / 图标收缩 / 悬浮胶囊）；接入 Windows 原生 Mica / Acrylic 材质，推出 4 档纯 CSS 零离屏模糊氛围（丝绸流光 / 极光纱幕 / 静谧点阵 / 极简纯色）；锁定根字号 `16px` 仅缩放内容文本，消除调节字号时的控件抖动。
- **后台与显存优化**：`ReminderWorker` 从轮询改为 `Condvar::wait_timeout` 事件驱动休眠；关闭主窗口时直接销毁 WebView2 进程并裁剪工作集；移除全屏高斯模糊层后，WebView2 `gpu-process` 私有提交下降 **38%**（606.5 MB → 373.7 MB）。

---

## M4 — 澎湃 OS 4 超轻量 Android 与 Cloudy 视觉（2026-12-29 · `1239ac9`）

### 架构与体积控制
- **单 `.so` 合并链接与纯原生小组件**：将 `dida-ffi` 作为 `rlib` 直接静态链接入 `libdida_app_lib.so`（严格单 `arm64-v8a`），避免重复打包 SQLite / `chrono-tz` / `tyme4rs`；桌面小组件采用纯原生 `AppWidgetProvider` + `RemoteViews` XML，零 Compose / Glance / FCM 依赖，配合 `opt-level = "z"` + `lto = "thin"` + R8 压缩，首版签名 APK 仅 **12.03 MB**，Windows 端体积较未裁切版本缩减约 75%。
- **跨平台 TLS 与免 Android Studio 构建**：Windows 使用 `native-tls`（Schannel），Android 使用纯 Rust `rustls`，绕开 NDK 交叉编译 OpenSSL 的复杂度；提供 `scripts/build-android-apk.ps1` 直接在 Windows 命令行完成构建、v2 签名与验签。
- **提醒联动与 Cloudy 界面**：新增 Migration `0004`，支持提醒弹窗直连番茄专注（Windows 弹出精简番茄胶囊）以及稍后提醒二次自动升级强提醒；引入液态玻璃材质与台历 3D 翻页动效。

### 关键工程问题记录
- **MinGW 导出符号溢出**：为兼容 Android `cdylib` 目标时，Windows MinGW 链接器超出 PE/COFF 65,535 导出符号上限，在 `build.rs` 中仅对 `windows + gnu` 注入 `-Wl,--exclude-all-symbols` 解决。
- **Android 共享数据库与 HLC 一致性**：统一 Kotlin 侧数据库路径至 `context.applicationContext.dataDir`（与 Tauri `app_data_dir()` 一致），并通过 `dida-ffi::open_shared_db` 让 Tauri 与 JNI 共享同一 `Arc<DidaDb>`，避免同进程双实例导致 HLC 混合逻辑时钟分裂。
- **Android 12–15 后台合规**：消除通知栏跳板拦截（改为直接 `PendingIntent.getActivity`）、处理后台启动限制（保留通知响铃兜底直至强提醒页实际渲染）、适配 Android 15 `dataSync` 前台服务超时退出与 Edge-to-Edge 屏幕安全区避让。

---

## M3 — 离线优先双向端到端加密同步（2026-12-29 · `d6f9388`）

- 新增 Migration `0003`，建立基于混合逻辑时钟（HLC）的字段级 LWW 冲突解决引擎，离线多端并发修改不同字段互不覆盖。
- 全链路采用 `ChaCha20-Poly1305` 端到端加密，支持恢复码导入导出与零明文配对（二维码 / 6 位配对码经 10 万轮 KDF 派生密钥做 AEAD 握手）。
- 实现 **mDNS 局域网实时增量同步**（HTTP/WebSocket）与 **坚果云兼容 WebDAV 混合同步**，支持拓扑回放、跨模式中继游标与主题墓碑恢复。

---

## M2 — 桌面生产力与数据自由迁徙（2026-12-26 · `fc66cbe`）

- 新增 Migration `0002` 与设备本地提醒表 `reminder_fires`，支持多节点提醒及轻提醒 / 强提醒 / 常驻提醒三种模式。
- 实现中文自然语言解析器与 `Ctrl+Alt+Space` 全局快添窗口。
- 补齐滴答清单 CSV 导入导出、标准 `.ics` 日历导入导出与全量 JSON 备份恢复；新增自定义重复规则、行内子任务与 3D 圆柱专注统计图。

---

## M1 — 核心底座与桌面初版（2026-12-25 · `4a2b5d5`）

- 确立离线优先、零海外云、SQLite WAL 单一事实源与 AI Agent 友好的核心架构。
- 完成 `dida-core` 数据层（集成 `tyme4rs` 农历与中国法定节假日/调休表、RRULE 重复投影与本地撤销栈）、Tauri v2 + React 19 桌面主工作台（收件箱 / 今天 / 最近 7 天 / 日历 / 四象限 / 习惯 / 番茄钟 / 主题系统）以及结构化 JSON 输出的本地 CLI。
