import { useEffect, useMemo, useState } from "react";
import { Calendar, ChevronLeft, ChevronRight, RotateCcw } from "lucide-react";
import { DeskCalendarFlip } from "./MotionPrimitives";
import { addDays } from "./calendar/layout";

export interface DeskCalendarCardProps {
  todayDate: string;
  completedCount: number;
  totalCount: number;
  onOpenCalendar?: (dateStr: string) => void;
}

const WEEKDAY_LABELS = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];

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

export function DeskCalendarCard({
  todayDate,
  completedCount,
  totalCount,
  onOpenCalendar,
}: DeskCalendarCardProps) {
  const [viewDate, setViewDate] = useState(todayDate);
  const [flipDirection, setFlipDirection] = useState<-1 | 1>(1);
  const [prevToday, setPrevToday] = useState(todayDate);

  useEffect(() => {
    if (prevToday !== todayDate) {
      if (viewDate === prevToday) {
        setViewDate(todayDate);
      }
      setPrevToday(todayDate);
    }
  }, [todayDate, prevToday, viewDate]);

  const dateObj = useMemo(() => parseLocalDate(viewDate), [viewDate]);
  const monthLabel = `${dateObj.getMonth() + 1}月`;
  const dayNumber = String(dateObj.getDate()).padStart(2, "0");
  const weekdayLabel = WEEKDAY_LABELS[dateObj.getDay()] ?? "";
  const lunarCaption = useMemo(() => getSafeLunarCaption(dateObj), [dateObj]);

  const isToday = viewDate === todayDate;
  const progressLabel = isToday ? "已完成" : "今日已完成";
  const safeTotal = Math.max(0, totalCount);
  const safeDone = Math.max(0, Math.min(completedCount, safeTotal || completedCount));
  const progressRatio = safeTotal > 0 ? Math.min(1, safeDone / safeTotal) : 0;

  const ringRadius = 15;
  const ringCirc = 2 * Math.PI * ringRadius;
  const ringOffset = ringCirc * (1 - progressRatio);

  function handleFlip(delta: -1 | 1) {
    setFlipDirection(delta);
    setViewDate((prev) => addDays(prev, delta));
  }

  function handleResetToday() {
    if (viewDate === todayDate) return;
    setFlipDirection(todayDate < viewDate ? -1 : 1);
    setViewDate(todayDate);
  }

  return (
    <div
      data-testid="desk-calendar-card"
      data-view-date={viewDate}
      data-flip-direction={flipDirection}
      className="desk-calendar-sheet mb-3 shrink-0"
    >
      {/* Top desk-calendar binding bar & dots */}
      <div
        className="flex items-center justify-between px-4 py-1.5"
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
            {isToday ? "今日台历" : "台历预览"}
          </span>
        </div>

        <div className="flex items-center gap-1">
          {!isToday && (
            <button
              type="button"
              aria-label="回今天"
              onClick={handleResetToday}
              className="dida-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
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
            className="dida-transition flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <ChevronLeft size={13} />
          </button>
          <button
            type="button"
            aria-label="翻到后一天"
            onClick={() => handleFlip(1)}
            className="dida-transition flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <ChevronRight size={13} />
          </button>
        </div>
      </div>

      {/* Main sheet body with 3D DeskCalendarFlip */}
      <div className="flex items-center justify-between gap-3 px-4 py-2.5">
        <DeskCalendarFlip flipKey={viewDate} direction={flipDirection} className="min-w-0 flex-1">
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
              {lunarCaption && (
                <p
                  className="mt-0.5 truncate text-[0.6875rem]"
                  style={{ color: "var(--text-secondary)" }}
                >
                  农历 {lunarCaption}
                </p>
              )}
            </div>
          </div>
        </DeskCalendarFlip>

        {/* Completion ring + optional calendar jump */}
        <div className="flex shrink-0 items-center gap-3">
          <div
            className="flex items-center gap-2 rounded-full px-2.5 py-1"
            style={{
              backgroundColor: "var(--bg-hover)",
              border: "1px solid var(--border-subtle)",
            }}
            aria-label={`${progressLabel} ${safeDone} / ${safeTotal}`}
          >
            <svg width="36" height="36" viewBox="0 0 36 36" className="-rotate-90">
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
              onClick={() => onOpenCalendar(viewDate)}
              className="dida-transition hidden items-center gap-1 rounded-full border px-2.5 py-1.5 text-[0.6875rem] font-medium hover:brightness-95 sm:inline-flex"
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
      </div>
    </div>
  );
}
