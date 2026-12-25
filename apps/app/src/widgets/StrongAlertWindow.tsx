import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { BellRing, Check, Clock, X } from "lucide-react";
import { api, hasTauriRuntime, onStrongAlert, type DueReminder } from "../lib/api";
import { detectLocalTimezone } from "../stores/appStore";

const CHIME_INTERVAL_MS = 3500;

function formatAlertSchedule(alert: DueReminder): string {
  if (alert.start_at !== null) {
    const dt = new Date(alert.start_at);
    const yyyy = dt.getFullYear();
    const mm = String(dt.getMonth() + 1).padStart(2, "0");
    const dd = String(dt.getDate()).padStart(2, "0");
    const hh = String(dt.getHours()).padStart(2, "0");
    const min = String(dt.getMinutes()).padStart(2, "0");
    return `${yyyy}-${mm}-${dd} ${hh}:${min}`;
  }
  if (alert.start_date) {
    return alert.is_all_day ? `${alert.start_date} · 全天` : alert.start_date;
  }
  return "立即提醒";
}

function getAudioContextConstructor(): typeof AudioContext | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as {
    AudioContext?: typeof AudioContext;
    webkitAudioContext?: typeof AudioContext;
  };
  return w.AudioContext ?? w.webkitAudioContext ?? null;
}

export function StrongAlertWindow() {
  const timezone = useMemo(() => detectLocalTimezone(), []);
  const [alert, setAlert] = useState<DueReminder | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const receivedLiveEventRef = useRef(false);
  const chimeTimerRef = useRef<number | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);

  const stopChime = useCallback(() => {
    if (chimeTimerRef.current !== null) {
      window.clearInterval(chimeTimerRef.current);
      chimeTimerRef.current = null;
    }
    if (audioCtxRef.current) {
      const ctx = audioCtxRef.current;
      audioCtxRef.current = null;
      void ctx.close().catch(() => {});
    }
  }, []);

  const playBellOnce = useCallback(() => {
    const Ctor = getAudioContextConstructor();
    if (!Ctor) return;
    try {
      let ctx = audioCtxRef.current;
      if (!ctx || ctx.state === "closed") {
        ctx = new Ctor();
        audioCtxRef.current = ctx;
      }
      if (ctx.state === "suspended") {
        void ctx.resume().catch(() => {});
      }
      const now = ctx.currentTime;
      const freqs = [880, 1174.66];
      freqs.forEach((freq, idx) => {
        const osc = ctx!.createOscillator();
        const gain = ctx!.createGain();
        osc.type = "sine";
        osc.frequency.setValueAtTime(freq, now + idx * 0.16);
        gain.gain.setValueAtTime(0.0001, now + idx * 0.16);
        gain.gain.exponentialRampToValueAtTime(0.11, now + idx * 0.16 + 0.03);
        gain.gain.exponentialRampToValueAtTime(0.0001, now + idx * 0.16 + 0.75);
        osc.connect(gain);
        gain.connect(ctx!.destination);
        osc.start(now + idx * 0.16);
        osc.stop(now + idx * 0.16 + 0.8);
      });
    } catch {
      // Audio playback unavailable or blocked.
    }
  }, []);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;

    void onStrongAlert((payload) => {
      if (!active) return;
      receivedLiveEventRef.current = true;
      setAlert(payload);
      setError(null);
    })
      .then((fn) => {
        if (!active) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    void api
      .reminderActiveAlert()
      .then((initial) => {
        if (active && !receivedLiveEventRef.current && initial) {
          setAlert(initial);
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  const alertFireKey = alert?.fire_key ?? null;

  useEffect(() => {
    if (!alertFireKey) return;
    playBellOnce();
    chimeTimerRef.current = window.setInterval(() => {
      playBellOnce();
    }, CHIME_INTERVAL_MS);
    return () => stopChime();
  }, [alertFireKey, playBellOnce, stopChime]);

  async function closeWindow() {
    if (!hasTauriRuntime()) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // Ignore teardown errors.
    }
  }

  async function handleComplete() {
    if (!alert || busy) return;
    stopChime();
    setBusy(true);
    try {
      if (!alert.fire_key.startsWith("test::")) {
        const existing = await api.taskGet(alert.task_id);
        if (!existing) {
          throw new Error("未找到对应任务，无法完成");
        }
        if (existing.recurrence_rule_json) {
          await api.occurrenceComplete(
            alert.task_id,
            alert.occurrence_key,
            Date.now(),
            timezone,
          );
        } else {
          await api.taskComplete(alert.task_id);
        }
      }
      await api.reminderDismiss(
        alert.fire_key,
        alert.task_id,
        alert.occurrence_key,
        alert.reminder_id,
      );
      await closeWindow();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  }

  async function handleSnooze(minutes: number) {
    if (!alert || busy) return;
    stopChime();
    setBusy(true);
    try {
      await api.reminderSnooze(
        alert.fire_key,
        alert.task_id,
        alert.occurrence_key,
        alert.reminder_id,
        minutes,
      );
      await closeWindow();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  }

  async function handleDismiss() {
    if (!alert || busy) return;
    stopChime();
    setBusy(true);
    try {
      await api.reminderDismiss(
        alert.fire_key,
        alert.task_id,
        alert.occurrence_key,
        alert.reminder_id,
      );
      await closeWindow();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  }

  return (
    <div
      data-testid="strong-alert-window"
      className="flex h-full w-full flex-col justify-between overflow-hidden p-5"
      style={{
        borderRadius: "var(--radius-card)",
        border: "2px solid rgba(239, 68, 68, 0.72)",
        backgroundColor: "var(--bg-glass-strong)",
        backdropFilter: "blur(calc(var(--blur-radius) + 6px)) saturate(155%)",
        WebkitBackdropFilter: "blur(calc(var(--blur-radius) + 6px)) saturate(155%)",
        boxShadow: "0 18px 48px -10px rgba(239, 68, 68, 0.35), var(--shadow-elevated)",
        color: "var(--text-primary)",
      }}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex items-center gap-2">
          <span
            className="flex h-9 w-9 shrink-0 animate-pulse items-center justify-center rounded-full text-white"
            style={{ backgroundColor: "#ef4444" }}
          >
            <BellRing size={18} />
          </span>
          <div>
            <span
              className="inline-block rounded-full px-2 py-0.5 text-[10px] font-semibold"
              style={{
                backgroundColor: "rgba(239, 68, 68, 0.14)",
                color: "#ef4444",
              }}
            >
              强提醒
            </span>
            {alert && (
              <div
                className="mt-0.5 inline-flex items-center gap-1 pl-2 text-[11px] tabular-nums"
                style={{ color: "var(--text-secondary)" }}
              >
                <Clock size={11} />
                {formatAlertSchedule(alert)}
              </div>
            )}
          </div>
        </div>

        <button
          type="button"
          aria-label="关闭窗口"
          onClick={() => {
            stopChime();
            if (alert) {
              void handleDismiss();
            } else {
              void closeWindow();
            }
          }}
          className="dida-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
          style={{ color: "var(--text-secondary)" }}
        >
          <X size={15} />
        </button>
      </div>

      <div className="my-4 min-h-0 flex-1">
        <h1 className="line-clamp-3 text-lg font-bold leading-snug">
          {alert ? alert.title : "等待提醒详情..."}
        </h1>
        {error && (
          <p role="alert" className="mt-2 text-xs" style={{ color: "#ef4444" }}>
            {error}
          </p>
        )}
      </div>

      <div className="grid grid-cols-2 gap-2">
        <button
          type="button"
          disabled={!alert || busy}
          onClick={() => void handleComplete()}
          className="dida-transition inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold text-white disabled:opacity-40"
          style={{ backgroundColor: "#10b981" }}
        >
          <Check size={14} />
          完成任务
        </button>
        <button
          type="button"
          disabled={!alert || busy}
          onClick={() => void handleSnooze(10)}
          className="dida-transition rounded-xl border px-3 py-2 text-xs font-medium hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
          style={{
            borderColor: "var(--border-strong)",
            backgroundColor: "var(--bg-elevated)",
            color: "var(--text-primary)",
          }}
        >
          推迟 10 分钟
        </button>
        <button
          type="button"
          disabled={!alert || busy}
          onClick={() => void handleSnooze(30)}
          className="dida-transition rounded-xl border px-3 py-2 text-xs font-medium hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
          style={{
            borderColor: "var(--border-strong)",
            backgroundColor: "var(--bg-elevated)",
            color: "var(--text-primary)",
          }}
        >
          推迟 30 分钟
        </button>
        <button
          type="button"
          disabled={!alert || busy}
          onClick={() => void handleDismiss()}
          className="dida-transition rounded-xl border px-3 py-2 text-xs font-medium hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
          style={{
            borderColor: "rgba(239, 68, 68, 0.35)",
            backgroundColor: "rgba(239, 68, 68, 0.08)",
            color: "#ef4444",
          }}
        >
          关闭提醒
        </button>
      </div>
    </div>
  );
}
