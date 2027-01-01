import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  FileText,
  Flame,
  Pause,
  Play,
  RotateCcw,
  Save,
  ShieldCheck,
  Sparkles,
  Timer,
  X,
} from "lucide-react";
import { api, type ResistanceLevel, type Task } from "../lib/api";
import { useBackHandler } from "../hooks/useBackHandler";
import { useAppStore } from "../stores/appStore";
import { useEconomyStore } from "../stores/economyStore";
import { useFocusStore } from "../stores/focusStore";
import {
  DeskCalendarFlip,
  SPRING_LIQUID,
  ShieldCrackEffect,
  SmoothCollapse,
} from "./MotionPrimitives";

const ICEBREAKER_SECONDS = 5 * 60;

const RESISTANCE_LABELS: Record<
  ResistanceLevel,
  { label: string; color: string; bg: string }
> = {
  l1: { label: "L1 顺手", color: "var(--text-secondary)", bg: "var(--bg-hover)" },
  l2: { label: "L2 精英", color: "#d97706", bg: "rgba(245, 158, 11, 0.14)" },
  l3: { label: "L3 Boss", color: "#e11d48", bg: "rgba(244, 63, 94, 0.14)" },
};

function formatCountdown(sec: number): string {
  const safe = Math.max(0, Math.floor(sec));
  const m = String(Math.floor(safe / 60)).padStart(2, "0");
  const s = String(safe % 60).padStart(2, "0");
  return `${m}:${s}`;
}

export interface SingleStepTunnelModalProps {
  task: Task | null;
  onClose: () => void;
}

export function SingleStepTunnelModal({ task, onClose }: SingleStepTunnelModalProps) {
  const todayDate = useAppStore((s) => s.todayDate);
  const syncTaskInStore = useAppStore((s) => s.syncTaskInStore);
  const refreshAll = useAppStore((s) => s.refreshAll);
  const claimIcebreaker = useEconomyStore((s) => s.claimIcebreaker);

  const [stepDraft, setStepDraft] = useState("");
  const [prepDraft, setPrepDraft] = useState("");
  const [resistance, setResistance] = useState<ResistanceLevel>("l2");
  const [isIceBroken, setIsIceBroken] = useState(false);
  const [crackSeq, setCrackSeq] = useState(0);
  const [draftOpen, setDraftOpen] = useState(true);
  const [flipKey, setFlipKey] = useState(0);
  const [remainingSec, setRemainingSec] = useState(ICEBREAKER_SECONDS);
  const [running, setRunning] = useState(false);
  const [scouting, setScouting] = useState(false);
  const [savingPrep, setSavingPrep] = useState(false);
  const [claiming, setClaiming] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useBackHandler(task !== null, onClose, "single-step-tunnel");

  useEffect(() => {
    if (!task) return;
    setStepDraft(task.micro_step_0 ?? "");
    setPrepDraft(task.prep_draft_md ?? "");
    setResistance(task.resistance_level ?? "l2");
    setIsIceBroken(Boolean(task.ice_broken));
    setDraftOpen(Boolean(task.prep_draft_md));
    setRemainingSec(ICEBREAKER_SECONDS);
    setRunning(false);
    setStatusMessage(null);
    setError(null);
    setFlipKey((k) => k + 1);
  }, [task?.id]);

  useEffect(() => {
    if (!task) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        onClose();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [task, onClose]);

  useEffect(() => {
    if (!running || !task) return;
    const id = window.setInterval(() => {
      setRemainingSec((prev) => {
        if (prev <= 1) {
          setRunning(false);
          return 0;
        }
        return prev - 1;
      });
    }, 1000);
    return () => window.clearInterval(id);
  }, [running, task]);

  useEffect(() => {
    if (task && remainingSec === 0 && !isIceBroken && !claiming) {
      void handleClaimIcebreaker();
    }
  }, [remainingSec, task, isIceBroken, claiming]);

  async function handleSavePrep() {
    if (!task || savingPrep) return;
    setSavingPrep(true);
    setError(null);
    setStatusMessage(null);
    try {
      const updated = await api.taskAttachPrep(
        task.id,
        stepDraft.trim(),
        prepDraft.trim(),
        resistance,
      );
      syncTaskInStore(updated);
      setStatusMessage("第 0 步与预备草稿已保存");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingPrep(false);
    }
  }

  async function handleAiScout() {
    if (!task || scouting) return;
    setScouting(true);
    setError(null);
    setStatusMessage(null);
    try {
      const scout = await api.aiScoutTask(task.id, true);
      setStepDraft(scout.micro_step_0);
      setPrepDraft(scout.prep_draft_md);
      setResistance(scout.suggested_resistance);
      setDraftOpen(true);
      setFlipKey((k) => k + 1);
      syncTaskInStore({
        ...task,
        micro_step_0: scout.micro_step_0,
        prep_draft_md: scout.prep_draft_md,
        resistance_level: scout.suggested_resistance,
      });
      setStatusMessage(
        scout.used_ai
          ? "AI 参谋已生成破盾微动作与前 30% 草稿"
          : "离线启发式已生成破盾微动作与启动提纲",
      );
      void refreshAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setScouting(false);
    }
  }

  async function handleClaimIcebreaker() {
    if (!task || claiming || isIceBroken) return;
    setClaiming(true);
    setRunning(false);
    setError(null);
    setStatusMessage(null);
    try {
      const drop = await claimIcebreaker(task.id, todayDate, task.title);
      setIsIceBroken(true);
      setCrackSeq((k) => k + 1);
      syncTaskInStore({
        ...task,
        ice_broken: true,
        ice_broken_at: Date.now(),
      });
      if (drop) {
        setStatusMessage(
          drop.held_in_bag > 0
            ? `护盾已破！入账 +${drop.spend_awarded} 分（+${drop.held_in_bag} 暂存战利品袋）`
            : `护盾已破！已领取 30% 起步奖 +${drop.spend_awarded} 分`,
        );
      } else {
        setStatusMessage("护盾已破！可继续推进或合法暂歇");
      }
      void refreshAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setClaiming(false);
    }
  }

  async function handleLaunchPomodoro5m() {
    if (!task) return;
    const focus = useFocusStore.getState();
    focus.setSelectedTaskId(task.id, task.title);
    focus.setTargetMinutes(5);
    await focus.startFocus(`破冰：${task.title}`);
    setRunning(true);
    setStatusMessage("已同步启动 5 分钟番茄专注胶囊");
  }

  const resMeta = RESISTANCE_LABELS[resistance];
  const postponeDays = task?.postpone_days ?? 0;
  const bountyPct = Math.min(45, postponeDays * 15);
  const progressPct = Math.round(
    ((ICEBREAKER_SECONDS - remainingSec) / ICEBREAKER_SECONDS) * 100,
  );

  return (
    <AnimatePresence>
      {task && (
        <motion.div
          key="tunnel-backdrop"
          data-testid="single-step-tunnel-modal"
          role="dialog"
          aria-modal="true"
          aria-label="单步破冰隧道"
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
            key="tunnel-card"
            initial={{ opacity: 0, scale: 0.94, y: 12 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 8, transition: { duration: 0.14 } }}
            transition={SPRING_LIQUID}
            className="glass-drawer flex max-h-[88vh] w-[min(560px,95vw)] flex-col overflow-hidden"
            style={{
              borderRadius: "var(--radius-card)",
              border: "1px solid var(--glass-border-rim)",
            }}
          >
            {/* Header */}
            <header
              className="flex items-start justify-between gap-3 px-5 py-4"
              style={{ borderBottom: "1px solid var(--border-subtle)" }}
            >
              <div className="flex min-w-0 items-center gap-3">
                <ShieldCrackEffect cracked={isIceBroken} triggerKey={crackSeq} size={32} />
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span
                      className="rounded-full px-2 py-0.5 text-[11px] font-semibold"
                      style={{ backgroundColor: resMeta.bg, color: resMeta.color }}
                    >
                      {resMeta.label}
                    </span>
                    {isIceBroken && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded-full px-2 py-0.5 text-[11px] font-semibold"
                        style={{
                          backgroundColor: "rgba(16, 185, 129, 0.15)",
                          color: "#059669",
                        }}
                      >
                        <ShieldCheck size={11} />
                        护盾已破
                      </span>
                    )}
                    {bountyPct > 0 && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded-full px-2 py-0.5 text-[11px] font-semibold"
                        style={{
                          backgroundColor: "rgba(245, 158, 11, 0.15)",
                          color: "#d97706",
                        }}
                      >
                        <Flame size={11} />
                        悬赏 +{bountyPct}%
                      </span>
                    )}
                  </div>
                  <h2
                    className="mt-1 truncate text-base font-bold"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {task.title}
                  </h2>
                </div>
              </div>

              <button
                type="button"
                aria-label="关闭破冰隧道"
                onClick={onClose}
                className="faro-transition cloudy-press-icon flex h-8 w-8 shrink-0 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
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
              {statusMessage && (
                <div
                  className="flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  <CheckCircle2 size={13} />
                  {statusMessage}
                </div>
              )}

              {/* DeskCalendarFlip single-step card */}
              <DeskCalendarFlip flipKey={flipKey} direction={1}>
                <div className="glass-card space-y-3 p-4">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span
                      className="text-xs font-semibold"
                      style={{ color: "var(--text-primary)" }}
                    >
                      第 0 步破盾微动作（只做 5 分钟，不求完美）
                    </span>
                    <button
                      type="button"
                      disabled={scouting}
                      onClick={() => void handleAiScout()}
                      className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-semibold text-white disabled:opacity-50"
                      style={{
                        background: "linear-gradient(135deg, var(--accent), #8b5cf6)",
                      }}
                    >
                      <Sparkles size={12} />
                      {scouting ? "侦察中..." : "AI 侦察破盾"}
                    </button>
                  </div>

                  <textarea
                    aria-label="第 0 步破盾微动作"
                    rows={2}
                    value={stepDraft}
                    onChange={(e) => setStepDraft(e.target.value)}
                    placeholder="例如：打开空白文档，先写下 3 个小标题即可..."
                    className="control-surface w-full resize-none px-3 py-2 text-xs leading-relaxed"
                  />

                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1">
                      {(["l1", "l2", "l3"] as const).map((lvl) => (
                        <button
                          key={lvl}
                          type="button"
                          onClick={() => setResistance(lvl)}
                          className="faro-transition rounded-lg px-2 py-0.5 text-[11px] font-medium"
                          style={{
                            backgroundColor:
                              resistance === lvl
                                ? RESISTANCE_LABELS[lvl].bg
                                : "transparent",
                            color:
                              resistance === lvl
                                ? RESISTANCE_LABELS[lvl].color
                                : "var(--text-tertiary)",
                            border:
                              resistance === lvl
                                ? `1px solid ${RESISTANCE_LABELS[lvl].color}`
                                : "1px solid var(--border-subtle)",
                          }}
                        >
                          {RESISTANCE_LABELS[lvl].label}
                        </button>
                      ))}
                    </div>

                    <button
                      type="button"
                      disabled={savingPrep}
                      onClick={() => void handleSavePrep()}
                      className="faro-transition inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-medium hover:brightness-95 disabled:opacity-40"
                      style={{
                        borderColor: "var(--border-subtle)",
                        backgroundColor: "var(--bg-elevated)",
                        color: "var(--text-primary)",
                      }}
                    >
                      <Save size={11} />
                      保存草稿
                    </button>
                  </div>
                </div>
              </DeskCalendarFlip>

              {/* 5-Minute Icebreaker Trial Timer */}
              <div
                className="rounded-2xl p-4"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <p
                      className="flex items-center gap-1.5 text-xs font-semibold"
                      style={{ color: "var(--text-primary)" }}
                    >
                      <Timer size={13} style={{ color: "var(--accent)" }} />
                      5 分钟破冰试跑
                    </p>
                    <p
                      className="mt-0.5 text-[11px]"
                      style={{ color: "var(--text-secondary)" }}
                    >
                      撑过前 5 分钟即可破盾领取 30% 起步奖，到点可合法暂歇
                    </p>
                  </div>

                  <span
                    data-testid="icebreaker-countdown"
                    className="text-2xl font-bold tracking-tight tabular-nums"
                    style={{ color: "var(--accent)" }}
                  >
                    {formatCountdown(remainingSec)}
                  </span>
                </div>

                <div
                  className="mt-2.5 h-1.5 w-full overflow-hidden rounded-full"
                  style={{ backgroundColor: "var(--border-subtle)" }}
                >
                  <div
                    className="h-full rounded-full transition-all duration-300"
                    style={{
                      width: `${progressPct}%`,
                      backgroundColor: "var(--accent)",
                    }}
                  />
                </div>

                <div className="mt-3 flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setRunning((r) => !r)}
                    className="faro-transition cloudy-press inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-semibold text-white"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    {running ? <Pause size={13} /> : <Play size={13} />}
                    {running ? "暂停试跑" : "开始 5 分钟破冰"}
                  </button>

                  <button
                    type="button"
                    onClick={() => {
                      setRunning(false);
                      setRemainingSec(ICEBREAKER_SECONDS);
                    }}
                    className="faro-transition inline-flex items-center gap-1 rounded-xl border px-2.5 py-1.5 text-xs font-medium"
                    style={{
                      borderColor: "var(--border-subtle)",
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    <RotateCcw size={12} />
                    重置
                  </button>

                  <button
                    type="button"
                    onClick={() => void handleLaunchPomodoro5m()}
                    className="faro-transition inline-flex items-center gap-1 rounded-xl border px-2.5 py-1.5 text-xs font-medium"
                    style={{
                      borderColor: "var(--border-subtle)",
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    同步番茄胶囊
                  </button>

                  <button
                    type="button"
                    disabled={isIceBroken || claiming}
                    onClick={() => void handleClaimIcebreaker()}
                    className="faro-transition cloudy-press ml-auto inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-semibold text-white disabled:opacity-45"
                    style={{
                      backgroundColor: isIceBroken ? "#10b981" : "#f59e0b",
                    }}
                  >
                    <ShieldCheck size={13} />
                    {isIceBroken
                      ? "已完成破盾"
                      : claiming
                        ? "破盾入账中..."
                        : "完成破冰 · 领 30% 起步奖"}
                  </button>
                </div>
              </div>

              {/* Collapsible AI Prep Draft */}
              <div
                className="rounded-2xl p-3.5"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                <button
                  type="button"
                  onClick={() => setDraftOpen((v) => !v)}
                  aria-expanded={draftOpen}
                  className="flex w-full items-center justify-between text-xs font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  <span className="flex items-center gap-1.5">
                    {draftOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                    <FileText size={12} style={{ color: "var(--accent)" }} />
                    前 30% 预备草稿（Markdown）
                  </span>
                  <span className="text-[11px] font-normal" style={{ color: "var(--text-tertiary)" }}>
                    {prepDraft.trim() ? `${prepDraft.length} 字` : "可点上方 AI 侦察自动填充"}
                  </span>
                </button>

                <SmoothCollapse open={draftOpen}>
                  <textarea
                    aria-label="预备草稿 Markdown"
                    rows={6}
                    value={prepDraft}
                    onChange={(e) => setPrepDraft(e.target.value)}
                    placeholder="外部 Agent 或 AI 侦察会把前 30% 启动提纲和线索钉在这里，帮 Boss 提前削血..."
                    className="control-surface mt-2.5 w-full resize-y px-3 py-2 font-mono text-xs leading-relaxed"
                  />
                </SmoothCollapse>
              </div>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
