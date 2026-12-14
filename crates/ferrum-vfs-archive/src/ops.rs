use crate::archive_vfs::open_tar_reader;
use ferrum_core::{FerrumError, Result};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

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
    tokio::task::spawn_blocking(move || extract_archive_sync(&archive_path, &dest_dir))
        .await
        .map_err(|e| FerrumError::Other(e.to_string()))?
}

fn extract_archive_sync(archive_path: &Path, dest_dir: &Path) -> Result<usize> {
    let format = ArchiveFormat::detect(archive_path)
        .ok_or_else(|| FerrumError::Archive("unsupported archive format".to_string()))?;
    std::fs::create_dir_all(dest_dir)?;
    let mut extracted = 0usize;

    match format {
        ArchiveFormat::Zip => {
            let file = File::open(archive_path)?;
            let mut zip = zip::ZipArchive::new(file)
                .map_err(|e| FerrumError::Archive(format!("zip open error: {e}")))?;
            for i in 0..zip.len() {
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
                    let mut out_file = File::create(&out_path)?;
                    std::io::copy(&mut entry, &mut out_file)?;
                    extracted += 1;
                }
            }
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
                    let mut out_file = File::create(&out_path)?;
                    std::io::copy(&mut entry, &mut out_file)?;
                    extracted += 1;
                }
            }
        }
        ArchiveFormat::SevenZ => {
            let mut reader =
                sevenz_rust2::ArchiveReader::open(archive_path, sevenz_rust2::Password::empty())
                    .map_err(|e| FerrumError::Archive(format!("7z open error: {e}")))?;
            reader
                .for_each_entries(|entry, data| {
                    let rel = sanitize_archive_path(entry.name())
                        .map_err(|e| sevenz_rust2::Error::Other(e.to_string().into()))?;
                    if rel.as_os_str().is_empty() {
                        return Ok(true);
                    }
                    let out_path = dest_dir.join(&rel);
                    if entry.is_directory() {
                        std::fs::create_dir_all(&out_path).map_err(|e| {
                            sevenz_rust2::Error::Io(
                                e,
                                out_path.to_string_lossy().into_owned().into(),
                            )
                        })?;
                    } else {
                        if let Some(parent) = out_path.parent() {
                            std::fs::create_dir_all(parent).map_err(|e| {
                                sevenz_rust2::Error::Io(
                                    e,
                                    parent.to_string_lossy().into_owned().into(),
                                )
                            })?;
                        }
                        let mut out_file = File::create(&out_path).map_err(|e| {
                            sevenz_rust2::Error::Io(
                                e,
                                out_path.to_string_lossy().into_owned().into(),
                            )
                        })?;
                        std::io::copy(data, &mut out_file).map_err(|e| {
                            sevenz_rust2::Error::Io(
                                e,
                                out_path.to_string_lossy().into_owned().into(),
                            )
                        })?;
                        extracted += 1;
                    }
                    Ok(true)
                })
                .map_err(|e| FerrumError::Archive(format!("7z extract error: {e}")))?;
        }
    }

    Ok(extracted)
}

/// Compress local source files/directories into a `.zip` archive.
pub async fn compress_to_zip(sources: Vec<PathBuf>, output_zip: PathBuf) -> Result<()> {
    tokio::task::spawn_blocking(move || -> Result<()> {
        let file = File::create(&output_zip)?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        for src in &sources {
            let base_name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "item".to_string());
            add_path_to_zip(&mut zip, src, Path::new(&base_name), options)?;
        }
        zip.finish()
            .map_err(|e| FerrumError::Archive(format!("zip finish error: {e}")))?;
        Ok(())
    })
    .await
    .map_err(|e| FerrumError::Other(e.to_string()))?
}

fn add_path_to_zip(
    zip: &mut zip::ZipWriter<File>,
    real_path: &Path,
    archive_rel: &Path,
    options: zip::write::SimpleFileOptions,
) -> Result<()> {
    let rel_str = archive_rel.to_string_lossy().replace('\\', "/");
    if real_path.is_dir() {
        zip.add_directory(format!("{rel_str}/"), options)
            .map_err(|e| FerrumError::Archive(format!("zip add_dir error: {e}")))?;
        for entry in std::fs::read_dir(real_path)? {
            let entry = entry?;
            let child_real = entry.path();
            let child_rel = archive_rel.join(entry.file_name());
            add_path_to_zip(zip, &child_real, &child_rel, options)?;
        }
    } else {
        zip.start_file(rel_str, options)
            .map_err(|e| FerrumError::Archive(format!("zip start_file error: {e}")))?;
        let mut f = File::open(real_path)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        zip.write_all(&buf)?;
    }
    Ok(())
}

/// Compress local source files/directories into a `.tar.zst` archive.
pub async fn compress_to_tar_zst(sources: Vec<PathBuf>, output_path: PathBuf) -> Result<()> {
    tokio::task::spawn_blocking(move || -> Result<()> {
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
            if src.is_dir() {
                tar_builder.append_dir_all(&name, src)?;
            } else {
                tar_builder.append_path_with_name(src, &name)?;
            }
        }
        tar_builder.finish()?;
        Ok(())
    })
    .await
    .map_err(|e| FerrumError::Other(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive_vfs::ArchiveVfs;
    use ferrum_core::{VfsBackend, VfsUri};
    use futures::StreamExt;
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
        compress_to_zip(vec![src], zip_path.clone()).await.unwrap();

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
            std::fs::read(out.join("project/sub/hello.txt")).unwrap(),
            b"inside zip"
        );
    }
}
