use crate::undo::UndoAction;
use ferrum_core::VfsUri;
use std::path::PathBuf;

pub type JobId = u64;

#[derive(Debug, Clone)]
pub enum JobRequest {
    Copy {
        sources: Vec<VfsUri>,
        dest_dir: VfsUri,
    },
    Move {
        sources: Vec<VfsUri>,
        dest_dir: VfsUri,
    },
    Delete {
        targets: Vec<VfsUri>,
    },
    Trash {
        targets: Vec<VfsUri>,
    },
    Rename {
        from: VfsUri,
        to: VfsUri,
    },
    CreateDir {
        uri: VfsUri,
    },
    CreateFile {
        uri: VfsUri,
    },
    CompressZip {
        sources: Vec<PathBuf>,
        output: PathBuf,
    },
    CompressTarZst {
        sources: Vec<PathBuf>,
        output: PathBuf,
    },
    ExtractArchive {
        archive: PathBuf,
        dest_dir: PathBuf,
    },
}

impl JobRequest {
    pub fn is_pausable(&self) -> bool {
        matches!(self, Self::Copy { .. } | Self::Move { .. })
    }

    pub fn title(&self) -> String {
        match self {
            Self::Copy { sources, dest_dir } => {
                format!(
                    "Copiando {} elemento(s) a {}",
                    sources.len(),
                    dest_dir.file_name().unwrap_or(dest_dir.path())
                )
            }
            Self::Move { sources, dest_dir } => {
                format!(
                    "Moviendo {} elemento(s) a {}",
                    sources.len(),
                    dest_dir.file_name().unwrap_or(dest_dir.path())
                )
            }
            Self::Delete { targets } => format!("Eliminando {} elemento(s)", targets.len()),
            Self::Trash { targets } => {
                format!("Enviando {} elemento(s) a la papelera", targets.len())
            }
            Self::Rename { from, to } => format!(
                "Renombrando {} → {}",
                from.file_name().unwrap_or(from.path()),
                to.file_name().unwrap_or(to.path())
            ),
            Self::CreateDir { uri } => {
                format!("Creando carpeta {}", uri.file_name().unwrap_or(uri.path()))
            }
            Self::CreateFile { uri } => {
                format!("Creando archivo {}", uri.file_name().unwrap_or(uri.path()))
            }
            Self::CompressZip { output, .. } | Self::CompressTarZst { output, .. } => {
                let name = output
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "archivo".to_string());
                format!("Comprimiendo {name}")
            }
            Self::ExtractArchive { archive, .. } => {
                let name = archive
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "archivo".to_string());
                format!("Extrayendo {name}")
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct JobProgress {
    pub items_done: usize,
    pub items_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current_item: String,
    pub speed_bps: u64,
}

impl JobProgress {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total > 0 {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        } else if self.items_total > 0 {
            (self.items_done as f64 / self.items_total as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConflictInfo {
    pub job_id: JobId,
    pub source: VfsUri,
    pub destination: VfsUri,
    pub source_size: u64,
    pub dest_size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAction {
    Overwrite,
    Skip,
    AutoRename,
    Cancel,
}

#[derive(Debug, Clone, Copy)]
pub struct ConflictDecision {
    pub action: ConflictAction,
    pub apply_to_all: bool,
}

#[derive(Debug, Clone)]
pub enum JobStatus {
    Queued,
    Running,
    Paused,
    WaitingConflict(ConflictInfo),
    Completed,
    Cancelled,
    Failed(String),
}

impl JobStatus {
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed(_))
    }
}

#[derive(Debug, Clone)]
pub struct JobSnapshot {
    pub id: JobId,
    pub title: String,
    pub status: JobStatus,
    pub progress: JobProgress,
    pub pausable: bool,
}

#[derive(Debug, Clone)]
pub enum JobEvent {
    Updated(JobSnapshot),
    Conflict(ConflictInfo),
    Completed { id: JobId, undo: Option<UndoAction> },
    Failed { id: JobId, error: String },
}
