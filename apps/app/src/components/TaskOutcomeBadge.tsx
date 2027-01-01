import type { Task } from "../lib/api";

interface TaskOutcomeBadgeProps {
  task: Pick<Task, "completion_outcome" | "failed_at">;
  compact?: boolean;
}

export function isTaskFailed(
  task: Pick<Task, "completion_outcome" | "failed_at">,
): boolean {
  return task.completion_outcome === "failed" || task.failed_at != null;
}

export function TaskOutcomeBadge({ task, compact = false }: TaskOutcomeBadgeProps) {
  if (isTaskFailed(task)) {
    return (
      <span
        data-testid="task-outcome-failed"
        className="inline-flex shrink-0 items-center rounded-full px-1.5 py-0.5 text-[0.625rem] font-medium"
        style={{ backgroundColor: "rgba(244,63,94,0.14)", color: "#e11d48" }}
      >
        已失败
      </span>
    );
  }
  if (task.completion_outcome === "late") {
    return (
      <span
        data-testid="task-outcome-late"
        className="inline-flex shrink-0 items-center rounded-full px-1.5 py-0.5 text-[0.625rem] font-medium"
        style={{ backgroundColor: "rgba(245,158,11,0.14)", color: "#d97706" }}
      >
        {compact ? "拖延" : "拖延完成 · 奖励减半"}
      </span>
    );
  }
  return null;
}

export function computeDisplayTaskScore(
  task: Pick<Task, "reward_points" | "estimated_minutes" | "priority" | "resistance_level">,
): number {
  if (typeof task.reward_points === "number" && Number.isFinite(task.reward_points) && task.reward_points > 0) {
    return Math.round(task.reward_points);
  }
  const baseByPriority: Record<string, number> = { high: 20, medium: 12, low: 8, none: 6 };
  const base = baseByPriority[task.priority] ?? 8;
  const mins = typeof task.estimated_minutes === "number" && task.estimated_minutes > 0 ? Math.min(240, task.estimated_minutes) : 0;
  const timeBonus = Math.round(mins / 15) * 2;
  const diffMult = task.resistance_level === "l3" ? 1.5 : task.resistance_level === "l2" ? 1.2 : 1.0;
  return Math.max(1, Math.min(200, Math.round((base + timeBonus) * diffMult)));
}
