use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai_hub::{AiHubRepo, AiRequestKind, AiWritePolicy};
use crate::db::FaroDb;
use crate::economy::{CreateWishInput, EconomyRepo};
use crate::error::{ConflictInfo, FaroError, Result};
use crate::io::{
    export_full_backup_json, import_full_backup_json, import_ics, import_ticktick_csv,
    preview_ics, preview_ticktick_csv, BackupRestoreMode,
};
use crate::mcp::{execute_tool_direct, McpHostOps, NoopMcpHostOps};
use crate::memory::MemoryRepo;
use crate::models::{
    CreateListInput, CreateTaskInput, DiagnoseAction, Priority, ResistanceLevel, Task, TaskFilter,
    TaskView, UpdateListInput, UpdateTaskInput,
};
use crate::planning::conflicts::{ms_to_local_date, parse_tz};
use crate::planning::{BatchOp, PlanningEngine};
use crate::recurrence::{parse_date_strict, HolidayCalendar};
use crate::repo::{
    CreateHabitInput, FocusRepo, HabitFrequency, HabitRepo, HabitSection, ListRepo, TaskRepo,
    UpdateHabitInput,
};
use crate::sync::{
    DeviceRegistry, LanClientConfigRepo, LanSyncClient, SyncEngine, VaultCrypto, VaultKey,
    WebDavConfigRepo, WebDavSyncAdapter,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliEnvelope<T> {
    pub ok: bool,
    pub data: Option<T>,
    pub conflicts: Vec<ConflictInfo>,
    pub warnings: Vec<String>,
    pub batch_id: Option<String>,
    pub error: Option<String>,
}

impl<T> CliEnvelope<T> {
    pub fn ok(data: T) -> Self {
        Self {
            ok: true,
            data: Some(data),
            conflicts: Vec::new(),
            warnings: Vec::new(),
            batch_id: None,
            error: None,
        }
    }

    pub fn ok_batch(
        data: T,
        conflicts: Vec<ConflictInfo>,
        warnings: Vec<String>,
        batch_id: Option<String>,
    ) -> Self {
        Self {
            ok: true,
            data: Some(data),
            conflicts,
            warnings,
            batch_id,
            error: None,
        }
    }

    pub fn err_conflict(conflicts: Vec<ConflictInfo>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            conflicts,
            warnings: Vec::new(),
            batch_id: None,
            error: Some(error.into()),
        }
    }

    pub fn err_msg(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            conflicts: Vec::new(),
            warnings: Vec::new(),
            batch_id: None,
            error: Some(error.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcCommand {
    Agenda {
        from: String,
        to: String,
        tz: String,
    },
    List {
        view: Option<String>,
        date: Option<String>,
        list: Option<String>,
        tag: Option<String>,
        priority: Option<Priority>,
        include_done: bool,
        include_deleted: bool,
        tz: String,
    },
    Show {
        id: String,
    },
    Tags,
    FreeSlots {
        from: String,
        to: String,
        work_start: String,
        work_end: String,
        min_minutes: u32,
        tz: String,
    },
    HabitsStatus {
        date: String,
        tz: String,
    },
    FocusStats {
        from_ms: i64,
        to_ms: i64,
    },
    Add {
        input: CreateTaskInput,
        list_name: Option<String>,
        dry_run: bool,
        strict: bool,
        tz: String,
    },
    Update {
        id: String,
        patch: UpdateTaskInput,
        list_name: Option<String>,
        dry_run: bool,
        strict: bool,
        tz: String,
    },
    Done {
        id: String,
        occurrence_key: Option<String>,
        dry_run: bool,
        strict: bool,
        tz: String,
    },
    Reschedule {
        id: String,
        start_at: Option<i64>,
        end_at: Option<i64>,
        start_date: Option<String>,
        dry_run: bool,
        strict: bool,
        tz: String,
    },
    Delete {
        id: String,
        dry_run: bool,
        strict: bool,
        tz: String,
    },
    Batch {
        ops: Vec<BatchOp>,
        summary: String,
        dry_run: bool,
        strict: bool,
        tz: String,
    },
    Undo {
        batch_id: Option<String>,
    },
    History {
        limit: u32,
    },
    BackupExport,
    BackupRestore {
        raw_json: String,
        mode: BackupRestoreMode,
    },
    ImportTicktick {
        raw_csv: String,
        dry_run: bool,
        skip_duplicates: bool,
    },
    ImportIcs {
        raw_ics: String,
        list_name: Option<String>,
        dry_run: bool,
        skip_duplicates: bool,
    },
    SyncStatus,
    SyncRecoveryCodeExport,
    SyncRecoveryCodeImport {
        code: String,
    },
    SyncDevicesList {
        include_revoked: bool,
    },
    SyncDeviceRevoke {
        device_id: String,
    },
    SyncLanPair {
        host: String,
        code_6: String,
        secret: Option<String>,
        device_name: String,
        platform: String,
    },
    SyncLanSync {
        host: Option<String>,
    },
    SyncWebDavConfig {
        enabled: Option<bool>,
        base_url: Option<String>,
        username: Option<String>,
        password: Option<String>,
        clear_password: bool,
        remote_root: Option<String>,
        auto_sync_interval_sec: Option<u64>,
    },
    SyncWebDavTest,
    SyncNow,
    AgentBrief {
        date: Option<String>,
        tz: String,
    },
    TaskAttachPrep {
        id: String,
        micro_step_0: Option<String>,
        prep_draft_md: Option<String>,
        resistance_level: Option<ResistanceLevel>,
        #[serde(default)]
        source_agent: Option<String>,
        #[serde(default)]
        tz: Option<String>,
    },
    TaskDiagnose {
        id: String,
        action: DiagnoseAction,
        detail: Option<String>,
    },
    EconomySummary {
        date: Option<String>,
        tz: String,
    },
    WishList {
        include_archived: bool,
    },
    WishCreate {
        input: CreateWishInput,
    },
    WishRedeem {
        id: String,
    },
    MemoryList {
        include_muted: bool,
    },
    MemoryUpsert {
        topic: String,
        summary: String,
        source_agent: String,
    },
    DumpAdd {
        raw_text: String,
        source: String,
    },
    DumpList {
        include_resolved: bool,
    },
    DumpResolve {
        id: String,
        tasks: Option<Vec<CreateTaskInput>>,
        tz: String,
        #[serde(default)]
        source_agent: Option<String>,
    },
    SettingsGet {
        sections: Option<Vec<String>>,
    },
    SettingsUpdate {
        patch: Value,
    },
    SettingsReset {
        section: String,
    },
    ListsList,
    ListCreate {
        name: String,
        color: Option<String>,
        icon: Option<String>,
        folder_id: Option<String>,
    },
    ListUpdate {
        id: String,
        name: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::models::deserialize_double_option"
        )]
        color: Option<Option<String>>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::models::deserialize_double_option"
        )]
        icon: Option<Option<String>>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::models::deserialize_double_option"
        )]
        folder_id: Option<Option<String>>,
    },
    ListDelete {
        id: String,
    },
    HabitsList {
        date: Option<String>,
        include_archived: bool,
        tz: String,
    },
    HabitCreate {
        name: String,
        frequency: String,
        target_count: u32,
        section: String,
        reminder_time: Option<String>,
        color: Option<String>,
        icon: Option<String>,
    },
    HabitUpdate {
        id: String,
        name: Option<String>,
        frequency: Option<String>,
        target_count: Option<u32>,
        section: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::models::deserialize_double_option"
        )]
        reminder_time: Option<Option<String>>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::models::deserialize_double_option"
        )]
        color: Option<Option<String>>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::models::deserialize_double_option"
        )]
        icon: Option<Option<String>>,
        is_archived: Option<bool>,
    },
    HabitArchive {
        id: String,
        archived: bool,
    },
    HabitCheckin {
        id: String,
        date: String,
        delta: i32,
        tz: String,
    },
    TaskRestore {
        id: String,
    },
    AiStatus,
    AiPolicyGet,
    AiPolicySet {
        policy: AiWritePolicy,
    },
    AiRequestList {
        kind: Option<AiRequestKind>,
        status: Option<String>,
        limit: Option<usize>,
    },
    AiRequestAdd {
        text: String,
        kind: Option<AiRequestKind>,
        source: Option<String>,
        context_json: Option<Value>,
    },
    AiRequestCancel {
        id: String,
    },
    AiProposalList {
        status: Option<String>,
        limit: Option<usize>,
    },
    AiProposalAccept {
        id: String,
    },
    AiProposalAcceptAll,
    AiProposalReject {
        id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcExecRequest {
    pub command: IpcCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcExecOutcome {
    pub envelope: CliEnvelope<Value>,
    pub mutated: bool,
    pub exit_code: i32,
}

impl IpcExecOutcome {
    fn from_error(err: FaroError) -> Self {
        let exit_code = error_exit_code(&err);
        let msg = format_error_message(&err);
        let envelope = match err {
            FaroError::Conflict(conflicts) => CliEnvelope::err_conflict(conflicts, msg),
            _ => CliEnvelope::err_msg(msg),
        };
        Self {
            envelope,
            mutated: false,
            exit_code,
        }
    }
}

fn error_exit_code(err: &FaroError) -> i32 {
    match err {
        FaroError::Conflict(_)
        | FaroError::Validation(_)
        | FaroError::NotFound(_)
        | FaroError::AlreadyUndone(_)
        | FaroError::Unauthorized(_) => 2,
        FaroError::Sync(_) | FaroError::Db(_) | FaroError::Io(_) => 1,
    }
}

fn format_error_message(err: &FaroError) -> String {
    match err {
        FaroError::Conflict(_) => "schedule conflict detected".into(),
        FaroError::Validation(msg) | FaroError::NotFound(msg) => msg.clone(),
        FaroError::AlreadyUndone(id) => format!("already undone: {id}"),
        FaroError::Sync(msg) => format!("sync error: {msg}"),
        FaroError::Unauthorized(msg) => format!("unauthorized: {msg}"),
        FaroError::Db(e) => format!("database error: {e}"),
        FaroError::Io(e) => format!("io error: {e}"),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IpcExecSignals {
    pub data_changed: bool,
    pub sync_changed: bool,
    pub appearance_changed: bool,
    pub reminders_changed: bool,
}

pub fn execute_ipc_command(db: &FaroDb, cal: &HolidayCalendar, cmd: IpcCommand) -> IpcExecOutcome {
    execute_ipc_command_with_signals(db, cal, cmd, &NoopMcpHostOps).0
}

pub fn execute_ipc_command_with_host(
    db: &FaroDb,
    cal: &HolidayCalendar,
    cmd: IpcCommand,
    host: &dyn McpHostOps,
) -> IpcExecOutcome {
    execute_ipc_command_with_signals(db, cal, cmd, host).0
}

pub fn execute_ipc_command_with_signals(
    db: &FaroDb,
    cal: &HolidayCalendar,
    cmd: IpcCommand,
    host: &dyn McpHostOps,
) -> (IpcExecOutcome, IpcExecSignals) {
    enum CmdSignalKind {
        DeviceLocalOnly,
        AiProposalAccept,
        AiProposalAcceptAll,
        SettingsUpdate {
            sync: bool,
            appearance: bool,
            reminders: bool,
        },
        SettingsReset {
            sync: bool,
            appearance: bool,
            reminders: bool,
        },
        UndoOrRestore,
        Reminders,
        DefaultSynced,
    }

    let kind = match &cmd {
        IpcCommand::AiPolicySet { .. }
        | IpcCommand::AiRequestCancel { .. }
        | IpcCommand::AiProposalReject { .. } => CmdSignalKind::DeviceLocalOnly,
        IpcCommand::AiRequestAdd { kind, .. } => {
            if *kind == Some(AiRequestKind::Dump) {
                CmdSignalKind::DefaultSynced
            } else {
                CmdSignalKind::DeviceLocalOnly
            }
        }
        IpcCommand::AiProposalAccept { .. } => CmdSignalKind::AiProposalAccept,
        IpcCommand::AiProposalAcceptAll => CmdSignalKind::AiProposalAcceptAll,
        IpcCommand::SettingsUpdate { patch } => {
            let obj = patch.as_object();
            let has_theme = obj.is_some_and(|m| m.contains_key("theme"));
            let has_local = obj.is_some_and(|m| m.contains_key("local_appearance"));
            let has_prefs = obj.is_some_and(|m| m.contains_key("preferences"));
            let has_rem = obj.is_some_and(|m| m.contains_key("reminder_settings"));
            CmdSignalKind::SettingsUpdate {
                sync: has_theme || has_prefs,
                appearance: has_theme || has_local,
                reminders: has_prefs || has_rem,
            }
        }
        IpcCommand::SettingsReset { section } => {
            let s = section.trim();
            CmdSignalKind::SettingsReset {
                sync: matches!(s, "theme" | "preferences" | "all"),
                appearance: matches!(s, "theme" | "local_appearance" | "all"),
                reminders: matches!(s, "preferences" | "reminder_settings" | "all"),
            }
        }
        IpcCommand::Undo { .. } | IpcCommand::BackupRestore { .. } => CmdSignalKind::UndoOrRestore,
        IpcCommand::Add { .. }
        | IpcCommand::Update { .. }
        | IpcCommand::Done { .. }
        | IpcCommand::Reschedule { .. }
        | IpcCommand::Delete { .. }
        | IpcCommand::Batch { .. }
        | IpcCommand::ImportTicktick { .. }
        | IpcCommand::ImportIcs { .. }
        | IpcCommand::TaskAttachPrep { .. }
        | IpcCommand::TaskDiagnose { .. }
        | IpcCommand::TaskRestore { .. }
        | IpcCommand::DumpResolve { .. }
        | IpcCommand::HabitCreate { .. }
        | IpcCommand::HabitUpdate { .. }
        | IpcCommand::HabitArchive { .. } => CmdSignalKind::Reminders,
        _ => CmdSignalKind::DefaultSynced,
    };

    let outcome = match execute_inner(db, cal, cmd, host) {
        Ok(outcome) => outcome,
        Err(err) => IpcExecOutcome::from_error(err),
    };

    if !outcome.mutated {
        return (outcome, IpcExecSignals::default());
    }

    let signals = match kind {
        CmdSignalKind::DeviceLocalOnly => IpcExecSignals {
            data_changed: true,
            sync_changed: false,
            appearance_changed: false,
            reminders_changed: false,
        },
        CmdSignalKind::AiProposalAccept => {
            let parsed = outcome
                .envelope
                .data
                .as_ref()
                .and_then(|v| serde_json::from_value::<crate::ai_hub::AiProposalAcceptOutcome>(v.clone()).ok());
            match parsed {
                Some(res) if res.applied => IpcExecSignals {
                    data_changed: true,
                    sync_changed: res.sync_changed,
                    appearance_changed: res.appearance_changed,
                    reminders_changed: res.reminders_changed,
                },
                _ => IpcExecSignals {
                    data_changed: true,
                    sync_changed: false,
                    appearance_changed: false,
                    reminders_changed: false,
                },
            }
        }
        CmdSignalKind::AiProposalAcceptAll => {
            let parsed = outcome
                .envelope
                .data
                .as_ref()
                .and_then(|v| serde_json::from_value::<crate::ai_hub::AiAcceptAllOutcome>(v.clone()).ok());
            match parsed {
                Some(res) => IpcExecSignals {
                    data_changed: !res.outcomes.is_empty(),
                    sync_changed: res.outcomes.iter().any(|o| o.applied && o.sync_changed),
                    appearance_changed: res.outcomes.iter().any(|o| o.applied && o.appearance_changed),
                    reminders_changed: res.outcomes.iter().any(|o| o.applied && o.reminders_changed),
                },
                None => IpcExecSignals {
                    data_changed: true,
                    sync_changed: false,
                    appearance_changed: false,
                    reminders_changed: false,
                },
            }
        }
        CmdSignalKind::SettingsUpdate {
            sync,
            appearance,
            reminders,
        }
        | CmdSignalKind::SettingsReset {
            sync,
            appearance,
            reminders,
        } => IpcExecSignals {
            data_changed: true,
            sync_changed: sync,
            appearance_changed: appearance,
            reminders_changed: reminders,
        },
        CmdSignalKind::UndoOrRestore => IpcExecSignals {
            data_changed: true,
            sync_changed: true,
            appearance_changed: true,
            reminders_changed: true,
        },
        CmdSignalKind::Reminders => IpcExecSignals {
            data_changed: true,
            sync_changed: true,
            appearance_changed: false,
            reminders_changed: true,
        },
        CmdSignalKind::DefaultSynced => IpcExecSignals {
            data_changed: true,
            sync_changed: true,
            appearance_changed: false,
            reminders_changed: false,
        },
    };

    (outcome, signals)
}

fn execute_inner(
    db: &FaroDb,
    cal: &HolidayCalendar,
    cmd: IpcCommand,
    host: &dyn McpHostOps,
) -> Result<IpcExecOutcome> {
    match cmd {
        IpcCommand::Agenda { from, to, tz } => {
            let zone = parse_tz(&tz)?;
            let from_date = resolve_relative_date("from", &from, zone)?;
            let to_date = resolve_relative_date("to", &to, zone)?;
            let data = PlanningEngine::calendar_range(db, from_date, to_date, &tz, cal)?;
            let tasks: HashMap<String, Task> = TaskRepo::list(
                db,
                TaskFilter {
                    include_done: true,
                    include_deleted: false,
                    ..Default::default()
                },
            )?
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();

            let enrich = |items: Vec<crate::recurrence::ProjectedOccurrence>| -> Vec<Value> {
                items
                    .into_iter()
                    .map(|occ| {
                        let task = tasks.get(&occ.task_id);
                        json!({
                            "task_id": occ.task_id,
                            "title": task.map(|t| t.title.as_str()).unwrap_or(""),
                            "priority": task.map(|t| t.priority),
                            "list_id": task.and_then(|t| t.list_id.as_deref()),
                            "tags": task.map(|t| t.tags.as_slice()).unwrap_or(&[]),
                            "is_all_day": task.map(|t| t.is_all_day).unwrap_or(false),
                            "occurrence_key": occ.occurrence_key,
                            "start_date": occ.start_date.format("%Y-%m-%d").to_string(),
                            "start_at": occ.start_at,
                            "end_at": occ.end_at,
                            "start_at_local": occ.start_at.map(|ms| format_ms_local(ms, zone)),
                            "end_at_local": occ.end_at.map(|ms| format_ms_local(ms, zone)),
                            "status": occ.status,
                            "is_virtual": occ.is_virtual,
                        })
                    })
                    .collect()
            };

            let payload = json!({
                "from": from_date.format("%Y-%m-%d").to_string(),
                "to": to_date.format("%Y-%m-%d").to_string(),
                "tz": tz,
                "scheduled_items": enrich(data.scheduled_items),
                "all_day_items": enrich(data.all_day_items),
                "focus_sessions": data.focus_sessions,
                "habit_strips": data.habit_strips,
            });
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(payload),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::List {
            view,
            date,
            list,
            tag,
            priority,
            include_done,
            include_deleted,
            tz,
        } => {
            let zone = parse_tz(&tz)?;
            let task_view = match (view.as_deref(), date.as_deref()) {
                (None, None) => None,
                (None, Some(raw)) => {
                    let resolved = resolve_relative_date("date", raw, zone)?;
                    Some(TaskView::Today {
                        date: resolved.format("%Y-%m-%d").to_string(),
                    })
                }
                (Some("inbox"), None) => Some(TaskView::Inbox),
                (Some("today"), opt_raw) => {
                    let resolved = match opt_raw {
                        Some(raw) => resolve_relative_date("date", raw, zone)?,
                        None => today_in_tz(zone),
                    };
                    Some(TaskView::Today {
                        date: resolved.format("%Y-%m-%d").to_string(),
                    })
                }
                (Some("next7"), opt_raw) => {
                    let resolved = match opt_raw {
                        Some(raw) => resolve_relative_date("date", raw, zone)?,
                        None => today_in_tz(zone),
                    };
                    Some(TaskView::Next7Days {
                        from_date: resolved.format("%Y-%m-%d").to_string(),
                    })
                }
                (Some("completed"), None) => Some(TaskView::Completed),
                (Some("trash"), None) => Some(TaskView::Trash),
                (Some(v @ ("inbox" | "completed" | "trash")), Some(_)) => {
                    return Err(FaroError::Validation(format!(
                        "--date cannot be combined with view '{v}'"
                    )));
                }
                (Some(other), _) => {
                    return Err(FaroError::Validation(format!("invalid list view: '{other}'")));
                }
            };
            let list_id = match list.as_deref() {
                Some(raw) => Some(resolve_list_id(db, raw)?),
                None => None,
            };
            let filter = TaskFilter {
                view: task_view,
                list_id,
                tag,
                priority,
                parent_task_id: None,
                include_done,
                include_deleted,
                timezone: Some(tz),
            };
            let tasks = TaskRepo::list(db, filter)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(tasks)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::Show { id } => {
            let task = TaskRepo::get(db, &id)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(task)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::Tags => {
            let tags = TaskRepo::list_tags(db)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(tags)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::FreeSlots {
            from,
            to,
            work_start,
            work_end,
            min_minutes,
            tz,
        } => {
            let zone = parse_tz(&tz)?;
            let from_date = resolve_relative_date("from", &from, zone)?;
            let to_date = resolve_relative_date("to", &to, zone)?;
            let slots = PlanningEngine::find_free_slots(
                db,
                from_date,
                to_date,
                &work_start,
                &work_end,
                min_minutes,
                &tz,
                cal,
            )?;
            let enriched: Vec<Value> = slots
                .into_iter()
                .map(|slot| {
                    json!({
                        "start_at": slot.start_at,
                        "end_at": slot.end_at,
                        "duration_minutes": slot.duration_minutes,
                        "start_at_local": format_ms_local(slot.start_at, zone),
                        "end_at_local": format_ms_local(slot.end_at, zone),
                    })
                })
                .collect();
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(Value::Array(enriched)),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::HabitsStatus { date, tz } => {
            let zone = parse_tz(&tz)?;
            let resolved = resolve_relative_date("date", &date, zone)?;
            let date_str = resolved.format("%Y-%m-%d").to_string();
            let items = HabitRepo::status_for_date(db, &date_str)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(items)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::FocusStats { from_ms, to_ms } => {
            let stats = FocusRepo::stats(db, from_ms, to_ms)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(stats)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::Add {
            mut input,
            list_name,
            dry_run,
            strict,
            tz,
        } => {
            if input.list_id.is_none() {
                if let Some(name) = list_name.as_deref() {
                    input.list_id = Some(resolve_list_id(db, name)?);
                }
            }
            if input.timezone.is_none() {
                input.timezone = Some(tz.clone());
            }
            let summary = format!("add: {}", input.title.trim());
            let res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Add(input)],
                "cli",
                &summary,
                dry_run,
                strict,
                &tz,
                cal,
            )?;
            let id = res.applied_ids.first().cloned().unwrap_or_default();
            let task = if !dry_run && !id.is_empty() {
                Some(TaskRepo::get(db, &id)?)
            } else {
                None
            };
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    json!({ "id": id, "dry_run": dry_run, "task": task }),
                    res.conflicts,
                    res.warnings,
                    res.batch_id,
                ),
                mutated: !dry_run,
                exit_code: 0,
            })
        }
        IpcCommand::Update {
            id,
            mut patch,
            list_name,
            dry_run,
            strict,
            tz,
        } => {
            if let Some(name) = list_name.as_deref() {
                patch.list_id = Some(Some(resolve_list_id(db, name)?));
            }
            let summary = format!("update: {id}");
            let res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Update {
                    id: id.clone(),
                    patch,
                }],
                "cli",
                &summary,
                dry_run,
                strict,
                &tz,
                cal,
            )?;
            let task = if !dry_run {
                Some(TaskRepo::get(db, &id)?)
            } else {
                None
            };
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    json!({ "id": id, "dry_run": dry_run, "task": task }),
                    res.conflicts,
                    res.warnings,
                    res.batch_id,
                ),
                mutated: !dry_run,
                exit_code: 0,
            })
        }
        IpcCommand::Done {
            id,
            occurrence_key,
            dry_run,
            strict,
            tz,
        } => {
            let summary = format!("done: {id}");
            let res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Done {
                    id: id.clone(),
                    occurrence_key,
                }],
                "cli",
                &summary,
                dry_run,
                strict,
                &tz,
                cal,
            )?;
            let task = if !dry_run {
                Some(TaskRepo::get(db, &id)?)
            } else {
                None
            };
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    json!({ "id": id, "dry_run": dry_run, "task": task }),
                    res.conflicts,
                    res.warnings,
                    res.batch_id,
                ),
                mutated: !dry_run,
                exit_code: 0,
            })
        }
        IpcCommand::Reschedule {
            id,
            start_at,
            end_at,
            start_date,
            dry_run,
            strict,
            tz,
        } => {
            let summary = format!("reschedule: {id}");
            let res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Reschedule {
                    id: id.clone(),
                    start_at,
                    end_at,
                    start_date,
                }],
                "cli",
                &summary,
                dry_run,
                strict,
                &tz,
                cal,
            )?;
            let task = if !dry_run {
                Some(TaskRepo::get(db, &id)?)
            } else {
                None
            };
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    json!({ "id": id, "dry_run": dry_run, "task": task }),
                    res.conflicts,
                    res.warnings,
                    res.batch_id,
                ),
                mutated: !dry_run,
                exit_code: 0,
            })
        }
        IpcCommand::Delete {
            id,
            dry_run,
            strict,
            tz,
        } => {
            let summary = format!("delete: {id}");
            let res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Delete { id: id.clone() }],
                "cli",
                &summary,
                dry_run,
                strict,
                &tz,
                cal,
            )?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    json!({ "id": id, "dry_run": dry_run, "deleted": !dry_run }),
                    res.conflicts,
                    res.warnings,
                    res.batch_id,
                ),
                mutated: !dry_run,
                exit_code: 0,
            })
        }
        IpcCommand::Batch {
            ops,
            summary,
            dry_run,
            strict,
            tz,
        } => {
            let op_count = ops.len();
            let res =
                PlanningEngine::execute_batch(db, ops, "cli", &summary, dry_run, strict, &tz, cal)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    json!({
                        "applied_ids": res.applied_ids,
                        "dry_run": res.dry_run,
                        "op_count": op_count,
                    }),
                    res.conflicts,
                    res.warnings,
                    res.batch_id,
                ),
                mutated: !dry_run,
                exit_code: 0,
            })
        }
        IpcCommand::Undo { batch_id } => {
            let summary = PlanningEngine::undo_batch(db, batch_id.as_deref())?;
            let id = summary.batch_id.clone();
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    to_json_value(summary)?,
                    Vec::new(),
                    Vec::new(),
                    Some(id),
                ),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::History { limit } => {
            let entries = PlanningEngine::list_undo_history(db, limit)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(entries)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::BackupExport => {
            let exported = export_full_backup_json(db)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({ "json": exported })),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::BackupRestore { raw_json, mode } => {
            let summary = import_full_backup_json(db, &raw_json, mode)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(summary)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::ImportTicktick {
            raw_csv,
            dry_run,
            skip_duplicates,
        } => {
            if dry_run {
                let preview = preview_ticktick_csv(db, &raw_csv)?;
                let warnings = preview.warnings.clone();
                Ok(IpcExecOutcome {
                    envelope: CliEnvelope::ok_batch(
                        to_json_value(preview)?,
                        Vec::new(),
                        warnings,
                        None,
                    ),
                    mutated: false,
                    exit_code: 0,
                })
            } else {
                let res = import_ticktick_csv(db, &raw_csv, skip_duplicates)?;
                let warnings = res.warnings.clone();
                let mutated = res.imported_tasks > 0 || res.imported_lists > 0;
                Ok(IpcExecOutcome {
                    envelope: CliEnvelope::ok_batch(
                        to_json_value(res)?,
                        Vec::new(),
                        warnings,
                        None,
                    ),
                    mutated,
                    exit_code: 0,
                })
            }
        }
        IpcCommand::ImportIcs {
            raw_ics,
            list_name,
            dry_run,
            skip_duplicates,
        } => {
            let target_list_id = match list_name.as_deref() {
                Some(name) => Some(resolve_list_id(db, name)?),
                None => None,
            };
            if dry_run {
                let preview = preview_ics(db, &raw_ics, target_list_id.as_deref())?;
                let warnings = preview.warnings.clone();
                Ok(IpcExecOutcome {
                    envelope: CliEnvelope::ok_batch(
                        to_json_value(preview)?,
                        Vec::new(),
                        warnings,
                        None,
                    ),
                    mutated: false,
                    exit_code: 0,
                })
            } else {
                let res = import_ics(db, &raw_ics, target_list_id.as_deref(), skip_duplicates)?;
                let warnings = res.warnings.clone();
                let mutated = res.imported_tasks > 0 || res.imported_lists > 0;
                Ok(IpcExecOutcome {
                    envelope: CliEnvelope::ok_batch(
                        to_json_value(res)?,
                        Vec::new(),
                        warnings,
                        None,
                    ),
                    mutated,
                    exit_code: 0,
                })
            }
        }
        IpcCommand::SyncStatus => {
            let vault_key = VaultCrypto::ensure_vault_key(db)?;
            let latest_seq = SyncEngine::latest_seq(db)?;
            let paired_devices_count = DeviceRegistry::list_devices(db, false)?.len();
            let lan_client = match LanClientConfigRepo::load(db)? {
                Some(cfg) => json!({
                    "paired": true,
                    "host_device_id": cfg.host_device_id,
                    "host_addr": cfg.host_addr,
                }),
                None => json!({ "paired": false }),
            };
            let webdav = WebDavConfigRepo::load_public(db)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "device_id": db.device_id(),
                    "vault_fingerprint": vault_key.fingerprint(),
                    "latest_seq": latest_seq,
                    "paired_devices_count": paired_devices_count,
                    "lan_client": lan_client,
                    "webdav": webdav,
                })),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::SyncRecoveryCodeExport => {
            let vault_key = VaultCrypto::ensure_vault_key(db)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "recovery_code": vault_key.to_recovery_code(),
                    "vault_fingerprint": vault_key.fingerprint(),
                })),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::SyncRecoveryCodeImport { code } => {
            let key = VaultKey::from_recovery_code(&code)?;
            VaultCrypto::set_vault_key(db, &key)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "imported": true,
                    "vault_fingerprint": key.fingerprint(),
                })),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::SyncDevicesList { include_revoked } => {
            let devices = DeviceRegistry::list_devices(db, include_revoked)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(devices)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::SyncDeviceRevoke { device_id } => {
            let trimmed = device_id.trim();
            if trimmed.is_empty() {
                return Err(FaroError::Validation("device_id cannot be empty".into()));
            }
            let revoked = DeviceRegistry::revoke_device(db, trimmed)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "device_id": trimmed,
                    "revoked": revoked,
                })),
                mutated: revoked,
                exit_code: 0,
            })
        }
        IpcCommand::SyncLanPair {
            host,
            code_6,
            secret,
            device_name,
            platform,
        } => {
            let cleaned_secret = secret
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let paired = LanSyncClient::pair_with_host(
                db,
                &host,
                &code_6,
                cleaned_secret,
                &device_name,
                &platform,
            )?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "host_device_id": paired.host_device_id,
                    "host_addr": paired.host_addr,
                    "vault_fingerprint": paired.vault_fingerprint,
                })),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::SyncLanSync { host } => {
            let cfg = LanClientConfigRepo::load(db)?.ok_or_else(|| {
                FaroError::Validation(
                    "LAN sync is not paired yet (run `faro sync lan pair --host <HOST:PORT> --code <6DIGIT>` first)"
                        .into(),
                )
            })?;
            let target_host = match host.as_deref() {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err(FaroError::Validation("--host cannot be empty".into()));
                    }
                    trimmed
                }
                None => cfg.host_addr.as_str(),
            };
            let summary = LanSyncClient::sync_once(db, target_host, &cfg.device_token)?;
            let mutated = summary.applied_ops > 0;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(summary)?),
                mutated,
                exit_code: 0,
            })
        }
        IpcCommand::SyncWebDavConfig {
            enabled,
            base_url,
            username,
            password,
            clear_password,
            remote_root,
            auto_sync_interval_sec,
        } => {
            if clear_password && password.is_some() {
                return Err(FaroError::Validation(
                    "cannot pass both password and clear_password".into(),
                ));
            }
            let mut cfg = WebDavConfigRepo::load(db)?;
            if let Some(en) = enabled {
                cfg.enabled = en;
            }
            if let Some(url) = base_url {
                cfg.base_url = url;
            }
            if let Some(user) = username {
                cfg.username = user;
            }
            if clear_password {
                cfg.password.clear();
            } else if let Some(pw) = password {
                cfg.password = pw;
            }
            if let Some(root) = remote_root {
                cfg.remote_root = root;
            }
            if let Some(interval) = auto_sync_interval_sec {
                cfg.auto_sync_interval_sec = interval;
            }
            let public = WebDavConfigRepo::save(db, &cfg)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(public)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::SyncWebDavTest => {
            let cfg = WebDavConfigRepo::load(db)?;
            WebDavSyncAdapter::test_connection(&cfg)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "connected": true,
                    "base_url": cfg.base_url,
                    "remote_root": cfg.remote_root,
                })),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::SyncNow => {
            let lan_cfg = LanClientConfigRepo::load(db)?;
            let webdav_cfg = WebDavConfigRepo::load(db)?;
            let webdav_enabled = webdav_cfg.enabled;
            if lan_cfg.is_none() && !webdav_enabled {
                return Err(FaroError::Validation(
                    "no sync target configured (pair a LAN host or enable WebDAV first)".into(),
                ));
            }
            let mut lan_summary = None;
            let mut webdav_summary = None;
            let mut errors: Vec<(String, i32)> = Vec::new();

            if let Some(cfg) = lan_cfg {
                match LanSyncClient::sync_once(db, &cfg.host_addr, &cfg.device_token) {
                    Ok(summary) => lan_summary = Some(summary),
                    Err(err) => {
                        let code = error_exit_code(&err);
                        errors.push((format!("lan: {}", format_error_message(&err)), code));
                    }
                }
            }
            if webdav_enabled {
                match WebDavSyncAdapter::sync_now(db, &webdav_cfg) {
                    Ok(summary) => webdav_summary = Some(summary),
                    Err(err) => {
                        let code = error_exit_code(&err);
                        errors.push((format!("webdav: {}", format_error_message(&err)), code));
                    }
                }
            }

            let lan_applied = lan_summary.as_ref().map(|s| s.applied_ops).unwrap_or(0);
            let webdav_applied = webdav_summary.as_ref().map(|s| s.applied_ops).unwrap_or(0);
            let mutated = (lan_applied + webdav_applied) > 0;
            let data = json!({
                "lan": lan_summary,
                "webdav": webdav_summary,
            });

            if errors.is_empty() {
                Ok(IpcExecOutcome {
                    envelope: CliEnvelope::ok(data),
                    mutated,
                    exit_code: 0,
                })
            } else {
                let exit_code = if errors.iter().all(|(_, code)| *code == 2) {
                    2
                } else {
                    1
                };
                let combined = errors
                    .into_iter()
                    .map(|(msg, _)| msg)
                    .collect::<Vec<_>>()
                    .join("; ");
                Ok(IpcExecOutcome {
                    envelope: CliEnvelope {
                        ok: false,
                        data: Some(data),
                        conflicts: Vec::new(),
                        warnings: Vec::new(),
                        batch_id: None,
                        error: Some(combined),
                    },
                    mutated,
                    exit_code,
                })
            }
        }
        IpcCommand::AgentBrief { date, tz } => {
            let zone = parse_tz(&tz)?;
            let target_date = match date.as_deref() {
                Some(raw) => resolve_relative_date("date", raw, zone)?,
                None => today_in_tz(zone),
            };
            let date_str = target_date.format("%Y-%m-%d").to_string();
            let brief = MemoryRepo::build_focus_brief(db, &date_str, &tz)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(brief)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::TaskAttachPrep {
            id,
            micro_step_0,
            prep_draft_md,
            resistance_level,
            source_agent,
            tz,
        } => {
            let mut patch = UpdateTaskInput::default();
            if let Some(step) = micro_step_0 {
                let trimmed = step.trim();
                patch.micro_step_0 = Some(if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                });
            }
            if let Some(draft) = prep_draft_md {
                patch.prep_draft_md = Some(if draft.trim().is_empty() {
                    None
                } else {
                    Some(draft)
                });
            }
            if let Some(level) = resistance_level {
                patch.resistance_level = Some(level);
            }
            let src = source_agent
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("cli");
            let eff_tz = tz.as_deref().unwrap_or("Asia/Shanghai");
            let res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Update {
                    id: id.clone(),
                    patch,
                }],
                src,
                &format!("attach_prep: {id}"),
                false,
                false,
                eff_tz,
                cal,
            )?;
            let task = TaskRepo::get(db, &id)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    to_json_value(task)?,
                    res.conflicts,
                    res.warnings,
                    res.batch_id,
                ),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::TaskDiagnose { id, action, detail } => {
            let task = TaskRepo::diagnose(db, &id, action, detail)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(task)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::EconomySummary { date, tz } => {
            let zone = parse_tz(&tz)?;
            let target_date = match date.as_deref() {
                Some(raw) => resolve_relative_date("date", raw, zone)?,
                None => today_in_tz(zone),
            };
            let date_str = target_date.format("%Y-%m-%d").to_string();
            let summary = EconomyRepo::get_summary(db, &date_str)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(summary)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::WishList { include_archived } => {
            let wishes = EconomyRepo::list_wishes(db, include_archived)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(wishes)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::WishCreate { input } => {
            let wish = EconomyRepo::create_wish(db, input)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(wish)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::WishRedeem { id } => {
            let res = EconomyRepo::redeem_wish(db, &id)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(res)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::MemoryList { include_muted } => {
            let memories = MemoryRepo::list_memories(db, include_muted)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(memories)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::MemoryUpsert {
            topic,
            summary,
            source_agent,
        } => {
            let mem = MemoryRepo::upsert_memory(db, &topic, &summary, &source_agent)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(mem)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::DumpAdd { raw_text, source } => {
            let item = MemoryRepo::add_brain_dump(db, &raw_text, &source)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(item)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::DumpList { include_resolved } => {
            let items = MemoryRepo::list_brain_dumps(db, include_resolved)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(items)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::DumpResolve {
            id,
            tasks,
            tz,
            source_agent,
        } => {
            let src = source_agent
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("cli");
            let res = MemoryRepo::resolve_brain_dump(db, &id, tasks, &tz, src)?;
            let batch_id = res.batch_id.clone();
            let mutated = !res.already_processed;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    to_json_value(res)?,
                    Vec::new(),
                    Vec::new(),
                    batch_id,
                ),
                mutated,
                exit_code: 0,
            })
        }
        IpcCommand::SettingsGet { sections } => {
            let args = match sections {
                Some(sec) => json!({ "sections": sec }),
                None => json!({}),
            };
            Ok(execute_mcp_tool_for_ipc(db, "get_settings", args, host))
        }
        IpcCommand::SettingsUpdate { patch } => {
            let mut obj = match patch {
                Value::Object(map) => map,
                _ => {
                    return Err(FaroError::Validation(
                        "settings patch must be a JSON object".into(),
                    ))
                }
            };
            obj.entry("source_agent".to_string())
                .or_insert_with(|| json!("cli"));
            Ok(execute_mcp_tool_for_ipc(
                db,
                "update_settings",
                Value::Object(obj),
                host,
            ))
        }
        IpcCommand::SettingsReset { section } => Ok(execute_mcp_tool_for_ipc(
            db,
            "reset_settings",
            json!({
                "section": section,
                "source_agent": "cli",
            }),
            host,
        )),
        IpcCommand::ListsList => {
            let tree = ListRepo::list_all(db)?;
            let tags = TaskRepo::list_tags(db)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "folders": tree.folders,
                    "lists": tree.lists,
                    "tags": tags,
                })),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::ListCreate {
            name,
            color,
            icon,
            folder_id,
        } => {
            let list = ListRepo::create_list(
                db,
                CreateListInput {
                    folder_id,
                    name,
                    color,
                    icon,
                    sort_order: 0,
                },
            )?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(list)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::ListUpdate {
            id,
            name,
            color,
            icon,
            folder_id,
        } => {
            let list = ListRepo::update_list(
                db,
                &id,
                UpdateListInput {
                    folder_id,
                    name,
                    color,
                    icon,
                    sort_order: None,
                },
            )?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(list)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::ListDelete { id } => {
            ListRepo::delete_list(db, &id)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "deleted": true,
                    "id": id,
                })),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::HabitsList {
            date,
            include_archived,
            tz,
        } => {
            let zone = parse_tz(&tz)?;
            let target_date = match date.as_deref() {
                Some(raw) => resolve_relative_date("date", raw, zone)?,
                None => today_in_tz(zone),
            };
            let date_str = target_date.format("%Y-%m-%d").to_string();
            let items = HabitRepo::status_for_date(db, &date_str)?;
            let habits = HabitRepo::list(db, include_archived)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "date": date_str,
                    "items": items,
                    "habits": habits,
                })),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::HabitCreate {
            name,
            frequency,
            target_count,
            section,
            reminder_time,
            color,
            icon,
        } => {
            let freq = parse_habit_frequency(&frequency)?;
            let sec = HabitSection::parse(&section.trim().to_ascii_lowercase())?;
            let habit = HabitRepo::create(
                db,
                CreateHabitInput {
                    name,
                    section: sec,
                    frequency: freq,
                    target_count,
                    color,
                    icon,
                    reminder_time,
                    sort_order: 0,
                },
            )?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(habit)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::HabitUpdate {
            id,
            name,
            frequency,
            target_count,
            section,
            reminder_time,
            color,
            icon,
            is_archived,
        } => {
            let freq = frequency.as_deref().map(parse_habit_frequency).transpose()?;
            let sec = section
                .as_deref()
                .map(|s| HabitSection::parse(&s.trim().to_ascii_lowercase()))
                .transpose()?;
            let habit = HabitRepo::update_with_archived(
                db,
                &id,
                UpdateHabitInput {
                    name,
                    section: sec,
                    frequency: freq,
                    target_count,
                    color,
                    icon,
                    reminder_time,
                    sort_order: None,
                },
                is_archived,
            )?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(habit)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::HabitArchive { id, archived } => {
            let habit = HabitRepo::set_archived(db, &id, archived)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(habit)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::HabitCheckin {
            id,
            date,
            delta,
            tz,
        } => {
            let zone = parse_tz(&tz)?;
            let target_date = resolve_relative_date("date", &date, zone)?;
            let date_str = target_date.format("%Y-%m-%d").to_string();
            let status = HabitRepo::checkin(db, &id, &date_str, delta)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(status)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::TaskRestore { id } => {
            TaskRepo::restore(db, &id)?;
            let task = TaskRepo::get(db, &id)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({
                    "id": id,
                    "task": task,
                })),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::AiStatus => {
            let status = AiHubRepo::get_status(db)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(status)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::AiPolicyGet => {
            let policy = AiHubRepo::get_write_policy(db)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({ "write_policy": policy })),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::AiPolicySet { policy } => {
            let saved = AiHubRepo::set_write_policy(db, policy)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(json!({ "write_policy": saved })),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::AiRequestList {
            kind,
            status,
            limit,
        } => {
            let items =
                AiHubRepo::list_requests(db, kind, status.as_deref(), limit.unwrap_or(50))?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(items)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::AiRequestAdd {
            text,
            kind,
            source,
            context_json,
        } => {
            let req = AiHubRepo::create_request(
                db,
                &text,
                kind.unwrap_or(AiRequestKind::Request),
                source.as_deref().unwrap_or("cli"),
                context_json,
            )?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(req)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::AiRequestCancel { id } => {
            let req = AiHubRepo::cancel_request(db, &id)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(req)?),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::AiProposalList { status, limit } => {
            let items = AiHubRepo::list_proposals(db, status.as_deref(), limit.unwrap_or(50))?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(items)?),
                mutated: false,
                exit_code: 0,
            })
        }
        IpcCommand::AiProposalAccept { id } => {
            let outcome = AiHubRepo::accept_proposal(db, host, &id)?;
            let batch_id = outcome.proposal.batch_id.clone();
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(
                    to_json_value(outcome)?,
                    Vec::new(),
                    Vec::new(),
                    batch_id,
                ),
                mutated: true,
                exit_code: 0,
            })
        }
        IpcCommand::AiProposalAcceptAll => {
            let outcome = AiHubRepo::accept_all_proposals(db, host)?;
            let mutated = !outcome.outcomes.is_empty();
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(outcome)?),
                mutated,
                exit_code: 0,
            })
        }
        IpcCommand::AiProposalReject { id } => {
            let prop = AiHubRepo::reject_proposal(db, &id)?;
            Ok(IpcExecOutcome {
                envelope: CliEnvelope::ok(to_json_value(prop)?),
                mutated: true,
                exit_code: 0,
            })
        }
    }
}

fn execute_mcp_tool_for_ipc(
    db: &FaroDb,
    tool_name: &str,
    args: Value,
    host: &dyn McpHostOps,
) -> IpcExecOutcome {
    match execute_tool_direct(db, host, tool_name, &args) {
        Ok(outcome) => {
            let batch_id = outcome
                .data
                .get("batch_id")
                .and_then(Value::as_str)
                .map(str::to_string);
            IpcExecOutcome {
                envelope: CliEnvelope::ok_batch(outcome.data, Vec::new(), Vec::new(), batch_id),
                mutated: outcome.mutated,
                exit_code: 0,
            }
        }
        Err(err) => IpcExecOutcome::from_error(err),
    }
}

fn parse_habit_frequency(raw: &str) -> Result<HabitFrequency> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        return HabitFrequency::from_json(trimmed);
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "daily" {
        Ok(HabitFrequency::Daily)
    } else if lower == "weekly" {
        Ok(HabitFrequency::TimesPerWeek(1))
    } else if let Some(days_raw) = lower.strip_prefix("weekdays:") {
        let days = days_raw
            .split(',')
            .map(|s| {
                s.trim().parse::<u8>().map_err(|_| {
                    FaroError::Validation(format!("invalid weekday '{s}' in frequency '{raw}'"))
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let freq = HabitFrequency::Weekdays(days);
        freq.validate()?;
        Ok(freq)
    } else if let Some(n_raw) = lower.strip_prefix("times_per_week:") {
        let n = n_raw.trim().parse::<u8>().map_err(|_| {
            FaroError::Validation(format!("invalid times_per_week count in '{raw}'"))
        })?;
        let freq = HabitFrequency::TimesPerWeek(n);
        freq.validate()?;
        Ok(freq)
    } else {
        Err(FaroError::Validation(format!(
            "invalid habit frequency '{raw}': expected daily, weekly, weekdays:1,3,5, times_per_week:N, or JSON"
        )))
    }
}

fn to_json_value<T: Serialize>(value: T) -> Result<Value> {
    serde_json::to_value(value)
        .map_err(|e| FaroError::Validation(format!("serialization error: {e}")))
}

fn resolve_list_id(db: &FaroDb, raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FaroError::Validation("list name or id cannot be empty".into()));
    }
    let tree = ListRepo::list_all(db)?;
    if let Some(list) = tree.lists.iter().find(|l| l.id == trimmed) {
        return Ok(list.id.clone());
    }
    if let Some(list) = tree.lists.iter().find(|l| l.name == trimmed) {
        return Ok(list.id.clone());
    }
    let lower = trimmed.to_lowercase();
    if let Some(list) = tree
        .lists
        .iter()
        .find(|l| l.name.to_lowercase() == lower)
    {
        return Ok(list.id.clone());
    }
    Err(FaroError::NotFound(format!("list '{trimmed}'")))
}

fn today_in_tz(zone: Tz) -> NaiveDate {
    ms_to_local_date(Utc::now().timestamp_millis(), zone)
}

fn resolve_relative_date(field: &str, raw: &str, zone: Tz) -> Result<NaiveDate> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "today" => Ok(today_in_tz(zone)),
        "tomorrow" => Ok(today_in_tz(zone) + Duration::days(1)),
        "yesterday" => Ok(today_in_tz(zone) - Duration::days(1)),
        _ => parse_date_strict(field, raw.trim()),
    }
}

fn format_ms_local(ms: i64, zone: Tz) -> String {
    let utc_dt: DateTime<Utc> = Utc
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(Utc::now);
    utc_dt.with_timezone(&zone).to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_ipc_mutation_flags_and_redaction_and_password_preservation() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        // SyncStatus is read-only (no sync_ops, mutated == false) and redacts vault key.
        let status = execute_ipc_command(&db, &cal, IpcCommand::SyncStatus);
        assert_eq!(status.exit_code, 0);
        assert!(!status.mutated);
        let key_b64 = VaultCrypto::ensure_vault_key(&db).unwrap().to_base64();
        assert!(!status.envelope.data.as_ref().unwrap().to_string().contains(&key_b64));

        // SyncRecoveryCodeExport is read-only.
        let export = execute_ipc_command(&db, &cal, IpcCommand::SyncRecoveryCodeExport);
        assert_eq!(export.exit_code, 0);
        assert!(!export.mutated);
        let code = export.envelope.data.as_ref().unwrap()["recovery_code"]
            .as_str()
            .unwrap()
            .to_string();

        // SyncRecoveryCodeImport mutates local vault key; invalid code exits 2.
        let imp = execute_ipc_command(&db, &cal, IpcCommand::SyncRecoveryCodeImport { code });
        assert_eq!(imp.exit_code, 0);
        assert!(imp.mutated);

        let bad_imp = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::SyncRecoveryCodeImport {
                code: "FARO1-BAD".into(),
            },
        );
        assert_eq!(bad_imp.exit_code, 2);
        assert!(!bad_imp.mutated);

        // SyncDevicesList is read-only; SyncDeviceRevoke reports mutated == revoked.
        let devs = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::SyncDevicesList {
                include_revoked: false,
            },
        );
        assert_eq!(devs.exit_code, 0);
        assert!(!devs.mutated);

        let revoke_missing = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::SyncDeviceRevoke {
                device_id: "nonexistent".into(),
            },
        );
        assert_eq!(revoke_missing.exit_code, 0);
        assert!(!revoke_missing.mutated);
        assert_eq!(revoke_missing.envelope.data.as_ref().unwrap()["revoked"], false);

        // SyncWebDavConfig mutates, preserves password on partial update, rejects ambiguity, and clears when requested.
        let wd1 = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::SyncWebDavConfig {
                enabled: Some(true),
                base_url: Some("http://127.0.0.1:9999/dav".into()),
                username: Some("u".into()),
                password: Some("p-secret".into()),
                clear_password: false,
                remote_root: None,
                auto_sync_interval_sec: None,
            },
        );
        assert_eq!(wd1.exit_code, 0);
        assert!(wd1.mutated);
        assert_eq!(wd1.envelope.data.as_ref().unwrap()["has_password"], true);
        assert!(!wd1.envelope.data.as_ref().unwrap().to_string().contains("p-secret"));

        let wd2 = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::SyncWebDavConfig {
                enabled: None,
                base_url: None,
                username: None,
                password: None,
                clear_password: false,
                remote_root: None,
                auto_sync_interval_sec: Some(90),
            },
        );
        assert_eq!(wd2.exit_code, 0);
        assert!(wd2.mutated);
        assert_eq!(wd2.envelope.data.as_ref().unwrap()["has_password"], true);
        assert_eq!(WebDavConfigRepo::load(&db).unwrap().password, "p-secret");

        let wd_ambig = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::SyncWebDavConfig {
                enabled: None,
                base_url: None,
                username: None,
                password: Some("new".into()),
                clear_password: true,
                remote_root: None,
                auto_sync_interval_sec: None,
            },
        );
        assert_eq!(wd_ambig.exit_code, 2);
        assert!(!wd_ambig.mutated);

        let wd_clear = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::SyncWebDavConfig {
                enabled: Some(false),
                base_url: None,
                username: None,
                password: None,
                clear_password: true,
                remote_root: None,
                auto_sync_interval_sec: None,
            },
        );
        assert_eq!(wd_clear.exit_code, 0);
        assert_eq!(wd_clear.envelope.data.as_ref().unwrap()["has_password"], false);

        // SyncNow with neither LAN nor WebDAV enabled exits 2.
        let now_empty = execute_ipc_command(&db, &cal, IpcCommand::SyncNow);
        assert_eq!(now_empty.exit_code, 2);
        assert!(!now_empty.mutated);

        // Confirm zero sync_ops emitted across all device-local sync operations.
        let op_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(op_count, 0);
    }

    fn closed_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        port
    }

    fn spawn_loopback_webdav(
    ) -> (u16, std::sync::Arc<std::sync::atomic::AtomicBool>, std::thread::JoinHandle<()>) {
        use std::collections::{BTreeSet, HashMap, HashSet};
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        #[derive(Default)]
        struct Store {
            dirs: HashSet<String>,
            files: HashMap<String, (Vec<u8>, String)>,
            etag_seq: u64,
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let store = Arc::new(Mutex::new(Store::default()));

        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(15);
            while !stop_clone.load(Ordering::Relaxed) && Instant::now() < deadline {
                let mut stream = match listener.accept() {
                    Ok((s, _)) => s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    Err(e) => panic!("accept failed: {e}"),
                };
                stream.set_nonblocking(false).unwrap();
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let header_end = loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break 0;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                if header_end == 0 {
                    continue;
                }
                let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
                let mut lines = head.split("\r\n");
                let mut parts = lines.next().unwrap_or_default().split_whitespace();
                let method = parts.next().unwrap_or_default().to_string();
                let raw_path = parts.next().unwrap_or("/").to_string();
                let mut content_length = 0usize;
                let mut if_match: Option<String> = None;
                for line in lines {
                    if let Some((k, v)) = line.split_once(':') {
                        let key = k.trim().to_ascii_lowercase();
                        let val = v.trim();
                        if key == "content-length" {
                            content_length = val.parse().unwrap_or(0);
                        } else if key == "if-match" {
                            if_match = Some(val.to_string());
                        }
                    }
                }
                let mut body = buf[header_end..].to_vec();
                while body.len() < content_length {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    body.extend_from_slice(&chunk[..n]);
                }
                body.truncate(content_length);

                let norm = raw_path
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("/")
                    .trim_end_matches('/');
                let norm_path = if norm.is_empty() {
                    "/".to_string()
                } else {
                    norm.to_string()
                };

                match method.as_str() {
                    "MKCOL" => {
                        store.lock().unwrap().dirs.insert(norm_path);
                        let _ = stream.write_all(
                            b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    "PUT" => {
                        let mut st = store.lock().unwrap();
                        if let Some(expected) = if_match.as_deref() {
                            if st.files.get(&norm_path).map(|(_, e)| e.as_str()) != Some(expected) {
                                let _ = stream.write_all(
                                    b"HTTP/1.1 412 Precondition Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                );
                                continue;
                            }
                        }
                        st.etag_seq += 1;
                        let etag = format!("\"etag-{}\"", st.etag_seq);
                        st.files.insert(norm_path, (body, etag.clone()));
                        let resp = format!(
                            "HTTP/1.1 201 Created\r\nETag: {etag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    "GET" => {
                        let st = store.lock().unwrap();
                        if let Some((data, etag)) = st.files.get(&norm_path) {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                data.len()
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(data);
                        } else {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                        }
                    }
                    "PROPFIND" => {
                        let st = store.lock().unwrap();
                        let prefix = if norm_path == "/" {
                            "/".to_string()
                        } else {
                            format!("{norm_path}/")
                        };
                        let mut xml = String::from(
                            r#"<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">"#,
                        );
                        xml.push_str(&format!(
                            "<d:response><d:href>{prefix}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
                        ));
                        let mut seen_dirs = BTreeSet::new();
                        for d in &st.dirs {
                            if let Some(rest) = d.strip_prefix(&prefix) {
                                if !rest.is_empty() && !rest.contains('/') {
                                    seen_dirs.insert(rest.to_string());
                                }
                            }
                        }
                        for d in seen_dirs {
                            xml.push_str(&format!(
                                "<d:response><d:href>{prefix}{d}/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
                            ));
                        }
                        for (f, (_, etag)) in &st.files {
                            if let Some(rest) = f.strip_prefix(&prefix) {
                                if !rest.is_empty() && !rest.contains('/') {
                                    xml.push_str(&format!(
                                        "<d:response><d:href>{prefix}{rest}</d:href><d:propstat><d:prop><d:resourcetype/><d:getetag>{etag}</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
                                    ));
                                }
                            }
                        }
                        xml.push_str("</d:multistatus>");
                        let resp = format!(
                            "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{xml}",
                            xml.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    _ => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
                let _ = stream.flush();
            }
        });
        (port, stop, handle)
    }

    #[test]
    fn sync_now_preserves_mutated_on_webdav_failure_and_runs_webdav_when_lan_unreachable() {
        use std::sync::atomic::Ordering;
        use std::sync::Arc;
        use crate::sync::{LanClientConfig, LanSyncServer, LanSyncServerConfig, WebDavConfig};

        let cal = HolidayCalendar::bundled();

        // Case (a): LAN succeeds and applies ops, WebDAV fails -> mutated == true, ok == false, exit_code == 1.
        let host_db = Arc::new(FaroDb::open_in_memory().unwrap());
        let mut server = LanSyncServer::start(
            Arc::clone(&host_db),
            LanSyncServerConfig {
                bind_addr: "127.0.0.1:0".into(),
                host_name: "Host".into(),
                enable_mdns: false,
            },
            Arc::new(|| {}),
        )
        .unwrap();
        let host_addr = format!("127.0.0.1:{}", server.port());
        let pairing = server.start_pairing().unwrap();

        let client_a = FaroDb::open_in_memory().unwrap();
        LanSyncClient::pair_with_host(
            &client_a,
            &host_addr,
            &pairing.code_6,
            None,
            "Client A",
            "test",
        )
        .unwrap();
        TaskRepo::create(
            &host_db,
            CreateTaskInput {
                title: "Host Op".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let dead_port = closed_port();
        WebDavConfigRepo::save(
            &client_a,
            &WebDavConfig {
                enabled: true,
                base_url: format!("http://127.0.0.1:{dead_port}/dav"),
                username: "u".into(),
                password: "p".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let res_a = execute_ipc_command(&client_a, &cal, IpcCommand::SyncNow);
        assert!(!res_a.envelope.ok);
        assert!(res_a.mutated, "must keep mutated=true when LAN applied ops");
        assert_eq!(res_a.exit_code, 1);
        let data_a = res_a.envelope.data.as_ref().unwrap();
        assert!(data_a["lan"]["applied_ops"].as_u64().unwrap() >= 1);
        assert!(data_a["webdav"].is_null());
        assert!(res_a.envelope.error.as_deref().unwrap_or("").contains("webdav:"));

        // Also confirm all-unauthorized returns exit code 2.
        let paired_id = client_a.device_id().to_string();
        assert!(DeviceRegistry::revoke_device(&host_db, &paired_id).unwrap());
        let unauth_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let unauth_port = unauth_listener.local_addr().unwrap().port();
        let unauth_thread = std::thread::spawn(move || {
            use std::io::{Read, Write};
            if let Ok((mut s, _)) = unauth_listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                let _ = s.flush();
            }
        });
        WebDavConfigRepo::save(
            &client_a,
            &WebDavConfig {
                enabled: true,
                base_url: format!("http://127.0.0.1:{unauth_port}/dav"),
                username: "u".into(),
                password: "wrong".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let res_unauth = execute_ipc_command(&client_a, &cal, IpcCommand::SyncNow);
        unauth_thread.join().unwrap();
        assert!(!res_unauth.envelope.ok);
        assert!(!res_unauth.mutated);
        assert_eq!(res_unauth.exit_code, 2);

        server.shutdown();

        // Case (b): LAN unreachable, WebDAV succeeds and applies + uploads ops -> WebDAV still runs!
        let (dav_port, stop, handle) = spawn_loopback_webdav();
        let dav_cfg = WebDavConfig {
            enabled: true,
            base_url: format!("http://127.0.0.1:{dav_port}/dav"),
            username: String::new(),
            password: String::new(),
            ..Default::default()
        };
        let remote_db = FaroDb::open_in_memory().unwrap();
        let shared_key = VaultCrypto::ensure_vault_key(&remote_db).unwrap();
        TaskRepo::create(
            &remote_db,
            CreateTaskInput {
                title: "From WebDAV".into(),
                ..Default::default()
            },
        )
        .unwrap();
        WebDavSyncAdapter::sync_now(&remote_db, &dav_cfg).unwrap();

        let client_b = FaroDb::open_in_memory().unwrap();
        VaultCrypto::set_vault_key(&client_b, &shared_key).unwrap();
        LanClientConfigRepo::save(
            &client_b,
            &LanClientConfig {
                host_device_id: "unreachable-host".into(),
                host_addr: format!("127.0.0.1:{dead_port}"),
                device_token: "unused-token".into(),
            },
        )
        .unwrap();
        WebDavConfigRepo::save(&client_b, &dav_cfg).unwrap();
        TaskRepo::create(
            &client_b,
            CreateTaskInput {
                title: "From Client B".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let res_b = execute_ipc_command(&client_b, &cal, IpcCommand::SyncNow);
        assert!(!res_b.envelope.ok);
        assert!(res_b.mutated, "must report mutated=true when WebDAV applied ops");
        assert_eq!(res_b.exit_code, 1);
        let data_b = res_b.envelope.data.as_ref().unwrap();
        assert!(data_b["lan"].is_null());
        assert!(data_b["webdav"]["applied_ops"].as_u64().unwrap() >= 1);
        assert!(data_b["webdav"]["uploaded_ops"].as_u64().unwrap() >= 1);
        assert!(res_b.envelope.error.as_deref().unwrap_or("").contains("lan:"));
        let tasks_b = TaskRepo::list(&client_b, TaskFilter::default()).unwrap();
        assert!(tasks_b.iter().any(|t| t.title == "From WebDAV"));

        stop.store(true, Ordering::Relaxed);
        handle.join().unwrap();
    }

    #[test]
    fn m5_m6_ipc_commands_execute_cleanly() {
        use crate::economy::WishTier;

        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let t = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "年度规划".into(),
                resistance_level: ResistanceLevel::L3,
                start_date: Some("2026-12-30".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let prep = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::TaskAttachPrep {
                id: t.id.clone(),
                micro_step_0: Some("打开文档写 3 行标题".into()),
                prep_draft_md: Some("## 规划提纲".into()),
                resistance_level: None,
                source_agent: Some("test-cli".into()),
                tz: Some("Asia/Shanghai".into()),
            },
        );
        assert_eq!(prep.exit_code, 0);
        assert!(prep.mutated);
        assert!(prep.envelope.batch_id.is_some());

        let diag = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::TaskDiagnose {
                id: t.id.clone(),
                action: DiagnoseAction::SwapTwoMin,
                detail: None,
            },
        );
        assert_eq!(diag.exit_code, 0);
        assert!(diag.mutated);

        let mut p = crate::settings::SettingsRepo::load_preferences(&db).unwrap();
        p.penalty_enabled = false;
        crate::settings::SettingsRepo::save_preferences(&db, &p).unwrap();
        EconomyRepo::claim_task_completion_reward(&db, &t.id, "2026-12-30", Some(50)).unwrap();

        let w_create = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::WishCreate {
                input: CreateWishInput {
                    tier: WishTier::T1,
                    title: "手冲咖啡".into(),
                    cost: 15,
                    action_url: None,
                },
            },
        );
        assert_eq!(w_create.exit_code, 0);
        let wish_id = w_create.envelope.data.as_ref().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let w_list = execute_ipc_command(&db, &cal, IpcCommand::WishList { include_archived: false });
        assert_eq!(w_list.exit_code, 0);
        assert!(!w_list.mutated);

        let w_redeem = execute_ipc_command(&db, &cal, IpcCommand::WishRedeem { id: wish_id });
        assert_eq!(w_redeem.exit_code, 0);
        assert!(w_redeem.mutated);

        let econ = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::EconomySummary {
                date: Some("2026-12-30".into()),
                tz: "Asia/Shanghai".into(),
            },
        );
        assert_eq!(econ.exit_code, 0);
        assert!(!econ.mutated);

        let mem_up = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::MemoryUpsert {
                topic: "work_peak".into(),
                summary: "上午效率最高".into(),
                source_agent: "cli".into(),
            },
        );
        assert_eq!(mem_up.exit_code, 0);
        assert!(mem_up.mutated);

        let mem_ls = execute_ipc_command(&db, &cal, IpcCommand::MemoryList { include_muted: false });
        assert_eq!(mem_ls.exit_code, 0);
        assert_eq!(mem_ls.envelope.data.as_ref().unwrap().as_array().unwrap().len(), 1);

        let dump_add = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::DumpAdd {
                raw_text: "买牛奶；写总结".into(),
                source: "quick_capture".into(),
            },
        );
        assert_eq!(dump_add.exit_code, 0);
        let dump_id = dump_add.envelope.data.as_ref().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let dump_ls = execute_ipc_command(&db, &cal, IpcCommand::DumpList { include_resolved: false });
        assert_eq!(dump_ls.exit_code, 0);
        assert_eq!(dump_ls.envelope.data.as_ref().unwrap().as_array().unwrap().len(), 1);

        let dump_res = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::DumpResolve {
                id: dump_id,
                tasks: None,
                tz: "Asia/Shanghai".into(),
                source_agent: Some("cli".into()),
            },
        );
        assert_eq!(dump_res.exit_code, 0);
        assert!(dump_res.mutated);

        let brief = execute_ipc_command(
            &db,
            &cal,
            IpcCommand::AgentBrief {
                date: Some("2026-12-30".into()),
                tz: "Asia/Shanghai".into(),
            },
        );
        assert_eq!(brief.exit_code, 0);
        assert!(!brief.mutated);
        assert!(
            brief.envelope.data.as_ref().unwrap()["brief_text"]
                .as_str()
                .unwrap()
                .chars()
                .count()
                <= 200
        );
    }
}
