use crate::types::JobRequest;
use ferrum_core::VfsUri;

const MAX_UNDO_HISTORY: usize = 64;

/// Reversible filesystem operation recorded upon successful job completion.
#[derive(Debug, Clone)]
pub enum UndoAction {
    Rename { from: VfsUri, to: VfsUri },
    Move { pairs: Vec<(VfsUri, VfsUri)> },
    Trash { original_names: Vec<String> },
    Created { uris: Vec<VfsUri> },
}

impl UndoAction {
    pub fn label(&self) -> String {
        match self {
            Self::Rename { from, to } => format!(
                "Renombrar {} → {}",
                to.file_name().unwrap_or(to.path()),
                from.file_name().unwrap_or(from.path())
            ),
            Self::Move { pairs } => format!("Deshacer movimiento de {} elemento(s)", pairs.len()),
            Self::Trash { original_names } => {
                format!(
                    "Restaurar {} elemento(s) de la papelera",
                    original_names.len()
                )
            }
            Self::Created { uris } => format!("Deshacer creación de {} elemento(s)", uris.len()),
        }
    }

    /// Convert into a `JobRequest` when applicable (Trash restore is handled via `TrashVfs`).
    pub fn into_reverse_requests(&self) -> Vec<JobRequest> {
        match self {
            Self::Rename { from, to } => vec![JobRequest::Rename {
                from: to.clone(),
                to: from.clone(),
            }],
            Self::Move { pairs } => pairs
                .iter()
                .filter_map(|(orig, moved)| {
                    orig.parent().map(|dest_dir| JobRequest::Move {
                        sources: vec![moved.clone()],
                        dest_dir,
                    })
                })
                .collect(),
            Self::Created { uris } => vec![JobRequest::Trash {
                targets: uris.clone(),
            }],
            Self::Trash { .. } => Vec::new(),
        }
    }
}

/// Bounded transactional Undo / Redo history stack.
#[derive(Debug, Default)]
pub struct UndoStack {
    undo: Vec<UndoAction>,
    redo: Vec<UndoAction>,
}

impl UndoStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, action: UndoAction) {
        self.redo.clear();
        self.undo.push(action);
        if self.undo.len() > MAX_UNDO_HISTORY {
            self.undo.remove(0);
        }
    }

    pub fn pop_undo(&mut self) -> Option<UndoAction> {
        let act = self.undo.pop()?;
        self.redo.push(act.clone());
        Some(act)
    }

    pub fn pop_redo(&mut self) -> Option<UndoAction> {
        let act = self.redo.pop()?;
        self.undo.push(act.clone());
        Some(act)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
