use crate::message::Message;
use crate::state::FerrumApp;
use crate::theme_ext::{self, Palette};
use ferrum_core::FileEntry;
use ferrum_preview::PreviewContent;
use iced::widget::{
    Space, button, column, container, image, rich_text, row, rule, scrollable, span, text,
};
use iced::{Alignment, Color, Element, Font, Length};

pub fn view_preview_drawer(app: &FerrumApp, p: Palette) -> Element<'_, Message> {
    let inner: Element<'_, Message> = match &app.preview_drawer {
        None => container(
            text("Selecciona un elemento para previsualizar")
                .size(12)
                .color(p.text_muted),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into(),
        Some(state) => column![
            row![
                text("VISTA PREVIA").size(11).color(p.text_muted),
                Space::new().width(Length::Fill),
                button(text("⤢").size(12))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([2, 6])
                    .on_press(Message::OpenQuickLook),
                button(text("×").size(12))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([2, 6])
                    .on_press(Message::TogglePreviewDrawer),
            ]
            .align_y(Alignment::Center),
            rule::horizontal(1),
            render_preview_body(
                &state.entry,
                state.content.as_ref(),
                state.loading,
                p,
                false
            ),
        ]
        .spacing(8)
        .padding(10)
        .into(),
    };

    container(inner)
        .width(Length::Fixed(310.0))
        .height(Length::Fill)
        .style(theme_ext::sidebar_container(p))
        .into()
}

pub fn render_preview_body<'a>(
    entry: &'a FileEntry,
    content: Option<&'a PreviewContent>,
    loading: bool,
    p: Palette,
    expanded: bool,
) -> Element<'a, Message> {
    let preview_widget: Element<'a, Message> = if loading {
        container(
            text("Cargando vista previa...")
                .size(13)
                .color(p.text_muted),
        )
        .height(Length::Fixed(180.0))
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else {
        match content {
            Some(PreviewContent::Image {
                frame,
                original_width,
                original_height,
            }) => {
                let expected = (frame.width as usize)
                    .saturating_mul(frame.height as usize)
                    .saturating_mul(4);
                if frame.width == 0 || frame.height == 0 || frame.pixels.len() != expected {
                    return text("Imagen vacía o dañada")
                        .size(12)
                        .color(p.danger)
                        .into();
                }
                let handle = iced::widget::image::Handle::from_rgba(
                    frame.width,
                    frame.height,
                    frame.pixels.clone(),
                );
                let max_h = if expanded { 460.0 } else { 220.0 };
                column![
                    container(image(handle).height(Length::Fixed(max_h)))
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                    text(format!("Dimensiones: {original_width} × {original_height}"))
                        .size(11)
                        .color(p.text_muted),
                ]
                .spacing(6)
                .into()
            }
            Some(PreviewContent::Pdf {
                page_index,
                total_pages,
                frame,
            }) => {
                let expected = (frame.width as usize)
                    .saturating_mul(frame.height as usize)
                    .saturating_mul(4);
                if frame.width == 0 || frame.height == 0 || frame.pixels.len() != expected {
                    return text("No se pudo renderizar la página del PDF")
                        .size(12)
                        .color(p.danger)
                        .into();
                }
                let handle = iced::widget::image::Handle::from_rgba(
                    frame.width,
                    frame.height,
                    frame.pixels.clone(),
                );
                let max_h = if expanded { 480.0 } else { 240.0 };
                let prev = (*page_index > 0).then(|| Message::QuickLookPage(*page_index - 1));
                let next = (*page_index + 1 < *total_pages)
                    .then(|| Message::QuickLookPage(*page_index + 1));

                column![
                    row![
                        button(text("◀").size(12))
                            .style(theme_ext::ghost_button(p, false))
                            .padding([3, 8])
                            .on_press_maybe(prev),
                        text(format!("Página {} / {total_pages}", page_index + 1))
                            .size(12)
                            .color(p.text_muted),
                        button(text("▶").size(12))
                            .style(theme_ext::ghost_button(p, false))
                            .padding([3, 8])
                            .on_press_maybe(next),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    container(image(handle).height(Length::Fixed(max_h)))
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                ]
                .spacing(6)
                .into()
            }
            Some(PreviewContent::Code {
                language,
                lines,
                truncated,
            }) => {
                let mut code_col = column![].spacing(1);
                for (i, line) in lines.iter().enumerate() {
                    let mut spans: Vec<iced::widget::text::Span<'_, Message>> =
                        vec![span(format!("{:>3}  ", i + 1)).color(p.text_muted)];
                    for tok in line {
                        spans.push(
                            span(tok.text.clone()).color(Color::from_rgb8(tok.r, tok.g, tok.b)),
                        );
                    }
                    code_col = code_col.push(rich_text(spans).font(Font::MONOSPACE).size(12));
                }
                if *truncated {
                    code_col =
                        code_col.push(text("… vista previa truncada …").size(11).color(p.warning));
                }
                column![
                    text(format!("Lenguaje: {language}"))
                        .size(11)
                        .color(p.accent),
                    scrollable(code_col).height(Length::Fixed(if expanded {
                        440.0
                    } else {
                        260.0
                    })),
                ]
                .spacing(6)
                .into()
            }
            Some(PreviewContent::Text { content, truncated }) => {
                let mut txt = column![text(content).font(Font::MONOSPACE).size(12)];
                if *truncated {
                    txt = txt.push(text("… truncado …").size(11).color(p.warning));
                }
                scrollable(txt)
                    .height(Length::Fixed(if expanded { 440.0 } else { 260.0 }))
                    .into()
            }
            Some(PreviewContent::Directory {
                item_count,
                sample_names,
            }) => {
                let mut col = column![
                    text(format!("Carpeta con {item_count} elemento(s)"))
                        .size(13)
                        .color(p.accent)
                ]
                .spacing(4);
                for name in sample_names {
                    col = col.push(text(format!("• {name}")).size(12).color(p.text_muted));
                }
                col.into()
            }
            Some(PreviewContent::MetadataOnly { reason }) => {
                text(reason).size(12).color(p.text_muted).into()
            }
            None => text("Sin vista previa disponible")
                .size(12)
                .color(p.text_muted)
                .into(),
        }
    };

    let modified = entry
        .modified
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| "—".to_string());

    let meta_col = column![
        text(&entry.name).size(14).color(p.text),
        text(format!("Tamaño: {}", entry.human_size()))
            .size(12)
            .color(p.text_muted),
        text(format!("MIME: {}", entry.mime_type))
            .size(12)
            .color(p.text_muted),
        text(format!("Permisos: {}", entry.permissions.to_rwx_string()))
            .size(12)
            .color(p.text_muted),
        text(format!("Modificado: {modified}"))
            .size(12)
            .color(p.text_muted),
    ]
    .spacing(3);

    column![preview_widget, rule::horizontal(1), meta_col]
        .spacing(10)
        .into()
}
