import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { motion } from "motion/react";
import { Check, Flame, Sparkles } from "lucide-react";
import {
  api,
  onDataChanged,
  type HabitSection,
  type HabitStatusItem,
} from "../lib/api";
import { getLocalDateString } from "../stores/appStore";
import { SPRING_BOUNCY } from "../components/MotionPrimitives";
import { WidgetShell } from "./WidgetShell";

const SECTION_META: Array<{ key: HabitSection; label: string }> = [
  { key: "morning", label: "早间" },
  { key: "afternoon", label: "午间" },
  { key: "evening", label: "晚间" },
  { key: "anytime", label: "全天" },
];

export function HabitsWidget() {
  const todayDate = getLocalDateString();
  const [items, setItems] = useState<HabitStatusItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const seqRef = useRef(0);

  const loadHabits = useCallback(async () => {
    const seq = ++seqRef.current;
    setLoading(true);
    try {
      const list = await api.habitsStatus(todayDate);
      if (seq !== seqRef.current) return;
      setItems(list);
      setError(null);
    } catch (err) {
      if (seq !== seqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      if (seq === seqRef.current) setLoading(false);
    }
  }, [todayDate]);

  useEffect(() => {
    void loadHabits();
  }, [loadHabits]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void onDataChanged(() => {
      if (active) void loadHabits();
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
  }, [loadHabits]);

  const completedCount = useMemo(
    () => items.filter((i) => i.completed).length,
    [items],
  );
  const totalCount = items.length;
  const ratio = totalCount > 0 ? completedCount / totalCount : 0;

  const grouped = useMemo(() => {
    const map: Record<HabitSection, HabitStatusItem[]> = {
      morning: [],
      afternoon: [],
      evening: [],
      anytime: [],
    };
    for (const item of items) {
      map[item.habit.section].push(item);
    }
    return SECTION_META.map((sec) => ({
      ...sec,
      items: map[sec.key].sort(
        (a, b) => a.habit.sort_order - b.habit.sort_order || a.habit.created_at - b.habit.created_at,
      ),
    })).filter((sec) => sec.items.length > 0);
  }, [items]);

  async function handleToggle(item: HabitStatusItem) {
    if (busyId) return;
    setBusyId(item.habit.id);
    try {
      const delta = item.completed ? -1 : 1;
      await api.habitCheckin(item.habit.id, todayDate, delta);
      await loadHabits();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  }

  const radius = 16;
  const circumference = 2 * Math.PI * radius;
  const dashOffset = circumference * (1 - ratio);

  return (
    <WidgetShell
      kind="habits"
      title="习惯打卡"
      icon={<Sparkles size={14} />}
      onRefresh={() => void loadHabits()}
      refreshing={loading}
      bodyClassName="flex flex-col"
    >
      {/* Daily completion progress ring summary */}
      <div
        className="flex shrink-0 items-center justify-between border-b px-3 py-2.5"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <div className="flex items-center gap-2.5">
          <div className="relative h-10 w-10 shrink-0">
            <svg width="40" height="40" viewBox="0 0 40 40" className="-rotate-90">
              <circle
                cx="20"
                cy="20"
                r={radius}
                fill="none"
                stroke="var(--border-subtle)"
                strokeWidth="3.5"
              />
              <circle
                cx="20"
                cy="20"
                r={radius}
                fill="none"
                stroke="#10b981"
                strokeWidth="3.5"
                strokeLinecap="round"
                strokeDasharray={circumference}
                strokeDashoffset={dashOffset}
                style={{ transition: "stroke-dashoffset 320ms ease" }}
              />
            </svg>
            <span className="absolute inset-0 flex items-center justify-center text-[10px] font-semibold tabular-nums">
              {Math.round(ratio * 100)}%
            </span>
          </div>
          <div>
            <div className="text-xs font-semibold">今日进度</div>
            <div
              className="text-[11px] tabular-nums"
              style={{ color: "var(--text-secondary)" }}
            >
              {completedCount} / {totalCount}
            </div>
          </div>
        </div>
      </div>

      {error && (
        <div
          role="alert"
          className="mx-2.5 mt-2 rounded-lg px-2.5 py-1 text-[11px]"
          style={{ backgroundColor: "rgba(239, 68, 68, 0.12)", color: "#ef4444" }}
        >
          {error}
        </div>
      )}

      <div className="custom-scrollbar min-h-0 flex-1 overflow-y-auto px-2.5 py-2">
        {grouped.length === 0 ? (
          <div
            className="flex h-full items-center justify-center py-8 text-xs"
            style={{ color: "var(--text-tertiary)" }}
          >
            今日暂无习惯打卡项
          </div>
        ) : (
          <div className="space-y-3">
            {grouped.map((sec) => (
              <div key={sec.key}>
                <div
                  className="mb-1.5 px-0.5 text-[10px] font-semibold uppercase tracking-wide"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  {sec.label}
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {sec.items.map((item) => {
                    const accent = item.habit.color || "#10b981";
                    return (
                      <motion.button
                        key={item.habit.id}
                        type="button"
                        whileTap={{ scale: 0.93 }}
                        transition={SPRING_BOUNCY}
                        disabled={busyId === item.habit.id}
                        onClick={() => void handleToggle(item)}
                        className="dida-transition inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1.5 text-xs font-medium disabled:opacity-50"
                        style={{
                          borderColor: item.completed ? accent : "var(--border-subtle)",
                          backgroundColor: item.completed ? accent : "var(--bg-elevated)",
                          color: item.completed ? "#fff" : "var(--text-primary)",
                        }}
                      >
                        <span
                          className="flex h-4 w-4 items-center justify-center rounded-full"
                          style={{
                            backgroundColor: item.completed
                              ? "rgba(255,255,255,0.22)"
                              : "var(--bg-hover)",
                          }}
                        >
                          {item.completed && <Check size={10} strokeWidth={3} />}
                        </span>
                        <span className="max-w-[140px] truncate">{item.habit.name}</span>
                        {item.habit.target_count > 1 && (
                          <span className="text-[10px] opacity-80 tabular-nums">
                            {item.today_count}/{item.habit.target_count}
                          </span>
                        )}
                        {item.current_streak > 0 && (
                          <span
                            className="inline-flex items-center gap-0.5 text-[10px] opacity-80 tabular-nums"
                            title={`连续 ${item.current_streak} 天`}
                          >
                            <Flame size={9} />
                            {item.current_streak}
                          </span>
                        )}
                      </motion.button>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </WidgetShell>
  );
}
