import { create } from "zustand";
import {
  api,
  DEFAULT_APP_PREFERENCES,
  DEFAULT_DEVICE_REMINDER_SETTINGS,
  type AppPreferences,
  type DeviceReminderSettings,
} from "../lib/api";

export { DEFAULT_APP_PREFERENCES, DEFAULT_DEVICE_REMINDER_SETTINGS };

function clonePreferences(prefs: AppPreferences): AppPreferences {
  return {
    ...prefs,
    reminder_snooze_presets: [...prefs.reminder_snooze_presets],
  };
}

function cloneReminderSettings(
  settings: DeviceReminderSettings,
): DeviceReminderSettings {
  return { ...settings };
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export interface PreferencesStoreState {
  preferences: AppPreferences;
  reminderSettings: DeviceReminderSettings;
  loaded: boolean;
  saving: boolean;
  error: string | null;

  loadAll: () => Promise<void>;
  updatePreferences: (patch: Partial<AppPreferences>) => Promise<AppPreferences>;
  resetPreferences: () => Promise<AppPreferences>;
  updateReminderSettings: (
    patch: Partial<DeviceReminderSettings>,
  ) => Promise<DeviceReminderSettings>;
  resetReminderSettings: () => Promise<DeviceReminderSettings>;
  importCustomSound: (
    filename: string,
    bytesBase64: string,
  ) => Promise<DeviceReminderSettings>;
  clearCustomSound: () => Promise<DeviceReminderSettings>;
  clearError: () => void;
}

let prefsSaveSeq = 0;
let reminderSaveSeq = 0;

export const usePreferencesStore = create<PreferencesStoreState>((set, get) => ({
  preferences: clonePreferences(DEFAULT_APP_PREFERENCES),
  reminderSettings: cloneReminderSettings(DEFAULT_DEVICE_REMINDER_SETTINGS),
  loaded: false,
  saving: false,
  error: null,

  loadAll: async () => {
    const startPrefsSeq = prefsSaveSeq;
    const startReminderSeq = reminderSaveSeq;

    const prefsPromise =
      typeof api.appPreferencesGet === "function"
        ? api.appPreferencesGet()
        : Promise.resolve(get().preferences);
    const reminderPromise =
      typeof api.deviceReminderSettingsGet === "function"
        ? api.deviceReminderSettingsGet()
        : Promise.resolve(get().reminderSettings);

    const [prefsResult, reminderResult] = await Promise.allSettled([
      prefsPromise,
      reminderPromise,
    ]);

    const nextState: Partial<PreferencesStoreState> = { loaded: true };
    const errors: string[] = [];

    if (prefsResult.status === "fulfilled") {
      if (startPrefsSeq === prefsSaveSeq && prefsResult.value) {
        nextState.preferences = clonePreferences(prefsResult.value);
      }
    } else if (startPrefsSeq === prefsSaveSeq) {
      errors.push(errorMessage(prefsResult.reason));
    }

    if (reminderResult.status === "fulfilled") {
      if (startReminderSeq === reminderSaveSeq && reminderResult.value) {
        nextState.reminderSettings = cloneReminderSettings(reminderResult.value);
      }
    } else if (startReminderSeq === reminderSaveSeq) {
      errors.push(errorMessage(reminderResult.reason));
    }

    if (errors.length > 0) {
      nextState.error = errors.join("；");
    }

    set(nextState);
  },

  updatePreferences: async (patch) => {
    const prev = clonePreferences(get().preferences);
    const next = clonePreferences({
      ...prev,
      ...patch,
      reminder_snooze_presets: patch.reminder_snooze_presets
        ? [...patch.reminder_snooze_presets]
        : [...prev.reminder_snooze_presets],
    });
    const seq = ++prefsSaveSeq;
    set({ preferences: next, saving: true, error: null });

    try {
      const saved = await api.appPreferencesSave(next);
      if (seq === prefsSaveSeq) {
        set({
          preferences: clonePreferences(saved),
          saving: false,
          error: null,
        });
      }
      return saved;
    } catch (err) {
      const msg = errorMessage(err);
      if (seq === prefsSaveSeq) {
        set({ preferences: prev, saving: false, error: msg });
      }
      throw err;
    }
  },

  resetPreferences: async () => {
    const prev = clonePreferences(get().preferences);
    const seq = ++prefsSaveSeq;
    set({ saving: true, error: null });

    try {
      const saved = await api.appPreferencesReset();
      if (seq === prefsSaveSeq) {
        set({
          preferences: clonePreferences(saved),
          saving: false,
          error: null,
        });
      }
      return saved;
    } catch (err) {
      const msg = errorMessage(err);
      if (seq === prefsSaveSeq) {
        set({ preferences: prev, saving: false, error: msg });
      }
      throw err;
    }
  },

  updateReminderSettings: async (patch) => {
    const prev = cloneReminderSettings(get().reminderSettings);
    const next = cloneReminderSettings({ ...prev, ...patch });
    const seq = ++reminderSaveSeq;
    set({ reminderSettings: next, saving: true, error: null });

    try {
      const saved = await api.deviceReminderSettingsSave(next);
      if (seq === reminderSaveSeq) {
        set({
          reminderSettings: cloneReminderSettings(saved),
          saving: false,
          error: null,
        });
      }
      return saved;
    } catch (err) {
      const msg = errorMessage(err);
      if (seq === reminderSaveSeq) {
        set({ reminderSettings: prev, saving: false, error: msg });
      }
      throw err;
    }
  },

  resetReminderSettings: async () => {
    const prev = cloneReminderSettings(get().reminderSettings);
    const seq = ++reminderSaveSeq;
    set({ saving: true, error: null });

    try {
      const saved = await api.deviceReminderSettingsReset();
      if (seq === reminderSaveSeq) {
        set({
          reminderSettings: cloneReminderSettings(saved),
          saving: false,
          error: null,
        });
      }
      return saved;
    } catch (err) {
      const msg = errorMessage(err);
      if (seq === reminderSaveSeq) {
        set({ reminderSettings: prev, saving: false, error: msg });
      }
      throw err;
    }
  },

  importCustomSound: async (filename, bytesBase64) => {
    const seq = ++reminderSaveSeq;
    set({ saving: true, error: null });

    try {
      const saved = await api.reminderSoundImport(filename, bytesBase64);
      if (seq === reminderSaveSeq) {
        set({
          reminderSettings: cloneReminderSettings(saved),
          saving: false,
          error: null,
        });
      }
      return saved;
    } catch (err) {
      const msg = errorMessage(err);
      if (seq === reminderSaveSeq) {
        set({ saving: false, error: msg });
      }
      throw err;
    }
  },

  clearCustomSound: async () => {
    const seq = ++reminderSaveSeq;
    set({ saving: true, error: null });

    try {
      const saved = await api.reminderSoundClear();
      if (seq === reminderSaveSeq) {
        set({
          reminderSettings: cloneReminderSettings(saved),
          saving: false,
          error: null,
        });
      }
      return saved;
    } catch (err) {
      const msg = errorMessage(err);
      if (seq === reminderSaveSeq) {
        set({ saving: false, error: msg });
      }
      throw err;
    }
  },

  clearError: () => set({ error: null }),
}));
