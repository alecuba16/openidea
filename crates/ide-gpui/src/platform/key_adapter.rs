//! The shell adapter of the keyboard dispatcher (the D1 row of the wave-3
//! divergence ledger): real GPUI `KeyDownEvent`s into
//! [`KeyDispatcher::dispatch_key`], `Outcome` back into propagation control.
//!
//! Inertness (wave-3 risk: no double-routing): nothing here runs until the
//! shell root calls [`attach`] on its root element AND [`enable`] was called;
//! until then every handler returns without touching state or propagation, so
//! the shell's local `on_key_down` chains behave byte-identically. The flip
//! onto dispatched actions is wave-3's shell migration, not this module's.
//!
//! The stroke half implemented here is the `e.key`/modifier slice
//! (`strokeOf`'s `key` argument, keymap.ts:444-466); the physical-`code`
//! resolution (AZERTY punctuation, Alt-held letters, digits/numpad/F-keys)
//! is D2 and stays unwired: GPUI keystrokes carry the layout character, not
//! a `KeyboardEvent.code`, so the D2 fix needs platform-level `code`
//! plumbing first.

use super::actions::ActionRegistry;
use super::context::{ContextKeys, LiveContext, get_context};
use super::dispatch::{BindingTable, KeyDispatcher, KeyInput, Outcome};
use gpui_kit::{App, InteractiveElement, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// F-keys carry their preset spelling (`F1`…`F12`, keymap.ts:421) while
/// GPUI spells them lowercase.
fn f_key_name(gpui: &str) -> Option<String> {
    let rest = gpui.strip_prefix('f')?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if rest.parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) { Some(format!("F{rest}")) } else { None }
}

/// The GPUI key spellings → the TS names `strokeOf`/presets use
/// (`CODE_NAMES` and `e.key` values, keymap.ts:400-425; presets spell
/// `Escape`, `Enter`, `Up`, `PageUp`, `F1`…).
fn ts_key_name(gpui: &str) -> String {
    match gpui {
        "escape" => "Escape",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "space" => "Space",
        // GPUI's Mac modifier names; `platform` is the TS `Meta` (⌘).
        "shift" => "Shift",
        "control" => "Control",
        "alt" => "Alt",
        "platform" => "Meta",
        // No TS counterpart; never matches a binding, so it passes through.
        "function" => "Function",
        other => return f_key_name(other).unwrap_or_else(|| other.to_string()),
    }
    .to_string()
}

/// A GPUI keystroke → the dispatcher's [`KeyInput`] (the `strokeOf` input of
/// keymap.ts:444, the half the bridge owns). Single characters go verbatim:
/// `stroke_of` uppercases letters, digits and punctuation already match their
/// preset tokens.
pub fn key_input(keystroke: &Keystroke) -> KeyInput {
    let m: &Modifiers = &keystroke.modifiers;
    KeyInput::new(&ts_key_name(&keystroke.key), m.control, m.alt, m.shift, m.platform)
}

/// Per-process dispatcher state: one backend window per port process
/// (window.rs), so one [`KeyDispatcher`] serves every GPUI window.
/// The shell's post-dispatch wake (executeAction's React re-render,
/// actions.ts run through zustand's set): see [`KeymapGlobal::wake`].
pub type WakeFn = Box<dyn Fn(&mut App) + Send + Sync>;

pub struct KeymapGlobal {
    dispatcher: Mutex<KeyDispatcher>,
    live: Arc<LiveContext>,
    enabled: AtomicBool,
    /// A keystroke that only enqueues a shell intent must still schedule the
    /// drain render in the same tick, or the intent waits on an unrelated
    /// repaint. Set by the shell at boot; None in tests (nothing to wake).
    wake: Mutex<Option<WakeFn>>,
}

impl gpui_kit::Global for KeymapGlobal {}

/// Install the post-dispatch wake: called with `&mut App` right after an
/// action executes from a keystroke. The shell passes a closure that
/// notifies its entity.
pub fn set_wake(cx: &mut App, wake: Option<WakeFn>) {
    if let Some(g) = cx.try_global::<KeymapGlobal>() {
        *g.wake.lock() = wake;
    }
}

/// Run the shell's post-dispatch wake once, after an executed action.
fn wake_dispatched(cx: &mut App) {
    if let Some(wake) = cx.try_global::<KeymapGlobal>().and_then(|g| g.wake.lock().take()) {
        wake(cx);
        if let Some(g) = cx.try_global::<KeymapGlobal>() {
            *g.wake.lock() = Some(wake);
        }
    }
}

/// Installs the dispatcher (its binding table) and the live context the
/// shell publishes `when`-clause facts into. Inert until [`enable`].
pub fn init(cx: &mut App, table: BindingTable) {
    cx.set_global(KeymapGlobal {
        dispatcher: Mutex::new(KeyDispatcher::new(table)),
        live: Arc::new(LiveContext::default()),
        enabled: AtomicBool::new(false),
        wake: Mutex::new(None),
    });
}

/// The live context shared with the shell (its `useContextKeys` holder,
/// context.ts:15): publish `editorTextFocus` and friends here.
pub fn live(cx: &App) -> Option<Arc<LiveContext>> {
    cx.try_global::<KeymapGlobal>().map(|g| g.live.clone())
}

/// Flips dispatch on. Wave-3's root migration calls this once the shell's
/// actions are registered; until then every key passes through untouched.
pub fn enable(cx: &App) {
    if let Some(g) = cx.try_global::<KeymapGlobal>() {
        g.enabled.store(true, Ordering::SeqCst);
    }
}

/// Flips dispatch off (a shortcut recorder's inverse, or tests).
pub fn disable(cx: &App) {
    if let Some(g) = cx.try_global::<KeymapGlobal>() {
        g.enabled.store(false, Ordering::SeqCst);
    }
}

/// Runs `f` against the live dispatcher through its lock (the runner's
/// `preset_switch`/`dispatch_suspend` reach, the same try_global pattern as
/// `live`/`enable`). The closure gets `&mut KeyDispatcher` because
/// `set_table` swaps in place; the lock serializes against `key_down`.
/// `None` when the keymap was never initialized (the runner's honest
/// "no live dispatcher" diagnostic).
pub fn with_dispatcher<T>(cx: &App, f: impl FnOnce(&mut KeyDispatcher) -> T) -> Option<T> {
    cx.try_global::<KeymapGlobal>().map(|g| f(&mut g.dispatcher.lock()))
}

/// Runs `f` against the live context (the runner's `expect_context` read,
/// the same resolution path a binding's when-clause takes: snapshot then
/// `get_context`). The closure receives the [`LiveContext`] itself so
/// `snapshot()` sees the publishers' latest facts. `None` when the keymap
/// was never initialized.
///
/// Matching contract: the caller's comparison is exact-kind —
/// `Bool(true)` matches only a published `Bool(true)`, never `Num(1.0)`
/// or `Str("true")`; `Absent` matches a missing key only. That mirrors
/// `get_context`'s `Option<&ContextValue>` shape, which keeps the type the
/// publisher set (context.rs:47-51): the arm compares `Option<&ContextValue>`
/// pairs, it does not truthy-coerce like a `when` clause's bare key.
pub fn with_context<T>(cx: &App, f: impl FnOnce(&LiveContext) -> T) -> Option<T> {
    cx.try_global::<KeymapGlobal>().map(|g| f(&g.live))
}

/// The `onKeyDown` capture listener of `installKeyboardDispatcher`
/// (keymap.ts:966-1085, capture at :1200-1209): feed every keydown; a
/// consumed outcome stops propagation so the shell's own handlers never see
/// the key, a pass-through leaves the bubble alone (wave-3 analysis §4's
/// rule: a bare Escape still reaches the find strip).
pub fn key_down(event: &KeyDownEvent, cx: &mut App) {
    let Some(g) = cx.try_global::<KeymapGlobal>() else { return };
    if !g.enabled.load(Ordering::SeqCst) {
        return;
    }
    // The keymap.ts:980-995 gate run (IME unconditional, AltGr outside
    // chords); a filtered key passes through untouched, like an unmatched
    // stroke, so the text surface receives it as typing.
    {
        let dispatcher = g.dispatcher.lock();
        if is_filtered(event, &dispatcher) {
            return;
        }
    }
    let Some(registry) = cx.try_global::<ActionRegistry>() else { return };
    let ctx: ContextKeys = g.live.snapshot();
    // D4, `whenContextForKey` (keymap.ts:706-712): `when` clauses see the
    // focus-adjusted context; the raw `ctx` keeps `keyWhen` and the D3 gate.
    let editor_focus = get_context(&ctx, "editorTextFocus").is_some_and(|v| v.truthy());
    let when_ctx = g.live.when_context_for_key(editor_focus);
    let input = key_input(&event.keystroke);
    let outcome = g.dispatcher.lock().dispatch_key_with(&input, registry, &ctx, &when_ctx, event.is_held);
    if !matches!(outcome, Outcome::PassThrough) {
        // An executed action may only enqueue a shell intent (the drain at
        // render): wake the shell so the intent renders in this tick, the
        // way executeAction's store update re-renders React at once.
        if matches!(outcome, Outcome::Executed(_)) {
            wake_dispatched(cx);
        }
        cx.stop_propagation();
    }
}

/// The `onKeyUp` half (keymap.ts:1087-1095): completes a `Mod Mod` gesture.
/// Both dispatch filters apply here too: an IME keystroke releasing is part
/// of the composition, and a keyup never routes bindings anyway.
pub fn key_up(event: &KeyUpEvent, cx: &mut App) {
    let Some(g) = cx.try_global::<KeymapGlobal>() else { return };
    if !g.enabled.load(Ordering::SeqCst) {
        return;
    }
    if event.keystroke.is_ime_in_progress() {
        return;
    }
    let Some(registry) = cx.try_global::<ActionRegistry>() else { return };
    let ctx: ContextKeys = g.live.snapshot();
    let input = key_input(&event.keystroke);
    // The gesture ran its action or found none; either way the keyup of a
    // bare modifier is never a binding, so propagation is left alone.
    let ran = g.dispatcher.lock().key_up(&input, registry, &ctx);
    if ran.is_some() {
        wake_dispatched(cx);
    }
}

/// D7, the IME filter: a keystroke that leaves the input method composing
/// (`Keystroke::is_ime_in_progress`, gpui-fast platform/keystroke.rs:256 —
/// printable key with no `key_char` and no modifiers) never reaches the
/// dispatcher. TS's gate is `isImeKey` (ime.ts:7-9: `isComposing || keyCode
/// 229`); gpui's signal is computed from the keystroke itself and covers the
/// WebKit case ime.ts documents (the commit-Enter arrives with isComposing
/// already false, which keyCode 229 patches over — gpui instead reports the
/// printable-key-no-key_char shape), so the mapping is `is_ime_in_progress`
/// standing in for both clauses (dispatch-behaviour.md criterion 14).
pub fn is_ime_filtered(keystroke: &Keystroke) -> bool {
    keystroke.is_ime_in_progress()
}

/// D6, the AltGr filter (`isAltGrTyping`, keymap.ts:735-746, consulted at
/// :989 only outside a pending chord): gpui-fast flags the same events on
/// `KeyDownEvent.prefer_character_input` (interactive.rs:34, "modifiers are
/// significant for character input", e.g. AltGr on Windows) — the layout
/// character, not the Ctrl+Alt chord, is the user's input, so the key routes
/// to the text surface and the dispatcher never sees it as a binding.
pub fn is_alt_gr_typing(event: &KeyDownEvent, dispatcher_chord_pending: bool) -> bool {
    event.prefer_character_input && !dispatcher_chord_pending
}

/// The complete TS pre-dispatch gate sequence of keymap.ts:980-995, in TS
/// order: IME first (unconditional), then AltGr (chord-gated). Both return
/// `true` when the key must not reach the binding lookup at all.
fn is_filtered(event: &KeyDownEvent, dispatcher: &KeyDispatcher) -> bool {
    if is_ime_filtered(&event.keystroke) {
        return true;
    }
    is_alt_gr_typing(event, dispatcher.chord_pending())
}

/// Wires [`key_down`]/[`key_up`] onto the shell's root element as capture
/// listeners, the GPUI form of the document-level capture of
/// `installKeyboardDispatcher` (keymap.ts:1200-1209): the dispatcher sees
/// every key before the shell's subtree handlers, exactly as the TS capture
/// listeners run before the panes' own handlers. Byte-identical while
/// disabled: both handlers return before any state or propagation changes.
///
/// Call once, on the root `div()` of the window's render, before the shell's
/// own `on_key_down`/`on_key_up` chains: capture listeners run first, and a
/// consumed key then stops the bubble before those chains see it.
pub fn attach<E: InteractiveElement>(element: E) -> E {
    element
        .capture_key_down(|event, _window, cx| key_down(event, cx))
        .capture_key_up(|event, _window, cx| key_up(event, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::dispatch::stroke_of;
    use crate::platform::keymap::{Key, Modifier, Stroke};

    fn keystroke(key: &str, control: bool, alt: bool, shift: bool, platform: bool) -> Keystroke {
        Keystroke {
            modifiers: Modifiers { control, alt, shift, platform, function: false },
            key: key.to_string(),
            key_char: None,
        }
    }

    #[test]
    fn gpui_names_map_to_the_ts_spellings() {
        assert_eq!(ts_key_name("escape"), "Escape");
        assert_eq!(ts_key_name("enter"), "Enter");
        assert_eq!(ts_key_name("pageup"), "PageUp");
        assert_eq!(ts_key_name("up"), "Up");
        assert_eq!(ts_key_name("space"), "Space");
        assert_eq!(ts_key_name("f1"), "F1");
        assert_eq!(ts_key_name("platform"), "Meta");
        assert_eq!(ts_key_name("control"), "Control");
    }

    #[test]
    fn f_keys_map_to_the_preset_spelling() {
        assert_eq!(f_key_name("f1"), Some("F1".to_string()));
        assert_eq!(f_key_name("f12"), Some("F12".to_string()));
        assert_eq!(f_key_name("f13"), None);
        assert_eq!(f_key_name("fx"), None);
        assert_eq!(f_key_name("f"), None);
        assert_eq!(ts_key_name("f9"), "F9");
    }

    #[test]
    fn a_letter_keystroke_becomes_the_uppercase_stroke() {
        let input = key_input(&keystroke("s", false, false, false, true));
        assert_eq!(stroke_of(&input), Some(Stroke::Key { mods: vec![Modifier::Meta], key: Key::Char('S') }));
    }

    #[test]
    fn a_digit_keystroke_matches_the_digit_tokens() {
        let input = key_input(&keystroke("1", true, false, false, false));
        assert_eq!(stroke_of(&input), Some(Stroke::Key { mods: vec![Modifier::Ctrl], key: Key::Char('1') }));
    }

    #[test]
    fn a_bare_platform_modifier_is_no_stroke() {
        let input = key_input(&keystroke("platform", false, false, false, true));
        assert_eq!(stroke_of(&input), None);
        // Even with the other modifiers held: gesture state, not a binding.
        let held = key_input(&keystroke("shift", true, false, true, false));
        assert_eq!(stroke_of(&held), None);
    }

    #[test]
    fn a_punctuation_keystroke_keeps_its_layout_character() {
        // ⌘, on AZERTY and QWERTY alike: the character the layout produced
        // (the D2 half, physical `code`, is the unwired exception noted in
        // the module docs).
        let input = key_input(&keystroke(",", false, false, false, true));
        assert_eq!(stroke_of(&input), Some(Stroke::Key { mods: vec![Modifier::Meta], key: Key::Char(',') }));
    }

    fn key_down_event(keystroke: Keystroke, prefer_character_input: bool) -> KeyDownEvent {
        KeyDownEvent { keystroke, is_held: false, prefer_character_input }
    }

    #[test]
    fn an_ime_keystroke_is_filtered_before_dispatch() {
        // The is_ime_in_progress shape: printable key, no key_char, no
        // modifiers (keystroke.rs:256-263). A normal key has key_char.
        let composing = keystroke("k", false, false, false, false);
        assert!(composing.key_char.is_none(), "fixture must match the IME shape");
        assert!(is_ime_filtered(&composing));
        // The commit-Enter case: same shape, enter key.
        assert!(is_ime_filtered(&keystroke("enter", false, false, false, false)));
    }

    #[test]
    fn a_normal_keystroke_is_not_ime_filtered() {
        // key_char present ("k" types k): not composing.
        let mut typed = keystroke("k", false, false, false, false);
        typed.key_char = Some("k".to_string());
        assert!(!is_ime_filtered(&typed));
        // Any real modifier chord is a shortcut candidate, never IME input.
        assert!(!is_ime_filtered(&keystroke("k", true, false, false, false)));
        assert!(!is_ime_filtered(&keystroke("escape", false, false, false, true)));
    }

    #[test]
    fn alt_gr_typing_routes_the_layout_character() {
        // prefer_character_input true, no chord pending: the AltGr event
        // belongs to the text surface (keymap.ts:989).
        let altgr = key_down_event(keystroke("q", false, true, false, false), true);
        assert!(is_alt_gr_typing(&altgr, false));
        // Mid-chord, the same event still dispatches: TS consults
        // isAltGrTyping only outside chords (keymap.ts:988).
        assert!(!is_alt_gr_typing(&altgr, true));
        // A plain key with the flag unset is never filtered.
        let plain = key_down_event(keystroke("q", false, false, false, false), false);
        assert!(!is_alt_gr_typing(&plain, false));
    }

    #[test]
    fn the_filters_run_in_ts_order_ime_first() {
        let dispatcher = KeyDispatcher::new(BindingTable::default());
        // IME is unconditional even when the AltGr flag is also set.
        let both = key_down_event(keystroke("k", false, false, false, false), true);
        assert!(is_filtered(&both, &dispatcher));
        // The AltGr path with a fresh dispatcher (no pending chord).
        let altgr = key_down_event(keystroke("q", false, true, false, false), true);
        assert!(is_filtered(&altgr, &dispatcher));
    }
}
