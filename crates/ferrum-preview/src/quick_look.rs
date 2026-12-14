use crate::thumbnails::{render_pdf_page_rgba, render_raster_thumbnail, render_svg_thumbnail};
use ferrum_core::{FerrumError, FileEntry, Result};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;

const MAX_TEXT_PREVIEW_BYTES: usize = 128 * 1024;
const MAX_CODE_LINES: usize = 350;

/// Raw RGBA pixel buffer ready for `iced::widget::image::Handle::from_rgba`.
#[derive(Debug, Clone)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A single syntax-highlighted text fragment.
#[derive(Debug, Clone)]
pub struct HighlightedSpan {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub text: String,
}

/// Rich preview content produced asynchronously for the Quick Look modal or side drawer.
#[derive(Debug, Clone)]
pub enum PreviewContent {
    Image {
        frame: RgbaFrame,
        original_width: u32,
        original_height: u32,
    },
    Pdf {
        page_index: usize,
        total_pages: usize,
        frame: RgbaFrame,
    },
    Code {
        language: String,
        lines: Vec<Vec<HighlightedSpan>>,
        truncated: bool,
    },
    Text {
        content: String,
        truncated: bool,
    },
    Directory {
        item_count: usize,
        sample_names: Vec<String>,
    },
    MetadataOnly {
        reason: String,
    },
}

fn syntax_set() -> &'static SyntaxSet {
    static SS: OnceLock<SyntaxSet> = OnceLock::new();
    SS.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    static TS: OnceLock<ThemeSet> = OnceLock::new();
    TS.get_or_init(ThemeSet::load_defaults)
}

/// Load rich preview content off the UI thread.
pub async fn load_quick_preview(entry: FileEntry, pdf_page: usize) -> Result<PreviewContent> {
    let Some(local_path) = entry.uri.to_local_path() else {
        return Ok(PreviewContent::MetadataOnly {
            reason: format!("Ubicación remota ({})", entry.uri.scheme()),
        });
    };

    tokio::task::spawn_blocking(move || build_preview_sync(&local_path, &entry, pdf_page))
        .await
        .map_err(|e| FerrumError::Other(e.to_string()))?
}

fn build_preview_sync(path: &Path, entry: &FileEntry, pdf_page: usize) -> Result<PreviewContent> {
    if entry.is_traversable_dir() {
        let mut count = 0usize;
        let mut samples = Vec::new();
        if let Ok(rd) = std::fs::read_dir(path) {
            for dent in rd.flatten() {
                count += 1;
                if samples.len() < 16 {
                    samples.push(dent.file_name().to_string_lossy().to_string());
                }
            }
        }
        return Ok(PreviewContent::Directory {
            item_count: count,
            sample_names: samples,
        });
    }

    if entry.mime_type == "image/svg+xml" {
        let frame = render_svg_thumbnail(path, 900)?;
        let (w, h) = (frame.width, frame.height);
        return Ok(PreviewContent::Image {
            frame,
            original_width: w,
            original_height: h,
        });
    }

    if entry.is_image() {
        let dims = image::image_dimensions(path).unwrap_or((0, 0));
        let frame = render_raster_thumbnail(path, 960)?;
        return Ok(PreviewContent::Image {
            original_width: if dims.0 > 0 { dims.0 } else { frame.width },
            original_height: if dims.1 > 0 { dims.1 } else { frame.height },
            frame,
        });
    }

    if entry.is_pdf() {
        let (frame, total_pages) = render_pdf_page_rgba(path, pdf_page, 920)?;
        return Ok(PreviewContent::Pdf {
            page_index: pdf_page.min(total_pages.saturating_sub(1)),
            total_pages,
            frame,
        });
    }

    // Read bounded prefix to inspect text/code files safely.
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0u8; MAX_TEXT_PREVIEW_BYTES + 1];
    let n = file.read(&mut buf)?;
    let truncated = n > MAX_TEXT_PREVIEW_BYTES;
    buf.truncate(n.min(MAX_TEXT_PREVIEW_BYTES));

    // Reject binary payloads containing NUL bytes.
    if buf.contains(&0) {
        return Ok(PreviewContent::MetadataOnly {
            reason: format!("Archivo binario ({})", entry.mime_type),
        });
    }

    let text = String::from_utf8_lossy(&buf).to_string();
    let ss = syntax_set();
    let syntax = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(|ext| ss.find_syntax_by_extension(ext))
        .or_else(|| ss.find_syntax_for_file(path).ok().flatten());

    if let Some(syntax) = syntax {
        let ts = theme_set();
        let theme = ts
            .themes
            .get("base16-ocean.dark")
            .or_else(|| ts.themes.values().next());

        if let Some(theme) = theme {
            let mut h = HighlightLines::new(syntax, theme);
            let mut lines = Vec::new();
            let mut line_truncated = truncated;

            for (idx, line) in text.lines().enumerate() {
                if idx >= MAX_CODE_LINES {
                    line_truncated = true;
                    break;
                }
                let mut spans = Vec::new();
                if let Ok(ranges) = h.highlight_line(line, ss) {
                    for (style, piece) in ranges {
                        spans.push(HighlightedSpan {
                            r: style.foreground.r,
                            g: style.foreground.g,
                            b: style.foreground.b,
                            text: piece.to_string(),
                        });
                    }
                } else {
                    spans.push(HighlightedSpan {
                        r: 205,
                        g: 214,
                        b: 244,
                        text: line.to_string(),
                    });
                }
                lines.push(spans);
            }

            return Ok(PreviewContent::Code {
                language: syntax.name.clone(),
                lines,
                truncated: line_truncated,
            });
        }
    }

    Ok(PreviewContent::Text {
        content: text
            .lines()
            .take(MAX_CODE_LINES)
            .collect::<Vec<_>>()
            .join("\n"),
        truncated,
    })
}
