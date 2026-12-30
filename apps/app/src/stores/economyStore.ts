import { create } from "zustand";
import {
  api,
  type CreateWishInput,
  type EconomySummary,
  type LedgerEntry,
  type LootDropResult,
  type UpdateWishInput,
  type Wish,
  type WishRedeemResult,
} from "../lib/api";

const SOUND_STORAGE_KEY = "faro:loot-sound-enabled";

function loadSoundPreference(): boolean {
  if (typeof window === "undefined") return true;
  try {
    const raw = window.localStorage.getItem(SOUND_STORAGE_KEY);
    if (raw === "false") return false;
    return true;
  } catch {
    return true;
  }
}

function saveSoundPreference(enabled: boolean): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(SOUND_STORAGE_KEY, enabled ? "true" : "false");
  } catch {
    // Ignore storage quota or sandbox errors.
  }
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export interface LootFeedbackEvent extends LootDropResult {
  seq: number;
  label?: string;
  eventKind: "task_finish" | "ice_start" | "wish_redeem";
  wishTitle?: string;
  wishCost?: number;
}

export interface EconomyStoreState {
  summary: EconomySummary | null;
  wishes: Wish[];
  ledger: LedgerEntry[];
  lastLoot: LootFeedbackEvent | null;
  soundEnabled: boolean;
  shimmerSeq: number;
  loading: boolean;
  error: string | null;

  refreshSummary: (todayDate: string) => Promise<EconomySummary | null>;
  refreshWishes: (includeArchived?: boolean) => Promise<Wish[]>;
  refreshLedger: (limit?: number) => Promise<LedgerEntry[]>;
  claimCompletion: (
    taskId: string,
    todayDate: string,
    title?: string,
  ) => Promise<LootDropResult | null>;
  claimIcebreaker: (
    taskId: string,
    todayDate: string,
    title?: string,
  ) => Promise<LootDropResult | null>;
  createWish: (input: CreateWishInput) => Promise<Wish>;
  updateWish: (id: string, input: UpdateWishInput) => Promise<Wish>;
  deleteWish: (id: string) => Promise<void>;
  lockT3: (id: string, todayDate?: string) => Promise<Wish>;
  redeemWish: (id: string, todayDate: string) => Promise<WishRedeemResult>;
  setSoundEnabled: (enabled: boolean) => void;
  clearLastLoot: () => void;
  clearError: () => void;
  reset: () => void;
}

let lootSeq = 0;

export const useEconomyStore = create<EconomyStoreState>((set, get) => ({
  summary: null,
  wishes: [],
  ledger: [],
  lastLoot: null,
  soundEnabled: loadSoundPreference(),
  shimmerSeq: 0,
  loading: false,
  error: null,

  refreshSummary: async (todayDate) => {
    if (typeof api.economySummary !== "function") return null;
    try {
      const prev = get().summary;
      const summary = await api.economySummary(todayDate);
      const balanceGrew =
        prev !== null &&
        (summary.spend_balance > prev.spend_balance ||
          summary.dream_balance > prev.dream_balance);
      set((s) => ({
        summary,
        shimmerSeq: balanceGrew ? s.shimmerSeq + 1 : s.shimmerSeq,
      }));
      return summary;
    } catch (err) {
      set({ error: errorMessage(err) });
      return null;
    }
  },

  refreshWishes: async (includeArchived = false) => {
    if (typeof api.wishList !== "function") return [];
    set({ loading: true, error: null });
    try {
      const wishes = await api.wishList(includeArchived);
      set({ wishes, loading: false });
      return wishes;
    } catch (err) {
      set({ loading: false, error: errorMessage(err) });
      return [];
    }
  },

  refreshLedger: async (limit = 30) => {
    if (typeof api.economyLedgerList !== "function") return [];
    try {
      const ledger = await api.economyLedgerList(limit);
      set({ ledger });
      return ledger;
    } catch (err) {
      set({ error: errorMessage(err) });
      return [];
    }
  },

  claimCompletion: async (taskId, todayDate, title) => {
    if (typeof api.economyClaimTaskCompletion !== "function") return null;
    try {
      const result = await api.economyClaimTaskCompletion(taskId, todayDate);
      const seq = ++lootSeq;
      set((s) => ({
        summary: result.summary,
        shimmerSeq: s.shimmerSeq + 1,
        lastLoot: {
          ...result,
          seq,
          label: title,
          eventKind: "task_finish",
        },
        error: null,
      }));
      return result;
    } catch (err) {
      set({ error: errorMessage(err) });
      return null;
    }
  },

  claimIcebreaker: async (taskId, todayDate, title) => {
    if (typeof api.economyClaimIcebreaker !== "function") return null;
    try {
      const result = await api.economyClaimIcebreaker(taskId, todayDate);
      const seq = ++lootSeq;
      set((s) => ({
        summary: result.summary,
        shimmerSeq: s.shimmerSeq + 1,
        lastLoot: {
          ...result,
          seq,
          label: title,
          eventKind: "ice_start",
        },
        error: null,
      }));
      return result;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  createWish: async (input) => {
    set({ error: null });
    try {
      const created = await api.wishCreate(input);
      set((s) => ({ wishes: [...s.wishes, created] }));
      return created;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  updateWish: async (id, input) => {
    set({ error: null });
    try {
      const updated = await api.wishUpdate(id, input);
      set((s) => ({
        wishes: s.wishes.map((w) => (w.id === id ? updated : w)),
      }));
      return updated;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  deleteWish: async (id) => {
    set({ error: null });
    try {
      await api.wishDelete(id);
      set((s) => ({
        wishes: s.wishes.filter((w) => w.id !== id),
      }));
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  lockT3: async (id, todayDate) => {
    set({ error: null });
    try {
      const locked = await api.wishLockT3(id);
      set((s) => ({
        wishes: s.wishes.map((w) => {
          if (w.id === locked.id) return locked;
          if (w.tier === "t3" && w.status === "locked_t3") {
            return { ...w, status: "active" };
          }
          return w;
        }),
      }));
      if (todayDate) {
        void get().refreshSummary(todayDate);
      }
      return locked;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  redeemWish: async (id, todayDate) => {
    set({ error: null });
    try {
      const res = await api.wishRedeem(id, todayDate);
      const seq = ++lootSeq;
      set((s) => ({
        summary: res.summary,
        shimmerSeq: s.shimmerSeq + 1,
        wishes: s.wishes.map((w) => (w.id === res.wish.id ? res.wish : w)),
        lastLoot: {
          entry: res.entry,
          released_entry: null,
          rarity: "epic",
          spend_awarded: 0,
          dream_awarded: 0,
          held_in_bag: 0,
          released_from_bag: 0,
          combo_count: res.summary.today_combo_count,
          wip_overloaded: res.summary.wip_overloaded,
          summary: res.summary,
          seq,
          label: res.wish.title,
          eventKind: "wish_redeem",
          wishTitle: res.wish.title,
          wishCost: res.wish.cost,
        },
      }));
      return res;
    } catch (err) {
      set({ error: errorMessage(err) });
      throw err;
    }
  },

  setSoundEnabled: (enabled) => {
    saveSoundPreference(enabled);
    set({ soundEnabled: enabled });
  },

  clearLastLoot: () => set({ lastLoot: null }),
  clearError: () => set({ error: null }),
  reset: () => {
    lootSeq = 0;
    set({
      summary: null,
      wishes: [],
      ledger: [],
      lastLoot: null,
      soundEnabled: true,
      shimmerSeq: 0,
      loading: false,
      error: null,
    });
  },
}));
