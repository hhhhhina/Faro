import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

const mockApi = vi.hoisted(() => ({
  listsAll: vi.fn(),
  listCreate: vi.fn(),
  listUpdate: vi.fn(),
  listDelete: vi.fn(),
  tagsList: vi.fn(),
  tasksList: vi.fn(),
  taskGet: vi.fn(),
  taskCreate: vi.fn(),
  taskUpdate: vi.fn(),
  taskComplete: vi.fn(),
  taskDelete: vi.fn(),
  taskRestore: vi.fn(),
  occurrenceComplete: vi.fn(),
  occurrenceSkip: vi.fn(),
  occurrenceOverride: vi.fn(),
  calendarRange: vi.fn(),
  eisenhowerList: vi.fn(),
  habitsStatus: vi.fn(),
  habitCreate: vi.fn(),
  habitUpdate: vi.fn(),
  habitArchive: vi.fn(),
  habitCheckin: vi.fn(),
  focusStart: vi.fn(),
  focusSwitchMode: vi.fn(),
  focusFinish: vi.fn(),
  focusStats: vi.fn(),
  undoHistory: vi.fn(),
  undoBatch: vi.fn(),
  themeGet: vi.fn(),
  themeSave: vi.fn(),
  themeExportJson: vi.fn(),
  themeImportJson: vi.fn(),
  localAppearanceGet: vi.fn(),
  localAppearanceSave: vi.fn(),
}));

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    onDataChanged: vi.fn(async () => () => {}),
    windowControls: {
      minimize: vi.fn(async () => {}),
      toggleMaximize: vi.fn(async () => {}),
      close: vi.fn(async () => {}),
    },
  };
});

import type { BatchUndoEntry, EisenhowerTaskItem, Task } from "../../lib/api";
import { useThemeStore } from "../../stores/themeStore";
import { getLocalDateString, useAppStore } from "../../stores/appStore";
import { Sidebar } from "../Sidebar";
import { TaskListView } from "../TaskListView";
import { TaskDetailDrawer } from "../TaskDetailDrawer";
import { EisenhowerView } from "../EisenhowerView";
import { HistoryDrawer } from "../HistoryDrawer";
import { applyCssTokensToRoot, DEFAULT_LOCAL_APPEARANCE } from "../../stores/themeStore";

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: "task-1",
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title: "Parent Task",
    notes_md: "",
    priority: "none",
    status: "todo",
    quadrant_override: null,
    is_all_day: true,
    start_date: null,
    end_date: null,
    start_at: null,
    end_at: null,
    timezone: "Asia/Shanghai",
    recurrence_rule_json: null,
    sort_order: 0,
    completed_at: null,
    created_at: 1735000000000,
    updated_at: 1735000000000,
    deleted_at: null,
    tags: [],
    reminders: [],
    ...overrides,
  };
}

describe("Task 9 translucent design system, task views, matrix & undo drawer", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    window.localStorage?.clear?.();
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.removeAttribute("style");

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.eisenhowerList.mockResolvedValue([]);
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.themeSave.mockImplementation(async (cfg) => cfg);
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);

    useThemeStore.setState({
      theme: {
        preset_id: "mist-light",
        color_mode: "light",
        accent_color: "#3b82f6",
        corner_radius: "standard",
        font_scale: 1.0,
        density: "comfortable",
        visible_modules: {
          today: true,
          next_7_days: true,
          calendar: true,
          eisenhower: true,
          habits: true,
          pomodoro: true,
        },
      },
      localAppearance: {
        background_image_path: null,
        background_blur_px: 12,
        background_dim_opacity: 0.15,
        window_opacity: 0.92,
        widget_styles: {},
      },
      loaded: true,
      loading: false,
      error: null,
    });

    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "inbox" } },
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
      todayDate: "2026-12-25",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("applies obsidian-dark preset and custom accent #6366f1 to :root CSS vars and keeps all 4 Sidebar destinations visible", async () => {
    await useThemeStore.getState().applyPreset("obsidian-dark");
    await useThemeStore.getState().updateTheme({
      accent_color: "#6366f1",
      visible_modules: {
        today: false,
        next_7_days: false,
        calendar: false,
        eisenhower: false,
        habits: false,
        pomodoro: false,
      },
    });

    const root = document.documentElement;
    expect(root.getAttribute("data-theme")).toBe("obsidian-dark");
    expect(root.style.getPropertyValue("--accent")).toBe("#6366f1");
    expect(root.style.getPropertyValue("--bg-surface")).not.toBe("");
    expect(root.style.getPropertyValue("--bg-glass")).not.toBe("");
    expect(root.style.getPropertyValue("--blur-radius")).not.toBe("");
    expect(root.style.getPropertyValue("--radius-card")).not.toBe("");
    expect(root.style.getPropertyValue("--density-gap")).not.toBe("");
    expect(root.style.getPropertyValue("--font-scale")).toBe("1");

    render(<Sidebar />);

    expect(screen.getByRole("button", { name: "今天" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "日历" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "专注" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "AI" })).toBeTruthy();
  });

  it("renders nested subtasks under their parent with independent due-date badges and invokes taskComplete on check", async () => {
    const parent = makeTask({
      id: "parent-1",
      title: "发布 v1 版本",
      start_date: "2026-12-28",
      priority: "high",
    });
    const child = makeTask({
      id: "child-1",
      parent_task_id: "parent-1",
      root_task_id: "parent-1",
      depth: 1,
      title: "准备发布说明",
      start_date: "2026-12-26",
      priority: "medium",
    });
    const grandchild = makeTask({
      id: "grandchild-1",
      parent_task_id: "child-1",
      root_task_id: "parent-1",
      depth: 2,
      title: "校对中文文案",
      start_date: "2026-12-25",
    });

    mockApi.taskComplete.mockResolvedValue({ ...child, status: "done" });
    mockApi.tasksList.mockResolvedValue([parent, child, grandchild]);

    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "inbox" } },
      tasks: [parent, child, grandchild],
    });

    render(<TaskListView />);

    const parentNode = screen.getByTestId("task-row-parent-1");
    const childNode = screen.getByTestId("task-row-child-1");
    const grandchildNode = screen.getByTestId("task-row-grandchild-1");

    expect(parentNode.textContent).toContain("发布 v1 版本");
    expect(parentNode.textContent).toContain("2026-12-28");
    expect(childNode.textContent).toContain("准备发布说明");
    expect(childNode.textContent).toContain("2026-12-26");
    expect(grandchildNode.textContent).toContain("校对中文文案");
    expect(grandchildNode.textContent).toContain("2026-12-25");

    // Verify nesting hierarchy in DOM
    const parentGroup = screen.getByTestId("task-subtree-parent-1");
    expect(parentGroup.contains(childNode)).toBe(true);
    expect(parentGroup.contains(grandchildNode)).toBe(true);

    // Check child subtask completion
    const checkBtn = within(childNode).getByRole("button", { name: /完成任务 准备发布说明/ });
    fireEvent.click(checkBtn);

    await waitFor(() => {
      expect(mockApi.taskComplete).toHaveBeenCalledWith("child-1");
    });
  });

  it("supports drag-and-drop quadrant reassignment in EisenhowerView", async () => {
    const t1 = makeTask({
      id: "e-task-1",
      title: "整理季度目标",
      priority: "medium",
    });
    const items: EisenhowerTaskItem[] = [
      { task: t1, quadrant: "q2_important_not_urgent" },
    ];

    mockApi.taskUpdate.mockResolvedValue({
      ...t1,
      quadrant_override: "q1_important_urgent",
    });
    mockApi.eisenhowerList.mockResolvedValue([
      { task: { ...t1, quadrant_override: "q1_important_urgent" }, quadrant: "q1_important_urgent" },
    ]);

    useAppStore.setState({
      activeView: { key: "today", displayMode: "matrix" },
      eisenhowerItems: items,
    });

    render(<EisenhowerView />);

    const card = screen.getByTestId("matrix-card-e-task-1");
    const q1 = screen.getByTestId("quadrant-q1_important_urgent");
    const q2 = screen.getByTestId("quadrant-q2_important_not_urgent");

    expect(q2.contains(card)).toBe(true);

    fireEvent.dragStart(card);
    fireEvent.dragOver(q1);
    fireEvent.drop(q1);

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("e-task-1", {
        quadrant_override: "q1_important_urgent",
      });
    });
  });

  it("lists CLI batches in HistoryDrawer and invokes undoBatch(batch_id) on click", async () => {
    const entries: BatchUndoEntry[] = [
      {
        batch_id: "batch-cli-001",
        source: "cli",
        summary: "批量安排周三上午时间块",
        undone_at: null,
        created_at: 1735100000000,
        updated_at: 1735100000000,
      },
      {
        batch_id: "batch-gui-002",
        source: "gui",
        summary: "移动 3 个任务到重要且紧急",
        undone_at: 1735100500000,
        created_at: 1735100200000,
        updated_at: 1735100500000,
      },
    ];

    mockApi.undoBatch.mockResolvedValue({
      batch_id: "batch-cli-001",
      source: "cli",
      summary: "批量安排周三上午时间块",
      restored_task_count: 3,
      restored_occurrence_count: 0,
      undone_at: 1735101000000,
    });
    mockApi.undoHistory.mockResolvedValue([
      { ...entries[0], undone_at: 1735101000000 },
      entries[1],
    ]);

    useAppStore.setState({
      historyDrawerOpen: true,
      historyTab: "undo",
      undoHistory: entries,
    });

    render(<HistoryDrawer />);

    expect(screen.getByText("批量安排周三上午时间块")).toBeTruthy();
    expect(screen.getByText("cli")).toBeTruthy();
    expect(screen.getByText("已撤销")).toBeTruthy();

    const row = screen.getByTestId("history-entry-batch-cli-001");
    const undoBtn = within(row).getByRole("button", { name: "撤销" });
    fireEvent.click(undoBtn);

    await waitFor(() => {
      expect(mockApi.undoBatch).toHaveBeenCalledWith("batch-cli-001");
    });
  });

  it("keeps surface and text contrast coherent when mist-light + system resolves to dark OS (and vice versa)", () => {
    const originalMatchMedia = window.matchMedia;
    const mockMatchMedia = (matchesDark: boolean) =>
      vi.fn().mockImplementation((query: string) => ({
        matches: query.includes("prefers-color-scheme: dark") ? matchesDark : false,
        media: query,
        onchange: null,
        addListener: vi.fn(),
        removeListener: vi.fn(),
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        dispatchEvent: vi.fn(),
      }));

    try {
      window.matchMedia = mockMatchMedia(true);
      applyCssTokensToRoot(
        {
          preset_id: "mist-light",
          color_mode: "system",
          accent_color: "#22c55e",
          corner_radius: "standard",
          font_scale: 1.2,
          density: "comfortable",
          visible_modules: {
            today: true,
            next_7_days: true,
            calendar: true,
            eisenhower: true,
            habits: true,
            pomodoro: true,
          },
        },
        DEFAULT_LOCAL_APPEARANCE,
      );

      const root = document.documentElement;
      expect(root.getAttribute("data-color-mode")).toBe("dark");
      expect(root.getAttribute("data-theme")).toBe("obsidian-dark");
      expect(root.getAttribute("data-preset-id")).toBe("mist-light");
      expect(root.style.getPropertyValue("--bg-surface-solid")).toBe("#0b0f17");
      expect(root.style.getPropertyValue("--text-primary")).toBe("#f8fafc");
      expect(root.style.getPropertyValue("--accent")).toBe("#22c55e");
      expect(root.style.getPropertyValue("--font-scale")).toBe("1.2");

      // Inverse clash: obsidian-dark paired with explicit light color_mode
      applyCssTokensToRoot(
        {
          preset_id: "obsidian-dark",
          color_mode: "light",
          accent_color: "#6366f1",
          corner_radius: "standard",
          font_scale: 1.0,
          density: "comfortable",
          visible_modules: {
            today: true,
            next_7_days: true,
            calendar: true,
            eisenhower: true,
            habits: true,
            pomodoro: true,
          },
        },
        DEFAULT_LOCAL_APPEARANCE,
      );
      expect(root.getAttribute("data-color-mode")).toBe("light");
      expect(root.getAttribute("data-theme")).toBe("mist-light");
      expect(root.style.getPropertyValue("--bg-surface-solid")).toBe("#f6f8fb");
      expect(root.style.getPropertyValue("--text-primary")).toBe("#0f172a");
      expect(root.style.getPropertyValue("--accent")).toBe("#6366f1");
    } finally {
      window.matchMedia = originalMatchMedia;
    }
  });

  it("loads TaskDetailDrawer subtasks independently of active view, restricts all-day reminders to fixed time, and handles deleted task state", async () => {
    const parent = makeTask({
      id: "parent-today",
      title: "年度复盘",
      is_all_day: true,
      start_date: "2026-12-25",
      reminders: [
        {
          id: "rem-1",
          task_id: "parent-today",
          offset_minutes: 0,
          fixed_time: "09:00",
          mode: "soft",
          created_at: 1735000000000,
          updated_at: 1735000000000,
          deleted_at: null,
        },
      ],
    });
    const subtaskOutsideToday = makeTask({
      id: "sub-future",
      parent_task_id: "parent-today",
      root_task_id: "parent-today",
      depth: 1,
      title: "整理数据附录",
      start_date: "2027-01-03",
    });

    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter.parent_task_id === "parent-today") {
        return [subtaskOutsideToday];
      }
      return [parent];
    });

    useAppStore.setState({
      activeView: { key: "today" },
      tasks: [parent],
      selectedTaskId: "parent-today",
      selectedTaskFallback: parent,
      selectedTaskSubtasks: [],
    });

    render(<TaskDetailDrawer />);

    // Expand Reminders and Subtasks collapsible sections
    fireEvent.click(screen.getByRole("button", { name: /提醒/ }));
    fireEvent.click(screen.getByRole("button", { name: /子任务/ }));

    // Important #1: All-day reminder locks selector to fixed time with hint
    expect(await screen.findByText("全天任务按固定时刻提醒")).toBeTruthy();
    const triggerSelect = screen.getByLabelText("提醒触发方式") as HTMLSelectElement;
    expect(triggerSelect.disabled).toBe(true);
    expect(triggerSelect.textContent).toContain("固定时刻");
    expect(triggerSelect.textContent).not.toContain("提前偏移");

    // Important #2: Subtask not in Today view is loaded via parent_task_id query
    await waitFor(() => {
      expect(mockApi.tasksList).toHaveBeenCalledWith(
        expect.objectContaining({
          parent_task_id: "parent-today",
          include_done: true,
          include_deleted: false,
        }),
      );
      expect(screen.getByText("整理数据附录")).toBeTruthy();
    });

    // Newly created subtask appears immediately even in Today view
    const newSub = makeTask({
      id: "sub-new",
      parent_task_id: "parent-today",
      title: "发邮件同步",
    });
    mockApi.taskCreate.mockResolvedValue(newSub);
    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter.parent_task_id === "parent-today") {
        return [subtaskOutsideToday, newSub];
      }
      return [parent];
    });

    const subInput = screen.getByPlaceholderText("+ 添加子任务...");
    fireEvent.change(subInput, { target: { value: "发邮件同步" } });
    fireEvent.submit(subInput.closest("form")!);

    await waitFor(() => {
      expect(screen.getByText("发邮件同步")).toBeTruthy();
    });

    // Important #3: Deleted parent disables subtask completion buttons
    act(() => {
      useAppStore.setState({
        tasks: [{ ...parent, status: "deleted", deleted_at: 1735100000000 }],
        selectedTaskFallback: { ...parent, status: "deleted", deleted_at: 1735100000000 },
      });
    });
    await waitFor(() => {
      const subBtn = screen.getByRole("button", { name: "完成子任务 整理数据附录" }) as HTMLButtonElement;
      expect(subBtn.disabled).toBe(true);
    });
  });

  it("ignores stale refreshAll responses after rapid view switching and records mutation errors safely", async () => {
    let resolveSlowInbox!: (tasks: Task[]) => void;
    const slowInboxPromise = new Promise<Task[]>((resolve) => {
      resolveSlowInbox = resolve;
    });
    const staleTask = makeTask({ id: "stale-inbox", title: "过期收件箱任务" });
    const freshTask = makeTask({ id: "fresh-today", title: "最新今日任务" });

    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter.view === "inbox") {
        return slowInboxPromise;
      }
      return [freshTask];
    });

    const first = useAppStore.getState().setActiveView({ key: "today", scope: { kind: "inbox" } });
    const second = useAppStore.getState().setActiveView({ key: "today" });
    await second;

    // Now resolve the stale earlier request AFTER the newer request completed
    resolveSlowInbox([staleTask]);
    await first;

    expect(useAppStore.getState().tasks.map((t) => t.id)).toEqual(["fresh-today"]);

    // Verify failing mutation records error without unhandled promise rejection
    mockApi.taskComplete.mockRejectedValue(new Error("数据库忙碌"));
    render(<TaskListView />);
    const checkBtn = screen.getByRole("button", { name: /完成任务 最新今日任务/ });
    fireEvent.click(checkBtn);

    await waitFor(() => {
      expect(useAppStore.getState().error).toBe("数据库忙碌");
    });
  });

  it("calls occurrenceComplete instead of taskComplete for recurring tasks and ignores overdue badge on active multi-day tasks", async () => {
    const recurring = makeTask({
      id: "rec-1",
      title: "每日站会",
      start_date: "2026-12-25",
      recurrence_rule_json: JSON.stringify({ type: "daily", interval: 1 }),
    });
    const activeMulti = makeTask({
      id: "multi-active",
      title: "跨天研发冲刺",
      start_date: "2026-12-23",
      end_date: "2026-12-27",
    });
    const pastMulti = makeTask({
      id: "multi-past",
      title: "过期跨天事项",
      start_date: "2026-12-20",
      end_date: "2026-12-24",
    });

    mockApi.occurrenceComplete.mockResolvedValue({
      task_id: "rec-1",
      occurrence_key: "2026-12-25",
      status: "done",
      completed_at: 1735100000000,
      already_completed: false,
      next_start_date: "2026-12-26",
      next_start_at: null,
      next_end_at: null,
    });
    mockApi.taskGet.mockResolvedValue(recurring);
    mockApi.tasksList.mockResolvedValue([recurring, activeMulti, pastMulti]);

    useAppStore.setState({
      activeView: { key: "today" },
      todayDate: "2026-12-25",
      tasks: [recurring, activeMulti, pastMulti],
    });

    render(<TaskListView />);

    // Active multi-day task (start < today <= end) must NOT be red overdue
    const activeBadge = within(screen.getByTestId("task-row-multi-active")).getByText(
      "2026-12-23 ~ 2026-12-27",
    );
    expect(activeBadge.style.color).not.toBe("rgb(239, 68, 68)");
    expect(activeBadge.style.color).not.toBe("#ef4444");

    // Past multi-day task (end < today) lives inside collapsed 已逾期 group and IS red overdue
    fireEvent.click(screen.getByRole("button", { name: /已逾期/ }));
    const pastRow = await screen.findByTestId("task-row-multi-past");
    const pastBadge = within(pastRow).getByText(
      "2026-12-20 ~ 2026-12-24",
    );
    expect(["rgb(239, 68, 68)", "#ef4444"]).toContain(pastBadge.style.color);

    // Checking recurring task invokes occurrenceComplete, NOT taskComplete
    const checkBtn = within(screen.getByTestId("task-row-rec-1")).getByRole("button", {
      name: /完成任务 每日站会/,
    });
    fireEvent.click(checkBtn);

    await waitFor(() => {
      expect(mockApi.occurrenceComplete).toHaveBeenCalledWith(
        "rec-1",
        null,
        null,
        "Asia/Shanghai",
      );
      expect(mockApi.taskComplete).not.toHaveBeenCalled();
    });
  });

  it("clears stale deleted selectedTaskFallback when restoring a task from Trash", async () => {
    const deletedTask = makeTask({
      id: "trash-1",
      title: "误删任务",
      status: "deleted",
      deleted_at: 1735100000000,
    });
    mockApi.taskRestore.mockResolvedValue(undefined);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue({ ...deletedTask, status: "todo", deleted_at: null });

    useAppStore.setState({
      historyDrawerOpen: true,
      historyTab: "trash",
      tasks: [deletedTask],
      selectedTaskId: "trash-1",
      selectedTaskFallback: deletedTask,
      selectedTaskSubtasks: [],
    });

    await useAppStore.getState().restoreTask("trash-1");

    expect(mockApi.taskRestore).toHaveBeenCalledWith("trash-1");
    expect(useAppStore.getState().selectedTaskId).toBeNull();
    expect(useAppStore.getState().selectedTaskFallback).toBeNull();
    expect(useAppStore.getState().dataVersion).toBeGreaterThan(0);
  });

  it("shifts end_date and timed timestamps preserving local wall-clock time on start_date change and clears all 4 when emptied", async () => {
    const startAt = new Date(2026, 11, 25, 9, 30, 0, 0).getTime();
    const endAt = new Date(2026, 11, 26, 11, 15, 0, 0).getTime();
    const timedTask = makeTask({
      id: "timed-1",
      title: "跨天研讨",
      is_all_day: false,
      start_date: "2026-12-25",
      end_date: "2026-12-26",
      start_at: startAt,
      end_at: endAt,
    });

    mockApi.taskUpdate.mockImplementation(async (_id, patch) => ({
      ...timedTask,
      ...patch,
    }));
    mockApi.tasksList.mockResolvedValue([timedTask]);

    useAppStore.setState({
      activeView: { key: "today" },
      tasks: [timedTask],
      selectedTaskId: "timed-1",
      selectedTaskFallback: timedTask,
      selectedTaskSubtasks: [],
    });

    render(<TaskDetailDrawer />);

    const startDateInput = screen.getByLabelText("开始日期") as HTMLInputElement;
    fireEvent.change(startDateInput, { target: { value: "2026-12-28" } });

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("timed-1", {
        start_date: "2026-12-28",
        end_date: "2026-12-29",
        start_at: new Date(2026, 11, 28, 9, 30, 0, 0).getTime(),
        end_at: new Date(2026, 11, 29, 11, 15, 0, 0).getTime(),
      });
    });

    mockApi.taskUpdate.mockClear();
    fireEvent.change(startDateInput, { target: { value: "" } });

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("timed-1", {
        start_date: null,
        end_date: null,
        start_at: null,
        end_at: null,
      });
    });
  });

  it("clicking priority badge opens switcher popover and updates task priority on click", async () => {
    const task = makeTask({
      id: "prio-1",
      title: "整理优先级",
      priority: "none",
    });

    mockApi.taskUpdate.mockResolvedValue({ ...task, priority: "high" });
    mockApi.tasksList.mockResolvedValue([{ ...task, priority: "high" }]);

    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "inbox" } },
      tasks: [task],
      selectedTaskId: null,
    });

    render(<TaskListView />);

    const row = screen.getByTestId("task-row-prio-1");
    const trigger = within(row).getByRole("button", { name: /^优先级：/ });
    fireEvent.click(trigger);

    const popover = screen.getByRole("group", { name: "选择优先级" });
    expect(within(popover).getByRole("button", { name: "无" })).toBeTruthy();
    expect(within(popover).getByRole("button", { name: "低" })).toBeTruthy();
    expect(within(popover).getByRole("button", { name: "中" })).toBeTruthy();
    expect(within(popover).getByRole("button", { name: "高" })).toBeTruthy();
    expect(useAppStore.getState().selectedTaskId).toBeNull();

    // Escape dismisses without updating
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: "选择优先级" })).toBeNull();
    });
    expect(mockApi.taskUpdate).not.toHaveBeenCalled();

    // Re-open and pick "高"
    fireEvent.click(trigger);
    const reopened = screen.getByRole("group", { name: "选择优先级" });
    fireEvent.click(within(reopened).getByRole("button", { name: "高" }));

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("prio-1", { priority: "high" });
      expect(screen.queryByRole("group", { name: "选择优先级" })).toBeNull();
    });
    expect(useAppStore.getState().selectedTaskId).toBeNull();
  });

  it("sidebar groups inbox today and next7 in one expandable slot and task header switches between them", async () => {
    mockApi.tasksList.mockResolvedValue([]);

    useAppStore.setState({
      activeView: { key: "today" },
      todayDate: "2026-12-25",
    });

    render(
      <div className="flex">
        <Sidebar />
        <TaskListView />
      </div>,
    );

    const sidebar = screen.getByTestId("app-sidebar");
    expect(sidebar.getAttribute("data-sidebar-mode")).toBe("expanded");

    // Sidebar mode controls moved into Settings -> Appearance (022a5f8); verify Sidebar renders each mode
    expect(within(sidebar).queryByRole("button", { name: "收缩侧边栏" })).toBeNull();
    await act(async () => {
      useThemeStore.setState({
        localAppearance: { ...DEFAULT_LOCAL_APPEARANCE, sidebar_mode: "collapsed" },
      });
    });
    expect(screen.getByTestId("app-sidebar").getAttribute("data-sidebar-mode")).toBe("collapsed");
    await act(async () => {
      useThemeStore.setState({
        localAppearance: { ...DEFAULT_LOCAL_APPEARANCE, sidebar_mode: "capsule" },
      });
    });
    expect(screen.getByTestId("app-sidebar").getAttribute("data-sidebar-mode")).toBe("capsule");
    await act(async () => {
      useThemeStore.setState({
        localAppearance: { ...DEFAULT_LOCAL_APPEARANCE, sidebar_mode: "expanded" },
      });
    });
    expect(screen.getByTestId("app-sidebar").getAttribute("data-sidebar-mode")).toBe("expanded");

    // Task header segmented switcher tabs
    const scopeTabs = screen.getByRole("tablist", { name: "任务范围切换" });
    fireEvent.click(within(scopeTabs).getByRole("tab", { name: "7天" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "next7" },
        displayMode: "list",
      });
      expect(mockApi.tasksList).toHaveBeenCalledWith(
        expect.objectContaining({
          view: { next7_days: { from_date: getLocalDateString() } },
        }),
      );
    });

    fireEvent.click(within(scopeTabs).getByRole("tab", { name: "收集箱" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "inbox" },
        displayMode: "list",
      });
      expect(mockApi.tasksList).toHaveBeenCalledWith(
        expect.objectContaining({ view: "inbox" }),
      );
    });
  });

  it("tag popover and clicking a tag chip filters tasks by tag and quick-add inherits active tag", async () => {
    const workTask = makeTask({
      id: "work-1",
      title: "季度总结",
      tags: ["工作"],
    });
    const createdTask = makeTask({
      id: "work-2",
      title: "准备周会",
      tags: ["工作"],
    });

    mockApi.tagsList.mockResolvedValue([
      { name: "工作", color: null, task_count: 2 },
      { name: "读书", color: "#10b981", task_count: 1 },
    ]);
    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter.tag === "工作") return [workTask];
      if (filter.tag === "读书") return [];
      return [workTask];
    });
    mockApi.taskCreate.mockResolvedValue(createdTask);

    useAppStore.setState({
      activeView: { key: "today" },
      tasks: [workTask],
      tags: [
        { name: "工作", color: null, task_count: 2 },
        { name: "读书", color: "#10b981", task_count: 1 },
      ],
      selectedTaskId: null,
    });

    render(
      <div className="flex">
        <Sidebar />
        <TaskListView />
      </div>,
    );

    // Open 标签 popover to inspect tags and counts
    fireEvent.click(screen.getByRole("button", { name: /标签/ }));
    const tagDialog = await screen.findByRole("dialog", { name: "按标签筛选" });
    expect(within(tagDialog).getByText("#工作")).toBeTruthy();
    expect(within(tagDialog).getByText("2")).toBeTruthy();
    expect(within(tagDialog).getByText("#读书")).toBeTruthy();
    expect(within(tagDialog).getByText("1")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /标签/ }));

    // Clicking tag chip on a task row filters without selecting task
    const row = screen.getByTestId("task-row-work-1");
    fireEvent.click(within(row).getByRole("button", { name: "#工作" }));

    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "tag", tag: "工作" },
        displayMode: "list",
      });
      expect(mockApi.tasksList).toHaveBeenCalledWith(
        expect.objectContaining({ tag: "工作" }),
      );
    });
    expect(useAppStore.getState().selectedTaskId).toBeNull();
    expect(screen.getByRole("heading", { name: "#工作" })).toBeTruthy();

    // Quick-add inside tag view inherits active tag
    const input = screen.getByPlaceholderText(/添加任务/);
    fireEvent.change(input, { target: { value: "准备周会" } });
    fireEvent.submit(input.closest("form")!);

    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "准备周会",
          tags: ["工作"],
        }),
      );
    });

    // Clear filter button returns to Today
    fireEvent.click(screen.getByRole("button", { name: "清除筛选" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "today" },
        displayMode: "list",
      });
    });

    // Tag popover navigates to #读书
    fireEvent.click(screen.getByRole("button", { name: /标签/ }));
    const reopened = await screen.findByRole("dialog", { name: "按标签筛选" });
    fireEvent.click(within(reopened).getByRole("button", { name: /#读书/ }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "tag", tag: "读书" },
        displayMode: "list",
      });
      expect(mockApi.tasksList).toHaveBeenCalledWith(
        expect.objectContaining({ tag: "读书" }),
      );
    });
  });

  it("allows adding a subtask directly inline on a main task row in TaskListView", async () => {
    const parent = makeTask({
      id: "inline-parent",
      title: "季度发布",
      list_id: "list-work",
      recurrence_rule_json: JSON.stringify({
        type: "weekly",
        interval: 1,
        weekdays: [1, 3],
      }),
    });
    const existingChild = makeTask({
      id: "inline-child-0",
      parent_task_id: "inline-parent",
      root_task_id: "inline-parent",
      depth: 1,
      list_id: "list-work",
      title: "写变更日志",
    });
    const createdChild = makeTask({
      id: "inline-child-1",
      parent_task_id: "inline-parent",
      root_task_id: "inline-parent",
      depth: 1,
      list_id: "list-work",
      title: "准备回滚预案",
    });

    mockApi.taskCreate.mockResolvedValue(createdChild);
    mockApi.tasksList.mockResolvedValue([parent, existingChild, createdChild]);

    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "inbox" } },
      tasks: [parent, existingChild],
    });

    render(<TaskListView />);

    const parentRow = screen.getByTestId("task-row-inline-parent");
    // Recurring badge shows concise summary instead of generic "重复"
    expect(parentRow.textContent).toContain("每周一、三");
    expect(parentRow.textContent).not.toContain("重复");

    // Collapse parent so we verify inline subtask creation auto-expands it
    fireEvent.click(
      within(parentRow).getByRole("button", { name: "收起子任务 季度发布" }),
    );
    await waitFor(() => {
      expect(screen.queryByTestId("task-row-inline-child-0")).toBeNull();
    });

    // Open inline composer, Escape cancels cleanly
    const addSubBtn = within(parentRow).getByRole("button", {
      name: "添加子任务 季度发布",
    });
    fireEvent.click(addSubBtn);
    const inputToCancel = await screen.findByPlaceholderText(/添加子任务/);
    fireEvent.keyDown(inputToCancel, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByPlaceholderText(/添加子任务/)).toBeNull();
    });
    expect(mockApi.taskCreate).not.toHaveBeenCalled();

    // Re-open, type subtask title, and submit
    fireEvent.click(addSubBtn);
    const inlineInput = await screen.findByPlaceholderText(/添加子任务/);
    fireEvent.change(inlineInput, { target: { value: "准备回滚预案" } });
    fireEvent.submit(inlineInput.closest("form")!);

    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "准备回滚预案",
          parent_task_id: "inline-parent",
          list_id: "list-work",
          is_all_day: true,
        }),
      );
      expect(screen.getByTestId("task-row-inline-child-0")).toBeTruthy();
      expect(screen.getByTestId("task-row-inline-child-1")).toBeTruthy();
    });
  });

  it("TaskDetailDrawer merges subtasks and Markdown notes into one unified section supporting interactive checklists and inline subtask creation", async () => {
    const parent = makeTask({
      id: "uni-parent",
      title: "产品评审",
      list_id: "list-product",
      notes_md: "- [ ] 准备演示文稿\n- [x] 发送会议邀请\n普通说明",
    });
    const existingSub = makeTask({
      id: "uni-sub-1",
      parent_task_id: "uni-parent",
      root_task_id: "uni-parent",
      depth: 1,
      list_id: "list-product",
      title: "整理数据附录",
      status: "done",
    });
    const promotedSub = makeTask({
      id: "uni-sub-2",
      parent_task_id: "uni-parent",
      root_task_id: "uni-parent",
      depth: 1,
      list_id: "list-product",
      title: "准备演示文稿",
    });

    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter.parent_task_id === "uni-parent") {
        return [existingSub];
      }
      return [parent];
    });
    mockApi.taskCreate.mockResolvedValue(promotedSub);
    mockApi.taskUpdate.mockImplementation(async (_id, patch) => ({
      ...parent,
      ...patch,
      updated_at: 1735000010000,
    }));

    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "inbox" } },
      tasks: [parent],
      selectedTaskId: "uni-parent",
      selectedTaskFallback: parent,
      selectedTaskSubtasks: [existingSub],
    });

    render(<TaskDetailDrawer />);

    // Notes and Subtasks are collapsed by default with summary badges visible
    const subtasksToggle = screen.getByRole("button", { name: /子任务/ });
    const notesToggle = screen.getByRole("button", { name: /备注/ });
    expect(subtasksToggle.getAttribute("data-section-id")).toBe("task-detail-subtasks");
    expect(notesToggle.getAttribute("data-section-id")).toBe("task-detail-notes");
    expect(subtasksToggle.textContent).toContain("1/1");
    expect(screen.queryByText("Markdown 备注")).toBeNull();

    // Expand both sections
    fireEvent.click(subtasksToggle);
    fireEvent.click(notesToggle);

    const subInput = await screen.findByPlaceholderText("+ 添加子任务...");
    expect(subInput).toBeTruthy();

    // Promote unchecked Markdown - [ ] items to real subtasks
    const promoteBtn = await screen.findByRole("button", {
      name: /将 Markdown 待办转为子任务/,
    });
    fireEvent.click(promoteBtn);

    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "准备演示文稿",
          parent_task_id: "uni-parent",
          list_id: "list-product",
          is_all_day: true,
        }),
      );
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("uni-parent", {
        notes_md: "- [x] 发送会议邀请\n普通说明",
      });
    });

    // Switch to preview mode and toggle an interactive checklist item
    mockApi.taskUpdate.mockClear();
    const notesWithTodo = "- [ ] 确认会议纪要\n- [x] 发送会议邀请\n普通说明";
    act(() => {
      useAppStore.setState({
        tasks: [{ ...parent, notes_md: notesWithTodo, updated_at: 1735000020000 }],
        selectedTaskFallback: {
          ...parent,
          notes_md: notesWithTodo,
          updated_at: 1735000020000,
        },
      });
    });

    fireEvent.click(screen.getByRole("button", { name: "预览" }));
    const todoCheckbox = screen.getByRole("checkbox", {
      name: "确认会议纪要",
    }) as HTMLInputElement;
    expect(todoCheckbox.checked).toBe(false);
    expect(todoCheckbox.readOnly).toBe(false);

    fireEvent.click(todoCheckbox);
    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("uni-parent", {
        notes_md: "- [x] 确认会议纪要\n- [x] 发送会议邀请\n普通说明",
      });
    });
  });

  it("CustomRecurrencePicker opens custom builder without preset wall and applies custom weekly/lunar/after-completion rules", async () => {
    let currentTask = makeTask({
      id: "rec-builder-1",
      title: "定期回顾",
      start_date: "2026-12-25",
      recurrence_rule_json: null,
    });

    mockApi.taskUpdate.mockImplementation(async (_id, patch) => {
      currentTask = {
        ...currentTask,
        ...patch,
        updated_at: currentTask.updated_at + 1000,
      };
      return currentTask;
    });
    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter.parent_task_id === "rec-builder-1") return [];
      return [currentTask];
    });

    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "inbox" } },
      tasks: [currentTask],
      selectedTaskId: "rec-builder-1",
      selectedTaskFallback: currentTask,
      selectedTaskSubtasks: [],
    });

    render(<TaskDetailDrawer />);

    // No 10-option preset <select> dropdown wall
    expect(screen.queryByRole("option", { name: "农历每年" })).toBeNull();
    expect(screen.queryByRole("option", { name: "中国法定工作日" })).toBeNull();

    // Open popover
    const trigger = screen.getByRole("button", { name: /重复规则|设置重复规则/ });
    expect(trigger.textContent).toContain("不重复");
    fireEvent.click(trigger);

    const dialog = await screen.findByRole("dialog", { name: "自定义重复" });
    expect(dialog).toBeTruthy();

    // Escape closes ONLY the popover, NOT the TaskDetailDrawer behind it
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "自定义重复" })).toBeNull();
    });
    expect(useAppStore.getState().selectedTaskId).toBe("rec-builder-1");
    expect(screen.getByTestId("task-detail-drawer")).toBeTruthy();

    // 1. Custom weekly rule: every 2 weeks on Wed + Fri (anchor 2026-12-25 is Friday = 5)
    fireEvent.click(trigger);
    const weeklyDialog = await screen.findByRole("dialog", { name: "自定义重复" });
    fireEvent.click(within(weeklyDialog).getByRole("button", { name: "周" }));
    fireEvent.change(within(weeklyDialog).getByLabelText("重复间隔"), {
      target: { value: "2" },
    });
    fireEvent.click(within(weeklyDialog).getByRole("button", { name: "周三" }));
    fireEvent.click(within(weeklyDialog).getByRole("button", { name: "应用" }));

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("rec-builder-1", {
        recurrence_rule_json: JSON.stringify({
          type: "weekly",
          interval: 2,
          weekdays: [3, 5],
        }),
      });
    });
    expect(trigger.textContent).toContain("每2周 三、五");

    // 2. Lunar yearly rule
    mockApi.taskUpdate.mockClear();
    fireEvent.click(trigger);
    const lunarDialog = await screen.findByRole("dialog", { name: "自定义重复" });
    fireEvent.click(within(lunarDialog).getByRole("button", { name: "农历年" }));
    fireEvent.change(within(lunarDialog).getByLabelText("农历月"), {
      target: { value: "8" },
    });
    fireEvent.change(within(lunarDialog).getByLabelText("农历日"), {
      target: { value: "15" },
    });
    fireEvent.click(within(lunarDialog).getByLabelText("闰月重复"));
    fireEvent.click(within(lunarDialog).getByRole("button", { name: "应用" }));

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("rec-builder-1", {
        recurrence_rule_json: JSON.stringify({
          type: "lunar_yearly",
          month: 8,
          day: 15,
          repeat_leap_month: true,
          clamp_short_month: true,
        }),
      });
    });
    expect(trigger.textContent).toContain("农历每年8月15日");

    // 3. After-completion rule
    mockApi.taskUpdate.mockClear();
    fireEvent.click(trigger);
    const afterDialog = await screen.findByRole("dialog", { name: "自定义重复" });
    fireEvent.click(within(afterDialog).getByRole("button", { name: "完成后" }));
    fireEvent.change(within(afterDialog).getByLabelText("重复间隔"), {
      target: { value: "5" },
    });
    fireEvent.click(within(afterDialog).getByRole("button", { name: "应用" }));

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("rec-builder-1", {
        recurrence_rule_json: JSON.stringify({
          type: "after_completion",
          interval_days: 5,
        }),
      });
    });
    expect(trigger.textContent).toContain("完成后5天");

    // 4. Clear back to 不重复
    mockApi.taskUpdate.mockClear();
    fireEvent.click(screen.getByRole("button", { name: "清除重复规则" }));
    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("rec-builder-1", {
        recurrence_rule_json: null,
      });
    });
    expect(trigger.textContent).toContain("不重复");
  });

  it("switches tasks cleanly by resetting CustomRecurrencePicker and guards Markdown todo promotion against blur/refresh races", async () => {
    const taskA = makeTask({
      id: "race-a",
      title: "任务 A",
      start_date: "2026-12-25",
      notes_md: "- [ ] 子项1\n- [ ] 子项2\n保留说明",
      updated_at: 1000,
    });
    const taskB = makeTask({
      id: "race-b",
      title: "任务 B",
      start_date: "2026-12-26",
      notes_md: "另一任务备注",
      updated_at: 1000,
    });

    let resolveCreate!: (task: Task) => void;
    mockApi.taskCreate.mockImplementation(
      () =>
        new Promise<Task>((resolve) => {
          resolveCreate = resolve;
        }),
    );
    mockApi.taskUpdate.mockImplementation(async (id, patch) => ({
      ...(id === "race-a" ? taskA : taskB),
      ...patch,
      updated_at: 3000,
    }));
    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter.parent_task_id) return [];
      return [taskA, taskB];
    });

    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "inbox" } },
      tasks: [taskA, taskB],
      selectedTaskId: "race-a",
      selectedTaskFallback: taskA,
      selectedTaskSubtasks: [],
    });

    render(<TaskDetailDrawer />);

    // Open CustomRecurrencePicker on task A, then switch to task B -> popover closes cleanly
    fireEvent.click(screen.getByRole("button", { name: /重复规则|设置重复规则/ }));
    expect(await screen.findByRole("dialog", { name: "自定义重复" })).toBeTruthy();

    act(() => {
      useAppStore.setState({
        selectedTaskId: "race-b",
        selectedTaskFallback: taskB,
      });
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "自定义重复" })).toBeNull();
    });

    // Switch back to task A and promote Markdown todos while updated_at changes & blur fires mid-loop
    act(() => {
      useAppStore.setState({
        selectedTaskId: "race-a",
        selectedTaskFallback: taskA,
      });
    });
    fireEvent.click(screen.getByRole("button", { name: /备注/ }));
    const notesBox = (await screen.findByPlaceholderText(/支持标题、列表/)) as HTMLTextAreaElement;
    expect(notesBox.value).toBe(taskA.notes_md);

    fireEvent.click(screen.getByRole("button", { name: /将 Markdown 待办转为子任务/ }));
    // Simulate concurrent refresh bumping updated_at & textarea blur during promotion
    act(() => {
      useAppStore.setState({
        tasks: [{ ...taskA, updated_at: 2000, notes_md: "- [ ] 子项1\n- [ ] 子项2\n保留说明" }, taskB],
        selectedTaskFallback: { ...taskA, updated_at: 2000 },
      });
    });
    fireEvent.blur(notesBox);
    expect(mockApi.taskUpdate).not.toHaveBeenCalled();

    // Resolve first createTask and second createTask
    resolveCreate(makeTask({ id: "sub-1", parent_task_id: "race-a", title: "子项1" }));
    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalledTimes(2);
    });
    resolveCreate(makeTask({ id: "sub-2", parent_task_id: "race-a", title: "子项2" }));

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("race-a", {
        notes_md: "保留说明",
      });
    });
    expect(notesBox.value).toBe("保留说明");
  });

  it("renders PriorityPicker popover in document.body portal and flips upward near bottom viewport edge", async () => {
    const task = makeTask({
      id: "portal-prio",
      title: "底部任务",
      priority: "low",
    });
    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "inbox" } },
      tasks: [task],
    });

    const originalRect = Element.prototype.getBoundingClientRect;
    Element.prototype.getBoundingClientRect = function () {
      if (this.getAttribute("aria-haspopup") === "true") {
        return {
          x: 860,
          y: 730,
          left: 860,
          right: 940,
          top: 730,
          bottom: 758,
          width: 80,
          height: 28,
          toJSON: () => ({}),
        } as DOMRect;
      }
      return originalRect.call(this);
    };

    try {
      render(
        <div className="overflow-hidden" data-testid="clipped-wrap">
          <TaskListView />
        </div>,
      );

      const trigger = screen.getByRole("button", { name: /^优先级：低/ });
      fireEvent.click(trigger);

      const popover = await screen.findByRole("group", { name: "选择优先级" });
      expect(screen.getByTestId("clipped-wrap").contains(popover)).toBe(false);
      expect(popover.parentElement).toBe(document.body);
      expect(popover.getAttribute("data-side")).toBe("top");
    } finally {
      Element.prototype.getBoundingClientRect = originalRect;
    }
  });
});
