import { useEffect, useState } from "react";
import type { SettingsCatalogEntry } from "../lib/api";
import { isAndroidNative } from "../lib/androidBridge";
import { usePreferencesStore } from "../stores/preferencesStore";
import { useThemeStore } from "../stores/themeStore";

export interface CatalogSettingsRendererProps {
  entries: SettingsCatalogEntry[];
  platform?: "windows" | "android";
  onAfterReminderSave?: (key: string, value: unknown) => void;
}

const NULLABLE_TEXT_KEYS = new Set([
  "background_image_path",
  "default_task_list_id",
  "custom_sound_file",
  "custom_sound_name",
  "android_calendar_id",
]);

function formatRangeValue(entry: SettingsCatalogEntry, value: number): string {
  if (entry.key === "windows_soft_popup_auto_close_sec" && value === 0) {
    return "不自动关闭";
  }
  if (entry.key === "font_scale") {
    return `${Math.round(value * 100)}%`;
  }
  if (
    entry.key === "background_dim_opacity" ||
    entry.key === "window_opacity" ||
    entry.key === "sound_volume"
  ) {
    return `${Math.round(value * 100)}%`;
  }
  return entry.unit ? `${value} ${entry.unit}` : String(value);
}

function parseSnoozePresets(raw: string): number[] | string {
  const parts = raw
    .split(/[,，\s]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  if (parts.length < 1 || parts.length > 6) {
    return "请输入 1–6 个 1–1440 之间的整数";
  }
  const nums: number[] = [];
  const seen = new Set<number>();
  for (const part of parts) {
    if (!/^\d+$/.test(part)) {
      return "请输入整数分钟数，用逗号分隔";
    }
    const n = Number(part);
    if (!Number.isInteger(n) || n < 1 || n > 1440) {
      return "分钟数必须在 1–1440 之间";
    }
    if (seen.has(n)) {
      return "稍后提醒分钟数不能重复";
    }
    seen.add(n);
    nums.push(n);
  }
  return nums;
}

function parseStringList(raw: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const item of raw.split(/[,，\n]+/)) {
    const trimmed = item.trim();
    if (!trimmed || seen.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
    if (out.length >= 20) break;
  }
  return out;
}

function CatalogTextRow({
  entry,
  rawValue,
  onCommit,
}: {
  entry: SettingsCatalogEntry;
  rawValue: string;
  onCommit: (next: string) => Promise<void>;
}) {
  const [draft, setDraft] = useState(rawValue);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    setDraft(rawValue);
    setErr(null);
  }, [rawValue]);

  async function commit() {
    setErr(null);
    try {
      await onCommit(draft);
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    }
  }

  return (
    <div className="space-y-1">
      <div className="flex items-center justify-between gap-2">
        <label
          htmlFor={`catalog-${entry.section}-${entry.key}`}
          className="text-[12px] font-medium"
          style={{ color: "var(--text-primary)" }}
        >
          {entry.label}
        </label>
        {entry.level === "ai_tuned" && (
          <span
            className="rounded-full px-1.5 py-0.5 text-[10px] font-medium"
            style={{
              backgroundColor: "var(--accent-soft)",
              color: "var(--accent)",
            }}
          >
            AI 可调
          </span>
        )}
      </div>
      <input
        id={`catalog-${entry.section}-${entry.key}`}
        type="text"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => void commit()}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void commit();
          }
        }}
        className="control-surface h-[34px] w-full px-2.5 text-[12px]"
      />
      <p className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
        {entry.description}
      </p>
      {err && (
        <p role="alert" className="text-[11px] text-rose-500">
          {err}
        </p>
      )}
    </div>
  );
}

export function CatalogSettingsRenderer({
  entries,
  platform,
  onAfterReminderSave,
}: CatalogSettingsRendererProps) {
  const activePlatform = platform ?? (isAndroidNative() ? "android" : "windows");

  const theme = useThemeStore((s) => s.theme);
  const localAppearance = useThemeStore((s) => s.localAppearance);
  const updateTheme = useThemeStore((s) => s.updateTheme);
  const updateLocalAppearance = useThemeStore((s) => s.updateLocalAppearance);
  const preferences = usePreferencesStore((s) => s.preferences);
  const reminderSettings = usePreferencesStore((s) => s.reminderSettings);
  const updatePreferences = usePreferencesStore((s) => s.updatePreferences);
  const updateReminderSettings = usePreferencesStore((s) => s.updateReminderSettings);

  function readSectionValue(entry: SettingsCatalogEntry): unknown {
    switch (entry.section) {
      case "theme":
        return (theme as unknown as Record<string, unknown>)[entry.key];
      case "local_appearance":
        return (localAppearance as unknown as Record<string, unknown>)[entry.key];
      case "preferences":
        return (preferences as unknown as Record<string, unknown>)[entry.key];
      case "reminder_settings":
        return (reminderSettings as unknown as Record<string, unknown>)[entry.key];
      default:
        return undefined;
    }
  }

  async function writeSectionValue(
    entry: SettingsCatalogEntry,
    value: unknown,
    debounce = false,
  ): Promise<void> {
    const patch = { [entry.key]: value };
    switch (entry.section) {
      case "theme":
        await updateTheme(patch, debounce ? { debounceMs: 200 } : undefined);
        return;
      case "local_appearance":
        await updateLocalAppearance(patch, debounce ? { debounceMs: 200 } : undefined);
        return;
      case "preferences":
        await updatePreferences(patch);
        return;
      case "reminder_settings":
        await updateReminderSettings(patch);
        onAfterReminderSave?.(entry.key, value);
        return;
    }
  }

  const visibleEntries = entries.filter(
    (entry) => !entry.platform || entry.platform === activePlatform,
  );

  return (
    <div data-testid="catalog-settings-renderer" className="space-y-3">
      {visibleEntries.map((entry) => {
        const current = readSectionValue(entry);
        const inputId = `catalog-${entry.section}-${entry.key}`;

        if (entry.kind === "bool") {
          const checked = Boolean(current);
          return (
            <button
              key={`${entry.section}.${entry.key}`}
              type="button"
              role="switch"
              aria-checked={checked}
              aria-label={entry.label}
              onClick={() => void writeSectionValue(entry, !checked).catch(() => {})}
              className="faro-transition flex w-full items-center justify-between gap-3 rounded-xl border px-3 py-2 text-left"
              style={{
                borderColor: checked ? "var(--accent)" : "var(--border-subtle)",
                backgroundColor: checked ? "var(--accent-soft)" : "var(--bg-elevated)",
              }}
            >
              <div className="min-w-0">
                <div className="flex items-center gap-1.5">
                  <span
                    className="text-[12px] font-medium"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {entry.label}
                  </span>
                  {entry.level === "ai_tuned" && (
                    <span
                      className="rounded-full px-1.5 py-0.5 text-[10px] font-medium"
                      style={{
                        backgroundColor: "var(--bg-hover)",
                        color: "var(--text-secondary)",
                      }}
                    >
                      AI 可调
                    </span>
                  )}
                </div>
                <p
                  className="mt-0.5 text-[11px]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  {entry.description}
                </p>
              </div>
              <span
                className="flex h-[18px] w-[32px] shrink-0 items-center rounded-full p-0.5 transition-colors"
                style={{
                  backgroundColor: checked ? "var(--accent)" : "var(--border-strong)",
                }}
              >
                <span
                  className="h-[14px] w-[14px] rounded-full bg-white shadow-sm transition-transform"
                  style={{ transform: checked ? "translateX(14px)" : "translateX(0)" }}
                />
              </span>
            </button>
          );
        }

        if (entry.kind === "enum") {
          const strValue =
            typeof current === "string"
              ? current
              : entry.options?.[0]?.value ?? "";
          return (
            <div key={`${entry.section}.${entry.key}`} className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <label
                  htmlFor={inputId}
                  className="text-[12px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  {entry.label}
                </label>
                {entry.level === "ai_tuned" && (
                  <span
                    className="rounded-full px-1.5 py-0.5 text-[10px] font-medium"
                    style={{
                      backgroundColor: "var(--accent-soft)",
                      color: "var(--accent)",
                    }}
                  >
                    AI 可调
                  </span>
                )}
              </div>
              <select
                id={inputId}
                value={strValue}
                onChange={(e) =>
                  void writeSectionValue(entry, e.target.value).catch(() => {})
                }
                className="control-surface h-[34px] w-full px-2.5 text-[12px]"
              >
                {(entry.options ?? []).map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
              <p className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                {entry.description}
              </p>
            </div>
          );
        }

        if (entry.kind === "range") {
          const min = entry.min ?? 0;
          const max = entry.max ?? 100;
          const step = entry.step ?? 1;
          const numericValue =
            typeof current === "number" && Number.isFinite(current)
              ? current
              : entry.key === "windows_soft_popup_auto_close_sec"
                ? 0
                : min;
          return (
            <div key={`${entry.section}.${entry.key}`} className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <label
                  htmlFor={inputId}
                  className="text-[12px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  {entry.label}
                </label>
                <div className="flex items-center gap-1.5">
                  {entry.level === "ai_tuned" && (
                    <span
                      className="rounded-full px-1.5 py-0.5 text-[10px] font-medium"
                      style={{
                        backgroundColor: "var(--accent-soft)",
                        color: "var(--accent)",
                      }}
                    >
                      AI 可调
                    </span>
                  )}
                  <span
                    className="text-[11px] font-medium tabular-nums"
                    style={{ color: "var(--text-secondary)" }}
                  >
                    {formatRangeValue(entry, numericValue)}
                  </span>
                </div>
              </div>
              <input
                id={inputId}
                type="range"
                min={min}
                max={max}
                step={step}
                value={numericValue}
                onChange={(e) => {
                  const nextNum = Number(e.target.value);
                  const mapped =
                    entry.key === "windows_soft_popup_auto_close_sec" && nextNum === 0
                      ? null
                      : nextNum;
                  void writeSectionValue(
                    entry,
                    mapped,
                    entry.section === "theme" || entry.section === "local_appearance",
                  ).catch(() => {});
                }}
                className="w-full accent-[var(--accent)]"
              />
              <p className="text-[11px]" style={{ color: "var(--text-tertiary)" }}>
                {entry.description}
              </p>
            </div>
          );
        }

        if (entry.kind === "string_list") {
          const rawValue = Array.isArray(current) ? current.join(", ") : "";
          return (
            <CatalogTextRow
              key={`${entry.section}.${entry.key}`}
              entry={entry}
              rawValue={rawValue}
              onCommit={async (draft) => {
                if (entry.key === "reminder_snooze_presets") {
                  const parsed = parseSnoozePresets(draft);
                  if (typeof parsed === "string") {
                    throw new Error(parsed);
                  }
                  await writeSectionValue(entry, parsed);
                  return;
                }
                await writeSectionValue(entry, parseStringList(draft));
              }}
            />
          );
        }

        const textValue =
          current === null || current === undefined ? "" : String(current);
        return (
          <CatalogTextRow
            key={`${entry.section}.${entry.key}`}
            entry={entry}
            rawValue={textValue}
            onCommit={async (draft) => {
              const trimmed = draft.trim();
              if (entry.key === "android_calendar_id") {
                if (!trimmed) {
                  await writeSectionValue(entry, null);
                  return;
                }
                const parsedId = Number(trimmed);
                if (!Number.isInteger(parsedId) || parsedId <= 0) {
                  throw new Error("请输入有效的正整数日历 ID，或留空自动选择");
                }
                await writeSectionValue(entry, parsedId);
                return;
              }
              if (NULLABLE_TEXT_KEYS.has(entry.key) && trimmed === "") {
                await writeSectionValue(entry, null);
                return;
              }
              await writeSectionValue(entry, trimmed);
            }}
          />
        );
      })}
    </div>
  );
}
