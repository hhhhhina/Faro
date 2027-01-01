import { create } from "zustand";
import {
  api,
  createTaskFilter,
  type BatchUndoEntry,
  type CreateTaskInput,
  type EisenhowerTaskItem,
  type List,
  type ListFolder,
  type Quadrant,
  type TagWithCount,
  type Task,
  type TaskFilter,
  type UndoSummary,
  type UpdateListInput,
  type UpdateTaskInput,
} from "../lib/api";
import { useEconomyStore } from "./economyStore";
import { useNavigationStore } from "./navigationStore";

export type CalendarMode = "day" | "week" | "month";

export type AppViewKey = "today" | "calendar" | "focus" | "ai";

export type TodayScope =
  | { kind: "today" }
  | { kind: "inbox" }
  | { kind: "next7" }
  | { kind: "list"; listId: string }
  | { kind: "tag"; tag: string };

export type TodayDisplayMode = "list" | "matrix";

export type FocusTab = "timer" | "habits" | "rewards";

export type HistoryTab = "completed" | "trash" | "undo" | "ai_activity";

export type ActiveView =
  | { key: "today"; scope?: TodayScope; displayMode?: TodayDisplayMode }
  | { key: "calendar"; initialDate?: string; initialMode?: CalendarMode }
  | { key: "focus"; tab?: FocusTab }
  | { key: "ai" };

export function resolveTodayScope(view: ActiveView): TodayScope {
  if (view.key === "today" && view.scope) {
    return view.scope;
  }
  return { kind: "today" };
}

export function resolveTodayDisplayMode(view: ActiveView): TodayDisplayMode {
  if (view.key === "today" && view.displayMode === "matrix") {
    return "matrix";
  }
  return "list";
}

export function resolveFocusTab(view: ActiveView): FocusTab {
  if (view.key === "focus" && view.tab) {
    return view.tab;
  }
  return "timer";
}

export function getLocalDateString(date: Date = new Date()): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

export function detectLocalTimezone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "Asia/Shanghai";
  } catch {
    return "Asia/Shanghai";
  }
}

export function getTaskFilterForView(
  view: ActiveView,
  todayDate: string,
  timezone: string,
): TaskFilter {
  if (view.key === "today") {
    const scope = resolveTodayScope(view);
    switch (scope.kind) {
      case "inbox":
        return createTaskFilter.inbox(timezone);
      case "next7":
        return createTaskFilter.next7Days(todayDate, timezone);
      case "list":
        return createTaskFilter.list(scope.listId, timezone);
      case "tag":
        return createTaskFilter.tag(scope.tag, timezone);
      case "today":
      default:
        return createTaskFilter.today(todayDate, timezone);
    }
  }
  return createTaskFilter.today(todayDate, timezone);
}

export function isTaskListView(view: ActiveView): boolean {
  return view.key === "today";
}

let refreshSeq = 0;
let subtaskSeq = 0;

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function isTaskDeleted(task: Task | undefined | null): boolean {
  return Boolean(task && (task.deleted_at !== null || task.status === "deleted"));
}

function getLocalDayBoundsMs(dateStr: string): [number, number] {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateStr);
  if (!match) {
    const now = new Date();
    const start = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    return [start, start + 86_400_000];
  }
  const year = Number(match[1]);
  const month = Number(match[2]) - 1;
  const day = Number(match[3]);
  const start = new Date(year, month, day).getTime();
  const end = new Date(year, month, day + 1).getTime();
  return [start, end];
}

function countCompletedToday(completedTasks: Task[], todayDate: string): number {
  const [startMs, endMs] = getLocalDayBoundsMs(todayDate);
  let count = 0;
  for (const task of completedTasks) {
    if (
      task.status === "done" &&
      task.deleted_at === null &&
      task.completed_at !== null &&
      task.completed_at >= startMs &&
      task.completed_at < endMs
    ) {
      count += 1;
    }
  }
  return count;
}

export interface AppStoreState {
  activeView: ActiveView;
  tasks: Task[];
  folders: ListFolder[];
  lists: List[];
  tags: TagWithCount[];
  eisenhowerItems: EisenhowerTaskItem[];
  undoHistory: BatchUndoEntry[];
  selectedTaskId: string | null;
  selectedTaskFallback: Task | null;
  selectedTaskSubtasks: Task[];
  historyDrawerOpen: boolean;
  historyTab: HistoryTab;
  settingsDrawerOpen: boolean;
  dataVersion: number;
  todayCompletedCount: number;
  todayDate: string;
  timezone: string;
  loading: boolean;
  error: string | null;

  setActiveView: (
    view: ActiveView,
    options?: { recordHistory?: boolean },
  ) => Promise<void>;
  setTodayScope: (scope: TodayScope) => Promise<void>;
  setTodayDisplayMode: (mode: TodayDisplayMode) => Promise<void>;
  setFocusTab: (tab: FocusTab) => Promise<void>;
  selectTask: (id: string | null, fallbackTask?: Task | null) => void;
  openHistoryDrawer: (tab?: HistoryTab) => void;
  closeHistoryDrawer: () => void;
  setHistoryTab: (tab: HistoryTab) => void;
  setSettingsDrawerOpen: (open: boolean) => void;
  bumpDataVersion: () => void;
  syncTaskInStore: (updated: Task) => void;
  refreshAll: () => Promise<void>;
  refreshSelectedSubtasks: (taskId: string, includeDeleted?: boolean) => Promise<void>;
  refreshUndoHistory: () => Promise<void>;
  createList: (name: string, color?: string | null) => Promise<List>;
  updateList: (id: string, input: UpdateListInput) => Promise<List>;
  deleteList: (id: string) => Promise<void>;
  createTask: (input: CreateTaskInput) => Promise<Task>;
  updateTask: (id: string, input: UpdateTaskInput) => Promise<Task>;
  completeTask: (id: string, occurrenceKey?: string | null) => Promise<Task>;
  failTask: (id: string, occurrenceKey?: string | null) => Promise<void>;
  reverseTaskFailure: (id: string, occurrenceKey?: string | null) => Promise<void>;
  deleteTask: (id: string) => Promise<void>;
  restoreTask: (id: string) => Promise<void>;
  moveTaskQuadrant: (id: string, quadrant: Quadrant | null) => Promise<Task>;
  undoBatch: (batchId?: string | null) => Promise<UndoSummary>;
  actionNotice: string | null;
  setActionNotice: (msg: string | null) => void;
  clearError: () => void;
}

export const useAppStore = create<AppStoreState>((set, get) => ({
  activeView: { key: "today" },
  tasks: [],
  folders: [],
  lists: [],
  tags: [],
  eisenhowerItems: [],
  undoHistory: [],
  selectedTaskId: null,
  selectedTaskFallback: null,
  selectedTaskSubtasks: [],
  historyDrawerOpen: false,
  historyTab: "completed",
  settingsDrawerOpen: false,
  dataVersion: 0,
  todayCompletedCount: 0,
  todayDate: getLocalDateString(),
  timezone: detectLocalTimezone(),
  loading: false,
  error: null,
  actionNotice: null,

  setActiveView: async (view, options) => {
    if (options?.recordHistory ?? true) {
      useNavigationStore.getState().recordNavigation(get().activeView, view);
    }
    set({ activeView: view, error: null });
    await get().refreshAll();
  },

  setTodayScope: async (scope) => {
    const current = get().activeView;
    const displayMode =
      current.key === "today" ? (current.displayMode ?? "list") : "list";
    await get().setActiveView({ key: "today", scope, displayMode });
  },

  setTodayDisplayMode: async (displayMode) => {
    const current = get().activeView;
    const scope =
      current.key === "today" ? (current.scope ?? { kind: "today" }) : { kind: "today" as const };
    await get().setActiveView({ key: "today", scope, displayMode });
  },

  setFocusTab: async (tab) => {
    await get().setActiveView({ key: "focus", tab });
  },

  selectTask: (id, fallbackTask = null) => {
    if (!id) {
      subtaskSeq += 1;
      set({ selectedTaskId: null, selectedTaskFallback: null, selectedTaskSubtasks: [] });
      return;
    }
    const state = get();
    const knownTask =
      state.tasks.find((t) => t.id === id) ??
      state.eisenhowerItems.find((i) => i.task.id === id)?.task ??
      state.selectedTaskSubtasks.find((t) => t.id === id) ??
      (fallbackTask && fallbackTask.id === id ? fallbackTask : null) ??
      (state.selectedTaskFallback?.id === id ? state.selectedTaskFallback : null);
    set({
      selectedTaskId: id,
      selectedTaskFallback: knownTask,
      selectedTaskSubtasks: [],
    });
    void get().refreshSelectedSubtasks(id, isTaskDeleted(knownTask));
  },

  openHistoryDrawer: (tab) => {
    const nextTab = tab ?? get().historyTab;
    set({ historyDrawerOpen: true, historyTab: nextTab });
    void get().refreshUndoHistory();
  },
  closeHistoryDrawer: () => set({ historyDrawerOpen: false }),
  setHistoryTab: (tab) => {
    set({ historyTab: tab });
    if (tab === "undo" || tab === "ai_activity") {
      void get().refreshUndoHistory();
    }
  },
  setSettingsDrawerOpen: (open) => set({ settingsDrawerOpen: open }),
  bumpDataVersion: () => set((state) => ({ dataVersion: state.dataVersion + 1 })),
  syncTaskInStore: (updated) =>
    set((state) => ({
      tasks: state.tasks.map((t) => (t.id === updated.id ? updated : t)),
      eisenhowerItems: state.eisenhowerItems.map((item) =>
        item.task.id === updated.id ? { ...item, task: updated } : item,
      ),
      selectedTaskSubtasks: state.selectedTaskSubtasks.map((t) =>
        t.id === updated.id ? updated : t,
      ),
      selectedTaskFallback:
        state.selectedTaskId === updated.id ? updated : state.selectedTaskFallback,
      dataVersion: state.dataVersion + 1,
    })),
  setActionNotice: (msg) => set({ actionNotice: msg }),
  clearError: () => set({ error: null }),

  refreshAll: async () => {
    const seq = ++refreshSeq;
    const { activeView, timezone, selectedTaskId, tasks: prevTasks, eisenhowerItems: prevMatrix, selectedTaskFallback } = get();
    const todayDate = getLocalDateString();
    set({ loading: true, error: null, todayDate });
    try {
      const listFilter = getTaskFilterForView(activeView, todayDate, timezone);
      const isMatrix =
        activeView.key === "today" && activeView.displayMode === "matrix";
      const isTodayScope =
        activeView.key === "today" && resolveTodayScope(activeView).kind === "today";
      const selectedKnown =
        selectedTaskId
          ? prevTasks.find((t) => t.id === selectedTaskId) ??
            prevMatrix.find((i) => i.task.id === selectedTaskId)?.task ??
            selectedTaskFallback
          : null;
      const [
        listTree,
        tags,
        tasks,
        undoHistory,
        eisenhowerItems,
        selectedTaskSubtasks,
        completedForToday,
      ] = await Promise.all([
        api.listsAll(),
        api.tagsList(),
        api.tasksList(listFilter),
        api.undoHistory(30),
        isMatrix
          ? api.eisenhowerList(null, timezone)
          : Promise.resolve(get().eisenhowerItems),
        selectedTaskId
          ? api.tasksList({
              parent_task_id: selectedTaskId,
              include_done: true,
              include_deleted: isTaskDeleted(selectedKnown),
              timezone,
            })
          : Promise.resolve([]),
        isTodayScope
          ? api.tasksList(createTaskFilter.completed(timezone)).catch(() => null)
          : Promise.resolve(null),
      ]);
      if (seq !== refreshSeq) return;
      const nextTodayCompletedCount = Array.isArray(completedForToday)
        ? countCompletedToday(completedForToday, todayDate)
        : get().todayCompletedCount;
      const stillSelectedId = get().selectedTaskId;
      let nextSelectedTaskId = stillSelectedId;
      let refreshedFallback = get().selectedTaskFallback;
      let nextSelectedSubtasks =
        stillSelectedId && stillSelectedId === selectedTaskId
          ? selectedTaskSubtasks
          : get().selectedTaskSubtasks;

      if (stillSelectedId && stillSelectedId === selectedTaskId) {
        const fromActive =
          tasks.find((t) => t.id === stillSelectedId) ??
          eisenhowerItems.find((i) => i.task.id === stillSelectedId)?.task ??
          null;
        if (fromActive) {
          refreshedFallback = fromActive;
        } else {
          const fetched = await api.taskGet(stillSelectedId);
          if (seq !== refreshSeq || get().selectedTaskId !== stillSelectedId) return;
          const viewingTrash = get().historyDrawerOpen && get().historyTab === "trash";
          const keepFetched =
            fetched !== null &&
            (viewingTrash ? isTaskDeleted(fetched) : !isTaskDeleted(fetched));
          if (keepFetched) {
            refreshedFallback = fetched;
          } else {
            nextSelectedTaskId = null;
            refreshedFallback = null;
            nextSelectedSubtasks = [];
          }
        }
      }

      set({
        folders: listTree.folders,
        lists: listTree.lists,
        tags,
        tasks,
        undoHistory,
        eisenhowerItems,
        todayCompletedCount: nextTodayCompletedCount,
        selectedTaskId: nextSelectedTaskId,
        selectedTaskFallback: refreshedFallback,
        selectedTaskSubtasks: nextSelectedSubtasks,
        loading: false,
      });
    } catch (err) {
      if (seq !== refreshSeq) return;
      set({
        loading: false,
        error: errorMessage(err),
      });
    }
  },

  refreshSelectedSubtasks: async (taskId, includeDeleted = false) => {
    const seq = ++subtaskSeq;
    const { timezone } = get();
    try {
      const subtasks = await api.tasksList({
        parent_task_id: taskId,
        include_done: true,
        include_deleted: includeDeleted,
        timezone,
      });
      if (seq !== subtaskSeq || get().selectedTaskId !== taskId) return;
      set({ selectedTaskSubtasks: subtasks });
    } catch (err) {
      if (seq !== subtaskSeq || get().selectedTaskId !== taskId) return;
      set({ error: errorMessage(err) });
    }
  },

  refreshUndoHistory: async () => {
    try {
      const undoHistory = await api.undoHistory(30);
      set({ undoHistory });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  },

  createList: async (name, color = "#3b82f6") => {
    try {
      const list = await api.listCreate({
        name,
        color,
        sort_order: get().lists.length,
      });
      get().bumpDataVersion();
      await get().refreshAll();
      return list;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  updateList: async (id, input) => {
    try {
      const list = await api.listUpdate(id, input);
      get().bumpDataVersion();
      await get().refreshAll();
      return list;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  deleteList: async (id) => {
    try {
      await api.listDelete(id);
      const { activeView } = get();
      if (
        activeView.key === "today" &&
        activeView.scope?.kind === "list" &&
        activeView.scope.listId === id
      ) {
        set({
          activeView: {
            key: "today",
            scope: { kind: "inbox" },
            displayMode: activeView.displayMode ?? "list",
          },
        });
      }
      get().bumpDataVersion();
      await get().refreshAll();
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  createTask: async (input) => {
    try {
      const task = await api.taskCreate({
        ...input,
        timezone: input.timezone ?? get().timezone,
      });
      if (input.parent_task_id && input.parent_task_id === get().selectedTaskId) {
        set((state) => ({
          selectedTaskSubtasks: state.selectedTaskSubtasks.some((t) => t.id === task.id)
            ? state.selectedTaskSubtasks
            : [...state.selectedTaskSubtasks, task],
        }));
      }
      get().bumpDataVersion();
      await get().refreshAll();
      return task;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  updateTask: async (id, input) => {
    try {
      const updated = await api.taskUpdate(id, input);
      set((state) => ({
        tasks: state.tasks.map((t) => (t.id === id ? updated : t)),
        selectedTaskFallback:
          state.selectedTaskFallback?.id === id ? updated : state.selectedTaskFallback,
        selectedTaskSubtasks: state.selectedTaskSubtasks.map((t) =>
          t.id === id ? updated : t,
        ),
        eisenhowerItems: state.eisenhowerItems.map((item) =>
          item.task.id === id
            ? {
                task: updated,
                quadrant:
                  input.quadrant_override !== undefined && input.quadrant_override !== null
                    ? input.quadrant_override
                    : item.quadrant,
              }
            : item,
        ),
      }));
      get().bumpDataVersion();
      await get().refreshAll();
      return updated;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  completeTask: async (id, occurrenceKey) => {
    try {
      const state = get();
      const known =
        state.tasks.find((t) => t.id === id) ??
        state.eisenhowerItems.find((i) => i.task.id === id)?.task ??
        state.selectedTaskSubtasks.find((t) => t.id === id) ??
        (state.selectedTaskFallback?.id === id ? state.selectedTaskFallback : null);
      if (known?.recurrence_rule_json) {
        await api.occurrenceComplete(known.id, occurrenceKey ?? null, null, state.timezone);
        const refreshed = (await api.taskGet(id)) ?? known;
        set((s) => ({
          selectedTaskFallback:
            s.selectedTaskFallback?.id === id ? refreshed : s.selectedTaskFallback,
          selectedTaskSubtasks: s.selectedTaskSubtasks.map((t) =>
            t.id === id ? refreshed : t,
          ),
        }));
        if (typeof api.economyClaimTaskCompletion === "function") {
          void useEconomyStore
            .getState()
            .claimCompletion(id, state.todayDate, known.title)
            .catch(() => {});
        }
        get().bumpDataVersion();
        await get().refreshAll();
        return refreshed;
      }

      const wasDone = known?.status === "done";
      const completed = await api.taskComplete(id);
      set((s) => ({
        selectedTaskFallback:
          s.selectedTaskFallback?.id === id ? completed : s.selectedTaskFallback,
        selectedTaskSubtasks: s.selectedTaskSubtasks.map((t) =>
          t.id === id ? completed : t,
        ),
      }));
      if (
        !wasDone &&
        completed.status === "done" &&
        typeof api.economyClaimTaskCompletion === "function"
      ) {
        void useEconomyStore
          .getState()
          .claimCompletion(id, state.todayDate, completed.title)
          .then((res) => {
            if (completed.completion_outcome === "late" || res?.is_late) {
              const pts = (res?.spend_awarded ?? 0) + (res?.dream_awarded ?? 0);
              set({ actionNotice: pts > 0 ? `拖延完成 · 奖励减半 (+${pts})` : "拖延完成 · 奖励减半" });
            }
          })
          .catch(() => {});
      }
      get().bumpDataVersion();
      await get().refreshAll();
      return completed;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  failTask: async (id, occurrenceKey) => {
    try {
      const state = get();
      if (typeof api.economyRecordTaskFailure === "function") {
        const res = await api.economyRecordTaskFailure(id, state.todayDate, occurrenceKey ?? null);
        const msg = res && res.penalty_applied > 0
          ? `已标记失败 · 扣 ${res.penalty_applied} 分`
          : "已标记失败";
        set({ actionNotice: msg });
        void useEconomyStore.getState().refreshSummary(state.todayDate).catch(() => {});
      }
      get().bumpDataVersion();
      await get().refreshAll();
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  reverseTaskFailure: async (id, occurrenceKey) => {
    try {
      const state = get();
      if (typeof api.economyReverseTaskFailure === "function") {
        const entry = await api.economyReverseTaskFailure(id, state.todayDate, occurrenceKey ?? null);
        const pts = entry ? Math.abs(entry.spend_delta + entry.dream_delta) : 0;
        set({ actionNotice: pts > 0 ? `已撤销失败 · 冲正 ${pts} 分` : "已撤销失败" });
        void useEconomyStore.getState().refreshSummary(state.todayDate).catch(() => {});
      }
      get().bumpDataVersion();
      await get().refreshAll();
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  deleteTask: async (id) => {
    try {
      await api.taskDelete(id);
      if (get().selectedTaskId === id) {
        subtaskSeq += 1;
        set({ selectedTaskId: null, selectedTaskFallback: null, selectedTaskSubtasks: [] });
      }
      get().bumpDataVersion();
      await get().refreshAll();
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  restoreTask: async (id) => {
    try {
      await api.taskRestore(id);
      if (get().historyDrawerOpen && get().historyTab === "trash" && get().selectedTaskId === id) {
        subtaskSeq += 1;
        set({ selectedTaskId: null, selectedTaskFallback: null, selectedTaskSubtasks: [] });
      }
      get().bumpDataVersion();
      await get().refreshAll();
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  moveTaskQuadrant: async (id, quadrant) => {
    return get().updateTask(id, { quadrant_override: quadrant });
  },

  undoBatch: async (batchId = null) => {
    try {
      const summary = await api.undoBatch(batchId);
      get().bumpDataVersion();
      await get().refreshAll();
      return summary;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },
}));
