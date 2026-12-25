import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

const mockApi = vi.hoisted(() => ({
  tasksList: vi.fn(),
  taskGet: vi.fn(),
  taskComplete: vi.fn(),
  taskUpdate: vi.fn(),
  occurrenceComplete: vi.fn(),
  calendarRange: vi.fn(),
  habitsStatus: vi.fn(),
  habitCheckin: vi.fn(),
  quickCaptureParse: vi.fn(),
  quickCaptureSubmit: vi.fn(),
  focusStart: vi.fn(),
  focusSwitchMode: vi.fn(),
  focusFinish: vi.fn(),
  focusRuntimeGet: vi.fn(),
  focusRuntimeSync: vi.fn(),
  widgetSetLocked: vi.fn(),
  widgetSaveGeometry: vi.fn(),
  reminderActiveAlert: vi.fn(),
  reminderSnooze: vi.fn(),
  reminderDismiss: vi.fn(),
  themeGet: vi.fn(),
  localAppearanceGet: vi.fn(),
}));

const mockWindow = vi.hoisted(() => ({
  close: vi.fn(async () => {}),
  hide: vi.fn(async () => {}),
  outerPosition: vi.fn(async () => ({ x: 400, y: 200 })),
  innerSize: vi.fn(async () => ({ width: 680, height: 960 })),
  scaleFactor: vi.fn(async () => 2),
  onMoved: vi.fn(async () => () => {}),
  onResized: vi.fn(async () => () => {}),
}));

const listeners = vi.hoisted(() => ({
  dataChanged: [] as Array<() => void>,
  focusSync: [] as Array<(snapshot: unknown) => void>,
  strongAlert: [] as Array<(reminder: unknown) => void>,
  widgetStyleChanged: [] as Array<(kind: string) => void>,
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
    onDataChanged: vi.fn(async (cb: () => void) => {
      listeners.dataChanged.push(cb);
      return () => {
        const idx = listeners.dataChanged.indexOf(cb);
        if (idx >= 0) listeners.dataChanged.splice(idx, 1);
      };
    }),
    onFocusSync: vi.fn(async (cb: (snapshot: unknown) => void) => {
      listeners.focusSync.push(cb);
      return () => {
        const idx = listeners.focusSync.indexOf(cb);
        if (idx >= 0) listeners.focusSync.splice(idx, 1);
      };
    }),
    onStrongAlert: vi.fn(async (cb: (reminder: unknown) => void) => {
      listeners.strongAlert.push(cb);
      return () => {
        const idx = listeners.strongAlert.indexOf(cb);
        if (idx >= 0) listeners.strongAlert.splice(idx, 1);
      };
    }),
    onWidgetStyleChanged: vi.fn(async (cb: (kind: string) => void) => {
      listeners.widgetStyleChanged.push(cb);
      return () => {
        const idx = listeners.widgetStyleChanged.indexOf(cb);
        if (idx >= 0) listeners.widgetStyleChanged.splice(idx, 1);
      };
    }),
  };
});

import type {
  DueReminder,
  FocusRuntimeSnapshot,
  FocusSession,
  HabitStatusItem,
  QuickCaptureDraft,
  Task,
} from "../../lib/api";
import { getLocalDateString } from "../../stores/appStore";
import { useFocusStore } from "../../stores/focusStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { CalendarWidget } from "../CalendarWidget";
import { HabitsWidget } from "../HabitsWidget";
import { PomodoroCapsule } from "../PomodoroCapsule";
import { QuickCaptureBar } from "../QuickCaptureBar";
import { StrongAlertWindow } from "../StrongAlertWindow";
import { TodayWidget } from "../TodayWidget";
import { persistWidgetGeometry, WidgetShell } from "../WidgetShell";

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

function makeHabitStatus(
  id: string,
  name: string,
  section: HabitStatusItem["habit"]["section"],
  overrides: Partial<HabitStatusItem> = {},
): HabitStatusItem {
  return {
    habit: {
      id,
      name,
      section,
      frequency: "daily",
      target_count: 1,
      color: "#10b981",
      icon: null,
      reminder_time: null,
      sort_order: 0,
      is_archived: false,
      created_at: 1735000000000,
      updated_at: 1735000000000,
      deleted_at: null,
    },
    today_count: 0,
    completed: false,
    current_streak: 4,
    ...overrides,
  };
}

function makeAlert(overrides: Partial<DueReminder> = {}): DueReminder {
  return {
    fire_key: "fire-1",
    task_id: "task-alert-1",
    occurrence_key: "2026-12-25",
    reminder_id: "rem-1",
    title: "提交季度总结报告",
    mode: "strong",
    fire_at_ms: 1766678400000,
    start_at: 1766678400000,
    start_date: "2026-12-25",
    is_all_day: false,
    ...overrides,
  };
}

describe("Task 7: Desktop Widgets, Floating Capsule, Quick-Capture & Strong Alert", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    listeners.dataChanged.length = 0;
    listeners.focusSync.length = 0;
    listeners.strongAlert.length = 0;
    listeners.widgetStyleChanged.length = 0;

    useFocusStore.getState().reset();
    useThemeStore.setState({
      theme: { ...DEFAULT_THEME_CONFIG, color_mode: "light" },
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE, widget_styles: {} },
      loaded: true,
      loading: false,
      error: null,
    });

    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.taskComplete.mockImplementation(async (id: string) =>
      makeTask(id, "Done", { status: "done" }),
    );
    mockApi.taskUpdate.mockImplementation(async (id: string) => makeTask(id, "Updated"));
    mockApi.occurrenceComplete.mockResolvedValue({
      task_id: "t-rec",
      occurrence_key: "2026-12-25",
      status: "done",
      completed_at: Date.now(),
      already_completed: false,
      next_start_date: "2026-12-26",
      next_start_at: null,
      next_end_at: null,
    });
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [],
      all_day_items: [],
      focus_sessions: [],
      habit_strips: {},
    });
    mockApi.habitsStatus.mockResolvedValue([]);
    mockApi.habitCheckin.mockImplementation(async (id: string) =>
      makeHabitStatus(id, "晨间喝水", "morning", { today_count: 1, completed: true }),
    );
    mockApi.quickCaptureParse.mockResolvedValue({
      title: "开会",
      start_date: "2026-12-26",
      end_date: "2026-12-26",
      start_at: null,
      end_at: null,
      is_all_day: true,
      priority: "none",
      tags: [],
    } satisfies QuickCaptureDraft);
    mockApi.quickCaptureSubmit.mockResolvedValue(makeTask("new-1", "新任务"));
    mockApi.focusRuntimeGet.mockResolvedValue({
      active_session_id: null,
      task_id: null,
      title: "",
      mode: "countdown",
      phase: "focus",
      target_minutes: 25,
      started_at_ms: null,
      is_running: false,
      updated_at_ms: 0,
    } satisfies FocusRuntimeSnapshot);
    mockApi.focusRuntimeSync.mockResolvedValue(undefined);
    mockApi.focusStart.mockResolvedValue({
      id: "sess-1",
      task_id: "task-1",
      title: "深度写作",
      mode: "countdown",
      started_at: Date.now(),
      ended_at: null,
      duration_sec: null,
      note: null,
      created_at: Date.now(),
      updated_at: Date.now(),
      deleted_at: null,
    } satisfies FocusSession);
    mockApi.focusSwitchMode.mockImplementation(async (id: string, mode: "countdown" | "countup") => ({
      id,
      task_id: "task-1",
      title: "深度写作",
      mode,
      started_at: Date.now() - 120_000,
      ended_at: null,
      duration_sec: null,
      note: null,
      created_at: Date.now() - 120_000,
      updated_at: Date.now(),
      deleted_at: null,
    }));
    mockApi.focusFinish.mockResolvedValue({
      id: "sess-1",
      task_id: "task-1",
      title: "深度写作",
      mode: "countup",
      started_at: Date.now() - 120_000,
      ended_at: Date.now(),
      duration_sec: 120,
      note: null,
      created_at: Date.now() - 120_000,
      updated_at: Date.now(),
      deleted_at: null,
    } satisfies FocusSession);
    mockApi.widgetSetLocked.mockImplementation(async (kind: string, locked: boolean) => ({
      kind,
      label: `widget-${kind}`,
      title: kind,
      open: true,
      locked,
      opacity: 0.9,
      blur_px: 12,
      x: 100,
      y: 100,
      width: 340,
      height: 480,
    }));
    mockApi.widgetSaveGeometry.mockResolvedValue(undefined);
    mockApi.reminderActiveAlert.mockResolvedValue(null);
    mockApi.reminderSnooze.mockResolvedValue(undefined);
    mockApi.reminderDismiss.mockResolvedValue(undefined);
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG, color_mode: "light" });
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("TodayWidget renders today tasks, checks off directly, and quick-adds via Chinese NLP", async () => {
    const task1 = makeTask("t-1", "撰写周报", { priority: "high" });
    const task2 = makeTask("t-2", "整理收件箱", { priority: "low" });
    mockApi.tasksList
      .mockResolvedValueOnce([task1, task2])
      .mockResolvedValueOnce([task2])
      .mockResolvedValueOnce([task2, makeTask("t-3", "团队周会")]);

    render(<TodayWidget />);

    expect(await screen.findByText("撰写周报")).toBeTruthy();
    expect(screen.getByText("整理收件箱")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "完成 撰写周报" }));
    await waitFor(() => {
      expect(mockApi.taskComplete).toHaveBeenCalledWith("t-1");
    });

    const input = screen.getByPlaceholderText(/快速添加/);
    fireEvent.change(input, { target: { value: "明天下午3点团队周会 高 #工作" } });
    fireEvent.submit(input.closest("form")!);

    await waitFor(() => {
      expect(mockApi.quickCaptureSubmit).toHaveBeenCalledWith(
        "明天下午3点团队周会 高 #工作",
        null,
        expect.any(String),
      );
    });
    expect(await screen.findByText("团队周会")).toBeTruthy();
  });

  it("QuickCaptureBar live-parses Chinese phrase into preview chips and submits on Enter", async () => {
    const startAt = new Date(2026, 11, 26, 15, 0, 0, 0).getTime();
    const endAt = new Date(2026, 11, 26, 16, 0, 0, 0).getTime();
    mockApi.quickCaptureParse.mockResolvedValueOnce({
      title: "产品评审",
      start_date: "2026-12-26",
      end_date: "2026-12-26",
      start_at: startAt,
      end_at: endAt,
      is_all_day: false,
      priority: "high",
      tags: ["产品", "Q4"],
    } satisfies QuickCaptureDraft);

    render(<QuickCaptureBar />);

    const input = screen.getByRole("textbox", { name: "快速添加任务" });
    fireEvent.change(input, { target: { value: "明天下午3点-4点产品评审 高 #产品 #Q4" } });

    await waitFor(
      () => {
        expect(mockApi.quickCaptureParse).toHaveBeenCalledWith(
          "明天下午3点-4点产品评审 高 #产品 #Q4",
          expect.any(String),
        );
      },
      { timeout: 1000 },
    );

    expect(await screen.findByText(/2026-12-26/)).toBeTruthy();
    expect(screen.getByText(/15:00.*16:00/)).toBeTruthy();
    expect(screen.getByText("高优先级")).toBeTruthy();
    expect(screen.getByText("#产品")).toBeTruthy();
    expect(screen.getByText("#Q4")).toBeTruthy();

    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(mockApi.quickCaptureSubmit).toHaveBeenCalledWith(
        "明天下午3点-4点产品评审 高 #产品 #Q4",
        null,
        expect.any(String),
      );
      expect(mockWindow.hide).toHaveBeenCalled();
    });

    mockWindow.hide.mockClear();
    fireEvent.keyDown(input, { key: "Escape" });
    await waitFor(() => {
      expect(mockWindow.hide).toHaveBeenCalledTimes(1);
    });
  });

  it("PomodoroCapsule mirrors running focus state, switches countdown/countup mode, and finishes session", async () => {
    const startedAtMs = Date.now() - 125_000;
    const remoteRunning: FocusRuntimeSnapshot = {
      active_session_id: "sess-1",
      task_id: "task-1",
      title: "深度写作",
      mode: "countdown",
      phase: "focus",
      target_minutes: 25,
      started_at_ms: startedAtMs,
      is_running: true,
      updated_at_ms: startedAtMs + 500,
    };
    mockApi.focusRuntimeGet.mockResolvedValueOnce(remoteRunning);

    render(<PomodoroCapsule />);

    expect(await screen.findByText("深度写作")).toBeTruthy();
    // Receiving initial remote snapshot must NOT echo back focusRuntimeSync
    expect(mockApi.focusRuntimeSync).not.toHaveBeenCalled();

    // Switch mode from countdown to countup (心流)
    fireEvent.click(screen.getByRole("button", { name: /心流/ }));
    await waitFor(() => {
      expect(mockApi.focusSwitchMode).toHaveBeenCalledWith("sess-1", "countup");
      expect(mockApi.focusRuntimeSync).toHaveBeenCalledWith(
        expect.objectContaining({
          active_session_id: "sess-1",
          mode: "countup",
          is_running: true,
        }),
      );
    });

    // Receiving a newer remote sync event must update UI without echoing back
    mockApi.focusRuntimeSync.mockClear();
    await act(async () => {
      for (const cb of listeners.focusSync) {
        cb({
          ...remoteRunning,
          title: "远端同步任务",
          mode: "countup",
          updated_at_ms: Date.now() + 50_000,
        });
      }
    });
    expect(await screen.findByText("远端同步任务")).toBeTruthy();
    expect(mockApi.focusRuntimeSync).not.toHaveBeenCalled();

    // Finish session
    fireEvent.click(screen.getByRole("button", { name: "完成" }));
    await waitFor(() => {
      expect(mockApi.focusFinish).toHaveBeenCalledWith(
        "sess-1",
        expect.any(Number),
        60,
        null,
      );
      expect(mockApi.focusRuntimeSync).toHaveBeenCalledWith(
        expect.objectContaining({
          active_session_id: null,
          is_running: false,
        }),
      );
    });
  });

  it("StrongAlertWindow displays reminder details and triggers complete, snooze 10m, and dismiss actions", async () => {
    const alert = makeAlert();
    mockApi.reminderActiveAlert.mockResolvedValueOnce(alert);

    const { unmount } = render(<StrongAlertWindow />);

    expect(await screen.findByText("提交季度总结报告")).toBeTruthy();
    expect(screen.getByText(/强提醒/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "推迟 10 分钟" }));
    await waitFor(() => {
      expect(mockApi.reminderSnooze).toHaveBeenCalledWith(
        "fire-1",
        "task-alert-1",
        "2026-12-25",
        "rem-1",
        10,
      );
      expect(mockWindow.close).toHaveBeenCalled();
    });
    unmount();

    // Re-render and test Complete action hydrated via live onStrongAlert event
    mockWindow.close.mockClear();
    mockApi.reminderDismiss.mockClear();
    mockApi.reminderActiveAlert.mockResolvedValueOnce(null);
    mockApi.taskGet.mockResolvedValueOnce(makeTask("task-2", "站会提醒"));
    const view2 = render(<StrongAlertWindow />);
    await act(async () => {
      for (const cb of listeners.strongAlert) {
        cb(makeAlert({ fire_key: "fire-2", task_id: "task-2", title: "站会提醒" }));
      }
    });
    expect(await screen.findByText("站会提醒")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "完成任务" }));
    await waitFor(() => {
      expect(mockApi.taskComplete).toHaveBeenCalledWith("task-2");
      expect(mockApi.reminderDismiss).toHaveBeenCalledWith(
        "fire-2",
        "task-2",
        "2026-12-25",
        "rem-1",
      );
      expect(mockWindow.close).toHaveBeenCalled();
    });
    view2.unmount();

    // Re-render and test Dismiss action
    mockWindow.close.mockClear();
    mockApi.reminderDismiss.mockClear();
    mockApi.reminderActiveAlert.mockResolvedValueOnce(
      makeAlert({ fire_key: "fire-3", task_id: "task-3", title: "喝水提醒" }),
    );
    render(<StrongAlertWindow />);
    expect(await screen.findByText("喝水提醒")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "关闭提醒" }));
    await waitFor(() => {
      expect(mockApi.reminderDismiss).toHaveBeenCalledWith(
        "fire-3",
        "task-3",
        "2026-12-25",
        "rem-1",
      );
      expect(mockWindow.close).toHaveBeenCalled();
    });
  });

  it("WidgetShell divides physical outerPosition and innerSize by scaleFactor before saving geometry", async () => {
    mockWindow.outerPosition.mockResolvedValueOnce({ x: 300, y: 150 });
    mockWindow.innerSize.mockResolvedValueOnce({ width: 510, height: 720 });
    mockWindow.scaleFactor.mockResolvedValueOnce(1.5);

    await persistWidgetGeometry("today");

    expect(mockApi.widgetSaveGeometry).toHaveBeenCalledWith("today", 200, 100, 340, 480);

    // Guards against invalid/zero scale or tiny minimized dimensions
    mockApi.widgetSaveGeometry.mockClear();
    mockWindow.outerPosition.mockResolvedValueOnce({ x: 0, y: 0 });
    mockWindow.innerSize.mockResolvedValueOnce({ width: 80, height: 40 });
    mockWindow.scaleFactor.mockResolvedValueOnce(1);
    await persistWidgetGeometry("today");
    expect(mockApi.widgetSaveGeometry).not.toHaveBeenCalled();

    render(
      <WidgetShell kind="today" title="今日待办">
        <div>内容</div>
      </WidgetShell>,
    );
    fireEvent.click(screen.getByRole("button", { name: "锁定到桌面" }));
    await waitFor(() => {
      expect(mockApi.widgetSetLocked).toHaveBeenCalledWith("today", true);
    });
  });

  it("CalendarWidget toggles between month grid and week strip", async () => {
    mockApi.tasksList.mockResolvedValue([makeTask("c-1", "年度复盘")]);
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [],
      all_day_items: [
        {
          task_id: "c-1",
          occurrence_key: "2026-12-25",
          start_date: "2026-12-25",
          start_at: null,
          end_at: null,
          status: "todo",
          is_virtual: false,
        },
      ],
      focus_sessions: [],
      habit_strips: {},
    });

    render(<CalendarWidget />);
    expect(await screen.findByTestId("widget-calendar-month")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "周" }));
    expect(await screen.findByTestId("widget-calendar-week")).toBeTruthy();
  });

  it("HabitsWidget renders progress ring and checks in habits", async () => {
    mockApi.habitsStatus.mockResolvedValue([
      makeHabitStatus("h-1", "晨间喝水", "morning", { today_count: 0, completed: false }),
      makeHabitStatus("h-2", "晚间阅读", "evening", { today_count: 1, completed: true }),
    ]);

    render(<HabitsWidget />);
    expect(await screen.findByText("晨间喝水")).toBeTruthy();
    expect(screen.getByText("1 / 2")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /晨间喝水/ }));
    await waitFor(() => {
      expect(mockApi.habitCheckin).toHaveBeenCalledWith("h-1", expect.any(String), 1);
    });
  });

  it("TodayWidget marks only past multi-day tasks overdue and sorts mixed timed/untimed tasks deterministically", async () => {
    const today = getLocalDateString();
    const shiftDate = (days: number) => {
      const [y, m, d] = today.split("-").map(Number);
      const dt = new Date(y, m - 1, d + days);
      return `${dt.getFullYear()}-${String(dt.getMonth() + 1).padStart(2, "0")}-${String(dt.getDate()).padStart(2, "0")}`;
    };

    const ongoingMulti = makeTask("ongoing-multi", "进行中跨天任务", {
      priority: "medium",
      start_date: shiftDate(-2),
      end_date: shiftDate(2),
      start_at: null,
      sort_order: 1,
    });
    const pastMulti = makeTask("past-multi", "过期跨天任务", {
      priority: "low",
      start_date: shiftDate(-5),
      end_date: shiftDate(-1),
      start_at: null,
      sort_order: 2,
    });
    const lateTimed = makeTask("timed-late", "晚间评审", {
      priority: "medium",
      start_date: today,
      end_date: today,
      start_at: new Date(2026, 11, 25, 16, 0, 0).getTime(),
      sort_order: 0,
    });
    const earlyTimed = makeTask("timed-early", "晨间对齐", {
      priority: "medium",
      start_date: today,
      end_date: today,
      start_at: new Date(2026, 11, 25, 9, 0, 0).getTime(),
      sort_order: 3,
    });

    mockApi.tasksList.mockResolvedValueOnce([ongoingMulti, lateTimed, pastMulti, earlyTimed]);
    render(<TodayWidget />);

    await screen.findByText("进行中跨天任务");
    const rows = screen.getAllByTestId(/^today-widget-row-/);
    expect(rows.map((el) => el.getAttribute("data-testid"))).toEqual([
      "today-widget-row-past-multi",
      "today-widget-row-timed-early",
      "today-widget-row-timed-late",
      "today-widget-row-ongoing-multi",
    ]);

    expect(rows[0].textContent).toContain(`逾期 · ${shiftDate(-1)}`);
    expect(rows[3].textContent).not.toContain("逾期");
  });

  it("PomodoroCapsule syncs remotely started 15-min long break kind and target duration", async () => {
    const startedAtMs = Date.now() - 60_000;
    mockApi.focusRuntimeGet.mockResolvedValueOnce({
      active_session_id: null,
      task_id: null,
      title: "",
      mode: "countdown",
      phase: "break",
      target_minutes: 25,
      started_at_ms: startedAtMs,
      is_running: true,
      updated_at_ms: startedAtMs + 200,
      break_kind: "long",
      break_target_minutes: 15,
    } satisfies FocusRuntimeSnapshot);

    render(<PomodoroCapsule />);

    expect(await screen.findByText("休息中")).toBeTruthy();
    expect(useFocusStore.getState().activeBreakKind).toBe("long");
    expect(useFocusStore.getState().breakTargetMinutes).toBe(15);
    const clockText = screen.getByTestId("capsule-clock").textContent ?? "";
    expect(clockText).toMatch(/^1[34]:[0-5]\d$/);
  });

  it("StrongAlertWindow surfaces taskGet errors instead of calling taskComplete", async () => {
    mockApi.reminderActiveAlert.mockResolvedValueOnce(
      makeAlert({ fire_key: "fire-err", task_id: "task-err", title: "重复任务提醒" }),
    );
    mockApi.taskGet.mockRejectedValueOnce(new Error("数据库读取失败"));

    render(<StrongAlertWindow />);
    expect(await screen.findByText("重复任务提醒")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "完成任务" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("数据库读取失败");
    expect(mockApi.taskComplete).not.toHaveBeenCalled();
    expect(mockApi.occurrenceComplete).not.toHaveBeenCalled();
    expect(mockWindow.close).not.toHaveBeenCalled();
  });
});
