import { useId, useMemo, useState } from "react";
import { motion } from "motion/react";
import { SPRING_SNAPPY } from "./MotionPrimitives";

export const SLICE_PALETTE: readonly string[] = [
  "#3b82f6",
  "#10b981",
  "#f59e0b",
  "#ec4899",
  "#8b5cf6",
  "#06b6d4",
  "#f97316",
  "#14b8a6",
] as const;

export interface CylinderPieSlice {
  id: string;
  label: string;
  value: number;
  subtitle?: string;
  color?: string;
}

export interface CylinderPieChartProps {
  slices: CylinderPieSlice[];
  emptyText?: string;
  formatValue?: (v: number) => string;
}

const CX = 128;
const CY = 74;
const RX = 94;
const RY = RX * 0.56;
const DEPTH = 26;
const FULL_CIRCLE = Math.PI * 2;
const START_OFFSET = -Math.PI / 2;

function fmt(n: number): string {
  return Number.isFinite(n) ? n.toFixed(3) : "0";
}

function pointOnEllipse(angle: number, rx = RX, ry = RY): { x: number; y: number } {
  return {
    x: CX + rx * Math.cos(angle),
    y: CY + ry * Math.sin(angle),
  };
}

function normalizeHex(hex: string): string | null {
  const cleaned = hex.trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{3}$/.test(cleaned)) {
    return cleaned
      .split("")
      .map((ch) => ch + ch)
      .join("");
  }
  if (/^[0-9a-fA-F]{6}$/.test(cleaned)) {
    return cleaned;
  }
  return null;
}

function shadeHex(hex: string, factor: number): string {
  const normalized = normalizeHex(hex);
  if (!normalized) return hex;
  const r = parseInt(normalized.slice(0, 2), 16);
  const g = parseInt(normalized.slice(2, 4), 16);
  const b = parseInt(normalized.slice(4, 6), 16);
  const clampByte = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  const nr = clampByte(factor <= 1 ? r * factor : r + (255 - r) * (factor - 1));
  const ng = clampByte(factor <= 1 ? g * factor : g + (255 - g) * (factor - 1));
  const nb = clampByte(factor <= 1 ? b * factor : b + (255 - b) * (factor - 1));
  return `#${nr.toString(16).padStart(2, "0")}${ng.toString(16).padStart(2, "0")}${nb.toString(16).padStart(2, "0")}`;
}

function darkenHex(hex: string, ratio: number): string {
  return shadeHex(hex, Math.max(0, 1 - ratio));
}

function lightenHex(hex: string, ratio: number): string {
  return shadeHex(hex, 1 + Math.max(0, Math.min(1, ratio)));
}

function describeFullTopEllipse(): string {
  const left = CX - RX;
  const right = CX + RX;
  return (
    `M ${fmt(left)} ${fmt(CY)} ` +
    `A ${fmt(RX)} ${fmt(RY)} 0 1 1 ${fmt(right)} ${fmt(CY)} ` +
    `A ${fmt(RX)} ${fmt(RY)} 0 1 1 ${fmt(left)} ${fmt(CY)} Z`
  );
}

function describeTopFace(startAngle: number, endAngle: number): string {
  const span = endAngle - startAngle;
  if (span >= FULL_CIRCLE - 1e-4) {
    return describeFullTopEllipse();
  }
  const p1 = pointOnEllipse(startAngle);
  const p2 = pointOnEllipse(endAngle);
  const largeArc = span > Math.PI ? 1 : 0;
  return (
    `M ${fmt(CX)} ${fmt(CY)} ` +
    `L ${fmt(p1.x)} ${fmt(p1.y)} ` +
    `A ${fmt(RX)} ${fmt(RY)} 0 ${largeArc} 1 ${fmt(p2.x)} ${fmt(p2.y)} Z`
  );
}

function describeFrontWall(startAngle: number, endAngle: number): string | null {
  const a = Math.max(startAngle, 0);
  const b = Math.min(endAngle, Math.PI);
  if (b - a <= 1e-5) {
    return null;
  }
  const p1 = pointOnEllipse(a);
  const p2 = pointOnEllipse(b);
  return (
    `M ${fmt(p1.x)} ${fmt(p1.y)} ` +
    `A ${fmt(RX)} ${fmt(RY)} 0 0 1 ${fmt(p2.x)} ${fmt(p2.y)} ` +
    `L ${fmt(p2.x)} ${fmt(p2.y + DEPTH)} ` +
    `A ${fmt(RX)} ${fmt(RY)} 0 0 0 ${fmt(p1.x)} ${fmt(p1.y + DEPTH)} Z`
  );
}

function describeRadialCutWall(angle: number): string {
  const p = pointOnEllipse(angle);
  return (
    `M ${fmt(CX)} ${fmt(CY)} ` +
    `L ${fmt(p.x)} ${fmt(p.y)} ` +
    `L ${fmt(p.x)} ${fmt(p.y + DEPTH)} ` +
    `L ${fmt(CX)} ${fmt(CY + DEPTH)} Z`
  );
}

function formatPercent(ratio: number): string {
  const pct = Math.max(0, ratio * 100);
  if (pct >= 10 || Math.abs(pct - Math.round(pct)) < 0.05) {
    return `${Math.round(pct)}%`;
  }
  if (pct > 0 && pct < 0.1) {
    return "<0.1%";
  }
  return `${pct.toFixed(1)}%`;
}

interface ComputedSlice {
  id: string;
  gradientKey: number;
  label: string;
  value: number;
  subtitle?: string;
  color: string;
  wallDark: string;
  wallMid: string;
  wallDeep: string;
  topLight: string;
  topShadow: string;
  cutStart: string;
  cutEnd: string;
  ratio: number;
  percentLabel: string;
  startAngle: number;
  endAngle: number;
  midAngle: number;
  depthOrder: number;
  topPath: string;
  frontWallPath: string | null;
  startCutPath: string;
  endCutPath: string;
  isFullCircle: boolean;
  offsetX: number;
  offsetY: number;
}

export function CylinderPieChart({
  slices,
  emptyText = "完成一轮专注后将自动统计",
  formatValue = (v) => String(v),
}: CylinderPieChartProps) {
  const chartId = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);

  const { computed, total } = useMemo(() => {
    const valid = slices.filter((s) => Number.isFinite(s.value) && s.value > 0);
    const sum = valid.reduce((acc, s) => acc + s.value, 0);
    if (valid.length === 0 || !Number.isFinite(sum) || sum <= 0) {
      return { computed: [] as ComputedSlice[], total: 0 };
    }

    let cursor = START_OFFSET;
    const items: ComputedSlice[] = valid.map((slice, idx) => {
      const color = slice.color ?? SLICE_PALETTE[idx % SLICE_PALETTE.length];
      const ratio = slice.value / sum;
      const startAngle = cursor;
      const isLast = idx === valid.length - 1;
      const endAngle = isLast
        ? START_OFFSET + FULL_CIRCLE
        : cursor + ratio * FULL_CIRCLE;
      cursor = endAngle;

      const isFullCircle = valid.length === 1 || endAngle - startAngle >= FULL_CIRCLE - 1e-4;
      const midAngle = (startAngle + endAngle) / 2;
      const offsetX = isFullCircle ? 0 : Math.cos(midAngle) * 8;
      const offsetY = isFullCircle ? -6 : Math.sin(midAngle) * 4.5 - 6;

      return {
        id: slice.id,
        gradientKey: idx,
        label: slice.label,
        value: slice.value,
        subtitle: slice.subtitle,
        color,
        wallDark: darkenHex(color, 0.25),
        wallMid: darkenHex(color, 0.16),
        wallDeep: darkenHex(color, 0.36),
        topLight: lightenHex(color, 0.14),
        topShadow: darkenHex(color, 0.06),
        cutStart: darkenHex(color, 0.2),
        cutEnd: darkenHex(color, 0.3),
        ratio,
        percentLabel: formatPercent(ratio),
        startAngle,
        endAngle,
        midAngle,
        depthOrder: Math.sin(midAngle),
        topPath: isFullCircle ? describeFullTopEllipse() : describeTopFace(startAngle, endAngle),
        frontWallPath: isFullCircle
          ? describeFrontWall(0, Math.PI)
          : describeFrontWall(startAngle, endAngle),
        startCutPath: describeRadialCutWall(startAngle),
        endCutPath: describeRadialCutWall(endAngle),
        isFullCircle,
        offsetX,
        offsetY,
      };
    });

    return { computed: items, total: sum };
  }, [slices]);

  const activeSlice = useMemo(() => {
    const hovered = hoveredId ? computed.find((s) => s.id === hoveredId) ?? null : null;
    if (hovered) return hovered;
    return selectedId ? computed.find((s) => s.id === selectedId) ?? null : null;
  }, [computed, hoveredId, selectedId]);
  const activeId = activeSlice?.id ?? null;

  // Back-to-front painter's order; active slice renders last so popped-out radial walls sit cleanly above neighbors
  const renderOrder = useMemo(() => {
    const sorted = [...computed].sort((a, b) => a.depthOrder - b.depthOrder);
    if (!activeId) return sorted;
    const idx = sorted.findIndex((s) => s.id === activeId);
    if (idx < 0 || idx === sorted.length - 1) return sorted;
    const [activeItem] = sorted.splice(idx, 1);
    sorted.push(activeItem);
    return sorted;
  }, [computed, activeId]);

  if (computed.length === 0) {
    return (
      <div
        data-testid="cylinder-pie-empty"
        className="flex h-28 items-center justify-center rounded-xl border border-dashed text-xs"
        style={{
          borderColor: "var(--border-subtle)",
          color: "var(--text-tertiary)",
        }}
      >
        {emptyText}
      </div>
    );
  }

  const toggleSelected = (id: string) => {
    setSelectedId((prev) => (prev === id ? null : id));
  };

  return (
    <div data-testid="cylinder-pie-chart" className="flex flex-col gap-3">
      {/* Interactive summary readout callout */}
      <div
        data-testid="cylinder-pie-readout"
        className="flex min-h-[2.625rem] items-center justify-between gap-2 rounded-xl border px-3 py-1.5 text-xs"
        style={{
          backgroundColor: "var(--bg-elevated)",
          borderColor: activeSlice ? activeSlice.color : "var(--border-subtle)",
        }}
      >
        {activeSlice ? (
          <motion.div
            key={activeSlice.id}
            initial={{ opacity: 0, y: 3 }}
            animate={{ opacity: 1, y: 0 }}
            transition={SPRING_SNAPPY}
            className="flex w-full items-center justify-between gap-2"
          >
            <div className="flex min-w-0 items-center gap-2">
              <span
                className="h-2.5 w-2.5 shrink-0 rounded-full"
                style={{ backgroundColor: activeSlice.color }}
              />
              <span
                className="truncate font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                {activeSlice.label}
              </span>
            </div>
            <div
              className="flex shrink-0 items-center gap-1.5 text-[0.6875rem] font-medium tabular-nums"
              style={{ color: "var(--text-secondary)" }}
            >
              <span style={{ color: activeSlice.color }}>
                {activeSlice.percentLabel}
              </span>
              <span>·</span>
              <span>{formatValue(activeSlice.value)}</span>
              {activeSlice.subtitle && (
                <>
                  <span>·</span>
                  <span>{activeSlice.subtitle}</span>
                </>
              )}
            </div>
          </motion.div>
        ) : (
          <motion.div
            key="summary"
            initial={{ opacity: 0, y: 3 }}
            animate={{ opacity: 1, y: 0 }}
            transition={SPRING_SNAPPY}
            className="flex w-full items-center justify-between gap-2"
          >
            <span
              className="text-[0.6875rem]"
              style={{ color: "var(--text-tertiary)" }}
            >
              悬停或点击扇区查看详情（{computed.length} 项）
            </span>
            <span
              className="shrink-0 font-semibold tabular-nums"
              style={{ color: "var(--text-primary)" }}
            >
              {formatValue(total)}
            </span>
          </motion.div>
        )}
      </div>

      {/* Isometric 3D Cylinder SVG */}
      <div className="relative mx-auto w-full max-w-[272px]">
        <svg
          viewBox="0 0 256 170"
          className="h-auto w-full overflow-visible"
          role="img"
          aria-label="任务专注时长分布 3D 圆柱饼图"
        >
          <defs>
            <radialGradient id={`${chartId}-shadow`} cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor="rgba(15, 23, 42, 0.24)" />
              <stop offset="70%" stopColor="rgba(15, 23, 42, 0.08)" />
              <stop offset="100%" stopColor="rgba(15, 23, 42, 0)" />
            </radialGradient>

            <linearGradient id={`${chartId}-sheen`} x1="0%" y1="0%" x2="0%" y2="100%">
              <stop offset="0%" stopColor="rgba(255,255,255,0.28)" />
              <stop offset="55%" stopColor="rgba(255,255,255,0.04)" />
              <stop offset="100%" stopColor="rgba(0,0,0,0.08)" />
            </linearGradient>

            {computed.map((slice) => (
              <g key={slice.gradientKey}>
                <linearGradient
                  id={`${chartId}-top-${slice.gradientKey}`}
                  x1="0%"
                  y1="0%"
                  x2="100%"
                  y2="100%"
                >
                  <stop offset="0%" stopColor={slice.topLight} />
                  <stop offset="55%" stopColor={slice.color} />
                  <stop offset="100%" stopColor={slice.topShadow} />
                </linearGradient>
                <linearGradient
                  id={`${chartId}-wall-${slice.gradientKey}`}
                  x1="0%"
                  y1="0%"
                  x2="0%"
                  y2="100%"
                >
                  <stop offset="0%" stopColor={slice.wallMid} />
                  <stop offset="50%" stopColor={slice.wallDark} />
                  <stop offset="100%" stopColor={slice.wallDeep} />
                </linearGradient>
              </g>
            ))}
          </defs>

          {/* Soft ambient base shadow */}
          <ellipse
            cx={CX}
            cy={CY + DEPTH + 7}
            rx={RX * 1.06}
            ry={RY * 1.02}
            fill={`url(#${chartId}-shadow)`}
            className="pointer-events-none"
          />

          {/* 3D Slices */}
          {renderOrder.map((slice) => {
            const isActive = activeId === slice.id;
            const isDimmed = Boolean(activeId && !isActive);

            return (
              <motion.g
                key={slice.id}
                data-testid={`cylinder-slice-${slice.id}`}
                data-color={slice.color}
                data-active={isActive ? "true" : "false"}
                role="button"
                tabIndex={0}
                aria-pressed={selectedId === slice.id}
                aria-label={`${slice.label} ${formatValue(slice.value)} ${slice.percentLabel}`}
                initial={false}
                animate={{
                  x: isActive ? slice.offsetX : 0,
                  y: isActive ? slice.offsetY : 0,
                  opacity: isDimmed ? 0.45 : 1,
                }}
                transition={SPRING_SNAPPY}
                className="cursor-pointer focus:outline-none"
                onMouseEnter={() => setHoveredId(slice.id)}
                onMouseLeave={() => setHoveredId((cur) => (cur === slice.id ? null : cur))}
                onFocus={() => setHoveredId(slice.id)}
                onBlur={() => setHoveredId((cur) => (cur === slice.id ? null : cur))}
                onClick={() => toggleSelected(slice.id)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    toggleSelected(slice.id);
                  }
                }}
              >
                {/* Radial cut side faces revealed when an active slice lifts outward */}
                {isActive && computed.length > 1 && (
                  <>
                    <path d={slice.startCutPath} fill={slice.cutStart} />
                    <path d={slice.endCutPath} fill={slice.cutEnd} />
                  </>
                )}

                {/* Extruded 3D cylindrical outer wall (front hemisphere 0..pi) */}
                {slice.frontWallPath && (
                  <path
                    data-testid={`cylinder-wall-${slice.id}`}
                    d={slice.frontWallPath}
                    fill={`url(#${chartId}-wall-${slice.gradientKey})`}
                    stroke={computed.length > 1 ? "rgba(255,255,255,0.12)" : "none"}
                    strokeWidth={computed.length > 1 ? 0.5 : 0}
                    strokeLinejoin="round"
                  />
                )}

                {/* Isometric elliptical top face */}
                <path
                  data-testid={`cylinder-top-${slice.id}`}
                  d={slice.topPath}
                  fill={`url(#${chartId}-top-${slice.gradientKey})`}
                  stroke={computed.length > 1 ? "rgba(255,255,255,0.35)" : "rgba(255,255,255,0.22)"}
                  strokeWidth={computed.length > 1 ? 0.85 : 0.75}
                  strokeLinejoin="round"
                />

                {/* Subtle top specular bevel on full single cylinder */}
                {slice.isFullCircle && (
                  <ellipse
                    cx={CX}
                    cy={CY}
                    rx={RX * 0.78}
                    ry={RY * 0.78}
                    fill={`url(#${chartId}-sheen)`}
                    stroke="rgba(255,255,255,0.22)"
                    strokeWidth={0.75}
                    className="pointer-events-none"
                  />
                )}
              </motion.g>
            );
          })}
        </svg>
      </div>

      {/* Synchronized Interactive Color Legend */}
      <div className="space-y-1.5">
        {computed.map((slice) => {
          const isActive = activeId === slice.id;
          const isDimmed = Boolean(activeId && !isActive);

          return (
            <motion.button
              key={slice.id}
              type="button"
              data-testid={`cylinder-legend-${slice.id}`}
              aria-pressed={selectedId === slice.id}
              whileTap={{ scale: 0.985 }}
              transition={SPRING_SNAPPY}
              onMouseEnter={() => setHoveredId(slice.id)}
              onMouseLeave={() => setHoveredId((cur) => (cur === slice.id ? null : cur))}
              onFocus={() => setHoveredId(slice.id)}
              onBlur={() => setHoveredId((cur) => (cur === slice.id ? null : cur))}
              onClick={() => toggleSelected(slice.id)}
              className="dida-transition flex w-full items-center justify-between gap-2 rounded-xl border px-3 py-2 text-left"
              style={{
                backgroundColor: isActive ? "var(--accent-soft)" : "var(--bg-elevated)",
                borderColor: isActive ? slice.color : "var(--border-subtle)",
                opacity: isDimmed ? 0.65 : 1,
              }}
            >
              <div className="flex min-w-0 items-center gap-2">
                <span
                  className="h-2.5 w-2.5 shrink-0 rounded-full shadow-xs"
                  style={{ backgroundColor: slice.color }}
                />
                <span
                  className="truncate text-xs font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  {slice.label}
                </span>
              </div>
              <span
                className="shrink-0 text-[0.6875rem] tabular-nums"
                style={{ color: "var(--text-secondary)" }}
              >
                {slice.percentLabel} · {formatValue(slice.value)}
                {slice.subtitle ? ` · ${slice.subtitle}` : ""}
              </span>
            </motion.button>
          );
        })}
      </div>
    </div>
  );
}
