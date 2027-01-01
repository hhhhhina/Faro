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
  deviceReminderSettingsGet: vi.fn(),
  deviceReminderSettingsSave: vi.fn(),
  deviceReminderSettingsReset: vi.fn(),
  reminderTest: vi.fn(),
  syncStatus: vi.fn(),
  syncLanClientStatus: vi.fn(),
  syncLanPairWithHost: vi.fn(),
  syncLanUnpair: vi.fn(),
  syncLanSyncNow: vi.fn(),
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
import { PomodoroView } from "../PomodoroView";
import { SettingsAppearanceModal } from "../SettingsAppearanceModal";
import { SettingsSyncTab } from "../SettingsSyncTab";
import { Sidebar } from "../Sidebar";
import { useAppStore } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import type { FaroAndroidBridgeNative } from "../../lib/androidBridge";

function createMockBridge(overrides: Partial<FaroAndroidBridgeNative> = {}): FaroAndroidBridgeNative {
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
    delete window.FaroAndroidBridge;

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
    mockApi.reminderTest.mockResolvedValue(undefined);
    mockApi.syncStatus.mockResolvedValue({
      device_id: "dev-android-01",
      vault_fingerprint: "FP-ANDROID-01",
      latest_seq: 1,
      lan: {
        running: false,
        port: 0,
        host_addresses: [],
        mdns_service: "_faro._tcp.local.",
        mdns_active: false,
        connected_ws_devices: [],
        active_pairing: null,
      },
      paired_devices: [],
      webdav: {
        enabled: false,
        base_url: "",
        username: "",
        has_password: false,
        remote_root: "/Faro/sync",
        auto_sync_interval_sec: 300,
        last_sync_at: null,
        last_error: null,
      },
    });
    mockApi.syncLanClientStatus.mockResolvedValue({
      paired: false,
      host_device_id: null,
      host_addr: null,
    });
    mockApi.syncLanPairWithHost.mockResolvedValue({
      paired: true,
      host_device_id: "dev-win-host",
      host_addr: "192.168.1.100:47821",
      applied_ops: 2,
    });
    mockApi.syncLanUnpair.mockResolvedValue(true);
    mockApi.syncLanSyncNow.mockResolvedValue({
      paired: true,
      pushed_ops: 1,
      pulled_ops: 2,
      applied_ops: 2,
      latest_host_seq: 10,
    });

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
    delete window.FaroAndroidBridge;
    cleanup();
  });

  it("SettingsAppearanceModal renders HyperOS 4 permission shortcuts in Android mode and routes actions to FaroAndroidBridge", async () => {
    const bridge = createMockBridge();
    window.FaroAndroidBridge = bridge;

    render(<SettingsAppearanceModal open onClose={() => {}} />);
    fireEvent.click(screen.getByRole("tab", { name: "提醒" }));

    const permToggle = await screen.findByRole("button", { name: /澎湃 OS 4 权限状态/ });
    expect(permToggle.getAttribute("aria-expanded")).toBe("true");
    expect(screen.queryByRole("switch", { name: "番茄悬浮胶囊" })).toBeNull();
    expect(screen.queryByRole("switch", { name: "开机静默自启" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "自启动" }));
    fireEvent.click(screen.getByRole("button", { name: "后台弹出" }));
    fireEvent.click(screen.getByRole("button", { name: /精确闹钟/ }));
    fireEvent.click(screen.getByRole("button", { name: /全屏提醒/ }));
    fireEvent.click(screen.getByRole("button", { name: /无限制省电/ }));

    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("autostart");
    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("popup");
    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("exact_alarm");
    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("fullscreen");
    expect(bridge.openHyperOsSetting).toHaveBeenCalledWith("battery");

    const channelGroup = screen.getByRole("radiogroup", { name: "提醒方式" });
    fireEvent.click(within(channelGroup).getByRole("radio", { name: "静音" }));
    await waitFor(() => {
      expect(bridge.rescheduleAlarms).toHaveBeenCalled();
    });

    expect(mockApi.widgetListState).not.toHaveBeenCalled();
    expect(mockApi.autostartGet).not.toHaveBeenCalled();
  });

  it("SettingsAppearanceModal keeps desktop Pomodoro capsule toggle and hides HyperOS guide when not on Android", async () => {
    render(<SettingsAppearanceModal open onClose={() => {}} />);
    fireEvent.click(screen.getByRole("tab", { name: "提醒" }));

    await waitFor(() => {
      expect(screen.getByRole("switch", { name: "番茄悬浮胶囊" })).toBeTruthy();
      expect(screen.getByRole("switch", { name: "开机静默自启" })).toBeTruthy();
    });
    expect(screen.queryByRole("button", { name: /澎湃 OS 4 权限状态/ })).toBeNull();
    expect(mockApi.widgetListState).toHaveBeenCalled();
    expect(mockApi.autostartGet).toHaveBeenCalled();
  });

  it("App switches activeView to focus timer when receiving faro:open-view CustomEvent", async () => {
    const bridge = createMockBridge();
    window.FaroAndroidBridge = bridge;

    render(<App />);
    expect(useAppStore.getState().activeView.key).toBe("today");

    await act(async () => {
      window.dispatchEvent(
        new CustomEvent("faro:open-view", { detail: { view: "pomodoro" } }),
      );
    });

    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "focus",
        tab: "timer",
      });
    });
  });

  it("App consumes cold-launch pending view and debounces rescheduleAndroidAlarms on data changes", async () => {
    const bridge = createMockBridge({
      consumePendingView: vi.fn(() => "pomodoro"),
    });
    window.FaroAndroidBridge = bridge;

    render(<App />);

    await waitFor(() => {
      expect(bridge.consumePendingView).toHaveBeenCalledTimes(1);
      expect(useAppStore.getState().activeView).toEqual({
        key: "focus",
        tab: "timer",
      });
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

  it("SettingsSyncTab renders Android LAN client pairing card, parses QR payload, pairs, syncs, unpairs, and calls rescheduleAlarms", async () => {
    const bridge = createMockBridge();
    window.FaroAndroidBridge = bridge;

    render(<SettingsSyncTab />);

    const card = await screen.findByTestId("android-lan-client-card");
    expect(card).toBeTruthy();
    expect(within(card).getByText("连接 Windows 局域网同步主机")).toBeTruthy();
    expect(screen.queryByTestId("lan-sync-section")).toBeNull();

    fireEvent.change(within(card).getByLabelText("粘贴配对二维码内容"), {
      target: {
        value: JSON.stringify({
          host: "192.168.1.100",
          port: 47821,
          code_6: "482913",
        }),
      },
    });
    expect((within(card).getByLabelText("主机地址") as HTMLInputElement).value).toBe(
      "192.168.1.100:47821",
    );
    expect((within(card).getByLabelText("6 位配对码") as HTMLInputElement).value).toBe(
      "482913",
    );

    fireEvent.click(within(card).getByRole("button", { name: "配对并同步" }));
    await waitFor(() => {
      expect(mockApi.syncLanPairWithHost).toHaveBeenCalledWith(
        "192.168.1.100:47821",
        "482913",
        null,
        null,
      );
      expect(bridge.rescheduleAlarms).toHaveBeenCalledTimes(1);
      expect(within(card).getByText(/已配对主机: 192\.168\.1\.100:47821/)).toBeTruthy();
    });

    fireEvent.click(within(card).getByRole("button", { name: "立即同步" }));
    await waitFor(() => {
      expect(mockApi.syncLanSyncNow).toHaveBeenCalledTimes(1);
      expect(bridge.rescheduleAlarms).toHaveBeenCalledTimes(2);
    });

    fireEvent.click(within(card).getByRole("button", { name: "解除配对" }));
    await waitFor(() => {
      expect(mockApi.syncLanUnpair).toHaveBeenCalledTimes(1);
      expect(bridge.rescheduleAlarms).toHaveBeenCalledTimes(3);
      expect(within(card).getByRole("button", { name: "配对并同步" })).toBeTruthy();
    });
  });

  it("hides desktop window controls in Sidebar and floating capsule button in PomodoroView on Android", () => {
    window.FaroAndroidBridge = createMockBridge();

    const { unmount } = render(<Sidebar />);
    expect(screen.queryByRole("button", { name: "最小化窗口" })).toBeNull();
    expect(screen.queryByRole("button", { name: "最大化或还原窗口" })).toBeNull();
    expect(screen.queryByRole("button", { name: "关闭窗口" })).toBeNull();
    unmount();

    render(<PomodoroView />);
    expect(screen.queryByRole("button", { name: /悬浮胶囊/ })).toBeNull();
  });

  it("App refreshes store and appearance when receiving faro:android-resume event", async () => {
    window.FaroAndroidBridge = createMockBridge();
    render(<App />);

    await waitFor(() => {
      expect(mockApi.tasksList).toHaveBeenCalled();
    });
    const beforeVersion = useAppStore.getState().dataVersion;
    mockApi.tasksList.mockClear();
    mockApi.themeGet.mockClear();

    await act(async () => {
      window.dispatchEvent(new CustomEvent("faro:android-resume"));
    });

    await waitFor(() => {
      expect(useAppStore.getState().dataVersion).toBeGreaterThan(beforeVersion);
      expect(mockApi.tasksList).toHaveBeenCalled();
      expect(mockApi.themeGet).toHaveBeenCalled();
    });
  });
});
