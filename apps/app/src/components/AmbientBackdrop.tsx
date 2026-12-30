import type { AmbientMode } from "../lib/api";
import { useFocusStore } from "../stores/focusStore";
import { useThemeStore } from "../stores/themeStore";

export interface AmbientBackdropProps {
  mode?: AmbientMode;
  className?: string;
}

function normalizeAmbientMode(raw: string | undefined): AmbientMode {
  if (raw === "aurora" || raw === "glow") return "aurora";
  if (raw === "dots") return "dots";
  if (raw === "minimal") return "minimal";
  return "silk";
}

export function AmbientBackdrop({ mode, className = "" }: AmbientBackdropProps = {}) {
  const storeMode = useThemeStore((s) => s.theme.ambient_mode ?? "silk");
  const isFocusRunning = useFocusStore((s) =>
    Boolean(s.activeSession || (s.phase === "break" && s.breakRunning)),
  );
  const resolvedMode = normalizeAmbientMode(mode ?? storeMode);

  return (
    <div
      data-testid="ambient-backdrop"
      data-ambient-mode={resolvedMode}
      data-focus-active={isFocusRunning ? "true" : "false"}
      aria-hidden="true"
      className={`ambient-backdrop-root ${
        (resolvedMode === "silk" || resolvedMode === "aurora") && isFocusRunning
          ? "ambient-silk-focus"
          : ""
      } ${className}`}
    >
      {resolvedMode === "silk" && (
        <>
          <div className="ambient-silk-orb-a" />
          <div className="ambient-silk-orb-b" />
          <div className="ambient-silk-orb-c" />
        </>
      )}
      {resolvedMode === "aurora" && (
        <>
          <div className="ambient-aurora-curtain-a" />
          <div className="ambient-aurora-curtain-b" />
        </>
      )}
      {resolvedMode === "dots" && (
        <>
          <div className="ambient-dots-grid" />
          <div className="ambient-dots-beam" />
        </>
      )}
    </div>
  );
}
