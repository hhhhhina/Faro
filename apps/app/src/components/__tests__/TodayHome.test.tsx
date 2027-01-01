import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";

const mockApi = vi.hoisted(() => ({
  listsAll: vi.fn(),
  listCreate: vi.fn(),
  listDelete: vi.fn(),
  tagsList: vi.fn(),
  tasksList: vi.fn(),
  taskGet: vi.fn(),
  taskCreate: vi.fn(),
  taskUpdate: vi.fn(),
  taskComplete: vi.fn(),
  taskDelete: vi.fn(),
  occurrenceComplete: vi.fn(),
  calendarRange: vi.fn(),
  eisenhowerList: vi.fn(),
  habitsStatus: vi.fn(),
  habitCheckin: vi.fn(),
  focusStart: vi.fn(),
  focusFinish: vi.fn(),
  focusStats: vi.fn(),
  focusRuntimeGet: vi.fn(),
  focusRuntimeSync: vi.fn(),
  undoHistory: vi.fn(),
  themeGet: vi.fn(),
  themeSave: vi.fn(),
  localAppearanceGet: vi.fn(),
  localAppearanceSave: vi.fn(),
  appPreferencesGet: vi.fn(),
  appPreferencesSave: vi.fn(),
  deviceReminderSettingsGet: vi.fn(),
  deviceReminderSettingsSave: vi.fn(),
  settingsCatalogGet: vi.fn(),
  economySummary: vi.fn(),
  wishList: vi.fn(),
  economyLedgerList: vi.fn(),
  aiHubStatusGet: vi.fn(),
  aiRequestList: vi.fn(),
  aiRequestCreate: vi.fn(),
  aiProposalList: vi.fn(),
  aiActivityList: vi.fn(),
  memoryList: vi.fn(),
  mcpConfigGet: vi.fn(),
  aiProviderGet: vi.fn(),
  syncStatus: vi.fn(),
  syncLanClientStatus: vi.fn(),
  syncWebdavGet: vi.fn(),
  widgetListState: vi.fn(),
  autostartGet: vi.fn(),
  deviceReminderPolicyGet: vi.fn(),
  reminderSoundReadDataUrl: vi.fn(),
  windowApplyBackdrop: vi.fn(),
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
    onNavBack: vi.fn(async () => () => {}),
    onNavForward: vi.fn(async () => () => {}),
    windowControls: {
      minimize: vi.fn(async () => {}),
      toggleMaximize: vi.fn(async () => {}),
      close: vi.fn(async () => {}),
    },
  };
});

import type {
  AiHubStatus,
  AiProposal,
  AiRequest,
  EconomySummary,
  FocusStats,
  HabitStatusItem,
  List,
  Task,
  Wish,
} from "../../lib/api";
import {
  DEFAULT_APP_PREFERENCES,
  DEFAULT_DEVICE_REMINDER_SETTINGS,
  DEFAULT_SETTINGS_CATALOG,
} from "../../lib/api";
import { App } from "../../App";
import { useAiHubStore } from "../../stores/aiHubStore";
import { useAppStore } from "../../stores/appStore";
import { useEconomyStore } from "../../stores/economyStore";
import { useFocusStore } from "../../stores/focusStore";
import { useNavigationStore } from "../../stores/navigationStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { AdaptiveBubble } from "../home/AdaptiveBubble";
import { TodayHomeView } from "../home/TodayHomeView";

const TODAY = "2026-12-30";

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: "t-1",
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title: "默认任务",
    notes_md: "",
    priority: "medium",
    status: "todo",
    quadrant_override: null,
    is_all_day: true,
    start_date: TODAY,
    end_date: TODAY,
    start_at: null,
    end_at: null,
    timezone: "Asia/Shanghai",
    recurrence_rule_json: null,
    sort_order: 0,
    completed_at: null,
    created_at: 1735500000000,
    updated_at: 1735500000000,
    deleted_at: null,
    tags: [],
    reminders: [],
    ...overrides,
  };
}

function makeHabitStatus(overrides: Partial<HabitStatusItem> = {}): HabitStatusItem {
  return {
    habit: {
      id: "h-1",
      name: "晨跑 20 分钟",
      section: "morning",
      frequency: "daily",
      target_count: 1,
      color: "#10b981",
      icon: null,
      reminder_time: null,
      sort_order: 0,
      is_archived: false,
      created_at: 1735500000000,
      updated_at: 1735500000000,
      deleted_at: null,
    },
    today_count: 0,
    completed: false,
    current_streak: 4,
    ...overrides,
  };
}

function makeSummary(overrides: Partial<EconomySummary> = {}): EconomySummary {
  return {
    spend_balance: 180,
    dream_balance: 420,
    pending_hold_balance: 0,
    wip_open_count: 2,
    wip_overloaded: false,
    today_combo_count: 1,
    today_l1_quick_count: 0,
    locked_t3_wish: null,
    t3_progress_pct: 64,
    ...overrides,
  };
}

function makeWish(overrides: Partial<Wish> = {}): Wish {
  return {
    id: "w-1",
    tier: "t3",
    title: "周末短途旅行",
    cost: 600,
    status: "locked_t3",
    action_url: null,
    created_at: 1735500000000,
    updated_at: 1735500000000,
    deleted_at: null,
    ...overrides,
  };
}

function makeAiStatus(overrides: Partial<AiHubStatus> = {}): AiHubStatus {
  return {
    write_policy: "approve",
    last_seen: {
      agent_name: "claude-desktop",
      seen_at: 1735510000000,
      calls_today: 5,
      day_key: TODAY,
    },
    pending_requests: 1,
    pending_proposals: 1,
    tool_count: 40,
    ...overrides,
  };
}

function makeFocusStats(totalSec = 5400): FocusStats {
  return {
    session_count: 2,
    total_duration_sec: totalSec,
    countdown_duration_sec: totalSec,
    countup_duration_sec: 0,
    by_task: [],
  };
}

class MockResizeObserver {
  static instances: MockResizeObserver[] = [];
  callback: ResizeObserverCallback;
  targets: Element[] = [];

  constructor(callback: ResizeObserverCallback) {
    this.callback = callback;
    MockResizeObserver.instances.push(this);
  }

  observe(target: Element) {
    this.targets.push(target);
  }

  unobserve() {}
  disconnect() {}

  emitWidth(target: Element, width: number) {
    this.callback(
      [
        {
          target,
          contentRect: { width, height: 120 } as DOMRectReadOnly,
        } as ResizeObserverEntry,
      ],
      this as unknown as ResizeObserver,
    );
  }
}

const workList: List = {
  id: "list-work",
  folder_id: null,
  name: "工作",
  color: "#3b82f6",
  icon: null,
  sort_order: 0,
  created_at: 1735500000000,
  updated_at: 1735500000000,
  deleted_at: null,
};

const timedTask = makeTask({
  id: "t-timed",
  title: "产品评审会议",
  priority: "high",
  is_all_day: false,
  start_date: TODAY,
  end_date: TODAY,
  start_at: new Date(2026, 11, 30, 14, 30, 0).getTime(),
  end_at: new Date(2026, 11, 30, 15, 30, 0).getTime(),
});

const regularTask = makeTask({
  id: "t-doc",
  title: "整理设计规范",
  priority: "low",
  is_all_day: true,
});

const pendingRequest: AiRequest = {
  id: "req-1",
  text: "优化本周排期",
  source: "gui",
  kind: "request",
  status: "pending",
  context_json: null,
  result_summary: null,
  batch_id: null,
  created_at: 1735500000000,
  claimed_at: null,
  done_at: null,
  updated_at: 1735500000000,
};

const pendingProposal: AiProposal = {
  id: "prop-1",
  request_id: "req-1",
  tool: "task_update",
  args: {},
  summary: "合并两个重叠会议",
  status: "pending",
  stale_reason: null,
  created_at: 1735500000000,
  decided_at: null,
  batch_id: null,
};

describe("TodayHomeView — Cockpit & Adaptive Bubbles", () => {
  const originalResizeObserver = globalThis.ResizeObserver;

  beforeEach(() => {
    vi.clearAllMocks();
    window.localStorage?.clear?.();
    MockResizeObserver.instances = [];
    globalThis.ResizeObserver = MockResizeObserver as unknown as typeof ResizeObserver;

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [workList] });
    mockApi.tagsList.mockResolvedValue([
      { name: "深度工作", color: null, task_count: 2 },
    ]);
    mockApi.tasksList.mockResolvedValue([timedTask, regularTask]);
    mockApi.taskGet.mockResolvedValue(timedTask);
    mockApi.taskComplete.mockImplementation(async (id: string) => ({
      ...regularTask,
      id,
      status: "done",
      completed_at: Date.now(),
    }));
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [],
      all_day_items: [],
      focus_sessions: [],
      habit_strips: {},
    });
    mockApi.eisenhowerList.mockResolvedValue([
      { task: timedTask, quadrant: "q1_important_urgent" },
    ]);
    mockApi.habitsStatus.mockResolvedValue([makeHabitStatus()]);
    mockApi.habitCheckin.mockResolvedValue(
      makeHabitStatus({ today_count: 1, completed: true }),
    );
    mockApi.focusStats.mockResolvedValue(makeFocusStats(5400));
    mockApi.focusRuntimeGet.mockResolvedValue(null);
    mockApi.focusStart.mockResolvedValue({
      id: "fs-1",
      task_id: timedTask.id,
      title: timedTask.title,
      mode: "countdown",
      started_at: Date.now(),
      ended_at: null,
      duration_sec: null,
      note: null,
      created_at: Date.now(),
      updated_at: Date.now(),
      deleted_at: null,
    });
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG });
    mockApi.themeSave.mockImplementation(async (cfg) => cfg);
    mockApi.localAppearanceGet.mockResolvedValue({
      ...DEFAULT_LOCAL_APPEARANCE,
      home_layout: "cockpit",
      home_bubble_order: [],
    });
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);
    mockApi.appPreferencesGet.mockResolvedValue({ ...DEFAULT_APP_PREFERENCES });
    mockApi.appPreferencesSave.mockImplementation(async (cfg) => cfg);
    mockApi.deviceReminderSettingsGet.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
    });
    mockApi.deviceReminderSettingsSave.mockImplementation(async (cfg) => cfg);
    mockApi.settingsCatalogGet.mockResolvedValue([...DEFAULT_SETTINGS_CATALOG]);
    mockApi.economySummary.mockResolvedValue(
      makeSummary({ locked_t3_wish: makeWish() }),
    );
    mockApi.wishList.mockResolvedValue([makeWish()]);
    mockApi.economyLedgerList.mockResolvedValue([]);
    mockApi.aiHubStatusGet.mockResolvedValue(makeAiStatus());
    mockApi.aiRequestList.mockResolvedValue([pendingRequest]);
    mockApi.aiRequestCreate.mockResolvedValue({
      ...pendingRequest,
      id: "req-plan-today",
      text: "帮我规划今天的日程安排",
    });
    mockApi.aiProposalList.mockResolvedValue([pendingProposal]);
    mockApi.aiActivityList.mockResolvedValue([]);
    mockApi.memoryList.mockResolvedValue([]);
    mockApi.mcpConfigGet.mockResolvedValue({
      port: 37412,
      tokens: [],
      mcp_json: "{}",
    });
    mockApi.aiProviderGet.mockResolvedValue({
      preset: "claude",
      base_url: "",
      model: "",
    });
    mockApi.syncStatus.mockResolvedValue({
      running: false,
      port: 0,
      host_seq: 0,
      peer_count: 0,
      paired_devices: [],
    });
    mockApi.syncLanClientStatus.mockResolvedValue({
      paired: false,
      host_url: null,
      last_sync_at: null,
      device_name: "test",
    });
    mockApi.syncWebdavGet.mockResolvedValue({
      enabled: false,
      endpoint_url: "",
      username: "",
      has_password: false,
      last_sync_at: null,
      last_error: null,
    });
    mockApi.widgetListState.mockResolvedValue([]);
    mockApi.autostartGet.mockResolvedValue(false);
    mockApi.deviceReminderPolicyGet.mockResolvedValue({
      sound_enabled: true,
      banner_enabled: true,
      strong_alert_enabled: false,
      strong_alert_sound_enabled: true,
      strong_alert_sound_path: null,
    });
    mockApi.reminderSoundReadDataUrl.mockResolvedValue(null);
    mockApi.windowApplyBackdrop.mockResolvedValue(undefined);

    useFocusStore.getState().reset();
    useNavigationStore.getState().reset();
    useThemeStore.setState({
      theme: { ...DEFAULT_THEME_CONFIG },
      localAppearance: {
        ...DEFAULT_LOCAL_APPEARANCE,
        home_layout: "cockpit",
        home_bubble_order: [],
      },
      loaded: true,
    });
    usePreferencesStore.setState({
      preferences: { ...DEFAULT_APP_PREFERENCES },
      reminderSettings: { ...DEFAULT_DEVICE_REMINDER_SETTINGS },
      loaded: true,
    });
    useEconomyStore.setState({
      summary: makeSummary({ locked_t3_wish: makeWish() }),
      wishes: [makeWish()],
      ledger: [],
      lastLoot: null,
    });
    useAiHubStore.setState({
      status: makeAiStatus(),
      requests: [pendingRequest],
      proposals: [pendingProposal],
      activity: [],
      loading: false,
      error: null,
      mutatingId: null,
    });
    useAppStore.setState({
      activeView: { key: "today", scope: { kind: "today" }, displayMode: "list" },
      tasks: [timedTask, regularTask],
      lists: [workList],
      tags: [{ name: "深度工作", color: null, task_count: 2 }],
      eisenhowerItems: [{ task: timedTask, quadrant: "q1_important_urgent" }],
      todayDate: TODAY,
      todayCompletedCount: 1,
      selectedTaskId: null,
      historyDrawerOpen: false,
      settingsDrawerOpen: false,
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
    globalThis.ResizeObserver = originalResizeObserver;
  });

  it("1. renders Cockpit default with shared widgets and derives AdaptiveBubble icon/summary/expanded cleanly without oscillation", async () => {
    mockApi.habitsStatus.mockResolvedValue([]);
    useEconomyStore.setState({ summary: makeSummary(), wishes: [] });

    render(<TodayHomeView />);

    const shell = await screen.findByTestId("home-cockpit-shell");
    expect(shell).toBeTruthy();

    // StatusStrip shows date, active count, habits progress, focus duration, and AI online badge
    const strip = screen.getByTestId("home-status-strip");
    expect(strip.textContent).toContain(TODAY);
    expect(strip.textContent).toContain("AI ● 在线");
    expect(strip.textContent).toContain("2"); // pending req + prop

    // FocusHeroWidget picks the highest-priority timed task
    const hero = screen.getByTestId("home-focus-hero");
    expect(hero.textContent).toContain("产品评审会议");

    // DateTimelineWidget displays compact desk calendar + timed task + now marker
    const dateWidget = screen.getByTestId("home-date-timeline");
    expect(dateWidget.textContent).toContain("产品评审会议");
    expect(within(dateWidget).getByTestId("timeline-now-marker")).toBeTruthy();

    // Embedded TaskListView renders without duplicating header or desk calendar
    expect(screen.getByTestId("task-list-view")).toBeTruthy();
    expect(screen.getAllByTestId("desk-calendar-card")).toHaveLength(1);

    // Empty habits bubble -> icon state; actionable AI bubble -> expanded state
    await waitFor(() => {
      expect(
        screen.getByTestId("adaptive-bubble-habits").getAttribute("data-bubble-state"),
      ).toBe("icon");
    });
    expect(
      screen.getByTestId("adaptive-bubble-ai").getAttribute("data-bubble-state"),
    ).toBe("expanded");

    // Pin toggle on empty habits bubble expands cleanly
    fireEvent.click(screen.getByRole("button", { name: "固定展开 每日习惯" }));
    expect(
      screen.getByTestId("adaptive-bubble-habits").getAttribute("data-bubble-state"),
    ).toBe("expanded");

    // Unpin returns cleanly to icon
    fireEvent.click(screen.getByRole("button", { name: "取消固定 每日习惯" }));
    expect(
      screen.getByTestId("adaptive-bubble-habits").getAttribute("data-bubble-state"),
    ).toBe("icon");

    // Standalone AdaptiveBubble ResizeObserver width bucket -> narrow switches actionable bubble to summary
    cleanup();
    const { rerender } = render(
      <AdaptiveBubble
        id="probe"
        title="探测"
        icon={<span>*</span>}
        itemCount={3}
        actionableCount={2}
        summaryText="3 项"
      >
        <div>展开内容</div>
      </AdaptiveBubble>,
    );
    const probe = screen.getByTestId("adaptive-bubble-probe");
    expect(probe.getAttribute("data-bubble-state")).toBe("expanded");

    const ro = MockResizeObserver.instances[MockResizeObserver.instances.length - 1];
    expect(ro).toBeTruthy();
    act(() => {
      ro.emitWidth(probe, 180);
    });
    expect(probe.getAttribute("data-bubble-state")).toBe("summary");

    // Emitting same narrow bucket again causes zero flip back
    act(() => {
      ro.emitWidth(probe, 170);
    });
    expect(probe.getAttribute("data-bubble-state")).toBe("summary");

    // Widening switches cleanly back to expanded
    act(() => {
      ro.emitWidth(probe, 320);
    });
    expect(probe.getAttribute("data-bubble-state")).toBe("expanded");

    // Controlled pinned=true stays expanded even when narrow
    rerender(
      <AdaptiveBubble
        id="probe"
        title="探测"
        icon={<span>*</span>}
        itemCount={0}
        actionableCount={0}
        summaryText="空"
        pinned
      >
        <div>固定内容</div>
      </AdaptiveBubble>,
    );
    expect(probe.getAttribute("data-bubble-state")).toBe("expanded");
  });

  it("2. switches Cockpit ⇄ Bubbles persisting home_layout locally and reorders bubbles persisting home_bubble_order", async () => {
    render(<TodayHomeView />);

    const layoutSwitch = await screen.findByTestId("home-layout-switch");
    expect(layoutSwitch.getAttribute("role")).toBe("radiogroup");
    expect(screen.getByTestId("home-cockpit-shell")).toBeTruthy();

    fireEvent.click(within(layoutSwitch).getByRole("radio", { name: "泡泡板" }));
    await waitFor(() => {
      expect(mockApi.localAppearanceSave).toHaveBeenCalledWith(
        expect.objectContaining({ home_layout: "bubbles" }),
      );
    });
    expect(mockApi.themeSave).not.toHaveBeenCalled();

    const bubblesShell = await screen.findByTestId("home-bubbles-shell");
    const cards = bubblesShell.querySelectorAll("[data-bubble-id]");
    expect(cards.length).toBe(6);
    for (const card of cards) {
      expect(["S", "M", "L"]).toContain(card.getAttribute("data-bubble-size"));
    }

    // Reorder via drag handle keyboard ArrowRight on first bubble ("focus")
    const focusHandle = screen.getByTestId("bubble-drag-handle-focus");
    mockApi.localAppearanceSave.mockClear();
    fireEvent.keyDown(focusHandle, { key: "ArrowRight" });
    await waitFor(() => {
      expect(mockApi.localAppearanceSave).toHaveBeenCalledWith(
        expect.objectContaining({
          home_bubble_order: ["tasks", "focus", "date", "ai", "habits", "rewards"],
        }),
      );
    });

    // Reorder back via touch-friendly forward button on "tasks" (now index 0 -> moves to index 1)
    mockApi.localAppearanceSave.mockClear();
    fireEvent.click(screen.getByRole("button", { name: "后移 任务" }));
    await waitFor(() => {
      expect(mockApi.localAppearanceSave).toHaveBeenCalledWith(
        expect.objectContaining({
          home_bubble_order: ["focus", "tasks", "date", "ai", "habits", "rewards"],
        }),
      );
    });
  });

  it("3. hides Cockpit/Bubbles and expands full-width Tasks on non-Today scopes and inline Matrix mode", async () => {
    render(<TodayHomeView />);
    expect(await screen.findByTestId("home-cockpit-shell")).toBeTruthy();

    // Switch to 收集箱
    fireEvent.click(screen.getByRole("tab", { name: "收集箱" }));
    await waitFor(() => {
      expect(screen.getByTestId("home-fullwidth-tasks")).toBeTruthy();
    });
    expect(screen.queryByTestId("home-cockpit-shell")).toBeNull();
    expect(screen.queryByTestId("home-bubbles-shell")).toBeNull();
    expect(screen.queryByTestId("home-layout-switch")).toBeNull();

    // Switch to 7天
    fireEvent.click(screen.getByRole("tab", { name: "7天" }));
    await waitFor(() => {
      expect(screen.getByTestId("home-fullwidth-tasks")).toBeTruthy();
    });
    expect(screen.queryByTestId("home-cockpit-shell")).toBeNull();

    // Switch to 清单 -> 工作 (also verifies useBackHandler registration)
    fireEvent.click(screen.getByRole("button", { name: /清单/ }));
    const listDialog = await screen.findByRole("dialog", { name: "按清单筛选" });
    fireEvent.click(within(listDialog).getByRole("button", { name: "工作" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "list", listId: "list-work" },
        displayMode: "list",
      });
    });
    expect(screen.getByTestId("home-fullwidth-tasks")).toBeTruthy();

    // Switch to 标签 -> #深度工作
    fireEvent.click(screen.getByRole("button", { name: /标签/ }));
    const tagDialog = await screen.findByRole("dialog", { name: "按标签筛选" });
    fireEvent.click(within(tagDialog).getByRole("button", { name: /#深度工作/ }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "tag", tag: "深度工作" },
        displayMode: "list",
      });
    });
    expect(screen.getByTestId("home-fullwidth-tasks")).toBeTruthy();

    // Back to 今天 -> inline Matrix mode still renders full-width with no side bubbles
    fireEvent.click(screen.getByRole("tab", { name: "今天" }));
    await waitFor(() => {
      expect(screen.getByTestId("home-cockpit-shell")).toBeTruthy();
    });
    fireEvent.click(screen.getByRole("button", { name: "四象限" }));
    await waitFor(() => {
      expect(screen.getByTestId("eisenhower-view")).toBeTruthy();
      expect(screen.getByTestId("home-fullwidth-tasks")).toBeTruthy();
    });
    expect(screen.queryByTestId("home-cockpit-shell")).toBeNull();
  });

  it("4. jumps from Date timeline to Calendar day view with Back return, and AiBubble shortcut creates dated AI request", async () => {
    render(<App />);

    // Jump to Calendar day view via DateTimelineWidget button
    const viewAllBtn = await screen.findByRole("button", { name: "查看全天日程" });
    const expectedToday = useAppStore.getState().todayDate;
    fireEvent.click(viewAllBtn);

    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "calendar",
        initialDate: expectedToday,
        initialMode: "day",
      });
    });

    // window.__faroBack() returns cleanly to Today
    act(() => {
      expect(window.__faroBack?.()).toBe(true);
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeView.key).toBe("today");
      expect(screen.getByTestId("home-cockpit-shell")).toBeTruthy();
    });

    // AiBubble quick shortcut creates request with { date: expectedToday } and navigates to AI Hub
    const planBtn = await screen.findByRole("button", { name: "让 AI 规划今天" });
    fireEvent.click(planBtn);
    await waitFor(() => {
      expect(mockApi.aiRequestCreate).toHaveBeenCalledWith(
        "帮我规划今天的日程安排",
        "request",
        { date: expectedToday },
      );
      expect(useAppStore.getState().activeView.key).toBe("ai");
    });
  });

  it("5. handles fast pointer drag, guarded pointer capture, pointercancel/lostPointerCapture, and Cockpit task floor", async () => {
    const origElementsFromPoint = document.elementsFromPoint;
    const origPointerEvent = (globalThis as { PointerEvent?: unknown }).PointerEvent;
    const makePointerEvent = (
      type: string,
      opts: { pointerId: number; button?: number; clientX?: number; clientY?: number },
    ) => {
      const evt = new MouseEvent(type, {
        bubbles: true,
        cancelable: true,
        button: opts.button ?? 0,
        clientX: opts.clientX ?? 0,
        clientY: opts.clientY ?? 0,
      });
      Object.defineProperty(evt, "pointerId", { value: opts.pointerId });
      return evt;
    };
    try {
      // First verify CockpitShell preserves task list height floor on <1100px stacked layout
      render(<TodayHomeView />);
      const cockpit = await screen.findByTestId("home-cockpit-shell");
      const taskWrapper = screen.getByTestId("task-list-view").parentElement;
      expect(taskWrapper?.className).toContain("min-h-[240px]");
      const grid = cockpit.children[1];
      expect(grid?.className).toContain("min-[1100px]:min-h-0");
      expect(grid?.className.split(/\s+/)).not.toContain("min-h-0");

      // Switch to Bubbles layout
      fireEvent.click(
        within(screen.getByTestId("home-layout-switch")).getByRole("radio", {
          name: "泡泡板",
        }),
      );
      await screen.findByTestId("home-bubbles-shell");

      const focusCard = screen.getByTestId("bubble-card-focus");
      const dateCard = screen.getByTestId("bubble-card-date");
      const focusHandle = screen.getByTestId("bubble-drag-handle-focus");

      // Simulate missing/throwing releasePointerCapture (e.g. WebView2/Android already released)
      Object.defineProperty(focusHandle, "setPointerCapture", {
        configurable: true,
        value: vi.fn(() => {
          throw new DOMException("No active pointer", "NotFoundError");
        }),
      });
      Object.defineProperty(focusHandle, "hasPointerCapture", {
        configurable: true,
        value: vi.fn(() => true),
      });
      Object.defineProperty(focusHandle, "releasePointerCapture", {
        configurable: true,
        value: vi.fn(() => {
          throw new DOMException("Already released", "NotFoundError");
        }),
      });
      document.elementsFromPoint = vi.fn(() => [dateCard]);

      // Fast synchronous pointerDown -> pointerMove -> pointerUp before intermediate React commit
      mockApi.localAppearanceSave.mockClear();
      act(() => {
        focusHandle.dispatchEvent(
          makePointerEvent("pointerdown", {
            button: 0,
            pointerId: 7,
            clientX: 10,
            clientY: 10,
          }),
        );
        focusHandle.dispatchEvent(
          makePointerEvent("pointermove", {
            pointerId: 7,
            clientX: 140,
            clientY: 20,
          }),
        );
        focusHandle.dispatchEvent(
          makePointerEvent("pointerup", {
            pointerId: 7,
            clientX: 140,
            clientY: 20,
          }),
        );
      });

      await waitFor(() => {
        expect(mockApi.localAppearanceSave).toHaveBeenCalledWith(
          expect.objectContaining({
            home_bubble_order: ["tasks", "date", "focus", "ai", "habits", "rewards"],
          }),
        );
      });
      expect(focusCard.style.transform).toBe("");

      // pointercancel ignores mismatched pointerId and clears on matching pointerId
      fireEvent(
        focusHandle,
        makePointerEvent("pointerdown", { button: 0, pointerId: 11, clientX: 0, clientY: 0 }),
      );
      fireEvent(
        focusHandle,
        makePointerEvent("pointermove", { pointerId: 11, clientX: 40, clientY: 10 }),
      );
      expect(focusCard.style.transform).toContain("translate3d(40px, 10px, 0)");

      fireEvent(focusHandle, makePointerEvent("pointercancel", { pointerId: 99 }));
      expect(focusCard.style.transform).toContain("translate3d(40px, 10px, 0)");

      fireEvent(focusHandle, makePointerEvent("pointercancel", { pointerId: 11 }));
      expect(focusCard.style.transform).toBe("");

      // lostpointercapture clears active drag cleanly (matching pointerId)
      fireEvent(
        focusHandle,
        makePointerEvent("pointerdown", { button: 0, pointerId: 12, clientX: 5, clientY: 5 }),
      );
      fireEvent(
        focusHandle,
        makePointerEvent("pointermove", { pointerId: 12, clientX: 35, clientY: 25 }),
      );
      expect(focusCard.style.transform).toContain("translate3d(30px, 20px, 0)");

      fireEvent(focusHandle, makePointerEvent("lostpointercapture", { pointerId: 99 }));
      expect(focusCard.style.transform).toContain("translate3d(30px, 20px, 0)");

      fireEvent(focusHandle, makePointerEvent("lostpointercapture", { pointerId: 12 }));
      expect(focusCard.style.transform).toBe("");
    } finally {
      document.elementsFromPoint = origElementsFromPoint;
      if (origPointerEvent === undefined) {
        delete (globalThis as { PointerEvent?: unknown }).PointerEvent;
      } else {
        (globalThis as { PointerEvent?: unknown }).PointerEvent = origPointerEvent;
      }
    }
  });

  it("6. refreshes wishes when dataVersion bumps even with non-empty wishes, avoids duplicating lockedT3, and hides layout switch in matrix mode", async () => {
    const lockedT3 = makeWish({ id: "w-t3", title: "周末短途旅行", status: "locked_t3" });
    const sideWish = makeWish({
      id: "w-t1",
      tier: "t1",
      title: "冰美式",
      cost: 25,
      status: "active",
    });
    useEconomyStore.setState({
      summary: makeSummary({ locked_t3_wish: lockedT3 }),
      wishes: [lockedT3, sideWish],
    });
    mockApi.wishList.mockResolvedValue([lockedT3, sideWish]);

    render(<TodayHomeView />);
    await screen.findByTestId("home-cockpit-shell");

    // lockedT3 appears only once in RewardsBubble (not duplicated in active list below)
    const rewardsBubble = screen.getByTestId("adaptive-bubble-rewards");
    expect(within(rewardsBubble).getAllByText("周末短途旅行")).toHaveLength(1);
    expect(within(rewardsBubble).getByText("冰美式")).toBeTruthy();

    // Bumping dataVersion refreshes wishes even though wishes is already non-empty
    mockApi.wishList.mockClear();
    const updatedWish = makeWish({
      id: "w-t2",
      tier: "t2",
      title: "新机械键盘",
      cost: 120,
      status: "active",
    });
    mockApi.wishList.mockResolvedValue([lockedT3, updatedWish]);

    act(() => {
      useAppStore.getState().bumpDataVersion();
    });

    await waitFor(() => {
      expect(mockApi.wishList).toHaveBeenCalledWith(false);
      expect(within(rewardsBubble).getByText("新机械键盘")).toBeTruthy();
    });

    // Switching to Matrix mode hides home-layout-switch
    expect(screen.getByTestId("home-layout-switch")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "四象限" }));
    await waitFor(() => {
      expect(screen.getByTestId("eisenhower-view")).toBeTruthy();
      expect(screen.queryByTestId("home-layout-switch")).toBeNull();
    });
  });

  it("7. renders visible time/priority sort toggle in TodayHomeView header, reorders embedded tasks, and renders failed badge on plain L1 task", async () => {
    const store = new Map<string, string>();
    const prevStorage = Object.getOwnPropertyDescriptor(window, "localStorage");
    Object.defineProperty(window, "localStorage", {
      configurable: true,
      value: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => {
          store.set(k, String(v));
        },
        removeItem: (k: string) => {
          store.delete(k);
        },
        clear: () => {
          store.clear();
        },
      },
    });
    try {
      const today = useAppStore.getState().todayDate;
      const earlyLow = makeTask({
        id: "t-early-low",
        title: "早间低优任务",
        priority: "low",
        start_date: today,
        start_at: Date.parse(`${today}T08:00:00Z`),
        reward_points: 15,
      });
      const lateHigh = makeTask({
        id: "t-late-high",
        title: "晚间高优任务",
        priority: "high",
        start_date: today,
        start_at: Date.parse(`${today}T18:00:00Z`),
        reward_points: 60,
      });
      const plainFailed = makeTask({
        id: "t-plain-failed",
        title: "无元信息失败任务",
        priority: "none",
        start_date: null,
        end_date: null,
        start_at: null,
        end_at: null,
        list_id: null,
        tags: [],
        reminders: [],
        resistance_level: "l1",
        failed_at: 1700000000000,
        completion_outcome: "failed",
      });

      mockApi.tasksList.mockResolvedValue([lateHigh, earlyLow, plainFailed]);
      useAppStore.setState({ tasks: [lateHigh, earlyLow, plainFailed] });

      render(<TodayHomeView />);
      await screen.findByTestId("home-cockpit-shell");

      // Sort switcher must be visible in TodayHomeView header (not hidden inside embedded TaskListView)
      const sortGroup = screen.getByTestId("home-sort-switch");
      const timeBtn = within(sortGroup).getByRole("button", { name: "时间" });
      const prioBtn = within(sortGroup).getByRole("button", { name: "优先级" });
      expect(timeBtn.getAttribute("aria-pressed")).toBe("true");

      // Score pills and plain-L1 failed badge are visible
      expect(screen.getByText("60 分")).toBeTruthy();
      expect(screen.getByText("15 分")).toBeTruthy();
      expect(screen.getByTestId("task-outcome-failed")).toBeTruthy();

      // Time sort puts earlyLow before lateHigh
      const listView = screen.getByTestId("task-list-view");
      const getOrder = () =>
        within(listView)
          .getAllByRole("button")
          .map((btn) => btn.textContent?.trim())
          .filter((t) => t === "早间低优任务" || t === "晚间高优任务");
      expect(getOrder()).toEqual(["早间低优任务", "晚间高优任务"]);

      // Switching to priority sort puts lateHigh before earlyLow and persists preference
      fireEvent.click(prioBtn);
      await waitFor(() => {
        expect(prioBtn.getAttribute("aria-pressed")).toBe("true");
        expect(window.localStorage.getItem("faro.taskSortMode")).toBe("priority");
        expect(getOrder()).toEqual(["晚间高优任务", "早间低优任务"]);
      });
    } finally {
      if (prevStorage) {
        Object.defineProperty(window, "localStorage", prevStorage);
      } else {
        delete (window as { localStorage?: unknown }).localStorage;
      }
    }
  });
});
