import { create } from "zustand";
import {
  api,
  type AiAcceptAllOutcome,
  type AiHubStatus,
  type AiProposal,
  type AiProposalAcceptOutcome,
  type AiRequest,
  type AiRequestKind,
  type AiWritePolicy,
  type BatchUndoEntry,
} from "../lib/api";
import { useAppStore } from "./appStore";
import { usePreferencesStore } from "./preferencesStore";
import { useThemeStore } from "./themeStore";

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

let loadSeq = 0;

export interface AiHubStoreState {
  status: AiHubStatus | null;
  requests: AiRequest[];
  proposals: AiProposal[];
  activity: BatchUndoEntry[];
  loading: boolean;
  error: string | null;
  mutatingId: string | null;

  loadAll: () => Promise<void>;
  refreshActivity: () => Promise<void>;
  setWritePolicy: (policy: AiWritePolicy) => Promise<void>;
  createRequest: (
    text: string,
    kind?: AiRequestKind,
    contextJson?: Record<string, unknown> | null,
  ) => Promise<AiRequest>;
  cancelRequest: (id: string) => Promise<void>;
  acceptProposal: (id: string) => Promise<AiProposalAcceptOutcome>;
  acceptAllProposals: () => Promise<AiAcceptAllOutcome>;
  rejectProposal: (id: string) => Promise<void>;
  undoActivityBatch: (batchId: string) => Promise<void>;
  clearError: () => void;
}

export const useAiHubStore = create<AiHubStoreState>((set, get) => ({
  status: null,
  requests: [],
  proposals: [],
  activity: [],
  loading: false,
  error: null,
  mutatingId: null,

  loadAll: async () => {
    const seq = ++loadSeq;
    set({ loading: true });

    const statusPromise =
      typeof api.aiHubStatusGet === "function"
        ? api.aiHubStatusGet()
        : Promise.resolve(get().status);
    const requestsPromise =
      typeof api.aiRequestList === "function"
        ? api.aiRequestList({ limit: 50 })
        : Promise.resolve(get().requests);
    const proposalsPromise =
      typeof api.aiProposalList === "function"
        ? api.aiProposalList({ limit: 50 })
        : Promise.resolve(get().proposals);
    const activityPromise =
      typeof api.aiActivityList === "function"
        ? api.aiActivityList(50)
        : Promise.resolve(get().activity);

    const [statusRes, reqRes, propRes, actRes] = await Promise.allSettled([
      statusPromise,
      requestsPromise,
      proposalsPromise,
      activityPromise,
    ]);

    if (seq !== loadSeq) return;

    const patch: Partial<AiHubStoreState> = { loading: false };
    const errors: string[] = [];

    if (statusRes.status === "fulfilled") {
      patch.status = statusRes.value ?? null;
    } else {
      errors.push(errorMessage(statusRes.reason));
    }

    if (reqRes.status === "fulfilled") {
      patch.requests = Array.isArray(reqRes.value) ? reqRes.value : [];
    } else {
      errors.push(errorMessage(reqRes.reason));
    }

    if (propRes.status === "fulfilled") {
      patch.proposals = Array.isArray(propRes.value) ? propRes.value : [];
    } else {
      errors.push(errorMessage(propRes.reason));
    }

    if (actRes.status === "fulfilled") {
      patch.activity = Array.isArray(actRes.value) ? actRes.value : [];
    } else {
      errors.push(errorMessage(actRes.reason));
    }

    patch.error = errors.length > 0 ? errors.join("；") : null;
    set(patch);
  },

  refreshActivity: async () => {
    const seq = ++loadSeq;
    set({ loading: true });
    try {
      const items =
        typeof api.aiActivityList === "function"
          ? await api.aiActivityList(50)
          : get().activity;
      if (seq !== loadSeq) return;
      set({
        activity: Array.isArray(items) ? items : [],
        loading: false,
        error: null,
      });
    } catch (err) {
      if (seq !== loadSeq) return;
      set({
        loading: false,
        error: errorMessage(err),
      });
    }
  },

  setWritePolicy: async (policy) => {
    set({ mutatingId: "policy", error: null });
    try {
      const nextStatus = await api.aiWritePolicySet(policy);
      set((state) => ({
        status: nextStatus ?? (state.status ? { ...state.status, write_policy: policy } : null),
        mutatingId: null,
      }));
    } catch (err) {
      set({ error: errorMessage(err), mutatingId: null });
      throw err;
    }
  },

  createRequest: async (text, kind = "request", contextJson = null) => {
    const trimmed = text.trim();
    if (!trimmed) {
      const msg = "委托内容不能为空";
      set({ error: msg });
      throw new Error(msg);
    }
    set({ mutatingId: "create-request", error: null });
    try {
      const created = await api.aiRequestCreate(trimmed, kind, contextJson);
      set({ mutatingId: null });
      await get().loadAll();
      return created;
    } catch (err) {
      set({ error: errorMessage(err), mutatingId: null });
      throw err;
    }
  },

  cancelRequest: async (id) => {
    set({ mutatingId: id, error: null });
    try {
      await api.aiRequestCancel(id);
      set({ mutatingId: null });
      await get().loadAll();
    } catch (err) {
      set({ error: errorMessage(err), mutatingId: null });
      throw err;
    }
  },

  acceptProposal: async (id) => {
    set({ mutatingId: id, error: null });
    try {
      const outcome = await api.aiProposalAccept(id);
      set({ mutatingId: null });
      const tasks: Array<Promise<unknown>> = [get().loadAll()];
      if (outcome.applied) {
        useAppStore.getState().bumpDataVersion();
        tasks.push(useAppStore.getState().refreshAll());
        tasks.push(usePreferencesStore.getState().loadAll());
        if (outcome.appearance_changed) {
          tasks.push(useThemeStore.getState().loadAppearance());
        }
      }
      await Promise.allSettled(tasks);
      return outcome;
    } catch (err) {
      set({ error: errorMessage(err), mutatingId: null });
      throw err;
    }
  },

  acceptAllProposals: async () => {
    set({ mutatingId: "accept-all", error: null });
    try {
      const outcome = await api.aiProposalAcceptAll();
      set({ mutatingId: null });
      const tasks: Array<Promise<unknown>> = [get().loadAll()];
      if (outcome.accepted > 0) {
        useAppStore.getState().bumpDataVersion();
        tasks.push(useAppStore.getState().refreshAll());
        tasks.push(usePreferencesStore.getState().loadAll());
        if (outcome.outcomes.some((o) => o.applied && o.appearance_changed)) {
          tasks.push(useThemeStore.getState().loadAppearance());
        }
      }
      await Promise.allSettled(tasks);
      return outcome;
    } catch (err) {
      set({ error: errorMessage(err), mutatingId: null });
      throw err;
    }
  },

  rejectProposal: async (id) => {
    set({ mutatingId: id, error: null });
    try {
      await api.aiProposalReject(id);
      set({ mutatingId: null });
      await get().loadAll();
    } catch (err) {
      set({ error: errorMessage(err), mutatingId: null });
      throw err;
    }
  },

  undoActivityBatch: async (batchId) => {
    set({ mutatingId: batchId, error: null });
    try {
      await api.undoBatch(batchId);
      set({ mutatingId: null });
      useAppStore.getState().bumpDataVersion();
      await Promise.allSettled([
        get().loadAll(),
        useAppStore.getState().refreshAll(),
      ]);
    } catch (err) {
      set({ error: errorMessage(err), mutatingId: null });
      throw err;
    }
  },

  clearError: () => set({ error: null }),
}));
