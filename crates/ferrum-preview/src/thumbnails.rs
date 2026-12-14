use ferrum_core::{FerrumError, Result, VfsUri};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::ImageReader;
use lru::LruCache;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::quick_look::RgbaFrame;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThumbnailSize {
    /// 128x128 (`~/.cache/thumbnails/normal`)
    Normal,
    /// 256x256 (`~/.cache/thumbnails/large`)
    Large,
}

impl ThumbnailSize {
    pub fn max_dim(self) -> u32 {
        match self {
            Self::Normal => 128,
            Self::Large => 256,
        }
    }

    pub fn subdir(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Large => "large",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ThumbnailRequest {
    pub uri: VfsUri,
    pub mime_type: String,
    pub size: ThumbnailSize,
    pub max_file_size_bytes: u64,
    pub allow_video: bool,
    pub allow_pdf: bool,
}

/// Compute the FreeDesktop Thumbnail Managing Standard cache file path:
/// `$XDG_CACHE_HOME/thumbnails/<normal|large>/<md5(uri)>.png`.
pub fn freedesktop_thumb_path(uri: &VfsUri, size: ThumbnailSize) -> PathBuf {
    let cache_root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));

    let encoded = uri.to_encoded_uri();
    let digest = format!("{:x}", md5::compute(encoded.as_bytes()));
    cache_root
        .join("thumbnails")
        .join(size.subdir())
        .join(format!("{digest}.png"))
}

/// Bounded, cancellable thumbnail service with both in-memory LRU and FreeDesktop disk cache.
pub struct ThumbnailService {
    memory: Arc<Mutex<LruCache<(VfsUri, ThumbnailSize), RgbaFrame>>>,
    semaphore: Arc<Semaphore>,
}

impl Default for ThumbnailService {
    fn default() -> Self {
        Self::new(512, 4)
    }
}

impl ThumbnailService {
    pub fn new(mem_capacity: usize, max_concurrency: usize) -> Self {
        let cap = NonZeroUsize::new(mem_capacity.max(16)).unwrap_or(NonZeroUsize::MIN);
        Self {
            memory: Arc::new(Mutex::new(LruCache::new(cap))),
            semaphore: Arc::new(Semaphore::new(max_concurrency.max(1))),
        }
    }

    pub fn get_cached(&self, uri: &VfsUri, size: ThumbnailSize) -> Option<RgbaFrame> {
        self.memory
            .lock()
            .ok()
            .and_then(|mut lru| lru.get(&(uri.clone(), size)).cloned())
    }

    pub async fn get_or_generate(
        &self,
        req: ThumbnailRequest,
        cancel: CancellationToken,
    ) -> Result<RgbaFrame> {
        if let Some(hit) = self.get_cached(&req.uri, req.size) {
            return Ok(hit);
        }
        let Some(local_path) = req.uri.to_local_path() else {
            return Err(FerrumError::UnsupportedOperation(
                "thumbnails only supported for local URIs".to_string(),
            ));
        };

        let permit = tokio::select! {
            _ = cancel.cancelled() => return Err(FerrumError::Cancelled),
            p = self.semaphore.clone().acquire_owned() => {
                p.map_err(|_| FerrumError::Cancelled)?
            }
        };

        let cache_file = freedesktop_thumb_path(&req.uri, req.size);
        let mem = self.memory.clone();
        let uri_clone = req.uri.clone();
        let size = req.size;

        let frame = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            if cancel.is_cancelled() {
                return Err(FerrumError::Cancelled);
            }

            let src_meta = std::fs::metadata(&local_path)?;
            if src_meta.len() > req.max_file_size_bytes {
                return Err(FerrumError::Other(
                    "file exceeds thumbnail size limit".to_string(),
                ));
            }
            let src_mtime = src_meta.modified().ok();

            // Check FreeDesktop disk cache validity by mtime.
            if let Ok(cache_meta) = std::fs::metadata(&cache_file) {
                let cache_fresh = match (src_mtime, cache_meta.modified().ok()) {
                    (Some(s), Some(c)) => c >= s,
                    _ => true,
                };
                if cache_fresh
                    && let Ok(img) = ImageReader::open(&cache_file).map(|r| r.decode())
                    && let Ok(decoded) = img
                {
                    let rgba = decoded.to_rgba8();
                    return Ok(RgbaFrame {
                        width: rgba.width(),
                        height: rgba.height(),
                        pixels: rgba.into_raw(),
                    });
                }
            }

            if cancel.is_cancelled() {
                return Err(FerrumError::Cancelled);
            }

            let max_dim = size.max_dim();
            let frame = if req.mime_type == "image/svg+xml" {
                render_svg_thumbnail(&local_path, max_dim)?
            } else if req.mime_type.starts_with("image/") {
                render_raster_thumbnail(&local_path, max_dim)?
            } else if req.mime_type == "application/pdf" && req.allow_pdf {
                render_pdf_page_rgba(&local_path, 0, max_dim)?.0
            } else if req.mime_type.starts_with("video/") && req.allow_video {
                render_video_thumbnail(&local_path, max_dim)?
            } else {
                return Err(FerrumError::UnsupportedOperation(req.mime_type));
            };

            // Persist to FreeDesktop cache directory (best-effort).
            if let Some(parent) = cache_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Some(img_buf) =
                image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels.clone())
            {
                let _ = img_buf.save(&cache_file);
            }

            Ok(frame)
        })
        .await
        .map_err(|e| FerrumError::Other(e.to_string()))??;

        if let Ok(mut guard) = mem.lock() {
            guard.put((uri_clone, size), frame.clone());
        }
        Ok(frame)
    }
}

pub(crate) fn render_raster_thumbnail(path: &Path, max_dim: u32) -> Result<RgbaFrame> {
    let reader = ImageReader::open(path)
        .map_err(|e| FerrumError::from_io_with_path(e, path.display().to_string()))?
        .with_guessed_format()
        .map_err(|e| FerrumError::Other(e.to_string()))?;
    let img = reader
        .decode()
        .map_err(|e| FerrumError::Other(format!("image decode failed: {e}")))?;
    let thumb = if img.width() <= max_dim && img.height() <= max_dim {
        img.to_rgba8()
    } else {
        img.thumbnail(max_dim, max_dim).to_rgba8()
    };
    Ok(RgbaFrame {
        width: thumb.width(),
        height: thumb.height(),
        pixels: thumb.into_raw(),
    })
}

pub(crate) fn render_svg_thumbnail(path: &Path, max_dim: u32) -> Result<RgbaFrame> {
    let data = std::fs::read(path)?;
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&data, &opts)
        .map_err(|e| FerrumError::Other(format!("SVG parse error: {e}")))?;

    let size = tree.size();
    let scale = (max_dim as f32 / size.width().max(size.height()).max(1.0)).min(4.0);
    let width = ((size.width() * scale).round() as u32).clamp(1, max_dim);
    let height = ((size.height() * scale).round() as u32).clamp(1, max_dim);

    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| FerrumError::Other("failed to allocate SVG pixmap".to_string()))?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA to straight RGBA.
    let mut pixels = pixmap.take();
    unpremultiply_in_place(&mut pixels);
    Ok(RgbaFrame {
        width,
        height,
        pixels,
    })
}

/// Render a PDF page using pure-Rust `hayro`, returning `(frame, total_pages)`.
pub(crate) fn render_pdf_page_rgba(
    path: &Path,
    page_index: usize,
    max_dim: u32,
) -> Result<(RgbaFrame, usize)> {
    let bytes = std::fs::read(path)?;
    let pdf = Pdf::new(Arc::new(bytes))
        .map_err(|e| FerrumError::Other(format!("PDF parse error: {e:?}")))?;
    let pages = pdf.pages();
    let total = pages.len();
    if total == 0 {
        return Err(FerrumError::Other("empty PDF".to_string()));
    }
    let idx = page_index.min(total - 1);
    let page = &pages[idx];
    let (pw, ph) = page.render_dimensions();
    let scale = (max_dim as f32 / pw.max(ph).max(1.0)).clamp(0.15, 2.5);

    let cache = RenderCache::new();
    let pixmap = hayro::render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            ..PixmapSettings::default()
        },
    );

    let width = u32::from(pixmap.width());
    let height = u32::from(pixmap.height());
    let mut pixels = pixmap.data_as_u8_slice().to_vec();
    unpremultiply_in_place(&mut pixels);
    Ok((
        RgbaFrame {
            width,
            height,
            pixels,
        },
        total,
    ))
}

fn render_video_thumbnail(path: &Path, max_dim: u32) -> Result<RgbaFrame> {
    let out_file = std::env::temp_dir().join(format!(
        "ferrum-vthumb-{:x}.png",
        md5::compute(path.to_string_lossy().as_bytes())
    ));
    let scale_filter = format!("scale='min({max_dim},iw)':-2");
    let status = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-ss", "00:00:01", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", &scale_filter])
        .arg(&out_file)
        .status()
        .map_err(|e| FerrumError::System(format!("ffmpeg unavailable: {e}")))?;

    if !status.success() || !out_file.exists() {
        let _ = std::fs::remove_file(&out_file);
        return Err(FerrumError::Other(
            "ffmpeg failed to capture video frame".to_string(),
        ));
    }
    let frame = render_raster_thumbnail(&out_file, max_dim);
    let _ = std::fs::remove_file(&out_file);
    frame
}

fn unpremultiply_in_place(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = f32::from(a) / 255.0;
            px[0] = (f32::from(px[0]) / af).min(255.0) as u8;
            px[1] = (f32::from(px[1]) / af).min(255.0) as u8;
            px[2] = (f32::from(px[2]) / af).min(255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn generates_and_caches_png_thumbnail() {
        let dir = tempdir().unwrap();
        let img_path = dir.path().join("sample.png");
        let img = image::RgbaImage::from_pixel(64, 32, image::Rgba([137, 180, 250, 255]));
        img.save(&img_path).unwrap();

        let svc = ThumbnailService::new(32, 2);
        let req = ThumbnailRequest {
            uri: VfsUri::from_local_path(&img_path),
            mime_type: "image/png".to_string(),
            size: ThumbnailSize::Normal,
            max_file_size_bytes: 10 * 1024 * 1024,
            allow_video: false,
            allow_pdf: false,
        };

        let frame = svc
            .get_or_generate(req.clone(), CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(frame.width, 64);
        assert_eq!(frame.height, 32);
        assert!(svc.get_cached(&req.uri, ThumbnailSize::Normal).is_some());
    }
}
