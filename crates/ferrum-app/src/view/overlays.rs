use crate::message::Message;
use crate::state::{FerrumApp, OverlayModal};
use crate::theme_ext::{self, Palette};
use crate::update::{MODAL_INPUT_ID, PALETTE_INPUT_ID};
use crate::view::preview::render_preview_body;
use crate::view::truncate_str;
use ferrum_config::{IconSize, ViewMode, builtin_themes};
use ferrum_core::{Scheme, SortField, SortOrder, format_bytes};
use ferrum_jobs::{ConflictAction, ConflictDecision, JobStatus};
use ferrum_search::LiveFilter;
use iced::widget::{
    Space, button, column, container, mouse_area, progress_bar, row, rule, scrollable, text,
    text_input,
};
use iced::{Alignment, Element, Length};

const PALETTE_COMMANDS: &[(&str, &str, &str)] = &[
    ("split", "Dividir panel (Dual-Pane)", "Ctrl+Shift+E"),
    ("new_tab", "Nueva pestaña", "Ctrl+T"),
    ("new_folder", "Crear carpeta nueva", "Ctrl+Shift+N"),
    ("new_file", "Crear archivo vacío", ""),
    (
        "toggle_hidden",
        "Mostrar / ocultar archivos ocultos",
        "Ctrl+H",
    ),
    (
        "toggle_preview",
        "Alternar panel lateral de vista previa",
        "",
    ),
    ("quick_look", "Vista previa rápida (Quick Look)", "Espacio"),
    ("toggle_terminal", "Alternar terminal embebida", "F4"),
    ("ext_terminal", "Abrir terminal externa aquí", ""),
    ("view_grid", "Vista de iconos (Cuadrícula)", ""),
    ("view_compact", "Vista compacta", ""),
    ("view_list", "Vista de detalles (Lista)", ""),
    ("search", "Buscar / filtrar archivos", "Ctrl+F"),
    ("connect", "Conectar a servidor de red (SFTP / SMB)", ""),
    ("cycle_theme", "Cambiar tema de color", ""),
    ("bookmark", "Añadir carpeta actual a marcadores", ""),
    ("undo", "Deshacer última operación", "Ctrl+Z"),
    ("jobs", "Mostrar / ocultar cola de trabajos", ""),
    ("compress_zip", "Comprimir selección en .zip", ""),
    ("compress_tar", "Comprimir selección en .tar.zst", ""),
    ("trash_view", "Ir a la Papelera", ""),
];

pub fn view_modal<'a>(
    app: &'a FerrumApp,
    modal: &'a OverlayModal,
    p: Palette,
) -> Element<'a, Message> {
    let card: Element<'a, Message> = match modal {
        // ── Anchored View / Appearance Popover (⊞ ▾) ──────────────────
        OverlayModal::ViewMenu => {
            let pane = app.active_pane;
            let tab = app.pane(pane).tab();
            let mode = tab.view_mode;

            let sort_label = |field: SortField, name: &str| -> String {
                if tab.sort.field == field {
                    let arrow = match tab.sort.order {
                        SortOrder::Ascending => "▲",
                        SortOrder::Descending => "▼",
                    };
                    format!("✓ {name} ({arrow})")
                } else {
                    format!("   {name}")
                }
            };

            let mut col = column![
                text("Modo de vista").size(11).color(p.text_muted),
                menu_btn(
                    format!(
                        "{} Iconos (Cuadrícula)",
                        if mode == ViewMode::Grid { "✓" } else { "  " }
                    ),
                    Message::SetViewMode(pane, ViewMode::Grid),
                    p
                ),
                menu_btn(
                    format!(
                        "{} Compacto",
                        if mode == ViewMode::Compact { "✓" } else { "  " }
                    ),
                    Message::SetViewMode(pane, ViewMode::Compact),
                    p
                ),
                menu_btn(
                    format!(
                        "{} Detalles (Lista)",
                        if mode == ViewMode::List { "✓" } else { "  " }
                    ),
                    Message::SetViewMode(pane, ViewMode::List),
                    p
                ),
                rule::horizontal(1),
                row![
                    text(format!("Tamaño de íconos ({})", app.icon_size.label()))
                        .size(11)
                        .color(p.text_muted)
                        .width(Length::Fill),
                    button(text("−").size(13))
                        .padding([1, 8])
                        .style(theme_ext::ghost_button(p, false))
                        .on_press(Message::ZoomIconsOut),
                    button(text("+").size(13))
                        .padding([1, 8])
                        .style(theme_ext::ghost_button(p, false))
                        .on_press(Message::ZoomIconsIn),
                ]
                .spacing(4)
                .width(Length::Fill)
                .align_y(Alignment::Center),
                row![
                    size_pill(IconSize::Small, app.icon_size, p),
                    size_pill(IconSize::Medium, app.icon_size, p),
                    size_pill(IconSize::Large, app.icon_size, p),
                    size_pill(IconSize::ExtraLarge, app.icon_size, p),
                ]
                .spacing(4)
                .width(Length::Fill),
                rule::horizontal(1),
                text("Ordenar por").size(11).color(p.text_muted),
                menu_btn(
                    sort_label(SortField::Name, "Nombre"),
                    Message::ToggleSort(pane, SortField::Name),
                    p
                ),
                menu_btn(
                    sort_label(SortField::Size, "Tamaño"),
                    Message::ToggleSort(pane, SortField::Size),
                    p
                ),
                menu_btn(
                    sort_label(SortField::Modified, "Fecha"),
                    Message::ToggleSort(pane, SortField::Modified),
                    p
                ),
                menu_btn(
                    sort_label(SortField::Kind, "Tipo"),
                    Message::ToggleSort(pane, SortField::Kind),
                    p
                ),
                rule::horizontal(1),
                text("Tema").size(11).color(p.text_muted),
            ]
            .spacing(3);

            for t in builtin_themes() {
                let active = t.name.eq_ignore_ascii_case(&app.theme.name);
                let label = format!("{} {}", if active { "✓" } else { "  " }, t.name);
                col = col.push(menu_btn(label, Message::SetTheme(t.name), p));
            }

            container(col.padding(10))
                .width(Length::Fixed(272.0))
                .style(theme_ext::card_container(p))
                .into()
        }

        // ── Anchored Hamburger Menu Popover (☰) ───────────────────────
        OverlayModal::HamburgerMenu => {
            let pane = app.active_pane;
            let check = |on: bool| if on { "✓ " } else { "   " };

            let items = column![
                menu_shortcut("Nueva pestaña", "Ctrl+T", Message::NewTab(pane), p),
                menu_shortcut(
                    "Nueva carpeta",
                    "Ctrl+Shift+N",
                    Message::OpenNewFolderDialog,
                    p
                ),
                menu_shortcut("Nuevo archivo", "", Message::OpenNewFileDialog, p),
                rule::horizontal(1),
                menu_shortcut(
                    format!("{}Mostrar archivos ocultos", check(app.show_hidden)),
                    "Ctrl+H",
                    Message::ToggleHidden,
                    p
                ),
                menu_shortcut(
                    format!("{}Panel de vista previa", check(app.show_preview_drawer)),
                    "",
                    Message::TogglePreviewDrawer,
                    p
                ),
                menu_shortcut(
                    format!("{}Terminal embebida", check(app.show_terminal)),
                    "F4",
                    Message::ToggleEmbeddedTerminal,
                    p
                ),
                menu_shortcut("Abrir terminal externa", "", Message::OpenExternalTerminal, p),
                rule::horizontal(1),
                menu_shortcut(
                    "Añadir carpeta a marcadores",
                    "",
                    Message::AddCurrentBookmark,
                    p
                ),
                menu_shortcut(
                    "Conectar a servidor (SFTP/SMB)",
                    "",
                    Message::OpenConnectDialog,
                    p
                ),
                menu_shortcut(
                    "Paleta de comandos",
                    "Ctrl+K",
                    Message::OpenCommandPalette,
                    p
                ),
                rule::horizontal(1),
                menu_shortcut("Deshacer", "Ctrl+Z", Message::Undo, p),
                menu_shortcut("Cola de trabajos", "", Message::ToggleJobsDrawer, p),
            ]
            .spacing(2)
            .padding(8);

            container(items)
                .width(Length::Fixed(246.0))
                .style(theme_ext::card_container(p))
                .into()
        }

        // ── Anchored Right-Click Context Menu (at cursor position!) ───
        OverlayModal::ContextMenu { pane, entry, .. } => {
            let mut items = column![].spacing(2);
            let is_trash = app.pane(*pane).tab().current_uri().scheme() == &Scheme::Trash;

            if let Some(e) = entry {
                if is_trash {
                    items = items.push(menu_btn(
                        "Restaurar de la papelera",
                        Message::RestoreTrashItem(e.name.clone()),
                        p,
                    ));
                } else {
                    if let Some(local) = e.uri.to_local_path() {
                        items = items.push(menu_btn(
                            "Abrir con…",
                            Message::OpenWithDialog(local.clone(), e.mime_type.clone()),
                            p,
                        ));
                        if e.is_archive() {
                            items = items.push(menu_btn(
                                "Extraer aquí",
                                Message::ExtractArchiveHere(local),
                                p,
                            ));
                        }
                    }
                    items = items
                        .push(menu_shortcut(
                            "Vista previa rápida",
                            "Espacio",
                            Message::OpenQuickLook,
                            p,
                        ))
                        .push(rule::horizontal(1))
                        .push(menu_shortcut("Cortar", "Ctrl+X", Message::CutSelected, p))
                        .push(menu_shortcut("Copiar", "Ctrl+C", Message::CopySelected, p))
                        .push(menu_shortcut(
                            "Pegar aquí",
                            "Ctrl+V",
                            Message::PasteIntoActive,
                            p,
                        ))
                        .push(menu_btn(
                            "Arrastrar a otra aplicación…",
                            Message::LaunchExternalDrag,
                            p,
                        ))
                        .push(menu_shortcut(
                            "Renombrar",
                            "F2",
                            Message::OpenRenameDialog,
                            p,
                        ))
                        .push(rule::horizontal(1))
                        .push(menu_btn(
                            "Comprimir en .zip",
                            Message::CompressSelectedZip,
                            p,
                        ))
                        .push(menu_btn(
                            "Comprimir en .tar.zst",
                            Message::CompressSelectedTarZst,
                            p,
                        ))
                        .push(rule::horizontal(1))
                        .push(menu_shortcut(
                            "Mover a la papelera",
                            "Supr",
                            Message::TrashSelected,
                            p,
                        ))
                        .push(menu_btn(
                            "Eliminar permanentemente…",
                            Message::RequestPermanentDelete,
                            p,
                        ));

                    let selected_refs = app.pane(*pane).tab().selected_entries();
                    let matching = app.actions_config.matching_actions(&selected_refs);
                    if !matching.is_empty() {
                        items = items.push(rule::horizontal(1));
                        for act in matching {
                            if let Some(idx) = app
                                .actions_config
                                .actions
                                .iter()
                                .position(|a| a.name == act.name)
                            {
                                items = items.push(menu_btn(
                                    act.name.clone(),
                                    Message::RunCustomAction(idx),
                                    p,
                                ));
                            }
                        }
                    }

                    items = items
                        .push(rule::horizontal(1))
                        .push(menu_btn("Propiedades", Message::OpenProperties(e.clone()), p));
                }
            } else {
                items = items
                    .push(menu_shortcut(
                        "Nueva carpeta",
                        "Ctrl+Shift+N",
                        Message::OpenNewFolderDialog,
                        p,
                    ))
                    .push(menu_btn("Nuevo archivo", Message::OpenNewFileDialog, p))
                    .push(rule::horizontal(1))
                    .push(menu_shortcut(
                        "Pegar aquí",
                        "Ctrl+V",
                        Message::PasteIntoActive,
                        p,
                    ))
                    .push(menu_btn(
                        "Abrir terminal aquí",
                        Message::OpenExternalTerminal,
                        p,
                    ))
                    .push(rule::horizontal(1))
                    .push(menu_shortcut(
                        "Mostrar archivos ocultos",
                        "Ctrl+H",
                        Message::ToggleHidden,
                        p,
                    ))
                    .push(menu_btn(
                        "Añadir carpeta a marcadores",
                        Message::AddCurrentBookmark,
                        p,
                    ));
            }

            container(items.padding(6))
                .width(Length::Fixed(236.0))
                .style(theme_ext::card_container(p))
                .into()
        }

        // ── Centered Dialogs ──────────────────────────────────────────
        OverlayModal::CommandPalette { query } => {
            let labels: Vec<&str> = PALETTE_COMMANDS.iter().map(|(_, l, _)| *l).collect();
            let mut filter = LiveFilter::new();
            let matched = filter.match_strings(&labels, query);

            let mut list = column![].spacing(3);
            for m in matched.into_iter().take(12) {
                let (id, label, shortcut) = PALETTE_COMMANDS[m.index];
                list = list.push(menu_shortcut(
                    label,
                    shortcut,
                    Message::ExecutePaletteCommand(id.to_string()),
                    p,
                ));
            }

            container(
                column![
                    text_input("Escribe un comando…", query)
                        .id(iced::widget::Id::new(PALETTE_INPUT_ID))
                        .on_input(Message::CommandPaletteQuery)
                        .style(theme_ext::input_style(p))
                        .padding([8, 10])
                        .size(14),
                    rule::horizontal(1),
                    scrollable(list).height(Length::Fixed(320.0)),
                ]
                .spacing(10)
                .padding(14),
            )
            .width(Length::Fixed(500.0))
            .style(theme_ext::card_container(p))
            .into()
        }

        OverlayModal::QuickLook {
            entry,
            content,
            loading,
            ..
        } => container(
            column![
                row![
                    text(&entry.name).size(15).color(p.accent),
                    Space::new().width(Length::Fill),
                    button(text("Cerrar (Esc)").size(12))
                        .style(theme_ext::ghost_button(p, false))
                        .padding([4, 10])
                        .on_press(Message::CloseModal),
                ]
                .align_y(Alignment::Center),
                rule::horizontal(1),
                render_preview_body(entry, content.as_ref(), *loading, p, true),
            ]
            .spacing(10)
            .padding(16),
        )
        .width(Length::Fixed(780.0))
        .style(theme_ext::card_container(p))
        .into(),

        OverlayModal::NewFolder { name } => input_modal(
            "Nueva carpeta",
            "Nombre de la carpeta…",
            name,
            Message::SubmitNewFolder,
            p,
        ),

        OverlayModal::NewFile { name } => input_modal(
            "Nuevo archivo",
            "Nombre del archivo (ej. notas.md)…",
            name,
            Message::SubmitNewFile,
            p,
        ),

        OverlayModal::Rename { new_name, .. } => {
            input_modal("Renombrar", "Nuevo nombre…", new_name, Message::SubmitRename, p)
        }

        OverlayModal::ConfirmDelete { targets } => container(
            column![
                text("Confirmar eliminación permanente")
                    .size(16)
                    .color(p.danger),
                text(format!(
                    "Se eliminarán {} elemento(s) permanentemente. Esta acción no se puede deshacer.",
                    targets.len()
                ))
                .size(13)
                .color(p.text_muted),
                row![
                    Space::new().width(Length::Fill),
                    button(text("Cancelar").size(13))
                        .style(theme_ext::ghost_button(p, false))
                        .padding([6, 14])
                        .on_press(Message::CloseModal),
                    button(text("Eliminar").size(13))
                        .style(theme_ext::danger_button(p))
                        .padding([6, 14])
                        .on_press(Message::ConfirmDeleteExecute),
                ]
                .spacing(8),
            ]
            .spacing(12)
            .padding(16),
        )
        .width(Length::Fixed(440.0))
        .style(theme_ext::card_container(p))
        .into(),

        OverlayModal::Conflict(info) => container(
            column![
                text("Conflicto de archivo").size(16).color(p.warning),
                text(format!(
                    "El destino ya existe:\n{}",
                    info.destination.display_string()
                ))
                .size(13),
                text(format!(
                    "Origen: {}   •   Destino actual: {}",
                    format_bytes(info.source_size),
                    format_bytes(info.dest_size)
                ))
                .size(12)
                .color(p.text_muted),
                row![
                    button(text("Sobrescribir").size(12))
                        .style(theme_ext::danger_button(p))
                        .padding([6, 10])
                        .on_press(Message::ResolveConflict(
                            info.job_id,
                            ConflictDecision {
                                action: ConflictAction::Overwrite,
                                apply_to_all: false,
                            }
                        )),
                    button(text("Renombrar auto").size(12))
                        .style(theme_ext::accent_button(p))
                        .padding([6, 10])
                        .on_press(Message::ResolveConflict(
                            info.job_id,
                            ConflictDecision {
                                action: ConflictAction::AutoRename,
                                apply_to_all: false,
                            }
                        )),
                    button(text("Saltar").size(12))
                        .style(theme_ext::ghost_button(p, false))
                        .padding([6, 10])
                        .on_press(Message::ResolveConflict(
                            info.job_id,
                            ConflictDecision {
                                action: ConflictAction::Skip,
                                apply_to_all: false,
                            }
                        )),
                    button(text("Saltar todos").size(12))
                        .style(theme_ext::ghost_button(p, false))
                        .padding([6, 10])
                        .on_press(Message::ResolveConflict(
                            info.job_id,
                            ConflictDecision {
                                action: ConflictAction::Skip,
                                apply_to_all: true,
                            }
                        )),
                    button(text("Cancelar").size(12))
                        .style(theme_ext::ghost_button(p, false))
                        .padding([6, 10])
                        .on_press(Message::ResolveConflict(
                            info.job_id,
                            ConflictDecision {
                                action: ConflictAction::Cancel,
                                apply_to_all: false,
                            }
                        )),
                ]
                .spacing(6),
            ]
            .spacing(12)
            .padding(16),
        )
        .width(Length::Fixed(520.0))
        .style(theme_ext::card_container(p))
        .into(),

        OverlayModal::ConnectServer {
            scheme,
            host,
            port,
            username,
            password,
            path,
        } => container(
            column![
                text("Conectar a servidor de red").size(16).color(p.accent),
                row![
                    button(text("SFTP (SSH)").size(12))
                        .style(theme_ext::sidebar_item_button(p, scheme == "sftp"))
                        .padding([5, 12])
                        .on_press(Message::ConnectSchemeChanged("sftp".to_string())),
                    button(text("SMB / Samba").size(12))
                        .style(theme_ext::sidebar_item_button(p, scheme == "smb"))
                        .padding([5, 12])
                        .on_press(Message::ConnectSchemeChanged("smb".to_string())),
                ]
                .spacing(6),
                row![
                    text_input("Host o IP (ej. 192.168.1.50)", host)
                        .on_input(Message::ConnectHostChanged)
                        .style(theme_ext::input_style(p))
                        .padding([6, 8])
                        .width(Length::FillPortion(3)),
                    text_input("Puerto", port)
                        .on_input(Message::ConnectPortChanged)
                        .style(theme_ext::input_style(p))
                        .padding([6, 8])
                        .width(Length::FillPortion(1)),
                ]
                .spacing(6),
                text_input("Usuario", username)
                    .on_input(Message::ConnectUserChanged)
                    .style(theme_ext::input_style(p))
                    .padding([6, 8]),
                text_input("Contraseña (opcional si usas llave SSH)", password)
                    .secure(true)
                    .on_input(Message::ConnectPassChanged)
                    .style(theme_ext::input_style(p))
                    .padding([6, 8]),
                text_input("Ruta inicial (ej. / o /Share)", path)
                    .on_input(Message::ConnectPathChanged)
                    .on_submit(Message::SubmitConnectServer)
                    .style(theme_ext::input_style(p))
                    .padding([6, 8]),
                row![
                    Space::new().width(Length::Fill),
                    button(text("Cancelar").size(13))
                        .style(theme_ext::ghost_button(p, false))
                        .padding([6, 12])
                        .on_press(Message::CloseModal),
                    button(text("Conectar").size(13))
                        .style(theme_ext::accent_button(p))
                        .padding([6, 14])
                        .on_press(Message::SubmitConnectServer),
                ]
                .spacing(8),
            ]
            .spacing(10)
            .padding(16),
        )
        .width(Length::Fixed(460.0))
        .style(theme_ext::card_container(p))
        .into(),

        OverlayModal::OpenWith { target, apps } => {
            let mut list = column![].spacing(3);
            if apps.is_empty() {
                list = list.push(
                    text("No se encontraron aplicaciones registradas para este tipo")
                        .size(12)
                        .color(p.text_muted),
                );
            } else {
                for desktop_app in apps {
                    list = list.push(menu_btn(
                        format!("{} ({})", desktop_app.name, desktop_app.desktop_id),
                        Message::LaunchWithApp(desktop_app.clone(), target.clone()),
                        p,
                    ));
                }
            }
            container(
                column![
                    text("Abrir con…").size(15).color(p.accent),
                    scrollable(list).height(Length::Fixed(260.0)),
                    row![
                        Space::new().width(Length::Fill),
                        button(text("Cerrar").size(12))
                            .style(theme_ext::ghost_button(p, false))
                            .padding([5, 12])
                            .on_press(Message::CloseModal),
                    ],
                ]
                .spacing(10)
                .padding(14),
            )
            .width(Length::Fixed(400.0))
            .style(theme_ext::card_container(p))
            .into()
        }

        OverlayModal::Properties { entry } => {
            let mod_str = entry
                .modified
                .map(|d| d.format("%Y-%m-%d %H:%M:%S UTC").to_string())
                .unwrap_or_else(|| "—".to_string());
            let mut info_col = column![
                text(&entry.name).size(16).color(p.accent),
                rule::horizontal(1),
                text(format!("URI: {}", entry.uri)).size(12),
                text(format!("Tipo: {} ({})", entry.kind.label(), entry.mime_type)).size(12),
                text(format!(
                    "Tamaño: {} ({} bytes)",
                    entry.human_size(),
                    entry.size
                ))
                .size(12),
                text(format!(
                    "Permisos: {} (0{:o})",
                    entry.permissions.to_rwx_string(),
                    entry.permissions.mode
                ))
                .size(12),
                text(format!("Modificado: {mod_str}")).size(12),
            ]
            .spacing(6);

            if let Some(ref target) = entry.symlink_target {
                info_col = info_col.push(text(format!("Destino enlace: {target}")).size(12));
            }
            info_col = info_col.push(row![
                Space::new().width(Length::Fill),
                button(text("Cerrar").size(12))
                    .style(theme_ext::accent_button(p))
                    .padding([6, 14])
                    .on_press(Message::CloseModal),
            ]);
            container(info_col.padding(16))
                .width(Length::Fixed(460.0))
                .style(theme_ext::card_container(p))
                .into()
        }
    };

    mouse_area(card).on_press(Message::Noop).into()
}

/// Floating bottom-right progress card displayed automatically whenever any background
/// operation (compression, extraction, copy, move, delete) is running — like Dolphin / Nautilus.
pub fn view_floating_jobs_card(app: &FerrumApp, p: Palette) -> Option<Element<'_, Message>> {
    let running: Vec<_> = app
        .active_jobs
        .iter()
        .filter(|j| !j.status.is_terminal())
        .collect();
    if running.is_empty() {
        return None;
    }

    let mut card_col = column![].spacing(10).width(Length::Fill);

    for job in running.iter().rev().take(2) {
        let frac = job.progress.fraction();
        let pct = (frac * 100.0).round() as u32;
        let detail = match &job.status {
            JobStatus::Queued => "Preparando…".to_string(),
            JobStatus::Paused => format!("{pct}% · Pausado"),
            JobStatus::WaitingConflict(_) => "Esperando conflicto…".to_string(),
            JobStatus::Running => {
                if job.progress.speed_bps > 0 {
                    format!("{pct}% · {}/s", format_bytes(job.progress.speed_bps))
                } else {
                    format!("{pct}%")
                }
            }
            _ => String::new(),
        };

        let mut header_row = row![
            text(truncate_str(&job.title, 30))
                .size(12)
                .color(p.text)
                .width(Length::Fill),
            text(detail).size(11).color(p.accent),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        if job.pausable {
            let is_paused = matches!(job.status, JobStatus::Paused);
            header_row = header_row.push(
                button(text(if is_paused { "▶" } else { "⏸" }).size(11))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([1, 6])
                    .on_press(Message::TogglePauseJob(job.id, !is_paused)),
            );
        }

        header_row = header_row.push(
            button(text("✕").size(11).color(p.danger))
                .style(theme_ext::ghost_button(p, false))
                .padding([1, 6])
                .on_press(Message::CancelJob(job.id)),
        );

        let mut job_col = column![header_row].spacing(5).width(Length::Fill);

        if !job.progress.current_item.is_empty() || job.progress.items_total > 0 {
            let count_txt = if job.progress.items_total > 0 {
                format!("{}/{}", job.progress.items_done, job.progress.items_total)
            } else {
                String::new()
            };
            let item_txt = if job.progress.current_item.is_empty() {
                "Calculando archivos…".to_string()
            } else {
                truncate_str(&job.progress.current_item, 36)
            };
            job_col = job_col.push(
                row![
                    text(item_txt)
                        .size(11)
                        .color(p.text_muted)
                        .width(Length::Fill),
                    text(count_txt).size(11).color(p.text_muted),
                ]
                .spacing(6)
                .width(Length::Fill),
            );
        }

        job_col = job_col.push(
            progress_bar(0.0..=1.0, frac)
                .length(Length::Fill)
                .girth(8.0)
                .style(theme_ext::progress_bar_style(p)),
        );

        card_col = card_col.push(job_col);
    }

    if running.len() > 2 {
        card_col = card_col.push(
            button(
                text(format!(
                    "+{} operación(es) más · Ver cola",
                    running.len() - 2
                ))
                .size(11)
                .color(p.accent),
            )
            .style(theme_ext::ghost_button(p, false))
            .padding([2, 6])
            .on_press(Message::ToggleJobsDrawer),
        );
    }

    Some(
        container(card_col.padding([10, 12]))
            .width(Length::Fixed(348.0))
            .style(theme_ext::card_container(p))
            .into(),
    )
}

pub fn view_jobs_drawer(app: &FerrumApp, p: Palette) -> Element<'_, Message> {
    let mut col = column![
        row![
            text("COLA DE TRABAJOS").size(11).color(p.text_muted),
            Space::new().width(Length::Fill),
            button(text("Limpiar finalizados").size(11))
                .style(theme_ext::ghost_button(p, false))
                .padding([2, 8])
                .on_press(Message::ClearFinishedJobs),
            button(text("×").size(12))
                .style(theme_ext::ghost_button(p, false))
                .padding([2, 6])
                .on_press(Message::ToggleJobsDrawer),
        ]
        .align_y(Alignment::Center)
    ]
    .spacing(6)
    .padding([8, 12]);

    for job in app.active_jobs.iter().rev().take(6) {
        let frac = job.progress.fraction();
        let status_label = match &job.status {
            JobStatus::Queued => "En cola".to_string(),
            JobStatus::Running => format!(
                "{:.0}% ({}/s)",
                frac * 100.0,
                format_bytes(job.progress.speed_bps)
            ),
            JobStatus::Paused => "Pausado".to_string(),
            JobStatus::WaitingConflict(_) => "Conflicto".to_string(),
            JobStatus::Completed => "Completado".to_string(),
            JobStatus::Cancelled => "Cancelado".to_string(),
            JobStatus::Failed(e) => format!("Error: {e}"),
        };

        let mut controls = row![
            text(&job.title).size(12).width(Length::Fill),
            text(status_label).size(11).color(p.text_muted),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        if !job.status.is_terminal() {
            if job.pausable {
                let is_paused = matches!(job.status, JobStatus::Paused);
                controls = controls.push(
                    button(text(if is_paused { "▶" } else { "⏸" }).size(11))
                        .style(theme_ext::ghost_button(p, false))
                        .padding([2, 6])
                        .on_press(Message::TogglePauseJob(job.id, !is_paused)),
                );
            }
            controls = controls.push(
                button(text("✕").size(11).color(p.danger))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([2, 6])
                    .on_press(Message::CancelJob(job.id)),
            );
        }

        col = col.push(
            column![
                controls,
                progress_bar(0.0..=1.0, frac)
                    .length(Length::Fill)
                    .girth(8.0)
                    .style(theme_ext::progress_bar_style(p)),
            ]
            .spacing(4),
        );
    }

    container(column![rule::horizontal(1), col])
        .width(Length::Fill)
        .style(theme_ext::sidebar_container(p))
        .into()
}

fn size_pill<'a>(size: IconSize, current: IconSize, p: Palette) -> Element<'a, Message> {
    button(
        text(size.short_label())
            .size(12)
            .width(Length::Fill)
            .align_x(Alignment::Center),
    )
    .width(Length::FillPortion(1))
    .padding([5, 4])
    .style(theme_ext::sidebar_item_button(p, size == current))
    .on_press(Message::SetIconSize(size))
    .into()
}

fn input_modal<'a>(
    title: &'a str,
    placeholder: &'a str,
    value: &'a str,
    submit: Message,
    p: Palette,
) -> Element<'a, Message> {
    container(
        column![
            text(title).size(15).color(p.accent),
            text_input(placeholder, value)
                .id(iced::widget::Id::new(MODAL_INPUT_ID))
                .on_input(Message::ModalTextChanged)
                .on_submit(submit.clone())
                .style(theme_ext::input_style(p))
                .padding([7, 10])
                .size(13),
            row![
                Space::new().width(Length::Fill),
                button(text("Cancelar").size(12))
                    .style(theme_ext::ghost_button(p, false))
                    .padding([6, 12])
                    .on_press(Message::CloseModal),
                button(text("Aceptar").size(12))
                    .style(theme_ext::accent_button(p))
                    .padding([6, 14])
                    .on_press(submit),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .padding(16),
    )
    .width(Length::Fixed(420.0))
    .style(theme_ext::card_container(p))
    .into()
}

fn menu_btn<'a>(label: impl Into<String>, msg: Message, p: Palette) -> Element<'a, Message> {
    button(text(label.into()).size(13))
        .width(Length::Fill)
        .padding([5, 10])
        .style(theme_ext::ghost_button(p, false))
        .on_press(msg)
        .into()
}

fn menu_shortcut<'a>(
    label: impl Into<String>,
    shortcut: &'a str,
    msg: Message,
    p: Palette,
) -> Element<'a, Message> {
    button(
        row![
            text(label.into()).size(13).width(Length::Fill),
            text(shortcut).size(11).color(p.text_muted),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([5, 10])
    .style(theme_ext::ghost_button(p, false))
    .on_press(msg)
    .into()
}
