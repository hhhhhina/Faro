import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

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
  focusRuntimeGet: vi.fn(),
  focusRuntimeSync: vi.fn(),
  undoHistory: vi.fn(),
  undoBatch: vi.fn(),
  themeGet: vi.fn(),
  themeSave: vi.fn(),
  themeExportJson: vi.fn(),
  themeImportJson: vi.fn(),
  localAppearanceGet: vi.fn(),
  localAppearanceSave: vi.fn(),
  widgetListState: vi.fn(),
  widgetToggle: vi.fn(),
  widgetSetLocked: vi.fn(),
  widgetSaveGeometry: vi.fn(),
  autostartGet: vi.fn(),
  autostartSet: vi.fn(),
  deviceReminderPolicyGet: vi.fn(),
  deviceReminderPolicySet: vi.fn(),
  reminderTest: vi.fn(),
  syncStatus: vi.fn(),
}));

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    hasTauriRuntime: () => false,
    onDataChanged: vi.fn(async () => () => {}),
    onFocusSync: vi.fn(async () => () => {}),
    onWidgetStyleChanged: vi.fn(async () => () => {}),
    windowControls: {
      minimize: vi.fn(async () => {}),
      toggleMaximize: vi.fn(async () => {}),
      close: vi.fn(async () => {}),
    },
  };
});

import { App } from "../../App";
import { useAppStore } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { AmbientBackdrop } from "../AmbientBackdrop";
import { DeskCalendarCard } from "../DeskCalendarCard";
import { SettingsAppearanceModal } from "../SettingsAppearanceModal";
import { TaskListView } from "../TaskListView";

describe("Cloudy liquid glass design, desk-calendar flip motion & HyperOS 4 responsive shell", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.removeAttribute("data-glass-style");
    document.documentElement.removeAttribute("data-ambient-mode");
    document.documentElement.removeAttribute("style");

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.eisenhowerList.mockResolvedValue([]);
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [],
      all_day_items: [],
      focus_sessions: [],
      habit_strips: {},
    });
    mockApi.habitsStatus.mockResolvedValue([]);
    mockApi.focusStats.mockResolvedValue({
      session_count: 0,
      total_duration_sec: 0,
      countdown_duration_sec: 0,
      countup_duration_sec: 0,
      by_task: [],
    });
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.themeGet.mockResolvedValue({
      ...DEFAULT_THEME_CONFIG,
      glass_style: "liquid",
      ambient_mode: "silk",
    });
    mockApi.themeSave.mockImplementation(async (cfg) => cfg);
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);

    useFocusStore.getState().reset();
    useThemeStore.setState({
      theme: {
        ...DEFAULT_THEME_CONFIG,
        color_mode: "light",
        visible_modules: { ...DEFAULT_THEME_CONFIG.visible_modules },
      },
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE },
      loaded: true,
      loading: false,
      error: null,
    });
    useAppStore.setState({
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
      todayDate: "2026-12-29",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("AmbientBackdrop renders silk, aurora, dots, and minimal modes cleanly with zero canvas/WebGL", () => {
    const { container, rerender } = render(<AmbientBackdrop mode="silk" />);
    const silk = screen.getByTestId("ambient-backdrop");
    expect(silk.getAttribute("data-ambient-mode")).toBe("silk");
    expect(silk.children.length).toBe(3);
    expect(container.querySelector("canvas")).toBeNull();

    rerender(<AmbientBackdrop mode="aurora" />);
    const aurora = screen.getByTestId("ambient-backdrop");
    expect(aurora.getAttribute("data-ambient-mode")).toBe("aurora");
    expect(aurora.children.length).toBe(2);
    expect(container.querySelector("canvas")).toBeNull();

    rerender(<AmbientBackdrop mode="dots" />);
    const dots = screen.getByTestId("ambient-backdrop");
    expect(dots.getAttribute("data-ambient-mode")).toBe("dots");
    expect(dots.children.length).toBe(2);
    expect(container.querySelector("canvas")).toBeNull();

    rerender(<AmbientBackdrop mode="minimal" />);
    const minimal = screen.getByTestId("ambient-backdrop");
    expect(minimal.getAttribute("data-ambient-mode")).toBe("minimal");
    expect(minimal.children.length).toBe(0);
    expect(container.querySelector("canvas")).toBeNull();
  });

  it("DeskCalendarCard displays today date, completion progress, and flips forward/backward with reset to today", async () => {
    const onOpenCalendar = vi.fn();
    render(
      <DeskCalendarCard
        todayDate="2026-12-29"
        completedCount={3}
        totalCount={5}
        onOpenCalendar={onOpenCalendar}
      />,
    );

    const card = screen.getByTestId("desk-calendar-card");
    expect(card.getAttribute("data-view-date")).toBe("2026-12-29");
    expect(card.textContent).toContain("29");
    expect(card.textContent).toContain("12月");
    expect(card.textContent).toContain("已完成");
    expect(card.textContent).not.toContain("今日已完成");
    expect(card.textContent).toContain("3 / 5");
    expect(screen.queryByRole("button", { name: "回今天" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "翻到后一天" }));
    await waitFor(() => {
      const updated = screen.getByTestId("desk-calendar-card");
      expect(updated.getAttribute("data-view-date")).toBe("2026-12-30");
      expect(updated.textContent).toContain("30");
      expect(updated.textContent).toContain("今日已完成");
    });

    fireEvent.click(screen.getByRole("button", { name: "查看日程" }));
    expect(onOpenCalendar).toHaveBeenCalledWith("2026-12-30", "day");

    const resetBtn = screen.getByRole("button", { name: "回今天" });
    fireEvent.click(resetBtn);
    await waitFor(() => {
      expect(screen.getByTestId("desk-calendar-card").getAttribute("data-view-date")).toBe(
        "2026-12-29",
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "翻到前一天" }));
    await waitFor(() => {
      expect(screen.getByTestId("desk-calendar-card").getAttribute("data-view-date")).toBe(
        "2026-12-28",
      );
    });
  });

  it("TaskListView wires todayCompletedCount and flipped DeskCalendarCard dateStr into calendar activeView", async () => {
    const todoTask = {
      id: "todo-1",
      parent_task_id: null,
      root_task_id: null,
      depth: 0,
      list_id: null,
      title: "待完成事项",
      notes_md: "",
      priority: "none" as const,
      status: "todo" as const,
      quadrant_override: null,
      is_all_day: true,
      start_date: "2026-12-29",
      end_date: "2026-12-29",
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
    };
    useAppStore.setState({
      activeView: { key: "today" },
      todayDate: "2026-12-29",
      tasks: [todoTask],
      todayCompletedCount: 2,
    });

    render(<TaskListView />);
    const card = screen.getByTestId("desk-calendar-card");
    expect(card.textContent).toContain("2 / 3");

    fireEvent.click(screen.getByRole("button", { name: "翻到后一天" }));
    await waitFor(() => {
      expect(screen.getByTestId("desk-calendar-card").getAttribute("data-view-date")).toBe(
        "2026-12-30",
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "查看日程" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "calendar",
        initialDate: "2026-12-30",
        initialMode: "day",
      });
    });
  });

  it("SettingsAppearanceModal toggles Cloudy glass_style (液态玻璃/柔和毛玻璃), 4-mode ambient_mode (丝绸流光/极光纱幕/静谧点阵/极简纯色), sidebar_mode, and omits 精选预设 & 柔和微光", async () => {
    useAppStore.setState({ settingsDrawerOpen: true });
    render(<SettingsAppearanceModal />);

    expect(screen.queryByText("精选预设")).toBeNull();
    expect(screen.queryByText("柔和微光")).toBeNull();
    expect(screen.getByText("玻璃质感")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "柔和毛玻璃" }));
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-glass-style")).toBe("frosted");
      expect(mockApi.themeSave).toHaveBeenCalledWith(
        expect.objectContaining({ glass_style: "frosted" }),
      );
    });

    // Expand Advanced appearance section for ambient_mode & sidebar_mode
    fireEvent.click(screen.getByRole("button", { name: /高级外观设置/ }));

    fireEvent.change(await screen.findByLabelText("动态氛围背景"), {
      target: { value: "aurora" },
    });
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-ambient-mode")).toBe("aurora");
      expect(mockApi.themeSave).toHaveBeenCalledWith(
        expect.objectContaining({ ambient_mode: "aurora" }),
      );
    });

    fireEvent.change(screen.getByLabelText("动态氛围背景"), {
      target: { value: "dots" },
    });
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-ambient-mode")).toBe("dots");
      expect(mockApi.themeSave).toHaveBeenCalledWith(
        expect.objectContaining({ ambient_mode: "dots" }),
      );
    });

    fireEvent.change(screen.getByLabelText("动态氛围背景"), {
      target: { value: "minimal" },
    });
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-ambient-mode")).toBe("minimal");
      expect(mockApi.themeSave).toHaveBeenCalledWith(
        expect.objectContaining({ ambient_mode: "minimal" }),
      );
    });

    fireEvent.change(screen.getByRole("combobox", { name: "侧边栏形态" }), {
      target: { value: "capsule" },
    });
    await waitFor(() => {
      expect(mockApi.localAppearanceSave).toHaveBeenCalledWith(
        expect.objectContaining({ sidebar_mode: "capsule" }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "液态玻璃" }));
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-glass-style")).toBe("liquid");
    });

    fireEvent.change(screen.getByLabelText("动态氛围背景"), {
      target: { value: "silk" },
    });
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-ambient-mode")).toBe("silk");
    });
  });

  it("App renders responsive mobile bottom navigation bar with 4 destinations and opens mobile sidebar drawer", async () => {
    useThemeStore.setState({
      theme: {
        ...DEFAULT_THEME_CONFIG,
        color_mode: "light",
        visible_modules: {
          today: false,
          next_7_days: false,
          calendar: false,
          eisenhower: false,
          habits: false,
          pomodoro: false,
        },
      },
    });
    mockApi.themeGet.mockResolvedValue({
      ...DEFAULT_THEME_CONFIG,
      color_mode: "light",
      visible_modules: {
        today: false,
        next_7_days: false,
        calendar: false,
        eisenhower: false,
        habits: false,
        pomodoro: false,
      },
    });

    render(<App />);

    const mainShell = screen.getByTestId("app-main-shell");
    const bottomNav = screen.getByTestId("mobile-bottom-nav");
    const bottomNavWrapper = bottomNav.parentElement!;
    expect(mainShell.contains(bottomNav)).toBe(true);
    expect(bottomNavWrapper.className).toContain("z-20");

    expect(within(bottomNav).getByRole("button", { name: "今天" })).toBeTruthy();
    expect(within(bottomNav).getByRole("button", { name: "日历" })).toBeTruthy();
    expect(within(bottomNav).getByRole("button", { name: "专注" })).toBeTruthy();
    expect(within(bottomNav).getByRole("button", { name: "AI" })).toBeTruthy();

    expect(screen.queryByTestId("mobile-sidebar-drawer")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "打开导航抽屉" }));
    const drawer = await screen.findByTestId("mobile-sidebar-drawer");
    expect(drawer).toBeTruthy();
    expect(mainShell.contains(drawer)).toBe(true);
    expect(drawer.parentElement!.className).toContain("z-50");
    expect(drawer.className).toContain("glass-drawer");
    expect(drawer.className).not.toContain("liquid-glass");

    fireEvent.click(within(drawer).getByRole("button", { name: "关闭导航抽屉" }));
    await waitFor(() => {
      expect(screen.queryByTestId("mobile-sidebar-drawer")).toBeNull();
    });
  });

  it("App stacks TaskDetailDrawer above mobile-bottom-nav inside app-main-shell", async () => {
    const sampleTask = {
      id: "task-stack-1",
      parent_task_id: null,
      root_task_id: null,
      depth: 0,
      list_id: null,
      title: "堆叠层级验证",
      notes_md: "",
      priority: "none" as const,
      status: "todo" as const,
      quadrant_override: null,
      is_all_day: true,
      start_date: "2026-12-29",
      end_date: "2026-12-29",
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
    };
    useAppStore.setState({
      tasks: [sampleTask],
      selectedTaskId: sampleTask.id,
      selectedTaskFallback: sampleTask,
    });
    mockApi.tasksList.mockResolvedValue([sampleTask]);

    render(<App />);

    const mainShell = screen.getByTestId("app-main-shell");
    const bottomNavWrapper = screen.getByTestId("mobile-bottom-nav").parentElement!;
    const detailDrawer = await screen.findByTestId("task-detail-drawer");

    expect(mainShell.contains(bottomNavWrapper)).toBe(true);
    expect(mainShell.contains(detailDrawer)).toBe(true);
    expect(
      bottomNavWrapper.compareDocumentPosition(detailDrawer) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(bottomNavWrapper.className).toContain("z-20");
    expect(detailDrawer.className).toContain("z-40");
    expect(detailDrawer.className).toContain("glass-drawer");
    expect(detailDrawer.className).not.toContain("liquid-glass");
  });

  it("TaskListView integrates inline list creation, #tag extraction, and dedicated HabitPanel column separately from tasks", async () => {
    const newList = {
      id: "list-study",
      folder_id: null,
      name: "学习计划",
      color: "#3b82f6",
      icon: null,
      sort_order: 0,
      created_at: 1735000000000,
      updated_at: 1735000000000,
      deleted_at: null,
    };
    const habitItem = {
      habit: {
        id: "h-read",
        name: "阅读 20 分钟",
        section: "evening" as const,
        frequency: "daily" as const,
        target_count: 1,
        color: "#10b981",
        icon: null,
        reminder_time: null,
        archived: false,
        sort_order: 0,
        created_at: 1735000000000,
        updated_at: 1735000000000,
        deleted_at: null,
      },
      today_count: 0,
      completed: false,
      current_streak: 3,
      longest_streak: 5,
    };
    mockApi.listCreate.mockResolvedValue(newList);
    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [newList] });
    mockApi.habitsStatus.mockResolvedValue([habitItem]);
    mockApi.habitCheckin.mockResolvedValue({ ...habitItem, today_count: 1, completed: true });
    mockApi.taskCreate.mockResolvedValue({
      id: "t-inline-1",
      parent_task_id: null,
      root_task_id: null,
      depth: 0,
      list_id: null,
      title: "整理设计笔记",
      notes_md: "",
      priority: "none",
      status: "todo",
      quadrant_override: null,
      is_all_day: true,
      start_date: "2026-12-29",
      end_date: "2026-12-29",
      start_at: null,
      end_at: null,
      timezone: "Asia/Shanghai",
      recurrence_rule_json: null,
      sort_order: 0,
      completed_at: null,
      created_at: 1735000000000,
      updated_at: 1735000000000,
      deleted_at: null,
      tags: ["设计"],
      reminders: [],
    });

    useAppStore.setState({ activeView: { key: "today" }, lists: [], tasks: [] });
    render(<TaskListView />);

    // Permanent task-classification-bar is removed
    expect(screen.queryByTestId("task-classification-bar")).toBeNull();

    // Inline #tag extraction in quick-add bar
    const quickInput = screen.getByTestId("quick-add-input");
    fireEvent.change(quickInput, { target: { value: "整理设计笔记 #设计" } });
    fireEvent.submit(quickInput.closest("form")!);
    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "整理设计笔记",
          tags: ["设计"],
        }),
      );
    });

    // Custom list creation inside compact 清单 ▾ popover
    fireEvent.click(screen.getByRole("button", { name: /清单/ }));
    const listDialog = await screen.findByRole("dialog", { name: "按清单筛选" });
    fireEvent.click(within(listDialog).getByRole("button", { name: /新建/ }));
    const listInput = within(listDialog).getByPlaceholderText(/输入清单名称/);
    fireEvent.change(listInput, { target: { value: "学习计划" } });
    fireEvent.submit(listInput.closest("form")!);
    await waitFor(() => {
      expect(mockApi.listCreate).toHaveBeenCalledWith(
        expect.objectContaining({ name: "学习计划" }),
      );
    });
  });
});
