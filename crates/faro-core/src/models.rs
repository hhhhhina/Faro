use serde::{Deserialize, Deserializer, Serialize};

use crate::error::{FaroError, Result};

pub(crate) fn deserialize_double_option<'de, T, D>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

pub const DEFAULT_ALL_DAY_REMINDER_TIME: &str = "09:00";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(i64)]
pub enum Priority {
    #[default]
    None = 0,
    Low = 1,
    Medium = 2,
    High = 3,
}

impl Priority {
    pub fn as_i64(self) -> i64 {
        self as i64
    }

    pub fn from_i64(value: i64) -> Result<Self> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Low),
            2 => Ok(Self::Medium),
            3 => Ok(Self::High),
            _ => Err(FaroError::Validation(format!("invalid priority: {value}"))),
        }
    }
}

impl TryFrom<i64> for Priority {
    type Error = FaroError;

    fn try_from(value: i64) -> Result<Self> {
        Self::from_i64(value)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Todo,
    Done,
    Deleted,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Done => "done",
            Self::Deleted => "deleted",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "todo" => Ok(Self::Todo),
            "done" => Ok(Self::Done),
            "deleted" => Ok(Self::Deleted),
            _ => Err(FaroError::Validation(format!("invalid task status: {value}"))),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResistanceLevel {
    #[default]
    L1,
    L2,
    L3,
}

impl ResistanceLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::L1 => "l1",
            Self::L2 => "l2",
            Self::L3 => "l3",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "l1" => Ok(Self::L1),
            "l2" => Ok(Self::L2),
            "l3" => Ok(Self::L3),
            _ => Err(FaroError::Validation(format!(
                "invalid resistance_level: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnoseAction {
    SplitSmaller,
    MoveWaiting,
    #[serde(alias = "swap_2min")]
    SwapTwoMin,
    SendToCold,
}

impl DiagnoseAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SplitSmaller => "split_smaller",
            Self::MoveWaiting => "move_waiting",
            Self::SwapTwoMin => "swap_two_min",
            Self::SendToCold => "send_to_cold",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "split_smaller" => Ok(Self::SplitSmaller),
            "move_waiting" => Ok(Self::MoveWaiting),
            "swap_two_min" | "swap_2min" => Ok(Self::SwapTwoMin),
            "send_to_cold" => Ok(Self::SendToCold),
            _ => Err(FaroError::Validation(format!(
                "invalid diagnose action: {value}"
            ))),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderMode {
    #[default]
    Soft,
    Strong,
    Ongoing,
}

impl ReminderMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Soft => "soft",
            Self::Strong => "strong",
            Self::Ongoing => "ongoing",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "soft" => Ok(Self::Soft),
            "strong" => Ok(Self::Strong),
            "ongoing" => Ok(Self::Ongoing),
            _ => Err(FaroError::Validation(format!("invalid reminder mode: {value}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(i64)]
pub enum Quadrant {
    Q1ImportantUrgent = 1,
    Q2ImportantNotUrgent = 2,
    Q3NotImportantUrgent = 3,
    Q4Neither = 4,
}

impl Quadrant {
    pub fn as_i64(self) -> i64 {
        self as i64
    }

    pub fn from_i64(value: i64) -> Result<Self> {
        match value {
            1 => Ok(Self::Q1ImportantUrgent),
            2 => Ok(Self::Q2ImportantNotUrgent),
            3 => Ok(Self::Q3NotImportantUrgent),
            4 => Ok(Self::Q4Neither),
            _ => Err(FaroError::Validation(format!("invalid quadrant: {value}"))),
        }
    }
}

impl TryFrom<i64> for Quadrant {
    type Error = FaroError;

    fn try_from(value: i64) -> Result<Self> {
        Self::from_i64(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListFolder {
    pub id: String,
    pub name: String,
    pub sort_order: i64,
    pub is_collapsed: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListTree {
    pub folders: Vec<ListFolder>,
    pub lists: Vec<List>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateListInput {
    pub folder_id: Option<String>,
    pub name: String,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateListInput {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub folder_id: Option<Option<String>>,
    pub name: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub color: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub icon: Option<Option<String>>,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagWithCount {
    pub name: String,
    pub color: Option<String>,
    pub task_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskReminder {
    pub id: String,
    pub task_id: String,
    pub offset_minutes: Option<i64>,
    pub fixed_time: Option<String>,
    pub mode: ReminderMode,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

impl TaskReminder {
    pub fn effective_fixed_time(&self, task_is_all_day: bool) -> Option<&str> {
        self.fixed_time.as_deref().or(if task_is_all_day {
            Some(DEFAULT_ALL_DAY_REMINDER_TIME)
        } else {
            None
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskReminderInput {
    pub offset_minutes: Option<i64>,
    pub fixed_time: Option<String>,
    pub mode: ReminderMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub parent_task_id: Option<String>,
    pub root_task_id: Option<String>,
    pub depth: i64,
    pub list_id: Option<String>,
    pub title: String,
    pub notes_md: String,
    pub priority: Priority,
    pub status: TaskStatus,
    pub quadrant_override: Option<Quadrant>,
    pub is_all_day: bool,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub start_at: Option<i64>,
    pub end_at: Option<i64>,
    pub timezone: Option<String>,
    pub recurrence_rule_json: Option<String>,
    pub sort_order: i64,
    pub completed_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    #[serde(default)]
    pub resistance_level: ResistanceLevel,
    #[serde(default)]
    pub postpone_days: i64,
    #[serde(default)]
    pub ice_broken: bool,
    #[serde(default)]
    pub ice_broken_at: Option<i64>,
    #[serde(default)]
    pub micro_step_0: Option<String>,
    #[serde(default)]
    pub prep_draft_md: Option<String>,
    #[serde(default)]
    pub waiting_reason: Option<String>,
    #[serde(default)]
    pub reminder_message: Option<String>,
    #[serde(default)]
    pub reward_points: Option<i64>,
    #[serde(default)]
    pub estimated_minutes: Option<i64>,
    #[serde(default)]
    pub failed_at: Option<i64>,
    #[serde(default)]
    pub completion_outcome: Option<String>,
    pub tags: Vec<String>,
    pub reminders: Vec<TaskReminder>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateTaskInput {
    pub title: String,
    pub parent_task_id: Option<String>,
    pub list_id: Option<String>,
    pub notes_md: String,
    pub priority: Priority,
    pub quadrant_override: Option<Quadrant>,
    pub is_all_day: bool,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub start_at: Option<i64>,
    pub end_at: Option<i64>,
    pub timezone: Option<String>,
    pub recurrence_rule_json: Option<String>,
    pub sort_order: i64,
    #[serde(default)]
    pub resistance_level: ResistanceLevel,
    #[serde(default)]
    pub postpone_days: i64,
    #[serde(default)]
    pub ice_broken: bool,
    #[serde(default)]
    pub ice_broken_at: Option<i64>,
    #[serde(default)]
    pub micro_step_0: Option<String>,
    #[serde(default)]
    pub prep_draft_md: Option<String>,
    #[serde(default)]
    pub waiting_reason: Option<String>,
    #[serde(default)]
    pub reminder_message: Option<String>,
    #[serde(default)]
    pub reward_points: Option<i64>,
    #[serde(default)]
    pub estimated_minutes: Option<i64>,
    pub tags: Vec<String>,
    pub reminders: Vec<TaskReminderInput>,
}

impl CreateTaskInput {
    pub fn title(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateTaskInput {
    pub title: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub parent_task_id: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub list_id: Option<Option<String>>,
    pub notes_md: Option<String>,
    pub priority: Option<Priority>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub quadrant_override: Option<Option<Quadrant>>,
    pub is_all_day: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub start_date: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub end_date: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub start_at: Option<Option<i64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub end_at: Option<Option<i64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub timezone: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub recurrence_rule_json: Option<Option<String>>,
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub resistance_level: Option<ResistanceLevel>,
    #[serde(default)]
    pub postpone_days: Option<i64>,
    #[serde(default)]
    pub ice_broken: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub ice_broken_at: Option<Option<i64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub micro_step_0: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub prep_draft_md: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub waiting_reason: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub reminder_message: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub reward_points: Option<Option<i64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub estimated_minutes: Option<Option<i64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub failed_at: Option<Option<i64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub completion_outcome: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    pub reminders: Option<Vec<TaskReminderInput>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskView {
    Inbox,
    Today { date: String },
    Next7Days { from_date: String },
    Completed,
    Trash,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskFilter {
    pub view: Option<TaskView>,
    pub list_id: Option<String>,
    pub tag: Option<String>,
    pub priority: Option<Priority>,
    pub parent_task_id: Option<Option<String>>,
    pub include_done: bool,
    pub include_deleted: bool,
    pub timezone: Option<String>,
}

impl TaskFilter {
    pub fn all() -> Self {
        Self::default()
    }

    pub fn inbox() -> Self {
        Self {
            view: Some(TaskView::Inbox),
            ..Default::default()
        }
    }

    pub fn today(date: impl Into<String>) -> Self {
        Self {
            view: Some(TaskView::Today { date: date.into() }),
            ..Default::default()
        }
    }

    pub fn next_7_days(from_date: impl Into<String>) -> Self {
        Self {
            view: Some(TaskView::Next7Days {
                from_date: from_date.into(),
            }),
            ..Default::default()
        }
    }

    pub fn list(list_id: impl Into<String>) -> Self {
        Self {
            list_id: Some(list_id.into()),
            ..Default::default()
        }
    }

    pub fn completed() -> Self {
        Self {
            view: Some(TaskView::Completed),
            include_done: true,
            ..Default::default()
        }
    }

    pub fn trash() -> Self {
        Self {
            view: Some(TaskView::Trash),
            include_deleted: true,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UpdateHabitInput;

    #[test]
    fn double_option_fields_preserve_omitted_null_and_value_round_trips() {
        let task_input = UpdateTaskInput {
            list_id: Some(None),
            recurrence_rule_json: Some(None),
            start_date: Some(Some("2026-12-25".into())),
            ..Default::default()
        };
        let task_json = serde_json::to_value(&task_input).unwrap();
        let obj = task_json.as_object().unwrap();
        assert!(obj.contains_key("list_id") && obj["list_id"].is_null());
        assert!(
            obj.contains_key("recurrence_rule_json") && obj["recurrence_rule_json"].is_null()
        );
        assert_eq!(obj["start_date"], "2026-12-25");
        assert!(!obj.contains_key("end_date"));
        assert!(!obj.contains_key("parent_task_id"));
        let task_back: UpdateTaskInput = serde_json::from_value(task_json).unwrap();
        assert_eq!(task_back.list_id, Some(None));
        assert_eq!(task_back.recurrence_rule_json, Some(None));
        assert_eq!(task_back.start_date, Some(Some("2026-12-25".into())));
        assert_eq!(task_back.end_date, None);
        assert_eq!(task_back.parent_task_id, None);

        let list_input = UpdateListInput {
            folder_id: Some(None),
            color: Some(Some("#3b82f6".into())),
            ..Default::default()
        };
        let list_json = serde_json::to_value(&list_input).unwrap();
        let list_obj = list_json.as_object().unwrap();
        assert!(list_obj.contains_key("folder_id") && list_obj["folder_id"].is_null());
        assert_eq!(list_obj["color"], "#3b82f6");
        assert!(!list_obj.contains_key("icon"));
        let list_back: UpdateListInput = serde_json::from_value(list_json).unwrap();
        assert_eq!(list_back.folder_id, Some(None));
        assert_eq!(list_back.color, Some(Some("#3b82f6".into())));
        assert_eq!(list_back.icon, None);

        let habit_input = UpdateHabitInput {
            color: Some(None),
            reminder_time: Some(Some("08:00".into())),
            ..Default::default()
        };
        let habit_json = serde_json::to_value(&habit_input).unwrap();
        let habit_obj = habit_json.as_object().unwrap();
        assert!(habit_obj.contains_key("color") && habit_obj["color"].is_null());
        assert_eq!(habit_obj["reminder_time"], "08:00");
        assert!(!habit_obj.contains_key("icon"));
        let habit_back: UpdateHabitInput = serde_json::from_value(habit_json).unwrap();
        assert_eq!(habit_back.color, Some(None));
        assert_eq!(habit_back.reminder_time, Some(Some("08:00".into())));
        assert_eq!(habit_back.icon, None);
    }
}
