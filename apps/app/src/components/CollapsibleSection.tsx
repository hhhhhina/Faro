import { useEffect, useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";
import { SmoothCollapse } from "./MotionPrimitives";

const STORAGE_PREFIX = "faro:collapse:";

function readPersistedOpen(sectionId: string, fallback: boolean): boolean {
  try {
    if (typeof window === "undefined" || !window.localStorage) {
      return fallback;
    }
    const raw = window.localStorage.getItem(`${STORAGE_PREFIX}${sectionId}`);
    if (raw === "1") return true;
    if (raw === "0") return false;
  } catch {
    // Storage may be unavailable in restricted webviews.
  }
  return fallback;
}

function writePersistedOpen(sectionId: string, open: boolean): void {
  try {
    if (typeof window === "undefined" || !window.localStorage) return;
    window.localStorage.setItem(`${STORAGE_PREFIX}${sectionId}`, open ? "1" : "0");
  } catch {
    // Ignore persistence errors so toggling still works in-memory.
  }
}

export interface CollapsibleSectionProps {
  sectionId: string;
  title: ReactNode;
  badge?: ReactNode;
  defaultOpen?: boolean;
  rightSlot?: ReactNode;
  className?: string;
  headerClassName?: string;
  bodyClassName?: string;
  children: ReactNode;
}

export function CollapsibleSection({
  sectionId,
  title,
  badge,
  defaultOpen = false,
  rightSlot,
  className = "",
  headerClassName = "",
  bodyClassName = "",
  children,
}: CollapsibleSectionProps) {
  const [open, setOpen] = useState<boolean>(() =>
    readPersistedOpen(sectionId, defaultOpen),
  );

  useEffect(() => {
    setOpen(readPersistedOpen(sectionId, defaultOpen));
  }, [sectionId, defaultOpen]);

  function handleToggle() {
    setOpen((prev) => {
      const next = !prev;
      writePersistedOpen(sectionId, next);
      return next;
    });
  }

  return (
    <div className={className}>
      <div className={`flex items-center justify-between gap-2 ${headerClassName}`}>
        <button
          type="button"
          data-section-id={sectionId}
          aria-expanded={open}
          onClick={handleToggle}
          className="faro-transition group flex min-w-0 flex-1 items-center gap-1.5 rounded-lg py-1 text-left hover:opacity-90"
        >
          <ChevronRight
            size={13}
            className="shrink-0 transition-transform duration-[240ms] ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none"
            style={{
              color: "var(--text-tertiary)",
              transform: open ? "rotate(90deg)" : "rotate(0deg)",
            }}
          />
          <span
            className="truncate text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            {title}
          </span>
          {badge !== undefined && badge !== null && badge !== false && (
            <span
              className="shrink-0 rounded-full px-1.5 py-0.5 text-[0.625rem] font-medium tabular-nums"
              style={{
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-secondary)",
              }}
            >
              {badge}
            </span>
          )}
        </button>
        {rightSlot && <div className="shrink-0">{rightSlot}</div>}
      </div>

      <SmoothCollapse open={open} className={bodyClassName}>
        {children}
      </SmoothCollapse>
    </div>
  );
}
