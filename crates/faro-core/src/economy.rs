use chrono::{Local, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::models::{deserialize_double_option, Priority, ResistanceLevel, Task, TaskStatus};
use crate::recurrence::parse_date_strict;
use crate::repo::TaskRepo;
use crate::settings::{AppPreferences, APP_PREFERENCES_META_KEY};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WishTier {
    T1,
    T2,
    T3,
}

impl WishTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::T1 => "t1",
            Self::T2 => "t2",
            Self::T3 => "t3",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "t1" => Ok(Self::T1),
            "t2" => Ok(Self::T2),
            "t3" => Ok(Self::T3),
            _ => Err(FaroError::Validation(format!("invalid wish tier: {value}"))),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WishStatus {
    #[default]
    Active,
    LockedT3,
    Redeemed,
    Archived,
}

impl WishStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::LockedT3 => "locked_t3",
            Self::Redeemed => "redeemed",
            Self::Archived => "archived",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "active" => Ok(Self::Active),
            "locked_t3" => Ok(Self::LockedT3),
            "redeemed" => Ok(Self::Redeemed),
            "archived" => Ok(Self::Archived),
            _ => Err(FaroError::Validation(format!(
                "invalid wish status: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wish {
    pub id: String,
    pub tier: WishTier,
    pub title: String,
    pub cost: i64,
    pub status: WishStatus,
    pub action_url: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWishInput {
    pub tier: WishTier,
    pub title: String,
    pub cost: i64,
    #[serde(default)]
    pub action_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateWishInput {
    #[serde(default)]
    pub tier: Option<WishTier>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cost: Option<i64>,
    #[serde(default)]
    pub status: Option<WishStatus>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub action_url: Option<Option<String>>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LootRarity {
    #[default]
    Common,
    Rare,
    Epic,
}

impl LootRarity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Rare => "rare",
            Self::Epic => "epic",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "common" => Ok(Self::Common),
            "rare" => Ok(Self::Rare),
            "epic" => Ok(Self::Epic),
            _ => Err(FaroError::Validation(format!(
                "invalid loot rarity: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub id: String,
    pub task_id: Option<String>,
    pub wish_id: Option<String>,
    pub kind: String,
    pub rarity: LootRarity,
    pub spend_delta: i64,
    pub dream_delta: i64,
    pub pending_hold: i64,
    pub note: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomySummary {
    pub spend_balance: i64,
    pub dream_balance: i64,
    pub pending_hold_balance: i64,
    pub wip_open_count: i64,
    pub wip_overloaded: bool,
    pub today_combo_count: i64,
    pub today_l1_quick_count: i64,
    pub locked_t3_wish: Option<Wish>,
    pub t3_progress_pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LootDropResult {
    pub entry: LedgerEntry,
    pub released_entry: Option<LedgerEntry>,
    pub rarity: LootRarity,
    pub spend_awarded: i64,
    pub dream_awarded: i64,
    pub held_in_bag: i64,
    pub released_from_bag: i64,
    pub combo_count: i64,
    pub wip_overloaded: bool,
    #[serde(default)]
    pub is_late: bool,
    #[serde(default)]
    pub penalty_applied: bool,
    pub summary: EconomySummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub base_points: i64,
    pub difficulty_base: i64,
    pub priority_pct: i64,
    pub time_bonus: i64,
    pub used_explicit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskFailureResult {
    pub entry: LedgerEntry,
    pub penalty_applied: i64,
    pub penalty_enabled: bool,
    pub occurrence_key: Option<String>,
    pub summary: EconomySummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WishRedeemResult {
    pub wish: Wish,
    pub entry: LedgerEntry,
    pub summary: EconomySummary,
}

pub struct EconomyRepo;

impl EconomyRepo {
    pub fn get_summary(db: &FaroDb, today_date: &str) -> Result<EconomySummary> {
        parse_date_strict("today_date", today_date)?;
        let conn = db.conn();
        compute_summary_with_conn(&conn, today_date)
    }

    pub fn list_wishes(db: &FaroDb, include_archived: bool) -> Result<Vec<Wish>> {
        let conn = db.conn();
        let sql = if include_archived {
            "SELECT id, tier, title, cost, status, action_url, created_at, updated_at, deleted_at
             FROM wishes
             WHERE deleted_at IS NULL
             ORDER BY tier ASC, created_at ASC, id ASC"
        } else {
            "SELECT id, tier, title, cost, status, action_url, created_at, updated_at, deleted_at
             FROM wishes
             WHERE deleted_at IS NULL AND status != 'archived'
             ORDER BY tier ASC, created_at ASC, id ASC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map([], map_wish_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().collect()
    }

    pub fn create_wish(db: &FaroDb, input: CreateWishInput) -> Result<Wish> {
        Self::create_wish_and_maybe_lock(db, input, false)
    }

    pub(crate) fn create_wish_and_maybe_lock(
        db: &FaroDb,
        input: CreateWishInput,
        lock_t3: bool,
    ) -> Result<Wish> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(FaroError::Validation("wish title cannot be empty".into()));
        }
        if input.cost <= 0 {
            return Err(FaroError::Validation(
                "wish cost must be greater than 0".into(),
            ));
        }
        if lock_t3 && input.tier != WishTier::T3 {
            return Err(FaroError::Validation(
                "only t3 wishes can be locked as dream goal".into(),
            ));
        }
        let action_url = input
            .action_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let now = Utc::now().timestamp_millis();
        let id = Uuid::now_v7().to_string();
        let device_id = db.device_id().to_string();
        let mut next_hlc_val = db.peek_next_hlc();
        let mut last_used_hlc: Option<i64> = None;
        let mut alloc_hlc = || {
            let h = next_hlc_val;
            next_hlc_val += 1;
            last_used_hlc = Some(h);
            h
        };

        let wish = db.with_immediate_tx(|tx| {
            let hlc = alloc_hlc();
            tx.execute(
                "INSERT INTO wishes (
                    id, tier, title, cost, status, action_url, created_at, updated_at, deleted_at
                ) VALUES (?1, ?2, ?3, ?4, 'active', ?5, ?6, ?6, NULL)",
                params![id, input.tier.as_str(), title, input.cost, action_url, now],
            )?;
            let patch = json!({
                "id": id,
                "tier": input.tier.as_str(),
                "title": title,
                "cost": input.cost,
                "status": WishStatus::Active.as_str(),
                "action_url": action_url,
                "created_at": now,
                "updated_at": now,
                "deleted_at": Value::Null,
            })
            .to_string();
            FaroDb::record_sync_op(tx, &device_id, hlc, "wish", &id, &patch)?;
            let wish = Wish {
                id: id.clone(),
                tier: input.tier,
                title: title.to_string(),
                cost: input.cost,
                status: WishStatus::Active,
                action_url: action_url.clone(),
                created_at: now,
                updated_at: now,
                deleted_at: None,
            };
            if lock_t3 {
                Self::lock_t3_wish_in_tx(tx, &device_id, &mut alloc_hlc, &id, now)
            } else {
                Ok(wish)
            }
        })?;
        if let Some(last) = last_used_hlc {
            db.commit_hlc(last);
        }
        Ok(wish)
    }

    pub fn update_wish(db: &FaroDb, id: &str, input: UpdateWishInput) -> Result<Wish> {
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let mut wish = fetch_wish_row(tx, id)?;
            if wish.deleted_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot update deleted wish {id}"
                )));
            }
            let mut patch = Map::new();

            if let Some(tier) = input.tier {
                wish.tier = tier;
                patch.insert("tier".into(), json!(tier.as_str()));
            }
            if let Some(title) = input.title {
                let trimmed = title.trim();
                if trimmed.is_empty() {
                    return Err(FaroError::Validation("wish title cannot be empty".into()));
                }
                wish.title = trimmed.to_string();
                patch.insert("title".into(), json!(trimmed));
            }
            if let Some(cost) = input.cost {
                if cost <= 0 {
                    return Err(FaroError::Validation(
                        "wish cost must be greater than 0".into(),
                    ));
                }
                wish.cost = cost;
                patch.insert("cost".into(), json!(cost));
            }
            if let Some(status) = input.status {
                if status == WishStatus::LockedT3 && wish.tier != WishTier::T3 {
                    return Err(FaroError::Validation(
                        "only t3 wishes can use locked_t3 status".into(),
                    ));
                }
                wish.status = status;
                patch.insert("status".into(), json!(status.as_str()));
            }
            if let Some(action_url) = input.action_url {
                let cleaned = action_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                wish.action_url = cleaned.clone();
                patch.insert("action_url".into(), json!(cleaned));
            }

            if !patch.is_empty() {
                let hlc = db.next_hlc();
                wish.updated_at = now;
                patch.insert("updated_at".into(), json!(now));
                tx.execute(
                    "UPDATE wishes
                     SET tier = ?1, title = ?2, cost = ?3, status = ?4, action_url = ?5, updated_at = ?6
                     WHERE id = ?7",
                    params![
                        wish.tier.as_str(),
                        wish.title,
                        wish.cost,
                        wish.status.as_str(),
                        wish.action_url,
                        now,
                        id,
                    ],
                )?;
                FaroDb::record_sync_op(
                    tx,
                    &device_id,
                    hlc,
                    "wish",
                    id,
                    &Value::Object(patch).to_string(),
                )?;
            }

            Ok(wish)
        })
    }

    pub fn delete_wish(db: &FaroDb, id: &str) -> Result<()> {
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let wish = fetch_wish_row(tx, id)?;
            if wish.deleted_at.is_some() {
                return Ok(());
            }
            let hlc = db.next_hlc();
            tx.execute(
                "UPDATE wishes SET deleted_at = ?1, updated_at = ?2 WHERE id = ?3",
                params![hlc, now, id],
            )?;
            let patch = json!({
                "deleted_at": hlc,
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, &device_id, hlc, "wish", id, &patch)?;
            Ok(())
        })
    }

    pub fn lock_t3_wish(db: &FaroDb, wish_id: &str) -> Result<Wish> {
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
        let wish = db.with_immediate_tx(|tx| {
            Self::lock_t3_wish_in_tx(tx, &device_id, &mut alloc_hlc, wish_id, now)
        })?;
        if let Some(last) = last_used_hlc {
            db.commit_hlc(last);
        }
        Ok(wish)
    }

    fn lock_t3_wish_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        alloc_hlc: &mut impl FnMut() -> i64,
        wish_id: &str,
        now: i64,
    ) -> Result<Wish> {
        let mut target = fetch_wish_row(tx, wish_id)?;
        if target.deleted_at.is_some() {
            return Err(FaroError::Validation(format!(
                "cannot lock deleted wish {wish_id}"
            )));
        }
        if target.tier != WishTier::T3 {
            return Err(FaroError::Validation(
                "only t3 wishes can be locked as dream goal".into(),
            ));
        }
        if matches!(target.status, WishStatus::Redeemed | WishStatus::Archived) {
            return Err(FaroError::Validation(format!(
                "cannot lock wish in status '{}'",
                target.status.as_str()
            )));
        }

        let hlc = alloc_hlc();
        let prev_locked_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM wishes
                 WHERE status = 'locked_t3' AND deleted_at IS NULL AND id != ?1",
            )?;
            let rows = stmt
                .query_map([wish_id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };

        for prev_id in prev_locked_ids {
            tx.execute(
                "UPDATE wishes SET status = 'active', updated_at = ?1 WHERE id = ?2",
                params![now, prev_id],
            )?;
            let patch = json!({
                "status": WishStatus::Active.as_str(),
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, device_id, hlc, "wish", &prev_id, &patch)?;
        }

        if target.status != WishStatus::LockedT3 {
            target.status = WishStatus::LockedT3;
            target.updated_at = now;
            tx.execute(
                "UPDATE wishes SET status = 'locked_t3', updated_at = ?1 WHERE id = ?2",
                params![now, wish_id],
            )?;
            let patch = json!({
                "status": WishStatus::LockedT3.as_str(),
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, device_id, hlc, "wish", wish_id, &patch)?;
        }

        Ok(target)
    }

    pub fn redeem_wish(db: &FaroDb, wish_id: &str) -> Result<WishRedeemResult> {
        let now = Utc::now().timestamp_millis();
        let today_utc = Local::now().format("%Y-%m-%d").to_string();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let mut wish = fetch_wish_row(tx, wish_id)?;
            if wish.deleted_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot redeem deleted wish {wish_id}"
                )));
            }
            if !matches!(wish.status, WishStatus::Active | WishStatus::LockedT3) {
                return Err(FaroError::Validation(format!(
                    "wish {wish_id} is already '{}'",
                    wish.status.as_str()
                )));
            }

            let (spend_balance, dream_balance, _) = query_ledger_balances(tx)?;
            let (spend_delta, dream_delta, rarity) = match wish.tier {
                WishTier::T3 => {
                    if dream_balance < wish.cost {
                        return Err(FaroError::Validation(format!(
                            "insufficient dream balance: have {dream_balance}, need {}",
                            wish.cost
                        )));
                    }
                    // Subtract dream_delta ONLY on T3 redemption so spending T1/T2 never touches T3 progress,
                    // while redeeming T3 cleanly advances progress toward the next T3 dream.
                    (0, -wish.cost, LootRarity::Epic)
                }
                WishTier::T1 | WishTier::T2 => {
                    if spend_balance < wish.cost {
                        return Err(FaroError::Validation(format!(
                            "insufficient spend balance: have {spend_balance}, need {}",
                            wish.cost
                        )));
                    }
                    (-wish.cost, 0, LootRarity::Common)
                }
            };

            let hlc = db.next_hlc();
            wish.status = WishStatus::Redeemed;
            wish.updated_at = now;
            tx.execute(
                "UPDATE wishes SET status = 'redeemed', updated_at = ?1 WHERE id = ?2",
                params![now, wish.id],
            )?;
            let wish_patch = json!({
                "status": WishStatus::Redeemed.as_str(),
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, &device_id, hlc, "wish", &wish.id, &wish_patch)?;

            let note = format!("兑现心愿：{}", wish.title);
            let entry = insert_ledger_entry_in_tx(
                tx,
                &device_id,
                || db.next_hlc(),
                None,
                Some(&wish.id),
                "wish_redeem",
                rarity,
                spend_delta,
                dream_delta,
                0,
                Some(&note),
                now,
            )?;

            let summary = compute_summary_with_conn(tx, &today_utc)?;
            Ok(WishRedeemResult {
                wish,
                entry,
                summary,
            })
        })
    }

    pub fn list_ledger(db: &FaroDb, limit: usize) -> Result<Vec<LedgerEntry>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let conn = db.conn();
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = conn.prepare(
            "SELECT id, task_id, wish_id, kind, rarity, spend_delta, dream_delta,
                    pending_hold, note, created_at, updated_at, deleted_at
             FROM reward_ledger
             WHERE deleted_at IS NULL
             ORDER BY created_at DESC, rowid DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit_i64], map_ledger_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().collect()
    }

    pub fn claim_icebreaker_reward(
        db: &FaroDb,
        task_id: &str,
        today_date: &str,
    ) -> Result<LootDropResult> {
        parse_date_strict("today_date", today_date)?;
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let task = TaskRepo::get_with_conn(tx, task_id)?;
            if task.deleted_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot break ice on deleted task {task_id}"
                )));
            }
            if task.status != TaskStatus::Todo {
                return Err(FaroError::Validation(format!(
                    "cannot break ice on non-todo task {task_id}"
                )));
            }
            if task.ice_broken {
                return Err(FaroError::Validation(format!(
                    "icebreaker reward already claimed for task {task_id}"
                )));
            }

            let existing_wip = count_open_wip(tx)?;
            let wip_overloaded_on_start = existing_wip >= 3;

            let focus_min = query_task_focus_minutes(tx, task_id)?;
            let eff_min = focus_min.max(task.estimated_minutes.unwrap_or(0));
            let base = compute_task_score(task.priority, task.resistance_level, eff_min, task.reward_points).base_points;
            let bounty_mult = overdue_bounty_multiplier(task.postpone_days);
            let base_with_bounty = ((base as f64) * bounty_mult).round();
            let total_ice = (base_with_bounty * 0.30).round().max(1.0) as i64;

            let (immediate_spend, held_in_bag) = if wip_overloaded_on_start {
                // Split 30% start reward into 15% immediate + 15% pending_hold (loot bag)
                // without losing a single rounding point.
                let imm = (total_ice + 1) / 2;
                let held = total_ice - imm;
                (imm, held)
            } else {
                (total_ice, 0)
            };
            let dream_awarded = ((immediate_spend as f64) * 0.30).round() as i64;

            // 1. Mark task ice_broken = 1 & emit task sync_op
            let task_hlc = db.next_hlc();
            tx.execute(
                "UPDATE tasks SET ice_broken = 1, ice_broken_at = ?1, updated_at = ?1 WHERE id = ?2",
                params![now, task_id],
            )?;
            let task_patch = json!({
                "ice_broken": true,
                "ice_broken_at": now,
                "updated_at": now,
            })
            .to_string();
            FaroDb::record_sync_op(tx, &device_id, task_hlc, "task", task_id, &task_patch)?;

            // 2. Append reward_ledger entry & emit sync_op
            let note = if held_in_bag > 0 {
                format!("[day={today_date}] 5分钟破冰起步奖（WIP>3，{held_in_bag}分暂存战利品袋）")
            } else {
                format!("[day={today_date}] 5分钟破冰起步奖")
            };
            let entry = insert_ledger_entry_in_tx(
                tx,
                &device_id,
                || db.next_hlc(),
                Some(task_id),
                None,
                "ice_start",
                LootRarity::Common,
                immediate_spend,
                dream_awarded,
                held_in_bag,
                Some(&note),
                now,
            )?;

            let summary = compute_summary_with_conn(tx, today_date)?;
            Ok(LootDropResult {
                entry,
                released_entry: None,
                rarity: LootRarity::Common,
                spend_awarded: immediate_spend,
                dream_awarded,
                held_in_bag,
                released_from_bag: 0,
                combo_count: summary.today_combo_count,
                wip_overloaded: summary.wip_overloaded,
                is_late: false,
                penalty_applied: false,
                summary,
            })
        })
    }

    pub fn claim_task_completion_reward(
        db: &FaroDb,
        task_id: &str,
        today_date: &str,
        roll_override: Option<u8>,
    ) -> Result<LootDropResult> {
        parse_date_strict("today_date", today_date)?;
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();

        db.with_immediate_tx(|tx| {
            let mut task = TaskRepo::get_with_conn(tx, task_id)?;
            if task.deleted_at.is_some() {
                return Err(FaroError::Validation(format!(
                    "cannot claim completion reward for deleted task {task_id}"
                )));
            }

            let already_claimed: i64 = tx.query_row(
                "SELECT COUNT(*) FROM reward_ledger
                 WHERE task_id = ?1 AND kind = 'task_finish' AND deleted_at IS NULL",
                [task_id],
                |r| r.get(0),
            )?;
            if already_claimed > 0 {
                return Err(FaroError::Validation(format!(
                    "completion reward already claimed for task {task_id}"
                )));
            }

            if task.recurrence_rule_json.is_none() && task.status == TaskStatus::Todo {
                task = TaskRepo::complete_in_tx(tx, &device_id, || db.next_hlc(), task_id)?;
            }

            let focus_min = query_task_focus_minutes(tx, task_id)?;
            let eff_min = focus_min.max(task.estimated_minutes.unwrap_or(0));
            let score = compute_task_score(task.priority, task.resistance_level, eff_min, task.reward_points);
            let base = score.base_points;
            let bounty_mult = overdue_bounty_multiplier(task.postpone_days);
            let penalty_on = is_penalty_enabled_in_tx(tx);
            let is_late = is_task_late(&task, now);
            let penalty_applied = penalty_on && is_late;

            let prev_today_finishes = count_today_finishes(tx, today_date)?;
            let combo_count = prev_today_finishes + 1;
            let combo_mult = match combo_count {
                0 | 1 => 1.00,
                2 => 1.10,
                _ => 1.20,
            };

            let is_l1_quick = task.resistance_level == ResistanceLevel::L1 && focus_min < 25;
            let prev_l1_quick = count_today_l1_quick(tx, today_date)?;
            let l1_ordinal = if is_l1_quick { prev_l1_quick + 1 } else { 0 };
            let l1_decay_mult = if !is_l1_quick || l1_ordinal <= 5 {
                1.00
            } else if l1_ordinal == 6 {
                0.70
            } else {
                0.50
            };

            let portion_mult = if task.ice_broken { 0.70 } else { 1.00 };

            let roll = roll_override.unwrap_or_else(random_roll_0_99) % 100;
            let is_high_resistance =
                matches!(task.resistance_level, ResistanceLevel::L2 | ResistanceLevel::L3);
            let rarity = if roll < 8 && is_high_resistance {
                LootRarity::Epic
            } else if (8..30).contains(&roll) && (is_high_resistance || combo_count >= 2) {
                LootRarity::Rare
            } else {
                LootRarity::Common
            };

            let rarity_mult = match rarity {
                LootRarity::Common => 1.00,
                LootRarity::Rare => 1.30,
                LootRarity::Epic => 1.80,
            };

            let raw_spend = ((base as f64)
                * bounty_mult
                * combo_mult
                * l1_decay_mult
                * portion_mult
                * rarity_mult)
                .round()
                .max(1.0) as i64;
            let spend_awarded = if penalty_applied {
                raw_spend / 2
            } else {
                raw_spend
            };

            let base_dream = ((spend_awarded as f64) * 0.30).round() as i64;
            let dream_awarded = if rarity == LootRarity::Epic {
                base_dream.saturating_mul(2)
            } else {
                base_dream
            };

            let day_tag = if is_l1_quick {
                format!("[day={today_date}|l1_quick]")
            } else {
                format!("[day={today_date}]")
            };
            if penalty_applied && task.recurrence_rule_json.is_none() {
                tx.execute("UPDATE tasks SET completion_outcome = 'late', updated_at = ?1 WHERE id = ?2", params![now, task_id])?;
            }
            let late_tag = if penalty_applied { "（拖延完成 · 奖励减半）" } else { "" };
            let note = format!("{day_tag} 完工结算：{}{} ", task.title, late_tag).trim_end().to_string();

            let entry = insert_ledger_entry_in_tx(
                tx,
                &device_id,
                || db.next_hlc(),
                Some(task_id),
                None,
                "task_finish",
                rarity,
                spend_awarded,
                dream_awarded,
                0,
                Some(&note),
                now,
            )?;

            let released_entry = release_loot_bag_if_eligible_in_tx(
                tx,
                &device_id,
                || db.next_hlc(),
                Some(task_id),
                Some(today_date),
            )?;
            let released_from_bag = released_entry
                .as_ref()
                .map(|e| e.spend_delta)
                .unwrap_or(0);

            let summary = compute_summary_with_conn(tx, today_date)?;
            Ok(LootDropResult {
                entry,
                released_entry,
                rarity,
                spend_awarded,
                dream_awarded,
                held_in_bag: 0,
                released_from_bag,
                combo_count,
                wip_overloaded: summary.wip_overloaded,
                is_late,
                penalty_applied,
                summary,
            })
        })
    }

    pub fn record_task_failure(
        db: &FaroDb,
        task_id: &str,
        today_date: &str,
        occurrence_key: Option<&str>,
    ) -> Result<TaskFailureResult> {
        parse_date_strict("today_date", today_date)?;
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();
        let occ = occurrence_key.map(str::trim).filter(|k| !k.is_empty());
        db.with_immediate_tx(|tx| {
            let task = TaskRepo::get_with_conn(tx, task_id)?;
            if task.deleted_at.is_some() {
                return Err(FaroError::Validation(format!("cannot fail deleted task {task_id}")));
            }
            let occ_tag = occ.map(|k| format!("[occ={k}]")).unwrap_or_default();
            let (f_cnt, r_cnt) = count_fail_entries(tx, task_id, occ)?;
            if f_cnt > r_cnt {
                return Err(FaroError::Validation(format!("task {task_id} is already marked failed")));
            }
            mark_failed_row_in_tx(tx, task_id, occ, now)?;
            let penalty_enabled = is_penalty_enabled_in_tx(tx);
            let focus_min = query_task_focus_minutes(tx, task_id)?;
            let eff_min = focus_min.max(task.estimated_minutes.unwrap_or(0));
            let score = compute_task_score(task.priority, task.resistance_level, eff_min, task.reward_points);
            let (spend_balance, _, _) = query_ledger_balances(tx)?;
            let raw_penalty = (score.base_points / 2).clamp(1, 100);
            let penalty_applied = if penalty_enabled { raw_penalty.min(spend_balance.max(0)) } else { 0 };
            let note = if penalty_enabled {
                format!("[day={today_date}]{occ_tag} 未完成/失败扣分：{}（应扣 {raw_penalty}，实扣 {penalty_applied}）", task.title)
            } else {
                format!("[day={today_date}]{occ_tag} 未完成/失败（惩罚开关已关闭）：{}", task.title)
            };
            let entry = insert_ledger_entry_in_tx(
                tx, &device_id, || db.next_hlc(), Some(task_id), None, "task_fail",
                LootRarity::Common, -penalty_applied, 0, 0, Some(&note), now,
            )?;
            let summary = compute_summary_with_conn(tx, today_date)?;
            Ok(TaskFailureResult {
                entry, penalty_applied, penalty_enabled,
                occurrence_key: occ.map(str::to_string), summary,
            })
        })
    }

    pub fn reverse_task_failure(
        db: &FaroDb, task_id: &str, today_date: &str, occurrence_key: Option<&str>,
    ) -> Result<Option<LedgerEntry>> {
        parse_date_strict("today_date", today_date)?;
        let now = Utc::now().timestamp_millis();
        let device_id = db.device_id().to_string();
        let occ = occurrence_key.map(str::trim).filter(|k| !k.is_empty());
        db.with_immediate_tx(|tx| {
            let occ_tag = occ.map(|k| format!("[occ={k}]")).unwrap_or_default();
            let net = sum_fail_ledger_delta(tx, task_id, occ)?;
            if net == 0 { return Ok(None); }
            clear_failed_row_in_tx(tx, task_id, occ, now)?;
            let note = format!("[day={today_date}]{occ_tag} 撤销失败冲正");
            let entry = insert_ledger_entry_in_tx(
                tx, &device_id, || db.next_hlc(), Some(task_id), None, "task_fail_reversal",
                LootRarity::Common, -net, 0, 0, Some(&note), now,
            )?;
            Ok(Some(entry))
        })
    }
}

pub(crate) fn release_loot_bag_if_eligible_in_tx(
    tx: &Transaction<'_>,
    device_id: &str,
    mut alloc_hlc: impl FnMut() -> i64,
    trigger_task_id: Option<&str>,
    today_date: Option<&str>,
) -> Result<Option<LedgerEntry>> {
    let wip_open = count_open_wip(tx)?;
    if wip_open > 3 {
        return Ok(None);
    }
    let (_, _, pending_hold) = query_ledger_balances(tx)?;
    if pending_hold <= 0 {
        return Ok(None);
    }
    let now = Utc::now().timestamp_millis();
    let dream_mirror = ((pending_hold as f64) * 0.30).round() as i64;
    let note = match today_date {
        Some(day) => format!("[day={day}] WIP 解除，战利品袋全额释放"),
        None => "WIP 解除，战利品袋全额释放".to_string(),
    };
    let entry = insert_ledger_entry_in_tx(
        tx,
        device_id,
        &mut alloc_hlc,
        trigger_task_id,
        None,
        "loot_release",
        LootRarity::Common,
        pending_hold,
        dream_mirror,
        -pending_hold,
        Some(&note),
        now,
    )?;
    Ok(Some(entry))
}

#[allow(clippy::too_many_arguments)]
fn insert_ledger_entry_in_tx(
    tx: &Transaction<'_>,
    device_id: &str,
    alloc_hlc: impl FnOnce() -> i64,
    task_id: Option<&str>,
    wish_id: Option<&str>,
    kind: &str,
    rarity: LootRarity,
    spend_delta: i64,
    dream_delta: i64,
    pending_hold: i64,
    note: Option<&str>,
    now: i64,
) -> Result<LedgerEntry> {
    let id = Uuid::now_v7().to_string();
    let hlc = alloc_hlc();
    tx.execute(
        "INSERT INTO reward_ledger (
            id, task_id, wish_id, kind, rarity, spend_delta, dream_delta,
            pending_hold, note, created_at, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, NULL)",
        params![
            id,
            task_id,
            wish_id,
            kind,
            rarity.as_str(),
            spend_delta,
            dream_delta,
            pending_hold,
            note,
            now,
        ],
    )?;
    let patch = json!({
        "id": id,
        "task_id": task_id,
        "wish_id": wish_id,
        "kind": kind,
        "rarity": rarity.as_str(),
        "spend_delta": spend_delta,
        "dream_delta": dream_delta,
        "pending_hold": pending_hold,
        "note": note,
        "created_at": now,
        "updated_at": now,
        "deleted_at": Value::Null,
    })
    .to_string();
    FaroDb::record_sync_op(tx, device_id, hlc, "reward_ledger", &id, &patch)?;

    Ok(LedgerEntry {
        id,
        task_id: task_id.map(str::to_string),
        wish_id: wish_id.map(str::to_string),
        kind: kind.to_string(),
        rarity,
        spend_delta,
        dream_delta,
        pending_hold,
        note: note.map(str::to_string),
        created_at: now,
        updated_at: now,
        deleted_at: None,
    })
}

#[allow(dead_code)]
fn base_points(level: ResistanceLevel, focus_minutes: i64) -> i64 {
    match level {
        ResistanceLevel::L1 => {
            if focus_minutes >= 50 {
                30
            } else if focus_minutes >= 25 {
                20
            } else {
                10
            }
        }
        ResistanceLevel::L2 => {
            if focus_minutes >= 50 {
                55
            } else if focus_minutes >= 25 {
                40
            } else {
                25
            }
        }
        ResistanceLevel::L3 => {
            if focus_minutes >= 50 {
                80
            } else if focus_minutes >= 25 {
                65
            } else {
                50
            }
        }
    }
}

/// Transparent, bounded scoring formula:
/// - Explicit `reward_points` (when set) clamped to 1..=500
/// - Otherwise: round(difficulty_base * priority_mult) + time_bonus, clamped to 5..=200
pub fn compute_task_score(
    priority: Priority,
    level: ResistanceLevel,
    minutes: i64,
    explicit_reward_points: Option<i64>,
) -> ScoreBreakdown {
    if let Some(p) = explicit_reward_points {
        let clamped = p.clamp(1, 500);
        return ScoreBreakdown {
            base_points: clamped,
            difficulty_base: clamped,
            priority_pct: 100,
            time_bonus: 0,
            used_explicit: true,
        };
    }
    let difficulty_base = match level {
        ResistanceLevel::L1 => 10,
        ResistanceLevel::L2 => 20,
        ResistanceLevel::L3 => 35,
    };
    let priority_pct = match priority {
        Priority::None | Priority::Low => 100,
        Priority::Medium => 125,
        Priority::High => 150,
    };
    let clamped_min = minutes.clamp(0, 480);
    let time_bonus = (clamped_min / 15).clamp(0, 12) * 3;
    let raw = ((difficulty_base * priority_pct) + 50) / 100 + time_bonus;
    ScoreBreakdown {
        base_points: raw.clamp(5, 200),
        difficulty_base,
        priority_pct,
        time_bonus,
        used_explicit: false,
    }
}

pub fn is_task_late(task: &Task, completed_at_ms: i64) -> bool {
    let deadline_ms = task.end_at.or_else(|| {
        let date_str = task.end_date.as_deref().or(task.start_date.as_deref())?;
        let d = parse_date_strict("deadline", date_str).ok()?;
        let eod = NaiveTime::from_hms_opt(23, 59, 59)?;
        let naive = d.and_time(eod);
        let tz: Tz = task
            .timezone
            .as_deref()
            .and_then(|s| s.parse().ok())
            .unwrap_or(chrono_tz::Asia::Shanghai);
        tz.from_local_datetime(&naive)
            .single()
            .or_else(|| tz.from_local_datetime(&naive).earliest())
            .map(|dt| dt.timestamp_millis())
    });
    match deadline_ms {
        Some(dl) => completed_at_ms > dl,
        None => false,
    }
}

/// Procrastination bounty removed so delaying tasks never inflates rewards.
fn overdue_bounty_multiplier(_postpone_days: i64) -> f64 {
    1.0
}

fn is_penalty_enabled_in_tx(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
        [APP_PREFERENCES_META_KEY],
        |r| r.get::<_, String>(0),
    )
    .optional().ok().flatten()
    .and_then(|raw| serde_json::from_str::<AppPreferences>(&raw).ok())
    .map(|p| p.penalty_enabled)
    .unwrap_or(true)
}

fn mark_failed_row_in_tx(tx: &Transaction<'_>, task_id: &str, occ: Option<&str>, now: i64) -> Result<()> {
    if let Some(occ_key) = occ {
        tx.execute(
            "INSERT INTO task_occurrences (task_id, occurrence_key, status, completed_at, failed_at, completion_outcome, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, 'skipped', NULL, ?3, 'failed', ?3, ?3, NULL)
             ON CONFLICT(task_id, occurrence_key) DO UPDATE SET
               status='skipped', completed_at=NULL, failed_at=excluded.failed_at,
               completion_outcome='failed', updated_at=excluded.updated_at, deleted_at=NULL",
            params![task_id, occ_key, now],
        )?;
    } else {
        tx.execute(
            "UPDATE tasks SET status='done', completed_at=NULL, failed_at=?1, completion_outcome='failed', updated_at=?1 WHERE id=?2",
            params![now, task_id],
        )?;
    }
    Ok(())
}

fn clear_failed_row_in_tx(tx: &Transaction<'_>, task_id: &str, occ: Option<&str>, now: i64) -> Result<()> {
    if let Some(occ_key) = occ {
        tx.execute(
            "UPDATE task_occurrences SET status='todo', failed_at=NULL, completion_outcome=NULL, updated_at=?1 WHERE task_id=?2 AND occurrence_key=?3",
            params![now, task_id, occ_key],
        )?;
    } else {
        tx.execute(
            "UPDATE tasks SET status='todo', failed_at=NULL, completion_outcome=NULL, updated_at=?1 WHERE id=?2",
            params![now, task_id],
        )?;
    }
    Ok(())
}

fn count_fail_entries(conn: &Connection, task_id: &str, occ: Option<&str>) -> Result<(i64, i64)> {
    let (f, r) = if let Some(k) = occ {
        let pat = format!("%[occ={k}]%");
        (
            conn.query_row("SELECT COUNT(*) FROM reward_ledger WHERE task_id=?1 AND kind='task_fail' AND deleted_at IS NULL AND COALESCE(note,'') LIKE ?2", params![task_id, pat], |x| x.get(0))?,
            conn.query_row("SELECT COUNT(*) FROM reward_ledger WHERE task_id=?1 AND kind='task_fail_reversal' AND deleted_at IS NULL AND COALESCE(note,'') LIKE ?2", params![task_id, pat], |x| x.get(0))?,
        )
    } else {
        (
            conn.query_row("SELECT COUNT(*) FROM reward_ledger WHERE task_id=?1 AND kind='task_fail' AND deleted_at IS NULL AND COALESCE(note,'') NOT LIKE '%[occ=%'", [task_id], |x| x.get(0))?,
            conn.query_row("SELECT COUNT(*) FROM reward_ledger WHERE task_id=?1 AND kind='task_fail_reversal' AND deleted_at IS NULL AND COALESCE(note,'') NOT LIKE '%[occ=%'", [task_id], |x| x.get(0))?,
        )
    };
    Ok((f, r))
}

fn sum_fail_ledger_delta(conn: &Connection, task_id: &str, occ: Option<&str>) -> Result<i64> {
    let sum: i64 = if let Some(k) = occ {
        let pat = format!("%[occ={k}]%");
        conn.query_row(
            "SELECT COALESCE(SUM(spend_delta), 0) FROM reward_ledger
             WHERE task_id=?1 AND kind IN ('task_fail','task_fail_reversal') AND deleted_at IS NULL AND COALESCE(note,'') LIKE ?2",
            params![task_id, pat], |x| x.get(0),
        )?
    } else {
        conn.query_row(
            "SELECT COALESCE(SUM(spend_delta), 0) FROM reward_ledger
             WHERE task_id=?1 AND kind IN ('task_fail','task_fail_reversal') AND deleted_at IS NULL AND COALESCE(note,'') NOT LIKE '%[occ=%'",
            [task_id], |x| x.get(0),
        )?
    };
    Ok(sum)
}

fn random_roll_0_99() -> u8 {
    let mut buf = [0u8; 1];
    if getrandom::fill(&mut buf).is_ok() {
        buf[0] % 100
    } else {
        (Utc::now().timestamp_subsec_nanos() % 100) as u8
    }
}

fn query_task_focus_minutes(conn: &Connection, task_id: &str) -> Result<i64> {
    let total_sec: i64 = conn.query_row(
        "SELECT COALESCE(SUM(duration_sec), 0)
         FROM focus_sessions
         WHERE task_id = ?1 AND deleted_at IS NULL AND ended_at IS NOT NULL",
        [task_id],
        |r| r.get(0),
    )?;
    Ok(total_sec / 60)
}

pub(crate) fn count_open_wip(conn: &Connection) -> Result<i64> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM tasks
         WHERE ice_broken = 1
           AND status = 'todo'
           AND deleted_at IS NULL
           AND COALESCE(waiting_reason, '') NOT LIKE '冷宫%'",
        [],
        |r| r.get(0),
    )?;
    Ok(count)
}

fn query_ledger_balances(conn: &Connection) -> Result<(i64, i64, i64)> {
    let row = conn.query_row(
        "SELECT COALESCE(SUM(spend_delta), 0),
                COALESCE(SUM(dream_delta), 0),
                COALESCE(SUM(pending_hold), 0)
         FROM reward_ledger
         WHERE deleted_at IS NULL",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(row)
}

fn count_today_finishes(conn: &Connection, today_date: &str) -> Result<i64> {
    let pattern = format!("[day={today_date}%");
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM reward_ledger
         WHERE kind = 'task_finish' AND deleted_at IS NULL AND note LIKE ?1",
        [pattern],
        |r| r.get(0),
    )?;
    Ok(count)
}

fn count_today_l1_quick(conn: &Connection, today_date: &str) -> Result<i64> {
    let pattern = format!("[day={today_date}|l1_quick]%");
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM reward_ledger
         WHERE kind = 'task_finish' AND deleted_at IS NULL AND note LIKE ?1",
        [pattern],
        |r| r.get(0),
    )?;
    Ok(count)
}

fn compute_summary_with_conn(conn: &Connection, today_date: &str) -> Result<EconomySummary> {
    let (spend_balance, dream_balance, pending_hold_balance) = query_ledger_balances(conn)?;
    let wip_open_count = count_open_wip(conn)?;
    let today_combo_count = count_today_finishes(conn, today_date)?;
    let today_l1_quick_count = count_today_l1_quick(conn, today_date)?;

    let locked_t3_wish = conn
        .query_row(
            "SELECT id, tier, title, cost, status, action_url, created_at, updated_at, deleted_at
             FROM wishes
             WHERE tier = 't3' AND status = 'locked_t3' AND deleted_at IS NULL
             ORDER BY updated_at DESC, id ASC
             LIMIT 1",
            [],
            map_wish_row,
        )
        .optional()?
        .transpose()?;

    let t3_progress_pct = match &locked_t3_wish {
        Some(w) if w.cost > 0 => ((dream_balance.max(0).saturating_mul(100)) / w.cost).min(100) as u8,
        _ => 0,
    };

    Ok(EconomySummary {
        spend_balance,
        dream_balance,
        pending_hold_balance,
        wip_open_count,
        wip_overloaded: wip_open_count > 3,
        today_combo_count,
        today_l1_quick_count,
        locked_t3_wish,
        t3_progress_pct,
    })
}

fn fetch_wish_row(conn: &Connection, id: &str) -> Result<Wish> {
    let row = conn
        .query_row(
            "SELECT id, tier, title, cost, status, action_url, created_at, updated_at, deleted_at
             FROM wishes
             WHERE id = ?1",
            [id],
            map_wish_row,
        )
        .optional()?;
    match row {
        Some(res) => res,
        None => Err(FaroError::NotFound(format!("wish {id}"))),
    }
}

fn map_wish_row(row: &Row<'_>) -> rusqlite::Result<Result<Wish>> {
    let tier_raw: String = row.get(1)?;
    let status_raw: String = row.get(4)?;
    let res = (|| -> Result<Wish> {
        Ok(Wish {
            id: row.get(0)?,
            tier: WishTier::parse(&tier_raw)?,
            title: row.get(2)?,
            cost: row.get(3)?,
            status: WishStatus::parse(&status_raw)?,
            action_url: row.get(5)?,
            created_at: row.get(6)?,
            updated_at: row.get(7)?,
            deleted_at: row.get(8)?,
        })
    })();
    Ok(res)
}

fn map_ledger_row(row: &Row<'_>) -> rusqlite::Result<Result<LedgerEntry>> {
    let rarity_raw: String = row.get(4)?;
    let res = (|| -> Result<LedgerEntry> {
        Ok(LedgerEntry {
            id: row.get(0)?,
            task_id: row.get(1)?,
            wish_id: row.get(2)?,
            kind: row.get(3)?,
            rarity: LootRarity::parse(&rarity_raw)?,
            spend_delta: row.get(5)?,
            dream_delta: row.get(6)?,
            pending_hold: row.get(7)?,
            note: row.get(8)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
            deleted_at: row.get(11)?,
        })
    })();
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CreateTaskInput, DiagnoseAction, FocusMode, FocusRepo};

    #[test]
    fn icebreaker_one_time_lock_30_70_split_overdue_bounty_and_focus_tiers() {
        let db = FaroDb::open_in_memory().unwrap();
        let day = "2026-12-30";

        // L3 Boss task postponed 4 days (capped at +45% bounty) with 30m focus -> base 65
        let boss = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "重构引擎".into(),
                resistance_level: ResistanceLevel::L3,
                postpone_days: 4,
                ..Default::default()
            },
        )
        .unwrap();
        let t0 = 1_735_516_800_000_i64;
        let sess = FocusRepo::start(&db, Some(&boss.id), "重构", FocusMode::Countdown, t0).unwrap();
        FocusRepo::finish(&db, &sess.id, t0 + 30 * 60 * 1000, 60, None).unwrap();

        // Base 65 * 1.45 = 94.25 -> 94; 30% = 28.2 -> 28; dream mirror = round(0.30 * 28) = 8
        let ice = EconomyRepo::claim_icebreaker_reward(&db, &boss.id, day).unwrap();
        assert_eq!(ice.spend_awarded, 12);
        assert_eq!(ice.dream_awarded, 4);
        assert_eq!(ice.held_in_bag, 0);
        assert!(TaskRepo::get(&db, &boss.id).unwrap().ice_broken);

        // One-time lock prevents claiming icebreaker twice
        assert!(matches!(
            EconomyRepo::claim_icebreaker_reward(&db, &boss.id, day),
            Err(FaroError::Validation(_))
        ));

        // Completion with Common roll (50): 65 * 1.45 * 1.0(combo#1) * 0.70(remainder) * 1.0(common) = 65.975 -> 66
        let fin = EconomyRepo::claim_task_completion_reward(&db, &boss.id, day, Some(50)).unwrap();
        assert_eq!(fin.rarity, LootRarity::Common);
        assert_eq!(fin.spend_awarded, 29);
        assert_eq!(fin.dream_awarded, 9);
        assert_eq!(fin.summary.spend_balance, 12 + 29);
        assert_eq!(fin.summary.dream_balance, 4 + 9);

        // Duplicate completion claim is rejected
        assert!(matches!(
            EconomyRepo::claim_task_completion_reward(&db, &boss.id, day, Some(50)),
            Err(FaroError::Validation(_))
        ));
    }

    #[test]
    fn wip_overload_holds_half_in_loot_bag_and_releases_on_finish_or_cold() {
        let db = FaroDb::open_in_memory().unwrap();
        let day = "2026-12-30";

        let mut ids = Vec::new();
        for i in 0..4 {
            let t = TaskRepo::create(
                &db,
                CreateTaskInput {
                    title: format!("Boss {i}"),
                    resistance_level: ResistanceLevel::L3,
                    ..Default::default()
                },
            )
            .unwrap();
            ids.push(t.id);
        }

        // First 3 icebreakers: full 30% of 50 = 15 each, 0 held
        for id in &ids[0..3] {
            let res = EconomyRepo::claim_icebreaker_reward(&db, id, day).unwrap();
            assert_eq!(res.spend_awarded, 11);
            assert_eq!(res.held_in_bag, 0);
            assert!(!res.wip_overloaded);
        }

        // 4th icebreaker: existing WIP == 3 -> splits 15 into 8 immediate + 7 held in loot bag!
        let fourth = EconomyRepo::claim_icebreaker_reward(&db, &ids[3], day).unwrap();
        assert_eq!(fourth.spend_awarded, 6);
        assert_eq!(fourth.held_in_bag, 5);
        assert!(fourth.wip_overloaded);
        assert_eq!(fourth.summary.wip_open_count, 4);
        assert_eq!(fourth.summary.pending_hold_balance, 5);

        // Completing 1 old task drops open WIP to 3 and auto-releases the entire loot bag (+7 spend, +2 dream)!
        let fin =
            EconomyRepo::claim_task_completion_reward(&db, &ids[0], day, Some(50)).unwrap();
        assert_eq!(fin.released_from_bag, 5);
        assert!(fin.released_entry.is_some());
        assert_eq!(fin.released_entry.as_ref().unwrap().kind, "loot_release");
        assert_eq!(fin.released_entry.as_ref().unwrap().dream_delta, 2); // round(0.30 * 7) = 2
        assert_eq!(fin.summary.pending_hold_balance, 0);
        assert_eq!(fin.summary.wip_open_count, 3);
        assert!(!fin.summary.wip_overloaded);

        // Re-trigger WIP overload (4th open pit), then relieve via DiagnoseAction::SendToCold -> also auto-releases!
        let t5 = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Boss 5".into(),
                resistance_level: ResistanceLevel::L3,
                ..Default::default()
            },
        )
        .unwrap();
        let fifth = EconomyRepo::claim_icebreaker_reward(&db, &t5.id, day).unwrap();
        assert_eq!(fifth.held_in_bag, 5);
        assert_eq!(fifth.summary.pending_hold_balance, 5);

        TaskRepo::diagnose(&db, &ids[1], DiagnoseAction::SendToCold, None).unwrap();
        let after_cold = EconomyRepo::get_summary(&db, day).unwrap();
        assert_eq!(after_cold.wip_open_count, 3);
        assert!(!after_cold.wip_overloaded);
        assert_eq!(after_cold.pending_hold_balance, 0);
    }

    #[test]
    fn combo_l1_soft_decay_and_rarity_rolls_behave_per_spec() {
        let db = FaroDb::open_in_memory().unwrap();
        let day = "2026-12-30";

        // Complete 7 quick L1 tasks (roll = 50 -> Common) to verify combo & soft decay floor (never 0)
        let mut awards = Vec::new();
        for i in 1..=7 {
            let t = TaskRepo::create(&db, CreateTaskInput::title(format!("Quick {i}"))).unwrap();
            let res = EconomyRepo::claim_task_completion_reward(&db, &t.id, day, Some(50)).unwrap();
            awards.push(res.spend_awarded);
        }
        // #1: 10 * 1.0 = 10
        // #2: 10 * 1.1 = 11
        // #3..#5: 10 * 1.2 = 12
        // #6: 10 * 1.2 * 0.70 = 8.4 -> 8
        // #7: 10 * 1.2 * 0.50 = 6.0 -> 6 (50% floor, never 0!)
        assert_eq!(awards, vec![10, 11, 12, 12, 12, 8, 6]);

        // L1 task with combo can trigger Rare (+30%) on roll=10, but never Epic on roll=2
        let t_l1_epic_try = TaskRepo::create(&db, CreateTaskInput::title("L1 roll 2")).unwrap();
        let r_l1_2 = EconomyRepo::claim_task_completion_reward(&db, &t_l1_epic_try.id, day, Some(2))
            .unwrap();
        assert_eq!(r_l1_2.rarity, LootRarity::Common);

        let t_l1_rare = TaskRepo::create(&db, CreateTaskInput::title("L1 roll 10")).unwrap();
        let r_l1_10 =
            EconomyRepo::claim_task_completion_reward(&db, &t_l1_rare.id, day, Some(10)).unwrap();
        assert_eq!(r_l1_10.rarity, LootRarity::Rare);

        // L2 task triggers Epic (+80% + 2x dream mirror) on roll=3!
        let t_l2_epic = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "L2 Epic".into(),
                resistance_level: ResistanceLevel::L2,
                ..Default::default()
            },
        )
        .unwrap();
        // 25 * 1.20(combo#3+) * 1.80(epic) = 54; dream = 2 * round(0.30 * 54) = 2 * 16 = 32
        let r_epic =
            EconomyRepo::claim_task_completion_reward(&db, &t_l2_epic.id, day, Some(3)).unwrap();
        assert_eq!(r_epic.rarity, LootRarity::Epic);
        assert_eq!(r_epic.spend_awarded, 43);
        assert_eq!(r_epic.dream_awarded, 26);
    }

    #[test]
    fn dual_track_wish_redemption_isolates_t1_t2_spend_from_t3_dream_progress() {
        let db = FaroDb::open_in_memory().unwrap();
        let day = "2026-12-30";

        let w_t1 = EconomyRepo::create_wish(
            &db,
            CreateWishInput {
                tier: WishTier::T1,
                title: "冰美式".into(),
                cost: 20,
                action_url: None,
            },
        )
        .unwrap();
        let w_t3 = EconomyRepo::create_wish(
            &db,
            CreateWishInput {
                tier: WishTier::T3,
                title: "机械键盘".into(),
                cost: 20,
                action_url: Some("https://example.com/kb".into()),
            },
        )
        .unwrap();
        let locked = EconomyRepo::lock_t3_wish(&db, &w_t3.id).unwrap();
        assert_eq!(locked.status, WishStatus::LockedT3);

        // Earn points via an L3 Epic task: 50 * 1.8 = 90 spend, 2 * round(0.30 * 90) = 54 dream!
        let boss = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "核心攻坚".into(),
                resistance_level: ResistanceLevel::L3,
                ..Default::default()
            },
        )
        .unwrap();
        let drop = EconomyRepo::claim_task_completion_reward(&db, &boss.id, day, Some(0)).unwrap();
        assert_eq!(drop.spend_awarded, 63);
        assert_eq!(drop.dream_awarded, 38);
        assert_eq!(drop.summary.t3_progress_pct, 100);

        // Redeem T1 wish (cost 20): spend drops 90 -> 70, dream stays untouched at 54!
        let r1 = EconomyRepo::redeem_wish(&db, &w_t1.id).unwrap();
        assert_eq!(r1.wish.status, WishStatus::Redeemed);
        assert_eq!(r1.summary.spend_balance, 43);
        assert_eq!(r1.summary.dream_balance, 38);

        // Redeem T3 wish (cost 40): dream drops 54 -> 14, spend stays untouched at 70!
        let r3 = EconomyRepo::redeem_wish(&db, &w_t3.id).unwrap();
        assert_eq!(r3.wish.status, WishStatus::Redeemed);
        assert_eq!(r3.summary.spend_balance, 43);
        assert_eq!(r3.summary.dream_balance, 18);

        // Cannot redeem same wish twice
        assert!(matches!(
            EconomyRepo::redeem_wish(&db, &w_t3.id),
            Err(FaroError::Validation(_))
        ));

        let ledger = EconomyRepo::list_ledger(&db, 10).unwrap();
        assert_eq!(ledger.len(), 3);
    }

    #[test]
    fn scoring_formula_clamps_edges_and_explicit_points() {
        assert_eq!(compute_task_score(Priority::None, ResistanceLevel::L1, 0, Some(0)).base_points, 1);
        assert_eq!(compute_task_score(Priority::High, ResistanceLevel::L3, 60, Some(-10)).base_points, 1);
        assert_eq!(compute_task_score(Priority::High, ResistanceLevel::L3, 60, Some(9999)).base_points, 500);
        assert_eq!(compute_task_score(Priority::Medium, ResistanceLevel::L2, 30, Some(42)).base_points, 42);
        let b = compute_task_score(Priority::High, ResistanceLevel::L3, 60, None);
        assert_eq!(b.base_points, 65); // round(35*1.5)=53 + 4*3=12
        assert!(!b.used_explicit);
        assert_eq!(compute_task_score(Priority::None, ResistanceLevel::L1, -99, None).time_bonus, 0);
        assert_eq!(compute_task_score(Priority::High, ResistanceLevel::L3, 99999, None).time_bonus, 36);
    }

    #[test]
    fn failure_penalty_floor_reversal_recurring_and_toggle() {
        let db = FaroDb::open_in_memory().unwrap();
        let day = "2026-12-30";
        let t_earn = TaskRepo::create(&db, CreateTaskInput { title: "Earn".into(), reward_points: Some(30), ..Default::default() }).unwrap();
        EconomyRepo::claim_task_completion_reward(&db, &t_earn.id, day, Some(50)).unwrap();
        assert_eq!(EconomyRepo::get_summary(&db, day).unwrap().spend_balance, 30);

        let t_fail = TaskRepo::create(&db, CreateTaskInput { title: "Fail".into(), reward_points: Some(40), ..Default::default() }).unwrap();
        let f1 = EconomyRepo::record_task_failure(&db, &t_fail.id, day, None).unwrap();
        assert_eq!(f1.penalty_applied, 20);
        assert_eq!(f1.summary.spend_balance, 10);
        assert!(EconomyRepo::record_task_failure(&db, &t_fail.id, day, None).is_err());

        EconomyRepo::reverse_task_failure(&db, &t_fail.id, day, None).unwrap().unwrap();
        assert_eq!(EconomyRepo::get_summary(&db, day).unwrap().spend_balance, 30);

        let t_rec = TaskRepo::create(&db, CreateTaskInput {
            title: "Daily".into(),
            recurrence_rule_json: Some(r#"{"type":"daily","interval":1}"#.into()),
            reward_points: Some(20), ..Default::default()
        }).unwrap();
        let fr = EconomyRepo::record_task_failure(&db, &t_rec.id, day, Some("2026-12-30")).unwrap();
        assert_eq!(fr.penalty_applied, 10);
        assert_eq!(TaskRepo::get(&db, &t_rec.id).unwrap().status, TaskStatus::Todo);

        let mut prefs = crate::settings::SettingsRepo::load_preferences(&db).unwrap();
        prefs.penalty_enabled = false;
        crate::settings::SettingsRepo::save_preferences(&db, &prefs).unwrap();
        let t_off = TaskRepo::create(&db, CreateTaskInput { title: "Off".into(), reward_points: Some(40), ..Default::default() }).unwrap();
        assert_eq!(EconomyRepo::record_task_failure(&db, &t_off.id, day, None).unwrap().penalty_applied, 0);
        assert_eq!(crate::models::DiagnoseAction::parse("swap_2min").unwrap(), crate::models::DiagnoseAction::SwapTwoMin);
    }
}
