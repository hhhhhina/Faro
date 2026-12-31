import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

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
  undoHistory: vi.fn(),
  undoBatch: vi.fn(),
  themeGet: vi.fn(),
  themeSave: vi.fn(),
  themeExportJson: vi.fn(),
  themeImportJson: vi.fn(),
  localAppearanceGet: vi.fn(),
  localAppearanceSave: vi.fn(),
}));

vi.mock("../../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../../lib/api")>("../../../lib/api");
  return {
    ...actual,
    api: mockApi,
    onDataChanged: vi.fn(async () => () => {}),
  };
});

import type {
  CalendarRangeData,
  FocusSession,
  HabitStatusItem,
  ProjectedOccurrence,
  Task,
} from "../../../lib/api";
import { useAppStore } from "../../../stores/appStore";
import {
  getDayBoundsMs,
  layoutOverlappingBlocks,
  sliceFocusSessionsForDay,
  type TimeBlock,
} from "../layout";
import { CalendarView } from "../CalendarView";

function localMs(dateStr: string, hour: number, minute: number): number {
  const [y, m, d] = dateStr.split("-").map(Number);
  return new Date(y, m - 1, d, hour, minute, 0, 0).getTime();
}

function makeTask(overrides: Partial<Task> = {}): Task {
  return {
    id: "task-1",
    parent_task_id: null,
    root_task_id: null,
    depth: 0,
    list_id: null,
    title: "深度写作",
    notes_md: "",
    priority: "medium",
    status: "todo",
    quadrant_override: null,
    is_all_day: false,
    start_date: "2026-12-25",
    end_date: "2026-12-25",
    start_at: localMs("2026-12-25", 9, 0),
    end_at: localMs("2026-12-25", 10, 30),
    timezone: "Asia/Shanghai",
    recurrence_rule_json: null,
    sort_order: 0,
    completed_at: null,
    created_at: localMs("2026-12-24", 8, 0),
    updated_at: localMs("2026-12-24", 8, 0),
    deleted_at: null,
    tags: [],
    reminders: [],
    ...overrides,
  };
}

function makeFocusSession(overrides: Partial<FocusSession> = {}): FocusSession {
  return {
    id: "focus-1",
    task_id: "task-1",
    title: "番茄写作",
    mode: "countdown",
    started_at: localMs("2026-12-25", 9, 15),
    ended_at: localMs("2026-12-25", 10, 0),
    duration_sec: 2700,
    note: null,
    created_at: localMs("2026-12-25", 9, 15),
    updated_at: localMs("2026-12-25", 10, 0),
    deleted_at: null,
    ...overrides,
  };
}

function makeHabitStatus(overrides: Partial<HabitStatusItem> = {}): HabitStatusItem {
  return {
    habit: {
      id: "habit-1",
      name: "晨跑 30 分钟",
      section: "morning",
      frequency: "daily",
      target_count: 1,
      color: "#10b981",
      icon: null,
      reminder_time: "07:00",
      sort_order: 0,
      is_archived: false,
      created_at: localMs("2026-12-01", 7, 0),
      updated_at: localMs("2026-12-01", 7, 0),
      deleted_at: null,
    },
    today_count: 0,
    completed: false,
    current_streak: 5,
    ...overrides,
  };
}

describe("calendar layout helpers", () => {
  it("packs overlapping intervals into side-by-side columns and leaves adjacent intervals single-column", () => {
    const blocks: TimeBlock[] = [
      {
        id: "a",
        title: "块 A",
        startMs: localMs("2026-12-25", 9, 0),
        endMs: localMs("2026-12-25", 10, 30),
      },
      {
        id: "b",
        title: "块 B",
        startMs: localMs("2026-12-25", 9, 30),
        endMs: localMs("2026-12-25", 11, 0),
      },
      {
        id: "c",
        title: "块 C",
        startMs: localMs("2026-12-25", 11, 0),
        endMs: localMs("2026-12-25", 12, 0),
      },
    ];

    const positioned = layoutOverlappingBlocks(blocks);
    const byId = Object.fromEntries(positioned.map((b) => [b.id, b]));

    expect(byId.a.colIndex).toBe(0);
    expect(byId.a.colCount).toBe(2);
    expect(byId.b.colIndex).toBe(1);
    expect(byId.b.colCount).toBe(2);
    expect(byId.c.colIndex).toBe(0);
    expect(byId.c.colCount).toBe(1);
  });

  it("slices a cross-midnight FocusSession (23:40 -> 00:25) across Day 1 and Day 2 and skips deleted sessions", () => {
    const session = makeFocusSession({
      id: "cross-midnight",
      title: "深夜调试",
      started_at: localMs("2026-12-25", 23, 40),
      ended_at: localMs("2026-12-26", 0, 25),
      duration_sec: 2700,
    });
    const deletedSession = makeFocusSession({
      id: "deleted-focus",
      title: "已删除记录",
      started_at: localMs("2026-12-25", 20, 0),
      ended_at: localMs("2026-12-25", 20, 30),
      deleted_at: localMs("2026-12-25", 21, 0),
    });

    const day1 = getDayBoundsMs("2026-12-25");
    const day2 = getDayBoundsMs("2026-12-26");

    const day1Blocks = sliceFocusSessionsForDay(
      [session, deletedSession],
      day1.dayStartMs,
      day1.dayEndMs,
    );
    const day2Blocks = sliceFocusSessionsForDay(
      [session, deletedSession],
      day2.dayStartMs,
      day2.dayEndMs,
    );

    expect(day1Blocks).toHaveLength(1);
    expect(day1Blocks[0].startMs).toBe(localMs("2026-12-25", 23, 40));
    expect(day1Blocks[0].endMs).toBe(day1.dayEndMs);
    expect(day1Blocks[0].startMinutes).toBe(23 * 60 + 40);
    expect(day1Blocks[0].endMinutes).toBe(24 * 60);

    expect(day2Blocks).toHaveLength(1);
    expect(day2Blocks[0].startMs).toBe(day2.dayStartMs);
    expect(day2Blocks[0].endMs).toBe(localMs("2026-12-26", 0, 25));
    expect(day2Blocks[0].startMinutes).toBe(0);
    expect(day2Blocks[0].endMinutes).toBe(25);
  });
});

describe("CalendarView", () => {
  const plannedTask = makeTask({
    id: "task-planned",
    title: "架构评审",
    priority: "high",
    start_date: "2026-12-25",
    end_date: "2026-12-25",
    start_at: localMs("2026-12-25", 9, 0),
    end_at: localMs("2026-12-25", 10, 30),
  });
  const recurringTask = makeTask({
    id: "task-recurring",
    title: "每日站会",
    priority: "low",
    start_date: "2026-12-25",
    end_date: "2026-12-25",
    start_at: localMs("2026-12-25", 14, 0),
    end_at: localMs("2026-12-25", 14, 30),
    recurrence_rule_json: JSON.stringify({ type: "daily", interval: 1 }),
  });
  const multiDayTask = makeTask({
    id: "task-span",
    title: "版本发布窗口",
    is_all_day: true,
    start_date: "2026-12-24",
    end_date: "2026-12-26",
    start_at: null,
    end_at: null,
  });

  const baseRangeData: CalendarRangeData = {
    scheduled_items: [
      {
        task_id: "task-planned",
        occurrence_key: "2026-12-25",
        start_date: "2026-12-25",
        start_at: localMs("2026-12-25", 9, 0),
        end_at: localMs("2026-12-25", 10, 30),
        status: "todo",
        is_virtual: true,
      },
      {
        task_id: "task-recurring",
        occurrence_key: "2026-12-25",
        start_date: "2026-12-25",
        start_at: localMs("2026-12-25", 14, 0),
        end_at: localMs("2026-12-25", 14, 30),
        status: "todo",
        is_virtual: true,
      },
    ] as ProjectedOccurrence[],
    all_day_items: [
      {
        task_id: "task-span",
        occurrence_key: "2026-12-24",
        start_date: "2026-12-24",
        start_at: null,
        end_at: null,
        status: "todo",
        is_virtual: true,
      },
    ],
    focus_sessions: [
      makeFocusSession({
        id: "fs-1",
        task_id: "task-planned",
        title: "专注架构评审",
        started_at: localMs("2026-12-25", 9, 15),
        ended_at: localMs("2026-12-25", 10, 0),
        duration_sec: 2700,
      }),
    ],
    habit_strips: {
      "2026-12-25": [makeHabitStatus()],
    },
  };

  beforeEach(() => {
    vi.clearAllMocks();
    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([plannedTask, recurringTask, multiDayTask]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.calendarRange.mockResolvedValue(baseRangeData);
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.habitCheckin.mockResolvedValue(
      makeHabitStatus({ today_count: 1, completed: true, current_streak: 6 }),
    );
    mockApi.taskCreate.mockResolvedValue(
      makeTask({ id: "task-new", title: "新时间块" }),
    );
    mockApi.taskUpdate.mockResolvedValue(plannedTask);
    mockApi.occurrenceOverride.mockResolvedValue(undefined);
    mockApi.occurrenceComplete.mockResolvedValue({
      task_id: "task-recurring",
      occurrence_key: "2026-12-25",
      status: "done",
      completed_at: localMs("2026-12-25", 14, 30),
      already_completed: false,
      next_start_date: "2026-12-26",
      next_start_at: localMs("2026-12-26", 14, 0),
      next_end_at: localMs("2026-12-26", 14, 30),
    });

    useAppStore.setState({
      activeView: { key: "calendar" },
      tasks: [plannedTask, recurringTask, multiDayTask],
      folders: [],
      lists: [],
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
  });

  afterEach(() => {
    cleanup();
  });

  it("toggles Planned vs Actual focus overlay and HabitStrip independently outside the time-grid", async () => {
    render(<CalendarView initialMode="week" initialDate="2026-12-25" />);

    await waitFor(() => {
      expect(screen.getByTestId("planned-block-task-planned-2026-12-25")).toBeTruthy();
    });

    // Initially actual focus blocks and habit strip are hidden
    expect(screen.queryByTestId("actual-block-focus-fs-1-" + getDayBoundsMs("2026-12-25").dayStartMs)).toBeNull();
    expect(screen.queryByTestId("habit-strip")).toBeNull();

    // Toggle "显示实际专注" on
    const actualToggle = screen.getByRole("button", { name: /显示实际专注/ });
    fireEvent.click(actualToggle);

    const plannedEl = screen.getByTestId("planned-block-task-planned-2026-12-25");
    const actualEl = await screen.findByTestId(
      "actual-block-focus-fs-1-" + getDayBoundsMs("2026-12-25").dayStartMs,
    );
    expect(plannedEl.getAttribute("data-block-kind")).toBe("planned");
    expect(actualEl.getAttribute("data-block-kind")).toBe("actual");
    expect(actualEl.textContent).toContain("专注架构评审");
    expect(actualEl.textContent).toContain("45 分钟");

    // Toggle "习惯打卡条" on and confirm it sits outside the timeline grid
    const habitToggle = screen.getByRole("button", { name: /习惯打卡条/ });
    fireEvent.click(habitToggle);

    const habitStrip = await screen.findByTestId("habit-strip");
    const timeGrid = screen.getByTestId("timeline-grid");
    expect(timeGrid.contains(habitStrip)).toBe(false);
    expect(within(habitStrip).getByText("晨跑 30 分钟")).toBeTruthy();
    // One-tap check-in invokes api.habitCheckin and updates progress cleanly
    const habitItem = within(habitStrip).getByTestId("habit-strip-item-habit-1");
    expect(within(habitItem).getByText("0/1")).toBeTruthy();
    fireEvent.click(within(habitStrip).getByRole("button", { name: /打卡 晨跑 30 分钟/ }));
    await waitFor(() => {
      expect(mockApi.habitCheckin).toHaveBeenCalledWith("habit-1", "2026-12-25", 1);
      expect(within(habitItem).getByText("1/1")).toBeTruthy();
    });

    // Toggling HabitStrip off leaves planned & actual blocks completely intact
    fireEvent.click(habitToggle);
    expect(screen.queryByTestId("habit-strip")).toBeNull();
    expect(screen.getByTestId("planned-block-task-planned-2026-12-25")).toBeTruthy();
    expect(screen.getByTestId("actual-block-focus-fs-1-" + getDayBoundsMs("2026-12-25").dayStartMs)).toBeTruthy();

    // Toggling "显示实际专注" off removes actual blocks while keeping planned blocks
    fireEvent.click(actualToggle);
    expect(screen.queryByTestId("actual-block-focus-fs-1-" + getDayBoundsMs("2026-12-25").dayStartMs)).toBeNull();
    expect(screen.getByTestId("planned-block-task-planned-2026-12-25")).toBeTruthy();
  });

  it("switches between Day, Week, and Month modes, renders toggleable lunar subtitles, multi-day spans, and day popover opening TaskDetail", async () => {
    render(<CalendarView initialMode="week" initialDate="2026-12-25" />);

    await waitFor(() => {
      expect(screen.getByTestId("timeline-grid")).toBeTruthy();
    });

    // Switch to Day mode (1 column)
    fireEvent.click(screen.getByRole("tab", { name: "日" }));
    await waitFor(() => {
      expect(screen.getAllByTestId(/^day-column-/)).toHaveLength(1);
      expect(screen.getByTestId("day-column-2026-12-25")).toBeTruthy();
    });

    // Switch to Month mode
    fireEvent.click(screen.getByRole("tab", { name: "月" }));
    await waitFor(() => {
      expect(screen.getByTestId("month-grid")).toBeTruthy();
    });

    // Multi-day span appears on 2026-12-24, 2026-12-25, and 2026-12-26
    expect(within(screen.getByTestId("month-cell-2026-12-24")).getByText("版本发布窗口")).toBeTruthy();
    expect(within(screen.getByTestId("month-cell-2026-12-25")).getByText("版本发布窗口")).toBeTruthy();
    expect(within(screen.getByTestId("month-cell-2026-12-26")).getByText("版本发布窗口")).toBeTruthy();

    // Lunar subtitles render when enabled and hide when toggled off
    const lunarToggle = screen.getByRole("button", { name: /农历/ });
    expect(screen.getAllByTestId(/^lunar-label-/).length).toBeGreaterThanOrEqual(28);
    fireEvent.click(lunarToggle);
    expect(screen.queryAllByTestId(/^lunar-label-/)).toHaveLength(0);
    fireEvent.click(lunarToggle);
    expect(screen.getAllByTestId(/^lunar-label-/).length).toBeGreaterThanOrEqual(28);

    // Click day cell opens popover and clicking a task calls selectTask
    fireEvent.click(screen.getByTestId("month-cell-2026-12-25"));
    const popover = await screen.findByTestId("month-day-popover");
    expect(within(popover).getByText("架构评审")).toBeTruthy();
    fireEvent.click(within(popover).getByText("架构评审"));
    expect(useAppStore.getState().selectedTaskId).toBe("task-planned");
  });

  it("routes drag-to-move, drag-to-resize, and drag-to-create accurately", async () => {
    const dispatchPointer = (
      target: EventTarget,
      type: "pointerdown" | "pointermove" | "pointerup",
      init: { button?: number; clientX: number; clientY: number },
    ) => {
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
    };

    render(<CalendarView initialMode="day" initialDate="2026-12-25" />);

    const nonRecurring = await screen.findByTestId("planned-block-task-planned-2026-12-25");
    const recurring = await screen.findByTestId("planned-block-task-recurring-2026-12-25");
    const resizeHandle = await screen.findByTestId("resize-handle-task-planned-2026-12-25");
    const dayCol = screen.getByTestId("day-column-2026-12-25");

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

    // Move non-recurring task down by 48px (1 hour): 09:00-10:30 -> 10:00-11:30
    dispatchPointer(nonRecurring, "pointerdown", { button: 0, clientX: 100, clientY: 9 * 48 + 10 });
    dispatchPointer(window, "pointermove", { clientX: 100, clientY: 10 * 48 + 10 });
    dispatchPointer(window, "pointerup", { clientX: 100, clientY: 10 * 48 + 10 });

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("task-planned", {
        is_all_day: false,
        start_date: "2026-12-25",
        end_date: "2026-12-25",
        start_at: localMs("2026-12-25", 10, 0),
        end_at: localMs("2026-12-25", 11, 30),
      });
    });

    // Resize non-recurring task down by 24px (30 min): 09:00-10:30 -> 09:00-11:00
    dispatchPointer(resizeHandle, "pointerdown", { button: 0, clientX: 100, clientY: 10.5 * 48 });
    dispatchPointer(window, "pointermove", { clientX: 100, clientY: 11 * 48 });
    dispatchPointer(window, "pointerup", { clientX: 100, clientY: 11 * 48 });

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("task-planned", {
        is_all_day: false,
        start_date: "2026-12-25",
        end_date: "2026-12-25",
        start_at: localMs("2026-12-25", 9, 0),
        end_at: localMs("2026-12-25", 11, 0),
      });
    });

    // Move recurring occurrence down by 24px (30 min): 14:00-14:30 -> 14:30-15:00
    dispatchPointer(recurring, "pointerdown", { button: 0, clientX: 100, clientY: 14 * 48 + 6 });
    dispatchPointer(window, "pointermove", { clientX: 100, clientY: 14.5 * 48 + 6 });
    dispatchPointer(window, "pointerup", { clientX: 100, clientY: 14.5 * 48 + 6 });

    await waitFor(() => {
      expect(mockApi.occurrenceOverride).toHaveBeenCalledWith(
        "task-recurring",
        "2026-12-25",
        localMs("2026-12-25", 14, 30),
        localMs("2026-12-25", 15, 0),
        "2026-12-25",
      );
    });

    // Drag-to-create on empty slot: 16:00 -> 17:00 opens creation popover
    dispatchPointer(dayCol, "pointerdown", { button: 0, clientX: 100, clientY: 16 * 48 });
    dispatchPointer(window, "pointermove", { clientX: 100, clientY: 17 * 48 });
    dispatchPointer(window, "pointerup", { clientX: 100, clientY: 17 * 48 });

    const createPopover = await screen.findByTestId("timeblock-create-popover");
    const titleInput = within(createPopover).getByPlaceholderText(/输入时间块标题/);
    fireEvent.change(titleInput, { target: { value: "新时间块" } });
    fireEvent.submit(titleInput.closest("form")!);

    await waitFor(() => {
      expect(mockApi.taskCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          title: "新时间块",
          is_all_day: false,
          start_date: "2026-12-25",
          start_at: localMs("2026-12-25", 16, 0),
          end_at: localMs("2026-12-25", 17, 0),
        }),
      );
    });
  });

  it("ignores stale calendarRange responses during rapid date/mode navigation", async () => {
    let resolveSlow!: (data: CalendarRangeData) => void;
    const slowPromise = new Promise<CalendarRangeData>((resolve) => {
      resolveSlow = resolve;
    });

    const staleRange: CalendarRangeData = {
      scheduled_items: [
        {
          task_id: "task-stale",
          occurrence_key: "2026-12-25",
          start_date: "2026-12-25",
          start_at: localMs("2026-12-25", 8, 0),
          end_at: localMs("2026-12-25", 9, 0),
          status: "todo",
          is_virtual: true,
        },
      ],
      all_day_items: [],
      focus_sessions: [],
      habit_strips: {},
    };

    const staleTask = makeTask({
      id: "task-stale",
      title: "过期日程",
      start_at: localMs("2026-12-25", 8, 0),
      end_at: localMs("2026-12-25", 9, 0),
    });

    mockApi.tasksList.mockResolvedValue([plannedTask, recurringTask, multiDayTask, staleTask]);
    mockApi.calendarRange.mockImplementationOnce(() => slowPromise).mockResolvedValue(baseRangeData);

    render(<CalendarView initialMode="week" initialDate="2026-12-25" />);

    // Quickly switch to Day mode before initial Week request resolves
    fireEvent.click(screen.getByRole("tab", { name: "日" }));
    await waitFor(() => {
      expect(screen.getByTestId("planned-block-task-planned-2026-12-25")).toBeTruthy();
    });

    // Now resolve stale initial request — must NOT overwrite fresh state
    await act(async () => {
      resolveSlow(staleRange);
      await new Promise((r) => setTimeout(r, 20));
    });

    expect(screen.queryByTestId("planned-block-task-stale-2026-12-25")).toBeNull();
    expect(screen.getByTestId("planned-block-task-planned-2026-12-25")).toBeTruthy();
  });

  it("populates selectedTaskFallback for calendar-only and newly drag-created tasks", async () => {
    const calendarOnlyTask = makeTask({
      id: "task-cal-only",
      title: "远期周会",
      start_date: "2026-12-25",
      end_date: "2026-12-25",
      start_at: localMs("2026-12-25", 11, 0),
      end_at: localMs("2026-12-25", 12, 0),
    });
    const createdTask = makeTask({
      id: "task-drag-created",
      title: "新时间块",
      start_date: "2026-12-25",
      end_date: "2026-12-25",
      start_at: localMs("2026-12-25", 16, 0),
      end_at: localMs("2026-12-25", 17, 0),
    });

    // Simulate activeView="calendar" where store.tasks only holds Today's tasks
    useAppStore.setState({ tasks: [] });
    mockApi.tasksList.mockResolvedValue([calendarOnlyTask]);
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [
        {
          task_id: "task-cal-only",
          occurrence_key: "2026-12-25",
          start_date: "2026-12-25",
          start_at: localMs("2026-12-25", 11, 0),
          end_at: localMs("2026-12-25", 12, 0),
          status: "todo",
          is_virtual: true,
        },
      ],
      all_day_items: [],
      focus_sessions: [],
      habit_strips: {},
    });
    mockApi.taskCreate.mockResolvedValue(createdTask);

    render(<CalendarView initialMode="day" initialDate="2026-12-25" />);

    const calOnlyBlock = await screen.findByTestId("planned-block-task-cal-only-2026-12-25");
    act(() => {
      calOnlyBlock.dispatchEvent(
        new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: 100, clientY: 11 * 48 + 8 }),
      );
      window.dispatchEvent(
        new MouseEvent("pointerup", { bubbles: true, cancelable: true, button: 0, clientX: 100, clientY: 11 * 48 + 8 }),
      );
    });

    expect(useAppStore.getState().selectedTaskId).toBe("task-cal-only");
    expect(useAppStore.getState().selectedTaskFallback?.title).toBe("远期周会");

    // Drag-to-create a new timeblock and verify fallback is populated even before store.tasks refreshes
    const dayCol = screen.getByTestId("day-column-2026-12-25");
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

    act(() => {
      dayCol.dispatchEvent(
        new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: 100, clientY: 16 * 48 }),
      );
      window.dispatchEvent(
        new MouseEvent("pointermove", { bubbles: true, cancelable: true, button: 0, clientX: 100, clientY: 17 * 48 }),
      );
      window.dispatchEvent(
        new MouseEvent("pointerup", { bubbles: true, cancelable: true, button: 0, clientX: 100, clientY: 17 * 48 }),
      );
    });

    const createPopover = await screen.findByTestId("timeblock-create-popover");
    const titleInput = within(createPopover).getByPlaceholderText(/输入时间块标题/);
    fireEvent.change(titleInput, { target: { value: "新时间块" } });
    fireEvent.submit(titleInput.closest("form")!);

    await waitFor(() => {
      expect(useAppStore.getState().selectedTaskId).toBe("task-drag-created");
      expect(useAppStore.getState().selectedTaskFallback?.id).toBe("task-drag-created");
    });
  });

  it("preserves full 3h duration and next-day end_date when moving a cross-midnight planned block", async () => {
    const crossTask = makeTask({
      id: "task-cross",
      title: "夜间发布",
      start_date: "2026-12-25",
      end_date: "2026-12-26",
      start_at: localMs("2026-12-25", 23, 0),
      end_at: localMs("2026-12-26", 2, 0),
    });

    mockApi.tasksList.mockResolvedValue([crossTask]);
    mockApi.calendarRange.mockResolvedValue({
      scheduled_items: [
        {
          task_id: "task-cross",
          occurrence_key: "2026-12-25",
          start_date: "2026-12-25",
          start_at: localMs("2026-12-25", 23, 0),
          end_at: localMs("2026-12-26", 2, 0),
          status: "todo",
          is_virtual: true,
        },
      ],
      all_day_items: [],
      focus_sessions: [],
      habit_strips: {},
    });

    render(<CalendarView initialMode="week" initialDate="2026-12-25" />);

    const day1Col = await screen.findByTestId("day-column-2026-12-25");
    const day2Col = await screen.findByTestId("day-column-2026-12-26");
    const day1Block = within(day1Col).getByTestId("planned-block-task-cross-2026-12-25");
    const day2Block = within(day2Col).getByTestId("planned-block-task-cross-2026-12-25");

    // Clipped Day 1 slice hides resize handle; Day 2 true end slice keeps it
    expect(within(day1Block).queryByTestId("resize-handle-task-cross-2026-12-25")).toBeNull();
    expect(within(day2Block).getByTestId("resize-handle-task-cross-2026-12-25")).toBeTruthy();

    vi.spyOn(day1Col, "getBoundingClientRect").mockReturnValue({
      top: 0,
      left: 400,
      right: 520,
      bottom: 1152,
      width: 120,
      height: 1152,
      x: 400,
      y: 0,
      toJSON: () => {},
    });
    vi.spyOn(day2Col, "getBoundingClientRect").mockReturnValue({
      top: 0,
      left: 520,
      right: 640,
      bottom: 1152,
      width: 120,
      height: 1152,
      x: 520,
      y: 0,
      toJSON: () => {},
    });

    // Move Day 1 slice up by 48px (1 hour): 23:00-02:00 -> 22:00-01:00 (still ends on 2026-12-26)
    act(() => {
      day1Block.dispatchEvent(
        new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: 460, clientY: 23 * 48 + 8 }),
      );
      window.dispatchEvent(
        new MouseEvent("pointermove", { bubbles: true, cancelable: true, button: 0, clientX: 460, clientY: 22 * 48 + 8 }),
      );
      window.dispatchEvent(
        new MouseEvent("pointerup", { bubbles: true, cancelable: true, button: 0, clientX: 460, clientY: 22 * 48 + 8 }),
      );
    });

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("task-cross", {
        is_all_day: false,
        start_date: "2026-12-25",
        end_date: "2026-12-26",
        start_at: localMs("2026-12-25", 22, 0),
        end_at: localMs("2026-12-26", 1, 0),
      });
    });

    // Move Day 1 slice up by 96px (2 hours): 23:00-02:00 -> 21:00-00:00 (ends cleanly on 2026-12-25)
    act(() => {
      day1Block.dispatchEvent(
        new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: 460, clientY: 23 * 48 + 8 }),
      );
      window.dispatchEvent(
        new MouseEvent("pointermove", { bubbles: true, cancelable: true, button: 0, clientX: 460, clientY: 21 * 48 + 8 }),
      );
      window.dispatchEvent(
        new MouseEvent("pointerup", { bubbles: true, cancelable: true, button: 0, clientX: 460, clientY: 21 * 48 + 8 }),
      );
    });

    await waitFor(() => {
      expect(mockApi.taskUpdate).toHaveBeenCalledWith("task-cross", {
        is_all_day: false,
        start_date: "2026-12-25",
        end_date: "2026-12-25",
        start_at: localMs("2026-12-25", 21, 0),
        end_at: localMs("2026-12-26", 0, 0),
      });
    });
  });

  it("closes month-day-popover and re-anchors HabitStrip when navigating to another month", async () => {
    const decHabit = makeHabitStatus({
      habit: { ...makeHabitStatus().habit, id: "h-dec", name: "十二月阅读" },
    });
    const janHabit = makeHabitStatus({
      habit: { ...makeHabitStatus().habit, id: "h-jan", name: "一月拉伸" },
    });

    mockApi.calendarRange.mockImplementation(async (from: string) => {
      if (from.startsWith("2026-11") || from.startsWith("2026-12-0")) {
        return {
          ...baseRangeData,
          habit_strips: { "2026-12-25": [decHabit] },
        };
      }
      return {
        scheduled_items: [],
        all_day_items: [],
        focus_sessions: [],
        habit_strips: { "2027-01-25": [janHabit] },
      };
    });

    render(<CalendarView initialMode="month" initialDate="2026-12-25" />);

    // Open HabitStrip and December 25 popover
    fireEvent.click(screen.getByRole("button", { name: /习惯打卡条/ }));
    fireEvent.click(await screen.findByTestId("month-cell-2026-12-25"));
    await screen.findByTestId("month-day-popover");
    expect(within(screen.getByTestId("habit-strip")).getByText("十二月阅读")).toBeTruthy();

    // Navigate to next month (2027年1月)
    fireEvent.click(screen.getByRole("button", { name: "下一个周期" }));

    await waitFor(() => {
      expect(screen.queryByTestId("month-day-popover")).toBeNull();
      const strip = screen.getByTestId("habit-strip");
      expect(within(strip).getByText("01-25")).toBeTruthy();
      expect(within(strip).getByText("一月拉伸")).toBeTruthy();
      expect(within(strip).queryByText("十二月阅读")).toBeNull();
    });
  });

  it("reloads CalendarView and refreshes selectedTaskFallback when useAppStore mutates via updateTask or undoBatch", async () => {
    const renamed = { ...plannedTask, title: "新架构评审" };
    mockApi.taskUpdate.mockResolvedValue(renamed);
    mockApi.taskGet.mockResolvedValue(renamed);
    mockApi.undoBatch.mockResolvedValue({
      batch_id: "batch-1",
      source: "gui",
      summary: "undo test",
      restored_task_count: 1,
      restored_occurrence_count: 0,
      undone_at: 1735100000000,
    });

    render(<CalendarView initialMode="day" initialDate="2026-12-25" />);
    await screen.findByTestId("planned-block-task-planned-2026-12-25");
    const callsAfterMount = mockApi.calendarRange.mock.calls.length;

    // Renaming via useAppStore bumps dataVersion and reloads CalendarView
    mockApi.tasksList.mockResolvedValue([renamed, recurringTask, multiDayTask]);
    await act(async () => {
      await useAppStore.getState().updateTask("task-planned", { title: "新架构评审" });
    });

    await waitFor(() => {
      expect(mockApi.calendarRange.mock.calls.length).toBeGreaterThan(callsAfterMount);
      expect(screen.getByTestId("planned-block-task-planned-2026-12-25").textContent).toContain(
        "新架构评审",
      );
    });

    // Undoing via useAppStore bumps dataVersion and triggers another reload
    const callsBeforeUndo = mockApi.calendarRange.mock.calls.length;
    useAppStore.setState({
      tasks: [],
      selectedTaskId: "task-planned",
      selectedTaskFallback: plannedTask,
    });
    mockApi.tasksList.mockResolvedValue([]);
    await act(async () => {
      await useAppStore.getState().undoBatch("batch-1");
    });

    await waitFor(() => {
      expect(mockApi.calendarRange.mock.calls.length).toBeGreaterThan(callsBeforeUndo);
      expect(mockApi.taskGet).toHaveBeenCalledWith("task-planned");
      expect(useAppStore.getState().selectedTaskFallback?.title).toBe("新架构评审");
    });
  });

  it("cleans up active drag preview on window pointercancel without committing changes", async () => {
    render(<CalendarView initialMode="day" initialDate="2026-12-25" />);

    const block = await screen.findByTestId("planned-block-task-planned-2026-12-25");
    const dayCol = screen.getByTestId("day-column-2026-12-25");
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

    act(() => {
      block.dispatchEvent(
        new MouseEvent("pointerdown", {
          bubbles: true,
          cancelable: true,
          button: 0,
          clientX: 100,
          clientY: 9 * 48 + 10,
        }),
      );
      window.dispatchEvent(
        new MouseEvent("pointermove", {
          bubbles: true,
          cancelable: true,
          clientX: 100,
          clientY: 11 * 48 + 10,
        }),
      );
    });
    expect(block.className).toContain("opacity-40");

    act(() => {
      window.dispatchEvent(new Event("pointercancel"));
    });

    expect(block.className).not.toContain("opacity-40");
    expect(mockApi.taskUpdate).not.toHaveBeenCalled();
    expect(mockApi.occurrenceOverride).not.toHaveBeenCalled();
    expect(mockApi.taskCreate).not.toHaveBeenCalled();
  });

  it("syncs Today task updates from CalendarView into useAppStore.tasks so TaskDetailDrawer stays fresh", async () => {
    const newStartAt = localMs("2026-12-25", 10, 0);
    const newEndAt = localMs("2026-12-25", 11, 30);
    const updatedTask = {
      ...plannedTask,
      start_at: newStartAt,
      end_at: newEndAt,
    };
    mockApi.taskUpdate.mockResolvedValue(updatedTask);
    useAppStore.setState({
      tasks: [plannedTask],
      selectedTaskId: plannedTask.id,
      selectedTaskFallback: plannedTask,
    });

    render(<CalendarView initialMode="day" initialDate="2026-12-25" />);

    const block = await screen.findByTestId("planned-block-task-planned-2026-12-25");
    const dayCol = screen.getByTestId("day-column-2026-12-25");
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

    act(() => {
      block.dispatchEvent(
        new MouseEvent("pointerdown", {
          bubbles: true,
          cancelable: true,
          button: 0,
          clientX: 100,
          clientY: 9 * 48 + 10,
        }),
      );
      window.dispatchEvent(
        new MouseEvent("pointermove", {
          bubbles: true,
          cancelable: true,
          clientX: 100,
          clientY: 10 * 48 + 10,
        }),
      );
      window.dispatchEvent(
        new MouseEvent("pointerup", {
          bubbles: true,
          cancelable: true,
          clientX: 100,
          clientY: 10 * 48 + 10,
        }),
      );
    });

    await waitFor(() => {
      const inStore = useAppStore.getState().tasks.find((t) => t.id === plannedTask.id);
      expect(inStore?.start_at).toBe(newStartAt);
      expect(inStore?.end_at).toBe(newEndAt);
      expect(useAppStore.getState().selectedTaskFallback?.start_at).toBe(newStartAt);
    });
  });
});
