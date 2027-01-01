import { useCallback, useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Bot,
  CheckCircle2,
  History,
  RotateCcw,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import {
  api,
  createTaskFilter,
  type BatchUndoEntry,
  type Task,
} from "../lib/api";
import { useBackHandler } from "../hooks/useBackHandler";
import { useAppStore, type HistoryTab } from "../stores/appStore";
import { CollapsibleSection } from "./CollapsibleSection";
import { SPRING_LIQUID, SPRING_SNAPPY } from "./MotionPrimitives";

const HISTORY_TABS: ReadonlyArray<{ id: HistoryTab; label: string }> = [
  { id: "completed", label: "已完成" },
  { id: "trash", label: "回收站" },
  { id: "undo", label: "撤销记录" },
  { id: "ai_activity", label: "AI 活动" },
];

const AI_SOURCE_RE = /^(?:mcp|ai|agent|cli)(?:$|[:\-_/.\s])|\b(?:mcp|ai|agent|cli)\b/i;

function formatTimestamp(ms: number | null): string {
  if (!ms) return "";
  const dt = new Date(ms);
  const mm = String(dt.getMonth() + 1).padStart(2, "0");
  const dd = String(dt.getDate()).padStart(2, "0");
  const hh = String(dt.getHours()).padStart(2, "0");
  const min = String(dt.getMinutes()).padStart(2, "0");
  return `${mm}-${dd} ${hh}:${min}`;
}

export function HistoryDrawer() {
  const open = useAppStore((s) => s.historyDrawerOpen);
  const activeTab = useAppStore((s) => s.historyTab);
  const undoHistory = useAppStore((s) => s.undoHistory);
  const timezone = useAppStore((s) => s.timezone);
  const dataVersion = useAppStore((s) => s.dataVersion);
  const closeHistoryDrawer = useAppStore((s) => s.closeHistoryDrawer);
  const setHistoryTab = useAppStore((s) => s.setHistoryTab);
  const undoBatch = useAppStore((s) => s.undoBatch);
  const restoreTask = useAppStore((s) => s.restoreTask);
  const bumpDataVersion = useAppStore((s) => s.bumpDataVersion);
  const refreshAll = useAppStore((s) => s.refreshAll);

  const [completedTasks, setCompletedTasks] = useState<Task[]>([]);
  const [trashTasks, setTrashTasks] = useState<Task[]>([]);
  const [aiActivityEntries, setAiActivityEntries] = useState<BatchUndoEntry[] | null>(null);
  const [listLoading, setListLoading] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleClose = useCallback(() => {
    closeHistoryDrawer();
  }, [closeHistoryDrawer]);

  useBackHandler(open, handleClose, "history-drawer");

  useEffect(() => {
    if (!open) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        closeHistoryDrawer();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, closeHistoryDrawer]);

  useEffect(() => {
    if (!open) return;
    if (activeTab !== "completed" && activeTab !== "trash") return;
    let cancelled = false;
    setListLoading(true);
    setError(null);
    const filter =
      activeTab === "completed"
        ? createTaskFilter.completed(timezone)
        : createTaskFilter.trash(timezone);
    void api
      .tasksList(filter)
      .then((items) => {
        if (cancelled) return;
        if (activeTab === "completed") {
          setCompletedTasks(items);
        } else {
          setTrashTasks(items);
        }
      })
      .catch((err) => {
        if (cancelled) return;
        setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!cancelled) setListLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, activeTab, timezone, dataVersion]);

  useEffect(() => {
    if (!open || activeTab !== "ai_activity") return;
    if (typeof api.aiActivityList !== "function") {
      setAiActivityEntries(null);
      return;
    }
    let cancelled = false;
    setListLoading(true);
    setError(null);
    void api
      .aiActivityList(50)
      .then((items) => {
        if (!cancelled) {
          setAiActivityEntries(Array.isArray(items) ? items : []);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setAiActivityEntries([]);
          setError(err instanceof Error ? err.message : String(err));
        }
      })
      .finally(() => {
        if (!cancelled) setListLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, activeTab, dataVersion]);

  const aiEntries = useMemo(() => {
    if (typeof api.aiActivityList === "function") {
      return aiActivityEntries ?? [];
    }
    return undoHistory.filter((entry) => AI_SOURCE_RE.test(entry.source));
  }, [aiActivityEntries, undoHistory]);

  async function handleReopen(task: Task) {
    setBusyId(task.id);
    setError(null);
    setFeedback(null);
    try {
      await api.taskUncomplete(task.id);
      setCompletedTasks((prev) => prev.filter((item) => item.id !== task.id));
      bumpDataVersion();
      await refreshAll();
      setFeedback(`已重新打开「${task.title}」`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  }

  async function handleRestore(task: Task) {
    setBusyId(task.id);
    setError(null);
    setFeedback(null);
    try {
      await restoreTask(task.id);
      setTrashTasks((prev) => prev.filter((item) => item.id !== task.id));
      setFeedback(`已恢复「${task.title}」`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  }

  async function handleUndo(batchId: string) {
    setBusyId(batchId);
    setError(null);
    setFeedback(null);
    try {
      const summary = await undoBatch(batchId);
      if (activeTab === "ai_activity" && typeof api.aiActivityList === "function") {
        const refreshed = await api.aiActivityList(50).catch(() => null);
        if (Array.isArray(refreshed)) {
          setAiActivityEntries(refreshed);
        }
      }
      setFeedback(
        `已撤销「${summary.summary}」，恢复 ${summary.restored_task_count} 项任务`,
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  }

  function renderUndoCard(entry: BatchUndoEntry) {
    const isAgent = AI_SOURCE_RE.test(entry.source);
    const isUndone = entry.undone_at !== null;
    const isBusy = busyId === entry.batch_id;
    return (
      <div
        key={entry.batch_id}
        data-testid={`history-entry-${entry.batch_id}`}
        className="glass-card p-3"
        style={{ opacity: isUndone ? 0.65 : 1 }}
      >
        <div className="flex items-start justify-between gap-2.5">
          <div className="min-w-0 flex-1">
            <div className="mb-1 flex flex-wrap items-center gap-1.5">
              <span
                className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold uppercase"
                style={{
                  backgroundColor: isAgent ? "var(--accent-soft)" : "var(--bg-hover)",
                  color: isAgent ? "var(--accent)" : "var(--text-secondary)",
                }}
              >
                {entry.source.toLowerCase().includes("cli") ? (
                  <Terminal size={10} />
                ) : isAgent ? (
                  <Bot size={10} />
                ) : null}
                {entry.source}
              </span>
              <span
                className="text-[11px]"
                style={{ color: "var(--text-tertiary)" }}
              >
                {formatTimestamp(entry.created_at)}
              </span>
              {isUndone && (
                <span
                  className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                  style={{
                    backgroundColor: "var(--bg-hover)",
                    color: "var(--text-tertiary)",
                  }}
                >
                  已撤销
                </span>
              )}
            </div>
            <p
              className="text-[13px] font-medium leading-snug"
              style={{ color: "var(--text-primary)" }}
            >
              {entry.summary}
            </p>
            <p
              className="mt-0.5 truncate font-mono text-[10px]"
              style={{ color: "var(--text-tertiary)" }}
            >
              {entry.batch_id}
            </p>
          </div>
          {!isUndone && (
            <button
              type="button"
              disabled={isBusy}
              onClick={() => void handleUndo(entry.batch_id)}
              className="faro-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-white disabled:opacity-50"
              style={{ backgroundColor: "var(--accent)" }}
            >
              <RotateCcw size={11} />
              {isBusy ? "撤销中" : "撤销"}
            </button>
          )}
        </div>
      </div>
    );
  }

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="history-drawer-backdrop"
          data-testid="history-drawer"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.16 }}
          className="fixed inset-0 z-40 flex justify-end bg-black/20 backdrop-blur-[2px]"
          onClick={(e) => {
            if (e.target === e.currentTarget) {
              closeHistoryDrawer();
            }
          }}
        >
          <motion.aside
            role="dialog"
            aria-modal="true"
            aria-label="历史与记录"
            initial={{ x: "100%" }}
            animate={{ x: 0 }}
            exit={{
              x: "100%",
              transition: { duration: 0.15, ease: [0.22, 1, 0.36, 1] },
            }}
            transition={SPRING_SNAPPY}
            className="glass-drawer flex h-full w-full max-w-md flex-col"
          >
            <header
              className="shrink-0 space-y-3 px-4 pt-4 pb-3"
              style={{ borderBottom: "1px solid var(--border-subtle)" }}
            >
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-2">
                  <History size={17} style={{ color: "var(--accent)" }} />
                  <h2
                    className="text-[15px] font-semibold"
                    style={{ color: "var(--text-primary)" }}
                  >
                    历史
                  </h2>
                </div>
                <button
                  type="button"
                  aria-label="关闭历史"
                  onClick={closeHistoryDrawer}
                  className="faro-transition flex h-8 w-8 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <X size={16} />
                </button>
              </div>

              <div
                role="tablist"
                aria-label="历史记录分类"
                className="flex gap-1 rounded-full p-1"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                {HISTORY_TABS.map((tab) => {
                  const active = activeTab === tab.id;
                  return (
                    <button
                      key={tab.id}
                      type="button"
                      role="tab"
                      aria-selected={active}
                      onClick={() => setHistoryTab(tab.id)}
                      className="faro-transition cloudy-press relative z-0 flex-1 rounded-full px-2 py-1 text-[11px] font-medium"
                      style={{
                        color: active ? "var(--accent)" : "var(--text-secondary)",
                      }}
                    >
                      {active && (
                        <motion.span
                          layoutId="history-drawer-tab-pill"
                          transition={SPRING_LIQUID}
                          aria-hidden="true"
                          className="liquid-lens-pill pointer-events-none absolute inset-0 -z-10 rounded-full"
                        />
                      )}
                      {tab.label}
                    </button>
                  );
                })}
              </div>
            </header>

            <div className="custom-scrollbar flex-1 overflow-y-auto p-4">
              {feedback && (
                <div
                  className="mb-3 flex items-center gap-2 rounded-xl px-3 py-2 text-[12px]"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  <CheckCircle2 size={14} />
                  <span>{feedback}</span>
                </div>
              )}
              {error && (
                <div
                  role="alert"
                  className="mb-3 rounded-xl bg-rose-500/10 px-3 py-2 text-[12px] text-rose-500"
                >
                  {error}
                </div>
              )}

              {activeTab === "completed" &&
                (listLoading ? (
                  <p
                    className="py-10 text-center text-[12px]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    正在加载已完成任务...
                  </p>
                ) : completedTasks.length === 0 ? (
                  <p
                    className="py-10 text-center text-[12px]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    暂无已完成的任务
                  </p>
                ) : (
                  <div className="space-y-2">
                    {completedTasks.map((task) => (
                      <div
                        key={task.id}
                        className="glass-card flex items-center justify-between gap-2.5 p-3"
                      >
                        <div className="min-w-0 flex-1">
                          <p
                            className="truncate text-[13px] font-medium line-through opacity-75"
                            style={{ color: "var(--text-primary)" }}
                          >
                            {task.title}
                          </p>
                          {task.completed_at && (
                            <p
                              className="mt-0.5 text-[11px]"
                              style={{ color: "var(--text-tertiary)" }}
                            >
                              完成于 {formatTimestamp(task.completed_at)}
                            </p>
                          )}
                        </div>
                        <button
                          type="button"
                          aria-label={`重新打开 ${task.title}`}
                          disabled={busyId === task.id}
                          onClick={() => void handleReopen(task)}
                          className="faro-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium disabled:opacity-50"
                          style={{
                            backgroundColor: "var(--accent-soft)",
                            color: "var(--accent)",
                          }}
                        >
                          <RotateCcw size={11} />
                          重新打开
                        </button>
                      </div>
                    ))}
                  </div>
                ))}

              {activeTab === "trash" &&
                (listLoading ? (
                  <p
                    className="py-10 text-center text-[12px]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    正在加载回收站...
                  </p>
                ) : trashTasks.length === 0 ? (
                  <div
                    className="flex h-36 flex-col items-center justify-center gap-1 text-[12px]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    <Trash2 size={18} className="opacity-50" />
                    <span>回收站是空的</span>
                  </div>
                ) : (
                  <div className="space-y-2">
                    {trashTasks.map((task) => (
                      <div
                        key={task.id}
                        className="glass-card flex items-center justify-between gap-2.5 p-3"
                      >
                        <div className="min-w-0 flex-1">
                          <p
                            className="truncate text-[13px] font-medium"
                            style={{ color: "var(--text-primary)" }}
                          >
                            {task.title}
                          </p>
                          <p
                            className="mt-0.5 text-[11px]"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            {task.start_date ?? "无日期"}
                          </p>
                        </div>
                        <button
                          type="button"
                          aria-label={`恢复 ${task.title}`}
                          disabled={busyId === task.id}
                          onClick={() => void handleRestore(task)}
                          className="faro-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium text-white disabled:opacity-50"
                          style={{ backgroundColor: "var(--accent)" }}
                        >
                          <RotateCcw size={11} />
                          恢复
                        </button>
                      </div>
                    ))}
                  </div>
                ))}

              {activeTab === "undo" &&
                (undoHistory.length === 0 ? (
                  <p
                    className="py-10 text-center text-[12px]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    暂无可撤销的操作记录
                  </p>
                ) : (
                  <div className="space-y-2.5">
                    {undoHistory.slice(0, 3).map((entry) => renderUndoCard(entry))}
                    {undoHistory.length > 3 && (
                      <CollapsibleSection
                        sectionId="history-undo-older"
                        title="更早记录"
                        badge={undoHistory.length - 3}
                        className="pt-1"
                        bodyClassName="pt-2"
                      >
                        <div className="space-y-2.5">
                          {undoHistory.slice(3).map((entry) => renderUndoCard(entry))}
                        </div>
                      </CollapsibleSection>
                    )}
                  </div>
                ))}

              {activeTab === "ai_activity" &&
                (aiEntries.length === 0 ? (
                  <p
                    className="py-10 text-center text-[12px]"
                    style={{ color: "var(--text-tertiary)" }}
                  >
                    暂无 AI / MCP / CLI 操作记录
                  </p>
                ) : (
                  <div className="space-y-2.5">
                    {aiEntries.map((entry) => renderUndoCard(entry))}
                  </div>
                ))}
            </div>
          </motion.aside>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
