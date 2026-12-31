import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { CheckCircle2, History, RotateCcw, Terminal, X } from "lucide-react";
import { useBackHandler } from "../hooks/useBackHandler";
import { useAppStore } from "../stores/appStore";
import { CollapsibleSection } from "./CollapsibleSection";
import { SPRING_SNAPPY } from "./MotionPrimitives";

function formatTimestamp(ms: number): string {
  const dt = new Date(ms);
  const mm = String(dt.getMonth() + 1).padStart(2, "0");
  const dd = String(dt.getDate()).padStart(2, "0");
  const hh = String(dt.getHours()).padStart(2, "0");
  const min = String(dt.getMinutes()).padStart(2, "0");
  return `${mm}-${dd} ${hh}:${min}`;
}

export function UndoHistoryDrawer() {
  const open = useAppStore((s) => s.undoDrawerOpen);
  const undoHistory = useAppStore((s) => s.undoHistory);
  const setUndoDrawerOpen = useAppStore((s) => s.setUndoDrawerOpen);
  const undoBatch = useAppStore((s) => s.undoBatch);

  const [busyBatchId, setBusyBatchId] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useBackHandler(
    open,
    () => setUndoDrawerOpen(false),
    "undo-history",
  );

  useEffect(() => {
    if (!open) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        setUndoDrawerOpen(false);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, setUndoDrawerOpen]);

  async function handleUndo(batchId: string) {
    setBusyBatchId(batchId);
    setError(null);
    setFeedback(null);
    try {
      const summary = await undoBatch(batchId);
      setFeedback(
        `已撤销「${summary.summary}」，恢复 ${summary.restored_task_count} 项任务`,
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyBatchId(null);
    }
  }

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="undo-history-backdrop"
          data-testid="undo-history-drawer"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.16 }}
          className="fixed inset-0 z-40 flex justify-end bg-black/20 backdrop-blur-[2px]"
          onClick={(e) => {
            if (e.target === e.currentTarget) {
              setUndoDrawerOpen(false);
            }
          }}
        >
          <motion.aside
            initial={{ x: "100%" }}
            animate={{ x: 0 }}
            exit={{ x: "100%", transition: { duration: 0.15, ease: [0.22, 1, 0.36, 1] } }}
            transition={SPRING_SNAPPY}
            className="glass-drawer flex h-full w-full max-w-md flex-col"
          >
        <header
          className="flex items-center justify-between px-5 py-4"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center gap-2">
            <History size={18} style={{ color: "var(--accent)" }} />
            <h2
              className="text-base font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              撤销历史
            </h2>
          </div>
          <button
            type="button"
            aria-label="关闭撤销历史"
            onClick={() => setUndoDrawerOpen(false)}
            className="faro-transition flex h-8 w-8 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
            style={{ color: "var(--text-secondary)" }}
          >
            <X size={16} />
          </button>
        </header>

        <div className="custom-scrollbar flex-1 overflow-y-auto p-4">
          {feedback && (
            <div
              className="mb-3 flex items-center gap-2 rounded-xl px-3 py-2 text-xs"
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
            <div className="mb-3 rounded-xl bg-rose-500/10 px-3 py-2 text-xs text-rose-500">
              {error}
            </div>
          )}

          {undoHistory.length === 0 ? (
            <div
              className="flex h-40 flex-col items-center justify-center text-center text-sm"
              style={{ color: "var(--text-tertiary)" }}
            >
              暂无可撤销的操作批次
            </div>
          ) : (
            <div className="space-y-2.5">
              {undoHistory.slice(0, 3).map((entry) => {
                const isCli = entry.source.toLowerCase() === "cli";
                const isUndone = entry.undone_at !== null;
                const isBusy = busyBatchId === entry.batch_id;
                return (
                  <div
                    key={entry.batch_id}
                    data-testid={`undo-entry-${entry.batch_id}`}
                    className="glass-card p-3.5"
                    style={{
                      opacity: isUndone ? 0.65 : 1,
                    }}
                  >
                    <div className="flex items-start justify-between gap-3">
                      <div className="min-w-0 flex-1">
                        <div className="mb-1.5 flex items-center gap-1.5">
                          <span
                            className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.625rem] font-semibold uppercase"
                            style={{
                              backgroundColor: isCli
                                ? "var(--accent-soft)"
                                : "var(--bg-hover)",
                              color: isCli
                                ? "var(--accent)"
                                : "var(--text-secondary)",
                            }}
                          >
                            {isCli && <Terminal size={10} />}
                            {isCli ? "CLI" : "GUI"}
                          </span>
                          <span
                            className="text-[0.6875rem]"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            {formatTimestamp(entry.created_at)}
                          </span>
                          {isUndone && (
                            <span
                              className="rounded-full px-2 py-0.5 text-[0.625rem] font-medium"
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
                          className="text-sm font-medium leading-snug"
                          style={{ color: "var(--text-primary)" }}
                        >
                          {entry.summary}
                        </p>
                        <p
                          className="mt-1 truncate font-mono text-[0.625rem]"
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
                          className="faro-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                          style={{ backgroundColor: "var(--accent)" }}
                        >
                          <RotateCcw size={12} />
                          {isBusy ? "撤销中" : "撤销"}
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}

              {undoHistory.length > 3 && (
                <CollapsibleSection
                  sectionId="undo-history-older"
                  title="更早的操作"
                  badge={undoHistory.length - 3}
                  className="pt-1"
                  bodyClassName="pt-2"
                >
                  <div className="space-y-2.5">
                    {undoHistory.slice(3).map((entry) => {
                      const isCli = entry.source.toLowerCase() === "cli";
                      const isUndone = entry.undone_at !== null;
                      const isBusy = busyBatchId === entry.batch_id;
                      return (
                        <div
                          key={entry.batch_id}
                          data-testid={`undo-entry-${entry.batch_id}`}
                          className="glass-card p-3.5"
                          style={{
                            opacity: isUndone ? 0.65 : 1,
                          }}
                        >
                          <div className="flex items-start justify-between gap-3">
                            <div className="min-w-0 flex-1">
                              <div className="mb-1.5 flex items-center gap-1.5">
                                <span
                                  className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[0.625rem] font-semibold uppercase"
                                  style={{
                                    backgroundColor: isCli
                                      ? "var(--accent-soft)"
                                      : "var(--bg-hover)",
                                    color: isCli
                                      ? "var(--accent)"
                                      : "var(--text-secondary)",
                                  }}
                                >
                                  {isCli && <Terminal size={10} />}
                                  {isCli ? "CLI" : "GUI"}
                                </span>
                                <span
                                  className="text-[0.6875rem]"
                                  style={{ color: "var(--text-tertiary)" }}
                                >
                                  {formatTimestamp(entry.created_at)}
                                </span>
                                {isUndone && (
                                  <span
                                    className="rounded-full px-2 py-0.5 text-[0.625rem] font-medium"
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
                                className="text-sm font-medium leading-snug"
                                style={{ color: "var(--text-primary)" }}
                              >
                                {entry.summary}
                              </p>
                              <p
                                className="mt-1 truncate font-mono text-[0.625rem]"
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
                                className="faro-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                                style={{ backgroundColor: "var(--accent)" }}
                              >
                                <RotateCcw size={12} />
                                {isBusy ? "撤销中" : "撤销"}
                              </button>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </CollapsibleSection>
              )}
            </div>
          )}
        </div>
      </motion.aside>
    </motion.div>
      )}
    </AnimatePresence>
  );
}
