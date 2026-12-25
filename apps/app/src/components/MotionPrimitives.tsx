import { useEffect, useRef, type ReactNode, type RefObject } from "react";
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

  return (
    <motion.button
      type="button"
      disabled={disabled}
      aria-label={ariaLabel}
      onClick={onToggle}
      whileTap={disabled ? undefined : { scale: 0.84 }}
      transition={SPRING_SNAPPY}
      className={`dida-transition relative flex shrink-0 items-center justify-center rounded-full border-[1.75px] disabled:opacity-40 ${dimensionClass} ${className}`}
      style={{
        borderColor: checked ? accentColor : color,
        backgroundColor: checked ? accentColor : "transparent",
        color: "#fff",
      }}
    >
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
  role?: string;
  ariaLabel?: string;
  className?: string;
  children: ReactNode;
}

export function SpringPopover({
  open,
  onClose,
  anchorRef,
  align = "end",
  side = "bottom",
  role,
  ariaLabel,
  className = "",
  children,
}: SpringPopoverProps) {
  const popoverRef = useRef<HTMLDivElement>(null);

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

  const positionClass =
    `${side === "top" ? "bottom-full mb-1.5" : "top-full mt-1.5"} ` +
    `${align === "start" ? "left-0" : "right-0"}`;

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          ref={popoverRef}
          role={role}
          aria-label={ariaLabel}
          onClick={(e) => e.stopPropagation()}
          initial={{
            opacity: 0,
            scale: 0.92,
            y: side === "top" ? 6 : -6,
          }}
          animate={{
            opacity: 1,
            scale: 1,
            y: 0,
          }}
          exit={{
            opacity: 0,
            scale: 0.94,
            y: side === "top" ? 4 : -4,
          }}
          transition={SPRING_SNAPPY}
          className={`absolute z-50 ${positionClass} ${className}`}
          style={{
            borderRadius: "var(--radius-control)",
            backgroundColor: "var(--bg-elevated)",
            border: "1px solid var(--border-strong)",
            boxShadow: "var(--shadow-elevated)",
            backdropFilter: "blur(var(--blur-radius)) saturate(145%)",
            WebkitBackdropFilter: "blur(var(--blur-radius)) saturate(145%)",
          }}
        >
          {children}
        </motion.div>
      )}
    </AnimatePresence>
  );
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
          exit={{ height: 0, opacity: 0 }}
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
