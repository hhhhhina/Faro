import { motion } from "motion/react";
import { Flame, Gift, Timer } from "lucide-react";
import { resolveFocusTab, useAppStore, type FocusTab } from "../stores/appStore";
import { HabitsView } from "./HabitsView";
import { SPRING_LIQUID } from "./MotionPrimitives";
import { PomodoroView } from "./PomodoroView";
import { WishPoolView } from "./WishPoolView";

export interface FocusHubViewProps {
  refreshSignal?: number;
  onSessionLogged?: () => void;
}

const FOCUS_TABS: ReadonlyArray<{
  id: FocusTab;
  label: string;
  icon: typeof Timer;
}> = [
  { id: "timer", label: "专注计时", icon: Timer },
  { id: "habits", label: "每日习惯", icon: Flame },
  { id: "rewards", label: "奖励", icon: Gift },
];

export function FocusHubView({
  refreshSignal,
  onSessionLogged,
}: FocusHubViewProps = {}) {
  const activeTab = useAppStore((s) => resolveFocusTab(s.activeView));
  const setFocusTab = useAppStore((s) => s.setFocusTab);

  return (
    <section
      data-testid="focus-hub-view"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
    >
      <div
        className="flex shrink-0 items-center justify-between gap-3 px-4 pt-3 pb-1"
      >
        <div
          role="tablist"
          aria-label="专注中心标签"
          className="inline-flex items-center gap-0.5 rounded-full p-1"
          style={{
            backgroundColor: "var(--bg-hover)",
            border: "1px solid var(--border-subtle)",
          }}
        >
          {FOCUS_TABS.map((tab) => {
            const Icon = tab.icon;
            const active = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => void setFocusTab(tab.id)}
                className="faro-transition cloudy-press relative z-0 inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-medium"
                style={{
                  color: active ? "var(--accent)" : "var(--text-secondary)",
                }}
              >
                {active && (
                  <motion.span
                    layoutId="focus-hub-tab-pill"
                    transition={SPRING_LIQUID}
                    aria-hidden="true"
                    className="liquid-lens-pill pointer-events-none absolute inset-0 -z-10 rounded-full"
                  />
                )}
                <Icon size={13} />
                <span>{tab.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
        {activeTab === "timer" && (
          <PomodoroView
            refreshSignal={refreshSignal}
            onSessionLogged={onSessionLogged}
          />
        )}
        {activeTab === "habits" && <HabitsView refreshSignal={refreshSignal} />}
        {activeTab === "rewards" && <WishPoolView />}
      </div>
    </section>
  );
}
