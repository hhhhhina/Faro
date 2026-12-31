import { useEffect, useState, type FormEvent } from "react";
import {
  Brain,
  CheckCircle2,
  Copy,
  Cpu,
  Eye,
  EyeOff,
  KeyRound,
  Plus,
  RefreshCw,
  Shield,
  Sparkles,
  Trash2,
  Volume2,
  VolumeX,
} from "lucide-react";
import {
  api,
  type AgentMemory,
  type AiProviderPreset,
  type AiProviderPublicConfig,
  type FocusBrief,
  type McpPublicConfig,
} from "../lib/api";
import { useAppStore } from "../stores/appStore";

const AI_PRESETS: ReadonlyArray<{
  value: AiProviderPreset;
  label: string;
  baseUrl: string;
  model: string;
}> = [
  {
    value: "deepseek",
    label: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
  },
  {
    value: "siliconflow",
    label: "硅基流动",
    baseUrl: "https://api.siliconflow.cn/v1",
    model: "Qwen/Qwen2.5-7B-Instruct",
  },
  {
    value: "ollama",
    label: "本地 Ollama",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "qwen2.5:7b",
  },
  {
    value: "custom",
    label: "自定义",
    baseUrl: "",
    model: "",
  },
];

const MCP_STDIO_SNIPPET = JSON.stringify(
  {
    mcpServers: {
      faro: {
        command: "faro",
        args: ["mcp"],
      },
    },
  },
  null,
  2,
);

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function SettingsAiMemoryTab() {
  const todayDate = useAppStore((s) => s.todayDate);

  const [brief, setBrief] = useState<FocusBrief | null>(null);
  const [memories, setMemories] = useState<AgentMemory[]>([]);
  const [mcpConfig, setMcpConfig] = useState<McpPublicConfig | null>(null);
  const [aiConfig, setAiConfig] = useState<AiProviderPublicConfig | null>(null);

  const [newTopic, setNewTopic] = useState("");
  const [newSummary, setNewSummary] = useState("");
  const [editingMemoryId, setEditingMemoryId] = useState<string | null>(null);
  const [editSummaryDraft, setEditSummaryDraft] = useState("");

  const [tokensRevealed, setTokensRevealed] = useState(false);
  const [webhookDraft, setWebhookDraft] = useState("");

  const [aiEnabledDraft, setAiEnabledDraft] = useState(false);
  const [aiPresetDraft, setAiPresetDraft] = useState<AiProviderPreset>("deepseek");
  const [aiBaseUrlDraft, setAiBaseUrlDraft] = useState("https://api.deepseek.com/v1");
  const [aiModelDraft, setAiModelDraft] = useState("deepseek-chat");
  const [aiApiKeyDraft, setAiApiKeyDraft] = useState("");

  const [loading, setLoading] = useState(true);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function loadAll() {
    setLoading(true);
    setError(null);
    const [briefRes, memRes, mcpRes, aiRes] = await Promise.allSettled([
      typeof api.memoryFocusBrief === "function"
        ? api.memoryFocusBrief(todayDate)
        : Promise.resolve(null),
      typeof api.memoryList === "function"
        ? api.memoryList(true)
        : Promise.resolve([]),
      typeof api.mcpConfigGet === "function"
        ? api.mcpConfigGet(false)
        : Promise.resolve(null),
      typeof api.aiProviderGet === "function"
        ? api.aiProviderGet()
        : Promise.resolve(null),
    ]);

    if (briefRes.status === "fulfilled" && briefRes.value) {
      setBrief(briefRes.value);
    }
    if (memRes.status === "fulfilled") {
      setMemories(memRes.value);
    }
    if (mcpRes.status === "fulfilled" && mcpRes.value) {
      setMcpConfig(mcpRes.value);
      setWebhookDraft(mcpRes.value.webhook_url ?? "");
    }
    if (aiRes.status === "fulfilled" && aiRes.value) {
      setAiConfig(aiRes.value);
      setAiEnabledDraft(aiRes.value.enabled);
      setAiPresetDraft(aiRes.value.preset);
      setAiBaseUrlDraft(aiRes.value.base_url);
      setAiModelDraft(aiRes.value.model);
    }
    setLoading(false);
  }

  useEffect(() => {
    void loadAll();
  }, [todayDate]);

  async function copyText(text: string, label: string) {
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      }
      setNotice(`已复制${label}`);
    } catch {
      setNotice(`请手动复制${label}`);
    }
  }

  async function handleAddMemory(e: FormEvent) {
    e.preventDefault();
    const topic = newTopic.trim();
    const summary = newSummary.trim();
    if (!topic || !summary) return;
    setBusyKey("mem-add");
    setError(null);
    setNotice(null);
    try {
      const saved = await api.memoryUpsert(topic, summary, "user");
      setMemories((prev) => {
        const exists = prev.some((m) => m.id === saved.id);
        return exists ? prev.map((m) => (m.id === saved.id ? saved : m)) : [saved, ...prev];
      });
      setNewTopic("");
      setNewSummary("");
      setNotice("已保存偏好记忆");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleToggleMuteMemory(mem: AgentMemory) {
    setBusyKey(`mem-mute-${mem.id}`);
    setError(null);
    try {
      const updated = await api.memoryUpdate(mem.id, { muted: !mem.muted });
      setMemories((prev) => prev.map((m) => (m.id === mem.id ? updated : m)));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleSaveMemoryEdit(id: string) {
    const trimmed = editSummaryDraft.trim();
    if (!trimmed) return;
    setBusyKey(`mem-edit-${id}`);
    setError(null);
    try {
      const updated = await api.memoryUpdate(id, { summary: trimmed });
      setMemories((prev) => prev.map((m) => (m.id === id ? updated : m)));
      setEditingMemoryId(null);
      setEditSummaryDraft("");
      setNotice("已更新记忆内容");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleDeleteMemory(id: string) {
    setBusyKey(`mem-del-${id}`);
    setError(null);
    try {
      await api.memoryDelete(id);
      setMemories((prev) => prev.filter((m) => m.id !== id));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleToggleMcp() {
    if (!mcpConfig) return;
    setBusyKey("mcp-toggle");
    setError(null);
    setNotice(null);
    try {
      const saved = await api.mcpConfigSave({ enabled: !mcpConfig.enabled });
      setMcpConfig(saved);
      setNotice(saved.enabled ? "已启用 BYOA MCP 网关" : "已关闭 BYOA MCP 网关");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleRevealTokens() {
    if (tokensRevealed) {
      setTokensRevealed(false);
      return;
    }
    setBusyKey("mcp-reveal");
    setError(null);
    try {
      const revealed = await api.mcpConfigGet(true);
      setMcpConfig(revealed);
      setTokensRevealed(true);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleRotateTokens() {
    if (!mcpConfig) return;
    setBusyKey("mcp-rotate");
    setError(null);
    setNotice(null);
    try {
      const rotated = await api.mcpConfigSave({
        enabled: mcpConfig.enabled,
        rotateReadToken: true,
        rotateReadWriteToken: true,
      });
      setMcpConfig(rotated);
      setTokensRevealed(true);
      setNotice("已轮换只读与读写 Token");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleSaveWebhook() {
    if (!mcpConfig) return;
    setBusyKey("mcp-webhook");
    setError(null);
    setNotice(null);
    try {
      const saved = await api.mcpConfigSave({
        enabled: mcpConfig.enabled,
        webhookUrl: webhookDraft.trim(),
      });
      setMcpConfig(saved);
      setWebhookDraft(saved.webhook_url ?? "");
      setNotice("已保存可选 Webhook 回调地址");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  function handleSelectPreset(preset: AiProviderPreset) {
    setAiPresetDraft(preset);
    const meta = AI_PRESETS.find((p) => p.value === preset);
    if (meta && preset !== "custom") {
      setAiBaseUrlDraft(meta.baseUrl);
      setAiModelDraft(meta.model);
    }
  }

  async function handleSaveAiConfig(e: FormEvent) {
    e.preventDefault();
    setBusyKey("ai-save");
    setError(null);
    setNotice(null);
    try {
      const saved = await api.aiProviderSave({
        enabled: aiEnabledDraft,
        preset: aiPresetDraft,
        baseUrl: aiBaseUrlDraft.trim(),
        model: aiModelDraft.trim(),
        apiKey: aiApiKeyDraft.trim() ? aiApiKeyDraft.trim() : undefined,
      });
      setAiConfig(saved);
      setAiApiKeyDraft("");
      setNotice("已保存本机单点 AI 配置");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleClearAiKey() {
    setBusyKey("ai-clear-key");
    setError(null);
    try {
      const saved = await api.aiProviderSave({
        enabled: aiEnabledDraft,
        preset: aiPresetDraft,
        baseUrl: aiBaseUrlDraft.trim(),
        model: aiModelDraft.trim(),
        clearApiKey: true,
      });
      setAiConfig(saved);
      setAiApiKeyDraft("");
      setNotice("已清除本机保存的 API Key");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  const facts = brief?.facts;

  return (
    <div data-testid="settings-ai-memory-tab" className="space-y-4">
      {notice && (
        <div
          className="flex items-center gap-1.5 rounded-xl px-3 py-2 text-[12px]"
          style={{
            backgroundColor: "var(--accent-soft)",
            color: "var(--accent)",
          }}
        >
          <CheckCircle2 size={13} />
          {notice}
        </div>
      )}

      {error && (
        <div
          role="alert"
          className="rounded-xl bg-rose-500/10 px-3 py-2 text-[12px] text-rose-500"
        >
          {error}
        </div>
      )}

      {/* Card 1: Faro Memory Lighthouse */}
      <section className="glass-surface space-y-3 rounded-2xl p-4">
        <div className="flex items-center justify-between gap-2">
          <h4
            className="flex items-center gap-1.5 text-[13px] font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            <Brain size={14} style={{ color: "var(--accent)" }} />
            Faro 记忆灯塔（≤200 字蒸馏简报与本地事实）
          </h4>
          <button
            type="button"
            onClick={() => void loadAll()}
            disabled={loading}
            className="faro-transition inline-flex h-[28px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-secondary)",
            }}
          >
            <RefreshCw size={11} className={loading ? "animate-spin" : ""} />
            刷新简报
          </button>
        </div>

        <div
          data-testid="focus-brief-box"
          className="rounded-xl p-3 text-[12px] leading-relaxed"
          style={{
            backgroundColor: "var(--bg-hover)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-primary)",
          }}
        >
          {brief?.brief_text || "正在聚合本地专注、抗拒度与倾倒盒简报..."}
        </div>

        {facts && (
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <div
              className="rounded-xl p-2.5"
              style={{ backgroundColor: "var(--bg-elevated)", border: "1px solid var(--border-subtle)" }}
            >
              <p className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                近 7 天专注
              </p>
              <p className="mt-0.5 text-[13px] font-bold tabular-nums" style={{ color: "var(--text-primary)" }}>
                {facts.total_focus_minutes_7d} 分钟
              </p>
              <p className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                均次 {Math.round(facts.avg_focus_minutes_per_session)} 分
              </p>
            </div>

            <div
              className="rounded-xl p-2.5"
              style={{ backgroundColor: "var(--bg-elevated)", border: "1px solid var(--border-subtle)" }}
            >
              <p className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                近 7 天完工
              </p>
              <p className="mt-0.5 text-[13px] font-bold tabular-nums" style={{ color: "var(--text-primary)" }}>
                {facts.completed_tasks_7d} 项
              </p>
              <p className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                待整理倾倒 {brief?.pending_dumps_count ?? 0} 条
              </p>
            </div>

            <div
              className="rounded-xl p-2.5"
              style={{ backgroundColor: "var(--bg-elevated)", border: "1px solid var(--border-subtle)" }}
            >
              <p className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                黄金破冰时段
              </p>
              <p className="mt-0.5 text-[13px] font-bold tabular-nums" style={{ color: "var(--accent)" }}>
                {facts.peak_icebreaker_hour !== null
                  ? `${String(facts.peak_icebreaker_hour).padStart(2, "0")}:00`
                  : "暂无"}
              </p>
              <p className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                开荒高产窗口
              </p>
            </div>

            <div
              className="rounded-xl p-2.5"
              style={{ backgroundColor: "var(--bg-elevated)", border: "1px solid var(--border-subtle)" }}
            >
              <p className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                7 天抗拒度分布
              </p>
              <p className="mt-0.5 text-[12px] font-bold tabular-nums" style={{ color: "var(--text-primary)" }}>
                L1 {facts.resistance_distribution_7d.l1} · L2 {facts.resistance_distribution_7d.l2} · L3{" "}
                {facts.resistance_distribution_7d.l3}
              </p>
              <p className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                客观统计 · 零写表
              </p>
            </div>
          </div>
        )}

        {facts && facts.top_postponed_tags.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
            <span style={{ color: "var(--text-tertiary)" }}>高频拖延标签：</span>
            {facts.top_postponed_tags.map(([tag, count]) => (
              <span
                key={tag}
                className="rounded-full px-2 py-0.5 font-medium"
                style={{
                  backgroundColor: "rgba(245, 158, 11, 0.14)",
                  color: "#d97706",
                }}
              >
                #{tag} ({count})
              </span>
            ))}
          </div>
        )}

        {/* Agent Memories CRUD */}
        <div
          className="space-y-2.5 pt-3"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <p className="text-[11px] font-semibold" style={{ color: "var(--text-secondary)" }}>
            语义偏好记忆（agent_memories · 免审批直写 · 随时编辑/静音/删除）
          </p>

          <form onSubmit={(e) => void handleAddMemory(e)} className="flex flex-wrap gap-2">
            <input
              type="text"
              aria-label="记忆主题"
              value={newTopic}
              onChange={(e) => setNewTopic(e.target.value)}
              placeholder="主题（如：深工时段）"
              className="control-surface h-[32px] w-[140px] px-2.5 text-[12px]"
            />
            <input
              type="text"
              aria-label="记忆摘要"
              value={newSummary}
              onChange={(e) => setNewSummary(e.target.value)}
              placeholder="写入习惯或偏好（如：上午 10 点前优先攻克 L3 任务）"
              className="control-surface h-[32px] min-w-[180px] flex-1 px-2.5 text-[12px]"
            />
            <button
              type="submit"
              disabled={busyKey === "mem-add" || !newTopic.trim() || !newSummary.trim()}
              className="faro-transition inline-flex h-[32px] items-center gap-1 rounded-lg px-3 text-[12px] font-medium text-white disabled:opacity-40"
              style={{ backgroundColor: "var(--accent)" }}
            >
              <Plus size={12} />
              新增记忆
            </button>
          </form>

          {memories.length === 0 ? (
            <p className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
              暂无偏好记忆，你或外部 Agent 写入后会实时显示在此处。
            </p>
          ) : (
            <div className="space-y-1.5">
              {memories.map((mem) => (
                <div
                  key={mem.id}
                  data-testid={`memory-item-${mem.id}`}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-xl px-3 py-2 text-[12px]"
                  style={{
                    backgroundColor: "var(--bg-elevated)",
                    border: "1px solid var(--border-subtle)",
                    opacity: mem.muted ? 0.62 : 1,
                  }}
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="font-semibold" style={{ color: "var(--text-primary)" }}>
                        {mem.topic}
                      </span>
                      <span
                        className="rounded-full px-1.5 py-0.5 text-[10px]"
                        style={{
                          backgroundColor: "var(--bg-hover)",
                          color: "var(--text-tertiary)",
                        }}
                      >
                        {mem.source_agent}
                      </span>
                      {mem.muted && (
                        <span className="rounded-full bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-600">
                          已静音
                        </span>
                      )}
                    </div>

                    {editingMemoryId === mem.id ? (
                      <div className="mt-1.5 flex items-center gap-1.5">
                        <input
                          type="text"
                          value={editSummaryDraft}
                          onChange={(e) => setEditSummaryDraft(e.target.value)}
                          className="control-surface h-[28px] flex-1 px-2 text-[12px]"
                        />
                        <button
                          type="button"
                          onClick={() => void handleSaveMemoryEdit(mem.id)}
                          className="h-[28px] rounded-lg px-2.5 text-[11px] font-medium text-white"
                          style={{ backgroundColor: "var(--accent)" }}
                        >
                          保存
                        </button>
                        <button
                          type="button"
                          onClick={() => setEditingMemoryId(null)}
                          className="h-[28px] rounded-lg px-2 text-[11px]"
                          style={{ color: "var(--text-tertiary)" }}
                        >
                          取消
                        </button>
                      </div>
                    ) : (
                      <p
                        className="mt-0.5 text-[11px]"
                        style={{ color: "var(--text-secondary)" }}
                      >
                        {mem.summary}
                      </p>
                    )}
                  </div>

                  <div className="flex shrink-0 items-center gap-1">
                    <button
                      type="button"
                      onClick={() => {
                        setEditingMemoryId(mem.id);
                        setEditSummaryDraft(mem.summary);
                      }}
                      className="rounded-lg px-2 py-1 text-[11px] hover:bg-black/5 dark:hover:bg-white/10"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      编辑
                    </button>
                    <button
                      type="button"
                      aria-label={mem.muted ? `取消静音 ${mem.topic}` : `静音 ${mem.topic}`}
                      onClick={() => void handleToggleMuteMemory(mem)}
                      className="flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      {mem.muted ? <VolumeX size={13} /> : <Volume2 size={13} />}
                    </button>
                    <button
                      type="button"
                      aria-label={`删除记忆 ${mem.topic}`}
                      onClick={() => void handleDeleteMemory(mem.id)}
                      className="flex h-7 w-7 items-center justify-center rounded-lg hover:bg-rose-500/10 hover:text-rose-500"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      {/* Card 2: BYOA MCP Local/LAN Gateway */}
      <section className="glass-surface space-y-3 rounded-2xl p-4">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h4
              className="flex items-center gap-1.5 text-[13px] font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Shield size={14} style={{ color: "var(--accent)" }} />
              BYOA MCP 本地/局域网网关
            </h4>
            <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
              零 Node 依赖纯 Rust 网关 · 39 个全量控制工具（faro mcp / /mcp，覆盖全部非密钥设置与任务/日历/习惯/心愿 CRUD，所有写入可一键撤销）
            </p>
          </div>

          <button
            type="button"
            role="switch"
            aria-label="启用 BYOA MCP 网关"
            aria-checked={Boolean(mcpConfig?.enabled)}
            disabled={busyKey === "mcp-toggle" || !mcpConfig}
            onClick={() => void handleToggleMcp()}
            className="flex h-[24px] w-[42px] shrink-0 items-center rounded-full p-0.5 transition-colors disabled:opacity-40"
            style={{
              backgroundColor: mcpConfig?.enabled
                ? "var(--accent)"
                : "var(--border-strong)",
            }}
          >
            <span
              className="h-[20px] w-[20px] rounded-full bg-white shadow-sm transition-transform"
              style={{
                transform: mcpConfig?.enabled ? "translateX(18px)" : "translateX(0)",
              }}
            />
          </button>
        </div>

        {mcpConfig && (
          <div className="space-y-2.5">
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <div
                className="rounded-xl p-2.5"
                style={{
                  backgroundColor: "var(--bg-elevated)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <div className="flex items-center justify-between gap-1">
                  <span className="text-[11px] font-semibold" style={{ color: "var(--text-secondary)" }}>
                    只读 Token（read）
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      void copyText(
                        (tokensRevealed && mcpConfig.read_token) ||
                          mcpConfig.read_token_masked ||
                          "",
                        "只读 Token",
                      )
                    }
                    className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] hover:bg-black/5 dark:hover:bg-white/10"
                    style={{ color: "var(--accent)" }}
                  >
                    <Copy size={10} />
                    复制
                  </button>
                </div>
                <p
                  data-testid="mcp-read-token-value"
                  className="mt-1 truncate font-mono text-[11px]"
                  style={{ color: "var(--text-primary)" }}
                >
                  {tokensRevealed && mcpConfig.read_token
                    ? mcpConfig.read_token
                    : mcpConfig.read_token_masked || "启用后自动生成"}
                </p>
              </div>

              <div
                className="rounded-xl p-2.5"
                style={{
                  backgroundColor: "var(--bg-elevated)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <div className="flex items-center justify-between gap-1">
                  <span className="text-[11px] font-semibold" style={{ color: "var(--text-secondary)" }}>
                    读写 Token（read_write）
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      void copyText(
                        (tokensRevealed && mcpConfig.read_write_token) ||
                          mcpConfig.read_write_token_masked ||
                          "",
                        "读写 Token",
                      )
                    }
                    className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] hover:bg-black/5 dark:hover:bg-white/10"
                    style={{ color: "var(--accent)" }}
                  >
                    <Copy size={10} />
                    复制
                  </button>
                </div>
                <p
                  data-testid="mcp-rw-token-value"
                  className="mt-1 truncate font-mono text-[11px]"
                  style={{ color: "var(--text-primary)" }}
                >
                  {tokensRevealed && mcpConfig.read_write_token
                    ? mcpConfig.read_write_token
                    : mcpConfig.read_write_token_masked || "启用后自动生成"}
                </p>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => void handleRevealTokens()}
                disabled={busyKey === "mcp-reveal"}
                className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-primary)",
                }}
              >
                {tokensRevealed ? <EyeOff size={12} /> : <Eye size={12} />}
                {tokensRevealed ? "隐藏明文" : "显示明文 Token"}
              </button>

              <button
                type="button"
                onClick={() => void handleRotateTokens()}
                disabled={busyKey === "mcp-rotate"}
                className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-secondary)",
                }}
              >
                <KeyRound size={12} />
                轮换 Token
              </button>

              <button
                type="button"
                onClick={() => void copyText(MCP_STDIO_SNIPPET, "faro mcp 配置片段")}
                className="faro-transition ml-auto inline-flex h-[30px] items-center gap-1 rounded-lg px-2.5 text-[11px] font-medium"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <Copy size={11} />
                复制 faro mcp stdio 配置
              </button>
            </div>

            <pre
              className="overflow-x-auto rounded-xl p-2.5 font-mono text-[11px]"
              style={{
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-secondary)",
              }}
            >
              {MCP_STDIO_SNIPPET}
            </pre>

            <div className="flex flex-wrap items-center gap-2">
              <input
                type="url"
                aria-label="可选 Webhook URL"
                value={webhookDraft}
                onChange={(e) => setWebhookDraft(e.target.value)}
                placeholder="可选事件回调 Webhook URL（如 http://127.0.0.1:8787/hook）"
                className="control-surface h-[32px] min-w-[200px] flex-1 px-2.5 text-[12px]"
              />
              <button
                type="button"
                disabled={busyKey === "mcp-webhook"}
                onClick={() => void handleSaveWebhook()}
                className="faro-transition h-[32px] rounded-lg border px-3 text-[12px] font-medium"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-primary)",
                }}
              >
                保存 Webhook
              </button>
            </div>
          </div>
        )}
      </section>

      {/* Card 3: Optional Single-Shot AI Provider */}
      <section className="glass-surface space-y-3 rounded-2xl p-4">
        <div className="flex items-start justify-between gap-2">
          <div>
            <h4
              className="flex items-center gap-1.5 text-[13px] font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Cpu size={14} style={{ color: "var(--accent)" }} />
              可选单点 AI（DeepSeek / 硅基流动 / 本地 Ollama）
            </h4>
            <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
              100% 可选 · 默认关闭 · 零聊天框 · 仅在「AI 侦察破盾」与「倾倒盒整理」原地触发，配置仅存本机
            </p>
          </div>

          <button
            type="button"
            role="switch"
            aria-label="启用可选单点 AI"
            aria-checked={aiEnabledDraft}
            onClick={() => setAiEnabledDraft((v) => !v)}
            className="flex h-[24px] w-[42px] shrink-0 items-center rounded-full p-0.5 transition-colors"
            style={{
              backgroundColor: aiEnabledDraft
                ? "var(--accent)"
                : "var(--border-strong)",
            }}
          >
            <span
              className="h-[20px] w-[20px] rounded-full bg-white shadow-sm transition-transform"
              style={{
                transform: aiEnabledDraft ? "translateX(18px)" : "translateX(0)",
              }}
            />
          </button>
        </div>

        <form onSubmit={(e) => void handleSaveAiConfig(e)} className="space-y-3">
          <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-4">
            {AI_PRESETS.map((preset) => {
              const active = aiPresetDraft === preset.value;
              return (
                <button
                  key={preset.value}
                  type="button"
                  aria-pressed={active}
                  onClick={() => handleSelectPreset(preset.value)}
                  className="faro-transition h-[34px] rounded-xl border text-[12px] font-medium"
                  style={{
                    borderColor: active ? "var(--accent)" : "var(--border-subtle)",
                    backgroundColor: active ? "var(--accent-soft)" : "var(--bg-elevated)",
                    color: active ? "var(--accent)" : "var(--text-secondary)",
                  }}
                >
                  {preset.label}
                </button>
              );
            })}
          </div>

          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            <label className="space-y-1 text-[11px]">
              <span style={{ color: "var(--text-secondary)" }}>Base URL</span>
              <input
                type="text"
                aria-label="AI Base URL"
                value={aiBaseUrlDraft}
                onChange={(e) => setAiBaseUrlDraft(e.target.value)}
                placeholder="https://api.deepseek.com/v1"
                className="control-surface h-[34px] w-full px-2.5 text-[12px]"
              />
            </label>

            <label className="space-y-1 text-[11px]">
              <span style={{ color: "var(--text-secondary)" }}>模型名称</span>
              <input
                type="text"
                aria-label="AI 模型名称"
                value={aiModelDraft}
                onChange={(e) => setAiModelDraft(e.target.value)}
                placeholder="deepseek-chat"
                className="control-surface h-[34px] w-full px-2.5 text-[12px]"
              />
            </label>
          </div>

          <label className="block space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>
              API Key（仅保存在本机，永不写入同步日志与备份）
            </span>
            <div className="flex items-center gap-2">
              <input
                type="password"
                aria-label="AI API Key"
                value={aiApiKeyDraft}
                onChange={(e) => setAiApiKeyDraft(e.target.value)}
                placeholder={
                  aiConfig?.has_api_key
                    ? "已本机保存（留空保持不变）"
                    : "选填（本地 Ollama 可留空）"
                }
                className="control-surface h-[34px] min-w-0 flex-1 px-2.5 text-[12px]"
              />
              {aiConfig?.has_api_key && (
                <button
                  type="button"
                  disabled={busyKey === "ai-clear-key"}
                  onClick={() => void handleClearAiKey()}
                  className="faro-transition h-[34px] rounded-lg border px-2.5 text-[11px] font-medium hover:bg-rose-500/10 hover:text-rose-500"
                  style={{
                    borderColor: "var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  清除 Key
                </button>
              )}
            </div>
          </label>

          <div className="flex justify-end">
            <button
              type="submit"
              disabled={busyKey === "ai-save"}
              className="faro-transition cloudy-press inline-flex h-[34px] items-center gap-1.5 rounded-xl px-4 text-[12px] font-semibold text-white disabled:opacity-45"
              style={{ backgroundColor: "var(--accent)" }}
            >
              <Sparkles size={13} />
              保存 AI 配置
            </button>
          </div>
        </form>
      </section>
    </div>
  );
}
