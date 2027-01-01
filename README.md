# Faro · 澄屿

> **离线优先 · 极致轻量的跨端个人待办、日历、专注与 AI 协作套件**  
> *Faro* 源自拉丁语「灯塔」——既是拖延迷雾里照亮第 0 步的一束光，也是面向外部私人 Agent 的本地离线记忆与日程灯塔。  
> 支持 **Windows 桌面端**、**小米澎湃 OS 4（HyperOS 4）Android 端**，以及原生 **`faro` CLI 与 MCP 服务**。

---

## 核心特性

### 主页与任务
- **双形态「今天」主页**：顶部一键在 **驾驶舱（Cockpit）** 与 **自适应泡泡板（Bubbles）** 之间切换；泡泡按内容权重自动分配 `S / M / L` 尺寸并支持指针拖拽重排，组合日期、专注焦点、今日时间线、任务、习惯、奖励与 AI 状态。
- **收敛式四主导航**：全应用聚焦 **今天 · 日历 · 专注 · AI** 四个主目的地，底部收纳 **历史** 与 **设置**；收集箱 / 最近 7 天 / 清单 / 标签整合为「今天」顶栏范围筛选，任务区支持 **列表 ⇄ 四象限** 即时切换。
- **极简单行与自然语言快添**：`TaskComposerCard` 与全局快添窗（`Ctrl+Alt+Space`）支持实时中文自然语言解析与内联芯片点改，可按需展开提醒语、第 0 步、备注与初始子任务。
- **双形态主页日历**：台历卡片支持 **大数字（一页一天 3D 翻页）** 与 **小数字（一页一月迷你月历，含农历与节假日调休）** 一键切换，点击任意日期直达「日历 → 日视图」；支持公历、农历、中国法定工作日与按完成日顺延重复规则。

### AI 中枢（核心亮点）
- **零内置聊天框、零应用内 AI 联网调用**：应用本体不塞入聊天窗，也不绑定任何云端大模型，专注让用户自带的外部私人 Agent（**Antigravity / Claude / Cursor / Codex**）以标准、透明、可撤销的方式接管日程与配置。
- **一键接入与委托单**：AI 中枢集中展示本机宿主与 MCP 状态、最近活跃的 Agent、两档本地 Bearer 令牌（`read` / `read_write`）、各客户端一键复制接入配置，以及「规划今天 / 整理收集箱 / 拆解任务 / 修改设置」等带上下文的委托请求队列。
- **安全可控的提案审批**：支持在 **自动执行（`auto`）** 与 **需我确认（`approve`）** 之间一键切换；开启审批后，外部 Agent 发起的所有写入工具会自动进入待审提案队列，展示人类可读摘要并支持单项或批量采纳/拒绝，采纳时原子回放并具备目标变更过期保护（`stale`）。
- **按批撤销与 40 工具纯 Rust MCP**：所有外部写入自动进入 AI 活动流并支持按批一键撤销；内置零 Node 依赖的纯 Rust MCP（`serverInfo.name = "faro-mcp"`，**13 只读 + 27 读写 = 40 工具**），同时提供 `faro mcp`（stdio，宿主在线自动热刷新代理、离线直连 SQLite）与宿主 `POST /mcp`（Streamable HTTP），并配套完整 `faro` CLI（详见 [skills/faro-agent/SKILL.md](skills/faro-agent/SKILL.md)）。

### 克制提醒与专注工作台
- **Windows 无打扰提醒与自定义音效**：右下角紧凑 `360×190` 无焦点玻璃卡片（`WS_EX_NOACTIVATE` 避让任务栏且绝不抢前台输入焦点），与系统 Toast 独立开关；支持自定义标题/正文变量模板、单任务专属提醒语、5 套纯 Web Audio 提示音与本地音频导入（≤ 5 MB）。
- **Android 澎湃 OS 4 双通道提醒与原生小组件**：支持「本地闹钟（锁屏强提醒）」与「系统日历（`CalendarContract` 托管隔离）」独立双开关，提供 3 款零 WebView 冷启动的原生 `AppWidgetProvider` 桌面小组件。
- **专注工作台与抗拖延破冰**：统一收口 **计时（番茄钟 / 正计时心流）· 习惯（早/午/晚/全天打卡）· 奖励（双轨心愿池）**；支持 5 分钟破冰试跑、单步隧道、跨日拖延 4 选 1 零愧疚诊断，以及消费池与不可撤销梦想值分离的只追加心愿账本。
- **统一历史抽屉与跨端返回导航**：集中管理 **已完成 · 回收站 · 撤销记录 · AI 活动**；桌面端支持鼠标侧键（含 Win32 原生钩子兜底）与 `Alt+←/→`，Android 端无缝接入全面屏侧滑预测性返回。

### 隐私同步与极致轻量
- **本地 SQLite WAL + 端到端加密同步**：全量数据存于设备本地（Windows `%APPDATA%\Faro\faro.db`），启动自动滚动保留最近 7 份本地备份；基于 `ChaCha20-Poly1305` 与混合逻辑时钟（HLC）字段级合并，支持 mDNS 局域网实时同步（`faro://pair?...` 二维码 / 6 位码配对）与坚果云兼容 WebDAV 混合同步，并支持 JSON、CSV 与 `.ics` 自由迁移。
- **轻量体积与静默零负担（`0.8.0` 实测）**：
  - **Windows 桌面端**：`FaroApp.exe` **9.88 MB**；`FaroApp.exe --silent` 开机静默态 **0 个 WebView2 进程**，Rust 宿主仅占 **Private 4.04 MB / 工作集 5.55 MB**（处理 HTTP 与 stdio MCP 请求后保持 Private 4.04 MB），同时保持提醒调度、同步与 `POST /mcp` 毫秒级响应。
  - **Windows CLI / MCP**：`faro.exe` **6.01 MB**（单文件纯 Rust，零运行时依赖）。
  - **Android 澎湃 OS 4 APK**：`Faro-HyperOS4-arm64-release.apk` **12.85 MB**（`13,475,255 B`，单 `arm64-v8a` 单 `.so` 合并链接、22 个 JNI 接口，零 Google Play Services / FCM / Compose）。

---

## 下载与使用

前往 **GitHub Releases** 下载对应平台的预编译发行版：
- **Windows 桌面端**：`FaroApp.exe`（绿色单文件，支持 `--silent` 静默驻留托盘）
- **Windows CLI / MCP**：`faro.exe`（放入 `PATH` 即可使用 `faro` 命令与 `faro mcp`）
- **Android（小米澎湃 OS 4 `arm64-v8a`）**：`Faro-HyperOS4-arm64-release.apk`（包名 `com.faro.app`，v2 签名）

---

## MCP 与 CLI 快速上手

### 接入外部 Agent（MCP stdio）
在 Antigravity、Claude Desktop、Cursor 或 Codex 的 MCP 配置中添加（亦可在应用内「AI → 连接」一键复制）：

```json
{
  "mcpServers": {
    "faro": {
      "command": "faro",
      "args": ["mcp"]
    }
  }
}
```

> 当 `FaroApp.exe` 在后台运行时，`faro mcp` 会自动通过本地 IPC 转发至 `POST http://127.0.0.1:<port>/mcp`，所有写入即时触发桌面界面与提醒热刷新；宿主关闭时自动降级直连本地 SQLite。

### 常用 CLI 命令

```powershell
# 查看 AI 中枢状态、切换审批策略与处理提案
faro ai status --json
faro ai policy approve --json
faro ai proposals ls --json
faro ai accept --all --json

# 日程读取、空闲时段与智能简报
faro agent brief --json
faro agenda --from today --to tomorrow --json
faro free-slots --from today --to tomorrow --work-hours 09:00-22:00 --json

# 添加、完成与按批撤销
faro add "整理季度复盘" --start tomorrow --priority high --json
faro undo --json
```

---

## 仓库结构

```text
.
├── crates/
│   ├── faro-core/          # 共享核心：SQLite WAL、迁移 0001–0008、设置目录、提醒、经济、记忆、AI 中枢、40 工具 MCP、E2EE 同步
│   ├── faro-ffi/           # Android 单 .so 静态合并 JNI 桥接（22 个导出函数，共享 Arc<FaroDb>）
│   └── faro-cli/           # 原生命令行与纯 Rust MCP stdio 代理（faro.exe）
├── apps/app/
│   ├── src/                # React 19 + TypeScript + Tailwind v4 + Motion 前端
│   └── src-tauri/          # Tauri v2 壳（Windows 无焦点提醒/托盘/宿主 /mcp + Android Kotlin 小组件/闹钟/日历同步）
├── scripts/
│   └── build-android-apk.ps1  # Windows 本地 CLI 一键构建并签名 arm64-v8a APK（无需 Android Studio）
├── skills/faro-agent/      # 外部 AI Agent 调用说明 Skill（SKILL.md）
├── docs/design/            # 架构与各版本核心设计文档
└── DEVLOG.md               # 版本更新日志与实测指标
```

---

## 源码构建与测试

### 1. 运行全量自动化测试

```powershell
# 前端类型检查、单元测试与生产构建
cd apps/app
npx tsc --noEmit && npx vitest run && npm run build

# Rust Release 模式全量测试
cd ../..
cargo test -p faro-core --release --offline
cargo test -p faro-ffi --release --offline
cargo test -p faro-cli --release --offline
cargo test -p faro-app --release --features custom-protocol --offline
```

### 2. 构建 Windows 发行版

```powershell
cargo build --release -p faro-app --features custom-protocol --offline
cargo build --release -p faro-cli --offline
# 输出：target/release/FaroApp.exe 与 target/release/faro.exe
```

### 3. 本地构建签名 Android `arm64-v8a` APK

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File "scripts/build-android-apk.ps1"
# 首次运行将在 %USERPROFILE%\.faro\ 自动生成并持久化签名密钥库
# 输出：apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
```

---

## 更多文档

- 版本更新日志与实测指标见 [DEVLOG.md](DEVLOG.md)。
- 架构与模块设计文档见 [docs/design/](docs/design/)：
  - [基础架构设计](docs/design/architecture.md)
  - [抗拖延破冰、双轨心愿经济与 MCP 记忆灯塔](docs/design/anti-procrastination-and-mcp.md)
  - [个性化配置、无打扰提醒与跨端日历同步](docs/design/reminders-and-personalization.md)
  - [信息架构收敛、AI 中枢与主页重建（0.8.0）](docs/design/consolidation-ai-hub-and-home.md)
