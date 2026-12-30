import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Bell, Calendar, Clock, CornerDownLeft, Flag, Search } from "lucide-react";
import {
  api,
  hasTauriRuntime,
  type List,
  type Priority,
  type QuickCaptureDraft,
} from "../lib/api";
import { detectLocalTimezone, getLocalDateString } from "../stores/appStore";
import { PRIORITY_COLOR, PRIORITY_LABEL } from "../components/PriorityPicker";
import {
  addDays,
  diffDays,
  formatTimeHHMM,
  shiftMsByDaysAndMinutes,
} from "../components/calendar/layout";

const PARSE_DEBOUNCE_MS = 140;

type DateOverride = "none" | "today" | "tomorrow" | "clear";
type ReminderOverride = "none" | "soft" | "strong";

const DATE_OVERRIDE_CYCLE: ReadonlyArray<DateOverride> = [
  "none",
  "today",
  "tomorrow",
  "clear",
];

const PRIORITY_CYCLE: ReadonlyArray<Priority> = ["none", "low", "medium", "high"];

const REMINDER_OVERRIDE_CYCLE: ReadonlyArray<ReminderOverride> = [
  "none",
  "soft",
  "strong",
];

const REMINDER_OVERRIDE_LABEL: Record<ReminderOverride, string> = {
  none: "无提醒",
  soft: "轻提醒",
  strong: "强提醒",
};

export function QuickCaptureBar() {
  const timezone = useMemo(() => detectLocalTimezone(), []);
  const todayDate = useMemo(() => getLocalDateString(), []);
  const inputRef = useRef<HTMLInputElement>(null);
  const parseSeqRef = useRef(0);

  const [raw, setRaw] = useState("");
  const [draft, setDraft] = useState<QuickCaptureDraft | null>(null);
  const [lists, setLists] = useState<List[]>([]);
  const [selectedListId, setSelectedListId] = useState("");
  const [dateOverride, setDateOverride] = useState<DateOverride>("none");
  const [priorityOverride, setPriorityOverride] = useState<Priority | null>(null);
  const [reminderOverride, setReminderOverride] = useState<ReminderOverride>("none");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
    const handleWindowFocus = () => {
      inputRef.current?.focus();
    };
    window.addEventListener("focus", handleWindowFocus);
    return () => window.removeEventListener("focus", handleWindowFocus);
  }, []);

  useEffect(() => {
    if (typeof api.listsAll !== "function") return;
    let cancelled = false;
    void api
      .listsAll()
      .then((tree) => {
        if (!cancelled && tree?.lists) {
          setLists(tree.lists);
        }
      })
      .catch(() => {
        // List loading stays non-blocking inside the floating quick-capture bar.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const trimmed = raw.trim();
    if (!trimmed) {
      parseSeqRef.current += 1;
      setDraft(null);
      setError(null);
      return;
    }

    const seq = ++parseSeqRef.current;
    const timer = window.setTimeout(() => {
      void api
        .quickCaptureParse(trimmed, timezone)
        .then((parsed) => {
          if (seq === parseSeqRef.current) {
            setDraft(parsed);
            setError(null);
          }
        })
        .catch((err) => {
          if (seq === parseSeqRef.current) {
            setError(err instanceof Error ? err.message : String(err));
          }
        });
    }, PARSE_DEBOUNCE_MS);

    return () => window.clearTimeout(timer);
  }, [raw, timezone]);

  const effectivePriority: Priority = priorityOverride ?? draft?.priority ?? "none";

  const hasManualOverride =
    dateOverride !== "none" ||
    priorityOverride !== null ||
    reminderOverride !== "none" ||
    selectedListId !== "";

  function resetAll() {
    parseSeqRef.current += 1;
    setRaw("");
    setDraft(null);
    setDateOverride("none");
    setPriorityOverride(null);
    setReminderOverride("none");
    setSelectedListId("");
    setError(null);
  }

  function cycleDateOverride() {
    setDateOverride((prev) => {
      const idx = DATE_OVERRIDE_CYCLE.indexOf(prev);
      return DATE_OVERRIDE_CYCLE[(idx + 1) % DATE_OVERRIDE_CYCLE.length];
    });
  }

  function cyclePriorityOverride() {
    const idx = PRIORITY_CYCLE.indexOf(effectivePriority);
    setPriorityOverride(PRIORITY_CYCLE[(idx + 1) % PRIORITY_CYCLE.length]);
  }

  function cycleReminderOverride() {
    setReminderOverride((prev) => {
      const idx = REMINDER_OVERRIDE_CYCLE.indexOf(prev);
      return REMINDER_OVERRIDE_CYCLE[(idx + 1) % REMINDER_OVERRIDE_CYCLE.length];
    });
  }

  async function hideWindow() {
    if (!hasTauriRuntime()) return;
    try {
      await getCurrentWindow().hide();
    } catch {
      // Ignore hide errors during teardown.
    }
  }

  async function handleSubmit() {
    const trimmed = raw.trim();
    if (!trimmed || submitting) return;
    setSubmitting(true);
    try {
      if (!hasManualOverride) {
        await api.quickCaptureSubmit(trimmed, selectedListId || null, timezone);
      } else {
        let startDate: string | null = draft?.start_date ?? null;
        let endDate: string | null = draft?.end_date ?? draft?.start_date ?? null;
        let startAt: number | null = draft?.start_at ?? null;
        let endAt: number | null = draft?.end_at ?? null;
        let isAllDay = draft?.is_all_day ?? true;

        if (dateOverride === "clear") {
          startDate = null;
          endDate = null;
          startAt = null;
          endAt = null;
          isAllDay = true;
        } else if (dateOverride === "today" || dateOverride === "tomorrow") {
          const targetDate =
            dateOverride === "today" ? todayDate : addDays(todayDate, 1);
          if (draft && !draft.is_all_day && draft.start_at !== null) {
            const anchor = draft.start_date ?? todayDate;
            const dayDelta = diffDays(anchor, targetDate);
            startDate = targetDate;
            endDate = targetDate;
            startAt = shiftMsByDaysAndMinutes(draft.start_at, dayDelta, 0);
            endAt =
              draft.end_at !== null
                ? shiftMsByDaysAndMinutes(draft.end_at, dayDelta, 0)
                : null;
            isAllDay = false;
          } else {
            startDate = targetDate;
            endDate = targetDate;
            startAt = null;
            endAt = null;
            isAllDay = true;
          }
        }

        await api.taskCreate({
          title: draft?.title?.trim() || trimmed,
          start_date: startDate,
          end_date: endDate,
          start_at: startAt,
          end_at: endAt,
          is_all_day: isAllDay,
          timezone,
          priority: effectivePriority,
          list_id: selectedListId || null,
          tags: draft?.tags && draft.tags.length > 0 ? draft.tags : undefined,
          reminders:
            reminderOverride !== "none"
              ? [{ offset_minutes: 0, mode: reminderOverride }]
              : undefined,
        });
      }

      resetAll();
      await hideWindow();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  function handleKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Enter") {
      e.preventDefault();
      void handleSubmit();
    } else if (e.key === "Escape") {
      e.preventDefault();
      void hideWindow();
    }
  }

  const dateLabel = useMemo(() => {
    if (dateOverride === "today") return "今天";
    if (dateOverride === "tomorrow") return "明天";
    if (dateOverride === "clear") return "无日期";
    if (!draft?.start_date) return "无日期";
    if (draft.end_date && draft.end_date !== draft.start_date) {
      return `${draft.start_date} ~ ${draft.end_date}`;
    }
    return draft.start_date;
  }, [dateOverride, draft]);

  const timeRangeLabel = useMemo(() => {
    if (dateOverride === "clear") return null;
    if (!draft || draft.is_all_day || draft.start_at === null) return null;
    const start = formatTimeHHMM(draft.start_at);
    if (draft.end_at !== null && draft.end_at > draft.start_at) {
      return `${start}–${formatTimeHHMM(draft.end_at)}`;
    }
    return start;
  }, [dateOverride, draft]);

  const hasDateActive =
    dateOverride === "today" ||
    dateOverride === "tomorrow" ||
    (dateOverride === "none" && Boolean(draft?.start_date));

  const showInteractiveStrip = raw.trim().length > 0;

  return (
    <div
      data-testid="quick-capture-bar"
      className="flex h-full w-full flex-col overflow-hidden"
      style={{
        borderRadius: "var(--radius-card)",
        border: "1px solid var(--border-strong)",
        backgroundColor: "var(--bg-glass-strong)",
        backdropFilter: "blur(calc(var(--blur-radius) + 6px)) saturate(155%)",
        WebkitBackdropFilter: "blur(calc(var(--blur-radius) + 6px)) saturate(155%)",
        boxShadow: "var(--shadow-elevated)",
        color: "var(--text-primary)",
      }}
    >
      <div className="flex shrink-0 items-center gap-2.5 px-4 py-3">
        <Search size={18} style={{ color: "var(--accent)" }} className="shrink-0" />
        <input
          ref={inputRef}
          type="text"
          aria-label="快速添加任务"
          value={raw}
          disabled={submitting}
          onChange={(e) => setRaw(e.target.value)}
          onKeyDown={handleKeyDown}
          placeholder="输入待办（例如：明天 15:00-16:00 开会 !高 #工作）"
          className="min-w-0 flex-1 bg-transparent text-sm font-medium outline-none"
          style={{ color: "var(--text-primary)" }}
        />
        <button
          type="button"
          aria-label="提交任务"
          disabled={submitting || !raw.trim()}
          onClick={() => void handleSubmit()}
          className="dida-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium text-white disabled:opacity-35"
          style={{ backgroundColor: "var(--accent)" }}
        >
          <CornerDownLeft size={12} />
          添加
        </button>
      </div>

      <div
        className="flex min-h-0 flex-1 items-center justify-between gap-2 border-t px-4 py-2 text-[11px]"
        style={{
          borderColor: "var(--border-subtle)",
          backgroundColor: "var(--bg-hover)",
        }}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          {error ? (
            <span role="alert" style={{ color: "#ef4444" }}>
              {error}
            </span>
          ) : showInteractiveStrip ? (
            <>
              <button
                type="button"
                aria-label="切换快添日期"
                onClick={cycleDateOverride}
                className="dida-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium tabular-nums hover:brightness-95"
                style={{
                  backgroundColor: hasDateActive
                    ? "var(--accent-soft)"
                    : "var(--bg-elevated)",
                  color: hasDateActive ? "var(--accent)" : "var(--text-secondary)",
                  border: hasDateActive
                    ? "1px solid transparent"
                    : "1px solid var(--border-subtle)",
                }}
              >
                <Calendar size={10} />
                {dateLabel}
              </button>

              {timeRangeLabel && (
                <span
                  className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium tabular-nums"
                  style={{
                    backgroundColor: "rgba(16, 185, 129, 0.14)",
                    color: "#059669",
                  }}
                >
                  <Clock size={10} />
                  {timeRangeLabel}
                </span>
              )}

              <button
                type="button"
                aria-label="切换快添优先级"
                onClick={cyclePriorityOverride}
                className="dida-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--bg-elevated)",
                  color:
                    effectivePriority === "none"
                      ? "var(--text-secondary)"
                      : PRIORITY_COLOR[effectivePriority],
                  border:
                    effectivePriority === "none"
                      ? "1px solid var(--border-subtle)"
                      : `1px solid ${PRIORITY_COLOR[effectivePriority]}`,
                }}
              >
                <Flag
                  size={10}
                  fill={effectivePriority === "none" ? "none" : "currentColor"}
                />
                {effectivePriority === "none"
                  ? "无优先级"
                  : `${PRIORITY_LABEL[effectivePriority]}优先级`}
              </button>

              <button
                type="button"
                aria-label="切换快添提醒"
                onClick={cycleReminderOverride}
                className="dida-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium hover:brightness-95"
                style={{
                  backgroundColor:
                    reminderOverride === "strong"
                      ? "rgba(239, 68, 68, 0.14)"
                      : reminderOverride === "soft"
                        ? "var(--accent-soft)"
                        : "var(--bg-elevated)",
                  color:
                    reminderOverride === "strong"
                      ? "#ef4444"
                      : reminderOverride === "soft"
                        ? "var(--accent)"
                        : "var(--text-secondary)",
                  border:
                    reminderOverride === "none"
                      ? "1px solid var(--border-subtle)"
                      : "1px solid transparent",
                }}
              >
                <Bell size={10} />
                {REMINDER_OVERRIDE_LABEL[reminderOverride]}
              </button>

              <select
                aria-label="快添所属清单"
                value={selectedListId}
                onChange={(e) => setSelectedListId(e.target.value)}
                className="control-surface max-w-[108px] truncate rounded-full px-2 py-0.5 text-[11px]"
              >
                <option value="">无清单</option>
                {lists.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.name}
                  </option>
                ))}
              </select>

              {draft?.tags.map((tag) => (
                <span
                  key={tag}
                  className="inline-flex items-center gap-0.5 rounded-full px-2 py-0.5 font-medium"
                  style={{
                    backgroundColor: "var(--bg-elevated)",
                    color: "var(--text-secondary)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  #{tag}
                </span>
              ))}
            </>
          ) : (
            <span style={{ color: "var(--text-tertiary)" }}>
              支持自然语言识别日期、时间段、优先级与 #标签
            </span>
          )}
        </div>

        <span className="shrink-0 text-[10px]" style={{ color: "var(--text-tertiary)" }}>
          Enter 创建 · Esc 隐藏
        </span>
      </div>
    </div>
  );
}
