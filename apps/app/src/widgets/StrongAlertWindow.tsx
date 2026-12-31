import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { motion, useReducedMotion } from "motion/react";
import { Bell, BellRing, Check, Clock, Flame, Play, X } from "lucide-react";
import { SPRING_SNAPPY } from "../components/MotionPrimitives";
import { api, hasTauriRuntime, onStrongAlert, type DueReminder } from "../lib/api";
import { playReminderSound } from "../lib/reminderSounds";
import { detectLocalTimezone } from "../stores/appStore";
import { usePreferencesStore } from "../stores/preferencesStore";

const CHIME_INTERVAL_MS = 3500;
const AUTO_CLOSE_TICK_MS = 100;
const FALLBACK_SNOOZE_PRESETS = [10, 20, 30, 60] as const;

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

export function StrongAlertWindow() {
  const timezone = useMemo(() => detectLocalTimezone(), []);
  const prefersReducedMotion = Boolean(useReducedMotion());
  const preferences = usePreferencesStore((s) => s.preferences);
  const reminderSettings = usePreferencesStore((s) => s.reminderSettings);

  const [alert, setAlert] = useState<DueReminder | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [settingsReady, setSettingsReady] = useState(false);
  const [customDataUrl, setCustomDataUrl] = useState<string | null>(null);
  const [customAudioLoaded, setCustomAudioLoaded] = useState(false);
  const [hovered, setHovered] = useState(false);
  const [remainingMs, setRemainingMs] = useState<number | null>(null);

  const receivedLiveEventRef = useRef(false);
  const chimeTimerRef = useRef<number | null>(null);
  const stopSoundRef = useRef<(() => void) | null>(null);
  const autoClosedRef = useRef(false);

  const stopActiveSound = useCallback(() => {
    if (stopSoundRef.current) {
      const stop = stopSoundRef.current;
      stopSoundRef.current = null;
      stop();
    }
  }, []);

  const stopChime = useCallback(() => {
    if (chimeTimerRef.current !== null) {
      window.clearInterval(chimeTimerRef.current);
      chimeTimerRef.current = null;
    }
    stopActiveSound();
  }, [stopActiveSound]);

  useEffect(() => {
    let active = true;
    void usePreferencesStore
      .getState()
      .loadAll()
      .catch(() => {})
      .finally(() => {
        if (active) setSettingsReady(true);
      });
    return () => {
      active = false;
    };
  }, []);

  const needsCustomAudio =
    reminderSettings.sound_preset === "custom" ||
    reminderSettings.strong_sound_preset === "custom";

  useEffect(() => {
    if (!settingsReady) return;
    if (!needsCustomAudio) {
      setCustomDataUrl(null);
      setCustomAudioLoaded(true);
      return;
    }
    if (typeof api.reminderSoundReadDataUrl !== "function") {
      setCustomDataUrl(null);
      setCustomAudioLoaded(true);
      return;
    }
    let active = true;
    setCustomAudioLoaded(false);
    void api
      .reminderSoundReadDataUrl()
      .then((url) => {
        if (active) setCustomDataUrl(url ?? null);
      })
      .catch(() => {
        if (active) setCustomDataUrl(null);
      })
      .finally(() => {
        if (active) setCustomAudioLoaded(true);
      });
    return () => {
      active = false;
    };
  }, [settingsReady, needsCustomAudio, reminderSettings.custom_sound_file]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;

    void onStrongAlert((payload) => {
      if (!active) return;
      receivedLiveEventRef.current = true;
      autoClosedRef.current = false;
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
          autoClosedRef.current = false;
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
  const effectivePreset = isStrong
    ? reminderSettings.strong_sound_preset
    : reminderSettings.sound_preset;
  const effectiveVolume = reminderSettings.sound_volume;
  const waitingForCustomAudio = effectivePreset === "custom" && !customAudioLoaded;

  useEffect(() => {
    if (!alertFireKey || !settingsReady || waitingForCustomAudio) return;
    const playOnce = () => {
      stopActiveSound();
      stopSoundRef.current = playReminderSound(
        effectivePreset,
        effectiveVolume,
        customDataUrl,
      );
    };
    playOnce();
    if (isStrong) {
      chimeTimerRef.current = window.setInterval(playOnce, CHIME_INTERVAL_MS);
    }
    return () => stopChime();
  }, [
    alertFireKey,
    settingsReady,
    waitingForCustomAudio,
    isStrong,
    effectivePreset,
    effectiveVolume,
    customDataUrl,
    stopActiveSound,
    stopChime,
  ]);

  const closeWindow = useCallback(async () => {
    if (!hasTauriRuntime()) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // Ignore teardown errors.
    }
  }, []);

  const autoCloseSec =
    !isStrong &&
    typeof reminderSettings.windows_soft_popup_auto_close_sec === "number" &&
    reminderSettings.windows_soft_popup_auto_close_sec > 0
      ? reminderSettings.windows_soft_popup_auto_close_sec
      : null;
  const totalAutoCloseMs = autoCloseSec !== null ? autoCloseSec * 1000 : null;

  useEffect(() => {
    autoClosedRef.current = false;
    if (!alertFireKey || totalAutoCloseMs === null) {
      setRemainingMs(null);
      return;
    }
    setRemainingMs(totalAutoCloseMs);
  }, [alertFireKey, totalAutoCloseMs]);

  useEffect(() => {
    if (!alertFireKey || totalAutoCloseMs === null || hovered || busy) return;
    const timer = window.setInterval(() => {
      setRemainingMs((prev) => {
        if (prev === null) return null;
        return Math.max(0, prev - AUTO_CLOSE_TICK_MS);
      });
    }, AUTO_CLOSE_TICK_MS);
    return () => window.clearInterval(timer);
  }, [alertFireKey, totalAutoCloseMs, hovered, busy]);

  useEffect(() => {
    if (remainingMs === 0 && totalAutoCloseMs !== null && !autoClosedRef.current) {
      autoClosedRef.current = true;
      stopChime();
      void closeWindow();
    }
  }, [remainingMs, totalAutoCloseMs, stopChime, closeWindow]);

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
        preferences.default_focus_minutes,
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

  const displayTitle = alert
    ? alert.rendered_title?.trim() || alert.title
    : "等待提醒详情...";
  const rawBody = alert?.rendered_body?.trim() ?? "";
  const displayBody = rawBody && rawBody !== displayTitle ? rawBody : "";
  const focusMinutes = preferences.default_focus_minutes || 25;
  const icebreakerMinutes = preferences.default_icebreaker_minutes || 5;
  const snoozePresets =
    preferences.reminder_snooze_presets.length > 0
      ? preferences.reminder_snooze_presets.slice(0, 6)
      : [...FALLBACK_SNOOZE_PRESETS];
  const snoozeGridCols = snoozePresets.length === 4 ? "grid-cols-4" : "grid-cols-3";
  const autoCloseProgress =
    totalAutoCloseMs !== null && remainingMs !== null
      ? Math.max(0, Math.min(1, remainingMs / totalAutoCloseMs))
      : null;

  const borderColor = isStrong
    ? "rgba(239, 68, 68, 0.72)"
    : "color-mix(in srgb, var(--accent) 55%, transparent)";
  const boxShadow = isStrong
    ? "0 18px 48px -10px rgba(239, 68, 68, 0.35), var(--shadow-elevated)"
    : "var(--shadow-elevated)";

  return (
    <motion.div
      data-testid="strong-alert-window"
      data-alert-mode={isStrong ? "strong" : "soft"}
      initial={
        prefersReducedMotion
          ? { opacity: 0 }
          : { opacity: 0, x: 24, y: 10, scale: 0.97 }
      }
      animate={{ opacity: 1, x: 0, y: 0, scale: 1 }}
      transition={prefersReducedMotion ? { duration: 0.12 } : SPRING_SNAPPY}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      className="liquid-glass relative flex h-full w-full flex-col justify-between overflow-hidden p-4"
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
        <h1 className="line-clamp-2 text-[15px] font-bold leading-snug">
          {displayTitle}
        </h1>
        {displayBody && (
          <p
            data-testid="alert-rendered-body"
            className="mt-1 line-clamp-2 text-[12px] leading-snug"
            style={{ color: "var(--text-secondary)" }}
          >
            {displayBody}
          </p>
        )}
        {error && (
          <p role="alert" className="mt-1.5 text-[11px]" style={{ color: "#ef4444" }}>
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
            className="dida-transition flex w-full items-center justify-center gap-1.5 rounded-xl px-2.5 py-2.5 text-[12px] font-semibold text-white disabled:opacity-40"
            style={{ backgroundColor: "var(--accent)" }}
          >
            <Play size={13} className="shrink-0 translate-x-[0.5px]" />
            <span className="truncate">开始专注（{focusMinutes} 分钟）</span>
          </button>
          <button
            type="button"
            disabled={!alert || busy}
            onClick={() => void handleStartIcebreaker()}
            className="dida-transition flex w-full items-center justify-center gap-1.5 rounded-xl border px-2.5 py-2.5 text-[12px] font-semibold hover:brightness-95 disabled:opacity-40"
            style={{
              borderColor: "rgba(245, 158, 11, 0.45)",
              backgroundColor: "rgba(245, 158, 11, 0.14)",
              color: "#d97706",
            }}
          >
            <Flame size={13} className="shrink-0" />
            <span className="truncate">先试 {icebreakerMinutes} 分钟破冰</span>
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
            {preferences.reminder_auto_escalate_on_snooze && (
              <span
                className="text-[10px]"
                style={{ color: "var(--text-tertiary)" }}
              >
                稍后提醒将在下次到点时自动升级为强提醒
              </span>
            )}
          </div>
          <div className={`grid ${snoozeGridCols} gap-1.5`}>
            {snoozePresets.map((minutes) => (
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
            className="dida-transition inline-flex items-center justify-center gap-1.5 rounded-xl px-3 py-2 text-[12px] font-semibold text-white disabled:opacity-40"
            style={{ backgroundColor: "#10b981" }}
          >
            <Check size={14} />
            完成任务
          </button>
          <button
            type="button"
            disabled={!alert || busy}
            onClick={() => void handleDismiss()}
            className="dida-transition rounded-xl border px-3 py-2 text-[12px] font-medium hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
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

      {autoCloseProgress !== null && (
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 h-[3px] overflow-hidden"
          style={{ backgroundColor: "var(--border-subtle)" }}
        >
          <div
            data-testid="soft-auto-close-bar"
            role="progressbar"
            aria-label="轻提醒自动收起倒计时"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(autoCloseProgress * 100)}
            className="h-full w-full"
            style={{
              backgroundColor: "var(--accent)",
              transform: `scaleX(${autoCloseProgress})`,
              transformOrigin: "left center",
              transition: hovered ? "none" : "transform 100ms linear",
            }}
          />
        </div>
      )}
    </motion.div>
  );
}
