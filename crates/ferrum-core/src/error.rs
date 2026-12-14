use std::path::PathBuf;
use thiserror::Error;

/// Unified error type across all Ferrum Files crates.
#[derive(Debug, Error)]
pub enum FerrumError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid URI '{uri}': {reason}")]
    InvalidUri { uri: String, reason: String },

    #[error("unsupported URI scheme: '{0}'")]
    UnsupportedScheme(String),

    #[error("path not found: {0}")]
    NotFound(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("target already exists: {0}")]
    AlreadyExists(String),

    #[error("not a directory: {0}")]
    NotADirectory(String),

    #[error("operation not supported by backend: {0}")]
    UnsupportedOperation(String),

    #[error("operation cancelled")]
    Cancelled,

    #[error("archive error: {0}")]
    Archive(String),

    #[error("unsafe path detected (Zip Slip / traversal): {0}")]
    UnsafePath(PathBuf),

    #[error("network error: {0}")]
    Network(String),

    #[error("authentication required for {0}")]
    AuthRequired(String),

    #[error("system integration error: {0}")]
    System(String),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, FerrumError>;

impl FerrumError {
    pub fn from_io_with_path(err: std::io::Error, path: impl Into<String>) -> Self {
        let p = path.into();
        match err.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound(p),
            std::io::ErrorKind::PermissionDenied => Self::PermissionDenied(p),
            std::io::ErrorKind::AlreadyExists => Self::AlreadyExists(p),
            _ => Self::Io(err),
        }
    }
}
