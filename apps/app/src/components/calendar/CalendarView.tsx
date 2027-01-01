import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import {
  Bell,
  ChevronLeft,
  ChevronRight,
  Clock,
  MoonStar,
  Sparkles,
  Timer,
  X,
} from "lucide-react";
import {
  api,
  onDataChanged,
  type CalendarRangeData,
  type Priority,
  type ReminderMode,
  type Task,
} from "../../lib/api";
import { useBackHandler } from "../../hooks/useBackHandler";
import { useAppStore, type CalendarMode } from "../../stores/appStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import {
  DeskCalendarFlip,
  resolveMotionProfile,
  SPRING_SNAPPY,
} from "../MotionPrimitives";
import { PriorityPicker } from "../PriorityPicker";
import { HabitStrip } from "./HabitStrip";
import { MonthGrid } from "./MonthGrid";
import { WeekTimeline } from "./WeekTimeline";
import {
  addDays,
  addMonths,
  formatDateStr,
  formatDayShort,
  formatMonthTitle,
  formatTimeHHMM,
  getMonthGridDates,
  getWeekDates,
} from "./layout";

export type { CalendarMode };

type QuickReminderOption = "none" | "soft" | "strong";

interface TimeblockDraft {
  startAt: number;
  endAt: number;
  startDate: string;
  title: string;
  priority: Priority;
  reminder: QuickReminderOption;
  submitting: boolean;
}

const QUICK_REMINDER_OPTIONS: ReadonlyArray<{
  value: QuickReminderOption;
  label: string;
}> = [
  { value: "none", label: "无提醒" },
  { value: "soft", label: "准时轻提醒" },
  { value: "strong", label: "准时强提醒" },
];

export interface CalendarViewProps {
  initialMode?: CalendarMode;
  initialDate?: string;
  refreshSignal?: number;
}

const EMPTY_CALENDAR_DATA: CalendarRangeData = {
  scheduled_items: [],
  all_day_items: [],
  focus_sessions: [],
  habit_strips: {},
};

const MODE_OPTIONS: Array<{ key: CalendarMode; label: string }> = [
  { key: "day", label: "日" },
  { key: "week", label: "周" },
  { key: "month", label: "月" },
];

const MODE_ORDER: Record<CalendarMode, number> = {
  day: 0,
  week: 1,
  month: 2,
};

export function CalendarView({
  initialMode,
  initialDate,
  refreshSignal,
}: CalendarViewProps = {}) {
  const todayDate = useAppStore((s) => s.todayDate);
  const timezone = useAppStore((s) => s.timezone);
  const storeDataVersion = useAppStore((s) => s.dataVersion);
  const selectTask = useAppStore((s) => s.selectTask);
  const animationLevel = usePreferencesStore((s) => s.preferences.animation_level);
  const prefersReducedMotion = Boolean(useReducedMotion());
  const motionProfile = resolveMotionProfile(animationLevel, prefersReducedMotion);
  const effectiveSignal = refreshSignal ?? storeDataVersion;

  const [mode, setMode] = useState<CalendarMode>(
    () =>
      initialMode ??
      usePreferencesStore.getState().preferences.calendar_default_mode ??
      "week",
  );
  const [anchorDate, setAnchorDate] = useState<string>(initialDate ?? todayDate);
  const [flipDirection, setFlipDirection] = useState<-1 | 1>(1);
  const modeRef = useRef<CalendarMode>(mode);
  modeRef.current = mode;

  useEffect(() => {
    if (initialDate) {
      setAnchorDate(initialDate);
    }
    if (initialMode) {
      const prev = modeRef.current;
      if (prev !== initialMode) {
        setFlipDirection(MODE_ORDER[initialMode] < MODE_ORDER[prev] ? -1 : 1);
        if (initialMode !== "month") {
          setSelectedMonthDate(null);
        }
        setMode(initialMode);
      }
    }
  }, [initialDate, initialMode]);

  const [selectedMonthDate, setSelectedMonthDate] = useState<string | null>(null);
  const [showActual, setShowActual] = useState(false);
  const [showHabitStrip, setShowHabitStrip] = useState(false);
  const [showLunar, setShowLunar] = useState<boolean>(
    () => usePreferencesStore.getState().preferences.calendar_show_lunar,
  );
  const [timeblockDraft, setTimeblockDraft] = useState<TimeblockDraft | null>(null);
  const timeblockInputRef = useRef<HTMLInputElement | null>(null);

  useBackHandler(
    timeblockDraft !== null,
    () => setTimeblockDraft(null),
    "calendar-timeblock",
  );

  useEffect(() => {
    if (!timeblockDraft) return;
    timeblockInputRef.current?.focus();
  }, [timeblockDraft?.startAt, timeblockDraft?.endAt, Boolean(timeblockDraft)]);

  const [calendarData, setCalendarData] = useState<CalendarRangeData>(EMPTY_CALENDAR_DATA);
  const [taskList, setTaskList] = useState<Task[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const fetchSeqRef = useRef(0);
  const prevSignalRef = useRef<number>(effectiveSignal);

  const visibleDates = useMemo(() => {
    if (mode === "day") return [anchorDate];
    if (mode === "week") return getWeekDates(anchorDate);
    return getMonthGridDates(anchorDate);
  }, [mode, anchorDate]);

  const rangeFrom = visibleDates[0] ?? anchorDate;
  const rangeTo = visibleDates[visibleDates.length - 1] ?? anchorDate;

  const taskMap = useMemo(() => {
    const map: Record<string, Task> = {};
    for (const task of taskList) {
      map[task.id] = task;
    }
    return map;
  }, [taskList]);

  const loadRange = useCallback(async () => {
    const seq = ++fetchSeqRef.current;
    setLoading(true);
    try {
      const [rangeData, tasks] = await Promise.all([
        api.calendarRange(rangeFrom, rangeTo, timezone),
        api.tasksList({
          include_done: true,
          include_deleted: false,
          timezone,
        }),
      ]);
      if (seq !== fetchSeqRef.current) return;
      setCalendarData(rangeData);
      setTaskList(tasks);
      setError(null);
      setLoading(false);
    } catch (err) {
      if (seq !== fetchSeqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
      setLoading(false);
    }
  }, [rangeFrom, rangeTo, timezone]);

  useEffect(() => {
    void loadRange();
  }, [loadRange]);

  useEffect(() => {
    if (prevSignalRef.current !== effectiveSignal) {
      prevSignalRef.current = effectiveSignal;
      void loadRange();
    }
  }, [effectiveSignal, loadRange]);

  useEffect(() => {
    if (refreshSignal !== undefined) return;
    let active = true;
    let unlisten: (() => void) | undefined;
    void onDataChanged(() => {
      if (active) {
        void loadRange();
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
  }, [refreshSignal, loadRange]);

  const headingLabel = useMemo(() => {
    if (mode === "day") return `${anchorDate.slice(0, 4)}年${formatDayShort(anchorDate)}`;
    if (mode === "week") {
      return `${formatDayShort(rangeFrom)} - ${formatDayShort(rangeTo)}`;
    }
    return formatMonthTitle(anchorDate);
  }, [mode, anchorDate, rangeFrom, rangeTo]);

  const activeMonthSelectedDate =
    mode === "month" &&
    selectedMonthDate &&
    selectedMonthDate >= rangeFrom &&
    selectedMonthDate <= rangeTo
      ? selectedMonthDate
      : null;

  useEffect(() => {
    if (
      selectedMonthDate &&
      (selectedMonthDate < rangeFrom || selectedMonthDate > rangeTo)
    ) {
      setSelectedMonthDate(null);
    }
  }, [selectedMonthDate, rangeFrom, rangeTo]);

  const habitStripDate = useMemo(() => {
    if (activeMonthSelectedDate) return activeMonthSelectedDate;
    if (todayDate >= rangeFrom && todayDate <= rangeTo) return todayDate;
    return anchorDate;
  }, [activeMonthSelectedDate, todayDate, rangeFrom, rangeTo, anchorDate]);

  const habitStripItems = calendarData.habit_strips[habitStripDate] ?? [];

  function handleNavigate(direction: -1 | 1) {
    setFlipDirection(direction);
    if (mode === "day") {
      setAnchorDate((d) => addDays(d, direction));
    } else if (mode === "week") {
      setAnchorDate((d) => addDays(d, direction * 7));
    } else {
      setSelectedMonthDate(null);
      setAnchorDate((d) => addMonths(d, direction));
    }
  }

  function handleJumpToday() {
    setFlipDirection(todayDate < anchorDate ? -1 : 1);
    setAnchorDate(todayDate);
    if (mode === "month") {
      setSelectedMonthDate(todayDate);
    }
  }

  function handleModeChange(next: CalendarMode) {
    setFlipDirection(MODE_ORDER[next] < MODE_ORDER[mode] ? -1 : 1);
    setMode(next);
    if (next !== "month") {
      setSelectedMonthDate(null);
    }
  }

  const handleSelectTask = useCallback(
    (taskId: string) => {
      selectTask(taskId, taskMap[taskId] ?? null);
    },
    [selectTask, taskMap],
  );

  const handleCreateTimeblock = useCallback(
    ({
      startAt,
      endAt,
      startDate,
    }: {
      startAt: number;
      endAt: number;
      startDate: string;
    }) => {
      setTimeblockDraft({
        startAt,
        endAt,
        startDate,
        title: "",
        priority: "none",
        reminder: "none",
        submitting: false,
      });
    },
    [],
  );

  const handleSubmitTimeblockDraft = useCallback(
    async (e?: FormEvent) => {
      e?.preventDefault();
      if (!timeblockDraft || timeblockDraft.submitting) return;
      const cleanTitle = timeblockDraft.title.trim();
      if (!cleanTitle) return;

      const draft = timeblockDraft;
      setTimeblockDraft((prev) => (prev ? { ...prev, submitting: true } : prev));
      try {
        const endDate =
          draft.endAt > draft.startAt
            ? formatDateStr(new Date(draft.endAt - 1))
            : draft.startDate;
        const reminders =
          draft.reminder === "none"
            ? []
            : [{ offset_minutes: 0, mode: draft.reminder as ReminderMode }];
        const created = await api.taskCreate({
          title: cleanTitle,
          is_all_day: false,
          start_date: draft.startDate,
          end_date: endDate,
          start_at: draft.startAt,
          end_at: draft.endAt,
          priority: draft.priority,
          reminders,
          timezone,
        });
        setTaskList((prev) =>
          prev.some((t) => t.id === created.id) ? prev : [...prev, created],
        );
        selectTask(created.id, created);
        useAppStore.getState().bumpDataVersion();
        setTimeblockDraft(null);
        await loadRange();
      } catch (err) {
        setTimeblockDraft((prev) => (prev ? { ...prev, submitting: false } : prev));
        setError(err instanceof Error ? err.message : String(err));
      }
    },
    [timeblockDraft, timezone, selectTask, loadRange],
  );

  const handleMoveOrResizeBlock = useCallback(
    async ({
      taskId,
      occurrenceKey,
      isRecurring,
      newStartAt,
      newEndAt,
      newStartDate,
      newEndDate,
    }: {
      taskId: string;
      occurrenceKey: string;
      isRecurring: boolean;
      newStartAt: number;
      newEndAt: number;
      newStartDate: string;
      newEndDate?: string;
    }) => {
      try {
        if (isRecurring) {
          await api.occurrenceOverride(
            taskId,
            occurrenceKey,
            newStartAt,
            newEndAt,
            newStartDate,
          );
          useAppStore.getState().bumpDataVersion();
          void useAppStore.getState().refreshAll();
        } else {
          const derivedEndDate =
            newEndDate ??
            (newEndAt > newStartAt
              ? formatDateStr(new Date(newEndAt - 1))
              : newStartDate);
          const updated = await api.taskUpdate(taskId, {
            is_all_day: false,
            start_date: newStartDate,
            end_date: derivedEndDate,
            start_at: newStartAt,
            end_at: newEndAt,
          });
          if (updated) {
            useAppStore.getState().syncTaskInStore(updated);
          } else {
            useAppStore.getState().bumpDataVersion();
          }
        }
        await loadRange();
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      }
    },
    [loadRange],
  );

  const handleToggleComplete = useCallback(
    async ({
      taskId,
      occurrenceKey,
      isRecurring,
    }: {
      taskId: string;
      occurrenceKey: string;
      isRecurring: boolean;
      isDone: boolean;
    }) => {
      try {
        if (isRecurring) {
          await api.occurrenceComplete(taskId, occurrenceKey);
          useAppStore.getState().bumpDataVersion();
          void useAppStore.getState().refreshAll();
        } else {
          const completed = await api.taskComplete(taskId);
          if (completed) {
            useAppStore.getState().syncTaskInStore(completed);
          } else {
            useAppStore.getState().bumpDataVersion();
          }
        }
        await loadRange();
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      }
    },
    [loadRange],
  );

  const handleHabitCheckin = useCallback(
    async (habitId: string, date: string, delta: number) => {
      try {
        const updated = await api.habitCheckin(habitId, date, delta);
        setCalendarData((prev) => {
          const current = prev.habit_strips[date] ?? [];
          const exists = current.some((item) => item.habit.id === habitId);
          const nextItems = exists
            ? current.map((item) => (item.habit.id === habitId ? updated : item))
            : [...current, updated];
          return {
            ...prev,
            habit_strips: {
              ...prev.habit_strips,
              [date]: nextItems,
            },
          };
        });
        useAppStore.getState().bumpDataVersion();
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
        throw err;
      }
    },
    [],
  );

  return (
    <section
      data-testid="calendar-view"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col"
      style={{ padding: "var(--density-pad)", gap: "var(--density-gap)" }}
    >
      {/* Toolbar */}
      <header className="flex shrink-0 flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1
            className="text-xl font-semibold tracking-tight"
            style={{ color: "var(--text-primary)" }}
          >
            {headingLabel}
          </h1>

          <div
            className="glass-surface flex items-center gap-0.5 rounded-xl p-0.5"
            style={{ borderRadius: "var(--radius-control)" }}
          >
            <button
              type="button"
              aria-label="上一个周期"
              onClick={() => handleNavigate(-1)}
              className="faro-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-secondary)" }}
            >
              <ChevronLeft size={15} />
            </button>
            <button
              type="button"
              onClick={handleJumpToday}
              className="faro-transition rounded-lg px-2.5 py-1 text-xs font-medium hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-primary)" }}
            >
              今天
            </button>
            <button
              type="button"
              aria-label="下一个周期"
              onClick={() => handleNavigate(1)}
              className="faro-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-secondary)" }}
            >
              <ChevronRight size={15} />
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {/* Planned vs Actual toggle */}
          {mode !== "month" && (
            <button
              type="button"
              aria-pressed={showActual}
              onClick={() => setShowActual((v) => !v)}
              className="faro-transition inline-flex items-center gap-1.5 rounded-xl border px-2.5 py-1.5 text-xs font-medium"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: showActual
                  ? "rgba(16, 185, 129, 0.45)"
                  : "var(--border-subtle)",
                backgroundColor: showActual
                  ? "rgba(16, 185, 129, 0.14)"
                  : "var(--bg-glass)",
                color: showActual ? "#10b981" : "var(--text-secondary)",
              }}
            >
              <Timer size={13} />
              显示实际专注
            </button>
          )}

          {/* Lunar toggle (Month view) */}
          {mode === "month" && (
            <button
              type="button"
              aria-pressed={showLunar}
              onClick={() => setShowLunar((v) => !v)}
              className="faro-transition inline-flex items-center gap-1.5 rounded-xl border px-2.5 py-1.5 text-xs font-medium"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: showLunar ? "var(--accent)" : "var(--border-subtle)",
                backgroundColor: showLunar ? "var(--accent-soft)" : "var(--bg-glass)",
                color: showLunar ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <MoonStar size={13} />
              农历
            </button>
          )}

          {/* Habit Strip toggle */}
          <button
            type="button"
            aria-pressed={showHabitStrip}
            onClick={() => setShowHabitStrip((v) => !v)}
            className="faro-transition inline-flex items-center gap-1.5 rounded-xl border px-2.5 py-1.5 text-xs font-medium"
            style={{
              borderRadius: "var(--radius-control)",
              borderColor: showHabitStrip ? "var(--accent)" : "var(--border-subtle)",
              backgroundColor: showHabitStrip ? "var(--accent-soft)" : "var(--bg-glass)",
              color: showHabitStrip ? "var(--accent)" : "var(--text-secondary)",
            }}
          >
            <Sparkles size={13} />
            习惯打卡条
          </button>

          {/* Day / Week / Month mode switcher */}
          <div
            role="tablist"
            aria-label="日历视图切换"
            className="glass-surface flex items-center gap-0.5 p-0.5"
            style={{ borderRadius: "var(--radius-control)" }}
          >
            {MODE_OPTIONS.map((opt) => {
              const active = mode === opt.key;
              return (
                <button
                  key={opt.key}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => handleModeChange(opt.key)}
                  className="faro-transition relative z-0 rounded-lg px-3 py-1 text-xs font-medium"
                  style={{
                    color: active ? "#fff" : "var(--text-secondary)",
                  }}
                >
                  {active && (
                    <motion.span
                      layoutId="calendar-mode-pill"
                      transition={SPRING_SNAPPY}
                      aria-hidden="true"
                      className="pointer-events-none absolute inset-0 -z-10 rounded-lg"
                      style={{ backgroundColor: "var(--accent)" }}
                    />
                  )}
                  {opt.label}
                </button>
              );
            })}
          </div>
        </div>
      </header>

      {/* Inline error notice */}
      {error && (
        <div
          role="alert"
          className="flex shrink-0 items-center justify-between gap-2 rounded-xl border px-3 py-1.5 text-xs"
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

      {/* Strictly isolated HabitStrip docked OUTSIDE the time-grid */}
      {showHabitStrip && (
        <HabitStrip
          date={habitStripDate}
          items={habitStripItems}
          onCheckin={handleHabitCheckin}
          loading={loading}
        />
      )}

      {/* Main calendar canvas with desk-calendar page flip */}
      <div className="relative min-h-0 flex-1 overflow-hidden">
        <DeskCalendarFlip
          flipKey={`${mode}:${rangeFrom}`}
          direction={flipDirection}
          variant={mode === "month" ? "month" : "day"}
          animationLevel={animationLevel}
          className="h-full w-full"
        >
          {mode === "month" ? (
            <MonthGrid
              anchorDate={anchorDate}
              todayDate={todayDate}
              selectedDate={activeMonthSelectedDate}
              showLunar={showLunar}
              scheduledItems={calendarData.scheduled_items}
              allDayItems={calendarData.all_day_items}
              taskMap={taskMap}
              onSelectDate={setSelectedMonthDate}
              onSelectTask={handleSelectTask}
            />
          ) : (
            <WeekTimeline
              mode={mode}
              dates={visibleDates}
              scheduledItems={calendarData.scheduled_items}
              allDayItems={calendarData.all_day_items}
              focusSessions={calendarData.focus_sessions}
              taskMap={taskMap}
              showActual={showActual}
              todayDate={todayDate}
              onSelectTask={handleSelectTask}
              onCreateTimeblock={handleCreateTimeblock}
              onMoveOrResizeBlock={handleMoveOrResizeBlock}
              onToggleComplete={handleToggleComplete}
            />
          )}
        </DeskCalendarFlip>

        {/* Inline glass popover for creating dragged timeblocks */}
        <AnimatePresence>
          {timeblockDraft && (
            <motion.form
              key="timeblock-create-popover"
              data-testid="timeblock-create-popover"
              role="dialog"
              aria-label="新建时间块"
              onSubmit={(e) => void handleSubmitTimeblockDraft(e)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.stopPropagation();
                  setTimeblockDraft(null);
                }
              }}
              initial={
                motionProfile.effectiveLevel === "minimal"
                  ? { opacity: 0 }
                  : { opacity: 0, y: -8, scale: 0.96 }
              }
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={
                motionProfile.effectiveLevel === "minimal"
                  ? { opacity: 0 }
                  : { opacity: 0, y: -6, scale: 0.97 }
              }
              transition={
                motionProfile.effectiveLevel === "minimal"
                  ? { duration: motionProfile.exitDuration, ease: "easeOut" }
                  : SPRING_SNAPPY
              }
              className="glass-drawer absolute top-12 right-4 z-30 w-80 max-w-[calc(100%-2rem)] rounded-[var(--radius-card)] border p-3.5"
              style={{ borderColor: "var(--border-strong)" }}
            >
              <div className="mb-2.5 flex items-center justify-between gap-2">
                <span
                  className="text-xs font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  新建时间块
                </span>
                <button
                  type="button"
                  aria-label="关闭新建时间块弹窗"
                  onClick={() => setTimeblockDraft(null)}
                  className="faro-transition flex h-6 w-6 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  <X size={13} />
                </button>
              </div>

              <div
                className="mb-2.5 inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[0.6875rem] font-medium tabular-nums"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <Clock size={11} />
                <span>
                  {timeblockDraft.startDate} · {formatTimeHHMM(timeblockDraft.startAt)} –{" "}
                  {formatTimeHHMM(timeblockDraft.endAt)}
                </span>
              </div>

              <input
                ref={timeblockInputRef}
                type="text"
                autoFocus
                value={timeblockDraft.title}
                onChange={(e) =>
                  setTimeblockDraft((prev) =>
                    prev ? { ...prev, title: e.target.value } : prev,
                  )
                }
                placeholder="输入时间块标题，按 Enter 创建..."
                className="mb-2.5 w-full rounded-xl border px-3 py-2 text-xs outline-none focus:border-[var(--accent)]"
                style={{
                  backgroundColor: "var(--bg-elevated)",
                  borderColor: "var(--border-subtle)",
                  color: "var(--text-primary)",
                }}
              />

              <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                <PriorityPicker
                  value={timeblockDraft.priority}
                  onChange={(priority) =>
                    setTimeblockDraft((prev) =>
                      prev ? { ...prev, priority } : prev,
                    )
                  }
                />

                <div
                  role="group"
                  aria-label="提醒设置"
                  className="flex items-center gap-0.5 rounded-lg border p-0.5"
                  style={{
                    backgroundColor: "var(--bg-hover)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  <Bell
                    size={11}
                    className="mx-1 shrink-0"
                    style={{ color: "var(--text-tertiary)" }}
                    aria-hidden="true"
                  />
                  {QUICK_REMINDER_OPTIONS.map((opt) => {
                    const active = timeblockDraft.reminder === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        aria-pressed={active}
                        onClick={() =>
                          setTimeblockDraft((prev) =>
                            prev ? { ...prev, reminder: opt.value } : prev,
                          )
                        }
                        className="faro-transition rounded-md px-1.5 py-0.5 text-[0.6875rem] font-medium"
                        style={{
                          backgroundColor: active
                            ? "var(--accent)"
                            : "transparent",
                          color: active ? "#fff" : "var(--text-secondary)",
                        }}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="flex items-center justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setTimeblockDraft(null)}
                  className="faro-transition rounded-lg px-3 py-1.5 text-xs font-medium hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  取消
                </button>
                <button
                  type="submit"
                  disabled={!timeblockDraft.title.trim() || timeblockDraft.submitting}
                  className="faro-transition rounded-lg px-3 py-1.5 text-xs font-semibold text-white disabled:opacity-45"
                  style={{ backgroundColor: "var(--accent)" }}
                >
                  创建
                </button>
              </div>
            </motion.form>
          )}
        </AnimatePresence>
      </div>
    </section>
  );
}
