//! IME composition over the shell editor (imeCommit.ts parity, verified
//! rather than reimplemented): the marked-text protocol is the kit's own —
//! gpui-base `InputBaseState` implements `EntityInputHandler` end to end
//! (marked_text_range / replace_and_mark_text_in_range / unmark_text /
//! bounds_for_range, state.rs:4971), the element registers the handler
//! with the window (element.rs:4568 window.handle_input) and paints the
//! preedit underline (split_run_for_ime_underline, element.rs:5122), so
//! CJK preedit, candidate placement and commit arrive without shell code.
//! The TS half (cm/imeCommit.ts + platform/ime.ts) exists to repair
//! browser DOM artifacts (syllable-space commits, isComposing key leaks)
//! that the native protocol cannot produce.
//!
//! This module pins the contract the shell relies on: a composition
//! driven through the same `EntityInputHandler` calls the platform makes
//! lands committed with the marked range cleared, preedits do not leak
//! edit batches to DocSync, and a cancel restores the buffer.

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::{EditorState, InputEditsEvent};
    use gpui_kit::gpui::EntityInputHandler as _;
    use gpui_kit::prelude::*;
    use gpui_kit::{AnyWindowHandle, Bounds, Entity, Window, WindowBounds, WindowOptions, px, size};

    /// Drives one composition through the protocol the platform uses:
    /// mark-with-replacement for each preedit update, plain replacement
    /// for the commit, unmark last.
    fn compose(
        state: &mut EditorState,
        window: &mut Window,
        cx: &mut Context<EditorState>,
        preedits: &[&str],
        commit: &str,
    ) {
        for preedit in preedits {
            let end = preedit.encode_utf16().count();
            state.replace_and_mark_text_in_range(None, preedit, Some(end..end), window, cx);
        }
        state.replace_text_in_range(None, commit, window, cx);
        state.unmark_text(window, cx);
    }

    /// Cancels a composition the way the platform does: a marked-range
    /// replacement with the empty string, which resets the cursor and
    /// clears the mark. (`unmark_text` alone keeps the preedit as
    /// committed text, the Android-keyboard path.)
    fn cancel(state: &mut EditorState, window: &mut Window, cx: &mut Context<EditorState>) {
        state.replace_and_mark_text_in_range(None, "", None, window, cx);
    }

    fn open_editor(cx: &mut gpui_kit::TestAppContext) -> (AnyWindowHandle, Entity<EditorState>) {
        let mut editor: Option<Entity<EditorState>> = None;
        let mut window: Option<AnyWindowHandle> = None;
        cx.update(|cx| {
            gpui_kit::init(cx);
            let bounds = Bounds { origin: Default::default(), size: size(px(400.), px(300.)) };
            let (w, state) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                cx,
                |window, cx| cx.new(|cx| EditorState::new(window, cx)),
            )
            .unwrap();
            window = Some(w);
            editor = Some(state);
        });
        (window.unwrap(), editor.unwrap())
    }

    #[gpui_kit::test]
    fn pinyin_preedit_and_commit_lands_committed(cx: &mut gpui_kit::TestAppContext) {
        let (window, editor) = open_editor(cx);
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |state, cx| {
                compose(state, window, cx, &["n", "ni", "nihao"], "你好");
                assert_eq!(state.value().as_ref(), "你好");
                assert!(state.marked_text_range(window, cx).is_none());
                assert!(!state.is_composing());
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn a_commit_is_one_edit_batch_for_the_doc_sync(cx: &mut gpui_kit::TestAppContext) {
        let (window, editor) = open_editor(cx);
        let batches = std::rc::Rc::new(std::cell::RefCell::new(0));
        cx.update_window(window, |_, window, cx| {
            let seen = batches.clone();
            cx.subscribe(&editor, move |_, _: &InputEditsEvent, _| {
                *seen.borrow_mut() += 1;
            })
            .detach();
            editor.update(cx, |state, cx| {
                compose(state, window, cx, &["ko", "kon", "nihao"], "你好");
            });
        })
        .unwrap();
        // Preedit updates mark text without emitting; the committed
        // composition feeds DocSync exactly one batch, whose edit spans
        // the preedit snapshot so the buffer diff stays whole-text.
        cx.update_window(window, |_, _, cx| {
            assert_eq!(*batches.borrow(), 1);
            editor.read_with(cx, |state, _| assert_eq!(state.value().as_ref(), "你好"));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn canceled_preedit_leaves_the_buffer_untouched(cx: &mut gpui_kit::TestAppContext) {
        let (window, editor) = open_editor(cx);
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |state, cx| {
                state.insert("a", window, cx);
                state.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
                assert_eq!(state.value().as_ref(), "ani");
                cancel(state, window, cx);
                assert_eq!(state.value().as_ref(), "a");
                assert!(state.marked_text_range(window, cx).is_none());
            });
        })
        .unwrap();
    }
}
