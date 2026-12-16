//! Arca desktop entry point.

mod assets;
mod catalog;
mod clock;
mod diagnostics;
mod i18n;
mod material;
mod shell;
mod sources;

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
