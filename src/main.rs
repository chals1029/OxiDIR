#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod ui;

use gpui::{App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

use crate::config::AppConfig;
use crate::ui::icons::ChalzAssetSource;
use crate::ui::text_input::bind_input_keys;
use crate::ui::theme::window_background;
use crate::ui::{ChalzFilesApp, bind_app_keys};

fn main() {
    let _is_updated_child = match oxidir::fs::handle_startup_update_args() {
        Ok(updated) => updated,
        Err(err) => {
            eprintln!("Updater startup arg warning: {err}");
            false
        }
    };

    let launch_target = oxidir::fs::parse_current_process_launch_target();
    if let Some(ref target) = launch_target {
        if oxidir::fs::try_forward_to_running_instance(target) {
            return;
        }
    }
    let ipc_rx = match oxidir::fs::try_start_single_instance_listener() {
        Some(rx) => rx,
        None => {
            if let Some(ref target) = launch_target {
                if oxidir::fs::try_forward_to_running_instance(target) {
                    return;
                }
            }
            // Updated child or secondary window: await release of the previous instance's
            // listener slot in the background so folder handoffs keep reaching this window.
            oxidir::fs::start_single_instance_listener_await_takeover()
        }
    };

    let config = AppConfig::load();
    let initial_bg = window_background(config.theme);

    Application::new()
        .with_assets(ChalzAssetSource)
        .run(move |cx: &mut App| {
            bind_input_keys(cx);
            bind_app_keys(cx);

            let bounds = Bounds::centered(None, size(px(960.0), px(600.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("OxiDIR".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_background: initial_bg,
                window_min_size: Some(size(px(720.0), px(460.0))),
                ..Default::default()
            };

            let cfg = config.clone();
            if let Ok(window_handle) = cx.open_window(options, move |window, cx| {
                cx.new(|cx| ChalzFilesApp::new(cfg, launch_target, ipc_rx, window, cx))
            }) {
                let _ = window_handle.update(cx, |_, window, cx| {
                    window.set_background_appearance(initial_bg);
                    cx.activate(true);
                    oxidir::fs::signal_update_ready();
                });
            }
        });
}
