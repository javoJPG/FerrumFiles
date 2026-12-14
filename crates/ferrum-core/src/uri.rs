use crate::error::{FerrumError, Result};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// Supported VFS URI schemes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    File,
    Archive,
    Sftp,
    Smb,
    Trash,
    Custom(String),
}

impl Scheme {
    pub fn as_str(&self) -> &str {
        match self {
            Self::File => "file",
            Self::Archive => "archive",
            Self::Sftp => "sftp",
            Self::Smb => "smb",
            Self::Trash => "trash",
            Self::Custom(s) => s.as_str(),
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "file" => Self::File,
            "archive" => Self::Archive,
            "sftp" => Self::Sftp,
            "smb" => Self::Smb,
            "trash" => Self::Trash,
            other => Self::Custom(other.to_string()),
        }
    }
}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Virtual File System URI addressing local paths, archives, trash, and network shares.
///
/// Examples:
/// - `file:///home/user/Documents`
/// - `archive:///home/user/pack.zip!/folder/item.txt`
/// - `sftp://user@host:22/var/www`
/// - `smb://user@server/share/dir`
/// - `trash:///`
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VfsUri {
    scheme: Scheme,
    /// Optional `user@host:port` authority for network schemes (`sftp`, `smb`).
    authority: Option<String>,
    /// Normalized path component starting with `/` (or `archive_path!/inner_path` for archives).
    path: String,
}

impl VfsUri {
    pub fn new(scheme: Scheme, authority: Option<String>, path: impl Into<String>) -> Self {
        let mut p = path.into();
        if p.is_empty() {
            p = "/".to_string();
        } else if !p.starts_with('/') {
            p.insert(0, '/');
        }
        Self {
            scheme,
            authority,
            path: normalize_slashes(&p),
        }
    }

    /// Construct a `file://` URI from a local filesystem path.
    pub fn from_local_path(path: impl AsRef<Path>) -> Self {
        let p = path.as_ref().to_string_lossy().to_string();
        Self::new(Scheme::File, None, p)
    }

    /// Construct a `trash:///` URI.
    pub fn trash_root() -> Self {
        Self {
            scheme: Scheme::Trash,
            authority: None,
            path: "/".to_string(),
        }
    }

    /// Construct an `archive://` URI pointing inside a local archive file.
    pub fn from_archive(archive_path: impl AsRef<Path>, inner_path: &str) -> Self {
        let base = archive_path.as_ref().to_string_lossy();
        let inner = inner_path.trim_start_matches('/');
        let combined = if inner.is_empty() {
            format!("{base}!/")
        } else {
            format!("{base}!/{inner}")
        };
        Self::new(Scheme::Archive, None, combined)
    }

    /// Parse either a full URI (`scheme://...`) or a local path (`/home/...`, `~/...`).
    pub fn parse(input: &str) -> Result<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(FerrumError::InvalidUri {
                uri: input.to_string(),
                reason: "empty URI".to_string(),
            });
        }

        // Expand leading `~` for user ergonomics.
        if trimmed == "~" || trimmed.starts_with("~/") {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
            let rest = trimmed.strip_prefix('~').unwrap_or("");
            let full = format!("{home}{rest}");
            return Ok(Self::from_local_path(full));
        }

        if let Some((scheme_str, rest)) = trimmed.split_once("://") {
            let scheme = Scheme::parse(scheme_str);
            match scheme {
                Scheme::File | Scheme::Trash | Scheme::Archive => {
                    let decoded = percent_decode_str(rest).decode_utf8_lossy().to_string();
                    Ok(Self::new(scheme, None, decoded))
                }
                Scheme::Sftp | Scheme::Smb | Scheme::Custom(_) => {
                    let (auth, path) = match rest.find('/') {
                        Some(idx) => {
                            let a = &rest[..idx];
                            let p = &rest[idx..];
                            (
                                if a.is_empty() {
                                    None
                                } else {
                                    Some(a.to_string())
                                },
                                percent_decode_str(p).decode_utf8_lossy().to_string(),
                            )
                        }
                        None => (
                            if rest.is_empty() {
                                None
                            } else {
                                Some(rest.to_string())
                            },
                            "/".to_string(),
                        ),
                    };
                    Ok(Self::new(scheme, auth, path))
                }
            }
        } else if trimmed.starts_with('/') {
            Ok(Self::from_local_path(trimmed))
        } else {
            Err(FerrumError::InvalidUri {
                uri: input.to_string(),
                reason: "expected absolute path or scheme://...".to_string(),
            })
        }
    }

    pub fn scheme(&self) -> &Scheme {
        &self.scheme
    }

    pub fn authority(&self) -> Option<&str> {
        self.authority.as_deref()
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Return the local `PathBuf` if this URI uses the `file://` scheme.
    pub fn to_local_path(&self) -> Option<PathBuf> {
        if self.scheme == Scheme::File {
            Some(PathBuf::from(&self.path))
        } else {
            None
        }
    }

    /// For `archive://` URIs, split into `(archive_file_path, inner_path)`.
    pub fn archive_parts(&self) -> Option<(PathBuf, String)> {
        if self.scheme != Scheme::Archive {
            return None;
        }
        let (archive, inner) = self.path.split_once("!/")?;
        Some((
            PathBuf::from(archive),
            inner.trim_end_matches('/').to_string(),
        ))
    }

    /// Return the final component name of the URI.
    pub fn file_name(&self) -> Option<&str> {
        if let Some((_, inner)) = self.path.split_once("!/") {
            let trimmed = inner.trim_matches('/');
            if trimmed.is_empty() {
                return Path::new(self.path.split_once("!/")?.0)
                    .file_name()
                    .and_then(|s| s.to_str());
            }
            return trimmed.rsplit('/').next();
        }
        let trimmed = self.path.trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        trimmed.rsplit('/').next()
    }

    /// Join a child segment cleanly onto this URI.
    pub fn join(&self, child: &str) -> Self {
        let child = child.trim_matches('/');
        if child.is_empty() {
            return self.clone();
        }
        let new_path = if self.path.ends_with('/') {
            format!("{}{}", self.path, child)
        } else {
            format!("{}/{}", self.path, child)
        };
        Self {
            scheme: self.scheme.clone(),
            authority: self.authority.clone(),
            path: new_path,
        }
    }

    /// Return parent directory URI, or `None` if at filesystem root.
    pub fn parent(&self) -> Option<Self> {
        if self.scheme == Scheme::Archive
            && let Some((archive, inner)) = self.path.split_once("!/")
        {
            let trimmed = inner.trim_matches('/');
            if trimmed.is_empty() {
                // Step out of the archive back into its parent local folder.
                return Path::new(archive).parent().map(Self::from_local_path);
            }
            let parent_inner = match trimmed.rsplit_once('/') {
                Some((p, _)) => p,
                None => "",
            };
            return Some(Self::from_archive(archive, parent_inner));
        }

        let trimmed = self.path.trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        let parent_path = match trimmed.rsplit_once('/') {
            Some(("", _)) | None => "/".to_string(),
            Some((p, _)) => p.to_string(),
        };
        Some(Self {
            scheme: self.scheme.clone(),
            authority: self.authority.clone(),
            path: parent_path,
        })
    }

    /// Split into breadcrumb segments `(label, uri)` from root down to `self`.
    pub fn breadcrumbs(&self) -> Vec<(String, VfsUri)> {
        let mut crumbs = Vec::new();
        match self.scheme {
            Scheme::File => {
                crumbs.push(("/".to_string(), VfsUri::from_local_path("/")));
                let mut acc = String::new();
                for seg in self.path.split('/').filter(|s| !s.is_empty()) {
                    acc.push('/');
                    acc.push_str(seg);
                    crumbs.push((seg.to_string(), VfsUri::from_local_path(&acc)));
                }
            }
            Scheme::Trash => {
                crumbs.push(("Papelera".to_string(), VfsUri::trash_root()));
            }
            Scheme::Archive => {
                if let Some((archive_path, inner)) = self.archive_parts() {
                    if let Some(parent) = archive_path.parent() {
                        crumbs.extend(VfsUri::from_local_path(parent).breadcrumbs());
                    }
                    let archive_name = archive_path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "archivo".to_string());
                    crumbs.push((archive_name, VfsUri::from_archive(&archive_path, "")));
                    let mut acc = String::new();
                    for seg in inner.split('/').filter(|s| !s.is_empty()) {
                        if !acc.is_empty() {
                            acc.push('/');
                        }
                        acc.push_str(seg);
                        crumbs.push((seg.to_string(), VfsUri::from_archive(&archive_path, &acc)));
                    }
                }
            }
            _ => {
                let root_label = match &self.authority {
                    Some(auth) => format!("{}://{auth}", self.scheme),
                    None => format!("{}://", self.scheme),
                };
                crumbs.push((
                    root_label,
                    VfsUri::new(self.scheme.clone(), self.authority.clone(), "/"),
                ));
                let mut acc = String::new();
                for seg in self.path.split('/').filter(|s| !s.is_empty()) {
                    acc.push('/');
                    acc.push_str(seg);
                    crumbs.push((
                        seg.to_string(),
                        VfsUri::new(self.scheme.clone(), self.authority.clone(), &acc),
                    ));
                }
            }
        }
        crumbs
    }

    /// Human-readable display string (for local paths shows `/home/...`, otherwise full URI).
    pub fn display_string(&self) -> String {
        if self.scheme == Scheme::File {
            self.path.clone()
        } else {
            self.to_string()
        }
    }

    /// RFC-compliant percent-encoded `file://` URI string for FreeDesktop thumbnails & clipboard.
    pub fn to_encoded_uri(&self) -> String {
        let encoded_path: String = self
            .path
            .split('/')
            .map(|seg| utf8_percent_encode(seg, NON_ALPHANUMERIC).to_string())
            .collect::<Vec<_>>()
            .join("/");
        match &self.authority {
            Some(auth) => format!("{}://{auth}{encoded_path}", self.scheme),
            None => format!("{}://{encoded_path}", self.scheme),
        }
    }
}

impl fmt::Display for VfsUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.authority {
            Some(auth) => write!(f, "{}://{}{}", self.scheme, auth, self.path),
            None => write!(f, "{}://{}", self.scheme, self.path),
        }
    }
}

fn normalize_slashes(path: &str) -> String {
    if path == "/" {
        return "/".to_string();
    }
    let mut out = String::with_capacity(path.len());
    let mut prev_slash = false;
    for ch in path.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push('/');
                prev_slash = true;
            }
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    if out.len() > 1 && out.ends_with('/') && !out.ends_with("!/") {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_local_and_parent() {
        let uri = VfsUri::parse("/home/javo/Documentos/").unwrap();
        assert_eq!(uri.scheme(), &Scheme::File);
        assert_eq!(uri.path(), "/home/javo/Documentos");
        assert_eq!(uri.file_name(), Some("Documentos"));
        assert_eq!(uri.parent().unwrap().path(), "/home/javo");
        assert_eq!(uri.join("test.rs").path(), "/home/javo/Documentos/test.rs");
    }

    #[test]
    fn parse_sftp_uri() {
        let uri = VfsUri::parse("sftp://javo@192.168.1.10:2222/srv/data").unwrap();
        assert_eq!(uri.scheme(), &Scheme::Sftp);
        assert_eq!(uri.authority(), Some("javo@192.168.1.10:2222"));
        assert_eq!(uri.path(), "/srv/data");
        assert_eq!(uri.to_string(), "sftp://javo@192.168.1.10:2222/srv/data");
    }

    #[test]
    fn archive_uri_navigation() {
        let uri = VfsUri::from_archive("/tmp/demo.zip", "src/main.rs");
        assert_eq!(uri.file_name(), Some("main.rs"));
        let parent = uri.parent().unwrap();
        assert_eq!(parent, VfsUri::from_archive("/tmp/demo.zip", "src"));
        let root = parent.parent().unwrap();
        assert_eq!(root, VfsUri::from_archive("/tmp/demo.zip", ""));
        let outside = root.parent().unwrap();
        assert_eq!(outside, VfsUri::from_local_path("/tmp"));
    }

    #[test]
    fn breadcrumbs_local() {
        let uri = VfsUri::from_local_path("/home/javo/Documentos");
        let crumbs = uri.breadcrumbs();
        assert_eq!(crumbs.len(), 4);
        assert_eq!(crumbs[0].0, "/");
        assert_eq!(crumbs[3].0, "Documentos");
    }
}
