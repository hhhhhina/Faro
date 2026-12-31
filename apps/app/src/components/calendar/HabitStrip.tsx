import { useState } from "react";
import { Check, Flame, Minus, Sparkles } from "lucide-react";
import type { HabitStatusItem } from "../../lib/api";

export interface HabitStripProps {
  date: string;
  items: HabitStatusItem[];
  onCheckin: (habitId: string, date: string, delta: number) => Promise<void> | void;
  loading?: boolean;
}

export function HabitStrip({ date, items, onCheckin, loading = false }: HabitStripProps) {
  const [busyHabitId, setBusyHabitId] = useState<string | null>(null);
  const completedCount = items.filter((item) => item.completed).length;

  async function handleCheck(habitId: string, delta: number) {
    if (busyHabitId === habitId) return;
    setBusyHabitId(habitId);
    try {
      await onCheckin(habitId, date, delta);
    } catch {
      // Error feedback is handled by parent CalendarView
    } finally {
      setBusyHabitId((cur) => (cur === habitId ? null : cur));
    }
  }

  return (
    <aside
      data-testid="habit-strip"
      aria-label="习惯打卡条"
      className="glass-card faro-transition flex shrink-0 flex-wrap items-center gap-2.5 px-3.5 py-2"
      style={{ borderRadius: "var(--radius-card)" }}
    >
      <div className="flex shrink-0 items-center gap-1.5 pr-1">
        <Sparkles size={13} style={{ color: "var(--accent)" }} />
        <span className="text-xs font-semibold" style={{ color: "var(--text-primary)" }}>
          习惯打卡条
        </span>
        <span
          className="rounded-full px-1.5 py-0.5 text-[0.6875rem] font-medium"
          style={{
            backgroundColor: "var(--bg-hover)",
            color: "var(--text-secondary)",
          }}
        >
          {date.slice(5)}
        </span>
        {items.length > 0 && (
          <span
            className="text-[0.6875rem]"
            style={{ color: "var(--text-tertiary)" }}
          >
            {completedCount}/{items.length}
          </span>
        )}
      </div>

      {loading && items.length === 0 ? (
        <span className="text-xs" style={{ color: "var(--text-tertiary)" }}>
          加载中...
        </span>
      ) : items.length === 0 ? (
        <span className="text-xs" style={{ color: "var(--text-tertiary)" }}>
          当天暂无活跃习惯
        </span>
      ) : (
        <div className="custom-scrollbar flex min-w-0 flex-1 items-center gap-2 overflow-x-auto py-0.5">
          {items.map((item) => {
            const { habit, today_count, completed, current_streak } = item;
            const accent = habit.color || "var(--accent)";
            const isBusy = busyHabitId === habit.id;
            const tapDelta =
              habit.target_count === 1 && completed ? -1 : 1;

            return (
              <div
                key={habit.id}
                data-testid={`habit-strip-item-${habit.id}`}
                className="faro-transition flex shrink-0 items-center gap-1 rounded-full border py-1 pl-2 pr-1.5"
                style={{
                  backgroundColor: completed
                    ? "var(--accent-soft)"
                    : "var(--bg-elevated)",
                  borderColor: completed ? accent : "var(--border-subtle)",
                }}
              >
                <button
                  type="button"
                  disabled={isBusy}
                  aria-label={`${completed && habit.target_count === 1 ? "取消打卡" : "打卡"} ${habit.name}`}
                  onClick={() => void handleCheck(habit.id, tapDelta)}
                  className="faro-transition flex items-center gap-1.5 text-left disabled:opacity-60"
                >
                  <span
                    className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full border-[1.75px]"
                    style={{
                      borderColor: accent,
                      backgroundColor: completed ? accent : "transparent",
                      color: "#fff",
                    }}
                  >
                    {completed && <Check size={10} strokeWidth={3} />}
                  </span>
                  <span
                    className="max-w-[9rem] truncate text-xs font-medium"
                    style={{
                      color: "var(--text-primary)",
                      opacity: completed ? 0.78 : 1,
                    }}
                  >
                    {habit.name}
                  </span>
                  <span
                    className="rounded px-1 py-0.5 text-[0.6875rem] tabular-nums"
                    style={{
                      backgroundColor: "var(--bg-hover)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    {today_count}/{habit.target_count}
                  </span>
                </button>

                {current_streak > 0 && (
                  <span
                    className="inline-flex items-center gap-0.5 px-1 text-[0.6875rem] tabular-nums"
                    style={{ color: "var(--text-tertiary)" }}
                    title={`连续 ${current_streak} 天`}
                  >
                    <Flame size={10} style={{ color: "#f59e0b" }} />
                    {current_streak}
                  </span>
                )}

                {habit.target_count > 1 && today_count > 0 && (
                  <button
                    type="button"
                    disabled={isBusy}
                    aria-label={`减少打卡 ${habit.name}`}
                    onClick={() => void handleCheck(habit.id, -1)}
                    className="faro-transition flex h-4 w-4 items-center justify-center rounded-full hover:bg-black/10 dark:hover:bg-white/10"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    <Minus size={10} />
                  </button>
                )}
              </div>
            );
          })}
        </div>
      )}
    </aside>
  );
}
