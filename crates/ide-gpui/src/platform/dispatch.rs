//! The keyboard dispatcher bridge: a live key input to a binding-table match
//! to an enabled check to `ActionRegistry` execution.
//!
//! Port of the dispatcher half of `src/platform/keymap.ts` (the binding
//! grammar lives in `keymap.rs`, the actions in `actions.rs`): the capture
//! listeners of keymap.ts:1200-1209 become the caller feeding
//! [`KeyDispatcher::dispatch_key`], which decides between running the first
//! enabled bound action, holding a chord's first stroke, or letting the key
//! through untouched (keymap.ts:966-1085).
//!
//! Unmatched strokes pass through without consumption: the shell's overlays
//! and the uitest path rely on the bubble reaching their own handlers
//! (wave-3 analysis §4; a bare Escape must still reach the find strip).

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::actions::ActionRegistry;
use super::context::{ContextKeys, get_context};
use super::keymap::{Binding, Key, Modifier, Stroke};

/// How long IDEA waits for the second stroke of a chord (CHORD_TIMEOUT,
/// keymap.ts:541).
pub const CHORD_TIMEOUT_MS: u64 = 2000;
/// IDEA's double-modifier timing: each press/release step (keymap.ts:542).
pub const DOUBLE_TAP_STEP_MS: u64 = 300;
/// A modifier tap this soon after typing another key is part of typing, not
/// a gesture (keymap.ts:545).
pub const DOUBLE_TAP_TYPING_GUARD_MS: u64 = 100;

/// The `e.key`/`e.ctrlKey`… slice of a keydown the dispatcher needs
/// (`strokeOf`, keymap.ts:444-466). The shell adapter converts GPUI's key
/// names to the TS spellings (`Escape`, `ArrowUp`→`Up`, `Enter`) before
/// calling in; the physical-`code` resolution of keymap.ts:448-460 (AZERTY
/// punctuation, Alt-held physical keys) is that adapter's job, not this
/// module's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInput {
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

impl KeyInput {
    pub fn new(key: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> Self {
        Self { key: key.to_string(), ctrl, alt, shift, meta }
    }
}

/// `strokeOf` (keymap.ts:444-466) on a [`KeyInput`]: `None` for bare
/// modifiers (keymap.ts:462), a [`Stroke`] with the modifiers in the
/// canonical Ctrl Alt Shift Meta order of `modifiedStroke` (keymap.ts:122-125)
/// otherwise. Single-character keys uppercase; longer names verbatim.
pub fn stroke_of(input: &KeyInput) -> Option<Stroke> {
    match input.key.as_str() {
        "Shift" | "Control" | "Alt" | "Meta" => return None,
        _ => {}
    }
    let key = if input.key.chars().count() == 1 {
        let up = input.key.to_uppercase();
        if up.chars().count() == 1 { Key::Char(up.chars().next().unwrap()) } else { Key::Name(up) }
    } else {
        Key::Name(input.key.clone())
    };
    let mut mods = Vec::new();
    if input.ctrl {
        mods.push(Modifier::Ctrl);
    }
    if input.alt {
        mods.push(Modifier::Alt);
    }
    if input.shift {
        mods.push(Modifier::Shift);
    }
    if input.meta {
        mods.push(Modifier::Meta);
    }
    Some(Stroke::Key { mods, key })
}

/// The effective keymap (keymap.ts:258-296): preset entries first, user
/// overrides after, so the override of a keystroke the preset also binds
/// wins (`cachedBindings`, keymap.ts:280-289). Overridden ids are tracked for
/// the candidate ordering of [`BindingTable::candidates`].
#[derive(Debug, Default, Clone)]
pub struct BindingTable {
    /// (action id, binding), preset order then override order.
    entries: Vec<(String, Binding)>,
    overridden: HashSet<String>,
}

impl BindingTable {
    /// Every (action id, binding) of a preset (`bindingsFor`, keymap.rs side).
    pub fn from_preset(preset: &str) -> Self {
        Self::from_entries(super::keymaps::bindings(preset))
    }

    /// A table from explicit entries, preset order first.
    pub fn from_entries(entries: Vec<(String, Vec<Binding>)>) -> Self {
        Self {
            entries: entries
                .into_iter()
                .flat_map(|(id, keys)| keys.into_iter().map(move |b| (id.clone(), b)))
                .collect(),
            overridden: HashSet::new(),
        }
    }

    /// User overrides on top (keymap.ts:191: per-action lists replace the
    /// preset's; an empty list removes the bindings).
    pub fn with_overrides(mut self, overrides: Vec<(String, Vec<Binding>)>) -> Self {
        for (id, keys) in overrides {
            self.entries.retain(|(entry, _)| entry != &id);
            for binding in keys {
                self.entries.push((id.clone(), binding));
            }
            self.overridden.insert(id);
        }
        self
    }

    /// The ids bound to `strokes` in dispatch order: the entries reversed
    /// (later registrations win, keymap.ts:1024) bucketed override-first
    /// and keyWhen-match-first, the order of keymap.ts:1029-1034 — the
    /// Meta+R collision resolves the way the TS resolves it (a
    /// context-specific claim beats a context-free one).
    fn candidates(&self, strokes: &[Stroke], registry: &ActionRegistry, ctx: &ContextKeys) -> Vec<String> {
        let matched: Vec<String> =
            self.entries.iter().filter(|(_, b)| sequence_matches(b, strokes)).map(|(id, _)| id.clone()).collect();
        let mut override_preferred = Vec::new();
        let mut override_fallback = Vec::new();
        let mut preset_preferred = Vec::new();
        let mut preset_fallback = Vec::new();
        for id in matched.iter().rev() {
            let specific =
                registry.with_action(id, |a| a.key_when.as_ref().is_some_and(|k| k.evaluate(ctx))).unwrap_or(false);
            let overridden = self.overridden.contains(id);
            match (overridden, specific) {
                (true, true) => override_preferred.push(id.clone()),
                (true, false) => override_fallback.push(id.clone()),
                (false, true) => preset_preferred.push(id.clone()),
                (false, false) => preset_fallback.push(id.clone()),
            }
        }
        override_preferred.extend(override_fallback);
        preset_preferred.extend(preset_fallback);
        override_preferred.extend(preset_preferred);
        override_preferred
    }

    /// The first enabled action bound to exactly `strokes`, in the
    /// candidates order (`runIfEnabled` over the reversed id list,
    /// keymap.ts:1024-1034). Public so tests and command palette lookups
    /// reuse the dispatch order without a live dispatcher.
    pub fn resolve_strokes(&self, strokes: &[Stroke], registry: &ActionRegistry, ctx: &ContextKeys) -> Option<String> {
        self.candidates(strokes, registry, ctx)
            .into_iter()
            .find(|id| registry.with_action(id, |a| a.is_key_enabled(ctx)).unwrap_or(false))
    }

    /// Whether any binding holds `strokes` as a proper prefix (a chord's
    /// first stroke, keymap.ts:1071).
    fn has_prefix(&self, strokes: &[Stroke]) -> bool {
        self.entries.iter().any(|(_, b)| sequence_is_prefix(b, strokes))
    }

    /// Runs the first enabled action bound to the completed gesture
    /// (the `ids.reverse()` + `runIfEnabled` walk of keymap.ts:1091-1094):
    /// the matched action id, or `None` when nothing is bound or enabled.
    fn resolve_gesture(&self, binding: &Binding, registry: &ActionRegistry, ctx: &ContextKeys) -> Option<String> {
        let ids: Vec<String> = self.entries.iter().filter(|(_, b)| b == binding).map(|(id, _)| id.clone()).collect();
        for id in ids.into_iter().rev() {
            let enabled = registry.with_action(&id, |a| a.is_key_enabled(ctx)).unwrap_or(false);
            if enabled {
                return Some(id);
            }
        }
        None
    }
}
/// A `Binding::Sequence` equal to `strokes`.
fn sequence_matches(binding: &Binding, strokes: &[Stroke]) -> bool {
    match binding {
        Binding::Sequence(binding_strokes) => binding_strokes.as_slice() == strokes,
        _ => false,
    }
}

/// A `Binding::Sequence` strictly longer than `strokes`, starting with them.
fn sequence_is_prefix(binding: &Binding, strokes: &[Stroke]) -> bool {
    match binding {
        Binding::Sequence(binding_strokes) => {
            binding_strokes.len() > strokes.len() && binding_strokes.starts_with(strokes)
        }
        _ => false,
    }
}

/// What a dispatched key did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The action ran (`executeActionFrom("keyboard", id)`, keymap.ts:1067).
    Executed(String),
    /// Consumed without an action: a chord's first stroke (keymap.ts:1071-1077),
    /// a stroke completing no chord (swallowed, keymap.ts:1079-1084), or a
    /// gesture's modifier press.
    Consumed,
    /// No enabled binding matched: the caller lets the key bubble to its own
    /// handlers (no stop_propagation; wave-3 analysis §4's pass-through rule).
    PassThrough,
}

/// One double-modifier gesture in progress (`createDoubleModifierRecognizer`,
/// keymap.ts:564-621): step 1 pressed, 2 released, 3 pressed again.
struct Tap {
    modifier: Modifier,
    step: u8,
    at: u64,
    typed: bool,
    key_used: bool,
}

/// `createDoubleModifierRecognizer` (keymap.ts:564-621), state machine only:
/// the caller supplies the clock, `now` in milliseconds.
struct DoubleModifierRecognizer {
    tap: Option<Tap>,
    other_key_at: u64,
}

/// The other modifiers of `input` besides `m` (`otherModifiers`, keymap.ts:560-561).
fn other_modifiers(input: &KeyInput, m: Modifier) -> bool {
    let held = |x: Modifier| match x {
        Modifier::Ctrl => input.ctrl,
        Modifier::Alt => input.alt,
        Modifier::Shift => input.shift,
        Modifier::Meta => input.meta,
    };
    [Modifier::Ctrl, Modifier::Alt, Modifier::Shift, Modifier::Meta].iter().any(|x| *x != m && held(*x))
}

fn modifier_held(input: &KeyInput, m: Modifier) -> bool {
    match m {
        Modifier::Ctrl => input.ctrl,
        Modifier::Alt => input.alt,
        Modifier::Shift => input.shift,
        Modifier::Meta => input.meta,
    }
}

/// The bare-modifier keys of `KEY_MODIFIER` (keymap.ts:554).
fn bare_modifier(key: &str) -> Option<Modifier> {
    match key {
        "Shift" => Some(Modifier::Shift),
        "Control" => Some(Modifier::Ctrl),
        "Alt" => Some(Modifier::Alt),
        "Meta" => Some(Modifier::Meta),
        _ => None,
    }
}

impl DoubleModifierRecognizer {
    fn new() -> Self {
        Self { tap: None, other_key_at: 0 }
    }

    fn reset(&mut self) {
        self.tap = None;
    }

    /// `pressModifier` (keymap.ts:572-581): tracks press/release/press of one
    /// bare modifier.
    fn press_modifier(&mut self, input: &KeyInput, modifier: Modifier, now: u64) {
        if other_modifiers(input, modifier) {
            self.reset();
            return;
        }
        let typed = now.saturating_sub(self.other_key_at) < DOUBLE_TAP_TYPING_GUARD_MS;
        if let Some(tap) = &self.tap
            && (tap.modifier != modifier || now.saturating_sub(tap.at) > DOUBLE_TAP_STEP_MS)
        {
            self.tap = None;
        }
        match &mut self.tap {
            None => self.tap = Some(Tap { modifier, step: 1, at: now, typed, key_used: false }),
            Some(tap) if tap.step == 2 => {
                tap.step = 3;
                tap.at = now;
                tap.typed |= typed;
            }
            _ => self.reset(),
        }
    }

    /// `keyDown` (keymap.ts:584-602): consumes bare-modifier presses; when the
    /// second press is held and another key pressed, returns that key for the
    /// `Mod Mod+Key` gesture (keymap.ts:590-598). `true` = the input was a
    /// bare modifier or the held-key gesture.
    fn key_down(&mut self, input: &KeyInput, now: u64, repeat: bool) -> Option<Key> {
        if let Some(modifier) = bare_modifier(&input.key) {
            if repeat && self.tap.as_ref().is_some_and(|t| t.step == 3 && t.modifier == modifier) {
                return None;
            }
            if repeat || other_modifiers(input, modifier) {
                self.reset();
                return None;
            }
            self.press_modifier(input, modifier, now);
            return Some(Key::Name(input.key.clone()));
        }
        if let Some(tap) = &self.tap
            && tap.step == 3
            && modifier_held(input, tap.modifier)
            && !other_modifiers(input, tap.modifier)
        {
            let key = stroke_of(input).and_then(|stroke| match stroke {
                Stroke::Key { key, .. } => Some(key),
                Stroke::Mouse { .. } => None,
            });
            if let Some(key) = key {
                return Some(key);
            }
        }
        self.reset();
        // Escape/Tab are never "typing" (keymap.ts:600).
        self.other_key_at = if input.key == "Escape" || input.key == "Tab" { 0 } else { now };
        None
    }

    /// `keyUp` (keymap.ts:603-618): the completed bare `Mod Mod` gesture, or
    /// `None` when the sequence broke (timing, other modifiers, a key used).
    fn key_up(&mut self, input: &KeyInput, now: u64) -> Option<Modifier> {
        let modifier = bare_modifier(&input.key)?;
        let tap = self.tap.as_ref()?;
        if tap.modifier != modifier
            || other_modifiers(input, modifier)
            || now.saturating_sub(tap.at) > DOUBLE_TAP_STEP_MS
        {
            self.reset();
            return None;
        }
        if tap.step == 1 {
            let typed = tap.typed;
            self.tap = Some(Tap { modifier, step: 2, at: now, typed, key_used: false });
            return None;
        }
        let completed = tap.step == 3 && !tap.key_used && !tap.typed;
        let modifier = tap.modifier;
        self.reset();
        completed.then_some(modifier)
    }
}

/// A keystroke claim (keymap.ts:206-214): the dispatcher leaves a claimed
/// stroke to the focused component. Registration ids make two claims of the
/// same closure unsubscribe independently.
type Claims = Arc<parking_lot::Mutex<Vec<(u64, Arc<dyn Fn(&Stroke) -> bool + Send + Sync>)>>>;

/// RAII claim registration; dropping unregisters.
pub struct ClaimGuard {
    id: u64,
    claims: Claims,
}

impl Drop for ClaimGuard {
    fn drop(&mut self) {
        self.claims.lock().retain(|(id, _)| *id != self.id);
    }
}

/// RAII dispatch suspension (`suspendKeyboardDispatch`, keymap.ts:230-238):
/// counts, so suspensions nest.
pub struct SuspendGuard {
    suspended: Arc<AtomicU64>,
    done: bool,
}

impl Drop for SuspendGuard {
    fn drop(&mut self) {
        if !self.done {
            self.done = true;
            self.suspended.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The per-window dispatcher state (the closure locals of
/// `installKeyboardDispatcher`, keymap.ts:939-1085): the binding table, the
/// chord in progress, the gesture recognizer, claims and the suspension
/// count. The clock is injectable for the gesture timing tests.
pub struct KeyDispatcher {
    table: BindingTable,
    pending: Vec<Stroke>,
    pending_at: u64,
    recognizer: DoubleModifierRecognizer,
    claims: Claims,
    suspended: Arc<AtomicU64>,
    now: Box<dyn Fn() -> u64 + Send + Sync>,
}

fn wall_clock_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl KeyDispatcher {
    pub fn new(table: BindingTable) -> Self {
        Self::with_clock(table, Box::new(wall_clock_ms))
    }

    /// A dispatcher with an injected clock, for deterministic gesture tests.
    pub fn with_clock(table: BindingTable, now: Box<dyn Fn() -> u64 + Send + Sync>) -> Self {
        Self {
            table,
            pending: Vec::new(),
            pending_at: 0,
            recognizer: DoubleModifierRecognizer::new(),
            claims: Arc::new(parking_lot::Mutex::new(Vec::new())),
            suspended: Arc::new(AtomicU64::new(0)),
            now,
        }
    }

    /// Registers a keystroke claim; dropping the guard unregisters
    /// (`registerKeyClaim`, keymap.ts:211-214).
    pub fn register_key_claim(&self, claim: Arc<dyn Fn(&Stroke) -> bool + Send + Sync>) -> ClaimGuard {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        self.claims.lock().push((id, claim));
        ClaimGuard { id, claims: self.claims.clone() }
    }

    /// Suspends dispatch; the returned guard resumes on drop
    /// (`suspendKeyboardDispatch`, keymap.ts:230-238).
    pub fn suspend(&self) -> SuspendGuard {
        self.suspended.fetch_add(1, Ordering::SeqCst);
        SuspendGuard { suspended: self.suspended.clone(), done: false }
    }

    /// Whether a bare modifier is mid-gesture (for adapters that route
    /// modifier keyups).
    pub fn gesture_in_progress(&self) -> bool {
        self.recognizer.tap.is_some()
    }

    /// Whether a chord's first stroke is held (the adapter's AltGr gate: TS
    /// consults `isAltGrTyping` only outside a pending chord, keymap.ts:988).
    pub fn chord_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Swap the binding table in place, keeping chord, gesture, claim and
    /// suspension state intact (the runner's preset_switch; a re-init
    /// would hide stale-state bugs). Refuses mid-chord: the pending
    /// strokes were matched against the OLD table, resolving the rest
    /// against a new one would misbind.
    pub fn set_table(&mut self, table: BindingTable) -> Result<(), String> {
        if self.chord_pending() {
            return Err("preset_switch: a chord is in progress".into());
        }
        self.table = table;
        Ok(())
    }

    /// `onKeyDown` (keymap.ts:966-1085). Callers feed every keydown; the
    /// returned [`Outcome`] decides whether to stop propagation (everything
    /// but [`Outcome::PassThrough`] consumed the key, matching the
    /// preventDefault/stopPropagation calls of keymap.ts:1060-1061, 1072-1073
    /// and 1080-1083 — and the absence of one when nothing matched).
    ///
    /// Callers without the D4 focus overlay: `when` and `keyWhen` both see
    /// `ctx` (the pre-D4 behavior).
    pub fn dispatch_key(
        &mut self,
        input: &KeyInput,
        registry: &ActionRegistry,
        ctx: &ContextKeys,
        repeat: bool,
    ) -> Outcome {
        self.dispatch_key_with(input, registry, ctx, ctx, repeat)
    }

    /// [`Dispatcher::dispatch_key`] with the split contexts of
    /// `actionEnabledForKey` (keymap.ts:716): `when` against `when_ctx`
    /// (the `whenContextForKey` overlay, D4), `keyWhen` against the raw
    /// `ctx`. The plain-input gate of keymap.ts:988-995 (D3) also runs
    /// here, off the raw context's `plainInputFocus`.
    pub fn dispatch_key_with(
        &mut self,
        input: &KeyInput,
        registry: &ActionRegistry,
        ctx: &ContextKeys,
        when_ctx: &ContextKeys,
        repeat: bool,
    ) -> Outcome {
        let now = (self.now)();
        if self.suspended.load(Ordering::SeqCst) > 0 {
            self.reset(now);
            return Outcome::PassThrough;
        }
        // A chord whose second stroke never came expires (CHORD_TIMEOUT,
        // keymap.ts:541 + 1076).
        if !self.pending.is_empty() && now.saturating_sub(self.pending_at) > CHORD_TIMEOUT_MS {
            self.reset(now);
        }

        // The gesture feed: bare modifiers and held-second-press keys
        // (keymap.ts:979, the `doubleModifier.keyDown` call).
        if let Some(held_key) = self.recognizer.key_down(input, now, repeat) {
            if bare_modifier(&input.key).is_some() {
                // A bare modifier press: state tracked, key not consumed, so
                // Shift+letter typing still works (TS returns without
                // preventDefault for these, keymap.ts:584-589).
                return Outcome::PassThrough;
            }
            let Some(modifier) = self.recognizer.tap.as_ref().map(|tap| tap.modifier) else {
                return Outcome::PassThrough;
            };
            let gesture = Binding::DoubleModifier { modifier, key: Some(held_key) };
            if let Some(id) = self.table.resolve_gesture(&gesture, registry, ctx) {
                self.recognizer.tap.as_mut().expect("just read").key_used = true;
                return Outcome::Executed(id);
            }
            return Outcome::PassThrough;
        }

        let Some(stroke) = stroke_of(input) else {
            return Outcome::PassThrough;
        };
        // The D3 plain-input gate (keymap.ts:988-995, inside `if (!chord)`):
        // with a plain input focused, native Backspace/Delete stay in the
        // field, and a key with no command modifier that is not a bare
        // Shift+F-key or Escape never reaches the binding table. Editor keys
        // themselves keep their routing (the `closest(".cm-editor")` rule):
        // the gate holds only while `plainInputFocus` is on.
        let plain_input = get_context(ctx, "plainInputFocus").is_some_and(|v| v.truthy()) && self.pending.is_empty();
        if plain_input {
            // The TS exempts `.xterm` targets from the deletion rule
            // (keymap.ts:989): the terminal keeps its own Backspace routing,
            // published here as `terminalFocus`.
            let terminal = get_context(ctx, "terminalFocus").is_some_and(|v| v.truthy());
            let deletion = matches!(input.key.as_str(), "Backspace" | "Delete") && !input.shift && !terminal;
            let command_mod = input.ctrl || input.alt || input.meta;
            let f_key_or_escape = (input.key.len() > 1
                && input.key.starts_with('F')
                && input.key[1..].bytes().all(|b| b.is_ascii_digit())
                && input.key[1..].len() <= 2)
                || input.key == "Escape";
            if deletion || (!command_mod && !f_key_or_escape) {
                return Outcome::PassThrough;
            }
        }
        if self.is_claimed(&stroke) {
            return Outcome::PassThrough;
        }

        let mut strokes = self.pending.clone();
        strokes.push(stroke);
        for id in self.table.candidates(&strokes, registry, ctx) {
            // `actionEnabledForKey` (keymap.ts:716): `when` (via
            // `is_key_enabled`'s `is_enabled`) against the focus-adjusted
            // context, `keyWhen` against the raw one — `candidates` ordered
            // on the raw `keyWhen` already.
            let enabled = registry.with_action(&id, |a| a.is_key_enabled_with(when_ctx, ctx)).unwrap_or(false);
            if enabled {
                self.reset(now);
                // `executeActionFrom("keyboard", id)` (keymap.ts:1067): run it,
                // not just resolve it. The run re-checks `when` against the
                // same adjusted context (actions.ts `runAction`).
                if registry.execute(&id, when_ctx).is_ok() {
                    return Outcome::Executed(id);
                }
            }
        }
        // The chord's first stroke is held, not passed through
        // (keymap.ts:1071-1077).
        if self.pending.is_empty() && self.table.has_prefix(&strokes) {
            self.pending = strokes;
            self.pending_at = now;
            return Outcome::Consumed;
        }
        // A second stroke completing no chord is swallowed (keymap.ts:1079-1084);
        // an unmatched first stroke passes through (wave-3 analysis §4).
        let outcome = if self.pending.is_empty() { Outcome::PassThrough } else { Outcome::Consumed };
        self.reset(now);
        outcome
    }

    /// `onKeyUp` (keymap.ts:1087-1095): the completed `Mod Mod` gesture runs
    /// its binding. Callers feed every keyup; the id of the action that ran,
    /// or `None`.
    pub fn key_up(&mut self, input: &KeyInput, registry: &ActionRegistry, ctx: &ContextKeys) -> Option<String> {
        if self.suspended.load(Ordering::SeqCst) > 0 {
            return None;
        }
        let now = (self.now)();
        let modifier = self.recognizer.key_up(input, now)?;
        let gesture = Binding::DoubleModifier { modifier, key: None };
        let id = self.table.resolve_gesture(&gesture, registry, ctx)?;
        registry.execute(&id, ctx).ok().map(|_| id)
    }

    fn is_claimed(&self, stroke: &Stroke) -> bool {
        self.claims.lock().iter().any(|(_, claim)| claim(stroke))
    }

    fn reset(&mut self, now: u64) {
        self.pending.clear();
        self.pending_at = now;
        self.recognizer.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::actions::ActionSpec;
    use crate::platform::context::ContextValue;
    use crate::platform::keymap::parse_binding;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn spec(id: &str) -> ActionSpec {
        ActionSpec { id: id.to_string(), title: id.to_string(), run: Some(Box::new(|_| {})), ..Default::default() }
    }

    fn spy(id: &str) -> (ActionSpec, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        (
            ActionSpec {
                id: id.to_string(),
                title: id.to_string(),
                run: Some(Box::new(move |_| {
                    h.fetch_add(1, Ordering::SeqCst);
                })),
                ..Default::default()
            },
            hits,
        )
    }

    fn table(pairs: &[(&str, &str)]) -> BindingTable {
        BindingTable::from_entries(
            pairs.iter().map(|(id, b)| (id.to_string(), vec![parse_binding(b).unwrap()])).collect(),
        )
    }

    fn keys(pairs: &[(&str, ContextValue)]) -> ContextKeys {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn dispatcher(table: BindingTable, ticks: &[u64]) -> (KeyDispatcher, Arc<AtomicUsize>) {
        let tick = Arc::new(AtomicUsize::new(0));
        let times: Vec<u64> = ticks.to_vec();
        let t = tick.clone();
        let now: Box<dyn Fn() -> u64 + Send + Sync> = Box::new(move || {
            let i = t.fetch_add(1, Ordering::SeqCst).min(times.len().saturating_sub(1));
            times.get(i).copied().unwrap_or_else(|| times.last().copied().unwrap_or(0))
        });
        (KeyDispatcher::with_clock(table, now), tick)
    }

    #[test]
    fn preset_bindings_resolve_their_actions() {
        // The intellij-macos preset values of wave3-gap analysis §3.
        let table = BindingTable::from_preset("intellij-macos");
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("toolwindow.project")).unwrap();
        let ctx = ContextKeys::new();
        // cmd+1
        let out = table.resolve_strokes(
            &[stroke_of(&KeyInput::new("1", false, false, false, true)).unwrap()],
            &registry,
            &ctx,
        );
        assert_eq!(out, Some("toolwindow.project".to_string()));
        // alt+f12
        registry.register_with(None, spec("toolwindow.terminal")).unwrap();
        let out = table.resolve_strokes(
            &[stroke_of(&KeyInput::new("F12", false, true, false, false)).unwrap()],
            &registry,
            &ctx,
        );
        assert_eq!(out, Some("toolwindow.terminal".to_string()));
        // meta+shift+o normalizes: shift held, key 'o'
        registry.register_with(None, spec("navigate.gotoFile")).unwrap();
        let out = table.resolve_strokes(
            &[stroke_of(&KeyInput::new("o", false, false, true, true)).unwrap()],
            &registry,
            &ctx,
        );
        assert_eq!(out, Some("navigate.gotoFile".to_string()));
    }

    #[test]
    fn dispatch_executes_the_bound_action() {
        let table = table(&[("file.save", "Meta+S")]);
        let registry = ActionRegistry::default();
        let (s, hits) = spy("file.save");
        registry.register_with(None, s).unwrap();
        let (mut d, _) = dispatcher(table, &[1000]);
        let out = d.dispatch_key(&KeyInput::new("s", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::Executed("file.save".to_string()));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn unmatched_keys_pass_through() {
        // The uitest path: bare Escape must keep bubbling (wave-3 §4).
        let table = table(&[("find.inFile", "Meta+F")]);
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("find.inFile")).unwrap();
        let (mut d, _) = dispatcher(table, &[1000]);
        let out =
            d.dispatch_key(&KeyInput::new("Escape", false, false, false, false), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::PassThrough);
        // So does an unbound modified key.
        let out = d.dispatch_key(&KeyInput::new("x", true, true, false, false), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::PassThrough);
    }

    #[test]
    fn when_clause_gates_the_binding() {
        // vcs.showDiff carries keyWhen: !editorTextFocus (actions.tsx:886).
        let table = table(&[("vcs.showDiff", "Meta+D")]);
        let registry = ActionRegistry::default();
        let (s, hits) = spy("vcs.showDiff");
        registry.register_with(None, ActionSpec { key_when: Some("!editorTextFocus".into()), ..s }).unwrap();
        let (mut d, _) = dispatcher(table, &[1000, 2000]);
        let typing = keys(&[("editorTextFocus", ContextValue::Bool(true))]);
        let out = d.dispatch_key(&KeyInput::new("d", false, false, false, true), &registry, &typing, false);
        assert_eq!(out, Outcome::PassThrough);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        let browsing = keys(&[("editorTextFocus", ContextValue::Bool(false))]);
        let out = d.dispatch_key(&KeyInput::new("d", false, false, false, true), &registry, &browsing, false);
        assert_eq!(out, Outcome::Executed("vcs.showDiff".to_string()));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn keywhen_collision_prefers_the_context_specific_action() {
        // Meta+R is both find.replaceInFile and run.rerun (§3's collision);
        // the run pane's focus gate (keymap.ts:1020-1034 ordering).
        let table = table(&[("find.replaceInFile", "Meta+R"), ("run.rerun", "Meta+R")]);
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("find.replaceInFile")).unwrap();
        let (s, hits) = spy("run.rerun");
        registry.register_with(None, ActionSpec { key_when: Some("focus.run".into()), ..s }).unwrap();
        let (mut d, _) = dispatcher(table, &[1000]);
        let run_focused = keys(&[("focus.run", ContextValue::Bool(true))]);
        let out = d.dispatch_key(&KeyInput::new("r", false, false, false, true), &registry, &run_focused, false);
        assert_eq!(out, Outcome::Executed("run.rerun".to_string()));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn overrides_beat_the_preset_on_the_same_stroke() {
        // cachedBindings puts overrides after the preset entries, and
        // candidates() reverses, so the override wins (keymap.ts:280-289).
        let table = table(&[("find.inFile", "Meta+F")])
            .with_overrides(vec![("editor.search".to_string(), vec![parse_binding("Meta+F").unwrap()])]);
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("find.inFile")).unwrap();
        registry.register_with(None, spec("editor.search")).unwrap();
        let (mut d, _) = dispatcher(table, &[1000]);
        let out = d.dispatch_key(&KeyInput::new("f", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::Executed("editor.search".to_string()));
    }

    #[test]
    fn chord_first_stroke_holds_and_second_completes() {
        // A `Meta+K Meta+C` chord: the first stroke is consumed as pending, the
        // second runs the bound action (keymap.ts:1071-1085).
        let table = table(&[("code.foo", "Meta+K Meta+C")]);
        let registry = ActionRegistry::default();
        let (s, hits) = spy("code.foo");
        registry.register_with(None, s).unwrap();
        let (mut d, _) = dispatcher(table, &[1000, 1100]);
        let out = d.dispatch_key(&KeyInput::new("k", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::Consumed);
        let out = d.dispatch_key(&KeyInput::new("c", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::Executed("code.foo".to_string()));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn chord_expires_after_the_timeout() {
        let table = table(&[("code.foo", "Meta+K Meta+C")]);
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("code.foo")).unwrap();
        // First stroke at t=1000; the second stroke arrives at t=4000, past
        // CHORD_TIMEOUT: the pending chord expired, the second key matches
        // nothing and passes through.
        let (mut d, _) = dispatcher(table, &[1000, 4000]);
        let out = d.dispatch_key(&KeyInput::new("k", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::Consumed);
        let out = d.dispatch_key(&KeyInput::new("c", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::PassThrough);
    }

    #[test]
    fn a_claimed_stroke_is_left_to_its_component() {
        // FindBar's registerKeyClaim (FindBar.tsx:466-479, keymap.ts:994).
        let table = table(&[("find.openInWindow", "Meta+Enter")]);
        let registry = ActionRegistry::default();
        let (s, hits) = spy("find.openInWindow");
        registry.register_with(None, s).unwrap();
        let (mut d, _) = dispatcher(table, &[1000]);
        let guard = d.register_key_claim(Arc::new(
            |stroke| matches!(stroke, Stroke::Key { key: Key::Name(n), .. } if n == "Enter"),
        ));
        let out =
            d.dispatch_key(&KeyInput::new("Enter", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::PassThrough);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        drop(guard);
        let out =
            d.dispatch_key(&KeyInput::new("Enter", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::Executed("find.openInWindow".to_string()));
    }

    #[test]
    fn suspension_passes_everything_through() {
        let table = table(&[("file.save", "Meta+S")]);
        let registry = ActionRegistry::default();
        let (s, hits) = spy("file.save");
        registry.register_with(None, s).unwrap();
        let (mut d, _) = dispatcher(table, &[1000, 1100]);
        let suspend = d.suspend();
        let out = d.dispatch_key(&KeyInput::new("s", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::PassThrough);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        drop(suspend);
        let out = d.dispatch_key(&KeyInput::new("s", false, false, false, true), &registry, &ContextKeys::new(), false);
        assert_eq!(out, Outcome::Executed("file.save".to_string()));
    }

    #[test]
    fn double_shift_gesture_needs_the_typing_guard_clear() {
        // Press, release, press, release completes; a typed key between the
        // taps makes the gesture part of typing (keymap.ts:584-602).
        let table = BindingTable::from_preset("intellij-macos");
        let registry = ActionRegistry::default();
        let (s, hits) = spy("navigate.searchEverywhere");
        registry.register_with(None, s).unwrap();
        let shift = KeyInput::new("Shift", false, false, false, false);
        let none = ContextKeys::new();
        // Clean sequence: press (100), release (150), press (200), release (250).
        let (mut d, _) = dispatcher(table.clone(), &[100, 150, 200, 250]);
        assert_eq!(d.dispatch_key(&shift, &registry, &none, false), Outcome::PassThrough);
        assert!(d.key_up(&shift, &registry, &none).is_none());
        assert_eq!(d.dispatch_key(&shift, &registry, &none, false), Outcome::PassThrough);
        assert!(d.gesture_in_progress());
        assert_eq!(d.key_up(&shift, &registry, &none), Some("navigate.searchEverywhere".to_string()));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        // Typing inside the guard: the release after the second press must not
        // fire (keymap.ts:545 DOUBLE_TAP_TYPING_GUARD).
        let (mut d2, _) = dispatcher(table, &[100, 150, 160, 240]);
        assert_eq!(d2.dispatch_key(&shift, &registry, &none, false), Outcome::PassThrough);
        assert!(d2.key_up(&shift, &registry, &none).is_none());
        d2.dispatch_key(&KeyInput::new("x", false, false, false, false), &registry, &none, false);
        assert_eq!(d2.dispatch_key(&shift, &registry, &none, false), Outcome::PassThrough);
        assert_eq!(d2.key_up(&shift, &registry, &none), None);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn double_shift_completes_on_the_second_release() {
        let table = BindingTable::from_preset("intellij-macos");
        let registry = ActionRegistry::default();
        let (s, hits) = spy("navigate.searchEverywhere");
        registry.register_with(None, s).unwrap();
        let shift = KeyInput::new("Shift", false, false, false, false);
        let none = ContextKeys::new();
        let (mut d, _) = dispatcher(table, &[100, 150, 200, 250, 260]);
        assert_eq!(d.dispatch_key(&shift, &registry, &none, false), Outcome::PassThrough);
        assert!(d.key_up(&shift, &registry, &none).is_none());
        assert_eq!(d.dispatch_key(&shift, &registry, &none, false), Outcome::PassThrough);
        // Second press still mid-gesture; the release completes it.
        assert!(d.gesture_in_progress());
        let ran = d.key_up(&shift, &registry, &none);
        assert_eq!(ran, Some("navigate.searchEverywhere".to_string()));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn slow_double_tap_does_not_complete() {
        let table = BindingTable::from_preset("intellij-macos");
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("navigate.searchEverywhere")).unwrap();
        let shift = KeyInput::new("Shift", false, false, false, false);
        let none = ContextKeys::new();
        // The second press comes more than DOUBLE_TAP_STEP_MS after the
        // first release, so the recognizer restarted (keymap.ts:607).
        let (mut d, _) = dispatcher(table, &[100, 150, 500, 550]);
        assert_eq!(d.dispatch_key(&shift, &registry, &none, false), Outcome::PassThrough);
        assert!(d.key_up(&shift, &registry, &none).is_none());
        assert_eq!(d.dispatch_key(&shift, &registry, &none, false), Outcome::PassThrough);
        let ran = d.key_up(&shift, &registry, &none);
        assert_eq!(ran, None);
    }

    #[test]
    fn plain_input_routes_printable_keys_to_the_field() {
        // keymap.ts:988-995: an editor cursor binding (Ctrl+Right) still
        // resolves with a plain input focused, but a printable key stays in
        // the field.
        let table = table(&[("editor.wordRight", "Ctrl+Right")]);
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("editor.wordRight")).unwrap();
        let plain = keys(&[("plainInputFocus", ContextValue::Bool(true))]);
        let (mut d, _) = dispatcher(table, &[0, 10]);
        let right = KeyInput::new("Right", true, false, false, false);
        assert_eq!(d.dispatch_key(&right, &registry, &plain, false), Outcome::Executed("editor.wordRight".into()));
        let letter = KeyInput::new("a", false, false, false, false);
        assert_eq!(d.dispatch_key(&letter, &registry, &plain, false), Outcome::PassThrough);
    }

    #[test]
    fn plain_input_keeps_native_backspace_and_delete() {
        // keymap.ts:989: the deletion rule checks only shiftKey, never the
        // command modifiers — Ctrl+Backspace (native delete-word) stays in
        // the field like the bare key.
        let table = table(&[("editor.deleteLine", "Ctrl+Backspace")]);
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("editor.deleteLine")).unwrap();
        let plain = keys(&[("plainInputFocus", ContextValue::Bool(true))]);
        let (mut d, _) = dispatcher(table, &[0, 10]);
        let bs = KeyInput::new("Backspace", false, false, false, false);
        assert_eq!(d.dispatch_key(&bs, &registry, &plain, false), Outcome::PassThrough);
        let cmd_bs = KeyInput::new("Backspace", true, false, false, false);
        assert_eq!(d.dispatch_key(&cmd_bs, &registry, &plain, false), Outcome::PassThrough);
        let shift_bs = KeyInput::new("Backspace", false, false, true, false);
        assert_eq!(d.dispatch_key(&shift_bs, &registry, &plain, false), Outcome::PassThrough);
        // The same key with the field unfocused reaches its binding.
        let none = ContextKeys::new();
        assert_eq!(d.dispatch_key(&cmd_bs, &registry, &none, false), Outcome::Executed("editor.deleteLine".into()));
    }

    #[test]
    fn plain_input_exempts_f_keys_and_escape() {
        // Shift+F10 and Escape still reach the binding table (keymap.ts:990-995):
        // help and dismissal work while typing in a field.
        let table = table(&[("menu.show", "Shift+F10"), ("actions.escape", "Escape")]);
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("menu.show")).unwrap();
        registry.register_with(None, spec("actions.escape")).unwrap();
        let plain = keys(&[("plainInputFocus", ContextValue::Bool(true))]);
        let (mut d, _) = dispatcher(table, &[0, 10, 20]);
        let f10 = KeyInput::new("F10", false, false, true, false);
        assert_eq!(d.dispatch_key(&f10, &registry, &plain, false), Outcome::Executed("menu.show".into()));
        let esc = KeyInput::new("Escape", false, false, false, false);
        assert_eq!(d.dispatch_key(&esc, &registry, &plain, false), Outcome::Executed("actions.escape".into()));
    }

    #[test]
    fn plain_input_gate_holds_only_outside_chords() {
        // keymap.ts:985-987: the gate runs in the `!chord` arm; the second
        // stroke of Ctrl+X Ctrl+C lands even with a plain input focused.
        let table = table(&[("editor.exit", "Ctrl+X Ctrl+C")]);
        let registry = ActionRegistry::default();
        registry.register_with(None, spec("editor.exit")).unwrap();
        let plain = keys(&[("plainInputFocus", ContextValue::Bool(true))]);
        let (mut d, _) = dispatcher(table, &[0, 10, 20]);
        let x = KeyInput::new("x", true, false, false, false);
        assert_eq!(d.dispatch_key(&x, &registry, &plain, false), Outcome::Consumed);
        let c = KeyInput::new("c", true, false, false, false);
        assert_eq!(d.dispatch_key(&c, &registry, &plain, false), Outcome::Executed("editor.exit".into()));
    }

    #[test]
    fn when_clauses_see_the_focus_adjusted_context_but_key_when_stays_raw() {
        // keymap.ts:706-716: a `when: editorTextFocus` binding skips the key
        // with a plain input focused (D4), while a `keyWhen` clause keeps
        // reading the raw context and still passes.
        let table = table(&[("editor.claim", "Ctrl+R")]);
        let registry = ActionRegistry::default();
        let s = spec("editor.claim");
        registry
            .register_with(
                None,
                ActionSpec { when: Some("editorTextFocus".into()), key_when: Some("projectOpen".into()), ..s },
            )
            .unwrap();
        let raw = keys(&[("editorTextFocus", ContextValue::Bool(true)), ("projectOpen", ContextValue::Bool(true))]);
        // The D4 overlay for a key with focus in a plain input.
        let mut when_ctx = raw.clone();
        when_ctx.insert("editorTextFocus".into(), ContextValue::Bool(false));
        let (mut d, _) = dispatcher(table, &[0, 10]);
        let r = KeyInput::new("r", true, false, false, false);
        assert_eq!(d.dispatch_key_with(&r, &registry, &raw, &when_ctx, false), Outcome::PassThrough);
        // Without the overlay the binding runs.
        assert_eq!(d.dispatch_key(&r, &registry, &raw, false), Outcome::Executed("editor.claim".into()));
    }
}
