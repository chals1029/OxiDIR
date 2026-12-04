use std::time::Duration;

use oxidir::fs::{SortColumn, SortOrder, current_app_version};
use gpui::{
    Animation, AnimationExt as _, Context, IntoElement, SharedString, Window, div, ease_out_quint,
    img, prelude::*, px, rgba, svg,
};

use crate::config::{AppFont, AppTheme, IconStyle, ViewMode, ZOOM_DEFAULT, ZOOM_MAX, ZOOM_MIN};
use crate::ui::icons::LOGO_ASSET_PATH;
use crate::ui::theme::ThemeColors;
use crate::ui::{ChalzFilesApp, UpdateUiState};

pub fn render_settings(
    app: &mut ChalzFilesApp,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let z = app.zoom_scale();
    let avail_w = app.file_list_avail_w(window.viewport_size().width);
    let card_w = (avail_w - 40.0 * z).clamp(320.0, 680.0 * z).round();
    let app_theme = app.config.theme;
    let icon_style = app.config.icon_style;
    let app_font = app.config.font;
    let split_open = app.config.split_open;
    let view_mode = app.config.view_mode;
    let zoom_percent = app.config.zoom_percent;
    let preview_open = app.config.preview_open;
    let show_list_thumbnails = app.config.show_list_thumbnails;
    let show_hidden = app.config.show_hidden;
    let sort_col = app.sort_col();
    let sort_order = app.sort_order();
    let check_updates_on_startup = app.config.check_updates_on_startup;
    let update_state = app.update_state.clone();
    let default_fm_status = app.default_fm_status.clone();
    let default_fm_busy = app.default_fm_busy;
    let default_fm_error = app.default_fm_error.clone();

    div()
        .id("settings-pane")
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(t.list_bg)
        .rounded(px(18.0))
        .overflow_hidden()
        .border_1()
        .border_color(t.glass_rim)
        .shadow(t.glass_shadow())
        // Header
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px((12.0 * z).round()))
                .w_full()
                .h(px((52.0 * z).round()))
                .px(px((20.0 * z).round()))
                .bg(t.header_wash)
                .border_b_1()
                .border_color(t.glass_rim_soft)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((10.0 * z).round()))
                        .child(
                            svg()
                                .path("icons/settings.svg")
                                .size(px(16.0 * z))
                                .text_color(t.text_primary),
                        )
                        .child(
                            div()
                                .text_size(px(16.0 * z))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child("Settings"),
                        ),
                )
                .child(
                    div()
                        .id("settings-btn-done")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((6.0 * z).round()))
                        .h(px((30.0 * z).round()))
                        .px(px((14.0 * z).round()))
                        .rounded(px(999.0))
                        .bg(t.cta_bg)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.cta_hover))
                        .active(|s| s.opacity(0.86))
                        .text_size(px(12.5 * z))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.cta_text)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_settings(window, cx);
                        }))
                        .child("Done"),
                ),
        )
        // Scrollable content
        .child(
            div()
                .id("settings-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&app.settings_scroll_handle)
                .p(px((20.0 * z).round()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(card_w))
                        .flex_shrink_0()
                        .mx_auto()
                        .pb(px((24.0 * z).round()))
                        .gap(px((16.0 * z).round()))
                        // Appearance & Layout
                        .child(
                            section_card("APPEARANCE & LAYOUT", card_w, z, t)
                                .child(setting_row(
                                    "Color Theme",
                                    "Switch instantly between dark glass, OLED black, or daylight frosted glass.",
                                    z,
                                    t,
                                    segmented_container(t)
                                        .child(segment_pill(
                                            "set-theme-obsidian",
                                            "Obsidian",
                                            app_theme == AppTheme::ObsidianGlass,
                                            z,
                                            t,
                                            cx.listener(|this, _, window, cx| {
                                                this.set_theme(AppTheme::ObsidianGlass, window, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-theme-midnight",
                                            "Midnight",
                                            app_theme == AppTheme::MidnightSlate,
                                            z,
                                            t,
                                            cx.listener(|this, _, window, cx| {
                                                this.set_theme(AppTheme::MidnightSlate, window, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-theme-black",
                                            "Pure Black",
                                            app_theme == AppTheme::PureBlack,
                                            z,
                                            t,
                                            cx.listener(|this, _, window, cx| {
                                                this.set_theme(AppTheme::PureBlack, window, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-theme-light",
                                            "Frosted Light",
                                            app_theme == AppTheme::FrostedLight,
                                            z,
                                            t,
                                            cx.listener(|this, _, window, cx| {
                                                this.set_theme(AppTheme::FrostedLight, window, cx);
                                            }),
                                        )),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "Icon Style",
                                    "Render folders and file categories with vivid colors or neutral monochrome.",
                                    z,
                                    t,
                                    segmented_container(t)
                                        .child(segment_pill(
                                            "set-icon-colorful",
                                            "Colorful",
                                            icon_style == IconStyle::Colorful,
                                            z,
                                            t,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_icon_style(IconStyle::Colorful, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-icon-mono",
                                            "Monochrome",
                                            icon_style == IconStyle::Monochrome,
                                            z,
                                            t,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_icon_style(IconStyle::Monochrome, cx);
                                            }),
                                        )),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "Font",
                                    "Choose the interface typeface across lists, menus, and sidebar.",
                                    z,
                                    t,
                                    segmented_container(t)
                                        .child(
                                            segment_pill(
                                                "set-font-segoe",
                                                "Segoe UI",
                                                app_font == AppFont::SegoeUi,
                                                z,
                                                t,
                                                cx.listener(|this, _, _, cx| {
                                                    this.set_font(AppFont::SegoeUi, cx);
                                                }),
                                            )
                                            .font_family(AppFont::SegoeUi.family()),
                                        )
                                        .child(
                                            segment_pill(
                                                "set-font-bahnschrift",
                                                "Bahnschrift",
                                                app_font == AppFont::Bahnschrift,
                                                z,
                                                t,
                                                cx.listener(|this, _, _, cx| {
                                                    this.set_font(AppFont::Bahnschrift, cx);
                                                }),
                                            )
                                            .font_family(AppFont::Bahnschrift.family()),
                                        )
                                        .child(
                                            segment_pill(
                                                "set-font-cascadia",
                                                "Cascadia",
                                                app_font == AppFont::CascadiaMono,
                                                z,
                                                t,
                                                cx.listener(|this, _, _, cx| {
                                                    this.set_font(AppFont::CascadiaMono, cx);
                                                }),
                                            )
                                            .font_family(AppFont::CascadiaMono.family()),
                                        )
                                        .child(
                                            segment_pill(
                                                "set-font-georgia",
                                                "Georgia",
                                                app_font == AppFont::Georgia,
                                                z,
                                                t,
                                                cx.listener(|this, _, _, cx| {
                                                    this.set_font(AppFont::Georgia, cx);
                                                }),
                                            )
                                            .font_family(AppFont::Georgia.family()),
                                        ),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "Dual-Pane Split View",
                                    "Browse and drag files side-by-side between two folders (F3).",
                                    z,
                                    t,
                                    toggle_pill(
                                        "set-toggle-split",
                                        split_open,
                                        z,
                                        t,
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_split_view(cx);
                                        }),
                                    ),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "View Mode",
                                    "Choose between compact rows or visual thumbnail tiles.",
                                    z,
                                    t,
                                    segmented_container(t)
                                        .child(segment_pill(
                                            "set-view-list",
                                            "List",
                                            view_mode == ViewMode::List,
                                            z,
                                            t,
                                            cx.listener(|this, _, window, cx| {
                                                this.toggle_view_mode(ViewMode::List, window, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-view-grid",
                                            "Grid",
                                            view_mode == ViewMode::Grid,
                                            z,
                                            t,
                                            cx.listener(|this, _, window, cx| {
                                                this.toggle_view_mode(ViewMode::Grid, window, cx);
                                            }),
                                        )),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "Zoom / Tile Scale",
                                    "Adjust interface text density or thumbnail tile size.",
                                    z,
                                    t,
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px((6.0 * z).round()))
                                        .child(
                                            segmented_container(t)
                                                .child(step_pill(
                                                    "set-zoom-out",
                                                    "−",
                                                    zoom_percent > ZOOM_MIN,
                                                    z,
                                                    t,
                                                    cx.listener(|this, _, window, cx| {
                                                        this.step_zoom(-10, window, cx);
                                                    }),
                                                ))
                                                .child(
                                                    div()
                                                        .px(px((8.0 * z).round()))
                                                        .font_family("Cascadia Mono")
                                                        .text_size(px(11.5 * z))
                                                        .text_color(t.text_primary)
                                                        .child(format!("{zoom_percent}%")),
                                                )
                                                .child(step_pill(
                                                    "set-zoom-in",
                                                    "+",
                                                    zoom_percent < ZOOM_MAX,
                                                    z,
                                                    t,
                                                    cx.listener(|this, _, window, cx| {
                                                        this.step_zoom(10, window, cx);
                                                    }),
                                                )),
                                        )
                                        .child(action_pill(
                                            "set-zoom-reset",
                                            "Reset",
                                            zoom_percent != ZOOM_DEFAULT,
                                            z,
                                            t,
                                            cx.listener(|this, _, window, cx| {
                                                this.set_zoom(ZOOM_DEFAULT, window, cx);
                                            }),
                                        )),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "Show Preview Pane",
                                    "Display file metadata, image previews, and text snippets.",
                                    z,
                                    t,
                                    toggle_pill(
                                        "set-toggle-preview",
                                        preview_open,
                                        z,
                                        t,
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_preview_pane(cx);
                                        }),
                                    ),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "Show Mini Thumbnails in List View",
                                    "Render 20×20 image thumbnails next to filenames in List View.",
                                    z,
                                    t,
                                    toggle_pill(
                                        "set-toggle-list-thumbs",
                                        show_list_thumbnails,
                                        z,
                                        t,
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_show_list_thumbnails(cx);
                                        }),
                                    ),
                                )),
                        )
                        // Files & Sorting
                        .child(
                            section_card("FILES & SORTING", card_w, z, t)
                                .child(setting_row(
                                    "Show Hidden Files & Folders",
                                    "Include dotfiles and items marked hidden by Windows.",
                                    z,
                                    t,
                                    toggle_pill(
                                        "set-toggle-hidden",
                                        show_hidden,
                                        z,
                                        t,
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_show_hidden(cx);
                                        }),
                                    ),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "Default Sort Column",
                                    "Folders always remain grouped above files.",
                                    z,
                                    t,
                                    segmented_container(t)
                                        .child(segment_pill(
                                            "set-sort-name",
                                            "Name",
                                            sort_col == SortColumn::Name,
                                            z,
                                            t,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_sort_column(SortColumn::Name, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-sort-mod",
                                            "Modified",
                                            sort_col == SortColumn::Modified,
                                            z,
                                            t,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_sort_column(SortColumn::Modified, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-sort-type",
                                            "Type",
                                            sort_col == SortColumn::Type,
                                            z,
                                            t,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_sort_column(SortColumn::Type, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-sort-size",
                                            "Size",
                                            sort_col == SortColumn::Size,
                                            z,
                                            t,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_sort_column(SortColumn::Size, cx);
                                            }),
                                        )),
                                ))
                                .child(row_divider(t))
                                .child(setting_row(
                                    "Sort Direction",
                                    "Order entries ascending (A–Z) or descending (Z–A).",
                                    z,
                                    t,
                                    segmented_container(t)
                                        .child(segment_pill(
                                            "set-dir-asc",
                                            "Ascending",
                                            sort_order == SortOrder::Asc,
                                            z,
                                            t,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_sort_order(SortOrder::Asc, cx);
                                            }),
                                        ))
                                        .child(segment_pill(
                                            "set-dir-desc",
                                            "Descending",
                                            sort_order == SortOrder::Desc,
                                            z,
                                            t,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_sort_order(SortOrder::Desc, cx);
                                            }),
                                        )),
                                )),
                        )
                        // Behavior / Default File Manager
                        .child({
                            let (pill_label, pill_text_col, pill_bg, pill_border) =
                                match &default_fm_status {
                                    Some(st) if st.enabled && st.matches_current_exe => (
                                        "Active",
                                        t.success,
                                        t.accent_wash,
                                        t.border_strong,
                                    ),
                                    Some(st) if st.enabled => (
                                        "Another OxiDIR Copy",
                                        if t.is_light {
                                            rgba(0xB45309FF)
                                        } else {
                                            rgba(0xFBBF24FF)
                                        },
                                        rgba(0xFBBF2420),
                                        rgba(0xFBBF2466),
                                    ),
                                    Some(_) => (
                                        "Windows Explorer",
                                        t.text_muted,
                                        t.surface_subtle,
                                        t.border_hairline,
                                    ),
                                    None => (
                                        "Checking...",
                                        t.text_muted,
                                        t.surface_subtle,
                                        t.border_hairline,
                                    ),
                                };
                            let is_enabled =
                                default_fm_status.as_ref().is_some_and(|st| st.enabled);
                            let matches_exe = default_fm_status
                                .as_ref()
                                .is_some_and(|st| st.matches_current_exe);
                            let show_set_btn = !is_enabled || !matches_exe;
                            let set_label = if is_enabled && !matches_exe {
                                "Update to This EXE"
                            } else {
                                "Set as Default"
                            };

                            section_card("BEHAVIOR", card_w, z, t).child(
                                div()
                                    .id("settings-default-fm")
                                    .flex()
                                    .flex_col()
                                    .gap(px((10.0 * z).round()))
                                    .w_full()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .items_center()
                                            .justify_between()
                                            .gap(px((12.0 * z).round()))
                                            .w_full()
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(4.0))
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px((8.0 * z).round()))
                                                            .child(
                                                                div()
                                                                    .text_size(px(13.0 * z))
                                                                    .font_weight(
                                                                        gpui::FontWeight::MEDIUM,
                                                                    )
                                                                    .text_color(t.text_primary)
                                                                    .child("Default File Manager"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .px(px((8.0 * z).round()))
                                                                    .py(px(1.5))
                                                                    .rounded(px(999.0))
                                                                    .bg(pill_bg)
                                                                    .border_1()
                                                                    .border_color(pill_border)
                                                                    .text_size(px(10.5 * z))
                                                                    .font_weight(
                                                                        gpui::FontWeight::MEDIUM,
                                                                    )
                                                                    .text_color(pill_text_col)
                                                                    .child(pill_label),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.5 * z))
                                                            .text_color(t.text_muted)
                                                            .child(
                                                                "Open folders and 'Show in folder' actions directly in OxiDIR (per-user HKCU, instant 1-click restore). In-app browser Open/Save dialogs remain managed by Windows.",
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
                                                    .when(show_set_btn, |el| {
                                                        let btn = div()
                                                            .id("set-default-fm-enable")
                                                            .flex()
                                                            .flex_row()
                                                            .items_center()
                                                            .justify_center()
                                                            .h(px((30.0 * z).round()))
                                                            .px(px((12.0 * z).round()))
                                                            .rounded(px(999.0))
                                                            .bg(t.cta_bg)
                                                            .text_size(px(12.0 * z))
                                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                                            .text_color(t.cta_text)
                                                            .child(set_label);
                                                        el.child(if !default_fm_busy {
                                                            btn.cursor_pointer()
                                                                .hover(|s| s.bg(t.cta_hover))
                                                                .active(|s| s.opacity(0.86))
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.set_default_file_manager(cx);
                                                                    },
                                                                ))
                                                        } else {
                                                            btn.opacity(0.45)
                                                        })
                                                    })
                                                    .when(is_enabled, |el| {
                                                        el.child(action_pill(
                                                            "set-default-fm-restore",
                                                            "Restore Explorer",
                                                            !default_fm_busy,
                                                            z,
                                                            t,
                                                            cx.listener(|this, _, _, cx| {
                                                                this.restore_default_file_manager(
                                                                    cx,
                                                                );
                                                            }),
                                                        ))
                                                    }),
                                            ),
                                    )
                                    .when_some(default_fm_error, |el, err| {
                                        el.child(
                                            div()
                                                .px(px((10.0 * z).round()))
                                                .py(px((6.0 * z).round()))
                                                .rounded(px(8.0))
                                                .bg(t.danger_wash)
                                                .border_1()
                                                .border_color(t.danger)
                                                .text_size(px(11.5 * z))
                                                .text_color(t.danger)
                                                .child(err),
                                        )
                                    }),
                            )
                        })
                        // Updates & About
                        .child({
                            let update_status_line: Option<(String, gpui::Rgba)> = match &update_state {
                                UpdateUiState::Idle => None,
                                UpdateUiState::Checking => {
                                    Some(("Checking GitHub Releases...".into(), t.text_muted))
                                }
                                UpdateUiState::UpToDate => Some(("Up to date".into(), t.success)),
                                UpdateUiState::Available(info) => Some((
                                    format!("v{} available", info.version),
                                    t.accent_primary,
                                )),
                                UpdateUiState::Downloading {
                                    bytes_done,
                                    total_bytes,
                                    ..
                                } => {
                                    let msg = if *total_bytes > 0 {
                                        format!(
                                            "Downloading {:.1} / {:.1} MB...",
                                            *bytes_done as f64 / 1_048_576.0,
                                            *total_bytes as f64 / 1_048_576.0
                                        )
                                    } else {
                                        format!(
                                            "Downloading {:.1} MB...",
                                            *bytes_done as f64 / 1_048_576.0
                                        )
                                    };
                                    Some((msg, t.accent_primary))
                                }
                                UpdateUiState::Verifying { .. } => {
                                    Some(("Verifying SHA-256...".into(), t.accent_primary))
                                }
                                UpdateUiState::Applying { .. } => {
                                    Some(("Swapping & restarting...".into(), t.accent_primary))
                                }
                                UpdateUiState::Error(msg) => Some((msg.clone(), t.danger)),
                            };

                            let update_action = match update_state.clone() {
                                UpdateUiState::Available(info) => {
                                    let label = format!("Update & Restart (v{})", info.version);
                                    div()
                                        .id("set-install-update")
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px((6.0 * z).round()))
                                        .h(px((30.0 * z).round()))
                                        .px(px((12.0 * z).round()))
                                        .rounded(px(999.0))
                                        .bg(t.cta_bg)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.cta_hover))
                                        .active(|s| s.opacity(0.86))
                                        .text_size(px(12.0 * z))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.cta_text)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.start_install_update(info.clone(), cx);
                                        }))
                                        .child(
                                            svg()
                                                .path("icons/download.svg")
                                                .size(px(13.0 * z))
                                                .text_color(t.cta_text),
                                        )
                                        .child(label)
                                        .into_any_element()
                                }
                                UpdateUiState::Checking => div()
                                    .id("set-check-updates-busy")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px((6.0 * z).round()))
                                    .h(px((30.0 * z).round()))
                                    .px(px((12.0 * z).round()))
                                    .rounded(px(999.0))
                                    .bg(t.glass_capsule_bg())
                                    .border_1()
                                    .border_color(t.glass_rim_soft)
                                    .opacity(0.65)
                                    .text_size(px(12.0 * z))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.text_muted)
                                    .child("Checking...")
                                    .into_any_element(),
                                UpdateUiState::Downloading {
                                    bytes_done,
                                    total_bytes,
                                    ..
                                } => {
                                    let label = if total_bytes > 0 {
                                        format!(
                                            "Downloading {:.1} / {:.1} MB...",
                                            bytes_done as f64 / 1_048_576.0,
                                            total_bytes as f64 / 1_048_576.0
                                        )
                                    } else {
                                        format!(
                                            "Downloading {:.1} MB...",
                                            bytes_done as f64 / 1_048_576.0
                                        )
                                    };
                                    div()
                                        .id("set-update-downloading")
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .h(px((30.0 * z).round()))
                                        .px(px((12.0 * z).round()))
                                        .rounded(px(999.0))
                                        .bg(t.glass_capsule_bg())
                                        .border_1()
                                        .border_color(t.accent_secondary)
                                        .text_size(px(12.0 * z))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.accent_primary)
                                        .child(label)
                                        .into_any_element()
                                }
                                UpdateUiState::Verifying { .. } => div()
                                    .id("set-update-verifying")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .h(px((30.0 * z).round()))
                                    .px(px((12.0 * z).round()))
                                    .rounded(px(999.0))
                                    .bg(t.glass_capsule_bg())
                                    .border_1()
                                    .border_color(t.accent_secondary)
                                    .text_size(px(12.0 * z))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.accent_primary)
                                    .child("Verifying SHA-256...")
                                    .into_any_element(),
                                UpdateUiState::Applying { .. } => div()
                                    .id("set-update-applying")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .h(px((30.0 * z).round()))
                                    .px(px((12.0 * z).round()))
                                    .rounded(px(999.0))
                                    .bg(t.glass_capsule_bg())
                                    .border_1()
                                    .border_color(t.accent_secondary)
                                    .text_size(px(12.0 * z))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.accent_primary)
                                    .child("Swapping & restarting...")
                                    .into_any_element(),
                                UpdateUiState::Idle
                                | UpdateUiState::UpToDate
                                | UpdateUiState::Error(_) => div()
                                    .id("set-check-updates")
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px((6.0 * z).round()))
                                    .h(px((30.0 * z).round()))
                                    .px(px((12.0 * z).round()))
                                    .rounded(px(999.0))
                                    .bg(t.glass_capsule_bg())
                                    .border_1()
                                    .border_color(t.glass_rim)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .active(|s| s.opacity(0.86))
                                    .text_size(px(12.0 * z))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.check_for_updates(true, cx);
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/refresh.svg")
                                            .size(px(13.0 * z))
                                            .text_color(t.text_secondary),
                                    )
                                    .child("Check for Updates")
                                    .into_any_element(),
                            };

                            section_card("UPDATES & ABOUT", card_w, z, t)
                                .child(setting_row(
                                    "Check for Updates on Startup",
                                    "Checks GitHub Releases when online; never sends telemetry or file data.",
                                    z,
                                    t,
                                    toggle_pill(
                                        "set-toggle-updates",
                                        check_updates_on_startup,
                                        z,
                                        t,
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_check_updates_on_startup(cx);
                                        }),
                                    ),
                                ))
                                .child(row_divider(t))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap(px((12.0 * z).round()))
                                        .w_full()
                                        .flex_shrink_0()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px((10.0 * z).round()))
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    img(LOGO_ASSET_PATH)
                                                        .size(px((32.0 * z).round()))
                                                        .flex_shrink_0()
                                                        .rounded(px(8.0)),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .min_w_0()
                                                        .gap(px(2.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(12.5 * z))
                                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                                .text_color(t.text_primary)
                                                                .child(format!(
                                                                    "OxiDIR v{}",
                                                                    current_app_version()
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0 * z))
                                                                .text_color(t.text_muted)
                                                                .child("Pure Rust + Zed GPUI · GPL-3.0-only · Offline-first"),
                                                        )
                                                        .when_some(
                                                            update_status_line,
                                                            |el, (msg, color)| {
                                                                el.child(
                                                                    div()
                                                                        .text_size(px(11.0 * z))
                                                                        .text_color(color)
                                                                        .child(msg),
                                                                )
                                                            },
                                                        ),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(px((8.0 * z).round()))
                                                .child(update_action)
                                                .child(
                                                    div()
                                                        .id("set-open-config-dir")
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px((6.0 * z).round()))
                                                        .h(px((30.0 * z).round()))
                                                        .px(px((12.0 * z).round()))
                                                        .rounded(px(999.0))
                                                        .bg(t.glass_capsule_bg())
                                                        .border_1()
                                                        .border_color(t.glass_rim)
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(t.surface_hover))
                                                        .active(|s| s.opacity(0.86))
                                                        .text_size(px(12.0 * z))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(t.text_primary)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.open_config_folder(cx);
                                                        }))
                                                        .child(
                                                            svg()
                                                                .path("icons/folder-open.svg")
                                                                .size(px(13.0 * z))
                                                                .text_color(t.text_secondary),
                                                        )
                                                        .child("Open Config Folder"),
                                                ),
                                        ),
                                )
                        })
                        .with_animation(
                            "settings-enter",
                            Animation::new(Duration::from_millis(160))
                                .with_easing(ease_out_quint()),
                            |el, delta| el.opacity(0.4 + 0.6 * delta).mt(px((1.0 - delta) * 6.0)),
                        ),
                ),
        )
}

fn section_card(title: &'static str, card_w: f32, z: f32, t: ThemeColors) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .w(px(card_w))
        .flex_shrink_0()
        .p(px((14.0 * z).round()))
        .gap(px((10.0 * z).round()))
        .rounded(px(14.0))
        .bg(t.panel_bg)
        .border_1()
        .border_color(t.glass_rim_soft)
        .child(
            div()
                .text_size(px(10.5 * z))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.text_muted)
                .child(title),
        )
}

fn row_divider(t: ThemeColors) -> gpui::Div {
    div()
        .h(px(1.0))
        .w_full()
        .flex_shrink_0()
        .bg(t.border_hairline)
}

fn setting_row(
    label: &'static str,
    description: &'static str,
    z: f32,
    t: ThemeColors,
    control: impl IntoElement,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px((12.0 * z).round()))
        .w_full()
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.0 * z))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(11.5 * z))
                        .text_color(t.text_muted)
                        .child(description),
                ),
        )
        .child(div().flex_shrink_0().child(control))
}

fn segmented_container(t: ThemeColors) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(3.0))
        .rounded(px(999.0))
        .bg(t.inset_bg)
        .border_1()
        .border_color(t.glass_rim_soft)
}

fn segment_pill(
    id: &'static str,
    label: &'static str,
    active: bool,
    z: f32,
    t: ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .h(px((26.0 * z).round()))
        .px(px((10.0 * z).round()))
        .rounded(px(999.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            t.border_strong
        } else {
            rgba(0x00000000)
        })
        .bg(if active {
            t.glass_active_pill_bg()
        } else {
            rgba(0x00000000).into()
        })
        .hover(|s| s.bg(t.surface_hover))
        .active(|s| s.opacity(0.86))
        .text_size(px(11.5 * z))
        .font_weight(if active {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(if active {
            t.text_primary
        } else {
            t.text_secondary
        })
        .on_click(on_click)
        .child(label)
}

fn toggle_pill(
    id: &'static str,
    on: bool,
    z: f32,
    t: ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(id))
        .flex()
        .flex_row()
        .items_center()
        .gap(px((6.0 * z).round()))
        .h(px((28.0 * z).round()))
        .px(px((11.0 * z).round()))
        .rounded(px(999.0))
        .cursor_pointer()
        .border_1()
        .border_color(if on {
            t.border_strong
        } else {
            t.glass_rim_soft
        })
        .bg(if on {
            t.glass_active_pill_bg()
        } else {
            t.glass_capsule_bg()
        })
        .hover(|s| s.bg(t.surface_hover))
        .active(|s| s.opacity(0.86))
        .on_click(on_click)
        .child(
            div()
                .w(px(7.0))
                .h(px(7.0))
                .rounded(px(999.0))
                .bg(if on {
                    t.text_primary
                } else {
                    t.text_muted
                }),
        )
        .child(
            div()
                .text_size(px(11.5 * z))
                .font_weight(if on {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::NORMAL
                })
                .text_color(if on {
                    t.text_primary
                } else {
                    t.text_secondary
                })
                .child(if on { "On" } else { "Off" }),
        )
}

fn step_pill(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    z: f32,
    t: ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let el = div()
        .id(SharedString::from(id))
        .w(px((26.0 * z).round()))
        .h(px((26.0 * z).round()))
        .rounded(px(999.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.0 * z))
        .text_color(if enabled {
            t.text_primary
        } else {
            t.text_muted
        })
        .child(label);
    if enabled {
        el.cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .active(|s| s.opacity(0.86))
            .on_click(on_click)
    } else {
        el.opacity(0.4)
    }
}

fn action_pill(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    z: f32,
    t: ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let el = div()
        .id(SharedString::from(id))
        .h(px((28.0 * z).round()))
        .px(px((10.0 * z).round()))
        .rounded(px(999.0))
        .bg(t.glass_capsule_bg())
        .border_1()
        .border_color(t.glass_rim_soft)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.5 * z))
        .text_color(if enabled {
            t.text_primary
        } else {
            t.text_muted
        })
        .child(label);
    if enabled {
        el.cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .active(|s| s.opacity(0.86))
            .on_click(on_click)
    } else {
        el.opacity(0.45)
    }
}
