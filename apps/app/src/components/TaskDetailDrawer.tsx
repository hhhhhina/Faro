import { useEffect, useMemo, useState, type FormEvent, type ReactNode } from "react";
import {
  Bell,
  Calendar,
  Check,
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
  Tag,
  Trash2,
  X,
} from "lucide-react";
import type {
  Priority,
  Quadrant,
  RecurrenceRule,
  ReminderMode,
  Task,
  TaskReminderInput,
  UpdateTaskInput,
} from "../lib/api";
import { useAppStore } from "../stores/appStore";
import {
  addDays,
  diffDays,
  formatDateStr,
  shiftMsByDaysAndMinutes,
} from "./calendar/layout";

const PRIORITY_OPTIONS: { value: Priority; label: string; color: string }[] = [
  { value: "none", label: "无", color: "var(--p-none)" },
  { value: "low", label: "低", color: "var(--p-low)" },
  { value: "medium", label: "中", color: "var(--p-medium)" },
  { value: "high", label: "高", color: "var(--p-high)" },
];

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

const WEEKDAYS = [
  { value: 1, label: "一" },
  { value: 2, label: "二" },
  { value: 3, label: "三" },
  { value: 4, label: "四" },
  { value: 5, label: "五" },
  { value: 6, label: "六" },
  { value: 7, label: "日" },
];

type RecurrenceType = RecurrenceRule["type"] | "none";

function parseRecurrenceRule(raw: string | null): RecurrenceRule | null {
  if (!raw) return null;
  try {
    return JSON.parse(raw) as RecurrenceRule;
  } catch {
    return null;
  }
}

function defaultRuleForType(type: RecurrenceType, anchorDate: string): RecurrenceRule | null {
  const parts = anchorDate.split("-").map((v) => parseInt(v, 10));
  const month = Number.isFinite(parts[1]) ? Math.min(12, Math.max(1, parts[1])) : 1;
  const day = Number.isFinite(parts[2]) ? Math.min(31, Math.max(1, parts[2])) : 1;
  switch (type) {
    case "none":
      return null;
    case "daily":
      return { type: "daily", interval: 1 };
    case "weekly":
      return { type: "weekly", interval: 1, weekdays: [1] };
    case "monthly":
      return { type: "monthly", interval: 1, mode: { day_of_month: day } };
    case "yearly":
      return { type: "yearly", interval: 1, month, day: Math.min(day, month === 2 ? 28 : 30) };
    case "lunar_yearly":
      return {
        type: "lunar_yearly",
        month,
        day: Math.min(day, 30),
        repeat_leap_month: false,
        clamp_short_month: true,
      };
    case "lunar_monthly":
      return { type: "lunar_monthly", day: Math.min(day, 30), clamp_short_month: true };
    case "cn_workday":
      return { type: "cn_workday" };
    case "cn_holiday":
      return { type: "cn_holiday" };
    case "after_completion":
      return { type: "after_completion", interval_days: 7 };
  }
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

function MarkdownPreview({ content }: { content: string }) {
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
          style={{ backgroundColor: "var(--bg-hover)" }}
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
    } else if (/^- \[( |x|X)\]\s+/.test(line)) {
      const checked = /^- \[(x|X)\]/.test(line);
      const label = line.replace(/^- \[( |x|X)\]\s+/, "");
      blocks.push(
        <div key={i} className="flex items-start gap-2 text-xs leading-relaxed">
          <input type="checkbox" checked={checked} readOnly className="mt-1" />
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
  const deleteTask = useAppStore((s) => s.deleteTask);
  const restoreTask = useAppStore((s) => s.restoreTask);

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

  useEffect(() => {
    if (!task) return;
    setTitleDraft(task.title);
    setNotesDraft(task.notes_md);
    setStartTimeDraft(formatEpochToHHMM(task.start_at));
    setEndTimeDraft(formatEpochToHHMM(task.end_at));
    setSaveState(null);
    setError(null);
  }, [task?.id, task?.updated_at]);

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

  useEffect(() => {
    if (!task) return;
    void refreshSelectedSubtasks(task.id, isDeleted);
  }, [task?.id, isDeleted, refreshSelectedSubtasks]);

  if (!task) return null;

  const recurrenceRule = parseRecurrenceRule(task.recurrence_rule_json);
  const recurrenceType: RecurrenceType = recurrenceRule?.type ?? "none";
  const directSubtasks = selectedTaskSubtasks;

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
    if (notesDraft !== task!.notes_md) {
      await patchTask({ notes_md: notesDraft });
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

  return (
    <aside
      data-testid="task-detail-drawer"
      className="glass-drawer relative z-20 flex h-full w-96 shrink-0 flex-col"
    >
      {/* Header */}
      <header
        className="flex items-center justify-between gap-2 px-4 py-3"
        style={{ borderBottom: "1px solid var(--border-subtle)" }}
      >
        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={isDeleted}
            aria-label={`完成任务 ${task.title}`}
            onClick={() => {
              if (!isDeleted) {
                const occKey = task.recurrence_rule_json
                  ? (todayDate || task.start_date || undefined)
                  : undefined;
                void completeTask(task.id, occKey).catch((err) =>
                  setError(err instanceof Error ? err.message : String(err)),
                );
              }
            }}
            className="dida-transition flex h-5 w-5 items-center justify-center rounded-full border-[1.75px] disabled:opacity-40"
            style={{
              borderColor: task.status === "done" ? "var(--accent)" : "var(--text-tertiary)",
              backgroundColor: task.status === "done" ? "var(--accent)" : "transparent",
              color: "#fff",
            }}
          >
            {task.status === "done" && <Check size={12} strokeWidth={3} />}
          </button>
          <span className="text-xs font-medium" style={{ color: "var(--text-secondary)" }}>
            任务详情
          </span>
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
            <button
              type="button"
              aria-label="移入回收站"
              onClick={() =>
                void deleteTask(task.id).catch((err) =>
                  setError(err instanceof Error ? err.message : String(err)),
                )
              }
              className="dida-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-rose-500/10 hover:text-rose-500"
              style={{ color: "var(--text-secondary)" }}
            >
              <Trash2 size={14} />
            </button>
          )}
          <button
            type="button"
            aria-label="关闭详情面板"
            onClick={() => selectTask(null)}
            className="dida-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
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
            <div className="flex items-center gap-1">
              {PRIORITY_OPTIONS.map((opt) => {
                const active = task.priority === opt.value;
                return (
                  <button
                    key={opt.value}
                    type="button"
                    disabled={isDeleted}
                    onClick={() => void patchTask({ priority: opt.value })}
                    className="dida-transition rounded-lg px-2.5 py-1 text-xs font-medium"
                    style={{
                      backgroundColor: active ? "var(--accent-soft)" : "var(--bg-hover)",
                      color: active ? "var(--accent)" : opt.color,
                      border: active
                        ? "1px solid var(--accent)"
                        : "1px solid transparent",
                    }}
                  >
                    {opt.label}
                  </button>
                );
              })}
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

        {/* Multi-Reminder Builder */}
        <section
          className="space-y-2.5 pt-4"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center justify-between">
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Bell size={13} />
              提醒（{task.reminders.length}）
            </h3>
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

          <div className="space-y-2">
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
        </section>

        {/* Full Recurrence Editor */}
        <section
          className="space-y-2.5 pt-4"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center justify-between gap-2">
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Repeat size={13} />
              重复规则
            </h3>
            <select
              disabled={isDeleted}
              value={recurrenceType}
              onChange={(e) => {
                const nextType = e.target.value as RecurrenceType;
                void handleRecurrenceChange(
                  defaultRuleForType(nextType, task.start_date ?? todayDate),
                );
              }}
              className="control-surface max-w-[190px] flex-1 px-2 py-1 text-xs"
            >
              <option value="none">不重复</option>
              <option value="daily">每天</option>
              <option value="weekly">每周</option>
              <option value="monthly">每月</option>
              <option value="yearly">每年</option>
              <option value="lunar_yearly">农历每年</option>
              <option value="lunar_monthly">农历每月</option>
              <option value="cn_workday">中国法定工作日</option>
              <option value="cn_holiday">中国法定节假日</option>
              <option value="after_completion">完成后间隔</option>
            </select>
          </div>

          {recurrenceRule?.type === "daily" && (
            <label className="flex items-center gap-2 text-xs" style={{ color: "var(--text-secondary)" }}>
              每隔
              <input
                type="number"
                min={1}
                max={3650}
                value={recurrenceRule.interval}
                onChange={(e) =>
                  void handleRecurrenceChange({
                    type: "daily",
                    interval: Math.min(3650, Math.max(1, parseInt(e.target.value, 10) || 1)),
                  })
                }
                className="control-surface w-16 px-2 py-1 text-xs"
              />
              天
            </label>
          )}

          {recurrenceRule?.type === "weekly" && (
            <div className="space-y-2">
              <label className="flex items-center gap-2 text-xs" style={{ color: "var(--text-secondary)" }}>
                每隔
                <input
                  type="number"
                  min={1}
                  max={3650}
                  value={recurrenceRule.interval}
                  onChange={(e) =>
                    void handleRecurrenceChange({
                      ...recurrenceRule,
                      interval: Math.min(3650, Math.max(1, parseInt(e.target.value, 10) || 1)),
                    })
                  }
                  className="control-surface w-16 px-2 py-1 text-xs"
                />
                周
              </label>
              <div className="flex items-center gap-1">
                {WEEKDAYS.map((wd) => {
                  const selected = recurrenceRule.weekdays.includes(wd.value);
                  return (
                    <button
                      key={wd.value}
                      type="button"
                      onClick={() => {
                        const nextDays = selected
                          ? recurrenceRule.weekdays.filter((d) => d !== wd.value)
                          : [...recurrenceRule.weekdays, wd.value].sort((a, b) => a - b);
                        if (nextDays.length === 0) return;
                        void handleRecurrenceChange({ ...recurrenceRule, weekdays: nextDays });
                      }}
                      className="flex h-7 w-7 items-center justify-center rounded-lg text-xs font-medium"
                      style={{
                        backgroundColor: selected ? "var(--accent)" : "var(--bg-hover)",
                        color: selected ? "#fff" : "var(--text-secondary)",
                      }}
                    >
                      {wd.label}
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {recurrenceRule?.type === "monthly" && (
            <div className="space-y-2 text-xs" style={{ color: "var(--text-secondary)" }}>
              <div className="flex items-center gap-2">
                <span>每隔</span>
                <input
                  type="number"
                  min={1}
                  max={3650}
                  value={recurrenceRule.interval}
                  onChange={(e) =>
                    void handleRecurrenceChange({
                      ...recurrenceRule,
                      interval: Math.min(3650, Math.max(1, parseInt(e.target.value, 10) || 1)),
                    })
                  }
                  className="control-surface w-14 px-2 py-1 text-xs"
                />
                <span>月</span>
                <select
                  value={"day_of_month" in recurrenceRule.mode ? "day" : "nth"}
                  onChange={(e) =>
                    void handleRecurrenceChange({
                      ...recurrenceRule,
                      mode:
                        e.target.value === "day"
                          ? { day_of_month: 1 }
                          : { nth_weekday: { nth: 1, weekday: 1 } },
                    })
                  }
                  className="control-surface flex-1 px-2 py-1 text-xs"
                >
                  <option value="day">按固定日期</option>
                  <option value="nth">按第几个星期几</option>
                </select>
              </div>
              {"day_of_month" in recurrenceRule.mode ? (
                <label className="flex items-center gap-2">
                  每月第
                  <input
                    type="number"
                    min={1}
                    max={31}
                    value={recurrenceRule.mode.day_of_month}
                    onChange={(e) =>
                      void handleRecurrenceChange({
                        ...recurrenceRule,
                        mode: {
                          day_of_month: Math.min(
                            31,
                            Math.max(1, parseInt(e.target.value, 10) || 1),
                          ),
                        },
                      })
                    }
                    className="control-surface w-16 px-2 py-1 text-xs"
                  />
                  日
                </label>
              ) : (
                <div className="flex items-center gap-2">
                  <select
                    value={recurrenceRule.mode.nth_weekday.nth}
                    onChange={(e) =>
                      void handleRecurrenceChange({
                        ...recurrenceRule,
                        mode: {
                          nth_weekday: {
                            nth: parseInt(e.target.value, 10),
                            weekday:
                              "nth_weekday" in recurrenceRule.mode
                                ? recurrenceRule.mode.nth_weekday.weekday
                                : 1,
                          },
                        },
                      })
                    }
                    className="control-surface px-2 py-1 text-xs"
                  >
                    <option value={1}>第 1 个</option>
                    <option value={2}>第 2 个</option>
                    <option value={3}>第 3 个</option>
                    <option value={4}>第 4 个</option>
                    <option value={5}>第 5 个</option>
                    <option value={-1}>最后 1 个</option>
                  </select>
                  <select
                    value={recurrenceRule.mode.nth_weekday.weekday}
                    onChange={(e) =>
                      void handleRecurrenceChange({
                        ...recurrenceRule,
                        mode: {
                          nth_weekday: {
                            nth:
                              "nth_weekday" in recurrenceRule.mode
                                ? recurrenceRule.mode.nth_weekday.nth
                                : 1,
                            weekday: parseInt(e.target.value, 10),
                          },
                        },
                      })
                    }
                    className="control-surface px-2 py-1 text-xs"
                  >
                    {WEEKDAYS.map((wd) => (
                      <option key={wd.value} value={wd.value}>
                        星期{wd.label}
                      </option>
                    ))}
                  </select>
                </div>
              )}
            </div>
          )}

          {recurrenceRule?.type === "yearly" && (
            <div className="flex flex-wrap items-center gap-2 text-xs" style={{ color: "var(--text-secondary)" }}>
              <span>每</span>
              <input
                type="number"
                min={1}
                max={3650}
                value={recurrenceRule.interval}
                onChange={(e) =>
                  void handleRecurrenceChange({
                    ...recurrenceRule,
                    interval: Math.min(3650, Math.max(1, parseInt(e.target.value, 10) || 1)),
                  })
                }
                className="control-surface w-14 px-2 py-1 text-xs"
              />
              <span>年</span>
              <input
                type="number"
                min={1}
                max={12}
                value={recurrenceRule.month}
                onChange={(e) =>
                  void handleRecurrenceChange({
                    ...recurrenceRule,
                    month: Math.min(12, Math.max(1, parseInt(e.target.value, 10) || 1)),
                  })
                }
                className="control-surface w-14 px-2 py-1 text-xs"
              />
              <span>月</span>
              <input
                type="number"
                min={1}
                max={31}
                value={recurrenceRule.day}
                onChange={(e) =>
                  void handleRecurrenceChange({
                    ...recurrenceRule,
                    day: Math.min(31, Math.max(1, parseInt(e.target.value, 10) || 1)),
                  })
                }
                className="control-surface w-14 px-2 py-1 text-xs"
              />
              <span>日</span>
            </div>
          )}

          {recurrenceRule?.type === "lunar_yearly" && (
            <div className="space-y-2 text-xs" style={{ color: "var(--text-secondary)" }}>
              <div className="flex items-center gap-2">
                <span>农历</span>
                <input
                  type="number"
                  min={1}
                  max={12}
                  value={recurrenceRule.month}
                  onChange={(e) =>
                    void handleRecurrenceChange({
                      ...recurrenceRule,
                      month: Math.min(12, Math.max(1, parseInt(e.target.value, 10) || 1)),
                    })
                  }
                  className="control-surface w-14 px-2 py-1 text-xs"
                />
                <span>月</span>
                <input
                  type="number"
                  min={1}
                  max={30}
                  value={recurrenceRule.day}
                  onChange={(e) =>
                    void handleRecurrenceChange({
                      ...recurrenceRule,
                      day: Math.min(30, Math.max(1, parseInt(e.target.value, 10) || 1)),
                    })
                  }
                  className="control-surface w-14 px-2 py-1 text-xs"
                />
                <span>日</span>
              </div>
              <div className="flex items-center gap-4">
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={recurrenceRule.repeat_leap_month}
                    onChange={(e) =>
                      void handleRecurrenceChange({
                        ...recurrenceRule,
                        repeat_leap_month: e.target.checked,
                      })
                    }
                  />
                  闰月重复
                </label>
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={recurrenceRule.clamp_short_month}
                    onChange={(e) =>
                      void handleRecurrenceChange({
                        ...recurrenceRule,
                        clamp_short_month: e.target.checked,
                      })
                    }
                  />
                  小月取廿九
                </label>
              </div>
            </div>
          )}

          {recurrenceRule?.type === "lunar_monthly" && (
            <div className="flex items-center gap-3 text-xs" style={{ color: "var(--text-secondary)" }}>
              <label className="flex items-center gap-1.5">
                农历每月
                <input
                  type="number"
                  min={1}
                  max={30}
                  value={recurrenceRule.day}
                  onChange={(e) =>
                    void handleRecurrenceChange({
                      ...recurrenceRule,
                      day: Math.min(30, Math.max(1, parseInt(e.target.value, 10) || 1)),
                    })
                  }
                  className="control-surface w-14 px-2 py-1 text-xs"
                />
                日
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={recurrenceRule.clamp_short_month}
                  onChange={(e) =>
                    void handleRecurrenceChange({
                      ...recurrenceRule,
                      clamp_short_month: e.target.checked,
                    })
                  }
                />
                小月取廿九
              </label>
            </div>
          )}

          {recurrenceRule?.type === "after_completion" && (
            <label className="flex items-center gap-2 text-xs" style={{ color: "var(--text-secondary)" }}>
              完成后间隔
              <input
                type="number"
                min={1}
                max={3650}
                value={recurrenceRule.interval_days}
                onChange={(e) =>
                  void handleRecurrenceChange({
                    type: "after_completion",
                    interval_days: Math.min(3650, Math.max(1, parseInt(e.target.value, 10) || 1)),
                  })
                }
                className="control-surface w-16 px-2 py-1 text-xs"
              />
              天
            </label>
          )}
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

        {/* Nested Subtasks */}
        <section
          className="space-y-2 pt-4"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <h3
            className="flex items-center gap-1.5 text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            <ListTree size={13} />
            子任务（{directSubtasks.length}）
          </h3>
          <div className="space-y-1.5">
            {directSubtasks.map((sub) => (
              <div
                key={sub.id}
                className="flex items-center gap-2 rounded-lg px-2 py-1.5 text-xs"
                style={{ backgroundColor: "var(--bg-hover)" }}
              >
                <button
                  type="button"
                  disabled={isDeleted}
                  aria-label={`完成子任务 ${sub.title}`}
                  onClick={() => {
                    if (!isDeleted) {
                      const occKey = sub.recurrence_rule_json
                        ? (todayDate || sub.start_date || undefined)
                        : undefined;
                      void completeTask(sub.id, occKey).catch((err) =>
                        setError(err instanceof Error ? err.message : String(err)),
                      );
                    }
                  }}
                  className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full border disabled:opacity-40"
                  style={{
                    borderColor: sub.status === "done" ? "var(--accent)" : "var(--text-tertiary)",
                    backgroundColor: sub.status === "done" ? "var(--accent)" : "transparent",
                    color: "#fff",
                  }}
                >
                  {sub.status === "done" && <Check size={9} strokeWidth={3} />}
                </button>
                <button
                  type="button"
                  onClick={() => selectTask(sub.id)}
                  className={`min-w-0 flex-1 truncate text-left ${
                    sub.status === "done" ? "line-through opacity-55" : ""
                  }`}
                >
                  {sub.title}
                </button>
              </div>
            ))}
          </div>
          <form onSubmit={(e) => void handleAddSubtask(e)} className="flex gap-1.5">
            <input
              type="text"
              disabled={isDeleted}
              value={subtaskTitle}
              onChange={(e) => setSubtaskTitle(e.target.value)}
              placeholder="+ 添加子任务..."
              className="control-surface flex-1 px-2.5 py-1 text-xs"
            />
            <button
              type="submit"
              disabled={isDeleted || !subtaskTitle.trim()}
              className="rounded-lg px-2.5 py-1 text-xs font-medium text-white disabled:opacity-40"
              style={{ backgroundColor: "var(--accent)" }}
            >
              添加
            </button>
          </form>
        </section>

        {/* Markdown Notes */}
        <section
          className="space-y-2 pt-4"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center justify-between">
            <h3
              className="text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              Markdown 备注
            </h3>
            <div className="flex items-center gap-1 rounded-lg p-0.5" style={{ backgroundColor: "var(--bg-hover)" }}>
              <button
                type="button"
                onClick={() => setNotesMode("edit")}
                className="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[0.6875rem] font-medium"
                style={{
                  backgroundColor: notesMode === "edit" ? "var(--bg-elevated)" : "transparent",
                  color: notesMode === "edit" ? "var(--text-primary)" : "var(--text-tertiary)",
                }}
              >
                <Pencil size={10} />
                编辑
              </button>
              <button
                type="button"
                onClick={() => setNotesMode("preview")}
                className="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[0.6875rem] font-medium"
                style={{
                  backgroundColor: notesMode === "preview" ? "var(--bg-elevated)" : "transparent",
                  color: notesMode === "preview" ? "var(--text-primary)" : "var(--text-tertiary)",
                }}
              >
                <Eye size={10} />
                预览
              </button>
            </div>
          </div>

          {notesMode === "edit" ? (
            <textarea
              disabled={isDeleted}
              rows={6}
              value={notesDraft}
              onChange={(e) => setNotesDraft(e.target.value)}
              onBlur={() => void handleNotesBlur()}
              placeholder="支持标题、列表、- [ ] 待办、**加粗**、`代码`、引用和链接..."
              className="control-surface w-full resize-y p-2.5 text-xs leading-relaxed"
            />
          ) : (
            <div
              className="min-h-[110px] rounded-xl p-3"
              style={{
                backgroundColor: "var(--bg-hover)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <MarkdownPreview content={notesDraft} />
            </div>
          )}
        </section>
      </div>
    </aside>
  );
}
