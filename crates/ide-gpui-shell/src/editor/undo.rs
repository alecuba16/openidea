//! Undo/redo over the shell editor (CM6 history parity, verified rather
//! than reimplemented): the history is the kit's own — gpui-base's
//! `UndoManager` keeps up to 1000 transactions (undo_manager.rs:6), each
//! recording the selections before and after it so undo and redo land
//! the caret where it stood (undo_manager.rs:189-237), and a new edit
//! clears the redo stack (push_batch, undo_manager.rs:189). The TS side
//! configures CM6's `history()` with defaults everywhere
//! (src/editor/core/cm/setup.ts:426): minDepth 100 / maxDepth 500, so
//! the kit's 1000 is never shallower than the 500 it replaces.
//! CM6's `newGroupDelay` (500 ms of typing coalesces into one undo
//! step) is approximated by the kit's adjacency-and-intent coalescing
//! instead: adjacent same-intent batches merge, IME and atomic edits
//! break the run (undo_manager.rs:189-213). Two divergences stay
//! vendor-side, reported here rather than patched:
//! 1. No time-based split: the kit never starts a new group on a pause, so
//!    typing that pauses mid-word undoes as one step (CM6 would give one
//!    step per ~500 ms). `UndoManager` is `pub(crate)` with no shell-level
//!    seam to split merged transactions, so a port-side timer cannot reach
//!    it; the fix belongs in gpui-base's `push_batch` as a timestamp check
//!    (the timer pattern already exists in its undo_history.rs) and is
//!    filed upstream.
//! 2. No `sharedHistory` counterpart: TS's `sharedHistory` is the app's
//!    own attachment/slot history-routing flag (attachment.ts:56,
//!    slot.ts:131-174 `historyTarget`), not a CM6 grouping option; it
//!    moves to the attachment-feature parity list, not this contract file.
//!
//! These tests pin the contract through the public surface: real
//! keybindings dispatched at a focused editor, so the render-time
//! action wiring (state.rs:5678) and the undo manager are exercised
//! exactly as a user hits ⌘Z.

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::{Editor, EditorState};
    use gpui_kit::prelude::*;
    use gpui_kit::{AnyWindowHandle, Bounds, Entity, Window, WindowBounds, WindowOptions, div, px, size};

    /// Renders a real editor, because the undo/redo action listeners are
    /// attached to the element at render time (state.rs:5678-5693).
    struct EditorRoot(Entity<EditorState>);

    impl Render for EditorRoot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(Editor::new(&self.0))
        }
    }

    fn open_editor(cx: &mut gpui_kit::TestAppContext) -> (AnyWindowHandle, Entity<EditorState>) {
        let mut editor: Option<Entity<EditorState>> = None;
        let mut window: Option<AnyWindowHandle> = None;
        cx.update(|cx| {
            gpui_kit::init(cx);
            let bounds = Bounds { origin: Default::default(), size: size(px(400.), px(300.)) };
            let (w, _root) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                cx,
                |window, cx| {
                    let state = cx.new(|cx| EditorState::new(window, cx));
                    editor = Some(state.clone());
                    cx.new(|_| EditorRoot(state))
                },
            )
            .unwrap();
            window = Some(w);
        });
        (window.unwrap(), editor.unwrap())
    }

    /// Dispatches keystrokes at the window's focused element, the way a
    /// user types.
    fn keystrokes(window: AnyWindowHandle, cx: &mut gpui_kit::TestAppContext, keys: &str) {
        let cx = &mut gpui_kit::VisualTestContext::from_window(window, cx);
        cx.simulate_keystrokes(keys);
    }

    /// Dispatches the input undo/redo actions the way the platform keymap
    /// does. The `cmd`-prefixed keystrokes those keymaps use on macOS are not
    /// bound on other platforms, so tests go through the action and exercise
    /// the same render-time `on_action` wiring (state.rs:5678).
    fn undo(window: AnyWindowHandle, cx: &mut gpui_kit::TestAppContext) {
        cx.update_window(window, |_, window, cx| window.dispatch_action(Box::new(gpui_kit::base::input::Undo), cx))
            .unwrap();
    }

    fn redo(window: AnyWindowHandle, cx: &mut gpui_kit::TestAppContext) {
        cx.update_window(window, |_, window, cx| window.dispatch_action(Box::new(gpui_kit::base::input::Redo), cx))
            .unwrap();
    }

    fn undo_times(window: AnyWindowHandle, cx: &mut gpui_kit::TestAppContext, times: usize) {
        for _ in 0..times {
            undo(window, cx);
        }
    }

    #[gpui_kit::test]
    fn undo_restores_text_and_the_caret(cx: &mut gpui_kit::TestAppContext) {
        let (window, editor) = open_editor(cx);
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |state, cx| state.focus(window, cx));
        })
        .unwrap();
        // One typing burst coalesces into one transaction, so a single ⌘Z
        // takes the whole word back and lands the caret where it started.
        keystrokes(window, cx, "h i");
        cx.update_window(window, |_, _, cx| {
            editor.update(cx, |state, _| assert_eq!(state.value().as_ref(), "hi"));
        })
        .unwrap();
        undo(window, cx);
        cx.update_window(window, |_, _, cx| {
            editor.update(cx, |state, _| {
                assert_eq!(state.value().as_ref(), "");
                assert_eq!(state.cursor(), 0);
                assert_eq!(state.selected_range(), 0..0);
            });
        })
        .unwrap();
        redo(window, cx);
        cx.update_window(window, |_, _, cx| {
            // Redo puts the caret back after the restored word.
            editor.update(cx, |state, _| {
                assert_eq!(state.value().as_ref(), "hi");
                assert_eq!(state.cursor(), 2);
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn an_edit_after_undo_clears_the_redo_stack(cx: &mut gpui_kit::TestAppContext) {
        let (window, editor) = open_editor(cx);
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |state, cx| state.focus(window, cx));
        })
        .unwrap();
        keystrokes(window, cx, "a");
        undo(window, cx);
        keystrokes(window, cx, "b");
        redo(window, cx);
        cx.update_window(window, |_, _, cx| {
            // The redo of "a" was dropped when "b" was typed; the redo
            // keystroke finds an empty stack and changes nothing.
            editor.update(cx, |state, _| assert_eq!(state.value().as_ref(), "b"));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn undo_depth_keeps_a_thousand_transactions(cx: &mut gpui_kit::TestAppContext) {
        let (window, editor) = open_editor(cx);
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |state, cx| state.focus(window, cx));
        })
        .unwrap();
        // 1001 non-adjacent single-character edits, so no two batches
        // coalesce and each lands as its own transaction: alternate
        // inserting at the start and the end of the buffer.
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |state, cx| {
                for i in 0..1001 {
                    let len = state.value().len();
                    let at = if i % 2 == 0 { len } else { 0 };
                    state.set_selected_range(at..at, cx);
                    state.insert("x", window, cx);
                }
            });
        })
        .unwrap();
        // CM6's default maxDepth is 500; the kit keeps 1000, so undoing
        // a thousand times leaves exactly the oldest surviving edit.
        undo_times(window, cx, 1000);
        cx.update_window(window, |_, _, cx| {
            editor.update(cx, |state, _| {
                let text = state.value().to_string();
                assert_eq!(text, "x", "exactly the oldest transaction survives");
            });
        })
        .unwrap();
    }
}
