pub mod file_list;
pub mod icons;
pub mod overlays;
pub mod preview_pane;
pub mod settings;
pub mod sidebar;
pub mod status_bar;
pub mod text_input;
pub mod theme;
pub mod titlebar;
pub mod toolbar;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use compact_str::CompactString;

use oxidir::fs::{
    ArchiveEvent, AttributeUpdate, BatchRenameSpec, BatchRenameTarget, BatchRowStatus,
    DefaultFmStatus, DirCache, DuplicateEvent, DuplicateStage, FileEntry, FileOpEvent,
    FileOpRequest, FilterSortSpec, FolderSizeEvent, FolderSizeWorker, FolderWatcher, FsErrorKind,
    IconCategory, LaunchTarget, OleDragOutcome, OpsWorker, PreviewData, PreviewHandle,
    PreviewResult, PropertiesSizeEvent, QuickLookData, QuickLookHandle, QuickLookResult,
    RecycleItem, SEARCH_MAX_RESULTS, ScanEvent, ScannerHandle, SearchEvent, SearchSpec,
    SearchWorker, ShellMenuIcon, ShellMenuItem, ShellMenuOutcome, ShellMenuRequest,
    ShellMenuSession, SidebarRoots, SortColumn, SortOrder, ThumbResult, ThumbWorker, UndoEntry,
    UndoStack, UndoStepOutcome, UpdateCheckOutcome, UpdateInfo, UpdateInstallEvent, WatchEvent,
    apply_attributes_async, check_for_updates_async, compress_to_zip_async,
    compute_file_sha256_async, compute_properties_size_async, create_new_text_file,
    download_and_apply_update_async, empty_recycle_bin_async, execute_batch_rename_async,
    extract_zip_async, filter_and_sort, find_duplicates_async, format_size,
    get_default_file_manager_status, is_ctrl_down, list_recycle_bin_async, load_properties_async,
    load_sidebar_roots_async, open_in_explorer, open_item, open_portable_device,
    open_shell_menu_session_async, open_with_dialog_async, preview_batch_rename,
    restore_recycle_items_async, restore_windows_explorer_default, run_redo_step_async,
    run_undo_step_async, same_volume, set_as_default_file_manager, set_desktop_wallpaper_async,
    show_properties_dialog, show_shell_context_menu_async, start_device_change_watcher,
    start_ole_drag_out, sync_win32_menu_theme, unique_extract_subfolder, unique_zip_dest,
    validate_file_name,
};
use gpui::{
    App, ClipboardItem, Context, DragMoveEvent, Entity, FocusHandle, Focusable, IntoElement,
    KeyBinding, MouseButton, NavigationDirection, Pixels, Point, Render, RenderImage,
    ScrollHandle, ScrollStrategy, ScrollWheelEvent, Timer, UniformListScrollHandle, Window,
    actions, div, prelude::*, px, svg,
};
use image::{Frame, RgbaImage};

use crate::config::{
    AppConfig, AppFont, AppTheme, IconStyle, ViewMode, ZOOM_DEFAULT, ZOOM_MAX, ZOOM_MIN,
};
use crate::ui::icons::{category_icon_color, category_icon_path};
use crate::ui::overlays::{
    BatchRenameState, CommandPaletteState, DuplicateFinderState, PaletteCommandId, PaletteRow,
    PropertiesModalState, QuickLookState, render_batch_rename_modal,
    render_command_palette_modal, render_duplicate_finder_modal, render_properties_modal,
    render_quick_look_modal,
};
use crate::ui::text_input::ChalzInput;
use crate::ui::theme::{ThemeColors, window_background};

actions!(
    chalz_files,
    [
        ToggleSidebar,
        ToggleSplitView,
        NewTab,
        CloseTab,
        FocusPathBar,
        FocusFilter,
        TogglePreview,
        SelectAllItems,
        CopyItems,
        CopyAsPath,
        CutItems,
        PasteItems,
        NewFolder,
        ShowProperties,
        NavBack,
        NavForward,
        NavUp,
        StartRename,
        RefreshTab,
        DeleteItems,
        OpenSelected,
        ListUp,
        ListDown,
        ListLeft,
        ListRight,
        ListHome,
        ListEnd,
        ListPageUp,
        ListPageDown,
        ToggleQuickLook,
        OpenCommandPalette,
        DismissOverlay,
        UndoOp,
        RedoOp,
        ShowShellContextMenu,
        ZoomIn,
        ZoomOut,
        ZoomReset,
    ]
);

pub fn bind_app_keys(cx: &mut App) {
    let ctx = Some("ChalzFiles");
    let non_input_ctx = Some("ChalzFiles && !ChalzInput");
    cx.bind_keys([
        KeyBinding::new("ctrl-b", ToggleSidebar, ctx),
        KeyBinding::new("f3", ToggleSplitView, ctx),
        KeyBinding::new("ctrl-t", NewTab, ctx),
        KeyBinding::new("ctrl-w", CloseTab, ctx),
        KeyBinding::new("ctrl-l", FocusPathBar, ctx),
        KeyBinding::new("ctrl-f", FocusFilter, ctx),
        KeyBinding::new("ctrl-k", OpenCommandPalette, ctx),
        KeyBinding::new("ctrl-shift-p", OpenCommandPalette, ctx),
        KeyBinding::new("ctrl-p", TogglePreview, ctx),
        KeyBinding::new("ctrl-a", SelectAllItems, ctx),
        KeyBinding::new("ctrl-c", CopyItems, ctx),
        KeyBinding::new("ctrl-shift-c", CopyAsPath, ctx),
        KeyBinding::new("ctrl-x", CutItems, ctx),
        KeyBinding::new("ctrl-v", PasteItems, ctx),
        KeyBinding::new("ctrl-shift-n", NewFolder, ctx),
        KeyBinding::new("alt-enter", ShowProperties, ctx),
        KeyBinding::new("alt-left", NavBack, ctx),
        KeyBinding::new("alt-right", NavForward, ctx),
        KeyBinding::new("alt-up", NavUp, ctx),
        KeyBinding::new("backspace", NavUp, ctx),
        KeyBinding::new("f2", StartRename, ctx),
        KeyBinding::new("f5", RefreshTab, ctx),
        KeyBinding::new("delete", DeleteItems, ctx),
        KeyBinding::new("enter", OpenSelected, ctx),
        KeyBinding::new("up", ListUp, ctx),
        KeyBinding::new("down", ListDown, ctx),
        KeyBinding::new("left", ListLeft, non_input_ctx),
        KeyBinding::new("right", ListRight, non_input_ctx),
        KeyBinding::new("space", ToggleQuickLook, non_input_ctx),
        KeyBinding::new("home", ListHome, ctx),
        KeyBinding::new("end", ListEnd, ctx),
        KeyBinding::new("pageup", ListPageUp, ctx),
        KeyBinding::new("pagedown", ListPageDown, ctx),
        KeyBinding::new("escape", DismissOverlay, ctx),
        KeyBinding::new("ctrl-z", UndoOp, non_input_ctx),
        KeyBinding::new("ctrl-y", RedoOp, non_input_ctx),
        KeyBinding::new("ctrl-shift-z", RedoOp, non_input_ctx),
        KeyBinding::new("shift-f10", ShowShellContextMenu, non_input_ctx),
        KeyBinding::new("menu", ShowShellContextMenu, non_input_ctx),
        KeyBinding::new("ctrl-=", ZoomIn, ctx),
        KeyBinding::new("ctrl-+", ZoomIn, ctx),
        KeyBinding::new("ctrl-shift-=", ZoomIn, ctx),
        KeyBinding::new("ctrl--", ZoomOut, ctx),
        KeyBinding::new("ctrl-_", ZoomOut, ctx),
        KeyBinding::new("ctrl-0", ZoomReset, ctx),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaneId {
    Left,
    Right,
}

impl PaneId {
    pub fn tag(self) -> &'static str {
        match self {
            PaneId::Left => "L",
            PaneId::Right => "R",
        }
    }
}

#[derive(Clone)]
pub struct DraggedFiles {
    pub paths: Vec<PathBuf>,
    pub primary_name: String,
    pub primary_is_dir: bool,
}

pub struct DragPreviewView {
    pub count: usize,
    pub label: String,
    pub is_dir: bool,
    pub theme: ThemeColors,
    pub icon_style: IconStyle,
}

impl Render for DragPreviewView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let category = if self.is_dir {
            IconCategory::Folder
        } else {
            IconCategory::Default
        };
        let icon = category_icon_path(category);
        let icon_color = category_icon_color(category, self.icon_style, &t);
        let display = if self.count > 1 {
            format!("{} items", self.count)
        } else {
            self.label.clone()
        };

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .h(px(30.0))
            .px(px(12.0))
            .max_w(px(240.0))
            .rounded(px(999.0))
            .bg(t.surface_elevated)
            .border_1()
            .border_color(t.accent_secondary)
            .shadow(t.pill_shadow())
            .child(
                svg()
                    .path(icon)
                    .size(px(14.0))
                    .flex_shrink_0()
                    .text_color(icon_color),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(t.text_primary)
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(display),
            )
    }
}

#[derive(Debug, Clone)]
pub struct FolderSizeUiState {
    pub job_id: u64,
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
    pub complete: bool,
}

pub const ARCHIVE_OP_ID: u64 = u64::MAX - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingFocus {
    RenameInput,
    PaletteInput,
    BatchRenameFindInput,
    AppRoot,
}

#[derive(Debug, Clone)]
pub struct FileClipboard {
    pub paths: Vec<PathBuf>,
    pub is_cut: bool,
}

#[derive(Debug, Clone)]
pub struct RenameState {
    pub tab_id: u64,
    pub path: PathBuf,
    pub entry_idx: u32,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub position: Point<Pixels>,
    pub target_entry: Option<u32>,
    pub pane: PaneId,
}

#[derive(Clone)]
pub struct CustomShellMenuEntry {
    pub item: ShellMenuItem,
    pub icon_image: Option<Arc<RenderImage>>,
}

#[derive(Clone)]
pub struct CustomShellSubmenu {
    pub path: Vec<u32>,
    pub anchor_row_idx: usize,
    pub loading: bool,
    pub entries: Vec<CustomShellMenuEntry>,
    pub error: Option<String>,
    pub scroll_handle: ScrollHandle,
}

pub struct CustomShellMenuState {
    pub generation: u64,
    pub pane: PaneId,
    pub affected_dir: PathBuf,
    pub req: ShellMenuRequest,
    pub position: Point<Pixels>,
    pub loading: bool,
    pub error: Option<String>,
    pub session: Option<ShellMenuSession>,
    pub entries: Vec<CustomShellMenuEntry>,
    pub open_submenus: Vec<CustomShellSubmenu>,
    pub scroll_handle: ScrollHandle,
}

#[derive(Debug, Clone)]
pub struct ActiveOpProgress {
    pub op_id: u64,
    pub op_label: String,
    pub completed_items: u64,
    pub total_items: u64,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub current_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabLocation {
    Folder(PathBuf),
    RecycleBin,
}

#[derive(Clone)]
pub struct CachedThumb {
    pub image: Arc<RenderImage>,
    pub target_px: u32,
}

pub const THUMB_CACHE_MAX: usize = 256;

pub struct TabState {
    pub id: u64,
    pub path: PathBuf,
    pub entries_path: PathBuf,
    pub history: Vec<TabLocation>,
    pub history_idx: usize,
    pub scanner: ScannerHandle,
    pub entries: Arc<Vec<FileEntry>>,
    pub filtered_indices: Vec<u32>,
    pub selected: HashSet<u32>,
    pub anchor_vis: Option<usize>,
    pub focused_vis: Option<usize>,
    pub scan_gen: u64,
    pub scan_loading: bool,
    pub rescan_pending: bool,
    pub show_loading_ui: bool,
    pub silent_rescan: bool,
    pub scan_progress_count: usize,
    pub scan_elapsed_ms: Option<u64>,
    pub scan_error: Option<(FsErrorKind, String)>,
    pub filter_query: String,
    pub scroll_handle: UniformListScrollHandle,
    pub pending_select_name: Option<(String, bool)>,
    pub pending_select_names: Vec<String>,
    pub is_recycle_bin: bool,
    pub recycle_items: Vec<RecycleItem>,
    pub recycle_selected: HashSet<u64>,
    pub recycle_anchor_vis: Option<usize>,
    pub recycle_focused_vis: Option<usize>,
    pub recycle_loading: bool,
    pub confirm_empty_bin: bool,
}

impl TabState {
    pub fn new(id: u64, initial_path: PathBuf) -> Self {
        Self {
            id,
            path: initial_path.clone(),
            entries_path: initial_path.clone(),
            history: vec![TabLocation::Folder(initial_path)],
            history_idx: 0,
            scanner: ScannerHandle::new(),
            entries: Arc::new(Vec::new()),
            filtered_indices: Vec::new(),
            selected: HashSet::new(),
            anchor_vis: None,
            focused_vis: None,
            scan_gen: 0,
            scan_loading: false,
            rescan_pending: false,
            show_loading_ui: false,
            silent_rescan: false,
            scan_progress_count: 0,
            scan_elapsed_ms: None,
            scan_error: None,
            filter_query: String::new(),
            scroll_handle: UniformListScrollHandle::new(),
            pending_select_name: None,
            pending_select_names: Vec::new(),
            is_recycle_bin: false,
            recycle_items: Vec::new(),
            recycle_selected: HashSet::new(),
            recycle_anchor_vis: None,
            recycle_focused_vis: None,
            recycle_loading: false,
            confirm_empty_bin: false,
        }
    }

    pub fn new_recycle_bin(id: u64, fallback_path: PathBuf) -> Self {
        let mut t = Self::new(id, fallback_path);
        t.history = vec![TabLocation::RecycleBin];
        t.is_recycle_bin = true;
        t.recycle_loading = true;
        t
    }

    pub fn title(&self) -> String {
        if self.is_recycle_bin {
            return "Recycle Bin".to_string();
        }
        if let Some(name) = self.path.file_name().and_then(|n| n.to_str()) {
            if !name.is_empty() {
                return name.to_string();
            }
        }
        let s = self.path.to_string_lossy();
        s.trim_end_matches('\\').to_string()
    }

    pub fn can_go_back(&self) -> bool {
        self.history_idx > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_idx + 1 < self.history.len()
    }

    pub fn can_go_up(&self) -> bool {
        !self.is_recycle_bin && self.path.parent().is_some()
    }

    pub fn visible_recycle_indices(&self) -> Vec<usize> {
        let q = self.filter_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            (0..self.recycle_items.len()).collect()
        } else {
            self.recycle_items
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    item.original_name.to_ascii_lowercase().contains(&q)
                        || item.original_dir.to_ascii_lowercase().contains(&q)
                })
                .map(|(i, _)| i)
                .collect()
        }
    }

    pub fn recompute_filter_sort(
        &mut self,
        sort_col: SortColumn,
        sort_order: SortOrder,
        show_hidden: bool,
    ) {
        if self.is_recycle_bin {
            return;
        }
        let spec = FilterSortSpec {
            query: self.filter_query.as_str().into(),
            sort_col,
            sort_order,
            show_hidden,
        };
        let next = filter_and_sort(&self.entries, &spec, None).unwrap_or_default();
        self.selected
            .retain(|idx| (*idx as usize) < self.entries.len());
        self.filtered_indices = next;
        if let Some(focused) = self.focused_vis {
            if focused >= self.filtered_indices.len() {
                self.focused_vis = self.filtered_indices.len().checked_sub(1);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateUiState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading {
        version: String,
        bytes_done: u64,
        total_bytes: u64,
    },
    Verifying {
        version: String,
    },
    Applying {
        version: String,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub enum ShellMenuTarget {
    AutoSelection,
    ExplicitItems(Vec<PathBuf>),
    FolderBackground(PathBuf),
}

pub struct ChalzFilesApp {
    pub focus_handle: FocusHandle,
    pub config: AppConfig,
    pub theme: ThemeColors,
    pub sidebar_roots: SidebarRoots,
    sidebar_roots_gen: AtomicU64,
    pub ops_worker: OpsWorker,
    pub watcher: FolderWatcher,
    pub folder_size_worker: FolderSizeWorker,
    pub folder_size_gen: u64,
    pub folder_sizes: HashMap<String, FolderSizeUiState>,
    pub pending_op_sources: HashMap<u64, Vec<PathBuf>>,
    pub preview_handle: PreviewHandle,
    pub quick_look_handle: QuickLookHandle,
    pub search_worker: SearchWorker,
    pub dir_cache: DirCache,
    pub window_deactivated_gen: u64,
    pub archive_cancel: Option<Arc<AtomicBool>>,
    pub quick_look: Option<QuickLookState>,
    pub command_palette: Option<CommandPaletteState>,
    pub batch_rename: Option<BatchRenameState>,
    pub duplicate_finder: Option<DuplicateFinderState>,
    pub properties_modal: Option<PropertiesModalState>,
    pub properties_modal_gen: u64,
    pub pending_properties_rename: Option<(u64, u64, PathBuf, String, bool)>,
    pub thumb_worker: ThumbWorker,
    pub thumb_gen: u64,
    pub thumb_cache: HashMap<PathBuf, CachedThumb>,
    pub thumb_lru: VecDeque<PathBuf>,
    pub thumb_inflight: HashSet<PathBuf>,
    pub last_viewport_w: Pixels,
    pub applied_dwm_corners: bool,
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
    pub right_pane: TabState,
    pub active_pane: PaneId,
    pub next_tab_id: u64,
    pub clipboard: Option<FileClipboard>,
    pub path_editing: bool,
    pub path_input: Entity<ChalzInput>,
    pub filter_input: Entity<ChalzInput>,
    pub rename_state: Option<RenameState>,
    pub rename_input: Entity<ChalzInput>,
    pub sort_menu_open: bool,
    pub sort_dismissed_at_pos: Option<Point<Pixels>>,
    pub settings_open: bool,
    pub settings_scroll_handle: ScrollHandle,
    pub default_fm_status: Option<DefaultFmStatus>,
    pub default_fm_busy: bool,
    pub default_fm_error: Option<String>,
    pub update_state: UpdateUiState,
    pub update_check_gen: u64,
    pub context_menu: Option<ContextMenuState>,
    pub custom_shell_menu: Option<CustomShellMenuState>,
    pub custom_shell_menu_gen: u64,
    pub preview_path: Option<PathBuf>,
    pub preview_entry: Option<FileEntry>,
    pub preview_loading: bool,
    pub preview_data: Option<PreviewData>,
    pub preview_image: Option<Arc<RenderImage>>,
    pub preview_gen: u64,
    pub copied_path_feedback: bool,
    pub active_op: Option<ActiveOpProgress>,
    pub op_error: Option<String>,
    pub undo_stack: UndoStack,
    pub undo_in_flight: bool,
    pub ole_drag_in_flight: bool,
    pub status_toast: Option<String>,
    pub status_toast_gen: u64,
    pub pending_focus: Option<PendingFocus>,
}

impl ChalzFilesApp {
    pub fn new(
        config: AppConfig,
        launch_target: Option<LaunchTarget>,
        ipc_rx: flume::Receiver<LaunchTarget>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ThemeColors::for_theme(config.theme);
        sync_win32_menu_theme(!theme.is_light);
        let start_path = launch_target
            .as_ref()
            .map(|t| t.dir.clone())
            .unwrap_or_else(|| config.resolve_start_path());
        let zoom_scale = (config.zoom_percent.clamp(ZOOM_MIN, 125) as f32) / 100.0;
        window.set_rem_size(px(16.0 * zoom_scale));
        let app_weak = cx.weak_entity();

        let path_input = cx.new(|cx| {
            let mut input = ChalzInput::new(cx, "Enter folder path...");
            input.set_colors(
                theme.text_primary,
                theme.text_muted,
                theme.surface_selected,
                theme.accent_primary,
            );
            input.set_text_size(px(12.5 * zoom_scale));
            let app_w = app_weak.clone();
            input.on_submit(move |text, window, cx| {
                let text = text.trim().to_string();
                let _ = app_w.update(cx, |app, cx| {
                    app.commit_path_edit(&text, window, cx);
                });
            });
            let app_w = app_weak.clone();
            input.on_cancel(move |window, cx| {
                let _ = app_w.update(cx, |app, cx| {
                    app.path_editing = false;
                    window.focus(&app.focus_handle);
                    cx.notify();
                });
            });
            input
        });

        let filter_input = cx.new(|cx| {
            let mut input = ChalzInput::new(cx, "Filter folder (Ctrl+F)");
            input.set_colors(
                theme.text_primary,
                theme.text_muted,
                theme.surface_selected,
                theme.accent_primary,
            );
            input.set_text_size(gpui::px(12.0 * zoom_scale));
            let app_w = app_weak.clone();
            input.on_change(move |text, cx| {
                let query = text.to_string();
                let _ = app_w.update(cx, |app, cx| {
                    app.apply_filter_query(query, cx);
                });
            });
            let app_w = app_weak.clone();
            input.on_cancel(move |window, cx| {
                let _ = app_w.update(cx, |app, cx| {
                    app.clear_filter(cx);
                    window.focus(&app.focus_handle);
                });
            });
            let app_w = app_weak.clone();
            input.on_submit(move |_, window, cx| {
                let _ = app_w.update(cx, |app, cx| {
                    window.focus(&app.focus_handle);
                    let tab = app.tab_mut();
                    if !tab.filtered_indices.is_empty() && tab.selected.is_empty() {
                        let idx = tab.filtered_indices[0];
                        tab.selected.insert(idx);
                        tab.anchor_vis = Some(0);
                        tab.focused_vis = Some(0);
                        app.sync_preview_for_selection(cx);
                    }
                    cx.notify();
                });
            });
            input
        });

        let rename_input = cx.new(|cx| {
            let mut input = ChalzInput::new(cx, "Name");
            input.set_colors(
                theme.text_primary,
                theme.text_muted,
                theme.surface_selected,
                theme.accent_primary,
            );
            input.set_text_size(gpui::px(12.5 * zoom_scale));
            let app_w = app_weak.clone();
            input.on_submit(move |text, window, cx| {
                let new_name = text.to_string();
                let _ = app_w.update(cx, |app, cx| {
                    app.commit_rename(&new_name, window, cx);
                });
            });
            let app_w = app_weak.clone();
            input.on_cancel(move |window, cx| {
                let _ = app_w.update(cx, |app, cx| {
                    app.rename_state = None;
                    window.focus(&app.focus_handle);
                    cx.notify();
                });
            });
            input
        });

        let ops_worker = OpsWorker::spawn();
        let watcher = FolderWatcher::new();
        let folder_size_worker = FolderSizeWorker::spawn();
        let thumb_worker = ThumbWorker::spawn();
        thumb_worker.set_generation(1);
        let mut initial_tab = TabState::new(1, start_path.clone());
        if let Some(item_name) = launch_target
            .as_ref()
            .and_then(|t| t.select_item.as_ref())
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
        {
            initial_tab.pending_select_name = Some((item_name, false));
        }
        let right_pane = TabState::new(2, start_path.clone());
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);

        let split_open = config.split_open;

        let mut app = Self {
            focus_handle,
            config,
            theme,
            sidebar_roots: SidebarRoots::default(),
            sidebar_roots_gen: AtomicU64::new(0),
            ops_worker,
            watcher,
            folder_size_worker,
            folder_size_gen: 1,
            folder_sizes: HashMap::new(),
            pending_op_sources: HashMap::new(),
            preview_handle: PreviewHandle::new(),
            quick_look_handle: QuickLookHandle::new(),
            search_worker: SearchWorker::spawn(),
            dir_cache: DirCache::default(),
            window_deactivated_gen: 0,
            archive_cancel: None,
            quick_look: None,
            command_palette: None,
            batch_rename: None,
            duplicate_finder: None,
            properties_modal: None,
            properties_modal_gen: 0,
            pending_properties_rename: None,
            thumb_worker,
            thumb_gen: 1,
            thumb_cache: HashMap::new(),
            thumb_lru: VecDeque::new(),
            thumb_inflight: HashSet::new(),
            last_viewport_w: px(960.0),
            applied_dwm_corners: false,
            tabs: vec![initial_tab],
            active_tab: 0,
            right_pane,
            active_pane: PaneId::Left,
            next_tab_id: 3,
            clipboard: None,
            path_editing: false,
            path_input,
            filter_input,
            rename_state: None,
            rename_input,
            sort_menu_open: false,
            sort_dismissed_at_pos: None,
            settings_open: false,
            settings_scroll_handle: ScrollHandle::new(),
            default_fm_status: None,
            default_fm_busy: false,
            default_fm_error: None,
            update_state: UpdateUiState::Idle,
            update_check_gen: 0,
            context_menu: None,
            custom_shell_menu: None,
            custom_shell_menu_gen: 0,
            preview_path: None,
            preview_entry: None,
            preview_loading: false,
            preview_data: None,
            preview_image: None,
            preview_gen: 0,
            copied_path_feedback: false,
            active_op: None,
            op_error: None,
            undo_stack: UndoStack::new(),
            undo_in_flight: false,
            ole_drag_in_flight: false,
            status_toast: None,
            status_toast_gen: 0,
            pending_focus: None,
        };

        app.start_sidebar_roots(cx);
        app.start_ops_listener(cx);
        app.start_thumb_listener(cx);
        app.start_watcher_listener(cx);
        app.start_folder_size_listener(cx);
        app.start_scan_for_tab_id(1, false, cx);
        if split_open {
            app.start_scan_for_tab_id(2, false, cx);
        }
        app.sync_watched_paths();
        let ipc_app = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                while let Ok(target) = ipc_rx.recv_async().await {
                    let res = cx.update(|window, app_cx| {
                        let _ = ipc_app.update(app_cx, |app, cx| {
                            app.handle_launch_target(target, window, cx);
                        });
                        window.activate_window();
                        app_cx.activate(true);
                    });
                    if res.is_err() {
                        break;
                    }
                }
            })
            .detach();
        let device_rx = start_device_change_watcher();
        let device_app = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                while let Ok(()) = device_rx.recv_async().await {
                    let res = cx.update(|_, app_cx| {
                        let _ = device_app.update(app_cx, |app, cx| {
                            app.start_sidebar_roots(cx);
                        });
                    });
                    if res.is_err() {
                        break;
                    }
                }
            })
            .detach();
        if app.config.check_updates_on_startup {
            cx.spawn(async move |this, cx| {
                Timer::after(Duration::from_secs(4)).await;
                let _ = this.update(cx, |app, cx| {
                    if app.config.check_updates_on_startup
                        && matches!(app.update_state, UpdateUiState::Idle)
                    {
                        app.check_for_updates(false, cx);
                    }
                });
            })
            .detach();
        }

        cx.observe_window_activation(window, |app, window, cx| {
            if window.is_window_active() {
                app.window_deactivated_gen = app.window_deactivated_gen.saturating_add(1);
                app.sync_preview_for_selection(cx);
                cx.notify();
            } else {
                let vp = window.viewport_size();
                let minimized = f32::from(vp.width) <= 1.0 || f32::from(vp.height) <= 1.0;
                if minimized {
                    app.trim_gpu_caches(Some(window), cx);
                } else {
                    app.window_deactivated_gen = app.window_deactivated_gen.saturating_add(1);
                    let gen = app.window_deactivated_gen;
                    cx.spawn(async move |this, cx| {
                        Timer::after(Duration::from_secs(45)).await;
                        let _ = this.update(cx, |app, cx| {
                            if app.window_deactivated_gen == gen {
                                app.trim_gpu_caches(None, cx);
                            }
                        });
                    })
                    .detach();
                }
            }
        })
        .detach();

        app
    }

    pub fn pane(&self, pane: PaneId) -> &TabState {
        match pane {
            PaneId::Left => &self.tabs[self.active_tab],
            PaneId::Right => &self.right_pane,
        }
    }

    pub fn pane_mut(&mut self, pane: PaneId) -> &mut TabState {
        match pane {
            PaneId::Left => &mut self.tabs[self.active_tab],
            PaneId::Right => &mut self.right_pane,
        }
    }

    pub fn tab(&self) -> &TabState {
        if self.config.split_open && self.active_pane == PaneId::Right {
            &self.right_pane
        } else {
            &self.tabs[self.active_tab]
        }
    }

    pub fn tab_mut(&mut self) -> &mut TabState {
        if self.config.split_open && self.active_pane == PaneId::Right {
            &mut self.right_pane
        } else {
            &mut self.tabs[self.active_tab]
        }
    }

    pub fn current_pane(&self) -> PaneId {
        if self.config.split_open {
            self.active_pane
        } else {
            PaneId::Left
        }
    }

    fn tab_by_id_mut(&mut self, id: u64) -> Option<&mut TabState> {
        if self.right_pane.id == id {
            Some(&mut self.right_pane)
        } else {
            self.tabs.iter_mut().find(|t| t.id == id)
        }
    }

    pub fn sort_col(&self) -> SortColumn {
        self.config.sort_col.into()
    }

    pub fn sort_order(&self) -> SortOrder {
        self.config.sort_order.into()
    }

    pub fn save_config(&self) {
        let _ = self.config.save();
    }

    pub fn set_theme(&mut self, theme: AppTheme, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.theme == theme {
            return;
        }
        self.config.theme = theme;
        self.theme = ThemeColors::for_theme(theme);
        sync_win32_menu_theme(!self.theme.is_light);
        window.set_background_appearance(window_background(theme));
        let t = self.theme;
        for input in [&self.path_input, &self.filter_input, &self.rename_input] {
            input.update(cx, |i, cx| {
                i.set_colors(
                    t.text_primary,
                    t.text_muted,
                    t.surface_selected,
                    t.accent_primary,
                );
                cx.notify();
            });
        }
        if let Some(pal) = self.command_palette.as_ref() {
            pal.input.update(cx, |i, cx| {
                i.set_colors(
                    t.text_primary,
                    t.text_muted,
                    t.surface_selected,
                    t.accent_primary,
                );
                cx.notify();
            });
        }
        if let Some(br) = self.batch_rename.as_ref() {
            for input in [
                &br.find_input,
                &br.replace_input,
                &br.prefix_input,
                &br.suffix_input,
            ] {
                input.update(cx, |i, cx| {
                    i.set_colors(
                        t.text_primary,
                        t.text_muted,
                        t.surface_selected,
                        t.accent_primary,
                    );
                    cx.notify();
                });
            }
        }
        self.save_config();
        cx.notify();
    }

    pub fn set_icon_style(&mut self, style: IconStyle, cx: &mut Context<Self>) {
        if self.config.icon_style == style {
            return;
        }
        self.config.icon_style = style;
        self.save_config();
        cx.notify();
    }

    pub fn set_font(&mut self, font: AppFont, cx: &mut Context<Self>) {
        if self.config.font == font {
            return;
        }
        self.config.font = font;
        self.save_config();
        cx.notify();
    }

    pub fn toggle_split_view(&mut self, cx: &mut Context<Self>) {
        self.config.split_open = !self.config.split_open;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        if self.config.split_open {
            let needs_init = self.right_pane.entries.is_empty()
                && !self.right_pane.scan_loading
                && !self.right_pane.is_recycle_bin
                && self.right_pane.scan_error.is_none();
            if needs_init {
                let target = self.tabs[self.active_tab].path.clone();
                self.right_pane.path = target.clone();
                self.right_pane.entries_path = target.clone();
                self.right_pane.history = vec![TabLocation::Folder(target)];
                self.right_pane.history_idx = 0;
                let right_id = self.right_pane.id;
                self.start_scan_for_tab_id(right_id, false, cx);
            }
        } else {
            self.active_pane = PaneId::Left;
            let query = self.tabs[self.active_tab].filter_query.clone();
            self.filter_input.update(cx, |i, cx| i.set_text(query, false, cx));
            self.sync_preview_for_selection(cx);
        }
        self.sync_watched_paths();
        self.save_config();
        cx.notify();
    }

    pub fn set_active_pane(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        let target_pane = if self.config.split_open {
            pane
        } else {
            PaneId::Left
        };
        if self.active_pane == target_pane {
            return;
        }
        self.active_pane = target_pane;
        self.rename_state = None;
        self.path_editing = false;
        let query = self.tab().filter_query.clone();
        self.filter_input.update(cx, |i, cx| i.set_text(query, false, cx));
        self.sync_preview_for_selection(cx);
        cx.notify();
    }

    pub fn is_pinned(&self, path: &Path) -> bool {
        let norm = normalize_cmp_path(path);
        self.config
            .pinned_items
            .iter()
            .any(|p| normalize_cmp_path(p) == norm)
    }

    pub fn toggle_pin_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let norm = normalize_cmp_path(&path);
        let added = if let Some(pos) = self
            .config
            .pinned_items
            .iter()
            .position(|p| normalize_cmp_path(p) == norm)
        {
            self.config.pinned_items.remove(pos);
            false
        } else {
            self.config.pinned_items.push(path);
            true
        };
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.save_config();
        self.show_status_toast(
            if added {
                "Added to Favorites"
            } else {
                "Removed from Favorites"
            },
            cx,
        );
        cx.notify();
    }

    pub fn open_pinned_item(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.settings_open = false;
        if path.is_dir() {
            self.navigate_to(path, true, cx);
        } else if let Err(e) = open_item(&path) {
            self.op_error = Some(e.to_string());
            cx.notify();
        }
    }

    pub fn zoom_scale(&self) -> f32 {
        match self.config.view_mode {
            // Keep toolbar/sidebar chrome crisp at 1.0x in Grid mode so zooming scales
            // thumbnail tiles cleanly without squishing breadcrumbs or filter inputs.
            ViewMode::Grid => 1.0,
            ViewMode::List => self.config.zoom_percent.clamp(ZOOM_MIN, 110) as f32 / 100.0,
        }
    }

    pub fn grid_tile_width(&self) -> f32 {
        let frac = ((self.config.zoom_percent as f32 - 120.0) / 80.0).clamp(0.0, 1.0);
        (128.0 + frac * 96.0).round()
    }

    pub fn grid_thumb_px(&self) -> u32 {
        (self.grid_tile_width() * 1.25).round() as u32
    }

    pub fn sidebar_width_px(&self) -> f32 {
        (220.0 * self.zoom_scale()).round()
    }

    pub fn preview_width_px(&self) -> f32 {
        (252.0 * self.zoom_scale()).round()
    }

    pub fn effective_preview_open(&self, viewport_w: Pixels) -> bool {
        let z = self.zoom_scale();
        self.config.preview_open
            && !self.tab().is_recycle_bin
            && (!self.config.split_open || f32::from(viewport_w) >= 1120.0 * z)
    }

    pub fn file_list_avail_w(&self, viewport_w: Pixels) -> f32 {
        let z = self.zoom_scale();
        let gap = (8.0 * z).round();
        let sidebar_w = if self.config.sidebar_open {
            self.sidebar_width_px() + gap
        } else {
            0.0
        };
        let preview_w = if self.effective_preview_open(viewport_w) {
            self.preview_width_px() + gap
        } else {
            0.0
        };
        let outer_pad = gap * 2.0;
        let center_w = (f32::from(viewport_w) - sidebar_w - preview_w - outer_pad).max(180.0);
        if self.config.split_open {
            ((center_w - gap) / 2.0).max(180.0)
        } else {
            center_w
        }
    }

    pub fn grid_cols(&self, viewport_w: Pixels) -> usize {
        let avail_w = (self.file_list_avail_w(viewport_w) - 24.0).max(200.0);
        let tile_w = self.grid_tile_width();
        ((avail_w / (tile_w + 10.0)).floor() as usize).max(2)
    }

    pub fn set_zoom(&mut self, percent: u16, window: &mut Window, cx: &mut Context<Self>) {
        let clamped = percent.clamp(ZOOM_MIN, ZOOM_MAX);
        if self.config.zoom_percent == clamped {
            return;
        }
        self.config.zoom_percent = clamped;
        let z = self.zoom_scale();
        window.set_rem_size(px(16.0 * z));
        self.path_input.update(cx, |i, cx| {
            i.set_text_size(px(12.5 * z));
            cx.notify();
        });
        self.filter_input.update(cx, |i, cx| {
            i.set_text_size(px(12.0 * z));
            cx.notify();
        });
        self.rename_input.update(cx, |i, cx| {
            i.set_text_size(px(12.5 * z));
            cx.notify();
        });
        if let Some(pal) = self.command_palette.as_ref() {
            pal.input.update(cx, |i, cx| {
                i.set_text_size(px(13.5 * z));
                cx.notify();
            });
        }
        if let Some(br) = self.batch_rename.as_ref() {
            for input in [
                &br.find_input,
                &br.replace_input,
                &br.prefix_input,
                &br.suffix_input,
            ] {
                input.update(cx, |i, cx| {
                    i.set_text_size(px(12.0 * z));
                    cx.notify();
                });
            }
        }
        self.save_config();
        cx.notify();
    }

    pub fn step_zoom(&mut self, delta: i16, window: &mut Window, cx: &mut Context<Self>) {
        let next = (self.config.zoom_percent as i16 + delta)
            .clamp(ZOOM_MIN as i16, ZOOM_MAX as i16) as u16;
        if self.config.view_mode == ViewMode::List && next >= 120 {
            self.config.view_mode = ViewMode::Grid;
        } else if self.config.view_mode == ViewMode::Grid && next <= 105 {
            self.config.view_mode = ViewMode::List;
        }
        self.set_zoom(next, window, cx);
    }

    pub fn toggle_view_mode(&mut self, mode: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        self.config.view_mode = mode;
        match mode {
            ViewMode::Grid if self.config.zoom_percent < 120 => {
                self.set_zoom(130, window, cx);
            }
            ViewMode::List if self.config.zoom_percent >= 120 => {
                self.set_zoom(ZOOM_DEFAULT, window, cx);
            }
            _ => {
                self.save_config();
                cx.notify();
            }
        }
    }

    pub fn bump_thumb_generation(&mut self) {
        self.thumb_gen = self.thumb_gen.saturating_add(1);
        self.thumb_worker.set_generation(self.thumb_gen);
        self.thumb_inflight.clear();
    }

    /// Drops a `RenderImage` outside any leased `Window` scope so GPUI releases its
    /// sprite-atlas allocation across all open windows (`cx.drop_image(..., None)` skips
    /// a window whose lease is currently held).
    fn drop_image_safe(img: Arc<RenderImage>, cx: &mut Context<Self>) {
        cx.spawn(async move |_, cx| {
            let _ = cx.update(|cx| {
                cx.drop_image(img, None);
            });
        })
        .detach();
    }

    fn drop_images_safe(imgs: Vec<Arc<RenderImage>>, cx: &mut Context<Self>) {
        if imgs.is_empty() {
            return;
        }
        cx.spawn(async move |_, cx| {
            let _ = cx.update(|cx| {
                for img in imgs {
                    cx.drop_image(img, None);
                }
            });
        })
        .detach();
    }

    pub fn trim_gpu_caches(
        &mut self,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> usize {
        let mut dropped = 0usize;
        let mut deferred = Vec::new();
        for (_, cached) in self.thumb_cache.drain() {
            if let Some(w) = window.as_deref_mut() {
                cx.drop_image(cached.image, Some(w));
            } else {
                deferred.push(cached.image);
            }
            dropped += 1;
        }
        self.thumb_lru.clear();
        self.thumb_inflight.clear();
        self.bump_thumb_generation();

        if let Some(img) = self.preview_image.take() {
            if let Some(w) = window.as_deref_mut() {
                cx.drop_image(img, Some(w));
            } else {
                deferred.push(img);
            }
            dropped += 1;
        }
        if let Some(ql) = self.quick_look.as_mut() {
            if let Some(img) = ql.image.take() {
                if let Some(w) = window {
                    cx.drop_image(img, Some(w));
                } else {
                    deferred.push(img);
                }
                dropped += 1;
            }
        }
        if self.custom_shell_menu.is_some() {
            self.close_custom_shell_menu(cx);
            dropped += 1;
        }
        Self::drop_images_safe(deferred, cx);
        if dropped > 0 {
            cx.notify();
        }
        dropped
    }

    fn start_thumb_listener(&self, cx: &mut Context<Self>) {
        let rx = self.thumb_worker.results();
        cx.spawn(async move |this, cx| {
            while let Ok(res) = rx.recv_async().await {
                let cont = this.update(cx, |app, cx| {
                    app.handle_thumb_result(res, cx);
                });
                if cont.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn handle_thumb_result(&mut self, res: ThumbResult, cx: &mut Context<Self>) {
        self.thumb_inflight.remove(&res.path);
        if res.generation != self.thumb_gen {
            return;
        }
        let raw = Arc::unwrap_or_clone(res.bgra_pixels);
        let Some(buf) = RgbaImage::from_raw(res.width, res.height, raw) else {
            return;
        };
        let render_img = Arc::new(RenderImage::new([Frame::new(buf)]));
        let target_px = res.width.max(res.height);
        if let Some(old) = self.thumb_cache.insert(
            res.path.clone(),
            CachedThumb {
                image: render_img,
                target_px,
            },
        ) {
            Self::drop_image_safe(old.image, cx);
            self.thumb_lru.retain(|p| p != &res.path);
        }
        self.thumb_lru.push_back(res.path);
        while self.thumb_cache.len() > THUMB_CACHE_MAX {
            if let Some(oldest) = self.thumb_lru.pop_front() {
                if let Some(evicted) = self.thumb_cache.remove(&oldest) {
                    Self::drop_image_safe(evicted.image, cx);
                }
            } else {
                break;
            }
        }
        cx.notify();
    }

    pub fn request_thumb_if_needed(&mut self, path: PathBuf, target_px: u32) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.thumb_cache.get(&path) {
            if cached.target_px >= target_px || self.thumb_inflight.contains(&path) {
                return Some(cached.image.clone());
            }
            let img = cached.image.clone();
            self.thumb_inflight.insert(path.clone());
            self.thumb_worker.request(path, target_px, self.thumb_gen);
            return Some(img);
        }
        if !self.thumb_inflight.contains(&path) {
            self.thumb_inflight.insert(path.clone());
            self.thumb_worker.request(path, target_px, self.thumb_gen);
        }
        None
    }

    fn start_sidebar_roots(&self, cx: &mut Context<Self>) {
        let gen = self.sidebar_roots_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let rx = load_sidebar_roots_async();
        cx.spawn(async move |this, cx| {
            if let Ok(roots) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    if app.sidebar_roots_gen.load(Ordering::Relaxed) == gen {
                        app.sidebar_roots = roots;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn sync_watched_paths(&self) {
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        for tab in &self.tabs {
            if !tab.is_recycle_bin {
                let norm = normalize_cmp_path(&tab.path);
                if seen.insert(norm) {
                    paths.push(tab.path.clone());
                }
            }
        }
        if self.config.split_open && !self.right_pane.is_recycle_bin {
            let norm = normalize_cmp_path(&self.right_pane.path);
            if seen.insert(norm) {
                paths.push(self.right_pane.path.clone());
            }
        }
        self.watcher.set_watched_paths(paths);
    }

    fn start_watcher_listener(&self, cx: &mut Context<Self>) {
        let rx = self.watcher.events();
        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv_async().await {
                let cont = this.update(cx, |app, cx| {
                    app.handle_watch_event(ev, cx);
                });
                if cont.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn handle_watch_event(&mut self, ev: WatchEvent, cx: &mut Context<Self>) {
        let WatchEvent::Changed { path } = ev;
        self.dir_cache.invalidate(&path);
        let changed_norm = normalize_cmp_path(&path);
        let mut ids_to_rescan = Vec::new();
        for tab in &mut self.tabs {
            if !tab.is_recycle_bin && normalize_cmp_path(&tab.path) == changed_norm {
                if tab.scan_loading {
                    tab.rescan_pending = true;
                } else {
                    ids_to_rescan.push(tab.id);
                }
            }
        }
        if self.config.split_open
            && !self.right_pane.is_recycle_bin
            && normalize_cmp_path(&self.right_pane.path) == changed_norm
        {
            if self.right_pane.scan_loading {
                self.right_pane.rescan_pending = true;
            } else {
                ids_to_rescan.push(self.right_pane.id);
            }
        }
        for id in ids_to_rescan {
            self.start_scan_for_tab_id(id, true, cx);
        }
    }

    fn start_folder_size_listener(&self, cx: &mut Context<Self>) {
        let rx = self.folder_size_worker.events();
        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv_async().await {
                let cont = this.update(cx, |app, cx| {
                    app.handle_folder_size_event(ev, cx);
                });
                if cont.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn handle_folder_size_event(&mut self, ev: FolderSizeEvent, cx: &mut Context<Self>) {
        match ev {
            FolderSizeEvent::Progress {
                job_id,
                generation,
                path,
                bytes,
                files,
                dirs,
            } => {
                let key = normalize_cmp_path(&path);
                if let Some(existing) = self.folder_sizes.get_mut(&key) {
                    if existing.job_id != job_id {
                        return;
                    }
                    existing.bytes = bytes;
                    existing.files = files;
                    existing.dirs = dirs;
                    existing.complete = false;
                } else if generation == self.folder_size_gen {
                    self.folder_sizes.insert(
                        key,
                        FolderSizeUiState {
                            job_id,
                            bytes,
                            files,
                            dirs,
                            complete: false,
                        },
                    );
                }
                cx.notify();
            }
            FolderSizeEvent::Complete {
                job_id,
                generation,
                path,
                summary,
                elapsed_ms: _,
            } => {
                let key = normalize_cmp_path(&path);
                if let Some(existing) = self.folder_sizes.get_mut(&key) {
                    if existing.job_id != job_id {
                        return;
                    }
                    existing.bytes = summary.total_bytes;
                    existing.files = summary.file_count;
                    existing.dirs = summary.dir_count;
                    existing.complete = true;
                } else if generation == self.folder_size_gen {
                    self.folder_sizes.insert(
                        key,
                        FolderSizeUiState {
                            job_id,
                            bytes: summary.total_bytes,
                            files: summary.file_count,
                            dirs: summary.dir_count,
                            complete: true,
                        },
                    );
                }
                cx.notify();
            }
            FolderSizeEvent::Cancelled { job_id, path, .. }
            | FolderSizeEvent::Error { job_id, path, .. } => {
                let key = normalize_cmp_path(&path);
                if self
                    .folder_sizes
                    .get(&key)
                    .is_some_and(|s| s.job_id == job_id && !s.complete)
                {
                    self.folder_sizes.remove(&key);
                    cx.notify();
                }
            }
        }
    }

    pub fn request_folder_size(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let key = normalize_cmp_path(&path);
        let gen = self.folder_size_gen;
        let job_id = self.folder_size_worker.request(path.clone(), gen);
        self.folder_sizes.insert(
            key,
            FolderSizeUiState {
                job_id,
                bytes: 0,
                files: 0,
                dirs: 0,
                complete: false,
            },
        );
        cx.notify();
    }

    pub fn request_visible_folder_sizes(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        let dir_paths: Vec<PathBuf> = {
            let tab = self.pane(pane);
            tab.filtered_indices
                .iter()
                .filter_map(|&idx| tab.entries.get(idx as usize))
                .filter(|e| e.is_dir())
                .map(|e| tab.entries_path.join(e.name.as_str()))
                .collect()
        };
        for p in dir_paths {
            let key = normalize_cmp_path(&p);
            let gen = self.folder_size_gen;
            let job_id = self.folder_size_worker.request(p.clone(), gen);
            self.folder_sizes.insert(
                key,
                FolderSizeUiState {
                    job_id,
                    bytes: 0,
                    files: 0,
                    dirs: 0,
                    complete: false,
                },
            );
        }
        cx.notify();
    }

    pub fn folder_size_display(&self, path: &Path) -> Option<(String, bool)> {
        let state = self.folder_sizes.get(&normalize_cmp_path(path))?;
        if state.complete {
            Some((format_size(state.bytes).to_string(), true))
        } else {
            Some((format!("… {}", format_size(state.bytes)), false))
        }
    }

    fn start_ops_listener(&self, cx: &mut Context<Self>) {
        let rx = self.ops_worker.events();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv_async().await {
                let cont = this.update(cx, |app, cx| {
                    app.handle_file_op_event(event, cx);
                });
                if cont.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn submit_file_op(&mut self, req: FileOpRequest) -> u64 {
        self.watcher.suppress_for(Duration::from_millis(400));
        let sources = match &req {
            FileOpRequest::Copy { sources, .. } | FileOpRequest::Move { sources, .. } => {
                sources.clone()
            }
            FileOpRequest::Rename { path, .. } => vec![path.clone()],
            FileOpRequest::DeleteToRecycleBin { targets } => targets.clone(),
            FileOpRequest::CreateFolder { .. } => Vec::new(),
        };
        let op_id = self.ops_worker.submit(req);
        if !sources.is_empty() {
            self.pending_op_sources.insert(op_id, sources);
        }
        op_id
    }

    fn handle_file_op_event(&mut self, event: FileOpEvent, cx: &mut Context<Self>) {
        match event {
            FileOpEvent::Progress {
                op_id,
                op_label,
                completed_items,
                total_items,
                bytes_done,
                total_bytes,
                current_name,
            } => {
                self.active_op = Some(ActiveOpProgress {
                    op_id,
                    op_label,
                    completed_items,
                    total_items,
                    bytes_done,
                    total_bytes,
                    current_name,
                });
                cx.notify();
            }
            FileOpEvent::Complete {
                op_id,
                op_label,
                affected_dir,
                created_path,
                undo_entry,
            } => {
                self.watcher.suppress_for(Duration::from_millis(400));
                if self.active_op.as_ref().is_some_and(|op| op.op_id == op_id) {
                    self.active_op = None;
                }
                self.op_error = None;
                if let Some(entry) = undo_entry {
                    self.undo_stack.push(entry);
                }
                let source_paths = self.pending_op_sources.remove(&op_id).unwrap_or_default();
                self.dir_cache.invalidate(&affected_dir);
                for src in &source_paths {
                    self.dir_cache.invalidate_tree(src);
                    if let Some(parent) = src.parent() {
                        self.dir_cache.invalidate(parent);
                    }
                }
                let is_create_folder = op_label == "Creating folder";
                let created_name_and_rename = created_path.as_ref().and_then(|p| {
                    p.file_name()
                        .map(|n| (n.to_string_lossy().into_owned(), is_create_folder))
                });

                let mut affected_norms = HashSet::new();
                affected_norms.insert(normalize_cmp_path(&affected_dir));
                for src in &source_paths {
                    if let Some(parent) = src.parent() {
                        affected_norms.insert(normalize_cmp_path(parent));
                    }
                }

                let active_id = self.tab().id;
                let mut tab_ids_to_rescan = Vec::new();
                let mut recycle_ids_to_reload = Vec::new();

                for tab in &mut self.tabs {
                    if tab.is_recycle_bin {
                        recycle_ids_to_reload.push(tab.id);
                    } else if affected_norms.contains(&normalize_cmp_path(&tab.path)) {
                        if tab.id == active_id {
                            if let Some((ref name, start_rename)) = created_name_and_rename {
                                tab.pending_select_name = Some((name.clone(), start_rename));
                            }
                        }
                        tab_ids_to_rescan.push(tab.id);
                    }
                }
                if self.right_pane.is_recycle_bin {
                    recycle_ids_to_reload.push(self.right_pane.id);
                } else if affected_norms.contains(&normalize_cmp_path(&self.right_pane.path)) {
                    if self.right_pane.id == active_id {
                        if let Some((ref name, start_rename)) = created_name_and_rename {
                            self.right_pane.pending_select_name =
                                Some((name.clone(), start_rename));
                        }
                    }
                    tab_ids_to_rescan.push(self.right_pane.id);
                }

                if tab_ids_to_rescan.is_empty() && !self.tab().is_recycle_bin {
                    tab_ids_to_rescan.push(active_id);
                }
                for id in tab_ids_to_rescan {
                    self.start_scan_for_tab_id(id, false, cx);
                }
                for id in recycle_ids_to_reload {
                    self.reload_recycle_bin_for_id(id, cx);
                }
                self.start_sidebar_roots(cx);
                if let Some((pending_op_id, modal_gen, new_path, new_name, close_on_done)) =
                    self.pending_properties_rename.take()
                {
                    if pending_op_id == op_id {
                        if close_on_done {
                            self.close_properties_modal(None, cx);
                            self.show_status_toast(format!("Renamed to {new_name}"), cx);
                        } else if self
                            .properties_modal
                            .as_ref()
                            .is_some_and(|pm| pm.generation == modal_gen)
                        {
                            self.reload_properties_after_rename(modal_gen, new_path, cx);
                            self.show_status_toast(format!("Renamed to {new_name}"), cx);
                        }
                    } else {
                        self.pending_properties_rename =
                            Some((pending_op_id, modal_gen, new_path, new_name, close_on_done));
                    }
                }
                cx.notify();
            }
            FileOpEvent::Cancelled { op_id } => {
                self.pending_op_sources.remove(&op_id);
                if self.active_op.as_ref().is_some_and(|op| op.op_id == op_id) {
                    self.active_op = None;
                }
                if let Some((pending_op_id, modal_gen, new_path, new_name, close_on_done)) =
                    self.pending_properties_rename.take()
                {
                    if pending_op_id == op_id {
                        if let Some(pm) = self
                            .properties_modal
                            .as_mut()
                            .filter(|pm| pm.generation == modal_gen)
                        {
                            pm.applying = false;
                            pm.apply_error = Some("Rename was cancelled".to_string());
                        }
                    } else {
                        self.pending_properties_rename =
                            Some((pending_op_id, modal_gen, new_path, new_name, close_on_done));
                    }
                }
                cx.notify();
            }
            FileOpEvent::Error { op_id, message } => {
                self.pending_op_sources.remove(&op_id);
                if self.active_op.as_ref().is_some_and(|op| op.op_id == op_id) {
                    self.active_op = None;
                }
                if let Some((pending_op_id, modal_gen, new_path, new_name, close_on_done)) =
                    self.pending_properties_rename.take()
                {
                    if pending_op_id == op_id {
                        if let Some(pm) = self
                            .properties_modal
                            .as_mut()
                            .filter(|pm| pm.generation == modal_gen)
                        {
                            pm.applying = false;
                            pm.apply_error = Some(message);
                            cx.notify();
                            return;
                        }
                    } else {
                        self.pending_properties_rename =
                            Some((pending_op_id, modal_gen, new_path, new_name, close_on_done));
                    }
                }
                self.op_error = Some(message);
                cx.notify();
            }
        }
    }

    pub fn start_scan_for_tab_id(&mut self, tab_id: u64, silent: bool, cx: &mut Context<Self>) {
        let sort_col = self.sort_col();
        let sort_order = self.sort_order();
        let show_hidden = self.config.show_hidden;
        let active_id = self.tab().id;

        let path = {
            let Some(tab) = self.tab_by_id_mut(tab_id) else {
                return;
            };
            tab.path.clone()
        };

        let cached = if !silent {
            self.dir_cache.get(&path)
        } else {
            None
        };
        let has_cache_hit = cached.is_some();

        if let Some(cached_entries) = cached {
            if let Some(tab) = self.tab_by_id_mut(tab_id) {
                tab.entries_path = path.clone();
                tab.entries = cached_entries;
                tab.scan_elapsed_ms = Some(0);
                tab.show_loading_ui = false;
                tab.scan_error = None;
                tab.selected.clear();
                tab.anchor_vis = None;
                tab.focused_vis = None;
                tab.recompute_filter_sort(sort_col, sort_order, show_hidden);
            }
            if tab_id == active_id {
                self.sync_preview_for_selection(cx);
            }
            cx.notify();
        }

        let effective_silent = silent || has_cache_hit;
        let Some(tab) = self.tab_by_id_mut(tab_id) else {
            return;
        };
        let (gen, rx) = tab.scanner.scan(path);
        tab.scan_gen = gen;
        tab.scan_loading = true;
        tab.rescan_pending = false;
        tab.silent_rescan = effective_silent;
        if !effective_silent {
            tab.show_loading_ui = false;
            tab.scan_progress_count = 0;
            tab.scan_error = None;

            // 120 ms grace timer so fast local folders never flash a loading spinner.
            cx.spawn(async move |this, cx| {
                Timer::after(Duration::from_millis(120)).await;
                let _ = this.update(cx, |app, cx| {
                    if let Some(t) = app.tab_by_id_mut(tab_id) {
                        if t.scan_gen == gen && t.scan_loading && !t.silent_rescan {
                            t.show_loading_ui = true;
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
        }

        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv_async().await {
                let res = this.update(cx, |app, cx| {
                    app.handle_scan_event(tab_id, ev, cx);
                });
                if res.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn handle_scan_event(&mut self, tab_id: u64, ev: ScanEvent, cx: &mut Context<Self>) {
        let sort_col = self.sort_col();
        let sort_order = self.sort_order();
        let show_hidden = self.config.show_hidden;
        let is_grid = self.config.view_mode == ViewMode::Grid;
        let grid_cols = if is_grid {
            self.grid_cols(self.last_viewport_w)
        } else {
            1
        };
        let active_id = self.tab().id;

        let Some(tab) = self.tab_by_id_mut(tab_id) else {
            return;
        };
        match ev {
            ScanEvent::Progress {
                generation,
                scanned,
            } => {
                if tab.scan_gen != generation {
                    return;
                }
                tab.scan_progress_count = scanned;
                if tab.show_loading_ui {
                    cx.notify();
                }
            }
            ScanEvent::Complete {
                generation,
                path,
                entries,
                elapsed_ms,
            } => {
                if tab.scan_gen != generation {
                    return;
                }
                let cache_entries = Arc::clone(&entries);
                let cache_path = path.clone();
                let was_silent = tab.silent_rescan;
                let prev_selected_names: HashSet<String> = if was_silent {
                    tab.selected
                        .iter()
                        .filter_map(|&idx| tab.entries.get(idx as usize))
                        .map(|e| e.name.as_str().to_ascii_lowercase())
                        .collect()
                } else {
                    HashSet::new()
                };
                let prev_focused_name: Option<String> = if was_silent {
                    tab.focused_vis
                        .and_then(|v| tab.filtered_indices.get(v).copied())
                        .and_then(|idx| tab.entries.get(idx as usize))
                        .map(|e| e.name.as_str().to_ascii_lowercase())
                } else {
                    None
                };

                tab.path = path.clone();
                tab.entries_path = path.clone();
                tab.entries = entries;
                tab.scan_loading = false;
                let rescan_pending = std::mem::take(&mut tab.rescan_pending);
                tab.show_loading_ui = false;
                tab.silent_rescan = false;
                tab.scan_elapsed_ms = Some(elapsed_ms);
                tab.scan_error = None;
                tab.selected.clear();
                tab.anchor_vis = None;
                tab.focused_vis = None;
                tab.recompute_filter_sort(sort_col, sort_order, show_hidden);

                let pending = tab.pending_select_name.take();
                let pending_multi = std::mem::take(&mut tab.pending_select_names);
                let mut cleared_filter = false;
                if let Some((target_name, start_rename)) = pending.as_ref() {
                    if *start_rename
                        && !tab.filter_query.is_empty()
                        && !tab.filtered_indices.iter().any(|&idx| {
                            tab.entries[idx as usize]
                                .name
                                .as_str()
                                .eq_ignore_ascii_case(target_name)
                        })
                    {
                        tab.filter_query.clear();
                        tab.recompute_filter_sort(sort_col, sort_order, show_hidden);
                        cleared_filter = true;
                    }
                    if let Some((vis_ix, &entry_idx)) = tab
                        .filtered_indices
                        .iter()
                        .enumerate()
                        .find(|(_, &idx)| {
                            tab.entries[idx as usize]
                                .name
                                .as_str()
                                .eq_ignore_ascii_case(target_name)
                        })
                    {
                        tab.selected.insert(entry_idx);
                        tab.anchor_vis = Some(vis_ix);
                        tab.focused_vis = Some(vis_ix);
                        let scroll_ix = if is_grid { vis_ix / grid_cols } else { vis_ix };
                        tab.scroll_handle
                            .scroll_to_item(scroll_ix, ScrollStrategy::Center);
                    }
                } else if !pending_multi.is_empty() {
                    let wanted: HashSet<String> = pending_multi
                        .into_iter()
                        .map(|n| n.to_ascii_lowercase())
                        .collect();
                    let mut first_vis = None;
                    for (vis_ix, &entry_idx) in tab.filtered_indices.iter().enumerate() {
                        let lower = tab.entries[entry_idx as usize]
                            .name
                            .as_str()
                            .to_ascii_lowercase();
                        if wanted.contains(&lower) {
                            tab.selected.insert(entry_idx);
                            if first_vis.is_none() {
                                first_vis = Some(vis_ix);
                            }
                        }
                    }
                    if let Some(vis_ix) = first_vis {
                        tab.anchor_vis = Some(vis_ix);
                        tab.focused_vis = Some(vis_ix);
                        let scroll_ix = if is_grid { vis_ix / grid_cols } else { vis_ix };
                        tab.scroll_handle
                            .scroll_to_item(scroll_ix, ScrollStrategy::Center);
                    }
                } else if was_silent && !prev_selected_names.is_empty() {
                    for (vis_ix, &entry_idx) in tab.filtered_indices.iter().enumerate() {
                        let lower = tab.entries[entry_idx as usize].name.as_str().to_ascii_lowercase();
                        if prev_selected_names.contains(&lower) {
                            tab.selected.insert(entry_idx);
                            if tab.anchor_vis.is_none() {
                                tab.anchor_vis = Some(vis_ix);
                            }
                        }
                        if prev_focused_name.as_ref() == Some(&lower) {
                            tab.focused_vis = Some(vis_ix);
                            tab.anchor_vis = Some(vis_ix);
                        }
                    }
                }

                self.dir_cache.insert(&cache_path, cache_entries);

                if tab_id == active_id {
                    if cleared_filter {
                        self.filter_input.update(cx, |i, cx| i.set_text("", false, cx));
                    }
                    self.config.last_path = Some(path);
                    self.save_config();
                    self.sync_preview_for_selection(cx);

                    if let Some((_, true)) = pending {
                        if let Some(&entry_idx) = self.tab().selected.iter().next() {
                            self.begin_rename_entry(entry_idx, cx);
                        }
                    }
                }
                if rescan_pending {
                    self.start_scan_for_tab_id(tab_id, true, cx);
                }
                cx.notify();
            }
            ScanEvent::Error {
                generation,
                path,
                kind,
                message,
            } => {
                if tab.scan_gen != generation {
                    return;
                }
                tab.path = path.clone();
                tab.entries_path = path;
                tab.entries = Arc::new(Vec::new());
                tab.filtered_indices.clear();
                tab.selected.clear();
                tab.scan_loading = false;
                tab.rescan_pending = false;
                tab.show_loading_ui = false;
                tab.silent_rescan = false;
                tab.scan_error = Some((kind, message));
                if tab_id == active_id {
                    self.sync_preview_for_selection(cx);
                }
                cx.notify();
            }
        }
    }

    pub fn navigate_to(&mut self, path: PathBuf, push_history: bool, cx: &mut Context<Self>) {
        self.rename_state = None;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        self.settings_open = false;
        self.path_editing = false;
        self.op_error = None;
        self.bump_thumb_generation();

        let tab_id = {
            let tab = self.tab_mut();
            if push_history {
                tab.history.truncate(tab.history_idx + 1);
                if tab.history.last() != Some(&TabLocation::Folder(path.clone())) {
                    let same_folder = matches!(
                        tab.history.last(),
                        Some(TabLocation::Folder(prev)) if normalize_cmp_path(prev) == normalize_cmp_path(&path)
                    );
                    if !same_folder {
                        tab.history.push(TabLocation::Folder(path.clone()));
                        tab.history_idx = tab.history.len() - 1;
                    }
                }
            }
            tab.is_recycle_bin = false;
            tab.confirm_empty_bin = false;
            tab.recycle_items.clear();
            tab.recycle_selected.clear();
            tab.recycle_anchor_vis = None;
            tab.recycle_focused_vis = None;
            tab.recycle_loading = false;
            tab.path = path.clone();
            tab.entries_path = path;
            tab.entries = Arc::new(Vec::new());
            tab.filtered_indices.clear();
            tab.selected.clear();
            tab.anchor_vis = None;
            tab.focused_vis = None;
            tab.rescan_pending = false;
            tab.scan_elapsed_ms = None;
            tab.scan_error = None;
            tab.filter_query.clear();
            tab.pending_select_name = None;
            tab.pending_select_names.clear();
            tab.id
        };
        self.filter_input.update(cx, |i, cx| i.set_text("", false, cx));
        self.sync_preview_for_selection(cx);
        self.start_scan_for_tab_id(tab_id, false, cx);
        self.sync_watched_paths();
        cx.notify();
    }

    pub fn open_recycle_bin_tab(&mut self, push_history: bool, cx: &mut Context<Self>) {
        self.rename_state = None;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        self.settings_open = false;
        self.path_editing = false;
        self.op_error = None;
        self.bump_thumb_generation();

        let tab_id = {
            let tab = self.tab_mut();
            tab.scanner.cancel_current();
            if push_history {
                tab.history.truncate(tab.history_idx + 1);
                if tab.history.last() != Some(&TabLocation::RecycleBin) {
                    tab.history.push(TabLocation::RecycleBin);
                    tab.history_idx = tab.history.len() - 1;
                }
            }
            tab.is_recycle_bin = true;
            tab.confirm_empty_bin = false;
            tab.scan_loading = false;
            tab.rescan_pending = false;
            tab.show_loading_ui = false;
            tab.silent_rescan = false;
            tab.scan_error = None;
            tab.entries = Arc::new(Vec::new());
            tab.filtered_indices.clear();
            tab.selected.clear();
            tab.filter_query.clear();
            tab.pending_select_name = None;
            tab.pending_select_names.clear();
            tab.recycle_selected.clear();
            tab.recycle_anchor_vis = None;
            tab.recycle_focused_vis = None;
            tab.id
        };
        self.filter_input.update(cx, |i, cx| i.set_text("", false, cx));
        self.sync_preview_for_selection(cx);
        self.reload_recycle_bin_for_id(tab_id, cx);
        self.sync_watched_paths();
        cx.notify();
    }

    pub fn reload_recycle_bin_for_id(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_by_id_mut(tab_id) else {
            return;
        };
        tab.recycle_loading = true;
        let rx = list_recycle_bin_async();
        cx.spawn(async move |this, cx| {
            if let Ok(items) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    if let Some(t) = app.tab_by_id_mut(tab_id) {
                        t.recycle_items = items;
                        t.recycle_loading = false;
                        t.recycle_selected
                            .retain(|id| t.recycle_items.iter().any(|i| i.id == *id));
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn select_recycle_row_in_pane(
        &mut self,
        pane: PaneId,
        vis_ix: usize,
        ctrl: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        self.set_active_pane(pane, cx);
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        let tab = self.pane_mut(pane);
        let vis = tab.visible_recycle_indices();
        let Some(&item_ix) = vis.get(vis_ix) else {
            return;
        };
        let item_id = tab.recycle_items[item_ix].id;

        if shift {
            let anchor = tab
                .recycle_anchor_vis
                .unwrap_or(vis_ix)
                .min(vis.len().saturating_sub(1));
            let (lo, hi) = if anchor <= vis_ix {
                (anchor, vis_ix)
            } else {
                (vis_ix, anchor)
            };
            if !ctrl {
                tab.recycle_selected.clear();
            }
            for &ix in &vis[lo..=hi] {
                tab.recycle_selected.insert(tab.recycle_items[ix].id);
            }
            tab.recycle_focused_vis = Some(vis_ix);
        } else if ctrl {
            if tab.recycle_selected.contains(&item_id) {
                tab.recycle_selected.remove(&item_id);
            } else {
                tab.recycle_selected.insert(item_id);
            }
            tab.recycle_anchor_vis = Some(vis_ix);
            tab.recycle_focused_vis = Some(vis_ix);
        } else {
            tab.recycle_selected.clear();
            tab.recycle_selected.insert(item_id);
            tab.recycle_anchor_vis = Some(vis_ix);
            tab.recycle_focused_vis = Some(vis_ix);
        }
        cx.notify();
    }

    pub fn restore_recycle_selected(&mut self, pane: PaneId, all: bool, cx: &mut Context<Self>) {
        self.watcher.suppress_for(Duration::from_millis(400));
        let tab = self.pane_mut(pane);
        let items: Vec<RecycleItem> = if all {
            tab.recycle_items.clone()
        } else {
            tab.recycle_items
                .iter()
                .filter(|item| tab.recycle_selected.contains(&item.id))
                .cloned()
                .collect()
        };
        if items.is_empty() {
            return;
        }
        let orig_dirs: Vec<PathBuf> = items
            .iter()
            .filter_map(|i| i.original_path.parent().map(|p| p.to_path_buf()))
            .collect();
        let affected_dirs: HashSet<String> = items
            .iter()
            .filter_map(|i| i.original_path.parent())
            .map(normalize_cmp_path)
            .collect();
        tab.recycle_loading = true;
        tab.confirm_empty_bin = false;
        let tab_id = tab.id;
        let rx = restore_recycle_items_async(items);
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    app.watcher.suppress_for(Duration::from_millis(400));
                    if let Err(err) = res {
                        app.op_error = Some(err);
                    } else {
                        app.op_error = None;
                    }
                    app.reload_recycle_bin_for_id(tab_id, cx);
                    for dir in &orig_dirs {
                        app.dir_cache.invalidate(dir);
                    }
                    let mut to_rescan = Vec::new();
                    for t in &app.tabs {
                        if !t.is_recycle_bin && affected_dirs.contains(&normalize_cmp_path(&t.path)) {
                            to_rescan.push(t.id);
                        }
                    }
                    if !app.right_pane.is_recycle_bin
                        && affected_dirs.contains(&normalize_cmp_path(&app.right_pane.path))
                    {
                        to_rescan.push(app.right_pane.id);
                    }
                    for id in to_rescan {
                        app.start_scan_for_tab_id(id, false, cx);
                    }
                    app.start_sidebar_roots(cx);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn empty_recycle_bin_confirmed(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        let tab = self.pane_mut(pane);
        let tab_id = tab.id;
        tab.confirm_empty_bin = false;
        tab.recycle_loading = true;
        let rx = empty_recycle_bin_async();
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    if let Err(err) = res {
                        app.op_error = Some(err);
                    } else {
                        app.op_error = None;
                    }
                    app.reload_recycle_bin_for_id(tab_id, cx);
                    app.start_sidebar_roots(cx);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        let next_loc = {
            let tab = self.tab_mut();
            if tab.history_idx == 0 {
                return;
            }
            tab.history_idx -= 1;
            tab.history[tab.history_idx].clone()
        };
        match next_loc {
            TabLocation::Folder(p) => self.navigate_to(p, false, cx),
            TabLocation::RecycleBin => self.open_recycle_bin_tab(false, cx),
        }
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        let next_loc = {
            let tab = self.tab_mut();
            if tab.history_idx + 1 >= tab.history.len() {
                return;
            }
            tab.history_idx += 1;
            tab.history[tab.history_idx].clone()
        };
        match next_loc {
            TabLocation::Folder(p) => self.navigate_to(p, false, cx),
            TabLocation::RecycleBin => self.open_recycle_bin_tab(false, cx),
        }
    }

    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        if self.tab().is_recycle_bin {
            return;
        }
        if let Some(parent) = self.tab().path.parent().map(Path::to_path_buf) {
            self.navigate_to(parent, true, cx);
        }
    }

    pub fn refresh_current(&mut self, cx: &mut Context<Self>) {
        let id = self.tab().id;
        if self.tab().is_recycle_bin {
            self.reload_recycle_bin_for_id(id, cx);
        } else {
            let path = self.tab().path.clone();
            self.dir_cache.invalidate(&path);
            self.bump_thumb_generation();
            self.start_scan_for_tab_id(id, false, cx);
        }
        self.start_sidebar_roots(cx);
    }

    pub fn open_new_tab(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.bump_thumb_generation();
        self.active_pane = PaneId::Left;
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let was_recycle = path.is_none() && self.tabs[self.active_tab].is_recycle_bin;
        let tab = if was_recycle {
            TabState::new_recycle_bin(id, self.tabs[self.active_tab].path.clone())
        } else {
            let target = path.unwrap_or_else(|| self.tabs[self.active_tab].path.clone());
            TabState::new(id, target)
        };
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.rename_state = None;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        self.sort_dismissed_at_pos = None;
        self.settings_open = false;
        self.path_editing = false;
        let query = self.tab().filter_query.clone();
        self.filter_input.update(cx, |i, cx| i.set_text(query, false, cx));
        if was_recycle {
            self.reload_recycle_bin_for_id(id, cx);
        } else {
            self.start_scan_for_tab_id(id, false, cx);
        }
        self.sync_watched_paths();
        cx.notify();
    }

    pub fn switch_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.active_pane = PaneId::Left;
        if index == self.active_tab {
            self.settings_open = false;
            self.sync_preview_for_selection(cx);
            cx.notify();
            return;
        }
        self.bump_thumb_generation();
        self.active_tab = index;
        self.rename_state = None;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        self.sort_dismissed_at_pos = None;
        self.settings_open = false;
        self.path_editing = false;
        let query = self.tab().filter_query.clone();
        self.filter_input.update(cx, |i, cx| i.set_text(query, false, cx));
        if !self.tab().is_recycle_bin {
            self.config.last_path = Some(self.tab().path.clone());
            self.save_config();
        }
        self.sync_preview_for_selection(cx);
        self.sync_watched_paths();
        cx.notify();
    }

    pub fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 {
            self.save_config();
            window.remove_window();
            return;
        }
        if index >= self.tabs.len() {
            return;
        }
        self.tabs[index].scanner.cancel_current();
        self.tabs.remove(index);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if index < self.active_tab {
            self.active_tab -= 1;
        }
        self.rename_state = None;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        self.sort_dismissed_at_pos = None;
        self.settings_open = false;
        self.path_editing = false;
        let query = self.tab().filter_query.clone();
        self.filter_input.update(cx, |i, cx| i.set_text(query, false, cx));
        self.sync_preview_for_selection(cx);
        self.sync_watched_paths();
        cx.notify();
    }

    pub fn apply_filter_query(&mut self, query: String, cx: &mut Context<Self>) {
        let sort_col = self.sort_col();
        let sort_order = self.sort_order();
        let show_hidden = self.config.show_hidden;
        let tab = self.tab_mut();
        if tab.filter_query == query {
            return;
        }
        tab.filter_query = query;
        tab.recompute_filter_sort(sort_col, sort_order, show_hidden);
        self.sync_preview_for_selection(cx);
        cx.notify();
    }

    pub fn clear_filter(&mut self, cx: &mut Context<Self>) {
        self.filter_input.update(cx, |i, cx| i.clear(cx));
        self.apply_filter_query(String::new(), cx);
    }

    pub fn set_sort(&mut self, col: SortColumn, cx: &mut Context<Self>) {
        let current_col = self.sort_col();
        let next_order = if current_col == col {
            self.sort_order().toggled()
        } else {
            SortOrder::Asc
        };
        self.config.sort_col = col.into();
        self.config.sort_order = next_order.into();
        self.save_config();
        let show_hidden = self.config.show_hidden;
        for tab in &mut self.tabs {
            tab.recompute_filter_sort(col, next_order, show_hidden);
        }
        self.right_pane
            .recompute_filter_sort(col, next_order, show_hidden);
        self.sort_menu_open = false;
        self.sort_dismissed_at_pos = None;
        cx.notify();
    }

    pub fn set_sort_column(&mut self, col: SortColumn, cx: &mut Context<Self>) {
        if self.sort_col() == col {
            return;
        }
        let order = self.sort_order();
        self.config.sort_col = col.into();
        self.save_config();
        let show_hidden = self.config.show_hidden;
        for tab in &mut self.tabs {
            tab.recompute_filter_sort(col, order, show_hidden);
        }
        self.right_pane.recompute_filter_sort(col, order, show_hidden);
        cx.notify();
    }

    pub fn set_sort_order(&mut self, order: SortOrder, cx: &mut Context<Self>) {
        if self.sort_order() == order {
            return;
        }
        let col = self.sort_col();
        self.config.sort_order = order.into();
        self.save_config();
        let show_hidden = self.config.show_hidden;
        for tab in &mut self.tabs {
            tab.recompute_filter_sort(col, order, show_hidden);
        }
        self.right_pane.recompute_filter_sort(col, order, show_hidden);
        cx.notify();
    }

    pub fn handle_launch_target(
        &mut self,
        target: LaunchTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        self.settings_open = false;
        self.path_editing = false;
        self.rename_state = None;

        let select_name = target
            .select_item
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty());

        let dir_norm = normalize_cmp_path(&target.dir);
        if let Some(existing_ix) = self
            .tabs
            .iter()
            .position(|t| !t.is_recycle_bin && normalize_cmp_path(&t.path) == dir_norm)
        {
            self.switch_tab(existing_ix, cx);
            if let Some(name) = select_name {
                let is_grid = self.config.view_mode == ViewMode::Grid;
                let grid_cols = self.grid_cols(self.last_viewport_w);
                let sort_col = self.sort_col();
                let sort_order = self.sort_order();
                let show_hidden = self.config.show_hidden;
                let mut selected_now = false;
                if !self.tab().scan_loading && !self.tab().entries.is_empty() {
                    let needs_clear = !self.tab().filter_query.is_empty()
                        && !self.tab().filtered_indices.iter().any(|&idx| {
                            self.tab().entries[idx as usize]
                                .name
                                .as_str()
                                .eq_ignore_ascii_case(&name)
                        });
                    if needs_clear {
                        let tab = self.tab_mut();
                        tab.filter_query.clear();
                        tab.recompute_filter_sort(sort_col, sort_order, show_hidden);
                        self.filter_input.update(cx, |i, cx| i.set_text("", false, cx));
                    }
                    let tab = self.tab_mut();
                    if let Some((vis_ix, &entry_idx)) =
                        tab.filtered_indices.iter().enumerate().find(|(_, &idx)| {
                            tab.entries[idx as usize]
                                .name
                                .as_str()
                                .eq_ignore_ascii_case(&name)
                        })
                    {
                        tab.selected.clear();
                        tab.selected.insert(entry_idx);
                        tab.anchor_vis = Some(vis_ix);
                        tab.focused_vis = Some(vis_ix);
                        let scroll_ix = if is_grid { vis_ix / grid_cols } else { vis_ix };
                        tab.scroll_handle
                            .scroll_to_item(scroll_ix, ScrollStrategy::Center);
                        selected_now = true;
                    }
                }
                if selected_now {
                    self.sync_preview_for_selection(cx);
                } else {
                    let tab = self.tab_mut();
                    tab.pending_select_name = Some((name, false));
                    let tab_id = tab.id;
                    self.dir_cache.invalidate(&target.dir);
                    self.start_scan_for_tab_id(tab_id, true, cx);
                }
            }
        } else {
            self.open_new_tab(Some(target.dir), cx);
            if let Some(name) = select_name {
                self.tab_mut().pending_select_name = Some((name, false));
            }
        }

        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        self.sort_menu_open = false;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        if self.properties_modal.is_some() {
            self.close_properties_modal(None, cx);
        }
        self.rename_state = None;
        self.path_editing = false;
        if self.settings_open {
            self.refresh_default_fm_status(cx);
        }
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings_open {
            return;
        }
        self.settings_open = false;
        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub fn toggle_preview_pane(&mut self, cx: &mut Context<Self>) {
        self.config.preview_open = !self.config.preview_open;
        self.save_config();
        if self.config.preview_open {
            self.sync_preview_for_selection(cx);
        } else {
            self.preview_handle.cancel_current();
        }
        cx.notify();
    }

    pub fn toggle_show_list_thumbnails(&mut self, cx: &mut Context<Self>) {
        self.config.show_list_thumbnails = !self.config.show_list_thumbnails;
        self.save_config();
        cx.notify();
    }

    pub fn toggle_check_updates_on_startup(&mut self, cx: &mut Context<Self>) {
        self.config.check_updates_on_startup = !self.config.check_updates_on_startup;
        self.save_config();
        cx.notify();
    }

    pub fn open_settings_at_updates(&mut self, cx: &mut Context<Self>) {
        self.settings_open = true;
        self.sort_menu_open = false;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        if self.properties_modal.is_some() {
            self.close_properties_modal(None, cx);
        }
        self.rename_state = None;
        self.path_editing = false;
        self.settings_scroll_handle.scroll_to_bottom();
        self.refresh_default_fm_status(cx);
        cx.notify();
    }

    pub fn refresh_default_fm_status(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = flume::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("oxidir-default-fm-status".into())
            .spawn(move || {
                let _ = tx.send(get_default_file_manager_status());
            });
        if spawned.is_err() {
            return;
        }
        cx.spawn(async move |this, cx| {
            if let Ok(status) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    if !app.default_fm_busy {
                        app.default_fm_status = Some(status);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn set_default_file_manager(&mut self, cx: &mut Context<Self>) {
        if self.default_fm_busy {
            return;
        }
        self.default_fm_busy = true;
        self.default_fm_error = None;
        cx.notify();

        let (tx, rx) = flume::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("oxidir-default-fm-set".into())
            .spawn(move || {
                let _ = tx.send(set_as_default_file_manager());
            });
        if let Err(err) = spawned {
            self.default_fm_busy = false;
            self.default_fm_error = Some(format!("Could not start registration worker: {err}"));
            cx.notify();
            return;
        }

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    app.default_fm_busy = false;
                    match res {
                        Ok(status) => {
                            app.default_fm_status = Some(status);
                            app.default_fm_error = None;
                            app.show_status_toast("OxiDIR set as default file manager", cx);
                        }
                        Err(err) => {
                            app.default_fm_error = Some(err);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn restore_default_file_manager(&mut self, cx: &mut Context<Self>) {
        if self.default_fm_busy {
            return;
        }
        self.default_fm_busy = true;
        self.default_fm_error = None;
        cx.notify();

        let (tx, rx) = flume::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("oxidir-default-fm-restore".into())
            .spawn(move || {
                let _ = tx.send(restore_windows_explorer_default());
            });
        if let Err(err) = spawned {
            self.default_fm_busy = false;
            self.default_fm_error = Some(format!("Could not start restore worker: {err}"));
            cx.notify();
            return;
        }

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    app.default_fm_busy = false;
                    match res {
                        Ok(status) => {
                            app.default_fm_status = Some(status);
                            app.default_fm_error = None;
                            app.show_status_toast("Restored Windows Explorer as default", cx);
                        }
                        Err(err) => {
                            app.default_fm_error = Some(err);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn check_for_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if matches!(
            self.update_state,
            UpdateUiState::Checking
                | UpdateUiState::Downloading { .. }
                | UpdateUiState::Verifying { .. }
                | UpdateUiState::Applying { .. }
        ) {
            return;
        }
        self.update_check_gen = self.update_check_gen.saturating_add(1);
        let gen = self.update_check_gen;
        if manual {
            self.update_state = UpdateUiState::Checking;
            cx.notify();
        }
        let rx = check_for_updates_async(manual);
        cx.spawn(async move |this, cx| {
            let outcome = rx.recv_async().await;
            let _ = this.update(cx, |app, cx| {
                if app.update_check_gen != gen {
                    return;
                }
                match outcome {
                    Ok(UpdateCheckOutcome::Available(info)) => {
                        app.update_state = UpdateUiState::Available(info);
                    }
                    Ok(UpdateCheckOutcome::UpToDate) => {
                        if manual {
                            app.update_state = UpdateUiState::UpToDate;
                            app.show_status_toast("OxiDIR is up to date", cx);
                        } else {
                            app.update_state = UpdateUiState::Idle;
                        }
                    }
                    Ok(UpdateCheckOutcome::OfflineOrSkipped) => {
                        if manual {
                            app.update_state = UpdateUiState::Error(
                                "Offline — unable to reach GitHub Releases".into(),
                            );
                        } else {
                            app.update_state = UpdateUiState::Idle;
                        }
                    }
                    Ok(UpdateCheckOutcome::Error(err)) => {
                        if manual {
                            app.update_state = UpdateUiState::Error(err);
                        } else {
                            app.update_state = UpdateUiState::Idle;
                        }
                    }
                    Err(_) => {
                        if manual {
                            app.update_state = UpdateUiState::Error("Update check failed".into());
                        } else {
                            app.update_state = UpdateUiState::Idle;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_install_update(&mut self, info: UpdateInfo, cx: &mut Context<Self>) {
        if matches!(
            self.update_state,
            UpdateUiState::Downloading { .. }
                | UpdateUiState::Verifying { .. }
                | UpdateUiState::Applying { .. }
        ) {
            return;
        }
        self.update_check_gen = self.update_check_gen.saturating_add(1);
        let version = info.version.clone();
        self.update_state = UpdateUiState::Downloading {
            version: version.clone(),
            bytes_done: 0,
            total_bytes: 0,
        };
        cx.notify();

        self.save_config();
        let rx = download_and_apply_update_async(info);
        cx.spawn(async move |this, cx| {
            let mut finished = false;
            while let Ok(ev) = rx.recv_async().await {
                let mut should_quit = false;
                let updated = this.update(cx, |app, cx| {
                    match ev {
                        UpdateInstallEvent::Downloading {
                            bytes_done,
                            total_bytes,
                        } => {
                            app.update_state = UpdateUiState::Downloading {
                                version: version.clone(),
                                bytes_done,
                                total_bytes,
                            };
                        }
                        UpdateInstallEvent::Verifying => {
                            app.update_state = UpdateUiState::Verifying {
                                version: version.clone(),
                            };
                        }
                        UpdateInstallEvent::Applying => {
                            app.update_state = UpdateUiState::Applying {
                                version: version.clone(),
                            };
                        }
                        UpdateInstallEvent::ReadyToExit => {
                            finished = true;
                            should_quit = true;
                            cx.quit();
                        }
                        UpdateInstallEvent::Error(err) => {
                            finished = true;
                            app.update_state = UpdateUiState::Error(err);
                        }
                    }
                    cx.notify();
                });
                if updated.is_err() || should_quit {
                    break;
                }
            }
            if !finished {
                let _ = this.update(cx, |app, cx| {
                    app.update_state =
                        UpdateUiState::Error("Update installer stopped unexpectedly".into());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn open_config_folder(&mut self, cx: &mut Context<Self>) {
        let dir = AppConfig::config_path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .or_else(|| {
                std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("OxiDIR"))
            });
        if let Some(dir) = dir {
            let _ = std::fs::create_dir_all(&dir);
            self.navigate_to(dir, true, cx);
        }
    }

    pub fn toggle_show_hidden(&mut self, cx: &mut Context<Self>) {
        self.config.show_hidden = !self.config.show_hidden;
        self.save_config();
        let sort_col = self.sort_col();
        let sort_order = self.sort_order();
        let show_hidden = self.config.show_hidden;
        for tab in &mut self.tabs {
            tab.recompute_filter_sort(sort_col, sort_order, show_hidden);
        }
        self.right_pane
            .recompute_filter_sort(sort_col, sort_order, show_hidden);
        self.sync_preview_for_selection(cx);
        cx.notify();
    }

    pub fn begin_path_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.tab().path.to_string_lossy().into_owned();
        self.path_editing = true;
        self.sort_menu_open = false;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.path_input.update(cx, |i, cx| {
            i.set_text(current, true, cx);
        });
        window.focus(&self.path_input.focus_handle(cx));
        cx.notify();
    }

    pub fn commit_path_edit(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.path_editing = false;
        window.focus(&self.focus_handle);
        if !raw.is_empty() {
            let p = PathBuf::from(raw);
            self.navigate_to(p, true, cx);
        } else {
            cx.notify();
        }
    }

    pub fn selected_paths_in_pane(&self, pane: PaneId) -> Vec<PathBuf> {
        let tab = self.pane(pane);
        tab.filtered_indices
            .iter()
            .filter(|idx| tab.selected.contains(idx))
            .map(|&idx| tab.entries_path.join(tab.entries[idx as usize].name.as_str()))
            .collect()
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected_paths_in_pane(self.current_pane())
    }

    pub fn selected_total_bytes(&self) -> u64 {
        let tab = self.tab();
        tab.selected
            .iter()
            .filter_map(|&idx| tab.entries.get(idx as usize))
            .filter(|e| !e.is_dir())
            .map(|e| e.size)
            .sum()
    }

    pub fn single_selected_entry(&self) -> Option<(u32, &FileEntry)> {
        let tab = self.tab();
        if tab.selected.len() != 1 {
            return None;
        }
        let &idx = tab.selected.iter().next()?;
        tab.entries.get(idx as usize).map(|e| (idx, e))
    }

    pub fn select_row_in_pane(
        &mut self,
        pane: PaneId,
        vis_ix: usize,
        ctrl: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        self.set_active_pane(pane, cx);
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        let tab = self.pane_mut(pane);
        let Some(&entry_idx) = tab.filtered_indices.get(vis_ix) else {
            return;
        };

        if shift {
            let anchor = tab
                .anchor_vis
                .unwrap_or(vis_ix)
                .min(tab.filtered_indices.len().saturating_sub(1));
            let (lo, hi) = if anchor <= vis_ix {
                (anchor, vis_ix)
            } else {
                (vis_ix, anchor)
            };
            if !ctrl {
                tab.selected.clear();
            }
            for i in lo..=hi {
                tab.selected.insert(tab.filtered_indices[i]);
            }
            tab.focused_vis = Some(vis_ix);
        } else if ctrl {
            if tab.selected.contains(&entry_idx) {
                tab.selected.remove(&entry_idx);
            } else {
                tab.selected.insert(entry_idx);
            }
            tab.anchor_vis = Some(vis_ix);
            tab.focused_vis = Some(vis_ix);
        } else {
            tab.selected.clear();
            tab.selected.insert(entry_idx);
            tab.anchor_vis = Some(vis_ix);
            tab.focused_vis = Some(vis_ix);
        }

        self.sync_preview_for_selection(cx);
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        tab.selected.clear();
        for &idx in &tab.filtered_indices {
            tab.selected.insert(idx);
        }
        if !tab.filtered_indices.is_empty() && tab.focused_vis.is_none() {
            tab.focused_vis = Some(0);
        }
        self.sync_preview_for_selection(cx);
        cx.notify();
    }

    pub fn move_selection_to(&mut self, next_vis: usize, cx: &mut Context<Self>) {
        let is_grid = self.config.view_mode == ViewMode::Grid;
        let cols = if is_grid {
            self.grid_cols(self.last_viewport_w)
        } else {
            1
        };
        let tab = self.tab_mut();
        let Some(&entry_idx) = tab.filtered_indices.get(next_vis) else {
            return;
        };
        tab.selected.clear();
        tab.selected.insert(entry_idx);
        tab.anchor_vis = Some(next_vis);
        tab.focused_vis = Some(next_vis);
        let scroll_ix = if is_grid { next_vis / cols } else { next_vis };
        tab.scroll_handle
            .scroll_to_item(scroll_ix, ScrollStrategy::Top);
        self.sync_preview_for_selection(cx);
        cx.notify();
    }

    pub fn open_entry_in_pane(&mut self, pane: PaneId, entry_idx: u32, cx: &mut Context<Self>) {
        self.set_active_pane(pane, cx);
        let (is_dir, target) = {
            let tab = self.pane(pane);
            let Some(entry) = tab.entries.get(entry_idx as usize) else {
                return;
            };
            (
                entry.is_dir(),
                tab.entries_path.join(entry.name.as_str()),
            )
        };
        if is_dir {
            self.navigate_to(target, true, cx);
        } else if let Err(e) = open_item(&target) {
            self.op_error = Some(e.to_string());
            cx.notify();
        }
    }

    pub fn open_entry(&mut self, entry_idx: u32, cx: &mut Context<Self>) {
        self.open_entry_in_pane(self.current_pane(), entry_idx, cx);
    }

    pub fn begin_rename_entry(&mut self, entry_idx: u32, cx: &mut Context<Self>) {
        let tab = self.tab();
        let Some(entry) = tab.entries.get(entry_idx as usize) else {
            return;
        };
        let tab_id = tab.id;
        let path = tab.entries_path.join(entry.name.as_str());
        let name = entry.name.to_string();
        let is_dir = entry.is_dir();

        self.rename_state = Some(RenameState {
            tab_id,
            path,
            entry_idx,
            error: None,
        });
        self.rename_input.update(cx, |i, cx| {
            i.set_text_and_select_stem(name, is_dir, cx);
        });
        self.pending_focus = Some(PendingFocus::RenameInput);
        cx.notify();
    }

    pub fn commit_rename(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.rename_state.as_mut() else {
            return;
        };
        let new_name = raw.trim();
        let current_name = state
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if new_name == current_name {
            self.rename_state = None;
            window.focus(&self.focus_handle);
            cx.notify();
            return;
        }
        if let Err(err) = validate_file_name(new_name) {
            state.error = Some(err);
            cx.notify();
            return;
        }
        let tab_id = state.tab_id;
        let path = state.path.clone();
        let new_name_owned = new_name.to_string();
        if let Some(tab) = self.tab_by_id_mut(tab_id) {
            tab.pending_select_name = Some((new_name_owned.clone(), false));
        }
        self.rename_state = None;
        window.focus(&self.focus_handle);
        self.submit_file_op(FileOpRequest::Rename {
            path,
            new_name: new_name_owned,
        });
        cx.notify();
    }

    pub fn copy_selected(&mut self, is_cut: bool, cx: &mut Context<Self>) {
        self.context_menu = None;
        let paths = self.selected_paths();
        if paths.is_empty() {
            cx.notify();
            return;
        }
        let count = paths.len();
        self.clipboard = Some(FileClipboard { paths, is_cut });
        self.show_status_toast(
            if is_cut {
                format!("Cut {count} {}", if count == 1 { "item" } else { "items" })
            } else {
                format!("Copied {count} {}", if count == 1 { "item" } else { "items" })
            },
            cx,
        );
    }

    pub fn paste_into_current(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        if self.tab().is_recycle_bin {
            cx.notify();
            return;
        }
        let Some(clip) = self.clipboard.clone() else {
            cx.notify();
            return;
        };
        let dest_dir = self.tab().path.clone();
        let req = if clip.is_cut {
            self.clipboard = None;
            FileOpRequest::Move {
                sources: clip.paths,
                dest_dir,
            }
        } else {
            FileOpRequest::Copy {
                sources: clip.paths,
                dest_dir,
            }
        };
        self.submit_file_op(req);
        cx.notify();
    }

    pub fn create_new_folder(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        if self.tab().is_recycle_bin {
            cx.notify();
            return;
        }
        self.settings_open = false;
        if !self.tab().filter_query.is_empty() {
            self.clear_filter(cx);
        }
        let parent_dir = self.tab().path.clone();
        self.submit_file_op(FileOpRequest::CreateFolder {
            parent_dir,
            name: None,
        });
        cx.notify();
    }

    pub fn delete_selected_to_recycle_bin(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        let targets = self.selected_paths();
        if targets.is_empty() {
            cx.notify();
            return;
        }
        self.submit_file_op(FileOpRequest::DeleteToRecycleBin { targets });
        cx.notify();
    }

    pub fn handle_drop_to_folder(
        &mut self,
        dragged: &DraggedFiles,
        dest_dir: PathBuf,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_drop_paths_to_folder(&dragged.paths, dest_dir, window, cx);
    }

    pub fn handle_drop_paths_to_folder(
        &mut self,
        paths: &[PathBuf],
        dest_dir: PathBuf,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        if paths
            .iter()
            .any(|src| is_self_or_descendant(src, &dest_dir))
        {
            self.op_error = Some("Cannot move or copy a folder into itself or a subfolder.".into());
            cx.notify();
            return;
        }

        let force_copy = window.modifiers().control || is_ctrl_down();
        let mut copy_sources = Vec::new();
        let mut move_sources = Vec::new();
        let dest_norm = normalize_cmp_path(&dest_dir);

        for src in paths {
            if force_copy || !same_volume(src, &dest_dir) {
                copy_sources.push(src.clone());
            } else {
                let same_parent = src
                    .parent()
                    .is_some_and(|p| normalize_cmp_path(p) == dest_norm);
                if !same_parent {
                    move_sources.push(src.clone());
                }
            }
        }

        if !copy_sources.is_empty() {
            self.submit_file_op(FileOpRequest::Copy {
                sources: copy_sources,
                dest_dir: dest_dir.clone(),
            });
        }
        if !move_sources.is_empty() {
            self.submit_file_op(FileOpRequest::Move {
                sources: move_sources,
                dest_dir,
            });
        }
        cx.notify();
    }

    pub fn handle_drop_to_recycle_bin(&mut self, dragged: &DraggedFiles, cx: &mut Context<Self>) {
        self.handle_drop_paths_to_recycle_bin(&dragged.paths, cx);
    }

    pub fn handle_drop_paths_to_recycle_bin(
        &mut self,
        paths: &[PathBuf],
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        self.submit_file_op(FileOpRequest::DeleteToRecycleBin {
            targets: paths.to_vec(),
        });
        cx.notify();
    }

    pub fn copy_paths_to_clipboard(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let text = paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied_path_feedback = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            Timer::after(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |app, cx| {
                app.copied_path_feedback = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn copy_path_to_clipboard(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.copy_paths_to_clipboard(&[path.to_path_buf()], cx);
    }

    pub fn sync_preview_for_selection(&mut self, cx: &mut Context<Self>) {
        if !self.config.preview_open {
            return;
        }
        let Some((_, entry)) = self.single_selected_entry().map(|(i, e)| (i, e.clone())) else {
            self.preview_handle.cancel_current();
            self.preview_path = None;
            self.preview_entry = None;
            self.preview_loading = false;
            self.preview_data = None;
            if let Some(old) = self.preview_image.take() {
                Self::drop_image_safe(old, cx);
            }
            return;
        };

        let path = self.tab().entries_path.join(entry.name.as_str());
        if self.preview_path.as_ref() == Some(&path) && !self.preview_loading {
            self.preview_entry = Some(entry);
            return;
        }

        if let Some(old) = self.preview_image.take() {
            Self::drop_image_safe(old, cx);
        }
        self.preview_path = Some(path.clone());
        self.preview_entry = Some(entry.clone());
        self.preview_data = None;
        self.preview_loading = true;

        let (gen, rx) = self
            .preview_handle
            .request(path, entry.size, entry.category);
        self.preview_gen = gen;

        cx.spawn(async move |this, cx| {
            if let Ok(result) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    app.handle_preview_result(result, cx);
                });
            }
        })
        .detach();
    }

    fn handle_preview_result(&mut self, result: PreviewResult, cx: &mut Context<Self>) {
        if result.generation != self.preview_gen {
            return;
        }
        self.preview_loading = false;
        if let Some(old) = self.preview_image.take() {
            Self::drop_image_safe(old, cx);
        }
        match result.data {
            PreviewData::Image(thumb) => {
                let raw = Arc::unwrap_or_clone(thumb.bgra_pixels);
                if let Some(buf) = RgbaImage::from_raw(thumb.width, thumb.height, raw) {
                    let frame = Frame::new(buf);
                    let render_img = Arc::new(RenderImage::new([frame]));
                    self.preview_image = Some(render_img);
                }
                self.preview_data = Some(PreviewThumbMetaShim::with_dims(
                    thumb.width,
                    thumb.height,
                    thumb.orig_w,
                    thumb.orig_h,
                ));
            }
            other => {
                self.preview_data = Some(other);
            }
        }
        cx.notify();
    }

    pub fn reveal_in_explorer(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.context_menu = None;
        if let Err(e) = open_in_explorer(path) {
            self.op_error = Some(e.to_string());
            cx.notify();
        }
    }

    pub fn open_folder_in_explorer(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.context_menu = None;
        if let Err(e) = open_item(path) {
            self.op_error = Some(e.to_string());
            cx.notify();
        }
    }

    pub fn open_portable_device_item(
        &mut self,
        parsing_name: String,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        let (tx, rx) = flume::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("oxidir-open-device".into())
            .spawn(move || {
                let _ = tx.send(open_portable_device(&parsing_name));
            });
        if let Err(err) = spawned {
            self.op_error = Some(format!("Could not open {name}: {err}"));
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| match res {
                    Ok(()) => {
                        app.show_status_toast(format!("Opened {name} in File Explorer"), cx);
                    }
                    Err(err) => {
                        app.op_error = Some(err);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn open_with_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.op_error = None;
        let rx = open_with_dialog_async(path.to_path_buf());
        cx.spawn(async move |this, cx| {
            if let Ok(Err(e)) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    app.op_error = Some(e);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn show_properties_for_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.show_properties_for_paths(vec![path.to_path_buf()], cx);
    }

    pub fn show_properties_for_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        self.rename_state = None;
        self.path_editing = false;
        self.command_palette = None;
        self.batch_rename = None;
        if let Some(prev) = self.duplicate_finder.take() {
            prev.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(mut prev_ql) = self.quick_look.take() {
            self.quick_look_handle.cancel_current();
            if let Some(img) = prev_ql.image.take() {
                Self::drop_image_safe(img, cx);
            }
        }
        self.cancel_properties_modal_workers();

        self.properties_modal_gen = self.properties_modal_gen.wrapping_add(1);
        let gen = self.properties_modal_gen;
        let t = self.theme;
        let z = self.zoom_scale();
        let app_weak = cx.weak_entity();

        let name_input = cx.new(|cx| {
            let mut inp = ChalzInput::new(cx, "Name...");
            inp.set_colors(
                t.text_primary,
                t.text_muted,
                t.surface_selected,
                t.accent_primary,
            );
            inp.set_text_size(px(14.0 * z));
            let w_chg = app_weak.clone();
            inp.on_change(move |text, cx| {
                let next = text.to_string();
                let _ = w_chg.update(cx, |app, cx| {
                    if let Some(pm) = app
                        .properties_modal
                        .as_mut()
                        .filter(|pm| pm.generation == gen)
                    {
                        pm.name_draft = next;
                        pm.apply_error = None;
                        cx.notify();
                    }
                });
            });
            let w_sub = app_weak;
            inp.on_submit(move |_, window, cx| {
                let _ = w_sub.update(cx, |app, cx| {
                    app.apply_properties_modal(true, Some(window), cx);
                });
            });
            inp
        });

        self.properties_modal = Some(PropertiesModalState {
            generation: gen,
            paths: paths.clone(),
            loading: true,
            error: None,
            props: None,
            name_input,
            name_draft: String::new(),
            size_loading: false,
            size_cancel: Arc::new(AtomicBool::new(false)),
            size_bytes: 0,
            size_on_disk_bytes: 0,
            contains_files: 0,
            contains_folders: 0,
            size_skipped_errors: 0,
            readonly_draft: None,
            hidden_draft: None,
            applying: false,
            apply_error: None,
            hash_loading: false,
            hash_cancel: Arc::new(AtomicBool::new(false)),
            sha256: None,
            hash_error: None,
            scroll_handle: ScrollHandle::new(),
        });
        cx.notify();

        self.spawn_properties_load(gen, paths, cx);
    }

    fn cancel_properties_modal_workers(&mut self) {
        self.pending_properties_rename = None;
        if let Some(prev) = self.properties_modal.take() {
            prev.size_cancel.store(true, Ordering::Relaxed);
            prev.hash_cancel.store(true, Ordering::Relaxed);
        }
    }

    fn spawn_properties_load(
        &self,
        gen: u64,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let rx = load_properties_async(paths);
        cx.spawn(async move |this, cx| {
            let Ok(res) = rx.recv_async().await else {
                return;
            };
            let mut size_task: Option<(Vec<PathBuf>, Arc<AtomicBool>)> = None;
            let _ = this.update(cx, |app, cx| {
                let Some(pm) = app
                    .properties_modal
                    .as_mut()
                    .filter(|pm| pm.generation == gen)
                else {
                    return;
                };
                pm.loading = false;
                match res {
                    Ok(props) => {
                        pm.error = None;
                        pm.size_bytes = props.size_bytes;
                        pm.size_on_disk_bytes = props.size_on_disk_bytes;
                        pm.contains_files = props.contains_files;
                        pm.contains_folders = props.contains_folders;
                        pm.size_skipped_errors = 0;
                        pm.readonly_draft = props.readonly;
                        pm.hidden_draft = props.hidden;
                        pm.name_draft = props.display_name.clone();
                        let name_input = pm.name_input.clone();
                        let display_name = props.display_name.clone();
                        let can_rename = props.can_rename;
                        if props.needs_recursive_size {
                            pm.size_loading = true;
                            size_task = Some((props.paths.clone(), Arc::clone(&pm.size_cancel)));
                        } else {
                            pm.size_loading = false;
                        }
                        pm.props = Some(props);
                        if can_rename {
                            name_input.update(cx, |inp, cx| {
                                inp.set_text(display_name, false, cx);
                            });
                        }
                    }
                    Err(msg) => {
                        pm.error = Some(msg);
                        pm.size_loading = false;
                    }
                }
                cx.notify();
            });

            if let Some((size_paths, size_cancel)) = size_task {
                let size_rx = compute_properties_size_async(size_paths, size_cancel);
                while let Ok(ev) = size_rx.recv_async().await {
                    let mut should_stop = false;
                    let updated = this.update(cx, |app, cx| {
                        let Some(pm) = app
                            .properties_modal
                            .as_mut()
                            .filter(|pm| pm.generation == gen)
                        else {
                            should_stop = true;
                            return;
                        };
                        match ev {
                            PropertiesSizeEvent::Progress {
                                size_bytes,
                                size_on_disk_bytes,
                                file_count,
                                dir_count,
                            } => {
                                pm.size_bytes = size_bytes;
                                pm.size_on_disk_bytes = size_on_disk_bytes;
                                pm.contains_files = file_count;
                                pm.contains_folders = dir_count;
                            }
                            PropertiesSizeEvent::Complete {
                                size_bytes,
                                size_on_disk_bytes,
                                file_count,
                                dir_count,
                                skipped_errors,
                                skipped_reparse_points: _,
                            } => {
                                pm.size_bytes = size_bytes;
                                pm.size_on_disk_bytes = size_on_disk_bytes;
                                pm.contains_files = file_count;
                                pm.contains_folders = dir_count;
                                pm.size_skipped_errors = skipped_errors;
                                pm.size_loading = false;
                                should_stop = true;
                            }
                            PropertiesSizeEvent::Error(_) => {
                                pm.size_loading = false;
                                should_stop = true;
                            }
                        }
                        cx.notify();
                    });
                    if updated.is_err() || should_stop {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn reload_properties_after_rename(
        &mut self,
        gen: u64,
        new_path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(pm) = self
            .properties_modal
            .as_mut()
            .filter(|pm| pm.generation == gen)
        else {
            return;
        };
        pm.size_cancel.store(true, Ordering::Relaxed);
        pm.hash_cancel.store(true, Ordering::Relaxed);
        pm.size_cancel = Arc::new(AtomicBool::new(false));
        pm.hash_cancel = Arc::new(AtomicBool::new(false));
        pm.paths = vec![new_path.clone()];
        pm.applying = false;
        pm.apply_error = None;
        pm.hash_loading = false;
        pm.sha256 = None;
        pm.hash_error = None;
        pm.size_loading = false;
        cx.notify();
        self.spawn_properties_load(gen, vec![new_path], cx);
    }

    pub fn close_properties_modal(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.properties_modal_gen = self.properties_modal_gen.wrapping_add(1);
        self.cancel_properties_modal_workers();
        if let Some(w) = window {
            w.focus(&self.focus_handle);
        } else {
            self.pending_focus = Some(PendingFocus::AppRoot);
        }
        cx.notify();
    }

    pub fn toggle_properties_readonly(&mut self, cx: &mut Context<Self>) {
        let Some(pm) = self.properties_modal.as_mut() else {
            return;
        };
        if pm.applying {
            return;
        }
        let initial = pm.props.as_ref().and_then(|p| p.readonly);
        pm.readonly_draft = cycle_tristate_attr(pm.readonly_draft, initial);
        pm.apply_error = None;
        cx.notify();
    }

    pub fn toggle_properties_hidden(&mut self, cx: &mut Context<Self>) {
        let Some(pm) = self.properties_modal.as_mut() else {
            return;
        };
        if pm.applying {
            return;
        }
        let initial = pm.props.as_ref().and_then(|p| p.hidden);
        pm.hidden_draft = cycle_tristate_attr(pm.hidden_draft, initial);
        pm.apply_error = None;
        cx.notify();
    }

    pub fn copy_properties_location(&mut self, cx: &mut Context<Self>) {
        let Some(loc) = self
            .properties_modal
            .as_ref()
            .and_then(|pm| pm.props.as_ref())
            .map(|p| p.location.clone())
        else {
            return;
        };
        self.copy_path_to_clipboard(Path::new(&loc), cx);
        self.show_status_toast("Copied location to clipboard", cx);
    }

    pub fn start_properties_sha256(&mut self, cx: &mut Context<Self>) {
        let Some(pm) = self.properties_modal.as_mut() else {
            return;
        };
        if pm.hash_loading {
            return;
        }
        let Some(path) = pm
            .props
            .as_ref()
            .filter(|p| p.can_hash)
            .and_then(|p| p.paths.first().cloned())
        else {
            return;
        };
        pm.hash_cancel.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        pm.hash_cancel = Arc::clone(&cancel);
        pm.hash_loading = true;
        pm.hash_error = None;
        pm.sha256 = None;
        let gen = pm.generation;
        let rx = compute_file_sha256_async(path, cancel);
        cx.notify();

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    let Some(pm) = app
                        .properties_modal
                        .as_mut()
                        .filter(|pm| pm.generation == gen)
                    else {
                        return;
                    };
                    pm.hash_loading = false;
                    match res {
                        Ok(hash) => {
                            pm.sha256 = Some(hash);
                            pm.hash_error = None;
                        }
                        Err(msg) => {
                            pm.hash_error = Some(msg);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn copy_properties_sha256(&mut self, cx: &mut Context<Self>) {
        let Some(hash) = self
            .properties_modal
            .as_ref()
            .and_then(|pm| pm.sha256.clone())
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(hash));
        self.show_status_toast("Copied SHA-256 to clipboard", cx);
    }

    pub fn open_legacy_windows_properties(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.properties_modal.as_ref().and_then(|pm| {
            pm.props
                .as_ref()
                .and_then(|p| p.paths.first().cloned())
                .or_else(|| pm.paths.first().cloned())
        }) else {
            return;
        };
        if let Err(err) = show_properties_dialog(&path) {
            if let Some(pm) = self.properties_modal.as_mut() {
                pm.apply_error = Some(err);
                cx.notify();
            }
        }
    }

    pub fn apply_properties_modal(
        &mut self,
        close_on_done: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let (
            gen,
            applying,
            props,
            name_draft,
            readonly_draft,
            hidden_draft,
        ) = {
            let Some(pm) = self.properties_modal.as_ref() else {
                return;
            };
            let Some(props) = pm.props.clone() else {
                if close_on_done {
                    self.close_properties_modal(window, cx);
                }
                return;
            };
            (
                pm.generation,
                pm.applying,
                props,
                pm.name_draft.clone(),
                pm.readonly_draft,
                pm.hidden_draft,
            )
        };
        if applying {
            return;
        }

        let name_changed = props.can_rename && name_draft != props.display_name;
        let readonly_changed =
            props.can_edit_attributes && readonly_draft != props.readonly;
        let hidden_changed = props.can_edit_attributes && hidden_draft != props.hidden;
        let attrs_changed = readonly_changed || hidden_changed;

        if !name_changed && !attrs_changed {
            if close_on_done {
                self.close_properties_modal(window, cx);
            }
            return;
        }

        if name_changed {
            if let Err(err) = validate_file_name(&name_draft) {
                if let Some(pm) = self.properties_modal.as_mut() {
                    pm.apply_error = Some(err);
                    cx.notify();
                }
                return;
            }
        }

        if let Some(pm) = self.properties_modal.as_mut() {
            pm.applying = true;
            pm.apply_error = None;
        }
        cx.notify();

        if attrs_changed {
            let update = AttributeUpdate {
                readonly: readonly_changed.then_some(readonly_draft).flatten(),
                hidden: hidden_changed.then_some(hidden_draft).flatten(),
            };
            let attr_paths = props.paths.clone();
            let rename_target = name_changed.then(|| (props.paths[0].clone(), name_draft));
            let rx = apply_attributes_async(attr_paths.clone(), update);
            cx.spawn(async move |this, cx| {
                let Ok(res) = rx.recv_async().await else {
                    return;
                };
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(_) => {
                            app.refresh_folders_for_paths(&attr_paths, cx);
                            if let Some(pm) = app
                                .properties_modal
                                .as_mut()
                                .filter(|pm| pm.generation == gen)
                            {
                                if let Some(p) = pm.props.as_mut() {
                                    if readonly_changed {
                                        p.readonly = readonly_draft;
                                    }
                                    if hidden_changed {
                                        p.hidden = hidden_draft;
                                    }
                                }
                                if let Some((old_path, new_name)) = rename_target {
                                    app.submit_properties_rename(
                                        gen,
                                        old_path,
                                        new_name,
                                        close_on_done,
                                        cx,
                                    );
                                } else if close_on_done {
                                    app.close_properties_modal(None, cx);
                                    app.show_status_toast("Properties updated", cx);
                                } else {
                                    pm.applying = false;
                                    app.show_status_toast("Properties updated", cx);
                                    cx.notify();
                                }
                            }
                        }
                        Err(msg) => {
                            if let Some(pm) = app
                                .properties_modal
                                .as_mut()
                                .filter(|pm| pm.generation == gen)
                            {
                                pm.applying = false;
                                pm.apply_error = Some(msg);
                                cx.notify();
                            }
                        }
                    }
                });
            })
            .detach();
        } else if name_changed {
            self.submit_properties_rename(
                gen,
                props.paths[0].clone(),
                name_draft,
                close_on_done,
                cx,
            );
        }
    }

    fn submit_properties_rename(
        &mut self,
        modal_gen: u64,
        old_path: PathBuf,
        new_name: String,
        close_on_done: bool,
        cx: &mut Context<Self>,
    ) {
        let new_path = old_path
            .parent()
            .map(|p| p.join(&new_name))
            .unwrap_or_else(|| PathBuf::from(&new_name));
        if let Some(parent) = old_path.parent() {
            let parent_norm = normalize_cmp_path(parent);
            if !self.tab().is_recycle_bin
                && normalize_cmp_path(&self.tab().path) == parent_norm
            {
                self.tab_mut().pending_select_name = Some((new_name.clone(), false));
            } else if self.config.split_open
                && !self.right_pane.is_recycle_bin
                && normalize_cmp_path(&self.right_pane.path) == parent_norm
            {
                self.right_pane.pending_select_name = Some((new_name.clone(), false));
            }
        }
        let op_id = self.submit_file_op(FileOpRequest::Rename {
            path: old_path,
            new_name: new_name.clone(),
        });
        self.pending_properties_rename =
            Some((op_id, modal_gen, new_path, new_name, close_on_done));
        cx.notify();
    }

    fn refresh_folders_for_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.watcher.suppress_for(Duration::from_millis(400));
        let mut parent_norms = HashSet::new();
        for p in paths {
            self.dir_cache.invalidate_tree(p);
            if let Some(parent) = p.parent() {
                self.dir_cache.invalidate(parent);
                parent_norms.insert(normalize_cmp_path(parent));
            }
        }
        let mut to_rescan = Vec::new();
        for tab in &self.tabs {
            if !tab.is_recycle_bin && parent_norms.contains(&normalize_cmp_path(&tab.path)) {
                to_rescan.push(tab.id);
            }
        }
        if !self.right_pane.is_recycle_bin
            && parent_norms.contains(&normalize_cmp_path(&self.right_pane.path))
            && !to_rescan.contains(&self.right_pane.id)
        {
            to_rescan.push(self.right_pane.id);
        }
        for id in to_rescan {
            self.start_scan_for_tab_id(id, true, cx);
        }
    }

    pub fn set_wallpaper_from_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.op_error = None;
        let rx = set_desktop_wallpaper_async(path.to_path_buf());
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(()) => {
                            app.op_error = None;
                            app.show_status_toast("Desktop background updated", cx);
                        }
                        Err(e) => app.op_error = Some(e),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn create_new_text_document_in_pane(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.sort_menu_open = false;
        if self.pane(pane).is_recycle_bin {
            cx.notify();
            return;
        }
        self.settings_open = false;
        self.set_active_pane(pane, cx);
        if !self.pane(pane).filter_query.is_empty() {
            self.clear_filter(cx);
        }
        let dir = self.pane(pane).path.clone();
        let tab_id = self.pane(pane).id;
        self.watcher.suppress_for(Duration::from_millis(600));
        cx.notify();

        let (tx, rx) = flume::bounded(1);
        let dir_worker = dir.clone();
        let spawned = std::thread::Builder::new()
            .name("chalz-new-txt".into())
            .spawn(move || {
                let _ = tx.send(create_new_text_file(&dir_worker));
            });
        if let Err(e) = spawned {
            self.op_error = Some(format!("Could not start text file creation: {e}"));
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| match res {
                    Ok(created_path) => {
                        app.watcher.suppress_for(Duration::from_millis(400));
                        app.op_error = None;
                        app.undo_stack.push(UndoEntry::CreateFile {
                            path: created_path.clone(),
                            recycled_after_filetime: None,
                        });
                        app.dir_cache.invalidate(&dir);
                        let created_name = created_path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .filter(|s| !s.is_empty());
                        if let Some(name) = created_name {
                            let target_pane = if app.tab().id == tab_id {
                                Some(PaneId::Left)
                            } else if app.right_pane.id == tab_id {
                                Some(PaneId::Right)
                            } else {
                                None
                            };
                            if let Some(p) = target_pane {
                                if normalize_cmp_path(&app.pane(p).path) == normalize_cmp_path(&dir)
                                {
                                    app.pane_mut(p).pending_select_name =
                                        Some((name.clone(), true));
                                }
                            }
                            app.show_status_toast(format!("Created {name}"), cx);
                        }
                        let dir_norm = normalize_cmp_path(&dir);
                        let mut to_rescan = Vec::new();
                        for tab in &app.tabs {
                            if !tab.is_recycle_bin && normalize_cmp_path(&tab.path) == dir_norm {
                                to_rescan.push(tab.id);
                            }
                        }
                        if app.config.split_open
                            && !app.right_pane.is_recycle_bin
                            && normalize_cmp_path(&app.right_pane.path) == dir_norm
                            && !to_rescan.contains(&app.right_pane.id)
                        {
                            to_rescan.push(app.right_pane.id);
                        }
                        for id in to_rescan {
                            app.start_scan_for_tab_id(id, true, cx);
                        }
                    }
                    Err(e) => {
                        app.op_error = Some(e);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn has_text_input_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        if self.path_input.focus_handle(cx).is_focused(window)
            || self.filter_input.focus_handle(cx).is_focused(window)
            || self.rename_input.focus_handle(cx).is_focused(window)
        {
            return true;
        }
        if let Some(pal) = self.command_palette.as_ref() {
            if pal.input.focus_handle(cx).is_focused(window) {
                return true;
            }
        }
        if let Some(br) = self.batch_rename.as_ref() {
            if br.find_input.focus_handle(cx).is_focused(window)
                || br.replace_input.focus_handle(cx).is_focused(window)
                || br.prefix_input.focus_handle(cx).is_focused(window)
                || br.suffix_input.focus_handle(cx).is_focused(window)
            {
                return true;
            }
        }
        if let Some(pm) = self.properties_modal.as_ref() {
            if pm.name_input.focus_handle(cx).is_focused(window) {
                return true;
            }
        }
        false
    }

    pub fn cancel_active_op(&mut self, op_id: u64, cx: &mut Context<Self>) {
        if op_id == ARCHIVE_OP_ID {
            if let Some(cancel) = &self.archive_cancel {
                cancel.store(true, Ordering::Relaxed);
            }
        } else {
            self.ops_worker.cancel(op_id);
        }
        cx.notify();
    }

    pub fn compress_paths_to_zip(&mut self, sources: Vec<PathBuf>, cx: &mut Context<Self>) {
        if sources.is_empty() {
            return;
        }
        let dest_dir = self.tab().path.clone();
        let dest_zip = unique_zip_dest(&dest_dir, &sources);
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = compress_to_zip_async(sources, dest_zip, Arc::clone(&cancel));
        self.start_archive_task(cancel, rx, cx);
    }

    pub fn extract_zip_here(&mut self, zip_path: PathBuf, cx: &mut Context<Self>) {
        let Some(dest_dir) = zip_path.parent().map(Path::to_path_buf) else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = extract_zip_async(zip_path, dest_dir, Arc::clone(&cancel));
        self.start_archive_task(cancel, rx, cx);
    }

    pub fn extract_zip_to_subfolder(&mut self, zip_path: PathBuf, cx: &mut Context<Self>) {
        let Some(parent_dir) = zip_path.parent().map(Path::to_path_buf) else {
            return;
        };
        let dest_dir = unique_extract_subfolder(&parent_dir, &zip_path);
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = extract_zip_async(zip_path, dest_dir, Arc::clone(&cancel));
        self.start_archive_task(cancel, rx, cx);
    }

    fn start_archive_task(
        &mut self,
        cancel: Arc<AtomicBool>,
        rx: flume::Receiver<ArchiveEvent>,
        cx: &mut Context<Self>,
    ) {
        if let Some(prev) = self.archive_cancel.replace(cancel) {
            prev.store(true, Ordering::Relaxed);
        }
        self.watcher.suppress_for(Duration::from_millis(400));
        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv_async().await {
                let cont = this.update(cx, |app, cx| {
                    app.handle_archive_event(ev, cx);
                });
                if cont.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn handle_archive_event(&mut self, ev: ArchiveEvent, cx: &mut Context<Self>) {
        match ev {
            ArchiveEvent::Progress {
                op_label,
                completed_items,
                total_items,
                bytes_done,
                total_bytes,
                current_name,
            } => {
                self.active_op = Some(ActiveOpProgress {
                    op_id: ARCHIVE_OP_ID,
                    op_label,
                    completed_items,
                    total_items,
                    bytes_done,
                    total_bytes,
                    current_name,
                });
                cx.notify();
            }
            ArchiveEvent::Complete {
                op_label: _,
                affected_dir,
                output_path,
            } => {
                self.archive_cancel = None;
                if self
                    .active_op
                    .as_ref()
                    .is_some_and(|op| op.op_id == ARCHIVE_OP_ID)
                {
                    self.active_op = None;
                }
                self.op_error = None;
                self.watcher.suppress_for(Duration::from_millis(400));
                self.dir_cache.invalidate_tree(&affected_dir);

                let active_id = self.tab().id;
                let affected_norm = normalize_cmp_path(&affected_dir);
                let output_norm = normalize_cmp_path(&output_path);
                let select_name = output_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty());

                let mut to_rescan = Vec::new();
                for tab in &mut self.tabs {
                    if !tab.is_recycle_bin {
                        let tab_norm = normalize_cmp_path(&tab.path);
                        if tab_norm == affected_norm {
                            if tab.id == active_id {
                                if let Some(ref name) = select_name {
                                    tab.pending_select_name = Some((name.clone(), false));
                                }
                            }
                            to_rescan.push(tab.id);
                        } else if tab_norm == output_norm {
                            to_rescan.push(tab.id);
                        }
                    }
                }
                if !self.right_pane.is_recycle_bin {
                    let right_norm = normalize_cmp_path(&self.right_pane.path);
                    if right_norm == affected_norm {
                        if self.right_pane.id == active_id {
                            if let Some(ref name) = select_name {
                                self.right_pane.pending_select_name = Some((name.clone(), false));
                            }
                        }
                        to_rescan.push(self.right_pane.id);
                    } else if right_norm == output_norm {
                        to_rescan.push(self.right_pane.id);
                    }
                }
                for id in to_rescan {
                    self.start_scan_for_tab_id(id, false, cx);
                }
                self.start_sidebar_roots(cx);
                cx.notify();
            }
            ArchiveEvent::Cancelled => {
                self.archive_cancel = None;
                if self
                    .active_op
                    .as_ref()
                    .is_some_and(|op| op.op_id == ARCHIVE_OP_ID)
                {
                    self.active_op = None;
                }
                cx.notify();
            }
            ArchiveEvent::Error { message } => {
                self.archive_cancel = None;
                if self
                    .active_op
                    .as_ref()
                    .is_some_and(|op| op.op_id == ARCHIVE_OP_ID)
                {
                    self.active_op = None;
                }
                self.op_error = Some(message);
                cx.notify();
            }
        }
    }

    // Quick Look lightbox
    pub fn toggle_quick_look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_look.is_some() {
            self.close_quick_look(Some(window), cx);
            return;
        }
        let pane = self.current_pane();
        let tab = self.pane(pane);
        if tab.is_recycle_bin || tab.filtered_indices.is_empty() {
            return;
        }
        let vis_ix = tab
            .focused_vis
            .or(tab.anchor_vis)
            .or_else(|| {
                tab.filtered_indices
                    .iter()
                    .position(|idx| tab.selected.contains(idx))
            })
            .unwrap_or(0)
            .min(tab.filtered_indices.len().saturating_sub(1));
        self.open_quick_look_at(pane, vis_ix, Some(window), cx);
    }

    pub fn open_quick_look_at(
        &mut self,
        pane: PaneId,
        vis_ix: usize,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        self.sort_menu_open = false;
        let (total_vis, entry, path) = {
            let tab = self.pane(pane);
            let total = tab.filtered_indices.len();
            let Some(&entry_idx) = tab.filtered_indices.get(vis_ix) else {
                return;
            };
            let Some(entry) = tab.entries.get(entry_idx as usize).cloned() else {
                return;
            };
            let path = tab.entries_path.join(entry.name.as_str());
            (total, entry, path)
        };

        if let Some(mut old_ql) = self.quick_look.take() {
            if let Some(old_img) = old_ql.image.take() {
                if let Some(w) = window {
                    cx.drop_image(old_img, Some(w));
                } else {
                    Self::drop_image_safe(old_img, cx);
                }
            }
        }

        let (gen, rx) = self
            .quick_look_handle
            .request(path.clone(), entry.size, entry.category);

        self.quick_look = Some(QuickLookState {
            pane,
            vis_ix,
            total_vis,
            path,
            entry,
            generation: gen,
            loading: true,
            data: None,
            image: None,
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    app.handle_quick_look_result(res, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn step_quick_look(
        &mut self,
        delta: isize,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.quick_look.as_ref().map(|ql| ql.pane) else {
            return;
        };
        let cur_vis = self.quick_look.as_ref().map(|ql| ql.vis_ix).unwrap_or(0);
        let len = self.pane(pane).filtered_indices.len();
        if len == 0 {
            return;
        }
        let next_vis = if delta < 0 {
            cur_vis.saturating_sub(delta.unsigned_abs())
        } else {
            (cur_vis + delta as usize).min(len - 1)
        };
        if next_vis == cur_vis && self.quick_look.is_some() {
            return;
        }
        let is_grid = self.config.view_mode == ViewMode::Grid;
        let cols = if is_grid {
            self.grid_cols(self.last_viewport_w)
        } else {
            1
        };
        if let Some(&entry_idx) = self.pane(pane).filtered_indices.get(next_vis) {
            let tab = self.pane_mut(pane);
            tab.selected.clear();
            tab.selected.insert(entry_idx);
            tab.anchor_vis = Some(next_vis);
            tab.focused_vis = Some(next_vis);
            let scroll_ix = if is_grid { next_vis / cols } else { next_vis };
            tab.scroll_handle
                .scroll_to_item(scroll_ix, ScrollStrategy::Top);
        }
        self.sync_preview_for_selection(cx);
        self.open_quick_look_at(pane, next_vis, window, cx);
    }

    fn handle_quick_look_result(&mut self, res: QuickLookResult, cx: &mut Context<Self>) {
        let Some(ql) = self.quick_look.as_mut() else {
            return;
        };
        if ql.generation != res.generation {
            return;
        }
        ql.loading = false;
        if let Some(old) = ql.image.take() {
            Self::drop_image_safe(old, cx);
        }
        match res.data {
            QuickLookData::Image(thumb) => {
                let raw = Arc::unwrap_or_clone(thumb.bgra_pixels);
                if let Some(buf) = RgbaImage::from_raw(thumb.width, thumb.height, raw) {
                    let frame = Frame::new(buf);
                    let render_img = Arc::new(RenderImage::new([frame]));
                    ql.image = Some(render_img);
                }
                ql.data = Some(QuickLookData::Image(oxidir::fs::PreviewThumb {
                    width: thumb.width,
                    height: thumb.height,
                    orig_w: thumb.orig_w,
                    orig_h: thumb.orig_h,
                    bgra_pixels: Arc::new(Vec::new()),
                }));
            }
            other => {
                ql.data = Some(other);
            }
        }
        cx.notify();
    }

    pub fn close_quick_look(&mut self, mut window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.quick_look_handle.cancel_current();
        if let Some(mut ql) = self.quick_look.take() {
            if let Some(img) = ql.image.take() {
                if let Some(w) = window.as_deref_mut() {
                    cx.drop_image(img, Some(w));
                } else {
                    Self::drop_image_safe(img, cx);
                }
            }
        }
        if let Some(w) = window {
            w.focus(&self.focus_handle);
        } else {
            self.pending_focus = Some(PendingFocus::AppRoot);
        }
        cx.notify();
    }

    // Command Palette & Fast Recursive Search (Ctrl+K)
    pub fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some() {
            self.close_command_palette(Some(window), cx);
            return;
        }
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        if self.properties_modal.is_some() {
            self.close_properties_modal(None, cx);
        }
        self.sort_menu_open = false;
        self.path_editing = false;
        self.rename_state = None;

        let t = self.theme;
        let z = self.zoom_scale();
        let root = self.tab().path.clone();
        let app_weak = cx.weak_entity();

        let input = cx.new(|cx| {
            let mut inp = ChalzInput::new(
                cx,
                "Search files in folder, or type > for commands...",
            );
            inp.set_colors(
                t.text_primary,
                t.text_muted,
                t.surface_selected,
                t.accent_primary,
            );
            inp.set_text_size(px(13.5 * z));
            let w_chg = app_weak.clone();
            inp.on_change(move |text, cx| {
                let q = text.to_string();
                let _ = w_chg.update(cx, |app, cx| {
                    app.on_palette_query_changed(q, cx);
                });
            });
            let w_sub = app_weak.clone();
            inp.on_submit(move |_, window, cx| {
                let _ = w_sub.update(cx, |app, cx| {
                    app.activate_palette_selection(window, cx);
                });
            });
            let w_can = app_weak.clone();
            inp.on_cancel(move |window, cx| {
                let _ = w_can.update(cx, |app, cx| {
                    app.close_command_palette(Some(window), cx);
                });
            });
            inp
        });

        self.command_palette = Some(CommandPaletteState {
            input: input.clone(),
            query: String::new(),
            root,
            search_gen: 0,
            scanning: false,
            scanned_items: 0,
            truncated: false,
            elapsed_ms: None,
            error: None,
            hits: Vec::new(),
            selected_idx: 0,
            scroll_handle: UniformListScrollHandle::new(),
        });
        window.focus(&input.focus_handle(cx));
        self.pending_focus = Some(PendingFocus::PaletteInput);
        cx.notify();
    }

    fn on_palette_query_changed(&mut self, query: String, cx: &mut Context<Self>) {
        let show_hidden = self.config.show_hidden;
        let in_recycle_bin = self.tab().is_recycle_bin;
        let Some(pal) = self.command_palette.as_mut() else {
            return;
        };
        pal.query = query.clone();
        pal.selected_idx = 0;
        pal.error = None;

        let trimmed = query.trim();
        if trimmed.is_empty() || trimmed.starts_with('>') || in_recycle_bin {
            self.search_worker.cancel_current();
            pal.scanning = false;
            pal.hits.clear();
            pal.truncated = false;
            pal.elapsed_ms = None;
            cx.notify();
            return;
        }

        let spec = SearchSpec {
            root: pal.root.clone(),
            query: trimmed.into(),
            show_hidden,
            max_results: SEARCH_MAX_RESULTS,
        };
        let (gen, rx) = self.search_worker.request(spec);
        pal.search_gen = gen;
        pal.scanning = true;
        pal.hits.clear();
        pal.scanned_items = 0;
        pal.truncated = false;
        pal.elapsed_ms = None;

        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv_async().await {
                let cont = this.update(cx, |app, cx| {
                    app.handle_search_event(ev, cx);
                });
                if cont.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn handle_search_event(&mut self, ev: SearchEvent, cx: &mut Context<Self>) {
        let Some(pal) = self.command_palette.as_mut() else {
            return;
        };
        match ev {
            SearchEvent::Batch {
                generation,
                hits,
                scanned_dirs: _,
                scanned_items,
            } => {
                if pal.search_gen != generation {
                    return;
                }
                pal.scanned_items = scanned_items as usize;
                let mut seen: HashSet<PathBuf> = pal.hits.iter().map(|h| h.path.clone()).collect();
                for hit in hits {
                    if seen.insert(hit.path.clone()) {
                        pal.hits.push(hit);
                    }
                }
                pal.hits.sort_by(|a, b| {
                    b.score
                        .cmp(&a.score)
                        .then_with(|| a.rel_path.cmp(&b.rel_path))
                });
                if pal.hits.len() > SEARCH_MAX_RESULTS {
                    pal.hits.truncate(SEARCH_MAX_RESULTS);
                }
                cx.notify();
            }
            SearchEvent::Complete {
                generation,
                total_hits: _,
                scanned_items,
                truncated,
                elapsed_ms,
            } => {
                if pal.search_gen != generation {
                    return;
                }
                pal.scanning = false;
                pal.scanned_items = scanned_items as usize;
                pal.truncated = truncated;
                pal.elapsed_ms = Some(elapsed_ms);
                cx.notify();
            }
            SearchEvent::Cancelled { generation } => {
                if pal.search_gen == generation {
                    pal.scanning = false;
                    cx.notify();
                }
            }
            SearchEvent::Error {
                generation,
                message,
            } => {
                if pal.search_gen == generation {
                    pal.scanning = false;
                    pal.error = Some(message);
                    cx.notify();
                }
            }
        }
    }

    pub fn move_palette_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(pal) = self.command_palette.as_mut() else {
            return;
        };
        let count = pal.build_rows().len();
        if count == 0 {
            return;
        }
        let next = if delta < 0 {
            pal.selected_idx.saturating_sub(delta.unsigned_abs())
        } else {
            (pal.selected_idx + delta as usize).min(count - 1)
        };
        pal.selected_idx = next;
        pal.scroll_handle.scroll_to_item(next, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn activate_palette_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected_row = {
            let Some(pal) = self.command_palette.as_ref() else {
                return;
            };
            let rows = pal.build_rows();
            rows.get(pal.selected_idx.min(rows.len().saturating_sub(1)))
                .cloned()
        };
        let Some(row) = selected_row else {
            return;
        };
        match row {
            PaletteRow::Command(cmd) => self.execute_palette_command(cmd.id, window, cx),
            PaletteRow::Hit(hit) => self.open_palette_search_hit(&hit.path, window, cx),
        }
    }

    pub fn open_palette_search_hit(
        &mut self,
        hit_path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_command_palette(Some(window), cx);
        let Some(parent) = hit_path.parent().map(Path::to_path_buf) else {
            return;
        };
        let file_name = hit_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty());

        let same_dir = !self.tab().is_recycle_bin
            && normalize_cmp_path(&self.tab().path) == normalize_cmp_path(&parent);
        if same_dir {
            if let Some(ref name) = file_name {
                let is_grid = self.config.view_mode == ViewMode::Grid;
                let cols = if is_grid {
                    self.grid_cols(self.last_viewport_w)
                } else {
                    1
                };
                let tab = self.tab_mut();
                if let Some((vis_ix, &entry_idx)) =
                    tab.filtered_indices.iter().enumerate().find(|(_, &idx)| {
                        tab.entries[idx as usize]
                            .name
                            .as_str()
                            .eq_ignore_ascii_case(name)
                    })
                {
                    tab.selected.clear();
                    tab.selected.insert(entry_idx);
                    tab.anchor_vis = Some(vis_ix);
                    tab.focused_vis = Some(vis_ix);
                    let scroll_ix = if is_grid { vis_ix / cols } else { vis_ix };
                    tab.scroll_handle
                        .scroll_to_item(scroll_ix, ScrollStrategy::Center);
                    self.sync_preview_for_selection(cx);
                    cx.notify();
                    return;
                }
            }
        }
        if let Some(name) = file_name {
            self.tab_mut().pending_select_name = Some((name, false));
        }
        self.navigate_to(parent, true, cx);
    }

    pub fn execute_palette_command(
        &mut self,
        cmd: PaletteCommandId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_command_palette(Some(window), cx);
        match cmd {
            PaletteCommandId::ToggleSplitView => self.toggle_split_view(cx),
            PaletteCommandId::OpenSettings => {
                self.settings_open = true;
                cx.notify();
            }
            PaletteCommandId::ThemeObsidian => {
                self.set_theme(AppTheme::ObsidianGlass, window, cx)
            }
            PaletteCommandId::ThemeMidnight => {
                self.set_theme(AppTheme::MidnightSlate, window, cx)
            }
            PaletteCommandId::ThemePureBlack => self.set_theme(AppTheme::PureBlack, window, cx),
            PaletteCommandId::ThemeFrostedLight => {
                self.set_theme(AppTheme::FrostedLight, window, cx)
            }
            PaletteCommandId::ToggleIconStyle => {
                let next = match self.config.icon_style {
                    IconStyle::Colorful => IconStyle::Monochrome,
                    IconStyle::Monochrome => IconStyle::Colorful,
                };
                self.set_icon_style(next, cx);
            }
            PaletteCommandId::BatchRenameSelected => {
                let pane = self.current_pane();
                self.open_batch_rename_in_pane(pane, window, cx);
            }
            PaletteCommandId::FindDuplicatesInFolder => {
                let pane = self.current_pane();
                self.open_duplicate_finder_in_pane(pane, cx);
            }
            PaletteCommandId::CalculateFolderSizes => {
                let pane = self.current_pane();
                self.request_visible_folder_sizes(pane, cx);
            }
            PaletteCommandId::CompressSelectedToZip => {
                let paths = self.selected_paths();
                if paths.is_empty() {
                    self.op_error = Some("Select one or more items to compress".into());
                    cx.notify();
                } else {
                    self.compress_paths_to_zip(paths, cx);
                }
            }
            PaletteCommandId::NewFolder => {
                if !self.tab().is_recycle_bin {
                    self.create_new_folder(cx);
                }
            }
            PaletteCommandId::NewTextDocument => {
                let pane = self.current_pane();
                if !self.pane(pane).is_recycle_bin {
                    self.create_new_text_document_in_pane(pane, cx);
                }
            }
            PaletteCommandId::UndoLastOperation => {
                if self.undo_stack.can_undo() {
                    self.trigger_undo_or_redo(true, cx);
                } else {
                    self.show_status_toast("Nothing to undo", cx);
                }
            }
            PaletteCommandId::ShowMoreOptions => {
                let pane = self.current_pane();
                let bounds = window.bounds();
                let center = Point::new(bounds.size.width * 0.5, bounds.size.height * 0.4);
                self.open_shell_context_menu_for_pane(
                    pane,
                    ShellMenuTarget::AutoSelection,
                    Some(center),
                    false,
                    window,
                    cx,
                );
            }
            PaletteCommandId::EmptyRecycleBin => {
                if !self.tab().is_recycle_bin {
                    self.open_recycle_bin_tab(true, cx);
                }
                self.tab_mut().confirm_empty_bin = true;
                cx.notify();
            }
            PaletteCommandId::TrimMemory => {
                self.trim_gpu_caches(Some(window), cx);
            }
            PaletteCommandId::CheckForUpdates => {
                self.open_settings_at_updates(cx);
                self.check_for_updates(true, cx);
            }
        }
    }

    pub fn close_command_palette(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.search_worker.cancel_current();
        self.command_palette = None;
        if let Some(w) = window {
            w.focus(&self.focus_handle);
        } else {
            self.pending_focus = Some(PendingFocus::AppRoot);
        }
        cx.notify();
    }

    // Batch Multi-Rename modal
    pub fn open_batch_rename_in_pane(
        &mut self,
        pane: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        if self.properties_modal.is_some() {
            self.close_properties_modal(None, cx);
        }
        self.sort_menu_open = false;
        let tab = self.pane(pane);
        if tab.is_recycle_bin {
            return;
        }
        let tab_id = tab.id;
        let dir = tab.entries_path.clone();
        let mut targets = Vec::new();
        for &idx in &tab.filtered_indices {
            if tab.selected.contains(&idx) {
                if let Some(entry) = tab.entries.get(idx as usize) {
                    targets.push(BatchRenameTarget {
                        original_name: entry.name.clone(),
                        is_dir: entry.is_dir(),
                    });
                }
            }
        }
        if targets.len() < 2 {
            self.op_error = Some("Select at least 2 items for Batch Rename".into());
            cx.notify();
            return;
        }

        let t = self.theme;
        let z = self.zoom_scale();
        let app_weak = cx.weak_entity();
        let spec = BatchRenameSpec::default();
        let rows = preview_batch_rename(&dir, &targets, &spec);

        let make_br_input = |placeholder: &'static str,
                             kind: u8,
                             cx: &mut Context<Self>|
         -> Entity<ChalzInput> {
            let aw = app_weak.clone();
            cx.new(|cx| {
                let mut inp = ChalzInput::new(cx, placeholder);
                inp.set_colors(
                    t.text_primary,
                    t.text_muted,
                    t.surface_selected,
                    t.accent_primary,
                );
                inp.set_text_size(px(12.0 * z));
                let aw_c = aw.clone();
                inp.on_change(move |text, cx| {
                    let s = text.to_string();
                    let _ = aw_c.update(cx, |app, cx| {
                        if let Some(br) = app.batch_rename.as_mut() {
                            match kind {
                                0 => br.spec.find = s,
                                1 => br.spec.replace = s,
                                2 => br.spec.prefix = s,
                                _ => br.spec.suffix = s,
                            }
                            br.recompute_preview();
                            cx.notify();
                        }
                    });
                });
                let aw_s = aw.clone();
                inp.on_submit(move |_, window, cx| {
                    let _ = aw_s.update(cx, |app, cx| {
                        app.apply_batch_rename(window, cx);
                    });
                });
                let aw_x = aw;
                inp.on_cancel(move |window, cx| {
                    let _ = aw_x.update(cx, |app, cx| {
                        app.close_batch_rename(Some(window), cx);
                    });
                });
                inp
            })
        };

        let find_input = make_br_input("Text to find...", 0, cx);
        let replace_input = make_br_input("Replacement text...", 1, cx);
        let prefix_input = make_br_input("Prefix...", 2, cx);
        let suffix_input = make_br_input("Suffix...", 3, cx);

        self.batch_rename = Some(BatchRenameState {
            tab_id,
            dir,
            targets,
            spec,
            rows,
            find_input: find_input.clone(),
            replace_input,
            prefix_input,
            suffix_input,
            running: false,
            error: None,
        });
        window.focus(&find_input.focus_handle(cx));
        self.pending_focus = Some(PendingFocus::BatchRenameFindInput);
        cx.notify();
    }

    pub fn apply_batch_rename(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(br) = self.batch_rename.as_mut() else {
            return;
        };
        if br.running {
            return;
        }
        let has_ready = br
            .rows
            .iter()
            .any(|r| matches!(r.status, BatchRowStatus::Ready));
        let has_err = br
            .rows
            .iter()
            .any(|r| matches!(r.status, BatchRowStatus::Error(_)));
        if !has_ready || has_err {
            return;
        }
        br.running = true;
        br.error = None;
        let tab_id = br.tab_id;
        let dir = br.dir.clone();
        let rows = br.rows.clone();
        let undo_pairs: Vec<(CompactString, CompactString)> = rows
            .iter()
            .filter(|r| matches!(r.status, BatchRowStatus::Ready))
            .map(|r| (r.original_name.clone(), r.new_name.clone()))
            .collect();

        self.watcher.suppress_for(Duration::from_millis(400));
        let rx = execute_batch_rename_async(dir.clone(), rows);
        cx.spawn(async move |this, cx| {
            if let Ok(outcome) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    app.watcher.suppress_for(Duration::from_millis(400));
                    app.dir_cache.invalidate_tree(&dir);
                    if outcome.renamed_count == 0 {
                        if let Some(br) = app.batch_rename.as_mut() {
                            br.running = false;
                            br.error = outcome
                                .error
                                .or_else(|| Some("No items were renamed".into()));
                        }
                        cx.notify();
                        return;
                    }

                    app.batch_rename = None;
                    app.pending_focus = Some(PendingFocus::AppRoot);
                    if outcome.renamed_count > 0
                        && outcome.error.is_none()
                        && !undo_pairs.is_empty()
                    {
                        app.undo_stack.push(UndoEntry::BatchRename {
                            dir: dir.clone(),
                            pairs: undo_pairs,
                        });
                    }
                    if let Some(err) = outcome.error {
                        app.op_error = Some(err);
                    }

                    let final_names: Vec<String> = outcome
                        .final_names
                        .into_iter()
                        .map(|s| s.into_string())
                        .collect();

                    let dir_norm = normalize_cmp_path(&dir);
                    let mut to_rescan = Vec::new();
                    for tab in &mut app.tabs {
                        if !tab.is_recycle_bin && normalize_cmp_path(&tab.path) == dir_norm {
                            if tab.id == tab_id {
                                tab.pending_select_names = final_names.clone();
                            }
                            to_rescan.push(tab.id);
                        }
                    }
                    if !app.right_pane.is_recycle_bin
                        && normalize_cmp_path(&app.right_pane.path) == dir_norm
                    {
                        if app.right_pane.id == tab_id {
                            app.right_pane.pending_select_names = final_names;
                        }
                        to_rescan.push(app.right_pane.id);
                    }
                    for id in to_rescan {
                        app.start_scan_for_tab_id(id, false, cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn close_batch_rename(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.batch_rename = None;
        if let Some(w) = window {
            w.focus(&self.focus_handle);
        } else {
            self.pending_focus = Some(PendingFocus::AppRoot);
        }
        cx.notify();
    }

    // Duplicate Finder modal
    pub fn open_duplicate_finder_in_pane(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        if self.properties_modal.is_some() {
            self.close_properties_modal(None, cx);
        }
        self.sort_menu_open = false;
        if let Some(prev) = self.duplicate_finder.take() {
            prev.cancel.store(true, Ordering::Relaxed);
        }
        let tab = self.pane(pane);
        if tab.is_recycle_bin {
            return;
        }
        let root = tab.path.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = find_duplicates_async(root.clone(), self.config.show_hidden, Arc::clone(&cancel));

        self.duplicate_finder = Some(DuplicateFinderState {
            root,
            cancel,
            scanning: true,
            stage: DuplicateStage::Walking,
            scanned_files: 0,
            candidates_done: 0,
            candidates_total: 0,
            current_path: String::new(),
            groups: Vec::new(),
            selected_paths: HashSet::new(),
            total_duplicate_files: 0,
            total_reclaimable_bytes: 0,
            elapsed_ms: None,
            error: None,
            status_message: None,
        });

        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv_async().await {
                let cont = this.update(cx, |app, cx| {
                    app.handle_duplicate_event(ev, cx);
                });
                if cont.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn handle_duplicate_event(&mut self, ev: DuplicateEvent, cx: &mut Context<Self>) {
        let Some(df) = self.duplicate_finder.as_mut() else {
            return;
        };
        match ev {
            DuplicateEvent::Progress {
                stage,
                scanned_files,
                candidates_done,
                candidates_total,
                current_path,
            } => {
                df.stage = stage;
                df.scanned_files = scanned_files as usize;
                df.candidates_done = candidates_done as usize;
                df.candidates_total = candidates_total as usize;
                df.current_path = current_path.to_string();
                cx.notify();
            }
            DuplicateEvent::Complete {
                groups,
                total_duplicate_files,
                total_reclaimable_bytes,
                scanned_files,
                elapsed_ms,
            } => {
                df.scanning = false;
                df.groups = groups;
                df.total_duplicate_files = total_duplicate_files;
                df.total_reclaimable_bytes = total_reclaimable_bytes;
                df.scanned_files = scanned_files as usize;
                df.elapsed_ms = Some(elapsed_ms);
                df.current_path.clear();
                cx.notify();
            }
            DuplicateEvent::Cancelled => {
                df.scanning = false;
                cx.notify();
            }
            DuplicateEvent::Error { message } => {
                df.scanning = false;
                df.error = Some(message);
                cx.notify();
            }
        }
    }

    pub fn toggle_duplicate_selection(
        &mut self,
        group_ix: usize,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(df) = self.duplicate_finder.as_mut() else {
            return;
        };
        if df.selected_paths.remove(&path) {
            df.status_message = None;
            cx.notify();
            return;
        }
        if let Some(group) = df.groups.get(group_ix) {
            let selected_in_group = group
                .files
                .iter()
                .filter(|f| df.selected_paths.contains(&f.path))
                .count();
            if selected_in_group + 1 >= group.files.len() {
                df.status_message =
                    Some("Kept at least 1 copy in each duplicate group".to_string());
                cx.notify();
                return;
            }
        }
        df.selected_paths.insert(path);
        df.status_message = None;
        cx.notify();
    }

    pub fn trash_selected_duplicates(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(df) = self.duplicate_finder.as_mut() else {
            return;
        };
        for group in &df.groups {
            if !group.files.is_empty()
                && group.files.iter().all(|f| df.selected_paths.contains(&f.path))
            {
                df.selected_paths.remove(&group.files[0].path);
            }
        }
        let targets: Vec<PathBuf> = df.selected_paths.drain().collect();
        let root = df.root.clone();
        if targets.is_empty() {
            cx.notify();
            return;
        }
        self.dir_cache.invalidate_tree(&root);
        self.close_duplicate_finder(window, cx);
        self.submit_file_op(FileOpRequest::DeleteToRecycleBin { targets });
        cx.notify();
    }

    pub fn close_duplicate_finder(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let Some(df) = self.duplicate_finder.take() {
            df.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(w) = window {
            w.focus(&self.focus_handle);
        } else {
            self.pending_focus = Some(PendingFocus::AppRoot);
        }
        cx.notify();
    }

    // Action handlers
    fn on_toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.config.sidebar_open = !self.config.sidebar_open;
        self.save_config();
        cx.notify();
    }

    fn on_toggle_split_view(&mut self, _: &ToggleSplitView, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_split_view(cx);
    }

    fn on_new_tab(&mut self, _: &NewTab, _: &mut Window, cx: &mut Context<Self>) {
        self.open_new_tab(None, cx);
    }

    fn on_close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab(self.active_tab, window, cx);
    }

    fn on_focus_path(&mut self, _: &FocusPathBar, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_path_edit(window, cx);
    }

    fn on_focus_filter(&mut self, _: &FocusFilter, window: &mut Window, cx: &mut Context<Self>) {
        self.sort_menu_open = false;
        self.context_menu = None;
        self.close_custom_shell_menu(cx);
        let query = self.tab().filter_query.clone();
        self.filter_input.update(cx, |i, cx| {
            i.set_text(query, true, cx);
        });
        window.focus(&self.filter_input.focus_handle(cx));
        cx.notify();
    }

    fn on_toggle_preview(&mut self, _: &TogglePreview, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_preview_pane(cx);
    }

    fn on_select_all(&mut self, _: &SelectAllItems, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            cx.propagate();
            return;
        }
        if self.tab().is_recycle_bin {
            let tab = self.tab_mut();
            let vis = tab.visible_recycle_indices();
            tab.recycle_selected.clear();
            for ix in vis {
                tab.recycle_selected.insert(tab.recycle_items[ix].id);
            }
            cx.notify();
        } else {
            self.select_all(cx);
        }
    }

    fn on_copy_items(&mut self, _: &CopyItems, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.tab().is_recycle_bin
        {
            cx.propagate();
            return;
        }
        self.copy_selected(false, cx);
    }

    fn on_copy_as_path(&mut self, _: &CopyAsPath, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.tab().is_recycle_bin
        {
            cx.propagate();
            return;
        }
        let paths = self.selected_paths();
        if paths.is_empty() {
            let folder = self.tab().path.clone();
            self.copy_path_to_clipboard(&folder, cx);
        } else {
            self.copy_paths_to_clipboard(&paths, cx);
        }
    }

    fn on_cut_items(&mut self, _: &CutItems, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.tab().is_recycle_bin
        {
            cx.propagate();
            return;
        }
        self.copy_selected(true, cx);
    }

    fn on_paste_items(&mut self, _: &PasteItems, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.tab().is_recycle_bin
        {
            cx.propagate();
            return;
        }
        self.paste_into_current(cx);
    }

    fn on_new_folder(&mut self, _: &NewFolder, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.tab().is_recycle_bin
        {
            cx.propagate();
            return;
        }
        self.create_new_folder(cx);
    }

    fn on_show_properties(&mut self, _: &ShowProperties, _: &mut Window, cx: &mut Context<Self>) {
        if self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.tab().is_recycle_bin
        {
            return;
        }
        let selected = self.selected_paths();
        let targets = if selected.is_empty() {
            vec![self.tab().path.clone()]
        } else {
            selected
        };
        self.show_properties_for_paths(targets, cx);
    }

    fn on_nav_back(&mut self, _: &NavBack, _: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        self.go_back(cx);
    }

    fn on_nav_forward(&mut self, _: &NavForward, _: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        self.go_forward(cx);
    }

    fn on_nav_up(&mut self, _: &NavUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        self.go_up(cx);
    }

    fn on_start_rename(&mut self, _: &StartRename, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        let pane = self.current_pane();
        if self.pane(pane).selected.len() >= 2 {
            self.open_batch_rename_in_pane(pane, window, cx);
        } else if let Some((idx, _)) = self.single_selected_entry() {
            self.begin_rename_entry(idx, cx);
        }
    }

    fn on_refresh_tab(&mut self, _: &RefreshTab, _: &mut Window, cx: &mut Context<Self>) {
        if self.properties_modal.is_some() || self.custom_shell_menu.is_some() {
            return;
        }
        self.refresh_current(cx);
    }

    fn on_delete_items(&mut self, _: &DeleteItems, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            cx.propagate();
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        self.delete_selected_to_recycle_bin(cx);
    }

    fn on_open_selected(&mut self, _: &OpenSelected, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx) {
            cx.propagate();
            return;
        }
        if let Some(ql) = self.quick_look.as_ref() {
            let pane = ql.pane;
            let path = ql.path.clone();
            let is_dir = ql.entry.is_dir();
            self.close_quick_look(Some(window), cx);
            self.set_active_pane(pane, cx);
            if is_dir {
                self.navigate_to(path, true, cx);
            } else if let Err(e) = open_item(&path) {
                self.op_error = Some(e.to_string());
                cx.notify();
            }
            return;
        }
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        if let Some((idx, _)) = self.single_selected_entry() {
            self.open_entry(idx, cx);
        } else if let Some(vis) = self.tab().focused_vis {
            if let Some(&idx) = self.tab().filtered_indices.get(vis) {
                self.open_entry(idx, cx);
            }
        }
    }

    fn on_list_up(&mut self, _: &ListUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some() {
            self.move_palette_selection(-1, cx);
            return;
        }
        if self.quick_look.is_some() {
            self.step_quick_look(-1, Some(window), cx);
            return;
        }
        if self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        let len = self.tab().filtered_indices.len();
        if len == 0 {
            return;
        }
        let step = if self.config.view_mode == ViewMode::Grid {
            self.grid_cols(self.last_viewport_w)
        } else {
            1
        };
        let next = match self.tab().focused_vis {
            Some(cur) => cur.saturating_sub(step),
            None => 0,
        };
        self.move_selection_to(next, cx);
    }

    fn on_list_down(&mut self, _: &ListDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some() {
            self.move_palette_selection(1, cx);
            return;
        }
        if self.quick_look.is_some() {
            self.step_quick_look(1, Some(window), cx);
            return;
        }
        if self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        let len = self.tab().filtered_indices.len();
        if len == 0 {
            return;
        }
        let step = if self.config.view_mode == ViewMode::Grid {
            self.grid_cols(self.last_viewport_w)
        } else {
            1
        };
        let next = match self.tab().focused_vis {
            Some(cur) => (cur + step).min(len - 1),
            None => 0,
        };
        self.move_selection_to(next, cx);
    }

    fn on_list_left(&mut self, _: &ListLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx) {
            cx.propagate();
            return;
        }
        if self.quick_look.is_some() {
            self.step_quick_look(-1, Some(window), cx);
            return;
        }
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.config.view_mode == ViewMode::Grid && !self.tab().is_recycle_bin {
            let len = self.tab().filtered_indices.len();
            if len > 0 {
                let next = self.tab().focused_vis.unwrap_or(0).saturating_sub(1);
                self.move_selection_to(next, cx);
            }
        }
    }

    fn on_list_right(&mut self, _: &ListRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx) {
            cx.propagate();
            return;
        }
        if self.quick_look.is_some() {
            self.step_quick_look(1, Some(window), cx);
            return;
        }
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.config.view_mode == ViewMode::Grid && !self.tab().is_recycle_bin {
            let len = self.tab().filtered_indices.len();
            if len > 0 {
                let next = (self.tab().focused_vis.unwrap_or(0) + 1).min(len - 1);
                self.move_selection_to(next, cx);
            }
        }
    }

    fn on_toggle_quick_look(
        &mut self,
        _: &ToggleQuickLook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_text_input_focused(window, cx)
            || self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.settings_open
            || self.path_editing
            || self.rename_state.is_some()
        {
            cx.propagate();
            return;
        }
        self.toggle_quick_look(window, cx);
    }

    fn on_open_command_palette(
        &mut self,
        _: &OpenCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_command_palette(window, cx);
    }

    fn on_list_home(&mut self, _: &ListHome, _: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        if !self.tab().filtered_indices.is_empty() {
            self.move_selection_to(0, cx);
        }
    }

    fn on_list_end(&mut self, _: &ListEnd, _: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        let len = self.tab().filtered_indices.len();
        if len > 0 {
            self.move_selection_to(len - 1, cx);
        }
    }

    fn on_list_page_up(&mut self, _: &ListPageUp, _: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some() {
            self.move_palette_selection(-6, cx);
            return;
        }
        if self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        let len = self.tab().filtered_indices.len();
        if len == 0 {
            return;
        }
        let step = self.visible_row_page_size();
        let next = self.tab().focused_vis.unwrap_or(0).saturating_sub(step);
        self.move_selection_to(next, cx);
    }

    fn on_list_page_down(&mut self, _: &ListPageDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some() {
            self.move_palette_selection(6, cx);
            return;
        }
        if self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
        {
            return;
        }
        if self.tab().is_recycle_bin {
            return;
        }
        let len = self.tab().filtered_indices.len();
        if len == 0 {
            return;
        }
        let step = self.visible_row_page_size();
        let next = (self.tab().focused_vis.unwrap_or(0) + step).min(len - 1);
        self.move_selection_to(next, cx);
    }

    fn on_dismiss_overlay(&mut self, _: &DismissOverlay, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_some() {
            self.close_command_palette(Some(window), cx);
            return;
        }
        if self.quick_look.is_some() {
            self.close_quick_look(Some(window), cx);
            return;
        }
        if self.batch_rename.is_some() {
            self.close_batch_rename(Some(window), cx);
            return;
        }
        if self.duplicate_finder.is_some() {
            self.close_duplicate_finder(Some(window), cx);
            return;
        }
        if self.properties_modal.is_some() {
            self.close_properties_modal(Some(window), cx);
            return;
        }
        let mut changed = false;
        if self.rename_state.is_some() {
            self.rename_state = None;
            changed = true;
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            changed = true;
        }
        if self.custom_shell_menu.is_some() {
            self.close_custom_shell_menu(cx);
            changed = true;
        }
        if self.sort_menu_open {
            self.sort_menu_open = false;
            changed = true;
        }
        if self.path_editing {
            self.path_editing = false;
            changed = true;
        }
        if self.op_error.is_some() {
            self.op_error = None;
            changed = true;
        }
        if !changed && self.settings_open {
            self.settings_open = false;
            changed = true;
        }
        if !changed && !self.tab().filter_query.is_empty() {
            self.clear_filter(cx);
            return;
        }
        if changed {
            window.focus(&self.focus_handle);
            cx.notify();
        }
    }

    fn on_zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.step_zoom(10, window, cx);
    }

    fn on_zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.step_zoom(-10, window, cx);
    }

    fn on_zoom_reset(&mut self, _: &ZoomReset, window: &mut Window, cx: &mut Context<Self>) {
        self.set_zoom(ZOOM_DEFAULT, window, cx);
    }

    pub fn show_status_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.status_toast = Some(msg.into());
        self.status_toast_gen = self.status_toast_gen.saturating_add(1);
        let gen = self.status_toast_gen;
        cx.notify();
        cx.spawn(async move |this, cx| {
            Timer::after(Duration::from_secs(3)).await;
            let _ = this.update(cx, |app, cx| {
                if app.status_toast_gen == gen {
                    app.status_toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn trigger_undo_or_redo(&mut self, is_undo: bool, cx: &mut Context<Self>) {
        if self.undo_in_flight {
            return;
        }
        let popped = if is_undo {
            self.undo_stack.pop_for_undo()
        } else {
            self.undo_stack.pop_for_redo()
        };
        let Some(entry) = popped else {
            return;
        };
        self.undo_in_flight = true;
        self.op_error = None;
        self.watcher.suppress_for(Duration::from_millis(400));
        let rx = if is_undo {
            run_undo_step_async(entry)
        } else {
            run_redo_step_async(entry)
        };
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rx.recv_async().await;
            let _ = this.update(cx, |app, cx| {
                app.undo_in_flight = false;
                match res {
                    Ok(Ok(outcome)) => {
                        app.apply_undo_redo_outcome(is_undo, outcome, cx);
                    }
                    Ok(Err((entry, msg))) => {
                        if is_undo {
                            app.undo_stack.restore_failed_undo(entry);
                        } else {
                            app.undo_stack.restore_failed_redo(entry);
                        }
                        app.op_error = Some(msg);
                        cx.notify();
                    }
                    Err(_) => {
                        app.op_error = Some("Undo/redo worker disconnected".to_string());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn apply_undo_redo_outcome(
        &mut self,
        is_undo: bool,
        outcome: UndoStepOutcome,
        cx: &mut Context<Self>,
    ) {
        let action_name = outcome.action_name;
        if is_undo {
            self.undo_stack.commit_undone(outcome.entry);
        } else {
            self.undo_stack.commit_redone(outcome.entry);
        }
        self.watcher.suppress_for(Duration::from_millis(400));

        let mut affected_norms = HashSet::new();
        for dir in &outcome.affected_dirs {
            self.dir_cache.invalidate(dir);
            affected_norms.insert(normalize_cmp_path(dir));
        }

        let active_id = self.tab().id;
        let select_target = outcome
            .select_in_dir
            .as_ref()
            .map(|(dir, names)| (normalize_cmp_path(dir), names.clone()));

        let mut to_rescan = Vec::new();
        let mut recycle_ids = Vec::new();
        for tab in &mut self.tabs {
            if tab.is_recycle_bin {
                if outcome.touched_recycle_bin {
                    recycle_ids.push(tab.id);
                }
            } else {
                let tab_norm = normalize_cmp_path(&tab.path);
                if affected_norms.contains(&tab_norm) {
                    if tab.id == active_id {
                        if let Some((ref sel_dir_norm, ref names)) = select_target {
                            if sel_dir_norm == &tab_norm {
                                if names.len() == 1 {
                                    tab.pending_select_name = Some((names[0].clone(), false));
                                } else if !names.is_empty() {
                                    tab.pending_select_names = names.clone();
                                }
                            }
                        }
                    }
                    to_rescan.push(tab.id);
                }
            }
        }
        if self.right_pane.is_recycle_bin {
            if outcome.touched_recycle_bin {
                recycle_ids.push(self.right_pane.id);
            }
        } else {
            let right_norm = normalize_cmp_path(&self.right_pane.path);
            if affected_norms.contains(&right_norm) {
                if self.right_pane.id == active_id {
                    if let Some((ref sel_dir_norm, ref names)) = select_target {
                        if sel_dir_norm == &right_norm {
                            if names.len() == 1 {
                                self.right_pane.pending_select_name =
                                    Some((names[0].clone(), false));
                            } else if !names.is_empty() {
                                self.right_pane.pending_select_names = names.clone();
                            }
                        }
                    }
                }
                to_rescan.push(self.right_pane.id);
            }
        }

        for id in to_rescan {
            self.start_scan_for_tab_id(id, false, cx);
        }
        for id in recycle_ids {
            self.reload_recycle_bin_for_id(id, cx);
        }
        self.start_sidebar_roots(cx);

        let toast_msg = if is_undo {
            format!("Undid {action_name} · Ctrl+Y to redo")
        } else {
            format!("Redid {action_name}")
        };
        self.show_status_toast(toast_msg, cx);
    }

    fn on_undo_op(&mut self, _: &UndoOp, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.rename_state.is_some()
            || self.path_editing
        {
            cx.propagate();
            return;
        }
        self.trigger_undo_or_redo(true, cx);
    }

    fn on_redo_op(&mut self, _: &RedoOp, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_text_input_focused(window, cx)
            || self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.custom_shell_menu.is_some()
            || self.rename_state.is_some()
            || self.path_editing
        {
            cx.propagate();
            return;
        }
        self.trigger_undo_or_redo(false, cx);
    }

    fn on_internal_drag_move(
        &mut self,
        ev: &DragMoveEvent<DraggedFiles>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ole_drag_in_flight {
            return;
        }
        let vp = window.viewport_size();
        let x = f32::from(ev.event.position.x);
        let y = f32::from(ev.event.position.y);
        let w = f32::from(vp.width);
        let h = f32::from(vp.height);
        let edge = 4.0f32;
        if x > edge && y > edge && x < (w - edge) && y < (h - edge) {
            return;
        }
        let paths = ev.drag(cx).paths.clone();
        if paths.is_empty() {
            return;
        }
        self.ole_drag_in_flight = true;
        cx.stop_active_drag(window);
        cx.stop_propagation();
        cx.notify();

        // Spawn onto the GPUI foreground executor so DoDragDrop runs with zero AppCell borrows.
        cx.spawn(async move |this, cx| {
            let result = start_ole_drag_out(&paths);
            let _ = this.update(cx, |app, cx| {
                app.ole_drag_in_flight = false;
                match result {
                    Ok(OleDragOutcome::Moved | OleDragOutcome::Cancelled) => {
                        app.watcher.suppress_for(Duration::from_millis(400));
                        let mut parent_norms = HashSet::new();
                        for p in &paths {
                            app.dir_cache.invalidate_tree(p);
                            if let Some(parent) = p.parent() {
                                app.dir_cache.invalidate(parent);
                                parent_norms.insert(normalize_cmp_path(parent));
                            }
                        }
                        let mut to_rescan = Vec::new();
                        for tab in &app.tabs {
                            if !tab.is_recycle_bin
                                && parent_norms.contains(&normalize_cmp_path(&tab.path))
                            {
                                to_rescan.push(tab.id);
                            }
                        }
                        if !app.right_pane.is_recycle_bin
                            && parent_norms.contains(&normalize_cmp_path(&app.right_pane.path))
                        {
                            to_rescan.push(app.right_pane.id);
                        }
                        for id in to_rescan {
                            app.start_scan_for_tab_id(id, false, cx);
                        }
                        app.start_sidebar_roots(cx);
                    }
                    Ok(OleDragOutcome::Copied) => {}
                    Err(msg) => {
                        app.op_error = Some(msg);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_custom_shell_menu(&mut self, cx: &mut Context<Self>) {
        self.custom_shell_menu_gen = self.custom_shell_menu_gen.wrapping_add(1);
        let Some(mut menu) = self.custom_shell_menu.take() else {
            return;
        };
        if let Some(session) = menu.session.take() {
            session.close();
            drop(session);
        }
        let mut imgs = Vec::new();
        collect_custom_shell_entries_images(menu.entries, &mut imgs);
        for sub in menu.open_submenus {
            collect_custom_shell_entries_images(sub.entries, &mut imgs);
        }
        Self::drop_images_safe(imgs, cx);
    }

    pub fn collapse_custom_shell_submenus_from(&mut self, depth: usize, cx: &mut Context<Self>) {
        let Some(menu) = self.custom_shell_menu.as_mut() else {
            return;
        };
        if menu.open_submenus.len() <= depth {
            return;
        }
        let mut imgs = Vec::new();
        for sub in menu.open_submenus.drain(depth..) {
            collect_custom_shell_entries_images(sub.entries, &mut imgs);
        }
        Self::drop_images_safe(imgs, cx);
        cx.notify();
    }

    pub fn open_custom_shell_submenu(
        &mut self,
        depth: usize,
        row_idx: usize,
        menu_pos: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.custom_shell_menu.as_mut() else {
            return;
        };
        let path = if depth == 0 {
            vec![menu_pos]
        } else {
            let Some(parent) = menu.open_submenus.get(depth - 1) else {
                return;
            };
            let mut next = parent.path.clone();
            next.push(menu_pos);
            next
        };
        if menu
            .open_submenus
            .get(depth)
            .is_some_and(|existing| existing.path == path)
        {
            return;
        }
        let mut imgs = Vec::new();
        for sub in menu.open_submenus.drain(depth..) {
            collect_custom_shell_entries_images(sub.entries, &mut imgs);
        }
        Self::drop_images_safe(imgs, cx);

        let Some(rx) = menu
            .session
            .as_ref()
            .map(|session| session.expand_submenu_async(path.clone()))
        else {
            cx.notify();
            return;
        };
        let gen = menu.generation;
        let target_path = path.clone();
        menu.open_submenus.push(CustomShellSubmenu {
            path,
            anchor_row_idx: row_idx,
            loading: true,
            entries: Vec::new(),
            error: None,
            scroll_handle: ScrollHandle::new(),
        });
        cx.notify();

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    let Some(menu) = app.custom_shell_menu.as_mut() else {
                        return;
                    };
                    if menu.generation != gen {
                        return;
                    }
                    let Some(sub) = menu.open_submenus.get_mut(depth) else {
                        return;
                    };
                    if sub.path != target_path {
                        return;
                    }
                    sub.loading = false;
                    match res {
                        Ok(items) => {
                            sub.entries = shell_menu_entries_from_items(items);
                            sub.error = None;
                        }
                        Err(msg) => {
                            sub.error = Some(msg);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn invoke_custom_shell_menu_item(&mut self, cmd_id: u32, cx: &mut Context<Self>) {
        self.custom_shell_menu_gen = self.custom_shell_menu_gen.wrapping_add(1);
        let Some(mut menu) = self.custom_shell_menu.take() else {
            return;
        };
        let mut imgs = Vec::new();
        collect_custom_shell_entries_images(menu.entries, &mut imgs);
        for sub in menu.open_submenus {
            collect_custom_shell_entries_images(sub.entries, &mut imgs);
        }
        Self::drop_images_safe(imgs, cx);

        let pane = menu.pane;
        let affected_dir = menu.affected_dir;
        let Some(session) = menu.session.take() else {
            cx.notify();
            return;
        };
        self.set_active_pane(pane, cx);
        cx.notify();

        let rx = session.invoke_async(cmd_id);
        cx.spawn(async move |this, cx| {
            let _keep_session = session;
            if let Ok(res) = rx.recv_async().await {
                Self::handle_shell_menu_outcome(this, affected_dir, res, cx).await;
            }
        })
        .detach();
    }

    pub fn open_native_shell_menu_fallback(&mut self, cx: &mut Context<Self>) {
        let Some((pane, affected_dir, req)) = self
            .custom_shell_menu
            .as_ref()
            .map(|menu| (menu.pane, menu.affected_dir.clone(), menu.req.clone()))
        else {
            return;
        };
        self.close_custom_shell_menu(cx);
        self.set_active_pane(pane, cx);
        cx.notify();

        cx.spawn(async move |this, cx| {
            // Give the previous session STA thread a brief moment to release SHELL_MENU_OPEN.
            Timer::after(Duration::from_millis(35)).await;
            let mut res = show_shell_context_menu_async(req.clone()).recv_async().await;
            let mut retries = 0u8;
            while matches!(res, Ok(Ok(ShellMenuOutcome::Busy))) && retries < 8 {
                retries += 1;
                Timer::after(Duration::from_millis(25)).await;
                res = show_shell_context_menu_async(req.clone()).recv_async().await;
            }
            if let Ok(outcome) = res {
                Self::handle_shell_menu_outcome(this, affected_dir, outcome, cx).await;
            }
        })
        .detach();
    }

    async fn handle_shell_menu_outcome(
        this: gpui::WeakEntity<Self>,
        affected_dir: PathBuf,
        res: Result<ShellMenuOutcome, String>,
        cx: &mut gpui::AsyncApp,
    ) {
        match res {
            Ok(ShellMenuOutcome::Invoked) => {
                Timer::after(Duration::from_millis(150)).await;
                let _ = this.update(cx, |app, cx| {
                    app.watcher.suppress_for(Duration::from_millis(400));
                    app.dir_cache.invalidate_tree(&affected_dir);
                    let affected_norm = normalize_cmp_path(&affected_dir);
                    let mut to_rescan = Vec::new();
                    let mut recycle_ids = Vec::new();
                    for tab in &app.tabs {
                        if tab.is_recycle_bin {
                            recycle_ids.push(tab.id);
                        } else if normalize_cmp_path(&tab.path) == affected_norm {
                            to_rescan.push(tab.id);
                        }
                    }
                    if app.right_pane.is_recycle_bin {
                        recycle_ids.push(app.right_pane.id);
                    } else if normalize_cmp_path(&app.right_pane.path) == affected_norm {
                        to_rescan.push(app.right_pane.id);
                    }
                    for id in to_rescan {
                        app.start_scan_for_tab_id(id, true, cx);
                    }
                    for id in recycle_ids {
                        app.reload_recycle_bin_for_id(id, cx);
                    }
                    app.start_sidebar_roots(cx);
                    cx.notify();
                });
            }
            Ok(ShellMenuOutcome::RecycleItems(targets)) => {
                let _ = this.update(cx, |app, cx| {
                    if !targets.is_empty() {
                        app.submit_file_op(FileOpRequest::DeleteToRecycleBin { targets });
                        cx.notify();
                    }
                });
            }
            Ok(ShellMenuOutcome::ShowProperties(paths)) => {
                let _ = this.update(cx, |app, cx| {
                    app.show_properties_for_paths(paths, cx);
                });
            }
            Ok(ShellMenuOutcome::Cancelled) => {}
            Ok(ShellMenuOutcome::Busy) => {
                let _ = this.update(cx, |app, cx| {
                    app.show_status_toast("Context menu is already open", cx);
                });
            }
            Err(msg) => {
                let _ = this.update(cx, |app, cx| {
                    app.op_error = Some(msg);
                    cx.notify();
                });
            }
        }
    }

    pub fn open_shell_context_menu_for_pane(
        &mut self,
        pane: PaneId,
        target: ShellMenuTarget,
        window_pos: Option<Point<Pixels>>,
        extended_verbs: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let prev_context_pos = self.context_menu.as_ref().map(|m| m.position);
        self.close_custom_shell_menu(cx);
        self.context_menu = None;
        self.sort_menu_open = false;
        if self.pane(pane).is_recycle_bin {
            cx.notify();
            return;
        }
        let bounds = window.bounds();
        let menu_pos = window_pos
            .or(prev_context_pos)
            .unwrap_or_else(|| Point::new(bounds.size.width * 0.5, bounds.size.height * 0.4));

        let dark_mode = !self.theme.is_light;
        let pane_dir = self.pane(pane).path.clone();
        let (affected_dir, req) = match target {
            ShellMenuTarget::AutoSelection => {
                let selected = self.selected_paths_in_pane(pane);
                if !selected.is_empty() {
                    (
                        pane_dir,
                        ShellMenuRequest::Items {
                            paths: selected,
                            screen_pos: None,
                            extended_verbs,
                            dark_mode,
                        },
                    )
                } else {
                    (
                        pane_dir.clone(),
                        ShellMenuRequest::FolderBackground {
                            dir: pane_dir,
                            screen_pos: None,
                            extended_verbs,
                            dark_mode,
                        },
                    )
                }
            }
            ShellMenuTarget::ExplicitItems(paths) => {
                if paths.is_empty() {
                    (
                        pane_dir.clone(),
                        ShellMenuRequest::FolderBackground {
                            dir: pane_dir,
                            screen_pos: None,
                            extended_verbs,
                            dark_mode,
                        },
                    )
                } else {
                    let parent = paths[0]
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or(pane_dir);
                    (
                        parent,
                        ShellMenuRequest::Items {
                            paths,
                            screen_pos: None,
                            extended_verbs,
                            dark_mode,
                        },
                    )
                }
            }
            ShellMenuTarget::FolderBackground(dir) => (
                dir.clone(),
                ShellMenuRequest::FolderBackground {
                    dir,
                    screen_pos: None,
                    extended_verbs,
                    dark_mode,
                },
            ),
        };

        self.custom_shell_menu_gen = self.custom_shell_menu_gen.wrapping_add(1);
        let gen = self.custom_shell_menu_gen;
        self.custom_shell_menu = Some(CustomShellMenuState {
            generation: gen,
            pane,
            affected_dir,
            req: req.clone(),
            position: menu_pos,
            loading: true,
            error: None,
            session: None,
            entries: Vec::new(),
            open_submenus: Vec::new(),
            scroll_handle: ScrollHandle::new(),
        });
        cx.notify();

        let rx = open_shell_menu_session_async(req);
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv_async().await {
                let _ = this.update(cx, |app, cx| {
                    let is_current = app
                        .custom_shell_menu
                        .as_ref()
                        .is_some_and(|m| m.generation == gen);
                    if !is_current {
                        if let Ok((session, _)) = res {
                            session.close();
                            drop(session);
                        }
                        return;
                    }
                    match res {
                        Ok((session, items)) => {
                            let entries = shell_menu_entries_from_items(items);
                            if let Some(menu) = app.custom_shell_menu.as_mut() {
                                menu.session = Some(session);
                                menu.entries = entries;
                                menu.loading = false;
                            }
                            cx.notify();
                        }
                        Err(msg) => {
                            if let Some(menu) = app.custom_shell_menu.as_mut() {
                                menu.loading = false;
                                menu.error = Some(msg);
                            }
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    fn on_show_shell_context_menu(
        &mut self,
        _: &ShowShellContextMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_text_input_focused(window, cx)
            || self.command_palette.is_some()
            || self.batch_rename.is_some()
            || self.duplicate_finder.is_some()
            || self.quick_look.is_some()
            || self.properties_modal.is_some()
            || self.rename_state.is_some()
            || self.path_editing
        {
            cx.propagate();
            return;
        }
        if self.custom_shell_menu.is_some() {
            // Second Shift+F10 opens the keyboard-navigable native Windows menu directly.
            self.open_native_shell_menu_fallback(cx);
            return;
        }
        let pane = self.current_pane();
        let bounds = window.bounds();
        let menu_pos = self
            .context_menu
            .as_ref()
            .map(|m| m.position)
            .unwrap_or_else(|| Point::new(bounds.size.width * 0.5, bounds.size.height * 0.4));
        self.open_shell_context_menu_for_pane(
            pane,
            ShellMenuTarget::AutoSelection,
            Some(menu_pos),
            false,
            window,
            cx,
        );
    }

    fn visible_row_page_size(&self) -> usize {
        let h = self.tab().scroll_handle.0.borrow().base_handle.bounds().size.height;
        let row_h = (32.0 * self.zoom_scale()).max(20.0);
        let rows = (f32::from(h) / row_h).floor() as usize;
        rows.max(8)
    }

    fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.pending_focus.take() {
            match target {
                PendingFocus::RenameInput => window.focus(&self.rename_input.focus_handle(cx)),
                PendingFocus::PaletteInput => {
                    if let Some(pal) = self.command_palette.as_ref() {
                        window.focus(&pal.input.focus_handle(cx));
                    }
                }
                PendingFocus::BatchRenameFindInput => {
                    if let Some(br) = self.batch_rename.as_ref() {
                        window.focus(&br.find_input.focus_handle(cx));
                    }
                }
                PendingFocus::AppRoot => window.focus(&self.focus_handle),
            }
        }
    }
}

struct PreviewThumbMetaShim;
impl PreviewThumbMetaShim {
    fn with_dims(width: u32, height: u32, orig_w: u32, orig_h: u32) -> PreviewData {
        PreviewData::Image(oxidir::fs::PreviewThumb {
            width,
            height,
            orig_w,
            orig_h,
            bgra_pixels: Arc::new(Vec::new()),
        })
    }
}

impl Focusable for ChalzFilesApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ChalzFilesApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.applied_dwm_corners && window.is_window_active() {
            self.applied_dwm_corners = true;
            #[cfg(target_os = "windows")]
            unsafe {
                use windows::Win32::Graphics::Dwm::{
                    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
                    DwmSetWindowAttribute,
                };
                use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
                let hwnd = GetForegroundWindow();
                if !hwnd.0.is_null() {
                    let pref = DWMWCP_ROUND;
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_WINDOW_CORNER_PREFERENCE,
                        &pref as *const DWM_WINDOW_CORNER_PREFERENCE as *const _,
                        std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
                    );
                }
            }
        }
        self.last_viewport_w = window.viewport_size().width;
        self.apply_pending_focus(window, cx);

        let t = self.theme;
        let z = self.zoom_scale();
        let show_sidebar = self.config.sidebar_open;
        let split_open = self.config.split_open;
        let show_preview = self.effective_preview_open(self.last_viewport_w);
        let sort_menu_open = self.sort_menu_open;
        let context_menu = self.context_menu.clone();
        let has_custom_shell_menu = self.custom_shell_menu.is_some();
        let show_quick_look = self.quick_look.is_some();
        let show_batch_rename = self.batch_rename.is_some();
        let show_duplicate_finder = self.duplicate_finder.is_some();
        let show_properties_modal = self.properties_modal.is_some();
        let show_command_palette = self.command_palette.is_some();
        let is_maximized = window.is_maximized();

        div()
            .id("chalz-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .when(!is_maximized, |el| el.rounded(px(8.0)))
            .overflow_hidden()
            .bg(t.root_bg())
            .text_color(t.text_primary)
            .font_family(self.config.font.family())
            .key_context("ChalzFiles")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_toggle_sidebar))
            .on_action(cx.listener(Self::on_toggle_split_view))
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_focus_path))
            .on_action(cx.listener(Self::on_focus_filter))
            .on_action(cx.listener(Self::on_toggle_preview))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_copy_items))
            .on_action(cx.listener(Self::on_copy_as_path))
            .on_action(cx.listener(Self::on_cut_items))
            .on_action(cx.listener(Self::on_paste_items))
            .on_action(cx.listener(Self::on_new_folder))
            .on_action(cx.listener(Self::on_show_properties))
            .on_action(cx.listener(Self::on_nav_back))
            .on_action(cx.listener(Self::on_nav_forward))
            .on_action(cx.listener(Self::on_nav_up))
            .on_action(cx.listener(Self::on_start_rename))
            .on_action(cx.listener(Self::on_refresh_tab))
            .on_action(cx.listener(Self::on_delete_items))
            .on_action(cx.listener(Self::on_open_selected))
            .on_action(cx.listener(Self::on_list_up))
            .on_action(cx.listener(Self::on_list_down))
            .on_action(cx.listener(Self::on_list_left))
            .on_action(cx.listener(Self::on_list_right))
            .on_action(cx.listener(Self::on_list_home))
            .on_action(cx.listener(Self::on_list_end))
            .on_action(cx.listener(Self::on_list_page_up))
            .on_action(cx.listener(Self::on_list_page_down))
            .on_action(cx.listener(Self::on_toggle_quick_look))
            .on_action(cx.listener(Self::on_open_command_palette))
            .on_action(cx.listener(Self::on_dismiss_overlay))
            .on_action(cx.listener(Self::on_undo_op))
            .on_action(cx.listener(Self::on_redo_op))
            .on_action(cx.listener(Self::on_show_shell_context_menu))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_drag_move::<DraggedFiles>(cx.listener(Self::on_internal_drag_move))
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, window, cx| {
                if ev.modifiers.control {
                    let dy = ev.delta.pixel_delta(px(20.0)).y;
                    if dy > px(0.0) {
                        this.step_zoom(10, window, cx);
                        cx.stop_propagation();
                    } else if dy < px(0.0) {
                        this.step_zoom(-10, window, cx);
                        cx.stop_propagation();
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    this.go_back(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| {
                    this.go_forward(cx);
                }),
            )
            .child(titlebar::render_titlebar(self, window, cx))
            .child(toolbar::render_toolbar(self, window, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p(px((8.0 * z).round()))
                    .gap(px((8.0 * z).round()))
                    .when(show_sidebar, |el| el.child(sidebar::render_sidebar(self, cx)))
                    .child(if self.settings_open {
                        settings::render_settings(self, window, cx).into_any_element()
                    } else if split_open {
                        div()
                            .flex()
                            .flex_row()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap(px((8.0 * z).round()))
                            .child(file_list::render_file_list(self, PaneId::Left, window, cx))
                            .child(file_list::render_file_list(self, PaneId::Right, window, cx))
                            .into_any_element()
                    } else {
                        file_list::render_file_list(self, PaneId::Left, window, cx)
                            .into_any_element()
                    })
                    .when(show_preview, |el| {
                        el.child(preview_pane::render_preview_pane(self, cx))
                    }),
            )
            .child(status_bar::render_status_bar(self, cx))
            .when(sort_menu_open, |el| {
                el.child(toolbar::render_sort_popover(self, cx))
            })
            .when_some(context_menu, |el, menu| {
                el.child(file_list::render_context_menu(self, &menu, window, cx))
            })
            .when(has_custom_shell_menu, |el| {
                el.child(file_list::render_custom_shell_menu(self, window, cx))
            })
            .when(show_quick_look, |el| {
                el.child(render_quick_look_modal(self, window, cx))
            })
            .when(show_batch_rename, |el| {
                el.child(render_batch_rename_modal(self, window, cx))
            })
            .when(show_duplicate_finder, |el| {
                el.child(render_duplicate_finder_modal(self, window, cx))
            })
            .when(show_properties_modal, |el| {
                el.child(render_properties_modal(self, window, cx))
            })
            .when(show_command_palette, |el| {
                el.child(render_command_palette_modal(self, window, cx))
            })
    }
}

fn cycle_tristate_attr(current: Option<bool>, initial: Option<bool>) -> Option<bool> {
    match current {
        None => Some(true),
        Some(true) => Some(false),
        Some(false) => {
            if initial.is_none() {
                None
            } else {
                Some(true)
            }
        }
    }
}

fn shell_menu_icon_to_render_image(icon: ShellMenuIcon) -> Option<Arc<RenderImage>> {
    let buf = RgbaImage::from_raw(icon.width, icon.height, icon.bgra)?;
    Some(Arc::new(RenderImage::new([Frame::new(buf)])))
}

fn shell_menu_entries_from_items(items: Vec<ShellMenuItem>) -> Vec<CustomShellMenuEntry> {
    items
        .into_iter()
        .map(|mut item| {
            let icon_image = item.icon.take().and_then(shell_menu_icon_to_render_image);
            CustomShellMenuEntry { item, icon_image }
        })
        .collect()
}

fn collect_custom_shell_entries_images(
    entries: Vec<CustomShellMenuEntry>,
    out: &mut Vec<Arc<RenderImage>>,
) {
    for entry in entries {
        if let Some(img) = entry.icon_image {
            out.push(img);
        }
    }
}

pub fn normalize_cmp_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let trimmed = stripped.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{trimmed}\\").to_ascii_lowercase()
    } else {
        trimmed.to_ascii_lowercase()
    }
}

pub fn is_self_or_descendant(src: &Path, dest: &Path) -> bool {
    let s = normalize_cmp_path(src);
    let d = normalize_cmp_path(dest);
    if s == d {
        return true;
    }
    let prefix = if s.ends_with('\\') {
        s
    } else {
        format!("{s}\\")
    };
    d.starts_with(&prefix)
}
