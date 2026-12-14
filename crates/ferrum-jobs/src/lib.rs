pub mod manager;
pub mod types;
pub mod undo;

pub use manager::JobManager;
pub use types::{
    ConflictAction, ConflictDecision, ConflictInfo, JobEvent, JobId, JobProgress, JobRequest,
    JobSnapshot, JobStatus,
};
pub use undo::{UndoAction, UndoStack};
