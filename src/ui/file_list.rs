use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use oxidir::fs::{IconCategory, SortColumn, SortOrder, supports_thumbnail};
use gpui::{
    Animation, AnimationExt as _, ClickEvent, Context, IntoElement, MouseButton, ObjectFit, Rgba,
    ScrollHandle, SharedString, Window, div, ease_out_quint, img, prelude::*, px, relative, rgba,
    svg, uniform_list,
};

use crate::config::ViewMode;
use crate::ui::icons::{category_icon_color, category_icon_path, favorite_star_color};
use crate::ui::titlebar::format_thousands;
use crate::ui::{
    ChalzFilesApp, ContextMenuState, CustomShellMenuEntry, DragPreviewView, DraggedFiles, PaneId,
    ShellMenuTarget, normalize_cmp_path,
};

pub fn render_file_list(
    app: &mut ChalzFilesApp,
    pane: PaneId,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let icon_style = app.config.icon_style;
    let z = app.zoom_scale();
    let split_open = app.config.split_open;
    let is_active_pane = !split_open || app.active_pane == pane;
    let tag = pane.tag();

    let list_avail_w = app.file_list_avail_w(window.viewport_size().width);
    let show_type_col = list_avail_w >= 500.0 * z;
    let show_modified_col = list_avail_w >= 360.0 * z;
    let col_modified_w = px((128.0 * z).round());
    let col_type_w = px((118.0 * z).round());
    let col_size_w = px((84.0 * z).round());
    let view_mode = app.config.view_mode;
    let show_list_thumbnails = app.config.show_list_thumbnails;
    let sort_col = app.sort_col();
    let sort_order = app.sort_order();
    let op_error = if is_active_pane {
        app.op_error.clone()
    } else {
        None
    };

    let tab = app.pane(pane);
    let pane_title = tab.title();
    let pane_path_display = if tab.is_recycle_bin {
        "Recycle Bin".to_string()
    } else {
        tab.path.to_string_lossy().into_owned()
    };
    let is_recycle_bin = tab.is_recycle_bin;
    let tab_id = tab.id;
    let scan_gen = tab.scan_gen;
    let show_loading = tab.show_loading_ui;
    let scan_loading = tab.scan_loading;
    let scan_progress = tab.scan_progress_count;
    let scan_error = tab.scan_error.clone();
    let entries_empty = tab.entries.is_empty();
    let filtered_count = tab.filtered_indices.len();
    let filter_query = tab.filter_query.clone();
    let can_go_back = tab.can_go_back();
    let can_go_up = tab.can_go_up();
    let scroll_handle = tab.scroll_handle.clone();

    let cut_set: HashSet<String> = app
        .clipboard
        .as_ref()
        .filter(|c| c.is_cut)
        .map(|c| c.paths.iter().map(|p| normalize_cmp_path(p)).collect())
        .unwrap_or_default();

    div()
        .id(SharedString::from(format!("file-list-pane-{tag}")))
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(t.list_bg)
        .rounded(px(18.0))
        .overflow_hidden()
        .border_1()
        .border_color(if split_open && is_active_pane {
            t.accent_secondary
        } else if split_open {
            t.glass_rim_soft
        } else {
            t.glass_rim
        })
        .shadow(t.glass_shadow())
        // Compact pane header strip in dual-pane split view
        .when(split_open, |el| {
            el.child(
                div()
                    .id(SharedString::from(format!("pane-header-{tag}")))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px((8.0 * z).round()))
                    .w_full()
                    .h(px((26.0 * z).round()))
                    .px(px((12.0 * z).round()))
                    .bg(if is_active_pane {
                        t.accent_wash
                    } else {
                        t.header_wash
                    })
                    .border_b_1()
                    .border_color(t.glass_rim_soft)
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.set_active_pane(pane, cx);
                            window.focus(&this.focus_handle);
                        }),
                    )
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
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .flex_shrink_0()
                                    .rounded(px(999.0))
                                    .bg(if is_active_pane {
                                        t.accent_primary
                                    } else {
                                        t.text_muted
                                    }),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.0 * z))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(if is_active_pane {
                                        t.text_primary
                                    } else {
                                        t.text_secondary
                                    })
                                    .child(pane_title),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(10.5 * z))
                                    .text_color(t.text_muted)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(pane_path_display),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px((6.0 * z).round()))
                            .py(px(1.0))
                            .rounded(px(999.0))
                            .bg(if is_active_pane {
                                t.surface_selected
                            } else {
                                t.surface_subtle
                            })
                            .text_size(px(9.5 * z))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if is_active_pane {
                                t.accent_primary
                            } else {
                                t.text_muted
                            })
                            .child(if is_active_pane { "Active" } else { "Inactive" }),
                    ),
            )
        })
        .when_some(op_error, |el, msg| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px((8.0 * z).round()))
                    .px(px((12.0 * z).round()))
                    .py(px((6.0 * z).round()))
                    .bg(t.danger_wash)
                    .border_b_1()
                    .border_color(t.danger)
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
                                    .path("icons/alert-triangle.svg")
                                    .size(px(14.0 * z))
                                    .flex_shrink_0()
                                    .text_color(t.danger),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(12.0 * z))
                                    .text_color(t.text_primary)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(msg),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("dismiss-op-error-{tag}")))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px((20.0 * z).round()))
                            .h(px((20.0 * z).round()))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.op_error = None;
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path("icons/close.svg")
                                    .size(px(11.0 * z))
                                    .text_color(t.text_secondary),
                            ),
                    ),
            )
        })
        .child(if is_recycle_bin {
            render_recycle_bin_pane(app, pane, list_avail_w, z, t, cx).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .w_full()
                // Sticky sortable column headers (List view only)
                .when(view_mode == ViewMode::List, |el| {
                    el.child(
                        div()
                            .id(SharedString::from(format!("file-list-header-{tag}")))
                            .flex()
                            .flex_row()
                            .items_center()
                            .w_full()
                            .h(px((30.0 * z).round()))
                            .px(px((12.0 * z).round()))
                            .bg(t.header_wash)
                            .border_b_1()
                            .border_color(t.glass_rim_soft)
                            .child(
                                header_cell(
                                    &format!("col-name-{tag}"),
                                    "Name",
                                    SortColumn::Name,
                                    sort_col,
                                    sort_order,
                                    false,
                                    z,
                                    t,
                                    cx,
                                )
                                .flex_1()
                                .min_w_0()
                                .pr(px((10.0 * z).round())),
                            )
                            .when(show_modified_col, |el| {
                                el.child(
                                    header_cell(
                                        &format!("col-modified-{tag}"),
                                        "Date Modified",
                                        SortColumn::Modified,
                                        sort_col,
                                        sort_order,
                                        false,
                                        z,
                                        t,
                                        cx,
                                    )
                                    .flex_shrink_0()
                                    .w(col_modified_w),
                                )
                            })
                            .when(show_type_col, |el| {
                                el.child(
                                    header_cell(
                                        &format!("col-type-{tag}"),
                                        "Type",
                                        SortColumn::Type,
                                        sort_col,
                                        sort_order,
                                        false,
                                        z,
                                        t,
                                        cx,
                                    )
                                    .flex_shrink_0()
                                    .w(col_type_w),
                                )
                            })
                            .child(
                                header_cell(
                                    &format!("col-size-{tag}"),
                                    "Size",
                                    SortColumn::Size,
                                    sort_col,
                                    sort_order,
                                    true,
                                    z,
                                    t,
                                    cx,
                                )
                                .flex_shrink_0()
                                .w(col_size_w),
                            ),
                    )
                })
                // Body with 4 required states + virtualized List / Grid
                .child(
                    div()
                        .id(SharedString::from(format!("file-list-body-{tag}")))
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .relative()
                        .overflow_hidden()
                        .drag_over::<DraggedFiles>(move |style, _, _, _| {
                            style
                                .border_2()
                                .border_color(t.accent_secondary)
                                .bg(t.accent_wash)
                        })
                        .on_drop::<DraggedFiles>(cx.listener(
                            move |this, dragged, window, cx| {
                                let dest = this.pane(pane).path.clone();
                                this.handle_drop_to_folder(dragged, dest, window, cx);
                            },
                        ))
                        .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
                            style
                                .border_2()
                                .border_color(t.accent_secondary)
                                .bg(t.accent_wash)
                        })
                        .on_drop::<gpui::ExternalPaths>(cx.listener(
                            move |this, ext: &gpui::ExternalPaths, window, cx| {
                                let dest = this.pane(pane).path.clone();
                                this.handle_drop_paths_to_folder(ext.paths(), dest, window, cx);
                            },
                        ))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                this.set_active_pane(pane, cx);
                                this.context_menu = None;
                                this.close_custom_shell_menu(cx);
                                this.sort_menu_open = false;
                                if this.rename_state.is_none() {
                                    window.focus(&this.focus_handle);
                                }
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                this.set_active_pane(pane, cx);
                                window.focus(&this.focus_handle);
                                this.close_custom_shell_menu(cx);
                                this.sort_menu_open = false;
                                this.context_menu = Some(ContextMenuState {
                                    position: ev.position,
                                    target_entry: None,
                                    pane,
                                });
                                cx.notify();
                            }),
                        )
                        .child(if show_loading {
                            div()
                                .relative()
                                .size_full()
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .w_full()
                                        .h(px(2.0))
                                        .overflow_hidden()
                                        .bg(t.surface_subtle)
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(0.28))
                                                .bg(t.accent_primary)
                                                .with_animation(
                                                    SharedString::from(format!(
                                                        "list-load-sweep-{tag}-{tab_id}-{scan_gen}"
                                                    )),
                                                    Animation::new(Duration::from_millis(900))
                                                        .repeat(),
                                                    |el, delta| el.ml(relative(delta * 0.72)),
                                                ),
                                        ),
                                )
                                .child(render_loading_state(scan_progress, z, t))
                                .into_any_element()
                        } else {
                            let body_content = if let Some((kind, message)) = scan_error {
                                render_error_state(
                                    tag,
                                    pane,
                                    kind.label(),
                                    &message,
                                    can_go_back,
                                    can_go_up,
                                    z,
                                    t,
                                    cx,
                                )
                                .into_any_element()
                            } else if !scan_loading
                                && (entries_empty
                                    || (filtered_count == 0 && filter_query.is_empty()))
                            {
                                render_empty_state(tag, pane, z, t, cx).into_any_element()
                            } else if !scan_loading && !entries_empty && filtered_count == 0 {
                                render_no_matches_state(tag, pane, &filter_query, z, t, cx)
                                    .into_any_element()
                            } else if view_mode == ViewMode::Grid {
                                let cols = app.grid_cols(app.last_viewport_w);
                                let row_count = filtered_count.div_ceil(cols);
                                let tile_w = app.grid_tile_width();
                                let thumb_h = (tile_w * 0.72).round();
                                let text_h = (46.0 * z).round();
                                let tile_h = thumb_h + text_h;
                                let row_h = px(tile_h + 10.0);
                                let thumb_px = app.grid_thumb_px();

                                uniform_list(
                                    SharedString::from(format!("chalz-file-grid-{tag}")),
                                    row_count,
                                    cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                                        let tab_id = this.pane(pane).id;
                                        let tab_path = this.pane(pane).entries_path.clone();
                                        let vis_len = this.pane(pane).filtered_indices.len();
                                        let rename_snapshot = this.rename_state.clone();
                                        let selected_paths = this.selected_paths_in_pane(pane);
                                        let mut rows = Vec::with_capacity(range.len());

                                        for row_ix in range {
                                            let start = row_ix * cols;
                                            let mut tiles = Vec::with_capacity(cols);
                                            for col_ix in 0..cols {
                                                let vis_ix = start + col_ix;
                                                if vis_ix >= vis_len {
                                                    break;
                                                }
                                                let entry_idx =
                                                    this.pane(pane).filtered_indices[vis_ix];
                                                let entry =
                                                    &this.pane(pane).entries[entry_idx as usize];
                                                let is_selected =
                                                    this.pane(pane).selected.contains(&entry_idx);
                                                let is_focused =
                                                    this.pane(pane).focused_vis == Some(vis_ix);
                                                let is_dir = entry.is_dir();
                                                let item_path =
                                                    tab_path.join(entry.name.as_str());
                                                let is_cut = cut_set
                                                    .contains(&normalize_cmp_path(&item_path));
                                                let is_renaming = rename_snapshot
                                                    .as_ref()
                                                    .is_some_and(|r| {
                                                        r.tab_id == tab_id
                                                            && r.entry_idx == entry_idx
                                                    });
                                                let icon_path =
                                                    category_icon_path(entry.category);
                                                let icon_color = category_icon_color(
                                                    entry.category,
                                                    icon_style,
                                                    &t,
                                                );
                                                let name = entry.name.to_string();
                                                let folder_size = if is_dir {
                                                    this.folder_size_display(&item_path)
                                                } else {
                                                    None
                                                };
                                                let (subtitle, subtitle_accent) = if is_dir {
                                                    match folder_size {
                                                        Some((text, complete)) => (text, !complete),
                                                        None => ("Folder".to_string(), false),
                                                    }
                                                } else {
                                                    (entry.size_label().to_string(), false)
                                                };
                                                let is_hidden = entry.is_hidden();
                                                let is_video =
                                                    entry.category == IconCategory::Video;
                                                let can_thumb = supports_thumbnail(
                                                    entry.category,
                                                    entry.name.as_str(),
                                                );

                                                let thumb = if can_thumb {
                                                    this.request_thumb_if_needed(
                                                        item_path.clone(),
                                                        thumb_px,
                                                    )
                                                } else {
                                                    None
                                                };

                                                let drag_paths = if is_selected
                                                    && !selected_paths.is_empty()
                                                {
                                                    selected_paths.clone()
                                                } else {
                                                    vec![item_path.clone()]
                                                };
                                                let drag_payload = DraggedFiles {
                                                    paths: drag_paths,
                                                    primary_name: name.clone(),
                                                    primary_is_dir: is_dir,
                                                };
                                                let drop_dest = item_path.clone();
                                                let drop_dest_ext = item_path.clone();

                                                let tile = div()
                                                    .id(SharedString::from(format!(
                                                        "grid-tile-{tag}-{vis_ix}"
                                                    )))
                                                    .flex()
                                                    .flex_col()
                                                    .w(px(tile_w))
                                                    .h(px(tile_h))
                                                    .p(px(6.0))
                                                    .gap(px(6.0))
                                                    .rounded(px(14.0))
                                                    .cursor_pointer()
                                                    .border_1()
                                                    .border_color(if is_selected {
                                                        t.border_strong
                                                    } else {
                                                        t.border_hairline
                                                    })
                                                    .bg(if is_selected {
                                                        t.surface_selected
                                                    } else if is_focused {
                                                        t.surface_subtle
                                                    } else {
                                                        t.tile_bg
                                                    })
                                                    .when(is_cut, |el| el.opacity(0.5))
                                                    .hover(|s| s.bg(t.surface_hover))
                                                    .when(!is_renaming, |el| {
                                                        el.on_drag(
                                                            drag_payload,
                                                            move |dragged: &DraggedFiles,
                                                                  _,
                                                                  _,
                                                                  cx| {
                                                                let count = dragged.paths.len();
                                                                let label =
                                                                    dragged.primary_name.clone();
                                                                let is_dir = dragged.primary_is_dir;
                                                                cx.new(move |_| DragPreviewView {
                                                                    count,
                                                                    label,
                                                                    is_dir,
                                                                    theme: t,
                                                                    icon_style,
                                                                })
                                                            },
                                                        )
                                                    })
                                                    .when(is_dir && !is_renaming, |el| {
                                                        el.drag_over::<DraggedFiles>(
                                                            move |style, _, _, _| {
                                                                style
                                                                    .border_color(
                                                                        t.accent_secondary,
                                                                    )
                                                                    .bg(t.accent_wash)
                                                            },
                                                        )
                                                        .on_drop::<DraggedFiles>(cx.listener(
                                                            move |app, dragged, window, cx| {
                                                                app.handle_drop_to_folder(
                                                                    dragged,
                                                                    drop_dest.clone(),
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .drag_over::<gpui::ExternalPaths>(
                                                            move |style, _, _, _| {
                                                                style
                                                                    .border_color(
                                                                        t.accent_secondary,
                                                                    )
                                                                    .bg(t.accent_wash)
                                                            },
                                                        )
                                                        .on_drop::<gpui::ExternalPaths>(cx.listener(
                                                            move |app, ext: &gpui::ExternalPaths, window, cx| {
                                                                app.handle_drop_paths_to_folder(
                                                                    ext.paths(),
                                                                    drop_dest_ext.clone(),
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                    })
                                                    .on_click(cx.listener(
                                                        move |app, ev: &ClickEvent, window, cx| {
                                                            if is_renaming {
                                                                return;
                                                            }
                                                            window.focus(&app.focus_handle);
                                                            if ev.click_count() >= 2 {
                                                                app.select_row_in_pane(
                                                                    pane, vis_ix, false, false, cx,
                                                                );
                                                                app.open_entry_in_pane(
                                                                    pane, entry_idx, cx,
                                                                );
                                                            } else {
                                                                app.select_row_in_pane(
                                                                    pane,
                                                                    vis_ix,
                                                                    ev.modifiers().control,
                                                                    ev.modifiers().shift,
                                                                    cx,
                                                                );
                                                            }
                                                        },
                                                    ))
                                                    .on_mouse_down(
                                                        MouseButton::Right,
                                                        cx.listener(
                                                            move |app,
                                                                  ev: &gpui::MouseDownEvent,
                                                                  window,
                                                                  cx| {
                                                                cx.stop_propagation();
                                                                app.set_active_pane(pane, cx);
                                                                window.focus(&app.focus_handle);
                                                                if !app
                                                                    .pane(pane)
                                                                    .selected
                                                                    .contains(&entry_idx)
                                                                {
                                                                    app.select_row_in_pane(
                                                                        pane, vis_ix, false, false,
                                                                        cx,
                                                                    );
                                                                }
                                                                app.close_custom_shell_menu(cx);
                                                                app.sort_menu_open = false;
                                                                app.context_menu =
                                                                    Some(ContextMenuState {
                                                                        position: ev.position,
                                                                        target_entry: Some(
                                                                            entry_idx,
                                                                        ),
                                                                        pane,
                                                                    });
                                                                cx.notify();
                                                            },
                                                        ),
                                                    )
                                                    .child(
                                                        div()
                                                            .relative()
                                                            .w_full()
                                                            .h(px(thumb_h))
                                                            .rounded(px(10.0))
                                                            .bg(t.inset_bg)
                                                            .border_1()
                                                            .border_color(t.inset_border)
                                                            .overflow_hidden()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(if let Some(render_img) = thumb {
                                                                img(render_img)
                                                                    .size_full()
                                                                    .object_fit(ObjectFit::Cover)
                                                                    .when(is_hidden, |el| {
                                                                        el.opacity(0.65)
                                                                    })
                                                                    .into_any_element()
                                                            } else {
                                                                svg()
                                                                    .path(icon_path)
                                                                    .size(px((42.0 * z).round()))
                                                                    .text_color(icon_color)
                                                                    .when(is_hidden, |el| {
                                                                        el.opacity(0.65)
                                                                    })
                                                                    .into_any_element()
                                                            })
                                                            .when(is_video, |el| {
                                                                el.child(
                                                                    div()
                                                                        .absolute()
                                                                        .bottom(px(6.0))
                                                                        .right(px(6.0))
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .w(px(22.0))
                                                                        .h(px(22.0))
                                                                        .rounded(px(999.0))
                                                                        .bg(t.surface_elevated)
                                                                        .border_1()
                                                                        .border_color(
                                                                            t.border_strong,
                                                                        )
                                                                        .child(
                                                                            svg()
                                                                                .path(
                                                                                    "icons/play.svg",
                                                                                )
                                                                                .size(px(11.0))
                                                                                .text_color(
                                                                                    t.text_primary,
                                                                                ),
                                                                        ),
                                                                )
                                                            }),
                                                    )
                                                    .child(if is_renaming {
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .px(px(4.0))
                                                            .rounded(px(5.0))
                                                            .bg(t.inset_bg)
                                                            .border_1()
                                                            .border_color(t.accent_secondary)
                                                            .on_mouse_down_out(cx.listener(
                                                                |app, _, window, cx| {
                                                                    let text = app
                                                                        .rename_input
                                                                        .read(cx)
                                                                        .text()
                                                                        .to_string();
                                                                    app.commit_rename(
                                                                        &text, window, cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(this.rename_input.clone())
                                                            .into_any_element()
                                                    } else {
                                                        let label_w = px((tile_w - 16.0).max(40.0));
                                                        div()
                                                            .w(label_w)
                                                            .flex()
                                                            .flex_col()
                                                            .px(px(2.0))
                                                            .gap(px(1.0))
                                                            .child(
                                                                div()
                                                                    .w(label_w)
                                                                    .flex()
                                                                    .flex_row()
                                                                    .overflow_hidden()
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .overflow_hidden()
                                                                            .text_size(px(11.5 * z))
                                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                                            .text_color(if is_hidden {
                                                                                t.text_secondary
                                                                            } else {
                                                                                t.text_primary
                                                                            })
                                                                            .text_ellipsis()
                                                                            .whitespace_nowrap()
                                                                            .child(name),
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .w(label_w)
                                                                    .flex()
                                                                    .flex_row()
                                                                    .overflow_hidden()
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .overflow_hidden()
                                                                            .text_size(px(10.0 * z))
                                                                            .text_color(if subtitle_accent {
                                                                                t.accent_primary
                                                                            } else {
                                                                                t.text_muted
                                                                            })
                                                                            .text_ellipsis()
                                                                            .whitespace_nowrap()
                                                                            .child(subtitle),
                                                                    ),
                                                            )
                                                            .into_any_element()
                                                    });

                                                tiles.push(tile);
                                            }

                                            rows.push(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "grid-row-{tag}-{row_ix}"
                                                    )))
                                                    .flex()
                                                    .flex_row()
                                                    .items_start()
                                                    .gap(px(10.0))
                                                    .w_full()
                                                    .h(row_h)
                                                    .px(px(10.0))
                                                    .pt(px(5.0))
                                                    .children(tiles),
                                            );
                                        }
                                        rows
                                    }),
                                )
                                .track_scroll(scroll_handle)
                                .size_full()
                                .into_any_element()
                            } else {
                                let row_h = px((32.0 * z).round());
                                let inner_h = px((28.0 * z).round());
                                let list_thumb_px = (48.0 * z).round() as u32;
                                uniform_list(
                                    SharedString::from(format!("chalz-file-list-{tag}")),
                                    filtered_count,
                                    cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                                        let tab_id = this.pane(pane).id;
                                        let tab_path = this.pane(pane).entries_path.clone();
                                        let rename_snapshot = this.rename_state.clone();
                                        let selected_paths = this.selected_paths_in_pane(pane);
                                        let mut rows = Vec::with_capacity(range.len());

                                        for vis_ix in range {
                                            let entry_idx =
                                                this.pane(pane).filtered_indices[vis_ix];
                                            let entry =
                                                &this.pane(pane).entries[entry_idx as usize];
                                            let is_selected =
                                                this.pane(pane).selected.contains(&entry_idx);
                                            let is_focused =
                                                this.pane(pane).focused_vis == Some(vis_ix);
                                            let is_dir = entry.is_dir();
                                            let item_path = tab_path.join(entry.name.as_str());
                                            let is_cut = cut_set
                                                .contains(&normalize_cmp_path(&item_path));
                                            let is_renaming =
                                                rename_snapshot.as_ref().is_some_and(|r| {
                                                    r.tab_id == tab_id && r.entry_idx == entry_idx
                                                });
                                            let rename_err = if is_renaming {
                                                rename_snapshot
                                                    .as_ref()
                                                    .and_then(|r| r.error.clone())
                                            } else {
                                                None
                                            };

                                            let icon_path = category_icon_path(entry.category);
                                            let icon_color = category_icon_color(
                                                entry.category,
                                                icon_style,
                                                &t,
                                            );
                                            let name = entry.name.to_string();
                                            let modified = entry.modified_label().to_string();
                                            let type_label = entry.type_label().to_string();
                                            let folder_size = if is_dir {
                                                this.folder_size_display(&item_path)
                                            } else {
                                                None
                                            };
                                            let (size_label, size_streaming) = if is_dir {
                                                match folder_size {
                                                    Some((text, complete)) => (text, !complete),
                                                    None => (String::new(), false),
                                                }
                                            } else {
                                                (entry.size_label().to_string(), false)
                                            };
                                            let is_hidden = entry.is_hidden();
                                            let can_thumb = supports_thumbnail(
                                                entry.category,
                                                entry.name.as_str(),
                                            );

                                            let thumb = if can_thumb && show_list_thumbnails {
                                                this.request_thumb_if_needed(
                                                    item_path.clone(),
                                                    list_thumb_px,
                                                )
                                            } else {
                                                None
                                            };

                                            let drag_paths = if is_selected
                                                && !selected_paths.is_empty()
                                            {
                                                selected_paths.clone()
                                            } else {
                                                vec![item_path.clone()]
                                            };
                                            let drag_payload = DraggedFiles {
                                                paths: drag_paths,
                                                primary_name: name.clone(),
                                                primary_is_dir: is_dir,
                                            };
                                            let drop_dest = item_path.clone();
                                            let drop_dest_ext = item_path.clone();

                                            let row = div()
                                                .id(SharedString::from(format!(
                                                    "list-row-{tag}-{vis_ix}"
                                                )))
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .w_full()
                                                .h(row_h)
                                                .px(px((6.0 * z).round()))
                                                .when(is_cut, |el| el.opacity(0.5))
                                                .when(!is_renaming, |el| {
                                                    el.on_drag(
                                                        drag_payload,
                                                        move |dragged: &DraggedFiles, _, _, cx| {
                                                            let count = dragged.paths.len();
                                                            let label =
                                                                dragged.primary_name.clone();
                                                            let is_dir = dragged.primary_is_dir;
                                                            cx.new(move |_| DragPreviewView {
                                                                count,
                                                                label,
                                                                is_dir,
                                                                theme: t,
                                                                icon_style,
                                                            })
                                                        },
                                                    )
                                                })
                                                .on_click(cx.listener(
                                                    move |app, ev: &ClickEvent, window, cx| {
                                                        if is_renaming {
                                                            return;
                                                        }
                                                        window.focus(&app.focus_handle);
                                                        if ev.click_count() >= 2 {
                                                            app.select_row_in_pane(
                                                                pane, vis_ix, false, false, cx,
                                                            );
                                                            app.open_entry_in_pane(
                                                                pane, entry_idx, cx,
                                                            );
                                                        } else {
                                                            app.select_row_in_pane(
                                                                pane,
                                                                vis_ix,
                                                                ev.modifiers().control,
                                                                ev.modifiers().shift,
                                                                cx,
                                                            );
                                                        }
                                                    },
                                                ))
                                                .on_mouse_down(
                                                    MouseButton::Right,
                                                    cx.listener(
                                                        move |app,
                                                              ev: &gpui::MouseDownEvent,
                                                              window,
                                                              cx| {
                                                            cx.stop_propagation();
                                                            app.set_active_pane(pane, cx);
                                                            window.focus(&app.focus_handle);
                                                            if !app
                                                                .pane(pane)
                                                                .selected
                                                                .contains(&entry_idx)
                                                            {
                                                                app.select_row_in_pane(
                                                                    pane, vis_ix, false, false, cx,
                                                                );
                                                            }
                                                            app.close_custom_shell_menu(cx);
                                                            app.sort_menu_open = false;
                                                            app.context_menu =
                                                                Some(ContextMenuState {
                                                                    position: ev.position,
                                                                    target_entry: Some(entry_idx),
                                                                    pane,
                                                                });
                                                            cx.notify();
                                                        },
                                                    ),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .w_full()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .h(inner_h)
                                                        .px(px((6.0 * z).round()))
                                                        .rounded(px(7.0))
                                                        .border_1()
                                                        .border_color(if is_selected {
                                                            t.border_strong
                                                        } else {
                                                            rgba(0x00000000)
                                                        })
                                                        .bg(if is_selected {
                                                            t.surface_selected
                                                        } else if is_focused {
                                                            t.surface_subtle
                                                        } else {
                                                            rgba(0x00000000)
                                                        })
                                                        .hover(|s| s.bg(t.surface_hover))
                                                        .when(is_dir && !is_renaming, |el| {
                                                            el.drag_over::<DraggedFiles>(
                                                                move |style, _, _, _| {
                                                                    style
                                                                        .border_color(
                                                                            t.accent_secondary,
                                                                        )
                                                                        .bg(t.accent_wash)
                                                                },
                                                            )
                                                            .on_drop::<DraggedFiles>(cx.listener(
                                                                move |app, dragged, window, cx| {
                                                                    app.handle_drop_to_folder(
                                                                        dragged,
                                                                        drop_dest.clone(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                            .drag_over::<gpui::ExternalPaths>(
                                                                move |style, _, _, _| {
                                                                    style
                                                                        .border_color(
                                                                            t.accent_secondary,
                                                                        )
                                                                        .bg(t.accent_wash)
                                                                },
                                                            )
                                                            .on_drop::<gpui::ExternalPaths>(
                                                                cx.listener(
                                                                    move |app, ext: &gpui::ExternalPaths, window, cx| {
                                                                        app.handle_drop_paths_to_folder(
                                                                            ext.paths(),
                                                                            drop_dest_ext.clone(),
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                ),
                                                            )
                                                        })
                                                        // Name cell
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px((8.0 * z).round()))
                                                                .flex_1()
                                                                .min_w_0()
                                                                .overflow_hidden()
                                                                .pr(px((12.0 * z).round()))
                                                                .child(if let Some(render_img) = thumb {
                                                                    div()
                                                                        .w(px((20.0 * z).round()))
                                                                        .h(px((20.0 * z).round()))
                                                                        .flex_shrink_0()
                                                                        .overflow_hidden()
                                                                        .rounded(px(4.0))
                                                                        .bg(t.surface_subtle)
                                                                        .when(is_hidden, |el| el.opacity(0.65))
                                                                        .child(
                                                                            img(render_img)
                                                                                .size_full()
                                                                                .object_fit(ObjectFit::Cover),
                                                                        )
                                                                        .into_any_element()
                                                                } else {
                                                                    svg()
                                                                        .path(icon_path)
                                                                        .size(px(16.0 * z))
                                                                        .flex_shrink_0()
                                                                        .text_color(icon_color)
                                                                        .when(is_hidden, |el| el.opacity(0.65))
                                                                        .into_any_element()
                                                                })
                                                                .child(if is_renaming {
                                                                    div()
                                                                        .flex()
                                                                        .flex_row()
                                                                        .items_center()
                                                                        .gap(px(6.0))
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .h(px((24.0 * z).round()))
                                                                        .px(px(6.0))
                                                                        .rounded(px(4.0))
                                                                        .bg(t.inset_bg)
                                                                        .border_1()
                                                                        .border_color(if rename_err.is_some() {
                                                                            t.danger
                                                                        } else {
                                                                            t.accent_secondary
                                                                        })
                                                                        .on_mouse_down_out(cx.listener(
                                                                            |app, _, window, cx| {
                                                                                let text = app
                                                                                    .rename_input
                                                                                    .read(cx)
                                                                                    .text()
                                                                                    .to_string();
                                                                                app.commit_rename(&text, window, cx);
                                                                            },
                                                                        ))
                                                                        .child(
                                                                            div()
                                                                                .flex_1()
                                                                                .min_w_0()
                                                                                .child(this.rename_input.clone()),
                                                                        )
                                                                        .when_some(rename_err, |el, err| {
                                                                            el.child(
                                                                                div()
                                                                                    .text_size(px(10.5 * z))
                                                                                    .text_color(t.danger)
                                                                                    .whitespace_nowrap()
                                                                                    .child(err),
                                                                            )
                                                                        })
                                                                        .into_any_element()
                                                                } else {
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w_0()
                                                                        .overflow_hidden()
                                                                        .text_size(px(12.5 * z))
                                                                        .text_color(if is_hidden {
                                                                            t.text_secondary
                                                                        } else {
                                                                            t.text_primary
                                                                        })
                                                                        .text_ellipsis()
                                                                        .whitespace_nowrap()
                                                                        .child(name)
                                                                        .into_any_element()
                                                                }),
                                                        )
                                                        // Modified cell
                                                        .when(show_modified_col, |el| {
                                                            el.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .w(col_modified_w)
                                                                    .pr(px((8.0 * z).round()))
                                                                    .overflow_hidden()
                                                                    .text_size(px(11.5 * z))
                                                                    .text_color(t.text_secondary)
                                                                    .whitespace_nowrap()
                                                                    .text_ellipsis()
                                                                    .child(modified),
                                                            )
                                                        })
                                                        // Type cell
                                                        .when(show_type_col, |el| {
                                                            el.child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .w(col_type_w)
                                                                    .pr(px((8.0 * z).round()))
                                                                    .overflow_hidden()
                                                                    .text_size(px(11.5 * z))
                                                                    .text_color(t.text_secondary)
                                                                    .whitespace_nowrap()
                                                                    .text_ellipsis()
                                                                    .child(type_label),
                                                            )
                                                        })
                                                        // Size cell
                                                        .child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .w(col_size_w)
                                                                .overflow_hidden()
                                                                .flex()
                                                                .justify_end()
                                                                .font_family("Cascadia Mono")
                                                                .text_size(px(11.5 * z))
                                                                .text_color(if size_streaming {
                                                                    t.accent_primary
                                                                } else {
                                                                    t.text_secondary
                                                                })
                                                                .whitespace_nowrap()
                                                                .text_ellipsis()
                                                                .child(size_label),
                                                        ),
                                                );

                                            rows.push(row);
                                        }
                                        rows
                                    }),
                                )
                                .track_scroll(scroll_handle)
                                .size_full()
                                .into_any_element()
                            };

                            div()
                                .size_full()
                                .child(body_content)
                                .with_animation(
                                    SharedString::from(format!(
                                        "list-enter-{tag}-{tab_id}-{scan_gen}"
                                    )),
                                    Animation::new(Duration::from_millis(160))
                                        .with_easing(ease_out_quint()),
                                    |el, delta| {
                                        el.opacity(0.65 + 0.35 * delta).mt(px((1.0 - delta) * 6.0))
                                    },
                                )
                                .into_any_element()
                        }),
                )
                .into_any_element()
        })
}

fn render_recycle_bin_pane(
    app: &mut ChalzFilesApp,
    pane: PaneId,
    list_avail_w: f32,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let tag = pane.tag();
    let icon_style = app.config.icon_style;
    let show_orig_dir = list_avail_w >= 480.0 * z;
    let show_deleted = list_avail_w >= 360.0 * z;
    let col_deleted_w = px((128.0 * z).round());
    let col_size_w = px((78.0 * z).round());
    let tab = app.pane(pane);
    let vis_indices = tab.visible_recycle_indices();
    let vis_len = vis_indices.len();
    let total_len = tab.recycle_items.len();
    let has_sel = !tab.recycle_selected.is_empty();
    let has_items = total_len > 0;
    let loading = tab.recycle_loading;
    let confirm_empty = tab.confirm_empty_bin;
    let filter_query = tab.filter_query.clone();
    let scroll_handle = tab.scroll_handle.clone();

    div()
        .id(SharedString::from(format!("recycle-bin-pane-{tag}")))
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .drag_over::<DraggedFiles>(move |style, _, _, _| {
            style.border_2().border_color(t.danger).bg(t.danger_wash)
        })
        .on_drop::<DraggedFiles>(cx.listener(|this, dragged, _, cx| {
            this.handle_drop_to_recycle_bin(dragged, cx);
        }))
        .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
            style.border_2().border_color(t.danger).bg(t.danger_wash)
        })
        .on_drop::<gpui::ExternalPaths>(cx.listener(|this, ext: &gpui::ExternalPaths, _, cx| {
            this.handle_drop_paths_to_recycle_bin(ext.paths(), cx);
        }))
        // Top Recycle Bin action bar
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px((8.0 * z).round()))
                .w_full()
                .h(px((44.0 * z).round()))
                .px(px((12.0 * z).round()))
                .bg(t.header_wash)
                .border_b_1()
                .border_color(t.glass_rim_soft)
                .child(
                    div()
                        .id(SharedString::from(format!("btn-recycle-restore-selected-{tag}")))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((6.0 * z).round()))
                        .h(px((28.0 * z).round()))
                        .px(px((11.0 * z).round()))
                        .rounded(px(999.0))
                        .border_1()
                        .border_color(if has_sel && !loading {
                            t.border_strong
                        } else {
                            t.glass_rim_soft
                        })
                        .bg(if has_sel && !loading {
                            t.surface_active
                        } else {
                            t.surface_subtle
                        })
                        .text_size(px(12.0 * z))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if has_sel && !loading {
                            t.text_primary
                        } else {
                            t.text_muted
                        })
                        .when(has_sel && !loading, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .active(|s| s.opacity(0.86))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.restore_recycle_selected(pane, false, cx);
                                }))
                        })
                        .when(!has_sel || loading, |el| el.opacity(0.45))
                        .child("Restore Selected"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("btn-recycle-restore-all-{tag}")))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((6.0 * z).round()))
                        .h(px((28.0 * z).round()))
                        .px(px((11.0 * z).round()))
                        .rounded(px(999.0))
                        .border_1()
                        .border_color(t.glass_rim_soft)
                        .bg(t.surface_subtle)
                        .text_size(px(12.0 * z))
                        .text_color(if has_items && !loading {
                            t.text_primary
                        } else {
                            t.text_muted
                        })
                        .when(has_items && !loading, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .active(|s| s.opacity(0.86))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.restore_recycle_selected(pane, true, cx);
                                }))
                        })
                        .when(!has_items || loading, |el| el.opacity(0.45))
                        .child("Restore All"),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id(SharedString::from(format!("btn-recycle-empty-{tag}")))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((6.0 * z).round()))
                        .h(px((28.0 * z).round()))
                        .px(px((12.0 * z).round()))
                        .rounded(px(999.0))
                        .border_1()
                        .border_color(if has_items && !loading {
                            t.danger
                        } else {
                            t.glass_rim_soft
                        })
                        .bg(if has_items && !loading {
                            t.danger_wash
                        } else {
                            t.surface_subtle
                        })
                        .text_size(px(12.0 * z))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(if has_items && !loading {
                            t.danger
                        } else {
                            t.text_muted
                        })
                        .when(has_items && !loading, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .active(|s| s.opacity(0.8))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.pane_mut(pane).confirm_empty_bin = true;
                                    cx.notify();
                                }))
                        })
                        .when(!has_items || loading, |el| el.opacity(0.45))
                        .child(
                            svg()
                                .path("icons/trash.svg")
                                .size(px(13.0 * z))
                                .text_color(if has_items && !loading {
                                    t.danger
                                } else {
                                    t.text_muted
                                }),
                        )
                        .child("Empty Recycle Bin"),
                ),
        )
        // Inline confirmation strip for emptying
        .when(confirm_empty && has_items, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px((10.0 * z).round()))
                    .px(px((14.0 * z).round()))
                    .py(px((8.0 * z).round()))
                    .bg(t.danger_wash)
                    .border_b_1()
                    .border_color(t.danger)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px((8.0 * z).round()))
                            .child(
                                svg()
                                    .path("icons/alert-triangle.svg")
                                    .size(px(14.0 * z))
                                    .text_color(t.danger),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0 * z))
                                    .text_color(t.text_primary)
                                    .child(format!(
                                        "Permanently delete all {} {} in Recycle Bin? This cannot be undone.",
                                        format_thousands(total_len),
                                        if total_len == 1 { "item" } else { "items" }
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px((6.0 * z).round()))
                            .child(
                                div()
                                    .id(SharedString::from(format!("btn-confirm-empty-bin-{tag}")))
                                    .h(px((26.0 * z).round()))
                                    .px(px((11.0 * z).round()))
                                    .rounded(px(999.0))
                                    .bg(t.danger)
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.92))
                                    .text_size(px(11.5 * z))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgba(0xFFFFFFFF))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.empty_recycle_bin_confirmed(pane, cx);
                                    }))
                                    .child("Empty Permanently"),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("btn-cancel-empty-bin-{tag}")))
                                    .h(px((26.0 * z).round()))
                                    .px(px((10.0 * z).round()))
                                    .rounded(px(999.0))
                                    .bg(t.surface_subtle)
                                    .border_1()
                                    .border_color(t.glass_rim_soft)
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .text_size(px(11.5 * z))
                                    .text_color(t.text_primary)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.pane_mut(pane).confirm_empty_bin = false;
                                        cx.notify();
                                    }))
                                    .child("Cancel"),
                            ),
                    ),
            )
        })
        // Recycle Bin column headers
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .h(px((30.0 * z).round()))
                .px(px((12.0 * z).round()))
                .bg(t.header_wash)
                .border_b_1()
                .border_color(t.glass_rim_soft)
                .text_size(px(11.0 * z))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.text_secondary)
                .child(div().flex_1().min_w_0().pr(px((10.0 * z).round())).child("Name"))
                .when(show_orig_dir, |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pr(px((10.0 * z).round()))
                            .child("Original Location"),
                    )
                })
                .when(show_deleted, |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .w(col_deleted_w)
                            .pr(px((8.0 * z).round()))
                            .child("Date Deleted"),
                    )
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .w(col_size_w)
                        .flex()
                        .justify_end()
                        .child("Size"),
                ),
        )
        // Body
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(if loading && vis_len == 0 {
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .size_full()
                        .gap(px((8.0 * z).round()))
                        .child(
                            svg()
                                .path("icons/recycle-bin.svg")
                                .size(px(28.0 * z))
                                .text_color(t.accent_primary),
                        )
                        .child(
                            div()
                                .text_size(px(13.0 * z))
                                .text_color(t.text_secondary)
                                .child("Loading Recycle Bin..."),
                        )
                        .into_any_element()
                } else if vis_len == 0 {
                    if !filter_query.is_empty() && total_len > 0 {
                        render_no_matches_state(tag, pane, &filter_query, z, t, cx)
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .size_full()
                            .gap(px((10.0 * z).round()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px((48.0 * z).round()))
                                    .h(px((48.0 * z).round()))
                                    .rounded(px(14.0))
                                    .bg(t.surface_subtle)
                                    .border_1()
                                    .border_color(t.glass_rim_soft)
                                    .child(
                                        svg()
                                            .path("icons/recycle-bin.svg")
                                            .size(px(22.0 * z))
                                            .text_color(t.text_muted),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5 * z))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .child("Recycle Bin is empty"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0 * z))
                                    .text_color(t.text_muted)
                                    .child("Deleted files and folders will appear here for easy recovery."),
                            )
                            .into_any_element()
                    }
                } else {
                    let row_h = px((32.0 * z).round());
                    let inner_h = px((28.0 * z).round());
                    uniform_list(
                        SharedString::from(format!("chalz-recycle-list-{tag}")),
                        vis_len,
                        cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                            let vis = this.pane(pane).visible_recycle_indices();
                            let mut rows = Vec::with_capacity(range.len());
                            for vis_ix in range {
                                let item_ix = vis[vis_ix];
                                let item = &this.pane(pane).recycle_items[item_ix];
                                let is_selected =
                                    this.pane(pane).recycle_selected.contains(&item.id);
                                let icon_path = category_icon_path(item.category);
                                let icon_color =
                                    category_icon_color(item.category, icon_style, &t);
                                let name = item.original_name.to_string();
                                let orig_dir = item.original_dir.to_string();
                                let deleted_at = item.deleted_label().to_string();
                                let size_label = item.size_label().to_string();

                                rows.push(
                                    div()
                                        .id(SharedString::from(format!(
                                            "recycle-row-{tag}-{vis_ix}"
                                        )))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .w_full()
                                        .h(row_h)
                                        .px(px((6.0 * z).round()))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(
                                                move |app, ev: &gpui::MouseDownEvent, window, cx| {
                                                    cx.stop_propagation();
                                                    window.focus(&app.focus_handle);
                                                    app.select_recycle_row_in_pane(
                                                        pane,
                                                        vis_ix,
                                                        ev.modifiers.control,
                                                        ev.modifiers.shift,
                                                        cx,
                                                    );
                                                },
                                            ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .w_full()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .h(inner_h)
                                                .px(px((6.0 * z).round()))
                                                .rounded(px(7.0))
                                                .border_1()
                                                .border_color(if is_selected {
                                                    t.border_strong
                                                } else {
                                                    rgba(0x00000000)
                                                })
                                                .bg(if is_selected {
                                                    t.surface_selected
                                                } else {
                                                    rgba(0x00000000)
                                                })
                                                .hover(|s| s.bg(t.surface_hover))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px((8.0 * z).round()))
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .pr(px((12.0 * z).round()))
                                                        .child(
                                                            svg()
                                                                .path(icon_path)
                                                                .size(px(16.0 * z))
                                                                .flex_shrink_0()
                                                                .text_color(icon_color),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .overflow_hidden()
                                                                .text_size(px(12.5 * z))
                                                                .text_color(t.text_primary)
                                                                .text_ellipsis()
                                                                .whitespace_nowrap()
                                                                .child(name),
                                                        ),
                                                )
                                                .when(show_orig_dir, |el| {
                                                    el.child(
                                                        div()
                                                            .flex()
                                                            .flex_row()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .pr(px((10.0 * z).round()))
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .overflow_hidden()
                                                                    .text_size(px(11.5 * z))
                                                                    .text_color(t.text_secondary)
                                                                    .text_ellipsis()
                                                                    .whitespace_nowrap()
                                                                    .child(orig_dir),
                                                            ),
                                                    )
                                                })
                                                .when(show_deleted, |el| {
                                                    el.child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .w(col_deleted_w)
                                                            .pr(px((8.0 * z).round()))
                                                            .overflow_hidden()
                                                            .text_size(px(11.5 * z))
                                                            .text_color(t.text_secondary)
                                                            .whitespace_nowrap()
                                                            .text_ellipsis()
                                                            .child(deleted_at),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .w(col_size_w)
                                                        .overflow_hidden()
                                                        .flex()
                                                        .justify_end()
                                                        .font_family("Cascadia Mono")
                                                        .text_size(px(11.5 * z))
                                                        .text_color(t.text_secondary)
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(size_label),
                                                ),
                                        ),
                                );
                            }
                            rows
                        }),
                    )
                    .track_scroll(scroll_handle)
                    .size_full()
                    .into_any_element()
                }),
        )
}

#[allow(clippy::too_many_arguments)]
fn header_cell(
    id: &str,
    label: &'static str,
    col: SortColumn,
    active_col: SortColumn,
    active_order: SortOrder,
    align_right: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    cx: &mut Context<ChalzFilesApp>,
) -> gpui::Stateful<gpui::Div> {
    let is_active = col == active_col;
    let arrow_icon = match active_order {
        SortOrder::Asc => "icons/chevron-up.svg",
        SortOrder::Desc => "icons/chevron-down.svg",
    };

    div()
        .id(SharedString::from(id.to_string()))
        .flex()
        .flex_row()
        .items_center()
        .when(align_right, |el| el.justify_end())
        .gap(px((5.0 * z).round()))
        .h_full()
        .pr(px((8.0 * z).round()))
        .overflow_hidden()
        .cursor_pointer()
        .hover(|s| s.text_color(t.text_primary))
        .text_size(px(11.0 * z))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if is_active {
            t.accent_primary
        } else {
            t.text_secondary
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_sort(col, cx);
        }))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(label),
        )
        .when(is_active, |el| {
            el.child(
                svg()
                    .path(arrow_icon)
                    .size(px(11.0 * z))
                    .flex_shrink_0()
                    .text_color(t.accent_primary),
            )
        })
}

fn render_loading_state(
    scanned: usize,
    z: f32,
    t: crate::ui::theme::ThemeColors,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .gap(px((10.0 * z).round()))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px((40.0 * z).round()))
                .h(px((40.0 * z).round()))
                .rounded(px(10.0))
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.border_hairline)
                .child(
                    svg()
                        .path("icons/refresh.svg")
                        .size(px(18.0 * z))
                        .text_color(t.accent_primary),
                ),
        )
        .child(
            div()
                .text_size(px(13.5 * z))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_primary)
                .child("Scanning folder..."),
        )
        .child(
            div()
                .font_family("Cascadia Mono")
                .text_size(px(11.5 * z))
                .text_color(t.text_secondary)
                .child(format!("{} items indexed", format_thousands(scanned))),
        )
}

fn render_empty_state(
    tag: &'static str,
    pane: PaneId,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .gap(px((10.0 * z).round()))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px((46.0 * z).round()))
                .h(px((46.0 * z).round()))
                .rounded(px(12.0))
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.border_hairline)
                .child(
                    svg()
                        .path("icons/folder-open.svg")
                        .size(px(22.0 * z))
                        .text_color(t.text_muted),
                ),
        )
        .child(
            div()
                .text_size(px(14.0 * z))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_primary)
                .child("This folder is empty"),
        )
        .child(
            div()
                .text_size(px(12.0 * z))
                .text_color(t.text_secondary)
                .child("Create a new folder or paste items here."),
        )
        .child(
            div()
                .id(SharedString::from(format!("empty-new-folder-{tag}")))
                .mt(px(4.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px((6.0 * z).round()))
                .px(px((12.0 * z).round()))
                .py(px((6.0 * z).round()))
                .rounded(px(8.0))
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.border_strong)
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .active(|s| s.opacity(0.86))
                .text_size(px(12.0 * z))
                .text_color(t.text_primary)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_active_pane(pane, cx);
                        this.create_new_folder(cx);
                    }),
                )
                .child(
                    svg()
                        .path("icons/folder-plus.svg")
                        .size(px(14.0 * z))
                        .text_color(t.accent_primary),
                )
                .child("New Folder"),
        )
}

fn render_no_matches_state(
    tag: &'static str,
    pane: PaneId,
    query: &str,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .gap(px((10.0 * z).round()))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px((46.0 * z).round()))
                .h(px((46.0 * z).round()))
                .rounded(px(12.0))
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.border_hairline)
                .child(
                    svg()
                        .path("icons/search-x.svg")
                        .size(px(22.0 * z))
                        .text_color(t.accent_secondary),
                ),
        )
        .child(
            div()
                .text_size(px(14.0 * z))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_primary)
                .child(format!("No items match \"{}\"", query)),
        )
        .child(
            div()
                .text_size(px(12.0 * z))
                .text_color(t.text_secondary)
                .child("Try a different filter term or clear the search."),
        )
        .child(
            div()
                .id(SharedString::from(format!("no-match-clear-{tag}")))
                .mt(px(4.0))
                .px(px((12.0 * z).round()))
                .py(px((6.0 * z).round()))
                .rounded(px(8.0))
                .bg(t.cta_bg)
                .cursor_pointer()
                .hover(|s| s.bg(t.cta_hover))
                .active(|s| s.opacity(0.86))
                .text_size(px(12.0 * z))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.cta_text)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_active_pane(pane, cx);
                        this.clear_filter(cx);
                    }),
                )
                .child("Clear Filter"),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_error_state(
    tag: &'static str,
    pane: PaneId,
    title: &str,
    message: &str,
    can_go_back: bool,
    can_go_up: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .p(px((24.0 * z).round()))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .max_w(px((420.0 * z).round()))
                .p(px((20.0 * z).round()))
                .gap(px((10.0 * z).round()))
                .rounded(px(12.0))
                .bg(t.surface_elevated)
                .border_1()
                .border_color(t.border_strong)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px((42.0 * z).round()))
                        .h(px((42.0 * z).round()))
                        .rounded(px(10.0))
                        .bg(t.danger_wash)
                        .child(
                            svg()
                                .path("icons/alert-triangle.svg")
                                .size(px(20.0 * z))
                                .text_color(t.danger),
                        ),
                )
                .child(
                    div()
                        .text_size(px(14.5 * z))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.text_primary)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.0 * z))
                        .text_color(t.text_secondary)
                        .child(message.to_string()),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((8.0 * z).round()))
                        .pt(px(6.0))
                        .when(can_go_back || can_go_up, |el| {
                            el.child(
                                div()
                                    .id(SharedString::from(format!("err-go-back-{tag}")))
                                    .px(px((12.0 * z).round()))
                                    .py(px((6.0 * z).round()))
                                    .rounded(px(8.0))
                                    .bg(t.surface_active)
                                    .border_1()
                                    .border_color(t.border_hairline)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .active(|s| s.opacity(0.86))
                                    .text_size(px(12.0 * z))
                                    .text_color(t.text_primary)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.set_active_pane(pane, cx);
                                            if can_go_back {
                                                this.go_back(cx);
                                            } else {
                                                this.go_up(cx);
                                            }
                                        }),
                                    )
                                    .child(if can_go_back { "Go Back" } else { "Go Up" }),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("err-retry-{tag}")))
                                .px(px((12.0 * z).round()))
                                .py(px((6.0 * z).round()))
                                .rounded(px(8.0))
                                .bg(t.cta_bg)
                                .cursor_pointer()
                                .hover(|s| s.bg(t.cta_hover))
                                .active(|s| s.opacity(0.86))
                                .text_size(px(12.0 * z))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.cta_text)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.set_active_pane(pane, cx);
                                        this.refresh_current(cx);
                                    }),
                                )
                                .child("Retry"),
                        ),
                ),
        )
}

pub fn render_context_menu(
    app: &mut ChalzFilesApp,
    menu: &ContextMenuState,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let icon_style = app.config.icon_style;
    let z = app.zoom_scale();
    let pane = menu.pane;
    let viewport = window.viewport_size();
    let has_clipboard = app.clipboard.is_some();
    let selected_count = app.pane(pane).selected.len();

    let target_info: Option<(PathBuf, bool, IconCategory)> = menu.target_entry.and_then(|idx| {
        let tab = app.pane(pane);
        tab.entries.get(idx as usize).map(|e| {
            (
                tab.entries_path.join(e.name.as_str()),
                e.is_dir(),
                e.category,
            )
        })
    });

    let is_single_zip = target_info.as_ref().is_some_and(|(p, is_dir, _)| {
        selected_count == 1
            && !*is_dir
            && p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    });

    let vp_w = viewport.width;
    let vp_h = viewport.height;
    let menu_w = px((244.0 * z).round());
    let strip_h = (50.0 * z).round();
    let row_h = (28.0 * z).round();
    let row_count: usize = match &target_info {
        Some((_, is_dir, category)) => {
            let mut count = 7;
            if *is_dir || *category == IconCategory::Image {
                count += 1;
            }
            if selected_count >= 2 {
                count += 1;
            }
            count += 1; // Compress to ZIP
            if is_single_zip {
                count += 2; // Extract Here + Extract to Folder
            }
            count
        }
        None => 7,
    };
    let border_h = 2.0; // container .border_1() => top 1.0 + bottom 1.0
    let strip_divider_h = 1.0; // hairline divider below strip
    let rows_pad_h = 10.0; // rows .p(px(5.0)) => top 5.0 + bottom 5.0
    let divider_h = 7.0; // menu_divider: my(3.0) + h(1.0) + my(3.0)
    let rows_gap_h = (row_count as f32) * 2.0; // (row_count + 1) children => row_count gaps of 2.0
    let safety_h = 14.0 * z;
    let menu_h = px(
        (border_h
            + strip_h
            + strip_divider_h
            + rows_pad_h
            + (row_count as f32) * row_h
            + divider_h
            + rows_gap_h
            + safety_h)
            .round(),
    );

    let margin = px(8.0);
    let edge_pad = px(10.0);
    let menu_pos = menu.position;
    let pos_x = menu_pos.x;
    let pos_y = menu_pos.y;
    let raw_y = if pos_y + menu_h <= vp_h - edge_pad {
        pos_y
    } else if pos_y - menu_h >= edge_pad {
        pos_y - menu_h
    } else {
        pos_y
    };
    let x = pos_x.min((vp_w - menu_w - margin).max(margin)).max(margin);
    let y = raw_y.min((vp_h - menu_h - margin).max(margin)).max(margin);

    let mut container = div()
        .id("context-menu")
        .absolute()
        .left(x)
        .top(y)
        .w(menu_w)
        .max_h((vp_h - px(16.0)).max(px(120.0)))
        .rounded(px(12.0))
        .overflow_hidden()
        .bg(t.surface_elevated)
        .border_1()
        .border_color(t.glass_rim)
        .shadow_lg()
        .flex()
        .flex_col()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.context_menu = None;
            cx.notify();
        }));

    if let (Some(entry_idx), Some((path, is_dir, category))) = (menu.target_entry, target_info) {
        let is_pinned = app.is_pinned(&path);
        let is_image = !is_dir && category == IconCategory::Image;
        let open_icon = category_icon_path(category);
        let open_icon_col = category_icon_color(category, icon_style, &t);
        let star_col = favorite_star_color(is_pinned, icon_style, &t);

        let path_new_tab = path.clone();
        let path_open_with = path.clone();
        let path_copy = path.clone();
        let path_wallpaper = path.clone();
        let path_pin = path.clone();
        let path_calc = path.clone();
        let path_zip = path.clone();
        let path_extract_here = path.clone();
        let path_extract_folder = path.clone();
        let path_reveal = path.clone();
        let path_show_more = path.clone();
        let path_props = path;

        let strip = div()
            .w_full()
            .h(px(strip_h))
            .flex()
            .flex_row()
            .items_center()
            .child(menu_strip_tile(
                "ctx-cut",
                "icons/scissors.svg",
                "Cut",
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.set_active_pane(pane, cx);
                    this.copy_selected(true, cx);
                }),
            ))
            .child(strip_v_divider(z, t))
            .child(menu_strip_tile(
                "ctx-copy",
                "icons/copy.svg",
                "Copy",
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.set_active_pane(pane, cx);
                    this.copy_selected(false, cx);
                }),
            ))
            .child(strip_v_divider(z, t))
            .child(menu_strip_tile(
                "ctx-rename",
                "icons/pencil.svg",
                "Rename",
                selected_count >= 1,
                false,
                z,
                t,
                cx.listener(move |this, _, window, cx| {
                    this.context_menu = None;
                    this.set_active_pane(pane, cx);
                    if selected_count >= 2 {
                        this.open_batch_rename_in_pane(pane, window, cx);
                    } else {
                        this.begin_rename_entry(entry_idx, cx);
                    }
                }),
            ))
            .child(strip_v_divider(z, t))
            .child(menu_strip_tile(
                "ctx-delete",
                "icons/trash.svg",
                "Delete",
                true,
                true,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.set_active_pane(pane, cx);
                    this.delete_selected_to_recycle_bin(cx);
                }),
            ));

        let rows = div()
            .w_full()
            .p(px(5.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(menu_row(
                "ctx-open",
                open_icon,
                open_icon_col,
                "Open",
                Some("Enter"),
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.open_entry_in_pane(pane, entry_idx, cx);
                }),
            ))
            .when(is_dir, |el| {
                el.child(menu_row(
                    "ctx-open-new-tab",
                    "icons/plus-square.svg",
                    t.text_secondary,
                    "Open in new tab",
                    None,
                    true,
                    false,
                    z,
                    t,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.open_new_tab(Some(path_new_tab.clone()), cx);
                    }),
                ))
            })
            .when(!is_dir, |el| {
                el.child(menu_row(
                    "ctx-open-with",
                    "icons/open-with.svg",
                    t.text_secondary,
                    "Open with...",
                    None,
                    true,
                    false,
                    z,
                    t,
                    cx.listener(move |this, _, _, cx| {
                        this.open_with_path(&path_open_with, cx);
                    }),
                ))
            })
            .child(menu_row(
                "ctx-copy-path",
                "icons/copy.svg",
                t.text_secondary,
                "Copy as path",
                Some("Ctrl+Shift+C"),
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    if selected_count > 1 {
                        this.set_active_pane(pane, cx);
                        let paths = this.selected_paths_in_pane(pane);
                        this.copy_paths_to_clipboard(&paths, cx);
                    } else {
                        this.copy_path_to_clipboard(&path_copy, cx);
                    }
                }),
            ))
            .when(is_image, |el| {
                el.child(menu_row(
                    "ctx-set-wallpaper",
                    "icons/image-bg.svg",
                    t.text_secondary,
                    "Set as desktop background",
                    None,
                    true,
                    false,
                    z,
                    t,
                    cx.listener(move |this, _, _, cx| {
                        this.set_wallpaper_from_path(&path_wallpaper, cx);
                    }),
                ))
            })
            .child(menu_row(
                "ctx-favorite",
                "icons/star.svg",
                star_col,
                if is_pinned {
                    "Remove from Favorites"
                } else {
                    "Add to Favorites"
                },
                None,
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.toggle_pin_path(path_pin.clone(), cx);
                }),
            ))
            .when(is_dir, |el| {
                el.child(menu_row(
                    "ctx-calc-folder-size",
                    "icons/calculator.svg",
                    t.text_secondary,
                    "Calculate Folder Size",
                    None,
                    true,
                    false,
                    z,
                    t,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.request_folder_size(path_calc.clone(), cx);
                    }),
                ))
            })
            .when(selected_count >= 2, |el| {
                el.child(menu_row(
                    "ctx-batch-rename",
                    "icons/pencil.svg",
                    t.text_secondary,
                    "Batch Rename...",
                    Some("F2"),
                    true,
                    false,
                    z,
                    t,
                    cx.listener(move |this, _, window, cx| {
                        this.context_menu = None;
                        this.set_active_pane(pane, cx);
                        this.open_batch_rename_in_pane(pane, window, cx);
                    }),
                ))
            })
            .child(menu_row(
                "ctx-compress-zip",
                "icons/cat-archive.svg",
                t.text_secondary,
                "Compress to ZIP",
                None,
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.set_active_pane(pane, cx);
                    let mut paths = this.selected_paths_in_pane(pane);
                    if paths.is_empty() {
                        paths.push(path_zip.clone());
                    }
                    this.compress_paths_to_zip(paths, cx);
                }),
            ))
            .when(is_single_zip, |el| {
                el.child(menu_row(
                    "ctx-extract-here",
                    "icons/archive-extract.svg",
                    t.text_secondary,
                    "Extract Here",
                    None,
                    true,
                    false,
                    z,
                    t,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.set_active_pane(pane, cx);
                        this.extract_zip_here(path_extract_here.clone(), cx);
                    }),
                ))
                .child(menu_row(
                    "ctx-extract-folder",
                    "icons/archive-extract.svg",
                    t.text_secondary,
                    "Extract to Folder",
                    None,
                    true,
                    false,
                    z,
                    t,
                    cx.listener(move |this, _, _, cx| {
                        this.context_menu = None;
                        this.set_active_pane(pane, cx);
                        this.extract_zip_to_subfolder(path_extract_folder.clone(), cx);
                    }),
                ))
            })
            .child(menu_row(
                "ctx-open-explorer",
                "icons/external-link.svg",
                t.text_secondary,
                "Open in File Explorer",
                None,
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.reveal_in_explorer(&path_reveal, cx);
                }),
            ))
            .child(menu_row(
                "ctx-show-more",
                "icons/more-horizontal.svg",
                t.text_secondary,
                "Show more options",
                Some("Shift+F10"),
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, window, cx| {
                    let mut paths = this.selected_paths_in_pane(pane);
                    if !paths
                        .iter()
                        .any(|p| normalize_cmp_path(p) == normalize_cmp_path(&path_show_more))
                    {
                        paths = vec![path_show_more.clone()];
                    }
                    this.open_shell_context_menu_for_pane(
                        pane,
                        ShellMenuTarget::ExplicitItems(paths),
                        Some(menu_pos),
                        window.modifiers().shift,
                        window,
                        cx,
                    );
                }),
            ))
            .child(menu_divider(t))
            .child(menu_row(
                "ctx-properties",
                "icons/wrench.svg",
                t.text_secondary,
                "Properties",
                Some("Alt+Enter"),
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    let mut paths = this.selected_paths_in_pane(pane);
                    if !paths
                        .iter()
                        .any(|p| normalize_cmp_path(p) == normalize_cmp_path(&path_props))
                    {
                        paths = vec![path_props.clone()];
                    }
                    this.show_properties_for_paths(paths, cx);
                }),
            ));

        container = container
            .child(strip)
            .child(div().h(px(1.0)).w_full().bg(t.border_hairline))
            .child(rows);
    } else {
        let current_folder = app.pane(pane).path.clone();
        let current_pinned = app.is_pinned(&current_folder);
        let star_col = favorite_star_color(current_pinned, icon_style, &t);
        let current_folder_pin = current_folder.clone();
        let current_folder_explorer = current_folder.clone();
        let current_folder_show_more = current_folder.clone();
        let current_folder_props = current_folder;

        let strip = div()
            .w_full()
            .h(px(strip_h))
            .flex()
            .flex_row()
            .items_center()
            .child(menu_strip_tile(
                "ctx-bg-new-folder",
                "icons/folder-plus.svg",
                "New Folder",
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.set_active_pane(pane, cx);
                    this.create_new_folder(cx);
                }),
            ))
            .child(strip_v_divider(z, t))
            .child(menu_strip_tile(
                "ctx-bg-paste",
                "icons/clipboard.svg",
                "Paste",
                has_clipboard,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.set_active_pane(pane, cx);
                    this.paste_into_current(cx);
                }),
            ))
            .child(strip_v_divider(z, t))
            .child(menu_strip_tile(
                "ctx-bg-refresh",
                "icons/refresh.svg",
                "Refresh",
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.set_active_pane(pane, cx);
                    this.refresh_current(cx);
                }),
            ));

        let rows = div()
            .w_full()
            .p(px(5.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(menu_row(
                "ctx-bg-new-text",
                "icons/file-plus.svg",
                t.text_secondary,
                "New Text Document",
                None,
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.create_new_text_document_in_pane(pane, cx);
                }),
            ))
            .child(menu_row(
                "ctx-bg-favorite",
                "icons/star.svg",
                star_col,
                if current_pinned {
                    "Remove from Favorites"
                } else {
                    "Add Folder to Favorites"
                },
                None,
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.toggle_pin_path(current_folder_pin.clone(), cx);
                }),
            ))
            .child(menu_row(
                "ctx-bg-calc-sizes",
                "icons/calculator.svg",
                t.text_secondary,
                "Calculate Folder Sizes",
                None,
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.request_visible_folder_sizes(pane, cx);
                }),
            ))
            .child(menu_row(
                "ctx-bg-find-dups",
                "icons/layers.svg",
                t.text_secondary,
                "Find Duplicates...",
                None,
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.context_menu = None;
                    this.set_active_pane(pane, cx);
                    this.open_duplicate_finder_in_pane(pane, cx);
                }),
            ))
            .child(menu_row(
                "ctx-bg-open-explorer",
                "icons/external-link.svg",
                t.text_secondary,
                "Open in File Explorer",
                None,
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.open_folder_in_explorer(&current_folder_explorer, cx);
                }),
            ))
            .child(menu_row(
                "ctx-bg-show-more",
                "icons/more-horizontal.svg",
                t.text_secondary,
                "Show more options",
                Some("Shift+F10"),
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, window, cx| {
                    this.open_shell_context_menu_for_pane(
                        pane,
                        ShellMenuTarget::FolderBackground(current_folder_show_more.clone()),
                        Some(menu_pos),
                        window.modifiers().shift,
                        window,
                        cx,
                    );
                }),
            ))
            .child(menu_divider(t))
            .child(menu_row(
                "ctx-bg-properties",
                "icons/wrench.svg",
                t.text_secondary,
                "Properties",
                Some("Alt+Enter"),
                true,
                false,
                z,
                t,
                cx.listener(move |this, _, _, cx| {
                    this.show_properties_for_path(&current_folder_props, cx);
                }),
            ));

        container = container
            .child(strip)
            .child(div().h(px(1.0)).w_full().bg(t.border_hairline))
            .child(rows);
    }

    container.with_animation(
        "context-menu-pop",
        Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()),
        |el, delta| el.opacity(delta).mt(px((1.0 - delta) * -6.0)),
    )
}

fn strip_v_divider(z: f32, t: crate::ui::theme::ThemeColors) -> impl IntoElement {
    div()
        .w(px(1.0))
        .h(px((26.0 * z).round()))
        .flex_shrink_0()
        .bg(t.border_hairline)
}

#[allow(clippy::too_many_arguments)]
fn menu_strip_tile(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    enabled: bool,
    danger: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let icon_col = if !enabled {
        t.text_muted
    } else if danger {
        t.danger
    } else {
        t.text_secondary
    };
    let text_col = if !enabled {
        t.text_muted
    } else if danger {
        t.danger
    } else {
        t.text_primary
    };

    let el = div()
        .id(SharedString::from(id))
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px((3.0 * z).round()))
        .child(
            svg()
                .path(icon)
                .size(px(14.5 * z))
                .flex_shrink_0()
                .text_color(icon_col),
        )
        .child(
            div()
                .text_size(px(10.5 * z))
                .text_color(text_col)
                .whitespace_nowrap()
                .child(label),
        );

    if enabled {
        el.cursor_pointer()
            .hover(move |s| {
                s.bg(if danger {
                    t.danger_wash
                } else {
                    t.surface_hover
                })
            })
            .active(|s| s.opacity(0.86))
            .on_click(on_click)
    } else {
        el.opacity(0.42)
    }
}

fn menu_divider(t: crate::ui::theme::ThemeColors) -> impl IntoElement {
    div()
        .my(px(3.0))
        .h(px(1.0))
        .w_full()
        .bg(t.border_hairline)
}

#[allow(clippy::too_many_arguments)]
fn menu_row(
    id: &'static str,
    icon: &'static str,
    icon_color: Rgba,
    label: &'static str,
    shortcut: Option<&'static str>,
    enabled: bool,
    danger: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let text_col = if !enabled {
        t.text_muted
    } else if danger {
        t.danger
    } else {
        t.text_primary
    };
    let icon_col = if !enabled {
        t.text_muted
    } else if danger {
        t.danger
    } else {
        icon_color
    };

    let el = div()
        .id(SharedString::from(id))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px((8.0 * z).round()))
        .h(px((28.0 * z).round()))
        .px(px((8.0 * z).round()))
        .rounded(px(6.0))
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
                        .path(icon)
                        .size(px(14.0 * z))
                        .flex_shrink_0()
                        .text_color(icon_col),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(12.0 * z))
                        .text_color(text_col)
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(label),
                ),
        )
        .when_some(shortcut, |el, sc| {
            el.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(10.5 * z))
                    .text_color(t.text_muted)
                    .child(sc),
            )
        });

    if enabled {
        el.cursor_pointer()
            .hover(move |s| {
                s.bg(if danger {
                    t.danger_wash
                } else {
                    t.surface_hover
                })
            })
            .on_click(on_click)
    } else {
        el.opacity(0.45)
    }
}

pub fn render_custom_shell_menu(
    app: &mut ChalzFilesApp,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let Some(menu_ref) = app.custom_shell_menu.as_ref() else {
        return div().id("shell-menu-empty").into_any_element();
    };
    let menu_pos = menu_ref.position;
    let loading = menu_ref.loading;
    let root_error = menu_ref.error.clone();
    let root_entries = menu_ref.entries.clone();
    let root_scroll_handle = menu_ref.scroll_handle.clone();
    let open_submenus = menu_ref.open_submenus.clone();

    let t = app.theme;
    let z = app.zoom_scale();
    let viewport = window.viewport_size();
    let vp_w = f32::from(viewport.width);
    let vp_h = f32::from(viewport.height);
    let margin = 8.0f32;
    let edge_pad = 10.0f32;
    let root_w = (264.0 * z).round();
    let sub_w = (256.0 * z).round();
    let row_h = (28.0 * z).round();
    let max_h = (vp_h - 24.0).max(160.0);

    let root_natural_h = compute_shell_menu_panel_height(
        &root_entries,
        loading,
        root_error.is_some(),
        !loading,
        z,
    );
    let root_h = root_natural_h.min(max_h);
    let pos_x = f32::from(menu_pos.x);
    let pos_y = f32::from(menu_pos.y);
    let raw_root_y = if pos_y + root_h <= vp_h - edge_pad {
        pos_y
    } else if pos_y - root_h >= edge_pad {
        pos_y - root_h
    } else {
        pos_y
    };
    let root_x = pos_x.min((vp_w - root_w - margin).max(margin)).max(margin);
    let root_y = raw_root_y
        .min((vp_h - root_h - margin).max(margin))
        .max(margin);

    let root_active_pos = open_submenus.first().and_then(|s| s.path.last().copied());
    let root_panel = render_shell_menu_panel(
        "custom-shell-menu-root".into(),
        "custom-shell-menu-root-rows".into(),
        0,
        root_x,
        root_y,
        root_w,
        root_h,
        loading,
        "Loading Windows options...",
        root_error,
        &root_entries,
        &root_scroll_handle,
        root_active_pos,
        !loading,
        z,
        t,
        cx,
    )
    .with_animation(
        "shell-menu-pop",
        Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()),
        |el, delta| el.opacity(delta).mt(px((1.0 - delta) * -6.0)),
    );

    let mut overlay = div()
        .id("shell-menu-overlay")
        .absolute()
        .inset_0()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_custom_shell_menu(cx);
                window.focus(&this.focus_handle);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_custom_shell_menu(cx);
                window.focus(&this.focus_handle);
                cx.notify();
            }),
        )
        .child(root_panel);

    let mut parent_x = root_x;
    let mut parent_y = root_y;
    let mut parent_w = root_w;
    let mut parent_h = root_h;
    let mut parent_entries = &root_entries;
    let mut parent_scroll = &root_scroll_handle;

    for (sub_idx, sub) in open_submenus.iter().enumerate() {
        let depth = sub_idx + 1;
        let sub_natural_h = compute_shell_menu_panel_height(
            &sub.entries,
            sub.loading,
            sub.error.is_some(),
            false,
            z,
        );
        let sub_h = sub_natural_h.min(max_h);

        let right_x = parent_x + parent_w - 4.0;
        let left_x = parent_x - sub_w + 4.0;
        let sub_x = if right_x + sub_w <= vp_w - margin {
            right_x
        } else if left_x >= margin {
            left_x
        } else {
            (vp_w - sub_w - margin).max(margin)
        };

        let row_offset = compute_anchor_row_offset(parent_entries, sub.anchor_row_idx, z);
        let scroll_y = f32::from(parent_scroll.offset().y);
        let raw_anchor_y = (parent_y + 1.0 + 5.0 + row_offset + scroll_y - 6.0)
            .clamp(parent_y, (parent_y + parent_h - row_h).max(parent_y));
        let sub_y = raw_anchor_y
            .min((vp_h - sub_h - margin).max(margin))
            .max(margin);

        let active_child_pos = open_submenus
            .get(sub_idx + 1)
            .and_then(|next| next.path.last().copied());

        let sub_panel = render_shell_menu_panel(
            SharedString::from(format!("custom-shell-submenu-{depth}")),
            SharedString::from(format!("custom-shell-submenu-rows-{depth}")),
            depth,
            sub_x,
            sub_y,
            sub_w,
            sub_h,
            sub.loading,
            "Loading...",
            sub.error.clone(),
            &sub.entries,
            &sub.scroll_handle,
            active_child_pos,
            false,
            z,
            t,
            cx,
        );
        overlay = overlay.child(sub_panel);

        parent_x = sub_x;
        parent_y = sub_y;
        parent_w = sub_w;
        parent_h = sub_h;
        parent_entries = &sub.entries;
        parent_scroll = &sub.scroll_handle;
    }

    overlay.into_any_element()
}

fn compute_shell_menu_panel_height(
    entries: &[CustomShellMenuEntry],
    loading: bool,
    has_error: bool,
    has_footer: bool,
    z: f32,
) -> f32 {
    let border_h = 2.0f32;
    let pad_h = 10.0f32;
    let row_h = (28.0 * z).round();
    let divider_h = 7.0f32;
    let gap_h = 2.0f32;
    let safety_h = 2.0f32;

    let rows_h = if loading || has_error || entries.is_empty() {
        row_h
    } else {
        let mut h = 0.0f32;
        for (ix, entry) in entries.iter().enumerate() {
            if ix > 0 {
                h += gap_h;
            }
            h += if entry.item.is_separator {
                divider_h
            } else {
                row_h
            };
        }
        h
    };
    let footer_h = if has_footer { 1.0 + pad_h + row_h } else { 0.0 };
    (border_h + pad_h + rows_h + footer_h + safety_h).round()
}

fn compute_anchor_row_offset(entries: &[CustomShellMenuEntry], anchor_idx: usize, z: f32) -> f32 {
    let row_h = (28.0 * z).round();
    let divider_h = 7.0f32;
    let gap_h = 2.0f32;
    let mut y = 0.0f32;
    for (ix, entry) in entries.iter().take(anchor_idx).enumerate() {
        if ix > 0 {
            y += gap_h;
        }
        y += if entry.item.is_separator {
            divider_h
        } else {
            row_h
        };
    }
    if anchor_idx > 0 {
        y += gap_h;
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn render_shell_menu_panel(
    panel_id: SharedString,
    scroll_id: SharedString,
    depth: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    loading: bool,
    loading_label: &'static str,
    error: Option<String>,
    entries: &[CustomShellMenuEntry],
    scroll_handle: &ScrollHandle,
    active_submenu_pos: Option<u32>,
    show_classic_footer: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    cx: &mut Context<ChalzFilesApp>,
) -> gpui::Stateful<gpui::Div> {
    let row_h = (28.0 * z).round();

    let mut rows_el = div()
        .id(scroll_id)
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .track_scroll(scroll_handle)
        .p(px(5.0))
        .flex()
        .flex_col()
        .gap(px(2.0));

    if loading {
        rows_el = rows_el.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px((8.0 * z).round()))
                .h(px(row_h))
                .px(px((8.0 * z).round()))
                .child(
                    div()
                        .w(px((16.0 * z).round()))
                        .h(px((16.0 * z).round()))
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .text_size(px(12.0 * z))
                        .text_color(t.text_muted)
                        .whitespace_nowrap()
                        .child(loading_label),
                ),
        );
    } else if let Some(err) = error {
        rows_el = rows_el.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .h(px(row_h))
                .px(px((8.0 * z).round()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(11.5 * z))
                        .text_color(t.text_muted)
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(err),
                ),
        );
    } else if entries.is_empty() {
        rows_el = rows_el.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .h(px(row_h))
                .px(px((8.0 * z).round()))
                .child(
                    div()
                        .text_size(px(11.5 * z))
                        .text_color(t.text_muted)
                        .whitespace_nowrap()
                        .child("No options available"),
                ),
        );
    } else {
        for (row_idx, entry) in entries.iter().enumerate() {
            if entry.item.is_separator {
                rows_el = rows_el.child(menu_divider(t));
            } else {
                let is_open_submenu = entry.item.has_submenu
                    && active_submenu_pos == Some(entry.item.menu_pos);
                rows_el = rows_el.child(render_shell_menu_entry_row(
                    depth,
                    row_idx,
                    entry,
                    is_open_submenu,
                    z,
                    t,
                    cx,
                ));
            }
        }
    }

    div()
        .id(panel_id)
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(12.0))
        .overflow_hidden()
        .bg(t.surface_elevated)
        .border_1()
        .border_color(t.glass_rim)
        .shadow_lg()
        .flex()
        .flex_col()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(rows_el)
        .when(show_classic_footer, |el| {
            el.child(div().h(px(1.0)).w_full().bg(t.border_hairline))
                .child(
                    div().w_full().p(px(5.0)).child(
                        div()
                            .id("shell-menu-classic-fallback")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px((8.0 * z).round()))
                            .h(px(row_h))
                            .px(px((8.0 * z).round()))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.surface_hover))
                            .active(|s| s.opacity(0.86))
                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                if *hovered {
                                    this.collapse_custom_shell_submenus_from(0, cx);
                                }
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_native_shell_menu_fallback(cx);
                            }))
                            .child(
                                div()
                                    .w(px((16.0 * z).round()))
                                    .h(px((16.0 * z).round()))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/external-link.svg")
                                            .size(px(13.5 * z))
                                            .text_color(t.text_muted),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(11.5 * z))
                                    .text_color(t.text_muted)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child("Classic Windows menu..."),
                            ),
                    ),
                )
        })
}

fn render_shell_menu_entry_row(
    depth: usize,
    row_idx: usize,
    entry: &CustomShellMenuEntry,
    is_open_submenu: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let item = &entry.item;
    let disabled = item.disabled;
    let has_submenu = item.has_submenu;
    let is_default = item.is_default;
    let cmd_id = item.cmd_id;
    let menu_pos = item.menu_pos;
    let label = item.label.clone();
    let shortcut = item.shortcut.clone();
    let icon_size = px((16.0 * z).round());

    let text_col = if disabled {
        t.text_muted
    } else {
        t.text_primary
    };

    let icon_slot = if let Some(img_arc) = entry.icon_image.clone() {
        div()
            .w(icon_size)
            .h(icon_size)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(img_arc)
                    .size(icon_size)
                    .object_fit(ObjectFit::Contain),
            )
    } else {
        div().w(icon_size).h(icon_size).flex_shrink_0()
    };

    let mut row = div()
        .id(SharedString::from(format!("shell-menu-row-{depth}-{row_idx}")))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px((8.0 * z).round()))
        .h(px((28.0 * z).round()))
        .px(px((8.0 * z).round()))
        .rounded(px(6.0))
        .when(is_open_submenu, |el| el.bg(t.surface_hover))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px((8.0 * z).round()))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(icon_slot)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_size(px(12.0 * z))
                        .when(is_default, |el| el.font_weight(gpui::FontWeight::SEMIBOLD))
                        .text_color(text_col)
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(label),
                ),
        )
        .when(has_submenu, |el| {
            el.child(
                svg()
                    .path("icons/chevron-right.svg")
                    .size(px(12.0 * z))
                    .flex_shrink_0()
                    .text_color(t.text_muted),
            )
        })
        .when(!has_submenu, |el| {
            el.when_some(shortcut, |el, sc| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(10.5 * z))
                        .text_color(t.text_muted)
                        .child(sc),
                )
            })
        })
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if !*hovered {
                return;
            }
            if has_submenu && !disabled {
                this.open_custom_shell_submenu(depth, row_idx, menu_pos, cx);
            } else {
                this.collapse_custom_shell_submenus_from(depth, cx);
            }
        }));

    if disabled {
        row = row.opacity(0.45);
    } else if has_submenu {
        row = row
            .cursor_pointer()
            .hover(move |s| s.bg(t.surface_hover))
            .active(|s| s.opacity(0.86))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_custom_shell_submenu(depth, row_idx, menu_pos, cx);
            }));
    } else if cmd_id > 0 {
        row = row
            .cursor_pointer()
            .hover(move |s| s.bg(t.surface_hover))
            .active(|s| s.opacity(0.86))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.invoke_custom_shell_menu_item(cmd_id, cx);
            }));
    }

    row
}
