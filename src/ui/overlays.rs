use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use oxidir::fs::{
    BatchRenameRow, BatchRenameSpec, BatchRenameTarget, BatchRowStatus, CaseMode, DuplicateGroup,
    DuplicateStage, FileEntry, IconCategory, ItemProperties, PropertiesKind, QuickLookData,
    SearchHit, ZipEntryInfo, extension_info, format_filetime_detailed, format_filetime_local,
    format_size, intern_extension, preview_batch_rename,
};
use gpui::{
    Context, Entity, IntoElement, MouseButton, ObjectFit, RenderImage, ScrollHandle, SharedString,
    UniformListScrollHandle, Window, div, img, prelude::*, px, relative, rgba, svg, uniform_list,
};

use crate::ui::icons::{category_icon_color, category_icon_path};
use crate::ui::text_input::ChalzInput;
use crate::ui::theme::ThemeColors;
use crate::ui::titlebar::format_thousands;
use crate::ui::{ChalzFilesApp, PaneId};

pub struct QuickLookState {
    pub pane: PaneId,
    pub vis_ix: usize,
    pub total_vis: usize,
    pub path: PathBuf,
    pub entry: FileEntry,
    pub generation: u64,
    pub loading: bool,
    pub data: Option<QuickLookData>,
    pub image: Option<Arc<RenderImage>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteCommandId {
    ToggleSplitView,
    OpenSettings,
    ThemeObsidian,
    ThemeMidnight,
    ThemePureBlack,
    ThemeFrostedLight,
    ToggleIconStyle,
    BatchRenameSelected,
    FindDuplicatesInFolder,
    CalculateFolderSizes,
    CompressSelectedToZip,
    NewFolder,
    NewTextDocument,
    UndoLastOperation,
    ShowMoreOptions,
    EmptyRecycleBin,
    TrimMemory,
    CheckForUpdates,
}

#[derive(Debug, Clone)]
pub struct PaletteCommandDef {
    pub id: PaletteCommandId,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub icon: &'static str,
    pub shortcut: Option<&'static str>,
    pub keywords: &'static str,
}

#[derive(Debug, Clone)]
pub enum PaletteRow {
    Command(PaletteCommandDef),
    Hit(SearchHit),
}

pub const PALETTE_COMMANDS: &[PaletteCommandDef] = &[
    PaletteCommandDef {
        id: PaletteCommandId::ToggleSplitView,
        title: "Toggle Split View",
        subtitle: "Show or hide dual-pane side-by-side browsing",
        icon: "icons/columns.svg",
        shortcut: Some("F3"),
        keywords: "split dual pane view",
    },
    PaletteCommandDef {
        id: PaletteCommandId::OpenSettings,
        title: "Open Settings",
        subtitle: "Configure appearance, typography, behavior, and startup",
        icon: "icons/settings.svg",
        shortcut: None,
        keywords: "preferences config options",
    },
    PaletteCommandDef {
        id: PaletteCommandId::ThemeObsidian,
        title: "Theme: Obsidian",
        subtitle: "Smoked obsidian dark glass",
        icon: "icons/eye.svg",
        shortcut: None,
        keywords: "theme dark obsidian glass",
    },
    PaletteCommandDef {
        id: PaletteCommandId::ThemeMidnight,
        title: "Theme: Midnight",
        subtitle: "Deep slate glass with icy cyan accents",
        icon: "icons/eye.svg",
        shortcut: None,
        keywords: "theme midnight slate blue cyan",
    },
    PaletteCommandDef {
        id: PaletteCommandId::ThemePureBlack,
        title: "Theme: Pure Black",
        subtitle: "Opaque OLED black surface",
        icon: "icons/eye.svg",
        shortcut: None,
        keywords: "theme oled pure black opaque",
    },
    PaletteCommandDef {
        id: PaletteCommandId::ThemeFrostedLight,
        title: "Theme: Frosted Light",
        subtitle: "Daylight frosted glass appearance",
        icon: "icons/eye.svg",
        shortcut: None,
        keywords: "theme light frosted white daylight",
    },
    PaletteCommandDef {
        id: PaletteCommandId::ToggleIconStyle,
        title: "Toggle Colorful / Monochrome Icons",
        subtitle: "Switch file category icons between vivid colors and neutral monochrome",
        icon: "icons/layout-grid.svg",
        shortcut: None,
        keywords: "icon style colorful monochrome",
    },
    PaletteCommandDef {
        id: PaletteCommandId::BatchRenameSelected,
        title: "Batch Rename Selected...",
        subtitle: "Find/replace, numbering, prefix/suffix, and case transform",
        icon: "icons/pencil.svg",
        shortcut: Some("F2"),
        keywords: "multi rename bulk pattern",
    },
    PaletteCommandDef {
        id: PaletteCommandId::FindDuplicatesInFolder,
        title: "Find Duplicates in Folder...",
        subtitle: "Scan active folder for identical SHA-256 files",
        icon: "icons/layers.svg",
        shortcut: None,
        keywords: "duplicate sha256 hash cleanup",
    },
    PaletteCommandDef {
        id: PaletteCommandId::CalculateFolderSizes,
        title: "Calculate Folder Sizes",
        subtitle: "Compute recursive byte totals for visible subfolders",
        icon: "icons/calculator.svg",
        shortcut: None,
        keywords: "folder size disk space",
    },
    PaletteCommandDef {
        id: PaletteCommandId::CompressSelectedToZip,
        title: "Compress Selected to ZIP",
        subtitle: "Archive selected files and folders into a .zip file",
        icon: "icons/cat-archive.svg",
        shortcut: None,
        keywords: "zip archive compress pack",
    },
    PaletteCommandDef {
        id: PaletteCommandId::NewFolder,
        title: "New Folder",
        subtitle: "Create a new folder in the active pane",
        icon: "icons/folder-plus.svg",
        shortcut: Some("Ctrl+Shift+N"),
        keywords: "mkdir create directory",
    },
    PaletteCommandDef {
        id: PaletteCommandId::NewTextDocument,
        title: "New Text Document",
        subtitle: "Create a blank .txt file in the active pane",
        icon: "icons/file-plus.svg",
        shortcut: None,
        keywords: "touch create file txt",
    },
    PaletteCommandDef {
        id: PaletteCommandId::UndoLastOperation,
        title: "Undo Last Operation",
        subtitle: "Revert the last rename, move, copy, create, or delete",
        icon: "icons/undo.svg",
        shortcut: Some("Ctrl+Z"),
        keywords: "undo revert history ctrl z",
    },
    PaletteCommandDef {
        id: PaletteCommandId::ShowMoreOptions,
        title: "Show More Options (Windows Menu)",
        subtitle: "Open the classic Windows Explorer shell context menu",
        icon: "icons/more-horizontal.svg",
        shortcut: Some("Shift+F10"),
        keywords: "shell context menu windows explorer show more options",
    },
    PaletteCommandDef {
        id: PaletteCommandId::EmptyRecycleBin,
        title: "Empty Recycle Bin",
        subtitle: "Open Recycle Bin and prompt to permanently empty",
        icon: "icons/recycle-bin.svg",
        shortcut: None,
        keywords: "trash bin empty clean",
    },
    PaletteCommandDef {
        id: PaletteCommandId::TrimMemory,
        title: "Trim Thumbnail & Preview Memory",
        subtitle: "Release cached GPU thumbnail and preview textures",
        icon: "icons/refresh.svg",
        shortcut: None,
        keywords: "ram vram gpu cache trim clear memory",
    },
    PaletteCommandDef {
        id: PaletteCommandId::CheckForUpdates,
        title: "Check for Updates",
        subtitle: "Check GitHub Releases for a newer OxiDIR build",
        icon: "icons/download.svg",
        shortcut: None,
        keywords: "update upgrade release version github self update",
    },
];

pub struct CommandPaletteState {
    pub input: Entity<ChalzInput>,
    pub query: String,
    pub root: PathBuf,
    pub search_gen: u64,
    pub scanning: bool,
    pub scanned_items: usize,
    pub truncated: bool,
    pub elapsed_ms: Option<u64>,
    pub error: Option<String>,
    pub hits: Vec<SearchHit>,
    pub selected_idx: usize,
    pub scroll_handle: UniformListScrollHandle,
}

impl CommandPaletteState {
    pub fn build_rows(&self) -> Vec<PaletteRow> {
        let trimmed = self.query.trim();
        let command_only = trimmed.is_empty() || trimmed.starts_with('>');
        let cmd_query = trimmed
            .strip_prefix('>')
            .unwrap_or(trimmed)
            .trim()
            .to_ascii_lowercase();

        let matching_cmds: Vec<PaletteRow> = PALETTE_COMMANDS
            .iter()
            .filter(|cmd| {
                if cmd_query.is_empty() {
                    true
                } else {
                    cmd.title.to_ascii_lowercase().contains(&cmd_query)
                        || cmd.subtitle.to_ascii_lowercase().contains(&cmd_query)
                        || cmd.keywords.contains(&cmd_query)
                }
            })
            .cloned()
            .map(PaletteRow::Command)
            .collect();

        if command_only {
            return matching_cmds;
        }

        let mut rows: Vec<PaletteRow> = matching_cmds.into_iter().take(4).collect();
        rows.extend(self.hits.iter().cloned().map(PaletteRow::Hit));
        rows
    }
}

pub struct BatchRenameState {
    pub tab_id: u64,
    pub dir: PathBuf,
    pub targets: Vec<BatchRenameTarget>,
    pub spec: BatchRenameSpec,
    pub rows: Vec<BatchRenameRow>,
    pub find_input: Entity<ChalzInput>,
    pub replace_input: Entity<ChalzInput>,
    pub prefix_input: Entity<ChalzInput>,
    pub suffix_input: Entity<ChalzInput>,
    pub running: bool,
    pub error: Option<String>,
}

impl BatchRenameState {
    pub fn recompute_preview(&mut self) {
        self.rows = preview_batch_rename(&self.dir, &self.targets, &self.spec);
    }
}

pub struct DuplicateFinderState {
    pub root: PathBuf,
    pub cancel: Arc<AtomicBool>,
    pub scanning: bool,
    pub stage: DuplicateStage,
    pub scanned_files: usize,
    pub candidates_done: usize,
    pub candidates_total: usize,
    pub current_path: String,
    pub groups: Vec<DuplicateGroup>,
    pub selected_paths: HashSet<PathBuf>,
    pub total_duplicate_files: usize,
    pub total_reclaimable_bytes: u64,
    pub elapsed_ms: Option<u64>,
    pub error: Option<String>,
    pub status_message: Option<String>,
}

pub struct PropertiesModalState {
    pub generation: u64,
    pub paths: Vec<PathBuf>,
    pub loading: bool,
    pub error: Option<String>,
    pub props: Option<ItemProperties>,
    pub name_input: Entity<ChalzInput>,
    pub name_draft: String,
    pub size_loading: bool,
    pub size_cancel: Arc<AtomicBool>,
    pub size_bytes: u64,
    pub size_on_disk_bytes: u64,
    pub contains_files: u64,
    pub contains_folders: u64,
    pub size_skipped_errors: u64,
    pub readonly_draft: Option<bool>,
    pub hidden_draft: Option<bool>,
    pub applying: bool,
    pub apply_error: Option<String>,
    pub hash_loading: bool,
    pub hash_cancel: Arc<AtomicBool>,
    pub sha256: Option<String>,
    pub hash_error: Option<String>,
    pub scroll_handle: ScrollHandle,
}

fn backdrop_color(t: &ThemeColors) -> gpui::Rgba {
    if t.is_light {
        rgba(0x0F172A66)
    } else {
        rgba(0x000000A8)
    }
}

pub fn render_quick_look_modal(
    app: &mut ChalzFilesApp,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let Some(ql) = app.quick_look.as_ref() else {
        return div().into_any_element();
    };

    let t = app.theme;
    let z = app.zoom_scale();
    let icon_style = app.config.icon_style;
    let vp = window.viewport_size();
    let card_w = (f32::from(vp.width) * 0.82).min(980.0 * z).max(440.0);
    let card_h = (f32::from(vp.height) * 0.82).min(680.0 * z).max(340.0);

    let entry = ql.entry.clone();
    let path = ql.path.clone();
    let vis_ix = ql.vis_ix;
    let total_vis = ql.total_vis.max(1);
    let loading = ql.loading;
    let data = ql.data.clone();
    let render_img = ql.image.clone();

    let icon_path = category_icon_path(entry.category);
    let icon_color = category_icon_color(entry.category, icon_style, &t);
    let size_text = if entry.is_dir() {
        "Folder".to_string()
    } else {
        format_size(entry.size).to_string()
    };
    let modified_text = {
        let m = entry.modified_label();
        if m.is_empty() {
            "—".to_string()
        } else {
            m.to_string()
        }
    };
    let meta_line = format!("{size_text} · {modified_text}");
    let can_prev = vis_ix > 0;
    let can_next = vis_ix + 1 < total_vis;
    let path_for_open = path.clone();
    let path_for_extract = path.clone();

    let body = if loading {
        ql_notice_box(
            icon_path,
            icon_color,
            "Loading Quick Look...",
            "Decoding preview off the UI thread",
            z,
            t,
        )
        .into_any_element()
    } else {
        match data {
            Some(QuickLookData::Image(thumb)) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .w_full()
                .gap(px((8.0 * z).round()))
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .p(px((12.0 * z).round()))
                        .rounded(px(12.0))
                        .bg(t.inset_bg)
                        .border_1()
                        .border_color(t.inset_border)
                        .overflow_hidden()
                        .when_some(render_img, |el, image| {
                            el.child(
                                img(image)
                                    .max_w_full()
                                    .max_h_full()
                                    .object_fit(ObjectFit::Contain)
                                    .rounded(px(6.0)),
                            )
                        })
                        .when(thumb.orig_w > 0, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .right(px((10.0 * z).round()))
                                    .bottom(px((10.0 * z).round()))
                                    .px(px((8.0 * z).round()))
                                    .py(px(3.0))
                                    .rounded(px(999.0))
                                    .bg(t.surface_elevated)
                                    .border_1()
                                    .border_color(t.glass_rim)
                                    .font_family("Cascadia Mono")
                                    .text_size(px(11.0 * z))
                                    .text_color(t.accent_primary)
                                    .child(format!("{} × {} px", thumb.orig_w, thumb.orig_h)),
                            )
                        }),
                )
                .into_any_element(),
            Some(QuickLookData::Text {
                snippet,
                truncated,
                line_count,
            }) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .w_full()
                .rounded(px(12.0))
                .bg(t.inset_bg)
                .border_1()
                .border_color(t.inset_border)
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px(px((12.0 * z).round()))
                        .py(px((6.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child(
                            div()
                                .font_family("Cascadia Mono")
                                .text_size(px(11.0 * z))
                                .text_color(t.text_secondary)
                                .child(format!("{} lines", format_thousands(line_count))),
                        )
                        .when(truncated, |el| {
                            el.child(
                                div()
                                    .text_size(px(11.0 * z))
                                    .text_color(t.text_muted)
                                    .child("Preview capped at 64 KB"),
                            )
                        }),
                )
                .child(
                    div()
                        .id("ql-text-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px((14.0 * z).round()))
                        .font_family("Cascadia Mono")
                        .text_size(px(12.0 * z))
                        .line_height(px(18.0 * z))
                        .text_color(t.text_primary)
                        .child(snippet.to_string()),
                )
                .into_any_element(),
            Some(QuickLookData::Zip(summary)) => {
                let total_entries = summary.total_entries;
                let total_unc = summary.total_uncompressed_bytes;
                let total_cmp = summary.total_compressed_bytes;
                let truncated = summary.truncated;
                let entries: Vec<ZipEntryInfo> = summary.entries;
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .rounded(px(12.0))
                    .bg(t.inset_bg)
                    .border_1()
                    .border_color(t.inset_border)
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px((10.0 * z).round()))
                            .px(px((12.0 * z).round()))
                            .py(px((8.0 * z).round()))
                            .border_b_1()
                            .border_color(t.border_hairline)
                            .bg(t.header_wash)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px((8.0 * z).round()))
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .text_size(px(12.0 * z))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(t.text_primary)
                                            .child(format!(
                                                "{} entries · {} uncompressed ({} compressed)",
                                                format_thousands(total_entries),
                                                format_size(total_unc),
                                                format_size(total_cmp),
                                            )),
                                    )
                                    .when(truncated, |el| {
                                        el.child(
                                            div()
                                                .text_size(px(11.0 * z))
                                                .text_color(t.text_muted)
                                                .child(format!(
                                                    "· showing first {}",
                                                    entries.len()
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .id("ql-zip-extract-here")
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px((6.0 * z).round()))
                                    .h(px((28.0 * z).round()))
                                    .px(px((10.0 * z).round()))
                                    .rounded(px(7.0))
                                    .bg(t.cta_bg)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.cta_hover))
                                    .active(|s| s.opacity(0.86))
                                    .text_size(px(11.5 * z))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.cta_text)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.close_quick_look(Some(window), cx);
                                        this.extract_zip_here(path_for_extract.clone(), cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/archive-extract.svg")
                                            .size(px(13.0 * z))
                                            .text_color(t.cta_text),
                                    )
                                    .child("Extract Here"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .px(px((12.0 * z).round()))
                            .h(px((26.0 * z).round()))
                            .border_b_1()
                            .border_color(t.border_hairline)
                            .text_size(px(10.5 * z))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.text_muted)
                            .child(div().flex_1().min_w_0().child("ARCHIVE PATH"))
                            .child(
                                div()
                                    .w(px((96.0 * z).round()))
                                    .flex()
                                    .justify_end()
                                    .child("SIZE"),
                            )
                            .child(
                                div()
                                    .w(px((96.0 * z).round()))
                                    .flex()
                                    .justify_end()
                                    .child("PACKED"),
                            ),
                    )
                    .child(
                        div()
                            .id("ql-zip-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(entries.into_iter().enumerate().map(|(ix, item)| {
                                div()
                                    .id(SharedString::from(format!("ql-zip-row-{ix}")))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .h(px((26.0 * z).round()))
                                    .px(px((12.0 * z).round()))
                                    .bg(if ix % 2 == 1 {
                                        t.surface_subtle
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px((6.0 * z).round()))
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(
                                                svg()
                                                    .path(if item.is_dir {
                                                        "icons/cat-folder.svg"
                                                    } else {
                                                        "icons/cat-default.svg"
                                                    })
                                                    .size(px(13.0 * z))
                                                    .flex_shrink_0()
                                                    .text_color(if item.is_dir {
                                                        category_icon_color(
                                                            IconCategory::Folder,
                                                            icon_style,
                                                            &t,
                                                        )
                                                    } else {
                                                        t.text_muted
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .font_family("Cascadia Mono")
                                                    .text_size(px(11.5 * z))
                                                    .text_color(t.text_primary)
                                                    .text_ellipsis()
                                                    .whitespace_nowrap()
                                                    .child(item.name.to_string()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px((96.0 * z).round()))
                                            .flex()
                                            .justify_end()
                                            .font_family("Cascadia Mono")
                                            .text_size(px(11.0 * z))
                                            .text_color(t.text_secondary)
                                            .child(if item.is_dir {
                                                "—".to_string()
                                            } else {
                                                format_size(item.uncompressed_size).to_string()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .w(px((96.0 * z).round()))
                                            .flex()
                                            .justify_end()
                                            .font_family("Cascadia Mono")
                                            .text_size(px(11.0 * z))
                                            .text_color(t.text_muted)
                                            .child(if item.is_dir {
                                                "—".to_string()
                                            } else {
                                                format_size(item.compressed_size).to_string()
                                            }),
                                    )
                            })),
                    )
                    .into_any_element()
            }
            Some(QuickLookData::Folder {
                item_count,
                dir_count,
                file_count,
                immediate_bytes,
            }) => ql_notice_box(
                "icons/cat-folder.svg",
                icon_color,
                &format!(
                    "{} items ({} folders, {} files)",
                    format_thousands(item_count),
                    format_thousands(dir_count),
                    format_thousands(file_count)
                ),
                &format!("{} immediate size · Press Enter to open folder", format_size(immediate_bytes)),
                z,
                t,
            )
            .into_any_element(),
            Some(QuickLookData::TooLarge { size_bytes }) => ql_notice_box(
                icon_path,
                icon_color,
                &format!("{} exceeds Quick Look limit", format_size(size_bytes)),
                "Press Enter to open in default application",
                z,
                t,
            )
            .into_any_element(),
            Some(QuickLookData::Binary) => ql_notice_box(
                icon_path,
                icon_color,
                "Binary file",
                "No inline text or image preview available",
                z,
                t,
            )
            .into_any_element(),
            Some(QuickLookData::Empty) => ql_notice_box(
                icon_path,
                icon_color,
                "Empty file (0 B)",
                "Nothing to preview",
                z,
                t,
            )
            .into_any_element(),
            Some(QuickLookData::Error(msg)) => ql_notice_box(
                "icons/alert-triangle.svg",
                t.danger,
                "Could not preview item",
                &msg,
                z,
                t,
            )
            .into_any_element(),
            None => ql_notice_box(
                icon_path,
                icon_color,
                "Preview unavailable",
                "Press Enter to open item",
                z,
                t,
            )
            .into_any_element(),
        }
    };

    div()
        .id("ql-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(backdrop_color(&t))
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_quick_look(Some(window), cx);
            }),
        )
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id("ql-card")
                .flex()
                .flex_col()
                .w(px(card_w.round()))
                .h(px(card_h.round()))
                .rounded(px(16.0))
                .overflow_hidden()
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.glass_rim)
                .shadow(t.glass_shadow())
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                // Header
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px((12.0 * z).round()))
                        .px(px((16.0 * z).round()))
                        .py(px((12.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((10.0 * z).round()))
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .w(px((32.0 * z).round()))
                                        .h(px((32.0 * z).round()))
                                        .rounded(px(8.0))
                                        .bg(t.inset_bg)
                                        .border_1()
                                        .border_color(t.inset_border)
                                        .flex_shrink_0()
                                        .child(
                                            svg()
                                                .path(icon_path)
                                                .size(px(17.0 * z))
                                                .text_color(icon_color),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px((8.0 * z).round()))
                                                .min_w_0()
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .text_size(px(14.0 * z))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(t.text_primary)
                                                        .text_ellipsis()
                                                        .whitespace_nowrap()
                                                        .child(entry.name.to_string()),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .px(px((7.0 * z).round()))
                                                        .py(px(2.0))
                                                        .rounded(px(999.0))
                                                        .bg(t.surface_subtle)
                                                        .border_1()
                                                        .border_color(t.inset_border)
                                                        .font_family("Cascadia Mono")
                                                        .text_size(px(10.5 * z))
                                                        .text_color(t.text_secondary)
                                                        .child(format!("{} / {}", vis_ix + 1, total_vis)),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5 * z))
                                                .text_color(t.text_muted)
                                                .child(meta_line),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((6.0 * z).round()))
                                .flex_shrink_0()
                                .child(ql_nav_btn(
                                    "ql-prev",
                                    "icons/chevron-left.svg",
                                    can_prev,
                                    z,
                                    t,
                                    cx.listener(|this, _, window, cx| {
                                        this.step_quick_look(-1, Some(window), cx);
                                    }),
                                ))
                                .child(ql_nav_btn(
                                    "ql-next",
                                    "icons/chevron-right.svg",
                                    can_next,
                                    z,
                                    t,
                                    cx.listener(|this, _, window, cx| {
                                        this.step_quick_look(1, Some(window), cx);
                                    }),
                                ))
                                .child(
                                    div()
                                        .id("ql-open-cta")
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px((5.0 * z).round()))
                                        .h(px((28.0 * z).round()))
                                        .px(px((11.0 * z).round()))
                                        .rounded(px(7.0))
                                        .bg(t.cta_bg)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.cta_hover))
                                        .active(|s| s.opacity(0.86))
                                        .text_size(px(12.0 * z))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.cta_text)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.close_quick_look(Some(window), cx);
                                            if path_for_open.is_dir() {
                                                this.navigate_to(path_for_open.clone(), true, cx);
                                            } else if let Err(e) = oxidir::fs::open_item(&path_for_open) {
                                                this.op_error = Some(e.to_string());
                                                cx.notify();
                                            }
                                        }))
                                        .child("Open (Enter)"),
                                )
                                .child(
                                    div()
                                        .id("ql-close")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px((28.0 * z).round()))
                                        .px(px((10.0 * z).round()))
                                        .rounded(px(7.0))
                                        .bg(t.surface_subtle)
                                        .border_1()
                                        .border_color(t.border_hairline)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.surface_hover))
                                        .active(|s| s.opacity(0.86))
                                        .text_size(px(12.0 * z))
                                        .text_color(t.text_secondary)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_quick_look(Some(window), cx);
                                        }))
                                        .child("Close"),
                                ),
                        ),
                )
                // Body
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .p(px((16.0 * z).round()))
                        .child(body),
                ),
        )
        .into_any_element()
}

fn ql_nav_btn(
    id: &'static str,
    icon: &'static str,
    enabled: bool,
    z: f32,
    t: ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let el = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px((28.0 * z).round()))
        .h(px((28.0 * z).round()))
        .rounded(px(7.0))
        .bg(t.surface_subtle)
        .border_1()
        .border_color(t.border_hairline)
        .child(
            svg()
                .path(icon)
                .size(px(13.0 * z))
                .text_color(if enabled { t.text_primary } else { t.text_muted }),
        );
    if enabled {
        el.cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .active(|s| s.opacity(0.86))
            .on_click(on_click)
    } else {
        el.opacity(0.42)
    }
}

fn ql_notice_box(
    icon: &'static str,
    icon_color: gpui::Rgba,
    title: &str,
    subtitle: &str,
    z: f32,
    t: ThemeColors,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px((10.0 * z).round()))
        .rounded(px(12.0))
        .bg(t.inset_bg)
        .border_1()
        .border_color(t.inset_border)
        .p(px((24.0 * z).round()))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px((52.0 * z).round()))
                .h(px((52.0 * z).round()))
                .rounded(px(12.0))
                .bg(t.surface_subtle)
                .border_1()
                .border_color(t.inset_border)
                .child(svg().path(icon).size(px(26.0 * z)).text_color(icon_color)),
        )
        .child(
            div()
                .text_size(px(14.0 * z))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.text_primary)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(12.0 * z))
                .text_color(t.text_secondary)
                .child(subtitle.to_string()),
        )
}

pub fn render_command_palette_modal(
    app: &mut ChalzFilesApp,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let Some(pal) = app.command_palette.as_ref() else {
        return div().into_any_element();
    };

    let t = app.theme;
    let z = app.zoom_scale();
    let icon_style = app.config.icon_style;
    let vp = window.viewport_size();
    let modal_w = (600.0 * z).min(f32::from(vp.width) - 32.0).max(320.0);
    let max_list_h = (360.0 * z).min((f32::from(vp.height) - 160.0).max(160.0));

    let rows = pal.build_rows();
    let row_count = rows.len();
    let selected_idx = pal.selected_idx.min(row_count.saturating_sub(1));
    let scanning = pal.scanning;
    let truncated = pal.truncated;
    let is_cmd_mode = pal.query.trim().is_empty() || pal.query.trim_start().starts_with('>');
    let badge_text = if scanning {
        if pal.hits.is_empty() {
            "Scanning…".to_string()
        } else {
            format!("{} matches · Scanning…", format_thousands(pal.hits.len()))
        }
    } else if is_cmd_mode {
        format!("{} commands", row_count)
    } else if truncated {
        format!("{} matches (capped)", format_thousands(pal.hits.len()))
    } else {
        format!("{} matches", format_thousands(pal.hits.len()))
    };
    let palette_input = pal.input.clone();
    let scroll_handle = pal.scroll_handle.clone();
    let root_label = pal.root.to_string_lossy().into_owned();
    let row_h = px((42.0 * z).round());
    let list_h = if row_count == 0 {
        px((88.0 * z).round())
    } else {
        px(((row_count as f32) * (42.0 * z).round()).min(max_list_h))
    };

    div()
        .id("palette-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .pt(px((64.0 * z).round()))
        .bg(backdrop_color(&t))
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_command_palette(Some(window), cx);
            }),
        )
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id("palette-card")
                .flex()
                .flex_col()
                .w(px(modal_w.round()))
                .rounded(px(14.0))
                .overflow_hidden()
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.glass_rim)
                .shadow(t.glass_shadow())
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                // Search / command input bar
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((10.0 * z).round()))
                        .h(px((48.0 * z).round()))
                        .px(px((14.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .child(
                            svg()
                                .path("icons/terminal.svg")
                                .size(px(16.0 * z))
                                .flex_shrink_0()
                                .text_color(t.accent_primary),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(palette_input),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px(px((8.0 * z).round()))
                                .py(px(2.5))
                                .rounded(px(999.0))
                                .bg(if scanning {
                                    t.accent_wash
                                } else {
                                    t.surface_subtle
                                })
                                .border_1()
                                .border_color(t.inset_border)
                                .text_size(px(10.5 * z))
                                .text_color(if scanning {
                                    t.accent_primary
                                } else {
                                    t.text_muted
                                })
                                .child(badge_text),
                        ),
                )
                // Results list
                .child(
                    div()
                        .w_full()
                        .h(list_h)
                        .p(px(6.0))
                        .child(if row_count == 0 {
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .size_full()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(12.5 * z))
                                        .text_color(t.text_secondary)
                                        .child(if scanning {
                                            "Searching folder..."
                                        } else {
                                            "No matching commands or files"
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0 * z))
                                        .text_color(t.text_muted)
                                        .child("Type > for commands, or enter a filename fragment"),
                                )
                                .into_any_element()
                        } else {
                            let rows_arc = Arc::new(rows);
                            uniform_list(
                                "palette-results-list",
                                row_count,
                                cx.processor(move |_this, range: std::ops::Range<usize>, _window, cx| {
                                    let mut items = Vec::with_capacity(range.len());
                                    for ix in range {
                                        let Some(row) = rows_arc.get(ix) else {
                                            continue;
                                        };
                                        let is_sel = ix == selected_idx;
                                        let row_el = match row {
                                            PaletteRow::Command(cmd) => {
                                                let cmd_id = cmd.id;
                                                div()
                                                    .id(SharedString::from(format!("pal-row-{ix}")))
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px((10.0 * z).round()))
                                                    .w_full()
                                                    .h(row_h)
                                                    .px(px((10.0 * z).round()))
                                                    .rounded(px(8.0))
                                                    .cursor_pointer()
                                                    .bg(if is_sel {
                                                        t.surface_selected
                                                    } else {
                                                        rgba(0x00000000)
                                                    })
                                                    .hover(|s| s.bg(t.surface_hover))
                                                    .active(|s| s.opacity(0.86))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.execute_palette_command(cmd_id, window, cx);
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px((10.0 * z).round()))
                                                            .flex_1()
                                                            .min_w_0()
                                                            .overflow_hidden()
                                                            .child(
                                                                svg()
                                                                    .path(cmd.icon)
                                                                    .size(px(15.0 * z))
                                                                    .flex_shrink_0()
                                                                    .text_color(t.accent_primary),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .flex_col()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .overflow_hidden()
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(12.5 * z))
                                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                                            .text_color(t.text_primary)
                                                                            .text_ellipsis()
                                                                            .whitespace_nowrap()
                                                                            .child(cmd.title),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(10.5 * z))
                                                                            .text_color(t.text_muted)
                                                                            .text_ellipsis()
                                                                            .whitespace_nowrap()
                                                                            .child(cmd.subtitle),
                                                                    ),
                                                            ),
                                                    )
                                                    .when_some(cmd.shortcut, |el, sc| {
                                                        el.child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .px(px((6.0 * z).round()))
                                                                .py(px(2.0))
                                                                .rounded(px(5.0))
                                                                .bg(t.surface_subtle)
                                                                .border_1()
                                                                .border_color(t.inset_border)
                                                                .font_family("Cascadia Mono")
                                                                .text_size(px(10.0 * z))
                                                                .text_color(t.text_secondary)
                                                                .child(sc),
                                                        )
                                                    })
                                                    .into_any_element()
                                            }
                                            PaletteRow::Hit(hit) => {
                                                let hit_path = hit.path.clone();
                                                let icon_p = category_icon_path(hit.category);
                                                let icon_c = category_icon_color(
                                                    hit.category,
                                                    icon_style,
                                                    &t,
                                                );
                                                let size_str = if hit.is_dir {
                                                    "Folder".to_string()
                                                } else {
                                                    format_size(hit.size).to_string()
                                                };
                                                div()
                                                    .id(SharedString::from(format!("pal-row-{ix}")))
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px((10.0 * z).round()))
                                                    .w_full()
                                                    .h(row_h)
                                                    .px(px((10.0 * z).round()))
                                                    .rounded(px(8.0))
                                                    .cursor_pointer()
                                                    .bg(if is_sel {
                                                        t.surface_selected
                                                    } else {
                                                        rgba(0x00000000)
                                                    })
                                                    .hover(|s| s.bg(t.surface_hover))
                                                    .active(|s| s.opacity(0.86))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.open_palette_search_hit(&hit_path, window, cx);
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px((10.0 * z).round()))
                                                            .flex_1()
                                                            .min_w_0()
                                                            .overflow_hidden()
                                                            .child(
                                                                svg()
                                                                    .path(icon_p)
                                                                    .size(px(15.0 * z))
                                                                    .flex_shrink_0()
                                                                    .text_color(icon_c),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .flex_col()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .overflow_hidden()
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(12.5 * z))
                                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                                            .text_color(t.text_primary)
                                                                            .text_ellipsis()
                                                                            .whitespace_nowrap()
                                                                            .child(hit.name.to_string()),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(10.5 * z))
                                                                            .text_color(t.text_muted)
                                                                            .text_ellipsis()
                                                                            .whitespace_nowrap()
                                                                            .child(hit.rel_path.to_string()),
                                                                    ),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .font_family("Cascadia Mono")
                                                            .text_size(px(10.5 * z))
                                                            .text_color(t.text_muted)
                                                            .child(size_str),
                                                    )
                                                    .into_any_element()
                                            }
                                        };
                                        items.push(row_el);
                                    }
                                    items
                                }),
                            )
                            .track_scroll(scroll_handle)
                            .size_full()
                            .into_any_element()
                        }),
                )
                // Footer hint
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px(px((12.0 * z).round()))
                        .py(px((7.0 * z).round()))
                        .border_t_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(px(10.5 * z))
                                .text_color(t.text_muted)
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(format!("Scope: {root_label}")),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.5 * z))
                                .text_color(t.text_muted)
                                .child("Up/Down navigate · Enter run · Esc close"),
                        ),
                ),
        )
        .into_any_element()
}

pub fn render_batch_rename_modal(
    app: &mut ChalzFilesApp,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let Some(br) = app.batch_rename.as_ref() else {
        return div().into_any_element();
    };

    let t = app.theme;
    let z = app.zoom_scale();
    let vp = window.viewport_size();
    let modal_w = (680.0 * z).min(f32::from(vp.width) - 32.0).max(400.0);
    let modal_h = (520.0 * z).min(f32::from(vp.height) - 32.0).max(340.0);

    let find_input = br.find_input.clone();
    let replace_input = br.replace_input.clone();
    let prefix_input = br.prefix_input.clone();
    let suffix_input = br.suffix_input.clone();
    let spec = br.spec.clone();
    let rows = br.rows.clone();
    let running = br.running;
    let err_msg = br.error.clone();
    let item_count = br.targets.len();

    let mut ready_count = 0usize;
    let mut error_count = 0usize;
    for r in &rows {
        match &r.status {
            BatchRowStatus::Ready => ready_count += 1,
            BatchRowStatus::Error(_) => error_count += 1,
            BatchRowStatus::Unchanged => {}
        }
    }
    let can_apply = !running && ready_count > 0 && error_count == 0;

    div()
        .id("batch-rename-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(backdrop_color(&t))
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_batch_rename(Some(window), cx);
            }),
        )
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id("batch-rename-card")
                .flex()
                .flex_col()
                .w(px(modal_w.round()))
                .h(px(modal_h.round()))
                .rounded(px(16.0))
                .overflow_hidden()
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.glass_rim)
                .shadow(t.glass_shadow())
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                // Header
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px(px((16.0 * z).round()))
                        .py(px((12.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((8.0 * z).round()))
                                .child(
                                    svg()
                                        .path("icons/pencil.svg")
                                        .size(px(15.0 * z))
                                        .text_color(t.accent_primary),
                                )
                                .child(
                                    div()
                                        .text_size(px(14.0 * z))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.text_primary)
                                        .child(format!("Batch Rename ({item_count} items)")),
                                ),
                        )
                        .child(
                            div()
                                .id("br-close-x")
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px((26.0 * z).round()))
                                .h(px((26.0 * z).round()))
                                .rounded(px(7.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .active(|s| s.opacity(0.86))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_batch_rename(Some(window), cx);
                                }))
                                .child(
                                    svg()
                                        .path("icons/close.svg")
                                        .size(px(12.0 * z))
                                        .text_color(t.text_secondary),
                                ),
                        ),
                )
                // Controls grid + pill toggles
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px((10.0 * z).round()))
                        .p(px((14.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px((10.0 * z).round()))
                                .child(br_input_field("Find", find_input, z, t))
                                .child(br_input_field("Replace", replace_input, z, t)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px((10.0 * z).round()))
                                .child(br_input_field("Prefix", prefix_input, z, t))
                                .child(br_input_field("Suffix", suffix_input, z, t)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .flex_wrap()
                                .gap(px((8.0 * z).round()))
                                .child(br_pill_toggle(
                                    "br-toggle-numbering",
                                    "Numbering 01, 02…",
                                    spec.use_numbering,
                                    z,
                                    t,
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(br) = this.batch_rename.as_mut() {
                                            br.spec.use_numbering = !br.spec.use_numbering;
                                            br.recompute_preview();
                                            cx.notify();
                                        }
                                    }),
                                ))
                                .child(br_pill_toggle(
                                    "br-toggle-case",
                                    &format!("Case: {}", spec.case_mode.label()),
                                    spec.case_mode != CaseMode::Keep,
                                    z,
                                    t,
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(br) = this.batch_rename.as_mut() {
                                            br.spec.case_mode = br.spec.case_mode.next();
                                            br.recompute_preview();
                                            cx.notify();
                                        }
                                    }),
                                ))
                                .child(br_pill_toggle(
                                    "br-toggle-ext",
                                    "Keep Extension",
                                    spec.keep_extension,
                                    z,
                                    t,
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(br) = this.batch_rename.as_mut() {
                                            br.spec.keep_extension = !br.spec.keep_extension;
                                            br.recompute_preview();
                                            cx.notify();
                                        }
                                    }),
                                )),
                        ),
                )
                // Preview table header
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .px(px((14.0 * z).round()))
                        .h(px((26.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .text_size(px(10.5 * z))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.text_muted)
                        .child(div().flex_1().min_w_0().child("BEFORE"))
                        .child(div().w(px(22.0)))
                        .child(div().flex_1().min_w_0().child("AFTER"))
                        .child(
                            div()
                                .w(px((120.0 * z).round()))
                                .flex()
                                .justify_end()
                                .child("STATUS"),
                        ),
                )
                // Scrollable preview rows
                .child(
                    div()
                        .id("br-preview-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(rows.into_iter().enumerate().map(|(ix, row)| {
                            let (status_label, status_bg, status_fg) = match &row.status {
                                BatchRowStatus::Ready => {
                                    ("Ready".to_string(), t.accent_wash, t.accent_primary)
                                }
                                BatchRowStatus::Unchanged => {
                                    ("Unchanged".to_string(), t.surface_subtle, t.text_muted)
                                }
                                BatchRowStatus::Error(msg) => {
                                    (msg.clone(), t.danger_wash, t.danger)
                                }
                            };
                            div()
                                .id(SharedString::from(format!("br-row-{ix}")))
                                .flex()
                                .flex_row()
                                .items_center()
                                .min_h(px((28.0 * z).round()))
                                .px(px((14.0 * z).round()))
                                .py(px(3.0))
                                .bg(if ix % 2 == 1 {
                                    t.surface_subtle
                                } else {
                                    rgba(0x00000000)
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_size(px(11.5 * z))
                                        .text_color(t.text_secondary)
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(row.original_name.to_string()),
                                )
                                .child(
                                    div()
                                        .w(px(22.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            svg()
                                                .path("icons/chevron-right.svg")
                                                .size(px(11.0 * z))
                                                .text_color(t.text_muted),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_size(px(11.5 * z))
                                        .font_weight(if matches!(row.status, BatchRowStatus::Ready) {
                                            gpui::FontWeight::MEDIUM
                                        } else {
                                            gpui::FontWeight::NORMAL
                                        })
                                        .text_color(if matches!(row.status, BatchRowStatus::Error(_)) {
                                            t.danger
                                        } else if matches!(row.status, BatchRowStatus::Ready) {
                                            t.text_primary
                                        } else {
                                            t.text_muted
                                        })
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(row.new_name.to_string()),
                                )
                                .child(
                                    div()
                                        .w(px((120.0 * z).round()))
                                        .flex()
                                        .justify_end()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .max_w_full()
                                                .overflow_hidden()
                                                .px(px((7.0 * z).round()))
                                                .py(px(1.5))
                                                .rounded(px(999.0))
                                                .bg(status_bg)
                                                .text_size(px(10.0 * z))
                                                .text_color(status_fg)
                                                .text_ellipsis()
                                                .whitespace_nowrap()
                                                .child(status_label),
                                        ),
                                )
                        })),
                )
                // Footer
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px((10.0 * z).round()))
                        .px(px((16.0 * z).round()))
                        .py(px((10.0 * z).round()))
                        .border_t_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(px(11.5 * z))
                                .text_color(if err_msg.is_some() || error_count > 0 {
                                    t.danger
                                } else {
                                    t.text_secondary
                                })
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(if let Some(err) = err_msg {
                                    err
                                } else {
                                    format!("{ready_count} ready · {error_count} errors")
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((8.0 * z).round()))
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .id("br-cancel")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px((30.0 * z).round()))
                                        .px(px((12.0 * z).round()))
                                        .rounded(px(8.0))
                                        .bg(t.surface_subtle)
                                        .border_1()
                                        .border_color(t.border_hairline)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.surface_hover))
                                        .active(|s| s.opacity(0.86))
                                        .text_size(px(12.0 * z))
                                        .text_color(t.text_secondary)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_batch_rename(Some(window), cx);
                                        }))
                                        .child("Cancel"),
                                )
                                .child({
                                    let btn = div()
                                        .id("br-apply")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px((30.0 * z).round()))
                                        .px(px((14.0 * z).round()))
                                        .rounded(px(8.0))
                                        .bg(t.cta_bg)
                                        .text_size(px(12.0 * z))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.cta_text)
                                        .child(if running {
                                            "Renaming..."
                                        } else {
                                            "Apply Rename"
                                        });
                                    if can_apply {
                                        btn.cursor_pointer()
                                            .hover(|s| s.bg(t.cta_hover))
                                            .active(|s| s.opacity(0.86))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.apply_batch_rename(window, cx);
                                            }))
                                    } else {
                                        btn.opacity(0.45)
                                    }
                                }),
                        ),
                ),
        )
        .into_any_element()
}

fn br_input_field(
    label: &'static str,
    input: Entity<ChalzInput>,
    z: f32,
    t: ThemeColors,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(10.5 * z))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_muted)
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .h(px((30.0 * z).round()))
                .px(px((10.0 * z).round()))
                .rounded(px(8.0))
                .bg(t.inset_bg)
                .border_1()
                .border_color(t.inset_border)
                .child(input),
        )
}

fn br_pill_toggle(
    id: &'static str,
    label: &str,
    active: bool,
    z: f32,
    t: ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px((6.0 * z).round()))
        .h(px((26.0 * z).round()))
        .px(px((10.0 * z).round()))
        .rounded(px(999.0))
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            t.accent_secondary
        } else {
            t.border_hairline
        })
        .bg(if active {
            t.accent_wash
        } else {
            t.surface_subtle
        })
        .hover(|s| s.bg(t.surface_hover))
        .active(|s| s.opacity(0.86))
        .text_size(px(11.5 * z))
        .text_color(if active {
            t.accent_primary
        } else {
            t.text_secondary
        })
        .on_click(on_click)
        .child(label.to_string())
}

pub fn render_duplicate_finder_modal(
    app: &mut ChalzFilesApp,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let Some(df) = app.duplicate_finder.as_ref() else {
        return div().into_any_element();
    };

    let t = app.theme;
    let z = app.zoom_scale();
    let vp = window.viewport_size();
    let modal_w = (740.0 * z).min(f32::from(vp.width) - 32.0).max(440.0);
    let modal_h = (560.0 * z).min(f32::from(vp.height) - 32.0).max(360.0);

    let scanning = df.scanning;
    let stage_label = df.stage.label();
    let scanned_files = df.scanned_files;
    let candidates_done = df.candidates_done;
    let candidates_total = df.candidates_total;
    let current_path = df.current_path.clone();
    let groups = df.groups.clone();
    let selected_paths = df.selected_paths.clone();
    let total_dup_files = df.total_duplicate_files;
    let total_reclaimable = df.total_reclaimable_bytes;
    let elapsed_ms = df.elapsed_ms;
    let error = df.error.clone();
    let status_message = df.status_message.clone();
    let root_label = df.root.to_string_lossy().into_owned();

    let mut selected_bytes = 0u64;
    for g in &groups {
        for f in &g.files {
            if selected_paths.contains(&f.path) {
                selected_bytes = selected_bytes.saturating_add(g.file_size);
            }
        }
    }
    let selected_count = selected_paths.len();

    let frac = if candidates_total > 0 {
        (candidates_done as f32 / candidates_total as f32).clamp(0.05, 1.0)
    } else if scanning {
        0.2
    } else {
        1.0
    };

    div()
        .id("dup-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(backdrop_color(&t))
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_duplicate_finder(Some(window), cx);
            }),
        )
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id("dup-card")
                .flex()
                .flex_col()
                .w(px(modal_w.round()))
                .h(px(modal_h.round()))
                .rounded(px(16.0))
                .overflow_hidden()
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.glass_rim)
                .shadow(t.glass_shadow())
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                // Header
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px((10.0 * z).round()))
                        .px(px((16.0 * z).round()))
                        .py(px((12.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((8.0 * z).round()))
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(
                                    svg()
                                        .path("icons/layers.svg")
                                        .size(px(16.0 * z))
                                        .flex_shrink_0()
                                        .text_color(t.accent_primary),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .text_size(px(14.0 * z))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(t.text_primary)
                                                .child("Duplicate Finder"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0 * z))
                                                .text_color(t.text_muted)
                                                .text_ellipsis()
                                                .whitespace_nowrap()
                                                .child(root_label),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id("dup-close-x")
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px((26.0 * z).round()))
                                .h(px((26.0 * z).round()))
                                .rounded(px(7.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .active(|s| s.opacity(0.86))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_duplicate_finder(Some(window), cx);
                                }))
                                .child(
                                    svg()
                                        .path("icons/close.svg")
                                        .size(px(12.0 * z))
                                        .text_color(t.text_secondary),
                                ),
                        ),
                )
                // Progress or action toolbar
                .child(if scanning {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px((8.0 * z).round()))
                        .px(px((16.0 * z).round()))
                        .py(px((12.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px((10.0 * z).round()))
                                .child(
                                    div()
                                        .text_size(px(12.0 * z))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.text_primary)
                                        .child(if candidates_total > 0 {
                                            format!(
                                                "{stage_label} · {}/{} candidates ({} files scanned)",
                                                format_thousands(candidates_done),
                                                format_thousands(candidates_total),
                                                format_thousands(scanned_files),
                                            )
                                        } else {
                                            format!(
                                                "{stage_label} · {} files scanned",
                                                format_thousands(scanned_files),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .id("dup-cancel-scan")
                                        .px(px((10.0 * z).round()))
                                        .py(px(3.0))
                                        .rounded(px(6.0))
                                        .bg(t.surface_subtle)
                                        .border_1()
                                        .border_color(t.border_hairline)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.danger_wash))
                                        .active(|s| s.opacity(0.86))
                                        .text_size(px(11.5 * z))
                                        .text_color(t.danger)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(df) = this.duplicate_finder.as_mut() {
                                                df.cancel.store(true, Ordering::Relaxed);
                                                df.scanning = false;
                                                cx.notify();
                                            }
                                        }))
                                        .child("Cancel"),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded(px(999.0))
                                .bg(t.surface_active)
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(frac))
                                        .rounded(px(999.0))
                                        .bg(t.accent_secondary),
                                ),
                        )
                        .when(!current_path.is_empty(), |el| {
                            el.child(
                                div()
                                    .font_family("Cascadia Mono")
                                    .text_size(px(10.5 * z))
                                    .text_color(t.text_muted)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(current_path),
                            )
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px((10.0 * z).round()))
                        .px(px((16.0 * z).round()))
                        .py(px((10.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .child(
                            div()
                                .text_size(px(12.0 * z))
                                .text_color(t.text_secondary)
                                .child(if let Some(ms) = elapsed_ms {
                                    format!(
                                        "{} groups · {} extra files · {} reclaimable ({ms} ms)",
                                        format_thousands(groups.len()),
                                        format_thousands(total_dup_files),
                                        format_size(total_reclaimable),
                                    )
                                } else {
                                    format!("Scan stopped ({} files scanned)", format_thousands(scanned_files))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((6.0 * z).round()))
                                .flex_shrink_0()
                                .when(!groups.is_empty(), |el| {
                                    el.child(br_pill_toggle(
                                        "dup-auto-select",
                                        "Auto-Select Duplicates (Keep Oldest)",
                                        false,
                                        z,
                                        t,
                                        cx.listener(|this, _, _, cx| {
                                            if let Some(df) = this.duplicate_finder.as_mut() {
                                                df.selected_paths.clear();
                                                df.status_message = None;
                                                for g in &df.groups {
                                                    for f in g.files.iter().skip(1) {
                                                        df.selected_paths.insert(f.path.clone());
                                                    }
                                                }
                                                cx.notify();
                                            }
                                        }),
                                    ))
                                    .child(br_pill_toggle(
                                        "dup-clear-sel",
                                        "Clear Selection",
                                        false,
                                        z,
                                        t,
                                        cx.listener(|this, _, _, cx| {
                                            if let Some(df) = this.duplicate_finder.as_mut() {
                                                df.selected_paths.clear();
                                                df.status_message = None;
                                                cx.notify();
                                            }
                                        }),
                                    ))
                                }),
                        )
                        .into_any_element()
                })
                // Body
                .child(
                    div()
                        .id("dup-groups-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px((14.0 * z).round()))
                        .flex()
                        .flex_col()
                        .gap(px((10.0 * z).round()))
                        .child(if let Some(err) = error {
                            ql_notice_box(
                                "icons/alert-triangle.svg",
                                t.danger,
                                "Duplicate scan failed",
                                &err,
                                z,
                                t,
                            )
                            .into_any_element()
                        } else if groups.is_empty() {
                            ql_notice_box(
                                "icons/check.svg",
                                if scanning { t.text_muted } else { t.success },
                                if scanning {
                                    "Scanning for exact SHA-256 duplicates..."
                                } else {
                                    "No duplicate files found"
                                },
                                if scanning {
                                    "Grouping by file size before partial and full SHA-256 hashing"
                                } else {
                                    "Every file in this folder tree is unique"
                                },
                                z,
                                t,
                            )
                            .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px((10.0 * z).round()))
                                .children(groups.into_iter().enumerate().map(|(g_ix, group)| {
                                    let short_hash = &group.sha256_hex[..group.sha256_hex.len().min(12)];
                                    let file_size_str = format_size(group.file_size);
                                    let reclaim_str = format_size(group.reclaimable_bytes);
                                    div()
                                        .id(SharedString::from(format!("dup-group-{g_ix}")))
                                        .flex()
                                        .flex_col()
                                        .rounded(px(10.0))
                                        .bg(t.inset_bg)
                                        .border_1()
                                        .border_color(t.inset_border)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .px(px((12.0 * z).round()))
                                                .py(px((7.0 * z).round()))
                                                .border_b_1()
                                                .border_color(t.border_hairline)
                                                .bg(t.header_wash)
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px((6.0 * z).round()))
                                                        .child(
                                                            svg()
                                                                .path("icons/hash.svg")
                                                                .size(px(12.5 * z))
                                                                .text_color(t.accent_primary),
                                                        )
                                                        .child(
                                                            div()
                                                                .font_family("Cascadia Mono")
                                                                .text_size(px(11.5 * z))
                                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                .text_color(t.text_primary)
                                                                .child(short_hash.to_string()),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0 * z))
                                                                .text_color(t.text_muted)
                                                                .child(format!("· {file_size_str} each · {} copies", group.files.len())),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0 * z))
                                                        .text_color(t.accent_primary)
                                                        .child(format!("{reclaim_str} reclaimable")),
                                                ),
                                        )
                                        .children(group.files.into_iter().enumerate().map(|(f_ix, file)| {
                                            let is_checked = selected_paths.contains(&file.path);
                                            let toggle_path = file.path.clone();
                                            let is_oldest = f_ix == 0;
                                            let modified = format_filetime_local(file.modified_filetime);
                                            div()
                                                .id(SharedString::from(format!("dup-file-{g_ix}-{f_ix}")))
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .gap(px((10.0 * z).round()))
                                                .min_h(px((30.0 * z).round()))
                                                .px(px((12.0 * z).round()))
                                                .py(px(4.0))
                                                .cursor_pointer()
                                                .bg(if is_checked {
                                                    t.surface_selected
                                                } else {
                                                    rgba(0x00000000)
                                                })
                                                .hover(|s| s.bg(t.surface_hover))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_duplicate_selection(
                                                        g_ix,
                                                        toggle_path.clone(),
                                                        cx,
                                                    );
                                                }))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px((8.0 * z).round()))
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .w(px((15.0 * z).round()))
                                                                .h(px((15.0 * z).round()))
                                                                .rounded(px(4.0))
                                                                .flex_shrink_0()
                                                                .border_1()
                                                                .border_color(if is_checked {
                                                                    t.accent_primary
                                                                } else {
                                                                    t.border_strong
                                                                })
                                                                .bg(if is_checked {
                                                                    t.cta_bg
                                                                } else {
                                                                    rgba(0x00000000)
                                                                })
                                                                .when(is_checked, |el| {
                                                                    el.child(
                                                                        svg()
                                                                            .path("icons/check.svg")
                                                                            .size(px(10.0 * z))
                                                                            .text_color(t.cta_text),
                                                                    )
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .overflow_hidden()
                                                                .child(
                                                                    div()
                                                                        .text_size(px(12.0 * z))
                                                                        .text_color(t.text_primary)
                                                                        .text_ellipsis()
                                                                        .whitespace_nowrap()
                                                                        .child(file.name.to_string()),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(10.5 * z))
                                                                        .text_color(t.text_muted)
                                                                        .text_ellipsis()
                                                                        .whitespace_nowrap()
                                                                        .child(file.rel_path.to_string()),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px((8.0 * z).round()))
                                                        .flex_shrink_0()
                                                        .when(is_oldest, |el| {
                                                            el.child(
                                                                div()
                                                                    .px(px((7.0 * z).round()))
                                                                    .py(px(1.5))
                                                                    .rounded(px(999.0))
                                                                    .bg(t.accent_wash)
                                                                    .text_size(px(10.0 * z))
                                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                                    .text_color(t.accent_primary)
                                                                    .child("Oldest"),
                                                            )
                                                        })
                                                        .child(
                                                            div()
                                                                .font_family("Cascadia Mono")
                                                                .text_size(px(10.5 * z))
                                                                .text_color(t.text_muted)
                                                                .child(modified.to_string()),
                                                        ),
                                                )
                                        }))
                                }))
                                .into_any_element()
                        }),
                )
                // Footer
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px((10.0 * z).round()))
                        .px(px((16.0 * z).round()))
                        .py(px((10.0 * z).round()))
                        .border_t_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(12.0 * z))
                                        .text_color(t.text_secondary)
                                        .child(if selected_count > 0 {
                                            format!(
                                                "{} selected ({} reclaimable)",
                                                format_thousands(selected_count),
                                                format_size(selected_bytes),
                                            )
                                        } else {
                                            "Select duplicate copies to move to Recycle Bin".to_string()
                                        }),
                                )
                                .when_some(status_message, |el, msg| {
                                    el.child(
                                        div()
                                            .text_size(px(11.0 * z))
                                            .text_color(t.accent_primary)
                                            .child(msg),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((8.0 * z).round()))
                                .child(
                                    div()
                                        .id("dup-close-btn")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px((30.0 * z).round()))
                                        .px(px((12.0 * z).round()))
                                        .rounded(px(8.0))
                                        .bg(t.surface_subtle)
                                        .border_1()
                                        .border_color(t.border_hairline)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.surface_hover))
                                        .active(|s| s.opacity(0.86))
                                        .text_size(px(12.0 * z))
                                        .text_color(t.text_secondary)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_duplicate_finder(Some(window), cx);
                                        }))
                                        .child("Close"),
                                )
                                .child({
                                    let enabled = selected_count > 0;
                                    let btn = div()
                                        .id("dup-trash-cta")
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px((6.0 * z).round()))
                                        .h(px((30.0 * z).round()))
                                        .px(px((14.0 * z).round()))
                                        .rounded(px(8.0))
                                        .bg(if enabled { t.danger_wash } else { t.surface_subtle })
                                        .border_1()
                                        .border_color(if enabled { t.danger } else { t.border_hairline })
                                        .text_size(px(12.0 * z))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(if enabled { t.danger } else { t.text_muted })
                                        .child(
                                            svg()
                                                .path("icons/trash.svg")
                                                .size(px(13.0 * z))
                                                .text_color(if enabled { t.danger } else { t.text_muted }),
                                        )
                                        .child("Move Selected to Recycle Bin");
                                    if enabled {
                                        btn.cursor_pointer()
                                            .hover(|s| s.bg(t.danger_wash))
                                            .active(|s| s.opacity(0.86))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.trash_selected_duplicates(Some(window), cx);
                                            }))
                                    } else {
                                        btn.opacity(0.45)
                                    }
                                }),
                        ),
                ),
        )
        .into_any_element()
}

pub fn render_properties_modal(
    app: &mut ChalzFilesApp,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let Some(pm) = app.properties_modal.as_ref() else {
        return div().into_any_element();
    };

    let t = app.theme;
    let z = app.zoom_scale();
    let icon_style = app.config.icon_style;
    let vp = window.viewport_size();
    let vp_w = f32::from(vp.width);
    let vp_h = f32::from(vp.height);
    let modal_w = (460.0 * z).min(vp_w - 32.0).max(320.0).round();
    let max_card_h = (vp_h - 40.0).min(620.0 * z).max(260.0).round();
    let max_body_h = (max_card_h - 124.0 * z).max(120.0).round();

    let loading = pm.loading;
    let error = pm.error.clone();
    let props = pm.props.clone();
    let name_input = pm.name_input.clone();
    let name_draft = pm.name_draft.clone();
    let size_loading = pm.size_loading;
    let size_bytes = pm.size_bytes;
    let size_on_disk_bytes = pm.size_on_disk_bytes;
    let contains_files = pm.contains_files;
    let contains_folders = pm.contains_folders;
    let size_skipped_errors = pm.size_skipped_errors;
    let readonly_draft = pm.readonly_draft;
    let hidden_draft = pm.hidden_draft;
    let applying = pm.applying;
    let apply_error = pm.apply_error.clone();
    let hash_loading = pm.hash_loading;
    let sha256 = pm.sha256.clone();
    let hash_error = pm.hash_error.clone();
    let scroll_handle = pm.scroll_handle.clone();
    let copied_feedback = app.copied_path_feedback;

    let (header_icon, header_icon_col, title_text, subtitle_text, can_rename) = match &props {
        Some(p) => {
            let (icon, col) = match p.kind {
                PropertiesKind::Folder => (
                    "icons/cat-folder.svg",
                    category_icon_color(IconCategory::Folder, icon_style, &t),
                ),
                PropertiesKind::Drive => ("icons/drive.svg", t.accent_primary),
                PropertiesKind::Multi { .. } => ("icons/layers.svg", t.accent_primary),
                PropertiesKind::File => {
                    let cat = p
                        .extension
                        .as_deref()
                        .map(|ext| extension_info(intern_extension(ext)).category)
                        .unwrap_or(IconCategory::Default);
                    (
                        category_icon_path(cat),
                        category_icon_color(cat, icon_style, &t),
                    )
                }
            };
            (
                icon,
                col,
                p.display_name.clone(),
                p.type_description.clone(),
                p.can_rename,
            )
        }
        None => (
            "icons/wrench.svg",
            t.accent_primary,
            "Properties".to_string(),
            if loading {
                "Reading item metadata...".to_string()
            } else {
                "Unavailable".to_string()
            },
            false,
        ),
    };

    let is_dirty = props.as_ref().is_some_and(|p| {
        let name_dirty = p.can_rename && name_draft != p.display_name;
        let attrs_dirty =
            p.can_edit_attributes && (readonly_draft != p.readonly || hidden_draft != p.hidden);
        name_dirty || attrs_dirty
    });
    let can_apply = !loading && !applying && props.is_some() && is_dirty;
    let has_any_path = props
        .as_ref()
        .is_some_and(|p| !p.paths.is_empty());

    let body = if loading {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px((10.0 * z).round()))
            .py(px((20.0 * z).round()))
            .px(px((12.0 * z).round()))
            .rounded(px(10.0))
            .bg(t.inset_bg)
            .border_1()
            .border_color(t.inset_border)
            .child(
                svg()
                    .path("icons/wrench.svg")
                    .size(px(16.0 * z))
                    .text_color(t.accent_primary),
            )
            .child(
                div()
                    .text_size(px(12.5 * z))
                    .text_color(t.text_secondary)
                    .child("Loading Windows item properties..."),
            )
            .into_any_element()
    } else if let Some(err) = error {
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px((10.0 * z).round()))
            .p(px((12.0 * z).round()))
            .rounded(px(10.0))
            .bg(t.danger_wash)
            .border_1()
            .border_color(t.danger)
            .child(
                svg()
                    .path("icons/alert-triangle.svg")
                    .size(px(16.0 * z))
                    .flex_shrink_0()
                    .text_color(t.danger),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.0 * z))
                    .text_color(t.danger)
                    .child(err),
            )
            .into_any_element()
    } else if let Some(p) = props {
        let is_drive = p.kind == PropertiesKind::Drive;
        let show_contains = matches!(
            p.kind,
            PropertiesKind::Folder | PropertiesKind::Multi { .. }
        );
        let has_timestamps = p.created_filetime.is_some()
            || p.modified_filetime.is_some()
            || p.accessed_filetime.is_some();
        let has_attr_pills = p.system || p.archive || p.is_symlink;

        let mut sections = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px((12.0 * z).round()));

        // Section 1: Location (+ Symlink Target)
        let mut loc_sec = div()
            .flex()
            .flex_col()
            .gap(px((8.0 * z).round()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px((10.0 * z).round()))
                    .child(
                        div()
                            .w(px((96.0 * z).round()))
                            .flex_shrink_0()
                            .text_size(px(11.5 * z))
                            .text_color(t.text_muted)
                            .child("Location"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .gap(px((6.0 * z).round()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(12.0 * z))
                                    .text_color(t.text_primary)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(p.location.clone()),
                            )
                            .when(!is_drive, |el| {
                                el.child(
                                    div()
                                        .id("properties-copy-location")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .w(px((24.0 * z).round()))
                                        .h(px((24.0 * z).round()))
                                        .rounded(px(6.0))
                                        .flex_shrink_0()
                                        .bg(t.surface_subtle)
                                        .border_1()
                                        .border_color(t.border_hairline)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.surface_hover))
                                        .active(|s| s.opacity(0.86))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.copy_properties_location(cx);
                                        }))
                                        .child(
                                            svg()
                                                .path(if copied_feedback {
                                                    "icons/check.svg"
                                                } else {
                                                    "icons/copy.svg"
                                                })
                                                .size(px(12.0 * z))
                                                .text_color(if copied_feedback {
                                                    t.accent_primary
                                                } else {
                                                    t.text_secondary
                                                }),
                                        ),
                                )
                            }),
                    ),
            );

        if p.is_symlink {
            if let Some(target) = &p.symlink_target {
                loc_sec = loc_sec.child(prop_kv_row(
                    "Target",
                    target.clone(),
                    true,
                    z,
                    t,
                ));
            }
        }
        sections = sections.child(loc_sec);

        // Section 2: Storage / Size
        sections = sections.child(div().h(px(1.0)).w_full().bg(t.border_hairline));
        if is_drive {
            let total = p.drive_total_bytes.unwrap_or(0);
            let free = p.drive_free_bytes.unwrap_or(0);
            let used = total.saturating_sub(free);
            let used_pct = if total > 0 {
                (used as f64 / total as f64).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let mut drive_sec = div()
                .flex()
                .flex_col()
                .gap(px((8.0 * z).round()));
            if let Some(fs) = &p.drive_filesystem {
                drive_sec = drive_sec.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((10.0 * z).round()))
                        .child(
                            div()
                                .w(px((96.0 * z).round()))
                                .flex_shrink_0()
                                .text_size(px(11.5 * z))
                                .text_color(t.text_muted)
                                .child("File system"),
                        )
                        .child(
                            div()
                                .px(px((8.0 * z).round()))
                                .py(px(2.0))
                                .rounded(px(999.0))
                                .bg(t.accent_wash)
                                .border_1()
                                .border_color(t.accent_secondary)
                                .text_size(px(11.0 * z))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.accent_primary)
                                .child(fs.clone()),
                        ),
                );
            }
            drive_sec = drive_sec
                .child(prop_kv_row(
                    "Used space",
                    format!("{} ({} bytes)", format_size(used), format_thousands_u64(used)),
                    false,
                    z,
                    t,
                ))
                .child(prop_kv_row(
                    "Free space",
                    format!("{} ({} bytes)", format_size(free), format_thousands_u64(free)),
                    false,
                    z,
                    t,
                ))
                .child(prop_kv_row(
                    "Capacity",
                    format!(
                        "{} ({} bytes)",
                        format_size(total),
                        format_thousands_u64(total)
                    ),
                    false,
                    z,
                    t,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .pt(px(2.0))
                        .child(
                            div()
                                .h(px(6.0))
                                .w_full()
                                .rounded(px(999.0))
                                .overflow_hidden()
                                .bg(t.inset_bg)
                                .border_1()
                                .border_color(t.inset_border)
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(used_pct))
                                        .rounded(px(999.0))
                                        .bg(t.accent_primary),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.0 * z))
                                .text_color(t.text_muted)
                                .child(format!("{:.1}% used", used_pct * 100.0)),
                        ),
                );
            sections = sections.child(drive_sec);
        } else {
            let size_label = format!(
                "{} ({} bytes)",
                format_size(size_bytes),
                format_thousands_u64(size_bytes)
            );
            let disk_label = if size_loading && size_on_disk_bytes == 0 {
                "Calculating...".to_string()
            } else {
                format!(
                    "{} ({} bytes)",
                    format_size(size_on_disk_bytes),
                    format_thousands_u64(size_on_disk_bytes)
                )
            };

            let mut size_sec = div()
                .flex()
                .flex_col()
                .gap(px((8.0 * z).round()))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((10.0 * z).round()))
                        .child(
                            div()
                                .w(px((96.0 * z).round()))
                                .flex_shrink_0()
                                .text_size(px(11.5 * z))
                                .text_color(t.text_muted)
                                .child("Size"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .flex_1()
                                .min_w_0()
                                .gap(px((8.0 * z).round()))
                                .child(
                                    div()
                                        .text_size(px(12.0 * z))
                                        .text_color(t.text_primary)
                                        .child(size_label),
                                )
                                .when(size_loading, |el| {
                                    el.child(
                                        div()
                                            .px(px((7.0 * z).round()))
                                            .py(px(1.5))
                                            .rounded(px(999.0))
                                            .bg(t.accent_wash)
                                            .text_size(px(10.0 * z))
                                            .text_color(t.accent_primary)
                                            .child("Calculating..."),
                                    )
                                }),
                        ),
                )
                .child(prop_kv_row("Size on disk", disk_label, false, z, t));

            if show_contains {
                let mut contains_text = format!(
                    "{} Files, {} Folders",
                    format_thousands_u64(contains_files),
                    format_thousands_u64(contains_folders),
                );
                if size_skipped_errors > 0 {
                    contains_text.push_str(&format!(
                        " · {} unreadable skipped",
                        format_thousands_u64(size_skipped_errors)
                    ));
                }
                size_sec = size_sec.child(prop_kv_row("Contains", contains_text, false, z, t));
            }
            sections = sections.child(size_sec);
        }

        // Section 3: Timestamps
        if has_timestamps {
            sections = sections.child(div().h(px(1.0)).w_full().bg(t.border_hairline));
            let fmt_time = |opt: Option<u64>| {
                opt.map(format_filetime_detailed)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "—".to_string())
            };
            sections = sections.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px((8.0 * z).round()))
                    .child(prop_kv_row(
                        "Created",
                        fmt_time(p.created_filetime),
                        false,
                        z,
                        t,
                    ))
                    .child(prop_kv_row(
                        "Modified",
                        fmt_time(p.modified_filetime),
                        false,
                        z,
                        t,
                    ))
                    .child(prop_kv_row(
                        "Accessed",
                        fmt_time(p.accessed_filetime),
                        false,
                        z,
                        t,
                    )),
            );
        }

        // Section 4: Attributes
        if p.can_edit_attributes || has_attr_pills {
            sections = sections.child(div().h(px(1.0)).w_full().bg(t.border_hairline));
            let mut attr_sec = div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px((10.0 * z).round()))
                .child(
                    div()
                        .w(px((96.0 * z).round()))
                        .flex_shrink_0()
                        .pt(px(3.0))
                        .text_size(px(11.5 * z))
                        .text_color(t.text_muted)
                        .child("Attributes"),
                );

            let mut attr_controls = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px((8.0 * z).round()));

            if p.can_edit_attributes {
                attr_controls = attr_controls.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((18.0 * z).round()))
                        .child(prop_tristate_checkbox(
                            "prop-attr-readonly",
                            "Read-only",
                            readonly_draft,
                            !applying,
                            z,
                            t,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_properties_readonly(cx);
                            }),
                        ))
                        .child(prop_tristate_checkbox(
                            "prop-attr-hidden",
                            "Hidden",
                            hidden_draft,
                            !applying,
                            z,
                            t,
                            cx.listener(|this, _, _, cx| {
                                this.toggle_properties_hidden(cx);
                            }),
                        )),
                );
            }

            if has_attr_pills {
                let mut pills = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px((6.0 * z).round()));
                if p.system {
                    pills = pills.child(prop_attr_pill("System", z, t));
                }
                if p.archive {
                    pills = pills.child(prop_attr_pill("Archive", z, t));
                }
                if p.is_symlink {
                    pills = pills.child(prop_attr_pill("Symlink", z, t));
                }
                attr_controls = attr_controls.child(pills);
            }

            attr_sec = attr_sec.child(attr_controls);
            sections = sections.child(attr_sec);
        }

        // Section 5: SHA-256 Checksum
        if p.can_hash {
            sections = sections.child(div().h(px(1.0)).w_full().bg(t.border_hairline));
            let hash_content = if let Some(hash) = sha256 {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px((6.0 * z).round()))
                    .w_full()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px((8.0 * z).round()))
                            .py(px((5.0 * z).round()))
                            .rounded(px(7.0))
                            .bg(t.inset_bg)
                            .border_1()
                            .border_color(t.inset_border)
                            .font_family("Cascadia Mono")
                            .text_size(px(10.5 * z))
                            .text_color(t.text_primary)
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(hash),
                    )
                    .child(
                        div()
                            .id("properties-copy-sha256")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px((26.0 * z).round()))
                            .h(px((26.0 * z).round()))
                            .rounded(px(6.0))
                            .flex_shrink_0()
                            .bg(t.surface_subtle)
                            .border_1()
                            .border_color(t.border_hairline)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .active(|s| s.opacity(0.86))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_properties_sha256(cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/copy.svg")
                                    .size(px(12.0 * z))
                                    .text_color(t.text_secondary),
                            ),
                    )
                    .into_any_element()
            } else if hash_loading {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px((6.0 * z).round()))
                    .h(px((26.0 * z).round()))
                    .px(px((10.0 * z).round()))
                    .rounded(px(7.0))
                    .bg(t.accent_wash)
                    .border_1()
                    .border_color(t.accent_secondary)
                    .child(
                        svg()
                            .path("icons/hash.svg")
                            .size(px(12.5 * z))
                            .text_color(t.accent_primary),
                    )
                    .child(
                        div()
                            .text_size(px(11.5 * z))
                            .text_color(t.accent_primary)
                            .child("Hashing..."),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px((6.0 * z).round()))
                    .child(
                        div()
                            .id("properties-compute-sha256")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px((6.0 * z).round()))
                            .h(px((28.0 * z).round()))
                            .px(px((10.0 * z).round()))
                            .rounded(px(7.0))
                            .bg(t.surface_subtle)
                            .border_1()
                            .border_color(t.border_hairline)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .active(|s| s.opacity(0.86))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_properties_sha256(cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/hash.svg")
                                    .size(px(12.5 * z))
                                    .text_color(t.text_secondary),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5 * z))
                                    .text_color(t.text_primary)
                                    .child("Compute SHA-256"),
                            ),
                    )
                    .when_some(hash_error, |el, err| {
                        el.child(
                            div()
                                .text_size(px(11.0 * z))
                                .text_color(t.danger)
                                .child(err),
                        )
                    })
                    .into_any_element()
            };

            sections = sections.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px((10.0 * z).round()))
                    .child(
                        div()
                            .w(px((96.0 * z).round()))
                            .flex_shrink_0()
                            .text_size(px(11.5 * z))
                            .text_color(t.text_muted)
                            .child("SHA-256"),
                    )
                    .child(div().flex_1().min_w_0().child(hash_content)),
            );
        }

        sections.into_any_element()
    } else {
        div().into_any_element()
    };

    div()
        .id("properties-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(backdrop_color(&t))
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_properties_modal(Some(window), cx);
            }),
        )
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id("properties-modal")
                .flex()
                .flex_col()
                .w(px(modal_w))
                .max_h(px(max_card_h))
                .rounded(px(14.0))
                .overflow_hidden()
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.glass_rim)
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                    cx.stop_propagation();
                })
                // Header
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px((12.0 * z).round()))
                        .px(px((16.0 * z).round()))
                        .py(px((12.0 * z).round()))
                        .border_b_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((12.0 * z).round()))
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .w(px((38.0 * z).round()))
                                        .h(px((38.0 * z).round()))
                                        .rounded(px(10.0))
                                        .flex_shrink_0()
                                        .bg(t.tile_bg)
                                        .border_1()
                                        .border_color(t.border_hairline)
                                        .child(
                                            svg()
                                                .path(header_icon)
                                                .size(px(20.0 * z))
                                                .text_color(header_icon_col),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(4.0))
                                        .child(if can_rename {
                                            div()
                                                .flex()
                                                .items_center()
                                                .h(px((30.0 * z).round()))
                                                .px(px((10.0 * z).round()))
                                                .rounded(px(8.0))
                                                .bg(t.inset_bg)
                                                .border_1()
                                                .border_color(t.inset_border)
                                                .child(name_input)
                                                .into_any_element()
                                        } else {
                                            div()
                                                .text_size(px(14.5 * z))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(t.text_primary)
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .whitespace_nowrap()
                                                .child(title_text)
                                                .into_any_element()
                                        })
                                        .child(
                                            div()
                                                .text_size(px(11.5 * z))
                                                .text_color(t.text_muted)
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .whitespace_nowrap()
                                                .child(subtitle_text),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id("properties-close-x")
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px((26.0 * z).round()))
                                .h(px((26.0 * z).round()))
                                .rounded(px(7.0))
                                .flex_shrink_0()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .active(|s| s.opacity(0.86))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_properties_modal(Some(window), cx);
                                }))
                                .child(
                                    svg()
                                        .path("icons/close.svg")
                                        .size(px(12.0 * z))
                                        .text_color(t.text_secondary),
                                ),
                        ),
                )
                // Scrollable Body
                .child(
                    div()
                        .id("properties-body-scroll")
                        .w_full()
                        .max_h(px(max_body_h))
                        .overflow_y_scroll()
                        .track_scroll(&scroll_handle)
                        .p(px((16.0 * z).round()))
                        .child(body),
                )
                .when_some(apply_error, |el, msg| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px((8.0 * z).round()))
                            .px(px((16.0 * z).round()))
                            .py(px((7.0 * z).round()))
                            .border_t_1()
                            .border_color(t.danger)
                            .bg(t.danger_wash)
                            .child(
                                svg()
                                    .path("icons/alert-triangle.svg")
                                    .size(px(13.0 * z))
                                    .flex_shrink_0()
                                    .text_color(t.danger),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.5 * z))
                                    .text_color(t.danger)
                                    .child(msg),
                            ),
                    )
                })
                // Footer
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px((8.0 * z).round()))
                        .px(px((16.0 * z).round()))
                        .py(px((10.0 * z).round()))
                        .border_t_1()
                        .border_color(t.border_hairline)
                        .bg(t.header_wash)
                        .child({
                            let btn = div()
                                .id("properties-windows-btn")
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((6.0 * z).round()))
                                .h(px((28.0 * z).round()))
                                .px(px((9.0 * z).round()))
                                .rounded(px(7.0))
                                .text_size(px(11.5 * z))
                                .text_color(t.text_muted)
                                .child(
                                    svg()
                                        .path("icons/external-link.svg")
                                        .size(px(12.0 * z))
                                        .text_color(t.text_muted),
                                )
                                .child("Windows Properties...");
                            if has_any_path {
                                btn.cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover).text_color(t.text_secondary))
                                    .active(|s| s.opacity(0.86))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_legacy_windows_properties(cx);
                                    }))
                            } else {
                                btn.opacity(0.4)
                            }
                        })
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((8.0 * z).round()))
                                .child(
                                    div()
                                        .id("properties-cancel-btn")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px((30.0 * z).round()))
                                        .px(px((12.0 * z).round()))
                                        .rounded(px(8.0))
                                        .bg(t.surface_subtle)
                                        .border_1()
                                        .border_color(t.border_hairline)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.surface_hover))
                                        .active(|s| s.opacity(0.86))
                                        .text_size(px(12.0 * z))
                                        .text_color(t.text_secondary)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_properties_modal(Some(window), cx);
                                        }))
                                        .child("Cancel"),
                                )
                                .child({
                                    let btn = div()
                                        .id("properties-apply-btn")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px((30.0 * z).round()))
                                        .px(px((12.0 * z).round()))
                                        .rounded(px(8.0))
                                        .bg(t.surface_subtle)
                                        .border_1()
                                        .border_color(t.border_hairline)
                                        .text_size(px(12.0 * z))
                                        .text_color(if can_apply {
                                            t.text_primary
                                        } else {
                                            t.text_muted
                                        })
                                        .child("Apply");
                                    if can_apply {
                                        btn.cursor_pointer()
                                            .hover(|s| s.bg(t.surface_hover))
                                            .active(|s| s.opacity(0.86))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.apply_properties_modal(
                                                    false,
                                                    Some(window),
                                                    cx,
                                                );
                                            }))
                                    } else {
                                        btn.opacity(0.45)
                                    }
                                })
                                .child({
                                    let enabled = !applying;
                                    let btn = div()
                                        .id("properties-ok-btn")
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px((30.0 * z).round()))
                                        .px(px((14.0 * z).round()))
                                        .rounded(px(8.0))
                                        .bg(t.cta_bg)
                                        .text_size(px(12.0 * z))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.cta_text)
                                        .child(if applying { "Saving..." } else { "OK" });
                                    if enabled {
                                        btn.cursor_pointer()
                                            .hover(|s| s.bg(t.cta_hover))
                                            .active(|s| s.opacity(0.86))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.apply_properties_modal(
                                                    true,
                                                    Some(window),
                                                    cx,
                                                );
                                            }))
                                    } else {
                                        btn.opacity(0.45)
                                    }
                                }),
                        ),
                ),
        )
        .into_any_element()
}

fn format_thousands_u64(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn prop_kv_row(
    label: &'static str,
    value: String,
    mono: bool,
    z: f32,
    t: ThemeColors,
) -> impl IntoElement {
    let mut val_el = div()
        .flex_1()
        .min_w_0()
        .text_size(px(if mono { 11.0 * z } else { 12.0 * z }))
        .text_color(t.text_primary)
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap();
    if mono {
        val_el = val_el.font_family("Cascadia Mono");
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px((10.0 * z).round()))
        .child(
            div()
                .w(px((96.0 * z).round()))
                .flex_shrink_0()
                .text_size(px(11.5 * z))
                .text_color(t.text_muted)
                .child(label),
        )
        .child(val_el.child(value))
}

fn prop_attr_pill(label: &'static str, z: f32, t: ThemeColors) -> impl IntoElement {
    div()
        .px(px((8.0 * z).round()))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(t.surface_subtle)
        .border_1()
        .border_color(t.border_hairline)
        .text_size(px(10.5 * z))
        .text_color(t.text_secondary)
        .child(label)
}

fn prop_tristate_checkbox(
    id: &'static str,
    label: &'static str,
    state: Option<bool>,
    enabled: bool,
    z: f32,
    t: ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let is_checked = state == Some(true);
    let is_mixed = state.is_none();

    let box_el = div()
        .flex()
        .items_center()
        .justify_center()
        .w(px((16.0 * z).round()))
        .h(px((16.0 * z).round()))
        .rounded(px(4.5))
        .flex_shrink_0()
        .border_1()
        .border_color(if is_checked {
            t.accent_primary
        } else if is_mixed {
            t.accent_secondary
        } else {
            t.border_strong
        })
        .bg(if is_checked {
            t.cta_bg
        } else if is_mixed {
            t.accent_wash
        } else {
            rgba(0x00000000)
        })
        .when(is_checked, |el| {
            el.child(
                svg()
                    .path("icons/check.svg")
                    .size(px(10.5 * z))
                    .text_color(t.cta_text),
            )
        })
        .when(is_mixed, |el| {
            el.child(
                div()
                    .w(px((8.0 * z).round()))
                    .h(px(1.8))
                    .rounded(px(1.0))
                    .bg(t.accent_primary),
            )
        });

    let el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px((8.0 * z).round()))
        .py(px(2.0))
        .child(box_el)
        .child(
            div()
                .text_size(px(12.0 * z))
                .text_color(t.text_primary)
                .child(label),
        );

    if enabled {
        el.cursor_pointer()
            .active(|s| s.opacity(0.86))
            .on_click(on_click)
    } else {
        el.opacity(0.5)
    }
}
