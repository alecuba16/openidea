//! Multi-caret mouse gestures (multiCaret.ts): alt+shift+click toggles a
//! caret at the click point, the `editor.addOrRemoveCaret` binding
//! (Alt+Shift+Button1 in every shipped preset).
//!
//! The kit (gpui-base state.rs:2996-3007) already owns a click-to-add
//! gesture, but its modifier split is inverted for this port: bare alt adds
//! a caret and alt+shift starts a columnar block, while the TS preset binds
//! add/remove-caret to alt+shift and leaves rectangular drag to
//! `editor.createRectangularSelectionOnMouseDrag` (parked, wave-7 kit
//! review). This module intercepts the pane's mouse-down in the CAPTURE
//! phase — before the kit's own handler sees the press — and resolves the
//! gesture against the live binding table exactly like the TS
//! `isAddCaretGesture` (`bindingsFor("editor.addOrRemoveCaret")`).
//!
//! State math (toggleCaret, multiCaret.ts:8-17) is pure and unit-tested
//! here; the pane wiring (the capture handler on the editor element) is a
//! mod.rs hookpoint spec rhino applies — the same freeze the alt-click
//! gesture lived under in the plan's S8 notes.

use ide_gpui::platform::keymap::{Binding, Modifier, MouseAction, Stroke};
use ide_gpui::platform::keymaps;

/// The action id whose preset bindings drive the gesture, TS-verbatim
/// (actions.ts:1485).
pub const ADD_OR_REMOVE_CARET: &str = "editor.addOrRemoveCaret";

/// The action's bindings under a preset (`bindingsFor`; `BindingTable`
/// keeps its per-action lists private, so the pane feeds this to the
/// gesture check). All three shipped presets bind `Alt+Shift+Button1`.
pub fn add_caret_bindings(preset: &str) -> Vec<Binding> {
    keymaps::bindings(preset)
        .into_iter()
        .find(|(id, _)| id == ADD_OR_REMOVE_CARET)
        .map(|(_, bindings)| bindings)
        .unwrap_or_default()
}

/// Whether a mouse press matches one of the action's bindings, the port of
/// multiCaret.ts's `isAddCaretGesture`: left button, and the press's
/// modifiers exactly equal to a bound stroke's modifiers. The preset binds
/// `Alt+Shift+Button1`; the binding table decides, not a hardcoded chord,
/// so a preset that binds nothing turns the gesture off for free.
pub fn is_add_caret_gesture(button: u32, ctrl: bool, alt: bool, shift: bool, meta: bool, bindings: &[Binding]) -> bool {
    if button != 1 {
        return false;
    }
    let mods = held_modifiers(ctrl, alt, shift, meta);
    bindings.iter().any(|binding| binding_matches(binding, &mods))
}

/// A binding matches when it is a single mouse stroke on the same button
/// with exactly the held modifiers (`mouseStrokeOf` + `normalizeBinding`
/// equality, keymap.ts's stroke compare).
fn binding_matches(binding: &Binding, held: &[Modifier]) -> bool {
    let Binding::Sequence(strokes) = binding else { return false };
    match strokes.as_slice() {
        [Stroke::Mouse { mods, action: MouseAction::Button(button) }] => *button == 1 && same_mods(mods, held),
        _ => false,
    }
}

/// The four modifiers a press carries, in the parser's canonical order
/// (`MOD_ORDER`'s filter of what is held).
fn held_modifiers(ctrl: bool, alt: bool, shift: bool, meta: bool) -> Vec<Modifier> {
    let mut mods = Vec::new();
    if ctrl {
        mods.push(Modifier::Ctrl);
    }
    if alt {
        mods.push(Modifier::Alt);
    }
    if shift {
        mods.push(Modifier::Shift);
    }
    if meta {
        mods.push(Modifier::Meta);
    }
    mods
}

/// Set equality ignoring order (both sides already deduplicated by
/// construction).
fn same_mods(a: &[Modifier], b: &[Modifier]) -> bool {
    a.len() == b.len() && a.iter().all(|m| b.contains(m))
}

/// One caret/selection of the toggle model: byte offsets on the buffer,
/// the coordinates the kit's selections carry (`start..end`, collapsed
/// when equal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start: usize,
    pub end: usize,
}

impl Selection {
    fn is_collapsed(self) -> bool {
        self.start == self.end
    }
}

/// The selection after an add-or-remove click at `offset`
/// (toggleCaret, multiCaret.ts:8-17):
///
/// - A click exactly on an existing collapsed caret removes it (unless it
///   is the last one left, which stays — a buffer always has one).
/// - Any other click adds a collapsed caret at `offset`.
///
/// The returned list keeps the active (last) selection last; the kit's
/// `add_selection` performs the add on the real state, and a removal is
/// the pane re-setting the reduced selection list through the kit's
/// `set_selected_range`-family — the mod.rs spec spells that hop.
pub fn toggle_caret(selections: &[Selection], offset: usize) -> Vec<Selection> {
    let hit = selections.iter().position(|s| s.is_collapsed() && s.start == offset);
    match hit {
        // A hit with more than one range removes; the only caret left is a
        // plain move, which the pane performs as a normal click (the kit's
        // own handler), not a removal to nothing.
        Some(hit) if selections.len() > 1 => {
            let mut next = selections.to_vec();
            next.remove(hit);
            next
        }
        // The last caret at the offset stays as-is: pushing a duplicate or
        // removing to nothing would both corrupt the selection list.
        Some(_) => selections.to_vec(),
        None => {
            let mut next = selections.to_vec();
            next.push(Selection { start: offset, end: offset });
            next
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_gpui::platform::keymap::parse_binding;

    fn alt_shift_button1() -> Binding {
        parse_binding("Alt+Shift+Button1").unwrap()
    }

    #[test]
    fn gesture_matches_the_preset_binding_modifiers() {
        let bindings = vec![alt_shift_button1()];
        // The intellij-macos gesture: alt+shift+left.
        assert!(is_add_caret_gesture(1, false, true, true, false, &bindings));
        // Missing or extra modifiers do not match.
        assert!(!is_add_caret_gesture(1, false, true, false, false, &bindings));
        assert!(!is_add_caret_gesture(1, false, false, true, false, &bindings));
        assert!(!is_add_caret_gesture(1, true, true, true, false, &bindings));
        assert!(!is_add_caret_gesture(1, false, true, true, true, &bindings));
        // Not the left button.
        assert!(!is_add_caret_gesture(2, false, true, true, false, &bindings));
    }

    #[test]
    fn an_unbound_action_disables_the_gesture() {
        // A preset with no binding for the action (or an override removing
        // it): nothing matches, the kit keeps its own click behaviour.
        assert!(!is_add_caret_gesture(1, false, true, true, false, &[]));
    }

    #[test]
    fn the_preset_table_carries_the_gesture_chord() {
        for preset in ["intellij-macos", "intellij-windows", "vscode-macos"] {
            let bindings = add_caret_bindings(preset);
            assert!(
                is_add_caret_gesture(1, false, true, true, false, &bindings),
                "{preset} must keep Alt+Shift+Button1 bound to add-or-remove-caret"
            );
        }
    }

    #[test]
    fn toggle_removes_a_caret_it_lands_on() {
        let selections = [Selection { start: 0, end: 0 }, Selection { start: 4, end: 4 }];
        // Click on the second caret: it goes, the first stays.
        assert_eq!(toggle_caret(&selections, 4), vec![Selection { start: 0, end: 0 }]);
        // Click on the first: it goes too, the active one stays.
        assert_eq!(toggle_caret(&selections, 0), vec![Selection { start: 4, end: 4 }]);
    }

    #[test]
    fn the_last_caret_stays() {
        let selections = [Selection { start: 2, end: 2 }];
        // multiCaret.ts: a hit with more than one range removes; the only
        // caret left is a plain move, which the pane performs as a normal
        // click (the kit's own handler), not a removal to nothing.
        assert_eq!(toggle_caret(&selections, 2), vec![Selection { start: 2, end: 2 }]);
    }

    #[test]
    fn toggle_adds_a_caret_elsewhere() {
        let selections = [Selection { start: 0, end: 0 }];
        assert_eq!(toggle_caret(&selections, 8), vec![Selection { start: 0, end: 0 }, Selection { start: 8, end: 8 }]);
        // A second click on the same new offset removes it again.
        let two = toggle_caret(&selections, 8);
        assert_eq!(toggle_caret(&two, 8), vec![Selection { start: 0, end: 0 }]);
    }

    #[test]
    fn a_click_inside_a_selection_adds_not_removes() {
        // toggleCaret only removes COLLIDED CARETS; a click inside a ranged
        // selection adds (the TS hit test needs r.empty).
        let selections = [Selection { start: 0, end: 10 }];
        assert_eq!(toggle_caret(&selections, 5), vec![Selection { start: 0, end: 10 }, Selection { start: 5, end: 5 }]);
    }
}
