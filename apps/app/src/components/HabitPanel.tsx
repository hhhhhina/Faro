import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Archive,
  Check,
  ChevronDown,
  Flame,
  Minus,
  Pencil,
  Plus,
  Repeat2,
  X,
} from "lucide-react";
import {
  api,
  type HabitSection,
  type HabitStatusItem,
} from "../lib/api";
import { useAppStore } from "../stores/appStore";
import { SPRING_BOUNCY, SPRING_SNAPPY, SparkBurst } from "./MotionPrimitives";

export interface HabitPanelProps {
  refreshSignal?: number;
}

const SECTION_LABEL: Record<HabitSection, string> = {
  morning: "早",
  afternoon: "午",
  evening: "晚",
  anytime: "全",
};

const SECTION_OPTIONS: Array<{ value: HabitSection; label: string }> = [
  { value: "morning", label: "早间" },
  { value: "afternoon", label: "午间" },
  { value: "evening", label: "晚间" },
  { value: "anytime", label: "全天" },
];

const HABIT_COLORS = [
  "#10b981",
  "#3b82f6",
  "#6366f1",
  "#0ea5e9",
  "#f59e0b",
  "#ec4899",
];

interface CompactHabitForm {
  editingId: string | null;
  name: string;
  section: HabitSection;
  targetCount: number;
  color: string;
}

const EMPTY_FORM: CompactHabitForm = {
  editingId: null,
  name: "",
  section: "anytime",
  targetCount: 1,
  color: "#10b981",
};

export function HabitPanel({ refreshSignal }: HabitPanelProps) {
  const todayDate = useAppStore((s) => s.todayDate);
  const storeDataVersion = useAppStore((s) => s.dataVersion);
  const bumpDataVersion = useAppStore((s) => s.bumpDataVersion);
  const effectiveSignal = refreshSignal ?? storeDataVersion;

  const [items, setItems] = useState<HabitStatusItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState(false);
  const [composerOpen, setComposerOpen] = useState(false);
  const [form, setForm] = useState<CompactHabitForm>(EMPTY_FORM);
  const [saving, setSaving] = useState(false);
  const [sparkByHabit, setSparkByHabit] = useState<Record<string, number>>({});

  const fetchSeqRef = useRef(0);

  const loadHabits = useCallback(async () => {
    const seq = ++fetchSeqRef.current;
    setLoading(true);
    try {
      const list = await api.habitsStatus(todayDate);
      if (seq !== fetchSeqRef.current) return;
      setItems(Array.isArray(list) ? list : []);
      setError(null);
    } catch (err) {
      if (seq !== fetchSeqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      if (seq === fetchSeqRef.current) setLoading(false);
    }
  }, [todayDate]);

  useEffect(() => {
    void loadHabits();
  }, [loadHabits, effectiveSignal]);

  const sortedItems = useMemo(() => {
    const order: Record<HabitSection, number> = {
      morning: 0,
      afternoon: 1,
      evening: 2,
      anytime: 3,
    };
    return [...items].sort(
      (a, b) =>
        Number(a.completed) - Number(b.completed) ||
        order[a.habit.section] - order[b.habit.section] ||
        a.habit.sort_order - b.habit.sort_order ||
        a.habit.created_at - b.habit.created_at,
    );
  }, [items]);

  const completedCount = useMemo(
    () => items.filter((it) => it.completed).length,
    [items],
  );
  const progressPct = items.length > 0 ? Math.round((completedCount / items.length) * 100) : 0;

  async function handleCheckin(item: HabitStatusItem, delta: number) {
    if (busyId) return;
    if (delta > 0) {
      setSparkByHabit((prev) => ({
        ...prev,
        [item.habit.id]: (prev[item.habit.id] ?? 0) + 1,
      }));
    }
    setBusyId(item.habit.id);
    setError(null);
    try {
      await api.habitCheckin(item.habit.id, todayDate, delta);
      bumpDataVersion();
      await loadHabits();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  }

  async function handleArchive(item: HabitStatusItem) {
    if (busyId) return;
    setBusyId(item.habit.id);
    setError(null);
    try {
      await api.habitArchive(item.habit.id);
      bumpDataVersion();
      await loadHabits();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  }

  function openCreate() {
    setForm(EMPTY_FORM);
    setCollapsed(false);
    setComposerOpen(true);
  }

  function openEdit(item: HabitStatusItem) {
    setForm({
      editingId: item.habit.id,
      name: item.habit.name,
      section: item.habit.section,
      targetCount: Math.max(1, item.habit.target_count),
      color: item.habit.color || "#10b981",
    });
    setCollapsed(false);
    setComposerOpen(true);
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const trimmed = form.name.trim();
    if (!trimmed || saving) return;
    setSaving(true);
    setError(null);
    try {
      const target_count = Math.min(99, Math.max(1, Math.round(form.targetCount)));
      if (form.editingId) {
        await api.habitUpdate(form.editingId, {
          name: trimmed,
          section: form.section,
          target_count,
          color: form.color,
        });
      } else {
        await api.habitCreate({
          name: trimmed,
          section: form.section,
          frequency: "daily",
          target_count,
          color: form.color,
          sort_order: items.length,
        });
      }
      setComposerOpen(false);
      setForm(EMPTY_FORM);
      bumpDataVersion();
      await loadHabits();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <aside
      data-testid="task-habit-panel"
      aria-label="每日习惯独立栏"
      className="glass-card liquid-glass flex w-full shrink-0 flex-col overflow-hidden lg:h-full lg:w-[292px] xl:w-[316px]"
    >
      {/* Panel header */}
      <div
        className="flex shrink-0 items-center justify-between gap-2 px-3.5 py-2.5"
        style={{ borderBottom: "1px solid var(--border-subtle)" }}
      >
        <button
          type="button"
          onClick={() => setCollapsed((prev) => !prev)}
          className="flex min-w-0 items-center gap-2 text-left"
        >
          <span
            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent)",
            }}
          >
            <Repeat2 size={13} />
          </span>
          <div className="min-w-0">
            <h2
              className="truncate text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              每日习惯
            </h2>
            <p className="text-[0.6875rem] tabular-nums" style={{ color: "var(--text-tertiary)" }}>
              今日已完成 {completedCount} / {items.length}
            </p>
          </div>
        </button>

        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            aria-label="新建习惯"
            title="新建习惯"
            onClick={openCreate}
            className="faro-transition cloudy-press inline-flex h-7 items-center gap-1 rounded-full px-2.5 text-[0.6875rem] font-medium text-white"
            style={{ backgroundColor: "var(--accent)" }}
          >
            <Plus size={12} />
            <span>新建</span>
          </button>
          <button
            type="button"
            aria-label={collapsed ? "展开习惯栏" : "收起习惯栏"}
            onClick={() => setCollapsed((prev) => !prev)}
            className="faro-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 lg:hidden dark:hover:bg-white/10"
            style={{ color: "var(--text-tertiary)" }}
          >
            <motion.span
              animate={{ rotate: collapsed ? -90 : 0 }}
              transition={SPRING_SNAPPY}
              className="inline-flex"
            >
              <ChevronDown size={14} />
            </motion.span>
          </button>
        </div>
      </div>

      {/* Slim progress bar */}
      <div className="h-1 w-full shrink-0" style={{ backgroundColor: "var(--bg-hover)" }}>
        <motion.div
          className="h-full"
          initial={false}
          animate={{ width: `${progressPct}%` }}
          transition={SPRING_SNAPPY}
          style={{ backgroundColor: "var(--accent)" }}
        />
      </div>

      {/* Panel body */}
      {!collapsed && (
        <div className="custom-scrollbar flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto p-3">
          {error && (
            <div
              role="alert"
              className="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-[0.6875rem]"
              style={{
                borderColor: "rgba(239, 68, 68, 0.35)",
                backgroundColor: "rgba(239, 68, 68, 0.1)",
                color: "#ef4444",
              }}
            >
              <span className="truncate">{error}</span>
              <button
                type="button"
                aria-label="关闭习惯错误"
                onClick={() => setError(null)}
              >
                <X size={12} />
              </button>
            </div>
          )}

          {/* Inline quick create / edit form */}
          <AnimatePresence initial={false}>
            {composerOpen && (
              <motion.form
                key="habit-composer"
                initial={{ opacity: 0, y: -6 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -6 }}
                transition={SPRING_SNAPPY}
                onSubmit={(e) => void handleSubmit(e)}
                className="space-y-2 rounded-xl border p-2.5"
                style={{
                  borderColor: "var(--accent)",
                  backgroundColor: "var(--bg-elevated)",
                }}
              >
                <div className="flex items-center justify-between">
                  <span
                    className="text-[0.6875rem] font-semibold"
                    style={{ color: "var(--accent)" }}
                  >
                    {form.editingId ? "编辑习惯" : "添加新习惯"}
                  </span>
                  <button
                    type="button"
                    aria-label="关闭习惯表单"
                    onClick={() => setComposerOpen(false)}
                    className="rounded p-0.5 hover:bg-black/5 dark:hover:bg-white/10"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    <X size={12} />
                  </button>
                </div>

                <input
                  type="text"
                  autoFocus
                  value={form.name}
                  onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
                  placeholder="例如：喝水 8 杯、阅读 20 分钟..."
                  className="control-surface w-full px-2.5 py-1.5 text-xs"
                />

                <div className="flex items-center justify-between gap-2">
                  <div className="flex gap-1">
                    {SECTION_OPTIONS.map((opt) => {
                      const active = form.section === opt.value;
                      return (
                        <button
                          key={opt.value}
                          type="button"
                          onClick={() => setForm((f) => ({ ...f, section: opt.value }))}
                          className="rounded-md px-2 py-0.5 text-[0.6875rem] font-medium"
                          style={{
                            backgroundColor: active ? "var(--accent-soft)" : "var(--bg-hover)",
                            color: active ? "var(--accent)" : "var(--text-secondary)",
                          }}
                        >
                          {opt.label}
                        </button>
                      );
                    })}
                  </div>
                  <label className="flex items-center gap-1 text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
                    <span>目标</span>
                    <input
                      type="number"
                      min={1}
                      max={99}
                      value={form.targetCount}
                      onChange={(e) =>
                        setForm((f) => ({
                          ...f,
                          targetCount: Math.max(1, Number(e.target.value) || 1),
                        }))
                      }
                      className="control-surface w-12 px-1.5 py-0.5 text-center text-xs tabular-nums"
                    />
                  </label>
                </div>

                <div className="flex items-center justify-between gap-2 pt-0.5">
                  <div className="flex items-center gap-1.5">
                    {HABIT_COLORS.map((c) => (
                      <button
                        key={c}
                        type="button"
                        aria-label={`习惯颜色 ${c}`}
                        onClick={() => setForm((f) => ({ ...f, color: c }))}
                        className="h-4 w-4 rounded-full"
                        style={{
                          backgroundColor: c,
                          outline: form.color === c ? "2px solid var(--text-primary)" : "none",
                          outlineOffset: "1px",
                        }}
                      />
                    ))}
                  </div>
                  <button
                    type="submit"
                    disabled={saving || !form.name.trim()}
                    className="faro-transition rounded-lg px-2.5 py-1 text-xs font-medium text-white disabled:opacity-40"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    {form.editingId ? "保存" : "创建"}
                  </button>
                </div>
              </motion.form>
            )}
          </AnimatePresence>

          {/* Habit rows */}
          {loading && items.length === 0 ? (
            <p className="py-6 text-center text-xs" style={{ color: "var(--text-tertiary)" }}>
              加载习惯中...
            </p>
          ) : sortedItems.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center gap-2 py-8 text-center">
              <p className="text-xs font-medium" style={{ color: "var(--text-secondary)" }}>
                还没有每日习惯
              </p>
              <p className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
                与普通任务分开记录，保持温和节律
              </p>
              <button
                type="button"
                onClick={openCreate}
                className="faro-transition cloudy-press mt-1 inline-flex items-center gap-1 rounded-full px-3 py-1 text-xs font-medium"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <Plus size={12} />
                添加第一个习惯
              </button>
            </div>
          ) : (
            <div className="space-y-1.5">
              <AnimatePresence mode="popLayout" initial={false}>
                {sortedItems.map((item) => {
                  const color = item.habit.color || "var(--accent)";
                  const isBusy = busyId === item.habit.id;
                  const multiTarget = item.habit.target_count > 1;
                  return (
                    <motion.div
                      key={item.habit.id}
                      layout="position"
                      initial={{ opacity: 0, y: 4 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, scale: 0.96 }}
                      transition={SPRING_SNAPPY}
                      data-testid={`habit-panel-row-${item.habit.id}`}
                      className="faro-transition group flex items-center gap-2.5 rounded-xl border px-2.5 py-2"
                      style={{
                        borderColor: item.completed
                          ? "var(--border-subtle)"
                          : "var(--glass-border-rim)",
                        backgroundColor: item.completed
                          ? "var(--bg-hover)"
                          : "var(--bg-glass)",
                      }}
                    >
                      <motion.button
                        type="button"
                        disabled={isBusy}
                        whileTap={{ scale: 0.85 }}
                        transition={SPRING_BOUNCY}
                        aria-label={
                          item.completed && !multiTarget
                            ? `取消打卡 ${item.habit.name}`
                            : `打卡 ${item.habit.name}`
                        }
                        onClick={() =>
                          void handleCheckin(
                            item,
                            item.completed && !multiTarget ? -1 : 1,
                          )
                        }
                        className="relative flex h-6 w-6 shrink-0 items-center justify-center rounded-full border-[1.75px] transition-colors disabled:opacity-50"
                        style={{
                          borderColor: color,
                          backgroundColor: item.completed ? color : "transparent",
                          color: item.completed ? "#fff" : color,
                        }}
                      >
                        <SparkBurst
                          burstKey={sparkByHabit[item.habit.id] ?? 0}
                          color={color}
                        />
                        {item.completed ? <Check size={12} strokeWidth={2.5} /> : <Plus size={12} />}
                      </motion.button>

                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          <span
                            className={`faro-content-text truncate font-medium ${
                              item.completed ? "line-through opacity-60" : ""
                            }`}
                            style={{ color: "var(--text-primary)" }}
                          >
                            {item.habit.name}
                          </span>
                          <span
                            className="shrink-0 rounded px-1 py-0.5 text-[0.5625rem] leading-none font-medium"
                            style={{
                              backgroundColor: "var(--bg-hover)",
                              color: "var(--text-tertiary)",
                            }}
                          >
                            {SECTION_LABEL[item.habit.section]}
                          </span>
                        </div>
                        <div
                          className="mt-0.5 flex items-center gap-2 text-[0.6875rem] tabular-nums"
                          style={{ color: "var(--text-tertiary)" }}
                        >
                          <span>
                            {item.today_count}/{item.habit.target_count}
                          </span>
                          {item.current_streak > 0 && (
                            <span
                              className="inline-flex items-center gap-0.5"
                              style={{ color: "#f59e0b" }}
                            >
                              <Flame size={10} />
                              {item.current_streak}天
                            </span>
                          )}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
                        {multiTarget && item.today_count > 0 && (
                          <button
                            type="button"
                            disabled={isBusy}
                            aria-label={`减少打卡 ${item.habit.name}`}
                            onClick={() => void handleCheckin(item, -1)}
                            className="flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            <Minus size={11} />
                          </button>
                        )}
                        <button
                          type="button"
                          aria-label={`编辑习惯 ${item.habit.name}`}
                          onClick={() => openEdit(item)}
                          className="flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
                          style={{ color: "var(--text-tertiary)" }}
                        >
                          <Pencil size={11} />
                        </button>
                        <button
                          type="button"
                          disabled={isBusy}
                          aria-label={`归档习惯 ${item.habit.name}`}
                          onClick={() => void handleArchive(item)}
                          className="flex h-6 w-6 items-center justify-center rounded-md hover:bg-rose-500/10 hover:text-rose-500"
                          style={{ color: "var(--text-tertiary)" }}
                        >
                          <Archive size={11} />
                        </button>
                      </div>
                    </motion.div>
                  );
                })}
              </AnimatePresence>
            </div>
          )}
        </div>
      )}
    </aside>
  );
}
