import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion, type Transition } from "motion/react";

export const SPRING_SNAPPY: Transition = {
  type: "spring",
  stiffness: 520,
  damping: 34,
};

export const SPRING_SMOOTH: Transition = {
  type: "spring",
  stiffness: 360,
  damping: 30,
};

export const SPRING_BOUNCY: Transition = {
  type: "spring",
  stiffness: 460,
  damping: 22,
};

export const SPRING_LIQUID: Transition = {
  type: "spring",
  stiffness: 320,
  damping: 28,
  mass: 0.9,
};

export interface DeskCalendarFlipProps {
  flipKey: string | number;
  direction: -1 | 1;
  className?: string;
  children: ReactNode;
}

export function DeskCalendarFlip({
  flipKey,
  direction,
  className = "",
  children,
}: DeskCalendarFlipProps) {
  return (
    <div className={className} style={{ perspective: "1200px" }}>
      <AnimatePresence mode="wait" initial={false} custom={direction}>
        <motion.div
          key={flipKey}
          custom={direction}
          initial={{
            opacity: 0,
            rotateX: direction > 0 ? -7 : 7,
            y: direction > 0 ? 14 : -14,
            scale: 0.985,
          }}
          animate={{
            opacity: 1,
            rotateX: 0,
            y: 0,
            scale: 1,
          }}
          exit={{
            opacity: 0,
            rotateX: direction > 0 ? 6 : -6,
            y: direction > 0 ? -10 : 10,
            scale: 0.988,
            transition: { duration: 0.14, ease: "easeIn" },
          }}
          transition={SPRING_LIQUID}
          className="h-full w-full"
          style={{
            transformOrigin: "50% 0%",
            transformStyle: "preserve-3d",
          }}
        >
          {children}
        </motion.div>
      </AnimatePresence>
    </div>
  );
}

export interface RollingClockTextProps {
  value: string;
  className?: string;
  style?: CSSProperties;
  testId?: string;
}

export function RollingClockText({
  value,
  className = "",
  style,
  testId,
}: RollingClockTextProps) {
  return (
    <motion.div
      key={value}
      data-testid={testId}
      initial={{ opacity: 0.65, y: 3 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
      className={className}
      style={style}
    >
      {value}
    </motion.div>
  );
}

const SPARK_RAYS = [
  { angle: 0, dist: 16, r: 2.1, delay: 0 },
  { angle: 45, dist: 13, r: 1.5, delay: 0.02 },
  { angle: 90, dist: 17, r: 2.0, delay: 0.01 },
  { angle: 135, dist: 13, r: 1.4, delay: 0.03 },
  { angle: 180, dist: 16, r: 2.1, delay: 0 },
  { angle: 225, dist: 13, r: 1.5, delay: 0.02 },
  { angle: 270, dist: 17, r: 2.0, delay: 0.01 },
  { angle: 315, dist: 13, r: 1.4, delay: 0.03 },
] as const;

export interface SparkBurstProps {
  /** Increment to fire a one-shot 420ms radial particle burst (0 idle cost). */
  burstKey: number;
  color?: string;
}

export function SparkBurst({
  burstKey,
  color = "var(--accent)",
}: SparkBurstProps) {
  const [visibleKey, setVisibleKey] = useState<number>(0);

  useEffect(() => {
    if (burstKey <= 0) return;
    setVisibleKey(burstKey);
    const timer = window.setTimeout(() => {
      setVisibleKey((cur) => (cur === burstKey ? 0 : cur));
    }, 460);
    return () => window.clearTimeout(timer);
  }, [burstKey]);

  return (
    <AnimatePresence>
      {visibleKey > 0 && (
        <span
          key={visibleKey}
          aria-hidden="true"
          data-testid="spark-burst"
          className="pointer-events-none absolute inset-0 flex items-center justify-center overflow-visible"
        >
          {SPARK_RAYS.map((ray) => {
            const rad = (ray.angle * Math.PI) / 180;
            const tx = Math.cos(rad) * ray.dist;
            const ty = Math.sin(rad) * ray.dist;
            return (
              <motion.span
                key={ray.angle}
                initial={{ x: 0, y: 0, scale: 0.4, opacity: 1 }}
                animate={{ x: tx, y: ty, scale: [0.6, 1.15, 0], opacity: [1, 0.95, 0] }}
                exit={{ opacity: 0 }}
                transition={{
                  duration: 0.4,
                  delay: ray.delay,
                  ease: [0.16, 1, 0.3, 1],
                }}
                className="absolute rounded-full"
                style={{
                  width: `${ray.r * 2}px`,
                  height: `${ray.r * 2}px`,
                  backgroundColor: color,
                  boxShadow: `0 0 6px ${color}`,
                }}
              />
            );
          })}
        </span>
      )}
    </AnimatePresence>
  );
}

export interface AnimatedCheckboxProps {
  checked: boolean;
  onToggle: () => void;
  ariaLabel: string;
  color?: string;
  disabled?: boolean;
  size?: "sm" | "md";
  className?: string;
}

export function AnimatedCheckbox({
  checked,
  onToggle,
  ariaLabel,
  color = "var(--p-none)",
  disabled = false,
  size = "md",
  className = "",
}: AnimatedCheckboxProps) {
  const accentColor = "var(--accent)";
  const dimensionClass = size === "sm" ? "h-4 w-4" : "h-[18px] w-[18px]";
  const iconClass = size === "sm" ? "h-2.5 w-2.5" : "h-3 w-3";
  const prevCheckedRef = useRef(checked);
  const [burstKey, setBurstKey] = useState(0);

  useEffect(() => {
    if (!prevCheckedRef.current && checked) {
      setBurstKey((k) => k + 1);
    }
    prevCheckedRef.current = checked;
  }, [checked]);

  return (
    <motion.button
      type="button"
      disabled={disabled}
      aria-label={ariaLabel}
      onClick={() => {
        if (!checked && !disabled) {
          setBurstKey((k) => k + 1);
        }
        onToggle();
      }}
      whileTap={disabled ? undefined : { scale: 0.84 }}
      transition={SPRING_SNAPPY}
      className={`dida-transition relative flex shrink-0 items-center justify-center rounded-full border-[1.75px] disabled:opacity-40 ${dimensionClass} ${className}`}
      style={{
        borderColor: checked ? accentColor : color,
        backgroundColor: checked ? accentColor : "transparent",
        color: "#fff",
      }}
    >
      <SparkBurst burstKey={burstKey} color={accentColor} />
      <AnimatePresence initial={false}>
        {checked && (
          <motion.span
            key="burst"
            aria-hidden="true"
            initial={{ scale: 0.65, opacity: 0.65 }}
            animate={{ scale: 1.9, opacity: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.36, ease: [0.22, 1, 0.36, 1] }}
            className="pointer-events-none absolute inset-0 rounded-full"
            style={{ border: `2px solid ${accentColor}` }}
          />
        )}
      </AnimatePresence>

      <AnimatePresence initial={false}>
        {checked && (
          <motion.svg
            key="check"
            viewBox="0 0 12 12"
            fill="none"
            className={iconClass}
            aria-hidden="true"
          >
            <motion.path
              d="M2.2 6.3L4.8 8.9L9.8 3.4"
              stroke="currentColor"
              strokeWidth={2.2}
              strokeLinecap="round"
              strokeLinejoin="round"
              initial={{ pathLength: 0, opacity: 0 }}
              animate={{ pathLength: 1, opacity: 1 }}
              exit={{ pathLength: 0, opacity: 0 }}
              transition={SPRING_BOUNCY}
            />
          </motion.svg>
        )}
      </AnimatePresence>
    </motion.button>
  );
}

export interface SpringPopoverProps {
  open: boolean;
  onClose: () => void;
  anchorRef: RefObject<HTMLElement | null>;
  align?: "start" | "end";
  side?: "bottom" | "top";
  portal?: boolean;
  role?: string;
  ariaLabel?: string;
  className?: string;
  children: ReactNode;
}

interface PortalCoords {
  top?: number;
  bottom?: number;
  left: number;
  effectiveSide: "bottom" | "top";
}

function isZeroRect(rect: DOMRect): boolean {
  return (
    rect.width === 0 &&
    rect.height === 0 &&
    rect.top === 0 &&
    rect.left === 0
  );
}

function computePortalCoords(
  anchorEl: HTMLElement | null,
  popoverEl: HTMLElement | null,
  align: "start" | "end",
  preferredSide: "bottom" | "top",
): PortalCoords {
  if (!anchorEl || typeof window === "undefined") {
    return { top: 8, left: 8, effectiveSide: preferredSide };
  }
  const anchorRect = anchorEl.getBoundingClientRect();
  if (isZeroRect(anchorRect)) {
    return { top: 8, left: 8, effectiveSide: preferredSide };
  }

  const popRect = popoverEl?.getBoundingClientRect();
  const width = popRect && popRect.width > 0 ? popRect.width : 160;
  const height = popRect && popRect.height > 0 ? popRect.height : 40;
  const gap = 6;
  const margin = 8;

  const spaceBelow = window.innerHeight - anchorRect.bottom - margin;
  const spaceAbove = anchorRect.top - margin;

  let effectiveSide = preferredSide;
  if (
    preferredSide === "bottom" &&
    spaceBelow < height + gap &&
    spaceAbove > spaceBelow
  ) {
    effectiveSide = "top";
  } else if (
    preferredSide === "top" &&
    spaceAbove < height + gap &&
    spaceBelow > spaceAbove
  ) {
    effectiveSide = "bottom";
  }

  const rawLeft = align === "end" ? anchorRect.right - width : anchorRect.left;
  const maxLeft = Math.max(margin, window.innerWidth - width - margin);
  const left = Math.min(Math.max(margin, rawLeft), maxLeft);

  if (effectiveSide === "top") {
    return {
      bottom: Math.max(margin, window.innerHeight - anchorRect.top + gap),
      left,
      effectiveSide: "top",
    };
  }

  const top = Math.min(
    Math.max(margin, anchorRect.bottom + gap),
    Math.max(margin, window.innerHeight - height - margin),
  );
  return {
    top,
    left,
    effectiveSide: "bottom",
  };
}

export function SpringPopover({
  open,
  onClose,
  anchorRef,
  align = "end",
  side = "bottom",
  portal = true,
  role,
  ariaLabel,
  className = "",
  children,
}: SpringPopoverProps) {
  const popoverRef = useRef<HTMLDivElement>(null);
  const usePortal = portal && typeof document !== "undefined";
  const [coords, setCoords] = useState<PortalCoords>(() => ({
    top: 8,
    left: 8,
    effectiveSide: side,
  }));

  useLayoutEffect(() => {
    if (!open || !usePortal) return;

    const update = () => {
      const next = computePortalCoords(
        anchorRef.current,
        popoverRef.current,
        align,
        side,
      );
      setCoords((prev) =>
        prev.top === next.top &&
        prev.bottom === next.bottom &&
        prev.left === next.left &&
        prev.effectiveSide === next.effectiveSide
          ? prev
          : next,
      );
    };

    const handleScroll = (event: Event) => {
      const target = event.target as Node | null;
      if (target && popoverRef.current?.contains(target)) {
        return;
      }
      const anchorEl = anchorRef.current;
      if (!anchorEl) {
        onClose();
        return;
      }
      const rect = anchorEl.getBoundingClientRect();
      if (!isZeroRect(rect) && (rect.bottom < 0 || rect.top > window.innerHeight)) {
        onClose();
        return;
      }
      update();
    };

    update();
    window.addEventListener("resize", update);
    window.addEventListener("scroll", handleScroll, true);

    let ro: ResizeObserver | undefined;
    if (typeof ResizeObserver !== "undefined" && popoverRef.current) {
      ro = new ResizeObserver(update);
      ro.observe(popoverRef.current);
    }

    return () => {
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", handleScroll, true);
      ro?.disconnect();
    };
  }, [open, usePortal, anchorRef, align, side, onClose]);

  useEffect(() => {
    if (!open) return;

    function handlePointerDown(event: MouseEvent | PointerEvent) {
      const target = event.target as Node | null;
      if (!target) return;
      if (popoverRef.current?.contains(target)) return;
      if (anchorRef.current?.contains(target)) return;
      onClose();
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        event.stopPropagation();
        event.stopImmediatePropagation();
        onClose();
      }
    }

    window.addEventListener("pointerdown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown, true);
    return () => {
      window.removeEventListener("pointerdown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown, true);
    };
  }, [open, onClose, anchorRef]);

  const effectiveSide = usePortal ? coords.effectiveSide : side;
  const positionClass = usePortal
    ? "fixed z-[1000]"
    : `absolute z-50 ${
        effectiveSide === "top" ? "bottom-full mb-1.5" : "top-full mt-1.5"
      } ${align === "start" ? "left-0" : "right-0"}`;

  const popoverStyle: CSSProperties = {
    ...(usePortal
      ? {
          top: coords.top,
          bottom: coords.bottom,
          left: coords.left,
        }
      : {}),
    borderRadius: "var(--radius-control)",
    backgroundColor: "var(--bg-elevated)",
    border: "1px solid var(--border-strong)",
    boxShadow: "var(--shadow-elevated)",
    backdropFilter: "blur(var(--blur-radius)) saturate(145%)",
    WebkitBackdropFilter: "blur(var(--blur-radius)) saturate(145%)",
  };

  const content = (
    <AnimatePresence>
      {open && (
        <motion.div
          ref={popoverRef}
          role={role}
          aria-label={ariaLabel}
          data-side={effectiveSide}
          onClick={(e) => e.stopPropagation()}
          initial={{
            opacity: 0,
            scale: 0.92,
            y: effectiveSide === "top" ? 6 : -6,
          }}
          animate={{
            opacity: 1,
            scale: 1,
            y: 0,
          }}
          exit={{
            opacity: 0,
            scale: 0.94,
            y: effectiveSide === "top" ? 4 : -4,
          }}
          transition={SPRING_SNAPPY}
          className={`${positionClass} ${className}`}
          style={popoverStyle}
        >
          {children}
        </motion.div>
      )}
    </AnimatePresence>
  );

  return usePortal ? createPortal(content, document.body) : content;
}

export interface SmoothCollapseProps {
  open: boolean;
  className?: string;
  children: ReactNode;
}

export function SmoothCollapse({
  open,
  className = "",
  children,
}: SmoothCollapseProps) {
  return (
    <AnimatePresence initial={false}>
      {open && (
        <motion.div
          key="collapse-content"
          initial={{ height: 0, opacity: 0 }}
          animate={{ height: "auto", opacity: 1 }}
          exit={{
            height: 0,
            opacity: 0,
            transition: { duration: 0.14, ease: [0.22, 1, 0.36, 1] },
          }}
          transition={SPRING_SMOOTH}
          style={{ overflow: "hidden" }}
          className={className}
        >
          {children}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
