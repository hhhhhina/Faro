import { create } from "zustand";
import type { ActiveView, TodayScope } from "./appStore";

const MAX_HISTORY_ENTRIES = 50;

export interface OverlayEntry {
  id: string;
  close: () => void;
}

function scopesEqual(a: TodayScope, b: TodayScope): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "list" && b.kind === "list") {
    return a.listId === b.listId;
  }
  if (a.kind === "tag" && b.kind === "tag") {
    return a.tag === b.tag;
  }
  return true;
}

export function viewsEqual(a: ActiveView, b: ActiveView): boolean {
  if (a.key !== b.key) return false;
  if (a.key === "today" && b.key === "today") {
    return (
      scopesEqual(a.scope ?? { kind: "today" }, b.scope ?? { kind: "today" }) &&
      (a.displayMode ?? "list") === (b.displayMode ?? "list")
    );
  }
  if (a.key === "calendar" && b.key === "calendar") {
    return a.initialDate === b.initialDate && a.initialMode === b.initialMode;
  }
  if (a.key === "focus" && b.key === "focus") {
    return (a.tab ?? "timer") === (b.tab ?? "timer");
  }
  return true;
}

function appendBounded(stack: ActiveView[], entry: ActiveView): ActiveView[] {
  const next = [...stack, entry];
  if (next.length > MAX_HISTORY_ENTRIES) {
    return next.slice(next.length - MAX_HISTORY_ENTRIES);
  }
  return next;
}

export interface NavigationStoreState {
  backStack: ActiveView[];
  forwardStack: ActiveView[];
  overlays: OverlayEntry[];

  recordNavigation: (from: ActiveView, to: ActiveView) => void;
  registerOverlay: (id: string, close: () => void) => () => void;
  popTopOverlay: () => boolean;
  goBack: (
    currentView: ActiveView,
    applyView: (view: ActiveView) => void,
  ) => boolean;
  goForward: (
    currentView: ActiveView,
    applyView: (view: ActiveView) => void,
  ) => boolean;
  reset: () => void;
}

export const useNavigationStore = create<NavigationStoreState>((set, get) => ({
  backStack: [],
  forwardStack: [],
  overlays: [],

  recordNavigation: (from, to) => {
    if (viewsEqual(from, to)) return;
    set((state) => {
      const top = state.backStack[state.backStack.length - 1];
      const nextBack =
        top && viewsEqual(top, from)
          ? state.backStack
          : appendBounded(state.backStack, from);
      return {
        backStack: nextBack,
        forwardStack: [],
      };
    });
  },

  registerOverlay: (id, close) => {
    const entry: OverlayEntry = { id, close };
    set((state) => ({
      overlays: [...state.overlays.filter((item) => item.id !== id), entry],
    }));

    let removed = false;
    return () => {
      if (removed) return;
      removed = true;
      set((state) => {
        if (!state.overlays.includes(entry)) return state;
        return {
          overlays: state.overlays.filter((item) => item !== entry),
        };
      });
    };
  },

  popTopOverlay: () => {
    const { overlays } = get();
    if (overlays.length === 0) return false;
    const top = overlays[overlays.length - 1];
    set({ overlays: overlays.slice(0, -1) });
    top.close();
    return true;
  },

  goBack: (currentView, applyView) => {
    if (get().popTopOverlay()) {
      return true;
    }
    const { backStack, forwardStack } = get();
    if (backStack.length === 0) {
      return false;
    }
    const prev = backStack[backStack.length - 1];
    set({
      backStack: backStack.slice(0, -1),
      forwardStack: appendBounded(forwardStack, currentView),
    });
    applyView(prev);
    return true;
  },

  goForward: (currentView, applyView) => {
    const { overlays, forwardStack, backStack } = get();
    if (overlays.length > 0 || forwardStack.length === 0) {
      return false;
    }
    const next = forwardStack[forwardStack.length - 1];
    set({
      forwardStack: forwardStack.slice(0, -1),
      backStack: appendBounded(backStack, currentView),
    });
    applyView(next);
    return true;
  },

  reset: () => {
    set({ backStack: [], forwardStack: [], overlays: [] });
  },
}));
