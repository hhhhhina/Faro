import { useEffect } from "react";
import { MotionConfig, motion } from "motion/react";
import { X } from "lucide-react";
import { onDataChanged, onWidgetStyleChanged } from "./lib/api";
import { useAppStore } from "./stores/appStore";
import { initFocusSync } from "./stores/focusStore";
import { useThemeStore } from "./stores/themeStore";
import { SPRING_SNAPPY } from "./components/MotionPrimitives";
import { Sidebar } from "./components/Sidebar";
import { TaskListView } from "./components/TaskListView";
import { TaskDetailDrawer } from "./components/TaskDetailDrawer";
import { EisenhowerView } from "./components/EisenhowerView";
import { UndoHistoryDrawer } from "./components/UndoHistoryDrawer";
import { CalendarView } from "./components/calendar/CalendarView";
import { HabitsView } from "./components/HabitsView";
import { PomodoroView } from "./components/PomodoroView";
import { SettingsAppearanceModal } from "./components/SettingsAppearanceModal";

export function App() {
  const activeView = useAppStore((s) => s.activeView);
  const error = useAppStore((s) => s.error);
  const clearError = useAppStore((s) => s.clearError);
  const dataVersion = useAppStore((s) => s.dataVersion);
  const colorMode = useThemeStore((s) => s.theme.color_mode);

  useEffect(() => {
    void useThemeStore.getState().loadAppearance();
    void useAppStore.getState().refreshAll();
    const unlistenFocus = initFocusSync();

    let active = true;
    let unlistenData: (() => void) | undefined;
    let unlistenStyle: (() => void) | undefined;
    void onDataChanged(() => {
      if (!active) return;
      useAppStore.getState().bumpDataVersion();
      void useAppStore.getState().refreshAll();
      void useThemeStore.getState().loadAppearance();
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
        return <CalendarView refreshSignal={dataVersion} />;
      case "eisenhower":
        return <EisenhowerView />;
      case "habits":
        return <HabitsView refreshSignal={dataVersion} />;
      case "pomodoro":
        return (
          <PomodoroView
            refreshSignal={dataVersion}
            onSessionLogged={() => useAppStore.getState().bumpDataVersion()}
          />
        );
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

  return (
    <MotionConfig reducedMotion="user">
      <div className="app-shell-root flex h-screen w-screen">
        {/* Device-local wallpaper & dim layers */}
        <div className="app-wallpaper-layer" aria-hidden="true" />
        <div className="app-dim-layer" aria-hidden="true" />

        {/* Main translucent shell */}
        <div className="relative z-10 flex h-full w-full min-w-0">
          <Sidebar />

          <main className="relative flex h-full min-w-0 flex-1 flex-col overflow-hidden">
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
            <motion.div
              key={viewTransitionKey}
              initial={{ opacity: 0.92, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              transition={SPRING_SNAPPY}
              className="flex min-h-0 flex-1 flex-col overflow-hidden"
            >
              {renderActiveView()}
            </motion.div>
          </main>

          <TaskDetailDrawer />
        </div>

        <UndoHistoryDrawer />
        <SettingsAppearanceModal />
      </div>
    </MotionConfig>
  );
}
