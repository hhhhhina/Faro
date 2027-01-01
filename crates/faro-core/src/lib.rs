pub mod ai_hub;
pub mod ai_provider;
pub mod db;
pub mod economy;
pub mod eisenhower;
pub mod error;
pub mod io;
pub mod ipc_protocol;
pub mod mcp;
pub mod memory;
pub mod models;
pub mod nlp;
pub mod planning;
pub mod recurrence;
pub mod reminders;
pub mod repo;
pub mod settings;
pub mod sync;
pub mod theme;

pub use ai_hub::{
    AiAcceptAllOutcome, AiHubRepo, AiHubStatus, AiLastSeen, AiProposal, AiProposalAcceptOutcome,
    AiProposalStatus, AiRequest, AiRequestKind, AiRequestStatus, AiWritePolicy,
    AI_LAST_SEEN_META_KEY, AI_WRITE_POLICY_META_KEY,
};
pub use ai_provider::{
    AiDumpCandidate, AiProviderConfig, AiProviderPreset, AiProviderPublicConfig, AiProviderRepo,
    AiScoutResult, AI_PROVIDER_CONFIG_META_KEY,
};
pub use db::FaroDb;
pub use economy::{
    CreateWishInput, EconomyRepo, EconomySummary, LedgerEntry, LootDropResult, ScoreBreakdown, TaskFailureResult, compute_task_score, is_task_late, LootRarity,
    UpdateWishInput, Wish, WishRedeemResult, WishStatus, WishTier,
};
pub use eisenhower::compute_quadrant;
pub use error::{ConflictInfo, FaroError, Result};
pub use io::{
    export_full_backup_json, import_full_backup_json, import_ics, import_ticktick_csv,
    preview_ics, preview_ticktick_csv, run_auto_rolling_backup, AutoBackupOutcome,
    BackupRestoreMode, BackupRestoreSummary, ImportPreview, ImportResult,
};
pub use ipc_protocol::{
    execute_ipc_command, execute_ipc_command_with_host, execute_ipc_command_with_signals,
    CliEnvelope, IpcCommand, IpcExecOutcome, IpcExecRequest, IpcExecSignals,
};
pub use mcp::{
    handle_mcp_request, handle_mcp_request_with_meta, McpDispatchOutcome, McpHostOps,
    NoopMcpHostOps, MCP_TOOL_COUNT,
};
pub use memory::{
    AgentMemory, BrainDumpItem, BrainDumpResolveResult, BrainDumpStatus, BriefTaskItem, FocusBrief,
    McpAccessConfig, McpPublicConfig, McpScope, MemoryRepo, ObjectiveFacts,
    ResistanceDistribution, MCP_ACCESS_CONFIG_META_KEY,
};
pub use models::{
    CreateListInput, CreateTaskInput, DiagnoseAction, List, ListFolder, ListTree, Priority,
    Quadrant, ReminderMode, ResistanceLevel, Tag, TagWithCount, Task, TaskFilter, TaskReminder,
    TaskReminderInput, TaskStatus, TaskView, UpdateListInput, UpdateTaskInput,
    DEFAULT_ALL_DAY_REMINDER_TIME,
};
pub use nlp::{parse_quick_capture, QuickCaptureDraft};
pub use planning::{
    BatchOp, BatchResult, BatchUndoEntry, CalendarRangeData, PlanningEngine, TimeSlot, UndoSummary,
};
pub use recurrence::{
    HolidayCalendar, LunarDate, MonthlyMode, OccurrenceCompletionResult, OccurrenceStatus,
    ProjectedOccurrence, RecurrenceEngine, RecurrenceRule,
};
pub use reminders::{
    DeviceReminderPolicy, DeviceReminderPolicyRepo, DueReminder, ReminderScheduler,
    DEVICE_REMINDER_POLICY_META_KEY, SNOOZE_PRESET_MINUTES,
};
pub use repo::{
    CreateHabitInput, FocusMode, FocusRepo, FocusSession, FocusStats, Habit, HabitFrequency,
    HabitRepo, HabitSection, HabitStatusItem, ListRepo, TaskFocusStat, TaskRepo, UpdateHabitInput,
    DEFAULT_MIN_PERSIST_SEC,
};
pub use settings::{
    render_reminder_text, settings_catalog, AnimationLevel, AppPreferences, CalendarDefaultMode,
    DeskCalendarMode, DeviceReminderSettings, ReminderSoundPreset, ReminderTemplateContext,
    SettingsCatalogEntry, SettingsCatalogOption, SettingsFieldKind, SettingsLevel, SettingsRepo,
    APP_PREFERENCES_META_KEY, DESKTOP_EXE_PATH_META_KEY, DEVICE_REMINDER_SETTINGS_META_KEY,
    MAX_CUSTOM_SOUND_BYTES, MAX_REMINDER_MESSAGE_CHARS,
};
pub use sync::{
    constant_time_eq, derive_pairing_key, discover_lan_hosts, generate_random_hex,
    hash_token_sha256, local_ipv4_addresses, pair_resp_aad, parse_propfind_xml, DeviceRegistry,
    DiscoveredHost, EncryptedEnvelope, HttpWebDavTransport, LanClientConfig, LanClientConfigRepo,
    LanSyncClient, LanSyncServer, LanSyncServerConfig, LanSyncStatus, LanSyncSummary,
    LanWsClientHandle, MdnsAdvertiser, PairedDevice, PairedHostResult, PairingBundle,
    PairingManager, PairingRedeemInner, PairingRedeemRequest, PairingRedeemResponse,
    PairingSessionPublic, SyncApplyReport, SyncEngine, SyncExchangeRequest, SyncExchangeResponse,
    SyncInfoResponse, SyncOpRecord, VaultCrypto, VaultKey, WebDavConfig, WebDavConfigRepo,
    WebDavEntry, WebDavGetResult, WebDavPublicConfig, WebDavPutOutcome, WebDavSyncAdapter,
    WebDavSyncSummary, WebDavTransport, WsClientMessage, WsServerMessage, DEFAULT_EXCHANGE_LIMIT,
    DEFAULT_PAIRING_TTL_MS, DEFAULT_WEBDAV_REMOTE_ROOT, DEFAULT_WEBDAV_SYNC_INTERVAL_SEC,
    EXCHANGE_AAD, LAN_CLIENT_CONFIG_META_KEY, LAN_EXCLUDED_SEQS_META_KEY, MAX_PAIRING_ATTEMPTS,
    MDNS_SERVICE_TYPE, PAIR_AAD, PAIR_REQ_AAD, PAIR_RESP_AAD_PREFIX, SYNC_PROTOCOL_VERSION,
    SYNC_VAULT_KEY_META_KEY, WEBDAV_CONFIG_META_KEY, WEBDAV_EXCLUDED_SEQS_META_KEY,
    WEBDAV_INGESTED_CHUNKS_META_KEY, WS_AAD,
};
pub use theme::{
    AmbientMode, ColorMode, CornerRadius, Density, GlassStyle, HomeLayout, LocalAppearanceConfig,
    SidebarMode, ThemeConfig, ThemePreset, ThemeRepo, VisibleModules, WidgetStyle,
    LOCAL_APPEARANCE_META_KEY, MAX_FONT_SCALE, MIN_FONT_SCALE, THEME_CONFIG_META_KEY,
};
