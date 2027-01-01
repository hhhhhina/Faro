import { useMemo } from "react";
import { Check, Clock, X } from "lucide-react";
import type { Priority, ProjectedOccurrence, Task } from "../../lib/api";
import {
  formatTimeHHMM,
  getDayBoundsMs,
  getLunarSubtitle,
  getMonthGridDates,
  getSpanPositionForDate,
  type SpanPosition,
} from "./layout";

const WEEK_HEADER = ["一", "二", "三", "四", "五", "六", "日"];

const PRIORITY_DOT: Record<Priority, string> = {
  high: "var(--p-high)",
  medium: "var(--p-medium)",
  low: "var(--p-low)",
  none: "var(--accent)",
};

const PRIORITY_TINT: Record<Priority, string> = {
  high: "rgba(239, 68, 68, 0.13)",
  medium: "rgba(245, 158, 11, 0.14)",
  low: "rgba(59, 130, 246, 0.13)",
  none: "var(--accent-soft)",
};

interface DayDisplayItem {
  key: string;
  taskId: string;
  title: string;
  isAllDay: boolean;
  isDone: boolean;
  priority: Priority;
  timeLabel: string | null;
  spanPos: SpanPosition;
}

export interface MonthGridProps {
  anchorDate: string;
  todayDate: string;
  selectedDate: string | null;
  showLunar: boolean;
  scheduledItems: ProjectedOccurrence[];
  allDayItems: ProjectedOccurrence[];
  taskMap: Record<string, Task>;
  onSelectDate: (date: string | null) => void;
  onSelectTask: (taskId: string) => void;
}

export function MonthGrid({
  anchorDate,
  todayDate,
  selectedDate,
  showLunar,
  scheduledItems,
  allDayItems,
  taskMap,
  onSelectDate,
  onSelectTask,
}: MonthGridProps) {
  const monthPrefix = anchorDate.slice(0, 7);
  const cells = useMemo(() => getMonthGridDates(anchorDate), [anchorDate]);
  const weekCount = cells.length / 7;

  const itemsByDate = useMemo(() => {
    const map: Record<string, DayDisplayItem[]> = {};
    for (const dateStr of cells) {
      const { dayStartMs, dayEndMs } = getDayBoundsMs(dateStr);
      const dayItems: DayDisplayItem[] = [];
      const seenKeys = new Set<string>();

      for (const occ of allDayItems) {
        const task = taskMap[occ.task_id];
        const spanPos = getSpanPositionForDate(occ, task, dateStr);
        if (!spanPos) continue;
        const key = `all-${occ.task_id}-${occ.occurrence_key}`;
        if (seenKeys.has(key)) continue;
        seenKeys.add(key);
        dayItems.push({
          key,
          taskId: occ.task_id,
          title: task?.title ?? "全天任务",
          isAllDay: true,
          isDone: occ.status === "done",
          priority: task?.priority ?? "none",
          timeLabel: null,
          spanPos,
        });
      }

      for (const occ of scheduledItems) {
        if (occ.start_at === null) continue;
        const rawEnd =
          occ.end_at !== null && occ.end_at > occ.start_at
            ? occ.end_at
            : occ.start_at + 30 * 60_000;
        if (!(occ.start_at < dayEndMs && rawEnd > dayStartMs)) continue;
        const task = taskMap[occ.task_id];
        const key = `timed-${occ.task_id}-${occ.occurrence_key}`;
        if (seenKeys.has(key)) continue;
        seenKeys.add(key);
        const spansMultipleDays = occ.start_at < dayStartMs || rawEnd > dayEndMs;
        let spanPos: SpanPosition = "single";
        if (spansMultipleDays) {
          if (occ.start_at >= dayStartMs) spanPos = "start";
          else if (rawEnd <= dayEndMs) spanPos = "end";
          else spanPos = "middle";
        }
        dayItems.push({
          key,
          taskId: occ.task_id,
          title: task?.title ?? "日程任务",
          isAllDay: false,
          isDone: occ.status === "done",
          priority: task?.priority ?? "none",
          timeLabel: formatTimeHHMM(Math.max(occ.start_at, dayStartMs)),
          spanPos,
        });
      }

      dayItems.sort((a, b) => {
        // Multi-day spans stay at the top so horizontal ribbons line up neatly.
        const aMulti = a.spanPos !== "single" ? 0 : 1;
        const bMulti = b.spanPos !== "single" ? 0 : 1;
        if (aMulti !== bMulti) return aMulti - bMulti;
        if (a.isAllDay !== b.isAllDay) return a.isAllDay ? -1 : 1;
        return (a.timeLabel ?? "").localeCompare(b.timeLabel ?? "");
      });

      map[dateStr] = dayItems;
    }
    return map;
  }, [cells, allDayItems, scheduledItems, taskMap]);

  const selectedItems = selectedDate ? itemsByDate[selectedDate] ?? [] : [];
  const selectedLunar = selectedDate && showLunar ? getLunarSubtitle(selectedDate) : "";

  return (
    <div className="relative flex h-full min-h-0 flex-1 gap-3 overflow-hidden">
      {/* Month calendar matrix */}
      <div
        data-testid="month-grid"
        className="glass-card flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
        style={{ borderRadius: "var(--radius-card)" }}
      >
        <div
          className="grid shrink-0 grid-cols-7 border-b py-2 text-center text-xs font-medium"
          style={{
            borderColor: "var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          {WEEK_HEADER.map((label) => (
            <div key={label}>周{label}</div>
          ))}
        </div>

        <div
          className="grid min-h-0 flex-1 grid-cols-7"
          style={{ gridTemplateRows: `repeat(${weekCount}, minmax(0, 1fr))` }}
        >
          {cells.map((dateStr, idx) => {
            const isCurrentMonth = dateStr.startsWith(monthPrefix);
            const isToday = dateStr === todayDate;
            const isSelected = dateStr === selectedDate;
            const dayNum = dateStr.slice(8).replace(/^0/, "");
            const lunar = showLunar ? getLunarSubtitle(dateStr) : "";
            const dayItems = itemsByDate[dateStr] ?? [];
            const visibleItems = dayItems.slice(0, 3);
            const extraCount = dayItems.length - visibleItems.length;

            return (
              <div
                key={dateStr}
                role="button"
                tabIndex={0}
                data-testid={`month-cell-${dateStr}`}
                onClick={() => onSelectDate(dateStr)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    onSelectDate(dateStr);
                  }
                }}
                className="faro-transition flex min-h-0 cursor-pointer flex-col overflow-hidden border-b border-r p-1.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent)]"
                style={{
                  borderColor: "var(--border-subtle)",
                  borderRightWidth: (idx + 1) % 7 === 0 ? 0 : 1,
                  backgroundColor: isSelected
                    ? "var(--accent-soft)"
                    : isCurrentMonth
                      ? "transparent"
                      : "var(--bg-hover)",
                  opacity: isCurrentMonth ? 1 : 0.62,
                }}
              >
                <div className="mb-1 flex items-center justify-between gap-1">
                  <span
                    className="inline-flex h-5 min-w-5 items-center justify-center rounded-full px-1 text-xs font-semibold tabular-nums"
                    style={{
                      backgroundColor: isToday ? "var(--accent)" : "transparent",
                      color: isToday ? "#fff" : "var(--text-primary)",
                    }}
                  >
                    {dayNum}
                  </span>
                  {showLunar && lunar && (
                    <span
                      data-testid={`lunar-label-${dateStr}`}
                      className="truncate text-[0.625rem]"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      {lunar}
                    </span>
                  )}
                </div>

                <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-hidden">
                  {visibleItems.map((item) => {
                    const isSpan = item.spanPos !== "single";
                    const radiusClass =
                      item.spanPos === "start"
                        ? "rounded-l-md rounded-r-none -mr-1.5 pr-2"
                        : item.spanPos === "middle"
                          ? "rounded-none -mx-1.5 px-2"
                          : item.spanPos === "end"
                            ? "rounded-r-md rounded-l-none -ml-1.5 pl-2"
                            : "rounded-md";

                    return (
                      <div
                        key={item.key}
                        className={`flex items-center gap-1 truncate px-1.5 py-0.5 text-[0.6875rem] leading-tight ${radiusClass} ${
                          item.isDone ? "line-through opacity-55" : ""
                        }`}
                        style={{
                          backgroundColor: isSpan
                            ? PRIORITY_TINT[item.priority]
                            : item.isAllDay
                              ? PRIORITY_TINT[item.priority]
                              : "var(--bg-elevated)",
                          color: "var(--text-primary)",
                        }}
                      >
                        {!isSpan && (
                          <span
                            className="h-1.5 w-1.5 shrink-0 rounded-full"
                            style={{ backgroundColor: PRIORITY_DOT[item.priority] }}
                          />
                        )}
                        {item.timeLabel && (
                          <span
                            className="shrink-0 text-[0.625rem] tabular-nums"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            {item.timeLabel}
                          </span>
                        )}
                        <span className="truncate font-medium">{item.title}</span>
                      </div>
                    );
                  })}

                  {extraCount > 0 && (
                    <span
                      className="px-1 text-[0.625rem] font-medium"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      +{extraCount} 更多
                    </span>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>

      {/* Day detail side popover */}
      {selectedDate && (
        <aside
          data-testid="month-day-popover"
          aria-label={`${selectedDate} 日程详情`}
          className="glass-drawer flex w-72 shrink-0 flex-col rounded-[var(--radius-card)] border p-3.5"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <div className="mb-3 flex items-start justify-between gap-2">
            <div>
              <h2
                className="text-sm font-semibold tabular-nums"
                style={{ color: "var(--text-primary)" }}
              >
                {selectedDate}
              </h2>
              {selectedLunar && (
                <p
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  农历 {selectedLunar}
                </p>
              )}
            </div>
            <button
              type="button"
              aria-label="关闭日期详情"
              onClick={() => onSelectDate(null)}
              className="faro-transition flex h-6 w-6 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-tertiary)" }}
            >
              <X size={14} />
            </button>
          </div>

          <div className="custom-scrollbar flex-1 space-y-2 overflow-y-auto pr-0.5">
            {selectedItems.length === 0 ? (
              <p
                className="py-8 text-center text-xs"
                style={{ color: "var(--text-tertiary)" }}
              >
                当天暂无任务或日程
              </p>
            ) : (
              selectedItems.map((item) => (
                <button
                  key={item.key}
                  type="button"
                  onClick={() => onSelectTask(item.taskId)}
                  className="faro-transition flex w-full items-start gap-2 rounded-xl border px-2.5 py-2 text-left hover:border-[var(--accent)]"
                  style={{
                    backgroundColor: "var(--bg-elevated)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  <span
                    className="mt-0.5 flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded-full border"
                    style={{
                      borderColor: PRIORITY_DOT[item.priority],
                      backgroundColor: item.isDone
                        ? PRIORITY_DOT[item.priority]
                        : "transparent",
                      color: "#fff",
                    }}
                  >
                    {item.isDone && <Check size={9} strokeWidth={3} />}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div
                      className={`truncate text-xs font-medium ${
                        item.isDone ? "line-through opacity-55" : ""
                      }`}
                      style={{ color: "var(--text-primary)" }}
                    >
                      {item.title}
                    </div>
                    <div
                      className="mt-0.5 flex items-center gap-1 text-[0.6875rem]"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      <Clock size={10} />
                      <span>
                        {item.isAllDay
                          ? item.spanPos !== "single"
                            ? "跨天全天"
                            : "全天"
                          : item.timeLabel ?? "已排程"}
                      </span>
                    </div>
                  </div>
                </button>
              ))
            )}
          </div>
        </aside>
      )}
    </div>
  );
}
