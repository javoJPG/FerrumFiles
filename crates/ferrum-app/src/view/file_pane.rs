use crate::icons;
use crate::marquee::{selectable_item, selectable_pane};
use crate::message::Message;
use crate::state::{FerrumApp, PaneId};
use crate::theme_ext::{self, Palette};
use crate::update::{filter_input_id, pane_scroll_id};
use crate::view::truncate_str;
use ferrum_config::ViewMode;
use ferrum_core::{Scheme, SortField, SortOrder};
use iced::widget::{
    Space, button, column, container, image, mouse_area, row, rule, scrollable, text, text_input,
};
use iced::{Alignment, Color, Element, Length};

pub fn view_pane(app: &FerrumApp, pane_id: PaneId, p: Palette) -> Element<'_, Message> {
    let pane = app.pane(pane_id);
    let tab = pane.tab();
    let show_focus_border = (app.right_pane.is_some() && app.active_pane == pane_id)
        || app.is_drop_target(tab.current_uri());

    let mut pane_col = column![];

    // In Dual-Pane mode, show a subtle per-pane path strip so you always know which folder each pane displays.
    if app.right_pane.is_some() {
        let strip = button(
            text(tab.current_uri().display_string())
                .size(12)
                .color(if show_focus_border {
                    p.accent
                } else {
                    p.text_muted
                })
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .padding([4, 10])
        .style(theme_ext::ghost_button(p, show_focus_border))
        .on_press(Message::FocusPane(pane_id));
        pane_col = pane_col.push(strip).push(rule::horizontal(1));
    }

    // Collapsible inline Search / Filter bar (only appears when user clicks 🔍 or presses / or Ctrl+F).
    if pane.search_bar_open {
        let search_strip: Element<'_, Message> = if pane.recursive_search {
            row![
                text_input("Buscar en subcarpetas...", &pane.search_query)
                    .id(filter_input_id(pane_id))
                    .on_input(move |v| Message::SearchInputChanged(pane_id, v))
                    .on_submit(Message::SubmitSearch(pane_id))
                    .style(theme_ext::input_style(p))
                    .padding([5, 8])
                    .size(12)
                    .width(Length::Fill),
                button(text("Buscar").size(12))
                    .style(theme_ext::accent_button(p))
                    .padding([5, 10])
                    .on_press(Message::SubmitSearch(pane_id)),
                button(text("Solo esta carpeta").size(12))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([5, 8])
                    .on_press(Message::ToggleRecursiveSearch(pane_id)),
                button(text("×").size(13))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([4, 8])
                    .on_press(Message::ToggleSearchBar(pane_id)),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .padding([6, 10])
            .into()
        } else {
            row![
                text_input("Filtrar esta carpeta...", &tab.filter_query)
                    .id(filter_input_id(pane_id))
                    .on_input(move |v| Message::FilterChanged(pane_id, v))
                    .style(theme_ext::input_style(p))
                    .padding([5, 8])
                    .size(12)
                    .width(Length::Fill),
                button(text("Buscar en subcarpetas").size(12))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([5, 8])
                    .on_press(Message::ToggleRecursiveSearch(pane_id)),
                button(text("×").size(13))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([4, 8])
                    .on_press(Message::ToggleSearchBar(pane_id)),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .padding([6, 10])
            .into()
        };

        pane_col = pane_col
            .push(container(search_strip).style(theme_ext::header_container(p)))
            .push(rule::horizontal(1));
    }

    // Optional Trash action bar
    if tab.current_uri().scheme() == &Scheme::Trash {
        let trash_bar = container(
            row![
                text("Papelera").size(12).color(p.warning),
                Space::new().width(Length::Fill),
                button(text("Vaciar papelera").size(12))
                    .style(theme_ext::danger_button(p))
                    .padding([4, 10])
                    .on_press(Message::EmptyTrash),
            ]
            .align_y(Alignment::Center)
            .padding([6, 12]),
        )
        .style(theme_ext::header_container(p));
        pane_col = pane_col.push(trash_bar).push(rule::horizontal(1));
    }

    // Main content body (no competing outer mouse_area wrapping entries!)
    let body: Element<'_, Message> = if pane.recursive_search {
        view_search_results(app, pane_id, p)
    } else if let Some(ref err) = tab.error {
        container(
            column![
                text("No se pudo abrir la ubicación")
                    .size(15)
                    .color(p.danger),
                text(err).size(13).color(p.text_muted),
                button(text("Reintentar").size(13))
                    .style(theme_ext::accent_button(p))
                    .padding([6, 14])
                    .on_press(Message::Refresh(pane_id)),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else if tab.loading && tab.entries.is_empty() {
        container(text("Cargando…").size(13).color(p.text_muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
    } else if tab.visible_indices.is_empty() {
        mouse_area(
            container(text("Carpeta vacía").size(13).color(p.text_muted))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .on_press(Message::ClearSelection(pane_id))
        .on_right_press(Message::OpenContextMenu(pane_id, None))
        .into()
    } else {
        match tab.view_mode {
            ViewMode::Grid => view_virtual_grid(app, pane_id, p),
            ViewMode::Compact => view_virtual_compact(app, pane_id, p),
            ViewMode::List => view_virtual_list(app, pane_id, p),
        }
    };

    pane_col = pane_col.push(body);

    container(pane_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme_ext::pane_container(p, show_focus_border))
        .into()
}

/// Clean Dolphin Breeze Dark Icon/Grid View (default) with rubber-band multi-selection.
fn view_virtual_grid(app: &FerrumApp, pane_id: PaneId, p: Palette) -> Element<'_, Message> {
    let tab = app.pane(pane_id).tab();
    let total = tab.visible_indices.len();
    let cols = app.grid_columns();
    let icon_px = app.icon_size.icon_px();
    let card_h = app.icon_size.card_height();
    let label_size = app.icon_size.grid_label_size();
    let label_chars = app.icon_size.grid_label_chars();
    let row_h = card_h + 10.0;
    let total_rows = total.div_ceil(cols);

    let overscan_rows = 2usize;
    let first_row = (tab.scroll_offset_y / row_h).floor().max(0.0) as usize;
    let start_row = first_row.saturating_sub(overscan_rows).min(total_rows);
    let vis_rows = ((tab.viewport_height / row_h).ceil() as usize) + overscan_rows * 2;
    let end_row = first_row
        .saturating_add(vis_rows)
        .clamp(start_row, total_rows);

    let top_spacer = start_row as f32 * row_h;
    let bottom_spacer = total_rows.saturating_sub(end_row) as f32 * row_h;
    let content_h = (total_rows as f32 * row_h - 10.0).max(0.0) + 28.0;
    let filler_h = (tab.viewport_height - content_h).max(160.0);

    // Build rows in an inner column with `spacing(10)` inside a zero-spacing outer column
    // so `top_spacer + rows_col + bottom_spacer` has 100% invariant height across all scroll offsets!
    let mut rows_col = column![].spacing(10).width(Length::Fill);

    for r in start_row..end_row {
        let mut r_row = row![].spacing(10).width(Length::Fill);
        for c in 0..cols {
            let vis_idx = r * cols + c;
            if vis_idx < total {
                let entry = &tab.entries[tab.visible_indices[vis_idx]];
                let selected = tab.selection.contains(&entry.uri);
                let is_cut = app.cut_uris.contains(&entry.uri);
                let icon_opacity: f32 = if is_cut { 0.42 } else { 1.0 };
                let label_color = if is_cut {
                    Color { a: 0.48, ..p.text }
                } else {
                    p.text
                };

                let graphic: Element<'_, Message> =
                    if let Some(handle) = app.thumb_handles.get(&entry.uri) {
                        container(
                            image(handle.clone())
                                .width(Length::Fixed(icon_px))
                                .height(Length::Fixed(icon_px))
                                .opacity(icon_opacity),
                        )
                        .height(Length::Fixed(icon_px + 4.0))
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .into()
                    } else {
                        container(icons::entry_icon(entry, icon_px).opacity(icon_opacity))
                            .height(Length::Fixed(icon_px + 4.0))
                            .center_x(Length::Fill)
                            .center_y(Length::Fill)
                            .into()
                    };

                let label = text(wrap_label_two_lines(&entry.name, label_chars))
                    .size(label_size)
                    .color(label_color)
                    .align_x(Alignment::Center);

                let card = container(
                    column![graphic, label]
                        .spacing(6)
                        .align_x(Alignment::Center),
                )
                .width(Length::FillPortion(1))
                .height(Length::Fixed(card_h))
                .padding([8, 6])
                .center_x(Length::Fill)
                .style(theme_ext::grid_card_container(
                    p,
                    selected,
                    app.is_drop_target(&entry.uri),
                ));

                r_row = r_row.push(selectable_item(
                    vis_idx,
                    entry.uri.clone(),
                    entry.is_traversable_dir(),
                    entry.name.clone(),
                    card,
                ));
            } else {
                r_row = r_row.push(
                    container(Space::new().height(Length::Fixed(card_h)))
                        .width(Length::FillPortion(1)),
                );
            }
        }
        rows_col = rows_col.push(r_row);
    }

    let grid_col = column![
        Space::new().height(top_spacer),
        rows_col,
        Space::new().height(bottom_spacer),
        Space::new().width(Length::Fill).height(filler_h),
    ]
    .spacing(0)
    .padding([14, 16])
    .width(Length::Fill);

    let interactive = selectable_pane(
        pane_id,
        tab.current_uri().clone(),
        tab.title(),
        p.accent,
        app.modifiers.control(),
        app.file_drag.as_ref().map(|d| d.source_pane),
        grid_col,
    );

    scrollable(interactive)
        .id(pane_scroll_id(pane_id))
        .height(Length::Fill)
        .width(Length::Fill)
        .on_scroll(move |vp| Message::Scrolled(pane_id, vp))
        .into()
}

/// Compact multi-column view (icon + name side by side) with live icon sizing and marquee selection.
fn view_virtual_compact(app: &FerrumApp, pane_id: PaneId, p: Palette) -> Element<'_, Message> {
    let tab = app.pane(pane_id).tab();
    let total = tab.visible_indices.len();
    let cols = app.compact_columns();
    let icon_px = app.icon_size.compact_icon_px();
    let row_h = app.icon_size.compact_row_height();
    let stride_h = row_h + 2.0;
    let label_size = app.icon_size.list_label_size();
    let total_rows = total.div_ceil(cols);

    let overscan_rows = 4usize;
    let first_row = (tab.scroll_offset_y / stride_h).floor().max(0.0) as usize;
    let start_row = first_row.saturating_sub(overscan_rows).min(total_rows);
    let vis_rows = ((tab.viewport_height / stride_h).ceil() as usize) + overscan_rows * 2;
    let end_row = first_row
        .saturating_add(vis_rows)
        .clamp(start_row, total_rows);

    let top_spacer = start_row as f32 * stride_h;
    let bottom_spacer = total_rows.saturating_sub(end_row) as f32 * stride_h;
    let content_h = (total_rows as f32 * stride_h - 2.0).max(0.0) + 16.0;
    let filler_h = (tab.viewport_height - content_h).max(160.0);

    let mut rows_col = column![].spacing(2).width(Length::Fill);

    for r in start_row..end_row {
        let mut r_row = row![].spacing(6).width(Length::Fill);
        for c in 0..cols {
            let vis_idx = r * cols + c;
            if vis_idx < total {
                let entry = &tab.entries[tab.visible_indices[vis_idx]];
                let selected = tab.selection.contains(&entry.uri);
                let is_cut = app.cut_uris.contains(&entry.uri);
                let icon_opacity: f32 = if is_cut { 0.42 } else { 1.0 };
                let label_color = if is_cut {
                    Color { a: 0.48, ..p.text }
                } else {
                    p.text
                };

                let icon_el: Element<'_, Message> = if icon_px >= 28.0
                    && let Some(handle) = app.thumb_handles.get(&entry.uri)
                {
                    image(handle.clone())
                        .width(Length::Fixed(icon_px))
                        .height(Length::Fixed(icon_px))
                        .opacity(icon_opacity)
                        .into()
                } else {
                    icons::entry_icon(entry, icon_px)
                        .opacity(icon_opacity)
                        .into()
                };

                let cell = container(
                    row![
                        icon_el,
                        text(truncate_str(&entry.name, 26))
                            .size(label_size)
                            .color(label_color),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .padding([0, 8]),
                )
                .width(Length::FillPortion(1))
                .height(Length::Fixed(row_h))
                .align_y(Alignment::Center)
                .style(theme_ext::row_container(
                    p,
                    selected,
                    app.is_drop_target(&entry.uri),
                    false,
                ));

                r_row = r_row.push(selectable_item(
                    vis_idx,
                    entry.uri.clone(),
                    entry.is_traversable_dir(),
                    entry.name.clone(),
                    cell,
                ));
            } else {
                r_row = r_row.push(
                    container(Space::new().height(Length::Fixed(row_h)))
                        .width(Length::FillPortion(1)),
                );
            }
        }
        rows_col = rows_col.push(r_row);
    }

    let col = column![
        Space::new().height(top_spacer),
        rows_col,
        Space::new().height(bottom_spacer),
        Space::new().width(Length::Fill).height(filler_h),
    ]
    .spacing(0)
    .padding([8, 10])
    .width(Length::Fill);

    let interactive = selectable_pane(
        pane_id,
        tab.current_uri().clone(),
        tab.title(),
        p.accent,
        app.modifiers.control(),
        app.file_drag.as_ref().map(|d| d.source_pane),
        col,
    );

    scrollable(interactive)
        .id(pane_scroll_id(pane_id))
        .height(Length::Fill)
        .width(Length::Fill)
        .on_scroll(move |vp| Message::Scrolled(pane_id, vp))
        .into()
}

/// Detailed list view with sortable columns, scalable icons, and rubber-band multi-selection.
fn view_virtual_list(app: &FerrumApp, pane_id: PaneId, p: Palette) -> Element<'_, Message> {
    let tab = app.pane(pane_id).tab();
    let total = tab.visible_indices.len();
    let icon_px = app.icon_size.list_icon_px();
    let row_h = app.icon_size.list_row_height();
    let label_size = app.icon_size.list_label_size();

    let sort_arrow = |f: SortField| -> &str {
        if tab.sort.field == f {
            match tab.sort.order {
                SortOrder::Ascending => " ▲",
                SortOrder::Descending => " ▼",
            }
        } else {
            ""
        }
    };

    let header = row![
        button(
            text(format!("Nombre{}", sort_arrow(SortField::Name)))
                .size(12)
                .color(p.text_muted)
        )
        .style(theme_ext::ghost_button(p, false))
        .width(Length::FillPortion(5))
        .padding([4, 8])
        .on_press(Message::ToggleSort(pane_id, SortField::Name)),
        button(
            text(format!("Tamaño{}", sort_arrow(SortField::Size)))
                .size(12)
                .color(p.text_muted)
        )
        .style(theme_ext::ghost_button(p, false))
        .width(Length::FillPortion(2))
        .padding([4, 8])
        .on_press(Message::ToggleSort(pane_id, SortField::Size)),
        button(
            text(format!("Tipo{}", sort_arrow(SortField::Kind)))
                .size(12)
                .color(p.text_muted)
        )
        .style(theme_ext::ghost_button(p, false))
        .width(Length::FillPortion(2))
        .padding([4, 8])
        .on_press(Message::ToggleSort(pane_id, SortField::Kind)),
        button(
            text(format!("Modificado{}", sort_arrow(SortField::Modified)))
                .size(12)
                .color(p.text_muted)
        )
        .style(theme_ext::ghost_button(p, false))
        .width(Length::FillPortion(2))
        .padding([4, 8])
        .on_press(Message::ToggleSort(pane_id, SortField::Modified)),
    ]
    .width(Length::Fill)
    .padding([2, 8]);

    let overscan = 8usize;
    let first = (tab.scroll_offset_y / row_h).floor().max(0.0) as usize;
    let start = first.saturating_sub(overscan).min(total);
    let visible_count = ((tab.viewport_height / row_h).ceil() as usize) + overscan * 2;
    let end = first.saturating_add(visible_count).clamp(start, total);

    let top_spacer = start as f32 * row_h;
    let bottom_spacer = total.saturating_sub(end) as f32 * row_h;
    let content_h = total as f32 * row_h + 8.0;
    let filler_h = (tab.viewport_height - content_h).max(160.0);

    let mut rows_col = column![].spacing(0).width(Length::Fill);

    for vis_idx in start..end {
        let entry = &tab.entries[tab.visible_indices[vis_idx]];
        let selected = tab.selection.contains(&entry.uri);
        let is_cut = app.cut_uris.contains(&entry.uri);
        let icon_opacity: f32 = if is_cut { 0.42 } else { 1.0 };
        let label_color = if is_cut {
            Color { a: 0.48, ..p.text }
        } else {
            p.text
        };
        let muted_color = if is_cut {
            Color {
                a: 0.42,
                ..p.text_muted
            }
        } else {
            p.text_muted
        };
        let modified = entry
            .modified
            .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|| "—".to_string());

        let icon_el: Element<'_, Message> = if icon_px >= 28.0
            && let Some(handle) = app.thumb_handles.get(&entry.uri)
        {
            image(handle.clone())
                .width(Length::Fixed(icon_px))
                .height(Length::Fixed(icon_px))
                .opacity(icon_opacity)
                .into()
        } else {
            icons::entry_icon(entry, icon_px)
                .opacity(icon_opacity)
                .into()
        };

        let row_content = row![
            row![
                icon_el,
                text(truncate_str(&entry.name, 52))
                    .size(label_size)
                    .color(label_color),
            ]
            .spacing(9)
            .align_y(Alignment::Center)
            .width(Length::FillPortion(5)),
            text(entry.human_size())
                .size(12)
                .color(muted_color)
                .width(Length::FillPortion(2)),
            text(truncate_str(&entry.mime_type, 24))
                .size(12)
                .color(muted_color)
                .width(Length::FillPortion(2)),
            text(modified)
                .size(12)
                .color(muted_color)
                .width(Length::FillPortion(2)),
        ]
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .padding([0, 8]);

        let row_box = container(row_content)
            .height(Length::Fixed(row_h))
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .style(theme_ext::row_container(
                p,
                selected,
                app.is_drop_target(&entry.uri),
                vis_idx % 2 == 1,
            ));

        rows_col = rows_col.push(selectable_item(
            vis_idx,
            entry.uri.clone(),
            entry.is_traversable_dir(),
            entry.name.clone(),
            row_box,
        ));
    }

    let list_col = column![
        Space::new().height(top_spacer),
        rows_col,
        Space::new().height(bottom_spacer),
        Space::new().width(Length::Fill).height(filler_h),
    ]
    .spacing(0)
    .padding([2, 6])
    .width(Length::Fill);

    let interactive = selectable_pane(
        pane_id,
        tab.current_uri().clone(),
        tab.title(),
        p.accent,
        app.modifiers.control(),
        app.file_drag.as_ref().map(|d| d.source_pane),
        list_col,
    );

    let scroll = scrollable(interactive)
        .id(pane_scroll_id(pane_id))
        .height(Length::Fill)
        .width(Length::Fill)
        .on_scroll(move |vp| Message::Scrolled(pane_id, vp));

    column![header, rule::horizontal(1), scroll]
        .height(Length::Fill)
        .into()
}

fn view_search_results(app: &FerrumApp, pane_id: PaneId, p: Palette) -> Element<'_, Message> {
    let pane = app.pane(pane_id);
    if pane.searching {
        return container(
            text("Buscando archivos en subcarpetas…")
                .size(13)
                .color(p.accent),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into();
    }
    if pane.search_results.is_empty() {
        return container(
            text("Escribe un nombre y pulsa Enter para buscar recursivamente")
                .size(13)
                .color(p.text_muted),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into();
    }

    let mut col = column![
        text(format!("{} resultado(s)", pane.search_results.len()))
            .size(12)
            .color(p.text_muted)
    ]
    .spacing(4)
    .padding(12);

    for hit in pane.search_results.iter().take(300) {
        let target_uri = if hit.entry.is_traversable_dir() {
            hit.entry.uri.clone()
        } else {
            hit.entry
                .uri
                .parent()
                .unwrap_or_else(|| hit.entry.uri.clone())
        };
        let r = button(
            row![
                icons::entry_icon(&hit.entry, 18.0),
                text(&hit.relative_path).size(13).width(Length::Fill),
                text(hit.entry.human_size()).size(12).color(p.text_muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([6, 10])
        .style(theme_ext::ghost_button(p, false))
        .on_press(Message::Navigate(pane_id, target_uri));
        col = col.push(r);
    }

    scrollable(col).height(Length::Fill).into()
}

/// Format grid labels nicely into at most two centered lines (like Dolphin's icon view).
fn wrap_label_two_lines(name: &str, line_len: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= line_len {
        return name.to_string();
    }
    let first: String = chars[..line_len].iter().collect();
    let rest = &chars[line_len..];
    if rest.len() <= line_len {
        let second: String = rest.iter().collect();
        format!("{first}\n{second}")
    } else {
        let second: String = rest[..line_len.saturating_sub(1)].iter().collect();
        format!("{first}\n{second}…")
    }
}
