use std::path::PathBuf;
use std::time::Duration;

use oxidir::fs::{IconCategory, extension_info, extension_of, format_size, intern_extension};
use gpui::{
    Animation, AnimationExt as _, Context, IntoElement, MouseButton, SharedString, div,
    ease_out_quint, prelude::*, px, relative, rgba, svg,
};

use crate::config::IconStyle;
use crate::ui::icons::{
    category_icon_color, category_icon_path, known_folder_icon_path, sidebar_icon_color,
};
use crate::ui::{ChalzFilesApp, DraggedFiles, normalize_cmp_path};

pub fn render_sidebar(
    app: &mut ChalzFilesApp,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let icon_style = app.config.icon_style;
    let z = app.zoom_scale();
    let settings_open = app.settings_open;
    let active_norm = normalize_cmp_path(&app.tab().path);
    let in_recycle_bin = app.tab().is_recycle_bin;
    let is_recycle_active = !settings_open && in_recycle_bin;

    let home_target: PathBuf = app
        .sidebar_roots
        .home_dir
        .clone()
        .unwrap_or_else(|| app.config.resolve_start_path());
    let home_active = !settings_open
        && !in_recycle_bin
        && normalize_cmp_path(&home_target) == active_norm;

    let pinned = app.sidebar_roots.pinned.clone();
    let custom_pinned = app.config.pinned_items.clone();
    let user_profile = app.sidebar_roots.user_profile.clone();
    let onedrive = app.sidebar_roots.onedrive.clone();
    let drives = app.sidebar_roots.drives.clone();
    let portable_devices = app.sidebar_roots.portable_devices.clone();

    let sidebar_w = app.sidebar_width_px();

    let quick_rows: Vec<Vec<_>> = pinned.chunks(3).map(|c| c.to_vec()).collect();

    div()
        .id("sidebar")
        .flex_shrink_0()
        .flex()
        .flex_col()
        .w(px(sidebar_w))
        .h_full()
        .rounded(px(18.0))
        .overflow_hidden()
        .bg(t.glass_panel_bg())
        .border_1()
        .border_color(t.glass_rim)
        .shadow(t.glass_shadow())
        .child(
            div()
                .id("sidebar-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px((8.0 * z).round()))
                .py(px((10.0 * z).round()))
                .flex()
                .flex_col()
                .gap(px((3.0 * z).round()))
                // 1. Home full-width pill
                .child({
                    let home_nav = home_target.clone();
                    let home_drop = home_target.clone();
                    let home_drop_ext = home_target;
                    let home_icon_col = sidebar_icon_color("home", icon_style, home_active, &t);
                    div()
                        .id("side-home")
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((9.0 * z).round()))
                        .w_full()
                        .h(px((30.0 * z).round()))
                        .px(px((9.0 * z).round()))
                        .rounded(px(10.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .border_1()
                        .border_color(if home_active {
                            t.border_strong
                        } else {
                            rgba(0x00000000)
                        })
                        .when(home_active, |el| el.bg(t.glass_active_pill_bg()))
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .drag_over::<DraggedFiles>(move |style, _, _, _| {
                            style
                                .border_color(t.accent_secondary)
                                .bg(t.accent_wash)
                        })
                        .on_drop::<DraggedFiles>(cx.listener(move |this, dragged, window, cx| {
                            this.handle_drop_to_folder(dragged, home_drop.clone(), window, cx);
                        }))
                        .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
                            style
                                .border_color(t.accent_secondary)
                                .bg(t.accent_wash)
                        })
                        .on_drop::<gpui::ExternalPaths>(cx.listener(
                            move |this, ext: &gpui::ExternalPaths, window, cx| {
                                this.handle_drop_paths_to_folder(
                                    ext.paths(),
                                    home_drop_ext.clone(),
                                    window,
                                    cx,
                                );
                            },
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate_to(home_nav.clone(), true, cx);
                        }))
                        .child(
                            svg()
                                .path("icons/home.svg")
                                .size(px(14.5 * z))
                                .flex_shrink_0()
                                .text_color(home_icon_col),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(px(12.5 * z))
                                .font_weight(if home_active {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .text_color(if home_active {
                                    t.text_primary
                                } else {
                                    t.text_secondary
                                })
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child("Home"),
                        )
                })
                // 2. 3x2 Quick Access Tile Grid
                .when(!quick_rows.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px((5.0 * z).round()))
                            .py(px((4.0 * z).round()))
                            .children(quick_rows.into_iter().map(|row_kfs| {
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px((5.0 * z).round()))
                                    .w_full()
                                    .children(row_kfs.into_iter().map(|kf| {
                                        let is_active = !settings_open
                                            && !in_recycle_bin
                                            && normalize_cmp_path(&kf.path) == active_norm;
                                        let nav_target = kf.path.clone();
                                        let drop_target = kf.path.clone();
                                        let drop_target_ext = kf.path.clone();
                                        let icon = known_folder_icon_path(kf.id);
                                        let icon_col =
                                            sidebar_icon_color(kf.id, icon_style, is_active, &t);

                                        div()
                                            .id(SharedString::from(format!("qa-tile-{}", kf.id)))
                                            .flex_1()
                                            .min_w_0()
                                            .h(px((52.0 * z).round()))
                                            .px(px((3.0 * z).round()))
                                            .rounded(px(10.0))
                                            .overflow_hidden()
                                            .cursor_pointer()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .justify_center()
                                            .gap(px((4.0 * z).round()))
                                            .border_1()
                                            .border_color(if is_active {
                                                t.border_strong
                                            } else {
                                                t.glass_rim_soft
                                            })
                                            .when(is_active, |el| el.bg(t.glass_active_pill_bg()))
                                            .when(!is_active, |el| el.bg(t.tile_bg))
                                            .hover(|s| s.bg(t.surface_hover))
                                            .active(|s| s.opacity(0.86))
                                            .drag_over::<DraggedFiles>(move |style, _, _, _| {
                                                style
                                                    .border_color(t.accent_secondary)
                                                    .bg(t.accent_wash)
                                            })
                                            .on_drop::<DraggedFiles>(cx.listener(
                                                move |this, dragged, window, cx| {
                                                    this.handle_drop_to_folder(
                                                        dragged,
                                                        drop_target.clone(),
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .drag_over::<gpui::ExternalPaths>(
                                                move |style, _, _, _| {
                                                    style
                                                        .border_color(t.accent_secondary)
                                                        .bg(t.accent_wash)
                                                },
                                            )
                                            .on_drop::<gpui::ExternalPaths>(cx.listener(
                                                move |this, ext: &gpui::ExternalPaths, window, cx| {
                                                    this.handle_drop_paths_to_folder(
                                                        ext.paths(),
                                                        drop_target_ext.clone(),
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.navigate_to(nav_target.clone(), true, cx);
                                            }))
                                            .child(
                                                svg()
                                                    .path(icon)
                                                    .size(px((18.0 * z).round()))
                                                    .flex_shrink_0()
                                                    .text_color(icon_col),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .flex()
                                                    .flex_row()
                                                    .justify_center()
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .max_w_full()
                                                            .overflow_hidden()
                                                            .text_size(px(10.5 * z))
                                                            .text_color(if is_active {
                                                                t.text_primary
                                                            } else {
                                                                t.text_secondary
                                                            })
                                                            .text_ellipsis()
                                                            .whitespace_nowrap()
                                                            .child(kf.name.to_string()),
                                                    ),
                                            )
                                    }))
                            })),
                    )
                })
                // 3. Favorites section
                .child(div().flex_shrink_0().pt(px((6.0 * z).round())).child(section_header("Favorites", z, t)))
                .children(custom_pinned.into_iter().enumerate().map(|(ix, path)| {
                    let is_dir = path.is_dir();
                    let is_active = is_dir
                        && !settings_open
                        && !in_recycle_bin
                        && normalize_cmp_path(&path) == active_norm;
                    let label = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| {
                            path.to_string_lossy().trim_end_matches('\\').to_string()
                        });
                    let category = if is_dir {
                        IconCategory::Folder
                    } else {
                        extension_of(&label)
                            .map(|ext| extension_info(intern_extension(ext)).category)
                            .unwrap_or(IconCategory::Default)
                    };
                    let icon = category_icon_path(category);
                    let icon_color = category_icon_color(category, icon_style, &t);
                    let target = path.clone();
                    let drop_target = path.clone();
                    let drop_target_ext = path.clone();
                    let unpin_target = path.clone();
                    let unpin_right = path;

                    div()
                        .id(SharedString::from(format!("custom-pin-{ix}")))
                        .group("custom-pin-row")
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((9.0 * z).round()))
                        .h(px((28.0 * z).round()))
                        .pl(px((9.0 * z).round()))
                        .pr(px((6.0 * z).round()))
                        .rounded(px(999.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .border_1()
                        .border_color(if is_active {
                            t.border_strong
                        } else {
                            rgba(0x00000000)
                        })
                        .when(is_active, |el| el.bg(t.glass_active_pill_bg()))
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .when(is_dir, |el| {
                            el.drag_over::<DraggedFiles>(move |style, _, _, _| {
                                style
                                    .border_color(t.accent_secondary)
                                    .bg(t.accent_wash)
                            })
                            .on_drop::<DraggedFiles>(cx.listener(
                                move |this, dragged, window, cx| {
                                    this.handle_drop_to_folder(
                                        dragged,
                                        drop_target.clone(),
                                        window,
                                        cx,
                                    );
                                },
                            ))
                            .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
                                style
                                    .border_color(t.accent_secondary)
                                    .bg(t.accent_wash)
                            })
                            .on_drop::<gpui::ExternalPaths>(cx.listener(
                                move |this, ext: &gpui::ExternalPaths, window, cx| {
                                    this.handle_drop_paths_to_folder(
                                        ext.paths(),
                                        drop_target_ext.clone(),
                                        window,
                                        cx,
                                    );
                                },
                            ))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_pinned_item(target.clone(), cx);
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_pin_path(unpin_right.clone(), cx);
                            }),
                        )
                        .child(
                            svg()
                                .path(icon)
                                .size(px(14.0 * z))
                                .flex_shrink_0()
                                .text_color(icon_color),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(px(12.0 * z))
                                .text_color(if is_active {
                                    t.text_primary
                                } else {
                                    t.text_secondary
                                })
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(label),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("custom-unpin-{ix}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px((18.0 * z).round()))
                                .h(px((18.0 * z).round()))
                                .flex_shrink_0()
                                .rounded(px(999.0))
                                .cursor_pointer()
                                .opacity(0.0)
                                .group_hover("custom-pin-row", |s| s.opacity(0.85))
                                .hover(|s| s.opacity(1.0).bg(t.surface_active))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.toggle_pin_path(unpin_target.clone(), cx);
                                    }),
                                )
                                .on_click(|_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .child(
                                    svg()
                                        .path("icons/close.svg")
                                        .size(px(9.0 * z))
                                        .text_color(t.text_secondary),
                                ),
                        )
                }))
                .child(
                    div()
                        .id("pin-recycle-bin")
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((9.0 * z).round()))
                        .h(px((28.0 * z).round()))
                        .px(px((9.0 * z).round()))
                        .rounded(px(999.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .border_1()
                        .border_color(if is_recycle_active {
                            t.border_strong
                        } else {
                            rgba(0x00000000)
                        })
                        .when(is_recycle_active, |el| el.bg(t.glass_active_pill_bg()))
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .drag_over::<DraggedFiles>(move |style, _, _, _| {
                            style.border_color(t.danger).bg(t.danger_wash)
                        })
                        .on_drop::<DraggedFiles>(cx.listener(|this, dragged, _, cx| {
                            this.handle_drop_to_recycle_bin(dragged, cx);
                        }))
                        .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
                            style.border_color(t.danger).bg(t.danger_wash)
                        })
                        .on_drop::<gpui::ExternalPaths>(cx.listener(|this, ext: &gpui::ExternalPaths, _, cx| {
                            this.handle_drop_paths_to_recycle_bin(ext.paths(), cx);
                        }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_recycle_bin_tab(true, cx);
                        }))
                        .child(
                            svg()
                                .path("icons/recycle-bin.svg")
                                .size(px(14.0 * z))
                                .flex_shrink_0()
                                .text_color(if is_recycle_active {
                                    t.text_primary
                                } else {
                                    t.text_secondary
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(px(12.0 * z))
                                .text_color(if is_recycle_active {
                                    t.text_primary
                                } else {
                                    t.text_secondary
                                })
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child("Recycle Bin"),
                        ),
                )
                // 4. This PC section
                .child(div().flex_shrink_0().pt(px((8.0 * z).round())).child(section_header("This PC", z, t)))
                .when_some(user_profile, |el, prof| {
                    let is_active = !settings_open
                        && !in_recycle_bin
                        && normalize_cmp_path(&prof.path) == active_norm;
                    let nav_target = prof.path.clone();
                    let drop_target = prof.path;
                    let col = sidebar_icon_color("profile", icon_style, is_active, &t);
                    el.child(sidebar_folder_row(
                        "side-user-profile",
                        "icons/user.svg",
                        &prof.name,
                        col,
                        is_active,
                        drop_target,
                        nav_target,
                        z,
                        t,
                        cx,
                    ))
                })
                .when_some(onedrive, |el, od| {
                    let is_active = !settings_open
                        && !in_recycle_bin
                        && normalize_cmp_path(&od.path) == active_norm;
                    let nav_target = od.path.clone();
                    let drop_target = od.path;
                    let col = sidebar_icon_color("onedrive", icon_style, is_active, &t);
                    el.child(sidebar_folder_row(
                        "side-onedrive",
                        "icons/cloud.svg",
                        &od.name,
                        col,
                        is_active,
                        drop_target,
                        nav_target,
                        z,
                        t,
                        cx,
                    ))
                })
                .children(drives.into_iter().map(|drv| {
                    let is_active = !settings_open
                        && !in_recycle_bin
                        && normalize_cmp_path(&drv.root) == active_norm;
                    let target = drv.root.clone();
                    let drop_target = drv.root.clone();
                    let drop_target_ext = drv.root.clone();
                    let used = drv.used_fraction().clamp(0.0, 1.0);
                    let bar_color = if used > 0.90 {
                        t.danger
                    } else {
                        t.accent_secondary
                    };
                    let free_label = if drv.total_bytes > 0 {
                        format_size(drv.free_bytes).to_string()
                    } else {
                        String::new()
                    };

                    let item = div()
                        .id(SharedString::from(format!("drv-{}", drv.letter)))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .gap(px((4.0 * z).round()))
                        .px(px((9.0 * z).round()))
                        .py(px((6.0 * z).round()))
                        .rounded(px(12.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .border_1()
                        .border_color(if is_active {
                            t.border_strong
                        } else {
                            rgba(0x00000000)
                        })
                        .when(is_active, |el| el.bg(t.glass_active_pill_bg()))
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .drag_over::<DraggedFiles>(move |style, _, _, _| {
                            style
                                .border_color(t.accent_secondary)
                                .bg(t.accent_wash)
                        })
                        .on_drop::<DraggedFiles>(cx.listener(move |this, dragged, window, cx| {
                            this.handle_drop_to_folder(dragged, drop_target.clone(), window, cx);
                        }))
                        .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
                            style
                                .border_color(t.accent_secondary)
                                .bg(t.accent_wash)
                        })
                        .on_drop::<gpui::ExternalPaths>(cx.listener(
                            move |this, ext: &gpui::ExternalPaths, window, cx| {
                                this.handle_drop_paths_to_folder(
                                    ext.paths(),
                                    drop_target_ext.clone(),
                                    window,
                                    cx,
                                );
                            },
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate_to(target.clone(), true, cx);
                        }))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px((8.0 * z).round()))
                                .min_w_0()
                                .overflow_hidden()
                                .child(
                                    svg()
                                        .path(if drv.is_removable {
                                            "icons/usb.svg"
                                        } else {
                                            "icons/drive.svg"
                                        })
                                        .size(px(14.0 * z))
                                        .flex_shrink_0()
                                        .text_color(if is_active {
                                            t.text_primary
                                        } else {
                                            t.text_secondary
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_size(px(11.5 * z))
                                        .text_color(t.text_primary)
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(drv.display_name.to_string()),
                                )
                                .when(!free_label.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .flex_shrink_0()
                                            .font_family("Cascadia Mono")
                                            .text_size(px(10.0 * z))
                                            .text_color(t.text_muted)
                                            .child(free_label),
                                    )
                                }),
                        )
                        .when(drv.total_bytes > 0, |el| {
                            el.child(
                                div()
                                    .pl(px((22.0 * z).round()))
                                    .w_full()
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px((3.0 * z).round().max(2.0)))
                                            .rounded(px(999.0))
                                            .bg(t.surface_active)
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(relative(used))
                                                    .rounded(px(999.0))
                                                    .bg(bar_color),
                                            ),
                                    ),
                            )
                        });

                    if is_active {
                        item.with_animation(
                            SharedString::from(format!("side-active-{}", active_norm)),
                            Animation::new(Duration::from_millis(140))
                                .with_easing(ease_out_quint()),
                            |el, delta| el.opacity(0.65 + 0.35 * delta),
                        )
                        .into_any_element()
                    } else {
                        item.into_any_element()
                    }
                }))
                .children(portable_devices.into_iter().enumerate().map(|(ix, dev)| {
                    let dev_name = dev.name.to_string();
                    let parsing_name = dev.parsing_name;
                    let icon_col = if icon_style == IconStyle::Monochrome {
                        t.text_secondary
                    } else {
                        t.accent_primary
                    };
                    div()
                        .id(SharedString::from(format!("sidebar-device-{ix}")))
                        .flex_shrink_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((8.0 * z).round()))
                        .h(px((30.0 * z).round()))
                        .px(px((10.0 * z).round()))
                        .rounded(px(10.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_portable_device_item(
                                parsing_name.clone(),
                                dev_name.clone(),
                                cx,
                            );
                        }))
                        .child(
                            svg()
                                .path("icons/device-phone.svg")
                                .size(px(14.0 * z))
                                .flex_shrink_0()
                                .text_color(icon_col),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(px(11.5 * z))
                                .text_color(t.text_primary)
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(dev.name.to_string()),
                        )
                        .child(
                            svg()
                                .path("icons/external-link.svg")
                                .size(px(11.0 * z))
                                .flex_shrink_0()
                                .text_color(t.text_muted),
                        )
                })),
        )
        // 5. Pinned Settings footer
        .child(
            div()
                .flex_shrink_0()
                .px(px((8.0 * z).round()))
                .py(px((8.0 * z).round()))
                .border_t_1()
                .border_color(t.glass_rim_soft)
                .child(
                    div()
                        .id("sidebar-btn-settings")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((9.0 * z).round()))
                        .w_full()
                        .h(px((32.0 * z).round()))
                        .px(px((10.0 * z).round()))
                        .rounded(px(999.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .border_1()
                        .border_color(if settings_open {
                            t.border_strong
                        } else {
                            rgba(0x00000000)
                        })
                        .when(settings_open, |el| el.bg(t.glass_active_pill_bg()))
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_settings(cx);
                        }))
                        .child(
                            svg()
                                .path("icons/settings.svg")
                                .size(px(14.0 * z))
                                .flex_shrink_0()
                                .text_color(if settings_open {
                                    t.text_primary
                                } else {
                                    t.text_secondary
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_size(px(12.5 * z))
                                .font_weight(if settings_open {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .text_color(if settings_open {
                                    t.text_primary
                                } else {
                                    t.text_secondary
                                })
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child("Settings"),
                        ),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn sidebar_folder_row(
    id: &'static str,
    icon_path: &'static str,
    label: &str,
    icon_color: gpui::Rgba,
    is_active: bool,
    drop_target: PathBuf,
    nav_target: PathBuf,
    z: f32,
    t: crate::ui::theme::ThemeColors,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let drop_target_ext = drop_target.clone();
    div()
        .id(id)
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px((9.0 * z).round()))
        .h(px((28.0 * z).round()))
        .px(px((9.0 * z).round()))
        .rounded(px(999.0))
        .overflow_hidden()
        .cursor_pointer()
        .border_1()
        .border_color(if is_active {
            t.border_strong
        } else {
            rgba(0x00000000)
        })
        .when(is_active, |el| el.bg(t.glass_active_pill_bg()))
        .hover(|s| s.bg(t.surface_hover))
        .active(|s| s.opacity(0.86))
        .drag_over::<DraggedFiles>(move |style, _, _, _| {
            style
                .border_color(t.accent_secondary)
                .bg(t.accent_wash)
        })
        .on_drop::<DraggedFiles>(cx.listener(move |this, dragged, window, cx| {
            this.handle_drop_to_folder(dragged, drop_target.clone(), window, cx);
        }))
        .drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
            style
                .border_color(t.accent_secondary)
                .bg(t.accent_wash)
        })
        .on_drop::<gpui::ExternalPaths>(cx.listener(move |this, ext: &gpui::ExternalPaths, window, cx| {
            this.handle_drop_paths_to_folder(ext.paths(), drop_target_ext.clone(), window, cx);
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.navigate_to(nav_target.clone(), true, cx);
        }))
        .child(
            svg()
                .path(icon_path)
                .size(px(14.0 * z))
                .flex_shrink_0()
                .text_color(icon_color),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_size(px(12.0 * z))
                .text_color(if is_active {
                    t.text_primary
                } else {
                    t.text_secondary
                })
                .text_ellipsis()
                .whitespace_nowrap()
                .child(label.to_string()),
        )
}

fn section_header(title: &'static str, z: f32, t: crate::ui::theme::ThemeColors) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .px(px((9.0 * z).round()))
        .pb(px((3.0 * z).round()))
        .text_size(px(10.5 * z))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(t.text_muted)
        .child(title)
}
