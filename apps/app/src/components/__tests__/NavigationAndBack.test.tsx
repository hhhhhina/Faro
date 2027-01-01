import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

const navListeners = vi.hoisted(() => ({
  back: null as (() => void) | null,
  forward: null as (() => void) | null,
  tauriRuntime: true,
}));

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
  economySummary: vi.fn(),
  wishList: vi.fn(),
  brainDumpList: vi.fn(),
  appPreferencesGet: vi.fn(),
  deviceReminderSettingsGet: vi.fn(),
}));

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    hasTauriRuntime: () => navListeners.tauriRuntime,
    onDataChanged: vi.fn(async () => () => {}),
    onFocusSync: vi.fn(async () => () => {}),
    onWidgetStyleChanged: vi.fn(async () => () => {}),
    onNavBack: vi.fn(async (cb: () => void) => {
      navListeners.back = cb;
      return () => {
        if (navListeners.back === cb) navListeners.back = null;
      };
    }),
    onNavForward: vi.fn(async (cb: () => void) => {
      navListeners.forward = cb;
      return () => {
        if (navListeners.forward === cb) navListeners.forward = null;
      };
    }),
    windowControls: {
      minimize: vi.fn(async () => {}),
      toggleMaximize: vi.fn(async () => {}),
      close: vi.fn(async () => {}),
    },
  };
});

import type { Task } from "../../lib/api";
import { App } from "../../App";
import { useAppStore } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import { useNavigationStore, viewsEqual } from "../../stores/navigationStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { Sidebar } from "../Sidebar";
import { SingleStepTunnelModal } from "../SingleStepTunnelModal";
import { HistoryDrawer } from "../HistoryDrawer";

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: "task-nav-1",
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title: "Navigation Task",
    notes_md: "",
    priority: "none",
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

function dispatchPointer(
  target: EventTarget,
  type: "pointerdown" | "pointermove" | "pointerup",
  init: { button?: number; clientX: number; clientY: number },
) {
  act(() => {
    const ev = new MouseEvent(type, {
      bubbles: true,
      cancelable: true,
      button: init.button ?? 0,
      clientX: init.clientX,
      clientY: init.clientY,
    });
    target.dispatchEvent(ev);
  });
}

describe("Navigation history stack, overlay registry, desktop side buttons & Android back", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    navListeners.back = null;
    navListeners.forward = null;
    navListeners.tauriRuntime = true;

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([makeTask()]);
    mockApi.taskGet.mockResolvedValue(makeTask());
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
    mockApi.focusRuntimeGet.mockResolvedValue({
      active_session_id: null,
      task_id: null,
      title: "",
      mode: "countdown",
      phase: "idle",
      target_minutes: 25,
      started_at_ms: null,
      is_running: false,
      updated_at_ms: 0,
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
    mockApi.wishList.mockResolvedValue([]);
    mockApi.brainDumpList.mockResolvedValue([]);
    mockApi.appPreferencesGet.mockResolvedValue({
      desk_calendar_mode: "day",
      animation_level: "minimal",
      reminder_title_template: "Faro 提醒 · {{任务名}}",
      reminder_body_template: "{{自定义语}}",
      reminder_snooze_presets: [10, 20, 30, 60],
      reminder_auto_escalate_on_snooze: true,
      default_focus_minutes: 25,
      default_break_minutes: 5,
      default_icebreaker_minutes: 5,
      default_task_priority: "none",
      default_task_resistance: "l1",
      default_task_reminder_mode: "soft",
      default_all_day_reminder_time: "09:00",
      default_task_list_id: null,
      sound_effects_enabled: true,
      calendar_default_mode: "day",
      calendar_show_lunar: true,
    });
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

    useNavigationStore.getState().reset();
    useFocusStore.getState().reset();
    useThemeStore.setState({
      theme: { ...DEFAULT_THEME_CONFIG },
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE },
    });
    useAppStore.setState({
      activeView: { key: "today" },
      tasks: [makeTask()],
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
      todayDate: "2026-12-25",
      timezone: "Asia/Shanghai",
      error: null,
      loading: false,
    });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    useNavigationStore.getState().reset();
    delete window.__faroBack;
  });

  it("1. LIFO overlay unwind closes popover -> modal -> drawer before popping view history and returns false at root", async () => {
    render(<App />);
    await waitFor(() => expect(typeof window.__faroBack).toBe("function"));

    // Navigate from today -> calendar so view history has [today]
    await act(async () => {
      await useAppStore.getState().setActiveView({
        key: "calendar",
        initialDate: "2026-12-25",
        initialMode: "day",
      });
    });
    expect(useAppStore.getState().activeView.key).toBe("calendar");

    // 1) Open TaskDetailDrawer (drawer)
    act(() => {
      useAppStore.getState().selectTask("task-nav-1", makeTask());
    });
    await screen.findByTestId("task-detail-drawer");

    // 2) Open SettingsAppearanceModal (modal)
    act(() => {
      useAppStore.getState().setSettingsDrawerOpen(true);
    });
    await screen.findByTestId("settings-appearance-modal");

    // 3) Open CalendarView timeblock creation popover (popover)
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
    dispatchPointer(dayCol, "pointerdown", { button: 0, clientX: 100, clientY: 16 * 48 });
    dispatchPointer(window, "pointermove", { clientX: 100, clientY: 17 * 48 });
    dispatchPointer(window, "pointerup", { clientX: 100, clientY: 17 * 48 });
    await screen.findByTestId("timeblock-create-popover");

    // Unwind 1: popover closes first
    let handled = false;
    act(() => {
      handled = Boolean(window.__faroBack?.());
    });
    expect(handled).toBe(true);
    await waitFor(() => expect(screen.queryByTestId("timeblock-create-popover")).toBeNull());
    expect(useAppStore.getState().settingsDrawerOpen).toBe(true);
    expect(useAppStore.getState().selectedTaskId).toBe("task-nav-1");
    expect(useAppStore.getState().activeView.key).toBe("calendar");

    // Unwind 2: modal closes second
    act(() => {
      handled = Boolean(window.__faroBack?.());
    });
    expect(handled).toBe(true);
    expect(useAppStore.getState().settingsDrawerOpen).toBe(false);
    expect(useAppStore.getState().selectedTaskId).toBe("task-nav-1");
    expect(useAppStore.getState().activeView.key).toBe("calendar");

    // Unwind 3: drawer closes third
    act(() => {
      handled = Boolean(window.__faroBack?.());
    });
    expect(handled).toBe(true);
    expect(useAppStore.getState().selectedTaskId).toBeNull();
    expect(useAppStore.getState().activeView.key).toBe("calendar");

    // Unwind 4: view history pops calendar -> today
    act(() => {
      handled = Boolean(window.__faroBack?.());
    });
    expect(handled).toBe(true);
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("today"));

    // Unwind 5: at root returns false cleanly without throwing
    act(() => {
      handled = Boolean(window.__faroBack?.());
    });
    expect(handled).toBe(false);
    expect(useAppStore.getState().activeView.key).toBe("today");
  });

  it("1b. SingleStepTunnelModal, HistoryDrawer and mobile drawer register in LIFO back stack", async () => {
    const closeTunnel = vi.fn();
    const closeMobileDrawer = vi.fn();
    const task = makeTask();

    const { rerender } = render(
      <>
        <Sidebar mobileDrawerOpen onCloseMobileDrawer={closeMobileDrawer} />
        <HistoryDrawer />
        <SingleStepTunnelModal task={null} onClose={closeTunnel} />
      </>,
    );

    await act(async () => {
      useAppStore.getState().openHistoryDrawer("undo");
    });

    rerender(
      <>
        <Sidebar mobileDrawerOpen onCloseMobileDrawer={closeMobileDrawer} />
        <HistoryDrawer />
        <SingleStepTunnelModal task={task} onClose={closeTunnel} />
      </>,
    );

    expect(useNavigationStore.getState().overlays.length).toBe(3);

    // LIFO order: tunnel -> history drawer -> mobile drawer
    expect(useNavigationStore.getState().popTopOverlay()).toBe(true);
    expect(closeTunnel).toHaveBeenCalledTimes(1);
    expect(useNavigationStore.getState().popTopOverlay()).toBe(true);
    expect(useAppStore.getState().historyDrawerOpen).toBe(false);
    expect(useNavigationStore.getState().popTopOverlay()).toBe(true);
    expect(closeMobileDrawer).toHaveBeenCalledTimes(1);
    expect(useNavigationStore.getState().popTopOverlay()).toBe(false);
  });

  it("2. View history supports back/forward, clears forwardStack on new navigation, deduplicates identical views, and bounds stack to 50", async () => {
    expect(viewsEqual({ key: "today" }, { key: "today" })).toBe(true);
    expect(
      viewsEqual(
        { key: "today", scope: { kind: "list", listId: "a" } },
        { key: "today", scope: { kind: "list", listId: "b" } },
      ),
    ).toBe(false);
    expect(
      viewsEqual(
        { key: "today", scope: { kind: "tag", tag: "work" } },
        { key: "today", scope: { kind: "tag", tag: "work" } },
      ),
    ).toBe(true);
    expect(
      viewsEqual(
        { key: "today", displayMode: "list" },
        { key: "today", displayMode: "matrix" },
      ),
    ).toBe(false);
    expect(
      viewsEqual(
        { key: "focus", tab: "timer" },
        { key: "focus", tab: "habits" },
      ),
    ).toBe(false);
    expect(
      viewsEqual(
        { key: "calendar", initialDate: "2026-12-25", initialMode: "day" },
        { key: "calendar", initialDate: "2026-12-25", initialMode: "week" },
      ),
    ).toBe(false);

    const { setActiveView } = useAppStore.getState();

    // Navigate today -> today (no duplicate)
    await setActiveView({ key: "today" });
    expect(useNavigationStore.getState().backStack).toEqual([]);

    // Navigate today -> calendar -> focus -> calendar
    await setActiveView({ key: "calendar" });
    await setActiveView({ key: "focus", tab: "timer" });
    await setActiveView({ key: "calendar" });
    expect(useNavigationStore.getState().backStack.map((v) => v.key)).toEqual([
      "today",
      "calendar",
      "focus",
    ]);

    const applyView = (v: typeof useAppStore extends { getState: () => { activeView: infer V } } ? V : never) => {
      void useAppStore.getState().setActiveView(v, { recordHistory: false });
    };

    // Go back twice: calendar -> focus -> calendar
    expect(
      useNavigationStore.getState().goBack(useAppStore.getState().activeView, applyView),
    ).toBe(true);
    expect(useAppStore.getState().activeView.key).toBe("focus");

    expect(
      useNavigationStore.getState().goBack(useAppStore.getState().activeView, applyView),
    ).toBe(true);
    expect(useAppStore.getState().activeView.key).toBe("calendar");
    expect(useNavigationStore.getState().forwardStack.map((v) => v.key)).toEqual([
      "calendar",
      "focus",
    ]);

    // Go forward once: calendar -> focus
    expect(
      useNavigationStore.getState().goForward(useAppStore.getState().activeView, applyView),
    ).toBe(true);
    expect(useAppStore.getState().activeView.key).toBe("focus");
    expect(useNavigationStore.getState().forwardStack.map((v) => v.key)).toEqual([
      "calendar",
    ]);

    // New navigation clears forwardStack
    await useAppStore.getState().setActiveView({ key: "today", displayMode: "matrix" });
    expect(useNavigationStore.getState().forwardStack).toEqual([]);

    // Bounded to 50 entries
    for (let i = 0; i < 65; i += 1) {
      await useAppStore
        .getState()
        .setActiveView({ key: "today", scope: { kind: "list", listId: `list-${i}` } });
    }
    expect(useNavigationStore.getState().backStack.length).toBe(50);
  });

  it("3. Desktop mouse side buttons, Alt+Arrow keys, titlebar buttons trigger back/forward, and duplicate DOM+native events dedupe within 120ms", async () => {
    render(<App />);
    await waitFor(() => expect(navListeners.back).toBeTypeOf("function"));
    await waitFor(() => expect(navListeners.forward).toBeTypeOf("function"));

    const backBtn = screen.getByRole("button", { name: "返回上一步" }) as HTMLButtonElement;
    const forwardBtn = screen.getByRole("button", { name: "前进" }) as HTMLButtonElement;
    expect(backBtn.disabled).toBe(true);
    expect(forwardBtn.disabled).toBe(true);

    // Navigate today -> calendar -> focus
    await act(async () => {
      await useAppStore.getState().setActiveView({ key: "calendar" });
      await useAppStore.getState().setActiveView({ key: "focus", tab: "timer" });
    });
    expect(backBtn.disabled).toBe(false);
    expect(forwardBtn.disabled).toBe(true);

    // Verify mousedown & auxclick call preventDefault for button 3/4
    const mdBack = new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 3 });
    window.dispatchEvent(mdBack);
    expect(mdBack.defaultPrevented).toBe(true);

    const auxForward = new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 4 });
    window.dispatchEvent(auxForward);
    expect(auxForward.defaultPrevented).toBe(true);

    // Duplicate DOM mouseup (button 3) + native faro://nav-back within 120ms triggers back ONLY ONCE
    const nowSpy = vi.spyOn(Date, "now");
    nowSpy.mockReturnValue(1_000);
    act(() => {
      const muBack = new MouseEvent("mouseup", { bubbles: true, cancelable: true, button: 3 });
      window.dispatchEvent(muBack);
      expect(muBack.defaultPrevented).toBe(true);
    });
    nowSpy.mockReturnValue(1_050);
    act(() => {
      navListeners.back?.();
    });
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("calendar"));
    expect(useNavigationStore.getState().backStack.map((v) => v.key)).toEqual(["today"]);
    expect(forwardBtn.disabled).toBe(false);

    // After 120ms, mouseup button 4 goes forward: calendar -> focus
    nowSpy.mockReturnValue(1_200);
    act(() => {
      window.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, cancelable: true, button: 4 }));
    });
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("focus"));

    // Rapid Back -> Forward rocking within 120ms (opposite direction) is NOT dropped
    nowSpy.mockReturnValue(2_000);
    act(() => {
      window.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, cancelable: true, button: 3 }));
    });
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("calendar"));

    nowSpy.mockReturnValue(2_040);
    act(() => {
      window.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, cancelable: true, button: 4 }));
    });
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("focus"));

    // Alt+ArrowLeft goes back, Alt+ArrowRight goes forward; IME composing is ignored
    act(() => {
      const imeEv = new KeyboardEvent("keydown", {
        bubbles: true,
        cancelable: true,
        key: "ArrowLeft",
        altKey: true,
        isComposing: true,
      });
      window.dispatchEvent(imeEv);
    });
    expect(useAppStore.getState().activeView.key).toBe("focus");

    act(() => {
      window.dispatchEvent(
        new KeyboardEvent("keydown", {
          bubbles: true,
          cancelable: true,
          key: "ArrowLeft",
          altKey: true,
        }),
      );
    });
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("calendar"));

    act(() => {
      window.dispatchEvent(
        new KeyboardEvent("keydown", {
          bubbles: true,
          cancelable: true,
          key: "ArrowRight",
          altKey: true,
        }),
      );
    });
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("focus"));

    // Titlebar back/forward buttons
    fireEvent.click(backBtn);
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("calendar"));
    fireEvent.click(forwardBtn);
    await waitFor(() => expect(useAppStore.getState().activeView.key).toBe("focus"));

    nowSpy.mockRestore();
  });
});
