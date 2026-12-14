use crate::state::{DropTarget, PaneId};
use ferrum_config::{IconSize, ViewMode};
use ferrum_core::{FileEntry, SortField, VfsUri};
use ferrum_jobs::{ConflictDecision, JobEvent, JobId};
use ferrum_preview::{PreviewContent, RgbaFrame};
use ferrum_search::SearchHit;
use ferrum_sys::{DesktopApp, FileManagerCommand, StorageDevice};
use iced::Point;
use iced::widget::scrollable;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum DirLoadOutcome {
    Loaded(Vec<FileEntry>),
    Cancelled,
    Error(String),
}

#[derive(Debug, Clone)]
pub enum Message {
    // Navigation & Tabs
    FocusPane(PaneId),
    Navigate(PaneId, VfsUri),
    GoBack(PaneId),
    GoForward(PaneId),
    GoUp(PaneId),
    Refresh(PaneId),
    DirLoaded {
        pane: PaneId,
        tab_id: u64,
        load_gen: u64,
        uri: VfsUri,
        outcome: DirLoadOutcome,
    },
    NewTab(PaneId),
    SelectTab(PaneId, usize),
    CloseTab(PaneId, usize),
    ToggleSplitPane,

    // Path bar, Inline Search & Filter
    BeginEditPath(PaneId),
    PathInputChanged(PaneId, String),
    SubmitPath(PaneId),
    CancelEditPath(PaneId),
    ToggleSearchBar(PaneId),
    FilterChanged(PaneId, String),
    ToggleRecursiveSearch(PaneId),
    SearchInputChanged(PaneId, String),
    SubmitSearch(PaneId),
    SearchResultsReady(PaneId, Vec<SearchHit>),

    // View, Icon Size, Sorting & Selection
    ToggleViewMenu,
    ToggleHamburgerMenu,
    SetViewMode(PaneId, ViewMode),
    SetIconSize(IconSize),
    ZoomIconsIn,
    ZoomIconsOut,
    ToggleSort(PaneId, SortField),
    ToggleHidden,
    Scrolled(PaneId, scrollable::Viewport),
    ClickEntry(PaneId, VfsUri, usize),
    PressEntry(PaneId, VfsUri, usize),
    ReleaseEntry(PaneId, VfsUri, usize),
    SelectEntry(PaneId, usize),
    ActivateEntry(PaneId, usize),
    ClearSelection(PaneId),
    MarqueeStart(PaneId),
    MarqueeUpdate(PaneId, Vec<VfsUri>, Option<usize>),
    MarqueeEnd(PaneId),
    StartFileDrag(PaneId, VfsUri),
    FileDragMoved(Point),
    SetDropTarget(Option<DropTarget>),
    ClearDropTargetIf(VfsUri),
    FinishFileDrag,
    CancelFileDrag,
    FileDragLeftWindow,
    LaunchExternalDrag,
    OpenContextMenu(PaneId, Option<FileEntry>),
    OpenContextMenuByIndex(PaneId, Option<usize>),
    CloseModal,

    // File operations & Clipboard & Undo
    CopySelected,
    CutSelected,
    PasteIntoActive,
    TrashSelected,
    RequestPermanentDelete,
    ConfirmDeleteExecute,
    OpenNewFolderDialog,
    OpenNewFileDialog,
    OpenRenameDialog,
    ModalTextChanged(String),
    SubmitNewFolder,
    SubmitNewFile,
    SubmitRename,
    Undo,
    Redo,
    RestoreTrashItem(String),
    EmptyTrash,

    // Archives
    ExtractArchiveHere(PathBuf),
    CompressSelectedZip,
    CompressSelectedTarZst,
    ArchiveOpDone(std::result::Result<String, String>),

    // Jobs & Conflicts
    JobEventReceived(JobEvent),
    ToggleJobsDrawer,
    TogglePauseJob(JobId, bool),
    CancelJob(JobId),
    ResolveConflict(JobId, ConflictDecision),
    ClearFinishedJobs,

    // Thumbnails & Quick Look & Preview Drawer
    ThumbnailReady(VfsUri, RgbaFrame),
    TogglePreviewDrawer,
    OpenQuickLook,
    QuickLookPage(usize),
    PreviewLoaded {
        uri: VfsUri,
        pdf_page: usize,
        result: std::result::Result<PreviewContent, String>,
    },

    // Sidebar: Bookmarks, Devices (UDisks2), Network
    AddCurrentBookmark,
    RemoveBookmark(usize),
    DevicesLoaded(Vec<StorageDevice>),
    RefreshDevices,
    MountDevice(String),
    UnmountDevice(String),
    EjectDevice(StorageDevice),
    DeviceActionDone(std::result::Result<String, String>),
    OpenConnectDialog,
    ConnectSchemeChanged(String),
    ConnectHostChanged(String),
    ConnectPortChanged(String),
    ConnectUserChanged(String),
    ConnectPassChanged(String),
    ConnectPathChanged(String),
    SubmitConnectServer,
    RemoveNetworkBookmark(usize),

    // System integration: Open With, Custom Actions, Terminal, D-Bus
    OpenWithDialog(PathBuf, String),
    LaunchWithApp(DesktopApp, PathBuf),
    RunCustomAction(usize),
    OpenExternalTerminal,
    ToggleEmbeddedTerminal,
    TerminalEvent(iced_term::Event),
    OpenProperties(FileEntry),
    DbusCommand(FileManagerCommand),

    // Command Palette, Themes, Config Hot-Reload, Events
    OpenCommandPalette,
    CommandPaletteQuery(String),
    ExecutePaletteCommand(String),
    CycleTheme,
    SetTheme(String),
    ReloadConfig,
    ExternalWatchTriggered(PathBuf),
    IcedEvent(iced::Event, iced::event::Status),
    DismissToast,
    Noop,
}
