import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import {
  Activity,
  AlertTriangle,
  Bot,
  Check,
  CheckCircle2,
  Copy,
  KeyRound,
  Plug,
  RefreshCw,
  RotateCcw,
  Send,
  ShieldCheck,
  Sparkles,
  Terminal,
  X,
  XCircle,
} from "lucide-react";
import {
  api,
  type AiProposal,
  type AiProposalStatus,
  type AiRequest,
  type AiRequestKind,
  type AiRequestStatus,
  type AiWritePolicy,
  type BatchUndoEntry,
  type McpPublicConfig,
} from "../lib/api";
import { isAndroidNative } from "../lib/androidBridge";
import { useAiHubStore } from "../stores/aiHubStore";
import { CollapsibleSection } from "./CollapsibleSection";
import { AGENT_PROMPT_TEXT, MCP_CLIENT_TABS as SNIPPET_TABS, type SnippetClientId } from "../lib/mcpPresets";
import { SettingsAiMemoryTab } from "./SettingsAiMemoryTab";

const REQUEST_TEMPLATES: ReadonlyArray<{
  label: string;
  kind: AiRequestKind;
  text: string;
  contextJson?: Record<string, unknown> | null;
}> = [
  {
    label: "规划今天",
    kind: "request",
    text: "帮我规划今天的工作重点和合理时间安排",
  },
  {
    label: "规划本周",
    kind: "request",
    text: "帮我梳理本周优先级并平衡每天负载",
  },
  {
    label: "整理收集箱",
    kind: "request",
    text: "帮我整理收集箱里的零散任务并建议分类和日期",
  },
  {
    label: "调整提醒设置",
    kind: "request",
    text: "帮我优化提醒方式和免打扰时段设置",
    contextJson: { settings_group: "reminders" },
  },
  {
    label: "拆解高难任务",
    kind: "request",
    text: "帮我找出一项高抗拒度任务并拆解成可立即开始的破冰微步",
  },
  {
    label: "快速倾倒",
    kind: "dump",
    text: "",
  },
];

const REQUEST_STATUS_META: Record<
  AiRequestStatus,
  { label: string; bg: string; color: string }
> = {
  pending: { label: "待处理", bg: "var(--accent-soft)", color: "var(--accent)" },
  claimed: { label: "处理中", bg: "rgba(245, 158, 11, 0.14)", color: "#d97706" },
  done: { label: "已完成", bg: "rgba(16, 185, 129, 0.14)", color: "#059669" },
  processed: { label: "已处理", bg: "rgba(16, 185, 129, 0.14)", color: "#059669" },
  rejected: { label: "已拒绝", bg: "rgba(239, 68, 68, 0.14)", color: "#ef4444" },
  cancelled: { label: "已取消", bg: "var(--bg-hover)", color: "var(--text-tertiary)" },
  dismissed: { label: "已忽略", bg: "var(--bg-hover)", color: "var(--text-tertiary)" },
};

const PROPOSAL_STATUS_META: Record<
  AiProposalStatus,
  { label: string; bg: string; color: string }
> = {
  pending: { label: "待审批", bg: "var(--accent-soft)", color: "var(--accent)" },
  applying: { label: "执行中", bg: "rgba(245, 158, 11, 0.14)", color: "#d97706" },
  accepted: { label: "已接受", bg: "rgba(16, 185, 129, 0.14)", color: "#059669" },
  rejected: { label: "已拒绝", bg: "rgba(239, 68, 68, 0.14)", color: "#ef4444" },
  stale: { label: "已过期", bg: "rgba(245, 158, 11, 0.16)", color: "#d97706" },
};

const ARG_KEY_LABELS: Record<string, string> = {
  title: "标题",
  start_date: "开始日期",
  end_date: "结束日期",
  priority: "优先级",
  resistance_level: "抗拒度",
  notes_md: "备注",
  task_id: "任务 ID",
  list_id: "清单 ID",
  parent_task_id: "父任务",
  micro_step_0: "破冰微步",
  quadrant_override: "四象限",
  section: "分组",
  theme: "主题配置",
  local_appearance: "外观配置",
  preferences: "应用偏好",
  reminder_settings: "提醒设置",
  autostart: "开机自启",
  batch_id: "撤销批次",
  status: "状态",
  tags: "标签",
};

function formatTimestamp(ms: number | null): string {
  if (!ms) return "";
  const dt = new Date(ms);
  const mm = String(dt.getMonth() + 1).padStart(2, "0");
  const dd = String(dt.getDate()).padStart(2, "0");
  const hh = String(dt.getHours()).padStart(2, "0");
  const min = String(dt.getMinutes()).padStart(2, "0");
  return `${mm}-${dd} ${hh}:${min}`;
}

function formatArgValue(value: unknown): string {
  if (value === null || value === undefined) return "无";
  if (typeof value === "boolean") return value ? "开启" : "关闭";
  if (typeof value === "string") return value.length > 48 ? `${value.slice(0, 48)}…` : value;
  if (typeof value === "number") return String(value);
  if (Array.isArray(value)) {
    const joined = value.map((v) => String(v)).join("、");
    return joined.length > 48 ? `${joined.slice(0, 48)}…` : joined;
  }
  const serialized = JSON.stringify(value);
  return serialized.length > 64 ? `${serialized.slice(0, 64)}…` : serialized;
}

function extractProposalPreview(proposal: AiProposal): Array<{ key: string; label: string; value: string }> {
  const args = proposal.args ?? {};
  const entries = Object.entries(args).filter(([key]) => key !== "source_agent");
  return entries.slice(0, 6).map(([key, value]) => ({
    key,
    label: ARG_KEY_LABELS[key] ?? key,
    value: formatArgValue(value),
  }));
}

function formatRequestContextBadge(ctx: Record<string, unknown> | null): string | null {
  if (!ctx) return null;
  if (typeof ctx.settings_group === "string") {
    if (ctx.settings_group === "appearance") return "关联外观设置";
    if (ctx.settings_group === "reminders") return "关联提醒设置";
    return `关联设置：${ctx.settings_group}`;
  }
  if (typeof ctx.task_id === "string") {
    const title = typeof ctx.title === "string" && ctx.title.trim() ? ctx.title.trim() : ctx.task_id;
    return `关联任务：${title}`;
  }
  return "附带上下文";
}

function renderActivityRow(
  entry: BatchUndoEntry,
  options?: {
    readOnly?: boolean;
    busy?: boolean;
    onUndo?: (batchId: string) => void;
  },
) {
  const isUndone = entry.undone_at !== null;
  return (
    <div
      key={entry.batch_id}
      data-testid={`ai-activity-${entry.batch_id}`}
      className="glass-card p-3"
      style={{ opacity: isUndone ? 0.65 : 1 }}
    >
      <div className="flex items-start justify-between gap-2.5">
        <div className="min-w-0 flex-1">
          <div className="mb-1 flex flex-wrap items-center gap-1.5">
            <span
              className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold"
              style={{
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent)",
              }}
            >
              {entry.source.toLowerCase().includes("cli") ? (
                <Terminal size={10} />
              ) : (
                <Bot size={10} />
              )}
              {entry.source}
            </span>
            <span className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
              {formatTimestamp(entry.created_at)}
            </span>
            {isUndone && (
              <span
                className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  color: "var(--text-tertiary)",
                }}
              >
                已撤销
              </span>
            )}
          </div>
          <p className="text-[13px] font-medium leading-snug" style={{ color: "var(--text-primary)" }}>
            {entry.summary}
          </p>
        </div>

        {!options?.readOnly && !isUndone && options?.onUndo && (
          <button
            type="button"
            disabled={options.busy}
            onClick={() => options.onUndo?.(entry.batch_id)}
            className="faro-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-white disabled:opacity-50"
            style={{ backgroundColor: "var(--accent)" }}
          >
            <RotateCcw size={11} />
            {options.busy ? "撤销中" : "撤销"}
          </button>
        )}
      </div>
    </div>
  );
}

export function AiHubView() {
  const androidMode = isAndroidNative();

  const status = useAiHubStore((s) => s.status);
  const requests = useAiHubStore((s) => s.requests);
  const proposals = useAiHubStore((s) => s.proposals);
  const activity = useAiHubStore((s) => s.activity);
  const loading = useAiHubStore((s) => s.loading);
  const error = useAiHubStore((s) => s.error);
  const mutatingId = useAiHubStore((s) => s.mutatingId);
  const loadAll = useAiHubStore((s) => s.loadAll);
  const refreshActivity = useAiHubStore((s) => s.refreshActivity);
  const setWritePolicy = useAiHubStore((s) => s.setWritePolicy);
  const createRequest = useAiHubStore((s) => s.createRequest);
  const cancelRequest = useAiHubStore((s) => s.cancelRequest);
  const acceptProposal = useAiHubStore((s) => s.acceptProposal);
  const acceptAllProposals = useAiHubStore((s) => s.acceptAllProposals);
  const rejectProposal = useAiHubStore((s) => s.rejectProposal);
  const undoActivityBatch = useAiHubStore((s) => s.undoActivityBatch);
  const clearError = useAiHubStore((s) => s.clearError);

  const [mcpConfig, setMcpConfig] = useState<McpPublicConfig | null>(null);
  const [rotatingTokens, setRotatingTokens] = useState(false);
  const [snippetClient, setSnippetClient] = useState<SnippetClientId>("universal");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [requestText, setRequestText] = useState("");
  const [requestKind, setRequestKind] = useState<AiRequestKind>("request");
  const [pendingContext, setPendingContext] = useState<Record<string, unknown> | null>(null);
  const requestInputRef = useRef<HTMLInputElement | null>(null);
  const copiedTimerRef = useRef<number | null>(null);

  useEffect(() => {
    if (androidMode) {
      void refreshActivity();
      return;
    }
    void loadAll();
    if (typeof api.mcpConfigGet === "function") {
      let active = true;
      void api
        .mcpConfigGet(false)
        .then((cfg) => {
          if (active && cfg) setMcpConfig(cfg);
        })
        .catch(() => {});
      return () => {
        active = false;
      };
    }
  }, [androidMode, loadAll, refreshActivity]);

  useEffect(() => {
    return () => {
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
    };
  }, []);

  const pendingRequestCount = useMemo(
    () => requests.filter((r) => r.status === "pending" || r.status === "claimed").length,
    [requests],
  );
  const pendingProposals = useMemo(
    () => proposals.filter((p) => p.status === "pending"),
    [proposals],
  );
  const activeSnippet = useMemo(
    () => SNIPPET_TABS.find((t) => t.id === snippetClient) ?? SNIPPET_TABS[0],
    [snippetClient],
  );
  const undoneBatchIds = useMemo(
    () => new Set(activity.filter((a) => a.undone_at !== null).map((a) => a.batch_id)),
    [activity],
  );

  async function handleCopy(text: string, key: string, label: string) {
    if (typeof navigator === "undefined" || !navigator.clipboard?.writeText) {
      setNotice("无法自动复制，请手动复制配置");
      return;
    }
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      setNotice(`已复制${label}`);
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
      copiedTimerRef.current = window.setTimeout(() => {
        setCopiedKey(null);
      }, 2200);
    } catch {
      setNotice("无法自动复制，请手动复制配置");
    }
  }

  async function handleRotateTokens() {
    if (!mcpConfig || typeof api.mcpConfigSave !== "function") return;
    setRotatingTokens(true);
    setNotice(null);
    try {
      const updated = await api.mcpConfigSave({
        enabled: mcpConfig.enabled,
        rotateReadToken: true,
        rotateReadWriteToken: true,
      });
      setMcpConfig(updated);
      setNotice("已轮换 MCP Token");
    } catch (err) {
      useAiHubStore.setState({ error: err instanceof Error ? err.message : String(err) });
    } finally {
      setRotatingTokens(false);
    }
  }

  async function handleSubmitRequest(e: FormEvent) {
    e.preventDefault();
    const trimmed = requestText.trim();
    if (!trimmed) return;
    setNotice(null);
    try {
      await createRequest(trimmed, requestKind, pendingContext);
      setRequestText("");
      setPendingContext(null);
      setNotice(requestKind === "dump" ? "已存入随手倾倒队列" : "已发送委托单");
    } catch {
      // Store error banner displays the failure.
    }
  }

  async function handleCancelRequest(id: string) {
    setNotice(null);
    try {
      await cancelRequest(id);
      setNotice("已取消委托单");
    } catch {
      // Store error banner displays the failure.
    }
  }

  function handleSelectTemplate(tpl: (typeof REQUEST_TEMPLATES)[number]) {
    setRequestKind(tpl.kind);
    if (tpl.text) {
      setRequestText(tpl.text);
    }
    setPendingContext(tpl.contextJson ?? null);
    requestInputRef.current?.focus();
  }

  async function handlePolicyChange(policy: AiWritePolicy) {
    setNotice(null);
    try {
      await setWritePolicy(policy);
      setNotice(policy === "approve" ? "已切换为需我确认模式" : "已切换为自动执行模式");
    } catch {
      // Store error banner displays the failure.
    }
  }

  async function handleAcceptProposal(id: string) {
    setNotice(null);
    try {
      const outcome = await acceptProposal(id);
      if (outcome.applied) {
        setNotice(`已接受并执行提案：${outcome.proposal.summary}`);
      } else {
        setNotice(outcome.proposal.stale_reason ?? "该提案已过期，未执行变更");
      }
    } catch {
      // Store error banner displays the failure.
    }
  }

  async function handleAcceptAll() {
    setNotice(null);
    try {
      const outcome = await acceptAllProposals();
      setNotice(
        outcome.stale > 0
          ? `已执行 ${outcome.accepted} 条提案，跳过 ${outcome.stale} 条过期提案`
          : `已接受并执行 ${outcome.accepted} 条提案`,
      );
    } catch {
      // Store error banner displays the failure.
    }
  }

  async function handleRejectProposal(id: string) {
    setNotice(null);
    try {
      await rejectProposal(id);
      setNotice("已拒绝提案");
    } catch {
      // Store error banner displays the failure.
    }
  }

  async function handleUndoBatch(batchId: string) {
    setNotice(null);
    try {
      await undoActivityBatch(batchId);
      setNotice("已撤销该批次变更");
    } catch {
      // Store error banner displays the failure.
    }
  }

  if (androidMode) {
    return (
      <section
        data-testid="ai-hub-android-readonly"
        className="custom-scrollbar flex h-full min-h-0 min-w-0 flex-1 flex-col gap-4 overflow-y-auto p-4"
      >
        <header className="glass-card flex items-start gap-3 p-4">
          <span
            className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl"
            style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent)" }}
          >
            <Activity size={18} />
          </span>
          <div className="min-w-0 flex-1">
            <h1 className="text-base font-bold tracking-tight" style={{ color: "var(--text-primary)" }}>
              AI 活动记录
            </h1>
            <p className="mt-0.5 text-xs leading-relaxed" style={{ color: "var(--text-secondary)" }}>
              AI 中枢与外部 MCP 接入运行在 Windows 桌面端（在桌面端由 AI 调整的任务、清单、习惯与偏好会随加密同步自动更新到本机；下方仅只读展示本机记录的 AI 活动）。
            </p>
          </div>
          <button
            type="button"
            aria-label="刷新活动记录"
            onClick={() => void refreshActivity()}
            className="faro-transition flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-secondary)",
            }}
          >
            <RefreshCw size={13} className={loading ? "animate-spin" : ""} />
          </button>
        </header>

        {error && (
          <div
            role="alert"
            className="rounded-xl bg-rose-500/10 px-3 py-2 text-xs text-rose-500"
          >
            {error}
          </div>
        )}

        {activity.length === 0 ? (
          <div className="glass-surface flex flex-col items-center justify-center gap-1.5 rounded-2xl p-8 text-center">
            <Bot size={20} style={{ color: "var(--text-tertiary)" }} />
            <p className="text-xs font-medium" style={{ color: "var(--text-secondary)" }}>
              暂无本机记录的 AI 活动
            </p>
          </div>
        ) : (
          <div className="space-y-2.5">
            {activity.map((entry) => renderActivityRow(entry, { readOnly: true }))}
          </div>
        )}
      </section>
    );
  }

  const toolCount = status?.tool_count ?? 40;
  const writePolicy = status?.write_policy ?? "auto";
  const lastSeen = status?.last_seen ?? null;

  return (
    <section
      data-testid="ai-hub-view"
      className="custom-scrollbar flex h-full min-h-0 min-w-0 flex-1 flex-col gap-3.5 overflow-y-auto p-4 sm:p-6"
    >
      {/* Hero Header */}
      <header className="glass-card flex flex-wrap items-center justify-between gap-3 p-4">
        <div className="flex min-w-0 items-center gap-3">
          <span
            className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent)",
            }}
          >
            <Sparkles size={18} />
          </span>
          <div className="min-w-0">
            <h1
              className="text-lg font-bold tracking-tight"
              style={{ color: "var(--text-primary)" }}
            >
              AI 工作台
            </h1>
            <p className="text-xs" style={{ color: "var(--text-secondary)" }}>
              连接你自己的外部 Agent（MCP），在同一处派发委托、审批提案与回看活动
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <span
            className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-semibold tabular-nums"
            style={{
              backgroundColor: lastSeen ? "rgba(16, 185, 129, 0.14)" : "var(--bg-hover)",
              color: lastSeen ? "#059669" : "var(--text-secondary)",
            }}
          >
            <span
              className="h-1.5 w-1.5 rounded-full"
              style={{ backgroundColor: lastSeen ? "#10b981" : "var(--text-tertiary)" }}
            />
            {lastSeen ? `${lastSeen.agent_name} 已连接` : "等待 Agent 连接"}
          </span>

          <button
            type="button"
            aria-label="刷新 AI 工作台"
            disabled={loading}
            onClick={() => void loadAll()}
            className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium disabled:opacity-50"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-secondary)",
            }}
          >
            <RefreshCw size={12} className={loading ? "animate-spin" : ""} />
            刷新
          </button>
        </div>
      </header>

      {notice && (
        <div
          role="status"
          className="flex items-center justify-between gap-2 rounded-xl px-3 py-2 text-xs"
          style={{
            backgroundColor: "var(--accent-soft)",
            color: "var(--accent)",
          }}
        >
          <span className="inline-flex items-center gap-1.5">
            <CheckCircle2 size={13} />
            {notice}
          </span>
          <button
            type="button"
            aria-label="关闭通知"
            onClick={() => setNotice(null)}
            className="rounded p-0.5 hover:bg-black/5 dark:hover:bg-white/10"
          >
            <X size={12} />
          </button>
        </div>
      )}

      {error && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 rounded-xl bg-rose-500/10 px-3 py-2 text-xs text-rose-500"
        >
          <span className="truncate">{error}</span>
          <button
            type="button"
            aria-label="关闭错误提示"
            onClick={clearError}
            className="rounded p-0.5 hover:bg-black/10"
          >
            <X size={12} />
          </button>
        </div>
      )}

      {/* Compact Primary Status Strip (always visible) */}
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
        <div className="glass-surface rounded-2xl px-3.5 py-2.5">
          <div className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}><Plug size={12} style={{ color: "var(--accent)" }} />宿主状态</div>
          <p className="mt-0.5 text-[13px] font-semibold tabular-nums" style={{ color: "var(--text-primary)" }}>{toolCount} 个工具 · {writePolicy === "approve" ? "需确认" : "自动执行"}</p>
        </div>
        <div className="glass-surface rounded-2xl px-3.5 py-2.5">
          <div className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}><Bot size={12} style={{ color: "var(--accent)" }} />最近连接</div>
          <p className="mt-0.5 truncate text-[13px] font-semibold tabular-nums" style={{ color: "var(--text-primary)" }}>{lastSeen ? `${lastSeen.agent_name} · 今日 ${lastSeen.calls_today} 次` : "等待 Agent 接入"}</p>
        </div>
        <div className="glass-surface rounded-2xl px-3.5 py-2.5">
          <div className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}><Sparkles size={12} style={{ color: "var(--accent)" }} />待处理队列</div>
          <p className="mt-0.5 text-[13px] font-semibold tabular-nums" style={{ color: "var(--text-primary)" }}>{pendingRequestCount} 委托 · {pendingProposals.length} 提案</p>
        </div>
      </div>

      {/* 1. Connection & Setup Guide (collapsed by default — progressive disclosure) */}
      <div className="glass-surface rounded-2xl p-4">
        <CollapsibleSection
          sectionId="ai-hub-connection"
          title="连接详情与接入向导"
          badge="通用 / DSH / WorkBuddy"
          defaultOpen={false}
          bodyClassName="space-y-3 pt-3"
        >
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
            <div
              className="rounded-xl p-3"
              style={{
                backgroundColor: "var(--bg-elevated)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                <Plug size={12} style={{ color: "var(--accent)" }} />
                MCP 宿主状态
              </div>
              <p className="mt-1 text-[13px] font-semibold tabular-nums" style={{ color: "var(--text-primary)" }}>
                {toolCount} 个工具 · faro mcp
              </p>
              <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-secondary)" }}>
                写入策略：{writePolicy === "approve" ? "需我确认" : "自动执行"}
              </p>
            </div>

            <div
              className="rounded-xl p-3"
              style={{
                backgroundColor: "var(--bg-elevated)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                <Bot size={12} style={{ color: "var(--accent)" }} />
                最近连接 Agent
              </div>
              {lastSeen ? (
                <>
                  <p className="mt-1 truncate text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>
                    {lastSeen.agent_name}
                  </p>
                  <p className="mt-0.5 text-[11px] tabular-nums" style={{ color: "var(--text-secondary)" }}>
                    {formatTimestamp(lastSeen.seen_at)} · 今日调用 {lastSeen.calls_today} 次
                  </p>
                </>
              ) : (
                <>
                  <p className="mt-1 text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>
                    尚未检测到 Agent 连接
                  </p>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-secondary)" }}>
                    复制下方配置片段接入即可自动点亮
                  </p>
                </>
              )}
            </div>

            <div
              className="rounded-xl p-3"
              style={{
                backgroundColor: "var(--bg-elevated)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <div className="flex items-center gap-1.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                <KeyRound size={12} style={{ color: "var(--accent)" }} />
                令牌状态
              </div>
              <p className="mt-1 text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>
                {mcpConfig?.enabled ? "HTTP / 局域网网关已启用" : "仅本机 stdio（推荐）"}
              </p>
              <div className="mt-1 flex items-center justify-between gap-2">
                <span className="truncate font-mono text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                  {mcpConfig?.read_write_token_masked || "启用后自动生成"}
                </span>
                {mcpConfig && (
                  <button
                    type="button"
                    disabled={rotatingTokens}
                    onClick={() => void handleRotateTokens()}
                    className="faro-transition shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium hover:bg-black/5 dark:hover:bg-white/10 disabled:opacity-50"
                    style={{ color: "var(--accent)" }}
                  >
                    {rotatingTokens ? "轮换中…" : "轮换 Token"}
                  </button>
                )}
              </div>
            </div>
          </div>

          <div
            className="space-y-2 rounded-xl p-3"
            style={{
              backgroundColor: "var(--bg-elevated)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div
                role="tablist"
                aria-label="MCP 客户端配置片段"
                className="flex flex-wrap gap-1 rounded-full p-0.5"
                style={{ backgroundColor: "var(--bg-hover)" }}
              >
                {SNIPPET_TABS.map((tab) => {
                  const active = tab.id === snippetClient;
                  return (
                    <button
                      key={tab.id}
                      type="button"
                      role="tab"
                      aria-selected={active}
                      onClick={() => setSnippetClient(tab.id)}
                      className="faro-transition rounded-full px-2.5 py-1 text-[11px] font-medium"
                      style={{
                        backgroundColor: active ? "var(--bg-elevated)" : "transparent",
                        color: active ? "var(--accent)" : "var(--text-secondary)",
                      }}
                    >
                      {tab.label}
                    </button>
                  );
                })}
              </div>

              <div className="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={() =>
                    void handleCopy(
                      activeSnippet.snippet,
                      `snippet-${activeSnippet.id}`,
                      `${activeSnippet.label} 配置`,
                    )
                  }
                  className="faro-transition inline-flex h-[28px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                  style={{
                    borderColor: "var(--border-subtle)",
                    backgroundColor: "var(--bg-elevated)",
                    color: "var(--text-primary)",
                  }}
                >
                  {copiedKey === `snippet-${activeSnippet.id}` ? (
                    <Check size={11} style={{ color: "var(--accent)" }} />
                  ) : (
                    <Copy size={11} />
                  )}
                  复制配置
                </button>

                <button
                  type="button"
                  onClick={() =>
                    void handleCopy(AGENT_PROMPT_TEXT, "agent-prompt", "给 Agent 的提示词")
                  }
                  className="faro-transition inline-flex h-[28px] items-center gap-1 rounded-lg px-2.5 text-[11px] font-medium"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  {copiedKey === "agent-prompt" ? <Check size={11} /> : <Sparkles size={11} />}
                  复制给 Agent 的提示词
                </button>
              </div>
            </div>

            <p className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
              {activeSnippet.hint}
            </p>
            <pre
              className="overflow-x-auto rounded-lg p-2.5 font-mono text-[11px] leading-relaxed"
              style={{
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-primary)",
              }}
            >
              {activeSnippet.snippet}
            </pre>
          </div>
        </CollapsibleSection>
      </div>

      {/* 2. Requests (defaultOpen: true) */}
      <div className="glass-surface rounded-2xl p-4">
        <CollapsibleSection
          sectionId="ai-hub-requests"
          title="委托单"
          badge={pendingRequestCount}
          defaultOpen={true}
          bodyClassName="space-y-3 pt-3"
        >
          <form onSubmit={(e) => void handleSubmitRequest(e)} className="space-y-2.5">
            <div className="flex flex-wrap items-center gap-2">
              <div
                className="inline-flex shrink-0 rounded-full p-0.5"
                style={{ backgroundColor: "var(--bg-hover)" }}
              >
                <button
                  type="button"
                  aria-pressed={requestKind === "request"}
                  onClick={() => setRequestKind("request")}
                  className="faro-transition rounded-full px-2.5 py-1 text-[11px] font-medium"
                  style={{
                    backgroundColor:
                      requestKind === "request" ? "var(--bg-elevated)" : "transparent",
                    color: requestKind === "request" ? "var(--accent)" : "var(--text-secondary)",
                  }}
                >
                  委托
                </button>
                <button
                  type="button"
                  aria-pressed={requestKind === "dump"}
                  onClick={() => setRequestKind("dump")}
                  className="faro-transition rounded-full px-2.5 py-1 text-[11px] font-medium"
                  style={{
                    backgroundColor:
                      requestKind === "dump" ? "var(--bg-elevated)" : "transparent",
                    color: requestKind === "dump" ? "var(--accent)" : "var(--text-secondary)",
                  }}
                >
                  随手倾倒
                </button>
              </div>

              <input
                ref={requestInputRef}
                type="text"
                aria-label="委托单内容"
                value={requestText}
                onChange={(e) => {
                  setRequestText(e.target.value);
                  if (!e.target.value.trim()) setPendingContext(null);
                }}
                placeholder={
                  requestKind === "dump"
                    ? "粘贴零散想法或语音转写，交给外部 Agent 拆解入库…"
                    : "描述你想交给外部 Agent 完成的安排或调整…"
                }
                className="control-surface h-[34px] min-w-[200px] flex-1 px-3 text-[12px]"
              />

              <button
                type="submit"
                disabled={mutatingId === "create-request" || !requestText.trim()}
                className="faro-transition inline-flex h-[34px] shrink-0 items-center gap-1 rounded-xl px-3.5 text-[12px] font-semibold text-white disabled:opacity-45"
                style={{ backgroundColor: "var(--accent)" }}
              >
                <Send size={12} />
                发送委托
              </button>
            </div>

            <div className="flex flex-wrap items-center gap-1.5">
              {REQUEST_TEMPLATES.map((tpl) => (
                <button
                  key={tpl.label}
                  type="button"
                  onClick={() => handleSelectTemplate(tpl)}
                  className="faro-transition rounded-full border px-2.5 py-1 text-[11px] font-medium hover:brightness-95"
                  style={{
                    borderColor: "var(--border-subtle)",
                    backgroundColor: "var(--bg-elevated)",
                    color: "var(--text-secondary)",
                  }}
                >
                  {tpl.label}
                </button>
              ))}
            </div>
          </form>

          {requests.length === 0 ? (
            <p
              className="py-4 text-center text-xs"
              style={{ color: "var(--text-tertiary)" }}
            >
              暂无委托单，输入需求或点击上方模板快速创建
            </p>
          ) : (
            <div className="space-y-2">
              {requests.map((req: AiRequest) => {
                const statusMeta = REQUEST_STATUS_META[req.status];
                const contextBadge = formatRequestContextBadge(req.context_json);
                const canCancel = req.status === "pending" || req.status === "claimed";
                const canUndo =
                  Boolean(req.batch_id) && !undoneBatchIds.has(req.batch_id as string);
                return (
                  <div
                    key={req.id}
                    data-testid={`ai-request-${req.id}`}
                    className="glass-card space-y-1.5 p-3"
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0 flex-1 space-y-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span
                            className="rounded-full px-2 py-0.5 text-[10px] font-semibold"
                            style={{ backgroundColor: statusMeta.bg, color: statusMeta.color }}
                          >
                            {statusMeta.label}
                          </span>
                          <span
                            className="rounded-full px-2 py-0.5 text-[10px]"
                            style={{
                              backgroundColor: "var(--bg-hover)",
                              color: "var(--text-secondary)",
                            }}
                          >
                            {req.kind === "dump" ? "倾倒" : "委托"}
                          </span>
                          {contextBadge && (
                            <span
                              className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                              style={{
                                backgroundColor: "var(--accent-soft)",
                                color: "var(--accent)",
                              }}
                            >
                              {contextBadge}
                            </span>
                          )}
                          <span
                            className="text-[10px]"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            {formatTimestamp(req.created_at)}
                          </span>
                        </div>
                        <p className="text-[13px] font-medium" style={{ color: "var(--text-primary)" }}>
                          {req.text}
                        </p>
                        {req.result_summary && (
                          <p className="text-[11px]" style={{ color: "var(--text-secondary)" }}>
                            结果：{req.result_summary}
                          </p>
                        )}
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5">
                        {canUndo && req.batch_id && (
                          <button
                            type="button"
                            disabled={mutatingId === req.batch_id}
                            onClick={() => void handleUndoBatch(req.batch_id as string)}
                            className="faro-transition inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] font-medium disabled:opacity-50"
                            style={{
                              borderColor: "var(--border-subtle)",
                              color: "var(--accent)",
                            }}
                          >
                            <RotateCcw size={11} />
                            撤销此批
                          </button>
                        )}
                        {canCancel && (
                          <button
                            type="button"
                            disabled={mutatingId === req.id}
                            onClick={() => void handleCancelRequest(req.id)}
                            className="faro-transition rounded-lg border px-2 py-1 text-[11px] font-medium hover:bg-rose-500/10 hover:text-rose-500 disabled:opacity-50"
                            style={{
                              borderColor: "var(--border-subtle)",
                              color: "var(--text-secondary)",
                            }}
                          >
                            取消
                          </button>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </CollapsibleSection>
      </div>

      {/* 3. Proposals Approval (defaultOpen: true) */}
      <div className="glass-surface rounded-2xl p-4">
        <CollapsibleSection
          sectionId="ai-hub-proposals"
          title="提案审批"
          badge={pendingProposals.length}
          defaultOpen={true}
          rightSlot={
            pendingProposals.length > 1 ? (
              <button
                type="button"
                disabled={mutatingId === "accept-all"}
                onClick={() => void handleAcceptAll()}
                className="faro-transition inline-flex h-[26px] items-center gap-1 rounded-lg px-2.5 text-[11px] font-semibold text-white disabled:opacity-50"
                style={{ backgroundColor: "var(--accent)" }}
              >
                <ShieldCheck size={12} />
                全部接受
              </button>
            ) : undefined
          }
          bodyClassName="space-y-2.5 pt-3"
        >
          {proposals.length === 0 ? (
            <p
              className="py-4 text-center text-xs"
              style={{ color: "var(--text-tertiary)" }}
            >
              暂无待审批提案；开启「需我确认」策略后，外部 Agent 写入将先停在此处
            </p>
          ) : (
            proposals.map((prop) => {
              const meta = PROPOSAL_STATUS_META[prop.status];
              const preview = extractProposalPreview(prop);
              const isBusy = mutatingId === prop.id || mutatingId === "accept-all";
              return (
                <div
                  key={prop.id}
                  data-testid={`proposal-card-${prop.id}`}
                  className="glass-card space-y-2 p-3"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span
                          className="rounded-full px-2 py-0.5 text-[10px] font-semibold"
                          style={{ backgroundColor: meta.bg, color: meta.color }}
                        >
                          {meta.label}
                        </span>
                        <span
                          className="rounded-md px-1.5 py-0.5 font-mono text-[10px]"
                          style={{
                            backgroundColor: "var(--bg-hover)",
                            color: "var(--text-secondary)",
                          }}
                        >
                          {prop.tool}
                        </span>
                        <span className="text-[10px]" style={{ color: "var(--text-tertiary)" }}>
                          {formatTimestamp(prop.created_at)}
                        </span>
                      </div>
                      <p className="text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>
                        {prop.summary}
                      </p>
                    </div>

                    {prop.status === "pending" && (
                      <div className="flex shrink-0 items-center gap-1.5">
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleAcceptProposal(prop.id)}
                          className="faro-transition inline-flex h-[28px] items-center gap-1 rounded-lg px-2.5 text-[11px] font-semibold text-white disabled:opacity-50"
                          style={{ backgroundColor: "var(--accent)" }}
                        >
                          <Check size={11} />
                          接受
                        </button>
                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => void handleRejectProposal(prop.id)}
                          className="faro-transition inline-flex h-[28px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium hover:bg-rose-500/10 hover:text-rose-500 disabled:opacity-50"
                          style={{
                            borderColor: "var(--border-subtle)",
                            color: "var(--text-secondary)",
                          }}
                        >
                          <XCircle size={11} />
                          拒绝
                        </button>
                      </div>
                    )}
                  </div>

                  {preview.length > 0 && (
                    <div
                      className="flex flex-wrap gap-1.5 rounded-lg p-2"
                      style={{
                        backgroundColor: "var(--bg-hover)",
                        border: "1px solid var(--border-subtle)",
                      }}
                    >
                      {preview.map((item) => (
                        <span
                          key={item.key}
                          className="inline-flex max-w-full items-center gap-1 rounded px-1.5 py-0.5 text-[11px]"
                          style={{
                            backgroundColor: "var(--bg-elevated)",
                            color: "var(--text-secondary)",
                          }}
                        >
                          <strong className="font-semibold" style={{ color: "var(--text-primary)" }}>
                            {item.label}:
                          </strong>
                          <span className="truncate">{item.value}</span>
                        </span>
                      ))}
                    </div>
                  )}

                  {prop.status === "stale" && prop.stale_reason && (
                    <div
                      role="alert"
                      className="flex items-start gap-1.5 rounded-lg px-2.5 py-1.5 text-[11px]"
                      style={{
                        backgroundColor: "rgba(245, 158, 11, 0.14)",
                        color: "#d97706",
                      }}
                    >
                      <AlertTriangle size={13} className="mt-0.5 shrink-0" />
                      <span>{prop.stale_reason}</span>
                    </div>
                  )}
                </div>
              );
            })
          )}
        </CollapsibleSection>
      </div>

      {/* 4. AI Activity Feed (defaultOpen: false) */}
      <div className="glass-surface rounded-2xl p-4">
        <CollapsibleSection
          sectionId="ai-hub-activity"
          title="AI 活动流"
          badge={activity.length}
          defaultOpen={false}
          bodyClassName="space-y-2.5 pt-3"
        >
          {activity.length === 0 ? (
            <p className="py-3 text-center text-xs" style={{ color: "var(--text-tertiary)" }}>
              暂无 AI / MCP / CLI 操作记录
            </p>
          ) : (
            activity.map((entry) =>
              renderActivityRow(entry, {
                busy: mutatingId === entry.batch_id,
                onUndo: (batchId) => void handleUndoBatch(batchId),
              }),
            )
          )}
        </CollapsibleSection>
      </div>

      {/* 5. Write Policy (defaultOpen: false) */}
      <div className="glass-surface rounded-2xl p-4">
        <CollapsibleSection
          sectionId="ai-hub-policy"
          title="写入策略"
          badge={writePolicy === "approve" ? "需我确认" : "自动执行"}
          defaultOpen={false}
          bodyClassName="pt-3"
        >
          <div
            role="radiogroup"
            aria-label="AI 写入策略"
            className="grid grid-cols-1 gap-2 sm:grid-cols-2"
          >
            {(
              [
                {
                  value: "auto" as const,
                  title: "自动执行（auto）",
                  desc: "外部 Agent 写入立即生效，仍保留整批撤销记录（默认）。",
                },
                {
                  value: "approve" as const,
                  title: "需我确认（approve）",
                  desc: "所有写操作（含撤销）先进入提案审批队列，由你逐条或一键确认后再执行。",
                },
              ] as const
            ).map((option) => {
              const checked = writePolicy === option.value;
              return (
                <button
                  key={option.value}
                  type="button"
                  role="radio"
                  aria-checked={checked}
                  disabled={mutatingId === "policy"}
                  onClick={() => void handlePolicyChange(option.value)}
                  className="faro-transition flex flex-col items-start gap-1 rounded-xl border p-3 text-left disabled:opacity-50"
                  style={{
                    borderColor: checked ? "var(--accent)" : "var(--border-subtle)",
                    backgroundColor: checked ? "var(--accent-soft)" : "var(--bg-elevated)",
                  }}
                >
                  <span
                    className="text-[12px] font-semibold"
                    style={{ color: checked ? "var(--accent)" : "var(--text-primary)" }}
                  >
                    {option.title}
                  </span>
                  <span className="text-[11px] leading-relaxed" style={{ color: "var(--text-secondary)" }}>
                    {option.desc}
                  </span>
                </button>
              );
            })}
          </div>
        </CollapsibleSection>
      </div>

      {/* 6. Advanced: Memories & Optional Single-Shot Model (defaultOpen: false) */}
      <div className="glass-surface rounded-2xl p-4">
        <CollapsibleSection
          sectionId="ai-hub-advanced"
          title="高级（记忆与可选模型）"
          defaultOpen={false}
          bodyClassName="pt-3"
        >
          <SettingsAiMemoryTab />
        </CollapsibleSection>
      </div>
    </section>
  );
}
