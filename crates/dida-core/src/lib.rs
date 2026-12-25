pub mod db;
pub mod error;

pub use db::DidaDb;
pub use error::{ConflictInfo, DidaError, Result};
