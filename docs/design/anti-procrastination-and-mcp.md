# Faro · 澄屿 抗拖延破冰、双轨心愿经济与 MCP 记忆灯塔

> **状态**：已落地并演进至 `0.8.0`  
> **核心模块**：`faro-core::economy`、`faro-core::memory`、`faro-core::mcp`、`faro-cli`

---

## 1. 设计理念与取舍

在个人自用、离线优先的前提下，抗拖延机制拒绝晦涩惩罚公式与焦虑评分，转而采用**降低启动阻力 + 正反馈清晰 + 轻护栏不劝退**的设计：
- 保留**5 分钟破冰试跑**、**单步隧道**与**跨日延期 4 选 1 零愧疚诊断**；
- 保留 **Append-Only 只追加心愿账本**与**消费池 / 梦想值双轨心愿**，彻底规避并发 LWW 覆盖余额；
- 采用**克制刷子感（Looter-Lite）**：移除复杂黑盒反作弊与负分债务，仅保留「WIP 开坑软过载暂存」与「极短小任务 50% 软保底递减」；
- 记忆与 AI 通道坚持 **BYOA（自带外部 Agent）标准 MCP + CLI**，弃用难适配的自定义加密网盘信箱与臃肿的多级审批矩阵。

---

## 2. 抗拖延破冰引擎与双轨心愿经济

### 2.1 任务抗拖延字段
`tasks` 表（参与字段级 LWW 与 E2EE 同步）包含：
- `resistance_level`：`l1`（顺手小怪）/ `l2`（精英阻力）/ `l3`（Boss 拖延）
- `postpone_days`：仅跨自然日改期时累加，与当日短延时 `snooze_count` 彻底解耦
- `ice_broken` / `ice_broken_at`：单任务一次性破冰锁，防止重复领取起步奖
- `micro_step_0`：破盾第 0 步微动作文案
- `prep_draft_md`：外部 Agent 提前写入的前 30% 启动草稿或参考资料（Markdown）
- `waiting_reason`：移入等待区时的阻塞说明

跨日推迟 ≥ 2 天时，温和浮现 **4 选 1 零愧疚诊断**（拆成小步 / 移入等待区 / 换 2 分钟机械步 / 送入冷宫），撤退仅清空悬赏加成，**绝不扣除已有积分**。

### 2.2 只追加账本（`reward_ledger`）与三档心愿（`wishes`）
- `reward_ledger` 记录 `ice_start`、`loot_release`、`task_finish`、`crit_bonus`、`wish_redeem`、`manual_adjust` 流水，含 `rarity`（`common` / `rare` / `epic`）、`spend_delta`、`dream_delta` 与 `pending_hold`。
- 实时余额通过聚合视图计算：自由消费池（`SUM(spend_delta)`）、不可撤销梦想值（`SUM(dream_delta)`）、WIP 暂存战利品袋（`SUM(pending_hold)`）。
- `wishes` 分为 `t1`（日常小奖）、`t2`（阶段犒劳）与 `t3`（终极梦想，`locked_t3` 锁定）。每次正向入账 `P` 消费分同步镜像 `round(0.30 * P)` 至 `T3` 梦想轨，兑现日常小奖绝不拖慢终极梦想进度。

### 2.3 计分规则与轻护栏
- **基础掉落**：`L1` 10 分 / `L2` 25 分 / `L3` 50 分（绑定较长专注时长自动上浮）。
- **跨日悬赏 & 连击光环**：每跨日延期 1 天追加 `+15%` 赏金（上限 `+45%`）；同日连续收尾第 2 条 `+10%`、第 3 条起封顶 `+20%`。
- **分期破盾与三档稀有度**：走完破冰先发 30% 起步奖，完工补齐 70% 尾款（直接完工一次拿满）；支持普通（70%）/ 精良暴击 `+30%`（22%）/ 史诗大爆 `+80%` 且双倍梦想镜像（8%）。
- **WIP 软过载**：已破冰未完工任务 > 3 条时，新破冰起步奖半额暂存至待解锁战利品袋；收尾任意旧坑后立即全额释放。
- **低级小任务软递减**：同日完成第 6 条起极短 `L1` 按 `100% → 70% → 50%` 递减，始终保留 50% 保底。
- **一次性轻量动效**：破盾裂纹、三档微粒子与浮动得分跳字均采用纯 SVG/CSS Motion（播完即卸载），零常驻 GPU/Canvas 开销。

---

## 3. 纯 Rust MCP 网关与记忆灯塔

### 3.1 记忆体系与异步请求/倾倒盒
- **客观事实聚合器（`faro-core::memory`）**：只读聚合本地 `tasks`、`focus_sessions` 与 `reward_ledger`，输出预估与实际耗时倍率、高频拖延标签与高效破冰时段。
- **语义记忆表（`agent_memories`，参与 E2EE 同步）**：保存外部 Agent 写入的偏好洞察（`topic`、`summary`、`source_agent`、`muted`），用户在「AI → 高级」中可随时编辑、静音或删除。
- **异步请求与倾倒盒（`brain_dump_queue`）**：最初承载长文本脑暴碎碎念，在 `0.8.0` 中扩展为 AI 中枢统一的请求队列（见 [consolidation-ai-hub-and-home.md](consolidation-ai-hub-and-home.md)）。

### 3.2 双通道纯 Rust MCP（`serverInfo.name = "faro-mcp"`）
- **`faro mcp`（stdio）**：逐行探测运行中桌面宿主的 `ipc.json` + `GET /health`，宿主在线时自动转发至 `POST http://127.0.0.1:<port>/mcp` 实现 UI、原生材质与提醒调度秒级热刷新；宿主关闭时无缝降级直连 SQLite WAL。
- **桌面宿主 Streamable HTTP（`POST /mcp`）**：随常驻 `FaroApp.exe` 监听（关闭主窗至托盘、WebView2 为 0 进程时仍毫秒级响应）。
- **两档本机 Bearer Token**：`read` 仅可调用只读工具，`read_write` 可调用读写工具（越权返回 JSON-RPC `-32003`）；所有明文密钥（API Key、恢复码、WebDAV 密码、MCP Token）永不经 MCP 读写。
- **核心上下文工具 `get_focus_brief`**：默认返回 ≤ 200 字蒸馏摘要 + 今日卡壳任务 + 待处理 AI 请求/提案数，避免撑爆外部 Agent 上下文。
- **单点可扩展 AI 提供商（保留但默认关闭）**：本地 `app_meta` 保留了兼容 DeepSeek / 硅基流动 / 本地 Ollama 的可选单点配置，默认完全关闭且不在主界面展示聊天框；在 `0.8.0` 中进一步收敛至 AI 中枢「高级」折叠区，不新增任何应用内 AI 联网能力。
