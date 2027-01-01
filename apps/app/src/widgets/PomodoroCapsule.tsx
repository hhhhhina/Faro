import { useCallback, useEffect, useRef, useState } from "react";
import { PhysicalPosition } from "@tauri-apps/api/dpi";
import { currentMonitor, getCurrentWindow } from "@tauri-apps/api/window";
import { Play, Sparkles, Square, Timer, X } from "lucide-react";
import { hasTauriRuntime } from "../lib/api";
import {
  DEFAULT_MIN_PERSIST_SEC,
  initFocusSync,
  useFocusStore,
} from "../stores/focusStore";
import { useThemeStore } from "../stores/themeStore";
import { useGeometryPersistence } from "./WidgetShell";

export type CapsuleDockSide = "none" | "left" | "right";

export const EDGE_SNAP_THRESHOLD_PX = 28;
export const IDLE_COLLAPSE_DELAY_MS = 2400;
export const LEAVE_COLLAPSE_DELAY_MS = 1600;
export const HOVER_EXPAND_DELAY_MS = 200;
const MOVE_SNAP_DEBOUNCE_MS = 350;
const SNAP_LOCK_MS = 350;
const DOCK_STORAGE_KEY = "faro.capsule.dockSide";

const RING_SIZE = 22;
const RING_STROKE = 2.2;
const RING_RADIUS = (RING_SIZE - RING_STROKE) / 2;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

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

function readStoredDockSide(): CapsuleDockSide {
  try {
    const raw = window.localStorage?.getItem(DOCK_STORAGE_KEY);
    if (raw === "left" || raw === "right" || raw === "none") return raw;
  } catch {
    // Ignore storage errors.
  }
  return "none";
}

function writeStoredDockSide(side: CapsuleDockSide): void {
  try {
    window.localStorage?.setItem(DOCK_STORAGE_KEY, side);
  } catch {
    // Ignore storage errors.
  }
}

export function detectEdgeDockSide(
  winLeft: number,
  winWidth: number,
  areaLeft: number,
  areaRight: number,
  threshold = EDGE_SNAP_THRESHOLD_PX,
): CapsuleDockSide {
  if (winLeft - areaLeft <= threshold) return "left";
  if (areaRight - (winLeft + winWidth) <= threshold) return "right";
  return "none";
}

export function PomodoroCapsule() {
  const phase = useFocusStore((s) => s.phase);
  const mode = useFocusStore((s) => s.mode);
  const customTitle = useFocusStore((s) => s.customTitle);
  const targetMinutes = useFocusStore((s) => s.targetMinutes);
  const activeSession = useFocusStore((s) => s.activeSession);
  const elapsedSec = useFocusStore((s) => s.elapsedSec);
  const breakRunning = useFocusStore((s) => s.breakRunning);
  const activeBreakKind = useFocusStore((s) => s.activeBreakKind);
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

  const [dockSide, setDockSide] = useState<CapsuleDockSide>(() => readStoredDockSide());
  const [isCollapsed, setIsCollapsed] = useState(false);
  const [isHovered, setIsHovered] = useState(false);

  const isHoveredRef = useRef(false);
  const isSnappingRef = useRef(false);
  const dockSideRef = useRef<CapsuleDockSide>(dockSide);
  const collapseTimerRef = useRef<number | null>(null);
  const hoverTimerRef = useRef<number | null>(null);
  const moveTimerRef = useRef<number | null>(null);

  useEffect(() => {
    dockSideRef.current = dockSide;
  }, [dockSide]);

  const clearHoverTimer = useCallback(() => {
    if (hoverTimerRef.current !== null) {
      window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
  }, []);

  const clearCollapseTimer = useCallback(() => {
    if (collapseTimerRef.current !== null) {
      window.clearTimeout(collapseTimerRef.current);
      collapseTimerRef.current = null;
    }
  }, []);

  const scheduleCollapse = useCallback(
    (side: CapsuleDockSide, delayMs: number) => {
      clearCollapseTimer();
      if (side === "none" || isHoveredRef.current) return;
      collapseTimerRef.current = window.setTimeout(() => {
        collapseTimerRef.current = null;
        if (!isHoveredRef.current) {
          setIsCollapsed(true);
        }
      }, delayMs);
    },
    [clearCollapseTimer],
  );

  const checkEdgeDock = useCallback(async () => {
    if (!hasTauriRuntime() || isSnappingRef.current) return;
    try {
      const win = getCurrentWindow();
      const [pos, size, scale, monitor] = await Promise.all([
        win.outerPosition(),
        win.innerSize(),
        win.scaleFactor(),
        currentMonitor(),
      ]);
      if (!monitor || !Number.isFinite(scale) || scale <= 0) return;

      const area =
        (monitor as { workArea?: { position: { x: number; y: number }; size: { width: number; height: number } } })
          .workArea ?? { position: monitor.position, size: monitor.size };
      const monScale = (monitor as { scaleFactor?: number }).scaleFactor;
      const scale_ = Number.isFinite(monScale) && (monScale as number) > 0 ? (monScale as number) : scale;

      const areaLeft = area.position.x / scale_;
      const areaTop = area.position.y / scale_;
      const areaRight = (area.position.x + area.size.width) / scale_;
      const areaBottom = (area.position.y + area.size.height) / scale_;
      const winLeft = pos.x / scale_;
      const winTop = pos.y / scale_;
      const winWidth = size.width / scale_;
      const winHeight = size.height / scale_;

      const prevSide = dockSideRef.current;
      const nextSide = detectEdgeDockSide(winLeft, winWidth, areaLeft, areaRight);
      dockSideRef.current = nextSide;
      setDockSide(nextSide);
      writeStoredDockSide(nextSide);

      if (nextSide === "none") {
        clearCollapseTimer();
        setIsCollapsed(false);
        return;
      }

      const targetLogicalX = nextSide === "left" ? areaLeft : areaRight - winWidth;
      const targetLogicalY = Math.min(Math.max(winTop, areaTop), Math.max(areaTop, areaBottom - winHeight));
      if (nextSide !== prevSide || Math.abs(winLeft - targetLogicalX) > 4 || Math.abs(winTop - targetLogicalY) > 4) {
        isSnappingRef.current = true;
        try {
          await win.setPosition(
            new PhysicalPosition(Math.round(targetLogicalX * scale_), Math.round(targetLogicalY * scale_)),
          );
        } finally {
          window.setTimeout(() => {
            isSnappingRef.current = false;
          }, SNAP_LOCK_MS);
        }
      }

      scheduleCollapse(nextSide, IDLE_COLLAPSE_DELAY_MS);
    } catch {
      // Ignore transient monitor/window lookup failures.
    }
  }, [clearCollapseTimer, scheduleCollapse]);

  useEffect(() => {
    const unlisten = initFocusSync();
    return () => unlisten();
  }, []);

  useEffect(() => {
    if (!hasTauriRuntime()) return;
    let active = true;
    let unlistenMove: (() => void) | undefined;

    void checkEdgeDock();

    try {
      void getCurrentWindow()
        .onMoved(() => {
          if (!active || isSnappingRef.current) return;
          clearCollapseTimer();
          setIsCollapsed(false);
          if (moveTimerRef.current !== null) {
            window.clearTimeout(moveTimerRef.current);
          }
          moveTimerRef.current = window.setTimeout(() => {
            moveTimerRef.current = null;
            if (active) {
              void checkEdgeDock();
            }
          }, MOVE_SNAP_DEBOUNCE_MS);
        })
        .then((fn) => {
          if (!active) fn();
          else unlistenMove = fn;
        })
        .catch(() => {});
    } catch {
      // Ignore window event listener errors in non-Tauri environments.
    }

    return () => {
      active = false;
      clearCollapseTimer();
      clearHoverTimer();
      if (moveTimerRef.current !== null) {
        window.clearTimeout(moveTimerRef.current);
        moveTimerRef.current = null;
      }
      unlistenMove?.();
    };
  }, [checkEdgeDock, clearCollapseTimer, clearHoverTimer]);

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
  const progress = isBreak
    ? Math.min(1, Math.max(0, breakElapsedSec / breakTargetSec))
    : !activeSession
      ? 0
      : mode === "countdown"
        ? Math.min(1, Math.max(0, elapsedSec / targetSec))
        : 0.72;
  const ringOffset = RING_CIRCUMFERENCE * (1 - progress);

  const effectiveTitle = activeSession?.title || customTitle.trim() || "自由专注";
  const statusLabel = isBreak
    ? activeBreakKind === "long"
      ? "长休中"
      : "休息中"
    : effectiveTitle;
  const modeHint = isBreak ? "" : mode === "countdown" ? "倒计时" : "心流";
  const accessibleSummary = modeHint ? `${statusLabel} · ${modeHint}` : statusLabel;
  const accentColor =
    isBreak || isOvertime ? "#10b981" : activeSession ? "var(--accent)" : "var(--text-tertiary)";

  function handlePointerEnter() {
    clearCollapseTimer();
    clearHoverTimer();
    isHoveredRef.current = true;
    if (isCollapsed) {
      hoverTimerRef.current = window.setTimeout(() => {
        hoverTimerRef.current = null;
        if (isHoveredRef.current) {
          setIsHovered(true);
          setIsCollapsed(false);
        }
      }, HOVER_EXPAND_DELAY_MS);
      return;
    }
    setIsHovered(true);
  }

  function handlePointerLeave() {
    clearHoverTimer();
    isHoveredRef.current = false;
    setIsHovered(false);
    if (dockSide !== "none") {
      scheduleCollapse(dockSide, LEAVE_COLLAPSE_DELAY_MS);
    }
  }

  function handleFocusVisible(e: React.FocusEvent<HTMLElement>) {
    if (e.target instanceof Element && typeof e.target.matches === "function" && e.target.matches(":focus-visible")) {
      clearCollapseTimer();
      clearHoverTimer();
      isHoveredRef.current = true;
      setIsHovered(true);
      if (isCollapsed) setIsCollapsed(false);
    }
  }

  function handleExpand() {
    clearCollapseTimer();
    setIsCollapsed(false);
  }

  async function handleClose() {
    if (!hasTauriRuntime()) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // Ignore teardown errors.
    }
  }

  const alignClass =
    dockSide === "left"
      ? "justify-start"
      : dockSide === "right"
        ? "justify-end"
        : "justify-center";
  const showEdgeHandle = dockSide !== "none" && isCollapsed;
  const ringBorderColor = isTicking
    ? isBreak || isOvertime
      ? "rgba(16, 185, 129, 0.36)"
      : "rgba(var(--accent-rgb), 0.36)"
    : undefined;
  const barHeightPct = isTicking ? Math.max(12, Math.round(progress * 100)) : 0;

  return (
    <div
      data-testid="pomodoro-capsule"
      data-dock-side={dockSide}
      data-collapsed={showEdgeHandle ? "true" : "false"}
      aria-label={accessibleSummary}
      title={`${accessibleSummary} · ${formatClock(displaySec)}`}
      className={`flex h-full w-full items-center overflow-hidden bg-transparent select-none ${alignClass}`}
    >
      {showEdgeHandle ? (
        <button
          type="button"
          data-testid="capsule-edge-handle"
          aria-label="展开专注小窗"
          title={`${accessibleSummary} · ${formatClock(displaySec)}`}
          onClick={handleExpand}
          onMouseEnter={handlePointerEnter}
          onMouseLeave={handlePointerLeave}
          onFocus={handleFocusVisible}
          onBlur={handlePointerLeave}
          className={`liquid-pill group relative flex h-11 w-3.5 shrink-0 items-center justify-center transition-all duration-300 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
            dockSide === "left"
              ? "rounded-l-none rounded-r-full border-l-0"
              : "rounded-l-full rounded-r-none border-r-0"
          }`}
          style={{
            boxShadow: ringBorderColor
              ? `var(--glass-rim-top), 0 0 0 1px ${ringBorderColor}, var(--shadow-soft)`
              : undefined,
          }}
        >
          <span
            aria-hidden="true"
            className="relative flex h-6 w-[3px] items-end overflow-hidden rounded-full bg-black/10 dark:bg-white/15"
          >
            <span
              className="w-full rounded-full transition-all duration-300 motion-reduce:transition-none"
              style={{
                height: `${isTicking ? barHeightPct : 28}%`,
                backgroundColor: accentColor,
              }}
            />
          </span>
        </button>
      ) : (
        <div
          data-testid="capsule-body"
          data-tauri-drag-region={locked ? undefined : true}
          onMouseEnter={handlePointerEnter}
          onMouseLeave={handlePointerLeave}
          onFocusCapture={handleFocusVisible}
          onBlurCapture={handlePointerLeave}
          className={`liquid-pill group relative flex h-10 max-w-full shrink-0 items-center gap-2 overflow-hidden px-2.5 transition-all duration-300 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
            dockSide === "left"
              ? "origin-left"
              : dockSide === "right"
                ? "origin-right"
                : "origin-center"
          }`}
          style={{
            color: "var(--text-primary)",
            cursor: locked ? "default" : "grab",
            boxShadow: ringBorderColor
              ? `var(--glass-rim-top), var(--glass-rim-bottom), 0 0 0 1px ${ringBorderColor}, var(--shadow-elevated)`
              : undefined,
          }}
        >
          <span
            data-tauri-drag-region={locked ? undefined : true}
            className="relative flex h-[22px] w-[22px] shrink-0 items-center justify-center"
          >
            <svg
              width={RING_SIZE}
              height={RING_SIZE}
              viewBox={`0 0 ${RING_SIZE} ${RING_SIZE}`}
              aria-hidden="true"
              className="-rotate-90"
            >
              <circle
                cx={RING_SIZE / 2}
                cy={RING_SIZE / 2}
                r={RING_RADIUS}
                fill="none"
                stroke="currentColor"
                strokeOpacity={0.14}
                strokeWidth={RING_STROKE}
              />
              {isTicking && (
                <circle
                  cx={RING_SIZE / 2}
                  cy={RING_SIZE / 2}
                  r={RING_RADIUS}
                  fill="none"
                  stroke={accentColor}
                  strokeWidth={RING_STROKE}
                  strokeLinecap="round"
                  strokeDasharray={RING_CIRCUMFERENCE}
                  strokeDashoffset={ringOffset}
                  className="transition-[stroke-dashoffset] duration-300 motion-reduce:transition-none"
                />
              )}
            </svg>
            <span
              aria-hidden="true"
              className={`absolute h-1.5 w-1.5 rounded-full ${isTicking ? "animate-pulse motion-reduce:animate-none" : ""}`}
              style={{ backgroundColor: accentColor }}
            />
          </span>

          <span
            data-testid="capsule-clock"
            data-tauri-drag-region={locked ? undefined : true}
            className="text-[15px] leading-none font-semibold tracking-tight tabular-nums"
            style={{ color: "var(--text-primary)" }}
          >
            {formatClock(displaySec)}
          </span>
          <div
            data-testid="capsule-controls"
            className={`flex shrink-0 items-center gap-0.5 overflow-hidden transition-all duration-200 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
              isHovered
                ? "ml-0.5 max-w-[88px] opacity-100 pointer-events-auto"
                : "max-w-0 opacity-0 pointer-events-none group-focus-within:ml-0.5 group-focus-within:max-w-[88px] group-focus-within:opacity-100 group-focus-within:pointer-events-auto"
            }`}
          >
            {!isBreak && (
              <button
                type="button"
                disabled={busy}
                aria-label={mode === "countdown" ? "切换到心流" : "切换到倒计时"}
                title={mode === "countdown" ? "切换到心流" : "切换到倒计时"}
                onClick={() => void switchMode(mode === "countdown" ? "countup" : "countdown")}
                className="faro-transition flex h-6 w-6 shrink-0 items-center justify-center rounded-full hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
                style={{ color: mode === "countup" ? "#10b981" : "var(--text-secondary)" }}
              >
                {mode === "countdown" ? <Sparkles size={11} /> : <Timer size={11} />}
              </button>
            )}

            {isBreak ? (
              <button
                type="button"
                aria-label="结束休息"
                title="结束休息"
                onClick={() => endBreak(breakElapsedSec >= breakTargetSec)}
                className="faro-transition flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-white"
                style={{ backgroundColor: "#10b981" }}
              >
                <Square size={9} />
              </button>
            ) : activeSession ? (
              <button
                type="button"
                disabled={busy}
                aria-label="完成"
                title="完成并记录专注"
                onClick={() => void finishFocus(DEFAULT_MIN_PERSIST_SEC)}
                className="faro-transition flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-white disabled:opacity-40"
                style={{ backgroundColor: "var(--accent)" }}
              >
                <Square size={9} />
              </button>
            ) : (
              <button
                type="button"
                disabled={busy}
                aria-label="开始"
                title="开始专注"
                onClick={() => void startFocus(effectiveTitle)}
                className="faro-transition flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-white disabled:opacity-40"
                style={{ backgroundColor: "var(--accent)" }}
              >
                <Play size={9} className="translate-x-[0.5px]" />
              </button>
            )}

            <button
              type="button"
              aria-label="关闭"
              title="关闭专注小窗"
              onClick={() => void handleClose()}
              className="faro-transition flex h-6 w-6 shrink-0 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-tertiary)" }}
            >
              <X size={11} />
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
