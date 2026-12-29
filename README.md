# DidaLike *(暂定代号 — 正式应用名与图标即将定稿)*

> **离线优先、零 VPN、零 Google 服务、极致轻量的个人任务 · 日历 · 习惯 · 番茄专注跨端套件**  
> 支持 **Windows 桌面端**、**小米澎湃 OS 4（HyperOS 4）手机 / 平板端** 与 **AI Agent CLI**。

---

## 核心特性

- **极简与轻量化优先**
  - **Windows 端**：[dida-app.exe](apps/app/src-tauri) 发行版仅 **8.54 MB**，CLI [dida.exe](crates/dida-cli) 仅 **5.05 MB**（`opt-level = "z"` + `lto = "thin"` + `strip = true`）。
  - **澎湃 OS 4 Android 端**：完整 v2 签名发布 APK 仅 **12.03 MB** — 严格单 `arm64-v8a` ABI、单原生库 `libdida_app_lib.so`（`10.44 MB`，将 `dida-ffi` 16 个 JNI 接口与 Tauri 合并链接，零重复 SQLite 依赖）、纯原生 `AppWidgetProvider` + `RemoteViews`（零 Compose / 零 Glance / 零 FCM / 零 Google Play Services）。
- **Cloudy 液态玻璃质感与桌面台历动效**
  - 借鉴 [`nya-owo/cloudy`](https://github.com/nya-owo/cloudy) 的视觉与动效语言：双高光折射液态玻璃材质（`液态玻璃 / 柔和毛玻璃` 可切）、纯 GPU CSS 丝绸流光氛围背景（`丝绸流光 / 柔和微光 / 极简纯色`，零 WebGL/Canvas）、今日台历卡片与 3D 翻页日历动效，完整支持 `prefers-reduced-motion`。
  - 自适应 **澎湃 OS 4 手机竖屏**（底部液态玻璃导航栏 + 侧滑抽屉 + 全屏任务详情）与 **平板横屏**（分栏视图），完整适配 Android 15 Edge-to-Edge 状态栏、挖孔屏与输入法避让。
- **提醒弹窗直连番茄专注 & 二次强提醒升级（全端统一）**
  - 任务到时提醒弹窗支持一键 **「开始专注」**（事务级绑定任务启动计时、消除提醒，Windows 自动弹出**番茄悬浮胶囊**，Android 自动直达番茄专注页并同步活跃会话）。
  - **「稍后提醒」**提供 `10 / 20 / 30 / 60` 分钟四档预设，由共享核心 `dida-core`（Migration `0004`）记录 `snooze_count`，**第二次提醒自动升级为强提醒**。
  - Windows 桌面仅保留精简的**番茄悬浮胶囊**与全局快添；Android 端提供 14 天自动续期闹钟、`setAlarmClock` 锁屏强提醒覆盖层、澎湃 OS 4 防杀权限一键自检引导，以及「今日待办 / 周历日程 / 习惯打卡」3 个纯原生桌面小组件。
  - 每台设备可独立配置「本机提醒策略」（`全部提醒 / 仅轻提醒 / 仅同步不响铃`），仅本地生效不同步。
- **离线优先双向端到端加密同步（国内直连）**
  - 字段级 LWW + HLC 混合逻辑时钟合并引擎，所有本地同步负载使用 `ChaCha20-Poly1305` 端到端加密，支持 `DIDA1-` 恢复码。
  - **局域网直连同步**：mDNS 自动发现 + AEAD 加密二维码 / 6 位配对码，Windows 托管局域网同步主机，Android 仅在已配对且连入 Wi-Fi 时启动轻量前台同步服务，离开 Wi-Fi 自动停止。
  - **坚果云兼容 WebDAV 同步**：不依赖任何海外云服务，支持增量加密分片与混合同步接力。
- **任务 / 日历 / 习惯 / 专注 / 导入导出 / AI Agent CLI**
  - 中文自然语言快添解析、中国农历与法定节假日/调休历（`tyme4rs`）、复杂重复规则（RRULE）、四象限、习惯打卡、番茄倒计时/正计时与 3D 圆柱统计图。
  - 支持滴答清单 CSV、iCalendar `.ics`、全量 JSON 备份导入导出，以及面向 AI Agent 的结构化 JSON CLI（`dida`）与配套 Skill（`skills/dida-agent/`）。

---

## 仓库结构

```text
.
├── crates/
│   ├── dida-core/          # 共享核心：SQLite/WAL、Migration 0001–0004、日历/农历、提醒升级、E2EE 同步引擎
│   ├── dida-ffi/           # Android 单 .so JNI 桥接层（16 个原生导出接口 + 共享 Arc<DidaDb>）
│   └── dida-cli/           # 命令行与 AI Agent CLI（dida.exe）
├── apps/app/
│   ├── src/                # React 19 + TypeScript + Tailwind v4 + Motion 前端（Cloudy 液态玻璃）
│   └── src-tauri/          # Tauri v2 壳（Windows 桌面托盘/胶囊 + Android HyperOS 4 原生 Kotlin/XML 层）
├── scripts/
│   └── build-android-apk.ps1  # Windows 本地 CLI 一键构建并签名 arm64-v8a APK（无需 Android Studio）
├── skills/dida-agent/      # AI Agent 调用指南 Skill
├── docs/superpowers/       # 架构设计规格（specs）与各里程碑实现计划（plans）
└── DEVLOG.md               # 完整开发日志（M1–M4 架构演进、瘦身实测与工程踩坑记录）
```

---

## 本地构建与测试

### 1. 运行全量测试

```powershell
# 前端类型检查、单测与生产构建
cd apps/app
npx tsc --noEmit && npx vitest run && npm run build

# Rust 全工作区与内置资源包校验
cd ../..
cargo test --workspace --offline
cargo test -p dida-app --features custom-protocol --offline
```

### 2. 构建 Windows 轻量发行版

```powershell
cargo build --release -p dida-app --features custom-protocol --offline
cargo build --release -p dida-cli --offline
# 输出：target/release/dida-app.exe (~8.5 MB) 与 target/release/dida.exe (~5.1 MB)
```

### 3. 本地一键构建签名 Android `arm64-v8a` APK（无需 Android Studio）

依赖便携 JDK 17、Android CLI SDK（API 35/36 + NDK 27）及 Rust `aarch64-linux-android` 目标。脚本会自动在仓库外 `$env:USERPROFILE\.didalike\android-local-release.jks` 初始化本地签名密钥库并执行 `apksigner verify` 校验：

```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File "scripts/build-android-apk.ps1"
# 输出：apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk (~12 MB)
```

---

## 开发日志与后续计划

- 详细研发历程、技术决策与踩坑复盘请见 **[DEVLOG.md](DEVLOG.md)**。
- 原始系统架构规格见 [docs/superpowers/specs/2026-12-25-didalike-design.md](docs/superpowers/specs/2026-12-25-didalike-design.md)。
- **下一步（待办）**：
  - [ ] 敲定正式 App 名称与全平台图标（Windows `.ico` + 澎湃 OS 4 自适应图标）
  - [ ] 在真实澎湃 OS 4 手机与平板完成装机与权限/同步/小组件真机实测
