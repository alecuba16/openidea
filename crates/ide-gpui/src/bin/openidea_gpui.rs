//! The OpenIDEA workbench binary built with GPUI.
//!
//! Cohabitation contract (docs/gpui-migration.md): the backend runs on a
//! Tokio runtime this binary owns; GPUI owns the UI thread. `HostConfig`
//! takes the Tokio handle, and every backend call still goes through
//! `ide_host::ops` (via `platform::ipc`).

use gpui_kit::*;
use ide_gpui::platform::actions;
use ide_gpui::platform::context::ContextKeys;
use ide_gpui::platform::ipc;
use ide_gpui::platform::sample;
use ide_gpui::platform::theme::{self, Palette};
use ide_gpui::platform::window;
use parking_lot::Mutex;
use std::path::Path;
use std::sync::Arc;

/// The workbench's context keys, shared with action handlers (the zustand
/// context store of context.ts).
static CONTEXT_KEYS: Mutex<Option<ContextKeys>> = Mutex::new(None);
/// What the sample action's run handler bumps (its observable effect).
static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct Workbench;

impl gpui_kit::Render for Workbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::theme(cx).palette;
        let text = ide_gpui::platform::i18n::text_catalogs(cx);
        let clicks = COUNTER.load(std::sync::atomic::Ordering::Relaxed);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .flex_col()
            .gap_2()
            .bg(palette.bg_app)
            .text_color(palette.fg)
            .child(text.tx("OpenIDEA GPUI · clicks: {count}", &[("count", &clicks.to_string())]))
            .child(
                div()
                    .id("wave1-button")
                    .flex()
                    .items_center()
                    .justify_center()
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(palette.accent)
                    .text_color(palette.fg_on_accent)
                    .child(text.tx("Wave 1", &[]))
                    // The button and the keybinding both execute the sample
                    // action through the registry: one execution path
                    // (actions.ts `executeAction`).
                    .on_click(cx.listener(|_this, _event: &ClickEvent, _window, cx| {
                        execute_sample(cx);
                        cx.notify();
                    })),
            )
    }
}

/// Runs the sample action through the registry, gated on its when-clause.
fn execute_sample(cx: &App) {
    let keys = CONTEXT_KEYS.lock().clone().unwrap_or_default();
    if let Err(e) = actions::registry(cx).execute(sample::Wave::ID, &keys) {
        tracing::warn!("sample action failed: {e}");
    }
}

fn main() {
    // The backend needs a Tokio runtime; GPUI needs the main thread. The
    // runtime is leaked, not stored: dropping a multi-thread runtime blocks
    // on its blocking pool, which the GPUI main thread must never do, and the
    // backend's workers are meant to live as long as the process anyway.
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    let handle = runtime.handle().clone();
    std::mem::forget(runtime);

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        window::init(cx);
        theme::init(cx, Palette::light());
        let sink_for = ipc::init(cx);
        actions::init(cx);

        // The catalogs load from the same JSON the TS app reads; the
        // system language decides the active locale (i18n.ts).
        let system_language =
            std::env::var("LANG").unwrap_or_else(|_| "en".to_string()).split('.').next().unwrap_or("en").to_string();
        if let Err(e) = ide_gpui::platform::i18n::init(
            cx,
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
            None,
            &system_language,
        ) {
            tracing::warn!("text catalogs unavailable: {e}");
        }

        // The sample action through the whole stack: registered in the
        // action registry, gated on `workbenchReady`, and bound to a
        // keybinding (the wave-1 exit criterion). Its run handler bumps
        // the counter the workbench renders.
        sample::init(
            cx,
            Box::new(move |_ctx| {
                COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }),
        );
        let mut keys = ContextKeys::new();
        sample::set_ready(&mut keys);
        *CONTEXT_KEYS.lock() = Some(keys);

        // Host construction parses every languages/*.toml and reads
        // settings; the UI thread must not do that, so the host builds on
        // a plain worker thread that enters the leaked runtime (building
        // directly: no Tokio context needed to spawn on a handle) and
        // installs itself as the global when ready (the window opens
        // meanwhile).
        let config_dir = std::env::temp_dir().join("openidea-gpui-wave0");
        std::thread::spawn(move || {
            let _guard = handle.enter();
            let host = {
                let languages = Arc::new(ide_language::LanguageRegistry::load(None).expect("language registry"));
                Arc::new(ide_host::Host::new(ide_host::HostConfig {
                    config_dir: config_dir.clone(),
                    data_dir: config_dir.clone(),
                    local_data_dir: config_dir,
                    languages,
                    syntax: Arc::default(),
                    sink_for,
                    owner: |window| window,
                    runtime: handle,
                    project_environment: false,
                }))
            };
            ipc::set_host_on_main(host);
        });

        let (window_handle, root) = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Workbench))
            .expect("workbench window");
        window::registry(cx).register_main(window_handle);

        // The keybinding half of the exit criterion: Cmd+Shift+W (the GPUI
        // platform modifier, `cmd-`, not the TS `meta`) runs the same
        // registry action the button runs.
        cx.bind_keys([KeyBinding::new("cmd-shift-w", sample::Wave, None)]);
        cx.on_action::<sample::Wave>(move |_action, cx| {
            execute_sample(cx);
            root.update(cx, |_, cx| cx.notify());
        });
    });
}
