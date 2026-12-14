use async_trait::async_trait;
use chrono::{DateTime, Utc};
use ferrum_core::{
    DirStream, FerrumError, FileEntry, FileKind, Permissions, Result, Scheme, VfsBackend,
    VfsCapabilities, VfsUri,
};
use futures::StreamExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::CancellationToken;

/// Local POSIX / Linux filesystem backend.
#[derive(Debug, Default, Clone)]
pub struct LocalVfs;

impl LocalVfs {
    pub fn new() -> Self {
        Self
    }

    /// Build a `FileEntry` from a local filesystem path without following symlinks at the leaf,
    /// while checking whether a symlink targets a directory.
    pub fn entry_from_path_sync(path: &Path) -> Result<FileEntry> {
        let meta = std::fs::symlink_metadata(path)
            .map_err(|e| FerrumError::from_io_with_path(e, path.display().to_string()))?;

        let ft = meta.file_type();
        let kind = if ft.is_dir() {
            FileKind::Directory
        } else if ft.is_file() {
            FileKind::File
        } else if ft.is_symlink() {
            FileKind::Symlink
        } else if ft.is_fifo() {
            FileKind::Pipe
        } else if ft.is_socket() {
            FileKind::Socket
        } else if ft.is_block_device() {
            FileKind::BlockDevice
        } else if ft.is_char_device() {
            FileKind::CharDevice
        } else {
            FileKind::Other
        };

        let (symlink_target, symlink_target_is_dir, effective_size) = if ft.is_symlink() {
            let target = std::fs::read_link(path)
                .ok()
                .map(|p| p.to_string_lossy().to_string());
            let target_meta = std::fs::metadata(path).ok();
            let is_dir = target_meta.as_ref().is_some_and(|m| m.is_dir());
            let sz = target_meta.map_or(meta.len(), |m| m.len());
            (target, is_dir, sz)
        } else {
            (None, false, meta.len())
        };

        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());

        let is_hidden = name.starts_with('.');
        let extension = if kind == FileKind::Directory || symlink_target_is_dir {
            None
        } else {
            path.extension().map(|e| e.to_string_lossy().to_lowercase())
        };

        let mime_type = if kind == FileKind::Directory || symlink_target_is_dir {
            "inode/directory".to_string()
        } else {
            detect_mime(path)
        };

        let modified = meta.modified().ok().map(DateTime::<Utc>::from);
        let created = meta.created().ok().map(DateTime::<Utc>::from);
        let permissions = Permissions::new(meta.permissions().mode() & 0o7777);

        Ok(FileEntry {
            uri: VfsUri::from_local_path(path),
            name,
            kind,
            symlink_target_is_dir,
            symlink_target,
            size: effective_size,
            modified,
            created,
            permissions,
            is_hidden,
            mime_type,
            extension,
        })
    }

    /// Check whether two local paths reside on the same block device (fast atomic `rename` possible).
    pub fn same_device(a: &Path, b: &Path) -> bool {
        let dev_a = std::fs::symlink_metadata(a).ok().map(|m| m.dev());
        let parent_b = b.parent().unwrap_or(b);
        let dev_b = std::fs::symlink_metadata(parent_b).ok().map(|m| m.dev());
        matches!((dev_a, dev_b), (Some(da), Some(db)) if da == db)
    }

    fn require_local(uri: &VfsUri) -> Result<PathBuf> {
        uri.to_local_path()
            .ok_or_else(|| FerrumError::UnsupportedScheme(uri.scheme().to_string()))
    }
}

fn detect_mime(path: &Path) -> String {
    if let Some(guess) = mime_guess::from_path(path).first() {
        return guess.essence_str().to_string();
    }
    // Lightweight magic-byte fallback only for files without recognized extension.
    if let Ok(Some(kind)) = infer::get_from_path(path) {
        return kind.mime_type().to_string();
    }
    "application/octet-stream".to_string()
}

#[async_trait]
impl VfsBackend for LocalVfs {
    fn scheme(&self) -> Scheme {
        Scheme::File
    }

    fn capabilities(&self) -> VfsCapabilities {
        VfsCapabilities {
            readable: true,
            writable: true,
            trashable: true,
            watchable: true,
            rename_fast: true,
        }
    }

    async fn list_dir(&self, uri: &VfsUri, cancel: CancellationToken) -> Result<DirStream> {
        let path = Self::require_local(uri)?;
        let meta = tokio::fs::metadata(&path)
            .await
            .map_err(|e| FerrumError::from_io_with_path(e, path.display().to_string()))?;
        if !meta.is_dir() {
            return Err(FerrumError::NotADirectory(path.display().to_string()));
        }

        let (tx, rx) = tokio::sync::mpsc::channel::<Result<FileEntry>>(256);

        tokio::task::spawn_blocking(move || {
            let read_dir = match std::fs::read_dir(&path) {
                Ok(rd) => rd,
                Err(e) => {
                    let _ = tx.blocking_send(Err(FerrumError::from_io_with_path(
                        e,
                        path.display().to_string(),
                    )));
                    return;
                }
            };

            for item in read_dir {
                if cancel.is_cancelled() {
                    let _ = tx.blocking_send(Err(FerrumError::Cancelled));
                    break;
                }
                match item {
                    Ok(dir_entry) => {
                        let entry_path = dir_entry.path();
                        let res = LocalVfs::entry_from_path_sync(&entry_path);
                        if tx.blocking_send(res).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        if tx.blocking_send(Err(FerrumError::Io(e))).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let stream = futures::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        Ok(stream.boxed())
    }

    async fn stat(&self, uri: &VfsUri) -> Result<FileEntry> {
        let path = Self::require_local(uri)?;
        tokio::task::spawn_blocking(move || LocalVfs::entry_from_path_sync(&path))
            .await
            .map_err(|e| FerrumError::Other(e.to_string()))?
    }

    async fn open_read(&self, uri: &VfsUri) -> Result<Box<dyn AsyncRead + Send + Unpin + 'static>> {
        let path = Self::require_local(uri)?;
        let file = tokio::fs::File::open(&path)
            .await
            .map_err(|e| FerrumError::from_io_with_path(e, path.display().to_string()))?;
        Ok(Box::new(file))
    }

    async fn open_write(
        &self,
        uri: &VfsUri,
    ) -> Result<Box<dyn AsyncWrite + Send + Unpin + 'static>> {
        let path = Self::require_local(uri)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| FerrumError::from_io_with_path(e, parent.display().to_string()))?;
        }
        let file = tokio::fs::File::create(&path)
            .await
            .map_err(|e| FerrumError::from_io_with_path(e, path.display().to_string()))?;
        Ok(Box::new(file))
    }

    async fn create_dir(&self, uri: &VfsUri) -> Result<()> {
        let path = Self::require_local(uri)?;
        tokio::fs::create_dir_all(&path)
            .await
            .map_err(|e| FerrumError::from_io_with_path(e, path.display().to_string()))
    }

    async fn rename(&self, from: &VfsUri, to: &VfsUri) -> Result<()> {
        let src = Self::require_local(from)?;
        let dst = Self::require_local(to)?;
        tokio::fs::rename(&src, &dst)
            .await
            .map_err(|e| FerrumError::from_io_with_path(e, src.display().to_string()))
    }

    async fn remove(&self, uri: &VfsUri, recursive: bool) -> Result<()> {
        let path = Self::require_local(uri)?;
        let meta = tokio::fs::symlink_metadata(&path)
            .await
            .map_err(|e| FerrumError::from_io_with_path(e, path.display().to_string()))?;
        if meta.file_type().is_dir() {
            if recursive {
                tokio::fs::remove_dir_all(&path).await
            } else {
                tokio::fs::remove_dir(&path).await
            }
        } else {
            tokio::fs::remove_file(&path).await
        }
        .map_err(|e| FerrumError::from_io_with_path(e, path.display().to_string()))
    }

    async fn trash(&self, uri: &VfsUri) -> Result<()> {
        let path = Self::require_local(uri)?;
        tokio::task::spawn_blocking(move || {
            trash::delete(&path).map_err(|e| FerrumError::System(format!("trash error: {e}")))
        })
        .await
        .map_err(|e| FerrumError::Other(e.to_string()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use tempfile::tempdir;

    #[tokio::test]
    async fn local_vfs_crud_and_list() {
        let dir = tempdir().unwrap();
        let vfs = LocalVfs::new();
        let root_uri = VfsUri::from_local_path(dir.path());

        let sub = root_uri.join("docs");
        vfs.create_dir(&sub).await.unwrap();

        let file_uri = sub.join("hello.txt");
        {
            use tokio::io::AsyncWriteExt;
            let mut w = vfs.open_write(&file_uri).await.unwrap();
            w.write_all(b"ferrum rocks").await.unwrap();
            w.flush().await.unwrap();
        }

        let stat = vfs.stat(&file_uri).await.unwrap();
        assert_eq!(stat.name, "hello.txt");
        assert_eq!(stat.size, 12);
        assert_eq!(stat.mime_type, "text/plain");

        let mut stream = vfs.list_dir(&sub, CancellationToken::new()).await.unwrap();
        let mut items = Vec::new();
        while let Some(item) = stream.next().await {
            items.push(item.unwrap());
        }
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "hello.txt");

        let renamed = sub.join("renamed.txt");
        vfs.rename(&file_uri, &renamed).await.unwrap();
        assert!(vfs.exists(&renamed).await);
        assert!(!vfs.exists(&file_uri).await);

        // Cancelled listing must return Err(Cancelled), never Ok(partial/empty).
        let mut router = ferrum_core::VfsRouter::new();
        router.register(std::sync::Arc::new(LocalVfs::new()));
        let cancel = CancellationToken::new();
        cancel.cancel();
        let res = router.list_dir_vec(&sub, cancel).await;
        assert!(matches!(res, Err(FerrumError::Cancelled)));

        vfs.remove(&sub, true).await.unwrap();
        assert!(!vfs.exists(&sub).await);
    }
}
