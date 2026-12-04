use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use oxidir::fs::{SortColumn, SortOrder};
use gpui::{
    Animation, AnimationExt as _, Context, IntoElement, MouseButton, SharedString, Window, div,
    ease_out_quint, prelude::*, px, rgba, svg,
};

use crate::config::ViewMode;
use crate::ui::ChalzFilesApp;
use crate::ui::titlebar::format_thousands;

pub fn render_toolbar(
    app: &mut ChalzFilesApp,
    _window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let z = app.zoom_scale();
    let view_mode = app.config.view_mode;
    let tab = app.tab();
    let is_recycle_bin = tab.is_recycle_bin;
    let can_back = tab.can_go_back();
    let can_forward = tab.can_go_forward();
    let can_up = !is_recycle_bin && tab.can_go_up();
    let has_selection = !is_recycle_bin && !tab.selected.is_empty();
    let single_selection = !is_recycle_bin && tab.selected.len() == 1;
    let has_clipboard = !is_recycle_bin && app.clipboard.is_some();
    let preview_open = app.config.preview_open;
    let split_open = app.config.split_open;
    let has_filter = !tab.filter_query.is_empty();
    let filtered_count = if is_recycle_bin {
        tab.visible_recycle_indices().len()
    } else {
        tab.filtered_indices.len()
    };
    let current_path = tab.path.clone();
    let path_editing = !is_recycle_bin && app.path_editing;

    let glass_rim_pill = t.glass_rim;
    let glass_pill_shadow = t.pill_shadow();
    let pill_h = px((32.0 * z).round());

    div()
        .id("toolbar")
        .flex()
        .flex_row()
        .items_center()
        .gap(px((6.0 * z).round()))
        .w_full()
        .h(px((46.0 * z).round()))
        .px(px((10.0 * z).round()))
        .bg(rgba(0x00000000))
        // Back / Forward / Up / Refresh
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px((2.0 * z).round()))
                .h(pill_h)
                .px(px((3.0 * z).round()))
                .rounded(px(10.0))
                .bg(t.glass_capsule_bg())
                .border_1()
                .border_color(glass_rim_pill)
                .shadow(glass_pill_shadow.clone())
                .child(nav_btn("nav-back", "icons/chevron-left.svg", can_back, z, t, cx.listener(|this, _, _, cx| {
                    this.go_back(cx);
                })))
                .child(nav_btn("nav-fwd", "icons/chevron-right.svg", can_forward, z, t, cx.listener(|this, _, _, cx| {
                    this.go_forward(cx);
                })))
                .child(nav_btn("nav-up", "icons/arrow-up.svg", can_up, z, t, cx.listener(|this, _, _, cx| {
                    this.go_up(cx);
                })))
                .child(nav_btn("nav-refresh", "icons/refresh.svg", true, z, t, cx.listener(|this, _, _, cx| {
                    this.refresh_current(cx);
                }))),
        )
        // Breadcrumbs or Ctrl+L inline path edit
        .child(render_breadcrumb_bar(app, is_recycle_bin, &current_path, path_editing, z, cx))
        // Action strip
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px((2.0 * z).round()))
                .h(pill_h)
                .px(px((4.0 * z).round()))
                .rounded(px(10.0))
                .bg(t.glass_capsule_bg())
                .border_1()
                .border_color(glass_rim_pill)
                .shadow(glass_pill_shadow.clone())
                .child(cmd_icon_btn(
                    "cmd-new-folder",
                    "icons/folder-plus.svg",
                    Some("New Folder"),
                    !is_recycle_bin,
                    false,
                    z,
                    t,
                    cx.listener(|this, _, _, cx| {
                        this.create_new_folder(cx);
                    }),
                ))
                .child(cmd_icon_btn(
                    "cmd-copy",
                    "icons/copy.svg",
                    None,
                    has_selection,
                    false,
                    z,
                    t,
                    cx.listener(|this, _, _, cx| {
                        this.copy_selected(false, cx);
                    }),
                ))
                .child(cmd_icon_btn(
                    "cmd-cut",
                    "icons/scissors.svg",
                    None,
                    has_selection,
                    false,
                    z,
                    t,
                    cx.listener(|this, _, _, cx| {
                        this.copy_selected(true, cx);
                    }),
                ))
                .child(cmd_icon_btn(
                    "cmd-paste",
                    "icons/clipboard.svg",
                    None,
                    has_clipboard,
                    false,
                    z,
                    t,
                    cx.listener(|this, _, _, cx| {
                        this.paste_into_current(cx);
                    }),
                ))
                .child(cmd_icon_btn(
                    "cmd-rename",
                    "icons/pencil.svg",
                    None,
                    single_selection,
                    false,
                    z,
                    t,
                    cx.listener(|this, _, _, cx| {
                        if let Some((idx, _)) = this.single_selected_entry() {
                            this.begin_rename_entry(idx, cx);
                        }
                    }),
                ))
                .child(cmd_icon_btn(
                    "cmd-delete",
                    "icons/trash.svg",
                    None,
                    has_selection,
                    true,
                    z,
                    t,
                    cx.listener(|this, _, _, cx| {
                        this.delete_selected_to_recycle_bin(cx);
                    }),
                )),
        )
        // Instant filter input
        .child(
            div()
                .id("filter-box")
                .flex()
                .flex_row()
                .items_center()
                .gap(px((6.0 * z).round()))
                .w(px((152.0 * z).round()))
                .h(pill_h)
                .px(px((8.0 * z).round()))
                .rounded(px(10.0))
                .bg(t.glass_capsule_bg())
                .shadow(glass_pill_shadow.clone())
                .border_1()
                .border_color(if has_filter {
                    t.accent_secondary
                } else {
                    glass_rim_pill
                })
                .child(
                    svg()
                        .path("icons/search.svg")
                        .size(px(13.0 * z))
                        .text_color(if has_filter {
                            t.accent_primary
                        } else {
                            t.text_muted
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(app.filter_input.clone()),
                )
                .when(has_filter, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(t.accent_wash)
                            .text_size(px(10.5 * z))
                            .text_color(t.accent_primary)
                            .child(format_thousands(filtered_count)),
                    )
                    .child(
                        div()
                            .id("filter-clear")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px((16.0 * z).round()))
                            .h(px((16.0 * z).round()))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_filter(cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/close.svg")
                                    .size(px(10.0 * z))
                                    .text_color(t.text_secondary),
                            ),
                    )
                }),
        )
        // Sort button
        .child(
            div()
                .id("btn-sort-popover")
                .flex()
                .flex_row()
                .items_center()
                .gap(px((5.0 * z).round()))
                .h(pill_h)
                .px(px((9.0 * z).round()))
                .rounded(px(10.0))
                .border_1()
                .border_color(if app.sort_menu_open && !is_recycle_bin {
                    t.border_strong
                } else {
                    glass_rim_pill
                })
                .bg(if app.sort_menu_open && !is_recycle_bin {
                    t.glass_active_pill_bg()
                } else {
                    t.glass_capsule_bg()
                })
                .shadow(glass_pill_shadow.clone())
                .when(is_recycle_bin, |el| el.opacity(0.4))
                .when(!is_recycle_bin, |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if this.sort_dismissed_at_pos == Some(ev.position) {
                                    this.sort_dismissed_at_pos = None;
                                } else {
                                    this.sort_dismissed_at_pos = None;
                                    this.sort_menu_open = !this.sort_menu_open;
                                    this.context_menu = None;
                                    this.close_custom_shell_menu(cx);
                                }
                                cx.notify();
                            }),
                        )
                })
                .child(
                    svg()
                        .path("icons/sort.svg")
                        .size(px(13.0 * z))
                        .text_color(t.text_secondary),
                )
                .child(
                    div()
                        .text_size(px(12.0 * z))
                        .text_color(t.text_secondary)
                        .child("Sort"),
                )
                .child(
                    svg()
                        .path("icons/chevron-down.svg")
                        .size(px(11.0 * z))
                        .text_color(t.text_muted),
                ),
        )
        // List / Grid view toggle
        .child(
            div()
                .id("view-mode-capsule")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .h(pill_h)
                .px(px(3.0))
                .rounded(px(10.0))
                .bg(t.glass_capsule_bg())
                .border_1()
                .border_color(glass_rim_pill)
                .shadow(glass_pill_shadow.clone())
                .when(is_recycle_bin, |el| el.opacity(0.4))
                .child(view_mode_btn(
                    "btn-view-list",
                    "icons/list.svg",
                    view_mode == ViewMode::List,
                    !is_recycle_bin,
                    z,
                    t,
                    cx.listener(|this, _, window, cx| {
                        this.toggle_view_mode(ViewMode::List, window, cx);
                    }),
                ))
                .child(view_mode_btn(
                    "btn-view-grid",
                    "icons/layout-grid.svg",
                    view_mode == ViewMode::Grid,
                    !is_recycle_bin,
                    z,
                    t,
                    cx.listener(|this, _, window, cx| {
                        this.toggle_view_mode(ViewMode::Grid, window, cx);
                    }),
                )),
        )
        // Command Palette button (Ctrl+K)
        .child({
            let palette_open = app.command_palette.is_some();
            div()
                .id("btn-command-palette")
                .flex()
                .items_center()
                .justify_center()
                .w(pill_h)
                .h(pill_h)
                .rounded(px(10.0))
                .cursor_pointer()
                .border_1()
                .border_color(if palette_open {
                    t.accent_secondary
                } else {
                    glass_rim_pill
                })
                .bg(if palette_open {
                    t.glass_active_pill_bg()
                } else {
                    t.glass_capsule_bg()
                })
                .shadow(glass_pill_shadow.clone())
                .hover(|s| s.bg(t.surface_hover))
                .active(|s| s.opacity(0.86))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_command_palette(window, cx);
                }))
                .child(
                    svg()
                        .path("icons/terminal.svg")
                        .size(px(14.5 * z))
                        .text_color(if palette_open {
                            t.accent_primary
                        } else {
                            t.text_secondary
                        }),
                )
        })
        // Split view toggle (F3)
        .child(
            div()
                .id("btn-split-toggle")
                .flex()
                .items_center()
                .justify_center()
                .w(pill_h)
                .h(pill_h)
                .rounded(px(10.0))
                .cursor_pointer()
                .border_1()
                .border_color(if split_open {
                    t.accent_secondary
                } else {
                    glass_rim_pill
                })
                .bg(if split_open {
                    t.glass_active_pill_bg()
                } else {
                    t.glass_capsule_bg()
                })
                .shadow(glass_pill_shadow.clone())
                .hover(|s| s.bg(t.surface_hover))
                .active(|s| s.opacity(0.86))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_split_view(cx);
                }))
                .child(
                    svg()
                        .path("icons/columns.svg")
                        .size(px(15.0 * z))
                        .text_color(if split_open {
                            t.accent_primary
                        } else {
                            t.text_secondary
                        }),
                ),
        )
        // Preview toggle
        .child(
            div()
                .id("btn-preview-toggle")
                .flex()
                .items_center()
                .justify_center()
                .w(pill_h)
                .h(pill_h)
                .rounded(px(10.0))
                .cursor_pointer()
                .border_1()
                .border_color(if preview_open {
                    t.accent_secondary
                } else {
                    glass_rim_pill
                })
                .bg(if preview_open {
                    t.glass_active_pill_bg()
                } else {
                    t.glass_capsule_bg()
                })
                .shadow(glass_pill_shadow)
                .hover(|s| s.bg(t.surface_hover))
                .active(|s| s.opacity(0.86))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_preview_pane(cx);
                }))
                .child(
                    svg()
                        .path("icons/panel-right.svg")
                        .size(px(15.0 * z))
                        .text_color(if preview_open {
                            t.accent_primary
                        } else {
                            t.text_secondary
                        }),
                ),
        )
}

fn render_breadcrumb_bar(
    app: &mut ChalzFilesApp,
    is_recycle_bin: bool,
    path: &Path,
    editing: bool,
    z: f32,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let glass_rim_pill = t.glass_rim;
    let pill_h = px((32.0 * z).round());

    if is_recycle_bin {
        return div()
            .id("breadcrumb-recycle-bin")
            .flex()
            .flex_row()
            .items_center()
            .flex_1()
            .min_w(px(120.0))
            .h(pill_h)
            .px(px((12.0 * z).round()))
            .gap(px((8.0 * z).round()))
            .overflow_hidden()
            .rounded(px(10.0))
            .bg(t.glass_capsule_bg())
            .border_1()
            .border_color(glass_rim_pill)
            .child(
                svg()
                    .path("icons/recycle-bin.svg")
                    .size(px(14.0 * z))
                    .flex_shrink_0()
                    .text_color(t.accent_primary),
            )
            .child(
                div()
                    .text_size(px(12.5 * z))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(t.text_primary)
                    .child("Recycle Bin"),
            )
            .into_any_element();
    }

    if editing {
        return div()
            .id("path-edit-wrap")
            .flex()
            .flex_row()
            .items_center()
            .flex_1()
            .min_w(px(120.0))
            .h(pill_h)
            .px(px((10.0 * z).round()))
            .rounded(px(10.0))
            .bg(t.inset_bg)
            .border_1()
            .border_color(t.accent_secondary)
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.path_editing = false;
                window.focus(&this.focus_handle);
                cx.notify();
            }))
            .child(app.path_input.clone())
            .into_any_element();
    }

    let crumbs = build_breadcrumbs(path);
    div()
        .id("breadcrumb-bar")
        .flex()
        .flex_row()
        .items_center()
        .flex_1()
        .min_w(px(120.0))
        .h(pill_h)
        .px(px((8.0 * z).round()))
        .gap(px(2.0))
        .overflow_hidden()
        .rounded(px(10.0))
        .bg(t.glass_capsule_bg())
        .border_1()
        .border_color(glass_rim_pill)
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.begin_path_edit(window, cx);
            }),
        )
        .children(crumbs.into_iter().enumerate().map(|(ix, (label, target))| {
            let is_first = ix == 0;
            div()
                .flex()
                .flex_row()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .gap(px(2.0))
                .when(!is_first, |el| {
                    el.child(
                        svg()
                            .path("icons/chevron-right.svg")
                            .size(px(11.0 * z))
                            .flex_shrink_0()
                            .text_color(t.text_muted),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("crumb-{ix}")))
                        .min_w_0()
                        .overflow_hidden()
                        .px(px((6.0 * z).round()))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .text_size(px(12.0 * z))
                        .text_color(t.text_primary)
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.navigate_to(target.clone(), true, cx);
                            }),
                        )
                        .child(label),
                )
        }))
        .into_any_element()
}

pub fn render_sort_popover(
    app: &mut ChalzFilesApp,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let z = app.zoom_scale();
    let active_col = app.sort_col();
    let active_order = app.sort_order();
    let show_hidden = app.config.show_hidden;

    let columns = [
        (SortColumn::Name, "Name"),
        (SortColumn::Modified, "Date Modified"),
        (SortColumn::Type, "Type"),
        (SortColumn::Size, "Size"),
    ];

    div()
        .id("sort-popover")
        .absolute()
        .top(px((86.0 * z).round()))
        .right(px((46.0 * z).round()))
        .w(px((196.0 * z).round()))
        .p(px(6.0))
        .rounded(px(12.0))
        .bg(t.surface_elevated)
        .border_1()
        .border_color(t.glass_rim)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down_out(cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
            this.sort_menu_open = false;
            if ev.button == MouseButton::Left {
                this.sort_dismissed_at_pos = Some(ev.position);
                cx.spawn(async move |this, cx| {
                    let _ = this.update(cx, |app, _| {
                        app.sort_dismissed_at_pos = None;
                    });
                })
                .detach();
            } else {
                this.sort_dismissed_at_pos = None;
            }
            cx.notify();
        }))
        .child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .text_size(px(10.5 * z))
                .text_color(t.text_muted)
                .child("SORT BY"),
        )
        .children(columns.into_iter().map(|(col, label)| {
            let is_active = col == active_col;
            let dir_icon = match active_order {
                SortOrder::Asc => "icons/chevron-up.svg",
                SortOrder::Desc => "icons/chevron-down.svg",
            };
            div()
                .id(SharedString::from(format!("sort-opt-{label}")))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px((28.0 * z).round()))
                .px(px(8.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(if is_active {
                    t.surface_selected
                } else {
                    rgba(0x00000000)
                })
                .hover(|s| s.bg(t.surface_hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_sort(col, cx);
                }))
                .child(
                    div()
                        .text_size(px(12.0 * z))
                        .text_color(if is_active {
                            t.accent_primary
                        } else {
                            t.text_primary
                        })
                        .child(label),
                )
                .when(is_active, |el| {
                    el.child(
                        svg()
                            .path(dir_icon)
                            .size(px(12.0 * z))
                            .text_color(t.accent_primary),
                    )
                })
        }))
        .child(
            div()
                .my(px(4.0))
                .h(px(1.0))
                .w_full()
                .bg(t.border_hairline),
        )
        .child(
            div()
                .id("sort-opt-hidden")
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px((28.0 * z).round()))
                .px(px(8.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_show_hidden(cx);
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            svg()
                                .path("icons/eye.svg")
                                .size(px(13.0 * z))
                                .text_color(t.text_secondary),
                        )
                        .child(
                            div()
                                .text_size(px(12.0 * z))
                                .text_color(t.text_primary)
                                .child("Show hidden files"),
                        ),
                )
                .when(show_hidden, |el| {
                    el.child(
                        svg()
                            .path("icons/check.svg")
                            .size(px(13.0 * z))
                            .text_color(t.accent_primary),
                    )
                }),
        )
        .with_animation(
            "sort-popover-pop",
            Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(delta).mt(px((1.0 - delta) * -6.0)),
        )
}

fn nav_btn(
    id: &'static str,
    icon: &'static str,
    enabled: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let el = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px((26.0 * z).round()))
        .h(px((26.0 * z).round()))
        .rounded(px(7.0))
        .child(
            svg()
                .path(icon)
                .size(px(14.0 * z))
                .text_color(if enabled {
                    t.text_primary
                } else {
                    t.text_muted
                }),
        );
    if enabled {
        el.cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .active(|s| s.opacity(0.86))
            .on_click(on_click)
    } else {
        el.opacity(0.52)
    }
}

fn view_mode_btn(
    id: &'static str,
    icon: &'static str,
    active: bool,
    enabled: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let el = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px((26.0 * z).round()))
        .h(px((26.0 * z).round()))
        .rounded(px(7.0))
        .bg(if active {
            t.glass_active_pill_bg()
        } else {
            rgba(0x00000000).into()
        })
        .child(
            svg()
                .path(icon)
                .size(px(13.5 * z))
                .text_color(if active {
                    t.accent_primary
                } else {
                    t.text_secondary
                }),
        );
    if enabled {
        el.cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .active(|s| s.opacity(0.86))
            .on_click(on_click)
    } else {
        el
    }
}

fn cmd_icon_btn(
    id: &'static str,
    icon: &'static str,
    label: Option<&'static str>,
    enabled: bool,
    danger_hover: bool,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let el = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px((5.0 * z).round()))
        .h(px((26.0 * z).round()))
        .px(if label.is_some() {
            px((8.0 * z).round())
        } else {
            px((7.0 * z).round())
        })
        .rounded(px(7.0))
        .child(
            svg()
                .path(icon)
                .size(px(14.0 * z))
                .text_color(if enabled {
                    t.text_secondary
                } else {
                    t.text_muted
                }),
        )
        .when_some(label, |el, text| {
            el.child(
                div()
                    .text_size(px(12.0 * z))
                    .text_color(if enabled {
                        t.text_primary
                    } else {
                        t.text_muted
                    })
                    .whitespace_nowrap()
                    .child(text),
            )
        });

    if enabled {
        el.cursor_pointer()
            .hover(move |s| {
                s.bg(if danger_hover {
                    t.danger_wash
                } else {
                    t.surface_hover
                })
            })
            .active(|s| s.opacity(0.86))
            .on_click(on_click)
    } else {
        el.opacity(0.52)
    }
}

fn build_breadcrumbs(path: &Path) -> Vec<(String, PathBuf)> {
    let raw = path.to_string_lossy();
    let cleaned = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let clean_path = Path::new(cleaned);
    let mut out = Vec::new();
    let mut acc = PathBuf::new();

    for comp in clean_path.components() {
        match comp {
            Component::Prefix(p) => {
                acc.push(p.as_os_str());
            }
            Component::RootDir => {
                acc.push(Component::RootDir.as_os_str());
                let label = acc
                    .to_string_lossy()
                    .trim_end_matches('\\')
                    .to_string();
                let display = if label.is_empty() {
                    r"\".to_string()
                } else {
                    label
                };
                out.push((display, acc.clone()));
            }
            Component::Normal(part) => {
                acc.push(part);
                out.push((part.to_string_lossy().into_owned(), acc.clone()));
            }
            _ => {}
        }
    }

    if out.is_empty() {
        out.push((cleaned.to_string(), path.to_path_buf()));
    }
    out
}
