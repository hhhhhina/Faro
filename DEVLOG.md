# 开发日志（DEVLOG）

> 记录项目从 0 到 M4 全里程碑落地的完整演进过程（2026-12-25 — 2026-12-29，共 70 次提交）。  
> 初始设计规格：[docs/superpowers/specs/2026-12-25-didalike-design.md](docs/superpowers/specs/2026-12-25-didalike-design.md)

---

## 总览：四阶段里程碑进度

| 里程碑 | 完成日期 | 合并提交 | 核心交付 | 测试规模 |
| :--- | :--- | :--- | :--- | :--- |
| **M1 — 核心底座与桌面初版** | 2026-12-25 | `4a2b5d5` | `dida-core` SQLite/WAL、任务/日历/农历/节假日、习惯、番茄钟、毛玻璃主题系统、`dida` CLI & Agent Skill | Rust + Vitest 基线全绿 |
| **M2 — 桌面生产力与交互打磨** | 2026-12-26 | `fc66cbe` | Migration `0002`、中文自然语言快添、滴答 CSV / `.ics` / 全量 JSON 备份、Windows 托盘/强提醒、3D 圆柱统计、行内子任务与弹簧动效 | Rust + Vitest 扩展全绿 |
| **M3 — 离线优先双向加密同步** | 2026-12-29 | `d6f9388` | Migration `0003`、Field-Level LWW + HLC、`ChaCha20-Poly1305` 端到端加密、AEAD 二维码/6 位码配对、mDNS 局域网同步 + 坚果云兼容 WebDAV 混合同步 | Rust 136 + `custom-protocol` 24 + Vitest 63 |
| **M4 — 澎湃 OS 4 超轻量 Android + Cloudy 设计语言** | 2026-12-29 | `1239ac9` | Migration `0004`（二次提醒自动升级强提醒）、提醒直连番茄专注、Windows 精简仅留番茄悬浮胶囊、Cloudy 液态玻璃与台历翻页、单 `.so` 12.03 MB 签名 `arm64-v8a` APK、原生闹钟/Wi-Fi 同步/3 小组件 | Rust 154 + `custom-protocol` 30 + Vitest 72（共 256 项检查全绿） |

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

## 当前版本验证快照（2026-12-30）

- **前端**：`tsc --noEmit` 0 错误；Vitest **73 / 73** 通过（7 个测试套件）；`vite build` 通过。
- **Rust**：`cargo test --workspace --offline` **155 / 155** 通过；`dida-app --features custom-protocol` **31 / 31** 通过（共 **259 项自动化检查全绿**）。
- **Windows 发行版实机采样**：
  - 体积：`dida-app.exe`（**8.60 MB**）、`dida.exe`（**5.05 MB**）。
  - 前台打开态：Rust 宿主 Private **14.3 MB**（WS **43.8 MB**）；WebView2 GPU 私有提交从 `606.5 MB` 降至 **373.7 MB**；CLI IPC 读写回环全通过。
  - 关闭主窗口进托盘（静默提醒态）：WebView2 **6 → 0 个进程（0 MB）**，仅剩单 Rust 宿主 Private **9.1 MB** / WorkingSet **3.4–6.3 MB**，3 秒累计 CPU 仅 **15–31 ms**，IPC 与提醒调度全在线。
- **Android 发行版**：`app-universal-release.apk`（**12.07 MB**）通过 `apksigner verify --verbose`（v2 签名）、单 `arm64-v8a/libdida_app_lib.so` 校验。

---

## 下一步计划

- **品牌定型**：敲定正式 App 名称与全套图标（Windows `.ico` / 托盘图标 + 澎湃 OS 4 自适应图标），更新应用元数据并重出正式包。
- **真机实测**：在小米澎湃 OS 4 手机与平板完成真机安装、防杀权限引导、锁屏强提醒、Wi-Fi 双向同步及 3 个原生桌面小组件实测，针对实机手感继续微调。
