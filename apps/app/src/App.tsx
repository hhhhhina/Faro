import { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, MotionConfig, motion, useReducedMotion } from "motion/react";
import {
  Calendar,
  CheckSquare,
  History,
  Menu,
  SlidersHorizontal,
  Sparkles,
  Timer,
  X,
} from "lucide-react";
import faroIcon from "./assets/faro-icon.webp";
import {
  api,
  hasTauriRuntime,
  onDataChanged,
  onNavBack,
  onNavForward,
  onWidgetStyleChanged,
} from "./lib/api";
import {
  consumeAndroidPendingView,
  isAndroidNative,
  rescheduleAndroidAlarms,
  triggerAndroidCalendarSync,
} from "./lib/androidBridge";
import { resolveFocusTab, useAppStore, type ActiveView } from "./stores/appStore";
import { useEconomyStore } from "./stores/economyStore";
import { initFocusSync, useFocusStore } from "./stores/focusStore";
import { useNavigationStore } from "./stores/navigationStore";
import { usePreferencesStore } from "./stores/preferencesStore";
import { useThemeStore } from "./stores/themeStore";
import { AmbientBackdrop } from "./components/AmbientBackdrop";
import { CollapsibleSection } from "./components/CollapsibleSection";
import { FocusHubView } from "./components/FocusHubView";
import { HistoryDrawer } from "./components/HistoryDrawer";
import { LootFeedbackOverlay } from "./components/LootFeedbackOverlay";
import {
  createPageTransitionVariants,
  getViewOrderIndex,
  resolveMotionProfile,
  SPRING_SNAPPY,
} from "./components/MotionPrimitives";
import { SettingsAiMemoryTab } from "./components/SettingsAiMemoryTab";
import { SettingsAppearanceModal } from "./components/SettingsAppearanceModal";
import { DesktopWindowTitleBar, Sidebar } from "./components/Sidebar";
import { TaskDetailDrawer } from "./components/TaskDetailDrawer";
import { TaskListView } from "./components/TaskListView";
import { CalendarView } from "./components/calendar/CalendarView";

declare global {
  interface Window {
    __faroBack?: () => boolean;
  }
}

const NAV_EVENT_DEDUPE_MS = 120;

function AiHubShell() {
  return (
    <section
      data-testid="ai-hub-shell"
      className="custom-scrollbar flex h-full min-h-0 min-w-0 flex-1 flex-col gap-4 overflow-y-auto p-4 sm:p-6"
    >
      <header className="glass-card flex items-center gap-3 p-4">
        <span
          className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl"
          style={{
            backgroundColor: "var(--accent-soft)",
            color: "var(--accent)",
          }}
        >
          <Sparkles size={18} />
        </span>
        <div className="min-w-0">
          <h1
            className="text-lg font-bold tracking-tight"
            style={{ color: "var(--text-primary)" }}
          >
            AI 工作台
          </h1>
          <p className="text-xs" style={{ color: "var(--text-secondary)" }}>
            聚焦简报、智能整理与个性化设置调优将在下方展开
          </p>
        </div>
      </header>

      <div className="glass-surface rounded-2xl p-4">
        <CollapsibleSection
          sectionId="ai-advanced"
          title="高级：记忆与连接配置"
          bodyClassName="pt-3"
        >
          <SettingsAiMemoryTab />
        </CollapsibleSection>
      </div>
    </section>
  );
}

export function App() {
  const activeView = useAppStore((s) => s.activeView);
  const error = useAppStore((s) => s.error);
  const clearError = useAppStore((s) => s.clearError);
  const dataVersion = useAppStore((s) => s.dataVersion);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const openHistoryDrawer = useAppStore((s) => s.openHistoryDrawer);
  const setSettingsDrawerOpen = useAppStore((s) => s.setSettingsDrawerOpen);
  const colorMode = useThemeStore((s) => s.theme.color_mode);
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
  const pageVariants = useMemo(
    () => createPageTransitionVariants(motionProfile),
    [
      motionProfile.effectiveLevel,
      motionProfile.pageOffsetPx,
      motionProfile.pageScale,
      motionProfile.exitDuration,
    ],
  );
  const [mobileDrawerOpen, setMobileDrawerOpen] = useState(false);
  const lastNavEventAtRef = useRef<number>(0);

  useEffect(() => {
    let active = true;
    let unlistenNavBack: (() => void) | undefined;
    let unlistenNavForward: (() => void) | undefined;

    const applyHistoryView = (target: ActiveView) => {
      void useAppStore
        .getState()
        .setActiveView(target, { recordHistory: false });
    };
    const triggerBack = (): boolean =>
      useNavigationStore
        .getState()
        .goBack(useAppStore.getState().activeView, applyHistoryView);
    const triggerForward = (): boolean =>
      useNavigationStore
        .getState()
        .goForward(useAppStore.getState().activeView, applyHistoryView);

    const shouldAcceptSideButtonNav = (): boolean => {
      const now = Date.now();
      if (now - lastNavEventAtRef.current < NAV_EVENT_DEDUPE_MS) {
        return false;
      }
      lastNavEventAtRef.current = now;
      return true;
    };

    const faroBackHandler = (): boolean => triggerBack();
    window.__faroBack = faroBackHandler;

    const handleMousePrevent = (e: MouseEvent) => {
      if (e.button === 3 || e.button === 4) {
        e.preventDefault();
      }
    };
    const handleMouseUp = (e: MouseEvent) => {
      if (e.button === 3) {
        e.preventDefault();
        if (shouldAcceptSideButtonNav()) {
          triggerBack();
        }
      } else if (e.button === 4) {
        e.preventDefault();
        if (shouldAcceptSideButtonNav()) {
          triggerForward();
        }
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        triggerBack();
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        triggerForward();
      }
    };

    window.addEventListener("mousedown", handleMousePrevent);
    window.addEventListener("auxclick", handleMousePrevent);
    window.addEventListener("mouseup", handleMouseUp);
    window.addEventListener("keydown", handleKeyDown);

    if (hasTauriRuntime()) {
      void onNavBack(() => {
        if (!active || !shouldAcceptSideButtonNav()) return;
        triggerBack();
      })
        .then((fn) => {
          if (!active) {
            fn();
          } else {
            unlistenNavBack = fn;
          }
        })
        .catch(() => {});

      void onNavForward(() => {
        if (!active || !shouldAcceptSideButtonNav()) return;
        triggerForward();
      })
        .then((fn) => {
          if (!active) {
            fn();
          } else {
            unlistenNavForward = fn;
          }
        })
        .catch(() => {});
    }

    return () => {
      active = false;
      window.removeEventListener("mousedown", handleMousePrevent);
      window.removeEventListener("auxclick", handleMousePrevent);
      window.removeEventListener("mouseup", handleMouseUp);
      window.removeEventListener("keydown", handleKeyDown);
      unlistenNavBack?.();
      unlistenNavForward?.();
      if (window.__faroBack === faroBackHandler) {
        delete window.__faroBack;
      }
    };
  }, []);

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
          void useAppStore.getState().setActiveView({ key: "focus", tab: "timer" });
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
          void useAppStore.getState().setActiveView({ key: "focus", tab: "habits" });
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
      const current = useAppStore.getState().activeView;
      if (
        current.key === "focus" &&
        resolveFocusTab(current) === "timer" &&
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
    window.addEventListener("faro:open-view", handleOpenViewEvent);
    window.addEventListener("faro:android-resume", handleAndroidResume);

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
      window.removeEventListener("faro:open-view", handleOpenViewEvent);
      window.removeEventListener("faro:android-resume", handleAndroidResume);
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
            initialMode={activeView.initialMode}
          />
        );
      case "focus":
        return (
          <FocusHubView
            refreshSignal={dataVersion}
            onSessionLogged={() => useAppStore.getState().bumpDataVersion()}
          />
        );
      case "ai":
        return <AiHubShell />;
      default:
        return <TaskListView />;
    }
  }

  const viewTransitionKey = activeView.key;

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

  const mobileTabs = [
    {
      id: "today",
      label: "今天",
      icon: CheckSquare,
      active: activeView.key === "today",
      onClick: () => void setActiveView({ key: "today" }),
    },
    {
      id: "calendar",
      label: "日历",
      icon: Calendar,
      active: activeView.key === "calendar",
      onClick: () => void setActiveView({ key: "calendar" }),
    },
    {
      id: "focus",
      label: "专注",
      icon: Timer,
      active: activeView.key === "focus",
      onClick: () => void setActiveView({ key: "focus" }),
    },
    {
      id: "ai",
      label: "AI",
      icon: Sparkles,
      active: activeView.key === "ai",
      onClick: () => void setActiveView({ key: "ai" }),
    },
  ];

  return (
    <MotionConfig reducedMotion="user">
      <div className="app-shell-root flex h-screen w-screen">
        {hasWallpaper && <div className="app-wallpaper-layer" aria-hidden="true" />}
        {hasDimLayer && <div className="app-dim-layer" aria-hidden="true" />}
        <AmbientBackdrop />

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
            <header
              className="glass-surface flex h-12 shrink-0 items-center justify-between border-x-0 border-t-0 px-3 md:hidden"
              style={{ borderBottomColor: "var(--border-subtle)" }}
            >
              <button
                type="button"
                aria-label="打开导航抽屉"
                onClick={() => setMobileDrawerOpen(true)}
                className="faro-transition flex h-9 w-9 items-center justify-center rounded-xl hover:bg-black/5 dark:hover:bg-white/10"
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
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  aria-label="打开历史"
                  onClick={() => openHistoryDrawer()}
                  className="faro-transition flex h-9 w-9 items-center justify-center rounded-xl hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <History size={16} />
                </button>
                <button
                  type="button"
                  aria-label="打开设置"
                  onClick={() => setSettingsDrawerOpen(true)}
                  className="faro-transition flex h-9 w-9 items-center justify-center rounded-xl hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <SlidersHorizontal size={16} />
                </button>
              </div>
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
                variants={pageVariants}
                initial="initial"
                animate="animate"
                exit="exit"
                transition={motionProfile.transition}
                className="flex min-h-0 flex-1 flex-col overflow-hidden"
              >
                {renderActiveView()}
              </motion.div>
            </AnimatePresence>
          </main>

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
                    className="faro-transition relative z-0 flex min-w-0 flex-1 flex-col items-center justify-center gap-0.5 rounded-full py-1.5 text-[0.6875rem] font-medium"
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

        <HistoryDrawer />
        <SettingsAppearanceModal />
        <LootFeedbackOverlay />
      </div>
    </MotionConfig>
  );
}
