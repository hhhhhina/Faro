import { useCallback, useEffect, useState, type ChangeEvent, type MouseEvent } from "react";
import { motion } from "motion/react";
import {
  BellRing,
  CheckCircle2,
  Database,
  Download,
  Image as ImageIcon,
  Monitor,
  Moon,
  Palette,
  PanelLeft,
  RefreshCw,
  SlidersHorizontal,
  Sparkles,
  Sun,
  Upload,
  X,
} from "lucide-react";
import type {
  AmbientMode,
  ColorMode,
  CornerRadius,
  Density,
  GlassStyle,
  SidebarMode,
  VisibleModules,
} from "../lib/api";
import { useAppStore } from "../stores/appStore";
import { useThemeStore } from "../stores/themeStore";
import { AmbientBackdrop } from "./AmbientBackdrop";
import { SPRING_LIQUID, SPRING_SNAPPY } from "./MotionPrimitives";
import { SettingsBackupTab } from "./SettingsBackupTab";
import { SettingsDesktopTab } from "./SettingsDesktopTab";
import { SettingsSyncTab } from "./SettingsSyncTab";

type SettingsTabId = "appearance" | "desktop" | "sync" | "backup";

const SETTINGS_TABS: Array<{
  id: SettingsTabId;
  label: string;
  icon: typeof Palette;
}> = [
  { id: "appearance", label: "外观", icon: Palette },
  { id: "desktop", label: "桌面与提醒", icon: BellRing },
  { id: "sync", label: "同步", icon: RefreshCw },
  { id: "backup", label: "导入与备份", icon: Database },
];

export interface SettingsAppearanceModalProps {
  open?: boolean;
  onClose?: () => void;
}

const ACCENT_SWATCHES = [
  "#3b82f6",
  "#6366f1",
  "#0ea5e9",
  "#10b981",
  "#d97706",
  "#ec4899",
];

const COLOR_MODES: Array<{ value: ColorMode; label: string; icon: typeof Sun }> = [
  { value: "system", label: "跟随系统", icon: Monitor },
  { value: "light", label: "浅色", icon: Sun },
  { value: "dark", label: "深色", icon: Moon },
];

const CORNER_OPTIONS: Array<{ value: CornerRadius; label: string }> = [
  { value: "sharp", label: "利落" },
  { value: "standard", label: "标准" },
  { value: "rounded", label: "圆润" },
];

const DENSITY_OPTIONS: Array<{ value: Density; label: string }> = [
  { value: "compact", label: "紧凑" },
  { value: "comfortable", label: "舒展" },
];

const GLASS_STYLE_OPTIONS: Array<{ value: GlassStyle; label: string }> = [
  { value: "liquid", label: "液态玻璃" },
  { value: "frosted", label: "柔和毛玻璃" },
];

const AMBIENT_MODE_OPTIONS: Array<{ value: AmbientMode; label: string }> = [
  { value: "silk", label: "丝绸流光" },
  { value: "glow", label: "柔和微光" },
  { value: "minimal", label: "极简纯色" },
];

const SIDEBAR_MODE_OPTIONS: Array<{ value: SidebarMode; label: string }> = [
  { value: "expanded", label: "展开" },
  { value: "collapsed", label: "收缩" },
  { value: "capsule", label: "胶囊悬浮" },
];

const MODULE_TOGGLES: Array<{
  key: keyof VisibleModules;
  label: string;
  viewKey: "today" | "next7" | "calendar" | "eisenhower" | "habits" | "pomodoro";
  description: string;
}> = [
  {
    key: "eisenhower",
    label: "四象限",
    viewKey: "eisenhower",
    description: "按重要紧急程度矩阵管理任务",
  },
  {
    key: "habits",
    label: "习惯打卡",
    viewKey: "habits",
    description: "独立于任务的温和节律打卡板",
  },
  {
    key: "pomodoro",
    label: "番茄专注",
    viewKey: "pomodoro",
    description: "倒计时与正计时心流专注记录",
  },
];

export function SettingsAppearanceModal({
  open: controlledOpen,
  onClose,
}: SettingsAppearanceModalProps = {}) {
  const storeOpen = useAppStore((s) => s.settingsDrawerOpen);
  const setSettingsDrawerOpen = useAppStore((s) => s.setSettingsDrawerOpen);
  const activeView = useAppStore((s) => s.activeView);
  const setActiveView = useAppStore((s) => s.setActiveView);

  const theme = useThemeStore((s) => s.theme);
  const localAppearance = useThemeStore((s) => s.localAppearance);
  const themeError = useThemeStore((s) => s.error);
  const clearThemeError = useThemeStore((s) => s.clearError);
  const updateTheme = useThemeStore((s) => s.updateTheme);
  const updateLocalAppearance = useThemeStore((s) => s.updateLocalAppearance);
  const flushPendingSaves = useThemeStore((s) => s.flushPendingSaves);
  const exportThemeJson = useThemeStore((s) => s.exportThemeJson);
  const importThemeJson = useThemeStore((s) => s.importThemeJson);

  const isOpen = controlledOpen ?? storeOpen;

  const [activeTab, setActiveTab] = useState<SettingsTabId>("appearance");
  const [wallpaperDraft, setWallpaperDraft] = useState(
    localAppearance.background_image_path ?? "",
  );
  const [jsonText, setJsonText] = useState("");
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [jsonError, setJsonError] = useState<string | null>(null);

  useEffect(() => {
    setWallpaperDraft(localAppearance.background_image_path ?? "");
  }, [localAppearance.background_image_path]);

  const handleClose = useCallback(() => {
    void flushPendingSaves();
    if (onClose) {
      onClose();
    } else {
      setSettingsDrawerOpen(false);
    }
  }, [flushPendingSaves, onClose, setSettingsDrawerOpen]);

  useEffect(() => {
    return () => {
      void useThemeStore.getState().flushPendingSaves();
    };
  }, []);

  useEffect(() => {
    if (!isOpen) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        handleClose();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isOpen, handleClose]);

  if (!isOpen) return null;

  function commitWallpaper(nextPath: string) {
    const trimmed = nextPath.trim();
    void updateLocalAppearance({
      background_image_path: trimmed.length > 0 ? trimmed : null,
    }).catch(() => {});
  }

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
        // Fall through to direct theme switch if View Transition is unavailable.
      }
    }
    apply();
  }

  async function handleToggleModule(
    key: keyof VisibleModules,
    viewKey: "today" | "next7" | "calendar" | "eisenhower" | "habits" | "pomodoro",
  ) {
    const nextVisible = !theme.visible_modules[key];
    setJsonError(null);
    try {
      await updateTheme({
        visible_modules: {
          ...theme.visible_modules,
          [key]: nextVisible,
        },
      });
      if (!nextVisible && activeView.key === viewKey) {
        const fallback =
          viewKey === "today" || !theme.visible_modules.today ? "inbox" : "today";
        await setActiveView({ key: fallback });
      }
    } catch (err) {
      setJsonError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleExport() {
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
      setJsonError(err instanceof Error ? err.message : String(err));
    }
  }

  function handleDownload() {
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

  async function handleImport() {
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
      setJsonError(err instanceof Error ? err.message : String(err));
    }
  }

  function handleFilePick(e: ChangeEvent<HTMLInputElement>) {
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
    <div
      data-testid="settings-appearance-modal"
      role="dialog"
      aria-modal="true"
      aria-label="设置中心"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/25 p-4 backdrop-blur-[3px]"
      onClick={(e) => {
        if (e.target === e.currentTarget) handleClose();
      }}
    >
      <div
        className="glass-drawer flex max-h-[90vh] w-full max-w-2xl flex-col overflow-hidden"
        style={{
          borderRadius: "var(--radius-card)",
          border: "1px solid var(--border-subtle)",
        }}
      >
        {/* Header */}
        <header
          className="flex shrink-0 flex-col gap-3 px-5 py-4"
          style={{ borderBottom: "1px solid var(--border-subtle)" }}
        >
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <SlidersHorizontal size={18} style={{ color: "var(--accent)" }} />
              <div>
                <h2
                  className="text-base font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  设置中心
                </h2>
                <p className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
                  液态玻璃外观、番茄悬浮胶囊、多端同步与数据备份
                </p>
              </div>
            </div>
            <button
              type="button"
              aria-label="关闭外观设置"
              onClick={handleClose}
              className="dida-transition flex h-8 w-8 items-center justify-center rounded-lg hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-secondary)" }}
            >
              <X size={16} />
            </button>
          </div>

          <div
            role="tablist"
            aria-label="设置分类"
            className="glass-surface flex w-fit items-center gap-0.5 p-0.5"
            style={{ borderRadius: "var(--radius-control)" }}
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
                  className="dida-transition relative z-0 inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium"
                  style={{
                    color: active ? "#fff" : "var(--text-secondary)",
                  }}
                >
                  {active && (
                    <motion.span
                      layoutId="settings-tab-pill"
                      transition={SPRING_SNAPPY}
                      aria-hidden="true"
                      className="pointer-events-none absolute inset-0 -z-10 rounded-lg"
                      style={{ backgroundColor: "var(--accent)" }}
                    />
                  )}
                  <Icon size={13} />
                  {tab.label}
                </button>
              );
            })}
          </div>
        </header>

        {/* Scrollable body */}
        <div className="custom-scrollbar flex-1 space-y-6 overflow-y-auto px-5 py-4">
          {activeTab === "desktop" && <SettingsDesktopTab />}
          {activeTab === "sync" && <SettingsSyncTab />}
          {activeTab === "backup" && <SettingsBackupTab />}
          {activeTab === "appearance" && (
            <>
          {themeError && (
            <div
              role="alert"
              data-testid="appearance-error-banner"
              className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
              style={{
                borderColor: "rgba(239, 68, 68, 0.35)",
                backgroundColor: "rgba(239, 68, 68, 0.12)",
                color: "#ef4444",
              }}
            >
              <span>外观保存失败：{themeError}</span>
              <button
                type="button"
                aria-label="关闭外观错误提示"
                onClick={clearThemeError}
                className="rounded p-0.5 hover:bg-black/10"
              >
                <X size={13} />
              </button>
            </div>
          )}

          {/* Live Cloudy optical material & ambient preview */}
          <section
            aria-label="实时外观预览"
            className="relative overflow-hidden border p-4"
            style={{
              borderRadius: "var(--radius-card)",
              borderColor: "var(--glass-border-rim)",
              backgroundColor: "var(--bg-surface-solid)",
            }}
          >
            <AmbientBackdrop mode={theme.ambient_mode ?? "silk"} />
            <div className="glass-card relative z-10 flex items-center justify-between gap-3 p-3.5">
              <div>
                <p
                  className="text-sm font-semibold"
                  style={{ color: "var(--text-primary)" }}
                >
                  {(theme.glass_style ?? "liquid") === "liquid"
                    ? "液态玻璃 · 光学折射"
                    : "柔和毛玻璃 · 哑光雾面"}
                </p>
                <p
                  className="mt-0.5 text-xs"
                  style={{ color: "var(--text-secondary)" }}
                >
                  氛围：
                  {(theme.ambient_mode ?? "silk") === "silk"
                    ? "丝绸流光"
                    : theme.ambient_mode === "glow"
                      ? "柔和微光"
                      : "极简纯色"}{" "}
                  · 模糊 {localAppearance.background_blur_px}px · 不透明度{" "}
                  {Math.round(localAppearance.window_opacity * 100)}%
                </p>
              </div>
              <span
                className="liquid-pill px-3 py-1.5 text-xs font-semibold"
                style={{
                  color: "var(--accent)",
                }}
              >
                强调色光泽
              </span>
            </div>
          </section>

          {/* Color mode & accent */}
          <section className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <div className="space-y-2">
              <span
                className="block text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                明暗模式
              </span>
              <div
                className="flex gap-1 rounded-full p-1"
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
                      className="dida-transition cloudy-press relative z-0 flex flex-1 items-center justify-center gap-1 rounded-full py-1.5 text-xs font-medium"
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

            <div className="space-y-2">
              <span
                className="block text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                强调色
              </span>
              <div className="flex items-center gap-2">
                {ACCENT_SWATCHES.map((swatch) => {
                  const active = theme.accent_color.toLowerCase() === swatch.toLowerCase();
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
                        outline: active ? "2px solid var(--text-primary)" : "none",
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
                    void updateTheme({ accent_color: e.target.value }).catch(() => {})
                  }
                  className="h-7 w-7 cursor-pointer rounded border-0 bg-transparent p-0"
                />
              </div>
            </div>
          </section>

          {/* Cloudy glass material, dynamic ambient & sidebar layout mode */}
          <section
            className="space-y-3 pt-4"
            style={{ borderTop: "1px solid var(--border-subtle)" }}
          >
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Sparkles size={14} style={{ color: "var(--accent)" }} />
              材质、氛围与侧边栏形态
            </h3>
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <div className="space-y-2">
                <span
                  className="block text-[0.6875rem] font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  玻璃材质
                </span>
                <div
                  className="flex gap-1 rounded-full p-1"
                  style={{
                    backgroundColor: "var(--bg-hover)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  {GLASS_STYLE_OPTIONS.map((opt) => {
                    const current = theme.glass_style ?? "liquid";
                    const active = current === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        aria-pressed={active}
                        onClick={() =>
                          void updateTheme({ glass_style: opt.value }).catch(() => {})
                        }
                        className="dida-transition cloudy-press relative z-0 flex-1 rounded-full py-1.5 text-xs font-medium"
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

              <div className="space-y-2">
                <span
                  className="block text-[0.6875rem] font-medium"
                  style={{ color: "var(--text-secondary)" }}
                >
                  氛围背景
                </span>
                <div
                  className="flex gap-1 rounded-full p-1"
                  style={{
                    backgroundColor: "var(--bg-hover)",
                    border: "1px solid var(--border-subtle)",
                  }}
                >
                  {AMBIENT_MODE_OPTIONS.map((opt) => {
                    const current = theme.ambient_mode ?? "silk";
                    const active = current === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        aria-pressed={active}
                        onClick={() =>
                          void updateTheme({ ambient_mode: opt.value }).catch(() => {})
                        }
                        className="dida-transition cloudy-press relative z-0 flex-1 rounded-full py-1.5 text-xs font-medium"
                        style={{
                          color: active ? "var(--accent)" : "var(--text-secondary)",
                        }}
                      >
                        {active && (
                          <motion.span
                            layoutId="appearance-ambient-mode-lens"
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
            </div>

            <div className="space-y-2 pt-1">
              <span
                className="flex items-center gap-1.5 text-[0.6875rem] font-medium"
                style={{ color: "var(--text-secondary)" }}
              >
                <PanelLeft size={12} style={{ color: "var(--accent)" }} />
                侧边栏形态（仅本机生效）
              </span>
              <div
                className="flex max-w-sm gap-1 rounded-full p-1"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  border: "1px solid var(--border-subtle)",
                }}
              >
                {SIDEBAR_MODE_OPTIONS.map((opt) => {
                  const current = localAppearance.sidebar_mode ?? "expanded";
                  const active = current === opt.value;
                  return (
                    <button
                      key={opt.value}
                      type="button"
                      aria-pressed={active}
                      onClick={() =>
                        void updateLocalAppearance({ sidebar_mode: opt.value }).catch(() => {})
                      }
                      className="dida-transition cloudy-press relative z-0 flex-1 rounded-full py-1.5 text-xs font-medium"
                      style={{
                        color: active ? "var(--accent)" : "var(--text-secondary)",
                      }}
                    >
                      {active && (
                        <motion.span
                          layoutId="appearance-sidebar-mode-lens"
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
          </section>

          {/* Device-local wallpaper & translucency */}
          <section
            className="space-y-3 pt-4"
            style={{ borderTop: "1px solid var(--border-subtle)" }}
          >
            <div className="flex items-center justify-between gap-2">
              <h3
                className="flex items-center gap-1.5 text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                <ImageIcon size={14} style={{ color: "var(--accent)" }} />
                本机背景与毛玻璃
              </h3>
              <span className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
                仅保存在本机，不会写入 theme.json
              </span>
            </div>

            <div className="flex gap-2">
              <input
                type="text"
                aria-label="背景图片路径"
                value={wallpaperDraft}
                onChange={(e) => setWallpaperDraft(e.target.value)}
                onBlur={() => commitWallpaper(wallpaperDraft)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    commitWallpaper(wallpaperDraft);
                  }
                }}
                placeholder="输入本地图片路径或 URL（留空为纯色毛玻璃）"
                className="control-surface min-w-0 flex-1 px-3 py-1.5 text-xs"
              />
              {wallpaperDraft && (
                <button
                  type="button"
                  onClick={() => {
                    setWallpaperDraft("");
                    commitWallpaper("");
                  }}
                  className="dida-transition px-2.5 py-1.5 text-xs"
                  style={{
                    borderRadius: "var(--radius-control)",
                    backgroundColor: "var(--bg-hover)",
                    color: "var(--text-secondary)",
                  }}
                >
                  清除
                </button>
              )}
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <label className="space-y-1 text-xs">
                <div className="flex justify-between">
                  <span style={{ color: "var(--text-secondary)" }}>背景模糊</span>
                  <span className="tabular-nums" style={{ color: "var(--text-tertiary)" }}>
                    {localAppearance.background_blur_px}px
                  </span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={60}
                  step={1}
                  value={localAppearance.background_blur_px}
                  onChange={(e) =>
                    void updateLocalAppearance(
                      { background_blur_px: Number(e.target.value) },
                      { debounceMs: 200 },
                    ).catch(() => {})
                  }
                  className="w-full accent-[var(--accent)]"
                />
              </label>

              <label className="space-y-1 text-xs">
                <div className="flex justify-between">
                  <span style={{ color: "var(--text-secondary)" }}>背景遮罩</span>
                  <span className="tabular-nums" style={{ color: "var(--text-tertiary)" }}>
                    {Math.round(localAppearance.background_dim_opacity * 100)}%
                  </span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.01}
                  value={localAppearance.background_dim_opacity}
                  onChange={(e) =>
                    void updateLocalAppearance(
                      { background_dim_opacity: Number(e.target.value) },
                      { debounceMs: 200 },
                    ).catch(() => {})
                  }
                  className="w-full accent-[var(--accent)]"
                />
              </label>

              <label className="space-y-1 text-xs">
                <div className="flex justify-between">
                  <span style={{ color: "var(--text-secondary)" }}>窗口不透明度</span>
                  <span className="tabular-nums" style={{ color: "var(--text-tertiary)" }}>
                    {Math.round(localAppearance.window_opacity * 100)}%
                  </span>
                </div>
                <input
                  type="range"
                  min={0.35}
                  max={1}
                  step={0.01}
                  value={localAppearance.window_opacity}
                  onChange={(e) =>
                    void updateLocalAppearance(
                      { window_opacity: Number(e.target.value) },
                      { debounceMs: 200 },
                    ).catch(() => {})
                  }
                  className="w-full accent-[var(--accent)]"
                />
              </label>
            </div>
          </section>

          {/* Corner radius, font scale, density */}
          <section
            className="grid grid-cols-1 gap-4 pt-4 sm:grid-cols-3"
            style={{ borderTop: "1px solid var(--border-subtle)" }}
          >
            <div className="space-y-2">
              <span
                className="block text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                圆角风格
              </span>
              <div className="flex gap-1">
                {CORNER_OPTIONS.map((opt) => {
                  const active = theme.corner_radius === opt.value;
                  return (
                    <button
                      key={opt.value}
                      type="button"
                      aria-pressed={active}
                      onClick={() =>
                        void updateTheme({ corner_radius: opt.value }).catch(() => {})
                      }
                      className="dida-transition flex-1 border py-1.5 text-xs font-medium"
                      style={{
                        borderRadius: "var(--radius-control)",
                        borderColor: active ? "var(--accent)" : "var(--border-subtle)",
                        backgroundColor: active ? "var(--accent-soft)" : "var(--bg-elevated)",
                        color: active ? "var(--accent)" : "var(--text-secondary)",
                      }}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="space-y-2">
              <span
                className="block text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                界面密度
              </span>
              <div className="flex gap-1">
                {DENSITY_OPTIONS.map((opt) => {
                  const active = theme.density === opt.value;
                  return (
                    <button
                      key={opt.value}
                      type="button"
                      aria-pressed={active}
                      onClick={() =>
                        void updateTheme({ density: opt.value }).catch(() => {})
                      }
                      className="dida-transition flex-1 border py-1.5 text-xs font-medium"
                      style={{
                        borderRadius: "var(--radius-control)",
                        borderColor: active ? "var(--accent)" : "var(--border-subtle)",
                        backgroundColor: active ? "var(--accent-soft)" : "var(--bg-elevated)",
                        color: active ? "var(--accent)" : "var(--text-secondary)",
                      }}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>
            </div>

            <label className="space-y-2 text-xs">
              <div className="flex justify-between font-semibold">
                <span style={{ color: "var(--text-primary)" }}>字体缩放</span>
                <span className="tabular-nums" style={{ color: "var(--text-tertiary)" }}>
                  {Math.round(theme.font_scale * 100)}%
                </span>
              </div>
              <input
                type="range"
                aria-label="字体缩放"
                min={0.85}
                max={1.35}
                step={0.05}
                value={theme.font_scale}
                onChange={(e) =>
                  void updateTheme(
                    { font_scale: Number(e.target.value) },
                    { debounceMs: 200 },
                  ).catch(() => {})
                }
                className="w-full accent-[var(--accent)]"
              />
            </label>
          </section>

          {/* Module visibility toggles */}
          <section
            className="space-y-2.5 pt-4"
            style={{ borderTop: "1px solid var(--border-subtle)" }}
          >
            <h3
              className="text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              极简模块显隐
            </h3>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
              {MODULE_TOGGLES.map((item) => {
                const enabled = theme.visible_modules[item.key];
                return (
                  <button
                    key={item.key}
                    type="button"
                    role="switch"
                    aria-checked={enabled}
                    aria-label={`显示${item.label}`}
                    onClick={() => void handleToggleModule(item.key, item.viewKey)}
                    className="dida-transition flex items-center justify-between gap-2 border p-3 text-left"
                    style={{
                      borderRadius: "var(--radius-control)",
                      borderColor: enabled ? "var(--accent)" : "var(--border-subtle)",
                      backgroundColor: enabled ? "var(--accent-soft)" : "var(--bg-elevated)",
                    }}
                  >
                    <div className="min-w-0">
                      <p
                        className="text-xs font-semibold"
                        style={{ color: "var(--text-primary)" }}
                      >
                        {item.label}
                      </p>
                      <p
                        className="mt-0.5 truncate text-[0.6875rem]"
                        style={{ color: "var(--text-tertiary)" }}
                      >
                        {item.description}
                      </p>
                    </div>
                    <span
                      className="flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 transition-colors"
                      style={{
                        backgroundColor: enabled ? "var(--accent)" : "var(--border-strong)",
                      }}
                    >
                      <span
                        className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                        style={{
                          transform: enabled ? "translateX(16px)" : "translateX(0)",
                        }}
                      />
                    </span>
                  </button>
                );
              })}
            </div>
          </section>

          {/* theme.json export / import */}
          <section
            className="space-y-2.5 pt-4"
            style={{ borderTop: "1px solid var(--border-subtle)" }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3
                className="text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                theme.json 导入 / 导出
              </h3>
              <div className="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => void handleExport()}
                  className="dida-transition inline-flex items-center gap-1 border px-2.5 py-1 text-xs font-medium"
                  style={{
                    borderRadius: "var(--radius-control)",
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
                  onClick={() => void handleImport()}
                  className="dida-transition inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-white"
                  style={{
                    borderRadius: "var(--radius-control)",
                    backgroundColor: "var(--accent)",
                  }}
                >
                  <Upload size={12} />
                  导入 theme.json
                </button>
                {jsonText.trim() && (
                  <button
                    type="button"
                    onClick={handleDownload}
                    className="dida-transition border px-2.5 py-1 text-xs font-medium"
                    style={{
                      borderRadius: "var(--radius-control)",
                      borderColor: "var(--border-subtle)",
                      backgroundColor: "var(--bg-hover)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    下载文件
                  </button>
                )}
                <label
                  className="dida-transition cursor-pointer border px-2.5 py-1 text-xs font-medium"
                  style={{
                    borderRadius: "var(--radius-control)",
                    borderColor: "var(--border-subtle)",
                    backgroundColor: "var(--bg-hover)",
                    color: "var(--text-secondary)",
                  }}
                >
                  选择文件
                  <input
                    type="file"
                    accept=".json,application/json"
                    onChange={handleFilePick}
                    className="hidden"
                  />
                </label>
              </div>
            </div>

            {statusMessage && (
              <div
                className="flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs"
                style={{
                  backgroundColor: "var(--accent-soft)",
                  color: "var(--accent)",
                }}
              >
                <CheckCircle2 size={13} />
                {statusMessage}
              </div>
            )}

            {jsonError && (
              <div
                role="alert"
                className="rounded-xl bg-rose-500/10 px-3 py-1.5 text-xs text-rose-500"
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
              rows={5}
              placeholder='点击「导出 theme.json」生成可迁移的主题配置，或粘贴 JSON 后点击「导入 theme.json」...'
              className="control-surface w-full resize-y px-3 py-2 font-mono text-xs"
            />
          </section>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
