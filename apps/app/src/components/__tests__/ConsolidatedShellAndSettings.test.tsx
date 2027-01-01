import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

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
  taskUncomplete: vi.fn(),
  taskDelete: vi.fn(),
  taskRestore: vi.fn(),
  occurrenceComplete: vi.fn(),
  calendarRange: vi.fn(),
  eisenhowerList: vi.fn(),
  habitsStatus: vi.fn(),
  focusStats: vi.fn(),
  focusRuntimeGet: vi.fn(),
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
  autostartGet: vi.fn(),
  autostartSet: vi.fn(),
  deviceReminderPolicyGet: vi.fn(),
  deviceReminderPolicySet: vi.fn(),
  reminderTest: vi.fn(),
  reminderSoundReadDataUrl: vi.fn(),
  reminderSoundImport: vi.fn(),
  reminderSoundClear: vi.fn(),
  settingsCatalogGet: vi.fn(),
  appPreferencesGet: vi.fn(),
  appPreferencesSave: vi.fn(),
  appPreferencesReset: vi.fn(),
  deviceReminderSettingsGet: vi.fn(),
  deviceReminderSettingsSave: vi.fn(),
  deviceReminderSettingsReset: vi.fn(),
  economySummary: vi.fn(),
  economyLedgerList: vi.fn(),
  wishList: vi.fn(),
  memoryFocusBrief: vi.fn(),
  memoryList: vi.fn(),
  mcpConfigGet: vi.fn(),
  aiProviderGet: vi.fn(),
  aiHubStatusGet: vi.fn(),
  aiRequestList: vi.fn(),
  aiProposalList: vi.fn(),
  aiActivityList: vi.fn(),
  brainDumpList: vi.fn(),
  syncStatus: vi.fn(),
  syncLanClientStatus: vi.fn(),
  syncWebdavGet: vi.fn(),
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

import type { BatchUndoEntry, List, Task } from "../../lib/api";
import { DEFAULT_SETTINGS_CATALOG, DEFAULT_APP_PREFERENCES, DEFAULT_DEVICE_REMINDER_SETTINGS } from "../../lib/api";
import { App } from "../../App";
import { useAppStore } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import { useNavigationStore } from "../../stores/navigationStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { FocusHubView } from "../FocusHubView";
import { HistoryDrawer } from "../HistoryDrawer";
import { SettingsAppearanceModal } from "../SettingsAppearanceModal";
import { TaskListView } from "../TaskListView";

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: "task-c-1",
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title: "示例任务",
    notes_md: "",
    priority: "none",
    status: "todo",
    quadrant_override: null,
    is_all_day: true,
    start_date: "2026-12-30",
    end_date: "2026-12-30",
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

const SAMPLE_LISTS: List[] = [
  {
    id: "list-work",
    folder_id: null,
    name: "工作",
    color: "#3b82f6",
    icon: null,
    sort_order: 0,
    created_at: 1,
    updated_at: 1,
    deleted_at: null,
  },
];

describe("Task 5: 4-Destination Shell, Focus Hub, History Drawer & Slim 3-Page Settings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    window.localStorage?.clear?.();

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: SAMPLE_LISTS });
    mockApi.tagsList.mockResolvedValue([{ name: "深度工作", color: null, task_count: 3 }]);
    mockApi.tasksList.mockResolvedValue([makeTask()]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.taskUncomplete.mockImplementation(async (id: string) =>
      makeTask({ id, status: "todo", completed_at: null }),
    );
    mockApi.taskRestore.mockResolvedValue(undefined);
    mockApi.eisenhowerList.mockResolvedValue([
      { task: makeTask({ id: "m-1", title: "紧急矩阵项" }), quadrant: "q1_important_urgent" },
    ]);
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
    mockApi.undoBatch.mockResolvedValue({
      batch_id: "b-1",
      source: "mcp:faro-agent",
      summary: "批量更新",
      restored_task_count: 1,
      restored_occurrence_count: 0,
      undone_at: 1735501000000,
    });
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG, color_mode: "light" });
    mockApi.themeSave.mockImplementation(async (cfg) => cfg);
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);
    mockApi.settingsCatalogGet.mockResolvedValue(DEFAULT_SETTINGS_CATALOG);
    mockApi.appPreferencesGet.mockResolvedValue({ ...DEFAULT_APP_PREFERENCES });
    mockApi.appPreferencesSave.mockImplementation(async (p) => p);
    mockApi.appPreferencesReset.mockResolvedValue({ ...DEFAULT_APP_PREFERENCES });
    mockApi.deviceReminderSettingsGet.mockResolvedValue({ ...DEFAULT_DEVICE_REMINDER_SETTINGS });
    mockApi.deviceReminderSettingsSave.mockImplementation(async (s) => s);
    mockApi.deviceReminderSettingsReset.mockResolvedValue({ ...DEFAULT_DEVICE_REMINDER_SETTINGS });
    mockApi.widgetListState.mockResolvedValue([]);
    mockApi.autostartGet.mockResolvedValue(false);
    mockApi.autostartSet.mockImplementation(async (v: boolean) => v);
    mockApi.deviceReminderPolicyGet.mockResolvedValue("all");
    mockApi.deviceReminderPolicySet.mockImplementation(async (v) => v);
    mockApi.reminderTest.mockResolvedValue(undefined);
    mockApi.reminderSoundReadDataUrl.mockResolvedValue(null);
    mockApi.economySummary.mockResolvedValue({
      spend_balance: 10,
      dream_balance: 20,
      pending_hold_balance: 0,
      wip_open_count: 1,
      wip_overloaded: false,
      today_combo_count: 0,
      today_l1_quick_count: 0,
      locked_t3_wish: null,
      t3_progress_pct: 5,
    });
    mockApi.wishList.mockResolvedValue([]);
    mockApi.memoryFocusBrief.mockResolvedValue(null);
    mockApi.memoryList.mockResolvedValue([]);
    mockApi.mcpConfigGet.mockResolvedValue(null);
    mockApi.aiProviderGet.mockResolvedValue(null);
    mockApi.aiHubStatusGet.mockResolvedValue({
      write_policy: "auto",
      last_seen: null,
      pending_requests: 0,
      pending_proposals: 0,
      tool_count: 40,
    });
    mockApi.aiRequestList.mockResolvedValue([]);
    mockApi.aiProposalList.mockResolvedValue([]);
    mockApi.aiActivityList.mockResolvedValue([]);
    mockApi.brainDumpList.mockResolvedValue([]);
    mockApi.syncStatus.mockResolvedValue({
      device_id: "dev-1",
      vault_fingerprint: "FP-1",
      latest_seq: 0,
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
    mockApi.syncWebdavGet.mockResolvedValue({
      enabled: false,
      base_url: "",
      username: "",
      has_password: false,
      remote_root: "/Faro/sync",
      auto_sync_interval_sec: 300,
      last_sync_at: null,
      last_error: null,
    });

    useNavigationStore.getState().reset();
    useFocusStore.getState().reset();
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
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE },
      loaded: true,
      loading: false,
      error: null,
    });
    usePreferencesStore.setState({
      preferences: { ...DEFAULT_APP_PREFERENCES },
      reminderSettings: { ...DEFAULT_DEVICE_REMINDER_SETTINGS },
      loaded: true,
      saving: false,
      error: null,
    });
    useAppStore.setState({
      activeView: { key: "today" },
      tasks: [makeTask()],
      folders: [],
      lists: SAMPLE_LISTS,
      tags: [{ name: "深度工作", color: null, task_count: 3 }],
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
      todayDate: "2026-12-30",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("Sidebar and App expose strictly 4 destinations (今天/日历/专注/AI) plus 历史 and 设置 utilities, with zero visible_modules UI", async () => {
    render(<App />);

    // Even with all visible_modules set to false, all 4 destinations remain visible!
    const sidebarNav = within(screen.getByTestId("app-sidebar")).getByRole("navigation", {
      name: "主导航",
    });
    const desktopDestinations = within(sidebarNav).getAllByRole("button");
    expect(desktopDestinations.map((b) => b.getAttribute("aria-label"))).toEqual([
      "今天",
      "日历",
      "专注",
      "AI",
    ]);

    const sidebar = within(screen.getByTestId("app-sidebar"));
    expect(sidebar.getByRole("button", { name: "历史" })).toBeTruthy();
    expect(sidebar.getByRole("button", { name: "设置" })).toBeTruthy();

    const mobileBottomNav = screen.getByTestId("mobile-bottom-nav");
    const mobileDestinations = within(mobileBottomNav).getAllByRole("button");
    expect(mobileDestinations.map((b) => b.getAttribute("aria-label"))).toEqual([
      "今天",
      "日历",
      "专注",
      "AI",
    ]);

    // Navigate to AI Hub — SettingsAiMemoryTab is collapsed by default
    fireEvent.click(within(sidebarNav).getByRole("button", { name: "AI" }));
    const advancedBtn = await screen.findByRole(
      "button",
      { name: /^高级/ },
      { timeout: 3000 },
    );
    expect(advancedBtn.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByTestId("settings-ai-memory-tab")).toBeNull();

    // Verify no visible_modules UI inside Settings
    fireEvent.click(sidebar.getByRole("button", { name: "设置" }));
    await screen.findByTestId("settings-appearance-modal");
    expect(screen.queryByText("极简模块显隐")).toBeNull();
    expect(screen.queryByRole("switch", { name: /显示四象限/ })).toBeNull();
    expect(screen.queryByRole("switch", { name: /显示习惯打卡/ })).toBeNull();
    expect(screen.queryByRole("switch", { name: /显示番茄专注/ })).toBeNull();
  });

  it("Today scope filter switches 今天/收集箱/7天/清单/标签 and toggles 列表 ⇄ 四象限 inline", async () => {
    render(<TaskListView />);

    // Permanent task-classification-bar is deleted!
    expect(screen.queryByTestId("task-classification-bar")).toBeNull();

    // Scope switcher tabs: 今天 / 收集箱 / 7天
    fireEvent.click(screen.getByRole("tab", { name: "收集箱" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "inbox" },
        displayMode: "list",
      });
    });

    fireEvent.click(screen.getByRole("tab", { name: "7天" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "next7" },
        displayMode: "list",
      });
    });

    // 清单 popover registers with useBackHandler
    fireEvent.click(screen.getByRole("button", { name: /清单/ }));
    const listDialog = await screen.findByRole("dialog", { name: "按清单筛选" });
    expect(within(listDialog).getByRole("button", { name: "工作" })).toBeTruthy();
    act(() => {
      expect(useNavigationStore.getState().popTopOverlay()).toBe(true);
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "按清单筛选" })).toBeNull();
    });

    // Re-open and pick 工作
    fireEvent.click(screen.getByRole("button", { name: /清单/ }));
    fireEvent.click(await screen.findByRole("button", { name: "工作" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({
        key: "today",
        scope: { kind: "list", listId: "list-work" },
        displayMode: "list",
      });
    });

    // 标签 popover registers with useBackHandler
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

    // Inline 列表 ⇄ 四象限 toggle
    fireEvent.click(screen.getByRole("button", { name: "四象限" }));
    expect(await screen.findByTestId("eisenhower-view")).toBeTruthy();
    expect(screen.getByText("紧急矩阵项")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "列表" }));
    await waitFor(() => {
      expect(screen.queryByTestId("eisenhower-view")).toBeNull();
    });
  });

  it("FocusHubView switches 专注计时 / 每日习惯 / 奖励 tabs and HistoryDrawer switches 已完成 / 回收站 / 撤销记录 / AI 活动 with back unwind", async () => {
    const doneTask = makeTask({
      id: "done-1",
      title: "已完成的周报",
      status: "done",
      completed_at: 1735500500000,
    });
    const trashTask = makeTask({
      id: "trash-1",
      title: "已删除的草稿",
      status: "deleted",
      deleted_at: 1735500600000,
    });
    const undoEntries: BatchUndoEntry[] = [
      {
        batch_id: "u-1",
        source: "gui",
        summary: "本地操作 1",
        undone_at: null,
        created_at: 1735500400000,
        updated_at: 1735500400000,
      },
      {
        batch_id: "u-2",
        source: "gui",
        summary: "本地操作 2",
        undone_at: null,
        created_at: 1735500300000,
        updated_at: 1735500300000,
      },
      {
        batch_id: "u-3",
        source: "mcp:faro-agent",
        summary: "AI 批量排期",
        undone_at: null,
        created_at: 1735500200000,
        updated_at: 1735500200000,
      },
      {
        batch_id: "u-4",
        source: "cli",
        summary: "CLI 清理",
        undone_at: null,
        created_at: 1735500100000,
        updated_at: 1735500100000,
      },
    ];

    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter?.view === "completed") return [doneTask];
      if (filter?.view === "trash") return [trashTask];
      return [];
    });
    mockApi.undoHistory.mockResolvedValue(undoEntries);
    mockApi.aiActivityList.mockResolvedValue(
      undoEntries.filter((e) => /(mcp|ai|agent|cli)/i.test(e.source)),
    );

    useAppStore.setState({
      activeView: { key: "focus", tab: "timer" },
      undoHistory: undoEntries,
    });

    render(
      <>
        <FocusHubView />
        <HistoryDrawer />
      </>,
    );

    // FocusHubView tabs: 专注计时 / 每日习惯 / 奖励
    expect(await screen.findByTestId("pomodoro-view")).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "每日习惯" }));
    expect(await screen.findByTestId("habits-view")).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "奖励" }));
    expect(await screen.findByTestId("wish-pool-view")).toBeTruthy();

    // HistoryDrawer opens and registers with useBackHandler
    act(() => {
      useAppStore.getState().openHistoryDrawer("completed");
    });
    await screen.findByTestId("history-drawer");
    expect(await screen.findByText("已完成的周报")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "重新打开 已完成的周报" }));
    await waitFor(() => {
      expect(mockApi.taskUncomplete).toHaveBeenCalledWith("done-1");
    });

    // Trash tab -> restore
    fireEvent.click(screen.getByRole("tab", { name: "回收站" }));
    expect(await screen.findByText("已删除的草稿")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "恢复 已删除的草稿" }));
    await waitFor(() => {
      expect(mockApi.taskRestore).toHaveBeenCalledWith("trash-1");
    });

    // Undo tab -> top 3 visible, 4th inside collapsed 更早记录
    fireEvent.click(screen.getByRole("tab", { name: "撤销记录" }));
    expect(await screen.findByText("本地操作 1")).toBeTruthy();
    expect(screen.getByText("本地操作 2")).toBeTruthy();
    expect(screen.getByText("AI 批量排期")).toBeTruthy();
    expect(screen.queryByText("CLI 清理")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /更早记录/ }));
    expect(await screen.findByText("CLI 清理")).toBeTruthy();

    // AI Activity tab -> loaded via api.aiActivityList()
    fireEvent.click(screen.getByRole("tab", { name: "AI 活动" }));
    expect(await screen.findByText("AI 批量排期")).toBeTruthy();
    expect(screen.getByText("CLI 清理")).toBeTruthy();
    expect(screen.queryByText("本地操作 1")).toBeNull();
    expect(mockApi.aiActivityList).toHaveBeenCalled();
    fireEvent.click(within(screen.getByTestId("history-entry-u-3")).getByRole("button", { name: "撤销" }));
    await waitFor(() => {
      expect(mockApi.undoBatch).toHaveBeenCalledWith("u-3");
    });

    // Back unwind closes HistoryDrawer cleanly
    act(() => {
      expect(useNavigationStore.getState().popTopOverlay()).toBe(true);
    });
    expect(useAppStore.getState().historyDrawerOpen).toBe(false);

    // When aiActivityList rejects, HistoryDrawer shows error and does NOT display heuristic fallback
    mockApi.aiActivityList.mockRejectedValueOnce(new Error("AI 活动查询失败"));
    act(() => {
      useAppStore.getState().openHistoryDrawer("ai_activity");
    });
    await screen.findByText("AI 活动查询失败");
    expect(screen.queryByText("AI 批量排期")).toBeNull();
    expect(screen.queryByText("CLI 清理")).toBeNull();
  });

  it("SettingsAppearanceModal renders 3 pages (外观/提醒/数据与同步) with <= 5 Common controls per page and collapsed Advanced rendered generically from settingsCatalogGet", async () => {
    const onAskAiSetting = vi.fn();
    useAppStore.setState({ settingsDrawerOpen: true });

    render(<SettingsAppearanceModal onAskAiSetting={onAskAiSetting} />);

    // Strictly 3 tabs: 外观 / 提醒 / 数据与同步
    const tabs = screen.getAllByRole("tab");
    expect(tabs.map((t) => t.textContent?.trim())).toEqual(["外观", "提醒", "数据与同步"]);

    // Appearance Common controls <= 5
    const appearanceCommon = screen.getByTestId("settings-appearance-common");
    expect(
      within(appearanceCommon).getAllByTestId("settings-common-control").length,
    ).toBeLessThanOrEqual(5);

    // Advanced appearance collapsed by default
    const advAppearanceToggle = screen.getByRole("button", { name: /高级外观设置/ });
    expect(advAppearanceToggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByLabelText("今天主页布局")).toBeNull();

    // Expand -> generic CatalogSettingsRenderer renders home_layout & font_scale, plus 让 AI 调整外观…
    fireEvent.click(advAppearanceToggle);
    expect(await screen.findByLabelText("今天主页布局")).toBeTruthy();
    expect(screen.getByLabelText("内容字号缩放")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "让 AI 调整外观…" }));
    expect(onAskAiSetting).toHaveBeenCalledWith("appearance");

    // Switch to 提醒 page
    fireEvent.click(screen.getByRole("tab", { name: "提醒" }));
    const remindersCommon = await screen.findByTestId("settings-reminders-common");
    expect(
      within(remindersCommon).getAllByTestId("settings-common-control").length,
    ).toBeLessThanOrEqual(5);

    // 4-way channel choice
    const channelGroup = within(remindersCommon).getByRole("radiogroup", { name: "提醒方式" });
    expect(within(channelGroup).getByRole("radio", { name: "右下角卡片" })).toBeTruthy();
    expect(within(channelGroup).getByRole("radio", { name: "系统通知" })).toBeTruthy();
    expect(within(channelGroup).getByRole("radio", { name: "两者" })).toBeTruthy();
    expect(within(channelGroup).getByRole("radio", { name: "静音" })).toBeTruthy();

    fireEvent.click(within(channelGroup).getByRole("radio", { name: "静音" }));
    await waitFor(() => {
      expect(mockApi.deviceReminderSettingsSave).toHaveBeenCalledWith(
        expect.objectContaining({ policy: "silent" }),
      );
    });

    // Explicit penalty_enabled toggle switch on Reminders page
    const penaltyToggle = screen.getByTestId("toggle-penalty-enabled");
    expect(penaltyToggle.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(penaltyToggle);
    await waitFor(() => {
      expect(mockApi.appPreferencesSave).toHaveBeenCalledWith(
        expect.objectContaining({ penalty_enabled: false }),
      );
    });

    // Advanced reminders collapsed by default; expanding shows catalog entries (Windows only on desktop)
    const advRemindersToggle = screen.getByRole("button", { name: /高级提醒与默认偏好/ });
    expect(advRemindersToggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(advRemindersToggle);
    expect(await screen.findByLabelText("默认专注时长")).toBeTruthy();
    expect(screen.queryByLabelText("系统日历同步跨度")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "让 AI 调整提醒…" }));
    expect(onAskAiSetting).toHaveBeenCalledWith("reminders");

    // Data & Sync page
    fireEvent.click(screen.getByRole("tab", { name: "数据与同步" }));
    expect(await screen.findByTestId("settings-data-sync-section")).toBeTruthy();
    expect(screen.getByTestId("settings-data-backup-section")).toBeTruthy();
    expect(screen.getByRole("button", { name: /theme\.json/ })).toBeTruthy();
  });
});
