import { create } from "zustand";
import { api, type FocusMode, type FocusSession } from "../lib/api";

export type FocusPhase = "focus" | "break";
export type BreakKind = "short" | "long";

export const DEFAULT_MIN_PERSIST_SEC = 60;

function formatDurationLocal(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const secs = safe % 60;
  if (hours > 0) {
    return mins > 0 ? `${hours} 小时 ${mins} 分钟` : `${hours} 小时`;
  }
  if (mins > 0) {
    return `${mins} 分钟`;
  }
  return `${secs} 秒`;
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export interface FocusStoreState {
  phase: FocusPhase;
  mode: FocusMode;
  selectedTaskId: string;
  customTitle: string;
  targetMinutes: number;
  shortBreakMinutes: number;
  longBreakMinutes: number;

  // Persisted focus session state (backed by focus_sessions in SQLite)
  activeSession: FocusSession | null;
  startedAtMs: number | null;
  elapsedSec: number;
  note: string;

  // Purely client-side break timer state (never logged to focus_sessions)
  activeBreakKind: BreakKind | null;
  breakRunning: boolean;
  breakTargetMinutes: number;
  breakStartedAtMs: number | null;
  breakElapsedSec: number;

  justFinishedFocus: boolean;
  feedback: string | null;
  error: string | null;
  busy: boolean;

  setSelectedTaskId: (taskId: string, taskTitle?: string) => void;
  setCustomTitle: (title: string) => void;
  setTargetMinutes: (minutes: number) => void;
  setShortBreakMinutes: (minutes: number) => void;
  setLongBreakMinutes: (minutes: number) => void;
  setNote: (note: string) => void;
  clearFeedback: () => void;
  clearError: () => void;

  tick: () => void;
  startFocus: (effectiveTitle: string) => Promise<FocusSession | null>;
  switchMode: (nextMode: FocusMode) => Promise<void>;
  finishFocus: (minPersistSec?: number) => Promise<FocusSession | null>;
  startBreak: (kind: BreakKind) => void;
  endBreak: (completed?: boolean) => void;
  reset: () => void;
}

const INITIAL_DATA = {
  phase: "focus" as FocusPhase,
  mode: "countdown" as FocusMode,
  selectedTaskId: "",
  customTitle: "",
  targetMinutes: 25,
  shortBreakMinutes: 5,
  longBreakMinutes: 15,

  activeSession: null as FocusSession | null,
  startedAtMs: null as number | null,
  elapsedSec: 0,
  note: "",

  activeBreakKind: null as BreakKind | null,
  breakRunning: false,
  breakTargetMinutes: 5,
  breakStartedAtMs: null as number | null,
  breakElapsedSec: 0,

  justFinishedFocus: false,
  feedback: null as string | null,
  error: null as string | null,
  busy: false,
};

export const useFocusStore = create<FocusStoreState>((set, get) => ({
  ...INITIAL_DATA,

  setSelectedTaskId: (taskId, taskTitle) => {
    set({
      selectedTaskId: taskId,
      customTitle: taskId ? (taskTitle ?? get().customTitle) : "",
    });
  },

  setCustomTitle: (customTitle) => set({ customTitle }),

  setTargetMinutes: (minutes) =>
    set({ targetMinutes: Math.min(180, Math.max(1, Math.round(minutes) || 25)) }),

  setShortBreakMinutes: (minutes) =>
    set({ shortBreakMinutes: Math.min(60, Math.max(1, Math.round(minutes) || 5)) }),

  setLongBreakMinutes: (minutes) =>
    set({ longBreakMinutes: Math.min(60, Math.max(1, Math.round(minutes) || 15)) }),

  setNote: (note) => set({ note }),
  clearFeedback: () => set({ feedback: null }),
  clearError: () => set({ error: null }),

  tick: () => {
    const state = get();
    const now = Date.now();
    if (state.activeSession && state.startedAtMs !== null) {
      const nextElapsed = Math.max(0, Math.floor((now - state.startedAtMs) / 1000));
      if (nextElapsed !== state.elapsedSec) {
        set({ elapsedSec: nextElapsed });
      }
    } else if (state.breakRunning && state.breakStartedAtMs !== null) {
      const nextBreakElapsed = Math.max(
        0,
        Math.floor((now - state.breakStartedAtMs) / 1000),
      );
      if (nextBreakElapsed !== state.breakElapsedSec) {
        set({ breakElapsedSec: nextBreakElapsed });
      }
    }
  },

  startFocus: async (effectiveTitle) => {
    const state = get();
    if (state.activeSession || state.busy) return null;
    set({ busy: true, error: null, feedback: null });
    const now = Date.now();
    try {
      const session = await api.focusStart(
        state.selectedTaskId || null,
        effectiveTitle,
        state.mode,
        now,
      );
      set({
        phase: "focus",
        activeSession: session,
        startedAtMs: now,
        elapsedSec: 0,
        activeBreakKind: null,
        breakRunning: false,
        breakStartedAtMs: null,
        breakElapsedSec: 0,
        justFinishedFocus: false,
        busy: false,
      });
      return session;
    } catch (err) {
      set({ busy: false, error: errorMessage(err) });
      return null;
    }
  },

  switchMode: async (nextMode) => {
    const state = get();
    if (nextMode === state.mode && state.phase === "focus") return;
    set({ error: null });
    if (!state.activeSession) {
      set({ mode: nextMode, phase: "focus" });
      return;
    }
    if (state.busy) return;
    set({ busy: true });
    try {
      const updated = await api.focusSwitchMode(state.activeSession.id, nextMode);
      // Preserve startedAtMs and elapsedSec without resetting
      const elapsed =
        state.startedAtMs !== null
          ? Math.max(0, Math.floor((Date.now() - state.startedAtMs) / 1000))
          : state.elapsedSec;
      set({
        activeSession: updated,
        mode: nextMode,
        phase: "focus",
        elapsedSec: elapsed,
        busy: false,
      });
    } catch (err) {
      set({ busy: false, error: errorMessage(err) });
    }
  },

  finishFocus: async (minPersistSec = DEFAULT_MIN_PERSIST_SEC) => {
    const state = get();
    if (!state.activeSession || state.busy) return null;
    set({ busy: true, error: null });
    const endedAt = Date.now();
    const finalElapsed =
      state.startedAtMs !== null
        ? Math.max(state.elapsedSec, Math.floor((endedAt - state.startedAtMs) / 1000))
        : state.elapsedSec;
    try {
      const saved = await api.focusFinish(
        state.activeSession.id,
        endedAt,
        minPersistSec,
        state.note.trim() || null,
      );
      set({
        activeSession: null,
        startedAtMs: null,
        elapsedSec: 0,
        note: "",
        justFinishedFocus: Boolean(saved),
        feedback: saved
          ? `已记录 ${formatDurationLocal(saved.duration_sec ?? finalElapsed)} 到日历实际专注轨道`
          : `专注时长不足 ${minPersistSec} 秒，已放弃写入日历`,
        busy: false,
      });
      return saved;
    } catch (err) {
      set({ busy: false, error: errorMessage(err) });
      return null;
    }
  },

  startBreak: (kind) => {
    const state = get();
    if (state.activeSession) return;
    const durationMin =
      kind === "short" ? state.shortBreakMinutes : state.longBreakMinutes;
    set({
      phase: "break",
      activeBreakKind: kind,
      breakTargetMinutes: durationMin,
      breakStartedAtMs: Date.now(),
      breakElapsedSec: 0,
      breakRunning: true,
      justFinishedFocus: false,
      error: null,
      feedback: null,
    });
  },

  endBreak: (completed = false) => {
    set({
      phase: "focus",
      activeBreakKind: null,
      breakRunning: false,
      breakStartedAtMs: null,
      breakElapsedSec: 0,
      feedback: completed ? "休息结束，准备开启下一轮专注" : "已结束休息（未计入专注记录）",
      error: null,
    });
  },

  reset: () => set({ ...INITIAL_DATA }),
}));
