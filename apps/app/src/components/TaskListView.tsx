import { TaskOutcomeBadge, computeDisplayTaskScore, isTaskFailed } from "./TaskOutcomeBadge";
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Bell,
  Calendar,
  ChevronDown,
  ChevronRight,
  Flame,
  FolderKanban,
  Gift,
  Grid2x2,
  List as ListIcon,
  Package,
  Plus,
  Repeat,
  Shield,
  ShieldCheck,
  Sparkles,
  Stethoscope,
  Tag as TagIcon,
  Ban,
  RotateCcw,
  Trash2,
  X,
} from "lucide-react";
import {
  api,
  type DiagnoseAction,
  type List,
  type Task,
} from "../lib/api";
import { useBackHandler } from "../hooks/useBackHandler";
import {
  resolveTodayDisplayMode,
  resolveTodayScope,
  useAppStore,
} from "../stores/appStore";
import { useAiHubStore } from "../stores/aiHubStore";
import { useEconomyStore } from "../stores/economyStore";
import {
  AnimatedCheckbox,
  SPRING_LIQUID,
  SPRING_SNAPPY,
  SmoothCollapse,
  SpringPopover,
} from "./MotionPrimitives";
import { CollapsibleSection } from "./CollapsibleSection";
import { DeskCalendarCard } from "./DeskCalendarCard";
import { EisenhowerView } from "./EisenhowerView";
import { PRIORITY_COLOR, PRIORITY_LABEL, PriorityPicker } from "./PriorityPicker";
import { formatRecurrenceSummary, parseRecurrenceRule } from "./CustomRecurrencePicker";
import { SingleStepTunnelModal } from "./SingleStepTunnelModal";
import { TaskComposerCard } from "./TaskComposerCard";

interface TaskTreeNode {
  task: Task;
  children: TaskTreeNode[];
}

const SCOPE_TABS: ReadonlyArray<{
  kind: "today" | "inbox" | "next7";
  label: string;
}> = [
  { kind: "today", label: "今天" },
  { kind: "inbox", label: "收集箱" },
  { kind: "next7", label: "7天" },
];

const LIST_COLORS = [
  "#3b82f6",
  "#6366f1",
  "#0ea5e9",
  "#10b981",
  "#f59e0b",
  "#ec4899",
  "#8b5cf6",
];

const DIAGNOSE_CHOICES: ReadonlyArray<{
  action: DiagnoseAction;
  label: string;
  hint: string;
}> = [
  { action: "split_smaller", label: "拆成小步", hint: "切出最小第 1 步子任务" },
  { action: "move_waiting", label: "移等待区", hint: "标记等待条件并清除延期" },
  { action: "swap_two_min", label: "换 2 分钟机械步", hint: "替换为无脑启动微动作" },
  { action: "send_to_cold", label: "进冷宫", hint: "零扣分暂存，轻装上阵" },
];

function TaskDiagnosePill({
  task,
  onDiagnosed,
}: {
  task: Task;
  onDiagnosed: (updated: Task) => void;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const anchorRef = useRef<HTMLButtonElement>(null);

  async function handleChoose(action: DiagnoseAction) {
    if (busy) return;
    setBusy(true);
    try {
      const updated = await api.taskDiagnose(task.id, action);
      setOpen(false);
      onDiagnosed(updated);
    } catch {
      // Errors stay non-blocking on row action.
    } finally {
      setBusy(false);
    }
  }

  return (
    <span className="relative inline-flex" onClick={(e) => e.stopPropagation()}>
      <button
        ref={anchorRef}
        type="button"
        aria-label={`拖延 ${task.postpone_days} 天 · 诊断 ${task.title}`}
        onClick={(e) => {
          e.stopPropagation();
          setOpen((v) => !v);
        }}
        className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
        style={{
          backgroundColor: "rgba(245, 158, 11, 0.14)",
          color: "#d97706",
        }}
      >
        <Stethoscope size={10} />
        拖延 {task.postpone_days} 天 · 诊断
      </button>

      <SpringPopover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchorRef}
        align="start"
        role="menu"
        ariaLabel="零愧疚 4 选 1 诊断"
        className="w-56 p-1.5"
      >
        <p
          className="px-2 py-1 text-[10px] font-semibold"
          style={{ color: "var(--text-tertiary)" }}
        >
          温和换条路走（零扣分）
        </p>
        <div className="space-y-0.5">
          {DIAGNOSE_CHOICES.map((choice) => (
            <button
              key={choice.action}
              type="button"
              role="menuitem"
              disabled={busy}
              onClick={() => void handleChoose(choice.action)}
              className="faro-transition flex w-full flex-col rounded-lg px-2 py-1.5 text-left hover:bg-black/5 disabled:opacity-45 dark:hover:bg-white/10"
            >
              <span
                className="text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                {choice.label}
              </span>
              <span
                className="text-[10px]"
                style={{ color: "var(--text-tertiary)" }}
              >
                {choice.hint}
              </span>
            </button>
          ))}
        </div>
      </SpringPopover>
    </span>
  );
}

export type TaskSortMode = "time" | "priority";

const SORT_MODE_STORAGE_KEY = "faro.taskSortMode";

const PRIORITY_RANK: Record<Task["priority"], number> = {
  high: 3,
  medium: 2,
  low: 1,
  none: 0,
};

export function readStoredTaskSortMode(): TaskSortMode {
  try {
    const raw = window.localStorage.getItem(SORT_MODE_STORAGE_KEY);
    return raw === "priority" ? "priority" : "time";
  } catch {
    return "time";
  }
}

export function writeStoredTaskSortMode(mode: TaskSortMode): void {
  try {
    window.localStorage.setItem(SORT_MODE_STORAGE_KEY, mode);
  } catch {
    // Ignore storage quota errors
  }
}

export function getTaskSortTimestamp(task: Task): number | null {
  if (task.end_at !== null) return task.end_at;
  if (task.start_at !== null) return task.start_at;
  const dateStr = task.end_date ?? task.start_date;
  if (!dateStr) return null;
  const parsed = Date.parse(`${dateStr}T23:59:59Z`);
  return Number.isNaN(parsed) ? null : parsed;
}

export function compareTasksByMode(a: Task, b: Task, mode: TaskSortMode): number {
  const ta = getTaskSortTimestamp(a);
  const tb = getTaskSortTimestamp(b);
  const timeCmp =
    ta === null && tb === null ? 0 : ta === null ? 1 : tb === null ? -1 : ta - tb;
  const prioCmp = PRIORITY_RANK[b.priority] - PRIORITY_RANK[a.priority];
  if (mode === "priority") {
    if (prioCmp !== 0) return prioCmp;
    if (timeCmp !== 0) return timeCmp;
  } else {
    if (timeCmp !== 0) return timeCmp;
    if (prioCmp !== 0) return prioCmp;
  }
  return a.sort_order - b.sort_order || a.created_at - b.created_at;
}

function buildTaskTree(tasks: Task[], sortMode: TaskSortMode = "time"): TaskTreeNode[] {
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
    nodes.sort((a, b) => compareTasksByMode(a.task, b.task, sortMode));
    for (const node of nodes) {
      if (node.children.length > 0) {
        sortNodes(node.children);
      }
    }
  };
  sortNodes(roots);
  return roots;
}

function formatDueBadge(task: Task, fallbackTz?: string): string | null {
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
    const tz = task.timezone || fallbackTz || undefined;
    try {
      const parts = new Intl.DateTimeFormat("sv-SE", {
        timeZone: tz,
        year: "numeric",
        month: "2-digit",
        day: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      }).format(new Date(task.start_at));
      return parts.replace(",", "");
    } catch {
      const dt = new Date(task.start_at);
      return `${dt.getFullYear()}-${String(dt.getMonth() + 1).padStart(2, "0")}-${String(dt.getDate()).padStart(2, "0")} ${String(dt.getHours()).padStart(2, "0")}:${String(dt.getMinutes()).padStart(2, "0")}`;
    }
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

export interface TaskListViewProps {
  embedded?: boolean;
  sortMode?: TaskSortMode;
}

export function TaskListView({
  embedded = false,
  sortMode: controlledSortMode,
}: TaskListViewProps = {}) {
  const activeView = useAppStore((s) => s.activeView);
  const tasks = useAppStore((s) => s.tasks);
  const lists = useAppStore((s) => s.lists);
  const tags = useAppStore((s) => s.tags);
  const todayDate = useAppStore((s) => s.todayDate);
  const timezone = useAppStore((s) => s.timezone);
  const todayCompletedCount = useAppStore((s) => s.todayCompletedCount);
  const selectedTaskId = useAppStore((s) => s.selectedTaskId);
  const loading = useAppStore((s) => s.loading);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const setTodayScope = useAppStore((s) => s.setTodayScope);
  const setTodayDisplayMode = useAppStore((s) => s.setTodayDisplayMode);
  const selectTask = useAppStore((s) => s.selectTask);
  const createList = useAppStore((s) => s.createList);
  const deleteList = useAppStore((s) => s.deleteList);
  const createTask = useAppStore((s) => s.createTask);
  const updateTask = useAppStore((s) => s.updateTask);
  const completeTask = useAppStore((s) => s.completeTask);
  const failTask = useAppStore((s) => s.failTask);
  const reverseTaskFailure = useAppStore((s) => s.reverseTaskFailure);
  const actionNotice = useAppStore((s) => s.actionNotice);
  const setActionNotice = useAppStore((s) => s.setActionNotice);
  const deleteTask = useAppStore((s) => s.deleteTask);

  useEffect(() => {
    if (!actionNotice) return;
    const t = window.setTimeout(() => setActionNotice(null), 3200);
    return () => window.clearTimeout(t);
  }, [actionNotice, setActionNotice]);
  const syncTaskInStore = useAppStore((s) => s.syncTaskInStore);
  const refreshAll = useAppStore((s) => s.refreshAll);
  const economySummary = useEconomyStore((s) => s.summary);
  const shimmerSeq = useEconomyStore((s) => s.shimmerSeq);
  const refreshEconomySummary = useEconomyStore((s) => s.refreshSummary);
  const aiStatus = useAiHubStore((s) => s.status);
  const createAiRequest = useAiHubStore((s) => s.createRequest);

  const [addingList, setAddingList] = useState(false);
  const [newListName, setNewListName] = useState("");
  const [newListColor, setNewListColor] = useState(LIST_COLORS[0]);
  const [listError, setListError] = useState<string | null>(null);
  const [filterPopover, setFilterPopover] = useState<"lists" | "tags" | null>(null);
  const listBtnRef = useRef<HTMLButtonElement>(null);
  const tagBtnRef = useRef<HTMLButtonElement>(null);
  const [collapsedIds, setCollapsedIds] = useState<Record<string, boolean>>({});
  const [activeSubtaskParentId, setActiveSubtaskParentId] = useState<string | null>(null);
  const [inlineSubtaskTitle, setInlineSubtaskTitle] = useState("");
  const [inlineSubtaskError, setInlineSubtaskError] = useState<string | null>(null);
  const [inlineSubtaskSubmitting, setInlineSubtaskSubmitting] = useState(false);
  const inlineSubtaskSubmittingRef = useRef(false);
  const [tunnelTask, setTunnelTask] = useState<Task | null>(null);
  const [wishPillShimmering, setWishPillShimmering] = useState(false);
  const [internalSortMode, setInternalSortMode] = useState<TaskSortMode>(readStoredTaskSortMode);
  const sortMode = controlledSortMode ?? internalSortMode;
  const handleSortModeChange = useCallback((next: TaskSortMode) => {
    setInternalSortMode(next);
    writeStoredTaskSortMode(next);
  }, []);

  const closeFilterPopover = useCallback(() => {
    setFilterPopover(null);
    setAddingList(false);
  }, []);
  useBackHandler(
    filterPopover === "lists",
    closeFilterPopover,
    "task-lists-popover",
  );
  useBackHandler(
    filterPopover === "tags",
    closeFilterPopover,
    "task-tags-popover",
  );

  useEffect(() => {
    if (economySummary === null) {
      void refreshEconomySummary(todayDate);
    }
  }, [economySummary, todayDate, refreshEconomySummary]);

  useEffect(() => {
    if (shimmerSeq <= 0) return;
    setWishPillShimmering(true);
    const timer = window.setTimeout(() => setWishPillShimmering(false), 680);
    return () => window.clearTimeout(timer);
  }, [shimmerSeq]);

  const scope = resolveTodayScope(activeView);
  const displayMode = resolveTodayDisplayMode(activeView);
  const isTagView = scope.kind === "tag";
  const isListView = scope.kind === "list";

  const listById = useMemo(() => {
    const map = new Map<string, List>();
    for (const item of lists) {
      map.set(item.id, item);
    }
    return map;
  }, [lists]);

  const viewHeader = useMemo(() => {
    switch (scope.kind) {
      case "inbox":
        return { title: "收集箱", subtitle: "随时捕捉灵光一现的想法" };
      case "next7":
        return { title: "最近7天", subtitle: `自 ${todayDate} 起未来一周` };
      case "tag":
        return { title: `#${scope.tag}`, subtitle: "按标签分类筛选" };
      case "list": {
        const list = lists.find((item) => item.id === scope.listId);
        return { title: list?.name ?? "清单", subtitle: "按自定义清单分类筛选" };
      }
      case "today":
      default:
        return { title: "今天", subtitle: todayDate };
    }
  }, [scope, lists, todayDate]);

  const tree = useMemo(() => buildTaskTree(tasks, sortMode), [tasks, sortMode]);
  const groupedTree = useMemo(() => {
    const overdueNodes: TaskTreeNode[] = [];
    const primaryNodes: TaskTreeNode[] = [];
    const laterNodes: TaskTreeNode[] = [];
    const completedNodes: TaskTreeNode[] = [];

    for (const node of tree) {
      if (node.task.status === "done") {
        completedNodes.push(node);
        continue;
      }
      const dueAnchor = node.task.end_date ?? node.task.start_date;
      if (dueAnchor !== null && dueAnchor < todayDate) {
        overdueNodes.push(node);
        continue;
      }
      if (
        scope.kind === "today" &&
        node.task.start_date !== null &&
        node.task.start_date > todayDate
      ) {
        laterNodes.push(node);
        continue;
      }
      primaryNodes.push(node);
    }

    return { overdueNodes, primaryNodes, laterNodes, completedNodes };
  }, [tree, scope.kind, todayDate]);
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

  async function handleCreateList(e: FormEvent) {
    e.preventDefault();
    const trimmed = newListName.trim();
    if (!trimmed) return;
    setListError(null);
    try {
      const created = await createList(trimmed, newListColor);
      setNewListName("");
      setAddingList(false);
      setFilterPopover(null);
      await setTodayScope({ kind: "list", listId: created.id });
    } catch (err) {
      setListError(err instanceof Error ? err.message : String(err));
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
    const isComposerOpen = activeSubtaskParentId === task.id;
    const dueBadge = formatDueBadge(task, timezone);
    const dueAnchor = task.end_date ?? task.start_date;
    const isOverdue =
      task.status === "todo" &&
      dueAnchor !== null &&
      dueAnchor < todayDate;
    const subtaskStats = hasChildren ? countSubtasks(node) : null;
    const taskList = task.list_id ? listById.get(task.list_id) ?? null : null;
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
          className="faro-transition liquid-glass group relative flex items-start gap-2.5 px-3 focus-within:z-30"
          style={{
            marginLeft: `${Math.min(depth, 6) * 22}px`,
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
                className="faro-transition flex h-5 w-5 items-center justify-center rounded hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-tertiary)" }}
              >
                {isCollapsed ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
              </button>
            )}
          </div>

          {/* Animated complete checkbox */}
          <AnimatedCheckbox
            checked={task.status === "done"}
            color={PRIORITY_COLOR[task.priority]}
            ariaLabel={`完成任务 ${task.title}`}
            className="mt-0.5"
            onToggle={() => {
              void completeTask(task.id).catch(() => {});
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
                className={`faro-content-text text-left leading-snug font-medium ${
                  task.status === "done" ? "line-through opacity-55" : ""
                }`}
                style={{ color: "var(--text-primary)" }}
              >
                {task.title}
              </button>
            </div>

            {(taskList ||
              dueBadge ||
              task.recurrence_rule_json ||
              task.reminders.length > 0 ||
              subtaskStats ||
              task.tags.length > 0 ||
              task.resistance_level === "l2" ||
              task.resistance_level === "l3" ||
              (task.postpone_days ?? 0) >= 2 ||
              Boolean(task.ice_broken) ||
              isTaskFailed(task) ||
              task.completion_outcome === "late") && (
              <div
                className="mt-1 flex flex-wrap items-center gap-1.5 text-[0.6875rem]"
                style={{ color: "var(--text-secondary)" }}
              >
                {task.resistance_level === "l2" && (
                  <span
                    className="inline-flex items-center gap-0.5 rounded-full px-1.5 py-0.5 font-semibold"
                    style={{
                      backgroundColor: "rgba(245, 158, 11, 0.14)",
                      color: "#d97706",
                    }}
                  >
                    <Flame size={10} />
                    L2 精英
                  </span>
                )}
                {task.resistance_level === "l3" && (
                  <span
                    className="inline-flex items-center gap-0.5 rounded-full px-1.5 py-0.5 font-semibold"
                    style={{
                      backgroundColor: task.ice_broken
                        ? "rgba(16, 185, 129, 0.14)"
                        : "rgba(244, 63, 94, 0.14)",
                      color: task.ice_broken ? "#059669" : "#e11d48",
                    }}
                  >
                    {task.ice_broken ? <ShieldCheck size={10} /> : <Shield size={10} />}
                    {task.ice_broken ? "L3 已破冰" : "L3 Boss"}
                  </span>
                )}
                {(task.postpone_days ?? 0) >= 2 && task.status === "todo" && (
                  <TaskDiagnosePill
                    task={task}
                    onDiagnosed={(updated) => {
                      syncTaskInStore(updated);
                      void refreshAll();
                      void refreshEconomySummary(todayDate);
                    }}
                  />
                )}
                <TaskOutcomeBadge task={task} compact />
                {taskList && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      void setTodayScope({ kind: "list", listId: taskList.id });
                    }}
                    className="faro-transition inline-flex items-center gap-1 rounded-full px-1.5 py-0.5 font-medium hover:brightness-95"
                    style={{
                      backgroundColor: "var(--bg-hover)",
                      color: "var(--text-primary)",
                    }}
                  >
                    <span
                      className="h-1.5 w-1.5 rounded-full"
                      style={{ backgroundColor: taskList.color ?? "var(--accent)" }}
                    />
                    {taskList.name}
                  </button>
                )}
                {dueBadge && (
                  <span
                    className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5"
                    style={{
                      backgroundColor: isOverdue
                        ? "rgba(239, 68, 68, 0.14)"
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
                      void setTodayScope({ kind: "tag", tag });
                    }}
                    className="faro-transition rounded-full px-1.5 py-0.5 hover:brightness-95"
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

          {/* Row actions */}
          <div className="flex shrink-0 items-center gap-1">
            {task.status === "todo" &&
              (task.resistance_level === "l2" ||
                task.resistance_level === "l3" ||
                Boolean(task.micro_step_0) ||
                Boolean(task.prep_draft_md)) && (
                <button
                  type="button"
                  aria-label={`破冰隧道 ${task.title}`}
                  title="打开单步破冰隧道"
                  onClick={(e) => {
                    e.stopPropagation();
                    setTunnelTask(task);
                  }}
                  className="faro-transition cloudy-press inline-flex h-7 items-center gap-1 rounded-lg px-2 text-[0.6875rem] font-semibold hover:brightness-95"
                  style={{
                    backgroundColor:
                      task.resistance_level === "l3"
                        ? "rgba(244, 63, 94, 0.14)"
                        : "rgba(245, 158, 11, 0.14)",
                    color: task.resistance_level === "l3" ? "#e11d48" : "#d97706",
                  }}
                >
                  {task.ice_broken ? <ShieldCheck size={11} /> : <Shield size={11} />}
                  <span>破冰隧道</span>
                </button>
              )}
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
              className={`faro-transition inline-flex h-7 items-center gap-0.5 rounded-lg px-1.5 text-[0.6875rem] hover:bg-black/5 dark:hover:bg-white/10 ${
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
            <span
              data-testid="task-score-pill"
              title="奖励分数"
              className="shrink-0 rounded-full px-1.5 py-0.5 text-[0.6875rem] font-medium tabular-nums"
              style={{
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-secondary)",
              }}
            >
              {computeDisplayTaskScore(task)} 分
            </span>
            <PriorityPicker
              compact
              value={task.priority}
              triggerLabel={`优先级：${PRIORITY_LABEL[task.priority]}（${task.title}）`}
              onChange={(p) => {
                void updateTask(task.id, { priority: p }).catch(() => {});
              }}
            />
            {task.status !== "done" && (
              <button
                type="button"
                aria-label={isTaskFailed(task) ? `撤销失败 ${task.title}` : `标记失败 ${task.title}`}
                title={isTaskFailed(task) ? "撤销失败" : "未完成 / 失败"}
                onClick={(e) => {
                  e.stopPropagation();
                  const occKey = task.recurrence_rule_json ? todayDate : null;
                  if (isTaskFailed(task)) {
                    void reverseTaskFailure(task.id, occKey).catch(() => {});
                  } else {
                    void failTask(task.id, occKey).catch(() => {});
                  }
                }}
                className={`faro-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-rose-500/10 hover:text-rose-500 ${
                  isTaskFailed(task) ? "opacity-100 text-rose-500" : "opacity-0 group-hover:opacity-100 focus:opacity-100"
                }`}
                style={{ color: isTaskFailed(task) ? "#e11d48" : "var(--text-tertiary)" }}
              >
                {isTaskFailed(task) ? <RotateCcw size={12} /> : <Ban size={12} />}
              </button>
            )}
            <button
              type="button"
              aria-label={`删除任务 ${task.title}`}
              onClick={() => void deleteTask(task.id).catch(() => {})}
              className="faro-transition flex h-7 w-7 items-center justify-center rounded-lg opacity-0 group-hover:opacity-100 focus:opacity-100 hover:bg-rose-500/10 hover:text-rose-500"
              style={{ color: "var(--text-tertiary)" }}
            >
              <Trash2 size={13} />
            </button>
          </div>
        </div>

        <SmoothCollapse open={isComposerOpen}>
          <form
            onSubmit={(e) => void handleInlineSubtaskSubmit(e, task)}
            className="mt-1 flex flex-col gap-1"
            style={{ marginLeft: `${Math.min(depth + 1, 6) * 22}px` }}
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
                className="faro-transition rounded-md px-2 py-0.5 text-[0.6875rem] font-medium text-white disabled:opacity-40"
                style={{ backgroundColor: "var(--accent)" }}
              >
                添加
              </button>
              <button
                type="button"
                aria-label="取消添加子任务"
                onClick={closeInlineSubtaskComposer}
                className="faro-transition flex h-6 w-6 items-center justify-center rounded hover:bg-black/5 dark:hover:bg-white/10"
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
      className={
        embedded
          ? "flex min-h-0 min-w-0 flex-1 flex-col gap-2.5"
          : "flex h-full min-w-0 flex-1 flex-col gap-3 overflow-hidden"
      }
      style={embedded ? undefined : { padding: "var(--density-pad)" }}
    >
      {/* Compact Header + Scope Switcher + Filter Popovers + List/Matrix Toggle */}
      {!embedded && (
      <header className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex flex-wrap items-center gap-2.5">
          <div>
            <h1
              className="text-xl font-bold tracking-tight"
              style={{ color: "var(--text-primary)" }}
            >
              {viewHeader.title}
            </h1>
            {viewHeader.subtitle && (
              <p className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
                {viewHeader.subtitle}
              </p>
            )}
          </div>

          <div
            role="group"
            aria-label="排序方式"
            className="inline-flex items-center rounded-full p-0.5 text-xs"
            style={{
              backgroundColor: "var(--bg-hover)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            {(["time", "priority"] as const).map((m) => {
              const active = sortMode === m;
              return (
                <button
                  key={m}
                  type="button"
                  aria-pressed={active}
                  onClick={() => handleSortModeChange(m)}
                  className="faro-transition rounded-full px-2.5 py-0.5 text-[11px] font-medium"
                  style={{
                    backgroundColor: active ? "var(--bg-surface)" : "transparent",
                    color: active ? "var(--accent)" : "var(--text-secondary)",
                    boxShadow: active ? "0 1px 2px rgba(0,0,0,0.06)" : "none",
                  }}
                >
                  {m === "time" ? "时间" : "优先级"}
                </button>
              );
            })}
          </div>
          <div
            role="tablist"
            aria-label="任务范围切换"
            className="inline-flex items-center gap-0.5 rounded-full p-1"
            style={{
              backgroundColor: "var(--bg-hover)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            {SCOPE_TABS.map((tab) => {
              const active = scope.kind === tab.kind;
              return (
                <button
                  key={tab.kind}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => void setTodayScope({ kind: tab.kind })}
                  className="faro-transition cloudy-press relative z-0 rounded-full px-3 py-1 text-xs font-medium"
                  style={{
                    color: active ? "var(--accent)" : "var(--text-secondary)",
                  }}
                >
                  {active && (
                    <motion.span
                      layoutId="task-scope-pill"
                      transition={SPRING_LIQUID}
                      aria-hidden="true"
                      className="liquid-lens-pill pointer-events-none absolute inset-0 -z-10 rounded-full"
                    />
                  )}
                  {tab.label}
                </button>
              );
            })}
          </div>

          {/* Compact 清单 ▾ Popover */}
          <span className="relative inline-flex">
            <button
              ref={listBtnRef}
              type="button"
              aria-expanded={filterPopover === "lists"}
              aria-haspopup="dialog"
              onClick={() =>
                setFilterPopover((prev) => (prev === "lists" ? null : "lists"))
              }
              className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs font-medium hover:brightness-95"
              style={{
                borderColor: isListView ? "var(--accent)" : "var(--border-subtle)",
                backgroundColor: isListView ? "var(--accent-soft)" : "var(--bg-glass)",
                color: isListView ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <FolderKanban size={12} />
              <span>{isListView ? viewHeader.title : "清单"}</span>
              <ChevronDown size={11} />
            </button>

            <SpringPopover
              open={filterPopover === "lists"}
              onClose={closeFilterPopover}
              anchorRef={listBtnRef}
              align="start"
              role="dialog"
              ariaLabel="按清单筛选"
              className="w-64 space-y-2 p-2.5"
            >
              <div className="flex items-center justify-between px-1">
                <span
                  className="text-[11px] font-semibold"
                  style={{ color: "var(--text-secondary)" }}
                >
                  选择清单
                </span>
                <button
                  type="button"
                  onClick={() => setAddingList((prev) => !prev)}
                  className="faro-transition inline-flex items-center gap-0.5 rounded-md px-1.5 py-0.5 text-[11px] font-medium"
                  style={{
                    color: "var(--accent)",
                    backgroundColor: "var(--accent-soft)",
                  }}
                >
                  <Plus size={11} />
                  新建
                </button>
              </div>

              <div className="max-h-52 space-y-0.5 overflow-y-auto">
                {lists.length === 0 ? (
                  <p
                    className="px-2 py-2 text-center text-[11px]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    暂无自定义清单
                  </p>
                ) : (
                  lists.map((list) => {
                    const active = scope.kind === "list" && scope.listId === list.id;
                    return (
                      <div key={list.id} className="group/item flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => {
                            setFilterPopover(null);
                            void setTodayScope(
                              active ? { kind: "today" } : { kind: "list", listId: list.id },
                            );
                          }}
                          className="faro-transition flex min-w-0 flex-1 items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium hover:bg-black/5 dark:hover:bg-white/10"
                          style={{
                            color: active ? "var(--accent)" : "var(--text-primary)",
                            backgroundColor: active ? "var(--accent-soft)" : undefined,
                          }}
                        >
                          <span
                            className="h-2 w-2 shrink-0 rounded-full"
                            style={{ backgroundColor: list.color ?? "var(--accent)" }}
                          />
                          <span className="truncate">{list.name}</span>
                        </button>
                        <button
                          type="button"
                          aria-label={`删除清单 ${list.name}`}
                          onClick={() => void deleteList(list.id).catch(() => {})}
                          className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md opacity-0 hover:bg-rose-500/10 hover:text-rose-500 group-hover/item:opacity-100 focus:opacity-100"
                          style={{ color: "var(--text-tertiary)" }}
                        >
                          <Trash2 size={11} />
                        </button>
                      </div>
                    );
                  })
                )}
              </div>

              {addingList && (
                <form
                  onSubmit={(e) => void handleCreateList(e)}
                  className="space-y-2 border-t pt-2"
                  style={{ borderColor: "var(--border-subtle)" }}
                >
                  <input
                    type="text"
                    autoFocus
                    value={newListName}
                    onChange={(e) => setNewListName(e.target.value)}
                    placeholder="输入清单名称..."
                    className="control-surface w-full px-2.5 py-1 text-xs"
                  />
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1">
                      {LIST_COLORS.map((c) => (
                        <button
                          key={c}
                          type="button"
                          aria-label={`清单颜色 ${c}`}
                          onClick={() => setNewListColor(c)}
                          className="h-4 w-4 rounded-full"
                          style={{
                            backgroundColor: c,
                            outline:
                              newListColor === c ? "2px solid var(--text-primary)" : "none",
                            outlineOffset: "1px",
                          }}
                        />
                      ))}
                    </div>
                    <button
                      type="submit"
                      disabled={!newListName.trim()}
                      className="faro-transition rounded-md px-2.5 py-1 text-[11px] font-medium text-white disabled:opacity-40"
                      style={{ backgroundColor: "var(--accent)" }}
                    >
                      创建
                    </button>
                  </div>
                  {listError && <p className="text-[11px] text-rose-500">{listError}</p>}
                </form>
              )}
            </SpringPopover>
          </span>

          {/* Compact 标签 ▾ Popover */}
          <span className="relative inline-flex">
            <button
              ref={tagBtnRef}
              type="button"
              aria-expanded={filterPopover === "tags"}
              aria-haspopup="dialog"
              onClick={() =>
                setFilterPopover((prev) => (prev === "tags" ? null : "tags"))
              }
              className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs font-medium hover:brightness-95"
              style={{
                borderColor: isTagView ? "var(--accent)" : "var(--border-subtle)",
                backgroundColor: isTagView ? "var(--accent-soft)" : "var(--bg-glass)",
                color: isTagView ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <TagIcon size={11} />
              <span>{isTagView ? `#${scope.tag}` : "标签"}</span>
              <ChevronDown size={11} />
            </button>

            <SpringPopover
              open={filterPopover === "tags"}
              onClose={closeFilterPopover}
              anchorRef={tagBtnRef}
              align="start"
              role="dialog"
              ariaLabel="按标签筛选"
              className="w-60 space-y-1.5 p-2.5"
            >
              <span
                className="block px-1 text-[11px] font-semibold"
                style={{ color: "var(--text-secondary)" }}
              >
                按标签筛选
              </span>
              {tags.length === 0 ? (
                <p
                  className="px-2 py-2 text-center text-[11px]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  添加任务时输入 #标签 即可自动归类
                </p>
              ) : (
                <div className="flex max-h-52 flex-wrap gap-1.5 overflow-y-auto px-0.5 py-1">
                  {tags.map((tagItem) => {
                    const active = scope.kind === "tag" && scope.tag === tagItem.name;
                    return (
                      <button
                        key={tagItem.name}
                        type="button"
                        onClick={() => {
                          setFilterPopover(null);
                          void setTodayScope(
                            active ? { kind: "today" } : { kind: "tag", tag: tagItem.name },
                          );
                        }}
                        className="faro-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium"
                        style={{
                          backgroundColor: active ? "var(--accent)" : "var(--accent-soft)",
                          color: active ? "#ffffff" : "var(--accent)",
                        }}
                      >
                        <span>#{tagItem.name}</span>
                        <span className="opacity-75 tabular-nums">{tagItem.task_count}</span>
                      </button>
                    );
                  })}
                </div>
              )}
            </SpringPopover>
          </span>

          {(isTagView || isListView) && (
            <button
              type="button"
              onClick={() => void setTodayScope({ kind: "today" })}
              className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium hover:brightness-95"
              style={{
                backgroundColor: "var(--bg-glass)",
                border: "1px solid var(--glass-border-rim)",
                color: "var(--text-secondary)",
              }}
            >
              <X size={12} />
              清除筛选
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {/* Inline 列表 ⇄ 四象限 segmented toggle */}
          <div
            role="group"
            aria-label="显示方式"
            className="inline-flex items-center gap-0.5 rounded-full p-0.5"
            style={{
              backgroundColor: "var(--bg-hover)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <button
              type="button"
              aria-pressed={displayMode === "list"}
              onClick={() => void setTodayDisplayMode("list")}
              className="faro-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium"
              style={{
                backgroundColor: displayMode === "list" ? "var(--bg-elevated)" : "transparent",
                color: displayMode === "list" ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <ListIcon size={12} />
              列表
            </button>
            <button
              type="button"
              aria-pressed={displayMode === "matrix"}
              onClick={() => void setTodayDisplayMode("matrix")}
              className="faro-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium"
              style={{
                backgroundColor: displayMode === "matrix" ? "var(--bg-elevated)" : "transparent",
                color: displayMode === "matrix" ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <Grid2x2 size={12} />
              四象限
            </button>
          </div>

          <button
            type="button"
            data-testid="wish-status-pill"
            onClick={() => void setActiveView({ key: "focus", tab: "rewards" })}
            className={`faro-transition cloudy-press liquid-glass inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-semibold hover:brightness-95 ${
              wishPillShimmering ? "wish-charge-shimmer" : ""
            }`}
            style={{ color: "var(--accent)" }}
            title="前往专注·奖励查看双轨进度"
          >
            <Gift size={11} />
            <span className="tabular-nums">
              消费池 {economySummary?.spend_balance ?? 0} · T3{" "}
              {economySummary?.t3_progress_pct ?? 0}%
            </span>
            {(economySummary?.pending_hold_balance ?? 0) > 0 && (
              <span
                className="inline-flex items-center gap-0.5 rounded-full px-1.5 text-[10px]"
                style={{
                  backgroundColor: "rgba(245, 158, 11, 0.18)",
                  color: "#d97706",
                }}
              >
                <Package size={9} />
                +{economySummary?.pending_hold_balance}
              </span>
            )}
          </button>

          <button
            type="button"
            data-testid="open-ai-hub-btn"
            aria-label="打开 AI 工作台委托"
            onClick={() => void setActiveView({ key: "ai" })}
            className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-[11px] font-medium hover:brightness-95"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-primary)",
            }}
          >
            <Sparkles size={11} style={{ color: "var(--accent)" }} />
            <span>委托 AI</span>
          </button>

          <span
            className="liquid-glass rounded-full px-2.5 py-0.5 text-xs font-medium tabular-nums"
            style={{ color: "var(--text-secondary)" }}
          >
            {tasks.length} 项
          </span>
        </div>
      </header>
      )}

      {!embedded && displayMode === "matrix" ? (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
          <EisenhowerView />
        </div>
      ) : (
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          {/* Cloudy desk calendar card on Today scope */}
          {!embedded && scope.kind === "today" && (
            <DeskCalendarCard
              todayDate={todayDate}
              completedCount={completedTodayCount}
              totalCount={totalTodayCount}
              onOpenCalendar={(dateStr, mode) =>
                void setActiveView({
                  key: "calendar",
                  initialDate: dateStr,
                  initialMode: mode,
                })
              }
            />
          )}

          {/* Progressive full-detail task composer */}
          <TaskComposerCard
            activeView={activeView}
            viewTitle={viewHeader.title}
            lists={lists}
            tags={tags}
            todayDate={todayDate}
            timezone={timezone}
            onCreateTask={createTask}
            aiConnected={Boolean(aiStatus?.last_seen)}
            onAskAiRefine={(task) => {
              void createAiRequest(
                `帮我整理并拆解任务「${task.title}」`,
                "request",
                { task_id: task.id, title: task.title },
              )
                .then(() => {
                  void setActiveView({ key: "ai" });
                })
                .catch(() => {});
            }}
          />

          {/* Task tree */}
          <div className="custom-scrollbar min-h-0 flex-1 overflow-y-auto pr-0.5">
            {loading && tasks.length === 0 ? (
              <div
                className="flex h-36 items-center justify-center text-sm"
                style={{ color: "var(--text-tertiary)" }}
              >
                正在加载...
              </div>
            ) : tree.length === 0 ? (
              <div className="glass-card flex h-40 flex-col items-center justify-center gap-1.5 text-center">
                <p className="text-sm font-medium" style={{ color: "var(--text-secondary)" }}>
                  这里暂时没有待办任务
                </p>
                <p className="text-xs" style={{ color: "var(--text-tertiary)" }}>
                  在上方输入框快速创建一条（输入 #标签 自动分类）
                </p>
              </div>
            ) : (
              <div className="flex flex-col" style={{ gap: "var(--density-gap)" }}>
                <AnimatePresence mode="popLayout" initial={false}>
                  {groupedTree.primaryNodes.map((node) => renderNode(node, 0))}
                </AnimatePresence>

                {groupedTree.overdueNodes.length > 0 && (
                  <CollapsibleSection
                    sectionId="task-list-overdue"
                    title="已逾期"
                    badge={groupedTree.overdueNodes.length}
                    className="pt-1"
                    bodyClassName="pt-1.5"
                  >
                    <div className="flex flex-col" style={{ gap: "var(--density-gap)" }}>
                      <AnimatePresence mode="popLayout" initial={false}>
                        {groupedTree.overdueNodes.map((node) => renderNode(node, 0))}
                      </AnimatePresence>
                    </div>
                  </CollapsibleSection>
                )}

                {groupedTree.laterNodes.length > 0 && (
                  <CollapsibleSection
                    sectionId="task-list-later"
                    title="稍后"
                    badge={groupedTree.laterNodes.length}
                    className="pt-1"
                    bodyClassName="pt-1.5"
                  >
                    <div className="flex flex-col" style={{ gap: "var(--density-gap)" }}>
                      <AnimatePresence mode="popLayout" initial={false}>
                        {groupedTree.laterNodes.map((node) => renderNode(node, 0))}
                      </AnimatePresence>
                    </div>
                  </CollapsibleSection>
                )}

                {groupedTree.completedNodes.length > 0 && (
                  <CollapsibleSection
                    sectionId="task-list-completed"
                    title="已完成"
                    badge={groupedTree.completedNodes.length}
                    className="pt-1"
                    bodyClassName="pt-1.5"
                  >
                    <div className="flex flex-col" style={{ gap: "var(--density-gap)" }}>
                      <AnimatePresence mode="popLayout" initial={false}>
                        {groupedTree.completedNodes.map((node) => renderNode(node, 0))}
                      </AnimatePresence>
                    </div>
                  </CollapsibleSection>
                )}
              </div>
            )}
          </div>
        </div>
      )}

      {actionNotice && (
        <div
          role="status"
          data-testid="action-notice-toast"
          className="liquid-pill fixed right-6 bottom-6 z-50 px-3.5 py-2 text-xs font-medium"
          style={{ color: "var(--text-primary)" }}
        >
          {actionNotice}
        </div>
      )}

      <SingleStepTunnelModal
        task={tunnelTask}
        onClose={() => setTunnelTask(null)}
      />
    </section>
  );
}
