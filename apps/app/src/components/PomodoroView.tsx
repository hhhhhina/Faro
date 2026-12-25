import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  CheckCircle2,
  Clock,
  Play,
  Sparkles,
  Square,
  Timer,
  TrendingUp,
  X,
} from "lucide-react";
import {
  api,
  onDataChanged,
  type FocusMode,
  type FocusSession,
  type FocusStats,
  type Task,
} from "../lib/api";
import { useAppStore } from "../stores/appStore";

export interface PomodoroViewProps {
  refreshSignal?: number;
  onSessionLogged?: () => void;
}

const DURATION_PRESETS = [
  { minutes: 25, label: "25 分钟" },
  { minutes: 45, label: "45 分钟" },
  { minutes: 50, label: "50 分钟" },
];

const BREAK_PRESETS = [
  { minutes: 5, label: "短休 5m" },
  { minutes: 15, label: "长休 15m" },
];

const SEVEN_DAYS_MS = 7 * 24 * 60 * 60 * 1000;
const MIN_PERSIST_SEC = 60;

function formatClock(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const secs = safe % 60;
  if (hours > 0) {
    return `${String(hours).padStart(2, "0")}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

function formatDuration(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const secs = safe % 60;
  if (hours > 0) {
    return mins > 0 ? `${hours} 小时 ${mins} 分钟` : `${hours} 小时`;
  }
  if (mins > 0) {
    return `${mins} 分钟`;
  }
  return `${secs} 秒`;
}

export function PomodoroView({
  refreshSignal,
  onSessionLogged,
}: PomodoroViewProps = {}) {
  const timezone = useAppStore((s) => s.timezone);
  const storeTasks = useAppStore((s) => s.tasks);

  const [availableTasks, setAvailableTasks] = useState<Task[]>([]);
  const [selectedTaskId, setSelectedTaskId] = useState<string>("");
  const [customTitle, setCustomTitle] = useState<string>("");
  const [mode, setMode] = useState<FocusMode>("countdown");
  const [targetMinutes, setTargetMinutes] = useState<number>(25);
  const [activeSession, setActiveSession] = useState<FocusSession | null>(null);
  const [elapsedSec, setElapsedSec] = useState<number>(0);
  const [note, setNote] = useState<string>("");
  const [stats, setStats] = useState<FocusStats | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<boolean>(false);

  const startedAtMsRef = useRef<number>(0);
  const tasksSeqRef = useRef(0);
  const statsSeqRef = useRef(0);
  const prevSignalRef = useRef<number | undefined>(refreshSignal);

  const loadTasks = useCallback(async () => {
    const seq = ++tasksSeqRef.current;
    try {
      const list = await api.tasksList({
        include_done: false,
        include_deleted: false,
        timezone,
      });
      if (seq !== tasksSeqRef.current) return;
      setAvailableTasks(list);
    } catch (err) {
      if (seq !== tasksSeqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [timezone]);

  const loadStats = useCallback(async () => {
    const seq = ++statsSeqRef.current;
    const now = Date.now();
    try {
      const result = await api.focusStats(now - SEVEN_DAYS_MS, now);
      if (seq !== statsSeqRef.current) return;
      setStats(result);
    } catch (err) {
      if (seq !== statsSeqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void loadTasks();
    void loadStats();
  }, [loadTasks, loadStats]);

  useEffect(() => {
    if (refreshSignal !== undefined) {
      if (prevSignalRef.current !== refreshSignal) {
        prevSignalRef.current = refreshSignal;
        void loadTasks();
        void loadStats();
      }
      return;
    }
    let active = true;
    let unlisten: (() => void) | undefined;
    void onDataChanged(() => {
      if (active) {
        void loadTasks();
        void loadStats();
      }
    })
      .then((fn) => {
        if (!active) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});
    return () => {
      active = false;
      unlisten?.();
    };
  }, [refreshSignal, loadTasks, loadStats]);

  // Accurate wall-clock elapsed timer that survives mode switches without resetting or drifting
  const activeSessionId = activeSession?.id ?? null;
  useEffect(() => {
    if (!activeSessionId) return;
    const tick = () => {
      setElapsedSec(
        Math.max(0, Math.floor((Date.now() - startedAtMsRef.current) / 1000)),
      );
    };
    tick();
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [activeSessionId]);

  const mergedTasks = useMemo(() => {
    const map = new Map<string, Task>();
    for (const t of availableTasks) {
      if (t.status === "todo" && t.deleted_at === null) map.set(t.id, t);
    }
    for (const t of storeTasks) {
      if (t.status === "todo" && t.deleted_at === null && !map.has(t.id)) {
        map.set(t.id, t);
      }
    }
    return Array.from(map.values());
  }, [availableTasks, storeTasks]);

  const selectedTask = useMemo(
    () => mergedTasks.find((t) => t.id === selectedTaskId) ?? null,
    [mergedTasks, selectedTaskId],
  );

  const effectiveTitle = useMemo(() => {
    if (customTitle.trim()) return customTitle.trim();
    if (selectedTask) return selectedTask.title;
    return "自由专注";
  }, [customTitle, selectedTask]);

  const targetSec = Math.max(60, Math.round(targetMinutes * 60));
  const isOvertime = Boolean(
    activeSession && mode === "countdown" && elapsedSec >= targetSec,
  );
  const remainingSec = Math.max(0, targetSec - elapsedSec);
  const displaySec = mode === "countdown" ? remainingSec : elapsedSec;

  const progressRatio = useMemo(() => {
    if (mode === "countdown") {
      return Math.min(1, elapsedSec / targetSec);
    }
    // Gentle cyclic flow arc every 60 minutes in count-up mode
    return (elapsedSec % 3600) / 3600;
  }, [mode, elapsedSec, targetSec]);

  const ringRadius = 108;
  const ringCircumference = 2 * Math.PI * ringRadius;
  const strokeDashoffset = ringCircumference * (1 - progressRatio);

  function handleSelectTask(taskId: string) {
    setSelectedTaskId(taskId);
    const found = mergedTasks.find((t) => t.id === taskId);
    if (found) {
      setCustomTitle(found.title);
    } else if (!taskId) {
      setCustomTitle("");
    }
  }

  async function handleStart() {
    if (activeSession || busy) return;
    setBusy(true);
    setError(null);
    setFeedback(null);
    const now = Date.now();
    try {
      const session = await api.focusStart(
        selectedTaskId || null,
        effectiveTitle,
        mode,
        now,
      );
      startedAtMsRef.current = now;
      setElapsedSec(0);
      setActiveSession(session);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleSwitchMode(nextMode: FocusMode) {
    if (nextMode === mode) return;
    setError(null);
    if (!activeSession) {
      setMode(nextMode);
      return;
    }
    setBusy(true);
    try {
      const updated = await api.focusSwitchMode(activeSession.id, nextMode);
      setActiveSession(updated);
      setMode(nextMode);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleFinish() {
    if (!activeSession || busy) return;
    setBusy(true);
    setError(null);
    const endedAt = Date.now();
    const finalElapsed = Math.max(
      elapsedSec,
      Math.floor((endedAt - startedAtMsRef.current) / 1000),
    );
    try {
      const saved = await api.focusFinish(
        activeSession.id,
        endedAt,
        MIN_PERSIST_SEC,
        note.trim() || null,
      );
      if (saved) {
        setFeedback(
          `已记录 ${formatDuration(saved.duration_sec ?? finalElapsed)} 到日历实际专注轨道`,
        );
        onSessionLogged?.();
      } else {
        setFeedback(`专注时长不足 ${MIN_PERSIST_SEC} 秒，已放弃写入日历`);
      }
      setActiveSession(null);
      setElapsedSec(0);
      setNote("");
      await loadStats();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  const totalStatsSec = stats?.total_duration_sec ?? 0;
  const countdownShare =
    totalStatsSec > 0
      ? Math.round(((stats?.countdown_duration_sec ?? 0) / totalStatsSec) * 100)
      : 0;
  const countupShare = totalStatsSec > 0 ? 100 - countdownShare : 0;

  return (
    <section
      data-testid="pomodoro-view"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col"
      style={{ padding: "var(--density-pad)", gap: "var(--density-gap)" }}
    >
      {/* Header */}
      <header className="flex shrink-0 flex-wrap items-end justify-between gap-3">
        <div>
          <h1
            className="text-2xl font-semibold tracking-tight"
            style={{ color: "var(--text-primary)" }}
          >
            番茄专注
          </h1>
          <p className="mt-0.5 text-xs" style={{ color: "var(--text-secondary)" }}>
            自由切换倒计时与正计时心流，完成后自动记录到日历实际时间轨
          </p>
        </div>

        {/* Mode switcher */}
        <div
          role="tablist"
          aria-label="专注计时模式"
          className="glass-surface flex items-center gap-0.5 p-0.5"
          style={{ borderRadius: "var(--radius-control)" }}
        >
          <button
            type="button"
            role="tab"
            disabled={busy}
            aria-selected={mode === "countdown"}
            onClick={() => void handleSwitchMode("countdown")}
            className="dida-transition inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium"
            style={{
              backgroundColor: mode === "countdown" ? "var(--accent)" : "transparent",
              color: mode === "countdown" ? "#fff" : "var(--text-secondary)",
            }}
          >
            <Timer size={13} />
            倒计时
          </button>
          <button
            type="button"
            role="tab"
            disabled={busy}
            aria-selected={mode === "countup"}
            onClick={() => void handleSwitchMode("countup")}
            className="dida-transition inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium"
            style={{
              backgroundColor: mode === "countup" ? "var(--accent)" : "transparent",
              color: mode === "countup" ? "#fff" : "var(--text-secondary)",
            }}
          >
            <Sparkles size={13} />
            正计时心流
          </button>
        </div>
      </header>

      {/* Banners */}
      {feedback && (
        <div
          className="flex shrink-0 items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
          style={{
            borderColor: "var(--accent)",
            backgroundColor: "var(--accent-soft)",
            color: "var(--accent)",
          }}
        >
          <span className="inline-flex items-center gap-1.5">
            <CheckCircle2 size={14} />
            {feedback}
          </span>
          <button
            type="button"
            aria-label="关闭提示"
            onClick={() => setFeedback(null)}
            className="rounded p-0.5 hover:bg-black/5"
          >
            <X size={13} />
          </button>
        </div>
      )}

      {error && (
        <div
          role="alert"
          className="flex shrink-0 items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
          style={{
            borderColor: "rgba(239, 68, 68, 0.35)",
            backgroundColor: "rgba(239, 68, 68, 0.12)",
            color: "#ef4444",
          }}
        >
          <span>{error}</span>
          <button
            type="button"
            aria-label="关闭错误提示"
            onClick={() => setError(null)}
            className="rounded p-0.5 hover:bg-black/10"
          >
            <X size={13} />
          </button>
        </div>
      )}

      {/* Main layout */}
      <div
        className="custom-scrollbar grid min-h-0 flex-1 grid-cols-1 overflow-y-auto pr-1 lg:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)]"
        style={{ gap: "var(--density-gap)" }}
      >
        {/* Timer Card */}
        <div className="glass-card flex flex-col items-center justify-between gap-5 p-6">
          {/* Task binding */}
          <div className="grid w-full max-w-lg grid-cols-1 gap-2.5 sm:grid-cols-2">
            <div>
              <label
                htmlFor="pomodoro-task-select"
                className="mb-1 block text-[0.6875rem] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                绑定任务
              </label>
              <select
                id="pomodoro-task-select"
                aria-label="绑定任务"
                disabled={Boolean(activeSession)}
                value={selectedTaskId}
                onChange={(e) => handleSelectTask(e.target.value)}
                className="control-surface w-full px-2.5 py-1.5 text-xs disabled:opacity-60"
              >
                <option value="">不绑定任务（自由专注）</option>
                {mergedTasks.map((t) => (
                  <option key={t.id} value={t.id}>
                    {t.title}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label
                htmlFor="pomodoro-title-input"
                className="mb-1 block text-[0.6875rem] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                专注标题
              </label>
              <input
                id="pomodoro-title-input"
                type="text"
                disabled={Boolean(activeSession)}
                value={customTitle}
                onChange={(e) => setCustomTitle(e.target.value)}
                placeholder={selectedTask ? selectedTask.title : "自由专注"}
                className="control-surface w-full px-2.5 py-1.5 text-xs disabled:opacity-60"
              />
            </div>
          </div>

          {/* Circular Timer */}
          <div className="relative flex flex-col items-center justify-center">
            <svg width="248" height="248" viewBox="0 0 248 248" className="-rotate-90">
              <circle
                cx="124"
                cy="124"
                r={ringRadius}
                fill="none"
                stroke="var(--border-subtle)"
                strokeWidth="10"
              />
              <circle
                cx="124"
                cy="124"
                r={ringRadius}
                fill="none"
                stroke={isOvertime ? "#10b981" : "var(--accent)"}
                strokeWidth="10"
                strokeLinecap="round"
                strokeDasharray={ringCircumference}
                strokeDashoffset={strokeDashoffset}
                style={{ transition: "stroke-dashoffset 450ms linear" }}
              />
            </svg>

            <div className="absolute inset-0 flex flex-col items-center justify-center gap-1.5 text-center">
              <span
                className="rounded-full px-2.5 py-0.5 text-[0.6875rem] font-medium"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                {mode === "countdown" ? "倒计时" : "正计时心流"}
              </span>
              <div
                data-testid="pomodoro-display"
                className="text-5xl font-semibold tracking-tight tabular-nums"
                style={{ color: "var(--text-primary)" }}
              >
                {formatClock(displaySec)}
              </div>
              <div
                data-testid="pomodoro-elapsed"
                className="inline-flex items-center gap-1 text-xs tabular-nums"
                style={{ color: "var(--text-secondary)" }}
              >
                <Clock size={12} />
                已专注 {formatClock(elapsedSec)}
              </div>
            </div>
          </div>

          {/* Overtime continuation banner */}
          {isOvertime && (
            <div
              className="flex w-full max-w-md flex-col items-center gap-2 rounded-xl border px-4 py-3 text-center"
              style={{
                borderColor: "rgba(16, 185, 129, 0.45)",
                backgroundColor: "rgba(16, 185, 129, 0.12)",
              }}
            >
              <p className="text-xs font-medium" style={{ color: "var(--text-primary)" }}>
                倒计时已到达目标，是否继续进入心流？
              </p>
              <div className="flex flex-wrap items-center justify-center gap-2">
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleSwitchMode("countup")}
                  className="dida-transition inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-medium text-white"
                  style={{ backgroundColor: "#10b981" }}
                >
                  <Sparkles size={12} />
                  继续进入心流
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleFinish()}
                  className="dida-transition inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-medium"
                  style={{
                    backgroundColor: "var(--bg-elevated)",
                    color: "var(--text-primary)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  <Square size={12} />
                  结束并记录到日历
                </button>
              </div>
            </div>
          )}

          {/* Duration presets */}
          {!activeSession && mode === "countdown" && (
            <div className="flex flex-wrap items-center justify-center gap-2">
              {[...DURATION_PRESETS, ...BREAK_PRESETS].map((preset) => {
                const active = targetMinutes === preset.minutes;
                return (
                  <button
                    key={preset.minutes}
                    type="button"
                    onClick={() => setTargetMinutes(preset.minutes)}
                    className="dida-transition rounded-full border px-3 py-1 text-xs font-medium tabular-nums"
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
              <label
                className="flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-secondary)",
                }}
              >
                <span>自定义</span>
                <input
                  type="number"
                  aria-label="自定义专注分钟"
                  min={1}
                  max={180}
                  value={targetMinutes}
                  onChange={(e) =>
                    setTargetMinutes(
                      Math.min(180, Math.max(1, Number(e.target.value) || 25)),
                    )
                  }
                  className="w-10 bg-transparent text-center font-medium outline-none tabular-nums"
                  style={{ color: "var(--text-primary)" }}
                />
                <span>分</span>
              </label>
            </div>
          )}

          {/* Note input when active */}
          {activeSession && (
            <input
              type="text"
              value={note}
              onChange={(e) => setNote(e.target.value)}
              placeholder="可选：记录本轮专注收获..."
              className="control-surface w-full max-w-md px-3 py-2 text-xs"
            />
          )}

          {/* Primary controls */}
          <div className="flex flex-wrap items-center justify-center gap-3">
            {!activeSession ? (
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleStart()}
                className="dida-transition inline-flex items-center gap-2 px-6 py-2.5 text-sm font-medium text-white shadow-sm disabled:opacity-50"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: "var(--accent)",
                }}
              >
                <Play size={16} />
                开始专注
              </button>
            ) : (
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleFinish()}
                className="dida-transition inline-flex items-center gap-2 px-5 py-2.5 text-sm font-medium text-white shadow-sm disabled:opacity-50"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: "var(--accent)",
                }}
              >
                <Square size={15} />
                结束并记录到日历
              </button>
            )}
          </div>
        </div>

        {/* Recent 7-day Stats */}
        <aside className="glass-card flex flex-col gap-4 p-5">
          <div className="flex items-center justify-between">
            <h2
              className="flex items-center gap-1.5 text-sm font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <TrendingUp size={15} style={{ color: "var(--accent)" }} />
              近 7 天专注统计
            </h2>
            <span
              className="rounded-full px-2 py-0.5 text-[0.6875rem] tabular-nums"
              style={{
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-secondary)",
              }}
            >
              {stats?.session_count ?? 0} 轮
            </span>
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <div
              className="rounded-xl border p-3"
              style={{
                backgroundColor: "var(--bg-elevated)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <p className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
                累计专注
              </p>
              <p
                className="mt-1 text-base font-semibold tabular-nums"
                style={{ color: "var(--text-primary)" }}
              >
                {formatDuration(stats?.total_duration_sec ?? 0)}
              </p>
            </div>
            <div
              className="rounded-xl border p-3"
              style={{
                backgroundColor: "var(--bg-elevated)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <p className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
                心流占比
              </p>
              <p
                className="mt-1 text-base font-semibold tabular-nums"
                style={{ color: "var(--text-primary)" }}
              >
                {countupShare}%
              </p>
            </div>
          </div>

          {/* Countdown vs Count-up bar */}
          <div className="space-y-1.5">
            <div
              className="flex items-center justify-between text-[0.6875rem] tabular-nums"
              style={{ color: "var(--text-secondary)" }}
            >
              <span>倒计时 {formatDuration(stats?.countdown_duration_sec ?? 0)}</span>
              <span>正计时心流 {formatDuration(stats?.countup_duration_sec ?? 0)}</span>
            </div>
            <div
              className="flex h-2 w-full overflow-hidden rounded-full"
              style={{ backgroundColor: "var(--bg-hover)" }}
            >
              <div
                style={{
                  width: `${countdownShare}%`,
                  backgroundColor: "var(--accent)",
                }}
              />
              <div
                style={{
                  width: `${countupShare}%`,
                  backgroundColor: "#10b981",
                }}
              />
            </div>
          </div>

          {/* Per-task breakdown */}
          <div className="flex min-h-0 flex-1 flex-col gap-2">
            <h3
              className="text-xs font-medium"
              style={{ color: "var(--text-secondary)" }}
            >
              任务分布
            </h3>
            {stats && stats.by_task.length > 0 ? (
              <div className="space-y-2">
                {stats.by_task.map((item, idx) => {
                  const pct =
                    totalStatsSec > 0
                      ? Math.round((item.total_duration_sec / totalStatsSec) * 100)
                      : 0;
                  return (
                    <div
                      key={`${item.task_id ?? "standalone"}-${idx}`}
                      className="rounded-xl border px-3 py-2"
                      style={{
                        backgroundColor: "var(--bg-elevated)",
                        borderColor: "var(--border-subtle)",
                      }}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span
                          className="truncate text-xs font-medium"
                          style={{ color: "var(--text-primary)" }}
                        >
                          {item.title}
                        </span>
                        <span
                          className="shrink-0 text-[0.6875rem] tabular-nums"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          {formatDuration(item.total_duration_sec)} · {item.session_count}次
                        </span>
                      </div>
                      <div
                        className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full"
                        style={{ backgroundColor: "var(--bg-hover)" }}
                      >
                        <div
                          className="h-full rounded-full"
                          style={{
                            width: `${pct}%`,
                            backgroundColor: "var(--accent)",
                          }}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            ) : (
              <div
                className="flex h-24 items-center justify-center rounded-xl border border-dashed text-xs"
                style={{
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-tertiary)",
                }}
              >
                完成一轮专注后将自动统计
              </div>
            )}
          </div>
        </aside>
      </div>
    </section>
  );
}
