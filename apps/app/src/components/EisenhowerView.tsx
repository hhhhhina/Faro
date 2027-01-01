import { useRef, useState, type DragEvent } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Calendar, RotateCcw } from "lucide-react";
import type { EisenhowerTaskItem, Priority, Quadrant } from "../lib/api";
import { useAppStore } from "../stores/appStore";
import { AnimatedCheckbox, SPRING_SNAPPY } from "./MotionPrimitives";
import { PriorityPicker } from "./PriorityPicker";

interface QuadrantMeta {
  key: Quadrant;
  title: string;
  subtitle: string;
  tint: string;
  border: string;
  text: string;
}

const QUADRANTS: QuadrantMeta[] = [
  {
    key: "q1_important_urgent",
    title: "重要且紧急",
    subtitle: "立即执行",
    tint: "var(--q1-tint)",
    border: "var(--q1-border)",
    text: "var(--q1-text)",
  },
  {
    key: "q2_important_not_urgent",
    title: "重要不紧急",
    subtitle: "规划推进",
    tint: "var(--q2-tint)",
    border: "var(--q2-border)",
    text: "var(--q2-text)",
  },
  {
    key: "q3_not_important_urgent",
    title: "不重要但紧急",
    subtitle: "快速处理 / 委托",
    tint: "var(--q3-tint)",
    border: "var(--q3-border)",
    text: "var(--q3-text)",
  },
  {
    key: "q4_neither",
    title: "不重要不紧急",
    subtitle: "择机处理 / 舍弃",
    tint: "var(--q4-tint)",
    border: "var(--q4-border)",
    text: "var(--q4-text)",
  },
];

const PRIORITY_DOT: Record<Priority, string> = {
  high: "var(--p-high)",
  medium: "var(--p-medium)",
  low: "var(--p-low)",
  none: "var(--p-none)",
};

export function EisenhowerView() {
  const eisenhowerItems = useAppStore((s) => s.eisenhowerItems);
  const selectTask = useAppStore((s) => s.selectTask);
  const completeTask = useAppStore((s) => s.completeTask);
  const updateTask = useAppStore((s) => s.updateTask);
  const moveTaskQuadrant = useAppStore((s) => s.moveTaskQuadrant);

  const draggingIdRef = useRef<string | null>(null);
  const [dragOverQuadrant, setDragOverQuadrant] = useState<Quadrant | null>(null);

  const grouped: Record<Quadrant, EisenhowerTaskItem[]> = {
    q1_important_urgent: [],
    q2_important_not_urgent: [],
    q3_not_important_urgent: [],
    q4_neither: [],
  };
  for (const item of eisenhowerItems) {
    grouped[item.quadrant].push(item);
  }

  function handleDragStart(e: DragEvent<HTMLDivElement>, taskId: string) {
    draggingIdRef.current = taskId;
    if (e.dataTransfer) {
      e.dataTransfer.setData("text/plain", taskId);
      e.dataTransfer.effectAllowed = "move";
    }
  }

  function handleDragOver(e: DragEvent<HTMLDivElement>, target: Quadrant) {
    e.preventDefault();
    if (e.dataTransfer) {
      e.dataTransfer.dropEffect = "move";
    }
    if (dragOverQuadrant !== target) {
      setDragOverQuadrant(target);
    }
  }

  function handleDragLeave(target: Quadrant) {
    if (dragOverQuadrant === target) {
      setDragOverQuadrant(null);
    }
  }

  function handleDrop(e: DragEvent<HTMLDivElement>, target: Quadrant) {
    e.preventDefault();
    setDragOverQuadrant(null);
    const fromTransfer = e.dataTransfer?.getData("text/plain")?.trim() || "";
    const taskId = fromTransfer || draggingIdRef.current;
    draggingIdRef.current = null;
    if (!taskId) return;
    void moveTaskQuadrant(taskId, target).catch(() => {});
  }

  return (
    <section
      data-testid="eisenhower-view"
      className="flex h-full min-w-0 flex-1 flex-col"
      style={{ padding: "var(--density-pad)" }}
    >
      <header className="mb-4 flex items-end justify-between gap-4">
        <div>
          <h1
            className="text-2xl font-semibold tracking-tight"
            style={{ color: "var(--text-primary)" }}
          >
            四象限
          </h1>
          <p className="mt-0.5 text-xs" style={{ color: "var(--text-secondary)" }}>
            拖拽任务卡片到任意象限即可覆写归类
          </p>
        </div>
        <span
          className="rounded-full px-2.5 py-1 text-xs font-medium"
          style={{
            backgroundColor: "var(--bg-glass)",
            border: "1px solid var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          {eisenhowerItems.length} 项待办
        </span>
      </header>

      <div
        className="grid min-h-0 flex-1 grid-cols-2 grid-rows-2"
        style={{ gap: "var(--density-gap)" }}
      >
        {QUADRANTS.map((q) => {
          const items = grouped[q.key];
          const isOver = dragOverQuadrant === q.key;
          return (
            <div
              key={q.key}
              data-testid={`quadrant-${q.key}`}
              onDragOver={(e) => handleDragOver(e, q.key)}
              onDragLeave={() => handleDragLeave(q.key)}
              onDrop={(e) => handleDrop(e, q.key)}
              className="glass-card faro-transition flex min-h-0 flex-col overflow-hidden p-3.5"
              style={{
                backgroundColor: isOver ? q.tint : "var(--bg-glass)",
                borderColor: isOver ? q.text : q.border,
              }}
            >
              <div className="mb-2.5 flex items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span
                    className="h-2.5 w-2.5 rounded-full"
                    style={{ backgroundColor: q.text }}
                  />
                  <h2 className="text-sm font-semibold" style={{ color: q.text }}>
                    {q.title}
                  </h2>
                  <span
                    className="text-[0.6875rem]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    {q.subtitle}
                  </span>
                </div>
                <span
                  className="rounded-full px-2 py-0.5 text-[0.6875rem] font-medium"
                  style={{ backgroundColor: q.tint, color: q.text }}
                >
                  {items.length}
                </span>
              </div>

              <div className="custom-scrollbar flex-1 space-y-2 overflow-y-auto pr-0.5">
                <AnimatePresence initial={false}>
                  {items.map(({ task }) => (
                    <motion.div
                      key={task.id}
                      layout
                      initial={{ opacity: 0, scale: 0.96, y: 4 }}
                      animate={{ opacity: 1, scale: 1, y: 0 }}
                      exit={{ opacity: 0, scale: 0.94 }}
                      transition={SPRING_SNAPPY}
                    >
                      <div
                        data-testid={`matrix-card-${task.id}`}
                        draggable
                        onDragStart={(e) => handleDragStart(e, task.id)}
                        onDragEnd={() => {
                          draggingIdRef.current = null;
                          setDragOverQuadrant(null);
                        }}
                        className="faro-transition group flex cursor-grab items-start gap-2.5 rounded-xl px-3 py-2 active:cursor-grabbing"
                        style={{
                          backgroundColor: "var(--bg-elevated)",
                          border: "1px solid var(--border-subtle)",
                        }}
                      >
                        <AnimatedCheckbox
                          size="sm"
                          checked={task.status === "done"}
                          color={PRIORITY_DOT[task.priority]}
                          ariaLabel={`完成任务 ${task.title}`}
                          onToggle={() => void completeTask(task.id).catch(() => {})}
                          className="mt-0.5"
                        />

                        <button
                          type="button"
                          onClick={() => selectTask(task.id)}
                          className="min-w-0 flex-1 text-left"
                        >
                          <p
                            className="truncate text-[0.8125rem] font-medium"
                            style={{ color: "var(--text-primary)" }}
                          >
                            {task.title}
                          </p>
                          {(task.start_date || task.quadrant_override) && (
                            <div
                              className="mt-1 flex items-center gap-2 text-[0.6875rem]"
                              style={{ color: "var(--text-tertiary)" }}
                            >
                              {task.start_date && (
                                <span className="inline-flex items-center gap-1">
                                  <Calendar size={10} />
                                  {task.start_date}
                                </span>
                              )}
                              {task.quadrant_override && (
                                <span
                                  className="rounded px-1 py-0.5 text-[0.625rem]"
                                  style={{ backgroundColor: q.tint, color: q.text }}
                                >
                                  手动归类
                                </span>
                              )}
                            </div>
                          )}
                        </button>

                        <div className="flex shrink-0 items-center gap-0.5">
                          <PriorityPicker
                            compact
                            value={task.priority}
                            onChange={(priority) =>
                              void updateTask(task.id, { priority }).catch(() => {})
                            }
                          />

                          {task.quadrant_override && (
                            <motion.button
                              type="button"
                              whileTap={{ scale: 0.88 }}
                              transition={SPRING_SNAPPY}
                              title="恢复自动归类"
                              aria-label={`恢复自动归类 ${task.title}`}
                              onClick={() =>
                                void moveTaskQuadrant(task.id, null).catch(() => {})
                              }
                              className="faro-transition flex h-6 w-6 shrink-0 items-center justify-center rounded-md opacity-0 group-hover:opacity-100 hover:bg-black/5 dark:hover:bg-white/10"
                              style={{ color: "var(--text-tertiary)" }}
                            >
                              <RotateCcw size={12} />
                            </motion.button>
                          )}
                        </div>
                      </div>
                    </motion.div>
                  ))}
                </AnimatePresence>

                {items.length === 0 && (
                  <div
                    className="flex h-20 items-center justify-center rounded-xl border border-dashed text-xs"
                    style={{
                      borderColor: "var(--border-subtle)",
                      color: "var(--text-tertiary)",
                    }}
                  >
                    拖入任务到此象限
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
