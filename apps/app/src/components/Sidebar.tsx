import { useEffect, type ReactNode } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowLeft,
  ArrowRight,
  Calendar,
  CheckCircle2,
  CheckSquare,
  Gift,
  Grid2x2,
  History,
  Minus,
  PanelLeftClose,
  PanelLeftOpen,
  Pill,
  SlidersHorizontal,
  Square,
  Timer,
  Trash2,
  X,
} from "lucide-react";
import faroIcon from "../assets/faro-icon.webp";
import { windowControls, type SidebarMode } from "../lib/api";
import { isAndroidNative } from "../lib/androidBridge";
import { useBackHandler } from "../hooks/useBackHandler";
import { useAppStore, type ActiveView } from "../stores/appStore";
import { useNavigationStore } from "../stores/navigationStore";
import { useThemeStore } from "../stores/themeStore";
import { SPRING_LIQUID, SPRING_SNAPPY } from "./MotionPrimitives";

interface NavItem {
  id: string;
  view: ActiveView;
  label: string;
  icon: ReactNode;
  visible: boolean;
  isActive: (activeView: ActiveView) => boolean;
}

export interface SidebarProps {
  onOpenSettings?: () => void;
  mobileDrawerOpen?: boolean;
  onCloseMobileDrawer?: () => void;
}

function isTaskWorkspaceView(view: ActiveView): boolean {
  return (
    view.key === "today" ||
    view.key === "inbox" ||
    view.key === "next7" ||
    view.key === "list" ||
    view.key === "tag" ||
    view.key === "habits"
  );
}

const NEXT_MODE_LABEL: Record<SidebarMode, string> = {
  expanded: "收缩侧边栏",
  collapsed: "切换为胶囊导航",
  capsule: "展开侧边栏",
};

export function Sidebar({
  onOpenSettings,
  mobileDrawerOpen = false,
  onCloseMobileDrawer,
}: SidebarProps) {
  const activeView = useAppStore((s) => s.activeView);
  const undoHistory = useAppStore((s) => s.undoHistory);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const setUndoDrawerOpen = useAppStore((s) => s.setUndoDrawerOpen);
  const setSettingsDrawerOpen = useAppStore((s) => s.setSettingsDrawerOpen);
  const visibleModules = useThemeStore((s) => s.theme.visible_modules);
  const sidebarMode: SidebarMode = useThemeStore(
    (s) => s.localAppearance.sidebar_mode ?? "expanded",
  );
  const updateLocalAppearance = useThemeStore((s) => s.updateLocalAppearance);
  const androidMode = isAndroidNative();

  useBackHandler(
    Boolean(mobileDrawerOpen && onCloseMobileDrawer),
    () => onCloseMobileDrawer?.(),
    "mobile-drawer",
  );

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

  const primaryItems: NavItem[] = [
    {
      id: "tasks",
      view: { key: visibleModules.today ? "today" : "inbox" },
      label: "任务",
      icon: <CheckSquare size={17} />,
      visible: true,
      isActive: isTaskWorkspaceView,
    },
    {
      id: "calendar",
      view: { key: "calendar" },
      label: "日历",
      icon: <Calendar size={17} />,
      visible: visibleModules.calendar,
      isActive: (v) => v.key === "calendar",
    },
    {
      id: "eisenhower",
      view: { key: "eisenhower" },
      label: "四象限",
      icon: <Grid2x2 size={17} />,
      visible: visibleModules.eisenhower,
      isActive: (v) => v.key === "eisenhower",
    },
    {
      id: "pomodoro",
      view: { key: "pomodoro" },
      label: "番茄专注",
      icon: <Timer size={17} />,
      visible: visibleModules.pomodoro,
      isActive: (v) => v.key === "pomodoro",
    },
    {
      id: "wishes",
      view: { key: "wishes" },
      label: "心愿池",
      icon: <Gift size={17} />,
      visible: true,
      isActive: (v) => v.key === "wishes",
    },
  ];

  const utilityItems: NavItem[] = [
    {
      id: "completed",
      view: { key: "completed" },
      label: "已完成",
      icon: <CheckCircle2 size={16} />,
      visible: true,
      isActive: (v) => v.key === "completed",
    },
    {
      id: "trash",
      view: { key: "trash" },
      label: "回收站",
      icon: <Trash2 size={16} />,
      visible: true,
      isActive: (v) => v.key === "trash",
    },
  ];

  const pendingUndoCount = undoHistory.filter((entry) => entry.undone_at === null).length;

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

  function setMode(next: SidebarMode) {
    void updateLocalAppearance({ sidebar_mode: next }).catch(() => {});
  }

  function cycleCollapse() {
    setMode(sidebarMode === "expanded" ? "collapsed" : "expanded");
  }

  function toggleCapsule() {
    setMode(sidebarMode === "capsule" ? "expanded" : "capsule");
  }

  const isCompact = sidebarMode !== "expanded";
  const isCapsule = sidebarMode === "capsule";

  function renderNavItems(
    items: NavItem[],
    pillLayoutId: string,
    compact: boolean,
    capsule: boolean,
    isMobile: boolean,
  ) {
    return items
      .filter((item) => item.visible)
      .map((item) => {
        const active = item.isActive(activeView);
        return (
          <button
            key={item.id}
            type="button"
            title={item.label}
            aria-label={item.label}
            aria-current={active ? "page" : undefined}
            onClick={() => handleSelectView(item.view, isMobile)}
            className={`faro-transition cloudy-press relative z-0 flex items-center ${
              compact
                ? capsule
                  ? "mx-auto h-10 w-10 justify-center rounded-full"
                  : "mx-auto h-9 w-10 justify-center rounded-xl"
                : "w-full gap-2.5 px-3 py-2 text-left text-[0.8125rem] font-medium"
            } hover:bg-black/5 dark:hover:bg-white/10`}
            style={{
              borderRadius: compact ? undefined : "var(--radius-control)",
              color: active ? "var(--accent)" : "var(--text-primary)",
            }}
          >
            {active && (
              <motion.span
                layoutId={pillLayoutId}
                transition={SPRING_LIQUID}
                aria-hidden="true"
                className={`liquid-lens-pill pointer-events-none absolute inset-0 -z-10 ${
                  capsule ? "rounded-full" : compact ? "rounded-xl" : ""
                }`}
                style={{
                  borderRadius: compact ? undefined : "var(--radius-control)",
                }}
              />
            )}
            <span className="shrink-0 opacity-90">{item.icon}</span>
            {!compact && <span className="truncate">{item.label}</span>}
          </button>
        );
      });
  }

  return (
    <>
      {/* Desktop / Tablet Sidebar (Expanded | Collapsed | Floating Capsule) */}
      <div
        className={`relative z-20 hidden h-full shrink-0 select-none md:flex ${
          isCapsule ? "items-center py-3 pl-3 pr-1" : ""
        }`}
      >
        <motion.aside
          layout
          transition={SPRING_LIQUID}
          data-testid="app-sidebar"
          data-sidebar-mode={sidebarMode}
          className={`flex flex-col ${
            isCapsule
              ? "sidebar-capsule-dock h-full max-h-[620px] w-[60px] items-center px-0 py-3"
              : isCompact
                ? "glass-surface h-full w-[62px] items-center border-y-0 border-l-0 px-0 py-2.5"
                : "glass-surface h-full w-[204px] border-y-0 border-l-0"
          }`}
        >
          {/* Header: Logo + Collapse/Capsule controls */}
          <div
            data-tauri-drag-region={androidMode ? undefined : true}
            className={`flex shrink-0 items-center ${
              isCompact
                ? "w-full justify-center pb-2.5 pt-0.5"
                : "h-11 w-full justify-between px-3"
            }`}
          >
            <div
              data-tauri-drag-region={androidMode ? undefined : true}
              className="flex items-center gap-2"
            >
              <img
                src={faroIcon}
                alt="Faro · 澄屿"
                draggable={false}
                className={`shrink-0 object-contain shadow-sm ${
                  isCompact ? "h-8 w-8 rounded-xl" : "h-6 w-6 rounded-lg"
                }`}
              />
              {!isCompact && (
                <span
                  className="text-sm font-semibold tracking-tight"
                  style={{ color: "var(--text-primary)" }}
                >
                  Faro · 澄屿
                </span>
              )}
            </div>

            {!isCompact && (
              <div className="flex items-center gap-0.5">
                <button
                  type="button"
                  aria-label="切换胶囊侧边栏"
                  title="切换为悬浮胶囊侧边栏"
                  onClick={toggleCapsule}
                  className="faro-transition cloudy-press-icon flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <Pill size={13} />
                </button>
                <button
                  type="button"
                  aria-label="收缩侧边栏"
                  title="收缩侧边栏"
                  onClick={cycleCollapse}
                  className="faro-transition cloudy-press-icon flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <PanelLeftClose size={14} />
                </button>
              </div>
            )}
          </div>

          {/* Primary & Utility Navigation */}
          <div
            className={`flex flex-1 flex-col overflow-y-auto ${
              isCompact
                ? "w-full items-center gap-1.5 px-0 py-1.5 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
                : "custom-scrollbar w-full px-2.5 pb-3 pt-1"
            }`}
          >
            <nav
              aria-label="主导航"
              className={
                isCompact
                  ? "flex w-full flex-col items-center gap-1.5"
                  : "space-y-1"
              }
            >
              {renderNavItems(
                primaryItems,
                "sidebar-active-pill",
                isCompact,
                isCapsule,
                false,
              )}
            </nav>

            {isCompact && (
              <div
                aria-hidden="true"
                className="my-2 h-px w-6 shrink-0"
                style={{ backgroundColor: "var(--border-subtle)" }}
              />
            )}

            <div
              className={
                isCompact
                  ? "flex w-full flex-col items-center gap-1.5"
                  : "mt-4 space-y-1 pt-3"
              }
              style={{
                borderTop: isCompact ? "none" : "1px solid var(--border-subtle)",
              }}
            >
              {renderNavItems(
                utilityItems,
                "sidebar-active-pill",
                isCompact,
                isCapsule,
                false,
              )}
            </div>
          </div>

          {/* Footer triggers + compact mode toggles */}
          <div
            className={`flex shrink-0 ${
              isCompact
                ? "w-full flex-col items-center gap-1.5 px-0 pt-2"
                : "w-full items-center justify-between gap-1.5 px-2.5 py-2.5"
            }`}
            style={{
              borderTop: isCapsule ? "none" : "1px solid var(--border-subtle)",
            }}
          >
            {isCompact && (
              <>
                <button
                  type="button"
                  aria-label={NEXT_MODE_LABEL[sidebarMode]}
                  title={isCapsule ? "展开侧边栏" : "展开侧边栏"}
                  onClick={() => setMode("expanded")}
                  className={`faro-transition cloudy-press-icon flex items-center justify-center hover:bg-black/5 dark:hover:bg-white/10 ${
                    isCapsule ? "h-9 w-9 rounded-full" : "h-8 w-8 rounded-lg"
                  }`}
                  style={{ color: "var(--text-secondary)" }}
                >
                  <PanelLeftOpen size={14} />
                </button>
                <button
                  type="button"
                  aria-label={isCapsule ? "切换为收缩栏" : "切换胶囊侧边栏"}
                  title={isCapsule ? "切换为贴边收缩栏" : "切换为悬浮胶囊"}
                  onClick={() => setMode(isCapsule ? "collapsed" : "capsule")}
                  className={`faro-transition cloudy-press-icon flex items-center justify-center hover:bg-black/5 dark:hover:bg-white/10 ${
                    isCapsule ? "h-9 w-9 rounded-full" : "h-8 w-8 rounded-lg"
                  }`}
                  style={{
                    color: isCapsule ? "var(--accent)" : "var(--text-secondary)",
                    backgroundColor: isCapsule ? "var(--accent-soft)" : undefined,
                  }}
                >
                  <Pill size={13} />
                </button>
              </>
            )}

            <button
              type="button"
              aria-label="撤销历史"
              title="撤销历史"
              onClick={() => setUndoDrawerOpen(true)}
              className={`faro-transition cloudy-press relative flex items-center justify-center gap-1.5 text-xs font-medium ${
                isCompact
                  ? isCapsule
                    ? "h-9 w-9 rounded-full"
                    : "h-8 w-8 rounded-lg"
                  : "flex-1 px-2 py-1.5"
              }`}
              style={{
                borderRadius: isCompact ? undefined : "var(--radius-control)",
                color: "var(--text-secondary)",
                backgroundColor: "var(--bg-hover)",
              }}
            >
              <History size={14} />
              {!isCompact && <span>撤销历史</span>}
              {pendingUndoCount > 0 && (
                <span
                  className={`${
                    isCompact ? "absolute -right-0.5 -top-0.5" : ""
                  } rounded-full px-1.5 py-0.5 text-[0.625rem] leading-none text-white`}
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
              onClick={() => handleOpenSettings(false)}
              className={`faro-transition cloudy-press-icon flex items-center justify-center ${
                isCompact
                  ? isCapsule
                    ? "h-9 w-9 rounded-full"
                    : "h-8 w-8 rounded-lg"
                  : "h-8 w-8"
              }`}
              style={{
                borderRadius: isCompact ? undefined : "var(--radius-control)",
                color: "var(--text-secondary)",
                backgroundColor: "var(--bg-hover)",
              }}
            >
              <SlidersHorizontal size={14} />
            </button>
          </div>
        </motion.aside>
      </div>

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
              className="glass-drawer relative z-10 flex h-full w-64 max-w-[80vw] flex-col border-y-0 border-l-0 select-none"
            >
              <div
                className="flex h-12 shrink-0 items-center justify-between px-3.5"
                style={{ borderBottom: "1px solid var(--border-subtle)" }}
              >
                <div className="flex items-center gap-2">
                  <img
                    src={faroIcon}
                    alt="Faro · 澄屿"
                    draggable={false}
                    className="h-5 w-5 shrink-0 rounded-md object-contain"
                  />
                  <span
                    className="text-sm font-semibold tracking-tight"
                    style={{ color: "var(--text-primary)" }}
                  >
                    Faro · 澄屿
                  </span>
                </div>
                <button
                  type="button"
                  aria-label="关闭导航抽屉"
                  onClick={() => onCloseMobileDrawer?.()}
                  className="faro-transition flex h-7 w-7 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <X size={15} />
                </button>
              </div>
              <div className="custom-scrollbar flex-1 overflow-y-auto px-2.5 py-3">
                <nav aria-label="移动端导航" className="space-y-1">
                  {renderNavItems(
                    primaryItems,
                    "mobile-sidebar-active-pill",
                    false,
                    false,
                    true,
                  )}
                </nav>
                <div
                  className="mt-4 space-y-1 pt-3"
                  style={{ borderTop: "1px solid var(--border-subtle)" }}
                >
                  {renderNavItems(
                    utilityItems,
                    "mobile-sidebar-active-pill",
                    false,
                    false,
                    true,
                  )}
                </div>
              </div>
              <div
                className="flex items-center justify-between gap-1.5 px-2.5 py-2.5"
                style={{ borderTop: "1px solid var(--border-subtle)" }}
              >
                <button
                  type="button"
                  onClick={() => {
                    onCloseMobileDrawer?.();
                    setUndoDrawerOpen(true);
                  }}
                  className="faro-transition flex flex-1 items-center justify-center gap-1.5 px-2 py-1.5 text-xs font-medium"
                  style={{
                    borderRadius: "var(--radius-control)",
                    color: "var(--text-secondary)",
                    backgroundColor: "var(--bg-hover)",
                  }}
                >
                  <History size={14} />
                  <span>撤销历史</span>
                </button>
                <button
                  type="button"
                  aria-label="外观设置"
                  onClick={() => handleOpenSettings(true)}
                  className="faro-transition flex h-8 w-8 items-center justify-center"
                  style={{
                    borderRadius: "var(--radius-control)",
                    color: "var(--text-secondary)",
                    backgroundColor: "var(--bg-hover)",
                  }}
                >
                  <SlidersHorizontal size={14} />
                </button>
              </div>
            </motion.aside>
          </div>
        )}
      </AnimatePresence>
    </>
  );
}

/** Frameless desktop top bar with subtle history controls, drag strip & window buttons (hidden on Android). */
export function DesktopWindowTitleBar() {
  const canGoBack = useNavigationStore(
    (s) => s.backStack.length > 0 || s.overlays.length > 0,
  );
  const canGoForward = useNavigationStore(
    (s) => s.forwardStack.length > 0 && s.overlays.length === 0,
  );

  if (isAndroidNative()) return null;

  const handleBack = () => {
    useNavigationStore
      .getState()
      .goBack(useAppStore.getState().activeView, (view) => {
        void useAppStore
          .getState()
          .setActiveView(view, { recordHistory: false });
      });
  };
  const handleForward = () => {
    useNavigationStore
      .getState()
      .goForward(useAppStore.getState().activeView, (view) => {
        void useAppStore
          .getState()
          .setActiveView(view, { recordHistory: false });
      });
  };

  return (
    <div
      data-tauri-drag-region
      data-testid="desktop-window-bar"
      className="hidden h-9 shrink-0 items-center justify-between px-2.5 select-none md:flex"
    >
      <div className="liquid-pill flex items-center gap-0.5 px-1 py-0.5">
        <button
          type="button"
          aria-label="返回上一步"
          title="返回上一步 (Alt+←)"
          disabled={!canGoBack}
          onClick={handleBack}
          className="faro-transition cloudy-press-icon flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-35 dark:hover:bg-white/10"
          style={{ color: "var(--text-secondary)" }}
        >
          <ArrowLeft size={12} />
        </button>
        <button
          type="button"
          aria-label="前进"
          title="前进 (Alt+→)"
          disabled={!canGoForward}
          onClick={handleForward}
          className="faro-transition cloudy-press-icon flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-35 dark:hover:bg-white/10"
          style={{ color: "var(--text-secondary)" }}
        >
          <ArrowRight size={12} />
        </button>
      </div>
      <div className="liquid-pill flex items-center gap-0.5 px-1.5 py-0.5">
        <button
          type="button"
          aria-label="最小化窗口"
          onClick={() => void windowControls.minimize()}
          className="faro-transition cloudy-press-icon flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
          style={{ color: "var(--text-secondary)" }}
        >
          <Minus size={11} />
        </button>
        <button
          type="button"
          aria-label="最大化或还原窗口"
          onClick={() => void windowControls.toggleMaximize()}
          className="faro-transition cloudy-press-icon flex h-6 w-6 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
          style={{ color: "var(--text-secondary)" }}
        >
          <Square size={9} />
        </button>
        <button
          type="button"
          aria-label="关闭窗口"
          onClick={() => void windowControls.close()}
          className="faro-transition cloudy-press-icon flex h-6 w-6 items-center justify-center rounded-full hover:bg-rose-500/15 hover:text-rose-500"
          style={{ color: "var(--text-secondary)" }}
        >
          <X size={11} />
        </button>
      </div>
    </div>
  );
}
