mod icons;
mod marquee;
mod message;
mod state;
mod subscriptions;
mod theme_ext;
mod update;
mod view;

use clap::Parser;
use ferrum_config::{AppConfig, load_theme};
use iced::{Size, Task};
use state::FerrumApp;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "ferrum",
    version,
    about = "Ferrum Files — Modern, fast Linux file manager built in 100% Rust with iced"
)]
struct Cli {
    /// Initial directory, file path, or URI (file://, trash://, sftp://, smb://) to open.
    path: Option<String>,

    /// Path to a custom config.toml file.
    #[arg(long)]
    config: Option<PathBuf>,

    /// Override active theme name (e.g. breeze-dark, catppuccin-mocha, gruvbox-dark, nord).
    #[arg(long)]
    theme: Option<String>,

    /// Run headless D-Bus org.freedesktop.FileManager1 listener smoke check.
    #[arg(long)]
    dbus_service: bool,
}

fn install_crash_logger() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let report = format!("=== Ferrum Files Crash Report ===\n{info}\n\nBacktrace:\n{bt}\n");
        if let Ok(home) = std::env::var("HOME") {
            let log_dir = PathBuf::from(home).join(".cache/ferrum");
            let _ = std::fs::create_dir_all(&log_dir);
            let _ = std::fs::write(log_dir.join("crash.log"), &report);
        }
        eprintln!("{report}");
        default_hook(info);
    }));
}

fn load_window_icon() -> Option<iced::window::Icon> {
    const ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/ferrum-files-64.png");
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    iced::window::icon::from_rgba(img.into_raw(), w, h).ok()
}

fn main() -> iced::Result {
    install_crash_logger();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let start_path = cli.path;
    let config_path = cli.config;
    let theme_override = cli.theme;

    let preview_cfg = AppConfig::load_or_default(config_path.as_deref());
    let theme_name = theme_override.clone().unwrap_or(preview_cfg.general.theme);
    let wants_transparency = load_theme(&theme_name).background_opacity < 0.99;

    let window_icon = load_window_icon();

    let result = iced::application(
        move || {
            let (mut app, initial_uri) = FerrumApp::build_initial(
                start_path.clone(),
                config_path.clone(),
                theme_override.clone(),
            );
            let boot_task: Task<message::Message> = update::initial_tasks(&mut app, initial_uri);
            (app, boot_task)
        },
        update::update,
        view::view,
    )
    .title(|app: &FerrumApp| format!("{} — Ferrum Files", app.active_pane_state().tab().title()))
    .theme(|app: &FerrumApp| theme_ext::to_iced_theme(&app.theme))
    .subscription(subscriptions::subscription)
    .window(iced::window::Settings {
        size: Size::new(1180.0, 760.0),
        position: iced::window::Position::Centered,
        transparent: wants_transparency,
        icon: window_icon,
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: "io.github.ferrum_files.FerrumFiles".to_string(),
            ..Default::default()
        },
        ..Default::default()
    })
    .run();

    if let Err(ref err) = result {
        let msg = format!("Ferrum Files exited with iced error: {err:?}\n");
        if let Ok(home) = std::env::var("HOME") {
            let log_dir = PathBuf::from(home).join(".cache/ferrum");
            let _ = std::fs::create_dir_all(&log_dir);
            let _ = std::fs::write(log_dir.join("crash.log"), &msg);
        }
        eprintln!("{msg}");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{DirLoadOutcome, Message};
    use crate::state::PaneId;
    use ferrum_config::{IconSize, ViewMode};
    use ferrum_core::{FileEntry, FileKind, Permissions, SortField, VfsUri};

    fn sample_entry(name: &str) -> FileEntry {
        FileEntry {
            uri: VfsUri::from_local_path(format!("/tmp/{name}")),
            name: name.to_string(),
            kind: FileKind::File,
            symlink_target_is_dir: false,
            symlink_target: None,
            size: 128,
            modified: None,
            created: None,
            permissions: Permissions::new(0o644),
            is_hidden: false,
            mime_type: "text/plain".to_string(),
            extension: Some("txt".to_string()),
        }
    }

    #[test]
    fn headless_state_navigation_selection_and_view_build() {
        let (mut app, uri) = FerrumApp::build_initial(Some("/tmp".to_string()), None, None);
        assert_eq!(app.left_pane.tab().current_uri(), &uri);

        // Verify percent-encoded file:// URI from desktop %U argument parses cleanly.
        let (_, decoded_uri) =
            FerrumApp::build_initial(Some("file:///tmp".to_string()), None, None);
        assert_eq!(decoded_uri, VfsUri::from_local_path("/tmp"));

        // Populate entries and verify single-click keeps item selected.
        let entries = vec![
            sample_entry("a.txt"),
            sample_entry("b.txt"),
            sample_entry("c.txt"),
        ];
        let u0 = entries[0].uri.clone();
        let u1 = entries[1].uri.clone();
        let u2 = entries[2].uri.clone();
        app.left_pane.tab_mut().entries = entries.clone();
        app.left_pane.tab_mut().visible_indices = vec![0, 1, 2];

        let _ = update::update(&mut app, Message::ClickEntry(PaneId::Left, u0.clone(), 0));
        assert!(app.left_pane.tab().selection.contains(&u0));
        assert_eq!(app.left_pane.tab().selection.len(), 1);

        // Regression test: stale/cancelled DirLoaded and RefreshDevices must NEVER clear selection.
        let tab_id = app.left_pane.tab().id;
        app.load_gen.insert(PaneId::Left, 5);
        let _ = update::update(
            &mut app,
            Message::DirLoaded {
                pane: PaneId::Left,
                tab_id,
                load_gen: 4, // stale generation with empty list
                uri: uri.clone(),
                outcome: DirLoadOutcome::Loaded(Vec::new()),
            },
        );
        assert!(app.left_pane.tab().selection.contains(&u0));

        let _ = update::update(
            &mut app,
            Message::DirLoaded {
                pane: PaneId::Left,
                tab_id,
                load_gen: 5,
                uri: uri.clone(),
                outcome: DirLoadOutcome::Cancelled,
            },
        );
        assert!(app.left_pane.tab().selection.contains(&u0));

        let _ = update::update(
            &mut app,
            Message::DirLoaded {
                pane: PaneId::Left,
                tab_id,
                load_gen: 5,
                uri: uri.clone(),
                outcome: DirLoadOutcome::Loaded(entries),
            },
        );
        assert!(app.left_pane.tab().selection.contains(&u0));

        let _ = update::update(&mut app, Message::DevicesLoaded(Vec::new()));
        assert!(app.left_pane.tab().selection.contains(&u0));

        // Rubber-band (marquee) multi-selection & additive Ctrl marquee.
        let _ = update::update(&mut app, Message::MarqueeStart(PaneId::Left));
        let _ = update::update(
            &mut app,
            Message::MarqueeUpdate(PaneId::Left, vec![u0.clone(), u1.clone()], Some(1)),
        );
        let _ = update::update(&mut app, Message::MarqueeEnd(PaneId::Left));
        assert_eq!(app.left_pane.tab().selection.len(), 2);
        assert!(app.left_pane.tab().selection.contains(&u0));
        assert!(app.left_pane.tab().selection.contains(&u1));

        // Right-clicking one of the multi-selected items keeps all selected items intact.
        let _ = update::update(
            &mut app,
            Message::OpenContextMenuByIndex(PaneId::Left, Some(1)),
        );
        assert_eq!(app.left_pane.tab().selection.len(), 2);
        let _ = update::update(&mut app, Message::CloseModal);

        // Additive Ctrl marquee keeps previous selection and adds u2.
        app.modifiers = iced::keyboard::Modifiers::CTRL;
        let _ = update::update(&mut app, Message::ClearSelection(PaneId::Left));
        assert_eq!(app.left_pane.tab().selection.len(), 2);
        let _ = update::update(&mut app, Message::MarqueeStart(PaneId::Left));
        let _ = update::update(
            &mut app,
            Message::MarqueeUpdate(PaneId::Left, vec![u2.clone()], Some(2)),
        );
        let _ = update::update(&mut app, Message::MarqueeEnd(PaneId::Left));
        assert_eq!(app.left_pane.tab().selection.len(), 3);
        app.modifiers = iced::keyboard::Modifiers::empty();

        // Icon size changes & zoom work across all views and survive self-triggered ReloadConfig.
        let _ = update::update(&mut app, Message::ToggleViewMenu);
        {
            let _el = view::view(&app);
        }
        let _ = update::update(&mut app, Message::SetIconSize(IconSize::Large));
        assert_eq!(app.icon_size, IconSize::Large);
        let _ = update::update(&mut app, Message::ReloadConfig);
        assert_eq!(app.icon_size, IconSize::Large);
        let _ = update::update(&mut app, Message::ZoomIconsIn);
        assert_eq!(app.icon_size, IconSize::ExtraLarge);
        let _ = update::update(&mut app, Message::ZoomIconsOut);
        assert_eq!(app.icon_size, IconSize::Large);

        for mode in [ViewMode::Grid, ViewMode::Compact, ViewMode::List] {
            let _ = update::update(&mut app, Message::SetViewMode(PaneId::Left, mode));
            let _el = view::view(&app);
        }

        // Verify CutSelected dims items across all views and clears on CopySelected / Move completion.
        let _ = update::update(&mut app, Message::CutSelected);
        assert!(app.cut_uris.contains(&u0));
        for mode in [ViewMode::Grid, ViewMode::Compact, ViewMode::List] {
            let _ = update::update(&mut app, Message::SetViewMode(PaneId::Left, mode));
            let _el = view::view(&app);
        }
        let _ = update::update(&mut app, Message::CopySelected);
        assert!(app.cut_uris.is_empty());

        // Verify embedded PNG window icon decodes cleanly.
        assert!(load_window_icon().is_some());

        // Verify internal file drag-and-drop rejects self-drop, accepts valid folder, and renders drag badge.
        let _ = update::update(&mut app, Message::ClickEntry(PaneId::Left, u0.clone(), 0));
        let _ = update::update(&mut app, Message::StartFileDrag(PaneId::Left, u0.clone()));
        assert!(app.file_drag.is_some());
        let _ = update::update(
            &mut app,
            Message::SetDropTarget(Some(crate::state::DropTarget {
                dest_uri: u0.clone(),
                label: "self".to_string(),
            })),
        );
        assert!(app.file_drag.as_ref().unwrap().hover_target.is_none());
        let dest_dir = VfsUri::from_local_path("/tmp/dest_folder");
        let _ = update::update(
            &mut app,
            Message::SetDropTarget(Some(crate::state::DropTarget {
                dest_uri: dest_dir.clone(),
                label: "dest_folder".to_string(),
            })),
        );
        assert!(app.is_drop_target(&dest_dir));
        {
            let _el = view::view(&app);
        }
        let _ = update::update(&mut app, Message::CancelFileDrag);
        assert!(app.file_drag.is_none());

        // Verify floating progress card builds cleanly for an active compression job.
        let _ = update::update(
            &mut app,
            Message::JobEventReceived(ferrum_jobs::JobEvent::Updated(ferrum_jobs::JobSnapshot {
                id: 99,
                title: "Comprimiendo proyecto.zip".to_string(),
                status: ferrum_jobs::JobStatus::Running,
                progress: ferrum_jobs::JobProgress {
                    items_done: 4,
                    items_total: 10,
                    bytes_done: 4096,
                    bytes_total: 10240,
                    current_item: "src/main.rs".to_string(),
                    speed_bps: 2_000_000,
                },
                pausable: false,
            })),
        );
        {
            let _el = view::view(&app);
        }

        let _ = update::update(&mut app, Message::ToggleHamburgerMenu);
        {
            let _el = view::view(&app);
        }
        let _ = update::update(&mut app, Message::CloseModal);

        // Toggle split pane & sort & regression test large scroll offset.
        let _ = update::update(&mut app, Message::ToggleSplitPane);
        assert!(app.right_pane.is_some());
        let _ = update::update(&mut app, Message::ToggleSort(PaneId::Left, SortField::Size));
        app.left_pane.tab_mut().scroll_offset_y = 9500.0;
        let _ = update::update(&mut app, Message::SetViewMode(PaneId::Left, ViewMode::Grid));
        let _ = update::update(&mut app, Message::FilterChanged(PaneId::Left, "zzz".into()));
        let _ = update::update(
            &mut app,
            Message::Navigate(PaneId::Left, VfsUri::from_local_path("/")),
        );
        assert!(app.left_pane.tab().history.can_go_back());
        let _ = update::update(&mut app, Message::GoBack(PaneId::Left));
        {
            let _el = view::view(&app);
        }
    }
}
