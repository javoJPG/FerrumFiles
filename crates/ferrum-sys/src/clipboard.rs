use ferrum_core::{FerrumError, Result, VfsUri};
use std::io::Read;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardOp {
    Copy,
    Cut,
}

#[derive(Debug, Clone)]
pub struct ClipboardPayload {
    pub op: ClipboardOp,
    pub uris: Vec<VfsUri>,
}

/// Cross-app Linux file clipboard supporting Wayland (`wl-clipboard-rs`) and X11 (`xclip`)
/// with `x-special/gnome-copied-files` and `text/uri-list` formats plus in-process fallback.
#[derive(Default)]
pub struct FileClipboard {
    local_fallback: Mutex<Option<ClipboardPayload>>,
}

impl FileClipboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_files(&self, op: ClipboardOp, uris: Vec<VfsUri>) -> Result<()> {
        if let Ok(mut guard) = self.local_fallback.lock() {
            *guard = Some(ClipboardPayload {
                op,
                uris: uris.clone(),
            });
        }

        let uri_list = uris
            .iter()
            .map(VfsUri::to_encoded_uri)
            .collect::<Vec<_>>()
            .join("\r\n");
        let gnome_prefix = match op {
            ClipboardOp::Copy => "copy",
            ClipboardOp::Cut => "cut",
        };
        let gnome_payload = format!(
            "{gnome_prefix}\n{}",
            uris.iter()
                .map(VfsUri::to_encoded_uri)
                .collect::<Vec<_>>()
                .join("\n")
        );

        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            && let Err(err) = write_wayland_clipboard(&gnome_payload, &uri_list)
        {
            tracing::debug!(%err, "wayland clipboard write failed, keeping local fallback");
        } else if std::env::var_os("DISPLAY").is_some() {
            let _ = write_x11_clipboard(&gnome_payload);
        }

        Ok(())
    }

    pub fn get_files(&self) -> Option<ClipboardPayload> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            && let Some(payload) = read_wayland_clipboard()
        {
            return Some(payload);
        }
        if let Ok(guard) = self.local_fallback.lock() {
            return guard.clone();
        }
        None
    }

    pub fn clear_local(&self) {
        if let Ok(mut guard) = self.local_fallback.lock() {
            *guard = None;
        }
    }
}

fn write_wayland_clipboard(gnome_payload: &str, uri_list: &str) -> Result<()> {
    use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};

    let opts = Options::new();
    let sources = vec![
        MimeSource {
            source: Source::Bytes(gnome_payload.as_bytes().to_vec().into()),
            mime_type: MimeType::Specific("x-special/gnome-copied-files".to_string()),
        },
        MimeSource {
            source: Source::Bytes(uri_list.as_bytes().to_vec().into()),
            mime_type: MimeType::Specific("text/uri-list".to_string()),
        },
        MimeSource {
            source: Source::Bytes(uri_list.as_bytes().to_vec().into()),
            mime_type: MimeType::Text,
        },
    ];
    opts.copy_multi(sources)
        .map_err(|e| FerrumError::System(format!("wl-clipboard copy failed: {e}")))
}

fn read_wayland_clipboard() -> Option<ClipboardPayload> {
    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};

    if let Ok((mut pipe, _)) = get_contents(
        ClipboardType::Regular,
        Seat::Unspecified,
        MimeType::Specific("x-special/gnome-copied-files"),
    ) {
        let mut buf = String::new();
        if pipe.read_to_string(&mut buf).is_ok() {
            return parse_gnome_copied_files(&buf);
        }
    }

    if let Ok((mut pipe, _)) = get_contents(
        ClipboardType::Regular,
        Seat::Unspecified,
        MimeType::Specific("text/uri-list"),
    ) {
        let mut buf = String::new();
        if pipe.read_to_string(&mut buf).is_ok() {
            let uris: Vec<VfsUri> = buf
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .filter_map(|l| VfsUri::parse(l).ok())
                .collect();
            if !uris.is_empty() {
                return Some(ClipboardPayload {
                    op: ClipboardOp::Copy,
                    uris,
                });
            }
        }
    }
    None
}

fn write_x11_clipboard(gnome_payload: &str) -> Result<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut child = Command::new("xclip")
        .args([
            "-selection",
            "clipboard",
            "-t",
            "x-special/gnome-copied-files",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| FerrumError::System(format!("xclip spawn failed: {e}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(gnome_payload.as_bytes());
    }
    let _ = child.wait();
    Ok(())
}

pub fn parse_gnome_copied_files(raw: &str) -> Option<ClipboardPayload> {
    let mut lines = raw.lines().map(str::trim).filter(|l| !l.is_empty());
    let mode = lines.next()?;
    let op = match mode {
        "cut" => ClipboardOp::Cut,
        "copy" => ClipboardOp::Copy,
        _ => return None,
    };
    let uris: Vec<VfsUri> = lines.filter_map(|l| VfsUri::parse(l).ok()).collect();
    if uris.is_empty() {
        None
    } else {
        Some(ClipboardPayload { op, uris })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gnome_clipboard_format() {
        let raw = "cut\nfile:///tmp/a.txt\nfile:///tmp/b%20c.txt\n";
        let payload = parse_gnome_copied_files(raw).unwrap();
        assert_eq!(payload.op, ClipboardOp::Cut);
        assert_eq!(payload.uris.len(), 2);
        assert_eq!(payload.uris[1].path(), "/tmp/b c.txt");
    }
}
