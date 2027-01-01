import { useEffect, useRef, useState, type ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Lock, RefreshCw, Unlock, X } from "lucide-react";
import { api, hasTauriRuntime } from "../lib/api";
import { useThemeStore } from "../stores/themeStore";

const GEOMETRY_DEBOUNCE_MS = 450;

/**
 * Converts physical window coordinates/size returned by Tauri into logical pixels
 * (matching `WebviewWindowBuilder::position` and `inner_size`) and persists them.
 */
export async function persistWidgetGeometry(kind: string): Promise<void> {
  if (!hasTauriRuntime()) return;
  try {
    const win = getCurrentWindow();
    const [pos, size, scale] = await Promise.all([
      win.outerPosition(),
      win.innerSize(),
      win.scaleFactor(),
    ]);
    if (!Number.isFinite(scale) || scale <= 0) return;
    const x = Math.round(pos.x / scale);
    const y = Math.round(pos.y / scale);
    const width = Math.round(size.width / scale);
    const height = Math.round(size.height / scale);
    if (width >= 100 && height >= 48) {
      await api.widgetSaveGeometry(kind, x, y, width, height);
    }
  } catch {
    // Ignore transient window query errors during close/teardown.
  }
}

export function useGeometryPersistence(kind: string, locked: boolean): void {
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    if (!hasTauriRuntime() || locked) return;
    let active = true;
    let unlistenMove: (() => void) | undefined;
    let unlistenResize: (() => void) | undefined;

    const scheduleSave = () => {
      if (!active) return;
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        if (active) {
          void persistWidgetGeometry(kind);
        }
      }, GEOMETRY_DEBOUNCE_MS);
    };

    try {
      const win = getCurrentWindow();
      void win
        .onMoved(scheduleSave)
        .then((fn) => {
          if (!active) fn();
          else unlistenMove = fn;
        })
        .catch(() => {});
      void win
        .onResized(scheduleSave)
        .then((fn) => {
          if (!active) fn();
          else unlistenResize = fn;
        })
        .catch(() => {});
    } catch {
      // Window API unavailable in non-Tauri environments.
    }

    return () => {
      active = false;
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      unlistenMove?.();
      unlistenResize?.();
    };
  }, [kind, locked]);
}

export interface WidgetShellProps {
  kind: string;
  title: string;
  icon?: ReactNode;
  headerExtra?: ReactNode;
  onRefresh?: () => void;
  refreshing?: boolean;
  children: ReactNode;
  bodyClassName?: string;
}

export function WidgetShell({
  kind,
  title,
  icon,
  headerExtra,
  onRefresh,
  refreshing = false,
  children,
  bodyClassName = "",
}: WidgetShellProps) {
  const styleCfg = useThemeStore((s) => s.localAppearance.widget_styles[kind]);
  const [locked, setLocked] = useState<boolean>(styleCfg?.locked ?? false);
  const [lockBusy, setLockBusy] = useState(false);

  useEffect(() => {
    if (styleCfg !== undefined) {
      setLocked(styleCfg.locked);
    }
  }, [styleCfg?.locked, styleCfg]);

  useGeometryPersistence(kind, locked);

  const widgetOpacity = styleCfg?.opacity;
  const widgetBlur = styleCfg?.blur_px;

  async function handleToggleLock() {
    if (lockBusy) return;
    setLockBusy(true);
    try {
      const info = await api.widgetSetLocked(kind, !locked);
      setLocked(info.locked);
    } catch {
      // Leave current lock state unchanged on IPC failure.
    } finally {
      setLockBusy(false);
    }
  }

  async function handleClose() {
    if (!hasTauriRuntime()) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // Ignore close errors.
    }
  }

  const effectiveBlur =
    widgetBlur !== undefined ? `${Math.max(0, Math.round(widgetBlur))}px` : "var(--blur-radius)";

  return (
    <div
      data-testid={`widget-shell-${kind}`}
      className="flex h-full w-full flex-col overflow-hidden"
      style={{
        borderRadius: "var(--radius-card)",
        border: "1px solid var(--border-strong)",
        backgroundColor: "var(--bg-glass-strong)",
        backdropFilter: `blur(${effectiveBlur}) saturate(145%)`,
        WebkitBackdropFilter: `blur(${effectiveBlur}) saturate(145%)`,
        boxShadow: "var(--shadow-soft)",
        color: "var(--text-primary)",
        opacity: widgetOpacity !== undefined ? Math.min(1, Math.max(0.35, widgetOpacity)) : 1,
      }}
    >
      <header
        data-tauri-drag-region={locked ? undefined : true}
        className="flex shrink-0 items-center justify-between gap-2 border-b px-3 py-2 select-none"
        style={{
          borderColor: "var(--border-subtle)",
          cursor: locked ? "default" : "grab",
        }}
      >
        <div
          data-tauri-drag-region={locked ? undefined : true}
          className="flex min-w-0 items-center gap-1.5"
        >
          {icon && (
            <span className="shrink-0" style={{ color: "var(--accent)" }}>
              {icon}
            </span>
          )}
          <span className="truncate text-xs font-semibold">{title}</span>
          {locked && (
            <span
              className="rounded px-1.5 py-0.5 text-[10px] font-medium"
              style={{
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent)",
              }}
            >
              已锁定
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-0.5">
          {headerExtra}
          <button
            type="button"
            disabled={lockBusy}
            aria-label={locked ? "解锁桌面组件" : "锁定到桌面"}
            title={locked ? "解锁桌面组件" : "锁定到桌面"}
            onClick={() => void handleToggleLock()}
            className="faro-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
            style={{ color: locked ? "var(--accent)" : "var(--text-secondary)" }}
          >
            {locked ? <Lock size={12} /> : <Unlock size={12} />}
          </button>
          {onRefresh && (
            <button
              type="button"
              aria-label="刷新"
              title="刷新"
              onClick={onRefresh}
              className="faro-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-secondary)" }}
            >
              <RefreshCw size={12} className={refreshing ? "animate-spin" : ""} />
            </button>
          )}
          <button
            type="button"
            aria-label="关闭"
            title="关闭"
            onClick={() => void handleClose()}
            className="faro-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <X size={13} />
          </button>
        </div>
      </header>

      <div className={`min-h-0 flex-1 overflow-hidden ${bodyClassName}`}>{children}</div>
    </div>
  );
}
