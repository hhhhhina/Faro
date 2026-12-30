# Faro · 澄屿

> **离线优先 · 零 VPN · 零海外云 · 极致轻量的抗拖延待办 · 双轨心愿 · AI 记忆灯塔跨端套件**  
> *Faro* 源自拉丁语「灯塔」——既是拖延迷雾里照亮第 0 步的一束光，也是给所有外部私人 Agent 锚定方向的本地离线记忆灯塔。  
> 支持 **Windows 桌面端**、**小米澎湃 OS 4（HyperOS 4）手机 / 平板端** 与 **BYOA MCP / CLI（`faro`）**。

---

## 核心特性

### 1. 极致轻量化 & 后台静默零负担
- **Windows 桌面端**：[FaroApp.exe](apps/app/src-tauri) 完整 M1–M6 发行版仅 **9.27 MB**，CLI [faro.exe](crates/dida-cli) / [dida.exe](crates/dida-cli) 仅 **5.34 MB**（`opt-level = "z"` + `lto = "thin"` + `strip = true`）。
- **开机静默 0 WebView2 & 关闭即释放**：支持 `FaroApp.exe --silent`（开机自启默认模式），启动第 0 秒即不创建浏览器进程，实测仅占 **Private 3.9 MB / 工作集 5.0 MB**；正常打开后点击 `×` 进托盘也会彻底销毁 WebView2（0 进程 / 0 MB），同时保持提醒调度、每日自动滚动本地备份（保留 7 份）与 **`POST /mcp` 毫秒级响应**。
- **小米澎湃 OS 4 Android 端**：完整 v2 签名发布 APK 仅 **12.83 MB** — 严格单 `arm64-v8a` 单 `.so` 合并链接（**20 个 JNI 接口**零重复 SQLite）、纯原生 `AppWidgetProvider` + `RemoteViews` 桌面小组件、全新 **Faro · 澄屿** 自适应图标，零 Compose / 零 Glance / 零 FCM / 零 Google Play Services。

### 2. Cloudy 液态玻璃质感、4 档全区分氛围 & 轻量化游戏动效
- Windows 原生 Mica / Acrylic 透底叠加光学折射**液态玻璃 / 柔和毛玻璃**双材质、4 档零离屏模糊纯 CSS 氛围背景（**丝绸流光 / 极光纱幕 / 静谧点阵 / 极简纯色**）、三态可折叠/悬浮胶囊侧边栏、左栏 4 项分组设置中心（固定像素控件框，拖动字号不抖动）。
- 一次性 420–650ms 纯 SVG/CSS 成就动效（**0 常驻 GPU/Canvas**）：Boss 破盾动画、三档战利品微粒子（普通星芒 / 精良金色双环 / 史诗棱镜爆发）+ 浮动得分跳字、心愿充能流光，完整支持 `prefers-reduced-motion` 与静音开关。

### 3. M5 — 抗拖延破冰引擎 & 克制刷子感（Looter-Lite）双轨心愿经济
- **提醒弹窗三入口**：到点弹窗支持「开始专注」「**先试 5 分钟破冰**」（Windows 弹出精简番茄悬浮胶囊，Android 直达专注页）与 `10 / 20 / 30 / 60` 分钟稍后提醒（**二次自动升级强提醒**）。
- **Cloudy 单步隧道 & 4 选 1 零愧疚诊断**：`L2 精英 / L3 Boss` 任务一键进入单步隧道（破盾第 0 步 + 预备草稿 + 5 分钟破冰）；跨日拖延 $\ge 2$ 天自动浮现 4 选 1 温和出路（拆成小步 / 移等待区 / 换 2 分钟机械步 / 进冷宫，放弃零扣分）。
- **Append-Only 双轨心愿账本**：自由消费池（`T1 / T2` 日常小奖）与不可撤销梦想值（每次得分同步镜像 `+30%` 至锁定 `T3` 终极梦想，花小奖绝不拖慢大梦想）；离线双端并发记账绝不互相覆盖。
- **克制软护栏（有约束但不劝退）**：WIP 开坑 $> 3$ 时起步奖半额暂存「待解锁战利品袋」（收尾任意旧坑立刻全额释放）；极短 `L1` 任务第 6 条起柔和递减至 50% 软保底（永不归零）；顺手连击光环（`+10% / +20%`）与三档稀有度掉落（普通 / 精良 +30% / 史诗 +80% + 双倍梦想镜像）。

### 4. M6 — BYOA MCP 记忆灯塔 & 可选国内/本地 Ollama 单点触发
- **纯 Rust 内置 MCP 中枢（零 Node 依赖）**：
  - `faro mcp`（`stdio`）：本机任意外部 Agent（Antigravity / Claude / Codex / Cursor 等）秒级直连；
  - 宿主 `POST /mcp`（Streamable HTTP）：挂载在 9.1 MB 常驻 Rust 宿主本地鉴权服务上，支持「只读 / 读写」两档本机令牌与操作留痕回滚；
  - 暴露 12 个高语义 MCP 工具，核心 **`get_focus_brief`** 仅返回 **$\le 200$ 字记忆蒸馏摘要** + 今日卡壳清单 + 异步倾倒盒（`brain_dump_queue`），配合 **`attach_prep_draft`** 提前给 `L3 Boss` 任务写好第 0 步与前 30% 草稿。
- **可选单点 AI（默认完全关闭，0 聊天框 bloat）**：若填写自带国内兼容 OpenAI Key（DeepSeek / 硅基流动）或本地 Ollama（`127.0.0.1:11434/v1`），可在任务卡原地「**AI 侦察破盾**」及倾倒盒「**一键整理入库**」（离线未配时亦内置启发式/中文 NLP 兜底）。

### 5. 离线优先双向 E2EE 同步 & 全生态工作台
- `ChaCha20-Poly1305` 端到端加密 + 字段级 LWW/HLC 同步引擎，覆盖任务、清单、标签、习惯、专注、心愿、账本、记忆与倾倒盒；支持 mDNS 局域网实时同步（二维码 / 6 位 AEAD 配对）与坚果云兼容 WebDAV 混合同步。
- 中文自然语言快添、农历/法定节假日调休历（`tyme4rs`）、RRULE 自定义重复、四象限、任务页右侧独立「每日习惯」栏、番茄专注 3D 圆柱统计，以及滴答 CSV / `.ics` / 全量 JSON 备份自由迁徙。

---

## 仓库结构

```text
.
├── crates/
│   ├── dida-core/          # 共享核心：SQLite/WAL、Migration 0001–0006、economy、memory、mcp、ai_provider、E2EE 同步
│   ├── dida-ffi/           # Android 单 .so JNI 桥接层（20 个原生导出接口 + 共享 Arc<DidaDb>）
│   └── dida-cli/           # 命令行与纯 Rust MCP stdio 入口（faro.exe / dida.exe）
├── apps/app/
│   ├── src/                # React 19 + TypeScript + Tailwind v4 + Motion 前端（Cloudy 液态玻璃 + M5/M6 UI）
│   └── src-tauri/          # Tauri v2 壳（Windows 桌面托盘/胶囊/宿主 /mcp + Android HyperOS 4 原生 Kotlin/XML）
├── scripts/
│   └── build-android-apk.ps1  # Windows 本地 CLI 一键构建并签名 arm64-v8a APK（无需 Android Studio）
├── skills/dida-agent/      # AI Agent 调用指南 Skill（faro CLI + faro mcp + /mcp）
├── docs/superpowers/       # 架构设计规格（含 M5–M6 终版规格书）与实现计划
└── DEVLOG.md               # 完整开发日志（M1–M6 演进、性能实测与工程踩坑复盘）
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
# 输出：target/release/FaroApp.exe (~9.27 MB)、target/release/faro.exe & dida.exe (~5.34 MB)
```

### 3. 本地一键构建签名 Android `arm64-v8a` APK（无需 Android Studio）

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File "scripts/build-android-apk.ps1"
# 输出：apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk (~12.83 MB)
```

---

## 相关文档

- 详细研发历程、实机性能采样与踩坑复盘见 **[DEVLOG.md](DEVLOG.md)**。
- M1–M4 原始架构规格见 [docs/superpowers/specs/2026-12-25-didalike-design.md](docs/superpowers/specs/2026-12-25-didalike-design.md)。
- M5–M6 终版规格书见 [docs/superpowers/specs/2026-12-30-m5-m6-antiprocrastination-byoa-design.md](docs/superpowers/specs/2026-12-30-m5-m6-antiprocrastination-byoa-design.md)。
