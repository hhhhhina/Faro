use serde::{Deserialize, Serialize};

use crate::error::{DidaError, Result};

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
            _ => Err(DidaError::Validation(format!("invalid priority: {value}"))),
        }
    }
}

impl TryFrom<i64> for Priority {
    type Error = DidaError;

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
            _ => Err(DidaError::Validation(format!("invalid task status: {value}"))),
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
            _ => Err(DidaError::Validation(format!("invalid reminder mode: {value}"))),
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
            _ => Err(DidaError::Validation(format!("invalid quadrant: {value}"))),
        }
    }
}

impl TryFrom<i64> for Quadrant {
    type Error = DidaError;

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
    pub folder_id: Option<Option<String>>,
    pub name: Option<String>,
    pub color: Option<Option<String>>,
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
    pub parent_task_id: Option<Option<String>>,
    pub list_id: Option<Option<String>>,
    pub notes_md: Option<String>,
    pub priority: Option<Priority>,
    pub quadrant_override: Option<Option<Quadrant>>,
    pub is_all_day: Option<bool>,
    pub start_date: Option<Option<String>>,
    pub end_date: Option<Option<String>>,
    pub start_at: Option<Option<i64>>,
    pub end_at: Option<Option<i64>>,
    pub timezone: Option<Option<String>>,
    pub recurrence_rule_json: Option<Option<String>>,
    pub sort_order: Option<i64>,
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
