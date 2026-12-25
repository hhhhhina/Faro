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
  type Task,
  type TaskFilter,
  type UndoSummary,
  type UpdateTaskInput,
} from "../lib/api";

export type AppViewKey =
  | "inbox"
  | "today"
  | "next7"
  | "calendar"
  | "eisenhower"
  | "habits"
  | "pomodoro"
  | "completed"
  | "trash"
  | "list";

export type ActiveView =
  | { key: Exclude<AppViewKey, "list"> }
  | { key: "list"; listId: string };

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
  switch (view.key) {
    case "inbox":
      return createTaskFilter.inbox(timezone);
    case "today":
      return createTaskFilter.today(todayDate, timezone);
    case "next7":
      return createTaskFilter.next7Days(todayDate, timezone);
    case "list":
      return createTaskFilter.list(view.listId, timezone);
    case "completed":
      return createTaskFilter.completed(timezone);
    case "trash":
      return createTaskFilter.trash(timezone);
    default:
      return createTaskFilter.today(todayDate, timezone);
  }
}

export function isTaskListView(view: ActiveView): boolean {
  return (
    view.key === "inbox" ||
    view.key === "today" ||
    view.key === "next7" ||
    view.key === "list" ||
    view.key === "completed" ||
    view.key === "trash"
  );
}

export interface AppStoreState {
  activeView: ActiveView;
  tasks: Task[];
  folders: ListFolder[];
  lists: List[];
  eisenhowerItems: EisenhowerTaskItem[];
  undoHistory: BatchUndoEntry[];
  selectedTaskId: string | null;
  undoDrawerOpen: boolean;
  settingsDrawerOpen: boolean;
  todayDate: string;
  timezone: string;
  loading: boolean;
  error: string | null;

  setActiveView: (view: ActiveView) => Promise<void>;
  selectTask: (id: string | null) => void;
  setUndoDrawerOpen: (open: boolean) => void;
  setSettingsDrawerOpen: (open: boolean) => void;
  refreshAll: () => Promise<void>;
  refreshUndoHistory: () => Promise<void>;
  createList: (name: string, color?: string | null) => Promise<List>;
  deleteList: (id: string) => Promise<void>;
  createTask: (input: CreateTaskInput) => Promise<Task>;
  updateTask: (id: string, input: UpdateTaskInput) => Promise<Task>;
  completeTask: (id: string) => Promise<Task>;
  deleteTask: (id: string) => Promise<void>;
  restoreTask: (id: string) => Promise<void>;
  moveTaskQuadrant: (id: string, quadrant: Quadrant | null) => Promise<Task>;
  undoBatch: (batchId?: string | null) => Promise<UndoSummary>;
  clearError: () => void;
}

export const useAppStore = create<AppStoreState>((set, get) => ({
  activeView: { key: "today" },
  tasks: [],
  folders: [],
  lists: [],
  eisenhowerItems: [],
  undoHistory: [],
  selectedTaskId: null,
  undoDrawerOpen: false,
  settingsDrawerOpen: false,
  todayDate: getLocalDateString(),
  timezone: detectLocalTimezone(),
  loading: false,
  error: null,

  setActiveView: async (view) => {
    set({ activeView: view, error: null });
    await get().refreshAll();
  },

  selectTask: (id) => set({ selectedTaskId: id }),
  setUndoDrawerOpen: (open) => {
    set({ undoDrawerOpen: open });
    if (open) {
      void get().refreshUndoHistory();
    }
  },
  setSettingsDrawerOpen: (open) => set({ settingsDrawerOpen: open }),
  clearError: () => set({ error: null }),

  refreshAll: async () => {
    const { activeView, timezone } = get();
    const todayDate = getLocalDateString();
    set({ loading: true, error: null, todayDate });
    try {
      const listFilter = getTaskFilterForView(activeView, todayDate, timezone);
      const [listTree, tasks, undoHistory, eisenhowerItems] = await Promise.all([
        api.listsAll(),
        api.tasksList(listFilter),
        api.undoHistory(30),
        activeView.key === "eisenhower"
          ? api.eisenhowerList(null, timezone)
          : Promise.resolve(get().eisenhowerItems),
      ]);
      set({
        folders: listTree.folders,
        lists: listTree.lists,
        tasks,
        undoHistory,
        eisenhowerItems,
        loading: false,
      });
    } catch (err) {
      set({
        loading: false,
        error: err instanceof Error ? err.message : String(err),
      });
    }
  },

  refreshUndoHistory: async () => {
    try {
      const undoHistory = await api.undoHistory(30);
      set({ undoHistory });
    } catch (err) {
      set({ error: err instanceof Error ? err.message : String(err) });
    }
  },

  createList: async (name, color = "#3b82f6") => {
    const list = await api.listCreate({
      name,
      color,
      sort_order: get().lists.length,
    });
    await get().refreshAll();
    return list;
  },

  deleteList: async (id) => {
    await api.listDelete(id);
    const { activeView } = get();
    if (activeView.key === "list" && activeView.listId === id) {
      set({ activeView: { key: "inbox" } });
    }
    await get().refreshAll();
  },

  createTask: async (input) => {
    const task = await api.taskCreate({
      ...input,
      timezone: input.timezone ?? get().timezone,
    });
    await get().refreshAll();
    return task;
  },

  updateTask: async (id, input) => {
    const updated = await api.taskUpdate(id, input);
    set((state) => ({
      tasks: state.tasks.map((t) => (t.id === id ? updated : t)),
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
    await get().refreshAll();
    return updated;
  },

  completeTask: async (id) => {
    const completed = await api.taskComplete(id);
    await get().refreshAll();
    return completed;
  },

  deleteTask: async (id) => {
    await api.taskDelete(id);
    if (get().selectedTaskId === id) {
      set({ selectedTaskId: null });
    }
    await get().refreshAll();
  },

  restoreTask: async (id) => {
    await api.taskRestore(id);
    await get().refreshAll();
  },

  moveTaskQuadrant: async (id, quadrant) => {
    return get().updateTask(id, { quadrant_override: quadrant });
  },

  undoBatch: async (batchId = null) => {
    const summary = await api.undoBatch(batchId);
    await get().refreshAll();
    return summary;
  },
}));
