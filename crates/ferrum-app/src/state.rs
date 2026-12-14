use ferrum_config::{ActionsConfig, AppConfig, IconSize, ThemeConfig, ViewMode, load_theme};
use ferrum_core::{FileEntry, NavHistory, Selection, SortSpec, VfsRouter, VfsUri, sort_entries};
use ferrum_jobs::{ConflictInfo, JobManager, JobSnapshot, UndoStack};
use ferrum_preview::{PreviewContent, ThumbnailService};
use ferrum_search::{LiveFilter, SearchHit};
use ferrum_sys::{DesktopApp, FileClipboard, StorageDevice};
use ferrum_vfs_archive::ArchiveVfs;
use ferrum_vfs_local::{LocalVfs, TrashVfs};
use ferrum_vfs_net::{CredentialStore, SftpVfs, SmbVfs};
use iced::{Point, Size};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaneId {
    Left,
    Right,
}

#[derive(Debug, Clone)]
pub struct TabState {
    pub id: u64,
    pub history: NavHistory,
    pub entries: Vec<FileEntry>,
    pub visible_indices: Vec<usize>,
    pub selection: Selection,
    pub sort: SortSpec,
    pub view_mode: ViewMode,
    pub filter_query: String,
    pub scroll_offset_y: f32,
    pub viewport_height: f32,
    pub loading: bool,
    pub error: Option<String>,
}

impl TabState {
    pub fn new(id: u64, initial_uri: VfsUri, sort: SortSpec, view_mode: ViewMode) -> Self {
        Self {
            id,
            history: NavHistory::new(initial_uri),
            entries: Vec::new(),
            visible_indices: Vec::new(),
            selection: Selection::new(),
            sort,
            view_mode,
            filter_query: String::new(),
            scroll_offset_y: 0.0,
            viewport_height: 600.0,
            loading: true,
            error: None,
        }
    }

    pub fn current_uri(&self) -> &VfsUri {
        self.history.current()
    }

    pub fn title(&self) -> String {
        let uri = self.current_uri();
        if let Some(name) = uri.file_name() {
            name.to_string()
        } else {
            uri.display_string()
        }
    }

    pub fn recompute_visible(&mut self, show_hidden: bool, filter: &mut LiveFilter) {
        sort_entries(&mut self.entries, self.sort);

        let base_indices: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| show_hidden || !e.is_hidden)
            .map(|(i, _)| i)
            .collect();

        if self.filter_query.trim().is_empty() {
            self.visible_indices = base_indices;
        } else {
            let subset: Vec<FileEntry> = base_indices
                .iter()
                .map(|&i| self.entries[i].clone())
                .collect();
            let matches = filter.filter(&subset, &self.filter_query);
            self.visible_indices = matches.into_iter().map(|m| base_indices[m.index]).collect();
        }

        let existing: HashSet<VfsUri> = self
            .visible_indices
            .iter()
            .map(|&i| self.entries[i].uri.clone())
            .collect();
        self.selection.retain_existing(&existing);
    }

    pub fn visible_uris(&self) -> Vec<VfsUri> {
        self.visible_indices
            .iter()
            .map(|&i| self.entries[i].uri.clone())
            .collect()
    }

    pub fn selected_entries(&self) -> Vec<&FileEntry> {
        self.visible_indices
            .iter()
            .map(|&i| &self.entries[i])
            .filter(|e| self.selection.contains(&e.uri))
            .collect()
    }

    pub fn counts_summary(&self) -> (usize, usize, u64) {
        let mut dirs = 0usize;
        let mut files = 0usize;
        let mut bytes = 0u64;
        for &i in &self.visible_indices {
            let e = &self.entries[i];
            if e.is_traversable_dir() {
                dirs += 1;
            } else {
                files += 1;
                bytes = bytes.saturating_add(e.size);
            }
        }
        (dirs, files, bytes)
    }
}

#[derive(Debug, Clone)]
pub struct PaneState {
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
    pub path_edit_mode: bool,
    pub path_input: String,
    pub search_bar_open: bool,
    pub recursive_search: bool,
    pub search_query: String,
    pub search_results: Vec<SearchHit>,
    pub searching: bool,
}

impl PaneState {
    pub fn new(initial_tab: TabState) -> Self {
        let path_input = initial_tab.current_uri().display_string();
        Self {
            tabs: vec![initial_tab],
            active_tab: 0,
            path_edit_mode: false,
            path_input,
            search_bar_open: false,
            recursive_search: false,
            search_query: String::new(),
            search_results: Vec::new(),
            searching: false,
        }
    }

    pub fn tab(&self) -> &TabState {
        &self.tabs[self.active_tab]
    }

    pub fn tab_mut(&mut self) -> &mut TabState {
        &mut self.tabs[self.active_tab]
    }
}

#[derive(Debug, Clone)]
pub enum OverlayModal {
    /// Popover anchored below the `⊞ ▾` view button in the top bar.
    ViewMenu,
    /// Popover anchored below the `☰` button in the top-right corner.
    HamburgerMenu,
    /// Context menu anchored directly at the cursor position where right-click occurred.
    ContextMenu {
        pane: PaneId,
        entry: Option<FileEntry>,
        pos: Point,
    },
    CommandPalette {
        query: String,
    },
    QuickLook {
        entry: FileEntry,
        content: Option<PreviewContent>,
        loading: bool,
        pdf_page: usize,
    },
    NewFolder {
        name: String,
    },
    NewFile {
        name: String,
    },
    Rename {
        from: VfsUri,
        new_name: String,
    },
    ConfirmDelete {
        targets: Vec<VfsUri>,
    },
    Conflict(ConflictInfo),
    ConnectServer {
        scheme: String,
        host: String,
        port: String,
        username: String,
        password: String,
        path: String,
    },
    OpenWith {
        target: PathBuf,
        apps: Vec<DesktopApp>,
    },
    Properties {
        entry: FileEntry,
    },
}

impl OverlayModal {
    /// Anchored menus use a clear click-catcher backdrop instead of dimming the entire screen.
    pub fn is_anchored_popover(&self) -> bool {
        matches!(
            self,
            Self::ViewMenu | Self::HamburgerMenu | Self::ContextMenu { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropTarget {
    pub dest_uri: VfsUri,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct FileDragState {
    pub source_pane: PaneId,
    pub uris: Vec<VfsUri>,
    pub label: String,
    pub hover_target: Option<DropTarget>,
    pub cursor: Point,
}

#[derive(Debug, Clone)]
pub struct PreviewDrawerState {
    pub uri: VfsUri,
    pub entry: FileEntry,
    pub content: Option<PreviewContent>,
    pub loading: bool,
    pub pdf_page: usize,
}

pub struct FerrumApp {
    pub config: AppConfig,
    pub config_path: Option<PathBuf>,
    pub actions_config: ActionsConfig,
    pub theme: ThemeConfig,
    pub router: Arc<VfsRouter>,
    pub trash_vfs: Arc<TrashVfs>,
    pub credentials: Arc<CredentialStore>,
    pub job_manager: Arc<JobManager>,
    pub undo_stack: UndoStack,
    pub clipboard: FileClipboard,
    pub thumbnails: Arc<ThumbnailService>,
    pub live_filter: LiveFilter,

    pub left_pane: PaneState,
    pub right_pane: Option<PaneState>,
    pub active_pane: PaneId,
    pub next_tab_id: u64,
    pub show_hidden: bool,
    pub show_sidebar: bool,
    pub icon_size: IconSize,
    pub show_preview_drawer: bool,
    pub preview_drawer: Option<PreviewDrawerState>,
    pub show_jobs_drawer: bool,
    pub show_terminal: bool,
    pub terminal: Option<iced_term::Terminal>,

    pub devices: Vec<StorageDevice>,
    pub active_jobs: Vec<JobSnapshot>,
    pub cut_uris: HashSet<VfsUri>,
    pub thumb_handles: HashMap<VfsUri, iced::widget::image::Handle>,
    pub thumb_in_flight: HashSet<VfsUri>,
    pub modal: Option<OverlayModal>,
    pub toast: Option<(String, bool)>,
    pub modifiers: iced::keyboard::Modifiers,
    pub cursor_pos: Point,
    pub window_size: Size,
    pub last_click: Option<(PaneId, VfsUri, Instant)>,
    pub pending_single_select: Option<(PaneId, VfsUri, usize)>,
    pub marquee_base: Option<HashSet<VfsUri>>,
    pub file_drag: Option<FileDragState>,
    pub external_hover_files: Vec<PathBuf>,

    pub load_cancel: HashMap<PaneId, CancellationToken>,
    pub load_gen: HashMap<PaneId, u64>,
    pub next_load_gen: u64,
    pub last_config_save: Option<Instant>,
    pub search_cancel: Option<CancellationToken>,
}

impl FerrumApp {
    pub fn build_initial(
        start_path: Option<String>,
        config_path: Option<PathBuf>,
        theme_override: Option<String>,
    ) -> (Self, VfsUri) {
        let mut config = AppConfig::load_or_default(config_path.as_deref());
        if let Some(t) = theme_override {
            config.general.theme = t;
        }
        let actions_config = ActionsConfig::load_or_default(None);
        let theme = load_theme(&config.general.theme);

        let credentials = Arc::new(CredentialStore::new());
        let trash_vfs = Arc::new(TrashVfs::new());

        let mut router = VfsRouter::new();
        router.register(Arc::new(LocalVfs::new()));
        router.register(trash_vfs.clone());
        router.register(Arc::new(ArchiveVfs::default()));
        router.register(Arc::new(SftpVfs::new(credentials.clone())));
        router.register(Arc::new(SmbVfs::new(credentials.clone())));
        let router = Arc::new(router);
        let job_manager = Arc::new(JobManager::new(router.clone()));

        let initial_uri = start_path
            .as_deref()
            .and_then(resolve_start_arg)
            .or_else(|| VfsUri::parse(&config.general.startup_path).ok())
            .unwrap_or_else(|| {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
                VfsUri::from_local_path(home)
            });

        let sort = SortSpec {
            field: config.view.default_sort_field,
            order: config.view.default_sort_order,
            folders_first: config.view.folders_first,
            natural_sort: config.view.natural_sort,
        };

        let left_tab = TabState::new(1, initial_uri.clone(), sort, config.view.default_mode);
        let show_hidden = config.general.show_hidden;
        let show_sidebar = config.view.show_sidebar;
        let icon_size = config.view.icon_size;
        let show_preview_drawer = config.view.show_preview_pane;

        let app = Self {
            config,
            config_path,
            actions_config,
            theme,
            router,
            trash_vfs,
            credentials,
            job_manager,
            undo_stack: UndoStack::new(),
            clipboard: FileClipboard::new(),
            thumbnails: Arc::new(ThumbnailService::default()),
            live_filter: LiveFilter::new(),
            left_pane: PaneState::new(left_tab),
            right_pane: None,
            active_pane: PaneId::Left,
            next_tab_id: 2,
            show_hidden,
            show_sidebar,
            icon_size,
            show_preview_drawer,
            preview_drawer: None,
            show_jobs_drawer: false,
            show_terminal: false,
            terminal: None,
            devices: Vec::new(),
            active_jobs: Vec::new(),
            cut_uris: HashSet::new(),
            thumb_handles: HashMap::new(),
            thumb_in_flight: HashSet::new(),
            modal: None,
            toast: None,
            modifiers: iced::keyboard::Modifiers::default(),
            cursor_pos: Point::new(260.0, 140.0),
            window_size: Size::new(1180.0, 760.0),
            last_click: None,
            pending_single_select: None,
            marquee_base: None,
            file_drag: None,
            external_hover_files: Vec::new(),
            load_cancel: HashMap::new(),
            load_gen: HashMap::new(),
            next_load_gen: 1,
            last_config_save: None,
            search_cancel: None,
        };

        (app, initial_uri)
    }

    pub fn pane(&self, id: PaneId) -> &PaneState {
        match id {
            PaneId::Left => &self.left_pane,
            PaneId::Right => self.right_pane.as_ref().unwrap_or(&self.left_pane),
        }
    }

    pub fn pane_mut(&mut self, id: PaneId) -> &mut PaneState {
        match id {
            PaneId::Left => &mut self.left_pane,
            PaneId::Right => self.right_pane.as_mut().unwrap_or(&mut self.left_pane),
        }
    }

    pub fn active_pane_state(&self) -> &PaneState {
        self.pane(self.active_pane)
    }

    pub fn alloc_tab_id(&mut self) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        id
    }

    pub fn default_sort(&self) -> SortSpec {
        SortSpec {
            field: self.config.view.default_sort_field,
            order: self.config.view.default_sort_order,
            folders_first: self.config.view.folders_first,
            natural_sort: self.config.view.natural_sort,
        }
    }

    /// Compute responsive grid column count based on current window width and active sidebars.
    pub fn grid_columns(&self) -> usize {
        let mut available = self.window_size.width;
        if self.show_sidebar {
            available -= self.config.view.sidebar_width.clamp(170.0, 280.0);
        }
        if self.show_preview_drawer {
            available -= 300.0;
        }
        if self.right_pane.is_some() {
            available *= 0.5;
        }
        let card_w = self.icon_size.card_width() + 12.0;
        ((available - 28.0) / card_w).floor().clamp(2.0, 10.0) as usize
    }

    pub fn compact_columns(&self) -> usize {
        let mut available = self.window_size.width;
        if self.show_sidebar {
            available -= self.config.view.sidebar_width.clamp(170.0, 280.0);
        }
        if self.show_preview_drawer {
            available -= 300.0;
        }
        if self.right_pane.is_some() {
            available *= 0.5;
        }
        let col_w = self.icon_size.compact_col_width();
        ((available - 24.0) / col_w).floor().clamp(1.0, 6.0) as usize
    }

    pub fn is_drop_target(&self, uri: &VfsUri) -> bool {
        self.file_drag
            .as_ref()
            .and_then(|d| d.hover_target.as_ref())
            .is_some_and(|t| &t.dest_uri == uri)
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), is_error));
    }

    pub fn persist_config(&mut self) {
        let path = self
            .config_path
            .clone()
            .unwrap_or_else(AppConfig::default_config_file);
        self.last_config_save = Some(Instant::now());
        if let Err(err) = self.config.save_to(&path) {
            tracing::warn!(path = %path.display(), %err, "failed to save config.toml");
        }
    }
}

/// Resolve a CLI argument (raw path, relative path, `~`, or `%U` URI such as `file:///...`).
fn resolve_start_arg(raw: &str) -> Option<VfsUri> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let uri = if trimmed.contains("://")
        || trimmed == "~"
        || trimmed.starts_with("~/")
        || trimmed.starts_with('/')
    {
        VfsUri::parse(trimmed).ok()?
    } else {
        let base = std::env::current_dir().ok()?;
        let joined = base.join(trimmed);
        let resolved = std::fs::canonicalize(&joined).unwrap_or(joined);
        VfsUri::from_local_path(resolved)
    };
    if let Some(local) = uri.to_local_path()
        && local.is_file()
        && let Some(parent) = uri.parent()
    {
        return Some(parent);
    }
    Some(uri)
}
