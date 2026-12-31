import { useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import {
  BellRing,
  CalendarSync,
  CheckCircle2,
  Lock,
  MessageSquareText,
  Music2,
  Play,
  Power,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Sliders,
  Sparkles,
  Timer,
  Trash2,
  Unlock,
  Upload,
  Volume2,
  X,
} from "lucide-react";
import {
  api,
  type DeviceReminderPolicy,
  type Priority,
  type ReminderMode,
  type ReminderSoundPreset,
  type ResistanceLevel,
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
import { playReminderSound, REMINDER_SOUND_LABELS } from "../lib/reminderSounds";
import { usePreferencesStore } from "../stores/preferencesStore";

interface WidgetMeta {
  kind: "capsule";
  label: string;
  description: string;
  icon: typeof Timer;
}

const MAX_CUSTOM_SOUND_BYTES = 5 * 1024 * 1024;
const SOUND_PRESET_KEYS = Object.keys(REMINDER_SOUND_LABELS) as ReminderSoundPreset[];
const TEMPLATE_VARIABLES = [
  "{{任务名}}",
  "{{时间}}",
  "{{日期}}",
  "{{清单}}",
  "{{优先级}}",
  "{{抗拒度}}",
  "{{第0步}}",
  "{{自定义语}}",
] as const;

const SAMPLE_PREVIEW_VARS: Record<string, string> = {
  任务名: "提交季度总结",
  时间: "14:30",
  日期: "今天",
  清单: "工作",
  优先级: "高",
  抗拒度: "L2",
  第0步: "先打开模板填写目录",
  自定义语: "先写完结论再润色",
};

const AUTO_CLOSE_OPTIONS = [
  { value: "", label: "不自动关闭" },
  { value: "10", label: "10 秒" },
  { value: "15", label: "15 秒" },
  { value: "30", label: "30 秒" },
  { value: "60", label: "60 秒" },
] as const;

const CALENDAR_REMINDER_MINUTES = [0, 5, 10, 15, 30, 60] as const;
const CALENDAR_HORIZON_DAYS = [7, 14, 30, 60, 90] as const;

const WIDGET_ITEMS: WidgetMeta[] = [
  {
    kind: "capsule",
    label: "番茄悬浮胶囊",
    description: "跨窗口常驻显示当前专注计时与状态",
    icon: Timer,
  },
];

const POLICY_OPTIONS: Array<{
  value: DeviceReminderPolicy;
  label: string;
  description: string;
}> = [
  {
    value: "all",
    label: "全部提醒",
    description: "轻提醒弹窗与强提醒/升级闹钟均正常生效",
  },
  {
    value: "soft_only",
    label: "仅轻提醒",
    description: "将强提醒自动降级为单次轻提醒，不循环响铃",
  },
  {
    value: "silent",
    label: "仅同步不响铃",
    description: "本机仅同步数据，不弹窗、不发通知、不响铃",
  },
];

function createDefaultWidgetState(kind: WidgetMeta["kind"]): WidgetRuntimeInfo {
  return {
    kind,
    label: `widget-${kind}`,
    title: kind,
    open: false,
    locked: false,
    opacity: 0.92,
    blur_px: 18,
    x: null,
    y: null,
    width: 260,
    height: 64,
  };
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function cleanupRenderedLine(raw: string): string {
  return raw
    .split("·")
    .map((seg) => seg.trim().replace(/\s+/g, " "))
    .filter(Boolean)
    .join(" · ");
}

function substituteTemplate(template: string, vars: Record<string, string>): string {
  return template.replace(/\{\{\s*([^}]+?)\s*\}\}/g, (_match, key: string) => vars[key] ?? "");
}

function renderReminderTemplatePreview(
  titleTemplate: string,
  bodyTemplate: string,
): { title: string; body: string } {
  let title = cleanupRenderedLine(substituteTemplate(titleTemplate, SAMPLE_PREVIEW_VARS));
  if (!title) {
    title = `Faro 提醒 · ${SAMPLE_PREVIEW_VARS.任务名}`;
  }
  const hasCustomVar = /\{\{\s*自定义语\s*\}\}/.test(bodyTemplate);
  let body = hasCustomVar
    ? cleanupRenderedLine(substituteTemplate(bodyTemplate, SAMPLE_PREVIEW_VARS))
    : SAMPLE_PREVIEW_VARS.自定义语;
  if (!body) {
    body = `${SAMPLE_PREVIEW_VARS.时间} · ${SAMPLE_PREVIEW_VARS.第0步}`;
  }
  return { title, body };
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

function parseSnoozePresets(raw: string): { values: number[] | null; error: string | null } {
  const parts = raw
    .split(/[,，\s]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  if (parts.length < 1 || parts.length > 6) {
    return { values: null, error: "请输入 1–6 个 1–1440 之间的整数，用逗号分隔" };
  }
  const nums: number[] = [];
  const seen = new Set<number>();
  for (const part of parts) {
    if (!/^\d+$/.test(part)) {
      return { values: null, error: "请输入 1–6 个 1–1440 之间的整数，用逗号分隔" };
    }
    const n = Number(part);
    if (!Number.isInteger(n) || n < 1 || n > 1440) {
      return { values: null, error: "请输入 1–6 个 1–1440 之间的整数，用逗号分隔" };
    }
    if (seen.has(n)) {
      return { values: null, error: "稍后提醒分钟数不能重复" };
    }
    seen.add(n);
    nums.push(n);
  }
  return { values: nums, error: null };
}

function SwitchRow({
  label,
  description,
  checked,
  disabled,
  onToggle,
  compact = false,
}: {
  label: string;
  description?: string;
  checked: boolean;
  disabled?: boolean;
  onToggle: () => void;
  compact?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={onToggle}
      className={`faro-transition flex w-full items-center justify-between gap-2 rounded-xl border text-left disabled:opacity-45 ${
        compact ? "px-2.5 py-2" : "px-3 py-2.5"
      }`}
      style={{
        borderColor: checked ? "var(--accent)" : "var(--border-subtle)",
        backgroundColor: checked ? "var(--accent-soft)" : "var(--bg-elevated)",
      }}
    >
      <div className="min-w-0">
        <p
          className={`${compact ? "text-[11px]" : "text-[12px]"} font-semibold leading-tight`}
          style={{ color: "var(--text-primary)" }}
        >
          {label}
        </p>
        {description && (
          <p
            className="mt-0.5 text-[10px] leading-snug"
            style={{ color: "var(--text-tertiary)" }}
          >
            {description}
          </p>
        )}
      </div>
      <span
        className="flex h-[18px] w-[32px] shrink-0 items-center rounded-full p-0.5 transition-colors"
        style={{
          backgroundColor: checked ? "var(--accent)" : "var(--border-strong)",
        }}
      >
        <span
          className="h-[14px] w-[14px] rounded-full bg-white shadow-sm transition-transform"
          style={{
            transform: checked ? "translateX(14px)" : "translateX(0)",
          }}
        />
      </span>
    </button>
  );
}

export function SettingsDesktopTab() {
  const androidMode = isAndroidNative();
  const preferences = usePreferencesStore((s) => s.preferences);
  const reminderSettings = usePreferencesStore((s) => s.reminderSettings);
  const loadPreferences = usePreferencesStore((s) => s.loadAll);
  const updatePreferences = usePreferencesStore((s) => s.updatePreferences);
  const resetPreferences = usePreferencesStore((s) => s.resetPreferences);
  const updateReminderSettings = usePreferencesStore((s) => s.updateReminderSettings);
  const resetReminderSettings = usePreferencesStore((s) => s.resetReminderSettings);
  const importCustomSound = usePreferencesStore((s) => s.importCustomSound);
  const clearCustomSound = usePreferencesStore((s) => s.clearCustomSound);

  const [widgetMap, setWidgetMap] = useState<Record<string, WidgetRuntimeInfo>>({});
  const [autostartEnabled, setAutostartEnabled] = useState(false);
  const [policy, setPolicy] = useState<DeviceReminderPolicy>("all");
  const [permStatus, setPermStatus] = useState<HyperOsPermissionStatus | null>(null);
  const [calendars, setCalendars] = useState<AndroidWritableCalendar[]>([]);
  const [loading, setLoading] = useState(true);
  const [busyKeys, setBusyKeys] = useState<Set<string>>(() => new Set());
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [soundError, setSoundError] = useState<string | null>(null);
  const [snoozeError, setSnoozeError] = useState<string | null>(null);
  const [timeError, setTimeError] = useState<string | null>(null);
  const [activeTemplateField, setActiveTemplateField] = useState<"title" | "body">("title");
  const [snoozeDraft, setSnoozeDraft] = useState(() =>
    preferences.reminder_snooze_presets.join(", "),
  );
  const [allDayTimeDraft, setAllDayTimeDraft] = useState(
    preferences.default_all_day_reminder_time,
  );

  const soundFileInputRef = useRef<HTMLInputElement | null>(null);
  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const bodyInputRef = useRef<HTMLInputElement | null>(null);
  const previewStopRef = useRef<(() => void) | null>(null);
  const snoozeFocusedRef = useRef(false);

  const snoozeKey = preferences.reminder_snooze_presets.join(", ");
  useEffect(() => {
    if (snoozeFocusedRef.current) return;
    setSnoozeDraft(snoozeKey);
    setSnoozeError(null);
  }, [snoozeKey]);

  useEffect(() => {
    setAllDayTimeDraft(preferences.default_all_day_reminder_time);
    setTimeError(null);
  }, [preferences.default_all_day_reminder_time]);

  useEffect(() => {
    return () => {
      previewStopRef.current?.();
      previewStopRef.current = null;
    };
  }, []);

  function addBusy(key: string) {
    setBusyKeys((prev) => {
      const next = new Set(prev);
      next.add(key);
      return next;
    });
  }

  function removeBusy(key: string) {
    setBusyKeys((prev) => {
      if (!prev.has(key)) return prev;
      const next = new Set(prev);
      next.delete(key);
      return next;
    });
  }

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    void loadPreferences().catch(() => {});

    if (androidMode) {
      setPermStatus(getHyperOsPermissionStatus());
      setCalendars(listAndroidWritableCalendars());
      void api
        .deviceReminderPolicyGet()
        .then((loadedPolicy) => {
          if (cancelled) return;
          setPolicy(loadedPolicy);
        })
        .catch((err) => {
          if (cancelled) return;
          setError(errorMessage(err));
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
      const onVisibilityChange = () => {
        if (document.visibilityState === "visible") {
          setPermStatus(getHyperOsPermissionStatus());
          setCalendars(listAndroidWritableCalendars());
        }
      };
      document.addEventListener("visibilitychange", onVisibilityChange);
      return () => {
        cancelled = true;
        document.removeEventListener("visibilitychange", onVisibilityChange);
      };
    }

    let timedOut = false;
    const safetyTimer = window.setTimeout(() => {
      if (!cancelled) {
        timedOut = true;
        setLoading(false);
      }
    }, 4000);

    void Promise.allSettled([
      api.widgetListState(),
      api.autostartGet(),
      api.deviceReminderPolicyGet(),
    ])
      .then(([widgetsRes, autostartRes, policyRes]) => {
        if (cancelled) return;
        const errors: string[] = [];
        if (widgetsRes.status === "fulfilled") {
          const nextMap: Record<string, WidgetRuntimeInfo> = {};
          for (const info of widgetsRes.value) {
            nextMap[info.kind] = info;
          }
          setWidgetMap(nextMap);
        } else {
          errors.push(errorMessage(widgetsRes.reason));
        }
        if (autostartRes.status === "fulfilled") {
          setAutostartEnabled(Boolean(autostartRes.value));
        } else {
          errors.push(errorMessage(autostartRes.reason));
        }
        if (policyRes.status === "fulfilled") {
          setPolicy(policyRes.value);
        } else {
          errors.push(errorMessage(policyRes.reason));
        }
        if (errors.length > 0) {
          setError(errors[0]);
        }
      })
      .finally(() => {
        window.clearTimeout(safetyTimer);
        if (!cancelled && !timedOut) setLoading(false);
      });
    return () => {
      cancelled = true;
      window.clearTimeout(safetyTimer);
    };
  }, [androidMode, loadPreferences]);

  const templatePreview = useMemo(
    () =>
      renderReminderTemplatePreview(
        preferences.reminder_title_template,
        preferences.reminder_body_template,
      ),
    [preferences.reminder_title_template, preferences.reminder_body_template],
  );

  async function saveReminderPatch(
    patch: Parameters<typeof updateReminderSettings>[0],
  ): Promise<boolean> {
    setError(null);
    try {
      await updateReminderSettings(patch);
      return true;
    } catch (err) {
      setError(errorMessage(err));
      return false;
    }
  }

  async function savePrefPatch(patch: Parameters<typeof updatePreferences>[0]) {
    setError(null);
    try {
      await updatePreferences(patch);
    } catch (err) {
      setError(errorMessage(err));
    }
  }

  async function handleToggleWidget(meta: WidgetMeta) {
    const busyId = `open:${meta.kind}`;
    const current = widgetMap[meta.kind] ?? createDefaultWidgetState(meta.kind);
    const nextOpen = !current.open;
    addBusy(busyId);
    setError(null);
    setStatusMessage(null);
    try {
      const updated = await api.widgetToggle(meta.kind, nextOpen);
      setWidgetMap((prev) => ({ ...prev, [meta.kind]: updated }));
      setStatusMessage(`${meta.label}已${updated.open ? "开启" : "关闭"}`);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy(busyId);
    }
  }

  async function handleToggleLock(meta: WidgetMeta) {
    const busyId = `lock:${meta.kind}`;
    const current = widgetMap[meta.kind] ?? createDefaultWidgetState(meta.kind);
    const nextLocked = !current.locked;
    addBusy(busyId);
    setError(null);
    setStatusMessage(null);
    try {
      const updated = await api.widgetSetLocked(meta.kind, nextLocked);
      setWidgetMap((prev) => ({ ...prev, [meta.kind]: updated }));
      setStatusMessage(`${meta.label}位置已${updated.locked ? "锁定" : "解锁"}`);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy(busyId);
    }
  }

  async function handleQuickCapture() {
    const busyId = "quick-capture";
    addBusy(busyId);
    setError(null);
    setStatusMessage(null);
    try {
      await api.quickCaptureToggle();
      setStatusMessage("已切换全局快添窗口");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy(busyId);
    }
  }

  async function handleToggleAutostart() {
    const busyId = "autostart";
    const next = !autostartEnabled;
    addBusy(busyId);
    setError(null);
    setStatusMessage(null);
    try {
      const saved = await api.autostartSet(next);
      setAutostartEnabled(Boolean(saved));
      setStatusMessage(saved ? "已开启开机自动启动" : "已关闭开机自动启动");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy(busyId);
    }
  }

  async function handleSelectPolicy(next: DeviceReminderPolicy, label: string) {
    const busyId = "policy";
    addBusy(busyId);
    setError(null);
    setStatusMessage(null);
    try {
      const saved = await api.deviceReminderPolicySet(next);
      setPolicy(saved);
      usePreferencesStore.setState((s) => ({
        reminderSettings: { ...s.reminderSettings, policy: saved },
      }));
      if (androidMode) {
        rescheduleAndroidAlarms();
      }
      setStatusMessage(`本机提醒策略已切换为「${label}」`);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy(busyId);
    }
  }

  async function handleTestReminder(mode: ReminderMode) {
    const busyId = `remind:${mode}`;
    addBusy(busyId);
    setError(null);
    setStatusMessage(null);
    try {
      if (policy === "silent") {
        setStatusMessage("当前策略为「仅同步不响铃」，提醒测试已静默跳过");
        return;
      }
      if (androidMode) {
        const ok = triggerAndroidTestAlarm(mode);
        if (!ok) {
          setError("未能拉起原生提醒界面，请检查通知与后台弹出权限");
          return;
        }
      } else {
        await api.reminderTest(mode);
      }
      if (policy === "soft_only" && mode === "strong") {
        setStatusMessage("当前策略为「仅轻提醒」，强提醒测试已自动降级为轻提醒");
      } else {
        setStatusMessage(mode === "strong" ? "已触发强提醒测试" : "已触发轻提醒测试");
      }
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy(busyId);
    }
  }

  function handleOpenHyperOsSetting(kind: HyperOsSettingKind, label: string) {
    setError(null);
    const ok = openHyperOsSetting(kind);
    if (!ok) {
      setError(`未能打开「${label}」系统页面`);
    } else {
      setStatusMessage(`已尝试跳转「${label}」`);
    }
  }

  function handleRefreshPermissions() {
    setPermStatus(getHyperOsPermissionStatus());
    setCalendars(listAndroidWritableCalendars());
    setStatusMessage("已刷新权限与日历账户状态");
  }

  function handleRequestCalendarPermission() {
    setError(null);
    const requested = requestAndroidCalendarPermissions();
    setPermStatus(getHyperOsPermissionStatus());
    setCalendars(listAndroidWritableCalendars());
    if (!requested) {
      handleOpenHyperOsSetting("calendar", "日历读写权限");
    } else {
      setStatusMessage("已发起日历权限申请");
    }
  }

  async function handleToggleAndroidLocalAlarm() {
    const next = !reminderSettings.android_local_alarm_enabled;
    const ok = await saveReminderPatch({ android_local_alarm_enabled: next });
    if (!ok) return;
    rescheduleAndroidAlarms();
    setStatusMessage(next ? "已开启 Faro 本地闹钟与通知" : "已关闭 Faro 本地闹钟与通知");
  }

  async function handleToggleAndroidCalendarSync() {
    const next = !reminderSettings.android_calendar_sync_enabled;
    const ok = await saveReminderPatch({ android_calendar_sync_enabled: next });
    if (!ok) return;
    if (!next) {
      setStatusMessage("已关闭任务同步到手机系统日历");
      return;
    }
    const latestPerm = getHyperOsPermissionStatus();
    setPermStatus(latestPerm);
    if (!latestPerm?.calendarGranted) {
      requestAndroidCalendarPermissions();
      setStatusMessage("已开启系统日历同步；请在系统弹窗中授予日历权限后再同步");
      return;
    }
    setCalendars(listAndroidWritableCalendars());
    triggerAndroidCalendarSync();
    setStatusMessage("已开启系统日历同步并触发首次同步");
  }

  async function handlePreviewSound(preset: ReminderSoundPreset) {
    setSoundError(null);
    previewStopRef.current?.();
    previewStopRef.current = null;
    try {
      let customDataUrl: string | null = null;
      if (preset === "custom" && typeof api.reminderSoundReadDataUrl === "function") {
        customDataUrl = await api.reminderSoundReadDataUrl();
      }
      previewStopRef.current = playReminderSound(
        preset,
        reminderSettings.sound_volume,
        customDataUrl,
      );
    } catch (err) {
      setSoundError(errorMessage(err));
    }
  }

  async function handleCustomSoundPick(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setSoundError(null);
    setError(null);
    if (file.size > MAX_CUSTOM_SOUND_BYTES) {
      setSoundError("音频文件大小不能超过 5 MB，请压缩或裁剪后重试");
      return;
    }
    addBusy("sound-import");
    try {
      const base64 = await readFileAsBase64(file);
      await importCustomSound(file.name, base64);
      setStatusMessage(`已导入本地音频：${file.name}`);
    } catch (err) {
      setSoundError(errorMessage(err));
    } finally {
      removeBusy("sound-import");
    }
  }

  async function handleClearCustomSound() {
    addBusy("sound-clear");
    setSoundError(null);
    try {
      await clearCustomSound();
      setStatusMessage("已清除自定义本地音频");
    } catch (err) {
      setSoundError(errorMessage(err));
    } finally {
      removeBusy("sound-clear");
    }
  }

  function handleInsertTemplateToken(token: string) {
    const isBody = activeTemplateField === "body";
    const current = isBody
      ? preferences.reminder_body_template
      : preferences.reminder_title_template;
    const input = isBody ? bodyInputRef.current : titleInputRef.current;
    const start = input?.selectionStart ?? current.length;
    const end = input?.selectionEnd ?? current.length;
    const next = `${current.slice(0, start)}${token}${current.slice(end)}`;
    void savePrefPatch(
      isBody ? { reminder_body_template: next } : { reminder_title_template: next },
    );
  }

  function handleSnoozeDraftChange(raw: string) {
    setSnoozeDraft(raw);
    const { values, error: validationError } = parseSnoozePresets(raw);
    if (!values) {
      setSnoozeError(validationError);
      return;
    }
    setSnoozeError(null);
    void savePrefPatch({ reminder_snooze_presets: values });
  }

  function handleSnoozeDraftBlur() {
    snoozeFocusedRef.current = false;
    const { values, error: validationError } = parseSnoozePresets(snoozeDraft);
    if (!values) {
      setSnoozeError(validationError);
      return;
    }
    setSnoozeError(null);
    setSnoozeDraft(values.join(", "));
  }

  function handleAllDayTimeChange(raw: string) {
    setAllDayTimeDraft(raw);
    if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(raw)) {
      setTimeError("请输入 24 小时制 HH:MM（如 09:00）");
      return;
    }
    setTimeError(null);
    void savePrefPatch({ default_all_day_reminder_time: raw });
  }

  function handleMinutesChange(
    field:
      | "default_focus_minutes"
      | "default_break_minutes"
      | "default_icebreaker_minutes",
    raw: string,
    min: number,
    max: number,
  ) {
    const num = Math.round(Number(raw));
    if (!Number.isFinite(num) || num < min || num > max) return;
    void savePrefPatch({ [field]: num });
  }

  async function handleResetPreferences() {
    addBusy("reset-prefs");
    setError(null);
    try {
      const saved = await resetPreferences();
      snoozeFocusedRef.current = false;
      setSnoozeDraft(saved.reminder_snooze_presets.join(", "));
      setSnoozeError(null);
      setStatusMessage("已恢复个性化默认设置");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy("reset-prefs");
    }
  }

  async function handleResetReminderSettings() {
    addBusy("reset-reminder");
    setError(null);
    try {
      const saved = await resetReminderSettings();
      setPolicy(saved.policy);
      if (androidMode) rescheduleAndroidAlarms();
      setStatusMessage("已恢复本机提醒默认设置");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy("reset-reminder");
    }
  }

  const notifAndFullScreenReady = Boolean(
    permStatus?.notificationsGranted && permStatus?.fullScreenIntentGranted,
  );

  return (
    <div data-testid="settings-desktop-tab" className="space-y-4">
      {error && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-[12px]"
          style={{
            borderColor: "rgba(239, 68, 68, 0.35)",
            backgroundColor: "rgba(239, 68, 68, 0.12)",
            color: "#ef4444",
          }}
        >
          <span>{error}</span>
          <button
            type="button"
            aria-label="关闭桌面错误提示"
            onClick={() => setError(null)}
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
            aria-label="关闭桌面状态提示"
            onClick={() => setStatusMessage(null)}
            className="rounded p-0.5 hover:bg-black/5"
          >
            <X size={13} />
          </button>
        </div>
      )}

      {androidMode ? (
        <>
          <section
            data-testid="hyperos-permission-guide"
            className="glass-surface space-y-3 rounded-2xl p-4"
          >
            <div className="flex items-center justify-between gap-2">
              <div>
                <h3
                  className="flex items-center gap-1.5 text-[12px] font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  <ShieldCheck size={14} style={{ color: "var(--accent)" }} />
                  澎湃 OS 4 防杀权限自检引导
                </h3>
                <p
                  className="mt-0.5 text-[11px]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  {permStatus?.isHyperOs
                    ? "检测到小米/澎湃系统，建议逐项放行以确保锁屏强提醒准时唤醒"
                    : "建议逐项确认以下系统权限，确保锁屏强提醒与桌面小组件实时更新"}
                </p>
              </div>
              <button
                type="button"
                onClick={handleRefreshPermissions}
                className="faro-transition inline-flex shrink-0 items-center gap-1 rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-secondary)",
                }}
              >
                <RefreshCw size={11} />
                重新检测
              </button>
            </div>

            <div className="space-y-2">
              <div
                data-testid="hyperos-item-autostart"
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border p-3"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                }}
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
                      允许自启动与后台弹出
                    </span>
                    <span
                      className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                      style={{ backgroundColor: "rgba(245, 158, 11, 0.16)", color: "#d97706" }}
                    >
                      去开启
                    </span>
                  </div>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    系统无公开检测接口，请在应用权限中同时开启「自启动」与「后台弹出界面」
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => handleOpenHyperOsSetting("autostart", "自启动管理")}
                    className="faro-transition rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                    style={{
                      borderColor: "var(--border-subtle)",
                      backgroundColor: "var(--bg-hover)",
                      color: "var(--text-primary)",
                    }}
                  >
                    自启动
                  </button>
                  <button
                    type="button"
                    onClick={() => handleOpenHyperOsSetting("popup", "后台弹出界面")}
                    className="faro-transition rounded-lg px-2.5 py-1 text-[11px] font-medium text-white"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    后台弹出
                  </button>
                </div>
              </div>

              <div
                data-testid="hyperos-item-exact-alarm"
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border p-3"
                style={{
                  borderColor: permStatus?.exactAlarmGranted ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: permStatus?.exactAlarmGranted ? "var(--accent-soft)" : "var(--bg-elevated)",
                }}
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
                      精确闹钟权限（SCHEDULE_EXACT_ALARM）
                    </span>
                    <span
                      className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                      style={{
                        backgroundColor: permStatus?.exactAlarmGranted
                          ? "rgba(16, 185, 129, 0.16)"
                          : "rgba(245, 158, 11, 0.16)",
                        color: permStatus?.exactAlarmGranted ? "#059669" : "#d97706",
                      }}
                    >
                      {permStatus?.exactAlarmGranted ? "已就绪" : "去开启"}
                    </span>
                  </div>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    确保任务到点与二次强提醒精确到秒触发
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => handleOpenHyperOsSetting("exact_alarm", "精确闹钟权限")}
                  className="faro-transition shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-medium text-white"
                  style={{ backgroundColor: "var(--accent)" }}
                >
                  {permStatus?.exactAlarmGranted ? "查看设置" : "去开启"}
                </button>
              </div>

              <div
                data-testid="hyperos-item-fullscreen"
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border p-3"
                style={{
                  borderColor: notifAndFullScreenReady ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: notifAndFullScreenReady ? "var(--accent-soft)" : "var(--bg-elevated)",
                }}
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
                      锁屏全屏强提醒与通知权限
                    </span>
                    <span
                      className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                      style={{
                        backgroundColor: notifAndFullScreenReady
                          ? "rgba(16, 185, 129, 0.16)"
                          : "rgba(245, 158, 11, 0.16)",
                        color: notifAndFullScreenReady ? "#059669" : "#d97706",
                      }}
                    >
                      {notifAndFullScreenReady ? "已就绪" : "去开启"}
                    </span>
                  </div>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    允许锁屏亮屏弹出全屏闹钟卡片及通知栏操作按钮
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  {!permStatus?.notificationsGranted && (
                    <button
                      type="button"
                      onClick={() => handleOpenHyperOsSetting("notifications", "通知权限")}
                      className="faro-transition rounded-lg border px-2.5 py-1 text-[11px] font-medium"
                      style={{
                        borderColor: "var(--border-subtle)",
                        backgroundColor: "var(--bg-hover)",
                        color: "var(--text-primary)",
                      }}
                    >
                      通知权限
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => handleOpenHyperOsSetting("fullscreen", "全屏提醒权限")}
                    className="faro-transition rounded-lg px-2.5 py-1 text-[11px] font-medium text-white"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    全屏提醒
                  </button>
                </div>
              </div>

              <div
                data-testid="hyperos-item-battery"
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border p-3"
                style={{
                  borderColor: permStatus?.batteryOptimizationIgnored ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: permStatus?.batteryOptimizationIgnored ? "var(--accent-soft)" : "var(--bg-elevated)",
                }}
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
                      关闭省电策略限制（无限制）
                    </span>
                    <span
                      className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                      style={{
                        backgroundColor: permStatus?.batteryOptimizationIgnored
                          ? "rgba(16, 185, 129, 0.16)"
                          : "rgba(245, 158, 11, 0.16)",
                        color: permStatus?.batteryOptimizationIgnored ? "#059669" : "#d97706",
                      }}
                    >
                      {permStatus?.batteryOptimizationIgnored ? "已就绪" : "去开启"}
                    </span>
                  </div>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    避免息屏后被系统冻结后台同步与定时任务
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => handleOpenHyperOsSetting("battery", "省电策略")}
                  className="faro-transition shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-medium text-white"
                  style={{ backgroundColor: "var(--accent)" }}
                >
                  {permStatus?.batteryOptimizationIgnored ? "查看设置" : "去开启"}
                </button>
              </div>

              <div
                data-testid="hyperos-item-calendar"
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border p-3"
                style={{
                  borderColor: permStatus?.calendarGranted ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: permStatus?.calendarGranted ? "var(--accent-soft)" : "var(--bg-elevated)",
                }}
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
                      日历读写权限（READ/WRITE_CALENDAR）
                    </span>
                    <span
                      className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                      style={{
                        backgroundColor: permStatus?.calendarGranted
                          ? "rgba(16, 185, 129, 0.16)"
                          : "rgba(245, 158, 11, 0.16)",
                        color: permStatus?.calendarGranted ? "#059669" : "#d97706",
                      }}
                    >
                      {permStatus?.calendarGranted ? "已就绪" : "去开启"}
                    </span>
                  </div>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    用于将任务镜像写入手机系统日历并由系统日历接管提醒
                  </p>
                </div>
                <button
                  type="button"
                  onClick={handleRequestCalendarPermission}
                  className="faro-transition shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-medium text-white"
                  style={{ backgroundColor: "var(--accent)" }}
                >
                  {permStatus?.calendarGranted ? "刷新权限" : "申请权限"}
                </button>
              </div>
            </div>
          </section>

          {/* Card 2 (Android): Dual-channel Alarm & System Calendar Sync */}
          <section className="glass-surface space-y-3 rounded-2xl p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h3
                  className="flex items-center gap-1.5 text-[12px] font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  <CalendarSync size={14} style={{ color: "var(--accent)" }} />
                  Android 双通道提醒与手机系统日历同步
                </h3>
                <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                  可同时或单独开启 Faro 本地闹钟与手机系统日历镜像
                </p>
              </div>
              <button
                type="button"
                onClick={() => {
                  const ok = triggerAndroidCalendarSync();
                  setStatusMessage(ok ? "已触发系统日历立即同步" : "当前环境不支持触发日历同步");
                }}
                className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                style={{
                  borderColor: "var(--accent)",
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <RefreshCw size={11} />
                立即同步日历
              </button>
            </div>

            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <SwitchRow
                label="Faro 本地闹钟与通知"
                description="使用应用精确闹钟与锁屏全屏卡片"
                checked={reminderSettings.android_local_alarm_enabled}
                onToggle={() => void handleToggleAndroidLocalAlarm()}
              />
              <SwitchRow
                label="同步任务到手机系统日历"
                description="写入系统日历数据库，由系统接管提醒"
                checked={reminderSettings.android_calendar_sync_enabled}
                onToggle={() => void handleToggleAndroidCalendarSync()}
              />
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <label className="space-y-1 text-[11px]">
                <span style={{ color: "var(--text-secondary)" }}>目标系统日历</span>
                <select
                  aria-label="选择同步目标系统日历"
                  value={
                    reminderSettings.android_calendar_id !== null
                      ? String(reminderSettings.android_calendar_id)
                      : ""
                  }
                  onChange={(e) => {
                    const raw = e.target.value;
                    void saveReminderPatch({
                      android_calendar_id: raw === "" ? null : Number(raw),
                    }).then((ok) => {
                      if (!ok) return;
                      const latest = usePreferencesStore.getState().reminderSettings;
                      const latestPerm = getHyperOsPermissionStatus();
                      if (latest.android_calendar_sync_enabled && latestPerm?.calendarGranted) {
                        triggerAndroidCalendarSync();
                      }
                    });
                  }}
                  className="control-surface h-[34px] w-full px-2.5 text-[12px]"
                >
                  <option value="">自动选择主日历</option>
                  {calendars.map((cal) => (
                    <option key={cal.id} value={String(cal.id)}>
                      {cal.displayName}
                      {cal.accountName ? ` (${cal.accountName})` : ""}
                    </option>
                  ))}
                </select>
              </label>

              <label className="space-y-1 text-[11px]">
                <span style={{ color: "var(--text-secondary)" }}>默认提前提醒</span>
                <select
                  aria-label="系统日历默认提前分钟数"
                  value={String(reminderSettings.android_calendar_reminder_minutes)}
                  onChange={(e) =>
                    void saveReminderPatch({
                      android_calendar_reminder_minutes: Number(e.target.value),
                    }).then((ok) => {
                      if (!ok) return;
                      const latest = usePreferencesStore.getState().reminderSettings;
                      const latestPerm = getHyperOsPermissionStatus();
                      if (latest.android_calendar_sync_enabled && latestPerm?.calendarGranted) {
                        triggerAndroidCalendarSync();
                      }
                    })
                  }
                  className="control-surface h-[34px] w-full px-2.5 text-[12px]"
                >
                  {CALENDAR_REMINDER_MINUTES.map((mins) => (
                    <option key={mins} value={String(mins)}>
                      {mins === 0 ? "准点提醒" : `提前 ${mins} 分钟`}
                    </option>
                  ))}
                </select>
              </label>

              <label className="space-y-1 text-[11px]">
                <span style={{ color: "var(--text-secondary)" }}>向前同步天数</span>
                <select
                  aria-label="系统日历向前同步天数"
                  value={String(reminderSettings.android_calendar_sync_horizon_days)}
                  onChange={(e) =>
                    void saveReminderPatch({
                      android_calendar_sync_horizon_days: Number(e.target.value),
                    }).then((ok) => {
                      if (!ok) return;
                      const latest = usePreferencesStore.getState().reminderSettings;
                      const latestPerm = getHyperOsPermissionStatus();
                      if (latest.android_calendar_sync_enabled && latestPerm?.calendarGranted) {
                        triggerAndroidCalendarSync();
                      }
                    })
                  }
                  className="control-surface h-[34px] w-full px-2.5 text-[12px]"
                >
                  {CALENDAR_HORIZON_DAYS.map((days) => (
                    <option key={days} value={String(days)}>
                      {days} 天
                    </option>
                  ))}
                </select>
              </label>
            </div>

            <SwitchRow
              label="同步全天任务"
              description="开启后将全天日程也写入所选系统日历"
              checked={reminderSettings.android_calendar_sync_all_day}
              onToggle={() =>
                void saveReminderPatch({
                  android_calendar_sync_all_day: !reminderSettings.android_calendar_sync_all_day,
                }).then((ok) => {
                  if (!ok) return;
                  const latest = usePreferencesStore.getState().reminderSettings;
                  const latestPerm = getHyperOsPermissionStatus();
                  if (latest.android_calendar_sync_enabled && latestPerm?.calendarGranted) {
                    triggerAndroidCalendarSync();
                  }
                })
              }
              compact
            />
          </section>
        </>
      ) : (
        <>
          {/* Desktop Card 0: Floating Pomodoro capsule */}
          <section className="glass-surface space-y-2.5 rounded-2xl p-4">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
                桌面悬浮胶囊
              </h3>
              {loading && (
                <span className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                  读取状态中...
                </span>
              )}
            </div>

            <div className="grid grid-cols-1 gap-2.5">
              {WIDGET_ITEMS.map((item) => {
                const Icon = item.icon;
                const info = widgetMap[item.kind] ?? createDefaultWidgetState(item.kind);
                const openBusy = busyKeys.has(`open:${item.kind}`);
                const lockBusy = busyKeys.has(`lock:${item.kind}`);
                return (
                  <div
                    key={item.kind}
                    data-testid={`widget-card-${item.kind}`}
                    className="flex flex-col justify-between gap-3 rounded-xl border p-3.5"
                    style={{
                      borderColor: info.open ? "var(--accent)" : "var(--border-subtle)",
                      backgroundColor: info.open ? "var(--accent-soft)" : "var(--bg-elevated)",
                    }}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div
                          className="flex items-center gap-1.5 text-[12px] font-semibold"
                          style={{ color: "var(--text-primary)" }}
                        >
                          <Icon size={14} style={{ color: "var(--accent)" }} />
                          <span className="truncate">{item.label}</span>
                        </div>
                        <p className="mt-1 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                          {item.description}
                        </p>
                      </div>

                      <button
                        type="button"
                        role="switch"
                        aria-checked={info.open}
                        aria-label={`开关${item.label}`}
                        disabled={loading || openBusy}
                        onClick={() => void handleToggleWidget(item)}
                        className="faro-transition flex h-[20px] w-[36px] shrink-0 items-center rounded-full p-0.5 disabled:opacity-50"
                        style={{
                          backgroundColor: info.open ? "var(--accent)" : "var(--border-strong)",
                        }}
                      >
                        <span
                          className="h-[16px] w-[16px] rounded-full bg-white shadow-sm transition-transform"
                          style={{
                            transform: info.open ? "translateX(16px)" : "translateX(0)",
                          }}
                        />
                      </button>
                    </div>

                    <div
                      className="flex items-center justify-between pt-2 text-[11px]"
                      style={{ borderTop: "1px solid var(--border-subtle)" }}
                    >
                      <span
                        className="inline-flex items-center gap-1"
                        style={{ color: "var(--text-secondary)" }}
                      >
                        {info.locked ? <Lock size={11} /> : <Unlock size={11} />}
                        {info.locked ? "位置已锁定" : "位置可拖拽"}
                      </span>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={info.locked}
                        aria-label={`锁定${item.label}位置`}
                        disabled={loading || lockBusy}
                        onClick={() => void handleToggleLock(item)}
                        className="faro-transition rounded-md border px-2 py-0.5 text-[11px] font-medium disabled:opacity-50"
                        style={{
                          borderColor: info.locked ? "var(--accent)" : "var(--border-subtle)",
                          backgroundColor: info.locked ? "var(--bg-elevated)" : "var(--bg-hover)",
                          color: info.locked ? "var(--accent)" : "var(--text-secondary)",
                        }}
                      >
                        {info.locked ? "已锁定" : "锁定位置"}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </section>

          {/* Desktop Card 0b: Quick Capture & Autostart */}
          <section className="glass-surface space-y-3 rounded-2xl p-4">
            <h3 className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
              快捷入口与启动
            </h3>

            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              <div
                className="flex items-center justify-between gap-2 rounded-xl border p-3"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                }}
              >
                <div className="min-w-0">
                  <p
                    className="flex items-center gap-1.5 text-[12px] font-semibold"
                    style={{ color: "var(--text-primary)" }}
                  >
                    <Sparkles size={13} style={{ color: "var(--accent)" }} />
                    全局快添
                  </p>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    随时呼出自然语言速记面板
                  </p>
                </div>
                <button
                  type="button"
                  disabled={busyKeys.has("quick-capture")}
                  onClick={() => void handleQuickCapture()}
                  className="faro-transition shrink-0 rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-white disabled:opacity-50"
                  style={{ backgroundColor: "var(--accent)" }}
                >
                  全局快添 (Ctrl+Alt+Space)
                </button>
              </div>

              <button
                type="button"
                role="switch"
                aria-checked={autostartEnabled}
                aria-label="开机自动启动"
                disabled={loading || busyKeys.has("autostart")}
                onClick={() => void handleToggleAutostart()}
                className="faro-transition flex items-center justify-between gap-2 rounded-xl border p-3 text-left disabled:opacity-50"
                style={{
                  borderColor: autostartEnabled ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: autostartEnabled ? "var(--accent-soft)" : "var(--bg-elevated)",
                }}
              >
                <div className="min-w-0">
                  <p
                    className="flex items-center gap-1.5 text-[12px] font-semibold"
                    style={{ color: "var(--text-primary)" }}
                  >
                    <Power size={13} style={{ color: "var(--accent)" }} />
                    开机自动启动
                  </p>
                  <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    登录 Windows 后静默驻留托盘（仅占约 3–6 MB）
                  </p>
                </div>
                <span
                  className="flex h-[20px] w-[36px] shrink-0 items-center rounded-full p-0.5 transition-colors"
                  style={{
                    backgroundColor: autostartEnabled ? "var(--accent)" : "var(--border-strong)",
                  }}
                >
                  <span
                    className="h-[16px] w-[16px] rounded-full bg-white shadow-sm transition-transform"
                    style={{
                      transform: autostartEnabled ? "translateX(16px)" : "translateX(0)",
                    }}
                  />
                </span>
              </button>
            </div>
          </section>

          {/* Desktop Card 1: Windows Reminder Channels & Do-Not-Disturb */}
          <section className="glass-surface space-y-3 rounded-2xl p-4">
            <div>
              <h3
                className="flex items-center gap-1.5 text-[12px] font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                <BellRing size={14} style={{ color: "var(--accent)" }} />
                Windows 提醒通道与防打扰
              </h3>
              <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                独立配置右下角交互卡片、系统 Toast 通知、焦点保护与自动收起
              </p>
            </div>

            <div className="space-y-2">
              <SwitchRow
                label="Windows 右下角交互卡片"
                description="到点在桌面右下角滑出可操作卡片（开始专注 / 破冰 / 推迟）"
                checked={reminderSettings.windows_popup_enabled}
                onToggle={() =>
                  void saveReminderPatch({
                    windows_popup_enabled: !reminderSettings.windows_popup_enabled,
                  })
                }
              />
              <div className="grid grid-cols-1 gap-2 pl-3 sm:grid-cols-2">
                <SwitchRow
                  label="轻提醒弹窗"
                  checked={reminderSettings.windows_popup_for_soft}
                  disabled={!reminderSettings.windows_popup_enabled}
                  onToggle={() =>
                    void saveReminderPatch({
                      windows_popup_for_soft: !reminderSettings.windows_popup_for_soft,
                    })
                  }
                  compact
                />
                <SwitchRow
                  label="强提醒常驻弹窗"
                  checked={reminderSettings.windows_popup_for_strong}
                  disabled={!reminderSettings.windows_popup_enabled}
                  onToggle={() =>
                    void saveReminderPatch({
                      windows_popup_for_strong: !reminderSettings.windows_popup_for_strong,
                    })
                  }
                  compact
                />
              </div>

              <SwitchRow
                label="Windows 系统通知（Toast）"
                description="同步推送到 Windows 通知中心，方便错过时回看"
                checked={reminderSettings.windows_system_toast_enabled}
                onToggle={() =>
                  void saveReminderPatch({
                    windows_system_toast_enabled: !reminderSettings.windows_system_toast_enabled,
                  })
                }
              />
              <div className="grid grid-cols-1 gap-2 pl-3 sm:grid-cols-2">
                <SwitchRow
                  label="轻提醒发系统通知"
                  checked={reminderSettings.windows_system_toast_for_soft}
                  disabled={!reminderSettings.windows_system_toast_enabled}
                  onToggle={() =>
                    void saveReminderPatch({
                      windows_system_toast_for_soft: !reminderSettings.windows_system_toast_for_soft,
                    })
                  }
                  compact
                />
                <SwitchRow
                  label="强提醒同时发系统通知"
                  checked={reminderSettings.windows_system_toast_for_strong}
                  disabled={!reminderSettings.windows_system_toast_enabled}
                  onToggle={() =>
                    void saveReminderPatch({
                      windows_system_toast_for_strong:
                        !reminderSettings.windows_system_toast_for_strong,
                    })
                  }
                  compact
                />
              </div>
            </div>

            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              <SwitchRow
                label="弹出时不抢夺前台焦点"
                description="避免打断正在输入的代码或文档"
                checked={!reminderSettings.windows_popup_steal_focus}
                onToggle={() =>
                  void saveReminderPatch({
                    windows_popup_steal_focus: !reminderSettings.windows_popup_steal_focus,
                  })
                }
                compact
              />
              <label className="flex flex-col justify-center gap-1 rounded-xl border px-3 py-2 text-[11px]"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                }}
              >
                <span className="font-semibold" style={{ color: "var(--text-primary)" }}>
                  轻提醒自动收起
                </span>
                <select
                  aria-label="轻提醒自动收起"
                  value={
                    reminderSettings.windows_soft_popup_auto_close_sec !== null
                      ? String(reminderSettings.windows_soft_popup_auto_close_sec)
                      : ""
                  }
                  onChange={(e) =>
                    void saveReminderPatch({
                      windows_soft_popup_auto_close_sec:
                        e.target.value === "" ? null : Number(e.target.value),
                    })
                  }
                  className="control-surface h-[30px] w-full px-2 text-[12px]"
                >
                  {AUTO_CLOSE_OPTIONS.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </label>
            </div>
          </section>
        </>
      )}

      {/* Device-local Reminder Policy */}
      <section className="glass-surface space-y-2.5 rounded-2xl p-4">
        <div>
          <h3 className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
            本机提醒策略
          </h3>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
            仅影响当前设备，不会同步到其他设备
          </p>
        </div>
        <div
          role="radiogroup"
          aria-label="本机提醒策略"
          className="grid grid-cols-1 gap-2 sm:grid-cols-3"
        >
          {POLICY_OPTIONS.map((opt) => {
            const active = policy === opt.value;
            return (
              <button
                key={opt.value}
                type="button"
                role="radio"
                aria-checked={active}
                disabled={loading || busyKeys.has("policy")}
                onClick={() => void handleSelectPolicy(opt.value, opt.label)}
                className="faro-transition flex flex-col items-start gap-1 rounded-xl border p-3 text-left disabled:opacity-50"
                style={{
                  borderColor: active ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: active ? "var(--accent-soft)" : "var(--bg-elevated)",
                }}
              >
                <span
                  className="text-[12px] font-semibold"
                  style={{ color: active ? "var(--accent)" : "var(--text-primary)" }}
                >
                  {opt.label}
                </span>
                <span
                  className="text-[10px] leading-snug"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  {opt.description}
                </span>
              </button>
            );
          })}
        </div>
      </section>

      {/* Card 3: Sound Presets & Custom Local Audio */}
      <section className="glass-surface space-y-3 rounded-2xl p-4">
        <div>
          <h3
            className="flex items-center gap-1.5 text-[12px] font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            <Music2 size={14} style={{ color: "var(--accent)" }} />
            提醒音效与本地音频
          </h3>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
            {androidMode
              ? "5 款内置提示音可在应用内试听；锁屏强提醒会优先播放已导入的本地音频或系统闹钟铃声"
              : "支持 5 款内置合成提示音、静音或导入本地音频文件（完全离线）"}
          </p>
        </div>

        {soundError && (
          <div
            role="alert"
            className="rounded-xl border px-3 py-2 text-[11px]"
            style={{
              borderColor: "rgba(239, 68, 68, 0.35)",
              backgroundColor: "rgba(239, 68, 68, 0.1)",
              color: "#ef4444",
            }}
          >
            {soundError}
          </div>
        )}

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>轻提醒提示音</span>
            <div className="flex items-center gap-1.5">
              <select
                aria-label="轻提醒提示音"
                value={reminderSettings.sound_preset}
                onChange={(e) =>
                  void saveReminderPatch({
                    sound_preset: e.target.value as ReminderSoundPreset,
                  })
                }
                className="control-surface h-[34px] min-w-0 flex-1 px-2.5 text-[12px]"
              >
                {SOUND_PRESET_KEYS.map((key) => (
                  <option key={key} value={key}>
                    {REMINDER_SOUND_LABELS[key].label}
                  </option>
                ))}
              </select>
              <button
                type="button"
                aria-label="试听轻提醒提示音"
                onClick={() => void handlePreviewSound(reminderSettings.sound_preset)}
                className="faro-transition inline-flex h-[34px] shrink-0 items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-primary)",
                }}
              >
                <Play size={11} />
                试听
              </button>
            </div>
          </div>

          <div className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>强提醒提示音</span>
            <div className="flex items-center gap-1.5">
              <select
                aria-label="强提醒提示音"
                value={reminderSettings.strong_sound_preset}
                onChange={(e) =>
                  void saveReminderPatch({
                    strong_sound_preset: e.target.value as ReminderSoundPreset,
                  })
                }
                className="control-surface h-[34px] min-w-0 flex-1 px-2.5 text-[12px]"
              >
                {SOUND_PRESET_KEYS.map((key) => (
                  <option key={key} value={key}>
                    {REMINDER_SOUND_LABELS[key].label}
                  </option>
                ))}
              </select>
              <button
                type="button"
                aria-label="试听强提醒提示音"
                onClick={() => void handlePreviewSound(reminderSettings.strong_sound_preset)}
                className="faro-transition inline-flex h-[34px] shrink-0 items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-elevated)",
                  color: "var(--text-primary)",
                }}
              >
                <Play size={11} />
                试听
              </button>
            </div>
          </div>
        </div>

        <label className="block space-y-1 text-[11px]">
          <div className="flex items-center justify-between">
            <span className="inline-flex items-center gap-1" style={{ color: "var(--text-secondary)" }}>
              <Volume2 size={12} />
              提醒音量
            </span>
            <span className="tabular-nums font-semibold" style={{ color: "var(--accent)" }}>
              {Math.round(reminderSettings.sound_volume * 100)}%
            </span>
          </div>
          <input
            type="range"
            aria-label="提醒音量"
            min={0}
            max={1}
            step={0.05}
            value={reminderSettings.sound_volume}
            onChange={(e) =>
              void saveReminderPatch({ sound_volume: Number(e.target.value) })
            }
            className="w-full accent-[var(--accent)]"
          />
        </label>

        <div
          className="flex flex-wrap items-center justify-between gap-2 rounded-xl border p-3"
          style={{
            borderColor: "var(--border-subtle)",
            backgroundColor: "var(--bg-elevated)",
          }}
        >
          <input
            ref={soundFileInputRef}
            type="file"
            data-testid="custom-sound-file-input"
            accept=".mp3,.wav,.ogg,.m4a,.flac,audio/*"
            onChange={(e) => void handleCustomSoundPick(e)}
            className="hidden"
          />
          <div className="min-w-0 flex-1">
            <p className="text-[12px] font-semibold" style={{ color: "var(--text-primary)" }}>
              自定义本地音频
            </p>
            <p className="mt-0.5 truncate text-[11px]" style={{ color: "var(--text-tertiary)" }}>
              {reminderSettings.custom_sound_name
                ? reminderSettings.custom_sound_name
                : "支持 mp3 / wav / ogg / m4a / flac，最大 5 MB"}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              disabled={busyKeys.has("sound-import")}
              onClick={() => soundFileInputRef.current?.click()}
              className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium disabled:opacity-50"
              style={{
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-primary)",
              }}
            >
              <Upload size={11} />
              选择本地音频（≤ 5 MB）
            </button>
            {reminderSettings.custom_sound_name && (
              <>
                <button
                  type="button"
                  onClick={() => void handlePreviewSound("custom")}
                  className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium"
                  style={{
                    borderColor: "var(--accent)",
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  <Play size={11} />
                  试听自定义音频
                </button>
                <button
                  type="button"
                  disabled={busyKeys.has("sound-clear")}
                  onClick={() => void handleClearCustomSound()}
                  className="faro-transition inline-flex h-[30px] items-center gap-1 rounded-lg border px-2.5 text-[11px] font-medium disabled:opacity-50"
                  style={{
                    borderColor: "rgba(239, 68, 68, 0.35)",
                    backgroundColor: "rgba(239, 68, 68, 0.08)",
                    color: "#ef4444",
                  }}
                >
                  <Trash2 size={11} />
                  清除音频
                </button>
              </>
            )}
          </div>
        </div>
      </section>

      {/* Card 4: Personalized Reminder Message Templates */}
      <section className="glass-surface space-y-3 rounded-2xl p-4">
        <div>
          <h3
            className="flex items-center gap-1.5 text-[12px] font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            <MessageSquareText size={14} style={{ color: "var(--accent)" }} />
            个性化提醒文案模板
          </h3>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
            点击下方变量标签可一键插入到当前聚焦的标题或正文模板
          </p>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>全局提醒标题模板</span>
            <input
              ref={titleInputRef}
              type="text"
              aria-label="提醒标题模板"
              value={preferences.reminder_title_template}
              onFocus={() => setActiveTemplateField("title")}
              onChange={(e) => void savePrefPatch({ reminder_title_template: e.target.value })}
              className="control-surface h-[34px] w-full px-2.5 text-[12px]"
            />
          </label>

          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>全局提醒正文模板</span>
            <input
              ref={bodyInputRef}
              type="text"
              aria-label="提醒正文模板"
              value={preferences.reminder_body_template}
              onFocus={() => setActiveTemplateField("body")}
              onChange={(e) => void savePrefPatch({ reminder_body_template: e.target.value })}
              className="control-surface h-[34px] w-full px-2.5 text-[12px]"
            />
          </label>
        </div>

        <div className="flex flex-wrap gap-1.5">
          {TEMPLATE_VARIABLES.map((token) => (
            <button
              key={token}
              type="button"
              aria-label={`插入 ${token}`}
              onClick={() => handleInsertTemplateToken(token)}
              className="faro-transition rounded-full border px-2.5 py-1 text-[11px] font-medium hover:brightness-95"
              style={{
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-elevated)",
                color: "var(--accent)",
              }}
            >
              {token}
            </button>
          ))}
        </div>

        <div
          data-testid="reminder-template-preview"
          className="rounded-xl border px-3 py-2.5"
          style={{
            borderColor: "var(--border-subtle)",
            backgroundColor: "var(--bg-hover)",
          }}
        >
          <p className="text-[10px] font-semibold" style={{ color: "var(--text-tertiary)" }}>
            实时预览（示例任务：提交季度总结）
          </p>
          <p className="mt-1 text-[13px] font-bold" style={{ color: "var(--text-primary)" }}>
            {templatePreview.title}
          </p>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-secondary)" }}>
            {templatePreview.body}
          </p>
        </div>
      </section>

      {/* Card 5: Default Focus, Snooze & Task Creation Preferences */}
      <section className="glass-surface space-y-3 rounded-2xl p-4">
        <div>
          <h3
            className="flex items-center gap-1.5 text-[12px] font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            <Sliders size={14} style={{ color: "var(--accent)" }} />
            默认专注、稍后与新建任务偏好
          </h3>
          <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
            跨设备同步的个人习惯默认值（提醒弹窗、番茄钟与新建卡片即时生效）
          </p>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>稍后提醒预设（分钟，逗号分隔）</span>
            <input
              type="text"
              aria-label="稍后提醒预设"
              value={snoozeDraft}
              onFocus={() => {
                snoozeFocusedRef.current = true;
              }}
              onChange={(e) => handleSnoozeDraftChange(e.target.value)}
              onBlur={handleSnoozeDraftBlur}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.currentTarget.blur();
                }
              }}
              placeholder="10, 20, 30, 60"
              className="control-surface h-[34px] w-full px-2.5 text-[12px] tabular-nums"
            />
            {snoozeError && (
              <span className="block text-[10px]" style={{ color: "#ef4444" }}>
                {snoozeError}
              </span>
            )}
          </label>

          <div className="flex items-end">
            <SwitchRow
              label="二次稍后自动升级强提醒"
              checked={preferences.reminder_auto_escalate_on_snooze}
              onToggle={() =>
                void savePrefPatch({
                  reminder_auto_escalate_on_snooze:
                    !preferences.reminder_auto_escalate_on_snooze,
                })
              }
              compact
            />
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>默认专注时长</span>
            <input
              type="number"
              aria-label="默认专注时长"
              min={1}
              max={180}
              value={preferences.default_focus_minutes}
              onChange={(e) =>
                handleMinutesChange("default_focus_minutes", e.target.value, 1, 180)
              }
              className="control-surface h-[34px] w-full px-2.5 text-[12px] tabular-nums"
            />
          </label>

          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>默认休息时长</span>
            <input
              type="number"
              aria-label="默认休息时长"
              min={1}
              max={60}
              value={preferences.default_break_minutes}
              onChange={(e) =>
                handleMinutesChange("default_break_minutes", e.target.value, 1, 60)
              }
              className="control-surface h-[34px] w-full px-2.5 text-[12px] tabular-nums"
            />
          </label>

          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>默认破冰时长</span>
            <input
              type="number"
              aria-label="默认破冰时长"
              min={1}
              max={30}
              value={preferences.default_icebreaker_minutes}
              onChange={(e) =>
                handleMinutesChange("default_icebreaker_minutes", e.target.value, 1, 30)
              }
              className="control-surface h-[34px] w-full px-2.5 text-[12px] tabular-nums"
            />
          </label>

          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>全天默认提醒时刻</span>
            <input
              type="time"
              aria-label="全天任务默认提醒时刻"
              value={allDayTimeDraft}
              onChange={(e) => handleAllDayTimeChange(e.target.value)}
              className="control-surface h-[34px] w-full px-2.5 text-[12px] tabular-nums"
            />
            {timeError && (
              <span className="block text-[10px]" style={{ color: "#ef4444" }}>
                {timeError}
              </span>
            )}
          </label>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>新建任务默认优先级</span>
            <select
              aria-label="默认优先级"
              value={preferences.default_task_priority}
              onChange={(e) =>
                void savePrefPatch({ default_task_priority: e.target.value as Priority })
              }
              className="control-surface h-[34px] w-full px-2.5 text-[12px]"
            >
              <option value="none">无</option>
              <option value="low">低</option>
              <option value="medium">中</option>
              <option value="high">高</option>
            </select>
          </label>

          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>新建任务默认抗拒度</span>
            <select
              aria-label="默认抗拒度"
              value={preferences.default_task_resistance}
              onChange={(e) =>
                void savePrefPatch({
                  default_task_resistance: e.target.value as ResistanceLevel,
                })
              }
              className="control-surface h-[34px] w-full px-2.5 text-[12px]"
            >
              <option value="l1">L1 轻巧</option>
              <option value="l2">L2 适中</option>
              <option value="l3">L3 攻坚</option>
            </select>
          </label>

          <label className="space-y-1 text-[11px]">
            <span style={{ color: "var(--text-secondary)" }}>新建任务默认提醒模式</span>
            <select
              aria-label="默认提醒模式"
              value={preferences.default_task_reminder_mode}
              onChange={(e) =>
                void savePrefPatch({
                  default_task_reminder_mode: e.target.value as ReminderMode,
                })
              }
              className="control-surface h-[34px] w-full px-2.5 text-[12px]"
            >
              <option value="soft">轻提醒</option>
              <option value="strong">强提醒</option>
              <option value="ongoing">常驻提醒</option>
            </select>
          </label>
        </div>

        <SwitchRow
          label="成就与完成微音效"
          description="任务完成、心愿兑换等轻柔交互提示音"
          checked={preferences.sound_effects_enabled}
          onToggle={() =>
            void savePrefPatch({ sound_effects_enabled: !preferences.sound_effects_enabled })
          }
          compact
        />

        <div
          className="flex flex-wrap items-center justify-end gap-2 pt-2"
          style={{ borderTop: "1px solid var(--border-subtle)" }}
        >
          <button
            type="button"
            disabled={busyKeys.has("reset-prefs")}
            onClick={() => void handleResetPreferences()}
            className="faro-transition inline-flex h-[32px] items-center gap-1 rounded-lg border px-3 text-[11px] font-medium disabled:opacity-50"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-secondary)",
            }}
          >
            <RotateCcw size={12} />
            恢复个性化默认
          </button>
          <button
            type="button"
            disabled={busyKeys.has("reset-reminder")}
            onClick={() => void handleResetReminderSettings()}
            className="faro-transition inline-flex h-[32px] items-center gap-1 rounded-lg border px-3 text-[11px] font-medium disabled:opacity-50"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-secondary)",
            }}
          >
            <RotateCcw size={12} />
            恢复本机提醒默认
          </button>
        </div>
      </section>

      {/* Reminder Test */}
      <section className="glass-surface space-y-2.5 rounded-2xl p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3
              className="flex items-center gap-1.5 text-[12px] font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <BellRing size={14} style={{ color: "var(--accent)" }} />
              提醒效果验证
            </h3>
            <p className="mt-0.5 text-[11px]" style={{ color: "var(--text-tertiary)" }}>
              轻提醒与强提醒均会弹出交互式提醒卡片（支持一键开始专注、破冰与自定义推迟）
            </p>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={busyKeys.has("remind:soft")}
              onClick={() => void handleTestReminder("soft")}
              className="faro-transition rounded-lg border px-3 py-1.5 text-[12px] font-medium disabled:opacity-50"
              style={{
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-elevated)",
                color: "var(--text-primary)",
              }}
            >
              测试轻提醒
            </button>
            <button
              type="button"
              disabled={busyKeys.has("remind:strong")}
              onClick={() => void handleTestReminder("strong")}
              className="faro-transition rounded-lg px-3 py-1.5 text-[12px] font-medium text-white disabled:opacity-50"
              style={{ backgroundColor: "#ef4444" }}
            >
              测试强提醒
            </button>
          </div>
        </div>
      </section>
    </div>
  );
}
