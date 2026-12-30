import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Bell,
  Calendar,
  ChevronDown,
  ChevronRight,
  Flame,
  FolderKanban,
  Gift,
  Inbox,
  Package,
  Plus,
  Repeat,
  RotateCcw,
  Shield,
  ShieldCheck,
  Stethoscope,
  Tag as TagIcon,
  Trash2,
  X,
} from "lucide-react";
import {
  api,
  type DiagnoseAction,
  type List,
  type Priority,
  type Task,
} from "../lib/api";
import { useAppStore, type ActiveView } from "../stores/appStore";
import { useEconomyStore } from "../stores/economyStore";
import { useThemeStore } from "../stores/themeStore";
import {
  AnimatedCheckbox,
  SPRING_LIQUID,
  SPRING_SNAPPY,
  SmoothCollapse,
  SpringPopover,
} from "./MotionPrimitives";
import { BrainDumpModal } from "./BrainDumpModal";
import { DeskCalendarCard } from "./DeskCalendarCard";
import { HabitPanel } from "./HabitPanel";
import { PRIORITY_COLOR, PRIORITY_LABEL, PriorityPicker } from "./PriorityPicker";
import { formatRecurrenceSummary, parseRecurrenceRule } from "./CustomRecurrencePicker";
import { SingleStepTunnelModal } from "./SingleStepTunnelModal";

interface TaskTreeNode {
  task: Task;
  children: TaskTreeNode[];
}

const SCOPE_TABS: ReadonlyArray<{
  key: "today" | "inbox" | "next7";
  label: string;
}> = [
  { key: "today", label: "今天" },
  { key: "inbox", label: "收集箱" },
  { key: "next7", label: "最近7天" },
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
  { action: "swap_2min", label: "换 2 分钟机械步", hint: "替换为无脑启动微动作" },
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
        className="dida-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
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
              className="dida-transition flex w-full flex-col rounded-lg px-2 py-1.5 text-left hover:bg-black/5 disabled:opacity-45 dark:hover:bg-white/10"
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

/** Extracts inline `#tag` tokens from a quick-add title (if any) without stripping pure hashtags. */
function extractInlineTags(raw: string): { cleanTitle: string; tags: string[] } {
  const tags: string[] = [];
  const seen = new Set<string>();
  const cleaned = raw
    .replace(/(?:^|\s)#([^\s#]{1,24})/g, (match, tagName: string) => {
      const normalized = tagName.trim();
      if (normalized && !seen.has(normalized)) {
        seen.add(normalized);
        tags.push(normalized);
      }
      return match.startsWith(" ") ? " " : "";
    })
    .replace(/\s+/g, " ")
    .trim();
  return {
    cleanTitle: cleaned || raw.trim(),
    tags: cleaned ? tags : [],
  };
}

export function TaskListView() {
  const activeView = useAppStore((s) => s.activeView);
  const tasks = useAppStore((s) => s.tasks);
  const lists = useAppStore((s) => s.lists);
  const tags = useAppStore((s) => s.tags);
  const todayDate = useAppStore((s) => s.todayDate);
  const todayCompletedCount = useAppStore((s) => s.todayCompletedCount);
  const dataVersion = useAppStore((s) => s.dataVersion);
  const selectedTaskId = useAppStore((s) => s.selectedTaskId);
  const loading = useAppStore((s) => s.loading);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const selectTask = useAppStore((s) => s.selectTask);
  const createList = useAppStore((s) => s.createList);
  const deleteList = useAppStore((s) => s.deleteList);
  const createTask = useAppStore((s) => s.createTask);
  const updateTask = useAppStore((s) => s.updateTask);
  const completeTask = useAppStore((s) => s.completeTask);
  const deleteTask = useAppStore((s) => s.deleteTask);
  const restoreTask = useAppStore((s) => s.restoreTask);
  const syncTaskInStore = useAppStore((s) => s.syncTaskInStore);
  const refreshAll = useAppStore((s) => s.refreshAll);
  const visibleModules = useThemeStore((s) => s.theme.visible_modules);
  const economySummary = useEconomyStore((s) => s.summary);
  const shimmerSeq = useEconomyStore((s) => s.shimmerSeq);
  const refreshEconomySummary = useEconomyStore((s) => s.refreshSummary);

  const [quickTitle, setQuickTitle] = useState("");
  const [quickPriority, setQuickPriority] = useState<Priority>("none");
  const [quickListId, setQuickListId] = useState<string>("");
  const [addingList, setAddingList] = useState(false);
  const [newListName, setNewListName] = useState("");
  const [newListColor, setNewListColor] = useState(LIST_COLORS[0]);
  const [listError, setListError] = useState<string | null>(null);
  const [collapsedIds, setCollapsedIds] = useState<Record<string, boolean>>({});
  const [activeSubtaskParentId, setActiveSubtaskParentId] = useState<string | null>(null);
  const [inlineSubtaskTitle, setInlineSubtaskTitle] = useState("");
  const [inlineSubtaskError, setInlineSubtaskError] = useState<string | null>(null);
  const [inlineSubtaskSubmitting, setInlineSubtaskSubmitting] = useState(false);
  const inlineSubtaskSubmittingRef = useRef(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [tunnelTask, setTunnelTask] = useState<Task | null>(null);
  const [brainDumpOpen, setBrainDumpOpen] = useState(false);
  const [wishPillShimmering, setWishPillShimmering] = useState(false);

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

  const isTrash = activeView.key === "trash";
  const isCompleted = activeView.key === "completed";
  const isTagView = activeView.key === "tag";
  const isListView = activeView.key === "list";
  const canQuickAdd = !isTrash && !isCompleted;
  const showHabitColumn = visibleModules.habits && !isTrash && !isCompleted;

  const listById = useMemo(() => {
    const map = new Map<string, List>();
    for (const item of lists) {
      map.set(item.id, item);
    }
    return map;
  }, [lists]);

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
        return { title: `#${activeView.tag}`, subtitle: "按标签分类筛选" };
      case "list": {
        const list = lists.find((item) => item.id === activeView.listId);
        return { title: list?.name ?? "清单", subtitle: "按自定义清单分类筛选" };
      }
      default:
        return { title: "今天", subtitle: todayDate };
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

  async function handleCreateList(e: FormEvent) {
    e.preventDefault();
    const trimmed = newListName.trim();
    if (!trimmed) return;
    setListError(null);
    try {
      const created = await createList(trimmed, newListColor);
      setNewListName("");
      setAddingList(false);
      await setActiveView({ key: "list", listId: created.id });
    } catch (err) {
      setListError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleQuickAdd(e: FormEvent) {
    e.preventDefault();
    const raw = quickTitle.trim();
    if (!raw) return;
    setSubmitError(null);
    const { cleanTitle, tags: inlineTags } = extractInlineTags(raw);
    const mergedTags = Array.from(
      new Set([
        ...(activeView.key === "tag" ? [activeView.tag] : []),
        ...inlineTags,
      ]),
    );
    const resolvedListId =
      activeView.key === "list"
        ? activeView.listId
        : quickListId.trim() || null;

    try {
      await createTask({
        title: cleanTitle,
        priority: quickPriority,
        list_id: resolvedListId,
        tags: mergedTags.length > 0 ? mergedTags : undefined,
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
          className="dida-transition liquid-glass group relative flex items-start gap-2.5 px-3 focus-within:z-30"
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
                className={`dida-content-text text-left leading-snug font-medium ${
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
              Boolean(task.ice_broken)) && (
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
                {(task.postpone_days ?? 0) >= 2 && task.status === "todo" && !isTrash && (
                  <TaskDiagnosePill
                    task={task}
                    onDiagnosed={(updated) => {
                      syncTaskInStore(updated);
                      void refreshAll();
                      void refreshEconomySummary(todayDate);
                    }}
                  />
                )}
                {taskList && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      void setActiveView({ key: "list", listId: taskList.id });
                    }}
                    className="dida-transition inline-flex items-center gap-1 rounded-full px-1.5 py-0.5 font-medium hover:brightness-95"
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
                      void setActiveView({ key: "tag", tag });
                    }}
                    className="dida-transition rounded-full px-1.5 py-0.5 hover:brightness-95"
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
            {!isTrash &&
              task.status === "todo" &&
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
                  className="dida-transition cloudy-press inline-flex h-7 items-center gap-1 rounded-lg px-2 text-[0.6875rem] font-semibold hover:brightness-95"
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
      className="flex h-full min-w-0 flex-1 flex-col gap-3 overflow-hidden lg:flex-row"
      style={{ padding: "var(--density-pad)" }}
    >
      {/* Left / Main Task Workspace */}
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        {/* Compact Header + Scope Switcher */}
        <header className="mb-2.5 flex flex-wrap items-center justify-between gap-2.5">
          <div className="flex flex-wrap items-center gap-3">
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

            {!isTrash && !isCompleted && (
              <div
                role="tablist"
                aria-label="任务范围切换"
                className="inline-flex items-center gap-0.5 rounded-full p-1"
                style={{
                  backgroundColor: "var(--bg-hover)",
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
                      className="dida-transition cloudy-press relative z-0 rounded-full px-3 py-1 text-xs font-medium"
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
            )}

            {(isTagView || isListView) && (
              <button
                type="button"
                onClick={() => void setActiveView({ key: "today" })}
                className="dida-transition cloudy-press inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium hover:brightness-95"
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

          <span
            className="liquid-glass rounded-full px-2.5 py-0.5 text-xs font-medium tabular-nums"
            style={{ color: "var(--text-secondary)" }}
          >
            {tasks.length} 项
          </span>
        </header>

        {/* Inline Custom Lists & Tags Classification Ribbon (directly in Task Page!) */}
        {!isTrash && !isCompleted && (
          <div
            data-testid="task-classification-bar"
            className="glass-surface mb-3 space-y-2 rounded-2xl px-3 py-2"
          >
            {/* Custom Lists strip */}
            <div className="flex flex-wrap items-center gap-1.5">
              <span
                className="inline-flex items-center gap-1 text-[0.6875rem] font-semibold"
                style={{ color: "var(--text-tertiary)" }}
              >
                <FolderKanban size={12} />
                清单
              </span>
              {lists.map((list) => {
                const active =
                  activeView.key === "list" && activeView.listId === list.id;
                return (
                  <div
                    key={list.id}
                    className="group/chip inline-flex items-center rounded-full"
                    style={{
                      backgroundColor: active ? "var(--accent-soft)" : "var(--bg-hover)",
                      border: active
                        ? "1px solid var(--accent)"
                        : "1px solid var(--border-subtle)",
                    }}
                  >
                    <button
                      type="button"
                      onClick={() =>
                        void setActiveView(
                          active ? { key: "today" } : { key: "list", listId: list.id },
                        )
                      }
                      className="dida-transition inline-flex items-center gap-1.5 px-2.5 py-0.5 text-xs font-medium"
                      style={{
                        color: active ? "var(--accent)" : "var(--text-primary)",
                      }}
                    >
                      <span
                        className="h-2 w-2 rounded-full"
                        style={{ backgroundColor: list.color ?? "var(--accent)" }}
                      />
                      <span>{list.name}</span>
                    </button>
                    <button
                      type="button"
                      aria-label={`删除清单 ${list.name}`}
                      title={`删除清单 ${list.name}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        void deleteList(list.id).catch(() => {});
                      }}
                      className="mr-1 hidden h-4 w-4 items-center justify-center rounded-full hover:bg-rose-500/15 hover:text-rose-500 group-hover/chip:inline-flex"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      <X size={10} />
                    </button>
                  </div>
                );
              })}

              <button
                type="button"
                aria-label="新建清单"
                onClick={() => setAddingList((prev) => !prev)}
                className="dida-transition cloudy-press inline-flex items-center gap-1 rounded-full border border-dashed px-2.5 py-0.5 text-xs font-medium hover:bg-black/5 dark:hover:bg-white/10"
                style={{
                  borderColor: addingList ? "var(--accent)" : "var(--border-strong)",
                  color: addingList ? "var(--accent)" : "var(--text-secondary)",
                }}
              >
                <Plus size={12} />
                <span>新建清单</span>
              </button>

              {/* M5 Wish Status Pill + M6 Brain Dump Trigger */}
              <div className="ml-auto flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  data-testid="wish-status-pill"
                  onClick={() => void setActiveView({ key: "wishes" })}
                  className={`dida-transition cloudy-press liquid-glass inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-semibold hover:brightness-95 ${
                    wishPillShimmering ? "wish-charge-shimmer" : ""
                  }`}
                  style={{ color: "var(--accent)" }}
                  title="前往心愿池查看双轨进度"
                >
                  <Gift size={11} />
                  <span className="tabular-nums">
                    消费池 {economySummary?.spend_balance ?? 0} · T3{" "}
                    {economySummary?.t3_progress_pct ?? 0}%
                  </span>
                  {(economySummary?.pending_hold_balance ?? 0) > 0 && (
                    <span
                      className="inline-flex items-center gap-0.5 rounded-full px-1.5 py-0.2 text-[10px]"
                      style={{
                        backgroundColor: "rgba(245, 158, 11, 0.18)",
                        color: "#d97706",
                      }}
                    >
                      <Package size={9} />
                      +{economySummary?.pending_hold_balance}
                    </span>
                  )}
                  {economySummary?.wip_overloaded &&
                    (economySummary?.pending_hold_balance ?? 0) === 0 && (
                      <span
                        className="rounded-full px-1.5 text-[10px]"
                        style={{
                          backgroundColor: "rgba(245, 158, 11, 0.16)",
                          color: "#d97706",
                        }}
                      >
                        精力分散
                      </span>
                    )}
                </button>

                <button
                  type="button"
                  data-testid="open-brain-dump-btn"
                  aria-label="打开倾倒盒"
                  onClick={() => setBrainDumpOpen(true)}
                  className="dida-transition cloudy-press inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-medium hover:brightness-95"
                  style={{
                    borderColor: "var(--border-subtle)",
                    backgroundColor: "var(--bg-elevated)",
                    color: "var(--text-primary)",
                  }}
                >
                  <Inbox size={11} style={{ color: "var(--accent)" }} />
                  <span>倾倒盒</span>
                </button>
              </div>
            </div>

            {/* Freeform inline list creator */}
            <AnimatePresence initial={false}>
              {addingList && (
                <motion.form
                  key="inline-list-form"
                  initial={{ opacity: 0, height: 0 }}
                  animate={{ opacity: 1, height: "auto" }}
                  exit={{ opacity: 0, height: 0 }}
                  transition={SPRING_SNAPPY}
                  onSubmit={(e) => void handleCreateList(e)}
                  className="overflow-hidden"
                >
                  <div className="flex flex-wrap items-center gap-2 pt-1">
                    <input
                      type="text"
                      autoFocus
                      value={newListName}
                      onChange={(e) => setNewListName(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Escape") {
                          setAddingList(false);
                          setNewListName("");
                        }
                      }}
                      placeholder="输入清单名称，按回车创建..."
                      className="control-surface min-w-[160px] flex-1 px-2.5 py-1 text-xs"
                    />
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
                      className="dida-transition rounded-lg px-2.5 py-1 text-xs font-medium text-white disabled:opacity-40"
                      style={{ backgroundColor: "var(--accent)" }}
                    >
                      创建
                    </button>
                    <button
                      type="button"
                      aria-label="取消新建清单"
                      onClick={() => {
                        setAddingList(false);
                        setNewListName("");
                      }}
                      className="flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      <X size={12} />
                    </button>
                  </div>
                  {listError && (
                    <p className="mt-1 text-[0.6875rem] text-rose-500">{listError}</p>
                  )}
                </motion.form>
              )}
            </AnimatePresence>

            {/* Tags classification strip */}
            <div
              className="flex flex-wrap items-center gap-1.5 pt-1"
              style={{ borderTop: "1px solid var(--border-subtle)" }}
            >
              <span
                className="inline-flex items-center gap-1 text-[0.6875rem] font-semibold"
                style={{ color: "var(--text-tertiary)" }}
              >
                <TagIcon size={11} />
                标签
              </span>
              {tags.length > 0 ? (
                tags.map((tagItem) => {
                  const active =
                    activeView.key === "tag" && activeView.tag === tagItem.name;
                  return (
                    <button
                      key={tagItem.name}
                      type="button"
                      onClick={() =>
                        void setActiveView(
                          active ? { key: "today" } : { key: "tag", tag: tagItem.name },
                        )
                      }
                      className="dida-transition cloudy-press inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium"
                      style={{
                        backgroundColor: active ? "var(--accent)" : "var(--accent-soft)",
                        color: active ? "#ffffff" : "var(--accent)",
                      }}
                    >
                      <span>#{tagItem.name}</span>
                      <span className="opacity-75 tabular-nums">{tagItem.task_count}</span>
                    </button>
                  );
                })
              ) : (
                <span className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
                  添加任务时输入 #标签 即可自动归类
                </span>
              )}
            </div>
          </div>
        )}

        {/* Cloudy desk calendar card on Today view */}
        {activeView.key === "today" && (
          <DeskCalendarCard
            todayDate={todayDate}
            completedCount={completedTodayCount}
            totalCount={totalTodayCount}
            onOpenCalendar={
              visibleModules.calendar
                ? (dateStr, mode) =>
                    void setActiveView({
                      key: "calendar",
                      initialDate: dateStr,
                      initialMode: mode,
                    })
                : undefined
            }
          />
        )}

        {/* Quick add bar (with free list picker & inline #tag support) */}
        {canQuickAdd && (
          <form onSubmit={(e) => void handleQuickAdd(e)} className="relative z-20 mb-3">
            <div
              className="glass-card liquid-glass relative flex flex-wrap items-center gap-2 px-3 py-2"
              style={{ borderRadius: "var(--radius-card)" }}
            >
              <Plus size={16} style={{ color: "var(--text-tertiary)" }} />
              {activeView.key === "tag" && (
                <span
                  className="shrink-0 rounded-full px-2 py-0.5 text-xs font-medium"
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
                placeholder={`添加任务到「${viewHeader.title}」，支持 #标签，按 Enter 保存...`}
                className="min-w-[140px] flex-1 bg-transparent text-sm outline-none"
                style={{ color: "var(--text-primary)" }}
              />
              {activeView.key !== "list" && lists.length > 0 && (
                <select
                  aria-label="选择任务所属清单"
                  value={quickListId}
                  onChange={(e) => setQuickListId(e.target.value)}
                  className="control-surface max-w-[116px] truncate px-2 py-1 text-xs"
                >
                  <option value="">无清单</option>
                  {lists.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
                </select>
              )}
              <PriorityPicker
                value={quickPriority}
                onChange={setQuickPriority}
                triggerLabel={`新建任务优先级：${PRIORITY_LABEL[quickPriority]}`}
              />
              <button
                type="submit"
                disabled={!quickTitle.trim()}
                className="dida-transition cloudy-press rounded-lg px-3 py-1.5 text-xs font-medium text-white disabled:opacity-40"
                style={{ backgroundColor: "var(--accent)" }}
              >
                添加
              </button>
            </div>
            {submitError && (
              <p className="mt-1 px-1 text-xs text-rose-500">{submitError}</p>
            )}
          </form>
        )}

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
                {isTrash
                  ? "回收站是空的"
                  : isCompleted
                    ? "还没有已完成的任务"
                    : "这里暂时没有待办任务"}
              </p>
              {canQuickAdd && (
                <p className="text-xs" style={{ color: "var(--text-tertiary)" }}>
                  在上方输入框快速创建一条（输入 #标签 自动分类）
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
      </div>

      {/* Right Dedicated Habits Column (Merged into Task Page, strictly separate from task rows!) */}
      {showHabitColumn && <HabitPanel refreshSignal={dataVersion} />}

      <SingleStepTunnelModal
        task={tunnelTask}
        onClose={() => setTunnelTask(null)}
      />
      <BrainDumpModal
        open={brainDumpOpen}
        onClose={() => setBrainDumpOpen(false)}
      />
    </section>
  );
}
