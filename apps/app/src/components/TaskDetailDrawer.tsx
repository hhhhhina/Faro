import { TaskOutcomeBadge, computeDisplayTaskScore, isTaskFailed } from "./TaskOutcomeBadge";
import { useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowUpRight,
  Bell,
  Calendar,
  Clock,
  Eye,
  Flag,
  FolderOpen,
  Grid2x2,
  ListTree,
  Pencil,
  Plus,
  Repeat,
  RotateCcw,
  Shield,
  ShieldCheck,
  Sparkles,
  Tag,
  Trash2,
  X,
} from "lucide-react";
import {
  api,
  type DiagnoseAction,
  type Quadrant,
  type RecurrenceRule,
  type ReminderMode,
  type ResistanceLevel,
  type Task,
  type TaskReminderInput,
  type UpdateTaskInput,
} from "../lib/api";
import { useBackHandler } from "../hooks/useBackHandler";
import { useAppStore } from "../stores/appStore";
import { CollapsibleSection } from "./CollapsibleSection";
import { AnimatedCheckbox, SPRING_SMOOTH } from "./MotionPrimitives";
import { PRIORITY_COLOR, PriorityPicker } from "./PriorityPicker";
import {
  CustomRecurrencePicker,
  parseRecurrenceRule,
} from "./CustomRecurrencePicker";
import { SingleStepTunnelModal } from "./SingleStepTunnelModal";
import {
  addDays,
  diffDays,
  formatDateStr,
  shiftMsByDaysAndMinutes,
} from "./calendar/layout";

const QUADRANT_OPTIONS: { value: Quadrant | ""; label: string }[] = [
  { value: "", label: "自动推导" },
  { value: "q1_important_urgent", label: "重要且紧急" },
  { value: "q2_important_not_urgent", label: "重要不紧急" },
  { value: "q3_not_important_urgent", label: "不重要但紧急" },
  { value: "q4_neither", label: "不重要不紧急" },
];

const REMINDER_MODES: { value: ReminderMode; label: string }[] = [
  { value: "soft", label: "轻柔" },
  { value: "strong", label: "强提醒" },
  { value: "ongoing", label: "持续" },
];

const OFFSET_PRESETS = [
  { value: 0, label: "准时" },
  { value: -5, label: "提前 5 分钟" },
  { value: -10, label: "提前 10 分钟" },
  { value: -15, label: "提前 15 分钟" },
  { value: -30, label: "提前 30 分钟" },
  { value: -60, label: "提前 1 小时" },
  { value: -1440, label: "提前 1 天" },
];

const RESISTANCE_CHOICES: ReadonlyArray<{
  value: ResistanceLevel;
  label: string;
  color: string;
  bg: string;
}> = [
  { value: "l1", label: "L1 顺手", color: "var(--text-secondary)", bg: "var(--bg-hover)" },
  { value: "l2", label: "L2 精英", color: "#d97706", bg: "rgba(245, 158, 11, 0.14)" },
  { value: "l3", label: "L3 Boss", color: "#e11d48", bg: "rgba(244, 63, 94, 0.14)" },
];

const DRAWER_DIAGNOSE_ACTIONS: ReadonlyArray<{
  action: DiagnoseAction;
  label: string;
}> = [
  { action: "split_smaller", label: "拆成小步" },
  { action: "move_waiting", label: "移等待区" },
  { action: "swap_2min", label: "换 2 分钟" },
  { action: "send_to_cold", label: "进冷宫" },
];

const MARKDOWN_CHECKLIST_RE = /^- \[( |x|X)\]\s+(.*)$/;
const MARKDOWN_OPEN_TODO_RE = /^- \[ \]\s+(.+)$/;

function extractOpenMarkdownTodos(
  content: string,
): Array<{ lineIndex: number; text: string }> {
  const lines = content.split("\n");
  const todos: Array<{ lineIndex: number; text: string }> = [];
  let inCodeFence = false;
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (line.trimStart().startsWith("```")) {
      inCodeFence = !inCodeFence;
      continue;
    }
    if (inCodeFence) continue;
    const match = MARKDOWN_OPEN_TODO_RE.exec(line);
    if (match && match[1].trim()) {
      todos.push({ lineIndex: i, text: match[1].trim() });
    }
  }
  return todos;
}

function toggleMarkdownChecklistLine(content: string, lineIndex: number): string {
  const lines = content.split("\n");
  if (lineIndex < 0 || lineIndex >= lines.length) return content;
  const line = lines[lineIndex];
  const match = MARKDOWN_CHECKLIST_RE.exec(line);
  if (!match) return content;
  const isChecked = match[1].toLowerCase() === "x";
  lines[lineIndex] = `- [${isChecked ? " " : "x"}] ${match[2]}`;
  return lines.join("\n");
}

function formatEpochToHHMM(ms: number | null): string {
  if (ms === null) return "";
  const dt = new Date(ms);
  const hh = String(dt.getHours()).padStart(2, "0");
  const mm = String(dt.getMinutes()).padStart(2, "0");
  return `${hh}:${mm}`;
}

function combineDateAndHHMM(dateStr: string, hhmm: string): number | null {
  const dMatch = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateStr);
  const tMatch = /^(\d{2}):(\d{2})$/.exec(hhmm);
  if (!dMatch || !tMatch) return null;
  const year = parseInt(dMatch[1], 10);
  const month = parseInt(dMatch[2], 10);
  const day = parseInt(dMatch[3], 10);
  const hour = parseInt(tMatch[1], 10);
  const minute = parseInt(tMatch[2], 10);
  if (hour > 23 || minute > 59) return null;
  return new Date(year, month - 1, day, hour, minute, 0, 0).getTime();
}

function renderInlineMarkdown(text: string): ReactNode[] {
  const tokens: ReactNode[] = [];
  const pattern = /(\*\*[^*]+\*\*|`[^`]+`|\*[^*]+\*|\[[^\]]+\]\(https?:\/\/[^)\s]+\))/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let key = 0;

  while ((match = pattern.exec(text)) !== null) {
    if (match.index > lastIndex) {
      tokens.push(text.slice(lastIndex, match.index));
    }
    const raw = match[0];
    if (raw.startsWith("**") && raw.endsWith("**")) {
      tokens.push(<strong key={key++}>{raw.slice(2, -2)}</strong>);
    } else if (raw.startsWith("`") && raw.endsWith("`")) {
      tokens.push(
        <code
          key={key++}
          className="rounded px-1 py-0.5 font-mono text-[0.75rem]"
          style={{ backgroundColor: "var(--bg-hover)" }}
        >
          {raw.slice(1, -1)}
        </code>,
      );
    } else if (raw.startsWith("*") && raw.endsWith("*")) {
      tokens.push(<em key={key++}>{raw.slice(1, -1)}</em>);
    } else if (raw.startsWith("[")) {
      const linkMatch = /^\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)$/.exec(raw);
      if (linkMatch) {
        tokens.push(
          <a
            key={key++}
            href={linkMatch[2]}
            target="_blank"
            rel="noreferrer"
            className="underline"
            style={{ color: "var(--accent)" }}
          >
            {linkMatch[1]}
          </a>,
        );
      } else {
        tokens.push(raw);
      }
    }
    lastIndex = match.index + raw.length;
  }

  if (lastIndex < text.length) {
    tokens.push(text.slice(lastIndex));
  }
  return tokens;
}

function MarkdownPreview({
  content,
  onToggleChecklist,
}: {
  content: string;
  onToggleChecklist?: (lineIndex: number) => void;
}) {
  if (!content.trim()) {
    return (
      <p className="text-xs italic" style={{ color: "var(--text-tertiary)" }}>
        暂无备注内容，切换到编辑模式支持 Markdown。
      </p>
    );
  }

  const lines = content.split("\n");
  const blocks: ReactNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    if (line.startsWith("```")) {
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !lines[i].startsWith("```")) {
        codeLines.push(lines[i]);
        i += 1;
      }
      blocks.push(
        <pre
          key={`code-${i}`}
          className="overflow-x-auto rounded-lg p-2.5 font-mono text-xs"
          style={{ backgroundColor: "var(--bg-elevated)" }}
        >
          <code>{codeLines.join("\n")}</code>
        </pre>,
      );
      i += 1;
      continue;
    }

    if (/^###\s+/.test(line)) {
      blocks.push(
        <h4 key={i} className="mt-2 text-xs font-semibold">
          {renderInlineMarkdown(line.replace(/^###\s+/, ""))}
        </h4>,
      );
    } else if (/^##\s+/.test(line)) {
      blocks.push(
        <h3 key={i} className="mt-2.5 text-sm font-semibold">
          {renderInlineMarkdown(line.replace(/^##\s+/, ""))}
        </h3>,
      );
    } else if (/^#\s+/.test(line)) {
      blocks.push(
        <h2 key={i} className="mt-2.5 text-base font-semibold">
          {renderInlineMarkdown(line.replace(/^#\s+/, ""))}
        </h2>,
      );
    } else if (MARKDOWN_CHECKLIST_RE.test(line)) {
      const lineIndex = i;
      const checked = /^- \[(x|X)\]/.test(line);
      const label = line.replace(/^- \[( |x|X)\]\s+/, "");
      blocks.push(
        <div key={lineIndex} className="flex items-start gap-2 text-xs leading-relaxed">
          <input
            type="checkbox"
            aria-label={label}
            checked={checked}
            disabled={!onToggleChecklist}
            onChange={() => onToggleChecklist?.(lineIndex)}
            className="mt-1 cursor-pointer disabled:cursor-default"
          />
          <span className={checked ? "line-through opacity-60" : ""}>
            {renderInlineMarkdown(label)}
          </span>
        </div>,
      );
    } else if (/^[-*]\s+/.test(line)) {
      blocks.push(
        <div key={i} className="flex items-start gap-2 text-xs leading-relaxed">
          <span className="mt-1.5 h-1 w-1 shrink-0 rounded-full bg-current opacity-60" />
          <span>{renderInlineMarkdown(line.replace(/^[-*]\s+/, ""))}</span>
        </div>,
      );
    } else if (/^\d+\.\s+/.test(line)) {
      blocks.push(
        <p key={i} className="text-xs leading-relaxed">
          {renderInlineMarkdown(line)}
        </p>,
      );
    } else if (/^>\s+/.test(line)) {
      blocks.push(
        <blockquote
          key={i}
          className="border-l-2 pl-2.5 text-xs italic opacity-80"
          style={{ borderColor: "var(--accent)" }}
        >
          {renderInlineMarkdown(line.replace(/^>\s+/, ""))}
        </blockquote>,
      );
    } else if (line.trim() === "") {
      blocks.push(<div key={i} className="h-1.5" />);
    } else {
      blocks.push(
        <p key={i} className="text-xs leading-relaxed">
          {renderInlineMarkdown(line)}
        </p>,
      );
    }
    i += 1;
  }

  return <div className="space-y-1">{blocks}</div>;
}

export function TaskDetailDrawer() {
  const selectedTaskId = useAppStore((s) => s.selectedTaskId);
  const selectedTaskFallback = useAppStore((s) => s.selectedTaskFallback);
  const selectedTaskSubtasks = useAppStore((s) => s.selectedTaskSubtasks);
  const tasks = useAppStore((s) => s.tasks);
  const eisenhowerItems = useAppStore((s) => s.eisenhowerItems);
  const lists = useAppStore((s) => s.lists);
  const todayDate = useAppStore((s) => s.todayDate);
  const selectTask = useAppStore((s) => s.selectTask);
  const refreshSelectedSubtasks = useAppStore((s) => s.refreshSelectedSubtasks);
  const createTask = useAppStore((s) => s.createTask);
  const updateTask = useAppStore((s) => s.updateTask);
  const completeTask = useAppStore((s) => s.completeTask);
  const failTask = useAppStore((s) => s.failTask);
  const reverseTaskFailure = useAppStore((s) => s.reverseTaskFailure);
  const deleteTask = useAppStore((s) => s.deleteTask);
  const restoreTask = useAppStore((s) => s.restoreTask);
  const syncTaskInStore = useAppStore((s) => s.syncTaskInStore);
  const refreshAll = useAppStore((s) => s.refreshAll);

  const task: Task | null = useMemo(() => {
    if (!selectedTaskId) return null;
    const fromTasks = tasks.find((t) => t.id === selectedTaskId);
    if (fromTasks) return fromTasks;
    const fromMatrix = eisenhowerItems.find((i) => i.task.id === selectedTaskId);
    if (fromMatrix) return fromMatrix.task;
    if (selectedTaskFallback?.id === selectedTaskId) return selectedTaskFallback;
    return selectedTaskSubtasks.find((t) => t.id === selectedTaskId) ?? null;
  }, [selectedTaskId, tasks, eisenhowerItems, selectedTaskFallback, selectedTaskSubtasks]);

  const [titleDraft, setTitleDraft] = useState("");
  const [notesDraft, setNotesDraft] = useState("");
  const [notesMode, setNotesMode] = useState<"edit" | "preview">("edit");
  const [tagInput, setTagInput] = useState("");
  const [subtaskTitle, setSubtaskTitle] = useState("");
  const [startTimeDraft, setStartTimeDraft] = useState("");
  const [endTimeDraft, setEndTimeDraft] = useState("");
  const [saveState, setSaveState] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [promotingTodos, setPromotingTodos] = useState(false);
  const [microStepDraft, setMicroStepDraft] = useState("");
  const [prepDraftMd, setPrepDraftMd] = useState("");
  const [reminderMessageDraft, setReminderMessageDraft] = useState("");
  const [waitingReasonDraft, setWaitingReasonDraft] = useState("");
  const [scouting, setScouting] = useState(false);
  const [diagnosing, setDiagnosing] = useState(false);
  const [tunnelOpen, setTunnelOpen] = useState(false);
  const subtaskInputRef = useRef<HTMLInputElement>(null);
  const notesTextareaRef = useRef<HTMLTextAreaElement>(null);
  const promotingTaskIdRef = useRef<string | null>(null);
  const activeTaskIdRef = useRef<string | null>(selectedTaskId);
  activeTaskIdRef.current = selectedTaskId;

  useEffect(() => {
    if (!task) return;
    setTitleDraft(task.title);
    if (promotingTaskIdRef.current !== task.id) {
      setNotesDraft(task.notes_md);
    }
    setStartTimeDraft(formatEpochToHHMM(task.start_at));
    setEndTimeDraft(formatEpochToHHMM(task.end_at));
    setMicroStepDraft(task.micro_step_0 ?? "");
    setPrepDraftMd(task.prep_draft_md ?? "");
    setReminderMessageDraft(task.reminder_message ?? "");
    setWaitingReasonDraft(task.waiting_reason ?? "");
    setSaveState(null);
    setError(null);
  }, [task?.id, task?.updated_at]);

  useEffect(() => {
    if (notesMode !== "edit" || !notesTextareaRef.current) return;
    const el = notesTextareaRef.current;
    el.style.height = "auto";
    el.style.height = `${Math.max(112, el.scrollHeight)}px`;
  }, [notesDraft, notesMode, task?.id]);

  useEffect(() => {
    if (!task) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        selectTask(null);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [task, selectTask]);

  const isDeleted = Boolean(task && (task.deleted_at !== null || task.status === "deleted"));

  useBackHandler(
    selectedTaskId !== null,
    () => selectTask(null),
    "task-detail",
  );

  useEffect(() => {
    if (!task) return;
    void refreshSelectedSubtasks(task.id, isDeleted);
  }, [task?.id, isDeleted, refreshSelectedSubtasks]);

  const openMarkdownTodos = useMemo(
    () => extractOpenMarkdownTodos(notesDraft),
    [notesDraft],
  );

  const recurrenceRule = task ? parseRecurrenceRule(task.recurrence_rule_json) : null;
  const directSubtasks = selectedTaskSubtasks;
  const doneSubtaskCount = directSubtasks.filter((s) => s.status === "done").length;
  const notesBadge =
    openMarkdownTodos.length > 0
      ? `待办 ${openMarkdownTodos.length}`
      : notesDraft.trim().length > 0
        ? "有内容"
        : undefined;
  const advancedBadge = (() => {
    if (!task) return undefined;
    if (task.resistance_level === "l3") return "L3";
    if (task.resistance_level === "l2") return "L2";
    if (
      task.micro_step_0?.trim() ||
      task.prep_draft_md?.trim() ||
      task.reminder_message?.trim() ||
      task.waiting_reason?.trim()
    ) {
      return "已设";
    }
    return undefined;
  })();

  async function patchTask(patch: UpdateTaskInput) {
    if (!task || isDeleted) return;
    setError(null);
    try {
      await updateTask(task.id, patch);
      setSaveState("已保存");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleTitleBlur() {
    const trimmed = titleDraft.trim();
    if (!trimmed) {
      setTitleDraft(task!.title);
      return;
    }
    if (trimmed !== task!.title) {
      await patchTask({ title: trimmed });
    }
  }

  async function handleNotesBlur() {
    if (!task || promotingTaskIdRef.current === task.id) return;
    if (notesDraft !== task.notes_md) {
      await patchTask({ notes_md: notesDraft });
    }
  }

  async function handleReminderMessageBlur() {
    if (!task || isDeleted) return;
    const trimmed = reminderMessageDraft.trim();
    const nextValue = trimmed.length > 0 ? trimmed : null;
    const currentValue = task.reminder_message ?? null;
    if (nextValue === currentValue) {
      if (reminderMessageDraft !== (currentValue ?? "")) {
        setReminderMessageDraft(currentValue ?? "");
      }
      return;
    }
    await patchTask({ reminder_message: nextValue });
  }

  async function handleWaitingReasonBlur() {
    if (!task || isDeleted) return;
    const trimmed = waitingReasonDraft.trim();
    const nextValue = trimmed.length > 0 ? trimmed : null;
    const currentValue = task.waiting_reason ?? null;
    if (nextValue === currentValue) {
      if (waitingReasonDraft !== (currentValue ?? "")) {
        setWaitingReasonDraft(currentValue ?? "");
      }
      return;
    }
    await patchTask({ waiting_reason: nextValue });
  }

  async function handlePrepBlur() {
    if (!task || isDeleted) return;
    const nextStep = microStepDraft.trim() || null;
    const nextDraft = prepDraftMd.trim() || null;
    if (nextStep === (task.micro_step_0 ?? null) && nextDraft === (task.prep_draft_md ?? null)) {
      return;
    }
    setError(null);
    try {
      if (typeof api.taskAttachPrep === "function") {
        const updated = await api.taskAttachPrep(
          task.id,
          microStepDraft.trim(),
          prepDraftMd.trim(),
          task.resistance_level ?? null,
        );
        syncTaskInStore(updated);
      } else {
        await patchTask({ micro_step_0: nextStep, prep_draft_md: nextDraft });
      }
      setSaveState("已保存");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleDrawerScout() {
    if (!task || isDeleted || scouting || typeof api.aiScoutTask !== "function") return;
    setScouting(true);
    setError(null);
    try {
      const scout = await api.aiScoutTask(task.id, true);
      setMicroStepDraft(scout.micro_step_0);
      setPrepDraftMd(scout.prep_draft_md);
      syncTaskInStore({
        ...task,
        micro_step_0: scout.micro_step_0,
        prep_draft_md: scout.prep_draft_md,
        resistance_level: scout.suggested_resistance,
      });
      setSaveState(scout.used_ai ? "AI 已破盾" : "离线已破盾");
      void refreshAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setScouting(false);
    }
  }

  async function handleDrawerDiagnose(action: DiagnoseAction) {
    if (!task || isDeleted || diagnosing || typeof api.taskDiagnose !== "function") return;
    setDiagnosing(true);
    setError(null);
    try {
      const updated = await api.taskDiagnose(task.id, action);
      syncTaskInStore(updated);
      setSaveState("已应用诊断");
      void refreshAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setDiagnosing(false);
    }
  }

  async function handleStartDateChange(nextStartDate: string) {
    if (!nextStartDate) {
      await patchTask({
        start_date: null,
        end_date: null,
        start_at: null,
        end_at: null,
      });
      return;
    }

    const current = task!;
    const patch: UpdateTaskInput = { start_date: nextStartDate };

    if (current.start_date) {
      const dayDelta = diffDays(current.start_date, nextStartDate);
      if (dayDelta !== 0) {
        if (current.end_date) {
          const shiftedEnd = addDays(current.end_date, dayDelta);
          patch.end_date = shiftedEnd < nextStartDate ? nextStartDate : shiftedEnd;
        }
        if (current.start_at !== null) {
          patch.start_at = shiftMsByDaysAndMinutes(current.start_at, dayDelta, 0);
        }
        if (current.end_at !== null) {
          patch.end_at = shiftMsByDaysAndMinutes(current.end_at, dayDelta, 0);
        }
      }
    } else {
      if (current.end_date && current.end_date < nextStartDate) {
        patch.end_date = nextStartDate;
      }
      if (current.start_at !== null) {
        const anchorDate = formatDateStr(new Date(current.start_at));
        const dayDelta = diffDays(anchorDate, nextStartDate);
        if (dayDelta !== 0) {
          patch.start_at = shiftMsByDaysAndMinutes(current.start_at, dayDelta, 0);
          if (current.end_at !== null) {
            patch.end_at = shiftMsByDaysAndMinutes(current.end_at, dayDelta, 0);
          }
        }
      } else if (current.end_at !== null) {
        const anchorDate = formatDateStr(new Date(current.end_at));
        const dayDelta = diffDays(anchorDate, nextStartDate);
        if (dayDelta !== 0) {
          patch.end_at = shiftMsByDaysAndMinutes(current.end_at, dayDelta, 0);
        }
      }
    }

    await patchTask(patch);
  }

  async function handleTimeChange(kind: "start" | "end", hhmm: string) {
    if (kind === "start") {
      setStartTimeDraft(hhmm);
      if (!hhmm) {
        await patchTask({ start_at: null });
        return;
      }
      const dateStr = task!.start_date ?? todayDate;
      const ms = combineDateAndHHMM(dateStr, hhmm);
      if (ms !== null) {
        await patchTask({ start_date: dateStr, start_at: ms, is_all_day: false });
      }
    } else {
      setEndTimeDraft(hhmm);
      if (!hhmm) {
        await patchTask({ end_at: null });
        return;
      }
      const dateStr = task!.end_date ?? task!.start_date ?? todayDate;
      const ms = combineDateAndHHMM(dateStr, hhmm);
      if (ms !== null) {
        await patchTask({ end_date: dateStr, end_at: ms, is_all_day: false });
      }
    }
  }

  function toReminderInputs(): TaskReminderInput[] {
    return task!.reminders.map((r) => ({
      offset_minutes: r.offset_minutes,
      fixed_time: r.fixed_time,
      mode: r.mode,
    }));
  }

  async function handleAddReminder() {
    const next: TaskReminderInput[] = [
      ...toReminderInputs(),
      task!.is_all_day
        ? { offset_minutes: 0, fixed_time: "09:00", mode: "soft" }
        : { offset_minutes: -15, fixed_time: null, mode: "soft" },
    ];
    await patchTask({ reminders: next });
  }

  async function handleUpdateReminder(idx: number, patch: Partial<TaskReminderInput>) {
    const next = toReminderInputs().map((item, i) =>
      i === idx ? { ...item, ...patch } : item,
    );
    await patchTask({ reminders: next });
  }

  async function handleRemoveReminder(idx: number) {
    const next = toReminderInputs().filter((_, i) => i !== idx);
    await patchTask({ reminders: next });
  }

  async function handleRecurrenceChange(nextRule: RecurrenceRule | null) {
    await patchTask({
      recurrence_rule_json: nextRule ? JSON.stringify(nextRule) : null,
    });
  }

  async function handleAddTag(e: FormEvent) {
    e.preventDefault();
    const cleaned = tagInput.trim().replace(/^#+/, "");
    if (!cleaned) return;
    if (!task!.tags.includes(cleaned)) {
      await patchTask({ tags: [...task!.tags, cleaned] });
    }
    setTagInput("");
  }

  async function handleRemoveTag(tag: string) {
    await patchTask({ tags: task!.tags.filter((t) => t !== tag) });
  }

  async function handleAddSubtask(e: FormEvent) {
    e.preventDefault();
    const trimmed = subtaskTitle.trim();
    if (!trimmed) return;
    setError(null);
    try {
      await createTask({
        title: trimmed,
        parent_task_id: task!.id,
        list_id: task!.list_id,
        is_all_day: true,
      });
      setSubtaskTitle("");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleToggleChecklist(lineIndex: number) {
    if (!task || isDeleted) return;
    const nextNotes = toggleMarkdownChecklistLine(notesDraft, lineIndex);
    if (nextNotes === notesDraft) return;
    setNotesDraft(nextNotes);
    await patchTask({ notes_md: nextNotes });
  }

  async function handlePromoteMarkdownTodos() {
    if (
      !task ||
      isDeleted ||
      openMarkdownTodos.length === 0 ||
      promotingTodos ||
      promotingTaskIdRef.current
    ) {
      return;
    }
    const targetTaskId = task.id;
    const targetListId = task.list_id;
    const initialNotes = notesDraft;
    const todosToPromote = [...openMarkdownTodos];

    promotingTaskIdRef.current = targetTaskId;
    setPromotingTodos(true);
    setError(null);
    const promotedIndices = new Set<number>();
    let lastError: string | null = null;
    try {
      for (const todo of todosToPromote) {
        try {
          await createTask({
            title: todo.text,
            parent_task_id: targetTaskId,
            list_id: targetListId,
            is_all_day: true,
          });
          promotedIndices.add(todo.lineIndex);
        } catch (err) {
          lastError = err instanceof Error ? err.message : String(err);
          break;
        }
      }
      if (promotedIndices.size > 0) {
        const nextNotes = initialNotes
          .split("\n")
          .filter((_, idx) => !promotedIndices.has(idx))
          .join("\n");
        if (activeTaskIdRef.current === targetTaskId) {
          setNotesDraft(nextNotes);
        }
        try {
          await updateTask(targetTaskId, { notes_md: nextNotes });
          if (activeTaskIdRef.current === targetTaskId) {
            setSaveState("已保存");
          }
        } catch (err) {
          lastError = err instanceof Error ? err.message : String(err);
        }
      }
      if (lastError && activeTaskIdRef.current === targetTaskId) {
        setError(lastError);
      }
    } finally {
      if (promotingTaskIdRef.current === targetTaskId) {
        promotingTaskIdRef.current = null;
      }
      setPromotingTodos(false);
    }
  }

  return (
    <AnimatePresence>
      {task && (
        <motion.aside
          key="task-detail-drawer"
          data-testid="task-detail-drawer"
          initial={{ opacity: 0, x: 28 }}
          animate={{ opacity: 1, x: 0 }}
          exit={{ opacity: 0, x: 28 }}
          transition={SPRING_SMOOTH}
          className="glass-drawer task-detail-sheet fixed inset-0 z-40 flex h-full w-full flex-col md:static md:z-20 md:w-[380px] md:shrink-0"
        >
          {/* Header */}
          <header
            className="flex items-center justify-between gap-2 px-4 py-3"
            style={{ borderBottom: "1px solid var(--border-subtle)" }}
          >
            <div className="flex items-center gap-2">
              <AnimatedCheckbox
                checked={task.status === "done"}
                disabled={isDeleted}
                color={PRIORITY_COLOR[task.priority]}
                ariaLabel={`完成任务 ${task.title}`}
                onToggle={() => {
                  if (!isDeleted) {
                    void completeTask(task.id).catch((err) =>
                      setError(err instanceof Error ? err.message : String(err)),
                    );
                  }
                }}
              />
          <span className="text-xs font-medium" style={{ color: "var(--text-secondary)" }}>
            任务详情
          </span>
          <TaskOutcomeBadge task={task} />
          {saveState && (
            <span
              className="rounded-full px-1.5 py-0.5 text-[0.625rem]"
              style={{
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent)",
              }}
            >
              {saveState}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1">
          {isDeleted ? (
            <button
              type="button"
              onClick={() =>
                void restoreTask(task.id).catch((err) =>
                  setError(err instanceof Error ? err.message : String(err)),
                )
              }
              className="inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium"
              style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent)" }}
            >
              <RotateCcw size={12} />
              恢复
            </button>
          ) : (
            <>
              {isTaskFailed(task) ? (
                <button
                  type="button"
                  onClick={() => {
                    const occKey = task.recurrence_rule_json ? todayDate : null;
                    void reverseTaskFailure(task.id, occKey).catch((err) =>
                      setError(err instanceof Error ? err.message : String(err)),
                    );
                  }}
                  className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium hover:brightness-95"
                  style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent)" }}
                >
                  撤销失败
                </button>
              ) : (
                <button
                  type="button"
                  onClick={() => {
                    const occKey = task.recurrence_rule_json ? todayDate : null;
                    void failTask(task.id, occKey).catch((err) =>
                      setError(err instanceof Error ? err.message : String(err)),
                    );
                  }}
                  className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs font-medium hover:bg-rose-500/10 hover:text-rose-500"
                  style={{ color: "var(--text-secondary)" }}
                >
                  未完成 / 失败
                </button>
              )}
              <button
                type="button"
                aria-label="移入回收站"
              onClick={() =>
                void deleteTask(task.id).catch((err) =>
                  setError(err instanceof Error ? err.message : String(err)),
                )
              }
              className="faro-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-rose-500/10 hover:text-rose-500"
              style={{ color: "var(--text-secondary)" }}
            >
              <Trash2 size={14} />
              </button>
            </>
          )}
          <button
            type="button"
            aria-label="关闭详情面板"
            onClick={() => selectTask(null)}
            className="faro-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <X size={15} />
          </button>
        </div>
      </header>

      {/* Body */}
      <div className="custom-scrollbar flex-1 space-y-5 overflow-y-auto px-4 py-4">
        {error && (
          <div className="rounded-xl bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
            {error}
          </div>
        )}

        {/* Title */}
        <input
          type="text"
          disabled={isDeleted}
          value={titleDraft}
          onChange={(e) => setTitleDraft(e.target.value)}
          onBlur={() => void handleTitleBlur()}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.currentTarget.blur();
            }
          }}
          className="w-full bg-transparent text-lg font-semibold tracking-tight outline-none"
          style={{ color: "var(--text-primary)" }}
        />

        {/* Core metadata */}
        <section className="space-y-3">
          {/* List */}
          <div className="flex items-center justify-between gap-3">
            <label
              className="flex items-center gap-1.5 text-xs"
              style={{ color: "var(--text-secondary)" }}
            >
              <FolderOpen size={13} />
              清单
            </label>
            <select
              disabled={isDeleted}
              value={task.list_id ?? ""}
              onChange={(e) => void patchTask({ list_id: e.target.value || null })}
              className="control-surface max-w-[200px] flex-1 px-2.5 py-1.5 text-xs"
            >
              <option value="">收集箱</option>
              {lists.map((list) => (
                <option key={list.id} value={list.id}>
                  {list.name}
                </option>
              ))}
            </select>
          </div>

          {/* Priority */}
          <div className="flex items-center justify-between gap-3">
            <span
              className="flex items-center gap-1.5 text-xs"
              style={{ color: "var(--text-secondary)" }}
            >
              <Flag size={13} />
              优先级
            </span>
            <PriorityPicker
              value={task.priority}
              disabled={isDeleted}
              onChange={(p) => void patchTask({ priority: p })}
            />
          </div>

          {/* Reward score & estimated minutes */}
          <div className="flex items-center justify-between gap-3">
            <span className="flex items-center gap-1.5 text-xs" style={{ color: "var(--text-secondary)" }}>
              奖励分数
            </span>
            <div className="flex items-center gap-2">
              <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                <input
                  type="number"
                  min={1}
                  max={200}
                  disabled={isDeleted}
                  aria-label="奖励分数"
                  key={`pts-${task.id}-${task.reward_points ?? ""}`}
                  defaultValue={task.reward_points ?? computeDisplayTaskScore(task)}
                  onBlur={(e) => {
                    const v = Number.parseInt(e.target.value, 10);
                    if (Number.isFinite(v) && v >= 1 && v <= 200 && v !== task.reward_points) {
                      void patchTask({ reward_points: v });
                    }
                  }}
                  className="control-surface w-16 px-2 py-1 text-right text-xs tabular-nums"
                />
                <span>分</span>
              </label>
              <label className="flex items-center gap-1 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                <input
                  type="number"
                  min={1}
                  max={600}
                  disabled={isDeleted}
                  aria-label="预估时长"
                  placeholder="分钟"
                  key={`min-${task.id}-${task.estimated_minutes ?? ""}`}
                  defaultValue={task.estimated_minutes ?? ""}
                  onBlur={(e) => {
                    const raw = e.target.value.trim();
                    const next = raw === "" ? null : Number.parseInt(raw, 10);
                    if (next === null || (Number.isFinite(next) && next >= 1 && next <= 600)) {
                      if (next !== (task.estimated_minutes ?? null)) {
                        void patchTask({ estimated_minutes: next });
                      }
                    }
                  }}
                  className="control-surface w-16 px-2 py-1 text-right text-xs tabular-nums"
                />
                <span>分钟</span>
              </label>
            </div>
          </div>

          {/* Quadrant */}
          <div className="flex items-center justify-between gap-3">
            <label
              className="flex items-center gap-1.5 text-xs"
              style={{ color: "var(--text-secondary)" }}
            >
              <Grid2x2 size={13} />
              四象限
            </label>
            <select
              disabled={isDeleted}
              value={task.quadrant_override ?? ""}
              onChange={(e) =>
                void patchTask({
                  quadrant_override: (e.target.value || null) as Quadrant | null,
                })
              }
              className="control-surface max-w-[200px] flex-1 px-2.5 py-1.5 text-xs"
            >
              {QUADRANT_OPTIONS.map((opt) => (
                <option key={opt.value || "auto"} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>
        </section>

        {/* Schedule & timeblock */}
        <section
          className="space-y-2.5 pt-4"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center justify-between">
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Calendar size={13} />
              日期与时间段
            </h3>
            <label
              className="flex cursor-pointer items-center gap-1.5 text-xs"
              style={{ color: "var(--text-secondary)" }}
            >
              <input
                type="checkbox"
                disabled={isDeleted}
                checked={task.is_all_day}
                onChange={(e) => {
                  const isAllDay = e.target.checked;
                  void patchTask(
                    isAllDay
                      ? { is_all_day: true, start_at: null, end_at: null }
                      : { is_all_day: false },
                  );
                }}
              />
              全天
            </label>
          </div>

          <div className="grid grid-cols-2 gap-2">
            <div>
              <label
                htmlFor="task-detail-start-date"
                className="mb-1 block text-[0.6875rem]"
                style={{ color: "var(--text-tertiary)" }}
              >
                开始日期
              </label>
              <input
                id="task-detail-start-date"
                type="date"
                disabled={isDeleted}
                value={task.start_date ?? ""}
                onChange={(e) => void handleStartDateChange(e.target.value)}
                className="control-surface w-full px-2 py-1.5 text-xs"
              />
            </div>
            <div>
              <label className="mb-1 block text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
                结束日期
              </label>
              <input
                type="date"
                disabled={isDeleted}
                value={task.end_date ?? ""}
                onChange={(e) =>
                  void patchTask({ end_date: e.target.value || null })
                }
                className="control-surface w-full px-2 py-1.5 text-xs"
              />
            </div>
          </div>

          {!task.is_all_day && (
            <div className="grid grid-cols-2 gap-2">
              <div>
                <label
                  className="mb-1 flex items-center gap-1 text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  <Clock size={10} />
                  开始时间
                </label>
                <input
                  type="time"
                  disabled={isDeleted}
                  value={startTimeDraft}
                  onChange={(e) => void handleTimeChange("start", e.target.value)}
                  className="control-surface w-full px-2 py-1.5 text-xs"
                />
              </div>
              <div>
                <label
                  className="mb-1 flex items-center gap-1 text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  <Clock size={10} />
                  结束时间
                </label>
                <input
                  type="time"
                  disabled={isDeleted}
                  value={endTimeDraft}
                  onChange={(e) => void handleTimeChange("end", e.target.value)}
                  className="control-surface w-full px-2 py-1.5 text-xs"
                />
              </div>
            </div>
          )}

          {(task.start_date || task.end_date || task.start_at || task.end_at) && (
            <button
              type="button"
              disabled={isDeleted}
              onClick={() =>
                void patchTask({
                  start_date: null,
                  end_date: null,
                  start_at: null,
                  end_at: null,
                })
              }
              className="text-[0.6875rem] underline opacity-75 hover:opacity-100"
              style={{ color: "var(--text-secondary)" }}
            >
              清除日期与时间
            </button>
          )}
        </section>

        {/* Custom Recurrence Picker */}
        <section
          className="pt-4"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center justify-between gap-3">
            <span
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Repeat size={13} />
              重复规则
            </span>
            <CustomRecurrencePicker
              key={task.id}
              rule={recurrenceRule}
              anchorDate={task.start_date ?? todayDate}
              disabled={isDeleted}
              onChange={(nextRule) => void handleRecurrenceChange(nextRule)}
            />
          </div>
        </section>

        {/* Tags */}
        <section
          className="space-y-2 pt-4"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <h3
            className="flex items-center gap-1.5 text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            <Tag size={13} />
            标签
          </h3>
          <div className="flex flex-wrap gap-1.5">
            {task.tags.map((tag) => (
              <span
                key={tag}
                className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                #{tag}
                <button
                  type="button"
                  aria-label={`移除标签 ${tag}`}
                  onClick={() => void handleRemoveTag(tag)}
                  className="hover:opacity-70"
                >
                  <X size={10} />
                </button>
              </span>
            ))}
          </div>
          <form onSubmit={(e) => void handleAddTag(e)} className="flex gap-1.5">
            <input
              type="text"
              disabled={isDeleted}
              value={tagInput}
              onChange={(e) => setTagInput(e.target.value)}
              placeholder="输入标签后回车..."
              className="control-surface flex-1 px-2.5 py-1 text-xs"
            />
            <button
              type="submit"
              disabled={isDeleted || !tagInput.trim()}
              className="rounded-lg px-2.5 py-1 text-xs font-medium text-white disabled:opacity-40"
              style={{ backgroundColor: "var(--accent)" }}
            >
              添加
            </button>
          </form>
        </section>

        {/* Collapsible: Notes */}
        <section
          className="pt-3"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <CollapsibleSection
            sectionId="task-detail-notes"
            title={
              <span className="inline-flex items-center gap-1.5">
                <Pencil size={13} />
                备注
              </span>
            }
            badge={notesBadge}
            bodyClassName="pt-2"
            rightSlot={
              <div
                className="flex items-center gap-0.5 rounded-lg p-0.5"
                style={{ backgroundColor: "var(--bg-hover)" }}
              >
                <button
                  type="button"
                  onClick={() => setNotesMode("edit")}
                  className="faro-transition inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[0.6875rem] font-medium"
                  style={{
                    backgroundColor:
                      notesMode === "edit" ? "var(--bg-elevated)" : "transparent",
                    color:
                      notesMode === "edit"
                        ? "var(--text-primary)"
                        : "var(--text-tertiary)",
                  }}
                >
                  <Pencil size={10} />
                  编辑
                </button>
                <button
                  type="button"
                  onClick={() => {
                    if (notesDraft !== task.notes_md) {
                      void handleNotesBlur();
                    }
                    setNotesMode("preview");
                  }}
                  className="faro-transition inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[0.6875rem] font-medium"
                  style={{
                    backgroundColor:
                      notesMode === "preview" ? "var(--bg-elevated)" : "transparent",
                    color:
                      notesMode === "preview"
                        ? "var(--text-primary)"
                        : "var(--text-tertiary)",
                  }}
                >
                  <Eye size={10} />
                  预览
                </button>
              </div>
            }
          >
            <div
              className="space-y-2 p-3"
              style={{
                borderRadius: "var(--radius-card)",
                backgroundColor: "var(--bg-hover)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {notesMode === "edit" ? (
                <>
                  {!isDeleted && openMarkdownTodos.length > 0 && (
                    <div className="flex justify-end">
                      <button
                        type="button"
                        disabled={promotingTodos}
                        onClick={() => void handlePromoteMarkdownTodos()}
                        className="faro-transition inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95 disabled:opacity-50"
                        style={{
                          backgroundColor: "var(--accent-soft)",
                          color: "var(--accent)",
                        }}
                      >
                        <ArrowUpRight size={11} />
                        将 Markdown 待办转为子任务（{openMarkdownTodos.length}）
                      </button>
                    </div>
                  )}
                  <textarea
                    ref={notesTextareaRef}
                    disabled={isDeleted}
                    rows={5}
                    value={notesDraft}
                    onChange={(e) => setNotesDraft(e.target.value)}
                    onBlur={() => void handleNotesBlur()}
                    placeholder="支持标题、列表、- [ ] 待办、**加粗**、`代码`、引用和链接..."
                    className="min-h-[112px] w-full resize-none bg-transparent text-xs leading-relaxed outline-none disabled:opacity-50"
                    style={{ color: "var(--text-primary)" }}
                  />
                </>
              ) : (
                <div className="min-h-[112px]">
                  <MarkdownPreview
                    content={notesDraft}
                    onToggleChecklist={
                      isDeleted
                        ? undefined
                        : (idx) => void handleToggleChecklist(idx)
                    }
                  />
                </div>
              )}
            </div>
          </CollapsibleSection>
        </section>

        {/* Collapsible: Subtasks */}
        <section
          className="pt-3"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <CollapsibleSection
            sectionId="task-detail-subtasks"
            title={
              <span className="inline-flex items-center gap-1.5">
                <ListTree size={13} />
                子任务
              </span>
            }
            badge={`${doneSubtaskCount}/${directSubtasks.length}`}
            bodyClassName="pt-2"
          >
            <div
              className="space-y-1 p-2.5"
              style={{
                borderRadius: "var(--radius-card)",
                backgroundColor: "var(--bg-hover)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {directSubtasks.map((sub) => (
                <div
                  key={sub.id}
                  className="faro-transition flex items-center gap-2 rounded-lg px-1.5 py-1 text-xs hover:bg-black/5 dark:hover:bg-white/5"
                >
                  <AnimatedCheckbox
                    size="sm"
                    checked={sub.status === "done"}
                    disabled={isDeleted}
                    color={PRIORITY_COLOR[sub.priority]}
                    ariaLabel={`完成子任务 ${sub.title}`}
                    onToggle={() => {
                      if (!isDeleted) {
                        void completeTask(sub.id).catch((err) =>
                          setError(err instanceof Error ? err.message : String(err)),
                        );
                      }
                    }}
                  />
                  <button
                    type="button"
                    onClick={() => selectTask(sub.id)}
                    className={`min-w-0 flex-1 truncate text-left ${
                      sub.status === "done" ? "line-through opacity-55" : ""
                    }`}
                    style={{ color: "var(--text-primary)" }}
                  >
                    {sub.title}
                  </button>
                </div>
              ))}

              <form
                onSubmit={(e) => void handleAddSubtask(e)}
                className="flex items-center gap-2 px-1.5 pt-0.5"
              >
                <Plus
                  size={13}
                  className="shrink-0"
                  style={{ color: "var(--text-tertiary)" }}
                />
                <input
                  ref={subtaskInputRef}
                  type="text"
                  disabled={isDeleted}
                  value={subtaskTitle}
                  onChange={(e) => setSubtaskTitle(e.target.value)}
                  placeholder="+ 添加子任务..."
                  className="min-w-0 flex-1 bg-transparent py-1 text-xs outline-none disabled:opacity-40"
                  style={{ color: "var(--text-primary)" }}
                />
                {subtaskTitle.trim() && (
                  <button
                    type="submit"
                    disabled={isDeleted}
                    className="shrink-0 rounded-md px-2 py-0.5 text-[0.6875rem] font-medium text-white disabled:opacity-40"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    添加
                  </button>
                )}
              </form>
            </div>
          </CollapsibleSection>
        </section>

        {/* Collapsible: Reminders */}
        <section
          className="pt-3"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <CollapsibleSection
            sectionId="task-detail-reminders"
            title={
              <span className="inline-flex items-center gap-1.5">
                <Bell size={13} />
                提醒
              </span>
            }
            badge={task.reminders.length}
            bodyClassName="pt-2"
          >
            <div className="space-y-2">
              <div className="flex justify-end">
                <button
                  type="button"
                  disabled={isDeleted}
                  onClick={() => void handleAddReminder()}
                  className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[0.6875rem] font-medium"
                  style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent)" }}
                >
                  <Plus size={11} />
                  添加提醒
                </button>
              </div>
              {task.is_all_day && task.reminders.length > 0 && (
                <p
                  className="text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  全天任务按固定时刻提醒
                </p>
              )}
              {task.reminders.map((rem, idx) => {
                const useFixed = task.is_all_day || rem.fixed_time !== null;
                return (
                  <div
                    key={rem.id}
                    className="flex flex-wrap items-center gap-1.5 rounded-xl p-2"
                    style={{
                      backgroundColor: "var(--bg-hover)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    <select
                      disabled={isDeleted}
                      value={rem.mode}
                      onChange={(e) =>
                        void handleUpdateReminder(idx, {
                          mode: e.target.value as ReminderMode,
                        })
                      }
                      className="control-surface px-1.5 py-1 text-[0.6875rem]"
                    >
                      {REMINDER_MODES.map((m) => (
                        <option key={m.value} value={m.value}>
                          {m.label}
                        </option>
                      ))}
                    </select>

                    <select
                      disabled={isDeleted || task.is_all_day}
                      aria-label="提醒触发方式"
                      value={useFixed ? "fixed" : "offset"}
                      onChange={(e) =>
                        void handleUpdateReminder(
                          idx,
                          e.target.value === "fixed"
                            ? { fixed_time: "09:00", offset_minutes: 0 }
                            : { fixed_time: null, offset_minutes: -15 },
                        )
                      }
                      className="control-surface px-1.5 py-1 text-[0.6875rem] disabled:opacity-70"
                    >
                      {!task.is_all_day && <option value="offset">提前偏移</option>}
                      <option value="fixed">固定时刻</option>
                    </select>

                    {useFixed ? (
                      <input
                        type="time"
                        disabled={isDeleted}
                        value={rem.fixed_time ?? "09:00"}
                        onChange={(e) =>
                          void handleUpdateReminder(idx, {
                            fixed_time: e.target.value || "09:00",
                          })
                        }
                        className="control-surface px-1.5 py-1 text-[0.6875rem]"
                      />
                    ) : (
                      <select
                        disabled={isDeleted}
                        value={rem.offset_minutes ?? 0}
                        onChange={(e) =>
                          void handleUpdateReminder(idx, {
                            offset_minutes: parseInt(e.target.value, 10),
                          })
                        }
                        className="control-surface px-1.5 py-1 text-[0.6875rem]"
                      >
                        {OFFSET_PRESETS.map((p) => (
                          <option key={p.value} value={p.value}>
                            {p.label}
                          </option>
                        ))}
                      </select>
                    )}

                    <button
                      type="button"
                      aria-label="移除提醒"
                      onClick={() => void handleRemoveReminder(idx)}
                      className="ml-auto flex h-6 w-6 items-center justify-center rounded hover:bg-rose-500/10 hover:text-rose-500"
                      style={{ color: "var(--text-tertiary)" }}
                    >
                      <X size={12} />
                    </button>
                  </div>
                );
              })}
            </div>
          </CollapsibleSection>
        </section>

        {/* Collapsible: Advanced (resistance, micro_step_0, reminder_message, waiting_reason) */}
        <section
          className="pt-3"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <CollapsibleSection
            sectionId="task-detail-advanced"
            title={
              <span className="inline-flex items-center gap-1.5">
                {task.ice_broken ? (
                  <ShieldCheck size={13} style={{ color: "#10b981" }} />
                ) : (
                  <Shield size={13} style={{ color: "var(--accent)" }} />
                )}
                高级
              </span>
            }
            badge={advancedBadge}
            bodyClassName="pt-2.5"
          >
            <div data-testid="drawer-m5-section" className="space-y-3">
              {!isDeleted && (
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={scouting}
                    onClick={() => void handleDrawerScout()}
                    className="faro-transition inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[0.6875rem] font-semibold text-white disabled:opacity-45"
                    style={{
                      background: "linear-gradient(135deg, var(--accent), #8b5cf6)",
                    }}
                  >
                    <Sparkles size={10} />
                    {scouting ? "侦察中..." : "AI 侦察破盾"}
                  </button>
                  <button
                    type="button"
                    onClick={() => setTunnelOpen(true)}
                    className="faro-transition rounded-md border px-2 py-0.5 text-[0.6875rem] font-medium"
                    style={{
                      borderColor: "var(--border-subtle)",
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-primary)",
                    }}
                  >
                    单步隧道
                  </button>
                </div>
              )}

              <div className="grid grid-cols-3 gap-1.5">
                {RESISTANCE_CHOICES.map((opt) => {
                  const active = (task.resistance_level ?? "l1") === opt.value;
                  return (
                    <button
                      key={opt.value}
                      type="button"
                      disabled={isDeleted}
                      aria-pressed={active}
                      onClick={() => void patchTask({ resistance_level: opt.value })}
                      className="faro-transition rounded-lg border py-1 text-[11px] font-semibold disabled:opacity-45"
                      style={{
                        borderColor: active ? opt.color : "var(--border-subtle)",
                        backgroundColor: active ? opt.bg : "var(--bg-elevated)",
                        color: active ? opt.color : "var(--text-secondary)",
                      }}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>

              <div className="space-y-1">
                <label
                  className="block text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  第 0 步破盾微动作
                </label>
                <input
                  type="text"
                  disabled={isDeleted}
                  value={microStepDraft}
                  onChange={(e) => setMicroStepDraft(e.target.value)}
                  onBlur={() => void handlePrepBlur()}
                  placeholder="例如：打开空白文档写下 3 行标题（5 分钟）"
                  className="control-surface w-full px-2.5 py-1.5 text-xs"
                />
              </div>

              <div className="space-y-1">
                <label
                  htmlFor="task-detail-reminder-message"
                  className="block text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  专属提醒语
                </label>
                <input
                  id="task-detail-reminder-message"
                  data-testid="detail-reminder-message-input"
                  aria-label="专属提醒语"
                  type="text"
                  maxLength={500}
                  disabled={isDeleted}
                  value={reminderMessageDraft}
                  onChange={(e) => setReminderMessageDraft(e.target.value)}
                  onBlur={() => void handleReminderMessageBlur()}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                      e.preventDefault();
                      if (document.activeElement === e.currentTarget) {
                        e.currentTarget.blur();
                      } else {
                        void handleReminderMessageBlur();
                      }
                    }
                  }}
                  placeholder="留空则使用全局提醒模板..."
                  className="control-surface w-full px-2.5 py-1.5 text-xs"
                />
              </div>

              <div className="space-y-1">
                <label
                  htmlFor="task-detail-waiting-reason"
                  className="block text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  等待原因
                </label>
                <input
                  id="task-detail-waiting-reason"
                  aria-label="等待原因"
                  type="text"
                  disabled={isDeleted}
                  value={waitingReasonDraft}
                  onChange={(e) => setWaitingReasonDraft(e.target.value)}
                  onBlur={() => void handleWaitingReasonBlur()}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                      e.preventDefault();
                      e.currentTarget.blur();
                    }
                  }}
                  placeholder="例如：等待他人回复或前置任务完成..."
                  className="control-surface w-full px-2.5 py-1.5 text-xs"
                />
              </div>

              <div className="space-y-1">
                <label
                  className="block text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  预备草稿 Markdown（前 30% 削血提纲）
                </label>
                <textarea
                  rows={3}
                  disabled={isDeleted}
                  value={prepDraftMd}
                  onChange={(e) => setPrepDraftMd(e.target.value)}
                  onBlur={() => void handlePrepBlur()}
                  placeholder="由 AI 侦察或外部 Agent 预填的启动草稿..."
                  className="control-surface w-full resize-y px-2.5 py-1.5 font-mono text-[11px] leading-relaxed"
                />
              </div>

              {!isDeleted && (
                <div className="space-y-1">
                  <span
                    className="block text-[0.6875rem]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    4 选 1 零愧疚诊断
                  </span>
                  <div className="grid grid-cols-2 gap-1.5">
                    {DRAWER_DIAGNOSE_ACTIONS.map((item) => (
                      <button
                        key={item.action}
                        type="button"
                        disabled={diagnosing}
                        onClick={() => void handleDrawerDiagnose(item.action)}
                        className="faro-transition rounded-lg border px-2 py-1 text-[11px] font-medium hover:bg-black/5 disabled:opacity-45 dark:hover:bg-white/10"
                        style={{
                          borderColor: "var(--border-subtle)",
                          backgroundColor: "var(--bg-elevated)",
                          color: "var(--text-secondary)",
                        }}
                      >
                        {item.label}
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </CollapsibleSection>
        </section>
      </div>
          <SingleStepTunnelModal
            task={tunnelOpen ? task : null}
            onClose={() => setTunnelOpen(false)}
          />
        </motion.aside>
      )}
    </AnimatePresence>
  );
}
