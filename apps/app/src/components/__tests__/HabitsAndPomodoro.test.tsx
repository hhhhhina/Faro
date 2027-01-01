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
  widgetListState: vi.fn(),
  widgetToggle: vi.fn(),
  widgetSetLocked: vi.fn(),
  quickCaptureToggle: vi.fn(),
  autostartGet: vi.fn(),
  autostartSet: vi.fn(),
  deviceReminderPolicyGet: vi.fn(),
  deviceReminderPolicySet: vi.fn(),
  deviceReminderSettingsGet: vi.fn(),
  deviceReminderSettingsSave: vi.fn(),
  deviceReminderSettingsReset: vi.fn(),
  appPreferencesGet: vi.fn(),
  appPreferencesSave: vi.fn(),
  appPreferencesReset: vi.fn(),
  reminderTest: vi.fn(),
  importTicktickCsvPreview: vi.fn(),
  importTicktickCsv: vi.fn(),
  importIcsPreview: vi.fn(),
  importIcs: vi.fn(),
  backupExportJson: vi.fn(),
  backupImportJson: vi.fn(),
}));

const dataChangedListeners = vi.hoisted(() => [] as Array<() => void>);

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    onDataChanged: vi.fn(async (cb: () => void) => {
      dataChangedListeners.push(cb);
      return () => {
        const idx = dataChangedListeners.indexOf(cb);
        if (idx >= 0) dataChangedListeners.splice(idx, 1);
      };
    }),
    windowControls: {
      minimize: vi.fn(async () => {}),
      toggleMaximize: vi.fn(async () => {}),
      close: vi.fn(async () => {}),
    },
  };
});

import type {
  FocusSession,
  FocusStats,
  HabitStatusItem,
  Task,
  ThemeConfig,
} from "../../lib/api";
import { useAppStore } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { CylinderPieChart, SLICE_PALETTE } from "../CylinderPieChart";
import { HabitsView } from "../HabitsView";
import { PomodoroView } from "../PomodoroView";
import { SettingsAppearanceModal } from "../SettingsAppearanceModal";
import { App } from "../../App";

function makeHabitStatus(
  id: string,
  name: string,
  section: HabitStatusItem["habit"]["section"],
  overrides: Partial<HabitStatusItem> & {
    target_count?: number;
    reminder_time?: string | null;
    color?: string | null;
  } = {},
): HabitStatusItem {
  const { target_count = 1, reminder_time = null, color = "#10b981", ...rest } = overrides;
  return {
    habit: {
      id,
      name,
      section,
      frequency: "daily",
      target_count,
      color,
      icon: null,
      reminder_time,
      sort_order: 0,
      is_archived: false,
      created_at: 1735000000000,
      updated_at: 1735000000000,
      deleted_at: null,
    },
    today_count: 0,
    completed: false,
    current_streak: 3,
    ...rest,
  };
}

function makeTask(id: string, title: string, overrides: Partial<Task> = {}): Task {
  return {
    id,
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title,
    notes_md: "",
    priority: "medium",
    status: "todo",
    quadrant_override: null,
    is_all_day: true,
    start_date: "2026-12-25",
    end_date: "2026-12-25",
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

function makeFocusStats(overrides: Partial<FocusStats> = {}): FocusStats {
  return {
    session_count: 3,
    total_duration_sec: 5400,
    countdown_duration_sec: 3000,
    countup_duration_sec: 2400,
    by_task: [
      {
        task_id: "task-1",
        title: "撰写产品方案",
        session_count: 2,
        total_duration_sec: 3600,
      },
      {
        task_id: null,
        title: "自由阅读",
        session_count: 1,
        total_duration_sec: 1800,
      },
    ],
    ...overrides,
  };
}

const CLOCK_ONLY_TO_FAKE = [
  "Date",
  "setInterval",
  "clearInterval",
] as const;

const DEBOUNCE_TO_FAKE = [
  "Date",
  "setTimeout",
  "clearTimeout",
] as const;

async function waitForViewTransition(check: () => void, maxFrames = 30): Promise<void> {
  for (let i = 0; i < maxFrames; i += 1) {
    try {
      check();
      return;
    } catch {
      await act(async () => {
        if (vi.isFakeTimers()) {
          vi.advanceTimersByTime(20);
          await new Promise<void>((resolve) => setTimeout(resolve, 16));
        } else {
          await new Promise<void>((resolve) => {
            window.requestAnimationFrame(() => resolve());
          });
        }
      });
    }
  }
  check();
}

describe("Task 11: HabitsView, PomodoroView, SettingsAppearanceModal & App wiring", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    dataChangedListeners.length = 0;
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.removeAttribute("data-color-mode");
    document.documentElement.removeAttribute("style");

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.eisenhowerList.mockResolvedValue([]);
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [],
      all_day_items: [],
      focus_sessions: [],
      habit_strips: {},
    });
    mockApi.habitsStatus.mockResolvedValue([]);
    mockApi.focusStats.mockResolvedValue(makeFocusStats());
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG, color_mode: "light" });
    mockApi.themeSave.mockImplementation(async (cfg: ThemeConfig) => cfg);
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);
    mockApi.widgetListState.mockResolvedValue([]);
    mockApi.widgetToggle.mockImplementation(async (kind: string, open?: boolean | null) => ({
      kind,
      label: `widget-${kind}`,
      title: kind,
      open: open ?? true,
      locked: false,
      opacity: 0.9,
      blur_px: 16,
      x: null,
      y: null,
      width: 320,
      height: 400,
    }));
    mockApi.widgetSetLocked.mockImplementation(async (kind: string, locked: boolean) => ({
      kind,
      label: `widget-${kind}`,
      title: kind,
      open: false,
      locked,
      opacity: 0.9,
      blur_px: 16,
      x: null,
      y: null,
      width: 320,
      height: 400,
    }));
    mockApi.quickCaptureToggle.mockResolvedValue(undefined);
    mockApi.autostartGet.mockResolvedValue(false);
    mockApi.autostartSet.mockImplementation(async (enabled: boolean) => enabled);
    mockApi.deviceReminderPolicyGet.mockResolvedValue("all");
    mockApi.deviceReminderPolicySet.mockImplementation(async (policy) => policy);
    mockApi.deviceReminderSettingsGet.mockResolvedValue({
      policy: "all",
      windows_popup_enabled: true,
      windows_popup_for_soft: true,
      windows_popup_for_strong: true,
      windows_system_toast_enabled: true,
      windows_system_toast_for_soft: true,
      windows_system_toast_for_strong: false,
      windows_popup_steal_focus: false,
      windows_soft_popup_auto_close_sec: null,
      sound_preset: "chime_soft",
      strong_sound_preset: "alarm_pulse",
      sound_volume: 0.8,
      custom_sound_file: null,
      custom_sound_name: null,
      android_local_alarm_enabled: true,
      android_calendar_sync_enabled: false,
      android_calendar_id: null,
      android_calendar_reminder_minutes: 10,
      android_calendar_sync_all_day: true,
      android_calendar_sync_horizon_days: 30,
    });
    mockApi.deviceReminderSettingsSave.mockImplementation(async (s) => s);
    mockApi.deviceReminderSettingsReset.mockImplementation(async () => ({
      policy: "all",
      windows_popup_enabled: true,
      windows_popup_for_soft: true,
      windows_popup_for_strong: true,
      windows_system_toast_enabled: true,
      windows_system_toast_for_soft: true,
      windows_system_toast_for_strong: false,
      windows_popup_steal_focus: false,
      windows_soft_popup_auto_close_sec: null,
      sound_preset: "chime_soft",
      strong_sound_preset: "alarm_pulse",
      sound_volume: 0.8,
      custom_sound_file: null,
      custom_sound_name: null,
      android_local_alarm_enabled: true,
      android_calendar_sync_enabled: false,
      android_calendar_id: null,
      android_calendar_reminder_minutes: 10,
      android_calendar_sync_all_day: true,
      android_calendar_sync_horizon_days: 30,
    }));
    mockApi.reminderTest.mockResolvedValue(undefined);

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
      todayDate: "2026-12-25",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });

    useFocusStore.getState().reset();
  });

  afterEach(() => {
    cleanup();
    if (vi.isFakeTimers()) {
      // Drain jsdom's pending rAF interval while fake timers are still active
      // so numberOfOngoingAnimationFrameCallbacks resets to 0 before restoring real timers.
      for (let i = 0; i < 6; i += 1) {
        act(() => {
          vi.advanceTimersByTime(20);
        });
      }
      vi.useRealTimers();
    }
  });

  it("HabitsView groups habits strictly under 早间 / 午间 / 晚间 / 全天 with zero overdue labels and invokes habitCheckin", async () => {
    const items: HabitStatusItem[] = [
      makeHabitStatus("h-morning", "晨间喝温水", "morning", {
        target_count: 1,
        reminder_time: "07:30",
        current_streak: 5,
      }),
      makeHabitStatus("h-afternoon", "午后伸展", "afternoon", {
        target_count: 3,
        today_count: 1,
        current_streak: 2,
      }),
      makeHabitStatus("h-evening", "睡前阅读 20 分钟", "evening", {
        target_count: 1,
        completed: true,
        today_count: 1,
        current_streak: 12,
      }),
      makeHabitStatus("h-anytime", "补充水分", "anytime", {
        target_count: 8,
        today_count: 4,
        current_streak: 4,
      }),
    ];

    mockApi.habitsStatus.mockResolvedValue(items);
    mockApi.habitCheckin.mockImplementation(async (habitId: string, _date: string, delta: number) => {
      const target = items.find((i) => i.habit.id === habitId)!;
      const nextCount = Math.max(0, target.today_count + delta);
      return {
        ...target,
        today_count: nextCount,
        completed: nextCount >= target.habit.target_count,
        current_streak: nextCount >= target.habit.target_count ? target.current_streak + 1 : target.current_streak,
      };
    });

    render(<HabitsView />);

    await waitFor(() => {
      expect(mockApi.habitsStatus).toHaveBeenCalledWith("2026-12-25");
    });

    const morningSec = screen.getByTestId("habit-section-morning");
    const afternoonSec = screen.getByTestId("habit-section-afternoon");
    const eveningSec = screen.getByTestId("habit-section-evening");
    const anytimeSec = screen.getByTestId("habit-section-anytime");

    expect(within(morningSec).getByText("早间")).toBeTruthy();
    expect(within(morningSec).getByText("晨间喝温水")).toBeTruthy();
    expect(within(afternoonSec).getByText("午间")).toBeTruthy();
    expect(within(afternoonSec).getByText("午后伸展")).toBeTruthy();
    expect(within(eveningSec).getByText("晚间")).toBeTruthy();
    expect(within(eveningSec).getByText("睡前阅读 20 分钟")).toBeTruthy();
    expect(within(anytimeSec).getByText("全天")).toBeTruthy();
    expect(within(anytimeSec).getByText("补充水分")).toBeTruthy();

    // Strictly NO overdue badges/labels anywhere in HabitsView
    const root = screen.getByTestId("habits-view");
    expect(root.textContent).not.toContain("逾期");
    expect(root.textContent).not.toContain("过期");
    expect(root.textContent).not.toMatch(/overdue/i);

    // Single-tap check-in invokes api.habitCheckin
    fireEvent.click(screen.getByRole("button", { name: "打卡 晨间喝温水" }));
    await waitFor(() => {
      expect(mockApi.habitCheckin).toHaveBeenCalledWith("h-morning", "2026-12-25", 1);
    });

    // Multi-target +1 / -1 invokes api.habitCheckin
    fireEvent.click(screen.getByRole("button", { name: "增加打卡 午后伸展" }));
    await waitFor(() => {
      expect(mockApi.habitCheckin).toHaveBeenCalledWith("h-afternoon", "2026-12-25", 1);
    });
    fireEvent.click(screen.getByRole("button", { name: "减少打卡 午后伸展" }));
    await waitFor(() => {
      expect(mockApi.habitCheckin).toHaveBeenCalledWith("h-afternoon", "2026-12-25", -1);
    });
  });

  it("PomodoroView binds a task, starts countdown, switches to count-up flow without resetting elapsed time, and calls focusFinish", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: false, toFake: [...CLOCK_ONLY_TO_FAKE] });

    const tasks = [
      makeTask("task-1", "撰写产品方案"),
      makeTask("task-2", "代码评审"),
    ];
    mockApi.tasksList.mockResolvedValue(tasks);

    const activeSession: FocusSession = {
      id: "focus-100",
      task_id: "task-1",
      title: "撰写产品方案",
      mode: "countdown",
      started_at: Date.now(),
      ended_at: null,
      duration_sec: null,
      note: null,
      created_at: Date.now(),
      updated_at: Date.now(),
      deleted_at: null,
    };

    mockApi.focusStart.mockResolvedValue(activeSession);
    mockApi.focusSwitchMode.mockResolvedValue({ ...activeSession, mode: "countup" });
    mockApi.focusFinish.mockResolvedValue({
      ...activeSession,
      mode: "countup",
      ended_at: Date.now() + 90_000,
      duration_sec: 90,
      note: "完成核心章节",
    });

    render(<PomodoroView />);

    // Flush initial async effects under fake timers
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    // Bind a task
    const taskSelect = screen.getByLabelText("绑定任务") as HTMLSelectElement;
    fireEvent.change(taskSelect, { target: { value: "task-1" } });
    expect(taskSelect.value).toBe("task-1");

    // Start countdown focus
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "开始专注" }));
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(mockApi.focusStart).toHaveBeenCalledWith(
      "task-1",
      "撰写产品方案",
      "countdown",
      expect.any(Number),
    );

    // Advance 65 seconds
    act(() => {
      vi.advanceTimersByTime(65_000);
    });
    expect(screen.getByTestId("pomodoro-elapsed").textContent).toContain("01:05");

    // Switch to count-up flow mode without resetting elapsed time
    await act(async () => {
      fireEvent.click(screen.getByRole("tab", { name: "正计时心流" }));
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(mockApi.focusSwitchMode).toHaveBeenCalledWith("focus-100", "countup");
    expect(screen.getByTestId("pomodoro-elapsed").textContent).toContain("01:05");

    // Advance 25 more seconds -> 01:30
    act(() => {
      vi.advanceTimersByTime(25_000);
    });
    expect(screen.getByTestId("pomodoro-elapsed").textContent).toContain("01:30");

    // Add note and finish
    fireEvent.change(screen.getByPlaceholderText("可选：记录本轮专注收获..."), {
      target: { value: "完成核心章节" },
    });

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "结束并记录到日历" }));
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(mockApi.focusFinish).toHaveBeenCalledWith(
      "focus-100",
      expect.any(Number),
      60,
      "完成核心章节",
    );
    expect(screen.getByText(/已记录.*日历/)).toBeTruthy();

    // Stats breakdown is displayed
    expect(screen.getByText("近 7 天专注统计")).toBeTruthy();
    expect(screen.getByText("自由阅读")).toBeTruthy();
  });

  it("PomodoroView offers overtime flow continuation when countdown reaches 0", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: false, toFake: [...CLOCK_ONLY_TO_FAKE] });

    const session: FocusSession = {
      id: "focus-ot-1",
      task_id: null,
      title: "自由专注",
      mode: "countdown",
      started_at: Date.now(),
      ended_at: null,
      duration_sec: null,
      note: null,
      created_at: Date.now(),
      updated_at: Date.now(),
      deleted_at: null,
    };
    mockApi.focusStart.mockResolvedValue(session);
    mockApi.focusSwitchMode.mockResolvedValue({ ...session, mode: "countup" });

    render(<PomodoroView />);
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    // Set 1-minute custom countdown
    fireEvent.change(screen.getByLabelText("自定义专注分钟"), { target: { value: "1" } });

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "开始专注" }));
      await Promise.resolve();
      await Promise.resolve();
    });

    // Advance 60 seconds -> reaches 00:00, overtime banner appears
    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    expect(screen.getByText(/是否继续进入心流/)).toBeTruthy();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "继续进入心流" }));
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(mockApi.focusSwitchMode).toHaveBeenCalledWith("focus-ot-1", "countup");
    expect(screen.getByTestId("pomodoro-elapsed").textContent).toContain("01:00");
  });

  it("SettingsAppearanceModal switches presets, isolates device-local wallpaper, toggles module visibility safely, and round-trips theme.json", async () => {
    const exportedJson = JSON.stringify({
      preset_id: "obsidian-dark",
      color_mode: "dark",
      accent_color: "#6366f1",
      corner_radius: "rounded",
      font_scale: 1.1,
      density: "compact",
      visible_modules: {
        today: true,
        next_7_days: true,
        calendar: true,
        eisenhower: true,
        habits: false,
        pomodoro: true,
      },
    });
    mockApi.themeExportJson.mockResolvedValue(exportedJson);
    mockApi.themeImportJson.mockImplementation(async (raw: string) => {
      const parsed = JSON.parse(raw) as ThemeConfig;
      if (!parsed.preset_id) throw new Error("无效的 theme.json 格式");
      return parsed;
    });

    useAppStore.setState({
      activeView: { key: "focus", tab: "habits" },
      settingsDrawerOpen: true,
    });

    render(<SettingsAppearanceModal />);

    // Switch color mode -> dark (no presets bar anymore)
    expect(screen.queryByText("精选预设")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "深色" }));
    await waitFor(() => {
      expect(document.documentElement.getAttribute("data-color-mode")).toBe("dark");
      expect(mockApi.themeSave).toHaveBeenCalledWith(
        expect.objectContaining({ color_mode: "dark" }),
      );
    });

    // Update device-local wallpaper inside collapsed Advanced -> calls localAppearanceSave, NOT themeSave
    mockApi.themeSave.mockClear();
    fireEvent.click(screen.getByRole("button", { name: /高级外观设置/ }));
    const bgInput = await screen.findByLabelText("本机壁纸路径");
    fireEvent.change(bgInput, { target: { value: "C:\\wallpapers\\forest.png" } });
    fireEvent.blur(bgInput);
    await waitFor(() => {
      expect(mockApi.localAppearanceSave).toHaveBeenCalledWith(
        expect.objectContaining({
          background_image_path: "C:\\wallpapers\\forest.png",
        }),
      );
    });
    expect(mockApi.themeSave).not.toHaveBeenCalled();

    // No visible_modules UI remains anywhere in Settings
    expect(screen.queryByRole("switch", { name: "显示习惯打卡" })).toBeNull();

    // Export & import theme.json in unified 数据与同步 tab (collapsible section)
    fireEvent.click(screen.getByRole("tab", { name: /数据与同步/ }));
    fireEvent.click(screen.getByRole("button", { name: /theme\.json 主题配置导入 \/ 导出/ }));
    fireEvent.click(await screen.findByRole("button", { name: /导出 theme\.json/ }));
    await waitFor(() => {
      expect(mockApi.themeExportJson).toHaveBeenCalled();
      expect((screen.getByLabelText("theme.json 内容") as HTMLTextAreaElement).value).toBe(
        exportedJson,
      );
    });

    // Invalid JSON shows inline validation error
    const textarea = screen.getByLabelText("theme.json 内容");
    fireEvent.change(textarea, { target: { value: "{bad-json" } });
    fireEvent.click(screen.getByRole("button", { name: /导入 theme\.json/ }));
    await waitFor(() => {
      expect(screen.getByRole("alert")).toBeTruthy();
    });

    // Valid import round-trips and updates store
    fireEvent.change(textarea, { target: { value: exportedJson } });
    fireEvent.click(screen.getByRole("button", { name: /导入 theme\.json/ }));
    await waitFor(() => {
      expect(mockApi.themeImportJson).toHaveBeenCalledWith(exportedJson);
      expect(useThemeStore.getState().theme.corner_radius).toBe("rounded");
      expect(useThemeStore.getState().theme.density).toBe("compact");
    });
  });

  it("App wires faro://data-changed live refresh and switches between all main views cleanly", async () => {
    mockApi.habitsStatus.mockResolvedValue([makeHabitStatus("h-1", "晨跑", "morning")]);
    mockApi.tasksList.mockResolvedValue([makeTask("t-1", "周报复盘")]);

    render(<App />);

    await waitFor(() => {
      expect(mockApi.themeGet).toHaveBeenCalled();
      expect(mockApi.localAppearanceGet).toHaveBeenCalled();
      expect(dataChangedListeners.length).toBeGreaterThanOrEqual(1);
    });

    const sidebar = within(screen.getByTestId("app-sidebar"));
    const beforeTasksCalls = mockApi.tasksList.mock.calls.length;

    // Emit faro://data-changed -> refreshes appStore
    act(() => {
      for (const cb of dataChangedListeners) cb();
    });

    await waitFor(() => {
      expect(mockApi.tasksList.mock.calls.length).toBeGreaterThan(beforeTasksCalls);
    });

    // Navigate to Focus Hub (Timer + Habits)
    fireEvent.click(sidebar.getByRole("button", { name: "专注" }));
    await waitFor(
      () => {
        expect(screen.getByTestId("pomodoro-view")).toBeTruthy();
      },
      { timeout: 3000 },
    );

    const beforeHabitsCalls = mockApi.habitsStatus.mock.calls.length;
    fireEvent.click(screen.getByRole("tab", { name: "每日习惯" }));
    await waitFor(() => {
      expect(screen.getByTestId("habits-view")).toBeTruthy();
      expect(mockApi.habitsStatus.mock.calls.length).toBeGreaterThan(beforeHabitsCalls);
      expect(screen.getByText("晨跑")).toBeTruthy();
    });

    // Navigate to Calendar
    fireEvent.click(sidebar.getByRole("button", { name: "日历" }));
    await waitFor(
      () => {
        expect(screen.getByTestId("calendar-view")).toBeTruthy();
      },
      { timeout: 3000 },
    );
  });

  it("preserves an active focus session when navigating away from Pomodoro and back", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: false, toFake: [...CLOCK_ONLY_TO_FAKE] });

    const session: FocusSession = {
      id: "focus-persist-1",
      task_id: null,
      title: "跨视图专注测试",
      mode: "countdown",
      started_at: Date.now(),
      ended_at: null,
      duration_sec: null,
      note: null,
      created_at: Date.now(),
      updated_at: Date.now(),
      deleted_at: null,
    };
    mockApi.focusStart.mockResolvedValue(session);

    render(<App />);
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    // Open Focus Hub timer and start a focus session
    fireEvent.click(within(screen.getByTestId("app-sidebar")).getByRole("button", { name: "专注" }));
    await waitForViewTransition(() => {
      expect(screen.getByRole("button", { name: "开始专注" })).toBeTruthy();
    });

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "开始专注" }));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(mockApi.focusStart).toHaveBeenCalledTimes(1);

    // Advance 30s, navigate to Today, advance 45s while unmounted
    act(() => {
      vi.advanceTimersByTime(30_000);
    });
    expect(screen.getByTestId("pomodoro-elapsed").textContent).toContain("00:30");

    fireEvent.click(within(screen.getByTestId("app-sidebar")).getByRole("button", { name: "今天" }));
    await waitForViewTransition(() => {
      expect(screen.getByTestId("task-list-view")).toBeTruthy();
    });

    act(() => {
      vi.advanceTimersByTime(45_000);
    });

    // Return to Focus Hub timer -> exact wall-clock elapsed time (01:15) and session intact
    fireEvent.click(within(screen.getByTestId("app-sidebar")).getByRole("button", { name: "专注" }));
    await waitForViewTransition(() => {
      expect(screen.getByTestId("pomodoro-elapsed")).toBeTruthy();
    });

    expect(mockApi.focusStart).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId("pomodoro-elapsed").textContent).toContain("01:15");
    expect(screen.getByRole("button", { name: "结束并记录到日历" })).toBeTruthy();
  });

  it("keeps short breaks strictly client-side without calling focusStart or focusFinish", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: false, toFake: [...CLOCK_ONLY_TO_FAKE] });

    render(<PomodoroView />);
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    // Start short break
    fireEvent.click(screen.getByRole("button", { name: /短休 5m/ }));
    expect(screen.getByText("短休 · 不计入专注")).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(20_000);
    });
    expect(screen.getByTestId("pomodoro-elapsed").textContent).toContain("已休息 00:20");

    // End short break
    fireEvent.click(screen.getByRole("button", { name: "结束休息" }));
    expect(mockApi.focusStart).toHaveBeenCalledTimes(0);
    expect(mockApi.focusFinish).toHaveBeenCalledTimes(0);
    expect(screen.getByText(/未计入专注记录/)).toBeTruthy();
  });

  it("surfaces rejected themeSave errors in SettingsAppearanceModal, debounces sliders, and ignores stale save responses", async () => {
    // 1. Rejected themeSave displays alert banner
    mockApi.themeSave.mockRejectedValueOnce(new Error("磁盘写入拒绝"));
    useAppStore.setState({ settingsDrawerOpen: true });

    render(<SettingsAppearanceModal />);

    fireEvent.click(screen.getByRole("button", { name: "深色" }));
    await waitFor(() => {
      const alert = screen.getByTestId("settings-error-banner");
      expect(alert.getAttribute("role")).toBe("alert");
      expect(alert.textContent).toContain("磁盘写入拒绝");
    });

    // Dismiss alert
    fireEvent.click(screen.getByRole("button", { name: "关闭错误提示" }));
    expect(screen.queryByTestId("settings-error-banner")).toBeNull();

    // 2. Debounced slider inside Advanced applies CSS tokens immediately while batching IPC write
    fireEvent.click(screen.getByRole("button", { name: /高级外观设置/ }));
    const blurSlider = await screen.findByLabelText("背景模糊半径");

    vi.useFakeTimers({ shouldAdvanceTime: false, toFake: [...DEBOUNCE_TO_FAKE] });
    mockApi.localAppearanceSave.mockClear();
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);

    fireEvent.change(blurSlider, { target: { value: "20" } });
    fireEvent.change(blurSlider, { target: { value: "30" } });
    expect(document.documentElement.style.getPropertyValue("--bg-blur-px")).toBe("30px");
    expect(mockApi.localAppearanceSave).toHaveBeenCalledTimes(0);

    await act(async () => {
      vi.advanceTimersByTime(250);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(mockApi.localAppearanceSave).toHaveBeenCalledTimes(1);
    expect(mockApi.localAppearanceSave).toHaveBeenCalledWith(
      expect.objectContaining({ background_blur_px: 30 }),
    );
    vi.useRealTimers();

    // 3. Out-of-order themeSave responses cannot revert newer state
    let resolveSlow!: (cfg: ThemeConfig) => void;
    mockApi.themeSave
      .mockImplementationOnce(
        () => new Promise<ThemeConfig>((res) => { resolveSlow = res; }),
      )
      .mockImplementationOnce(async (cfg: ThemeConfig) => cfg);

    await act(async () => {
      const p1 = useThemeStore.getState().updateTheme({ accent_color: "#111111" });
      const p2 = useThemeStore.getState().updateTheme({ accent_color: "#222222" });
      await p2;

      resolveSlow({ ...useThemeStore.getState().theme, accent_color: "#111111" });
      await p1;
    });

    expect(useThemeStore.getState().theme.accent_color).toBe("#222222");
  });

  it("CylinderPieChart renders empty state when slices are empty or total is zero", () => {
    const { rerender } = render(
      <CylinderPieChart slices={[]} emptyText="暂无专注数据" />,
    );
    expect(screen.getByTestId("cylinder-pie-empty").textContent).toContain("暂无专注数据");

    rerender(
      <CylinderPieChart
        slices={[
          { id: "a", label: "任务 A", value: 0 },
          { id: "b", label: "任务 B", value: -10 },
        ]}
        emptyText="总时长为零"
      />,
    );
    expect(screen.getByTestId("cylinder-pie-empty").textContent).toContain("总时长为零");
    expect(screen.queryByTestId(/^cylinder-slice-/)).toBeNull();
  });

  it("CylinderPieChart renders valid non-NaN 3D cylinder paths for a single 100% slice", () => {
    const { container } = render(
      <CylinderPieChart
        slices={[
          {
            id: "solo",
            label: "深度写作",
            value: 3600,
            subtitle: "2次",
          },
        ]}
        formatValue={(sec) => `${Math.round(sec / 60)} 分钟`}
      />,
    );

    const slice = screen.getByTestId("cylinder-slice-solo");
    expect(slice.getAttribute("data-color")).toBe(SLICE_PALETTE[0]);

    const paths = Array.from(container.querySelectorAll("svg path"));
    expect(paths.length).toBeGreaterThanOrEqual(2);
    for (const path of paths) {
      const d = path.getAttribute("d") ?? "";
      expect(d.length).toBeGreaterThan(0);
      expect(d).not.toMatch(/NaN|Infinity/i);
    }

    // Full cylinder top face uses two 180-degree elliptical half-arcs (two A commands)
    const topFace = container.querySelector('[data-testid="cylinder-top-solo"]');
    const topD = topFace?.getAttribute("d") ?? "";
    expect((topD.match(/\bA\b/g) ?? []).length).toBe(2);

    // Front extruded cylindrical wall (0..pi) exists and is non-degenerate
    const wall = container.querySelector('[data-testid="cylinder-wall-solo"]');
    const wallD = wall?.getAttribute("d") ?? "";
    expect((wallD.match(/\bA\b/g) ?? []).length).toBe(2);
    expect(wallD).not.toMatch(/NaN|Infinity/i);

    expect(screen.getByText("深度写作")).toBeTruthy();
    expect(screen.getByText(/100%/)).toBeTruthy();
  });

  it("CylinderPieChart renders distinct colors per task slice and highlights hovered/clicked slice in PomodoroView", async () => {
    mockApi.focusStats.mockResolvedValue(
      makeFocusStats({
        session_count: 6,
        total_duration_sec: 10000,
        countdown_duration_sec: 6000,
        countup_duration_sec: 4000,
        by_task: [
          {
            task_id: "t-big",
            title: "核心架构设计",
            session_count: 3,
            total_duration_sec: 6950,
          },
          {
            task_id: "t-mid",
            title: "代码审查",
            session_count: 2,
            total_duration_sec: 3000,
          },
          {
            task_id: "t-tiny",
            title: "微小跟进",
            session_count: 1,
            total_duration_sec: 50,
          },
        ],
      }),
    );

    const { container } = render(<PomodoroView />);

    await waitFor(() => {
      expect(screen.getByTestId("cylinder-pie-chart")).toBeTruthy();
    });

    const sBig = screen.getByTestId("cylinder-slice-t-big");
    const sMid = screen.getByTestId("cylinder-slice-t-mid");
    const sTiny = screen.getByTestId("cylinder-slice-t-tiny");

    const colors = [
      sBig.getAttribute("data-color"),
      sMid.getAttribute("data-color"),
      sTiny.getAttribute("data-color"),
    ];
    expect(colors).toEqual([SLICE_PALETTE[0], SLICE_PALETTE[1], SLICE_PALETTE[2]]);
    expect(new Set(colors).size).toBe(3);

    // Every rendered SVG path (including the 0.5% sliver) is valid with zero NaN
    const paths = Array.from(container.querySelectorAll('[data-testid="cylinder-pie-chart"] svg path'));
    expect(paths.length).toBeGreaterThanOrEqual(3);
    for (const path of paths) {
      const d = path.getAttribute("d") ?? "";
      expect(d.length).toBeGreaterThan(0);
      expect(d).not.toMatch(/NaN|Infinity/i);
    }

    // Hover legend row highlights matching slice & updates readout callout
    const legendMid = screen.getByTestId("cylinder-legend-t-mid");
    fireEvent.mouseEnter(legendMid);
    await waitFor(() => {
      expect(sMid.getAttribute("data-active")).toBe("true");
      expect(sBig.getAttribute("data-active")).toBe("false");
      const readout = screen.getByTestId("cylinder-pie-readout");
      expect(readout.textContent).toContain("代码审查");
      expect(readout.textContent).toContain("50 分钟");
      expect(readout.textContent).toContain("30%");
      expect(readout.textContent).toContain("2次");
    });

    // Leave legend hover clears transient highlight
    fireEvent.mouseLeave(legendMid);
    await waitFor(() => {
      expect(sMid.getAttribute("data-active")).toBe("false");
    });

    // Click legend row locks highlight on tiny 0.5% sliver and displays 0.5% instead of 0%
    const legendTiny = screen.getByTestId("cylinder-legend-t-tiny");
    fireEvent.click(legendTiny);
    await waitFor(() => {
      expect(sTiny.getAttribute("data-active")).toBe("true");
      const readout = screen.getByTestId("cylinder-pie-readout");
      expect(readout.textContent).toContain("微小跟进");
      expect(readout.textContent).toContain("0.5%");
    });

    // Clicking again deselects
    fireEvent.click(legendTiny);
    await waitFor(() => {
      expect(sTiny.getAttribute("data-active")).toBe("false");
    });

    // Clicking slice directly also toggles selection
    fireEvent.click(sBig);
    await waitFor(() => {
      expect(sBig.getAttribute("data-active")).toBe("true");
      expect(screen.getByTestId("cylinder-pie-readout").textContent).toContain("核心架构设计");
    });
  });

  it("CylinderPieChart resets active dimming and readout when the selected slice is removed on refresh", async () => {
    const initialSlices = [
      { id: "slice a", label: "专项设计", value: 1800, subtitle: "1次" },
      { id: "slice b", label: "接口联调", value: 1200, subtitle: "2次" },
    ];
    const formatMinutes = (sec: number) => `${Math.round(sec / 60)} 分钟`;

    const { rerender, container } = render(
      <CylinderPieChart slices={initialSlices} formatValue={formatMinutes} />,
    );

    // Gradient IDs remain index-based and safe even when slice IDs contain spaces
    const topA = container.querySelector('[data-testid="cylinder-top-slice a"]');
    expect(topA?.getAttribute("fill")).toMatch(/^url\(#[^)]+-top-0\)$/);

    // Select slice a -> slice b becomes dimmed
    fireEvent.click(screen.getByTestId("cylinder-legend-slice a"));
    expect(screen.getByTestId("cylinder-slice-slice a").getAttribute("data-active")).toBe("true");
    expect(screen.getByTestId("cylinder-legend-slice b").style.opacity).toBe("0.65");
    expect(screen.getByTestId("cylinder-pie-readout").textContent).toContain("专项设计");

    // Refresh drops slice a; remaining slice b and legend must NOT stay dimmed and readout resets
    rerender(
      <CylinderPieChart
        slices={[{ id: "slice b", label: "接口联调", value: 1200, subtitle: "2次" }]}
        formatValue={formatMinutes}
      />,
    );

    const remainingSlice = screen.getByTestId("cylinder-slice-slice b");
    const remainingLegend = screen.getByTestId("cylinder-legend-slice b");
    expect(remainingSlice.getAttribute("data-active")).toBe("false");
    expect(remainingLegend.style.opacity).toBe("1");
    await waitFor(() => {
      expect(remainingSlice.style.opacity).toBe("1");
    });

    const readout = screen.getByTestId("cylinder-pie-readout");
    expect(readout.textContent).not.toContain("专项设计");
    expect(readout.textContent).toContain("悬停或点击扇区查看详情（1 项）");
    expect(readout.textContent).toContain("20 分钟");
  });

  it("SettingsAppearanceModal switches to 提醒 tab showing Pomodoro capsule, channel choice, autostart, and reminder test", async () => {
    mockApi.widgetListState.mockResolvedValue([
      {
        kind: "capsule",
        label: "widget-capsule",
        title: "番茄悬浮胶囊",
        open: false,
        locked: false,
        opacity: 0.92,
        blur_px: 18,
        x: null,
        y: null,
        width: 260,
        height: 64,
      },
    ]);
    mockApi.autostartGet.mockResolvedValue(false);

    useAppStore.setState({ settingsDrawerOpen: true });
    render(<SettingsAppearanceModal />);

    expect(screen.getByText("明暗模式")).toBeTruthy();
    expect(screen.queryByText("精选预设")).toBeNull();

    // Switch to 提醒 tab
    fireEvent.click(screen.getByRole("tab", { name: "提醒" }));

    await waitFor(() => {
      expect(mockApi.widgetListState).toHaveBeenCalledTimes(1);
      expect(mockApi.autostartGet).toHaveBeenCalledTimes(1);
    });

    // Toggle Pomodoro capsule
    fireEvent.click(screen.getByRole("switch", { name: "番茄悬浮胶囊" }));
    await waitFor(() => {
      expect(mockApi.widgetToggle).toHaveBeenCalledWith("capsule", true);
    });

    // Autostart toggle
    fireEvent.click(screen.getByRole("switch", { name: "开机静默自启" }));
    await waitFor(() => {
      expect(mockApi.autostartSet).toHaveBeenCalledWith(true);
    });

    // 4-way channel choice -> 静音 skips test reminder
    const channelGroup = screen.getByRole("radiogroup", { name: "提醒方式" });
    fireEvent.click(within(channelGroup).getByRole("radio", { name: "静音" }));
    await waitFor(() => {
      expect(usePreferencesStore.getState().reminderSettings.policy).toBe("silent");
    });
    fireEvent.click(screen.getByRole("button", { name: "测试提醒" }));
    await waitFor(() => {
      expect(screen.getByText(/当前为静音模式，已跳过测试提醒/)).toBeTruthy();
    });
    expect(mockApi.reminderTest).not.toHaveBeenCalled();

    // Switch to 两者 -> triggers soft reminder test
    fireEvent.click(within(channelGroup).getByRole("radio", { name: "两者" }));
    await waitFor(() => {
      expect(usePreferencesStore.getState().reminderSettings.policy).toBe("all");
    });
    fireEvent.click(screen.getByRole("button", { name: "测试提醒" }));
    await waitFor(() => {
      expect(mockApi.reminderTest).toHaveBeenCalledWith("soft");
      expect(screen.getByText(/已发送测试提醒/)).toBeTruthy();
    });
  });

  it("SettingsAppearanceModal switches to 导入与备份 tab to preview/import TickTick CSV, ICS, and export/restore JSON backup", async () => {
    const csvContent = "Folder Name,List Name,Title\n工作,研发,完成接口联调";
    const icsContent = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:产品评审\nEND:VEVENT\nEND:VCALENDAR";
    const backupContent = JSON.stringify({ version: 1, tasks: [] });

    mockApi.importTicktickCsvPreview.mockResolvedValue({
      format: "ticktick_csv",
      list_names: ["研发", "生活"],
      total_items: 12,
      subtask_count: 3,
      duplicate_count: 2,
      sample_titles: ["完成接口联调"],
      warnings: ["跳过 1 行无效日期"],
    });
    mockApi.importTicktickCsv.mockResolvedValue({
      imported_lists: 2,
      imported_tasks: 10,
      imported_subtasks: 3,
      skipped_duplicates: 2,
      warnings: [],
    });
    mockApi.importIcsPreview.mockResolvedValue({
      format: "ics",
      list_names: ["工作"],
      total_items: 4,
      subtask_count: 0,
      duplicate_count: 1,
      sample_titles: ["产品评审"],
      warnings: [],
    });
    mockApi.importIcs.mockResolvedValue({
      imported_lists: 0,
      imported_tasks: 3,
      imported_subtasks: 0,
      skipped_duplicates: 1,
      warnings: [],
    });
    mockApi.backupExportJson.mockResolvedValue(backupContent);
    mockApi.backupImportJson.mockImplementation(async (_raw: string, mode: string) => ({
      folders: 1,
      lists: 2,
      tasks: mode === "replace" ? 8 : 5,
      habits: 2,
      habit_logs: 4,
      focus_sessions: 3,
      theme_restored: true,
    }));

    const originalCreateObjectURL = URL.createObjectURL;
    const originalRevokeObjectURL = URL.revokeObjectURL;
    Object.defineProperty(URL, "createObjectURL", {
      configurable: true,
      value: vi.fn(() => "blob:mock-backup"),
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      configurable: true,
      value: vi.fn(),
    });

    try {
      const workList = {
        id: "list-work",
        folder_id: null,
        name: "工作",
        color: "#3b82f6",
        icon: null,
        sort_order: 0,
        created_at: 1735000000000,
        updated_at: 1735000000000,
        deleted_at: null,
      };
      mockApi.listsAll.mockResolvedValue({ folders: [], lists: [workList] });
      useAppStore.setState({
        settingsDrawerOpen: true,
        lists: [workList],
      });

      render(<SettingsAppearanceModal />);
      fireEvent.click(screen.getByRole("tab", { name: /数据与同步/ }));

      // 1. TickTick CSV file pick -> preview -> import
      const csvInput = screen.getByLabelText("选择滴答清单 CSV 文件");
      const csvFile = new File([csvContent], "ticktick.csv", { type: "text/csv" });
      fireEvent.change(csvInput, { target: { files: [csvFile] } });

      await waitFor(() => {
        expect(mockApi.importTicktickCsvPreview).toHaveBeenCalledWith(csvContent);
      });
      const csvPreviewCard = screen.getByTestId("csv-import-preview");
      expect(csvPreviewCard.textContent).toContain("2");
      expect(csvPreviewCard.textContent).toContain("12");
      expect(csvPreviewCard.textContent).toContain("3");
      expect(csvPreviewCard.textContent).toContain("跳过 1 行无效日期");

      mockApi.tasksList.mockClear();
      const csvSection = screen.getByTestId("csv-import-section");
      fireEvent.click(within(csvSection).getByRole("button", { name: "确认导入" }));
      await waitFor(() => {
        expect(mockApi.importTicktickCsv).toHaveBeenCalledWith(csvContent, true);
        expect(mockApi.tasksList).toHaveBeenCalled();
        expect(csvSection.textContent).toContain("10");
      });

      // 2. ICS file pick + target list -> preview -> import
      const icsSection = screen.getByTestId("ics-import-section");
      fireEvent.change(within(icsSection).getByLabelText("目标清单"), {
        target: { value: "list-work" },
      });
      const icsFile = new File([icsContent], "schedule.ics", { type: "text/calendar" });
      fireEvent.change(within(icsSection).getByLabelText("选择 .ics 日历文件"), {
        target: { files: [icsFile] },
      });

      await waitFor(() => {
        expect(mockApi.importIcsPreview).toHaveBeenCalledWith(icsContent, "list-work");
      });

      mockApi.tasksList.mockClear();
      fireEvent.click(within(icsSection).getByRole("button", { name: "确认导入" }));
      await waitFor(() => {
        expect(mockApi.importIcs).toHaveBeenCalledWith(icsContent, "list-work", true);
        expect(mockApi.tasksList).toHaveBeenCalled();
        expect(icsSection.textContent).toContain("3");
      });

      // 3. JSON backup export & merge/replace restore
      const backupSection = screen.getByTestId("json-backup-section");
      fireEvent.click(within(backupSection).getByRole("button", { name: /导出完整备份/ }));
      await waitFor(() => {
        expect(mockApi.backupExportJson).toHaveBeenCalledTimes(1);
        expect(backupSection.textContent).toMatch(/已导出完整备份（faro-backup-\d{4}-\d{2}-\d{2}\.json）/);
      });

      const backupFile = new File([backupContent], "faro-backup.json", {
        type: "application/json",
      });
      fireEvent.change(within(backupSection).getByLabelText("选择备份 JSON 文件"), {
        target: { files: [backupFile] },
      });

      await waitFor(() => {
        expect(backupSection.textContent).toContain("faro-backup.json");
      });

      mockApi.themeGet.mockClear();
      mockApi.localAppearanceGet.mockClear();
      fireEvent.click(within(backupSection).getByRole("button", { name: "合并导入" }));
      await waitFor(() => {
        expect(mockApi.backupImportJson).toHaveBeenCalledWith(backupContent, "merge");
        expect(mockApi.themeGet).toHaveBeenCalledTimes(1);
        expect(mockApi.localAppearanceGet).toHaveBeenCalledTimes(1);
        expect(backupSection.textContent).toContain("5");
      });

      // Replace requires inline confirmation
      mockApi.backupImportJson.mockClear();
      fireEvent.click(within(backupSection).getByRole("button", { name: "覆盖恢复" }));
      expect(mockApi.backupImportJson).not.toHaveBeenCalled();
      fireEvent.click(within(backupSection).getByRole("button", { name: "确认覆盖恢复" }));
      await waitFor(() => {
        expect(mockApi.backupImportJson).toHaveBeenCalledWith(backupContent, "replace");
        expect(backupSection.textContent).toContain("8");
      });
    } finally {
      Object.defineProperty(URL, "createObjectURL", {
        configurable: true,
        value: originalCreateObjectURL,
      });
      Object.defineProperty(URL, "revokeObjectURL", {
        configurable: true,
        value: originalRevokeObjectURL,
      });
    }
  });

  it("PomodoroView header button launches floating capsule widget", async () => {
    render(<PomodoroView />);

    await waitFor(() => {
      expect(screen.getByTestId("pomodoro-view")).toBeTruthy();
    });

    const launchBtn = screen.getByRole("button", { name: /悬浮胶囊/ });
    fireEvent.click(launchBtn);

    await waitFor(() => {
      expect(mockApi.widgetToggle).toHaveBeenCalledWith("capsule", true);
    });
  });
});
