# DidaLike M5–M6 终版演进规格书（已剪枝优化）

> **日期**：2026-12-30  
> **状态**：已通过设计评审（`/grill-me` 全分支对齐）  
> **前置基线**：接续 `DEVLOG.md`（M1–M4 + 12-30 UI/动效/设置重构）  
> **核心红线**：**100% 离线优先 · 零 VPN / 零海外云依赖 · 本地 SQLite WAL 单一事实源 · 极致轻量（后台静默 Rust $\le 11\text{ MB}$、Android 单 `.so` 签名 APK $\le 13\text{ MB}$）· AI Agent 一等公民**

---

## 一、原始提案剪枝与优化结论

在原始讨论稿的基础上，结合**个人单机/多端自用**的真实使用场景与长期维护成本，明确做出以下「保留强化」与「果断排除」：

| 原始提案模块 | 评审结论 | 优化后的终版决策 |
| :--- | :--- | :--- |
| **5 分钟破冰试跑 + 单步隧道（Single-Step Tunnel）** | **核心保留并强化** | 直连 M4 提醒弹窗 → Windows 番茄悬浮胶囊 / Android 原生专注页，把“待办列表”升级为“降低启动阻力的行动台”。 |
| **跨日延期 4 选 1 零愧疚诊断** | **核心保留** | `postpone_days`（跨自然日改期）与 M4 的 `snooze_count`（当日短延时升强提醒）彻底解耦；跨日推迟 $\ge 2$ 次温和弹出 4 选 1 出路（拆小 / 移等待 / 换 2 分钟机械步 / 进冷宫）。 |
| **Append-Only `reward_ledger` + 消费池 / 梦想值双轨心愿** | **核心保留** | 完美避开 M3 字段级 LWW 并发覆盖积分余额；花 T1/T2 日常小奖绝不扣减 T3 梦想值。 |
| **网游级防刷数学公式**（$t^{0.75}$、14 天 EMA 基准 $\bar{D}$、$L_3 > 60\%$ 降权、水任务 $0.6^{k-3}$ 指数衰减、$2.2\bar{D}$ 日软上限、`WIP=3` 冻结惩罚、$10\bar{D}$ 停暴击、心理预支债务） | **果断排除** | 个人离线工具引入黑盒扣分与惩罚冻结会摧毁正向反馈。全部替换为**一眼能算清的明牌整数分** + **单任务一次性破冰锁** + **温和 WIP 提示（绝不冻结扣分）** + **用户自由定价心愿**。 |
| **纯 Rust 内置 MCP 中枢（`dida mcp` stdio + 宿主 `/mcp`）+ 200 字蒸馏摘要 + 预备草稿挂载 + Brain Dump** | **核心护城河保留** | 充分利用 Windows 托盘 9 MB 常驻 Rust 宿主，让任意外部私人 Agent 毫秒级读取轻量上下文、帮用户把抗拒任务的前 30% 草稿与第 0 步提前钉在卡片上。 |
| **坚果云 WebDAV 外部 Agent 加密信箱（`/agent-drop/`）** | **果断排除** | 现实中外部 Agent 极难适配自定义 `ChaCha20` 分片与 WebDAV 协议，投入产出比接近 0。全押标准 MCP + CLI。 |
| **3 级 Token 权限矩阵 + 复杂条件 Webhook + 90 天衰减人工审批流** | **大幅简化** | Token 精简为**「只读 / 读写」两档**，所有外部写入带 `source_agent` 留痕并直接接入既有「撤销历史」一键回滚；记忆改为**客观事实自动聚合 + AI 偏好直写可见、设置页随时一键编辑/删除**；Webhook 仅留 1 个可选轻量事件回调 URL。 |
| **纯外部 BYOA 无本地触发入口** | **关键体验补强** | **纯 BYOA MCP 仍为主力（默认 0 API 0 联网）**；额外提供**可选「自带国内兼容 OpenAI Key（如 DeepSeek / 硅基流动）或本地 Ollama」单点触发**——绝不塞聊天框，只在任务卡「生成第 0 步/拆解」和 Brain Dump「一键整理」提供原地按钮，有无外部 Agent 都能丝滑运转。 |

---

## 二、M5 规格：抗拖延破冰引擎 + 明牌双轨心愿经济（100% 离线开箱即用）

### 1. `crates/dida-core` Migration `0005`

#### (1) `tasks` 表增量字段（参与字段级 LWW + E2EE 同步）
- `resistance_level` (`TEXT NOT NULL DEFAULT 'l1'`): `'l1'`（顺手）| `'l2'`（有点抗拒）| `'l3'`（极抗拒/摆烂）
- `postpone_days` (`INTEGER NOT NULL DEFAULT 0`): 仅跨自然日改期时 `+1`，与当日 `snooze_count` 完全解耦
- `ice_broken` (`INTEGER NOT NULL DEFAULT 0`) + `ice_broken_at` (`INTEGER`): 单任务一次性破冰锁，防误点重复领起步奖
- `micro_step_0` (`TEXT`): 第 0 步极小物理动作文案（如“新建空白文档并写下标题”）
- `prep_draft_md` (`TEXT`): 外部 Agent 或可选单点 AI 预填的前 30% 草稿/资料 Markdown
- `waiting_reason` (`TEXT`): 「移入等待区」时记录的阻塞条件

#### (2) `reward_ledger` 只追加不可变账本（参与 E2EE 同步）
- 字段：`id (ULID)`、`task_id (NULLABLE)`、`wish_id (NULLABLE)`、`kind`（`'ice_start' | 'task_finish' | 'crit_bonus' | 'wish_redeem' | 'manual_adjust'`）、`spend_delta (INTEGER)`、`dream_delta (INTEGER, >= 0)`、`note (TEXT)`、`created_at`、`created_hlc`。
- 实时余额通过 SQLite 聚合视图计算：`SUM(spend_delta)` 为自由消费池余额，`SUM(dream_delta)` 为当前累计梦想值；离线双端同时完工/兑现绝不互相覆盖。

#### (3) `wishes` 三档心愿池（参与 E2EE 同步）
- 字段：`id`、`tier`（`'t1' | 't2' | 't3'`：日常小奖 / 阶段犒劳 / 终极梦想）、`title`、`cost (INTEGER)`（用户自由定价、锁定不变）、`status`（`'active' | 'locked_t3' | 'redeemed' | 'archived'`）、`action_url (TEXT)`、`created_at`、`updated_at`、`deleted_at`。

### 2. 明牌清爽计分规则（`dida-core::economy`，三端 100% 一致）
- **基础分明牌直觉**：
  - `L1 顺手`：**10 分**（若绑定时长 $\ge 30$ 分钟或有专注记录：按档 `20 / 30` 分，封顶 40）
  - `L2 有点抗拒`：**25 分**（长任务最高 55）
  - `L3 极抗拒`：**50 分**（长任务最高 80）
  - 跨日延期悬赏：若 `postpone_days >= 1`，每跨 1 日固定 `+5` 分，上限 `+20` 分（透明可见，无隐藏衰减）。
- **分期发放与双轨镜像**：
  - 走完 5 分钟破冰即刻入账 **30% 起步奖**（写入 `ice_start`，置 `ice_broken = 1`），到点允许合法暂停；
  - 真正勾掉完工补齐 **70% 尾款**（未走破冰直接完工则一次性领 100%）；
  - **双轨梦想镜像**：每次正向入账 `P` 消费分，同步向当前锁定的 `T3` 大心愿注入 `round(0.30 * P)` 不可撤销梦想值；花掉消费池兑现 `T1/T2` 绝不减少 `T3` 进度；
  - **轻度惊喜暴击**：完成 `L2/L3` 或连续破冰 3 天，有 25% 概率触发 `+30%` 暴击彩蛋（配合成就星芒微粒子反馈）；
  - **温和 WIP 提示**：若当前有 $\ge 3$ 条“已破冰未完工”的任务，任务页顶部柔和提示“手头已有 3 个起头的坑，先收个尾会很爽”，**绝不冻结或扣除积分**。

### 3. 前台交互 & 澎湃 OS 4 轻量融合
- **提醒弹窗三入口**：保留「开始专注」「稍后提醒（10/20/30/60m，二次升强提醒）」，新增柔和按钮**「先试 5 分钟破冰」**，点击直接唤起 Windows 番茄悬浮胶囊（Android 直达专注页）进入 5 分钟柔光破冰倒计时，满 5 分钟触发星芒粒子 + 入账 30% 起步奖。
- **Cloudy 单步隧道**：当任务标为 `L3 极抗拒` 或点击「进入隧道」时，聚焦展示单张液态玻璃卡片（第 0 步文案 + 可折叠预备草稿 + 5 分钟破冰按钮），完成后以台历翻页动效切至下一步。
- **4 选 1 零愧疚诊断**：跨日推迟 $\ge 2$ 次的任务旁出现温和提示标签，点击弹出 4 选 1 卡片（再切小一步 / 缺条件移等待区 / 换 2 分钟机械动作 / 进冷宫归档）。
- **主工作台与三态侧边栏**：三态侧边栏新增「心愿池」入口；任务页顶部 `task-classification-bar` 右端嵌入极简液态玻璃状态胶囊（消费池余额 + 当前 T3 梦想细进度条）。
- **Android 控体积红线**：在现有 `dida-ffi` 16 个 JNI 接口上仅增 4 个轻量接口（`get_wish_summary_json`、`start_icebreaker_5m`、`diagnose_task`、`get_wip_count`），纯原生「今日待办」小组件支持一键 5 分钟破冰与顶栏 T3 百分比，零 Compose/Glance，签名 APK 稳控 **$\le 13\text{ MB}$**。

---

## 三、M6 规格：BYOA MCP 记忆中枢 + 可选自带 Key 单点触发

### 1. `crates/dida-core` Migration `0006`
- **客观事实聚合器（`dida-core::memory`，纯只读统计，不新建写表）**：直接聚合本地 `tasks`、`focus_sessions`、`reward_ledger`，实时输出：预估 vs 真实耗时倍率、高频拖延标签 Top 3、最高效破冰时段、近 7 天抗拒度分布。
- **语义偏好表 `agent_memories`（参与 E2EE 同步）**：
  - 字段：`id`、`topic`、`summary`、`source_agent`、`muted (INTEGER DEFAULT 0)`、`created_at`、`updated_at`、`deleted_at`。
  - **免审批直写 + 全透明掌控**：外部 Agent 写入后直接生效并标注来源与日期；用户在「设置 → AI 与记忆」一目了然，可一键编辑、静音或删除，无红点审批负担。
- **异步倾倒盒 `brain_dump_queue`（参与 E2EE 同步）**：
  - 字段：`id`、`raw_text`、`source`（`'quick_capture' | 'mobile' | 'mcp'`）、`status`（`'pending' | 'processed' | 'dismissed'`）、`result_task_ids_json`、`created_at`、`updated_at`。
  - 接入既有 `Ctrl+Alt+Space` 全局快添与移动端快添：粘贴长段语音转写或微信安排即可扔进倾倒盒；离线状态可直接用既有中文自然语言解析一键粗拆，连上外部 Agent 或可选 Key 后自动结构化拆解并去重入库。

### 2. BYOA MCP 网关（主力通道，纯 Rust 零 Node 依赖）
- **`dida mcp`（`stdio`）**：供本机 Antigravity / Claude / Codex / Cursor / 本地客户端零配置直连。
- **宿主 `/mcp`（Streamable HTTP）**：挂载在 `dida-app` 常驻 Rust 宿主的本地鉴权 HTTP IPC 上，并通过既有 mDNS + AEAD 局域网通道服务同一 Wi-Fi 下的澎湃 OS 4 手机助手；关闭主窗口后 WebView2 为 0 MB，MCP 依然毫秒级响应。
- **精简两档本机 Token（不写入 `sync_ops`）**：
  - `read`：仅允许读取 `get_focus_brief`、任务/日历/习惯/心愿状态；
  - `read_write`：允许挂载 `micro_step_0` / `prep_draft_md`、整理 `brain_dump_queue`、写入 `agent_memories` 与增改任务，全部记录 `source_agent` 并接入既有本地「撤销历史」支持一键回滚。
- **4 个高语义核心 Tool（同时提供同名 `dida` CLI 子命令与 `skills/dida-agent/` 文档）**：
  1. `get_focus_brief`（`dida agent brief --json`）：默认返回 **$\le 200$ 字记忆蒸馏摘要** + 今日焦点/卡壳任务 + 待处理 `brain_dump_queue`，绝不撑爆外部上下文。
  2. `attach_prep_draft`（`dida task attach-prep`）：把提前写好的前 30% 草稿与第 0 步钉到目标任务卡。
  3. `ingest_brain_dump`（`dida dump list / resolve`）：拉取待消化碎碎念并批量回写拆解后的结构化任务。
  4. `upsert_memory`（`dida memory list / add`）：写入或更新语义习惯洞察。
- **可选单点 Webhook**：设置中保留 1 个极简可选回调 URL（仅支持本地/局域网或自定义地址），在心愿兑现或任务卡壳诊断时可选发出单次轻量 JSON POST。

### 3. 可选「自带国内兼容 OpenAI Key / 本地 Ollama」单点动作（零聊天框）
- **默认完全关闭（0 联网、0 API 依赖）**；配置仅存设备本地 `app_meta`（绝不写入 `sync_ops` 与备份明文），支持填写 `base_url`（预设 DeepSeek / 硅基流动 / 本地 Ollama `http://127.0.0.1:11434/v1`）、`api_key`（本机保存）与 `model`。
- **克制且高价值的两个原地触发点**（拒绝塞入臃肿聊天侧边栏）：
  1. **任务卡 / 隧道内「帮我拆第 0 步」**：一键生成荒谬级第 0 步 + 简要启动提纲，填入 `micro_step_0` / `prep_draft_md`；
  2. **倾倒盒「一键整理入库」**：将 `brain_dump_queue` 中的长文本批量转为结构化任务/时间/标签预览，用户确认后入库。

---

## 四、验收红线（M5 & M6 沿用）
- **测试覆盖**：`dida-core` 覆盖双端离线账本合并无丢分、30%/70% 破冰锁与 T3 镜像、MCP 两档 Token 鉴权与一键撤销、`brain_dump_queue` 幂等处理。
- **体积与内存**：Windows 静默托盘维持 WebView2 **0 MB**、Rust 宿主 **$\le 11\text{ MB}$**；Android 签名 APK 稳控 **$\le 13\text{ MB}$**；零海外云请求、零重度离屏 GPU 模糊。
