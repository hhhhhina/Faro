import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

const mockApi = vi.hoisted(() => ({
  listsAll: vi.fn(),
  tagsList: vi.fn(),
  tasksList: vi.fn(),
  taskGet: vi.fn(),
  eisenhowerList: vi.fn(),
  calendarRange: vi.fn(),
  habitsStatus: vi.fn(),
  focusStats: vi.fn(),
  focusRuntimeGet: vi.fn(),
  undoHistory: vi.fn(),
  themeGet: vi.fn(),
  themeSave: vi.fn(),
  localAppearanceGet: vi.fn(),
  localAppearanceSave: vi.fn(),
  widgetListState: vi.fn(),
  widgetToggle: vi.fn(),
  widgetSetLocked: vi.fn(),
  autostartGet: vi.fn(),
  autostartSet: vi.fn(),
  quickCaptureToggle: vi.fn(),
  deviceReminderPolicyGet: vi.fn(),
  deviceReminderPolicySet: vi.fn(),
  reminderTest: vi.fn(),
}));

const dataChangedCallbacks = vi.hoisted(() => ({
  listeners: [] as Array<() => void>,
}));

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    hasTauriRuntime: () => false,
    onDataChanged: vi.fn(async (cb: () => void) => {
      dataChangedCallbacks.listeners.push(cb);
      return () => {
        dataChangedCallbacks.listeners = dataChangedCallbacks.listeners.filter((fn) => fn !== cb);
      };
    }),
    onFocusSync: vi.fn(async () => () => {}),
    onWidgetStyleChanged: vi.fn(async () => () => {}),
  };
});

import { App } from "../../App";
import { SettingsDesktopTab } from "../SettingsDesktopTab";
import { useAppStore } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import type { DidaAndroidBridgeNative } from "../../lib/androidBridge";

function createMockBridge(overrides: Partial<DidaAndroidBridgeNative> = {}): DidaAndroidBridgeNative {
  return {
    getPermissionStatus: vi.fn(() =>
      JSON.stringify({
        platform: "android",
        isHyperOs: true,
        manufacturer: "Xiaomi",
        sdkInt: 35,
        exactAlarmGranted: true,
        notificationsGranted: true,
        fullScreenIntentGranted: false,
        batteryOptimizationIgnored: false,
      }),
    ),
    openHyperOsSetting: vi.fn(() => true),
    rescheduleAlarms: vi.fn(() => true),
    triggerTestAlarm: vi.fn(() => true),
    consumePendingView: vi.fn(() => ""),
    ...overrides,
  };
}

describe("HyperOS 4 permission guide, Android bridge & deep-link wiring", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    dataChangedCallbacks.listeners = [];
    delete window.DidaAndroidBridge;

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
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG });
    mockApi.themeSave.mockImplementation(async (cfg) => cfg);
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);
    mockApi.widgetListState.mockResolvedValue([]);
    mockApi.autostartGet.mockResolvedValue(false);
    mockApi.deviceReminderPolicyGet.mockResolvedValue("all");
    mockApi.deviceReminderPolicySet.mockImplementation(async (policy) => policy);
    mockApi.reminderTest.mockResolvedValue(undefined);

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
    delete window.DidaAndroidBridge;
    cleanup();
  });

  it("SettingsDesktopTab renders HyperOS 4 permission checklist in Android mode and routes actions to DidaAndroidBridge", async () => {
    const bridge = createMockBridge();
    window.DidaAndroidBridge = bridge;

    render(<SettingsDesktopTab />);

    const guide = await screen.findByTestId("hyperos-permission-guide");
    expect(guide).toBeTruthy();
    expect(screen.queryByText("桌面悬浮胶囊")).toBeNull();
    expect(screen.queryByText("开机自动启动")).toBeNull();

    const autostartItem = screen.getByTestId("hyperos-item-autostart");
    const exactAlarmItem = screen.getByTestId("hyperos-item-exact-alarm");
    const fullscreenItem = screen.getByTestId("hyperos-item-fullscreen");
    const batteryItem = screen.getByTestId("hyperos-item-battery");

    expect(within(exactAlarmItem).getByText("已就绪")).toBeTruthy();
    expect(within(fullscreenItem).getByText("去开启")).toBeTruthy();
    expect(within(batteryItem).getAllByText("去开启").length).toBeGreaterThanOrEqual(1);

    fireEvent.click(within(autostartItem).getByRole("button", { name: "自启动" }));
    fireEvent.click(within(autostartItem).getByRole("button", { name: "后台弹出" }));
    fireEvent.click(within(exactAlarmItem).getByRole("button", { name: "查看设置" }));
    fireEvent.click(within(fullscreenItem).getByRole("button", { name: "全屏提醒" }));
    fireEvent.click(within(batteryItem).getByRole("button", { name: "去开启" }));

    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("autostart");
    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("popup");
    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("exact_alarm");
    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("fullscreen");
    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("battery");

    fireEvent.click(screen.getByRole("radio", { name: /仅轻提醒/ }));
    await waitFor(() => {
      expect(mockApi.deviceReminderPolicySet).toHaveBeenCalledWith("soft_only");
      expect(bridge.rescheduleAlarms).toHaveBeenCalled();
    });

    fireEvent.click(screen.getByRole("button", { name: "测试强提醒" }));
    await waitFor(() => {
      expect(bridge.triggerTestAlarm).toHaveBeenCalledWith("strong");
    });
    expect(mockApi.reminderTest).not.toHaveBeenCalled();
    expect(mockApi.widgetListState).not.toHaveBeenCalled();
    expect(mockApi.autostartGet).not.toHaveBeenCalled();
  });

  it("SettingsDesktopTab keeps desktop Pomodoro capsule controls and hides HyperOS guide when not on Android", async () => {
    render(<SettingsDesktopTab />);

    await waitFor(() => {
      expect(screen.getByText("桌面悬浮胶囊")).toBeTruthy();
      expect(screen.getByTestId("widget-card-capsule")).toBeTruthy();
    });
    expect(screen.queryByTestId("hyperos-permission-guide")).toBeNull();
    expect(mockApi.widgetListState).toHaveBeenCalled();
    expect(mockApi.autostartGet).toHaveBeenCalled();
  });

  it("App switches activeView to pomodoro when receiving dida:open-view CustomEvent", async () => {
    const bridge = createMockBridge();
    window.DidaAndroidBridge = bridge;

    render(<App />);
    expect(useAppStore.getState().activeView.key).toBe("today");

    await act(async () => {
      window.dispatchEvent(
        new CustomEvent("dida:open-view", { detail: { view: "pomodoro" } }),
      );
    });

    await waitFor(() => {
      expect(useAppStore.getState().activeView.key).toBe("pomodoro");
    });
  });

  it("App consumes cold-launch pending view and debounces rescheduleAndroidAlarms on data changes", async () => {
    const bridge = createMockBridge({
      consumePendingView: vi.fn(() => "pomodoro"),
    });
    window.DidaAndroidBridge = bridge;

    render(<App />);

    await waitFor(() => {
      expect(bridge.consumePendingView).toHaveBeenCalledTimes(1);
      expect(useAppStore.getState().activeView.key).toBe("pomodoro");
    });

    await waitFor(() => {
      expect(dataChangedCallbacks.listeners.length).toBeGreaterThan(0);
    });

    vi.useFakeTimers();
    try {
      act(() => {
        dataChangedCallbacks.listeners.forEach((cb) => cb());
        dataChangedCallbacks.listeners.forEach((cb) => cb());
      });
      expect(bridge.rescheduleAlarms).not.toHaveBeenCalled();

      act(() => {
        vi.advanceTimersByTime(260);
      });
      expect(bridge.rescheduleAlarms).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });
});
