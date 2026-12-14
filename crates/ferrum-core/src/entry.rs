use crate::uri::VfsUri;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Classification of a filesystem entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileKind {
    Directory,
    File,
    Symlink,
    Pipe,
    Socket,
    BlockDevice,
    CharDevice,
    Other,
}

impl FileKind {
    pub fn is_dir(&self) -> bool {
        matches!(self, Self::Directory)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Directory => "Carpeta",
            Self::File => "Archivo",
            Self::Symlink => "Enlace",
            Self::Pipe => "Tubería",
            Self::Socket => "Socket",
            Self::BlockDevice => "Bloque",
            Self::CharDevice => "Dispositivo",
            Self::Other => "Otro",
        }
    }
}

/// Unix permission bits representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Permissions {
    pub mode: u32,
}

impl Permissions {
    pub fn new(mode: u32) -> Self {
        Self { mode }
    }

    pub fn is_executable(&self) -> bool {
        (self.mode & 0o111) != 0
    }

    pub fn to_rwx_string(&self) -> String {
        let m = self.mode;
        let bits = [
            (0o400, 'r'),
            (0o200, 'w'),
            (0o100, 'x'),
            (0o040, 'r'),
            (0o020, 'w'),
            (0o010, 'x'),
            (0o004, 'r'),
            (0o002, 'w'),
            (0o001, 'x'),
        ];
        bits.iter()
            .map(|(mask, ch)| if (m & mask) != 0 { *ch } else { '-' })
            .collect()
    }
}

/// Normalized metadata for a single file or directory entry across any VFS backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub uri: VfsUri,
    pub name: String,
    pub kind: FileKind,
    /// Effective kind if this entry is a symlink pointing to a directory.
    pub symlink_target_is_dir: bool,
    pub symlink_target: Option<String>,
    pub size: u64,
    pub modified: Option<DateTime<Utc>>,
    pub created: Option<DateTime<Utc>>,
    pub permissions: Permissions,
    pub is_hidden: bool,
    pub mime_type: String,
    pub extension: Option<String>,
}

impl FileEntry {
    pub fn is_traversable_dir(&self) -> bool {
        self.kind == FileKind::Directory || self.symlink_target_is_dir
    }

    pub fn is_archive(&self) -> bool {
        if self.is_traversable_dir() {
            return false;
        }
        let lower = self.name.to_ascii_lowercase();
        lower.ends_with(".zip")
            || lower.ends_with(".tar")
            || lower.ends_with(".tar.gz")
            || lower.ends_with(".tgz")
            || lower.ends_with(".tar.zst")
            || lower.ends_with(".tar.xz")
            || lower.ends_with(".txz")
            || lower.ends_with(".7z")
    }

    pub fn is_image(&self) -> bool {
        self.mime_type.starts_with("image/")
    }

    pub fn is_pdf(&self) -> bool {
        self.mime_type == "application/pdf"
    }

    pub fn is_video(&self) -> bool {
        self.mime_type.starts_with("video/")
    }

    pub fn human_size(&self) -> String {
        if self.is_traversable_dir() {
            return "—".to_string();
        }
        format_bytes(self.size)
    }
}

/// Format byte counts using IEC-friendly human units.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_rwx() {
        assert_eq!(Permissions::new(0o755).to_rwx_string(), "rwxr-xr-x");
        assert_eq!(Permissions::new(0o644).to_rwx_string(), "rw-r--r--");
    }

    #[test]
    fn byte_formatting() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(10 * 1024 * 1024), "10.0 MB");
    }
}
