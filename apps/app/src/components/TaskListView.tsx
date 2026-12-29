import { useMemo, useRef, useState, type FormEvent } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Bell,
  Calendar,
  ChevronDown,
  ChevronRight,
  Plus,
  Repeat,
  RotateCcw,
  Trash2,
  X,
} from "lucide-react";
import type { Priority, Task } from "../lib/api";
import { useAppStore, type ActiveView } from "../stores/appStore";
import { useThemeStore } from "../stores/themeStore";
import { AnimatedCheckbox, SPRING_SNAPPY, SmoothCollapse } from "./MotionPrimitives";
import { DeskCalendarCard } from "./DeskCalendarCard";
import { PRIORITY_COLOR, PRIORITY_LABEL, PriorityPicker } from "./PriorityPicker";
import { formatRecurrenceSummary, parseRecurrenceRule } from "./CustomRecurrencePicker";

interface TaskTreeNode {
  task: Task;
  children: TaskTreeNode[];
}

const SCOPE_TABS: ReadonlyArray<{
  key: "inbox" | "today" | "next7";
  label: string;
}> = [
  { key: "inbox", label: "收集箱" },
  { key: "today", label: "今天" },
  { key: "next7", label: "最近7天" },
];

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
  const todayCompletedCount = useAppStore((s) => s.todayCompletedCount);
  const selectedTaskId = useAppStore((s) => s.selectedTaskId);
  const loading = useAppStore((s) => s.loading);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const selectTask = useAppStore((s) => s.selectTask);
  const createTask = useAppStore((s) => s.createTask);
  const updateTask = useAppStore((s) => s.updateTask);
  const completeTask = useAppStore((s) => s.completeTask);
  const deleteTask = useAppStore((s) => s.deleteTask);
  const restoreTask = useAppStore((s) => s.restoreTask);
  const visibleModules = useThemeStore((s) => s.theme.visible_modules);

  const [quickTitle, setQuickTitle] = useState("");
  const [quickPriority, setQuickPriority] = useState<Priority>("none");
  const [collapsedIds, setCollapsedIds] = useState<Record<string, boolean>>({});
  const [activeSubtaskParentId, setActiveSubtaskParentId] = useState<string | null>(null);
  const [inlineSubtaskTitle, setInlineSubtaskTitle] = useState("");
  const [inlineSubtaskError, setInlineSubtaskError] = useState<string | null>(null);
  const [inlineSubtaskSubmitting, setInlineSubtaskSubmitting] = useState(false);
  const inlineSubtaskSubmittingRef = useRef(false);
  const [submitError, setSubmitError] = useState<string | null>(null);

  const isTrash = activeView.key === "trash";
  const isCompleted = activeView.key === "completed";
  const isTagView = activeView.key === "tag";
  const isScopeView =
    activeView.key === "inbox" ||
    activeView.key === "today" ||
    activeView.key === "next7";
  const canQuickAdd = !isTrash && !isCompleted;

  const visibleScopeTabs = useMemo(
    () =>
      SCOPE_TABS.filter((tab) => {
        if (tab.key === activeView.key) return true;
        if (tab.key === "today") return visibleModules.today;
        if (tab.key === "next7") return visibleModules.next_7_days;
        return true;
      }),
    [activeView.key, visibleModules.today, visibleModules.next_7_days],
  );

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
      case "tag":
        return { title: `#${activeView.tag}`, subtitle: "标签筛选" };
      case "list": {
        const list = lists.find((item) => item.id === activeView.listId);
        return { title: list?.name ?? "清单", subtitle: "自定义清单任务" };
      }
      default:
        return { title: "任务", subtitle: "" };
    }
  }, [activeView, lists, todayDate]);

  const tree = useMemo(() => buildTaskTree(tasks), [tasks]);
  const { pendingTodayCount, doneInTasksCount } = useMemo(() => {
    let pending = 0;
    let done = 0;
    for (const item of tasks) {
      if (item.status === "done") {
        done += 1;
      } else {
        pending += 1;
      }
    }
    return { pendingTodayCount: pending, doneInTasksCount: done };
  }, [tasks]);
  const completedTodayCount = Math.max(todayCompletedCount, doneInTasksCount);
  const totalTodayCount = pendingTodayCount + completedTodayCount;

  function toggleCollapse(id: string) {
    setCollapsedIds((prev) => ({ ...prev, [id]: !prev[id] }));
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
        tags: activeView.key === "tag" ? [activeView.tag] : undefined,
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

  function closeInlineSubtaskComposer() {
    setActiveSubtaskParentId(null);
    setInlineSubtaskTitle("");
    setInlineSubtaskError(null);
  }

  async function handleInlineSubtaskSubmit(e: FormEvent, parentTask: Task) {
    e.preventDefault();
    const trimmed = inlineSubtaskTitle.trim();
    if (!trimmed || inlineSubtaskSubmittingRef.current) return;
    inlineSubtaskSubmittingRef.current = true;
    setInlineSubtaskSubmitting(true);
    setInlineSubtaskError(null);
    try {
      await createTask({
        title: trimmed,
        parent_task_id: parentTask.id,
        list_id: parentTask.list_id,
        is_all_day: true,
      });
      setCollapsedIds((prev) => ({ ...prev, [parentTask.id]: false }));
      setInlineSubtaskTitle("");
      setActiveSubtaskParentId(null);
    } catch (err) {
      setInlineSubtaskError(err instanceof Error ? err.message : String(err));
    } finally {
      inlineSubtaskSubmittingRef.current = false;
      setInlineSubtaskSubmitting(false);
    }
  }

  function renderNode(node: TaskTreeNode, depth: number) {
    const { task, children } = node;
    const hasChildren = children.length > 0;
    const isCollapsed = Boolean(collapsedIds[task.id]);
    const isSelected = selectedTaskId === task.id;
    const isComposerOpen = !isTrash && activeSubtaskParentId === task.id;
    const dueBadge = formatDueBadge(task);
    const dueAnchor = task.end_date ?? task.start_date;
    const isOverdue =
      task.status === "todo" &&
      dueAnchor !== null &&
      dueAnchor < todayDate;
    const subtaskStats = hasChildren ? countSubtasks(node) : null;
    const parsedRecurrence = task.recurrence_rule_json
      ? parseRecurrenceRule(task.recurrence_rule_json)
      : null;
    const recurrenceSummary = task.recurrence_rule_json
      ? parsedRecurrence
        ? formatRecurrenceSummary(parsedRecurrence)
        : "重复"
      : null;

    return (
      <motion.div
        key={task.id}
        layout="position"
        initial={{ opacity: 0, y: 6 }}
        animate={{ opacity: 1, y: 0 }}
        exit={{ opacity: 0, scale: 0.97, transition: { duration: 0.14 } }}
        transition={SPRING_SNAPPY}
        data-testid={`task-subtree-${task.id}`}
        className="relative space-y-1 focus-within:z-30"
      >
        <div
          data-testid={`task-row-${task.id}`}
          className="dida-transition liquid-glass group relative flex items-start gap-2.5 px-3 focus-within:z-30"
          style={{
            marginLeft: `${Math.min(depth, 6) * 24}px`,
            paddingTop: "var(--density-row-py)",
            paddingBottom: "var(--density-row-py)",
            borderRadius: "var(--radius-card)",
            backgroundColor: isSelected ? "var(--accent-soft)" : "var(--bg-glass)",
            border: isSelected
              ? "1px solid var(--accent)"
              : "1px solid var(--glass-border-rim)",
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

          {/* Animated complete checkbox */}
          <AnimatedCheckbox
            checked={task.status === "done"}
            disabled={isTrash}
            color={PRIORITY_COLOR[task.priority]}
            ariaLabel={`完成任务 ${task.title}`}
            className="mt-0.5"
            onToggle={() => {
              if (!isTrash) {
                void completeTask(task.id).catch(() => {});
              }
            }}
          />

          {/* Content area */}
          <div
            className="min-w-0 flex-1 cursor-pointer"
            onClick={() => selectTask(task.id)}
          >
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  selectTask(task.id);
                }}
                className={`text-left text-[0.875rem] leading-snug font-medium ${
                  task.status === "done" ? "line-through opacity-55" : ""
                }`}
                style={{ color: "var(--text-primary)" }}
              >
                {task.title}
              </button>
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
                {recurrenceSummary && (
                  <span
                    className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5"
                    style={{ backgroundColor: "var(--bg-hover)" }}
                  >
                    <Repeat size={11} />
                    {recurrenceSummary}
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
                  <button
                    key={tag}
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      void setActiveView({ key: "tag", tag });
                    }}
                    className="dida-transition rounded-md px-1.5 py-0.5 hover:brightness-95"
                    style={{
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent)",
                    }}
                  >
                    #{tag}
                  </button>
                ))}
              </div>
            )}
          </div>

          {/* Row actions: inline subtask + priority switcher + delete/restore */}
          <div className="flex shrink-0 items-center gap-1">
            {!isTrash && (
              <button
                type="button"
                aria-label={`添加子任务 ${task.title}`}
                title="添加子任务"
                onClick={(e) => {
                  e.stopPropagation();
                  setInlineSubtaskError(null);
                  setInlineSubtaskTitle("");
                  setActiveSubtaskParentId((prev) =>
                    prev === task.id ? null : task.id,
                  );
                }}
                className={`dida-transition inline-flex h-7 items-center gap-0.5 rounded-lg px-1.5 text-[0.6875rem] hover:bg-black/5 dark:hover:bg-white/10 ${
                  isComposerOpen
                    ? "opacity-100"
                    : "opacity-0 group-hover:opacity-100 focus:opacity-100"
                }`}
                style={{
                  color: isComposerOpen ? "var(--accent)" : "var(--text-tertiary)",
                  backgroundColor: isComposerOpen ? "var(--accent-soft)" : undefined,
                }}
              >
                <Plus size={12} />
                <span>子任务</span>
              </button>
            )}
            <PriorityPicker
              compact
              disabled={isTrash}
              value={task.priority}
              triggerLabel={`优先级：${PRIORITY_LABEL[task.priority]}（${task.title}）`}
              onChange={(p) => {
                if (!isTrash) {
                  void updateTask(task.id, { priority: p }).catch(() => {});
                }
              }}
            />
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

        <SmoothCollapse open={isComposerOpen}>
          <form
            onSubmit={(e) => void handleInlineSubtaskSubmit(e, task)}
            className="mt-1 flex flex-col gap-1"
            style={{ marginLeft: `${Math.min(depth + 1, 6) * 24}px` }}
          >
            <div
              className="flex items-center gap-2 px-3 py-1.5"
              style={{
                borderRadius: "var(--radius-card)",
                backgroundColor: "var(--bg-glass)",
                border: "1px solid var(--accent)",
              }}
            >
              <Plus size={13} style={{ color: "var(--accent)" }} />
              <input
                type="text"
                autoFocus
                value={inlineSubtaskTitle}
                onChange={(e) => setInlineSubtaskTitle(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    e.preventDefault();
                    e.stopPropagation();
                    closeInlineSubtaskComposer();
                  }
                }}
                placeholder={`为「${task.title}」添加子任务，回车创建...`}
                className="min-w-0 flex-1 bg-transparent text-xs outline-none"
                style={{ color: "var(--text-primary)" }}
              />
              <button
                type="submit"
                disabled={inlineSubtaskSubmitting || !inlineSubtaskTitle.trim()}
                className="dida-transition rounded-md px-2 py-0.5 text-[0.6875rem] font-medium text-white disabled:opacity-40"
                style={{ backgroundColor: "var(--accent)" }}
              >
                添加
              </button>
              <button
                type="button"
                aria-label="取消添加子任务"
                onClick={closeInlineSubtaskComposer}
                className="dida-transition flex h-6 w-6 items-center justify-center rounded hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-tertiary)" }}
              >
                <X size={12} />
              </button>
            </div>
            {inlineSubtaskError && (
              <p className="px-1 text-[0.6875rem] text-rose-500">
                {inlineSubtaskError}
              </p>
            )}
          </form>
        </SmoothCollapse>

        {hasChildren && !isCollapsed && (
          <div className="space-y-1">
            <AnimatePresence mode="popLayout" initial={false}>
              {children.map((child) => renderNode(child, depth + 1))}
            </AnimatePresence>
          </div>
        )}
      </motion.div>
    );
  }

  return (
    <section
      data-testid="task-list-view"
      className="flex h-full min-w-0 flex-1 flex-col"
      style={{ padding: "var(--density-pad)" }}
    >
      {/* Header */}
      <header className="mb-4 flex flex-wrap items-end justify-between gap-3">
        <div className="flex flex-wrap items-end gap-4">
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

          {isScopeView && (
            <div
              role="tablist"
              aria-label="任务范围切换"
              className="inline-flex items-center gap-0.5 p-1"
              style={{
                borderRadius: "var(--radius-pill)",
                backgroundColor: "var(--bg-glass)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {visibleScopeTabs.map((tab) => {
                const active = activeView.key === tab.key;
                const target: ActiveView = { key: tab.key };
                return (
                  <button
                    key={tab.key}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    onClick={() => void setActiveView(target)}
                    className="dida-transition relative z-0 rounded-full px-3 py-1 text-xs font-medium"
                    style={{
                      color: active ? "var(--accent)" : "var(--text-secondary)",
                    }}
                  >
                    {active && (
                      <motion.span
                        layoutId="task-scope-pill"
                        transition={SPRING_SNAPPY}
                        aria-hidden="true"
                        className="pointer-events-none absolute inset-0 -z-10 rounded-full"
                        style={{
                          backgroundColor: "var(--accent-soft)",
                          boxShadow: "inset 0 0 0 1px var(--border-subtle)",
                        }}
                      />
                    )}
                    {tab.label}
                  </button>
                );
              })}
            </div>
          )}

          {isTagView && (
            <button
              type="button"
              onClick={() => void setActiveView({ key: "today" })}
              className="dida-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium hover:brightness-95"
              style={{
                backgroundColor: "var(--bg-glass)",
                border: "1px solid var(--border-subtle)",
                color: "var(--text-secondary)",
              }}
            >
              <X size={12} />
              清除筛选
            </button>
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

      {/* Cloudy desk calendar card docked cleanly on Today view */}
      {activeView.key === "today" && (
        <DeskCalendarCard
          todayDate={todayDate}
          completedCount={completedTodayCount}
          totalCount={totalTodayCount}
          onOpenCalendar={
            visibleModules.calendar
              ? (dateStr) =>
                  void setActiveView({ key: "calendar", initialDate: dateStr })
              : undefined
          }
        />
      )}

      {/* Quick add bar */}
      {canQuickAdd && (
        <form onSubmit={(e) => void handleQuickAdd(e)} className="relative z-20 mb-4">
          <div
            className="glass-card liquid-glass relative flex items-center gap-2 px-3 py-2"
            style={{ borderRadius: "var(--radius-card)" }}
          >
            <Plus size={16} style={{ color: "var(--text-tertiary)" }} />
            {activeView.key === "tag" && (
              <span
                className="shrink-0 rounded-md px-1.5 py-0.5 text-xs font-medium"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                #{activeView.tag}
              </span>
            )}
            <input
              data-testid="quick-add-input"
              type="text"
              value={quickTitle}
              onChange={(e) => setQuickTitle(e.target.value)}
              placeholder={`添加任务到「${viewHeader.title}」，按 Enter 保存...`}
              className="min-w-0 flex-1 bg-transparent text-sm outline-none"
              style={{ color: "var(--text-primary)" }}
            />
            <PriorityPicker
              value={quickPriority}
              onChange={setQuickPriority}
              triggerLabel={`新建任务优先级：${PRIORITY_LABEL[quickPriority]}`}
            />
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
            <AnimatePresence mode="popLayout" initial={false}>
              {tree.map((node) => renderNode(node, 0))}
            </AnimatePresence>
          </div>
        )}
      </div>
    </section>
  );
}
