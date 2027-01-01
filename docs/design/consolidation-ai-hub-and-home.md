# Faro · 澄屿 信息架构收敛、AI 中枢与主页重建（0.8.0）

> **状态**：已落地（`0.8.0`）  
> **目标**：全面统一为 **Faro** 品牌与包名、瘦身 Android APK、收敛全局导航与设置项、将外部 AI 升级为应用头条「AI 中枢」、重建双形态主页并补齐跨端返回导航。

---

## 1. 信息架构治理原则

1. **四主目的地，不再膨胀**：**今天（Today）· 日历（Calendar）· 专注（Focus）· AI**，底部仅保留**历史（History）**与**设置（Settings）**两个工具入口。
2. **一处操作，多处摘要**：每项功能有且仅有一个操作主场，主页只以自适应泡泡展示摘要或轻量快捷动作。
3. **设置分层与单一事实源（Settings Catalog）**：
   - Rust 侧维护强类型设置目录（`key`、`label`、`group`、`level`、`kind: bool | enum | range | text | list` 及范围约束）。
   - 每个设置页只暴露 ≤ 5 个**常用控件**，其余参数全部折叠在「高级」区并由**单一通用目录渲染器**驱动；MCP `get_settings` / `update_settings` 复用同一份字段描述。
   - 移除冗余的模板变量胶囊编辑器、稍后列表手写编辑器、模块显隐开关（`visible_modules`）与小部件透明度/模糊度调节面板。
4. **默认全部折叠**：全应用统一复用 `CollapsibleSection` 组件，折叠态按分区 ID 持久化于本机，默认收起，保持视觉清爽。

---

## 2. 结构收敛对照

| 变更前 | 变更后 |
| :--- | :--- |
| 侧栏 7 个视图 + 独立习惯栏/倾倒盒/撤销抽屉 | 4 主目的地（今天 / 日历 / 专注 / AI）+ 底部（历史 / 设置） |
| 收集箱 / 最近 7 天 / 清单 / 标签独立路由 | 折叠进「今天」范围筛选（今天 · 收集箱 · 7 天 · 清单 ▾ · 标签 ▾） |
| 四象限独立侧栏入口 | 「今天」任务区内的 列表 ⇄ 四象限 视图切换 |
| 专注 / 习惯 / 心愿分散 | 统一收口为「专注」三分页：计时 · 习惯 · 奖励 |
| 已完成 / 回收站 / 撤销记录分散 | 统一收口为「历史」抽屉：已完成 · 回收站 · 撤销 · AI 活动 |
| 独立脑暴倾倒弹窗 | 合并进 AI 中枢「请求」队列（复用扩展后的 `brain_dump_queue`） |
| 4 个设置页、约 60 个手写控件 | 3 个设置页（外观 · 提醒 · 数据与同步），常用约 20 个控件 + 折叠通用目录 |
| 提醒弹窗 `400×310`、常驻细节较满 | 紧凑 `360×190` 玻璃卡片：标题/正文 + 主操作「开始专注 / 完成」+ 次操作「稍后 ▾ / 试 5 分钟 / 忽略」 |
| 多行庞杂建任务面板 | 极简单行 `TaskComposerCard`（NLP 内联芯片点改 + 折叠「＋ 细节」），全局快添窗复用同款精简组件 |

---

## 3. 统一品牌与 APK 瘦身

- 全仓 crate（`faro-core`、`faro-ffi`、`faro-cli`、`faro-app`）、库名（`faro_app_lib` / `libfaro_app_lib.so`）、Android 包名（`com.faro.app`）、JNI 导出（`Java_com_faro_app_FaroNativeBridge_native*`，保持 **22 个**）、环境变量（`FARO_*`）、数据目录/数据库（`Faro/faro.db`）、WebDAV 目录（`/Faro/sync`）、配对协议（`faro://`）、mDNS（`_faro._tcp.local.`）与 KDF 前缀（`faro-pair-v1:`）全面统一，并移除所有旧兼容别名与残留分支。
- **Android 体积优化**：将启动图与资源转码为 WebP、通过 AGP `localeFilters` 裁切冗余语言包、剔除手写设置编辑器依赖，确保最终签名 `arm64-v8a` APK 稳居 `13 MiB`（`13,631,488 B`）预算以内且保留充足余量。

---

## 4. 快速返回导航（`navigationStore`）

- 维护应用级视图/范围前进后退栈与 LIFO 浮层注册表（所有弹窗、抽屉、浮层统一接入 `useBackHandler(open, close)`）。
- 返回优先级：**关闭最顶层浮层 → 弹回历史视图/范围 → 桌面保持无操作 / Android `moveTaskToBack(true)`（不销毁进程）**。
- **输入覆盖**：
  - 桌面端：鼠标侧键（`button 3/4` 及 Win32 原生 `WM_XBUTTONUP` 钩子兜底，避免被 WebView2 吞掉；`WM_NCDESTROY` 时安全还原 `WNDPROC`）、`Alt+←/→`、标题栏前进/后退小按钮。
  - Android 端：在 `MainActivity.kt` 拦截系统预测性返回回调（`enableOnBackInvokedCallback`），调用 `window.__faroBack()`，未消费时移入后台。

---

## 5. AI 中枢（核心亮点）

应用本体依然**零内置聊天框、零应用内 AI 联网调用**；外部 Agent 通过 MCP / CLI 接入，AI 中枢负责让一切**可见、可控、安全、可撤销**：

1. **连接状态（Connection）**：宿主与 MCP 状态、最近接入的 Agent（名称来自 `initialize.clientInfo`、时间与当日调用数）、令牌权限与轮换、一键复制接入配置（Antigravity / Claude / Cursor / Codex / 原始 `faro mcp`）与「复制给 Agent 的委托提示词」。
2. **请求队列（Requests）**：支持一行输入或模板芯片（规划今天 / 规划本周 / 整理收集箱 / 修改设置 / 拆解任务 / 原样倾倒），全应用各处「问 AI」按钮自动附带上下文；状态机为 `pending → claimed → done / rejected / cancelled`（直接复用扩展字段后的 `brain_dump_queue` 表，零新增冗余表）。
3. **提案审批（Proposals）**：新增本机写策略 `ai_write_policy: "auto" | "approve"`（默认 `auto`）。切至 `approve` 后，除 `act_ai_inbox` 外的所有 MCP 写工具（含 `undo_batch`）一律拦截写入 `ai_proposals` 并返回 `{ queued: true, proposal_id }`。用户可在卡片上查看人类可读摘要并选择「采纳 / 拒绝 / 全部采纳」；采纳时加锁原子回放为普通可撤销批次，目标已失效则标记为 `stale` 并附原因，绝不半途落库。
4. **活动流（Activity）**：按来源筛选 Agent 发起的撤销批次，支持按批一键撤销；Android 端提供紧凑只读活动页（无本机 MCP 宿主）。
5. **高级（Advanced）**：语义记忆管理与保持原样的可选单点提供商设置。

### 增量数据与工具控制
- **Migration `0008_ai_hub.sql`**（严格本机隔离，不参与同步）：扩展 `brain_dump_queue`（`kind`、`context_json`、`result_summary`、`batch_id`、`claimed_at`、`done_at`），新增 `ai_proposals` 表，并在 `app_meta` 存储 `ai_write_policy` 与 `ai_last_seen`。
- **MCP 工具总数收敛为 40 个（13 只读 + 27 读写）**：将旧 `list_brain_dumps` 合并入新 **`list_ai_inbox`**（read），新增 **`act_ai_inbox`**（write：`claim | complete | propose`），净增控制在极小范围；`get_focus_brief` 同步增补 `pending_requests` / `pending_proposals`。
- **CLI 对齐**：新增 `faro ai status | policy | requests | proposals | accept | reject`。

---

## 6. 双形态主页（驾驶舱 ⇄ 自适应泡泡板）

「今天」主页由同一组组件驱动，支持顶部一键切换两种外壳（`home_layout: "cockpit" | "bubbles"`，默认 `cockpit`，顺序与偏好仅存本机）：

- **组件集合**：**日期（Date）**、**专注焦点（Focus hero）**、**今日时间线（Timeline，含当前时刻线直达日视图）**、**任务（Tasks，精简快添 + 仅今天分组默认展开）**、**习惯（Habits）**、**奖励（Rewards）**、**AI 状态（AI）**。
- **驾驶舱外壳（Cockpit）**：顶部状态条 + 左侧 Focus hero / 可滚动 Tasks 主区 + 右侧 Date / Timeline / 自适应次级泡泡栏。
- **自适应泡泡板外壳（Bubbles）**：基于 CSS Grid 与内容权重（逾期数、待审 AI 项、运行中专注等）自动分配 `S / M / L` 尺寸；支持指针拖拽重排（纯 `transform` 与 FLIP 布局过渡），并持久化顺序。
- **内容驱动自适应**：通过 `ResizeObserver` 与数据内容决定泡泡呈现（空态极简图标 / 少量数据紧凑摘要 / 可操作项展开卡片），零常驻动画循环；切换到非「今天」范围时任务区自动铺满全宽。
- **响应式断点**：`≥1100px` 双栏布局、`700–1100px` 单栏 + 横向泡泡行、`<700px`（手机）堆叠 + 可横滑泡泡条。
