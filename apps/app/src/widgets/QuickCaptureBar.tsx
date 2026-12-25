import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Calendar, Clock, CornerDownLeft, Flag, Search } from "lucide-react";
import { api, hasTauriRuntime, type QuickCaptureDraft } from "../lib/api";
import { detectLocalTimezone } from "../stores/appStore";
import { PRIORITY_COLOR, PRIORITY_LABEL } from "../components/PriorityPicker";
import { formatTimeHHMM } from "../components/calendar/layout";

const PARSE_DEBOUNCE_MS = 140;

export function QuickCaptureBar() {
  const timezone = useMemo(() => detectLocalTimezone(), []);
  const inputRef = useRef<HTMLInputElement>(null);
  const parseSeqRef = useRef(0);

  const [raw, setRaw] = useState("");
  const [draft, setDraft] = useState<QuickCaptureDraft | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
    const handleWindowFocus = () => {
      inputRef.current?.focus();
    };
    window.addEventListener("focus", handleWindowFocus);
    return () => window.removeEventListener("focus", handleWindowFocus);
  }, []);

  useEffect(() => {
    const trimmed = raw.trim();
    if (!trimmed) {
      parseSeqRef.current += 1;
      setDraft(null);
      setError(null);
      return;
    }

    const seq = ++parseSeqRef.current;
    const timer = window.setTimeout(() => {
      void api
        .quickCaptureParse(trimmed, timezone)
        .then((parsed) => {
          if (seq === parseSeqRef.current) {
            setDraft(parsed);
            setError(null);
          }
        })
        .catch((err) => {
          if (seq === parseSeqRef.current) {
            setError(err instanceof Error ? err.message : String(err));
          }
        });
    }, PARSE_DEBOUNCE_MS);

    return () => window.clearTimeout(timer);
  }, [raw, timezone]);

  async function hideWindow() {
    if (!hasTauriRuntime()) return;
    try {
      await getCurrentWindow().hide();
    } catch {
      // Ignore hide errors during teardown.
    }
  }

  async function handleSubmit() {
    const trimmed = raw.trim();
    if (!trimmed || submitting) return;
    setSubmitting(true);
    try {
      await api.quickCaptureSubmit(trimmed, null, timezone);
      setRaw("");
      setDraft(null);
      setError(null);
      await hideWindow();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  function handleKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Enter") {
      e.preventDefault();
      void handleSubmit();
    } else if (e.key === "Escape") {
      e.preventDefault();
      void hideWindow();
    }
  }

  const dateLabel = useMemo(() => {
    if (!draft?.start_date) return null;
    if (draft.end_date && draft.end_date !== draft.start_date) {
      return `${draft.start_date} ~ ${draft.end_date}`;
    }
    return draft.start_date;
  }, [draft]);

  const timeRangeLabel = useMemo(() => {
    if (!draft || draft.is_all_day || draft.start_at === null) return null;
    const start = formatTimeHHMM(draft.start_at);
    if (draft.end_at !== null && draft.end_at > draft.start_at) {
      return `${start}–${formatTimeHHMM(draft.end_at)}`;
    }
    return start;
  }, [draft]);

  const hasChips = Boolean(
    draft && (dateLabel || timeRangeLabel || draft.priority !== "none" || draft.tags.length > 0),
  );

  return (
    <div
      data-testid="quick-capture-bar"
      className="flex h-full w-full flex-col overflow-hidden"
      style={{
        borderRadius: "var(--radius-card)",
        border: "1px solid var(--border-strong)",
        backgroundColor: "var(--bg-glass-strong)",
        backdropFilter: "blur(calc(var(--blur-radius) + 6px)) saturate(155%)",
        WebkitBackdropFilter: "blur(calc(var(--blur-radius) + 6px)) saturate(155%)",
        boxShadow: "var(--shadow-elevated)",
        color: "var(--text-primary)",
      }}
    >
      <div className="flex shrink-0 items-center gap-2.5 px-4 py-3">
        <Search size={18} style={{ color: "var(--accent)" }} className="shrink-0" />
        <input
          ref={inputRef}
          type="text"
          aria-label="快速添加任务"
          value={raw}
          disabled={submitting}
          onChange={(e) => setRaw(e.target.value)}
          onKeyDown={handleKeyDown}
          placeholder="输入待办（例如：明天 15:00-16:00 开会 !高 #工作）"
          className="min-w-0 flex-1 bg-transparent text-sm font-medium outline-none"
          style={{ color: "var(--text-primary)" }}
        />
        <button
          type="button"
          aria-label="提交任务"
          disabled={submitting || !raw.trim()}
          onClick={() => void handleSubmit()}
          className="dida-transition inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 text-xs font-medium text-white disabled:opacity-35"
          style={{ backgroundColor: "var(--accent)" }}
        >
          <CornerDownLeft size={12} />
          添加
        </button>
      </div>

      <div
        className="flex min-h-0 flex-1 items-center justify-between gap-2 border-t px-4 py-2 text-[11px]"
        style={{
          borderColor: "var(--border-subtle)",
          backgroundColor: "var(--bg-hover)",
        }}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          {error ? (
            <span role="alert" style={{ color: "#ef4444" }}>
              {error}
            </span>
          ) : hasChips && draft ? (
            <>
              {dateLabel && (
                <span
                  className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium tabular-nums"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  <Calendar size={10} />
                  {dateLabel}
                </span>
              )}
              {timeRangeLabel && (
                <span
                  className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium tabular-nums"
                  style={{
                    backgroundColor: "rgba(16, 185, 129, 0.14)",
                    color: "#059669",
                  }}
                >
                  <Clock size={10} />
                  {timeRangeLabel}
                </span>
              )}
              {draft.priority !== "none" && (
                <span
                  className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium"
                  style={{
                    backgroundColor: "var(--bg-elevated)",
                    color: PRIORITY_COLOR[draft.priority],
                    border: `1px solid ${PRIORITY_COLOR[draft.priority]}`,
                  }}
                >
                  <Flag size={10} fill="currentColor" />
                  {PRIORITY_LABEL[draft.priority]}优先级
                </span>
              )}
              {draft.tags.map((tag) => (
                <span
                  key={tag}
                  className="inline-flex items-center gap-0.5 rounded-full px-2 py-0.5 font-medium"
                  style={{
                    backgroundColor: "var(--bg-elevated)",
                    color: "var(--text-secondary)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  #{tag}
                </span>
              ))}
            </>
          ) : (
            <span style={{ color: "var(--text-tertiary)" }}>
              支持自然语言识别日期、时间段、优先级与 #标签
            </span>
          )}
        </div>

        <span className="shrink-0 text-[10px]" style={{ color: "var(--text-tertiary)" }}>
          Enter 创建 · Esc 隐藏
        </span>
      </div>
    </div>
  );
}
