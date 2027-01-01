import { useEffect, useRef, useState, type ReactNode } from "react";
import { ChevronDown, Pin, PinOff } from "lucide-react";

export type BubbleVisualState = "icon" | "summary" | "expanded";

export interface AdaptiveBubbleProps {
  id: string;
  title: string;
  icon: ReactNode;
  itemCount: number;
  actionableCount: number;
  summaryText: string;
  pinned?: boolean;
  onTogglePin?: () => void;
  onNavigate?: () => void;
  className?: string;
  children: ReactNode;
}

const NARROW_WIDTH_PX = 220;

export function AdaptiveBubble({
  id,
  title,
  icon,
  itemCount,
  actionableCount,
  summaryText,
  pinned,
  onTogglePin,
  onNavigate,
  className = "",
  children,
}: AdaptiveBubbleProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [narrowContainer, setNarrowContainer] = useState(false);
  const [tempExpanded, setTempExpanded] = useState(false);

  useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof ResizeObserver === "undefined") {
      return;
    }

    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (!entry) return;
      const width = entry.contentRect.width;
      if (width <= 0) return;
      const isNarrow = width < NARROW_WIDTH_PX;
      setNarrowContainer((prev) => (prev === isNarrow ? prev : isNarrow));
    });

    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const isPinned = Boolean(pinned);
  const visualState: BubbleVisualState =
    isPinned || tempExpanded
      ? "expanded"
      : itemCount === 0 && actionableCount === 0
        ? "icon"
        : actionableCount > 0 && !narrowContainer
          ? "expanded"
          : "summary";

  function handleTogglePin() {
    if (onTogglePin) {
      setTempExpanded(false);
      onTogglePin();
    } else {
      setTempExpanded((prev) => !prev);
    }
  }

  function handlePrimaryClick() {
    if (onNavigate) {
      onNavigate();
    } else if (visualState !== "expanded") {
      setTempExpanded(true);
    }
  }

  const pinLabel = onTogglePin
    ? isPinned
      ? `取消固定 ${title}`
      : `固定展开 ${title}`
    : tempExpanded
      ? `收起 ${title}`
      : `展开 ${title}`;

  if (visualState === "icon") {
    return (
      <div
        ref={containerRef}
        data-testid={`adaptive-bubble-${id}`}
        data-bubble-state={visualState}
        className={`glass-card faro-transition inline-flex w-full items-center justify-between gap-2 rounded-full px-3 py-1.5 ${className}`}
      >
        <button
          type="button"
          onClick={handlePrimaryClick}
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
        >
          <span
            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent)",
            }}
          >
            {icon}
          </span>
          <span
            className="truncate text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            {title}
          </span>
          <span
            className="h-1.5 w-1.5 shrink-0 rounded-full opacity-45"
            style={{ backgroundColor: "var(--text-tertiary)" }}
            aria-hidden="true"
          />
          <span
            className="truncate text-[0.6875rem]"
            style={{ color: "var(--text-tertiary)" }}
          >
            暂无
          </span>
        </button>

        <button
          type="button"
          aria-label={pinLabel}
          aria-pressed={isPinned || tempExpanded}
          onClick={handleTogglePin}
          className="faro-transition cloudy-press-icon flex h-6 w-6 shrink-0 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
          style={{ color: "var(--text-tertiary)" }}
        >
          {onTogglePin ? <Pin size={12} /> : <ChevronDown size={13} />}
        </button>
      </div>
    );
  }

  if (visualState === "summary") {
    return (
      <div
        ref={containerRef}
        data-testid={`adaptive-bubble-${id}`}
        data-bubble-state={visualState}
        className={`glass-card faro-transition flex w-full flex-col gap-1.5 p-3 ${className}`}
      >
        <div className="flex items-center justify-between gap-2">
          <button
            type="button"
            onClick={handlePrimaryClick}
            className="flex min-w-0 flex-1 items-center gap-2 text-left hover:opacity-90"
          >
            <span
              className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full"
              style={{
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent)",
              }}
            >
              {icon}
            </span>
            <span
              className="truncate text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              {title}
            </span>
          </button>

          <button
            type="button"
            aria-label={pinLabel}
            aria-pressed={isPinned || tempExpanded}
            onClick={handleTogglePin}
            className="faro-transition cloudy-press-icon flex h-6 w-6 shrink-0 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-tertiary)" }}
          >
            {onTogglePin ? <Pin size={12} /> : <ChevronDown size={13} />}
          </button>
        </div>

        <button
          type="button"
          onClick={handleTogglePin}
          className="line-clamp-2 text-left text-[0.75rem] leading-snug hover:opacity-90"
          style={{ color: "var(--text-secondary)" }}
        >
          {summaryText}
        </button>
      </div>
    );
  }

  return (
    <div
      ref={containerRef}
      data-testid={`adaptive-bubble-${id}`}
      data-bubble-state={visualState}
      className={`glass-card faro-transition flex w-full flex-col gap-2.5 p-3 ${className}`}
    >
      <div className="flex items-center justify-between gap-2">
        <button
          type="button"
          onClick={handlePrimaryClick}
          className="flex min-w-0 flex-1 items-center gap-2 text-left hover:opacity-90"
        >
          <span
            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent)",
            }}
          >
            {icon}
          </span>
          <span
            className="truncate text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            {title}
          </span>
          <span
            className="truncate text-[0.6875rem] tabular-nums"
            style={{ color: "var(--text-tertiary)" }}
          >
            {summaryText}
          </span>
        </button>

        <button
          type="button"
          aria-label={pinLabel}
          aria-pressed={isPinned || tempExpanded}
          onClick={handleTogglePin}
          className="faro-transition cloudy-press-icon flex h-6 w-6 shrink-0 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
          style={{
            color: isPinned ? "var(--accent)" : "var(--text-tertiary)",
            backgroundColor: isPinned ? "var(--accent-soft)" : undefined,
          }}
        >
          {isPinned ? <PinOff size={12} /> : <Pin size={12} />}
        </button>
      </div>

      <div className="min-w-0">{children}</div>
    </div>
  );
}
