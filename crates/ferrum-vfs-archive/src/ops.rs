use crate::archive_vfs::open_tar_reader;
use ferrum_core::{FerrumError, Result};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    Tar,
    TarGz,
    TarZst,
    TarXz,
    SevenZ,
}

impl ArchiveFormat {
    pub fn detect(path: &Path) -> Option<Self> {
        let lower = path.to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(".zip") {
            Some(Self::Zip)
        } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
            Some(Self::TarGz)
        } else if lower.ends_with(".tar.zst") || lower.ends_with(".tzst") {
            Some(Self::TarZst)
        } else if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
            Some(Self::TarXz)
        } else if lower.ends_with(".tar") {
            Some(Self::Tar)
        } else if lower.ends_with(".7z") {
            Some(Self::SevenZ)
        } else {
            None
        }
    }
}

/// Real-time progress snapshot emitted during archive compression or extraction.
#[derive(Debug, Clone, Default)]
pub struct ArchiveProgress {
    pub items_done: usize,
    pub items_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current_item: String,
}

const PROGRESS_THROTTLE: Duration = Duration::from_millis(40);

struct ProgressTracker<'a> {
    progress: ArchiveProgress,
    last_emit: Instant,
    callback: &'a mut (dyn FnMut(ArchiveProgress) + Send),
}

impl<'a> ProgressTracker<'a> {
    fn new(
        items_total: usize,
        bytes_total: u64,
        callback: &'a mut (dyn FnMut(ArchiveProgress) + Send),
    ) -> Self {
        let progress = ArchiveProgress {
            items_done: 0,
            items_total,
            bytes_done: 0,
            bytes_total,
            current_item: String::new(),
        };
        callback(progress.clone());
        Self {
            progress,
            last_emit: Instant::now(),
            callback,
        }
    }

    fn emit_now(&mut self) {
        self.last_emit = Instant::now();
        (self.callback)(self.progress.clone());
    }

    fn maybe_emit(&mut self) {
        if self.last_emit.elapsed() >= PROGRESS_THROTTLE {
            self.emit_now();
        }
    }
}

fn copy_stream_with_progress<R: Read + ?Sized, W: Write + ?Sized>(
    reader: &mut R,
    writer: &mut W,
    cancel: &CancellationToken,
    tracker: &mut ProgressTracker<'_>,
) -> Result<()> {
    let mut buf = [0u8; 64 * 1024];
    loop {
        if cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        tracker.progress.bytes_done = tracker.progress.bytes_done.saturating_add(n as u64);
        tracker.maybe_emit();
    }
    Ok(())
}

fn collect_source_stats(sources: &[PathBuf]) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut stack: Vec<PathBuf> = sources.to_vec();
    while let Some(path) = stack.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&path) {
                for entry in rd.flatten() {
                    stack.push(entry.path());
                }
            }
        } else if meta.is_file() {
            files += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (files, bytes)
}

/// Strictly validate archive entry paths against Zip Slip (`..`, root prefixes, Windows prefixes).
pub fn sanitize_archive_path(raw: &str) -> Result<PathBuf> {
    let normalized = raw.replace('\\', "/");
    let mut clean = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(FerrumError::UnsafePath(PathBuf::from(raw)));
            }
        }
    }
    Ok(clean)
}

/// Safely extract a ZIP, TAR.*, or 7z archive into `dest_dir` with Zip Slip protection.
pub async fn extract_archive(archive_path: PathBuf, dest_dir: PathBuf) -> Result<usize> {
    extract_archive_with_progress(archive_path, dest_dir, CancellationToken::new(), |_| {}).await
}

/// Safely extract a ZIP, TAR.*, or 7z archive with real-time progress reporting and cancellation.
pub async fn extract_archive_with_progress<F>(
    archive_path: PathBuf,
    dest_dir: PathBuf,
    cancel: CancellationToken,
    mut on_progress: F,
) -> Result<usize>
where
    F: FnMut(ArchiveProgress) + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        extract_archive_sync(&archive_path, &dest_dir, &cancel, &mut on_progress)
    })
    .await
    .map_err(|e| FerrumError::Other(e.to_string()))?
}

fn extract_archive_sync(
    archive_path: &Path,
    dest_dir: &Path,
    cancel: &CancellationToken,
    on_progress: &mut (dyn FnMut(ArchiveProgress) + Send),
) -> Result<usize> {
    if cancel.is_cancelled() {
        return Err(FerrumError::Cancelled);
    }
    let format = ArchiveFormat::detect(archive_path)
        .ok_or_else(|| FerrumError::Archive("unsupported archive format".to_string()))?;
    std::fs::create_dir_all(dest_dir)?;
    let mut extracted = 0usize;

    match format {
        ArchiveFormat::Zip => {
            let file = File::open(archive_path)?;
            let mut zip = zip::ZipArchive::new(file)
                .map_err(|e| FerrumError::Archive(format!("zip open error: {e}")))?;

            let mut total_files = 0usize;
            let mut total_bytes = 0u64;
            for i in 0..zip.len() {
                if let Ok(entry) = zip.by_index_raw(i)
                    && !entry.is_dir()
                {
                    total_files += 1;
                    total_bytes = total_bytes.saturating_add(entry.size());
                }
            }
            let mut tracker = ProgressTracker::new(total_files, total_bytes, on_progress);

            for i in 0..zip.len() {
                if cancel.is_cancelled() {
                    return Err(FerrumError::Cancelled);
                }
                let mut entry = zip
                    .by_index(i)
                    .map_err(|e| FerrumError::Archive(format!("zip entry error: {e}")))?;
                let rel = sanitize_archive_path(entry.name())?;
                if rel.as_os_str().is_empty() {
                    continue;
                }
                let out_path = dest_dir.join(&rel);
                if entry.is_dir() {
                    std::fs::create_dir_all(&out_path)?;
                } else {
                    if let Some(parent) = out_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    tracker.progress.current_item = rel.to_string_lossy().to_string();
                    tracker.maybe_emit();
                    let mut out_file = File::create(&out_path)?;
                    copy_stream_with_progress(&mut entry, &mut out_file, cancel, &mut tracker)?;
                    extracted += 1;
                    tracker.progress.items_done = extracted;
                    tracker.maybe_emit();
                }
            }
            tracker.progress.items_done = tracker.progress.items_total;
            tracker.progress.bytes_done = tracker.progress.bytes_total;
            tracker.emit_now();
        }
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarZst
        | ArchiveFormat::TarXz => {
            let archive_bytes = std::fs::metadata(archive_path).map_or(0, |m| m.len());
            let mut tracker = ProgressTracker::new(0, archive_bytes, on_progress);
            let reader = open_tar_reader(archive_path, format)?;
            let mut archive = tar::Archive::new(reader);
            for entry in archive
                .entries()
                .map_err(|e| FerrumError::Archive(format!("tar entries error: {e}")))?
            {
                if cancel.is_cancelled() {
                    return Err(FerrumError::Cancelled);
                }
                let mut entry =
                    entry.map_err(|e| FerrumError::Archive(format!("tar read error: {e}")))?;
                let raw = entry
                    .path()
                    .map_err(|e| FerrumError::Archive(format!("tar path error: {e}")))?
                    .to_string_lossy()
                    .to_string();
                let rel = sanitize_archive_path(&raw)?;
                if rel.as_os_str().is_empty() {
                    continue;
                }
                let out_path = dest_dir.join(&rel);
                if entry.header().entry_type().is_dir() {
                    std::fs::create_dir_all(&out_path)?;
                } else if entry.header().entry_type().is_file() {
                    if let Some(parent) = out_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    tracker.progress.current_item = rel.to_string_lossy().to_string();
                    tracker.maybe_emit();
                    let mut out_file = File::create(&out_path)?;
                    copy_stream_with_progress(&mut entry, &mut out_file, cancel, &mut tracker)?;
                    extracted += 1;
                    tracker.progress.items_done = extracted;
                    tracker.maybe_emit();
                }
            }
            tracker.progress.bytes_total = tracker.progress.bytes_done.max(archive_bytes);
            tracker.progress.bytes_done = tracker.progress.bytes_total;
            tracker.progress.items_total = extracted;
            tracker.emit_now();
        }
        ArchiveFormat::SevenZ => {
            let mut reader =
                sevenz_rust2::ArchiveReader::open(archive_path, sevenz_rust2::Password::empty())
                    .map_err(|e| FerrumError::Archive(format!("7z open error: {e}")))?;
            let mut total_files = 0usize;
            let mut total_bytes = 0u64;
            for f in &reader.archive().files {
                if !f.is_directory() {
                    total_files += 1;
                    total_bytes = total_bytes.saturating_add(f.size());
                }
            }
            let mut tracker = ProgressTracker::new(total_files, total_bytes, on_progress);
            let mut was_cancelled = false;

            let res = reader.for_each_entries(|entry, data| {
                if cancel.is_cancelled() {
                    was_cancelled = true;
                    return Ok(false);
                }
                let rel = sanitize_archive_path(entry.name())
                    .map_err(|e| sevenz_rust2::Error::Other(e.to_string().into()))?;
                if rel.as_os_str().is_empty() {
                    return Ok(true);
                }
                let out_path = dest_dir.join(&rel);
                if entry.is_directory() {
                    std::fs::create_dir_all(&out_path).map_err(|e| {
                        sevenz_rust2::Error::Io(e, out_path.to_string_lossy().into_owned().into())
                    })?;
                } else {
                    if let Some(parent) = out_path.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            sevenz_rust2::Error::Io(e, parent.to_string_lossy().into_owned().into())
                        })?;
                    }
                    tracker.progress.current_item = rel.to_string_lossy().to_string();
                    tracker.maybe_emit();
                    let mut out_file = File::create(&out_path).map_err(|e| {
                        sevenz_rust2::Error::Io(e, out_path.to_string_lossy().into_owned().into())
                    })?;
                    match copy_stream_with_progress(data, &mut out_file, cancel, &mut tracker) {
                        Ok(()) => {}
                        Err(FerrumError::Cancelled) => {
                            was_cancelled = true;
                            return Ok(false);
                        }
                        Err(e) => {
                            return Err(sevenz_rust2::Error::Other(e.to_string().into()));
                        }
                    }
                    extracted += 1;
                    tracker.progress.items_done = extracted;
                    tracker.maybe_emit();
                }
                Ok(true)
            });

            if was_cancelled || cancel.is_cancelled() {
                return Err(FerrumError::Cancelled);
            }
            res.map_err(|e| FerrumError::Archive(format!("7z extract error: {e}")))?;
            tracker.progress.items_done = tracker.progress.items_total;
            tracker.progress.bytes_done = tracker.progress.bytes_total;
            tracker.emit_now();
        }
    }

    Ok(extracted)
}

/// Compress local source files/directories into a `.zip` archive.
pub async fn compress_to_zip(sources: Vec<PathBuf>, output_zip: PathBuf) -> Result<()> {
    compress_to_zip_with_progress(sources, output_zip, CancellationToken::new(), |_| {}).await
}

/// Compress local source files/directories into a `.zip` archive with live streaming progress.
pub async fn compress_to_zip_with_progress<F>(
    sources: Vec<PathBuf>,
    output_zip: PathBuf,
    cancel: CancellationToken,
    mut on_progress: F,
) -> Result<()>
where
    F: FnMut(ArchiveProgress) + Send + 'static,
{
    tokio::task::spawn_blocking(move || -> Result<()> {
        if cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }
        let (items_total, bytes_total) = collect_source_stats(&sources);
        let mut tracker = ProgressTracker::new(items_total, bytes_total, &mut on_progress);

        let res = (|| -> Result<()> {
            let file = File::create(&output_zip)?;
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);

            for src in &sources {
                let base_name = src
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "item".to_string());
                add_path_to_zip(
                    &mut zip,
                    src,
                    Path::new(&base_name),
                    options,
                    &cancel,
                    &mut tracker,
                )?;
            }
            zip.finish()
                .map_err(|e| FerrumError::Archive(format!("zip finish error: {e}")))?;
            tracker.progress.items_done = tracker.progress.items_total;
            tracker.progress.bytes_done = tracker.progress.bytes_total;
            tracker.emit_now();
            Ok(())
        })();

        if res.is_err() {
            let _ = std::fs::remove_file(&output_zip);
        }
        res
    })
    .await
    .map_err(|e| FerrumError::Other(e.to_string()))?
}

fn add_path_to_zip(
    zip: &mut zip::ZipWriter<File>,
    real_path: &Path,
    archive_rel: &Path,
    options: zip::write::SimpleFileOptions,
    cancel: &CancellationToken,
    tracker: &mut ProgressTracker<'_>,
) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(FerrumError::Cancelled);
    }
    let rel_str = archive_rel.to_string_lossy().replace('\\', "/");
    let meta = std::fs::symlink_metadata(real_path)?;
    if meta.is_dir() {
        zip.add_directory(format!("{rel_str}/"), options)
            .map_err(|e| FerrumError::Archive(format!("zip add_dir error: {e}")))?;
        for entry in std::fs::read_dir(real_path)? {
            let entry = entry?;
            let child_real = entry.path();
            let child_rel = archive_rel.join(entry.file_name());
            add_path_to_zip(zip, &child_real, &child_rel, options, cancel, tracker)?;
        }
    } else if meta.is_file() {
        tracker.progress.current_item = rel_str.clone();
        tracker.maybe_emit();
        zip.start_file(rel_str, options)
            .map_err(|e| FerrumError::Archive(format!("zip start_file error: {e}")))?;
        let mut f = File::open(real_path)?;
        copy_stream_with_progress(&mut f, zip, cancel, tracker)?;
        tracker.progress.items_done += 1;
        tracker.maybe_emit();
    }
    Ok(())
}

/// Compress local source files/directories into a `.tar.zst` archive.
pub async fn compress_to_tar_zst(sources: Vec<PathBuf>, output_path: PathBuf) -> Result<()> {
    compress_to_tar_zst_with_progress(sources, output_path, CancellationToken::new(), |_| {}).await
}

/// Compress local source files/directories into a `.tar.zst` archive with live streaming progress.
pub async fn compress_to_tar_zst_with_progress<F>(
    sources: Vec<PathBuf>,
    output_path: PathBuf,
    cancel: CancellationToken,
    mut on_progress: F,
) -> Result<()>
where
    F: FnMut(ArchiveProgress) + Send + 'static,
{
    tokio::task::spawn_blocking(move || -> Result<()> {
        if cancel.is_cancelled() {
            return Err(FerrumError::Cancelled);
        }
        let (items_total, bytes_total) = collect_source_stats(&sources);
        let mut tracker = ProgressTracker::new(items_total, bytes_total, &mut on_progress);

        let res = (|| -> Result<()> {
            let file = File::create(&output_path)?;
            let encoder = zstd::stream::write::Encoder::new(file, 3)
                .map_err(|e| FerrumError::Archive(format!("zstd encoder error: {e}")))?
                .auto_finish();
            let mut tar_builder = tar::Builder::new(encoder);

            for src in &sources {
                let name = src
                    .file_name()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("item"));
                add_path_to_tar(&mut tar_builder, src, &name, &cancel, &mut tracker)?;
            }
            tar_builder.finish()?;
            tracker.progress.items_done = tracker.progress.items_total;
            tracker.progress.bytes_done = tracker.progress.bytes_total;
            tracker.emit_now();
            Ok(())
        })();

        if res.is_err() {
            let _ = std::fs::remove_file(&output_path);
        }
        res
    })
    .await
    .map_err(|e| FerrumError::Other(e.to_string()))?
}

struct CancellableProgressReader<'a, 'b> {
    inner: File,
    cancel: &'a CancellationToken,
    bytes_counter: Arc<AtomicU64>,
    tracker: &'a mut ProgressTracker<'b>,
}

impl Read for CancellableProgressReader<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let n = self.inner.read(buf)?;
        if n > 0 {
            let added = n as u64;
            self.bytes_counter.fetch_add(added, Ordering::Relaxed);
            self.tracker.progress.bytes_done =
                self.tracker.progress.bytes_done.saturating_add(added);
            self.tracker.maybe_emit();
        }
        Ok(n)
    }
}

fn add_path_to_tar<W: Write>(
    builder: &mut tar::Builder<W>,
    real_path: &Path,
    archive_rel: &Path,
    cancel: &CancellationToken,
    tracker: &mut ProgressTracker<'_>,
) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(FerrumError::Cancelled);
    }
    let meta = std::fs::symlink_metadata(real_path)?;
    if meta.is_dir() {
        builder.append_dir(archive_rel, real_path)?;
        for entry in std::fs::read_dir(real_path)? {
            let entry = entry?;
            let child_real = entry.path();
            let child_rel = archive_rel.join(entry.file_name());
            add_path_to_tar(builder, &child_real, &child_rel, cancel, tracker)?;
        }
    } else if meta.is_file() {
        tracker.progress.current_item = archive_rel.to_string_lossy().to_string();
        tracker.maybe_emit();

        let file = File::open(real_path)?;
        let mut header = tar::Header::new_gnu();
        header.set_metadata(&meta);
        header.set_cksum();

        let counter = Arc::new(AtomicU64::new(0));
        let mut reader = CancellableProgressReader {
            inner: file,
            cancel,
            bytes_counter: counter,
            tracker,
        };
        if let Err(err) = builder.append_data(&mut header, archive_rel, &mut reader) {
            if cancel.is_cancelled() {
                return Err(FerrumError::Cancelled);
            }
            return Err(err.into());
        }
        tracker.progress.items_done += 1;
        tracker.maybe_emit();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive_vfs::ArchiveVfs;
    use ferrum_core::{VfsBackend, VfsUri};
    use futures::StreamExt;
    use std::sync::{Arc, Mutex};
    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;

    #[test]
    fn rejects_zip_slip_paths() {
        assert!(sanitize_archive_path("../../etc/passwd").is_err());
        assert!(sanitize_archive_path("/etc/shadow").is_err());
        assert_eq!(
            sanitize_archive_path("./folder/ok.txt").unwrap(),
            PathBuf::from("folder/ok.txt")
        );
    }

    #[tokio::test]
    async fn compress_browse_and_extract_zip() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("project");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("sub/hello.txt"), b"inside zip").unwrap();

        let zip_path = dir.path().join("bundle.zip");
        let events = Arc::new(Mutex::new(Vec::<ArchiveProgress>::new()));
        let ev_clone = events.clone();
        compress_to_zip_with_progress(
            vec![src.clone()],
            zip_path.clone(),
            CancellationToken::new(),
            move |p| {
                ev_clone.lock().unwrap().push(p);
            },
        )
        .await
        .unwrap();

        {
            let log = events.lock().unwrap();
            assert!(!log.is_empty());
            let last = log.last().unwrap();
            assert_eq!(last.items_done, 1);
            assert_eq!(last.items_total, 1);
            assert_eq!(last.bytes_done, 10);
            assert_eq!(last.bytes_total, 10);
        }

        let vfs = ArchiveVfs::new(8);
        let root_uri = VfsUri::from_archive(&zip_path, "project/sub");
        let mut stream = vfs
            .list_dir(&root_uri, CancellationToken::new())
            .await
            .unwrap();
        let mut items = Vec::new();
        while let Some(it) = stream.next().await {
            items.push(it.unwrap());
        }
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "hello.txt");

        let out = dir.path().join("extracted");
        let n = extract_archive(zip_path, out.clone()).await.unwrap();
        assert_eq!(n, 1);
        assert_eq!(
            std::fs::read_to_string(out.join("project/sub/hello.txt")).unwrap(),
            "inside zip"
        );

        // Verify tar.zst progress & extraction
        let tar_path = dir.path().join("bundle.tar.zst");
        compress_to_tar_zst_with_progress(
            vec![src.clone()],
            tar_path.clone(),
            CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();
        let out_tar = dir.path().join("extracted_tar");
        let n_tar = extract_archive(tar_path, out_tar.clone()).await.unwrap();
        assert_eq!(n_tar, 1);
        assert_eq!(
            std::fs::read_to_string(out_tar.join("project/sub/hello.txt")).unwrap(),
            "inside zip"
        );

        // Verify cancellation removes partial archive cleanly
        let cancelled_zip = dir.path().join("cancelled.zip");
        let cancel = CancellationToken::new();
        cancel.cancel();
        let res =
            compress_to_zip_with_progress(vec![src], cancelled_zip.clone(), cancel, |_| {}).await;
        assert!(matches!(res, Err(FerrumError::Cancelled)));
        assert!(!cancelled_zip.exists());
    }
}
