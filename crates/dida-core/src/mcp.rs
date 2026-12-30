use chrono::Utc;
use serde_json::{json, Value};

use crate::db::DidaDb;
use crate::economy::EconomyRepo;
use crate::error::{DidaError, Result};
use crate::memory::{McpScope, MemoryRepo};
use crate::models::{
    CreateTaskInput, DiagnoseAction, Priority, ResistanceLevel, TaskFilter, TaskView,
    UpdateTaskInput,
};
use crate::planning::conflicts::{ms_to_local_date, parse_tz};
use crate::planning::{BatchOp, PlanningEngine};
use crate::recurrence::HolidayCalendar;
use crate::repo::TaskRepo;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const DEFAULT_TZ: &str = "Asia/Shanghai";

pub fn handle_mcp_request(db: &DidaDb, scope: McpScope, req: Value) -> Option<Value> {
    let Some(obj) = req.as_object() else {
        return Some(jsonrpc_error(Value::Null, -32600, "Invalid Request"));
    };
    let id = obj.get("id").cloned();
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return id.map(|req_id| jsonrpc_error(req_id, -32600, "Invalid Request: missing method"));
    };

    // Notifications (no id, or notifications/*) never receive a JSON-RPC response.
    if method.starts_with("notifications/") || id.is_none() {
        return None;
    }
    let req_id = id.unwrap();
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => Some(jsonrpc_ok(
            req_id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {
                        "listChanged": false
                    }
                },
                "serverInfo": {
                    "name": "dida-core-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
        )),
        "ping" => Some(jsonrpc_ok(req_id, json!({}))),
        "tools/list" => Some(jsonrpc_ok(req_id, json!({ "tools": mcp_tool_definitions() }))),
        "tools/call" => {
            let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                return Some(jsonrpc_error(
                    req_id,
                    -32602,
                    "Invalid params: missing tool name",
                ));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            let Some(requires_write) = tool_requires_write(tool_name) else {
                return Some(jsonrpc_error(
                    req_id,
                    -32602,
                    &format!("unknown tool: {tool_name}"),
                ));
            };
            if requires_write && scope == McpScope::Read {
                return Some(jsonrpc_error(
                    req_id,
                    -32003,
                    "insufficient scope: read-only token",
                ));
            }

            match dispatch_tool_call(db, tool_name, &args) {
                Ok(data) => {
                    let text = serde_json::to_string(&data).unwrap_or_else(|_| "{}".to_string());
                    Some(jsonrpc_ok(
                        req_id,
                        json!({
                            "content": [
                                {
                                    "type": "text",
                                    "text": text
                                }
                            ],
                            "structuredContent": data,
                            "isError": false
                        }),
                    ))
                }
                Err(err) => Some(jsonrpc_ok(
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
                )),
            }
        }
        _ => Some(jsonrpc_error(
            req_id,
            -32601,
            &format!("Method not found: {method}"),
        )),
    }
}

fn tool_requires_write(name: &str) -> Option<bool> {
    match name {
        "get_focus_brief"
        | "list_tasks"
        | "get_wish_summary"
        | "list_memories"
        | "list_brain_dumps" => Some(false),
        "attach_prep_draft"
        | "create_task"
        | "complete_task"
        | "diagnose_task"
        | "ingest_brain_dump"
        | "upsert_memory"
        | "redeem_wish" => Some(true),
        _ => None,
    }
}

fn dispatch_tool_call(db: &DidaDb, tool_name: &str, args: &Value) -> Result<Value> {
    let tz = args
        .get("tz")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_TZ);
    let today = resolve_date_arg(args.get("date").and_then(Value::as_str), tz)?;
    let source_agent = args
        .get("source_agent")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("mcp");

    match tool_name {
        "get_focus_brief" => {
            let brief = MemoryRepo::build_focus_brief(db, &today, tz)?;
            to_val(brief)
        }
        "list_tasks" => {
            let view = match args.get("view").and_then(Value::as_str) {
                None => None,
                Some("inbox") => Some(TaskView::Inbox),
                Some("today") => Some(TaskView::Today { date: today }),
                Some("next7") => Some(TaskView::Next7Days { from_date: today }),
                Some("completed") => Some(TaskView::Completed),
                Some("trash") => Some(TaskView::Trash),
                Some(other) => {
                    return Err(DidaError::Validation(format!("invalid view '{other}'")));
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
                include_deleted: false,
                timezone: Some(tz.to_string()),
                ..Default::default()
            };
            let tasks = TaskRepo::list(db, filter)?;
            to_val(tasks)
        }
        "get_wish_summary" => {
            let include_archived = args
                .get("include_archived")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let summary = EconomyRepo::get_summary(db, &today)?;
            let wishes = EconomyRepo::list_wishes(db, include_archived)?;
            Ok(json!({
                "summary": summary,
                "wishes": wishes,
            }))
        }
        "list_memories" => {
            let include_muted = args
                .get("include_muted")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let memories = MemoryRepo::list_memories(db, include_muted)?;
            to_val(memories)
        }
        "list_brain_dumps" => {
            let include_resolved = args
                .get("include_resolved")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let dumps = MemoryRepo::list_brain_dumps(db, include_resolved)?;
            to_val(dumps)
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
            Ok(json!({
                "task": task,
                "batch_id": batch_res.batch_id,
                "source_agent": source_agent,
            }))
        }
        "create_task" => {
            let title = required_str(args, "title")?.to_string();
            let priority = match args.get("priority") {
                None | Some(Value::Null) => Priority::None,
                Some(Value::Number(n)) => Priority::from_i64(n.as_i64().unwrap_or(0))?,
                Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
                    "none" | "0" => Priority::None,
                    "low" | "1" => Priority::Low,
                    "medium" | "2" => Priority::Medium,
                    "high" | "3" => Priority::High,
                    _ => return Err(DidaError::Validation(format!("invalid priority '{s}'"))),
                },
                _ => return Err(DidaError::Validation("invalid priority type".into())),
            };
            let resistance_level = match args.get("resistance_level").and_then(Value::as_str) {
                Some(raw) => ResistanceLevel::parse(raw)?,
                None => ResistanceLevel::L1,
            };
            let tags = args
                .get("tags")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let input = CreateTaskInput {
                title,
                notes_md: args
                    .get("notes_md")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                list_id: args
                    .get("list_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                parent_task_id: args
                    .get("parent_task_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                priority,
                start_date: args
                    .get("start_date")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                end_date: args
                    .get("end_date")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                start_at: args.get("start_at").and_then(Value::as_i64),
                end_at: args.get("end_at").and_then(Value::as_i64),
                is_all_day: args
                    .get("is_all_day")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                timezone: Some(tz.to_string()),
                resistance_level,
                micro_step_0: args
                    .get("micro_step_0")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                prep_draft_md: args
                    .get("prep_draft_md")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                tags,
                ..Default::default()
            };
            let cal = HolidayCalendar::bundled();
            let summary = format!("mcp:create_task:{}", input.title.trim());
            let batch_res = PlanningEngine::execute_batch(
                db,
                vec![BatchOp::Add(input)],
                source_agent,
                &summary,
                false,
                false,
                tz,
                &cal,
            )?;
            let id = batch_res.applied_ids.first().cloned().unwrap_or_default();
            let task = TaskRepo::get(db, &id)?;
            Ok(json!({
                "task": task,
                "batch_id": batch_res.batch_id,
                "source_agent": source_agent,
            }))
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
            let reward = if claim_reward && occurrence_key.is_none() && task.recurrence_rule_json.is_none()
            {
                EconomyRepo::claim_task_completion_reward(db, task_id, &today, None).ok()
            } else {
                None
            };
            Ok(json!({
                "task": task,
                "reward": reward,
                "batch_id": batch_res.batch_id,
                "source_agent": source_agent,
            }))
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
            Ok(json!({
                "task": task,
                "action": action,
                "source_agent": source_agent,
            }))
        }
        "ingest_brain_dump" => {
            let explicit_tasks: Option<Vec<CreateTaskInput>> = match args.get("tasks") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value::<Vec<CreateTaskInput>>(v.clone()).map_err(
                    |e| DidaError::Validation(format!("invalid tasks payload: {e}")),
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
                return to_val(resolved);
            }
            let raw_text = required_str(args, "raw_text")?;
            let dump_source = args
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("mcp");
            let dump = MemoryRepo::add_brain_dump(db, raw_text, dump_source)?;
            if explicit_tasks.is_some()
                || args
                    .get("resolve_immediately")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            {
                let resolved = MemoryRepo::resolve_brain_dump(
                    db,
                    &dump.id,
                    explicit_tasks,
                    tz,
                    source_agent,
                )?;
                to_val(resolved)
            } else {
                Ok(json!({ "dump": dump }))
            }
        }
        "upsert_memory" => {
            let topic = required_str(args, "topic")?;
            let summary = required_str(args, "summary")?;
            let mem = MemoryRepo::upsert_memory(db, topic, summary, source_agent)?;
            to_val(mem)
        }
        "redeem_wish" => {
            let wish_id = required_str(args, "wish_id")?;
            let res = EconomyRepo::redeem_wish(db, wish_id)?;
            to_val(res)
        }
        _ => Err(DidaError::Validation(format!("unknown tool: {tool_name}"))),
    }
}

fn required_str<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DidaError::Validation(format!("missing required string argument '{key}'")))
}

fn resolve_date_arg(raw: Option<&str>, tz: &str) -> Result<String> {
    if let Some(d) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        crate::recurrence::parse_date_strict("date", d)?;
        return Ok(d.to_string());
    }
    let zone = parse_tz(tz)?;
    let today = ms_to_local_date(Utc::now().timestamp_millis(), zone);
    Ok(today.format("%Y-%m-%d").to_string())
}

fn to_val<T: serde::Serialize>(v: T) -> Result<Value> {
    serde_json::to_value(v)
        .map_err(|e| DidaError::Validation(format!("serialization error: {e}")))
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
            "name": "list_tasks",
            "description": "List tasks filtered by view (inbox, today, next7, completed, trash), list_id, or tag.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["inbox", "today", "next7", "completed", "trash"] },
                    "date": { "type": "string" },
                    "list_id": { "type": "string" },
                    "tag": { "type": "string" },
                    "include_done": { "type": "boolean" },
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
            "name": "list_brain_dumps",
            "description": "List pending (or all) brain dump queue entries waiting to be structured into tasks.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_resolved": { "type": "boolean" }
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
            "name": "create_task",
            "description": "Create a new task (recorded in undo history).",
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "type": "object",
                "required": ["title"],
                "properties": {
                    "title": { "type": "string" },
                    "notes_md": { "type": "string" },
                    "priority": { "type": "string", "enum": ["none", "low", "medium", "high"] },
                    "resistance_level": { "type": "string", "enum": ["l1", "l2", "l3"] },
                    "start_date": { "type": "string" },
                    "list_id": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "micro_step_0": { "type": "string" },
                    "prep_draft_md": { "type": "string" },
                    "source_agent": { "type": "string" }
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
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::{CreateWishInput, WishTier};

    #[test]
    fn mcp_lifecycle_and_read_scope_enforces_32003_on_write_tools() {
        let db = DidaDb::open_in_memory().unwrap();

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

        // tools/list returns all 12 tools
        let list = handle_mcp_request(
            &db,
            McpScope::Read,
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
        )
        .unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 12);

        // Read tools succeed under McpScope::Read
        for tool in [
            "get_focus_brief",
            "list_tasks",
            "get_wish_summary",
            "list_memories",
            "list_brain_dumps",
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
        let db = DidaDb::open_in_memory().unwrap();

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
        assert_eq!(undone.source, "claude-desktop");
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
        assert!(completed["result"]["structuredContent"]["reward"]["spend_awarded"].as_i64().unwrap() >= 50);

        let wish = EconomyRepo::create_wish(
            &db,
            CreateWishInput {
                tier: WishTier::T1,
                title: "气泡水".into(),
                cost: 20,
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
}
