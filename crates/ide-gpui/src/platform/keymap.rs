//! Keymap binding strings: parsing, normalization and equality.
//!
//! Port of `src/platform/keymap.ts`'s binding syntax. Bindings are parsed once
//! at registration into typed values; matching against real keystrokes happens
//! in the dispatcher bridge (a later wave).
//!
//! Grammar (from `STROKE_RE`/`DOUBLE_RE` in keymap.ts): zero or more modifiers
//! from `Ctrl Alt Shift Meta`, case-insensitive, joined with `+` to a key
//! token; whitespace separates the strokes of a chord (at most two); `Mod Mod`
//! and `Mod Mod+Key` are the double-modifier gestures; `swipeleft`/`swiperight`
//! are trackpad swipes; mouse shortcuts name the button (`Button4`) or wheel
//! direction (`WheelUp`), optionally with modifiers. The key token is any run
//! of non-whitespace non-`+` characters, or a literal `+`.

use std::fmt;

/// The four modifiers a binding can name (`MODIFIERS` in keymap.ts), in the
/// canonical order `normalizeBinding` emits them: `Ctrl Alt Shift Meta`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
}

const MOD_ORDER: [Modifier; 4] = [Modifier::Ctrl, Modifier::Alt, Modifier::Shift, Modifier::Meta];

impl Modifier {
    /// The canonical word (`normalizeBinding`'s MOD_ORDER spelling).
    pub fn name(self) -> &'static str {
        match self {
            Modifier::Ctrl => "Ctrl",
            Modifier::Alt => "Alt",
            Modifier::Shift => "Shift",
            Modifier::Meta => "Meta",
        }
    }

    fn from_token(token: &str) -> Option<Modifier> {
        match token.to_ascii_lowercase().as_str() {
            "ctrl" => Some(Modifier::Ctrl),
            "alt" => Some(Modifier::Alt),
            "shift" => Some(Modifier::Shift),
            "meta" => Some(Modifier::Meta),
            _ => None,
        }
    }
}

/// A key token: a typed character or a named key. Single characters are stored
/// uppercased (`normalizeBinding`: `key.length === 1 ? key.toUpperCase() : key`);
/// names of more than one character are kept verbatim, so `Up` and `up` are
/// different keys, exactly as in the TS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Name(String),
}

/// A mouse shortcut action (`MOUSE_KEY_RE` / `WHEEL_KEY_RE` in keymap.ts):
/// buttons are 1-based (`Button1` = left, `Button4` = back side button), or the
/// vertical wheel direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MouseAction {
    Button(u32),
    WheelUp,
    WheelDown,
}

/// One stroke of a chord: modifiers plus a key, or modifiers plus a mouse
/// action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stroke {
    Key { mods: Vec<Modifier>, key: Key },
    Mouse { mods: Vec<Modifier>, action: MouseAction },
}

/// Trackpad page-swipe bindings (`swipeleft` / `swiperight`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwipeDirection {
    Left,
    Right,
}

/// A parsed binding. Chords are the `Sequence` of their strokes; the
/// double-modifier gestures (`Shift Shift`, `Alt Alt+Up`) and page swipes are
/// their own shapes, as in `parseDoubleModifier` and the swipe branch of
/// `isValidBinding`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    Sequence(Vec<Stroke>),
    DoubleModifier { modifier: Modifier, key: Option<Key> },
    Swipe(SwipeDirection),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeymapError {
    Empty,
    /// A chord has more than the two strokes `isValidBinding` allows.
    TooManyStrokes(usize),
    /// Wheel shortcuts stand alone (`strokes.length === 1 && STROKE_RE.test(b)`).
    WheelInChord,
    /// A stroke mentions a swipe but the binding is not exactly `swipeleft`/`swiperight`.
    BadSwipe,
    /// A stroke ends in `+` without a key, e.g. `Meta+`.
    MissingKey,
    /// A token before the key is not one of the four modifiers, e.g. `Foo+O`.
    UnknownModifier(String),
}

impl fmt::Display for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeymapError::Empty => write!(f, "empty binding"),
            KeymapError::TooManyStrokes(n) => write!(f, "a chord has at most two strokes, got {n}"),
            KeymapError::WheelInChord => write!(f, "a wheel shortcut cannot combine with other strokes"),
            KeymapError::BadSwipe => write!(f, "expected the binding to be swipeleft or swiperight"),
            KeymapError::MissingKey => write!(f, "missing key after the modifiers"),
            KeymapError::UnknownModifier(token) => write!(f, "unknown modifier '{token}'"),
        }
    }
}

impl std::error::Error for KeymapError {}

/// The key token of a stroke: everything after the last `+`, as in the
/// `b.split("+").pop()` of `isMouseBinding` and `isWheelBinding`. `None` when
/// the stroke is empty or ends with `+`.
fn key_token(stroke: &str) -> Option<&str> {
    stroke.split('+').next_back().filter(|k| !k.is_empty())
}

/// `WHEEL_KEY_RE` = `/^Wheel(Up|Down)$/i`.
fn wheel_action(token: &str) -> Option<MouseAction> {
    match token.to_ascii_lowercase().as_str() {
        "wheelup" => Some(MouseAction::WheelUp),
        "wheeldown" => Some(MouseAction::WheelDown),
        _ => None,
    }
}

/// `MOUSE_KEY_RE` = `/^Button(\d+)$/i`.
fn button_action(token: &str) -> Option<MouseAction> {
    let lower = token.to_ascii_lowercase();
    let digits = lower.strip_prefix("button")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(MouseAction::Button(digits.parse().ok()?))
}

/// `TRUE` for tokens ending in `swipeleft`/`swiperight` case-insensitively, as
/// in the `/swipe(left|right)$/i` guard of `isValidBinding`.
fn mentions_swipe(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    lower.ends_with("swipeleft") || lower.ends_with("swiperight")
}

/// Whether a binding is a wheel shortcut (`isWheelBinding` in keymap.ts).
pub fn is_wheel_binding(binding: &Binding) -> bool {
    matches!(binding, Binding::Sequence(strokes)
        if matches!(strokes.as_slice(), [Stroke::Mouse { action: MouseAction::WheelUp | MouseAction::WheelDown, .. }]))
}

/// Whether a binding is a mouse button or wheel shortcut (`isMouseBinding`).
pub fn is_mouse_binding(binding: &Binding) -> bool {
    matches!(binding, Binding::Sequence(strokes)
        if matches!(strokes.as_slice(), [Stroke::Mouse { .. }]))
}

/// Normalizes a list of modifier tokens: unknown ones are errors, the rest are
/// deduplicated into the canonical `Ctrl Alt Shift Meta` order of
/// `normalizeBinding`'s `MOD_ORDER.filter(...)`, so `Shift+Meta+o` and
/// `meta+shift+O` compare equal.
fn normalize_mods(tokens: &[&str]) -> Result<Vec<Modifier>, KeymapError> {
    let mut present = [false; 4];
    for token in tokens {
        let Some(index) = MOD_ORDER.iter().position(|m| Modifier::from_token(token) == Some(*m)) else {
            return Err(KeymapError::UnknownModifier((*token).to_string()));
        };
        present[index] = true;
    }
    Ok(MOD_ORDER.iter().zip(present).filter_map(|(m, on)| on.then_some(*m)).collect())
}

/// The uppercased form of a one-character key token, or the verbatim name
/// for longer tokens. `toUpperCase` in keymap.ts (lines 143 and 355) is
/// per-character and can widen ("ß" → "SS"), so a widened key stays a name
/// and does not collapse onto the physical letter key.
fn key_of(token: &str) -> Key {
    if token.chars().count() == 1 {
        let up = token.to_uppercase();
        if up.chars().count() == 1 { Key::Char(up.chars().next().unwrap()) } else { Key::Name(up) }
    } else {
        Key::Name(token.to_string())
    }
}

/// One stroke of `Mod+…+Key` (or `Mod+…+Mouse`), the `STROKE_RE` grammar.
/// The key may be a literal `+` (`Ctrl++`), which `split('+')` renders as two
/// empty trailing tokens.
fn parse_stroke(stroke: &str) -> Result<Stroke, KeymapError> {
    let tokens: Vec<&str> = stroke.split('+').collect();
    let (mod_tokens, key) =
        if tokens.len() >= 2 && tokens[tokens.len() - 1].is_empty() && tokens[tokens.len() - 2].is_empty() {
            (&tokens[..tokens.len() - 2], "+")
        } else {
            let key = tokens[tokens.len() - 1];
            if key.is_empty() {
                return Err(KeymapError::MissingKey);
            }
            (&tokens[..tokens.len() - 1], key)
        };
    let mods = normalize_mods(mod_tokens)?;
    if let Some(action) = wheel_action(key) {
        return Ok(Stroke::Mouse { mods, action });
    }
    if let Some(action) = button_action(key) {
        return Ok(Stroke::Mouse { mods, action });
    }
    let key = key_of(key);
    Ok(Stroke::Key { mods, key })
}

/// `parseDoubleModifier`: `Mod Mod` (bare gesture) or `Mod Mod+Key`, both
/// modifiers the same one, case-insensitive, exactly one space. Returns `None`
/// when the shape does not match, including different modifiers (`Shift
/// Ctrl+O` falls through to the chord grammar, as in `isValidBinding`).
fn parse_double_modifier(binding: &str) -> Option<Result<Binding, KeymapError>> {
    let mut parts = binding.split(' ');
    let (first, second) = (parts.next()?, parts.next()?);
    if parts.next().is_some() || second.is_empty() || first.is_empty() {
        return None;
    }
    let modifier = Modifier::from_token(first)?;
    // `Shift+O` splits into the repeated modifier and the key.
    let key = match second.split_once('+') {
        // The bare gesture `Mod Mod`: the second token is the modifier alone.
        None => {
            return (Modifier::from_token(second) == Some(modifier))
                .then_some(Ok(Binding::DoubleModifier { modifier, key: None }));
        }
        Some((repeated, key)) => {
            if Modifier::from_token(repeated) != Some(modifier) {
                return None;
            }
            key
        }
    };
    if key.is_empty() {
        return None;
    }
    // `DOUBLE_RE`'s key is a literal `+` or any non-whitespace, non-`+` run.
    // Anything else (e.g. `Alt Alt+Shift+Up`) does not match the gesture and
    // falls through to the chord grammar, as `isValidBinding` does.
    let key = if key == "+" {
        Key::Char('+')
    } else if key.chars().any(|c| c.is_whitespace() || c == '+') {
        return None;
    } else {
        key_of(key)
    };
    Some(Ok(Binding::DoubleModifier { modifier, key: Some(key) }))
}

/// Parses a binding string (`isValidBinding` + `normalizeBinding` in
/// keymap.ts). Case-insensitive modifiers and mouse/wheel/swipe names;
/// single-character keys uppercase; everything else verbatim.
pub fn parse_binding(input: &str) -> Result<Binding, KeymapError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(KeymapError::Empty);
    }
    let strokes: Vec<&str> = trimmed.split_whitespace().collect();

    // Wheel shortcuts stand alone, checked before the double-modifier shape,
    // as in `isValidBinding`.
    if strokes.iter().any(|s| key_token(s).is_some_and(|k| wheel_action(k).is_some())) {
        if strokes.len() != 1 {
            return Err(KeymapError::WheelInChord);
        }
    } else if let Some(binding) = parse_double_modifier(trimmed) {
        return binding;
    } else if strokes.iter().any(|s| key_token(s).is_some_and(mentions_swipe)) {
        let lower = trimmed.to_ascii_lowercase();
        return match lower.as_str() {
            "swipeleft" => Ok(Binding::Swipe(SwipeDirection::Left)),
            "swiperight" => Ok(Binding::Swipe(SwipeDirection::Right)),
            _ => Err(KeymapError::BadSwipe),
        };
    }

    if strokes.len() > 2 {
        return Err(KeymapError::TooManyStrokes(strokes.len()));
    }
    let mut parsed = Vec::with_capacity(strokes.len());
    for stroke in &strokes {
        parsed.push(parse_stroke(stroke)?);
    }
    Ok(Binding::Sequence(parsed))
}

/// Whether two bindings are the same shortcut for dispatch. The TS dispatcher
/// compares normalized binding strings (`effectiveBindings().filter(([b]) =>
/// b === seq)`); parsed values are already normalized, so structural equality
/// matches it.
pub fn bindings_match(a: &Binding, b: &Binding) -> bool {
    a == b
}

/// Renders a parsed binding back in the canonical `normalizeBinding` string
/// form (keymap.ts:106-124): `Ctrl Alt Shift Meta` order, single-character
/// keys uppercase, double-modifier gestures `Mod Mod`/`Mod Mod+Key`, chords
/// space-separated. `parse_binding` normalizes, so this is the inverse.
pub fn binding_string(binding: &Binding) -> String {
    fn stroke_string<S: AsRef<str>>(mods: &[Modifier], key: S) -> String {
        let mut out = String::new();
        for m in mods {
            out.push_str(m.name());
            out.push('+');
        }
        out.push_str(key.as_ref());
        out
    }
    match binding {
        Binding::Sequence(strokes) => strokes
            .iter()
            .map(|s| match s {
                Stroke::Key { mods, key } => stroke_string(
                    mods,
                    match key {
                        Key::Char(c) => c.to_string(),
                        Key::Name(n) => n.clone(),
                    },
                ),
                Stroke::Mouse { mods, action } => stroke_string(
                    mods,
                    match action {
                        MouseAction::Button(n) => format!("Button{n}"),
                        MouseAction::WheelUp => "WheelUp".into(),
                        MouseAction::WheelDown => "WheelDown".into(),
                    },
                ),
            })
            .collect::<Vec<_>>()
            .join(" "),
        Binding::DoubleModifier { modifier, key: None } => {
            format!("{} {}", modifier.name(), modifier.name())
        }
        Binding::DoubleModifier { modifier, key: Some(key) } => match key {
            Key::Char(c) => format!("{} {}+{c}", modifier.name(), modifier.name()),
            Key::Name(n) => format!("{} {}+{n}", modifier.name(), modifier.name()),
        },
        Binding::Swipe(SwipeDirection::Left) => "swipeleft".into(),
        Binding::Swipe(SwipeDirection::Right) => "swiperight".into(),
    }
}

/// `formatBinding`'s SYMBOLS table (keymap.ts:474-493): macOS menu glyphs and
/// arrow names, shared by the keyboard and mouse display paths.
fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "Meta" => "⌘",
        "Ctrl" => "⌃",
        "Alt" => "⌥",
        "Shift" => "⇧",
        "Enter" => "↵",
        "Escape" => "⎋",
        "Tab" => "⇥",
        "Backspace" => "⌫",
        "Delete" => "⌦",
        "Up" => "↑",
        "Down" => "↓",
        "Left" => "←",
        "Right" => "→",
        "Space" => "Space",
        "PageUp" => "⇞",
        "PageDown" => "⇟",
        _ => return None,
    })
}

/// `KEY_LABELS` (keymap.ts:495-500): numpad keys keep their wordy names.
fn key_label(name: &str) -> Option<&'static str> {
    Some(match name {
        "NumpadAdd" => "NumPad +",
        "NumpadSubtract" => "NumPad -",
        "NumpadMultiply" => "NumPad *",
        "NumpadDivide" => "NumPad /",
        _ => return None,
    })
}

/// One stroke as `formatBinding` prints it (keymap.ts:498-525): the key's
/// text (glyph / label / verbatim) after the modifiers, joined `+` on
/// Windows/Linux and glued on macOS.
fn format_stroke(mods: &[Modifier], key_text: &str, mac: bool, out: &mut String) {
    if mac {
        for m in mods {
            out.push_str(modifier_name(m).and_then(symbol).unwrap_or_else(|| modifier_name(m).unwrap()));
        }
        out.push_str(key_text);
    } else {
        for m in mods {
            out.push_str(modifier_name(m).unwrap());
            out.push('+');
        }
        out.push_str(key_text);
    }
}

fn modifier_name(m: &Modifier) -> Option<&'static str> {
    Some(match m {
        Modifier::Ctrl => "Ctrl",
        Modifier::Alt => "Alt",
        Modifier::Shift => "Shift",
        Modifier::Meta => "Meta",
    })
}

fn key_text(key: &Key, mac: bool) -> String {
    match key {
        Key::Char(c) => c.to_string(),
        // keymap.ts:512/523: symbols are the mac table, `KEY_LABELS ?? key`
        // is the non-mac spelling (Escape stays "Escape", not "⎋"); the
        // arrows keep their glyphs on both platforms.
        Key::Name(name) => {
            let resolved = if mac {
                symbol(name).or_else(|| key_label(name))
            } else {
                key_label(name).or_else(|| arrow_symbol(name))
            };
            resolved.unwrap_or(name.as_str()).to_string()
        }
    }
}

/// The arrow glyphs, kept on the non-mac spelling too.
fn arrow_symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "Up" => "↑",
        "Down" => "↓",
        "Left" => "←",
        "Right" => "→",
        _ => return None,
    })
}

fn mouse_text(action: &MouseAction) -> String {
    match action {
        // `formatBinding`'s hardcoded first three (keymap.ts:505-509); the
        // rest read "<key> Click".
        MouseAction::Button(1) => "Left Click".to_string(),
        MouseAction::Button(2) => "Middle Click".to_string(),
        MouseAction::WheelUp => "Wheel Up".to_string(),
        MouseAction::WheelDown => "Wheel Down".to_string(),
        MouseAction::Button(n) => format!("Button{n} Click"),
    }
}

/// `formatBinding` (keymap.ts:498): human display of a parsed binding.
/// macOS: `Meta+Shift+O` → `⇧⌘O`, `Shift Shift` → `⇧⇧`, chords stay
/// space-separated. Windows/Linux: `Ctrl+Shift+N`, chords as
/// `Ctrl+K, Ctrl+I`. Mouse shortcuts render `Left Click` / `Wheel Up` /
/// `Button4 Click` with modifiers per platform. Caller-localizable strings
/// ("Wheel Up", "Middle Click") come back English here; the shell runs the
/// whole result through `tx_template`, whose exact lookup misses a mixed
/// glyph string and returns it as written, matching the TS passing `tx()`'s
/// already-translated part into a template.
pub fn format_binding(binding: &Binding, mac: bool) -> String {
    match binding {
        Binding::Swipe(dir) => match dir {
            SwipeDirection::Left => "SwipeLeft".to_string(),
            SwipeDirection::Right => "SwipeRight".to_string(),
        },
        Binding::DoubleModifier { modifier, key } => {
            if !mac {
                // The TS re-normalizes through the string form; the parsed
                // shape already is normalized, so print it directly.
                let mut out = String::new();
                out.push_str(modifier_name(modifier).unwrap());
                out.push_str(", ");
                out.push_str(modifier_name(modifier).unwrap());
                if let Some(key) = key {
                    out.push('+');
                    out.push_str(&key_text(key, mac));
                }
                out
            } else {
                let mut out = String::new();
                let glyph = symbol(modifier_name(modifier).unwrap()).unwrap();
                out.push_str(glyph);
                out.push_str(glyph);
                if let Some(key) = key {
                    out.push_str(&key_text(key, true));
                }
                out
            }
        }
        Binding::Sequence(strokes) => {
            let mut parts = Vec::with_capacity(strokes.len());
            for stroke in strokes {
                let mut part = String::new();
                match stroke {
                    Stroke::Key { mods, key } => {
                        format_stroke(mods, &key_text(key, mac), mac, &mut part);
                    }
                    Stroke::Mouse { mods, action } => {
                        format_stroke(mods, &mouse_text(action), mac, &mut part);
                    }
                }
                parts.push(part);
            }
            parts.join(if mac { " " } else { ", " })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(mods: &[Modifier], key: Key) -> Binding {
        Binding::Sequence(vec![Stroke::Key { mods: mods.to_vec(), key }])
    }

    fn mouse(mods: &[Modifier], action: MouseAction) -> Binding {
        Binding::Sequence(vec![Stroke::Mouse { mods: mods.to_vec(), action }])
    }

    #[test]
    fn single_key() {
        assert_eq!(parse_binding("F8"), Ok(key(&[], Key::Name("F8".into()))));
        assert_eq!(parse_binding("Escape"), Ok(key(&[], Key::Name("Escape".into()))));
        assert_eq!(parse_binding("o"), Ok(key(&[], Key::Char('O'))));
    }

    #[test]
    fn literal_plus_key() {
        // `Ctrl++` binds Ctrl and the `+` key (`STROKE_RE`'s `\+$` branch).
        assert_eq!(parse_binding("Ctrl++"), Ok(key(&[Modifier::Ctrl], Key::Char('+'))));
        assert_eq!(parse_binding("+"), Ok(key(&[], Key::Char('+'))));
    }

    #[test]
    fn widened_uppercase_keeps_the_full_string() {
        // keymap.ts line 143 (`key.toUpperCase()` on the string): "ß" has no
        // single-char uppercase, so the binding names "SS" and must not
        // collide with the physical S key.
        assert_eq!(parse_binding("Ctrl+ß"), Ok(key(&[Modifier::Ctrl], Key::Name("SS".into()))));
        assert_ne!(parse_binding("Ctrl+ß").unwrap(), key(&[Modifier::Ctrl], Key::Char('S')));
    }

    #[test]
    fn every_modifier() {
        assert_eq!(parse_binding("Ctrl+A"), Ok(key(&[Modifier::Ctrl], Key::Char('A'))));
        assert_eq!(parse_binding("Alt+F7"), Ok(key(&[Modifier::Alt], Key::Name("F7".into()))));
        assert_eq!(parse_binding("Shift+Tab"), Ok(key(&[Modifier::Shift], Key::Name("Tab".into()))));
        assert_eq!(parse_binding("Meta+Shift+O"), Ok(key(&[Modifier::Shift, Modifier::Meta], Key::Char('O'))));
    }

    #[test]
    fn modifier_case_and_order_normalize() {
        // `normalizeBinding` sorts into Ctrl, Alt, Shift, Meta order, so
        // `meta+shift+o` == `Shift+Meta+O`.
        assert_eq!(parse_binding("meta+shift+o"), Ok(key(&[Modifier::Shift, Modifier::Meta], Key::Char('O'))));
        assert!(bindings_match(&parse_binding("meta+shift+o").unwrap(), &parse_binding("Shift+Meta+O").unwrap(),));
    }

    #[test]
    fn duplicated_modifier_in_stroke() {
        // `Ctrl+Ctrl` is a key named Ctrl under Ctrl; the TS grammar allows it.
        assert_eq!(parse_binding("Ctrl+Ctrl"), Ok(key(&[Modifier::Ctrl], Key::Name("Ctrl".into()))));
    }

    #[test]
    fn chord() {
        let a = parse_binding("Meta+K Meta+C").unwrap();
        let b = parse_binding("meta+k meta+c").unwrap();
        assert_eq!(a, b);
        let Binding::Sequence(strokes) = a else { panic!("expected a sequence") };
        assert_eq!(strokes.len(), 2);
        assert!(bindings_match(&parse_binding("Ctrl+K Ctrl+I").unwrap(), &parse_binding("ctrl+k ctrl+i").unwrap()));
    }

    #[test]
    fn trailing_and_leading_space_trim() {
        assert_eq!(parse_binding("  Ctrl+A  "), Ok(key(&[Modifier::Ctrl], Key::Char('A'))));
    }

    #[test]
    fn double_modifier_bare() {
        assert_eq!(parse_binding("Shift Shift"), Ok(Binding::DoubleModifier { modifier: Modifier::Shift, key: None }));
        assert_eq!(parse_binding("ctrl ctrl"), Ok(Binding::DoubleModifier { modifier: Modifier::Ctrl, key: None }));
    }

    #[test]
    fn double_modifier_with_key() {
        let expected = Binding::DoubleModifier { modifier: Modifier::Alt, key: Some(Key::Name("Up".into())) };
        assert_eq!(parse_binding("Alt Alt+Up"), Ok(expected.clone()));
        // Multi-character keys stay verbatim (parseDoubleModifier only
        // uppercases `key.length === 1`).
        assert_eq!(
            parse_binding("alt alt+up"),
            Ok(Binding::DoubleModifier { modifier: Modifier::Alt, key: Some(Key::Name("up".into())) })
        );
        // A single-character key is uppercased (`parseDoubleModifier`).
        assert_eq!(
            parse_binding("Meta Meta+f"),
            Ok(Binding::DoubleModifier { modifier: Modifier::Meta, key: Some(Key::Char('F')) })
        );
    }

    #[test]
    fn double_modifier_two_spaces_is_chord() {
        // `DOUBLE_RE` has exactly one space, so this is a two-stroke chord of
        // keys named Shift.
        let Binding::Sequence(strokes) = parse_binding("Shift  Shift").unwrap() else {
            panic!("expected a sequence");
        };
        assert_eq!(strokes.len(), 2);
    }

    #[test]
    fn double_modifier_mismatch_falls_through_to_chord() {
        let Binding::Sequence(strokes) = parse_binding("Shift Ctrl+O").unwrap() else {
            panic!("expected a sequence");
        };
        assert_eq!(strokes.len(), 2);
    }

    #[test]
    fn mouse_button() {
        assert_eq!(parse_binding("Button4"), Ok(mouse(&[], MouseAction::Button(4))));
        assert_eq!(parse_binding("Meta+Button1"), Ok(mouse(&[Modifier::Meta], MouseAction::Button(1))));
        assert_eq!(parse_binding("button4"), Ok(mouse(&[], MouseAction::Button(4))));
        // `/i` on MOUSE_KEY_RE: any casing parses.
        assert_eq!(parse_binding("BUTTON1"), Ok(mouse(&[], MouseAction::Button(1))));
        assert_eq!(parse_binding("BuTtOn2"), Ok(mouse(&[], MouseAction::Button(2))));
    }

    #[test]
    fn wheel() {
        assert_eq!(parse_binding("WheelUp"), Ok(mouse(&[], MouseAction::WheelUp)));
        assert_eq!(parse_binding("Ctrl+WheelDown"), Ok(mouse(&[Modifier::Ctrl], MouseAction::WheelDown)));
        assert_eq!(parse_binding("wheelup"), Ok(mouse(&[], MouseAction::WheelUp)));
        assert!(is_wheel_binding(&parse_binding("WheelUp").unwrap()));
        assert!(is_mouse_binding(&parse_binding("Button4").unwrap()));
        assert!(!is_wheel_binding(&parse_binding("Button4").unwrap()));
    }

    #[test]
    fn swipe() {
        assert_eq!(parse_binding("swipeleft"), Ok(Binding::Swipe(SwipeDirection::Left)));
        assert_eq!(parse_binding("SwipeRight"), Ok(Binding::Swipe(SwipeDirection::Right)));
        assert!(parse_binding("Meta+swipeleft").is_err());
    }

    #[test]
    fn errors() {
        assert!(matches!(parse_binding(""), Err(KeymapError::Empty)));
        assert!(matches!(parse_binding("   "), Err(KeymapError::Empty)));
        assert!(matches!(parse_binding("Meta+"), Err(KeymapError::MissingKey)));
        match parse_binding("Foo+O") {
            Err(KeymapError::UnknownModifier(t)) => assert_eq!(t, "Foo"),
            other => panic!("expected UnknownModifier, got {other:?}"),
        }
        assert!(matches!(parse_binding("A B C"), Err(KeymapError::TooManyStrokes(3))));
        assert!(matches!(parse_binding("Meta+K WheelUp"), Err(KeymapError::WheelInChord)));
        assert!(parse_binding("Ctrl++").is_ok());
        assert!(parse_binding("Ctrl A").is_ok());
    }

    #[test]
    fn error_display_is_lowercase_english() {
        assert_eq!(parse_binding("Foo+O").unwrap_err().to_string(), "unknown modifier 'Foo'");
        assert_eq!(parse_binding("").unwrap_err().to_string(), "empty binding");
    }

    #[test]
    fn format_binding_mac_glyphs() {
        // keymap.ts:498's doc line: `Meta+Shift+O` → `⇧⌘O`, `Shift Shift` →
        // `⇧⇧`, `Alt Alt+Up` → `⌥⌥↑`, chords stay space-separated.
        assert_eq!(format_binding(&parse_binding("Meta+Shift+O").unwrap(), true), "⇧⌘O");
        assert_eq!(format_binding(&parse_binding("Shift Shift").unwrap(), true), "⇧⇧");
        assert_eq!(format_binding(&parse_binding("Alt Alt+Up").unwrap(), true), "⌥⌥↑");
        assert_eq!(format_binding(&parse_binding("Ctrl+K Ctrl+I").unwrap(), true), "⌃K ⌃I");
        assert_eq!(format_binding(&parse_binding("F8").unwrap(), true), "F8");
        assert_eq!(format_binding(&parse_binding("Ctrl+F12").unwrap(), true), "⌃F12");
    }

    #[test]
    fn format_binding_windows_spelling() {
        // `Ctrl+Shift+N`, chords `Ctrl+K, Ctrl+I`, double modifiers `Shift, Shift`.
        assert_eq!(format_binding(&parse_binding("Ctrl+Shift+N").unwrap(), false), "Ctrl+Shift+N");
        assert_eq!(format_binding(&parse_binding("Ctrl+K Ctrl+I").unwrap(), false), "Ctrl+K, Ctrl+I");
        assert_eq!(format_binding(&parse_binding("Shift Shift").unwrap(), false), "Shift, Shift");
        assert_eq!(format_binding(&parse_binding("Ctrl Ctrl+Up").unwrap(), false), "Ctrl, Ctrl+↑");
        assert_eq!(format_binding(&parse_binding("Escape").unwrap(), false), "Escape");
    }

    #[test]
    fn format_binding_named_keys_and_mouse() {
        assert_eq!(format_binding(&parse_binding("Meta+Enter").unwrap(), true), "⌘↵");
        assert_eq!(format_binding(&parse_binding("Alt+Escape").unwrap(), true), "⌥⎋");
        assert_eq!(format_binding(&parse_binding("NumpadAdd").unwrap(), true), "NumPad +");
        // keymap.ts:504-509: Button1/2 and wheels get their words, other
        // buttons read "<key> Click"; modifiers glue on mac, `+` elsewhere.
        assert_eq!(format_binding(&parse_binding("Alt+Shift+Button1").unwrap(), true), "⌥⇧Left Click");
        assert_eq!(format_binding(&parse_binding("Button2").unwrap(), false), "Middle Click");
        assert_eq!(format_binding(&parse_binding("Ctrl+WheelUp").unwrap(), false), "Ctrl+Wheel Up");
        assert_eq!(format_binding(&parse_binding("Button4").unwrap(), true), "Button4 Click");
    }
}
