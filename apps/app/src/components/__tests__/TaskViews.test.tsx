import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

const mockApi = vi.hoisted(() => ({
  listsAll: vi.fn(),
  listCreate: vi.fn(),
  listUpdate: vi.fn(),
  listDelete: vi.fn(),
  tasksList: vi.fn(),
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
import { useAppStore } from "../../stores/appStore";
import { Sidebar } from "../Sidebar";
import { TaskListView } from "../TaskListView";
import { EisenhowerView } from "../EisenhowerView";
import { UndoHistoryDrawer } from "../UndoHistoryDrawer";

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
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.removeAttribute("style");

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tasksList.mockResolvedValue([]);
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
      activeView: { key: "inbox" },
      tasks: [],
      folders: [],
      lists: [],
      eisenhowerItems: [],
      undoHistory: [],
      selectedTaskId: null,
      undoDrawerOpen: false,
      settingsDrawerOpen: false,
      todayDate: "2026-12-25",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("applies obsidian-dark preset and custom accent #6366f1 to :root CSS vars and hides disabled modules in Sidebar", async () => {
    await useThemeStore.getState().applyPreset("obsidian-dark");
    await useThemeStore.getState().updateTheme({
      accent_color: "#6366f1",
      visible_modules: {
        today: true,
        next_7_days: true,
        calendar: true,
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

    expect(screen.getByText("收集箱")).toBeTruthy();
    expect(screen.getByText("今天")).toBeTruthy();
    expect(screen.getByText("最近7天")).toBeTruthy();
    expect(screen.getByText("日历")).toBeTruthy();
    expect(screen.queryByText("四象限")).toBeNull();
    expect(screen.queryByText("习惯")).toBeNull();
    expect(screen.queryByText("番茄专注")).toBeNull();
  });

  it("renders nested subtasks under their parent with independent due-date badges and invokes taskComplete on check", async () => {
    const parent = makeTask({
      id: "parent-1",
      title: "发布 M1 版本",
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
      activeView: { key: "inbox" },
      tasks: [parent, child, grandchild],
    });

    render(<TaskListView />);

    const parentNode = screen.getByTestId("task-row-parent-1");
    const childNode = screen.getByTestId("task-row-child-1");
    const grandchildNode = screen.getByTestId("task-row-grandchild-1");

    expect(parentNode.textContent).toContain("发布 M1 版本");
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
      activeView: { key: "eisenhower" },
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

  it("lists CLI batches in UndoHistoryDrawer and invokes undoBatch(batch_id) on click", async () => {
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
      undoDrawerOpen: true,
      undoHistory: entries,
    });

    render(<UndoHistoryDrawer />);

    expect(screen.getByText("批量安排周三上午时间块")).toBeTruthy();
    expect(screen.getByText("CLI")).toBeTruthy();
    expect(screen.getByText("已撤销")).toBeTruthy();

    const row = screen.getByTestId("undo-entry-batch-cli-001");
    const undoBtn = within(row).getByRole("button", { name: "撤销" });
    fireEvent.click(undoBtn);

    await waitFor(() => {
      expect(mockApi.undoBatch).toHaveBeenCalledWith("batch-cli-001");
    });
  });
});
