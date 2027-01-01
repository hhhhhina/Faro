# 更新日志（DEVLOG）

记录 **Faro · 澄屿** 自 `0.1.0` 至 `0.8.0` 的版本演进、功能变更与发行实测指标。  
相关架构与模块设计文档见 [docs/design/](docs/design/)。

---

## 0.8.0 发行版实测指标

| 维度 | 实测指标 |
| :--- | :--- |
| **Windows 客户端** | `FaroApp.exe` **9.88 MB**（`10,355,200 B`）；`--silent` 静默启动 **0 个 WebView2 进程**，Rust 宿主 **Private 4.04 MB / 工作集 5.55 MB**（处理 HTTP 与 stdio MCP 请求后保持 Private 4.04 MB / 工作集 5.55 MB） |
| **Windows CLI / MCP** | `faro.exe` **6.01 MB**（`6,301,696 B`，纯 Rust 零 Node 依赖；`POST /mcp` 与 `faro mcp` 均提供 `serverInfo.name = "faro-mcp"` 与 **40 个工具**） |
| **Android 澎湃 OS 4 APK** | `Faro-HyperOS4-arm64-release.apk` **12.85 MB**（`13,475,255 B`，较 `0.7.0` 净瘦身 **149.7 KiB**，v2 签名，单 `arm64-v8a` `libfaro_app_lib.so`，**22 / 22** JNI 导出符号） |
| **自动化测试** | **349 / 349 全部通过**（前端 Vitest 128 + Rust `faro-core` 146 / `faro-ffi` 10 / `faro-cli` 22 / `faro-app` 43） |

---

## [Unreleased] — 2027-01-01（`2d42fbe` → 后续修复）

### 新增
- **任务列表排序切换（`987d0d5` + 主页头显式透出）**：主页与列表页支持 `时间` / `优先级` 排序切换（持久化到 `localStorage`，无截止日期排后，同优先级按时间稳定排序）。
- **透明评分与任务失败/拖延惩罚机制（`987d0d5` / `75357e0` / `d3ca805` / `568fda1`）**：
  - 新增 Migration `0009_economy_scoring_and_penalty.sql`（`schema_version = 9`），为 `tasks` 增补 `reward_points`、`estimated_minutes`、`failed_at`、`completion_outcome`，为 `task_occurrences` 增补 `failed_at`、`completion_outcome`。
  - 重构 `economy.rs` 评分公式（`compute_task_score` / `ScoreBreakdown`），移除逾期加分激励；实现拖延完成奖励减半（向下取整）、标记未完成/失败扣分（支持重复任务单次 `occurrence_key` 及撤销冲正账本）。
  - 为 `TaskListView` 增加常驻分数胶囊（`80 分`）及行内悬停失败/撤销按钮、`已失败` / `拖延` 微徽章和 `actionNotice` 轻提示；`TaskDetailDrawer` 增补 `奖励分数` / `预估时长` 可编辑输入框（失焦自动保存）。
  - 在 **设置 → `提醒`** 显式渲染 **`失败惩罚与拖延减半`** 开关（绑 `preferences.penalty_enabled`，默认开启并持久化至 `app_meta`）。
- **极简贴边番茄悬浮小窗（`09f9dd4`）**：`PomodoroCapsule` 重构为极简胶囊，支持屏幕左右边缘自动吸附与收折竖条把手。

### 改进
- **代码去重与 UI 精简（`e5ed8ff` / `022a5f8` / `ace97b6` / `7dcd3a0` / `d3ca805`）**：抽取共用 `TaskOutcomeBadge` / `isTaskFailed` / `computeDisplayTaskScore`；合并 AI 中枢 MCP 预设页签与折叠请求历史、压平嵌套边框；抽离原子写/常量时间比较/MCP 预设公共逻辑。
- **备份与安全加固（`2d42fbe` / `d3ca805`）**：补齐 `backup.rs` 新增任务/重复实例字段及可选 `brain_dump_queue` / `ai_proposals` 导出与恢复（兼容旧版 JSON），增加回环单测；前置替换快照、动态提醒回溯、WebDAV HTTPS 与 HLC 偏差上限加固。

### 修复
- **番茄悬浮小窗防抖与多屏坐标（`d3ca805`）**：悬停监听从全宽透明根容器移至可见竖条把手与胶囊主体；新增 `200ms` 悬停确认防抖、`350ms` 吸附防抖/锁定锁；仅响应键盘 `:focus-visible` 聚焦展开；多屏坐标优先使用 `monitor.scaleFactor`。
- **契约与测试对齐（`987d0d5` / `568fda1`）**：修复 `swap_2min` → `swap_two_min` 命名统一、修复 `upsert_folder` 误参及 `upsert_task_occurrence` `ON CONFLICT` 漏参、修复 `redeem_wish` 本地日期与 `formatDueBadge` 时区。
- **实机可见性与持久化修复**：
  - 将 `时间 / 优先级` 排序切换器提升至 `TodayHomeView` 顶栏并透传至内嵌 `TaskListView`，修复嵌入模式下排序按钮完全被隐藏的问题。
  - 在 Tauri `UpdateTaskPatch` 补齐 `reward_points` 与 `estimated_minutes` 双向透传，修复 `TaskDetailDrawer` 修改奖励分数与预估时长在保存时静默丢失的问题。
  - 不可调整大小的悬浮窗（`capsule`）强制采用默认 `204 × 48` 尺寸，忽略数据库中历史残留的 `260 × 64` 宽高并同步更新 `faro-app` 单元测试；同步放宽高 DPI 下的位置保存高度阈值至 `40px`。
  - 修复无日期/无清单/无标签的普通 L1 任务在标记失败或拖延完成后漏渲染 `TaskOutcomeBadge` 的条件缺口。

---

## [0.8.0] — 2027-01-01

### 新增
- **AI 中枢（`AiHubView` + 审批闸门 + 40 工具 MCP）**：
  - 新增 SQLite Migration `0008`（严格本机隔离，不参与同步），扩展请求队列 `brain_dump_queue` 并新增 `ai_proposals` 提案表。
  - 新增本机写入策略 `ai_write_policy`（`auto` 自动执行 / `approve` 需我确认）；开启确认后，所有 MCP 写工具（含 `undo_batch`，仅 `act_ai_inbox` 豁免）均先进入提案队列，支持查看人类可读摘要并单项/批量采纳或拒绝；采纳时加锁原子回放为普通可撤销批次，目标已失效则标记为 `stale` 并附原因。
  - MCP 工具收敛并扩展至 **40 个**（13 只读 + 27 读写）：将原脑暴读取并入 `list_ai_inbox`，新增 `act_ai_inbox`（`claim | complete | propose`），`get_focus_brief` 增补待处理请求与提案计数；CLI 同步新增 `faro ai status | policy | requests | proposals | accept | reject`。
  - 桌面端提供完整 AI 中枢页面（连接状态与一键复制各 Agent 配置、请求委托单、提案审批、按批撤销活动流、高级记忆管理），全应用多处提供带上下文的「问 AI」快捷入口；Android 端提供紧凑只读 AI 活动页。
- **双形态「今天」主页（驾驶舱 ⇄ 自适应泡泡板）**：
  - 主页支持顶部一键切换 **Cockpit（驾驶舱）** 与 **Bubbles（自适应泡泡板）**（本机记忆 `home_layout` 与泡泡排序）；由日期、专注焦点、今日时间线、任务、习惯、奖励、AI 状态 7 个内容驱动自适应组件构成。
  - 泡泡板按内容权重动态分配 `S / M / L` 尺寸并支持指针拖拽重排与 FLIP 过渡动画，零常驻动画循环；切换到非「今天」范围时任务区自动铺满全宽。
- **全应用返回导航栈（`navigationStore`）**：
  - 统一管理视图/范围前进后退栈与 LIFO 浮层注册表，支持优先关闭顶层浮层再返回上一视图。
  - 桌面端支持标题栏前进/后退按钮、`Alt+←/→` 与鼠标侧键（含 Win32 `WM_XBUTTONUP` 原生钩子兜底及 `WM_NCDESTROY` 安全还原）；Android 端接入系统预测性侧滑返回，顶层无退路时移入后台不杀进程。
- **统一设置目录（Settings Catalog）与通用折叠区块（`CollapsibleSection`）**：
  - Rust 侧维护单一事实源设置目录，前端设置页精简为「外观 · 提醒 · 数据与同步」三栏，每栏仅暴露最常用控件，其余细节统一折叠于「高级」并由单一通用渲染器渲染。

### 改进
- **信息架构全局收敛**：侧边栏精简为 **今天 · 日历 · 专注 · AI** 四主目的地 + 底部 **历史 · 设置**；收集箱/7 天/清单/标签收拢进「今天」范围筛选，四象限整合进「今天」任务视图切换；专注/习惯/奖励收口为「专注」三分页；已完成/回收站/撤销/AI 活动统一收口为「历史」抽屉。
- **精简提醒弹窗与单行建任务**：Windows 提醒卡片收紧为 `360×190` 紧凑布局；`TaskComposerCard` 与全局快添窗统一为极简单行 + 内联 NLP 芯片 + 折叠「＋ 细节」面板。
- **全仓品牌统一与 Android APK 瘦身**：全仓 crate（`faro-core`、`faro-ffi`、`faro-cli`、`faro-app`）、共享库（`libfaro_app_lib.so`）、Android 包名（`com.faro.app`）、JNI 符号（`Java_com_faro_app_FaroNativeBridge_native*`）、数据目录（`Faro/faro.db`）、环境变量（`FARO_*`）、mDNS（`_faro._tcp.local.`）与配对协议（`faro://`）全面统一；通过图标转码 WebP、AGP `localeFilters` 与清理手写设置编辑器，在新增 AI 中枢与双形态主页的前提下仍将 Android APK 体积净压低 **149.7 KiB** 至 **12.85 MB**。

### 修复
- 加固泡泡板指针拖拽生命周期（异常取消与失焦释放）与驾驶舱任务区最小高度保底，避免高分辨率或窄窗口下任务区被过度压缩。
- 清空 `TaskComposerCard` 输入框时同步重置由自然语言解析自动填入的日期、时间与优先级，防止残留脏状态。
- 提案采纳阶段引入原子状态转移锁，校验目标任务、清单、文件夹与设置的预期快照，杜绝并发重复执行或过期覆写；本地 AI 中枢改动不再误触发跨端同步唤醒。
- 通用设置目录修改 Android 系统日历相关配置时正确触发原生同步钩子，并拒绝包含重复分钟数的稍后预设列表。
- 全链路拦截 Windows UNC（`\\host\share`）与 Win32 设备路径（`\\?\`、`\\.\`）导入；应用与 CLI 启动时自动将异常中断遗留的 `applying` 提案恢复为 `stale`；批量采纳提案容忍并发决策冲突且不漏发刷新信号；自定义 `source_agent` 规范化留存于 AI 活动流；Android 隐藏桌面专属问 AI 入口并仅查询本机 AI 活动，同时修复主页心愿池在数据变更后即时刷新。

---

## [0.7.0] — 2026-12-31

### 新增
- **双层配置架构与提醒模板引擎**：新增 SQLite Migration `0007`（任务专属提醒语 `reminder_message`），区分跨端同步的 `AppPreferences` 与本机隔离的 `DeviceReminderSettings`；提醒标题与正文支持 `{{任务名}}`、`{{时间}}`、`{{日期}}`、`{{清单}}`、`{{优先级}}`、`{{抗拒度}}`、`{{第0步}}`、`{{自定义语}}` 变量替换。
- **外部 AI 全量读写控制**：MCP 工具扩展至 39 个，覆盖全部非密钥设置以及任务、清单、习惯、心愿、日历、记忆、倾倒盒 CRUD，全部支持原子撤销与桌面热刷新；严格拦截明文密钥、`ai_provider` 写入与远端壁纸 URL。
- **双形态主页日历与时间块确认浮层**：主页台历卡片支持「大数字（一页一天 3D 翻页）」与「小数字（一页一月迷你月历）」一键切换，点击月历日期直达日历日视图；日历拖拽新建时间块弹出锚定浮层确认。
- **Windows 右下角无焦点提醒与自定义音效**：使用 Win32 `SPI_GETWORKAREA` 避让任务栏定位右下角并启用 `WS_EX_NOACTIVATE` 防抢焦点；右下角卡片与系统 Toast 独立开关；内置 5 套纯 Web Audio 合成提示音并支持导入 ≤ 5 MB 本地音频。
- **Android 系统日历同步与动态强提醒**：新增 `CalendarSyncManager`（基于 `CUSTOM_APP_PACKAGE` 严格隔离托管事件），提供本地闹钟与系统日历独立开关；重构锁屏强提醒 `StrongAlarmActivity`，动态加载模板文案、稍后档位、专注时长与自定义本地铃声。
- **三档 GPU 动效与渐进式建任务**：引入 `smooth / vivid / minimal` 三档纯 GPU 合成动效；推出 `TaskComposerCard` 与交互式全局快添芯片。

### 修复
- 自定义音频导入与清除改为先提交 SQLite 再清理旧文件，避免数据库失败时误删磁盘音频。
- 建任务创建初始子任务中途失败时记录已建父任务 ID，重试仅续建剩余子任务。
- 关闭 Android 系统日历同步时 FFI 直接短路返回空列表，减少后台无效投影开销。

---

## [0.6.0] — 2026-12-30

### 新增
- **纯 Rust MCP 网关与记忆灯塔**：新增 Migration `0006`（`agent_memories` 与 `brain_dump_queue`），提供零 Node 依赖的 `faro mcp`（stdio，支持自动代理至运行中宿主）与宿主 `POST /mcp`（Streamable HTTP），配备 `read` / `read_write` 两档本地 Bearer 令牌。
- **≤ 200 字蒸馏简报与预备草稿**：核心 `get_focus_brief` 聚合客观拖延事实与语义记忆，避免撑爆外部 Agent 上下文；支持通过 `attach_prep_draft` 提前写入任务第 0 步与前 30% 启动草稿。
- **静默托盘启动与每日自动备份**：桌面端新增 `FaroApp.exe --silent` 启动模式（开机默认不拉起 WebView2 进程，仅常驻数 MB Rust 宿主响应提醒、同步与 MCP）；启动时自动落盘 JSON 备份并滚动保留最近 7 份。
- **可选单点 AI 辅助（默认关闭）**：支持按需配置兼容 OpenAI 的国内接口或本地 Ollama，执行任务原地破盾或倾倒盒整理，未配置时使用本地启发式兜底。

---

## [0.5.0] — 2026-12-30

### 新增
- **品牌定型「Faro · 澄屿」**：确立「灯塔」视觉识别，重制 Windows 图标与 Android 澎湃 OS 4 自适应图标。
- **抗拖延破冰引擎**：新增 Migration `0005`，引入 `L1 / L2 / L3` 抗拒度、跨日拖延悬赏、单任务一次性 5 分钟破冰锁、第 0 步微动作、单步破冰隧道与跨日延期 ≥ 2 天的 4 选 1 零愧疚诊断。
- **双轨心愿经济（Looter-Lite）**：基于只追加账本（`reward_ledger`）实现自由消费池（`T1 / T2`）与不可撤销梦想值（`T3`，同步镜像 30%）分离；加入 WIP 开坑软暂存战利品袋、极短任务 50% 软保底递减、顺手连击与三档稀有度掉落及一次性 SVG/CSS 微粒子动效。

---

## [0.4.0] — 2026-12-29

### 新增
- **小米澎湃 OS 4 轻量 Android 端**：采用单 `arm64-v8a` 单 `.so` 静态合并链接架构、纯原生 `AppWidgetProvider` + `RemoteViews` 三款桌面小组件，零 Compose / Glance / FCM 依赖；Android 端使用纯 Rust `rustls`，Windows 端使用 `native-tls`，并提供本地免 Android Studio 一键构建签名脚本 `scripts/build-android-apk.ps1`。
- **提醒直连专注与二次稍后升强**：新增 Migration `0004`，提醒弹窗支持直达番茄专注（Windows 弹出悬浮番茄胶囊）与二次稍后自动升级强提醒。
- **Cloudy 液态玻璃与多形态外观**：接入 Windows 原生 Mica / Acrylic 材质，推出 4 档零离屏模糊纯 CSS 氛围背景（丝绸流光 / 极光纱幕 / 静谧点阵 / 极简纯色）与三态可折叠侧边栏。

### 改进与修复
- **修复 Windows WebView2 窗口命令死锁**：将全部创建/控制窗口的 Tauri 命令改为 `async fn`，并将托盘、快捷键与提醒回调中的窗口创建迁入异步运行时，消除 STA 线程死锁。
- **显存与后台内存治理**：提醒调度改为 `Condvar::wait_timeout` 事件驱动休眠；关闭主窗进托盘时销毁 WebView2 进程并裁剪工作集；移除全屏高斯模糊后 GPU 进程私有提交降低约 38%；锁定根字号 `16px` 消除字号缩放时的控件抖动。
- **构建与 Android 合规修复**：修复 Windows MinGW PE/COFF 导出符号超限问题；统一 Android 侧数据库目录并与 Tauri 共享同一 `Arc` 数据库句柄防止 HLC 时钟分裂；适配 Android 12–15 通知栏直接拉起、锁屏强提醒兜底、`dataSync` 前台服务超时与 Edge-to-Edge 安全区。

---

## [0.3.0] — 2026-12-29

### 新增
- **离线优先双向 E2EE 同步**：新增 Migration `0003`，实现基于混合逻辑时钟（HLC）的字段级 LWW 冲突合并与墓碑删除机制，多端离线并发修改不同字段无损收敛。
- **端到端加密与零明文配对**：全链路采用 `ChaCha20-Poly1305` 加密，支持恢复码导入导出，以及二维码 / 6 位配对码经 10 万轮 KDF 派生密钥的 AEAD 配对握手。
- **局域网 + WebDAV 混合通道**：支持同 Wi-Fi 下 mDNS 自动发现与 HTTP/WebSocket 实时增量同步，同时支持坚果云兼容 WebDAV 分片同步与跨模式游标中继。

---

## [0.2.0] — 2026-12-26

### 新增
- **本地提醒调度器**：新增 Migration `0002` 与设备本地 `reminder_fires` 记录表，支持单任务多节点提醒以及轻提醒 / 强提醒 / 常驻提醒三种模式。
- **中文自然语言与全局快添**：内置中文时间/优先级/标签解析器，并支持 `Ctrl+Alt+Space` 全局快捷添加窗。
- **数据自由迁徙与效率增强**：支持滴答清单 CSV 导入导出、标准 `.ics` 日历导入导出与全量版本化 JSON 备份恢复；补齐自定义重复规则、行内子任务与 3D 圆柱专注统计图。

---

## [0.1.0] — 2026-12-25

### 新增
- **离线 SQLite WAL 核心与桌面初版**：确立离线优先、零海外云、SQLite WAL 单一事实源架构，集成 `tyme4rs` 农历与中国法定节假日/调休表、RRULE 重复投影与本地撤销栈。
- **桌面工作台与本地 CLI**：基于 Tauri v2 + React 19 构建任务、日历、四象限、习惯、番茄专注与毛玻璃主题工作台，并提供支持结构化 JSON 输出的原生命令行工具。
