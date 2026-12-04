use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Context, IntoElement, MouseButton, SharedString, Window, div,
    ease_out_quint, prelude::*, px, rgba, svg,
};

use crate::ui::ChalzFilesApp;

#[cfg(target_os = "windows")]
extern "system" {
    fn ReleaseCapture() -> i32;
}

pub fn render_titlebar(
    app: &mut ChalzFilesApp,
    window: &mut Window,
    cx: &mut Context<ChalzFilesApp>,
) -> impl IntoElement {
    let t = app.theme;
    let z = app.zoom_scale();
    let sidebar_open = app.config.sidebar_open;
    let active_tab = app.active_tab;
    let is_maximized = window.is_maximized();

    let tab_items: Vec<(usize, u64, String, bool, bool)> = app
        .tabs
        .iter()
        .enumerate()
        .map(|(i, tb)| (i, tb.id, tb.title(), i == active_tab, tb.is_recycle_bin))
        .collect();

    let capsule_shadow = t.pill_shadow();

    div()
        .id("titlebar")
        .flex()
        .flex_row()
        .items_center()
        .w_full()
        .h(px((40.0 * z).round()))
        .bg(rgba(0x00000000))
        .pl(px((8.0 * z).round()))
        .child(
            div()
                .id("btn-sidebar-toggle")
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .w(px((28.0 * z).round()))
                .h(px((28.0 * z).round()))
                .rounded(px(999.0))
                .cursor_pointer()
                .bg(if sidebar_open {
                    t.glass_active_pill_bg()
                } else {
                    t.glass_capsule_bg()
                })
                .border_1()
                .border_color(if sidebar_open {
                    t.border_strong
                } else {
                    t.glass_rim_soft
                })
                .hover(|s| s.bg(t.surface_hover))
                .active(|s| s.opacity(0.86))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.config.sidebar_open = !this.config.sidebar_open;
                    this.save_config();
                    cx.notify();
                }))
                .child(
                    svg()
                        .path("icons/sidebar.svg")
                        .size(px(15.0 * z))
                        .text_color(if sidebar_open {
                            t.accent_primary
                        } else {
                            t.text_secondary
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .gap(px((4.0 * z).round()))
                .pl(px((8.0 * z).round()))
                .children(tab_items.into_iter().map(|(ix, tab_id, title, is_active, is_recycle)| {
                    let close_id = SharedString::from(format!("tab-close-{tab_id}"));
                    let cap_shadow = capsule_shadow.clone();
                    let pill = div()
                        .id(SharedString::from(format!("tab-{tab_id}")))
                        .group("tab-item")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px((6.0 * z).round()))
                        .h(px((28.0 * z).round()))
                        .min_w(px((96.0 * z).round()))
                        .max_w(px((180.0 * z).round()))
                        .pl(px((10.0 * z).round()))
                        .pr(px((6.0 * z).round()))
                        .rounded(px(999.0))
                        .cursor_pointer()
                        .border_1()
                        .border_color(if is_active {
                            t.border_strong
                        } else {
                            t.border_hairline
                        })
                        .when(is_active, |el| {
                            el.bg(t.glass_active_pill_bg()).shadow(cap_shadow)
                        })
                        .when(!is_active, |el| el.bg(t.surface_subtle))
                        .hover(|s| s.bg(t.surface_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.switch_tab(ix, cx);
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(ix, window, cx);
                            }),
                        )
                        .child(
                            svg()
                                .path(if is_recycle {
                                    "icons/recycle-bin.svg"
                                } else {
                                    "icons/cat-folder.svg"
                                })
                                .size(px(13.0 * z))
                                .flex_shrink_0()
                                .text_color(if is_active {
                                    t.accent_primary
                                } else {
                                    t.text_muted
                                }),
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
                                .child(title),
                        )
                        .child(
                            div()
                                .id(close_id)
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px((18.0 * z).round()))
                                .h(px((18.0 * z).round()))
                                .rounded(px(999.0))
                                .hover(|s| s.bg(t.surface_active))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.close_tab(ix, window, cx);
                                    }),
                                )
                                .child(
                                    svg()
                                        .path("icons/close.svg")
                                        .size(px(10.0 * z))
                                        .text_color(if is_active {
                                            t.text_secondary
                                        } else {
                                            t.text_muted
                                        }),
                                ),
                        );

                    if is_active {
                        pill.with_animation(
                            SharedString::from(format!("tab-active-{tab_id}")),
                            Animation::new(Duration::from_millis(140))
                                .with_easing(ease_out_quint()),
                            |el, delta| el.opacity(0.65 + 0.35 * delta),
                        )
                        .into_any_element()
                    } else {
                        pill.into_any_element()
                    }
                }))
                .child(
                    div()
                        .id("btn-new-tab")
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px((26.0 * z).round()))
                        .h(px((26.0 * z).round()))
                        .rounded(px(999.0))
                        .cursor_pointer()
                        .bg(t.glass_capsule_bg())
                        .border_1()
                        .border_color(t.glass_rim_soft)
                        .hover(|s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_new_tab(None, cx);
                        }))
                        .child(
                            svg()
                                .path("icons/plus.svg")
                                .size(px(13.0 * z))
                                .text_color(t.text_secondary),
                        ),
                ),
        )
        .child(
            div()
                .id("titlebar-drag-spacer")
                .flex_1()
                .h_full()
                .min_w(px(24.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, ev: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        if ev.click_count >= 2 {
                            toggle_maximize(window);
                            cx.notify();
                        } else {
                            #[cfg(target_os = "windows")]
                            unsafe {
                                use windows::Win32::Foundation::{LPARAM, WPARAM};
                                use windows::Win32::UI::WindowsAndMessaging::{
                                    GetForegroundWindow, PostMessageW, WM_SYSCOMMAND,
                                };
                                let hwnd = GetForegroundWindow();
                                if !hwnd.0.is_null() {
                                    ReleaseCapture();
                                    let _ = PostMessageW(
                                        Some(hwnd),
                                        WM_SYSCOMMAND,
                                        WPARAM(0xF012),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                    }),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .h_full()
                .child(
                    div()
                        .id("win-min")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px((46.0 * z).round()))
                        .h_full()
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .on_click(cx.listener(|_, _, window, _| {
                            window.minimize_window();
                        }))
                        .child(
                            svg()
                                .path("icons/minimize.svg")
                                .size(px(12.0 * z))
                                .text_color(t.text_secondary),
                        ),
                )
                .child(
                    div()
                        .id("win-max")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px((46.0 * z).round()))
                        .h_full()
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.surface_hover))
                        .active(|s| s.opacity(0.86))
                        .on_click(cx.listener(|_, _, window, cx| {
                            toggle_maximize(window);
                            cx.notify();
                        }))
                        .child(
                            svg()
                                .path(if is_maximized {
                                    "icons/restore.svg"
                                } else {
                                    "icons/maximize.svg"
                                })
                                .size(px(12.0 * z))
                                .text_color(t.text_secondary),
                        ),
                )
                .child(
                    div()
                        .id("win-close")
                        .group("win-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px((46.0 * z).round()))
                        .h_full()
                        .when(!is_maximized, |el| el.rounded_tr(px(8.0)))
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.close_hover_bg))
                        .active(|s| s.opacity(0.86))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_config();
                            window.remove_window();
                            cx.quit();
                        }))
                        .child(
                            svg()
                                .path("icons/close.svg")
                                .size(px(12.0 * z))
                                .text_color(t.text_secondary)
                                .group_hover("win-close", |s| s.text_color(rgba(0xFFFFFFFF))),
                        ),
                ),
        )
}

fn toggle_maximize(window: &mut Window) {
    if window.is_maximized() {
        #[cfg(target_os = "windows")]
        unsafe {
            let hwnd = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
            if !hwnd.is_invalid() {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindowAsync(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::SW_RESTORE,
                )
                .ok();
            }
        }
    } else {
        window.zoom_window();
    }
}

pub fn format_thousands(n: usize) -> String {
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
