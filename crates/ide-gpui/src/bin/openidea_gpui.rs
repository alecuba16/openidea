//! The OpenIDEA workbench binary built with GPUI.
//!
//! Cohabitation contract (architecture doc, docs/gpui-migration.md): the
//! backend runs on a Tokio runtime this binary owns; GPUI owns the UI
//! thread. `HostConfig.runtime` receives the Tokio handle, and every
//! backend call still goes through `ide_host::ops`.

use ide_gpui::platform::theme::{self, Palette};
use ide_gpui::platform::window;
use std::sync::Arc;
use std::time::Duration;

struct Workbench {
    clicks: usize,
}

impl gpui_kit::prelude::Render for Workbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::theme(cx).palette;
        gpui_kit::prelude::div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(palette.bg_app)
            .text_color(palette.fg)
            .child(format!("OpenIDEA GPUI · clicks: {}", self.clicks))
            .child(
                gpui_kit::prelude::div()
                    .id("wave0-button")
                    .flex()
                    .items_center()
                    .justify_center()
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(palette.accent)
                    .text_color(palette.bg_elev)
                    .child("Wave 0")
                    .on_click(cx.listener(|this, _event: &ClickEvent, _window, _cx| {
                        this.clicks += 1;
                    })),
            )
    }
}

fn main() {
    // The backend needs a Tokio runtime; GPUI needs the main thread.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    gpui_kit::application()
        .run(move |cx| {
            gpui_kit::init(cx);
            window::init(cx);
            theme::init(cx, Palette::light());

            let host = {
                let _guard = runtime.enter();
                // Wave 1 wires the real sink_for; wave 0 proves the handle
                // reaches Host::new from inside GPUI's run closure.
                let languages = Arc::new(
                    ide_host::LanguageRegistry::load(None)
                        .expect("language registry"),
                );
                ide_host::Host::new(ide_host::HostConfig {
                    config_dir: std::env::temp_dir().join("openidea-gpui-wave0"),
                    data_dir: std::env::temp_dir().join("openidea-gpui-wave0"),
                    local_data_dir: std::env::temp_dir().join("openidea-gpui-wave0"),
                    languages,
                    syntax: Arc::default(),
                    sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
                    owner: |window| window,
                    runtime: runtime.handle().clone(),
                    project_environment: false,
                })
            };

            let window_handle = gpui_kit::open_window(
                gpui_kit::prelude::WindowOptions::default(),
                cx,
                |_, cx| cx.new(|_| Workbench { clicks: 0 }),
            )
            .expect("workbench window");
            window::registry(cx)
                .register_main(window_handle.window_handle());

            // Keep the runtime handle alive: Host::new stored it, and the
            // workbench's background work lands on its workers.
            std::mem::forget(runtime);
        });

    // Silence unused variable warnings while wave 0 only proves bootstrap.
    let _ = Duration::from_secs(0);
}