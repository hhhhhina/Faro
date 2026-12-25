import type {
  FocusMode,
  FocusSession,
  OccurrenceStatus,
  Priority,
  ProjectedOccurrence,
  Task,
} from "../../lib/api";

export type TimeBlockKind = "planned" | "actual";

export interface TimeBlock {
  id: string;
  startMs: number;
  endMs: number;
  title?: string;
  kind?: TimeBlockKind;
  taskId?: string | null;
  occurrenceKey?: string;
  status?: OccurrenceStatus;
  priority?: Priority;
  isRecurring?: boolean;
  mode?: FocusMode;
  durationSec?: number | null;
  sourceStartMs?: number;
  sourceEndMs?: number;
  dayStartMs?: number;
  startMinutes?: number;
  endMinutes?: number;
}

export interface PositionedBlock extends TimeBlock {
  colIndex: number;
  colCount: number;
}

export function parseDateStr(dateStr: string): Date {
  const [y, m, d] = dateStr.split("-").map(Number);
  return new Date(y, (m || 1) - 1, d || 1, 0, 0, 0, 0);
}

export function formatDateStr(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

export function addDays(dateStr: string, days: number): string {
  const dt = parseDateStr(dateStr);
  dt.setDate(dt.getDate() + days);
  return formatDateStr(dt);
}

/** Returns whole calendar-day difference (to - from), immune to local DST shifts. */
export function diffDays(fromDateStr: string, toDateStr: string): number {
  const [fy, fm, fd] = fromDateStr.split("-").map(Number);
  const [ty, tm, td] = toDateStr.split("-").map(Number);
  const fromUtc = Date.UTC(fy, (fm || 1) - 1, fd || 1);
  const toUtc = Date.UTC(ty, (tm || 1) - 1, td || 1);
  return Math.round((toUtc - fromUtc) / 86_400_000);
}

/** Shifts a timestamp by local calendar days and minutes (DST-safe wall-clock shift). */
export function shiftMsByDaysAndMinutes(
  ms: number,
  dayDelta: number,
  minuteDelta: number,
): number {
  const dt = new Date(ms);
  if (dayDelta !== 0) dt.setDate(dt.getDate() + dayDelta);
  if (minuteDelta !== 0) dt.setMinutes(dt.getMinutes() + minuteDelta);
  return dt.getTime();
}

export function addMonths(dateStr: string, months: number): string {
  const dt = parseDateStr(dateStr);
  const targetDay = dt.getDate();
  dt.setDate(1);
  dt.setMonth(dt.getMonth() + months);
  const lastDay = new Date(dt.getFullYear(), dt.getMonth() + 1, 0).getDate();
  dt.setDate(Math.min(targetDay, lastDay));
  return formatDateStr(dt);
}

export function getDayBoundsMs(dateStr: string): {
  dayStartMs: number;
  dayEndMs: number;
} {
  const start = parseDateStr(dateStr);
  const next = new Date(
    start.getFullYear(),
    start.getMonth(),
    start.getDate() + 1,
    0,
    0,
    0,
    0,
  );
  return { dayStartMs: start.getTime(), dayEndMs: next.getTime() };
}

/** Returns 7 local YYYY-MM-DD strings (Mon..Sun) containing anchorDateStr. */
export function getWeekDates(anchorDateStr: string): string[] {
  const dt = parseDateStr(anchorDateStr);
  const jsDay = dt.getDay(); // 0=Sun..6=Sat
  const offsetFromMonday = (jsDay + 6) % 7;
  const monday = addDays(anchorDateStr, -offsetFromMonday);
  return Array.from({ length: 7 }, (_, i) => addDays(monday, i));
}

/** Returns 35 or 42 local YYYY-MM-DD strings (Mon..Sun rows) covering anchorDateStr's month. */
export function getMonthGridDates(anchorDateStr: string): string[] {
  const dt = parseDateStr(anchorDateStr);
  const year = dt.getFullYear();
  const month = dt.getMonth();
  const firstOfMonth = new Date(year, month, 1);
  const daysInMonth = new Date(year, month + 1, 0).getDate();
  const leading = (firstOfMonth.getDay() + 6) % 7;
  const totalWeeks = Math.ceil((leading + daysInMonth) / 7);
  const cellCount = totalWeeks * 7;
  const gridStart = new Date(year, month, 1 - leading);
  return Array.from({ length: cellCount }, (_, i) => {
    const cell = new Date(
      gridStart.getFullYear(),
      gridStart.getMonth(),
      gridStart.getDate() + i,
    );
    return formatDateStr(cell);
  });
}

export function formatMonthTitle(dateStr: string): string {
  const dt = parseDateStr(dateStr);
  return `${dt.getFullYear()}年${dt.getMonth() + 1}月`;
}

export function formatDayShort(dateStr: string): string {
  const dt = parseDateStr(dateStr);
  return `${dt.getMonth() + 1}月${dt.getDate()}日`;
}

const WEEKDAY_LABELS = ["日", "一", "二", "三", "四", "五", "六"];

export function getWeekdayShort(dateStr: string): string {
  return WEEKDAY_LABELS[parseDateStr(dateStr).getDay()] ?? "";
}

export function formatTimeHHMM(ms: number): string {
  const dt = new Date(ms);
  return `${String(dt.getHours()).padStart(2, "0")}:${String(dt.getMinutes()).padStart(2, "0")}`;
}

export function formatMinutesHHMM(minutes: number): string {
  const clamped = Math.max(0, Math.min(1440, Math.round(minutes)));
  const hh = Math.floor(clamped / 60);
  const mm = clamped % 60;
  return `${String(hh).padStart(2, "0")}:${String(mm).padStart(2, "0")}`;
}

export function formatDurationLabel(durationSec: number): string {
  const totalMinutes = Math.max(1, Math.round(durationSec / 60));
  if (totalMinutes < 60) {
    return `${totalMinutes} 分钟`;
  }
  const hours = Math.floor(totalMinutes / 60);
  const mins = totalMinutes % 60;
  return mins === 0 ? `${hours} 小时` : `${hours} 小时 ${mins} 分`;
}

export function snapMinutes(minutes: number, step = 15): number {
  return Math.round(minutes / step) * step;
}

const LUNAR_DAY_NAMES = [
  "",
  "初一",
  "初二",
  "初三",
  "初四",
  "初五",
  "初六",
  "初七",
  "初八",
  "初九",
  "初十",
  "十一",
  "十二",
  "十三",
  "十四",
  "十五",
  "十六",
  "十七",
  "十八",
  "十九",
  "二十",
  "廿一",
  "廿二",
  "廿三",
  "廿四",
  "廿五",
  "廿六",
  "廿七",
  "廿八",
  "廿九",
  "三十",
];

let cachedLunarFormatter: Intl.DateTimeFormat | null | undefined;

function getLunarFormatter(): Intl.DateTimeFormat | null {
  if (cachedLunarFormatter !== undefined) return cachedLunarFormatter;
  try {
    cachedLunarFormatter = new Intl.DateTimeFormat("zh-CN-u-ca-chinese", {
      month: "short",
      day: "numeric",
    });
  } catch {
    cachedLunarFormatter = null;
  }
  return cachedLunarFormatter;
}

/**
 * Returns a short Chinese lunar subtitle using built-in Intl (100% offline).
 * Falls back gracefully to "" if the runtime lacks Chinese calendar ICU data.
 */
export function getLunarSubtitle(dateStr: string): string {
  const fmt = getLunarFormatter();
  if (!fmt) return "";
  try {
    const dt = parseDateStr(dateStr);
    // Anchor at noon to avoid historical DST edge shifts around midnight.
    dt.setHours(12, 0, 0, 0);
    const parts = fmt.formatToParts(dt);
    const monthPart = parts.find((p) => p.type === "month")?.value ?? "";
    const dayPart = parts.find((p) => p.type === "day")?.value ?? "";

    const dayNum = Number.parseInt(dayPart, 10);
    const isNumericDay = !Number.isNaN(dayNum) && String(dayNum) === dayPart.trim();

    if ((dayNum === 1 || dayPart === "初一") && monthPart) {
      return monthPart;
    }
    if (isNumericDay && dayNum >= 1 && dayNum <= 30) {
      return LUNAR_DAY_NAMES[dayNum] ?? dayPart;
    }
    if (dayPart) {
      return dayPart;
    }
    return fmt.format(dt);
  } catch {
    return "";
  }
}

/**
 * Packs concurrent overlapping timeblocks into side-by-side columns.
 * Adjacent intervals (prev.endMs === next.startMs) remain single-column (`colCount: 1`).
 */
export function layoutOverlappingBlocks(blocks: TimeBlock[]): PositionedBlock[] {
  if (blocks.length === 0) return [];

  const sorted = [...blocks].sort((a, b) => {
    if (a.startMs !== b.startMs) return a.startMs - b.startMs;
    if (a.endMs !== b.endMs) return b.endMs - a.endMs;
    return a.id.localeCompare(b.id);
  });

  const positioned: PositionedBlock[] = [];
  let cluster: TimeBlock[] = [];
  let clusterEnd = -Infinity;

  const flushCluster = () => {
    if (cluster.length === 0) return;
    const columnEnds: number[] = [];
    const assigned: Array<{ block: TimeBlock; colIndex: number }> = [];

    for (const block of cluster) {
      const effectiveEnd = Math.max(block.endMs, block.startMs + 1);
      let placedCol = -1;
      for (let i = 0; i < columnEnds.length; i += 1) {
        if (columnEnds[i] <= block.startMs) {
          placedCol = i;
          columnEnds[i] = effectiveEnd;
          break;
        }
      }
      if (placedCol === -1) {
        placedCol = columnEnds.length;
        columnEnds.push(effectiveEnd);
      }
      assigned.push({ block, colIndex: placedCol });
    }

    const colCount = columnEnds.length;
    for (const { block, colIndex } of assigned) {
      positioned.push({ ...block, colIndex, colCount });
    }
    cluster = [];
    clusterEnd = -Infinity;
  };

  for (const block of sorted) {
    const effectiveEnd = Math.max(block.endMs, block.startMs + 1);
    if (cluster.length > 0 && block.startMs >= clusterEnd) {
      flushCluster();
    }
    cluster.push(block);
    if (effectiveEnd > clusterEnd) {
      clusterEnd = effectiveEnd;
    }
  }
  flushCluster();

  return positioned;
}

/**
 * Slices FocusSessions into [dayStartMs, dayEndMs] clipped TimeBlocks so
 * cross-midnight sessions appear cleanly on every calendar day they span.
 */
export function sliceFocusSessionsForDay(
  sessions: FocusSession[],
  dayStartMs: number,
  dayEndMs: number,
  nowMs?: number,
): TimeBlock[] {
  if (dayEndMs <= dayStartMs) return [];

  const result: TimeBlock[] = [];
  for (const session of sessions) {
    if (session.deleted_at !== null) continue;
    const rawEnd =
      session.ended_at !== null
        ? session.ended_at
        : session.duration_sec !== null && session.duration_sec > 0
          ? session.started_at + session.duration_sec * 1000
          : (nowMs ?? Date.now());
    const startMs = Math.max(session.started_at, dayStartMs);
    const endMs = Math.min(rawEnd, dayEndMs);
    if (endMs <= startMs) continue;

    result.push({
      id: `focus-${session.id}-${dayStartMs}`,
      taskId: session.task_id,
      title: session.title || "专注时段",
      kind: "actual",
      startMs,
      endMs,
      dayStartMs,
      startMinutes: (startMs - dayStartMs) / 60000,
      endMinutes: (endMs - dayStartMs) / 60000,
      sourceStartMs: session.started_at,
      sourceEndMs: rawEnd,
      mode: session.mode,
      durationSec: Math.round((endMs - startMs) / 1000),
    });
  }

  result.sort((a, b) => {
    if (a.startMs !== b.startMs) return a.startMs - b.startMs;
    if (a.endMs !== b.endMs) return a.endMs - b.endMs;
    return a.id.localeCompare(b.id);
  });

  return result;
}

/**
 * Slices timed ProjectedOccurrences into [dayStartMs, dayEndMs] TimeBlocks.
 * Uses `task.recurrence_rule_json` (not `is_virtual`) to identify recurring series.
 */
export function slicePlannedOccurrencesForDay(
  occurrences: ProjectedOccurrence[],
  taskMap: Record<string, Task>,
  dayStartMs: number,
  dayEndMs: number,
): TimeBlock[] {
  if (dayEndMs <= dayStartMs) return [];

  const result: TimeBlock[] = [];
  for (const occ of occurrences) {
    if (occ.start_at === null) continue;
    const rawEnd =
      occ.end_at !== null && occ.end_at > occ.start_at
        ? occ.end_at
        : occ.start_at + 30 * 60_000;
    const startMs = Math.max(occ.start_at, dayStartMs);
    const endMs = Math.min(rawEnd, dayEndMs);
    if (endMs <= startMs) continue;

    const task = taskMap[occ.task_id];
    result.push({
      id: `planned-${occ.task_id}-${occ.occurrence_key}-${dayStartMs}`,
      taskId: occ.task_id,
      occurrenceKey: occ.occurrence_key,
      title: task?.title ?? "未命名任务",
      kind: "planned",
      startMs,
      endMs,
      dayStartMs,
      startMinutes: (startMs - dayStartMs) / 60000,
      endMinutes: (endMs - dayStartMs) / 60000,
      sourceStartMs: occ.start_at,
      sourceEndMs: rawEnd,
      status: occ.status,
      priority: task?.priority ?? "none",
      isRecurring: Boolean(task?.recurrence_rule_json),
      durationSec: Math.round((rawEnd - occ.start_at) / 1000),
    });
  }

  result.sort((a, b) => {
    if (a.startMs !== b.startMs) return a.startMs - b.startMs;
    if (a.endMs !== b.endMs) return a.endMs - b.endMs;
    return a.id.localeCompare(b.id);
  });

  return result;
}

export type SpanPosition = "single" | "start" | "middle" | "end";

export function getSpanPositionForDate(
  occ: ProjectedOccurrence,
  task: Task | undefined,
  dateStr: string,
): SpanPosition | null {
  const isRecurring = Boolean(task?.recurrence_rule_json);
  if (!isRecurring && task?.start_date && task?.end_date && task.end_date > task.start_date) {
    if (dateStr < task.start_date || dateStr > task.end_date) return null;
    if (dateStr === task.start_date) return "start";
    if (dateStr === task.end_date) return "end";
    return "middle";
  }
  return occ.start_date === dateStr ? "single" : null;
}
