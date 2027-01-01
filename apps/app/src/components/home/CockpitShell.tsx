import type { ReactNode } from "react";
import type { HabitStatusItem, Task } from "../../lib/api";
import type { CalendarMode } from "../../stores/appStore";
import {
  AiBubble,
  DateTimelineWidget,
  FocusHeroWidget,
  HabitsBubble,
  RewardsBubble,
  StatusStrip,
} from "./HomeWidgets";

export interface CockpitShellProps {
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

export function CockpitShell({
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
}: CockpitShellProps) {
  const habitsDone = habits.filter((h) => h.completed).length;

  return (
    <div
      data-testid="home-cockpit-shell"
      className="custom-scrollbar flex min-h-0 min-w-0 flex-1 flex-col gap-3 overflow-y-auto pr-0.5"
    >
      <StatusStrip
        todayDate={todayDate}
        activeTaskCount={activeTaskCount}
        habitsDone={habitsDone}
        habitsTotal={habits.length}
        focusDurationSec={focusDurationSec}
      />

      <div className="grid flex-1 grid-cols-1 gap-3 min-[1100px]:min-h-0 min-[1100px]:grid-cols-[minmax(0,1.45fr)_minmax(300px,1fr)]">
        {/* Left primary column: Focus Hero + main scrollable tasks */}
        <div className="flex min-w-0 flex-col gap-3 min-[1100px]:min-h-0">
          <FocusHeroWidget todayDate={todayDate} tasks={tasks} />
          <div className="flex min-h-[240px] min-w-0 flex-1 flex-col">{tasksSlot}</div>
        </div>

        {/* Right secondary column: Date & timeline + adaptive secondary bubbles */}
        <aside className="flex min-w-0 flex-col gap-3">
          <DateTimelineWidget
            todayDate={todayDate}
            tasks={tasks}
            completedCount={completedCount}
            totalCount={totalCount}
            onOpenCalendar={onOpenCalendar}
          />

          <div className="flex flex-nowrap items-start gap-2.5 overflow-x-auto pb-1 min-[700px]:flex-wrap min-[700px]:overflow-visible min-[1100px]:flex-col min-[1100px]:flex-nowrap">
            <div className="w-[230px] shrink-0 min-[700px]:w-auto min-[700px]:min-w-[190px] min-[700px]:flex-1 min-[1100px]:w-full min-[1100px]:flex-none">
              <HabitsBubble
                todayDate={todayDate}
                habits={habits}
                onCheckin={onHabitCheckin}
                pinned={Boolean(pinnedBubbles.habits)}
                onTogglePin={() => onTogglePinBubble("habits")}
              />
            </div>

            <div className="w-[230px] shrink-0 min-[700px]:w-auto min-[700px]:min-w-[190px] min-[700px]:flex-1 min-[1100px]:w-full min-[1100px]:flex-none">
              <RewardsBubble
                pinned={Boolean(pinnedBubbles.rewards)}
                onTogglePin={() => onTogglePinBubble("rewards")}
              />
            </div>

            <div className="w-[230px] shrink-0 min-[700px]:w-auto min-[700px]:min-w-[190px] min-[700px]:flex-1 min-[1100px]:w-full min-[1100px]:flex-none">
              <AiBubble
                todayDate={todayDate}
                pinned={Boolean(pinnedBubbles.ai)}
                onTogglePin={() => onTogglePinBubble("ai")}
              />
            </div>
          </div>
        </aside>
      </div>
    </div>
  );
}
