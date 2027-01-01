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
