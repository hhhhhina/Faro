# 开发日志（DEVLOG）

> 记录项目从 0 到 M7 全里程碑落地的完整演进过程（2026-12-25 — 2026-12-31，共 96 次提交）。  
> 初始设计规格：[docs/superpowers/specs/2026-12-25-didalike-design.md](docs/superpowers/specs/2026-12-25-didalike-design.md)  
> M5–M6 规格书：[docs/superpowers/specs/2026-12-30-m5-m6-antiprocrastination-byoa-design.md](docs/superpowers/specs/2026-12-30-m5-m6-antiprocrastination-byoa-design.md)  
> M7 规格书：[docs/superpowers/specs/2026-12-30-m7-ai-control-ux-reminders-design.md](docs/superpowers/specs/2026-12-30-m7-ai-control-ux-reminders-design.md)

---

## 总览：里程碑进度

| 里程碑 | 完成日期 | 合并提交 | 核心交付 | 测试规模 |
| :--- | :--- | :--- | :--- | :--- |
| **M1 — 核心底座与桌面初版** | 2026-12-25 | `4a2b5d5` | `dida-core` SQLite/WAL、任务/日历/农历/节假日、习惯、番茄钟、毛玻璃主题系统、`dida` CLI & Agent Skill | Rust + Vitest 基线全绿 |
| **M2 — 桌面生产力与交互打磨** | 2026-12-26 | `fc66cbe` | Migration `0002`、中文自然语言快添、滴答 CSV / `.ics` / 全量 JSON 备份、Windows 托盘/强提醒、3D 圆柱统计、行内子任务与弹簧动效 | Rust + Vitest 扩展全绿 |
| **M3 — 离线优先双向加密同步** | 2026-12-29 | `d6f9388` | Migration `0003`、Field-Level LWW + HLC、`ChaCha20-Poly1305` 端到端加密、AEAD 二维码/6 位码配对、mDNS 局域网同步 + 坚果云兼容 WebDAV 混合同步 | Rust 136 + `custom-protocol` 24 + Vitest 63 |
| **M4 — 澎湃 OS 4 超轻量 Android + Cloudy 设计语言** | 2026-12-29 | `1239ac9` | Migration `0004`（二次提醒自动升级强提醒）、提醒直连番茄专注、Windows 精简仅留番茄悬浮胶囊、Cloudy 液态玻璃与台历翻页、单 `.so` 12.03 MB 签名 `arm64-v8a` APK、原生闹钟/Wi-Fi 同步/3 小组件 | Rust 154 + `custom-protocol` 30 + Vitest 72（共 256 项检查全绿） |
| **M5–M6 — Faro 品牌定型、抗拖延心愿经济与 BYOA MCP 记忆灯塔** | 2026-12-30 | `7a27847` | Migration `0005`–`0006`、Faro · 澄屿品牌与自适应图标、`L1/L2/L3` 破冰与双轨心愿账本、12 工具纯 Rust MCP + 可选单点 Ollama/国内 API、`FaroApp.exe --silent` 零 WebView2 自启与 7 日自动滚动备份 | Rust 179 + Vitest 79（共 258 项检查全绿） |
| **M7 — AI 全量控制、双形态主页日历、右下角无打扰提醒与全端个性化** | 2026-12-31 | `feat/m7-ai-control-ux-reminders` | Migration `0007`、双层强类型设置、**39 工具**全量 MCP（`faro-mcp` + 热刷新 + 撤销）、双态台历与日视图直达、Win 右下角无焦点提醒 + 自定义音效/模板、Android `CalendarContract` 同步与动态 `StrongAlarmActivity`（**22 JNI**）、`TaskComposerCard`、三档 GPU 流体动效与 Faro 品牌全量收口 | Rust 203 + Vitest 99（共 **302** 项检查全绿） |

---

## 2026-12-25｜M1：离线核心、日历节假日与 AI Agent CLI

### 目标与架构定调
从第一天起确立四条硬约束：**完全离线优先、零 VPN / 零海外依赖、本地 SQLite WAL 单一事实源、AI Agent 一等公民**。

- **共享 Rust 核心（`crates/dida-core`）**：建立任务、清单、标签、习惯、专注会话、外观配置与本地撤销栈的数据模型与仓储层；集成 `tyme4rs` 与内置中国法定节假日/调休表，支持按当地时区投影重复任务实例（RRULE）。
- **Tauri v2 桌面端（`apps/app`）**：React 19 + TypeScript + Tailwind v4 + Zustand，搭建收件箱 / 今天 / 最近 7 天 / 日历（日·周·月 + 计划 vs 实际专注叠加）/ 四象限 / 习惯打卡 / 番茄专注完整工作台，以及多套明暗毛玻璃主题预设与 `theme.json` 导入导出。
- **AI Agent CLI（`crates/dida-cli` + `skills/dida-agent/`）**：通过本地鉴权 HTTP IPC 与运行中的桌面端互通（未运行时自动直连 SQLite），全指令输出严格结构化 JSON，方便外部 Agent 安全读写日程。

---

## 2026-12-26｜M2：桌面体验升级、自然语言快添与数据迁徙（`fc66cbe`）

### 核心增量
- **Migration `0002` 与提醒调度器**：引入设备本地 `reminder_fires` 表（绝不写入同步日志），支持任务多节点提醒、轻提醒 / 强提醒 / 常驻提醒三种模式。
- **中文自然语言解析器**：支持如 `明天上午10点提交周报 #work` 等中文口语快添，结合 `Ctrl+Alt+Space` 全局快添窗口即时预览并入库。
- **完整数据自由进出**：实现滴答清单 CSV 导入导出、标准 iCalendar（`.ics`）导入导出，以及完整快照 JSON 备份与恢复。
- **交互与视觉精进**：引入 `motion/react` 弹簧动效原语、自定义重复规则构建器、主任务行内快捷添加子任务、统一 Markdown/子任务详情画布，以及专注统计 3D 彩色圆柱饼图（`CylinderPieChart`）。

---

## 2026-12-29（上）｜M3：离线优先双向加密同步引擎（`d6f9388`）

### 架构设计
彻底摆脱自建中心服务器或海外云依赖，打造**局域网直连为主、WebDAV 为辅**的零信任双向同步体系：

- **Migration `0003` & Field-Level LWW**：新增 `sync_field_clocks`、`sync_paired_devices`、`sync_peers`、`sync_tag_aliases`；用混合逻辑时钟（HLC）按字段粒度解决离线并发冲突，单字段改写互不覆盖。
- **端到端加密（E2EE）**：使用 `ChaCha20-Poly1305` 对同步操作与 WebDAV 分片全程加密，支持生成/导入 `DIDA1-` 恢复码。
- **零明文配对与局域网同步**：Windows 主机通过 `_didalike._tcp.local.` mDNS 广播服务，生成二维码与 6 位配对码（手动配对经过 10 万轮 KDF 派生密钥做 AEAD 加密握手，线上零明文密钥传输）；采用基于到达序号（`rowid`）游标的 HTTP/WS 增量推送。
- **坚果云兼容 WebDAV 混合同步**：在终审修复波次（`033d189`）中补齐了跨设备全局拓扑回放、局域网/WebDAV 混合中继游标、主题墓碑复活与实时 WS 广播、公网 Wi-Fi 下 HTTP/WS 资源上限保护等关键并发安全问题。

---

## 2026-12-29（下）｜M4：澎湃 OS 4 超轻量 Android、Cloudy 液态玻璃与提醒联动（`1239ac9`）

在 M4 启动前，结合真实使用场景确立了五项明确方向：
1. 手机与平板均为**小米澎湃 OS 4（HyperOS 4）**；
2. **极度重视体积与内存轻量化**；
3. **Windows 本地 CLI 方式直接出包**（不装庞大的 Android Studio）；
4. **Windows 桌面精简至仅留番茄悬浮胶囊**，并在任务提醒弹窗上支持直接点开专注计时弹出胶囊 + `10 / 20 / 30 / 60` 分钟稍后提醒且**二次自动升级强提醒**；
5. 学习借鉴 [`nya-owo/cloudy`](https://github.com/nya-owo/cloudy) 的液态玻璃与翻页动效设计语言。

### 关键架构决策与轻量化成果

| 维度 | 决策方案 | 实测收益 |
| :--- | :--- | :--- |
| **Android 原生库** | 将 `crates/dida-ffi` 编译为 `rlib` 直接链接进 `libdida_app_lib.so`，禁止双 `.so` | 避免重复打包 SQLite / `chrono-tz` / `tyme4rs`，省去 **~8–12 MB** |
| **ABI 与编译裁切** | 严格单 `arm64-v8a`；`opt-level="z"` + `lto="thin"` + `codegen-units=1` + `strip=true` + `panic="abort"`；Gradle R8 `isMinifyEnabled=true` + `isShrinkResources=true` | 最终签名 APK 仅 **12.03 MB**（`.so` `10.44 MB`、`classes.dex` `0.69 MB`）；Windows `dida-app.exe` 从 **33.92 MB → 8.54 MB（-75%）**、`dida.exe` 从 **17.80 MB → 5.05 MB（-72%）** |
| **Android 桌面小组件** | 纯原生 `AppWidgetProvider` + `RemoteViews` XML（弃用 Jetpack Compose / Glance） | 零 Compose 运行时体积与常驻内存负担，直接走 JNI 读写 SQLite，不唤醒 WebView |
| **跨平台 TLS** | Windows 用 `ureq` + `native-tls`（Schannel）；Android 用纯 Rust `ureq` + `rustls` | 避开 Android NDK 交叉编译 OpenSSL C 库的历史大坑 |
| **Cloudy 视觉与动效** | 纯 GPU CSS 双高光液态玻璃 + 丝绸流光氛围层 + 台历 3D 翻页（零 WebGL / Canvas） | 兼顾通透光感与低功耗，完整响应 `prefers-reduced-motion` |

### 评审中拦截并修复的关键工程坑（真实复盘）

1. **Windows MinGW `cdylib` 65,535 导出符号上限溢出**  
   为兼容 Android `cdylib` 目标时，MinGW PE/COFF 链接器报错导出符号达 133,237 个超出 65,535 上限。最终在 `apps/app/src-tauri/build.rs` 中仅针对 `windows` + `gnu` 注入 `-Wl,--exclude-all-symbols` 彻底解决。
2. **Android 共享数据库路径与同进程双 `DidaDb` HLC 分裂**  
   - 核查 `tauri-2.13.1` 源码发现 `app.path().app_data_dir()` 在 Android 上返回的是 `activity.dataDir`（`/data/user/0/com.didalike.app`），而非 `context.filesDir`。将 Kotlin 侧统一为 `File(context.applicationContext.dataDir, "dida.db")` 避免了双库分裂。
   - 终审进一步发现 Tauri 与 `dida-ffi` 各自 `DidaDb::open` 会导致同进程内存在两套独立的 `AtomicI64` HLC 时钟（后台同步拉取高时钟更新后，WebView 写入会铸造旧时钟导致 LWW 丢编辑）。在 `dida-ffi` 暴露 `open_shared_db`（规范化父路径）与 `register_mutation_listener` 后，Tauri 与 Kotlin JNI 共享唯一 `Arc<DidaDb>`，且后台小组件/Wi-Fi 同步改动即时推送 `dida://data-changed` 刷新 WebView。
3. **Android 12–15 & 澎湃 OS 4 真机合规性加固**  
   - **通知跳板拦截（Notification Trampoline）**：将通知栏「开始专注」从 `BroadcastReceiver -> startActivity` 改为直接 `PendingIntent.getActivity(MainActivity)`，并在 `MainActivity` 同步 `webViewReady` 门锁 + `FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY` 防重放守卫，同时在 Rust `focus_runtime_get` 中自动从 SQLite 水合原生层开启的专注会话。
   - **后台弹窗静默丢弃（BAL）**：不再假定 `startActivity` 未抛异常就已成功弹出，保持 `CHANNEL_STRONG` 通知默认响铃兜底，直到 `StrongAlarmActivity` 真正渲染后再取消通知接管循环闹铃。
   - **Android 15 `dataSync` 前台服务 6 小时配额**：为 `SyncForegroundService` 实现 `onTimeout()` 安全退出、返回 `START_NOT_STICKY`，并在 API 35+ 禁止在 `BOOT_COMPLETED` 直接拉起 `dataSync` 前台服务。
   - **14 天闹钟续期 & Edge-to-Edge 避让**：将闹钟窗口从 24 小时扩展至 14 天并增加 `ACTION_RESCHEDULE_ALARMS` 自动续期唤醒；在 `MainActivity` 注册 `ViewCompat.setOnApplyWindowInsetsListener` 完整处理状态栏、挖孔屏与软键盘避让。
4. **本地免 Android Studio CLI 构建链路**  
   便携部署 OpenJDK 17 与 Android SDK/NDK 27，解决 Windows 失效本地系统代理对 Gradle 的阻塞（`-Djava.net.useSystemProxies=false` + 阿里云/腾讯云国内镜像），并在 `scripts/build-android-apk.ps1` 自动初始化仓库外持久化密钥库完成 v2 签名与 `apksigner verify` 校验。

---

## 2026-12-30｜实机首测反馈打磨：修复死锁、重构真玻璃与流光、三态胶囊侧边栏与极致低占用

首版发布后结合 Windows 真机体验集中收集到 6 项核心痛点，逐一完成根因排查与重构落地：

1. **彻底修复番茄悬浮胶囊死机 & 设置页卡在「读取状态中…」**
   - **根因**：Windows Tauri v2 + WebView2 下，同步 `#[tauri::command] fn` 在主 STA 线程执行；若在其中调用 `WebviewWindowBuilder::build()`（以及托盘回调、全局快捷键、提醒分发里的 `run_on_main_thread`），会与 `CreateCoreWebView2Controller` 产生同步死锁，拖垮整个 UI 和设置状态拉取。
   - **方案**：将所有窗口命令（`widget_toggle`、`widget_list_state`、`widget_set_locked`、`quick_capture_toggle`、`reminder_test`、`reminder_start_focus`、`window_apply_backdrop`）统一改为 `pub async fn`，并将托盘/快捷键/提醒弹窗窗口创建全部移入 `tauri::async_runtime::spawn`；同时为 `SettingsDesktopTab` 加上 `Promise.allSettled` + 4 秒超时兜底，彻底杜绝无限卡读状态。
2. **紧凑化主工作台：清单、标签与习惯全面融入任务页**
   - 在任务页顶部引入紧凑分类条（`task-classification-bar`），直接支持自定义清单彩色胶囊筛选、自由行内新建/配色/删除清单、行内快添选择清单、自动提取 `#标签` 筛选，以及每行任务直接显示所属清单标识。
   - 新建独立组件 `HabitPanel`（「每日习惯」），在任务页右侧独立成栏（窄屏下折叠在下方独立卡片），与普通任务严格分栏不混排，支持打卡、连击统计与行内新建/归档。
3. **三态可折叠/悬浮胶囊侧边栏**
   - 在 `LocalAppearanceConfig` 新增设备本地字段 `sidebar_mode`（`expanded` 展开 / `collapsed` 图标收缩 / `capsule` 悬浮胶囊 Dock，绝不写入 `sync_ops`），支持在侧边栏和设置面板一键切换。
4. **移除「精选预设」，重做真毛玻璃 / 液态玻璃与 Cloudy 动态氛围**
   - 删去冗余的预设模板栏；主窗口正式接入 Windows 原生 Mica / Acrylic 透明材质（`desktop_win::apply_window_backdrop`），胶囊悬浮窗去掉矩形原生阴影框恢复纯胶囊圆角。
   - 拉开**液态玻璃**（高饱和光学折射、双高光内沿、棱镜斜向光泽、`liquid-lens-pill` 滑块、按压回弹与明暗切换圆形 View Transition）与**柔和毛玻璃**（低饱和哑光雾面、零反光）的视觉差异；重做三光团动态「丝绸流光 / 柔和微光 / 极简纯色」氛围层，并升级外观设置实时预览卡片。
5. **实机内存剖析与极致后台静默优化**
   - **后台提醒调度**：将 `ReminderWorker` 从 250ms 轮询重构为 `Condvar::wait_timeout` 事件驱动休眠（空闲最长睡 60 秒，任务/同步变更瞬间唤醒，到点精准唤醒弹提醒）。
   - **关闭主窗口即彻底释放 WebView2**：点击主窗口 `×` 直接销毁主窗口（而非隐藏），同时调用 Win32 `SetProcessWorkingSetSize` 裁剪工作集。
   - **前端 GPU 显存治理**：实机采样定位到三光团叠加 `filter: blur(52–60px)` 与空壁纸层常驻模糊导致 WebView2 `gpu-process` 额外占用 ~233 MB 离屏提交，改为零离屏模糊的平滑径向渐变 + 壁纸/遮罩按需挂载后，`gpu-process` 私有提交直降 **38%**（`606.5 MB → 373.7 MB`）。

---

## 2026-12-30（续）｜UI 精准对齐、4 档全区分氛围、成就微粒子、左栏 3 项设置重构与 M5–M6 终版定稿

- **胶囊侧边栏精准对齐**：修复 `Sidebar.tsx` 胶囊模式下次级导航（已完成/回收站）容器写死 `32px` 溢出导致 `40px` 按钮向右偏移的问题，统一全栏中轴与尺寸，并隐藏窄胶囊内滚动条槽位。
- **4 档全区分零显存氛围模式**：移除无差异的「柔和微光（`glow`）」（Rust `AmbientMode` 保留 `#[serde(alias = "glow")]` 自动兼容老数据），确立 **丝绸流光（`silk`）/ 极光纱幕（`aurora`）/ 静谧点阵（`dots`）/ 极简纯色（`minimal`）** 四套完全不同画风的纯 CSS 方案，零 Canvas / 零离屏模糊。
- **弹性渐清动效 & 成就瞬间微粒子**：借鉴 `Motion Primitives` 与 `React Bits` 思路，为设置中心弹窗与撤销抽屉补齐 `AnimatePresence` 弹性渐清进出场动画；新增零常驻开销的 420ms 瞬时 SVG/Motion 粒子组件 `SparkBurst`，仅在勾选完成任务与每日习惯打卡时触发并播完即销毁。
- **设置中心左栏 3 项重构与防字号抖动**：合并原「同步」与「导入与备份」为统一的**「数据与同步」**（含折叠式 `theme.json` 配置），升级为左侧固定窄导航栏（外观 / 桌面与提醒 / 数据与同步）+ 右侧分组玻璃卡片；将 `html` 根字号锁定 `16px`、改为通过 `.dida-content-text` 缩放阅读内容，彻底杜绝拖动字体滑块时按钮框与窗口抖动。
- **M5–M6 演进规格书剪枝定稿**：落盘 [2026-12-30-m5-m6-antiprocrastination-byoa-design.md](docs/superpowers/specs/2026-12-30-m5-m6-antiprocrastination-byoa-design.md)，明确排除个人工具中的网游级防刷惩罚公式与 WebDAV 外部信箱，确立 **M5 明牌清爽版抗拖延/双轨心愿经济** 与 **M6 纯 BYOA MCP 主力 + 可选国内/本地 Ollama 单点触发** 路线。

---

## 2026-12-30（终）｜品牌定型「Faro · 澄屿」+ M5 抗拖延刷子心愿经济 + M6 BYOA MCP 记忆灯塔全量落地

完成正式品牌与图标定型，并一次性落地 M5 与 M6 全栈能力（严格守住零海外云、静默托盘 9.1 MB 与 Android APK $\le 13\text{ MB}$ 红线）：

### 1. 品牌与多平台图标精修（Faro · 澄屿）
- 确立正式名称 **Faro · 澄屿**，新增 `faro.exe` CLI 入口（同时兼容保留 `dida.exe` 与既有 `com.didalike.app` 数据目录/密钥库，零数据迁移风险）。
- 对选定的折角台历 + 棱镜三色光束图标完成精准无损去底抠图、4× 超采样圆角抗锯齿、光学边缘提亮与小尺寸锐化，生成 Windows 7 档分辨率 `.ico`（16–256px）、应用内 `faro-icon.png` 以及小米澎湃 OS 4 原生自适应图标套件（`mipmap-anydpi-v26` + 陶瓷浅渐变底板 + 全密度 `ic_launcher_foreground.png`）。

### 2. M5 — 抗拖延破冰引擎 + 克制刷子感（Looter-Lite）双轨心愿经济
- **`dida-core` Migration `0005` & `economy` 模块**：为 `tasks` 新增 7 个抗拖延字段（`resistance_level`、`postpone_days`、`ice_broken`、`ice_broken_at`、`micro_step_0`、`prep_draft_md`、`waiting_reason`），跨自然日改期自动累加 `postpone_days`；新增 `wishes` 与只追加不可变账本 `reward_ledger` 并全量接入 M3 `ChaCha20-Poly1305` E2EE 双向同步。
- **克制刷子机制**：`L1 / L2 / L3` 明牌整数分 + 跨日悬赏赏金（封顶 +45%）+ 连击光环（+10%/+20%）+ 三档稀有度掉落（普通 / 精良 +30% / 史诗 +80% + 双倍梦想镜像）+ 双轨 T3 梦想镜像；搭配温和软护栏（WIP > 3 起步奖半额暂存战利品袋、收尾即全额释放；极短 `L1` 第 6 条起 50% 软保底递减永不归零；4 选 1 诊断零扣分）。
- **前台与游戏动效**：新增独立「心愿池」页、任务页顶部心愿胶囊、提醒弹窗「先试 5 分钟破冰」、Cloudy 单步隧道（含 Boss 破盾动画）、4 选 1 零愧疚诊断卡片，以及 0 常驻显存的一次性分级粒子与浮动跳字（`LootFeedbackOverlay`、`TieredLootBurst`、`ShieldCrackEffect`）。
- **Android 增量 FFI**：`dida-ffi` 新增 4 个轻量接口（总计 **20 个 JNI 导出**），纯原生「今日待办」小组件直接展示消费池余额与 T3 梦想进度，零 Compose/Glance 增量。

### 3. M6 — BYOA MCP 记忆灯塔 & 可选国内/本地 Ollama 单点触发
- **`dida-core` Migration `0006` & `memory` / `mcp` / `ai_provider` 模块**：新增同步表 `agent_memories` 与 `brain_dump_queue`、只读客观事实聚合器与 **$\le 200$ 字记忆蒸馏简报 `build_focus_brief`**；实现纯 Rust JSON-RPC 2.0 MCP 处理器（12 个高语义工具，强制区分 `Read` / `ReadWrite` 令牌并写入本地撤销栈）。
- **双通道零 Node MCP 网关**：提供 `faro mcp`（stdio）及挂载在常驻 Rust 宿主上的 `POST /mcp`（Streamable HTTP，写入自动推送 `dida://data-changed` 刷新界面）；关闭主窗口后 WebView2 为 0 MB，宿主依然毫秒级响应 MCP 请求。
- **可选单点 AI（默认关闭、零聊天框）**：复用既有 `ureq` 支持 DeepSeek / 硅基流动 / 本地 Ollama（`127.0.0.1:11434/v1`）在任务卡原地「AI 侦察破盾」与倾倒盒「一键整理入库」（离线提供启发式与中文 NLP 兜底）；设置中心新增第 4 项左栏标签「AI 与记忆」。

---

### 4. 终版收尾优化（`--silent` 零浏览器自启、`FaroApp.exe`、7 日自动滚动备份）
- **Windows 开机直接静默进托盘**：`tauri.conf.json` 主窗口设为 `"create": false`，仅在非 `--silent` / `--minimized` 启动时按需创建主窗口，并将 Windows 开机自启注册表写入 `"<exe>" --silent`、Toast AUMID 名称同步更新为 `Faro · 澄屿`。实机启动 `FaroApp.exe --silent` 验证：**WebView2 子进程数 = 0**，仅占 **Private 3.9 MB / 工作集 5.0 MB**，且 `POST /mcp`（12 工具）与 `faro.exe` CLI 即刻在线。
- **正式产物命名与零清单警告**：桌面端二进制更名为 `FaroApp.exe`（规避 Windows 大小写不敏感与 CLI `faro.exe` 的覆盖冲突）；`crates/dida-cli` 拆出 `src/lib.rs` + `src/bin/{dida,faro}.rs`，彻底消除 Cargo 双 target 清单警告。
- **每日本地自动滚动备份**：`dida-core` 新增 `run_auto_rolling_backup`，桌面端启动时后台静默原子落盘 `backups/faro-auto-YYYY-MM-DD.json`，自动仅保留最近 7 份快照（零 `sync_ops`、零 HLC 递增）。

---

## 2026-12-31｜M7：AI 全量控制、双形态主页日历、右下角无打扰提醒与全端个性化

接续 M1–M6（`7a27847`），按 [M7 设计规格书](docs/superpowers/specs/2026-12-30-m7-ai-control-ux-reminders-design.md) 一次性完成 7 项核心能力落地（分支 `feat/m7-ai-control-ux-reminders`，至 `918a271` 共 77 文件变更）：

### 交付的 7 项核心能力
1. **Migration `0007` 与双层强类型配置体系（`dida-core`）**：为 `tasks` 新增同步字段 `reminder_message`；新增 `settings.rs` 严格隔离跨端同步偏好 `AppPreferences`（`app_meta.app_preferences`，接入 E2EE 同步与 JSON 备份）与本机提醒配置 `DeviceReminderSettings`（`app_meta.device_reminder_settings`，绝不写入 `sync_ops` 或污染跨端）；内置提醒文案模板渲染引擎（`{{任务名}}`/`{{时间}}`/`{{第0步}}`/`{{自定义语}}` 等变量与非空回退）。
2. **39 工具全量 BYOA MCP、`faro` CLI 与实时热刷新/撤销**：MCP 工具从 12 个扩展至 **39 个**（`13 Read + 26 ReadWrite`，`serverInfo.name = "faro-mcp"`），覆盖全部非密钥设置与业务 CRUD（`ai_provider` 在 MCP 中严格只读、密钥永不暴露）；`faro mcp`（stdio）在宿主在线时自动经 `ipc.json` 代理至 `POST /mcp`，`handle_mcp_request_with_meta` 精确返回 `mutated`/`appearance_changed`/`reminders_changed` 触发即时 UI 热刷新、Mica/Acrylic 切换与提醒重排；所有设置变更写入 `undo_batches` 可一键回滚；扩展 `faro settings` / `lists` / `habits` / `task restore` 与迁移 `skills/faro-agent/SKILL.md`。
3. **主页双形态日历卡片与日视图直达**：重构 `DeskCalendarCard`，右上角提供「大数字（一页一天 3D 翻页）↔ 小数字（一页一月迷你月历，含农历/节假日与任务微点）」切换并持久化 `desk_calendar_mode`；点击月历任意日期直达 `CalendarView` 日视图并定位当日；日历拖拽新建时间块改为弹出锚定快添浮层（不再静默落库 `"新时间块"`）。
4. **Windows 右下角无焦点提醒、独立 Toast 开关与自定义音效**：纯 Win32 `SPI_GETWORKAREA` 避让任务栏定位右下角（`400×310`），默认启用 `WS_EX_NOACTIVATE` + `SWP_NOACTIVATE` 不抢焦点滑入；拆分系统 Toast 与右下角卡片独立开关、轻提醒可选自动收起秒数；内置 5 套纯 Web Audio 合成音效（`chime_soft` / `bell_crisp` / `marimba` / `zen_bowl` / `alarm_pulse`）并支持导入 ≤ 5 MB 本地音频（`<app_data_dir>/sounds/`）、音量调节与试听。
5. **Android 澎湃 OS 4 系统日历同步与动态 `StrongAlarmActivity`**：`dida-ffi` 扩展至 **22 个 JNI 导出**（新增 `getDeviceReminderSettingsJson` / `listCalendarSyncEventsJson`）；新增 `CalendarSyncManager.kt`，基于 `CUSTOM_APP_PACKAGE` 严格隔离托管事件，提供本地闹钟与 `CalendarContract` 独立双开关防双响及日历账户选择；重构 `StrongAlarmActivity.kt` 动态渲染模板标题/正文、稍后档位、自定义专注/破冰时长与 `MediaPlayer` 本地音频播放。
6. **渐进式全细节 `TaskComposerCard` 与交互打磨**：主任务页新建栏升级为支持实时中文 NLP + `manualDirty` 防覆盖 + 一键展开「专属提醒语 / 第 0 步 / 备注 / 初始子任务」的快添卡片；`TaskDetailDrawer` 同步补齐 `reminder_message`；`QuickCaptureBar` 升级为底部芯片可交互调参。
7. **三档 GPU 流体动效与 Faro 品牌全量收口**：引入 `animation_level`（`smooth` / `vivid` / `minimal`，仅用 GPU 合成属性 `transform`/`opacity`/`clip-path`，零常驻 Canvas/blur），升级方向感知 `AnimatePresence` 切页与上铰链 3D 日历翻折；全端托盘、子窗口、Toast、`faro://pair?...`（兼容解析旧 `didalike://`）、`faro-backup-YYYY-MM-DD.json`、开机自启 `Faro` 注册表项（自动清理旧 `DidaLike` 项）与 `skills/faro-agent/` 全面统一为 **Faro · 澄屿 / `faro`**。

### 评审拦截与工程加固亮点
- **同步与 MCP 原子安全**：补充同步引擎对远端 `app_preferences` 的字段校验（`c8633b7`）；将 MCP 多步写入改为原子事务并收紧 null/bool 校验，确保开机自启注册表写入发生在校验与 SQLite 提交之后并支持回滚（`24b2b7c` / `8e3cc3a`）。
- **调度与文件副作用安全**：修复 `TaskDiagnose`/`DumpResolve` 的 `reminders_changed` 标记，将旧自定义音频清理延后至数据库提交成功之后（`68cca8c`）；防护 `QuickCaptureBar` 过期 NLP 草稿与跨午夜日期漂移（`7b1530c`）。
- **动效与设置页稳定性**：修复 `AnimatePresence` 方向反转时子组件 `custom` 传递（`5d2e6c4` / `887f395`）；稳定 `SettingsDesktopTab` 稍后档位草稿 `snoozeDraft` 输入，Android 端保存失败跳过原生副作用，未授权日历权限时延后同步触发（`918a271`）。

- **终审修复波（Final Fix Wave）**：一次性清零终审全部 8 项 Important 发现（`SyncForegroundService` 与 CLI 品牌统一为 `Faro · 澄屿` / `Faro CLI`；拦截 `local_appearance.background_image_path` 远程 URL/控制字符并补齐 CSS 转义与旧 DB 消毒；Android 锁屏/通知完成任务补勾 `CalendarSyncManager.syncNow`；`AlarmReceiver` 强提醒回退通知遵循 `silent` 预设；`clear_custom_sound` 先提交 SQLite 再删盘；`SettingsAppearanceModal` 可见化偏好保存错误；`SettingsDesktopTab` 日历选项变更自动触发同步；`TaskComposerCard` 子任务失败重试不重复创建父任务；模板 `{{ 自定义语 }}` 支持空格容忍；`list_calendar_sync_events_json` 关闭同步时立即返回空列表并将 `horizon_days` 收紧至 `7..=90`）。

---

## 当前版本验证快照（2026-12-31 · Faro M1–M7 全里程碑终审修复后实测）

- **前端（`apps/app`）**：`tsc --noEmit` **0 错误**；Vitest **103 / 103** 通过（9 个测试文件，0 失败）；`npm run build`（`tsc && vite build`）通过（7.55s）。
- **Rust（Release `--offline` 模式全量验证）**：
  - `dida-core`：**132 / 132** 通过（0 失败）
  - `dida-ffi`：**10 / 10** 通过（0 失败）
  - `dida-cli`（`dida` + `faro`）：**21 / 21** 通过（4 单元测试 + 17 集成测试，0 失败）
  - `dida-app --features custom-protocol`：**41 / 41** 通过（0 失败）
  - **合计：307 / 307 项自动化检查全绿（0 失败）**
- **Windows 发行版（`release\`）**：
  - 体积：`FaroApp.exe` **9.70 MB**（10,170,880 B）、`faro.exe` **5.84 MB**（6,119,424 B）、`dida.exe` **5.84 MB**（6,119,424 B）。
  - 前序 `FaroApp.exe --silent` 与在线 IPC/MCP 实机采样（未改动守护进程/MCP 协议表面）：**WebView2 子进程 = 0（0 MB）**，Rust 宿主 **Private 4.12 MB**（稳控 $\le 11\text{ MB}$ 红线）/ **工作集 5.55 MB**；`GET /health` 返回 `{"ok":true,"app":"faro"}`，宿主 `POST /mcp` 与 `faro.exe mcp` stdio 均返回 `serverInfo.name = "faro-mcp"` 与精确 **39 个工具**。
- **Android 发行版（`release\Faro-HyperOS4-arm64-release.apk`）**：
  - 体积：**12.997 MiB**（13,628,552 B；稳控 $\le 13\text{ MiB}$ / 13,631,488 B 红线，余 **2,936 B**，后续新增依赖前建议先做体积瘦身）。
  - 校验：`apksigner verify --verbose` **Verifies**（APK Signature Scheme v2 = `true`，1 signer）；仅含单一原生库 `lib/arm64-v8a/libdida_app_lib.so`（11.08 MB / 11,614,936 B，零重复 `.so` / 零其他 ABI）与 1 个 `classes.dex`（1.50 MB / 1,574,568 B）；`llvm-nm -D --defined-only` 精确导出 **22 / 22** `Java_com_didalike_app_DidaNativeBridge_native*` 符号。
