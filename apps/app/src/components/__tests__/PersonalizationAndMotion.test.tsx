import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

const mockApi = vi.hoisted(() => ({
  listsAll: vi.fn(),
  tagsList: vi.fn(),
  tasksList: vi.fn(),
  taskGet: vi.fn(),
  taskCreate: vi.fn(),
  taskUpdate: vi.fn(),
  taskComplete: vi.fn(),
  occurrenceOverride: vi.fn(),
  occurrenceComplete: vi.fn(),
  habitCheckin: vi.fn(),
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
  economySummary: vi.fn(),
  appPreferencesGet: vi.fn(),
  appPreferencesSave: vi.fn(),
  appPreferencesReset: vi.fn(),
  quickCaptureParse: vi.fn(),
  quickCaptureSubmit: vi.fn(),
  deviceReminderSettingsGet: vi.fn(),
  deviceReminderSettingsSave: vi.fn(),
  deviceReminderSettingsReset: vi.fn(),
  reminderSoundImport: vi.fn(),
  reminderSoundReadDataUrl: vi.fn(),
  reminderSoundClear: vi.fn(),
  widgetListState: vi.fn(),
  widgetToggle: vi.fn(),
  widgetSetLocked: vi.fn(),
  quickCaptureToggle: vi.fn(),
  autostartGet: vi.fn(),
  autostartSet: vi.fn(),
  deviceReminderPolicyGet: vi.fn(),
  deviceReminderPolicySet: vi.fn(),
  reminderTest: vi.fn(),
  reminderActiveAlert: vi.fn(),
  reminderStartFocus: vi.fn(),
  reminderStartIcebreaker: vi.fn(),
  reminderSnooze: vi.fn(),
  reminderDismiss: vi.fn(),
  backupExportJson: vi.fn(),
  backupImportJson: vi.fn(),
  syncStatus: vi.fn(),
  syncLanClientStatus: vi.fn(),
  syncLanPairWithHost: vi.fn(),
  syncLanSyncNow: vi.fn(),
  syncLanUnpair: vi.fn(),
}));

const tauriInvokeMock = vi.hoisted(() => vi.fn());
const mockCurrentWindow = vi.hoisted(() => ({
  close: vi.fn(async () => {}),
  hide: vi.fn(async () => {}),
}));
const runtimeState = vi.hoisted(() => ({
  hasTauri: false,
}));

const eventListeners = vi.hoisted(() => ({
  dataChanged: [] as Array<() => void>,
  widgetStyleChanged: [] as Array<(kind: string) => void>,
  strongAlert: [] as Array<(reminder: unknown) => void>,
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => mockCurrentWindow,
}));

vi.mock("@tauri-apps/api/core", async () => {
  const actual = await vi.importActual<typeof import("@tauri-apps/api/core")>(
    "@tauri-apps/api/core",
  );
  return {
    ...actual,
    invoke: tauriInvokeMock,
  };
});

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    hasTauriRuntime: () => runtimeState.hasTauri,
    onDataChanged: vi.fn(async (cb: () => void) => {
      eventListeners.dataChanged.push(cb);
      return () => {
        eventListeners.dataChanged = eventListeners.dataChanged.filter((fn) => fn !== cb);
      };
    }),
    onFocusSync: vi.fn(async () => () => {}),
    onWidgetStyleChanged: vi.fn(async (cb: (kind: string) => void) => {
      eventListeners.widgetStyleChanged.push(cb);
      return () => {
        eventListeners.widgetStyleChanged = eventListeners.widgetStyleChanged.filter(
          (fn) => fn !== cb,
        );
      };
    }),
    onStrongAlert: vi.fn(async (cb: (reminder: unknown) => void) => {
      eventListeners.strongAlert.push(cb);
      return () => {
        eventListeners.strongAlert = eventListeners.strongAlert.filter((fn) => fn !== cb);
      };
    }),
  };
});

import { App } from "../../App";
import { CalendarView } from "../calendar/CalendarView";
import { DeskCalendarCard } from "../DeskCalendarCard";
import { SettingsAiMemoryTab } from "../SettingsAiMemoryTab";
import { SettingsAppearanceModal } from "../SettingsAppearanceModal";
import { SettingsBackupTab } from "../SettingsBackupTab";
import { SettingsDesktopTab } from "../SettingsDesktopTab";
import { SettingsSyncTab } from "../SettingsSyncTab";
import { TaskComposerCard } from "../TaskComposerCard";
import { TaskDetailDrawer } from "../TaskDetailDrawer";
import { QuickCaptureBar } from "../../widgets/QuickCaptureBar";
import { StrongAlertWindow } from "../../widgets/StrongAlertWindow";
import {
  createDayFlipVariants,
  createDayFoldShadowVariants,
  createMonthSlideVariants,
  createPageTransitionVariants,
  DeskCalendarFlip,
  getViewOrderIndex,
  resolveMotionProfile,
} from "../MotionPrimitives";
import {
  getHyperOsPermissionStatus,
  listAndroidWritableCalendars,
  requestAndroidCalendarPermissions,
  triggerAndroidCalendarSync,
  type FaroAndroidBridgeNative,
} from "../../lib/androidBridge";
import {
  playReminderSound,
  REMINDER_SOUND_LABELS,
} from "../../lib/reminderSounds";
import type {
  AppPreferences,
  DeviceReminderSettings,
  DueReminder,
  ReminderSoundPreset,
} from "../../lib/api";
import { useAppStore } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import {
  DEFAULT_APP_PREFERENCES,
  DEFAULT_DEVICE_REMINDER_SETTINGS,
  usePreferencesStore,
} from "../../stores/preferencesStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  resolveWallpaperCssValue,
  useThemeStore,
} from "../../stores/themeStore";

function createFakeAudioContext() {
  const oscillators: Array<{
    type: OscillatorType;
    frequency: { setValueAtTime: ReturnType<typeof vi.fn>; exponentialRampToValueAtTime: ReturnType<typeof vi.fn> };
    connect: ReturnType<typeof vi.fn>;
    disconnect: ReturnType<typeof vi.fn>;
    start: ReturnType<typeof vi.fn>;
    stop: ReturnType<typeof vi.fn>;
  }> = [];
  const gains: Array<{
    gain: {
      value: number;
      setValueAtTime: ReturnType<typeof vi.fn>;
      linearRampToValueAtTime: ReturnType<typeof vi.fn>;
      exponentialRampToValueAtTime: ReturnType<typeof vi.fn>;
    };
    connect: ReturnType<typeof vi.fn>;
    disconnect: ReturnType<typeof vi.fn>;
  }> = [];
  const ctx = {
    currentTime: 0,
    state: "running" as AudioContextState,
    destination: { kind: "destination" },
    resume: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
    createOscillator: vi.fn(() => {
      const osc = {
        type: "sine" as OscillatorType,
        frequency: {
          setValueAtTime: vi.fn(),
          exponentialRampToValueAtTime: vi.fn(),
        },
        connect: vi.fn(),
        disconnect: vi.fn(),
        start: vi.fn(),
        stop: vi.fn(),
      };
      oscillators.push(osc);
      return osc;
    }),
    createGain: vi.fn(() => {
      const g = {
        gain: {
          value: 1,
          setValueAtTime: vi.fn(),
          linearRampToValueAtTime: vi.fn(),
          exponentialRampToValueAtTime: vi.fn(),
        },
        connect: vi.fn(),
        disconnect: vi.fn(),
      };
      gains.push(g);
      return g;
    }),
  };
  const AudioContextCtor = vi.fn(() => ctx);
  return { AudioContextCtor, ctx, oscillators, gains };
}

function makeBridge(
  overrides: Partial<FaroAndroidBridgeNative> = {},
): FaroAndroidBridgeNative {
  return {
    getPermissionStatus: vi.fn(() =>
      JSON.stringify({
        platform: "android",
        isHyperOs: true,
        manufacturer: "Xiaomi",
        sdkInt: 35,
        exactAlarmGranted: true,
        notificationsGranted: true,
        fullScreenIntentGranted: true,
        batteryOptimizationIgnored: true,
        calendarGranted: true,
      }),
    ),
    openHyperOsSetting: vi.fn(() => true),
    rescheduleAlarms: vi.fn(() => true),
    triggerTestAlarm: vi.fn(() => true),
    consumePendingView: vi.fn(() => ""),
    requestCalendarPermissions: vi.fn(() => true),
    listWritableCalendars: vi.fn(() =>
      JSON.stringify([
        { id: 7, displayName: "小米日历", accountName: "local", isPrimary: true },
        { id: 9, displayName: "工作日程", accountName: "work@local", isPrimary: false },
      ]),
    ),
    triggerCalendarSync: vi.fn(() => true),
    ...overrides,
  };
}

describe("API layer, preferencesStore, reminderSounds & fluid motion", () => {
  const originalAudioContext = globalThis.AudioContext;
  const originalWebkitAudioContext = (globalThis as { webkitAudioContext?: unknown })
    .webkitAudioContext;
  const originalAudio = globalThis.Audio;

  beforeEach(() => {
    vi.clearAllMocks();
    eventListeners.dataChanged = [];
    eventListeners.widgetStyleChanged = [];
    delete window.FaroAndroidBridge;
    if (window.localStorage && typeof window.localStorage.clear === "function") {
      window.localStorage.clear();
    }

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
    mockApi.economySummary.mockResolvedValue({
      spend_balance: 0,
      dream_balance: 0,
      pending_hold_balance: 0,
      wip_open_count: 0,
      wip_overloaded: false,
      today_combo_count: 0,
      today_l1_quick_count: 0,
      locked_t3_wish: null,
      t3_progress_pct: 0,
    });
    mockApi.appPreferencesGet.mockResolvedValue({
      ...DEFAULT_APP_PREFERENCES,
      reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
    });
    mockApi.appPreferencesSave.mockImplementation(async (prefs: AppPreferences) => ({
      ...prefs,
      reminder_snooze_presets: [...new Set(prefs.reminder_snooze_presets)],
    }));
    mockApi.appPreferencesReset.mockResolvedValue({
      ...DEFAULT_APP_PREFERENCES,
      reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
    });
    mockApi.deviceReminderSettingsGet.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
    });
    mockApi.deviceReminderSettingsSave.mockImplementation(
      async (settings: DeviceReminderSettings) => ({
        ...settings,
        sound_volume: Math.min(1, Math.max(0, settings.sound_volume)),
      }),
    );
    mockApi.deviceReminderSettingsReset.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
    });
    mockApi.reminderSoundImport.mockImplementation(
      async (filename: string, _bytesBase64: string) => ({
        ...DEFAULT_DEVICE_REMINDER_SETTINGS,
        sound_preset: "custom",
        custom_sound_file: filename,
        custom_sound_name: filename,
      }),
    );
    mockApi.reminderSoundClear.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      custom_sound_file: null,
      custom_sound_name: null,
    });

    usePreferencesStore.setState({
      preferences: {
        ...DEFAULT_APP_PREFERENCES,
        reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
      },
      reminderSettings: { ...DEFAULT_DEVICE_REMINDER_SETTINGS },
      loaded: false,
      saving: false,
      error: null,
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
      undoDrawerOpen: false,
      settingsDrawerOpen: false,
      dataVersion: 0,
      todayCompletedCount: 0,
      todayDate: "2026-12-30",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
    delete window.FaroAndroidBridge;
    if (originalAudioContext === undefined) {
      delete (globalThis as { AudioContext?: unknown }).AudioContext;
    } else {
      globalThis.AudioContext = originalAudioContext;
    }
    if (originalWebkitAudioContext === undefined) {
      delete (globalThis as { webkitAudioContext?: unknown }).webkitAudioContext;
    } else {
      (globalThis as { webkitAudioContext?: unknown }).webkitAudioContext =
        originalWebkitAudioContext;
    }
    if (originalAudio === undefined) {
      delete (globalThis as { Audio?: unknown }).Audio;
    } else {
      globalThis.Audio = originalAudio;
    }
    vi.useRealTimers();
  });

  it("preferencesStore loads, patches, resets, and syncs live on data-changed", async () => {
    expect(DEFAULT_APP_PREFERENCES.reminder_title_template).toBe("Faro 提醒 · {{任务名}}");
    expect(DEFAULT_APP_PREFERENCES.reminder_body_template).toBe("{{自定义语}}");
    expect(DEFAULT_APP_PREFERENCES.reminder_snooze_presets).toEqual([10, 20, 30, 60]);
    expect(DEFAULT_APP_PREFERENCES.animation_level).toBe("smooth");
    expect(DEFAULT_APP_PREFERENCES.desk_calendar_mode).toBe("day");
    expect(DEFAULT_DEVICE_REMINDER_SETTINGS.sound_preset).toBe("chime_soft");
    expect(DEFAULT_DEVICE_REMINDER_SETTINGS.strong_sound_preset).toBe("alarm_pulse");

    mockApi.appPreferencesGet.mockResolvedValueOnce({
      ...DEFAULT_APP_PREFERENCES,
      animation_level: "vivid",
      default_focus_minutes: 45,
    });
    mockApi.deviceReminderSettingsGet.mockResolvedValueOnce({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      sound_volume: 0.65,
      android_calendar_sync_enabled: true,
    });

    await usePreferencesStore.getState().loadAll();
    expect(usePreferencesStore.getState().loaded).toBe(true);
    expect(usePreferencesStore.getState().preferences.animation_level).toBe("vivid");
    expect(usePreferencesStore.getState().preferences.default_focus_minutes).toBe(45);
    expect(usePreferencesStore.getState().reminderSettings.sound_volume).toBe(0.65);

    // Patch optimistically & commit server-normalized response
    const saved = await usePreferencesStore.getState().updatePreferences({
      animation_level: "minimal",
      reminder_snooze_presets: [5, 10, 10, 25],
    });
    expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
      expect.objectContaining({
        animation_level: "minimal",
        default_focus_minutes: 45,
      }),
    );
    expect(saved.reminder_snooze_presets).toEqual([5, 10, 25]);
    expect(usePreferencesStore.getState().preferences.reminder_snooze_presets).toEqual([
      5, 10, 25,
    ]);

    // Roll back on save failure
    mockApi.appPreferencesSave.mockRejectedValueOnce(new Error("save boom"));
    await expect(
      usePreferencesStore.getState().updatePreferences({ default_focus_minutes: 999 }),
    ).rejects.toThrow("save boom");
    expect(usePreferencesStore.getState().preferences.default_focus_minutes).toBe(45);
    expect(usePreferencesStore.getState().error).toContain("save boom");
    usePreferencesStore.getState().clearError();
    expect(usePreferencesStore.getState().error).toBeNull();

    // Reset preferences
    await usePreferencesStore.getState().resetPreferences();
    expect(mockApi.appPreferencesReset).toHaveBeenCalledTimes(1);
    expect(usePreferencesStore.getState().preferences.animation_level).toBe("smooth");

    // Reminder settings update, import, clear, reset
    const updatedReminder = await usePreferencesStore.getState().updateReminderSettings({
      sound_preset: "bell_crisp",
      sound_volume: 1.5,
    });
    expect(updatedReminder.sound_volume).toBe(1);
    expect(usePreferencesStore.getState().reminderSettings.sound_preset).toBe("bell_crisp");

    const imported = await usePreferencesStore
      .getState()
      .importCustomSound("gong.mp3", "YWJj");
    expect(mockApi.reminderSoundImport).toHaveBeenCalledWith("gong.mp3", "YWJj");
    expect(imported.custom_sound_name).toBe("gong.mp3");

    const cleared = await usePreferencesStore.getState().clearCustomSound();
    expect(mockApi.reminderSoundClear).toHaveBeenCalledTimes(1);
    expect(cleared.custom_sound_file).toBeNull();

    await usePreferencesStore.getState().resetReminderSettings();
    expect(mockApi.deviceReminderSettingsReset).toHaveBeenCalledTimes(1);
    expect(usePreferencesStore.getState().reminderSettings.sound_preset).toBe("chime_soft");

    // Live sync inside <App /> on data-changed + widget-style-changed + Android calendar sync
    const bridge = makeBridge();
    window.FaroAndroidBridge = bridge;
    render(<App />);

    await waitFor(() => {
      expect(eventListeners.dataChanged.length).toBeGreaterThan(0);
    });
    mockApi.appPreferencesGet.mockClear();
    mockApi.deviceReminderSettingsGet.mockClear();

    mockApi.appPreferencesGet.mockResolvedValue({
      ...DEFAULT_APP_PREFERENCES,
      animation_level: "minimal",
    });

    vi.useFakeTimers();
    act(() => {
      eventListeners.dataChanged.forEach((cb) => cb());
    });
    expect(mockApi.appPreferencesGet).toHaveBeenCalledTimes(1);
    expect(mockApi.deviceReminderSettingsGet).toHaveBeenCalledTimes(1);

    act(() => {
      vi.advanceTimersByTime(260);
    });
    expect(bridge.rescheduleAlarms).toHaveBeenCalledTimes(1);
    expect(bridge.triggerCalendarSync).toHaveBeenCalledTimes(1);

    vi.useRealTimers();
    await waitFor(() => {
      expect(usePreferencesStore.getState().preferences.animation_level).toBe("minimal");
    });

    mockApi.appPreferencesGet.mockClear();
    act(() => {
      eventListeners.widgetStyleChanged.forEach((cb) => cb("capsule"));
    });
    expect(mockApi.appPreferencesGet).toHaveBeenCalledTimes(1);
  });

  it("reminderSounds plays all 5 presets without throwing, respects silent, and plays custom Audio data URL with clamped volume", () => {
    const expectedLabels: Record<ReminderSoundPreset, string> = {
      chime_soft: "澄屿柔铃",
      bell_crisp: "清脆风铃",
      marimba: "木琴节拍",
      zen_bowl: "静心颂钵",
      alarm_pulse: "紧迫脉冲",
      custom: "本地自定义音频",
      silent: "静音",
    };
    for (const [preset, label] of Object.entries(expectedLabels)) {
      expect(REMINDER_SOUND_LABELS[preset as ReminderSoundPreset].label).toBe(label);
    }

    const fake = createFakeAudioContext();
    (globalThis as { AudioContext?: unknown }).AudioContext = fake.AudioContextCtor;

    const presets: ReminderSoundPreset[] = [
      "chime_soft",
      "bell_crisp",
      "marimba",
      "zen_bowl",
      "alarm_pulse",
    ];
    for (const preset of presets) {
      const stop = playReminderSound(preset, 0.7);
      expect(typeof stop).toBe("function");
      stop();
    }
    expect(fake.AudioContextCtor).toHaveBeenCalledTimes(5);
    expect(fake.oscillators.length).toBeGreaterThanOrEqual(5);
    expect(fake.oscillators.every((osc) => osc.start.mock.calls.length === 1)).toBe(true);
    expect(fake.oscillators.every((osc) => osc.stop.mock.calls.length >= 1)).toBe(true);
    expect(fake.ctx.close).toHaveBeenCalledTimes(5);

    // Silent & zero volume produce no AudioContext
    fake.AudioContextCtor.mockClear();
    const stopSilent = playReminderSound("silent", 0.9);
    const stopZero = playReminderSound("chime_soft", 0);
    stopSilent();
    stopZero();
    expect(fake.AudioContextCtor).not.toHaveBeenCalled();

    // Missing AudioContext does not throw
    delete (globalThis as { AudioContext?: unknown }).AudioContext;
    delete (globalThis as { webkitAudioContext?: unknown }).webkitAudioContext;
    expect(() => playReminderSound("chime_soft", 0.8)()).not.toThrow();

    // Custom audio with clamped volume & clean teardown
    const audioInstance = {
      volume: 0,
      currentTime: 3.2,
      play: vi.fn(async () => {}),
      pause: vi.fn(),
    };
    const AudioCtor = vi.fn(() => audioInstance);
    (globalThis as { Audio?: unknown }).Audio = AudioCtor;

    const stopCustom = playReminderSound(
      "custom",
      1.8,
      "data:audio/mpeg;base64,SUQz",
    );
    expect(AudioCtor).toHaveBeenCalledWith("data:audio/mpeg;base64,SUQz");
    expect(audioInstance.volume).toBe(1);
    expect(audioInstance.play).toHaveBeenCalledTimes(1);
    stopCustom();
    expect(audioInstance.pause).toHaveBeenCalledTimes(1);
    expect(audioInstance.currentTime).toBe(0);

    // Custom without URL falls back gracefully to chime_soft
    const fallbackFake = createFakeAudioContext();
    (globalThis as { AudioContext?: unknown }).AudioContext = fallbackFake.AudioContextCtor;
    AudioCtor.mockClear();
    const stopFallback = playReminderSound("custom", 0.5, null);
    expect(AudioCtor).not.toHaveBeenCalled();
    expect(fallbackFake.AudioContextCtor).toHaveBeenCalledTimes(1);
    stopFallback();
  });

  it("App view transitions compute nav direction cleanly and respect minimal animation_level", async () => {
    expect(getViewOrderIndex("today")).toBe(0);
    expect(getViewOrderIndex("habits")).toBe(0);
    expect(getViewOrderIndex("calendar")).toBe(1);
    expect(getViewOrderIndex("eisenhower")).toBe(2);
    expect(getViewOrderIndex("pomodoro")).toBe(3);
    expect(getViewOrderIndex("wishes")).toBe(4);
    expect(getViewOrderIndex("completed")).toBe(5);
    expect(getViewOrderIndex("trash")).toBe(6);

    const minimal = resolveMotionProfile("minimal");
    expect(minimal.effectiveLevel).toBe("minimal");
    expect(minimal.pageOffsetPx).toBe(0);
    expect(minimal.pageScale).toBe(1);
    expect(minimal.dayFlipDeg).toBe(0);
    expect(minimal.monthSlidePx).toBe(0);
    expect(minimal.showFoldShadow).toBe(false);

    const reduced = resolveMotionProfile("vivid", true);
    expect(reduced.effectiveLevel).toBe("minimal");
    expect(reduced.showFoldShadow).toBe(false);

    const smooth = resolveMotionProfile("smooth");
    expect(smooth.pageOffsetPx).toBe(18);
    expect(smooth.dayFlipDeg).toBe(16);
    expect(smooth.monthSlidePx).toBe(26);
    expect(smooth.showFoldShadow).toBe(true);

    const vivid = resolveMotionProfile("vivid");
    expect(vivid.pageOffsetPx).toBe(30);
    expect(vivid.dayFlipDeg).toBe(28);
    expect(vivid.monthSlidePx).toBe(40);
    expect(vivid.showFoldShadow).toBe(true);

    render(<App />);
    const stage = await screen.findByTestId("view-transition-stage");
    expect(stage.getAttribute("data-animation-level")).toBe("smooth");
    expect(stage.getAttribute("data-nav-direction")).toBe("1");
    expect(stage.style.filter).toBe("");

    await act(async () => {
      await useAppStore.getState().setActiveView({ key: "calendar" });
    });
    await waitFor(() => {
      expect(screen.getByTestId("view-transition-stage").getAttribute("data-nav-direction")).toBe(
        "1",
      );
    });

    await act(async () => {
      await useAppStore.getState().setActiveView({ key: "pomodoro" });
    });
    await waitFor(() => {
      expect(screen.getByTestId("view-transition-stage").getAttribute("data-nav-direction")).toBe(
        "1",
      );
    });

    await act(async () => {
      await useAppStore.getState().setActiveView({ key: "eisenhower" });
    });
    await waitFor(() => {
      expect(screen.getByTestId("view-transition-stage").getAttribute("data-nav-direction")).toBe(
        "-1",
      );
    });

    // Respect minimal animation_level dynamically
    await act(async () => {
      usePreferencesStore.setState((s) => ({
        preferences: { ...s.preferences, animation_level: "minimal" },
      }));
    });
    await waitFor(() => {
      const updated = screen.getByTestId("view-transition-stage");
      expect(updated.getAttribute("data-animation-level")).toBe("minimal");
      expect(updated.style.filter).toBe("");
    });
  });

  it("androidBridge exposes calendar permission & sync helpers and DeskCalendarFlip supports day/month variants", async () => {
    const bridge = makeBridge();
    window.FaroAndroidBridge = bridge;

    const status = getHyperOsPermissionStatus();
    expect(status?.calendarGranted).toBe(true);
    expect(requestAndroidCalendarPermissions()).toBe(true);
    expect(listAndroidWritableCalendars()).toEqual([
      { id: 7, displayName: "小米日历", accountName: "local", isPrimary: true },
      { id: 9, displayName: "工作日程", accountName: "work@local", isPrimary: false },
    ]);
    expect(triggerAndroidCalendarSync()).toBe(true);

    // Dynamic variant functions invert initial & exit vectors when custom flips 1 -> -1
    const smoothProfile = resolveMotionProfile("smooth");
    const pageVars = createPageTransitionVariants(smoothProfile);
    const pageInitFwd = (pageVars.initial as (dir: -1 | 1) => { x: number })(1);
    const pageInitRev = (pageVars.initial as (dir: -1 | 1) => { x: number })(-1);
    expect(pageInitFwd.x).toBeGreaterThan(0);
    expect(pageInitRev.x).toBeLessThan(0);
    expect(pageInitFwd.x).toBe(-pageInitRev.x);
    const pageExitFwd = (pageVars.exit as (dir: -1 | 1) => { x: number })(1);
    const pageExitRev = (pageVars.exit as (dir: -1 | 1) => { x: number })(-1);
    expect(pageExitFwd.x).toBeLessThan(0);
    expect(pageExitRev.x).toBeGreaterThan(0);
    expect(pageExitFwd.x).toBe(-pageExitRev.x);

    const dayVars = createDayFlipVariants(smoothProfile);
    const dayInitFwd = (dayVars.initial as (dir: -1 | 1) => { rotateX: number; y: number })(1);
    const dayInitRev = (dayVars.initial as (dir: -1 | 1) => { rotateX: number; y: number })(-1);
    expect(dayInitFwd.rotateX).toBe(-dayInitRev.rotateX);
    expect(dayInitFwd.y).toBe(-dayInitRev.y);
    const dayExitFwd = (dayVars.exit as (dir: -1 | 1) => { rotateX: number; y: number })(1);
    const dayExitRev = (dayVars.exit as (dir: -1 | 1) => { rotateX: number; y: number })(-1);
    expect(dayExitFwd.rotateX).toBe(-dayExitRev.rotateX);
    expect(dayExitFwd.y).toBe(-dayExitRev.y);

    const foldVars = createDayFoldShadowVariants(smoothProfile);
    const foldInitFwd = (foldVars.initial as (dir: -1 | 1) => { rotate: number })(1);
    const foldInitRev = (foldVars.initial as (dir: -1 | 1) => { rotate: number })(-1);
    const foldAnimRev = (foldVars.animate as (dir: -1 | 1) => { rotate: number })(-1);
    expect(foldInitFwd.rotate).toBe(0);
    expect(foldInitRev.rotate).toBe(180);
    expect(foldAnimRev.rotate).toBe(180);
    const foldExitFwd = (foldVars.exit as (dir: -1 | 1) => { rotate: number })(1);
    const foldExitRev = (foldVars.exit as (dir: -1 | 1) => { rotate: number })(-1);
    expect(foldExitFwd.rotate).toBe(0);
    expect(foldExitRev.rotate).toBe(180);

    const monthVars = createMonthSlideVariants(smoothProfile);
    const monthInitFwd = (monthVars.initial as (dir: -1 | 1) => { x: number })(1);
    const monthInitRev = (monthVars.initial as (dir: -1 | 1) => { x: number })(-1);
    expect(monthInitFwd.x).toBeGreaterThan(0);
    expect(monthInitRev.x).toBeLessThan(0);
    expect(monthInitFwd.x).toBe(-monthInitRev.x);
    const monthExitFwd = (monthVars.exit as (dir: -1 | 1) => { x: number })(1);
    const monthExitRev = (monthVars.exit as (dir: -1 | 1) => { x: number })(-1);
    expect(monthExitFwd.x).toBeLessThan(0);
    expect(monthExitRev.x).toBeGreaterThan(0);
    expect(monthExitFwd.x).toBe(-monthExitRev.x);

    const minimalVars = createPageTransitionVariants(resolveMotionProfile("minimal"));
    const minimalExit = (minimalVars.exit as (dir: -1 | 1) => Record<string, unknown>)(-1);
    expect(minimalExit.x).toBeUndefined();
    expect(minimalExit.scale).toBeUndefined();
    expect(minimalExit.opacity).toBe(0);

    const { rerender, container } = render(
      <DeskCalendarFlip flipKey="2026-12-30" direction={1} variant="day" animationLevel="vivid">
        <div>Day Sheet</div>
      </DeskCalendarFlip>,
    );
    expect((container.firstElementChild as HTMLElement).style.perspective).toBe("1400px");

    // Reversing direction to -1 on day sheet must apply negative-direction enter vector
    rerender(
      <DeskCalendarFlip flipKey="2026-12-29" direction={-1} variant="day" animationLevel="vivid">
        <div>Prev Day Sheet</div>
      </DeskCalendarFlip>,
    );
    await waitFor(() => {
      expect(screen.getByText("Prev Day Sheet")).toBeTruthy();
    });
    const prevSheet = screen.getByText("Prev Day Sheet").parentElement as HTMLElement;
    const prevShadow = prevSheet.querySelector('[aria-hidden="true"]') as HTMLElement;
    // Wait briefly or check inline transform carries rotate(180deg) for backward fold shadow
    expect(prevShadow.getAttribute("style")).toContain("180deg");

    rerender(
      <DeskCalendarFlip
        flipKey="2026-12"
        direction={-1}
        variant="month"
        animationLevel="smooth"
      >
        <div>Month Sheet</div>
      </DeskCalendarFlip>,
    );
    await waitFor(() => {
      expect(screen.getByText("Month Sheet")).toBeTruthy();
    });
    // Trigger backward month transition to verify negative-direction enter X offset
    rerender(
      <DeskCalendarFlip
        flipKey="2026-11"
        direction={-1}
        variant="month"
        animationLevel="smooth"
      >
        <div>Prev Month Sheet</div>
      </DeskCalendarFlip>,
    );
    await waitFor(() => {
      const monthNode = screen.getByText("Prev Month Sheet").parentElement as HTMLElement;
      expect(monthNode).toBeTruthy();
      expect(monthNode.style.transform).not.toMatch(/translateX\([1-9]/);
    });
  });

  it("api browser fallback and Tauri invoke parameter casing match commands.rs", async () => {
    const actualApiModule = await vi.importActual<typeof import("../../lib/api")>(
      "../../lib/api",
    );
    const defaults = await actualApiModule.api.appPreferencesGet();
    expect(defaults.reminder_title_template).toBe("Faro 提醒 · {{任务名}}");
    const savedLocal = await actualApiModule.api.appPreferencesSave({
      ...defaults,
      default_focus_minutes: 40,
    });
    expect(savedLocal.default_focus_minutes).toBe(40);
    expect((await actualApiModule.api.appPreferencesGet()).default_focus_minutes).toBe(40);

    const importedLocal = await actualApiModule.api.reminderSoundImport("bell.wav", "AAAA");
    expect(importedLocal.custom_sound_name).toBe("bell.wav");
    expect(await actualApiModule.api.reminderSoundReadDataUrl()).toBe(
      "data:audio/wav;base64,AAAA",
    );
    const clearedLocal = await actualApiModule.api.reminderSoundClear();
    expect(clearedLocal.custom_sound_file).toBeNull();
    expect(await actualApiModule.api.reminderSoundReadDataUrl()).toBeNull();

    // Tauri runtime invoke arg casing check
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    tauriInvokeMock.mockResolvedValue(defaults);
    try {
      await actualApiModule.api.appPreferencesSave(defaults);
      expect(tauriInvokeMock).toHaveBeenCalledWith("app_preferences_save", { prefs: defaults });

      await actualApiModule.api.deviceReminderSettingsSave(DEFAULT_DEVICE_REMINDER_SETTINGS);
      expect(tauriInvokeMock).toHaveBeenCalledWith("device_reminder_settings_save", {
        settings: DEFAULT_DEVICE_REMINDER_SETTINGS,
      });

      await actualApiModule.api.reminderSoundImport("tone.mp3", "YWJj");
      expect(tauriInvokeMock).toHaveBeenCalledWith("reminder_sound_import", {
        filename: "tone.mp3",
        bytesBase64: "YWJj",
      });
    } finally {
      delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    }
  });
});

function localMs(dateStr: string, hour: number, minute: number): number {
  const [y, m, d] = dateStr.split("-").map(Number);
  return new Date(y, m - 1, d, hour, minute, 0, 0).getTime();
}

describe("Home dual-mode DeskCalendarCard, direct day-view jump & timeblock popover", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.taskCreate.mockResolvedValue({
      id: "task-tb-1",
      parent_task_id: null,
      root_task_id: null,
      depth: 0,
      list_id: null,
      title: "方案评审",
      notes_md: "",
      priority: "high",
      status: "todo",
      quadrant_override: null,
      is_all_day: false,
      start_date: "2026-12-25",
      end_date: "2026-12-25",
      start_at: localMs("2026-12-25", 16, 0),
      end_at: localMs("2026-12-25", 17, 0),
      timezone: "Asia/Shanghai",
      recurrence_rule_json: null,
      sort_order: 0,
      completed_at: null,
      created_at: localMs("2026-12-25", 8, 0),
      updated_at: localMs("2026-12-25", 8, 0),
      deleted_at: null,
      tags: [],
      reminders: [],
    });
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [],
      all_day_items: [],
      focus_sessions: [],
      habit_strips: {},
    });
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.appPreferencesSave.mockImplementation(async (prefs: AppPreferences) => ({
      ...prefs,
      reminder_snooze_presets: [...prefs.reminder_snooze_presets],
    }));

    usePreferencesStore.setState({
      preferences: {
        ...DEFAULT_APP_PREFERENCES,
        reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
      },
      reminderSettings: { ...DEFAULT_DEVICE_REMINDER_SETTINGS },
      loaded: true,
      saving: false,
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
      todayCompletedCount: 0,
      todayDate: "2026-12-25",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("DeskCalendarCard toggles between large-number day mode and small-number month mode and persists preference", async () => {
    const onOpenCalendar = vi.fn();
    render(
      <DeskCalendarCard
        todayDate="2026-12-25"
        completedCount={2}
        totalCount={4}
        onOpenCalendar={onOpenCalendar}
      />,
    );

    const card = screen.getByTestId("desk-calendar-card");
    expect(card.getAttribute("data-calendar-mode")).toBe("day");

    const dayTab = screen.getByTestId("desk-calendar-mode-day");
    const monthTab = screen.getByTestId("desk-calendar-mode-month");
    expect(dayTab.getAttribute("aria-selected")).toBe("true");
    expect(monthTab.getAttribute("aria-selected")).toBe("false");

    // Flip to small-number month mode
    fireEvent.click(monthTab);
    await waitFor(() => {
      expect(screen.getByTestId("desk-calendar-card").getAttribute("data-calendar-mode")).toBe(
        "month",
      );
      expect(screen.getByTestId("desk-calendar-mode-month").getAttribute("aria-selected")).toBe(
        "true",
      );
      expect(screen.getByTestId("desk-month-cell-2026-12-25")).toBeTruthy();
    });
    expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
      expect.objectContaining({ desk_calendar_mode: "month" }),
    );
    expect(usePreferencesStore.getState().preferences.desk_calendar_mode).toBe("month");

    // Switch back to large-number day mode
    fireEvent.click(screen.getByTestId("desk-calendar-mode-day"));
    await waitFor(() => {
      expect(screen.getByTestId("desk-calendar-card").getAttribute("data-calendar-mode")).toBe(
        "day",
      );
      expect(screen.getByRole("button", { name: "查看日程" })).toBeTruthy();
    });
    expect(mockApi.appPreferencesSave).toHaveBeenLastCalledWith(
      expect.objectContaining({ desk_calendar_mode: "day" }),
    );

    // Day-mode 查看日程 jumps directly to Calendar day view
    fireEvent.click(screen.getByRole("button", { name: "查看日程" }));
    expect(onOpenCalendar).toHaveBeenCalledWith("2026-12-25", "day");
  });

  it("DeskCalendarCard in small-number month mode renders full month grid with task dots and clicking a day jumps to Calendar day view for that exact date", async () => {
    usePreferencesStore.setState((s) => ({
      preferences: { ...s.preferences, desk_calendar_mode: "month" },
    }));
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [
        {
          task_id: "t1",
          occurrence_key: "2026-12-18",
          start_date: "2026-12-18",
          start_at: localMs("2026-12-18", 9, 0),
          end_at: localMs("2026-12-18", 10, 0),
          status: "todo",
          is_virtual: true,
        },
        {
          task_id: "t2",
          occurrence_key: "2026-12-18",
          start_date: "2026-12-18",
          start_at: localMs("2026-12-18", 14, 0),
          end_at: localMs("2026-12-18", 15, 0),
          status: "done",
          is_virtual: true,
        },
      ],
      all_day_items: [
        // Duplicate task_id::occurrence_key must be deduplicated cleanly
        {
          task_id: "t1",
          occurrence_key: "2026-12-18",
          start_date: "2026-12-18",
          start_at: null,
          end_at: null,
          status: "todo",
          is_virtual: true,
        },
        {
          task_id: "t3",
          occurrence_key: "2026-12-25",
          start_date: "2026-12-25",
          start_at: null,
          end_at: null,
          status: "todo",
          is_virtual: true,
        },
      ],
      focus_sessions: [],
      habit_strips: {},
    });

    const onOpenCalendar = vi.fn();
    render(
      <DeskCalendarCard
        todayDate="2026-12-25"
        completedCount={1}
        totalCount={3}
        onOpenCalendar={onOpenCalendar}
      />,
    );

    await waitFor(() => {
      expect(mockApi.calendarRange).toHaveBeenCalled();
      expect(screen.getAllByTestId(/^desk-month-cell-/).length).toBeGreaterThanOrEqual(28);
    });

    const cell18 = screen.getByTestId("desk-month-cell-2026-12-18");
    await waitFor(() => {
      const dots18 = cell18.querySelector("[data-task-count]");
      expect(dots18?.getAttribute("data-task-count")).toBe("2");
    });

    const cell25 = screen.getByTestId("desk-month-cell-2026-12-25");
    expect(cell25.querySelector("[data-task-count]")?.getAttribute("data-task-count")).toBe("1");

    // Clicking any date jumps straight to Calendar Day view for that exact date
    fireEvent.click(cell18);
    expect(onOpenCalendar).toHaveBeenCalledWith("2026-12-18", "day");

    // Navigate to next month and verify header updates & reset button works
    fireEvent.click(screen.getByRole("button", { name: "下个月" }));
    await waitFor(() => {
      expect(screen.getByText("2027年1月")).toBeTruthy();
      expect(screen.getByRole("button", { name: "回今天" })).toBeTruthy();
    });
  });

  it('CalendarView switches immediately to day mode and target date when initialMode="day" and initialDate are supplied', async () => {
    const { rerender } = render(
      <CalendarView initialMode="week" initialDate="2026-12-25" />,
    );

    await waitFor(() => {
      expect(screen.getAllByTestId(/^day-column-/)).toHaveLength(7);
    });

    rerender(<CalendarView initialMode="day" initialDate="2026-12-18" />);

    await waitFor(() => {
      expect(screen.getAllByTestId(/^day-column-/)).toHaveLength(1);
      expect(screen.getByTestId("day-column-2026-12-18")).toBeTruthy();
      expect(screen.getByRole("tab", { name: "日" }).getAttribute("aria-selected")).toBe("true");
      expect(screen.getByText("2026年12月18日")).toBeTruthy();
    });
  });

  it("CalendarView timeblock drag opens anchored creation popover instead of silently saving 新时间块", async () => {
    render(<CalendarView initialMode="day" initialDate="2026-12-25" />);

    const dayCol = await screen.findByTestId("day-column-2026-12-25");
    vi.spyOn(dayCol, "getBoundingClientRect").mockReturnValue({
      top: 0,
      left: 0,
      right: 400,
      bottom: 1152,
      width: 400,
      height: 1152,
      x: 0,
      y: 0,
      toJSON: () => {},
    });

    // Drag 16:00 -> 17:00
    act(() => {
      dayCol.dispatchEvent(
        new MouseEvent("pointerdown", {
          bubbles: true,
          cancelable: true,
          button: 0,
          clientX: 100,
          clientY: 16 * 48,
        }),
      );
      window.dispatchEvent(
        new MouseEvent("pointermove", {
          bubbles: true,
          cancelable: true,
          clientX: 100,
          clientY: 17 * 48,
        }),
      );
      window.dispatchEvent(
        new MouseEvent("pointerup", {
          bubbles: true,
          cancelable: true,
          clientX: 100,
          clientY: 17 * 48,
        }),
      );
    });

    // Must NOT silently call taskCreate with "新时间块"
    expect(mockApi.taskCreate).not.toHaveBeenCalled();

    const popover = await screen.findByTestId("timeblock-create-popover");
    expect(popover.textContent).toContain("16:00");
    expect(popover.textContent).toContain("17:00");

    // Esc dismisses cleanly without creating anything
    const titleInput = within(popover).getByPlaceholderText(/输入时间块标题/);
    expect(document.activeElement).toBe(titleInput);
    fireEvent.keyDown(titleInput, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("timeblock-create-popover")).toBeNull();
    });
    expect(mockApi.taskCreate).not.toHaveBeenCalled();

    // Drag again, choose title + priority + strong reminder, and submit
    act(() => {
      dayCol.dispatchEvent(
        new MouseEvent("pointerdown", {
          bubbles: true,
          cancelable: true,
          button: 0,
          clientX: 100,
          clientY: 16 * 48,
        }),
      );
      window.dispatchEvent(
        new MouseEvent("pointermove", {
          bubbles: true,
          cancelable: true,
          clientX: 100,
          clientY: 17 * 48,
        }),
      );
      window.dispatchEvent(
        new MouseEvent("pointerup", {
          bubbles: true,
          cancelable: true,
          clientX: 100,
          clientY: 17 * 48,
        }),
      );
    });

    const popover2 = await screen.findByTestId("timeblock-create-popover");
    const input2 = within(popover2).getByPlaceholderText(/输入时间块标题/);
    fireEvent.change(input2, { target: { value: "方案评审" } });
    fireEvent.click(within(popover2).getByRole("button", { name: /优先级/ }));
    fireEvent.click(await screen.findByRole("button", { name: "高" }));
    fireEvent.click(within(popover2).getByRole("button", { name: "准时强提醒" }));
    fireEvent.submit(input2.closest("form")!);

    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "方案评审",
          is_all_day: false,
          start_date: "2026-12-25",
          start_at: localMs("2026-12-25", 16, 0),
          end_at: localMs("2026-12-25", 17, 0),
          priority: "high",
          reminders: [{ offset_minutes: 0, mode: "strong" }],
        }),
      );
      expect(screen.queryByTestId("timeblock-create-popover")).toBeNull();
      expect(useAppStore.getState().selectedTaskId).toBe("task-tb-1");
    });
  });
});

describe("TaskComposerCard, TaskDetailDrawer parity & interactive QuickCaptureBar", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockApi.listsAll.mockResolvedValue({
      folders: [],
      lists: [
        {
          id: "list-work",
          folder_id: null,
          name: "工作",
          color: "#3b82f6",
          icon: null,
          sort_order: 0,
          created_at: 1735000000000,
          updated_at: 1735000000000,
          deleted_at: null,
        },
        {
          id: "list-life",
          folder_id: null,
          name: "生活",
          color: "#10b981",
          icon: null,
          sort_order: 1,
          created_at: 1735000000000,
          updated_at: 1735000000000,
          deleted_at: null,
        },
      ],
    });
    mockApi.tagsList.mockResolvedValue([
      { name: "Q4", color: "#3b82f6", task_count: 3 },
      { name: "评审", color: "#10b981", task_count: 1 },
    ]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.quickCaptureParse.mockResolvedValue({
      title: "",
      start_date: null,
      end_date: null,
      start_at: null,
      end_at: null,
      is_all_day: true,
      priority: "none",
      tags: [],
    });
    mockApi.quickCaptureSubmit.mockResolvedValue({
      id: "qc-1",
      parent_task_id: null,
      root_task_id: null,
      depth: 0,
      list_id: null,
      title: "快添任务",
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
    });
    mockApi.taskCreate.mockImplementation(async (input) => ({
      id: input.parent_task_id ? `sub-${input.title}` : "task-parent-1",
      parent_task_id: input.parent_task_id ?? null,
      root_task_id: input.parent_task_id ?? null,
      depth: input.parent_task_id ? 1 : 0,
      list_id: input.list_id ?? null,
      title: input.title,
      notes_md: input.notes_md ?? "",
      priority: input.priority ?? "none",
      status: "todo",
      quadrant_override: null,
      is_all_day: input.is_all_day ?? true,
      start_date: input.start_date ?? null,
      end_date: input.end_date ?? null,
      start_at: input.start_at ?? null,
      end_at: input.end_at ?? null,
      timezone: input.timezone ?? "Asia/Shanghai",
      recurrence_rule_json: input.recurrence_rule_json ?? null,
      sort_order: 0,
      completed_at: null,
      created_at: 1735000000000,
      updated_at: 1735000000000,
      deleted_at: null,
      resistance_level: input.resistance_level ?? "l1",
      micro_step_0: input.micro_step_0 ?? null,
      reminder_message: input.reminder_message ?? null,
      tags: input.tags ?? [],
      reminders: [],
    }));
    mockApi.taskUpdate.mockImplementation(async (id, patch) => ({
      id,
      parent_task_id: null,
      root_task_id: null,
      depth: 0,
      list_id: "list-work",
      title: patch.title ?? "季度汇报",
      notes_md: patch.notes_md ?? "",
      priority: patch.priority ?? "medium",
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
      updated_at: 1735000010000,
      deleted_at: null,
      reminder_message:
        patch.reminder_message === undefined ? null : patch.reminder_message,
      tags: [],
      reminders: [],
    }));

    usePreferencesStore.setState({
      preferences: {
        ...DEFAULT_APP_PREFERENCES,
        default_task_priority: "low",
        default_task_resistance: "l1",
        default_task_reminder_mode: "soft",
        default_all_day_reminder_time: "09:30",
        default_task_list_id: "list-work",
        reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
      },
      reminderSettings: { ...DEFAULT_DEVICE_REMINDER_SETTINGS },
      loaded: true,
      saving: false,
      error: null,
    });
    useAppStore.setState({
      activeView: { key: "today" },
      tasks: [],
      folders: [],
      lists: [
        {
          id: "list-work",
          folder_id: null,
          name: "工作",
          color: "#3b82f6",
          icon: null,
          sort_order: 0,
          created_at: 1735000000000,
          updated_at: 1735000000000,
          deleted_at: null,
        },
        {
          id: "list-life",
          folder_id: null,
          name: "生活",
          color: "#10b981",
          icon: null,
          sort_order: 1,
          created_at: 1735000000000,
          updated_at: 1735000000000,
          deleted_at: null,
        },
      ],
      tags: [
        { name: "Q4", color: "#3b82f6", task_count: 3 },
        { name: "评审", color: "#10b981", task_count: 1 },
      ],
      eisenhowerItems: [],
      undoHistory: [],
      selectedTaskId: null,
      selectedTaskFallback: null,
      selectedTaskSubtasks: [],
      undoDrawerOpen: false,
      settingsDrawerOpen: false,
      dataVersion: 0,
      todayCompletedCount: 0,
      todayDate: "2026-12-25",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("TaskComposerCard creates a task with date, time, reminders, recurrence, priority, resistance_level, reminder_message, micro_step_0, notes_md, tags, and initial subtasks in one flow", async () => {
    const onCreateTask = vi.fn(async (input) => ({
      id: input.parent_task_id ? `sub-${input.title}` : "task-full-1",
      parent_task_id: input.parent_task_id ?? null,
      root_task_id: input.parent_task_id ?? null,
      depth: input.parent_task_id ? 1 : 0,
      list_id: input.list_id ?? null,
      title: input.title,
      notes_md: input.notes_md ?? "",
      priority: input.priority ?? "none",
      status: "todo" as const,
      quadrant_override: null,
      is_all_day: input.is_all_day ?? true,
      start_date: input.start_date ?? null,
      end_date: input.end_date ?? null,
      start_at: input.start_at ?? null,
      end_at: input.end_at ?? null,
      timezone: input.timezone ?? "Asia/Shanghai",
      recurrence_rule_json: input.recurrence_rule_json ?? null,
      sort_order: 0,
      completed_at: null,
      created_at: 1735000000000,
      updated_at: 1735000000000,
      deleted_at: null,
      tags: input.tags ?? [],
      reminders: [],
    }));

    render(
      <TaskComposerCard
        activeView={{ key: "today" }}
        viewTitle="今天"
        lists={useAppStore.getState().lists}
        tags={useAppStore.getState().tags}
        todayDate="2026-12-25"
        timezone="Asia/Shanghai"
        onCreateTask={onCreateTask}
      />,
    );

    const titleInput = screen.getByTestId("quick-add-input");
    fireEvent.change(titleInput, { target: { value: "年度架构复盘" } });

    // Expand ＋ 细节 panel to access full detail triggers
    fireEvent.click(screen.getByTestId("composer-more-toggle"));
    expect(await screen.findByTestId("composer-details-panel")).toBeTruthy();

    // Date & time popover
    fireEvent.click(screen.getByTestId("composer-date-trigger"));
    fireEvent.change(screen.getByLabelText("任务日期"), {
      target: { value: "2026-12-28" },
    });
    const allDayCheckbox = screen.getByRole("checkbox", { name: /全天/ });
    fireEvent.click(allDayCheckbox);
    fireEvent.change(screen.getByLabelText("开始时间"), {
      target: { value: "14:00" },
    });
    fireEvent.change(screen.getByLabelText("结束时间"), {
      target: { value: "15:30" },
    });

    // Reminder popover: switch to strong mode and add 提前 15 分钟
    fireEvent.click(screen.getByTestId("composer-reminder-trigger"));
    fireEvent.click(screen.getByRole("button", { name: /强提醒/ }));
    fireEvent.click(screen.getByRole("button", { name: "提前 15 分钟" }));

    // Recurrence popover
    fireEvent.click(screen.getByTestId("composer-recurrence-trigger"));
    fireEvent.click(screen.getByRole("button", { name: "周" }));
    fireEvent.click(screen.getByRole("button", { name: "应用" }));

    // List, priority, resistance
    fireEvent.change(screen.getByLabelText("选择任务所属清单"), {
      target: { value: "list-life" },
    });
    fireEvent.click(screen.getByRole("button", { name: /优先级/ }));
    fireEvent.click(await screen.findByRole("button", { name: "高" }));
    // Cycle l1 -> l2 -> l3
    const resBtn = screen.getByTestId("composer-resistance-btn");
    fireEvent.click(resBtn);
    fireEvent.click(resBtn);

    // Tag popover: toggle existing tag + add inline new tag
    fireEvent.click(screen.getByTestId("composer-tag-trigger"));
    fireEvent.click(screen.getByRole("button", { name: /#Q4/ }));
    const newTagInput = screen.getByPlaceholderText(/新标签/);
    fireEvent.change(newTagInput, { target: { value: "架构" } });
    fireEvent.keyDown(newTagInput, { key: "Enter" });

    fireEvent.change(screen.getByLabelText("专属提醒语"), {
      target: { value: "带上年度指标表，提前打开白板" },
    });
    fireEvent.change(screen.getByLabelText("第 0 步破冰动作"), {
      target: { value: "先新建白板写出 3 个核心议题" },
    });
    const notesEl = screen.getByLabelText("任务备注");
    fireEvent.change(notesEl, { target: { value: "第一行\n第二行" } });
    fireEvent.keyDown(notesEl, { key: "Enter" });
    expect(onCreateTask).not.toHaveBeenCalled();

    // Add two draft subtasks using Enter & button — must NOT submit parent form!
    const subInput = screen.getByLabelText("添加初始子任务");
    fireEvent.change(subInput, { target: { value: "整理性能报告" } });
    fireEvent.keyDown(subInput, { key: "Enter" });
    expect(onCreateTask).not.toHaveBeenCalled();
    fireEvent.change(subInput, { target: { value: "收集团队反馈" } });
    fireEvent.click(screen.getByRole("button", { name: "添加子项" }));
    expect(screen.getByTestId("composer-subtask-draft-list").textContent).toContain(
      "整理性能报告",
    );
    expect(screen.getByTestId("composer-subtask-draft-list").textContent).toContain(
      "收集团队反馈",
    );

    // Submit full task
    fireEvent.submit(titleInput.closest("form")!);

    await waitFor(() => {
      expect(onCreateTask).toHaveBeenCalledTimes(3);
    });

    expect(onCreateTask).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({
        title: "年度架构复盘",
        list_id: "list-life",
        priority: "high",
        resistance_level: "l3",
        is_all_day: false,
        start_date: "2026-12-28",
        end_date: "2026-12-28",
        start_at: localMs("2026-12-28", 14, 0),
        end_at: localMs("2026-12-28", 15, 30),
        timezone: "Asia/Shanghai",
        reminders: [{ offset_minutes: -15, fixed_time: null, mode: "strong" }],
        recurrence_rule_json: JSON.stringify({
          type: "weekly",
          interval: 1,
          weekdays: [1],
        }),
        reminder_message: "带上年度指标表，提前打开白板",
        micro_step_0: "先新建白板写出 3 个核心议题",
        notes_md: "第一行\n第二行",
        tags: ["Q4", "架构"],
      }),
    );
    expect(onCreateTask).toHaveBeenNthCalledWith(2, {
      title: "整理性能报告",
      parent_task_id: "task-full-1",
      list_id: "list-life",
      is_all_day: true,
    });
    expect(onCreateTask).toHaveBeenNthCalledWith(3, {
      title: "收集团队反馈",
      parent_task_id: "task-full-1",
      list_id: "list-life",
      is_all_day: true,
    });

    // Resets back to preference defaults & collapses panel
    await waitFor(() => {
      expect((screen.getByTestId("quick-add-input") as HTMLInputElement).value).toBe("");
      expect(
        screen.getByTestId("composer-more-toggle").getAttribute("aria-expanded"),
      ).toBe("false");
    });
  });

  it("TaskComposerCard manualDirty guard prevents late debounced NLP response from clobbering manually picked date or priority", async () => {
    let resolveLateNlp!: (value: {
      title: string;
      start_date: string | null;
      end_date: string | null;
      start_at: number | null;
      end_at: number | null;
      is_all_day: boolean;
      priority: "none" | "low" | "medium" | "high";
      tags: string[];
    }) => void;
    mockApi.quickCaptureParse.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveLateNlp = resolve;
        }),
    );

    const onCreateTask = vi.fn(async (input) => ({
      id: "task-dirty-1",
      parent_task_id: null,
      root_task_id: null,
      depth: 0,
      list_id: input.list_id ?? null,
      title: input.title,
      notes_md: "",
      priority: input.priority ?? "none",
      status: "todo" as const,
      quadrant_override: null,
      is_all_day: true,
      start_date: input.start_date ?? null,
      end_date: input.end_date ?? null,
      start_at: null,
      end_at: null,
      timezone: "Asia/Shanghai",
      recurrence_rule_json: null,
      sort_order: 0,
      completed_at: null,
      created_at: 1735000000000,
      updated_at: 1735000000000,
      deleted_at: null,
      tags: input.tags ?? [],
      reminders: [],
    }));

    vi.useFakeTimers();
    render(
      <TaskComposerCard
        activeView={{ key: "today" }}
        viewTitle="今天"
        lists={useAppStore.getState().lists}
        tags={useAppStore.getState().tags}
        todayDate="2026-12-25"
        timezone="Asia/Shanghai"
        onCreateTask={onCreateTask}
      />,
    );

    const titleInput = screen.getByTestId("quick-add-input");
    fireEvent.change(titleInput, { target: { value: "明天高优评审 #Q4" } });

    // Trigger 150ms debounced NLP call (promise stays pending)
    act(() => {
      vi.advanceTimersByTime(160);
    });
    expect(mockApi.quickCaptureParse).toHaveBeenCalledWith(
      "明天高优评审 #Q4",
      "Asia/Shanghai",
    );

    // User manually picks date=2026-12-30 and priority=medium BEFORE NLP resolves
    fireEvent.click(screen.getByTestId("composer-more-toggle"));
    fireEvent.click(screen.getByTestId("composer-date-trigger"));
    fireEvent.change(screen.getByLabelText("任务日期"), {
      target: { value: "2026-12-30" },
    });
    fireEvent.click(screen.getByRole("button", { name: /优先级/ }));
    fireEvent.click(screen.getByRole("button", { name: "中" }));

    // Now the stale/late NLP promise resolves with conflicting date=2026-12-26 & priority=high
    await act(async () => {
      resolveLateNlp({
        title: "评审",
        start_date: "2026-12-26",
        end_date: "2026-12-26",
        start_at: null,
        end_at: null,
        is_all_day: true,
        priority: "high",
        tags: ["Q4"],
      });
      await Promise.resolve();
    });

    vi.useRealTimers();

    // Submit and verify manual date & priority were NOT clobbered, while non-dirty tag #Q4 was applied
    fireEvent.submit(titleInput.closest("form")!);

    await waitFor(() => {
      expect(onCreateTask).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "评审",
          start_date: "2026-12-30",
          end_date: "2026-12-30",
          priority: "medium",
          tags: ["Q4"],
        }),
      );
    });
  });

  it("TaskDetailDrawer edits and saves reminder_message", async () => {
    let currentTask = {
      id: "task-detail-rem-1",
      parent_task_id: null,
      root_task_id: null,
      depth: 0,
      list_id: "list-work",
      title: "季度汇报",
      notes_md: "",
      priority: "medium" as const,
      status: "todo" as const,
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
      reminder_message: "旧提醒语" as string | null,
      tags: [] as string[],
      reminders: [],
    };
    mockApi.tasksList.mockImplementation(async (filter?: { parent_task_id?: string | null; view?: string }) => {
      if (filter?.parent_task_id || filter?.view === "completed") return [];
      return [currentTask];
    });
    mockApi.taskGet.mockImplementation(async (id: string) =>
      id === currentTask.id ? currentTask : null,
    );
    mockApi.taskUpdate.mockImplementation(async (_id: string, patch: Record<string, unknown>) => {
      currentTask = {
        ...currentTask,
        reminder_message:
          patch.reminder_message === undefined
            ? currentTask.reminder_message
            : (patch.reminder_message as string | null),
        updated_at: currentTask.updated_at + 1000,
      };
      return currentTask;
    });
    useAppStore.setState({
      tasks: [currentTask],
      selectedTaskId: currentTask.id,
    });

    render(<TaskDetailDrawer />);

    fireEvent.click(screen.getByRole("button", { name: /高级/ }));
    const input = (await screen.findByTestId(
      "detail-reminder-message-input",
    )) as HTMLInputElement;
    expect(input.value).toBe("旧提醒语");

    fireEvent.change(input, { target: { value: "  记得带上演示稿  " } });
    fireEvent.blur(input);

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("task-detail-rem-1", {
        reminder_message: "记得带上演示稿",
      });
    });

    // Clearing saves null
    mockApi.taskUpdate.mockClear();
    fireEvent.change(input, { target: { value: "   " } });
    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("task-detail-rem-1", {
        reminder_message: null,
      });
    });
  });

  it("QuickCaptureBar lets user click parsed chips to cycle priority, toggle reminder, and pick list before submitting", async () => {
    mockApi.quickCaptureParse.mockResolvedValue({
      title: "买咖啡豆",
      start_date: "2026-12-26",
      end_date: "2026-12-26",
      start_at: null,
      end_at: null,
      is_all_day: true,
      priority: "none",
      tags: ["采购"],
    });

    render(<QuickCaptureBar />);

    const input = screen.getByRole("textbox", { name: "快速添加任务" });
    fireEvent.change(input, { target: { value: "明天买咖啡豆 #采购" } });

    await waitFor(
      () => {
        expect(mockApi.quickCaptureParse).toHaveBeenCalled();
        expect(screen.getByText("#采购")).toBeTruthy();
      },
      { timeout: 1000 },
    );

    // Expand ＋ 细节 to override priority, reminder, and list
    fireEvent.click(screen.getByTestId("quick-capture-more-toggle"));

    // Cycle priority: none -> low -> medium -> high
    const priorityChip = screen.getByLabelText("切换快添优先级");
    fireEvent.click(priorityChip);
    fireEvent.click(priorityChip);
    fireEvent.click(priorityChip);
    expect(screen.getByText("高优先级")).toBeTruthy();

    // Toggle reminder: none -> soft -> strong
    const reminderChip = screen.getByLabelText("切换快添提醒");
    fireEvent.click(reminderChip);
    expect(screen.getByText("轻提醒")).toBeTruthy();
    fireEvent.click(reminderChip);
    expect(screen.getByText("强提醒")).toBeTruthy();

    // Pick list from loaded lists
    const listSelect = await screen.findByLabelText("快添所属清单");
    await waitFor(() => {
      expect(listSelect.textContent).toContain("生活");
    });
    fireEvent.change(listSelect, { target: { value: "list-life" } });

    // Submit should use taskCreate with merged NLP + overrides
    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "买咖啡豆",
          start_date: "2026-12-26",
          end_date: "2026-12-26",
          is_all_day: true,
          priority: "high",
          list_id: "list-life",
          tags: ["采购"],
          reminders: [{ offset_minutes: 0, mode: "strong" }],
        }),
      );
      expect(mockApi.quickCaptureSubmit).not.toHaveBeenCalled();
    });
  });

  it("QuickCaptureBar ignores stale draft on quick edit within 140ms and uses fresh current local date across midnight", async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 30, 23, 59, 30));

    mockApi.quickCaptureParse.mockResolvedValueOnce({
      title: "旧任务",
      start_date: "2026-12-31",
      end_date: "2026-12-31",
      start_at: null,
      end_at: null,
      is_all_day: true,
      priority: "high",
      tags: ["旧标签"],
    });

    render(<QuickCaptureBar />);
    const input = screen.getByRole("textbox", { name: "快速添加任务" });

    // Initial input resolves after 140ms debounce
    fireEvent.change(input, { target: { value: "明天旧任务 #旧标签" } });
    await act(async () => {
      vi.advanceTimersByTime(160);
      await Promise.resolve();
    });
    expect(screen.getByText("#旧标签")).toBeTruthy();

    // Cross midnight while persistent window remains mounted
    vi.setSystemTime(new Date(2026, 11, 31, 0, 1, 0));

    // Edit text and immediately apply date override + submit inside 140ms window
    fireEvent.change(input, { target: { value: "全新任务 #新标签" } });
    expect(screen.queryByText("#旧标签")).toBeNull();

    fireEvent.click(screen.getByTestId("quick-capture-more-toggle"));
    const dateChip = screen.getByLabelText("切换快添日期");
    fireEvent.click(dateChip); // none -> today (2026-12-31)
    expect(dateChip.textContent).toContain("今天");
    expect(dateChip.getAttribute("title")).toBe("2026-12-31");

    fireEvent.keyDown(input, { key: "Enter" });
    await act(async () => {
      await Promise.resolve();
    });

    expect(mockApi.taskCreate).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "全新任务",
        tags: ["新标签"],
        start_date: "2026-12-31",
        end_date: "2026-12-31",
        is_all_day: true,
        priority: "none",
      }),
    );
    expect(mockApi.quickCaptureSubmit).not.toHaveBeenCalled();

    // Advance past another midnight, fire window focus, cycle to today and submit fresh date
    mockApi.taskCreate.mockClear();
    vi.setSystemTime(new Date(2027, 0, 1, 0, 2, 0));
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    fireEvent.change(input, { target: { value: "元旦任务" } });
    fireEvent.click(screen.getByTestId("quick-capture-more-toggle"));
    const dateChip2 = screen.getByLabelText("切换快添日期");
    fireEvent.click(dateChip2); // none -> today (2027-01-01)
    expect(dateChip2.getAttribute("title")).toBe("2027-01-01");
    fireEvent.keyDown(input, { key: "Enter" });
    await act(async () => {
      await Promise.resolve();
    });

    expect(mockApi.taskCreate).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "元旦任务",
        start_date: "2027-01-01",
        end_date: "2027-01-01",
        is_all_day: true,
      }),
    );
  });
});

describe("StrongAlertWindow, Personalization Settings UI & Faro Branding", () => {
  const originalAudioContext = globalThis.AudioContext;
  const originalAudio = globalThis.Audio;
  const originalCreateObjectURL = URL.createObjectURL;
  const originalRevokeObjectURL = URL.revokeObjectURL;

  beforeEach(() => {
    vi.clearAllMocks();
    eventListeners.dataChanged = [];
    eventListeners.widgetStyleChanged = [];
    eventListeners.strongAlert = [];
    delete window.FaroAndroidBridge;

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.eisenhowerList.mockResolvedValue([]);
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG, color_mode: "light" });
    mockApi.themeSave.mockImplementation(async (cfg) => cfg);
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);
    mockApi.appPreferencesGet.mockResolvedValue({
      ...DEFAULT_APP_PREFERENCES,
      reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
    });
    mockApi.appPreferencesSave.mockImplementation(async (prefs: AppPreferences) => ({
      ...prefs,
      reminder_snooze_presets: [...prefs.reminder_snooze_presets],
    }));
    mockApi.appPreferencesReset.mockResolvedValue({
      ...DEFAULT_APP_PREFERENCES,
      reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
    });
    mockApi.deviceReminderSettingsGet.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
    });
    mockApi.deviceReminderSettingsSave.mockImplementation(
      async (settings: DeviceReminderSettings) => ({ ...settings }),
    );
    mockApi.deviceReminderSettingsReset.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
    });
    mockApi.reminderSoundImport.mockImplementation(async (filename: string) => ({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      sound_preset: "custom",
      custom_sound_file: filename,
      custom_sound_name: filename,
    }));
    mockApi.reminderSoundReadDataUrl.mockResolvedValue("data:audio/mpeg;base64,SUQz");
    mockApi.reminderSoundClear.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      custom_sound_file: null,
      custom_sound_name: null,
    });
    mockApi.widgetListState.mockResolvedValue([]);
    mockApi.autostartGet.mockResolvedValue(false);
    mockApi.deviceReminderPolicyGet.mockResolvedValue("all");
    mockApi.deviceReminderPolicySet.mockImplementation(async (policy) => policy);
    mockApi.reminderTest.mockResolvedValue(undefined);
    mockApi.reminderActiveAlert.mockResolvedValue(null);
    mockApi.reminderStartFocus.mockResolvedValue({
      id: "sess-1",
      task_id: "task-1",
      title: "提醒任务",
      mode: "countdown",
      started_at: Date.now(),
      ended_at: null,
      duration_sec: null,
      note: null,
      created_at: Date.now(),
      updated_at: Date.now(),
      deleted_at: null,
    });
    mockApi.reminderStartIcebreaker.mockResolvedValue({
      active_session_id: "sess-ice-1",
      task_id: "task-1",
      title: "提醒任务",
      mode: "countdown",
      phase: "focus",
      target_minutes: 3,
      started_at_ms: Date.now(),
      is_running: true,
      updated_at_ms: Date.now(),
    });
    mockApi.reminderSnooze.mockResolvedValue(undefined);
    mockApi.reminderDismiss.mockResolvedValue(undefined);
    mockApi.backupExportJson.mockResolvedValue(JSON.stringify({ version: 1 }));
    mockApi.syncStatus.mockResolvedValue({
      device_id: "dev-android-01",
      vault_fingerprint: "FP-1234",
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
      host_device_id: "dev-win",
      host_addr: "192.168.1.50:47821",
      applied_ops: 0,
    });

    usePreferencesStore.setState({
      preferences: {
        ...DEFAULT_APP_PREFERENCES,
        reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
      },
      reminderSettings: { ...DEFAULT_DEVICE_REMINDER_SETTINGS },
      loaded: false,
      saving: false,
      error: null,
    });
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
      todayDate: "2026-12-30",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    delete window.FaroAndroidBridge;
    if (originalAudioContext === undefined) {
      delete (globalThis as { AudioContext?: unknown }).AudioContext;
    } else {
      globalThis.AudioContext = originalAudioContext;
    }
    if (originalAudio === undefined) {
      delete (globalThis as { Audio?: unknown }).Audio;
    } else {
      globalThis.Audio = originalAudio;
    }
    Object.defineProperty(URL, "createObjectURL", {
      configurable: true,
      value: originalCreateObjectURL,
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      configurable: true,
      value: originalRevokeObjectURL,
    });
  });

  it("StrongAlertWindow renders custom rendered_title/rendered_body, dynamic snooze presets, default focus/icebreaker minutes, soft auto-close countdown (pauses on hover), and plays configured sound preset", async () => {
    const fake = createFakeAudioContext();
    (globalThis as { AudioContext?: unknown }).AudioContext = fake.AudioContextCtor;

    const customPrefs: AppPreferences = {
      ...DEFAULT_APP_PREFERENCES,
      default_focus_minutes: 45,
      default_icebreaker_minutes: 3,
      reminder_snooze_presets: [5, 15, 45],
      reminder_auto_escalate_on_snooze: false,
    };
    const customReminder: DeviceReminderSettings = {
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      sound_preset: "marimba",
      sound_volume: 0.65,
      windows_soft_popup_auto_close_sec: 10,
    };
    mockApi.appPreferencesGet.mockResolvedValueOnce(customPrefs);
    mockApi.deviceReminderSettingsGet.mockResolvedValueOnce(customReminder);

    const alert: DueReminder = {
      fire_key: "fire-m7-soft-1",
      task_id: "task-m7-1",
      occurrence_key: "2026-12-30",
      reminder_id: "rem-m7-1",
      title: "原始标题",
      rendered_title: "Faro 提醒 · 写周报",
      rendered_body: "先列三条关键结果",
      mode: "soft",
      fire_at_ms: 1767072000000,
      start_at: 1767072000000,
      start_date: "2026-12-30",
      is_all_day: false,
      snooze_count: 0,
      escalated_strong: false,
    };
    mockApi.reminderActiveAlert.mockResolvedValueOnce(alert);

    runtimeState.hasTauri = true;
    mockCurrentWindow.close.mockClear();
    vi.useFakeTimers();
    try {
      render(<StrongAlertWindow />);

      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
        await Promise.resolve();
      });

      expect(screen.getByText("Faro 提醒 · 写周报")).toBeTruthy();
      expect(screen.getByText("先列三条关键结果")).toBeTruthy();
      expect(screen.queryByText("原始标题")).toBeNull();
      expect(screen.getByRole("button", { name: "开始专注（45 分钟）" })).toBeTruthy();
      expect(screen.getByRole("button", { name: "先试 3 分钟" })).toBeTruthy();
      expect(screen.queryByRole("button", { name: "5 分钟" })).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: /稍后/ }));
      const snoozeMenu = screen.getByRole("menu");
      expect(within(snoozeMenu).getByRole("button", { name: "5 分钟" })).toBeTruthy();
      expect(within(snoozeMenu).getByRole("button", { name: "15 分钟" })).toBeTruthy();
      expect(within(snoozeMenu).getByRole("button", { name: "45 分钟" })).toBeTruthy();
      expect(within(snoozeMenu).queryByRole("button", { name: "10 分钟" })).toBeNull();
      expect(within(snoozeMenu).queryByText("稍后提醒将在下次到点时自动升级为强提醒")).toBeNull();

      // Configured marimba preset played via Web Audio
      expect(fake.AudioContextCtor).toHaveBeenCalledTimes(1);
      expect(fake.oscillators.some((osc) => osc.type === "triangle")).toBe(true);

      // Auto-close progress bar runs & pauses on hover
      const bar = screen.getByTestId("soft-auto-close-bar");
      const root = screen.getByTestId("strong-alert-window");
      const initialProgress = Number(bar.getAttribute("aria-valuenow"));
      expect(initialProgress).toBe(100);

      act(() => {
        vi.advanceTimersByTime(3000);
      });
      const after3s = Number(screen.getByTestId("soft-auto-close-bar").getAttribute("aria-valuenow"));
      expect(after3s).toBeLessThan(initialProgress);

      // Hover pauses countdown
      fireEvent.mouseEnter(root);
      act(() => {
        vi.advanceTimersByTime(5000);
      });
      const afterHover = Number(screen.getByTestId("soft-auto-close-bar").getAttribute("aria-valuenow"));
      expect(afterHover).toBe(after3s);
      expect(mockCurrentWindow.close).not.toHaveBeenCalled();

      // Leaving resumes countdown to 0, stops audio, and closes window without completing/dismissing task
      fireEvent.mouseLeave(root);
      await act(async () => {
        vi.advanceTimersByTime(7500);
        await Promise.resolve();
      });
      expect(Number(screen.getByTestId("soft-auto-close-bar").getAttribute("aria-valuenow"))).toBe(0);
      expect(fake.ctx.close).toHaveBeenCalledTimes(1);
      expect(mockCurrentWindow.close).toHaveBeenCalledTimes(1);
      expect(mockApi.taskComplete).not.toHaveBeenCalled();
      expect(mockApi.reminderDismiss).not.toHaveBeenCalled();

      // Verify start focus sends configured 45 minutes
      vi.useRealTimers();
      mockCurrentWindow.close.mockClear();
      fireEvent.click(screen.getByRole("button", { name: "开始专注（45 分钟）" }));
      await waitFor(() => {
        expect(mockApi.reminderStartFocus).toHaveBeenCalledWith(
          "fire-m7-soft-1",
          "task-m7-1",
          "2026-12-30",
          "rem-m7-1",
          "原始标题",
          45,
        );
        expect(mockCurrentWindow.close).toHaveBeenCalledTimes(1);
      });
    } finally {
      runtimeState.hasTauri = false;
    }
  });

  it("SettingsAppearanceModal exposes animation_level (smooth/vivid/minimal) and desk_calendar_mode (day/month) controls", async () => {
    useAppStore.setState({ settingsDrawerOpen: true });
    render(<SettingsAppearanceModal />);

    await waitFor(() => {
      expect(mockApi.appPreferencesGet).toHaveBeenCalledTimes(1);
    });

    // Tab labels for personalization & consolidated settings
    expect(screen.getByRole("tab", { name: /外观与动效/ })).toBeTruthy();
    expect(screen.getByRole("tab", { name: /提醒与个性化/ })).toBeTruthy();
    expect(screen.getByRole("tab", { name: /数据与同步/ })).toBeTruthy();
    expect(screen.getByRole("tab", { name: /AI 与记忆/ })).toBeTruthy();

    // Animation level radiogroup
    const animGroup = screen.getByRole("radiogroup", { name: "动画强度" });
    fireEvent.click(within(animGroup).getByRole("radio", { name: /炫酷景深/ }));
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ animation_level: "vivid" }),
      );
    });
    fireEvent.click(within(animGroup).getByRole("radio", { name: /极简轻动效/ }));
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ animation_level: "minimal" }),
      );
    });

    // Desk calendar mode radiogroup
    const deskGroup = screen.getByRole("radiogroup", { name: "主页日历形态" });
    fireEvent.click(within(deskGroup).getByRole("radio", { name: /小数字（一页一月）/ }));
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ desk_calendar_mode: "month" }),
      );
    });

    // Default calendar view + lunar toggle
    const calGroup = screen.getByRole("radiogroup", { name: "日历默认视图" });
    fireEvent.click(within(calGroup).getByRole("radio", { name: "月" }));
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ calendar_default_mode: "month" }),
      );
    });
    fireEvent.click(screen.getByRole("switch", { name: "默认显示农历" }));
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ calendar_show_lunar: false }),
      );
    });
  });

  it("SettingsDesktopTab exposes Windows popup/Toast switches, no-focus-steal, soft auto-close, sound preset + local audio upload + volume + preview, reminder template editor with live preview, snooze/focus/task defaults, and on Android exposes dual local-alarm / system-calendar switches + calendar account picker", async () => {
    const fake = createFakeAudioContext();
    (globalThis as { AudioContext?: unknown }).AudioContext = fake.AudioContextCtor;

    // --- Desktop Mode ---
    const { unmount } = render(<SettingsDesktopTab />);
    await waitFor(() => {
      expect(mockApi.appPreferencesGet).toHaveBeenCalled();
      expect(mockApi.deviceReminderSettingsGet).toHaveBeenCalled();
    });

    // Windows popup / Toast / no-focus-steal / auto-close
    fireEvent.click(screen.getByRole("switch", { name: "Windows 右下角交互卡片" }));
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ windows_popup_enabled: false }),
      );
    });
    fireEvent.click(screen.getByRole("switch", { name: "Windows 系统通知（Toast）" }));
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ windows_system_toast_enabled: false }),
      );
    });
    fireEvent.click(screen.getByRole("switch", { name: "弹出时不抢夺前台焦点" }));
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ windows_popup_steal_focus: true }),
      );
    });
    fireEvent.change(screen.getByLabelText("轻提醒自动收起"), { target: { value: "15" } });
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ windows_soft_popup_auto_close_sec: 15 }),
      );
    });

    // Sound preset, volume, preview, 5MB rejection, and custom upload
    fireEvent.change(screen.getByLabelText("轻提醒提示音"), { target: { value: "zen_bowl" } });
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ sound_preset: "zen_bowl" }),
      );
    });
    fireEvent.change(screen.getByLabelText("提醒音量"), { target: { value: "0.5" } });
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ sound_volume: 0.5 }),
      );
    });
    fireEvent.click(screen.getByRole("button", { name: "试听轻提醒提示音" }));
    expect(fake.AudioContextCtor).toHaveBeenCalledTimes(1);

    const fileInput = screen.getByTestId("custom-sound-file-input");
    const bigFile = new File([new Uint8Array(5 * 1024 * 1024 + 1)], "huge.mp3", {
      type: "audio/mpeg",
    });
    fireEvent.change(fileInput, { target: { files: [bigFile] } });
    await waitFor(() => {
      expect(screen.getByRole("alert").textContent).toContain("5 MB");
    });
    expect(mockApi.reminderSoundImport).not.toHaveBeenCalled();

    const smallFile = new File([new Uint8Array([0x49, 0x44, 0x33])], "ding.mp3", {
      type: "audio/mpeg",
    });
    fireEvent.change(fileInput, { target: { files: [smallFile] } });
    await waitFor(() => {
      expect(mockApi.reminderSoundImport).toHaveBeenCalledWith("ding.mp3", expect.any(String));
      expect(screen.getByText("ding.mp3")).toBeTruthy();
    });

    // Reminder template editor & live preview
    const titleTpl = screen.getByLabelText("提醒标题模板");
    fireEvent.change(titleTpl, { target: { value: "[{{优先级}}] {{任务名}}" } });
    await waitFor(() => {
      expect(screen.getByTestId("reminder-template-preview").textContent).toContain(
        "[高] 提交季度总结",
      );
    });
    fireEvent.click(screen.getByRole("button", { name: "插入 {{第0步}}" }));
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({
          reminder_title_template: expect.stringContaining("{{第0步}}"),
        }),
      );
    });

    // Snooze presets & focus defaults
    fireEvent.change(screen.getByLabelText("稍后提醒预设"), { target: { value: "5, 15, 30" } });
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ reminder_snooze_presets: [5, 15, 30] }),
      );
    });
    fireEvent.change(screen.getByLabelText("默认专注时长"), { target: { value: "40" } });
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ default_focus_minutes: 40 }),
      );
    });
    fireEvent.change(screen.getByLabelText("默认优先级"), { target: { value: "high" } });
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ default_task_priority: "high" }),
      );
    });

    unmount();

    // --- Android Mode ---
    const bridge = makeBridge();
    window.FaroAndroidBridge = bridge;
    mockApi.deviceReminderSettingsSave.mockClear();

    render(<SettingsDesktopTab />);
    expect(await screen.findByTestId("hyperos-item-calendar")).toBeTruthy();

    fireEvent.click(screen.getByRole("switch", { name: "Faro 本地闹钟与通知" }));
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ android_local_alarm_enabled: false }),
      );
      expect(bridge.rescheduleAlarms).toHaveBeenCalled();
    });

    fireEvent.click(screen.getByRole("switch", { name: "同步任务到手机系统日历" }));
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ android_calendar_sync_enabled: true }),
      );
      expect(bridge.triggerCalendarSync).toHaveBeenCalled();
    });

    const calSelect = screen.getByLabelText("选择同步目标系统日历");
    expect(calSelect.textContent).toContain("小米日历");
    expect(calSelect.textContent).toContain("工作日程");
    fireEvent.change(calSelect, { target: { value: "9" } });
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ android_calendar_id: 9 }),
      );
    });
  });

  it("SettingsBackupTab exports faro-backup-YYYY-MM-DD.json and SettingsSyncTab accepts only faro://pair URIs", async () => {
    Object.defineProperty(URL, "createObjectURL", {
      configurable: true,
      value: vi.fn(() => "blob:faro-backup"),
    });
    Object.defineProperty(URL, "revokeObjectURL", {
      configurable: true,
      value: vi.fn(),
    });
    const clickSpy = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});

    try {
      const { unmount } = render(<SettingsBackupTab />);
      fireEvent.click(screen.getByRole("button", { name: /导出完整备份/ }));
      await waitFor(() => {
        expect(mockApi.backupExportJson).toHaveBeenCalledTimes(1);
        expect(screen.getByTestId("json-backup-section").textContent).toMatch(
          /faro-backup-\d{4}-\d{2}-\d{2}\.json/,
        );
      });
      unmount();

      // Android LAN pairing input accepts faro://pair and ignores non-faro schemes
      window.FaroAndroidBridge = makeBridge();
      render(<SettingsSyncTab />);
      const qrInput = (await screen.findByLabelText("粘贴配对二维码内容")) as HTMLInputElement;
      expect(qrInput.placeholder).toContain("faro://pair");

      fireEvent.change(qrInput, {
        target: { value: "faro://pair?host=192.168.1.88&port=47821&code=123456" },
      });
      expect((screen.getByLabelText("主机地址") as HTMLInputElement).value).toBe(
        "192.168.1.88:47821",
      );
      expect((screen.getByLabelText("6 位配对码") as HTMLInputElement).value).toBe("123456");

      fireEvent.change(qrInput, {
        target: { value: "legacy://pair?host=10.0.0.9&port=19456&code=654321" },
      });
      expect((screen.getByLabelText("主机地址") as HTMLInputElement).value).toBe(
        "192.168.1.88:47821",
      );
      expect((screen.getByLabelText("6 位配对码") as HTMLInputElement).value).toBe("123456");
    } finally {
      clickSpy.mockRestore();
    }
  });

  it("Fix Round 1: snoozeDraft stays stable mid-typing, failed Android saves skip native side effects, ungranted calendar permission defers sync, and AI tab mentions 39 faro mcp / /mcp tools", async () => {
    // 1. snoozeDraft editing stability (trailing comma/space, unspaced commas, duplicate validation)
    const desktopView = render(<SettingsDesktopTab />);
    const snoozeInput = (await screen.findByLabelText("稍后提醒预设")) as HTMLInputElement;
    fireEvent.focus(snoozeInput);
    fireEvent.change(snoozeInput, { target: { value: "10, 20, 30, " } });
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ reminder_snooze_presets: [10, 20, 30] }),
      );
    });
    expect(snoozeInput.value).toBe("10, 20, 30, ");

    fireEvent.change(snoozeInput, { target: { value: "5,15" } });
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ reminder_snooze_presets: [5, 15] }),
      );
    });
    expect(snoozeInput.value).toBe("5,15");

    mockApi.appPreferencesSave.mockClear();
    fireEvent.change(snoozeInput, { target: { value: "5, 5" } });
    expect(snoozeInput.value).toBe("5, 5");
    expect(screen.getByText("稍后提醒分钟数不能重复")).toBeTruthy();
    expect(mockApi.appPreferencesSave).not.toHaveBeenCalled();

    fireEvent.change(snoozeInput, { target: { value: "5,15" } });
    fireEvent.blur(snoozeInput);
    expect(snoozeInput.value).toBe("5, 15");
    desktopView.unmount();

    // 2. Android save failure skips native calls & success toasts; missing calendar permission defers sync
    const bridge = makeBridge({
      getPermissionStatus: vi.fn(() =>
        JSON.stringify({
          platform: "android",
          isHyperOs: true,
          manufacturer: "Xiaomi",
          sdkInt: 35,
          exactAlarmGranted: true,
          notificationsGranted: true,
          fullScreenIntentGranted: true,
          batteryOptimizationIgnored: true,
          calendarGranted: false,
        }),
      ),
    });
    window.FaroAndroidBridge = bridge;
    usePreferencesStore.setState({
      reminderSettings: {
        ...DEFAULT_DEVICE_REMINDER_SETTINGS,
        android_local_alarm_enabled: true,
        android_calendar_sync_enabled: false,
      },
    });
    mockApi.deviceReminderSettingsGet.mockResolvedValueOnce({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      android_local_alarm_enabled: true,
      android_calendar_sync_enabled: false,
    });
    const androidView = render(<SettingsDesktopTab />);
    await screen.findByTestId("hyperos-item-calendar");

    // Failed local alarm save -> no reschedule, error shown, no success toast
    mockApi.deviceReminderSettingsSave.mockRejectedValueOnce(new Error("闹钟保存失败"));
    fireEvent.click(screen.getByRole("switch", { name: "Faro 本地闹钟与通知" }));
    await waitFor(() => {
      expect(screen.getByRole("alert").textContent).toContain("闹钟保存失败");
    });
    expect(bridge.rescheduleAlarms).not.toHaveBeenCalled();
    expect(screen.queryByText(/已关闭 Faro 本地闹钟与通知/)).toBeNull();

    // Failed calendar sync toggle save -> no permission dialog, no sync, no success toast
    mockApi.deviceReminderSettingsSave.mockRejectedValueOnce(new Error("日历开关保存失败"));
    fireEvent.click(screen.getByRole("switch", { name: "同步任务到手机系统日历" }));
    await waitFor(() => {
      expect(screen.getByRole("alert").textContent).toContain("日历开关保存失败");
    });
    expect(bridge.requestCalendarPermissions).not.toHaveBeenCalled();
    expect(bridge.triggerCalendarSync).not.toHaveBeenCalled();
    expect(screen.queryByText(/已开启系统日历同步/)).toBeNull();

    // Succeeding calendar sync toggle when calendarGranted is false -> requests permission & defers sync
    mockApi.deviceReminderSettingsSave.mockResolvedValueOnce({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      android_local_alarm_enabled: true,
      android_calendar_sync_enabled: true,
    });
    fireEvent.click(screen.getByRole("switch", { name: "同步任务到手机系统日历" }));
    await waitFor(() => {
      expect(bridge.requestCalendarPermissions).toHaveBeenCalledTimes(1);
      expect(screen.getByText(/请在系统弹窗中授予日历权限后再同步/)).toBeTruthy();
    });
    expect(bridge.triggerCalendarSync).not.toHaveBeenCalled();

    // Failed calendar account save -> skips triggerAndroidCalendarSync
    mockApi.deviceReminderSettingsSave.mockRejectedValueOnce(new Error("日历账户保存失败"));
    fireEvent.change(screen.getByLabelText("选择同步目标系统日历"), { target: { value: "9" } });
    await waitFor(() => {
      expect(screen.getByRole("alert").textContent).toContain("日历账户保存失败");
    });
    expect(bridge.triggerCalendarSync).not.toHaveBeenCalled();
    androidView.unmount();

    // 4. SettingsAiMemoryTab explicitly mentions 39 tools and faro mcp / /mcp
    render(<SettingsAiMemoryTab />);
    const aiTab = await screen.findByTestId("settings-ai-memory-tab");
    expect(aiTab.textContent).toContain("39 个全量控制工具");
    expect(aiTab.textContent).toContain("faro mcp");
    expect(aiTab.textContent).toContain("/mcp");
  });
});

describe("Final Fix Wave regressions", () => {
  it("resolveWallpaperCssValue blocks remote URLs, unsafe schemes, control chars and escapes CSS url strings", () => {
    for (const bad of [
      "https://evil.example/bg.png",
      "http://evil.example/bg.png",
      "//evil.example/bg.png",
      "ftp://evil.example/bg.png",
      "javascript:alert(1)",
      "file:///C:/bg.png",
      "data:text/html,<script>alert(1)</script>",
      "data:image/svg+xml;base64,PHN2Zz4=",
      "asset://evil.example/bg.png",
      "C:\\bg.png\nurl(https://evil.example/x)",
      "C:\\bg.png\r\n",
      "C:\\bg.png\0x",
    ]) {
      expect(resolveWallpaperCssValue(bad), bad).toBe("none");
    }

    expect(resolveWallpaperCssValue(null)).toBe("none");
    expect(resolveWallpaperCssValue("   ")).toBe("none");
    expect(resolveWallpaperCssValue("C:\\wallpapers\\forest.png")).toBe(
      'url("C:\\\\wallpapers\\\\forest.png")',
    );
    expect(resolveWallpaperCssValue('C:\\wall"papers\\a.png')).toBe(
      'url("C:\\\\wall\\"papers\\\\a.png")',
    );
    expect(resolveWallpaperCssValue("data:image/png;base64,iVBORw0KGgo=")).toBe(
      'url("data:image/png;base64,iVBORw0KGgo=")',
    );
    expect(resolveWallpaperCssValue("asset://localhost/C%3A/bg.png")).toBe(
      'url("asset://localhost/C%3A/bg.png")',
    );
  });

  it("TaskComposerCard retries failed subtasks without creating a duplicate parent task", async () => {
    let subtask2Attempts = 0;
    let createdParentListId: string | null = null;
    const onCreateTask = vi.fn(
      async (input: { title: string; list_id?: string | null; parent_task_id?: string | null }) => {
        if (input.title === "子项二" && subtask2Attempts === 0) {
          subtask2Attempts += 1;
          throw new Error("子项二保存失败");
        }
        if (input.title === "子项二") {
          subtask2Attempts += 1;
        }
        if (!input.parent_task_id) {
          createdParentListId = input.list_id ?? "list-work";
        }
        return {
          id: input.parent_task_id ? `sub-${input.title}` : "parent-1",
          parent_task_id: input.parent_task_id ?? null,
          root_task_id: null,
          depth: input.parent_task_id ? 1 : 0,
          list_id: input.parent_task_id ? input.list_id ?? null : createdParentListId,
          title: input.title,
          notes_md: "",
          priority: "none" as const,
          status: "todo" as const,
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
        };
      },
    );

    render(
      <TaskComposerCard
        activeView={{ key: "today" }}
        viewTitle="今天"
        lists={useAppStore.getState().lists}
        tags={[]}
        todayDate="2026-12-25"
        timezone="Asia/Shanghai"
        onCreateTask={onCreateTask}
      />,
    );

    const titleInput = screen.getByTestId("quick-add-input");
    fireEvent.change(titleInput, { target: { value: "父任务" } });
    fireEvent.click(screen.getByTestId("composer-more-toggle"));

    const subInput = screen.getByLabelText("添加初始子任务");
    fireEvent.change(subInput, { target: { value: "子项一" } });
    fireEvent.click(screen.getByRole("button", { name: "添加子项" }));
    fireEvent.change(subInput, { target: { value: "子项二" } });
    fireEvent.click(screen.getByRole("button", { name: "添加子项" }));

    fireEvent.submit(titleInput.closest("form")!);

    await waitFor(() => {
      expect(screen.getByRole("alert").textContent).toContain("子项二保存失败");
    });
    expect(onCreateTask).toHaveBeenCalledTimes(3); // parent + sub1 + failed sub2

    // Retry submit -> must NOT re-create parent or sub1, only retries sub2
    fireEvent.submit(titleInput.closest("form")!);

    await waitFor(() => {
      expect(onCreateTask).toHaveBeenCalledTimes(4);
      expect((screen.getByTestId("quick-add-input") as HTMLInputElement).value).toBe("");
    });
    expect(onCreateTask.mock.calls.filter(([arg]) => !arg.parent_task_id)).toHaveLength(1);
    expect(onCreateTask).toHaveBeenNthCalledWith(4, {
      title: "子项二",
      parent_task_id: "parent-1",
      list_id: createdParentListId,
      is_all_day: true,
    });
  });

  it("SettingsAppearanceModal surfaces updatePreferences errors visibly", async () => {
    mockApi.appPreferencesSave.mockRejectedValueOnce(new Error("偏好写入失败"));
    useThemeStore.setState({
      theme: { ...DEFAULT_THEME_CONFIG },
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE },
      error: null,
    });
    usePreferencesStore.setState({
      preferences: { ...DEFAULT_APP_PREFERENCES },
      error: null,
    });

    render(<SettingsAppearanceModal open onClose={() => {}} />);

    const animGroup = await screen.findByRole("radiogroup", { name: "动画强度" });
    fireEvent.click(within(animGroup).getAllByRole("radio")[0]);

    const banner = await screen.findByTestId("preferences-error-banner");
    expect(banner.textContent).toContain("偏好写入失败");

    fireEvent.click(screen.getByLabelText("关闭偏好设置错误提示"));
    await waitFor(() => {
      expect(screen.queryByTestId("preferences-error-banner")).toBeNull();
    });
  });

  it("SettingsDesktopTab triggers Android calendar sync on reminder minutes, horizon days, and all-day changes", async () => {
    const bridge = makeBridge({
      getPermissionStatus: vi.fn(() =>
        JSON.stringify({
          platform: "android",
          isHyperOs: true,
          manufacturer: "Xiaomi",
          sdkInt: 35,
          exactAlarmGranted: true,
          notificationsGranted: true,
          fullScreenIntentGranted: true,
          batteryOptimizationIgnored: true,
          calendarGranted: true,
        }),
      ),
    });
    window.FaroAndroidBridge = bridge;
    const baseSettings = {
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      android_local_alarm_enabled: true,
      android_calendar_sync_enabled: true,
      android_calendar_reminder_minutes: 10,
      android_calendar_sync_horizon_days: 30,
      android_calendar_sync_all_day: true,
    };
    usePreferencesStore.setState({ reminderSettings: { ...baseSettings }, error: null });
    mockApi.deviceReminderSettingsGet.mockResolvedValueOnce({ ...baseSettings });
    mockApi.deviceReminderSettingsSave.mockImplementation(async (next: DeviceReminderSettings) => next);

    render(<SettingsDesktopTab />);
    await screen.findByTestId("hyperos-item-calendar");

    fireEvent.change(screen.getByLabelText("系统日历默认提前分钟数"), { target: { value: "15" } });
    await waitFor(() => expect(bridge.triggerCalendarSync).toHaveBeenCalledTimes(1));

    fireEvent.change(screen.getByLabelText("系统日历向前同步天数"), { target: { value: "60" } });
    await waitFor(() => expect(bridge.triggerCalendarSync).toHaveBeenCalledTimes(2));

    fireEvent.click(screen.getByRole("switch", { name: "同步全天任务" }));
    await waitFor(() => expect(bridge.triggerCalendarSync).toHaveBeenCalledTimes(3));
  });
});
