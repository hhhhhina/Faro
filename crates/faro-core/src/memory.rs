use std::collections::HashMap;

use chrono::{DateTime, Duration, Timelike, Utc};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::db::FaroDb;
use crate::economy::{EconomyRepo, EconomySummary};
use crate::error::{FaroError, Result};
use crate::models::{CreateTaskInput, Priority, ResistanceLevel, Task, TaskFilter, TaskStatus};
use crate::nlp::parse_quick_capture;
use crate::planning::conflicts::{ms_to_local_date, parse_tz};
use crate::planning::{BatchOp, PlanningEngine};
use crate::recurrence::{parse_date_strict, HolidayCalendar};
use crate::repo::TaskRepo;
use crate::sync::{constant_time_eq, generate_random_hex};

pub const MCP_ACCESS_CONFIG_META_KEY: &str = "mcp_access_config";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMemory {
    pub id: String,
    pub topic: String,
    pub summary: String,
    pub source_agent: String,
    pub muted: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrainDumpStatus {
    #[default]
    Pending,
    Processed,
    Dismissed,
}

impl BrainDumpStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Processed => "processed",
            Self::Dismissed => "dismissed",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "pending" => Ok(Self::Pending),
            "processed" => Ok(Self::Processed),
            "dismissed" => Ok(Self::Dismissed),
            _ => Err(FaroError::Validation(format!(
                "invalid brain_dump status: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrainDumpItem {
    pub id: String,
    pub raw_text: String,
    pub source: String,
    pub status: BrainDumpStatus,
    pub result_task_ids: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrainDumpResolveResult {
    pub dump: BrainDumpItem,
    pub tasks: Vec<Task>,
    pub batch_id: Option<String>,
    pub already_processed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResistanceDistribution {
    pub l1: i64,
    pub l2: i64,
    pub l3: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjectiveFacts {
    pub avg_focus_minutes_per_session: f64,
    pub total_focus_minutes_7d: i64,
    pub completed_tasks_7d: i64,
    pub top_postponed_tags: Vec<(String, i64)>,
    pub peak_icebreaker_hour: Option<u8>,
    pub resistance_distribution_7d: ResistanceDistribution,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefTaskItem {
    pub id: String,
    pub title: String,
    pub priority: Priority,
    pub resistance_level: ResistanceLevel,
    pub postpone_days: i64,
    pub ice_broken: bool,
    pub start_date: Option<String>,
    pub micro_step_0: Option<String>,
    pub has_prep_draft: bool,
    pub waiting_reason: Option<String>,
    pub tags: Vec<String>,
}

impl From<&Task> for BriefTaskItem {
    fn from(t: &Task) -> Self {
        Self {
            id: t.id.clone(),
            title: t.title.clone(),
            priority: t.priority,
            resistance_level: t.resistance_level,
            postpone_days: t.postpone_days,
            ice_broken: t.ice_broken,
            start_date: t.start_date.clone(),
            micro_step_0: t.micro_step_0.clone(),
            has_prep_draft: t
                .prep_draft_md
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            waiting_reason: t.waiting_reason.clone(),
            tags: t.tags.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FocusBrief {
    pub date: String,
    pub brief_text: String,
    pub focus_tasks: Vec<BriefTaskItem>,
    pub stuck_tasks: Vec<BriefTaskItem>,
    pub pending_dumps_count: usize,
    pub pending_dumps: Vec<BrainDumpItem>,
    #[serde(default)]
    pub pending_requests: usize,
    #[serde(default)]
    pub pending_proposals: usize,
    pub facts: ObjectiveFacts,
    pub active_memories: Vec<AgentMemory>,
    pub economy: EconomySummary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpScope {
    Read,
    ReadWrite,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAccessConfig {
    pub enabled: bool,
    pub read_token: String,
    pub read_write_token: String,
    #[serde(default)]
    pub webhook_url: Option<String>,
}

impl std::fmt::Debug for McpAccessConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpAccessConfig")
            .field("enabled", &self.enabled)
            .field("read_token", &"[REDACTED]")
            .field("read_write_token", &"[REDACTED]")
            .field("webhook_url", &self.webhook_url)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpPublicConfig {
    pub enabled: bool,
    pub has_read_token: bool,
    pub has_read_write_token: bool,
    pub read_token_masked: String,
    pub read_write_token_masked: String,
    pub read_token: Option<String>,
    pub read_write_token: Option<String>,
    pub webhook_url: Option<String>,
}

impl McpAccessConfig {
    pub fn to_public(&self, reveal_tokens: bool) -> McpPublicConfig {
        McpPublicConfig {
            enabled: self.enabled,
            has_read_token: !self.read_token.is_empty(),
            has_read_write_token: !self.read_write_token.is_empty(),
            read_token_masked: mask_token(&self.read_token),
            read_write_token_masked: mask_token(&self.read_write_token),
            read_token: if reveal_tokens && !self.read_token.is_empty() {
                Some(self.read_token.clone())
            } else {
                None
            },
            read_write_token: if reveal_tokens && !self.read_write_token.is_empty() {
                Some(self.read_write_token.clone())
            } else {
                None
            },
            webhook_url: self.webhook_url.clone(),
        }
    }
}

pub struct MemoryRepo;

impl MemoryRepo {
    pub fn compute_objective_facts(
        db: &FaroDb,
        today_date: &str,
        tz: &str,
    ) -> Result<ObjectiveFacts> {
        let today = parse_date_strict("today_date", today_date)?;
        let zone = parse_tz(tz)?;
        let start_7d_date = today - Duration::days(6);
        let conn = db.conn();

        // 1. Focus sessions stats (all-time avg + last 7 days total minutes)
        let mut focus_stmt = conn.prepare(
            "SELECT started_at, COALESCE(duration_sec, 0)
             FROM focus_sessions
             WHERE deleted_at IS NULL AND ended_at IS NOT NULL",
        )?;
        let focus_rows = focus_stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(focus_stmt);

        let mut total_all_sec: i64 = 0;
        let mut total_7d_sec: i64 = 0;
        for (started_at, dur_sec) in &focus_rows {
            total_all_sec = total_all_sec.saturating_add(*dur_sec);
            let local_d = ms_to_local_date(*started_at, zone);
            if local_d >= start_7d_date && local_d <= today {
                total_7d_sec = total_7d_sec.saturating_add(*dur_sec);
            }
        }
        let avg_focus_minutes_per_session = if focus_rows.is_empty() {
            0.0
        } else {
            ((total_all_sec as f64 / focus_rows.len() as f64) / 60.0 * 10.0).round() / 10.0
        };

        // 2. Top 3 postponed tags (weighted by postpone_days across active/recent tasks)
        let mut tag_stmt = conn.prepare(
            "SELECT tg.name, SUM(t.postpone_days) AS total_postpones
             FROM tasks t
             JOIN task_tags tt ON tt.task_id = t.id AND tt.deleted_at IS NULL
             JOIN tags tg ON tg.id = tt.tag_id AND tg.deleted_at IS NULL
             WHERE t.deleted_at IS NULL AND t.postpone_days > 0
             GROUP BY tg.name
             ORDER BY total_postpones DESC, tg.name ASC
             LIMIT 3",
        )?;
        let top_postponed_tags = tag_stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(tag_stmt);

        // 3. Peak icebreaker hour (local hour in tz) from tasks.ice_broken_at
        let mut ice_stmt = conn.prepare(
            "SELECT ice_broken_at FROM tasks
             WHERE deleted_at IS NULL AND ice_broken = 1 AND ice_broken_at IS NOT NULL",
        )?;
        let ice_timestamps = ice_stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(ice_stmt);

        let mut hour_counts: HashMap<u8, usize> = HashMap::new();
        for ts in ice_timestamps {
            if let Some(dt_utc) = DateTime::<Utc>::from_timestamp_millis(ts) {
                let hour = dt_utc.with_timezone(&zone).hour() as u8;
                *hour_counts.entry(hour).or_insert(0) += 1;
            }
        }
        let peak_icebreaker_hour = hour_counts
            .into_iter()
            .max_by(|(h1, c1), (h2, c2)| c1.cmp(c2).then_with(|| h2.cmp(h1)))
            .map(|(h, _)| h);

        // 4. Last 7 days completed count & resistance distribution (created or completed in last 7d)
        let mut task_stmt = conn.prepare(
            "SELECT status, resistance_level, completed_at, created_at
             FROM tasks
             WHERE deleted_at IS NULL",
        )?;
        let task_rows = task_stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(task_stmt);

        let mut completed_tasks_7d = 0i64;
        let mut dist = ResistanceDistribution::default();
        for (status, res_raw, completed_at, created_at) in task_rows {
            let completed_in_7d = status == "done"
                && completed_at.is_some_and(|ms| {
                    let d = ms_to_local_date(ms, zone);
                    d >= start_7d_date && d <= today
                });
            if completed_in_7d {
                completed_tasks_7d += 1;
            }
            let created_in_7d = {
                let d = ms_to_local_date(created_at, zone);
                d >= start_7d_date && d <= today
            };
            if completed_in_7d || created_in_7d || status == "todo" {
                match ResistanceLevel::parse(&res_raw).unwrap_or(ResistanceLevel::L1) {
                    ResistanceLevel::L1 => dist.l1 += 1,
                    ResistanceLevel::L2 => dist.l2 += 1,
                    ResistanceLevel::L3 => dist.l3 += 1,
                }
            }
        }

        Ok(ObjectiveFacts {
            avg_focus_minutes_per_session,
            total_focus_minutes_7d: total_7d_sec / 60,
            completed_tasks_7d,
            top_postponed_tags,
            peak_icebreaker_hour,
            resistance_distribution_7d: dist,
        })
    }

    pub fn build_focus_brief(db: &FaroDb, today_date: &str, tz: &str) -> Result<FocusBrief> {
        parse_date_strict("today_date", today_date)?;
        parse_tz(tz)?;

        let today_tasks = TaskRepo::list(
            db,
            TaskFilter {
                view: Some(crate::models::TaskView::Today {
                    date: today_date.to_string(),
                }),
                timezone: Some(tz.to_string()),
                ..Default::default()
            },
        )?;
        let all_todo = TaskRepo::list(
            db,
            TaskFilter {
                include_done: false,
                include_deleted: false,
                timezone: Some(tz.to_string()),
                ..Default::default()
            },
        )?;

        let mut focus_tasks: Vec<BriefTaskItem> = today_tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Todo)
            .map(BriefTaskItem::from)
            .collect();
        // Sort focus tasks: highest resistance & priority first
        focus_tasks.sort_by(|a, b| {
            b.resistance_level
                .cmp(&a.resistance_level)
                .then_with(|| b.priority.cmp(&a.priority))
                .then_with(|| b.postpone_days.cmp(&a.postpone_days))
        });
        focus_tasks.truncate(8);

        let mut stuck_tasks: Vec<BriefTaskItem> = all_todo
            .iter()
            .filter(|t| {
                t.postpone_days >= 2
                    || (t.resistance_level == ResistanceLevel::L3 && !t.ice_broken)
            })
            .filter(|t| {
                !t.waiting_reason
                    .as_deref()
                    .is_some_and(|w| w.starts_with("冷宫"))
            })
            .map(BriefTaskItem::from)
            .collect();
        stuck_tasks.sort_by(|a, b| {
            b.postpone_days
                .cmp(&a.postpone_days)
                .then_with(|| b.resistance_level.cmp(&a.resistance_level))
        });
        stuck_tasks.truncate(6);

        let pending_dumps = Self::list_brain_dumps(db, false)?;
        let pending_dumps_count = pending_dumps.len();
        let (pending_requests, pending_proposals, pending_request_headlines) = {
            let conn = db.conn();
            let req_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM brain_dump_queue
                 WHERE kind = 'request' AND status = 'pending' AND deleted_at IS NULL",
                [],
                |r| r.get(0),
            )?;
            let prop_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM ai_proposals WHERE status = 'pending'",
                [],
                |r| r.get(0),
            )?;
            let mut stmt = conn.prepare(
                "SELECT raw_text FROM brain_dump_queue
                 WHERE kind = 'request' AND status = 'pending' AND deleted_at IS NULL
                 ORDER BY created_at ASC, id ASC
                 LIMIT 2",
            )?;
            let headlines: Vec<String> = stmt
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            (req_count.max(0) as usize, prop_count.max(0) as usize, headlines)
        };
        let facts = Self::compute_objective_facts(db, today_date, tz)?;
        let active_memories = Self::list_memories(db, false)?;
        let economy = EconomyRepo::get_summary(db, today_date)?;

        let brief_text = compose_distilled_brief(
            today_date,
            &focus_tasks,
            &stuck_tasks,
            pending_dumps_count,
            pending_requests,
            pending_proposals,
            &pending_request_headlines,
            &facts,
            &active_memories,
            &economy,
        );

        Ok(FocusBrief {
            date: today_date.to_string(),
            brief_text,
            focus_tasks,
            stuck_tasks,
            pending_dumps_count,
            pending_dumps,
            pending_requests,
            pending_proposals,
            facts,
            active_memories,
            economy,
        })
    }

    pub fn list_memories(db: &FaroDb, include_muted: bool) -> Result<Vec<AgentMemory>> {
        let conn = db.conn();
        let sql = if include_muted {
            "SELECT id, topic, summary, source_agent, muted, created_at, updated_at, deleted_at
             FROM agent_memories
             WHERE deleted_at IS NULL
             ORDER BY updated_at DESC, id ASC"
        } else {
            "SELECT id, topic, summary, source_agent, muted, created_at, updated_at, deleted_at
             FROM agent_memories
             WHERE deleted_at IS NULL AND muted = 0
             ORDER BY updated_at DESC, id ASC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([], map_memory_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn upsert_memory(
        db: &FaroDb,
        topic: &str,
        summary: &str,
        source_agent: &str,
    ) -> Result<AgentMemory> {
        let topic = topic.trim();
        let summary = summary.trim();
        let source_agent = source_agent.trim();
        if topic.is_empty() {
            return Err(FaroError::Validation("memory topic cannot be empty".into()));
        }
        if summary.is_empty() {
            return Err(FaroError::Validation(
                "memory summary cannot be empty".into(),
            ));
        }
        let source_agent = if source_agent.is_empty() {
            "unknown"
        } else {
            source_agent
        };

        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let existing: Option<AgentMemory> = tx
                .query_row(
                    "SELECT id, topic, summary, source_agent, muted, created_at, updated_at, deleted_at
                     FROM agent_memories
                     WHERE topic = ?1 AND deleted_at IS NULL
                     ORDER BY updated_at DESC
                     LIMIT 1",
                    [topic],
                    map_memory_row,
                )
                .optional()?;

            let hlc = db.next_hlc();
            match existing {
                Some(mut mem) => {
                    mem.summary = summary.to_string();
                    mem.source_agent = source_agent.to_string();
                    mem.muted = false;
                    mem.updated_at = now;
                    tx.execute(
                        "UPDATE agent_memories
                         SET summary = ?1, source_agent = ?2, muted = 0, updated_at = ?3
                         WHERE id = ?4",
                        params![summary, source_agent, now, mem.id],
                    )?;
                    let patch = json!({
                        "summary": summary,
                        "source_agent": source_agent,
                        "muted": false,
                        "updated_at": now,
                    })
                    .to_string();
                    FaroDb::record_sync_op(tx, &device_id, hlc, "agent_memory", &mem.id, &patch)?;
                    Ok(mem)
                }
                None => {
                    let id = Uuid::now_v7().to_string();
                    tx.execute(
                        "INSERT INTO agent_memories (
                            id, topic, summary, source_agent, muted, created_at, updated_at, deleted_at
                        ) VALUES (?1, ?2, ?3, ?4, 0, ?5, ?5, NULL)",
                        params![id, topic, summary, source_agent, now],
                    )?;
                    let patch = json!({
                        "id": id,
                        "topic": topic,
                        "summary": summary,
                        "source_agent": source_agent,
                        "muted": false,
                        "created_at": now,
                        "updated_at": now,
                        "deleted_at": Value::Null,
                    })
                    .to_string();
                    FaroDb::record_sync_op(tx, &device_id, hlc, "agent_memory", &id, &patch)?;
                    Ok(AgentMemory {
                        id,
                        topic: topic.to_string(),
                        summary: summary.to_string(),
                        source_agent: source_agent.to_string(),
                        muted: false,
                        created_at: now,
                        updated_at: now,
                        deleted_at: None,
                    })
                }
            }
        })
    }

    pub fn update_memory(
        db: &FaroDb,
        id: &str,
        topic: Option<String>,
        summary: Option<String>,
        muted: Option<bool>,
    ) -> Result<AgentMemory> {
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let mut mem: AgentMemory = tx
                .query_row(
                    "SELECT id, topic, summary, source_agent, muted, created_at, updated_at, deleted_at
                     FROM agent_memories WHERE id = ?1",
                    [id],
                    map_memory_row,
                )
                .optional()?
                .ok_or_else(|| FaroError::NotFound(format!("agent memory {id}")))?;
            if mem.deleted_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot update deleted memory {id}"
                )));
            }

            let mut patch = Map::new();
            if let Some(t) = topic {
                let trimmed = t.trim();
                if trimmed.is_empty() {
                    return Err(FaroError::Validation("memory topic cannot be empty".into()));
                }
                mem.topic = trimmed.to_string();
                patch.insert("topic".into(), json!(trimmed));
            }
            if let Some(s) = summary {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    return Err(FaroError::Validation(
                        "memory summary cannot be empty".into(),
                    ));
                }
                mem.summary = trimmed.to_string();
                patch.insert("summary".into(), json!(trimmed));
            }
            if let Some(m) = muted {
                mem.muted = m;
                patch.insert("muted".into(), json!(m));
            }

            if !patch.is_empty() {
                let hlc = db.next_hlc();
                mem.updated_at = now;
                patch.insert("updated_at".into(), json!(now));
                tx.execute(
                    "UPDATE agent_memories
                     SET topic = ?1, summary = ?2, muted = ?3, updated_at = ?4
                     WHERE id = ?5",
                    params![mem.topic, mem.summary, i64::from(mem.muted), now, id],
                )?;
                FaroDb::record_sync_op(
                    tx,
                    &device_id,
                    hlc,
                    "agent_memory",
                    id,
                    &Value::Object(patch).to_string(),
                )?;
            }

            Ok(mem)
        })
    }

    pub fn delete_memory(db: &FaroDb, id: &str) -> Result<()> {
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let deleted_at: Option<Option<i64>> = tx
                .query_row(
                    "SELECT deleted_at FROM agent_memories WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            match deleted_at {
                None => return Err(FaroError::NotFound(format!("agent memory {id}"))),
                Some(Some(_)) => return Ok(()),
                Some(None) => {}
            }
            let hlc = db.next_hlc();
            tx.execute(
                "UPDATE agent_memories SET deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
                params![hlc, now, id],
            )?;
            let patch = json!({
                "deleted_at": hlc,
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, &device_id, hlc, "agent_memory", id, &patch)?;
            Ok(())
        })
    }

    pub fn add_brain_dump(db: &FaroDb, raw_text: &str, source: &str) -> Result<BrainDumpItem> {
        let raw_text = raw_text.trim();
        if raw_text.is_empty() {
            return Err(FaroError::Validation(
                "brain dump raw_text cannot be empty".into(),
            ));
        }
        let source = {
            let s = source.trim();
            if s.is_empty() {
                "quick_capture"
            } else {
                s
            }
        };
        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let hlc = db.next_hlc();
            tx.execute(
                "INSERT INTO brain_dump_queue (
                    id, raw_text, source, status, result_task_ids_json, created_at, updated_at, deleted_at
                ) VALUES (?1, ?2, ?3, 'pending', NULL, ?4, ?4, NULL)",
                params![id, raw_text, source, now],
            )?;
            let patch = json!({
                "id": id,
                "raw_text": raw_text,
                "source": source,
                "status": BrainDumpStatus::Pending.as_str(),
                "result_task_ids_json": Value::Null,
                "created_at": now,
                "updated_at": now,
                "deleted_at": Value::Null,
            })
            .to_string();
            FaroDb::record_sync_op(tx, &device_id, hlc, "brain_dump", &id, &patch)?;
            Ok(BrainDumpItem {
                id,
                raw_text: raw_text.to_string(),
                source: source.to_string(),
                status: BrainDumpStatus::Pending,
                result_task_ids: Vec::new(),
                created_at: now,
                updated_at: now,
                deleted_at: None,
            })
        })
    }

    pub fn list_brain_dumps(db: &FaroDb, include_resolved: bool) -> Result<Vec<BrainDumpItem>> {
        let conn = db.conn();
        let sql = if include_resolved {
            "SELECT id, raw_text, source, status, result_task_ids_json, created_at, updated_at, deleted_at
             FROM brain_dump_queue
             WHERE deleted_at IS NULL AND kind = 'dump'
             ORDER BY created_at DESC, id ASC"
        } else {
            "SELECT id, raw_text, source, status, result_task_ids_json, created_at, updated_at, deleted_at
             FROM brain_dump_queue
             WHERE deleted_at IS NULL AND kind = 'dump' AND status = 'pending'
             ORDER BY created_at ASC, id ASC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([], map_brain_dump_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().collect()
    }

    pub fn resolve_brain_dump(
        db: &FaroDb,
        dump_id: &str,
        explicit_tasks: Option<Vec<CreateTaskInput>>,
        tz: &str,
        source_agent: &str,
    ) -> Result<BrainDumpResolveResult> {
        parse_tz(tz)?;
        let existing = {
            let conn = db.conn();
            conn.query_row(
                "SELECT id, raw_text, source, status, result_task_ids_json, created_at, updated_at, deleted_at
                 FROM brain_dump_queue
                 WHERE id = ?1 AND kind = 'dump'",
                [dump_id],
                map_brain_dump_row,
            )
            .optional()?
            .transpose()?
            .ok_or_else(|| FaroError::NotFound(format!("brain dump {dump_id}")))?
        };
        if existing.deleted_at.is_some() {
            return Err(FaroError::Validation(format!(
                "cannot resolve deleted brain dump {dump_id}"
            )));
        }
        if existing.status == BrainDumpStatus::Dismissed {
            return Err(FaroError::Validation(format!(
                "brain dump {dump_id} is already dismissed"
            )));
        }
        // Idempotent: already processed -> return existing tasks without duplicating!
        if existing.status == BrainDumpStatus::Processed {
            let mut tasks = Vec::new();
            for tid in &existing.result_task_ids {
                if let Ok(t) = TaskRepo::get(db, tid) {
                    if t.deleted_at.is_none() {
                        tasks.push(t);
                    }
                }
            }
            return Ok(BrainDumpResolveResult {
                dump: existing,
                tasks,
                batch_id: None,
                already_processed: true,
            });
        }

        let now_ms = Utc::now().timestamp_millis();
        let task_inputs: Vec<CreateTaskInput> = match explicit_tasks {
            Some(list) => {
                if list.is_empty() {
                    return Err(FaroError::Validation(
                        "explicit_tasks cannot be empty when resolving brain dump".into(),
                    ));
                }
                list
            }
            None => build_offline_tasks_from_dump(&existing.raw_text, now_ms, tz)?,
        };

        let ops: Vec<BatchOp> = task_inputs.into_iter().map(BatchOp::Add).collect();
        let cal = HolidayCalendar::bundled();
        let batch_source = {
            let s = source_agent.trim();
            if s.is_empty() {
                "brain_dump"
            } else {
                s
            }
        };
        let summary = format!("resolve_brain_dump:{dump_id}");
        let batch_res =
            PlanningEngine::execute_batch(db, ops, batch_source, &summary, false, false, tz, &cal)?;

        let created_ids = batch_res.applied_ids;
        let ids_json = serde_json::to_string(&created_ids)
            .map_err(|e| FaroError::Validation(format!("failed to serialize task ids: {e}")))?;

        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();
        let updated_dump = db.with_immediate_tx(|tx| {
            let hlc = db.next_hlc();
            tx.execute(
                "UPDATE brain_dump_queue
                 SET status = 'processed', result_task_ids_json = ?1, updated_at = ?2
                 WHERE id = ?3",
                params![ids_json, now, dump_id],
            )?;
            let patch = json!({
                "status": BrainDumpStatus::Processed.as_str(),
                "result_task_ids_json": ids_json,
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, &device_id, hlc, "brain_dump", dump_id, &patch)?;
            Ok(BrainDumpItem {
                id: existing.id.clone(),
                raw_text: existing.raw_text.clone(),
                source: existing.source.clone(),
                status: BrainDumpStatus::Processed,
                result_task_ids: created_ids.clone(),
                created_at: existing.created_at,
                updated_at: now,
                deleted_at: None,
            })
        })?;

        let mut tasks = Vec::with_capacity(created_ids.len());
        for tid in &created_ids {
            tasks.push(TaskRepo::get(db, tid)?);
        }

        Ok(BrainDumpResolveResult {
            dump: updated_dump,
            tasks,
            batch_id: batch_res.batch_id,
            already_processed: false,
        })
    }

    pub fn dismiss_brain_dump(db: &FaroDb, dump_id: &str) -> Result<BrainDumpItem> {
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let mut item = tx
                .query_row(
                    "SELECT id, raw_text, source, status, result_task_ids_json, created_at, updated_at, deleted_at
                     FROM brain_dump_queue WHERE id = ?1 AND kind = 'dump'",
                    [dump_id],
                    map_brain_dump_row,
                )
                .optional()?
                .transpose()?
                .ok_or_else(|| FaroError::NotFound(format!("brain dump {dump_id}")))?;
            if item.deleted_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot dismiss deleted brain dump {dump_id}"
                )));
            }
            if item.status != BrainDumpStatus::Dismissed {
                let hlc = db.next_hlc();
                item.status = BrainDumpStatus::Dismissed;
                item.updated_at = now;
                tx.execute(
                    "UPDATE brain_dump_queue SET status = 'dismissed', updated_at = ?1 WHERE id = ?2",
                    params![now, dump_id],
                )?;
                let patch = json!({
                    "status": BrainDumpStatus::Dismissed.as_str(),
                    "updated_at": now,
                })
                .to_string();
                FaroDb::record_sync_op(tx, &device_id, hlc, "brain_dump", dump_id, &patch)?;
            }
            Ok(item)
        })
    }

    pub fn load_mcp_config(db: &FaroDb) -> Result<McpAccessConfig> {
        let raw: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [MCP_ACCESS_CONFIG_META_KEY],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => serde_json::from_str::<McpAccessConfig>(&s).map_err(|e| {
                FaroError::Validation(format!("corrupt {MCP_ACCESS_CONFIG_META_KEY} metadata: {e}"))
            }),
            None => Ok(McpAccessConfig::default()),
        }
    }

    pub fn load_mcp_public_config(db: &FaroDb, reveal_tokens: bool) -> Result<McpPublicConfig> {
        let cfg = Self::load_mcp_config(db)?;
        Ok(cfg.to_public(reveal_tokens))
    }

    pub fn save_mcp_config(
        db: &FaroDb,
        enabled: bool,
        regenerate_tokens: bool,
        webhook_url: Option<Option<String>>,
    ) -> Result<McpPublicConfig> {
        let mut cfg = Self::load_mcp_config(db)?;
        cfg.enabled = enabled;
        if let Some(url_opt) = webhook_url {
            let cleaned = url_opt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if let Some(ref u) = cleaned {
                let parsed = url::Url::parse(u).map_err(|e| {
                    FaroError::Validation(format!("invalid webhook_url '{u}': {e}"))
                })?;
                if !matches!(parsed.scheme(), "http" | "https") {
                    return Err(FaroError::Validation(
                        "webhook_url must use http or https scheme".into(),
                    ));
                }
            }
            cfg.webhook_url = cleaned;
        }
        if (cfg.enabled && cfg.read_token.is_empty()) || regenerate_tokens {
            cfg.read_token = generate_random_hex(32)?;
        }
        if (cfg.enabled && cfg.read_write_token.is_empty()) || regenerate_tokens {
            cfg.read_write_token = generate_random_hex(32)?;
        }

        let serialized = serde_json::to_string(&cfg).map_err(|e| {
            FaroError::Validation(format!("failed to serialize mcp_access_config: {e}"))
        })?;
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
                params![MCP_ACCESS_CONFIG_META_KEY, serialized, now],
            )?;
            Ok(())
        })?;

        Ok(cfg.to_public(true))
    }

    pub fn verify_mcp_token(db: &FaroDb, presented_token: &str) -> Result<Option<McpScope>> {
        let token = presented_token.trim();
        if token.is_empty() {
            return Ok(None);
        }
        let cfg = Self::load_mcp_config(db)?;
        if !cfg.enabled {
            return Ok(None);
        }
        if !cfg.read_write_token.is_empty()
            && constant_time_eq(token.as_bytes(), cfg.read_write_token.as_bytes())
        {
            return Ok(Some(McpScope::ReadWrite));
        }
        if !cfg.read_token.is_empty()
            && constant_time_eq(token.as_bytes(), cfg.read_token.as_bytes())
        {
            return Ok(Some(McpScope::Read));
        }
        Ok(None)
    }
}

fn build_offline_tasks_from_dump(
    raw_text: &str,
    now_ms: i64,
    tz: &str,
) -> Result<Vec<CreateTaskInput>> {
    let segments = split_dump_segments(raw_text);
    let mut out = Vec::new();
    for seg in segments {
        if let Ok(draft) = parse_quick_capture(&seg, now_ms, tz) {
            out.push(CreateTaskInput {
                title: draft.title,
                priority: draft.priority,
                is_all_day: draft.is_all_day,
                start_date: draft.start_date,
                end_date: draft.end_date,
                start_at: draft.start_at,
                end_at: draft.end_at,
                timezone: Some(tz.to_string()),
                tags: draft.tags,
                resistance_level: infer_resistance_level(&seg),
                ..Default::default()
            });
        } else {
            out.push(CreateTaskInput {
                title: seg.clone(),
                timezone: Some(tz.to_string()),
                resistance_level: infer_resistance_level(&seg),
                ..Default::default()
            });
        }
    }
    if out.is_empty() {
        return Err(FaroError::Validation(
            "brain dump contains no extractable task items".into(),
        ));
    }
    Ok(out)
}

pub(crate) fn split_dump_segments(raw_text: &str) -> Vec<String> {
    let mut result = Vec::new();
    for line in raw_text.lines() {
        for part in line.split([';', '；', '。']) {
            let trimmed = strip_list_prefix(part.trim());
            if !trimmed.is_empty() {
                result.push(trimmed.to_string());
            }
        }
    }
    result
}

fn strip_list_prefix(s: &str) -> &str {
    let trimmed = s.trim();
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("• "))
    {
        return rest.trim();
    }
    let bytes = trimmed.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() && bytes[idx].is_ascii_digit() {
        idx += 1;
    }
    if idx > 0 && idx < bytes.len() && matches!(bytes[idx], b'.' | b')') {
        return trimmed[idx + 1..].trim();
    }
    trimmed
}

pub(crate) fn infer_resistance_level(text: &str) -> ResistanceLevel {
    let lower = text.to_ascii_lowercase();
    for kw in [
        "报告", "方案", "重构", "论文", "架构", "合同", "报税", "ppt", "演讲", "答辩", "综述",
    ] {
        if text.contains(kw) || lower.contains(kw) {
            return ResistanceLevel::L3;
        }
    }
    for kw in [
        "整理", "复习", "准备", "调试", "设计", "复盘", "沟通", "汇总", "核对", "评审",
    ] {
        if text.contains(kw) || lower.contains(kw) {
            return ResistanceLevel::L2;
        }
    }
    if text.chars().count() >= 28 {
        ResistanceLevel::L2
    } else {
        ResistanceLevel::L1
    }
}

fn compose_distilled_brief(
    today_date: &str,
    focus_tasks: &[BriefTaskItem],
    stuck_tasks: &[BriefTaskItem],
    pending_dumps_count: usize,
    pending_requests: usize,
    pending_proposals: usize,
    pending_request_headlines: &[String],
    facts: &ObjectiveFacts,
    active_memories: &[AgentMemory],
    economy: &EconomySummary,
) -> String {
    let mut parts = Vec::new();
    let ai_suffix = if pending_requests > 0 || pending_proposals > 0 {
        if let Some(first_req) = pending_request_headlines.first() {
            format!(
                "、AI请求{}条(提案{}条:{})",
                pending_requests,
                pending_proposals,
                truncate_chars(first_req, 14)
            )
        } else {
            format!("、AI请求{pending_requests}条(提案{pending_proposals}条)")
        }
    } else {
        String::new()
    };
    parts.push(format!(
        "{today_date} 焦点{}条(卡壳{}条)、倾倒{}条{ai_suffix}",
        focus_tasks.len(),
        stuck_tasks.len(),
        pending_dumps_count
    ));
    let t3_part = match &economy.locked_t3_wish {
        Some(w) => format!("T3「{}」{}%", truncate_chars(&w.title, 10), economy.t3_progress_pct),
        None => format!("梦想值{}", economy.dream_balance),
    };
    let wip_tag = if economy.wip_overloaded {
        format!("/WIP过载({})", economy.wip_open_count)
    } else {
        String::new()
    };
    parts.push(format!("余额{}分/{}{}", economy.spend_balance, t3_part, wip_tag));

    if let Some(hour) = facts.peak_icebreaker_hour {
        parts.push(format!("黄金破冰{hour:02}时"));
    }
    if let Some((tag, _)) = facts.top_postponed_tags.first() {
        parts.push(format!("高频拖延#{tag}"));
    }
    if let Some(mem) = active_memories.first() {
        parts.push(format!(
            "偏好:{}",
            truncate_chars(&mem.summary, 42)
        ));
    }

    let joined = parts.join("；");
    truncate_chars(&joined, 200)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn mask_token(token: &str) -> String {
    if token.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = token.chars().collect();
    if chars.len() <= 10 {
        return "****".to_string();
    }
    let prefix: String = chars[..6].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}…{suffix}")
}

fn map_memory_row(row: &Row<'_>) -> rusqlite::Result<AgentMemory> {
    Ok(AgentMemory {
        id: row.get(0)?,
        topic: row.get(1)?,
        summary: row.get(2)?,
        source_agent: row.get(3)?,
        muted: row.get::<_, i64>(4)? != 0,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        deleted_at: row.get(7)?,
    })
}

fn map_brain_dump_row(row: &Row<'_>) -> rusqlite::Result<Result<BrainDumpItem>> {
    let status_raw: String = row.get(3)?;
    let ids_raw: Option<String> = row.get(4)?;
    let res = (|| -> Result<BrainDumpItem> {
        let result_task_ids = match ids_raw {
            Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<Vec<String>>(&raw)
                .map_err(|e| FaroError::Validation(format!("corrupt result_task_ids_json: {e}")))?,
            _ => Vec::new(),
        };
        Ok(BrainDumpItem {
            id: row.get(0)?,
            raw_text: row.get(1)?,
            source: row.get(2)?,
            status: BrainDumpStatus::parse(&status_raw)?,
            result_task_ids,
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
            deleted_at: row.get(7)?,
        })
    })();
    Ok(res)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use chrono_tz::Asia::Shanghai;

    use super::*;
    use crate::economy::{CreateWishInput, WishTier};
    use crate::repo::{FocusMode, FocusRepo};

    #[test]
    fn objective_facts_and_distilled_focus_brief_respect_200_char_cap() {
        let db = FaroDb::open_in_memory().unwrap();
        let day = "2026-12-30";
        let tz = "Asia/Shanghai";

        let boss = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "年度架构方案".into(),
                start_date: Some(day.into()),
                priority: Priority::High,
                resistance_level: ResistanceLevel::L3,
                postpone_days: 3,
                tags: vec!["写作".into(), "架构".into()],
                ..Default::default()
            },
        )
        .unwrap();
        // Set deterministic ice_broken_at = 10:15 Asia/Shanghai
        let ice_ms = Shanghai
            .with_ymd_and_hms(2026, 12, 30, 10, 15, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        TaskRepo::update(
            &db,
            &boss.id,
            crate::UpdateTaskInput {
                ice_broken: Some(true),
                ice_broken_at: Some(Some(ice_ms)),
                ..Default::default()
            },
        )
        .unwrap();

        let sess = FocusRepo::start(&db, Some(&boss.id), "专注", FocusMode::Countdown, ice_ms)
            .unwrap();
        FocusRepo::finish(&db, &sess.id, ice_ms + 1800 * 1000, 60, None).unwrap();

        let w3 = EconomyRepo::create_wish(
            &db,
            CreateWishInput {
                tier: WishTier::T3,
                title: "人体工学椅".into(),
                cost: 300,
                action_url: None,
            },
        )
        .unwrap();
        EconomyRepo::lock_t3_wish(&db, &w3.id).unwrap();

        // Add a very long agent memory to verify brief_text still stays <= 200 chars
        let long_summary = "用户非常偏好把复杂写作任务拆解成不超过五分钟的纯机械动作并在上午十点前完成第一轮破冰试跑".repeat(4);
        MemoryRepo::upsert_memory(&db, "writing_habit", &long_summary, "claude").unwrap();
        MemoryRepo::add_brain_dump(&db, "明天 10:00 体检；买牛奶", "quick_capture").unwrap();

        let brief = MemoryRepo::build_focus_brief(&db, day, tz).unwrap();
        assert!(
            brief.brief_text.chars().count() <= 200,
            "brief_text exceeded 200 chars: {} ({})",
            brief.brief_text.chars().count(),
            brief.brief_text
        );
        assert_eq!(brief.focus_tasks.len(), 1);
        assert_eq!(brief.stuck_tasks.len(), 1);
        assert_eq!(brief.pending_dumps_count, 1);
        assert_eq!(brief.facts.peak_icebreaker_hour, Some(10));
        assert_eq!(brief.facts.total_focus_minutes_7d, 30);
        assert_eq!(brief.facts.top_postponed_tags[0].1, 3);
        assert_eq!(brief.active_memories.len(), 1);
    }

    #[test]
    fn memories_upsert_mute_delete_and_brain_dump_idempotent_resolve_with_undo() {
        let db = FaroDb::open_in_memory().unwrap();

        // Memory upsert updates in place by topic
        let m1 = MemoryRepo::upsert_memory(&db, "focus_style", "喜欢番茄 25 分钟", "agent-a")
            .unwrap();
        let m2 = MemoryRepo::upsert_memory(&db, "focus_style", "改用 5 分钟破冰", "agent-b")
            .unwrap();
        assert_eq!(m1.id, m2.id);
        assert_eq!(m2.summary, "改用 5 分钟破冰");
        assert_eq!(m2.source_agent, "agent-b");

        // Mute excludes from active list
        MemoryRepo::update_memory(&db, &m1.id, None, None, Some(true)).unwrap();
        assert!(MemoryRepo::list_memories(&db, false).unwrap().is_empty());
        assert_eq!(MemoryRepo::list_memories(&db, true).unwrap().len(), 1);

        MemoryRepo::delete_memory(&db, &m1.id).unwrap();
        assert!(MemoryRepo::list_memories(&db, true).unwrap().is_empty());

        // Brain dump offline resolve + idempotency + undo support
        let dump = MemoryRepo::add_brain_dump(
            &db,
            "1. 明天 15:00 写年度方案 #工作 !高\n2. 买咖啡豆 #生活",
            "quick_capture",
        )
        .unwrap();
        assert_eq!(dump.status, BrainDumpStatus::Pending);

        let res1 =
            MemoryRepo::resolve_brain_dump(&db, &dump.id, None, "Asia/Shanghai", "offline-nlp")
                .unwrap();
        assert!(!res1.already_processed);
        assert_eq!(res1.tasks.len(), 2);
        assert_eq!(res1.tasks[0].resistance_level, ResistanceLevel::L3);
        assert_eq!(res1.tasks[1].resistance_level, ResistanceLevel::L1);
        assert!(res1.batch_id.is_some());

        // Calling resolve_brain_dump a second time is idempotent (creates zero duplicates)
        let res2 =
            MemoryRepo::resolve_brain_dump(&db, &dump.id, None, "Asia/Shanghai", "offline-nlp")
                .unwrap();
        assert!(res2.already_processed);
        assert_eq!(res2.tasks.len(), 2);
        assert_eq!(TaskRepo::list(&db, TaskFilter::default()).unwrap().len(), 2);

        // Batch undo rolls back the resolved tasks cleanly
        let undo = PlanningEngine::undo_batch(&db, res1.batch_id.as_deref()).unwrap();
        assert_eq!(undo.source, "offline-nlp");
        assert!(TaskRepo::list(&db, TaskFilter::default()).unwrap().is_empty());

        // Dismiss flow
        let dump2 = MemoryRepo::add_brain_dump(&db, "随手记一条作废想法", "mobile").unwrap();
        let dismissed = MemoryRepo::dismiss_brain_dump(&db, &dump2.id).unwrap();
        assert_eq!(dismissed.status, BrainDumpStatus::Dismissed);
        assert!(MemoryRepo::list_brain_dumps(&db, false).unwrap().is_empty());
    }

    #[test]
    fn local_mcp_config_generates_256bit_tokens_verifies_scopes_and_never_syncs() {
        let db = FaroDb::open_in_memory().unwrap();
        assert!(MemoryRepo::verify_mcp_token(&db, "anything").unwrap().is_none());

        let pub_cfg = MemoryRepo::save_mcp_config(
            &db,
            true,
            false,
            Some(Some("http://127.0.0.1:8787/hook".into())),
        )
        .unwrap();
        assert!(pub_cfg.enabled);
        let r_tok = pub_cfg.read_token.clone().unwrap();
        let rw_tok = pub_cfg.read_write_token.clone().unwrap();
        assert_eq!(r_tok.len(), 64);
        assert_eq!(rw_tok.len(), 64);
        assert_ne!(r_tok, rw_tok);

        assert_eq!(
            MemoryRepo::verify_mcp_token(&db, &r_tok).unwrap(),
            Some(McpScope::Read)
        );
        assert_eq!(
            MemoryRepo::verify_mcp_token(&db, &rw_tok).unwrap(),
            Some(McpScope::ReadWrite)
        );
        assert_eq!(MemoryRepo::verify_mcp_token(&db, "wrong").unwrap(), None);

        // Zero sync_ops emitted for device-local MCP config
        let op_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(op_count, 0);
        assert_eq!(db.current_hlc(), 0);

        // Disabling revokes verification
        MemoryRepo::save_mcp_config(&db, false, false, None).unwrap();
        assert_eq!(MemoryRepo::verify_mcp_token(&db, &rw_tok).unwrap(), None);
    }
}
