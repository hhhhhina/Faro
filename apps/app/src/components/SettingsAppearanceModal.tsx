import { useCallback, useEffect, useState, type ChangeEvent, type MouseEvent } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  BellRing,
  Brain,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Database,
  Download,
  Image as ImageIcon,
  LayoutGrid,
  Monitor,
  Moon,
  Palette,
  PanelLeft,
  SlidersHorizontal,
  Sparkles,
  Sun,
  Upload,
  X,
} from "lucide-react";
import type {
  AmbientMode,
  AnimationLevel,
  CalendarDefaultMode,
  ColorMode,
  CornerRadius,
  Density,
  DeskCalendarMode,
  GlassStyle,
  SidebarMode,
  VisibleModules,
} from "../lib/api";
import { useBackHandler } from "../hooks/useBackHandler";
import { useAppStore } from "../stores/appStore";
import { usePreferencesStore } from "../stores/preferencesStore";
import { useThemeStore } from "../stores/themeStore";
import { AmbientBackdrop } from "./AmbientBackdrop";
import { SPRING_LIQUID, SPRING_SNAPPY } from "./MotionPrimitives";
import { SettingsAiMemoryTab } from "./SettingsAiMemoryTab";
import { SettingsBackupTab } from "./SettingsBackupTab";
import { SettingsDesktopTab } from "./SettingsDesktopTab";
import { SettingsSyncTab } from "./SettingsSyncTab";

type SettingsTabId = "appearance" | "desktop" | "data" | "ai_memory";

const SETTINGS_TABS: Array<{
  id: SettingsTabId;
  label: string;
  subtitle: string;
  icon: typeof Palette;
}> = [
  { id: "appearance", label: "外观与动效", subtitle: "材质、动效与主页日历", icon: Palette },
  { id: "desktop", label: "提醒与个性化", subtitle: "弹窗、音效、模板与偏好", icon: BellRing },
  { id: "data", label: "数据与同步", subtitle: "多端同步与备份", icon: Database },
  { id: "ai_memory", label: "AI 与记忆", subtitle: "简报、MCP 与单点 AI", icon: Brain },
];

const ANIMATION_LEVEL_OPTIONS: Array<{
  value: AnimationLevel;
  label: string;
  desc: string;
}> = [
  { value: "smooth", label: "丝滑流畅", desc: "流体弹簧与折光翻页" },
  { value: "vivid", label: "炫酷景深", desc: "更强 3D 景深与弹性过渡" },
  { value: "minimal", label: "极简轻动效", desc: "轻柔淡变，极致省电" },
];

const DESK_CALENDAR_MODE_OPTIONS: Array<{
  value: DeskCalendarMode;
  label: string;
}> = [
  { value: "day", label: "大数字（一页一天）" },
  { value: "month", label: "小数字（一页一月）" },
];

const CALENDAR_DEFAULT_VIEW_OPTIONS: Array<{
  value: CalendarDefaultMode;
  label: string;
}> = [
  { value: "day", label: "日" },
  { value: "week", label: "周" },
  { value: "month", label: "月" },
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

const AMBIENT_MODE_OPTIONS: Array<{
  value: AmbientMode;
  label: string;
  desc: string;
}> = [
  { value: "silk", label: "丝绸流光", desc: "柔和光团缓流" },
  { value: "aurora", label: "极光纱幕", desc: "倾斜流动极光" },
  { value: "dots", label: "静谧点阵", desc: "微点纸感聚光" },
  { value: "minimal", label: "极简纯色", desc: "零动效纯玻璃" },
];

const AMBIENT_LABEL: Record<AmbientMode, string> = {
  silk: "丝绸流光",
  aurora: "极光纱幕",
  dots: "静谧点阵",
  minimal: "极简纯色",
};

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
    description: "重要紧急矩阵管理",
  },
  {
    key: "habits",
    label: "习惯打卡",
    viewKey: "habits",
    description: "任务页右侧独立栏",
  },
  {
    key: "pomodoro",
    label: "番茄专注",
    viewKey: "pomodoro",
    description: "倒计时与心流统计",
  },
];

function normalizeAmbient(raw: string | undefined): AmbientMode {
  if (raw === "aurora" || raw === "glow") return "aurora";
  if (raw === "dots") return "dots";
  if (raw === "minimal") return "minimal";
  return "silk";
}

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
  const preferences = usePreferencesStore((s) => s.preferences);
  const updatePreferences = usePreferencesStore((s) => s.updatePreferences);
  const prefsError = usePreferencesStore((s) => s.error);
  const clearPrefsError = usePreferencesStore((s) => s.clearError);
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
  const [themeJsonOpen, setThemeJsonOpen] = useState(false);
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

  useBackHandler(isOpen, handleClose, "settings-modal");

  useEffect(() => {
    return () => {
      void useThemeStore.getState().flushPendingSaves();
    };
  }, []);

  useEffect(() => {
    if (!isOpen) return;
    void usePreferencesStore.getState().loadAll().catch(() => {});
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        handleClose();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isOpen, handleClose]);

  const currentAmbient = normalizeAmbient(theme.ambient_mode);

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
        // Fall through if View Transition is unavailable.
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
    setThemeJsonOpen(true);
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
        setThemeJsonOpen(true);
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
            className="glass-drawer flex h-[min(660px,90vh)] w-[min(860px,96vw)] flex-col overflow-hidden sm:flex-row"
            style={{
              borderRadius: "var(--radius-card)",
              border: "1px solid var(--glass-border-rim)",
            }}
          >
            {/* Left fixed narrow navigation rail (collapses to top strip on narrow mobile) */}
            <aside
              className="flex shrink-0 flex-col justify-between sm:w-[176px]"
              style={{
                borderBottom: "1px solid var(--border-subtle)",
                backgroundColor: "var(--bg-glass)",
              }}
            >
              <div className="flex flex-col gap-3 p-3.5 sm:h-full sm:border-r sm:border-b-0 sm:p-4" style={{ borderColor: "var(--border-subtle)" }}>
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
                    <div className="min-w-0">
                      <h2
                        className="truncate text-[14px] font-semibold leading-tight"
                        style={{ color: "var(--text-primary)" }}
                      >
                        设置中心
                      </h2>
                      <p
                        className="hidden truncate text-[11px] sm:block"
                        style={{ color: "var(--text-tertiary)" }}
                      >
                        液态玻璃 · 同步备份
                      </p>
                    </div>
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
                        className="faro-transition cloudy-press relative z-0 flex flex-1 items-center justify-center gap-2 rounded-xl px-2.5 py-2 text-left sm:flex-none sm:justify-start sm:px-3 sm:py-2.5"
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
                        <Icon size={15} className="shrink-0" />
                        <div className="min-w-0">
                          <span className="block truncate text-[12px] font-semibold leading-tight">
                            {tab.label}
                          </span>
                          <span
                            className="hidden truncate text-[10px] sm:block"
                            style={{ color: "var(--text-tertiary)" }}
                          >
                            {tab.subtitle}
                          </span>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>
            </aside>

            {/* Right content pane */}
            <div className="flex min-h-0 min-w-0 flex-1 flex-col">
              {/* Stable top header bar */}
              <header
                className="hidden h-[52px] shrink-0 items-center justify-between px-5 sm:flex"
                style={{ borderBottom: "1px solid var(--border-subtle)" }}
              >
                <div>
                  <h3
                    className="text-[14px] font-semibold"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {SETTINGS_TABS.find((t) => t.id === activeTab)?.label}
                  </h3>
                  <p className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                    {activeTab === "appearance"
                      ? "液态玻璃外观、动效强度、主页日历与内容字号"
                      : activeTab === "desktop"
                        ? "提醒通道、音效与模板、专注与新建任务偏好及设备设置"
                        : activeTab === "ai_memory"
                          ? "Faro 记忆灯塔、BYOA MCP 网关与可选本机单点 AI"
                          : "局域网 / WebDAV 端到端加密同步、数据导入导出与主题迁移"}
                  </p>
                </div>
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

              {/* Scrollable body */}
              <div className="custom-scrollbar flex-1 overflow-y-auto px-4 py-4 sm:px-5">
                <motion.div
                  key={activeTab}
                  initial={{ opacity: 0, y: 5 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
                  className="space-y-4"
                >
                  {activeTab === "desktop" && <SettingsDesktopTab />}

                  {activeTab === "ai_memory" && <SettingsAiMemoryTab />}

                  {activeTab === "data" && (
                    <div className="space-y-5">
                      {/* Section 1: Sync */}
                      <section
                        data-testid="settings-data-sync-section"
                        className="glass-surface space-y-3 rounded-2xl p-4"
                      >
                        <div className="flex items-center justify-between gap-2 pb-2" style={{ borderBottom: "1px solid var(--border-subtle)" }}>
                          <h4
                            className="text-[13px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            多端双向加密同步
                          </h4>
                          <span className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                            局域网直连 · WebDAV 兜底
                          </span>
                        </div>
                        <SettingsSyncTab />
                      </section>

                      {/* Section 2: Import & Backup */}
                      <section
                        data-testid="settings-data-backup-section"
                        className="glass-surface space-y-3 rounded-2xl p-4"
                      >
                        <div className="flex items-center justify-between gap-2 pb-2" style={{ borderBottom: "1px solid var(--border-subtle)" }}>
                          <h4
                            className="text-[13px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            数据导入与全量备份
                          </h4>
                          <span className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                            滴答 CSV · ICS 日历 · JSON 快照
                          </span>
                        </div>
                        <SettingsBackupTab />
                      </section>

                      {/* Section 3: Collapsible theme.json */}
                      <section
                        data-testid="settings-theme-json-section"
                        className="glass-surface rounded-2xl p-4"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <button
                            type="button"
                            onClick={() => setThemeJsonOpen((prev) => !prev)}
                            className="flex items-center gap-1.5 text-[13px] font-semibold"
                            style={{ color: "var(--text-primary)" }}
                          >
                            {themeJsonOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                            <span>theme.json 主题配置导入 / 导出</span>
                          </button>
                          <div className="flex flex-wrap items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => void handleExport()}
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
                              onClick={() => {
                                setThemeJsonOpen(true);
                                void handleImport();
                              }}
                              className="faro-transition cloudy-press inline-flex h-[30px] items-center gap-1 rounded-lg px-2.5 text-[12px] font-medium text-white"
                              style={{ backgroundColor: "var(--accent)" }}
                            >
                              <Upload size={12} />
                              导入 theme.json
                            </button>
                            {jsonText.trim() && (
                              <button
                                type="button"
                                onClick={handleDownload}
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
                                onChange={handleFilePick}
                                className="hidden"
                              />
                            </label>
                          </div>
                        </div>

                        {statusMessage && (
                          <div
                            className="mt-2.5 flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-[12px]"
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
                            className="mt-2.5 rounded-xl bg-rose-500/10 px-3 py-1.5 text-[12px] text-rose-500"
                          >
                            {jsonError}
                          </div>
                        )}

                        {themeJsonOpen && (
                          <textarea
                            aria-label="theme.json 内容"
                            value={jsonText}
                            onChange={(e) => {
                              setJsonText(e.target.value);
                              if (jsonError) setJsonError(null);
                            }}
                            rows={4}
                            placeholder='点击「导出 theme.json」生成可迁移的主题配置，或粘贴 JSON 后点击「导入 theme.json」...'
                            className="control-surface mt-2.5 w-full resize-y px-3 py-2 font-mono text-[12px]"
                          />
                        )}
                      </section>
                    </div>
                  )}

                  {activeTab === "appearance" && (
                    <>
                      {themeError && (
                        <div
                          role="alert"
                          data-testid="appearance-error-banner"
                          className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-[12px]"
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

                      {prefsError && (
                        <div
                          role="alert"
                          data-testid="preferences-error-banner"
                          className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-[12px]"
                          style={{
                            borderColor: "rgba(239, 68, 68, 0.35)",
                            backgroundColor: "rgba(239, 68, 68, 0.12)",
                            color: "#ef4444",
                          }}
                        >
                          <span>偏好设置保存失败：{prefsError}</span>
                          <button
                            type="button"
                            aria-label="关闭偏好设置错误提示"
                            onClick={clearPrefsError}
                            className="rounded p-0.5 hover:bg-black/10"
                          >
                            <X size={13} />
                          </button>
                        </div>
                      )}

                      {/* Live optical material, ambient & scalable typography preview */}
                      <section
                        aria-label="实时外观预览"
                        className="relative overflow-hidden rounded-2xl border p-4"
                        style={{
                          borderColor: "var(--glass-border-rim)",
                          backgroundColor: "var(--bg-surface-solid)",
                        }}
                      >
                        <AmbientBackdrop mode={currentAmbient} />
                        <div className="glass-card relative z-10 flex items-center justify-between gap-3 px-4 py-3">
                          <div className="min-w-0">
                            <p
                              className="faro-content-text truncate font-semibold leading-snug"
                              style={{ color: "var(--text-primary)" }}
                            >
                              {(theme.glass_style ?? "liquid") === "liquid"
                                ? "液态玻璃 · 光学折射预览"
                                : "柔和毛玻璃 · 哑光雾面预览"}
                            </p>
                            <p
                              className="mt-0.5 text-[11px]"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              氛围：{AMBIENT_LABEL[currentAmbient]} · 模糊{" "}
                              {localAppearance.background_blur_px}px · 字号{" "}
                              {Math.round(theme.font_scale * 100)}%
                            </p>
                          </div>
                          <span
                            className="liquid-pill shrink-0 px-3 py-1.5 text-[12px] font-semibold"
                            style={{ color: "var(--accent)" }}
                          >
                            强调色光泽
                          </span>
                        </div>
                      </section>

                      {/* Card 1: Theme & Accent */}
                      <section className="glass-surface space-y-3 rounded-2xl p-4">
                        <h4
                          className="flex items-center gap-1.5 text-[12px] font-semibold"
                          style={{ color: "var(--text-primary)" }}
                        >
                          <Palette size={13} style={{ color: "var(--accent)" }} />
                          主题与色彩
                        </h4>
                        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                          <div className="space-y-1.5">
                            <span
                              className="block text-[11px] font-medium"
                              style={{ color: "var(--text-secondary)" }}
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
                                      color: active
                                        ? "var(--accent)"
                                        : "var(--text-secondary)",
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

                          <div className="space-y-1.5">
                            <span
                              className="block text-[11px] font-medium"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              强调色
                            </span>
                            <div className="flex h-[36px] items-center gap-2">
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
                        </div>
                      </section>

                      {/* Card 2: Glass Material, 4-mode Ambient & Local Wallpaper */}
                      <section className="glass-surface space-y-3.5 rounded-2xl p-4">
                        <h4
                          className="flex items-center gap-1.5 text-[12px] font-semibold"
                          style={{ color: "var(--text-primary)" }}
                        >
                          <Sparkles size={13} style={{ color: "var(--accent)" }} />
                          材质与动态氛围
                        </h4>

                        <div className="space-y-1.5">
                          <span
                            className="block text-[11px] font-medium"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            玻璃材质
                          </span>
                          <div
                            className="flex h-[36px] max-w-[300px] gap-1 rounded-full p-1"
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
                                    void updateTheme({ glass_style: opt.value }).catch(
                                      () => {},
                                    )
                                  }
                                  className="faro-transition cloudy-press relative z-0 flex-1 rounded-full text-[12px] font-medium"
                                  style={{
                                    color: active
                                      ? "var(--accent)"
                                      : "var(--text-secondary)",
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

                        <div className="space-y-1.5">
                          <span
                            className="block text-[11px] font-medium"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            氛围背景
                          </span>
                          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                            {AMBIENT_MODE_OPTIONS.map((opt) => {
                              const active = currentAmbient === opt.value;
                              return (
                                <button
                                  key={opt.value}
                                  type="button"
                                  aria-pressed={active}
                                  onClick={() =>
                                    void updateTheme({ ambient_mode: opt.value }).catch(
                                      () => {},
                                    )
                                  }
                                  className="faro-transition cloudy-press relative z-0 flex h-[54px] flex-col items-start justify-center rounded-xl border px-3 text-left"
                                  style={{
                                    borderColor: active
                                      ? "var(--accent)"
                                      : "var(--border-subtle)",
                                    backgroundColor: active
                                      ? "var(--accent-soft)"
                                      : "var(--bg-elevated)",
                                  }}
                                >
                                  <span
                                    className="text-[12px] font-semibold leading-tight"
                                    style={{
                                      color: active
                                        ? "var(--accent)"
                                        : "var(--text-primary)",
                                    }}
                                  >
                                    {opt.label}
                                  </span>
                                  <span
                                    className="mt-0.5 text-[10px]"
                                    style={{ color: "var(--text-tertiary)" }}
                                  >
                                    {opt.desc}
                                  </span>
                                </button>
                              );
                            })}
                          </div>
                        </div>

                        {/* Local wallpaper + translucency sliders */}
                        <div
                          className="space-y-2.5 pt-3"
                          style={{ borderTop: "1px solid var(--border-subtle)" }}
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span
                              className="flex items-center gap-1.5 text-[11px] font-medium"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              <ImageIcon size={12} style={{ color: "var(--accent)" }} />
                              本机壁纸与通透度（仅本机生效）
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
                                if (e.key === "Enter") commitWallpaper(wallpaperDraft);
                              }}
                              placeholder="输入本地图片路径或 URL（留空使用原生玻璃透底）"
                              className="control-surface h-[34px] min-w-0 flex-1 px-3 text-[12px]"
                            />
                            {wallpaperDraft && (
                              <button
                                type="button"
                                onClick={() => {
                                  setWallpaperDraft("");
                                  commitWallpaper("");
                                }}
                                className="faro-transition h-[34px] rounded-lg px-3 text-[12px]"
                                style={{
                                  backgroundColor: "var(--bg-hover)",
                                  color: "var(--text-secondary)",
                                }}
                              >
                                清除
                              </button>
                            )}
                          </div>

                          <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                            <label className="space-y-1 text-[12px]">
                              <div className="flex justify-between">
                                <span style={{ color: "var(--text-secondary)" }}>
                                  背景模糊
                                </span>
                                <span
                                  className="tabular-nums"
                                  style={{ color: "var(--text-tertiary)" }}
                                >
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

                            <label className="space-y-1 text-[12px]">
                              <div className="flex justify-between">
                                <span style={{ color: "var(--text-secondary)" }}>
                                  壁纸遮罩
                                </span>
                                <span
                                  className="tabular-nums"
                                  style={{ color: "var(--text-tertiary)" }}
                                >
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

                            <label className="space-y-1 text-[12px]">
                              <div className="flex justify-between">
                                <span style={{ color: "var(--text-secondary)" }}>
                                  窗口不透明度
                                </span>
                                <span
                                  className="tabular-nums"
                                  style={{ color: "var(--text-tertiary)" }}
                                >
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
                        </div>
                      </section>

                      {/* Card 3: Layout, Sidebar & Stable Font Scale */}
                      <section className="glass-surface space-y-3.5 rounded-2xl p-4">
                        <h4
                          className="flex items-center gap-1.5 text-[12px] font-semibold"
                          style={{ color: "var(--text-primary)" }}
                        >
                          <PanelLeft size={13} style={{ color: "var(--accent)" }} />
                          布局与阅读字号
                        </h4>

                        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                          <div className="space-y-1.5">
                            <span
                              className="block text-[11px] font-medium"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              侧边栏形态（仅本机生效）
                            </span>
                            <div
                              className="flex h-[36px] gap-1 rounded-full p-1"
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
                                      void updateLocalAppearance({
                                        sidebar_mode: opt.value,
                                      }).catch(() => {})
                                    }
                                    className="faro-transition cloudy-press relative z-0 flex-1 rounded-full text-[12px] font-medium"
                                    style={{
                                      color: active
                                        ? "var(--accent)"
                                        : "var(--text-secondary)",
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

                          <label className="space-y-1.5 text-[12px]">
                            <div className="flex items-center justify-between">
                              <span
                                className="text-[11px] font-medium"
                                style={{ color: "var(--text-secondary)" }}
                              >
                                字体缩放（仅缩放内容文字，按钮固定）
                              </span>
                              <span
                                className="tabular-nums font-semibold"
                                style={{ color: "var(--accent)" }}
                              >
                                {Math.round(theme.font_scale * 100)}%
                              </span>
                            </div>
                            <div className="flex h-[36px] items-center">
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
                            </div>
                          </label>
                        </div>

                        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                          <div className="space-y-1.5">
                            <span
                              className="block text-[11px] font-medium"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              圆角风格
                            </span>
                            <div className="flex gap-1.5">
                              {CORNER_OPTIONS.map((opt) => {
                                const active = theme.corner_radius === opt.value;
                                return (
                                  <button
                                    key={opt.value}
                                    type="button"
                                    aria-pressed={active}
                                    onClick={() =>
                                      void updateTheme({ corner_radius: opt.value }).catch(
                                        () => {},
                                      )
                                    }
                                    className="faro-transition cloudy-press h-[34px] flex-1 rounded-lg border text-[12px] font-medium"
                                    style={{
                                      borderColor: active
                                        ? "var(--accent)"
                                        : "var(--border-subtle)",
                                      backgroundColor: active
                                        ? "var(--accent-soft)"
                                        : "var(--bg-elevated)",
                                      color: active
                                        ? "var(--accent)"
                                        : "var(--text-secondary)",
                                    }}
                                  >
                                    {opt.label}
                                  </button>
                                );
                              })}
                            </div>
                          </div>

                          <div className="space-y-1.5">
                            <span
                              className="block text-[11px] font-medium"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              界面密度
                            </span>
                            <div className="flex gap-1.5">
                              {DENSITY_OPTIONS.map((opt) => {
                                const active = theme.density === opt.value;
                                return (
                                  <button
                                    key={opt.value}
                                    type="button"
                                    aria-pressed={active}
                                    onClick={() =>
                                      void updateTheme({ density: opt.value }).catch(
                                        () => {},
                                      )
                                    }
                                    className="faro-transition cloudy-press h-[34px] flex-1 rounded-lg border text-[12px] font-medium"
                                    style={{
                                      borderColor: active
                                        ? "var(--accent)"
                                        : "var(--border-subtle)",
                                      backgroundColor: active
                                        ? "var(--accent-soft)"
                                        : "var(--bg-elevated)",
                                      color: active
                                        ? "var(--accent)"
                                        : "var(--text-secondary)",
                                    }}
                                  >
                                    {opt.label}
                                  </button>
                                );
                              })}
                            </div>
                          </div>
                        </div>
                      </section>

                      {/* Card 4: Motion & Home Desk Calendar */}
                      <section className="glass-surface space-y-3.5 rounded-2xl p-4">
                        <h4
                          className="flex items-center gap-1.5 text-[12px] font-semibold"
                          style={{ color: "var(--text-primary)" }}
                        >
                          <Sparkles size={13} style={{ color: "var(--accent)" }} />
                          动效与主页日历
                        </h4>

                        <div className="space-y-1.5">
                          <span
                            className="block text-[11px] font-medium"
                            style={{ color: "var(--text-secondary)" }}
                          >
                            切页与翻页动画强度
                          </span>
                          <div
                            role="radiogroup"
                            aria-label="动画强度"
                            className="grid grid-cols-1 gap-2 sm:grid-cols-3"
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
                                  className="faro-transition cloudy-press flex h-[54px] flex-col items-start justify-center rounded-xl border px-3 text-left"
                                  style={{
                                    borderColor: active
                                      ? "var(--accent)"
                                      : "var(--border-subtle)",
                                    backgroundColor: active
                                      ? "var(--accent-soft)"
                                      : "var(--bg-elevated)",
                                  }}
                                >
                                  <span
                                    className="text-[12px] font-semibold leading-tight"
                                    style={{
                                      color: active
                                        ? "var(--accent)"
                                        : "var(--text-primary)",
                                    }}
                                  >
                                    {opt.label}
                                  </span>
                                  <span
                                    className="mt-0.5 text-[10px]"
                                    style={{ color: "var(--text-tertiary)" }}
                                  >
                                    {opt.desc}
                                  </span>
                                </button>
                              );
                            })}
                          </div>
                        </div>

                        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                          <div className="space-y-1.5">
                            <span
                              className="block text-[11px] font-medium"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              主页日历默认形态
                            </span>
                            <div
                              role="radiogroup"
                              aria-label="主页日历形态"
                              className="flex gap-1.5"
                            >
                              {DESK_CALENDAR_MODE_OPTIONS.map((opt) => {
                                const active = preferences.desk_calendar_mode === opt.value;
                                return (
                                  <button
                                    key={opt.value}
                                    type="button"
                                    role="radio"
                                    aria-checked={active}
                                    onClick={() =>
                                      void updatePreferences({
                                        desk_calendar_mode: opt.value,
                                      }).catch(() => {})
                                    }
                                    className="faro-transition cloudy-press h-[34px] flex-1 rounded-lg border px-2 text-[11px] font-medium"
                                    style={{
                                      borderColor: active
                                        ? "var(--accent)"
                                        : "var(--border-subtle)",
                                      backgroundColor: active
                                        ? "var(--accent-soft)"
                                        : "var(--bg-elevated)",
                                      color: active
                                        ? "var(--accent)"
                                        : "var(--text-secondary)",
                                    }}
                                  >
                                    {opt.label}
                                  </button>
                                );
                              })}
                            </div>
                          </div>

                          <div className="space-y-1.5">
                            <span
                              className="block text-[11px] font-medium"
                              style={{ color: "var(--text-secondary)" }}
                            >
                              日历默认视图
                            </span>
                            <div className="flex items-center gap-2">
                              <div
                                role="radiogroup"
                                aria-label="日历默认视图"
                                className="flex flex-1 gap-1.5"
                              >
                                {CALENDAR_DEFAULT_VIEW_OPTIONS.map((opt) => {
                                  const active = preferences.calendar_default_mode === opt.value;
                                  return (
                                    <button
                                      key={opt.value}
                                      type="button"
                                      role="radio"
                                      aria-checked={active}
                                      onClick={() =>
                                        void updatePreferences({
                                          calendar_default_mode: opt.value,
                                        }).catch(() => {})
                                      }
                                      className="faro-transition cloudy-press h-[34px] flex-1 rounded-lg border text-[12px] font-medium"
                                      style={{
                                        borderColor: active
                                          ? "var(--accent)"
                                          : "var(--border-subtle)",
                                        backgroundColor: active
                                          ? "var(--accent-soft)"
                                          : "var(--bg-elevated)",
                                        color: active
                                          ? "var(--accent)"
                                          : "var(--text-secondary)",
                                      }}
                                    >
                                      {opt.label}
                                    </button>
                                  );
                                })}
                              </div>
                              <button
                                type="button"
                                role="switch"
                                aria-checked={preferences.calendar_show_lunar}
                                aria-label="默认显示农历"
                                onClick={() =>
                                  void updatePreferences({
                                    calendar_show_lunar: !preferences.calendar_show_lunar,
                                  }).catch(() => {})
                                }
                                className="faro-transition flex h-[34px] shrink-0 items-center gap-1.5 rounded-lg border px-2.5 text-[11px] font-medium"
                                style={{
                                  borderColor: preferences.calendar_show_lunar
                                    ? "var(--accent)"
                                    : "var(--border-subtle)",
                                  backgroundColor: preferences.calendar_show_lunar
                                    ? "var(--accent-soft)"
                                    : "var(--bg-elevated)",
                                  color: preferences.calendar_show_lunar
                                    ? "var(--accent)"
                                    : "var(--text-secondary)",
                                }}
                              >
                                <span>农历</span>
                                <span
                                  className="flex h-[16px] w-[28px] shrink-0 items-center rounded-full p-0.5 transition-colors"
                                  style={{
                                    backgroundColor: preferences.calendar_show_lunar
                                      ? "var(--accent)"
                                      : "var(--border-strong)",
                                  }}
                                >
                                  <span
                                    className="h-[12px] w-[12px] rounded-full bg-white shadow-sm transition-transform"
                                    style={{
                                      transform: preferences.calendar_show_lunar
                                        ? "translateX(12px)"
                                        : "translateX(0)",
                                    }}
                                  />
                                </span>
                              </button>
                            </div>
                          </div>
                        </div>
                      </section>

                      {/* Card 5: Module visibility toggles */}
                      <section className="glass-surface space-y-2.5 rounded-2xl p-4">
                        <h4
                          className="flex items-center gap-1.5 text-[12px] font-semibold"
                          style={{ color: "var(--text-primary)" }}
                        >
                          <LayoutGrid size={13} style={{ color: "var(--accent)" }} />
                          极简模块显隐
                        </h4>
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
                                className="faro-transition cloudy-press flex h-[56px] items-center justify-between gap-2 rounded-xl border px-3 text-left"
                                style={{
                                  borderColor: enabled
                                    ? "var(--accent)"
                                    : "var(--border-subtle)",
                                  backgroundColor: enabled
                                    ? "var(--accent-soft)"
                                    : "var(--bg-elevated)",
                                }}
                              >
                                <div className="min-w-0">
                                  <p
                                    className="text-[12px] font-semibold leading-tight"
                                    style={{ color: "var(--text-primary)" }}
                                  >
                                    {item.label}
                                  </p>
                                  <p
                                    className="mt-0.5 truncate text-[10px]"
                                    style={{ color: "var(--text-tertiary)" }}
                                  >
                                    {item.description}
                                  </p>
                                </div>
                                <span
                                  className="flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 transition-colors"
                                  style={{
                                    backgroundColor: enabled
                                      ? "var(--accent)"
                                      : "var(--border-strong)",
                                  }}
                                >
                                  <span
                                    className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                                    style={{
                                      transform: enabled
                                        ? "translateX(16px)"
                                        : "translateX(0)",
                                    }}
                                  />
                                </span>
                              </button>
                            );
                          })}
                        </div>
                      </section>
                    </>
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
