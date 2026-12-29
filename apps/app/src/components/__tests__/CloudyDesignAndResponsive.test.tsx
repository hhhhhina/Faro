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
      undoDrawerOpen: false,
      settingsDrawerOpen: false,
      dataVersion: 0,
      todayDate: "2026-12-29",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("AmbientBackdrop renders silk, glow, and minimal modes cleanly with zero canvas/WebGL", () => {
    const { container, rerender } = render(<AmbientBackdrop mode="silk" />);
    const silk = screen.getByTestId("ambient-backdrop");
    expect(silk.getAttribute("data-ambient-mode")).toBe("silk");
    expect(silk.children.length).toBeGreaterThanOrEqual(2);
    expect(container.querySelector("canvas")).toBeNull();

    rerender(<AmbientBackdrop mode="glow" />);
    const glow = screen.getByTestId("ambient-backdrop");
    expect(glow.getAttribute("data-ambient-mode")).toBe("glow");
    expect(glow.children.length).toBe(1);
    expect(container.querySelector("canvas")).toBeNull();

    rerender(<AmbientBackdrop mode="minimal" />);
    const minimal = screen.getByTestId("ambient-backdrop");
    expect(minimal.getAttribute("data-ambient-mode")).toBe("minimal");
    expect(minimal.children.length).toBe(0);
    expect(container.querySelector("canvas")).toBeNull();
  });

  it("DeskCalendarCard displays today date, completion progress, and flips forward/backward with reset to today", async () => {
    render(
      <DeskCalendarCard
        todayDate="2026-12-29"
        completedCount={3}
        totalCount={5}
      />,
    );

    const card = screen.getByTestId("desk-calendar-card");
    expect(card.getAttribute("data-view-date")).toBe("2026-12-29");
    expect(card.textContent).toContain("29");
    expect(card.textContent).toContain("12月");
    expect(card.textContent).toContain("3 / 5");
    expect(screen.queryByRole("button", { name: "回今天" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "翻到后一天" }));
    await waitFor(() => {
      expect(screen.getByTestId("desk-calendar-card").getAttribute("data-view-date")).toBe(
        "2026-12-30",
      );
      expect(screen.getByTestId("desk-calendar-card").textContent).toContain("30");
    });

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

  it("SettingsAppearanceModal toggles Cloudy glass_style (液态玻璃/柔和毛玻璃) and ambient_mode (丝绸流光/柔和微光/极简纯色) and updates document attributes", async () => {
    useAppStore.setState({ settingsDrawerOpen: true });
    render(<SettingsAppearanceModal />);

    expect(screen.getByText("材质与氛围")).toBeTruthy();
    expect(screen.getByText(/液态玻璃外观、番茄悬浮胶囊/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "柔和毛玻璃" }));
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-glass-style")).toBe("frosted");
      expect(mockApi.themeSave).toHaveBeenCalledWith(
        expect.objectContaining({ glass_style: "frosted" }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "柔和微光" }));
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-ambient-mode")).toBe("glow");
      expect(mockApi.themeSave).toHaveBeenCalledWith(
        expect.objectContaining({ ambient_mode: "glow" }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "极简纯色" }));
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-ambient-mode")).toBe("minimal");
      expect(mockApi.themeSave).toHaveBeenCalledWith(
        expect.objectContaining({ ambient_mode: "minimal" }),
      );
    });

    fireEvent.click(screen.getByRole("button", { name: "液态玻璃" }));
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-glass-style")).toBe("liquid");
    });

    fireEvent.click(screen.getByRole("button", { name: "丝绸流光" }));
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-ambient-mode")).toBe("silk");
    });
  });

  it("App renders responsive mobile bottom navigation bar respecting visible_modules and opens mobile sidebar drawer", async () => {
    useThemeStore.setState({
      theme: {
        ...DEFAULT_THEME_CONFIG,
        color_mode: "light",
        visible_modules: {
          today: true,
          next_7_days: true,
          calendar: true,
          eisenhower: true,
          habits: false,
          pomodoro: true,
        },
      },
    });
    mockApi.themeGet.mockResolvedValue({
      ...DEFAULT_THEME_CONFIG,
      color_mode: "light",
      visible_modules: {
        today: true,
        next_7_days: true,
        calendar: true,
        eisenhower: true,
        habits: false,
        pomodoro: true,
      },
    });

    render(<App />);

    const mainShell = screen.getByTestId("app-main-shell");
    const bottomNav = screen.getByTestId("mobile-bottom-nav");
    const bottomNavWrapper = bottomNav.parentElement!;
    expect(mainShell.contains(bottomNav)).toBe(true);
    expect(bottomNavWrapper.className).toContain("z-20");

    expect(within(bottomNav).getByRole("button", { name: "任务" })).toBeTruthy();
    expect(within(bottomNav).getByRole("button", { name: "日历" })).toBeTruthy();
    expect(within(bottomNav).getByRole("button", { name: "专注" })).toBeTruthy();
    expect(within(bottomNav).queryByRole("button", { name: "习惯" })).toBeNull();
    expect(within(bottomNav).getByRole("button", { name: "设置" })).toBeTruthy();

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
});
