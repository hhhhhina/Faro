import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Bell,
  Calendar,
  ChevronDown,
  Clock,
  CornerDownLeft,
  Flag,
  FolderOpen,
  Search,
} from "lucide-react";
import {
  api,
  hasTauriRuntime,
  type List,
  type Priority,
  type QuickCaptureDraft,
} from "../lib/api";
import { detectLocalTimezone, getLocalDateString } from "../stores/appStore";
import { SmoothCollapse } from "../components/MotionPrimitives";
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

/** Extracts inline `#tag` tokens when NLP draft is unavailable or stale. */
function extractInlineTags(raw: string): { cleanTitle: string; tags: string[] } {
  const tags: string[] = [];
  const seen = new Set<string>();
  const cleaned = raw
    .replace(/(?:^|\s)#([^\s#]{1,24})/g, (match, tagName: string) => {
      const normalized = tagName.trim();
      if (normalized && !seen.has(normalized)) {
        seen.add(normalized);
        tags.push(normalized);
      }
      return match.startsWith(" ") ? " " : "";
    })
    .replace(/\s+/g, " ")
    .trim();
  return {
    cleanTitle: cleaned || raw.trim(),
    tags: cleaned ? tags : [],
  };
}

export function QuickCaptureBar() {
  const timezone = useMemo(() => detectLocalTimezone(), []);
  const inputRef = useRef<HTMLInputElement>(null);
  const parseSeqRef = useRef(0);
  const draftSourceRawRef = useRef("");

  const [todayDate, setTodayDate] = useState(() => getLocalDateString());
  const [raw, setRaw] = useState("");
  const [draft, setDraft] = useState<QuickCaptureDraft | null>(null);
  const [lists, setLists] = useState<List[]>([]);
  const [selectedListId, setSelectedListId] = useState("");
  const [dateOverride, setDateOverride] = useState<DateOverride>("none");
  const [priorityOverride, setPriorityOverride] = useState<Priority | null>(null);
  const [reminderOverride, setReminderOverride] = useState<ReminderOverride>("none");
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
    const handleWindowFocus = () => {
      setTodayDate(getLocalDateString());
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
      draftSourceRawRef.current = "";
      setDraft(null);
      setError(null);
      return;
    }

    if (draftSourceRawRef.current !== trimmed) {
      draftSourceRawRef.current = "";
      setDraft(null);
    }

    const seq = ++parseSeqRef.current;
    const timer = window.setTimeout(() => {
      void api
        .quickCaptureParse(trimmed, timezone)
        .then((parsed) => {
          if (seq === parseSeqRef.current) {
            draftSourceRawRef.current = trimmed;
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

  const trimmedRaw = raw.trim();
  const activeDraft =
    draft && draftSourceRawRef.current === trimmedRaw ? draft : null;

  const effectivePriority: Priority =
    priorityOverride ?? activeDraft?.priority ?? "none";

  const hasManualOverride =
    dateOverride !== "none" ||
    priorityOverride !== null ||
    reminderOverride !== "none" ||
    selectedListId !== "";

  function resetAll() {
    parseSeqRef.current += 1;
    draftSourceRawRef.current = "";
    setTodayDate(getLocalDateString());
    setRaw("");
    setDraft(null);
    setDateOverride("none");
    setPriorityOverride(null);
    setReminderOverride("none");
    setSelectedListId("");
    setDetailsOpen(false);
    setError(null);
  }

  function cycleDateOverride() {
    setTodayDate(getLocalDateString());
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
    const submitTodayDate = getLocalDateString();
    setTodayDate(submitTodayDate);
    setSubmitting(true);
    try {
      if (!hasManualOverride) {
        await api.quickCaptureSubmit(trimmed, selectedListId || null, timezone);
      } else {
        const freshDraft =
          draft && draftSourceRawRef.current === trimmed ? draft : null;
        const inlineFallback = freshDraft ? null : extractInlineTags(trimmed);
        const submitPriority: Priority =
          priorityOverride ?? freshDraft?.priority ?? "none";
        const submitTags = freshDraft
          ? freshDraft.tags.length > 0
            ? freshDraft.tags
            : undefined
          : inlineFallback && inlineFallback.tags.length > 0
            ? inlineFallback.tags
            : undefined;

        let startDate: string | null = freshDraft?.start_date ?? null;
        let endDate: string | null =
          freshDraft?.end_date ?? freshDraft?.start_date ?? null;
        let startAt: number | null = freshDraft?.start_at ?? null;
        let endAt: number | null = freshDraft?.end_at ?? null;
        let isAllDay = freshDraft?.is_all_day ?? true;

        if (dateOverride === "clear") {
          startDate = null;
          endDate = null;
          startAt = null;
          endAt = null;
          isAllDay = true;
        } else if (dateOverride === "today" || dateOverride === "tomorrow") {
          const targetDate =
            dateOverride === "today"
              ? submitTodayDate
              : addDays(submitTodayDate, 1);
          if (freshDraft && !freshDraft.is_all_day && freshDraft.start_at !== null) {
            const anchor = freshDraft.start_date ?? submitTodayDate;
            const dayDelta = diffDays(anchor, targetDate);
            startDate = targetDate;
            endDate = targetDate;
            startAt = shiftMsByDaysAndMinutes(freshDraft.start_at, dayDelta, 0);
            endAt =
              freshDraft.end_at !== null
                ? shiftMsByDaysAndMinutes(freshDraft.end_at, dayDelta, 0)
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
          title: freshDraft?.title?.trim() || inlineFallback?.cleanTitle || trimmed,
          start_date: startDate,
          end_date: endDate,
          start_at: startAt,
          end_at: endAt,
          is_all_day: isAllDay,
          timezone,
          priority: submitPriority,
          list_id: selectedListId || null,
          tags: submitTags,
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
    if (!activeDraft?.start_date) return "无日期";
    if (activeDraft.end_date && activeDraft.end_date !== activeDraft.start_date) {
      return `${activeDraft.start_date} ~ ${activeDraft.end_date}`;
    }
    return activeDraft.start_date;
  }, [dateOverride, activeDraft]);

  const dateChipTitle =
    dateOverride === "today"
      ? todayDate
      : dateOverride === "tomorrow"
        ? addDays(todayDate, 1)
        : undefined;

  const timeRangeLabel = useMemo(() => {
    if (dateOverride === "clear") return null;
    if (!activeDraft || activeDraft.is_all_day || activeDraft.start_at === null) {
      return null;
    }
    const start = formatTimeHHMM(activeDraft.start_at);
    if (activeDraft.end_at !== null && activeDraft.end_at > activeDraft.start_at) {
      return `${start}–${formatTimeHHMM(activeDraft.end_at)}`;
    }
    return start;
  }, [dateOverride, activeDraft]);

  const showDateChip =
    dateOverride !== "none" || Boolean(activeDraft?.start_date);
  const showPriorityChip =
    priorityOverride !== null ||
    (activeDraft?.priority !== undefined && activeDraft.priority !== "none");
  const showReminderChip = reminderOverride !== "none";
  const showListChip = selectedListId !== "";
  const selectedListName = useMemo(
    () => lists.find((l) => l.id === selectedListId)?.name ?? "清单",
    [lists, selectedListId],
  );
  const hasParsedChips =
    showDateChip ||
    Boolean(timeRangeLabel) ||
    showPriorityChip ||
    showReminderChip ||
    showListChip ||
    Boolean(activeDraft?.tags.length);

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
      {/* Slim single input + ＋ 细节 + submit */}
      <div className="flex shrink-0 items-center gap-2 px-4 py-3">
        <Search size={17} style={{ color: "var(--accent)" }} className="shrink-0" />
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
          data-testid="quick-capture-more-toggle"
          aria-expanded={detailsOpen}
          onClick={() => setDetailsOpen((prev) => !prev)}
          className="faro-transition inline-flex shrink-0 items-center gap-0.5 rounded-lg px-2 py-1 text-[11px] font-medium hover:bg-black/5 dark:hover:bg-white/10"
          style={{
            backgroundColor: detailsOpen ? "var(--accent-soft)" : "transparent",
            color: detailsOpen ? "var(--accent)" : "var(--text-secondary)",
          }}
        >
          <span>＋ 细节</span>
          <ChevronDown
            size={11}
            className="transition-transform duration-150"
            style={{ transform: detailsOpen ? "rotate(180deg)" : "rotate(0deg)" }}
          />
        </button>
        <button
          type="button"
          aria-label="提交任务"
          disabled={submitting || !raw.trim()}
          onClick={() => void handleSubmit()}
          className="faro-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium text-white disabled:opacity-35"
          style={{ backgroundColor: "var(--accent)" }}
        >
          <CornerDownLeft size={12} />
          添加
        </button>
      </div>

      {/* Inline chips ONLY for parsed or overridden values + collapsible details */}
      <div
        className="flex min-h-0 flex-1 flex-col justify-center gap-1.5 overflow-y-auto border-t px-4 py-1.5 text-[11px]"
        style={{
          borderColor: "var(--border-subtle)",
          backgroundColor: "var(--bg-hover)",
        }}
      >
        {error ? (
          <span role="alert" style={{ color: "#ef4444" }}>
            {error}
          </span>
        ) : hasParsedChips && !detailsOpen ? (
          <div className="flex flex-wrap items-center gap-1.5">
            {showDateChip && (
              <button
                type="button"
                aria-label="切换快添日期"
                title={dateChipTitle}
                onClick={cycleDateOverride}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium tabular-nums hover:brightness-95"
                style={{
                  backgroundColor:
                    dateOverride === "clear" ? "var(--bg-elevated)" : "var(--accent-soft)",
                  color:
                    dateOverride === "clear" ? "var(--text-secondary)" : "var(--accent)",
                }}
              >
                <Calendar size={10} />
                {dateLabel}
              </button>
            )}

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

            {showPriorityChip && (
              <button
                type="button"
                aria-label="切换快添优先级"
                onClick={cyclePriorityOverride}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium hover:brightness-95"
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
            )}

            {showReminderChip && (
              <button
                type="button"
                aria-label="切换快添提醒"
                onClick={cycleReminderOverride}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium hover:brightness-95"
                style={{
                  backgroundColor:
                    reminderOverride === "strong"
                      ? "rgba(239, 68, 68, 0.14)"
                      : "var(--accent-soft)",
                  color:
                    reminderOverride === "strong" ? "#ef4444" : "var(--accent)",
                }}
              >
                <Bell size={10} />
                {REMINDER_OVERRIDE_LABEL[reminderOverride]}
              </button>
            )}

            {showListChip && (
              <button
                type="button"
                onClick={() => setDetailsOpen(true)}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-primary)",
                }}
              >
                <FolderOpen size={10} />
                {selectedListName}
              </button>
            )}

            {activeDraft?.tags.map((tag) => (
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
          </div>
        ) : !detailsOpen ? (
          <div className="flex items-center justify-between gap-2">
            <span style={{ color: "var(--text-tertiary)" }}>
              支持自然语言识别日期、时间段、优先级与 #标签
            </span>
            <span className="shrink-0 text-[10px]" style={{ color: "var(--text-tertiary)" }}>
              Enter 创建 · Esc 隐藏
            </span>
          </div>
        ) : null}

        <SmoothCollapse open={detailsOpen}>
          <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
            <button
              type="button"
              aria-label="切换快添日期"
              title={dateChipTitle}
              onClick={cycleDateOverride}
              className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium tabular-nums hover:brightness-95"
              style={{
                backgroundColor:
                  showDateChip && dateOverride !== "clear"
                    ? "var(--accent-soft)"
                    : "var(--bg-elevated)",
                color:
                  showDateChip && dateOverride !== "clear"
                    ? "var(--accent)"
                    : "var(--text-secondary)",
                border:
                  showDateChip && dateOverride !== "clear"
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
              className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium hover:brightness-95"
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
              className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium hover:brightness-95"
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
              className="control-surface max-w-[118px] truncate rounded-full px-2 py-0.5 text-[11px]"
            >
              <option value="">无清单</option>
              {lists.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>

            {activeDraft?.tags.map((tag) => (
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
          </div>
        </SmoothCollapse>
      </div>
    </div>
  );
}
