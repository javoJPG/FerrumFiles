use crate::icons;
use crate::message::Message;
use crate::state::{DropTarget, FerrumApp};
use crate::theme_ext::{self, Palette};
use ferrum_core::{VfsUri, format_bytes};
use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, svg, text};
use iced::{Alignment, Element, Length};
use std::path::PathBuf;

pub fn view_sidebar(app: &FerrumApp, p: Palette) -> Element<'_, Message> {
    let pane = app.active_pane;
    let current = app.pane(pane).tab().current_uri();

    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    let home_path = PathBuf::from(&home);

    let places: Vec<(&str, svg::Handle, VfsUri)> = vec![
        (
            "Carpeta personal",
            icons::home(),
            VfsUri::from_local_path(&home_path),
        ),
        (
            "Escritorio",
            icons::desktop(),
            VfsUri::from_local_path(first_existing(&home_path, &["Escritorio", "Desktop"])),
        ),
        (
            "Documentos",
            icons::documents(),
            VfsUri::from_local_path(first_existing(&home_path, &["Documentos", "Documents"])),
        ),
        (
            "Descargas",
            icons::downloads(),
            VfsUri::from_local_path(first_existing(&home_path, &["Descargas", "Downloads"])),
        ),
        (
            "Música",
            icons::music(),
            VfsUri::from_local_path(first_existing(&home_path, &["Música", "Music"])),
        ),
        (
            "Imágenes",
            icons::pictures(),
            VfsUri::from_local_path(first_existing(&home_path, &["Imágenes", "Pictures"])),
        ),
        (
            "Vídeos",
            icons::videos(),
            VfsUri::from_local_path(first_existing(&home_path, &["Vídeos", "Videos"])),
        ),
        ("Papelera", icons::trash(), VfsUri::trash_root()),
    ];

    let mut col = column![section_header("Lugares", p)]
        .spacing(2)
        .width(Length::Fill);

    for (label, icon, uri) in places {
        let active = current == &uri || app.is_drop_target(&uri);
        col = col.push(sidebar_drop_btn(
            label,
            icon,
            active,
            uri.clone(),
            Message::Navigate(pane, uri),
            p,
        ));
    }

    // Remotos (Red SFTP/SMB)
    col = col
        .push(Space::new().height(12))
        .push(section_header("Remotos", p))
        .push(sidebar_btn(
            "Red",
            icons::network(),
            false,
            Message::OpenConnectDialog,
            p,
        ));

    for (idx, net) in app.config.network_bookmarks.iter().enumerate() {
        if let Ok(uri) = VfsUri::parse(&net.uri) {
            let active = current == &uri || app.is_drop_target(&uri);
            col = col.push(
                row![
                    sidebar_drop_btn(
                        &net.name,
                        icons::network(),
                        active,
                        uri.clone(),
                        Message::Navigate(pane, uri),
                        p
                    ),
                    button(text("×").size(12).color(p.text_muted))
                        .padding([4, 6])
                        .style(theme_ext::ghost_button(p, false))
                        .on_press(Message::RemoveNetworkBookmark(idx)),
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            );
        }
    }

    // Marcadores (only shown when user adds bookmarks, keeping sidebar ultra clean)
    if !app.config.bookmarks.is_empty() {
        col = col
            .push(Space::new().height(12))
            .push(section_header("Marcadores", p));

        for (idx, bm) in app.config.bookmarks.iter().enumerate() {
            if let Ok(uri) = VfsUri::parse(bm) {
                let label = uri.file_name().unwrap_or(bm).to_string();
                let active = current == &uri || app.is_drop_target(&uri);
                col = col.push(
                    row![
                        sidebar_drop_btn(
                            &label,
                            icons::bookmark(),
                            active,
                            uri.clone(),
                            Message::Navigate(pane, uri),
                            p
                        ),
                        button(text("×").size(12).color(p.text_muted))
                            .padding([4, 6])
                            .style(theme_ext::ghost_button(p, false))
                            .on_press(Message::RemoveBookmark(idx)),
                    ]
                    .spacing(2)
                    .align_y(Alignment::Center),
                );
            }
        }
    }

    // Dispositivos (UDisks2)
    if !app.devices.is_empty() {
        col = col
            .push(Space::new().height(12))
            .push(section_header("Dispositivos", p));

        for dev in &app.devices {
            let name = dev.display_name();
            let label = if dev.size_bytes > 0 {
                format!("{name} ({})", format_bytes(dev.size_bytes))
            } else {
                name
            };

            let mut dev_row = row![].spacing(2).align_y(Alignment::Center);
            if let Some(uri) = dev.mount_uri() {
                let active = current == &uri || app.is_drop_target(&uri);
                dev_row = dev_row.push(sidebar_drop_btn(
                    &label,
                    icons::drive(),
                    active,
                    uri.clone(),
                    Message::Navigate(pane, uri),
                    p,
                ));
                if !dev.object_path.is_empty() && (dev.removable || dev.ejectable) {
                    let msg = if dev.ejectable {
                        Message::EjectDevice(dev.clone())
                    } else {
                        Message::UnmountDevice(dev.object_path.clone())
                    };
                    dev_row = dev_row.push(
                        button(icons::ui_icon(icons::eject(), 14.0, p.text_muted))
                            .padding([5, 6])
                            .style(theme_ext::ghost_button(p, false))
                            .on_press(msg),
                    );
                }
            } else if !dev.object_path.is_empty() {
                dev_row = dev_row.push(sidebar_btn(
                    &format!("{label} (montar)"),
                    icons::drive(),
                    false,
                    Message::MountDevice(dev.object_path.clone()),
                    p,
                ));
            }
            col = col.push(dev_row);
        }
    }

    container(scrollable(col.padding([10, 6])).height(Length::Fill))
        .width(Length::Fixed(
            app.config.view.sidebar_width.clamp(170.0, 280.0),
        ))
        .height(Length::Fill)
        .style(theme_ext::sidebar_container(p))
        .into()
}

fn section_header(title: &str, p: Palette) -> Element<'_, Message> {
    container(text(title).size(12).color(p.text_muted))
        .padding([2, 8])
        .into()
}

fn sidebar_drop_btn<'a>(
    label: &str,
    icon: svg::Handle,
    active: bool,
    dest_uri: VfsUri,
    msg: Message,
    p: Palette,
) -> Element<'a, Message> {
    let btn = sidebar_btn(label, icon, active, msg, p);
    mouse_area(btn)
        .on_enter(Message::SetDropTarget(Some(DropTarget {
            dest_uri: dest_uri.clone(),
            label: label.to_string(),
        })))
        .on_exit(Message::ClearDropTargetIf(dest_uri))
        .into()
}

fn sidebar_btn<'a>(
    label: &str,
    icon: svg::Handle,
    active: bool,
    msg: Message,
    p: Palette,
) -> Element<'a, Message> {
    let icon_color = if active { p.text } else { p.text_muted };
    button(
        row![
            icons::ui_icon(icon, 16.0, icon_color),
            text(label.to_string()).size(13).color(p.text),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([6, 10])
    .style(theme_ext::sidebar_item_button(p, active))
    .on_press(msg)
    .into()
}

fn first_existing(home: &std::path::Path, candidates: &[&str]) -> PathBuf {
    for name in candidates {
        let p = home.join(name);
        if p.exists() {
            return p;
        }
    }
    home.join(candidates[0])
}
