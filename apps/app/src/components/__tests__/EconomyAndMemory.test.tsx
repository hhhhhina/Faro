import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

const mockApi = vi.hoisted(() => ({
  listsAll: vi.fn(),
  tagsList: vi.fn(),
  tasksList: vi.fn(),
  taskGet: vi.fn(),
  taskCreate: vi.fn(),
  taskUpdate: vi.fn(),
  taskComplete: vi.fn(),
  taskDelete: vi.fn(),
  taskRestore: vi.fn(),
  eisenhowerList: vi.fn(),
  habitsStatus: vi.fn(),
  undoHistory: vi.fn(),
  themeGet: vi.fn(),
  themeSave: vi.fn(),
  localAppearanceGet: vi.fn(),
  localAppearanceSave: vi.fn(),
  focusStart: vi.fn(),
  focusRuntimeGet: vi.fn(),
  focusRuntimeSync: vi.fn(),

  // Economy, Wish Pool, Icebreaker & Diagnosis
  economySummary: vi.fn(),
  economyLedgerList: vi.fn(),
  economyClaimIcebreaker: vi.fn(),
  economyClaimTaskCompletion: vi.fn(),
  wishList: vi.fn(),
  wishCreate: vi.fn(),
  wishUpdate: vi.fn(),
  wishDelete: vi.fn(),
  wishLockT3: vi.fn(),
  wishRedeem: vi.fn(),
  taskAttachPrep: vi.fn(),
  taskDiagnose: vi.fn(),
  reminderActiveAlert: vi.fn(),
  reminderStartFocus: vi.fn(),
  reminderStartIcebreaker: vi.fn(),
  reminderSnooze: vi.fn(),
  reminderDismiss: vi.fn(),

  // Memory, Brain Dump, MCP & AI
  memoryFocusBrief: vi.fn(),
  memoryList: vi.fn(),
  memoryUpsert: vi.fn(),
  memoryUpdate: vi.fn(),
  memoryDelete: vi.fn(),
  brainDumpAdd: vi.fn(),
  brainDumpList: vi.fn(),
  brainDumpResolve: vi.fn(),
  brainDumpDismiss: vi.fn(),
  mcpConfigGet: vi.fn(),
  mcpConfigSave: vi.fn(),
  aiProviderGet: vi.fn(),
  aiProviderSave: vi.fn(),
  aiScoutTask: vi.fn(),
  aiOrganizeBrainDump: vi.fn(),
}));

const mockWindow = vi.hoisted(() => ({
  close: vi.fn(async () => {}),
  hide: vi.fn(async () => {}),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => mockWindow,
}));

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    hasTauriRuntime: () => true,
    onDataChanged: vi.fn(async () => () => {}),
    onFocusSync: vi.fn(async () => () => {}),
    onStrongAlert: vi.fn(async () => () => {}),
    onWidgetStyleChanged: vi.fn(async () => () => {}),
  };
});

import type {
  AgentMemory,
  AiDumpCandidate,
  AiProviderPublicConfig,
  BrainDumpItem,
  DueReminder,
  EconomySummary,
  FocusBrief,
  LootDropResult,
  McpPublicConfig,
  Task,
  Wish,
} from "../../lib/api";
import { useAppStore } from "../../stores/appStore";
import { useEconomyStore } from "../../stores/economyStore";
import { useFocusStore } from "../../stores/focusStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { BrainDumpModal } from "../BrainDumpModal";
import { LootFeedbackOverlay } from "../LootFeedbackOverlay";
import { SettingsAiMemoryTab } from "../SettingsAiMemoryTab";
import { SettingsAppearanceModal } from "../SettingsAppearanceModal";
import { SingleStepTunnelModal } from "../SingleStepTunnelModal";
import { TaskListView } from "../TaskListView";
import { WishPoolView } from "../WishPoolView";
import { StrongAlertWindow } from "../../widgets/StrongAlertWindow";

function makeWish(overrides: Partial<Wish> = {}): Wish {
  return {
    id: "wish-1",
    tier: "t1",
    title: "一杯精品手冲咖啡",
    cost: 30,
    status: "active",
    action_url: null,
    created_at: 1735500000000,
    updated_at: 1735500000000,
    deleted_at: null,
    ...overrides,
  };
}

function makeSummary(overrides: Partial<EconomySummary> = {}): EconomySummary {
  const t3Wish = makeWish({
    id: "wish-t3-locked",
    tier: "t3",
    title: "冲绳海岛潜水之旅",
    cost: 500,
    status: "locked_t3",
  });
  return {
    spend_balance: 145,
    dream_balance: 260,
    pending_hold_balance: 15,
    wip_open_count: 4,
    wip_overloaded: true,
    today_combo_count: 3,
    today_l1_quick_count: 2,
    locked_t3_wish: t3Wish,
    t3_progress_pct: 52,
    ...overrides,
  };
}

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: "task-boss-1",
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title: "完成年终架构复盘 PPT",
    notes_md: "重点梳理性能指标",
    priority: "high",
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
    resistance_level: "l3",
    postpone_days: 3,
    ice_broken: false,
    ice_broken_at: null,
    micro_step_0: "打开演示文稿新建封面页",
    prep_draft_md: "## 前 30% 启动提纲\n- [ ] 列出 3 个核心成果",
    waiting_reason: null,
    tags: ["深度工作"],
    reminders: [],
    ...overrides,
  };
}

describe("Economy & Memory Frontend UI: WishPool, Icebreaker Tunnel, Diagnosis, Brain Dump, AI/Memory & StrongAlert", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useEconomyStore.getState().reset();
    useFocusStore.getState().reset();
    useThemeStore.setState({
      theme: { ...DEFAULT_THEME_CONFIG, color_mode: "light" },
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE },
      loaded: true,
      loading: false,
      error: null,
    });
    // Pin Date to 2026-12-30 so refreshAll() keeps deterministic local date across rollovers
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 30, 12, 0, 0));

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

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.eisenhowerList.mockResolvedValue([]);
    mockApi.habitsStatus.mockResolvedValue([]);
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.economySummary.mockResolvedValue(makeSummary());
    mockApi.economyLedgerList.mockResolvedValue([]);
    mockApi.wishList.mockResolvedValue([]);
    mockApi.reminderActiveAlert.mockResolvedValue(null);
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("1. WishPoolView displays spend/T3 progress, combo & loot bag, and handles create, lock T3, and redeem with VFX overlay", async () => {
    const t1Wish = makeWish({ id: "w-t1", tier: "t1", title: "一杯精品手冲咖啡", cost: 30 });
    const t3Locked = makeWish({
      id: "wish-t3-locked",
      tier: "t3",
      title: "冲绳海岛潜水之旅",
      cost: 500,
      status: "locked_t3",
    });
    const t3Candidate = makeWish({
      id: "w-t3-alt",
      tier: "t3",
      title: "升级专业降噪耳机",
      cost: 400,
      status: "active",
    });
    const createdT2 = makeWish({
      id: "w-t2-new",
      tier: "t2",
      title: "周末日式烤肉",
      cost: 120,
    });

    mockApi.economySummary.mockResolvedValue(makeSummary());
    mockApi.wishList.mockResolvedValue([t1Wish, t3Locked, t3Candidate]);
    mockApi.wishCreate.mockResolvedValue(createdT2);
    mockApi.wishLockT3.mockResolvedValue({ ...t3Candidate, status: "locked_t3" });
    mockApi.wishRedeem.mockResolvedValue({
      wish: { ...t1Wish, status: "redeemed" },
      entry: {
        id: "led-redeem-1",
        task_id: null,
        wish_id: "w-t1",
        kind: "wish_redeem",
        rarity: "epic",
        spend_delta: -30,
        dream_delta: 0,
        pending_hold: 0,
        note: "兑现一杯精品手冲咖啡",
        created_at: 1735500500000,
        updated_at: 1735500500000,
        deleted_at: null,
      },
      summary: makeSummary({ spend_balance: 115 }),
    });

    render(
      <>
        <WishPoolView />
        <LootFeedbackOverlay />
      </>,
    );

    expect(await screen.findByTestId("spend-balance-value")).toBeTruthy();
    expect(screen.getByTestId("spend-balance-value").textContent).toBe("145");
    expect(screen.getByTestId("locked-t3-title").textContent).toContain("冲绳海岛潜水之旅");
    expect(screen.getByTestId("t3-progress-label").textContent).toContain("52%");
    expect(screen.getByTestId("combo-aura-pill").textContent).toContain("Combo ×1.2");
    expect(screen.getByTestId("pending-loot-bag-pill").textContent).toContain("+15");

    // Create a new T2 wish
    fireEvent.change(screen.getByLabelText("心愿档位"), { target: { value: "t2" } });
    fireEvent.change(screen.getByLabelText("心愿名称"), { target: { value: "周末日式烤肉" } });
    fireEvent.change(screen.getByLabelText("心愿定价"), { target: { value: "120" } });
    fireEvent.submit(screen.getByTestId("create-wish-form"));

    await waitFor(() => {
      expect(mockApi.wishCreate).toHaveBeenCalledWith({
        tier: "t2",
        title: "周末日式烤肉",
        cost: 120,
        action_url: null,
      });
      expect(screen.getByText("周末日式烤肉")).toBeTruthy();
    });

    // Lock T3 wish
    const altCard = screen.getByTestId("wish-card-w-t3-alt");
    fireEvent.click(within(altCard).getByRole("button", { name: "锁定为当前 T3 梦想" }));
    await waitFor(() => {
      expect(mockApi.wishLockT3).toHaveBeenCalledWith("w-t3-alt");
    });

    // Redeem T1 wish -> triggers epic celebration LootFeedbackOverlay
    const t1Card = screen.getByTestId("wish-card-w-t1");
    fireEvent.click(within(t1Card).getByRole("button", { name: "兑现心愿" }));
    await waitFor(() => {
      expect(mockApi.wishRedeem).toHaveBeenCalledWith("w-t1", "2026-12-30");
      expect(screen.getByTestId("spend-balance-value").textContent).toBe("115");
      expect(screen.getByTestId("loot-feedback-overlay").textContent).toContain("一杯精品手冲咖啡");
    });
  });

  it("2. SingleStepTunnelModal shows Boss shield, invokes AI scout, and claims 5-min icebreaker loot", async () => {
    const bossTask = makeTask();
    const dropResult: LootDropResult = {
      entry: {
        id: "led-ice-1",
        task_id: bossTask.id,
        wish_id: null,
        kind: "ice_start",
        rarity: "rare",
        spend_delta: 20,
        dream_delta: 6,
        pending_hold: 0,
        note: "5 分钟破冰起步奖",
        created_at: 1735501000000,
        updated_at: 1735501000000,
        deleted_at: null,
      },
      released_entry: null,
      rarity: "rare",
      spend_awarded: 20,
      dream_awarded: 6,
      held_in_bag: 0,
      released_from_bag: 0,
      combo_count: 2,
      wip_overloaded: false,
      summary: makeSummary({ spend_balance: 165, dream_balance: 266 }),
    };

    mockApi.aiScoutTask.mockResolvedValue({
      micro_step_0: "只花 5 分钟新建 3 页空白大纲标题",
      prep_draft_md: "## AI 启动提纲\n- [ ] 业务成果\n- [ ] 性能指标",
      suggested_resistance: "l3",
      used_ai: true,
    });
    mockApi.economyClaimIcebreaker.mockResolvedValue(dropResult);

    render(
      <>
        <SingleStepTunnelModal task={bossTask} onClose={vi.fn()} />
        <LootFeedbackOverlay />
      </>,
    );

    const shield = screen.getByTestId("boss-shield-icon");
    expect(shield.getAttribute("data-cracked")).toBe("false");
    expect(screen.getByTestId("icebreaker-countdown").textContent).toBe("05:00");

    // Click AI Scout button
    fireEvent.click(screen.getByRole("button", { name: "AI 侦察破盾" }));
    await waitFor(() => {
      expect(mockApi.aiScoutTask).toHaveBeenCalledWith(bossTask.id, true);
      expect((screen.getByLabelText("第 0 步破盾微动作") as HTMLTextAreaElement).value).toBe(
        "只花 5 分钟新建 3 页空白大纲标题",
      );
    });

    // Claim 5-min icebreaker -> shield cracks & loot overlay appears
    fireEvent.click(screen.getByRole("button", { name: /完成破冰/ }));
    await waitFor(() => {
      expect(mockApi.economyClaimIcebreaker).toHaveBeenCalledWith(bossTask.id, "2026-12-30");
      expect(screen.getByTestId("boss-shield-icon").getAttribute("data-cracked")).toBe("true");
      expect(screen.getByTestId("loot-feedback-overlay").textContent).toContain("+20 积分");
    });
  });

  it("3. TaskListView shows wish pill, L3 Boss badge, 4-choice guilt-free diagnosis popover, and triggers taskDiagnose", async () => {
    const stuckBoss = makeTask({
      id: "task-stuck-1",
      title: "重构同步状态机",
      resistance_level: "l3",
      postpone_days: 3,
    });
    mockApi.tasksList.mockResolvedValue([stuckBoss]);
    mockApi.taskDiagnose.mockResolvedValue({
      ...stuckBoss,
      postpone_days: 0,
      waiting_reason: "等待外部条件",
      tags: ["等待"],
    });

    useAppStore.setState({
      activeView: { key: "today" },
      tasks: [stuckBoss],
    });
    useEconomyStore.setState({
      summary: makeSummary({ spend_balance: 145, t3_progress_pct: 52 }),
    });

    render(<TaskListView />);

    const wishPill = screen.getByTestId("wish-status-pill");
    expect(wishPill.textContent).toContain("消费池 145 · T3 52%");

    const row = screen.getByTestId("task-row-task-stuck-1");
    expect(row.textContent).toContain("L3 Boss");

    // Open 4-choice diagnosis popover and choose 换 2 分钟机械步
    fireEvent.click(within(row).getByRole("button", { name: /拖延 3 天 · 诊断/ }));
    const menu = await screen.findByRole("menu", { name: "零愧疚 4 选 1 诊断" });
    expect(within(menu).getByText("拆成小步")).toBeTruthy();
    expect(within(menu).getByText("移等待区")).toBeTruthy();
    expect(within(menu).getByText("换 2 分钟机械步")).toBeTruthy();
    expect(within(menu).getByText("进冷宫")).toBeTruthy();

    fireEvent.click(within(menu).getByRole("menuitem", { name: /换 2 分钟机械步/ }));
    await waitFor(() => {
      expect(mockApi.taskDiagnose).toHaveBeenCalledWith("task-stuck-1", "swap_2min");
    });

    // Click wish pill navigates to wishes view
    fireEvent.click(wishPill);
    await waitFor(() => {
      expect(useAppStore.getState().activeView).toEqual({ key: "wishes" });
    });
  });

  it("4. BrainDumpModal adds raw dump, previews structured candidates, and resolves into tasks", async () => {
    const newDump: BrainDumpItem = {
      id: "dump-1",
      raw_text: "明天联系设计师确认图标；顺便写完季度复盘大纲",
      source: "quick_capture",
      status: "pending",
      result_task_ids: [],
      created_at: 1735502000000,
      updated_at: 1735502000000,
      deleted_at: null,
    };
    const candidates: AiDumpCandidate[] = [
      {
        title: "联系设计师确认图标",
        resistance_level: "l1",
        start_date: "2026-12-31",
        tags: ["设计"],
        micro_step_0: null,
      },
      {
        title: "写完季度复盘大纲",
        resistance_level: "l3",
        start_date: "2026-12-30",
        tags: ["复盘"],
        micro_step_0: "写下 3 个章节标题",
      },
    ];

    mockApi.brainDumpList.mockResolvedValue([]);
    mockApi.brainDumpAdd.mockResolvedValue(newDump);
    mockApi.aiOrganizeBrainDump.mockResolvedValue(candidates);
    mockApi.brainDumpResolve.mockResolvedValue({
      dump: { ...newDump, status: "processed", result_task_ids: ["t-a", "t-b"] },
      tasks: [
        makeTask({ id: "t-a", title: "联系设计师确认图标", resistance_level: "l1" }),
        makeTask({ id: "t-b", title: "写完季度复盘大纲", resistance_level: "l3" }),
      ],
      batch_id: "batch-dump-1",
      already_processed: false,
    });

    render(<BrainDumpModal open onClose={vi.fn()} />);

    const textarea = screen.getByLabelText("倾倒盒输入");
    fireEvent.change(textarea, {
      target: { value: "明天联系设计师确认图标；顺便写完季度复盘大纲" },
    });
    fireEvent.click(screen.getByRole("button", { name: "放入倾倒盒" }));

    const dumpCard = await screen.findByTestId("brain-dump-item-dump-1");
    expect(mockApi.brainDumpAdd).toHaveBeenCalledWith(
      "明天联系设计师确认图标；顺便写完季度复盘大纲",
      "quick_capture",
    );

    // Organize preview
    fireEvent.click(within(dumpCard).getByRole("button", { name: "一键整理预览" }));
    const preview = await screen.findByTestId("brain-dump-preview-panel");
    expect(mockApi.aiOrganizeBrainDump).toHaveBeenCalledWith("dump-1", "2026-12-30");
    expect(within(preview).getByDisplayValue("联系设计师确认图标")).toBeTruthy();
    expect(within(preview).getByDisplayValue("写完季度复盘大纲")).toBeTruthy();

    // Confirm resolve into tasks
    fireEvent.click(within(preview).getByRole("button", { name: "确认入库" }));
    await waitFor(() => {
      expect(mockApi.brainDumpResolve).toHaveBeenCalledWith(
        "dump-1",
        expect.arrayContaining([
          expect.objectContaining({ title: "联系设计师确认图标", resistance_level: "l1" }),
          expect.objectContaining({
            title: "写完季度复盘大纲",
            resistance_level: "l3",
            micro_step_0: "写下 3 个章节标题",
          }),
        ]),
        "2026-12-30",
      );
      expect(screen.queryByTestId("brain-dump-item-dump-1")).toBeNull();
    });
  });

  it("5. SettingsAiMemoryTab displays focus brief, manages memories CRUD, toggles/reveals MCP tokens, and switches AI presets", async () => {
    const initialMem: AgentMemory = {
      id: "mem-1",
      topic: "黄金专注窗口",
      summary: "上午 9 点破冰 L3 任务成功率最高",
      source_agent: "claude-desktop",
      muted: false,
      created_at: 1735500000000,
      updated_at: 1735500000000,
      deleted_at: null,
    };
    const brief: FocusBrief = {
      date: "2026-12-30",
      brief_text: "今日焦点 2 项，卡壳 Boss 1 项；近 7 天累计专注 240 分钟，黄金破冰时段 09:00。",
      focus_tasks: [],
      stuck_tasks: [],
      pending_dumps_count: 1,
      pending_dumps: [],
      facts: {
        avg_focus_minutes_per_session: 30,
        total_focus_minutes_7d: 240,
        completed_tasks_7d: 14,
        top_postponed_tags: [["周报", 3]],
        peak_icebreaker_hour: 9,
        resistance_distribution_7d: { l1: 9, l2: 3, l3: 2 },
      },
      active_memories: [initialMem],
      economy: makeSummary(),
    };
    const mcpInitial: McpPublicConfig = {
      enabled: false,
      has_read_token: true,
      has_read_write_token: true,
      read_token_masked: "read_****1234",
      read_write_token_masked: "rw_****5678",
      read_token: null,
      read_write_token: null,
      webhook_url: null,
    };
    const aiInitial: AiProviderPublicConfig = {
      enabled: false,
      preset: "deepseek",
      base_url: "https://api.deepseek.com/v1",
      model: "deepseek-chat",
      has_api_key: true,
    };

    mockApi.memoryFocusBrief.mockResolvedValue(brief);
    mockApi.memoryList.mockResolvedValue([initialMem]);
    mockApi.memoryUpsert.mockResolvedValue({
      id: "mem-2",
      topic: "下午策略",
      summary: "下午 3 点只处理 L1 小任务",
      source_agent: "user",
      muted: false,
      created_at: 1735503000000,
      updated_at: 1735503000000,
      deleted_at: null,
    });
    mockApi.memoryUpdate.mockResolvedValue({ ...initialMem, muted: true });
    mockApi.memoryDelete.mockResolvedValue(undefined);

    mockApi.mcpConfigGet.mockImplementation(async (reveal?: boolean) =>
      reveal
        ? {
            ...mcpInitial,
            enabled: true,
            read_token: "faro_read_full_token_abc",
            read_write_token: "faro_rw_full_token_xyz",
          }
        : mcpInitial,
    );
    mockApi.mcpConfigSave.mockResolvedValue({
      ...mcpInitial,
      enabled: true,
    });
    mockApi.aiProviderGet.mockResolvedValue(aiInitial);
    mockApi.aiProviderSave.mockResolvedValue({
      enabled: true,
      preset: "ollama",
      base_url: "http://127.0.0.1:11434/v1",
      model: "qwen2.5:7b",
      has_api_key: true,
    });

    // Also verify it renders inside SettingsAppearanceModal as the 4th tab
    useAppStore.setState({ settingsDrawerOpen: true });
    render(<SettingsAppearanceModal />);

    fireEvent.click(screen.getByRole("tab", { name: /AI 与记忆/ }));
    expect(await screen.findByTestId("settings-ai-memory-tab")).toBeTruthy();
    expect(screen.getByTestId("focus-brief-box").textContent).toContain("近 7 天累计专注 240 分钟");
    expect(screen.getByText("#周报 (3)")).toBeTruthy();

    // Add memory
    fireEvent.change(screen.getByLabelText("记忆主题"), { target: { value: "下午策略" } });
    fireEvent.change(screen.getByLabelText("记忆摘要"), {
      target: { value: "下午 3 点只处理 L1 小任务" },
    });
    fireEvent.click(screen.getByRole("button", { name: "新增记忆" }));
    await waitFor(() => {
      expect(mockApi.memoryUpsert).toHaveBeenCalledWith(
        "下午策略",
        "下午 3 点只处理 L1 小任务",
        "user",
      );
      expect(screen.getByTestId("memory-item-mem-2")).toBeTruthy();
    });

    // Mute & delete memory
    fireEvent.click(screen.getByRole("button", { name: "静音 黄金专注窗口" }));
    await waitFor(() => {
      expect(mockApi.memoryUpdate).toHaveBeenCalledWith("mem-1", { muted: true });
    });
    fireEvent.click(screen.getByRole("button", { name: "删除记忆 黄金专注窗口" }));
    await waitFor(() => {
      expect(mockApi.memoryDelete).toHaveBeenCalledWith("mem-1");
      expect(screen.queryByTestId("memory-item-mem-1")).toBeNull();
    });

    // Toggle MCP & reveal tokens
    fireEvent.click(screen.getByRole("switch", { name: "启用 BYOA MCP 网关" }));
    await waitFor(() => {
      expect(mockApi.mcpConfigSave).toHaveBeenCalledWith({ enabled: true });
    });
    fireEvent.click(screen.getByRole("button", { name: "显示明文 Token" }));
    await waitFor(() => {
      expect(mockApi.mcpConfigGet).toHaveBeenCalledWith(true);
      expect(screen.getByTestId("mcp-read-token-value").textContent).toBe(
        "faro_read_full_token_abc",
      );
    });

    // Switch AI preset to Ollama & save without clobbering existing API key
    fireEvent.click(screen.getByRole("switch", { name: "启用可选单点 AI" }));
    fireEvent.click(screen.getByRole("button", { name: "本地 Ollama" }));
    expect((screen.getByLabelText("AI Base URL") as HTMLInputElement).value).toBe(
      "http://127.0.0.1:11434/v1",
    );
    fireEvent.click(screen.getByRole("button", { name: "保存 AI 配置" }));
    await waitFor(() => {
      expect(mockApi.aiProviderSave).toHaveBeenCalledWith({
        enabled: true,
        preset: "ollama",
        baseUrl: "http://127.0.0.1:11434/v1",
        model: "qwen2.5:7b",
        apiKey: undefined,
      });
    });

    // Ensure direct standalone mount works cleanly too
    cleanup();
    render(<SettingsAiMemoryTab />);
    expect(await screen.findByTestId("settings-ai-memory-tab")).toBeTruthy();
  });

  it("6. StrongAlertWindow 5-minute icebreaker button calls reminderStartIcebreaker and closes window", async () => {
    const alert: DueReminder = {
      fire_key: "fire-ice-1",
      task_id: "task-boss-9",
      occurrence_key: "2026-12-30",
      reminder_id: "rem-9",
      title: "攻克大重构设计稿",
      mode: "strong",
      fire_at_ms: 1767072000000,
      start_at: 1767072000000,
      start_date: "2026-12-30",
      is_all_day: false,
      snooze_count: 0,
      escalated_strong: false,
    };

    mockApi.reminderActiveAlert.mockResolvedValueOnce(alert);
    mockApi.reminderStartIcebreaker.mockResolvedValueOnce({
      active_session_id: "sess-ice-9",
      task_id: "task-boss-9",
      title: "攻克大重构设计稿",
      mode: "countdown",
      phase: "focus",
      target_minutes: 5,
      started_at_ms: Date.now(),
      is_running: true,
      updated_at_ms: Date.now(),
    });

    render(<StrongAlertWindow />);

    expect(await screen.findByText("攻克大重构设计稿")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "先试 5 分钟破冰" }));

    await waitFor(() => {
      expect(mockApi.reminderStartIcebreaker).toHaveBeenCalledWith(
        "fire-ice-1",
        "task-boss-9",
        "2026-12-30",
        "rem-9",
        "攻克大重构设计稿",
      );
      expect(mockWindow.close).toHaveBeenCalled();
    });
  });
});
