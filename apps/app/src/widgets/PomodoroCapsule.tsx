import { useEffect } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Play, Sparkles, Square, Timer, X } from "lucide-react";
import { hasTauriRuntime } from "../lib/api";
import {
  DEFAULT_MIN_PERSIST_SEC,
  initFocusSync,
  useFocusStore,
} from "../stores/focusStore";
import { useThemeStore } from "../stores/themeStore";
import { useGeometryPersistence } from "./WidgetShell";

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

export function PomodoroCapsule() {
  const phase = useFocusStore((s) => s.phase);
  const mode = useFocusStore((s) => s.mode);
  const customTitle = useFocusStore((s) => s.customTitle);
  const targetMinutes = useFocusStore((s) => s.targetMinutes);
  const activeSession = useFocusStore((s) => s.activeSession);
  const elapsedSec = useFocusStore((s) => s.elapsedSec);
  const breakRunning = useFocusStore((s) => s.breakRunning);
  const breakTargetMinutes = useFocusStore((s) => s.breakTargetMinutes);
  const breakElapsedSec = useFocusStore((s) => s.breakElapsedSec);
  const busy = useFocusStore((s) => s.busy);

  const tick = useFocusStore((s) => s.tick);
  const startFocus = useFocusStore((s) => s.startFocus);
  const switchMode = useFocusStore((s) => s.switchMode);
  const finishFocus = useFocusStore((s) => s.finishFocus);
  const endBreak = useFocusStore((s) => s.endBreak);

  const locked = useThemeStore(
    (s) => s.localAppearance.widget_styles["capsule"]?.locked ?? false,
  );
  useGeometryPersistence("capsule", locked);

  useEffect(() => {
    const unlisten = initFocusSync();
    return () => unlisten();
  }, []);

  const isBreak = phase === "break" && breakRunning;
  const isTicking = Boolean(activeSession?.id || isBreak);

  useEffect(() => {
    tick();
    if (!isTicking) return;
    const timer = window.setInterval(() => {
      tick();
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isTicking, tick]);

  const targetSec = Math.max(60, Math.round(targetMinutes * 60));
  const breakTargetSec = Math.max(60, Math.round(breakTargetMinutes * 60));
  const displaySec = isBreak
    ? Math.max(0, breakTargetSec - breakElapsedSec)
    : mode === "countdown"
      ? Math.max(0, targetSec - elapsedSec)
      : elapsedSec;

  const isOvertime = Boolean(!isBreak && activeSession && mode === "countdown" && elapsedSec >= targetSec);
  const effectiveTitle = activeSession?.title || customTitle.trim() || "自由专注";
  const dotColor = isBreak || isOvertime ? "#10b981" : activeSession ? "var(--accent)" : "var(--text-tertiary)";

  async function handleClose() {
    if (!hasTauriRuntime()) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // Ignore teardown errors.
    }
  }

  return (
    <div
      data-testid="pomodoro-capsule"
      data-tauri-drag-region={locked ? undefined : true}
      className="liquid-pill relative flex h-full w-full items-center gap-2 overflow-hidden px-3 select-none"
      style={{
        color: "var(--text-primary)",
        cursor: locked ? "default" : "grab",
        boxShadow: isTicking
          ? `var(--glass-rim-top), var(--glass-rim-bottom), 0 0 0 1px ${
              isBreak || isOvertime ? "rgba(16, 185, 129, 0.4)" : "rgba(var(--accent-rgb), 0.4)"
            }, var(--shadow-elevated)`
          : undefined,
      }}
    >
      <span className="relative flex h-2.5 w-2.5 shrink-0 items-center justify-center">
        {isTicking && (
          <span
            aria-hidden="true"
            className="focus-breathing-aura absolute inset-0 rounded-full"
            style={{
              backgroundColor: dotColor,
              filter: "blur(3px)",
            }}
          />
        )}
        <span
          aria-hidden="true"
          className={`relative h-2 w-2 rounded-full ${isTicking ? "animate-pulse motion-reduce:animate-none" : ""}`}
          style={{ backgroundColor: dotColor }}
        />
      </span>

      <div
        data-tauri-drag-region={locked ? undefined : true}
        className="flex min-w-0 flex-1 flex-col leading-tight"
      >
        <span
          className="truncate text-[11px] font-medium"
          style={{ color: "var(--text-secondary)" }}
        >
          {isBreak ? "休息中" : effectiveTitle}
        </span>
        <span
          data-testid="capsule-clock"
          className="text-sm font-semibold tabular-nums"
          style={{ color: "var(--text-primary)" }}
        >
          {formatClock(displaySec)}
        </span>
      </div>

      {!isBreak && (
        <button
          type="button"
          disabled={busy}
          aria-label={mode === "countdown" ? "切换到心流" : "切换到倒计时"}
          title={mode === "countdown" ? "切换到心流" : "切换到倒计时"}
          onClick={() => void switchMode(mode === "countdown" ? "countup" : "countdown")}
          className="faro-transition inline-flex h-7 shrink-0 items-center gap-1 rounded-full border px-2 text-[10px] font-medium hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
          style={{
            borderColor: "var(--border-subtle)",
            color: mode === "countup" ? "#10b981" : "var(--text-secondary)",
          }}
        >
          {mode === "countdown" ? <Sparkles size={11} /> : <Timer size={11} />}
          <span>{mode === "countdown" ? "心流" : "倒计时"}</span>
        </button>
      )}

      {isBreak ? (
        <button
          type="button"
          aria-label="结束休息"
          onClick={() => endBreak(breakElapsedSec >= breakTargetSec)}
          className="faro-transition flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-white"
          style={{ backgroundColor: "#10b981" }}
        >
          <Square size={11} />
        </button>
      ) : activeSession ? (
        <button
          type="button"
          disabled={busy}
          aria-label="完成"
          title="完成并记录专注"
          onClick={() => void finishFocus(DEFAULT_MIN_PERSIST_SEC)}
          className="faro-transition flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-white disabled:opacity-40"
          style={{ backgroundColor: "var(--accent)" }}
        >
          <Square size={11} />
        </button>
      ) : (
        <button
          type="button"
          disabled={busy}
          aria-label="开始"
          title="开始专注"
          onClick={() => void startFocus(effectiveTitle)}
          className="faro-transition flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-white disabled:opacity-40"
          style={{ backgroundColor: "var(--accent)" }}
        >
          <Play size={11} className="translate-x-[0.5px]" />
        </button>
      )}

      <button
        type="button"
        aria-label="关闭"
        title="关闭番茄胶囊"
        onClick={() => void handleClose()}
        className="faro-transition flex h-6 w-6 shrink-0 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
        style={{ color: "var(--text-tertiary)" }}
      >
        <X size={12} />
      </button>
    </div>
  );
}
