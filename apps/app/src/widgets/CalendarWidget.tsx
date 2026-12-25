import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Calendar as CalendarIcon, ChevronLeft, ChevronRight } from "lucide-react";
import {
  api,
  onDataChanged,
  type CalendarRangeData,
  type Priority,
  type Task,
} from "../lib/api";
import { detectLocalTimezone, getLocalDateString } from "../stores/appStore";
import { AnimatedCheckbox } from "../components/MotionPrimitives";
import { PRIORITY_COLOR } from "../components/PriorityPicker";
import {
  addDays,
  addMonths,
  formatDayShort,
  formatMonthTitle,
  formatTimeHHMM,
  getDayBoundsMs,
  getMonthGridDates,
  getSpanPositionForDate,
  getWeekDates,
  getWeekdayShort,
} from "../components/calendar/layout";
import { WidgetShell } from "./WidgetShell";

const WEEK_HEADER = ["一", "二", "三", "四", "五", "六", "日"];

interface MiniDayItem {
  key: string;
  taskId: string;
  occurrenceKey: string;
  title: string;
  isDone: boolean;
  priority: Priority;
  timeLabel: string | null;
  isRecurring: boolean;
}

export function CalendarWidget() {
  const todayDate = getLocalDateString();
  const timezone = useMemo(() => detectLocalTimezone(), []);

  const [mode, setMode] = useState<"month" | "week">("month");
  const [anchorDate, setAnchorDate] = useState(todayDate);
  const [selectedDate, setSelectedDate] = useState(todayDate);
  const [rangeData, setRangeData] = useState<CalendarRangeData>({
    scheduled_items: [],
    all_day_items: [],
    focus_sessions: [],
    habit_strips: {},
  });
  const [taskMap, setTaskMap] = useState<Record<string, Task>>({});
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const seqRef = useRef(0);

  const visibleDates = useMemo(
    () => (mode === "month" ? getMonthGridDates(anchorDate) : getWeekDates(anchorDate)),
    [mode, anchorDate],
  );
  const rangeFrom = visibleDates[0] ?? todayDate;
  const rangeTo = visibleDates[visibleDates.length - 1] ?? todayDate;

  const loadData = useCallback(async () => {
    const seq = ++seqRef.current;
    setLoading(true);
    try {
      const [cal, tasks] = await Promise.all([
        api.calendarRange(rangeFrom, rangeTo, timezone),
        api.tasksList({ include_done: true, include_deleted: false, timezone }),
      ]);
      if (seq !== seqRef.current) return;
      const map: Record<string, Task> = {};
      for (const t of tasks) map[t.id] = t;
      setRangeData(cal);
      setTaskMap(map);
      setError(null);
    } catch (err) {
      if (seq !== seqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      if (seq === seqRef.current) setLoading(false);
    }
  }, [rangeFrom, rangeTo, timezone]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void onDataChanged(() => {
      if (active) void loadData();
    })
      .then((fn) => {
        if (!active) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      active = false;
      unlisten?.();
    };
  }, [loadData]);

  const itemsByDate = useMemo(() => {
    const map: Record<string, MiniDayItem[]> = {};
    for (const dateStr of visibleDates) {
      const { dayStartMs, dayEndMs } = getDayBoundsMs(dateStr);
      const list: MiniDayItem[] = [];
      const seen = new Set<string>();

      for (const occ of rangeData.all_day_items) {
        const task = taskMap[occ.task_id];
        if (!getSpanPositionForDate(occ, task, dateStr)) continue;
        const key = `all-${occ.task_id}-${occ.occurrence_key}`;
        if (seen.has(key)) continue;
        seen.add(key);
        list.push({
          key,
          taskId: occ.task_id,
          occurrenceKey: occ.occurrence_key,
          title: task?.title ?? "全天任务",
          isDone: occ.status === "done",
          priority: task?.priority ?? "none",
          timeLabel: null,
          isRecurring: Boolean(task?.recurrence_rule_json),
        });
      }

      for (const occ of rangeData.scheduled_items) {
        if (occ.start_at === null) continue;
        const rawEnd =
          occ.end_at !== null && occ.end_at > occ.start_at
            ? occ.end_at
            : occ.start_at + 30 * 60_000;
        if (!(occ.start_at < dayEndMs && rawEnd > dayStartMs)) continue;
        const task = taskMap[occ.task_id];
        const key = `timed-${occ.task_id}-${occ.occurrence_key}`;
        if (seen.has(key)) continue;
        seen.add(key);
        list.push({
          key,
          taskId: occ.task_id,
          occurrenceKey: occ.occurrence_key,
          title: task?.title ?? "日程任务",
          isDone: occ.status === "done",
          priority: task?.priority ?? "none",
          timeLabel: formatTimeHHMM(Math.max(occ.start_at, dayStartMs)),
          isRecurring: Boolean(task?.recurrence_rule_json),
        });
      }

      list.sort((a, b) => (a.timeLabel ?? "").localeCompare(b.timeLabel ?? ""));
      map[dateStr] = list;
    }
    return map;
  }, [visibleDates, rangeData, taskMap]);

  const monthPrefix = anchorDate.slice(0, 7);
  const selectedItems = itemsByDate[selectedDate] ?? [];

  function handlePrev() {
    setAnchorDate((prev) => (mode === "month" ? addMonths(prev, -1) : addDays(prev, -7)));
  }

  function handleNext() {
    setAnchorDate((prev) => (mode === "month" ? addMonths(prev, 1) : addDays(prev, 7)));
  }

  function handleToday() {
    setAnchorDate(todayDate);
    setSelectedDate(todayDate);
  }

  async function handleComplete(item: MiniDayItem) {
    if (item.isDone) return;
    try {
      if (item.isRecurring) {
        await api.occurrenceComplete(item.taskId, item.occurrenceKey, Date.now(), timezone);
      } else {
        await api.taskComplete(item.taskId);
      }
      await loadData();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  return (
    <WidgetShell
      kind="calendar"
      title="日历"
      icon={<CalendarIcon size={14} />}
      onRefresh={() => void loadData()}
      refreshing={loading}
      bodyClassName="flex flex-col"
      headerExtra={
        <div
          className="mr-1 flex items-center rounded-md p-0.5 text-[10px]"
          style={{ backgroundColor: "var(--bg-hover)" }}
        >
          <button
            type="button"
            onClick={() => setMode("month")}
            className="dida-transition rounded px-1.5 py-0.5 font-medium"
            style={{
              backgroundColor: mode === "month" ? "var(--accent)" : "transparent",
              color: mode === "month" ? "#fff" : "var(--text-secondary)",
            }}
          >
            月
          </button>
          <button
            type="button"
            onClick={() => setMode("week")}
            className="dida-transition rounded px-1.5 py-0.5 font-medium"
            style={{
              backgroundColor: mode === "week" ? "var(--accent)" : "transparent",
              color: mode === "week" ? "#fff" : "var(--text-secondary)",
            }}
          >
            周
          </button>
        </div>
      }
    >
      {/* Navigation bar */}
      <div
        className="flex shrink-0 items-center justify-between border-b px-3 py-1.5"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <span className="text-xs font-semibold">{formatMonthTitle(anchorDate)}</span>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            aria-label="上一周期"
            onClick={handlePrev}
            className="dida-transition flex h-6 w-6 items-center justify-center rounded hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <ChevronLeft size={13} />
          </button>
          <button
            type="button"
            onClick={handleToday}
            className="dida-transition rounded px-1.5 py-0.5 text-[10px] font-medium hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--accent)" }}
          >
            今天
          </button>
          <button
            type="button"
            aria-label="下一周期"
            onClick={handleNext}
            className="dida-transition flex h-6 w-6 items-center justify-center rounded hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <ChevronRight size={13} />
          </button>
        </div>
      </div>

      {/* Month grid or Week strip */}
      {mode === "month" ? (
        <div data-testid="widget-calendar-month" className="shrink-0 px-2 py-1.5">
          <div
            className="mb-1 grid grid-cols-7 text-center text-[10px] font-medium"
            style={{ color: "var(--text-tertiary)" }}
          >
            {WEEK_HEADER.map((label) => (
              <div key={label}>{label}</div>
            ))}
          </div>
          <div className="grid grid-cols-7 gap-y-0.5">
            {visibleDates.map((dateStr) => {
              const inMonth = dateStr.startsWith(monthPrefix);
              const isToday = dateStr === todayDate;
              const isSelected = dateStr === selectedDate;
              const dayItems = itemsByDate[dateStr] ?? [];
              const dots = dayItems.slice(0, 3);
              const dayNum = Number(dateStr.slice(8));
              return (
                <button
                  key={dateStr}
                  type="button"
                  onClick={() => setSelectedDate(dateStr)}
                  className="dida-transition flex flex-col items-center justify-center rounded-lg py-1"
                  style={{
                    backgroundColor: isSelected
                      ? "var(--accent)"
                      : isToday
                        ? "var(--accent-soft)"
                        : "transparent",
                    color: isSelected
                      ? "#fff"
                      : isToday
                        ? "var(--accent)"
                        : "var(--text-primary)",
                    opacity: inMonth ? 1 : 0.4,
                  }}
                >
                  <span className="text-[11px] font-medium tabular-nums">{dayNum}</span>
                  <div className="mt-0.5 flex h-1.5 items-center gap-0.5">
                    {dots.map((item) => (
                      <span
                        key={item.key}
                        className="h-1 w-1 rounded-full"
                        style={{
                          backgroundColor: isSelected
                            ? "rgba(255,255,255,0.9)"
                            : PRIORITY_COLOR[item.priority] === "var(--p-none)"
                              ? "var(--accent)"
                              : PRIORITY_COLOR[item.priority],
                        }}
                      />
                    ))}
                  </div>
                </button>
              );
            })}
          </div>
        </div>
      ) : (
        <div
          data-testid="widget-calendar-week"
          className="grid shrink-0 grid-cols-7 gap-1 px-2 py-2"
        >
          {visibleDates.map((dateStr) => {
            const isToday = dateStr === todayDate;
            const isSelected = dateStr === selectedDate;
            const count = (itemsByDate[dateStr] ?? []).length;
            const dayNum = Number(dateStr.slice(8));
            return (
              <button
                key={dateStr}
                type="button"
                onClick={() => setSelectedDate(dateStr)}
                className="dida-transition flex flex-col items-center gap-0.5 rounded-xl border py-2"
                style={{
                  borderColor: isSelected ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: isSelected
                    ? "var(--accent)"
                    : isToday
                      ? "var(--accent-soft)"
                      : "var(--bg-elevated)",
                  color: isSelected
                    ? "#fff"
                    : isToday
                      ? "var(--accent)"
                      : "var(--text-primary)",
                }}
              >
                <span className="text-[10px] opacity-80">{getWeekdayShort(dateStr)}</span>
                <span className="text-xs font-semibold tabular-nums">{dayNum}</span>
                <span className="h-1.5 text-[9px] tabular-nums opacity-80">
                  {count > 0 ? `${count}项` : ""}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {/* Selected-day mini list */}
      <div
        className="flex min-h-0 flex-1 flex-col border-t"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <div
          className="flex shrink-0 items-center justify-between px-3 py-1.5 text-[11px]"
          style={{ color: "var(--text-secondary)" }}
        >
          <span className="font-medium">
            {formatDayShort(selectedDate)} · 周{getWeekdayShort(selectedDate)}
          </span>
          <span className="tabular-nums">{selectedItems.length} 项</span>
        </div>

        {error && (
          <div
            role="alert"
            className="mx-2.5 mb-1 rounded-lg px-2 py-1 text-[10px]"
            style={{ backgroundColor: "rgba(239,68,68,0.12)", color: "#ef4444" }}
          >
            {error}
          </div>
        )}

        <div className="custom-scrollbar min-h-0 flex-1 overflow-y-auto px-2 pb-2">
          {selectedItems.length === 0 ? (
            <div
              className="py-4 text-center text-[11px]"
              style={{ color: "var(--text-tertiary)" }}
            >
              当日暂无日程
            </div>
          ) : (
            <ul className="space-y-1">
              {selectedItems.map((item) => (
                <li
                  key={item.key}
                  className="flex items-center gap-2 rounded-lg px-2 py-1 hover:bg-black/5 dark:hover:bg-white/5"
                >
                  <AnimatedCheckbox
                    size="sm"
                    checked={item.isDone}
                    disabled={item.isDone}
                    color={PRIORITY_COLOR[item.priority]}
                    ariaLabel={`完成 ${item.title}`}
                    onToggle={() => void handleComplete(item)}
                  />
                  <span
                    className={`min-w-0 flex-1 truncate text-xs ${item.isDone ? "line-through opacity-55" : ""}`}
                  >
                    {item.title}
                  </span>
                  {item.timeLabel && (
                    <span
                      className="shrink-0 text-[10px] tabular-nums"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      {item.timeLabel}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
    </WidgetShell>
  );
}
