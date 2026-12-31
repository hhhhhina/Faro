import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type TouchEvent as ReactTouchEvent,
} from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { Calendar, ChevronLeft, ChevronRight, RotateCcw } from "lucide-react";
import { api, type ProjectedOccurrence } from "../lib/api";
import { useAppStore, type CalendarMode } from "../stores/appStore";
import { usePreferencesStore } from "../stores/preferencesStore";
import {
  DeskCalendarFlip,
  resolveMotionProfile,
  SPRING_LIQUID,
} from "./MotionPrimitives";
import {
  addDays,
  addMonths,
  formatMonthTitle,
  getLunarSubtitle,
  getMonthGridDates,
} from "./calendar/layout";

export interface DeskCalendarCardProps {
  todayDate: string;
  completedCount: number;
  totalCount: number;
  compact?: boolean;
  onOpenCalendar?: (dateStr: string, mode?: CalendarMode) => void;
}

interface DayTaskCount {
  total: number;
  pending: number;
}

const WEEKDAY_LABELS = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
const MINI_WEEK_HEADER = ["一", "二", "三", "四", "五", "六", "日"];

function parseLocalDate(dateStr: string): Date {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateStr);
  if (!match) return new Date();
  return new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]), 12, 0, 0);
}

function getSafeLunarCaption(date: Date): string | null {
  try {
    const formatter = new Intl.DateTimeFormat("zh-CN-u-ca-chinese", {
      month: "long",
      day: "numeric",
    });
    const parts = formatter.formatToParts(date);
    const month = parts.find((p) => p.type === "month")?.value ?? "";
    const day = parts.find((p) => p.type === "day")?.value ?? "";
    const combined = `${month}${day}`.trim();
    return combined || null;
  } catch {
    return null;
  }
}

function aggregateTaskCounts(
  scheduledItems: ProjectedOccurrence[],
  allDayItems: ProjectedOccurrence[],
): Record<string, DayTaskCount> {
  const counts: Record<string, DayTaskCount> = {};
  const seen = new Set<string>();

  const record = (item: ProjectedOccurrence) => {
    const dateKey = item.start_date;
    if (!dateKey) return;
    const dedupeKey = `${item.task_id}::${item.occurrence_key}`;
    if (seen.has(dedupeKey)) return;
    seen.add(dedupeKey);
    const prev = counts[dateKey] ?? { total: 0, pending: 0 };
    counts[dateKey] = {
      total: prev.total + 1,
      pending: prev.pending + (item.status === "todo" ? 1 : 0),
    };
  };

  for (const item of scheduledItems) record(item);
  for (const item of allDayItems) record(item);
  return counts;
}

function isInteractiveChildTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return (
    tag === "INPUT" ||
    tag === "TEXTAREA" ||
    tag === "SELECT" ||
    tag === "BUTTON" ||
    target.isContentEditable
  );
}

export function DeskCalendarCard({
  todayDate,
  completedCount,
  totalCount,
  compact = false,
  onOpenCalendar,
}: DeskCalendarCardProps) {
  const calendarMode = usePreferencesStore(
    (s) => s.preferences.desk_calendar_mode,
  );
  const animationLevel = usePreferencesStore(
    (s) => s.preferences.animation_level,
  );
  const showLunar = usePreferencesStore(
    (s) => s.preferences.calendar_show_lunar,
  );
  const timezone = useAppStore((s) => s.timezone);
  const dataVersion = useAppStore((s) => s.dataVersion);
  const prefersReducedMotion = Boolean(useReducedMotion());
  const motionProfile = resolveMotionProfile(
    animationLevel,
    prefersReducedMotion,
  );

  const [viewDate, setViewDate] = useState(todayDate);
  const [flipDirection, setFlipDirection] = useState<-1 | 1>(1);
  const [monthAnchor, setMonthAnchor] = useState(todayDate);
  const [monthFlipDirection, setMonthFlipDirection] = useState<-1 | 1>(1);
  const [prevToday, setPrevToday] = useState(todayDate);
  const [monthCountsState, setMonthCountsState] = useState<{
    monthKey: string;
    counts: Record<string, DayTaskCount>;
  }>({ monthKey: todayDate.slice(0, 7), counts: {} });

  const monthFetchSeqRef = useRef(0);
  const touchStartRef = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    if (prevToday !== todayDate) {
      if (viewDate === prevToday) {
        setViewDate(todayDate);
      }
      if (monthAnchor === prevToday) {
        setMonthAnchor(todayDate);
      }
      setPrevToday(todayDate);
    }
  }, [todayDate, prevToday, viewDate, monthAnchor]);

  const monthKey = monthAnchor.slice(0, 7);
  const todayMonthKey = todayDate.slice(0, 7);
  const gridDates = useMemo(() => getMonthGridDates(monthAnchor), [monthAnchor]);
  const gridFrom = gridDates[0] ?? monthAnchor;
  const gridTo = gridDates[gridDates.length - 1] ?? monthAnchor;

  useEffect(() => {
    if (calendarMode !== "month" || typeof api.calendarRange !== "function") {
      return;
    }
    const seq = ++monthFetchSeqRef.current;
    let active = true;
    void api
      .calendarRange(gridFrom, gridTo, timezone)
      .then((range) => {
        if (!active || seq !== monthFetchSeqRef.current) return;
        setMonthCountsState({
          monthKey,
          counts: aggregateTaskCounts(
            range.scheduled_items ?? [],
            range.all_day_items ?? [],
          ),
        });
      })
      .catch(() => {
        if (!active || seq !== monthFetchSeqRef.current) return;
      });
    return () => {
      active = false;
    };
  }, [calendarMode, gridFrom, gridTo, monthKey, timezone, dataVersion]);

  const activeMonthCounts =
    monthCountsState.monthKey === monthKey ? monthCountsState.counts : {};

  const dateObj = useMemo(() => parseLocalDate(viewDate), [viewDate]);
  const monthLabel = `${dateObj.getMonth() + 1}月`;
  const dayNumber = String(dateObj.getDate()).padStart(2, "0");
  const weekdayLabel = WEEKDAY_LABELS[dateObj.getDay()] ?? "";
  const lunarCaption = useMemo(() => getSafeLunarCaption(dateObj), [dateObj]);

  const isToday = viewDate === todayDate;
  const isCurrentMonth = monthKey === todayMonthKey;
  const progressLabel = isToday ? "已完成" : "今日已完成";
  const safeTotal = Math.max(0, totalCount);
  const safeDone = Math.max(0, Math.min(completedCount, safeTotal || completedCount));
  const progressRatio = safeTotal > 0 ? Math.min(1, safeDone / safeTotal) : 0;

  const ringRadius = 15;
  const ringCirc = 2 * Math.PI * ringRadius;
  const ringOffset = ringCirc * (1 - progressRatio);
  const ringDim = compact ? 30 : 36;

  function handleModeSwitch(nextMode: CalendarMode) {
    if (nextMode !== "day" && nextMode !== "month") return;
    if (nextMode === calendarMode) return;
    void usePreferencesStore
      .getState()
      .updatePreferences({ desk_calendar_mode: nextMode })
      .catch(() => {});
  }

  function handleFlip(delta: -1 | 1) {
    setFlipDirection(delta);
    setViewDate((prev) => addDays(prev, delta));
  }

  function handleResetToday() {
    if (viewDate === todayDate) return;
    setFlipDirection(todayDate < viewDate ? -1 : 1);
    setViewDate(todayDate);
  }

  function handleMonthFlip(delta: -1 | 1) {
    setMonthFlipDirection(delta);
    setMonthAnchor((prev) => addMonths(prev, delta));
  }

  function handleMonthResetToday() {
    if (monthKey === todayMonthKey) return;
    setMonthFlipDirection(todayDate < monthAnchor ? -1 : 1);
    setMonthAnchor(todayDate);
  }

  function handleKeyDown(e: ReactKeyboardEvent<HTMLDivElement>) {
    if (isInteractiveChildTarget(e.target)) return;
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (calendarMode === "month") handleMonthFlip(-1);
      else handleFlip(-1);
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      if (calendarMode === "month") handleMonthFlip(1);
      else handleFlip(1);
    }
  }

  function handleTouchStart(e: ReactTouchEvent<HTMLDivElement>) {
    const touch = e.touches[0];
    if (!touch) return;
    touchStartRef.current = { x: touch.clientX, y: touch.clientY };
  }

  function handleTouchEnd(e: ReactTouchEvent<HTMLDivElement>) {
    const start = touchStartRef.current;
    touchStartRef.current = null;
    if (!start) return;
    const touch = e.changedTouches[0];
    if (!touch) return;
    const dx = touch.clientX - start.x;
    const dy = touch.clientY - start.y;
    if (Math.abs(dx) >= 40 && Math.abs(dx) > Math.abs(dy)) {
      const delta: -1 | 1 = dx < 0 ? 1 : -1;
      if (calendarMode === "month") handleMonthFlip(delta);
      else handleFlip(delta);
    }
  }

  const isMinimal = motionProfile.effectiveLevel === "minimal";
  const morphTransition = isMinimal
    ? { duration: motionProfile.exitDuration, ease: "easeOut" as const }
    : { duration: 0.2, ease: [0.22, 1, 0.36, 1] as const };

  return (
    <div
      data-testid="desk-calendar-card"
      data-view-date={calendarMode === "month" ? monthAnchor : viewDate}
      data-flip-direction={calendarMode === "month" ? monthFlipDirection : flipDirection}
      data-calendar-mode={calendarMode}
      tabIndex={0}
      onKeyDown={handleKeyDown}
      onTouchStart={handleTouchStart}
      onTouchEnd={handleTouchEnd}
      className={`desk-calendar-sheet ${compact ? "mb-0" : "mb-3"} shrink-0 outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent)]`}
    >
      {/* Top desk-calendar binding bar, mode toggle & day controls */}
      <div
        className={`flex flex-wrap items-center justify-between gap-2 ${compact ? "px-3 py-1" : "px-4 py-1.5"}`}
        style={{
          background:
            "linear-gradient(90deg, rgba(var(--accent-rgb), 0.14) 0%, rgba(var(--accent-rgb), 0.04) 60%, transparent 100%)",
          borderBottom: "1px solid var(--border-subtle)",
        }}
      >
        <div className="flex items-center gap-2" aria-hidden="true">
          <span
            className="h-2 w-2 rounded-full"
            style={{
              backgroundColor: "var(--bg-surface-solid)",
              boxShadow: "inset 0 1px 2px rgba(15, 23, 42, 0.25)",
            }}
          />
          <span
            className="h-2 w-2 rounded-full"
            style={{
              backgroundColor: "var(--bg-surface-solid)",
              boxShadow: "inset 0 1px 2px rgba(15, 23, 42, 0.25)",
            }}
          />
          <span
            className="ml-1 text-[0.6875rem] font-semibold tracking-wider"
            style={{ color: "var(--accent)" }}
          >
            {calendarMode === "month"
              ? isCurrentMonth
                ? "本月台历"
                : "月历预览"
              : isToday
                ? "今日台历"
                : "台历预览"}
          </span>
        </div>

        <div className="flex items-center gap-2">
          {/* Compact liquid segmented switch: 大数字 ↔ 小数字 */}
          <div
            role="tablist"
            aria-label="主页日历形态"
            className="flex items-center gap-0.5 rounded-full border p-0.5"
            style={{
              backgroundColor: "var(--bg-elevated)",
              borderColor: "var(--border-subtle)",
            }}
          >
            {(
              [
                { mode: "day", label: "大数字", testId: "desk-calendar-mode-day" },
                { mode: "month", label: "小数字", testId: "desk-calendar-mode-month" },
              ] as const
            ).map((opt) => {
              const active = calendarMode === opt.mode;
              return (
                <button
                  key={opt.mode}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  data-testid={opt.testId}
                  onClick={() => handleModeSwitch(opt.mode)}
                  className="faro-transition relative z-0 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium"
                  style={{
                    color: active ? "#fff" : "var(--text-secondary)",
                  }}
                >
                  {active && (
                    <motion.span
                      layoutId="desk-calendar-mode-pill"
                      transition={SPRING_LIQUID}
                      aria-hidden="true"
                      className="pointer-events-none absolute inset-0 -z-10 rounded-full"
                      style={{ backgroundColor: "var(--accent)" }}
                    />
                  )}
                  {opt.label}
                </button>
              );
            })}
          </div>

          {calendarMode === "day" && (
            <div className="flex items-center gap-1">
              {!isToday && (
                <button
                  type="button"
                  aria-label="回今天"
                  onClick={handleResetToday}
                  className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  <RotateCcw size={10} />
                  回今天
                </button>
              )}
              <button
                type="button"
                aria-label="翻到前一天"
                onClick={() => handleFlip(-1)}
                className="faro-transition flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-secondary)" }}
              >
                <ChevronLeft size={13} />
              </button>
              <button
                type="button"
                aria-label="翻到后一天"
                onClick={() => handleFlip(1)}
                className="faro-transition flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-secondary)" }}
              >
                <ChevronRight size={13} />
              </button>
            </div>
          )}
        </div>
      </div>

      {/* Smooth morph body between 大数字 (day) and 小数字 (month) */}
      <AnimatePresence mode="wait" initial={false}>
        {calendarMode === "day" ? (
          <motion.div
            key="day"
            initial={isMinimal ? { opacity: 0 } : { opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={isMinimal ? { opacity: 0 } : { opacity: 0, y: -6 }}
            transition={morphTransition}
            className={`flex items-center justify-between ${compact ? "gap-2 px-3 py-2" : "gap-3 px-4 py-2.5"}`}
          >
            <DeskCalendarFlip
              flipKey={viewDate}
              direction={flipDirection}
              variant="day"
              animationLevel={animationLevel}
              className="min-w-0 flex-1"
            >
              {compact && onOpenCalendar ? (
                <button
                  type="button"
                  onClick={() => onOpenCalendar(viewDate, "day")}
                  className="flex w-full items-center gap-2.5 rounded-lg text-left hover:opacity-90 focus-visible:ring-2 focus-visible:ring-[var(--accent)]"
                >
                  <div
                    className="text-2xl leading-none font-bold tracking-tight tabular-nums sm:text-3xl"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {dayNumber}
                  </div>
                  <div className="min-w-0">
                    <p
                      className="text-xs font-semibold"
                      style={{ color: "var(--text-primary)" }}
                    >
                      {monthLabel} · {weekdayLabel}
                    </p>
                    {showLunar && lunarCaption && (
                      <p
                        className="mt-0.5 truncate text-[0.625rem]"
                        style={{ color: "var(--text-secondary)" }}
                      >
                        农历 {lunarCaption}
                      </p>
                    )}
                  </div>
                </button>
              ) : (
                <div className="flex items-center gap-3.5">
                  <div
                    className="text-3xl leading-none font-bold tracking-tight tabular-nums sm:text-4xl"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {dayNumber}
                  </div>
                  <div className="min-w-0">
                    <p
                      className="text-xs font-semibold sm:text-sm"
                      style={{ color: "var(--text-primary)" }}
                    >
                      {monthLabel} · {weekdayLabel}
                    </p>
                    {showLunar && lunarCaption && (
                      <p
                        className="mt-0.5 truncate text-[0.6875rem]"
                        style={{ color: "var(--text-secondary)" }}
                      >
                        农历 {lunarCaption}
                      </p>
                    )}
                  </div>
                </div>
              )}
            </DeskCalendarFlip>

            {/* Completion ring + direct day-view jump */}
            <div className={`flex shrink-0 items-center ${compact ? "gap-2" : "gap-3"}`}>
              <div
                className={`flex items-center rounded-full ${compact ? "gap-1.5 px-2 py-0.5" : "gap-2 px-2.5 py-1"}`}
                style={{
                  backgroundColor: "var(--bg-hover)",
                  border: "1px solid var(--border-subtle)",
                }}
                aria-label={`${progressLabel} ${safeDone} / ${safeTotal}`}
              >
                <svg width={ringDim} height={ringDim} viewBox="0 0 36 36" className="-rotate-90">
                  <circle
                    cx="18"
                    cy="18"
                    r={ringRadius}
                    fill="none"
                    stroke="var(--border-strong)"
                    strokeWidth="3"
                    opacity={0.45}
                  />
                  <circle
                    cx="18"
                    cy="18"
                    r={ringRadius}
                    fill="none"
                    stroke="var(--accent)"
                    strokeWidth="3"
                    strokeLinecap="round"
                    strokeDasharray={ringCirc}
                    strokeDashoffset={ringOffset}
                    style={{ transition: "stroke-dashoffset 280ms cubic-bezier(0.22, 1, 0.36, 1)" }}
                  />
                </svg>
                <div className="pr-1 leading-tight">
                  <p
                    className="text-[0.625rem]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    {progressLabel}
                  </p>
                  <p
                    className="text-xs font-semibold tabular-nums"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {safeDone} / {safeTotal}
                  </p>
                </div>
              </div>

              {onOpenCalendar && (
                <button
                  type="button"
                  aria-label="查看日程"
                  onClick={() => onOpenCalendar(viewDate, "day")}
                  className={`faro-transition items-center gap-1 rounded-full border text-[0.6875rem] font-medium hover:brightness-95 ${
                    compact ? "inline-flex px-2 py-1" : "hidden px-2.5 py-1.5 sm:inline-flex"
                  }`}
                  style={{
                    borderColor: "var(--border-subtle)",
                    backgroundColor: "var(--bg-elevated)",
                    color: "var(--text-secondary)",
                  }}
                >
                  <Calendar size={12} />
                  日程
                </button>
              )}
            </div>
          </motion.div>
        ) : (
          <motion.div
            key="month"
            initial={isMinimal ? { opacity: 0 } : { opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={isMinimal ? { opacity: 0 } : { opacity: 0, y: -6 }}
            transition={morphTransition}
            className={compact ? "px-2.5 py-2" : "px-3.5 py-2.5"}
          >
            {/* Month mode header controls */}
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2 px-0.5">
              <div className="flex min-w-0 items-baseline gap-2">
                <span
                  className="text-sm font-semibold tracking-tight tabular-nums"
                  style={{ color: "var(--text-primary)" }}
                >
                  {formatMonthTitle(monthAnchor)}
                </span>
                <span
                  className="truncate text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  点日期查看当天日程
                </span>
              </div>

              <div className="flex items-center gap-1">
                {!isCurrentMonth && (
                  <button
                    type="button"
                    aria-label="回今天"
                    onClick={handleMonthResetToday}
                    className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
                    style={{
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent)",
                    }}
                  >
                    <RotateCcw size={10} />
                    回今天
                  </button>
                )}
                <button
                  type="button"
                  aria-label="上个月"
                  onClick={() => handleMonthFlip(-1)}
                  className="faro-transition flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <ChevronLeft size={13} />
                </button>
                <button
                  type="button"
                  aria-label="下个月"
                  onClick={() => handleMonthFlip(1)}
                  className="faro-transition flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <ChevronRight size={13} />
                </button>
              </div>
            </div>

            {/* Weekday header */}
            <div
              className="mb-1 grid grid-cols-7 text-center text-[0.625rem] font-medium"
              style={{ color: "var(--text-tertiary)" }}
            >
              {MINI_WEEK_HEADER.map((label) => (
                <span key={label}>{label}</span>
              ))}
            </div>

            {/* Mini month grid with horizontal slide flip */}
            <DeskCalendarFlip
              flipKey={monthKey}
              direction={monthFlipDirection}
              variant="month"
              animationLevel={animationLevel}
            >
              <div className="grid grid-cols-7 gap-0.5">
                {gridDates.map((dateStr) => {
                  const isInMonth = dateStr.startsWith(monthKey);
                  const isDayToday = dateStr === todayDate;
                  const dayNum = Number(dateStr.slice(8));
                  const lunar = showLunar ? getLunarSubtitle(dateStr) : "";
                  const count = activeMonthCounts[dateStr];
                  const total = count?.total ?? 0;
                  const pending = count?.pending ?? 0;
                  const dotCount = Math.min(3, total);
                  const pendingDots = pending > 0 ? Math.min(dotCount, pending) : 0;

                  return (
                    <button
                      key={dateStr}
                      type="button"
                      data-testid={`desk-month-cell-${dateStr}`}
                      aria-label={`${dateStr} 查看当天任务`}
                      onClick={() => onOpenCalendar?.(dateStr, "day")}
                      className={`faro-transition flex min-h-[2.35rem] flex-col items-center justify-start gap-0.5 rounded-xl px-0.5 py-1 hover:bg-black/5 focus-visible:ring-2 focus-visible:ring-[var(--accent)] dark:hover:bg-white/10 ${
                        isInMonth ? "" : "opacity-45"
                      }`}
                    >
                      <span
                        className="inline-flex h-5 min-w-5 items-center justify-center rounded-full px-1 text-[0.6875rem] leading-none font-semibold tabular-nums"
                        style={{
                          backgroundColor: isDayToday ? "var(--accent)" : "transparent",
                          color: isDayToday ? "#fff" : "var(--text-primary)",
                        }}
                      >
                        {dayNum}
                      </span>
                      {showLunar && lunar && (
                        <span
                          className="max-w-full truncate text-[0.5625rem] leading-none"
                          style={{ color: "var(--text-tertiary)" }}
                        >
                          {lunar}
                        </span>
                      )}
                      {total > 0 && (
                        <span
                          data-task-count={total}
                          className="mt-0.5 flex items-center justify-center gap-0.5"
                          aria-label={`${total} 项任务`}
                        >
                          {Array.from({ length: dotCount }, (_, i) => (
                            <span
                              key={i}
                              className="h-1 w-1 rounded-full"
                              style={{
                                backgroundColor:
                                  i < pendingDots ? "var(--accent)" : "#10b981",
                              }}
                            />
                          ))}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            </DeskCalendarFlip>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
