use crate::keybinds::KeybindingsConfig;
use directories::ProjectDirs;
use ferrum_core::{FerrumError, Result, SortField, SortOrder};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    #[default]
    Grid,
    Compact,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

impl IconSize {
    pub const ALL: [IconSize; 4] = [
        IconSize::Small,
        IconSize::Medium,
        IconSize::Large,
        IconSize::ExtraLarge,
    ];

    /// Icon pixel size in Grid (Icons) view.
    pub fn icon_px(self) -> f32 {
        match self {
            Self::Small => 40.0,
            Self::Medium => 64.0,
            Self::Large => 96.0,
            Self::ExtraLarge => 128.0,
        }
    }

    pub fn card_width(self) -> f32 {
        match self {
            Self::Small => 96.0,
            Self::Medium => 136.0,
            Self::Large => 176.0,
            Self::ExtraLarge => 216.0,
        }
    }

    pub fn card_height(self) -> f32 {
        match self {
            Self::Small => 92.0,
            Self::Medium => 124.0,
            Self::Large => 162.0,
            Self::ExtraLarge => 198.0,
        }
    }

    pub fn grid_label_size(self) -> f32 {
        match self {
            Self::Small => 11.0,
            Self::Medium => 12.0,
            Self::Large | Self::ExtraLarge => 13.0,
        }
    }

    pub fn grid_label_chars(self) -> usize {
        match self {
            Self::Small => 14,
            Self::Medium => 17,
            Self::Large => 21,
            Self::ExtraLarge => 24,
        }
    }

    /// Icon pixel size in Compact multi-column view.
    pub fn compact_icon_px(self) -> f32 {
        match self {
            Self::Small => 16.0,
            Self::Medium => 22.0,
            Self::Large => 32.0,
            Self::ExtraLarge => 44.0,
        }
    }

    pub fn compact_row_height(self) -> f32 {
        match self {
            Self::Small => 26.0,
            Self::Medium => 32.0,
            Self::Large => 44.0,
            Self::ExtraLarge => 56.0,
        }
    }

    pub fn compact_col_width(self) -> f32 {
        match self {
            Self::Small => 185.0,
            Self::Medium => 220.0,
            Self::Large => 260.0,
            Self::ExtraLarge => 300.0,
        }
    }

    /// Icon pixel size in List (Details) view.
    pub fn list_icon_px(self) -> f32 {
        match self {
            Self::Small => 16.0,
            Self::Medium => 20.0,
            Self::Large => 28.0,
            Self::ExtraLarge => 38.0,
        }
    }

    pub fn list_row_height(self) -> f32 {
        match self {
            Self::Small => 26.0,
            Self::Medium => 32.0,
            Self::Large => 40.0,
            Self::ExtraLarge => 50.0,
        }
    }

    pub fn list_label_size(self) -> f32 {
        match self {
            Self::Small => 12.0,
            Self::Medium => 13.0,
            Self::Large | Self::ExtraLarge => 14.0,
        }
    }

    pub fn zoom_in(self) -> Self {
        match self {
            Self::Small => Self::Medium,
            Self::Medium => Self::Large,
            Self::Large | Self::ExtraLarge => Self::ExtraLarge,
        }
    }

    pub fn zoom_out(self) -> Self {
        match self {
            Self::Small | Self::Medium => Self::Small,
            Self::Large => Self::Medium,
            Self::ExtraLarge => Self::Large,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Pequeño",
            Self::Medium => "Mediano",
            Self::Large => "Grande",
            Self::ExtraLarge => "Enorme",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Small => "Peq",
            Self::Medium => "Med",
            Self::Large => "Gde",
            Self::ExtraLarge => "XL",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub startup_path: String,
    pub show_hidden: bool,
    pub confirm_delete: bool,
    pub terminal_command: Vec<String>,
    pub theme: String,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            startup_path: "~".to_string(),
            show_hidden: false,
            confirm_delete: true,
            terminal_command: vec![],
            theme: "breeze-dark".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewConfig {
    pub default_mode: ViewMode,
    pub icon_size: IconSize,
    pub icon_size_grid: u32,
    pub folders_first: bool,
    pub natural_sort: bool,
    pub default_sort_field: SortField,
    pub default_sort_order: SortOrder,
    pub show_preview_pane: bool,
    pub show_sidebar: bool,
    pub sidebar_width: f32,
}

impl Default for ViewConfig {
    fn default() -> Self {
        Self {
            default_mode: ViewMode::Grid,
            icon_size: IconSize::Medium,
            icon_size_grid: 64,
            folders_first: true,
            natural_sort: true,
            default_sort_field: SortField::Name,
            default_sort_order: SortOrder::Ascending,
            show_preview_pane: false,
            show_sidebar: true,
            sidebar_width: 215.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThumbnailConfig {
    pub enabled: bool,
    pub max_file_size_mb: u64,
    pub video_thumbnails: bool,
    pub pdf_thumbnails: bool,
}

impl Default for ThumbnailConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_file_size_mb: 50,
            video_thumbnails: true,
            pdf_thumbnails: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkBookmark {
    pub name: String,
    pub uri: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Top-level arrays MUST be declared before tables for valid TOML serialization!
    pub bookmarks: Vec<String>,
    pub general: GeneralConfig,
    pub view: ViewConfig,
    pub thumbnails: ThumbnailConfig,
    pub keybindings: KeybindingsConfig,
    pub network_bookmarks: Vec<NetworkBookmark>,
}

/// Resolve `~/.config/ferrum` using XDG Base Directory rules.
pub fn config_dir_path() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("io.github", "ferrum-files", "ferrum") {
        proj.config_dir().to_path_buf()
    } else if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".config/ferrum")
    } else {
        PathBuf::from("/tmp/ferrum-config")
    }
}

impl AppConfig {
    pub fn default_config_file() -> PathBuf {
        config_dir_path().join("config.toml")
    }

    pub fn load_or_default(path: Option<&Path>) -> Self {
        let target = path
            .map(Path::to_path_buf)
            .unwrap_or_else(Self::default_config_file);
        match Self::load_from(&target) {
            Ok(cfg) => cfg,
            Err(err) => {
                if target.exists() {
                    tracing::warn!(path = %target.display(), %err, "failed to parse config, using defaults");
                }
                Self::default()
            }
        }
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| FerrumError::Config(format!("read {}: {e}", path.display())))?;
        toml::from_str(&content)
            .map_err(|e| FerrumError::Config(format!("parse {}: {e}", path.display())))
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| FerrumError::Config(format!("mkdir {}: {e}", parent.display())))?;
        }
        let body = toml::to_string_pretty(self)
            .map_err(|e| FerrumError::Config(format!("serialize config: {e}")))?;
        std::fs::write(path, body)
            .map_err(|e| FerrumError::Config(format!("write {}: {e}", path.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn config_toml_roundtrip_with_bookmarks_and_icon_size() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("config.toml");

        let mut cfg = AppConfig::default();
        cfg.bookmarks.push("/tmp".to_string());
        cfg.view.icon_size = IconSize::Large;
        cfg.view.default_mode = ViewMode::Compact;
        cfg.general.theme = "nord".to_string();
        cfg.network_bookmarks.push(NetworkBookmark {
            name: "NAS".to_string(),
            uri: "sftp://user@192.168.1.10:22/srv".to_string(),
        });

        cfg.save_to(&file)
            .expect("AppConfig must serialize cleanly to TOML");
        let loaded = AppConfig::load_from(&file).expect("AppConfig must deserialize cleanly");
        assert_eq!(loaded.bookmarks, vec!["/tmp".to_string()]);
        assert_eq!(loaded.view.icon_size, IconSize::Large);
        assert_eq!(loaded.view.default_mode, ViewMode::Compact);
        assert_eq!(loaded.general.theme, "nord");
        assert_eq!(loaded.network_bookmarks.len(), 1);
    }
}
