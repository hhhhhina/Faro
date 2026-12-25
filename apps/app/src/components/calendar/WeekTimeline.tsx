import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { Check, Repeat, Timer } from "lucide-react";
import type {
  FocusSession,
  Priority,
  ProjectedOccurrence,
  Task,
} from "../../lib/api";
import {
  diffDays,
  formatDateStr,
  formatDurationLabel,
  formatMinutesHHMM,
  formatTimeHHMM,
  getDayBoundsMs,
  getWeekdayShort,
  layoutOverlappingBlocks,
  shiftMsByDaysAndMinutes,
  sliceFocusSessionsForDay,
  slicePlannedOccurrencesForDay,
  snapMinutes,
  type PositionedBlock,
} from "./layout";

const HOUR_HEIGHT_PX = 48;
const GRID_HEIGHT_PX = HOUR_HEIGHT_PX * 24;
const HOURS = Array.from({ length: 24 }, (_, i) => i);

const PRIORITY_BORDER: Record<Priority, string> = {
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

interface ActiveDragState {
  kind: "create" | "move" | "resize";
  originDate: string;
  targetDate: string;
  startClientX: number;
  startClientY: number;
  originStartMinutes: number;
  originEndMinutes: number;
  originSourceStartMs: number;
  originSourceEndMs: number;
  isCrossMidnight: boolean;
  isClippedStart: boolean;
  previewStartMinutes: number;
  previewEndMinutes: number;
  previewStartAt: number;
  previewEndAt: number;
  moved: boolean;
  block?: PositionedBlock;
}

export interface WeekTimelineProps {
  mode: "day" | "week";
  dates: string[];
  scheduledItems: ProjectedOccurrence[];
  allDayItems: ProjectedOccurrence[];
  focusSessions: FocusSession[];
  taskMap: Record<string, Task>;
  showActual: boolean;
  todayDate: string;
  onSelectTask: (taskId: string) => void;
  onCreateTimeblock: (input: {
    startAt: number;
    endAt: number;
    startDate: string;
  }) => Promise<void> | void;
  onMoveOrResizeBlock: (params: {
    taskId: string;
    occurrenceKey: string;
    isRecurring: boolean;
    newStartAt: number;
    newEndAt: number;
    newStartDate: string;
    newEndDate?: string;
  }) => Promise<void> | void;
  onToggleComplete?: (params: {
    taskId: string;
    occurrenceKey: string;
    isRecurring: boolean;
    isDone: boolean;
  }) => Promise<void> | void;
}

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

export function WeekTimeline({
  mode,
  dates,
  scheduledItems,
  allDayItems,
  focusSessions,
  taskMap,
  showActual,
  todayDate,
  onSelectTask,
  onCreateTimeblock,
  onMoveOrResizeBlock,
  onToggleComplete,
}: WeekTimelineProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const colRefs = useRef<Map<string, HTMLDivElement | null>>(new Map());
  const dragRef = useRef<ActiveDragState | null>(null);
  const [dragPreview, setDragPreview] = useState<ActiveDragState | null>(null);
  const hasScrolledRef = useRef(false);

  useEffect(() => {
    if (hasScrolledRef.current) return;
    if (scrollRef.current) {
      scrollRef.current.scrollTop = 7 * HOUR_HEIGHT_PX;
      hasScrolledRef.current = true;
    }
  }, []);

  const dayColumns = useMemo(() => {
    return dates.map((dateStr) => {
      const { dayStartMs, dayEndMs } = getDayBoundsMs(dateStr);
      const planned = slicePlannedOccurrencesForDay(
        scheduledItems,
        taskMap,
        dayStartMs,
        dayEndMs,
      );
      const actual = showActual
        ? sliceFocusSessionsForDay(focusSessions, dayStartMs, dayEndMs)
        : [];
      const positioned = layoutOverlappingBlocks(
        showActual ? [...planned, ...actual] : planned,
      );
      const dayAllDay = allDayItems.filter((occ) => {
        const task = taskMap[occ.task_id];
        const isRecurring = Boolean(task?.recurrence_rule_json);
        if (!isRecurring && task?.start_date && task?.end_date && task.end_date > task.start_date) {
          return dateStr >= task.start_date && dateStr <= task.end_date;
        }
        return occ.start_date === dateStr;
      });
      return {
        dateStr,
        dayStartMs,
        dayEndMs,
        positioned,
        dayAllDay,
      };
    });
  }, [dates, scheduledItems, allDayItems, focusSessions, taskMap, showActual]);

  const now = new Date();
  const nowMinutes = now.getHours() * 60 + now.getMinutes();

  const callbacksRef = useRef({
    dates,
    onSelectTask,
    onCreateTimeblock,
    onMoveOrResizeBlock,
  });
  callbacksRef.current = {
    dates,
    onSelectTask,
    onCreateTimeblock,
    onMoveOrResizeBlock,
  };

  function resolveTargetDateByX(clientX: number, fallbackDate: string): string {
    for (const dateStr of callbacksRef.current.dates) {
      const el = colRefs.current.get(dateStr);
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && clientX >= rect.left && clientX <= rect.right) {
        return dateStr;
      }
    }
    return fallbackDate;
  }

  useEffect(() => {
    function handleWindowPointerMove(e: PointerEvent) {
      const drag = dragRef.current;
      if (!drag) return;

      const dx = e.clientX - drag.startClientX;
      const dy = e.clientY - drag.startClientY;
      const deltaMinutes = snapMinutes((dy / HOUR_HEIGHT_PX) * 60, 15);
      const moved = drag.moved || Math.abs(dx) >= 4 || Math.abs(dy) >= 4;

      if (drag.kind === "create") {
        const colEl = colRefs.current.get(drag.originDate);
        const rect = colEl?.getBoundingClientRect();
        const currMinutes =
          rect && rect.height > 0
            ? snapMinutes(clamp(((e.clientY - rect.top) / HOUR_HEIGHT_PX) * 60, 0, 1440), 15)
            : snapMinutes(clamp(drag.originStartMinutes + deltaMinutes, 0, 1440), 15);
        const next: ActiveDragState = {
          ...drag,
          moved: drag.moved || Math.abs(dy) >= 6,
          previewStartMinutes: Math.min(drag.originStartMinutes, currMinutes),
          previewEndMinutes: Math.max(
            Math.min(drag.originStartMinutes, currMinutes) + 15,
            Math.max(drag.originStartMinutes, currMinutes),
          ),
        };
        dragRef.current = next;
        setDragPreview(next);
        return;
      }

      if (drag.kind === "move") {
        const targetDate = resolveTargetDateByX(e.clientX, drag.originDate);
        const dayDelta = diffDays(drag.originDate, targetDate);

        if (drag.isCrossMidnight) {
          const newStartAt = shiftMsByDaysAndMinutes(
            drag.originSourceStartMs,
            dayDelta,
            deltaMinutes,
          );
          const newEndAt = shiftMsByDaysAndMinutes(
            drag.originSourceEndMs,
            dayDelta,
            deltaMinutes,
          );
          const { dayStartMs: targetDayStart, dayEndMs: targetDayEnd } =
            getDayBoundsMs(targetDate);
          const clippedStart = clamp((newStartAt - targetDayStart) / 60_000, 0, 1440);
          const clippedEnd = clamp(
            (newEndAt - targetDayStart) / 60_000,
            clippedStart,
            1440,
          );
          const next: ActiveDragState = {
            ...drag,
            moved,
            targetDate,
            previewStartAt: newStartAt,
            previewEndAt: newEndAt,
            previewStartMinutes: newEndAt <= targetDayStart || newStartAt >= targetDayEnd ? 0 : clippedStart,
            previewEndMinutes: newEndAt <= targetDayStart || newStartAt >= targetDayEnd ? Math.min(60, 1440) : Math.max(clippedStart + 15, clippedEnd),
          };
          dragRef.current = next;
          setDragPreview(next);
          return;
        }

        const duration = Math.max(15, drag.originEndMinutes - drag.originStartMinutes);
        const newStart = clamp(drag.originStartMinutes + deltaMinutes, 0, 1440 - duration);
        const effectiveDeltaMinutes = newStart - drag.originStartMinutes;
        const newStartAt = shiftMsByDaysAndMinutes(
          drag.originSourceStartMs,
          dayDelta,
          effectiveDeltaMinutes,
        );
        const newEndAt = shiftMsByDaysAndMinutes(
          drag.originSourceEndMs,
          dayDelta,
          effectiveDeltaMinutes,
        );
        const next: ActiveDragState = {
          ...drag,
          moved,
          targetDate,
          previewStartMinutes: newStart,
          previewEndMinutes: newStart + duration,
          previewStartAt: newStartAt,
          previewEndAt: newEndAt,
        };
        dragRef.current = next;
        setDragPreview(next);
        return;
      }

      if (drag.kind === "resize") {
        const { dayStartMs: originDayStart, dayEndMs: originDayEnd } =
          getDayBoundsMs(drag.originDate);
        const minEndAt = drag.isClippedStart
          ? Math.max(drag.originSourceStartMs + 15 * 60_000, originDayStart + 15 * 60_000)
          : drag.originSourceStartMs + 15 * 60_000;
        const newEndAt = clamp(
          shiftMsByDaysAndMinutes(drag.originSourceEndMs, 0, deltaMinutes),
          minEndAt,
          originDayEnd,
        );
        const newEnd = clamp((newEndAt - originDayStart) / 60_000, drag.originStartMinutes + 15, 1440);
        const next: ActiveDragState = {
          ...drag,
          moved,
          previewStartMinutes: drag.originStartMinutes,
          previewEndMinutes: newEnd,
          previewStartAt: drag.originSourceStartMs,
          previewEndAt: newEndAt,
        };
        dragRef.current = next;
        setDragPreview(next);
      }
    }

    function handleWindowPointerUp() {
      const drag = dragRef.current;
      if (!drag) return;
      dragRef.current = null;
      setDragPreview(null);

      if (drag.kind === "create") {
        if (!drag.moved) return;
        const { dayStartMs } = getDayBoundsMs(drag.originDate);
        const startAt = dayStartMs + drag.previewStartMinutes * 60_000;
        const endAt = dayStartMs + drag.previewEndMinutes * 60_000;
        void Promise.resolve(
          callbacksRef.current.onCreateTimeblock({
            startAt,
            endAt,
            startDate: drag.originDate,
          }),
        ).catch(() => {});
        return;
      }

      const block = drag.block;
      if (!block?.taskId || !block.occurrenceKey) return;

      if (!drag.moved) {
        callbacksRef.current.onSelectTask(block.taskId);
        return;
      }

      const newStartAt = drag.previewStartAt;
      const newEndAt = drag.previewEndAt;
      const unchanged =
        newStartAt === drag.originSourceStartMs &&
        newEndAt === drag.originSourceEndMs;
      if (unchanged) return;

      const newStartDate = formatDateStr(new Date(newStartAt));
      const newEndDate =
        newEndAt > newStartAt
          ? formatDateStr(new Date(newEndAt - 1))
          : newStartDate;
      void Promise.resolve(
        callbacksRef.current.onMoveOrResizeBlock({
          taskId: block.taskId,
          occurrenceKey: block.occurrenceKey,
          isRecurring: Boolean(block.isRecurring),
          newStartAt,
          newEndAt,
          newStartDate,
          newEndDate,
        }),
      ).catch(() => {});
    }

    function handleWindowPointerCancel() {
      if (!dragRef.current) return;
      dragRef.current = null;
      setDragPreview(null);
    }

    window.addEventListener("pointermove", handleWindowPointerMove);
    window.addEventListener("pointerup", handleWindowPointerUp);
    window.addEventListener("pointercancel", handleWindowPointerCancel);
    return () => {
      window.removeEventListener("pointermove", handleWindowPointerMove);
      window.removeEventListener("pointerup", handleWindowPointerUp);
      window.removeEventListener("pointercancel", handleWindowPointerCancel);
    };
  }, []);

  function startCreateDrag(e: ReactPointerEvent<HTMLDivElement>, dateStr: string) {
    if (e.button !== 0) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const rawMinutes =
      rect.height > 0 ? ((e.clientY - rect.top) / HOUR_HEIGHT_PX) * 60 : 9 * 60;
    const snapped = snapMinutes(clamp(rawMinutes, 0, 1425), 15);
    const { dayStartMs } = getDayBoundsMs(dateStr);
    const next: ActiveDragState = {
      kind: "create",
      originDate: dateStr,
      targetDate: dateStr,
      startClientX: e.clientX,
      startClientY: e.clientY,
      originStartMinutes: snapped,
      originEndMinutes: snapped + 30,
      originSourceStartMs: dayStartMs + snapped * 60_000,
      originSourceEndMs: dayStartMs + (snapped + 30) * 60_000,
      isCrossMidnight: false,
      isClippedStart: false,
      previewStartMinutes: snapped,
      previewEndMinutes: snapped + 30,
      previewStartAt: dayStartMs + snapped * 60_000,
      previewEndAt: dayStartMs + (snapped + 30) * 60_000,
      moved: false,
    };
    dragRef.current = next;
    setDragPreview(next);
  }

  function handleSlotDoubleClick(e: React.MouseEvent<HTMLDivElement>, dateStr: string) {
    if ((e.target as HTMLElement).closest("[data-block-kind]")) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const rawMinutes =
      rect.height > 0 ? ((e.clientY - rect.top) / HOUR_HEIGHT_PX) * 60 : 9 * 60;
    const snapped = snapMinutes(clamp(rawMinutes, 0, 1380), 15);
    const { dayStartMs } = getDayBoundsMs(dateStr);
    void Promise.resolve(
      onCreateTimeblock({
        startAt: dayStartMs + snapped * 60_000,
        endAt: dayStartMs + (snapped + 60) * 60_000,
        startDate: dateStr,
      }),
    ).catch(() => {});
  }

  function startBlockDrag(
    e: ReactPointerEvent<HTMLElement>,
    kind: "move" | "resize",
    dateStr: string,
    block: PositionedBlock,
  ) {
    if (e.button !== 0) return;
    e.stopPropagation();
    const { dayStartMs, dayEndMs } = getDayBoundsMs(dateStr);
    const startMin = block.startMinutes ?? 0;
    const endMin = block.endMinutes ?? startMin + 30;
    const sourceStartMs = block.sourceStartMs ?? block.startMs;
    const sourceEndMs = block.sourceEndMs ?? block.endMs;
    const isClippedStart = sourceStartMs < dayStartMs;
    const isClippedEnd = sourceEndMs > dayEndMs;
    if (kind === "resize" && isClippedEnd) return;
    const isCrossMidnight = isClippedStart || isClippedEnd;
    const next: ActiveDragState = {
      kind,
      originDate: dateStr,
      targetDate: dateStr,
      startClientX: e.clientX,
      startClientY: e.clientY,
      originStartMinutes: startMin,
      originEndMinutes: endMin,
      originSourceStartMs: sourceStartMs,
      originSourceEndMs: sourceEndMs,
      isCrossMidnight,
      isClippedStart,
      previewStartMinutes: startMin,
      previewEndMinutes: endMin,
      previewStartAt: sourceStartMs,
      previewEndAt: sourceEndMs,
      moved: false,
      block,
    };
    dragRef.current = next;
    setDragPreview(next);
  }

  const colTemplate =
    mode === "day" ? "3.5rem minmax(0, 1fr)" : "3.5rem repeat(7, minmax(0, 1fr))";

  return (
    <div
      data-testid="timeline-grid"
      className="glass-card flex h-full min-h-0 flex-col overflow-hidden"
      style={{ borderRadius: "var(--radius-card)" }}
    >
      {/* Day headers */}
      <div
        className="grid shrink-0 border-b"
        style={{
          gridTemplateColumns: colTemplate,
          borderColor: "var(--border-subtle)",
          backgroundColor: "var(--bg-glass)",
        }}
      >
        <div
          className="flex items-end justify-center pb-2 text-[0.625rem]"
          style={{ color: "var(--text-tertiary)" }}
        >
          全天
        </div>
        {dayColumns.map(({ dateStr, dayAllDay }) => {
          const isToday = dateStr === todayDate;
          const dayNum = dateStr.slice(8).replace(/^0/, "");
          return (
            <div
              key={dateStr}
              className="flex min-w-0 flex-col gap-1 border-l px-2 py-2"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <div className="flex items-center gap-1.5">
                <span
                  className="text-[0.6875rem] font-medium"
                  style={{ color: isToday ? "var(--accent)" : "var(--text-tertiary)" }}
                >
                  周{getWeekdayShort(dateStr)}
                </span>
                <span
                  className="inline-flex h-6 min-w-6 items-center justify-center rounded-full px-1.5 text-xs font-semibold tabular-nums"
                  style={{
                    backgroundColor: isToday ? "var(--accent)" : "transparent",
                    color: isToday ? "#fff" : "var(--text-primary)",
                  }}
                >
                  {dayNum}
                </span>
              </div>

              {/* All-day header band */}
              {dayAllDay.length > 0 && (
                <div className="flex max-h-16 flex-col gap-1 overflow-y-auto">
                  {dayAllDay.map((occ) => {
                    const task = taskMap[occ.task_id];
                    const isDone = occ.status === "done";
                    return (
                      <button
                        key={`${occ.task_id}-${occ.occurrence_key}`}
                        type="button"
                        onClick={() => onSelectTask(occ.task_id)}
                        className={`dida-transition truncate rounded-md px-1.5 py-0.5 text-left text-[0.6875rem] font-medium ${
                          isDone ? "line-through opacity-55" : ""
                        }`}
                        style={{
                          backgroundColor: PRIORITY_TINT[task?.priority ?? "none"],
                          borderLeft: `2px solid ${PRIORITY_BORDER[task?.priority ?? "none"]}`,
                          color: "var(--text-primary)",
                        }}
                      >
                        {task?.title ?? "全天任务"}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })}
      </div>

      {/* 24-hour scrollable grid */}
      <div
        ref={scrollRef}
        className="custom-scrollbar relative min-h-0 flex-1 overflow-y-auto"
      >
        <div
          className="grid select-none"
          style={{
            gridTemplateColumns: colTemplate,
            height: `${GRID_HEIGHT_PX}px`,
          }}
        >
          {/* Left time gutter */}
          <div className="relative">
            {HOURS.map((hour) => (
              <div
                key={hour}
                className="pointer-events-none absolute right-2 -translate-y-2 text-[0.625rem] tabular-nums"
                style={{
                  top: `${hour * HOUR_HEIGHT_PX}px`,
                  color: "var(--text-tertiary)",
                  opacity: hour === 0 ? 0 : 1,
                }}
              >
                {String(hour).padStart(2, "0")}:00
              </div>
            ))}
          </div>

          {/* Day columns */}
          {dayColumns.map(({ dateStr, dayEndMs, positioned }) => {
            const isToday = dateStr === todayDate;
            const createPreview =
              dragPreview?.kind === "create" &&
              dragPreview.moved &&
              dragPreview.originDate === dateStr
                ? dragPreview
                : null;
            const moveTargetPreview =
              dragPreview &&
              (dragPreview.kind === "move" || dragPreview.kind === "resize") &&
              dragPreview.moved &&
              dragPreview.targetDate === dateStr &&
              dragPreview.block
                ? dragPreview
                : null;

            return (
              <div
                key={dateStr}
                ref={(el) => {
                  colRefs.current.set(dateStr, el);
                }}
                data-testid={`day-column-${dateStr}`}
                onPointerDown={(e) => startCreateDrag(e, dateStr)}
                onDoubleClick={(e) => handleSlotDoubleClick(e, dateStr)}
                className="relative cursor-crosshair border-l"
                style={{
                  borderColor: "var(--border-subtle)",
                  height: `${GRID_HEIGHT_PX}px`,
                }}
              >
                {/* Hour and half-hour grid lines */}
                {HOURS.map((hour) => (
                  <div
                    key={hour}
                    className="pointer-events-none absolute inset-x-0 border-t"
                    style={{
                      top: `${hour * HOUR_HEIGHT_PX}px`,
                      height: `${HOUR_HEIGHT_PX}px`,
                      borderColor: "var(--border-subtle)",
                    }}
                  >
                    <div
                      className="absolute inset-x-0 border-t border-dashed"
                      style={{
                        top: `${HOUR_HEIGHT_PX / 2}px`,
                        borderColor: "var(--border-subtle)",
                        opacity: 0.55,
                      }}
                    />
                  </div>
                ))}

                {/* Current time indicator */}
                {isToday && (
                  <div
                    className="pointer-events-none absolute inset-x-0 z-20 flex items-center"
                    style={{ top: `${(nowMinutes / 60) * HOUR_HEIGHT_PX}px` }}
                  >
                    <span
                      className="-ml-1 h-2 w-2 rounded-full"
                      style={{ backgroundColor: "var(--accent)" }}
                    />
                    <span
                      className="h-[1.5px] flex-1"
                      style={{ backgroundColor: "var(--accent)" }}
                    />
                  </div>
                )}

                {/* Planned & Actual blocks */}
                {positioned.map((block) => {
                  const isActual = block.kind === "actual";
                  const startMin = block.startMinutes ?? 0;
                  const endMin = block.endMinutes ?? startMin + 30;
                  const topPx = (startMin / 60) * HOUR_HEIGHT_PX;
                  const heightPx = Math.max(18, ((endMin - startMin) / 60) * HOUR_HEIGHT_PX);
                  const widthPct = 100 / Math.max(1, block.colCount);
                  const leftPct = block.colIndex * widthPct;
                  const isDraggingThis =
                    dragPreview?.moved && dragPreview.block?.id === block.id;

                  if (isActual) {
                    return (
                      <div
                        key={block.id}
                        data-testid={`actual-block-${block.id}`}
                        data-block-kind="actual"
                        onPointerDown={(e) => e.stopPropagation()}
                        onClick={() => {
                          if (block.taskId) onSelectTask(block.taskId);
                        }}
                        className="dida-transition absolute z-10 overflow-hidden rounded-lg border px-1.5 py-1 text-left"
                        style={{
                          top: `${topPx}px`,
                          height: `${heightPx}px`,
                          left: `calc(${leftPct}% + 2px)`,
                          width: `calc(${widthPct}% - 4px)`,
                          borderColor: "rgba(16, 185, 129, 0.45)",
                          background:
                            "repeating-linear-gradient(135deg, rgba(16, 185, 129, 0.16) 0px, rgba(16, 185, 129, 0.16) 6px, rgba(16, 185, 129, 0.06) 6px, rgba(16, 185, 129, 0.06) 12px)",
                          backdropFilter: "blur(6px)",
                          cursor: block.taskId ? "pointer" : "default",
                        }}
                      >
                        <div className="flex items-center gap-1 text-[0.6875rem] font-semibold">
                          <Timer size={10} className="shrink-0" style={{ color: "#10b981" }} />
                          <span className="truncate" style={{ color: "var(--text-primary)" }}>
                            {block.title}
                          </span>
                        </div>
                        {heightPx >= 30 && (
                          <div
                            className="mt-0.5 truncate text-[0.625rem] tabular-nums"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            实际 {formatDurationLabel(block.durationSec ?? (endMin - startMin) * 60)}
                          </div>
                        )}
                      </div>
                    );
                  }

                  const priority = block.priority ?? "none";
                  const isDone = block.status === "done";

                  return (
                    <div
                      key={block.id}
                      data-testid={`planned-block-${block.taskId}-${block.occurrenceKey}`}
                      data-block-kind="planned"
                      onPointerDown={(e) => startBlockDrag(e, "move", dateStr, block)}
                      className={`dida-transition group absolute z-10 flex cursor-grab flex-col overflow-hidden rounded-lg border px-1.5 py-1 active:cursor-grabbing ${
                        isDraggingThis ? "opacity-40" : ""
                      }`}
                      style={{
                        top: `${topPx}px`,
                        height: `${heightPx}px`,
                        left: `calc(${leftPct}% + 2px)`,
                        width: `calc(${widthPct}% - 4px)`,
                        backgroundColor: PRIORITY_TINT[priority],
                        borderColor: "var(--border-subtle)",
                        borderLeftWidth: "3px",
                        borderLeftColor: PRIORITY_BORDER[priority],
                        backdropFilter: "blur(8px)",
                      }}
                    >
                      <div className="flex items-start gap-1">
                        {onToggleComplete && block.taskId && block.occurrenceKey && (
                          <button
                            type="button"
                            aria-label={`完成日程 ${block.title}`}
                            onPointerDown={(e) => e.stopPropagation()}
                            onClick={(e) => {
                              e.stopPropagation();
                              void Promise.resolve(
                                onToggleComplete({
                                  taskId: block.taskId!,
                                  occurrenceKey: block.occurrenceKey!,
                                  isRecurring: Boolean(block.isRecurring),
                                  isDone,
                                }),
                              ).catch(() => {});
                            }}
                            className="mt-0.5 flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded-full border"
                            style={{
                              borderColor: PRIORITY_BORDER[priority],
                              backgroundColor: isDone
                                ? PRIORITY_BORDER[priority]
                                : "transparent",
                              color: "#fff",
                            }}
                          >
                            {isDone && <Check size={9} strokeWidth={3} />}
                          </button>
                        )}
                        <span
                          className={`min-w-0 flex-1 truncate text-[0.6875rem] font-semibold leading-tight ${
                            isDone ? "line-through opacity-55" : ""
                          }`}
                          style={{ color: "var(--text-primary)" }}
                        >
                          {block.title}
                        </span>
                        {block.isRecurring && (
                          <Repeat
                            size={10}
                            className="mt-0.5 shrink-0"
                            style={{ color: "var(--text-tertiary)" }}
                          />
                        )}
                      </div>

                      {heightPx >= 32 && (
                        <div
                          className="mt-0.5 truncate text-[0.625rem] tabular-nums"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          {formatMinutesHHMM(startMin)} - {formatMinutesHHMM(endMin)}
                        </div>
                      )}

                      {/* Resize handle (disabled on clipped continuation ending on a later day) */}
                      {(block.sourceEndMs ?? block.endMs) <= dayEndMs && (
                        <div
                          data-testid={`resize-handle-${block.taskId}-${block.occurrenceKey}`}
                          onPointerDown={(e) => startBlockDrag(e, "resize", dateStr, block)}
                          className="absolute inset-x-0 bottom-0 h-2 cursor-ns-resize opacity-0 group-hover:opacity-100"
                          style={{
                            background:
                              "linear-gradient(to top, rgba(var(--accent-rgb), 0.28), transparent)",
                          }}
                        />
                      )}
                    </div>
                  );
                })}

                {/* Drag-to-create ghost block */}
                {createPreview && (
                  <div
                    className="pointer-events-none absolute inset-x-1 z-30 rounded-lg border-2 border-dashed px-2 py-1 text-[0.6875rem] font-medium"
                    style={{
                      top: `${(createPreview.previewStartMinutes / 60) * HOUR_HEIGHT_PX}px`,
                      height: `${Math.max(
                        18,
                        ((createPreview.previewEndMinutes - createPreview.previewStartMinutes) / 60) *
                          HOUR_HEIGHT_PX,
                      )}px`,
                      borderColor: "var(--accent)",
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent)",
                    }}
                  >
                    新建时间块 {formatMinutesHHMM(createPreview.previewStartMinutes)} -{" "}
                    {formatMinutesHHMM(createPreview.previewEndMinutes)}
                  </div>
                )}

                {/* Move/resize ghost preview */}
                {moveTargetPreview && moveTargetPreview.block && (
                  <div
                    className="pointer-events-none absolute inset-x-1 z-30 rounded-lg border-2 px-2 py-1 text-[0.6875rem] font-medium shadow-md"
                    style={{
                      top: `${(moveTargetPreview.previewStartMinutes / 60) * HOUR_HEIGHT_PX}px`,
                      height: `${Math.max(
                        18,
                        ((moveTargetPreview.previewEndMinutes -
                          moveTargetPreview.previewStartMinutes) /
                          60) *
                          HOUR_HEIGHT_PX,
                      )}px`,
                      borderColor: "var(--accent)",
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-primary)",
                    }}
                  >
                    <div className="truncate font-semibold">
                      {moveTargetPreview.block.title}
                    </div>
                    <div className="text-[0.625rem] tabular-nums" style={{ color: "var(--accent)" }}>
                      {moveTargetPreview.isCrossMidnight
                        ? `${formatTimeHHMM(moveTargetPreview.previewStartAt)} - ${formatTimeHHMM(moveTargetPreview.previewEndAt)}`
                        : `${formatMinutesHHMM(moveTargetPreview.previewStartMinutes)} - ${formatMinutesHHMM(moveTargetPreview.previewEndMinutes)}`}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
