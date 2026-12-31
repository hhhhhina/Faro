# Faro · 澄屿

> **离线优先 · 零 VPN · 零海外云 · 极致轻量的抗拖延待办 · 双轨心愿 · AI 记忆灯塔跨端套件**  
> *Faro* 源自拉丁语「灯塔」——既是拖延迷雾里照亮第 0 步的一束光，也是给所有外部私人 Agent 锚定方向的本地离线记忆灯塔。  
> 支持 **Windows 桌面端**、**小米澎湃 OS 4（HyperOS 4）手机 / 平板端** 与 **BYOA MCP / CLI（`faro`）**。

---

## 核心特性

### 1. 极致轻量化 & 后台静默零负担
- **Windows 桌面端**：[FaroApp.exe](apps/app/src-tauri) 完整 M1–M7 发行版仅 **9.70 MB**，CLI [faro.exe](crates/dida-cli) / [dida.exe](crates/dida-cli) 仅 **5.84 MB**（`opt-level = "z"` + `lto = "thin"` + `strip = true`）。
- **开机静默 0 WebView2 & 关闭即释放**：支持 `FaroApp.exe --silent`（开机自启默认写入 `HKCU\...\Run\Faro` 并自动清理旧 `DidaLike` 项），启动第 0 秒即不创建浏览器进程，实测仅占 **Private 4.12 MB / 工作集 5.55 MB**（0 个 WebView2 子进程）；正常打开后点击 `×` 进托盘也会彻底销毁 WebView2（0 进程 / 0 MB），同时保持提醒调度、每日自动滚动本地备份（保留 7 份）与 **`POST /mcp` 毫秒级响应**。
- **小米澎湃 OS 4 Android 端**：完整 v2 签名发布 APK 仅 **12.997 MiB**（13,628,552 B，稳控 ≤ 13 MiB 红线）— 严格单 `arm64-v8a` 单 `.so` 合并链接（**22 个 JNI 接口**零重复 SQLite）、纯原生 `AppWidgetProvider` + `RemoteViews` 桌面小组件、`CalendarContract` 系统日历同步与全新 **Faro · 澄屿** 自适应图标，零 Compose / 零 Glance / 零 FCM / 零 Google Play Services。

### 2. Cloudy 液态玻璃、双形态主页日历 & 流体 GPU 动效
- Windows 原生 Mica / Acrylic 透底叠加光学折射**液态玻璃 / 柔和毛玻璃**双材质、4 档零离屏模糊纯 CSS 氛围背景（**丝绸流光 / 极光纱幕 / 静谧点阵 / 极简纯色**）、三态可折叠/悬浮胶囊侧边栏、左栏 4 项分组设置中心（`外观与动效 / 提醒与个性化 / 数据与同步 / AI 与记忆`，固定像素控件框防字号抖动）。
- **双形态主页台历卡片**：支持「**大数字**（一页一天上铰链 3D 翻页）↔ **小数字**（一页一月迷你月历，含农历/节假日与任务微点）」一键切换并跨端同步偏好；点击月历任意日期**直达「日历 → 日视图」**并定位该日。
- **三档动画强度（`animation_level`：`smooth` / `vivid` / `minimal`）**：纯 GPU 合成属性（`transform` / `opacity` / `clip-path`），方向感知主视图切换、拟真 3D 纸张翻折，叠加一次性 420–650ms SVG/CSS 破盾与三档战利品微粒子动效，**0 常驻 GPU/Canvas**，完整兼容 `prefers-reduced-motion`。

### 3. M5 — 抗拖延破冰引擎 & 克制刷子感（Looter-Lite）双轨心愿经济
- **提醒弹窗三入口**：到点弹窗支持「开始专注」「**先试 5 分钟破冰**」（Windows 弹出精简番茄悬浮胶囊，Android 直达专注页）与 `10 / 20 / 30 / 60` 分钟稍后提醒（**二次自动升级强提醒**）。
- **Cloudy 单步隧道 & 4 选 1 零愧疚诊断**：`L2 精英 / L3 Boss` 任务一键进入单步隧道（破盾第 0 步 + 预备草稿 + 5 分钟破冰）；跨日拖延 $\ge 2$ 天自动浮现 4 选 1 温和出路（拆成小步 / 移等待区 / 换 2 分钟机械步 / 进冷宫，放弃零扣分）。
- **Append-Only 双轨心愿账本**：自由消费池（`T1 / T2` 日常小奖）与不可撤销梦想值（每次得分同步镜像 `+30%` 至锁定 `T3` 终极梦想，花小奖绝不拖慢大梦想）；离线双端并发记账绝不互相覆盖。
- **克制软护栏（有约束但不劝退）**：WIP 开坑 $> 3$ 时起步奖半额暂存「待解锁战利品袋」（收尾任意旧坑立刻全额释放）；极短 `L1` 任务第 6 条起柔和递减至 50% 软保底（永不归零）；顺手连击光环（`+10% / +20%`）与三档稀有度掉落（普通 / 精良 +30% / 史诗 +80% + 双倍梦想镜像）。

### 4. M6–M7 — 39 工具全量 BYOA MCP、`faro` CLI & 记忆灯塔
- **纯 Rust 内置 MCP 中枢（零 Node 依赖，`serverInfo.name = "faro-mcp"`）**：
  - `faro mcp`（`stdio`）：宿主在线时自动通过 `ipc.json` 代理至 `POST /mcp` 实现桌面端秒级热刷新，离线无缝回退直连 SQLite；
  - 宿主 `POST /mcp`（Streamable HTTP）：挂载在 4.12 MB 静默常驻 Rust 宿主本地鉴权服务上，严格区分「只读 / 读写」两档本机令牌，屏蔽一切明文密钥与 `ai_provider` 篡改；
  - 暴露 **39 个强类型 MCP 工具（`13 Read + 26 ReadWrite`）**：覆盖全局设置读写重置（外观、本机外观、个性化偏好、提醒策略、开机自启，全部自动触发 UI 热刷新与提醒重排并写入撤销历史）、任务/清单/习惯/心愿/日历/专注统计/记忆/倾倒盒完整 CRUD 与批量规划；
  - 核心 **`get_focus_brief`** 仅返回 **$\le 200$ 字记忆蒸馏摘要** + 今日卡壳清单 + 异步倾倒盒，配合 **`attach_prep_draft`** 提前写好第 0 步与前 30% 草稿；配套 `faro settings` / `lists` / `habits` / `task restore` 等完整 CLI 命令（见 [skills/faro-agent/SKILL.md](skills/faro-agent/SKILL.md)）。
- **可选单点 AI（默认完全关闭，0 聊天框 bloat）**：填写自带国内兼容 OpenAI Key（DeepSeek / 硅基流动）或本地 Ollama（`127.0.0.1:11434/v1`）后，可在任务卡原地「**AI 侦察破盾**」及倾倒盒「**一键整理入库**」（离线未配时内置启发式/中文 NLP 兜底）。

### 5. M7 — 右下角无打扰提醒、自定义音效、Android 系统日历同步与全细节快添
- **Windows 右下角无焦点提醒卡片**：避让任务栏定位右下角（`400×310`），默认 `WS_EX_NOACTIVATE` + `SWP_NOACTIVATE` 绝不抢焦点；系统 Toast 与玻璃卡片独立双开关、轻提醒可选自动收起秒数；全局标题/正文模板支持 `{{任务名}}`/`{{时间}}`/`{{第0步}}`/`{{自定义语}}` 变量与单任务 `reminder_message` 覆盖；内置 5 套纯 Web Audio 合成音效 + ≤ 5 MB 本地音频导入、音量与试听。
- **Android 澎湃 OS 4 系统日历同步 & 动态强提醒**：`CalendarContract` 托管事件严格隔离（`CUSTOM_APP_PACKAGE`），支持自选日历账户与独立双开关（本地闹钟 / 系统日历 / 两者双开）；锁屏强提醒 `StrongAlarmActivity` 动态渲染模板文案、稍后按钮组、专注/破冰时长与 `MediaPlayer` 自定义闹钟铃声。
- **渐进式全细节 `TaskComposerCard`**：默认简洁单行支持实时中文自然语言解析（手动修改 `manualDirty` 防覆盖），可原地展开专属提醒语、第 0 步、备注 Markdown 与初始子任务；详情抽屉 100% 对等，全局快添窗支持芯片交互切换，日历拖拽新建时间块弹出锚定快添浮层。

### 6. 离线优先双向 E2EE 同步 & 全生态工作台
- `ChaCha20-Poly1305` 端到端加密 + 字段级 LWW/HLC 同步引擎，覆盖任务（含 `reminder_message`）、清单、标签、习惯、专注、心愿、账本、记忆、倾倒盒、`theme_config` 与 `app_preferences`（本机提醒与音频路径严格隔离不跨端）；支持 mDNS 局域网实时同步（`faro://pair?...` 二维码 / 6 位 AEAD 配对，兼容解析旧链接）与坚果云兼容 WebDAV 混合同步。
- 中文自然语言快添、农历/法定节假日调休历（`tyme4rs`）、RRULE 自定义重复、四象限、任务页右侧独立「每日习惯」栏、番茄专注 3D 圆柱统计，以及滴答 CSV / `.ics` / 全量 JSON 备份（`faro-backup-YYYY-MM-DD.json`）自由迁徙。

---

## 仓库结构

```text
.
├── crates/
│   ├── dida-core/          # 共享核心：SQLite/WAL、Migration 0001–0007、settings、economy、memory、mcp（39 工具）、ai_provider、E2EE 同步
│   ├── dida-ffi/           # Android 单 .so JNI 桥接层（22 个原生导出接口 + 共享 Arc<DidaDb>）
│   └── dida-cli/           # 命令行与纯 Rust MCP stdio 代理入口（faro.exe / dida.exe）
├── apps/app/
│   ├── src/                # React 19 + TypeScript + Tailwind v4 + Motion 前端（Cloudy 液态玻璃 + M5–M7 UI）
│   └── src-tauri/          # Tauri v2 壳（Windows 右下角无焦点提醒/托盘/胶囊/宿主 /mcp + Android CalendarContract/强提醒 Kotlin/XML）
├── scripts/
│   └── build-android-apk.ps1  # Windows 本地 CLI 一键构建并签名 arm64-v8a APK（无需 Android Studio）
├── skills/faro-agent/      # AI Agent 调用指南 Skill（faro CLI + faro mcp 39 工具 + /mcp）
├── docs/superpowers/       # 架构设计规格（含 M5–M6 与 M7 终版规格书）与实现计划
└── DEVLOG.md               # 完整开发日志（M1–M7 演进、性能实测与工程踩坑复盘）
```

---

## 本地构建与测试

### 1. 运行全量测试

```powershell
# 前端类型检查、单测与生产构建
cd apps/app
npx tsc --noEmit && npx vitest run && npm run build

# Rust Release 模式全量测试（复用 release 缓存，避免膨胀 target/debug）
cd ../..
cargo test -p dida-core --release --offline
cargo test -p dida-ffi --release --offline
cargo test -p dida-cli --release --offline
cargo test -p dida-app --release --features custom-protocol --offline
```

### 2. 构建 Windows 轻量发行版

```powershell
cargo build --release -p dida-app --features custom-protocol --offline
cargo build --release -p dida-cli --offline
# 输出：target/release/FaroApp.exe (~9.70 MB)、target/release/faro.exe & dida.exe (~5.84 MB)
```

### 3. 本地一键构建签名 Android `arm64-v8a` APK（无需 Android Studio）

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File "scripts/build-android-apk.ps1"
# 输出：apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk (~12.997 MiB)
```

---

## 相关文档

- 详细研发历程、实机性能采样与踩坑复盘见 **[DEVLOG.md](DEVLOG.md)**。
- M1–M4 原始架构规格见 [docs/superpowers/specs/2026-12-25-didalike-design.md](docs/superpowers/specs/2026-12-25-didalike-design.md)。
- M5–M6 终版规格书见 [docs/superpowers/specs/2026-12-30-m5-m6-antiprocrastination-byoa-design.md](docs/superpowers/specs/2026-12-30-m5-m6-antiprocrastination-byoa-design.md)。
- M7 终版规格书见 [docs/superpowers/specs/2026-12-30-m7-ai-control-ux-reminders-design.md](docs/superpowers/specs/2026-12-30-m7-ai-control-ux-reminders-design.md)。
