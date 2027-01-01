import { useCallback, useRef, useState } from "react";
import { motion } from "motion/react";
import { Flag } from "lucide-react";
import type { Priority } from "../lib/api";
import { SPRING_SNAPPY, SpringPopover } from "./MotionPrimitives";

export const PRIORITY_OPTIONS: ReadonlyArray<{
  value: Priority;
  label: string;
  color: string;
  softBg: string;
}> = [
  {
    value: "none",
    label: "无",
    color: "var(--p-none)",
    softBg: "var(--bg-hover)",
  },
  {
    value: "low",
    label: "低",
    color: "var(--p-low)",
    softBg: "rgba(59, 130, 246, 0.12)",
  },
  {
    value: "medium",
    label: "中",
    color: "var(--p-medium)",
    softBg: "rgba(245, 158, 11, 0.13)",
  },
  {
    value: "high",
    label: "高",
    color: "var(--p-high)",
    softBg: "rgba(239, 68, 68, 0.12)",
  },
];

export const PRIORITY_LABEL: Record<Priority, string> = {
  none: "无",
  low: "低",
  medium: "中",
  high: "高",
};

export const PRIORITY_COLOR: Record<Priority, string> = {
  none: "var(--p-none)",
  low: "var(--p-low)",
  medium: "var(--p-medium)",
  high: "var(--p-high)",
};

export interface PriorityPickerProps {
  value: Priority;
  onChange: (p: Priority) => void;
  disabled?: boolean;
  compact?: boolean;
  triggerLabel?: string;
}

export function PriorityPicker({
  value,
  onChange,
  disabled = false,
  compact = false,
  triggerLabel,
}: PriorityPickerProps) {
  const [open, setOpen] = useState(false);
  const anchorRef = useRef<HTMLButtonElement>(null);

  const current =
    PRIORITY_OPTIONS.find((opt) => opt.value === value) ?? PRIORITY_OPTIONS[0];
  const isUnsetCompact = compact && value === "none";

  const handleClose = useCallback(() => {
    setOpen(false);
  }, []);

  return (
    <div className="relative inline-flex shrink-0 items-center">
      <motion.button
        ref={anchorRef}
        type="button"
        disabled={disabled}
        whileTap={disabled ? undefined : { scale: 0.92 }}
        transition={SPRING_SNAPPY}
        aria-label={triggerLabel ?? `优先级：${current.label}`}
        aria-haspopup="true"
        aria-expanded={open}
        title={`优先级：${current.label}`}
        onClick={(e) => {
          e.stopPropagation();
          if (!disabled) {
            setOpen((prev) => !prev);
          }
        }}
        className={`faro-transition inline-flex items-center gap-1 rounded-lg font-medium disabled:opacity-40 ${
          compact
            ? isUnsetCompact
              ? `h-7 w-7 justify-center ${
                  open
                    ? "opacity-100"
                    : "opacity-45 group-hover:opacity-100 focus:opacity-100"
                } hover:bg-black/5 dark:hover:bg-white/10`
              : "px-2 py-0.5 text-[0.6875rem]"
            : "px-2.5 py-1 text-xs"
        }`}
        style={{
          color: current.color,
          backgroundColor: isUnsetCompact ? "transparent" : current.softBg,
          border:
            open && !isUnsetCompact
              ? `1px solid ${current.color}`
              : "1px solid transparent",
        }}
      >
        <Flag
          size={12}
          fill={value === "none" ? "none" : "currentColor"}
        />
        {!isUnsetCompact && <span>{current.label}</span>}
      </motion.button>

      <SpringPopover
        open={open}
        onClose={handleClose}
        anchorRef={anchorRef}
        align="end"
        side="bottom"
        role="group"
        ariaLabel="选择优先级"
        className="p-1"
      >
        <div className="flex items-center gap-0.5 whitespace-nowrap">
          {PRIORITY_OPTIONS.map((opt) => {
            const selected = opt.value === value;
            return (
              <motion.button
                key={opt.value}
                type="button"
                aria-pressed={selected}
                whileTap={{ scale: 0.92 }}
                transition={SPRING_SNAPPY}
                onClick={(e) => {
                  e.stopPropagation();
                  onChange(opt.value);
                  setOpen(false);
                }}
                className="faro-transition inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium hover:bg-black/5 dark:hover:bg-white/10"
                style={{
                  color: opt.color,
                  backgroundColor: selected ? opt.softBg : "transparent",
                  boxShadow: selected
                    ? `inset 0 0 0 1px ${opt.color}`
                    : "none",
                }}
              >
                <Flag
                  size={11}
                  fill={opt.value === "none" ? "none" : "currentColor"}
                />
                <span>{opt.label}</span>
              </motion.button>
            );
          })}
        </div>
      </SpringPopover>
    </div>
  );
}
