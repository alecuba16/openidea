use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext, Bounds, Context, Entity, EventEmitter, Focusable, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, TestAppContext, Window, WindowOptions, div, px, size,
};

use ide_gpui_shell::tree::{ProjectSnapshot, ProjectTree};
use ide_host::{Host, HostConfig};
use ide_language::LanguageRegistry;

/// The shell's overlay-focus pattern in miniature: a tree island below, an
/// overlay entity above whose focused child (an Input) owns Escape. The
/// overlay emits Closed like SettingsWindow; the parent drops it and
/// refocuses the tree, exactly what `focus_tree_after_overlay` does in the
/// bin. Regression pins: after Escape the tree holds focus and a following
/// down-arrow selects a row.
struct Harness {
    // Ownership only: dropping it removes the base dir after the test.
    #[allow(dead_code)]
    tmp: tempfile::TempDir,
    tree: Entity<ProjectTree>,
    overlay: Option<Entity<Overlay>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum OverlayEvent {
    Closed,
}

impl EventEmitter<OverlayEvent> for Overlay {}

/// Overlay child entity, the SettingsWindow shape: focused Input inside, an
/// Escape listener on the root that emits Closed.
struct Overlay {
    input: Entity<InputState>,
}

impl Overlay {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value("light", window, cx);
            state
        });
        cx.subscribe(&input, |_, _, _: &gpui_kit::component::input::InputEvent, cx| cx.notify()).detach();
        Self { input }
    }
}

impl Render for Overlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = self.input.clone();
        div()
            .id("harness-overlay")
            .track_focus(&cx.focus_handle())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_key_down(cx.listener(|_, event: &gpui_kit::KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(OverlayEvent::Closed);
                }
            }))
            .child(Input::new(&input).id("overlay-input"))
    }
}

impl Harness {
    fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = None;
        let focus = self.tree.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        cx.notify();
    }
}

impl Render for Harness {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .id("harness-root")
            .relative()
            .size_full()
            .child(div().id("tree-host").size_full().child(self.tree.clone()));
        match &self.overlay {
            Some(overlay) => root.child(div().absolute().top_0().left_0().size_full().child(overlay.clone())),
            None => root,
        }
    }
}

fn open_harness(cx: &mut TestAppContext) -> (gpui_kit::AnyWindowHandle, Entity<Harness>) {
    cx.update(gpui_kit::init);
    // The harness's Host runs real fs I/O on a leaked Tokio runtime
    // (fs_read_dir's spawn_blocking); its completion wakes foreground tasks
    // from that foreign thread. allow_parking is the scheduler's sanctioned
    // mode for deterministic tests that also touch real I/O (assert_correct_thread
    // early-returns while it is set), without it every fetch panics as
    // non-deterministic.
    cx.update(|cx| cx.background_executor().allow_parking());
    let tmp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    // The integration test cannot import the crate-private #[cfg(test)]
    // TestHost, so this is the minimal runtime-thread host build (the
    // HostHandle::new thread body minus the events half). The runtime is
    // deliberately leaked (the same DECISION-1 leak as the boot path) and
    // dies with the process; the harness owns the tempdir, so Drop
    // removes it (best-effort while the parked thread holds files open).
    let host = {
        let (done_tx, done_rx) = std::sync::mpsc::channel::<ide_core::IdeResult<Arc<Host>>>();
        let base_for_thread = base.clone();
        let handle = std::thread::Builder::new()
            .name("overlay-focus-host".into())
            .spawn(move || {
                let worker_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 8);
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(worker_threads)
                    .max_blocking_threads(32)
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                // block_on below never returns (`pending().await` parks the
                // thread), so the runtime lives for the process lifetime —
                // the leak is structural, no forget needed.
                runtime.block_on(async move {
                    let (config_dir, data_dir) = (base_for_thread.join("config"), base_for_thread.join("data"));
                    for dir in [&config_dir, &data_dir] {
                        std::fs::create_dir_all(dir).unwrap();
                    }
                    let languages = Arc::new(LanguageRegistry::load(Some(&config_dir.join("languages"))).unwrap());
                    let host = Arc::new(Host::new(HostConfig {
                        config_dir,
                        local_data_dir: data_dir.clone(),
                        data_dir,
                        languages,
                        syntax: Arc::default(),
                        sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
                        owner: |w| w,
                        runtime: tokio::runtime::Handle::current(),
                        project_environment: false,
                    }));
                    let _ = done_tx.send(Ok(host.clone()));
                    std::future::pending::<()>().await;
                })
            })
            .unwrap();
        let host = done_rx.recv().unwrap().unwrap();
        let _ = handle;
        host
    };
    let snapshot = ProjectSnapshot { name: "t".into(), root: base.clone(), trusted: true, unity: false, unreal: false };
    std::fs::write(base.join("zeta.rs"), "fn main() {}").unwrap();
    std::fs::create_dir_all(base.join("alpha")).unwrap();
    let (window, harness) = cx.update(|cx| {
        ide_gpui::platform::theme::init(
            cx,
            ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
        );
        // The tree's render reads the catalog global for its labels (tx
        // sweep: tree); install it like boot does or the first render
        // panics on the missing global. A failed load still installs an
        // empty catalog, so the ignore is boot's warn-only shape.
        let _ = ide_gpui::platform::i18n::init(
            cx,
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
            None,
            "en",
        );
        // The tree reads the backend through the ipc global (boot path does
        // this in main); install the harness's host the same way or the
        // first `fetch` panics on the missing global.
        ide_gpui::platform::ipc::set_host(cx, host.clone());
        let bounds = Bounds { origin: Default::default(), size: size(px(800.), px(600.)) };
        let (window, content) = gpui_kit::open_window(
            WindowOptions { window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)), ..Default::default() },
            cx,
            |_window, cx| {
                cx.new(|cx| {
                    let tree = cx.new(|cx| ProjectTree::new(snapshot, cx));
                    Harness { tmp, tree, overlay: None }
                })
            },
        )
        .unwrap();
        (window, content)
    });
    (window, harness)
}

#[gpui_kit::test]
fn escape_close_refocuses_tree_and_down_selects(cx: &mut TestAppContext) {
    let (window, harness) = open_harness(cx);
    // Open the overlay the shell's way: create it, subscribe, focus its input.
    cx.update_window(window, |_, window, cx| {
        harness.update(cx, |h, cx| {
            let overlay = cx.new(|cx| Overlay::new(window, cx));
            cx.subscribe_in(&overlay, window, |h, _, event: &OverlayEvent, window, cx| match event {
                OverlayEvent::Closed => h.close_overlay(window, cx),
            })
            .detach();
            let input = overlay.read(cx).input.clone();
            input.update(cx, |state, cx| state.focus(window, cx));
            h.overlay = Some(overlay);
            cx.notify();
        })
    })
    .unwrap();

    let input_focus = cx
        .update_window(window, |_, _window, cx| {
            harness.read(cx).overlay.as_ref().unwrap().read(cx).input.read(cx).focus_handle(cx)
        })
        .unwrap();
    cx.update_window(window, |_, window, cx| {
        input_focus.focus(window, cx);
        window.draw(cx).clear(cx);
    })
    .unwrap();
    assert!(cx.update_window(window, |_, window, _cx| input_focus.is_focused(window)).unwrap());

    // Escape closes the overlay; the harness refocuses the tree.
    cx.update_window(window, |_, window, cx| {
        window.press("escape", cx);
    })
    .unwrap();
    let overlay_open = cx.update_window(window, |_, _window, cx| harness.read(cx).overlay.is_some()).unwrap();
    assert!(!overlay_open);
    let tree_focus =
        cx.update_window(window, |_, _window, cx| harness.read(cx).tree.read(cx).focus_handle().clone()).unwrap();
    let focused = cx
        .update_window(window, |_, window, cx| {
            let f = window.focused(cx);
            window.draw(cx).clear(cx);
            f
        })
        .unwrap();
    assert_eq!(focused, Some(tree_focus));

    // Down on the tree selects the first row (step_selection from None).
    cx.update_window(window, |_, window, cx| {
        window.press("down", cx);
    })
    .unwrap();
    let selected = cx
        .update_window(window, |_, _window, cx| harness.read(cx).tree.read(cx).selected().map(PathBuf::from))
        .unwrap();
    assert!(selected.is_some(), "down after Escape-close must select a tree row");
}
