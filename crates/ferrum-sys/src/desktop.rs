use ferrum_core::{FerrumError, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Parsed `.desktop` application entry for "Abrir con..." menus.
#[derive(Debug, Clone)]
pub struct DesktopApp {
    pub desktop_id: String,
    pub name: String,
    pub exec: String,
    pub icon: Option<String>,
    pub mime_types: Vec<String>,
}

/// Open a local path or URI with the user's default application (`xdg-open`).
pub fn open_default(path: &Path) -> Result<()> {
    open::that_detached(path)
        .map_err(|e| FerrumError::System(format!("failed to open {}: {e}", path.display())))
}

/// Scan standard XDG application directories for `.desktop` entries handling `mime_type`.
pub fn apps_for_mime(mime_type: &str) -> Vec<DesktopApp> {
    let mut dirs = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }
    dirs.push(PathBuf::from("/usr/local/share/applications"));
    dirs.push(PathBuf::from("/usr/share/applications"));

    let mut seen = HashSet::new();
    let mut apps = Vec::new();

    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(id) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(app) = parse_desktop_file(&path, id)
                && app.mime_types.iter().any(|m| m == mime_type)
            {
                apps.push(app);
            }
        }
    }

    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Launch a specific `.desktop` app with target paths (stripping FreeDesktop `%f/%F/%u/%U` field codes).
pub fn open_with_app(app: &DesktopApp, paths: &[PathBuf]) -> Result<()> {
    let mut tokens = split_exec_tokens(&app.exec);
    if tokens.is_empty() {
        return Err(FerrumError::System(format!(
            "empty Exec in {}",
            app.desktop_id
        )));
    }
    let program = tokens.remove(0);
    let mut args = Vec::new();
    let mut substituted = false;

    for tok in tokens {
        match tok.as_str() {
            "%f" | "%u" => {
                if let Some(first) = paths.first() {
                    args.push(first.to_string_lossy().to_string());
                }
                substituted = true;
            }
            "%F" | "%U" => {
                for p in paths {
                    args.push(p.to_string_lossy().to_string());
                }
                substituted = true;
            }
            "%i" | "%c" | "%k" => {}
            other => args.push(other.to_string()),
        }
    }
    if !substituted {
        for p in paths {
            args.push(p.to_string_lossy().to_string());
        }
    }

    Command::new(&program)
        .args(&args)
        .spawn()
        .map_err(|e| FerrumError::System(format!("failed to spawn {program}: {e}")))?;
    Ok(())
}

/// Register a `.desktop` file as the default handler for a MIME type using `xdg-mime`.
pub fn set_default_for_mime(mime_type: &str, desktop_id: &str) -> Result<()> {
    let status = Command::new("xdg-mime")
        .args(["default", desktop_id, mime_type])
        .status()
        .map_err(|e| FerrumError::System(format!("xdg-mime failed: {e}")))?;
    if !status.success() {
        return Err(FerrumError::System(format!(
            "xdg-mime exited with status {status}"
        )));
    }
    Ok(())
}

fn parse_desktop_file(path: &Path, desktop_id: String) -> Option<DesktopApp> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = None;
    let mut exec = None;
    let mut icon = None;
    let mut mime_types = Vec::new();
    let mut no_display = false;

    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "Name" => name = Some(v.trim().to_string()),
            "Exec" => exec = Some(v.trim().to_string()),
            "Icon" => icon = Some(v.trim().to_string()),
            "NoDisplay" | "Hidden" if v.trim().eq_ignore_ascii_case("true") => {
                no_display = true;
            }
            "MimeType" => {
                mime_types = v
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            _ => {}
        }
    }

    if no_display {
        return None;
    }

    Some(DesktopApp {
        desktop_id,
        name: name?,
        exec: exec?,
        icon,
        mime_types,
    })
}

fn split_exec_tokens(exec: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in exec.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}
