import type { AmbientMode } from "../lib/api";
import { useFocusStore } from "../stores/focusStore";
import { useThemeStore } from "../stores/themeStore";

export interface AmbientBackdropProps {
  mode?: AmbientMode;
  className?: string;
}

export function AmbientBackdrop({ mode, className = "" }: AmbientBackdropProps = {}) {
  const storeMode = useThemeStore((s) => s.theme.ambient_mode ?? "silk");
  const isFocusRunning = useFocusStore((s) =>
    Boolean(s.activeSession || (s.phase === "break" && s.breakRunning)),
  );
  const resolvedMode: AmbientMode = mode ?? storeMode;

  return (
    <div
      data-testid="ambient-backdrop"
      data-ambient-mode={resolvedMode}
      data-focus-active={isFocusRunning ? "true" : "false"}
      aria-hidden="true"
      className={`ambient-backdrop-root ${
        resolvedMode === "silk" && isFocusRunning ? "ambient-silk-focus" : ""
      } ${className}`}
    >
      {resolvedMode === "silk" && (
        <>
          <div className="ambient-silk-orb-a" />
          <div className="ambient-silk-orb-b" />
          <div className="ambient-silk-orb-c" />
        </>
      )}
      {resolvedMode === "glow" && <div className="ambient-glow-layer" />}
    </div>
  );
}
