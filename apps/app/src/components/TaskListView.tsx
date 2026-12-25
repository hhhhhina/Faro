import { useMemo, useState, type FormEvent } from "react";
import {
  Bell,
  Calendar,
  Check,
  ChevronDown,
  ChevronRight,
  Flag,
  Plus,
  Repeat,
  RotateCcw,
  Trash2,
} from "lucide-react";
import type { Priority, Task } from "../lib/api";
import { useAppStore } from "../stores/appStore";

interface TaskTreeNode {
  task: Task;
  children: TaskTreeNode[];
}

const PRIORITY_COLOR: Record<Priority, string> = {
  high: "var(--p-high)",
  medium: "var(--p-medium)",
  low: "var(--p-low)",
  none: "var(--p-none)",
};

const PRIORITY_LABEL: Record<Priority, string> = {
  high: "高",
  medium: "中",
  low: "低",
  none: "无",
};

const PRIORITY_CYCLE: Priority[] = ["none", "low", "medium", "high"];

function buildTaskTree(tasks: Task[]): TaskTreeNode[] {
  const byId = new Map<string, TaskTreeNode>();
  for (const task of tasks) {
    byId.set(task.id, { task, children: [] });
  }

  const roots: TaskTreeNode[] = [];
  for (const task of tasks) {
    const node = byId.get(task.id)!;
    const parentId = task.parent_task_id;
    if (parentId && byId.has(parentId) && parentId !== task.id) {
      byId.get(parentId)!.children.push(node);
    } else {
      roots.push(node);
    }
  }

  const sortNodes = (nodes: TaskTreeNode[]) => {
    nodes.sort(
      (a, b) =>
        a.task.sort_order - b.task.sort_order ||
        a.task.created_at - b.task.created_at,
    );
    for (const node of nodes) {
      if (node.children.length > 0) {
        sortNodes(node.children);
      }
    }
  };
  sortNodes(roots);
  return roots;
}

function formatDueBadge(task: Task): string | null {
  if (task.start_date && task.end_date && task.end_date !== task.start_date) {
    return `${task.start_date} ~ ${task.end_date}`;
  }
  if (task.start_date) {
    return task.start_date;
  }
  if (task.end_date) {
    return `截止 ${task.end_date}`;
  }
  if (task.start_at !== null) {
    const dt = new Date(task.start_at);
    const yyyy = dt.getFullYear();
    const mm = String(dt.getMonth() + 1).padStart(2, "0");
    const dd = String(dt.getDate()).padStart(2, "0");
    const hh = String(dt.getHours()).padStart(2, "0");
    const min = String(dt.getMinutes()).padStart(2, "0");
    return `${yyyy}-${mm}-${dd} ${hh}:${min}`;
  }
  return null;
}

function countSubtasks(node: TaskTreeNode): { done: number; total: number } {
  let done = 0;
  let total = 0;
  for (const child of node.children) {
    total += 1;
    if (child.task.status === "done") done += 1;
    const nested = countSubtasks(child);
    done += nested.done;
    total += nested.total;
  }
  return { done, total };
}

export function TaskListView() {
  const activeView = useAppStore((s) => s.activeView);
  const tasks = useAppStore((s) => s.tasks);
  const lists = useAppStore((s) => s.lists);
  const todayDate = useAppStore((s) => s.todayDate);
  const selectedTaskId = useAppStore((s) => s.selectedTaskId);
  const loading = useAppStore((s) => s.loading);
  const selectTask = useAppStore((s) => s.selectTask);
  const createTask = useAppStore((s) => s.createTask);
  const completeTask = useAppStore((s) => s.completeTask);
  const deleteTask = useAppStore((s) => s.deleteTask);
  const restoreTask = useAppStore((s) => s.restoreTask);

  const [quickTitle, setQuickTitle] = useState("");
  const [quickPriority, setQuickPriority] = useState<Priority>("none");
  const [collapsedIds, setCollapsedIds] = useState<Record<string, boolean>>({});
  const [submitError, setSubmitError] = useState<string | null>(null);

  const isTrash = activeView.key === "trash";
  const isCompleted = activeView.key === "completed";
  const canQuickAdd = !isTrash && !isCompleted;

  const viewHeader = useMemo(() => {
    switch (activeView.key) {
      case "inbox":
        return { title: "收集箱", subtitle: "随时捕捉灵光一现的想法" };
      case "today":
        return { title: "今天", subtitle: todayDate };
      case "next7":
        return { title: "最近7天", subtitle: `自 ${todayDate} 起未来一周` };
      case "completed":
        return { title: "已完成", subtitle: "已归档完成的任务记录" };
      case "trash":
        return { title: "回收站", subtitle: "可一键恢复误删的任务" };
      case "list": {
        const list = lists.find((item) => item.id === activeView.listId);
        return { title: list?.name ?? "清单", subtitle: "自定义清单任务" };
      }
      default:
        return { title: "任务", subtitle: "" };
    }
  }, [activeView, lists, todayDate]);

  const tree = useMemo(() => buildTaskTree(tasks), [tasks]);

  function toggleCollapse(id: string) {
    setCollapsedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  }

  function cyclePriority() {
    const idx = PRIORITY_CYCLE.indexOf(quickPriority);
    setQuickPriority(PRIORITY_CYCLE[(idx + 1) % PRIORITY_CYCLE.length]);
  }

  async function handleQuickAdd(e: FormEvent) {
    e.preventDefault();
    const trimmed = quickTitle.trim();
    if (!trimmed) return;
    setSubmitError(null);
    try {
      await createTask({
        title: trimmed,
        priority: quickPriority,
        list_id: activeView.key === "list" ? activeView.listId : null,
        start_date:
          activeView.key === "today" || activeView.key === "next7"
            ? todayDate
            : null,
        is_all_day: true,
      });
      setQuickTitle("");
      setQuickPriority("none");
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    }
  }

  function renderNode(node: TaskTreeNode, depth: number) {
    const { task, children } = node;
    const hasChildren = children.length > 0;
    const isCollapsed = Boolean(collapsedIds[task.id]);
    const isSelected = selectedTaskId === task.id;
    const dueBadge = formatDueBadge(task);
    const dueAnchor = task.end_date ?? task.start_date;
    const isOverdue =
      task.status === "todo" &&
      dueAnchor !== null &&
      dueAnchor < todayDate;
    const subtaskStats = hasChildren ? countSubtasks(node) : null;

    return (
      <div
        key={task.id}
        data-testid={`task-subtree-${task.id}`}
        className="space-y-1"
      >
        <div
          data-testid={`task-row-${task.id}`}
          className="dida-transition group flex items-start gap-2.5 px-3"
          style={{
            marginLeft: `${Math.min(depth, 6) * 24}px`,
            paddingTop: "var(--density-row-py)",
            paddingBottom: "var(--density-row-py)",
            borderRadius: "var(--radius-card)",
            backgroundColor: isSelected ? "var(--accent-soft)" : "var(--bg-glass)",
            border: isSelected
              ? "1px solid var(--accent)"
              : "1px solid var(--border-subtle)",
          }}
        >
          {/* Expand/collapse */}
          <div className="mt-0.5 flex h-5 w-4 shrink-0 items-center justify-center">
            {hasChildren && (
              <button
                type="button"
                aria-label={isCollapsed ? `展开子任务 ${task.title}` : `收起子任务 ${task.title}`}
                onClick={() => toggleCollapse(task.id)}
                className="dida-transition flex h-5 w-5 items-center justify-center rounded hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-tertiary)" }}
              >
                {isCollapsed ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
              </button>
            )}
          </div>

          {/* Complete checkbox */}
          <button
            type="button"
            disabled={isTrash}
            aria-label={`完成任务 ${task.title}`}
            onClick={() => {
              if (!isTrash) {
                const occKey = task.recurrence_rule_json
                  ? (todayDate || task.start_date || undefined)
                  : undefined;
                void completeTask(task.id, occKey).catch(() => {});
              }
            }}
            className="dida-transition mt-0.5 flex h-4.5 w-4.5 shrink-0 items-center justify-center rounded-full border-[1.75px] disabled:opacity-40"
            style={{
              borderColor:
                task.status === "done"
                  ? "var(--accent)"
                  : PRIORITY_COLOR[task.priority],
              backgroundColor:
                task.status === "done" ? "var(--accent)" : "transparent",
              color: "#fff",
            }}
          >
            {task.status === "done" && <Check size={11} strokeWidth={3} />}
          </button>

          {/* Content area */}
          <button
            type="button"
            onClick={() => selectTask(task.id)}
            className="min-w-0 flex-1 text-left"
          >
            <div className="flex flex-wrap items-center gap-2">
              <span
                className={`text-[0.875rem] leading-snug font-medium ${
                  task.status === "done" ? "line-through opacity-55" : ""
                }`}
                style={{ color: "var(--text-primary)" }}
              >
                {task.title}
              </span>
              {task.priority !== "none" && (
                <span
                  className="inline-flex items-center gap-0.5 rounded-full px-1.5 py-0.5 text-[0.625rem] font-medium"
                  style={{
                    color: PRIORITY_COLOR[task.priority],
                    backgroundColor: "var(--bg-hover)",
                  }}
                >
                  <Flag size={9} />
                  {PRIORITY_LABEL[task.priority]}
                </span>
              )}
            </div>

            {(dueBadge ||
              task.recurrence_rule_json ||
              task.reminders.length > 0 ||
              subtaskStats ||
              task.tags.length > 0) && (
              <div
                className="mt-1.5 flex flex-wrap items-center gap-2 text-[0.6875rem]"
                style={{ color: "var(--text-secondary)" }}
              >
                {dueBadge && (
                  <span
                    className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5"
                    style={{
                      backgroundColor: isOverdue
                        ? "rgba(239, 68, 68, 0.12)"
                        : "var(--bg-hover)",
                      color: isOverdue ? "#ef4444" : "var(--text-secondary)",
                    }}
                  >
                    <Calendar size={11} />
                    {dueBadge}
                  </span>
                )}
                {task.recurrence_rule_json && (
                  <span
                    className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5"
                    style={{ backgroundColor: "var(--bg-hover)" }}
                  >
                    <Repeat size={11} />
                    重复
                  </span>
                )}
                {task.reminders.length > 0 && (
                  <span
                    className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5"
                    style={{ backgroundColor: "var(--bg-hover)" }}
                  >
                    <Bell size={11} />
                    {task.reminders.length}
                  </span>
                )}
                {subtaskStats && (
                  <span
                    className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5"
                    style={{ backgroundColor: "var(--bg-hover)" }}
                  >
                    子任务 {subtaskStats.done}/{subtaskStats.total}
                  </span>
                )}
                {task.tags.map((tag) => (
                  <span
                    key={tag}
                    className="rounded-md px-1.5 py-0.5"
                    style={{
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent)",
                    }}
                  >
                    #{tag}
                  </span>
                ))}
              </div>
            )}
          </button>

          {/* Row actions */}
          <div className="flex shrink-0 items-center gap-1">
            {isTrash ? (
              <button
                type="button"
                aria-label={`恢复任务 ${task.title}`}
                onClick={() => void restoreTask(task.id).catch(() => {})}
                className="dida-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <RotateCcw size={12} />
                恢复
              </button>
            ) : (
              <button
                type="button"
                aria-label={`删除任务 ${task.title}`}
                onClick={() => void deleteTask(task.id).catch(() => {})}
                className="dida-transition flex h-7 w-7 items-center justify-center rounded-lg opacity-0 group-hover:opacity-100 focus:opacity-100 hover:bg-rose-500/10 hover:text-rose-500"
                style={{ color: "var(--text-tertiary)" }}
              >
                <Trash2 size={13} />
              </button>
            )}
          </div>
        </div>

        {hasChildren && !isCollapsed && (
          <div className="space-y-1">
            {children.map((child) => renderNode(child, depth + 1))}
          </div>
        )}
      </div>
    );
  }

  return (
    <section
      data-testid="task-list-view"
      className="flex h-full min-w-0 flex-1 flex-col"
      style={{ padding: "var(--density-pad)" }}
    >
      {/* Header */}
      <header className="mb-4 flex items-end justify-between gap-4">
        <div>
          <h1
            className="text-2xl font-semibold tracking-tight"
            style={{ color: "var(--text-primary)" }}
          >
            {viewHeader.title}
          </h1>
          {viewHeader.subtitle && (
            <p className="mt-0.5 text-xs" style={{ color: "var(--text-secondary)" }}>
              {viewHeader.subtitle}
            </p>
          )}
        </div>
        <span
          className="rounded-full px-2.5 py-1 text-xs font-medium"
          style={{
            backgroundColor: "var(--bg-glass)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          {tasks.length} 项
        </span>
      </header>

      {/* Quick add bar */}
      {canQuickAdd && (
        <form onSubmit={(e) => void handleQuickAdd(e)} className="mb-4">
          <div
            className="glass-card flex items-center gap-2 px-3 py-2"
            style={{ borderRadius: "var(--radius-card)" }}
          >
            <Plus size={16} style={{ color: "var(--text-tertiary)" }} />
            <input
              type="text"
              value={quickTitle}
              onChange={(e) => setQuickTitle(e.target.value)}
              placeholder={`添加任务到「${viewHeader.title}」，按 Enter 保存...`}
              className="min-w-0 flex-1 bg-transparent text-sm outline-none"
              style={{ color: "var(--text-primary)" }}
            />
            <button
              type="button"
              onClick={cyclePriority}
              title={`优先级：${PRIORITY_LABEL[quickPriority]}`}
              className="dida-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium"
              style={{
                backgroundColor: "var(--bg-hover)",
                color: PRIORITY_COLOR[quickPriority],
              }}
            >
              <Flag size={12} />
              {PRIORITY_LABEL[quickPriority]}
            </button>
            <button
              type="submit"
              disabled={!quickTitle.trim()}
              className="dida-transition rounded-lg px-3 py-1.5 text-xs font-medium text-white disabled:opacity-40"
              style={{ backgroundColor: "var(--accent)" }}
            >
              添加
            </button>
          </div>
          {submitError && (
            <p className="mt-1.5 px-1 text-xs text-rose-500">{submitError}</p>
          )}
        </form>
      )}

      {/* Task tree */}
      <div className="custom-scrollbar flex-1 overflow-y-auto pr-1">
        {loading && tasks.length === 0 ? (
          <div
            className="flex h-40 items-center justify-center text-sm"
            style={{ color: "var(--text-tertiary)" }}
          >
            正在加载...
          </div>
        ) : tree.length === 0 ? (
          <div className="glass-card flex h-48 flex-col items-center justify-center gap-2 text-center">
            <p className="text-sm font-medium" style={{ color: "var(--text-secondary)" }}>
              {isTrash
                ? "回收站是空的"
                : isCompleted
                  ? "还没有已完成的任务"
                  : "这里暂时没有待办任务"}
            </p>
            {canQuickAdd && (
              <p className="text-xs" style={{ color: "var(--text-tertiary)" }}>
                在上方输入框快速创建一条吧
              </p>
            )}
          </div>
        ) : (
          <div className="flex flex-col" style={{ gap: "var(--density-gap)" }}>
            {tree.map((node) => renderNode(node, 0))}
          </div>
        )}
      </div>
    </section>
  );
}
