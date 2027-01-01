use std::collections::{HashMap, HashSet};

use rusqlite::{params, params_from_iter, types::Value as SqlValue, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::db::{upsert_field_clock, FaroDb};
use crate::error::Result;
use crate::settings::{AppPreferences, APP_PREFERENCES_META_KEY};
use crate::theme::THEME_CONFIG_META_KEY;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncOpRecord {
    pub seq: i64,
    pub op_id: String,
    pub device_id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub patch_json: String,
    pub hlc_ts: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncApplyReport {
    pub applied: usize,
    pub skipped_duplicates: usize,
    pub ignored_stale_fields: usize,
    pub rejected_ops: usize,
    pub max_hlc_seen: i64,
    pub affected_entities: usize,
    #[serde(default)]
    pub inserted_seq_range: Option<(i64, i64)>,
}

pub(crate) fn seq_in_ranges(seq: i64, ranges: &[(i64, i64)]) -> bool {
    ranges.iter().any(|&(lo, hi)| seq >= lo && seq <= hi)
}

pub(crate) fn merge_excluded_ranges(ranges: &mut Vec<(i64, i64)>, new_range: Option<(i64, i64)>) {
    if let Some((lo, hi)) = new_range {
        if lo <= hi {
            ranges.push((lo, hi));
        }
    }
    ranges.retain(|&(lo, hi)| lo <= hi);
    ranges.sort_unstable();

    let mut merged: Vec<(i64, i64)> = Vec::with_capacity(ranges.len());
    for (lo, hi) in ranges.drain(..) {
        if let Some(last) = merged.last_mut() {
            if lo <= last.1.saturating_add(1) {
                last.1 = last.1.max(hi);
                continue;
            }
        }
        merged.push((lo, hi));
    }
    *ranges = merged;
}

pub(crate) fn compact_excluded_ranges(
    cursor: &mut i64,
    ranges: &mut Vec<(i64, i64)>,
    new_range: Option<(i64, i64)>,
) {
    merge_excluded_ranges(ranges, new_range);
    let mut idx = 0;
    while idx < ranges.len() {
        let (lo, hi) = ranges[idx];
        if hi <= *cursor {
            idx += 1;
        } else if lo <= cursor.saturating_add(1) {
            *cursor = (*cursor).max(hi);
            idx += 1;
        } else {
            break;
        }
    }
    if idx > 0 {
        ranges.drain(..idx);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColKind {
    Text,
    Int,
    BoolInt,
}

#[derive(Clone, Copy)]
struct ColSpec {
    name: &'static str,
    kind: ColKind,
    nullable: bool,
    is_pk: bool,
}

struct EntitySpec {
    table: &'static str,
    pk_cols: &'static [&'static str],
    cols: &'static [ColSpec],
}

const LIST_FOLDER_SPEC: EntitySpec = EntitySpec {
    table: "list_folders",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "name", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "sort_order", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "is_collapsed", kind: ColKind::BoolInt, nullable: false, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const LIST_SPEC: EntitySpec = EntitySpec {
    table: "lists",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "folder_id", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "name", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "color", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "icon", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "sort_order", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const TASK_SPEC: EntitySpec = EntitySpec {
    table: "tasks",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "parent_task_id", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "root_task_id", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "depth", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "list_id", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "title", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "notes_md", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "priority", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "status", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "quadrant_override", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "is_all_day", kind: ColKind::BoolInt, nullable: false, is_pk: false },
        ColSpec { name: "start_date", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "end_date", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "start_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "end_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "timezone", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "recurrence_rule_json", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "sort_order", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "completed_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "resistance_level", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "postpone_days", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "ice_broken", kind: ColKind::BoolInt, nullable: false, is_pk: false },
        ColSpec { name: "ice_broken_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "micro_step_0", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "prep_draft_md", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "waiting_reason", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "reminder_message", kind: ColKind::Text, nullable: true, is_pk: false },
    ],
};

const TAG_SPEC: EntitySpec = EntitySpec {
    table: "tags",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "name", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "color", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const TASK_TAG_SPEC: EntitySpec = EntitySpec {
    table: "task_tags",
    pk_cols: &["task_id", "tag_id"],
    cols: &[
        ColSpec { name: "task_id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "tag_id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const TASK_REMINDER_SPEC: EntitySpec = EntitySpec {
    table: "task_reminders",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "task_id", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "offset_minutes", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "fixed_time", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "mode", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const TASK_OCCURRENCE_SPEC: EntitySpec = EntitySpec {
    table: "task_occurrences",
    pk_cols: &["task_id", "occurrence_key"],
    cols: &[
        ColSpec { name: "task_id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "occurrence_key", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "status", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "completed_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "override_start_date", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "override_start_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "override_end_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "subtask_snapshot_json", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const HABIT_SPEC: EntitySpec = EntitySpec {
    table: "habits",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "name", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "section", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "frequency_json", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "target_count", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "color", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "icon", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "reminder_time", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "sort_order", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "is_archived", kind: ColKind::BoolInt, nullable: false, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const HABIT_LOG_SPEC: EntitySpec = EntitySpec {
    table: "habit_logs",
    pk_cols: &["habit_id", "log_date"],
    cols: &[
        ColSpec { name: "habit_id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "log_date", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "count", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "completed", kind: ColKind::BoolInt, nullable: false, is_pk: false },
        ColSpec { name: "note", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const FOCUS_SESSION_SPEC: EntitySpec = EntitySpec {
    table: "focus_sessions",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "task_id", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "title", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "mode", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "started_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "ended_at", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "duration_sec", kind: ColKind::Int, nullable: true, is_pk: false },
        ColSpec { name: "note", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const WISH_SPEC: EntitySpec = EntitySpec {
    table: "wishes",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "tier", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "title", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "cost", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "status", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "action_url", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const REWARD_LEDGER_SPEC: EntitySpec = EntitySpec {
    table: "reward_ledger",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "task_id", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "wish_id", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "kind", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "rarity", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "spend_delta", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "dream_delta", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "pending_hold", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "note", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const AGENT_MEMORY_SPEC: EntitySpec = EntitySpec {
    table: "agent_memories",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "topic", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "summary", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "source_agent", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "muted", kind: ColKind::BoolInt, nullable: false, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const BRAIN_DUMP_SPEC: EntitySpec = EntitySpec {
    table: "brain_dump_queue",
    pk_cols: &["id"],
    cols: &[
        ColSpec { name: "id", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "raw_text", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "source", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "status", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "result_task_ids_json", kind: ColKind::Text, nullable: true, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

const APP_META_SPEC: EntitySpec = EntitySpec {
    table: "app_meta",
    pk_cols: &["key"],
    cols: &[
        ColSpec { name: "key", kind: ColKind::Text, nullable: false, is_pk: true },
        ColSpec { name: "value", kind: ColKind::Text, nullable: false, is_pk: false },
        ColSpec { name: "created_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "updated_at", kind: ColKind::Int, nullable: false, is_pk: false },
        ColSpec { name: "deleted_at", kind: ColKind::Int, nullable: true, is_pk: false },
    ],
};

fn entity_spec(entity_type: &str) -> Option<&'static EntitySpec> {
    match entity_type {
        "list_folder" => Some(&LIST_FOLDER_SPEC),
        "list" => Some(&LIST_SPEC),
        "task" => Some(&TASK_SPEC),
        "tag" => Some(&TAG_SPEC),
        "task_tag" => Some(&TASK_TAG_SPEC),
        "task_reminder" => Some(&TASK_REMINDER_SPEC),
        "task_occurrence" => Some(&TASK_OCCURRENCE_SPEC),
        "habit" => Some(&HABIT_SPEC),
        "habit_log" => Some(&HABIT_LOG_SPEC),
        "focus_session" => Some(&FOCUS_SESSION_SPEC),
        "wish" => Some(&WISH_SPEC),
        "reward_ledger" => Some(&REWARD_LEDGER_SPEC),
        "agent_memory" => Some(&AGENT_MEMORY_SPEC),
        "brain_dump" => Some(&BRAIN_DUMP_SPEC),
        "app_meta" => Some(&APP_META_SPEC),
        _ => None,
    }
}

fn entity_rank(entity_type: &str) -> u8 {
    match entity_type {
        "list_folder" => 0,
        "list" => 1,
        "task" => 2,
        "tag" => 3,
        "task_tag" => 4,
        "task_reminder" => 5,
        "task_occurrence" => 6,
        "habit" => 7,
        "habit_log" => 8,
        "focus_session" => 9,
        "wish" => 10,
        "reward_ledger" => 11,
        "agent_memory" => 12,
        "brain_dump" => 13,
        "app_meta" => 14,
        _ => 99,
    }
}

enum OpOutcome {
    Duplicate,
    Rejected,
    Applied {
        stale_fields: usize,
        affected_keys: Vec<(String, String)>,
    },
}

pub struct SyncEngine;

impl SyncEngine {
    pub fn latest_seq(db: &FaroDb) -> Result<i64> {
        let seq: i64 = db
            .conn()
            .query_row("SELECT COALESCE(MAX(rowid), 0) FROM sync_ops", [], |r| {
                r.get(0)
            })?;
        Ok(seq)
    }

    pub fn list_ops_since(
        db: &FaroDb,
        since_seq: i64,
        limit: usize,
    ) -> Result<(Vec<SyncOpRecord>, i64)> {
        if limit == 0 {
            return Ok((Vec::new(), since_seq));
        }
        let conn = db.conn();
        let mut stmt = conn.prepare(
            "SELECT rowid, op_id, device_id, entity_type, entity_id, patch_json, hlc_ts
             FROM sync_ops
             WHERE rowid > ?1
             ORDER BY rowid ASC
             LIMIT ?2",
        )?;
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let ops = stmt
            .query_map(params![since_seq, limit_i64], map_sync_op)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let cursor = ops.last().map(|o| o.seq).unwrap_or(since_seq);
        Ok((ops, cursor))
    }

    pub fn list_device_ops_since(
        db: &FaroDb,
        device_id: &str,
        since_seq: i64,
        limit: usize,
    ) -> Result<(Vec<SyncOpRecord>, i64)> {
        if limit == 0 {
            return Ok((Vec::new(), since_seq));
        }
        let conn = db.conn();
        let mut stmt = conn.prepare(
            "SELECT rowid, op_id, device_id, entity_type, entity_id, patch_json, hlc_ts
             FROM sync_ops
             WHERE device_id = ?1 AND rowid > ?2
             ORDER BY rowid ASC
             LIMIT ?3",
        )?;
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let ops = stmt
            .query_map(params![device_id, since_seq, limit_i64], map_sync_op)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let cursor = ops.last().map(|o| o.seq).unwrap_or(since_seq);
        Ok((ops, cursor))
    }

    pub fn apply_remote_ops(db: &FaroDb, ops: &[SyncOpRecord]) -> Result<SyncApplyReport> {
        if ops.is_empty() {
            return Ok(SyncApplyReport::default());
        }

        let task_depths = compute_task_depths(ops);
        let mut ordered: Vec<&SyncOpRecord> = ops.iter().collect();
        ordered.sort_by(|a, b| {
            let depth_a = if a.entity_type == "task" {
                task_depths.get(a.entity_id.as_str()).copied().unwrap_or(0)
            } else {
                0
            };
            let depth_b = if b.entity_type == "task" {
                task_depths.get(b.entity_id.as_str()).copied().unwrap_or(0)
            } else {
                0
            };
            (
                entity_rank(&a.entity_type),
                depth_a,
                a.hlc_ts,
                a.device_id.as_str(),
                a.op_id.as_str(),
            )
                .cmp(&(
                    entity_rank(&b.entity_type),
                    depth_b,
                    b.hlc_ts,
                    b.device_id.as_str(),
                    b.op_id.as_str(),
                ))
        });

        let report = db.with_immediate_tx(|tx| {
            tx.execute_batch("PRAGMA defer_foreign_keys = ON;")?;

            let seq_before: i64 = tx.query_row(
                "SELECT COALESCE(MAX(rowid), 0) FROM sync_ops",
                [],
                |r| r.get(0),
            )?;

            let mut report = SyncApplyReport::default();
            let mut affected_set: HashSet<(String, String)> = HashSet::new();

            for op in ordered {
                let outcome = apply_single_op_with_savepoint(tx, op)?;
                match outcome {
                    OpOutcome::Duplicate => {
                        report.skipped_duplicates += 1;
                    }
                    OpOutcome::Rejected => {
                        report.rejected_ops += 1;
                    }
                    OpOutcome::Applied {
                        stale_fields,
                        affected_keys,
                    } => {
                        report.applied += 1;
                        report.ignored_stale_fields += stale_fields;
                        if op.hlc_ts > report.max_hlc_seen {
                            report.max_hlc_seen = op.hlc_ts;
                        }
                        for key in affected_keys {
                            affected_set.insert(key);
                        }
                    }
                }
            }

            if report.applied > 0 {
                null_dangling_optional_fks(tx)?;
                let seq_after: i64 = tx.query_row(
                    "SELECT COALESCE(MAX(rowid), 0) FROM sync_ops",
                    [],
                    |r| r.get(0),
                )?;
                if seq_after > seq_before {
                    report.inserted_seq_range = Some((seq_before + 1, seq_after));
                }
            }

            report.affected_entities = affected_set.len();
            Ok(report)
        })?;

        if report.max_hlc_seen > 0 {
            db.observe_hlc(report.max_hlc_seen);
        }

        Ok(report)
    }
}

fn map_sync_op(row: &rusqlite::Row<'_>) -> rusqlite::Result<SyncOpRecord> {
    Ok(SyncOpRecord {
        seq: row.get(0)?,
        op_id: row.get(1)?,
        device_id: row.get(2)?,
        entity_type: row.get(3)?,
        entity_id: row.get(4)?,
        patch_json: row.get(5)?,
        hlc_ts: row.get(6)?,
    })
}

fn compute_task_depths(ops: &[SyncOpRecord]) -> HashMap<&str, i64> {
    let mut depths: HashMap<&str, i64> = HashMap::new();
    for op in ops {
        if op.entity_type != "task" {
            continue;
        }
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&op.patch_json) else {
            continue;
        };
        let inferred = if let Some(d) = map.get("depth").and_then(Value::as_i64) {
            d.max(0)
        } else if map
            .get("parent_task_id")
            .and_then(Value::as_str)
            .is_some()
        {
            1
        } else {
            0
        };
        let entry = depths.entry(op.entity_id.as_str()).or_insert(0);
        if inferred > *entry {
            *entry = inferred;
        }
    }
    depths
}

fn is_per_op_data_error(err: &crate::error::FaroError) -> bool {
    matches!(
        err,
        crate::error::FaroError::Db(rusqlite::Error::SqliteFailure(ffi_err, _))
            if matches!(
                ffi_err.code,
                rusqlite::ErrorCode::ConstraintViolation | rusqlite::ErrorCode::TypeMismatch
            )
    )
}

fn apply_single_op_with_savepoint(tx: &Transaction<'_>, op: &SyncOpRecord) -> Result<OpOutcome> {
    tx.execute_batch("SAVEPOINT faro_sync_op;")?;
    match apply_single_op(tx, op) {
        Ok(outcome @ OpOutcome::Applied { .. }) => {
            tx.execute_batch("RELEASE SAVEPOINT faro_sync_op;")?;
            Ok(outcome)
        }
        Ok(other) => {
            tx.execute_batch(
                "ROLLBACK TO SAVEPOINT faro_sync_op; RELEASE SAVEPOINT faro_sync_op;",
            )?;
            Ok(other)
        }
        Err(err) => {
            let _ = tx.execute_batch(
                "ROLLBACK TO SAVEPOINT faro_sync_op; RELEASE SAVEPOINT faro_sync_op;",
            );
            // Only per-op data/constraint errors reject a single malformed remote op.
            // Fatal storage errors (SQLITE_FULL, SQLITE_IOERR, SQLITE_CORRUPT,
            // SQLITE_BUSY, SQLITE_READONLY, SQLITE_NOMEM, etc.) must propagate.
            if is_per_op_data_error(&err) {
                Ok(OpOutcome::Rejected)
            } else {
                Err(err)
            }
        }
    }
}

/// Max tolerated forward clock skew for incoming remote HLC timestamps (24h).
pub const MAX_HLC_FUTURE_SKEW_MS: i64 = 24 * 60 * 60 * 1000;

fn apply_single_op(tx: &Transaction<'_>, op: &SyncOpRecord) -> Result<OpOutcome> {
    let max_allowed_hlc = chrono::Utc::now().timestamp_millis().saturating_add(MAX_HLC_FUTURE_SKEW_MS);
    if op.op_id.trim().is_empty()
        || op.device_id.trim().is_empty()
        || op.entity_id.is_empty()
        || op.hlc_ts == i64::MAX
        || op.hlc_ts > max_allowed_hlc
    {
        return Ok(OpOutcome::Rejected);
    }

    let already_exists: bool = tx
        .query_row(
            "SELECT 1 FROM sync_ops WHERE op_id = ?1",
            [op.op_id.as_str()],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);
    if already_exists {
        return Ok(OpOutcome::Duplicate);
    }

    let Some(spec) = entity_spec(&op.entity_type) else {
        return Ok(OpOutcome::Rejected);
    };

    let Ok(Value::Object(patch)) = serde_json::from_str::<Value>(&op.patch_json) else {
        return Ok(OpOutcome::Rejected);
    };

    // Strict app_meta whitelist: only theme_config and app_preferences may arrive over sync.
    // Device-local keys (local_appearance_config, device_reminder_settings, desktop_exe_path,
    // sync_webdav_config, device_reminder_policy, mcp_access_config, ai_provider_config,
    // ai_write_policy, ai_last_seen, sync_vault_key, device_id) are always rejected.
    if op.entity_type == "app_meta" {
        let allowed = matches!(
            op.entity_id.as_str(),
            THEME_CONFIG_META_KEY | APP_PREFERENCES_META_KEY
        );
        if !allowed {
            return Ok(OpOutcome::Rejected);
        }
        if let Some(key_val) = patch.get("key") {
            if key_val.as_str() != Some(op.entity_id.as_str()) {
                return Ok(OpOutcome::Rejected);
            }
        }
        if op.entity_id == APP_PREFERENCES_META_KEY {
            let is_tombstone = patch.get("deleted_at").is_some_and(|v| !v.is_null());
            if let Some(val) = patch.get("value") {
                if !(is_tombstone && val.is_null()) {
                    let Some(raw) = val.as_str() else {
                        return Ok(OpOutcome::Rejected);
                    };
                    let Ok(parsed) = serde_json::from_str::<AppPreferences>(raw) else {
                        return Ok(OpOutcome::Rejected);
                    };
                    if parsed.normalized().is_err() {
                        return Ok(OpOutcome::Rejected);
                    }
                }
            }
        }
    }

    // Resolve PK values and parent existence requirements.
    let (pk_values, effective_entity_id) = match resolve_pk_and_validate_parents(tx, op, &patch)? {
        Some(v) => v,
        None => return Ok(OpOutcome::Rejected),
    };

    let row_exists = entity_row_exists(tx, spec, &pk_values)?;

    // Determine winning fields using per-field LWW: (hlc_ts, device_id) > (existing_hlc, existing_device_id).
    let mut winning_fields: Vec<(String, Value)> = Vec::new();
    let mut stale_fields: usize = 0;

    for (field_name, field_value) in &patch {
        let existing_clock: Option<(i64, String)> = tx
            .query_row(
                "SELECT hlc_ts, device_id FROM sync_field_clocks
                 WHERE entity_type = ?1 AND entity_id = ?2 AND field_name = ?3",
                params![op.entity_type, effective_entity_id, field_name],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        let wins = match existing_clock {
            None => true,
            Some((ext_hlc, ext_dev)) => {
                (op.hlc_ts, op.device_id.as_str()) > (ext_hlc, ext_dev.as_str())
            }
        };

        if wins {
            winning_fields.push((field_name.clone(), field_value.clone()));
        } else {
            stale_fields += 1;
        }
    }

    let mut affected_keys: Vec<(String, String)> = Vec::new();

    if op.entity_type == "tag" {
        let tag_outcome = apply_tag_row(tx, &pk_values[0], op, row_exists, &winning_fields)?;
        match tag_outcome {
            None => return Ok(OpOutcome::Rejected),
            Some(extra_affected) => affected_keys.extend(extra_affected),
        }
    } else if !winning_fields.is_empty() || !row_exists {
        let wrote = apply_generic_row(
            tx,
            spec,
            &pk_values,
            op,
            &patch,
            row_exists,
            &winning_fields,
        )?;
        if !wrote {
            return Ok(OpOutcome::Rejected);
        }
        affected_keys.push((op.entity_type.clone(), effective_entity_id.clone()));
    }

    // Update field clocks only for winning fields.
    for (field_name, _) in &winning_fields {
        upsert_field_clock(
            tx,
            &op.entity_type,
            &effective_entity_id,
            field_name,
            op.hlc_ts,
            &op.device_id,
        )?;
    }

    // Store accepted op verbatim with its original op_id, device_id, entity_id, and hlc_ts.
    tx.execute(
        "INSERT INTO sync_ops (op_id, device_id, entity_type, entity_id, patch_json, hlc_ts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            op.op_id,
            op.device_id,
            op.entity_type,
            op.entity_id,
            op.patch_json,
            op.hlc_ts
        ],
    )?;

    Ok(OpOutcome::Applied {
        stale_fields,
        affected_keys,
    })
}

fn resolve_pk_and_validate_parents(
    tx: &Transaction<'_>,
    op: &SyncOpRecord,
    patch: &Map<String, Value>,
) -> Result<Option<(Vec<String>, String)>> {
    match op.entity_type.as_str() {
        "task_tag" => {
            let Some((task_id, raw_tag_id)) = op.entity_id.split_once(':') else {
                return Ok(None);
            };
            if task_id.is_empty() || raw_tag_id.is_empty() {
                return Ok(None);
            }
            let canonical_tag_id = resolve_tag_alias(tx, raw_tag_id)?;
            if !pk_exists(tx, "tasks", "id", task_id)?
                || !pk_exists(tx, "tags", "id", &canonical_tag_id)?
            {
                return Ok(None);
            }
            let eff_id = format!("{task_id}:{canonical_tag_id}");
            Ok(Some((vec![task_id.to_string(), canonical_tag_id], eff_id)))
        }
        "task_occurrence" => {
            let Some((task_id, occ_key)) = op.entity_id.split_once(':') else {
                return Ok(None);
            };
            if task_id.is_empty() || occ_key.is_empty() {
                return Ok(None);
            }
            if !pk_exists(tx, "tasks", "id", task_id)? {
                return Ok(None);
            }
            Ok(Some((
                vec![task_id.to_string(), occ_key.to_string()],
                op.entity_id.clone(),
            )))
        }
        "habit_log" => {
            let Some((habit_id, log_date)) = op.entity_id.split_once(':') else {
                return Ok(None);
            };
            if habit_id.is_empty() || log_date.is_empty() {
                return Ok(None);
            }
            if !pk_exists(tx, "habits", "id", habit_id)? {
                return Ok(None);
            }
            Ok(Some((
                vec![habit_id.to_string(), log_date.to_string()],
                op.entity_id.clone(),
            )))
        }
        "task_reminder" => {
            let task_id = match patch.get("task_id").and_then(Value::as_str) {
                Some(id) => Some(id.to_string()),
                None => tx
                    .query_row(
                        "SELECT task_id FROM task_reminders WHERE id = ?1",
                        [op.entity_id.as_str()],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?,
            };
            let Some(task_id) = task_id else {
                return Ok(None);
            };
            if !pk_exists(tx, "tasks", "id", &task_id)? {
                return Ok(None);
            }
            Ok(Some((vec![op.entity_id.clone()], op.entity_id.clone())))
        }
        _ => Ok(Some((vec![op.entity_id.clone()], op.entity_id.clone()))),
    }
}

fn apply_tag_row(
    tx: &Transaction<'_>,
    tag_id: &str,
    op: &SyncOpRecord,
    row_exists: bool,
    winning_fields: &[(String, Value)],
) -> Result<Option<Vec<(String, String)>>> {
    if winning_fields.is_empty() && row_exists {
        return Ok(Some(Vec::new()));
    }

    let current_state: Option<(String, Option<String>, i64, i64, Option<i64>)> = tx
        .query_row(
            "SELECT name, color, created_at, updated_at, deleted_at FROM tags WHERE id = ?1",
            [tag_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    let mut name = current_state
        .as_ref()
        .map(|s| s.0.clone())
        .unwrap_or_default();
    let mut color = current_state.as_ref().and_then(|s| s.1.clone());
    let mut created_at = current_state.as_ref().map(|s| s.2).unwrap_or(op.hlc_ts);
    let mut updated_at = current_state.as_ref().map(|s| s.3).unwrap_or(op.hlc_ts);
    let mut deleted_at = current_state.as_ref().and_then(|s| s.4);

    for (field, val) in winning_fields {
        match field.as_str() {
            "name" => match json_to_sql(ColKind::Text, false, val) {
                Some(SqlValue::Text(s)) => name = s,
                _ => return Ok(None),
            },
            "color" => match json_to_sql(ColKind::Text, true, val) {
                Some(SqlValue::Text(s)) => color = Some(s),
                Some(SqlValue::Null) => color = None,
                _ => return Ok(None),
            },
            "created_at" => match json_to_sql(ColKind::Int, false, val) {
                Some(SqlValue::Integer(n)) => created_at = n,
                _ => return Ok(None),
            },
            "updated_at" => match json_to_sql(ColKind::Int, false, val) {
                Some(SqlValue::Integer(n)) => updated_at = n,
                _ => return Ok(None),
            },
            "deleted_at" => match json_to_sql(ColKind::Int, true, val) {
                Some(SqlValue::Integer(n)) => deleted_at = Some(n),
                Some(SqlValue::Null) => deleted_at = None,
                _ => return Ok(None),
            },
            _ => {}
        }
    }

    let mut affected = Vec::new();
    let tombstone_ts = op.hlc_ts.max(1);

    if deleted_at.is_none() {
        let colliding_id: Option<String> = tx
            .query_row(
                "SELECT id FROM tags WHERE name = ?1 AND deleted_at IS NULL AND id != ?2",
                params![name, tag_id],
                |r| r.get(0),
            )
            .optional()?;

        if let Some(other_id) = colliding_id {
            if other_id.as_str() < tag_id {
                // Existing local tag wins canonical ID; store incoming row as soft-deleted alias.
                let forced_deleted = Some(tombstone_ts);
                upsert_tag_columns(tx, tag_id, &name, color.as_deref(), created_at, updated_at, forced_deleted)?;
                record_tag_alias_and_migrate_links(tx, tag_id, &other_id, tombstone_ts)?;
                affected.push(("tag".to_string(), tag_id.to_string()));
                affected.push(("tag".to_string(), other_id));
                return Ok(Some(affected));
            } else {
                // Incoming remote tag wins canonical ID; soft-delete losing existing tag first
                // so idx_tags_name_active is satisfied when inserting/updating tag_id as active.
                tx.execute(
                    "UPDATE tags SET deleted_at = COALESCE(deleted_at, ?2), updated_at = MAX(updated_at, ?2)
                     WHERE id = ?1",
                    params![other_id, tombstone_ts],
                )?;
                upsert_tag_columns(tx, tag_id, &name, color.as_deref(), created_at, updated_at, None)?;
                record_tag_alias_and_migrate_links(tx, &other_id, tag_id, tombstone_ts)?;
                affected.push(("tag".to_string(), other_id));
                affected.push(("tag".to_string(), tag_id.to_string()));
                return Ok(Some(affected));
            }
        }
    }

    upsert_tag_columns(tx, tag_id, &name, color.as_deref(), created_at, updated_at, deleted_at)?;
    affected.push(("tag".to_string(), tag_id.to_string()));
    Ok(Some(affected))
}

fn upsert_tag_columns(
    tx: &Transaction<'_>,
    id: &str,
    name: &str,
    color: Option<&str>,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO tags (id, name, color, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name,
             color = excluded.color,
             created_at = excluded.created_at,
             updated_at = excluded.updated_at,
             deleted_at = excluded.deleted_at",
        params![id, name, color, created_at, updated_at, deleted_at],
    )?;
    Ok(())
}

fn record_tag_alias_and_migrate_links(
    tx: &Transaction<'_>,
    losing_id: &str,
    canonical_id: &str,
    ts: i64,
) -> Result<()> {
    if losing_id == canonical_id {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO sync_tag_aliases (remote_tag_id, canonical_tag_id)
         VALUES (?1, ?2)
         ON CONFLICT(remote_tag_id) DO UPDATE SET canonical_tag_id = excluded.canonical_tag_id",
        params![losing_id, canonical_id],
    )?;
    // Keep alias chains flat so transitive collisions point straight to the winner.
    tx.execute(
        "UPDATE sync_tag_aliases SET canonical_tag_id = ?2 WHERE canonical_tag_id = ?1 AND remote_tag_id != ?2",
        params![losing_id, canonical_id],
    )?;

    // Migrate task_tags referencing losing_id -> canonical_id while reconciling
    // columns and merging sync_field_clocks via LWW (hlc_ts, device_id).
    let losing_links: Vec<(String, i64, i64, Option<i64>)> = {
        let mut stmt = tx.prepare(
            "SELECT task_id, created_at, updated_at, deleted_at
             FROM task_tags
             WHERE tag_id = ?1",
        )?;
        let rows = stmt
            .query_map([losing_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    for (task_id, l_created, l_updated, l_deleted) in losing_links {
        merge_tag_link_into_canonical(
            tx,
            &task_id,
            losing_id,
            canonical_id,
            l_created,
            l_updated,
            l_deleted,
        )?;
    }

    tx.execute(
        "UPDATE task_tags
         SET deleted_at = COALESCE(deleted_at, ?2), updated_at = MAX(updated_at, ?2)
         WHERE tag_id = ?1 AND deleted_at IS NULL",
        params![losing_id, ts],
    )?;
    Ok(())
}

fn read_field_clock(
    tx: &Transaction<'_>,
    entity_type: &str,
    entity_id: &str,
    field_name: &str,
) -> Result<Option<(i64, String)>> {
    tx.query_row(
        "SELECT hlc_ts, device_id FROM sync_field_clocks
         WHERE entity_type = ?1 AND entity_id = ?2 AND field_name = ?3",
        params![entity_type, entity_id, field_name],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(Into::into)
}

fn merge_tag_link_into_canonical(
    tx: &Transaction<'_>,
    task_id: &str,
    losing_id: &str,
    canonical_id: &str,
    l_created: i64,
    l_updated: i64,
    l_deleted: Option<i64>,
) -> Result<()> {
    let losing_entity_id = format!("{task_id}:{losing_id}");
    let canonical_entity_id = format!("{task_id}:{canonical_id}");

    let existing: Option<(i64, i64, Option<i64>)> = tx
        .query_row(
            "SELECT created_at, updated_at, deleted_at
             FROM task_tags
             WHERE task_id = ?1 AND tag_id = ?2",
            params![task_id, canonical_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let losing_clocks: Vec<(String, i64, String)> = {
        let mut stmt = tx.prepare(
            "SELECT field_name, hlc_ts, device_id
             FROM sync_field_clocks
             WHERE entity_type = 'task_tag' AND entity_id = ?1",
        )?;
        let rows = stmt
            .query_map([losing_entity_id.as_str()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };

    match existing {
        None => {
            tx.execute(
                "INSERT INTO task_tags (task_id, tag_id, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![task_id, canonical_id, l_created, l_updated, l_deleted],
            )?;
        }
        Some((mut c_created, mut c_updated, mut c_deleted)) => {
            let losing_wins = |field: &str, fallback: bool| -> Result<bool> {
                let lc = losing_clocks
                    .iter()
                    .find(|(name, _, _)| name == field)
                    .map(|(_, hlc, dev)| (*hlc, dev.as_str()));
                let cc = read_field_clock(tx, "task_tag", &canonical_entity_id, field)?;
                Ok(match (lc, cc.as_ref().map(|(h, d)| (*h, d.as_str()))) {
                    (Some(l), Some(c)) => l > c,
                    (Some(_), None) => true,
                    (None, Some(_)) => false,
                    (None, None) => fallback,
                })
            };

            if losing_wins("created_at", l_created < c_created)? {
                c_created = l_created;
            }
            if losing_wins("updated_at", l_updated > c_updated)? {
                c_updated = l_updated;
            }
            if losing_wins("deleted_at", l_updated > c_updated)? {
                c_deleted = l_deleted;
            }

            tx.execute(
                "UPDATE task_tags
                 SET created_at = ?1, updated_at = ?2, deleted_at = ?3
                 WHERE task_id = ?4 AND tag_id = ?5",
                params![c_created, c_updated, c_deleted, task_id, canonical_id],
            )?;
        }
    }

    for (field_name, hlc_ts, device_id) in losing_clocks {
        upsert_field_clock(
            tx,
            "task_tag",
            &canonical_entity_id,
            &field_name,
            hlc_ts,
            &device_id,
        )?;
    }

    Ok(())
}

fn resolve_tag_alias(tx: &Transaction<'_>, raw_tag_id: &str) -> Result<String> {
    let mut current = raw_tag_id.to_string();
    let mut visited = HashSet::new();
    visited.insert(current.clone());
    loop {
        let next: Option<String> = tx
            .query_row(
                "SELECT canonical_tag_id FROM sync_tag_aliases WHERE remote_tag_id = ?1",
                [current.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        match next {
            Some(target) if target != current && visited.insert(target.clone()) => {
                current = target;
            }
            _ => return Ok(current),
        }
    }
}

fn apply_generic_row(
    tx: &Transaction<'_>,
    spec: &'static EntitySpec,
    pk_values: &[String],
    op: &SyncOpRecord,
    patch: &Map<String, Value>,
    row_exists: bool,
    winning_fields: &[(String, Value)],
) -> Result<bool> {
    if !row_exists {
        let mut insert_cols: Vec<&'static str> = Vec::with_capacity(spec.cols.len());
        let mut insert_vals: Vec<SqlValue> = Vec::with_capacity(spec.cols.len());

        let default_ts = patch
            .get("updated_at")
            .and_then(Value::as_i64)
            .unwrap_or(op.hlc_ts);
        let default_created_at = patch
            .get("created_at")
            .and_then(Value::as_i64)
            .unwrap_or(default_ts);

        let win_map: HashMap<&str, &Value> = winning_fields
            .iter()
            .map(|(k, v)| (k.as_str(), v))
            .collect();

        for col in spec.cols {
            let val = if col.is_pk {
                let pk_idx = spec
                    .pk_cols
                    .iter()
                    .position(|p| *p == col.name)
                    .unwrap_or(0);
                SqlValue::Text(pk_values[pk_idx].clone())
            } else if let Some(json_val) = win_map.get(col.name) {
                match json_to_sql(col.kind, col.nullable, json_val) {
                    Some(v) => v,
                    None => return Ok(false),
                }
            } else {
                default_sql_value(spec.table, col, default_created_at, default_ts)
            };
            insert_cols.push(col.name);
            insert_vals.push(val);
        }

        let placeholders: Vec<&str> = vec!["?"; insert_cols.len()];
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            spec.table,
            insert_cols.join(", "),
            placeholders.join(", ")
        );
        tx.execute(&sql, params_from_iter(insert_vals))?;
        return Ok(true);
    }

    let mut set_clauses: Vec<String> = Vec::new();
    let mut sql_params: Vec<SqlValue> = Vec::new();

    for (field_name, field_value) in winning_fields {
        let Some(col) = spec.cols.iter().find(|c| c.name == field_name.as_str()) else {
            continue;
        };
        if col.is_pk {
            continue;
        }
        let Some(sql_val) = json_to_sql(col.kind, col.nullable, field_value) else {
            return Ok(false);
        };
        set_clauses.push(format!("{} = ?", col.name));
        sql_params.push(sql_val);
    }

    if set_clauses.is_empty() {
        return Ok(true);
    }

    let where_clauses: Vec<String> = spec
        .pk_cols
        .iter()
        .map(|pk| format!("{pk} = ?"))
        .collect();
    for pk_val in pk_values {
        sql_params.push(SqlValue::Text(pk_val.clone()));
    }

    let sql = format!(
        "UPDATE {} SET {} WHERE {}",
        spec.table,
        set_clauses.join(", "),
        where_clauses.join(" AND ")
    );
    tx.execute(&sql, params_from_iter(sql_params))?;
    Ok(true)
}

fn entity_row_exists(
    tx: &Transaction<'_>,
    spec: &'static EntitySpec,
    pk_values: &[String],
) -> Result<bool> {
    let where_clauses: Vec<String> = spec
        .pk_cols
        .iter()
        .map(|pk| format!("{pk} = ?"))
        .collect();
    let sql = format!(
        "SELECT 1 FROM {} WHERE {}",
        spec.table,
        where_clauses.join(" AND ")
    );
    let params: Vec<SqlValue> = pk_values
        .iter()
        .map(|v| SqlValue::Text(v.clone()))
        .collect();
    let exists = tx
        .query_row(&sql, params_from_iter(params), |_| Ok(true))
        .optional()?
        .unwrap_or(false);
    Ok(exists)
}

fn pk_exists(tx: &Transaction<'_>, table: &str, pk_col: &str, id: &str) -> Result<bool> {
    let sql = format!("SELECT 1 FROM {table} WHERE {pk_col} = ?1");
    let exists = tx
        .query_row(&sql, [id], |_| Ok(true))
        .optional()?
        .unwrap_or(false);
    Ok(exists)
}

fn json_to_sql(kind: ColKind, nullable: bool, val: &Value) -> Option<SqlValue> {
    if val.is_null() {
        return if nullable {
            Some(SqlValue::Null)
        } else {
            None
        };
    }
    match kind {
        ColKind::Text => val.as_str().map(|s| SqlValue::Text(s.to_string())),
        ColKind::Int => val
            .as_i64()
            .or_else(|| val.as_u64().and_then(|u| i64::try_from(u).ok()))
            .map(SqlValue::Integer),
        ColKind::BoolInt => {
            if let Some(b) = val.as_bool() {
                Some(SqlValue::Integer(i64::from(b)))
            } else {
                val.as_i64().map(|n| SqlValue::Integer(i64::from(n != 0)))
            }
        }
    }
}

fn default_sql_value(
    table: &str,
    col: &ColSpec,
    default_created_at: i64,
    default_updated_at: i64,
) -> SqlValue {
    if col.nullable {
        return SqlValue::Null;
    }
    match (table, col.name) {
        (_, "created_at") => SqlValue::Integer(default_created_at),
        (_, "updated_at") => SqlValue::Integer(default_updated_at),
        ("tasks", "status") | ("task_occurrences", "status") => SqlValue::Text("todo".into()),
        ("tasks", "resistance_level") => SqlValue::Text("l1".into()),
        ("task_reminders", "mode") => SqlValue::Text("soft".into()),
        ("habits", "section") => SqlValue::Text("anytime".into()),
        ("habits", "frequency_json") => SqlValue::Text("{}".into()),
        ("habits", "target_count") => SqlValue::Integer(1),
        ("focus_sessions", "mode") => SqlValue::Text("countdown".into()),
        ("focus_sessions", "started_at") => SqlValue::Integer(default_created_at),
        ("wishes", "tier") => SqlValue::Text("t1".into()),
        ("wishes", "cost") => SqlValue::Integer(1),
        ("wishes", "status") => SqlValue::Text("active".into()),
        ("reward_ledger", "kind") => SqlValue::Text("manual_adjust".into()),
        ("reward_ledger", "rarity") => SqlValue::Text("common".into()),
        ("brain_dump_queue", "source") => SqlValue::Text("quick_capture".into()),
        ("brain_dump_queue", "status") => SqlValue::Text("pending".into()),
        _ => match col.kind {
            ColKind::Text => SqlValue::Text(String::new()),
            ColKind::Int | ColKind::BoolInt => SqlValue::Integer(0),
        },
    }
}

fn null_dangling_optional_fks(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "UPDATE lists SET folder_id = NULL
         WHERE folder_id IS NOT NULL AND folder_id NOT IN (SELECT id FROM list_folders);
         UPDATE tasks SET list_id = NULL
         WHERE list_id IS NOT NULL AND list_id NOT IN (SELECT id FROM lists);
         UPDATE tasks SET parent_task_id = NULL, root_task_id = NULL, depth = 0
         WHERE parent_task_id IS NOT NULL AND parent_task_id NOT IN (SELECT id FROM tasks);
         UPDATE tasks SET root_task_id = NULL
         WHERE root_task_id IS NOT NULL AND root_task_id NOT IN (SELECT id FROM tasks);
         UPDATE focus_sessions SET task_id = NULL
         WHERE task_id IS NOT NULL AND task_id NOT IN (SELECT id FROM tasks);",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CreateTaskInput, HabitRepo, ListRepo, TaskFilter, TaskRepo, TaskStatus, ThemeConfig,
        ThemeRepo, UpdateTaskInput, THEME_CONFIG_META_KEY,
    };
    use serde_json::json;

    fn mk_op(
        op_id: &str,
        device_id: &str,
        entity_type: &str,
        entity_id: &str,
        patch: serde_json::Value,
        hlc_ts: i64,
    ) -> SyncOpRecord {
        SyncOpRecord {
            seq: 0,
            op_id: op_id.to_string(),
            device_id: device_id.to_string(),
            entity_type: entity_type.to_string(),
            entity_id: entity_id.to_string(),
            patch_json: patch.to_string(),
            hlc_ts,
        }
    }

    #[test]
    fn field_level_lww_merges_concurrent_status_and_notes_without_overwrite() {
        let db = FaroDb::open_in_memory().unwrap();
        let create_op = mk_op(
            "op-create",
            "dev-a",
            "task",
            "task-lww",
            json!({
                "id": "task-lww",
                "title": "Plan trip",
                "notes_md": "initial",
                "priority": 1,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 100,
                "updated_at": 100,
                "deleted_at": null
            }),
            100,
        );
        SyncEngine::apply_remote_ops(&db, &[create_op]).unwrap();

        // Device A marks done at HLC 200; Device B updates notes_md at HLC 150.
        let op_status = mk_op(
            "op-status",
            "dev-a",
            "task",
            "task-lww",
            json!({ "status": "done", "completed_at": 200, "updated_at": 200 }),
            200,
        );
        let op_notes = mk_op(
            "op-notes",
            "dev-b",
            "task",
            "task-lww",
            json!({ "notes_md": "book flights", "updated_at": 150 }),
            150,
        );

        // Apply op_status first, then stale-timestamp op_notes across separate batches
        // to verify per-field LWW rejects only the stale updated_at field.
        let rep_status = SyncEngine::apply_remote_ops(&db, &[op_status]).unwrap();
        let rep_notes = SyncEngine::apply_remote_ops(&db, &[op_notes]).unwrap();
        assert_eq!(rep_status.applied, 1);
        assert_eq!(rep_notes.applied, 1);
        assert_eq!(rep_status.rejected_ops + rep_notes.rejected_ops, 0);
        // op_notes updated_at (150) lost to op_status updated_at (200)
        assert_eq!(rep_notes.ignored_stale_fields, 1);

        let task = TaskRepo::get(&db, "task-lww").unwrap();
        assert_eq!(task.status, TaskStatus::Done);
        assert_eq!(task.completed_at, Some(200));
        assert_eq!(task.notes_md, "book flights");
        assert_eq!(task.updated_at, 200);
    }

    #[test]
    fn field_level_lww_breaks_equal_hlc_ties_deterministically_by_device_id() {
        let db1 = FaroDb::open_in_memory().unwrap();
        let db2 = FaroDb::open_in_memory().unwrap();

        let base = mk_op(
            "op-base",
            "dev-0",
            "task",
            "task-tie",
            json!({
                "id": "task-tie",
                "title": "Base",
                "notes_md": "",
                "priority": 0,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 100,
                "updated_at": 100,
                "deleted_at": null
            }),
            100,
        );
        let from_a = mk_op(
            "op-a",
            "dev-a",
            "task",
            "task-tie",
            json!({ "title": "From A" }),
            500,
        );
        let from_b = mk_op(
            "op-b",
            "dev-b",
            "task",
            "task-tie",
            json!({ "title": "From B" }),
            500,
        );

        // Apply in opposite arrival orders on db1 and db2.
        SyncEngine::apply_remote_ops(&db1, &[base.clone(), from_a.clone(), from_b.clone()]).unwrap();
        SyncEngine::apply_remote_ops(&db2, &[base, from_b, from_a]).unwrap();

        assert_eq!(TaskRepo::get(&db1, "task-tie").unwrap().title, "From B");
        assert_eq!(TaskRepo::get(&db2, "task-tie").unwrap().title, "From B");
    }

    #[test]
    fn tombstone_delete_prevents_resurrection_on_concurrent_edit_and_allows_newer_restore() {
        let db = FaroDb::open_in_memory().unwrap();
        let created = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Initial".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let base_hlc = db.current_hlc();

        // Remote delete at base_hlc + 10
        let delete_op = mk_op(
            "op-del",
            "dev-b",
            "task",
            &created.id,
            json!({ "status": "deleted", "deleted_at": base_hlc + 10, "updated_at": base_hlc + 10 }),
            base_hlc + 10,
        );
        // Concurrent edit to title (higher HLC, no deleted_at) and status change (even higher HLC, no deleted_at)
        let edit_op = mk_op(
            "op-edit",
            "dev-c",
            "task",
            &created.id,
            json!({ "title": "Edited after delete", "updated_at": base_hlc + 20 }),
            base_hlc + 20,
        );
        let done_op = mk_op(
            "op-done",
            "dev-c",
            "task",
            &created.id,
            json!({ "status": "done", "completed_at": base_hlc + 30, "updated_at": base_hlc + 30 }),
            base_hlc + 30,
        );
        SyncEngine::apply_remote_ops(&db, &[delete_op, edit_op, done_op]).unwrap();

        let fetched = TaskRepo::get(&db, &created.id).unwrap();
        assert_eq!(fetched.title, "Edited after delete");
        assert_eq!(fetched.deleted_at, Some(base_hlc + 10));
        // Excluded from active list queries
        assert!(TaskRepo::list(&db, TaskFilter::default()).unwrap().is_empty());

        // Stale restore (hlc < delete hlc) MUST NOT resurrect
        let stale_restore = mk_op(
            "op-restore-stale",
            "dev-d",
            "task",
            &created.id,
            json!({ "status": "todo", "deleted_at": null, "updated_at": base_hlc + 5 }),
            base_hlc + 5,
        );
        SyncEngine::apply_remote_ops(&db, &[stale_restore]).unwrap();
        assert_eq!(TaskRepo::get(&db, &created.id).unwrap().deleted_at, Some(base_hlc + 10));

        // Newer explicit restore clears deleted_at
        let newer_restore = mk_op(
            "op-restore-new",
            "dev-d",
            "task",
            &created.id,
            json!({ "status": "todo", "deleted_at": null, "updated_at": base_hlc + 50 }),
            base_hlc + 50,
        );
        SyncEngine::apply_remote_ops(&db, &[newer_restore]).unwrap();
        let restored = TaskRepo::get(&db, &created.id).unwrap();
        assert_eq!(restored.deleted_at, None);
        assert_eq!(restored.status, TaskStatus::Todo);
        assert_eq!(TaskRepo::list(&db, TaskFilter::default()).unwrap().len(), 1);
    }

    #[test]
    fn concurrent_same_name_tags_converge_to_canonical_uuid_without_unique_error() {
        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();

        let task_a = TaskRepo::create(
            &db_a,
            CreateTaskInput {
                title: "Task A".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let task_b = TaskRepo::create(
            &db_b,
            CreateTaskInput {
                title: "Task B".into(),
                ..Default::default()
            },
        )
        .unwrap();

        // Seed tag "aaa-work" on A and "bbb-work" on B via ops so IDs are deterministic.
        let ops_from_a = vec![
            mk_op(
                "op-tag-a",
                "dev-a",
                "tag",
                "aaa-work",
                json!({ "id": "aaa-work", "name": "work", "color": "#111111", "created_at": 100, "updated_at": 100, "deleted_at": null }),
                100,
            ),
            mk_op(
                "op-tt-a",
                "dev-a",
                "task_tag",
                &format!("{}:aaa-work", task_a.id),
                json!({ "task_id": task_a.id, "tag_id": "aaa-work", "updated_at": 101, "deleted_at": null }),
                101,
            ),
        ];
        let ops_from_b = vec![
            mk_op(
                "op-tag-b",
                "dev-b",
                "tag",
                "bbb-work",
                json!({ "id": "bbb-work", "name": "work", "color": "#222222", "created_at": 100, "updated_at": 100, "deleted_at": null }),
                100,
            ),
            mk_op(
                "op-tt-b",
                "dev-b",
                "task_tag",
                &format!("{}:bbb-work", task_b.id),
                json!({ "task_id": task_b.id, "tag_id": "bbb-work", "updated_at": 101, "deleted_at": null }),
                101,
            ),
        ];

        SyncEngine::apply_remote_ops(&db_a, &ops_from_a).unwrap();
        SyncEngine::apply_remote_ops(&db_b, &ops_from_b).unwrap();

        let (all_a, _) = SyncEngine::list_ops_since(&db_a, 0, 100).unwrap();
        let (all_b, _) = SyncEngine::list_ops_since(&db_b, 0, 100).unwrap();

        let rep_a = SyncEngine::apply_remote_ops(&db_a, &all_b).unwrap();
        let rep_b = SyncEngine::apply_remote_ops(&db_b, &all_a).unwrap();
        assert_eq!(rep_a.rejected_ops, 0);
        assert_eq!(rep_b.rejected_ops, 0);

        for (label, db) in [("A", &db_a), ("B", &db_b)] {
            let active_tags: Vec<String> = {
                let conn = db.conn();
                let mut stmt = conn
                    .prepare("SELECT id FROM tags WHERE name = 'work' AND deleted_at IS NULL")
                    .unwrap();
                stmt.query_map([], |r| r.get(0))
                    .unwrap()
                    .map(|r| r.unwrap())
                    .collect()
            };
            assert_eq!(active_tags, vec!["aaa-work".to_string()], "device {label}");

            let alias: String = db
                .conn()
                .query_row(
                    "SELECT canonical_tag_id FROM sync_tag_aliases WHERE remote_tag_id = 'bbb-work'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(alias, "aaa-work", "device {label}");

            let mut linked_tasks: Vec<String> = {
                let conn = db.conn();
                let mut stmt = conn
                    .prepare(
                        "SELECT task_id FROM task_tags WHERE tag_id = 'aaa-work' AND deleted_at IS NULL ORDER BY task_id",
                    )
                    .unwrap();
                stmt.query_map([], |r| r.get(0))
                    .unwrap()
                    .map(|r| r.unwrap())
                    .collect()
            };
            let mut expected = vec![task_a.id.clone(), task_b.id.clone()];
            expected.sort();
            linked_tasks.sort();
            assert_eq!(linked_tasks, expected, "device {label}");
        }
    }

    #[test]
    fn out_of_order_batch_with_list_parent_child_reminder_occurrence_habit_focus_and_theme_converges_cleanly() {
        let db = FaroDb::open_in_memory().unwrap();
        let theme = ThemeConfig::from_preset("obsidian-dark").unwrap();
        let theme_json = serde_json::to_string(&theme).unwrap();

        // Deliberately reversed order: leaf entities before their parents!
        let batch = vec![
            mk_op(
                "op-theme",
                "dev-b",
                "app_meta",
                THEME_CONFIG_META_KEY,
                json!({ "key": THEME_CONFIG_META_KEY, "value": theme_json, "updated_at": 110 }),
                110,
            ),
            mk_op(
                "op-focus",
                "dev-b",
                "focus_session",
                "fs-1",
                json!({
                    "id": "fs-1",
                    "task_id": "t-child",
                    "title": "Deep work",
                    "mode": "countdown",
                    "started_at": 1000,
                    "ended_at": 2500,
                    "duration_sec": 1500,
                    "note": "flow",
                    "created_at": 1000,
                    "updated_at": 2500,
                    "deleted_at": null
                }),
                109,
            ),
            mk_op(
                "op-hlog",
                "dev-b",
                "habit_log",
                "h-1:2026-12-25",
                json!({
                    "habit_id": "h-1",
                    "log_date": "2026-12-25",
                    "count": 2,
                    "completed": true,
                    "updated_at": 108,
                    "deleted_at": null
                }),
                108,
            ),
            mk_op(
                "op-habit",
                "dev-b",
                "habit",
                "h-1",
                json!({
                    "id": "h-1",
                    "name": "Hydrate",
                    "section": "morning",
                    "frequency_json": serde_json::to_string(&crate::HabitFrequency::Daily).unwrap(),
                    "target_count": 2,
                    "color": "#0ea5e9",
                    "icon": "droplet",
                    "reminder_time": "08:00",
                    "sort_order": 0,
                    "is_archived": false,
                    "created_at": 100,
                    "updated_at": 107,
                    "deleted_at": null
                }),
                107,
            ),
            mk_op(
                "op-occ",
                "dev-b",
                "task_occurrence",
                "t-root:2026-12-25",
                json!({
                    "task_id": "t-root",
                    "occurrence_key": "2026-12-25",
                    "status": "done",
                    "completed_at": 5000,
                    "updated_at": 106,
                    "deleted_at": null
                }),
                106,
            ),
            mk_op(
                "op-rem",
                "dev-b",
                "task_reminder",
                "rem-1",
                json!({
                    "id": "rem-1",
                    "task_id": "t-root",
                    "offset_minutes": 15,
                    "fixed_time": null,
                    "mode": "strong",
                    "created_at": 100,
                    "updated_at": 105,
                    "deleted_at": null
                }),
                105,
            ),
            mk_op(
                "op-child",
                "dev-b",
                "task",
                "t-child",
                json!({
                    "id": "t-child",
                    "parent_task_id": "t-root",
                    "root_task_id": "t-root",
                    "depth": 1,
                    "list_id": "list-1",
                    "title": "Child",
                    "notes_md": "",
                    "priority": 1,
                    "status": "todo",
                    "is_all_day": false,
                    "sort_order": 0,
                    "created_at": 100,
                    "updated_at": 104,
                    "deleted_at": null
                }),
                104,
            ),
            mk_op(
                "op-root",
                "dev-b",
                "task",
                "t-root",
                json!({
                    "id": "t-root",
                    "parent_task_id": null,
                    "root_task_id": null,
                    "depth": 0,
                    "list_id": "list-1",
                    "title": "Root",
                    "notes_md": "",
                    "priority": 2,
                    "status": "todo",
                    "is_all_day": false,
                    "sort_order": 0,
                    "created_at": 100,
                    "updated_at": 103,
                    "deleted_at": null
                }),
                103,
            ),
            mk_op(
                "op-list",
                "dev-b",
                "list",
                "list-1",
                json!({
                    "id": "list-1",
                    "folder_id": "fold-1",
                    "name": "Projects",
                    "color": "#3b82f6",
                    "icon": "folder",
                    "sort_order": 1,
                    "created_at": 100,
                    "updated_at": 102,
                    "deleted_at": null
                }),
                102,
            ),
            mk_op(
                "op-folder",
                "dev-b",
                "list_folder",
                "fold-1",
                json!({
                    "id": "fold-1",
                    "name": "Work",
                    "sort_order": 0,
                    "is_collapsed": false,
                    "created_at": 100,
                    "updated_at": 101,
                    "deleted_at": null
                }),
                101,
            ),
            // Include a task referencing a missing list_id to verify dangling optional FK nulling
            mk_op(
                "op-orphan-list-task",
                "dev-b",
                "task",
                "t-dangling",
                json!({
                    "id": "t-dangling",
                    "list_id": "nonexistent-list",
                    "title": "Floating",
                    "notes_md": "",
                    "priority": 0,
                    "status": "todo",
                    "is_all_day": false,
                    "depth": 0,
                    "sort_order": 0,
                    "created_at": 100,
                    "updated_at": 111,
                    "deleted_at": null
                }),
                111,
            ),
        ];

        let report = SyncEngine::apply_remote_ops(&db, &batch).unwrap();
        assert_eq!(report.applied, batch.len());
        assert_eq!(report.rejected_ops, 0);
        assert_eq!(report.max_hlc_seen, 111);

        let tree = ListRepo::list_all(&db).unwrap();
        assert_eq!(tree.folders.len(), 1);
        assert_eq!(tree.lists.len(), 1);
        assert_eq!(tree.lists[0].folder_id.as_deref(), Some("fold-1"));

        let root = TaskRepo::get(&db, "t-root").unwrap();
        assert_eq!(root.reminders.len(), 1);
        assert_eq!(root.list_id.as_deref(), Some("list-1"));

        let child = TaskRepo::get(&db, "t-child").unwrap();
        assert_eq!(child.parent_task_id.as_deref(), Some("t-root"));
        assert_eq!(child.root_task_id.as_deref(), Some("t-root"));

        let dangling = TaskRepo::get(&db, "t-dangling").unwrap();
        assert_eq!(dangling.list_id, None);

        let occ_status: String = db
            .conn()
            .query_row(
                "SELECT status FROM task_occurrences WHERE task_id = 't-root' AND occurrence_key = '2026-12-25'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(occ_status, "done");

        let habit_statuses = HabitRepo::status_for_date(&db, "2026-12-25").unwrap();
        assert_eq!(habit_statuses.len(), 1);
        assert!(habit_statuses[0].completed);
        assert_eq!(habit_statuses[0].today_count, 2);

        let focus_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM focus_sessions WHERE id = 'fs-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(focus_count, 1);

        assert_eq!(ThemeRepo::load_theme(&db).unwrap(), theme);
    }

    #[test]
    fn apply_remote_ops_is_idempotent_advances_hlc_and_rejects_local_app_meta_keys() {
        let db = FaroDb::open_in_memory().unwrap();
        let future_hlc = chrono::Utc::now().timestamp_millis() + 50_000;

        let valid_op = mk_op(
            "op-valid",
            "dev-z",
            "task",
            "t-idem",
            json!({
                "id": "t-idem",
                "title": "Once",
                "notes_md": "",
                "priority": 0,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": future_hlc,
                "updated_at": future_hlc,
                "deleted_at": null
            }),
            future_hlc,
        );
        let forbidden_meta_ops = vec![
            mk_op(
                "op-bad-vault",
                "evil",
                "app_meta",
                "sync_vault_key",
                json!({ "key": "sync_vault_key", "value": "pwned", "updated_at": future_hlc + 9999 }),
                future_hlc + 9999,
            ),
            mk_op(
                "op-bad-device",
                "evil",
                "app_meta",
                "device_id",
                json!({ "key": "device_id", "value": "spoof", "updated_at": future_hlc + 9999 }),
                future_hlc + 9999,
            ),
            mk_op(
                "op-bad-local",
                "evil",
                "app_meta",
                "local_appearance_config",
                json!({ "key": "local_appearance_config", "value": "{}", "updated_at": future_hlc + 9999 }),
                future_hlc + 9999,
            ),
            mk_op(
                "op-orphan-rem",
                "dev-z",
                "task_reminder",
                "rem-orphan",
                json!({ "id": "rem-orphan", "task_id": "missing-task", "mode": "soft", "created_at": 1, "updated_at": 1, "deleted_at": null }),
                future_hlc + 1,
            ),
        ];

        let mut first_batch = vec![valid_op.clone()];
        first_batch.extend(forbidden_meta_ops);

        let rep1 = SyncEngine::apply_remote_ops(&db, &first_batch).unwrap();
        assert_eq!(rep1.applied, 1);
        assert_eq!(rep1.skipped_duplicates, 0);
        assert_eq!(rep1.rejected_ops, 4);
        assert_eq!(rep1.max_hlc_seen, future_hlc);
        assert_eq!(db.current_hlc(), future_hlc);
        assert!(db.next_hlc() > future_hlc);
        assert!(db.current_hlc() < future_hlc + 9999);

        // Device ID untouched and rejected ops not inserted into sync_ops
        let stored_dev: String = db
            .conn()
            .query_row("SELECT value FROM app_meta WHERE key = 'device_id'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stored_dev, db.device_id());

        let op_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(op_count, 1);

        // Re-applying same valid_op skips duplicate
        let rep2 = SyncEngine::apply_remote_ops(&db, &[valid_op]).unwrap();
        assert_eq!(rep2.applied, 0);
        assert_eq!(rep2.skipped_duplicates, 1);
        assert_eq!(rep2.rejected_ops, 0);
    }

    #[test]
    fn list_ops_since_and_list_device_ops_since_paginate_by_arrival_rowid() {
        let db = FaroDb::open_in_memory().unwrap();
        assert_eq!(SyncEngine::latest_seq(&db).unwrap(), 0);

        let t = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Local 1".into(),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::update(
            &db,
            &t.id,
            UpdateTaskInput {
                title: Some("Local 2".into()),
                ..Default::default()
            },
        )
        .unwrap();

        // Remote op with OLDER hlc_ts arrives AFTER local ops -> MUST still get a higher seq (rowid)!
        let older_remote = mk_op(
            "op-old-hlc",
            "dev-remote",
            "task",
            "t-old",
            json!({
                "id": "t-old",
                "title": "Old HLC Late Arrival",
                "notes_md": "",
                "priority": 0,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 10,
                "updated_at": 10,
                "deleted_at": null
            }),
            10,
        );
        SyncEngine::apply_remote_ops(&db, &[older_remote]).unwrap();

        let latest = SyncEngine::latest_seq(&db).unwrap();
        assert_eq!(latest, 3);

        let (page1, cur1) = SyncEngine::list_ops_since(&db, 0, 2).unwrap();
        assert_eq!(page1.len(), 2);
        assert!(page1[0].seq < page1[1].seq);
        assert_eq!(cur1, page1[1].seq);

        let (page2, cur2) = SyncEngine::list_ops_since(&db, cur1, 2).unwrap();
        assert_eq!(page2.len(), 1);
        assert_eq!(page2[0].op_id, "op-old-hlc");
        assert!(page2[0].seq > cur1);
        assert_eq!(cur2, latest);

        let (empty, cur3) = SyncEngine::list_ops_since(&db, cur2, 2).unwrap();
        assert!(empty.is_empty());
        assert_eq!(cur3, latest);

        // Device-filtered pagination
        let (dev_local, dev_cur) =
            SyncEngine::list_device_ops_since(&db, db.device_id(), 0, 10).unwrap();
        assert_eq!(dev_local.len(), 2);
        assert!(dev_local.iter().all(|o| o.device_id == db.device_id()));
        assert_eq!(dev_cur, dev_local.last().unwrap().seq);

        let (dev_remote, dev_rem_cur) =
            SyncEngine::list_device_ops_since(&db, "dev-remote", 0, 10).unwrap();
        assert_eq!(dev_remote.len(), 1);
        assert_eq!(dev_remote[0].op_id, "op-old-hlc");
        assert_eq!(dev_rem_cur, latest);
    }

    #[test]
    fn savepoint_propagates_fatal_sqlite_errors_and_rejects_only_data_errors() {
        use crate::error::FaroError;
        use rusqlite::ErrorCode;

        let mk_ffi_err = |raw_code: std::ffi::c_int| {
            FaroError::Db(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(raw_code),
                None,
            ))
        };
        assert!(is_per_op_data_error(&mk_ffi_err(rusqlite::ffi::SQLITE_CONSTRAINT)));
        assert!(is_per_op_data_error(&mk_ffi_err(rusqlite::ffi::SQLITE_MISMATCH)));
        for fatal in [
            rusqlite::ffi::SQLITE_FULL,
            rusqlite::ffi::SQLITE_IOERR,
            rusqlite::ffi::SQLITE_CORRUPT,
            rusqlite::ffi::SQLITE_BUSY,
            rusqlite::ffi::SQLITE_READONLY,
            rusqlite::ffi::SQLITE_NOMEM,
        ] {
            assert!(
                !is_per_op_data_error(&mk_ffi_err(fatal)),
                "fatal sqlite code {fatal} must not be swallowed as per-op rejection"
            );
        }

        // End-to-end: ConstraintViolation rejects only the bad op; valid sibling commits.
        let db = FaroDb::open_in_memory().unwrap();
        let bad_priority = mk_op(
            "op-bad-priority",
            "dev-b",
            "task",
            "t-bad",
            json!({
                "id": "t-bad",
                "title": "Bad priority",
                "notes_md": "",
                "priority": 99,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 100,
                "updated_at": 100,
                "deleted_at": null
            }),
            100,
        );
        let good_task = mk_op(
            "op-good-task",
            "dev-b",
            "task",
            "t-good",
            json!({
                "id": "t-good",
                "title": "Valid",
                "notes_md": "",
                "priority": 1,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 101,
                "updated_at": 101,
                "deleted_at": null
            }),
            101,
        );
        let rep = SyncEngine::apply_remote_ops(&db, &[bad_priority, good_task]).unwrap();
        assert_eq!(rep.applied, 1);
        assert_eq!(rep.rejected_ops, 1);
        assert!(TaskRepo::get(&db, "t-good").is_ok());
        assert!(TaskRepo::get(&db, "t-bad").is_err());

        // End-to-end: SQLITE_READONLY (PRAGMA query_only = ON) MUST propagate as Err.
        let ro_db = FaroDb::open_in_memory().unwrap();
        ro_db.conn().execute_batch("PRAGMA query_only = ON;").unwrap();
        let ro_op = mk_op(
            "op-ro",
            "dev-b",
            "task",
            "t-ro",
            json!({
                "id": "t-ro",
                "title": "Should fail",
                "notes_md": "",
                "priority": 0,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 100,
                "updated_at": 100,
                "deleted_at": null
            }),
            100,
        );
        let err = SyncEngine::apply_remote_ops(&ro_db, &[ro_op]).unwrap_err();
        assert!(
            matches!(
                err,
                FaroError::Db(rusqlite::Error::SqliteFailure(ffi_err, _))
                    if ffi_err.code == ErrorCode::ReadOnly
            ),
            "expected SQLITE_READONLY propagation, got {err:?}"
        );
    }

    #[test]
    fn tag_alias_migration_merges_field_clocks_and_preserves_newer_task_tag_state() {
        // Part 1: Cross-device tag collision where canonical tag has an older tombstone (hlc=200)
        // and losing tag has a newer active link (hlc=300), followed by a stale delete (hlc=250).
        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();

        let task_op = mk_op(
            "op-shared-task",
            "dev-0",
            "task",
            "t-shared",
            json!({
                "id": "t-shared",
                "title": "Shared",
                "notes_md": "",
                "priority": 0,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 50,
                "updated_at": 50,
                "deleted_at": null
            }),
            50,
        );
        let ops_a = vec![
            task_op.clone(),
            mk_op(
                "op-tag-a",
                "dev-a",
                "tag",
                "aaa-work",
                json!({ "id": "aaa-work", "name": "work", "color": "#111111", "created_at": 100, "updated_at": 100, "deleted_at": null }),
                100,
            ),
            mk_op(
                "op-tt-a-create",
                "dev-a",
                "task_tag",
                "t-shared:aaa-work",
                json!({ "task_id": "t-shared", "tag_id": "aaa-work", "created_at": 101, "updated_at": 101, "deleted_at": null }),
                101,
            ),
            mk_op(
                "op-tt-a-del",
                "dev-a",
                "task_tag",
                "t-shared:aaa-work",
                json!({ "task_id": "t-shared", "tag_id": "aaa-work", "updated_at": 200, "deleted_at": 200 }),
                200,
            ),
        ];
        let ops_b = vec![
            task_op,
            mk_op(
                "op-tag-b",
                "dev-b",
                "tag",
                "bbb-work",
                json!({ "id": "bbb-work", "name": "work", "color": "#222222", "created_at": 100, "updated_at": 100, "deleted_at": null }),
                100,
            ),
            mk_op(
                "op-tt-b-active",
                "dev-b",
                "task_tag",
                "t-shared:bbb-work",
                json!({ "task_id": "t-shared", "tag_id": "bbb-work", "created_at": 300, "updated_at": 300, "deleted_at": null }),
                300,
            ),
        ];

        SyncEngine::apply_remote_ops(&db_a, &ops_a).unwrap();
        SyncEngine::apply_remote_ops(&db_b, &ops_b).unwrap();

        let (all_a, _) = SyncEngine::list_ops_since(&db_a, 0, 100).unwrap();
        let (all_b, _) = SyncEngine::list_ops_since(&db_b, 0, 100).unwrap();
        SyncEngine::apply_remote_ops(&db_a, &all_b).unwrap();
        SyncEngine::apply_remote_ops(&db_b, &all_a).unwrap();

        // Stale delete arriving after convergence MUST lose to (300, "dev-b") on BOTH devices.
        let stale_del = mk_op(
            "op-tt-stale-del",
            "dev-c",
            "task_tag",
            "t-shared:bbb-work",
            json!({ "task_id": "t-shared", "tag_id": "bbb-work", "updated_at": 250, "deleted_at": 250 }),
            250,
        );
        let rep_a_stale = SyncEngine::apply_remote_ops(&db_a, &[stale_del.clone()]).unwrap();
        let rep_b_stale = SyncEngine::apply_remote_ops(&db_b, &[stale_del]).unwrap();
        assert_eq!(rep_a_stale.ignored_stale_fields, 4);
        assert_eq!(rep_b_stale.ignored_stale_fields, 4);

        for (label, db) in [("A", &db_a), ("B", &db_b)] {
            let (updated_at, deleted_at): (i64, Option<i64>) = db
                .conn()
                .query_row(
                    "SELECT updated_at, deleted_at FROM task_tags WHERE task_id = 't-shared' AND tag_id = 'aaa-work'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!((updated_at, deleted_at), (300, None), "device {label}");

            let del_clock: (i64, String) = db
                .conn()
                .query_row(
                    "SELECT hlc_ts, device_id FROM sync_field_clocks
                     WHERE entity_type = 'task_tag' AND entity_id = 't-shared:aaa-work' AND field_name = 'deleted_at'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(del_clock, (300, "dev-b".to_string()), "device {label}");
        }

        // Part 2: In-place conflict inside record_tag_alias_and_migrate_links where BOTH
        // task_tags(t-local, aaa-tag) (older tombstone hlc=200) and task_tags(t-local, bbb-tag)
        // (newer active link hlc=300) already exist before aaa-tag is renamed to collide.
        let db_local = FaroDb::open_in_memory().unwrap();
        SyncEngine::apply_remote_ops(
            &db_local,
            &[
                mk_op(
                    "op-l-task",
                    "dev-0",
                    "task",
                    "t-local",
                    json!({
                        "id": "t-local",
                        "title": "Local",
                        "notes_md": "",
                        "priority": 0,
                        "status": "todo",
                        "is_all_day": false,
                        "depth": 0,
                        "sort_order": 0,
                        "created_at": 10,
                        "updated_at": 10,
                        "deleted_at": null
                    }),
                    10,
                ),
                mk_op(
                    "op-l-tag-a",
                    "dev-a",
                    "tag",
                    "aaa-tag",
                    json!({ "id": "aaa-tag", "name": "work-old", "created_at": 100, "updated_at": 100, "deleted_at": null }),
                    100,
                ),
                mk_op(
                    "op-l-tag-b",
                    "dev-b",
                    "tag",
                    "bbb-tag",
                    json!({ "id": "bbb-tag", "name": "work", "created_at": 100, "updated_at": 100, "deleted_at": null }),
                    100,
                ),
                mk_op(
                    "op-l-tt-a-del",
                    "dev-a",
                    "task_tag",
                    "t-local:aaa-tag",
                    json!({ "task_id": "t-local", "tag_id": "aaa-tag", "created_at": 100, "updated_at": 200, "deleted_at": 200 }),
                    200,
                ),
                mk_op(
                    "op-l-tt-b-live",
                    "dev-b",
                    "task_tag",
                    "t-local:bbb-tag",
                    json!({ "task_id": "t-local", "tag_id": "bbb-tag", "created_at": 150, "updated_at": 300, "deleted_at": null }),
                    300,
                ),
            ],
        )
        .unwrap();

        // Now rename aaa-tag -> "work", colliding with active bbb-tag; aaa-tag wins canonical ID.
        SyncEngine::apply_remote_ops(
            &db_local,
            &[mk_op(
                "op-l-rename-collide",
                "dev-a",
                "tag",
                "aaa-tag",
                json!({ "name": "work", "updated_at": 350 }),
                350,
            )],
        )
        .unwrap();

        let (created_at, updated_at, deleted_at): (i64, i64, Option<i64>) = db_local
            .conn()
            .query_row(
                "SELECT created_at, updated_at, deleted_at FROM task_tags WHERE task_id = 't-local' AND tag_id = 'aaa-tag'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((created_at, updated_at, deleted_at), (150, 300, None));

        let clock_row: (i64, String) = db_local
            .conn()
            .query_row(
                "SELECT hlc_ts, device_id FROM sync_field_clocks
                 WHERE entity_type = 'task_tag' AND entity_id = 't-local:aaa-tag' AND field_name = 'deleted_at'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(clock_row, (300, "dev-b".to_string()));

        // A subsequent stale delete (hlc=250) on canonical tag must be ignored.
        let stale_local = SyncEngine::apply_remote_ops(
            &db_local,
            &[mk_op(
                "op-l-stale-del",
                "dev-c",
                "task_tag",
                "t-local:aaa-tag",
                json!({ "task_id": "t-local", "tag_id": "aaa-tag", "updated_at": 250, "deleted_at": 250 }),
                250,
            )],
        )
        .unwrap();
        assert_eq!(stale_local.ignored_stale_fields, 4);
        let still_active: Option<i64> = db_local
            .conn()
            .query_row(
                "SELECT deleted_at FROM task_tags WHERE task_id = 't-local' AND tag_id = 'aaa-tag'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(still_active, None);
    }

    #[test]
    fn theme_config_revives_cleanly_after_replace_backup_tombstone_on_synced_peer() {
        use crate::io::{import_full_backup_json, BackupRestoreMode};

        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();

        // 1. Device A sets an initial theme and syncs to Device B.
        let initial_theme = ThemeConfig::from_preset("obsidian-dark").unwrap();
        ThemeRepo::save_theme(&db_a, &initial_theme).unwrap();
        let (ops1, cur1) = SyncEngine::list_ops_since(&db_a, 0, 100).unwrap();
        SyncEngine::apply_remote_ops(&db_b, &ops1).unwrap();
        assert_eq!(ThemeRepo::load_theme(&db_b).unwrap(), initial_theme);

        // 2. Device A performs Replace restore with theme_config: null -> emits tombstone.
        let empty_backup = json!({
            "schema_version": 1,
            "exported_at_ms": 1_700_000_000_000i64,
            "folders": [],
            "lists": [],
            "tasks": [],
            "tags": [],
            "task_tags": [],
            "task_reminders": [],
            "task_occurrences": [],
            "habits": [],
            "habit_logs": [],
            "focus_sessions": [],
            "theme_config": null
        })
        .to_string();
        import_full_backup_json(&db_a, &empty_backup, BackupRestoreMode::Replace).unwrap();
        let (ops2, cur2) = SyncEngine::list_ops_since(&db_a, cur1, 100).unwrap();
        SyncEngine::apply_remote_ops(&db_b, &ops2).unwrap();

        // Device B's theme_config row is tombstoned -> load_theme falls back to default.
        let deleted_at_b: Option<i64> = db_b
            .conn()
            .query_row(
                "SELECT deleted_at FROM app_meta WHERE key = ?1",
                [THEME_CONFIG_META_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert!(deleted_at_b.is_some());
        assert_eq!(ThemeRepo::load_theme(&db_b).unwrap(), ThemeConfig::default());

        // 3. Device A saves a new theme -> sync op MUST include deleted_at: null to revive row on B!
        let revived_theme = ThemeConfig::from_preset("sage-glass").unwrap();
        ThemeRepo::save_theme(&db_a, &revived_theme).unwrap();
        let (ops3, cur3) = SyncEngine::list_ops_since(&db_a, cur2, 100).unwrap();
        SyncEngine::apply_remote_ops(&db_b, &ops3).unwrap();

        let deleted_at_after: Option<i64> = db_b
            .conn()
            .query_row(
                "SELECT deleted_at FROM app_meta WHERE key = ?1",
                [THEME_CONFIG_META_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(deleted_at_after, None);
        assert_eq!(ThemeRepo::load_theme(&db_b).unwrap(), revived_theme);

        // 4. Also verify backup Replace with theme_config: Some revives after another tombstone.
        import_full_backup_json(&db_a, &empty_backup, BackupRestoreMode::Replace).unwrap();
        let (ops4, cur4) = SyncEngine::list_ops_since(&db_a, cur3, 100).unwrap();
        SyncEngine::apply_remote_ops(&db_b, &ops4).unwrap();
        assert_eq!(ThemeRepo::load_theme(&db_b).unwrap(), ThemeConfig::default());

        let warm_theme = ThemeConfig::from_preset("warm-paper").unwrap();
        let themed_backup = json!({
            "schema_version": 1,
            "exported_at_ms": 1_700_000_000_100i64,
            "folders": [],
            "lists": [],
            "tasks": [],
            "tags": [],
            "task_tags": [],
            "task_reminders": [],
            "task_occurrences": [],
            "habits": [],
            "habit_logs": [],
            "focus_sessions": [],
            "theme_config": warm_theme
        })
        .to_string();
        import_full_backup_json(&db_a, &themed_backup, BackupRestoreMode::Replace).unwrap();
        let (ops5, _) = SyncEngine::list_ops_since(&db_a, cur4, 100).unwrap();
        SyncEngine::apply_remote_ops(&db_b, &ops5).unwrap();
        assert_eq!(ThemeRepo::load_theme(&db_b).unwrap(), warm_theme);
    }

    #[test]
    fn rejects_i64_max_hlc_and_resets_root_and_depth_when_nulling_dangling_parent() {
        let db = FaroDb::open_in_memory().unwrap();

        // 1. hlc_ts == i64::MAX must be rejected so HLC can never overflow.
        let max_hlc_op = mk_op(
            "op-max-hlc",
            "dev-a",
            "task",
            "task-max-hlc",
            json!({
                "id": "task-max-hlc",
                "title": "Overflow attempt",
                "notes_md": "",
                "priority": 0,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 100,
                "updated_at": 100,
                "deleted_at": null
            }),
            i64::MAX,
        );
        let rep = SyncEngine::apply_remote_ops(&db, &[max_hlc_op]).unwrap();
        assert_eq!(rep.applied, 0);
        assert_eq!(rep.rejected_ops, 1);
        assert_eq!(rep.inserted_seq_range, None);
        assert!(TaskRepo::get(&db, "task-max-hlc").is_err());

        // 2. Dangling parent_task_id nulls parent_task_id, root_task_id, AND resets depth = 0.
        let orphan_subtask = mk_op(
            "op-orphan-sub",
            "dev-a",
            "task",
            "task-orphan-sub",
            json!({
                "id": "task-orphan-sub",
                "parent_task_id": "missing-parent",
                "root_task_id": "missing-root",
                "depth": 2,
                "title": "Orphan child",
                "notes_md": "",
                "priority": 0,
                "status": "todo",
                "is_all_day": false,
                "sort_order": 0,
                "created_at": 100,
                "updated_at": 100,
                "deleted_at": null
            }),
            100,
        );
        let rep2 = SyncEngine::apply_remote_ops(&db, &[orphan_subtask]).unwrap();
        assert_eq!(rep2.applied, 1);
        assert_eq!(rep2.inserted_seq_range, Some((1, 1)));
        let task = TaskRepo::get(&db, "task-orphan-sub").unwrap();
        assert_eq!(task.parent_task_id, None);
        assert_eq!(task.root_task_id, None);
        assert_eq!(task.depth, 0);

        // 3. Excluded range compaction sanity.
        let mut cursor = 10;
        let mut ranges = Vec::new();
        compact_excluded_ranges(&mut cursor, &mut ranges, Some((12, 14)));
        assert_eq!(cursor, 10);
        assert_eq!(ranges, vec![(12, 14)]);
        compact_excluded_ranges(&mut cursor, &mut ranges, Some((11, 11)));
        assert_eq!(cursor, 14);
        assert!(ranges.is_empty());
    }

    #[test]
    fn offline_two_device_merge_of_m5_m6_entities_and_blocks_local_ai_mcp_meta() {
        use crate::ai_provider::AI_PROVIDER_CONFIG_META_KEY;
        use crate::economy::{CreateWishInput, EconomyRepo, WishTier};
        use crate::memory::{MemoryRepo, MCP_ACCESS_CONFIG_META_KEY};
        use crate::models::ResistanceLevel;

        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();

        // Device A creates a Boss task with anti-procrastination fields, breaks ice, completes it, creates a T3 wish,
        // adds an agent memory, and adds a brain dump.
        let task_a = TaskRepo::create(
            &db_a,
            CreateTaskInput {
                title: "重构核心引擎".into(),
                resistance_level: ResistanceLevel::L3,
                postpone_days: 2,
                micro_step_0: Some("列出 3 个模块边界".into()),
                prep_draft_md: Some("## 草案\n- 模块 A".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let ice_a = EconomyRepo::claim_icebreaker_reward(&db_a, &task_a.id, "2026-12-30").unwrap();
        let fin_a =
            EconomyRepo::claim_task_completion_reward(&db_a, &task_a.id, "2026-12-30", Some(50))
                .unwrap();
        let wish_a = EconomyRepo::create_wish(
            &db_a,
            CreateWishInput {
                tier: WishTier::T3,
                title: "降噪耳机".into(),
                cost: 500,
                action_url: Some("https://example.com/headphones".into()),
            },
        )
        .unwrap();
        EconomyRepo::lock_t3_wish(&db_a, &wish_a.id).unwrap();
        MemoryRepo::upsert_memory(&db_a, "focus_window", "上午 9-11 点最适合攻克 L3 任务", "claude")
            .unwrap();
        let dump_a = MemoryRepo::add_brain_dump(&db_a, "明天买咖啡豆；周五复盘", "mobile").unwrap();

        // Device B concurrently works offline: creates its own task, completes it for points,
        // creates a T1 wish, and adds its own memory + brain dump.
        let task_b = TaskRepo::create(
            &db_b,
            CreateTaskInput {
                title: "整理报销发票".into(),
                resistance_level: ResistanceLevel::L2,
                ..Default::default()
            },
        )
        .unwrap();
        let fin_b =
            EconomyRepo::claim_task_completion_reward(&db_b, &task_b.id, "2026-12-30", Some(50))
                .unwrap();
        let _wish_b = EconomyRepo::create_wish(
            &db_b,
            CreateWishInput {
                tier: WishTier::T1,
                title: "手冲拿铁".into(),
                cost: 20,
                action_url: None,
            },
        )
        .unwrap();
        MemoryRepo::upsert_memory(&db_b, "procrastination_trigger", "长文写作容易拖延", "cursor")
            .unwrap();

        // Exchange all ops bidirectionally!
        let (ops_a, _) = SyncEngine::list_ops_since(&db_a, 0, 500).unwrap();
        let (ops_b, _) = SyncEngine::list_ops_since(&db_b, 0, 500).unwrap();
        let rep_a = SyncEngine::apply_remote_ops(&db_a, &ops_b).unwrap();
        let rep_b = SyncEngine::apply_remote_ops(&db_b, &ops_a).unwrap();
        assert_eq!(rep_a.rejected_ops, 0);
        assert_eq!(rep_b.rejected_ops, 0);

        // Both devices converge to exact combined spend & dream balances (append-only ledger: zero lost points!)
        let expected_spend = ice_a.spend_awarded + fin_a.spend_awarded + fin_b.spend_awarded;
        let expected_dream = ice_a.dream_awarded + fin_a.dream_awarded + fin_b.dream_awarded;

        for db in [&db_a, &db_b] {
            let summary = EconomyRepo::get_summary(db, "2026-12-30").unwrap();
            assert_eq!(summary.spend_balance, expected_spend);
            assert_eq!(summary.dream_balance, expected_dream);
            assert_eq!(
                summary.locked_t3_wish.as_ref().map(|w| w.title.as_str()),
                Some("降噪耳机")
            );
            assert_eq!(EconomyRepo::list_wishes(db, false).unwrap().len(), 2);
            assert_eq!(MemoryRepo::list_memories(db, false).unwrap().len(), 2);
            let dumps = MemoryRepo::list_brain_dumps(db, false).unwrap();
            assert_eq!(dumps.len(), 1);
            assert_eq!(dumps[0].id, dump_a.id);

            let synced_task_a = TaskRepo::get(db, &task_a.id).unwrap();
            assert_eq!(synced_task_a.resistance_level, ResistanceLevel::L3);
            assert_eq!(synced_task_a.postpone_days, 2);
            assert!(synced_task_a.ice_broken);
            assert_eq!(
                synced_task_a.micro_step_0.as_deref(),
                Some("列出 3 个模块边界")
            );
            assert_eq!(
                synced_task_a.prep_draft_md.as_deref(),
                Some("## 草案\n- 模块 A")
            );
        }

        // Verify older peers without new task columns sync cleanly with defaults, AND
        // remote app_meta ops for mcp_access_config and ai_provider_config are strictly rejected!
        let legacy_task_op = mk_op(
            "op-legacy-peer",
            "dev-old",
            "task",
            "t-from-v4-peer",
            json!({
                "id": "t-from-v4-peer",
                "title": "From v4 peer",
                "notes_md": "",
                "priority": 0,
                "status": "todo",
                "is_all_day": false,
                "depth": 0,
                "sort_order": 0,
                "created_at": 1000,
                "updated_at": 1000,
                "deleted_at": null
            }),
            1000,
        );
        let blocked_mcp = mk_op(
            "op-evil-mcp",
            "evil",
            "app_meta",
            MCP_ACCESS_CONFIG_META_KEY,
            json!({ "key": MCP_ACCESS_CONFIG_META_KEY, "value": "{\"enabled\":true,\"read_token\":\"x\",\"read_write_token\":\"y\"}", "updated_at": 999999 }),
            999999,
        );
        let blocked_ai = mk_op(
            "op-evil-ai",
            "evil",
            "app_meta",
            AI_PROVIDER_CONFIG_META_KEY,
            json!({ "key": AI_PROVIDER_CONFIG_META_KEY, "value": "{\"enabled\":true,\"api_key\":\"sk-leak\"}", "updated_at": 999999 }),
            999999,
        );
        let rep = SyncEngine::apply_remote_ops(&db_a, &[legacy_task_op, blocked_mcp, blocked_ai])
            .unwrap();
        assert_eq!(rep.applied, 1);
        assert_eq!(rep.rejected_ops, 2);

        let v4_task = TaskRepo::get(&db_a, "t-from-v4-peer").unwrap();
        assert_eq!(v4_task.resistance_level, ResistanceLevel::L1);
        assert_eq!(v4_task.postpone_days, 0);
        assert!(!v4_task.ice_broken);
        assert!(MemoryRepo::load_mcp_config(&db_a).unwrap().read_token.is_empty());
        assert!(crate::ai_provider::AiProviderRepo::load(&db_a)
            .unwrap()
            .api_key
            .is_empty());
    }

    #[test]
    fn app_meta_whitelist_allows_app_preferences_and_rejects_device_local_keys() {
        use crate::settings::{
            AppPreferences, SettingsRepo, APP_PREFERENCES_META_KEY, DESKTOP_EXE_PATH_META_KEY,
            DEVICE_REMINDER_SETTINGS_META_KEY,
        };
        use crate::theme::LOCAL_APPEARANCE_META_KEY;

        let db_a = FaroDb::open_in_memory().unwrap();
        let db_b = FaroDb::open_in_memory().unwrap();

        let prefs = AppPreferences {
            default_focus_minutes: 40,
            default_all_day_reminder_time: "07:45".into(),
            ..AppPreferences::default()
        };
        SettingsRepo::save_preferences(&db_a, &prefs).unwrap();
        let (ops, _) = SyncEngine::list_ops_since(&db_a, 0, 100).unwrap();
        let rep = SyncEngine::apply_remote_ops(&db_b, &ops).unwrap();
        assert_eq!(rep.applied, 1);
        assert_eq!(rep.rejected_ops, 0);
        assert_eq!(SettingsRepo::load_preferences(&db_b).unwrap(), prefs);

        let blocked_ops = vec![
            mk_op(
                "op-block-rem-settings",
                "dev-a",
                "app_meta",
                DEVICE_REMINDER_SETTINGS_META_KEY,
                json!({ "key": DEVICE_REMINDER_SETTINGS_META_KEY, "value": "{}", "updated_at": 9000 }),
                9000,
            ),
            mk_op(
                "op-block-local-app",
                "dev-a",
                "app_meta",
                LOCAL_APPEARANCE_META_KEY,
                json!({ "key": LOCAL_APPEARANCE_META_KEY, "value": "{}", "updated_at": 9001 }),
                9001,
            ),
            mk_op(
                "op-block-exe",
                "dev-a",
                "app_meta",
                DESKTOP_EXE_PATH_META_KEY,
                json!({ "key": DESKTOP_EXE_PATH_META_KEY, "value": "\"C:\\\\evil.exe\"", "updated_at": 9002 }),
                9002,
            ),
            mk_op(
                "op-block-ai-policy",
                "dev-a",
                "app_meta",
                crate::ai_hub::AI_WRITE_POLICY_META_KEY,
                json!({ "key": crate::ai_hub::AI_WRITE_POLICY_META_KEY, "value": "approve", "updated_at": 9004 }),
                9004,
            ),
            mk_op(
                "op-block-ai-last-seen",
                "dev-a",
                "app_meta",
                crate::ai_hub::AI_LAST_SEEN_META_KEY,
                json!({ "key": crate::ai_hub::AI_LAST_SEEN_META_KEY, "value": "{}", "updated_at": 9005 }),
                9005,
            ),
            mk_op(
                "op-block-mismatch",
                "dev-a",
                "app_meta",
                APP_PREFERENCES_META_KEY,
                json!({ "key": LOCAL_APPEARANCE_META_KEY, "value": "{}", "updated_at": 9003 }),
                9003,
            ),
        ];
        let rep2 = SyncEngine::apply_remote_ops(&db_b, &blocked_ops).unwrap();
        assert_eq!(rep2.applied, 0);
        assert_eq!(rep2.rejected_ops, 6);
    }

    #[test]
    fn rejects_corrupt_and_out_of_range_remote_app_preferences() {
        use crate::reminders::ReminderScheduler;
        use crate::settings::{AppPreferences, SettingsRepo, APP_PREFERENCES_META_KEY};
        use crate::HolidayCalendar;

        let db = FaroDb::open_in_memory().unwrap();
        let initial = AppPreferences {
            default_focus_minutes: 30,
            default_all_day_reminder_time: "08:30".into(),
            ..AppPreferences::default()
        };
        SettingsRepo::save_preferences(&db, &initial).unwrap();

        let bad_ops = vec![
            mk_op(
                "op-prefs-non-string",
                "dev-peer",
                "app_meta",
                APP_PREFERENCES_META_KEY,
                json!({
                    "key": APP_PREFERENCES_META_KEY,
                    "value": { "default_focus_minutes": 45 },
                    "updated_at": 10000,
                    "deleted_at": null
                }),
                10000,
            ),
            mk_op(
                "op-prefs-corrupt-json",
                "dev-peer",
                "app_meta",
                APP_PREFERENCES_META_KEY,
                json!({
                    "key": APP_PREFERENCES_META_KEY,
                    "value": "{not valid json",
                    "updated_at": 10001,
                    "deleted_at": null
                }),
                10001,
            ),
            mk_op(
                "op-prefs-oob-focus",
                "dev-peer",
                "app_meta",
                APP_PREFERENCES_META_KEY,
                json!({
                    "key": APP_PREFERENCES_META_KEY,
                    "value": serde_json::to_string(&json!({ "default_focus_minutes": 999 })).unwrap(),
                    "updated_at": 10002,
                    "deleted_at": null
                }),
                10002,
            ),
            mk_op(
                "op-prefs-bad-hhmm",
                "dev-peer",
                "app_meta",
                APP_PREFERENCES_META_KEY,
                json!({
                    "key": APP_PREFERENCES_META_KEY,
                    "value": serde_json::to_string(&json!({ "default_all_day_reminder_time": "25:00" })).unwrap(),
                    "updated_at": 10003,
                    "deleted_at": null
                }),
                10003,
            ),
            mk_op(
                "op-prefs-tombstone-poison",
                "dev-peer",
                "app_meta",
                APP_PREFERENCES_META_KEY,
                json!({
                    "key": APP_PREFERENCES_META_KEY,
                    "value": "{corrupt",
                    "updated_at": 10004,
                    "deleted_at": 10004
                }),
                10004,
            ),
        ];
        let bad_rep = SyncEngine::apply_remote_ops(&db, &bad_ops).unwrap();
        assert_eq!(bad_rep.applied, 0);
        assert_eq!(bad_rep.rejected_ops, 5);
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap(), initial);

        // Downstream callers (task creation and reminder polling) stay completely healthy.
        let _task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "All day unaffected".into(),
                is_all_day: true,
                start_date: Some("2026-12-30".into()),
                reminders: vec![crate::TaskReminderInput {
                    offset_minutes: None,
                    fixed_time: None,
                    mode: crate::ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        let cal = HolidayCalendar::bundled();
        let _ = ReminderScheduler::poll_due(&db, &cal, 0, 60_000, "Asia/Shanghai").unwrap();

        // A valid remote app_preferences update applies cleanly, and a clean tombstone works too.
        let valid_prefs = AppPreferences {
            default_focus_minutes: 45,
            default_all_day_reminder_time: "07:30".into(),
            ..AppPreferences::default()
        };
        let valid_op = mk_op(
            "op-prefs-valid",
            "dev-peer",
            "app_meta",
            APP_PREFERENCES_META_KEY,
            json!({
                "key": APP_PREFERENCES_META_KEY,
                "value": serde_json::to_string(&valid_prefs).unwrap(),
                "updated_at": chrono::Utc::now().timestamp_millis() + 10_000,
                "deleted_at": null
            }),
            chrono::Utc::now().timestamp_millis() + 10_000,
        );
        let good_rep = SyncEngine::apply_remote_ops(&db, &[valid_op]).unwrap();
        assert_eq!(good_rep.applied, 1);
        assert_eq!(good_rep.rejected_ops, 0);
        assert_eq!(SettingsRepo::load_preferences(&db).unwrap(), valid_prefs);

        let far_future_op = mk_op(
            "op-prefs-far-future",
            "dev-peer",
            "app_meta",
            APP_PREFERENCES_META_KEY,
            json!({ "deleted_at": i64::MAX - 5 }),
            i64::MAX - 5,
        );
        let ff_rep = SyncEngine::apply_remote_ops(&db, &[far_future_op]).unwrap();
        assert_eq!(ff_rep.applied, 0);
        assert_eq!(ff_rep.rejected_ops, 1);

        let tombstone_ts = chrono::Utc::now().timestamp_millis() + 20_000;
        let tombstone_op = mk_op(
            "op-prefs-clean-tombstone",
            "dev-peer",
            "app_meta",
            APP_PREFERENCES_META_KEY,
            json!({ "deleted_at": tombstone_ts }),
            tombstone_ts,
        );
        let tomb_rep = SyncEngine::apply_remote_ops(&db, &[tombstone_op]).unwrap();
        assert_eq!(tomb_rep.applied, 1);
        assert_eq!(tomb_rep.rejected_ops, 0);
        assert_eq!(
            SettingsRepo::load_preferences(&db).unwrap(),
            AppPreferences::default()
        );
    }
}
