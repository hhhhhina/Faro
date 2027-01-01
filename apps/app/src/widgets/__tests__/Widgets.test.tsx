import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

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
  reminderStartFocus: vi.fn(),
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
  setPosition: vi.fn(async () => {}),
  onMoved: vi.fn(async () => () => {}),
  onResized: vi.fn(async () => () => {}),
}));

const listeners = vi.hoisted(() => ({
  dataChanged: [] as Array<() => void>,
  focusSync: [] as Array<(snapshot: unknown) => void>,
  strongAlert: [] as Array<(reminder: unknown) => void>,
  widgetStyleChanged: [] as Array<(kind: string) => void>,
}));

const mockCurrentMonitor = vi.hoisted(() => vi.fn(async (): Promise<unknown> => null));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => mockWindow,
  currentMonitor: mockCurrentMonitor,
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
import { useFocusStore } from "../../stores/focusStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { PomodoroCapsule } from "../PomodoroCapsule";
import { QuickCaptureBar } from "../QuickCaptureBar";
import { StrongAlertWindow } from "../StrongAlertWindow";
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
    snooze_count: 0,
    escalated_strong: false,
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
    mockApi.reminderStartFocus.mockResolvedValue({
      id: "sess-alert-1",
      task_id: "task-alert-1",
      title: "提交季度总结报告",
      mode: "countdown",
      started_at: Date.now(),
      ended_at: null,
      duration_sec: null,
      note: null,
      created_at: Date.now(),
      updated_at: Date.now(),
      deleted_at: null,
    } satisfies FocusSession);
    mockApi.reminderSnooze.mockResolvedValue(undefined);
    mockApi.reminderDismiss.mockResolvedValue(undefined);
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG, color_mode: "light" });
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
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

    await waitFor(() => {
      expect(screen.getByTestId("pomodoro-capsule").getAttribute("aria-label")).toContain("深度写作");
    });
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
    await waitFor(() => {
      expect(screen.getByTestId("pomodoro-capsule").getAttribute("aria-label")).toContain("远端同步任务");
    });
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

  it("StrongAlertWindow supports Soft single chime, escalated Strong badge, startFocus, 10/20/30/60m snooze presets, complete, and dismiss", async () => {
    const setIntervalSpy = vi.spyOn(window, "setInterval");
    const oscStarts: number[] = [];
    const origAudio = (window as unknown as { AudioContext?: unknown }).AudioContext;
    class MockAudioContext {
      state = "running";
      currentTime = 0;
      destination = {};
      resume = vi.fn(async () => {});
      close = vi.fn(async () => {});
      createGain = () => ({
        gain: {
          setValueAtTime: vi.fn(),
          linearRampToValueAtTime: vi.fn(),
          exponentialRampToValueAtTime: vi.fn(),
        },
        connect: vi.fn(),
        disconnect: vi.fn(),
      });
      createOscillator = () => ({
        type: "sine",
        frequency: {
          setValueAtTime: vi.fn(),
          exponentialRampToValueAtTime: vi.fn(),
        },
        connect: vi.fn(),
        disconnect: vi.fn(),
        start: (t: number) => oscStarts.push(t),
        stop: vi.fn(),
      });
    }
    Object.defineProperty(window, "AudioContext", {
      configurable: true,
      value: MockAudioContext,
    });

    try {
      // 1. Soft reminder: blue/teal badge "日程提醒", single gentle chime (no 3.5s alarm loop)
      mockApi.reminderActiveAlert.mockResolvedValueOnce(
        makeAlert({
          fire_key: "fire-soft-1",
          mode: "soft",
          title: "下午饮水提醒",
          snooze_count: 0,
          escalated_strong: false,
        }),
      );
      const softView = render(<StrongAlertWindow />);
      expect(await screen.findByText("下午饮水提醒")).toBeTruthy();
      expect(screen.getByText("日程提醒")).toBeTruthy();
      expect(screen.queryByText("强提醒")).toBeNull();
      expect(screen.queryByText("二次提醒 · 已自动升级强提醒")).toBeNull();
      expect(screen.queryByText("稍后提醒将在下次到点时自动升级为强提醒")).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: /稍后/ }));
      expect(
        within(await screen.findByRole("menu")).getByText(
          "稍后提醒将在下次到点时自动升级为强提醒",
        ),
      ).toBeTruthy();
      await waitFor(() => {
        expect(oscStarts.length).toBeGreaterThan(0);
      });
      expect(setIntervalSpy).not.toHaveBeenCalledWith(expect.any(Function), 3500);
      softView.unmount();

      // 2. Escalated strong reminder: red badge + escalation pill + looping alarm + startFocus
      setIntervalSpy.mockClear();
      mockWindow.close.mockClear();
      mockApi.reminderActiveAlert.mockResolvedValueOnce(
        makeAlert({
          fire_key: "fire-esc-1",
          task_id: "task-esc-1",
          mode: "strong",
          title: "提交季度总结报告",
          snooze_count: 1,
          escalated_strong: true,
        }),
      );
      const escView = render(<StrongAlertWindow />);
      expect(await screen.findByText("提交季度总结报告")).toBeTruthy();
      expect(screen.getByText("强提醒")).toBeTruthy();
      expect(screen.getByText("二次提醒 · 已自动升级强提醒")).toBeTruthy();
      await waitFor(() => {
        expect(setIntervalSpy).toHaveBeenCalledWith(expect.any(Function), 3500);
      });

      fireEvent.click(screen.getByRole("button", { name: /开始专注/ }));
      await waitFor(() => {
        expect(mockApi.reminderStartFocus).toHaveBeenCalledWith(
          "fire-esc-1",
          "task-esc-1",
          "2026-12-25",
          "rem-1",
          "提交季度总结报告",
          25,
        );
        expect(mockWindow.close).toHaveBeenCalled();
      });
      escView.unmount();

      // 3. All 4 snooze presets: 10 / 20 / 30 / 60 分钟
      for (const minutes of [10, 20, 30, 60]) {
        mockApi.reminderSnooze.mockClear();
        mockWindow.close.mockClear();
        mockApi.reminderActiveAlert.mockResolvedValueOnce(
          makeAlert({ fire_key: `fire-snooze-${minutes}`, title: `推迟测试 ${minutes}` }),
        );
        const view = render(<StrongAlertWindow />);
        expect(await screen.findByText(`推迟测试 ${minutes}`)).toBeTruthy();
        fireEvent.click(screen.getByRole("button", { name: /稍后/ }));
        const menu = await screen.findByRole("menu");
        fireEvent.click(within(menu).getByRole("button", { name: `${minutes} 分钟` }));
        await waitFor(() => {
          expect(mockApi.reminderSnooze).toHaveBeenCalledWith(
            `fire-snooze-${minutes}`,
            "task-alert-1",
            "2026-12-25",
            "rem-1",
            minutes,
          );
          expect(mockWindow.close).toHaveBeenCalled();
        });
        view.unmount();
      }

      // 4. Complete action hydrated via live onStrongAlert event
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

      fireEvent.click(screen.getByRole("button", { name: "完成" }));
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

      // 5. Dismiss action
      mockWindow.close.mockClear();
      mockApi.reminderDismiss.mockClear();
      mockApi.reminderActiveAlert.mockResolvedValueOnce(
        makeAlert({ fire_key: "fire-3", task_id: "task-3", title: "喝水提醒" }),
      );
      render(<StrongAlertWindow />);
      expect(await screen.findByText("喝水提醒")).toBeTruthy();

      fireEvent.click(screen.getByRole("button", { name: "忽略" }));
      await waitFor(() => {
        expect(mockApi.reminderDismiss).toHaveBeenCalledWith(
          "fire-3",
          "task-3",
          "2026-12-25",
          "rem-1",
        );
        expect(mockWindow.close).toHaveBeenCalled();
      });
    } finally {
      setIntervalSpy.mockRestore();
      if (origAudio === undefined) {
        delete (window as unknown as { AudioContext?: unknown }).AudioContext;
      } else {
        Object.defineProperty(window, "AudioContext", {
          configurable: true,
          value: origAudio,
        });
      }
    }
  });

  it("WidgetShell divides physical outerPosition and innerSize by scaleFactor before saving geometry", async () => {
    mockWindow.outerPosition.mockResolvedValueOnce({ x: 300, y: 150 });
    mockWindow.innerSize.mockResolvedValueOnce({ width: 510, height: 720 });
    mockWindow.scaleFactor.mockResolvedValueOnce(1.5);

    await persistWidgetGeometry("capsule");

    expect(mockApi.widgetSaveGeometry).toHaveBeenCalledWith("capsule", 200, 100, 340, 480);

    // Guards against invalid/zero scale or tiny minimized dimensions
    mockApi.widgetSaveGeometry.mockClear();
    mockWindow.outerPosition.mockResolvedValueOnce({ x: 0, y: 0 });
    mockWindow.innerSize.mockResolvedValueOnce({ width: 80, height: 40 });
    mockWindow.scaleFactor.mockResolvedValueOnce(1);
    await persistWidgetGeometry("capsule");
    expect(mockApi.widgetSaveGeometry).not.toHaveBeenCalled();

    render(
      <WidgetShell kind="capsule" title="番茄胶囊">
        <div>内容</div>
      </WidgetShell>,
    );
    fireEvent.click(screen.getByRole("button", { name: "锁定到桌面" }));
    await waitFor(() => {
      expect(mockApi.widgetSetLocked).toHaveBeenCalledWith("capsule", true);
    });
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

    await waitFor(() => {
      expect(screen.getByTestId("pomodoro-capsule").getAttribute("aria-label")).toContain("长休中");
    });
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

    fireEvent.click(screen.getByRole("button", { name: "完成" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("数据库读取失败");
    expect(mockApi.taskComplete).not.toHaveBeenCalled();
    expect(mockApi.occurrenceComplete).not.toHaveBeenCalled();
    expect(mockWindow.close).not.toHaveBeenCalled();
  });

  it("PomodoroCapsule snaps to screen edge, auto-collapses to handle, and expands on hover/click", async () => {
    vi.useFakeTimers();
    try {
      mockCurrentMonitor.mockResolvedValue({
        position: { x: 0, y: 0 },
        size: { width: 1920, height: 1080 },
        scaleFactor: 1,
      });
      mockWindow.outerPosition.mockResolvedValue({ x: 1706, y: 120 });
      mockWindow.innerSize.mockResolvedValue({ width: 204, height: 48 });
      mockWindow.scaleFactor.mockResolvedValue(1);
      mockApi.focusRuntimeGet.mockResolvedValueOnce(null);

      render(<PomodoroCapsule />);

      // Flush initial monitor/edge check promises
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
        await Promise.resolve();
      });

      const root = screen.getByTestId("pomodoro-capsule");
      expect(root.getAttribute("data-dock-side")).toBe("right");
      expect(mockWindow.setPosition).toHaveBeenCalled();

      // Advance past idle delay -> auto-collapses to slim edge handle
      await act(async () => {
        vi.advanceTimersByTime(2500);
      });
      expect(root.getAttribute("data-collapsed")).toBe("true");
      expect(screen.getByTestId("capsule-edge-handle")).toBeTruthy();

      // Hovering transparent root area does NOT trigger expand
      fireEvent.mouseEnter(root);
      await act(async () => {
        vi.advanceTimersByTime(300);
      });
      expect(root.getAttribute("data-collapsed")).toBe("true");

      // Brief hover on edge handle cancelled before 200ms does NOT expand
      const handle = screen.getByTestId("capsule-edge-handle");
      fireEvent.mouseEnter(handle);
      await act(async () => {
        vi.advanceTimersByTime(100);
      });
      expect(root.getAttribute("data-collapsed")).toBe("true");
      fireEvent.mouseLeave(handle);
      await act(async () => {
        vi.advanceTimersByTime(250);
      });
      expect(root.getAttribute("data-collapsed")).toBe("true");

      // Sustained hover on edge handle (>= 200ms) expands
      fireEvent.mouseEnter(handle);
      await act(async () => {
        vi.advanceTimersByTime(220);
      });
      expect(root.getAttribute("data-collapsed")).toBe("false");
      expect(screen.getByTestId("capsule-clock")).toBeTruthy();

      // Mouse leave from capsule body delays collapse back to edge handle
      fireEvent.mouseLeave(screen.getByTestId("capsule-body"));
      await act(async () => {
        vi.advanceTimersByTime(1700);
      });
      expect(root.getAttribute("data-collapsed")).toBe("true");

      // Click on edge handle expands immediately
      fireEvent.click(screen.getByTestId("capsule-edge-handle"));
      expect(root.getAttribute("data-collapsed")).toBe("false");
    } finally {
      vi.useRealTimers();
      mockCurrentMonitor.mockResolvedValue(null);
    }
  });
});
