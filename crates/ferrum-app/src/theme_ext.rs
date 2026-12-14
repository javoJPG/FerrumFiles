use ferrum_config::{Rgba, ThemeConfig};
use iced::widget::{button, container, progress_bar, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub sidebar_bg: Color,
    pub surface: Color,
    pub surface_hover: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub sidebar_active: Color,
    pub text: Color,
    pub text_muted: Color,
    pub border: Color,
    pub danger: Color,
    pub success: Color,
    pub warning: Color,
}

impl From<&ThemeConfig> for Palette {
    fn from(cfg: &ThemeConfig) -> Self {
        let bg = to_color(cfg.bg_rgba());
        let sidebar_bg = to_color(cfg.sidebar_rgba());
        let accent = to_color(cfg.accent_rgba());
        // Pre-blended selection fill (Breeze-style deep cyan tint, crisp on both 8-bit and 10-bit surfaces).
        let accent_soft = Color::from_rgba(
            bg.r * 0.74 + accent.r * 0.26,
            bg.g * 0.74 + accent.g * 0.26,
            bg.b * 0.74 + accent.b * 0.26,
            0.96,
        );
        let sidebar_active = Color::from_rgba(
            sidebar_bg.r * 0.65 + accent.r * 0.35,
            sidebar_bg.g * 0.65 + accent.g * 0.35,
            sidebar_bg.b * 0.65 + accent.b * 0.35,
            0.98,
        );
        Self {
            bg,
            sidebar_bg,
            surface: to_color(cfg.surface_rgba()),
            surface_hover: to_color(cfg.surface_hover_rgba()),
            accent,
            accent_soft,
            sidebar_active,
            text: to_color(cfg.text_rgba()),
            text_muted: to_color(cfg.text_muted_rgba()),
            border: to_color(cfg.border_rgba()),
            danger: to_color(cfg.danger_rgba()),
            success: to_color(cfg.success_rgba()),
            warning: to_color(cfg.warning_rgba()),
        }
    }
}

pub fn to_color(c: Rgba) -> Color {
    Color::from_rgba(c.r, c.g, c.b, c.a)
}

pub fn to_iced_theme(cfg: &ThemeConfig) -> Theme {
    let p = Palette::from(cfg);
    Theme::custom(
        cfg.name.clone(),
        iced::theme::Palette {
            background: p.bg,
            text: p.text,
            primary: p.accent,
            success: p.success,
            warning: p.warning,
            danger: p.danger,
        },
    )
}

pub fn root_container(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.bg)),
        text_color: Some(p.text),
        ..Default::default()
    }
}

pub fn header_container(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.sidebar_bg)),
        text_color: Some(p.text),
        ..Default::default()
    }
}

pub fn sidebar_container(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.sidebar_bg)),
        text_color: Some(p.text),
        ..Default::default()
    }
}

pub fn location_bar_container(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.bg)),
        text_color: Some(p.text),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 5.0.into(),
        },
        ..Default::default()
    }
}

pub fn pane_container(p: Palette, show_focus_border: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.bg)),
        text_color: Some(p.text),
        border: Border {
            color: if show_focus_border {
                p.accent
            } else {
                Color::TRANSPARENT
            },
            width: if show_focus_border { 1.0 } else { 0.0 },
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn card_container(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.sidebar_bg)),
        text_color: Some(p.text),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.48),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        },
        ..Default::default()
    }
}

pub fn status_pill_container(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.sidebar_bg)),
        text_color: Some(p.text),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn backdrop_dim_container() -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.48))),
        ..Default::default()
    }
}

pub fn backdrop_clear_container() -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: None,
        ..Default::default()
    }
}

/// Clean Dolphin Breeze Dark grid card: completely seamless when unselected,
/// deep cyan tint + crisp `#3daee9` rounded border when selected or drop target.
pub fn grid_card_container(
    p: Palette,
    selected: bool,
    drop_target: bool,
) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: if drop_target {
            Some(Background::Color(p.sidebar_active))
        } else if selected {
            Some(Background::Color(p.accent_soft))
        } else {
            None
        },
        text_color: Some(p.text),
        border: Border {
            color: if drop_target || selected {
                p.accent
            } else {
                Color::TRANSPARENT
            },
            width: if drop_target {
                2.0
            } else if selected {
                1.5
            } else {
                0.0
            },
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn row_container(
    p: Palette,
    selected: bool,
    drop_target: bool,
    striped: bool,
) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let bg = if drop_target {
            Some(Background::Color(p.sidebar_active))
        } else if selected {
            Some(Background::Color(p.accent_soft))
        } else if striped {
            Some(Background::Color(Color {
                a: 0.14,
                ..p.surface
            }))
        } else {
            None
        };
        container::Style {
            background: bg,
            text_color: Some(p.text),
            border: Border {
                color: if drop_target || selected {
                    p.accent
                } else {
                    Color::TRANSPARENT
                },
                width: if drop_target {
                    2.0
                } else if selected {
                    1.2
                } else {
                    0.0
                },
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn drag_pill_container(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.sidebar_bg)),
        text_color: Some(p.text),
        border: Border {
            color: p.accent,
            width: 1.5,
            radius: 8.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.55),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 14.0,
        },
        ..Default::default()
    }
}

pub fn sidebar_item_button(
    p: Palette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if active {
            p.sidebar_active
        } else {
            match status {
                button::Status::Hovered => p.surface,
                button::Status::Pressed => p.surface_hover,
                _ => Color::TRANSPARENT,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.text,
            border: Border {
                color: if active {
                    Color {
                        a: 0.65,
                        ..p.accent
                    }
                } else {
                    Color::TRANSPARENT
                },
                width: if active { 1.0 } else { 0.0 },
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn ghost_button(p: Palette, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered => p.surface,
            button::Status::Pressed => p.surface_hover,
            _ if active => p.surface,
            _ => Color::TRANSPARENT,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.accent } else { p.text },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 5.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn accent_button(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered => Color {
                a: 0.88,
                ..p.accent
            },
            button::Status::Pressed => Color {
                a: 0.72,
                ..p.accent
            },
            _ => p.accent,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: Color::from_rgb(0.06, 0.08, 0.11),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 5.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn danger_button(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered => Color {
                a: 0.85,
                ..p.danger
            },
            _ => p.danger,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: Color::WHITE,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 5.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn input_style(p: Palette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let border_color = match status {
            text_input::Status::Focused { .. } => p.accent,
            text_input::Status::Hovered => p.surface_hover,
            _ => p.border,
        };
        text_input::Style {
            background: Background::Color(p.bg),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 5.0.into(),
            },
            icon: p.text_muted,
            placeholder: p.text_muted,
            value: p.text,
            selection: p.accent_soft,
        }
    }
}

pub fn progress_bar_style(p: Palette) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_| progress_bar::Style {
        background: Background::Color(p.bg),
        bar: Background::Color(p.accent),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 4.0.into(),
        },
    }
}
