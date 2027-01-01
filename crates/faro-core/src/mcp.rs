use chrono::{NaiveDate, Utc};
use serde_json::{json, Map, Value};

use crate::ai_hub::{
    self, AiHubRepo, AiProposalStatus, AiRequestKind, AiRequestStatus, AiWritePolicy,
};
use crate::ai_provider::AiProviderRepo;
use crate::db::FaroDb;
use crate::economy::{CreateWishInput, EconomyRepo, UpdateWishInput, WishStatus, WishTier};
use crate::error::{FaroError, Result};
use crate::memory::{McpScope, MemoryRepo};
use crate::models::{
    CreateListInput, CreateTaskInput, DiagnoseAction, Priority, Quadrant, ReminderMode,
    ResistanceLevel, TaskFilter, TaskReminderInput, TaskView, UpdateListInput, UpdateTaskInput,
};
use crate::planning::conflicts::{day_bounds_ms, ms_to_local_date, parse_tz};
use crate::planning::{batch, BatchOp, PlanningEngine};
use crate::recurrence::{parse_date_strict, HolidayCalendar};
use crate::repo::{
    CreateHabitInput, FocusRepo, HabitFrequency, HabitRepo, HabitSection, ListRepo, TaskRepo,
    UpdateHabitInput,
};
use crate::settings::{settings_catalog, AppPreferences, DeviceReminderSettings, SettingsRepo};
use crate::theme::{LocalAppearanceConfig, ThemeConfig, ThemeRepo, VisibleModules, WidgetStyle};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const DEFAULT_TZ: &str = "Asia/Shanghai";
pub const MCP_TOOL_COUNT: usize = 40;

const READ_SETTINGS_SECTIONS: &[&str] = &[
    "theme",
    "local_appearance",
    "preferences",
    "reminder_settings",
    "ai_provider_public",
    "autostart",
];

const FORBIDDEN_SETTING_KEYS: &[&str] = &[
    "ai_provider",
    "ai_provider_public",
    "mcp_access_config",
    "sync_vault_key",
    "sync_webdav_config",
    "recovery_code",
    "api_key",
    "read_token",
    "read_write_token",
    "password",
];

pub trait McpHostOps {
    fn get_autostart(&self) -> Result<bool>;
    fn set_autostart(&self, enabled: bool) -> Result<bool>;
    fn import_custom_sound_from_path(&self, source_path: &str) -> Result<(String, String)>;
}

pub struct NoopMcpHostOps;

impl McpHostOps for NoopMcpHostOps {
    fn get_autostart(&self) -> Result<bool> {
        Ok(false)
    }

    fn set_autostart(&self, _enabled: bool) -> Result<bool> {
        Err(FaroError::Validation(
            "autostart control is unavailable in this host context".into(),
        ))
    }

    fn import_custom_sound_from_path(&self, _source_path: &str) -> Result<(String, String)> {
        Err(FaroError::Validation(
            "custom sound path import is unavailable in this host context".into(),
        ))
    }
}

#[derive(Debug, Clone)]
pub struct McpDispatchOutcome {
    pub response: Option<Value>,
    pub mutated: bool,
    pub sync_changed: bool,
    pub appearance_changed: bool,
    pub reminders_changed: bool,
}

impl McpDispatchOutcome {
    fn no_mutation(response: Option<Value>) -> Self {
        Self {
            response,
            mutated: false,
            sync_changed: false,
            appearance_changed: false,
            reminders_changed: false,
        }
    }
}

struct ToolOutcome {
    data: Value,
    mutated: bool,
    sync_changed: bool,
    appearance_changed: bool,
    reminders_changed: bool,
}

impl ToolOutcome {
    fn read(data: Value) -> Self {
        Self {
            data,
            mutated: false,
            sync_changed: false,
            appearance_changed: false,
            reminders_changed: false,
        }
    }

    fn mutated(data: Value) -> Self {
        Self {
            data,
            mutated: true,
            sync_changed: true,
            appearance_changed: false,
            reminders_changed: false,
        }
    }

    fn local_mutated(data: Value) -> Self {
        Self {
            data,
            mutated: true,
            sync_changed: false,
            appearance_changed: false,
            reminders_changed: false,
        }
    }

    fn with_flags(
        data: Value,
        mutated: bool,
        appearance_changed: bool,
        reminders_changed: bool,
    ) -> Self {
        Self {
            data,
            mutated,
            sync_changed: mutated,
            appearance_changed,
            reminders_changed,
        }
    }

    fn with_all_flags(
        data: Value,
        mutated: bool,
        sync_changed: bool,
        appearance_changed: bool,
        reminders_changed: bool,
    ) -> Self {
        Self {
            data,
            mutated,
            sync_changed,
            appearance_changed,
            reminders_changed,
        }
    }
}

pub(crate) struct DirectToolOutcome {
    pub data: Value,
    pub mutated: bool,
    pub sync_changed: bool,
    pub appearance_changed: bool,
    pub reminders_changed: bool,
}

pub(crate) fn is_proposal_replayable_tool(tool_name: &str) -> bool {
    matches!(tool_requires_write(tool_name), Some(true)) && tool_name != "act_ai_inbox"
}

pub(crate) fn execute_tool_direct(
    db: &FaroDb,
    host: &dyn McpHostOps,
    tool_name: &str,
    args: &Value,
) -> Result<DirectToolOutcome> {
    if tool_requires_write(tool_name).is_none() {
        return Err(FaroError::Validation(format!("unknown tool: {tool_name}")));
    }
    let outcome = dispatch_tool_call(db, tool_name, args, host)?;
    Ok(DirectToolOutcome {
        data: outcome.data,
        mutated: outcome.mutated,
        sync_changed: outcome.sync_changed,
        appearance_changed: outcome.appearance_changed,
        reminders_changed: outcome.reminders_changed,
    })
}

pub fn handle_mcp_request(db: &FaroDb, scope: McpScope, req: Value) -> Option<Value> {
    handle_mcp_request_with_meta(db, scope, req, &NoopMcpHostOps).response
}

pub fn handle_mcp_request_with_meta(
    db: &FaroDb,
    scope: McpScope,
    req: Value,
    host: &dyn McpHostOps,
) -> McpDispatchOutcome {
    let Some(obj) = req.as_object() else {
        return McpDispatchOutcome::no_mutation(Some(jsonrpc_error(
            Value::Null,
            -32600,
            "Invalid Request",
        )));
    };
    let id = obj.get("id").cloned();
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return McpDispatchOutcome::no_mutation(
            id.map(|req_id| jsonrpc_error(req_id, -32600, "Invalid Request: missing method")),
        );
    };

    // Notifications (no id, or notifications/*) never receive a JSON-RPC response.
    if method.starts_with("notifications/") || id.is_none() {
        return McpDispatchOutcome::no_mutation(None);
    }
    let req_id = id.unwrap();
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => {
            let client_name = params
                .get("clientInfo")
                .and_then(|v| v.get("name"))
                .and_then(Value::as_str);
            let _ = AiHubRepo::record_agent_seen(db, client_name, false);
            McpDispatchOutcome::no_mutation(Some(jsonrpc_ok(
                req_id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {
                            "listChanged": false
                        }
                    },
                    "serverInfo": {
                        "name": "faro-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )))
        }
        "ping" => McpDispatchOutcome::no_mutation(Some(jsonrpc_ok(req_id, json!({})))),
        "tools/list" => McpDispatchOutcome::no_mutation(Some(jsonrpc_ok(
            req_id,
            json!({ "tools": mcp_tool_definitions() }),
        ))),
        "tools/call" => {
            let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                return McpDispatchOutcome::no_mutation(Some(jsonrpc_error(
                    req_id,
                    -32602,
                    "Invalid params: missing tool name",
                )));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            let Some(requires_write) = tool_requires_write(tool_name) else {
                return McpDispatchOutcome::no_mutation(Some(jsonrpc_error(
                    req_id,
                    -32602,
                    &format!("unknown tool: {tool_name}"),
                )));
            };
            if requires_write && scope == McpScope::Read {
                return McpDispatchOutcome::no_mutation(Some(jsonrpc_error(
                    req_id,
                    -32003,
                    "insufficient scope: read-only token",
                )));
            }

            let _ = AiHubRepo::record_agent_seen(db, None, true);

            if requires_write && tool_name != "act_ai_inbox" {
                match AiHubRepo::get_write_policy(db) {
                    Ok(AiWritePolicy::Approve) => {
                        let queued = queue_tool_proposal(db, None, tool_name, &args, None);
                        return match queued {
                            Ok(payload) => {
                                let text = serde_json::to_string(&payload)
                                    .unwrap_or_else(|_| "{}".to_string());
                                McpDispatchOutcome {
                                    response: Some(jsonrpc_ok(
                                        req_id,
                                        json!({
                                            "content": [{ "type": "text", "text": text }],
                                            "structuredContent": payload,
                                            "isError": false
                                        }),
                                    )),
                                    mutated: true,
                                    sync_changed: false,
                                    appearance_changed: false,
                                    reminders_changed: false,
                                }
                            }
                            Err(err) => McpDispatchOutcome::no_mutation(Some(jsonrpc_ok(
                                req_id,
                                json!({
                                    "content": [{ "type": "text", "text": err.to_string() }],
                                    "isError": true
                                }),
                            ))),
                        };
                    }
                    Ok(AiWritePolicy::Auto) => {}
                    Err(err) => {
                        return McpDispatchOutcome::no_mutation(Some(jsonrpc_ok(
                            req_id,
                            json!({
                                "content": [{ "type": "text", "text": err.to_string() }],
                                "isError": true
                            }),
                        )));
                    }
                }
            }

            match dispatch_tool_call(db, tool_name, &args, host) {
                Ok(outcome) => {
                    let text =
                        serde_json::to_string(&outcome.data).unwrap_or_else(|_| "{}".to_string());
                    McpDispatchOutcome {
                        response: Some(jsonrpc_ok(
                            req_id,
                            json!({
                                "content": [
                                    {
                                        "type": "text",
                                        "text": text
                                    }
                                ],
                                "structuredContent": outcome.data,
                                "isError": false
                            }),
                        )),
                        mutated: outcome.mutated,
                        sync_changed: outcome.sync_changed,
                        appearance_changed: outcome.appearance_changed,
                        reminders_changed: outcome.reminders_changed,
                    }
                }
                Err(err) => McpDispatchOutcome::no_mutation(Some(jsonrpc_ok(
                    req_id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": err.to_string()
                            }
                        ],
                        "isError": true
                    }),
                ))),
            }
        }
        _ => McpDispatchOutcome::no_mutation(Some(jsonrpc_error(
            req_id,
            -32601,
            &format!("Method not found: {method}"),
        ))),
    }
}

fn tool_requires_write(name: &str) -> Option<bool> {
    match name {
        // 13 Read tools
        "get_settings"
        | "list_tasks"
        | "get_task"
        | "get_calendar_range"
        | "find_free_slots"
        | "list_lists"
        | "list_habits"
        | "get_focus_stats"
        | "get_wish_summary"
        | "get_focus_brief"
        | "list_memories"
        | "list_ai_inbox"
        | "list_undo_history" => Some(false),
        // 27 ReadWrite tools
        "update_settings"
        | "reset_settings"
        | "create_task"
        | "update_task"
        | "delete_task"
        | "restore_task"
        | "complete_task"
        | "diagnose_task"
        | "attach_prep_draft"
        | "batch_plan"
        | "create_list"
        | "update_list"
        | "delete_list"
        | "create_habit"
        | "update_habit"
        | "archive_habit"
        | "checkin_habit"
        | "create_wish"
        | "update_wish"
        | "delete_wish"
        | "redeem_wish"
        | "upsert_memory"
        | "update_memory"
        | "delete_memory"
        | "ingest_brain_dump"
        | "act_ai_inbox"
        | "undo_batch" => Some(true),
        _ => None,
    }
}

fn normalize_mcp_source_agent(raw: Option<&str>) -> String {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return "mcp".to_string();
    };
    let lower = trimmed.to_ascii_lowercase();
    let already_prefixed = ["mcp", "ai", "agent", "cli"].iter().any(|prefix| {
        lower == *prefix
            || lower.strip_prefix(prefix).is_some_and(|rest| {
                rest.starts_with(':')
                    || rest.starts_with('-')
                    || rest.starts_with('_')
                    || rest.starts_with('/')
            })
    });
    if already_prefixed {
        trimmed.to_string()
    } else {
        format!("mcp:{trimmed}")
    }
}

fn dispatch_tool_call(
    db: &FaroDb,
    tool_name: &str,
    args: &Value,
    host: &dyn McpHostOps,
) -> Result<ToolOutcome> {
    let tz = args
        .get("tz")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_TZ);
    let today = resolve_date_arg(args.get("date").and_then(Value::as_str), tz)?;
    let source_agent_owned =
        normalize_mcp_source_agent(args.get("source_agent").and_then(Value::as_str));
    let source_agent = source_agent_owned.as_str();

    match tool_name {
        // ---- Read tools (13) ----
        "get_settings" => handle_get_settings(db, args, host),
        "list_tasks" => {
            let view = match args.get("view").and_then(Value::as_str) {
                None => None,
                Some("inbox") => Some(TaskView::Inbox),
                Some("today") => Some(TaskView::Today { date: today }),
                Some("next7") => Some(TaskView::Next7Days { from_date: today }),
                Some("completed") => Some(TaskView::Completed),
                Some("trash") => Some(TaskView::Trash),
                Some(other) => {
                    return Err(FaroError::Validation(format!("invalid view '{other}'")));
                }
            };
            let filter = TaskFilter {
                view,
                list_id: args
                    .get("list_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                tag: args.get("tag").and_then(Value::as_str).map(str::to_string),
                include_done: args
                    .get("include_done")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                include_deleted: args
                    .get("include_deleted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                timezone: Some(tz.to_string()),
                ..Default::default()
            };
            let tasks = TaskRepo::list(db, filter)?;
            Ok(ToolOutcome::read(to_val(tasks)?))
        }
        "get_task" => {
            let task_id = required_str(args, "task_id")?;
            let task = TaskRepo::get(db, task_id)?;
            Ok(ToolOutcome::read(to_val(task)?))
        }
        "get_calendar_range" => {
            let from_raw = required_str(args, "from")?;
            let to_raw = required_str(args, "to")?;
            let from = parse_date_strict("from", from_raw)?;
            let to = parse_date_strict("to", to_raw)?;
            let cal = HolidayCalendar::bundled();
            let data = PlanningEngine::calendar_range(db, from, to, tz, &cal)?;
            Ok(ToolOutcome::read(to_val(data)?))
        }
        "find_free_slots" => {
            let from_raw = required_str(args, "from")?;
            let to_raw = required_str(args, "to")?;
            let from = parse_date_strict("from", from_raw)?;
            let to = parse_date_strict("to", to_raw)?;
            let work_start = args
                .get("work_start")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("09:00");
            let work_end = args
                .get("work_end")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("22:00");
            let min_minutes = match args.get("min_minutes") {
                None | Some(Value::Null) => 30u32,
                Some(Value::Number(n)) => {
                    let v = n.as_u64().ok_or_else(|| {
                        FaroError::Validation("min_minutes must be a positive integer".into())
                    })?;
                    u32::try_from(v).map_err(|_| {
                        FaroError::Validation("min_minutes exceeds valid range".into())
                    })?
                }
                Some(_) => {
                    return Err(FaroError::Validation(
                        "min_minutes must be a positive integer".into(),
                    ))
                }
            };
            let cal = HolidayCalendar::bundled();
            let slots = PlanningEngine::find_free_slots(
                db,
                from,
                to,
                work_start,
                work_end,
                min_minutes,
                tz,
                &cal,
            )?;
            Ok(ToolOutcome::read(to_val(slots)?))
        }
        "list_lists" => {
            let tree = ListRepo::list_all(db)?;
            let tags = TaskRepo::list_tags(db)?;
            Ok(ToolOutcome::read(json!({
                "folders": tree.folders,
                "lists": tree.lists,
                "tags": tags,
            })))
        }
        "list_habits" => {
            let include_archived = args
                .get("include_archived")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let items = HabitRepo::status_for_date(db, &today)?;
            let habits = HabitRepo::list(db, include_archived)?;
            Ok(ToolOutcome::read(json!({
                "date": today,
                "items": items,
                "habits": habits,
            })))
        }
        "get_focus_stats" => {
            let from_opt = parse_opt_i64(args, "from_ms")?;
            let to_opt = parse_opt_i64(args, "to_ms")?;
            let (from_ms, to_ms, range_label) = match (from_opt, to_opt) {
                (Some(f), Some(t)) => (f, t, "custom"),
                (Some(_), None) | (None, Some(_)) => {
                    return Err(FaroError::Validation(
                        "from_ms and to_ms must be provided together".into(),
                    ))
                }
                (None, None) => {
                    let range = args
                        .get("range")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("7d");
                    let now_ms = Utc::now().timestamp_millis();
                    let (f, t) = match range {
                        "today" => {
                            let zone = parse_tz(tz)?;
                            let today_date = NaiveDate::parse_from_str(&today, "%Y-%m-%d")
                                .map_err(|_| FaroError::Validation("invalid date".into()))?;
                            day_bounds_ms(today_date, zone)?
                        }
                        "24h" => (now_ms - 24 * 3600 * 1000, now_ms),
                        "7d" => (now_ms - 7 * 24 * 3600 * 1000, now_ms),
                        "30d" => (now_ms - 30 * 24 * 3600 * 1000, now_ms),
                        other => {
                            return Err(FaroError::Validation(format!(
                                "invalid range '{other}': expected today|24h|7d|30d"
                            )))
                        }
                    };
                    (f, t, range)
                }
            };
            let stats = FocusRepo::stats(db, from_ms, to_ms)?;
            Ok(ToolOutcome::read(json!({
                "from_ms": from_ms,
                "to_ms": to_ms,
                "range": range_label,
                "stats": stats,
            })))
        }
        "get_wish_summary" => {
            let include_archived = args
                .get("include_archived")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let summary = EconomyRepo::get_summary(db, &today)?;
            let wishes = EconomyRepo::list_wishes(db, include_archived)?;
            Ok(ToolOutcome::read(json!({
                "summary": summary,
                "wishes": wishes,
            })))
        }
        "get_focus_brief" => {
            let brief = MemoryRepo::build_focus_brief(db, &today, tz)?;
            Ok(ToolOutcome::read(to_val(brief)?))
        }
        "list_memories" => {
            let include_muted = args
                .get("include_muted")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let memories = MemoryRepo::list_memories(db, include_muted)?;
            Ok(ToolOutcome::read(to_val(memories)?))
        }
        "list_ai_inbox" => handle_list_ai_inbox(db, args),
        "list_undo_history" => {
            let limit = match args.get("limit") {
                None | Some(Value::Null) => 20u32,
                Some(Value::Number(n)) => {
                    let raw = n.as_i64().ok_or_else(|| {
                        FaroError::Validation("limit must be an integer".into())
                    })?;
                    raw.clamp(1, 100) as u32
                }
                Some(_) => {
                    return Err(FaroError::Validation("limit must be an integer".into()));
                }
            };
            let history = PlanningEngine::list_undo_history(db, limit)?;
            Ok(ToolOutcome::read(to_val(history)?))
        }

        // ---- ReadWrite tools (27) ----
        "update_settings" => handle_update_settings(db, args, source_agent, host),
        "reset_settings" => handle_reset_settings(db, args, source_agent),
        "create_task" => handle_create_task(db, args, tz, source_agent),
        "update_task" => handle_update_task(db, args, tz, source_agent),
        "delete_task" => {
            let task_id = required_str(args, "task_id")?;
            let cal = HolidayCalendar::bundled();
            let batch_res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Delete {
                    id: task_id.to_string(),
                }],
                source_agent,
                &format!("mcp:delete_task:{task_id}"),
                false,
                false,
                tz,
                &cal,
            )?;
            Ok(ToolOutcome::with_flags(
                json!({
                    "task_id": task_id,
                    "batch_id": batch_res.batch_id,
                    "source_agent": source_agent,
                }),
                true,
                false,
                true,
            ))
        }
        "restore_task" => {
            let task_id = required_str(args, "task_id")?;
            TaskRepo::restore(db, task_id)?;
            let task = TaskRepo::get(db, task_id)?;
            Ok(ToolOutcome::with_flags(
                json!({ "task": task }),
                true,
                false,
                true,
            ))
        }
        "complete_task" => {
            let task_id = required_str(args, "task_id")?;
            let occurrence_key = args
                .get("occurrence_key")
                .and_then(Value::as_str)
                .map(str::to_string);
            let claim_reward = args
                .get("claim_reward")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let cal = HolidayCalendar::bundled();
            let batch_res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Done {
                    id: task_id.to_string(),
                    occurrence_key: occurrence_key.clone(),
                }],
                source_agent,
                &format!("mcp:complete_task:{task_id}"),
                false,
                false,
                tz,
                &cal,
            )?;
            let task = TaskRepo::get(db, task_id)?;
            let reward =
                if claim_reward && occurrence_key.is_none() && task.recurrence_rule_json.is_none() {
                    EconomyRepo::claim_task_completion_reward(db, task_id, &today, None).ok()
                } else {
                    None
                };
            Ok(ToolOutcome::with_flags(
                json!({
                    "task": task,
                    "reward": reward,
                    "batch_id": batch_res.batch_id,
                    "source_agent": source_agent,
                }),
                true,
                false,
                true,
            ))
        }
        "diagnose_task" => {
            let task_id = required_str(args, "task_id")?;
            let action_raw = required_str(args, "action")?;
            let action = DiagnoseAction::parse(action_raw)?;
            let detail = args
                .get("detail")
                .and_then(Value::as_str)
                .map(str::to_string);
            let task = TaskRepo::diagnose(db, task_id, action, detail)?;
            Ok(ToolOutcome::with_flags(
                json!({
                    "task": task,
                    "action": action,
                    "source_agent": source_agent,
                }),
                true,
                false,
                true,
            ))
        }
        "attach_prep_draft" => {
            let task_id = required_str(args, "task_id")?;
            let mut patch = UpdateTaskInput::default();
            if let Some(step) = args.get("micro_step_0").and_then(Value::as_str) {
                let trimmed = step.trim();
                patch.micro_step_0 = Some(if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                });
            }
            if let Some(draft) = args.get("prep_draft_md").and_then(Value::as_str) {
                patch.prep_draft_md = Some(if draft.trim().is_empty() {
                    None
                } else {
                    Some(draft.to_string())
                });
            }
            if let Some(res_raw) = args.get("resistance_level").and_then(Value::as_str) {
                patch.resistance_level = Some(ResistanceLevel::parse(res_raw)?);
            }
            let reminders_changed = patch.micro_step_0.is_some();
            let cal = HolidayCalendar::bundled();
            let batch_res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Update {
                    id: task_id.to_string(),
                    patch,
                }],
                source_agent,
                &format!("mcp:attach_prep_draft:{task_id}"),
                false,
                false,
                tz,
                &cal,
            )?;
            let task = TaskRepo::get(db, task_id)?;
            Ok(ToolOutcome::with_flags(
                json!({
                    "task": task,
                    "batch_id": batch_res.batch_id,
                    "source_agent": source_agent,
                }),
                true,
                false,
                reminders_changed,
            ))
        }
        "batch_plan" => {
            let ops_val = args
                .get("ops")
                .ok_or_else(|| FaroError::Validation("missing required array 'ops'".into()))?;
            let ops: Vec<BatchOp> = serde_json::from_value(ops_val.clone())
                .map_err(|e| FaroError::Validation(format!("invalid ops payload: {e}")))?;
            let summary = args
                .get("summary")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("mcp:batch_plan");
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let strict = args
                .get("strict")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cal = HolidayCalendar::bundled();
            let res =
                PlanningEngine::execute_batch(db, ops, source_agent, summary, dry_run, strict, tz, &cal)?;
            let mutated = !dry_run && !res.applied_ids.is_empty();
            Ok(ToolOutcome::with_flags(
                to_val(res)?,
                mutated,
                false,
                mutated,
            ))
        }
        "create_list" => {
            let name = required_str(args, "name")?.to_string();
            let input = CreateListInput {
                folder_id: parse_opt_nonempty_str(args, "folder_id")?,
                name,
                color: parse_opt_nonempty_str(args, "color")?,
                icon: parse_opt_nonempty_str(args, "icon")?,
                sort_order: parse_opt_i64(args, "sort_order")?.unwrap_or(0),
            };
            let list = ListRepo::create_list(db, input)?;
            Ok(ToolOutcome::mutated(to_val(list)?))
        }
        "update_list" => {
            let list_id = required_str(args, "list_id")?;
            let obj = as_args_object(args)?;
            let input = UpdateListInput {
                folder_id: parse_double_opt_str(obj, "folder_id")?,
                name: parse_opt_str_raw(obj, "name")?,
                color: parse_double_opt_str(obj, "color")?,
                icon: parse_double_opt_str(obj, "icon")?,
                sort_order: parse_opt_i64(args, "sort_order")?,
            };
            let list = ListRepo::update_list(db, list_id, input)?;
            Ok(ToolOutcome::mutated(to_val(list)?))
        }
        "delete_list" => {
            let list_id = required_str(args, "list_id")?;
            ListRepo::delete_list(db, list_id)?;
            Ok(ToolOutcome::mutated(json!({
                "deleted": true,
                "list_id": list_id,
            })))
        }
        "create_habit" => {
            let name = required_str(args, "name")?.to_string();
            let section = match args.get("section") {
                None | Some(Value::Null) => HabitSection::Anytime,
                Some(Value::String(s)) => HabitSection::parse(&s.trim().to_ascii_lowercase())?,
                Some(_) => {
                    return Err(FaroError::Validation(
                        "section must be morning|afternoon|evening|anytime".into(),
                    ))
                }
            };
            let frequency = match args.get("frequency") {
                None | Some(Value::Null) => HabitFrequency::Daily,
                Some(v) => serde_json::from_value::<HabitFrequency>(v.clone())
                    .map_err(|e| FaroError::Validation(format!("invalid frequency: {e}")))?,
            };
            let target_count = match args.get("target_count") {
                None | Some(Value::Null) => 1u32,
                Some(Value::Number(n)) => {
                    let v = n.as_u64().ok_or_else(|| {
                        FaroError::Validation("target_count must be a positive integer".into())
                    })?;
                    u32::try_from(v).map_err(|_| {
                        FaroError::Validation("target_count exceeds valid range".into())
                    })?
                }
                Some(_) => {
                    return Err(FaroError::Validation(
                        "target_count must be a positive integer".into(),
                    ))
                }
            };
            let reminder_time = parse_opt_nonempty_str(args, "reminder_time")?;
            let reminders_changed = reminder_time.is_some();
            let input = CreateHabitInput {
                name,
                section,
                frequency,
                target_count,
                color: parse_opt_nonempty_str(args, "color")?,
                icon: parse_opt_nonempty_str(args, "icon")?,
                reminder_time,
                sort_order: parse_opt_i64(args, "sort_order")?.unwrap_or(0),
            };
            let habit = HabitRepo::create(db, input)?;
            Ok(ToolOutcome::with_flags(
                to_val(habit)?,
                true,
                false,
                reminders_changed,
            ))
        }
        "update_habit" => {
            let habit_id = required_str(args, "habit_id")?;
            let obj = as_args_object(args)?;
            let section = match obj.get("section") {
                None => None,
                Some(Value::String(s)) => {
                    Some(HabitSection::parse(&s.trim().to_ascii_lowercase())?)
                }
                Some(_) => {
                    return Err(FaroError::Validation(
                        "section must be morning|afternoon|evening|anytime".into(),
                    ))
                }
            };
            let frequency = match obj.get("frequency") {
                None => None,
                Some(v) => Some(
                    serde_json::from_value::<HabitFrequency>(v.clone())
                        .map_err(|e| FaroError::Validation(format!("invalid frequency: {e}")))?,
                ),
            };
            let target_count = match obj.get("target_count") {
                None => None,
                Some(Value::Number(n)) => {
                    let v = n.as_u64().ok_or_else(|| {
                        FaroError::Validation("target_count must be a positive integer".into())
                    })?;
                    Some(u32::try_from(v).map_err(|_| {
                        FaroError::Validation("target_count exceeds valid range".into())
                    })?)
                }
                Some(_) => {
                    return Err(FaroError::Validation(
                        "target_count must be a positive integer".into(),
                    ))
                }
            };
            let is_archived = parse_opt_bool(obj, "is_archived")?;
            let reminder_time = parse_double_opt_str(obj, "reminder_time")?;
            let reminders_changed = reminder_time.is_some() || is_archived.is_some();
            let input = UpdateHabitInput {
                name: parse_opt_str_raw(obj, "name")?,
                section,
                frequency,
                target_count,
                color: parse_double_opt_str(obj, "color")?,
                icon: parse_double_opt_str(obj, "icon")?,
                reminder_time,
                sort_order: parse_opt_i64(args, "sort_order")?,
            };
            let habit = HabitRepo::update_with_archived(db, habit_id, input, is_archived)?;
            Ok(ToolOutcome::with_flags(
                to_val(habit)?,
                true,
                false,
                reminders_changed,
            ))
        }
        "archive_habit" => {
            let habit_id = required_str(args, "habit_id")?;
            let obj = as_args_object(args)?;
            let archived = parse_opt_bool(obj, "archived")?.unwrap_or(true);
            let habit = HabitRepo::set_archived(db, habit_id, archived)?;
            Ok(ToolOutcome::with_flags(to_val(habit)?, true, false, true))
        }
        "checkin_habit" => {
            let habit_id = required_str(args, "habit_id")?;
            let delta = match args.get("delta") {
                None | Some(Value::Null) => 1i32,
                Some(Value::Number(n)) => {
                    let v = n.as_i64().ok_or_else(|| {
                        FaroError::Validation("delta must be an integer".into())
                    })?;
                    i32::try_from(v)
                        .map_err(|_| FaroError::Validation("delta exceeds valid range".into()))?
                }
                Some(_) => {
                    return Err(FaroError::Validation("delta must be an integer".into()));
                }
            };
            let status = HabitRepo::checkin(db, habit_id, &today, delta)?;
            Ok(ToolOutcome::mutated(to_val(status)?))
        }
        "create_wish" => {
            let obj = as_args_object(args)?;
            let title = required_str(args, "title")?.to_string();
            let tier = WishTier::parse(required_str(args, "tier")?)?;
            let cost = args
                .get("cost")
                .and_then(Value::as_i64)
                .ok_or_else(|| FaroError::Validation("missing required integer 'cost'".into()))?;
            if cost <= 0 {
                return Err(FaroError::Validation(
                    "wish cost must be a positive integer".into(),
                ));
            }
            let lock_t3 = parse_opt_bool(obj, "lock_t3")?.unwrap_or(false);
            if lock_t3 && tier != WishTier::T3 {
                return Err(FaroError::Validation(
                    "lock_t3 can only be set on tier 't3' wishes".into(),
                ));
            }
            let action_url = parse_opt_nonempty_str(args, "action_url")?;
            let wish = EconomyRepo::create_wish_and_maybe_lock(
                db,
                CreateWishInput {
                    tier,
                    title,
                    cost,
                    action_url,
                },
                lock_t3,
            )?;
            Ok(ToolOutcome::mutated(to_val(wish)?))
        }
        "update_wish" => {
            let wish_id = required_str(args, "wish_id")?;
            let obj = as_args_object(args)?;
            let tier = match obj.get("tier") {
                None => None,
                Some(Value::String(s)) => Some(WishTier::parse(s)?),
                Some(_) => {
                    return Err(FaroError::Validation(
                        "tier must be t1|t2|t3".into(),
                    ))
                }
            };
            let status = match obj.get("status") {
                None => None,
                Some(Value::String(s)) => Some(WishStatus::parse(s)?),
                Some(_) => {
                    return Err(FaroError::Validation(
                        "status must be active|locked_t3|redeemed|archived".into(),
                    ))
                }
            };
            let cost = parse_opt_i64(args, "cost")?;
            if let Some(c) = cost {
                if c <= 0 {
                    return Err(FaroError::Validation(
                        "wish cost must be a positive integer".into(),
                    ));
                }
            }
            let wish = EconomyRepo::update_wish(
                db,
                wish_id,
                UpdateWishInput {
                    tier,
                    title: parse_opt_str_raw(obj, "title")?,
                    cost,
                    status,
                    action_url: parse_double_opt_str(obj, "action_url")?,
                },
            )?;
            Ok(ToolOutcome::mutated(to_val(wish)?))
        }
        "delete_wish" => {
            let wish_id = required_str(args, "wish_id")?;
            EconomyRepo::delete_wish(db, wish_id)?;
            Ok(ToolOutcome::mutated(json!({
                "deleted": true,
                "wish_id": wish_id,
            })))
        }
        "redeem_wish" => {
            let wish_id = required_str(args, "wish_id")?;
            let res = EconomyRepo::redeem_wish(db, wish_id)?;
            Ok(ToolOutcome::mutated(to_val(res)?))
        }
        "upsert_memory" => {
            let topic = required_str(args, "topic")?;
            let summary = required_str(args, "summary")?;
            let mem = MemoryRepo::upsert_memory(db, topic, summary, source_agent)?;
            Ok(ToolOutcome::mutated(to_val(mem)?))
        }
        "update_memory" => {
            let memory_id = required_str(args, "memory_id")?;
            let obj = as_args_object(args)?;
            let topic = parse_opt_str_raw(obj, "topic")?;
            let summary = parse_opt_str_raw(obj, "summary")?;
            let muted = parse_opt_bool(obj, "muted")?;
            let mem = MemoryRepo::update_memory(db, memory_id, topic, summary, muted)?;
            Ok(ToolOutcome::mutated(to_val(mem)?))
        }
        "delete_memory" => {
            let memory_id = required_str(args, "memory_id")?;
            MemoryRepo::delete_memory(db, memory_id)?;
            Ok(ToolOutcome::mutated(json!({
                "deleted": true,
                "memory_id": memory_id,
            })))
        }
        "ingest_brain_dump" => {
            let obj = as_args_object(args)?;
            let resolve_immediately = parse_opt_bool(obj, "resolve_immediately")?.unwrap_or(false);
            let explicit_tasks: Option<Vec<CreateTaskInput>> = match args.get("tasks") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value::<Vec<CreateTaskInput>>(v.clone()).map_err(
                    |e| FaroError::Validation(format!("invalid tasks payload: {e}")),
                )?),
            };
            if let Some(dump_id) = args
                .get("dump_id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                let resolved = MemoryRepo::resolve_brain_dump(
                    db,
                    dump_id,
                    explicit_tasks,
                    tz,
                    source_agent,
                )?;
                return Ok(ToolOutcome::with_flags(
                    to_val(resolved)?,
                    true,
                    false,
                    true,
                ));
            }
            let raw_text = required_str(args, "raw_text")?;
            // Validate explicit_tasks completely before inserting the brain dump row so
            // invalid tasks never leave an orphaned brain dump while returning mutated = false.
            if let Some(ref tasks) = explicit_tasks {
                if tasks.is_empty() {
                    return Err(FaroError::Validation(
                        "explicit_tasks cannot be empty when resolving brain dump".into(),
                    ));
                }
                let cal = HolidayCalendar::bundled();
                let ops: Vec<BatchOp> = tasks.iter().cloned().map(BatchOp::Add).collect();
                let _ = PlanningEngine::execute_batch(
                    db,
                    ops,
                    source_agent,
                    "mcp:ingest_brain_dump:validate",
                    true,
                    false,
                    tz,
                    &cal,
                )?;
            }
            let dump_source = args.get("source").and_then(Value::as_str).unwrap_or("mcp");
            let dump = MemoryRepo::add_brain_dump(db, raw_text, dump_source)?;
            if explicit_tasks.is_some() || resolve_immediately {
                let resolved = MemoryRepo::resolve_brain_dump(
                    db,
                    &dump.id,
                    explicit_tasks,
                    tz,
                    source_agent,
                )?;
                Ok(ToolOutcome::with_flags(
                    to_val(resolved)?,
                    true,
                    false,
                    true,
                ))
            } else {
                Ok(ToolOutcome::mutated(json!({ "dump": dump })))
            }
        }
        "act_ai_inbox" => handle_act_ai_inbox(db, args),
        "undo_batch" => {
            let batch_id = parse_opt_nonempty_str(args, "batch_id")?;
            let undone = PlanningEngine::undo_batch(db, batch_id.as_deref())?;
            Ok(ToolOutcome::with_flags(
                to_val(undone)?,
                true,
                true,
                true,
            ))
        }
        _ => Err(FaroError::Validation(format!("unknown tool: {tool_name}"))),
    }
}

fn handle_list_ai_inbox(db: &FaroDb, args: &Value) -> Result<ToolOutcome> {
    let kind_raw = args
        .get("kind")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "all".to_string());
    if !matches!(kind_raw.as_str(), "all" | "request" | "dump" | "proposal") {
        return Err(FaroError::Validation(format!(
            "invalid kind '{kind_raw}': expected all|request|dump|proposal"
        )));
    }
    let status_opt = args
        .get("status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());
    let limit = match args.get("limit") {
        None | Some(Value::Null) => 50usize,
        Some(Value::Number(n)) => {
            let raw = n
                .as_i64()
                .ok_or_else(|| FaroError::Validation("limit must be an integer".into()))?;
            raw.clamp(1, 100) as usize
        }
        Some(_) => return Err(FaroError::Validation("limit must be an integer".into())),
    };

    if kind_raw == "all" {
        if let Some(ref st) = status_opt {
            let valid_any = st == "all"
                || AiRequestStatus::parse(st).is_ok()
                || AiProposalStatus::parse(st).is_ok();
            if !valid_any {
                return Err(FaroError::Validation(format!(
                    "invalid status filter '{st}'"
                )));
            }
        }
    }

    let filter_is_all = status_opt.as_deref().is_none_or(|s| s == "all");
    let requests = if kind_raw == "all" || kind_raw == "request" {
        match status_opt.as_deref() {
            Some(st) if !filter_is_all => {
                if kind_raw == "request" || AiRequestStatus::parse(st).is_ok() {
                    AiHubRepo::list_requests(db, Some(AiRequestKind::Request), Some(st), limit)?
                } else {
                    Vec::new()
                }
            }
            _ => AiHubRepo::list_requests(db, Some(AiRequestKind::Request), None, limit)?,
        }
    } else {
        Vec::new()
    };

    let dumps = if kind_raw == "all" || kind_raw == "dump" {
        match status_opt.as_deref() {
            Some(st) if !filter_is_all => {
                if kind_raw == "dump"
                    || matches!(st, "pending" | "processed" | "dismissed")
                {
                    let parsed = crate::memory::BrainDumpStatus::parse(st)?;
                    MemoryRepo::list_brain_dumps(db, true)?
                        .into_iter()
                        .filter(|d| d.status == parsed)
                        .take(limit)
                        .collect()
                } else {
                    Vec::new()
                }
            }
            _ => MemoryRepo::list_brain_dumps(db, true)?
                .into_iter()
                .take(limit)
                .collect(),
        }
    } else {
        Vec::new()
    };

    let proposals = if kind_raw == "all" || kind_raw == "proposal" {
        match status_opt.as_deref() {
            Some(st) if !filter_is_all => {
                if kind_raw == "proposal" || AiProposalStatus::parse(st).is_ok() {
                    AiHubRepo::list_proposals(db, Some(st), limit)?
                } else {
                    Vec::new()
                }
            }
            _ => AiHubRepo::list_proposals(db, None, limit)?,
        }
    } else {
        Vec::new()
    };

    let write_policy = AiHubRepo::get_write_policy(db)?;
    let last_seen = AiHubRepo::get_last_seen(db)?;

    Ok(ToolOutcome::read(json!({
        "write_policy": write_policy,
        "last_seen": last_seen,
        "requests": requests,
        "dumps": dumps,
        "proposals": proposals,
    })))
}

fn handle_act_ai_inbox(db: &FaroDb, args: &Value) -> Result<ToolOutcome> {
    let action = required_str(args, "action")?.to_ascii_lowercase();
    match action.as_str() {
        "claim" => {
            let request_id = required_str(args, "request_id")?;
            let req = AiHubRepo::claim_request(db, request_id)?;
            Ok(ToolOutcome::local_mutated(to_val(req)?))
        }
        "complete" => {
            let request_id = required_str(args, "request_id")?;
            let status = args
                .get("status")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("done");
            let result_summary = parse_opt_nonempty_str(args, "result_summary")?;
            let batch_id = parse_opt_nonempty_str(args, "batch_id")?;
            let req = AiHubRepo::complete_request(
                db,
                request_id,
                status,
                result_summary.as_deref(),
                batch_id.as_deref(),
            )?;
            Ok(ToolOutcome::local_mutated(to_val(req)?))
        }
        "propose" => {
            let tool = required_str(args, "tool")?;
            let tool_args = args
                .get("args")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !tool_args.is_object() {
                return Err(FaroError::Validation(
                    "act_ai_inbox 'args' must be a JSON object".into(),
                ));
            }
            let request_id = parse_opt_nonempty_str(args, "request_id")?;
            let summary = parse_opt_nonempty_str(args, "summary")?;
            let payload = queue_tool_proposal(
                db,
                request_id.as_deref(),
                tool,
                &tool_args,
                summary.as_deref(),
            )?;
            Ok(ToolOutcome::local_mutated(payload))
        }
        other => Err(FaroError::Validation(format!(
            "invalid act_ai_inbox action '{other}': expected claim|complete|propose"
        ))),
    }
}

fn queue_tool_proposal(
    db: &FaroDb,
    request_id: Option<&str>,
    tool_name: &str,
    args: &Value,
    summary_override: Option<&str>,
) -> Result<Value> {
    pre_validate_for_proposal(db, tool_name, args)?;
    let expected = ai_hub::capture_expected_state(db, tool_name, args);
    let summary = summary_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| summarize_proposal(tool_name, args));
    let proposal = AiHubRepo::queue_proposal(db, request_id, tool_name, args, &summary, expected)?;
    Ok(json!({
        "queued": true,
        "proposal_id": proposal.id,
        "status": proposal.status,
        "tool": proposal.tool,
        "summary": proposal.summary,
    }))
}

fn pre_validate_for_proposal(db: &FaroDb, tool_name: &str, args: &Value) -> Result<()> {
    if !is_proposal_replayable_tool(tool_name) {
        return Err(FaroError::Validation(format!(
            "tool '{tool_name}' cannot be queued as an AI proposal"
        )));
    }
    let obj = as_args_object(args)?;
    let tz = args
        .get("tz")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_TZ);
    if args.get("tz").is_some_and(|v| !v.is_null() && !v.is_string()) {
        return Err(FaroError::Validation("tz must be a string".into()));
    }
    if let Some(date_val) = args.get("date") {
        if !date_val.is_null() {
            let raw = date_val
                .as_str()
                .ok_or_else(|| FaroError::Validation("date must be a YYYY-MM-DD string".into()))?;
            let _ = resolve_date_arg(Some(raw), tz)?;
        }
    }

    match tool_name {
        "update_settings" => {
            let _ = validate_update_settings_args(db, args)?;
        }
        "reset_settings" => {
            let section = required_str(args, "section")?;
            if FORBIDDEN_SETTING_KEYS.contains(&section) {
                return Err(FaroError::Validation(format!(
                    "setting section '{section}' is read-only or forbidden via MCP"
                )));
            }
            if !matches!(
                section,
                "theme" | "local_appearance" | "preferences" | "reminder_settings" | "all"
            ) {
                return Err(FaroError::Validation(format!(
                    "invalid section '{section}': expected theme|local_appearance|preferences|reminder_settings|all"
                )));
            }
        }
        "create_task" => {
            let _ = parse_create_task_args(args, tz)?;
        }
        "update_task" => {
            let _ = parse_update_task_args(args)?;
        }
        "delete_task" | "restore_task" => {
            let _ = required_str(args, "task_id")?;
        }
        "complete_task" => {
            let _ = required_str(args, "task_id")?;
            let _ = parse_opt_nonempty_str(args, "occurrence_key")?;
            let _ = parse_opt_bool(obj, "claim_reward")?;
        }
        "diagnose_task" => {
            let _ = required_str(args, "task_id")?;
            let action_raw = required_str(args, "action")?;
            let _ = DiagnoseAction::parse(action_raw)?;
            let _ = parse_opt_str_raw(obj, "detail")?;
        }
        "attach_prep_draft" => {
            let _ = required_str(args, "task_id")?;
            let _ = parse_double_opt_str(obj, "micro_step_0")?;
            let _ = parse_double_opt_str(obj, "prep_draft_md")?;
            if let Some(v) = obj.get("resistance_level") {
                if !v.is_null() {
                    let s = v.as_str().ok_or_else(|| {
                        FaroError::Validation("resistance_level must be l1|l2|l3".into())
                    })?;
                    let _ = ResistanceLevel::parse(s)?;
                }
            }
        }
        "batch_plan" => {
            let ops_val = obj
                .get("ops")
                .ok_or_else(|| FaroError::Validation("missing required array 'ops'".into()))?;
            let _: Vec<BatchOp> = serde_json::from_value(ops_val.clone())
                .map_err(|e| FaroError::Validation(format!("invalid ops payload: {e}")))?;
            let _ = parse_opt_bool(obj, "dry_run")?;
            let _ = parse_opt_bool(obj, "strict")?;
        }
        "create_list" => {
            let _ = required_str(args, "name")?;
            let _ = parse_opt_nonempty_str(args, "folder_id")?;
            let _ = parse_opt_nonempty_str(args, "color")?;
            let _ = parse_opt_nonempty_str(args, "icon")?;
            let _ = parse_opt_i64(args, "sort_order")?;
        }
        "update_list" => {
            let _ = required_str(args, "list_id")?;
            let _ = parse_double_opt_str(obj, "folder_id")?;
            let _ = parse_opt_str_raw(obj, "name")?;
            let _ = parse_double_opt_str(obj, "color")?;
            let _ = parse_double_opt_str(obj, "icon")?;
            let _ = parse_opt_i64(args, "sort_order")?;
        }
        "delete_list" => {
            let _ = required_str(args, "list_id")?;
        }
        "create_habit" => {
            let _ = required_str(args, "name")?;
            if let Some(v) = obj.get("section") {
                if !v.is_null() {
                    let s = v.as_str().ok_or_else(|| {
                        FaroError::Validation(
                            "section must be morning|afternoon|evening|anytime".into(),
                        )
                    })?;
                    let _ = HabitSection::parse(&s.trim().to_ascii_lowercase())?;
                }
            }
            if let Some(v) = obj.get("frequency") {
                if !v.is_null() {
                    let _: HabitFrequency = serde_json::from_value(v.clone())
                        .map_err(|e| FaroError::Validation(format!("invalid frequency: {e}")))?;
                }
            }
            if let Some(v) = obj.get("target_count") {
                if !v.is_null() {
                    let n = v.as_u64().ok_or_else(|| {
                        FaroError::Validation("target_count must be a positive integer".into())
                    })?;
                    let _ = u32::try_from(n).map_err(|_| {
                        FaroError::Validation("target_count exceeds valid range".into())
                    })?;
                }
            }
            let _ = parse_opt_nonempty_str(args, "reminder_time")?;
            let _ = parse_opt_nonempty_str(args, "color")?;
            let _ = parse_opt_nonempty_str(args, "icon")?;
            let _ = parse_opt_i64(args, "sort_order")?;
        }
        "update_habit" => {
            let _ = required_str(args, "habit_id")?;
            if let Some(v) = obj.get("section") {
                let s = v.as_str().ok_or_else(|| {
                    FaroError::Validation(
                        "section must be morning|afternoon|evening|anytime".into(),
                    )
                })?;
                let _ = HabitSection::parse(&s.trim().to_ascii_lowercase())?;
            }
            if let Some(v) = obj.get("frequency") {
                let _: HabitFrequency = serde_json::from_value(v.clone())
                    .map_err(|e| FaroError::Validation(format!("invalid frequency: {e}")))?;
            }
            if let Some(v) = obj.get("target_count") {
                let n = v.as_u64().ok_or_else(|| {
                    FaroError::Validation("target_count must be a positive integer".into())
                })?;
                let _ = u32::try_from(n).map_err(|_| {
                    FaroError::Validation("target_count exceeds valid range".into())
                })?;
            }
            let _ = parse_opt_bool(obj, "is_archived")?;
            let _ = parse_double_opt_str(obj, "reminder_time")?;
            let _ = parse_double_opt_str(obj, "color")?;
            let _ = parse_double_opt_str(obj, "icon")?;
            let _ = parse_opt_str_raw(obj, "name")?;
            let _ = parse_opt_i64(args, "sort_order")?;
        }
        "archive_habit" => {
            let _ = required_str(args, "habit_id")?;
            let _ = parse_opt_bool(obj, "archived")?;
        }
        "checkin_habit" => {
            let _ = required_str(args, "habit_id")?;
            if let Some(v) = obj.get("delta") {
                if !v.is_null() {
                    let n = v
                        .as_i64()
                        .ok_or_else(|| FaroError::Validation("delta must be an integer".into()))?;
                    let _ = i32::try_from(n)
                        .map_err(|_| FaroError::Validation("delta exceeds valid range".into()))?;
                }
            }
        }
        "create_wish" => {
            let _ = required_str(args, "title")?;
            let tier = WishTier::parse(required_str(args, "tier")?)?;
            let cost = args
                .get("cost")
                .and_then(Value::as_i64)
                .ok_or_else(|| FaroError::Validation("missing required integer 'cost'".into()))?;
            if cost <= 0 {
                return Err(FaroError::Validation(
                    "wish cost must be a positive integer".into(),
                ));
            }
            let lock_t3 = parse_opt_bool(obj, "lock_t3")?.unwrap_or(false);
            if lock_t3 && tier != WishTier::T3 {
                return Err(FaroError::Validation(
                    "lock_t3 can only be set on tier 't3' wishes".into(),
                ));
            }
            let _ = parse_opt_nonempty_str(args, "action_url")?;
        }
        "update_wish" => {
            let _ = required_str(args, "wish_id")?;
            if let Some(v) = obj.get("tier") {
                let s = v
                    .as_str()
                    .ok_or_else(|| FaroError::Validation("tier must be t1|t2|t3".into()))?;
                let _ = WishTier::parse(s)?;
            }
            if let Some(v) = obj.get("status") {
                let s = v.as_str().ok_or_else(|| {
                    FaroError::Validation(
                        "status must be active|locked_t3|redeemed|archived".into(),
                    )
                })?;
                let _ = WishStatus::parse(s)?;
            }
            if let Some(cost) = parse_opt_i64(args, "cost")? {
                if cost <= 0 {
                    return Err(FaroError::Validation(
                        "wish cost must be a positive integer".into(),
                    ));
                }
            }
            let _ = parse_opt_str_raw(obj, "title")?;
            let _ = parse_double_opt_str(obj, "action_url")?;
        }
        "delete_wish" | "redeem_wish" => {
            let _ = required_str(args, "wish_id")?;
        }
        "upsert_memory" => {
            let _ = required_str(args, "topic")?;
            let _ = required_str(args, "summary")?;
        }
        "update_memory" => {
            let _ = required_str(args, "memory_id")?;
            let _ = parse_opt_str_raw(obj, "topic")?;
            let _ = parse_opt_str_raw(obj, "summary")?;
            let _ = parse_opt_bool(obj, "muted")?;
        }
        "delete_memory" => {
            let _ = required_str(args, "memory_id")?;
        }
        "ingest_brain_dump" => {
            let _ = parse_opt_bool(obj, "resolve_immediately")?;
            let explicit_tasks: Option<Vec<CreateTaskInput>> = match args.get("tasks") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value::<Vec<CreateTaskInput>>(v.clone()).map_err(
                    |e| FaroError::Validation(format!("invalid tasks payload: {e}")),
                )?),
            };
            if let Some(ref tasks) = explicit_tasks {
                if tasks.is_empty() {
                    return Err(FaroError::Validation(
                        "explicit_tasks cannot be empty when resolving brain dump".into(),
                    ));
                }
            }
            let has_dump_id = args
                .get("dump_id")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty());
            if !has_dump_id {
                let _ = required_str(args, "raw_text")?;
            }
        }
        "undo_batch" => {
            let _ = parse_opt_nonempty_str(args, "batch_id")?;
        }
        other => {
            return Err(FaroError::Validation(format!(
                "tool '{other}' cannot be queued as an AI proposal"
            )));
        }
    }
    Ok(())
}

fn summarize_proposal(tool_name: &str, args: &Value) -> String {
    let pick = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    match tool_name {
        "create_task" => format!("创建任务：{}", pick("title").unwrap_or("未命名")),
        "update_task" => format!("更新任务：{}", pick("title").or_else(|| pick("task_id")).unwrap_or("")),
        "delete_task" => format!("删除任务：{}", pick("task_id").unwrap_or("")),
        "restore_task" => format!("恢复任务：{}", pick("task_id").unwrap_or("")),
        "complete_task" => format!("完成任务：{}", pick("task_id").unwrap_or("")),
        "diagnose_task" => format!("诊断任务：{}", pick("action").unwrap_or("")),
        "attach_prep_draft" => format!("补充准备草案：{}", pick("task_id").unwrap_or("")),
        "batch_plan" => {
            let count = args.get("ops").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
            format!("批量规划：{count} 项操作")
        }
        "update_settings" => {
            let sections: Vec<&str> = ["theme", "local_appearance", "preferences", "reminder_settings", "autostart"]
                .into_iter()
                .filter(|k| args.get(*k).is_some())
                .collect();
            format!("更新设置：{}", sections.join(", "))
        }
        "reset_settings" => format!("重置设置：{}", pick("section").unwrap_or("all")),
        "create_list" => format!("创建清单：{}", pick("name").unwrap_or("")),
        "update_list" => format!("更新清单：{}", pick("name").or_else(|| pick("list_id")).unwrap_or("")),
        "delete_list" => format!("删除清单：{}", pick("list_id").unwrap_or("")),
        "create_habit" => format!("创建习惯：{}", pick("name").unwrap_or("")),
        "update_habit" => format!("更新习惯：{}", pick("name").or_else(|| pick("habit_id")).unwrap_or("")),
        "archive_habit" => format!("归档习惯：{}", pick("habit_id").unwrap_or("")),
        "checkin_habit" => format!("习惯打卡：{}", pick("habit_id").unwrap_or("")),
        "create_wish" => format!("创建心愿：{}", pick("title").unwrap_or("")),
        "update_wish" => format!("更新心愿：{}", pick("title").or_else(|| pick("wish_id")).unwrap_or("")),
        "delete_wish" => format!("删除心愿：{}", pick("wish_id").unwrap_or("")),
        "redeem_wish" => format!("兑换心愿：{}", pick("wish_id").unwrap_or("")),
        "upsert_memory" => format!("保存记忆：{}", pick("topic").unwrap_or("")),
        "update_memory" => format!("更新记忆：{}", pick("topic").or_else(|| pick("memory_id")).unwrap_or("")),
        "delete_memory" => format!("删除记忆：{}", pick("memory_id").unwrap_or("")),
        "ingest_brain_dump" => "整理脑暴倾倒".to_string(),
        "undo_batch" => format!("撤销批次：{}", pick("batch_id").unwrap_or("最近一批")),
        other => format!("执行工具：{other}"),
    }
}

struct ValidatedSettingsPatch {
    autostart_req: Option<bool>,
    before_theme: Option<ThemeConfig>,
    next_theme: Option<ThemeConfig>,
    before_local: Option<LocalAppearanceConfig>,
    next_local: Option<LocalAppearanceConfig>,
    before_prefs: Option<AppPreferences>,
    next_prefs: Option<AppPreferences>,
    before_rem: Option<DeviceReminderSettings>,
    next_rem: Option<DeviceReminderSettings>,
    import_sound_path: Option<String>,
}

fn validate_update_settings_args(db: &FaroDb, args: &Value) -> Result<ValidatedSettingsPatch> {
    let obj = as_args_object(args)?;

    for key in obj.keys() {
        let allowed = matches!(
            key.as_str(),
            "theme"
                | "local_appearance"
                | "preferences"
                | "reminder_settings"
                | "autostart"
                | "source_agent"
        );
        if !allowed {
            if FORBIDDEN_SETTING_KEYS.contains(&key.as_str()) {
                return Err(FaroError::Validation(format!(
                    "setting '{key}' is read-only or forbidden via MCP"
                )));
            }
            return Err(FaroError::Validation(format!(
                "unknown or forbidden setting key '{key}'"
            )));
        }
    }

    let autostart_req = parse_opt_bool(obj, "autostart")?;
    let has_theme = obj.contains_key("theme");
    let has_local = obj.contains_key("local_appearance");
    let has_prefs = obj.contains_key("preferences");
    let has_rem = obj.contains_key("reminder_settings");

    if !has_theme && !has_local && !has_prefs && !has_rem && autostart_req.is_none() {
        return Err(FaroError::Validation(
            "update_settings requires at least one of: theme, local_appearance, preferences, reminder_settings, autostart".into(),
        ));
    }

    let mut before_theme: Option<ThemeConfig> = None;
    let mut next_theme: Option<ThemeConfig> = None;
    if let Some(patch_val) = obj.get("theme") {
        let patch_obj = require_object(patch_val, "theme")?;
        validate_theme_patch_keys(patch_obj)?;
        let current = ThemeRepo::load_theme(db)?;
        let mut merged = to_val(&current)?;
        merge_json_object(&mut merged, patch_obj);
        let parsed: ThemeConfig = serde_json::from_value(merged)
            .map_err(|e| FaroError::Validation(format!("invalid theme patch: {e}")))?;
        next_theme = Some(parsed.normalized()?);
        before_theme = Some(current);
    }

    let mut before_local: Option<LocalAppearanceConfig> = None;
    let mut next_local: Option<LocalAppearanceConfig> = None;
    if let Some(patch_val) = obj.get("local_appearance") {
        let patch_obj = require_object(patch_val, "local_appearance")?;
        validate_local_appearance_patch_keys(patch_obj)?;
        let current = ThemeRepo::load_local_appearance(db)?;
        let mut merged = to_val(&current)?;
        merge_json_object(&mut merged, patch_obj);
        if let Some(ws) = merged.get_mut("widget_styles").and_then(Value::as_object_mut) {
            ws.retain(|_, v| !v.is_null());
        }
        let parsed: LocalAppearanceConfig = serde_json::from_value(merged)
            .map_err(|e| FaroError::Validation(format!("invalid local_appearance patch: {e}")))?;
        next_local = Some(parsed.normalized()?);
        before_local = Some(current);
    }

    let mut before_prefs: Option<AppPreferences> = None;
    let mut next_prefs: Option<AppPreferences> = None;
    if let Some(patch_val) = obj.get("preferences") {
        let patch_obj = require_object(patch_val, "preferences")?;
        validate_struct_patch_keys(patch_obj, &to_val(AppPreferences::default())?, "preferences")?;
        let current = SettingsRepo::load_preferences(db)?;
        let mut merged = to_val(&current)?;
        merge_json_object(&mut merged, patch_obj);
        let parsed: AppPreferences = serde_json::from_value(merged)
            .map_err(|e| FaroError::Validation(format!("invalid preferences patch: {e}")))?;
        next_prefs = Some(parsed.normalized()?);
        before_prefs = Some(current);
    }

    let mut before_rem: Option<DeviceReminderSettings> = None;
    let mut next_rem: Option<DeviceReminderSettings> = None;
    let mut import_sound_path: Option<String> = None;
    if let Some(patch_val) = obj.get("reminder_settings") {
        let mut patch_obj = require_object(patch_val, "reminder_settings")?.clone();
        if let Some(val) = patch_obj.remove("import_custom_sound_path") {
            match val {
                Value::Null => {}
                Value::String(s) => {
                    let trimmed = SettingsRepo::validate_local_import_path(&s)?;
                    import_sound_path = Some(trimmed.to_string());
                }
                _ => {
                    return Err(FaroError::Validation(
                        "import_custom_sound_path must be a string".into(),
                    ))
                }
            }
        }
        validate_struct_patch_keys(
            &patch_obj,
            &to_val(DeviceReminderSettings::default())?,
            "reminder_settings",
        )?;
        let current = SettingsRepo::load_device_reminder_settings(db)?;
        let mut merged = to_val(&current)?;
        merge_json_object(&mut merged, &patch_obj);
        let parsed: DeviceReminderSettings = serde_json::from_value(merged)
            .map_err(|e| FaroError::Validation(format!("invalid reminder_settings patch: {e}")))?;
        next_rem = Some(parsed.normalized()?);
        before_rem = Some(current);
    }

    Ok(ValidatedSettingsPatch {
        autostart_req,
        before_theme,
        next_theme,
        before_local,
        next_local,
        before_prefs,
        next_prefs,
        before_rem,
        next_rem,
        import_sound_path,
    })
}

fn handle_get_settings(db: &FaroDb, args: &Value, host: &dyn McpHostOps) -> Result<ToolOutcome> {
    let sections: Vec<String> = match args.get("sections") {
        None | Some(Value::Null) => READ_SETTINGS_SECTIONS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let name = item.as_str().map(str::trim).ok_or_else(|| {
                    FaroError::Validation("sections entries must be strings".into())
                })?;
                if !READ_SETTINGS_SECTIONS.contains(&name) {
                    if FORBIDDEN_SETTING_KEYS.contains(&name) {
                        return Err(FaroError::Validation(format!(
                            "setting section '{name}' is forbidden via MCP"
                        )));
                    }
                    return Err(FaroError::Validation(format!(
                        "unknown settings section '{name}'"
                    )));
                }
                if !out.iter().any(|existing: &String| existing == name) {
                    out.push(name.to_string());
                }
            }
            out
        }
        Some(_) => {
            return Err(FaroError::Validation(
                "sections must be an array of section names".into(),
            ))
        }
    };

    let mut result = Map::new();
    for section in sections {
        match section.as_str() {
            "theme" => {
                result.insert("theme".into(), to_val(ThemeRepo::load_theme(db)?)?);
            }
            "local_appearance" => {
                result.insert(
                    "local_appearance".into(),
                    to_val(ThemeRepo::load_local_appearance(db)?)?,
                );
            }
            "preferences" => {
                result.insert(
                    "preferences".into(),
                    to_val(SettingsRepo::load_preferences(db)?)?,
                );
            }
            "reminder_settings" => {
                result.insert(
                    "reminder_settings".into(),
                    to_val(SettingsRepo::load_device_reminder_settings(db)?)?,
                );
            }
            "ai_provider_public" => {
                result.insert(
                    "ai_provider_public".into(),
                    to_val(AiProviderRepo::load_public(db)?)?,
                );
            }
            "autostart" => {
                result.insert("autostart".into(), json!(host.get_autostart()?));
            }
            _ => unreachable!(),
        }
    }
    if let Some(val) = args.get("include_catalog") {
        match val {
            Value::Null | Value::Bool(false) => {}
            Value::Bool(true) => {
                result.insert("catalog".into(), to_val(settings_catalog())?);
            }
            _ => {
                return Err(FaroError::Validation(
                    "include_catalog must be a boolean".into(),
                ));
            }
        }
    }
    Ok(ToolOutcome::read(Value::Object(result)))
}

fn handle_update_settings(
    db: &FaroDb,
    args: &Value,
    source_agent: &str,
    host: &dyn McpHostOps,
) -> Result<ToolOutcome> {
    let ValidatedSettingsPatch {
        autostart_req,
        before_theme,
        next_theme,
        before_local,
        next_local,
        before_prefs,
        next_prefs,
        before_rem,
        mut next_rem,
        import_sound_path,
    } = validate_update_settings_args(db, args)?;

    // Import custom sound path (if requested) and validate returned filename before DB or OS mutation.
    if let Some(ref src_path) = import_sound_path {
        let (file_name, display_name) = host.import_custom_sound_from_path(src_path)?;
        let validated_file = SettingsRepo::validate_custom_sound_filename(&file_name)?;
        let cleaned_name = {
            let t = display_name.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        };
        if let Some(ref mut rem) = next_rem {
            rem.custom_sound_file = Some(validated_file);
            rem.custom_sound_name = cleaned_name;
            *rem = rem.normalized()?;
        }
    }

    let touches_sqlite =
        next_theme.is_some() || next_local.is_some() || next_prefs.is_some() || next_rem.is_some();
    let mut updated_sections = Vec::new();
    if next_theme.is_some() {
        updated_sections.push("theme");
    }
    if next_local.is_some() {
        updated_sections.push("local_appearance");
    }
    if next_prefs.is_some() {
        updated_sections.push("preferences");
    }
    if next_rem.is_some() {
        updated_sections.push("reminder_settings");
    }
    if autostart_req.is_some() {
        updated_sections.push("autostart");
    }

    let appearance_changed = next_theme.is_some() || next_local.is_some();
    let reminders_changed = next_prefs.is_some() || next_rem.is_some();

    if !touches_sqlite {
        let mut out = Map::new();
        out.insert("batch_id".into(), Value::Null);
        out.insert("source_agent".into(), json!(source_agent));
        out.insert("updated_sections".into(), json!(updated_sections));
        if let Some(enabled) = autostart_req {
            let actual = host.set_autostart(enabled)?;
            out.insert("autostart".into(), json!(actual));
        }
        return Ok(ToolOutcome::with_all_flags(
            Value::Object(out),
            true,
            false,
            false,
            false,
        ));
    }

    let summary = format!("mcp:update_settings:{}", updated_sections.join(","));
    let now = Utc::now().timestamp_millis();
    let device_id = db.device_id().to_string();
    let mut next_hlc_val = db.peek_next_hlc();
    let mut last_used_hlc: Option<i64> = None;
    let mut alloc_hlc = || {
        let h = next_hlc_val;
        next_hlc_val += 1;
        last_used_hlc = Some(h);
        h
    };

    // Execute undo batch insert, all touched SQLite saves, and final host.set_autostart
    // inside ONE immediate transaction so any failure rolls back with zero phantom
    // batch_undo_logs, zero sync_ops, and zero HLC advancement.
    let sync_changed = next_theme.is_some() || next_prefs.is_some();
    let out = db.with_immediate_tx(|tx| {
        let batch_id = batch::record_settings_undo_batch_in_tx(
            tx,
            source_agent,
            &summary,
            before_theme,
            before_local,
            before_prefs,
            before_rem,
        )?;
        let mut out = Map::new();
        out.insert("batch_id".into(), json!(batch_id));
        out.insert("source_agent".into(), json!(source_agent));
        out.insert("updated_sections".into(), json!(updated_sections));

        if let Some(theme) = next_theme {
            let saved = ThemeRepo::save_theme_in_tx(tx, &device_id, alloc_hlc(), &theme, now)?;
            out.insert("theme".into(), to_val(saved)?);
        }
        if let Some(local) = next_local {
            let saved = ThemeRepo::save_local_appearance_in_tx(tx, &local, now)?;
            out.insert("local_appearance".into(), to_val(saved)?);
        }
        if let Some(prefs) = next_prefs {
            let saved =
                SettingsRepo::save_preferences_in_tx(tx, &device_id, alloc_hlc(), &prefs, now)?;
            out.insert("preferences".into(), to_val(saved)?);
        }
        if let Some(rem) = next_rem {
            let saved = SettingsRepo::save_device_reminder_settings_in_tx(tx, &rem, now)?;
            out.insert("reminder_settings".into(), to_val(saved)?);
        }
        if let Some(enabled) = autostart_req {
            let actual = host.set_autostart(enabled)?;
            out.insert("autostart".into(), json!(actual));
        }
        Ok(out)
    })?;
    if let Some(last) = last_used_hlc {
        db.commit_hlc(last);
    }

    Ok(ToolOutcome::with_all_flags(
        Value::Object(out),
        true,
        sync_changed,
        appearance_changed,
        reminders_changed,
    ))
}

fn handle_reset_settings(db: &FaroDb, args: &Value, source_agent: &str) -> Result<ToolOutcome> {
    let section = required_str(args, "section")?;
    let (reset_theme, reset_local, reset_prefs, reset_rem) = match section {
        "theme" => (true, false, false, false),
        "local_appearance" => (false, true, false, false),
        "preferences" => (false, false, true, false),
        "reminder_settings" => (false, false, false, true),
        "all" => (true, true, true, true),
        other => {
            if FORBIDDEN_SETTING_KEYS.contains(&other) {
                return Err(FaroError::Validation(format!(
                    "setting section '{other}' is read-only or forbidden via MCP"
                )));
            }
            return Err(FaroError::Validation(format!(
                "invalid section '{other}': expected theme|local_appearance|preferences|reminder_settings|all"
            )));
        }
    };

    let before_theme = if reset_theme {
        Some(ThemeRepo::load_theme(db)?)
    } else {
        None
    };
    let before_local = if reset_local {
        Some(ThemeRepo::load_local_appearance(db)?)
    } else {
        None
    };
    let before_prefs = if reset_prefs {
        Some(SettingsRepo::load_preferences(db)?)
    } else {
        None
    };
    let before_rem = if reset_rem {
        Some(SettingsRepo::load_device_reminder_settings(db)?)
    } else {
        None
    };

    let summary = format!("mcp:reset_settings:{section}");
    let now = Utc::now().timestamp_millis();
    let device_id = db.device_id().to_string();
    let mut next_hlc_val = db.peek_next_hlc();
    let mut last_used_hlc: Option<i64> = None;
    let mut alloc_hlc = || {
        let h = next_hlc_val;
        next_hlc_val += 1;
        last_used_hlc = Some(h);
        h
    };

    let out = db.with_immediate_tx(|tx| {
        let batch_id = batch::record_settings_undo_batch_in_tx(
            tx,
            source_agent,
            &summary,
            before_theme,
            before_local,
            before_prefs,
            before_rem,
        )?;

        let mut out = Map::new();
        out.insert("section".into(), json!(section));
        out.insert("batch_id".into(), json!(batch_id));
        out.insert("source_agent".into(), json!(source_agent));

        if reset_theme {
            let saved = ThemeRepo::save_theme_in_tx(
                tx,
                &device_id,
                alloc_hlc(),
                &ThemeConfig::default(),
                now,
            )?;
            out.insert("theme".into(), to_val(saved)?);
        }
        if reset_local {
            let saved = ThemeRepo::save_local_appearance_in_tx(
                tx,
                &LocalAppearanceConfig::default(),
                now,
            )?;
            out.insert("local_appearance".into(), to_val(saved)?);
        }
        if reset_prefs {
            let saved = SettingsRepo::save_preferences_in_tx(
                tx,
                &device_id,
                alloc_hlc(),
                &AppPreferences::default(),
                now,
            )?;
            out.insert("preferences".into(), to_val(saved)?);
        }
        if reset_rem {
            let saved = SettingsRepo::save_device_reminder_settings_in_tx(
                tx,
                &DeviceReminderSettings::default(),
                now,
            )?;
            out.insert("reminder_settings".into(), to_val(saved)?);
        }
        Ok(out)
    })?;
    if let Some(last) = last_used_hlc {
        db.commit_hlc(last);
    }

    Ok(ToolOutcome::with_all_flags(
        Value::Object(out),
        true,
        reset_theme || reset_prefs,
        reset_theme || reset_local,
        reset_prefs || reset_rem,
    ))
}

fn parse_create_task_args(args: &Value, tz: &str) -> Result<(CreateTaskInput, Vec<String>)> {
    let title = required_str(args, "title")?.to_string();
    let priority = match args.get("priority") {
        None | Some(Value::Null) => Priority::None,
        Some(v) => parse_priority_val(v)?,
    };
    let quadrant_override = match args.get("quadrant_override") {
        None | Some(Value::Null) => None,
        Some(v) => Some(parse_quadrant_val(v)?),
    };
    let resistance_level = match args.get("resistance_level") {
        None | Some(Value::Null) => ResistanceLevel::L1,
        Some(Value::String(raw)) => ResistanceLevel::parse(raw)?,
        Some(_) => {
            return Err(FaroError::Validation(
                "resistance_level must be l1|l2|l3".into(),
            ))
        }
    };
    let tags = parse_opt_string_array(args.get("tags"), "tags")?;
    let reminders = match args.get("reminders") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => parse_reminders_arg(v)?,
    };
    let subtask_titles = parse_opt_string_array(args.get("subtasks"), "subtasks")?
        .into_iter()
        .map(|s| {
            let trimmed = s.trim().to_string();
            if trimmed.is_empty() {
                return Err(FaroError::Validation(
                    "subtask title cannot be empty".into(),
                ));
            }
            Ok(trimmed)
        })
        .collect::<Result<Vec<_>>>()?;

    let input = CreateTaskInput {
        title,
        notes_md: args
            .get("notes_md")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        list_id: parse_opt_nonempty_str(args, "list_id")?,
        parent_task_id: parse_opt_nonempty_str(args, "parent_task_id")?,
        priority,
        quadrant_override,
        start_date: parse_opt_nonempty_str(args, "start_date")?,
        end_date: parse_opt_nonempty_str(args, "end_date")?,
        start_at: parse_opt_i64(args, "start_at")?,
        end_at: parse_opt_i64(args, "end_at")?,
        is_all_day: args
            .get("is_all_day")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        timezone: Some(tz.to_string()),
        recurrence_rule_json: parse_opt_nonempty_str(args, "recurrence_rule_json")?,
        resistance_level,
        micro_step_0: parse_opt_nonempty_str(args, "micro_step_0")?,
        prep_draft_md: parse_opt_nonempty_str(args, "prep_draft_md")?,
        waiting_reason: parse_opt_nonempty_str(args, "waiting_reason")?,
        reminder_message: parse_opt_nonempty_str(args, "reminder_message")?,
        tags,
        reminders,
        ..Default::default()
    };
    Ok((input, subtask_titles))
}

fn handle_create_task(
    db: &FaroDb,
    args: &Value,
    tz: &str,
    source_agent: &str,
) -> Result<ToolOutcome> {
    let (input, subtask_titles) = parse_create_task_args(args, tz)?;
    let reminders_changed = !input.reminders.is_empty()
        || input.start_date.is_some()
        || input.start_at.is_some()
        || input.reminder_message.is_some();

    let cal = HolidayCalendar::bundled();
    let summary = format!("mcp:create_task:{}", input.title.trim());
    let (batch_id, id, subtask_ids) = batch::execute_create_task_with_subtasks(
        db,
        input,
        subtask_titles,
        source_agent,
        &summary,
        tz,
        &cal,
    )?;
    let task = TaskRepo::get(db, &id)?;
    let mut subtasks = Vec::with_capacity(subtask_ids.len());
    for sid in &subtask_ids {
        subtasks.push(TaskRepo::get(db, sid)?);
    }

    let out = json!({
        "task": task,
        "subtasks": subtasks,
        "batch_id": batch_id,
        "source_agent": source_agent,
    });

    Ok(ToolOutcome::with_flags(
        out,
        true,
        false,
        reminders_changed,
    ))
}

fn parse_update_task_args(args: &Value) -> Result<(&str, UpdateTaskInput)> {
    let task_id = required_str(args, "task_id")?;
    let obj = as_args_object(args)?;

    let priority = match obj.get("priority") {
        None => None,
        Some(v) => Some(parse_priority_val(v)?),
    };
    let quadrant_override = match obj.get("quadrant_override") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(v) => Some(Some(parse_quadrant_val(v)?)),
    };
    let resistance_level = match obj.get("resistance_level") {
        None => None,
        Some(Value::String(s)) => Some(ResistanceLevel::parse(s)?),
        Some(_) => {
            return Err(FaroError::Validation(
                "resistance_level must be l1|l2|l3".into(),
            ))
        }
    };
    let tags = match obj.get("tags") {
        None => None,
        Some(Value::Null) => {
            return Err(FaroError::Validation(
                "tags must be an array of strings (use [] to clear tags)".into(),
            ))
        }
        Some(v) => Some(parse_opt_string_array(Some(v), "tags")?),
    };
    let reminders = match obj.get("reminders") {
        None => None,
        Some(v) => Some(parse_reminders_arg(v)?),
    };

    let patch = UpdateTaskInput {
        title: parse_opt_str_raw(obj, "title")?,
        parent_task_id: parse_double_opt_str(obj, "parent_task_id")?,
        list_id: parse_double_opt_str(obj, "list_id")?,
        notes_md: parse_opt_str_raw(obj, "notes_md")?,
        priority,
        quadrant_override,
        is_all_day: parse_opt_bool(obj, "is_all_day")?,
        start_date: parse_double_opt_str(obj, "start_date")?,
        end_date: parse_double_opt_str(obj, "end_date")?,
        start_at: parse_double_opt_i64(obj, "start_at")?,
        end_at: parse_double_opt_i64(obj, "end_at")?,
        timezone: parse_double_opt_str(obj, "timezone")?,
        recurrence_rule_json: parse_double_opt_str(obj, "recurrence_rule_json")?,
        sort_order: parse_opt_i64(args, "sort_order")?,
        resistance_level,
        postpone_days: parse_opt_i64(args, "postpone_days")?,
        ice_broken: parse_opt_bool(obj, "ice_broken")?,
        ice_broken_at: parse_double_opt_i64(obj, "ice_broken_at")?,
        micro_step_0: parse_double_opt_str(obj, "micro_step_0")?,
        prep_draft_md: parse_double_opt_str(obj, "prep_draft_md")?,
        waiting_reason: parse_double_opt_str(obj, "waiting_reason")?,
        reminder_message: parse_double_opt_str(obj, "reminder_message")?,
        reward_points: parse_double_opt_i64(obj, "reward_points")?,
        estimated_minutes: parse_double_opt_i64(obj, "estimated_minutes")?,
        failed_at: parse_double_opt_i64(obj, "failed_at")?,
        completion_outcome: parse_double_opt_str(obj, "completion_outcome")?,
        tags,
        reminders,
    };
    Ok((task_id, patch))
}

fn handle_update_task(
    db: &FaroDb,
    args: &Value,
    tz: &str,
    source_agent: &str,
) -> Result<ToolOutcome> {
    let (task_id, patch) = parse_update_task_args(args)?;

    let reminders_changed = patch.reminders.is_some()
        || patch.start_date.is_some()
        || patch.end_date.is_some()
        || patch.start_at.is_some()
        || patch.end_at.is_some()
        || patch.is_all_day.is_some()
        || patch.recurrence_rule_json.is_some()
        || patch.reminder_message.is_some()
        || patch.title.is_some()
        || patch.micro_step_0.is_some();

    let cal = HolidayCalendar::bundled();
    let batch_res = PlanningEngine::execute_batch(
        db,
        vec![BatchOp::Update {
            id: task_id.to_string(),
            patch,
        }],
        source_agent,
        &format!("mcp:update_task:{task_id}"),
        false,
        false,
        tz,
        &cal,
    )?;
    let task = TaskRepo::get(db, task_id)?;
    Ok(ToolOutcome::with_flags(
        json!({
            "task": task,
            "batch_id": batch_res.batch_id,
            "source_agent": source_agent,
        }),
        true,
        false,
        reminders_changed,
    ))
}

fn validate_theme_patch_keys(patch: &Map<String, Value>) -> Result<()> {
    let template = to_val(ThemeConfig::default())?;
    let allowed = template.as_object().expect("ThemeConfig is object");
    let vm_template = to_val(VisibleModules::default())?;
    let vm_allowed = vm_template.as_object().expect("VisibleModules is object");
    for (k, v) in patch {
        if !allowed.contains_key(k) {
            return Err(FaroError::Validation(format!(
                "unknown or forbidden field 'theme.{k}'"
            )));
        }
        if k == "visible_modules" {
            let vm_obj = require_object(v, "theme.visible_modules")?;
            for vm_key in vm_obj.keys() {
                if !vm_allowed.contains_key(vm_key) {
                    return Err(FaroError::Validation(format!(
                        "unknown or forbidden field 'theme.visible_modules.{vm_key}'"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_local_appearance_patch_keys(patch: &Map<String, Value>) -> Result<()> {
    let template = to_val(LocalAppearanceConfig::default())?;
    let allowed = template
        .as_object()
        .expect("LocalAppearanceConfig is object");
    let ws_template = to_val(WidgetStyle::default())?;
    let ws_allowed = ws_template.as_object().expect("WidgetStyle is object");
    for (k, v) in patch {
        if !allowed.contains_key(k) {
            return Err(FaroError::Validation(format!(
                "unknown or forbidden field 'local_appearance.{k}'"
            )));
        }
        if k == "widget_styles" {
            let styles_obj = require_object(v, "local_appearance.widget_styles")?;
            for (widget_id, style_val) in styles_obj {
                if widget_id.trim().is_empty() {
                    return Err(FaroError::Validation(
                        "local_appearance.widget_styles key cannot be empty".into(),
                    ));
                }
                if style_val.is_null() {
                    continue;
                }
                let style_obj = require_object(
                    style_val,
                    &format!("local_appearance.widget_styles.{widget_id}"),
                )?;
                for sk in style_obj.keys() {
                    if !ws_allowed.contains_key(sk) {
                        return Err(FaroError::Validation(format!(
                            "unknown or forbidden field 'local_appearance.widget_styles.{widget_id}.{sk}'"
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

fn validate_struct_patch_keys(
    patch: &Map<String, Value>,
    template: &Value,
    section: &str,
) -> Result<()> {
    let allowed = template.as_object().expect("template is object");
    for k in patch.keys() {
        if !allowed.contains_key(k) {
            return Err(FaroError::Validation(format!(
                "unknown or forbidden field '{section}.{k}'"
            )));
        }
    }
    Ok(())
}

fn merge_json_object(target: &mut Value, patch: &Map<String, Value>) {
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let target_obj = target.as_object_mut().expect("object guaranteed");
    for (k, v) in patch {
        if let Value::Object(sub_patch) = v {
            let entry = target_obj
                .entry(k.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            if entry.is_object() {
                merge_json_object(entry, sub_patch);
                continue;
            }
        }
        target_obj.insert(k.clone(), v.clone());
    }
}

fn as_args_object(args: &Value) -> Result<&Map<String, Value>> {
    args.as_object()
        .ok_or_else(|| FaroError::Validation("arguments must be a JSON object".into()))
}

fn require_object<'a>(val: &'a Value, name: &str) -> Result<&'a Map<String, Value>> {
    val.as_object()
        .ok_or_else(|| FaroError::Validation(format!("'{name}' must be a JSON object")))
}

fn required_str<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| FaroError::Validation(format!("missing required string argument '{key}'")))
}

fn parse_opt_nonempty_str(args: &Value, key: &str) -> Result<Option<String>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(_) => Err(FaroError::Validation(format!(
            "argument '{key}' must be a string"
        ))),
    }
}

fn parse_opt_str_raw(obj: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(FaroError::Validation(format!(
            "argument '{key}' must be a string"
        ))),
    }
}

fn parse_double_opt_str(obj: &Map<String, Value>, key: &str) -> Result<Option<Option<String>>> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(Some(None))
            } else {
                Ok(Some(Some(trimmed.to_string())))
            }
        }
        Some(_) => Err(FaroError::Validation(format!(
            "argument '{key}' must be a string or null"
        ))),
    }
}

fn parse_opt_i64(args: &Value, key: &str) -> Result<Option<i64>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| FaroError::Validation(format!("argument '{key}' must be an integer"))),
        Some(_) => Err(FaroError::Validation(format!(
            "argument '{key}' must be an integer"
        ))),
    }
}

fn parse_double_opt_i64(obj: &Map<String, Value>, key: &str) -> Result<Option<Option<i64>>> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(|v| Some(Some(v)))
            .ok_or_else(|| FaroError::Validation(format!("argument '{key}' must be an integer"))),
        Some(_) => Err(FaroError::Validation(format!(
            "argument '{key}' must be an integer or null"
        ))),
    }
}

fn parse_opt_bool(obj: &Map<String, Value>, key: &str) -> Result<Option<bool>> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(FaroError::Validation(format!(
            "argument '{key}' must be a boolean"
        ))),
    }
}

fn parse_opt_string_array(val: Option<&Value>, key: &str) -> Result<Vec<String>> {
    match val {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| FaroError::Validation(format!("'{key}' entries must be strings")))
            })
            .collect(),
        Some(_) => Err(FaroError::Validation(format!(
            "argument '{key}' must be an array of strings"
        ))),
    }
}

fn parse_priority_val(v: &Value) -> Result<Priority> {
    match v {
        Value::Number(n) => Priority::from_i64(
            n.as_i64()
                .ok_or_else(|| FaroError::Validation("invalid priority integer".into()))?,
        ),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "none" | "0" => Ok(Priority::None),
            "low" | "1" => Ok(Priority::Low),
            "medium" | "2" => Ok(Priority::Medium),
            "high" | "3" => Ok(Priority::High),
            _ => Err(FaroError::Validation(format!("invalid priority '{s}'"))),
        },
        _ => Err(FaroError::Validation("invalid priority type".into())),
    }
}

fn parse_quadrant_val(v: &Value) -> Result<Quadrant> {
    match v {
        Value::Number(n) => Quadrant::from_i64(
            n.as_i64()
                .ok_or_else(|| FaroError::Validation("invalid quadrant integer".into()))?,
        ),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "q1" | "q1_important_urgent" | "1" => Ok(Quadrant::Q1ImportantUrgent),
            "q2" | "q2_important_not_urgent" | "2" => Ok(Quadrant::Q2ImportantNotUrgent),
            "q3" | "q3_not_important_urgent" | "3" => Ok(Quadrant::Q3NotImportantUrgent),
            "q4" | "q4_neither" | "4" => Ok(Quadrant::Q4Neither),
            _ => Err(FaroError::Validation(format!("invalid quadrant '{s}'"))),
        },
        _ => Err(FaroError::Validation("invalid quadrant type".into())),
    }
}

fn parse_reminders_arg(value: &Value) -> Result<Vec<TaskReminderInput>> {
    let arr = value
        .as_array()
        .ok_or_else(|| FaroError::Validation("reminders must be an array".into()))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or_else(|| FaroError::Validation("each reminder must be an object".into()))?;
        let offset_minutes = match obj.get("offset_minutes") {
            None | Some(Value::Null) => None,
            Some(Value::Number(n)) => Some(n.as_i64().ok_or_else(|| {
                FaroError::Validation("reminder offset_minutes must be an integer".into())
            })?),
            Some(_) => {
                return Err(FaroError::Validation(
                    "reminder offset_minutes must be an integer or null".into(),
                ))
            }
        };
        let fixed_time = match obj.get("fixed_time") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
            Some(_) => {
                return Err(FaroError::Validation(
                    "reminder fixed_time must be a string or null".into(),
                ))
            }
        };
        let mode = match obj.get("mode") {
            None | Some(Value::Null) => ReminderMode::Soft,
            Some(Value::String(s)) => ReminderMode::parse(&s.trim().to_ascii_lowercase())?,
            Some(_) => {
                return Err(FaroError::Validation(
                    "reminder mode must be soft|strong|ongoing".into(),
                ))
            }
        };
        out.push(TaskReminderInput {
            offset_minutes,
            fixed_time,
            mode,
        });
    }
    Ok(out)
}

fn resolve_date_arg(raw: Option<&str>, tz: &str) -> Result<String> {
    if let Some(d) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        parse_date_strict("date", d)?;
        return Ok(d.to_string());
    }
    let zone = parse_tz(tz)?;
    let today = ms_to_local_date(Utc::now().timestamp_millis(), zone);
    Ok(today.format("%Y-%m-%d").to_string())
}

fn to_val<T: serde::Serialize>(v: T) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| FaroError::Validation(format!("serialization error: {e}")))
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn mcp_tool_definitions() -> Vec<Value> {
    vec![
        // ---- Read tools (13) ----
        json!({
            "name": "get_settings",
            "description": "Read Faro settings sections (theme, local_appearance, preferences, reminder_settings, masked ai_provider_public, autostart). Secrets are never returned.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sections": {
                        "type": "array",
                        "items": {
                            "type": "string",
                            "enum": ["theme", "local_appearance", "preferences", "reminder_settings", "ai_provider_public", "autostart"]
                        }
                    },
                    "include_catalog": {
                        "type": "boolean",
                        "description": "When true, include the single-source-of-truth settings catalog metadata array."
                    }
                }
            }
        }),
        json!({
            "name": "list_tasks",
            "description": "List tasks filtered by view (inbox, today, next7, completed, trash), list_id, tag, include_done, or include_deleted.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["inbox", "today", "next7", "completed", "trash"] },
                    "date": { "type": "string" },
                    "list_id": { "type": "string" },
                    "tag": { "type": "string" },
                    "include_done": { "type": "boolean" },
                    "include_deleted": { "type": "boolean" },
                    "tz": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_task",
            "description": "Get a single task by ID including tags and reminders.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_calendar_range",
            "description": "Return projected scheduled/all-day items, focus sessions, and habit strips for a date range.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["from", "to"],
                "properties": {
                    "from": { "type": "string", "description": "YYYY-MM-DD" },
                    "to": { "type": "string", "description": "YYYY-MM-DD" },
                    "tz": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "find_free_slots",
            "description": "Find available free time blocks within daily work hours across a date range.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["from", "to"],
                "properties": {
                    "from": { "type": "string", "description": "YYYY-MM-DD" },
                    "to": { "type": "string", "description": "YYYY-MM-DD" },
                    "work_start": { "type": "string", "description": "HH:MM (default 09:00)" },
                    "work_end": { "type": "string", "description": "HH:MM (default 22:00)" },
                    "min_minutes": { "type": "integer", "description": "Minimum slot length in minutes (default 30)" },
                    "tz": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "list_lists",
            "description": "List all folders, task lists, and tags with counts.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
        json!({
            "name": "list_habits",
            "description": "List habits and daily status/streak items for a date.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "date": { "type": "string", "description": "YYYY-MM-DD (defaults to today)" },
                    "include_archived": { "type": "boolean" },
                    "tz": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_focus_stats",
            "description": "Aggregate Pomodoro/focus session statistics over a time window or preset range.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "from_ms": { "type": "integer" },
                    "to_ms": { "type": "integer" },
                    "range": { "type": "string", "enum": ["today", "24h", "7d", "30d"] },
                    "tz": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_wish_summary",
            "description": "Read current spend/dream/loot-bag balances, WIP status, locked T3 dream progress, and wishes.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "date": { "type": "string" },
                    "include_archived": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "get_focus_brief",
            "description": "Return a concise <=200-char distilled brief with today's focus tasks, stuck tasks, pending brain dumps, objective facts, active memories, and economy status.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "date": { "type": "string", "description": "YYYY-MM-DD (defaults to today)" },
                    "tz": { "type": "string", "description": "IANA timezone (default Asia/Shanghai)" }
                }
            }
        }),
        json!({
            "name": "list_memories",
            "description": "List user-visible semantic agent memories.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_muted": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "list_ai_inbox",
            "description": "Read AI Hub inbox state including write_policy, last_seen, requests, brain dumps, and pending/decided proposals.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": { "type": "string", "description": "Optional status filter (all, pending, claimed, done, rejected, cancelled, processed, dismissed, accepted, stale)" },
                    "kind": { "type": "string", "enum": ["all", "request", "dump", "proposal"] },
                    "limit": { "type": "integer", "description": "1..=100 (default 50)" }
                }
            }
        }),
        json!({
            "name": "list_undo_history",
            "description": "List recent undoable batch operations (tasks and settings).",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "description": "1..=100 (default 20)" }
                }
            }
        }),

        // ---- ReadWrite tools (27) ----
        json!({
            "name": "update_settings",
            "description": "Partially update allowed Faro settings (theme, local_appearance, preferences, reminder_settings, autostart) with undo recording. ai_provider and secret keys are strictly rejected.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "theme": { "type": "object" },
                    "local_appearance": { "type": "object" },
                    "preferences": { "type": "object" },
                    "reminder_settings": { "type": "object" },
                    "autostart": { "type": "boolean" },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "reset_settings",
            "description": "Reset a settings section (or all non-secret settings) to defaults with undo recording.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["section"],
                "properties": {
                    "section": { "type": "string", "enum": ["theme", "local_appearance", "preferences", "reminder_settings", "all"] },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "create_task",
            "description": "Create a new task with optional reminders, reminder_message, recurrence, quadrant_override, and subtasks (recorded in undo history).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["title"],
                "properties": {
                    "title": { "type": "string" },
                    "notes_md": { "type": "string" },
                    "priority": { "type": ["string", "integer"] },
                    "quadrant_override": { "type": ["string", "integer", "null"] },
                    "resistance_level": { "type": "string", "enum": ["l1", "l2", "l3"] },
                    "start_date": { "type": "string" },
                    "end_date": { "type": "string" },
                    "start_at": { "type": "integer" },
                    "end_at": { "type": "integer" },
                    "is_all_day": { "type": "boolean" },
                    "recurrence_rule_json": { "type": "string" },
                    "list_id": { "type": "string" },
                    "parent_task_id": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "reminders": { "type": "array", "items": { "type": "object" } },
                    "reminder_message": { "type": "string" },
                    "micro_step_0": { "type": "string" },
                    "prep_draft_md": { "type": "string" },
                    "waiting_reason": { "type": "string" },
                    "subtasks": { "type": "array", "items": { "type": "string" } },
                    "tz": { "type": "string" },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "update_task",
            "description": "Update task fields (nullable fields accept null to clear) via undoable batch.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": { "type": "string" },
                    "title": { "type": "string" },
                    "notes_md": { "type": "string" },
                    "list_id": { "type": ["string", "null"] },
                    "parent_task_id": { "type": ["string", "null"] },
                    "priority": { "type": ["string", "integer"] },
                    "quadrant_override": { "type": ["string", "integer", "null"] },
                    "is_all_day": { "type": "boolean" },
                    "start_date": { "type": ["string", "null"] },
                    "end_date": { "type": ["string", "null"] },
                    "start_at": { "type": ["integer", "null"] },
                    "end_at": { "type": ["integer", "null"] },
                    "timezone": { "type": ["string", "null"] },
                    "recurrence_rule_json": { "type": ["string", "null"] },
                    "sort_order": { "type": "integer" },
                    "resistance_level": { "type": "string", "enum": ["l1", "l2", "l3"] },
                    "postpone_days": { "type": "integer" },
                    "ice_broken": { "type": "boolean" },
                    "ice_broken_at": { "type": ["integer", "null"] },
                    "micro_step_0": { "type": ["string", "null"] },
                    "prep_draft_md": { "type": ["string", "null"] },
                    "waiting_reason": { "type": ["string", "null"] },
                    "reminder_message": { "type": ["string", "null"] },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "reminders": { "type": "array", "items": { "type": "object" } },
                    "tz": { "type": "string" },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "delete_task",
            "description": "Soft-delete a task via undoable batch.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": { "type": "string" },
                    "tz": { "type": "string" },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "restore_task",
            "description": "Restore a soft-deleted task from Trash.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "complete_task",
            "description": "Mark a task completed and optionally claim Looter-Lite completion reward.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": { "type": "string" },
                    "occurrence_key": { "type": "string" },
                    "claim_reward": { "type": "boolean" },
                    "date": { "type": "string" },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "diagnose_task",
            "description": "Apply one of the 4 zero-guilt overdue diagnosis actions: split_smaller, move_waiting, swap_two_min, send_to_cold.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["task_id", "action"],
                "properties": {
                    "task_id": { "type": "string" },
                    "action": { "type": "string", "enum": ["split_smaller", "move_waiting", "swap_two_min", "send_to_cold"] },
                    "detail": { "type": "string" },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "attach_prep_draft",
            "description": "Attach a micro_step_0 and/or 30% head-start prep_draft_md to a task card (recorded in undo history).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": { "type": "string" },
                    "micro_step_0": { "type": "string" },
                    "prep_draft_md": { "type": "string" },
                    "resistance_level": { "type": "string", "enum": ["l1", "l2", "l3"] },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "batch_plan",
            "description": "Execute or dry-run a batch of planning operations (add/update/done/reschedule/delete) with conflict detection and undo logging.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["ops"],
                "properties": {
                    "ops": { "type": "array", "items": { "type": "object" } },
                    "summary": { "type": "string" },
                    "dry_run": { "type": "boolean" },
                    "strict": { "type": "boolean" },
                    "tz": { "type": "string" },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "create_list",
            "description": "Create a new task list.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "folder_id": { "type": "string" },
                    "color": { "type": "string" },
                    "icon": { "type": "string" },
                    "sort_order": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "update_list",
            "description": "Update an existing task list (folder_id, color, icon accept null to clear).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["list_id"],
                "properties": {
                    "list_id": { "type": "string" },
                    "name": { "type": "string" },
                    "folder_id": { "type": ["string", "null"] },
                    "color": { "type": ["string", "null"] },
                    "icon": { "type": ["string", "null"] },
                    "sort_order": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "delete_list",
            "description": "Soft-delete a task list.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["list_id"],
                "properties": {
                    "list_id": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "create_habit",
            "description": "Create a new habit.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "frequency": { "type": ["string", "object"] },
                    "target_count": { "type": "integer" },
                    "section": { "type": "string", "enum": ["morning", "afternoon", "evening", "anytime"] },
                    "reminder_time": { "type": "string" },
                    "color": { "type": "string" },
                    "icon": { "type": "string" },
                    "sort_order": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "update_habit",
            "description": "Update an existing habit (reminder_time, color, icon accept null to clear; supports is_archived).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["habit_id"],
                "properties": {
                    "habit_id": { "type": "string" },
                    "name": { "type": "string" },
                    "frequency": { "type": ["string", "object"] },
                    "target_count": { "type": "integer" },
                    "section": { "type": "string", "enum": ["morning", "afternoon", "evening", "anytime"] },
                    "reminder_time": { "type": ["string", "null"] },
                    "color": { "type": ["string", "null"] },
                    "icon": { "type": ["string", "null"] },
                    "sort_order": { "type": "integer" },
                    "is_archived": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "archive_habit",
            "description": "Archive or unarchive a habit.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["habit_id"],
                "properties": {
                    "habit_id": { "type": "string" },
                    "archived": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "checkin_habit",
            "description": "Record a habit check-in delta for a date (default today, delta +1).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["habit_id"],
                "properties": {
                    "habit_id": { "type": "string" },
                    "date": { "type": "string" },
                    "delta": { "type": "integer" },
                    "tz": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "create_wish",
            "description": "Create a reward wish (t1/t2/t3) with optional T3 dream lock.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["title", "tier", "cost"],
                "properties": {
                    "title": { "type": "string" },
                    "tier": { "type": "string", "enum": ["t1", "t2", "t3"] },
                    "cost": { "type": "integer" },
                    "action_url": { "type": "string" },
                    "lock_t3": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "update_wish",
            "description": "Update an existing wish (action_url accepts null to clear).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["wish_id"],
                "properties": {
                    "wish_id": { "type": "string" },
                    "title": { "type": "string" },
                    "tier": { "type": "string", "enum": ["t1", "t2", "t3"] },
                    "cost": { "type": "integer" },
                    "status": { "type": "string", "enum": ["active", "locked_t3", "redeemed", "archived"] },
                    "action_url": { "type": ["string", "null"] }
                }
            }
        }),
        json!({
            "name": "delete_wish",
            "description": "Soft-delete a wish.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["wish_id"],
                "properties": {
                    "wish_id": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "redeem_wish",
            "description": "Redeem a T1/T2 wish from spend_balance or a T3 dream wish from dream_balance.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["wish_id"],
                "properties": {
                    "wish_id": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "upsert_memory",
            "description": "Write or update a transparent semantic preference memory tagged with source_agent.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["topic", "summary"],
                "properties": {
                    "topic": { "type": "string" },
                    "summary": { "type": "string" },
                    "source_agent": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "update_memory",
            "description": "Update an agent memory's topic, summary, or muted flag.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["memory_id"],
                "properties": {
                    "memory_id": { "type": "string" },
                    "topic": { "type": "string" },
                    "summary": { "type": "string" },
                    "muted": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "delete_memory",
            "description": "Soft-delete an agent memory.",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["memory_id"],
                "properties": {
                    "memory_id": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "ingest_brain_dump",
            "description": "Add a raw brain dump or resolve an existing dump_id into structured tasks (idempotent and undoable).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dump_id": { "type": "string" },
                    "raw_text": { "type": "string" },
                    "source": { "type": "string" },
                    "resolve_immediately": { "type": "boolean" },
                    "tasks": { "type": "array", "items": { "type": "object" } },
                    "source_agent": { "type": "string" },
                    "tz": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "act_ai_inbox",
            "description": "Claim or complete an AI Hub request, or explicitly queue a write-tool proposal (always exempt from the approve gate).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "enum": ["claim", "complete", "propose"] },
                    "request_id": { "type": "string" },
                    "status": { "type": "string", "enum": ["done", "rejected"] },
                    "result_summary": { "type": "string" },
                    "batch_id": { "type": "string" },
                    "tool": { "type": "string" },
                    "args": { "type": "object" },
                    "summary": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "undo_batch",
            "description": "Undo a batch operation by batch_id (or the most recent non-undone batch if omitted).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "batch_id": { "type": "string" }
                }
            }
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::{CreateWishInput, WishTier};

    #[test]
    fn mcp_lifecycle_and_read_scope_enforces_32003_on_write_tools() {
        let db = FaroDb::open_in_memory().unwrap();

        // initialize
        let init = handle_mcp_request(
            &db,
            McpScope::Read,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        )
        .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2024-11-05");

        // notifications/initialized returns None
        assert!(handle_mcp_request(
            &db,
            McpScope::Read,
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )
        .is_none());

        // ping
        let ping = handle_mcp_request(
            &db,
            McpScope::Read,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
        )
        .unwrap();
        assert!(ping["result"].is_object());

        // tools/list returns all 40 tools
        let list = handle_mcp_request(
            &db,
            McpScope::Read,
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
        )
        .unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 40);

        // Read tools succeed under McpScope::Read
        for tool in [
            "get_focus_brief",
            "list_tasks",
            "get_wish_summary",
            "list_memories",
            "list_ai_inbox",
        ] {
            let resp = handle_mcp_request(
                &db,
                McpScope::Read,
                json!({
                    "jsonrpc": "2.0",
                    "id": format!("r-{tool}"),
                    "method": "tools/call",
                    "params": { "name": tool, "arguments": {} }
                }),
            )
            .unwrap();
            assert_eq!(resp["result"]["isError"], false, "read tool {tool} failed: {resp}");
        }

        // Write tools MUST fail with -32003 under McpScope::Read
        for tool in [
            "attach_prep_draft",
            "create_task",
            "complete_task",
            "diagnose_task",
            "ingest_brain_dump",
            "upsert_memory",
            "redeem_wish",
        ] {
            let resp = handle_mcp_request(
                &db,
                McpScope::Read,
                json!({
                    "jsonrpc": "2.0",
                    "id": format!("w-{tool}"),
                    "method": "tools/call",
                    "params": { "name": tool, "arguments": {} }
                }),
            )
            .unwrap();
            assert_eq!(
                resp["error"]["code"], -32003,
                "write tool {tool} must return -32003 under Read scope: {resp}"
            );
            assert!(resp["error"]["message"]
                .as_str()
                .unwrap()
                .contains("read-only"));
        }
    }

    #[test]
    fn mcp_read_write_workflow_supports_prep_undo_dump_memory_and_wish_redeem() {
        let db = FaroDb::open_in_memory().unwrap();

        // 1. create_task via MCP
        let created = handle_mcp_request(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "create_task",
                    "arguments": {
                        "title": "写系统架构评审稿",
                        "resistance_level": "l3",
                        "start_date": "2026-12-30",
                        "source_agent": "claude-desktop"
                    }
                }
            }),
        )
        .unwrap();
        assert_eq!(created["result"]["isError"], false);
        let task_id = created["result"]["structuredContent"]["task"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        // 2. attach_prep_draft -> verify recorded in undo history and undoable!
        let attached = handle_mcp_request(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "attach_prep_draft",
                    "arguments": {
                        "task_id": task_id,
                        "micro_step_0": "先列 3 个核心风险点",
                        "prep_draft_md": "## 架构评审\n1. 可靠性\n2. 延迟",
                        "source_agent": "claude-desktop"
                    }
                }
            }),
        )
        .unwrap();
        assert_eq!(attached["result"]["isError"], false);
        let batch_id = attached["result"]["structuredContent"]["batch_id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(
            TaskRepo::get(&db, &task_id).unwrap().micro_step_0.as_deref(),
            Some("先列 3 个核心风险点")
        );

        // Undo rolls back attach_prep_draft cleanly!
        let undone = PlanningEngine::undo_batch(&db, Some(&batch_id)).unwrap();
        assert_eq!(undone.source, "mcp:claude-desktop");
        assert_eq!(TaskRepo::get(&db, &task_id).unwrap().micro_step_0, None);

        // 3. complete_task awards points -> then redeem_wish succeeds
        let completed = handle_mcp_request(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 12,
                "method": "tools/call",
                "params": {
                    "name": "complete_task",
                    "arguments": {
                        "task_id": task_id,
                        "date": "2026-12-30",
                        "source_agent": "claude-desktop"
                    }
                }
            }),
        )
        .unwrap();
        assert_eq!(completed["result"]["isError"], false);
        assert!(completed["result"]["structuredContent"]["reward"]["spend_awarded"].as_i64().unwrap() >= 15);

        let wish = EconomyRepo::create_wish(
            &db,
            CreateWishInput {
                tier: WishTier::T1,
                title: "气泡水".into(),
                cost: 15,
                action_url: None,
            },
        )
        .unwrap();
        let redeemed = handle_mcp_request(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 13,
                "method": "tools/call",
                "params": {
                    "name": "redeem_wish",
                    "arguments": { "wish_id": wish.id }
                }
            }),
        )
        .unwrap();
        assert_eq!(redeemed["result"]["isError"], false);
        assert_eq!(
            redeemed["result"]["structuredContent"]["wish"]["status"],
            "redeemed"
        );

        // 4. upsert_memory & ingest_brain_dump
        let mem = handle_mcp_request(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 14,
                "method": "tools/call",
                "params": {
                    "name": "upsert_memory",
                    "arguments": {
                        "topic": "pref_morning",
                        "summary": "早上先做 L3 任务",
                        "source_agent": "codex"
                    }
                }
            }),
        )
        .unwrap();
        assert_eq!(mem["result"]["isError"], false);

        let dump = handle_mcp_request(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 15,
                "method": "tools/call",
                "params": {
                    "name": "ingest_brain_dump",
                    "arguments": {
                        "raw_text": "买牛奶；写周报",
                        "resolve_immediately": true,
                        "source_agent": "codex"
                    }
                }
            }),
        )
        .unwrap();
        assert_eq!(dump["result"]["isError"], false);
        assert_eq!(
            dump["result"]["structuredContent"]["tasks"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    struct MockMcpHostOps {
        autostart: std::cell::Cell<bool>,
        last_imported_path: std::cell::RefCell<Option<String>>,
        set_autostart_calls: std::cell::Cell<usize>,
        fail_autostart: bool,
    }

    impl MockMcpHostOps {
        fn new(initial: bool) -> Self {
            Self {
                autostart: std::cell::Cell::new(initial),
                last_imported_path: std::cell::RefCell::new(None),
                set_autostart_calls: std::cell::Cell::new(0),
                fail_autostart: false,
            }
        }
    }

    impl McpHostOps for MockMcpHostOps {
        fn get_autostart(&self) -> Result<bool> {
            Ok(self.autostart.get())
        }

        fn set_autostart(&self, enabled: bool) -> Result<bool> {
            self.set_autostart_calls
                .set(self.set_autostart_calls.get() + 1);
            if self.fail_autostart {
                return Err(FaroError::Validation("mock autostart denied".into()));
            }
            self.autostart.set(enabled);
            Ok(enabled)
        }

        fn import_custom_sound_from_path(&self, source_path: &str) -> Result<(String, String)> {
            if source_path.contains("..") {
                return Err(FaroError::Validation("path traversal blocked".into()));
            }
            *self.last_imported_path.borrow_mut() = Some(source_path.to_string());
            Ok(("custom-bell.wav".to_string(), "晨曦钟声".to_string()))
        }
    }

    #[test]
    fn mcp_tools_list_exposes_exact_40_tools_and_enforces_read_scope() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        let init = handle_mcp_request_with_meta(
            &db,
            McpScope::Read,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            &host,
        );
        assert!(!init.mutated);
        assert!(!init.appearance_changed);
        assert!(!init.reminders_changed);
        let init_resp = init.response.unwrap();
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "faro-mcp");

        let list = handle_mcp_request_with_meta(
            &db,
            McpScope::Read,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            &host,
        );
        assert!(!list.mutated);
        let tools = list.response.unwrap()["result"]["tools"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(tools.len(), 40, "expected exactly 40 MCP tools");

        let expected_read = [
            "get_settings",
            "list_tasks",
            "get_task",
            "get_calendar_range",
            "find_free_slots",
            "list_lists",
            "list_habits",
            "get_focus_stats",
            "get_wish_summary",
            "get_focus_brief",
            "list_memories",
            "list_ai_inbox",
            "list_undo_history",
        ];
        let expected_write = [
            "update_settings",
            "reset_settings",
            "create_task",
            "update_task",
            "delete_task",
            "restore_task",
            "complete_task",
            "diagnose_task",
            "attach_prep_draft",
            "batch_plan",
            "create_list",
            "update_list",
            "delete_list",
            "create_habit",
            "update_habit",
            "archive_habit",
            "checkin_habit",
            "create_wish",
            "update_wish",
            "delete_wish",
            "redeem_wish",
            "upsert_memory",
            "update_memory",
            "delete_memory",
            "ingest_brain_dump",
            "act_ai_inbox",
            "undo_batch",
        ];
        assert_eq!(expected_read.len(), 13);
        assert_eq!(expected_write.len(), 27);

        let tool_names: std::collections::HashSet<&str> = tools
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(tool_names.len(), 40);
        assert!(!tool_names.contains("list_brain_dumps"));
        assert!(tool_names.contains("list_ai_inbox"));
        assert!(tool_names.contains("act_ai_inbox"));

        for name in expected_read {
            let def = tools.iter().find(|t| t["name"] == name).unwrap();
            assert_eq!(
                def["annotations"]["readOnlyHint"], true,
                "read tool {name} must have readOnlyHint: true"
            );
        }
        for name in expected_write {
            let def = tools.iter().find(|t| t["name"] == name).unwrap();
            assert_eq!(
                def["annotations"]["readOnlyHint"], false,
                "write tool {name} must have readOnlyHint: false"
            );
            let denied = handle_mcp_request_with_meta(
                &db,
                McpScope::Read,
                json!({
                    "jsonrpc": "2.0",
                    "id": format!("deny-{name}"),
                    "method": "tools/call",
                    "params": { "name": name, "arguments": {} }
                }),
                &host,
            );
            assert!(!denied.mutated);
            assert!(!denied.appearance_changed);
            assert!(!denied.reminders_changed);
            assert_eq!(
                denied.response.unwrap()["error"]["code"],
                -32003,
                "write tool {name} must return -32003 under Read scope"
            );
        }

        // All 13 read tools succeed with read scope (with minimal valid args where required).
        let t = TaskRepo::create(&db, CreateTaskInput::title("sample")).unwrap();
        let read_calls = vec![
            ("get_settings", json!({})),
            ("list_tasks", json!({})),
            ("get_task", json!({ "task_id": t.id })),
            (
                "get_calendar_range",
                json!({ "from": "2026-12-28", "to": "2026-12-31" }),
            ),
            (
                "find_free_slots",
                json!({ "from": "2026-12-28", "to": "2026-12-30" }),
            ),
            ("list_lists", json!({})),
            ("list_habits", json!({})),
            ("get_focus_stats", json!({ "range": "7d" })),
            ("get_wish_summary", json!({})),
            ("get_focus_brief", json!({})),
            ("list_memories", json!({})),
            ("list_ai_inbox", json!({})),
            ("list_undo_history", json!({ "limit": 10 })),
        ];
        assert_eq!(read_calls.len(), 13);
        for (name, args) in read_calls {
            let out = handle_mcp_request_with_meta(
                &db,
                McpScope::Read,
                json!({
                    "jsonrpc": "2.0",
                    "id": format!("ok-{name}"),
                    "method": "tools/call",
                    "params": { "name": name, "arguments": args }
                }),
                &host,
            );
            assert!(!out.mutated, "read tool {name} must not set mutated");
            assert!(!out.appearance_changed);
            assert!(!out.reminders_changed);
            let resp = out.response.unwrap();
            assert_eq!(resp["result"]["isError"], false, "read tool {name}: {resp}");
        }
    }

    #[test]
    fn mcp_settings_full_lifecycle_undo_and_meta_flags() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = MockMcpHostOps::new(false);

        let initial = handle_mcp_request_with_meta(
            &db,
            McpScope::Read,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "get_settings", "arguments": {} }
            }),
            &host,
        );
        assert!(!initial.mutated);
        let init_sc = initial.response.unwrap()["result"]["structuredContent"].clone();
        assert_eq!(init_sc["autostart"], false);
        assert!(init_sc["theme"].is_object());
        assert!(init_sc["local_appearance"].is_object());
        assert!(init_sc["preferences"].is_object());
        assert!(init_sc["reminder_settings"].is_object());
        assert!(init_sc["ai_provider_public"].is_object());

        // Partial update across all 5 mutable sections + import_custom_sound_path
        let updated = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "update_settings",
                    "arguments": {
                        "source_agent": "faro-agent",
                        "theme": { "accent_color": "#10b981", "visible_modules": { "habits": false } },
                        "local_appearance": {
                            "window_opacity": 0.9,
                            "widget_styles": { "desk_calendar": { "opacity": 0.75, "blur_px": 10.0 } }
                        },
                        "preferences": { "default_focus_minutes": 45, "calendar_show_lunar": false },
                        "reminder_settings": {
                            "sound_volume": 0.6,
                            "import_custom_sound_path": "C:/audio/morning.wav"
                        },
                        "autostart": true
                    }
                }
            }),
            &host,
        );
        assert!(updated.mutated);
        assert!(updated.appearance_changed);
        assert!(updated.reminders_changed);
        let upd_resp = updated.response.unwrap();
        assert_eq!(upd_resp["result"]["isError"], false, "{upd_resp}");
        let batch_id = upd_resp["result"]["structuredContent"]["batch_id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(upd_resp["result"]["structuredContent"]["autostart"], true);
        assert_eq!(
            host.last_imported_path.borrow().as_deref(),
            Some("C:/audio/morning.wav")
        );

        let loaded_theme = ThemeRepo::load_theme(&db).unwrap();
        assert_eq!(loaded_theme.accent_color, "#10b981");
        assert!(!loaded_theme.visible_modules.habits);
        assert!(loaded_theme.visible_modules.today);
        let loaded_local = ThemeRepo::load_local_appearance(&db).unwrap();
        assert!((loaded_local.window_opacity - 0.9).abs() < 1e-6);
        assert!(loaded_local.widget_styles.contains_key("desk_calendar"));
        let loaded_prefs = SettingsRepo::load_preferences(&db).unwrap();
        assert_eq!(loaded_prefs.default_focus_minutes, 45);
        assert!(!loaded_prefs.calendar_show_lunar);
        let loaded_rem = SettingsRepo::load_device_reminder_settings(&db).unwrap();
        assert_eq!(loaded_rem.custom_sound_file.as_deref(), Some("custom-bell.wav"));
        assert_eq!(loaded_rem.custom_sound_name.as_deref(), Some("晨曦钟声"));
        assert!((loaded_rem.sound_volume - 0.6).abs() < 1e-6);

        // Undo reverts SQLite settings cleanly
        let undone = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "undo_batch", "arguments": { "batch_id": batch_id } }
            }),
            &host,
        );
        assert!(undone.mutated);
        assert!(undone.appearance_changed);
        assert!(undone.reminders_changed);
        assert_eq!(undone.response.unwrap()["result"]["isError"], false);
        assert_eq!(ThemeRepo::load_theme(&db).unwrap().accent_color, "#3b82f6");
        assert!(ThemeRepo::load_theme(&db).unwrap().visible_modules.habits);
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap().default_focus_minutes, 25);

        // Reject remote HTTPS URL or control characters in local_appearance.background_image_path
        for bad_bg in [
            "https://evil.example/a.png",
            "//evil.example/a.png",
            "C:\\bg.png\nurl(https://evil.example/x)",
        ] {
            let rejected = handle_mcp_request_with_meta(
                &db,
                McpScope::ReadWrite,
                json!({
                    "jsonrpc": "2.0",
                    "id": 99,
                    "method": "tools/call",
                    "params": {
                        "name": "update_settings",
                        "arguments": {
                            "local_appearance": {
                                "background_image_path": bad_bg
                            }
                        }
                    }
                }),
                &host,
            );
            assert!(!rejected.mutated, "must not mutate for {bad_bg:?}");
            assert_eq!(rejected.response.unwrap()["result"]["isError"], true);
            assert_eq!(ThemeRepo::load_local_appearance(&db).unwrap().background_image_path, None);
        }
        assert_eq!(SettingsRepo::load_device_reminder_settings(&db).unwrap().custom_sound_file, None);

        // Single-section appearance update sets only appearance_changed
        let app_only = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "update_settings", "arguments": { "theme": { "accent_color": "#f97316" } } }
            }),
            &host,
        );
        assert!(app_only.mutated);
        assert!(app_only.appearance_changed);
        assert!(!app_only.reminders_changed);

        // Single-section reminder update sets only reminders_changed
        let rem_only = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": { "name": "update_settings", "arguments": { "preferences": { "default_break_minutes": 10 } } }
            }),
            &host,
        );
        assert!(rem_only.mutated);
        assert!(!rem_only.appearance_changed);
        assert!(rem_only.reminders_changed);

        // reset_settings("theme") only sets appearance_changed
        let reset_theme = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": { "name": "reset_settings", "arguments": { "section": "theme" } }
            }),
            &host,
        );
        assert!(reset_theme.mutated);
        assert!(reset_theme.appearance_changed);
        assert!(!reset_theme.reminders_changed);
        assert_eq!(ThemeRepo::load_theme(&db).unwrap().accent_color, "#3b82f6");
        // preferences untouched
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap().default_break_minutes, 10);

        // reset_settings("all") resets everything and sets both flags
        let reset_all = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": { "name": "reset_settings", "arguments": { "section": "all" } }
            }),
            &host,
        );
        assert!(reset_all.mutated);
        assert!(reset_all.appearance_changed);
        assert!(reset_all.reminders_changed);
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap().default_break_minutes, 5);

        // Failing import_custom_sound_path must NOT invoke set_autostart or touch SQLite
        let no_call_host = MockMcpHostOps::new(false);
        let import_fail_out = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "update_settings",
                    "arguments": {
                        "theme": { "accent_color": "#000000" },
                        "reminder_settings": { "import_custom_sound_path": "../../evil.wav" },
                        "autostart": true
                    }
                }
            }),
            &no_call_host,
        );
        assert!(!import_fail_out.mutated);
        assert!(!import_fail_out.appearance_changed);
        assert!(!import_fail_out.reminders_changed);
        assert_eq!(import_fail_out.response.unwrap()["result"]["isError"], true);
        assert_eq!(no_call_host.set_autostart_calls.get(), 0);
        assert!(!no_call_host.autostart.get());
        assert_eq!(ThemeRepo::load_theme(&db).unwrap().accent_color, "#3b82f6");

        // Failed autostart rolls back entire transaction with ZERO phantom batch_undo_logs,
        // ZERO sync_ops, and ZERO HLC advancement.
        let undo_count_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM batch_undo_logs", [], |r| r.get(0))
            .unwrap();
        let sync_ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        let hlc_before = db.current_hlc();

        let failing_host = MockMcpHostOps {
            autostart: std::cell::Cell::new(false),
            last_imported_path: std::cell::RefCell::new(None),
            set_autostart_calls: std::cell::Cell::new(0),
            fail_autostart: true,
        };
        let fail_out = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": "update_settings",
                    "arguments": {
                        "theme": { "accent_color": "#000000" },
                        "preferences": { "default_focus_minutes": 40 },
                        "autostart": true
                    }
                }
            }),
            &failing_host,
        );
        assert!(!fail_out.mutated);
        assert!(!fail_out.appearance_changed);
        assert!(!fail_out.reminders_changed);
        assert_eq!(fail_out.response.unwrap()["result"]["isError"], true);
        assert_eq!(failing_host.set_autostart_calls.get(), 1);
        assert_eq!(ThemeRepo::load_theme(&db).unwrap().accent_color, "#3b82f6");
        assert_eq!(
            SettingsRepo::load_preferences(&db)
                .unwrap()
                .default_focus_minutes,
            25
        );
        let undo_count_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM batch_undo_logs", [], |r| r.get(0))
            .unwrap();
        let sync_ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(undo_count_after, undo_count_before);
        assert_eq!(sync_ops_after, sync_ops_before);
        assert_eq!(db.current_hlc(), hlc_before);
    }

    #[test]
    fn mcp_settings_security_boundary_blocks_secrets_and_ai_provider_writes() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = MockMcpHostOps::new(false);

        // Seed sensitive secrets directly in DB
        let _ = crate::ai_provider::AiProviderRepo::save(
            &db,
            &crate::ai_provider::AiProviderConfig {
                enabled: true,
                preset: crate::ai_provider::AiProviderPreset::Deepseek,
                base_url: "https://api.deepseek.com".into(),
                model: "deepseek-chat".into(),
                api_key: "sk-TOP-SECRET-KEY-987654".into(),
            },
        )
        .unwrap();
        let _ = MemoryRepo::save_mcp_config(&db, true, false, None).unwrap();
        let mcp_cfg = MemoryRepo::load_mcp_config(&db).unwrap();
        let raw_read_tok = mcp_cfg.read_token.clone();
        let raw_rw_tok = mcp_cfg.read_write_token.clone();

        // get_settings returns masked ai_provider_public and ZERO raw secrets
        let out = handle_mcp_request_with_meta(
            &db,
            McpScope::Read,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "get_settings", "arguments": {} }
            }),
            &host,
        );
        assert!(!out.mutated);
        let body = serde_json::to_string(&out.response.unwrap()).unwrap();
        assert!(!body.contains("sk-TOP-SECRET-KEY-987654"));
        assert!(!body.contains(&raw_read_tok));
        assert!(!body.contains(&raw_rw_tok));
        assert!(body.contains("\"has_api_key\":true"));
        assert!(body.contains("\"ai_provider_public\""));

        // get_settings rejects forbidden sections
        for bad_section in ["ai_provider", "mcp_access_config", "sync_vault_key", "sync_webdav_config"] {
            let sec_out = handle_mcp_request_with_meta(
                &db,
                McpScope::Read,
                json!({
                    "jsonrpc": "2.0",
                    "id": format!("sec-{bad_section}"),
                    "method": "tools/call",
                    "params": { "name": "get_settings", "arguments": { "sections": [bad_section] } }
                }),
                &host,
            );
            assert!(!sec_out.mutated);
            assert_eq!(sec_out.response.unwrap()["result"]["isError"], true);
        }

        // update_settings rejects ai_provider, secrets, unknown keys, smuggled keys, and path traversal
        let forbidden_updates = vec![
            json!({ "ai_provider": { "enabled": false } }),
            json!({ "ai_provider_public": { "enabled": false } }),
            json!({ "mcp_access_config": { "enabled": false } }),
            json!({ "sync_vault_key": "deadbeef" }),
            json!({ "sync_webdav_config": { "password": "hack" } }),
            json!({ "recovery_code": "1234" }),
            json!({ "preferences": { "api_key": "evil" } }),
            json!({ "reminder_settings": { "custom_sound_file": "../secret.wav" } }),
            json!({ "reminder_settings": { "custom_sound_file": "C:\\Windows\\win.ini" } }),
            json!({ "reminder_settings": { "import_custom_sound_path": "../../evil.wav" } }),
        ];
        for (idx, args) in forbidden_updates.into_iter().enumerate() {
            let resp = handle_mcp_request_with_meta(
                &db,
                McpScope::ReadWrite,
                json!({
                    "jsonrpc": "2.0",
                    "id": format!("bad-{idx}"),
                    "method": "tools/call",
                    "params": { "name": "update_settings", "arguments": args }
                }),
                &host,
            );
            assert!(!resp.mutated, "forbidden update {idx} must not mutate");
            assert!(!resp.appearance_changed);
            assert!(!resp.reminders_changed);
            assert_eq!(
                resp.response.unwrap()["result"]["isError"],
                true,
                "forbidden update {idx} must fail"
            );
        }

        // reset_settings rejects ai_provider and secret sections
        for bad in ["ai_provider", "mcp_access_config", "sync_vault_key", "sync_webdav_config"] {
            let resp = handle_mcp_request_with_meta(
                &db,
                McpScope::ReadWrite,
                json!({
                    "jsonrpc": "2.0",
                    "id": format!("reset-{bad}"),
                    "method": "tools/call",
                    "params": { "name": "reset_settings", "arguments": { "section": bad } }
                }),
                &host,
            );
            assert!(!resp.mutated);
            assert!(!resp.appearance_changed);
            assert!(!resp.reminders_changed);
            assert_eq!(resp.response.unwrap()["result"]["isError"], true);
        }

        // AI provider config remains untouched
        let after = crate::ai_provider::AiProviderRepo::load(&db).unwrap();
        assert_eq!(after.api_key, "sk-TOP-SECRET-KEY-987654");
        assert!(after.enabled);
    }

    #[test]
    fn mcp_full_entity_crud_tasks_lists_habits_wishes_memories_calendar() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;
        let call = |name: &str, args: Value| {
            handle_mcp_request_with_meta(
                &db,
                McpScope::ReadWrite,
                json!({
                    "jsonrpc": "2.0",
                    "id": name,
                    "method": "tools/call",
                    "params": { "name": name, "arguments": args }
                }),
                &host,
            )
        };

        // Lists CRUD
        let l = call("create_list", json!({ "name": "工作", "color": "#3b82f6" }));
        assert!(l.mutated);
        let list_id = l.response.unwrap()["result"]["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let lu = call(
            "update_list",
            json!({ "list_id": list_id, "name": "核心工作", "color": null }),
        );
        assert!(lu.mutated);
        assert_eq!(lu.response.unwrap()["result"]["structuredContent"]["color"], Value::Null);
        let lists_res = call("list_lists", json!({}));
        assert!(!lists_res.mutated);
        assert_eq!(
            lists_res.response.unwrap()["result"]["structuredContent"]["lists"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        // Tasks full CRUD + subtasks + reminders + reminder_message + null clear + delete/restore
        let created = call(
            "create_task",
            json!({
                "title": "准备季度复盘",
                "list_id": list_id,
                "priority": "high",
                "quadrant_override": "q1_important_urgent",
                "start_date": "2026-12-30",
                "reminder_message": "先打开去年模板",
                "reminders": [{ "fixed_time": "09:30", "mode": "strong" }],
                "subtasks": ["收集数据", "写摘要"]
            }),
        );
        assert!(created.mutated);
        assert!(created.reminders_changed);
        let csc = created.response.unwrap()["result"]["structuredContent"].clone();
        let task_id = csc["task"]["id"].as_str().unwrap().to_string();
        assert_eq!(csc["task"]["reminder_message"], "先打开去年模板");
        assert_eq!(csc["task"]["reminders"].as_array().unwrap().len(), 1);
        assert_eq!(csc["subtasks"].as_array().unwrap().len(), 2);

        let fetched = call("get_task", json!({ "task_id": task_id }));
        assert!(!fetched.mutated);
        assert_eq!(fetched.response.unwrap()["result"]["structuredContent"]["id"], task_id);

        let updated = call(
            "update_task",
            json!({
                "task_id": task_id,
                "title": "准备 Q4 复盘",
                "reminder_message": null,
                "quadrant_override": null,
                "waiting_reason": "等财务报表"
            }),
        );
        assert!(updated.mutated);
        let usc = updated.response.unwrap()["result"]["structuredContent"]["task"].clone();
        assert_eq!(usc["title"], "准备 Q4 复盘");
        assert_eq!(usc["reminder_message"], Value::Null);
        assert_eq!(usc["quadrant_override"], Value::Null);
        assert_eq!(usc["waiting_reason"], "等财务报表");

        let del = call("delete_task", json!({ "task_id": task_id }));
        assert!(del.mutated);
        let trash = call("list_tasks", json!({ "view": "trash", "include_deleted": true }));
        assert!(!trash.mutated);
        assert!(trash.response.unwrap()["result"]["structuredContent"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == task_id));
        let restored = call("restore_task", json!({ "task_id": task_id }));
        assert!(restored.mutated);
        assert_eq!(
            restored.response.unwrap()["result"]["structuredContent"]["task"]["deleted_at"],
            Value::Null
        );

        // batch_plan dry_run vs real
        let dry = call(
            "batch_plan",
            json!({
                "dry_run": true,
                "ops": [{ "op": "add", "title": "预览任务", "notes_md": "", "priority": "none", "is_all_day": false, "sort_order": 0, "tags": [], "reminders": [] }]
            }),
        );
        assert!(!dry.mutated);
        let real = call(
            "batch_plan",
            json!({
                "summary": "mcp batch add",
                "ops": [{ "op": "add", "title": "定时会议", "notes_md": "", "priority": "medium", "is_all_day": false, "start_date": "2026-12-30", "start_at": 1798600000000_i64, "end_at": 1798603600000_i64, "sort_order": 0, "tags": [], "reminders": [] }]
            }),
        );
        assert!(real.mutated);

        // Calendar & free slots & focus stats & undo history
        let cal = call(
            "get_calendar_range",
            json!({ "from": "2026-12-29", "to": "2026-12-31" }),
        );
        assert!(!cal.mutated);
        assert_eq!(cal.response.unwrap()["result"]["isError"], false);
        let slots = call(
            "find_free_slots",
            json!({ "from": "2026-12-30", "to": "2026-12-30", "min_minutes": 30 }),
        );
        assert!(!slots.mutated);
        assert_eq!(slots.response.unwrap()["result"]["isError"], false);
        let stats = call("get_focus_stats", json!({ "range": "30d" }));
        assert!(!stats.mutated);
        assert_eq!(stats.response.unwrap()["result"]["isError"], false);
        let hist = call("list_undo_history", json!({ "limit": 5 }));
        assert!(!hist.mutated);
        assert!(!hist.response.unwrap()["result"]["structuredContent"]
            .as_array()
            .unwrap()
            .is_empty());

        // Habits CRUD + archive/unarchive + checkin
        let h = call(
            "create_habit",
            json!({ "name": "喝水", "section": "morning", "target_count": 2, "reminder_time": "08:00" }),
        );
        assert!(h.mutated);
        assert!(h.reminders_changed);
        let habit_id = h.response.unwrap()["result"]["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let hu = call(
            "update_habit",
            json!({ "habit_id": habit_id, "name": "温水", "reminder_time": null }),
        );
        assert!(hu.mutated);
        let hc = call(
            "checkin_habit",
            json!({ "habit_id": habit_id, "date": "2026-12-30", "delta": 1 }),
        );
        assert!(hc.mutated);
        assert_eq!(hc.response.unwrap()["result"]["structuredContent"]["today_count"], 1);
        let hl = call("list_habits", json!({ "date": "2026-12-30" }));
        assert!(!hl.mutated);
        assert_eq!(hl.response.unwrap()["result"]["isError"], false);
        let ha = call("archive_habit", json!({ "habit_id": habit_id, "archived": true }));
        assert!(ha.mutated);
        assert_eq!(ha.response.unwrap()["result"]["structuredContent"]["is_archived"], true);
        let hun = call("archive_habit", json!({ "habit_id": habit_id, "archived": false }));
        assert!(hun.mutated);
        assert_eq!(hun.response.unwrap()["result"]["structuredContent"]["is_archived"], false);

        // Wishes CRUD + lock_t3
        let w = call(
            "create_wish",
            json!({ "title": "降噪耳机", "tier": "t3", "cost": 500, "lock_t3": true }),
        );
        assert!(w.mutated);
        let wish_sc = w.response.unwrap()["result"]["structuredContent"].clone();
        let wish_id = wish_sc["id"].as_str().unwrap().to_string();
        assert_eq!(wish_sc["status"], "locked_t3");
        let wu = call(
            "update_wish",
            json!({ "wish_id": wish_id, "title": "旗舰降噪耳机", "action_url": null }),
        );
        assert!(wu.mutated);
        let wd = call("delete_wish", json!({ "wish_id": wish_id }));
        assert!(wd.mutated);

        // Memories update + delete
        let m = call("upsert_memory", json!({ "topic": "sleep", "summary": "23:30 睡" }));
        let mem_id = m.response.unwrap()["result"]["structuredContent"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let mu = call("update_memory", json!({ "memory_id": mem_id, "muted": true }));
        assert!(mu.mutated);
        assert_eq!(mu.response.unwrap()["result"]["structuredContent"]["muted"], true);
        let md = call("delete_memory", json!({ "memory_id": mem_id }));
        assert!(md.mutated);

        // Delete list last
        let ld = call("delete_list", json!({ "list_id": list_id }));
        assert!(ld.mutated);

        // Fix Round 1 regression assertions:
        // 1. update_task rejects "tags": null without wiping existing tags; [] clears tags.
        let tagged = call("create_task", json!({ "title": "有标签任务", "tags": ["重要", "规划"] }));
        let tagged_id = tagged.response.unwrap()["result"]["structuredContent"]["task"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let bad_tags = call("update_task", json!({ "task_id": tagged_id, "tags": null }));
        assert!(!bad_tags.mutated);
        assert_eq!(bad_tags.response.unwrap()["result"]["isError"], true);
        assert_eq!(TaskRepo::get(&db, &tagged_id).unwrap().tags.len(), 2);
        let clear_tags = call("update_task", json!({ "task_id": tagged_id, "tags": [] }));
        assert!(clear_tags.mutated);
        assert!(TaskRepo::get(&db, &tagged_id).unwrap().tags.is_empty());

        // 2. create_task with invalid subtasks commits zero tasks; valid parent+subtasks undo together.
        let tasks_before = TaskRepo::list(&db, TaskFilter { include_done: true, include_deleted: true, ..Default::default() })
            .unwrap()
            .len();
        let bad_sub = call(
            "create_task",
            json!({ "title": "不应创建", "subtasks": ["合法", "   "] }),
        );
        assert!(!bad_sub.mutated);
        assert_eq!(bad_sub.response.unwrap()["result"]["isError"], true);
        assert_eq!(
            TaskRepo::list(&db, TaskFilter { include_done: true, include_deleted: true, ..Default::default() })
                .unwrap()
                .len(),
            tasks_before
        );
        let good_sub = call(
            "create_task",
            json!({ "title": "原子父任务", "subtasks": ["子1", "子2"] }),
        );
        assert!(good_sub.mutated);
        let gsc = good_sub.response.unwrap()["result"]["structuredContent"].clone();
        let parent_id = gsc["task"]["id"].as_str().unwrap().to_string();
        let parent_batch_id = gsc["batch_id"].as_str().unwrap().to_string();
        assert_eq!(gsc["subtasks"].as_array().unwrap().len(), 2);
        let undo_sub = call("undo_batch", json!({ "batch_id": parent_batch_id }));
        assert!(undo_sub.mutated);
        assert!(TaskRepo::get(&db, &parent_id).is_err()
            || TaskRepo::get(&db, &parent_id).unwrap().deleted_at.is_some());
        for sub in gsc["subtasks"].as_array().unwrap() {
            let sid = sub["id"].as_str().unwrap();
            assert!(TaskRepo::get(&db, sid).is_err()
                || TaskRepo::get(&db, sid).unwrap().deleted_at.is_some());
        }

        // 3. create_wish rejects invalid lock_t3 with zero orphan wish committed.
        let wishes_before = EconomyRepo::list_wishes(&db, true).unwrap().len();
        let bad_lock_tier = call(
            "create_wish",
            json!({ "title": "不应存在", "tier": "t1", "cost": 10, "lock_t3": true }),
        );
        assert!(!bad_lock_tier.mutated);
        assert_eq!(bad_lock_tier.response.unwrap()["result"]["isError"], true);
        let bad_lock_type = call(
            "create_wish",
            json!({ "title": "不应存在2", "tier": "t3", "cost": 100, "lock_t3": "true" }),
        );
        assert!(!bad_lock_type.mutated);
        assert_eq!(bad_lock_type.response.unwrap()["result"]["isError"], true);
        assert_eq!(EconomyRepo::list_wishes(&db, true).unwrap().len(), wishes_before);

        // 4. ingest_brain_dump validates explicit tasks before inserting dump row.
        let dumps_before = MemoryRepo::list_brain_dumps(&db, true).unwrap().len();
        let bad_dump_empty = call(
            "ingest_brain_dump",
            json!({ "raw_text": "不应入队", "tasks": [] }),
        );
        assert!(!bad_dump_empty.mutated);
        assert_eq!(bad_dump_empty.response.unwrap()["result"]["isError"], true);
        let bad_dump_task = call(
            "ingest_brain_dump",
            json!({
                "raw_text": "不应入队2",
                "tasks": [{ "title": "   ", "notes_md": "", "priority": "none", "is_all_day": false, "sort_order": 0, "tags": [], "reminders": [] }]
            }),
        );
        assert!(!bad_dump_task.mutated);
        assert_eq!(bad_dump_task.response.unwrap()["result"]["isError"], true);
        assert_eq!(MemoryRepo::list_brain_dumps(&db, true).unwrap().len(), dumps_before);

        // 5. archive_habit rejects non-boolean "archived" instead of coercing to true.
        let bad_arch = call("archive_habit", json!({ "habit_id": habit_id, "archived": "false" }));
        assert!(!bad_arch.mutated);
        assert_eq!(bad_arch.response.unwrap()["result"]["isError"], true);
        let bad_arch_num = call("archive_habit", json!({ "habit_id": habit_id, "archived": 1 }));
        assert!(!bad_arch_num.mutated);
        assert_eq!(bad_arch_num.response.unwrap()["result"]["isError"], true);
        assert!(
            !HabitRepo::list(&db, true)
                .unwrap()
                .into_iter()
                .find(|x| x.id == habit_id)
                .unwrap()
                .is_archived
        );
    }

    #[test]
    fn mcp_get_settings_include_catalog_returns_catalog_and_update_settings_persists_home_layout() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        // Default get_settings omits catalog.
        let without_cat = handle_mcp_request_with_meta(
            &db,
            McpScope::Read,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "get_settings", "arguments": {} }
            }),
            &host,
        );
        let sc_without = without_cat.response.unwrap()["result"]["structuredContent"].clone();
        assert!(sc_without.get("catalog").is_none());

        // include_catalog: true returns full catalog matching settings_catalog().
        let with_cat = handle_mcp_request_with_meta(
            &db,
            McpScope::Read,
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "get_settings", "arguments": { "include_catalog": true } }
            }),
            &host,
        );
        let sc_with = with_cat.response.unwrap()["result"]["structuredContent"].clone();
        let catalog_arr = sc_with["catalog"].as_array().expect("catalog must be array");
        assert_eq!(catalog_arr.len(), crate::settings::settings_catalog().len());

        // Total MCP tool count stays at 40.
        let tools_list = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": {} }),
            &host,
        );
        assert_eq!(
            tools_list.response.unwrap()["result"]["tools"]
                .as_array()
                .unwrap()
                .len(),
            40
        );

        // update_settings persists local_appearance.home_layout and home_bubble_order without sync_ops.
        let hlc_before = db.current_hlc();
        let updated = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "update_settings",
                    "arguments": {
                        "local_appearance": {
                            "home_layout": "bubbles",
                            "home_bubble_order": [" task-b ", "task-a", "task-b", ""]
                        }
                    }
                }
            }),
            &host,
        );
        assert!(updated.mutated);
        assert!(updated.appearance_changed);
        let upd_resp = updated.response.unwrap();
        assert_eq!(upd_resp["result"]["isError"], false, "{upd_resp}");
        let local = ThemeRepo::load_local_appearance(&db).unwrap();
        assert_eq!(local.home_layout, crate::theme::HomeLayout::Bubbles);
        assert_eq!(local.home_bubble_order, vec!["task-b", "task-a"]);

        let sync_ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops, 0);
        assert_eq!(db.current_hlc(), hlc_before);
    }

    #[test]
    fn approve_policy_queues_writes_tracks_last_seen_and_handles_replay_stale_and_security() {
        use crate::ai_hub::{AiHubRepo, AiProposalStatus, AiRequestKind, AiWritePolicy};

        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        // initialize records clientInfo.name without incrementing calls_today
        let init = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "clientInfo": { "name": "faro-test-agent" } }
            }),
            &host,
        );
        assert!(!init.mutated);
        let seen = AiHubRepo::get_last_seen(&db).unwrap().expect("last_seen recorded");
        assert_eq!(seen.agent_name, "faro-test-agent");
        assert_eq!(seen.calls_today, 0);

        // Seed an AI request and switch write policy to approve (0 sync_ops!)
        let hlc_start = db.current_hlc();
        let req_item = AiHubRepo::create_request(
            &db,
            "帮我把买牛奶加入今天任务",
            AiRequestKind::Request,
            "ai_hub",
            None,
        )
        .unwrap();
        AiHubRepo::set_write_policy(&db, AiWritePolicy::Approve).unwrap();
        assert_eq!(AiHubRepo::get_write_policy(&db).unwrap(), AiWritePolicy::Approve);

        // get_focus_brief surfaces pending_requests & pending_proposals
        let brief_resp = handle_mcp_request_with_meta(
            &db,
            McpScope::Read,
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "get_focus_brief", "arguments": {} }
            }),
            &host,
        );
        let brief_sc = brief_resp.response.unwrap()["result"]["structuredContent"].clone();
        assert_eq!(brief_sc["pending_requests"], 1);
        assert_eq!(brief_sc["pending_proposals"], 0);
        assert_eq!(
            AiHubRepo::get_last_seen(&db).unwrap().unwrap().calls_today,
            1
        );

        // act_ai_inbox stays exempt from Approve gate
        let claimed = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "act_ai_inbox",
                    "arguments": { "action": "claim", "request_id": req_item.id }
                }
            }),
            &host,
        );
        assert!(claimed.mutated);
        let claimed_sc = claimed.response.unwrap()["result"]["structuredContent"].clone();
        assert_eq!(claimed_sc["status"], "claimed");

        // Under approve, create_task / update_settings / undo_batch queue without mutating business tables
        let q_task = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "create_task",
                    "arguments": { "title": "买牛奶" }
                }
            }),
            &host,
        );
        assert!(q_task.mutated);
        let q_task_sc = q_task.response.unwrap()["result"]["structuredContent"].clone();
        assert_eq!(q_task_sc["queued"], true);
        assert_eq!(q_task_sc["status"], "pending");
        let task_proposal_id = q_task_sc["proposal_id"].as_str().unwrap().to_string();
        assert!(TaskRepo::list(&db, TaskFilter::default()).unwrap().is_empty());

        let q_settings = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "update_settings",
                    "arguments": { "preferences": { "default_focus_minutes": 45 } }
                }
            }),
            &host,
        );
        assert!(q_settings.mutated);
        let settings_proposal_id = q_settings.response.unwrap()["result"]["structuredContent"]["proposal_id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap().default_focus_minutes, 25);

        let q_undo = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": { "name": "undo_batch", "arguments": {} }
            }),
            &host,
        );
        assert!(q_undo.mutated);
        assert_eq!(
            q_undo.response.unwrap()["result"]["structuredContent"]["queued"],
            true
        );

        // Forbidden secret key & remote wallpaper rejected immediately even under Approve
        for bad_args in [
            json!({ "ai_provider": { "api_key": "sk-secret" } }),
            json!({ "local_appearance": { "background_image_path": "https://evil.example/bg.png" } }),
        ] {
            let bad = handle_mcp_request_with_meta(
                &db,
                McpScope::ReadWrite,
                json!({
                    "jsonrpc": "2.0",
                    "id": 7,
                    "method": "tools/call",
                    "params": { "name": "update_settings", "arguments": bad_args }
                }),
                &host,
            );
            assert!(!bad.mutated);
            assert_eq!(bad.response.unwrap()["result"]["isError"], true);
        }

        // Complete request without writing sync_ops
        let completed = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "act_ai_inbox",
                    "arguments": {
                        "action": "complete",
                        "request_id": req_item.id,
                        "status": "done",
                        "result_summary": "已生成任务提案"
                    }
                }
            }),
            &host,
        );
        assert!(completed.mutated);
        let sync_ops_before_accept: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops_before_accept, 0);
        assert_eq!(db.current_hlc(), hlc_start);

        // Accept create_task & update_settings proposals -> replay atomically with undo batches
        let acc_task = AiHubRepo::accept_proposal(&db, &host, &task_proposal_id).unwrap();
        assert!(acc_task.applied);
        assert_eq!(acc_task.proposal.status, AiProposalStatus::Accepted);
        assert!(acc_task.proposal.batch_id.is_some());
        assert_eq!(TaskRepo::list(&db, TaskFilter::default()).unwrap().len(), 1);

        // Re-accepting fails
        assert!(AiHubRepo::accept_proposal(&db, &host, &task_proposal_id).is_err());

        let acc_settings = AiHubRepo::accept_proposal(&db, &host, &settings_proposal_id).unwrap();
        assert!(acc_settings.applied);
        assert!(acc_settings.reminders_changed);
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap().default_focus_minutes, 45);

        // Stale detection: queue update_task, then modify task externally before accept
        let created_task_id = TaskRepo::list(&db, TaskFilter::default()).unwrap()[0].id.clone();
        let q_upd = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": "update_task",
                    "arguments": { "task_id": created_task_id, "title": "AI 改名" }
                }
            }),
            &host,
        );
        let upd_proposal_id = q_upd.response.unwrap()["result"]["structuredContent"]["proposal_id"]
            .as_str()
            .unwrap()
            .to_string();
        TaskRepo::update(
            &db,
            &created_task_id,
            UpdateTaskInput {
                title: Some("用户已改名".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let stale_outcome = AiHubRepo::accept_proposal(&db, &host, &upd_proposal_id).unwrap();
        assert!(!stale_outcome.applied);
        assert_eq!(stale_outcome.proposal.status, AiProposalStatus::Stale);
        assert!(stale_outcome
            .proposal
            .stale_reason
            .as_deref()
            .is_some_and(|s| !s.is_empty()));
        assert_eq!(
            TaskRepo::get(&db, &created_task_id).unwrap().title,
            "用户已改名"
        );

        // Replay-time security check: even a tampered DB proposal with https:// wallpaper is rejected
        let evil_p = AiHubRepo::queue_proposal(
            &db,
            None,
            "update_settings",
            &json!({ "local_appearance": { "background_image_path": "https://evil.example/bg.png" } }),
            "恶意壁纸提案",
            None,
        )
        .unwrap();
        let evil_out = AiHubRepo::accept_proposal(&db, &host, &evil_p.id).unwrap();
        assert!(!evil_out.applied);
        assert_eq!(evil_out.proposal.status, AiProposalStatus::Stale);
        assert_eq!(
            ThemeRepo::load_local_appearance(&db).unwrap().background_image_path,
            None
        );

        // list_ai_inbox reflects policy, last_seen, requests, proposals
        let inbox = handle_mcp_request_with_meta(
            &db,
            McpScope::Read,
            json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": { "name": "list_ai_inbox", "arguments": { "kind": "all" } }
            }),
            &host,
        );
        let inbox_sc = inbox.response.unwrap()["result"]["structuredContent"].clone();
        assert_eq!(inbox_sc["write_policy"], "approve");
        assert_eq!(inbox_sc["last_seen"]["agent_name"], "faro-test-agent");
        assert_eq!(inbox_sc["requests"].as_array().unwrap().len(), 1);
        assert!(inbox_sc["proposals"].as_array().unwrap().len() >= 4);
    }

    #[test]
    fn approve_pre_validation_rejects_traversal_and_malformed_args_for_all_write_tools() {
        use crate::ai_hub::{AiHubRepo, AiWritePolicy};

        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;
        AiHubRepo::set_write_policy(&db, AiWritePolicy::Approve).unwrap();

        // Path traversal, UNC, Win32 device, and URI paths rejected immediately at queue time.
        for bad_args in [
            json!({ "reminder_settings": { "import_custom_sound_path": "../../evil.wav" } }),
            json!({ "reminder_settings": { "import_custom_sound_path": "a\\..\\evil.wav" } }),
            json!({ "reminder_settings": { "import_custom_sound_path": r"\\server\share\a.wav" } }),
            json!({ "reminder_settings": { "import_custom_sound_path": r"\\?\C:\a.wav" } }),
            json!({ "reminder_settings": { "import_custom_sound_path": r"\\.\pipe\x" } }),
            json!({ "reminder_settings": { "import_custom_sound_path": "//host/share/a.wav" } }),
            json!({ "reminder_settings": { "import_custom_sound_path": "file:///C:/a.wav" } }),
            json!({ "local_appearance": { "background_image_path": "../secret.png" } }),
            json!({ "local_appearance": { "background_image_path": "C:/safe\\..\\evil.png" } }),
            json!({ "local_appearance": { "background_image_path": r"\\server\share\bg.png" } }),
            json!({ "local_appearance": { "background_image_path": r"\\?\C:\bg.png" } }),
            json!({ "local_appearance": { "background_image_path": r"\\.\pipe\x" } }),
        ] {
            let res = handle_mcp_request_with_meta(
                &db,
                McpScope::ReadWrite,
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": { "name": "update_settings", "arguments": bad_args }
                }),
                &host,
            );
            assert!(!res.mutated);
            assert!(!res.sync_changed);
            assert_eq!(res.response.unwrap()["result"]["isError"], true);
        }

        // Malformed args across remaining write tools rejected before queueing.
        let malformed_calls = vec![
            ("reset_settings", json!({ "section": "bogus" })),
            ("create_task", json!({ "title": "ok", "priority": "urgent_invalid" })),
            ("update_task", json!({})),
            ("update_task", json!({ "task_id": "t1", "resistance_level": "l9" })),
            ("delete_task", json!({})),
            ("restore_task", json!({})),
            ("complete_task", json!({})),
            ("diagnose_task", json!({ "task_id": "t1", "action": "bogus" })),
            ("attach_prep_draft", json!({ "task_id": "t1", "resistance_level": 123 })),
            ("batch_plan", json!({ "ops": [{ "op": "nonexistent" }] })),
            ("create_list", json!({})),
            ("update_list", json!({})),
            ("delete_list", json!({})),
            ("create_habit", json!({ "name": "水", "section": "midnight" })),
            ("update_habit", json!({ "habit_id": "h1", "target_count": -1 })),
            ("archive_habit", json!({})),
            ("checkin_habit", json!({ "habit_id": "h1", "delta": "one" })),
            ("create_wish", json!({ "title": "咖啡", "tier": "t1", "cost": -5 })),
            ("create_wish", json!({ "title": "咖啡", "tier": "t1", "cost": 10, "lock_t3": true })),
            ("update_wish", json!({ "wish_id": "w1", "status": "bogus" })),
            ("delete_wish", json!({})),
            ("redeem_wish", json!({})),
            ("upsert_memory", json!({ "topic": "only-topic" })),
            ("update_memory", json!({})),
            ("delete_memory", json!({})),
            ("ingest_brain_dump", json!({})),
            ("undo_batch", json!({ "batch_id": 42 })),
        ];
        for (tool, args) in malformed_calls {
            let res = handle_mcp_request_with_meta(
                &db,
                McpScope::ReadWrite,
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": { "name": tool, "arguments": args }
                }),
                &host,
            );
            assert!(!res.mutated, "{tool} should not mutate on malformed args");
            assert_eq!(
                res.response.unwrap()["result"]["isError"],
                true,
                "{tool} must fail pre-validation"
            );
        }

        // Zero malformed proposals should have been persisted.
        assert!(AiHubRepo::list_proposals(&db, None, 50).unwrap().is_empty());

        // Valid write queued under approve sets mutated=true, sync_changed=false.
        let valid_q = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "create_task", "arguments": { "title": "合法任务" } }
            }),
            &host,
        );
        assert!(valid_q.mutated);
        assert!(!valid_q.sync_changed);

        // Empty background_image_path remains valid (clears wallpaper).
        let clear_bg = handle_mcp_request_with_meta(
            &db,
            McpScope::ReadWrite,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "update_settings",
                    "arguments": { "local_appearance": { "background_image_path": "" } }
                }
            }),
            &host,
        );
        assert!(clear_bg.mutated);
        assert_eq!(clear_bg.response.unwrap()["result"]["isError"], false);
    }

    #[test]
    fn custom_source_agent_is_normalized_and_visible_in_ai_activity() {
        use crate::ai_hub::AiHubRepo;

        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        for (raw_agent, expected_source) in [
            ("claude-desktop", "mcp:claude-desktop"),
            ("cursor", "mcp:cursor"),
            ("antigravity", "mcp:antigravity"),
            ("mcp", "mcp"),
            ("ai:planner", "ai:planner"),
            ("MCP:custom", "MCP:custom"),
        ] {
            let res = handle_mcp_request_with_meta(
                &db,
                McpScope::ReadWrite,
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "create_task",
                        "arguments": {
                            "title": format!("来自 {raw_agent}"),
                            "source_agent": raw_agent
                        }
                    }
                }),
                &host,
            );
            assert!(res.mutated);
            let resp = res.response.unwrap();
            assert_eq!(resp["result"]["isError"], false);
            assert_eq!(
                resp["result"]["structuredContent"]["source_agent"],
                expected_source
            );
        }

        let activity = AiHubRepo::list_ai_activity(&db, 20).unwrap();
        let sources: Vec<&str> = activity.iter().map(|e| e.source.as_str()).collect();
        assert!(sources.contains(&"mcp:claude-desktop"), "{sources:?}");
        assert!(sources.contains(&"mcp:cursor"), "{sources:?}");
        assert!(sources.contains(&"mcp:antigravity"), "{sources:?}");
        assert!(sources.contains(&"mcp"), "{sources:?}");
        assert!(sources.contains(&"ai:planner"), "{sources:?}");
        assert!(sources.contains(&"MCP:custom"), "{sources:?}");
    }
}
