import { useEffect, useState } from "react";
import {
  BellRing,
  CheckCircle2,
  Lock,
  Power,
  Sparkles,
  Timer,
  Unlock,
  X,
} from "lucide-react";
import {
  api,
  type DeviceReminderPolicy,
  type ReminderMode,
  type WidgetRuntimeInfo,
} from "../lib/api";

interface WidgetMeta {
  kind: "capsule";
  label: string;
  description: string;
  icon: typeof Timer;
}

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

export function SettingsDesktopTab() {
  const [widgetMap, setWidgetMap] = useState<Record<string, WidgetRuntimeInfo>>({});
  const [autostartEnabled, setAutostartEnabled] = useState(false);
  const [policy, setPolicy] = useState<DeviceReminderPolicy>("all");
  const [loading, setLoading] = useState(true);
  const [busyKeys, setBusyKeys] = useState<Set<string>>(() => new Set());
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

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
    void Promise.all([
      api.widgetListState(),
      api.autostartGet(),
      api.deviceReminderPolicyGet(),
    ])
      .then(([widgets, autostart, loadedPolicy]) => {
        if (cancelled) return;
        const nextMap: Record<string, WidgetRuntimeInfo> = {};
        for (const info of widgets) {
          nextMap[info.kind] = info;
        }
        setWidgetMap(nextMap);
        setAutostartEnabled(Boolean(autostart));
        setPolicy(loadedPolicy);
      })
      .catch((err) => {
        if (cancelled) return;
        setError(errorMessage(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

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
      await api.reminderTest(mode);
      setStatusMessage(mode === "strong" ? "已触发强提醒测试" : "已触发轻提醒测试");
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      removeBusy(busyId);
    }
  }

  return (
    <div data-testid="settings-desktop-tab" className="space-y-6">
      {error && (
        <div
          role="alert"
          className="flex items-center justify-between gap-2 rounded-xl border px-3 py-2 text-xs"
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
          className="flex items-center justify-between gap-2 rounded-xl px-3 py-2 text-xs"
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

      {/* Floating Pomodoro capsule */}
      <section className="space-y-2.5">
        <div className="flex items-center justify-between gap-2">
          <h3
            className="text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            桌面悬浮胶囊
          </h3>
          {loading && (
            <span className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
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
                className="flex flex-col justify-between gap-3 border p-3.5"
                style={{
                  borderRadius: "var(--radius-control)",
                  borderColor: info.open ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: info.open ? "var(--accent-soft)" : "var(--bg-elevated)",
                }}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div
                      className="flex items-center gap-1.5 text-xs font-semibold"
                      style={{ color: "var(--text-primary)" }}
                    >
                      <Icon size={14} style={{ color: "var(--accent)" }} />
                      <span className="truncate">{item.label}</span>
                    </div>
                    <p
                      className="mt-1 text-[0.6875rem]"
                      style={{ color: "var(--text-tertiary)" }}
                    >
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
                    className="dida-transition flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 disabled:opacity-50"
                    style={{
                      backgroundColor: info.open ? "var(--accent)" : "var(--border-strong)",
                    }}
                  >
                    <span
                      className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                      style={{
                        transform: info.open ? "translateX(16px)" : "translateX(0)",
                      }}
                    />
                  </button>
                </div>

                <div
                  className="flex items-center justify-between pt-2 text-[0.6875rem]"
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
                    className="dida-transition rounded-md border px-2 py-0.5 text-[0.6875rem] font-medium disabled:opacity-50"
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

      {/* Quick Capture & Autostart */}
      <section
        className="space-y-3 pt-4"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <h3
          className="text-xs font-semibold"
          style={{ color: "var(--text-primary)" }}
        >
          快捷入口与启动
        </h3>

        <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
          <div
            className="flex items-center justify-between gap-2 border p-3"
            style={{
              borderRadius: "var(--radius-control)",
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
            }}
          >
            <div className="min-w-0">
              <p
                className="flex items-center gap-1.5 text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                <Sparkles size={13} style={{ color: "var(--accent)" }} />
                全局快添
              </p>
              <p
                className="mt-0.5 text-[0.6875rem]"
                style={{ color: "var(--text-tertiary)" }}
              >
                随时呼出自然语言速记面板
              </p>
            </div>
            <button
              type="button"
              disabled={busyKeys.has("quick-capture")}
              onClick={() => void handleQuickCapture()}
              className="dida-transition shrink-0 px-2.5 py-1.5 text-xs font-medium text-white disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                backgroundColor: "var(--accent)",
              }}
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
            className="dida-transition flex items-center justify-between gap-2 border p-3 text-left disabled:opacity-50"
            style={{
              borderRadius: "var(--radius-control)",
              borderColor: autostartEnabled ? "var(--accent)" : "var(--border-subtle)",
              backgroundColor: autostartEnabled ? "var(--accent-soft)" : "var(--bg-elevated)",
            }}
          >
            <div className="min-w-0">
              <p
                className="flex items-center gap-1.5 text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                <Power size={13} style={{ color: "var(--accent)" }} />
                开机自动启动
              </p>
              <p
                className="mt-0.5 text-[0.6875rem]"
                style={{ color: "var(--text-tertiary)" }}
              >
                登录 Windows 后自动驻留系统托盘
              </p>
            </div>
            <span
              className="flex h-5 w-9 shrink-0 items-center rounded-full p-0.5 transition-colors"
              style={{
                backgroundColor: autostartEnabled ? "var(--accent)" : "var(--border-strong)",
              }}
            >
              <span
                className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
                style={{
                  transform: autostartEnabled ? "translateX(16px)" : "translateX(0)",
                }}
              />
            </span>
          </button>
        </div>
      </section>

      {/* Device-local Reminder Policy */}
      <section
        className="space-y-2.5 pt-4"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <div>
          <h3
            className="text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            本机提醒策略
          </h3>
          <p
            className="mt-0.5 text-[0.6875rem]"
            style={{ color: "var(--text-tertiary)" }}
          >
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
                className="dida-transition flex flex-col items-start gap-1 border p-3 text-left disabled:opacity-50"
                style={{
                  borderRadius: "var(--radius-control)",
                  borderColor: active ? "var(--accent)" : "var(--border-subtle)",
                  backgroundColor: active ? "var(--accent-soft)" : "var(--bg-elevated)",
                }}
              >
                <span
                  className="text-xs font-semibold"
                  style={{ color: active ? "var(--accent)" : "var(--text-primary)" }}
                >
                  {opt.label}
                </span>
                <span
                  className="text-[0.6875rem] leading-snug"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  {opt.description}
                </span>
              </button>
            );
          })}
        </div>
      </section>

      {/* Reminder Test */}
      <section
        className="space-y-2.5 pt-4"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <BellRing size={14} style={{ color: "var(--accent)" }} />
              提醒效果验证
            </h3>
            <p
              className="mt-0.5 text-[0.6875rem]"
              style={{ color: "var(--text-tertiary)" }}
            >
              轻提醒与强提醒均会弹出交互式提醒卡片（支持一键开始专注与 10/20/30/60 分钟推迟）
            </p>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={busyKeys.has("remind:soft")}
              onClick={() => void handleTestReminder("soft")}
              className="dida-transition border px-3 py-1.5 text-xs font-medium disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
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
              className="dida-transition px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                backgroundColor: "#ef4444",
              }}
            >
              测试强提醒
            </button>
          </div>
        </div>
      </section>
    </div>
  );
}
