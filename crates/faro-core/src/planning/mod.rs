pub mod batch;
pub mod conflicts;
pub mod free_slots;

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::db::FaroDb;
use crate::error::{FaroError, Result};
use crate::models::{TaskFilter, TaskStatus};
use crate::recurrence::{HolidayCalendar, OccurrenceStatus, ProjectedOccurrence, RecurrenceEngine};
use crate::repo::{FocusRepo, FocusSession, HabitRepo, HabitStatusItem, TaskRepo};
use crate::settings::{AppPreferences, DeviceReminderSettings};
use crate::theme::{LocalAppearanceConfig, ThemeConfig};

pub use batch::{BatchOp, BatchResult, BatchUndoEntry, UndoSummary};
pub use conflicts::ConflictInfo;
pub use free_slots::TimeSlot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarRangeData {
    pub scheduled_items: Vec<ProjectedOccurrence>,
    pub all_day_items: Vec<ProjectedOccurrence>,
    pub focus_sessions: Vec<FocusSession>,
    pub habit_strips: BTreeMap<String, Vec<HabitStatusItem>>,
}

pub struct PlanningEngine;

impl PlanningEngine {
    pub fn calendar_range(
        db: &FaroDb,
        from: NaiveDate,
        to: NaiveDate,
        tz: &str,
        cal: &HolidayCalendar,
    ) -> Result<CalendarRangeData> {
        if from > to {
            return Err(FaroError::Validation(format!(
                "calendar_range from ({from}) cannot be after to ({to})"
            )));
        }
        let zone = conflicts::parse_tz(tz)?;
        let from_ms = conflicts::day_bounds_ms(from, zone)?.0;
        let to_ms = conflicts::day_bounds_ms(to, zone)?.1;
        let padded_from = from.pred_opt().unwrap_or(from);
        let padded_to = to.succ_opt().unwrap_or(to);

        let conn = db.conn();
        let tasks = TaskRepo::list_with_conn(
            &conn,
            TaskFilter {
                include_done: true,
                include_deleted: false,
                timezone: Some(tz.to_string()),
                ..Default::default()
            },
        )?;

        let mut scheduled_items = Vec::new();
        let mut all_day_items = Vec::new();

        for task in &tasks {
            let is_recurring = task.recurrence_rule_json.is_some();
            if task.is_all_day || task.start_at.is_none() {
                let mut occs =
                    RecurrenceEngine::project_occurrences_with_conn(&conn, task, from, to, cal)?;
                if task.is_all_day
                    && !is_recurring
                    && occs.is_empty()
                    && !crate::recurrence::projector::has_stored_occurrence(&conn, &task.id)?
                {
                    if let (Some(sd_raw), Some(ed_raw)) =
                        (task.start_date.as_deref(), task.end_date.as_deref())
                    {
                        if let (Ok(sd), Ok(ed)) = (
                            NaiveDate::parse_from_str(sd_raw, "%Y-%m-%d"),
                            NaiveDate::parse_from_str(ed_raw, "%Y-%m-%d"),
                        ) {
                            if sd <= to && ed >= from {
                                let status = if task.status == TaskStatus::Done {
                                    OccurrenceStatus::Done
                                } else {
                                    OccurrenceStatus::Todo
                                };
                                occs.push(ProjectedOccurrence {
                                    task_id: task.id.clone(),
                                    occurrence_key: sd_raw.to_string(),
                                    start_date: sd,
                                    start_at: None,
                                    end_at: None,
                                    status,
                                    is_virtual: true,
                                });
                            }
                        }
                    }
                }
                for occ in &mut occs {
                    if !is_recurring
                        && task.status == TaskStatus::Done
                        && occ.status == OccurrenceStatus::Todo
                    {
                        occ.status = OccurrenceStatus::Done;
                    }
                }
                all_day_items.extend(occs);
            } else {
                let mut occs = RecurrenceEngine::project_occurrences_with_conn(
                    &conn,
                    task,
                    padded_from,
                    padded_to,
                    cal,
                )?;
                // Also handle non-recurring multi-day timed blocks anchored before padded_from.
                if occs.is_empty()
                    && !is_recurring
                    && !crate::recurrence::projector::has_stored_occurrence(&conn, &task.id)?
                {
                    if let (Some(s), Some(e)) = (task.start_at, task.end_at) {
                        if s < to_ms && e > from_ms {
                            let status = if task.status == TaskStatus::Done {
                                OccurrenceStatus::Done
                            } else {
                                OccurrenceStatus::Todo
                            };
                            let start_date = conflicts::ms_to_local_date(s, zone);
                            occs.push(ProjectedOccurrence {
                                task_id: task.id.clone(),
                                occurrence_key: start_date.format("%Y-%m-%d").to_string(),
                                start_date,
                                start_at: Some(s),
                                end_at: Some(e),
                                status,
                                is_virtual: true,
                            });
                        }
                    }
                }
                for mut occ in occs {
                    if !is_recurring
                        && task.status == TaskStatus::Done
                        && occ.status == OccurrenceStatus::Todo
                    {
                        occ.status = OccurrenceStatus::Done;
                    }
                    let overlaps_window = match (occ.start_at, occ.end_at) {
                        (Some(s), Some(e)) if e > s => s < to_ms && e > from_ms,
                        (Some(s), _) => s >= from_ms && s < to_ms,
                        (None, _) => occ.start_date >= from && occ.start_date <= to,
                    };
                    if overlaps_window {
                        scheduled_items.push(occ);
                    }
                }
            }
        }

        let sort_occ = |a: &ProjectedOccurrence, b: &ProjectedOccurrence| {
            a.start_date
                .cmp(&b.start_date)
                .then_with(|| {
                    a.start_at
                        .unwrap_or(i64::MAX)
                        .cmp(&b.start_at.unwrap_or(i64::MAX))
                })
                .then_with(|| a.task_id.cmp(&b.task_id))
                .then_with(|| a.occurrence_key.cmp(&b.occurrence_key))
        };
        scheduled_items.sort_by(sort_occ);
        all_day_items.sort_by(sort_occ);

        let focus_sessions = FocusRepo::list_range_with_conn(&conn, from_ms, to_ms)?;

        let mut habit_strips = BTreeMap::new();
        let mut cursor = from;
        while cursor <= to {
            let key = cursor.format("%Y-%m-%d").to_string();
            let statuses = HabitRepo::status_for_date_with_conn(&conn, &key)?;
            habit_strips.insert(key, statuses);
            cursor += Duration::days(1);
        }

        Ok(CalendarRangeData {
            scheduled_items,
            all_day_items,
            focus_sessions,
            habit_strips,
        })
    }

    pub fn find_free_slots(
        db: &FaroDb,
        from: NaiveDate,
        to: NaiveDate,
        work_start_hhmm: &str,
        work_end_hhmm: &str,
        min_minutes: u32,
        tz: &str,
        cal: &HolidayCalendar,
    ) -> Result<Vec<TimeSlot>> {
        free_slots::find_free_slots(db, from, to, work_start_hhmm, work_end_hhmm, min_minutes, tz, cal)
    }

    pub fn detect_conflicts(
        db: &FaroDb,
        start_at: i64,
        end_at: i64,
        exclude_task_id: Option<&str>,
        tz: &str,
        cal: &HolidayCalendar,
    ) -> Result<Vec<ConflictInfo>> {
        conflicts::detect_conflicts(db, start_at, end_at, exclude_task_id, tz, cal)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn execute_batch(
        db: &FaroDb,
        ops: Vec<BatchOp>,
        source: &str,
        summary: &str,
        dry_run: bool,
        strict: bool,
        tz: &str,
        cal: &HolidayCalendar,
    ) -> Result<BatchResult> {
        batch::execute_batch(db, ops, source, summary, dry_run, strict, tz, cal)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_settings_undo_batch(
        db: &FaroDb,
        source: &str,
        summary: &str,
        before_theme: Option<ThemeConfig>,
        before_local: Option<LocalAppearanceConfig>,
        before_prefs: Option<AppPreferences>,
        before_reminders: Option<DeviceReminderSettings>,
    ) -> Result<String> {
        batch::record_settings_undo_batch(
            db,
            source,
            summary,
            before_theme,
            before_local,
            before_prefs,
            before_reminders,
        )
    }

    pub fn undo_batch(db: &FaroDb, batch_id: Option<&str>) -> Result<UndoSummary> {
        batch::undo_batch(db, batch_id)
    }

    pub fn list_undo_history(db: &FaroDb, limit: u32) -> Result<Vec<BatchUndoEntry>> {
        batch::list_undo_history(db, limit)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone, Utc};
    use chrono_tz::Asia::Shanghai;

    use super::*;
    use crate::{
        CreateHabitInput, CreateTaskInput, FaroDb, FaroError, FocusMode, FocusRepo,
        HabitFrequency, HabitRepo, HabitSection, HolidayCalendar, RecurrenceEngine, RecurrenceRule,
        ReminderMode, TaskFilter, TaskReminderInput, TaskRepo, TaskStatus, UpdateTaskInput,
    };

    fn sh_ms(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> i64 {
        Shanghai
            .with_ymd_and_hms(y, m, d, hh, mm, 0)
            .single()
            .unwrap()
            .timestamp_millis()
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn adjacent_slots_do_not_conflict_and_free_slots_subtract_recurring_blocks() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();
        let tz = "Asia/Shanghai";

        // Task A: 2026-12-25 09:00-10:00
        let task_a = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Morning Focus".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 10, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        // Back-to-back after (10:00-11:00) and before (08:00-09:00) -> 0 conflicts
        assert!(PlanningEngine::detect_conflicts(
            &db,
            sh_ms(2026, 12, 25, 10, 0),
            sh_ms(2026, 12, 25, 11, 0),
            None,
            tz,
            &cal,
        )
        .unwrap()
        .is_empty());
        assert!(PlanningEngine::detect_conflicts(
            &db,
            sh_ms(2026, 12, 25, 8, 0),
            sh_ms(2026, 12, 25, 9, 0),
            None,
            tz,
            &cal,
        )
        .unwrap()
        .is_empty());

        // Partial overlap 09:30-10:30 -> 1 conflict with overlap 09:30-10:00
        let conflicts = PlanningEngine::detect_conflicts(
            &db,
            sh_ms(2026, 12, 25, 9, 30),
            sh_ms(2026, 12, 25, 10, 30),
            None,
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].existing_task_id, task_a.id);
        assert_eq!(conflicts[0].existing_title, "Morning Focus");
        assert_eq!(conflicts[0].overlap_start, sh_ms(2026, 12, 25, 9, 30));
        assert_eq!(conflicts[0].overlap_end, sh_ms(2026, 12, 25, 10, 0));

        // exclude_task_id ignores self
        assert!(PlanningEngine::detect_conflicts(
            &db,
            sh_ms(2026, 12, 25, 9, 30),
            sh_ms(2026, 12, 25, 10, 30),
            Some(&task_a.id),
            tz,
            &cal,
        )
        .unwrap()
        .is_empty());

        // Zero-width interval produces 0 conflicts; reversed interval errors
        assert!(PlanningEngine::detect_conflicts(
            &db,
            sh_ms(2026, 12, 25, 9, 30),
            sh_ms(2026, 12, 25, 9, 30),
            None,
            tz,
            &cal,
        )
        .unwrap()
        .is_empty());
        assert!(matches!(
            PlanningEngine::detect_conflicts(
                &db,
                sh_ms(2026, 12, 25, 10, 0),
                sh_ms(2026, 12, 25, 9, 0),
                None,
                tz,
                &cal,
            ),
            Err(FaroError::Validation(_))
        ));

        // Free slots 09:00-12:00 with Task A 09:00-10:00 and min_minutes=30 -> [10:00-12:00]
        let slots = PlanningEngine::find_free_slots(
            &db,
            d(2026, 12, 25),
            d(2026, 12, 25),
            "09:00",
            "12:00",
            30,
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(
            slots,
            vec![TimeSlot {
                start_at: sh_ms(2026, 12, 25, 10, 0),
                end_at: sh_ms(2026, 12, 25, 12, 0),
                duration_minutes: 120,
            }]
        );

        // Add completed, deleted, and all-day tasks — all MUST be ignored!
        let done_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Already Done".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 10, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 11, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::complete(&db, &done_task.id).unwrap();

        let deleted_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Deleted Meeting".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 10, 30)),
                end_at: Some(sh_ms(2026, 12, 25, 11, 30)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::soft_delete(&db, &deleted_task.id).unwrap();

        TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "All Day Offsite".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 18, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        let slots_ignoring_noise = PlanningEngine::find_free_slots(
            &db,
            d(2026, 12, 25),
            d(2026, 12, 25),
            "09:00",
            "12:00",
            30,
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(slots_ignoring_noise, slots);

        // Daily recurring timed task 10:15-11:00 starting 2026-12-25 (15m gap before it < 30m!)
        let standup = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Daily Standup".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 10, 15)),
                end_at: Some(sh_ms(2026, 12, 25, 11, 0)),
                timezone: Some(tz.into()),
                recurrence_rule_json: Some(RecurrenceRule::Daily { interval: 1 }.to_json().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();

        // Skip Dec 26 standup -> Dec 26 stays completely free
        RecurrenceEngine::skip_occurrence(&db, &standup.id, "2026-12-26").unwrap();

        let slots_3d = PlanningEngine::find_free_slots(
            &db,
            d(2026, 12, 25),
            d(2026, 12, 27),
            "09:00",
            "12:00",
            30,
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(
            slots_3d,
            vec![
                // Dec 25: 10:00-10:15 is 15m (filtered out), only 11:00-12:00 remains
                TimeSlot {
                    start_at: sh_ms(2026, 12, 25, 11, 0),
                    end_at: sh_ms(2026, 12, 25, 12, 0),
                    duration_minutes: 60,
                },
                // Dec 26: standup skipped -> full 09:00-12:00 free
                TimeSlot {
                    start_at: sh_ms(2026, 12, 26, 9, 0),
                    end_at: sh_ms(2026, 12, 26, 12, 0),
                    duration_minutes: 180,
                },
                // Dec 27: recurring standup subtracted -> 09:00-10:15 (75m) & 11:00-12:00 (60m)
                TimeSlot {
                    start_at: sh_ms(2026, 12, 27, 9, 0),
                    end_at: sh_ms(2026, 12, 27, 10, 15),
                    duration_minutes: 75,
                },
                TimeSlot {
                    start_at: sh_ms(2026, 12, 27, 11, 0),
                    end_at: sh_ms(2026, 12, 27, 12, 0),
                    duration_minutes: 60,
                },
            ]
        );

        // Cross-midnight timed task conflicts on the following day
        TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Overnight Deploy".into(),
                start_date: Some("2026-12-27".into()),
                start_at: Some(sh_ms(2026, 12, 27, 23, 0)),
                end_at: Some(sh_ms(2026, 12, 28, 1, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        let overnight_conflicts = PlanningEngine::detect_conflicts(
            &db,
            sh_ms(2026, 12, 28, 0, 30),
            sh_ms(2026, 12, 28, 2, 0),
            None,
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(overnight_conflicts.len(), 1);
        assert_eq!(overnight_conflicts[0].existing_title, "Overnight Deploy");
        assert_eq!(
            overnight_conflicts[0].overlap_start,
            sh_ms(2026, 12, 28, 0, 30)
        );
        assert_eq!(
            overnight_conflicts[0].overlap_end,
            sh_ms(2026, 12, 28, 1, 0)
        );
    }

    #[test]
    fn batch_strict_rolls_back_all_ops_and_undo_is_single_use() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();
        let tz = "Asia/Shanghai";

        let hlc_initial = db.current_hlc();
        let ops = vec![
            BatchOp::Add(CreateTaskInput {
                title: "Valid Block".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 10, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            }),
            BatchOp::Add(CreateTaskInput {
                title: "Conflicting Block".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 9, 30)),
                end_at: Some(sh_ms(2026, 12, 25, 10, 30)),
                timezone: Some(tz.into()),
                ..Default::default()
            }),
        ];

        // dry_run previews conflicts and leaves DB + HLC untouched
        let dry = PlanningEngine::execute_batch(
            &db,
            ops.clone(),
            "cli",
            "Dry run test",
            true,
            false,
            tz,
            &cal,
        )
        .unwrap();
        assert!(dry.dry_run);
        assert!(dry.batch_id.is_none());
        assert_eq!(dry.applied_ids.len(), 2);
        assert_eq!(dry.conflicts.len(), 1);
        assert_eq!(dry.conflicts[0].existing_title, "Valid Block");
        assert_eq!(dry.conflicts[0].overlap_start, sh_ms(2026, 12, 25, 9, 30));
        assert_eq!(dry.conflicts[0].overlap_end, sh_ms(2026, 12, 25, 10, 0));
        assert!(TaskRepo::list(&db, TaskFilter::all()).unwrap().is_empty());
        assert!(PlanningEngine::list_undo_history(&db, 10).unwrap().is_empty());
        assert_eq!(db.current_hlc(), hlc_initial);

        // strict=true returns Err(FaroError::Conflict) and rolls back ALL ops + HLC
        let err = PlanningEngine::execute_batch(
            &db,
            ops.clone(),
            "cli",
            "Strict test",
            false,
            true,
            tz,
            &cal,
        )
        .unwrap_err();
        match err {
            FaroError::Conflict(cs) => {
                assert_eq!(cs.len(), 1);
                assert_eq!(cs[0].existing_title, "Valid Block");
            }
            other => panic!("expected Conflict, got {other:?}"),
        }
        assert!(TaskRepo::list(&db, TaskFilter::all()).unwrap().is_empty());
        assert!(PlanningEngine::list_undo_history(&db, 10).unwrap().is_empty());
        assert_eq!(db.current_hlc(), hlc_initial);

        // strict=false commits atomically
        let committed = PlanningEngine::execute_batch(
            &db,
            ops,
            "cli",
            "Commit with conflict",
            false,
            false,
            tz,
            &cal,
        )
        .unwrap();
        assert!(!committed.dry_run);
        let batch_id = committed.batch_id.expect("committed batch must have id");
        assert_eq!(committed.applied_ids.len(), 2);
        assert_eq!(committed.conflicts.len(), 1);
        assert_eq!(TaskRepo::list(&db, TaskFilter::all()).unwrap().len(), 2);
        assert!(db.current_hlc() > hlc_initial);

        // Undo restores prior state and emits compensating sync_ops
        let sync_before_undo: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        let undo = PlanningEngine::undo_batch(&db, Some(&batch_id)).unwrap();
        assert_eq!(undo.batch_id, batch_id);
        assert!(undo.restored_task_count >= 2);
        assert!(TaskRepo::list(&db, TaskFilter::all()).unwrap().is_empty());
        let sync_after_undo: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert!(sync_after_undo > sync_before_undo);

        // Second undo on same batch_id returns AlreadyUndone
        let err2 = PlanningEngine::undo_batch(&db, Some(&batch_id)).unwrap_err();
        assert!(matches!(err2, FaroError::AlreadyUndone(id) if id == batch_id));
    }

    #[test]
    fn undo_batch_none_restores_nested_subtasks_reminders_tags_and_recurrence() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();
        let tz = "Asia/Shanghai";

        let editable = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Original Title".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 14, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 15, 0)),
                timezone: Some(tz.into()),
                tags: vec!["shared".into(), "old-tag".into()],
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(-15),
                    fixed_time: None,
                    mode: ReminderMode::Soft,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        let old_reminder_id = editable.reminders[0].id.clone();

        let parent = TaskRepo::create(&db, CreateTaskInput::title("Project Parent")).unwrap();
        let active_child = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Active Sub".into(),
                parent_task_id: Some(parent.id.clone()),
                tags: vec!["sub".into()],
                reminders: vec![TaskReminderInput {
                    offset_minutes: Some(0),
                    fixed_time: Some("09:00".into()),
                    mode: ReminderMode::Strong,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        let done_child = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Done Sub".into(),
                parent_task_id: Some(parent.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::complete(&db, &done_child.id).unwrap();
        let pre_deleted_child = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Pre Deleted Sub".into(),
                parent_task_id: Some(parent.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::soft_delete(&db, &pre_deleted_child.id).unwrap();
        let pre_del_ts = TaskRepo::get(&db, &pre_deleted_child.id)
            .unwrap()
            .deleted_at
            .unwrap();

        let recurring = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Weekly Review".into(),
                start_date: Some("2026-12-25".into()),
                is_all_day: true,
                recurrence_rule_json: Some(
                    RecurrenceRule::Weekly {
                        interval: 1,
                        weekdays: vec![5],
                    }
                    .to_json()
                    .unwrap(),
                ),
                ..Default::default()
            },
        )
        .unwrap();
        let rec_sub = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Collect metrics".into(),
                parent_task_id: Some(recurring.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::complete(&db, &rec_sub.id).unwrap();

        // Batch 1: Update editable (tags & reminders) + Reschedule
        let b1 = PlanningEngine::execute_batch(
            &db,
            vec![
                BatchOp::Update {
                    id: editable.id.clone(),
                    patch: UpdateTaskInput {
                        title: Some("Updated Title".into()),
                        tags: Some(vec!["shared".into(), "new-tag".into()]),
                        reminders: Some(vec![TaskReminderInput {
                            offset_minutes: Some(-30),
                            fixed_time: None,
                            mode: ReminderMode::Strong,
                        }]),
                        ..Default::default()
                    },
                },
                BatchOp::Reschedule {
                    id: editable.id.clone(),
                    start_at: Some(sh_ms(2026, 12, 26, 16, 0)),
                    end_at: None, // should preserve 60m duration -> 17:00
                    start_date: None,
                },
            ],
            "cli",
            "Batch 1",
            false,
            false,
            tz,
            &cal,
        )
        .unwrap();
        let b1_id = b1.batch_id.unwrap();
        let edited = TaskRepo::get(&db, &editable.id).unwrap();
        assert_eq!(edited.title, "Updated Title");
        assert_eq!(edited.tags, vec!["new-tag", "shared"]);
        assert_eq!(edited.start_date.as_deref(), Some("2026-12-26"));
        assert_eq!(edited.start_at, Some(sh_ms(2026, 12, 26, 16, 0)));
        assert_eq!(edited.end_at, Some(sh_ms(2026, 12, 26, 17, 0)));

        // Batch 2: Delete parent subtree + Add new task sharing tag "shared" + Complete recurring occurrence
        let b2 = PlanningEngine::execute_batch(
            &db,
            vec![
                BatchOp::Delete {
                    id: parent.id.clone(),
                },
                BatchOp::Add(CreateTaskInput {
                    title: "Temp Task".into(),
                    tags: vec!["shared".into(), "temp-only".into()],
                    reminders: vec![TaskReminderInput {
                        offset_minutes: Some(0),
                        fixed_time: Some("11:00".into()),
                        mode: ReminderMode::Soft,
                    }],
                    ..Default::default()
                }),
                BatchOp::Done {
                    id: recurring.id.clone(),
                    occurrence_key: Some("2026-12-25".into()),
                },
            ],
            "cli",
            "Batch 2",
            false,
            false,
            tz,
            &cal,
        )
        .unwrap();
        let b2_id = b2.batch_id.unwrap();
        let temp_id = b2.applied_ids[1].clone();
        assert_eq!(TaskRepo::get(&db, &parent.id).unwrap().status, TaskStatus::Deleted);
        assert_eq!(
            TaskRepo::get(&db, &active_child.id).unwrap().status,
            TaskStatus::Deleted
        );
        // Recurring subtask was reset to todo by Done op
        assert_eq!(TaskRepo::get(&db, &rec_sub.id).unwrap().status, TaskStatus::Todo);

        // Undo history is LIFO
        let history = PlanningEngine::list_undo_history(&db, 10).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].batch_id, b2_id);
        assert_eq!(history[1].batch_id, b1_id);
        assert!(history[0].undone_at.is_none());

        // undo_batch(None) undoes Batch 2
        let u2 = PlanningEngine::undo_batch(&db, None).unwrap();
        assert_eq!(u2.batch_id, b2_id);
        assert_eq!(TaskRepo::get(&db, &parent.id).unwrap().status, TaskStatus::Todo);
        let child_after = TaskRepo::get(&db, &active_child.id).unwrap();
        assert_eq!(child_after.status, TaskStatus::Todo);
        assert_eq!(child_after.tags, vec!["sub"]);
        assert_eq!(child_after.reminders.len(), 1);
        assert_eq!(child_after.reminders[0].fixed_time.as_deref(), Some("09:00"));
        assert_eq!(
            TaskRepo::get(&db, &done_child.id).unwrap().status,
            TaskStatus::Done
        );
        assert_eq!(
            TaskRepo::get(&db, &pre_deleted_child.id).unwrap().deleted_at,
            Some(pre_del_ts)
        );
        assert_eq!(TaskRepo::get(&db, &temp_id).unwrap().status, TaskStatus::Deleted);
        // Shared tag MUST remain active because editable still uses it!
        let shared_active: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM tags WHERE name = 'shared' AND deleted_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(shared_active, 1);
        let temp_tag_active: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM tags WHERE name = 'temp-only' AND deleted_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(temp_tag_active, 0);
        // Recurring subtask restored back to Done and occurrence undone
        assert_eq!(TaskRepo::get(&db, &rec_sub.id).unwrap().status, TaskStatus::Done);
        let occs = RecurrenceEngine::project_occurrences(
            &db,
            &recurring,
            d(2026, 12, 25),
            d(2026, 12, 25),
            &cal,
        )
        .unwrap();
        assert_eq!(occs.len(), 1);
        assert_eq!(occs[0].status, OccurrenceStatus::Todo);

        // undo_batch(None) again undoes Batch 1
        let u1 = PlanningEngine::undo_batch(&db, None).unwrap();
        assert_eq!(u1.batch_id, b1_id);
        let restored = TaskRepo::get(&db, &editable.id).unwrap();
        assert_eq!(restored.title, "Original Title");
        assert_eq!(restored.tags, vec!["old-tag", "shared"]);
        assert_eq!(restored.reminders.len(), 1);
        assert_eq!(restored.reminders[0].id, old_reminder_id);
        assert_eq!(restored.reminders[0].offset_minutes, Some(-15));
        assert_eq!(restored.start_date.as_deref(), Some("2026-12-25"));
        assert_eq!(restored.start_at, Some(sh_ms(2026, 12, 25, 14, 0)));
        assert_eq!(restored.end_at, Some(sh_ms(2026, 12, 25, 15, 0)));

        // No more undoable batches
        assert!(matches!(
            PlanningEngine::undo_batch(&db, None),
            Err(FaroError::NotFound(_))
        ));
    }

    #[test]
    fn multi_day_all_day_task_appears_when_range_starts_after_start_date() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();

        let multi = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Conference".into(),
                is_all_day: true,
                start_date: Some("2026-12-20".into()),
                end_date: Some("2026-12-30".into()),
                timezone: Some("Asia/Shanghai".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let data = PlanningEngine::calendar_range(
            &db,
            d(2026, 12, 25),
            d(2026, 12, 27),
            "Asia/Shanghai",
            &cal,
        )
        .unwrap();
        assert_eq!(data.all_day_items.len(), 1);
        assert_eq!(data.all_day_items[0].task_id, multi.id);
        assert_eq!(data.all_day_items[0].start_date, d(2026, 12, 20));
        assert_eq!(data.all_day_items[0].status, OccurrenceStatus::Todo);

        // Outside the spanning window -> empty
        let after = PlanningEngine::calendar_range(
            &db,
            d(2026, 12, 31),
            d(2027, 1, 2),
            "Asia/Shanghai",
            &cal,
        )
        .unwrap();
        assert!(after.all_day_items.is_empty());
    }

    #[test]
    fn calendar_range_aggregates_scheduled_all_day_cross_midnight_focus_and_habit_strips() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();
        let tz = "Asia/Shanghai";

        let timed = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Design Review".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 10, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 11, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        let completed_timed = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Finished Call".into(),
                start_date: Some("2026-12-25".into()),
                start_at: Some(sh_ms(2026, 12, 25, 14, 0)),
                end_at: Some(sh_ms(2026, 12, 25, 14, 30)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::complete(&db, &completed_timed.id).unwrap();

        let all_day = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Release Freeze".into(),
                is_all_day: true,
                start_date: Some("2026-12-26".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let deleted = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Cancelled".into(),
                is_all_day: true,
                start_date: Some("2026-12-25".into()),
                ..Default::default()
            },
        )
        .unwrap();
        TaskRepo::soft_delete(&db, &deleted.id).unwrap();

        // Cross-midnight focus session in Asia/Shanghai: 2026-12-25 23:40 -> 2026-12-26 00:25
        let fs = FocusRepo::start(
            &db,
            Some(&timed.id),
            "Late night coding",
            FocusMode::Countup,
            sh_ms(2026, 12, 25, 23, 40),
        )
        .unwrap();
        FocusRepo::finish(&db, &fs.id, sh_ms(2026, 12, 26, 0, 25), 60, None).unwrap();

        // Habit with check-in on Dec 25 only
        let habit = HabitRepo::create(
            &db,
            CreateHabitInput {
                name: "Read".into(),
                section: HabitSection::Evening,
                frequency: HabitFrequency::Daily,
                target_count: 1,
                color: None,
                icon: None,
                reminder_time: None,
                sort_order: 0,
            },
        )
        .unwrap();
        HabitRepo::checkin(&db, &habit.id, "2026-12-25", 1).unwrap();

        let range = PlanningEngine::calendar_range(
            &db,
            d(2026, 12, 25),
            d(2026, 12, 26),
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(range.scheduled_items.len(), 2);
        assert_eq!(range.scheduled_items[0].task_id, timed.id);
        assert_eq!(range.scheduled_items[0].status, OccurrenceStatus::Todo);
        assert_eq!(range.scheduled_items[1].task_id, completed_timed.id);
        assert_eq!(range.scheduled_items[1].status, OccurrenceStatus::Done);
        assert_eq!(range.all_day_items.len(), 1);
        assert_eq!(range.all_day_items[0].task_id, all_day.id);
        assert_eq!(range.focus_sessions.len(), 1);
        assert_eq!(range.focus_sessions[0].id, fs.id);

        // Single-day queries each include the cross-midnight focus session
        let dec25 = PlanningEngine::calendar_range(&db, d(2026, 12, 25), d(2026, 12, 25), tz, &cal)
            .unwrap();
        let dec26 = PlanningEngine::calendar_range(&db, d(2026, 12, 26), d(2026, 12, 26), tz, &cal)
            .unwrap();
        assert_eq!(dec25.focus_sessions.len(), 1);
        assert_eq!(dec26.focus_sessions.len(), 1);

        // Habit strips reflect per-day status and streak accurately
        assert_eq!(range.habit_strips.len(), 2);
        let h25 = &range.habit_strips["2026-12-25"];
        assert_eq!(h25.len(), 1);
        assert!(h25[0].completed);
        assert_eq!(h25[0].today_count, 1);
        assert_eq!(h25[0].current_streak, 1);
        let h26 = &range.habit_strips["2026-12-26"];
        assert_eq!(h26.len(), 1);
        assert!(!h26[0].completed);
        assert_eq!(h26[0].today_count, 0);
        assert_eq!(h26[0].current_streak, 1);

        // Sanity check UTC boundary differs cleanly from Asia/Shanghai
        let utc_dec26 = Utc
            .with_ymd_and_hms(2026, 12, 26, 0, 0, 0)
            .unwrap()
            .date_naive();
        let utc_range =
            PlanningEngine::calendar_range(&db, utc_dec26, utc_dec26, "UTC", &cal).unwrap();
        assert!(utc_range.focus_sessions.is_empty());
    }

    #[test]
    fn batch_error_rolls_back_and_serde_roundtrips_all_ops() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();
        let hlc_before = db.current_hlc();

        let err = PlanningEngine::execute_batch(
            &db,
            vec![
                BatchOp::Add(CreateTaskInput::title("Should Roll Back")),
                BatchOp::Delete {
                    id: "non-existent".into(),
                },
            ],
            "cli",
            "Bad batch",
            false,
            false,
            "UTC",
            &cal,
        )
        .unwrap_err();
        assert!(matches!(err, FaroError::NotFound(_)));
        assert!(TaskRepo::list(&db, TaskFilter::all()).unwrap().is_empty());
        assert_eq!(db.current_hlc(), hlc_before);

        let ops = vec![
            BatchOp::Add(CreateTaskInput::title("New")),
            BatchOp::Update {
                id: "t1".into(),
                patch: UpdateTaskInput {
                    title: Some("Renamed".into()),
                    ..Default::default()
                },
            },
            BatchOp::Done {
                id: "t2".into(),
                occurrence_key: Some("2026-12-25".into()),
            },
            BatchOp::Reschedule {
                id: "t3".into(),
                start_at: Some(1000),
                end_at: Some(2000),
                start_date: Some("2026-12-25".into()),
            },
            BatchOp::Delete { id: "t4".into() },
        ];
        let json = serde_json::to_string(&ops).unwrap();
        let decoded: Vec<BatchOp> = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, ops);
    }

    #[test]
    fn reschedule_by_start_date_only_shifts_timed_timestamps_dst_aware_and_detects_conflicts() {
        use chrono_tz::America::New_York;

        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();
        let tz = "America/New_York";
        let ny_ms = |y: i32, m: u32, day: u32, hh: u32, mm: u32| -> i64 {
            New_York
                .with_ymd_and_hms(y, m, day, hh, mm, 0)
                .single()
                .unwrap()
                .timestamp_millis()
        };

        // 2026-03-08 is US DST spring-forward (EST UTC-5 -> EDT UTC-4).
        let timed = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "DST Standup".into(),
                start_date: Some("2026-03-07".into()),
                end_date: Some("2026-03-07".into()),
                start_at: Some(ny_ms(2026, 3, 7, 9, 0)),
                end_at: Some(ny_ms(2026, 3, 7, 10, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        // Pre-existing conflict on 2026-03-09 09:30-10:30 EDT (same local wall clock!)
        let blocker = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Monday Sync".into(),
                start_date: Some("2026-03-09".into()),
                start_at: Some(ny_ms(2026, 3, 9, 9, 30)),
                end_at: Some(ny_ms(2026, 3, 9, 10, 30)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        let res = PlanningEngine::execute_batch(
            &db,
            vec![BatchOp::Reschedule {
                id: timed.id.clone(),
                start_at: None,
                end_at: None,
                start_date: Some("2026-03-09".into()),
            }],
            "cli",
            "Shift by date only across DST",
            false,
            false,
            tz,
            &cal,
        )
        .unwrap();

        // Conflict detected on the new EDT slot!
        assert_eq!(res.conflicts.len(), 1);
        assert_eq!(res.conflicts[0].existing_task_id, blocker.id);
        assert_eq!(res.conflicts[0].overlap_start, ny_ms(2026, 3, 9, 9, 30));
        assert_eq!(res.conflicts[0].overlap_end, ny_ms(2026, 3, 9, 10, 0));

        // start_date, end_date, start_at, and end_at stay aligned at 09:00-10:00 EDT (wall-clock preserved)
        let moved = TaskRepo::get(&db, &timed.id).unwrap();
        assert_eq!(moved.start_date.as_deref(), Some("2026-03-09"));
        assert_eq!(moved.end_date.as_deref(), Some("2026-03-09"));
        assert_eq!(moved.start_at, Some(ny_ms(2026, 3, 9, 9, 0)));
        assert_eq!(moved.end_at, Some(ny_ms(2026, 3, 9, 10, 0)));

        // Undo restores all four fields back to 2026-03-07 EST
        PlanningEngine::undo_batch(&db, res.batch_id.as_deref()).unwrap();
        let restored = TaskRepo::get(&db, &timed.id).unwrap();
        assert_eq!(restored.start_date.as_deref(), Some("2026-03-07"));
        assert_eq!(restored.end_date.as_deref(), Some("2026-03-07"));
        assert_eq!(restored.start_at, Some(ny_ms(2026, 3, 7, 9, 0)));
        assert_eq!(restored.end_at, Some(ny_ms(2026, 3, 7, 10, 0)));
    }

    #[test]
    fn skipped_done_and_overridden_non_recurring_multiday_tasks_do_not_resurrect() {
        let db = FaroDb::open_in_memory().unwrap();
        let cal = HolidayCalendar::bundled();
        let tz = "Asia/Shanghai";

        // Three non-recurring multi-day timed tasks anchored on 2026-12-20, spanning through 2026-12-30
        let skipped_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Skipped Sprint".into(),
                start_date: Some("2026-12-20".into()),
                start_at: Some(sh_ms(2026, 12, 20, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 30, 12, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        RecurrenceEngine::skip_occurrence(&db, &skipped_task.id, "2026-12-20").unwrap();

        let done_occ_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Done Occ Sprint".into(),
                start_date: Some("2026-12-20".into()),
                start_at: Some(sh_ms(2026, 12, 20, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 30, 12, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        RecurrenceEngine::complete_occurrence(
            &db,
            &done_occ_task.id,
            "2026-12-20",
            sh_ms(2026, 12, 20, 11, 0),
        )
        .unwrap();

        let overridden_task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Moved Sprint".into(),
                start_date: Some("2026-12-20".into()),
                start_at: Some(sh_ms(2026, 12, 20, 9, 0)),
                end_at: Some(sh_ms(2026, 12, 30, 12, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();
        RecurrenceEngine::override_occurrence(
            &db,
            &overridden_task.id,
            "2026-12-20",
            Some(sh_ms(2027, 1, 5, 9, 0)),
            Some(sh_ms(2027, 1, 5, 11, 0)),
            Some("2027-01-05".into()),
        )
        .unwrap();

        // Active multi-day control task with NO stored occurrence MUST still appear
        let active_span = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "Active Span".into(),
                start_date: Some("2026-12-20".into()),
                start_at: Some(sh_ms(2026, 12, 20, 10, 0)),
                end_at: Some(sh_ms(2026, 12, 30, 11, 0)),
                timezone: Some(tz.into()),
                ..Default::default()
            },
        )
        .unwrap();

        // 1. detect_conflicts on 2026-12-25 09:00-12:00 sees ONLY Active Span
        let conflicts = PlanningEngine::detect_conflicts(
            &db,
            sh_ms(2026, 12, 25, 9, 0),
            sh_ms(2026, 12, 25, 12, 0),
            None,
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].existing_task_id, active_span.id);

        // 2. calendar_range on 2026-12-25 includes ONLY Active Span
        let cal_dec25 = PlanningEngine::calendar_range(
            &db,
            d(2026, 12, 25),
            d(2026, 12, 25),
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(cal_dec25.scheduled_items.len(), 1);
        assert_eq!(cal_dec25.scheduled_items[0].task_id, active_span.id);

        // 3. Removing Active Span leaves Dec 25 free in detect_conflicts, find_free_slots, and calendar_range
        TaskRepo::soft_delete(&db, &active_span.id).unwrap();
        assert!(PlanningEngine::detect_conflicts(
            &db,
            sh_ms(2026, 12, 25, 9, 0),
            sh_ms(2026, 12, 25, 12, 0),
            None,
            tz,
            &cal,
        )
        .unwrap()
        .is_empty());
        let free = PlanningEngine::find_free_slots(
            &db,
            d(2026, 12, 25),
            d(2026, 12, 25),
            "09:00",
            "12:00",
            30,
            tz,
            &cal,
        )
        .unwrap();
        assert_eq!(
            free,
            vec![TimeSlot {
                start_at: sh_ms(2026, 12, 25, 9, 0),
                end_at: sh_ms(2026, 12, 25, 12, 0),
                duration_minutes: 180,
            }]
        );
        let cal_empty = PlanningEngine::calendar_range(
            &db,
            d(2026, 12, 25),
            d(2026, 12, 25),
            tz,
            &cal,
        )
        .unwrap();
        assert!(cal_empty.scheduled_items.is_empty());
    }
}
