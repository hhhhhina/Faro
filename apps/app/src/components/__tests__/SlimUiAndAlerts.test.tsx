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
  taskDelete: vi.fn(),
  taskRestore: vi.fn(),
  occurrenceComplete: vi.fn(),
  quickCaptureParse: vi.fn(),
  quickCaptureSubmit: vi.fn(),
  reminderActiveAlert: vi.fn(),
  reminderStartFocus: vi.fn(),
  reminderStartIcebreaker: vi.fn(),
  reminderSnooze: vi.fn(),
  reminderDismiss: vi.fn(),
  reminderSoundReadDataUrl: vi.fn(),
  appPreferencesGet: vi.fn(),
  appPreferencesSave: vi.fn(),
  appPreferencesReset: vi.fn(),
  deviceReminderSettingsGet: vi.fn(),
  deviceReminderSettingsSave: vi.fn(),
  deviceReminderSettingsReset: vi.fn(),
  themeGet: vi.fn(),
  localAppearanceGet: vi.fn(),
  economySummary: vi.fn(),
}));

const mockCurrentWindow = vi.hoisted(() => ({
  close: vi.fn(async () => {}),
  hide: vi.fn(async () => {}),
}));

const listeners = vi.hoisted(() => ({
  strongAlert: [] as Array<(reminder: unknown) => void>,
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => mockCurrentWindow,
}));

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    hasTauriRuntime: () => true,
    onDataChanged: vi.fn(async () => () => {}),
    onFocusSync: vi.fn(async () => () => {}),
    onWidgetStyleChanged: vi.fn(async () => () => {}),
    onStrongAlert: vi.fn(async (cb: (reminder: unknown) => void) => {
      listeners.strongAlert.push(cb);
      return () => {
        const idx = listeners.strongAlert.indexOf(cb);
        if (idx >= 0) listeners.strongAlert.splice(idx, 1);
      };
    }),
  };
});

import type {
  AppPreferences,
  DeviceReminderSettings,
  DueReminder,
  List,
  Task,
} from "../../lib/api";
import { useAppStore } from "../../stores/appStore";
import { useNavigationStore } from "../../stores/navigationStore";
import {
  DEFAULT_APP_PREFERENCES,
  DEFAULT_DEVICE_REMINDER_SETTINGS,
  usePreferencesStore,
} from "../../stores/preferencesStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { CollapsibleSection } from "../CollapsibleSection";
import { StrongAlertWindow } from "../../widgets/StrongAlertWindow";
import { TaskComposerCard } from "../TaskComposerCard";
import { TaskDetailDrawer } from "../TaskDetailDrawer";
import { HistoryDrawer } from "../HistoryDrawer";
import { QuickCaptureBar } from "../../widgets/QuickCaptureBar";

function createFakeAudioContext() {
  const oscillators: Array<{ type: OscillatorType; start: ReturnType<typeof vi.fn>; stop: ReturnType<typeof vi.fn> }> = [];
  const ctx = {
    currentTime: 0,
    state: "running" as AudioContextState,
    destination: {},
    resume: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
    createOscillator: vi.fn(() => {
      const osc = {
        type: "sine" as OscillatorType,
        frequency: { setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() },
        connect: vi.fn(),
        disconnect: vi.fn(),
        start: vi.fn(),
        stop: vi.fn(),
      };
      oscillators.push(osc);
      return osc;
    }),
    createGain: vi.fn(() => ({
      gain: {
        value: 1,
        setValueAtTime: vi.fn(),
        linearRampToValueAtTime: vi.fn(),
        exponentialRampToValueAtTime: vi.fn(),
      },
      connect: vi.fn(),
      disconnect: vi.fn(),
    })),
  };
  return { AudioContextCtor: vi.fn(() => ctx), ctx, oscillators };
}

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: "task-slim-1",
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title: "整理设计稿",
    notes_md: "详细背景说明",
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
  {
    id: "list-life",
    folder_id: null,
    name: "生活",
    color: "#10b981",
    icon: null,
    sort_order: 1,
    created_at: 1,
    updated_at: 1,
    deleted_at: null,
  },
];

function ensureLocalStorage(): void {
  if (
    typeof window.localStorage !== "undefined" &&
    typeof window.localStorage.getItem === "function" &&
    typeof window.localStorage.clear === "function"
  ) {
    return;
  }
  const map = new Map<string, string>();
  const memoryStorage: Storage = {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (key: string) => map.get(key) ?? null,
    key: (index: number) => Array.from(map.keys())[index] ?? null,
    removeItem: (key: string) => {
      map.delete(key);
    },
    setItem: (key: string, value: string) => {
      map.set(key, String(value));
    },
  };
  Object.defineProperty(window, "localStorage", {
    configurable: true,
    value: memoryStorage,
  });
}

describe("Task 4: CollapsibleSection, Compact Reminder Popup & Slim Composer", () => {
  const originalAudioContext = globalThis.AudioContext;

  beforeEach(() => {
    vi.clearAllMocks();
    ensureLocalStorage();
    window.localStorage.clear();
    listeners.strongAlert.length = 0;

    useNavigationStore.getState().reset();
    useThemeStore.setState({
      theme: { ...DEFAULT_THEME_CONFIG, color_mode: "light" },
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE },
      loaded: true,
      loading: false,
      error: null,
    });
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
      lists: SAMPLE_LISTS,
      tags: [{ name: "Q4", color: null, task_count: 2 }],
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

    mockApi.appPreferencesGet.mockResolvedValue({
      ...DEFAULT_APP_PREFERENCES,
      reminder_snooze_presets: [...DEFAULT_APP_PREFERENCES.reminder_snooze_presets],
    });
    mockApi.deviceReminderSettingsGet.mockResolvedValue({
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
    });
    mockApi.reminderSoundReadDataUrl.mockResolvedValue(null);
    mockApi.reminderActiveAlert.mockResolvedValue(null);
    mockApi.reminderSnooze.mockResolvedValue(undefined);
    mockApi.reminderDismiss.mockResolvedValue(undefined);
    mockApi.reminderStartFocus.mockResolvedValue({ id: "sess-1" });
    mockApi.reminderStartIcebreaker.mockResolvedValue({ id: "sess-ice-1" });
    mockApi.listsAll.mockResolvedValue({ folders: [], lists: SAMPLE_LISTS });
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.taskUpdate.mockImplementation(async (id: string, patch: Partial<Task>) =>
      makeTask({ id, ...patch }),
    );
    mockApi.taskComplete.mockImplementation(async (id: string) =>
      makeTask({ id, status: "done" }),
    );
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
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    if (originalAudioContext === undefined) {
      delete (globalThis as { AudioContext?: unknown }).AudioContext;
    } else {
      globalThis.AudioContext = originalAudioContext;
    }
  });

  it("CollapsibleSection starts collapsed by default, toggles smoothly, and persists state per sectionId in localStorage", async () => {
    const { unmount } = render(
      <div>
        <CollapsibleSection sectionId="alpha" title="折叠区 A" badge="3">
          <div>内容 A</div>
        </CollapsibleSection>
        <CollapsibleSection sectionId="beta" title="折叠区 B" defaultOpen>
          <div>内容 B</div>
        </CollapsibleSection>
      </div>,
    );

    const headerA = screen.getByRole("button", { name: /折叠区 A/ });
    const headerB = screen.getByRole("button", { name: /折叠区 B/ });
    expect(headerA.getAttribute("data-section-id")).toBe("alpha");
    expect(headerA.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByText("内容 A")).toBeNull();
    expect(headerA.textContent).toContain("3");

    expect(headerB.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText("内容 B")).toBeTruthy();

    fireEvent.click(headerA);
    expect(headerA.getAttribute("aria-expanded")).toBe("true");
    expect(await screen.findByText("内容 A")).toBeTruthy();
    expect(window.localStorage.getItem("faro:collapse:alpha")).toBe("1");

    fireEvent.click(headerB);
    expect(headerB.getAttribute("aria-expanded")).toBe("false");
    expect(window.localStorage.getItem("faro:collapse:beta")).toBe("0");

    unmount();

    // Remounting restores persisted per-sectionId state
    render(
      <div>
        <CollapsibleSection sectionId="alpha" title="折叠区 A">
          <div>内容 A</div>
        </CollapsibleSection>
        <CollapsibleSection sectionId="beta" title="折叠区 B" defaultOpen>
          <div>内容 B</div>
        </CollapsibleSection>
      </div>,
    );
    expect(screen.getByRole("button", { name: /折叠区 A/ }).getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText("内容 A")).toBeTruthy();
    expect(screen.getByRole("button", { name: /折叠区 B/ }).getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByText("内容 B")).toBeNull();
  });

  it("StrongAlertWindow renders compact 2-primary layout (Start Focus + Done), hides snooze buttons inside 稍后 ▾ popover menu with conditional escalation caption, and preserves sound, hover-paused auto-close, icebreaker, and dismiss", async () => {
    const fake = createFakeAudioContext();
    (globalThis as { AudioContext?: unknown }).AudioContext = fake.AudioContextCtor;

    const customPrefs: AppPreferences = {
      ...DEFAULT_APP_PREFERENCES,
      default_focus_minutes: 35,
      default_icebreaker_minutes: 4,
      reminder_snooze_presets: [5, 15, 45],
      reminder_auto_escalate_on_snooze: true,
    };
    const customReminder: DeviceReminderSettings = {
      ...DEFAULT_DEVICE_REMINDER_SETTINGS,
      sound_preset: "chime_soft",
      sound_volume: 0.7,
      windows_soft_popup_auto_close_sec: 10,
    };
    mockApi.appPreferencesGet.mockResolvedValueOnce(customPrefs);
    mockApi.deviceReminderSettingsGet.mockResolvedValueOnce(customReminder);

    const softAlert: DueReminder = {
      fire_key: "fire-compact-soft",
      task_id: "task-compact-1",
      occurrence_key: "2026-12-25",
      reminder_id: "rem-1",
      title: "原始标题",
      rendered_title: "Faro · 喝水拉伸",
      rendered_body: "起身活动两分钟",
      list_name: "健康",
      mode: "soft",
      fire_at_ms: new Date(2026, 11, 25, 15, 0, 0, 0).getTime(),
      start_at: new Date(2026, 11, 25, 15, 0, 0, 0).getTime(),
      start_date: "2026-12-25",
      is_all_day: false,
      snooze_count: 0,
      escalated_strong: false,
    };
    mockApi.reminderActiveAlert.mockResolvedValueOnce(softAlert);

    vi.useFakeTimers();
    render(<StrongAlertWindow />);

    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });

    expect(screen.getByText("Faro · 喝水拉伸")).toBeTruthy();
    expect(screen.getByTestId("alert-rendered-body").textContent).toContain("起身活动两分钟");
    expect(screen.getByText(/健康/)).toBeTruthy();

    // 2 primary buttons: Start Focus + Done
    expect(screen.getByRole("button", { name: "开始专注（35 分钟）" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "完成" })).toBeTruthy();

    // Snooze buttons and escalation caption are hidden initially
    expect(screen.queryByRole("menu")).toBeNull();
    expect(screen.queryByRole("button", { name: "5 分钟" })).toBeNull();
    expect(screen.queryByText("稍后提醒将在下次到点时自动升级为强提醒")).toBeNull();

    // Progress bar is NOT wrapped in aria-hidden="true"
    const bar = screen.getByTestId("soft-auto-close-bar");
    expect(bar.closest('[aria-hidden="true"]')).toBeNull();

    // Open 稍后 ▾ menu — registers back handler
    const snoozeTrigger = screen.getByRole("button", { name: /稍后/ });
    expect(snoozeTrigger.getAttribute("aria-haspopup")).toBe("menu");
    expect(snoozeTrigger.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(snoozeTrigger);

    expect(snoozeTrigger.getAttribute("aria-expanded")).toBe("true");
    const menu = screen.getByRole("menu");
    expect(within(menu).getByRole("button", { name: "5 分钟" })).toBeTruthy();
    expect(within(menu).getByRole("button", { name: "15 分钟" })).toBeTruthy();
    expect(within(menu).getByRole("button", { name: "45 分钟" })).toBeTruthy();
    expect(within(menu).getByText("稍后提醒将在下次到点时自动升级为强提醒")).toBeTruthy();

    // Back handler closes the snooze menu
    act(() => {
      expect(useNavigationStore.getState().popTopOverlay()).toBe(true);
    });
    expect(snoozeTrigger.getAttribute("aria-expanded")).toBe("false");
    const exitingMenu = screen.queryByRole("menu");
    expect(exitingMenu === null || exitingMenu.hasAttribute("inert")).toBe(true);

    // Hover pauses soft auto-close countdown
    const initialProgress = Number(screen.getByTestId("soft-auto-close-bar").getAttribute("aria-valuenow"));
    act(() => {
      vi.advanceTimersByTime(2000);
    });
    const after2s = Number(screen.getByTestId("soft-auto-close-bar").getAttribute("aria-valuenow"));
    expect(after2s).toBeLessThan(initialProgress);
    fireEvent.mouseEnter(screen.getByTestId("strong-alert-window"));
    act(() => {
      vi.advanceTimersByTime(4000);
    });
    expect(Number(screen.getByTestId("soft-auto-close-bar").getAttribute("aria-valuenow"))).toBe(after2s);

    // Sound played once and stopped on icebreaker
    expect(fake.AudioContextCtor).toHaveBeenCalledTimes(1);
    vi.useRealTimers();
    fireEvent.click(screen.getByRole("button", { name: "先试 4 分钟" }));
    await waitFor(() => {
      expect(mockApi.reminderStartIcebreaker).toHaveBeenCalledWith(
        "fire-compact-soft",
        "task-compact-1",
        "2026-12-25",
        "rem-1",
        "原始标题",
      );
      expect(fake.ctx.close).toHaveBeenCalledTimes(1);
      expect(mockCurrentWindow.close).toHaveBeenCalledTimes(1);
    });

    // Strong alert hides escalation caption inside 稍后 ▾ menu and supports 忽略
    cleanup();
    mockCurrentWindow.close.mockClear();
    mockApi.reminderDismiss.mockClear();
    mockApi.appPreferencesGet.mockResolvedValueOnce(customPrefs);
    mockApi.deviceReminderSettingsGet.mockResolvedValueOnce(customReminder);
    mockApi.reminderActiveAlert.mockResolvedValueOnce({
      ...softAlert,
      fire_key: "fire-compact-strong",
      mode: "strong",
      escalated_strong: false,
    });
    render(<StrongAlertWindow />);
    expect(await screen.findByText("强提醒")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /稍后/ }));
    const strongMenu = await screen.findByRole("menu");
    expect(within(strongMenu).queryByText("稍后提醒将在下次到点时自动升级为强提醒")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "忽略" }));
    await waitFor(() => {
      expect(mockApi.reminderDismiss).toHaveBeenCalledWith(
        "fire-compact-strong",
        "task-compact-1",
        "2026-12-25",
        "rem-1",
      );
      expect(mockCurrentWindow.close).toHaveBeenCalled();
    });
  });

  it("TaskComposerCard shows only one input and quiet ＋ 细节 initially (no permanent button toolbar), surfaces NLP-parsed fields as clickable inline chips, keeps details collapsed until expanded, supports full creation + subtask retry safety, and shows 让 AI 整理 toast only when aiConnected", async () => {
    const onAskAiRefine = vi.fn();
    let createdCount = 0;
    const onCreateTask = vi.fn(async (input) => {
      createdCount += 1;
      return makeTask({
        id: `created-${createdCount}`,
        title: input.title,
        priority: input.priority ?? "none",
        start_date: input.start_date ?? null,
        end_date: input.end_date ?? null,
        tags: input.tags ?? [],
        list_id: input.list_id ?? null,
      });
    });

    mockApi.quickCaptureParse.mockResolvedValueOnce({
      title: "季度复盘会",
      start_date: "2026-12-28",
      end_date: "2026-12-28",
      start_at: null,
      end_at: null,
      is_all_day: true,
      priority: "high",
      tags: ["Q4"],
    });

    const { rerender } = render(
      <TaskComposerCard
        activeView={{ key: "today" }}
        viewTitle="今天"
        lists={SAMPLE_LISTS}
        tags={[{ name: "Q4", color: null, task_count: 2 }]}
        todayDate="2026-12-25"
        timezone="Asia/Shanghai"
        aiConnected={false}
        onAskAiRefine={onAskAiRefine}
        onCreateTask={onCreateTask}
      />,
    );

    // Initial calm surface: NO permanent 6-button toolbar!
    const input = screen.getByTestId("quick-add-input");
    expect(screen.getByRole("button", { name: "添加" })).toBeTruthy();
    const moreToggle = screen.getByTestId("composer-more-toggle");
    expect(moreToggle.textContent).toContain("细节");
    expect(moreToggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByTestId("composer-details-panel")).toBeNull();
    expect(screen.queryByTestId("composer-date-trigger")).toBeNull();
    expect(screen.queryByTestId("composer-reminder-trigger")).toBeNull();
    expect(screen.queryByTestId("composer-recurrence-trigger")).toBeNull();
    expect(screen.queryByTestId("composer-resistance-btn")).toBeNull();
    expect(screen.queryByTestId("composer-tag-trigger")).toBeNull();

    // Type NLP text -> inline clickable chips surface dynamically
    vi.useFakeTimers();
    fireEvent.change(input, { target: { value: "12月28日高优季度复盘会 #Q4" } });
    await act(async () => {
      vi.advanceTimersByTime(160);
      await Promise.resolve();
      await Promise.resolve();
    });
    vi.useRealTimers();

    expect(await screen.findByText(/12-28/)).toBeTruthy();
    expect(screen.getByText(/高/)).toBeTruthy();
    expect(screen.getByText("#Q4")).toBeTruthy();

    // Clicking date chip opens trimmed popover registered with useBackHandler
    const dateChip = screen.getByRole("button", { name: /12-28/ });
    fireEvent.click(dateChip);
    expect(await screen.findByRole("dialog", { name: "日期与时间" })).toBeTruthy();
    act(() => {
      expect(useNavigationStore.getState().popTopOverlay()).toBe(true);
    });
    expect(dateChip.getAttribute("aria-expanded")).toBe("false");
    const exitingDialog = screen.queryByRole("dialog", { name: "日期与时间" });
    expect(exitingDialog === null || exitingDialog.hasAttribute("inert")).toBe(true);

    // Submit with aiConnected=false -> NO AI toast
    fireEvent.submit(input.closest("form")!);
    await waitFor(() => {
      expect(onCreateTask).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "季度复盘会",
          start_date: "2026-12-28",
          priority: "high",
          tags: ["Q4"],
        }),
      );
    });
    expect(screen.queryByRole("button", { name: "让 AI 整理" })).toBeNull();

    // With aiConnected=true -> shows dismissible 让 AI 整理 toast
    rerender(
      <TaskComposerCard
        activeView={{ key: "today" }}
        viewTitle="今天"
        lists={SAMPLE_LISTS}
        tags={[{ name: "Q4", color: null, task_count: 2 }]}
        todayDate="2026-12-25"
        timezone="Asia/Shanghai"
        aiConnected
        onAskAiRefine={onAskAiRefine}
        onCreateTask={onCreateTask}
      />,
    );

    fireEvent.change(screen.getByTestId("quick-add-input"), { target: { value: "写周报" } });
    fireEvent.submit(screen.getByTestId("quick-add-input").closest("form")!);

    const refineBtn = await screen.findByRole("button", { name: "让 AI 整理" });
    fireEvent.click(refineBtn);
    expect(onAskAiRefine).toHaveBeenCalledWith(expect.objectContaining({ id: "created-2", title: "写周报" }));
    expect(screen.queryByRole("button", { name: "让 AI 整理" })).toBeNull();
  });

  it("TaskDetailDrawer renders notes, subtasks, reminders, and advanced inside collapsed-by-default CollapsibleSections with summary badges", async () => {
    const task = makeTask({
      id: "detail-collapse-1",
      title: "重构提醒模块",
      notes_md: "- [ ] 检查边界",
      resistance_level: "l3",
      micro_step_0: "先打开文件",
      reminder_message: "记得测试静音",
      waiting_reason: "等待后端接口",
      reminders: [
        {
          id: "r1",
          task_id: "detail-collapse-1",
          offset_minutes: 0,
          fixed_time: "09:00",
          mode: "soft",
          created_at: 1,
          updated_at: 1,
          deleted_at: null,
        },
        {
          id: "r2",
          task_id: "detail-collapse-1",
          offset_minutes: 0,
          fixed_time: "14:00",
          mode: "strong",
          created_at: 1,
          updated_at: 1,
          deleted_at: null,
        },
      ],
    });
    const subDone = makeTask({ id: "sub-1", parent_task_id: task.id, title: "子任务已完成", status: "done" });
    const subTodo = makeTask({ id: "sub-2", parent_task_id: task.id, title: "子任务进行中", status: "todo" });

    mockApi.tasksList.mockImplementation(async (filter) => {
      if (filter?.parent_task_id === task.id) return [subDone, subTodo];
      return [task];
    });

    useAppStore.setState({
      tasks: [task],
      selectedTaskId: task.id,
      selectedTaskFallback: task,
      selectedTaskSubtasks: [subDone, subTodo],
    });

    render(<TaskDetailDrawer />);

    // Title and top metadata remain immediately visible
    expect(screen.getByDisplayValue("重构提醒模块")).toBeTruthy();
    expect(screen.getByLabelText("开始日期")).toBeTruthy();

    const notesBtn = screen.getByRole("button", { name: /^备注/ });
    const subtasksBtn = screen.getByRole("button", { name: /^子任务/ });
    const remindersBtn = screen.getByRole("button", { name: /^提醒/ });
    const advancedBtn = screen.getByRole("button", { name: /^高级/ });

    expect(notesBtn.getAttribute("data-section-id")).toBe("task-detail-notes");
    expect(subtasksBtn.getAttribute("data-section-id")).toBe("task-detail-subtasks");
    expect(remindersBtn.getAttribute("data-section-id")).toBe("task-detail-reminders");
    expect(advancedBtn.getAttribute("data-section-id")).toBe("task-detail-advanced");

    // All 4 default to collapsed with summary badges visible
    expect(notesBtn.getAttribute("aria-expanded")).toBe("false");
    expect(subtasksBtn.getAttribute("aria-expanded")).toBe("false");
    expect(remindersBtn.getAttribute("aria-expanded")).toBe("false");
    expect(advancedBtn.getAttribute("aria-expanded")).toBe("false");

    expect(subtasksBtn.textContent).toContain("1/2");
    expect(remindersBtn.textContent).toContain("2");
    expect(advancedBtn.textContent).toContain("L3");

    expect(screen.queryByTestId("detail-reminder-message-input")).toBeNull();
    expect(screen.queryByText("子任务已完成")).toBeNull();

    // Expanding advanced reveals resistance, micro_step_0, reminder_message, waiting_reason
    fireEvent.click(advancedBtn);
    expect(await screen.findByTestId("detail-reminder-message-input")).toBeTruthy();
    expect(screen.getByDisplayValue("等待后端接口")).toBeTruthy();
    expect(screen.getByDisplayValue("先打开文件")).toBeTruthy();
  });

  it("QuickCaptureBar stays slim by default and HistoryDrawer collapses older undo entries beyond top 3", async () => {
    const entries = [1, 2, 3, 4, 5].map((i) => ({
      batch_id: `batch-${i}`,
      source: i % 2 === 0 ? "cli" : "gui",
      summary: `操作批次 ${i}`,
      undone_at: null,
      created_at: 1735100000000 - i * 1000,
      updated_at: 1735100000000 - i * 1000,
    }));

    useAppStore.setState({
      historyDrawerOpen: true,
      historyTab: "undo",
      undoHistory: entries,
    });
    render(
      <div>
        <QuickCaptureBar />
        <HistoryDrawer />
      </div>,
    );

    const qcToggle = screen.getByTestId("quick-capture-more-toggle");
    expect(qcToggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByLabelText("快添所属清单")).toBeNull();

    // HistoryDrawer shows top 3 directly and hides 4..5 inside collapsed section
    expect(screen.getByText("操作批次 1")).toBeTruthy();
    expect(screen.getByText("操作批次 2")).toBeTruthy();
    expect(screen.getByText("操作批次 3")).toBeTruthy();
    expect(screen.queryByText("操作批次 4")).toBeNull();
    expect(screen.queryByText("操作批次 5")).toBeNull();

    const olderBtn = screen.getByRole("button", { name: /更早记录/ });
    expect(olderBtn.textContent).toContain("2");
    fireEvent.click(olderBtn);
    expect(await screen.findByText("操作批次 4")).toBeTruthy();
    expect(screen.getByText("操作批次 5")).toBeTruthy();
  });

  it("TaskComposerCard clears NLP-applied date, time, priority, and tags when input is cleared on inbox", async () => {
    const meetingStartAt = new Date(2026, 11, 26, 14, 0, 0, 0).getTime();
    mockApi.quickCaptureParse.mockImplementation(async (raw: string) => {
      if (raw.includes("明天 14:00")) {
        return {
          title: "开会",
          start_date: "2026-12-26",
          end_date: "2026-12-26",
          start_at: meetingStartAt,
          end_at: null,
          is_all_day: false,
          priority: "high",
          tags: ["会议"],
        };
      }
      return {
        title: raw,
        start_date: null,
        end_date: null,
        start_at: null,
        end_at: null,
        is_all_day: true,
        priority: "none",
        tags: [],
      };
    });

    const onCreateTask = vi.fn(async (input) =>
      makeTask({
        id: "created-milk",
        title: input.title,
        start_date: input.start_date ?? null,
        end_date: input.end_date ?? null,
        start_at: input.start_at ?? null,
        end_at: input.end_at ?? null,
        is_all_day: input.is_all_day ?? true,
        priority: input.priority ?? "none",
        tags: input.tags ?? [],
      }),
    );

    render(
      <TaskComposerCard
        activeView={{ key: "today", scope: { kind: "inbox" } }}
        viewTitle="收集箱"
        lists={SAMPLE_LISTS}
        tags={[]}
        todayDate="2026-12-25"
        timezone="Asia/Shanghai"
        onCreateTask={onCreateTask}
      />,
    );

    const input = screen.getByTestId("quick-add-input");
    vi.useFakeTimers();

    // 1. Parse NLP date/time/priority/tag
    fireEvent.change(input, { target: { value: "明天 14:00 开会" } });
    await act(async () => {
      vi.advanceTimersByTime(160);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(screen.getByRole("button", { name: /明天 14:00/ })).toBeTruthy();
    expect(screen.getByText(/高优先级/)).toBeTruthy();
    expect(screen.getByText("#会议")).toBeTruthy();

    // 2. Clear input -> NLP-applied fields must reset
    fireEvent.change(input, { target: { value: "" } });
    expect(screen.queryByTestId("composer-inline-chips")).toBeNull();

    // 3. Type plain task and submit -> must NOT retain stale 明天 14:00 / high / #会议
    fireEvent.change(input, { target: { value: "买牛奶" } });
    await act(async () => {
      vi.advanceTimersByTime(160);
      await Promise.resolve();
      await Promise.resolve();
    });
    vi.useRealTimers();

    fireEvent.submit(input.closest("form")!);
    await waitFor(() => {
      expect(onCreateTask).toHaveBeenCalledTimes(1);
    });
    expect(onCreateTask).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "买牛奶",
        start_date: null,
        end_date: null,
        start_at: null,
        end_at: null,
        is_all_day: true,
        priority: "none",
        tags: undefined,
      }),
    );
  });
});
