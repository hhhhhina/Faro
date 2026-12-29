import type { ReminderMode } from "./api";

export type HyperOsSettingKind =
  | "autostart"
  | "popup"
  | "exact_alarm"
  | "fullscreen"
  | "battery"
  | "notifications";

export interface HyperOsPermissionStatus {
  platform: "android";
  isHyperOs: boolean;
  manufacturer: string;
  sdkInt: number;
  exactAlarmGranted: boolean;
  notificationsGranted: boolean;
  fullScreenIntentGranted: boolean;
  batteryOptimizationIgnored: boolean;
}

export interface DidaAndroidBridgeNative {
  getPermissionStatus(): string;
  openHyperOsSetting(kind: HyperOsSettingKind): boolean;
  rescheduleAlarms(): boolean;
  triggerTestAlarm(mode: "soft" | "strong"): boolean;
  consumePendingView(): string;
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
