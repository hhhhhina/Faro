import { useCallback, useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  Cloud,
  Copy,
  Eye,
  EyeOff,
  KeyRound,
  Laptop,
  QrCode,
  RefreshCw,
  ShieldCheck,
  Smartphone,
  Trash2,
  Upload,
  Wifi,
  WifiOff,
  X,
} from "lucide-react";
import {
  api,
  type DesktopSyncStatus,
  type LanClientStatus,
  type PairingSessionPublic,
  type WebDavConfigInput,
  type WebDavPublicConfig,
  type WebDavSyncSummary,
} from "../lib/api";
import { isAndroidNative, rescheduleAndroidAlarms } from "../lib/androidBridge";
import { useAppStore } from "../stores/appStore";
import { useThemeStore } from "../stores/themeStore";

const JIANGUOYUN_WEBDAV_URL = "https://dav.jianguoyun.com/dav/";
const DEFAULT_REMOTE_ROOT = "/DidaLike/sync";
const DEFAULT_INTERVAL_SEC = 300;

function parsePairingPayload(raw: string): {
  hostAddr?: string;
  code6?: string;
  secret?: string;
} | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  if (trimmed.startsWith("faro://") || trimmed.startsWith("didalike://")) {
    try {
      const normalized = trimmed.replace(/^(?:faro|didalike):\/\//i, "https://");
      const url = new URL(normalized);
      const host = url.searchParams.get("host")?.trim();
      const port = url.searchParams.get("port")?.trim();
      const code = (
        url.searchParams.get("code") ?? url.searchParams.get("code_6")
      )?.trim();
      const secret = url.searchParams.get("secret")?.trim();
      const hostAddr = host
        ? port && !host.includes(":")
          ? `${host}:${port}`
          : host
        : undefined;
      if (hostAddr || code) {
        return {
          hostAddr,
          code6: code || undefined,
          secret: secret || undefined,
        };
      }
    } catch {
      return null;
    }
  }

  if (trimmed.startsWith("{")) {
    try {
      const parsed = JSON.parse(trimmed) as Record<string, unknown>;
      const directAddr =
        typeof parsed.host_addr === "string" ? parsed.host_addr.trim() : "";
      const host =
        typeof parsed.host === "string"
          ? parsed.host.trim()
          : Array.isArray(parsed.host_addresses) &&
              typeof parsed.host_addresses[0] === "string"
            ? parsed.host_addresses[0].trim()
            : "";
      const port =
        typeof parsed.port === "number" || typeof parsed.port === "string"
          ? String(parsed.port).trim()
          : "";
      const hostAddr =
        directAddr ||
        (host ? (port && !host.includes(":") ? `${host}:${port}` : host) : "");
      const codeRaw =
        typeof parsed.code_6 === "string"
          ? parsed.code_6
          : typeof parsed.code === "string"
            ? parsed.code
            : "";
      const code6 = codeRaw.trim();
      const secret =
        typeof parsed.secret === "string" ? parsed.secret.trim() : "";
      if (hostAddr || code6) {
        return {
          hostAddr: hostAddr || undefined,
          code6: code6 || undefined,
          secret: secret || undefined,
        };
      }
    } catch {
      return null;
    }
  }

  return null;
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function clampInterval(value: number): number {
  if (!Number.isFinite(value)) return DEFAULT_INTERVAL_SEC;
  return Math.min(86400, Math.max(30, Math.round(value)));
}

function parseIntervalDraft(raw: string): number {
  const trimmed = raw.trim();
  if (!trimmed) return DEFAULT_INTERVAL_SEC;
  return clampInterval(Number(trimmed));
}

function formatCountdown(remainingMs: number): string {
  const totalSec = Math.max(0, Math.ceil(remainingMs / 1000));
  const mins = String(Math.floor(totalSec / 60)).padStart(2, "0");
  const secs = String(totalSec % 60).padStart(2, "0");
  return `${mins}:${secs}`;
}

function formatTimestamp(ms: number | null, fallback: string): string {
  if (ms === null || !Number.isFinite(ms)) return fallback;
  try {
    return new Date(ms).toLocaleString("zh-CN");
  } catch {
    return new Date(ms).toISOString();
  }
}

export function SettingsSyncTab() {
  const androidMode = isAndroidNative();
  const mountedRef = useRef(true);
  const statusSeqRef = useRef(0);
  const pairingSeqRef = useRef(0);
  const recoverySeqRef = useRef(0);
  const inFlightStatusCountRef = useRef(0);
  const pairingRef = useRef<PairingSessionPublic | null>(null);
  const pairingBusyRef = useRef(false);
  const [status, setStatus] = useState<DesktopSyncStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyKeys, setBusyKeys] = useState<Set<string>>(() => new Set());
  const [error, setError] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  // Android LAN client state
  const [lanClientStatus, setLanClientStatus] = useState<LanClientStatus | null>(null);
  const [lanQrDraft, setLanQrDraft] = useState("");
  const [lanHostAddrDraft, setLanHostAddrDraft] = useState("");
  const [lanCodeDraft, setLanCodeDraft] = useState("");
  const [lanDeviceNameDraft, setLanDeviceNameDraft] = useState("");
  const [lanPairSecret, setLanPairSecret] = useState<string | null>(null);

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

  // LAN pairing session
  const [pairing, setPairing] = useState<PairingSessionPublic | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());

  // Vault recovery code (kept hidden until explicitly revealed)
  const [recoveryCode, setRecoveryCode] = useState<string | null>(null);
  const [showImportRecovery, setShowImportRecovery] = useState(false);
  const [recoveryDraft, setRecoveryDraft] = useState("");

  // WebDAV form state
  const [webdavEnabled, setWebdavEnabled] = useState(false);
  const [webdavBaseUrl, setWebdavBaseUrl] = useState("");
  const [webdavUsername, setWebdavUsername] = useState("");
  const [webdavPasswordDraft, setWebdavPasswordDraft] = useState("");
  const [webdavHasPassword, setWebdavHasPassword] = useState(false);
  const [clearPassword, setClearPassword] = useState(false);
  const [webdavRemoteRoot, setWebdavRemoteRoot] = useState(DEFAULT_REMOTE_ROOT);
  const [webdavIntervalDraft, setWebdavIntervalDraft] = useState<string>(
    String(DEFAULT_INTERVAL_SEC),
  );
  const [webdavLastSyncAt, setWebdavLastSyncAt] = useState<number | null>(null);
  const [webdavLastError, setWebdavLastError] = useState<string | null>(null);
  const [lastSyncSummary, setLastSyncSummary] = useState<WebDavSyncSummary | null>(null);

  const applyWebdavConfig = useCallback(
    (cfg: WebDavPublicConfig, syncFormFields: boolean) => {
      setWebdavHasPassword(cfg.has_password);
      setWebdavLastSyncAt(cfg.last_sync_at);
      setWebdavLastError(cfg.last_error);
      if (syncFormFields) {
        setWebdavEnabled(cfg.enabled);
        setWebdavBaseUrl(cfg.base_url);
        setWebdavUsername(cfg.username);
        setWebdavRemoteRoot(cfg.remote_root || DEFAULT_REMOTE_ROOT);
        setWebdavIntervalDraft(
          String(clampInterval(cfg.auto_sync_interval_sec || DEFAULT_INTERVAL_SEC)),
        );
        setWebdavPasswordDraft("");
        setClearPassword(false);
      }
    },
    [],
  );

  const loadStatus = useCallback(
    async ({ syncWebdavForm = true }: { syncWebdavForm?: boolean } = {}) => {
      const statusSeq = ++statusSeqRef.current;
      const pairingSeq = pairingSeqRef.current;
      inFlightStatusCountRef.current += 1;
      try {
        const [next, nextLanClient] = await Promise.all([
          api.syncStatus(),
          androidMode ? api.syncLanClientStatus() : Promise.resolve(null),
        ]);
        if (!mountedRef.current || statusSeq !== statusSeqRef.current) return null;
        setStatus(next);
        if (androidMode) {
          setLanClientStatus(nextLanClient);
        }
        const currentNow = Date.now();
        setNowMs(currentNow);
        if (pairingSeq === pairingSeqRef.current) {
          const activePairing = next.lan.active_pairing;
          setPairing(
            activePairing && activePairing.expires_at_ms > currentNow
              ? activePairing
              : null,
          );
        }
        applyWebdavConfig(next.webdav, syncWebdavForm);
        return next;
      } catch (err) {
        if (!mountedRef.current || statusSeq !== statusSeqRef.current) return null;
        setError(errorMessage(err));
        return null;
      } finally {
        inFlightStatusCountRef.current = Math.max(0, inFlightStatusCountRef.current - 1);
      }
    },
    [androidMode, applyWebdavConfig],
  );

  useEffect(() => {
    mountedRef.current = true;
    setLoading(true);
    setError(null);
    void loadStatus({ syncWebdavForm: true }).finally(() => {
      if (mountedRef.current) setLoading(false);
    });
    return () => {
      mountedRef.current = false;
      statusSeqRef.current += 1;
      pairingSeqRef.current += 1;
      recoverySeqRef.current += 1;
      setRecoveryCode(null);
    };
  }, [loadStatus]);

  useEffect(() => {
    if (!pairing) return;
    setNowMs(Date.now());
    const timer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 1000);
    return () => window.clearInterval(timer);
  }, [pairing]);

  const activePairingId = pairing?.session_id ?? null;

  useEffect(() => {
    if (!activePairingId) return;
    const pollTimer = window.setInterval(() => {
      if (pairingBusyRef.current || inFlightStatusCountRef.current > 0) return;
      const currentPairing = pairingRef.current;
      if (!currentPairing || currentPairing.expires_at_ms <= Date.now()) return;
      void loadStatus({ syncWebdavForm: false });
    }, 2000);
    return () => window.clearInterval(pollTimer);
  }, [activePairingId, loadStatus]);

  useEffect(() => {
    if (!pairing) return;
    if (pairing.expires_at_ms <= nowMs) {
      pairingSeqRef.current += 1;
      setPairing(null);
      setStatusMessage("配对码已过期，请重新生成");
      void loadStatus({ syncWebdavForm: false });
    }
  }, [pairing, nowMs, loadStatus]);

  async function handleRefreshStatus() {
    addBusy("status-refresh");
    setError(null);
    try {
      await loadStatus({ syncWebdavForm: false });
    } finally {
      if (mountedRef.current) removeBusy("status-refresh");
    }
  }

  function buildWebdavInput(): WebDavConfigInput {
    const parsedInterval = parseIntervalDraft(webdavIntervalDraft);
    const input: WebDavConfigInput = {
      enabled: webdavEnabled,
      base_url: webdavBaseUrl.trim(),
      username: webdavUsername.trim(),
      remote_root: webdavRemoteRoot.trim() || DEFAULT_REMOTE_ROOT,
      auto_sync_interval_sec: parsedInterval,
    };
    if (clearPassword) {
      input.clear_password = true;
    } else if (webdavPasswordDraft.length > 0) {
      input.password = webdavPasswordDraft;
    }
    return input;
  }

  async function copyText(text: string, label: string) {
    setError(null);
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
        if (mountedRef.current) setStatusMessage(`已复制${label}`);
      } else {
        setError(`当前环境不支持自动复制，请手动复制${label}`);
      }
    } catch (err) {
      if (mountedRef.current) setError(`复制${label}失败：${errorMessage(err)}`);
    }
  }

  async function handleStartPairing() {
    const pairingSeq = ++pairingSeqRef.current;
    statusSeqRef.current += 1;
    addBusy("pairing-start");
    setError(null);
    setStatusMessage(null);
    try {
      const session = await api.syncPairingStart();
      if (!mountedRef.current || pairingSeq !== pairingSeqRef.current) return;
      statusSeqRef.current += 1;
      setNowMs(Date.now());
      setPairing(session);
      setStatus((prev) =>
        prev ? { ...prev, lan: { ...prev.lan, active_pairing: session } } : prev,
      );
      setStatusMessage("已生成新的配对二维码与 6 位配对码");
    } catch (err) {
      if (mountedRef.current && pairingSeq === pairingSeqRef.current) {
        setError(errorMessage(err));
      }
    } finally {
      if (mountedRef.current) removeBusy("pairing-start");
    }
  }

  async function handleCancelPairing() {
    const pairingSeq = ++pairingSeqRef.current;
    statusSeqRef.current += 1;
    addBusy("pairing-cancel");
    setError(null);
    setStatusMessage(null);
    try {
      await api.syncPairingCancel();
      if (!mountedRef.current || pairingSeq !== pairingSeqRef.current) return;
      statusSeqRef.current += 1;
      setPairing(null);
      setStatus((prev) =>
        prev ? { ...prev, lan: { ...prev.lan, active_pairing: null } } : prev,
      );
      setStatusMessage("已取消当前配对会话");
    } catch (err) {
      if (mountedRef.current && pairingSeq === pairingSeqRef.current) {
        setError(errorMessage(err));
      }
    } finally {
      if (mountedRef.current) removeBusy("pairing-cancel");
    }
  }

  async function handleRevokeDevice(deviceId: string) {
    const key = `revoke:${deviceId}`;
    addBusy(key);
    setError(null);
    setStatusMessage(null);
    try {
      await api.syncDeviceRevoke(deviceId);
      if (!mountedRef.current) return;
      await loadStatus({ syncWebdavForm: false });
      if (mountedRef.current) setStatusMessage("已移除设备授权");
    } catch (err) {
      if (mountedRef.current) setError(errorMessage(err));
    } finally {
      if (mountedRef.current) removeBusy(key);
    }
  }

  async function handleRevealRecoveryCode() {
    const recoverySeq = ++recoverySeqRef.current;
    addBusy("recovery-reveal");
    setError(null);
    setStatusMessage(null);
    try {
      const code = await api.syncRecoveryCodeExport();
      if (!mountedRef.current || recoverySeq !== recoverySeqRef.current) return;
      setRecoveryCode(code);
    } catch (err) {
      if (mountedRef.current && recoverySeq === recoverySeqRef.current) {
        setError(errorMessage(err));
      }
    } finally {
      if (mountedRef.current) removeBusy("recovery-reveal");
    }
  }

  async function handleImportRecoveryCode() {
    const trimmed = recoveryDraft.trim();
    if (!trimmed) {
      setError("请输入有效的恢复码");
      return;
    }
    const recoverySeq = ++recoverySeqRef.current;
    statusSeqRef.current += 1;
    addBusy("recovery-import");
    setError(null);
    setStatusMessage(null);
    try {
      const updated = await api.syncRecoveryCodeImport(trimmed);
      if (!mountedRef.current || recoverySeq !== recoverySeqRef.current) return;
      statusSeqRef.current += 1;
      setStatus(updated);
      applyWebdavConfig(updated.webdav, false);
      setRecoveryCode(null);
      setRecoveryDraft("");
      setShowImportRecovery(false);
      setStatusMessage("已导入新恢复码，仓库密钥指纹已更新");
    } catch (err) {
      if (mountedRef.current && recoverySeq === recoverySeqRef.current) {
        setError(errorMessage(err));
      }
    } finally {
      if (mountedRef.current) removeBusy("recovery-import");
    }
  }

  function handleApplyJianguoyunPreset() {
    setWebdavBaseUrl(JIANGUOYUN_WEBDAV_URL);
    if (!webdavRemoteRoot.trim()) {
      setWebdavRemoteRoot(DEFAULT_REMOTE_ROOT);
    }
    setStatusMessage("已填入坚果云 WebDAV 地址");
  }

  async function handleSaveWebdav() {
    statusSeqRef.current += 1;
    addBusy("webdav-save");
    setError(null);
    setStatusMessage(null);
    try {
      const saved = await api.syncWebdavSave(buildWebdavInput());
      if (!mountedRef.current) return;
      statusSeqRef.current += 1;
      applyWebdavConfig(saved, true);
      setStatus((prev) => (prev ? { ...prev, webdav: saved } : prev));
      setStatusMessage("WebDAV 配置已保存");
    } catch (err) {
      if (mountedRef.current) setError(errorMessage(err));
    } finally {
      if (mountedRef.current) removeBusy("webdav-save");
    }
  }

  async function handleTestWebdav() {
    addBusy("webdav-test");
    setError(null);
    setStatusMessage(null);
    try {
      await api.syncWebdavTest(buildWebdavInput());
      if (!mountedRef.current) return;
      setStatusMessage("WebDAV 连接测试成功");
    } catch (err) {
      if (mountedRef.current) setError(errorMessage(err));
    } finally {
      if (mountedRef.current) removeBusy("webdav-test");
    }
  }

  async function handleSyncNow() {
    addBusy("webdav-sync");
    setError(null);
    setStatusMessage(null);
    try {
      const summary = await api.syncWebdavSyncNow();
      if (!mountedRef.current) return;
      setLastSyncSummary(summary);
      setStatusMessage(
        `上传 ${summary.uploaded_ops} 条 · 拉取 ${summary.downloaded_chunks} 个分片 · 应用 ${summary.applied_ops} 条`,
      );
      await loadStatus({ syncWebdavForm: false });
      if (summary.applied_ops > 0) {
        useAppStore.getState().bumpDataVersion();
        await Promise.all([
          useAppStore.getState().refreshAll(),
          useThemeStore.getState().loadAppearance(),
        ]);
      }
    } catch (err) {
      if (mountedRef.current) {
        setError(errorMessage(err));
        void loadStatus({ syncWebdavForm: false });
      }
    } finally {
      if (mountedRef.current) removeBusy("webdav-sync");
    }
  }

  function handleQrPayloadChange(nextRaw: string) {
    setLanQrDraft(nextRaw);
    const parsed = parsePairingPayload(nextRaw);
    if (!parsed) {
      if (!nextRaw.trim()) setLanPairSecret(null);
      return;
    }
    if (parsed.hostAddr) setLanHostAddrDraft(parsed.hostAddr);
    if (parsed.code6) setLanCodeDraft(parsed.code6);
    setLanPairSecret(parsed.secret ?? null);
    setError(null);
    setStatusMessage("已自动解析配对二维码中的主机地址与 6 位码");
  }

  async function handleLanPairWithHost() {
    const addr = lanHostAddrDraft.trim();
    const code = lanCodeDraft.trim();
    if (!addr) {
      setError("请输入 Windows 主机局域网地址（例如 192.168.1.100:47821）");
      return;
    }
    if (!/^\d{6}$/.test(code)) {
      setError("请输入 6 位数字配对码");
      return;
    }
    addBusy("lan-client-pair");
    setError(null);
    setStatusMessage(null);
    try {
      const res = await api.syncLanPairWithHost(
        addr,
        code,
        lanDeviceNameDraft.trim() || null,
        lanPairSecret,
      );
      if (!mountedRef.current) return;
      setLanClientStatus({
        paired: res.paired,
        host_device_id: res.host_device_id,
        host_addr: res.host_addr,
      });
      setLanQrDraft("");
      setLanCodeDraft("");
      setLanPairSecret(null);
      rescheduleAndroidAlarms();
      if (res.applied_ops > 0) {
        useAppStore.getState().bumpDataVersion();
        await Promise.all([
          useAppStore.getState().refreshAll(),
          useThemeStore.getState().loadAppearance(),
        ]);
      }
      if (mountedRef.current) {
        setStatusMessage(
          res.applied_ops > 0
            ? `已配对主机 ${res.host_addr}，同步应用 ${res.applied_ops} 条变更`
            : `已成功配对主机 ${res.host_addr}`,
        );
      }
    } catch (err) {
      if (mountedRef.current) setError(errorMessage(err));
    } finally {
      if (mountedRef.current) removeBusy("lan-client-pair");
    }
  }

  async function handleLanClientSyncNow() {
    addBusy("lan-client-sync");
    setError(null);
    setStatusMessage(null);
    try {
      const summary = await api.syncLanSyncNow();
      if (!mountedRef.current) return;
      rescheduleAndroidAlarms();
      if (summary.applied_ops > 0) {
        useAppStore.getState().bumpDataVersion();
        await Promise.all([
          useAppStore.getState().refreshAll(),
          useThemeStore.getState().loadAppearance(),
        ]);
      }
      if (mountedRef.current) {
        setStatusMessage(
          `局域网同步完成：推送 ${summary.pushed_ops} 条 · 拉取 ${summary.pulled_ops} 条 · 应用 ${summary.applied_ops} 条`,
        );
      }
    } catch (err) {
      if (mountedRef.current) setError(errorMessage(err));
    } finally {
      if (mountedRef.current) removeBusy("lan-client-sync");
    }
  }

  async function handleLanClientUnpair() {
    addBusy("lan-client-unpair");
    setError(null);
    setStatusMessage(null);
    try {
      await api.syncLanUnpair();
      if (!mountedRef.current) return;
      setLanClientStatus({
        paired: false,
        host_device_id: null,
        host_addr: null,
      });
      rescheduleAndroidAlarms();
      setStatusMessage("已解除 Windows 局域网主机配对");
    } catch (err) {
      if (mountedRef.current) setError(errorMessage(err));
    } finally {
      if (mountedRef.current) removeBusy("lan-client-unpair");
    }
  }

  const lan = status?.lan ?? null;
  const lanClientBusy =
    busyKeys.has("lan-client-pair") ||
    busyKeys.has("lan-client-sync") ||
    busyKeys.has("lan-client-unpair");
  const pairingBusy = busyKeys.has("pairing-start") || busyKeys.has("pairing-cancel");
  pairingRef.current = pairing;
  pairingBusyRef.current = pairingBusy;
  const recoveryBusy = busyKeys.has("recovery-reveal") || busyKeys.has("recovery-import");
  const webdavBusy =
    busyKeys.has("webdav-save") ||
    busyKeys.has("webdav-test") ||
    busyKeys.has("webdav-sync");
  const activeDevices = (status?.paired_devices ?? []).filter(
    (device) => device.revoked_at === null,
  );
  const connectedSet = new Set(lan?.connected_ws_devices ?? []);
  const remainingMs = pairing ? Math.max(0, pairing.expires_at_ms - nowMs) : 0;

  return (
    <div data-testid="settings-sync-tab" className="space-y-6">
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
            aria-label="关闭同步错误提示"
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
            aria-label="关闭同步状态提示"
            onClick={() => setStatusMessage(null)}
            className="rounded p-0.5 hover:bg-black/5"
          >
            <X size={13} />
          </button>
        </div>
      )}

      {androidMode ? (
        /* Android LAN Sync Client Pairing Section */
        <section
          data-testid="android-lan-client-card"
          className="space-y-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3
                className="flex items-center gap-1.5 text-xs font-semibold"
                style={{ color: "var(--text-primary)" }}
              >
                <Wifi size={14} style={{ color: "var(--accent)" }} />
                连接 Windows 局域网同步主机
              </h3>
              <p
                className="mt-0.5 text-[0.6875rem]"
                style={{ color: "var(--text-tertiary)" }}
              >
                与同一 Wi-Fi 下的 Windows 桌面端配对后，将自动加密双向同步并刷新桌面小组件
              </p>
            </div>
            <button
              type="button"
              aria-label="刷新同步状态"
              disabled={loading || busyKeys.has("status-refresh")}
              onClick={() => void handleRefreshStatus()}
              className="dida-transition inline-flex items-center gap-1 border px-2 py-1 text-[0.6875rem] font-medium disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-secondary)",
              }}
            >
              <RefreshCw
                size={11}
                className={busyKeys.has("status-refresh") ? "animate-spin" : ""}
              />
              刷新
            </button>
          </div>

          <div
            className="space-y-3 border p-3.5"
            style={{
              borderRadius: "var(--radius-control)",
              borderColor: lanClientStatus?.paired ? "var(--accent)" : "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
            }}
          >
            {lanClientStatus?.paired ? (
              <div className="space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="space-y-1">
                    <span
                      className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[0.6875rem] font-medium"
                      style={{
                        backgroundColor: "rgba(16, 185, 129, 0.14)",
                        color: "#059669",
                      }}
                    >
                      <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                      已配对主机: {lanClientStatus.host_addr}
                    </span>
                    {lanClientStatus.host_device_id && (
                      <p
                        className="text-[0.6875rem]"
                        style={{ color: "var(--text-tertiary)" }}
                      >
                        主机设备 ID：
                        <code className="font-mono">{lanClientStatus.host_device_id}</code>
                      </p>
                    )}
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    disabled={lanClientBusy}
                    onClick={() => void handleLanClientSyncNow()}
                    className="dida-transition inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                    style={{
                      borderRadius: "var(--radius-control)",
                      backgroundColor: "var(--accent)",
                    }}
                  >
                    <RefreshCw
                      size={12}
                      className={busyKeys.has("lan-client-sync") ? "animate-spin" : ""}
                    />
                    立即同步
                  </button>
                  <button
                    type="button"
                    disabled={lanClientBusy}
                    onClick={() => void handleLanClientUnpair()}
                    className="dida-transition inline-flex items-center gap-1 border px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                    style={{
                      borderRadius: "var(--radius-control)",
                      borderColor: "rgba(239, 68, 68, 0.35)",
                      backgroundColor: "rgba(239, 68, 68, 0.08)",
                      color: "#ef4444",
                    }}
                  >
                    <Trash2 size={12} />
                    解除配对
                  </button>
                </div>
              </div>
            ) : (
              <div className="space-y-3">
                <label className="block space-y-1 text-xs">
                  <span style={{ color: "var(--text-secondary)" }}>
                    粘贴配对二维码内容（可选）
                  </span>
                  <input
                    type="text"
                    aria-label="粘贴配对二维码内容"
                    value={lanQrDraft}
                    onChange={(e) => handleQrPayloadChange(e.target.value)}
                    placeholder="粘贴 faro://pair?... 或 JSON 自动填入地址与 6 位码"
                    className="control-surface w-full px-3 py-1.5 font-mono text-xs"
                  />
                </label>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <label className="space-y-1 text-xs">
                    <span style={{ color: "var(--text-secondary)" }}>主机地址</span>
                    <input
                      type="text"
                      aria-label="主机地址"
                      value={lanHostAddrDraft}
                      onChange={(e) => {
                        setLanHostAddrDraft(e.target.value);
                        setLanPairSecret(null);
                      }}
                      placeholder="192.168.1.100:47821"
                      className="control-surface w-full px-3 py-1.5 font-mono text-xs"
                    />
                  </label>

                  <label className="space-y-1 text-xs">
                    <span style={{ color: "var(--text-secondary)" }}>6 位配对码</span>
                    <input
                      type="text"
                      inputMode="numeric"
                      maxLength={6}
                      aria-label="6 位配对码"
                      value={lanCodeDraft}
                      onChange={(e) => {
                        setLanCodeDraft(e.target.value.replace(/\D/g, "").slice(0, 6));
                        setLanPairSecret(null);
                      }}
                      placeholder="例如 482913"
                      className="control-surface w-full px-3 py-1.5 font-mono text-xs tracking-widest"
                    />
                  </label>

                  <label className="space-y-1 text-xs sm:col-span-2">
                    <span style={{ color: "var(--text-secondary)" }}>本机设备名称（可选）</span>
                    <input
                      type="text"
                      aria-label="本机设备名称"
                      value={lanDeviceNameDraft}
                      onChange={(e) => setLanDeviceNameDraft(e.target.value)}
                      placeholder="例如 小米手机 / Xiaomi Pad"
                      className="control-surface w-full px-3 py-1.5 text-xs"
                    />
                  </label>
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <button
                    type="button"
                    disabled={loading || lanClientBusy}
                    onClick={() => void handleLanPairWithHost()}
                    className="dida-transition inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                    style={{
                      borderRadius: "var(--radius-control)",
                      backgroundColor: "var(--accent)",
                    }}
                  >
                    <QrCode size={13} />
                    配对并同步
                  </button>
                </div>
              </div>
            )}
          </div>
        </section>
      ) : (
        <>
          {/* Section 1: LAN Real-time Sync & Pairing */}
          <section data-testid="lan-sync-section" className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Wifi size={14} style={{ color: "var(--accent)" }} />
              局域网实时同步与设备配对
            </h3>
            <p className="mt-0.5 text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
              同一 Wi-Fi 下自动发现并端到端加密同步，支持二维码与 6 位码配对
            </p>
          </div>
          <div className="flex items-center gap-2">
            {loading && (
              <span className="text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
                读取状态中...
              </span>
            )}
            <button
              type="button"
              aria-label="刷新同步状态"
              disabled={loading || busyKeys.has("status-refresh")}
              onClick={() => void handleRefreshStatus()}
              className="dida-transition inline-flex items-center gap-1 border px-2 py-1 text-[0.6875rem] font-medium disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-secondary)",
              }}
            >
              <RefreshCw
                size={11}
                className={busyKeys.has("status-refresh") ? "animate-spin" : ""}
              />
              刷新
            </button>
          </div>
        </div>

        <div
          className="space-y-3 border p-3.5"
          style={{
            borderRadius: "var(--radius-control)",
            borderColor: "var(--border-subtle)",
            backgroundColor: "var(--bg-elevated)",
          }}
        >
          <div className="flex flex-wrap items-center gap-2 text-[0.6875rem]">
            {lan?.running ? (
              <>
                <span
                  className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 font-medium"
                  style={{
                    backgroundColor: "rgba(16, 185, 129, 0.14)",
                    color: "#059669",
                  }}
                >
                  <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                  运行中 · 端口 {lan.port}
                </span>
                <span
                  className="inline-flex items-center gap-1 rounded-full border px-2.5 py-1 font-mono"
                  style={{
                    borderColor: "var(--border-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  {lan.mdns_service} {lan.mdns_active ? "已广播" : "未启用"}
                </span>
                <span
                  className="inline-flex items-center gap-1 rounded-full px-2.5 py-1 font-medium"
                  style={{
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--accent)",
                  }}
                >
                  在线设备 {lan.connected_ws_devices.length} 台
                </span>
              </>
            ) : (
              <span
                className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 font-medium"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  color: "var(--text-secondary)",
                }}
              >
                <WifiOff size={12} />
                局域网同步未启动
              </span>
            )}
          </div>

          <div
            className="flex flex-wrap items-center gap-3 text-[0.6875rem]"
            style={{ color: "var(--text-secondary)" }}
          >
            <div className="flex items-center gap-1.5">
              <span style={{ color: "var(--text-tertiary)" }}>本机设备 ID</span>
              <code
                className="rounded px-1.5 py-0.5 font-mono text-[0.6875rem]"
                style={{
                  backgroundColor: "var(--bg-hover)",
                  color: "var(--text-primary)",
                }}
              >
                {status?.device_id ?? "—"}
              </code>
            </div>
            {lan?.running && lan.host_addresses.length > 0 && (
              <div className="flex items-center gap-1.5">
                <span style={{ color: "var(--text-tertiary)" }}>局域网地址</span>
                <code
                  className="rounded px-1.5 py-0.5 font-mono text-[0.6875rem]"
                  style={{
                    backgroundColor: "var(--bg-hover)",
                    color: "var(--text-primary)",
                  }}
                >
                  {lan.host_addresses.join(", ")}
                </code>
              </div>
            )}
          </div>

          {!pairing ? (
            <div className="pt-1">
              <button
                type="button"
                disabled={!lan?.running || loading || pairingBusy}
                onClick={() => void handleStartPairing()}
                className="dida-transition inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                style={{
                  borderRadius: "var(--radius-control)",
                  backgroundColor: "var(--accent)",
                }}
              >
                <QrCode size={13} />
                生成配对二维码 / 6 位码
              </button>
            </div>
          ) : (
            <div
              className="flex flex-col gap-4 border p-3.5 sm:flex-row sm:items-center"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--accent)",
                backgroundColor: "var(--accent-soft)",
              }}
            >
              <div className="shrink-0 self-center rounded-xl bg-white p-2 shadow-sm">
                <img
                  src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(pairing.qr_svg)}`}
                  alt="设备配对二维码"
                  className="h-36 w-36 object-contain"
                />
              </div>

              <div className="min-w-0 flex-1 space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span
                    className="text-xs font-semibold"
                    style={{ color: "var(--text-primary)" }}
                  >
                    扫码或输入 6 位配对码
                  </span>
                  <span
                    className="rounded-full px-2 py-0.5 font-mono text-[0.6875rem] tabular-nums"
                    style={{
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    剩余 {formatCountdown(remainingMs)}
                  </span>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <span
                    className="rounded-lg px-3 py-1.5 font-mono text-xl font-bold tracking-[0.28em] tabular-nums"
                    style={{
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-primary)",
                      border: "1px solid var(--border-subtle)",
                    }}
                  >
                    {pairing.code_6}
                  </span>
                  <button
                    type="button"
                    onClick={() => void copyText(pairing.code_6, " 6 位配对码")}
                    className="dida-transition inline-flex items-center gap-1 border px-2.5 py-1.5 text-xs font-medium"
                    style={{
                      borderRadius: "var(--radius-control)",
                      borderColor: "var(--border-subtle)",
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-primary)",
                    }}
                  >
                    <Copy size={12} />
                    复制 6 位码
                  </button>
                </div>

                <div className="flex flex-wrap items-center gap-2 pt-1">
                  <button
                    type="button"
                    disabled={pairingBusy}
                    onClick={() => void handleStartPairing()}
                    className="dida-transition inline-flex items-center gap-1 border px-2.5 py-1 text-xs font-medium disabled:opacity-50"
                    style={{
                      borderRadius: "var(--radius-control)",
                      borderColor: "var(--border-subtle)",
                      backgroundColor: "var(--bg-elevated)",
                      color: "var(--text-primary)",
                    }}
                  >
                    <RefreshCw size={12} />
                    重新生成
                  </button>
                  <button
                    type="button"
                    disabled={pairingBusy}
                    onClick={() => void handleCancelPairing()}
                    className="dida-transition border px-2.5 py-1 text-xs font-medium disabled:opacity-50"
                    style={{
                      borderRadius: "var(--radius-control)",
                      borderColor: "rgba(239, 68, 68, 0.35)",
                      backgroundColor: "rgba(239, 68, 68, 0.08)",
                      color: "#ef4444",
                    }}
                  >
                    取消配对
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>
      </section>

      {/* Section 2: Paired Devices */}
      <section
        data-testid="paired-devices-section"
        className="space-y-2.5 pt-4"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <div className="flex items-center justify-between gap-2">
          <h3
            className="flex items-center gap-1.5 text-xs font-semibold"
            style={{ color: "var(--text-primary)" }}
          >
            <Smartphone size={14} style={{ color: "var(--accent)" }} />
            已配对设备
          </h3>
          <span className="text-[0.6875rem] tabular-nums" style={{ color: "var(--text-tertiary)" }}>
            共 {activeDevices.length} 台
          </span>
        </div>

        {activeDevices.length === 0 ? (
          <div
            className="border border-dashed p-4 text-center text-xs"
            style={{
              borderRadius: "var(--radius-control)",
              borderColor: "var(--border-strong)",
              color: "var(--text-tertiary)",
            }}
          >
            暂无已配对设备，点击上方按钮使用安卓端扫码或输入 6 位码配对
          </div>
        ) : (
          <div className="space-y-2">
            {activeDevices.map((device) => {
              const online = connectedSet.has(device.device_id);
              const isPhone = /android|ios|mobile|phone/i.test(device.platform);
              const DeviceIcon = isPhone ? Smartphone : Laptop;
              return (
                <div
                  key={device.device_id}
                  className="flex flex-wrap items-center justify-between gap-3 border p-3"
                  style={{
                    borderRadius: "var(--radius-control)",
                    borderColor: online ? "var(--accent)" : "var(--border-subtle)",
                    backgroundColor: "var(--bg-elevated)",
                  }}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
                      style={{
                        backgroundColor: online ? "var(--accent-soft)" : "var(--bg-hover)",
                        color: online ? "var(--accent)" : "var(--text-secondary)",
                      }}
                    >
                      <DeviceIcon size={15} />
                    </span>
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span
                          className="truncate text-xs font-semibold"
                          style={{ color: "var(--text-primary)" }}
                        >
                          {device.device_name}
                        </span>
                        <span
                          className="rounded-md px-1.5 py-0.5 text-[0.625rem] font-medium"
                          style={{
                            backgroundColor: "var(--bg-hover)",
                            color: "var(--text-secondary)",
                          }}
                        >
                          {device.platform}
                        </span>
                        {online && (
                          <span
                            className="inline-flex items-center gap-1 rounded-full px-1.5 py-0.5 text-[0.625rem] font-medium"
                            style={{
                              backgroundColor: "rgba(16, 185, 129, 0.14)",
                              color: "#059669",
                            }}
                          >
                            <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                            在线
                          </span>
                        )}
                      </div>
                      <p
                        className="mt-0.5 text-[0.6875rem]"
                        style={{ color: "var(--text-tertiary)" }}
                      >
                        最近同步：{formatTimestamp(device.last_seen_at, "刚配对")}
                      </p>
                    </div>
                  </div>

                  <button
                    type="button"
                    disabled={busyKeys.has(`revoke:${device.device_id}`)}
                    onClick={() => void handleRevokeDevice(device.device_id)}
                    className="dida-transition inline-flex shrink-0 items-center gap-1 border px-2.5 py-1 text-xs font-medium disabled:opacity-50"
                    style={{
                      borderRadius: "var(--radius-control)",
                      borderColor: "rgba(239, 68, 68, 0.3)",
                      backgroundColor: "rgba(239, 68, 68, 0.08)",
                      color: "#ef4444",
                    }}
                  >
                    <Trash2 size={12} />
                    移除授权
                  </button>
                </div>
              );
            })}
          </div>
        )}
      </section>
        </>
      )}

      {/* Section 3: Vault Recovery Code */}
      <section
        data-testid="vault-recovery-section"
        className="space-y-3 pt-4"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <KeyRound size={14} style={{ color: "var(--accent)" }} />
              仓库加密密钥（恢复码）
            </h3>
            <p className="mt-0.5 text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
              所有同步分片在离开设备前均使用此密钥端到端加密
            </p>
          </div>
          <span
            className="inline-flex items-center gap-1 rounded-full border px-2.5 py-1 font-mono text-[0.6875rem]"
            style={{
              borderColor: "var(--border-subtle)",
              backgroundColor: "var(--bg-elevated)",
              color: "var(--text-secondary)",
            }}
          >
            <ShieldCheck size={12} style={{ color: "var(--accent)" }} />
            密钥指纹: {status?.vault_fingerprint ?? "—"}
          </span>
        </div>

        <div
          className="space-y-3 border p-3.5"
          style={{
            borderRadius: "var(--radius-control)",
            borderColor: "var(--border-subtle)",
            backgroundColor: "var(--bg-elevated)",
          }}
        >
          <div className="flex flex-wrap items-center gap-2">
            {recoveryCode === null ? (
              <button
                type="button"
                disabled={loading || recoveryBusy}
                onClick={() => void handleRevealRecoveryCode()}
                className="dida-transition inline-flex items-center gap-1.5 border px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                style={{
                  borderRadius: "var(--radius-control)",
                  borderColor: "var(--border-subtle)",
                  backgroundColor: "var(--bg-hover)",
                  color: "var(--text-primary)",
                }}
              >
                <Eye size={13} />
                显示恢复码
              </button>
            ) : (
              <>
                <code
                  className="select-all rounded-lg border px-2.5 py-1.5 font-mono text-xs"
                  style={{
                    borderColor: "var(--accent)",
                    backgroundColor: "var(--accent-soft)",
                    color: "var(--text-primary)",
                  }}
                >
                  {recoveryCode}
                </code>
                <button
                  type="button"
                  onClick={() => void copyText(recoveryCode, "恢复码")}
                  className="dida-transition inline-flex items-center gap-1 border px-2.5 py-1.5 text-xs font-medium"
                  style={{
                    borderRadius: "var(--radius-control)",
                    borderColor: "var(--border-subtle)",
                    backgroundColor: "var(--bg-hover)",
                    color: "var(--text-primary)",
                  }}
                >
                  <Copy size={12} />
                  复制恢复码
                </button>
                <button
                  type="button"
                  onClick={() => {
                    recoverySeqRef.current += 1;
                    setRecoveryCode(null);
                  }}
                  className="dida-transition inline-flex items-center gap-1 border px-2.5 py-1.5 text-xs font-medium"
                  style={{
                    borderRadius: "var(--radius-control)",
                    borderColor: "var(--border-subtle)",
                    backgroundColor: "var(--bg-hover)",
                    color: "var(--text-secondary)",
                  }}
                >
                  <EyeOff size={12} />
                  隐藏
                </button>
              </>
            )}

            <button
              type="button"
              aria-expanded={showImportRecovery}
              onClick={() => setShowImportRecovery((prev) => !prev)}
              className="dida-transition inline-flex items-center gap-1 border px-3 py-1.5 text-xs font-medium"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: showImportRecovery ? "var(--accent)" : "var(--border-subtle)",
                backgroundColor: showImportRecovery ? "var(--accent-soft)" : "var(--bg-hover)",
                color: showImportRecovery ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <Upload size={12} />
              导入恢复码
            </button>
          </div>

          {showImportRecovery && (
            <div
              className="space-y-2 border-t pt-3"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <p
                className="text-[0.6875rem]"
                style={{ color: "#d97706" }}
              >
                导入新恢复码将替换本机仓库加密密钥，请确认与其它设备一致
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  type="text"
                  aria-label="输入恢复码"
                  value={recoveryDraft}
                  onChange={(e) => setRecoveryDraft(e.target.value)}
                  placeholder="DIDA1-XXXX-XXXX-..."
                  className="control-surface min-w-[200px] flex-1 px-3 py-1.5 font-mono text-xs"
                />
                <button
                  type="button"
                  disabled={recoveryBusy || !recoveryDraft.trim()}
                  onClick={() => void handleImportRecoveryCode()}
                  className="dida-transition px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                  style={{
                    borderRadius: "var(--radius-control)",
                    backgroundColor: "var(--accent)",
                  }}
                >
                  确认导入
                </button>
              </div>
            </div>
          )}
        </div>
      </section>

      {/* Section 4: WebDAV Fallback Sync (Jianguoyun-compatible) */}
      <section
        data-testid="webdav-sync-section"
        className="space-y-3 pt-4"
        style={{ borderTop: "1px solid var(--border-subtle)" }}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3
              className="flex items-center gap-1.5 text-xs font-semibold"
              style={{ color: "var(--text-primary)" }}
            >
              <Cloud size={14} style={{ color: "var(--accent)" }} />
              WebDAV 云端兜底同步（坚果云兼容）
            </h3>
            <p className="mt-0.5 text-[0.6875rem]" style={{ color: "var(--text-tertiary)" }}>
              离线跨网段时通过端到端加密分片经由个人 WebDAV 网盘同步
            </p>
          </div>

          <button
            type="button"
            role="switch"
            aria-checked={webdavEnabled}
            aria-label="启用 WebDAV 同步"
            onClick={() => setWebdavEnabled((prev) => !prev)}
            className="dida-transition flex h-5 w-9 shrink-0 items-center rounded-full p-0.5"
            style={{
              backgroundColor: webdavEnabled ? "var(--accent)" : "var(--border-strong)",
            }}
          >
            <span
              className="h-4 w-4 rounded-full bg-white shadow-sm transition-transform"
              style={{
                transform: webdavEnabled ? "translateX(16px)" : "translateX(0)",
              }}
            />
          </button>
        </div>

        <div
          className="space-y-3 border p-3.5"
          style={{
            borderRadius: "var(--radius-control)",
            borderColor: "var(--border-subtle)",
            backgroundColor: "var(--bg-elevated)",
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-[0.6875rem]" style={{ color: "var(--text-secondary)" }}>
              支持坚果云、Nextcloud、alist 等标准 WebDAV 服务
            </span>
            <button
              type="button"
              onClick={handleApplyJianguoyunPreset}
              className="dida-transition border px-2.5 py-1 text-[0.6875rem] font-medium"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-hover)",
                color: "var(--accent)",
              }}
            >
              填入坚果云地址
            </button>
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <label className="space-y-1 text-xs sm:col-span-2">
              <span style={{ color: "var(--text-secondary)" }}>服务器地址</span>
              <input
                type="url"
                aria-label="WebDAV 服务器地址"
                value={webdavBaseUrl}
                onChange={(e) => setWebdavBaseUrl(e.target.value)}
                placeholder="https://dav.jianguoyun.com/dav/"
                className="control-surface w-full px-3 py-1.5 text-xs"
              />
            </label>

            <label className="space-y-1 text-xs">
              <span style={{ color: "var(--text-secondary)" }}>账号 / 邮箱</span>
              <input
                type="text"
                aria-label="WebDAV 账号"
                value={webdavUsername}
                onChange={(e) => setWebdavUsername(e.target.value)}
                placeholder="请输入 WebDAV 账号"
                className="control-surface w-full px-3 py-1.5 text-xs"
              />
            </label>

            <div className="space-y-1 text-xs">
              <label className="block space-y-1">
                <span style={{ color: "var(--text-secondary)" }}>应用专用密码</span>
                <input
                  type="password"
                  aria-label="WebDAV 应用密码"
                  disabled={clearPassword}
                  value={webdavPasswordDraft}
                  onChange={(e) => setWebdavPasswordDraft(e.target.value)}
                  placeholder={
                    webdavHasPassword ? "已保存（留空保持不变）" : "请输入应用专用密码"
                  }
                  className="control-surface w-full px-3 py-1.5 text-xs disabled:opacity-50"
                />
              </label>
              {webdavHasPassword && (
                <label
                  className="inline-flex cursor-pointer items-center gap-1.5 text-[0.6875rem]"
                  style={{ color: "var(--text-tertiary)" }}
                >
                  <input
                    type="checkbox"
                    aria-label="清除已存密码"
                    checked={clearPassword}
                    onChange={(e) => {
                      const next = e.target.checked;
                      setClearPassword(next);
                      if (next) setWebdavPasswordDraft("");
                    }}
                    className="accent-[var(--accent)]"
                  />
                  清除已存密码
                </label>
              )}
            </div>

            <label className="space-y-1 text-xs">
              <span style={{ color: "var(--text-secondary)" }}>远端同步目录</span>
              <input
                type="text"
                aria-label="远端同步目录"
                value={webdavRemoteRoot}
                onChange={(e) => setWebdavRemoteRoot(e.target.value)}
                placeholder={DEFAULT_REMOTE_ROOT}
                className="control-surface w-full px-3 py-1.5 font-mono text-xs"
              />
            </label>

            <label className="space-y-1 text-xs">
              <span style={{ color: "var(--text-secondary)" }}>自动同步间隔（秒）</span>
              <input
                type="number"
                aria-label="自动同步间隔"
                min={30}
                max={86400}
                value={webdavIntervalDraft}
                onChange={(e) => setWebdavIntervalDraft(e.target.value)}
                onBlur={() =>
                  setWebdavIntervalDraft((prev) => String(parseIntervalDraft(prev)))
                }
                className="control-surface w-full px-3 py-1.5 text-xs tabular-nums"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-2 pt-1">
            <button
              type="button"
              disabled={loading || webdavBusy}
              onClick={() => void handleSaveWebdav()}
              className="dida-transition px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                backgroundColor: "var(--accent)",
              }}
            >
              保存配置
            </button>
            <button
              type="button"
              disabled={loading || webdavBusy}
              onClick={() => void handleTestWebdav()}
              className="dida-transition border px-3 py-1.5 text-xs font-medium disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--border-subtle)",
                backgroundColor: "var(--bg-hover)",
                color: "var(--text-primary)",
              }}
            >
              测试连接
            </button>
            <button
              type="button"
              disabled={loading || webdavBusy}
              onClick={() => void handleSyncNow()}
              className="dida-transition inline-flex items-center gap-1 border px-3 py-1.5 text-xs font-medium disabled:opacity-50"
              style={{
                borderRadius: "var(--radius-control)",
                borderColor: "var(--accent)",
                backgroundColor: "var(--accent-soft)",
                color: "var(--accent)",
              }}
            >
              <RefreshCw size={12} className={busyKeys.has("webdav-sync") ? "animate-spin" : ""} />
              立即同步
            </button>
          </div>

          <div
            className="space-y-1 border-t pt-2.5 text-[0.6875rem]"
            style={{
              borderColor: "var(--border-subtle)",
              color: "var(--text-tertiary)",
            }}
          >
            <p>最近同步：{formatTimestamp(webdavLastSyncAt, "尚未同步")}</p>
            {lastSyncSummary && (
              <p style={{ color: "var(--accent)" }}>
                上传 {lastSyncSummary.uploaded_ops} 条 · 拉取{" "}
                {lastSyncSummary.downloaded_chunks} 个分片 · 应用{" "}
                {lastSyncSummary.applied_ops} 条
              </p>
            )}
            {webdavLastError && (
              <p style={{ color: "#ef4444" }}>上次错误：{webdavLastError}</p>
            )}
          </div>
        </div>
      </section>
    </div>
  );
}
