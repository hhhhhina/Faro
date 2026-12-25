import { useState, type FormEvent, type ReactNode } from "react";
import {
  Calendar,
  CalendarClock,
  CheckCircle2,
  Grid2x2,
  History,
  Inbox,
  Minus,
  Plus,
  Repeat2,
  SlidersHorizontal,
  Square,
  Sun,
  Timer,
  Trash2,
  X,
} from "lucide-react";
import { windowControls } from "../lib/api";
import { useAppStore, type ActiveView } from "../stores/appStore";
import { useThemeStore } from "../stores/themeStore";

interface NavItem {
  view: ActiveView;
  label: string;
  icon: ReactNode;
  visible: boolean;
}

export interface SidebarProps {
  onOpenSettings?: () => void;
}

function isSameView(a: ActiveView, b: ActiveView): boolean {
  if (a.key !== b.key) return false;
  if (a.key === "list" && b.key === "list") {
    return a.listId === b.listId;
  }
  return true;
}

export function Sidebar({ onOpenSettings }: SidebarProps) {
  const activeView = useAppStore((s) => s.activeView);
  const lists = useAppStore((s) => s.lists);
  const undoHistory = useAppStore((s) => s.undoHistory);
  const setActiveView = useAppStore((s) => s.setActiveView);
  const createList = useAppStore((s) => s.createList);
  const setUndoDrawerOpen = useAppStore((s) => s.setUndoDrawerOpen);
  const setSettingsDrawerOpen = useAppStore((s) => s.setSettingsDrawerOpen);
  const visibleModules = useThemeStore((s) => s.theme.visible_modules);

  const [addingList, setAddingList] = useState(false);
  const [newListName, setNewListName] = useState("");
  const [listError, setListError] = useState<string | null>(null);

  const primaryItems: NavItem[] = [
    {
      view: { key: "inbox" },
      label: "收集箱",
      icon: <Inbox size={16} />,
      visible: true,
    },
    {
      view: { key: "today" },
      label: "今天",
      icon: <Sun size={16} />,
      visible: visibleModules.today,
    },
    {
      view: { key: "next7" },
      label: "最近7天",
      icon: <CalendarClock size={16} />,
      visible: visibleModules.next_7_days,
    },
    {
      view: { key: "calendar" },
      label: "日历",
      icon: <Calendar size={16} />,
      visible: visibleModules.calendar,
    },
    {
      view: { key: "eisenhower" },
      label: "四象限",
      icon: <Grid2x2 size={16} />,
      visible: visibleModules.eisenhower,
    },
    {
      view: { key: "habits" },
      label: "习惯",
      icon: <Repeat2 size={16} />,
      visible: visibleModules.habits,
    },
    {
      view: { key: "pomodoro" },
      label: "番茄专注",
      icon: <Timer size={16} />,
      visible: visibleModules.pomodoro,
    },
  ];

  const utilityItems: NavItem[] = [
    {
      view: { key: "completed" },
      label: "已完成",
      icon: <CheckCircle2 size={16} />,
      visible: true,
    },
    {
      view: { key: "trash" },
      label: "回收站",
      icon: <Trash2 size={16} />,
      visible: true,
    },
  ];

  const pendingUndoCount = undoHistory.filter((entry) => entry.undone_at === null).length;

  async function handleCreateList(e: FormEvent) {
    e.preventDefault();
    const trimmed = newListName.trim();
    if (!trimmed) return;
    setListError(null);
    try {
      const created = await createList(trimmed);
      setNewListName("");
      setAddingList(false);
      await setActiveView({ key: "list", listId: created.id });
    } catch (err) {
      setListError(err instanceof Error ? err.message : String(err));
    }
  }

  function handleOpenSettings() {
    if (onOpenSettings) {
      onOpenSettings();
    } else {
      setSettingsDrawerOpen(true);
    }
  }

  return (
    <aside
      data-testid="app-sidebar"
      className="glass-surface relative z-10 flex h-full w-60 shrink-0 flex-col border-y-0 border-l-0 select-none"
    >
      {/* Frameless window drag bar & controls */}
      <div
        data-tauri-drag-region
        className="flex h-11 shrink-0 items-center justify-between px-3.5"
      >
        <div data-tauri-drag-region className="flex items-center gap-2">
          <span
            className="inline-flex h-5 w-5 items-center justify-center rounded-md text-[0.6875rem] font-bold text-white"
            style={{ backgroundColor: "var(--accent)" }}
          >
            D
          </span>
          <span
            className="text-sm font-semibold tracking-tight"
            style={{ color: "var(--text-primary)" }}
          >
            DidaLike
          </span>
        </div>

        <div className="flex items-center gap-0.5">
          <button
            type="button"
            aria-label="最小化窗口"
            onClick={() => void windowControls.minimize()}
            className="dida-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <Minus size={12} />
          </button>
          <button
            type="button"
            aria-label="最大化或还原窗口"
            onClick={() => void windowControls.toggleMaximize()}
            className="dida-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <Square size={10} />
          </button>
          <button
            type="button"
            aria-label="关闭窗口"
            onClick={() => void windowControls.close()}
            className="dida-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-rose-500/15 hover:text-rose-500"
            style={{ color: "var(--text-secondary)" }}
          >
            <X size={12} />
          </button>
        </div>
      </div>

      {/* Navigation */}
      <div className="custom-scrollbar flex-1 overflow-y-auto px-2.5 pb-3 pt-1">
        <nav aria-label="主导航" className="space-y-0.5">
          {primaryItems
            .filter((item) => item.visible)
            .map((item) => {
              const active = isSameView(activeView, item.view);
              return (
                <button
                  key={item.view.key}
                  type="button"
                  onClick={() => void setActiveView(item.view)}
                  className="dida-transition flex w-full items-center gap-2.5 px-2.5 py-2 text-left text-[0.8125rem] font-medium"
                  style={{
                    borderRadius: "var(--radius-control)",
                    backgroundColor: active ? "var(--accent-soft)" : "transparent",
                    color: active ? "var(--accent)" : "var(--text-primary)",
                  }}
                >
                  <span className="shrink-0 opacity-90">{item.icon}</span>
                  <span className="truncate">{item.label}</span>
                </button>
              );
            })}
        </nav>

        {/* Custom Lists */}
        <div className="mt-5">
          <div className="mb-1.5 flex items-center justify-between px-2.5">
            <span
              className="text-[0.6875rem] font-semibold tracking-wider uppercase"
              style={{ color: "var(--text-tertiary)" }}
            >
              清单
            </span>
            <button
              type="button"
              aria-label="新建清单"
              onClick={() => setAddingList((prev) => !prev)}
              className="dida-transition flex h-5 w-5 items-center justify-center rounded-md"
              style={{ color: "var(--text-secondary)" }}
            >
              <Plus size={13} />
            </button>
          </div>

          {addingList && (
            <form onSubmit={(e) => void handleCreateList(e)} className="mb-1.5 px-1">
              <input
                type="text"
                autoFocus
                value={newListName}
                onChange={(e) => setNewListName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    setAddingList(false);
                    setNewListName("");
                  }
                }}
                placeholder="输入清单名称..."
                className="control-surface w-full px-2.5 py-1.5 text-xs"
              />
              {listError && (
                <p className="mt-1 px-1 text-[0.6875rem] text-rose-500">{listError}</p>
              )}
            </form>
          )}

          <div className="space-y-0.5">
            {lists.map((list) => {
              const targetView: ActiveView = { key: "list", listId: list.id };
              const active = isSameView(activeView, targetView);
              return (
                <button
                  key={list.id}
                  type="button"
                  onClick={() => void setActiveView(targetView)}
                  className="dida-transition flex w-full items-center gap-2.5 px-2.5 py-1.5 text-left text-[0.8125rem]"
                  style={{
                    borderRadius: "var(--radius-control)",
                    backgroundColor: active ? "var(--accent-soft)" : "transparent",
                    color: active ? "var(--accent)" : "var(--text-primary)",
                  }}
                >
                  <span
                    className="h-2.5 w-2.5 shrink-0 rounded-full"
                    style={{ backgroundColor: list.color ?? "var(--accent)" }}
                  />
                  <span className="truncate">{list.name}</span>
                </button>
              );
            })}
            {lists.length === 0 && !addingList && (
              <p
                className="px-2.5 py-1 text-xs opacity-65"
                style={{ color: "var(--text-tertiary)" }}
              >
                暂无自定义清单
              </p>
            )}
          </div>
        </div>

        {/* Completed / Trash */}
        <div
          className="mt-5 space-y-0.5 pt-3"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          {utilityItems.map((item) => {
            const active = isSameView(activeView, item.view);
            return (
              <button
                key={item.view.key}
                type="button"
                onClick={() => void setActiveView(item.view)}
                className="dida-transition flex w-full items-center gap-2.5 px-2.5 py-1.5 text-left text-[0.8125rem]"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: active ? "var(--accent-soft)" : "transparent",
                  color: active ? "var(--accent)" : "var(--text-secondary)",
                }}
              >
                <span className="shrink-0 opacity-85">{item.icon}</span>
                <span className="truncate">{item.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* Footer triggers */}
      <div
        className="flex items-center justify-between gap-1.5 px-2.5 py-2.5"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <button
          type="button"
          onClick={() => setUndoDrawerOpen(true)}
          className="dida-transition flex flex-1 items-center justify-center gap-1.5 px-2 py-1.5 text-xs font-medium"
          style={{
            borderRadius: "var(--radius-control)",
            color: "var(--text-secondary)",
            backgroundColor: "var(--bg-hover)",
          }}
        >
          <History size={14} />
          <span>撤销历史</span>
          {pendingUndoCount > 0 && (
            <span
              className="rounded-full px-1.5 py-0.5 text-[0.625rem] leading-none text-white"
              style={{ backgroundColor: "var(--accent)" }}
            >
              {pendingUndoCount}
            </span>
          )}
        </button>
        <button
          type="button"
          aria-label="外观设置"
          title="外观设置"
          onClick={handleOpenSettings}
          className="dida-transition flex h-8 w-8 items-center justify-center"
          style={{
            borderRadius: "var(--radius-control)",
            color: "var(--text-secondary)",
            backgroundColor: "var(--bg-hover)",
          }}
        >
          <SlidersHorizontal size={14} />
        </button>
      </div>
    </aside>
  );
}
