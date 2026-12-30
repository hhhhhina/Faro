import { useCallback, useRef, useState } from "react";
import { Repeat, X } from "lucide-react";
import type { RecurrenceRule } from "../lib/api";
import { SpringPopover } from "./MotionPrimitives";

const WEEKDAYS: ReadonlyArray<{ value: number; label: string }> = [
  { value: 1, label: "一" },
  { value: 2, label: "二" },
  { value: 3, label: "三" },
  { value: 4, label: "四" },
  { value: 5, label: "五" },
  { value: 6, label: "六" },
  { value: 7, label: "日" },
];

const WEEKDAY_MAP: Record<number, string> = {
  1: "一",
  2: "二",
  3: "三",
  4: "四",
  5: "五",
  6: "六",
  7: "日",
};

const UNIT_OPTIONS: ReadonlyArray<{
  type: RecurrenceRule["type"];
  label: string;
}> = [
  { type: "daily", label: "天" },
  { type: "weekly", label: "周" },
  { type: "monthly", label: "月" },
  { type: "yearly", label: "年" },
  { type: "after_completion", label: "完成后" },
  { type: "lunar_monthly", label: "农历月" },
  { type: "lunar_yearly", label: "农历年" },
  { type: "cn_workday", label: "法定工作日" },
  { type: "cn_holiday", label: "法定节假日" },
];

export function parseRecurrenceRule(raw: string | null): RecurrenceRule | null {
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as unknown;
    if (
      parsed &&
      typeof parsed === "object" &&
      "type" in parsed &&
      typeof (parsed as { type: unknown }).type === "string"
    ) {
      return parsed as RecurrenceRule;
    }
    return null;
  } catch {
    return null;
  }
}

export function formatRecurrenceSummary(rule: RecurrenceRule | null): string {
  if (!rule) return "不重复";

  switch (rule.type) {
    case "daily":
      return rule.interval === 1 ? "每天" : `每${rule.interval}天`;

    case "weekly": {
      const sorted = Array.from(new Set(rule.weekdays))
        .filter((d) => d >= 1 && d <= 7)
        .sort((a, b) => a - b);
      const joined = sorted.map((d) => WEEKDAY_MAP[d]).join("、");
      if (rule.interval === 1) {
        if (sorted.length === 7) return "每周一至日";
        if (
          sorted.length === 5 &&
          sorted[0] === 1 &&
          sorted[4] === 5
        ) {
          return "每周一至五";
        }
        return joined ? `每周${joined}` : "每周";
      }
      return joined ? `每${rule.interval}周 ${joined}` : `每${rule.interval}周`;
    }

    case "monthly": {
      const prefix = rule.interval === 1 ? "每月" : `每${rule.interval}月`;
      if ("day_of_month" in rule.mode) {
        return `${prefix}${rule.mode.day_of_month}日`;
      }
      const { nth, weekday } = rule.mode.nth_weekday;
      const nthText = nth === -1 ? "最后1个" : `第${nth}个`;
      return `${prefix}${nthText}周${WEEKDAY_MAP[weekday] ?? weekday}`;
    }

    case "yearly":
      return rule.interval === 1
        ? `每年${rule.month}月${rule.day}日`
        : `每${rule.interval}年${rule.month}月${rule.day}日`;

    case "lunar_yearly":
      return `农历每年${rule.month}月${rule.day}日`;

    case "lunar_monthly":
      return `农历每月${rule.day}日`;

    case "cn_workday":
      return "法定工作日";

    case "cn_holiday":
      return "法定节假日";

    case "after_completion":
      return `完成后${rule.interval_days}天`;
  }
}

function parseAnchorDate(anchorDate: string): {
  month: number;
  day: number;
  isoWeekday: number;
} {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(anchorDate);
  if (match) {
    const year = parseInt(match[1], 10);
    const month = Math.min(12, Math.max(1, parseInt(match[2], 10)));
    const day = Math.min(31, Math.max(1, parseInt(match[3], 10)));
    const jsDay = new Date(year, month - 1, day).getDay();
    return { month, day, isoWeekday: jsDay === 0 ? 7 : jsDay };
  }
  return { month: 1, day: 1, isoWeekday: 1 };
}

function clampInt(raw: string, min: number, max: number, fallback: number): number {
  const parsed = parseInt(raw, 10);
  if (!Number.isFinite(parsed)) return fallback;
  return Math.min(max, Math.max(min, parsed));
}

function defaultRuleForType(
  type: RecurrenceRule["type"],
  anchorDate: string,
): RecurrenceRule {
  const { month, day, isoWeekday } = parseAnchorDate(anchorDate);
  switch (type) {
    case "daily":
      return { type: "daily", interval: 1 };
    case "weekly":
      return { type: "weekly", interval: 1, weekdays: [isoWeekday] };
    case "monthly":
      return { type: "monthly", interval: 1, mode: { day_of_month: day } };
    case "yearly":
      return {
        type: "yearly",
        interval: 1,
        month,
        day: Math.min(day, month === 2 ? 28 : 30),
      };
    case "lunar_monthly":
      return {
        type: "lunar_monthly",
        day: Math.min(day, 30),
        clamp_short_month: true,
      };
    case "lunar_yearly":
      return {
        type: "lunar_yearly",
        month,
        day: Math.min(day, 30),
        repeat_leap_month: false,
        clamp_short_month: true,
      };
    case "cn_workday":
      return { type: "cn_workday" };
    case "cn_holiday":
      return { type: "cn_holiday" };
    case "after_completion":
      return { type: "after_completion", interval_days: 7 };
  }
}

export interface CustomRecurrencePickerProps {
  rule: RecurrenceRule | null;
  anchorDate: string;
  disabled?: boolean;
  triggerTestId?: string;
  onChange: (rule: RecurrenceRule | null) => void;
}

export function CustomRecurrencePicker({
  rule,
  anchorDate,
  disabled = false,
  triggerTestId,
  onChange,
}: CustomRecurrencePickerProps) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState<RecurrenceRule>(
    () => rule ?? defaultRuleForType("daily", anchorDate),
  );
  const anchorRef = useRef<HTMLButtonElement>(null);

  const summary = formatRecurrenceSummary(rule);
  const closePopover = useCallback(() => setOpen(false), []);

  function handleToggleOpen() {
    if (disabled) return;
    if (!open) {
      setDraft(rule ?? defaultRuleForType("daily", anchorDate));
    }
    setOpen((prev) => !prev);
  }

  function handleSelectUnit(nextType: RecurrenceRule["type"]) {
    if (nextType === draft.type) return;
    setDraft(defaultRuleForType(nextType, anchorDate));
  }

  function handleApply() {
    onChange(draft);
    setOpen(false);
  }

  function handleClear() {
    onChange(null);
    setOpen(false);
  }

  return (
    <div className="relative inline-flex items-center gap-1">
      <button
        ref={anchorRef}
        type="button"
        data-testid={triggerTestId}
        disabled={disabled}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={rule ? `重复规则：${summary}` : "设置重复规则"}
        onClick={handleToggleOpen}
        className="dida-transition inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium disabled:opacity-40 hover:brightness-95"
        style={{
          backgroundColor: rule ? "var(--accent-soft)" : "var(--bg-hover)",
          color: rule ? "var(--accent)" : "var(--text-secondary)",
          border: open ? "1px solid var(--accent)" : "1px solid transparent",
        }}
      >
        <Repeat size={12} />
        <span>{summary}</span>
      </button>

      {rule && !disabled && (
        <button
          type="button"
          aria-label="清除重复规则"
          title="清除重复规则"
          onClick={handleClear}
          className="dida-transition flex h-6 w-6 items-center justify-center rounded-md hover:bg-black/5 dark:hover:bg-white/10"
          style={{ color: "var(--text-tertiary)" }}
        >
          <X size={12} />
        </button>
      )}

      <SpringPopover
        open={open}
        onClose={closePopover}
        anchorRef={anchorRef}
        align="end"
        side="bottom"
        role="dialog"
        ariaLabel="自定义重复"
        className="w-[300px] p-3"
      >
        <div className="space-y-3 text-xs">
          {/* Header */}
          <div className="flex items-center justify-between">
            <span
              className="text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              自定义重复
            </span>
            <button
              type="button"
              aria-label="关闭重复设置"
              onClick={closePopover}
              className="dida-transition flex h-5 w-5 items-center justify-center rounded hover:bg-black/5 dark:hover:bg-white/10"
              style={{ color: "var(--text-tertiary)" }}
            >
              <X size={12} />
            </button>
          </div>

          {/* Unit selector pills */}
          <div
            className="flex flex-wrap gap-1"
            role="group"
            aria-label="重复单位"
          >
            {UNIT_OPTIONS.map((unit) => {
              const selected = draft.type === unit.type;
              return (
                <button
                  key={unit.type}
                  type="button"
                  aria-pressed={selected}
                  onClick={() => handleSelectUnit(unit.type)}
                  className="dida-transition rounded-lg px-2 py-1 text-[0.6875rem] font-medium"
                  style={{
                    backgroundColor: selected
                      ? "var(--accent)"
                      : "var(--bg-hover)",
                    color: selected ? "#fff" : "var(--text-secondary)",
                  }}
                >
                  {unit.label}
                </button>
              );
            })}
          </div>

          {/* Relevant unit controls */}
          <div
            className="space-y-2 rounded-xl p-2.5"
            style={{
              backgroundColor: "var(--bg-hover)",
              border: "1px solid var(--border-subtle)",
              color: "var(--text-secondary)",
            }}
          >
            {draft.type === "daily" && (
              <label className="flex items-center gap-2">
                <span>每隔</span>
                <input
                  type="number"
                  aria-label="重复间隔"
                  min={1}
                  max={3650}
                  value={draft.interval}
                  onChange={(e) =>
                    setDraft({
                      type: "daily",
                      interval: clampInt(e.target.value, 1, 3650, 1),
                    })
                  }
                  className="control-surface w-16 px-2 py-1 text-xs"
                />
                <span>天</span>
              </label>
            )}

            {draft.type === "weekly" && (
              <div className="space-y-2">
                <label className="flex items-center gap-2">
                  <span>每隔</span>
                  <input
                    type="number"
                    aria-label="重复间隔"
                    min={1}
                    max={3650}
                    value={draft.interval}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        interval: clampInt(e.target.value, 1, 3650, 1),
                      })
                    }
                    className="control-surface w-16 px-2 py-1 text-xs"
                  />
                  <span>周</span>
                </label>
                <div className="flex items-center gap-1">
                  {WEEKDAYS.map((wd) => {
                    const selected = draft.weekdays.includes(wd.value);
                    return (
                      <button
                        key={wd.value}
                        type="button"
                        aria-label={`周${wd.label}`}
                        aria-pressed={selected}
                        onClick={() => {
                          const nextDays = selected
                            ? draft.weekdays.filter((d) => d !== wd.value)
                            : [...draft.weekdays, wd.value].sort((a, b) => a - b);
                          if (nextDays.length === 0) return;
                          setDraft({ ...draft, weekdays: nextDays });
                        }}
                        className="dida-transition flex h-7 w-7 items-center justify-center rounded-lg text-[0.6875rem] font-medium"
                        style={{
                          backgroundColor: selected
                            ? "var(--accent)"
                            : "var(--bg-elevated)",
                          color: selected ? "#fff" : "var(--text-secondary)",
                        }}
                      >
                        {wd.label}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            {draft.type === "monthly" && (
              <div className="space-y-2">
                <div className="flex items-center gap-2">
                  <span>每隔</span>
                  <input
                    type="number"
                    aria-label="重复间隔"
                    min={1}
                    max={3650}
                    value={draft.interval}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        interval: clampInt(e.target.value, 1, 3650, 1),
                      })
                    }
                    className="control-surface w-14 px-2 py-1 text-xs"
                  />
                  <span>月</span>
                </div>
                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    aria-pressed={"day_of_month" in draft.mode}
                    onClick={() =>
                      setDraft({
                        ...draft,
                        mode: { day_of_month: parseAnchorDate(anchorDate).day },
                      })
                    }
                    className="dida-transition rounded-md px-2 py-0.5 text-[0.6875rem] font-medium"
                    style={{
                      backgroundColor:
                        "day_of_month" in draft.mode
                          ? "var(--accent-soft)"
                          : "transparent",
                      color:
                        "day_of_month" in draft.mode
                          ? "var(--accent)"
                          : "var(--text-secondary)",
                    }}
                  >
                    按日期
                  </button>
                  <button
                    type="button"
                    aria-pressed={"nth_weekday" in draft.mode}
                    onClick={() =>
                      setDraft({
                        ...draft,
                        mode: {
                          nth_weekday: {
                            nth: 1,
                            weekday: parseAnchorDate(anchorDate).isoWeekday,
                          },
                        },
                      })
                    }
                    className="dida-transition rounded-md px-2 py-0.5 text-[0.6875rem] font-medium"
                    style={{
                      backgroundColor:
                        "nth_weekday" in draft.mode
                          ? "var(--accent-soft)"
                          : "transparent",
                      color:
                        "nth_weekday" in draft.mode
                          ? "var(--accent)"
                          : "var(--text-secondary)",
                    }}
                  >
                    按星期几
                  </button>
                </div>
                {"day_of_month" in draft.mode ? (
                  <label className="flex items-center gap-2">
                    <span>每月第</span>
                    <input
                      type="number"
                      aria-label="每月日期"
                      min={1}
                      max={31}
                      value={draft.mode.day_of_month}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          mode: {
                            day_of_month: clampInt(e.target.value, 1, 31, 1),
                          },
                        })
                      }
                      className="control-surface w-14 px-2 py-1 text-xs"
                    />
                    <span>日</span>
                  </label>
                ) : (
                  <div className="flex items-center gap-2">
                    <select
                      aria-label="第几个"
                      value={draft.mode.nth_weekday.nth}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          mode: {
                            nth_weekday: {
                              nth: parseInt(e.target.value, 10),
                              weekday:
                                "nth_weekday" in draft.mode
                                  ? draft.mode.nth_weekday.weekday
                                  : 1,
                            },
                          },
                        })
                      }
                      className="control-surface px-2 py-1 text-xs"
                    >
                      <option value={1}>第 1 个</option>
                      <option value={2}>第 2 个</option>
                      <option value={3}>第 3 个</option>
                      <option value={4}>第 4 个</option>
                      <option value={5}>第 5 个</option>
                      <option value={-1}>最后 1 个</option>
                    </select>
                    <select
                      aria-label="星期几"
                      value={draft.mode.nth_weekday.weekday}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          mode: {
                            nth_weekday: {
                              nth:
                                "nth_weekday" in draft.mode
                                  ? draft.mode.nth_weekday.nth
                                  : 1,
                              weekday: parseInt(e.target.value, 10),
                            },
                          },
                        })
                      }
                      className="control-surface px-2 py-1 text-xs"
                    >
                      {WEEKDAYS.map((wd) => (
                        <option key={wd.value} value={wd.value}>
                          星期{wd.label}
                        </option>
                      ))}
                    </select>
                  </div>
                )}
              </div>
            )}

            {draft.type === "yearly" && (
              <div className="flex flex-wrap items-center gap-1.5">
                <span>每</span>
                <input
                  type="number"
                  aria-label="重复间隔"
                  min={1}
                  max={3650}
                  value={draft.interval}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      interval: clampInt(e.target.value, 1, 3650, 1),
                    })
                  }
                  className="control-surface w-14 px-2 py-1 text-xs"
                />
                <span>年</span>
                <input
                  type="number"
                  aria-label="月份"
                  min={1}
                  max={12}
                  value={draft.month}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      month: clampInt(e.target.value, 1, 12, 1),
                    })
                  }
                  className="control-surface w-12 px-2 py-1 text-xs"
                />
                <span>月</span>
                <input
                  type="number"
                  aria-label="日期"
                  min={1}
                  max={31}
                  value={draft.day}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      day: clampInt(e.target.value, 1, 31, 1),
                    })
                  }
                  className="control-surface w-12 px-2 py-1 text-xs"
                />
                <span>日</span>
              </div>
            )}

            {draft.type === "lunar_monthly" && (
              <div className="space-y-2">
                <label className="flex items-center gap-2">
                  <span>农历每月</span>
                  <input
                    type="number"
                    aria-label="农历日"
                    min={1}
                    max={30}
                    value={draft.day}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        day: clampInt(e.target.value, 1, 30, 1),
                      })
                    }
                    className="control-surface w-14 px-2 py-1 text-xs"
                  />
                  <span>日</span>
                </label>
                <label className="flex items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={draft.clamp_short_month}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        clamp_short_month: e.target.checked,
                      })
                    }
                  />
                  <span>小月取廿九</span>
                </label>
              </div>
            )}

            {draft.type === "lunar_yearly" && (
              <div className="space-y-2">
                <div className="flex items-center gap-1.5">
                  <span>农历</span>
                  <input
                    type="number"
                    aria-label="农历月"
                    min={1}
                    max={12}
                    value={draft.month}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        month: clampInt(e.target.value, 1, 12, 1),
                      })
                    }
                    className="control-surface w-12 px-2 py-1 text-xs"
                  />
                  <span>月</span>
                  <input
                    type="number"
                    aria-label="农历日"
                    min={1}
                    max={30}
                    value={draft.day}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        day: clampInt(e.target.value, 1, 30, 1),
                      })
                    }
                    className="control-surface w-12 px-2 py-1 text-xs"
                  />
                  <span>日</span>
                </div>
                <div className="flex items-center gap-3">
                  <label className="flex items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={draft.repeat_leap_month}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          repeat_leap_month: e.target.checked,
                        })
                      }
                    />
                    <span>闰月重复</span>
                  </label>
                  <label className="flex items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={draft.clamp_short_month}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          clamp_short_month: e.target.checked,
                        })
                      }
                    />
                    <span>小月取廿九</span>
                  </label>
                </div>
              </div>
            )}

            {draft.type === "cn_workday" && (
              <p className="text-[0.6875rem] leading-relaxed">
                按中国法定工作日重复（自动跳过节假日并包含调休补班）。
              </p>
            )}

            {draft.type === "cn_holiday" && (
              <p className="text-[0.6875rem] leading-relaxed">
                仅在中国法定节假日期间重复。
              </p>
            )}

            {draft.type === "after_completion" && (
              <label className="flex items-center gap-2">
                <span>完成后间隔</span>
                <input
                  type="number"
                  aria-label="重复间隔"
                  min={1}
                  max={3650}
                  value={draft.interval_days}
                  onChange={(e) =>
                    setDraft({
                      type: "after_completion",
                      interval_days: clampInt(e.target.value, 1, 3650, 1),
                    })
                  }
                  className="control-surface w-16 px-2 py-1 text-xs"
                />
                <span>天</span>
              </label>
            )}
          </div>

          {/* Preview & actions */}
          <div className="flex items-center justify-between gap-2 pt-0.5">
            <span
              className="truncate text-[0.6875rem]"
              style={{ color: "var(--text-tertiary)" }}
            >
              {formatRecurrenceSummary(draft)}
            </span>
            <div className="flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                onClick={handleClear}
                className="dida-transition rounded-lg px-2 py-1 text-[0.6875rem] font-medium hover:bg-black/5 dark:hover:bg-white/10"
                style={{ color: "var(--text-secondary)" }}
              >
                不重复
              </button>
              <button
                type="button"
                onClick={handleApply}
                className="dida-transition rounded-lg px-2.5 py-1 text-[0.6875rem] font-medium text-white hover:brightness-105"
                style={{ backgroundColor: "var(--accent)" }}
              >
                应用
              </button>
            </div>
          </div>
        </div>
      </SpringPopover>
    </div>
  );
}
