import { useEffect, useState, type FormEvent } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  CheckCircle2,
  Inbox,
  Plus,
  Sparkles,
  Trash2,
  Wand2,
  X,
} from "lucide-react";
import {
  api,
  type AiDumpCandidate,
  type BrainDumpItem,
  type CreateTaskInput,
  type ResistanceLevel,
} from "../lib/api";
import { useBackHandler } from "../hooks/useBackHandler";
import { useAppStore } from "../stores/appStore";
import { SPRING_LIQUID } from "./MotionPrimitives";

export interface BrainDumpModalProps {
  open: boolean;
  onClose: () => void;
}

interface EditableCandidate extends AiDumpCandidate {
  selected: boolean;
}

const RESISTANCE_ORDER: ResistanceLevel[] = ["l1", "l2", "l3"];
const RESISTANCE_TEXT: Record<ResistanceLevel, { label: string; color: string; bg: string }> = {
  l1: { label: "L1 顺手", color: "var(--text-secondary)", bg: "var(--bg-hover)" },
  l2: { label: "L2 精英", color: "#d97706", bg: "rgba(245, 158, 11, 0.14)" },
  l3: { label: "L3 Boss", color: "#e11d48", bg: "rgba(244, 63, 94, 0.14)" },
};

function extractCandidates(raw: unknown): AiDumpCandidate[] {
  if (Array.isArray(raw)) return raw as AiDumpCandidate[];
  if (
    raw &&
    typeof raw === "object" &&
    "candidates" in raw &&
    Array.isArray((raw as { candidates: unknown }).candidates)
  ) {
    return (raw as { candidates: AiDumpCandidate[] }).candidates;
  }
  return [];
}

export function BrainDumpModal({ open, onClose }: BrainDumpModalProps) {
  const todayDate = useAppStore((s) => s.todayDate);
  const timezone = useAppStore((s) => s.timezone);
  const refreshAll = useAppStore((s) => s.refreshAll);

  const [rawInput, setRawInput] = useState("");
  const [dumps, setDumps] = useState<BrainDumpItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [organizingId, setOrganizingId] = useState<string | null>(null);
  const [activeDumpId, setActiveDumpId] = useState<string | null>(null);
  const [candidates, setCandidates] = useState<EditableCandidate[]>([]);
  const [resolving, setResolving] = useState(false);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useBackHandler(open, onClose, "brain-dump");

  async function loadPendingDumps() {
    if (typeof api.brainDumpList !== "function") return;
    setLoading(true);
    try {
      const list = await api.brainDumpList("pending");
      setDumps(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (!open) return;
    setError(null);
    setFeedback(null);
    void loadPendingDumps();
  }, [open]);

  useEffect(() => {
    if (!open) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  async function handleAddDump(e: FormEvent) {
    e.preventDefault();
    const trimmed = rawInput.trim();
    if (!trimmed || submitting) return;
    setSubmitting(true);
    setError(null);
    setFeedback(null);
    try {
      const item = await api.brainDumpAdd(trimmed, "quick_capture");
      setDumps((prev) => [item, ...prev]);
      setRawInput("");
      setFeedback("已存入倾倒盒，可随时点击「一键整理预览」");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleOrganize(dumpId: string) {
    if (organizingId) return;
    setOrganizingId(dumpId);
    setError(null);
    setFeedback(null);
    try {
      const raw = await api.aiOrganizeBrainDump(dumpId, todayDate);
      const parsed = extractCandidates(raw);
      setActiveDumpId(dumpId);
      setCandidates(parsed.map((item) => ({ ...item, selected: true })));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setOrganizingId(null);
    }
  }

  async function handleDismiss(dumpId: string) {
    setError(null);
    try {
      await api.brainDumpDismiss(dumpId);
      setDumps((prev) => prev.filter((d) => d.id !== dumpId));
      if (activeDumpId === dumpId) {
        setActiveDumpId(null);
        setCandidates([]);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleResolve() {
    if (!activeDumpId || resolving) return;
    const picked = candidates.filter((c) => c.selected && c.title.trim());
    if (picked.length === 0) {
      setError("请至少勾选 1 条有效任务候选");
      return;
    }
    setResolving(true);
    setError(null);
    setFeedback(null);
    try {
      const inputs: CreateTaskInput[] = picked.map((c) => ({
        title: c.title.trim(),
        resistance_level: c.resistance_level,
        start_date: c.start_date,
        tags: c.tags,
        micro_step_0: c.micro_step_0,
        is_all_day: true,
        timezone,
      }));
      const res = await api.brainDumpResolve(activeDumpId, inputs, todayDate);
      setDumps((prev) => prev.filter((d) => d.id !== activeDumpId));
      setActiveDumpId(null);
      setCandidates([]);
      setFeedback(
        res.already_processed
          ? "该条倾倒记录此前已处理，未重复创建任务"
          : `已成功入库 ${res.tasks.length} 条任务（可在撤销历史一键回滚）`,
      );
      void refreshAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setResolving(false);
    }
  }

  function cycleCandidateResistance(idx: number) {
    setCandidates((prev) =>
      prev.map((item, i) => {
        if (i !== idx) return item;
        const nextIdx =
          (RESISTANCE_ORDER.indexOf(item.resistance_level) + 1) %
          RESISTANCE_ORDER.length;
        return { ...item, resistance_level: RESISTANCE_ORDER[nextIdx] };
      }),
    );
  }

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="brain-dump-backdrop"
          data-testid="brain-dump-modal"
          role="dialog"
          aria-modal="true"
          aria-label="异步倾倒盒"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.16 }}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-3 backdrop-blur-[3px] sm:p-5"
          onClick={(e) => {
            if (e.target === e.currentTarget) onClose();
          }}
        >
          <motion.div
            key="brain-dump-panel"
            initial={{ opacity: 0, scale: 0.94, y: 12 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 8, transition: { duration: 0.14 } }}
            transition={SPRING_LIQUID}
            className="glass-drawer flex max-h-[86vh] w-[min(640px,95vw)] flex-col overflow-hidden"
            style={{
              borderRadius: "var(--radius-card)",
              border: "1px solid var(--glass-border-rim)",
            }}
          >
            {/* Header */}
            <header
              className="flex items-center justify-between gap-2 px-5 py-3.5"
              style={{ borderBottom: "1px solid var(--border-subtle)" }}
            >
              <div className="flex items-center gap-2">
                <span
                  className="flex h-7 w-7 items-center justify-center rounded-lg"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  <Inbox size={15} />
                </span>
                <div>
                  <h2
                    className="text-sm font-bold"
                    style={{ color: "var(--text-primary)" }}
                  >
                    倾倒盒 · Brain Dump
                  </h2>
                  <p className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    离线支持中文语义拆解，配置 AI 或连接外部 Agent 后支持智能整理
                  </p>
                </div>
              </div>
              <button
                type="button"
                aria-label="关闭倾倒盒"
                onClick={onClose}
                className="faro-transition cloudy-press-icon flex h-8 w-8 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-secondary)" }}
              >
                <X size={16} />
              </button>
            </header>

            {/* Body */}
            <div className="custom-scrollbar flex-1 space-y-4 overflow-y-auto px-5 py-4">
              {error && (
                <div
                  role="alert"
                  className="rounded-xl bg-rose-500/10 px-3 py-2 text-xs text-rose-500"
                >
                  {error}
                </div>
              )}
              {feedback && (
                <div
                  className="flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  <CheckCircle2 size={13} />
                  {feedback}
                </div>
              )}

              {/* Dump Composer */}
              <form onSubmit={(e) => void handleAddDump(e)} className="space-y-2">
                <textarea
                  aria-label="倾倒盒输入"
                  rows={3}
                  value={rawInput}
                  onChange={(e) => setRawInput(e.target.value)}
                  placeholder="直接粘贴语音转写、微信聊天安排或一团乱麻的想法，按下方按钮存入倾倒盒..."
                  className="control-surface w-full resize-y px-3 py-2 text-xs leading-relaxed"
                />
                <div className="flex justify-end">
                  <button
                    type="submit"
                    disabled={submitting || !rawInput.trim()}
                    className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-xl px-3.5 py-1.5 text-xs font-semibold text-white disabled:opacity-40"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    <Plus size={13} />
                    放入倾倒盒
                  </button>
                </div>
              </form>

              {/* Candidate Preview Panel */}
              {activeDumpId && candidates.length > 0 && (
                <div
                  data-testid="brain-dump-preview-panel"
                  className="glass-card space-y-2.5 p-3.5"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span
                      className="flex items-center gap-1.5 text-xs font-semibold"
                      style={{ color: "var(--text-primary)" }}
                    >
                      <Sparkles size={13} style={{ color: "var(--accent)" }} />
                      整理预览（共 {candidates.length} 项，可调整抗拒度后入库）
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        setActiveDumpId(null);
                        setCandidates([]);
                      }}
                      className="text-[11px]"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      取消预览
                    </button>
                  </div>

                  <div className="space-y-2">
                    {candidates.map((cand, idx) => {
                      const res = RESISTANCE_TEXT[cand.resistance_level];
                      return (
                        <div
                          key={`${idx}-${cand.title}`}
                          className="flex flex-col gap-1.5 rounded-xl p-2.5"
                          style={{
                            backgroundColor: "var(--bg-hover)",
                            border: "1px solid var(--border-subtle)",
                          }}
                        >
                          <div className="flex items-center gap-2">
                            <input
                              type="checkbox"
                              aria-label={`选择候选任务 ${cand.title}`}
                              checked={cand.selected}
                              onChange={(e) =>
                                setCandidates((prev) =>
                                  prev.map((item, i) =>
                                    i === idx
                                      ? { ...item, selected: e.target.checked }
                                      : item,
                                  ),
                                )
                              }
                            />
                            <input
                              type="text"
                              value={cand.title}
                              onChange={(e) =>
                                setCandidates((prev) =>
                                  prev.map((item, i) =>
                                    i === idx ? { ...item, title: e.target.value } : item,
                                  ),
                                )
                              }
                              className="min-w-0 flex-1 bg-transparent text-xs font-medium outline-none"
                              style={{ color: "var(--text-primary)" }}
                            />
                            <button
                              type="button"
                              onClick={() => cycleCandidateResistance(idx)}
                              title="点击切换抗拒度"
                              className="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold"
                              style={{ backgroundColor: res.bg, color: res.color }}
                            >
                              {res.label}
                            </button>
                          </div>

                          {(cand.start_date || cand.tags.length > 0 || cand.micro_step_0) && (
                            <div className="flex flex-wrap items-center gap-1.5 pl-5 text-[11px]">
                              {cand.start_date && (
                                <span
                                  className="rounded px-1.5 py-0.5"
                                  style={{
                                    backgroundColor: "var(--bg-elevated)",
                                    color: "var(--text-secondary)",
                                  }}
                                >
                                  {cand.start_date}
                                </span>
                              )}
                              {cand.tags.map((t) => (
                                <span
                                  key={t}
                                  className="rounded-full px-1.5 py-0.5"
                                  style={{
                                    backgroundColor: "var(--accent-soft)",
                                    color: "var(--accent)",
                                  }}
                                >
                                  #{t}
                                </span>
                              ))}
                              {cand.micro_step_0 && (
                                <span style={{ color: "var(--text-tertiary)" }}>
                                  第 0 步：{cand.micro_step_0}
                                </span>
                              )}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>

                  <div className="flex justify-end pt-1">
                    <button
                      type="button"
                      disabled={resolving}
                      onClick={() => void handleResolve()}
                      className="faro-transition cloudy-press inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 text-xs font-semibold text-white disabled:opacity-45"
                      style={{ backgroundColor: "#10b981" }}
                    >
                      <CheckCircle2 size={13} />
                      {resolving ? "入库中..." : "确认入库"}
                    </button>
                  </div>
                </div>
              )}

              {/* Pending Dumps Queue */}
              <div className="space-y-2">
                <div className="flex items-center justify-between">
                  <h3
                    className="text-xs font-semibold"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    待整理记录（{dumps.length}）
                  </h3>
                </div>

                {loading && dumps.length === 0 ? (
                  <p className="py-4 text-center text-xs" style={{ color: "var(--text-tertiary)" }}>
                    正在加载倾倒盒...
                  </p>
                ) : dumps.length === 0 ? (
                  <div
                    className="rounded-2xl border border-dashed py-6 text-center text-xs"
                    style={{
                      borderColor: "var(--border-subtle)",
                      color: "var(--text-tertiary)",
                    }}
                  >
                    倾倒盒空空如也，随时把脑子里的杂念倒在这里
                  </div>
                ) : (
                  dumps.map((item) => (
                    <div
                      key={item.id}
                      data-testid={`brain-dump-item-${item.id}`}
                      className="liquid-glass rounded-xl p-3"
                    >
                      <p
                        className="whitespace-pre-wrap text-xs leading-relaxed"
                        style={{ color: "var(--text-primary)" }}
                      >
                        {item.raw_text}
                      </p>
                      <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
                        <span
                          className="rounded-full px-2 py-0.5 text-[10px]"
                          style={{
                            backgroundColor: "var(--bg-hover)",
                            color: "var(--text-tertiary)",
                          }}
                        >
                          来源：{item.source}
                        </span>
                        <div className="flex items-center gap-1.5">
                          <button
                            type="button"
                            disabled={organizingId === item.id}
                            onClick={() => void handleOrganize(item.id)}
                            className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-semibold text-white disabled:opacity-45"
                            style={{ backgroundColor: "var(--accent)" }}
                          >
                            <Wand2 size={11} />
                            {organizingId === item.id ? "整理中..." : "一键整理预览"}
                          </button>
                          <button
                            type="button"
                            aria-label={`丢弃倾倒记录 ${item.id}`}
                            onClick={() => void handleDismiss(item.id)}
                            className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] hover:bg-rose-500/10 hover:text-rose-500"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            <Trash2 size={11} />
                            丢弃
                          </button>
                        </div>
                      </div>
                    </div>
                  ))
                )}
              </div>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
