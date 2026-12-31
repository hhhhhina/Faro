import type { ReminderMode } from "./api";

export type HyperOsSettingKind =
  | "autostart"
  | "popup"
  | "exact_alarm"
  | "fullscreen"
  | "battery"
  | "notifications"
  | "calendar";

export interface AndroidWritableCalendar {
  id: number;
  displayName: string;
  accountName: string;
  isPrimary: boolean;
}

export interface HyperOsPermissionStatus {
  platform: "android";
  isHyperOs: boolean;
  manufacturer: string;
  sdkInt: number;
  exactAlarmGranted: boolean;
  notificationsGranted: boolean;
  fullScreenIntentGranted: boolean;
  batteryOptimizationIgnored: boolean;
  calendarGranted: boolean;
}

export interface DidaAndroidBridgeNative {
  getPermissionStatus(): string;
  openHyperOsSetting(kind: HyperOsSettingKind): boolean;
  rescheduleAlarms(): boolean;
  triggerTestAlarm(mode: "soft" | "strong"): boolean;
  consumePendingView(): string;
  requestCalendarPermissions?(): boolean;
  listWritableCalendars?(): string;
  triggerCalendarSync?(): boolean;
}

declare global {
  interface Window {
    DidaAndroidBridge?: DidaAndroidBridgeNative;
  }
}

function getBridge(): DidaAndroidBridgeNative | null {
  if (typeof window === "undefined") return null;
  return window.DidaAndroidBridge ?? null;
}

export function isAndroidNative(): boolean {
  return getBridge() !== null;
}

export function getHyperOsPermissionStatus(): HyperOsPermissionStatus | null {
  const bridge = getBridge();
  if (!bridge) return null;
  try {
    const raw = bridge.getPermissionStatus();
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<HyperOsPermissionStatus>;
    return {
      platform: "android",
      isHyperOs: Boolean(parsed.isHyperOs),
      manufacturer: typeof parsed.manufacturer === "string" ? parsed.manufacturer : "",
      sdkInt: typeof parsed.sdkInt === "number" ? parsed.sdkInt : 0,
      exactAlarmGranted: Boolean(parsed.exactAlarmGranted),
      notificationsGranted: Boolean(parsed.notificationsGranted),
      fullScreenIntentGranted: Boolean(parsed.fullScreenIntentGranted),
      batteryOptimizationIgnored: Boolean(parsed.batteryOptimizationIgnored),
      calendarGranted: Boolean(parsed.calendarGranted),
    };
  } catch {
    return null;
  }
}

export function openHyperOsSetting(kind: HyperOsSettingKind): boolean {
  const bridge = getBridge();
  if (!bridge) return false;
  try {
    return Boolean(bridge.openHyperOsSetting(kind));
  } catch {
    return false;
  }
}

export function rescheduleAndroidAlarms(): boolean {
  const bridge = getBridge();
  if (!bridge) return false;
  try {
    return Boolean(bridge.rescheduleAlarms());
  } catch {
    return false;
  }
}

export function triggerAndroidTestAlarm(mode: ReminderMode): boolean {
  const bridge = getBridge();
  if (!bridge) return false;
  try {
    return Boolean(bridge.triggerTestAlarm(mode === "strong" ? "strong" : "soft"));
  } catch {
    return false;
  }
}

export function consumeAndroidPendingView(): string | null {
  const bridge = getBridge();
  if (!bridge) return null;
  try {
    const value = bridge.consumePendingView();
    return value && value.trim().length > 0 ? value.trim() : null;
  } catch {
    return null;
  }
}

export function requestAndroidCalendarPermissions(): boolean {
  const bridge = getBridge();
  if (!bridge || typeof bridge.requestCalendarPermissions !== "function") {
    return false;
  }
  try {
    return Boolean(bridge.requestCalendarPermissions());
  } catch {
    return false;
  }
}

export function listAndroidWritableCalendars(): AndroidWritableCalendar[] {
  const bridge = getBridge();
  if (!bridge || typeof bridge.listWritableCalendars !== "function") {
    return [];
  }
  try {
    const raw = bridge.listWritableCalendars();
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(
        (item): item is Partial<AndroidWritableCalendar> =>
          item !== null && typeof item === "object" && typeof item.id === "number",
      )
      .map((item) => ({
        id: item.id as number,
        displayName: typeof item.displayName === "string" ? item.displayName : "",
        accountName: typeof item.accountName === "string" ? item.accountName : "",
        isPrimary: Boolean(item.isPrimary),
      }));
  } catch {
    return [];
  }
}

export function triggerAndroidCalendarSync(): boolean {
  const bridge = getBridge();
  if (!bridge || typeof bridge.triggerCalendarSync !== "function") {
    return false;
  }
  try {
    return Boolean(bridge.triggerCalendarSync());
  } catch {
    return false;
  }
}
