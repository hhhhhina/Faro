import { useCallback, useMemo, useRef, useState, type FormEvent } from "react";
import { motion } from "motion/react";
import {
  ChevronDown,
  FolderKanban,
  Grid2x2,
  LayoutDashboard,
  LayoutGrid,
  List as ListIcon,
  Plus,
  Tag as TagIcon,
  Trash2,
  X,
} from "lucide-react";
import { api, type HomeLayout } from "../../lib/api";
import { useBackHandler } from "../../hooks/useBackHandler";
import {
  resolveTodayDisplayMode,
  resolveTodayScope,
  useAppStore,
  type CalendarMode,
} from "../../stores/appStore";
import { useThemeStore } from "../../stores/themeStore";
import { EisenhowerView } from "../EisenhowerView";
import { SPRING_LIQUID, SpringPopover } from "../MotionPrimitives";
import {
  readStoredTaskSortMode,
  TaskListView,
  writeStoredTaskSortMode,
  type TaskSortMode,
} from "../TaskListView";
import { BubblesShell } from "./BubblesShell";
import { CockpitShell } from "./CockpitShell";
import { useHomeWidgetStats } from "./HomeWidgets";

const SCOPE_TABS: ReadonlyArray<{
  kind: "today" | "inbox" | "next7";
  label: string;
}> = [
  { kind: "today", label: "今天" },
  { kind: "inbox", label: "收集箱" },
  { kind: "next7", label: "7天" },
];

const LIST_COLORS = [
  "#3b82f6",
  "#6366f1",
  "#0ea5e9",
  "#10b981",
  "#f59e0b",
  "#ec4899",
  "#8b5cf6",
];

export function TodayHomeView() {
  const activeView = useAppStore((s) => s.activeView);
  const tasks = useAppStore((s) => s.tasks);
  const lists = useAppStore((s) => s.lists);
  const tags = useAppStore((s) => s.tags);
  const todayDate = useAppStore((s) => s.todayDate);
  const todayCompletedCount = useAppStore((s) => s.todayCompletedCount);
  const dataVersion = useAppStore((s) => s.dataVersion);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const setTodayScope = useAppStore((s) => s.setTodayScope);
  const setTodayDisplayMode = useAppStore((s) => s.setTodayDisplayMode);
  const createList = useAppStore((s) => s.createList);
  const deleteList = useAppStore((s) => s.deleteList);
  const bumpDataVersion = useAppStore((s) => s.bumpDataVersion);

  const rawHomeLayout = useThemeStore((s) => s.localAppearance.home_layout);
  const updateLocalAppearance = useThemeStore((s) => s.updateLocalAppearance);
  const homeLayout: HomeLayout =
    rawHomeLayout === "bubbles" ? "bubbles" : "cockpit";

  const [filterPopover, setFilterPopover] = useState<"lists" | "tags" | null>(
    null,
  );
  const [addingList, setAddingList] = useState(false);
  const [newListName, setNewListName] = useState("");
  const [newListColor, setNewListColor] = useState(LIST_COLORS[0]);
  const [listError, setListError] = useState<string | null>(null);
  const [pinnedBubbles, setPinnedBubbles] = useState<Record<string, boolean>>({});
  const [sortMode, setSortMode] = useState<TaskSortMode>(readStoredTaskSortMode);
  const listBtnRef = useRef<HTMLButtonElement>(null);
  const tagBtnRef = useRef<HTMLButtonElement>(null);

  const closeFilterPopover = useCallback(() => {
    setFilterPopover(null);
    setAddingList(false);
  }, []);

  useBackHandler(
    filterPopover === "lists",
    closeFilterPopover,
    "home-lists-popover",
  );
  useBackHandler(
    filterPopover === "tags",
    closeFilterPopover,
    "home-tags-popover",
  );

  const { habits, focusStats, refreshHabits } = useHomeWidgetStats(
    todayDate,
    dataVersion,
  );

  const scope = resolveTodayScope(activeView);
  const displayMode = resolveTodayDisplayMode(activeView);
  const isTodayScope = scope.kind === "today";
  const isListView = scope.kind === "list";
  const isTagView = scope.kind === "tag";
  const isFullWidthMode = !isTodayScope || displayMode === "matrix";

  const viewHeader = useMemo(() => {
    switch (scope.kind) {
      case "inbox":
        return { title: "收集箱", subtitle: "随时捕捉灵光一现的想法" };
      case "next7":
        return { title: "最近7天", subtitle: `自 ${todayDate} 起未来一周` };
      case "tag":
        return { title: `#${scope.tag}`, subtitle: "按标签分类筛选" };
      case "list": {
        const list = lists.find((item) => item.id === scope.listId);
        return { title: list?.name ?? "清单", subtitle: "按自定义清单分类筛选" };
      }
      case "today":
      default:
        return { title: "今天", subtitle: todayDate };
    }
  }, [scope, lists, todayDate]);

  const { activeTaskCount, completedTodayCount, totalTodayCount } = useMemo(() => {
    let pending = 0;
    let done = 0;
    for (const item of tasks) {
      if (item.status === "done") {
        done += 1;
      } else if (item.status === "todo") {
        pending += 1;
      }
    }
    const completed = Math.max(todayCompletedCount, done);
    return {
      activeTaskCount: pending,
      completedTodayCount: completed,
      totalTodayCount: pending + completed,
    };
  }, [tasks, todayCompletedCount]);

  function handleTogglePinBubble(id: string) {
    setPinnedBubbles((prev) => ({ ...prev, [id]: !prev[id] }));
  }

  function handleLayoutChange(nextLayout: HomeLayout) {
    if (nextLayout === homeLayout) return;
    void updateLocalAppearance({ home_layout: nextLayout }).catch(() => {});
  }

  function handleSortModeChange(nextMode: TaskSortMode) {
    setSortMode(nextMode);
    writeStoredTaskSortMode(nextMode);
  }

  function handleOpenCalendar(dateStr: string, mode?: CalendarMode) {
    void setActiveView({
      key: "calendar",
      initialDate: dateStr,
      initialMode: mode ?? "day",
    });
  }

  function handleHabitCheckin(habitId: string) {
    if (typeof api.habitCheckin !== "function") return;
    void api
      .habitCheckin(habitId, todayDate, 1)
      .then(() => {
        bumpDataVersion();
        return refreshHabits();
      })
      .catch(() => {});
  }

  async function handleCreateList(e: FormEvent) {
    e.preventDefault();
    const trimmed = newListName.trim();
    if (!trimmed) return;
    setListError(null);
    try {
      const created = await createList(trimmed, newListColor);
      setNewListName("");
      setAddingList(false);
      setFilterPopover(null);
      await setTodayScope({ kind: "list", listId: created.id });
    } catch (err) {
      setListError(err instanceof Error ? err.message : String(err));
    }
  }

  const tasksSlot = <TaskListView embedded sortMode={sortMode} />;

  return (
    <section
      data-testid="today-home-view"
      className="flex h-full min-w-0 flex-1 flex-col gap-3 overflow-hidden"
      style={{ padding: "var(--density-pad)" }}
    >
      {/* Unified Home header */}
      <header className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex flex-wrap items-center gap-2.5">
          <div>
            <h1
              className="text-xl font-bold tracking-tight"
              style={{ color: "var(--text-primary)" }}
            >
              {viewHeader.title}
            </h1>
            {viewHeader.subtitle && (
              <p
                className="text-[0.6875rem]"
                style={{ color: "var(--text-secondary)" }}
              >
                {viewHeader.subtitle}
              </p>
            )}
          </div>

          <div
            role="tablist"
            aria-label="任务范围切换"
            className="inline-flex items-center gap-0.5 rounded-full p-1"
            style={{
              backgroundColor: "var(--bg-hover)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            {SCOPE_TABS.map((tab) => {
              const active = scope.kind === tab.kind;
              return (
                <button
                  key={tab.kind}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => void setTodayScope({ kind: tab.kind })}
                  className="faro-transition cloudy-press relative z-0 rounded-full px-3 py-1 text-xs font-medium"
                  style={{
                    color: active ? "var(--accent)" : "var(--text-secondary)",
                  }}
                >
                  {active && (
                    <motion.span
                      layoutId="home-scope-pill"
                      transition={SPRING_LIQUID}
                      aria-hidden="true"
                      className="liquid-lens-pill pointer-events-none absolute inset-0 -z-10 rounded-full"
                    />
                  )}
                  {tab.label}
                </button>
              );
            })}
          </div>

          {/* 清单 ▾ popover */}
          <span className="relative inline-flex">
            <button
              ref={listBtnRef}
              type="button"
              aria-expanded={filterPopover === "lists"}
              aria-haspopup="dialog"
              onClick={() =>
                setFilterPopover((prev) => (prev === "lists" ? null : "lists"))
              }
              className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs font-medium hover:brightness-95"
              style={{
                borderColor: isListView ? "var(--accent)" : "var(--border-subtle)",
                backgroundColor: isListView
                  ? "var(--accent-soft)"
                  : "var(--bg-glass)",
                color: isListView ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <FolderKanban size={12} />
              <span>{isListView ? viewHeader.title : "清单"}</span>
              <ChevronDown size={11} />
            </button>

            <SpringPopover
              open={filterPopover === "lists"}
              onClose={closeFilterPopover}
              anchorRef={listBtnRef}
              align="start"
              role="dialog"
              ariaLabel="按清单筛选"
              className="w-64 space-y-2 p-2.5"
            >
              <div className="flex items-center justify-between px-1">
                <span
                  className="text-[11px] font-semibold"
                  style={{ color: "var(--text-secondary)" }}
                >
                  选择清单
                </span>
                <button
                  type="button"
                  onClick={() => setAddingList((prev) => !prev)}
                  className="faro-transition inline-flex items-center gap-0.5 rounded-md px-1.5 py-0.5 text-[11px] font-medium"
                  style={{
                    color: "var(--accent)",
                    backgroundColor: "var(--accent-soft)",
                  }}
                >
                  <Plus size={11} />
                  新建
                </button>
              </div>

              <div className="max-h-52 space-y-0.5 overflow-y-auto">
                {lists.length === 0 ? (
                  <p
                    className="px-2 py-2 text-center text-[11px]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    暂无自定义清单
                  </p>
                ) : (
                  lists.map((list) => {
                    const active =
                      scope.kind === "list" && scope.listId === list.id;
                    return (
                      <div
                        key={list.id}
                        className="group/item flex items-center gap-1"
                      >
                        <button
                          type="button"
                          onClick={() => {
                            setFilterPopover(null);
                            void setTodayScope(
                              active
                                ? { kind: "today" }
                                : { kind: "list", listId: list.id },
                            );
                          }}
                          className="faro-transition flex min-w-0 flex-1 items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium hover:bg-black/5 dark:hover:bg-white/10"
                          style={{
                            color: active
                              ? "var(--accent)"
                              : "var(--text-primary)",
                            backgroundColor: active
                              ? "var(--accent-soft)"
                              : undefined,
                          }}
                        >
                          <span
                            className="h-2 w-2 shrink-0 rounded-full"
                            style={{
                              backgroundColor: list.color ?? "var(--accent)",
                            }}
                          />
                          <span className="truncate">{list.name}</span>
                        </button>
                        <button
                          type="button"
                          aria-label={`删除清单 ${list.name}`}
                          onClick={() => void deleteList(list.id).catch(() => {})}
                          className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md opacity-60 hover:bg-rose-500/10 hover:text-rose-500 sm:opacity-0 sm:group-hover/item:opacity-100 focus:opacity-100"
                          style={{ color: "var(--text-tertiary)" }}
                        >
                          <Trash2 size={11} />
                        </button>
                      </div>
                    );
                  })
                )}
              </div>

              {addingList && (
                <form
                  onSubmit={(e) => void handleCreateList(e)}
                  className="space-y-2 border-t pt-2"
                  style={{ borderColor: "var(--border-subtle)" }}
                >
                  <input
                    type="text"
                    autoFocus
                    value={newListName}
                    onChange={(e) => setNewListName(e.target.value)}
                    placeholder="输入清单名称..."
                    className="control-surface w-full px-2.5 py-1 text-xs"
                  />
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1">
                      {LIST_COLORS.map((c) => (
                        <button
                          key={c}
                          type="button"
                          aria-label={`清单颜色 ${c}`}
                          onClick={() => setNewListColor(c)}
                          className="h-4 w-4 rounded-full"
                          style={{
                            backgroundColor: c,
                            outline:
                              newListColor === c
                                ? "2px solid var(--text-primary)"
                                : "none",
                            outlineOffset: "1px",
                          }}
                        />
                      ))}
                    </div>
                    <button
                      type="submit"
                      disabled={!newListName.trim()}
                      className="faro-transition rounded-md px-2.5 py-1 text-[11px] font-medium text-white disabled:opacity-40"
                      style={{ backgroundColor: "var(--accent)" }}
                    >
                      创建
                    </button>
                  </div>
                  {listError && (
                    <p className="text-[11px] text-rose-500">{listError}</p>
                  )}
                </form>
              )}
            </SpringPopover>
          </span>

          {/* 标签 ▾ popover */}
          <span className="relative inline-flex">
            <button
              ref={tagBtnRef}
              type="button"
              aria-expanded={filterPopover === "tags"}
              aria-haspopup="dialog"
              onClick={() =>
                setFilterPopover((prev) => (prev === "tags" ? null : "tags"))
              }
              className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs font-medium hover:brightness-95"
              style={{
                borderColor: isTagView ? "var(--accent)" : "var(--border-subtle)",
                backgroundColor: isTagView
                  ? "var(--accent-soft)"
                  : "var(--bg-glass)",
                color: isTagView ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <TagIcon size={11} />
              <span>{isTagView ? `#${scope.tag}` : "标签"}</span>
              <ChevronDown size={11} />
            </button>

            <SpringPopover
              open={filterPopover === "tags"}
              onClose={closeFilterPopover}
              anchorRef={tagBtnRef}
              align="start"
              role="dialog"
              ariaLabel="按标签筛选"
              className="w-60 space-y-1.5 p-2.5"
            >
              <span
                className="block px-1 text-[11px] font-semibold"
                style={{ color: "var(--text-secondary)" }}
              >
                按标签筛选
              </span>
              {tags.length === 0 ? (
                <p
                  className="px-2 py-2 text-center text-[11px]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  添加任务时输入 #标签 即可自动归类
                </p>
              ) : (
                <div className="flex max-h-52 flex-wrap gap-1.5 overflow-y-auto px-0.5 py-1">
                  {tags.map((tagItem) => {
                    const active =
                      scope.kind === "tag" && scope.tag === tagItem.name;
                    return (
                      <button
                        key={tagItem.name}
                        type="button"
                        onClick={() => {
                          setFilterPopover(null);
                          void setTodayScope(
                            active
                              ? { kind: "today" }
                              : { kind: "tag", tag: tagItem.name },
                          );
                        }}
                        className="faro-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium"
                        style={{
                          backgroundColor: active
                            ? "var(--accent)"
                            : "var(--accent-soft)",
                          color: active ? "#ffffff" : "var(--accent)",
                        }}
                      >
                        <span>#{tagItem.name}</span>
                        <span className="opacity-75 tabular-nums">
                          {tagItem.task_count}
                        </span>
                      </button>
                    );
                  })}
                </div>
              )}
            </SpringPopover>
          </span>

          {(isTagView || isListView) && (
            <button
              type="button"
              onClick={() => void setTodayScope({ kind: "today" })}
              className="faro-transition cloudy-press inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium hover:brightness-95"
              style={{
                backgroundColor: "var(--bg-glass)",
                border: "1px solid var(--glass-border-rim)",
                color: "var(--text-secondary)",
              }}
            >
              <X size={12} />
              清除筛选
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {/* 排序方式：时间 ⇄ 优先级 */}
          {displayMode !== "matrix" && (
            <div
              role="group"
              aria-label="排序方式"
              data-testid="home-sort-switch"
              className="inline-flex items-center rounded-full p-0.5 text-xs"
              style={{
                backgroundColor: "var(--bg-hover)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              {(["time", "priority"] as const).map((m) => {
                const active = sortMode === m;
                return (
                  <button
                    key={m}
                    type="button"
                    aria-pressed={active}
                    onClick={() => handleSortModeChange(m)}
                    className="faro-transition rounded-full px-2.5 py-1 text-[11px] font-medium"
                    style={{
                      backgroundColor: active ? "var(--bg-elevated)" : "transparent",
                      color: active ? "var(--accent)" : "var(--text-secondary)",
                    }}
                  >
                    {m === "time" ? "时间" : "优先级"}
                  </button>
                );
              })}
            </div>
          )}

          {/* 列表 ⇄ 四象限 */}
          <div
            role="group"
            aria-label="显示方式"
            className="inline-flex items-center gap-0.5 rounded-full p-0.5"
            style={{
              backgroundColor: "var(--bg-hover)",
              border: "1px solid var(--border-subtle)",
            }}
          >
            <button
              type="button"
              aria-pressed={displayMode === "list"}
              onClick={() => void setTodayDisplayMode("list")}
              className="faro-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium"
              style={{
                backgroundColor:
                  displayMode === "list" ? "var(--bg-elevated)" : "transparent",
                color:
                  displayMode === "list"
                    ? "var(--accent)"
                    : "var(--text-secondary)",
              }}
            >
              <ListIcon size={12} />
              列表
            </button>
            <button
              type="button"
              aria-pressed={displayMode === "matrix"}
              onClick={() => void setTodayDisplayMode("matrix")}
              className="faro-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium"
              style={{
                backgroundColor:
                  displayMode === "matrix" ? "var(--bg-elevated)" : "transparent",
                color:
                  displayMode === "matrix"
                    ? "var(--accent)"
                    : "var(--text-secondary)",
              }}
            >
              <Grid2x2 size={12} />
              四象限
            </button>
          </div>

          {/* 驾驶舱 ⇄ 泡泡板 (only on Today scope list mode) */}
          {isTodayScope && displayMode !== "matrix" && (
            <div
              data-testid="home-layout-switch"
              role="radiogroup"
              aria-label="主页布局"
              className="inline-flex items-center gap-0.5 rounded-full p-0.5"
              style={{
                backgroundColor: "var(--bg-hover)",
                border: "1px solid var(--border-subtle)",
              }}
            >
              <button
                type="button"
                role="radio"
                aria-checked={homeLayout === "cockpit"}
                onClick={() => handleLayoutChange("cockpit")}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium"
                style={{
                  backgroundColor:
                    homeLayout === "cockpit"
                      ? "var(--bg-elevated)"
                      : "transparent",
                  color:
                    homeLayout === "cockpit"
                      ? "var(--accent)"
                      : "var(--text-secondary)",
                }}
              >
                <LayoutDashboard size={12} />
                驾驶舱
              </button>
              <button
                type="button"
                role="radio"
                aria-checked={homeLayout === "bubbles"}
                onClick={() => handleLayoutChange("bubbles")}
                className="faro-transition inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium"
                style={{
                  backgroundColor:
                    homeLayout === "bubbles"
                      ? "var(--bg-elevated)"
                      : "transparent",
                  color:
                    homeLayout === "bubbles"
                      ? "var(--accent)"
                      : "var(--text-secondary)",
                }}
              >
                <LayoutGrid size={12} />
                泡泡板
              </button>
            </div>
          )}

          <span
            className="liquid-glass rounded-full px-2.5 py-0.5 text-xs font-medium tabular-nums"
            style={{ color: "var(--text-secondary)" }}
          >
            {tasks.length} 项
          </span>
        </div>
      </header>

      {/* Main body: full-width rule for non-Today scopes and Matrix mode */}
      {isFullWidthMode ? (
        <div
          data-testid="home-fullwidth-tasks"
          className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
        >
          {displayMode === "matrix" ? <EisenhowerView /> : tasksSlot}
        </div>
      ) : homeLayout === "bubbles" ? (
        <BubblesShell
          todayDate={todayDate}
          tasks={tasks}
          activeTaskCount={activeTaskCount}
          completedCount={completedTodayCount}
          totalCount={totalTodayCount}
          habits={habits}
          focusDurationSec={focusStats?.total_duration_sec ?? 0}
          pinnedBubbles={pinnedBubbles}
          onTogglePinBubble={handleTogglePinBubble}
          onHabitCheckin={handleHabitCheckin}
          onOpenCalendar={handleOpenCalendar}
          tasksSlot={tasksSlot}
        />
      ) : (
        <CockpitShell
          todayDate={todayDate}
          tasks={tasks}
          activeTaskCount={activeTaskCount}
          completedCount={completedTodayCount}
          totalCount={totalTodayCount}
          habits={habits}
          focusDurationSec={focusStats?.total_duration_sec ?? 0}
          pinnedBubbles={pinnedBubbles}
          onTogglePinBubble={handleTogglePinBubble}
          onHabitCheckin={handleHabitCheckin}
          onOpenCalendar={handleOpenCalendar}
          tasksSlot={tasksSlot}
        />
      )}
    </section>
  );
}
