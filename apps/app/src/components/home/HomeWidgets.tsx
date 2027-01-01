import { useEffect, useMemo, useState } from "react";
import {
  Calendar,
  Check,
  Clock,
  Flame,
  Gift,
  Play,
  Sparkles,
  Target,
  Timer,
} from "lucide-react";
import {
  api,
  type FocusMode,
  type FocusStats,
  type HabitStatusItem,
  type Priority,
  type Task,
} from "../../lib/api";
import { isAndroidNative } from "../../lib/androidBridge";
import { useAiHubStore } from "../../stores/aiHubStore";
import { useAppStore, type CalendarMode } from "../../stores/appStore";
import { useEconomyStore } from "../../stores/economyStore";
import { useFocusStore } from "../../stores/focusStore";
import { DeskCalendarCard } from "../DeskCalendarCard";
import { AdaptiveBubble } from "./AdaptiveBubble";

const PRIORITY_RANK: Record<Priority, number> = {
  high: 0,
  medium: 1,
  low: 2,
  none: 3,
};

export function getLocalDayRangeMs(dateStr: string): [number, number] {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateStr);
  if (!match) {
    const now = new Date();
    const y = now.getFullYear();
    const m = now.getMonth();
    const d = now.getDate();
    return [new Date(y, m, d).getTime(), new Date(y, m, d + 1).getTime()];
  }
  const y = Number(match[1]);
  const m = Number(match[2]);
  const d = Number(match[3]);
  return [new Date(y, m - 1, d).getTime(), new Date(y, m - 1, d + 1).getTime()];
}

export function formatDurationShort(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  if (safe < 60) return "0 分钟";
  const hours = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  if (hours > 0) {
    return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
  }
  return `${mins} 分钟`;
}

function formatTimerClock(
  targetMinutes: number,
  elapsedSec: number,
  mode: FocusMode,
): string {
  const secs =
    mode === "countdown"
      ? Math.max(0, targetMinutes * 60 - elapsedSec)
      : Math.max(0, elapsedSec);
  const mins = Math.floor(secs / 60);
  const rem = secs % 60;
  return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

function formatTimeOfDay(ms: number): string {
  const dt = new Date(ms);
  return `${String(dt.getHours()).padStart(2, "0")}:${String(dt.getMinutes()).padStart(2, "0")}`;
}

function isSameLocalDate(ms: number, dateStr: string): boolean {
  const [start, end] = getLocalDayRangeMs(dateStr);
  return ms >= start && ms < end;
}

export function countOverdueTasks(tasks: Task[], todayDate: string): number {
  let count = 0;
  for (const task of tasks) {
    if (task.status !== "todo" || task.deleted_at !== null) continue;
    const dueAnchor = task.end_date ?? task.start_date;
    if (dueAnchor !== null && dueAnchor < todayDate) {
      count += 1;
    }
  }
  return count;
}

export function getTimedTasksForToday(tasks: Task[], todayDate: string): Task[] {
  return tasks
    .filter((task) => {
      if (task.deleted_at !== null || task.status === "deleted") return false;
      if (task.is_all_day || task.start_at === null) return false;
      return task.start_date === todayDate || isSameLocalDate(task.start_at, todayDate);
    })
    .sort((a, b) => (a.start_at ?? 0) - (b.start_at ?? 0));
}

export function pickHeroTask(tasks: Task[], todayDate: string): Task | null {
  const incomplete = tasks.filter(
    (task) => task.status === "todo" && task.deleted_at === null,
  );
  if (incomplete.length === 0) return null;
  const topLevel = incomplete.filter((task) => !task.parent_task_id);
  const pool = topLevel.length > 0 ? topLevel : incomplete;

  return [...pool].sort((a, b) => {
    const aDue = a.end_date ?? a.start_date;
    const bDue = b.end_date ?? b.start_date;
    const aOverdue = aDue !== null && aDue < todayDate ? 0 : 1;
    const bOverdue = bDue !== null && bDue < todayDate ? 0 : 1;
    if (aOverdue !== bOverdue) return aOverdue - bOverdue;

    const aTimed = a.start_at !== null && !a.is_all_day ? 0 : 1;
    const bTimed = b.start_at !== null && !b.is_all_day ? 0 : 1;
    if (aTimed !== bTimed) return aTimed - bTimed;
    if (aTimed === 0 && bTimed === 0 && a.start_at !== b.start_at) {
      return (a.start_at ?? 0) - (b.start_at ?? 0);
    }

    const pDiff = PRIORITY_RANK[a.priority] - PRIORITY_RANK[b.priority];
    if (pDiff !== 0) return pDiff;
    if (a.sort_order !== b.sort_order) return a.sort_order - b.sort_order;
    return a.created_at - b.created_at;
  })[0] ?? null;
}

export interface StatusStripProps {
  todayDate: string;
  activeTaskCount: number;
  habitsDone: number;
  habitsTotal: number;
  focusDurationSec: number;
}

export function StatusStrip({
  todayDate,
  activeTaskCount,
  habitsDone,
  habitsTotal,
  focusDurationSec,
}: StatusStripProps) {
  const setActiveView = useAppStore((s) => s.setActiveView);
  const aiStatus = useAiHubStore((s) => s.status);
  const requests = useAiHubStore((s) => s.requests);
  const proposals = useAiHubStore((s) => s.proposals);

  const aiConnected = Boolean(aiStatus?.last_seen);
  const pendingCount = useMemo(() => {
    const reqPending = requests.filter((r) => r.status === "pending").length;
    const propPending = proposals.filter((p) => p.status === "pending").length;
    return reqPending + propPending;
  }, [requests, proposals]);

  return (
    <div
      data-testid="home-status-strip"
      className="glass-card flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span
          className="font-semibold tabular-nums"
          style={{ color: "var(--text-primary)" }}
        >
          {todayDate}
        </span>
        <span
          className="tabular-nums"
          style={{ color: "var(--text-secondary)" }}
        >
          待办 {activeTaskCount}
        </span>
        <span
          className="tabular-nums"
          style={{ color: "var(--text-secondary)" }}
        >
          习惯 {habitsDone}/{habitsTotal}
        </span>
        <span
          className="inline-flex items-center gap-1 tabular-nums"
          style={{ color: "var(--text-secondary)" }}
        >
          <Timer size={12} style={{ color: "var(--accent)" }} />
          专注 {formatDurationShort(focusDurationSec)}
        </span>
      </div>

      <button
        type="button"
        onClick={() => void setActiveView({ key: "ai" })}
        className="faro-transition cloudy-press inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[0.6875rem] font-semibold hover:brightness-95"
        style={{
          borderColor: aiConnected ? "rgba(16, 185, 129, 0.35)" : "var(--border-subtle)",
          backgroundColor: aiConnected ? "rgba(16, 185, 129, 0.12)" : "var(--bg-elevated)",
          color: aiConnected ? "#059669" : "var(--text-secondary)",
        }}
      >
        <span>{aiConnected ? "AI ● 在线" : "AI 待连接"}</span>
        {pendingCount > 0 && (
          <span
            className="inline-flex min-w-4 items-center justify-center rounded-full px-1 text-[0.625rem] font-bold text-white tabular-nums"
            style={{ backgroundColor: "var(--accent)" }}
          >
            {pendingCount}
          </span>
        )}
      </button>
    </div>
  );
}

export interface FocusHeroWidgetProps {
  todayDate: string;
  tasks: Task[];
}

export function FocusHeroWidget({ todayDate, tasks }: FocusHeroWidgetProps) {
  const activeSession = useFocusStore((s) => s.activeSession);
  const mode = useFocusStore((s) => s.mode);
  const targetMinutes = useFocusStore((s) => s.targetMinutes);
  const elapsedSec = useFocusStore((s) => s.elapsedSec);
  const tick = useFocusStore((s) => s.tick);
  const setSelectedTaskId = useFocusStore((s) => s.setSelectedTaskId);
  const setTargetMinutes = useFocusStore((s) => s.setTargetMinutes);
  const startFocus = useFocusStore((s) => s.startFocus);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const completeTask = useAppStore((s) => s.completeTask);

  useEffect(() => {
    if (!activeSession) return;
    tick();
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [activeSession, tick]);

  const heroTask = useMemo(() => pickHeroTask(tasks, todayDate), [tasks, todayDate]);

  async function handleStartTaskFocus(task: Task) {
    setSelectedTaskId(task.id, task.title);
    await startFocus(task.title);
    await setActiveView({ key: "focus", tab: "timer" });
  }

  async function handleStartFreeFocus() {
    setSelectedTaskId("", "");
    setTargetMinutes(25);
    await startFocus("自由专注");
    await setActiveView({ key: "focus", tab: "timer" });
  }

  if (activeSession) {
    const displayClock = formatTimerClock(targetMinutes, elapsedSec, mode);
    return (
      <section
        data-testid="home-focus-hero"
        className="glass-card flex flex-wrap items-center justify-between gap-3 p-3.5"
        style={{
          borderColor: "rgba(var(--accent-rgb), 0.35)",
          backgroundImage:
            "linear-gradient(135deg, rgba(var(--accent-rgb), 0.14) 0%, rgba(var(--accent-rgb), 0.03) 65%, transparent 100%)",
        }}
      >
        <div className="min-w-0 flex-1">
          <p
            className="inline-flex items-center gap-1 text-[0.6875rem] font-semibold"
            style={{ color: "var(--accent)" }}
          >
            <Timer size={12} />
            正在专注
          </p>
          <p
            className="mt-0.5 truncate text-sm font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            {activeSession.title}
          </p>
        </div>

        <div className="flex shrink-0 items-center gap-2.5">
          <span
            data-testid="hero-focus-clock"
            className="text-xl font-bold tracking-tight tabular-nums"
            style={{ color: "var(--accent)" }}
          >
            {displayClock}
          </span>
          <button
            type="button"
            onClick={() => void setActiveView({ key: "focus", tab: "timer" })}
            className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full px-3 py-1.5 text-xs font-semibold text-white hover:brightness-105"
            style={{ backgroundColor: "var(--accent)" }}
          >
            进入专注
          </button>
        </div>
      </section>
    );
  }

  if (heroTask) {
    const dueAnchor = heroTask.end_date ?? heroTask.start_date;
    const isOverdue = dueAnchor !== null && dueAnchor < todayDate;
    const timeBadge =
      heroTask.start_at !== null && !heroTask.is_all_day
        ? formatTimeOfDay(heroTask.start_at)
        : isOverdue
          ? `逾期 · ${dueAnchor}`
          : dueAnchor ?? "今天";

    return (
      <section
        data-testid="home-focus-hero"
        className="glass-card flex flex-wrap items-center justify-between gap-3 p-3.5"
      >
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span
              className="inline-flex items-center gap-1 text-[0.6875rem] font-semibold"
              style={{ color: "var(--accent)" }}
            >
              <Target size={12} />
              当下聚焦
            </span>
            <span
              className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.625rem] font-medium tabular-nums"
              style={{
                backgroundColor: isOverdue
                  ? "rgba(239, 68, 68, 0.14)"
                  : "var(--bg-hover)",
                color: isOverdue ? "#ef4444" : "var(--text-secondary)",
              }}
            >
              <Clock size={10} />
              {timeBadge}
            </span>
          </div>
          <p
            className="mt-1 truncate text-sm font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            {heroTask.title}
          </p>
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          <button
            type="button"
            onClick={() => void handleStartTaskFocus(heroTask)}
            className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full px-3 py-1.5 text-xs font-semibold text-white hover:brightness-105"
            style={{ backgroundColor: "var(--accent)" }}
          >
            <Play size={11} />
            开始专注
          </button>
          <button
            type="button"
            onClick={() => void completeTask(heroTask.id).catch(() => {})}
            className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full border px-2.5 py-1.5 text-xs font-medium hover:bg-black/5 dark:hover:bg-white/10"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-primary)",
            }}
          >
            <Check size={12} />
            完成
          </button>
        </div>
      </section>
    );
  }

  return (
    <section
      data-testid="home-focus-hero"
      className="glass-card flex flex-wrap items-center justify-between gap-3 p-3.5"
    >
      <div className="min-w-0 flex-1">
        <p
          className="text-[0.6875rem] font-semibold"
          style={{ color: "#10b981" }}
        >
          节奏从容
        </p>
        <p
          className="mt-0.5 text-sm font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          今日待办已清空，享受留白时刻
        </p>
      </div>
      <button
        type="button"
        onClick={() => void handleStartFreeFocus()}
        className="faro-transition cloudy-press inline-flex shrink-0 items-center gap-1 rounded-full px-3 py-1.5 text-xs font-semibold text-white hover:brightness-105"
        style={{ backgroundColor: "var(--accent)" }}
      >
        <Play size={11} />
        开始 25 分钟自由专注
      </button>
    </section>
  );
}

export interface DateTimelineWidgetProps {
  todayDate: string;
  tasks: Task[];
  completedCount: number;
  totalCount: number;
  onOpenCalendar?: (dateStr: string, mode?: CalendarMode) => void;
}

export function DateTimelineWidget({
  todayDate,
  tasks,
  completedCount,
  totalCount,
  onOpenCalendar,
}: DateTimelineWidgetProps) {
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    const timer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 60_000);
    return () => window.clearInterval(timer);
  }, []);

  const timedTasks = useMemo(
    () => getTimedTasksForToday(tasks, todayDate),
    [tasks, todayDate],
  );

  const nowTimeLabel = formatTimeOfDay(nowMs);
  const nowInsertIndex = useMemo(() => {
    const idx = timedTasks.findIndex((t) => (t.start_at ?? 0) > nowMs);
    return idx === -1 ? timedTasks.length : idx;
  }, [timedTasks, nowMs]);

  return (
    <section
      data-testid="home-date-timeline"
      className="flex flex-col gap-2"
    >
      <DeskCalendarCard
        compact
        todayDate={todayDate}
        completedCount={completedCount}
        totalCount={totalCount}
        onOpenCalendar={onOpenCalendar}
      />

      <div className="glass-card flex flex-col gap-1.5 p-2.5">
        <div className="flex items-center justify-between gap-2 px-0.5">
          <span
            className="inline-flex items-center gap-1 text-[0.6875rem] font-semibold"
            style={{ color: "var(--text-secondary)" }}
          >
            <Clock size={11} style={{ color: "var(--accent)" }} />
            今日时间轴
          </span>
          <button
            type="button"
            onClick={() => onOpenCalendar?.(todayDate, "day")}
            className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--accent)" }}
          >
            <Calendar size={10} />
            查看全天日程
          </button>
        </div>

        {timedTasks.length === 0 ? (
          <div className="space-y-1.5 px-1 py-1">
            <div
              data-testid="timeline-now-marker"
              className="flex items-center gap-2 text-[0.625rem] tabular-nums"
              style={{ color: "var(--accent)" }}
            >
              <span
                className="h-1.5 w-1.5 rounded-full"
                style={{ backgroundColor: "var(--accent)" }}
              />
              <span>现在 {nowTimeLabel}</span>
              <span
                className="h-px flex-1"
                style={{ backgroundColor: "rgba(var(--accent-rgb), 0.3)" }}
              />
            </div>
            <p
              className="text-[0.6875rem]"
              style={{ color: "var(--text-tertiary)" }}
            >
              今天暂无定时日程
            </p>
          </div>
        ) : (
          <div className="flex flex-col gap-1">
            {timedTasks.map((task, idx) => {
              const timeStr = task.start_at !== null ? formatTimeOfDay(task.start_at) : "";
              return (
                <div key={task.id} className="flex flex-col gap-1">
                  {idx === nowInsertIndex && (
                    <div
                      data-testid="timeline-now-marker"
                      className="flex items-center gap-1.5 px-1 text-[0.625rem] tabular-nums"
                      style={{ color: "var(--accent)" }}
                    >
                      <span
                        className="h-1.5 w-1.5 shrink-0 rounded-full"
                        style={{ backgroundColor: "var(--accent)" }}
                      />
                      <span>{nowTimeLabel}</span>
                      <span
                        className="h-px flex-1"
                        style={{ backgroundColor: "rgba(var(--accent-rgb), 0.35)" }}
                      />
                    </div>
                  )}
                  <button
                    type="button"
                    onClick={() => onOpenCalendar?.(todayDate, "day")}
                    className="faro-transition flex items-center gap-2 rounded-lg px-2 py-1 text-left hover:bg-black/5 dark:hover:bg-white/10"
                  >
                    <span
                      className="w-10 shrink-0 text-[0.6875rem] font-semibold tabular-nums"
                      style={{ color: "var(--accent)" }}
                    >
                      {timeStr}
                    </span>
                    <span
                      className={`min-w-0 flex-1 truncate text-xs ${
                        task.status === "done" ? "line-through opacity-55" : ""
                      }`}
                      style={{ color: "var(--text-primary)" }}
                    >
                      {task.title}
                    </span>
                  </button>
                </div>
              );
            })}
            {nowInsertIndex === timedTasks.length && (
              <div
                data-testid="timeline-now-marker"
                className="flex items-center gap-1.5 px-1 text-[0.625rem] tabular-nums"
                style={{ color: "var(--accent)" }}
              >
                <span
                  className="h-1.5 w-1.5 shrink-0 rounded-full"
                  style={{ backgroundColor: "var(--accent)" }}
                />
                <span>{nowTimeLabel}</span>
                <span
                  className="h-px flex-1"
                  style={{ backgroundColor: "rgba(var(--accent-rgb), 0.35)" }}
                />
              </div>
            )}
          </div>
        )}
      </div>
    </section>
  );
}

export interface HabitsBubbleProps {
  todayDate: string;
  habits?: HabitStatusItem[];
  onCheckin?: (habitId: string) => void;
  pinned?: boolean;
  onTogglePin?: () => void;
}

export function HabitsBubble({
  todayDate,
  habits: externalHabits,
  onCheckin,
  pinned,
  onTogglePin,
}: HabitsBubbleProps) {
  const setActiveView = useAppStore((s) => s.setActiveView);
  const dataVersion = useAppStore((s) => s.dataVersion);
  const bumpDataVersion = useAppStore((s) => s.bumpDataVersion);
  const [localHabits, setLocalHabits] = useState<HabitStatusItem[]>([]);

  useEffect(() => {
    if (externalHabits !== undefined) return;
    if (typeof api.habitsStatus !== "function") return;
    let active = true;
    void api
      .habitsStatus(todayDate)
      .then((list) => {
        if (active && Array.isArray(list)) {
          setLocalHabits(list);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [externalHabits, todayDate, dataVersion]);

  const items = externalHabits ?? localHabits;
  const doneCount = items.filter((item) => item.completed).length;
  const pendingCount = items.length - doneCount;

  async function handleCheckin(habitId: string) {
    if (onCheckin) {
      onCheckin(habitId);
      return;
    }
    if (typeof api.habitCheckin !== "function") return;
    try {
      await api.habitCheckin(habitId, todayDate, 1);
      bumpDataVersion();
      if (typeof api.habitsStatus === "function") {
        const next = await api.habitsStatus(todayDate);
        if (Array.isArray(next)) setLocalHabits(next);
      }
    } catch {
      // Non-blocking quick check-in.
    }
  }

  return (
    <AdaptiveBubble
      id="habits"
      title="每日习惯"
      icon={<Flame size={13} />}
      itemCount={items.length}
      actionableCount={pendingCount}
      summaryText={`已完成 ${doneCount}/${items.length}`}
      pinned={pinned}
      onTogglePin={onTogglePin}
      onNavigate={() => void setActiveView({ key: "focus", tab: "habits" })}
    >
      {items.length === 0 ? (
        <p className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
          尚未创建习惯，点击标题前往添加
        </p>
      ) : (
        <div className="flex flex-col gap-1.5">
          {items.slice(0, 4).map((item) => (
            <div
              key={item.habit.id}
              className="flex items-center justify-between gap-2 rounded-lg px-2 py-1"
              style={{ backgroundColor: "var(--bg-hover)" }}
            >
              <div className="min-w-0 flex-1">
                <p
                  className={`truncate text-xs font-medium ${
                    item.completed ? "line-through opacity-55" : ""
                  }`}
                  style={{ color: "var(--text-primary)" }}
                >
                  {item.habit.name}
                </p>
                <p
                  className="text-[0.625rem] tabular-nums"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  {item.today_count}/{item.habit.target_count} · 连击 {item.current_streak} 天
                </p>
              </div>
              <button
                type="button"
                aria-label={`打卡 ${item.habit.name}`}
                onClick={() => void handleCheckin(item.habit.id)}
                className="faro-transition cloudy-press flex h-6 w-6 shrink-0 items-center justify-center rounded-full"
                style={{
                  backgroundColor: item.completed ? "#10b981" : "var(--accent-soft)",
                  color: item.completed ? "#ffffff" : "var(--accent)",
                }}
              >
                <Check size={12} />
              </button>
            </div>
          ))}
        </div>
      )}
    </AdaptiveBubble>
  );
}

export interface RewardsBubbleProps {
  pinned?: boolean;
  onTogglePin?: () => void;
}

export function RewardsBubble({ pinned, onTogglePin }: RewardsBubbleProps) {
  const setActiveView = useAppStore((s) => s.setActiveView);
  const summary = useEconomyStore((s) => s.summary);
  const wishes = useEconomyStore((s) => s.wishes);

  const spend = summary?.spend_balance ?? 0;
  const t3Pct = summary?.t3_progress_pct ?? 0;
  const lockedT3 = summary?.locked_t3_wish ?? null;
  const activeWishes = useMemo(
    () => wishes.filter((w) => w.status === "active" || w.status === "locked_t3"),
    [wishes],
  );
  const secondaryWishes = useMemo(
    () => (lockedT3 ? activeWishes.filter((w) => w.id !== lockedT3.id) : activeWishes),
    [activeWishes, lockedT3],
  );
  const itemCount =
    activeWishes.length > 0 || lockedT3
      ? Math.max(activeWishes.length, lockedT3 ? 1 : 0)
      : spend > 0 || t3Pct > 0
        ? 1
        : 0;
  const actionableCount = lockedT3 ? 1 : 0;

  return (
    <AdaptiveBubble
      id="rewards"
      title="奖励池"
      icon={<Gift size={13} />}
      itemCount={itemCount}
      actionableCount={actionableCount}
      summaryText={`消费池 ${spend} · 梦想 ${t3Pct}%`}
      pinned={pinned}
      onTogglePin={onTogglePin}
      onNavigate={() => void setActiveView({ key: "focus", tab: "rewards" })}
    >
      <div className="space-y-2">
        {lockedT3 && (
          <div className="space-y-1">
            <div className="flex items-center justify-between gap-2 text-[0.6875rem]">
              <span
                className="truncate font-medium"
                style={{ color: "var(--text-primary)" }}
              >
                {lockedT3.title}
              </span>
              <span
                className="shrink-0 font-semibold tabular-nums"
                style={{ color: "var(--accent)" }}
              >
                {t3Pct}%
              </span>
            </div>
            <div
              className="h-1.5 w-full overflow-hidden rounded-full"
              style={{ backgroundColor: "var(--bg-hover)" }}
            >
              <div
                className="h-full rounded-full"
                style={{
                  width: `${Math.min(100, Math.max(0, t3Pct))}%`,
                  backgroundColor: "var(--accent)",
                }}
              />
            </div>
          </div>
        )}

        {secondaryWishes.length === 0 ? (
          !lockedT3 && (
            <p className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
              暂无进行中的心愿
            </p>
          )
        ) : (
          <div className="flex flex-col gap-1">
            {secondaryWishes.slice(0, 3).map((wish) => (
              <div
                key={wish.id}
                className="flex items-center justify-between gap-2 rounded-lg px-2 py-1 text-[0.6875rem]"
                style={{ backgroundColor: "var(--bg-hover)" }}
              >
                <span className="truncate" style={{ color: "var(--text-primary)" }}>
                  {wish.title}
                </span>
                <span
                  className="shrink-0 tabular-nums"
                  style={{ color: "var(--text-secondary)" }}
                >
                  {wish.cost}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>
    </AdaptiveBubble>
  );
}

export interface AiBubbleProps {
  todayDate: string;
  pinned?: boolean;
  onTogglePin?: () => void;
}

export function AiBubble({ todayDate, pinned, onTogglePin }: AiBubbleProps) {
  const androidMode = isAndroidNative();
  const setActiveView = useAppStore((s) => s.setActiveView);
  const status = useAiHubStore((s) => s.status);
  const requests = useAiHubStore((s) => s.requests);
  const proposals = useAiHubStore((s) => s.proposals);
  const createRequest = useAiHubStore((s) => s.createRequest);
  const [submitting, setSubmitting] = useState(false);

  const connected = Boolean(status?.last_seen);
  const pendingRequests = requests.filter((r) => r.status === "pending").length;
  const pendingProposals = proposals.filter((p) => p.status === "pending").length;
  const pendingCount = pendingRequests + pendingProposals;

  const itemCount = androidMode ? 0 : pendingCount > 0 ? pendingCount : connected ? 1 : 0;
  const actionableCount = androidMode ? 0 : pendingCount > 0 ? pendingCount : connected ? 1 : 0;

  async function handlePlanToday() {
    if (androidMode) {
      await setActiveView({ key: "ai" });
      return;
    }
    if (submitting) return;
    setSubmitting(true);
    try {
      await createRequest("帮我规划今天的日程安排", "request", { date: todayDate });
    } catch {
      // Errors surface inside AI Hub.
    } finally {
      setSubmitting(false);
      await setActiveView({ key: "ai" });
    }
  }

  return (
    <AdaptiveBubble
      id="ai"
      title="AI 助手"
      icon={<Sparkles size={13} />}
      itemCount={itemCount}
      actionableCount={actionableCount}
      summaryText={
        androidMode ? "桌面端运行 · 只读活动" : `${connected ? "在线" : "待连接"} · 待处理 ${pendingCount}`
      }
      pinned={pinned}
      onTogglePin={onTogglePin}
      onNavigate={() => void setActiveView({ key: "ai" })}
    >
      {androidMode ? (
        <div className="space-y-2">
          <p className="text-[0.6875rem] leading-relaxed" style={{ color: "var(--text-secondary)" }}>
            AI 中枢与 MCP 运行在 Windows 桌面端，点击查看本机 AI 活动记录。
          </p>
          <button
            type="button"
            onClick={() => void setActiveView({ key: "ai" })}
            className="faro-transition cloudy-press flex w-full items-center justify-center gap-1.5 rounded-full border px-3 py-1.5 text-xs font-medium hover:brightness-95"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-primary)",
            }}
          >
            查看 AI 活动
          </button>
        </div>
      ) : (
        <div className="space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-1.5 text-[0.6875rem]">
            <span
              className="inline-flex items-center gap-1.5 font-medium"
              style={{ color: connected ? "#059669" : "var(--text-secondary)" }}
            >
              <span
                className="h-1.5 w-1.5 rounded-full"
                style={{ backgroundColor: connected ? "#10b981" : "var(--text-tertiary)" }}
              />
              {connected ? "已连接" : "待连接"}
            </span>
            <span
              className="tabular-nums"
              style={{ color: "var(--text-secondary)" }}
            >
              请求 {pendingRequests} · 提案 {pendingProposals}
            </span>
          </div>

          <button
            type="button"
            disabled={submitting}
            onClick={() => void handlePlanToday()}
            className="faro-transition cloudy-press flex w-full items-center justify-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-semibold text-white hover:brightness-105 disabled:opacity-50"
            style={{ backgroundColor: "var(--accent)" }}
          >
            <Sparkles size={12} />
            让 AI 规划今天
          </button>
        </div>
      )}
    </AdaptiveBubble>
  );
}

export function useHomeWidgetStats(todayDate: string, dataVersion: number): {
  habits: HabitStatusItem[];
  focusStats: FocusStats | null;
  refreshHabits: () => Promise<void>;
} {
  const [habits, setHabits] = useState<HabitStatusItem[]>([]);
  const [focusStats, setFocusStats] = useState<FocusStats | null>(null);

  const refreshHabits = async () => {
    if (typeof api.habitsStatus !== "function") return;
    try {
      const list = await api.habitsStatus(todayDate);
      if (Array.isArray(list)) {
        setHabits(list);
      }
    } catch {
      // Keep previous state non-blockingly.
    }
  };

  useEffect(() => {
    let active = true;

    if (typeof api.habitsStatus === "function") {
      void api
        .habitsStatus(todayDate)
        .then((list) => {
          if (active && Array.isArray(list)) {
            setHabits(list);
          }
        })
        .catch(() => {});
    }

    if (typeof api.focusStats === "function") {
      const [startMs, endMs] = getLocalDayRangeMs(todayDate);
      void api
        .focusStats(startMs, endMs)
        .then((stats) => {
          if (active && stats) {
            setFocusStats(stats);
          }
        })
        .catch(() => {});
    }

    return () => {
      active = false;
    };
  }, [todayDate, dataVersion]);

  useEffect(() => {
    const economy = useEconomyStore.getState();
    if (economy.summary === null) {
      void economy.refreshSummary(todayDate);
    }
    if (typeof api.wishList === "function") {
      void economy.refreshWishes(false);
    }
  }, [todayDate, dataVersion]);

  return { habits, focusStats, refreshHabits };
}
