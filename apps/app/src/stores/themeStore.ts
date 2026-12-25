import { convertFileSrc } from "@tauri-apps/api/core";
import { create } from "zustand";
import {
  api,
  hasTauriRuntime,
  type CornerRadius,
  type Density,
  type LocalAppearanceConfig,
  type ThemeConfig,
  type ThemePreset,
} from "../lib/api";

export const THEME_PRESETS: ThemePreset[] = [
  {
    id: "mist-light",
    name: "晨雾白",
    color_mode: "light",
    accent_color: "#3b82f6",
    surface_bg: "#f6f8fb",
    card_bg: "rgba(255, 255, 255, 0.78)",
    text_primary: "#0f172a",
    text_secondary: "#475569",
    corner_radius: "standard",
    density: "comfortable",
  },
  {
    id: "obsidian-dark",
    name: "黑曜玻璃",
    color_mode: "dark",
    accent_color: "#6366f1",
    surface_bg: "#0b0f17",
    card_bg: "rgba(20, 26, 38, 0.76)",
    text_primary: "#f8fafc",
    text_secondary: "#94a3b8",
    corner_radius: "standard",
    density: "comfortable",
  },
  {
    id: "sky-gray",
    name: "晴空浅灰",
    color_mode: "light",
    accent_color: "#0ea5e9",
    surface_bg: "#eef2f6",
    card_bg: "rgba(255, 255, 255, 0.72)",
    text_primary: "#1e293b",
    text_secondary: "#64748b",
    corner_radius: "standard",
    density: "comfortable",
  },
  {
    id: "warm-paper",
    name: "暖纸护眼",
    color_mode: "light",
    accent_color: "#d97706",
    surface_bg: "#f7f3e9",
    card_bg: "rgba(255, 252, 245, 0.82)",
    text_primary: "#292524",
    text_secondary: "#57534e",
    corner_radius: "standard",
    density: "comfortable",
  },
  {
    id: "sage-glass",
    name: "森绿通透",
    color_mode: "light",
    accent_color: "#10b981",
    surface_bg: "#eef6f2",
    card_bg: "rgba(255, 255, 255, 0.74)",
    text_primary: "#142922",
    text_secondary: "#4d6b5f",
    corner_radius: "standard",
    density: "comfortable",
  },
];

export const DEFAULT_THEME_CONFIG: ThemeConfig = {
  preset_id: "mist-light",
  color_mode: "system",
  accent_color: "#3b82f6",
  corner_radius: "standard",
  font_scale: 1.0,
  density: "comfortable",
  visible_modules: {
    today: true,
    next_7_days: true,
    calendar: true,
    eisenhower: true,
    habits: true,
    pomodoro: true,
  },
};

export const DEFAULT_LOCAL_APPEARANCE: LocalAppearanceConfig = {
  background_image_path: null,
  background_blur_px: 12,
  background_dim_opacity: 0.15,
  window_opacity: 0.92,
  widget_styles: {},
};

const RADIUS_TOKENS: Record<CornerRadius, { card: string; control: string }> = {
  sharp: { card: "8px", control: "6px" },
  standard: { card: "14px", control: "10px" },
  rounded: { card: "18px", control: "12px" },
};

const DENSITY_TOKENS: Record<
  Density,
  { gap: string; pad: string; rowPy: string }
> = {
  compact: { gap: "8px", pad: "14px", rowPy: "7px" },
  comfortable: { gap: "12px", pad: "20px", rowPy: "10px" },
};

function hexToRgbTuple(hex: string): string {
  const cleaned = hex.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(cleaned)) {
    return "59, 130, 246";
  }
  const r = parseInt(cleaned.slice(0, 2), 16);
  const g = parseInt(cleaned.slice(2, 4), 16);
  const b = parseInt(cleaned.slice(4, 6), 16);
  return `${r}, ${g}, ${b}`;
}

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return Math.min(max, Math.max(min, value));
}

function surfaceWithOpacity(hex: string, opacity: number): string {
  const rgb = hexToRgbTuple(hex);
  return `rgba(${rgb}, ${opacity.toFixed(3)})`;
}

function resolveColorMode(colorMode: ThemeConfig["color_mode"]): "light" | "dark" {
  if (colorMode === "dark" || colorMode === "light") {
    return colorMode;
  }
  if (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches
  ) {
    return "dark";
  }
  return "light";
}

function resolvePreset(theme: ThemeConfig): ThemePreset {
  const byId = THEME_PRESETS.find((preset) => preset.id === theme.preset_id);
  if (byId) return byId;
  return resolveColorMode(theme.color_mode) === "dark"
    ? THEME_PRESETS[1]
    : THEME_PRESETS[0];
}

export function resolveWallpaperCssValue(path: string | null): string {
  const trimmed = path?.trim();
  if (!trimmed) return "none";
  if (
    trimmed.startsWith("http://") ||
    trimmed.startsWith("https://") ||
    trimmed.startsWith("data:") ||
    trimmed.startsWith("asset:")
  ) {
    return `url("${trimmed.replace(/"/g, '\\"')}")`;
  }
  const resolved = hasTauriRuntime() ? convertFileSrc(trimmed) : trimmed;
  return `url("${resolved.replace(/"/g, '\\"')}")`;
}

export function applyCssTokensToRoot(
  theme: ThemeConfig,
  localAppearance: LocalAppearanceConfig,
): void {
  if (typeof document === "undefined") return;

  const root = document.documentElement;
  const preset = resolvePreset(theme);
  const resolvedMode = resolveColorMode(theme.color_mode);
  const isDark = resolvedMode === "dark";
  const palettePreset =
    preset.color_mode === resolvedMode
      ? preset
      : isDark
        ? THEME_PRESETS.find((item) => item.id === "obsidian-dark") ?? THEME_PRESETS[1]
        : THEME_PRESETS.find((item) => item.id === "mist-light") ?? THEME_PRESETS[0];
  const radius = RADIUS_TOKENS[theme.corner_radius] ?? RADIUS_TOKENS.standard;
  const density = DENSITY_TOKENS[theme.density] ?? DENSITY_TOKENS.comfortable;
  const fontScale = clamp(theme.font_scale, 0.85, 1.35);
  const windowOpacity = clamp(localAppearance.window_opacity, 0, 1);
  const blurPx = clamp(localAppearance.background_blur_px, 0, 100);
  const dimOpacity = clamp(localAppearance.background_dim_opacity, 0, 1);
  const accentRgb = hexToRgbTuple(theme.accent_color);

  root.setAttribute("data-theme", palettePreset.id);
  root.setAttribute("data-preset-id", preset.id);
  root.setAttribute("data-color-mode", resolvedMode);
  root.setAttribute("data-density", theme.density);
  root.setAttribute("data-corner-radius", theme.corner_radius);

  root.style.setProperty(
    "--bg-surface",
    surfaceWithOpacity(palettePreset.surface_bg, Math.max(0.35, windowOpacity)),
  );
  root.style.setProperty("--bg-surface-solid", palettePreset.surface_bg);
  root.style.setProperty("--bg-glass", palettePreset.card_bg);
  root.style.setProperty(
    "--bg-glass-strong",
    isDark ? "rgba(18, 24, 36, 0.90)" : "rgba(255, 255, 255, 0.90)",
  );
  root.style.setProperty(
    "--bg-elevated",
    isDark ? "rgba(30, 38, 54, 0.88)" : "rgba(255, 255, 255, 0.94)",
  );
  root.style.setProperty(
    "--bg-hover",
    isDark ? "rgba(248, 250, 252, 0.06)" : "rgba(15, 23, 42, 0.045)",
  );
  root.style.setProperty(
    "--border-subtle",
    isDark ? "rgba(248, 250, 252, 0.09)" : "rgba(15, 23, 42, 0.08)",
  );
  root.style.setProperty(
    "--border-strong",
    isDark ? "rgba(248, 250, 252, 0.16)" : "rgba(15, 23, 42, 0.14)",
  );
  root.style.setProperty("--text-primary", palettePreset.text_primary);
  root.style.setProperty("--text-secondary", palettePreset.text_secondary);
  root.style.setProperty(
    "--text-tertiary",
    isDark ? "#64748b" : palettePreset.text_secondary,
  );
  root.style.setProperty("--blur-radius", `${Math.max(12, Math.round(blurPx * 0.8 + 10))}px`);
  root.style.setProperty("--accent", theme.accent_color);
  root.style.setProperty("--accent-rgb", accentRgb);
  root.style.setProperty("--accent-soft", `rgba(${accentRgb}, 0.14)`);
  root.style.setProperty("--radius-card", radius.card);
  root.style.setProperty("--radius-control", radius.control);
  root.style.setProperty("--density-gap", density.gap);
  root.style.setProperty("--density-pad", density.pad);
  root.style.setProperty("--density-row-py", density.rowPy);
  root.style.setProperty("--font-scale", String(fontScale));
  root.style.setProperty("--window-opacity", String(windowOpacity));
  root.style.setProperty(
    "--bg-image",
    resolveWallpaperCssValue(localAppearance.background_image_path),
  );
  root.style.setProperty("--bg-blur-px", `${blurPx}px`);
  root.style.setProperty("--bg-dim-opacity", String(dimOpacity));
}

export interface ThemeStoreState {
  theme: ThemeConfig;
  localAppearance: LocalAppearanceConfig;
  presets: ThemePreset[];
  loaded: boolean;
  loading: boolean;
  error: string | null;
  loadAppearance: () => Promise<void>;
  applyCssTokens: (
    themeOverride?: ThemeConfig,
    localOverride?: LocalAppearanceConfig,
  ) => void;
  updateTheme: (
    patch: Partial<ThemeConfig> | ((prev: ThemeConfig) => ThemeConfig),
  ) => Promise<ThemeConfig>;
  applyPreset: (
    presetId: string,
    preserveModules?: boolean,
  ) => Promise<ThemeConfig>;
  updateLocalAppearance: (
    patch:
      | Partial<LocalAppearanceConfig>
      | ((prev: LocalAppearanceConfig) => LocalAppearanceConfig),
  ) => Promise<LocalAppearanceConfig>;
  importThemeJson: (raw: string) => Promise<ThemeConfig>;
  exportThemeJson: () => Promise<string>;
}

export const useThemeStore = create<ThemeStoreState>((set, get) => ({
  theme: DEFAULT_THEME_CONFIG,
  localAppearance: DEFAULT_LOCAL_APPEARANCE,
  presets: THEME_PRESETS,
  loaded: false,
  loading: false,
  error: null,

  loadAppearance: async () => {
    set({ loading: true, error: null });
    try {
      const [theme, localAppearance] = await Promise.all([
        api.themeGet(),
        api.localAppearanceGet(),
      ]);
      applyCssTokensToRoot(theme, localAppearance);
      set({ theme, localAppearance, loaded: true, loading: false });
    } catch (err) {
      applyCssTokensToRoot(get().theme, get().localAppearance);
      set({
        loading: false,
        loaded: true,
        error: err instanceof Error ? err.message : String(err),
      });
    }
  },

  applyCssTokens: (themeOverride, localOverride) => {
    applyCssTokensToRoot(
      themeOverride ?? get().theme,
      localOverride ?? get().localAppearance,
    );
  },

  updateTheme: async (patch) => {
    const prev = get().theme;
    const nextRaw = typeof patch === "function" ? patch(prev) : { ...prev, ...patch };
    const next: ThemeConfig = {
      ...nextRaw,
      font_scale: clamp(nextRaw.font_scale, 0.85, 1.35),
      visible_modules: { ...prev.visible_modules, ...nextRaw.visible_modules },
    };
    set({ theme: next, error: null });
    applyCssTokensToRoot(next, get().localAppearance);
    try {
      const saved = await api.themeSave(next);
      set({ theme: saved });
      applyCssTokensToRoot(saved, get().localAppearance);
      return saved;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      set({ error: message });
      throw err;
    }
  },

  applyPreset: async (presetId, preserveModules = true) => {
    const preset = THEME_PRESETS.find((item) => item.id === presetId);
    if (!preset) {
      throw new Error(`未知主题预设: ${presetId}`);
    }
    const prev = get().theme;
    return get().updateTheme({
      preset_id: preset.id,
      color_mode: preset.color_mode,
      accent_color: preset.accent_color,
      corner_radius: preset.corner_radius,
      density: preset.density,
      visible_modules: preserveModules
        ? { ...prev.visible_modules }
        : { ...DEFAULT_THEME_CONFIG.visible_modules },
    });
  },

  updateLocalAppearance: async (patch) => {
    const prev = get().localAppearance;
    const nextRaw = typeof patch === "function" ? patch(prev) : { ...prev, ...patch };
    const next: LocalAppearanceConfig = {
      ...nextRaw,
      background_blur_px: clamp(nextRaw.background_blur_px, 0, 100),
      background_dim_opacity: clamp(nextRaw.background_dim_opacity, 0, 1),
      window_opacity: clamp(nextRaw.window_opacity, 0, 1),
      widget_styles: { ...prev.widget_styles, ...nextRaw.widget_styles },
    };
    set({ localAppearance: next, error: null });
    applyCssTokensToRoot(get().theme, next);
    try {
      const saved = await api.localAppearanceSave(next);
      set({ localAppearance: saved });
      applyCssTokensToRoot(get().theme, saved);
      return saved;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      set({ error: message });
      throw err;
    }
  },

  importThemeJson: async (raw) => {
    set({ error: null });
    try {
      const saved = await api.themeImportJson(raw);
      set({ theme: saved });
      applyCssTokensToRoot(saved, get().localAppearance);
      return saved;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      set({ error: message });
      throw err;
    }
  },

  exportThemeJson: async () => {
    set({ error: null });
    try {
      return await api.themeExportJson();
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      set({ error: message });
      throw err;
    }
  },
}));
