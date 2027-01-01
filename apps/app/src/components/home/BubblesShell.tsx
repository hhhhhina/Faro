import {
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { motion, useReducedMotion } from "motion/react";
import { ArrowLeft, ArrowRight, GripVertical } from "lucide-react";
import type { HabitStatusItem, Task } from "../../lib/api";
import type { CalendarMode } from "../../stores/appStore";
import { useAiHubStore } from "../../stores/aiHubStore";
import { useEconomyStore } from "../../stores/economyStore";
import { useFocusStore } from "../../stores/focusStore";
import { usePreferencesStore } from "../../stores/preferencesStore";
import { useThemeStore } from "../../stores/themeStore";
import { resolveMotionProfile } from "../MotionPrimitives";
import {
  AiBubble,
  DateTimelineWidget,
  FocusHeroWidget,
  HabitsBubble,
  RewardsBubble,
  StatusStrip,
  countOverdueTasks,
  getTimedTasksForToday,
} from "./HomeWidgets";

export const DEFAULT_BUBBLE_ORDER = [
  "focus",
  "tasks",
  "date",
  "ai",
  "habits",
  "rewards",
] as const;

export type HomeBubbleId = (typeof DEFAULT_BUBBLE_ORDER)[number];
export type BubbleGridSize = "S" | "M" | "L";

const KNOWN_IDS = new Set<string>(DEFAULT_BUBBLE_ORDER);

const BUBBLE_LABELS: Record<HomeBubbleId, string> = {
  focus: "聚焦",
  tasks: "任务",
  date: "日程",
  ai: "AI 助手",
  habits: "习惯",
  rewards: "奖励",
};

const SIZE_COL_CLASS: Record<BubbleGridSize, string> = {
  L: "md:col-span-4 lg:col-span-4",
  M: "md:col-span-2 lg:col-span-3",
  S: "md:col-span-2 lg:col-span-2",
};

export interface BubbleWeightContext {
  focusActive: boolean;
  activeTaskCount: number;
  overdueCount: number;
  timedTaskCount: number;
  aiPendingCount: number;
  aiConnected: boolean;
  habitPendingCount: number;
  habitTotalCount: number;
  hasLockedT3: boolean;
  spendBalance: number;
}

export function mergeBubbleOrder(saved?: string[]): HomeBubbleId[] {
  const result: HomeBubbleId[] = [];
  const seen = new Set<string>();
  if (Array.isArray(saved)) {
    for (const raw of saved) {
      if (KNOWN_IDS.has(raw) && !seen.has(raw)) {
        seen.add(raw);
        result.push(raw as HomeBubbleId);
      }
    }
  }
  for (const id of DEFAULT_BUBBLE_ORDER) {
    if (!seen.has(id)) {
      result.push(id);
    }
  }
  return result;
}

export function computeBubbleSize(
  id: HomeBubbleId,
  ctx: BubbleWeightContext,
): BubbleGridSize {
  switch (id) {
    case "focus":
      return ctx.focusActive || ctx.overdueCount > 0 ? "L" : "M";
    case "tasks":
      return ctx.activeTaskCount >= 1 ? "L" : "M";
    case "date":
      return ctx.timedTaskCount >= 2 ? "M" : "S";
    case "ai":
      if (ctx.aiPendingCount >= 2) return "L";
      return ctx.aiPendingCount >= 1 || ctx.aiConnected ? "M" : "S";
    case "habits":
      return ctx.habitPendingCount >= 2 ? "M" : "S";
    case "rewards":
      return ctx.hasLockedT3 && ctx.spendBalance > 0 ? "M" : "S";
  }
}

function moveBubbleId(
  order: HomeBubbleId[],
  fromId: HomeBubbleId,
  toIndex: number,
): HomeBubbleId[] {
  const fromIndex = order.indexOf(fromId);
  if (fromIndex === -1) return order;
  const clamped = Math.max(0, Math.min(order.length - 1, toIndex));
  if (fromIndex === clamped) return order;
  const next = [...order];
  const [moved] = next.splice(fromIndex, 1);
  next.splice(clamped, 0, moved);
  return next;
}

export interface BubblesShellProps {
  todayDate: string;
  tasks: Task[];
  activeTaskCount: number;
  completedCount: number;
  totalCount: number;
  habits: HabitStatusItem[];
  focusDurationSec: number;
  pinnedBubbles: Record<string, boolean>;
  onTogglePinBubble: (id: string) => void;
  onHabitCheckin: (habitId: string) => void;
  onOpenCalendar: (dateStr: string, mode?: CalendarMode) => void;
  tasksSlot: ReactNode;
}

interface DragState {
  id: HomeBubbleId;
  pointerId: number;
  startX: number;
  startY: number;
}

export function BubblesShell({
  todayDate,
  tasks,
  activeTaskCount,
  completedCount,
  totalCount,
  habits,
  focusDurationSec,
  pinnedBubbles,
  onTogglePinBubble,
  onHabitCheckin,
  onOpenCalendar,
  tasksSlot,
}: BubblesShellProps) {
  const savedOrder = useThemeStore((s) => s.localAppearance.home_bubble_order);
  const updateLocalAppearance = useThemeStore((s) => s.updateLocalAppearance);
  const animationLevel = usePreferencesStore((s) => s.preferences.animation_level);
  const prefersReducedMotion = Boolean(useReducedMotion());
  const motionProfile = resolveMotionProfile(animationLevel, prefersReducedMotion);
  const shouldAnimate = motionProfile.effectiveLevel !== "minimal";

  const focusActive = useFocusStore((s) => Boolean(s.activeSession));
  const aiStatus = useAiHubStore((s) => s.status);
  const aiRequests = useAiHubStore((s) => s.requests);
  const aiProposals = useAiHubStore((s) => s.proposals);
  const economySummary = useEconomyStore((s) => s.summary);

  const order = useMemo(() => mergeBubbleOrder(savedOrder), [savedOrder]);
  const habitsDone = habits.filter((h) => h.completed).length;

  const weightCtx: BubbleWeightContext = useMemo(() => {
    const overdueCount = countOverdueTasks(tasks, todayDate);
    const timedTaskCount = getTimedTasksForToday(tasks, todayDate).length;
    const aiPendingCount =
      aiRequests.filter((r) => r.status === "pending").length +
      aiProposals.filter((p) => p.status === "pending").length;
    return {
      focusActive,
      activeTaskCount,
      overdueCount,
      timedTaskCount,
      aiPendingCount,
      aiConnected: Boolean(aiStatus?.last_seen),
      habitPendingCount: habits.length - habitsDone,
      habitTotalCount: habits.length,
      hasLockedT3: Boolean(economySummary?.locked_t3_wish),
      spendBalance: economySummary?.spend_balance ?? 0,
    };
  }, [
    focusActive,
    activeTaskCount,
    tasks,
    todayDate,
    aiRequests,
    aiProposals,
    aiStatus,
    habits.length,
    habitsDone,
    economySummary,
  ]);

  const cardRefs = useRef<Partial<Record<HomeBubbleId, HTMLDivElement | null>>>({});
  const dragRef = useRef<DragState | null>(null);
  const [draggingId, setDraggingId] = useState<HomeBubbleId | null>(null);

  function resetDragPreview(id: HomeBubbleId) {
    const node = cardRefs.current[id];
    if (node) {
      node.style.transform = "";
      node.style.opacity = "";
    }
  }

  function clearActiveDrag(pointerId?: number, id?: HomeBubbleId) {
    const active = dragRef.current;
    if (!active) return;
    if (pointerId !== undefined && active.pointerId !== pointerId) return;
    if (id !== undefined && active.id !== id) return;
    resetDragPreview(active.id);
    dragRef.current = null;
    setDraggingId(null);
  }

  function safeReleasePointerCapture(target: HTMLButtonElement, pointerId: number) {
    try {
      if (typeof target.hasPointerCapture === "function") {
        if (target.hasPointerCapture(pointerId)) {
          target.releasePointerCapture?.(pointerId);
        }
      } else {
        target.releasePointerCapture?.(pointerId);
      }
    } catch {
      // Ignore NotFoundError if capture was already released or unavailable.
    }
  }

  function persistOrder(nextOrder: HomeBubbleId[]) {
    if (
      nextOrder.length === order.length &&
      nextOrder.every((id, idx) => id === order[idx])
    ) {
      return;
    }
    void updateLocalAppearance({ home_bubble_order: nextOrder }).catch(() => {});
  }

  function resolveDropTargetId(
    clientX: number,
    clientY: number,
    draggedId: HomeBubbleId,
  ): HomeBubbleId | null {
    if (typeof document.elementsFromPoint === "function") {
      const elements = document.elementsFromPoint(clientX, clientY);
      for (const el of elements) {
        const bubbleEl = el.closest?.("[data-bubble-id]") as HTMLElement | null;
        const candidate = bubbleEl?.getAttribute("data-bubble-id");
        if (candidate && KNOWN_IDS.has(candidate) && candidate !== draggedId) {
          return candidate as HomeBubbleId;
        }
      }
    }

    for (const id of order) {
      if (id === draggedId) continue;
      const node = cardRefs.current[id];
      if (!node) continue;
      const rect = node.getBoundingClientRect();
      if (
        rect.width > 0 &&
        rect.height > 0 &&
        clientX >= rect.left &&
        clientX <= rect.right &&
        clientY >= rect.top &&
        clientY <= rect.bottom
      ) {
        return id;
      }
    }
    return null;
  }

  function handleHandlePointerDown(
    e: ReactPointerEvent<HTMLButtonElement>,
    id: HomeBubbleId,
  ) {
    if (e.button !== 0) return;
    try {
      e.currentTarget.setPointerCapture?.(e.pointerId);
    } catch {
      // Synthetic or cancelled pointers may fail capture; keep drag tracking active.
    }
    const next: DragState = {
      id,
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
    };
    dragRef.current = next;
    setDraggingId(id);
    const node = cardRefs.current[id];
    if (node) {
      node.style.transform = "translate3d(0px, 0px, 0)";
      node.style.opacity = "0.92";
    }
  }

  function handleHandlePointerMove(
    e: ReactPointerEvent<HTMLButtonElement>,
    id: HomeBubbleId,
  ) {
    const active = dragRef.current;
    if (!active || active.id !== id || active.pointerId !== e.pointerId) return;
    const dx = e.clientX - active.startX;
    const dy = e.clientY - active.startY;
    const node = cardRefs.current[id];
    if (node) {
      node.style.transform = `translate3d(${dx}px, ${dy}px, 0)`;
      node.style.opacity = "0.92";
    }
  }

  function handleHandlePointerUp(
    e: ReactPointerEvent<HTMLButtonElement>,
    id: HomeBubbleId,
  ) {
    const active = dragRef.current;
    if (!active || active.id !== id || active.pointerId !== e.pointerId) {
      return;
    }
    safeReleasePointerCapture(e.currentTarget, e.pointerId);
    const targetId = resolveDropTargetId(e.clientX, e.clientY, id);
    resetDragPreview(id);
    dragRef.current = null;
    setDraggingId(null);
    if (targetId) {
      const targetIndex = order.indexOf(targetId);
      if (targetIndex !== -1) {
        persistOrder(moveBubbleId(order, id, targetIndex));
      }
    }
  }

  function handleHandlePointerCancel(
    e: ReactPointerEvent<HTMLButtonElement>,
    id: HomeBubbleId,
  ) {
    const active = dragRef.current;
    if (!active || active.id !== id || active.pointerId !== e.pointerId) {
      return;
    }
    safeReleasePointerCapture(e.currentTarget, e.pointerId);
    clearActiveDrag(e.pointerId, id);
  }

  function handleHandleKeyDown(
    e: ReactKeyboardEvent<HTMLButtonElement>,
    id: HomeBubbleId,
  ) {
    const idx = order.indexOf(id);
    if (idx === -1) return;
    if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
      e.preventDefault();
      if (idx > 0) persistOrder(moveBubbleId(order, id, idx - 1));
    } else if (e.key === "ArrowRight" || e.key === "ArrowDown") {
      e.preventDefault();
      if (idx < order.length - 1) persistOrder(moveBubbleId(order, id, idx + 1));
    }
  }

  function renderBubbleContent(id: HomeBubbleId): ReactNode {
    switch (id) {
      case "focus":
        return <FocusHeroWidget todayDate={todayDate} tasks={tasks} />;
      case "tasks":
        return (
          <div className="flex min-h-[220px] min-w-0 flex-1 flex-col">
            {tasksSlot}
          </div>
        );
      case "date":
        return (
          <DateTimelineWidget
            todayDate={todayDate}
            tasks={tasks}
            completedCount={completedCount}
            totalCount={totalCount}
            onOpenCalendar={onOpenCalendar}
          />
        );
      case "habits":
        return (
          <HabitsBubble
            todayDate={todayDate}
            habits={habits}
            onCheckin={onHabitCheckin}
            pinned={Boolean(pinnedBubbles.habits)}
            onTogglePin={() => onTogglePinBubble("habits")}
          />
        );
      case "rewards":
        return (
          <RewardsBubble
            pinned={Boolean(pinnedBubbles.rewards)}
            onTogglePin={() => onTogglePinBubble("rewards")}
          />
        );
      case "ai":
        return (
          <AiBubble
            todayDate={todayDate}
            pinned={Boolean(pinnedBubbles.ai)}
            onTogglePin={() => onTogglePinBubble("ai")}
          />
        );
    }
  }

  return (
    <div
      data-testid="home-bubbles-shell"
      className="custom-scrollbar flex min-h-0 min-w-0 flex-1 flex-col gap-3 overflow-y-auto pr-0.5"
    >
      <StatusStrip
        todayDate={todayDate}
        activeTaskCount={activeTaskCount}
        habitsDone={habitsDone}
        habitsTotal={habits.length}
        focusDurationSec={focusDurationSec}
      />

      <div className="grid grid-cols-1 gap-3 md:grid-cols-4 lg:grid-cols-6 lg:grid-flow-dense">
        {order.map((id, idx) => {
          const size = computeBubbleSize(id, weightCtx);
          const isDragging = draggingId === id;
          const label = BUBBLE_LABELS[id];

          return (
            <motion.div
              key={id}
              ref={(node) => {
                cardRefs.current[id] = node;
              }}
              layout={shouldAnimate && !isDragging ? "position" : false}
              transition={motionProfile.transition}
              data-testid={`bubble-card-${id}`}
              data-bubble-id={id}
              data-bubble-size={size}
              className={`flex min-w-0 flex-col gap-1.5 ${SIZE_COL_CLASS[size]} ${
                isDragging ? "relative z-30" : ""
              }`}
            >
              <div className="flex items-center justify-between gap-1 px-1">
                <button
                  type="button"
                  data-testid={`bubble-drag-handle-${id}`}
                  aria-label={`拖动排序 ${label}`}
                  onPointerDown={(e) => handleHandlePointerDown(e, id)}
                  onPointerMove={(e) => handleHandlePointerMove(e, id)}
                  onPointerUp={(e) => handleHandlePointerUp(e, id)}
                  onPointerCancel={(e) => handleHandlePointerCancel(e, id)}
                  onLostPointerCapture={(e) => clearActiveDrag(e.pointerId, id)}
                  onKeyDown={(e) => handleHandleKeyDown(e, id)}
                  className="faro-transition inline-flex cursor-grab touch-none items-center gap-1 rounded-full px-1.5 py-0.5 text-[0.6875rem] font-medium hover:bg-black/5 active:cursor-grabbing dark:hover:bg-white/10"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  <GripVertical size={11} />
                  <span>{label}</span>
                </button>

                <div className="flex items-center gap-0.5">
                  <button
                    type="button"
                    disabled={idx === 0}
                    aria-label={`前移 ${label}`}
                    onClick={() => persistOrder(moveBubbleId(order, id, idx - 1))}
                    className="faro-transition flex h-5 w-5 items-center justify-center rounded-full hover:bg-black/5 disabled:opacity-30 dark:hover:bg-white/10"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    <ArrowLeft size={10} />
                  </button>
                  <button
                    type="button"
                    disabled={idx === order.length - 1}
                    aria-label={`后移 ${label}`}
                    onClick={() => persistOrder(moveBubbleId(order, id, idx + 1))}
                    className="faro-transition flex h-5 w-5 items-center justify-center rounded-full hover:bg-black/5 disabled:opacity-30 dark:hover:bg-white/10"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    <ArrowRight size={10} />
                  </button>
                </div>
              </div>

              <div className="flex min-h-0 min-w-0 flex-1 flex-col">
                {renderBubbleContent(id)}
              </div>
            </motion.div>
          );
        })}
      </div>
    </div>
  );
}
