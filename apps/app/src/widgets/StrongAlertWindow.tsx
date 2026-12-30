import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Bell, BellRing, Check, Clock, Flame, Play, X } from "lucide-react";
import { api, hasTauriRuntime, onStrongAlert, type DueReminder } from "../lib/api";
import { detectLocalTimezone } from "../stores/appStore";

const CHIME_INTERVAL_MS = 3500;
const SNOOZE_PRESET_MINUTES = [10, 20, 30, 60] as const;
const DEFAULT_FOCUS_MINUTES = 25;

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

  const playBellOnce = useCallback((strong: boolean) => {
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
      const freqs = strong ? [880, 1174.66] : [659.25, 880];
      const peakGain = strong ? 0.11 : 0.06;
      const decaySec = strong ? 0.75 : 0.55;
      freqs.forEach((freq, idx) => {
        const osc = ctx!.createOscillator();
        const gain = ctx!.createGain();
        osc.type = "sine";
        osc.frequency.setValueAtTime(freq, now + idx * 0.16);
        gain.gain.setValueAtTime(0.0001, now + idx * 0.16);
        gain.gain.exponentialRampToValueAtTime(peakGain, now + idx * 0.16 + 0.03);
        gain.gain.exponentialRampToValueAtTime(0.0001, now + idx * 0.16 + decaySec);
        osc.connect(gain);
        gain.connect(ctx!.destination);
        osc.start(now + idx * 0.16);
        osc.stop(now + idx * 0.16 + decaySec + 0.05);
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
  const isEscalated = Boolean(alert?.escalated_strong);
  const isStrong = Boolean(alert && (alert.escalated_strong || alert.mode === "strong"));

  useEffect(() => {
    if (!alertFireKey) return;
    playBellOnce(isStrong);
    if (isStrong) {
      chimeTimerRef.current = window.setInterval(() => {
        playBellOnce(true);
      }, CHIME_INTERVAL_MS);
    }
    return () => stopChime();
  }, [alertFireKey, isStrong, playBellOnce, stopChime]);

  async function closeWindow() {
    if (!hasTauriRuntime()) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // Ignore teardown errors.
    }
  }

  async function handleStartFocus() {
    if (!alert || busy) return;
    stopChime();
    setBusy(true);
    setError(null);
    try {
      await api.reminderStartFocus(
        alert.fire_key,
        alert.task_id,
        alert.occurrence_key,
        alert.reminder_id,
        alert.title,
        DEFAULT_FOCUS_MINUTES,
      );
      await closeWindow();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  }

  async function handleStartIcebreaker() {
    if (!alert || busy) return;
    stopChime();
    setBusy(true);
    setError(null);
    try {
      await api.reminderStartIcebreaker(
        alert.fire_key,
        alert.task_id,
        alert.occurrence_key,
        alert.reminder_id,
        alert.title,
      );
      await closeWindow();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  }

  async function handleComplete() {
    if (!alert || busy) return;
    stopChime();
    setBusy(true);
    setError(null);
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
    setError(null);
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
    setError(null);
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

  const borderColor = isStrong
    ? "rgba(239, 68, 68, 0.72)"
    : "color-mix(in srgb, var(--accent) 55%, transparent)";
  const boxShadow = isStrong
    ? "0 18px 48px -10px rgba(239, 68, 68, 0.35), var(--shadow-elevated)"
    : "var(--shadow-elevated)";

  return (
    <div
      data-testid="strong-alert-window"
      data-alert-mode={isStrong ? "strong" : "soft"}
      className="liquid-glass flex h-full w-full flex-col justify-between overflow-hidden p-4"
      style={{
        borderRadius: "var(--radius-card)",
        border: `2px solid ${borderColor}`,
        backgroundColor: "var(--bg-glass-strong)",
        boxShadow: `var(--glass-rim-top), var(--glass-rim-bottom), ${boxShadow}`,
        color: "var(--text-primary)",
      }}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2.5">
          <span
            className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-full text-white ${
              isStrong ? "animate-pulse motion-reduce:animate-none" : ""
            }`}
            style={{ backgroundColor: isStrong ? "#ef4444" : "var(--accent)" }}
          >
            {isStrong ? <BellRing size={18} /> : <Bell size={18} />}
          </span>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <span
                className="inline-block rounded-full px-2 py-0.5 text-[10px] font-semibold"
                style={
                  isStrong
                    ? {
                        backgroundColor: "rgba(239, 68, 68, 0.14)",
                        color: "#ef4444",
                      }
                    : {
                        backgroundColor: "var(--accent-soft)",
                        color: "var(--accent)",
                      }
                }
              >
                {isStrong ? "强提醒" : "日程提醒"}
              </span>
              {isEscalated && (
                <span
                  className="inline-block rounded-full px-2 py-0.5 text-[10px] font-semibold"
                  style={{
                    backgroundColor: "rgba(239, 68, 68, 0.16)",
                    color: "#dc2626",
                  }}
                >
                  二次提醒 · 已自动升级强提醒
                </span>
              )}
            </div>
            {alert && (
              <div
                className="mt-0.5 inline-flex items-center gap-1 text-[11px] tabular-nums"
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
          className="dida-transition flex h-7 w-7 shrink-0 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
          style={{ color: "var(--text-secondary)" }}
        >
          <X size={15} />
        </button>
      </div>

      <div className="my-2 min-h-0 flex-1 overflow-hidden">
        <h1 className="line-clamp-2 text-base font-bold leading-snug">
          {alert ? alert.title : "等待提醒详情..."}
        </h1>
        {error && (
          <p role="alert" className="mt-1.5 text-xs" style={{ color: "#ef4444" }}>
            {error}
          </p>
        )}
      </div>

      <div className="space-y-2.5">
        <div className="grid grid-cols-2 gap-2">
          <button
            type="button"
            disabled={!alert || busy}
            onClick={() => void handleStartFocus()}
            className="dida-transition flex w-full items-center justify-center gap-1.5 rounded-xl px-3 py-2.5 text-xs font-semibold text-white disabled:opacity-40"
            style={{ backgroundColor: "var(--accent)" }}
          >
            <Play size={14} className="translate-x-[0.5px]" />
            开始专注
          </button>
          <button
            type="button"
            disabled={!alert || busy}
            onClick={() => void handleStartIcebreaker()}
            className="dida-transition flex w-full items-center justify-center gap-1.5 rounded-xl border px-3 py-2.5 text-xs font-semibold hover:brightness-95 disabled:opacity-40"
            style={{
              borderColor: "rgba(245, 158, 11, 0.45)",
              backgroundColor: "rgba(245, 158, 11, 0.14)",
              color: "#d97706",
            }}
          >
            <Flame size={13} />
            先试 5 分钟破冰
          </button>
        </div>

        <div className="space-y-1.5">
          <div className="flex flex-wrap items-baseline justify-between gap-1">
            <span
              className="text-[11px] font-semibold"
              style={{ color: "var(--text-secondary)" }}
            >
              稍后提醒
            </span>
            <span
              className="text-[10px]"
              style={{ color: "var(--text-tertiary)" }}
            >
              稍后提醒将在下次到点时自动升级为强提醒
            </span>
          </div>
          <div className="grid grid-cols-4 gap-1.5">
            {SNOOZE_PRESET_MINUTES.map((minutes) => (
              <button
                key={minutes}
                type="button"
                disabled={!alert || busy}
                onClick={() => void handleSnooze(minutes)}
                className="dida-transition rounded-lg border px-1.5 py-1.5 text-[11px] font-medium hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
                style={{
                  borderColor: "var(--border-strong)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-primary)",
                }}
              >
                {minutes} 分钟
              </button>
            ))}
          </div>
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
            onClick={() => void handleDismiss()}
            className="dida-transition rounded-xl border px-3 py-2 text-xs font-medium hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
            style={{
              borderColor: isStrong ? "rgba(239, 68, 68, 0.35)" : "var(--border-subtle)",
              backgroundColor: isStrong ? "rgba(239, 68, 68, 0.08)" : "var(--bg-elevated)",
              color: isStrong ? "#ef4444" : "var(--text-secondary)",
            }}
          >
            关闭提醒
          </button>
        </div>
      </div>
    </div>
  );
}
