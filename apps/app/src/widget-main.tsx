import { StrictMode, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { MotionConfig } from "motion/react";
import "./index.css";
import { onWidgetStyleChanged } from "./lib/api";
import { useThemeStore } from "./stores/themeStore";
import { CalendarWidget } from "./widgets/CalendarWidget";
import { HabitsWidget } from "./widgets/HabitsWidget";
import { PomodoroCapsule } from "./widgets/PomodoroCapsule";
import { QuickCaptureBar } from "./widgets/QuickCaptureBar";
import { StrongAlertWindow } from "./widgets/StrongAlertWindow";
import { TodayWidget } from "./widgets/TodayWidget";

function resolveWidgetKind(): string {
  const params = new URLSearchParams(window.location.search);
  return params.get("kind")?.trim().toLowerCase() || "today";
}

function WidgetRoot() {
  const colorMode = useThemeStore((s) => s.theme.color_mode);
  const kind = resolveWidgetKind();

  useEffect(() => {
    void useThemeStore.getState().loadAppearance();

    let active = true;
    let unlisten: (() => void) | undefined;
    void onWidgetStyleChanged(() => {
      if (active) {
        void useThemeStore.getState().loadAppearance();
      }
    })
      .then((fn) => {
        if (!active) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      unlisten?.();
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

  function renderWidget() {
    switch (kind) {
      case "today":
        return <TodayWidget />;
      case "calendar":
        return <CalendarWidget />;
      case "habits":
        return <HabitsWidget />;
      case "capsule":
        return <PomodoroCapsule />;
      case "quick-capture":
        return <QuickCaptureBar />;
      case "alert":
      case "strong-alert":
        return <StrongAlertWindow />;
      default:
        return <TodayWidget />;
    }
  }

  return (
    <MotionConfig reducedMotion="user">
      <div className="h-screen w-screen overflow-hidden bg-transparent p-0">
        {renderWidget()}
      </div>
    </MotionConfig>
  );
}

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <WidgetRoot />
    </StrictMode>,
  );
}
