use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictInfo {
    pub existing_task_id: String,
    pub existing_title: String,
    pub overlap_start: i64,
    pub overlap_end: i64,
}

#[derive(Debug, Error)]
pub enum DidaError {
    #[error("validation error: {0}")]
    Validation(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("schedule conflict with {0:?}")]
    Conflict(Vec<ConflictInfo>),

    #[error("already undone: {0}")]
    AlreadyUndone(String),

    #[error("sync error: {0}")]
    Sync(String),

    #[error("unauthorized: {0}")]
    Unauthorized(String),

    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, DidaError>;
