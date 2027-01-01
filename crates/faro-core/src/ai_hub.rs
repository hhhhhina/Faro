use std::collections::BTreeSet;

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::mcp::{self, McpHostOps};
use crate::planning::BatchUndoEntry;
use crate::settings::{APP_PREFERENCES_META_KEY, DEVICE_REMINDER_SETTINGS_META_KEY};
use crate::theme::{LOCAL_APPEARANCE_META_KEY, THEME_CONFIG_META_KEY};

pub const AI_WRITE_POLICY_META_KEY: &str = "ai_write_policy";
pub const AI_LAST_SEEN_META_KEY: &str = "ai_last_seen";

const MAX_LIST_LIMIT: usize = 500;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiWritePolicy {
    #[default]
    Auto,
    Approve,
}

impl AiWritePolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Approve => "approve",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "approve" => Ok(Self::Approve),
            _ => Err(FaroError::Validation(format!(
                "invalid ai_write_policy '{value}': expected auto|approve"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiLastSeen {
    pub agent_name: String,
    pub seen_at: i64,
    pub calls_today: u32,
    pub day_key: String,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiRequestKind {
    Dump,
    #[default]
    Request,
}

impl AiRequestKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dump => "dump",
            Self::Request => "request",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "dump" => Ok(Self::Dump),
            "request" => Ok(Self::Request),
            _ => Err(FaroError::Validation(format!(
                "invalid ai request kind '{value}': expected dump|request"
            ))),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiRequestStatus {
    #[default]
    Pending,
    Claimed,
    Done,
    Rejected,
    Cancelled,
    Processed,
    Dismissed,
}

impl AiRequestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Claimed => "claimed",
            Self::Done => "done",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
            Self::Processed => "processed",
            Self::Dismissed => "dismissed",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "pending" => Ok(Self::Pending),
            "claimed" => Ok(Self::Claimed),
            "done" => Ok(Self::Done),
            "rejected" => Ok(Self::Rejected),
            "cancelled" => Ok(Self::Cancelled),
            "processed" => Ok(Self::Processed),
            "dismissed" => Ok(Self::Dismissed),
            _ => Err(FaroError::Validation(format!(
                "invalid ai request status '{value}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiRequest {
    pub id: String,
    pub text: String,
    pub source: String,
    pub kind: AiRequestKind,
    pub status: AiRequestStatus,
    pub context_json: Option<Value>,
    pub result_summary: Option<String>,
    pub batch_id: Option<String>,
    pub created_at: i64,
    pub claimed_at: Option<i64>,
    pub done_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProposalStatus {
    #[default]
    Pending,
    Applying,
    Accepted,
    Rejected,
    Stale,
}

impl AiProposalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Applying => "applying",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Stale => "stale",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "pending" => Ok(Self::Pending),
            "applying" => Ok(Self::Applying),
            "accepted" => Ok(Self::Accepted),
            "rejected" => Ok(Self::Rejected),
            "stale" => Ok(Self::Stale),
            _ => Err(FaroError::Validation(format!(
                "invalid ai proposal status '{value}': expected pending|applying|accepted|rejected|stale"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiProposal {
    pub id: String,
    pub request_id: Option<String>,
    pub tool: String,
    pub args: Value,
    pub summary: String,
    pub status: AiProposalStatus,
    pub stale_reason: Option<String>,
    pub created_at: i64,
    pub decided_at: Option<i64>,
    pub batch_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiHubStatus {
    pub write_policy: AiWritePolicy,
    pub last_seen: Option<AiLastSeen>,
    pub pending_requests: usize,
    pub pending_proposals: usize,
    pub tool_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiProposalAcceptOutcome {
    pub proposal: AiProposal,
    pub applied: bool,
    pub mutated: bool,
    #[serde(default)]
    pub sync_changed: bool,
    pub appearance_changed: bool,
    pub reminders_changed: bool,
    pub result: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiAcceptAllOutcome {
    pub accepted: usize,
    pub stale: usize,
    pub outcomes: Vec<AiProposalAcceptOutcome>,
}

pub struct AiHubRepo;

impl AiHubRepo {
    pub fn get_write_policy(db: &FaroDb) -> Result<AiWritePolicy> {
        let raw: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [AI_WRITE_POLICY_META_KEY],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => AiWritePolicy::parse(&s),
            None => Ok(AiWritePolicy::Auto),
        }
    }

    pub fn set_write_policy(db: &FaroDb, policy: AiWritePolicy) -> Result<AiWritePolicy> {
        let now = Utc::now().timestamp_millis();
        // Device-local only: NEVER write sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![AI_WRITE_POLICY_META_KEY, policy.as_str(), now],
            )?;
            Ok(policy)
        })
    }

    pub fn get_last_seen(db: &FaroDb) -> Result<Option<AiLastSeen>> {
        let raw: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [AI_LAST_SEEN_META_KEY],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => {
                let parsed: AiLastSeen = serde_json::from_str(&s).map_err(|e| {
                    FaroError::Validation(format!("corrupt {AI_LAST_SEEN_META_KEY} metadata: {e}"))
                })?;
                Ok(Some(parsed))
            }
            None => Ok(None),
        }
    }

    pub fn record_agent_seen(
        db: &FaroDb,
        agent_name: Option<&str>,
        increment_call: bool,
    ) -> Result<AiLastSeen> {
        let now = Utc::now();
        let now_ms = now.timestamp_millis();
        let day_key = now.format("%Y-%m-%d").to_string();
        let cleaned_name = agent_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        // Device-local only: NEVER write sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            let existing: Option<AiLastSeen> = tx
                .query_row(
                    "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                    [AI_LAST_SEEN_META_KEY],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .and_then(|s| serde_json::from_str(&s).ok());

            let (prev_name, prev_calls) = match existing {
                Some(prev) if prev.day_key == day_key => (prev.agent_name, prev.calls_today),
                Some(prev) => (prev.agent_name, 0),
                None => ("mcp".to_string(), 0),
            };
            let next = AiLastSeen {
                agent_name: cleaned_name.unwrap_or(prev_name),
                seen_at: now_ms,
                calls_today: prev_calls.saturating_add(u32::from(increment_call)),
                day_key,
            };
            let serialized = serde_json::to_string(&next).map_err(|e| {
                FaroError::Validation(format!("failed to serialize {AI_LAST_SEEN_META_KEY}: {e}"))
            })?;
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![AI_LAST_SEEN_META_KEY, serialized, now_ms],
            )?;
            Ok(next)
        })
    }

    pub fn get_status(db: &FaroDb) -> Result<AiHubStatus> {
        let write_policy = Self::get_write_policy(db)?;
        let last_seen = Self::get_last_seen(db)?;
        let (pending_requests, pending_proposals) = {
            let conn = db.conn();
            let reqs: i64 = conn.query_row(
                "SELECT COUNT(*) FROM brain_dump_queue
                 WHERE kind = 'request' AND status = 'pending' AND deleted_at IS NULL",
                [],
                |r| r.get(0),
            )?;
            let props: i64 = conn.query_row(
                "SELECT COUNT(*) FROM ai_proposals WHERE status = 'pending'",
                [],
                |r| r.get(0),
            )?;
            (reqs.max(0) as usize, props.max(0) as usize)
        };
        Ok(AiHubStatus {
            write_policy,
            last_seen,
            pending_requests,
            pending_proposals,
            tool_count: mcp::MCP_TOOL_COUNT,
        })
    }

    pub fn create_request(
        db: &FaroDb,
        text: &str,
        kind: AiRequestKind,
        source: &str,
        context_json: Option<Value>,
    ) -> Result<AiRequest> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(FaroError::Validation("request text cannot be empty".into()));
        }
        let cleaned_source = {
            let s = source.trim();
            if s.is_empty() {
                match kind {
                    AiRequestKind::Request => "ai_hub",
                    AiRequestKind::Dump => "quick_capture",
                }
            } else {
                s
            }
        };
        let ctx_str = match &context_json {
            Some(v) if !v.is_null() => Some(serde_json::to_string(v).map_err(|e| {
                FaroError::Validation(format!("failed to serialize context_json: {e}"))
            })?),
            _ => None,
        };
        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO brain_dump_queue (
                    id, raw_text, source, kind, status, context_json,
                    result_summary, batch_id, result_task_ids_json,
                    created_at, claimed_at, done_at, updated_at, deleted_at
                ) VALUES (?1, ?2, ?3, ?4, 'pending', ?5, NULL, NULL, NULL, ?6, NULL, NULL, ?6, NULL)",
                params![id, trimmed, cleaned_source, kind.as_str(), ctx_str, now],
            )?;
            // Only dumps sync across devices; AI Hub requests are strictly device-local!
            if kind == AiRequestKind::Dump {
                let hlc = db.next_hlc();
                let patch = json!({
                    "id": id,
                    "raw_text": trimmed,
                    "source": cleaned_source,
                    "status": "pending",
                    "result_task_ids_json": Value::Null,
                    "created_at": now,
                    "updated_at": now,
                    "deleted_at": Value::Null,
                })
                .to_string();
                FaroDb::record_sync_op(tx, &device_id, hlc, "brain_dump", &id, &patch)?;
            }
            Ok(AiRequest {
                id,
                text: trimmed.to_string(),
                source: cleaned_source.to_string(),
                kind,
                status: AiRequestStatus::Pending,
                context_json,
                result_summary: None,
                batch_id: None,
                created_at: now,
                claimed_at: None,
                done_at: None,
                updated_at: now,
            })
        })
    }

    pub fn list_requests(
        db: &FaroDb,
        kind_filter: Option<AiRequestKind>,
        status_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<AiRequest>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let capped = limit.min(MAX_LIST_LIMIT) as i64;
        let parsed_status = match status_filter.map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(s) if s.eq_ignore_ascii_case("all") => None,
            Some(s) => Some(AiRequestStatus::parse(s)?),
        };

        let conn = db.conn();
        let mut sql = String::from(
            "SELECT id, raw_text, source, kind, status, context_json,
                    result_summary, batch_id, created_at, claimed_at, done_at, updated_at
             FROM brain_dump_queue
             WHERE deleted_at IS NULL",
        );
        let mut bind_vals: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(kind) = kind_filter {
            sql.push_str(" AND kind = ?");
            bind_vals.push(kind.as_str().to_string().into());
        }
        if let Some(status) = parsed_status {
            sql.push_str(" AND status = ?");
            bind_vals.push(status.as_str().to_string().into());
        }
        sql.push_str(" ORDER BY created_at DESC, id ASC LIMIT ?");
        bind_vals.push(capped.into());

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_vals), map_ai_request_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().collect()
    }

    pub fn claim_request(db: &FaroDb, id: &str) -> Result<AiRequest> {
        let now = Utc::now().timestamp_millis();
        // Device-local only: NEVER write sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            let mut item = load_request_in_tx(tx, id)?;
            if item.kind != AiRequestKind::Request {
                return Err(FaroError::Validation(format!(
                    "item {id} is not an AI request"
                )));
            }
            if item.status != AiRequestStatus::Pending {
                return Err(FaroError::Validation(format!(
                    "request {id} cannot be claimed from status '{}'",
                    item.status.as_str()
                )));
            }
            tx.execute(
                "UPDATE brain_dump_queue
                 SET status = 'claimed', claimed_at = ?1, updated_at = ?1
                 WHERE id = ?2 AND kind = 'request' AND status = 'pending' AND deleted_at IS NULL",
                params![now, id],
            )?;
            item.status = AiRequestStatus::Claimed;
            item.claimed_at = Some(now);
            item.updated_at = now;
            Ok(item)
        })
    }

    pub fn complete_request(
        db: &FaroDb,
        id: &str,
        status: &str,
        result_summary: Option<&str>,
        batch_id: Option<&str>,
    ) -> Result<AiRequest> {
        let target_status = match status.trim().to_ascii_lowercase().as_str() {
            "done" => AiRequestStatus::Done,
            "rejected" => AiRequestStatus::Rejected,
            other => {
                return Err(FaroError::Validation(format!(
                    "invalid completion status '{other}': expected done|rejected"
                )));
            }
        };
        let cleaned_summary = result_summary
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let cleaned_batch = batch_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let now = Utc::now().timestamp_millis();

        // Device-local only: NEVER write sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            let mut item = load_request_in_tx(tx, id)?;
            if item.kind != AiRequestKind::Request {
                return Err(FaroError::Validation(format!(
                    "item {id} is not an AI request"
                )));
            }
            if !matches!(item.status, AiRequestStatus::Pending | AiRequestStatus::Claimed) {
                return Err(FaroError::Validation(format!(
                    "request {id} cannot be completed from status '{}'",
                    item.status.as_str()
                )));
            }
            tx.execute(
                "UPDATE brain_dump_queue
                 SET status = ?1, result_summary = ?2, batch_id = ?3, done_at = ?4, updated_at = ?4
                 WHERE id = ?5 AND kind = 'request' AND deleted_at IS NULL",
                params![target_status.as_str(), cleaned_summary, cleaned_batch, now, id],
            )?;
            item.status = target_status;
            item.result_summary = cleaned_summary;
            item.batch_id = cleaned_batch;
            item.done_at = Some(now);
            item.updated_at = now;
            Ok(item)
        })
    }

    pub fn cancel_request(db: &FaroDb, id: &str) -> Result<AiRequest> {
        let now = Utc::now().timestamp_millis();
        // Device-local only: NEVER write sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            let mut item = load_request_in_tx(tx, id)?;
            if item.kind != AiRequestKind::Request {
                return Err(FaroError::Validation(format!(
                    "item {id} is not an AI request"
                )));
            }
            if !matches!(item.status, AiRequestStatus::Pending | AiRequestStatus::Claimed) {
                return Err(FaroError::Validation(format!(
                    "request {id} cannot be cancelled from status '{}'",
                    item.status.as_str()
                )));
            }
            tx.execute(
                "UPDATE brain_dump_queue
                 SET status = 'cancelled', done_at = ?1, updated_at = ?1
                 WHERE id = ?2 AND kind = 'request' AND deleted_at IS NULL",
                params![now, id],
            )?;
            item.status = AiRequestStatus::Cancelled;
            item.done_at = Some(now);
            item.updated_at = now;
            Ok(item)
        })
    }

    pub fn queue_proposal(
        db: &FaroDb,
        request_id: Option<&str>,
        tool: &str,
        args: &Value,
        summary: &str,
        expected_state_json: Option<Value>,
    ) -> Result<AiProposal> {
        let tool_trimmed = tool.trim();
        if tool_trimmed.is_empty() {
            return Err(FaroError::Validation("proposal tool cannot be empty".into()));
        }
        let cleaned_req_id = request_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let cleaned_summary = {
            let s = summary.trim();
            if s.is_empty() {
                tool_trimmed.to_string()
            } else {
                s.to_string()
            }
        };
        let args_json = serde_json::to_string(args)
            .map_err(|e| FaroError::Validation(format!("failed to serialize proposal args: {e}")))?;
        let expected_str = match expected_state_json {
            Some(v) if !v.is_null() => Some(serde_json::to_string(&v).map_err(|e| {
                FaroError::Validation(format!("failed to serialize expected_state_json: {e}"))
            })?),
            _ => None,
        };
        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();

        // Device-local only: NEVER write sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO ai_proposals (
                    id, request_id, tool, args_json, summary, expected_state_json,
                    status, stale_reason, created_at, decided_at, batch_id
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', NULL, ?7, NULL, NULL)",
                params![
                    id,
                    cleaned_req_id,
                    tool_trimmed,
                    args_json,
                    cleaned_summary,
                    expected_str,
                    now
                ],
            )?;
            Ok(AiProposal {
                id,
                request_id: cleaned_req_id,
                tool: tool_trimmed.to_string(),
                args: args.clone(),
                summary: cleaned_summary,
                status: AiProposalStatus::Pending,
                stale_reason: None,
                created_at: now,
                decided_at: None,
                batch_id: None,
            })
        })
    }

    pub fn list_proposals(
        db: &FaroDb,
        status_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<AiProposal>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let capped = limit.min(MAX_LIST_LIMIT) as i64;
        let parsed_status = match status_filter.map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(s) if s.eq_ignore_ascii_case("all") => None,
            Some(s) => Some(AiProposalStatus::parse(s)?),
        };

        let conn = db.conn();
        let mut sql = String::from(
            "SELECT id, request_id, tool, args_json, summary, status, stale_reason, created_at, decided_at, batch_id
             FROM ai_proposals",
        );
        let mut bind_vals: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(status) = parsed_status {
            sql.push_str(" WHERE status = ?");
            bind_vals.push(status.as_str().to_string().into());
        }
        sql.push_str(" ORDER BY created_at DESC, id ASC LIMIT ?");
        bind_vals.push(capped.into());

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_vals), map_proposal_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().collect()
    }

    pub fn recover_interrupted_proposals(db: &FaroDb) -> Result<usize> {
        let now = Utc::now().timestamp_millis();
        // Device-local only: NEVER write sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            let updated = tx.execute(
                "UPDATE ai_proposals
                 SET status = 'stale',
                     stale_reason = ?1,
                     decided_at = ?2
                 WHERE status = 'applying'",
                params![
                    "上次应用提案时进程异常中断，请核对当前状态后重试",
                    now
                ],
            )?;
            Ok(updated)
        })
    }

    pub fn reject_proposal(db: &FaroDb, id: &str) -> Result<AiProposal> {
        let now = Utc::now().timestamp_millis();
        // Device-local only: NEVER write sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            let mut proposal = load_proposal_in_tx(tx, id)?.0;
            if proposal.status != AiProposalStatus::Pending {
                return Err(FaroError::Validation(format!(
                    "proposal {id} is already '{}'",
                    proposal.status.as_str()
                )));
            }
            let updated = tx.execute(
                "UPDATE ai_proposals SET status = 'rejected', decided_at = ?1
                 WHERE id = ?2 AND status = 'pending'",
                params![now, id],
            )?;
            if updated != 1 {
                return Err(FaroError::Validation(format!(
                    "proposal {id} is no longer pending"
                )));
            }
            proposal.status = AiProposalStatus::Rejected;
            proposal.decided_at = Some(now);
            Ok(proposal)
        })
    }

    pub fn accept_proposal(
        db: &FaroDb,
        host: &dyn McpHostOps,
        id: &str,
    ) -> Result<AiProposalAcceptOutcome> {
        match accept_proposal_step(db, host, id)? {
            AcceptStep::Outcome(outcome) => Ok(outcome),
            AcceptStep::AlreadyDecided(msg) => Err(FaroError::Validation(msg)),
        }
    }

    pub fn accept_all_proposals_with_hook<F>(
        db: &FaroDb,
        host: &dyn McpHostOps,
        mut on_outcome: F,
    ) -> Result<AiAcceptAllOutcome>
    where
        F: FnMut(&AiProposalAcceptOutcome),
    {
        let pending_ids: Vec<String> = {
            let conn = db.conn();
            let mut stmt = conn.prepare(
                "SELECT id FROM ai_proposals
                 WHERE status = 'pending'
                 ORDER BY created_at ASC, id ASC",
            )?;
            let ids = stmt
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            ids
        };

        let mut accepted = 0usize;
        let mut stale = 0usize;
        let mut outcomes = Vec::with_capacity(pending_ids.len());
        for pid in pending_ids {
            match accept_proposal_step(db, host, &pid)? {
                AcceptStep::AlreadyDecided(_) => continue,
                AcceptStep::Outcome(outcome) => {
                    if outcome.applied {
                        accepted += 1;
                    } else {
                        stale += 1;
                    }
                    on_outcome(&outcome);
                    outcomes.push(outcome);
                }
            }
        }

        Ok(AiAcceptAllOutcome {
            accepted,
            stale,
            outcomes,
        })
    }

    pub fn accept_all_proposals(
        db: &FaroDb,
        host: &dyn McpHostOps,
    ) -> Result<AiAcceptAllOutcome> {
        Self::accept_all_proposals_with_hook(db, host, |_| {})
    }

    pub fn list_ai_activity(db: &FaroDb, limit: usize) -> Result<Vec<BatchUndoEntry>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let capped = limit.min(MAX_LIST_LIMIT) as i64;
        let conn = db.conn();
        let mut stmt = conn.prepare(
            "SELECT batch_id, source, summary, undone_at, created_at, updated_at
             FROM batch_undo_logs
             WHERE deleted_at IS NULL
               AND (
                   LOWER(source) LIKE 'mcp%'
                   OR LOWER(source) LIKE 'ai%'
                   OR LOWER(source) LIKE 'agent%'
                   OR LOWER(source) LIKE 'cli%'
                   OR LOWER(summary) LIKE 'mcp:%'
               )
             ORDER BY created_at DESC, rowid DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([capped], |r| {
                Ok(BatchUndoEntry {
                    batch_id: r.get(0)?,
                    source: r.get(1)?,
                    summary: r.get(2)?,
                    undone_at: r.get(3)?,
                    created_at: r.get(4)?,
                    updated_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

enum AcceptStep {
    Outcome(AiProposalAcceptOutcome),
    AlreadyDecided(String),
}

fn accept_proposal_step(
    db: &FaroDb,
    host: &dyn McpHostOps,
    id: &str,
) -> Result<AcceptStep> {
    enum ClaimResult {
        AlreadyDecided(String),
        AlreadyStale(AiProposal),
        Claimed {
            proposal: AiProposal,
            expected_state: Option<Value>,
        },
    }

    let claim_now = Utc::now().timestamp_millis();
    // Atomically verify status == 'pending', check expected state, fail-closed on corrupt
    // metadata, and transition 'pending' -> 'applying' inside one BEGIN IMMEDIATE transaction
    // so concurrent callers (UI vs CLI / dual accept_all) can never double-apply.
    let claim = db.with_immediate_tx(|tx| {
        let (mut proposal, expected_raw) = load_proposal_in_tx(tx, id)?;
        if proposal.status != AiProposalStatus::Pending {
            return Ok(ClaimResult::AlreadyDecided(format!(
                "proposal {id} is already '{}'",
                proposal.status.as_str()
            )));
        }

        let expected_state: Option<Value> = match expected_raw {
            Some(raw) if !raw.trim().is_empty() => match serde_json::from_str::<Value>(&raw) {
                Ok(v) if v.is_object() => Some(v),
                Ok(_) => {
                    let reason = "提案预期状态格式无效（非 JSON 对象），已阻止重放";
                    mark_proposal_stale_from_status_in_tx(
                        tx,
                        &mut proposal,
                        "pending",
                        reason,
                        claim_now,
                    )?;
                    return Ok(ClaimResult::AlreadyStale(proposal));
                }
                Err(e) => {
                    let reason = format!("提案预期状态损坏，已阻止重放: {e}");
                    mark_proposal_stale_from_status_in_tx(
                        tx,
                        &mut proposal,
                        "pending",
                        &reason,
                        claim_now,
                    )?;
                    return Ok(ClaimResult::AlreadyStale(proposal));
                }
            },
            _ => None,
        };

        if let Some(ref exp) = expected_state {
            if let Some(reason) = check_expected_state_stale_with_conn(tx, exp) {
                mark_proposal_stale_from_status_in_tx(
                    tx,
                    &mut proposal,
                    "pending",
                    &reason,
                    claim_now,
                )?;
                return Ok(ClaimResult::AlreadyStale(proposal));
            }
        }

        if !mcp::is_proposal_replayable_tool(&proposal.tool) {
            let reason = format!("工具 '{}' 不允许作为提案重放", proposal.tool);
            mark_proposal_stale_from_status_in_tx(
                tx,
                &mut proposal,
                "pending",
                &reason,
                claim_now,
            )?;
            return Ok(ClaimResult::AlreadyStale(proposal));
        }

        let updated = tx.execute(
            "UPDATE ai_proposals SET status = 'applying' WHERE id = ?1 AND status = 'pending'",
            [id],
        )?;
        if updated != 1 {
            return Ok(ClaimResult::AlreadyDecided(format!(
                "proposal {id} is no longer pending"
            )));
        }
        proposal.status = AiProposalStatus::Applying;
        Ok(ClaimResult::Claimed {
            proposal,
            expected_state,
        })
    })?;

    let (mut proposal, expected_state) = match claim {
        ClaimResult::AlreadyDecided(msg) => {
            return Ok(AcceptStep::AlreadyDecided(msg));
        }
        ClaimResult::AlreadyStale(stale_prop) => {
            return Ok(AcceptStep::Outcome(AiProposalAcceptOutcome {
                proposal: stale_prop,
                applied: false,
                mutated: false,
                sync_changed: false,
                appearance_changed: false,
                reminders_changed: false,
                result: None,
            }));
        }
        ClaimResult::Claimed {
            proposal,
            expected_state,
        } => (proposal, expected_state),
    };

    let mut replay_args = proposal.args.clone();
    if proposal.tool == "undo_batch" {
        let has_batch_id = replay_args
            .get("batch_id")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if !has_batch_id {
            if let Some(captured_bid) = expected_state
                .as_ref()
                .and_then(|e| e.get("batch"))
                .and_then(|b| b.get("batch_id"))
                .and_then(Value::as_str)
            {
                if let Some(obj) = replay_args.as_object_mut() {
                    obj.insert("batch_id".into(), json!(captured_bid));
                }
            }
        }
    }

    match mcp::execute_tool_direct(db, host, &proposal.tool, &replay_args) {
        Ok(outcome) => {
            let batch_id = outcome
                .data
                .get("batch_id")
                .and_then(Value::as_str)
                .map(str::to_string);
            let now = Utc::now().timestamp_millis();
            db.with_immediate_tx(|tx| {
                let updated = tx.execute(
                    "UPDATE ai_proposals
                     SET status = 'accepted', decided_at = ?1, batch_id = ?2
                     WHERE id = ?3 AND status = 'applying'",
                    params![now, batch_id, id],
                )?;
                if updated != 1 {
                    return Err(FaroError::Validation(format!(
                        "proposal {id} lost applying lock"
                    )));
                }
                Ok(())
            })?;
            proposal.status = AiProposalStatus::Accepted;
            proposal.decided_at = Some(now);
            proposal.batch_id = batch_id;
            Ok(AcceptStep::Outcome(AiProposalAcceptOutcome {
                proposal,
                applied: true,
                mutated: outcome.mutated,
                sync_changed: outcome.sync_changed,
                appearance_changed: outcome.appearance_changed,
                reminders_changed: outcome.reminders_changed,
                result: Some(outcome.data),
            }))
        }
        Err(err @ (FaroError::Db(_) | FaroError::Io(_) | FaroError::Sync(_))) => {
            // Transient DB/IO/Sync failure: revert 'applying' -> 'pending' so the proposal is
            // never stranded and can be retried cleanly.
            let _ = db.with_immediate_tx(|tx| {
                tx.execute(
                    "UPDATE ai_proposals SET status = 'pending' WHERE id = ?1 AND status = 'applying'",
                    [id],
                )?;
                Ok(())
            });
            Err(err)
        }
        Err(err) => {
            let now = Utc::now().timestamp_millis();
            let reason = err.to_string();
            db.with_immediate_tx(|tx| {
                mark_proposal_stale_from_status_in_tx(
                    tx,
                    &mut proposal,
                    "applying",
                    &reason,
                    now,
                )
            })?;
            Ok(AcceptStep::Outcome(AiProposalAcceptOutcome {
                proposal,
                applied: false,
                mutated: false,
                sync_changed: false,
                appearance_changed: false,
                reminders_changed: false,
                result: None,
            }))
        }
    }
}

pub fn capture_expected_state(db: &FaroDb, tool: &str, args: &Value) -> Option<Value> {
    let mut refs: BTreeSet<(&'static str, String)> = BTreeSet::new();
    let push_opt = |set: &mut BTreeSet<(&'static str, String)>, kind: &'static str, v: Option<&Value>| {
        if let Some(s) = v.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            set.insert((kind, s.to_string()));
        }
    };

    push_opt(&mut refs, "task", args.get("task_id"));
    push_opt(&mut refs, "task", args.get("parent_task_id"));
    push_opt(&mut refs, "list_folder", args.get("folder_id"));
    push_opt(&mut refs, "list", args.get("list_id"));
    push_opt(&mut refs, "habit", args.get("habit_id"));
    push_opt(&mut refs, "wish", args.get("wish_id"));
    push_opt(&mut refs, "memory", args.get("memory_id"));
    push_opt(&mut refs, "brain_dump", args.get("dump_id"));

    if tool == "batch_plan" {
        if let Some(ops) = args.get("ops").and_then(Value::as_array) {
            for op in ops {
                push_opt(&mut refs, "task", op.get("id"));
                push_opt(&mut refs, "task", op.get("parent_task_id"));
                push_opt(&mut refs, "list", op.get("list_id"));
                if let Some(patch) = op.get("patch") {
                    push_opt(&mut refs, "list", patch.get("list_id"));
                    push_opt(&mut refs, "task", patch.get("parent_task_id"));
                }
            }
        }
    }

    let mut meta_keys: BTreeSet<&'static str> = BTreeSet::new();
    match tool {
        "update_settings" => {
            if args.get("theme").is_some() {
                meta_keys.insert(THEME_CONFIG_META_KEY);
            }
            if args.get("local_appearance").is_some() {
                meta_keys.insert(LOCAL_APPEARANCE_META_KEY);
            }
            if args.get("preferences").is_some() {
                meta_keys.insert(APP_PREFERENCES_META_KEY);
            }
            if args.get("reminder_settings").is_some() {
                meta_keys.insert(DEVICE_REMINDER_SETTINGS_META_KEY);
            }
        }
        "reset_settings" => match args.get("section").and_then(Value::as_str).map(str::trim) {
            Some("theme") => {
                meta_keys.insert(THEME_CONFIG_META_KEY);
            }
            Some("local_appearance") => {
                meta_keys.insert(LOCAL_APPEARANCE_META_KEY);
            }
            Some("preferences") => {
                meta_keys.insert(APP_PREFERENCES_META_KEY);
            }
            Some("reminder_settings") => {
                meta_keys.insert(DEVICE_REMINDER_SETTINGS_META_KEY);
            }
            Some("all") => {
                meta_keys.insert(THEME_CONFIG_META_KEY);
                meta_keys.insert(LOCAL_APPEARANCE_META_KEY);
                meta_keys.insert(APP_PREFERENCES_META_KEY);
                meta_keys.insert(DEVICE_REMINDER_SETTINGS_META_KEY);
            }
            _ => {}
        },
        _ => {}
    }

    let conn = db.conn();
    let mut entities = Vec::new();
    for (kind, id) in refs {
        let snap = snapshot_entity(&conn, kind, &id);
        entities.push(snap);
    }
    let mut meta = Vec::new();
    for key in meta_keys {
        meta.push(snapshot_app_meta(&conn, key));
    }

    let batch_snap = if tool == "undo_batch" {
        let explicit_bid = args
            .get("batch_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let resolved_bid = match explicit_bid {
            Some(bid) => Some(bid),
            None => conn
                .query_row(
                    "SELECT batch_id FROM batch_undo_logs
                     WHERE deleted_at IS NULL AND undone_at IS NULL
                     ORDER BY created_at DESC, rowid DESC
                     LIMIT 1",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .ok()
                .flatten(),
        };
        match resolved_bid {
            Some(bid) => {
                let row: Option<(Option<i64>, Option<i64>)> = conn
                    .query_row(
                        "SELECT undone_at, deleted_at FROM batch_undo_logs WHERE batch_id = ?1",
                        [&bid],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .ok()
                    .flatten();
                match row {
                    Some((undone_at, deleted_at)) => Some(json!({
                        "batch_id": bid,
                        "exists": deleted_at.is_none(),
                        "undone_at": undone_at,
                    })),
                    None => Some(json!({
                        "batch_id": bid,
                        "exists": false,
                        "undone_at": Value::Null,
                    })),
                }
            }
            None => Some(json!({
                "batch_id": Value::Null,
                "exists": false,
                "undone_at": Value::Null,
            })),
        }
    } else if let Some(bid) = args
        .get("batch_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let row: Option<(Option<i64>, Option<i64>)> = conn
            .query_row(
                "SELECT undone_at, deleted_at FROM batch_undo_logs WHERE batch_id = ?1",
                [bid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        Some(match row {
            Some((undone_at, deleted_at)) => json!({
                "batch_id": bid,
                "exists": deleted_at.is_none(),
                "undone_at": undone_at,
            }),
            None => json!({
                "batch_id": bid,
                "exists": false,
                "undone_at": Value::Null,
            }),
        })
    } else {
        None
    };

    if entities.is_empty() && meta.is_empty() && batch_snap.is_none() {
        return None;
    }
    let mut out = serde_json::Map::new();
    if !entities.is_empty() {
        out.insert("entities".into(), Value::Array(entities));
    }
    if !meta.is_empty() {
        out.insert("meta".into(), Value::Array(meta));
    }
    if let Some(b) = batch_snap {
        out.insert("batch".into(), b);
    }
    Some(Value::Object(out))
}

pub fn check_expected_state_stale(db: &FaroDb, expected: &Value) -> Option<String> {
    let conn = db.conn();
    check_expected_state_stale_with_conn(&conn, expected)
}

fn check_expected_state_stale_with_conn(
    conn: &rusqlite::Connection,
    expected: &Value,
) -> Option<String> {
    if !expected.is_object() {
        return Some("提案预期状态格式无效（非 JSON 对象），已阻止重放".into());
    }
    if let Some(entities) = expected.get("entities").and_then(Value::as_array) {
        for item in entities {
            let Some(kind) = item.get("kind").and_then(Value::as_str) else {
                continue;
            };
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let current = snapshot_entity(&conn, kind, id);
            let label = entity_label_zh(kind);

            let exp_exists = item.get("exists").and_then(Value::as_bool).unwrap_or(false);
            let cur_exists = current.get("exists").and_then(Value::as_bool).unwrap_or(false);
            if exp_exists != cur_exists {
                return Some(if cur_exists {
                    format!("{label} {id} 已新建或发生变化")
                } else {
                    format!("{label} {id} 已被删除或不存在")
                });
            }
            if !cur_exists {
                continue;
            }
            if item.get("deleted_at") != current.get("deleted_at") {
                return Some(format!("{label} {id} 的删除/恢复状态已变更"));
            }
            if item.get("updated_at") != current.get("updated_at") {
                return Some(format!("{label} {id} 自排队以来已被修改"));
            }
            if let (Some(exp_status), Some(cur_status)) = (item.get("status"), current.get("status"))
            {
                if exp_status != cur_status {
                    return Some(format!("{label} {id} 状态已变更"));
                }
            }
        }
    }

    if let Some(meta_entries) = expected.get("meta").and_then(Value::as_array) {
        for item in meta_entries {
            let Some(key) = item.get("key").and_then(Value::as_str) else {
                continue;
            };
            let current = snapshot_app_meta(conn, key);
            let exp_exists = item.get("exists").and_then(Value::as_bool).unwrap_or(false);
            let cur_exists = current.get("exists").and_then(Value::as_bool).unwrap_or(false);
            if exp_exists != cur_exists {
                return Some(format!("设置项 {key} 自排队以来已变更"));
            }
            if !cur_exists {
                continue;
            }
            if item.get("deleted_at") != current.get("deleted_at")
                || item.get("updated_at") != current.get("updated_at")
            {
                return Some(format!("设置项 {key} 自排队以来已被修改"));
            }
        }
    }

    if let Some(batch) = expected.get("batch") {
        let exp_exists = batch.get("exists").and_then(Value::as_bool).unwrap_or(false);
        let Some(bid) = batch.get("batch_id").and_then(Value::as_str) else {
            return Some("排队时不存在可撤销的批次".into());
        };
        if !exp_exists {
            return Some(format!("批次 {bid} 在排队时不存在"));
        }
        let row: Option<(Option<i64>, Option<i64>)> = conn
            .query_row(
                "SELECT undone_at, deleted_at FROM batch_undo_logs WHERE batch_id = ?1",
                [bid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        match row {
            None => return Some(format!("批次 {bid} 已不存在")),
            Some((_, Some(_))) => return Some(format!("批次 {bid} 已被删除")),
            Some((Some(_), None)) => return Some(format!("批次 {bid} 已被撤销")),
            Some((None, None)) => {
                if batch.get("undone_at").is_some_and(|v| !v.is_null()) {
                    return Some(format!("批次 {bid} 撤销状态已变更"));
                }
            }
        }
    }

    None
}

fn entity_label_zh(kind: &str) -> &'static str {
    match kind {
        "task" => "任务",
        "list_folder" => "清单分组",
        "list" => "清单",
        "habit" => "习惯",
        "wish" => "心愿",
        "memory" => "记忆",
        "brain_dump" => "脑暴倾倒",
        _ => "目标记录",
    }
}

fn snapshot_app_meta(conn: &rusqlite::Connection, key: &str) -> Value {
    let row: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT updated_at, deleted_at FROM app_meta WHERE key = ?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    match row {
        Some((updated_at, deleted_at)) => json!({
            "key": key,
            "exists": true,
            "updated_at": updated_at,
            "deleted_at": deleted_at,
        }),
        None => json!({
            "key": key,
            "exists": false,
            "updated_at": Value::Null,
            "deleted_at": Value::Null,
        }),
    }
}

fn snapshot_entity(conn: &rusqlite::Connection, kind: &str, id: &str) -> Value {
    let row: Option<(i64, Option<i64>, Option<String>)> = match kind {
        "task" => conn
            .query_row(
                "SELECT updated_at, deleted_at, status FROM tasks WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, Some(r.get(2)?))),
            )
            .optional()
            .ok()
            .flatten(),
        "list_folder" => conn
            .query_row(
                "SELECT updated_at, deleted_at FROM list_folders WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, None)),
            )
            .optional()
            .ok()
            .flatten(),
        "list" => conn
            .query_row(
                "SELECT updated_at, deleted_at FROM lists WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, None)),
            )
            .optional()
            .ok()
            .flatten(),
        "habit" => conn
            .query_row(
                "SELECT updated_at, deleted_at FROM habits WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, None)),
            )
            .optional()
            .ok()
            .flatten(),
        "wish" => conn
            .query_row(
                "SELECT updated_at, deleted_at, status FROM wishes WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, Some(r.get(2)?))),
            )
            .optional()
            .ok()
            .flatten(),
        "memory" => conn
            .query_row(
                "SELECT updated_at, deleted_at FROM agent_memories WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, None)),
            )
            .optional()
            .ok()
            .flatten(),
        "brain_dump" => conn
            .query_row(
                "SELECT updated_at, deleted_at, status FROM brain_dump_queue WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, Some(r.get(2)?))),
            )
            .optional()
            .ok()
            .flatten(),
        _ => None,
    };

    match row {
        Some((updated_at, deleted_at, status)) => {
            let mut obj = json!({
                "kind": kind,
                "id": id,
                "exists": true,
                "updated_at": updated_at,
                "deleted_at": deleted_at,
            });
            if let Some(st) = status {
                obj["status"] = Value::String(st);
            }
            obj
        }
        None => json!({
            "kind": kind,
            "id": id,
            "exists": false,
            "updated_at": Value::Null,
            "deleted_at": Value::Null,
        }),
    }
}

fn mark_proposal_stale_from_status_in_tx(
    tx: &rusqlite::Transaction<'_>,
    proposal: &mut AiProposal,
    expected_status: &str,
    reason: &str,
    now: i64,
) -> Result<()> {
    let updated = tx.execute(
        "UPDATE ai_proposals
         SET status = 'stale', stale_reason = ?1, decided_at = ?2
         WHERE id = ?3 AND status = ?4",
        params![reason, now, proposal.id, expected_status],
    )?;
    if updated != 1 {
        return Err(FaroError::Validation(format!(
            "proposal {} is no longer {expected_status}",
            proposal.id
        )));
    }
    proposal.status = AiProposalStatus::Stale;
    proposal.stale_reason = Some(reason.to_string());
    proposal.decided_at = Some(now);
    Ok(())
}

fn load_request_in_tx(tx: &rusqlite::Transaction<'_>, id: &str) -> Result<AiRequest> {
    tx.query_row(
        "SELECT id, raw_text, source, kind, status, context_json,
                result_summary, batch_id, created_at, claimed_at, done_at, updated_at
         FROM brain_dump_queue
         WHERE id = ?1 AND deleted_at IS NULL",
        [id],
        map_ai_request_row,
    )
    .optional()?
    .transpose()?
    .ok_or_else(|| FaroError::NotFound(format!("ai request {id}")))
}

fn load_proposal_in_tx(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
) -> Result<(AiProposal, Option<String>)> {
    let row = tx
        .query_row(
            "SELECT id, request_id, tool, args_json, summary, status, stale_reason, created_at, decided_at, batch_id, expected_state_json
             FROM ai_proposals WHERE id = ?1",
            [id],
            |r| {
                let p = map_proposal_row(r)?;
                let exp: Option<String> = r.get(10)?;
                Ok((p, exp))
            },
        )
        .optional()?
        .ok_or_else(|| FaroError::NotFound(format!("ai proposal {id}")))?;
    Ok((row.0?, row.1))
}

fn map_ai_request_row(row: &Row<'_>) -> rusqlite::Result<Result<AiRequest>> {
    let kind_raw: String = row.get(3)?;
    let status_raw: String = row.get(4)?;
    let ctx_raw: Option<String> = row.get(5)?;
    let res = (|| -> Result<AiRequest> {
        let context_json = match ctx_raw {
            Some(s) if !s.trim().is_empty() => Some(serde_json::from_str(&s).map_err(|e| {
                FaroError::Validation(format!("corrupt request context_json: {e}"))
            })?),
            _ => None,
        };
        Ok(AiRequest {
            id: row.get(0)?,
            text: row.get(1)?,
            source: row.get(2)?,
            kind: AiRequestKind::parse(&kind_raw)?,
            status: AiRequestStatus::parse(&status_raw)?,
            context_json,
            result_summary: row.get(6)?,
            batch_id: row.get(7)?,
            created_at: row.get(8)?,
            claimed_at: row.get(9)?,
            done_at: row.get(10)?,
            updated_at: row.get(11)?,
        })
    })();
    Ok(res)
}

fn map_proposal_row(row: &Row<'_>) -> rusqlite::Result<Result<AiProposal>> {
    let args_raw: String = row.get(3)?;
    let status_raw: String = row.get(5)?;
    let res = (|| -> Result<AiProposal> {
        let args: Value = serde_json::from_str(&args_raw)
            .map_err(|e| FaroError::Validation(format!("corrupt proposal args_json: {e}")))?;
        Ok(AiProposal {
            id: row.get(0)?,
            request_id: row.get(1)?,
            tool: row.get(2)?,
            args,
            summary: row.get(4)?,
            status: AiProposalStatus::parse(&status_raw)?,
            stale_reason: row.get(6)?,
            created_at: row.get(7)?,
            decided_at: row.get(8)?,
            batch_id: row.get(9)?,
        })
    })();
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::NoopMcpHostOps;
    use crate::models::{CreateTaskInput, UpdateTaskInput};
    use crate::repo::TaskRepo;

    #[test]
    fn ai_hub_request_lifecycle_proposals_and_activity_emit_zero_ai_sync_ops() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        let hlc_start = db.current_hlc();
        AiHubRepo::set_write_policy(&db, AiWritePolicy::Approve).unwrap();
        AiHubRepo::record_agent_seen(&db, Some("codex"), true).unwrap();

        let req = AiHubRepo::create_request(
            &db,
            "拆解本周方案",
            AiRequestKind::Request,
            "ai_hub",
            Some(json!({ "view": "today" })),
        )
        .unwrap();
        let claimed = AiHubRepo::claim_request(&db, &req.id).unwrap();
        assert_eq!(claimed.status, AiRequestStatus::Claimed);
        assert!(claimed.claimed_at.is_some());

        let completed =
            AiHubRepo::complete_request(&db, &req.id, "done", Some("已完成拆解"), None).unwrap();
        assert_eq!(completed.status, AiRequestStatus::Done);
        assert!(completed.done_at.is_some());

        let req2 = AiHubRepo::create_request(&db, "取消测试", AiRequestKind::Request, "ai_hub", None)
            .unwrap();
        let cancelled = AiHubRepo::cancel_request(&db, &req2.id).unwrap();
        assert_eq!(cancelled.status, AiRequestStatus::Cancelled);

        let p_rej = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "被拒绝任务" }),
            "创建任务：被拒绝任务",
            None,
        )
        .unwrap();
        let rejected = AiHubRepo::reject_proposal(&db, &p_rej.id).unwrap();
        assert_eq!(rejected.status, AiProposalStatus::Rejected);

        let sync_ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops, 0);
        assert_eq!(db.current_hlc(), hlc_start);

        // accept_all_proposals processes in FIFO order, marks deleted target stale
        let existing = TaskRepo::create(&db, CreateTaskInput::title("旧任务")).unwrap();
        let p_ok = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "新任务1", "source_agent": "mcp" }),
            "创建任务：新任务1",
            None,
        )
        .unwrap();
        let exp = capture_expected_state(&db, "update_task", &json!({ "task_id": existing.id }));
        let p_stale = AiHubRepo::queue_proposal(
            &db,
            None,
            "update_task",
            &json!({ "task_id": existing.id, "title": "不会应用" }),
            "更新任务：旧任务",
            exp,
        )
        .unwrap();
        TaskRepo::update(
            &db,
            &existing.id,
            UpdateTaskInput {
                title: Some("已外部改动".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let all_out = AiHubRepo::accept_all_proposals(&db, &host).unwrap();
        assert_eq!(all_out.accepted, 1);
        assert_eq!(all_out.stale, 1);
        assert_eq!(all_out.outcomes[0].proposal.id, p_ok.id);
        assert!(all_out.outcomes[0].applied);
        assert_eq!(all_out.outcomes[1].proposal.id, p_stale.id);
        assert_eq!(all_out.outcomes[1].proposal.status, AiProposalStatus::Stale);

        let activity = AiHubRepo::list_ai_activity(&db, 10).unwrap();
        assert_eq!(activity.len(), 1);
        assert_eq!(activity[0].source, "mcp");
    }

    #[test]
    fn accept_proposal_blocks_applying_accepted_rejected_and_corrupt_expected_state() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        // Proposal stuck in 'applying' cannot be accepted or rejected.
        let p_applying = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "并发测试" }),
            "创建任务：并发测试",
            None,
        )
        .unwrap();
        db.conn()
            .execute(
                "UPDATE ai_proposals SET status = 'applying' WHERE id = ?1",
                [&p_applying.id],
            )
            .unwrap();
        assert!(AiHubRepo::accept_proposal(&db, &host, &p_applying.id).is_err());
        assert!(AiHubRepo::reject_proposal(&db, &p_applying.id).is_err());

        // Rejected proposal cannot be accepted.
        let p_rej = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "已拒绝" }),
            "创建任务：已拒绝",
            None,
        )
        .unwrap();
        AiHubRepo::reject_proposal(&db, &p_rej.id).unwrap();
        assert!(AiHubRepo::accept_proposal(&db, &host, &p_rej.id).is_err());

        // Accepted proposal cannot be accepted again.
        let p_acc = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "已接受" }),
            "创建任务：已接受",
            None,
        )
        .unwrap();
        let acc_out = AiHubRepo::accept_proposal(&db, &host, &p_acc.id).unwrap();
        assert!(acc_out.applied);
        assert!(acc_out.sync_changed);
        assert!(AiHubRepo::accept_proposal(&db, &host, &p_acc.id).is_err());

        // Corrupt expected_state_json must fail-closed as stale without executing tool.
        let p_corrupt = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "不能执行" }),
            "创建任务：不能执行",
            None,
        )
        .unwrap();
        db.conn()
            .execute(
                "UPDATE ai_proposals SET expected_state_json = '{not-json' WHERE id = ?1",
                [&p_corrupt.id],
            )
            .unwrap();
        let corrupt_out = AiHubRepo::accept_proposal(&db, &host, &p_corrupt.id).unwrap();
        assert!(!corrupt_out.applied);
        assert_eq!(corrupt_out.proposal.status, AiProposalStatus::Stale);
        let tasks = TaskRepo::list(&db, crate::models::TaskFilter::default()).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "已接受");
    }

    #[test]
    fn capture_expected_state_detects_settings_and_folder_staleness() {
        use crate::settings::{AppPreferences, SettingsRepo};

        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        // Settings update staleness
        let settings_args = json!({ "preferences": { "default_focus_minutes": 50 } });
        let settings_exp = capture_expected_state(&db, "update_settings", &settings_args);
        let p_set = AiHubRepo::queue_proposal(
            &db,
            None,
            "update_settings",
            &settings_args,
            "更新设置：preferences",
            settings_exp,
        )
        .unwrap();
        let user_prefs = AppPreferences {
            default_focus_minutes: 35,
            ..AppPreferences::default()
        };
        SettingsRepo::save_preferences(&db, &user_prefs).unwrap();
        let set_out = AiHubRepo::accept_proposal(&db, &host, &p_set.id).unwrap();
        assert!(!set_out.applied);
        assert_eq!(set_out.proposal.status, AiProposalStatus::Stale);
        assert_eq!(
            SettingsRepo::load_preferences(&db)
                .unwrap()
                .default_focus_minutes,
            35
        );

        // folder_id staleness on create_list
        let now = Utc::now().timestamp_millis();
        db.conn()
            .execute(
                "INSERT INTO list_folders (id, name, sort_order, created_at, updated_at, deleted_at)
                 VALUES ('f1', '工作', 0, ?1, ?1, NULL)",
                [now],
            )
            .unwrap();
        let list_args = json!({ "name": "研发", "folder_id": "f1" });
        let list_exp = capture_expected_state(&db, "create_list", &list_args);
        let p_list = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_list",
            &list_args,
            "创建清单：研发",
            list_exp,
        )
        .unwrap();
        db.conn()
            .execute(
                "UPDATE list_folders SET name = '新名称', updated_at = ?1 WHERE id = 'f1'",
                [now + 10],
            )
            .unwrap();
        let list_out = AiHubRepo::accept_proposal(&db, &host, &p_list.id).unwrap();
        assert!(!list_out.applied);
        assert_eq!(list_out.proposal.status, AiProposalStatus::Stale);
    }

    #[test]
    fn recover_interrupted_proposals_marks_only_applying_rows_stale() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        let p_applying = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "中断任务" }),
            "创建任务：中断任务",
            None,
        )
        .unwrap();
        db.conn()
            .execute(
                "UPDATE ai_proposals SET status = 'applying' WHERE id = ?1",
                [&p_applying.id],
            )
            .unwrap();

        let p_pending = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "仍待审批" }),
            "创建任务：仍待审批",
            None,
        )
        .unwrap();
        let p_accepted = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "已接受" }),
            "创建任务：已接受",
            None,
        )
        .unwrap();
        AiHubRepo::accept_proposal(&db, &host, &p_accepted.id).unwrap();

        let p_rejected = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "已拒绝" }),
            "创建任务：已拒绝",
            None,
        )
        .unwrap();
        AiHubRepo::reject_proposal(&db, &p_rejected.id).unwrap();

        let hlc_before = db.current_hlc();
        let sync_ops_before: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();

        let recovered = AiHubRepo::recover_interrupted_proposals(&db).unwrap();
        assert_eq!(recovered, 1);
        assert_eq!(db.current_hlc(), hlc_before);
        let sync_ops_after: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops_after, sync_ops_before);

        let all = AiHubRepo::list_proposals(&db, None, 20).unwrap();
        let by_id = |id: &str| all.iter().find(|p| p.id == id).unwrap().clone();

        let recovered_row = by_id(&p_applying.id);
        assert_eq!(recovered_row.status, AiProposalStatus::Stale);
        assert_eq!(
            recovered_row.stale_reason.as_deref(),
            Some("上次应用提案时进程异常中断，请核对当前状态后重试")
        );
        assert!(recovered_row.decided_at.is_some());

        assert_eq!(by_id(&p_pending.id).status, AiProposalStatus::Pending);
        assert_eq!(by_id(&p_accepted.id).status, AiProposalStatus::Accepted);
        assert_eq!(by_id(&p_rejected.id).status, AiProposalStatus::Rejected);

        // Second recovery call is a clean no-op.
        assert_eq!(AiHubRepo::recover_interrupted_proposals(&db).unwrap(), 0);
    }

    #[test]
    fn accept_all_proposals_skips_concurrently_decided_and_applying_proposals() {
        struct RaceHostOps<'a> {
            db: &'a FaroDb,
            reject_id: String,
            applying_id: String,
        }

        impl McpHostOps for RaceHostOps<'_> {
            fn get_autostart(&self) -> Result<bool> {
                Ok(false)
            }
            fn set_autostart(&self, enabled: bool) -> Result<bool> {
                // Simulate another caller deciding/claiming queued proposals mid-batch.
                AiHubRepo::reject_proposal(self.db, &self.reject_id)?;
                self.db.conn().execute(
                    "UPDATE ai_proposals SET status = 'applying' WHERE id = ?1",
                    [&self.applying_id],
                )?;
                Ok(enabled)
            }
            fn import_custom_sound_from_path(&self, _source_path: &str) -> Result<(String, String)> {
                Err(FaroError::Validation("unsupported in RaceHostOps".into()))
            }
        }

        let db = FaroDb::open_in_memory().unwrap();
        let p1 = AiHubRepo::queue_proposal(
            &db,
            None,
            "update_settings",
            &json!({ "autostart": true }),
            "开启自启",
            None,
        )
        .unwrap();
        let p2 = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "将被并发拒绝" }),
            "创建任务：将被并发拒绝",
            None,
        )
        .unwrap();
        let p3 = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "将被并发抢占" }),
            "创建任务：将被并发抢占",
            None,
        )
        .unwrap();
        let p4 = AiHubRepo::queue_proposal(
            &db,
            None,
            "create_task",
            &json!({ "title": "后续正常执行" }),
            "创建任务：后续正常执行",
            None,
        )
        .unwrap();

        let race_host = RaceHostOps {
            db: &db,
            reject_id: p2.id.clone(),
            applying_id: p3.id.clone(),
        };

        let result = AiHubRepo::accept_all_proposals(&db, &race_host).unwrap();
        assert_eq!(result.accepted, 2);
        assert_eq!(result.stale, 0);
        assert_eq!(result.outcomes.len(), 2);
        assert_eq!(result.outcomes[0].proposal.id, p1.id);
        assert_eq!(result.outcomes[1].proposal.id, p4.id);
        assert!(result.outcomes[1].applied);

        let tasks = TaskRepo::list(&db, crate::models::TaskFilter::default()).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "后续正常执行");
    }

    #[test]
    fn non_object_expected_state_json_fails_closed_and_legacy_mcp_summary_is_visible() {
        let db = FaroDb::open_in_memory().unwrap();
        let host = NoopMcpHostOps;

        for bad_json in ["[]", "123", "null", "\"text\""] {
            let p = AiHubRepo::queue_proposal(
                &db,
                None,
                "create_task",
                &json!({ "title": format!("不应执行-{bad_json}") }),
                "测试非对象预期状态",
                None,
            )
            .unwrap();
            db.conn()
                .execute(
                    "UPDATE ai_proposals SET expected_state_json = ?1 WHERE id = ?2",
                    params![bad_json, &p.id],
                )
                .unwrap();
            let out = AiHubRepo::accept_proposal(&db, &host, &p.id).unwrap();
            assert!(!out.applied, "expected stale for {bad_json}");
            assert_eq!(out.proposal.status, AiProposalStatus::Stale);
        }
        assert!(TaskRepo::list(&db, crate::models::TaskFilter::default())
            .unwrap()
            .is_empty());

        // Legacy MCP batch_undo_logs row with custom source_agent and 'mcp:' summary stays visible.
        let now = Utc::now().timestamp_millis();
        db.conn()
            .execute(
                "INSERT INTO batch_undo_logs (batch_id, source, summary, before_json, after_json, undone_at, created_at, updated_at, deleted_at)
                 VALUES ('legacy-b1', 'custom-legacy-bot', 'mcp:create_task:demo', '{}', '{}', NULL, ?1, ?1, NULL)",
                [now],
            )
            .unwrap();
        let activity = AiHubRepo::list_ai_activity(&db, 20).unwrap();
        assert!(
            activity
                .iter()
                .any(|e| e.batch_id == "legacy-b1" && e.source == "custom-legacy-bot"),
            "legacy mcp summary row must be visible: {activity:?}"
        );
    }
}
