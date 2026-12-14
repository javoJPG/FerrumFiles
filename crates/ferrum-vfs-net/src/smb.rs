use crate::keyring::CredentialStore;
use crate::sftp::parse_authority;
use async_trait::async_trait;
use ferrum_core::{
    DirStream, FerrumError, FileEntry, FileKind, Permissions, Result, Scheme, VfsBackend,
    VfsCapabilities, VfsUri,
};
use futures::StreamExt;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::CancellationToken;

/// Pure-Rust asynchronous SMB2/SMB3 VFS backend (`smb://user@host/share/path`).
pub struct SmbVfs {
    creds: Arc<CredentialStore>,
}

impl SmbVfs {
    pub fn new(creds: Arc<CredentialStore>) -> Self {
        Self { creds }
    }

    async fn connect(&self, uri: &VfsUri) -> Result<smb2::SmbClient> {
        let authority = uri
            .authority()
            .ok_or_else(|| FerrumError::InvalidUri {
                uri: uri.to_string(),
                reason: "missing host in smb:// URI".to_string(),
            })?
            .to_string();

        let (uri_user, host, port) = parse_authority(&authority, 445);
        let stored = self.creds.lookup(&format!("smb://{authority}")).await;
        let username = stored
            .as_ref()
            .map(|c| c.username.clone())
            .or(uri_user)
            .unwrap_or_default();
        let password = stored
            .as_ref()
            .and_then(|c| c.password.clone())
            .unwrap_or_default();

        let addr = format!("{host}:{port}");
        smb2::connect(&addr, &username, &password)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB connect error ({addr}): {e}")))
    }

    /// Split `/ShareName/sub/dir` into `(share, inner_path)`.
    fn split_share_path(uri: &VfsUri) -> (Option<String>, String) {
        let trimmed = uri.path().trim_matches('/');
        if trimmed.is_empty() {
            return (None, String::new());
        }
        match trimmed.split_once('/') {
            Some((share, rest)) => (Some(share.to_string()), rest.replace('/', "\\")),
            None => (Some(trimmed.to_string()), String::new()),
        }
    }
}

/// AsyncWrite adapter buffering SMB uploads and flushing cleanly on `poll_shutdown`.
struct SmbUploadWriter {
    buffer: Vec<u8>,
    uri: VfsUri,
    creds: Arc<CredentialStore>,
    flushed: bool,
}

impl AsyncWrite for SmbUploadWriter {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.buffer.extend_from_slice(buf);
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.flushed {
            return Poll::Ready(Ok(()));
        }
        self.flushed = true;
        let data = std::mem::take(&mut self.buffer);
        let uri = self.uri.clone();
        let creds = self.creds.clone();
        // Perform the SMB write on the tokio runtime cleanly.
        let handle = tokio::runtime::Handle::current();
        let res = tokio::task::block_in_place(|| {
            handle.block_on(async move {
                let vfs = SmbVfs::new(creds);
                let (Some(share_name), inner) = SmbVfs::split_share_path(&uri) else {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "missing SMB share name",
                    ));
                };
                let mut client = vfs
                    .connect(&uri)
                    .await
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
                let tree = client
                    .connect_share(&share_name)
                    .await
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
                client
                    .write_file(&tree, &inner, &data)
                    .await
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
                Ok(())
            })
        });
        Poll::Ready(res)
    }
}

#[async_trait]
impl VfsBackend for SmbVfs {
    fn scheme(&self) -> Scheme {
        Scheme::Smb
    }

    fn capabilities(&self) -> VfsCapabilities {
        VfsCapabilities {
            readable: true,
            writable: true,
            trashable: false,
            watchable: false,
            rename_fast: true,
        }
    }

    async fn list_dir(&self, uri: &VfsUri, _cancel: CancellationToken) -> Result<DirStream> {
        let mut client = self.connect(uri).await?;
        let (share_opt, inner) = Self::split_share_path(uri);

        if let Some(share_name) = share_opt {
            let mut tree = client
                .connect_share(&share_name)
                .await
                .map_err(|e| FerrumError::Network(format!("SMB share '{share_name}': {e}")))?;
            let entries = client
                .list_directory(&mut tree, &inner)
                .await
                .map_err(|e| FerrumError::Network(format!("SMB list_directory: {e}")))?;

            let mapped: Vec<Result<FileEntry>> = entries
                .into_iter()
                .filter(|e| e.name != "." && e.name != "..")
                .map(|e| {
                    let mime_type = if e.is_directory {
                        "inode/directory".to_string()
                    } else {
                        mime_guess::from_path(&e.name)
                            .first_or_octet_stream()
                            .essence_str()
                            .to_string()
                    };
                    let extension = if e.is_directory {
                        None
                    } else {
                        std::path::Path::new(&e.name)
                            .extension()
                            .map(|ex| ex.to_string_lossy().to_lowercase())
                    };
                    Ok(FileEntry {
                        uri: uri.join(&e.name),
                        is_hidden: e.name.starts_with('.'),
                        name: e.name,
                        kind: if e.is_directory {
                            FileKind::Directory
                        } else {
                            FileKind::File
                        },
                        symlink_target_is_dir: false,
                        symlink_target: None,
                        size: e.size,
                        modified: None,
                        created: None,
                        permissions: Permissions::new(0o644),
                        mime_type,
                        extension,
                    })
                })
                .collect();
            Ok(futures::stream::iter(mapped).boxed())
        } else {
            let shares = client
                .list_shares()
                .await
                .map_err(|e| FerrumError::Network(format!("SMB list_shares: {e}")))?;
            let mapped: Vec<Result<FileEntry>> = shares
                .into_iter()
                .filter(|s| !s.name.ends_with('$'))
                .map(|s| {
                    Ok(FileEntry {
                        uri: uri.join(&s.name),
                        name: s.name,
                        kind: FileKind::Directory,
                        symlink_target_is_dir: false,
                        symlink_target: None,
                        size: 0,
                        modified: None,
                        created: None,
                        permissions: Permissions::new(0o755),
                        is_hidden: false,
                        mime_type: "inode/directory".to_string(),
                        extension: None,
                    })
                })
                .collect();
            Ok(futures::stream::iter(mapped).boxed())
        }
    }

    async fn stat(&self, uri: &VfsUri) -> Result<FileEntry> {
        let (share_opt, inner) = Self::split_share_path(uri);
        let Some(share_name) = share_opt else {
            return Ok(FileEntry {
                uri: uri.clone(),
                name: uri.authority().unwrap_or("smb").to_string(),
                kind: FileKind::Directory,
                symlink_target_is_dir: false,
                symlink_target: None,
                size: 0,
                modified: None,
                created: None,
                permissions: Permissions::new(0o755),
                is_hidden: false,
                mime_type: "inode/directory".to_string(),
                extension: None,
            });
        };

        if inner.is_empty() {
            return Ok(FileEntry {
                uri: uri.clone(),
                name: share_name,
                kind: FileKind::Directory,
                symlink_target_is_dir: false,
                symlink_target: None,
                size: 0,
                modified: None,
                created: None,
                permissions: Permissions::new(0o755),
                is_hidden: false,
                mime_type: "inode/directory".to_string(),
                extension: None,
            });
        }

        let mut client = self.connect(uri).await?;
        let mut tree = client
            .connect_share(&share_name)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB share '{share_name}': {e}")))?;
        let info = client
            .stat(&mut tree, &inner)
            .await
            .map_err(|e| FerrumError::NotFound(format!("{uri}: {e}")))?;
        let name = uri.file_name().unwrap_or(&share_name).to_string();
        Ok(FileEntry {
            uri: uri.clone(),
            is_hidden: name.starts_with('.'),
            name,
            kind: if info.is_directory {
                FileKind::Directory
            } else {
                FileKind::File
            },
            symlink_target_is_dir: false,
            symlink_target: None,
            size: info.size,
            modified: None,
            created: None,
            permissions: Permissions::new(0o644),
            mime_type: if info.is_directory {
                "inode/directory".to_string()
            } else {
                "application/octet-stream".to_string()
            },
            extension: None,
        })
    }

    async fn open_read(&self, uri: &VfsUri) -> Result<Box<dyn AsyncRead + Send + Unpin + 'static>> {
        let (Some(share_name), inner) = Self::split_share_path(uri) else {
            return Err(FerrumError::InvalidUri {
                uri: uri.to_string(),
                reason: "expected smb://host/share/file".to_string(),
            });
        };
        let mut client = self.connect(uri).await?;
        let mut tree = client
            .connect_share(&share_name)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB connect_share: {e}")))?;
        let bytes = client
            .read_file(&mut tree, &inner)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB read_file: {e}")))?;
        Ok(Box::new(std::io::Cursor::new(bytes)))
    }

    async fn open_write(
        &self,
        uri: &VfsUri,
    ) -> Result<Box<dyn AsyncWrite + Send + Unpin + 'static>> {
        Ok(Box::new(SmbUploadWriter {
            buffer: Vec::new(),
            uri: uri.clone(),
            creds: self.creds.clone(),
            flushed: false,
        }))
    }

    async fn create_dir(&self, uri: &VfsUri) -> Result<()> {
        let (Some(share_name), inner) = Self::split_share_path(uri) else {
            return Err(FerrumError::InvalidUri {
                uri: uri.to_string(),
                reason: "missing share name".to_string(),
            });
        };
        let mut client = self.connect(uri).await?;
        let tree = client
            .connect_share(&share_name)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB connect_share: {e}")))?;
        client
            .create_directory(&tree, &inner)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB mkdir: {e}")))
    }

    async fn rename(&self, from: &VfsUri, to: &VfsUri) -> Result<()> {
        let (Some(share_name), src) = Self::split_share_path(from) else {
            return Err(FerrumError::InvalidUri {
                uri: from.to_string(),
                reason: "missing share name".to_string(),
            });
        };
        let (_, dst) = Self::split_share_path(to);
        let mut client = self.connect(from).await?;
        let tree = client
            .connect_share(&share_name)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB connect_share: {e}")))?;
        client
            .rename(&tree, &src, &dst)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB rename: {e}")))
    }

    async fn remove(&self, uri: &VfsUri, _recursive: bool) -> Result<()> {
        let (Some(share_name), inner) = Self::split_share_path(uri) else {
            return Err(FerrumError::InvalidUri {
                uri: uri.to_string(),
                reason: "missing share name".to_string(),
            });
        };
        let mut client = self.connect(uri).await?;
        let mut tree = client
            .connect_share(&share_name)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB connect_share: {e}")))?;
        let info = client
            .stat(&mut tree, &inner)
            .await
            .map_err(|e| FerrumError::Network(format!("SMB stat: {e}")))?;
        if info.is_directory {
            client
                .delete_directory(&tree, &inner)
                .await
                .map_err(|e| FerrumError::Network(format!("SMB rmdir: {e}")))
        } else {
            client
                .delete_file(&tree, &inner)
                .await
                .map_err(|e| FerrumError::Network(format!("SMB delete: {e}")))
        }
    }
}
