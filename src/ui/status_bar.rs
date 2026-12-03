use oxidir::fs::format_size;
use gpui::{Context, IntoElement, div, prelude::*, px, relative, svg};

use crate::config::ZOOM_DEFAULT;
use crate::ui::titlebar::format_thousands;
use crate::ui::{ChalzFilesApp, UpdateUiState};

pub fn render_status_bar(
    app: &mut ChalzFilesApp,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let z = app.zoom_scale();
    let zoom_percent = app.config.zoom_percent;
    let tab = app.tab();
    let in_recycle_bin = tab.is_recycle_bin;
    let total_items = if in_recycle_bin {
        tab.recycle_items.len()
    } else {
        tab.entries.len()
    };
    let visible_items = if in_recycle_bin {
        tab.visible_recycle_indices().len()
    } else {
        tab.filtered_indices.len()
    };
    let filtered = !tab.filter_query.is_empty();
    let sel_count = if in_recycle_bin {
        tab.recycle_selected.len()
    } else {
        tab.selected.len()
    };
    let sel_bytes = if in_recycle_bin {
        tab.recycle_items
            .iter()
            .filter(|i| tab.recycle_selected.contains(&i.id))
            .map(|i| i.size)
            .sum::<u64>()
    } else {
        app.selected_total_bytes()
    };
    let active_op = app.active_op.clone();
    let status_toast = if active_op.is_none() {
        app.status_toast.clone()
    } else {
        None
    };
    let update_pill = if active_op.is_none() {
        match &app.update_state {
            UpdateUiState::Available(info) => Some((format!("Update v{}", info.version), true)),
            UpdateUiState::Downloading {
                bytes_done,
                total_bytes,
                ..
            } => {
                let label = if *total_bytes > 0 {
                    let pct = ((*bytes_done * 100) / *total_bytes).min(100);
                    format!("Downloading {pct}%")
                } else {
                    "Downloading...".into()
                };
                Some((label, false))
            }
            UpdateUiState::Verifying { .. } => Some(("Verifying...".into(), false)),
            UpdateUiState::Applying { .. } => Some(("Restarting...".into(), false)),
            _ => None,
        }
    } else {
        None
    };

    let count_label = if in_recycle_bin {
        if filtered {
            format!(
                "{} of {} items in Recycle Bin",
                format_thousands(visible_items),
                format_thousands(total_items)
            )
        } else {
            format!(
                "{} {} in Recycle Bin",
                format_thousands(visible_items),
                if visible_items == 1 { "item" } else { "items" }
            )
        }
    } else if filtered {
        format!(
            "{} of {} items",
            format_thousands(visible_items),
            format_thousands(total_items)
        )
    } else {
        format!(
            "{} {}",
            format_thousands(visible_items),
            if visible_items == 1 { "item" } else { "items" }
        )
    };

    let scan_label = if in_recycle_bin {
        String::new()
    } else {
        tab.scan_elapsed_ms
            .map(|ms| format!("· {ms} ms"))
            .unwrap_or_default()
    };

    let selection_label = if sel_count > 0 {
        if sel_bytes > 0 {
            format!("· {} selected ({})", sel_count, format_size(sel_bytes))
        } else {
            format!("· {} selected", sel_count)
        }
    } else {
        String::new()
    };

    div()
        .id("status-bar")
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .h(px((28.0 * z).round()))
        .px(px((12.0 * z).round()))
        .bg(t.status_bg)
        .border_t_1()
        .border_color(t.border_hairline)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px((8.0 * z).round()))
                .text_size(px(11.5 * z))
                .text_color(t.text_secondary)
                .child(count_label)
                .when(!scan_label.is_empty(), |el| {
                    el.child(div().text_color(t.text_muted).child(scan_label))
                })
                .when(!selection_label.is_empty(), |el| {
                    el.child(div().text_color(t.accent_primary).child(selection_label))
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px((8.0 * z).round()))
                .when_some(active_op, |el, op| {
                    let op_id = op.op_id;
                    let frac = if op.total_bytes > 0 {
                        (op.bytes_done as f32 / op.total_bytes as f32).clamp(0.0, 1.0)
                    } else if op.total_items > 0 {
                        (op.completed_items as f32 / op.total_items as f32).clamp(0.0, 1.0)
                    } else {
                        0.15
                    };
                    let counts = format!("{}/{}", op.completed_items, op.total_items.max(1));
                    let name_part = if op.current_name.is_empty() {
                        op.op_label.clone()
                    } else {
                        format!("{}: {}", op.op_label, op.current_name)
                    };

                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px((8.0 * z).round()))
                            .child(
                                div()
                                    .max_w(px((220.0 * z).round()))
                                    .text_size(px(11.0 * z))
                                    .text_color(t.text_secondary)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(name_part),
                            )
                            .child(
                                div()
                                    .w(px((110.0 * z).round()))
                                    .h(px((5.0 * z).round().max(4.0)))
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
                            .child(
                                div()
                                    .font_family("Cascadia Mono")
                                    .text_size(px(10.5 * z))
                                    .text_color(t.text_muted)
                                    .child(counts),
                            )
                            .child(
                                div()
                                    .id("btn-op-cancel")
                                    .px(px((7.0 * z).round()))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(t.surface_subtle)
                                    .border_1()
                                    .border_color(t.border_hairline)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.danger_wash))
                                    .active(|s| s.opacity(0.86))
                                    .text_size(px(10.5 * z))
                                    .text_color(t.danger)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.cancel_active_op(op_id, cx);
                                    }))
                                    .child("Cancel"),
                            ),
                    )
                })
                .when_some(status_toast, |el, msg| {
                    let show_undo_icon =
                        msg.starts_with("Undid ") || msg.starts_with("Redid ");
                    el.child(
                        div()
                            .id("status-toast-pill")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px((5.0 * z).round()))
                            .px(px((9.0 * z).round()))
                            .py(px(1.5))
                            .max_w(px((300.0 * z).round()))
                            .overflow_hidden()
                            .rounded(px(999.0))
                            .bg(t.glass_capsule_bg())
                            .border_1()
                            .border_color(t.accent_secondary)
                            .when(show_undo_icon, |el| {
                                el.child(
                                    svg()
                                        .path("icons/undo.svg")
                                        .size(px(11.0 * z))
                                        .flex_shrink_0()
                                        .text_color(t.accent_primary),
                                )
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(10.5 * z))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.accent_primary)
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(msg),
                            ),
                    )
                })
                .when_some(update_pill, |el, (label, is_available)| {
                    el.child(
                        div()
                            .id("status-update-pill")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px((5.0 * z).round()))
                            .px(px((9.0 * z).round()))
                            .py(px(1.5))
                            .rounded(px(999.0))
                            .bg(if is_available {
                                t.cta_bg.into()
                            } else {
                                t.glass_capsule_bg()
                            })
                            .border_1()
                            .border_color(if is_available {
                                t.cta_bg
                            } else {
                                t.accent_secondary
                            })
                            .cursor_pointer()
                            .hover(|s| {
                                s.bg(if is_available {
                                    t.cta_hover
                                } else {
                                    t.surface_hover
                                })
                            })
                            .active(|s| s.opacity(0.86))
                            .text_size(px(10.5 * z))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(if is_available {
                                t.cta_text
                            } else {
                                t.accent_primary
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_settings_at_updates(cx);
                            }))
                            .child(
                                svg()
                                    .path(if is_available {
                                        "icons/download.svg"
                                    } else {
                                        "icons/refresh.svg"
                                    })
                                    .size(px(11.0 * z))
                                    .flex_shrink_0()
                                    .text_color(if is_available {
                                        t.cta_text
                                    } else {
                                        t.accent_primary
                                    }),
                            )
                            .child(label),
                    )
                })
                .when(zoom_percent != ZOOM_DEFAULT, |el| {
                    el.child(
                        div()
                            .id("btn-zoom-reset")
                            .px(px((7.0 * z).round()))
                            .py(px(1.5))
                            .rounded(px(999.0))
                            .bg(t.glass_capsule_bg())
                            .border_1()
                            .border_color(t.glass_rim_soft)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .active(|s| s.opacity(0.86))
                            .font_family("Cascadia Mono")
                            .text_size(px(10.5 * z))
                            .text_color(t.accent_primary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_zoom(ZOOM_DEFAULT, window, cx);
                            }))
                            .child(format!("{zoom_percent}%")),
                    )
                }),
        )
}
