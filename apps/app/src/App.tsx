import { useEffect, useRef, useState } from "react";
import { AnimatePresence, MotionConfig, motion, useReducedMotion } from "motion/react";
import {
  Calendar,
  CheckSquare,
  Gift,
  Menu,
  SlidersHorizontal,
  Timer,
  X,
} from "lucide-react";
import faroIcon from "./assets/faro-icon.png";
import { api, hasTauriRuntime, onDataChanged, onWidgetStyleChanged } from "./lib/api";
import {
  consumeAndroidPendingView,
  isAndroidNative,
  rescheduleAndroidAlarms,
  triggerAndroidCalendarSync,
} from "./lib/androidBridge";
import { useAppStore } from "./stores/appStore";
import { useEconomyStore } from "./stores/economyStore";
import { initFocusSync, useFocusStore } from "./stores/focusStore";
import { usePreferencesStore } from "./stores/preferencesStore";
import { useThemeStore } from "./stores/themeStore";
import { AmbientBackdrop } from "./components/AmbientBackdrop";
import { LootFeedbackOverlay } from "./components/LootFeedbackOverlay";
import {
  getViewOrderIndex,
  resolveMotionProfile,
  SPRING_SNAPPY,
} from "./components/MotionPrimitives";
import { DesktopWindowTitleBar, Sidebar } from "./components/Sidebar";
import { TaskListView } from "./components/TaskListView";
import { TaskDetailDrawer } from "./components/TaskDetailDrawer";
import { EisenhowerView } from "./components/EisenhowerView";
import { UndoHistoryDrawer } from "./components/UndoHistoryDrawer";
import { CalendarView } from "./components/calendar/CalendarView";
import { PomodoroView } from "./components/PomodoroView";
import { WishPoolView } from "./components/WishPoolView";
import { SettingsAppearanceModal } from "./components/SettingsAppearanceModal";

export function App() {
  const activeView = useAppStore((s) => s.activeView);
  const error = useAppStore((s) => s.error);
  const clearError = useAppStore((s) => s.clearError);
  const dataVersion = useAppStore((s) => s.dataVersion);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const setSettingsDrawerOpen = useAppStore((s) => s.setSettingsDrawerOpen);
  const colorMode = useThemeStore((s) => s.theme.color_mode);
  const visibleModules = useThemeStore((s) => s.theme.visible_modules);
  const hasWallpaper = useThemeStore(
    (s) => Boolean(s.localAppearance.background_image_path),
  );
  const hasDimLayer = useThemeStore(
    (s) => s.localAppearance.background_dim_opacity > 0.005,
  );
  const animationLevel = usePreferencesStore(
    (s) => s.preferences.animation_level,
  );
  const prefersReducedMotion = Boolean(useReducedMotion());
  const motionProfile = resolveMotionProfile(
    animationLevel,
    prefersReducedMotion,
  );
  const [mobileDrawerOpen, setMobileDrawerOpen] = useState(false);

  useEffect(() => {
    void useThemeStore.getState().loadAppearance();
    void usePreferencesStore.getState().loadAll();
    void useAppStore.getState().refreshAll();
    void useEconomyStore
      .getState()
      .refreshSummary(useAppStore.getState().todayDate);
    const unlistenFocus = initFocusSync();

    let active = true;
    let unlistenData: (() => void) | undefined;
    let unlistenStyle: (() => void) | undefined;
    let rescheduleTimer: number | undefined;

    const scheduleAndroidReschedule = () => {
      if (!isAndroidNative()) return;
      if (rescheduleTimer !== undefined) {
        window.clearTimeout(rescheduleTimer);
      }
      rescheduleTimer = window.setTimeout(() => {
        rescheduleTimer = undefined;
        rescheduleAndroidAlarms();
        triggerAndroidCalendarSync();
      }, 250);
    };

    const applyDeepLinkView = (raw: string | null | undefined) => {
      const view = raw?.trim();
      if (!view) return;
      switch (view) {
        case "pomodoro":
          void useAppStore.getState().setActiveView({ key: "pomodoro" });
          useAppStore.getState().bumpDataVersion();
          if (hasTauriRuntime()) {
            void api
              .focusRuntimeGet()
              .then((snapshot) => {
                if (active && snapshot) {
                  useFocusStore.getState().applyRemoteSnapshot(snapshot);
                }
              })
              .catch(() => {});
          }
          break;
        case "calendar":
          void useAppStore.getState().setActiveView({ key: "calendar" });
          break;
        case "habits":
          void useAppStore.getState().setActiveView({ key: "habits" });
          break;
        case "quick_add":
          void useAppStore.getState().setActiveView({ key: "today" });
          window.requestAnimationFrame(() => {
            document
              .querySelector<HTMLInputElement>('[data-testid="quick-add-input"]')
              ?.focus();
          });
          break;
        case "today":
          void useAppStore.getState().setActiveView({ key: "today" });
          break;
        default:
          break;
      }
    };

    applyDeepLinkView(consumeAndroidPendingView());
    const handleOpenViewEvent = (event: Event) => {
      const detail = (event as CustomEvent<{ view?: string }>).detail;
      applyDeepLinkView(detail?.view);
    };
    const handleAndroidResume = () => {
      if (!active) return;
      useAppStore.getState().bumpDataVersion();
      void useAppStore.getState().refreshAll();
      void useThemeStore.getState().loadAppearance();
      void usePreferencesStore.getState().loadAll();
      if (
        useAppStore.getState().activeView.key === "pomodoro" &&
        hasTauriRuntime()
      ) {
        void api
          .focusRuntimeGet()
          .then((snapshot) => {
            if (active && snapshot) {
              useFocusStore.getState().applyRemoteSnapshot(snapshot);
            }
          })
          .catch(() => {});
      }
    };
    window.addEventListener("dida:open-view", handleOpenViewEvent);
    window.addEventListener("dida:android-resume", handleAndroidResume);

    void onDataChanged(() => {
      if (!active) return;
      useAppStore.getState().bumpDataVersion();
      void useAppStore.getState().refreshAll();
      void useThemeStore.getState().loadAppearance();
      void usePreferencesStore.getState().loadAll();
      void useEconomyStore
        .getState()
        .refreshSummary(useAppStore.getState().todayDate);
      scheduleAndroidReschedule();
    })
      .then((fn) => {
        if (!active) {
          fn();
        } else {
          unlistenData = fn;
        }
      })
      .catch(() => {});

    void onWidgetStyleChanged(() => {
      if (!active) return;
      void useThemeStore.getState().loadAppearance();
      void usePreferencesStore.getState().loadAll();
    })
      .then((fn) => {
        if (!active) {
          fn();
        } else {
          unlistenStyle = fn;
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      window.removeEventListener("dida:open-view", handleOpenViewEvent);
      window.removeEventListener("dida:android-resume", handleAndroidResume);
      if (rescheduleTimer !== undefined) {
        window.clearTimeout(rescheduleTimer);
      }
      unlistenData?.();
      unlistenStyle?.();
      unlistenFocus();
    };
  }, []);

  useEffect(() => {
    if (
      colorMode !== "system" ||
      typeof window === "undefined" ||
      typeof window.matchMedia !== "function"
    ) {
      return;
    }
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const handleChange = () => {
      useThemeStore.getState().applyCssTokens();
    };
    mq.addEventListener("change", handleChange);
    return () => mq.removeEventListener("change", handleChange);
  }, [colorMode]);

  function renderActiveView() {
    switch (activeView.key) {
      case "calendar":
        return (
          <CalendarView
            refreshSignal={dataVersion}
            initialDate={activeView.initialDate}
          />
        );
      case "eisenhower":
        return <EisenhowerView />;
      case "habits":
        return <TaskListView />;
      case "pomodoro":
        return (
          <PomodoroView
            refreshSignal={dataVersion}
            onSessionLogged={() => useAppStore.getState().bumpDataVersion()}
          />
        );
      case "wishes":
        return <WishPoolView />;
      default:
        return <TaskListView />;
    }
  }

  const viewTransitionKey =
    activeView.key === "inbox" ||
    activeView.key === "today" ||
    activeView.key === "next7"
      ? "task-scope"
      : activeView.key === "list"
        ? `list:${activeView.listId}`
        : activeView.key === "tag"
          ? `tag:${activeView.tag}`
          : activeView.key;

  const navOrderRef = useRef<{ key: string; order: number; dir: -1 | 1 }>({
    key: viewTransitionKey,
    order: getViewOrderIndex(viewTransitionKey),
    dir: 1,
  });
  if (navOrderRef.current.key !== viewTransitionKey) {
    const nextOrder = getViewOrderIndex(viewTransitionKey);
    const nextDir: -1 | 1 = nextOrder >= navOrderRef.current.order ? 1 : -1;
    navOrderRef.current = {
      key: viewTransitionKey,
      order: nextOrder,
      dir: nextDir,
    };
  }
  const navDirection = navOrderRef.current.dir;

  const isTaskActive =
    activeView.key === "inbox" ||
    activeView.key === "today" ||
    activeView.key === "next7" ||
    activeView.key === "list" ||
    activeView.key === "tag" ||
    activeView.key === "habits" ||
    activeView.key === "completed" ||
    activeView.key === "trash";

  const mobileTabs = [
    {
      id: "tasks",
      label: "任务",
      icon: CheckSquare,
      active: isTaskActive,
      visible: true,
      onClick: () =>
        void setActiveView({ key: visibleModules.today ? "today" : "inbox" }),
    },
    {
      id: "calendar",
      label: "日历",
      icon: Calendar,
      active: activeView.key === "calendar",
      visible: visibleModules.calendar,
      onClick: () => void setActiveView({ key: "calendar" }),
    },
    {
      id: "pomodoro",
      label: "专注",
      icon: Timer,
      active: activeView.key === "pomodoro",
      visible: visibleModules.pomodoro,
      onClick: () => void setActiveView({ key: "pomodoro" }),
    },
    {
      id: "wishes",
      label: "心愿",
      icon: Gift,
      active: activeView.key === "wishes",
      visible: true,
      onClick: () => void setActiveView({ key: "wishes" }),
    },
    {
      id: "settings",
      label: "设置",
      icon: SlidersHorizontal,
      active: false,
      visible: true,
      onClick: () => setSettingsDrawerOpen(true),
    },
  ].filter((tab) => tab.visible);

  return (
    <MotionConfig reducedMotion="user">
      <div className="app-shell-root flex h-screen w-screen">
        {/* Device-local wallpaper, dim (mounted only when active) & pure-GPU Cloudy ambient layers */}
        {hasWallpaper && <div className="app-wallpaper-layer" aria-hidden="true" />}
        {hasDimLayer && <div className="app-dim-layer" aria-hidden="true" />}
        <AmbientBackdrop />

        {/* Main translucent shell */}
        <div
          data-testid="app-main-shell"
          className="relative z-10 flex h-full w-full min-w-0"
        >
          <Sidebar
            mobileDrawerOpen={mobileDrawerOpen}
            onCloseMobileDrawer={() => setMobileDrawerOpen(false)}
          />

          <main className="relative flex h-full min-w-0 flex-1 flex-col overflow-hidden pb-20 md:pb-0">
            <DesktopWindowTitleBar />
            {/* Compact HyperOS 4 mobile top bar */}
            <header
              className="glass-surface flex h-12 shrink-0 items-center justify-between border-x-0 border-t-0 px-3 md:hidden"
              style={{ borderBottomColor: "var(--border-subtle)" }}
            >
              <button
                type="button"
                aria-label="打开导航抽屉"
                onClick={() => setMobileDrawerOpen(true)}
                className="dida-transition flex h-9 w-9 items-center justify-center rounded-xl hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-primary)" }}
              >
                <Menu size={18} />
              </button>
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
                aria-label="打开设置"
                onClick={() => setSettingsDrawerOpen(true)}
                className="dida-transition flex h-9 w-9 items-center justify-center rounded-xl hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-secondary)" }}
              >
                <SlidersHorizontal size={16} />
              </button>
            </header>

            {error && (
              <div
                role="alert"
                className="mx-4 mt-3 flex shrink-0 items-center justify-between gap-2 rounded-xl border px-3 py-1.5 text-xs"
                style={{
                  borderColor: "rgba(239, 68, 68, 0.35)",
                  backgroundColor: "rgba(239, 68, 68, 0.12)",
                  color: "#ef4444",
                }}
              >
                <span className="truncate">{error}</span>
                <button
                  type="button"
                  aria-label="关闭全局错误提示"
                  onClick={clearError}
                  className="rounded p-0.5 hover:bg-black/10"
                >
                  <X size={13} />
                </button>
              </div>
            )}
            <AnimatePresence mode="wait" initial={false} custom={navDirection}>
              <motion.div
                key={viewTransitionKey}
                custom={navDirection}
                data-testid="view-transition-stage"
                data-animation-level={motionProfile.effectiveLevel}
                data-nav-direction={navDirection}
                initial={
                  motionProfile.effectiveLevel === "minimal"
                    ? { opacity: 0 }
                    : {
                        opacity: 0,
                        x: navDirection * motionProfile.pageOffsetPx,
                        scale: motionProfile.pageScale,
                      }
                }
                animate={{ opacity: 1, x: 0, scale: 1 }}
                exit={
                  motionProfile.effectiveLevel === "minimal"
                    ? {
                        opacity: 0,
                        transition: {
                          duration: motionProfile.exitDuration,
                          ease: "easeOut",
                        },
                      }
                    : {
                        opacity: 0,
                        x:
                          -navDirection *
                          Math.round(motionProfile.pageOffsetPx * 0.55),
                        scale: motionProfile.pageScale,
                        transition: {
                          duration: motionProfile.exitDuration,
                          ease: "easeIn",
                        },
                      }
                }
                transition={motionProfile.transition}
                className="flex min-h-0 flex-1 flex-col overflow-hidden"
              >
                {renderActiveView()}
              </motion.div>
            </AnimatePresence>
          </main>

          {/* Floating Liquid Glass bottom navigation pill (HyperOS 4 phone portrait) */}
          <div className="safe-bottom-pad pointer-events-none fixed inset-x-0 bottom-0 z-20 flex justify-center px-3 md:hidden">
            <nav
              data-testid="mobile-bottom-nav"
              aria-label="底部主导航"
              className="liquid-pill pointer-events-auto flex w-full max-w-md items-center justify-around px-1.5 py-1.5"
            >
              {mobileTabs.map((tab) => {
                const Icon = tab.icon;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    aria-label={tab.label}
                    onClick={tab.onClick}
                    className="dida-transition relative z-0 flex min-w-0 flex-1 flex-col items-center justify-center gap-0.5 rounded-full py-1.5 text-[0.6875rem] font-medium"
                    style={{
                      color: tab.active ? "var(--accent)" : "var(--text-secondary)",
                    }}
                  >
                    {tab.active && (
                      <motion.span
                        layoutId="mobile-bottom-nav-pill"
                        transition={SPRING_SNAPPY}
                        aria-hidden="true"
                        className="pointer-events-none absolute inset-0 -z-10 rounded-full"
                        style={{
                          backgroundColor: "var(--accent-soft)",
                          boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.45)",
                        }}
                      />
                    )}
                    <Icon size={17} />
                    <span className="truncate leading-none">{tab.label}</span>
                  </button>
                );
              })}
            </nav>
          </div>

          <TaskDetailDrawer />
        </div>

        <UndoHistoryDrawer />
        <SettingsAppearanceModal />
        <LootFeedbackOverlay />
      </div>
    </MotionConfig>
  );
}
