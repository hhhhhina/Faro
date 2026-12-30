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
| **网游级硬核反作弊惩罚公式**（$t^{0.75}$、14 天 EMA 基准 $\bar{D}$、$L_3 > 60\%$ 暗中降权、$2.2\bar{D}$ 日软上限、`WIP=3` 硬冻结、$10\bar{D}$ 停暴击、心理预支债务） | **重构为「克制刷子游戏（Looter-Lite）」** | 砍掉黑盒防刷审计、EMA 与债务；保留“有约束感但绝不劝退”的软护栏：**WIP > 3 起步奖半额暂存战利品袋（收尾 1 旧坑即全额释放）** + **极短小怪第 6 条起 50% 软保底递减（永不归零）** + **三档稀有度掉落/连击光环/破盾与跳字游戏动效**。 |
| **纯 Rust 内置 MCP 中枢（`dida mcp` stdio + 宿主 `/mcp`）+ 200 字蒸馏摘要 + 预备草稿挂载 + Brain Dump** | **核心护城河保留** | 充分利用 Windows 托盘 9 MB 常驻 Rust 宿主，让任意外部私人 Agent 毫秒级读取轻量上下文、帮用户把抗拒任务的前 30% 草稿与第 0 步提前钉在卡片上。 |
| **坚果云 WebDAV 外部 Agent 加密信箱（`/agent-drop/`）** | **果断排除** | 现实中外部 Agent 极难适配自定义 `ChaCha20` 分片与 WebDAV 协议，投入产出比接近 0。全押标准 MCP + CLI。 |
| **3 级 Token 权限矩阵 + 复杂条件 Webhook + 90 天衰减人工审批流** | **大幅简化** | Token 精简为**「只读 / 读写」两档**，所有外部写入带 `source_agent` 留痕并直接接入既有「撤销历史」一键回滚；记忆改为**客观事实自动聚合 + AI 偏好直写可见、设置页随时一键编辑/删除**；Webhook 仅留 1 个可选轻量事件回调 URL。 |
| **纯外部 BYOA 无本地触发入口** | **关键体验补强** | **纯 BYOA MCP 仍为主力（默认 0 API 0 联网）**；额外提供**可选「自带国内兼容 OpenAI Key（如 DeepSeek / 硅基流动）或本地 Ollama」单点触发**——绝不塞聊天框，只在任务卡「生成第 0 步/拆解」和 Brain Dump「一键整理」提供原地按钮，有无外部 Agent 都能丝滑运转。 |

---

## 二、M5 规格：抗拖延破冰引擎 + 克制刷子感（Looter-Lite）双轨心愿经济

### 1. `crates/dida-core` Migration `0005`

#### (1) `tasks` 表增量字段（参与字段级 LWW + E2EE 同步）
- `resistance_level` (`TEXT NOT NULL DEFAULT 'l1'`): `'l1'`（顺手小怪）| `'l2'`（精英阻力）| `'l3'`（Boss 拖延）
- `postpone_days` (`INTEGER NOT NULL DEFAULT 0`): 仅跨自然日改期时 `+1`，与当日 `snooze_count` 完全解耦
- `ice_broken` (`INTEGER NOT NULL DEFAULT 0`) + `ice_broken_at` (`INTEGER`): 单任务一次性破冰锁，防误点重复领起步奖
- `micro_step_0` (`TEXT`): 第 0 步破盾微动作文案（如“新建空白文档并写下标题”）
- `prep_draft_md` (`TEXT`): 外部 Agent 或可选单点 AI 预填的前 30% 草稿/资料 Markdown（相当于帮 Boss 提前削血 30%）
- `waiting_reason` (`TEXT`): 「移入等待区」时记录的阻塞条件

#### (2) `reward_ledger` 只追加不可变账本（参与 E2EE 同步）
- 字段：`id (ULID)`、`task_id (NULLABLE)`、`wish_id (NULLABLE)`、`kind`（`'ice_start' | 'loot_release' | 'task_finish' | 'crit_bonus' | 'wish_redeem' | 'manual_adjust'`）、`rarity`（`'common' | 'rare' | 'epic'`）、`spend_delta (INTEGER)`、`dream_delta (INTEGER, >= 0)`、`pending_hold (INTEGER, DEFAULT 0)`、`note (TEXT)`、`created_at`、`created_hlc`。
- 实时余额通过 SQLite 聚合视图计算：`SUM(spend_delta)` 为自由消费池余额，`SUM(dream_delta)` 为当前累计梦想值，`SUM(pending_hold)` 为 WIP 过载暂存战利品袋余额；离线双端同时完工/兑现绝不互相覆盖。

#### (3) `wishes` 三档心愿池（参与 E2EE 同步）
- 字段：`id`、`tier`（`'t1' | 't2' | 't3'`：日常小奖 / 阶段犒劳 / 终极梦想）、`title`、`cost (INTEGER)`（用户自由定价、锁定不变）、`status`（`'active' | 'locked_t3' | 'redeemed' | 'archived'`）、`action_url (TEXT)`、`created_at`、`updated_at`、`deleted_at`。

### 2. 克制刷子感计分与轻惩罚护栏（`dida-core::economy`，三端 100% 一致）

#### (1) 明牌收益与刷子正反馈
- **三档基础掉落**：
  - `L1 顺手小怪`：**10 分**（绑定专注时长 $\ge 25$ 分钟提升至 20–30 分）
  - `L2 精英阻力`：**25 分**（长任务最高 55 分）
  - `L3 Boss 拖延`：**50 分**（长任务最高 80 分）
- **跨日悬赏赏金（把愧疚转为掉落加成）**：每跨日拖延 1 天，该任务挂上 `+15%` 悬赏赏金（上限 `+45%`），绝不倒扣用户余额。
- **顺手连击（Combo 光环）**：同一天内连续收尾第 2 条起获得 `+10%`，第 3 条起封顶 `+20%` 连击加成，制造“顺手再清一条”的爽感；次日自然重置无惩罚。
- **分期破盾 + 三档稀有度掉落**：
  - 走完 5 分钟破冰即刻破盾入账 **30% 起步奖**（置 `ice_broken = 1`），到点可合法暂歇；
  - 完工补齐 **70% 尾款**（未走破冰直接完工一次拿满 100%）；
  - **三档暴击掉落**：普通（70%）/ **精良暴击 +30%**（22%，`L2/L3` 或连击态可触发）/ **史诗大爆 +80%**（8%，仅 `L2/L3` 或连破 3 天触发，且史诗大爆同步给**双倍梦想镜像**）；
  - **双轨梦想镜像**：每次正向入账 `P` 消费分，同步向当前锁定的 `T3` 大心愿注入 `round(0.30 * P)` 不可撤销梦想值；花消费池兑现 `T1/T2` 绝不拖慢 `T3` 进度。

#### (2) 有约束但不劝退的轻惩罚护栏
- **WIP 软过载（开坑 > 3 暂存战利品袋，绝不死锁冻结）**：同时处于“已破冰未完工”的任务 $> 3$ 条时，状态栏出现柔和的「精力分散」Debuff 提示；新开第 4 个坑的 30% 起步奖改为**先发 15%，其余 15% 暂存进「待解锁战利品袋」**——只要顺手收尾任意 1 个旧坑（或经诊断移入冷宫），Debuff 立刻解除并把袋中暂存积分**一次性全额放出**，绝不吞分、不扣余额。
- **低级小怪软递减（50% 软保底，永不归零）**：当日完成第 **6** 条起极短 `L1` 小任务按 `100% → 70% → 50%` 柔和递减（始终保底 50%），温和引导去打 `L2/L3` 精英/Boss 刷新高爆率。
- **战术撤退零扣分**：在跨日 4 选 1 诊断里把任务移入等待区或冷宫，仅清空该任务的悬赏赏金，**绝不扣除已有积分或断连惩罚**。

### 3. 游戏化轻量动效（零常驻 GPU/Canvas） & 澎湃 OS 4 融合
- **一次性分级战利品动效**（全 SVG/CSS Motion，播完 ~500ms 即卸载，平时 0 GPU 0 CPU，支持设置内一键静音/关闭音效）：
  - **Boss 破盾动画**：5 分钟破冰满格时，任务卡「抗拒护盾」裂开 + 弹出浮动飘字 `+15 起步奖`；
  - **三档稀有度粒子 + 浮动得分跳字**：普通星芒（`+25`）/ 精良金色双环冲击波（`暴击 +33!`）/ 史诗棱镜彩光粒子（`史诗大爆 +90!`）+ 清脆战利品音效；
  - **心愿充能流光**：每次得分时顶栏液态玻璃心愿胶囊内扫过一道强调色充能光束，满 100% 触发兑现庆典微粒子。
- **提醒弹窗三入口 & Cloudy 单步隧道**：提醒弹窗保留「开始专注」「稍后提醒（二次升强）」，新增「先试 5 分钟破冰」直连 Windows 番茄悬浮胶囊 / Android 专注页；`L3 Boss` 任务一键进入单步隧道液态卡（破盾第 0 步 + AI 预备草稿 + 5 分钟按钮），完成后台历翻页切下一步。
- **Android 控体积红线**：在现有 `dida-ffi` 16 个 JNI 接口上仅增 4 个轻量接口（`get_wish_summary_json`、`start_icebreaker_5m`、`diagnose_task`、`get_wip_status`），纯原生「今日待办」小组件支持一键 5 分钟破冰与顶栏 T3 百分比，零 Compose/Glance，签名 APK 稳控 **$\le 13\text{ MB}$**。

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
- **克制且高价值的「AI 副本参谋」原地触发点**（拒绝塞入臃肿聊天侧边栏）：
  1. **任务卡 / 隧道内「侦察破盾（拆第 0 步 + 预备草稿）」**：针对 `L2/L3` 精英与 Boss 任务，一键生成破盾第 0 步与前 30% 启动提纲（帮 Boss 提前削血），填入 `micro_step_0` / `prep_draft_md`；
  2. **倾倒盒「一键整理入库」**：将 `brain_dump_queue` 中的长文本批量转为结构化任务、推荐抗拒度档位（`L1/L2/L3`）、时间与标签预览，确认后入库；
  3. **结合本地真实数据的轻量战报**：在 `get_focus_brief` 中自动标出用户最高效的“开荒黄金时段”与高频拖延 Boss 类型，并在心愿满格或史诗掉落时可选生成简短庆祝语。

---

## 四、验收红线（M5 & M6 沿用）
- **测试覆盖**：`dida-core` 覆盖双端离线账本合并无丢分、30%/70% 破冰锁与 T3 镜像、MCP 两档 Token 鉴权与一键撤销、`brain_dump_queue` 幂等处理。
- **体积与内存**：Windows 静默托盘维持 WebView2 **0 MB**、Rust 宿主 **$\le 11\text{ MB}$**；Android 签名 APK 稳控 **$\le 13\text{ MB}$**；零海外云请求、零重度离屏 GPU 模糊。
