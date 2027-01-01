use chrono::{NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;

use crate::models::{Priority, Quadrant, Task};

const TWENTY_FOUR_HOURS_MS: i64 = 24 * 60 * 60 * 1000;

pub fn compute_quadrant(task: &Task, now_ms: i64, tz: &str) -> Quadrant {
    if let Some(override_q) = task.quadrant_override {
        return override_q;
    }

    let important = task.priority >= Priority::Medium;
    let today = local_date(now_ms, task.timezone.as_deref().unwrap_or(tz), tz);

    let has_urgent_tag = task
        .tags
        .iter()
        .any(|tag| tag.trim().trim_start_matches('#') == "紧急");

    let due_or_start_today_or_overdue = task
        .start_date
        .as_deref()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .is_some_and(|d| d <= today)
        || task
            .end_date
            .as_deref()
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
            .is_some_and(|d| d <= today);

    let starts_within_24h = task
        .start_at
        .is_some_and(|start_at| start_at <= now_ms.saturating_add(TWENTY_FOUR_HOURS_MS));

    let urgent = has_urgent_tag || due_or_start_today_or_overdue || starts_within_24h;

    match (important, urgent) {
        (true, true) => Quadrant::Q1ImportantUrgent,
        (true, false) => Quadrant::Q2ImportantNotUrgent,
        (false, true) => Quadrant::Q3NotImportantUrgent,
        (false, false) => Quadrant::Q4Neither,
    }
}

fn local_date(timestamp_ms: i64, primary_tz: &str, fallback_tz: &str) -> NaiveDate {
    let dt_utc = Utc
        .timestamp_millis_opt(timestamp_ms)
        .single()
        .unwrap_or_else(Utc::now);
    let parsed_tz = primary_tz
        .parse::<Tz>()
        .or_else(|_| fallback_tz.parse::<Tz>())
        .unwrap_or(chrono_tz::UTC);
    dt_utc.with_timezone(&parsed_tz).date_naive()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use chrono_tz::Asia::Shanghai;

    use crate::{compute_quadrant, Priority, Quadrant, Task, TaskStatus};

    fn make_task() -> Task {
        Task {
            id: "t1".into(),
            parent_task_id: None,
            root_task_id: None,
            depth: 0,
            list_id: None,
            title: "Sample".into(),
            notes_md: String::new(),
            priority: Priority::None,
            status: TaskStatus::Todo,
            quadrant_override: None,
            is_all_day: false,
            start_date: None,
            end_date: None,
            start_at: None,
            end_at: None,
            timezone: None,
            recurrence_rule_json: None,
            sort_order: 0,
            completed_at: None,
            created_at: 0,
            updated_at: 0,
            deleted_at: None,
            resistance_level: crate::models::ResistanceLevel::L1,
            postpone_days: 0,
            ice_broken: false,
            ice_broken_at: None,
            micro_step_0: None,
            prep_draft_md: None,
            waiting_reason: None,
            reminder_message: None,
            reward_points: None,
            estimated_minutes: None,
            failed_at: None,
            completion_outcome: None,
            tags: Vec::new(),
            reminders: Vec::new(),
        }
    }

    #[test]
    fn eisenhower_derives_from_priority_urgency_and_respects_override() {
        let now_ms = Shanghai
            .with_ymd_and_hms(2026, 12, 25, 10, 0, 0)
            .unwrap()
            .timestamp_millis();

        // High priority + due today -> Q1
        let mut q1 = make_task();
        q1.priority = Priority::High;
        q1.start_date = Some("2026-12-25".into());
        assert_eq!(
            compute_quadrant(&q1, now_ms, "Asia/Shanghai"),
            Quadrant::Q1ImportantUrgent
        );

        // Medium + no date -> Q2
        let mut q2 = make_task();
        q2.priority = Priority::Medium;
        assert_eq!(
            compute_quadrant(&q2, now_ms, "Asia/Shanghai"),
            Quadrant::Q2ImportantNotUrgent
        );

        // Low + #紧急 tag -> Q3
        let mut q3 = make_task();
        q3.priority = Priority::Low;
        q3.tags = vec!["#紧急".into()];
        assert_eq!(
            compute_quadrant(&q3, now_ms, "Asia/Shanghai"),
            Quadrant::Q3NotImportantUrgent
        );

        // Tag without leading # also marks urgent
        let mut q3_plain = make_task();
        q3_plain.priority = Priority::Low;
        q3_plain.tags = vec!["紧急".into()];
        assert_eq!(
            compute_quadrant(&q3_plain, now_ms, "Asia/Shanghai"),
            Quadrant::Q3NotImportantUrgent
        );

        // None + future date beyond 24h -> Q4
        let mut q4 = make_task();
        q4.priority = Priority::None;
        q4.start_date = Some("2026-12-28".into());
        assert_eq!(
            compute_quadrant(&q4, now_ms, "Asia/Shanghai"),
            Quadrant::Q4Neither
        );

        // Starts within 24h -> urgent
        let mut within_24h = make_task();
        within_24h.priority = Priority::Medium;
        within_24h.start_at = Some(now_ms + 23 * 3600 * 1000);
        assert_eq!(
            compute_quadrant(&within_24h, now_ms, "Asia/Shanghai"),
            Quadrant::Q1ImportantUrgent
        );

        // Starts after 24h -> not urgent
        let mut after_24h = make_task();
        after_24h.priority = Priority::Medium;
        after_24h.start_at = Some(now_ms + 25 * 3600 * 1000);
        assert_eq!(
            compute_quadrant(&after_24h, now_ms, "Asia/Shanghai"),
            Quadrant::Q2ImportantNotUrgent
        );

        // Overdue -> urgent
        let mut overdue = make_task();
        overdue.priority = Priority::Low;
        overdue.end_date = Some("2026-12-24".into());
        assert_eq!(
            compute_quadrant(&overdue, now_ms, "Asia/Shanghai"),
            Quadrant::Q3NotImportantUrgent
        );

        // Override -> exact quadrant
        let mut overridden = q1.clone();
        overridden.quadrant_override = Some(Quadrant::Q4Neither);
        assert_eq!(
            compute_quadrant(&overridden, now_ms, "Asia/Shanghai"),
            Quadrant::Q4Neither
        );
    }
}
