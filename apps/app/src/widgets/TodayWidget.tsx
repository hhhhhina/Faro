import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { CheckCircle2, Clock, Plus } from "lucide-react";
import {
  api,
  createTaskFilter,
  onDataChanged,
  type Priority,
  type Task,
} from "../lib/api";
import { detectLocalTimezone, getLocalDateString } from "../stores/appStore";
import { AnimatedCheckbox } from "../components/MotionPrimitives";
import { PRIORITY_COLOR, PriorityPicker } from "../components/PriorityPicker";
import { WidgetShell } from "./WidgetShell";

const PRIORITY_RANK: Record<Priority, number> = {
  high: 0,
  medium: 1,
  low: 2,
  none: 3,
};

function formatTimeShort(ms: number): string {
  const dt = new Date(ms);
  return `${String(dt.getHours()).padStart(2, "0")}:${String(dt.getMinutes()).padStart(2, "0")}`;
}

function getDueAnchor(task: Task): string | null {
  return task.end_date ?? task.start_date;
}

function isTaskOverdue(task: Task, todayDate: string): boolean {
  const dueAnchor = getDueAnchor(task);
  return Boolean(dueAnchor && dueAnchor < todayDate);
}

export function TodayWidget() {
  const [tasks, setTasks] = useState<Task[]>([]);
  const [quickInput, setQuickInput] = useState("");
  const [loading, setLoading] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const todayDate = getLocalDateString();
  const timezone = useMemo(() => detectLocalTimezone(), []);
  const seqRef = useRef(0);

  const loadTasks = useCallback(async () => {
    const seq = ++seqRef.current;
    setLoading(true);
    try {
      const list = await api.tasksList(createTaskFilter.today(todayDate, timezone));
      if (seq !== seqRef.current) return;
      setTasks(list.filter((t) => t.status === "todo" && t.deleted_at === null));
      setError(null);
    } catch (err) {
      if (seq !== seqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      if (seq === seqRef.current) setLoading(false);
    }
  }, [todayDate, timezone]);

  useEffect(() => {
    void loadTasks();
  }, [loadTasks]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void onDataChanged(() => {
      if (active) void loadTasks();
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
  }, [loadTasks]);

  const sortedTasks = useMemo(() => {
    return [...tasks].sort((a, b) => {
      const aOverdue = isTaskOverdue(a, todayDate);
      const bOverdue = isTaskOverdue(b, todayDate);
      if (aOverdue !== bOverdue) return aOverdue ? -1 : 1;
      const pDiff = PRIORITY_RANK[a.priority] - PRIORITY_RANK[b.priority];
      if (pDiff !== 0) return pDiff;
      const aStart = a.start_at ?? Number.POSITIVE_INFINITY;
      const bStart = b.start_at ?? Number.POSITIVE_INFINITY;
      if (aStart !== bStart) return aStart - bStart;
      return a.sort_order - b.sort_order || a.created_at - b.created_at;
    });
  }, [tasks, todayDate]);

  async function handleComplete(task: Task) {
    if (busyId) return;
    setBusyId(task.id);
    try {
      if (task.recurrence_rule_json) {
        await api.occurrenceComplete(task.id, null, Date.now(), timezone);
      } else {
        await api.taskComplete(task.id);
      }
      await loadTasks();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  }

  async function handlePriorityChange(task: Task, priority: Priority) {
    try {
      await api.taskUpdate(task.id, { priority });
      await loadTasks();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleQuickAdd(e: FormEvent) {
    e.preventDefault();
    const raw = quickInput.trim();
    if (!raw || submitting) return;
    setSubmitting(true);
    try {
      await api.quickCaptureSubmit(raw, null, timezone);
      setQuickInput("");
      setError(null);
      await loadTasks();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <WidgetShell
      kind="today"
      title="今日待办"
      icon={<CheckCircle2 size={14} />}
      onRefresh={() => void loadTasks()}
      refreshing={loading}
      bodyClassName="flex flex-col"
      headerExtra={
        <span
          className="mr-1 rounded-full px-1.5 py-0.5 text-[10px] font-medium tabular-nums"
          style={{
            backgroundColor: "var(--accent-soft)",
            color: "var(--accent)",
          }}
        >
          {sortedTasks.length}
        </span>
      }
    >
      <form
        onSubmit={(e) => void handleQuickAdd(e)}
        className="flex shrink-0 items-center gap-1.5 border-b px-2.5 py-2"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <input
          type="text"
          value={quickInput}
          onChange={(e) => setQuickInput(e.target.value)}
          placeholder="快速添加（如：明天 15:00 开会 !高 #工作）"
          disabled={submitting}
          className="control-surface min-w-0 flex-1 px-2.5 py-1.5 text-xs"
        />
        <button
          type="submit"
          aria-label="添加任务"
          disabled={submitting || !quickInput.trim()}
          className="dida-transition flex h-7 w-7 shrink-0 items-center justify-center rounded-lg text-white disabled:opacity-40"
          style={{ backgroundColor: "var(--accent)" }}
        >
          <Plus size={14} />
        </button>
      </form>

      {error && (
        <div
          role="alert"
          className="mx-2.5 mt-2 rounded-lg px-2.5 py-1 text-[11px]"
          style={{
            backgroundColor: "rgba(239, 68, 68, 0.12)",
            color: "#ef4444",
          }}
        >
          {error}
        </div>
      )}

      <div className="custom-scrollbar min-h-0 flex-1 overflow-y-auto px-2 py-1.5">
        {sortedTasks.length === 0 ? (
          <div
            className="flex h-full flex-col items-center justify-center gap-1 py-8 text-center text-xs"
            style={{ color: "var(--text-tertiary)" }}
          >
            <span>今日任务已全部清空</span>
          </div>
        ) : (
          <ul className="space-y-1">
            {sortedTasks.map((task) => {
              const dueAnchor = getDueAnchor(task);
              const isOverdue = isTaskOverdue(task, todayDate);
              return (
                <li
                  key={task.id}
                  data-testid={`today-widget-row-${task.id}`}
                  className="group flex items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-black/5 dark:hover:bg-white/5"
                >
                  <AnimatedCheckbox
                    size="sm"
                    checked={task.status === "done"}
                    disabled={busyId === task.id}
                    color={PRIORITY_COLOR[task.priority]}
                    ariaLabel={`完成 ${task.title}`}
                    onToggle={() => void handleComplete(task)}
                  />
                  <div className="min-w-0 flex-1">
                    <div
                      className="truncate text-xs font-medium"
                      style={{ color: "var(--text-primary)" }}
                    >
                      {task.title}
                    </div>
                    {(isOverdue || task.start_at !== null) && (
                      <div className="mt-0.5 flex items-center gap-1.5 text-[10px]">
                        {isOverdue && dueAnchor && (
                          <span style={{ color: "#ef4444" }}>
                            逾期 · {dueAnchor}
                          </span>
                        )}
                        {task.start_at !== null && (
                          <span
                            className="inline-flex items-center gap-0.5 tabular-nums"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            <Clock size={9} />
                            {formatTimeShort(task.start_at)}
                          </span>
                        )}
                      </div>
                    )}
                  </div>
                  <PriorityPicker
                    compact
                    value={task.priority}
                    onChange={(p) => void handlePriorityChange(task, p)}
                  />
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </WidgetShell>
  );
}
