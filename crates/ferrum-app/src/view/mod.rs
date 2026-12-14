mod file_pane;
mod overlays;
mod preview;
mod sidebar;

use crate::icons;
use crate::message::Message;
use crate::state::{DropTarget, FerrumApp, FileDragState, OverlayModal, PaneId};
use crate::theme_ext::{self, Palette};
use crate::update::path_input_id;
use ferrum_config::ViewMode;
use ferrum_core::{Scheme, format_bytes};
use iced::widget::{
    Space, button, column, container, mouse_area, row, rule, stack, text, text_input,
};
use iced::{Alignment, Element, Length, Padding};

pub fn view(app: &FerrumApp) -> Element<'_, Message> {
    let p = Palette::from(&app.theme);

    let header = view_header_bar(app, p);
    let mut main_col = column![header, rule::horizontal(1)];

    // Only display the tab strip when more than one tab is open in the active pane.
    let active_pane = app.active_pane;
    if app.pane(active_pane).tabs.len() > 1 {
        main_col = main_col
            .push(view_tab_strip(app, active_pane, p))
            .push(rule::horizontal(1));
    }

    let mut body_row = row![].height(Length::Fill);

    if app.show_sidebar {
        body_row = body_row
            .push(sidebar::view_sidebar(app, p))
            .push(rule::vertical(1));
    }

    let left = file_pane::view_pane(app, PaneId::Left, p);
    body_row = body_row.push(left);

    if app.right_pane.is_some() {
        body_row =
            body_row
                .push(rule::vertical(1))
                .push(file_pane::view_pane(app, PaneId::Right, p));
    }

    if app.show_preview_drawer {
        body_row = body_row
            .push(rule::vertical(1))
            .push(preview::view_preview_drawer(app, p));
    }

    // Content area with floating Dolphin-style bottom-left status pill and bottom-right live progress card.
    let mut content_with_status = stack![
        container(body_row).width(Length::Fill).height(Length::Fill),
        container(view_floating_status(app, p))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Start)
            .align_y(Alignment::End)
            .padding(Padding {
                top: 0.0,
                right: 12.0,
                bottom: 8.0,
                left: if app.show_sidebar {
                    app.config.view.sidebar_width.clamp(170.0, 280.0) + 12.0
                } else {
                    12.0
                },
            }),
    ];

    if let Some(jobs_card) = overlays::view_floating_jobs_card(app, p) {
        content_with_status = content_with_status.push(
            container(jobs_card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::End)
                .align_y(Alignment::End)
                .padding(Padding {
                    top: 0.0,
                    right: 16.0,
                    bottom: 10.0,
                    left: 16.0,
                }),
        );
    }

    main_col = main_col.push(
        container(content_with_status)
            .width(Length::Fill)
            .height(Length::Fill),
    );

    if app.show_terminal
        && let Some(ref term) = app.terminal
    {
        let term_header = row![
            text("Terminal").size(12).color(p.text_muted),
            Space::new().width(Length::Fill),
            button(text("×").size(13))
                .style(theme_ext::ghost_button(p, false))
                .padding([2, 8])
                .on_press(Message::ToggleEmbeddedTerminal),
        ]
        .align_y(Alignment::Center)
        .padding([4, 10]);

        let term_panel = container(column![
            rule::horizontal(1),
            term_header,
            container(iced_term::TerminalView::show(term).map(Message::TerminalEvent))
                .height(Length::Fixed(210.0))
                .width(Length::Fill),
        ])
        .style(theme_ext::sidebar_container(p));

        main_col = main_col.push(term_panel);
    }

    if app.show_jobs_drawer {
        main_col = main_col.push(overlays::view_jobs_drawer(app, p));
    }

    let base = container(main_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme_ext::root_container(p));

    // Always keep `base` as child 0 of `Stack` so opening/closing popovers and context
    // menus never resets the widget tree (preserving scroll position and drag/input state).
    let mut root = stack![base].width(Length::Fill).height(Length::Fill);
    if let Some(ref drag) = app.file_drag {
        root = root.push(view_drag_badge_layer(app, drag, p));
    } else if !app.external_hover_files.is_empty() {
        root = root.push(view_external_drop_banner(app, p));
    }
    if let Some(ref modal) = app.modal {
        root = root.push(view_overlay_layer(app, modal, p));
    }
    root.into()
}

/// Minimalist single top bar inspired by Dolphin Breeze Dark:
/// `[<] [>] [⊞ ▾]`   `[  > Documentos                          ]`   `[◫ Dividir] [🔍] [☰]`
fn view_header_bar(app: &FerrumApp, p: Palette) -> Element<'_, Message> {
    let pane_id = app.active_pane;
    let pane = app.pane(pane_id);
    let tab = pane.tab();

    let can_back = tab.history.can_go_back();
    let can_fwd = tab.history.can_go_forward();

    let view_icon = match tab.view_mode {
        ViewMode::Grid => icons::view_grid(),
        ViewMode::Compact => icons::view_compact(),
        ViewMode::List => icons::view_list(),
    };

    let left_controls = row![
        button(icons::ui_icon(
            icons::chevron_left(),
            17.0,
            if can_back { p.text } else { p.text_muted }
        ))
        .style(theme_ext::ghost_button(p, false))
        .padding([6, 7])
        .on_press_maybe(can_back.then_some(Message::GoBack(pane_id))),
        button(icons::ui_icon(
            icons::chevron_right(),
            17.0,
            if can_fwd { p.text } else { p.text_muted }
        ))
        .style(theme_ext::ghost_button(p, false))
        .padding([6, 7])
        .on_press_maybe(can_fwd.then_some(Message::GoForward(pane_id))),
        button(
            row![
                icons::ui_icon(view_icon, 16.0, p.text),
                icons::ui_icon(icons::chevron_down(), 12.0, p.text_muted),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
        )
        .style(theme_ext::ghost_button(
            p,
            matches!(app.modal, Some(OverlayModal::ViewMenu))
        ))
        .padding([6, 8])
        .on_press(Message::ToggleViewMenu),
    ]
    .spacing(2)
    .align_y(Alignment::Center);

    // Center location / breadcrumb bar
    let location_bar: Element<'_, Message> = if pane.path_edit_mode {
        text_input("Ruta o URI (file://, sftp://, smb://)...", &pane.path_input)
            .id(path_input_id(pane_id))
            .on_input(move |v| Message::PathInputChanged(pane_id, v))
            .on_submit(Message::SubmitPath(pane_id))
            .style(theme_ext::input_style(p))
            .padding([6, 10])
            .size(13)
            .width(Length::Fill)
            .into()
    } else {
        let mut crumbs = row![].spacing(2).align_y(Alignment::Center);
        let list = tab.current_uri().breadcrumbs();
        let last_idx = list.len().saturating_sub(1);

        // Show compact trail starting from user's home or last 4 segments so bar stays sleek.
        let skip = list.len().saturating_sub(4);
        for (idx, (label, uri)) in list.into_iter().enumerate().skip(skip) {
            crumbs = crumbs.push(icons::ui_icon(icons::chevron_right(), 13.0, p.text_muted));
            let is_current = idx == last_idx;
            let is_drop = app.is_drop_target(&uri);
            let crumb_btn = button(text(label.clone()).size(13).color(if is_drop {
                p.accent
            } else if is_current {
                p.text
            } else {
                p.text_muted
            }))
            .style(theme_ext::ghost_button(p, is_drop))
            .padding([3, 6])
            .on_press(Message::Navigate(pane_id, uri.clone()));
            crumbs = crumbs.push(
                mouse_area(crumb_btn)
                    .on_enter(Message::SetDropTarget(Some(DropTarget {
                        dest_uri: uri.clone(),
                        label,
                    })))
                    .on_exit(Message::ClearDropTargetIf(uri)),
            );
        }

        // Clicking the empty portion of the location bar enters editable path mode.
        let editable_space = mouse_area(
            container(Space::new().width(Length::Fill).height(Length::Fixed(24.0)))
                .width(Length::Fill),
        )
        .on_press(Message::BeginEditPath(pane_id));
        crumbs = crumbs.push(editable_space);

        container(crumbs)
            .width(Length::Fill)
            .padding([3, 8])
            .style(theme_ext::location_bar_container(p))
            .into()
    };

    // Right controls: ONLY Split, Search, Hamburger Menu (just like the reference!).
    let right_controls = row![
        button(
            row![
                icons::ui_icon(
                    icons::split_pane(),
                    16.0,
                    if app.right_pane.is_some() {
                        p.accent
                    } else {
                        p.text
                    }
                ),
                text("Dividir").size(13),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
        )
        .style(theme_ext::ghost_button(p, app.right_pane.is_some()))
        .padding([6, 10])
        .on_press(Message::ToggleSplitPane),
        button(icons::ui_icon(
            icons::search(),
            16.0,
            if pane.search_bar_open {
                p.accent
            } else {
                p.text
            }
        ))
        .style(theme_ext::ghost_button(p, pane.search_bar_open))
        .padding([6, 8])
        .on_press(Message::ToggleSearchBar(pane_id)),
        button(icons::ui_icon(
            icons::hamburger(),
            17.0,
            if matches!(app.modal, Some(OverlayModal::HamburgerMenu)) {
                p.accent
            } else {
                p.text
            }
        ))
        .style(theme_ext::ghost_button(
            p,
            matches!(app.modal, Some(OverlayModal::HamburgerMenu))
        ))
        .padding([6, 8])
        .on_press(Message::ToggleHamburgerMenu),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    container(
        row![left_controls, location_bar, right_controls]
            .spacing(12)
            .align_y(Alignment::Center)
            .padding([6, 10]),
    )
    .width(Length::Fill)
    .style(theme_ext::header_container(p))
    .into()
}

fn view_tab_strip(app: &FerrumApp, pane_id: PaneId, p: Palette) -> Element<'_, Message> {
    let pane = app.pane(pane_id);
    let mut tabs_row = row![].spacing(4).align_y(Alignment::Center);
    for (idx, tab) in pane.tabs.iter().enumerate() {
        let is_active = idx == pane.active_tab;
        let label = truncate_str(&tab.title(), 22);
        let tab_btn = button(text(label).size(12))
            .style(theme_ext::sidebar_item_button(p, is_active))
            .padding([4, 10])
            .on_press(Message::SelectTab(pane_id, idx));
        let close_btn = button(text("×").size(12).color(p.text_muted))
            .style(theme_ext::ghost_button(p, false))
            .padding([3, 6])
            .on_press(Message::CloseTab(pane_id, idx));
        tabs_row = tabs_row.push(row![tab_btn, close_btn].spacing(1));
    }
    tabs_row = tabs_row.push(
        button(text("+").size(13))
            .style(theme_ext::ghost_button(p, false))
            .padding([3, 8])
            .on_press(Message::NewTab(pane_id)),
    );
    container(tabs_row.padding([4, 10]))
        .width(Length::Fill)
        .style(theme_ext::header_container(p))
        .into()
}

fn view_floating_status(app: &FerrumApp, p: Palette) -> Element<'_, Message> {
    let tab = app.active_pane_state().tab();
    let selected = tab.selected_entries();
    let summary = if !selected.is_empty() {
        let sel_bytes: u64 = selected.iter().map(|e| e.size).sum();
        format!(
            "{} seleccionado(s) ({})",
            selected.len(),
            format_bytes(sel_bytes)
        )
    } else {
        let (dirs, files, bytes) = tab.counts_summary();
        format!(
            "{dirs} carpetas, {files} archivos ({})",
            format_bytes(bytes)
        )
    };

    let mut strip = row![
        container(text(summary).size(12).color(p.text))
            .padding([4, 10])
            .style(theme_ext::status_pill_container(p))
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if let Some((ref msg, is_err)) = app.toast {
        let color = if is_err { p.danger } else { p.success };
        strip = strip.push(
            container(
                button(text(msg.as_str()).size(12).color(color))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([3, 8])
                    .on_press(Message::DismissToast),
            )
            .style(theme_ext::status_pill_container(p)),
        );
    }

    strip.into()
}

fn view_overlay_layer<'a>(
    app: &'a FerrumApp,
    modal: &'a OverlayModal,
    p: Palette,
) -> Element<'a, Message> {
    let card = overlays::view_modal(app, modal, p);

    if modal.is_anchored_popover() {
        let win_w = app.window_size.width.max(400.0);
        let win_h = app.window_size.height.max(300.0);

        let (x, y) = match modal {
            OverlayModal::ContextMenu { pos, entry, .. } => {
                let est_w = 240.0;
                let est_h = if entry.is_some() { 380.0 } else { 210.0 };
                let cx = pos.x.min((win_w - est_w - 8.0).max(8.0)).max(8.0);
                let cy = pos.y.min((win_h - est_h - 8.0).max(8.0)).max(8.0);
                (cx, cy)
            }
            OverlayModal::ViewMenu => (68.0_f32.min((win_w - 280.0).max(8.0)), 46.0),
            OverlayModal::HamburgerMenu => ((win_w - 256.0).max(8.0), 46.0),
            _ => (100.0, 100.0),
        };

        mouse_area(
            container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Start)
                .align_y(Alignment::Start)
                .padding(Padding {
                    top: y,
                    right: 0.0,
                    bottom: 0.0,
                    left: x,
                })
                .style(theme_ext::backdrop_clear_container()),
        )
        .on_press(Message::CloseModal)
        .on_right_press(Message::CloseModal)
        .into()
    } else {
        mouse_area(
            container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .style(theme_ext::backdrop_dim_container()),
        )
        .on_press(Message::CloseModal)
        .into()
    }
}

fn view_drag_badge_layer<'a>(
    app: &'a FerrumApp,
    drag: &'a FileDragState,
    p: Palette,
) -> Element<'a, Message> {
    let is_copy = app.modifiers.control();
    let action_word = if let Some(ref t) = drag.hover_target
        && t.dest_uri.scheme() == &Scheme::Trash
    {
        "Mover a Papelera"
    } else if is_copy {
        "Copiar"
    } else {
        "Mover"
    };

    let mut badge_col = column![
        text(format!("{action_word}: {}", truncate_str(&drag.label, 28)))
            .size(12)
            .color(p.text),
    ]
    .spacing(2);

    if let Some(ref target) = drag.hover_target {
        let color = if target.dest_uri.scheme() == &Scheme::Trash {
            p.warning
        } else {
            p.accent
        };
        badge_col = badge_col.push(
            text(format!("→ {}", truncate_str(&target.label, 28)))
                .size(11)
                .color(color),
        );
    } else {
        badge_col = badge_col.push(
            text("Suelta en una carpeta o arrastra afuera")
                .size(11)
                .color(p.text_muted),
        );
    }

    let win_w = app.window_size.width.max(400.0);
    let win_h = app.window_size.height.max(300.0);
    let x = (drag.cursor.x + 16.0).clamp(8.0, (win_w - 250.0).max(8.0));
    let y = (drag.cursor.y + 16.0).clamp(8.0, (win_h - 68.0).max(8.0));

    let badge = container(badge_col.padding([6, 10])).style(theme_ext::drag_pill_container(p));

    container(badge)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Start)
        .align_y(Alignment::Start)
        .padding(Padding {
            top: y,
            right: 0.0,
            bottom: 0.0,
            left: x,
        })
        .into()
}

fn view_external_drop_banner<'a>(app: &'a FerrumApp, p: Palette) -> Element<'a, Message> {
    let dest = app.active_pane_state().tab().title();
    let count = app.external_hover_files.len();
    let pill = container(
        text(format!(
            "Suelta {count} elemento(s) aquí para copiar en «{dest}»"
        ))
        .size(13)
        .color(p.text),
    )
    .padding([10, 18])
    .style(theme_ext::drag_pill_container(p));

    container(pill)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .align_y(Alignment::End)
        .padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 48.0,
            left: 0.0,
        })
        .into()
}

pub(crate) fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}
