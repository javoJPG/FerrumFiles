use crate::ops::{ArchiveFormat, sanitize_archive_path};
use async_trait::async_trait;
use ferrum_core::{
    DirStream, FerrumError, FileEntry, FileKind, Permissions, Result, Scheme, VfsBackend,
    VfsCapabilities, VfsUri,
};
use futures::StreamExt;
use lru::LruCache;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;
use tokio::io::AsyncRead;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
struct IndexedNode {
    rel_path: String,
    is_dir: bool,
    size: u64,
}

#[derive(Debug, Clone)]
struct CachedIndex {
    mtime: Option<SystemTime>,
    /// Maps normalized parent dir (`""` for root, `"src/ui"`) -> direct children.
    children: BTreeMap<String, Vec<IndexedNode>>,
    /// All indexed nodes by normalized full relative path.
    by_path: BTreeMap<String, IndexedNode>,
}

/// Virtual filesystem backend allowing transparent read-only browsing of ZIP, TAR.* and 7z files.
pub struct ArchiveVfs {
    cache: Mutex<LruCache<PathBuf, CachedIndex>>,
}

impl Default for ArchiveVfs {
    fn default() -> Self {
        Self::new(32)
    }
}

impl ArchiveVfs {
    pub fn new(capacity: usize) -> Self {
        let cap = NonZeroUsize::new(capacity.max(4)).unwrap_or(NonZeroUsize::MIN);
        Self {
            cache: Mutex::new(LruCache::new(cap)),
        }
    }

    fn get_or_index(&self, archive_path: &Path) -> Result<CachedIndex> {
        let mtime = std::fs::metadata(archive_path)
            .map_err(|e| FerrumError::from_io_with_path(e, archive_path.display().to_string()))?
            .modified()
            .ok();

        if let Ok(mut guard) = self.cache.lock()
            && let Some(cached) = guard.get(archive_path)
            && cached.mtime == mtime
        {
            return Ok(cached.clone());
        }

        let nodes = index_archive_entries(archive_path)?;
        let index = build_tree_index(nodes, mtime);
        if let Ok(mut guard) = self.cache.lock() {
            guard.put(archive_path.to_path_buf(), index.clone());
        }
        Ok(index)
    }
}

fn index_archive_entries(path: &Path) -> Result<Vec<IndexedNode>> {
    let format = ArchiveFormat::detect(path)
        .ok_or_else(|| FerrumError::Archive(format!("unsupported archive: {}", path.display())))?;

    let mut nodes = Vec::new();
    match format {
        ArchiveFormat::Zip => {
            let file = File::open(path)?;
            let mut zip = zip::ZipArchive::new(file)
                .map_err(|e| FerrumError::Archive(format!("zip open error: {e}")))?;
            for i in 0..zip.len() {
                let entry = zip
                    .by_index(i)
                    .map_err(|e| FerrumError::Archive(format!("zip entry error: {e}")))?;
                let raw_name = entry.name().to_string();
                let is_dir = entry.is_dir() || raw_name.ends_with('/');
                if let Ok(clean) = sanitize_archive_path(&raw_name) {
                    let rel = clean.to_string_lossy().trim_matches('/').to_string();
                    if !rel.is_empty() {
                        nodes.push(IndexedNode {
                            rel_path: rel,
                            is_dir,
                            size: entry.size(),
                        });
                    }
                }
            }
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarZst
        | ArchiveFormat::TarXz => {
            let reader = open_tar_reader(path, format)?;
            let mut archive = tar::Archive::new(reader);
            for entry in archive
                .entries()
                .map_err(|e| FerrumError::Archive(format!("tar entries error: {e}")))?
            {
                let entry =
                    entry.map_err(|e| FerrumError::Archive(format!("tar read error: {e}")))?;
                let is_dir = entry.header().entry_type().is_dir();
                let size = entry.header().size().unwrap_or(0);
                if let Ok(p) = entry.path() {
                    let s = p.to_string_lossy().to_string();
                    if let Ok(clean) = sanitize_archive_path(&s) {
                        let rel = clean.to_string_lossy().trim_matches('/').to_string();
                        if !rel.is_empty() {
                            nodes.push(IndexedNode {
                                rel_path: rel,
                                is_dir,
                                size,
                            });
                        }
                    }
                }
            }
        }
        ArchiveFormat::SevenZ => {
            let archive = sevenz_rust2::Archive::open(path)
                .map_err(|e| FerrumError::Archive(format!("7z open error: {e}")))?;
            for entry in &archive.files {
                if let Ok(clean) = sanitize_archive_path(entry.name()) {
                    let rel = clean.to_string_lossy().trim_matches('/').to_string();
                    if !rel.is_empty() {
                        nodes.push(IndexedNode {
                            rel_path: rel,
                            is_dir: entry.is_directory(),
                            size: entry.size(),
                        });
                    }
                }
            }
        }
    }

    Ok(nodes)
}

fn build_tree_index(nodes: Vec<IndexedNode>, mtime: Option<SystemTime>) -> CachedIndex {
    let mut by_path: BTreeMap<String, IndexedNode> = BTreeMap::new();

    for node in nodes {
        // Synthesize missing implicit parent directories.
        let parts: Vec<&str> = node.rel_path.split('/').filter(|s| !s.is_empty()).collect();
        let mut acc = String::new();
        for seg in &parts[..parts.len().saturating_sub(1)] {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            by_path.entry(acc.clone()).or_insert_with(|| IndexedNode {
                rel_path: acc.clone(),
                is_dir: true,
                size: 0,
            });
        }
        by_path.insert(node.rel_path.clone(), node);
    }

    let mut children: BTreeMap<String, Vec<IndexedNode>> = BTreeMap::new();
    for node in by_path.values() {
        let parent = match node.rel_path.rsplit_once('/') {
            Some((p, _)) => p.to_string(),
            None => String::new(),
        };
        children.entry(parent).or_default().push(node.clone());
    }

    CachedIndex {
        mtime,
        children,
        by_path,
    }
}

pub(crate) fn open_tar_reader(path: &Path, format: ArchiveFormat) -> Result<Box<dyn Read + Send>> {
    let file = File::open(path)?;
    match format {
        ArchiveFormat::Tar => Ok(Box::new(file)),
        ArchiveFormat::TarGz => Ok(Box::new(flate2::read::GzDecoder::new(file))),
        ArchiveFormat::TarZst => {
            let dec = zstd::stream::read::Decoder::new(file)
                .map_err(|e| FerrumError::Archive(format!("zstd decode error: {e}")))?;
            Ok(Box::new(dec))
        }
        ArchiveFormat::TarXz => Ok(Box::new(xz2::read::XzDecoder::new(file))),
        _ => Err(FerrumError::Archive("not a tar archive".to_string())),
    }
}

fn read_archive_entry_bytes(archive_path: &Path, inner: &str) -> Result<Vec<u8>> {
    let format = ArchiveFormat::detect(archive_path)
        .ok_or_else(|| FerrumError::Archive("unsupported archive format".to_string()))?;
    let target = inner.trim_matches('/');

    match format {
        ArchiveFormat::Zip => {
            let file = File::open(archive_path)?;
            let mut zip = zip::ZipArchive::new(file)
                .map_err(|e| FerrumError::Archive(format!("zip open error: {e}")))?;
            let mut entry = zip
                .by_name(target)
                .map_err(|_| FerrumError::NotFound(target.to_string()))?;
            let mut out = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut out)?;
            Ok(out)
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarZst
        | ArchiveFormat::TarXz => {
            let reader = open_tar_reader(archive_path, format)?;
            let mut archive = tar::Archive::new(reader);
            for entry in archive
                .entries()
                .map_err(|e| FerrumError::Archive(format!("tar entries error: {e}")))?
            {
                let mut entry =
                    entry.map_err(|e| FerrumError::Archive(format!("tar read error: {e}")))?;
                if let Ok(p) = entry.path() {
                    let rel = p.to_string_lossy().trim_matches('/').to_string();
                    if rel == target {
                        let mut out = Vec::new();
                        entry.read_to_end(&mut out)?;
                        return Ok(out);
                    }
                }
            }
            Err(FerrumError::NotFound(target.to_string()))
        }
        ArchiveFormat::SevenZ => {
            let mut reader =
                sevenz_rust2::ArchiveReader::open(archive_path, sevenz_rust2::Password::empty())
                    .map_err(|e| FerrumError::Archive(format!("7z open error: {e}")))?;
            reader
                .read_file(target)
                .map_err(|e| FerrumError::Archive(format!("7z read error: {e}")))
        }
    }
}

fn node_to_file_entry(archive_path: &Path, node: &IndexedNode) -> FileEntry {
    let name = node
        .rel_path
        .rsplit('/')
        .next()
        .unwrap_or(&node.rel_path)
        .to_string();
    let extension = if node.is_dir {
        None
    } else {
        Path::new(&name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
    };
    let mime_type = if node.is_dir {
        "inode/directory".to_string()
    } else {
        mime_guess::from_path(&name)
            .first_or_octet_stream()
            .essence_str()
            .to_string()
    };
    FileEntry {
        uri: VfsUri::from_archive(archive_path, &node.rel_path),
        is_hidden: name.starts_with('.'),
        name,
        kind: if node.is_dir {
            FileKind::Directory
        } else {
            FileKind::File
        },
        symlink_target_is_dir: false,
        symlink_target: None,
        size: node.size,
        modified: None,
        created: None,
        permissions: Permissions::new(if node.is_dir { 0o555 } else { 0o444 }),
        mime_type,
        extension,
    }
}

#[async_trait]
impl VfsBackend for ArchiveVfs {
    fn scheme(&self) -> Scheme {
        Scheme::Archive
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

    async fn list_dir(&self, uri: &VfsUri, _cancel: CancellationToken) -> Result<DirStream> {
        let (archive_path, inner) = uri.archive_parts().ok_or_else(|| FerrumError::InvalidUri {
            uri: uri.to_string(),
            reason: "expected archive://<path>!/<inner>".to_string(),
        })?;

        let index = self.get_or_index(&archive_path)?;
        let entries: Vec<Result<FileEntry>> = index
            .children
            .get(&inner)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|n| Ok(node_to_file_entry(&archive_path, &n)))
            .collect();

        Ok(futures::stream::iter(entries).boxed())
    }

    async fn stat(&self, uri: &VfsUri) -> Result<FileEntry> {
        let (archive_path, inner) = uri.archive_parts().ok_or_else(|| FerrumError::InvalidUri {
            uri: uri.to_string(),
            reason: "expected archive://<path>!/<inner>".to_string(),
        })?;

        if inner.is_empty() {
            let name = archive_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "archive".to_string());
            return Ok(FileEntry {
                uri: uri.clone(),
                name,
                kind: FileKind::Directory,
                symlink_target_is_dir: false,
                symlink_target: None,
                size: 0,
                modified: None,
                created: None,
                permissions: Permissions::new(0o555),
                is_hidden: false,
                mime_type: "inode/directory".to_string(),
                extension: None,
            });
        }

        let index = self.get_or_index(&archive_path)?;
        let node = index
            .by_path
            .get(&inner)
            .ok_or_else(|| FerrumError::NotFound(uri.to_string()))?;
        Ok(node_to_file_entry(&archive_path, node))
    }

    async fn open_read(&self, uri: &VfsUri) -> Result<Box<dyn AsyncRead + Send + Unpin + 'static>> {
        let (archive_path, inner) = uri.archive_parts().ok_or_else(|| FerrumError::InvalidUri {
            uri: uri.to_string(),
            reason: "expected archive://<path>!/<inner>".to_string(),
        })?;

        let bytes =
            tokio::task::spawn_blocking(move || read_archive_entry_bytes(&archive_path, &inner))
                .await
                .map_err(|e| FerrumError::Other(e.to_string()))??;
        Ok(Box::new(std::io::Cursor::new(bytes)))
    }
}
