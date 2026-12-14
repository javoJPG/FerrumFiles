use crate::keyring::CredentialStore;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use ferrum_core::{
    DirStream, FerrumError, FileEntry, FileKind, Permissions, Result, Scheme, VfsBackend,
    VfsCapabilities, VfsUri,
};
use futures::StreamExt;
use russh::client;
use russh::keys::{PrivateKeyWithHashAlg, load_secret_key};
use russh_sftp::client::SftpSession;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

struct SshClientHandler;

impl client::Handler for SshClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &russh::keys::PublicKey,
    ) -> std::result::Result<bool, Self::Error> {
        // Host key verification hook (TOFU/known_hosts management planned for interactive dialog).
        Ok(true)
    }
}

/// Pure-Rust asynchronous SFTP VFS backend (`sftp://user@host:port/path`).
pub struct SftpVfs {
    creds: Arc<CredentialStore>,
    sessions: Mutex<HashMap<String, Arc<SftpSession>>>,
}

impl SftpVfs {
    pub fn new(creds: Arc<CredentialStore>) -> Self {
        Self {
            creds,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    async fn get_session(&self, uri: &VfsUri) -> Result<Arc<SftpSession>> {
        let authority = uri
            .authority()
            .ok_or_else(|| FerrumError::InvalidUri {
                uri: uri.to_string(),
                reason: "missing host in sftp:// URI".to_string(),
            })?
            .to_string();

        {
            let guard = self.sessions.lock().await;
            if let Some(existing) = guard.get(&authority) {
                return Ok(existing.clone());
            }
        }

        let (uri_user, host, port) = parse_authority(&authority, 22);
        let stored = self.creds.lookup(&format!("sftp://{authority}")).await;
        let username = stored
            .as_ref()
            .map(|c| c.username.clone())
            .filter(|u| !u.is_empty())
            .or(uri_user)
            .or_else(|| std::env::var("USER").ok())
            .unwrap_or_else(|| "root".to_string());

        let config = Arc::new(client::Config {
            inactivity_timeout: Some(std::time::Duration::from_secs(60)),
            ..Default::default()
        });

        let mut handle = tokio::time::timeout(
            std::time::Duration::from_secs(12),
            client::connect(config, (host.as_str(), port), SshClientHandler),
        )
        .await
        .map_err(|_| FerrumError::Network(format!("SFTP connection timeout to {host}:{port}")))?
        .map_err(|e| FerrumError::Network(format!("SFTP connect error: {e}")))?;

        let mut authenticated = false;

        // 1. Try explicit or default SSH keys (`~/.ssh/id_ed25519`, `~/.ssh/id_rsa`).
        let mut key_candidates: Vec<PathBuf> = Vec::new();
        if let Some(kp) = stored.as_ref().and_then(|c| c.key_path.as_ref()) {
            key_candidates.push(PathBuf::from(kp));
        }
        if let Ok(home) = std::env::var("HOME") {
            let ssh_dir = PathBuf::from(home).join(".ssh");
            key_candidates.push(ssh_dir.join("id_ed25519"));
            key_candidates.push(ssh_dir.join("id_rsa"));
        }

        for kp in key_candidates {
            if kp.is_file()
                && let Ok(key_pair) = load_secret_key(&kp, None)
            {
                let hash_alg = handle
                    .best_supported_rsa_hash()
                    .await
                    .ok()
                    .flatten()
                    .flatten();
                let key_with_alg = PrivateKeyWithHashAlg::new(Arc::new(key_pair), hash_alg);
                if let Ok(res) = handle.authenticate_publickey(&username, key_with_alg).await
                    && res.success()
                {
                    authenticated = true;
                    break;
                }
            }
        }

        // 2. Fall back to password authentication from keyring/session store.
        if !authenticated
            && let Some(pw) = stored.as_ref().and_then(|c| c.password.as_ref())
            && let Ok(res) = handle.authenticate_password(&username, pw).await
            && res.success()
        {
            authenticated = true;
        }

        if !authenticated {
            return Err(FerrumError::AuthRequired(format!("sftp://{authority}")));
        }

        let channel = handle
            .channel_open_session()
            .await
            .map_err(|e| FerrumError::Network(format!("SSH channel open failed: {e}")))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| FerrumError::Network(format!("SFTP subsystem failed: {e}")))?;

        let session = Arc::new(
            SftpSession::new(channel.into_stream())
                .await
                .map_err(|e| FerrumError::Network(format!("SFTP init failed: {e}")))?,
        );

        let mut guard = self.sessions.lock().await;
        guard.insert(authority, session.clone());
        Ok(session)
    }
}

pub(crate) fn parse_authority(authority: &str, default_port: u16) -> (Option<String>, String, u16) {
    let (user, host_port) = match authority.split_once('@') {
        Some((u, hp)) => (Some(u.to_string()), hp),
        None => (None, authority),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().unwrap_or(default_port)),
        None => (host_port.to_string(), default_port),
    };
    (user, host, port)
}

#[async_trait]
impl VfsBackend for SftpVfs {
    fn scheme(&self) -> Scheme {
        Scheme::Sftp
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
        let session = self.get_session(uri).await?;
        let dir = session
            .read_dir(uri.path())
            .await
            .map_err(|e| FerrumError::Network(format!("SFTP read_dir failed: {e}")))?;

        let entries: Vec<Result<FileEntry>> = dir
            .into_iter()
            .filter_map(|dent| {
                let name = dent.file_name();
                if name == "." || name == ".." {
                    return None;
                }
                let meta = dent.metadata();
                let is_dir = meta.is_dir();
                let kind = if is_dir {
                    FileKind::Directory
                } else if meta.is_symlink() {
                    FileKind::Symlink
                } else {
                    FileKind::File
                };
                let mime_type = if is_dir {
                    "inode/directory".to_string()
                } else {
                    mime_guess::from_path(&name)
                        .first_or_octet_stream()
                        .essence_str()
                        .to_string()
                };
                let extension = if is_dir {
                    None
                } else {
                    std::path::Path::new(&name)
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                };
                Some(Ok(FileEntry {
                    uri: uri.join(&name),
                    is_hidden: name.starts_with('.'),
                    name,
                    kind,
                    symlink_target_is_dir: false,
                    symlink_target: None,
                    size: meta.size.unwrap_or(0),
                    modified: meta
                        .mtime
                        .and_then(|ts| DateTime::from_timestamp(i64::from(ts), 0)),
                    created: None,
                    permissions: Permissions::new(meta.permissions.unwrap_or(0o644) & 0o7777),
                    mime_type,
                    extension,
                }))
            })
            .collect();

        Ok(futures::stream::iter(entries).boxed())
    }

    async fn stat(&self, uri: &VfsUri) -> Result<FileEntry> {
        let session = self.get_session(uri).await?;
        let meta = session
            .metadata(uri.path())
            .await
            .map_err(|e| FerrumError::NotFound(format!("{uri}: {e}")))?;
        let is_dir = meta.is_dir();
        let name = uri.file_name().unwrap_or("/").to_string();
        let mime_type = if is_dir {
            "inode/directory".to_string()
        } else {
            mime_guess::from_path(&name)
                .first_or_octet_stream()
                .essence_str()
                .to_string()
        };
        Ok(FileEntry {
            uri: uri.clone(),
            is_hidden: name.starts_with('.'),
            name,
            kind: if is_dir {
                FileKind::Directory
            } else {
                FileKind::File
            },
            symlink_target_is_dir: false,
            symlink_target: None,
            size: meta.size.unwrap_or(0),
            modified: meta
                .mtime
                .and_then(|ts| DateTime::<Utc>::from_timestamp(i64::from(ts), 0)),
            created: None,
            permissions: Permissions::new(meta.permissions.unwrap_or(0o644) & 0o7777),
            mime_type,
            extension: None,
        })
    }

    async fn open_read(&self, uri: &VfsUri) -> Result<Box<dyn AsyncRead + Send + Unpin + 'static>> {
        let session = self.get_session(uri).await?;
        let file = session
            .open(uri.path())
            .await
            .map_err(|e| FerrumError::Network(format!("SFTP open failed: {e}")))?;
        Ok(Box::new(file))
    }

    async fn open_write(
        &self,
        uri: &VfsUri,
    ) -> Result<Box<dyn AsyncWrite + Send + Unpin + 'static>> {
        let session = self.get_session(uri).await?;
        let file = session
            .create(uri.path())
            .await
            .map_err(|e| FerrumError::Network(format!("SFTP create failed: {e}")))?;
        Ok(Box::new(file))
    }

    async fn create_dir(&self, uri: &VfsUri) -> Result<()> {
        let session = self.get_session(uri).await?;
        session
            .create_dir(uri.path())
            .await
            .map_err(|e| FerrumError::Network(format!("SFTP mkdir failed: {e}")))
    }

    async fn rename(&self, from: &VfsUri, to: &VfsUri) -> Result<()> {
        let session = self.get_session(from).await?;
        session
            .rename(from.path(), to.path())
            .await
            .map_err(|e| FerrumError::Network(format!("SFTP rename failed: {e}")))
    }

    async fn remove(&self, uri: &VfsUri, _recursive: bool) -> Result<()> {
        let session = self.get_session(uri).await?;
        let meta = session
            .metadata(uri.path())
            .await
            .map_err(|e| FerrumError::Network(format!("SFTP stat failed: {e}")))?;
        if meta.is_dir() {
            session
                .remove_dir(uri.path())
                .await
                .map_err(|e| FerrumError::Network(format!("SFTP rmdir failed: {e}")))
        } else {
            session
                .remove_file(uri.path())
                .await
                .map_err(|e| FerrumError::Network(format!("SFTP rm failed: {e}")))
        }
    }
}
