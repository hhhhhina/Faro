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
  taskUncomplete: vi.fn(),
  taskDelete: vi.fn(),
  taskRestore: vi.fn(),
  eisenhowerList: vi.fn(),
  calendarRange: vi.fn(),
  habitsStatus: vi.fn(),
  focusStats: vi.fn(),
  focusRuntimeGet: vi.fn(),
  undoHistory: vi.fn(),
  undoBatch: vi.fn(),
  themeGet: vi.fn(),
  themeSave: vi.fn(),
  localAppearanceGet: vi.fn(),
  localAppearanceSave: vi.fn(),
  widgetListState: vi.fn(),
  autostartGet: vi.fn(),
  autostartSet: vi.fn(),
  deviceReminderPolicyGet: vi.fn(),
  deviceReminderPolicySet: vi.fn(),
  reminderTest: vi.fn(),
  reminderSoundReadDataUrl: vi.fn(),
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
  mcpConfigSave: vi.fn(),
  aiProviderGet: vi.fn(),
  aiHubStatusGet: vi.fn(),
  aiWritePolicySet: vi.fn(),
  aiRequestCreate: vi.fn(),
  aiRequestList: vi.fn(),
  aiRequestCancel: vi.fn(),
  aiProposalList: vi.fn(),
  aiProposalAccept: vi.fn(),
  aiProposalAcceptAll: vi.fn(),
  aiProposalReject: vi.fn(),
  aiActivityList: vi.fn(),
  syncStatus: vi.fn(),
  syncLanClientStatus: vi.fn(),
  syncWebdavGet: vi.fn(),
}));

const androidState = vi.hoisted(() => ({ isAndroid: false }));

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

vi.mock("../../lib/androidBridge", async () => {
  const actual = await vi.importActual<typeof import("../../lib/androidBridge")>(
    "../../lib/androidBridge",
  );
  return {
    ...actual,
    isAndroidNative: () => androidState.isAndroid,
  };
});

import type {
  AiHubStatus,
  AiProposal,
  AiRequest,
  BatchUndoEntry,
  Task,
} from "../../lib/api";
import {
  DEFAULT_APP_PREFERENCES,
  DEFAULT_DEVICE_REMINDER_SETTINGS,
  DEFAULT_SETTINGS_CATALOG,
} from "../../lib/api";
import { App } from "../../App";
import { AiHubView } from "../AiHubView";
import { SettingsAppearanceModal } from "../SettingsAppearanceModal";
import { TaskListView } from "../TaskListView";
import { AiBubble } from "../home/HomeWidgets";
import { useAiHubStore } from "../../stores/aiHubStore";
import { useAppStore } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import { useNavigationStore } from "../../stores/navigationStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: "task-ai-1",
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title: "整理季度规划",
    notes_md: "",
    priority: "none",
    status: "todo",
    quadrant_override: null,
    is_all_day: true,
    start_date: "2026-12-31",
    end_date: "2026-12-31",
    start_at: null,
    end_at: null,
    timezone: "Asia/Shanghai",
    recurrence_rule_json: null,
    resistance_level: "l2",
    micro_step_0: null,
    prep_draft_md: null,
    waiting_reason: null,
    tags: [],
    reminders: [],
    reminder_message: null,
    sort_order: 0,
    completed_at: null,
    created_at: 1735600000000,
    updated_at: 1735600000000,
    deleted_at: null,
    ...overrides,
  };
}

function makeStatus(overrides: Partial<AiHubStatus> = {}): AiHubStatus {
  return {
    write_policy: "auto",
    last_seen: {
      agent_name: "Antigravity Agent",
      seen_at: 1735601000000,
      calls_today: 12,
      day_key: "2026-12-31",
    },
    pending_requests: 1,
    pending_proposals: 2,
    tool_count: 40,
    ...overrides,
  };
}

describe("Task 7: AI Hub frontend, Android read-only activity & Ask AI flows", () => {
  const writeTextMock = vi.fn(async (_text: string) => {});

  beforeEach(() => {
    vi.clearAllMocks();
    androidState.isAndroid = false;
    window.localStorage?.clear();

    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: writeTextMock },
      configurable: true,
    });

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskCreate.mockImplementation(async (input) =>
      makeTask({ id: "task-created-1", title: input.title }),
    );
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
    mockApi.undoBatch.mockResolvedValue({
      batch_id: "batch-ai-1",
      source: "mcp:faro-agent",
      summary: "批量整理任务",
      restored_task_count: 2,
      restored_occurrence_count: 0,
      undone_at: 1735605000000,
    });
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG, color_mode: "light" });
    mockApi.themeSave.mockImplementation(async (cfg) => cfg);
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);
    mockApi.settingsCatalogGet.mockResolvedValue(DEFAULT_SETTINGS_CATALOG);
    mockApi.appPreferencesGet.mockResolvedValue({ ...DEFAULT_APP_PREFERENCES });
    mockApi.appPreferencesSave.mockImplementation(async (p) => p);
    mockApi.appPreferencesReset.mockResolvedValue({ ...DEFAULT_APP_PREFERENCES });
    mockApi.deviceReminderSettingsGet.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
    });
    mockApi.deviceReminderSettingsSave.mockImplementation(async (s) => s);
    mockApi.deviceReminderSettingsReset.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
    });
    mockApi.widgetListState.mockResolvedValue([]);
    mockApi.autostartGet.mockResolvedValue(false);
    mockApi.deviceReminderPolicyGet.mockResolvedValue("all");
    mockApi.reminderSoundReadDataUrl.mockResolvedValue(null);
    mockApi.economySummary.mockResolvedValue({
      spend_balance: 10,
      dream_balance: 20,
      pending_hold_balance: 0,
      wip_open_count: 0,
      wip_overloaded: false,
      today_combo_count: 0,
      today_l1_quick_count: 0,
      locked_t3_wish: null,
      t3_progress_pct: 0,
    });
    mockApi.wishList.mockResolvedValue([]);
    mockApi.memoryFocusBrief.mockResolvedValue({
      date: "2026-12-31",
      brief_text: "今日暂无待办",
      focus_tasks: [],
      stuck_tasks: [],
      pending_dumps_count: 0,
      pending_dumps: [],
      facts: {
        total_focus_minutes_7d: 0,
        avg_focus_minutes_per_session: 0,
        completed_tasks_7d: 0,
        peak_icebreaker_hour: null,
        resistance_distribution_7d: { l1: 0, l2: 0, l3: 0 },
        top_postponed_tags: [],
      },
      active_memories: [],
      economy: {
        spend_balance: 10,
        dream_balance: 20,
        pending_hold_balance: 0,
        wip_open_count: 0,
        wip_overloaded: false,
        today_combo_count: 0,
        today_l1_quick_count: 0,
        locked_t3_wish: null,
        t3_progress_pct: 0,
      },
    });
    mockApi.memoryList.mockResolvedValue([]);
    mockApi.mcpConfigGet.mockResolvedValue({
      enabled: true,
      has_read_token: true,
      has_read_write_token: true,
      read_token_masked: "faro_r_***123",
      read_write_token_masked: "faro_rw_***456",
      read_token: null,
      read_write_token: null,
      webhook_url: null,
    });
    mockApi.mcpConfigSave.mockResolvedValue({
      enabled: true,
      has_read_token: true,
      has_read_write_token: true,
      read_token_masked: "faro_r_***999",
      read_write_token_masked: "faro_rw_***888",
      read_token: null,
      read_write_token: null,
      webhook_url: null,
    });
    mockApi.aiProviderGet.mockResolvedValue({
      enabled: false,
      preset: "deepseek",
      base_url: "https://api.deepseek.com/v1",
      model: "deepseek-chat",
      has_api_key: false,
    });
    mockApi.aiHubStatusGet.mockResolvedValue(makeStatus());
    mockApi.aiWritePolicySet.mockImplementation(async (policy) =>
      makeStatus({ write_policy: policy }),
    );
    mockApi.aiRequestList.mockResolvedValue([]);
    mockApi.aiRequestCreate.mockImplementation(async (text, kind, contextJson) => ({
      id: "req-new-1",
      text,
      source: kind === "dump" ? "quick_capture" : "ai_hub",
      kind: kind ?? "request",
      status: "pending",
      context_json: contextJson ?? null,
      result_summary: null,
      batch_id: null,
      created_at: 1735602000000,
      claimed_at: null,
      done_at: null,
      updated_at: 1735602000000,
    }));
    mockApi.aiRequestCancel.mockImplementation(async (id: string) => ({
      id,
      text: "旧委托",
      source: "ai_hub",
      kind: "request",
      status: "cancelled",
      context_json: null,
      result_summary: null,
      batch_id: null,
      created_at: 1735601000000,
      claimed_at: null,
      done_at: null,
      updated_at: 1735603000000,
    }));
    mockApi.aiProposalList.mockResolvedValue([]);
    mockApi.aiProposalAccept.mockImplementation(async (id: string) => ({
      proposal: {
        id,
        request_id: null,
        tool: "create_task",
        args: { title: "提案任务" },
        summary: "创建任务：提案任务",
        status: "accepted",
        stale_reason: null,
        created_at: 1735601000000,
        decided_at: 1735602000000,
        batch_id: "batch-prop-1",
      },
      applied: true,
      mutated: true,
      sync_changed: true,
      appearance_changed: false,
      reminders_changed: false,
      result: { id: "t-1" },
    }));
    mockApi.aiProposalAcceptAll.mockResolvedValue({
      accepted: 2,
      stale: 0,
      outcomes: [],
    });
    mockApi.aiProposalReject.mockImplementation(async (id: string) => ({
      id,
      request_id: null,
      tool: "update_task",
      args: {},
      summary: "更新任务",
      status: "rejected",
      stale_reason: null,
      created_at: 1735601000000,
      decided_at: 1735602000000,
      batch_id: null,
    }));
    mockApi.aiActivityList.mockResolvedValue([]);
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
      theme: { ...DEFAULT_THEME_CONFIG, color_mode: "light" },
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE },
    });
    usePreferencesStore.setState({
      preferences: { ...DEFAULT_APP_PREFERENCES },
      reminderSettings: { ...DEFAULT_DEVICE_REMINDER_SETTINGS },
      loaded: true,
      error: null,
    });
    useAppStore.setState({
      activeView: { key: "ai" },
      tasks: [],
      lists: [],
      tags: [],
      selectedTaskId: null,
      selectedTaskFallback: null,
      selectedTaskSubtasks: [],
      historyDrawerOpen: false,
      settingsDrawerOpen: false,
      todayDate: "2026-12-31",
      timezone: "Asia/Shanghai",
      error: null,
    });
    useAiHubStore.setState({
      status: null,
      requests: [],
      proposals: [],
      activity: [],
      loading: false,
      error: null,
      mutatingId: null,
    });
  });

  afterEach(() => {
    cleanup();
  });

  it("1. desktop displays connection status, last agent seen, 40-tool badge, config copy snippets, and copy-prompt button", async () => {
    render(<AiHubView />);

    const view = await screen.findByTestId("ai-hub-view");
    expect(within(view).getAllByText(/40 个工具/).length).toBeGreaterThanOrEqual(1);
    expect((await within(view).findAllByText(/Antigravity Agent/)).length).toBeGreaterThanOrEqual(1);
    expect(within(view).getByText(/12 次/)).toBeTruthy();

    // Only Connection, Requests, Proposals are open by default; Activity, Policy, Advanced collapsed
    const connBtn = screen.getByRole("button", { name: /连接与令牌/ });
    expect(screen.queryByText("通用 / DSH / WorkBuddy")).toBeNull();
    expect(screen.queryByText("宿主状态")).toBeNull();
    expect(screen.queryByText("待处理队列")).toBeNull();
    expect(connBtn.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(connBtn);
    expect(connBtn.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByRole("tab", { name: "通用 MCP" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "DSH" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "WorkBuddy" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "CLI / Codex" })).toBeTruthy();
    expect(screen.getByRole("button", { name: /委托单/ }).getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByRole("button", { name: /提案审批/ }).getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByRole("button", { name: /AI 活动流/ }).getAttribute("aria-expanded")).toBe("false");
    expect(screen.getByRole("button", { name: /写入策略/ }).getAttribute("aria-expanded")).toBe("false");
    expect(screen.getByRole("button", { name: /^高级/ }).getAttribute("aria-expanded")).toBe("false");

    // Verify all 5 config snippet tabs and copy actions
    const tablist = screen.getByRole("tablist", { name: "MCP 客户端配置片段" });
    for (const label of ["通用 MCP", "DSH", "WorkBuddy", "CLI / Codex"]) {
      const tab = within(tablist).getByRole("tab", { name: label });
      fireEvent.click(tab);
      expect(tab.getAttribute("aria-selected")).toBe("true");
    }

    fireEvent.click(screen.getByRole("button", { name: "复制配置" }));
    await waitFor(() => {
      expect(writeTextMock).toHaveBeenCalledWith(expect.stringContaining("faro mcp"));
    });

    fireEvent.click(screen.getByRole("button", { name: "复制给 Agent 的提示词" }));
    await waitFor(() => {
      expect(writeTextMock).toHaveBeenCalledWith(
        expect.stringContaining("list_ai_inbox"),
      );
    });
  });

  it("2. creates/cancels requests via input & template chips, switches auto/approve policy, handles proposals (with stale reason), and undoes AI activity", async () => {
    const requests: AiRequest[] = [
      {
        id: "req-1",
        text: "帮我整理本周优先级",
        source: "ai_hub",
        kind: "request",
        status: "pending",
        context_json: { settings_group: "appearance" },
        result_summary: null,
        batch_id: null,
        created_at: 1735601000000,
        claimed_at: null,
        done_at: null,
        updated_at: 1735601000000,
      },
    ];
    const proposals: AiProposal[] = [
      {
        id: "prop-1",
        request_id: "req-1",
        tool: "create_task",
        args: { title: "写发布说明", start_date: "2026-12-31", priority: "high" },
        summary: "创建任务：写发布说明",
        status: "pending",
        stale_reason: null,
        created_at: 1735601500000,
        decided_at: null,
        batch_id: null,
      },
      {
        id: "prop-2",
        request_id: "req-1",
        tool: "update_task",
        args: { task_id: "t-old", priority: "medium" },
        summary: "调整任务优先级",
        status: "pending",
        stale_reason: null,
        created_at: 1735601600000,
        decided_at: null,
        batch_id: null,
      },
      {
        id: "prop-3",
        request_id: null,
        tool: "update_task",
        args: { task_id: "t-stale" },
        summary: "更新已修改的任务",
        status: "stale",
        stale_reason: "目标任务已被本地修改，请让 Agent 重新生成提案",
        created_at: 1735601400000,
        decided_at: 1735601700000,
        batch_id: null,
      },
    ];
    const activity: BatchUndoEntry[] = [
      {
        batch_id: "batch-ai-1",
        source: "mcp:faro-agent",
        summary: "批量整理任务",
        undone_at: null,
        created_at: 1735601800000,
        updated_at: 1735601800000,
      },
    ];

    mockApi.aiRequestList.mockResolvedValue(requests);
    mockApi.aiProposalList.mockResolvedValue(proposals);
    mockApi.aiActivityList.mockResolvedValue(activity);

    render(<AiHubView />);

    // Stale reason is rendered clearly
    expect(
      await screen.findByText("目标任务已被本地修改，请让 Agent 重新生成提案"),
    ).toBeTruthy();

    // Prompt template chips are removed; create request directly via input
    expect(screen.queryByRole("button", { name: "规划今天" })).toBeNull();
    expect(screen.queryByRole("button", { name: "规划本周" })).toBeNull();
    const input = screen.getByLabelText("委托单内容") as HTMLInputElement;
    expect(input.placeholder).toBe("写下要处理的事项…");
    fireEvent.change(input, { target: { value: "帮我规划今天" } });
    fireEvent.click(screen.getByRole("button", { name: "发送委托" }));
    await waitFor(() => {
      expect(mockApi.aiRequestCreate).toHaveBeenCalledWith(
        "帮我规划今天",
        "request",
        null,
      );
    });

    // Switch kind to 随手倾倒 and send dump
    fireEvent.click(screen.getByRole("button", { name: "随手倾倒" }));
    fireEvent.change(input, { target: { value: "买牛奶；联系设计师" } });
    fireEvent.click(screen.getByRole("button", { name: "发送委托" }));
    await waitFor(() => {
      expect(mockApi.aiRequestCreate).toHaveBeenCalledWith(
        "买牛奶；联系设计师",
        "dump",
        null,
      );
    });

    // Cancel pending request
    fireEvent.click(within(screen.getByTestId("ai-request-req-1")).getByRole("button", { name: "取消" }));
    await waitFor(() => {
      expect(mockApi.aiRequestCancel).toHaveBeenCalledWith("req-1");
    });

    // Accept one, reject one, accept all
    fireEvent.click(within(screen.getByTestId("proposal-card-prop-1")).getByRole("button", { name: "接受" }));
    await waitFor(() => {
      expect(mockApi.aiProposalAccept).toHaveBeenCalledWith("prop-1");
    });

    fireEvent.click(within(screen.getByTestId("proposal-card-prop-2")).getByRole("button", { name: "拒绝" }));
    await waitFor(() => {
      expect(mockApi.aiProposalReject).toHaveBeenCalledWith("prop-2");
    });

    fireEvent.click(screen.getByRole("button", { name: "全部接受" }));
    await waitFor(() => {
      expect(mockApi.aiProposalAcceptAll).toHaveBeenCalled();
    });

    // Expand Activity & undo batch
    fireEvent.click(screen.getByRole("button", { name: /AI 活动流/ }));
    const actCard = await screen.findByTestId("ai-activity-batch-ai-1");
    fireEvent.click(within(actCard).getByRole("button", { name: "撤销" }));
    await waitFor(() => {
      expect(mockApi.undoBatch).toHaveBeenCalledWith("batch-ai-1");
    });

    // Expand Policy & switch auto -> approve
    fireEvent.click(screen.getByRole("button", { name: /写入策略/ }));
    const policyGroup = await screen.findByRole("radiogroup", { name: "AI 写入策略" });
    fireEvent.click(within(policyGroup).getByRole("radio", { name: /需我确认/ }));
    await waitFor(() => {
      expect(mockApi.aiWritePolicySet).toHaveBeenCalledWith("approve");
    });
  });

  it("3. on Android renders compact read-only activity page calling ONLY aiActivityList without desktop RPCs or MCP controls", async () => {
    androidState.isAndroid = true;
    mockApi.aiActivityList.mockResolvedValue([
      {
        batch_id: "batch-local-1",
        source: "mcp:desktop-agent",
        summary: "本机记录的 AI 排期",
        undone_at: null,
        created_at: 1735601800000,
        updated_at: 1735601800000,
      },
    ]);

    render(<AiHubView />);

    const view = await screen.findByTestId("ai-hub-android-readonly");
    expect(await within(view).findByText("本机记录的 AI 排期")).toBeTruthy();
    expect(within(view).getByText(/Windows 桌面端/)).toBeTruthy();
    expect(within(view).getByText(/下方仅只读展示本机记录的 AI 活动/)).toBeTruthy();
    expect(within(view).queryByText(/已同步的 AI 活动记录/)).toBeNull();
    expect(within(view).queryByRole("button", { name: "复制配置" })).toBeNull();
    expect(within(view).queryByRole("button", { name: /^轮换/ })).toBeNull();
    expect(within(view).queryByRole("radiogroup", { name: "AI 写入策略" })).toBeNull();

    // Android must ONLY invoke aiActivityList (zero unused desktop RPCs)
    expect(mockApi.aiActivityList).toHaveBeenCalledTimes(1);
    expect(mockApi.aiHubStatusGet).not.toHaveBeenCalled();
    expect(mockApi.aiRequestList).not.toHaveBeenCalled();
    expect(mockApi.aiProposalList).not.toHaveBeenCalled();
    expect(mockApi.mcpConfigGet).not.toHaveBeenCalled();

    // Refresh button on Android calls ONLY aiActivityList
    fireEvent.click(within(view).getByRole("button", { name: "刷新活动记录" }));
    await waitFor(() => {
      expect(mockApi.aiActivityList).toHaveBeenCalledTimes(2);
    });
    expect(mockApi.aiHubStatusGet).not.toHaveBeenCalled();
    expect(mockApi.aiRequestList).not.toHaveBeenCalled();
    expect(mockApi.aiProposalList).not.toHaveBeenCalled();
  });

  it("4. cross-app Ask AI flows: Settings creates settings_group request & opens AI Hub; TaskComposerCard toast shows only when connected", async () => {
    // Part A: Settings -> 让 AI 调整外观… -> creates request with settings_group & opens AI Hub
    useAppStore.setState({
      activeView: { key: "today" },
      settingsDrawerOpen: true,
    });
    render(<App />);

    const advAppearance = await screen.findByRole("button", { name: /高级外观设置/ });
    fireEvent.click(advAppearance);
    fireEvent.click(await screen.findByRole("button", { name: "让 AI 调整外观…" }));

    await waitFor(() => {
      expect(mockApi.aiRequestCreate).toHaveBeenCalledWith(
        expect.any(String),
        "request",
        { settings_group: "appearance" },
      );
      expect(useAppStore.getState().settingsDrawerOpen).toBe(false);
      expect(useAppStore.getState().activeView.key).toBe("ai");
    });

    cleanup();

    // Part B: TaskComposerCard toast hidden when agent has NOT connected
    useAppStore.setState({ activeView: { key: "today" } });
    useAiHubStore.setState({
      status: makeStatus({ last_seen: null }),
    });
    render(<TaskListView />);
    const inputOff = screen.getByTestId("quick-add-input");
    fireEvent.change(inputOff, { target: { value: "写测试方案" } });
    fireEvent.submit(inputOff.closest("form")!);
    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalled();
    });
    expect(screen.queryByRole("button", { name: "让 AI 整理" })).toBeNull();

    cleanup();
    mockApi.aiRequestCreate.mockClear();

    // Part C: TaskComposerCard toast shown when agent HAS connected and sends task context
    act(() => {
      useAiHubStore.setState({ status: makeStatus() });
    });
    render(<TaskListView />);
    const inputOn = screen.getByTestId("quick-add-input");
    fireEvent.change(inputOn, { target: { value: "拆解发布流程" } });
    fireEvent.submit(inputOn.closest("form")!);

    const refineBtn = await screen.findByRole("button", { name: "让 AI 整理" });
    fireEvent.click(refineBtn);

    await waitFor(() => {
      expect(mockApi.aiRequestCreate).toHaveBeenCalledWith(
        expect.stringContaining("拆解发布流程"),
        "request",
        { task_id: "task-created-1", title: "拆解发布流程" },
      );
      expect(useAppStore.getState().activeView.key).toBe("ai");
    });
  });

  it("5. Android hides dead-end Ask-AI buttons in Settings and AiBubble, and unavailable clipboard reports fallback instead of copied", async () => {
    // Part A: Android Settings hides 让 AI 调整外观… and 让 AI 调整提醒…, and filters raw custom_sound_file/name
    androidState.isAndroid = true;
    useAppStore.setState({ settingsDrawerOpen: true, activeView: { key: "today" } });

    render(<SettingsAppearanceModal open />);
    fireEvent.click(await screen.findByRole("button", { name: /高级外观设置/ }));
    expect(screen.queryByRole("button", { name: "让 AI 调整外观…" })).toBeNull();

    fireEvent.click(screen.getByRole("tab", { name: "提醒" }));
    fireEvent.click(await screen.findByRole("button", { name: /高级提醒与默认偏好/ }));
    expect(screen.queryByRole("button", { name: "让 AI 调整提醒…" })).toBeNull();
    expect(document.getElementById("catalog-reminder_settings-custom_sound_file")).toBeNull();
    expect(document.getElementById("catalog-reminder_settings-custom_sound_name")).toBeNull();

    cleanup();

    // Part B: Android AiBubble hides 让 AI 规划今天 and opens read-only AI view without creating local request
    useAppStore.setState({ activeView: { key: "today" } });
    render(<AiBubble todayDate="2026-12-31" pinned />);
    expect(screen.queryByRole("button", { name: "让 AI 规划今天" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "查看 AI 活动" }));
    await waitFor(() => {
      expect(useAppStore.getState().activeView.key).toBe("ai");
    });
    expect(mockApi.aiRequestCreate).not.toHaveBeenCalled();

    cleanup();

    // Part C: Desktop clipboard unavailable shows fallback notice without claiming 已复制
    androidState.isAndroid = false;
    Object.defineProperty(navigator, "clipboard", {
      value: undefined,
      configurable: true,
    });
    render(<AiHubView />);
    await screen.findByTestId("ai-hub-view");
    fireEvent.click(screen.getByRole("button", { name: /连接与令牌/ }));
    fireEvent.click(screen.getByRole("button", { name: "复制配置" }));
    expect(await screen.findByText("无法自动复制，请手动复制配置")).toBeTruthy();
    expect(screen.queryByText(/已复制/)).toBeNull();
  });

  it("6. collapses completed/cancelled requests into History (N), hides single items, and clears history with localStorage persistence", async () => {
    const mk = (id: string, text: string, status: AiRequest["status"]): AiRequest => ({
      id, text, source: "ai_hub", kind: "request", status,
      context_json: null, result_summary: null, batch_id: null,
      created_at: 1735601000000, claimed_at: null, done_at: null, updated_at: 1735601000000,
    });
    mockApi.aiRequestList.mockResolvedValue([
      mk("req-active", "待处理委托", "pending"),
      mk("req-done", "已完成委托", "done"),
      mk("req-cancelled", "已取消委托", "cancelled"),
    ]);

    const store = new Map<string, string>();
    const prevStorage = Object.getOwnPropertyDescriptor(window, "localStorage");
    Object.defineProperty(window, "localStorage", {
      configurable: true,
      value: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => { store.set(k, v); },
        removeItem: (k: string) => { store.delete(k); },
        clear: () => { store.clear(); },
      },
    });
    try {
    render(<AiHubView />);

    expect(await screen.findByText("待处理委托")).toBeTruthy();
    expect(screen.queryByTestId("ai-request-req-done")).toBeNull();
    expect(screen.queryByTestId("ai-request-req-cancelled")).toBeNull();

    const historyToggle = screen.getByRole("button", { name: /历史记录 \(2\)/ });
    expect(historyToggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(historyToggle);
    expect(await screen.findByTestId("ai-request-req-done")).toBeTruthy();
    expect(screen.getByTestId("ai-request-req-cancelled")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "移除历史记录：已完成委托" }));
    expect(screen.queryByTestId("ai-request-req-done")).toBeNull();
    expect(screen.getByRole("button", { name: /历史记录 \(1\)/ })).toBeTruthy();
    expect(window.localStorage.getItem("faro.aiHub.hiddenRequestIds")).toContain("req-done");

    fireEvent.click(screen.getByRole("button", { name: "清空历史" }));
    expect(screen.queryByTestId("ai-request-req-cancelled")).toBeNull();
    expect(screen.queryByRole("button", { name: /历史记录/ })).toBeNull();
    expect(window.localStorage.getItem("faro.aiHub.hiddenRequestIds")).toContain("req-cancelled");
    } finally {
      if (prevStorage) Object.defineProperty(window, "localStorage", prevStorage);
    }
  });
});
