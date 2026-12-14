use crate::config::config_dir_path;
use ferrum_core::FileEntry;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// User-defined contextual script action from `~/.config/ferrum/actions.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomAction {
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// Match kinds: `"file"`, `"dir"`. Empty matches all.
    #[serde(default)]
    pub when_kind: Vec<String>,
    /// Match MIME prefixes or exact MIME types (e.g., `"image/"`, `"text/plain"`).
    #[serde(default)]
    pub when_mime: Vec<String>,
    /// Match file extensions without dot (e.g., `"rs"`, `"png"`).
    #[serde(default)]
    pub when_ext: Vec<String>,
    /// Command argv template. Supports `{path}`, `{paths}`, `{dir}`, `{name}`, `{stem}`.
    pub command: Vec<String>,
    #[serde(default)]
    pub notify_on_complete: bool,
}

impl CustomAction {
    pub fn matches_selection(&self, entries: &[&FileEntry]) -> bool {
        if entries.is_empty() {
            return false;
        }
        entries.iter().all(|entry| {
            let kind_ok = self.when_kind.is_empty()
                || self.when_kind.iter().any(|k| match k.as_str() {
                    "dir" | "directory" => entry.is_traversable_dir(),
                    "file" => !entry.is_traversable_dir(),
                    _ => true,
                });
            let mime_ok = self.when_mime.is_empty()
                || self.when_mime.iter().any(|m| {
                    if m.ends_with('/') {
                        entry.mime_type.starts_with(m)
                    } else {
                        entry.mime_type == *m
                    }
                });
            let ext_ok = self.when_ext.is_empty()
                || entry.extension.as_ref().is_some_and(|ext| {
                    self.when_ext
                        .iter()
                        .any(|w| w.eq_ignore_ascii_case(ext.trim_start_matches('.')))
                });
            kind_ok && mime_ok && ext_ok
        })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActionsConfig {
    #[serde(default, rename = "action")]
    pub actions: Vec<CustomAction>,
}

impl ActionsConfig {
    pub fn default_file() -> PathBuf {
        config_dir_path().join("actions.toml")
    }

    pub fn load_or_default(path: Option<&Path>) -> Self {
        let target = path
            .map(Path::to_path_buf)
            .unwrap_or_else(Self::default_file);
        if !target.exists() {
            return Self::default();
        }
        std::fs::read_to_string(&target)
            .ok()
            .and_then(|s| toml::from_str::<ActionsConfig>(&s).ok())
            .unwrap_or_default()
    }

    pub fn matching_actions(&self, entries: &[&FileEntry]) -> Vec<&CustomAction> {
        self.actions
            .iter()
            .filter(|a| a.matches_selection(entries))
            .collect()
    }
}

/// Safely expand argv templates without invoking a shell (prevents shell injection).
pub fn expand_action_args(
    template: &[String],
    cwd: &Path,
    selected_paths: &[PathBuf],
) -> Option<(String, Vec<String>)> {
    let first = selected_paths.first();
    let first_path_str = first
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| cwd.to_string_lossy().to_string());
    let first_name = first
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let first_stem = first
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let dir_str = cwd.to_string_lossy().to_string();

    let mut expanded = Vec::new();
    for token in template {
        if token == "{paths}" {
            for p in selected_paths {
                expanded.push(p.to_string_lossy().to_string());
            }
        } else {
            let replaced = token
                .replace("{path}", &first_path_str)
                .replace("{dir}", &dir_str)
                .replace("{name}", &first_name)
                .replace("{stem}", &first_stem);
            expanded.push(replaced);
        }
    }

    let mut iter = expanded.into_iter();
    let program = iter.next()?;
    Some((program, iter.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_argv_safely_with_spaces() {
        let tpl = vec![
            "cwebp".to_string(),
            "{path}".to_string(),
            "-o".to_string(),
            "{stem}.webp".to_string(),
        ];
        let paths = vec![PathBuf::from("/tmp/my photo; rm -rf.png")];
        let (prog, args) = expand_action_args(&tpl, Path::new("/tmp"), &paths).unwrap();
        assert_eq!(prog, "cwebp");
        assert_eq!(args[0], "/tmp/my photo; rm -rf.png");
        assert_eq!(args[2], "my photo; rm -rf.webp");
    }
}
