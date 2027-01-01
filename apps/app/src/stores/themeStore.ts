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
  glass_style: "liquid",
  ambient_mode: "silk",
};

export const DEFAULT_LOCAL_APPEARANCE: LocalAppearanceConfig = {
  background_image_path: null,
  background_blur_px: 16,
  background_dim_opacity: 0,
  window_opacity: 0.78,
  widget_styles: {},
  sidebar_mode: "expanded",
  home_layout: "cockpit",
  home_bubble_order: [],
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
  compact: { gap: "6px", pad: "12px", rowPy: "6px" },
  comfortable: { gap: "8px", pad: "16px", rowPy: "9px" },
};

function hexToRgb(hex: string): [number, number, number] {
  const cleaned = hex.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(cleaned)) {
    return [59, 130, 246];
  }
  return [
    parseInt(cleaned.slice(0, 2), 16),
    parseInt(cleaned.slice(2, 4), 16),
    parseInt(cleaned.slice(4, 6), 16),
  ];
}

function hexToRgbTuple(hex: string): string {
  const [r, g, b] = hexToRgb(hex);
  return `${r}, ${g}, ${b}`;
}

function shiftRgbHue(rgb: [number, number, number], deg: number): string {
  const r = rgb[0] / 255;
  const g = rgb[1] / 255;
  const b = rgb[2] / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    switch (max) {
      case r:
        h = (g - b) / d + (g < b ? 6 : 0);
        break;
      case g:
        h = (b - r) / d + 2;
        break;
      default:
        h = (r - g) / d + 4;
        break;
    }
    h *= 60;
  }
  const nextH = ((h + deg) % 360 + 360) % 360;
  const nextS = Math.min(0.92, Math.max(0.62, s));
  const nextL = Math.min(0.64, Math.max(0.46, l));
  const c = (1 - Math.abs(2 * nextL - 1)) * nextS;
  const x = c * (1 - Math.abs(((nextH / 60) % 2) - 1));
  const m = nextL - c / 2;
  let rr = 0;
  let gg = 0;
  let bb = 0;
  if (nextH < 60) {
    rr = c; gg = x; bb = 0;
  } else if (nextH < 120) {
    rr = x; gg = c; bb = 0;
  } else if (nextH < 180) {
    rr = 0; gg = c; bb = x;
  } else if (nextH < 240) {
    rr = 0; gg = x; bb = c;
  } else if (nextH < 300) {
    rr = x; gg = 0; bb = c;
  } else {
    rr = c; gg = 0; bb = x;
  }
  return `${Math.round((rr + m) * 255)}, ${Math.round((gg + m) * 255)}, ${Math.round((bb + m) * 255)}`;
}

let lastNativeBackdropKey: string | null = null;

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

const SAFE_DATA_IMAGE_RE =
  /^data:image\/(?:png|jpe?g|webp|gif|avif|bmp|x-icon);/i;

function escapeCssUrlString(value: string): string {
  return value
    .replace(/[\r\n\0]/g, "")
    .replace(/\\/g, "\\\\")
    .replace(/"/g, '\\"');
}

export function resolveWallpaperCssValue(path: string | null): string {
  if (!path) return "none";
  if (/[\u0000-\u001f\u007f]/.test(path)) return "none";
  const trimmed = path.trim();
  if (!trimmed) return "none";

  const lower = trimmed.toLowerCase();
  if (
    lower.startsWith("http://") ||
    lower.startsWith("https://") ||
    lower.startsWith("ftp://") ||
    lower.startsWith("javascript:") ||
    lower.startsWith("vbscript:") ||
    lower.startsWith("//")
  ) {
    return "none";
  }

  if (lower.startsWith("data:")) {
    if (!SAFE_DATA_IMAGE_RE.test(trimmed)) return "none";
    return `url("${escapeCssUrlString(trimmed)}")`;
  }

  if (lower.startsWith("asset:")) {
    if (!lower.startsWith("asset://localhost/")) return "none";
    return `url("${escapeCssUrlString(trimmed)}")`;
  }

  const colonIdx = lower.indexOf(":");
  if (colonIdx > 1) {
    return "none";
  }

  const resolved = hasTauriRuntime() ? convertFileSrc(trimmed) : trimmed;
  return `url("${escapeCssUrlString(resolved)}")`;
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
  const accentRgbArr = hexToRgb(theme.accent_color);
  const accentRgb = `${accentRgbArr[0]}, ${accentRgbArr[1]}, ${accentRgbArr[2]}`;
  const secondaryRgb = shiftRgbHue(accentRgbArr, 42);
  const tertiaryRgb = shiftRgbHue(accentRgbArr, -48);
  const resolvedWallpaper = resolveWallpaperCssValue(
    localAppearance.background_image_path,
  );
  const hasWallpaper = resolvedWallpaper !== "none";

  const glassStyle = theme.glass_style === "frosted" ? "frosted" : "liquid";
  const isLiquid = glassStyle === "liquid";
  const rawAmbient = theme.ambient_mode as string | undefined;
  const ambientMode =
    rawAmbient === "aurora" || rawAmbient === "glow"
      ? "aurora"
      : rawAmbient === "dots"
        ? "dots"
        : rawAmbient === "minimal"
          ? "minimal"
          : "silk";

  root.setAttribute("data-theme", palettePreset.id);
  root.setAttribute("data-preset-id", preset.id);
  root.setAttribute("data-color-mode", resolvedMode);
  root.setAttribute("data-density", theme.density);
  root.setAttribute("data-corner-radius", theme.corner_radius);
  root.setAttribute("data-glass-style", glassStyle);
  root.setAttribute("data-ambient-mode", ambientMode);

  const surfaceBaseHex = isDark ? "#0b0f17" : "#f6f8fb";
  const effectiveSurfaceOpacity = isLiquid
    ? Math.max(0.24, windowOpacity * 0.72)
    : Math.max(0.48, windowOpacity * 0.92);

  root.style.setProperty(
    "--bg-surface",
    surfaceWithOpacity(surfaceBaseHex, effectiveSurfaceOpacity),
  );
  root.style.setProperty("--bg-surface-solid", surfaceBaseHex);
  root.style.setProperty(
    "--bg-glass",
    isLiquid
      ? isDark
        ? "rgba(22, 30, 48, 0.36)"
        : "rgba(255, 255, 255, 0.42)"
      : isDark
        ? "rgba(22, 27, 38, 0.76)"
        : "rgba(248, 250, 253, 0.76)",
  );
  root.style.setProperty(
    "--bg-glass-strong",
    isLiquid
      ? isDark
        ? "rgba(18, 25, 42, 0.62)"
        : "rgba(255, 255, 255, 0.66)"
      : isDark
        ? "rgba(20, 25, 36, 0.88)"
        : "rgba(248, 250, 253, 0.88)",
  );
  root.style.setProperty(
    "--bg-elevated",
    isLiquid
      ? isDark
        ? "rgba(28, 37, 58, 0.74)"
        : "rgba(255, 255, 255, 0.78)"
      : isDark
        ? "rgba(30, 36, 48, 0.92)"
        : "rgba(255, 255, 255, 0.94)",
  );
  root.style.setProperty(
    "--bg-hover",
    isDark ? "rgba(248, 250, 252, 0.08)" : "rgba(15, 23, 42, 0.055)",
  );
  root.style.setProperty(
    "--border-subtle",
    isDark ? "rgba(248, 250, 252, 0.11)" : "rgba(15, 23, 42, 0.09)",
  );
  root.style.setProperty(
    "--border-strong",
    isDark ? "rgba(248, 250, 252, 0.2)" : "rgba(15, 23, 42, 0.16)",
  );
  root.style.setProperty("--text-primary", isDark ? "#f8fafc" : "#0f172a");
  root.style.setProperty("--text-secondary", isDark ? "#cbd5e1" : "#475569");
  root.style.setProperty("--text-tertiary", isDark ? "#94a3b8" : "#64748b");
  root.style.setProperty(
    "--blur-radius",
    `${Math.max(14, Math.round(blurPx * 0.9 + (isLiquid ? 12 : 18)))}px`,
  );
  root.style.setProperty("--accent", theme.accent_color);
  root.style.setProperty("--accent-rgb", accentRgb);
  root.style.setProperty("--accent-soft", `rgba(${accentRgb}, 0.16)`);
  root.style.setProperty("--ambient-secondary-rgb", secondaryRgb);
  root.style.setProperty("--ambient-tertiary-rgb", tertiaryRgb);
  root.style.setProperty("--dots-ink-rgb", isDark ? "226, 232, 240" : "15, 23, 42");
  root.style.setProperty("--radius-card", radius.card);
  root.style.setProperty("--radius-control", radius.control);
  root.style.setProperty("--density-gap", density.gap);
  root.style.setProperty("--density-pad", density.pad);
  root.style.setProperty("--density-row-py", density.rowPy);
  root.style.setProperty("--font-scale", String(fontScale));
  root.style.setProperty("--window-opacity", String(windowOpacity));
  root.style.setProperty("--bg-image", resolvedWallpaper);
  root.style.setProperty("--bg-blur-px", `${blurPx}px`);
  root.style.setProperty("--bg-dim-opacity", hasWallpaper ? String(dimOpacity) : "0");

  if (hasTauriRuntime()) {
    const backdropKey = `${isDark ? "dark" : "light"}:${glassStyle}`;
    if (backdropKey !== lastNativeBackdropKey) {
      lastNativeBackdropKey = backdropKey;
      void api.windowApplyBackdrop(isDark, glassStyle).catch(() => {});
    }
  }
}

export interface ThemeUpdateOptions {
  debounceMs?: number;
}

export interface ThemeStoreState {
  theme: ThemeConfig;
  localAppearance: LocalAppearanceConfig;
  presets: ThemePreset[];
  loaded: boolean;
  loading: boolean;
  error: string | null;
  clearError: () => void;
  loadAppearance: () => Promise<void>;
  applyCssTokens: (
    themeOverride?: ThemeConfig,
    localOverride?: LocalAppearanceConfig,
  ) => void;
  updateTheme: (
    patch: Partial<ThemeConfig> | ((prev: ThemeConfig) => ThemeConfig),
    options?: ThemeUpdateOptions,
  ) => Promise<ThemeConfig>;
  applyPreset: (
    presetId: string,
    preserveModules?: boolean,
  ) => Promise<ThemeConfig>;
  updateLocalAppearance: (
    patch:
      | Partial<LocalAppearanceConfig>
      | ((prev: LocalAppearanceConfig) => LocalAppearanceConfig),
    options?: ThemeUpdateOptions,
  ) => Promise<LocalAppearanceConfig>;
  flushPendingSaves: () => Promise<void>;
  importThemeJson: (raw: string) => Promise<ThemeConfig>;
  exportThemeJson: () => Promise<string>;
}

let themeSaveSeq = 0;
let localSaveSeq = 0;
let themeDebounceTimer: ReturnType<typeof setTimeout> | null = null;
let localDebounceTimer: ReturnType<typeof setTimeout> | null = null;
let pendingThemeResolve: ((cfg: ThemeConfig) => void) | null = null;
let pendingThemeReject: ((err: unknown) => void) | null = null;
let pendingThemePromise: Promise<ThemeConfig> | null = null;
let pendingLocalResolve: ((cfg: LocalAppearanceConfig) => void) | null = null;
let pendingLocalReject: ((err: unknown) => void) | null = null;
let pendingLocalPromise: Promise<LocalAppearanceConfig> | null = null;

function clearThemeDebounce(settle?: ThemeConfig) {
  if (themeDebounceTimer !== null) {
    clearTimeout(themeDebounceTimer);
    themeDebounceTimer = null;
  }
  if (settle && pendingThemeResolve) {
    const res = pendingThemeResolve;
    pendingThemeResolve = null;
    pendingThemeReject = null;
    pendingThemePromise = null;
    res(settle);
  }
}

function clearLocalDebounce(settle?: LocalAppearanceConfig) {
  if (localDebounceTimer !== null) {
    clearTimeout(localDebounceTimer);
    localDebounceTimer = null;
  }
  if (settle && pendingLocalResolve) {
    const res = pendingLocalResolve;
    pendingLocalResolve = null;
    pendingLocalReject = null;
    pendingLocalPromise = null;
    res(settle);
  }
}

async function persistThemeNow(
  next: ThemeConfig,
  set: (partial: Partial<ThemeStoreState>) => void,
  get: () => ThemeStoreState,
): Promise<ThemeConfig> {
  const seq = ++themeSaveSeq;
  try {
    const saved = await api.themeSave(next);
    if (seq === themeSaveSeq) {
      set({ theme: saved, error: null });
      applyCssTokensToRoot(saved, get().localAppearance);
    }
    return saved;
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    if (seq === themeSaveSeq) {
      set({ error: message });
    }
    throw err;
  }
}

async function persistLocalNow(
  next: LocalAppearanceConfig,
  set: (partial: Partial<ThemeStoreState>) => void,
  get: () => ThemeStoreState,
): Promise<LocalAppearanceConfig> {
  const seq = ++localSaveSeq;
  try {
    const saved = await api.localAppearanceSave(next);
    if (seq === localSaveSeq) {
      set({ localAppearance: saved, error: null });
      applyCssTokensToRoot(get().theme, saved);
    }
    return saved;
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    if (seq === localSaveSeq) {
      set({ error: message });
    }
    throw err;
  }
}

export const useThemeStore = create<ThemeStoreState>((set, get) => ({
  theme: DEFAULT_THEME_CONFIG,
  localAppearance: DEFAULT_LOCAL_APPEARANCE,
  presets: THEME_PRESETS,
  loaded: false,
  loading: false,
  error: null,

  clearError: () => set({ error: null }),

  loadAppearance: async () => {
    const startThemeSeq = themeSaveSeq;
    const startLocalSeq = localSaveSeq;
    set({ loading: true, error: null });
    try {
      const [theme, localAppearance] = await Promise.all([
        api.themeGet(),
        api.localAppearanceGet(),
      ]);
      const finalTheme = startThemeSeq === themeSaveSeq ? theme : get().theme;
      const finalLocal =
        startLocalSeq === localSaveSeq ? localAppearance : get().localAppearance;
      applyCssTokensToRoot(finalTheme, finalLocal);
      set({
        theme: finalTheme,
        localAppearance: finalLocal,
        loaded: true,
        loading: false,
      });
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

  updateTheme: async (patch, options) => {
    const prev = get().theme;
    const nextRaw = typeof patch === "function" ? patch(prev) : { ...prev, ...patch };
    const next: ThemeConfig = {
      ...nextRaw,
      font_scale: clamp(nextRaw.font_scale, 0.85, 1.35),
      visible_modules: { ...prev.visible_modules, ...nextRaw.visible_modules },
      glass_style: nextRaw.glass_style ?? prev.glass_style ?? "liquid",
      ambient_mode: nextRaw.ambient_mode ?? prev.ambient_mode ?? "silk",
    };
    const debounceMs = options?.debounceMs ?? 0;
    set({ theme: next, error: null });
    applyCssTokensToRoot(next, get().localAppearance);

    if (debounceMs > 0) {
      if (themeDebounceTimer !== null) {
        clearTimeout(themeDebounceTimer);
        themeDebounceTimer = null;
      }
      if (!pendingThemePromise) {
        pendingThemePromise = new Promise<ThemeConfig>((resolve, reject) => {
          pendingThemeResolve = resolve;
          pendingThemeReject = reject;
        });
      }
      themeDebounceTimer = setTimeout(() => {
        themeDebounceTimer = null;
        const resolve = pendingThemeResolve;
        const reject = pendingThemeReject;
        pendingThemeResolve = null;
        pendingThemeReject = null;
        pendingThemePromise = null;
        void persistThemeNow(get().theme, set, get).then(
          (saved) => resolve?.(saved),
          (err) => reject?.(err),
        );
      }, debounceMs);
      return pendingThemePromise;
    }

    clearThemeDebounce(next);
    return persistThemeNow(next, set, get);
  },

  applyPreset: async (presetId, preserveModules = true) => {
    const preset = THEME_PRESETS.find((item) => item.id === presetId);
    if (!preset) {
      const message = `未知主题预设: ${presetId}`;
      set({ error: message });
      throw new Error(message);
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

  updateLocalAppearance: async (patch, options) => {
    const prev = get().localAppearance;
    const nextRaw = typeof patch === "function" ? patch(prev) : { ...prev, ...patch };
    const next: LocalAppearanceConfig = {
      ...nextRaw,
      background_blur_px: clamp(nextRaw.background_blur_px, 0, 100),
      background_dim_opacity: clamp(nextRaw.background_dim_opacity, 0, 1),
      window_opacity: clamp(nextRaw.window_opacity, 0, 1),
      widget_styles: { ...prev.widget_styles, ...nextRaw.widget_styles },
    };
    const debounceMs = options?.debounceMs ?? 0;
    set({ localAppearance: next, error: null });
    applyCssTokensToRoot(get().theme, next);

    if (debounceMs > 0) {
      if (localDebounceTimer !== null) {
        clearTimeout(localDebounceTimer);
        localDebounceTimer = null;
      }
      if (!pendingLocalPromise) {
        pendingLocalPromise = new Promise<LocalAppearanceConfig>((resolve, reject) => {
          pendingLocalResolve = resolve;
          pendingLocalReject = reject;
        });
      }
      localDebounceTimer = setTimeout(() => {
        localDebounceTimer = null;
        const resolve = pendingLocalResolve;
        const reject = pendingLocalReject;
        pendingLocalResolve = null;
        pendingLocalReject = null;
        pendingLocalPromise = null;
        void persistLocalNow(get().localAppearance, set, get).then(
          (saved) => resolve?.(saved),
          (err) => reject?.(err),
        );
      }, debounceMs);
      return pendingLocalPromise;
    }

    clearLocalDebounce(next);
    return persistLocalNow(next, set, get);
  },

  flushPendingSaves: async () => {
    const tasks: Array<Promise<unknown>> = [];
    if (themeDebounceTimer !== null) {
      clearTimeout(themeDebounceTimer);
      themeDebounceTimer = null;
      const resolve = pendingThemeResolve;
      const reject = pendingThemeReject;
      pendingThemeResolve = null;
      pendingThemeReject = null;
      pendingThemePromise = null;
      tasks.push(
        persistThemeNow(get().theme, set, get).then(
          (saved) => resolve?.(saved),
          (err) => {
            reject?.(err);
          },
        ),
      );
    }
    if (localDebounceTimer !== null) {
      clearTimeout(localDebounceTimer);
      localDebounceTimer = null;
      const resolve = pendingLocalResolve;
      const reject = pendingLocalReject;
      pendingLocalResolve = null;
      pendingLocalReject = null;
      pendingLocalPromise = null;
      tasks.push(
        persistLocalNow(get().localAppearance, set, get).then(
          (saved) => resolve?.(saved),
          (err) => {
            reject?.(err);
          },
        ),
      );
    }
    await Promise.all(tasks);
  },

  importThemeJson: async (raw) => {
    clearThemeDebounce(get().theme);
    const seq = ++themeSaveSeq;
    set({ error: null });
    try {
      const saved = await api.themeImportJson(raw);
      if (seq === themeSaveSeq) {
        set({ theme: saved });
        applyCssTokensToRoot(saved, get().localAppearance);
      }
      return saved;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      if (seq === themeSaveSeq) {
        set({ error: message });
      }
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
