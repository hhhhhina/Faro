import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

const mockApi = vi.hoisted(() => ({
  listsAll: vi.fn(),
  listCreate: vi.fn(),
  listUpdate: vi.fn(),
  listDelete: vi.fn(),
  tagsList: vi.fn(),
  tasksList: vi.fn(),
  taskGet: vi.fn(),
  taskCreate: vi.fn(),
  taskUpdate: vi.fn(),
  taskComplete: vi.fn(),
  taskDelete: vi.fn(),
  taskRestore: vi.fn(),
  occurrenceComplete: vi.fn(),
  occurrenceSkip: vi.fn(),
  occurrenceOverride: vi.fn(),
  calendarRange: vi.fn(),
  eisenhowerList: vi.fn(),
  habitsStatus: vi.fn(),
  habitCreate: vi.fn(),
  habitUpdate: vi.fn(),
  habitArchive: vi.fn(),
  habitCheckin: vi.fn(),
  focusStart: vi.fn(),
  focusSwitchMode: vi.fn(),
  focusFinish: vi.fn(),
  focusStats: vi.fn(),
  undoHistory: vi.fn(),
  undoBatch: vi.fn(),
  themeGet: vi.fn(),
  themeSave: vi.fn(),
  themeExportJson: vi.fn(),
  themeImportJson: vi.fn(),
  localAppearanceGet: vi.fn(),
  localAppearanceSave: vi.fn(),
  widgetListState: vi.fn(),
  widgetToggle: vi.fn(),
  widgetSetLocked: vi.fn(),
  quickCaptureToggle: vi.fn(),
  autostartGet: vi.fn(),
  autostartSet: vi.fn(),
  reminderTest: vi.fn(),
  importTicktickCsvPreview: vi.fn(),
  importTicktickCsv: vi.fn(),
  importIcsPreview: vi.fn(),
  importIcs: vi.fn(),
  backupExportJson: vi.fn(),
  backupImportJson: vi.fn(),
  syncStatus: vi.fn(),
  syncRecoveryCodeExport: vi.fn(),
  syncRecoveryCodeImport: vi.fn(),
  syncPairingStart: vi.fn(),
  syncPairingCancel: vi.fn(),
  syncDevicesList: vi.fn(),
  syncDeviceRevoke: vi.fn(),
  syncWebdavGet: vi.fn(),
  syncWebdavSave: vi.fn(),
  syncWebdavTest: vi.fn(),
  syncWebdavSyncNow: vi.fn(),
}));

vi.mock("../../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../../lib/api")>("../../lib/api");
  return {
    ...actual,
    api: mockApi,
    onDataChanged: vi.fn(async () => () => {}),
    windowControls: {
      minimize: vi.fn(async () => {}),
      toggleMaximize: vi.fn(async () => {}),
      close: vi.fn(async () => {}),
    },
  };
});

import type {
  DesktopSyncStatus,
  PairedDevice,
  PairingSessionPublic,
  WebDavConfigInput,
  WebDavPublicConfig,
} from "../../lib/api";
import { useAppStore } from "../../stores/appStore";
import {
  DEFAULT_LOCAL_APPEARANCE,
  DEFAULT_THEME_CONFIG,
  useThemeStore,
} from "../../stores/themeStore";
import { SettingsAppearanceModal } from "../SettingsAppearanceModal";
import { SettingsSyncTab } from "../SettingsSyncTab";

const SAMPLE_SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#000"/></svg>';

function makePairedDevice(overrides: Partial<PairedDevice> = {}): PairedDevice {
  return {
    device_id: "dev-android-01",
    device_name: "Pixel 9 Pro",
    platform: "android",
    paired_at: 1735000000000,
    last_seen_at: 1735003600000,
    last_sync_seq: 42,
    revoked_at: null,
    ...overrides,
  };
}

function makePairingSession(
  overrides: Partial<PairingSessionPublic> = {},
): PairingSessionPublic {
  return {
    session_id: "pair-sess-1",
    code_6: "482913",
    host_device_id: "dev-win-host",
    host_name: "Faro Desktop",
    host_addresses: ["192.168.1.24"],
    port: 19456,
    expires_at_ms: Date.now() + 180_000,
    qr_payload: "faro://pair?host=192.168.1.24:19456&code=482913",
    qr_svg: SAMPLE_SVG,
    qr_ascii: "###",
    ...overrides,
  };
}

function makeWebDavConfig(
  overrides: Partial<WebDavPublicConfig> = {},
): WebDavPublicConfig {
  return {
    enabled: false,
    base_url: "",
    username: "",
    has_password: false,
    remote_root: "/Faro/sync",
    auto_sync_interval_sec: 300,
    last_sync_at: null,
    last_error: null,
    ...overrides,
  };
}

function makeSyncStatus(
  overrides: Partial<DesktopSyncStatus> = {},
): DesktopSyncStatus {
  return {
    device_id: "dev-win-host-01",
    vault_fingerprint: "ABCD-EFGH-1234",
    latest_seq: 12,
    lan: {
      running: true,
      port: 19456,
      host_addresses: ["192.168.1.24"],
      mdns_service: "_faro._tcp.local.",
      mdns_active: true,
      connected_ws_devices: ["dev-android-01"],
      active_pairing: null,
    },
    paired_devices: [makePairedDevice()],
    webdav: makeWebDavConfig(),
    ...overrides,
  };
}

describe("Task 6: SettingsSyncTab & SettingsAppearanceModal Sync tab", () => {
  beforeEach(() => {
    vi.clearAllMocks();

    mockApi.listsAll.mockResolvedValue({ folders: [], lists: [] });
    mockApi.tagsList.mockResolvedValue([]);
    mockApi.tasksList.mockResolvedValue([]);
    mockApi.taskGet.mockResolvedValue(null);
    mockApi.eisenhowerList.mockResolvedValue([]);
    mockApi.undoHistory.mockResolvedValue([]);
    mockApi.themeGet.mockResolvedValue({ ...DEFAULT_THEME_CONFIG, color_mode: "light" });
    mockApi.themeSave.mockImplementation(async (cfg) => cfg);
    mockApi.localAppearanceGet.mockResolvedValue({ ...DEFAULT_LOCAL_APPEARANCE });
    mockApi.localAppearanceSave.mockImplementation(async (cfg) => cfg);
    mockApi.syncStatus.mockResolvedValue(makeSyncStatus());
    mockApi.syncRecoveryCodeExport.mockResolvedValue("FARO1-AAAA-BBBB-CCCC-DDDD");
    mockApi.syncRecoveryCodeImport.mockImplementation(async () =>
      makeSyncStatus({ vault_fingerprint: "WXYZ-9876-5432" }),
    );
    mockApi.syncPairingStart.mockResolvedValue(makePairingSession());
    mockApi.syncPairingCancel.mockResolvedValue(undefined);
    mockApi.syncDevicesList.mockResolvedValue([makePairedDevice()]);
    mockApi.syncDeviceRevoke.mockResolvedValue(true);
    mockApi.syncWebdavGet.mockResolvedValue(makeWebDavConfig());
    mockApi.syncWebdavSave.mockImplementation(async (input: WebDavConfigInput) =>
      makeWebDavConfig({
        enabled: input.enabled,
        base_url: input.base_url,
        username: input.username,
        has_password: input.clear_password ? false : Boolean(input.password),
        remote_root: input.remote_root,
        auto_sync_interval_sec: input.auto_sync_interval_sec,
      }),
    );
    mockApi.syncWebdavTest.mockResolvedValue(undefined);
    mockApi.syncWebdavSyncNow.mockResolvedValue({
      uploaded_ops: 3,
      downloaded_chunks: 2,
      applied_ops: 4,
      skipped_duplicates: 1,
      manifest_retries: 0,
      synced_at_ms: 1735007200000,
    });

    useThemeStore.setState({
      theme: {
        ...DEFAULT_THEME_CONFIG,
        color_mode: "light",
        visible_modules: { ...DEFAULT_THEME_CONFIG.visible_modules },
      },
      localAppearance: { ...DEFAULT_LOCAL_APPEARANCE },
      loaded: true,
      loading: false,
      error: null,
    });

    useAppStore.setState({
      activeView: { key: "today" },
      tasks: [],
      folders: [],
      lists: [],
      tags: [],
      eisenhowerItems: [],
      undoHistory: [],
      selectedTaskId: null,
      selectedTaskFallback: null,
      selectedTaskSubtasks: [],
      historyDrawerOpen: false,
      historyTab: "completed",
      settingsDrawerOpen: false,
      dataVersion: 0,
      todayDate: "2026-12-25",
      timezone: "Asia/Shanghai",
      loading: false,
      error: null,
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
  });

  it("SettingsAppearanceModal opens Sync tab displaying LAN status, paired devices, and starts/cancels QR + 6-digit pairing session", async () => {
    useAppStore.setState({ settingsDrawerOpen: true });
    render(<SettingsAppearanceModal />);

    // Default tab remains 外观 (without 精选预设)
    expect(screen.getByText("明暗模式")).toBeTruthy();
    expect(screen.queryByText("精选预设")).toBeNull();

    // Switch to unified 数据与同步 tab
    fireEvent.click(screen.getByRole("tab", { name: /数据与同步/ }));

    await waitFor(() => {
      expect(mockApi.syncStatus).toHaveBeenCalledTimes(1);
    });

    const lanSection = screen.getByTestId("lan-sync-section");
    expect(lanSection.textContent).toContain("运行中 · 端口 19456");
    expect(lanSection.textContent).toContain("_faro._tcp.local.");
    expect(lanSection.textContent).toContain("在线设备 1 台");
    expect(lanSection.textContent).toContain("192.168.1.24");
    expect(lanSection.textContent).toContain("dev-win-host-01");

    const devicesSection = screen.getByTestId("paired-devices-section");
    expect(devicesSection.textContent).toContain("Pixel 9 Pro");
    expect(devicesSection.textContent).toContain("android");
    expect(devicesSection.textContent).toContain("在线");

    // Start pairing session -> QR rendered safely as <img> data URL, never raw inline SVG
    fireEvent.click(within(lanSection).getByRole("button", { name: /生成配对二维码/ }));
    await waitFor(() => {
      expect(mockApi.syncPairingStart).toHaveBeenCalledTimes(1);
    });

    const qrImg = within(lanSection).getByRole("img", { name: "设备配对二维码" }) as HTMLImageElement;
    expect(qrImg.getAttribute("src")).toContain("data:image/svg+xml;charset=utf-8,");
    expect(qrImg.getAttribute("src")).toContain(encodeURIComponent(SAMPLE_SVG));
    expect(lanSection.querySelector("svg[viewBox='0 0 10 10']")).toBeNull();
    expect(lanSection.textContent).toContain("482913");

    // Cancel pairing session
    fireEvent.click(within(lanSection).getByRole("button", { name: "取消配对" }));
    await waitFor(() => {
      expect(mockApi.syncPairingCancel).toHaveBeenCalledTimes(1);
    });
    expect(within(lanSection).queryByRole("img", { name: "设备配对二维码" })).toBeNull();
    expect(lanSection.textContent).not.toContain("482913");
  });

  it("SettingsSyncTab revokes a paired device and refreshes list", async () => {
    mockApi.syncStatus
      .mockResolvedValueOnce(makeSyncStatus())
      .mockResolvedValueOnce(
        makeSyncStatus({
          paired_devices: [],
          lan: {
            running: true,
            port: 19456,
            host_addresses: ["192.168.1.24"],
            mdns_service: "_faro._tcp.local.",
            mdns_active: true,
            connected_ws_devices: [],
            active_pairing: null,
          },
        }),
      );

    render(<SettingsSyncTab />);

    const devicesSection = await screen.findByTestId("paired-devices-section");
    await waitFor(() => {
      expect(devicesSection.textContent).toContain("Pixel 9 Pro");
    });

    fireEvent.click(within(devicesSection).getByRole("button", { name: "移除授权" }));

    await waitFor(() => {
      expect(mockApi.syncDeviceRevoke).toHaveBeenCalledWith("dev-android-01");
      expect(mockApi.syncStatus).toHaveBeenCalledTimes(2);
      expect(devicesSection.textContent).toContain("暂无已配对设备");
    });
  });

  it("SettingsSyncTab reveals/imports vault recovery code and handles invalid checksum errors", async () => {
    mockApi.syncRecoveryCodeImport
      .mockRejectedValueOnce(new Error("恢复码校验和无效"))
      .mockResolvedValueOnce(makeSyncStatus({ vault_fingerprint: "NEWF-9999-0000" }));

    render(<SettingsSyncTab />);

    const recoverySection = await screen.findByTestId("vault-recovery-section");
    await waitFor(() => {
      expect(recoverySection.textContent).toContain("ABCD-EFGH-1234");
    });

    // Recovery code is hidden by default
    expect(recoverySection.textContent).not.toContain("FARO1-AAAA-BBBB-CCCC-DDDD");

    // Reveal recovery code
    fireEvent.click(within(recoverySection).getByRole("button", { name: "显示恢复码" }));
    await waitFor(() => {
      expect(mockApi.syncRecoveryCodeExport).toHaveBeenCalledTimes(1);
      expect(recoverySection.textContent).toContain("FARO1-AAAA-BBBB-CCCC-DDDD");
    });

    // Open import panel & submit invalid code
    fireEvent.click(within(recoverySection).getByRole("button", { name: "导入恢复码" }));
    const input = within(recoverySection).getByLabelText("输入恢复码");
    fireEvent.change(input, { target: { value: "FARO1-BAD-CODE" } });
    fireEvent.click(within(recoverySection).getByRole("button", { name: "确认导入" }));

    await waitFor(() => {
      expect(mockApi.syncRecoveryCodeImport).toHaveBeenCalledWith("FARO1-BAD-CODE");
      const alert = screen.getByRole("alert");
      expect(alert.textContent).toContain("恢复码校验和无效");
    });

    // Submit valid code -> updates fingerprint & hides old revealed recovery code
    fireEvent.change(input, { target: { value: "FARO1-VALID-1111-2222-3333" } });
    fireEvent.click(within(recoverySection).getByRole("button", { name: "确认导入" }));

    await waitFor(() => {
      expect(mockApi.syncRecoveryCodeImport).toHaveBeenCalledWith("FARO1-VALID-1111-2222-3333");
      expect(recoverySection.textContent).toContain("NEWF-9999-0000");
    });
    expect(recoverySection.textContent).not.toContain("FARO1-AAAA-BBBB-CCCC-DDDD");
  });

  it("SettingsSyncTab applies Jianguoyun preset, saves WebDAV settings, tests connection, and runs Sync Now refreshing appStore", async () => {
    render(<SettingsSyncTab />);

    const webdavSection = await screen.findByTestId("webdav-sync-section");
    await waitFor(() => {
      expect(mockApi.syncStatus).toHaveBeenCalledTimes(1);
    });

    // Enable WebDAV toggle
    fireEvent.click(within(webdavSection).getByRole("switch", { name: "启用 WebDAV 同步" }));

    // Apply Jianguoyun preset
    fireEvent.click(within(webdavSection).getByRole("button", { name: "填入坚果云地址" }));
    const urlInput = within(webdavSection).getByLabelText("WebDAV 服务器地址") as HTMLInputElement;
    expect(urlInput.value).toBe("https://dav.jianguoyun.com/dav/");

    // Fill username & password
    const userInput = within(webdavSection).getByLabelText("WebDAV 账号") as HTMLInputElement;
    const passInput = within(webdavSection).getByLabelText("WebDAV 应用密码") as HTMLInputElement;
    expect(passInput.type).toBe("password");
    fireEvent.change(userInput, { target: { value: "user@example.com" } });
    fireEvent.change(passInput, { target: { value: "app-secret-token" } });

    // Save config
    fireEvent.click(within(webdavSection).getByRole("button", { name: "保存配置" }));
    await waitFor(() => {
      expect(mockApi.syncWebdavSave).toHaveBeenCalledWith({
        enabled: true,
        base_url: "https://dav.jianguoyun.com/dav/",
        username: "user@example.com",
        password: "app-secret-token",
        remote_root: "/Faro/sync",
        auto_sync_interval_sec: 300,
      });
    });

    // Password input clears and shows saved placeholder after save
    await waitFor(() => {
      expect(passInput.value).toBe("");
      expect(passInput.placeholder).toBe("已保存（留空保持不变）");
    });

    // Test connection with current form values (without resending empty password)
    fireEvent.click(within(webdavSection).getByRole("button", { name: "测试连接" }));
    await waitFor(() => {
      expect(mockApi.syncWebdavTest).toHaveBeenCalledWith({
        enabled: true,
        base_url: "https://dav.jianguoyun.com/dav/",
        username: "user@example.com",
        remote_root: "/Faro/sync",
        auto_sync_interval_sec: 300,
      });
    });

    // Sync now -> displays summary & refreshes appStore + themeStore when applied_ops > 0
    const beforeDataVersion = useAppStore.getState().dataVersion;
    const refreshAllSpy = vi.spyOn(useAppStore.getState(), "refreshAll");
    const loadAppearanceSpy = vi.spyOn(useThemeStore.getState(), "loadAppearance");
    mockApi.tasksList.mockClear();
    mockApi.themeGet.mockClear();

    fireEvent.click(within(webdavSection).getByRole("button", { name: "立即同步" }));
    await waitFor(() => {
      expect(mockApi.syncWebdavSyncNow).toHaveBeenCalledTimes(1);
      expect(
        within(webdavSection).getByText(/上传 3 条 · 拉取 2 个分片 · 应用 4 条/),
      ).toBeTruthy();
      expect(useAppStore.getState().dataVersion).toBe(beforeDataVersion + 1);
      expect(refreshAllSpy).toHaveBeenCalledTimes(1);
      expect(loadAppearanceSpy).toHaveBeenCalledTimes(1);
    });
    expect(mockApi.tasksList).toHaveBeenCalled();
    expect(mockApi.themeGet).toHaveBeenCalled();

    refreshAllSpy.mockRestore();
    loadAppearanceSpy.mockRestore();

    // Ensure clean act teardown
    await act(async () => {
      await Promise.resolve();
    });
  });

  it("SettingsSyncTab discards stale loadStatus and pairing responses resolving out of order", async () => {
    let resolveStaleStatus!: (status: DesktopSyncStatus) => void;
    let resolveStaleStatusForImport!: (status: DesktopSyncStatus) => void;
    let resolveLatePairing!: (session: PairingSessionPublic) => void;

    const expiringPairing = makePairingSession({
      session_id: "pair-expiring",
      code_6: "111222",
      expires_at_ms: Date.now() + 2_000,
    });

    vi.useFakeTimers({ shouldAdvanceTime: false });
    vi.setSystemTime(new Date("2026-12-25T10:00:00+08:00"));
    expiringPairing.expires_at_ms = Date.now() + 2_000;

    // 1. Mount with active pairing that expires in 2s
    mockApi.syncStatus
      .mockResolvedValueOnce(
        makeSyncStatus({
          vault_fingerprint: "OLD-FP-0001",
          lan: {
            running: true,
            port: 19456,
            host_addresses: ["192.168.1.24"],
            mdns_service: "_faro._tcp.local.",
            mdns_active: true,
            connected_ws_devices: [],
            active_pairing: expiringPairing,
          },
        }),
      )
      .mockImplementationOnce(
        () => new Promise<DesktopSyncStatus>((res) => { resolveStaleStatus = res; }),
      )
      .mockImplementationOnce(
        () => new Promise<DesktopSyncStatus>((res) => { resolveStaleStatusForImport = res; }),
      );

    mockApi.syncPairingStart
      .mockImplementationOnce(
        () => new Promise<PairingSessionPublic>((res) => { resolveLatePairing = res; }),
      )
      .mockResolvedValueOnce(
        makePairingSession({
          session_id: "pair-fresh",
          code_6: "654321",
          expires_at_ms: Date.now() + 180_000,
        }),
      );

    mockApi.syncRecoveryCodeImport.mockResolvedValueOnce(
      makeSyncStatus({ vault_fingerprint: "NEW-FP-9999" }),
    );

    render(<SettingsSyncTab />);
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    const lanSection = screen.getByTestId("lan-sync-section");
    expect(lanSection.textContent).toContain("111222");

    // Start regenerate (in flight) -> cancel button is also disabled while pairing-start runs
    await act(async () => {
      fireEvent.click(within(lanSection).getByRole("button", { name: "重新生成" }));
      await Promise.resolve();
    });
    expect(
      (within(lanSection).getByRole("button", { name: "取消配对" }) as HTMLButtonElement).disabled,
    ).toBe(true);

    // Original pairing expires while regenerate is still pending
    await act(async () => {
      vi.advanceTimersByTime(2_500);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(within(lanSection).queryByRole("img", { name: "设备配对二维码" })).toBeNull();
    expect(mockApi.syncStatus).toHaveBeenCalledTimes(2);

    // Late syncPairingStart resolves -> MUST NOT resurrect cancelled/expired pairing
    await act(async () => {
      resolveLatePairing(
        makePairingSession({
          session_id: "pair-late",
          code_6: "999888",
          expires_at_ms: Date.now() + 180_000,
        }),
      );
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(within(lanSection).queryByRole("img", { name: "设备配对二维码" })).toBeNull();
    expect(lanSection.textContent).not.toContain("999888");

    // Start a fresh pairing while the expiry-triggered syncStatus is STILL pending
    await act(async () => {
      fireEvent.click(within(lanSection).getByRole("button", { name: /生成配对二维码/ }));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(lanSection.textContent).toContain("654321");

    // Stale syncStatus resolves with active_pairing: null -> MUST NOT wipe fresh QR
    await act(async () => {
      resolveStaleStatus(
        makeSyncStatus({
          vault_fingerprint: "OLD-FP-0001",
          lan: {
            running: true,
            port: 19456,
            host_addresses: ["192.168.1.24"],
            mdns_service: "_faro._tcp.local.",
            mdns_active: true,
            connected_ws_devices: [],
            active_pairing: null,
          },
        }),
      );
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(within(lanSection).getByRole("img", { name: "设备配对二维码" })).toBeTruthy();
    expect(lanSection.textContent).toContain("654321");

    // Trigger revoke -> kicks off deferred syncStatus #3; meanwhile import recovery code
    mockApi.syncDeviceRevoke.mockResolvedValueOnce(true);
    const devicesSection = screen.getByTestId("paired-devices-section");
    await act(async () => {
      fireEvent.click(within(devicesSection).getByRole("button", { name: "移除授权" }));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(mockApi.syncStatus).toHaveBeenCalledTimes(3);

    const recoverySection = screen.getByTestId("vault-recovery-section");
    fireEvent.click(within(recoverySection).getByRole("button", { name: "导入恢复码" }));
    fireEvent.change(within(recoverySection).getByLabelText("输入恢复码"), {
      target: { value: "FARO1-NEW-VALID" },
    });
    await act(async () => {
      fireEvent.click(within(recoverySection).getByRole("button", { name: "确认导入" }));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(recoverySection.textContent).toContain("NEW-FP-9999");

    // Stale syncStatus #3 resolves with OLD-FP-0001 -> MUST NOT revert fingerprint
    await act(async () => {
      resolveStaleStatusForImport(
        makeSyncStatus({ vault_fingerprint: "OLD-FP-0001" }),
      );
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(recoverySection.textContent).toContain("NEW-FP-9999");
    expect(recoverySection.textContent).not.toContain("OLD-FP-0001");
  });

  it("SettingsSyncTab tracks overlapping busyKeys independently and disables conflicting controls", async () => {
    let resolveRevokeFirst!: (ok: boolean) => void;
    let resolveRevokeSecond!: (ok: boolean) => void;
    let resolveWebdavSave!: (cfg: WebDavPublicConfig) => void;
    let resolvePairingStart!: (session: PairingSessionPublic) => void;

    mockApi.syncStatus.mockResolvedValue(
      makeSyncStatus({
        paired_devices: [
          makePairedDevice({ device_id: "dev-1", device_name: "Phone One" }),
          makePairedDevice({ device_id: "dev-2", device_name: "Phone Two" }),
        ],
      }),
    );
    mockApi.syncDeviceRevoke
      .mockImplementationOnce(
        () => new Promise<boolean>((res) => { resolveRevokeFirst = res; }),
      )
      .mockImplementationOnce(
        () => new Promise<boolean>((res) => { resolveRevokeSecond = res; }),
      );
    mockApi.syncWebdavSave.mockImplementationOnce(
      () => new Promise<WebDavPublicConfig>((res) => { resolveWebdavSave = res; }),
    );
    mockApi.syncPairingStart.mockImplementationOnce(
      () => new Promise<PairingSessionPublic>((res) => { resolvePairingStart = res; }),
    );

    render(<SettingsSyncTab />);
    const devicesSection = await screen.findByTestId("paired-devices-section");
    await waitFor(() => {
      expect(devicesSection.textContent).toContain("Phone One");
      expect(devicesSection.textContent).toContain("Phone Two");
    });

    const revokeButtons = within(devicesSection).getAllByRole("button", {
      name: "移除授权",
    }) as HTMLButtonElement[];
    const webdavSection = screen.getByTestId("webdav-sync-section");
    const lanSection = screen.getByTestId("lan-sync-section");
    const saveBtn = within(webdavSection).getByRole("button", { name: "保存配置" }) as HTMLButtonElement;
    const testBtn = within(webdavSection).getByRole("button", { name: "测试连接" }) as HTMLButtonElement;
    const syncBtn = within(webdavSection).getByRole("button", { name: "立即同步" }) as HTMLButtonElement;

    // Kick off two revokes, a WebDAV save, and a pairing start concurrently
    fireEvent.click(revokeButtons[0]);
    fireEvent.click(revokeButtons[1]);
    fireEvent.click(saveBtn);
    fireEvent.click(within(lanSection).getByRole("button", { name: /生成配对二维码/ }));

    expect(revokeButtons[0].disabled).toBe(true);
    expect(revokeButtons[1].disabled).toBe(true);
    expect(saveBtn.disabled).toBe(true);
    expect(testBtn.disabled).toBe(true);
    expect(syncBtn.disabled).toBe(true);

    // First revoke and pairing finish -> second revoke & ALL WebDAV buttons stay disabled
    await act(async () => {
      resolveRevokeFirst(true);
      resolvePairingStart(makePairingSession());
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(revokeButtons[1].disabled).toBe(true);
    expect(saveBtn.disabled).toBe(true);
    expect(testBtn.disabled).toBe(true);
    expect(syncBtn.disabled).toBe(true);

    // Finish remaining pending actions
    await act(async () => {
      resolveRevokeSecond(true);
      resolveWebdavSave(makeWebDavConfig());
      await Promise.resolve();
      await Promise.resolve();
    });
    await waitFor(() => {
      expect(saveBtn.disabled).toBe(false);
      expect(testBtn.disabled).toBe(false);
      expect(syncBtn.disabled).toBe(false);
    });
  });

  it("SettingsSyncTab polls every 2s during active pairing, dismisses QR on completion, and supports manual refresh", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: false });
    vi.setSystemTime(new Date("2026-12-25T10:00:00+08:00"));

    const activeSession = makePairingSession({
      session_id: "pair-live-1",
      code_6: "774411",
      expires_at_ms: Date.now() + 180_000,
    });
    const newPhone = makePairedDevice({
      device_id: "dev-android-new",
      device_name: "OnePlus 13",
      platform: "android",
    });

    mockApi.syncStatus
      // Initial mount
      .mockResolvedValueOnce(makeSyncStatus({ paired_devices: [] }))
      // 1st poll (2s): pairing still active
      .mockResolvedValueOnce(
        makeSyncStatus({
          paired_devices: [],
          lan: {
            running: true,
            port: 19456,
            host_addresses: ["192.168.1.24"],
            mdns_service: "_faro._tcp.local.",
            mdns_active: true,
            connected_ws_devices: [],
            active_pairing: activeSession,
          },
        }),
      )
      // 2nd poll (4s): host consumed pairing -> active_pairing is null & new device paired!
      .mockResolvedValueOnce(
        makeSyncStatus({
          paired_devices: [newPhone],
          lan: {
            running: true,
            port: 19456,
            host_addresses: ["192.168.1.24"],
            mdns_service: "_faro._tcp.local.",
            mdns_active: true,
            connected_ws_devices: ["dev-android-new"],
            active_pairing: null,
          },
        }),
      )
      // Manual refresh button click
      .mockResolvedValueOnce(
        makeSyncStatus({
          paired_devices: [
            newPhone,
            makePairedDevice({
              device_id: "dev-ipad-manual",
              device_name: "iPad Air",
              platform: "ios",
            }),
          ],
        }),
      );
    mockApi.syncPairingStart.mockResolvedValueOnce(activeSession);

    render(<SettingsSyncTab />);
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    const lanSection = screen.getByTestId("lan-sync-section");
    const devicesSection = screen.getByTestId("paired-devices-section");
    expect(devicesSection.textContent).toContain("暂无已配对设备");

    // Start pairing -> QR & code appear
    await act(async () => {
      fireEvent.click(within(lanSection).getByRole("button", { name: /生成配对二维码/ }));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(within(lanSection).getByRole("img", { name: "设备配对二维码" })).toBeTruthy();
    expect(lanSection.textContent).toContain("774411");

    // After 2s: 1st poll runs, pairing still active so QR stays visible
    await act(async () => {
      vi.advanceTimersByTime(2_000);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(mockApi.syncStatus).toHaveBeenCalledTimes(2);
    expect(within(lanSection).getByRole("img", { name: "设备配对二维码" })).toBeTruthy();

    // After another 2s: 2nd poll picks up completed pairing -> QR auto-dismisses & new device appears!
    await act(async () => {
      vi.advanceTimersByTime(2_000);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(mockApi.syncStatus).toHaveBeenCalledTimes(3);
    expect(within(lanSection).queryByRole("img", { name: "设备配对二维码" })).toBeNull();
    expect(devicesSection.textContent).toContain("OnePlus 13");

    // Polling stops once pairing is dismissed
    await act(async () => {
      vi.advanceTimersByTime(6_000);
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(mockApi.syncStatus).toHaveBeenCalledTimes(3);

    // Clicking manual 刷新 button refreshes sync status immediately
    await act(async () => {
      fireEvent.click(within(lanSection).getByRole("button", { name: "刷新同步状态" }));
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(mockApi.syncStatus).toHaveBeenCalledTimes(4);
    expect(devicesSection.textContent).toContain("iPad Air");
  });

  it("SettingsSyncTab keeps interval draft editable without snapping to 0 and refreshes last_error on Sync Now failure", async () => {
    mockApi.syncStatus
      .mockResolvedValueOnce(makeSyncStatus())
      .mockResolvedValueOnce(
        makeSyncStatus({
          webdav: makeWebDavConfig({
            last_error: "WebDAV 401 Unauthorized",
          }),
        }),
      );
    mockApi.syncWebdavSyncNow.mockRejectedValueOnce(new Error("WebDAV 401 Unauthorized"));

    render(<SettingsSyncTab />);
    const webdavSection = await screen.findByTestId("webdav-sync-section");
    await waitFor(() => {
      expect(mockApi.syncStatus).toHaveBeenCalledTimes(1);
    });

    // Clearing the interval input keeps draft empty until blur (never snaps to 0)
    const intervalInput = within(webdavSection).getByLabelText("自动同步间隔") as HTMLInputElement;
    fireEvent.change(intervalInput, { target: { value: "" } });
    expect(intervalInput.value).toBe("");

    // Blurring empty draft restores default 300; blurring below min clamps to 30
    fireEvent.blur(intervalInput);
    expect(intervalInput.value).toBe("300");

    fireEvent.change(intervalInput, { target: { value: "10" } });
    expect(intervalInput.value).toBe("10");
    fireEvent.blur(intervalInput);
    expect(intervalInput.value).toBe("30");

    // Failing Sync Now refreshes status so webdav.last_error displays immediately
    fireEvent.click(within(webdavSection).getByRole("button", { name: "立即同步" }));
    await waitFor(() => {
      expect(mockApi.syncStatus).toHaveBeenCalledTimes(2);
      expect(webdavSection.textContent).toContain("上次错误：WebDAV 401 Unauthorized");
    });
  });

  it("SettingsSyncTab Android pairing input accepts faro://pair and ignores non-faro schemes", async () => {
    const originalBridge = window.FaroAndroidBridge;
    window.FaroAndroidBridge = {
      getPermissionStatus: vi.fn(() => JSON.stringify({ platform: "android" })),
      openHyperOsSetting: vi.fn(() => true),
      rescheduleAlarms: vi.fn(() => true),
      triggerTestAlarm: vi.fn(() => true),
      consumePendingView: vi.fn(() => ""),
    };
    const origClientStatus = (mockApi as Record<string, unknown>).syncLanClientStatus;
    (mockApi as Record<string, unknown>).syncLanClientStatus = vi.fn(async () => ({
      paired: false,
      host_device_id: null,
      host_addr: null,
    }));

    try {
      render(<SettingsSyncTab />);
      const qrInput = (await screen.findByLabelText("粘贴配对二维码内容")) as HTMLInputElement;
      expect(qrInput.placeholder).toContain("faro://pair");

      fireEvent.change(qrInput, {
        target: { value: "faro://pair?host=192.168.1.99:47821&code=246810" },
      });
      expect((screen.getByLabelText("主机地址") as HTMLInputElement).value).toBe(
        "192.168.1.99:47821",
      );
      expect((screen.getByLabelText("6 位配对码") as HTMLInputElement).value).toBe("246810");

      // Non-faro:// scheme must be ignored and leave parsed fields unchanged
      fireEvent.change(qrInput, {
        target: { value: "legacy://pair?host=192.168.1.24:19456&code=482913" },
      });
      expect((screen.getByLabelText("主机地址") as HTMLInputElement).value).toBe(
        "192.168.1.99:47821",
      );
      expect((screen.getByLabelText("6 位配对码") as HTMLInputElement).value).toBe("246810");
    } finally {
      window.FaroAndroidBridge = originalBridge;
      (mockApi as Record<string, unknown>).syncLanClientStatus = origClientStatus;
    }
  });
});
