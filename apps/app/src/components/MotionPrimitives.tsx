import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import {
  AnimatePresence,
  motion,
  useReducedMotion,
  type Transition,
  type Variants,
} from "motion/react";
import type { AnimationLevel, LootRarity } from "../lib/api";
import { usePreferencesStore } from "../stores/preferencesStore";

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

export interface MotionProfile {
  effectiveLevel: AnimationLevel;
  transition: Transition;
  exitDuration: number;
  pageOffsetPx: number;
  pageScale: number;
  dayFlipDeg: number;
  monthSlidePx: number;
  showFoldShadow: boolean;
}

export function resolveMotionProfile(
  level: AnimationLevel,
  reducedMotion = false,
): MotionProfile {
  if (reducedMotion || level === "minimal") {
    return {
      effectiveLevel: "minimal",
      transition: { duration: 0.12, ease: "easeOut" },
      exitDuration: 0.1,
      pageOffsetPx: 0,
      pageScale: 1,
      dayFlipDeg: 0,
      monthSlidePx: 0,
      showFoldShadow: false,
    };
  }
  if (level === "vivid") {
    return {
      effectiveLevel: "vivid",
      transition: { type: "spring", stiffness: 310, damping: 24, mass: 0.9 },
      exitDuration: 0.13,
      pageOffsetPx: 30,
      pageScale: 0.972,
      dayFlipDeg: 28,
      monthSlidePx: 40,
      showFoldShadow: true,
    };
  }
  return {
    effectiveLevel: "smooth",
    transition: { type: "spring", stiffness: 340, damping: 32, mass: 0.85 },
    exitDuration: 0.11,
    pageOffsetPx: 18,
    pageScale: 0.988,
    dayFlipDeg: 16,
    monthSlidePx: 26,
    showFoldShadow: true,
  };
}

export const VIEW_ROUTE_ORDER: Record<string, number> = {
  tasks: 0,
  inbox: 0,
  today: 0,
  next7: 0,
  list: 0,
  tag: 0,
  habits: 0,
  "task-scope": 0,
  calendar: 1,
  eisenhower: 2,
  pomodoro: 3,
  wishes: 4,
  completed: 5,
  trash: 6,
};

export function getViewOrderIndex(viewKey: string): number {
  const baseKey = viewKey.includes(":") ? viewKey.split(":", 1)[0] : viewKey;
  return VIEW_ROUTE_ORDER[baseKey] ?? 0;
}

export interface DeskCalendarFlipProps {
  flipKey: string | number;
  direction: -1 | 1;
  variant?: "day" | "month";
  animationLevel?: AnimationLevel;
  className?: string;
  children: ReactNode;
}

export function createPageTransitionVariants(profile: MotionProfile): Variants {
  const isMinimal = profile.effectiveLevel === "minimal";
  const exitOffset = Math.round(profile.pageOffsetPx * 0.55);
  return {
    initial: (dir: -1 | 1 = 1) =>
      isMinimal
        ? { opacity: 0 }
        : {
            opacity: 0,
            x: dir * profile.pageOffsetPx,
            scale: profile.pageScale,
          },
    animate: { opacity: 1, x: 0, scale: 1 },
    exit: (dir: -1 | 1 = 1) =>
      isMinimal
        ? {
            opacity: 0,
            transition: { duration: profile.exitDuration, ease: "easeOut" },
          }
        : {
            opacity: 0,
            x: -dir * exitOffset,
            scale: profile.pageScale,
            transition: { duration: profile.exitDuration, ease: "easeIn" },
          },
  };
}

export function createDayFlipVariants(profile: MotionProfile): Variants {
  const isMinimal = profile.effectiveLevel === "minimal";
  const enterY = Math.round(profile.pageOffsetPx * 0.75);
  const exitY = Math.round(profile.pageOffsetPx * 0.55);
  return {
    initial: (dir: -1 | 1 = 1) =>
      isMinimal
        ? { opacity: 0 }
        : {
            opacity: 0,
            rotateX: dir > 0 ? -profile.dayFlipDeg : profile.dayFlipDeg,
            y: dir > 0 ? enterY : -enterY,
            scale: profile.pageScale,
          },
    animate: { opacity: 1, rotateX: 0, y: 0, scale: 1 },
    exit: (dir: -1 | 1 = 1) =>
      isMinimal
        ? {
            opacity: 0,
            transition: { duration: profile.exitDuration, ease: "easeOut" },
          }
        : {
            opacity: 0,
            rotateX:
              dir > 0 ? profile.dayFlipDeg * 0.75 : -profile.dayFlipDeg * 0.75,
            y: dir > 0 ? -exitY : exitY,
            scale: profile.pageScale,
            transition: { duration: profile.exitDuration, ease: "easeIn" },
          },
  };
}

export function createDayFoldShadowVariants(profile: MotionProfile): Variants {
  return {
    initial: (dir: -1 | 1 = 1) => ({
      opacity: 0.22,
      rotate: dir > 0 ? 0 : 180,
    }),
    animate: (dir: -1 | 1 = 1) => ({
      opacity: 0,
      rotate: dir > 0 ? 0 : 180,
    }),
    exit: (dir: -1 | 1 = 1) => ({
      opacity: 0.14,
      rotate: dir > 0 ? 0 : 180,
      transition: { duration: profile.exitDuration, ease: "easeIn" },
    }),
  };
}

export function createMonthSlideVariants(profile: MotionProfile): Variants {
  const isMinimal = profile.effectiveLevel === "minimal";
  const exitOffset = Math.round(profile.monthSlidePx * 0.65);
  return {
    initial: (dir: -1 | 1 = 1) =>
      isMinimal
        ? { opacity: 0 }
        : {
            opacity: 0,
            x: dir * profile.monthSlidePx,
            scale: profile.pageScale,
          },
    animate: { opacity: 1, x: 0, scale: 1 },
    exit: (dir: -1 | 1 = 1) =>
      isMinimal
        ? {
            opacity: 0,
            transition: { duration: profile.exitDuration, ease: "easeOut" },
          }
        : {
            opacity: 0,
            x: -dir * exitOffset,
            scale: profile.pageScale,
            transition: { duration: profile.exitDuration, ease: "easeIn" },
          },
  };
}

export function DeskCalendarFlip({
  flipKey,
  direction,
  variant = "day",
  animationLevel,
  className = "",
  children,
}: DeskCalendarFlipProps) {
  const storeAnimationLevel = usePreferencesStore(
    (s) => s.preferences.animation_level,
  );
  const prefersReducedMotion = Boolean(useReducedMotion());
  const profile = resolveMotionProfile(
    animationLevel ?? storeAnimationLevel,
    prefersReducedMotion,
  );

  const monthVariants = useMemo(
    () => createMonthSlideVariants(profile),
    [profile.effectiveLevel, profile.monthSlidePx, profile.pageScale, profile.exitDuration],
  );
  const dayVariants = useMemo(
    () => createDayFlipVariants(profile),
    [
      profile.effectiveLevel,
      profile.dayFlipDeg,
      profile.pageOffsetPx,
      profile.pageScale,
      profile.exitDuration,
    ],
  );
  const foldShadowVariants = useMemo(
    () => createDayFoldShadowVariants(profile),
    [profile.exitDuration],
  );

  if (variant === "month") {
    return (
      <div className={className}>
        <AnimatePresence mode="wait" initial={false} custom={direction}>
          <motion.div
            key={flipKey}
            custom={direction}
            variants={monthVariants}
            initial="initial"
            animate="animate"
            exit="exit"
            transition={profile.transition}
            className="h-full w-full"
          >
            {children}
          </motion.div>
        </AnimatePresence>
      </div>
    );
  }

  return (
    <div className={className} style={{ perspective: "1400px" }}>
      <AnimatePresence mode="wait" initial={false} custom={direction}>
        <motion.div
          key={flipKey}
          custom={direction}
          variants={dayVariants}
          initial="initial"
          animate="animate"
          exit="exit"
          transition={profile.transition}
          className="relative h-full w-full"
          style={{
            transformOrigin: "50% 0%",
            transformStyle: "preserve-3d",
          }}
        >
          {children}
          {profile.showFoldShadow && (
            <motion.div
              aria-hidden="true"
              custom={direction}
              variants={foldShadowVariants}
              transition={{ duration: 0.34, ease: [0.22, 1, 0.36, 1] }}
              className="pointer-events-none absolute inset-0 rounded-[inherit]"
              style={{
                background:
                  "linear-gradient(180deg, rgba(15, 23, 42, 0.22) 0%, rgba(15, 23, 42, 0.04) 45%, transparent 100%)",
              }}
            />
          )}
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
      className={`faro-transition relative flex shrink-0 items-center justify-center rounded-full border-[1.75px] disabled:opacity-40 ${dimensionClass} ${className}`}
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

const LOOT_PARTICLE_MAP: Record<
  LootRarity,
  ReadonlyArray<{ angle: number; dist: number; size: number; color: string; delay: number }>
> = {
  common: [
    { angle: 0, dist: 24, size: 4, color: "var(--accent)", delay: 0 },
    { angle: 45, dist: 20, size: 3.5, color: "#38bdf8", delay: 0.02 },
    { angle: 90, dist: 24, size: 4, color: "var(--accent)", delay: 0.01 },
    { angle: 135, dist: 19, size: 3, color: "#60a5fa", delay: 0.03 },
    { angle: 180, dist: 24, size: 4, color: "var(--accent)", delay: 0 },
    { angle: 225, dist: 20, size: 3.5, color: "#38bdf8", delay: 0.02 },
    { angle: 270, dist: 24, size: 4, color: "var(--accent)", delay: 0.01 },
    { angle: 315, dist: 19, size: 3, color: "#60a5fa", delay: 0.03 },
  ],
  rare: [
    { angle: 0, dist: 34, size: 5, color: "#f59e0b", delay: 0 },
    { angle: 30, dist: 28, size: 4, color: "#fde047", delay: 0.02 },
    { angle: 60, dist: 35, size: 5, color: "#fbbf24", delay: 0.01 },
    { angle: 90, dist: 30, size: 4.5, color: "#f59e0b", delay: 0.03 },
    { angle: 120, dist: 36, size: 5, color: "#fde047", delay: 0.01 },
    { angle: 150, dist: 28, size: 4, color: "#fb923c", delay: 0.02 },
    { angle: 180, dist: 34, size: 5, color: "#f59e0b", delay: 0 },
    { angle: 210, dist: 28, size: 4, color: "#fde047", delay: 0.02 },
    { angle: 240, dist: 35, size: 5, color: "#fbbf24", delay: 0.01 },
    { angle: 270, dist: 30, size: 4.5, color: "#f59e0b", delay: 0.03 },
    { angle: 300, dist: 36, size: 5, color: "#fde047", delay: 0.01 },
    { angle: 330, dist: 28, size: 4, color: "#fb923c", delay: 0.02 },
  ],
  epic: [
    { angle: 0, dist: 44, size: 6, color: "#a855f7", delay: 0 },
    { angle: 24, dist: 36, size: 4.5, color: "#ec4899", delay: 0.02 },
    { angle: 48, dist: 46, size: 5.5, color: "#f59e0b", delay: 0.01 },
    { angle: 72, dist: 38, size: 5, color: "#10b981", delay: 0.03 },
    { angle: 96, dist: 44, size: 6, color: "#06b6d4", delay: 0.01 },
    { angle: 120, dist: 36, size: 4.5, color: "#6366f1", delay: 0.02 },
    { angle: 144, dist: 46, size: 5.5, color: "#ec4899", delay: 0 },
    { angle: 168, dist: 38, size: 5, color: "#fde047", delay: 0.03 },
    { angle: 192, dist: 44, size: 6, color: "#a855f7", delay: 0.01 },
    { angle: 216, dist: 36, size: 4.5, color: "#10b981", delay: 0.02 },
    { angle: 240, dist: 46, size: 5.5, color: "#f59e0b", delay: 0.01 },
    { angle: 264, dist: 38, size: 5, color: "#38bdf8", delay: 0.03 },
    { angle: 288, dist: 44, size: 6, color: "#ec4899", delay: 0 },
    { angle: 312, dist: 36, size: 4.5, color: "#a855f7", delay: 0.02 },
    { angle: 336, dist: 46, size: 5.5, color: "#fde047", delay: 0.01 },
  ],
};

export interface TieredLootBurstProps {
  /** Increment to play a one-shot 460-650ms SVG/Motion particle burst (0 idle GPU). */
  burstKey: number;
  rarity: LootRarity;
}

export function TieredLootBurst({ burstKey, rarity }: TieredLootBurstProps) {
  const [activeKey, setActiveKey] = useState(0);
  const durationMs = rarity === "epic" ? 650 : rarity === "rare" ? 560 : 460;

  useEffect(() => {
    if (burstKey <= 0) return;
    setActiveKey(burstKey);
    const timer = window.setTimeout(() => {
      setActiveKey((cur) => (cur === burstKey ? 0 : cur));
    }, durationMs);
    return () => window.clearTimeout(timer);
  }, [burstKey, durationMs]);

  const particles = LOOT_PARTICLE_MAP[rarity];

  return (
    <AnimatePresence>
      {activeKey > 0 && (
        <span
          key={activeKey}
          aria-hidden="true"
          data-testid="tiered-loot-burst"
          data-rarity={rarity}
          className="pointer-events-none absolute inset-0 flex items-center justify-center overflow-visible"
        >
          {/* Expanding ring(s) for Rare & Epic */}
          {rarity !== "common" && (
            <motion.span
              initial={{ scale: 0.45, opacity: 0.9 }}
              animate={{ scale: rarity === "epic" ? 2.5 : 2.05, opacity: 0 }}
              exit={{ opacity: 0 }}
              transition={{ duration: durationMs / 1000, ease: [0.16, 1, 0.3, 1] }}
              className="absolute h-10 w-10 rounded-full"
              style={{
                border:
                  rarity === "epic"
                    ? "2px solid #c084fc"
                    : "2px solid #f59e0b",
              }}
            />
          )}
          {rarity === "rare" && (
            <motion.span
              initial={{ scale: 0.3, opacity: 0.75 }}
              animate={{ scale: 1.65, opacity: 0 }}
              exit={{ opacity: 0 }}
              transition={{
                duration: 0.48,
                delay: 0.06,
                ease: [0.16, 1, 0.3, 1],
              }}
              className="absolute h-9 w-9 rounded-full"
              style={{ border: "1.5px solid #fde047" }}
            />
          )}
          {rarity === "epic" && (
            <motion.span
              initial={{ scale: 0.3, opacity: 0.85, rotate: 0 }}
              animate={{ scale: 2.1, opacity: 0, rotate: 90 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.62, delay: 0.05, ease: [0.16, 1, 0.3, 1] }}
              className="absolute h-10 w-10 rounded-lg"
              style={{
                border: "1.5px solid #f472b6",
              }}
            />
          )}

          {particles.map((p, idx) => {
            const rad = (p.angle * Math.PI) / 180;
            const tx = Math.cos(rad) * p.dist;
            const ty = Math.sin(rad) * p.dist;
            return (
              <motion.span
                key={`${rarity}-${idx}`}
                initial={{ x: 0, y: 0, scale: 0.3, opacity: 1, rotate: 0 }}
                animate={{
                  x: tx,
                  y: ty,
                  scale: [0.5, 1.2, 0],
                  opacity: [1, 0.95, 0],
                  rotate: rarity === "epic" ? 135 : 45,
                }}
                exit={{ opacity: 0 }}
                transition={{
                  duration: (durationMs - 60) / 1000,
                  delay: p.delay,
                  ease: [0.16, 1, 0.3, 1],
                }}
                className="absolute"
                style={{
                  width: `${p.size}px`,
                  height: `${p.size}px`,
                  borderRadius: rarity === "epic" ? "2px" : "999px",
                  backgroundColor: p.color,
                }}
              />
            );
          })}
        </span>
      )}
    </AnimatePresence>
  );
}

const SHIELD_SHARDS = [
  { x: -16, y: -12, rot: -42 },
  { x: 16, y: -10, rot: 38 },
  { x: -12, y: 14, rot: -65 },
  { x: 14, y: 12, rot: 54 },
] as const;

export interface ShieldCrackEffectProps {
  cracked: boolean;
  triggerKey: number;
  size?: number;
}

export function ShieldCrackEffect({
  cracked,
  triggerKey,
  size = 28,
}: ShieldCrackEffectProps) {
  const [shardKey, setShardKey] = useState(0);

  useEffect(() => {
    if (triggerKey <= 0) return;
    setShardKey(triggerKey);
    const timer = window.setTimeout(() => {
      setShardKey((cur) => (cur === triggerKey ? 0 : cur));
    }, 560);
    return () => window.clearTimeout(timer);
  }, [triggerKey]);

  return (
    <span
      data-testid="boss-shield-icon"
      data-cracked={cracked ? "true" : "false"}
      className="relative inline-flex items-center justify-center"
      style={{ width: `${size}px`, height: `${size}px` }}
    >
      <motion.svg
        width={size}
        height={size}
        viewBox="0 0 28 28"
        fill="none"
        animate={cracked ? { scale: [1, 1.15, 1] } : { scale: 1 }}
        transition={{ duration: 0.36, ease: [0.22, 1, 0.36, 1] }}
        aria-hidden="true"
      >
        <path
          d="M14 2.5L23.5 6.2V13.4C23.5 19.1 19.4 23.6 14 25.5C8.6 23.6 4.5 19.1 4.5 13.4V6.2L14 2.5Z"
          fill={cracked ? "rgba(16, 185, 129, 0.16)" : "rgba(244, 63, 94, 0.16)"}
          stroke={cracked ? "#10b981" : "#f43f5e"}
          strokeWidth="1.8"
          strokeLinejoin="round"
        />
        {cracked ? (
          <motion.path
            d="M14 5L11.5 11.5L16.5 14L12.5 22.5"
            stroke="#10b981"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
            initial={{ pathLength: 0, opacity: 0 }}
            animate={{ pathLength: 1, opacity: 1 }}
            transition={{ duration: 0.35, ease: [0.22, 1, 0.36, 1] }}
          />
        ) : (
          <path
            d="M14 8V15M14 18.5H14.01"
            stroke="#f43f5e"
            strokeWidth="2"
            strokeLinecap="round"
          />
        )}
      </motion.svg>

      <AnimatePresence>
        {shardKey > 0 && (
          <span
            key={shardKey}
            data-testid="shield-crack-shards"
            aria-hidden="true"
            className="pointer-events-none absolute inset-0 flex items-center justify-center overflow-visible"
          >
            {SHIELD_SHARDS.map((shard, idx) => (
              <motion.span
                key={idx}
                initial={{ x: 0, y: 0, opacity: 1, scale: 0.9, rotate: 0 }}
                animate={{
                  x: shard.x,
                  y: shard.y,
                  opacity: 0,
                  scale: 0.25,
                  rotate: shard.rot,
                }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.5, ease: [0.16, 1, 0.3, 1] }}
                className="absolute h-2 w-1.5 rounded-[1px]"
                style={{ backgroundColor: "#fb7185" }}
              />
            ))}
          </span>
        )}
      </AnimatePresence>
    </span>
  );
}
