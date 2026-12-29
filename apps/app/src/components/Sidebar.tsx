import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Calendar,
  CalendarClock,
  CheckCircle2,
  CheckSquare,
  ChevronDown,
  Grid2x2,
  History,
  Inbox,
  Minus,
  Plus,
  Repeat2,
  SlidersHorizontal,
  Square,
  Sun,
  Tag,
  Timer,
  Trash2,
  X,
} from "lucide-react";
import { windowControls } from "../lib/api";
import { isAndroidNative } from "../lib/androidBridge";
import { useAppStore, type ActiveView } from "../stores/appStore";
import { useThemeStore } from "../stores/themeStore";
import { SPRING_SNAPPY, SmoothCollapse } from "./MotionPrimitives";

interface NavItem {
  view: ActiveView;
  label: string;
  icon: ReactNode;
  visible: boolean;
}

export interface SidebarProps {
  onOpenSettings?: () => void;
  mobileDrawerOpen?: boolean;
  onCloseMobileDrawer?: () => void;
}

function isSameView(a: ActiveView, b: ActiveView): boolean {
  if (a.key !== b.key) return false;
  if (a.key === "list" && b.key === "list") {
    return a.listId === b.listId;
  }
  if (a.key === "tag" && b.key === "tag") {
    return a.tag === b.tag;
  }
  return true;
}

const TASK_SUB_BADGE: Partial<Record<ActiveView["key"], string>> = {
  inbox: "收集箱",
  today: "今天",
  next7: "近7天",
};

function renderActivePill(layoutId: string) {
  return (
    <motion.span
      layoutId={layoutId}
      transition={SPRING_SNAPPY}
      aria-hidden="true"
      className="pointer-events-none absolute inset-0 -z-10"
      style={{
        borderRadius: "var(--radius-control)",
        backgroundColor: "var(--accent-soft)",
      }}
    />
  );
}

export function Sidebar({
  onOpenSettings,
  mobileDrawerOpen = false,
  onCloseMobileDrawer,
}: SidebarProps) {
  const activeView = useAppStore((s) => s.activeView);
  const lists = useAppStore((s) => s.lists);
  const tags = useAppStore((s) => s.tags);
  const undoHistory = useAppStore((s) => s.undoHistory);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const createList = useAppStore((s) => s.createList);
  const setUndoDrawerOpen = useAppStore((s) => s.setUndoDrawerOpen);
  const setSettingsDrawerOpen = useAppStore((s) => s.setSettingsDrawerOpen);
  const visibleModules = useThemeStore((s) => s.theme.visible_modules);
  const androidMode = isAndroidNative();

  const [tasksExpanded, setTasksExpanded] = useState(true);
  const [tagsExpanded, setTagsExpanded] = useState(true);
  const [addingList, setAddingList] = useState(false);
  const [newListName, setNewListName] = useState("");
  const [listError, setListError] = useState<string | null>(null);

  useEffect(() => {
    if (!mobileDrawerOpen || !onCloseMobileDrawer) return;
    function handleKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        onCloseMobileDrawer?.();
      }
    }
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [mobileDrawerOpen, onCloseMobileDrawer]);

  const taskScopeItems: NavItem[] = [
    {
      view: { key: "inbox" },
      label: "收集箱",
      icon: <Inbox size={15} />,
      visible: true,
    },
    {
      view: { key: "today" },
      label: "今天",
      icon: <Sun size={15} />,
      visible: visibleModules.today,
    },
    {
      view: { key: "next7" },
      label: "最近7天",
      icon: <CalendarClock size={15} />,
      visible: visibleModules.next_7_days,
    },
  ];

  const primaryItems: NavItem[] = [
    {
      view: { key: "calendar" },
      label: "日历",
      icon: <Calendar size={16} />,
      visible: visibleModules.calendar,
    },
    {
      view: { key: "eisenhower" },
      label: "四象限",
      icon: <Grid2x2 size={16} />,
      visible: visibleModules.eisenhower,
    },
    {
      view: { key: "habits" },
      label: "习惯",
      icon: <Repeat2 size={16} />,
      visible: visibleModules.habits,
    },
    {
      view: { key: "pomodoro" },
      label: "番茄专注",
      icon: <Timer size={16} />,
      visible: visibleModules.pomodoro,
    },
  ];

  const activeTaskSubBadge = TASK_SUB_BADGE[activeView.key] ?? null;

  const utilityItems: NavItem[] = [
    {
      view: { key: "completed" },
      label: "已完成",
      icon: <CheckCircle2 size={16} />,
      visible: true,
    },
    {
      view: { key: "trash" },
      label: "回收站",
      icon: <Trash2 size={16} />,
      visible: true,
    },
  ];

  const pendingUndoCount = undoHistory.filter((entry) => entry.undone_at === null).length;

  async function handleCreateList(e: FormEvent, isMobile: boolean) {
    e.preventDefault();
    const trimmed = newListName.trim();
    if (!trimmed) return;
    setListError(null);
    try {
      const created = await createList(trimmed);
      setNewListName("");
      setAddingList(false);
      await setActiveView({ key: "list", listId: created.id });
      if (isMobile) onCloseMobileDrawer?.();
    } catch (err) {
      setListError(err instanceof Error ? err.message : String(err));
    }
  }

  function handleSelectView(view: ActiveView, isMobile: boolean) {
    void setActiveView(view);
    if (isMobile) onCloseMobileDrawer?.();
  }

  function handleOpenSettings(isMobile: boolean) {
    if (isMobile) onCloseMobileDrawer?.();
    if (onOpenSettings) {
      onOpenSettings();
    } else {
      setSettingsDrawerOpen(true);
    }
  }

  function renderSidebarBody(isMobile: boolean) {
    const pillLayoutId = isMobile ? "mobile-sidebar-active-pill" : "sidebar-active-pill";
    return (
      <>
        {/* Navigation */}
        <div className="custom-scrollbar flex-1 overflow-y-auto px-2.5 pb-3 pt-1">
          <nav aria-label={isMobile ? "移动端导航" : "主导航"} className="space-y-0.5">
            {/* Grouped collapsible Tasks slot (Inbox / Today / Next 7 Days) */}
            <div data-testid={isMobile ? "mobile-sidebar-tasks-group" : "sidebar-tasks-group"} className="mb-1">
              <button
                type="button"
                aria-expanded={tasksExpanded}
                onClick={() => setTasksExpanded((prev) => !prev)}
                className="dida-transition flex w-full items-center justify-between gap-2 px-2.5 py-2 text-left text-[0.8125rem] font-semibold hover:bg-black/5 dark:hover:bg-white/5"
                style={{
                  borderRadius: "var(--radius-control)",
                  color: activeTaskSubBadge
                    ? "var(--accent)"
                    : "var(--text-primary)",
                }}
              >
                <span className="flex min-w-0 items-center gap-2">
                  <CheckSquare size={16} className="shrink-0 opacity-90" />
                  <span className="truncate">任务</span>
                </span>
                <span className="flex shrink-0 items-center gap-1.5">
                  {!tasksExpanded && activeTaskSubBadge && (
                    <span
                      className="rounded-full px-1.5 py-0.5 text-[0.625rem] leading-none font-medium"
                      style={{
                        backgroundColor: "var(--accent-soft)",
                        color: "var(--accent)",
                      }}
                    >
                      {activeTaskSubBadge}
                    </span>
                  )}
                  <motion.span
                    animate={{ rotate: tasksExpanded ? 0 : -90 }}
                    transition={SPRING_SNAPPY}
                    className="inline-flex opacity-70"
                  >
                    <ChevronDown size={13} />
                  </motion.span>
                </span>
              </button>

              <SmoothCollapse open={tasksExpanded}>
                <div className="mt-0.5 space-y-0.5 pl-3">
                  {taskScopeItems
                    .filter((item) => item.visible)
                    .map((item) => {
                      const active = isSameView(activeView, item.view);
                      return (
                        <button
                          key={item.view.key}
                          type="button"
                          onClick={() => handleSelectView(item.view, isMobile)}
                          className="dida-transition relative z-0 flex w-full items-center gap-2.5 px-2.5 py-1.5 text-left text-[0.8125rem] font-medium hover:bg-black/5 dark:hover:bg-white/5"
                          style={{
                            borderRadius: "var(--radius-control)",
                            color: active ? "var(--accent)" : "var(--text-primary)",
                          }}
                        >
                          {active && renderActivePill(pillLayoutId)}
                          <span className="shrink-0 opacity-90">{item.icon}</span>
                          <span className="truncate">{item.label}</span>
                        </button>
                      );
                    })}
                </div>
              </SmoothCollapse>
            </div>

            {primaryItems
              .filter((item) => item.visible)
              .map((item) => {
                const active = isSameView(activeView, item.view);
                return (
                  <button
                    key={item.view.key}
                    type="button"
                    onClick={() => handleSelectView(item.view, isMobile)}
                    className="dida-transition relative z-0 flex w-full items-center gap-2.5 px-2.5 py-2 text-left text-[0.8125rem] font-medium hover:bg-black/5 dark:hover:bg-white/5"
                    style={{
                      borderRadius: "var(--radius-control)",
                      color: active ? "var(--accent)" : "var(--text-primary)",
                    }}
                  >
                    {active && renderActivePill(pillLayoutId)}
                    <span className="shrink-0 opacity-90">{item.icon}</span>
                    <span className="truncate">{item.label}</span>
                  </button>
                );
              })}
          </nav>

          {/* Custom Lists */}
          <div className="mt-5">
            <div className="mb-1.5 flex items-center justify-between px-2.5">
              <span
                className="text-[0.6875rem] font-semibold tracking-wider uppercase"
                style={{ color: "var(--text-tertiary)" }}
              >
                清单
              </span>
              <button
                type="button"
                aria-label="新建清单"
                onClick={() => setAddingList((prev) => !prev)}
                className="dida-transition flex h-5 w-5 items-center justify-center rounded-md"
                style={{ color: "var(--text-secondary)" }}
              >
                <Plus size={13} />
              </button>
            </div>

            {addingList && (
              <form
                onSubmit={(e) => void handleCreateList(e, isMobile)}
                className="mb-1.5 px-1"
              >
                <input
                  type="text"
                  autoFocus
                  value={newListName}
                  onChange={(e) => setNewListName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Escape") {
                      setAddingList(false);
                      setNewListName("");
                    }
                  }}
                  placeholder="输入清单名称..."
                  className="control-surface w-full px-2.5 py-1.5 text-xs"
                />
                {listError && (
                  <p className="mt-1 px-1 text-[0.6875rem] text-rose-500">{listError}</p>
                )}
              </form>
            )}

            <div className="space-y-0.5">
              {lists.map((list) => {
                const targetView: ActiveView = { key: "list", listId: list.id };
                const active = isSameView(activeView, targetView);
                return (
                  <button
                    key={list.id}
                    type="button"
                    onClick={() => handleSelectView(targetView, isMobile)}
                    className="dida-transition relative z-0 flex w-full items-center gap-2.5 px-2.5 py-1.5 text-left text-[0.8125rem] hover:bg-black/5 dark:hover:bg-white/5"
                    style={{
                      borderRadius: "var(--radius-control)",
                      color: active ? "var(--accent)" : "var(--text-primary)",
                    }}
                  >
                    {active && renderActivePill(pillLayoutId)}
                    <span
                      className="h-2.5 w-2.5 shrink-0 rounded-full"
                      style={{ backgroundColor: list.color ?? "var(--accent)" }}
                    />
                    <span className="truncate">{list.name}</span>
                  </button>
                );
              })}
              {lists.length === 0 && !addingList && (
                <p
                  className="px-2.5 py-1 text-xs opacity-65"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  暂无自定义清单
                </p>
              )}
            </div>
          </div>

          {/* Tags Filter Section */}
          <div data-testid={isMobile ? "mobile-sidebar-tags-section" : "sidebar-tags-section"} className="mt-5">
            <button
              type="button"
              aria-expanded={tagsExpanded}
              onClick={() => setTagsExpanded((prev) => !prev)}
              className="dida-transition mb-1 flex w-full items-center justify-between px-2.5 py-1 text-left hover:opacity-90"
            >
              <span
                className="flex items-center gap-1.5 text-[0.6875rem] font-semibold tracking-wider uppercase"
                style={{ color: "var(--text-tertiary)" }}
              >
                <Tag size={11} />
                标签
              </span>
              <span className="flex items-center gap-1">
                {!tagsExpanded && tags.length > 0 && (
                  <span
                    className="rounded-full px-1.5 py-0.5 text-[0.625rem] leading-none"
                    style={{
                      backgroundColor: "var(--bg-hover)",
                      color: "var(--text-tertiary)",
                    }}
                  >
                    {tags.length}
                  </span>
                )}
                <motion.span
                  animate={{ rotate: tagsExpanded ? 0 : -90 }}
                  transition={SPRING_SNAPPY}
                  className="inline-flex opacity-65"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  <ChevronDown size={12} />
                </motion.span>
              </span>
            </button>

            <SmoothCollapse open={tagsExpanded}>
              <div className="space-y-0.5">
                {tags.map((tagItem) => {
                  const targetView: ActiveView = { key: "tag", tag: tagItem.name };
                  const active = isSameView(activeView, targetView);
                  return (
                    <button
                      key={tagItem.name}
                      type="button"
                      onClick={() => handleSelectView(targetView, isMobile)}
                      className="dida-transition relative z-0 flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left text-[0.8125rem] hover:bg-black/5 dark:hover:bg-white/5"
                      style={{
                        borderRadius: "var(--radius-control)",
                        color: active ? "var(--accent)" : "var(--text-primary)",
                      }}
                    >
                      {active && renderActivePill(pillLayoutId)}
                      <span className="flex min-w-0 items-center gap-2">
                        {tagItem.color && (
                          <span
                            className="h-2 w-2 shrink-0 rounded-full"
                            style={{ backgroundColor: tagItem.color }}
                          />
                        )}
                        <span className="truncate">#{tagItem.name}</span>
                      </span>
                      <span
                        className="shrink-0 rounded-full px-1.5 py-0.5 text-[0.625rem] leading-none tabular-nums"
                        style={{
                          backgroundColor: active ? "var(--bg-elevated)" : "var(--bg-hover)",
                          color: active ? "var(--accent)" : "var(--text-tertiary)",
                        }}
                      >
                        {tagItem.task_count}
                      </span>
                    </button>
                  );
                })}
                {tags.length === 0 && (
                  <p
                    className="px-2.5 py-1 text-xs opacity-65"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    暂无标签
                  </p>
                )}
              </div>
            </SmoothCollapse>
          </div>

          {/* Completed / Trash */}
          <div
            className="mt-5 space-y-0.5 pt-3"
            style={{ borderTop: "1px solid var(--border-subtle)" }}
          >
            {utilityItems.map((item) => {
              const active = isSameView(activeView, item.view);
              return (
                <button
                  key={item.view.key}
                  type="button"
                  onClick={() => handleSelectView(item.view, isMobile)}
                  className="dida-transition relative z-0 flex w-full items-center gap-2.5 px-2.5 py-1.5 text-left text-[0.8125rem] hover:bg-black/5 dark:hover:bg-white/5"
                  style={{
                    borderRadius: "var(--radius-control)",
                    color: active ? "var(--accent)" : "var(--text-secondary)",
                  }}
                >
                  {active && renderActivePill(pillLayoutId)}
                  <span className="shrink-0 opacity-85">{item.icon}</span>
                  <span className="truncate">{item.label}</span>
                </button>
              );
            })}
          </div>
        </div>

        {/* Footer triggers */}
        <div
          className="flex items-center justify-between gap-1.5 px-2.5 py-2.5"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <button
            type="button"
            onClick={() => {
              if (isMobile) onCloseMobileDrawer?.();
              setUndoDrawerOpen(true);
            }}
            className="dida-transition flex flex-1 items-center justify-center gap-1.5 px-2 py-1.5 text-xs font-medium"
            style={{
              borderRadius: "var(--radius-control)",
              color: "var(--text-secondary)",
              backgroundColor: "var(--bg-hover)",
            }}
          >
            <History size={14} />
            <span>撤销历史</span>
            {pendingUndoCount > 0 && (
              <span
                className="rounded-full px-1.5 py-0.5 text-[0.625rem] leading-none text-white"
                style={{ backgroundColor: "var(--accent)" }}
              >
                {pendingUndoCount}
              </span>
            )}
          </button>
          <button
            type="button"
            aria-label="外观设置"
            title="设置中心"
            onClick={() => handleOpenSettings(isMobile)}
            className="dida-transition flex h-8 w-8 items-center justify-center"
            style={{
              borderRadius: "var(--radius-control)",
              color: "var(--text-secondary)",
              backgroundColor: "var(--bg-hover)",
            }}
          >
            <SlidersHorizontal size={14} />
          </button>
        </div>
      </>
    );
  }

  return (
    <>
      <aside
        data-testid="app-sidebar"
        className="glass-surface relative z-10 hidden h-full w-60 shrink-0 flex-col border-y-0 border-l-0 select-none md:flex"
      >
        {/* Frameless window drag bar & controls (desktop only) */}
        <div
          data-tauri-drag-region={androidMode ? undefined : true}
          className="flex h-11 shrink-0 items-center justify-between px-3.5"
        >
          <div
            data-tauri-drag-region={androidMode ? undefined : true}
            className="flex items-center gap-2"
          >
            <span
              className="inline-flex h-5 w-5 items-center justify-center rounded-md text-[0.6875rem] font-bold text-white"
              style={{ backgroundColor: "var(--accent)" }}
            >
              D
            </span>
            <span
              className="text-sm font-semibold tracking-tight"
              style={{ color: "var(--text-primary)" }}
            >
              DidaLike
            </span>
          </div>

          {!androidMode && (
            <div className="flex items-center gap-0.5">
              <button
                type="button"
                aria-label="最小化窗口"
                onClick={() => void windowControls.minimize()}
                className="dida-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-secondary)" }}
              >
                <Minus size={12} />
              </button>
              <button
                type="button"
                aria-label="最大化或还原窗口"
                onClick={() => void windowControls.toggleMaximize()}
                className="dida-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-secondary)" }}
              >
                <Square size={10} />
              </button>
              <button
                type="button"
                aria-label="关闭窗口"
                onClick={() => void windowControls.close()}
                className="dida-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-rose-500/15 hover:text-rose-500"
                style={{ color: "var(--text-secondary)" }}
              >
                <X size={12} />
              </button>
            </div>
          )}
        </div>

        {renderSidebarBody(false)}
      </aside>

      {/* HyperOS 4 mobile slide-over liquid-glass navigation drawer */}
      <AnimatePresence>
        {mobileDrawerOpen && (
          <div className="fixed inset-0 z-50 flex md:hidden">
            <motion.div
              key="mobile-drawer-backdrop"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.18 }}
              className="absolute inset-0 bg-black/30 backdrop-blur-[2px]"
              onClick={() => onCloseMobileDrawer?.()}
            />
            <motion.aside
              key="mobile-drawer-panel"
              data-testid="mobile-sidebar-drawer"
              role="dialog"
              aria-modal="true"
              aria-label="导航抽屉"
              initial={{ x: "-100%" }}
              animate={{ x: 0 }}
              exit={{ x: "-100%" }}
              transition={SPRING_SNAPPY}
              className="glass-drawer relative z-10 flex h-full w-72 max-w-[82vw] flex-col border-y-0 border-l-0 select-none"
            >
              <div
                className="flex h-12 shrink-0 items-center justify-between px-3.5"
                style={{ borderBottom: "1px solid var(--border-subtle)" }}
              >
                <div className="flex items-center gap-2">
                  <span
                    className="inline-flex h-5 w-5 items-center justify-center rounded-md text-[0.6875rem] font-bold text-white"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    D
                  </span>
                  <span
                    className="text-sm font-semibold tracking-tight"
                    style={{ color: "var(--text-primary)" }}
                  >
                    DidaLike
                  </span>
                </div>
                <button
                  type="button"
                  aria-label="关闭导航抽屉"
                  onClick={() => onCloseMobileDrawer?.()}
                  className="dida-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <X size={15} />
                </button>
              </div>
              {renderSidebarBody(true)}
            </motion.aside>
          </div>
        )}
      </AnimatePresence>
    </>
  );
}
