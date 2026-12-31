use std::io::Read;
use std::path::PathBuf;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use clap::{ArgGroup, Parser, Subcommand};
use serde::Deserialize;

use faro_core::{
    BackupRestoreMode, BatchOp, CreateTaskInput, CreateWishInput, DiagnoseAction, IpcCommand,
    Priority, Quadrant, RecurrenceRule, ReminderMode, ResistanceLevel, TaskReminderInput,
    UpdateTaskInput, WishTier,
};

#[derive(Debug, Clone, Copy)]
pub enum OutputKind {
    Agenda,
    TaskList,
    TaskShow,
    Tags,
    FreeSlots,
    HabitsStatus,
    FocusStats,
    Mutation,
    Batch,
    Undo,
    History,
    BackupExport,
    BackupRestore,
    ImportPreview,
    ImportResult,
    SyncStatus,
    SyncRecoveryHint,
    SyncRecoveryExport,
    SyncRecoveryImport,
    SyncDevicesList,
    SyncDeviceRevoke,
    SyncLanPair,
    SyncLanSync,
    SyncLanDiscover,
    SyncWebDavConfig,
    SyncWebDavTest,
    SyncNow,
    AgentBrief,
    TaskAttachPrep,
    TaskDiagnose,
    EconomySummary,
    WishList,
    WishCreate,
    WishRedeem,
    MemoryList,
    MemoryUpsert,
    DumpAdd,
    DumpList,
    DumpResolve,
    Settings,
    ListsList,
    ListItem,
    ListDelete,
    HabitsList,
    HabitItem,
    HabitCheckin,
    TaskRestore,
    AiStatus,
    AiPolicy,
    AiRequests,
    AiRequestItem,
    AiProposals,
    AiProposalItem,
    AiAcceptAll,
}

#[derive(Debug, Parser)]
#[command(name = "faro", version, about = "Faro local CLI for humans and AI agents")]
pub struct Cli {
    /// Override SQLite database path (skips default %APPDATA% IPC unless FARO_IPC_FILE is set).
    #[arg(long, global = true)]
    pub db: Option<PathBuf>,

    /// Emit strict JSON envelope output.
    #[arg(long, global = true)]
    pub json: bool,

    /// IANA timezone used for date/time parsing and display.
    #[arg(long, global = true)]
    pub tz: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Show projected agenda items, focus sessions, and habit strips for a date range.
    Agenda {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
    },
    /// List tasks matching filters.
    List {
        #[arg(long, group = "list_view")]
        inbox: bool,
        #[arg(long, group = "list_view")]
        today: bool,
        #[arg(long, group = "list_view")]
        next7: bool,
        #[arg(long, group = "list_view")]
        completed: bool,
        #[arg(long, group = "list_view")]
        trash: bool,
        #[arg(long)]
        date: Option<String>,
        #[arg(long)]
        list: Option<String>,
        #[arg(long)]
        tag: Option<String>,
        #[arg(long)]
        priority: Option<String>,
        #[arg(long)]
        include_done: bool,
        #[arg(long)]
        include_deleted: bool,
    },
    /// Show full details of a single task.
    Show { id: String },
    /// List active tags with open task counts.
    Tags,
    /// Compute available time slots within daily work hours.
    FreeSlots {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long, default_value = "09:00-22:00")]
        work_hours: String,
        #[arg(long, default_value_t = 30)]
        min_minutes: u32,
    },
    /// Habit tracking commands.
    #[command(visible_alias = "habit")]
    Habits {
        #[command(subcommand)]
        command: HabitsCommands,
    },
    /// Read, update, or reset Faro settings (secrets are strictly redacted/read-only).
    Settings {
        #[command(subcommand)]
        command: SettingsCommands,
    },
    /// Manage task lists (plural; `faro list` continues to list tasks).
    Lists {
        #[command(subcommand)]
        command: ListsCommands,
    },
    /// Focus statistics commands.
    Focus {
        #[command(subcommand)]
        command: FocusCommands,
    },
    /// Add a new task or scheduled block.
    Add {
        title: String,
        #[arg(long)]
        start: Option<String>,
        #[arg(long)]
        end: Option<String>,
        #[arg(long)]
        all_day: bool,
        #[arg(long)]
        list: Option<String>,
        #[arg(long)]
        parent: Option<String>,
        #[arg(long, default_value = "")]
        notes: String,
        #[arg(long, default_value = "none")]
        priority: String,
        #[arg(long)]
        tag: Vec<String>,
        #[arg(long)]
        remind: Vec<String>,
        #[arg(long)]
        reminder_message: Option<String>,
        #[arg(long)]
        repeat: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        strict: bool,
    },
    /// Update fields on an existing task.
    Update {
        id: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        notes: Option<String>,
        #[arg(long, group = "upd_list")]
        list: Option<String>,
        #[arg(long, group = "upd_list")]
        clear_list: bool,
        #[arg(long)]
        priority: Option<String>,
        #[arg(long)]
        start: Option<String>,
        #[arg(long)]
        end: Option<String>,
        #[arg(long, group = "upd_all_day")]
        all_day: bool,
        #[arg(long, group = "upd_all_day")]
        no_all_day: bool,
        #[arg(long)]
        tag: Vec<String>,
        #[arg(long)]
        remind: Vec<String>,
        #[arg(long, group = "upd_rem_msg")]
        reminder_message: Option<String>,
        #[arg(long, group = "upd_rem_msg")]
        clear_reminder_message: bool,
        #[arg(long, group = "upd_repeat")]
        repeat: Option<String>,
        #[arg(long, group = "upd_repeat")]
        clear_repeat: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        strict: bool,
    },
    /// Mark a task (or recurring occurrence) complete.
    Done {
        id: String,
        #[arg(long)]
        occurrence: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        strict: bool,
    },
    /// Reschedule a task to a new time window or date.
    Reschedule {
        id: String,
        #[arg(long)]
        start: Option<String>,
        #[arg(long)]
        end: Option<String>,
        #[arg(long)]
        date: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        strict: bool,
    },
    /// Soft-delete a task.
    Delete {
        id: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        strict: bool,
    },
    /// Execute a batch of operations atomically from a JSON file or UTF-8 stdin.
    #[command(group(ArgGroup::new("input_src").required(true).args(["file", "stdin"])))]
    Batch {
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        stdin: bool,
        #[arg(long)]
        summary: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        strict: bool,
    },
    /// Undo a specific batch ID or the latest un-reverted batch.
    Undo { batch_id: Option<String> },
    /// Show batch undo history (newest first).
    History {
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Export or restore full lossless JSON backups.
    Backup {
        #[command(subcommand)]
        command: BackupCommands,
    },
    /// Import tasks from TickTick CSV or iCalendar (.ics) files.
    Import {
        #[command(subcommand)]
        command: ImportCommands,
    },
    /// Configure and run offline-first LAN and WebDAV sync.
    Sync {
        #[command(subcommand)]
        command: SyncCommands,
    },
    /// Run pure Rust stdio JSON-RPC 2.0 MCP server for external AI agents.
    Mcp,
    /// Agent-centric context commands (<=200-char distilled focus brief).
    Agent {
        #[command(subcommand)]
        command: AgentCommands,
    },
    /// Task anti-procrastination helpers (attach prep draft / zero-guilt diagnose).
    Task {
        #[command(subcommand)]
        command: TaskCommands,
    },
    /// Manage dual-track wishes (T1/T2 spend pool & T3 dream goal) and economy summary.
    Wish {
        #[command(subcommand)]
        command: WishCommands,
    },
    /// Read or upsert transparent semantic memories for AI agents.
    Memory {
        #[command(subcommand)]
        command: MemoryCommands,
    },
    /// Manage asynchronous brain dump queue items.
    Dump {
        #[command(subcommand)]
        command: DumpCommands,
    },
    /// Manage the local AI Hub (status, write policy, requests, proposals, approvals).
    Ai {
        #[command(subcommand)]
        command: AiCommands,
    },
}

#[derive(Debug, Subcommand)]
pub enum AiCommands {
    /// Show AI Hub status (write policy, last seen agent, pending counts, MCP tool count).
    Status,
    /// Get or set AI MCP write policy (auto | approve).
    Policy {
        /// Optional policy value: auto or approve.
        policy: Option<String>,
    },
    /// List, add, or cancel AI Hub requests (defaults to `ls`).
    Requests {
        #[command(subcommand)]
        command: Option<AiRequestsCommands>,
    },
    /// List AI Hub pending/decided proposals (defaults to `ls`).
    Proposals {
        #[command(subcommand)]
        command: Option<AiProposalsCommands>,
    },
    /// Accept one pending proposal by ID or all pending proposals with --all.
    #[command(group(ArgGroup::new("accept_target").required(true).args(["id", "all"])))]
    Accept {
        id: Option<String>,
        #[arg(long)]
        all: bool,
    },
    /// Reject a pending AI proposal by ID.
    Reject { id: String },
}

#[derive(Debug, Subcommand)]
pub enum AiRequestsCommands {
    /// List AI Hub requests (or brain dumps via --kind dump).
    Ls {
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Queue a new device-local AI Hub request.
    Add {
        text: String,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long, default_value = "cli")]
        source: String,
    },
    /// Cancel a pending or claimed AI Hub request.
    Cancel { id: String },
}

#[derive(Debug, Subcommand)]
pub enum AiProposalsCommands {
    /// List AI proposals.
    Ls {
        #[arg(long)]
        status: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
}

#[derive(Debug, Subcommand)]
pub enum AgentCommands {
    /// Emit distilled <=200-char focus brief, today's focus/stuck tasks, pending dumps, and economy status.
    Brief {
        #[arg(long)]
        date: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum TaskCommands {
    /// Attach micro_step_0 and/or 30% prep_draft_md to a task card (undoable).
    AttachPrep {
        id: String,
        #[arg(long)]
        step0: Option<String>,
        #[arg(long)]
        draft: Option<String>,
        #[arg(long)]
        resistance: Option<String>,
        #[arg(long)]
        source_agent: Option<String>,
    },
    /// Apply a zero-guilt overdue diagnosis action to a task.
    Diagnose {
        id: String,
        #[arg(long)]
        action: String,
        #[arg(long)]
        detail: Option<String>,
    },
    /// Restore a soft-deleted task from Trash.
    Restore { id: String },
}

#[derive(Debug, Subcommand)]
pub enum WishCommands {
    /// List wishes in the reward pool.
    List {
        #[arg(long)]
        include_archived: bool,
    },
    /// Add a new T1/T2/T3 wish.
    Add {
        title: String,
        #[arg(long)]
        tier: String,
        #[arg(long)]
        cost: i64,
        #[arg(long)]
        url: Option<String>,
    },
    /// Redeem an active or locked T3 wish.
    Redeem { id: String },
    /// Show current spend balance, dream balance, loot bag, WIP status, and T3 progress.
    Summary {
        #[arg(long)]
        date: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MemoryCommands {
    /// List semantic agent memories.
    List {
        #[arg(long)]
        include_muted: bool,
    },
    /// Add or update a semantic memory by topic.
    Add {
        #[arg(long)]
        topic: String,
        #[arg(long)]
        summary: String,
        #[arg(long, default_value = "cli")]
        source: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DumpCommands {
    /// Append raw text to the asynchronous brain dump queue.
    Add {
        text: String,
        #[arg(long, default_value = "cli")]
        source: String,
    },
    /// List pending (or all) brain dump items.
    List {
        #[arg(long)]
        include_resolved: bool,
    },
    /// Resolve a pending brain dump into structured tasks (idempotent and undoable).
    Resolve {
        id: String,
        #[arg(long)]
        source_agent: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum SyncCommands {
    /// Show sync device identity, vault fingerprint, LAN pairing, and WebDAV status.
    Status,
    /// Inspect vault fingerprint, reveal the recovery code (--show), or import one (--import).
    RecoveryCode {
        #[arg(long, group = "rc_action")]
        show: bool,
        #[arg(long, group = "rc_action")]
        import: Option<String>,
    },
    /// List paired LAN devices or revoke a paired device.
    Devices {
        #[arg(long, group = "dev_action")]
        all: bool,
        #[arg(long, group = "dev_action")]
        revoke: Option<String>,
    },
    /// LAN host discovery, pairing, and sync commands.
    Lan {
        #[command(subcommand)]
        command: SyncLanCommands,
    },
    /// WebDAV encrypted sync configuration and connection testing.
    Webdav {
        #[command(subcommand)]
        command: SyncWebDavCommands,
    },
    /// Run enabled LAN and/or WebDAV sync immediately.
    Now,
}

#[derive(Debug, Subcommand)]
pub enum SyncLanCommands {
    /// Pair this device with a LAN sync host using a 6-digit pairing code.
    Pair {
        #[arg(long)]
        host: String,
        #[arg(long)]
        code: String,
        #[arg(long)]
        secret: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        platform: Option<String>,
    },
    /// Sync bidirectionally with the paired LAN host.
    Sync {
        #[arg(long)]
        host: Option<String>,
    },
    /// Discover Faro LAN sync hosts on the local network via mDNS.
    Discover {
        #[arg(long, default_value_t = 1500)]
        timeout_ms: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum SyncWebDavCommands {
    /// Configure WebDAV encrypted sync settings (preserves existing password unless replaced or cleared).
    Config {
        #[arg(long, group = "wd_enable")]
        enable: bool,
        #[arg(long, group = "wd_enable")]
        disable: bool,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        username: Option<String>,
        #[arg(long, group = "wd_password")]
        password: Option<String>,
        #[arg(long, group = "wd_password")]
        clear_password: bool,
        #[arg(long)]
        root: Option<String>,
        #[arg(long)]
        interval: Option<u64>,
    },
    /// Verify connectivity and credentials against the configured WebDAV endpoint.
    Test,
}

#[derive(Debug, Subcommand)]
pub enum BackupCommands {
    /// Export all synced domain data to JSON (stdout or --out file).
    Export {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Restore a JSON backup into the database.
    Restore {
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value = "merge")]
        mode: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ImportCommands {
    /// Import tasks exported from TickTick CSV.
    Ticktick {
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        allow_duplicates: bool,
    },
    /// Import VEVENT and VTODO items from an iCalendar (.ics) file.
    Ics {
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        list: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        allow_duplicates: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SettingsCommands {
    /// Read allowed settings sections (secrets are never returned).
    Get {
        #[arg(long)]
        section: Option<String>,
    },
    /// Partially update allowed settings via JSON/file and/or flags (undoable).
    Set {
        /// JSON patch object (also accepted as `--json '<PATCH>'`).
        #[arg(long = "patch-json")]
        patch_json: Option<String>,
        /// Path to a UTF-8 JSON file containing the settings patch object.
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        color_mode: Option<String>,
        #[arg(long)]
        calendar_mode: Option<String>,
        #[arg(long)]
        animation_level: Option<String>,
        #[arg(long)]
        sound_preset: Option<String>,
        #[arg(long)]
        strong_sound_preset: Option<String>,
        #[arg(long)]
        sound_volume: Option<f64>,
        #[arg(long, value_name = "BOOL")]
        win_toast: Option<String>,
        #[arg(long, value_name = "BOOL")]
        win_popup: Option<String>,
        #[arg(long, value_name = "BOOL")]
        autostart: Option<String>,
    },
    /// Reset a settings section (or all non-secret settings) to defaults (undoable).
    Reset {
        #[arg(long)]
        section: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ListsCommands {
    /// List folders, task lists, and tags.
    Ls,
    /// Create a new task list.
    Add {
        name: String,
        #[arg(long)]
        color: Option<String>,
        #[arg(long)]
        icon: Option<String>,
        #[arg(long)]
        folder: Option<String>,
    },
    /// Update an existing task list.
    Update {
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, group = "list_color")]
        color: Option<String>,
        #[arg(long, group = "list_color")]
        clear_color: bool,
        #[arg(long, group = "list_icon")]
        icon: Option<String>,
        #[arg(long, group = "list_icon")]
        clear_icon: bool,
        #[arg(long, group = "list_folder")]
        folder: Option<String>,
        #[arg(long, group = "list_folder")]
        clear_folder: bool,
    },
    /// Soft-delete a task list (tasks move to Inbox).
    Delete { id: String },
}

#[derive(Debug, Subcommand)]
pub enum HabitsCommands {
    /// Show habit statuses and streaks for a date.
    Status {
        #[arg(long, default_value = "today")]
        date: String,
    },
    /// List habits and daily status items.
    Ls {
        #[arg(long)]
        date: Option<String>,
        #[arg(long)]
        include_archived: bool,
    },
    /// Create a new habit.
    Add {
        name: String,
        #[arg(long, default_value = "daily")]
        frequency: String,
        #[arg(long, default_value_t = 1)]
        target: u32,
        #[arg(long, default_value = "anytime")]
        section: String,
        #[arg(long)]
        reminder_time: Option<String>,
        #[arg(long)]
        color: Option<String>,
        #[arg(long)]
        icon: Option<String>,
    },
    /// Update an existing habit.
    Update {
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        frequency: Option<String>,
        #[arg(long)]
        target: Option<u32>,
        #[arg(long)]
        section: Option<String>,
        #[arg(long, group = "hab_rem")]
        reminder_time: Option<String>,
        #[arg(long, group = "hab_rem")]
        clear_reminder_time: bool,
        #[arg(long, group = "hab_color")]
        color: Option<String>,
        #[arg(long, group = "hab_color")]
        clear_color: bool,
        #[arg(long, group = "hab_icon")]
        icon: Option<String>,
        #[arg(long, group = "hab_icon")]
        clear_icon: bool,
        #[arg(long, value_name = "BOOL")]
        archived: Option<String>,
    },
    /// Archive or unarchive a habit.
    Archive {
        id: String,
        #[arg(long)]
        unarchive: bool,
    },
    /// Record a habit check-in delta.
    Checkin {
        id: String,
        #[arg(long, default_value = "today")]
        date: String,
        #[arg(long, default_value_t = 1)]
        delta: i32,
    },
}

#[derive(Debug, Subcommand)]
pub enum FocusCommands {
    /// Show aggregated focus statistics over a range.
    Stats {
        #[arg(long, default_value = "7d")]
        range: String,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
    },
}

pub fn build_command(cli: &Cli) -> Result<(IpcCommand, OutputKind), String> {
    let tz_str = cli
        .tz
        .clone()
        .or_else(|| std::env::var("FARO_TZ").ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| "Asia/Shanghai".to_string());
    let zone: Tz = tz_str
        .parse()
        .map_err(|_| format!("invalid timezone '{tz_str}'"))?;

    match &cli.command {
        Commands::Agenda { from, to } => Ok((
            IpcCommand::Agenda {
                from: resolve_date(from, zone)?.format("%Y-%m-%d").to_string(),
                to: resolve_date(to, zone)?.format("%Y-%m-%d").to_string(),
                tz: tz_str,
            },
            OutputKind::Agenda,
        )),
        Commands::List {
            inbox,
            today,
            next7,
            completed,
            trash,
            date,
            list,
            tag,
            priority,
            include_done,
            include_deleted,
        } => {
            let view = if *inbox {
                Some("inbox".to_string())
            } else if *today {
                Some("today".to_string())
            } else if *next7 {
                Some("next7".to_string())
            } else if *completed {
                Some("completed".to_string())
            } else if *trash {
                Some("trash".to_string())
            } else {
                None
            };
            if let (Some(v @ ("inbox" | "completed" | "trash")), Some(_)) =
                (view.as_deref(), date.as_deref())
            {
                return Err(format!("--date cannot be combined with --{v}"));
            }
            let resolved_date = date
                .as_deref()
                .map(|raw| resolve_date(raw, zone).map(|d| d.format("%Y-%m-%d").to_string()))
                .transpose()?;
            let parsed_priority = priority.as_deref().map(parse_priority).transpose()?;
            Ok((
                IpcCommand::List {
                    view,
                    date: resolved_date,
                    list: list.clone(),
                    tag: tag.clone(),
                    priority: parsed_priority,
                    include_done: *include_done,
                    include_deleted: *include_deleted,
                    tz: tz_str,
                },
                OutputKind::TaskList,
            ))
        }
        Commands::Show { id } => Ok((IpcCommand::Show { id: id.clone() }, OutputKind::TaskShow)),
        Commands::Tags => Ok((IpcCommand::Tags, OutputKind::Tags)),
        Commands::FreeSlots {
            from,
            to,
            work_hours,
            min_minutes,
        } => {
            let (work_start, work_end) = parse_work_hours(work_hours)?;
            Ok((
                IpcCommand::FreeSlots {
                    from: resolve_date(from, zone)?.format("%Y-%m-%d").to_string(),
                    to: resolve_date(to, zone)?.format("%Y-%m-%d").to_string(),
                    work_start,
                    work_end,
                    min_minutes: *min_minutes,
                    tz: tz_str,
                },
                OutputKind::FreeSlots,
            ))
        }
        Commands::Settings { command } => match command {
            SettingsCommands::Get { section } => {
                let sections = match section.as_deref() {
                    None => None,
                    Some(raw) => {
                        let norm = normalize_settings_section_alias(raw);
                        if norm == "all" {
                            None
                        } else {
                            Some(vec![norm.to_string()])
                        }
                    }
                };
                Ok((IpcCommand::SettingsGet { sections }, OutputKind::Settings))
            }
            SettingsCommands::Set {
                patch_json,
                file,
                color_mode,
                calendar_mode,
                animation_level,
                sound_preset,
                strong_sound_preset,
                sound_volume,
                win_toast,
                win_popup,
                autostart,
            } => {
                let patch = build_settings_patch(
                    patch_json.as_deref(),
                    file.as_deref(),
                    color_mode.as_deref(),
                    calendar_mode.as_deref(),
                    animation_level.as_deref(),
                    sound_preset.as_deref(),
                    strong_sound_preset.as_deref(),
                    *sound_volume,
                    win_toast.as_deref(),
                    win_popup.as_deref(),
                    autostart.as_deref(),
                )?;
                Ok((IpcCommand::SettingsUpdate { patch }, OutputKind::Settings))
            }
            SettingsCommands::Reset { section } => {
                let normalized = normalize_settings_section_alias(section).to_string();
                Ok((
                    IpcCommand::SettingsReset {
                        section: normalized,
                    },
                    OutputKind::Settings,
                ))
            }
        },
        Commands::Lists { command } => match command {
            ListsCommands::Ls => Ok((IpcCommand::ListsList, OutputKind::ListsList)),
            ListsCommands::Add {
                name,
                color,
                icon,
                folder,
            } => Ok((
                IpcCommand::ListCreate {
                    name: name.clone(),
                    color: color.clone(),
                    icon: icon.clone(),
                    folder_id: folder.clone(),
                },
                OutputKind::ListItem,
            )),
            ListsCommands::Update {
                id,
                name,
                color,
                clear_color,
                icon,
                clear_icon,
                folder,
                clear_folder,
            } => Ok((
                IpcCommand::ListUpdate {
                    id: id.clone(),
                    name: name.clone(),
                    color: opt_double_str(color.as_deref(), *clear_color),
                    icon: opt_double_str(icon.as_deref(), *clear_icon),
                    folder_id: opt_double_str(folder.as_deref(), *clear_folder),
                },
                OutputKind::ListItem,
            )),
            ListsCommands::Delete { id } => Ok((
                IpcCommand::ListDelete { id: id.clone() },
                OutputKind::ListDelete,
            )),
        },
        Commands::Habits { command } => match command {
            HabitsCommands::Status { date } => Ok((
                IpcCommand::HabitsStatus {
                    date: resolve_date(date, zone)?.format("%Y-%m-%d").to_string(),
                    tz: tz_str,
                },
                OutputKind::HabitsStatus,
            )),
            HabitsCommands::Ls {
                date,
                include_archived,
            } => {
                let resolved_date = date
                    .as_deref()
                    .map(|raw| resolve_date(raw, zone).map(|d| d.format("%Y-%m-%d").to_string()))
                    .transpose()?;
                Ok((
                    IpcCommand::HabitsList {
                        date: resolved_date,
                        include_archived: *include_archived,
                        tz: tz_str,
                    },
                    OutputKind::HabitsList,
                ))
            }
            HabitsCommands::Add {
                name,
                frequency,
                target,
                section,
                reminder_time,
                color,
                icon,
            } => Ok((
                IpcCommand::HabitCreate {
                    name: name.clone(),
                    frequency: frequency.clone(),
                    target_count: *target,
                    section: section.clone(),
                    reminder_time: reminder_time.clone(),
                    color: color.clone(),
                    icon: icon.clone(),
                },
                OutputKind::HabitItem,
            )),
            HabitsCommands::Update {
                id,
                name,
                frequency,
                target,
                section,
                reminder_time,
                clear_reminder_time,
                color,
                clear_color,
                icon,
                clear_icon,
                archived,
            } => {
                let is_archived = archived.as_deref().map(parse_bool_flag).transpose()?;
                Ok((
                    IpcCommand::HabitUpdate {
                        id: id.clone(),
                        name: name.clone(),
                        frequency: frequency.clone(),
                        target_count: *target,
                        section: section.clone(),
                        reminder_time: opt_double_str(
                            reminder_time.as_deref(),
                            *clear_reminder_time,
                        ),
                        color: opt_double_str(color.as_deref(), *clear_color),
                        icon: opt_double_str(icon.as_deref(), *clear_icon),
                        is_archived,
                    },
                    OutputKind::HabitItem,
                ))
            }
            HabitsCommands::Archive { id, unarchive } => Ok((
                IpcCommand::HabitArchive {
                    id: id.clone(),
                    archived: !*unarchive,
                },
                OutputKind::HabitItem,
            )),
            HabitsCommands::Checkin { id, date, delta } => Ok((
                IpcCommand::HabitCheckin {
                    id: id.clone(),
                    date: resolve_date(date, zone)?.format("%Y-%m-%d").to_string(),
                    delta: *delta,
                    tz: tz_str,
                },
                OutputKind::HabitCheckin,
            )),
        },
        Commands::Focus { command } => match command {
            FocusCommands::Stats { range, from, to } => {
                let (from_ms, to_ms) = resolve_focus_range(range, from.as_deref(), to.as_deref(), zone)?;
                Ok((IpcCommand::FocusStats { from_ms, to_ms }, OutputKind::FocusStats))
            }
        },
        Commands::Add {
            title,
            start,
            end,
            all_day,
            list,
            parent,
            notes,
            priority,
            tag,
            remind,
            reminder_message,
            repeat,
            dry_run,
            strict,
        } => {
            let parsed_start = start
                .as_deref()
                .map(|s| parse_datetime_or_date(s, zone, None))
                .transpose()?;
            let anchor_date = parsed_start.as_ref().and_then(|s| s.date);
            let parsed_end = end
                .as_deref()
                .map(|s| parse_datetime_or_date(s, zone, anchor_date))
                .transpose()?;

            let has_time = parsed_start.as_ref().and_then(|s| s.ms).is_some()
                || parsed_end.as_ref().and_then(|e| e.ms).is_some();
            let is_all_day = *all_day || (!has_time && (parsed_start.is_some() || parsed_end.is_some()));

            let input = CreateTaskInput {
                title: title.clone(),
                parent_task_id: parent.clone(),
                list_id: None,
                notes_md: notes.clone(),
                priority: parse_priority(priority)?,
                quadrant_override: None,
                is_all_day,
                start_date: parsed_start
                    .as_ref()
                    .and_then(|s| s.date.map(|d| d.format("%Y-%m-%d").to_string())),
                end_date: parsed_end
                    .as_ref()
                    .and_then(|e| e.date.map(|d| d.format("%Y-%m-%d").to_string())),
                start_at: parsed_start.as_ref().and_then(|s| s.ms),
                end_at: parsed_end.as_ref().and_then(|e| e.ms),
                timezone: Some(tz_str.clone()),
                recurrence_rule_json: repeat.as_deref().map(parse_repeat).transpose()?,
                sort_order: 0,
                reminder_message: reminder_message.clone(),
                tags: tag.clone(),
                reminders: parse_reminders(remind)?,
                ..Default::default()
            };
            Ok((
                IpcCommand::Add {
                    input,
                    list_name: list.clone(),
                    dry_run: *dry_run,
                    strict: *strict,
                    tz: tz_str,
                },
                OutputKind::Mutation,
            ))
        }
        Commands::Update {
            id,
            title,
            notes,
            list,
            clear_list,
            priority,
            start,
            end,
            all_day,
            no_all_day,
            tag,
            remind,
            reminder_message,
            clear_reminder_message,
            repeat,
            clear_repeat,
            dry_run,
            strict,
        } => {
            let parsed_start = start
                .as_deref()
                .map(|s| parse_datetime_or_date(s, zone, None))
                .transpose()?;
            let anchor_date = parsed_start.as_ref().and_then(|s| s.date);
            let parsed_end = end
                .as_deref()
                .map(|s| parse_datetime_or_date(s, zone, anchor_date))
                .transpose()?;

            let patch = UpdateTaskInput {
                title: title.clone(),
                notes_md: notes.clone(),
                list_id: if *clear_list { Some(None) } else { None },
                priority: priority.as_deref().map(parse_priority).transpose()?,
                is_all_day: if *all_day {
                    Some(true)
                } else if *no_all_day {
                    Some(false)
                } else {
                    None
                },
                start_date: parsed_start
                    .as_ref()
                    .and_then(|s| s.date.map(|d| Some(d.format("%Y-%m-%d").to_string()))),
                end_date: parsed_end
                    .as_ref()
                    .and_then(|e| e.date.map(|d| Some(d.format("%Y-%m-%d").to_string()))),
                start_at: parsed_start.as_ref().and_then(|s| s.ms.map(Some)),
                end_at: parsed_end.as_ref().and_then(|e| e.ms.map(Some)),
                recurrence_rule_json: if *clear_repeat {
                    Some(None)
                } else if let Some(raw) = repeat.as_deref() {
                    Some(Some(parse_repeat(raw)?))
                } else {
                    None
                },
                tags: if tag.is_empty() { None } else { Some(tag.clone()) },
                reminder_message: opt_double_str(
                    reminder_message.as_deref(),
                    *clear_reminder_message,
                ),
                reminders: if remind.is_empty() {
                    None
                } else {
                    Some(parse_reminders(remind)?)
                },
                ..Default::default()
            };
            Ok((
                IpcCommand::Update {
                    id: id.clone(),
                    patch,
                    list_name: list.clone(),
                    dry_run: *dry_run,
                    strict: *strict,
                    tz: tz_str,
                },
                OutputKind::Mutation,
            ))
        }
        Commands::Done {
            id,
            occurrence,
            dry_run,
            strict,
        } => {
            let occurrence_key = occurrence
                .as_deref()
                .map(|raw| resolve_date(raw, zone).map(|d| d.format("%Y-%m-%d").to_string()))
                .transpose()?;
            Ok((
                IpcCommand::Done {
                    id: id.clone(),
                    occurrence_key,
                    dry_run: *dry_run,
                    strict: *strict,
                    tz: tz_str,
                },
                OutputKind::Mutation,
            ))
        }
        Commands::Reschedule {
            id,
            start,
            end,
            date,
            dry_run,
            strict,
        } => {
            let parsed_start = start
                .as_deref()
                .map(|s| parse_datetime_or_date(s, zone, None))
                .transpose()?;
            let anchor_date = parsed_start.as_ref().and_then(|s| s.date);
            let parsed_end = end
                .as_deref()
                .map(|s| parse_datetime_or_date(s, zone, anchor_date))
                .transpose()?;
            let start_date = if let Some(raw) = date.as_deref() {
                Some(resolve_date(raw, zone)?.format("%Y-%m-%d").to_string())
            } else {
                parsed_start
                    .as_ref()
                    .and_then(|s| s.date.map(|d| d.format("%Y-%m-%d").to_string()))
            };
            Ok((
                IpcCommand::Reschedule {
                    id: id.clone(),
                    start_at: parsed_start.as_ref().and_then(|s| s.ms),
                    end_at: parsed_end.as_ref().and_then(|e| e.ms),
                    start_date,
                    dry_run: *dry_run,
                    strict: *strict,
                    tz: tz_str,
                },
                OutputKind::Mutation,
            ))
        }
        Commands::Delete {
            id,
            dry_run,
            strict,
        } => Ok((
            IpcCommand::Delete {
                id: id.clone(),
                dry_run: *dry_run,
                strict: *strict,
                tz: tz_str,
            },
            OutputKind::Mutation,
        )),
        Commands::Batch {
            file,
            stdin,
            summary,
            dry_run,
            strict,
        } => {
            let raw_text = if *stdin {
                let mut bytes = Vec::new();
                std::io::stdin()
                    .read_to_end(&mut bytes)
                    .map_err(|e| format!("failed to read stdin: {e}"))?;
                String::from_utf8(bytes)
                    .map_err(|e| format!("stdin must be valid UTF-8: {e}"))?
            } else if let Some(path) = file {
                let bytes = std::fs::read(path)
                    .map_err(|e| format!("failed to read batch file '{}': {e}", path.display()))?;
                String::from_utf8(bytes)
                    .map_err(|e| format!("batch file '{}' must be valid UTF-8: {e}", path.display()))?
            } else {
                return Err("batch requires --file or --stdin".into());
            };

            let (cli_ops, parsed_summary) = parse_batch_payload(&raw_text)?;
            let mut ops = Vec::with_capacity(cli_ops.len());
            for op in cli_ops {
                ops.push(op.into_batch_op(zone, &tz_str)?);
            }
            let effective_summary = summary
                .clone()
                .or(parsed_summary)
                .unwrap_or_else(|| format!("batch ({} ops)", ops.len()));

            Ok((
                IpcCommand::Batch {
                    ops,
                    summary: effective_summary,
                    dry_run: *dry_run,
                    strict: *strict,
                    tz: tz_str,
                },
                OutputKind::Batch,
            ))
        }
        Commands::Undo { batch_id } => Ok((
            IpcCommand::Undo {
                batch_id: batch_id.clone(),
            },
            OutputKind::Undo,
        )),
        Commands::History { limit } => Ok((IpcCommand::History { limit: *limit }, OutputKind::History)),
        Commands::Backup { command } => match command {
            BackupCommands::Export { .. } => Ok((IpcCommand::BackupExport, OutputKind::BackupExport)),
            BackupCommands::Restore { file, mode } => {
                let raw_json = read_utf8_file(file, "backup")?;
                let parsed_mode = parse_restore_mode(mode)?;
                Ok((
                    IpcCommand::BackupRestore {
                        raw_json,
                        mode: parsed_mode,
                    },
                    OutputKind::BackupRestore,
                ))
            }
        },
        Commands::Import { command } => match command {
            ImportCommands::Ticktick {
                file,
                dry_run,
                allow_duplicates,
            } => {
                let raw_csv = read_utf8_file(file, "TickTick CSV")?;
                let kind = if *dry_run {
                    OutputKind::ImportPreview
                } else {
                    OutputKind::ImportResult
                };
                Ok((
                    IpcCommand::ImportTicktick {
                        raw_csv,
                        dry_run: *dry_run,
                        skip_duplicates: !*allow_duplicates,
                    },
                    kind,
                ))
            }
            ImportCommands::Ics {
                file,
                list,
                dry_run,
                allow_duplicates,
            } => {
                let raw_ics = read_utf8_file(file, "iCalendar")?;
                let kind = if *dry_run {
                    OutputKind::ImportPreview
                } else {
                    OutputKind::ImportResult
                };
                Ok((
                    IpcCommand::ImportIcs {
                        raw_ics,
                        list_name: list.clone(),
                        dry_run: *dry_run,
                        skip_duplicates: !*allow_duplicates,
                    },
                    kind,
                ))
            }
        },
        Commands::Sync { command } => match command {
            SyncCommands::Status => Ok((IpcCommand::SyncStatus, OutputKind::SyncStatus)),
            SyncCommands::RecoveryCode { show, import } => {
                if *show {
                    Ok((
                        IpcCommand::SyncRecoveryCodeExport,
                        OutputKind::SyncRecoveryExport,
                    ))
                } else if let Some(code) = import.as_deref() {
                    Ok((
                        IpcCommand::SyncRecoveryCodeImport {
                            code: code.to_string(),
                        },
                        OutputKind::SyncRecoveryImport,
                    ))
                } else {
                    Ok((IpcCommand::SyncStatus, OutputKind::SyncRecoveryHint))
                }
            }
            SyncCommands::Devices { all, revoke } => {
                if let Some(device_id) = revoke.as_deref() {
                    Ok((
                        IpcCommand::SyncDeviceRevoke {
                            device_id: device_id.to_string(),
                        },
                        OutputKind::SyncDeviceRevoke,
                    ))
                } else {
                    Ok((
                        IpcCommand::SyncDevicesList {
                            include_revoked: *all,
                        },
                        OutputKind::SyncDevicesList,
                    ))
                }
            }
            SyncCommands::Lan { command } => match command {
                SyncLanCommands::Pair {
                    host,
                    code,
                    secret,
                    name,
                    platform,
                } => Ok((
                    IpcCommand::SyncLanPair {
                        host: host.clone(),
                        code_6: code.clone(),
                        secret: secret.clone(),
                        device_name: name.clone().unwrap_or_else(default_device_name),
                        platform: platform
                            .clone()
                            .unwrap_or_else(|| std::env::consts::OS.to_string()),
                    },
                    OutputKind::SyncLanPair,
                )),
                SyncLanCommands::Sync { host } => Ok((
                    IpcCommand::SyncLanSync { host: host.clone() },
                    OutputKind::SyncLanSync,
                )),
                SyncLanCommands::Discover { .. } => {
                    Err("sync lan discover must be executed directly".into())
                }
            },
            SyncCommands::Webdav { command } => match command {
                SyncWebDavCommands::Config {
                    enable,
                    disable,
                    url,
                    username,
                    password,
                    clear_password,
                    root,
                    interval,
                } => {
                    let enabled = if *enable {
                        Some(true)
                    } else if *disable {
                        Some(false)
                    } else {
                        None
                    };
                    Ok((
                        IpcCommand::SyncWebDavConfig {
                            enabled,
                            base_url: url.clone(),
                            username: username.clone(),
                            password: password.clone(),
                            clear_password: *clear_password,
                            remote_root: root.clone(),
                            auto_sync_interval_sec: *interval,
                        },
                        OutputKind::SyncWebDavConfig,
                    ))
                }
                SyncWebDavCommands::Test => {
                    Ok((IpcCommand::SyncWebDavTest, OutputKind::SyncWebDavTest))
                }
            },
            SyncCommands::Now => Ok((IpcCommand::SyncNow, OutputKind::SyncNow)),
        },
        Commands::Mcp => Err("mcp must be executed directly".into()),
        Commands::Agent { command } => match command {
            AgentCommands::Brief { date } => {
                let resolved = date
                    .as_deref()
                    .map(|raw| resolve_date(raw, zone).map(|d| d.format("%Y-%m-%d").to_string()))
                    .transpose()?;
                Ok((
                    IpcCommand::AgentBrief {
                        date: resolved,
                        tz: tz_str,
                    },
                    OutputKind::AgentBrief,
                ))
            }
        },
        Commands::Task { command } => match command {
            TaskCommands::AttachPrep {
                id,
                step0,
                draft,
                resistance,
                source_agent,
            } => {
                let parsed_res = resistance
                    .as_deref()
                    .map(|r| ResistanceLevel::parse(r).map_err(|e| e.to_string()))
                    .transpose()?;
                Ok((
                    IpcCommand::TaskAttachPrep {
                        id: id.clone(),
                        micro_step_0: step0.clone(),
                        prep_draft_md: draft.clone(),
                        resistance_level: parsed_res,
                        source_agent: source_agent.clone(),
                        tz: Some(tz_str),
                    },
                    OutputKind::TaskAttachPrep,
                ))
            }
            TaskCommands::Diagnose { id, action, detail } => {
                let parsed_action = parse_diagnose_action(action)?;
                Ok((
                    IpcCommand::TaskDiagnose {
                        id: id.clone(),
                        action: parsed_action,
                        detail: detail.clone(),
                    },
                    OutputKind::TaskDiagnose,
                ))
            }
            TaskCommands::Restore { id } => Ok((
                IpcCommand::TaskRestore { id: id.clone() },
                OutputKind::TaskRestore,
            )),
        },
        Commands::Wish { command } => match command {
            WishCommands::List { include_archived } => Ok((
                IpcCommand::WishList {
                    include_archived: *include_archived,
                },
                OutputKind::WishList,
            )),
            WishCommands::Add {
                title,
                tier,
                cost,
                url,
            } => {
                let parsed_tier = WishTier::parse(tier).map_err(|e| e.to_string())?;
                Ok((
                    IpcCommand::WishCreate {
                        input: CreateWishInput {
                            tier: parsed_tier,
                            title: title.clone(),
                            cost: *cost,
                            action_url: url.clone(),
                        },
                    },
                    OutputKind::WishCreate,
                ))
            }
            WishCommands::Redeem { id } => Ok((
                IpcCommand::WishRedeem { id: id.clone() },
                OutputKind::WishRedeem,
            )),
            WishCommands::Summary { date } => {
                let resolved = date
                    .as_deref()
                    .map(|raw| resolve_date(raw, zone).map(|d| d.format("%Y-%m-%d").to_string()))
                    .transpose()?;
                Ok((
                    IpcCommand::EconomySummary {
                        date: resolved,
                        tz: tz_str,
                    },
                    OutputKind::EconomySummary,
                ))
            }
        },
        Commands::Memory { command } => match command {
            MemoryCommands::List { include_muted } => Ok((
                IpcCommand::MemoryList {
                    include_muted: *include_muted,
                },
                OutputKind::MemoryList,
            )),
            MemoryCommands::Add {
                topic,
                summary,
                source,
            } => Ok((
                IpcCommand::MemoryUpsert {
                    topic: topic.clone(),
                    summary: summary.clone(),
                    source_agent: source.clone(),
                },
                OutputKind::MemoryUpsert,
            )),
        },
        Commands::Dump { command } => match command {
            DumpCommands::Add { text, source } => Ok((
                IpcCommand::DumpAdd {
                    raw_text: text.clone(),
                    source: source.clone(),
                },
                OutputKind::DumpAdd,
            )),
            DumpCommands::List { include_resolved } => Ok((
                IpcCommand::DumpList {
                    include_resolved: *include_resolved,
                },
                OutputKind::DumpList,
            )),
            DumpCommands::Resolve { id, source_agent } => Ok((
                IpcCommand::DumpResolve {
                    id: id.clone(),
                    tasks: None,
                    tz: tz_str,
                    source_agent: source_agent.clone(),
                },
                OutputKind::DumpResolve,
            )),
        },
        Commands::Ai { command } => match command {
            AiCommands::Status => Ok((IpcCommand::AiStatus, OutputKind::AiStatus)),
            AiCommands::Policy { policy } => match policy.as_deref() {
                None => Ok((IpcCommand::AiPolicyGet, OutputKind::AiPolicy)),
                Some(raw) => {
                    let parsed = faro_core::AiWritePolicy::parse(raw)
                        .map_err(|e| e.to_string())?;
                    Ok((IpcCommand::AiPolicySet { policy: parsed }, OutputKind::AiPolicy))
                }
            },
            AiCommands::Requests { command } => match command.as_ref() {
                None => Ok((
                    IpcCommand::AiRequestList {
                        kind: Some(faro_core::AiRequestKind::Request),
                        status: None,
                        limit: Some(50),
                    },
                    OutputKind::AiRequests,
                )),
                Some(AiRequestsCommands::Ls {
                    kind,
                    status,
                    limit,
                }) => {
                    let parsed_kind = kind
                        .as_deref()
                        .map(|s| faro_core::AiRequestKind::parse(s).map_err(|e| e.to_string()))
                        .transpose()?;
                    Ok((
                        IpcCommand::AiRequestList {
                            kind: parsed_kind.or(Some(faro_core::AiRequestKind::Request)),
                            status: status.clone(),
                            limit: Some(*limit),
                        },
                        OutputKind::AiRequests,
                    ))
                }
                Some(AiRequestsCommands::Add { text, kind, source }) => {
                    let parsed_kind = kind
                        .as_deref()
                        .map(|s| faro_core::AiRequestKind::parse(s).map_err(|e| e.to_string()))
                        .transpose()?;
                    Ok((
                        IpcCommand::AiRequestAdd {
                            text: text.clone(),
                            kind: parsed_kind,
                            source: Some(source.clone()),
                            context_json: None,
                        },
                        OutputKind::AiRequestItem,
                    ))
                }
                Some(AiRequestsCommands::Cancel { id }) => Ok((
                    IpcCommand::AiRequestCancel { id: id.clone() },
                    OutputKind::AiRequestItem,
                )),
            },
            AiCommands::Proposals { command } => match command.as_ref() {
                None => Ok((
                    IpcCommand::AiProposalList {
                        status: None,
                        limit: Some(50),
                    },
                    OutputKind::AiProposals,
                )),
                Some(AiProposalsCommands::Ls { status, limit }) => Ok((
                    IpcCommand::AiProposalList {
                        status: status.clone(),
                        limit: Some(*limit),
                    },
                    OutputKind::AiProposals,
                )),
            },
            AiCommands::Accept { id, all } => {
                if *all {
                    Ok((IpcCommand::AiProposalAcceptAll, OutputKind::AiAcceptAll))
                } else {
                    Ok((
                        IpcCommand::AiProposalAccept {
                            id: id.clone().unwrap_or_default(),
                        },
                        OutputKind::AiProposalItem,
                    ))
                }
            }
            AiCommands::Reject { id } => Ok((
                IpcCommand::AiProposalReject { id: id.clone() },
                OutputKind::AiProposalItem,
            )),
        },
    }
}

fn parse_diagnose_action(raw: &str) -> Result<DiagnoseAction, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "split_smaller" => Ok(DiagnoseAction::SplitSmaller),
        "move_waiting" => Ok(DiagnoseAction::MoveWaiting),
        "swap_2min" | "swap_two_min" => Ok(DiagnoseAction::SwapTwoMin),
        "send_to_cold" => Ok(DiagnoseAction::SendToCold),
        _ => Err(format!(
            "invalid diagnose --action '{raw}': expected split_smaller, move_waiting, swap_2min, or send_to_cold"
        )),
    }
}

fn normalize_settings_section_alias(raw: &str) -> &str {
    match raw.trim() {
        "local" => "local_appearance",
        "reminders" => "reminder_settings",
        other => other,
    }
}

fn opt_double_str(value: Option<&str>, clear: bool) -> Option<Option<String>> {
    if clear {
        Some(None)
    } else {
        value.map(|s| Some(s.to_string()))
    }
}

fn parse_bool_flag(raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(format!("invalid boolean '{raw}': expected true or false")),
    }
}

fn merge_json_map(
    dst: &mut serde_json::Map<String, serde_json::Value>,
    src: &serde_json::Map<String, serde_json::Value>,
) {
    for (k, v) in src {
        if let (Some(existing_obj), serde_json::Value::Object(src_obj)) =
            (dst.get_mut(k).and_then(serde_json::Value::as_object_mut), v)
        {
            merge_json_map(existing_obj, src_obj);
        } else {
            dst.insert(k.clone(), v.clone());
        }
    }
}

fn set_nested_value(
    root: &mut serde_json::Map<String, serde_json::Value>,
    section: &str,
    key: &str,
    val: serde_json::Value,
) -> Result<(), String> {
    let entry = root
        .entry(section.to_string())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    let obj = entry
        .as_object_mut()
        .ok_or_else(|| format!("settings section '{section}' must be a JSON object"))?;
    obj.insert(key.to_string(), val);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_settings_patch(
    patch_json: Option<&str>,
    file: Option<&std::path::Path>,
    color_mode: Option<&str>,
    calendar_mode: Option<&str>,
    animation_level: Option<&str>,
    sound_preset: Option<&str>,
    strong_sound_preset: Option<&str>,
    sound_volume: Option<f64>,
    win_toast: Option<&str>,
    win_popup: Option<&str>,
    autostart: Option<&str>,
) -> Result<serde_json::Value, String> {
    let mut patch = serde_json::Map::new();

    if let Some(path) = file {
        let raw = read_utf8_file(path, "settings patch")?;
        let val: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("invalid settings patch JSON file '{}': {e}", path.display()))?;
        let obj = val
            .as_object()
            .ok_or_else(|| "settings patch file must contain a JSON object".to_string())?;
        merge_json_map(&mut patch, obj);
    }

    if let Some(raw) = patch_json {
        let val: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("invalid settings patch JSON: {e}"))?;
        let obj = val
            .as_object()
            .ok_or_else(|| "settings patch --json must be a JSON object".to_string())?;
        merge_json_map(&mut patch, obj);
    }

    if let Some(v) = color_mode {
        set_nested_value(
            &mut patch,
            "theme",
            "color_mode",
            serde_json::json!(v.trim().to_ascii_lowercase()),
        )?;
    }
    if let Some(v) = calendar_mode {
        set_nested_value(
            &mut patch,
            "preferences",
            "desk_calendar_mode",
            serde_json::json!(v.trim().to_ascii_lowercase()),
        )?;
    }
    if let Some(v) = animation_level {
        set_nested_value(
            &mut patch,
            "preferences",
            "animation_level",
            serde_json::json!(v.trim().to_ascii_lowercase()),
        )?;
    }
    if let Some(v) = sound_preset {
        set_nested_value(
            &mut patch,
            "reminder_settings",
            "sound_preset",
            serde_json::json!(v.trim().to_ascii_lowercase()),
        )?;
    }
    if let Some(v) = strong_sound_preset {
        set_nested_value(
            &mut patch,
            "reminder_settings",
            "strong_sound_preset",
            serde_json::json!(v.trim().to_ascii_lowercase()),
        )?;
    }
    if let Some(v) = sound_volume {
        set_nested_value(
            &mut patch,
            "reminder_settings",
            "sound_volume",
            serde_json::json!(v),
        )?;
    }
    if let Some(v) = win_toast {
        let b = parse_bool_flag(v)?;
        set_nested_value(
            &mut patch,
            "reminder_settings",
            "windows_system_toast_enabled",
            serde_json::json!(b),
        )?;
    }
    if let Some(v) = win_popup {
        let b = parse_bool_flag(v)?;
        set_nested_value(
            &mut patch,
            "reminder_settings",
            "windows_popup_enabled",
            serde_json::json!(b),
        )?;
    }
    if let Some(v) = autostart {
        let b = parse_bool_flag(v)?;
        patch.insert("autostart".to_string(), serde_json::json!(b));
    }

    if patch.is_empty() {
        return Err(
            "settings set requires at least one of --json, --file, or a setting flag".into(),
        );
    }
    Ok(serde_json::Value::Object(patch))
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Faro CLI".to_string())
}

struct ParsedTemporal {
    date: Option<NaiveDate>,
    ms: Option<i64>,
}

fn today_in_tz(zone: Tz) -> NaiveDate {
    Utc::now().with_timezone(&zone).date_naive()
}

fn resolve_date(raw: &str, zone: Tz) -> Result<NaiveDate, String> {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "today" => Ok(today_in_tz(zone)),
        "tomorrow" => Ok(today_in_tz(zone) + Duration::days(1)),
        "yesterday" => Ok(today_in_tz(zone) - Duration::days(1)),
        _ => {
            if trimmed.len() != 10 {
                return Err(format!("invalid date '{trimmed}': expected YYYY-MM-DD"));
            }
            NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .map_err(|_| format!("invalid date '{trimmed}': expected YYYY-MM-DD"))
        }
    }
}

fn resolve_local_ms(date: NaiveDate, time: NaiveTime, zone: Tz) -> i64 {
    let naive = date.and_time(time);
    if let Some(dt) = zone.from_local_datetime(&naive).earliest() {
        return dt.timestamp_millis();
    }
    for mins in 1..=180 {
        let shifted = naive + Duration::minutes(mins);
        if let Some(dt) = zone.from_local_datetime(&shifted).earliest() {
            return dt.timestamp_millis();
        }
    }
    naive.and_utc().timestamp_millis()
}

fn parse_datetime_or_date(
    raw: &str,
    zone: Tz,
    anchor_date: Option<NaiveDate>,
) -> Result<ParsedTemporal, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("timestamp cannot be empty".into());
    }

    // Epoch milliseconds integer
    if let Ok(ms) = trimmed.parse::<i64>() {
        let dt = Utc
            .timestamp_millis_opt(ms)
            .single()
            .ok_or_else(|| format!("out-of-range epoch milliseconds: {ms}"))?;
        let local_date = dt.with_timezone(&zone).date_naive();
        return Ok(ParsedTemporal {
            date: Some(local_date),
            ms: Some(ms),
        });
    }

    // RFC3339 timestamp
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        let local_date = dt.with_timezone(&zone).date_naive();
        return Ok(ParsedTemporal {
            date: Some(local_date),
            ms: Some(dt.timestamp_millis()),
        });
    }

    // HH:MM relative to anchor_date (used for `--end 10:00`)
    if let Some(anchor) = anchor_date {
        if let Ok(time) = NaiveTime::parse_from_str(trimmed, "%H:%M") {
            return Ok(ParsedTemporal {
                date: Some(anchor),
                ms: Some(resolve_local_ms(anchor, time, zone)),
            });
        }
        if let Ok(time) = NaiveTime::parse_from_str(trimmed, "%H:%M:%S") {
            return Ok(ParsedTemporal {
                date: Some(anchor),
                ms: Some(resolve_local_ms(anchor, time, zone)),
            });
        }
    }

    // Local datetime formats resolved in `zone`
    for fmt in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            let ms = resolve_local_ms(naive.date(), naive.time(), zone);
            return Ok(ParsedTemporal {
                date: Some(naive.date()),
                ms: Some(ms),
            });
        }
    }

    // Date-only or relative keyword
    let date = resolve_date(trimmed, zone)?;
    Ok(ParsedTemporal {
        date: Some(date),
        ms: None,
    })
}

fn parse_work_hours(raw: &str) -> Result<(String, String), String> {
    let (start, end) = raw
        .trim()
        .split_once('-')
        .ok_or_else(|| format!("invalid --work-hours '{raw}': expected HH:MM-HH:MM"))?;
    let s = start.trim();
    let e = end.trim();
    NaiveTime::parse_from_str(s, "%H:%M")
        .map_err(|_| format!("invalid work start '{s}': expected HH:MM"))?;
    NaiveTime::parse_from_str(e, "%H:%M")
        .map_err(|_| format!("invalid work end '{e}': expected HH:MM"))?;
    Ok((s.to_string(), e.to_string()))
}

fn resolve_focus_range(
    range: &str,
    from: Option<&str>,
    to: Option<&str>,
    zone: Tz,
) -> Result<(i64, i64), String> {
    let midnight = NaiveTime::from_hms_opt(0, 0, 0).expect("valid midnight");
    if from.is_some() || to.is_some() {
        let from_date = match from {
            Some(raw) => resolve_date(raw, zone)?,
            None => today_in_tz(zone) - Duration::days(6),
        };
        let to_date = match to {
            Some(raw) => resolve_date(raw, zone)?,
            None => today_in_tz(zone),
        };
        if from_date > to_date {
            return Err(format!("focus stats from ({from_date}) cannot be after to ({to_date})"));
        }
        let next_day = to_date + Duration::days(1);
        return Ok((
            resolve_local_ms(from_date, midnight, zone),
            resolve_local_ms(next_day, midnight, zone),
        ));
    }

    let trimmed = range.trim().to_ascii_lowercase();
    let now_ms = Utc::now().timestamp_millis();
    if trimmed == "today" {
        let today = today_in_tz(zone);
        return Ok((
            resolve_local_ms(today, midnight, zone),
            resolve_local_ms(today + Duration::days(1), midnight, zone),
        ));
    }
    if let Some(num) = trimmed.strip_suffix('h') {
        let hours: i64 = num
            .parse()
            .map_err(|_| format!("invalid --range '{range}'"))?;
        if hours <= 0 {
            return Err("--range must be positive".into());
        }
        return Ok((now_ms - hours * 3_600_000, now_ms));
    }
    if let Some(num) = trimmed.strip_suffix('d') {
        let days: i64 = num
            .parse()
            .map_err(|_| format!("invalid --range '{range}'"))?;
        if days <= 0 {
            return Err("--range must be positive".into());
        }
        let today = today_in_tz(zone);
        let start = today - Duration::days(days - 1);
        return Ok((
            resolve_local_ms(start, midnight, zone),
            resolve_local_ms(today + Duration::days(1), midnight, zone),
        ));
    }
    if let Some(num) = trimmed.strip_suffix('w') {
        let weeks: i64 = num
            .parse()
            .map_err(|_| format!("invalid --range '{range}'"))?;
        if weeks <= 0 {
            return Err("--range must be positive".into());
        }
        let today = today_in_tz(zone);
        let start = today - Duration::days(weeks * 7 - 1);
        return Ok((
            resolve_local_ms(start, midnight, zone),
            resolve_local_ms(today + Duration::days(1), midnight, zone),
        ));
    }
    Err(format!(
        "invalid --range '{range}': expected today, <N>h, <N>d, or <N>w"
    ))
}

fn read_utf8_file(path: &std::path::Path, label: &str) -> Result<String, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("failed to read {label} file '{}': {e}", path.display()))?;
    String::from_utf8(bytes)
        .map_err(|e| format!("{label} file '{}' must be valid UTF-8: {e}", path.display()))
}

fn parse_restore_mode(raw: &str) -> Result<BackupRestoreMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "merge" => Ok(BackupRestoreMode::Merge),
        "replace" => Ok(BackupRestoreMode::Replace),
        _ => Err(format!(
            "invalid restore --mode '{raw}': expected merge or replace"
        )),
    }
}

fn parse_priority(raw: &str) -> Result<Priority, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "0" => Ok(Priority::None),
        "low" | "1" => Ok(Priority::Low),
        "medium" | "med" | "2" => Ok(Priority::Medium),
        "high" | "3" => Ok(Priority::High),
        _ => Err(format!(
            "invalid priority '{raw}': expected none, low, medium, or high"
        )),
    }
}

fn parse_reminder_mode(raw: &str) -> Result<ReminderMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "soft" => Ok(ReminderMode::Soft),
        "strong" => Ok(ReminderMode::Strong),
        "ongoing" => Ok(ReminderMode::Ongoing),
        _ => Err(format!(
            "invalid reminder mode '{raw}': expected soft, strong, or ongoing"
        )),
    }
}

fn parse_offset_minutes(raw: &str) -> Result<i64, String> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(n) = s.strip_suffix('m') {
        return n
            .parse::<i64>()
            .map_err(|_| format!("invalid reminder offset '{raw}'"));
    }
    if let Some(n) = s.strip_suffix('h') {
        return n
            .parse::<i64>()
            .map(|v| v * 60)
            .map_err(|_| format!("invalid reminder offset '{raw}'"));
    }
    if let Some(n) = s.strip_suffix('d') {
        return n
            .parse::<i64>()
            .map(|v| v * 1440)
            .map_err(|_| format!("invalid reminder offset '{raw}'"));
    }
    s.parse::<i64>()
        .map_err(|_| format!("invalid reminder offset '{raw}'"))
}

fn parse_reminders(raw_list: &[String]) -> Result<Vec<TaskReminderInput>, String> {
    let mut out = Vec::new();
    for entry in raw_list {
        for part in entry.split(',') {
            let token = part.trim();
            if token.is_empty() {
                continue;
            }
            if let Some((mode_str, time_str)) = token.split_once('@') {
                let mode = parse_reminder_mode(mode_str)?;
                let fixed = time_str.trim();
                NaiveTime::parse_from_str(fixed, "%H:%M")
                    .map_err(|_| format!("invalid reminder time '{fixed}': expected HH:MM"))?;
                out.push(TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: Some(fixed.to_string()),
                    mode,
                });
            } else if let Some((mode_str, offset_str)) = token.split_once(':') {
                let mode = parse_reminder_mode(mode_str)?;
                let offset_minutes = parse_offset_minutes(offset_str)?;
                out.push(TaskReminderInput {
                    offset_minutes: Some(offset_minutes),
                    fixed_time: None,
                    mode,
                });
            } else {
                let offset_minutes = parse_offset_minutes(token)?;
                out.push(TaskReminderInput {
                    offset_minutes: Some(offset_minutes),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                });
            }
        }
    }
    Ok(out)
}

fn parse_repeat(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        let rule = RecurrenceRule::from_json(trimmed).map_err(|e| e.to_string())?;
        return rule.to_json().map_err(|e| e.to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    let rule = if lower == "daily" {
        RecurrenceRule::Daily { interval: 1 }
    } else if lower == "cn_workday" {
        RecurrenceRule::CnWorkday
    } else if lower == "cn_holiday" {
        RecurrenceRule::CnHoliday
    } else if let Some(days_raw) = lower.strip_prefix("weekly:") {
        let weekdays: Vec<u8> = days_raw
            .split(',')
            .map(|s| {
                s.trim()
                    .parse::<u8>()
                    .map_err(|_| format!("invalid weekday '{s}' in --repeat '{raw}'"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        RecurrenceRule::Weekly {
            interval: 1,
            weekdays,
        }
    } else {
        return Err(format!(
            "invalid --repeat '{raw}': pass RecurrenceRule JSON or daily, weekly:1,3,5, cn_workday, cn_holiday"
        ));
    };
    rule.to_json().map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum BatchTimestamp {
    EpochMs(i64),
    Text(String),
}

impl BatchTimestamp {
    fn into_ms(self, zone: Tz) -> Result<i64, String> {
        match self {
            Self::EpochMs(ms) => Ok(ms),
            Self::Text(text) => parse_datetime_or_date(&text, zone, None)?
                .ms
                .ok_or_else(|| format!("batch timestamp '{text}' must include time of day")),
        }
    }
}

#[derive(Debug, Deserialize)]
struct CliBatchWrapper {
    #[serde(default)]
    summary: Option<String>,
    ops: Vec<CliBatchOp>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn validate_recurrence_json(raw: &str) -> Result<String, String> {
    RecurrenceRule::from_json(raw)
        .and_then(|rule| rule.to_json())
        .map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct CliUpdatePatch {
    #[serde(default)]
    title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    parent_task_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    list_id: Option<Option<String>>,
    #[serde(default)]
    notes_md: Option<String>,
    #[serde(default)]
    priority: Option<Priority>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    quadrant_override: Option<Option<Quadrant>>,
    #[serde(default)]
    is_all_day: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    start_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    end_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    start_at: Option<Option<BatchTimestamp>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    end_at: Option<Option<BatchTimestamp>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    timezone: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    recurrence_rule_json: Option<Option<String>>,
    #[serde(default)]
    sort_order: Option<i64>,
    #[serde(default)]
    resistance_level: Option<ResistanceLevel>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    micro_step_0: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    prep_draft_md: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    waiting_reason: Option<Option<String>>,
    #[serde(default)]
    tags: Option<Vec<String>>,
    #[serde(default)]
    reminders: Option<Vec<CliReminderInput>>,
}

impl CliUpdatePatch {
    fn into_update_input(self, zone: Tz) -> Result<UpdateTaskInput, String> {
        let start_at = match self.start_at {
            None => None,
            Some(None) => Some(None),
            Some(Some(ts)) => Some(Some(ts.into_ms(zone)?)),
        };
        let end_at = match self.end_at {
            None => None,
            Some(None) => Some(None),
            Some(Some(ts)) => Some(Some(ts.into_ms(zone)?)),
        };
        let recurrence_rule_json = match self.recurrence_rule_json {
            None => None,
            Some(None) => Some(None),
            Some(Some(raw)) => Some(Some(validate_recurrence_json(&raw)?)),
        };
        Ok(UpdateTaskInput {
            title: self.title,
            parent_task_id: self.parent_task_id,
            list_id: self.list_id,
            notes_md: self.notes_md,
            priority: self.priority,
            quadrant_override: self.quadrant_override,
            is_all_day: self.is_all_day,
            start_date: self.start_date,
            end_date: self.end_date,
            start_at,
            end_at,
            timezone: self.timezone,
            recurrence_rule_json,
            sort_order: self.sort_order,
            resistance_level: self.resistance_level,
            micro_step_0: self.micro_step_0,
            prep_draft_md: self.prep_draft_md,
            waiting_reason: self.waiting_reason,
            tags: self.tags,
            reminders: self.reminders.map(|items| {
                items
                    .into_iter()
                    .map(|r| TaskReminderInput {
                        offset_minutes: r.offset_minutes,
                        fixed_time: r.fixed_time,
                        mode: r.mode,
                    })
                    .collect()
            }),
            ..Default::default()
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum CliBatchOp {
    Add {
        title: String,
        #[serde(default)]
        parent_task_id: Option<String>,
        #[serde(default)]
        list_id: Option<String>,
        #[serde(default)]
        notes_md: String,
        #[serde(default)]
        priority: Priority,
        #[serde(default)]
        quadrant_override: Option<Quadrant>,
        #[serde(default)]
        is_all_day: bool,
        #[serde(default)]
        start_date: Option<String>,
        #[serde(default)]
        end_date: Option<String>,
        #[serde(default)]
        start_at: Option<BatchTimestamp>,
        #[serde(default)]
        end_at: Option<BatchTimestamp>,
        #[serde(default)]
        timezone: Option<String>,
        #[serde(default)]
        recurrence_rule_json: Option<String>,
        #[serde(default)]
        sort_order: i64,
        #[serde(default)]
        resistance_level: ResistanceLevel,
        #[serde(default)]
        micro_step_0: Option<String>,
        #[serde(default)]
        prep_draft_md: Option<String>,
        #[serde(default)]
        tags: Vec<String>,
        #[serde(default)]
        reminders: Vec<CliReminderInput>,
    },
    Update {
        id: String,
        patch: CliUpdatePatch,
    },
    Done {
        id: String,
        #[serde(default)]
        occurrence_key: Option<String>,
    },
    Reschedule {
        id: String,
        #[serde(default)]
        start_at: Option<BatchTimestamp>,
        #[serde(default)]
        end_at: Option<BatchTimestamp>,
        #[serde(default)]
        start_date: Option<String>,
    },
    Delete {
        id: String,
    },
}

#[derive(Debug, Deserialize)]
struct CliReminderInput {
    #[serde(default)]
    offset_minutes: Option<i64>,
    #[serde(default)]
    fixed_time: Option<String>,
    #[serde(default)]
    mode: ReminderMode,
}

impl CliBatchOp {
    fn into_batch_op(self, zone: Tz, tz_str: &str) -> Result<BatchOp, String> {
        match self {
            Self::Add {
                title,
                parent_task_id,
                list_id,
                notes_md,
                priority,
                quadrant_override,
                is_all_day,
                start_date,
                end_date,
                start_at,
                end_at,
                timezone,
                recurrence_rule_json,
                sort_order,
                resistance_level,
                micro_step_0,
                prep_draft_md,
                tags,
                reminders,
            } => {
                let start_at_ms = start_at.map(|ts| ts.into_ms(zone)).transpose()?;
                let end_at_ms = end_at.map(|ts| ts.into_ms(zone)).transpose()?;
                let recurrence_rule_json = recurrence_rule_json
                    .as_deref()
                    .map(validate_recurrence_json)
                    .transpose()?;
                Ok(BatchOp::Add(CreateTaskInput {
                    title,
                    parent_task_id,
                    list_id,
                    notes_md,
                    priority,
                    quadrant_override,
                    is_all_day,
                    start_date,
                    end_date,
                    start_at: start_at_ms,
                    end_at: end_at_ms,
                    timezone: timezone.or_else(|| Some(tz_str.to_string())),
                    recurrence_rule_json,
                    sort_order,
                    resistance_level,
                    micro_step_0,
                    prep_draft_md,
                    tags,
                    reminders: reminders
                        .into_iter()
                        .map(|r| TaskReminderInput {
                            offset_minutes: r.offset_minutes,
                            fixed_time: r.fixed_time,
                            mode: r.mode,
                        })
                        .collect(),
                    ..Default::default()
                }))
            }
            Self::Update { id, patch } => Ok(BatchOp::Update {
                id,
                patch: patch.into_update_input(zone)?,
            }),
            Self::Done { id, occurrence_key } => Ok(BatchOp::Done { id, occurrence_key }),
            Self::Reschedule {
                id,
                start_at,
                end_at,
                start_date,
            } => Ok(BatchOp::Reschedule {
                id,
                start_at: start_at.map(|ts| ts.into_ms(zone)).transpose()?,
                end_at: end_at.map(|ts| ts.into_ms(zone)).transpose()?,
                start_date,
            }),
            Self::Delete { id } => Ok(BatchOp::Delete { id }),
        }
    }
}

fn parse_batch_payload(raw: &str) -> Result<(Vec<CliBatchOp>, Option<String>), String> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err("batch payload cannot be empty".into());
    }
    if trimmed.starts_with('[') {
        let ops: Vec<CliBatchOp> =
            serde_json::from_str(trimmed).map_err(|e| format!("invalid batch JSON array: {e}"))?;
        Ok((ops, None))
    } else {
        let wrapper: CliBatchWrapper =
            serde_json::from_str(trimmed).map_err(|e| format!("invalid batch JSON object: {e}"))?;
        Ok((wrapper.ops, wrapper.summary))
    }
}
