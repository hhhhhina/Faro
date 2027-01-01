import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type MouseEvent,
} from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  BellRing,
  CalendarSync,
  CheckCircle2,
  Database,
  Download,
  Monitor,
  Moon,
  Palette,
  Play,
  Power,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Sun,
  Timer,
  Trash2,
  Upload,
  Volume2,
  X,
} from "lucide-react";
import {
  api,
  DEFAULT_SETTINGS_CATALOG,
  type AnimationLevel,
  type ColorMode,
  type DeviceReminderSettings,
  type GlassStyle,
  type ReminderSoundPreset,
  type SettingsCatalogEntry,
  type WidgetRuntimeInfo,
} from "../lib/api";
import {
  getHyperOsPermissionStatus,
  isAndroidNative,
  listAndroidWritableCalendars,
  openHyperOsSetting,
  requestAndroidCalendarPermissions,
  rescheduleAndroidAlarms,
  triggerAndroidCalendarSync,
  triggerAndroidTestAlarm,
  type AndroidWritableCalendar,
  type HyperOsPermissionStatus,
  type HyperOsSettingKind,
} from "../lib/androidBridge";
import { useBackHandler } from "../hooks/useBackHandler";
import { playReminderSound, REMINDER_SOUND_LABELS } from "../lib/reminderSounds";
import { useAppStore } from "../stores/appStore";
import { usePreferencesStore } from "../stores/preferencesStore";
import { useThemeStore } from "../stores/themeStore";
import { CatalogSettingsRenderer } from "./CatalogSettingsRenderer";
import { CollapsibleSection } from "./CollapsibleSection";
import { SPRING_LIQUID, SPRING_SNAPPY } from "./MotionPrimitives";
import { SettingsBackupTab } from "./SettingsBackupTab";
import { SettingsSyncTab } from "./SettingsSyncTab";

type SettingsTabId = "appearance" | "reminders" | "data";
type ChannelChoice = "card" | "toast" | "both" | "silent";

const MAX_CUSTOM_SOUND_BYTES = 5 * 1024 * 1024;
const SOUND_PRESET_KEYS = Object.keys(REMINDER_SOUND_LABELS) as ReminderSoundPreset[];

const SETTINGS_TABS: ReadonlyArray<{
  id: SettingsTabId;
  label: string;
  icon: typeof Palette;
}> = [
  { id: "appearance", label: "外观", icon: Palette },
  { id: "reminders", label: "提醒", icon: BellRing },
  { id: "data", label: "数据与同步", icon: Database },
];

const ACCENT_SWATCHES = [
  "#3b82f6",
  "#6366f1",
  "#0ea5e9",
  "#10b981",
  "#d97706",
  "#ec4899",
];

const COLOR_MODES: ReadonlyArray<{
  value: ColorMode;
  label: string;
  icon: typeof Sun;
}> = [
  { value: "system", label: "跟随系统", icon: Monitor },
  { value: "light", label: "浅色", icon: Sun },
  { value: "dark", label: "深色", icon: Moon },
];

const GLASS_STYLE_OPTIONS: ReadonlyArray<{ value: GlassStyle; label: string }> = [
  { value: "liquid", label: "液态玻璃" },
  { value: "frosted", label: "柔和毛玻璃" },
];

const ANIMATION_LEVEL_OPTIONS: ReadonlyArray<{
  value: AnimationLevel;
  label: string;
}> = [
  { value: "smooth", label: "丝滑流畅" },
  { value: "vivid", label: "炫酷景深" },
  { value: "minimal", label: "极简轻动效" },
];

const ANDROID_ALARM_RELOAD_KEYS = new Set([
  "policy",
  "sound_preset",
  "strong_sound_preset",
  "sound_volume",
  "custom_sound_file",
  "custom_sound_name",
  "android_local_alarm_enabled",
]);

const ANDROID_CALENDAR_SYNC_KEYS = new Set([
  "android_calendar_sync_enabled",
  "android_calendar_id",
  "android_calendar_reminder_minutes",
  "android_calendar_sync_all_day",
  "android_calendar_sync_horizon_days",
]);

const CHANNEL_CHOICES: ReadonlyArray<{ value: ChannelChoice; label: string }> = [
  { value: "card", label: "右下角卡片" },
  { value: "toast", label: "系统通知" },
  { value: "both", label: "两者" },
  { value: "silent", label: "静音" },
];

function deriveChannelChoice(
  settings: DeviceReminderSettings,
  androidMode: boolean,
): ChannelChoice {
  if (settings.policy === "silent") return "silent";
  if (androidMode) {
    const local = settings.android_local_alarm_enabled;
    const cal = settings.android_calendar_sync_enabled;
    if (local && cal) return "both";
    if (cal) return "toast";
    return "card";
  }
  const popup = settings.windows_popup_enabled;
  const toast = settings.windows_system_toast_enabled;
  if (popup && toast) return "both";
  if (toast) return "toast";
  return "card";
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const chunk = bytes.subarray(i, i + chunkSize);
    binary += String.fromCharCode(...chunk);
  }
  return btoa(binary);
}

function readFileAsBase64(file: File): Promise<string> {
  if (typeof file.arrayBuffer === "function") {
    return file.arrayBuffer().then((buf) => bytesToBase64(new Uint8Array(buf)));
  }
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (reader.result instanceof ArrayBuffer) {
        resolve(bytesToBase64(new Uint8Array(reader.result)));
      } else {
        reject(new Error("无法读取音频文件"));
      }
    };
    reader.onerror = () => reject(reader.error ?? new Error("读取音频文件失败"));
    reader.readAsArrayBuffer(file);
  });
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export interface SettingsAppearanceModalProps {
  open?: boolean;
  onClose?: () => void;
  onAskAiSetting?: (group: string) => void;
}

export function SettingsAppearanceModal({
  open: controlledOpen,
  onClose,
  onAskAiSetting,
}: SettingsAppearanceModalProps = {}) {
  const androidMode = isAndroidNative();
  const storeOpen = useAppStore((s) => s.settingsDrawerOpen);
  const setSettingsDrawerOpen = useAppStore((s) => s.setSettingsDrawerOpen);

  const theme = useThemeStore((s) => s.theme);
  const themeError = useThemeStore((s) => s.error);
  const clearThemeError = useThemeStore((s) => s.clearError);
  const updateTheme = useThemeStore((s) => s.updateTheme);
  const flushPendingSaves = useThemeStore((s) => s.flushPendingSaves);
  const exportThemeJson = useThemeStore((s) => s.exportThemeJson);
  const importThemeJson = useThemeStore((s) => s.importThemeJson);
  const localAppearance = useThemeStore((s) => s.localAppearance);
  const updateLocalAppearance = useThemeStore((s) => s.updateLocalAppearance);

  const preferences = usePreferencesStore((s) => s.preferences);
  const reminderSettings = usePreferencesStore((s) => s.reminderSettings);
  const prefsError = usePreferencesStore((s) => s.error);
  const clearPrefsError = usePreferencesStore((s) => s.clearError);
  const updatePreferences = usePreferencesStore((s) => s.updatePreferences);
  const resetPreferences = usePreferencesStore((s) => s.resetPreferences);
  const updateReminderSettings = usePreferencesStore((s) => s.updateReminderSettings);
  const resetReminderSettings = usePreferencesStore((s) => s.resetReminderSettings);
  const importCustomSound = usePreferencesStore((s) => s.importCustomSound);
  const clearCustomSound = usePreferencesStore((s) => s.clearCustomSound);

  const isOpen = controlledOpen ?? storeOpen;

  const [activeTab, setActiveTab] = useState<SettingsTabId>("appearance");
  const [catalog, setCatalog] = useState<SettingsCatalogEntry[]>(DEFAULT_SETTINGS_CATALOG);
  const [autostartEnabled, setAutostartEnabled] = useState(false);
  const [capsuleInfo, setCapsuleInfo] = useState<WidgetRuntimeInfo | null>(null);
  const [permStatus, setPermStatus] = useState<HyperOsPermissionStatus | null>(null);
  const [calendars, setCalendars] = useState<AndroidWritableCalendar[]>([]);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [jsonText, setJsonText] = useState("");
  const [jsonError, setJsonError] = useState<string | null>(null);

  const soundFileInputRef = useRef<HTMLInputElement | null>(null);
  const previewStopRef = useRef<(() => void) | null>(null);

  const handleClose = useCallback(() => {
    previewStopRef.current?.();
    previewStopRef.current = null;
    void flushPendingSaves();
    if (onClose) {
      onClose();
    } else {
      setSettingsDrawerOpen(false);
    }
  }, [flushPendingSaves, onClose, setSettingsDrawerOpen]);

  useBackHandler(isOpen, handleClose, "settings-modal");

  useEffect(() => {
    return () => {
      previewStopRef.current?.();
      previewStopRef.current = null;
      void useThemeStore.getState().flushPendingSaves();
    };
  }, []);

  useEffect(() => {
    if (!isOpen) return;
    let cancelled = false;
    void usePreferencesStore.getState().loadAll().catch(() => {});

    if (typeof api.settingsCatalogGet === "function") {
      void Promise.resolve(api.settingsCatalogGet())
        .then((items) => {
          if (!cancelled && Array.isArray(items) && items.length > 0) {
            setCatalog(items);
          }
        })
        .catch(() => {});
    }

    if (androidMode) {
      setPermStatus(getHyperOsPermissionStatus());
      setCalendars(listAndroidWritableCalendars());
    } else {
      if (typeof api.autostartGet === "function") {
        void Promise.resolve(api.autostartGet())
          .then((val) => {
            if (!cancelled) setAutostartEnabled(Boolean(val));
          })
          .catch(() => {});
      }
      if (typeof api.widgetListState === "function") {
        void Promise.resolve(api.widgetListState())
          .then((items) => {
            if (!cancelled && Array.isArray(items)) {
              setCapsuleInfo(items.find((w) => w.kind === "capsule") ?? null);
            }
          })
          .catch(() => {});
      }
    }

    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        handleClose();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => {
      cancelled = true;
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [isOpen, androidMode, handleClose]);

  const advancedAppearanceEntries = useMemo(
    () => catalog.filter((e) => e.group === "appearance" && e.level !== "common"),
    [catalog],
  );
  const advancedReminderEntries = useMemo(
    () =>
      catalog.filter(
        (e) =>
          e.group === "reminders" &&
          e.level !== "common" &&
          e.key !== "custom_sound_file" &&
          e.key !== "custom_sound_name",
      ),
    [catalog],
  );

  const channelChoice = deriveChannelChoice(reminderSettings, androidMode);
  const hasMissingAndroidPermissions = Boolean(
    androidMode &&
      (!permStatus ||
        !permStatus.exactAlarmGranted ||
        !permStatus.notificationsGranted ||
        !permStatus.fullScreenIntentGranted ||
        !permStatus.batteryOptimizationIgnored ||
        !permStatus.calendarGranted),
  );

  const handleAfterReminderCatalogSave = useCallback(
    (key: string, value: unknown) => {
      if (!androidMode) return;
      if (ANDROID_ALARM_RELOAD_KEYS.has(key)) {
        rescheduleAndroidAlarms();
      }
      if (key === "android_calendar_sync_enabled") {
        if (value === true) {
          const latestPerm = getHyperOsPermissionStatus();
          setPermStatus(latestPerm);
          if (latestPerm?.calendarGranted) {
            setCalendars(listAndroidWritableCalendars());
            triggerAndroidCalendarSync();
          } else {
            requestAndroidCalendarPermissions();
            setStatusMessage("已开启系统日历同步；请在系统弹窗中授予日历权限后再同步");
          }
        } else {
          triggerAndroidCalendarSync();
        }
        return;
      }
      if (ANDROID_CALENDAR_SYNC_KEYS.has(key)) {
        const latest = usePreferencesStore.getState().reminderSettings;
        const latestPerm = getHyperOsPermissionStatus();
        setPermStatus(latestPerm);
        if (latest.android_calendar_sync_enabled && latestPerm?.calendarGranted) {
          triggerAndroidCalendarSync();
        }
      }
    },
    [androidMode],
  );

  function handleColorModeSelect(nextMode: ColorMode, event: MouseEvent<HTMLButtonElement>) {
    const apply = () => {
      void updateTheme({ color_mode: nextMode }).catch(() => {});
    };
    const doc = document as Document & {
      startViewTransition?: (cb: () => void) => { ready: Promise<void> };
    };
    if (
      typeof window !== "undefined" &&
      typeof doc.startViewTransition === "function" &&
      !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches
    ) {
      const rect = event.currentTarget.getBoundingClientRect();
      const cx = rect.left + rect.width / 2;
      const cy = rect.top + rect.height / 2;
      const endRadius = Math.hypot(
        Math.max(cx, window.innerWidth - cx),
        Math.max(cy, window.innerHeight - cy),
      );
      try {
        const vt = doc.startViewTransition(apply);
        void vt.ready.then(() => {
          document.documentElement.animate(
            {
              clipPath: [
                `circle(0px at ${cx}px ${cy}px)`,
                `circle(${endRadius}px at ${cx}px ${cy}px)`,
              ],
            },
            {
              duration: 440,
              easing: "cubic-bezier(0.22, 1, 0.36, 1)",
              pseudoElement: "::view-transition-new(root)",
            },
          );
        });
        return;
      } catch {
        // Fallback cleanly when View Transition is unavailable.
      }
    }
    apply();
  }

  async function handleSelectChannel(choice: ChannelChoice) {
    setActionError(null);
    setStatusMessage(null);
    const patch: Partial<DeviceReminderSettings> = androidMode
      ? choice === "silent"
        ? { policy: "silent" }
        : choice === "card"
          ? {
              policy: "all",
              android_local_alarm_enabled: true,
              android_calendar_sync_enabled: false,
            }
          : choice === "toast"
            ? {
                policy: "all",
                android_local_alarm_enabled: false,
                android_calendar_sync_enabled: true,
              }
            : {
                policy: "all",
                android_local_alarm_enabled: true,
                android_calendar_sync_enabled: true,
              }
      : choice === "silent"
        ? { policy: "silent" }
        : choice === "card"
          ? {
              policy: "all",
              windows_popup_enabled: true,
              windows_system_toast_enabled: false,
            }
          : choice === "toast"
            ? {
                policy: "all",
                windows_popup_enabled: false,
                windows_system_toast_enabled: true,
              }
            : {
                policy: "all",
                windows_popup_enabled: true,
                windows_system_toast_enabled: true,
              };

    try {
      await updateReminderSettings(patch);
      if (androidMode) {
        rescheduleAndroidAlarms();
        if (choice === "toast" || choice === "both") {
          const latestPerm = getHyperOsPermissionStatus();
          setPermStatus(latestPerm);
          if (latestPerm?.calendarGranted) {
            triggerAndroidCalendarSync();
          } else {
            requestAndroidCalendarPermissions();
          }
        }
      }
    } catch (err) {
      setActionError(errorMessage(err));
    }
  }

  async function handlePreviewSound() {
    setActionError(null);
    previewStopRef.current?.();
    previewStopRef.current = null;
    try {
      let customDataUrl: string | null = null;
      if (
        reminderSettings.sound_preset === "custom" &&
        typeof api.reminderSoundReadDataUrl === "function"
      ) {
        customDataUrl = await api.reminderSoundReadDataUrl();
      }
      previewStopRef.current = playReminderSound(
        reminderSettings.sound_preset,
        reminderSettings.sound_volume,
        customDataUrl,
      );
    } catch (err) {
      setActionError(errorMessage(err));
    }
  }

  async function handleCustomSoundPick(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setActionError(null);
    setStatusMessage(null);
    if (file.size > MAX_CUSTOM_SOUND_BYTES) {
      setActionError("音频文件大小不能超过 5 MB，请压缩或裁剪后重试");
      return;
    }
    setBusyKey("sound-import");
    try {
      const base64 = await readFileAsBase64(file);
      await importCustomSound(file.name, base64);
      setStatusMessage(`已导入本地音频：${file.name}`);
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleClearCustomSound() {
    setBusyKey("sound-clear");
    setActionError(null);
    try {
      await clearCustomSound();
      setStatusMessage("已清除自定义本地音频");
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleToggleAutostart() {
    setBusyKey("autostart");
    setActionError(null);
    try {
      const saved = await api.autostartSet(!autostartEnabled);
      setAutostartEnabled(Boolean(saved));
      setStatusMessage(saved ? "已开启开机静默自启" : "已关闭开机静默自启");
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleToggleCapsule() {
    setBusyKey("capsule");
    setActionError(null);
    try {
      const nextOpen = !(capsuleInfo?.open ?? false);
      const updated = await api.widgetToggle("capsule", nextOpen);
      setCapsuleInfo(updated);
      setStatusMessage(`番茄悬浮胶囊已${updated.open ? "开启" : "关闭"}`);
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleTestReminder() {
    setBusyKey("test-reminder");
    setActionError(null);
    setStatusMessage(null);
    try {
      if (reminderSettings.policy === "silent") {
        setStatusMessage("当前为静音模式，已跳过测试提醒");
        return;
      }
      if (androidMode) {
        const ok = triggerAndroidTestAlarm("soft");
        if (!ok) {
          setActionError("未能拉起原生提醒界面，请检查通知权限");
          return;
        }
      } else {
        await api.reminderTest("soft");
      }
      setStatusMessage("已发送测试提醒");
    } catch (err) {
      setActionError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  function handleOpenHyperOs(kind: HyperOsSettingKind, label: string) {
    setActionError(null);
    const ok = openHyperOsSetting(kind);
    if (!ok) {
      setActionError(`未能打开「${label}」系统页面`);
    } else {
      setStatusMessage(`已尝试跳转「${label}」`);
    }
  }

  async function handleExportThemeJson() {
    setJsonError(null);
    setStatusMessage(null);
    try {
      const raw = await exportThemeJson();
      setJsonText(raw);
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(raw).catch(() => {});
      }
      setStatusMessage("已导出 theme.json");
    } catch (err) {
      setJsonError(errorMessage(err));
    }
  }

  function handleDownloadThemeJson() {
    if (!jsonText.trim()) return;
    const blob = new Blob([jsonText], { type: "application/json;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "theme.json";
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function handleImportThemeJson() {
    setJsonError(null);
    setStatusMessage(null);
    if (!jsonText.trim()) {
      setJsonError("请先粘贴或选择有效的 theme.json 内容");
      return;
    }
    try {
      await importThemeJson(jsonText);
      setStatusMessage("已导入并应用 theme.json");
    } catch (err) {
      setJsonError(errorMessage(err));
    }
  }

  function handleThemeFilePick(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string") {
        setJsonText(reader.result);
        setJsonError(null);
      }
    };
    reader.readAsText(file, "utf-8");
  }

  return (
    <AnimatePresence>
      {isOpen && (
        <motion.div
          key="settings-modal-backdrop"
          data-testid="settings-appearance-modal"
          role="dialog"
          aria-modal="true"
          aria-label="设置中心"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/30 p-3 backdrop-blur-[3px] sm:p-5"
          onClick={(e) => {
            if (e.target === e.currentTarget) handleClose();
          }}
        >
          <motion.div
            key="settings-modal-panel"
            initial={{ opacity: 0, scale: 0.94, y: 12 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{
              opacity: 0,
              scale: 0.96,
              y: 8,
              transition: { duration: 0.14, ease: [0.22, 1, 0.36, 1] },
            }}
            transition={SPRING_LIQUID}
            className="glass-drawer flex h-[min(640px,90vh)] w-[min(820px,96vw)] flex-col overflow-hidden sm:flex-row"
            style={{
              borderRadius: "var(--radius-card)",
              border: "1px solid var(--glass-border-rim)",
            }}
          >
            {/* Left rail: strictly 3 pages */}
            <aside
              className="flex shrink-0 flex-col sm:w-[164px]"
              style={{
                borderBottom: "1px solid var(--border-subtle)",
                backgroundColor: "var(--bg-glass)",
              }}
            >
              <div
                className="flex flex-col gap-3 p-3.5 sm:h-full sm:border-r sm:border-b-0 sm:p-4"
                style={{ borderColor: "var(--border-subtle)" }}
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span
                      className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
                      style={{
                        backgroundColor: "var(--accent-soft)",
                        color: "var(--accent)",
                      }}
                    >
                      <SlidersHorizontal size={14} />
                    </span>
                    <h2
                      className="truncate text-[14px] font-semibold leading-tight"
                      style={{ color: "var(--text-primary)" }}
                    >
                      设置
                    </h2>
                  </div>
                  <button
                    type="button"
                    aria-label="关闭设置"
                    onClick={handleClose}
                    className="faro-transition cloudy-press-icon flex h-7 w-7 shrink-0 items-center justify-center rounded-lg hover:bg-black/5 sm:hidden dark:hover:bg-white/10"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    <X size={15} />
                  </button>
                </div>

                <div
                  role="tablist"
                  aria-label="设置分类"
                  className="flex gap-1 sm:flex-col sm:gap-1.5"
                >
                  {SETTINGS_TABS.map((tab) => {
                    const Icon = tab.icon;
                    const active = activeTab === tab.id;
                    return (
                      <button
                        key={tab.id}
                        type="button"
                        role="tab"
                        aria-selected={active}
                        onClick={() => setActiveTab(tab.id)}
                        className="faro-transition cloudy-press relative z-0 flex h-[36px] flex-1 items-center justify-center gap-2 rounded-xl px-2.5 text-left text-[12px] font-semibold sm:flex-none sm:justify-start sm:px-3"
                        style={{
                          color: active ? "var(--accent)" : "var(--text-primary)",
                        }}
                      >
                        {active && (
                          <motion.span
                            layoutId="settings-tab-pill"
                            transition={SPRING_SNAPPY}
                            aria-hidden="true"
                            className="liquid-lens-pill pointer-events-none absolute inset-0 -z-10 rounded-xl"
                          />
                        )}
                        <Icon size={14} className="shrink-0" />
                        <span className="truncate">{tab.label}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            </aside>

            {/* Right content pane */}
            <div className="flex min-h-0 min-w-0 flex-1 flex-col">
              <header
                className="hidden h-[50px] shrink-0 items-center justify-between px-5 sm:flex"
                style={{ borderBottom: "1px solid var(--border-subtle)" }}
              >
                <h3
                  className="text-[14px] font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  {SETTINGS_TABS.find((t) => t.id === activeTab)?.label}
                </h3>
                <button
                  type="button"
                  aria-label="关闭外观设置"
                  onClick={handleClose}
                  className="faro-transition cloudy-press-icon flex h-8 w-8 items-center justify-center rounded-full hover:bg-black/5 dark:hover:bg-white/10"
                  style={{ color: "var(--text-secondary)" }}
                >
                  <X size={16} />
                </button>
              </header>

              <div className="custom-scrollbar flex-1 overflow-y-auto px-4 py-4 sm:px-5">
                <motion.div
                  key={activeTab}
                  initial={{ opacity: 0, y: 5 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
                  className="space-y-4"
                >
                  {(themeError || prefsError || actionError) && (
                    <div
                      role="alert"
                      data-testid="settings-error-banner"
                      className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-[12px]"
                      style={{
                        borderColor: "rgba(239, 68, 68, 0.35)",
                        backgroundColor: "rgba(239, 68, 68, 0.12)",
                        color: "#ef4444",
                      }}
                    >
                      <span>{themeError || prefsError || actionError}</span>
                      <button
                        type="button"
                        aria-label="关闭错误提示"
                        onClick={() => {
                          clearThemeError();
                          clearPrefsError();
                          setActionError(null);
                        }}
                        className="rounded p-0.5 hover:bg-black/10"
                      >
                        <X size={13} />
                      </button>
                    </div>
                  )}

                  {statusMessage && (
                    <div
                      className="flex items-center justify-between gap-2 rounded-xl px-3 py-2 text-[12px]"
                      style={{
                        backgroundColor: "var(--accent-soft)",
                        color: "var(--accent)",
                      }}
                    >
                      <span className="inline-flex items-center gap-1.5">
                        <CheckCircle2 size={13} />
                        {statusMessage}
                      </span>
                      <button
                        type="button"
                        aria-label="关闭状态提示"
                        onClick={() => setStatusMessage(null)}
                        className="rounded p-0.5 hover:bg-black/5"
                      >
                        <X size={13} />
                      </button>
                    </div>
                  )}

                  {/* Page 1: 外观 (4 Common controls + collapsed Advanced from catalog) */}
                  {activeTab === "appearance" && (
                    <>
                      <section
                        data-testid="settings-appearance-common"
                        className="glass-surface space-y-4 rounded-2xl p-4"
                      >
                        {/* Common 1: Color mode */}
                        <div data-testid="settings-common-control" className="space-y-1.5">
                          <span
                            className="block text-[12px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            明暗模式
                          </span>
                          <div
                            className="flex h-[36px] gap-1 rounded-full p-1"
                            style={{
                              backgroundColor: "var(--bg-hover)",
                              border: "1px solid var(--border-subtle)",
                            }}
                          >
                            {COLOR_MODES.map((m) => {
                              const Icon = m.icon;
                              const active = theme.color_mode === m.value;
                              return (
                                <button
                                  key={m.value}
                                  type="button"
                                  aria-pressed={active}
                                  onClick={(e) => handleColorModeSelect(m.value, e)}
                                  className="faro-transition cloudy-press relative z-0 flex flex-1 items-center justify-center gap-1 rounded-full text-[12px] font-medium"
                                  style={{
                                    color: active ? "var(--accent)" : "var(--text-secondary)",
                                  }}
                                >
                                  {active && (
                                    <motion.span
                                      layoutId="appearance-color-mode-lens"
                                      transition={SPRING_LIQUID}
                                      aria-hidden="true"
                                      className="liquid-lens-pill pointer-events-none absolute inset-0 -z-10 rounded-full"
                                    />
                                  )}
                                  <Icon size={12} />
                                  {m.label}
                                </button>
                              );
                            })}
                          </div>
                        </div>

                        {/* Common 2: Accent color */}
                        <div data-testid="settings-common-control" className="space-y-1.5">
                          <span
                            className="block text-[12px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            强调色
                          </span>
                          <div className="flex h-[34px] items-center gap-2.5">
                            {ACCENT_SWATCHES.map((swatch) => {
                              const active =
                                theme.accent_color.toLowerCase() === swatch.toLowerCase();
                              return (
                                <button
                                  key={swatch}
                                  type="button"
                                  aria-label={`强调色 ${swatch}`}
                                  onClick={() =>
                                    void updateTheme({ accent_color: swatch }).catch(() => {})
                                  }
                                  className="cloudy-press-icon h-6 w-6 rounded-full transition-transform"
                                  style={{
                                    backgroundColor: swatch,
                                    outline: active
                                      ? "2px solid var(--text-primary)"
                                      : "none",
                                    outlineOffset: "2px",
                                  }}
                                />
                              );
                            })}
                            <input
                              type="color"
                              aria-label="自定义强调色"
                              value={theme.accent_color}
                              onChange={(e) =>
                                void updateTheme({ accent_color: e.target.value }).catch(
                                  () => {},
                                )
                              }
                              className="h-7 w-7 cursor-pointer rounded border-0 bg-transparent p-0"
                            />
                          </div>
                        </div>

                        {/* Common 3: Glass style */}
                        <div data-testid="settings-common-control" className="space-y-1.5">
                          <span
                            className="block text-[12px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            玻璃质感
                          </span>
                          <div
                            className="flex h-[36px] max-w-[300px] gap-1 rounded-full p-1"
                            style={{
                              backgroundColor: "var(--bg-hover)",
                              border: "1px solid var(--border-subtle)",
                            }}
                          >
                            {GLASS_STYLE_OPTIONS.map((opt) => {
                              const active = (theme.glass_style ?? "liquid") === opt.value;
                              return (
                                <button
                                  key={opt.value}
                                  type="button"
                                  aria-pressed={active}
                                  onClick={() =>
                                    void updateTheme({ glass_style: opt.value }).catch(
                                      () => {},
                                    )
                                  }
                                  className="faro-transition cloudy-press relative z-0 flex-1 rounded-full text-[12px] font-medium"
                                  style={{
                                    color: active ? "var(--accent)" : "var(--text-secondary)",
                                  }}
                                >
                                  {active && (
                                    <motion.span
                                      layoutId="appearance-glass-style-lens"
                                      transition={SPRING_LIQUID}
                                      aria-hidden="true"
                                      className="liquid-lens-pill pointer-events-none absolute inset-0 -z-10 rounded-full"
                                    />
                                  )}
                                  {opt.label}
                                </button>
                              );
                            })}
                          </div>
                        </div>

                        {/* Common 4: Motion level */}
                        <div data-testid="settings-common-control" className="space-y-1.5">
                          <span
                            className="block text-[12px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            动效强度
                          </span>
                          <div
                            role="radiogroup"
                            aria-label="动效强度"
                            className="grid grid-cols-3 gap-2"
                          >
                            {ANIMATION_LEVEL_OPTIONS.map((opt) => {
                              const active = preferences.animation_level === opt.value;
                              return (
                                <button
                                  key={opt.value}
                                  type="button"
                                  role="radio"
                                  aria-checked={active}
                                  onClick={() =>
                                    void updatePreferences({ animation_level: opt.value }).catch(
                                      () => {},
                                    )
                                  }
                                  className="faro-transition cloudy-press h-[36px] rounded-xl border text-[12px] font-medium"
                                  style={{
                                    borderColor: active
                                      ? "var(--accent)"
                                      : "var(--border-subtle)",
                                    backgroundColor: active
                                      ? "var(--accent-soft)"
                                      : "var(--bg-elevated)",
                                    color: active ? "var(--accent)" : "var(--text-primary)",
                                  }}
                                >
                                  {opt.label}
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      </section>

                      {!androidMode && (
                        <section className="glass-surface rounded-2xl p-4">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div>
                              <p className="text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>侧边栏形态</p>
                            </div>
                            <div className="flex gap-1.5" role="group" aria-label="侧边栏形态">
                              {([{ id: "expanded", label: "展开" }, { id: "collapsed", label: "收缩栏" }, { id: "capsule", label: "悬浮胶囊" }] as const).map((opt) => {
                                const active = (localAppearance?.sidebar_mode ?? "expanded") === opt.id;
                                return (
                                  <button key={opt.id} type="button" aria-pressed={active} onClick={() => void updateLocalAppearance({ sidebar_mode: opt.id }).catch(() => {})} className="faro-transition rounded-lg border px-2.5 py-1 text-[11px] font-medium" style={{ borderColor: active ? "var(--accent)" : "var(--border-subtle)", backgroundColor: active ? "var(--accent-soft)" : "var(--bg-elevated)", color: active ? "var(--accent)" : "var(--text-primary)" }}>{opt.label}</button>
                                );
                              })}
                            </div>
                          </div>
                        </section>
                      )}

                      {/* Default-collapsed generic Advanced appearance section */}
                      <section className="glass-surface rounded-2xl p-4">
                        <CollapsibleSection
                          sectionId="settings-appearance-advanced"
                          title="高级外观设置"
                          bodyClassName="space-y-4 pt-3"
                        >
                          <CatalogSettingsRenderer entries={advancedAppearanceEntries} />
                          {!androidMode && (
                            <div
                              className="flex justify-end border-t pt-3"
                              style={{ borderColor: "var(--border-subtle)" }}
                            >
                              <button
                                type="button"
                                onClick={() => onAskAiSetting?.("appearance")}
                                className="faro-transition inline-flex h-[32px] items-center gap-1.5 rounded-xl px-3 text-[12px] font-medium"
                                style={{
                                  backgroundColor: "var(--accent-soft)",
                                  color: "var(--accent)",
                                }}
                              >
                                <Sparkles size={13} />
                                让 AI 调整外观…
                              </button>
                            </div>
                          )}
                        </CollapsibleSection>
                      </section>
                    </>
                  )}

                  {/* Page 2: 提醒 (<= 5 Common controls + collapsed Advanced from catalog) */}
                  {activeTab === "reminders" && (
                    <>
                      <section
                        data-testid="settings-reminders-common"
                        className="glass-surface space-y-4 rounded-2xl p-4"
                      >
                        {/* Common 1: 4-way channel choice */}
                        <div data-testid="settings-common-control" className="space-y-1.5">
                          <span
                            className="block text-[12px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            提醒方式
                          </span>
                          <div
                            role="radiogroup"
                            aria-label="提醒方式"
                            className="grid grid-cols-2 gap-2 sm:grid-cols-4"
                          >
                            {CHANNEL_CHOICES.map((opt) => {
                              const active = channelChoice === opt.value;
                              return (
                                <button
                                  key={opt.value}
                                  type="button"
                                  role="radio"
                                  aria-checked={active}
                                  onClick={() => void handleSelectChannel(opt.value)}
                                  className="faro-transition cloudy-press h-[36px] rounded-xl border text-[12px] font-medium"
                                  style={{
                                    borderColor: active
                                      ? "var(--accent)"
                                      : "var(--border-subtle)",
                                    backgroundColor: active
                                      ? "var(--accent-soft)"
                                      : "var(--bg-elevated)",
                                    color: active ? "var(--accent)" : "var(--text-primary)",
                                  }}
                                >
                                  {opt.label}
                                </button>
                              );
                            })}
                          </div>
                        </div>

                        {/* Common 2: Compact 1-row sound preset + preview + volume */}
                        <div data-testid="settings-common-control" className="space-y-1.5">
                          <span
                            className="flex items-center gap-1.5 text-[12px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            <Volume2 size={13} style={{ color: "var(--accent)" }} />
                            提示音与音量
                          </span>
                          <div className="flex flex-wrap items-center gap-2">
                            <select
                              aria-label="提醒提示音"
                              value={reminderSettings.sound_preset}
                              onChange={(e) =>
                                void updateReminderSettings({
                                  sound_preset: e.target.value as ReminderSoundPreset,
                                }).catch((err) => setActionError(errorMessage(err)))
                              }
                              className="control-surface h-[34px] min-w-[140px] flex-1 px-2.5 text-[12px]"
                            >
                              {SOUND_PRESET_KEYS.map((key) => (
                                <option key={key} value={key}>
                                  {REMINDER_SOUND_LABELS[key].label}
                                </option>
                              ))}
                            </select>
                            <button
                              type="button"
                              onClick={() => void handlePreviewSound()}
                              className="faro-transition inline-flex h-[34px] shrink-0 items-center gap-1 rounded-lg border px-3 text-[12px] font-medium"
                              style={{
                                borderColor: "var(--border-subtle)",
                                backgroundColor: "var(--bg-elevated)",
                                color: "var(--text-primary)",
                              }}
                            >
                              <Play size={12} />
                              试听
                            </button>
                            <div className="flex w-[130px] shrink-0 items-center gap-2">
                              <input
                                type="range"
                                aria-label="音量滑块"
                                min={0}
                                max={1}
                                step={0.05}
                                value={reminderSettings.sound_volume}
                                onChange={(e) =>
                                  void updateReminderSettings({
                                    sound_volume: Number(e.target.value),
                                  }).catch(() => {})
                                }
                                className="w-full accent-[var(--accent)]"
                              />
                              <span
                                className="w-8 shrink-0 text-right text-[11px] tabular-nums"
                                style={{ color: "var(--text-secondary)" }}
                              >
                                {Math.round(reminderSettings.sound_volume * 100)}%
                              </span>
                            </div>
                          </div>
                        </div>

                        {/* Common 3 & 4: Platform-specific controls */}
                        {androidMode ? (
                          <>
                            <div data-testid="settings-common-control" className="space-y-1.5">
                              <span
                                className="flex items-center gap-1.5 text-[12px] font-semibold"
                                style={{ color: "var(--text-primary)" }}
                              >
                                <CalendarSync size={13} style={{ color: "var(--accent)" }} />
                                目标系统日历
                              </span>
                              <div className="flex items-center gap-2">
                                <select
                                  aria-label="目标系统日历"
                                  value={
                                    reminderSettings.android_calendar_id !== null
                                      ? String(reminderSettings.android_calendar_id)
                                      : ""
                                  }
                                  onChange={(e) => {
                                    const raw = e.target.value;
                                    void updateReminderSettings({
                                      android_calendar_id: raw === "" ? null : Number(raw),
                                    })
                                      .then(() => {
                                        const latestPerm = getHyperOsPermissionStatus();
                                        if (
                                          usePreferencesStore.getState().reminderSettings
                                            .android_calendar_sync_enabled &&
                                          latestPerm?.calendarGranted
                                        ) {
                                          triggerAndroidCalendarSync();
                                        }
                                      })
                                      .catch((err) => setActionError(errorMessage(err)));
                                  }}
                                  className="control-surface h-[34px] min-w-0 flex-1 px-2.5 text-[12px]"
                                >
                                  <option value="">自动选择主日历</option>
                                  {calendars.map((cal) => (
                                    <option key={cal.id} value={String(cal.id)}>
                                      {cal.displayName}
                                      {cal.accountName ? ` (${cal.accountName})` : ""}
                                    </option>
                                  ))}
                                </select>
                                <button
                                  type="button"
                                  onClick={() => {
                                    const ok = triggerAndroidCalendarSync();
                                    setStatusMessage(
                                      ok ? "已触发系统日历立即同步" : "当前环境不支持日历同步",
                                    );
                                  }}
                                  className="faro-transition inline-flex h-[34px] shrink-0 items-center gap-1 rounded-lg border px-2.5 text-[12px] font-medium"
                                  style={{
                                    borderColor: "var(--accent)",
                                    backgroundColor: "var(--accent-soft)",
                                    color: "var(--accent)",
                                  }}
                                >
                                  <RefreshCw size={12} />
                                  立即同步日历
                                </button>
                              </div>
                            </div>

                            <div data-testid="settings-common-control">
                              <CollapsibleSection
                                sectionId="settings-hyperos-permissions"
                                title={
                                  <span className="inline-flex items-center gap-1.5">
                                    <ShieldCheck size={13} style={{ color: "var(--accent)" }} />
                                    澎湃 OS 4 权限状态
                                  </span>
                                }
                                badge={hasMissingAndroidPermissions ? "待开启" : "已就绪"}
                                defaultOpen={hasMissingAndroidPermissions}
                                bodyClassName="space-y-2 pt-2"
                              >
                                <div className="flex flex-wrap gap-1.5">
                                  <button
                                    type="button"
                                    onClick={() => handleOpenHyperOs("autostart", "自启动管理")}
                                    className="rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                                    style={{
                                      borderColor: "var(--border-subtle)",
                                      backgroundColor: "var(--bg-elevated)",
                                      color: "var(--text-primary)",
                                    }}
                                  >
                                    自启动
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => handleOpenHyperOs("popup", "后台弹出界面")}
                                    className="rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                                    style={{
                                      borderColor: "var(--border-subtle)",
                                      backgroundColor: "var(--bg-elevated)",
                                      color: "var(--text-primary)",
                                    }}
                                  >
                                    后台弹出
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() =>
                                      handleOpenHyperOs("exact_alarm", "精确闹钟权限")
                                    }
                                    className="rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                                    style={{
                                      borderColor: "var(--border-subtle)",
                                      backgroundColor: "var(--bg-elevated)",
                                      color: "var(--text-primary)",
                                    }}
                                  >
                                    精确闹钟 {permStatus?.exactAlarmGranted ? "✓" : "!"}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => handleOpenHyperOs("fullscreen", "全屏提醒权限")}
                                    className="rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                                    style={{
                                      borderColor: "var(--border-subtle)",
                                      backgroundColor: "var(--bg-elevated)",
                                      color: "var(--text-primary)",
                                    }}
                                  >
                                    全屏提醒 {permStatus?.fullScreenIntentGranted ? "✓" : "!"}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => handleOpenHyperOs("battery", "省电策略")}
                                    className="rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                                    style={{
                                      borderColor: "var(--border-subtle)",
                                      backgroundColor: "var(--bg-elevated)",
                                      color: "var(--text-primary)",
                                    }}
                                  >
                                    无限制省电{" "}
                                    {permStatus?.batteryOptimizationIgnored ? "✓" : "!"}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => {
                                      requestAndroidCalendarPermissions();
                                      setPermStatus(getHyperOsPermissionStatus());
                                      setCalendars(listAndroidWritableCalendars());
                                    }}
                                    className="rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                                    style={{
                                      borderColor: "var(--border-subtle)",
                                      backgroundColor: "var(--bg-elevated)",
                                      color: "var(--text-primary)",
                                    }}
                                  >
                                    日历权限 {permStatus?.calendarGranted ? "✓" : "!"}
                                  </button>
                                </div>
                              </CollapsibleSection>
                            </div>
                          </>
                        ) : (
                          <>
                            <div
                              data-testid="settings-common-control"
                              className="flex flex-wrap items-center justify-between gap-2"
                            >
                              <button
                                type="button"
                                role="switch"
                                aria-checked={autostartEnabled}
                                aria-label="开机静默自启"
                                disabled={busyKey === "autostart"}
                                onClick={() => void handleToggleAutostart()}
                                className="faro-transition flex h-[36px] flex-1 items-center justify-between gap-2 rounded-xl border px-3 text-[12px] font-medium disabled:opacity-50"
                                style={{
                                  borderColor: autostartEnabled
                                    ? "var(--accent)"
                                    : "var(--border-subtle)",
                                  backgroundColor: autostartEnabled
                                    ? "var(--accent-soft)"
                                    : "var(--bg-elevated)",
                                  color: "var(--text-primary)",
                                }}
                              >
                                <span className="inline-flex items-center gap-1.5">
                                  <Power size={13} style={{ color: "var(--accent)" }} />
                                  开机静默自启
                                </span>
                                <span
                                  className="flex h-[18px] w-[32px] shrink-0 items-center rounded-full p-0.5 transition-colors"
                                  style={{
                                    backgroundColor: autostartEnabled
                                      ? "var(--accent)"
                                      : "var(--border-strong)",
                                  }}
                                >
                                  <span
                                    className="h-[14px] w-[14px] rounded-full bg-white shadow-sm transition-transform"
                                    style={{
                                      transform: autostartEnabled
                                        ? "translateX(14px)"
                                        : "translateX(0)",
                                    }}
                                  />
                                </span>
                              </button>

                              <button
                                type="button"
                                disabled={busyKey === "test-reminder"}
                                onClick={() => void handleTestReminder()}
                                className="faro-transition inline-flex h-[36px] shrink-0 items-center gap-1.5 rounded-xl border px-3.5 text-[12px] font-medium disabled:opacity-50"
                                style={{
                                  borderColor: "var(--accent)",
                                  backgroundColor: "var(--accent-soft)",
                                  color: "var(--accent)",
                                }}
                              >
                                <BellRing size={13} />
                                测试提醒
                              </button>
                            </div>

                            <div data-testid="settings-common-control">
                              <button
                                type="button"
                                role="switch"
                                aria-checked={Boolean(capsuleInfo?.open)}
                                aria-label="番茄悬浮胶囊"
                                disabled={busyKey === "capsule"}
                                onClick={() => void handleToggleCapsule()}
                                className="faro-transition flex h-[36px] w-full items-center justify-between gap-2 rounded-xl border px-3 text-[12px] font-medium disabled:opacity-50"
                                style={{
                                  borderColor: capsuleInfo?.open
                                    ? "var(--accent)"
                                    : "var(--border-subtle)",
                                  backgroundColor: capsuleInfo?.open
                                    ? "var(--accent-soft)"
                                    : "var(--bg-elevated)",
                                  color: "var(--text-primary)",
                                }}
                              >
                                <span className="inline-flex items-center gap-1.5">
                                  <Timer size={13} style={{ color: "var(--accent)" }} />
                                  番茄悬浮胶囊
                                </span>
                                <span
                                  className="flex h-[18px] w-[32px] shrink-0 items-center rounded-full p-0.5 transition-colors"
                                  style={{
                                    backgroundColor: capsuleInfo?.open
                                      ? "var(--accent)"
                                      : "var(--border-strong)",
                                  }}
                                >
                                  <span
                                    className="h-[14px] w-[14px] rounded-full bg-white shadow-sm transition-transform"
                                    style={{
                                      transform: capsuleInfo?.open
                                        ? "translateX(14px)"
                                        : "translateX(0)",
                                    }}
                                  />
                                </span>
                              </button>
                            </div>
                          </>
                        )}
                      </section>

                      {/* Task reward & penalty settings */}
                      <section className="glass-surface rounded-2xl p-4">
                        <div className="flex items-center justify-between gap-3">
                          <div className="min-w-0">
                            <p className="text-[13px] font-semibold" style={{ color: "var(--text-primary)" }}>
                              失败惩罚与拖延减半
                            </p>
                            <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-secondary)" }}>
                              截止后完成奖励减半，标记失败扣一半分数
                            </p>
                          </div>
                          <button
                            type="button"
                            role="switch"
                            aria-checked={preferences.penalty_enabled ?? true}
                            aria-label="失败惩罚与拖延减半"
                            data-testid="toggle-penalty-enabled"
                            onClick={() => {
                              const next = !(preferences.penalty_enabled ?? true);
                              void updatePreferences({ penalty_enabled: next }).catch((err) => {
                                setActionError(err instanceof Error ? err.message : String(err));
                              });
                            }}
                            className="faro-transition relative inline-flex h-6 w-10 shrink-0 items-center rounded-full p-0.5"
                            style={{
                              backgroundColor: (preferences.penalty_enabled ?? true) ? "var(--accent)" : "var(--bg-hover)",
                            }}
                          >
                            <span
                              aria-hidden="true"
                              className="h-5 w-5 rounded-full bg-white shadow-sm transition-transform duration-200"
                              style={{
                                transform: (preferences.penalty_enabled ?? true) ? "translateX(16px)" : "translateX(0)",
                              }}
                            />
                          </button>
                        </div>
                      </section>

                      {/* Default-collapsed generic Advanced reminders section */}
                      <section className="glass-surface rounded-2xl p-4">
                        <CollapsibleSection
                          sectionId="settings-reminders-advanced"
                          title="高级提醒与默认偏好"
                          bodyClassName="space-y-4 pt-3"
                        >
                          <CatalogSettingsRenderer
                            entries={advancedReminderEntries}
                            platform={androidMode ? "android" : "windows"}
                            onAfterReminderSave={handleAfterReminderCatalogSave}
                          />

                          {/* Compact local audio file upload / clear */}
                          <div
                            className="flex flex-wrap items-center justify-between gap-2 border-t pt-3"
                            style={{ borderColor: "var(--border-subtle)" }}
                          >
                            <div className="min-w-0">
                              <p
                                className="text-[12px] font-medium"
                                style={{ color: "var(--text-primary)" }}
                              >
                                自定义提示音文件（≤ 5 MB）
                              </p>
                              <p
                                className="truncate text-[11px]"
                                style={{ color: "var(--text-tertiary)" }}
                              >
                                {reminderSettings.custom_sound_name ??
                                  "未上传自定义音频"}
                              </p>
                            </div>
                            <div className="flex items-center gap-1.5">
                              <input
                                ref={soundFileInputRef}
                                type="file"
                                accept=".mp3,.wav,.ogg,.m4a,.flac,audio/*"
                                onChange={(e) => void handleCustomSoundPick(e)}
                                className="hidden"
                              />
                              <button
                                type="button"
                                disabled={busyKey === "sound-import"}
                                onClick={() => soundFileInputRef.current?.click()}
                                className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium disabled:opacity-50"
                                style={{
                                  borderColor: "var(--border-subtle)",
                                  backgroundColor: "var(--bg-elevated)",
                                  color: "var(--text-primary)",
                                }}
                              >
                                <Upload size={11} />
                                上传音频
                              </button>
                              {reminderSettings.custom_sound_file && (
                                <button
                                  type="button"
                                  disabled={busyKey === "sound-clear"}
                                  onClick={() => void handleClearCustomSound()}
                                  className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg px-2 text-[11px] font-medium text-rose-500 hover:bg-rose-500/10 disabled:opacity-50"
                                >
                                  <Trash2 size={11} />
                                  清除
                                </button>
                              )}
                            </div>
                          </div>

                          <div
                            className="flex flex-wrap items-center justify-between gap-2 border-t pt-3"
                            style={{ borderColor: "var(--border-subtle)" }}
                          >
                            <div className="flex flex-wrap items-center gap-1.5">
                              <button
                                type="button"
                                onClick={() =>
                                  void resetReminderSettings()
                                    .then(() => {
                                      if (androidMode) rescheduleAndroidAlarms();
                                      setStatusMessage("已恢复本机提醒默认设置");
                                    })
                                    .catch((err) => setActionError(errorMessage(err)))
                                }
                                className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                                style={{
                                  borderColor: "var(--border-subtle)",
                                  backgroundColor: "var(--bg-hover)",
                                  color: "var(--text-secondary)",
                                }}
                              >
                                <RotateCcw size={11} />
                                恢复提醒默认
                              </button>
                              <button
                                type="button"
                                onClick={() =>
                                  void resetPreferences()
                                    .then(() => setStatusMessage("已恢复默认偏好"))
                                    .catch((err) => setActionError(errorMessage(err)))
                                }
                                className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                                style={{
                                  borderColor: "var(--border-subtle)",
                                  backgroundColor: "var(--bg-hover)",
                                  color: "var(--text-secondary)",
                                }}
                              >
                                <RotateCcw size={11} />
                                恢复偏好默认
                              </button>
                            </div>

                            {!androidMode && (
                              <button
                                type="button"
                                onClick={() => onAskAiSetting?.("reminders")}
                                className="faro-transition inline-flex h-[32px] items-center gap-1.5 rounded-xl px-3 text-[12px] font-medium"
                                style={{
                                  backgroundColor: "var(--accent-soft)",
                                  color: "var(--accent)",
                                }}
                              >
                                <Sparkles size={13} />
                                让 AI 调整提醒…
                              </button>
                            )}
                          </div>
                        </CollapsibleSection>
                      </section>
                    </>
                  )}

                  {/* Page 3: 数据与同步 */}
                  {activeTab === "data" && (
                    <div className="space-y-4">
                      <section
                        data-testid="settings-data-sync-section"
                        className="glass-surface space-y-3 rounded-2xl p-4"
                      >
                        <div
                          className="flex items-center justify-between gap-2 pb-2"
                          style={{ borderBottom: "1px solid var(--border-subtle)" }}
                        >
                          <h4
                            className="text-[13px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            多端双向加密同步
                          </h4>
                          <span
                            className="text-[11px]"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            局域网直连 · WebDAV 兜底
                          </span>
                        </div>
                        <SettingsSyncTab />
                      </section>

                      <section
                        data-testid="settings-data-backup-section"
                        className="glass-surface space-y-3 rounded-2xl p-4"
                      >
                        <div
                          className="flex items-center justify-between gap-2 pb-2"
                          style={{ borderBottom: "1px solid var(--border-subtle)" }}
                        >
                          <h4
                            className="text-[13px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            数据导入与全量备份
                          </h4>
                          <span
                            className="text-[11px]"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            滴答 CSV · ICS 日历 · JSON 快照
                          </span>
                        </div>
                        <SettingsBackupTab />
                      </section>

                      <section
                        data-testid="settings-theme-json-section"
                        className="glass-surface rounded-2xl p-4"
                      >
                        <CollapsibleSection
                          sectionId="settings-theme-json"
                          title="theme.json 主题配置导入 / 导出"
                          bodyClassName="space-y-2.5 pt-3"
                        >
                          <div className="flex flex-wrap items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => void handleExportThemeJson()}
                              className="faro-transition cloudy-press inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[12px] font-medium"
                              style={{
                                borderColor: "var(--border-subtle)",
                                backgroundColor: "var(--bg-elevated)",
                                color: "var(--text-primary)",
                              }}
                            >
                              <Download size={12} />
                              导出 theme.json
                            </button>
                            <button
                              type="button"
                              onClick={() => void handleImportThemeJson()}
                              className="faro-transition cloudy-press inline-flex h-[30px] items-center gap-1 rounded-lg px-2.5 text-[12px] font-medium text-white"
                              style={{ backgroundColor: "var(--accent)" }}
                            >
                              <Upload size={12} />
                              导入 theme.json
                            </button>
                            {jsonText.trim() && (
                              <button
                                type="button"
                                onClick={handleDownloadThemeJson}
                                className="faro-transition inline-flex h-[30px] items-center rounded-lg border px-2.5 text-[12px] font-medium"
                                style={{
                                  borderColor: "var(--border-subtle)",
                                  backgroundColor: "var(--bg-hover)",
                                  color: "var(--text-secondary)",
                                }}
                              >
                                下载文件
                              </button>
                            )}
                            <label
                              className="faro-transition inline-flex h-[30px] cursor-pointer items-center rounded-lg border px-2.5 text-[12px] font-medium"
                              style={{
                                borderColor: "var(--border-subtle)",
                                backgroundColor: "var(--bg-hover)",
                                color: "var(--text-secondary)",
                              }}
                            >
                              选择文件
                              <input
                                type="file"
                                accept=".json,application/json"
                                onChange={handleThemeFilePick}
                                className="hidden"
                              />
                            </label>
                          </div>

                          {jsonError && (
                            <div
                              role="alert"
                              className="rounded-xl bg-rose-500/10 px-3 py-1.5 text-[12px] text-rose-500"
                            >
                              {jsonError}
                            </div>
                          )}

                          <textarea
                            aria-label="theme.json 内容"
                            value={jsonText}
                            onChange={(e) => {
                              setJsonText(e.target.value);
                              if (jsonError) setJsonError(null);
                            }}
                            rows={4}
                            placeholder='点击「导出 theme.json」生成可迁移的主题配置，或粘贴 JSON 后点击「导入 theme.json」...'
                            className="control-surface w-full resize-y px-3 py-2 font-mono text-[12px]"
                          />
                        </CollapsibleSection>
                      </section>
                    </div>
                  )}
                </motion.div>
              </div>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
