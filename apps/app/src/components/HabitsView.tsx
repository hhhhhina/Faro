import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Archive,
  Bell,
  Check,
  Flame,
  Minus,
  Moon,
  Pencil,
  Plus,
  Sparkles,
  Sun,
  Sunrise,
  X,
} from "lucide-react";
import {
  api,
  onDataChanged,
  type HabitFrequency,
  type HabitSection,
  type HabitStatusItem,
} from "../lib/api";
import { useAppStore } from "../stores/appStore";
import { SPRING_BOUNCY, SPRING_SMOOTH, SPRING_SNAPPY } from "./MotionPrimitives";

export interface HabitsViewProps {
  refreshSignal?: number;
}

interface SectionMeta {
  key: HabitSection;
  label: string;
  subtitle: string;
  icon: ReactNode;
  accent: string;
}

const SECTION_ORDER: SectionMeta[] = [
  {
    key: "morning",
    label: "早间",
    subtitle: "轻盈开启一天",
    icon: <Sunrise size={16} />,
    accent: "#f59e0b",
  },
  {
    key: "afternoon",
    label: "午间",
    subtitle: "保持平稳节奏",
    icon: <Sun size={16} />,
    accent: "#0ea5e9",
  },
  {
    key: "evening",
    label: "晚间",
    subtitle: "舒缓收束身心",
    icon: <Moon size={16} />,
    accent: "#6366f1",
  },
  {
    key: "anytime",
    label: "全天",
    subtitle: "随时完成即可",
    icon: <Sparkles size={16} />,
    accent: "#10b981",
  },
];

const WEEKDAY_OPTIONS = [
  { value: 1, label: "一" },
  { value: 2, label: "二" },
  { value: 3, label: "三" },
  { value: 4, label: "四" },
  { value: 5, label: "五" },
  { value: 6, label: "六" },
  { value: 7, label: "日" },
];

const COLOR_SWATCHES = [
  "#10b981",
  "#3b82f6",
  "#6366f1",
  "#0ea5e9",
  "#f59e0b",
  "#d97706",
  "#14b8a6",
  "#8b5cf6",
];

type FrequencyKind = "daily" | "weekdays" | "times_per_week";

interface HabitFormState {
  editingId: string | null;
  name: string;
  section: HabitSection;
  frequencyKind: FrequencyKind;
  weekdays: number[];
  timesPerWeek: number;
  targetCount: number;
  color: string;
  reminderEnabled: boolean;
  reminderTime: string;
}

const DEFAULT_FORM: HabitFormState = {
  editingId: null,
  name: "",
  section: "morning",
  frequencyKind: "daily",
  weekdays: [1, 2, 3, 4, 5],
  timesPerWeek: 3,
  targetCount: 1,
  color: "#10b981",
  reminderEnabled: false,
  reminderTime: "08:00",
};

function formatFrequencyLabel(freq: HabitFrequency): string {
  if (freq === "daily") return "每天";
  if ("weekdays" in freq) {
    const names = [...freq.weekdays]
      .sort((a, b) => a - b)
      .map((d) => WEEKDAY_OPTIONS.find((w) => w.value === d)?.label ?? String(d));
    return `每周${names.join("、")}`;
  }
  return `每周 ${freq.times_per_week} 次`;
}

function parseFormFromItem(item: HabitStatusItem): HabitFormState {
  const { habit } = item;
  let frequencyKind: FrequencyKind = "daily";
  let weekdays = [1, 2, 3, 4, 5];
  let timesPerWeek = 3;
  if (habit.frequency !== "daily") {
    if ("weekdays" in habit.frequency) {
      frequencyKind = "weekdays";
      weekdays = habit.frequency.weekdays.length > 0 ? [...habit.frequency.weekdays] : [1, 2, 3, 4, 5];
    } else {
      frequencyKind = "times_per_week";
      timesPerWeek = habit.frequency.times_per_week;
    }
  }
  return {
    editingId: habit.id,
    name: habit.name,
    section: habit.section,
    frequencyKind,
    weekdays,
    timesPerWeek,
    targetCount: Math.max(1, habit.target_count),
    color: habit.color || "#10b981",
    reminderEnabled: Boolean(habit.reminder_time),
    reminderTime: habit.reminder_time || "08:00",
  };
}

function buildFrequencyPayload(form: HabitFormState): HabitFrequency {
  if (form.frequencyKind === "weekdays") {
    const days = form.weekdays.length > 0 ? [...form.weekdays].sort((a, b) => a - b) : [1];
    return { weekdays: days };
  }
  if (form.frequencyKind === "times_per_week") {
    return { times_per_week: Math.min(7, Math.max(1, Math.round(form.timesPerWeek))) };
  }
  return "daily";
}

export function HabitsView({ refreshSignal }: HabitsViewProps = {}) {
  const todayDate = useAppStore((s) => s.todayDate);
  const storeDataVersion = useAppStore((s) => s.dataVersion);
  const effectiveSignal = refreshSignal ?? storeDataVersion;

  const [items, setItems] = useState<HabitStatusItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [form, setForm] = useState<HabitFormState>(DEFAULT_FORM);
  const [saving, setSaving] = useState(false);

  const fetchSeqRef = useRef(0);
  const prevSignalRef = useRef<number>(effectiveSignal);

  const loadHabits = useCallback(async () => {
    const seq = ++fetchSeqRef.current;
    setLoading(true);
    try {
      const list = await api.habitsStatus(todayDate);
      if (seq !== fetchSeqRef.current) return;
      setItems(list);
      setError(null);
      setLoading(false);
    } catch (err) {
      if (seq !== fetchSeqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
      setLoading(false);
    }
  }, [todayDate]);

  useEffect(() => {
    void loadHabits();
  }, [loadHabits]);

  useEffect(() => {
    if (prevSignalRef.current !== effectiveSignal) {
      prevSignalRef.current = effectiveSignal;
      void loadHabits();
    }
  }, [effectiveSignal, loadHabits]);

  useEffect(() => {
    if (refreshSignal !== undefined) return;
    let active = true;
    let unlisten: (() => void) | undefined;
    void onDataChanged(() => {
      if (active) {
        void loadHabits();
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
  }, [refreshSignal, loadHabits]);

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
    for (const key of Object.keys(map) as HabitSection[]) {
      map[key].sort(
        (a, b) =>
          a.habit.sort_order - b.habit.sort_order ||
          a.habit.created_at - b.habit.created_at,
      );
    }
    return map;
  }, [items]);

  const totalCount = items.length;
  const doneCount = items.filter((item) => item.completed).length;

  async function handleCheckin(habitId: string, delta: number) {
    if (busyId === habitId) return;
    setBusyId(habitId);
    setError(null);
    try {
      const updated = await api.habitCheckin(habitId, todayDate, delta);
      setItems((prev) =>
        prev.map((item) => (item.habit.id === habitId ? updated : item)),
      );
      useAppStore.getState().bumpDataVersion();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId((cur) => (cur === habitId ? null : cur));
    }
  }

  function openCreateForm(section: HabitSection = "morning") {
    setForm({ ...DEFAULT_FORM, section });
    setFormOpen(true);
  }

  function openEditForm(item: HabitStatusItem) {
    setForm(parseFormFromItem(item));
    setFormOpen(true);
  }

  async function handleArchive(habitId: string) {
    setBusyId(habitId);
    setError(null);
    try {
      await api.habitArchive(habitId);
      useAppStore.getState().bumpDataVersion();
      await loadHabits();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId((cur) => (cur === habitId ? null : cur));
    }
  }

  function toggleWeekday(day: number) {
    setForm((prev) => {
      const exists = prev.weekdays.includes(day);
      const next = exists
        ? prev.weekdays.filter((d) => d !== day)
        : [...prev.weekdays, day];
      return { ...prev, weekdays: next.length > 0 ? next : [day] };
    });
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const trimmed = form.name.trim();
    if (!trimmed) return;
    setSaving(true);
    setError(null);
    const frequency = buildFrequencyPayload(form);
    const target_count = Math.max(1, Math.round(form.targetCount));
    const reminder_time = form.reminderEnabled && form.reminderTime.trim()
      ? form.reminderTime.trim()
      : null;

    try {
      if (form.editingId) {
        await api.habitUpdate(form.editingId, {
          name: trimmed,
          section: form.section,
          frequency,
          target_count,
          color: form.color,
          reminder_time,
        });
      } else {
        await api.habitCreate({
          name: trimmed,
          section: form.section,
          frequency,
          target_count,
          color: form.color,
          reminder_time,
          sort_order: items.length,
        });
      }
      setFormOpen(false);
      setForm(DEFAULT_FORM);
      useAppStore.getState().bumpDataVersion();
      await loadHabits();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section
      data-testid="habits-view"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col"
      style={{ padding: "var(--density-pad)", gap: "var(--density-gap)" }}
    >
      {/* Header */}
      <header className="flex shrink-0 flex-wrap items-end justify-between gap-3">
        <div>
          <h1
            className="text-2xl font-semibold tracking-tight"
            style={{ color: "var(--text-primary)" }}
          >
            习惯
          </h1>
          <p className="mt-0.5 text-xs" style={{ color: "var(--text-secondary)" }}>
            与任务清单完全隔离，按生活节律温和打卡
          </p>
        </div>

        <div className="flex items-center gap-2">
          <span
            className="rounded-full px-2.5 py-1 text-xs font-medium tabular-nums"
            style={{
              backgroundColor: "var(--bg-glass)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            {todayDate} · 已完成 {doneCount}/{totalCount}
          </span>
          <button
            type="button"
            onClick={() => openCreateForm("morning")}
            className="faro-transition inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-white"
            style={{
              borderRadius: "var(--radius-control)",
              backgroundColor: "var(--accent)",
            }}
          >
            <Plus size={14} />
            新建习惯
          </button>
        </div>
      </header>

      {/* Inline error notice */}
      <AnimatePresence initial={false}>
        {error && (
          <motion.div
            key="habits-error"
            role="alert"
            initial={{ opacity: 0, y: -6, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -4, scale: 0.98 }}
            transition={SPRING_SNAPPY}
            className="flex shrink-0 items-center justify-between gap-2 rounded-xl border px-3 py-1.5 text-xs"
            style={{
              borderColor: "var(--border-strong)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-primary)",
            }}
          >
            <span>{error}</span>
            <button
              type="button"
              aria-label="关闭错误提示"
              onClick={() => setError(null)}
              className="rounded p-0.5 hover:bg-black/5 dark:hover:bg-white/10"
            >
              <X size={13} />
            </button>
          </motion.div>
        )}
      </AnimatePresence>

      {/* 4 rhythm sections */}
      <div className="custom-scrollbar min-h-0 flex-1 overflow-y-auto pr-1">
        {loading && items.length === 0 ? (
          <div
            className="flex h-40 items-center justify-center text-sm"
            style={{ color: "var(--text-tertiary)" }}
          >
            正在加载习惯...
          </div>
        ) : (
          <div
            className="grid grid-cols-1 gap-3 lg:grid-cols-2"
            style={{ gap: "var(--density-gap)" }}
          >
            {SECTION_ORDER.map((section) => {
              const sectionItems = grouped[section.key];
              const sectionDone = sectionItems.filter((i) => i.completed).length;
              const sectionProgress =
                sectionItems.length > 0 ? (sectionDone / sectionItems.length) * 100 : 0;
              return (
                <div
                  key={section.key}
                  data-testid={`habit-section-${section.key}`}
                  className="glass-card flex flex-col p-4"
                  style={{ gap: "var(--density-gap)" }}
                >
                  <div className="space-y-2">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2">
                        <span
                          className="flex h-7 w-7 items-center justify-center rounded-lg"
                          style={{
                            backgroundColor: `${section.accent}1f`,
                            color: section.accent,
                          }}
                        >
                          {section.icon}
                        </span>
                        <div>
                          <h2
                            className="text-sm font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            {section.label}
                          </h2>
                          <p
                            className="text-[0.6875rem]"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            {section.subtitle}
                          </p>
                        </div>
                      </div>

                      <div className="flex items-center gap-1.5">
                        <span
                          className="rounded-full px-2 py-0.5 text-[0.6875rem] font-medium tabular-nums"
                          style={{
                            backgroundColor: "var(--bg-hover)",
                            color: "var(--text-secondary)",
                          }}
                        >
                          {sectionDone}/{sectionItems.length}
                        </span>
                        <motion.button
                          type="button"
                          whileTap={{ scale: 0.88 }}
                          transition={SPRING_SNAPPY}
                          aria-label={`在${section.label}新建习惯`}
                          onClick={() => openCreateForm(section.key)}
                          className="faro-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
                          style={{ color: "var(--text-secondary)" }}
                        >
                          <Plus size={13} />
                        </motion.button>
                      </div>
                    </div>

                    {sectionItems.length > 0 && (
                      <div
                        className="h-1 w-full overflow-hidden rounded-full"
                        style={{ backgroundColor: "var(--bg-hover)" }}
                      >
                        <motion.div
                          className="h-full rounded-full"
                          initial={false}
                          animate={{ width: `${sectionProgress}%` }}
                          transition={SPRING_SMOOTH}
                          style={{ backgroundColor: section.accent }}
                        />
                      </div>
                    )}
                  </div>

                  {sectionItems.length === 0 ? (
                    <div
                      className="flex h-20 items-center justify-center rounded-xl border border-dashed text-xs"
                      style={{
                        borderColor: "var(--border-subtle)",
                        color: "var(--text-tertiary)",
                      }}
                    >
                      暂无{section.label}习惯
                    </div>
                  ) : (
                    <div className="space-y-2">
                      {sectionItems.map((item) => {
                        const { habit, today_count, completed, current_streak } = item;
                        const accent = habit.color || section.accent;
                        const isBusy = busyId === habit.id;
                        const streakDots = Math.min(current_streak, 7);
                        const progressRatio = Math.min(
                          1,
                          habit.target_count > 0 ? today_count / habit.target_count : 0,
                        );

                        return (
                          <motion.div
                            key={habit.id}
                            layout
                            initial={{ opacity: 0, y: 6 }}
                            animate={{ opacity: 1, y: 0 }}
                            transition={SPRING_SMOOTH}
                            data-testid={`habit-card-${habit.id}`}
                            className="faro-transition group flex items-center justify-between gap-3 rounded-xl border px-3 py-2.5"
                            style={{
                              backgroundColor: completed
                                ? "var(--accent-soft)"
                                : "var(--bg-elevated)",
                              borderColor: completed ? accent : "var(--border-subtle)",
                            }}
                          >
                            <div className="flex min-w-0 flex-1 items-center gap-3">
                              {habit.target_count === 1 ? (
                                <motion.button
                                  type="button"
                                  disabled={isBusy}
                                  whileHover={isBusy ? undefined : { scale: 1.08 }}
                                  whileTap={isBusy ? undefined : { scale: 0.78 }}
                                  transition={SPRING_BOUNCY}
                                  aria-label={`${completed ? "取消打卡" : "打卡"} ${habit.name}`}
                                  onClick={() =>
                                    void handleCheckin(habit.id, completed ? -1 : 1)
                                  }
                                  className="faro-transition relative flex h-6 w-6 shrink-0 items-center justify-center rounded-full border-2 disabled:opacity-50"
                                  style={{
                                    borderColor: accent,
                                    backgroundColor: completed ? accent : "transparent",
                                    color: "#fff",
                                  }}
                                >
                                  <AnimatePresence initial={false}>
                                    {completed && (
                                      <motion.span
                                        key="habit-check"
                                        initial={{ scale: 0.4, opacity: 0 }}
                                        animate={{ scale: 1, opacity: 1 }}
                                        exit={{ scale: 0.4, opacity: 0 }}
                                        transition={SPRING_BOUNCY}
                                        className="flex items-center justify-center"
                                      >
                                        <Check size={13} strokeWidth={3} />
                                      </motion.span>
                                    )}
                                  </AnimatePresence>
                                </motion.button>
                              ) : (
                                <motion.span
                                  key={today_count}
                                  initial={{ scale: 0.85 }}
                                  animate={{ scale: 1 }}
                                  transition={SPRING_BOUNCY}
                                  className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[0.6875rem] font-semibold tabular-nums text-white"
                                  style={{
                                    backgroundColor: completed ? accent : "var(--text-tertiary)",
                                  }}
                                >
                                  {today_count}
                                </motion.span>
                              )}

                              <div className="min-w-0 flex-1">
                                <div className="flex flex-wrap items-center gap-1.5">
                                  <span
                                    className="truncate text-sm font-medium"
                                    style={{
                                      color: "var(--text-primary)",
                                      opacity: completed ? 0.8 : 1,
                                    }}
                                  >
                                    {habit.name}
                                  </span>
                                  {habit.reminder_time && (
                                    <span
                                      className="inline-flex items-center gap-1 rounded-full px-1.5 py-0.5 text-[0.6875rem] tabular-nums"
                                      style={{
                                        backgroundColor: "var(--bg-hover)",
                                        color: "var(--text-secondary)",
                                      }}
                                    >
                                      <Bell size={10} />
                                      {habit.reminder_time}
                                    </span>
                                  )}
                                </div>

                                <div
                                  className="mt-1 flex flex-wrap items-center gap-2 text-[0.6875rem]"
                                  style={{ color: "var(--text-tertiary)" }}
                                >
                                  <span>{formatFrequencyLabel(habit.frequency)}</span>
                                  <span className="inline-flex items-center gap-0.5 tabular-nums">
                                    <Flame
                                      size={11}
                                      style={{
                                        color:
                                          current_streak > 0
                                            ? "#f59e0b"
                                            : "var(--text-tertiary)",
                                      }}
                                    />
                                    连续 {current_streak} 天
                                  </span>
                                  {/* Lightweight recent streak visual indicator */}
                                  <span
                                    className="inline-flex items-center gap-0.5"
                                    title={`近期连续打卡 ${current_streak} 天`}
                                    aria-label={`连续打卡指示 ${current_streak} 天`}
                                  >
                                    {Array.from({ length: 7 }).map((_, idx) => (
                                      <span
                                        key={idx}
                                        className="h-1.5 w-1.5 rounded-full"
                                        style={{
                                          backgroundColor:
                                            idx >= 7 - streakDots
                                              ? accent
                                              : "var(--border-strong)",
                                          opacity: idx >= 7 - streakDots ? 0.95 : 0.45,
                                        }}
                                      />
                                    ))}
                                  </span>
                                </div>

                                {habit.target_count > 1 && (
                                  <div
                                    className="mt-1.5 h-1 w-full max-w-[14rem] overflow-hidden rounded-full"
                                    style={{ backgroundColor: "var(--bg-hover)" }}
                                  >
                                    <motion.div
                                      className="h-full rounded-full"
                                      initial={false}
                                      animate={{ width: `${progressRatio * 100}%` }}
                                      transition={SPRING_SMOOTH}
                                      style={{ backgroundColor: accent }}
                                    />
                                  </div>
                                )}
                              </div>
                            </div>

                            <div className="flex shrink-0 items-center gap-1">
                              {habit.target_count > 1 && (
                                <div
                                  className="flex items-center gap-1 rounded-lg border px-1 py-0.5"
                                  style={{
                                    borderColor: "var(--border-subtle)",
                                    backgroundColor: "var(--bg-glass)",
                                  }}
                                >
                                  <motion.button
                                    type="button"
                                    disabled={isBusy || today_count <= 0}
                                    whileTap={isBusy || today_count <= 0 ? undefined : { scale: 0.8 }}
                                    transition={SPRING_BOUNCY}
                                    aria-label={`减少打卡 ${habit.name}`}
                                    onClick={() => void handleCheckin(habit.id, -1)}
                                    className="faro-transition flex h-5 w-5 items-center justify-center rounded hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
                                    style={{ color: "var(--text-secondary)" }}
                                  >
                                    <Minus size={11} />
                                  </motion.button>
                                  <span
                                    className="min-w-[2.25rem] text-center text-xs font-medium tabular-nums"
                                    style={{ color: "var(--text-primary)" }}
                                  >
                                    {today_count}/{habit.target_count}
                                  </span>
                                  <motion.button
                                    type="button"
                                    disabled={isBusy}
                                    whileTap={isBusy ? undefined : { scale: 0.8 }}
                                    transition={SPRING_BOUNCY}
                                    aria-label={`增加打卡 ${habit.name}`}
                                    onClick={() => void handleCheckin(habit.id, 1)}
                                    className="faro-transition flex h-5 w-5 items-center justify-center rounded hover:bg-black/5 disabled:opacity-40 dark:hover:bg-white/10"
                                    style={{ color: accent }}
                                  >
                                    <Plus size={11} />
                                  </motion.button>
                                </div>
                              )}

                              <button
                                type="button"
                                aria-label={`编辑习惯 ${habit.name}`}
                                onClick={() => openEditForm(item)}
                                className="faro-transition flex h-6 w-6 items-center justify-center rounded-md opacity-70 hover:bg-black/5 hover:opacity-100 dark:hover:bg-white/10"
                                style={{ color: "var(--text-secondary)" }}
                              >
                                <Pencil size={12} />
                              </button>
                              <button
                                type="button"
                                disabled={isBusy}
                                aria-label={`归档习惯 ${habit.name}`}
                                onClick={() => void handleArchive(habit.id)}
                                className="faro-transition flex h-6 w-6 items-center justify-center rounded-md opacity-70 hover:bg-black/5 hover:opacity-100 disabled:opacity-40 dark:hover:bg-white/10"
                                style={{ color: "var(--text-secondary)" }}
                              >
                                <Archive size={12} />
                              </button>
                            </div>
                          </motion.div>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Create / Edit Modal */}
      {formOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label={form.editingId ? "编辑习惯" : "新建习惯"}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/25 p-4 backdrop-blur-[2px]"
          onClick={(e) => {
            if (e.target === e.currentTarget) setFormOpen(false);
          }}
        >
          <form
            onSubmit={(e) => void handleSubmit(e)}
            className="glass-drawer flex w-full max-w-md flex-col gap-4 p-5"
            style={{
              borderRadius: "var(--radius-card)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <div className="flex items-center justify-between">
              <h2
                className="text-base font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                {form.editingId ? "编辑习惯" : "新建习惯"}
              </h2>
              <button
                type="button"
                aria-label="关闭习惯弹窗"
                onClick={() => setFormOpen(false)}
                className="flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-secondary)" }}
              >
                <X size={15} />
              </button>
            </div>

            <div className="space-y-3">
              <div>
                <label
                  htmlFor="habit-name-input"
                  className="mb-1 block text-xs font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  习惯名称
                </label>
                <input
                  id="habit-name-input"
                  type="text"
                  required
                  autoFocus
                  value={form.name}
                  onChange={(e) => setForm((p) => ({ ...p, name: e.target.value }))}
                  placeholder="例如：晨间喝一杯温水"
                  className="control-surface w-full px-3 py-2 text-sm"
                />
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label
                    htmlFor="habit-section-select"
                    className="mb-1 block text-xs font-medium"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    所属时段
                  </label>
                  <select
                    id="habit-section-select"
                    value={form.section}
                    onChange={(e) =>
                      setForm((p) => ({
                        ...p,
                        section: e.target.value as HabitSection,
                      }))
                    }
                    className="control-surface w-full px-2.5 py-2 text-xs"
                  >
                    {SECTION_ORDER.map((s) => (
                      <option key={s.key} value={s.key}>
                        {s.label}
                      </option>
                    ))}
                  </select>
                </div>

                <div>
                  <label
                    htmlFor="habit-target-input"
                    className="mb-1 block text-xs font-medium"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    每日目标次数
                  </label>
                  <input
                    id="habit-target-input"
                    type="number"
                    min={1}
                    max={99}
                    value={form.targetCount}
                    onChange={(e) =>
                      setForm((p) => ({
                        ...p,
                        targetCount: Math.max(1, Number(e.target.value) || 1),
                      }))
                    }
                    className="control-surface w-full px-2.5 py-2 text-xs tabular-nums"
                  />
                </div>
              </div>

              <div>
                <span
                  className="mb-1.5 block text-xs font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  打卡频率
                </span>
                <div className="flex gap-1.5">
                  {(
                    [
                      { key: "daily", label: "每天" },
                      { key: "weekdays", label: "按星期" },
                      { key: "times_per_week", label: "每周次数" },
                    ] as const
                  ).map((opt) => {
                    const active = form.frequencyKind === opt.key;
                    return (
                      <button
                        key={opt.key}
                        type="button"
                        onClick={() =>
                          setForm((p) => ({ ...p, frequencyKind: opt.key }))
                        }
                        className="faro-transition flex-1 rounded-lg border px-2 py-1.5 text-xs font-medium"
                        style={{
                          borderColor: active ? "var(--accent)" : "var(--border-subtle)",
                          backgroundColor: active ? "var(--accent-soft)" : "var(--bg-elevated)",
                          color: active ? "var(--accent)" : "var(--text-secondary)",
                        }}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>

                {form.frequencyKind === "weekdays" && (
                  <div className="mt-2 flex items-center justify-between gap-1">
                    {WEEKDAY_OPTIONS.map((w) => {
                      const active = form.weekdays.includes(w.value);
                      return (
                        <button
                          key={w.value}
                          type="button"
                          onClick={() => toggleWeekday(w.value)}
                          className="faro-transition flex h-7 w-7 items-center justify-center rounded-full text-xs font-medium"
                          style={{
                            backgroundColor: active ? "var(--accent)" : "var(--bg-hover)",
                            color: active ? "#fff" : "var(--text-secondary)",
                          }}
                        >
                          {w.label}
                        </button>
                      );
                    })}
                  </div>
                )}

                {form.frequencyKind === "times_per_week" && (
                  <div className="mt-2 flex items-center gap-2 text-xs">
                    <span style={{ color: "var(--text-secondary)" }}>每周完成</span>
                    <input
                      type="number"
                      min={1}
                      max={7}
                      value={form.timesPerWeek}
                      onChange={(e) =>
                        setForm((p) => ({
                          ...p,
                          timesPerWeek: Math.min(7, Math.max(1, Number(e.target.value) || 1)),
                        }))
                      }
                      className="control-surface w-16 px-2 py-1 text-center text-xs tabular-nums"
                    />
                    <span style={{ color: "var(--text-secondary)" }}>次</span>
                  </div>
                )}
              </div>

              <div className="flex items-center justify-between gap-3">
                <label
                  className="flex cursor-pointer items-center gap-2 text-xs font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <input
                    type="checkbox"
                    checked={form.reminderEnabled}
                    onChange={(e) =>
                      setForm((p) => ({ ...p, reminderEnabled: e.target.checked }))
                    }
                  />
                  柔和提醒
                </label>
                {form.reminderEnabled && (
                  <input
                    type="time"
                    value={form.reminderTime}
                    onChange={(e) =>
                      setForm((p) => ({ ...p, reminderTime: e.target.value }))
                    }
                    className="control-surface px-2.5 py-1 text-xs"
                  />
                )}
              </div>

              <div>
                <span
                  className="mb-1.5 block text-xs font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  点缀颜色
                </span>
                <div className="flex flex-wrap items-center gap-2">
                  {COLOR_SWATCHES.map((swatch) => {
                    const active = form.color.toLowerCase() === swatch.toLowerCase();
                    return (
                      <button
                        key={swatch}
                        type="button"
                        aria-label={`选择颜色 ${swatch}`}
                        onClick={() => setForm((p) => ({ ...p, color: swatch }))}
                        className="h-6 w-6 rounded-full transition-transform"
                        style={{
                          backgroundColor: swatch,
                          outline: active ? "2px solid var(--text-primary)" : "none",
                          outlineOffset: "2px",
                          transform: active ? "scale(1.1)" : "scale(1)",
                        }}
                      />
                    );
                  })}
                </div>
              </div>
            </div>

            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={() => setFormOpen(false)}
                className="faro-transition px-3.5 py-1.5 text-xs font-medium"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: "var(--bg-hover)",
                  color: "var(--text-secondary)",
                }}
              >
                取消
              </button>
              <button
                type="submit"
                disabled={saving || !form.name.trim()}
                className="faro-transition px-4 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: "var(--accent)",
                }}
              >
                {saving ? "保存中..." : "保存"}
              </button>
            </div>
          </form>
        </div>
      )}
    </section>
  );
}
