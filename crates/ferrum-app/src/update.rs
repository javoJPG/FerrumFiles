use crate::message::{DirLoadOutcome, Message};
use crate::state::{
    FerrumApp, FileDragState, OverlayModal, PaneId, PaneState, PreviewDrawerState, TabState,
};
use ferrum_config::{
    ActionsConfig, AppConfig, IconSize, KeyChord, NetworkBookmark, ViewMode, builtin_themes,
    load_theme,
};
use ferrum_core::{FerrumError, FileEntry, Scheme, VfsUri};
use ferrum_jobs::{JobEvent, JobRequest, JobStatus, UndoAction};
use ferrum_preview::{ThumbnailRequest, ThumbnailSize, load_quick_preview};
use ferrum_search::{SearchQuery, spawn_recursive_search};
use ferrum_sys::{ClipboardOp, FileManagerCommand};
use ferrum_vfs_net::NetworkCredentials;
use iced::Task;
use iced::keyboard::{Event as KeyEvent, Key, key::Named};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub fn path_input_id(pane: PaneId) -> iced::widget::Id {
    match pane {
        PaneId::Left => iced::widget::Id::new("ferrum-path-left"),
        PaneId::Right => iced::widget::Id::new("ferrum-path-right"),
    }
}

pub fn filter_input_id(pane: PaneId) -> iced::widget::Id {
    match pane {
        PaneId::Left => iced::widget::Id::new("ferrum-filter-left"),
        PaneId::Right => iced::widget::Id::new("ferrum-filter-right"),
    }
}

pub fn pane_scroll_id(pane: PaneId) -> iced::widget::Id {
    match pane {
        PaneId::Left => iced::widget::Id::new("ferrum-scroll-left"),
        PaneId::Right => iced::widget::Id::new("ferrum-scroll-right"),
    }
}

fn reset_scroll_task(pane: PaneId) -> Task<Message> {
    iced::widget::operation::scroll_to(
        pane_scroll_id(pane),
        iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
    )
}

pub const PALETTE_INPUT_ID: &str = "ferrum-palette-input";
pub const MODAL_INPUT_ID: &str = "ferrum-modal-input";

pub fn initial_tasks(app: &mut FerrumApp, initial_uri: VfsUri) -> Task<Message> {
    let load_task = spawn_load_dir(app, PaneId::Left, initial_uri);
    let dev_task = Task::perform(ferrum_sys::list_storage_devices(), Message::DevicesLoaded);
    Task::batch([load_task, dev_task])
}

pub fn update(app: &mut FerrumApp, message: Message) -> Task<Message> {
    match message {
        Message::Noop => Task::none(),
        Message::DismissToast => {
            app.toast = None;
            Task::none()
        }

        // ── Navigation & Tabs ─────────────────────────────────────────
        Message::FocusPane(pane) => {
            if pane == PaneId::Right && app.right_pane.is_none() {
                return Task::none();
            }
            app.active_pane = pane;
            Task::none()
        }

        Message::Navigate(pane, uri) => {
            tracing::debug!(?pane, uri = %uri, "navigate");
            app.active_pane = pane;
            app.modal = None;
            app.last_click = None;
            let p = app.pane_mut(pane);
            p.recursive_search = false;
            p.path_edit_mode = false;
            p.path_input = uri.display_string();
            p.tab_mut().history.push(uri.clone());
            p.tab_mut().selection.clear();
            p.tab_mut().filter_query.clear();
            p.tab_mut().scroll_offset_y = 0.0;
            Task::batch([reset_scroll_task(pane), spawn_load_dir(app, pane, uri)])
        }

        Message::GoBack(pane) => {
            app.active_pane = pane;
            app.modal = None;
            app.last_click = None;
            let target = app.pane_mut(pane).tab_mut().history.go_back().cloned();
            if let Some(uri) = target {
                let p = app.pane_mut(pane);
                p.path_input = uri.display_string();
                p.tab_mut().scroll_offset_y = 0.0;
                p.tab_mut().selection.clear();
                Task::batch([reset_scroll_task(pane), spawn_load_dir(app, pane, uri)])
            } else {
                Task::none()
            }
        }

        Message::GoForward(pane) => {
            app.active_pane = pane;
            app.modal = None;
            app.last_click = None;
            let target = app.pane_mut(pane).tab_mut().history.go_forward().cloned();
            if let Some(uri) = target {
                let p = app.pane_mut(pane);
                p.path_input = uri.display_string();
                p.tab_mut().scroll_offset_y = 0.0;
                p.tab_mut().selection.clear();
                Task::batch([reset_scroll_task(pane), spawn_load_dir(app, pane, uri)])
            } else {
                Task::none()
            }
        }

        Message::GoUp(pane) => {
            let parent = app.pane(pane).tab().current_uri().parent();
            if let Some(uri) = parent {
                update(app, Message::Navigate(pane, uri))
            } else {
                Task::none()
            }
        }

        Message::Refresh(pane) => {
            let uri = app.pane(pane).tab().current_uri().clone();
            spawn_load_dir(app, pane, uri)
        }

        Message::DirLoaded {
            pane,
            tab_id,
            load_gen,
            uri,
            outcome,
        } => {
            // Discard stale or cancelled background loads so they never overwrite entries or wipe selection.
            if app.load_gen.get(&pane).copied() != Some(load_gen) {
                return Task::none();
            }
            if matches!(outcome, DirLoadOutcome::Cancelled) {
                if let Some(tab) = app.pane_mut(pane).tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.loading = false;
                }
                return Task::none();
            }

            let show_hidden = app.show_hidden;
            let (pane_ref, live_filter) = split_pane_and_filter(app, pane);
            if let Some(tab) = pane_ref.tabs.iter_mut().find(|t| t.id == tab_id) {
                if tab.current_uri() != &uri {
                    return Task::none();
                }
                tab.loading = false;
                match outcome {
                    DirLoadOutcome::Loaded(entries) => {
                        tab.entries = entries;
                        tab.error = None;
                        tab.recompute_visible(show_hidden, live_filter);
                        tracing::debug!(
                            ?pane,
                            count = tab.visible_indices.len(),
                            sel_len = tab.selection.len(),
                            uri = %uri,
                            "dir loaded"
                        );
                    }
                    DirLoadOutcome::Error(err) => {
                        tab.error = Some(err);
                    }
                    DirLoadOutcome::Cancelled => {}
                }
            }
            if app.config.thumbnails.enabled {
                spawn_visible_thumbnails(app, pane)
            } else {
                Task::none()
            }
        }

        Message::NewTab(pane) => {
            app.modal = None;
            let uri = app.pane(pane).tab().current_uri().clone();
            let sort = app.default_sort();
            let mode = app.pane(pane).tab().view_mode;
            let id = app.alloc_tab_id();
            let p = app.pane_mut(pane);
            p.tabs.push(TabState::new(id, uri.clone(), sort, mode));
            p.active_tab = p.tabs.len() - 1;
            p.path_input = uri.display_string();
            app.active_pane = pane;
            spawn_load_dir(app, pane, uri)
        }

        Message::SelectTab(pane, idx) => {
            app.active_pane = pane;
            let p = app.pane_mut(pane);
            if idx < p.tabs.len() {
                p.active_tab = idx;
                p.path_input = p.tab().current_uri().display_string();
                p.path_edit_mode = false;
            }
            Task::none()
        }

        Message::CloseTab(pane, idx) => {
            let p = app.pane_mut(pane);
            if p.tabs.len() <= 1 || idx >= p.tabs.len() {
                return Task::none();
            }
            p.tabs.remove(idx);
            if p.active_tab >= p.tabs.len() {
                p.active_tab = p.tabs.len() - 1;
            }
            p.path_input = p.tab().current_uri().display_string();
            Task::none()
        }

        Message::ToggleSplitPane => {
            app.modal = None;
            if app.right_pane.is_some() {
                app.right_pane = None;
                app.active_pane = PaneId::Left;
                Task::none()
            } else {
                let uri = app.left_pane.tab().current_uri().clone();
                let mode = app.left_pane.tab().view_mode;
                let id = app.alloc_tab_id();
                let tab = TabState::new(id, uri.clone(), app.default_sort(), mode);
                app.right_pane = Some(PaneState::new(tab));
                app.active_pane = PaneId::Right;
                spawn_load_dir(app, PaneId::Right, uri)
            }
        }

        // ── Path Bar, Inline Search & Filter ──────────────────────────
        Message::BeginEditPath(pane) => {
            app.active_pane = pane;
            app.modal = None;
            let p = app.pane_mut(pane);
            p.path_edit_mode = true;
            p.path_input = p.tab().current_uri().display_string();
            iced::widget::operation::focus(path_input_id(pane))
        }

        Message::PathInputChanged(pane, val) => {
            app.pane_mut(pane).path_input = val;
            Task::none()
        }

        Message::SubmitPath(pane) => {
            let raw = app.pane(pane).path_input.clone();
            match VfsUri::parse(&raw) {
                Ok(uri) => update(app, Message::Navigate(pane, uri)),
                Err(err) => {
                    app.set_toast(format!("Ruta inválida: {err}"), true);
                    Task::none()
                }
            }
        }

        Message::CancelEditPath(pane) => {
            let p = app.pane_mut(pane);
            p.path_edit_mode = false;
            p.path_input = p.tab().current_uri().display_string();
            Task::none()
        }

        Message::ToggleSearchBar(pane) => {
            app.active_pane = pane;
            app.modal = None;
            let opened = {
                let p = app.pane_mut(pane);
                p.search_bar_open = !p.search_bar_open;
                if !p.search_bar_open {
                    p.recursive_search = false;
                    p.search_results.clear();
                    p.searching = false;
                    p.tab_mut().filter_query.clear();
                }
                p.search_bar_open
            };
            if !opened {
                if let Some(cancel) = app.search_cancel.take() {
                    cancel.cancel();
                }
                let show_hidden = app.show_hidden;
                let (p, live_filter) = split_pane_and_filter(app, pane);
                p.tab_mut().recompute_visible(show_hidden, live_filter);
                Task::none()
            } else {
                iced::widget::operation::focus(filter_input_id(pane))
            }
        }

        Message::FilterChanged(pane, q) => {
            let show_hidden = app.show_hidden;
            let (pane_ref, live_filter) = split_pane_and_filter(app, pane);
            let tab = pane_ref.tab_mut();
            tab.filter_query = q;
            tab.scroll_offset_y = 0.0;
            tab.recompute_visible(show_hidden, live_filter);
            reset_scroll_task(pane)
        }

        Message::ToggleRecursiveSearch(pane) => {
            app.active_pane = pane;
            let now_rec = {
                let p = app.pane_mut(pane);
                p.search_bar_open = true;
                p.recursive_search = !p.recursive_search;
                if !p.recursive_search {
                    p.search_results.clear();
                    p.searching = false;
                }
                p.recursive_search
            };
            if !now_rec && let Some(cancel) = app.search_cancel.take() {
                cancel.cancel();
            }
            iced::widget::operation::focus(filter_input_id(pane))
        }

        Message::SearchInputChanged(pane, q) => {
            app.pane_mut(pane).search_query = q;
            Task::none()
        }

        Message::SubmitSearch(pane) => {
            let root = app.pane(pane).tab().current_uri().to_local_path();
            let pattern = app.pane(pane).search_query.clone();
            let Some(root_path) = root else {
                app.set_toast(
                    "La búsqueda recursiva está disponible en carpetas locales",
                    true,
                );
                return Task::none();
            };
            if let Some(prev) = app.search_cancel.take() {
                prev.cancel();
            }
            let cancel = CancellationToken::new();
            app.search_cancel = Some(cancel.clone());
            let p = app.pane_mut(pane);
            p.recursive_search = true;
            p.searching = true;
            p.search_results.clear();

            let mut query = SearchQuery::new(root_path, pattern);
            query.include_hidden = app.show_hidden;

            Task::perform(
                async move {
                    let mut rx = spawn_recursive_search(query, cancel);
                    let mut hits = Vec::new();
                    while let Some(hit) = rx.recv().await {
                        hits.push(hit);
                    }
                    hits.sort_by_key(|a| std::cmp::Reverse(a.score));
                    hits
                },
                move |hits| Message::SearchResultsReady(pane, hits),
            )
        }

        Message::SearchResultsReady(pane, hits) => {
            let p = app.pane_mut(pane);
            p.searching = false;
            p.search_results = hits;
            Task::none()
        }

        // ── View Mode, Icon Size, Sort & Selection ────────────────────
        Message::ToggleViewMenu => {
            if matches!(app.modal, Some(OverlayModal::ViewMenu)) {
                app.modal = None;
            } else {
                app.modal = Some(OverlayModal::ViewMenu);
            }
            Task::none()
        }

        Message::ToggleHamburgerMenu => {
            if matches!(app.modal, Some(OverlayModal::HamburgerMenu)) {
                app.modal = None;
            } else {
                app.modal = Some(OverlayModal::HamburgerMenu);
            }
            Task::none()
        }

        Message::SetViewMode(pane, mode) => {
            app.modal = None;
            let tab = app.pane_mut(pane).tab_mut();
            tab.view_mode = mode;
            tab.scroll_offset_y = 0.0;
            app.config.view.default_mode = mode;
            app.persist_config();
            let scroll_task = reset_scroll_task(pane);
            if mode == ViewMode::Grid && app.config.thumbnails.enabled {
                Task::batch([scroll_task, spawn_visible_thumbnails(app, pane)])
            } else {
                scroll_task
            }
        }

        Message::SetIconSize(size) => {
            let prev_large = matches!(app.icon_size, IconSize::Large | IconSize::ExtraLarge);
            let next_large = matches!(size, IconSize::Large | IconSize::ExtraLarge);
            app.icon_size = size;
            app.config.view.icon_size = size;
            app.config.view.icon_size_grid = size.icon_px() as u32;
            app.left_pane.tab_mut().scroll_offset_y = 0.0;
            let mut tasks = vec![reset_scroll_task(PaneId::Left)];
            if let Some(ref mut right) = app.right_pane {
                right.tab_mut().scroll_offset_y = 0.0;
                tasks.push(reset_scroll_task(PaneId::Right));
            }
            app.persist_config();

            if prev_large != next_large && app.config.thumbnails.enabled {
                app.thumb_handles.clear();
                app.thumb_in_flight.clear();
                tasks.push(spawn_visible_thumbnails(app, PaneId::Left));
                if app.right_pane.is_some() {
                    tasks.push(spawn_visible_thumbnails(app, PaneId::Right));
                }
            }
            Task::batch(tasks)
        }

        Message::ZoomIconsIn => {
            let next = app.icon_size.zoom_in();
            if next != app.icon_size {
                update(app, Message::SetIconSize(next))
            } else {
                Task::none()
            }
        }

        Message::ZoomIconsOut => {
            let next = app.icon_size.zoom_out();
            if next != app.icon_size {
                update(app, Message::SetIconSize(next))
            } else {
                Task::none()
            }
        }

        Message::ToggleSort(pane, field) => {
            let show_hidden = app.show_hidden;
            let (pane_ref, live_filter) = split_pane_and_filter(app, pane);
            let tab = pane_ref.tab_mut();
            if tab.sort.field == field {
                tab.sort.order = tab.sort.order.toggle();
            } else {
                tab.sort.field = field;
                tab.sort.order = ferrum_core::SortOrder::Ascending;
            }
            tab.scroll_offset_y = 0.0;
            tab.recompute_visible(show_hidden, live_filter);
            reset_scroll_task(pane)
        }

        Message::ToggleHidden => {
            app.modal = None;
            app.show_hidden = !app.show_hidden;
            let left_tab = app.left_pane.tab_mut();
            left_tab.scroll_offset_y = 0.0;
            left_tab.recompute_visible(app.show_hidden, &mut app.live_filter);
            let mut tasks = vec![reset_scroll_task(PaneId::Left)];
            if let Some(ref mut right) = app.right_pane {
                let right_tab = right.tab_mut();
                right_tab.scroll_offset_y = 0.0;
                right_tab.recompute_visible(app.show_hidden, &mut app.live_filter);
                tasks.push(reset_scroll_task(PaneId::Right));
            }
            Task::batch(tasks)
        }

        Message::Scrolled(pane, viewport) => {
            let tab = app.pane_mut(pane).tab_mut();
            tab.scroll_offset_y = viewport.absolute_offset().y;
            tab.viewport_height = viewport.bounds().height.max(200.0);
            if app.config.thumbnails.enabled {
                spawn_visible_thumbnails(app, pane)
            } else {
                Task::none()
            }
        }

        Message::ClickEntry(pane, uri, visible_idx) => {
            app.active_pane = pane;
            app.modal = None;
            app.pending_single_select = None;
            let ctrl = app.modifiers.control();
            let shift = app.modifiers.shift();
            let now = Instant::now();

            // Clean double-click detection in app state (no competing MouseArea handlers).
            let is_double_click = !ctrl
                && !shift
                && app.last_click.as_ref().is_some_and(|(p, u, t)| {
                    *p == pane && u == &uri && now.duration_since(*t) <= Duration::from_millis(380)
                });

            if is_double_click {
                app.last_click = None;
                return update(app, Message::ActivateEntry(pane, visible_idx));
            }

            app.last_click = Some((pane, uri.clone(), now));

            let ordered_uris = app.pane(pane).tab().visible_uris();
            let tab = app.pane_mut(pane).tab_mut();
            if shift {
                tab.selection.select_range(visible_idx, &ordered_uris);
            } else if ctrl {
                tab.selection.toggle(visible_idx, uri.clone());
            } else {
                tab.selection.select_single(visible_idx, uri.clone());
            }
            tracing::debug!(
                ?pane,
                visible_idx,
                ctrl,
                shift,
                sel_len = tab.selection.len(),
                uri = %uri,
                "click entry"
            );

            if app.show_preview_drawer {
                return spawn_preview_drawer_for_selection(app);
            }
            Task::none()
        }

        Message::PressEntry(pane, uri, visible_idx) => {
            app.active_pane = pane;
            app.modal = None;
            let ctrl = app.modifiers.control();
            let shift = app.modifiers.shift();

            // Preserve multi-selection on press when clicking an already-selected item so the user
            // can drag all selected files together; collapse on ReleaseEntry if no drag happened.
            let keep_multi = !ctrl && !shift && {
                let sel = &app.pane(pane).tab().selection;
                sel.len() > 1 && sel.contains(&uri)
            };
            if keep_multi {
                app.pending_single_select = Some((pane, uri, visible_idx));
                return Task::none();
            }

            app.pending_single_select = None;
            update(app, Message::ClickEntry(pane, uri, visible_idx))
        }

        Message::ReleaseEntry(pane, uri, visible_idx) => {
            if let Some((p, u, idx)) = app.pending_single_select.take()
                && p == pane
                && u == uri
                && idx == visible_idx
            {
                return update(app, Message::ClickEntry(pane, uri, visible_idx));
            }
            Task::none()
        }

        Message::StartFileDrag(pane, pressed_uri) => {
            app.active_pane = pane;
            app.modal = None;
            app.last_click = None;
            app.pending_single_select = None;

            let uris: Vec<VfsUri> = {
                let tab = app.pane(pane).tab();
                if tab.selection.contains(&pressed_uri) && !tab.selection.is_empty() {
                    tab.selected_entries()
                        .into_iter()
                        .map(|e| e.uri.clone())
                        .collect()
                } else {
                    vec![pressed_uri.clone()]
                }
            };
            if uris.is_empty() {
                return Task::none();
            }

            let label = if uris.len() == 1 {
                uris[0]
                    .file_name()
                    .map(str::to_string)
                    .unwrap_or_else(|| "1 elemento".to_string())
            } else {
                format!("{} elementos", uris.len())
            };

            app.file_drag = Some(FileDragState {
                source_pane: pane,
                uris,
                label,
                hover_target: None,
                cursor: crate::subscriptions::last_cursor_pos(),
            });
            crate::subscriptions::set_file_drag_active(true);
            Task::none()
        }

        Message::FileDragMoved(pos) => {
            app.cursor_pos = pos;
            if let Some(ref mut drag) = app.file_drag {
                drag.cursor = pos;
            }
            Task::none()
        }

        Message::SetDropTarget(target) => {
            if let Some(ref mut drag) = app.file_drag {
                let valid = target.filter(|t| {
                    let t_path = t.dest_uri.path().trim_end_matches('/');
                    !drag.uris.iter().any(|src| {
                        if src == &t.dest_uri {
                            return true;
                        }
                        if src.scheme() == t.dest_uri.scheme()
                            && src.authority() == t.dest_uri.authority()
                        {
                            let s_path = src.path().trim_end_matches('/');
                            if !s_path.is_empty() && t_path.starts_with(s_path) {
                                return t_path.as_bytes().get(s_path.len()) == Some(&b'/');
                            }
                        }
                        false
                    })
                });
                drag.hover_target = valid;
            }
            Task::none()
        }

        Message::ClearDropTargetIf(uri) => {
            if let Some(ref mut drag) = app.file_drag
                && drag
                    .hover_target
                    .as_ref()
                    .is_some_and(|t| t.dest_uri == uri)
            {
                drag.hover_target = None;
            }
            Task::none()
        }

        Message::FinishFileDrag => {
            crate::subscriptions::set_file_drag_active(false);
            let Some(drag) = app.file_drag.take() else {
                return Task::none();
            };
            let Some(target) = drag.hover_target else {
                return Task::none();
            };

            if target.dest_uri.scheme() == &Scheme::Trash {
                return submit_job(app, JobRequest::Trash { targets: drag.uris });
            }

            let is_copy = app.modifiers.control();
            let sources: Vec<VfsUri> = drag
                .uris
                .into_iter()
                .filter(|u| {
                    if u == &target.dest_uri {
                        return false;
                    }
                    if !is_copy && u.parent().as_ref() == Some(&target.dest_uri) {
                        return false;
                    }
                    true
                })
                .collect();

            if sources.is_empty() {
                return Task::none();
            }

            let req = if is_copy {
                JobRequest::Copy {
                    sources,
                    dest_dir: target.dest_uri,
                }
            } else {
                JobRequest::Move {
                    sources,
                    dest_dir: target.dest_uri,
                }
            };
            submit_job(app, req)
        }

        Message::CancelFileDrag => {
            crate::subscriptions::set_file_drag_active(false);
            app.file_drag = None;
            Task::none()
        }

        Message::FileDragLeftWindow => {
            crate::subscriptions::set_file_drag_active(false);
            let Some(drag) = app.file_drag.take() else {
                return Task::none();
            };
            launch_external_drag(app, drag.uris);
            Task::none()
        }

        Message::LaunchExternalDrag => {
            app.modal = None;
            let uris: Vec<VfsUri> = app
                .active_pane_state()
                .tab()
                .selected_entries()
                .into_iter()
                .map(|e| e.uri.clone())
                .collect();
            if !uris.is_empty() {
                launch_external_drag(app, uris);
            }
            Task::none()
        }

        Message::SelectEntry(pane, visible_idx) => {
            app.active_pane = pane;
            let ordered_uris = app.pane(pane).tab().visible_uris();
            let Some(uri) = ordered_uris.get(visible_idx).cloned() else {
                return Task::none();
            };
            let tab = app.pane_mut(pane).tab_mut();
            tab.selection.select_single(visible_idx, uri);
            if app.show_preview_drawer {
                return spawn_preview_drawer_for_selection(app);
            }
            Task::none()
        }

        Message::ClearSelection(pane) => {
            app.active_pane = pane;
            app.modal = None;
            app.last_click = None;
            if !app.modifiers.control() && !app.modifiers.shift() {
                app.pane_mut(pane).tab_mut().selection.clear();
            }
            Task::none()
        }

        Message::MarqueeStart(pane) => {
            app.active_pane = pane;
            app.modal = None;
            app.last_click = None;
            let additive = app.modifiers.control() || app.modifiers.shift();
            app.marquee_base = if additive {
                Some(app.pane(pane).tab().selection.snapshot())
            } else {
                Some(HashSet::new())
            };
            Task::none()
        }

        Message::MarqueeUpdate(pane, hit_uris, cursor_idx) => {
            let mut next = app.marquee_base.clone().unwrap_or_default();
            next.extend(hit_uris);
            app.pane_mut(pane)
                .tab_mut()
                .selection
                .set_from_uris(next, cursor_idx);
            Task::none()
        }

        Message::MarqueeEnd(_pane) => {
            app.marquee_base = None;
            if app.show_preview_drawer {
                return spawn_preview_drawer_for_selection(app);
            }
            Task::none()
        }

        Message::OpenContextMenuByIndex(pane, vis_idx_opt) => {
            let entry = vis_idx_opt.and_then(|vis_idx| {
                let tab = app.pane(pane).tab();
                tab.visible_indices
                    .get(vis_idx)
                    .and_then(|&i| tab.entries.get(i))
                    .cloned()
            });
            update(app, Message::OpenContextMenu(pane, entry))
        }

        Message::ActivateEntry(pane, visible_idx) => {
            tracing::debug!(?pane, visible_idx, "activate entry");
            let entry = {
                let tab = app.pane(pane).tab();
                tab.visible_indices
                    .get(visible_idx)
                    .and_then(|&i| tab.entries.get(i))
                    .cloned()
            };
            let Some(entry) = entry else {
                return Task::none();
            };

            if entry.is_traversable_dir() {
                return update(app, Message::Navigate(pane, entry.uri));
            }
            if entry.is_archive()
                && let Some(local_path) = entry.uri.to_local_path()
            {
                let archive_uri = VfsUri::from_archive(local_path, "");
                return update(app, Message::Navigate(pane, archive_uri));
            }
            if let Some(local) = entry.uri.to_local_path()
                && let Err(err) = ferrum_sys::open_default(&local)
            {
                app.set_toast(format!("No se pudo abrir: {err}"), true);
            }
            Task::none()
        }

        Message::OpenContextMenu(pane, entry) => {
            app.active_pane = pane;
            if let Some(ref e) = entry {
                let tab = app.pane_mut(pane).tab_mut();
                if !tab.selection.contains(&e.uri)
                    && let Some(pos) = tab
                        .visible_indices
                        .iter()
                        .position(|&i| tab.entries[i].uri == e.uri)
                {
                    tab.selection.select_single(pos, e.uri.clone());
                }
            }
            app.cursor_pos = crate::subscriptions::last_cursor_pos();
            app.modal = Some(OverlayModal::ContextMenu {
                pane,
                entry,
                pos: app.cursor_pos,
            });
            Task::none()
        }

        Message::CloseModal => {
            app.modal = None;
            Task::none()
        }

        // ── File Operations, Clipboard & Undo ─────────────────────────
        Message::CopySelected => {
            let uris: Vec<VfsUri> = app
                .active_pane_state()
                .tab()
                .selected_entries()
                .into_iter()
                .map(|e| e.uri.clone())
                .collect();
            if !uris.is_empty() {
                let count = uris.len();
                app.cut_uris.clear();
                let _ = app.clipboard.set_files(ClipboardOp::Copy, uris);
                app.set_toast(format!("{count} elemento(s) copiado(s)"), false);
            }
            app.modal = None;
            Task::none()
        }

        Message::CutSelected => {
            let uris: Vec<VfsUri> = app
                .active_pane_state()
                .tab()
                .selected_entries()
                .into_iter()
                .map(|e| e.uri.clone())
                .collect();
            if !uris.is_empty() {
                let count = uris.len();
                app.cut_uris = uris.iter().cloned().collect();
                let _ = app.clipboard.set_files(ClipboardOp::Cut, uris);
                app.set_toast(format!("{count} elemento(s) cortado(s)"), false);
            }
            app.modal = None;
            Task::none()
        }

        Message::PasteIntoActive => {
            app.modal = None;
            let Some(payload) = app.clipboard.get_files() else {
                app.set_toast("El portapapeles no contiene archivos", true);
                return Task::none();
            };
            let dest_dir = app.active_pane_state().tab().current_uri().clone();
            let req = match payload.op {
                ClipboardOp::Copy => JobRequest::Copy {
                    sources: payload.uris,
                    dest_dir,
                },
                ClipboardOp::Cut => {
                    app.clipboard.clear_local();
                    JobRequest::Move {
                        sources: payload.uris,
                        dest_dir,
                    }
                }
            };
            submit_job(app, req)
        }

        Message::TrashSelected => {
            app.modal = None;
            let targets: Vec<VfsUri> = app
                .active_pane_state()
                .tab()
                .selected_entries()
                .into_iter()
                .map(|e| e.uri.clone())
                .collect();
            if targets.is_empty() {
                return Task::none();
            }
            if app.active_pane_state().tab().current_uri().scheme() == &Scheme::Trash {
                app.modal = Some(OverlayModal::ConfirmDelete { targets });
                return Task::none();
            }
            submit_job(app, JobRequest::Trash { targets })
        }

        Message::RequestPermanentDelete => {
            let targets: Vec<VfsUri> = app
                .active_pane_state()
                .tab()
                .selected_entries()
                .into_iter()
                .map(|e| e.uri.clone())
                .collect();
            if !targets.is_empty() {
                app.modal = Some(OverlayModal::ConfirmDelete { targets });
            }
            Task::none()
        }

        Message::ConfirmDeleteExecute => {
            let targets = match app.modal.take() {
                Some(OverlayModal::ConfirmDelete { targets }) => targets,
                _ => return Task::none(),
            };
            submit_job(app, JobRequest::Delete { targets })
        }

        Message::OpenNewFolderDialog => {
            app.modal = Some(OverlayModal::NewFolder {
                name: String::new(),
            });
            iced::widget::operation::focus(iced::widget::Id::new(MODAL_INPUT_ID))
        }

        Message::OpenNewFileDialog => {
            app.modal = Some(OverlayModal::NewFile {
                name: String::new(),
            });
            iced::widget::operation::focus(iced::widget::Id::new(MODAL_INPUT_ID))
        }

        Message::OpenRenameDialog => {
            let selected = app
                .active_pane_state()
                .tab()
                .selected_entries()
                .first()
                .cloned()
                .cloned();
            if let Some(entry) = selected {
                app.modal = Some(OverlayModal::Rename {
                    from: entry.uri,
                    new_name: entry.name,
                });
                return iced::widget::operation::focus(iced::widget::Id::new(MODAL_INPUT_ID));
            }
            Task::none()
        }

        Message::ModalTextChanged(val) => {
            match &mut app.modal {
                Some(OverlayModal::NewFolder { name }) | Some(OverlayModal::NewFile { name }) => {
                    *name = val
                }
                Some(OverlayModal::Rename { new_name, .. }) => *new_name = val,
                _ => {}
            }
            Task::none()
        }

        Message::SubmitNewFolder => {
            let Some(OverlayModal::NewFolder { name }) = app.modal.take() else {
                return Task::none();
            };
            let clean = name.trim();
            if clean.is_empty() {
                return Task::none();
            }
            let uri = app.active_pane_state().tab().current_uri().join(clean);
            submit_job(app, JobRequest::CreateDir { uri })
        }

        Message::SubmitNewFile => {
            let Some(OverlayModal::NewFile { name }) = app.modal.take() else {
                return Task::none();
            };
            let clean = name.trim();
            if clean.is_empty() {
                return Task::none();
            }
            let uri = app.active_pane_state().tab().current_uri().join(clean);
            submit_job(app, JobRequest::CreateFile { uri })
        }

        Message::SubmitRename => {
            let Some(OverlayModal::Rename { from, new_name }) = app.modal.take() else {
                return Task::none();
            };
            let clean = new_name.trim();
            if clean.is_empty() {
                return Task::none();
            }
            let Some(parent) = from.parent() else {
                return Task::none();
            };
            let to = parent.join(clean);
            submit_job(app, JobRequest::Rename { from, to })
        }

        Message::Undo => {
            app.modal = None;
            let Some(action) = app.undo_stack.pop_undo() else {
                app.set_toast("Nada que deshacer", false);
                return Task::none();
            };
            match action {
                UndoAction::Trash { original_names } => {
                    let trash = app.trash_vfs.clone();
                    Task::perform(
                        async move {
                            for name in &original_names {
                                trash
                                    .restore_by_name(name)
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                            Ok(format!(
                                "Restaurado(s) {} elemento(s)",
                                original_names.len()
                            ))
                        },
                        Message::ArchiveOpDone,
                    )
                }
                other => {
                    let reqs = other.into_reverse_requests();
                    let tasks: Vec<Task<Message>> =
                        reqs.into_iter().map(|r| submit_job(app, r)).collect();
                    Task::batch(tasks)
                }
            }
        }

        Message::Redo => {
            if let Some(action) = app.undo_stack.pop_redo() {
                app.set_toast(format!("Rehacer: {}", action.label()), false);
            }
            Task::none()
        }

        Message::RestoreTrashItem(name) => {
            app.modal = None;
            let trash = app.trash_vfs.clone();
            Task::perform(
                async move {
                    let orig = trash
                        .restore_by_name(&name)
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok(format!("Restaurado en {}", orig.display()))
                },
                Message::ArchiveOpDone,
            )
        }

        Message::EmptyTrash => {
            app.modal = None;
            let trash = app.trash_vfs.clone();
            Task::perform(
                async move {
                    let n = trash.empty_trash().await.map_err(|e| e.to_string())?;
                    Ok(format!("Papelera vaciada ({n} elementos)"))
                },
                Message::ArchiveOpDone,
            )
        }

        // ── Archives ──────────────────────────────────────────────────
        Message::ExtractArchiveHere(archive_path) => {
            app.modal = None;
            let stem = archive_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "extracted".to_string());
            let dest = archive_path
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join(stem);
            submit_job(
                app,
                JobRequest::ExtractArchive {
                    archive: archive_path,
                    dest_dir: dest,
                },
            )
        }

        Message::CompressSelectedZip => {
            app.modal = None;
            compress_selected(app, false)
        }

        Message::CompressSelectedTarZst => {
            app.modal = None;
            compress_selected(app, true)
        }

        Message::ArchiveOpDone(res) => {
            match res {
                Ok(msg) => app.set_toast(msg, false),
                Err(err) => app.set_toast(err, true),
            }
            refresh_all_panes(app)
        }

        // ── Jobs & Conflicts ──────────────────────────────────────────
        Message::JobEventReceived(ev) => match ev {
            JobEvent::Updated(snap) => {
                if matches!(snap.status, JobStatus::Cancelled | JobStatus::Failed(_))
                    && snap.title.starts_with("Moviendo")
                {
                    app.cut_uris.clear();
                }
                if let Some(existing) = app.active_jobs.iter_mut().find(|j| j.id == snap.id) {
                    *existing = snap;
                } else {
                    app.active_jobs.push(snap);
                }
                Task::none()
            }
            JobEvent::Conflict(info) => {
                app.modal = Some(OverlayModal::Conflict(info));
                Task::none()
            }
            JobEvent::Completed { id, undo } => {
                let completed_title = app
                    .active_jobs
                    .iter()
                    .find(|j| j.id == id)
                    .map(|j| j.title.clone());
                if matches!(undo, Some(UndoAction::Move { .. }))
                    || completed_title
                        .as_deref()
                        .is_some_and(|t| t.starts_with("Moviendo"))
                {
                    app.cut_uris.clear();
                }
                if let Some(title) = completed_title
                    && (title.starts_with("Comprimiendo") || title.starts_with("Extrayendo"))
                {
                    app.set_toast(format!("Listo: {title}"), false);
                }
                if let Some(u) = undo {
                    app.undo_stack.push(u);
                }
                refresh_all_panes(app)
            }
            JobEvent::Failed { id: _, error } => {
                app.cut_uris.clear();
                app.set_toast(format!("Error en operación: {error}"), true);
                Task::none()
            }
        },

        Message::ToggleJobsDrawer => {
            app.modal = None;
            app.show_jobs_drawer = !app.show_jobs_drawer;
            Task::none()
        }

        Message::TogglePauseJob(id, paused) => {
            let mgr = app.job_manager.clone();
            Task::perform(async move { mgr.set_paused(id, paused).await }, |_| {
                Message::Noop
            })
        }

        Message::CancelJob(id) => {
            let mgr = app.job_manager.clone();
            Task::perform(async move { mgr.cancel(id).await }, |_| Message::Noop)
        }

        Message::ResolveConflict(id, decision) => {
            app.modal = None;
            let mgr = app.job_manager.clone();
            Task::perform(
                async move { mgr.resolve_conflict(id, decision).await },
                |_| Message::Noop,
            )
        }

        Message::ClearFinishedJobs => {
            app.active_jobs.retain(|j| !j.status.is_terminal());
            Task::none()
        }

        // ── Thumbnails, Preview Drawer & Quick Look ───────────────────
        Message::ThumbnailReady(uri, frame) => {
            app.thumb_in_flight.remove(&uri);
            let expected = (frame.width as usize)
                .saturating_mul(frame.height as usize)
                .saturating_mul(4);
            if frame.width > 0 && frame.height > 0 && frame.pixels.len() == expected {
                let handle =
                    iced::widget::image::Handle::from_rgba(frame.width, frame.height, frame.pixels);
                app.thumb_handles.insert(uri, handle);
            }
            Task::none()
        }

        Message::TogglePreviewDrawer => {
            app.modal = None;
            app.show_preview_drawer = !app.show_preview_drawer;
            if app.show_preview_drawer {
                spawn_preview_drawer_for_selection(app)
            } else {
                Task::none()
            }
        }

        Message::OpenQuickLook => {
            if matches!(app.modal, Some(OverlayModal::QuickLook { .. })) {
                app.modal = None;
                return Task::none();
            }
            let entry = app
                .active_pane_state()
                .tab()
                .selected_entries()
                .first()
                .cloned()
                .cloned();
            let Some(entry) = entry else {
                app.modal = None;
                return Task::none();
            };
            let uri = entry.uri.clone();
            app.modal = Some(OverlayModal::QuickLook {
                entry: entry.clone(),
                content: None,
                loading: true,
                pdf_page: 0,
            });
            Task::perform(
                async move {
                    load_quick_preview(entry, 0)
                        .await
                        .map_err(|e| e.to_string())
                },
                move |result| Message::PreviewLoaded {
                    uri,
                    pdf_page: 0,
                    result,
                },
            )
        }

        Message::QuickLookPage(page) => {
            let entry_opt = match &mut app.modal {
                Some(OverlayModal::QuickLook {
                    entry,
                    loading,
                    pdf_page,
                    ..
                }) => {
                    *loading = true;
                    *pdf_page = page;
                    Some(entry.clone())
                }
                _ => app.preview_drawer.as_mut().map(|d| {
                    d.loading = true;
                    d.pdf_page = page;
                    d.entry.clone()
                }),
            };
            let Some(entry) = entry_opt else {
                return Task::none();
            };
            let uri = entry.uri.clone();
            Task::perform(
                async move {
                    load_quick_preview(entry, page)
                        .await
                        .map_err(|e| e.to_string())
                },
                move |result| Message::PreviewLoaded {
                    uri,
                    pdf_page: page,
                    result,
                },
            )
        }

        Message::PreviewLoaded {
            uri,
            pdf_page,
            result,
        } => {
            let content = result.ok();
            if let Some(OverlayModal::QuickLook {
                entry,
                content: slot,
                loading,
                pdf_page: p,
            }) = &mut app.modal
                && entry.uri == uri
            {
                *slot = content.clone();
                *loading = false;
                *p = pdf_page;
            }
            if let Some(ref mut drawer) = app.preview_drawer
                && drawer.uri == uri
            {
                drawer.content = content;
                drawer.loading = false;
                drawer.pdf_page = pdf_page;
            }
            Task::none()
        }

        // ── Sidebar: Bookmarks, Devices & Network ─────────────────────
        Message::AddCurrentBookmark => {
            app.modal = None;
            let current = app.active_pane_state().tab().current_uri().display_string();
            if !app.config.bookmarks.contains(&current) {
                app.config.bookmarks.push(current);
                app.persist_config();
                app.set_toast("Marcador añadido", false);
            }
            Task::none()
        }

        Message::RemoveBookmark(idx) => {
            if idx < app.config.bookmarks.len() {
                app.config.bookmarks.remove(idx);
                app.persist_config();
            }
            Task::none()
        }

        Message::DevicesLoaded(devs) => {
            if app.devices != devs {
                app.devices = devs;
            }
            Task::none()
        }

        Message::RefreshDevices => {
            Task::perform(ferrum_sys::list_storage_devices(), Message::DevicesLoaded)
        }

        Message::MountDevice(obj) => Task::perform(
            async move {
                let mp = ferrum_sys::mount_device(&obj)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(format!("Montado en {}", mp.display()))
            },
            Message::DeviceActionDone,
        ),

        Message::UnmountDevice(obj) => Task::perform(
            async move {
                ferrum_sys::unmount_device(&obj)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok("Dispositivo desmontado de forma segura".to_string())
            },
            Message::DeviceActionDone,
        ),

        Message::EjectDevice(dev) => Task::perform(
            async move {
                ferrum_sys::eject_device(&dev)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok("Dispositivo expulsado de forma segura".to_string())
            },
            Message::DeviceActionDone,
        ),

        Message::DeviceActionDone(res) => {
            match res {
                Ok(m) => app.set_toast(m, false),
                Err(e) => app.set_toast(e, true),
            }
            Task::perform(ferrum_sys::list_storage_devices(), Message::DevicesLoaded)
        }

        Message::OpenConnectDialog => {
            app.modal = Some(OverlayModal::ConnectServer {
                scheme: "sftp".to_string(),
                host: String::new(),
                port: "22".to_string(),
                username: std::env::var("USER").unwrap_or_default(),
                password: String::new(),
                path: "/".to_string(),
            });
            Task::none()
        }

        Message::ConnectSchemeChanged(s) => {
            if let Some(OverlayModal::ConnectServer { scheme, port, .. }) = &mut app.modal {
                *scheme = s.clone();
                *port = if s == "smb" { "445" } else { "22" }.to_string();
            }
            Task::none()
        }
        Message::ConnectHostChanged(v) => {
            if let Some(OverlayModal::ConnectServer { host, .. }) = &mut app.modal {
                *host = v;
            }
            Task::none()
        }
        Message::ConnectPortChanged(v) => {
            if let Some(OverlayModal::ConnectServer { port, .. }) = &mut app.modal {
                *port = v;
            }
            Task::none()
        }
        Message::ConnectUserChanged(v) => {
            if let Some(OverlayModal::ConnectServer { username, .. }) = &mut app.modal {
                *username = v;
            }
            Task::none()
        }
        Message::ConnectPassChanged(v) => {
            if let Some(OverlayModal::ConnectServer { password, .. }) = &mut app.modal {
                *password = v;
            }
            Task::none()
        }
        Message::ConnectPathChanged(v) => {
            if let Some(OverlayModal::ConnectServer { path, .. }) = &mut app.modal {
                *path = v;
            }
            Task::none()
        }

        Message::SubmitConnectServer => {
            let Some(OverlayModal::ConnectServer {
                scheme,
                host,
                port,
                username,
                password,
                path,
            }) = app.modal.take()
            else {
                return Task::none();
            };
            let host = host.trim().to_string();
            if host.is_empty() {
                app.set_toast("Introduce un servidor o IP", true);
                return Task::none();
            }
            let auth = if username.trim().is_empty() {
                format!("{host}:{port}")
            } else {
                format!("{}@{host}:{port}", username.trim())
            };
            let clean_path = if path.starts_with('/') {
                path
            } else {
                format!("/{path}")
            };
            let raw_uri = format!("{scheme}://{auth}{clean_path}");
            let Ok(uri) = VfsUri::parse(&raw_uri) else {
                app.set_toast("URI de red inválida", true);
                return Task::none();
            };

            if !app
                .config
                .network_bookmarks
                .iter()
                .any(|b| b.uri == raw_uri)
            {
                app.config.network_bookmarks.push(NetworkBookmark {
                    name: format!("{scheme}://{host}"),
                    uri: raw_uri.clone(),
                });
                app.persist_config();
            }

            let creds = app.credentials.clone();
            let cred_key = format!("{scheme}://{auth}");
            let pw_opt = if password.is_empty() {
                None
            } else {
                Some(password)
            };
            let pane = app.active_pane;
            let nav_uri = uri.clone();

            Task::perform(
                async move {
                    creds
                        .store(
                            &cred_key,
                            NetworkCredentials {
                                username,
                                password: pw_opt,
                                key_path: None,
                            },
                        )
                        .await;
                },
                move |_| Message::Navigate(pane, nav_uri),
            )
        }

        Message::RemoveNetworkBookmark(idx) => {
            if idx < app.config.network_bookmarks.len() {
                app.config.network_bookmarks.remove(idx);
                app.persist_config();
            }
            Task::none()
        }

        // ── Open With, Custom Actions, Terminal & D-Bus ───────────────
        Message::OpenWithDialog(target, mime) => {
            let apps = ferrum_sys::apps_for_mime(&mime);
            app.modal = Some(OverlayModal::OpenWith { target, apps });
            Task::none()
        }

        Message::LaunchWithApp(desktop_app, path) => {
            app.modal = None;
            if let Err(err) = ferrum_sys::open_with_app(&desktop_app, &[path]) {
                app.set_toast(format!("Error al lanzar app: {err}"), true);
            }
            Task::none()
        }

        Message::RunCustomAction(idx) => {
            app.modal = None;
            let Some(action) = app.actions_config.actions.get(idx).cloned() else {
                return Task::none();
            };
            let cwd = app
                .active_pane_state()
                .tab()
                .current_uri()
                .to_local_path()
                .unwrap_or_else(|| PathBuf::from("/"));
            let selected: Vec<PathBuf> = app
                .active_pane_state()
                .tab()
                .selected_entries()
                .into_iter()
                .filter_map(|e| e.uri.to_local_path())
                .collect();
            match ferrum_sys::spawn_custom_action(&action, &cwd, &selected) {
                Ok(()) => {
                    if action.notify_on_complete {
                        app.set_toast(format!("Acción '{}' ejecutada", action.name), false);
                    }
                }
                Err(err) => app.set_toast(err.to_string(), true),
            }
            Task::none()
        }

        Message::OpenExternalTerminal => {
            app.modal = None;
            let cwd = app
                .active_pane_state()
                .tab()
                .current_uri()
                .to_local_path()
                .unwrap_or_else(|| PathBuf::from("/"));
            if let Err(err) =
                ferrum_sys::spawn_external_terminal(&cwd, &app.config.general.terminal_command)
            {
                app.set_toast(err.to_string(), true);
            }
            Task::none()
        }

        Message::ToggleEmbeddedTerminal => {
            app.modal = None;
            app.show_terminal = !app.show_terminal;
            if app.show_terminal && app.terminal.is_none() {
                let cwd = app.active_pane_state().tab().current_uri().to_local_path();
                let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string());
                let settings = iced_term::settings::Settings {
                    backend: iced_term::settings::BackendSettings {
                        program: shell,
                        working_directory: cwd,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                match iced_term::Terminal::new(1, settings) {
                    Ok(term) => {
                        let wid = term.widget_id().clone();
                        app.terminal = Some(term);
                        return iced_term::TerminalView::focus(wid);
                    }
                    Err(err) => {
                        app.show_terminal = false;
                        app.set_toast(format!("No se pudo iniciar terminal embebida: {err}"), true);
                    }
                }
            }
            Task::none()
        }

        Message::TerminalEvent(ev) => {
            if let Some(ref mut term) = app.terminal {
                let iced_term::Event::BackendCall(_, cmd) = ev;
                let action = term.handle(iced_term::Command::ProxyToBackend(cmd));
                if matches!(action, iced_term::actions::Action::Shutdown) {
                    app.terminal = None;
                    app.show_terminal = false;
                }
            }
            Task::none()
        }

        Message::OpenProperties(entry) => {
            app.modal = Some(OverlayModal::Properties { entry });
            Task::none()
        }

        Message::DbusCommand(cmd) => match cmd {
            FileManagerCommand::ShowFolders(uris) => {
                if let Some(uri) = uris.into_iter().next() {
                    return update(app, Message::Navigate(app.active_pane, uri));
                }
                Task::none()
            }
            FileManagerCommand::ShowItems(uris) | FileManagerCommand::ShowItemProperties(uris) => {
                if let Some(uri) = uris.into_iter().next() {
                    let parent = uri.parent().unwrap_or_else(|| uri.clone());
                    return update(app, Message::Navigate(app.active_pane, parent));
                }
                Task::none()
            }
        },

        // ── Command Palette, Themes & Hot Reload ──────────────────────
        Message::OpenCommandPalette => {
            app.modal = Some(OverlayModal::CommandPalette {
                query: String::new(),
            });
            iced::widget::operation::focus(iced::widget::Id::new(PALETTE_INPUT_ID))
        }

        Message::CommandPaletteQuery(q) => {
            if let Some(OverlayModal::CommandPalette { query }) = &mut app.modal {
                *query = q;
            }
            Task::none()
        }

        Message::ExecutePaletteCommand(id) => {
            app.modal = None;
            let pane = app.active_pane;
            match id.as_str() {
                "split" => update(app, Message::ToggleSplitPane),
                "new_tab" => update(app, Message::NewTab(pane)),
                "new_folder" => update(app, Message::OpenNewFolderDialog),
                "new_file" => update(app, Message::OpenNewFileDialog),
                "toggle_hidden" => update(app, Message::ToggleHidden),
                "toggle_preview" => update(app, Message::TogglePreviewDrawer),
                "quick_look" => update(app, Message::OpenQuickLook),
                "toggle_terminal" => update(app, Message::ToggleEmbeddedTerminal),
                "ext_terminal" => update(app, Message::OpenExternalTerminal),
                "view_grid" => update(app, Message::SetViewMode(pane, ViewMode::Grid)),
                "view_compact" => update(app, Message::SetViewMode(pane, ViewMode::Compact)),
                "view_list" => update(app, Message::SetViewMode(pane, ViewMode::List)),
                "search" => update(app, Message::ToggleSearchBar(pane)),
                "connect" => update(app, Message::OpenConnectDialog),
                "cycle_theme" => update(app, Message::CycleTheme),
                "bookmark" => update(app, Message::AddCurrentBookmark),
                "undo" => update(app, Message::Undo),
                "jobs" => update(app, Message::ToggleJobsDrawer),
                "compress_zip" => update(app, Message::CompressSelectedZip),
                "compress_tar" => update(app, Message::CompressSelectedTarZst),
                "trash_view" => update(app, Message::Navigate(pane, VfsUri::trash_root())),
                _ => Task::none(),
            }
        }

        Message::CycleTheme => {
            let themes = builtin_themes();
            let pos = themes
                .iter()
                .position(|t| t.name.eq_ignore_ascii_case(&app.theme.name))
                .unwrap_or(0);
            let next = &themes[(pos + 1) % themes.len()];
            update(app, Message::SetTheme(next.name.clone()))
        }

        Message::SetTheme(name) => {
            app.theme = load_theme(&name);
            app.config.general.theme = name;
            app.persist_config();
            Task::none()
        }

        Message::ReloadConfig => {
            // Skip self-triggered reload events immediately after persist_config().
            if app
                .last_config_save
                .is_some_and(|t| t.elapsed() < Duration::from_millis(800))
            {
                return Task::none();
            }
            app.config = AppConfig::load_or_default(app.config_path.as_deref());
            app.actions_config = ActionsConfig::load_or_default(None);
            app.theme = load_theme(&app.config.general.theme);
            app.icon_size = app.config.view.icon_size;
            Task::none()
        }

        Message::ExternalWatchTriggered(dir) => {
            tracing::debug!(dir = %dir.display(), "external watch triggered");
            let mut tasks = Vec::new();
            if app.left_pane.tab().current_uri().to_local_path().as_deref() == Some(dir.as_path()) {
                let uri = app.left_pane.tab().current_uri().clone();
                tasks.push(spawn_load_dir(app, PaneId::Left, uri));
            }
            if let Some(ref right) = app.right_pane
                && right.tab().current_uri().to_local_path().as_deref() == Some(dir.as_path())
            {
                let uri = right.tab().current_uri().clone();
                tasks.push(spawn_load_dir(app, PaneId::Right, uri));
            }
            Task::batch(tasks)
        }

        Message::IcedEvent(ev, status) => handle_iced_event(app, ev, status),
    }
}

fn handle_iced_event(
    app: &mut FerrumApp,
    ev: iced::Event,
    status: iced::event::Status,
) -> Task<Message> {
    match ev {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            app.cursor_pos = position;
            return Task::none();
        }
        iced::Event::Window(win_ev) => {
            match win_ev {
                iced::window::Event::Resized(size) => {
                    app.window_size = size;
                }
                iced::window::Event::Unfocused | iced::window::Event::Focused => {
                    app.modifiers = iced::keyboard::Modifiers::empty();
                    if matches!(win_ev, iced::window::Event::Unfocused) && app.file_drag.is_some() {
                        crate::subscriptions::set_file_drag_active(false);
                        app.file_drag = None;
                    }
                }
                iced::window::Event::FileHovered(path) => {
                    if !app.external_hover_files.contains(&path) {
                        app.external_hover_files.push(path);
                    }
                }
                iced::window::Event::FilesHoveredLeft => {
                    app.external_hover_files.clear();
                }
                iced::window::Event::FileDropped(path) => {
                    app.external_hover_files.clear();
                    let dest_dir = app.active_pane_state().tab().current_uri().clone();
                    let src = VfsUri::from_local_path(&path);
                    if src.parent().as_ref() != Some(&dest_dir) && src != dest_dir {
                        return submit_job(
                            app,
                            JobRequest::Copy {
                                sources: vec![src],
                                dest_dir,
                            },
                        );
                    }
                }
                _ => {}
            }
            return Task::none();
        }
        _ => {}
    }

    let iced::Event::Keyboard(key_ev) = ev else {
        return Task::none();
    };
    match key_ev {
        KeyEvent::ModifiersChanged(mods) => {
            app.modifiers = mods;
            Task::none()
        }
        KeyEvent::KeyReleased { modifiers, .. } => {
            app.modifiers = modifiers;
            Task::none()
        }
        KeyEvent::KeyPressed { key, modifiers, .. } => {
            app.modifiers = modifiers;
            let key_str = match &key {
                Key::Character(c) => c.to_lowercase(),
                Key::Named(Named::Space) => "space".to_string(),
                Key::Named(Named::Escape) => "escape".to_string(),
                Key::Named(Named::Delete) => "delete".to_string(),
                Key::Named(Named::Backspace) => "backspace".to_string(),
                Key::Named(Named::Enter) => "enter".to_string(),
                Key::Named(Named::F2) => "f2".to_string(),
                Key::Named(Named::F4) => "f4".to_string(),
                Key::Named(Named::F5) => "f5".to_string(),
                Key::Named(Named::ArrowUp) => "up".to_string(),
                Key::Named(Named::ArrowDown) => "down".to_string(),
                _ => return Task::none(),
            };

            if key_str == "escape" {
                if app.file_drag.is_some() {
                    crate::subscriptions::set_file_drag_active(false);
                    app.file_drag = None;
                    return Task::none();
                }
                if app.modal.is_some() {
                    app.modal = None;
                    return Task::none();
                }
                if app.active_pane_state().path_edit_mode {
                    return update(app, Message::CancelEditPath(app.active_pane));
                }
                if app.active_pane_state().search_bar_open {
                    return update(app, Message::ToggleSearchBar(app.active_pane));
                }
                if !app.cut_uris.is_empty() {
                    app.cut_uris.clear();
                    app.clipboard.clear_local();
                }
                return Task::none();
            }

            let ctrl = modifiers.control();
            let shift = modifiers.shift();
            let alt = modifiers.alt();
            if status == iced::event::Status::Captured && !ctrl && !alt {
                return Task::none();
            }
            if app.modal.is_some() && !ctrl && !alt {
                return Task::none();
            }
            if (app.active_pane_state().path_edit_mode || app.active_pane_state().search_bar_open)
                && !ctrl
                && !alt
            {
                return Task::none();
            }

            let kb = app.config.keybindings.clone();
            let pane = app.active_pane;
            let matches = |spec: &str| {
                KeyChord::parse(spec).is_some_and(|ch| ch.matches(&key_str, ctrl, shift, alt))
            };

            if matches(&kb.command_palette) {
                return update(app, Message::OpenCommandPalette);
            }
            if matches(&kb.split_pane) {
                return update(app, Message::ToggleSplitPane);
            }
            if matches(&kb.toggle_terminal) {
                return update(app, Message::ToggleEmbeddedTerminal);
            }
            if matches(&kb.focus_path_bar) {
                return update(app, Message::BeginEditPath(pane));
            }
            if matches(&kb.global_search) {
                return update(app, Message::ToggleSearchBar(pane));
            }
            if matches(&kb.new_tab) {
                return update(app, Message::NewTab(pane));
            }
            if matches(&kb.close_tab) {
                let idx = app.pane(pane).active_tab;
                return update(app, Message::CloseTab(pane, idx));
            }
            if matches(&kb.toggle_hidden) {
                return update(app, Message::ToggleHidden);
            }
            if matches(&kb.new_folder) {
                return update(app, Message::OpenNewFolderDialog);
            }
            if matches(&kb.undo) {
                return update(app, Message::Undo);
            }
            if matches(&kb.redo) {
                return update(app, Message::Redo);
            }
            if matches(&kb.copy) {
                return update(app, Message::CopySelected);
            }
            if matches(&kb.cut) {
                return update(app, Message::CutSelected);
            }
            if matches(&kb.paste) {
                return update(app, Message::PasteIntoActive);
            }
            if matches(&kb.rename) {
                return update(app, Message::OpenRenameDialog);
            }
            if matches(&kb.trash) {
                return update(app, Message::TrashSelected);
            }
            if matches(&kb.quick_preview) && !app.show_terminal {
                return update(app, Message::OpenQuickLook);
            }
            if ctrl && !alt && (key_str == "+" || key_str == "=") {
                return update(app, Message::ZoomIconsIn);
            }
            if ctrl && !alt && key_str == "-" {
                return update(app, Message::ZoomIconsOut);
            }
            if ctrl && !alt && key_str == "0" {
                return update(app, Message::SetIconSize(IconSize::Medium));
            }
            if ctrl && !alt && !shift && key_str == "a" && !app.show_terminal {
                let uris = app.pane(pane).tab().visible_uris();
                app.pane_mut(pane).tab_mut().selection.select_all(&uris);
                return Task::none();
            }
            if key_str == "f5" {
                return update(app, Message::Refresh(pane));
            }
            if key_str == "backspace" && !ctrl && !alt && !app.show_terminal {
                return update(app, Message::GoUp(pane));
            }
            if matches(&kb.filter_current) && !app.show_terminal {
                return update(app, Message::ToggleSearchBar(pane));
            }
            if !app.show_terminal && (key_str == "up" || key_str == "down") {
                let count = app.pane(pane).tab().visible_indices.len();
                if count > 0 {
                    let cur = app.pane(pane).tab().selection.cursor().unwrap_or(0);
                    let next = if key_str == "down" {
                        (cur + 1).min(count - 1)
                    } else {
                        cur.saturating_sub(1)
                    };
                    return update(app, Message::SelectEntry(pane, next));
                }
            }
            if key_str == "enter"
                && !app.show_terminal
                && let Some(idx) = app.pane(pane).tab().selection.cursor()
            {
                return update(app, Message::ActivateEntry(pane, idx));
            }

            Task::none()
        }
    }
}

fn split_pane_and_filter(
    app: &mut FerrumApp,
    pane: PaneId,
) -> (&mut PaneState, &mut ferrum_search::LiveFilter) {
    let pane_ref = match pane {
        PaneId::Left => &mut app.left_pane,
        PaneId::Right => app.right_pane.as_mut().unwrap_or(&mut app.left_pane),
    };
    (pane_ref, &mut app.live_filter)
}

fn spawn_load_dir(app: &mut FerrumApp, pane: PaneId, uri: VfsUri) -> Task<Message> {
    if let Some(prev) = app.load_cancel.remove(&pane) {
        prev.cancel();
    }
    let cancel = CancellationToken::new();
    app.load_cancel.insert(pane, cancel.clone());

    let load_gen = app.next_load_gen;
    app.next_load_gen = app.next_load_gen.wrapping_add(1);
    app.load_gen.insert(pane, load_gen);

    let tab_id = app.pane(pane).tab().id;
    app.pane_mut(pane).tab_mut().loading = true;
    app.pane_mut(pane).tab_mut().error = None;

    let router = app.router.clone();
    let uri_clone = uri.clone();
    Task::perform(
        async move {
            match router.list_dir_vec(&uri_clone, cancel).await {
                Ok(entries) => DirLoadOutcome::Loaded(entries),
                Err(FerrumError::Cancelled) => DirLoadOutcome::Cancelled,
                Err(e) => DirLoadOutcome::Error(e.to_string()),
            }
        },
        move |outcome| Message::DirLoaded {
            pane,
            tab_id,
            load_gen,
            uri,
            outcome,
        },
    )
}

fn spawn_visible_thumbnails(app: &mut FerrumApp, pane: PaneId) -> Task<Message> {
    let max_bytes = app.config.thumbnails.max_file_size_mb * 1024 * 1024;
    let allow_video = app.config.thumbnails.video_thumbnails;
    let allow_pdf = app.config.thumbnails.pdf_thumbnails;
    let cols = app.grid_columns();
    let card_h = app.icon_size.card_height() + 10.0;
    let list_row_h = app.icon_size.list_row_height();
    let compact_row_h = app.icon_size.compact_row_height() + 2.0;
    let compact_cols = app.compact_columns();
    let thumb_size = match app.icon_size {
        IconSize::Small | IconSize::Medium => ThumbnailSize::Normal,
        IconSize::Large | IconSize::ExtraLarge => ThumbnailSize::Large,
    };

    let candidates: Vec<FileEntry> = {
        let tab = app.pane(pane).tab();
        let len = tab.visible_indices.len();
        let (raw_start, raw_end) = match tab.view_mode {
            ViewMode::List => {
                let first = (tab.scroll_offset_y / list_row_h).floor().max(0.0) as usize;
                let count = ((tab.viewport_height / list_row_h).ceil() as usize) + 12;
                (first.saturating_sub(4), first.saturating_add(count))
            }
            ViewMode::Compact => {
                let first_row = (tab.scroll_offset_y / compact_row_h).floor().max(0.0) as usize;
                let vis_rows = ((tab.viewport_height / compact_row_h).ceil() as usize) + 6;
                let start = first_row.saturating_sub(2).saturating_mul(compact_cols);
                let end = first_row
                    .saturating_add(vis_rows)
                    .saturating_mul(compact_cols);
                (start, end)
            }
            ViewMode::Grid => {
                let first_row = (tab.scroll_offset_y / card_h).floor().max(0.0) as usize;
                let vis_rows = ((tab.viewport_height / card_h).ceil() as usize) + 4;
                let start = first_row.saturating_sub(1).saturating_mul(cols);
                let end = first_row.saturating_add(vis_rows).saturating_mul(cols);
                (start, end)
            }
        };
        let start = raw_start.min(len);
        let end = raw_end.clamp(start, len);

        tab.visible_indices
            .get(start..end)
            .unwrap_or(&[])
            .iter()
            .filter_map(|&i| tab.entries.get(i).cloned())
            .filter(|e| {
                e.uri.to_local_path().is_some()
                    && (e.is_image() || (allow_pdf && e.is_pdf()) || (allow_video && e.is_video()))
            })
            .collect()
    };

    let mut tasks = Vec::new();
    for entry in candidates {
        if app.thumb_handles.contains_key(&entry.uri) || app.thumb_in_flight.contains(&entry.uri) {
            continue;
        }
        app.thumb_in_flight.insert(entry.uri.clone());
        let svc = app.thumbnails.clone();
        let req = ThumbnailRequest {
            uri: entry.uri.clone(),
            mime_type: entry.mime_type.clone(),
            size: thumb_size,
            max_file_size_bytes: max_bytes,
            allow_video,
            allow_pdf,
        };
        let uri = entry.uri;
        tasks.push(Task::perform(
            async move {
                svc.get_or_generate(req, CancellationToken::new())
                    .await
                    .ok()
            },
            move |frame_opt| match frame_opt {
                Some(frame) => Message::ThumbnailReady(uri, frame),
                None => Message::Noop,
            },
        ));
    }
    Task::batch(tasks)
}

fn spawn_preview_drawer_for_selection(app: &mut FerrumApp) -> Task<Message> {
    let entry = app
        .active_pane_state()
        .tab()
        .selected_entries()
        .first()
        .cloned()
        .cloned();
    let Some(entry) = entry else {
        app.preview_drawer = None;
        return Task::none();
    };
    let uri = entry.uri.clone();
    app.preview_drawer = Some(PreviewDrawerState {
        uri: uri.clone(),
        entry: entry.clone(),
        content: None,
        loading: true,
        pdf_page: 0,
    });
    Task::perform(
        async move {
            load_quick_preview(entry, 0)
                .await
                .map_err(|e| e.to_string())
        },
        move |result| Message::PreviewLoaded {
            uri,
            pdf_page: 0,
            result,
        },
    )
}

fn submit_job(app: &FerrumApp, req: JobRequest) -> Task<Message> {
    let mgr = app.job_manager.clone();
    Task::perform(async move { mgr.submit(req).await }, |_| Message::Noop)
}

fn refresh_all_panes(app: &mut FerrumApp) -> Task<Message> {
    let left_uri = app.left_pane.tab().current_uri().clone();
    let mut tasks = vec![spawn_load_dir(app, PaneId::Left, left_uri)];
    if let Some(ref right) = app.right_pane {
        let right_uri = right.tab().current_uri().clone();
        tasks.push(spawn_load_dir(app, PaneId::Right, right_uri));
    }
    Task::batch(tasks)
}

fn compress_selected(app: &mut FerrumApp, tar_zst: bool) -> Task<Message> {
    let sources: Vec<PathBuf> = app
        .active_pane_state()
        .tab()
        .selected_entries()
        .into_iter()
        .filter_map(|e| e.uri.to_local_path())
        .collect();
    if sources.is_empty() {
        return Task::none();
    }
    let Some(cwd) = app.active_pane_state().tab().current_uri().to_local_path() else {
        app.set_toast("La compresión requiere archivos locales", true);
        return Task::none();
    };
    let base = sources
        .first()
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "archivo".to_string());
    let ext = if tar_zst { "tar.zst" } else { "zip" };
    let out = unique_local_archive_path(&cwd, &base, ext);

    let req = if tar_zst {
        JobRequest::CompressTarZst {
            sources,
            output: out,
        }
    } else {
        JobRequest::CompressZip {
            sources,
            output: out,
        }
    };
    submit_job(app, req)
}

fn unique_local_archive_path(dir: &std::path::Path, base: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{base}.{ext}"));
    if !first.exists() {
        return first;
    }
    for i in 1..10_000 {
        let candidate = dir.join(format!("{base} ({i}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

fn launch_external_drag(app: &mut FerrumApp, uris: Vec<VfsUri>) {
    let op = if app.modifiers.shift() {
        ClipboardOp::Cut
    } else {
        ClipboardOp::Copy
    };
    if op == ClipboardOp::Cut {
        app.cut_uris = uris.iter().cloned().collect();
    } else {
        app.cut_uris.clear();
    }
    let _ = app.clipboard.set_files(op, uris.clone());

    let local_paths: Vec<PathBuf> = uris
        .iter()
        .filter_map(VfsUri::to_local_path)
        .filter(|p| p.exists())
        .collect();
    if local_paths.is_empty() {
        app.set_toast("Copiado al portapapeles (Ctrl+V en otra app)", false);
        return;
    }

    match ferrum_sys::spawn_external_drag_helper(&local_paths) {
        Ok(()) => app.set_toast("Arrastra desde el chip flotante o pega con Ctrl+V", false),
        Err(_) => app.set_toast(
            "Copiado al portapapeles (pega con Ctrl+V en otra app)",
            false,
        ),
    }
}
