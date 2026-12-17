//! Arca desktop entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod catalog;
mod clock;
mod diagnostics;
mod frames;
mod i18n;
mod icon_cache;
mod icons;
mod material;
mod shell;
mod sources;
mod tray;
mod windows_version;

use gpui_kit::*;

use crate::material::Material;
use crate::shell::Shell;

fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1180.), px(780.)),
            cx,
        ))),
        window_min_size: Some(size(px(880.), px(560.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Arca".into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        app_id: Some("arca".into()),
        window_background: Material::default().appearance(),
        ..Default::default()
    }
}

fn main() {
    // The scheduled Task Scheduler action starts this binary with
    // `--update-worker`: run the headless pass and never open a window.
    if std::env::args().skip(1).any(|arg| arg == "--update-worker") {
        let report = arca_runtime::run_pass(arca_runtime::WorkerOptions::default());
        let code = match report.outcome {
            arca_runtime::PassOutcome::Failed(_) => 1,
            _ => 0,
        };
        std::process::exit(code);
    }
    let started = std::time::Instant::now();
    application().with_assets(assets::AppAssets).run(move |cx| {
        init(cx);
        let options = window_options(cx);
        open_window(options, cx, move |window, cx| {
            let shell = cx.new(|cx| Shell::new(window, cx));
            diagnostics::record("first_shell", started.elapsed().as_millis());
            shell
        })
        .detach_and_log_err(cx);
    });
}
