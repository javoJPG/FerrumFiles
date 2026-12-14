use crate::entry::FileEntry;
use crate::error::{FerrumError, Result};
use crate::uri::{Scheme, VfsUri};
use async_trait::async_trait;
use futures::stream::BoxStream;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::CancellationToken;

/// Stream of directory entries emitted in batches or individually.
pub type DirStream = BoxStream<'static, Result<FileEntry>>;

/// Capabilities advertised by a VFS backend.
#[derive(Debug, Clone, Copy, Default)]
pub struct VfsCapabilities {
    pub readable: bool,
    pub writable: bool,
    pub trashable: bool,
    pub watchable: bool,
    pub rename_fast: bool,
}

/// Core abstraction implemented by every storage backend (local, archive, SFTP, SMB, trash).
#[async_trait]
pub trait VfsBackend: Send + Sync {
    fn scheme(&self) -> Scheme;

    fn capabilities(&self) -> VfsCapabilities;

    /// List directory entries as a cancellable stream.
    async fn list_dir(&self, uri: &VfsUri, cancel: CancellationToken) -> Result<DirStream>;

    /// Fetch metadata for a single URI.
    async fn stat(&self, uri: &VfsUri) -> Result<FileEntry>;

    /// Check whether a URI exists.
    async fn exists(&self, uri: &VfsUri) -> bool {
        self.stat(uri).await.is_ok()
    }

    /// Open a file for streaming asynchronous reading.
    async fn open_read(&self, uri: &VfsUri) -> Result<Box<dyn AsyncRead + Send + Unpin + 'static>>;

    /// Create or truncate a file for streaming asynchronous writing.
    async fn open_write(
        &self,
        uri: &VfsUri,
    ) -> Result<Box<dyn AsyncWrite + Send + Unpin + 'static>> {
        Err(FerrumError::UnsupportedOperation(format!(
            "write not supported for {}",
            uri.scheme()
        )))
    }

    async fn create_dir(&self, uri: &VfsUri) -> Result<()> {
        Err(FerrumError::UnsupportedOperation(format!(
            "mkdir not supported for {}",
            uri.scheme()
        )))
    }

    async fn rename(&self, from: &VfsUri, to: &VfsUri) -> Result<()> {
        Err(FerrumError::UnsupportedOperation(format!(
            "rename not supported from {} to {}",
            from.scheme(),
            to.scheme()
        )))
    }

    async fn remove(&self, uri: &VfsUri, recursive: bool) -> Result<()> {
        let _ = recursive;
        Err(FerrumError::UnsupportedOperation(format!(
            "remove not supported for {}",
            uri.scheme()
        )))
    }

    async fn trash(&self, uri: &VfsUri) -> Result<()> {
        Err(FerrumError::UnsupportedOperation(format!(
            "trash not supported for {}",
            uri.scheme()
        )))
    }
}

/// Routes VFS operations to the registered backend matching a URI's scheme.
#[derive(Default)]
pub struct VfsRouter {
    backends: HashMap<Scheme, Arc<dyn VfsBackend>>,
}

impl VfsRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, backend: Arc<dyn VfsBackend>) {
        self.backends.insert(backend.scheme(), backend);
    }

    pub fn backend_for(&self, uri: &VfsUri) -> Result<Arc<dyn VfsBackend>> {
        self.backends
            .get(uri.scheme())
            .cloned()
            .ok_or_else(|| FerrumError::UnsupportedScheme(uri.scheme().to_string()))
    }

    pub async fn list_dir_vec(
        &self,
        uri: &VfsUri,
        cancel: CancellationToken,
    ) -> Result<Vec<FileEntry>> {
        use futures::StreamExt;
        if cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }
        let backend = self.backend_for(uri)?;
        let mut stream = backend.list_dir(uri, cancel.clone()).await?;
        let mut items = Vec::new();
        while let Some(item) = stream.next().await {
            if cancel.is_cancelled() {
                return Err(FerrumError::Cancelled);
            }
            match item {
                Ok(entry) => items.push(entry),
                Err(FerrumError::Cancelled) => return Err(FerrumError::Cancelled),
                Err(_) => {}
            }
        }
        if cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }
        Ok(items)
    }

    pub async fn stat(&self, uri: &VfsUri) -> Result<FileEntry> {
        self.backend_for(uri)?.stat(uri).await
    }

    pub async fn exists(&self, uri: &VfsUri) -> bool {
        match self.backend_for(uri) {
            Ok(b) => b.exists(uri).await,
            Err(_) => false,
        }
    }
}
