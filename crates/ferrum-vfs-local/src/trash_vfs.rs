use async_trait::async_trait;
use chrono::{DateTime, Utc};
use ferrum_core::{
    DirStream, FerrumError, FileEntry, FileKind, Permissions, Result, Scheme, VfsBackend,
    VfsCapabilities, VfsUri,
};
use futures::StreamExt;
use std::path::PathBuf;
use tokio::io::AsyncRead;
use tokio_util::sync::CancellationToken;

/// Metadata for an item inside the FreeDesktop Trash (`trash:///`).
#[derive(Debug, Clone)]
pub struct TrashItemInfo {
    pub id: String,
    pub name: String,
    pub original_path: PathBuf,
    pub deleted_at: Option<DateTime<Utc>>,
}

/// FreeDesktop Trash (`trash:///`) VFS backend supporting listing, restoring, and purging.
#[derive(Debug, Default, Clone)]
pub struct TrashVfs;

impl TrashVfs {
    pub fn new() -> Self {
        Self
    }

    /// List all items currently in the user's XDG Trash.
    pub async fn list_trash_items(&self) -> Result<Vec<TrashItemInfo>> {
        tokio::task::spawn_blocking(|| {
            let items = trash::os_limited::list()
                .map_err(|e| FerrumError::System(format!("failed to list trash: {e}")))?;
            Ok(items
                .into_iter()
                .map(|it| TrashItemInfo {
                    id: it.id.to_string_lossy().to_string(),
                    name: it.name.to_string_lossy().to_string(),
                    original_path: it.original_path(),
                    deleted_at: DateTime::from_timestamp(it.time_deleted, 0),
                })
                .collect())
        })
        .await
        .map_err(|e| FerrumError::Other(e.to_string()))?
    }

    /// Restore a trashed item by its `trash://` name or ID back to its original path.
    pub async fn restore_by_name(&self, name: &str) -> Result<PathBuf> {
        let target = name.to_string();
        tokio::task::spawn_blocking(move || {
            let items = trash::os_limited::list()
                .map_err(|e| FerrumError::System(format!("failed to list trash: {e}")))?;
            let found = items
                .into_iter()
                .find(|it| it.name.to_string_lossy() == target || it.id.to_string_lossy() == target)
                .ok_or_else(|| FerrumError::NotFound(format!("trash:///{target}")))?;
            let orig = found.original_path();
            trash::os_limited::restore_all([found])
                .map_err(|e| FerrumError::System(format!("failed to restore from trash: {e}")))?;
            Ok(orig)
        })
        .await
        .map_err(|e| FerrumError::Other(e.to_string()))?
    }

    /// Empty all items from the XDG Trash permanently.
    pub async fn empty_trash(&self) -> Result<usize> {
        tokio::task::spawn_blocking(|| {
            let items = trash::os_limited::list()
                .map_err(|e| FerrumError::System(format!("failed to list trash: {e}")))?;
            let count = items.len();
            if count > 0 {
                trash::os_limited::purge_all(items)
                    .map_err(|e| FerrumError::System(format!("failed to empty trash: {e}")))?;
            }
            Ok(count)
        })
        .await
        .map_err(|e| FerrumError::Other(e.to_string()))?
    }
}

#[async_trait]
impl VfsBackend for TrashVfs {
    fn scheme(&self) -> Scheme {
        Scheme::Trash
    }

    fn capabilities(&self) -> VfsCapabilities {
        VfsCapabilities {
            readable: true,
            writable: false,
            trashable: false,
            watchable: false,
            rename_fast: false,
        }
    }

    async fn list_dir(&self, _uri: &VfsUri, _cancel: CancellationToken) -> Result<DirStream> {
        let items = self.list_trash_items().await?;
        let entries: Vec<Result<FileEntry>> = items
            .into_iter()
            .map(|it| {
                let kind = if it.original_path.extension().is_none() && it.name.find('.').is_none()
                {
                    FileKind::Other
                } else {
                    FileKind::File
                };
                Ok(FileEntry {
                    uri: VfsUri::new(Scheme::Trash, None, format!("/{}", it.name)),
                    name: it.name,
                    kind,
                    symlink_target_is_dir: false,
                    symlink_target: Some(it.original_path.to_string_lossy().to_string()),
                    size: 0,
                    modified: it.deleted_at,
                    created: None,
                    permissions: Permissions::default(),
                    is_hidden: false,
                    mime_type: "application/x-trash-item".to_string(),
                    extension: None,
                })
            })
            .collect();
        Ok(futures::stream::iter(entries).boxed())
    }

    async fn stat(&self, uri: &VfsUri) -> Result<FileEntry> {
        if uri.path() == "/" {
            return Ok(FileEntry {
                uri: VfsUri::trash_root(),
                name: "Papelera".to_string(),
                kind: FileKind::Directory,
                symlink_target_is_dir: false,
                symlink_target: None,
                size: 0,
                modified: None,
                created: None,
                permissions: Permissions::default(),
                is_hidden: false,
                mime_type: "inode/directory".to_string(),
                extension: None,
            });
        }
        let target = uri.file_name().unwrap_or_default().to_string();
        let items = self.list_trash_items().await?;
        let found = items
            .into_iter()
            .find(|i| i.name == target)
            .ok_or_else(|| FerrumError::NotFound(uri.to_string()))?;
        Ok(FileEntry {
            uri: uri.clone(),
            name: found.name,
            kind: FileKind::File,
            symlink_target_is_dir: false,
            symlink_target: Some(found.original_path.to_string_lossy().to_string()),
            size: 0,
            modified: found.deleted_at,
            created: None,
            permissions: Permissions::default(),
            is_hidden: false,
            mime_type: "application/x-trash-item".to_string(),
            extension: None,
        })
    }

    async fn open_read(&self, uri: &VfsUri) -> Result<Box<dyn AsyncRead + Send + Unpin + 'static>> {
        Err(FerrumError::UnsupportedOperation(format!(
            "restore {uri} before reading"
        )))
    }

    async fn remove(&self, uri: &VfsUri, _recursive: bool) -> Result<()> {
        let target = uri.file_name().unwrap_or_default().to_string();
        tokio::task::spawn_blocking(move || {
            let items = trash::os_limited::list()
                .map_err(|e| FerrumError::System(format!("failed to list trash: {e}")))?;
            let found = items
                .into_iter()
                .find(|it| it.name.to_string_lossy() == target)
                .ok_or_else(|| FerrumError::NotFound(format!("trash:///{target}")))?;
            trash::os_limited::purge_all([found])
                .map_err(|e| FerrumError::System(format!("failed to purge trash item: {e}")))
        })
        .await
        .map_err(|e| FerrumError::Other(e.to_string()))?
    }
}
