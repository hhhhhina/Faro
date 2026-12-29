import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  CheckCircle2,
  Clock,
  Coffee,
  PictureInPicture2,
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
  type FocusStats,
  type Task,
} from "../lib/api";
import { isAndroidNative } from "../lib/androidBridge";
import { useAppStore } from "../stores/appStore";
import {
  DEFAULT_MIN_PERSIST_SEC,
  useFocusStore,
} from "../stores/focusStore";
import { CylinderPieChart, type CylinderPieSlice } from "./CylinderPieChart";
import { RollingClockText, SPRING_SNAPPY } from "./MotionPrimitives";

export interface PomodoroViewProps {
  refreshSignal?: number;
  onSessionLogged?: () => void;
}

const DURATION_PRESETS = [
  { minutes: 25, label: "25 分钟" },
  { minutes: 45, label: "45 分钟" },
  { minutes: 50, label: "50 分钟" },
];

const SEVEN_DAYS_MS = 7 * 24 * 60 * 60 * 1000;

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
  const storeDataVersion = useAppStore((s) => s.dataVersion);
  const effectiveSignal = refreshSignal ?? storeDataVersion;
  const androidMode = isAndroidNative();

  const phase = useFocusStore((s) => s.phase);
  const mode = useFocusStore((s) => s.mode);
  const selectedTaskId = useFocusStore((s) => s.selectedTaskId);
  const customTitle = useFocusStore((s) => s.customTitle);
  const targetMinutes = useFocusStore((s) => s.targetMinutes);
  const shortBreakMinutes = useFocusStore((s) => s.shortBreakMinutes);
  const longBreakMinutes = useFocusStore((s) => s.longBreakMinutes);
  const activeSession = useFocusStore((s) => s.activeSession);
  const elapsedSec = useFocusStore((s) => s.elapsedSec);
  const note = useFocusStore((s) => s.note);
  const activeBreakKind = useFocusStore((s) => s.activeBreakKind);
  const breakRunning = useFocusStore((s) => s.breakRunning);
  const breakTargetMinutes = useFocusStore((s) => s.breakTargetMinutes);
  const breakElapsedSec = useFocusStore((s) => s.breakElapsedSec);
  const justFinishedFocus = useFocusStore((s) => s.justFinishedFocus);
  const feedback = useFocusStore((s) => s.feedback);
  const error = useFocusStore((s) => s.error);
  const busy = useFocusStore((s) => s.busy);

  const setSelectedTaskId = useFocusStore((s) => s.setSelectedTaskId);
  const setCustomTitle = useFocusStore((s) => s.setCustomTitle);
  const setTargetMinutes = useFocusStore((s) => s.setTargetMinutes);
  const setShortBreakMinutes = useFocusStore((s) => s.setShortBreakMinutes);
  const setLongBreakMinutes = useFocusStore((s) => s.setLongBreakMinutes);
  const setNote = useFocusStore((s) => s.setNote);
  const clearFeedback = useFocusStore((s) => s.clearFeedback);
  const clearError = useFocusStore((s) => s.clearError);
  const tick = useFocusStore((s) => s.tick);
  const startFocus = useFocusStore((s) => s.startFocus);
  const switchMode = useFocusStore((s) => s.switchMode);
  const finishFocus = useFocusStore((s) => s.finishFocus);
  const startBreak = useFocusStore((s) => s.startBreak);
  const endBreak = useFocusStore((s) => s.endBreak);

  const [availableTasks, setAvailableTasks] = useState<Task[]>([]);
  const [stats, setStats] = useState<FocusStats | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  const tasksSeqRef = useRef(0);
  const statsSeqRef = useRef(0);
  const prevSignalRef = useRef<number>(effectiveSignal);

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
      setLoadError(err instanceof Error ? err.message : String(err));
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
      setLoadError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void loadTasks();
    void loadStats();
  }, [loadTasks, loadStats]);

  useEffect(() => {
    if (prevSignalRef.current !== effectiveSignal) {
      prevSignalRef.current = effectiveSignal;
      void loadTasks();
      void loadStats();
    }
  }, [effectiveSignal, loadTasks, loadStats]);

  useEffect(() => {
    if (refreshSignal !== undefined) return;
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

  // Wall-clock tick driven from lifted store so timers survive view switches
  const isTicking = Boolean(activeSession?.id || breakRunning);
  useEffect(() => {
    tick();
    if (!isTicking) return;
    const timer = window.setInterval(() => {
      tick();
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isTicking, tick]);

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

  const isBreakPhase = phase === "break" && breakRunning;
  const targetSec = Math.max(60, Math.round(targetMinutes * 60));
  const breakTargetSec = Math.max(60, Math.round(breakTargetMinutes * 60));

  const isFocusOvertime = Boolean(
    !isBreakPhase && activeSession && mode === "countdown" && elapsedSec >= targetSec,
  );
  const isBreakDone = Boolean(isBreakPhase && breakElapsedSec >= breakTargetSec);

  const displaySec = isBreakPhase
    ? Math.max(0, breakTargetSec - breakElapsedSec)
    : mode === "countdown"
      ? Math.max(0, targetSec - elapsedSec)
      : elapsedSec;

  const progressRatio = useMemo(() => {
    if (isBreakPhase) {
      return Math.min(1, breakElapsedSec / breakTargetSec);
    }
    if (mode === "countdown") {
      return Math.min(1, elapsedSec / targetSec);
    }
    return (elapsedSec % 3600) / 3600;
  }, [isBreakPhase, breakElapsedSec, breakTargetSec, mode, elapsedSec, targetSec]);

  const ringRadius = 108;
  const ringCircumference = 2 * Math.PI * ringRadius;
  const strokeDashoffset = ringCircumference * (1 - progressRatio);
  const ringColor = isBreakPhase || isFocusOvertime ? "#10b981" : "var(--accent)";

  function handleSelectTask(taskId: string) {
    const found = mergedTasks.find((t) => t.id === taskId);
    setSelectedTaskId(taskId, found?.title);
  }

  async function handleFinish() {
    const saved = await finishFocus(DEFAULT_MIN_PERSIST_SEC);
    if (saved) {
      if (onSessionLogged) {
        onSessionLogged();
      } else {
        useAppStore.getState().bumpDataVersion();
      }
    }
    await loadStats();
  }

  const visibleError = error || loadError;
  const totalStatsSec = stats?.total_duration_sec ?? 0;
  const countdownShare =
    totalStatsSec > 0
      ? Math.round(((stats?.countdown_duration_sec ?? 0) / totalStatsSec) * 100)
      : 0;
  const countupShare = totalStatsSec > 0 ? 100 - countdownShare : 0;

  const taskSlices: CylinderPieSlice[] = useMemo(() => {
    if (!stats || stats.by_task.length === 0) return [];
    return stats.by_task.map((item, idx) => ({
      id: item.task_id ?? `standalone-${idx}`,
      label: item.title,
      value: item.total_duration_sec,
      subtitle: `${item.session_count}次`,
    }));
  }, [stats]);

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
            自由切换倒计时与正计时心流；休息阶段不计入专注记录
          </p>
        </div>

        {/* Header controls */}
        <div className="flex flex-wrap items-center gap-2">
          {!androidMode && (
            <button
              type="button"
              onClick={() => {
                void api.widgetToggle("capsule", true).catch((err) => {
                  setLoadError(err instanceof Error ? err.message : String(err));
                });
              }}
              className="dida-transition inline-flex items-center gap-1.5 border px-2.5 py-1.5 text-xs font-medium"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-elevated)",
                color: "var(--text-secondary)",
              }}
            >
              <PictureInPicture2 size={13} />
              悬浮胶囊
            </button>
          )}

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
            disabled={busy || isBreakPhase}
            aria-selected={!isBreakPhase && mode === "countdown"}
            onClick={() => void switchMode("countdown")}
            className="dida-transition relative z-0 inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50"
            style={{
              color:
                !isBreakPhase && mode === "countdown" ? "#fff" : "var(--text-secondary)",
            }}
          >
            {!isBreakPhase && mode === "countdown" && (
              <motion.span
                layoutId="pomodoro-mode-pill"
                transition={SPRING_SNAPPY}
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 -z-10 rounded-lg"
                style={{ backgroundColor: "var(--accent)" }}
              />
            )}
            <Timer size={13} />
            倒计时
          </button>
          <button
            type="button"
            role="tab"
            disabled={busy || isBreakPhase}
            aria-selected={!isBreakPhase && mode === "countup"}
            onClick={() => void switchMode("countup")}
            className="dida-transition relative z-0 inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium disabled:opacity-50"
            style={{
              color:
                !isBreakPhase && mode === "countup" ? "#fff" : "var(--text-secondary)",
            }}
          >
            {!isBreakPhase && mode === "countup" && (
              <motion.span
                layoutId="pomodoro-mode-pill"
                transition={SPRING_SNAPPY}
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 -z-10 rounded-lg"
                style={{ backgroundColor: "var(--accent)" }}
              />
            )}
            <Sparkles size={13} />
            正计时心流
          </button>
          </div>
        </div>
      </header>

      {/* Banners */}
      <AnimatePresence initial={false}>
        {feedback && (
          <motion.div
            key="pomodoro-feedback"
            initial={{ opacity: 0, y: -8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -6, scale: 0.98 }}
            transition={SPRING_SNAPPY}
            className="flex shrink-0 flex-wrap items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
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
            <div className="flex items-center gap-2">
              {justFinishedFocus && !activeSession && !isBreakPhase && (
                <>
                  <button
                    type="button"
                    onClick={() => startBreak("short")}
                    className="dida-transition rounded-lg px-2 py-1 text-xs font-medium text-white"
                    style={{ backgroundColor: "#10b981" }}
                  >
                    开始短休 {shortBreakMinutes}m
                  </button>
                  <button
                    type="button"
                    onClick={() => startBreak("long")}
                    className="dida-transition rounded-lg border px-2 py-1 text-xs font-medium"
                    style={{
                      borderColor: "#10b981",
                      color: "#10b981",
                      backgroundColor: "var(--bg-elevated)",
                    }}
                  >
                    开始长休 {longBreakMinutes}m
                  </button>
                </>
              )}
              <button
                type="button"
                aria-label="关闭提示"
                onClick={clearFeedback}
                className="rounded p-0.5 hover:bg-black/5"
              >
                <X size={13} />
              </button>
            </div>
          </motion.div>
        )}

        {visibleError && (
          <motion.div
            key="pomodoro-error"
            role="alert"
            initial={{ opacity: 0, y: -8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -6, scale: 0.98 }}
            transition={SPRING_SNAPPY}
            className="flex shrink-0 items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
            style={{
              borderColor: "rgba(239, 68, 68, 0.35)",
              backgroundColor: "rgba(239, 68, 68, 0.12)",
              color: "#ef4444",
            }}
          >
            <span>{visibleError}</span>
            <button
              type="button"
              aria-label="关闭错误提示"
              onClick={() => {
                clearError();
                setLoadError(null);
              }}
              className="rounded p-0.5 hover:bg-black/10"
            >
              <X size={13} />
            </button>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Main layout */}
      <div
        className="custom-scrollbar grid min-h-0 flex-1 grid-cols-1 overflow-y-auto pr-1 lg:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)]"
        style={{ gap: "var(--density-gap)" }}
      >
        {/* Timer Card */}
        <div className="glass-card liquid-glass flex flex-col items-center justify-between gap-5 p-6">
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
                disabled={Boolean(activeSession || isBreakPhase)}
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
                disabled={Boolean(activeSession || isBreakPhase)}
                value={customTitle}
                onChange={(e) => setCustomTitle(e.target.value)}
                placeholder={selectedTask ? selectedTask.title : "自由专注"}
                className="control-surface w-full px-2.5 py-1.5 text-xs disabled:opacity-60"
              />
            </div>
          </div>

          {/* Circular Timer */}
          <div className="relative flex flex-col items-center justify-center">
            {isTicking && (
              <span
                aria-hidden="true"
                className="focus-breathing-aura pointer-events-none absolute h-[268px] w-[268px] rounded-full"
                style={{
                  background: isBreakPhase
                    ? "radial-gradient(circle, rgba(16, 185, 129, 0.22) 0%, transparent 70%)"
                    : "radial-gradient(circle, rgba(var(--accent-rgb), 0.22) 0%, transparent 70%)",
                }}
              />
            )}
            <svg width="248" height="248" viewBox="0 0 248 248" className="relative -rotate-90">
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
                stroke={ringColor}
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
                  backgroundColor: isBreakPhase
                    ? "rgba(16, 185, 129, 0.14)"
                    : "var(--accent-soft)",
                  color: isBreakPhase ? "#10b981" : "var(--accent)",
                }}
              >
                {isBreakPhase
                  ? `${activeBreakKind === "long" ? "长休" : "短休"} · 不计入专注`
                  : mode === "countdown"
                    ? "倒计时"
                    : "正计时心流"}
              </span>
              <RollingClockText
                testId="pomodoro-display"
                value={formatClock(displaySec)}
                className="text-5xl font-semibold tracking-tight tabular-nums"
                style={{ color: "var(--text-primary)" }}
              />
              <div
                data-testid="pomodoro-elapsed"
                className="inline-flex items-center gap-1 text-xs tabular-nums"
                style={{ color: "var(--text-secondary)" }}
              >
                {isBreakPhase ? <Coffee size={12} /> : <Clock size={12} />}
                {isBreakPhase
                  ? `已休息 ${formatClock(breakElapsedSec)}`
                  : `已专注 ${formatClock(elapsedSec)}`}
              </div>
            </div>
          </div>

          {/* Break finished banner */}
          <AnimatePresence initial={false}>
            {isBreakDone && (
              <motion.div
                key="break-done-banner"
                initial={{ opacity: 0, y: 8, scale: 0.96 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 6, scale: 0.96 }}
                transition={SPRING_SNAPPY}
                className="flex w-full max-w-md flex-col items-center gap-2 rounded-xl border px-4 py-3 text-center"
                style={{
                  borderColor: "rgba(16, 185, 129, 0.45)",
                  backgroundColor: "rgba(16, 185, 129, 0.12)",
                }}
              >
                <p className="text-xs font-medium" style={{ color: "var(--text-primary)" }}>
                  休息时间到，准备好继续专注了吗？
                </p>
                <button
                  type="button"
                  onClick={() => endBreak(true)}
                  className="dida-transition inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-medium text-white"
                  style={{ backgroundColor: "#10b981" }}
                >
                  <Play size={12} />
                  回到专注
                </button>
              </motion.div>
            )}

            {/* Overtime continuation banner */}
            {isFocusOvertime && (
              <motion.div
                key="overtime-banner"
                initial={{ opacity: 0, y: 8, scale: 0.96 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 6, scale: 0.96 }}
                transition={SPRING_SNAPPY}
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
                    onClick={() => void switchMode("countup")}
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
              </motion.div>
            )}
          </AnimatePresence>

          {/* Idle Focus & Break Duration Controls */}
          {!activeSession && !isBreakPhase && (
            <div className="flex w-full max-w-lg flex-col items-center gap-2.5">
              {mode === "countdown" && (
                <div className="flex flex-wrap items-center justify-center gap-2">
                  {DURATION_PRESETS.map((preset) => {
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
                      onChange={(e) => setTargetMinutes(Number(e.target.value))}
                      className="w-10 bg-transparent text-center font-medium outline-none tabular-nums"
                      style={{ color: "var(--text-primary)" }}
                    />
                    <span>分</span>
                  </label>
                </div>
              )}

              {/* Separate non-logged break timer controls */}
              <div
                className="flex flex-wrap items-center justify-center gap-2 rounded-xl border px-3 py-1.5 text-xs"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-hover)",
                  color: "var(--text-secondary)",
                }}
              >
                <span className="inline-flex items-center gap-1 text-[0.6875rem]">
                  <Coffee size={12} style={{ color: "#10b981" }} />
                  休息（不计入专注记录）：
                </span>
                <label className="inline-flex items-center gap-1">
                  <input
                    type="number"
                    aria-label="短休分钟"
                    min={1}
                    max={60}
                    value={shortBreakMinutes}
                    onChange={(e) => setShortBreakMinutes(Number(e.target.value))}
                    className="w-9 rounded bg-transparent text-center font-medium outline-none tabular-nums"
                    style={{ color: "var(--text-primary)" }}
                  />
                  <button
                    type="button"
                    onClick={() => startBreak("short")}
                    className="dida-transition rounded-full border px-2.5 py-0.5 text-[0.6875rem] font-medium"
                    style={{
                      borderColor: "rgba(16, 185, 129, 0.35)",
                      color: "#10b981",
                      backgroundColor: "var(--bg-elevated)",
                    }}
                  >
                    短休 {shortBreakMinutes}m
                  </button>
                </label>
                <label className="inline-flex items-center gap-1">
                  <input
                    type="number"
                    aria-label="长休分钟"
                    min={1}
                    max={60}
                    value={longBreakMinutes}
                    onChange={(e) => setLongBreakMinutes(Number(e.target.value))}
                    className="w-9 rounded bg-transparent text-center font-medium outline-none tabular-nums"
                    style={{ color: "var(--text-primary)" }}
                  />
                  <button
                    type="button"
                    onClick={() => startBreak("long")}
                    className="dida-transition rounded-full border px-2.5 py-0.5 text-[0.6875rem] font-medium"
                    style={{
                      borderColor: "rgba(16, 185, 129, 0.35)",
                      color: "#10b981",
                      backgroundColor: "var(--bg-elevated)",
                    }}
                  >
                    长休 {longBreakMinutes}m
                  </button>
                </label>
              </div>
            </div>
          )}

          {/* Note input when active focus session */}
          {activeSession && !isBreakPhase && (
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
            {isBreakPhase ? (
              <button
                type="button"
                onClick={() => endBreak(isBreakDone)}
                className="dida-transition inline-flex items-center gap-2 px-5 py-2.5 text-sm font-medium text-white shadow-sm"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: "#10b981",
                }}
              >
                <Square size={15} />
                结束休息
              </button>
            ) : !activeSession ? (
              <button
                type="button"
                disabled={busy}
                onClick={() => void startFocus(effectiveTitle)}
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
            <CylinderPieChart
              slices={taskSlices}
              emptyText="完成一轮专注后将自动统计"
              formatValue={formatDuration}
            />
          </div>
        </aside>
      </div>
    </section>
  );
}
