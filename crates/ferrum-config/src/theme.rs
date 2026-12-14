use crate::config::config_dir_path;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// RGBA color normalized in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub fn from_hex(hex: &str, alpha_override: Option<f32>) -> Self {
        let clean = hex.trim().trim_start_matches('#');
        let (r, g, b, a) = match clean.len() {
            6 => {
                let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(30);
                let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(30);
                let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(46);
                (r, g, b, 255)
            }
            8 => {
                let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(30);
                let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(30);
                let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(46);
                let a = u8::from_str_radix(&clean[6..8], 16).unwrap_or(255);
                (r, g, b, a)
            }
            _ => (30, 30, 46, 255),
        };
        Self {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
            a: alpha_override
                .unwrap_or(f32::from(a) / 255.0)
                .clamp(0.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub name: String,
    pub background: String,
    pub background_opacity: f32,
    pub sidebar_background: String,
    pub surface: String,
    pub surface_hover: String,
    pub accent: String,
    pub text: String,
    pub text_muted: String,
    pub border: String,
    pub danger: String,
    pub success: String,
    pub warning: String,
}

#[derive(Debug, Deserialize)]
struct ThemeFileWrapper {
    theme: ThemeConfig,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self::breeze_dark()
    }
}

impl ThemeConfig {
    pub fn breeze_dark() -> Self {
        Self {
            name: "breeze-dark".to_string(),
            background: "#141618".to_string(),
            background_opacity: 1.0,
            sidebar_background: "#202326".to_string(),
            surface: "#2a2e32".to_string(),
            surface_hover: "#353a40".to_string(),
            accent: "#3daee9".to_string(),
            text: "#eff0f1".to_string(),
            text_muted: "#8b949e".to_string(),
            border: "#31363b".to_string(),
            danger: "#da4453".to_string(),
            success: "#27ae60".to_string(),
            warning: "#f67400".to_string(),
        }
    }

    pub fn catppuccin_mocha() -> Self {
        Self {
            name: "catppuccin-mocha".to_string(),
            background: "#1e1e2e".to_string(),
            background_opacity: 0.92,
            sidebar_background: "#181825".to_string(),
            surface: "#313244".to_string(),
            surface_hover: "#45475a".to_string(),
            accent: "#89b4fa".to_string(),
            text: "#cdd6f4".to_string(),
            text_muted: "#a6adc8".to_string(),
            border: "#45475a".to_string(),
            danger: "#f38ba8".to_string(),
            success: "#a6e3a1".to_string(),
            warning: "#f9e2af".to_string(),
        }
    }

    pub fn catppuccin_latte() -> Self {
        Self {
            name: "catppuccin-latte".to_string(),
            background: "#eff1f5".to_string(),
            background_opacity: 0.96,
            sidebar_background: "#e6e9ef".to_string(),
            surface: "#dce0e8".to_string(),
            surface_hover: "#ccd0da".to_string(),
            accent: "#1e66f5".to_string(),
            text: "#4c4f69".to_string(),
            text_muted: "#6c6f85".to_string(),
            border: "#bcc0cc".to_string(),
            danger: "#d20f39".to_string(),
            success: "#40a02b".to_string(),
            warning: "#df8e1d".to_string(),
        }
    }

    pub fn gruvbox_dark() -> Self {
        Self {
            name: "gruvbox-dark".to_string(),
            background: "#282828".to_string(),
            background_opacity: 0.94,
            sidebar_background: "#1d2021".to_string(),
            surface: "#3c3836".to_string(),
            surface_hover: "#504945".to_string(),
            accent: "#fabd2f".to_string(),
            text: "#ebdbb2".to_string(),
            text_muted: "#a89984".to_string(),
            border: "#504945".to_string(),
            danger: "#fb4934".to_string(),
            success: "#b8bb26".to_string(),
            warning: "#fe8019".to_string(),
        }
    }

    pub fn nord() -> Self {
        Self {
            name: "nord".to_string(),
            background: "#2e3440".to_string(),
            background_opacity: 0.93,
            sidebar_background: "#242933".to_string(),
            surface: "#3b4252".to_string(),
            surface_hover: "#434c5e".to_string(),
            accent: "#88c0d0".to_string(),
            text: "#eceff4".to_string(),
            text_muted: "#d8dee9".to_string(),
            border: "#4c566a".to_string(),
            danger: "#bf616a".to_string(),
            success: "#a3be8c".to_string(),
            warning: "#ebcb8b".to_string(),
        }
    }

    pub fn bg_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.background, Some(self.background_opacity))
    }

    pub fn sidebar_rgba(&self) -> Rgba {
        Rgba::from_hex(
            &self.sidebar_background,
            Some((self.background_opacity + 0.03).min(1.0)),
        )
    }

    pub fn surface_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.surface, None)
    }

    pub fn surface_hover_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.surface_hover, None)
    }

    pub fn accent_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.accent, None)
    }

    pub fn text_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.text, None)
    }

    pub fn text_muted_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.text_muted, None)
    }

    pub fn border_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.border, None)
    }

    pub fn danger_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.danger, None)
    }

    pub fn success_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.success, None)
    }

    pub fn warning_rgba(&self) -> Rgba {
        Rgba::from_hex(&self.warning, None)
    }
}

pub fn builtin_themes() -> Vec<ThemeConfig> {
    vec![
        ThemeConfig::breeze_dark(),
        ThemeConfig::catppuccin_mocha(),
        ThemeConfig::catppuccin_latte(),
        ThemeConfig::gruvbox_dark(),
        ThemeConfig::nord(),
    ]
}

/// Load a theme by name from `~/.config/ferrum/themes/<name>.toml` (supports Matugen/Pywal output)
/// or fall back to built-in themes.
pub fn load_theme(name: &str) -> ThemeConfig {
    let custom_path = config_dir_path()
        .join("themes")
        .join(format!("{name}.toml"));
    if custom_path.exists()
        && let Some(loaded) = load_theme_file(&custom_path)
    {
        return loaded;
    }

    builtin_themes()
        .into_iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .unwrap_or_default()
}

pub fn load_theme_file(path: &Path) -> Option<ThemeConfig> {
    let raw = std::fs::read_to_string(path).ok()?;
    if let Ok(wrapped) = toml::from_str::<ThemeFileWrapper>(&raw) {
        return Some(wrapped.theme);
    }
    toml::from_str::<ThemeConfig>(&raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_and_opacity() {
        let c = Rgba::from_hex("#89b4fa", Some(0.5));
        assert!((c.a - 0.5).abs() < 0.001);
        assert!(c.b > c.r);
    }
}
