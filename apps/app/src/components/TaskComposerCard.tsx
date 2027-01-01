import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import {
  Bell,
  Calendar,
  ChevronDown,
  Clock,
  Flag,
  Flame,
  FolderOpen,
  Plus,
  Shield,
  Sparkles,
  Tag as TagIcon,
  X,
} from "lucide-react";
import {
  api,
  type CreateTaskInput,
  type List,
  type Priority,
  type RecurrenceRule,
  type ReminderMode,
  type ResistanceLevel,
  type TagWithCount,
  type Task,
  type TaskReminderInput,
} from "../lib/api";
import { useBackHandler } from "../hooks/useBackHandler";
import { resolveTodayScope, type ActiveView } from "../stores/appStore";
import { usePreferencesStore } from "../stores/preferencesStore";
import { SmoothCollapse, SpringPopover } from "./MotionPrimitives";
import { PRIORITY_COLOR, PRIORITY_LABEL, PRIORITY_OPTIONS } from "./PriorityPicker";
import { CustomRecurrencePicker, formatRecurrenceSummary } from "./CustomRecurrencePicker";
import {
  addDays,
  formatDateStr,
  formatTimeHHMM,
  parseDateStr,
} from "./calendar/layout";

const NLP_DEBOUNCE_MS = 150;
const AI_TOAST_DISMISS_MS = 6000;

type ManualField = "date" | "time" | "priority" | "tags" | "list";
type ComposerPopover = "date" | "priority" | "list" | "reminder" | "tag" | null;

interface DraftReminder extends TaskReminderInput {
  id: string;
}

const REMINDER_MODE_OPTIONS: ReadonlyArray<{
  value: ReminderMode;
  label: string;
}> = [
  { value: "soft", label: "轻提醒" },
  { value: "strong", label: "强提醒" },
  { value: "ongoing", label: "常驻" },
];

const REMINDER_MODE_SHORT: Record<ReminderMode, string> = {
  soft: "轻",
  strong: "强",
  ongoing: "常",
};

const REMINDER_OFFSET_PRESETS: ReadonlyArray<{
  offset: number;
  label: string;
}> = [
  { offset: 0, label: "准点" },
  { offset: -5, label: "提前 5 分钟" },
  { offset: -15, label: "提前 15 分钟" },
  { offset: -30, label: "提前 30 分钟" },
  { offset: -60, label: "提前 60 分钟" },
];

const RESISTANCE_CYCLE: ReadonlyArray<ResistanceLevel> = ["l1", "l2", "l3"];

const RESISTANCE_META: Record<
  ResistanceLevel,
  { label: string; color: string; bg: string }
> = {
  l1: {
    label: "L1 顺手",
    color: "var(--text-secondary)",
    bg: "var(--bg-hover)",
  },
  l2: {
    label: "L2 精英",
    color: "#d97706",
    bg: "rgba(245, 158, 11, 0.14)",
  },
  l3: {
    label: "L3 Boss",
    color: "#e11d48",
    bg: "rgba(244, 63, 94, 0.14)",
  },
};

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

/** Extracts inline `#tag` tokens from raw input when NLP has not resolved. */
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

function getNextMonday(todayDate: string): string {
  const jsDay = parseDateStr(todayDate).getDay();
  const delta = jsDay === 0 ? 1 : 8 - jsDay;
  return addDays(todayDate, delta);
}

function getDefaultDateForView(activeView: ActiveView, todayDate: string): string {
  const scope = resolveTodayScope(activeView);
  return activeView.key === "today" && (scope.kind === "today" || scope.kind === "next7")
    ? todayDate
    : "";
}

function resolveDefaultListId(
  preferredId: string | null | undefined,
  lists: List[],
): string {
  if (!preferredId) return "";
  return lists.some((item) => item.id === preferredId) ? preferredId : "";
}

function formatReminderPill(rem: DraftReminder): string {
  const modeTag = REMINDER_MODE_SHORT[rem.mode];
  if (rem.fixed_time) {
    return `${rem.fixed_time} · ${modeTag}`;
  }
  const offset = rem.offset_minutes ?? 0;
  if (offset === 0) return `准点 · ${modeTag}`;
  return `提前${Math.abs(offset)}分 · ${modeTag}`;
}

export interface TaskComposerCardProps {
  activeView: ActiveView;
  viewTitle: string;
  lists: List[];
  tags: TagWithCount[];
  todayDate: string;
  timezone: string;
  aiConnected?: boolean;
  onAskAiRefine?: (task: Task) => void;
  onCreateTask: (input: CreateTaskInput) => Promise<Task>;
}

export function TaskComposerCard({
  activeView,
  viewTitle: _viewTitle,
  lists,
  tags,
  todayDate,
  timezone,
  aiConnected = false,
  onAskAiRefine,
  onCreateTask,
}: TaskComposerCardProps) {
  const defaultTaskPriority = usePreferencesStore(
    (s) => s.preferences.default_task_priority,
  );
  const defaultTaskResistance = usePreferencesStore(
    (s) => s.preferences.default_task_resistance,
  );
  const defaultTaskReminderMode = usePreferencesStore(
    (s) => s.preferences.default_task_reminder_mode,
  );
  const defaultAllDayReminderTime = usePreferencesStore(
    (s) => s.preferences.default_all_day_reminder_time,
  );
  const defaultTaskListId = usePreferencesStore(
    (s) => s.preferences.default_task_list_id,
  );

  const defaultDate = getDefaultDateForView(activeView, todayDate);
  const defaultListId = resolveDefaultListId(defaultTaskListId, lists);

  const [rawTitle, setRawTitle] = useState("");
  const [startDate, setStartDate] = useState(defaultDate);
  const [endDate, setEndDate] = useState(defaultDate);
  const [isAllDay, setIsAllDay] = useState(true);
  const [startTime, setStartTime] = useState("");
  const [endTime, setEndTime] = useState("");
  const [priority, setPriority] = useState<Priority>(defaultTaskPriority);
  const [listId, setListId] = useState(defaultListId);
  const [resistance, setResistance] = useState<ResistanceLevel>(
    defaultTaskResistance,
  );
  const [reminderMode, setReminderMode] = useState<ReminderMode>(
    defaultTaskReminderMode,
  );
  const [customFixedTime, setCustomFixedTime] = useState(
    defaultAllDayReminderTime || "09:00",
  );
  const [reminders, setReminders] = useState<DraftReminder[]>([]);
  const [recurrenceRule, setRecurrenceRule] = useState<RecurrenceRule | null>(
    null,
  );
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [newTagDraft, setNewTagDraft] = useState("");
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [reminderMessage, setReminderMessage] = useState("");
  const [microStep0, setMicroStep0] = useState("");
  const [notesMd, setNotesMd] = useState("");
  const [subtaskDraft, setSubtaskDraft] = useState("");
  const [draftSubtasks, setDraftSubtasks] = useState<string[]>([]);
  const [openPopover, setOpenPopover] = useState<ComposerPopover>(null);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [dateChipActive, setDateChipActive] = useState(false);
  const [priorityNlpActive, setPriorityNlpActive] = useState(false);
  const [aiToastTask, setAiToastTask] = useState<Task | null>(null);

  const manualDirtyRef = useRef<Set<ManualField>>(new Set());
  const nlpSeqRef = useRef(0);
  const nlpCleanTitleRef = useRef<string | null>(null);
  const nlpSourceRawRef = useRef("");
  const nlpTagsRef = useRef<Set<string>>(new Set());
  const nlpAppliedRef = useRef({ date: false, time: false, priority: false });
  const submittingRef = useRef(false);
  const createdParentRef = useRef<Task | null>(null);
  const reminderIdSeqRef = useRef(0);
  const activeAnchorRef = useRef<HTMLElement | null>(null);

  const closePopover = useCallback(() => setOpenPopover(null), []);
  useBackHandler(openPopover !== null, closePopover, "composer-popover");

  function togglePopover(
    kind: Exclude<ComposerPopover, null>,
    e: MouseEvent<HTMLButtonElement>,
  ) {
    activeAnchorRef.current = e.currentTarget;
    setOpenPopover((prev) => (prev === kind ? null : kind));
  }

  useEffect(() => {
    if (!aiToastTask) return;
    const timer = window.setTimeout(() => setAiToastTask(null), AI_TOAST_DISMISS_MS);
    return () => window.clearTimeout(timer);
  }, [aiToastTask]);

  // Keep view-scoped default date synced when switching views if user hasn't manually changed date
  const scope = resolveTodayScope(activeView);
  const scopeKind = scope.kind;
  const scopeListId = scope.kind === "list" ? scope.listId : "";
  const scopeTag = scope.kind === "tag" ? scope.tag : "";
  useEffect(() => {
    if (manualDirtyRef.current.has("date") || nlpAppliedRef.current.date) {
      return;
    }
    const nextDefault =
      activeView.key === "today" && (scopeKind === "today" || scopeKind === "next7")
        ? todayDate
        : "";
    setStartDate(nextDefault);
    setEndDate(nextDefault);
  }, [activeView.key, scopeKind, todayDate]);

  // Sync preference defaults when input is empty and field is untouched
  useEffect(() => {
    if (rawTitle.trim()) return;
    if (!manualDirtyRef.current.has("priority") && !nlpAppliedRef.current.priority) {
      setPriority(defaultTaskPriority);
    }
    if (!manualDirtyRef.current.has("list")) {
      setListId(resolveDefaultListId(defaultTaskListId, lists));
    }
    if (reminders.length === 0) {
      setReminderMode(defaultTaskReminderMode);
      setCustomFixedTime(defaultAllDayReminderTime || "09:00");
    }
  }, [
    rawTitle,
    defaultTaskPriority,
    defaultTaskListId,
    defaultTaskReminderMode,
    defaultAllDayReminderTime,
    lists,
    reminders.length,
  ]);

  useEffect(() => {
    if (rawTitle.trim()) return;
    setResistance(defaultTaskResistance);
  }, [rawTitle, defaultTaskResistance]);

  // Debounced live NLP parsing with sequence guard and per-field manualDirty protection
  useEffect(() => {
    const trimmed = rawTitle.trim();
    if (!trimmed) {
      nlpSeqRef.current += 1;
      nlpCleanTitleRef.current = null;
      nlpSourceRawRef.current = "";

      const dirty = manualDirtyRef.current;
      if (nlpAppliedRef.current.date && !dirty.has("date")) {
        const nextDefault =
          activeView.key === "today" && (scopeKind === "today" || scopeKind === "next7")
            ? todayDate
            : "";
        setStartDate(nextDefault);
        setEndDate(nextDefault);
      }
      if (nlpAppliedRef.current.time && !dirty.has("time")) {
        setIsAllDay(true);
        setStartTime("");
        setEndTime("");
      }
      if (nlpAppliedRef.current.priority && !dirty.has("priority")) {
        setPriority(defaultTaskPriority);
      }
      nlpAppliedRef.current = { date: false, time: false, priority: false };
      if (!dirty.has("date") && !dirty.has("time")) {
        setDateChipActive(false);
      }
      if (!dirty.has("priority")) {
        setPriorityNlpActive(false);
      }
      if (nlpTagsRef.current.size > 0 && !dirty.has("tags")) {
        const prevNlp = nlpTagsRef.current;
        setSelectedTags((prev) => prev.filter((t) => !prevNlp.has(t)));
      }
      nlpTagsRef.current = new Set();
      return;
    }

    if (typeof api.quickCaptureParse !== "function") {
      return;
    }

    const seq = ++nlpSeqRef.current;
    const timer = window.setTimeout(() => {
      void api
        .quickCaptureParse(trimmed, timezone)
        .then((parsed) => {
          if (seq !== nlpSeqRef.current || !parsed) return;

          const dirty = manualDirtyRef.current;
          nlpCleanTitleRef.current = parsed.title?.trim() || null;
          nlpSourceRawRef.current = trimmed;

          if (!dirty.has("date")) {
            if (parsed.start_date) {
              setStartDate(parsed.start_date);
              setEndDate(parsed.end_date ?? parsed.start_date);
              nlpAppliedRef.current.date = true;
              setDateChipActive(true);
            } else if (!parsed.is_all_day && parsed.start_at !== null) {
              const inferred = formatDateStr(new Date(parsed.start_at));
              setStartDate(inferred);
              setEndDate(inferred);
              nlpAppliedRef.current.date = true;
              setDateChipActive(true);
            } else if (nlpAppliedRef.current.date) {
              const nextDefault =
                activeView.key === "today" && (scopeKind === "today" || scopeKind === "next7")
                  ? todayDate
                  : "";
              setStartDate(nextDefault);
              setEndDate(nextDefault);
              nlpAppliedRef.current.date = false;
              setDateChipActive(dirty.has("time"));
            }
          }

          if (!dirty.has("time")) {
            if (!parsed.is_all_day && parsed.start_at !== null) {
              setIsAllDay(false);
              setStartTime(formatTimeHHMM(parsed.start_at));
              setEndTime(
                parsed.end_at !== null && parsed.end_at > parsed.start_at
                  ? formatTimeHHMM(parsed.end_at)
                  : "",
              );
              nlpAppliedRef.current.time = true;
              setDateChipActive(true);
            } else if (nlpAppliedRef.current.time) {
              setIsAllDay(true);
              setStartTime("");
              setEndTime("");
              nlpAppliedRef.current.time = false;
              if (!nlpAppliedRef.current.date && !dirty.has("date")) {
                setDateChipActive(false);
              }
            }
          }

          if (!dirty.has("priority")) {
            if (parsed.priority && parsed.priority !== "none") {
              setPriority(parsed.priority);
              nlpAppliedRef.current.priority = true;
              setPriorityNlpActive(true);
            } else if (nlpAppliedRef.current.priority) {
              setPriority(defaultTaskPriority);
              nlpAppliedRef.current.priority = false;
              setPriorityNlpActive(false);
            }
          }

          if (!dirty.has("tags")) {
            const prevNlp = nlpTagsRef.current;
            const nextNlp = Array.isArray(parsed.tags) ? parsed.tags : [];
            setSelectedTags((prev) => {
              const kept = prev.filter((t) => !prevNlp.has(t));
              return Array.from(new Set([...kept, ...nextNlp]));
            });
            nlpTagsRef.current = new Set(nextNlp);
          }
        })
        .catch(() => {
          // NLP failures remain non-blocking so users can always create manually.
        });
    }, NLP_DEBOUNCE_MS);

    return () => window.clearTimeout(timer);
  }, [rawTitle, timezone, activeView.key, scopeKind, todayDate, defaultTaskPriority]);

  function setManualDate(nextDate: string) {
    manualDirtyRef.current.add("date");
    setStartDate(nextDate);
    setEndDate(nextDate);
    setDateChipActive(Boolean(nextDate));
  }

  function clearManualDate() {
    manualDirtyRef.current.add("date");
    manualDirtyRef.current.add("time");
    setStartDate("");
    setEndDate("");
    setIsAllDay(true);
    setStartTime("");
    setEndTime("");
    setDateChipActive(false);
  }

  function addReminderEntry(entry: Omit<DraftReminder, "id">) {
    setReminders((prev) => {
      const exists = prev.some(
        (item) =>
          item.offset_minutes === entry.offset_minutes &&
          item.fixed_time === entry.fixed_time &&
          item.mode === entry.mode,
      );
      if (exists) return prev;
      reminderIdSeqRef.current += 1;
      return [...prev, { ...entry, id: `rem-${reminderIdSeqRef.current}` }];
    });
  }

  function removeReminderEntry(id: string) {
    setReminders((prev) => prev.filter((item) => item.id !== id));
  }

  function cycleResistance() {
    setResistance((prev) => {
      const idx = RESISTANCE_CYCLE.indexOf(prev);
      return RESISTANCE_CYCLE[(idx + 1) % RESISTANCE_CYCLE.length];
    });
  }

  function toggleTag(tagName: string) {
    manualDirtyRef.current.add("tags");
    setSelectedTags((prev) =>
      prev.includes(tagName)
        ? prev.filter((t) => t !== tagName)
        : [...prev, tagName],
    );
  }

  function handleAddTagDraft() {
    const cleaned = newTagDraft.trim().replace(/^#+/, "");
    if (!cleaned) return;
    manualDirtyRef.current.add("tags");
    setSelectedTags((prev) => (prev.includes(cleaned) ? prev : [...prev, cleaned]));
    setNewTagDraft("");
  }

  function handleAddSubtaskDraft() {
    const trimmed = subtaskDraft.trim();
    if (!trimmed) return;
    setDraftSubtasks((prev) => [...prev, trimmed]);
    setSubtaskDraft("");
  }

  function handleRemoveSubtaskDraft(idx: number) {
    setDraftSubtasks((prev) => prev.filter((_, i) => i !== idx));
  }

  function resetComposer() {
    nlpSeqRef.current += 1;
    manualDirtyRef.current.clear();
    nlpCleanTitleRef.current = null;
    nlpSourceRawRef.current = "";
    nlpTagsRef.current = new Set();
    nlpAppliedRef.current = { date: false, time: false, priority: false };
    createdParentRef.current = null;

    const nextDefaultDate = getDefaultDateForView(activeView, todayDate);
    setRawTitle("");
    setStartDate(nextDefaultDate);
    setEndDate(nextDefaultDate);
    setIsAllDay(true);
    setStartTime("");
    setEndTime("");
    setPriority(defaultTaskPriority);
    setListId(resolveDefaultListId(defaultTaskListId, lists));
    setResistance(defaultTaskResistance);
    setReminderMode(defaultTaskReminderMode);
    setCustomFixedTime(defaultAllDayReminderTime || "09:00");
    setReminders([]);
    setRecurrenceRule(null);
    setSelectedTags([]);
    setNewTagDraft("");
    setReminderMessage("");
    setMicroStep0("");
    setNotesMd("");
    setSubtaskDraft("");
    setDraftSubtasks([]);
    setDetailsOpen(false);
    setOpenPopover(null);
    setSubmitError(null);
    setDateChipActive(false);
    setPriorityNlpActive(false);
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const raw = rawTitle.trim();
    if (!raw || submittingRef.current) return;

    submittingRef.current = true;
    setSubmitting(true);
    setSubmitError(null);

    const inlineParsed = extractInlineTags(raw);
    const hasFreshNlp =
      nlpSourceRawRef.current === raw && Boolean(nlpCleanTitleRef.current);
    const finalTitle = hasFreshNlp
      ? nlpCleanTitleRef.current!
      : inlineParsed.cleanTitle;

    const mergedTags = Array.from(
      new Set([
        ...(scopeTag ? [scopeTag] : []),
        ...selectedTags,
        ...(!manualDirtyRef.current.has("tags") && !hasFreshNlp
          ? inlineParsed.tags
          : []),
      ]),
    );

    const resolvedListId = scopeListId || listId.trim() || null;

    const hasDate = startDate.trim().length > 0;
    const effectiveEndDate = hasDate ? endDate.trim() || startDate.trim() : null;
    const startAt =
      hasDate && !isAllDay && startTime
        ? combineDateAndHHMM(startDate, startTime)
        : null;
    const endAt =
      hasDate && !isAllDay && endTime
        ? combineDateAndHHMM(effectiveEndDate ?? startDate, endTime)
        : null;

    const reminderInputs: TaskReminderInput[] = reminders.map(
      ({ offset_minutes, fixed_time, mode }) => ({
        offset_minutes,
        fixed_time,
        mode,
      }),
    );

    const trimmedReminderMsg = reminderMessage.trim();
    const trimmedMicroStep = microStep0.trim();

    const payload: CreateTaskInput = {
      title: finalTitle,
      list_id: resolvedListId,
      priority,
      resistance_level: resistance,
      is_all_day: hasDate ? isAllDay : true,
      start_date: hasDate ? startDate : null,
      end_date: effectiveEndDate,
      start_at: startAt,
      end_at: endAt,
      timezone,
      recurrence_rule_json: recurrenceRule
        ? JSON.stringify(recurrenceRule)
        : null,
      tags: mergedTags.length > 0 ? mergedTags : undefined,
      reminders: reminderInputs.length > 0 ? reminderInputs : undefined,
      reminder_message: trimmedReminderMsg || undefined,
      micro_step_0: trimmedMicroStep || undefined,
      notes_md: notesMd.trim() ? notesMd : undefined,
    };

    try {
      let parent = createdParentRef.current;
      if (!parent) {
        parent = await onCreateTask(payload);
        if (draftSubtasks.length > 0) {
          createdParentRef.current = parent;
        }
      }

      let remaining = [...draftSubtasks];
      while (remaining.length > 0) {
        const subTitle = remaining[0];
        try {
          await onCreateTask({
            title: subTitle,
            parent_task_id: parent.id,
            list_id: parent.list_id,
            is_all_day: true,
          });
          remaining = remaining.slice(1);
          setDraftSubtasks(remaining);
        } catch (subErr) {
          setDraftSubtasks(remaining);
          throw subErr;
        }
      }

      const createdTask = parent;
      createdParentRef.current = null;
      resetComposer();
      if (aiConnected && onAskAiRefine) {
        setAiToastTask(createdTask);
      }
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      submittingRef.current = false;
      setSubmitting(false);
    }
  }

  function handleTitleKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Enter" && e.nativeEvent.isComposing) {
      e.preventDefault();
    }
  }

  const dateChipLabel = useMemo(() => {
    if (!startDate) return "日期";
    const base =
      startDate === todayDate
        ? "今天"
        : startDate === addDays(todayDate, 1)
          ? "明天"
          : startDate.slice(5);
    if (!isAllDay && startTime) {
      return endTime ? `${base} ${startTime}-${endTime}` : `${base} ${startTime}`;
    }
    return base;
  }, [startDate, todayDate, isAllDay, startTime, endTime]);

  const showDateChip =
    Boolean(startDate) &&
    (dateChipActive ||
      startDate !== defaultDate ||
      (!isAllDay && Boolean(startTime)));
  const showPriorityChip =
    priority !== defaultTaskPriority ||
    (priority !== "none" && priorityNlpActive);
  const showListChip = !scopeListId && listId !== defaultListId && listId !== "";
  const selectedListName = useMemo(
    () => lists.find((l) => l.id === listId)?.name ?? "清单",
    [lists, listId],
  );
  const showReminderChip = reminders.length > 0;
  const showRecurrenceChip = recurrenceRule !== null;
  const showResistanceChip = resistance !== defaultTaskResistance;
  const hasAnyInlineChip =
    showDateChip ||
    showPriorityChip ||
    showListChip ||
    showReminderChip ||
    showRecurrenceChip ||
    showResistanceChip ||
    selectedTags.length > 0;

  const resistanceMeta = RESISTANCE_META[resistance];

  return (
    <form
      onSubmit={(e) => void handleSubmit(e)}
      data-testid="task-composer-card"
      className="relative z-20 mb-3"
    >
      <div
        className="glass-card liquid-glass relative flex flex-col gap-2 px-3 py-2"
        style={{ borderRadius: "var(--radius-card)" }}
      >
        {/* Row 1 — Single slim NLP input + submit + quiet ＋ 细节 toggle */}
        <div className="flex items-center gap-2">
          <Plus size={15} className="shrink-0" style={{ color: "var(--text-tertiary)" }} />
          {scopeTag && (
            <span
              className="shrink-0 rounded-full px-2 py-0.5 text-xs font-medium"
              style={{
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent)",
              }}
            >
              #{scopeTag}
            </span>
          )}
          <input
            data-testid="quick-add-input"
            type="text"
            disabled={submitting}
            value={rawTitle}
            onChange={(e) => {
              if (createdParentRef.current && e.target.value !== rawTitle) {
                createdParentRef.current = null;
              }
              setRawTitle(e.target.value);
            }}
            onKeyDown={handleTitleKeyDown}
            placeholder="添加任务，支持自然语言与 #标签，按 Enter 保存…"
            className="min-w-[140px] flex-1 bg-transparent text-sm outline-none"
            style={{ color: "var(--text-primary)" }}
          />
          <button
            type="button"
            data-testid="composer-more-toggle"
            aria-expanded={detailsOpen}
            onClick={() => setDetailsOpen((prev) => !prev)}
            className="faro-transition inline-flex shrink-0 items-center gap-0.5 rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:bg-black/5 dark:hover:bg-white/10"
            style={{
              backgroundColor: detailsOpen ? "var(--accent-soft)" : "transparent",
              color: detailsOpen ? "var(--accent)" : "var(--text-secondary)",
            }}
          >
            <span>＋ 细节</span>
            <ChevronDown
              size={11}
              className="transition-transform duration-150"
              style={{ transform: detailsOpen ? "rotate(180deg)" : "rotate(0deg)" }}
            />
          </button>
          <button
            type="submit"
            disabled={submitting || !rawTitle.trim()}
            className="faro-transition cloudy-press shrink-0 rounded-lg px-3 py-1.5 text-xs font-medium text-white disabled:opacity-40"
            style={{ backgroundColor: "var(--accent)" }}
          >
            添加
          </button>
        </div>

        {/* Dynamic inline clickable chips — ONLY shown for parsed / non-default / customized fields */}
        {hasAnyInlineChip && (
          <div
            data-testid="composer-inline-chips"
            className="flex flex-wrap items-center gap-1.5 pt-1"
            style={{ borderTop: "1px solid var(--border-subtle)" }}
          >
            {showDateChip && (
              <button
                type="button"
                aria-expanded={openPopover === "date"}
                aria-haspopup="dialog"
                onClick={(e) => togglePopover("date", e)}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <Calendar size={10} />
                <span className="tabular-nums">{dateChipLabel}</span>
              </button>
            )}

            {showPriorityChip && (
              <button
                type="button"
                aria-expanded={openPopover === "priority"}
                aria-haspopup="dialog"
                onClick={(e) => togglePopover("priority", e)}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  color: PRIORITY_COLOR[priority],
                }}
              >
                <Flag
                  size={10}
                  fill={priority === "none" ? "none" : "currentColor"}
                />
                <span>
                  {priority === "none"
                    ? "无优先级"
                    : `${PRIORITY_LABEL[priority]}优先级`}
                </span>
              </button>
            )}

            {showListChip && (
              <button
                type="button"
                aria-expanded={openPopover === "list"}
                aria-haspopup="dialog"
                onClick={(e) => togglePopover("list", e)}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  color: "var(--text-primary)",
                }}
              >
                <FolderOpen size={10} />
                <span>{selectedListName}</span>
              </button>
            )}

            {showReminderChip && (
              <button
                type="button"
                aria-expanded={openPopover === "reminder"}
                aria-haspopup="dialog"
                onClick={(e) => togglePopover("reminder", e)}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <Bell size={10} />
                <span className="tabular-nums">提醒 {reminders.length}</span>
              </button>
            )}

            {showRecurrenceChip && (
              <button
                type="button"
                onClick={() => setDetailsOpen(true)}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <span>{formatRecurrenceSummary(recurrenceRule)}</span>
              </button>
            )}

            {showResistanceChip && (
              <button
                type="button"
                onClick={cycleResistance}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-semibold hover:brightness-95"
                style={{
                  backgroundColor: resistanceMeta.bg,
                  color: resistanceMeta.color,
                }}
              >
                {resistance === "l2" ? <Flame size={10} /> : <Shield size={10} />}
                <span>{resistanceMeta.label}</span>
              </button>
            )}

            {selectedTags.map((tag) => (
              <span
                key={tag}
                className="inline-flex items-center gap-0.5 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <button
                  type="button"
                  onClick={(e) => togglePopover("tag", e)}
                  className="hover:opacity-80"
                >
                  #{tag}
                </button>
                <button
                  type="button"
                  aria-label={`移除标签 ${tag}`}
                  onClick={() => toggleTag(tag)}
                  className="hover:opacity-70"
                >
                  <X size={9} />
                </button>
              </span>
            ))}
          </div>
        )}

        {/* Collapsible full-detail panel (starts collapsed) */}
        <SmoothCollapse open={detailsOpen}>
          <div
            data-testid="composer-details-panel"
            className="space-y-2.5 pt-2.5"
            style={{ borderTop: "1px solid var(--border-subtle)" }}
          >
            {/* Compact quick-field triggers inside ＋ 细节 */}
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                data-testid="composer-date-trigger"
                aria-expanded={openPopover === "date"}
                aria-haspopup="dialog"
                onClick={(e) => togglePopover("date", e)}
                className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor: startDate ? "var(--accent-soft)" : "var(--bg-hover)",
                  color: startDate ? "var(--accent)" : "var(--text-secondary)",
                }}
              >
                <Calendar size={11} />
                <span className="tabular-nums">{dateChipLabel}</span>
              </button>

              <button
                type="button"
                data-testid="composer-reminder-trigger"
                aria-expanded={openPopover === "reminder"}
                aria-haspopup="dialog"
                onClick={(e) => togglePopover("reminder", e)}
                className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor:
                    reminders.length > 0 ? "var(--accent-soft)" : "var(--bg-hover)",
                  color:
                    reminders.length > 0 ? "var(--accent)" : "var(--text-secondary)",
                }}
              >
                <Bell size={11} />
                <span className="tabular-nums">
                  {reminders.length > 0 ? `提醒 ${reminders.length}` : "提醒"}
                </span>
              </button>

              <CustomRecurrencePicker
                rule={recurrenceRule}
                anchorDate={startDate || todayDate}
                triggerTestId="composer-recurrence-trigger"
                onChange={setRecurrenceRule}
              />

              {!scopeListId && lists.length > 0 && (
                <select
                  aria-label="选择任务所属清单"
                  value={listId}
                  onChange={(e) => {
                    manualDirtyRef.current.add("list");
                    setListId(e.target.value);
                  }}
                  className="control-surface max-w-[120px] truncate px-2 py-1 text-[0.6875rem]"
                >
                  <option value="">无清单</option>
                  {lists.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
                </select>
              )}

              <button
                type="button"
                aria-label={`新建任务优先级：${PRIORITY_LABEL[priority]}`}
                aria-expanded={openPopover === "priority"}
                aria-haspopup="dialog"
                onClick={(e) => togglePopover("priority", e)}
                className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  color: PRIORITY_COLOR[priority],
                }}
              >
                <Flag
                  size={11}
                  fill={priority === "none" ? "none" : "currentColor"}
                />
                <span>{PRIORITY_LABEL[priority]}</span>
              </button>

              <button
                type="button"
                data-testid="composer-resistance-btn"
                aria-label={`抗拒度：${resistanceMeta.label}`}
                onClick={cycleResistance}
                className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[0.6875rem] font-semibold hover:brightness-95"
                style={{
                  backgroundColor: resistanceMeta.bg,
                  color: resistanceMeta.color,
                }}
              >
                {resistance === "l2" ? <Flame size={11} /> : <Shield size={11} />}
                <span>{resistanceMeta.label}</span>
              </button>

              <button
                type="button"
                data-testid="composer-tag-trigger"
                aria-expanded={openPopover === "tag"}
                aria-haspopup="dialog"
                onClick={(e) => togglePopover("tag", e)}
                className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor:
                    selectedTags.length > 0 ? "var(--accent-soft)" : "var(--bg-hover)",
                  color:
                    selectedTags.length > 0 ? "var(--accent)" : "var(--text-secondary)",
                }}
              >
                <TagIcon size={11} />
                <span>
                  {selectedTags.length > 0 ? `标签 ${selectedTags.length}` : "标签"}
                </span>
              </button>
            </div>

            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <label className="space-y-1">
                <span
                  className="block text-[0.6875rem] font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  专属提醒语
                </span>
                <input
                  type="text"
                  aria-label="专属提醒语"
                  maxLength={500}
                  value={reminderMessage}
                  onChange={(e) => setReminderMessage(e.target.value)}
                  placeholder="留空则使用全局提醒模板..."
                  className="control-surface w-full px-2.5 py-1.5 text-xs"
                />
              </label>

              <label className="space-y-1">
                <span
                  className="block text-[0.6875rem] font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  第 0 步破冰动作
                </span>
                <input
                  type="text"
                  aria-label="第 0 步破冰动作"
                  value={microStep0}
                  onChange={(e) => setMicroStep0(e.target.value)}
                  placeholder="例如：先打开文档写下标题..."
                  className="control-surface w-full px-2.5 py-1.5 text-xs"
                />
              </label>
            </div>

            <label className="block space-y-1">
              <span
                className="block text-[0.6875rem] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                备注
              </span>
              <textarea
                aria-label="任务备注"
                rows={2}
                value={notesMd}
                onChange={(e) => setNotesMd(e.target.value)}
                placeholder="支持 Markdown 备注..."
                className="control-surface w-full resize-y px-2.5 py-1.5 text-xs leading-relaxed"
              />
            </label>

            <div className="space-y-1.5">
              <span
                className="block text-[0.6875rem] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                初始子任务
              </span>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  aria-label="添加初始子任务"
                  value={subtaskDraft}
                  onChange={(e) => setSubtaskDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                      e.preventDefault();
                      e.stopPropagation();
                      handleAddSubtaskDraft();
                    }
                  }}
                  placeholder="输入子任务，按 Enter 加入清单..."
                  className="control-surface min-w-0 flex-1 px-2.5 py-1.5 text-xs"
                />
                <button
                  type="button"
                  disabled={!subtaskDraft.trim()}
                  onClick={handleAddSubtaskDraft}
                  className="faro-transition shrink-0 rounded-lg px-2.5 py-1.5 text-xs font-medium hover:brightness-95 disabled:opacity-40"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  添加子项
                </button>
              </div>

              {draftSubtasks.length > 0 && (
                <ul
                  data-testid="composer-subtask-draft-list"
                  className="space-y-1 pt-0.5"
                >
                  {draftSubtasks.map((sub, idx) => (
                    <li
                      key={`${sub}-${idx}`}
                      className="flex items-center justify-between gap-2 rounded-lg px-2.5 py-1 text-xs"
                      style={{ backgroundColor: "var(--bg-hover)" }}
                    >
                      <span
                        className="min-w-0 flex-1 truncate"
                        style={{ color: "var(--text-primary)" }}
                      >
                        {sub}
                      </span>
                      <button
                        type="button"
                        aria-label={`移除子任务 ${sub}`}
                        onClick={() => handleRemoveSubtaskDraft(idx)}
                        className="faro-transition flex h-5 w-5 shrink-0 items-center justify-center rounded hover:bg-rose-500/10 hover:text-rose-500"
                        style={{ color: "var(--text-tertiary)" }}
                      >
                        <X size={11} />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </SmoothCollapse>
      </div>

      {/* Focused single-field popovers (registered with useBackHandler) */}
      <SpringPopover
        open={openPopover === "date"}
        onClose={closePopover}
        anchorRef={activeAnchorRef}
        align="start"
        side="bottom"
        role="dialog"
        ariaLabel="日期与时间"
        className="w-[260px] p-3"
      >
        <div className="space-y-2.5 text-xs">
          <div className="flex flex-wrap gap-1">
            {[
              { label: "今天", value: todayDate },
              { label: "明天", value: addDays(todayDate, 1) },
              { label: "下周一", value: getNextMonday(todayDate) },
            ].map((preset) => (
              <button
                key={preset.label}
                type="button"
                onClick={() => setManualDate(preset.value)}
                className="faro-transition rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor:
                    startDate === preset.value
                      ? "var(--accent)"
                      : "var(--bg-hover)",
                  color:
                    startDate === preset.value
                      ? "#fff"
                      : "var(--text-secondary)",
                }}
              >
                {preset.label}
              </button>
            ))}
            <button
              type="button"
              onClick={clearManualDate}
              className="faro-transition rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:bg-rose-500/10 hover:text-rose-500"
              style={{ color: "var(--text-tertiary)" }}
            >
              清除日期
            </button>
          </div>

          <label className="block space-y-1">
            <span
              className="text-[0.6875rem]"
              style={{ color: "var(--text-tertiary)" }}
            >
              选日期
            </span>
            <input
              type="date"
              aria-label="任务日期"
              value={startDate}
              onChange={(e) => {
                if (e.target.value) {
                  setManualDate(e.target.value);
                } else {
                  clearManualDate();
                }
              }}
              className="control-surface w-full px-2 py-1 text-xs"
            />
          </label>

          <label className="flex cursor-pointer items-center gap-2 text-xs">
            <input
              type="checkbox"
              checked={isAllDay}
              onChange={(e) => {
                manualDirtyRef.current.add("time");
                const nextAllDay = e.target.checked;
                setIsAllDay(nextAllDay);
                if (nextAllDay) {
                  setStartTime("");
                  setEndTime("");
                } else {
                  if (!startDate) {
                    setManualDate(todayDate);
                  } else {
                    setDateChipActive(true);
                  }
                }
              }}
            />
            <span>全天</span>
          </label>

          {!isAllDay && (
            <div className="grid grid-cols-2 gap-2">
              <label className="space-y-1">
                <span
                  className="flex items-center gap-1 text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  <Clock size={10} />
                  开始
                </span>
                <input
                  type="time"
                  aria-label="开始时间"
                  value={startTime}
                  onChange={(e) => {
                    manualDirtyRef.current.add("time");
                    setStartTime(e.target.value);
                    if (e.target.value) {
                      if (!startDate) setManualDate(todayDate);
                      else setDateChipActive(true);
                    }
                  }}
                  className="control-surface w-full px-2 py-1 text-xs"
                />
              </label>
              <label className="space-y-1">
                <span
                  className="flex items-center gap-1 text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  <Clock size={10} />
                  结束
                </span>
                <input
                  type="time"
                  aria-label="结束时间"
                  value={endTime}
                  onChange={(e) => {
                    manualDirtyRef.current.add("time");
                    setEndTime(e.target.value);
                    if (e.target.value) {
                      if (!startDate) setManualDate(todayDate);
                      else setDateChipActive(true);
                    }
                  }}
                  className="control-surface w-full px-2 py-1 text-xs"
                />
              </label>
            </div>
          )}
        </div>
      </SpringPopover>

      <SpringPopover
        open={openPopover === "priority"}
        onClose={closePopover}
        anchorRef={activeAnchorRef}
        align="start"
        side="bottom"
        role="group"
        ariaLabel="选择优先级"
        className="p-1"
      >
        <div className="flex items-center gap-0.5 whitespace-nowrap">
          {PRIORITY_OPTIONS.map((opt) => {
            const selected = opt.value === priority;
            return (
              <button
                key={opt.value}
                type="button"
                aria-pressed={selected}
                onClick={() => {
                  manualDirtyRef.current.add("priority");
                  setPriority(opt.value);
                  setPriorityNlpActive(false);
                  closePopover();
                }}
                className="faro-transition inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium hover:bg-black/5 dark:hover:bg-white/10"
                style={{
                  color: opt.color,
                  backgroundColor: selected ? opt.softBg : "transparent",
                }}
              >
                <Flag
                  size={11}
                  fill={opt.value === "none" ? "none" : "currentColor"}
                />
                <span>{opt.label}</span>
              </button>
            );
          })}
        </div>
      </SpringPopover>

      <SpringPopover
        open={openPopover === "list"}
        onClose={closePopover}
        anchorRef={activeAnchorRef}
        align="start"
        side="bottom"
        role="dialog"
        ariaLabel="选择清单"
        className="w-[180px] p-1.5"
      >
        <div className="space-y-0.5 text-xs">
          <button
            type="button"
            onClick={() => {
              manualDirtyRef.current.add("list");
              setListId("");
              closePopover();
            }}
            className="faro-transition flex w-full items-center rounded-lg px-2 py-1 text-left hover:bg-black/5 dark:hover:bg-white/10"
            style={{
              backgroundColor: listId === "" ? "var(--accent-soft)" : "transparent",
              color: listId === "" ? "var(--accent)" : "var(--text-secondary)",
            }}
          >
            无清单
          </button>
          {lists.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => {
                manualDirtyRef.current.add("list");
                setListId(item.id);
                closePopover();
              }}
              className="faro-transition flex w-full items-center gap-1.5 rounded-lg px-2 py-1 text-left hover:bg-black/5 dark:hover:bg-white/10"
              style={{
                backgroundColor:
                  listId === item.id ? "var(--accent-soft)" : "transparent",
                color:
                  listId === item.id ? "var(--accent)" : "var(--text-primary)",
              }}
            >
              <span
                className="h-2 w-2 rounded-full"
                style={{ backgroundColor: item.color ?? "var(--accent)" }}
              />
              <span className="truncate">{item.name}</span>
            </button>
          ))}
        </div>
      </SpringPopover>

      <SpringPopover
        open={openPopover === "reminder"}
        onClose={closePopover}
        anchorRef={activeAnchorRef}
        align="start"
        side="bottom"
        role="dialog"
        ariaLabel="提醒设置"
        className="w-[280px] p-3"
      >
        <div className="space-y-2.5 text-xs">
          <div
            className="flex items-center gap-1"
            role="group"
            aria-label="提醒强度"
          >
            {REMINDER_MODE_OPTIONS.map((opt) => {
              const active = reminderMode === opt.value;
              return (
                <button
                  key={opt.value}
                  type="button"
                  aria-pressed={active}
                  onClick={() => setReminderMode(opt.value)}
                  className="faro-transition flex-1 rounded-lg py-1 text-[0.6875rem] font-medium"
                  style={{
                    backgroundColor: active
                      ? opt.value === "strong"
                        ? "rgba(239, 68, 68, 0.14)"
                        : "var(--accent-soft)"
                      : "var(--bg-hover)",
                    color: active
                      ? opt.value === "strong"
                        ? "#ef4444"
                        : "var(--accent)"
                      : "var(--text-secondary)",
                  }}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>

          <div className="flex flex-wrap gap-1">
            {REMINDER_OFFSET_PRESETS.map((preset) => (
              <button
                key={preset.offset}
                type="button"
                onClick={() =>
                  addReminderEntry({
                    offset_minutes: preset.offset,
                    fixed_time: null,
                    mode: reminderMode,
                  })
                }
                className="faro-transition rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:brightness-95"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  color: "var(--text-primary)",
                }}
              >
                {preset.label}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-1.5">
            <input
              type="time"
              aria-label="固定提醒时间"
              value={customFixedTime}
              onChange={(e) => setCustomFixedTime(e.target.value)}
              className="control-surface flex-1 px-2 py-1 text-xs"
            />
            <button
              type="button"
              onClick={() => {
                if (!customFixedTime) return;
                addReminderEntry({
                  offset_minutes: 0,
                  fixed_time: customFixedTime,
                  mode: reminderMode,
                });
              }}
              className="faro-transition rounded-lg px-2.5 py-1 text-[0.6875rem] font-medium text-white hover:brightness-105"
              style={{ backgroundColor: "var(--accent)" }}
            >
              添加时刻
            </button>
          </div>

          {reminders.length > 0 && (
            <div className="flex flex-wrap gap-1 pt-1">
              {reminders.map((rem) => (
                <span
                  key={rem.id}
                  className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium"
                  style={{
                    backgroundColor:
                      rem.mode === "strong"
                        ? "rgba(239, 68, 68, 0.14)"
                        : "var(--accent-soft)",
                    color: rem.mode === "strong" ? "#ef4444" : "var(--accent)",
                  }}
                >
                  {formatReminderPill(rem)}
                  <button
                    type="button"
                    aria-label={`移除提醒 ${formatReminderPill(rem)}`}
                    onClick={() => removeReminderEntry(rem.id)}
                    className="hover:opacity-70"
                  >
                    <X size={10} />
                  </button>
                </span>
              ))}
            </div>
          )}
        </div>
      </SpringPopover>

      <SpringPopover
        open={openPopover === "tag"}
        onClose={closePopover}
        anchorRef={activeAnchorRef}
        align="start"
        side="bottom"
        role="dialog"
        ariaLabel="选择标签"
        className="w-[248px] p-3"
      >
        <div className="space-y-2 text-xs">
          {tags.length > 0 && (
            <div className="flex flex-wrap gap-1">
              {tags.map((tagItem) => {
                const active = selectedTags.includes(tagItem.name);
                return (
                  <button
                    key={tagItem.name}
                    type="button"
                    aria-pressed={active}
                    onClick={() => toggleTag(tagItem.name)}
                    className="faro-transition rounded-full px-2 py-0.5 text-[0.6875rem] font-medium"
                    style={{
                      backgroundColor: active
                        ? "var(--accent)"
                        : "var(--accent-soft)",
                      color: active ? "#fff" : "var(--accent)",
                    }}
                  >
                    #{tagItem.name}
                  </button>
                );
              })}
            </div>
          )}

          <div className="flex items-center gap-1.5">
            <input
              type="text"
              value={newTagDraft}
              onChange={(e) => setNewTagDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  e.stopPropagation();
                  handleAddTagDraft();
                }
              }}
              placeholder="输入新标签后回车..."
              className="control-surface min-w-0 flex-1 px-2 py-1 text-xs"
            />
            <button
              type="button"
              disabled={!newTagDraft.trim()}
              onClick={handleAddTagDraft}
              className="faro-transition rounded-lg px-2 py-1 text-[0.6875rem] font-medium text-white disabled:opacity-40"
              style={{ backgroundColor: "var(--accent)" }}
            >
              添加
            </button>
          </div>
        </div>
      </SpringPopover>

      {aiToastTask && aiConnected && onAskAiRefine && (
        <div
          role="status"
          className="mt-1.5 flex items-center justify-between gap-2 rounded-xl px-3 py-1.5 text-xs"
          style={{
            backgroundColor: "var(--bg-elevated)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          <span className="truncate">已创建「{aiToastTask.title}」</span>
          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                const target = aiToastTask;
                setAiToastTask(null);
                onAskAiRefine(target);
              }}
              className="faro-transition inline-flex items-center gap-1 rounded-lg px-2 py-0.5 text-[0.6875rem] font-semibold hover:brightness-95"
              style={{
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent)",
              }}
            >
              <Sparkles size={11} />
              让 AI 整理
            </button>
            <button
              type="button"
              aria-label="关闭提示"
              onClick={() => setAiToastTask(null)}
              className="flex h-5 w-5 items-center justify-center rounded hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-tertiary)" }}
            >
              <X size={11} />
            </button>
          </div>
        </div>
      )}

      {submitError && (
        <p role="alert" className="mt-1 px-1 text-xs text-rose-500">
          {submitError}
        </p>
      )}
    </form>
  );
}
