use std::time::Duration;

use oxidir::fs::{PreviewData, format_attributes, format_size, open_item};
use gpui::{
    Animation, AnimationExt as _, Context, IntoElement, ObjectFit, SharedString, div,
    ease_out_quint, img, prelude::*, px, svg,
};

use crate::ui::icons::{category_icon_color, category_icon_path, favorite_star_color};
use crate::ui::titlebar::format_thousands;
use crate::ui::{ChalzFilesApp, normalize_cmp_path};

pub fn render_preview_pane(
    app: &mut ChalzFilesApp,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let icon_style = app.config.icon_style;
    let z = app.zoom_scale();
    let entry = app.preview_entry.clone();
    let path = app.preview_path.clone();
    let preview_data = app.preview_data.clone();
    let preview_image = app.preview_image.clone();
    let preview_loading = app.preview_loading;
    let copied = app.copied_path_feedback;

    let inset_bg = t.inset_bg;
    let inset_border = t.inset_border;
    let pane_w = app.preview_width_px();
    let pad_x = (12.0 * z).round();
    let inner_w = (pane_w - pad_x * 2.0 - 2.0).max(140.0);

    let base = div()
        .id("preview-pane")
        .flex_shrink_0()
        .flex()
        .flex_col()
        .w(px(pane_w))
        .h_full()
        .rounded(px(18.0))
        .overflow_hidden()
        .bg(t.glass_panel_bg())
        .border_1()
        .border_color(t.glass_rim)
        .shadow(t.glass_shadow());

    let (Some(entry), Some(path)) = (entry, path) else {
        return base.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .size_full()
                .p(px((24.0 * z).round()))
                .gap(px((10.0 * z).round()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px((46.0 * z).round()))
                        .h(px((46.0 * z).round()))
                        .rounded(px(12.0))
                        .bg(t.surface_subtle)
                        .border_1()
                        .border_color(inset_border)
                        .child(
                            svg()
                                .path("icons/panel-right.svg")
                                .size(px(20.0 * z))
                                .text_color(t.text_muted),
                        ),
                )
                .child(
                    div()
                        .text_size(px(13.0 * z))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .child("Select a single item"),
                )
                .child(
                    div()
                        .text_size(px(11.5 * z))
                        .text_color(t.text_secondary)
                        .child("Metadata, thumbnails, and text previews appear here."),
                ),
        );
    };

    let anim_key = SharedString::from(format!("preview-enter-{}", path.display()));
    let icon_path = category_icon_path(entry.category);
    let icon_color = category_icon_color(entry.category, icon_style, &t);
    let type_label = entry.type_label().to_string();
    let is_dir = entry.is_dir();
    let folder_size_state = if is_dir {
        app.folder_sizes.get(&normalize_cmp_path(&path)).cloned()
    } else {
        None
    };
    let size_text = if is_dir {
        match &folder_size_state {
            Some(fs) if fs.complete => format!(
                "{} · {} files",
                format_size(fs.bytes),
                format_thousands(fs.files as usize)
            ),
            Some(fs) => format!(
                "… {} · {} files",
                format_size(fs.bytes),
                format_thousands(fs.files as usize)
            ),
            None => "Folder".to_string(),
        }
    } else {
        format_size(entry.size).to_string()
    };
    let folder_calc_pending = folder_size_state.as_ref().is_some_and(|fs| !fs.complete);
    let modified_text = {
        let s = entry.modified_label();
        if s.is_empty() {
            "—".to_string()
        } else {
            s.to_string()
        }
    };
    let attrs_text = {
        let s = format_attributes(entry.flags);
        if s.is_empty() {
            "—".to_string()
        } else {
            s.to_string()
        }
    };
    let dims_text = match preview_data.as_ref() {
        Some(PreviewData::Image(thumb)) if thumb.orig_w > 0 => {
            Some(format!("{} × {} px", thumb.orig_w, thumb.orig_h))
        }
        _ => None,
    };

    let path_for_open = path.clone();
    let path_for_pin = path.clone();
    let path_for_copy = path.clone();
    let path_for_calc = path.clone();
    let is_pinned = app.is_pinned(&path);

    base.child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(pad_x))
            .gap(px((10.0 * z).round()))
            // Hero preview box
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px((144.0 * z).round()))
                    .p(px(6.0))
                    .rounded(px(10.0))
                    .bg(inset_bg)
                    .border_1()
                    .border_color(inset_border)
                    .overflow_hidden()
                    .child(if let Some(render_img) = preview_image {
                        img(render_img)
                            .max_w_full()
                            .max_h(px((132.0 * z).round()))
                            .object_fit(ObjectFit::Contain)
                            .rounded(px(4.0))
                            .into_any_element()
                    } else {
                        svg()
                            .path(icon_path)
                            .size(px(44.0 * z))
                            .text_color(icon_color)
                            .into_any_element()
                    }),
            )
            // Name + type pill (explicit-width flex_row avoids GPUI flex_col ellipsis collapse)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(inner_w))
                    .gap(px((6.0 * z).round()))
                    .child(
                        div()
                            .w(px(inner_w))
                            .flex()
                            .flex_row()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(13.5 * z))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(entry.name.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .w(px(inner_w))
                            .flex()
                            .flex_row()
                            .items_center()
                            .overflow_hidden()
                            .gap(px((6.0 * z).round()))
                            .child(
                                div()
                                    .max_w(px((inner_w * 0.68).round()))
                                    .overflow_hidden()
                                    .px(px((7.0 * z).round()))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(t.surface_subtle)
                                    .border_1()
                                    .border_color(inset_border)
                                    .text_size(px(10.5 * z))
                                    .text_color(t.text_secondary)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(type_label.clone()),
                            )
                            .when_some(dims_text, |el, dims| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .font_family("Cascadia Mono")
                                        .text_size(px(10.5 * z))
                                        .text_color(t.accent_primary)
                                        .child(dims),
                                )
                            }),
                    ),
            )
            // 4-row metadata grid
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px((6.0 * z).round()))
                    .p(px((10.0 * z).round()))
                    .rounded(px(10.0))
                    .bg(inset_bg)
                    .border_1()
                    .border_color(inset_border)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px((8.0 * z).round()))
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.0 * z))
                                    .text_color(t.text_muted)
                                    .child("Size"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_end()
                                    .gap(px((6.0 * z).round()))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .text_size(px(11.5 * z))
                                            .text_color(if folder_calc_pending {
                                                t.accent_primary
                                            } else {
                                                t.text_primary
                                            })
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(size_text),
                                    )
                                    .when(is_dir && !folder_calc_pending, |el| {
                                        el.child(
                                            div()
                                                .id("preview-calc-folder-size")
                                                .flex_shrink_0()
                                                .px(px((6.0 * z).round()))
                                                .py(px(1.5))
                                                .rounded(px(5.0))
                                                .bg(t.surface_subtle)
                                                .border_1()
                                                .border_color(inset_border)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(t.surface_hover))
                                                .active(|s| s.opacity(0.86))
                                                .text_size(px(10.0 * z))
                                                .text_color(t.accent_primary)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.request_folder_size(
                                                        path_for_calc.clone(),
                                                        cx,
                                                    );
                                                }))
                                                .child(if folder_size_state.is_some() {
                                                    "Recalc"
                                                } else {
                                                    "Calculate"
                                                }),
                                        )
                                    }),
                            ),
                    )
                    .child(meta_row("Modified", &modified_text, z, t))
                    .child(meta_row("Type", &type_label, z, t))
                    .child(meta_row("Attributes", &attrs_text, z, t)),
            )
            // Content preview area
            .child(
                div()
                    .flex_1()
                    .min_h(px((80.0 * z).round()))
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(if preview_loading {
                        notice_card("Loading preview...", z, t).into_any_element()
                    } else {
                        match preview_data {
                            Some(PreviewData::Text { snippet, truncated }) => div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h_0()
                                .rounded(px(10.0))
                                .bg(inset_bg)
                                .border_1()
                                .border_color(inset_border)
                                .overflow_hidden()
                                .when(truncated, |el| {
                                    el.child(
                                        div()
                                            .px(px((10.0 * z).round()))
                                            .py(px(4.0))
                                            .border_b_1()
                                            .border_color(inset_border)
                                            .text_size(px(10.0 * z))
                                            .text_color(t.text_muted)
                                            .child("Preview truncated at 8 KB"),
                                    )
                                })
                                .child(
                                    div()
                                        .id("preview-text-scroll")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .p(px((10.0 * z).round()))
                                        .font_family("Cascadia Mono")
                                        .text_size(px(11.0 * z))
                                        .line_height(px(16.0 * z))
                                        .text_color(t.text_secondary)
                                        .child(snippet.to_string()),
                                )
                                .into_any_element(),
                            Some(PreviewData::Empty) => {
                                notice_card("Empty file (0 B)", z, t).into_any_element()
                            }
                            Some(PreviewData::TooLarge { size_bytes }) => notice_card(
                                &format!(
                                    "{} exceeds the 10 MB thumbnail limit",
                                    format_size(size_bytes)
                                ),
                                z,
                                t,
                            )
                            .into_any_element(),
                            Some(PreviewData::Binary) => {
                                notice_card("Binary file — no text preview", z, t).into_any_element()
                            }
                            Some(PreviewData::Folder) => {
                                notice_card("Double-click or press Enter to open folder", z, t)
                                    .into_any_element()
                            }
                            Some(PreviewData::Error(err)) => {
                                notice_card(&err, z, t).into_any_element()
                            }
                            _ => div().into_any_element(),
                        }
                    }),
            )
            // Bottom action buttons
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px((6.0 * z).round()))
                    .child(
                        div()
                            .id("preview-open-cta")
                            .flex_1()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .gap(px((6.0 * z).round()))
                            .h(px((32.0 * z).round()))
                            .rounded(px(8.0))
                            .bg(t.cta_bg)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.cta_hover))
                            .active(|s| s.opacity(0.86))
                            .text_size(px(12.5 * z))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.cta_text)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if path_for_open.is_dir() {
                                    this.navigate_to(path_for_open.clone(), true, cx);
                                } else if let Err(e) = open_item(&path_for_open) {
                                    this.op_error = Some(e.to_string());
                                    cx.notify();
                                }
                            }))
                            .child(
                                svg()
                                    .path("icons/external-link.svg")
                                    .size(px(13.0 * z))
                                    .flex_shrink_0()
                                    .text_color(t.cta_text),
                            )
                            .child("Open"),
                    )
                    .child(
                        div()
                            .id("preview-pin-item")
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .w(px((32.0 * z).round()))
                            .h(px((32.0 * z).round()))
                            .rounded(px(8.0))
                            .bg(if is_pinned {
                                t.surface_active
                            } else {
                                t.surface_subtle
                            })
                            .border_1()
                            .border_color(if is_pinned {
                                t.border_strong
                            } else {
                                t.glass_rim
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .active(|s| s.opacity(0.86))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_pin_path(path_for_pin.clone(), cx);
                            }))
                            .child(
                                svg()
                                    .path("icons/star.svg")
                                    .size(px(13.5 * z))
                                    .flex_shrink_0()
                                    .text_color(favorite_star_color(is_pinned, icon_style, &t)),
                            ),
                    )
                    .child(
                        div()
                            .id("preview-copy-path")
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .gap(px((5.0 * z).round()))
                            .h(px((32.0 * z).round()))
                            .px(px((10.0 * z).round()))
                            .rounded(px(8.0))
                            .bg(t.glass_capsule_bg())
                            .border_1()
                            .border_color(if copied { t.success } else { t.glass_rim })
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .active(|s| s.opacity(0.86))
                            .text_size(px(11.5 * z))
                            .whitespace_nowrap()
                            .text_color(if copied {
                                t.success
                            } else {
                                t.text_primary
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_path_to_clipboard(&path_for_copy, cx);
                            }))
                            .when(copied, |el| {
                                el.child(
                                    svg()
                                        .path("icons/check.svg")
                                        .size(px(12.0 * z))
                                        .flex_shrink_0()
                                        .text_color(t.success),
                                )
                            })
                            .child(if copied { "Copied" } else { "Copy Path" }),
                    ),
            )
            .with_animation(
                anim_key,
                Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                |el, delta| el.opacity(0.4 + 0.6 * delta).mt(px((1.0 - delta) * 6.0)),
            ),
    )
}

fn meta_row(label: &str, value: &str, z: f32, t: crate::ui::theme::ThemeColors) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px((8.0 * z).round()))
        .min_w_0()
        .overflow_hidden()
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(11.0 * z))
                .text_color(t.text_muted)
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .justify_end()
                .text_size(px(11.5 * z))
                .text_color(t.text_primary)
                .text_ellipsis()
                .whitespace_nowrap()
                .child(value.to_string()),
        )
}

fn notice_card(text: &str, z: f32, t: crate::ui::theme::ThemeColors) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .p(px((12.0 * z).round()))
        .rounded(px(10.0))
        .bg(t.inset_bg)
        .border_1()
        .border_color(t.inset_border)
        .text_size(px(11.5 * z))
        .text_color(t.text_muted)
        .child(text.to_string())
}
