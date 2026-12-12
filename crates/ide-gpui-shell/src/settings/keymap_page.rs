//! The Settings › Keymap page: `KeymapPage.tsx` + `keymap/model.ts` +
//! `keymap/groups.ts` ported for the GPUI shell. This top section is plain
//! data, unit-testable without a window; the UI section below renders it.
//!
//! Edits stage the `keymap`, `keymapOverrides` (bundled keymaps) and
//! `customKeymaps` (user keymaps) settings, Global scope, through the same
//! `settings_set` route the row pages use. After each commit the live
//! dispatcher's table is rebuilt from preset + overrides (the
//! `preset_switch` route).

use std::collections::{BTreeMap, HashMap, HashSet};

use ide_core::settings::{CustomKeymap, Settings};
use ide_gpui::platform::context::{ContextKeys, ContextValue, parse_when};
use ide_gpui::platform::keymap::{Binding, binding_string, parse_binding};

/// `PRESET_TITLES` (keymap.ts:61-73).
pub fn preset_title(id: &str) -> Option<&'static str> {
    Some(match id {
        "intellij-macos" => "macOS",
        "intellij-windows" => "Windows",
        "vscode-macos" => "VS Code (macOS)",
        "vscode-windows" => "VS Code (Windows)",
        "eclipse-macos" => "Eclipse (macOS)",
        "eclipse-windows" => "Eclipse",
        "netbeans-macos" => "NetBeans (macOS)",
        "netbeans-windows" => "NetBeans",
        "visualstudio-macos" => "Visual Studio (macOS)",
        "visualstudio-windows" => "Visual Studio",
        "resharper-macos" => "ReSharper (macOS)",
        "resharper-windows" => "ReSharper",
        _ => return None,
    })
}

/// `defaultPreset()` (keymap.ts:43-45); this port ships macOS hosts only,
/// so the default is always IDEA's macOS keymap.
pub fn default_preset() -> &'static str {
    "intellij-macos"
}

/// Whether `id` names a bundled preset: the twelve of `PRESET_ORDER`,
/// which is what `presets.json` ships.
pub fn is_preset(id: &str) -> bool {
    ide_gpui::platform::keymaps::preset_names().contains(&id)
}

/// One action as the tree needs it: `allActions()` fields (actions.ts:28-71)
/// reduced to the keymap editor's slice. The registry maps into this.
#[derive(Clone, Debug)]
pub struct KeymapAction {
    pub id: String,
    pub title: String,
    pub category: Option<String>,
    pub keywords: Vec<String>,
    pub hidden: bool,
    pub keymap: bool,
    /// `when`/`keyWhen` source text, for conflict overlap. The shell's
    /// actions hold parsed expressions already; the plain-data core parses
    /// the text itself so tests need no registry.
    pub when: Option<String>,
    pub key_when: Option<String>,
}

/// The editing state of one keymap (KeymapDraft, model.ts:316-318): the
/// base preset plus its overrides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeymapDraft {
    pub preset: String,
    /// Action id → normalized bindings; an empty list unbinds. Same shape
    /// as `Settings::keymap_overrides`.
    pub overrides: BTreeMap<String, Vec<String>>,
}

/// `normalizeBinding` (keymap.ts:106-124) over a raw string: parse, then
/// render the canonical form. `None` when the string does not parse.
pub fn normalize_binding(raw: &str) -> Option<String> {
    parse_binding(raw).ok().map(|b| binding_string(&b))
}

/// `presetBindings` (keymap.ts:271-274) minus the extensions layer: the
/// bundled preset's bindings, normalized. Extensions do not ship in this
/// port yet, so `platformPreset` is the preset itself.
pub fn preset_bindings(preset: &str, id: &str) -> Vec<String> {
    ide_gpui::platform::keymaps::bindings_str(preset)
        .into_iter()
        .find(|(pid, _)| pid == id)
        .map(|(_, keys)| keys.iter().filter_map(|k| normalize_binding(k)).collect())
        .unwrap_or_default()
}

/// `resolveBindings` (model.ts:30-32): the draft's overrides for `id`, or
/// the preset's bindings.
pub fn resolve_bindings(draft: &KeymapDraft, id: &str) -> Vec<String> {
    draft.overrides.get(id).cloned().unwrap_or_else(|| preset_bindings(&draft.preset, id))
}

/// `isKeymapAction` (model.ts:35-42): hidden actions stay configurable
/// while they have shortcuts of their own.
pub fn is_keymap_action(action: &KeymapAction, draft: &KeymapDraft) -> bool {
    !action.hidden
        || action.keymap
        || draft.overrides.contains_key(&action.id)
        || !preset_bindings(&draft.preset, &action.id).is_empty()
}

/// `isModified` (model.ts:44-46).
pub fn is_modified(draft: &KeymapDraft, id: &str) -> bool {
    draft.overrides.contains_key(id)
}

/// The `withBindings` rule (keymap.ts:1304-1311): sets `id`'s full binding
/// list, dropping the override when it equals the preset's.
pub fn with_bindings(draft: &KeymapDraft, id: &str, bindings: Vec<String>) -> BTreeMap<String, Vec<String>> {
    let list = dedup(bindings.iter().filter_map(|b| normalize_binding(b)).collect());
    let mut overrides = draft.overrides.clone();
    let preset = preset_bindings(&draft.preset, id);
    if preset == list {
        overrides.remove(id);
    } else {
        overrides.insert(id.to_string(), list);
    }
    overrides
}

/// `[...new Set(...)]` of `withBindings`: order-preserving dedup.
fn dedup(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|x| seen.insert(x.clone())).collect()
}

/// `addBinding` (model.ts:48-50).
pub fn add_binding(draft: &KeymapDraft, id: &str, binding: &str) -> BTreeMap<String, Vec<String>> {
    let mut keys = resolve_bindings(draft, id);
    keys.push(binding.to_string());
    with_bindings(draft, id, keys)
}

/// `removeBinding` (model.ts:52-59).
pub fn remove_binding(draft: &KeymapDraft, id: &str, binding: &str) -> BTreeMap<String, Vec<String>> {
    let normalized = normalize_binding(binding).unwrap_or_else(|| binding.to_string());
    let keys: Vec<String> = resolve_bindings(draft, id).into_iter().filter(|x| x != &normalized).collect();
    with_bindings(draft, id, keys)
}

/// `resetBindings` (model.ts:61-65).
pub fn reset_bindings(draft: &KeymapDraft, id: &str) -> BTreeMap<String, Vec<String>> {
    let mut overrides = draft.overrides.clone();
    overrides.remove(id);
    overrides
}

/// `switchPreset` (model.ts:68-72): re-bases the overrides on another
/// preset, dropping those that equal the new defaults.
pub fn switch_preset(draft: &KeymapDraft, preset: &str) -> KeymapDraft {
    let mut next = KeymapDraft { preset: preset.to_string(), overrides: BTreeMap::new() };
    for (id, keys) in &draft.overrides {
        next.overrides = with_bindings(&next, id, keys.clone());
    }
    next
}

/// `activeDraft` (model.ts:319-323): a custom keymap is its parent preset
/// plus its own overrides; a bundled id carries the bundled overrides; an
/// unknown id falls back to the default preset.
pub fn active_draft(
    selected: &str,
    bundled_overrides: BTreeMap<String, Vec<String>>,
    customs: &BTreeMap<String, CustomKeymap>,
) -> KeymapDraft {
    if !is_preset(selected)
        && let Some(custom) = customs.get(selected)
    {
        let preset = if is_preset(&custom.parent) { custom.parent.clone() } else { default_preset().to_string() };
        return KeymapDraft { preset, overrides: custom.overrides.clone() };
    }
    let preset = if is_preset(selected) { selected.to_string() } else { default_preset().to_string() };
    KeymapDraft { preset, overrides: bundled_overrides }
}

/// `keymapName` (model.ts:326-328).
pub fn keymap_name(id: &str, customs: &BTreeMap<String, CustomKeymap>) -> String {
    if let Some(k) = customs.get(id) {
        return k.name.clone();
    }
    preset_title(id).unwrap_or(id).to_string()
}

/// `copyName` (model.ts:331-336): `"<name> copy"`, then `"<name> copy 2"`…
pub fn copy_name(name: &str, customs: &BTreeMap<String, CustomKeymap>) -> String {
    let mut taken: HashSet<String> = customs.values().map(|k| k.name.clone()).collect();
    taken
        .extend(ide_gpui::platform::keymaps::preset_names().iter().filter_map(|id| preset_title(id)).map(String::from));
    let base = format!("{name} copy");
    if !taken.contains(&base) {
        return base;
    }
    for i in 2.. {
        let candidate = format!("{base} {i}");
        if !taken.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!("the counter always finds a free name")
}

/// `customKeymapId` (keymap.ts:1287-1295).
pub fn custom_keymap_id(name: &str, customs: &BTreeMap<String, CustomKeymap>) -> String {
    let lowered = name.to_lowercase();
    let mut slug = String::new();
    let mut in_run = false;
    for c in lowered.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
            in_run = false;
        } else if !in_run && !slug.is_empty() {
            slug.push('-');
            in_run = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    let slug = if slug.is_empty() { "keymap".to_string() } else { slug };
    let taken = |id: &str| customs.contains_key(id) || is_preset(id);
    let mut id = format!("custom.{slug}");
    let mut i = 2;
    while taken(&id) {
        id = format!("custom.{slug}-{i}");
        i += 1;
    }
    id
}

/// `validateKeymapName` (model.ts:339-345): `None` when valid, else the
/// error's English source text (the caller renders it through the catalog).
pub fn validate_keymap_name(
    name: &str,
    customs: &BTreeMap<String, CustomKeymap>,
    own_id: Option<&str>,
) -> Option<&'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Some("Keymap name cannot be empty");
    }
    let clashes = ide_gpui::platform::keymaps::preset_names().iter().any(|id| preset_title(id) == Some(trimmed))
        || customs.iter().any(|(id, k)| Some(id.as_str()) != own_id && k.name == trimmed);
    clashes.then_some("Keymap '{name}' already exists")
}

/// `duplicateKeymap` (model.ts:348-358).
pub fn duplicate_keymap(
    draft: &KeymapDraft,
    customs: &BTreeMap<String, CustomKeymap>,
    name: &str,
) -> (String, BTreeMap<String, CustomKeymap>) {
    let id = custom_keymap_id(name, customs);
    let mut next = customs.clone();
    next.insert(
        id.clone(),
        CustomKeymap {
            name: name.trim().to_string(),
            parent: draft.preset.clone(),
            overrides: draft.overrides.clone(),
        },
    );
    (id, next)
}

/// `renameKeymap` (model.ts:360-363).
pub fn rename_keymap(customs: &BTreeMap<String, CustomKeymap>, id: &str, name: &str) -> BTreeMap<String, CustomKeymap> {
    let mut next = customs.clone();
    if let Some(k) = next.get_mut(id) {
        k.name = name.trim().to_string();
    }
    next
}

/// `deleteKeymap` (model.ts:366-369): removes the keymap; the selection
/// falls back to its parent preset.
pub fn delete_keymap(customs: &BTreeMap<String, CustomKeymap>, id: &str) -> (BTreeMap<String, CustomKeymap>, String) {
    let mut next = customs.clone();
    let removed = next.remove(id);
    let selected = match &removed {
        Some(k) if is_preset(&k.parent) => k.parent.clone(),
        _ => default_preset().to_string(),
    };
    (next, selected)
}

/// `withCustomOverrides` (model.ts:372-375).
pub fn with_custom_overrides(
    customs: &BTreeMap<String, CustomKeymap>,
    id: &str,
    overrides: BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, CustomKeymap> {
    let mut next = customs.clone();
    if let Some(k) = next.get_mut(id) {
        k.overrides = overrides;
    }
    next
}

// ---------------------------------------------------------------------------
// Shortcut search (model.ts:200-305)

/// One parsed query stroke (`QueryStroke`, model.ts:233-236).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueryStroke {
    pub mods: HashSet<&'static str>,
    pub key: Option<String>,
}

/// `MODIFIER_ALIASES` (model.ts:200-217). Case-insensitive on the input
/// side, canonical modifier words out.
fn modifier_alias(token: &str) -> Option<&'static str> {
    Some(match token.to_lowercase().as_str() {
        "ctrl" | "control" | "ctl" | "⌃" => "Ctrl",
        "alt" | "option" | "opt" | "⌥" => "Alt",
        "shift" | "⇧" => "Shift",
        "meta" | "cmd" | "command" | "super" | "win" | "⌘" => "Meta",
        _ => return None,
    })
}

/// `KEY_ALIASES` (model.ts:219-231), on the already-lowercased token.
fn key_alias(token: &str) -> Option<&'static str> {
    Some(match token {
        "esc" => "escape",
        "return" => "enter",
        "↵" => "enter",
        "del" => "delete",
        "ins" => "insert",
        "pgup" => "pageup",
        "pgdn" => "pagedown",
        "↑" => "up",
        "↓" => "down",
        "←" => "left",
        "→" => "right",
        _ => return None,
    })
}

/// `parseShortcutQuery` (model.ts:244-273): typed shortcut text, or `None`
/// when the query does not look like one (needs a modifier, or a lone F-key).
pub fn parse_shortcut_query(query: &str) -> Option<Vec<QueryStroke>> {
    // MOD_SYMBOLS_RE turns `⇧⌘O` into ` ⇧+ ⌘+O`, so `⇧⌘O` spells Shift+Meta+O.
    let mut spaced = String::new();
    for c in query.trim().chars() {
        match c {
            '⌃' | '⌥' | '⇧' | '⌘' => {
                spaced.push(' ');
                spaced.push(c);
                spaced.push('+');
            }
            _ => spaced.push(c),
        }
    }
    // `\s*\+\s*` collapses to `+`; leading/trailing `+` runs drop.
    let mut collapsed = String::new();
    let mut chars = spaced.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '+' {
            collapsed.push('+');
            while matches!(chars.peek(), Some(' ')) {
                chars.next();
            }
        } else if c == ' ' {
            if !collapsed.ends_with('+') {
                collapsed.push(' ');
            }
        } else {
            collapsed.push(c);
        }
    }
    let trimmed = collapsed.trim_matches('+');
    if trimmed.is_empty() {
        return None;
    }
    let mut strokes: Vec<QueryStroke> = Vec::new();
    let mut pending: Option<QueryStroke> = None;
    for raw in trimmed.split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty()) {
        let mut stroke = pending.take().unwrap_or_default();
        for token in raw.split('+').filter(|t| !t.is_empty()) {
            if let Some(m) = modifier_alias(token) {
                stroke.mods.insert(m);
            } else if stroke.key.is_some() {
                return None;
            } else {
                let lower = token.to_lowercase();
                stroke.key = Some(key_alias(&lower).unwrap_or(&lower).to_string());
            }
        }
        // `ctrl shift n` spells one stroke: modifiers alone carry over.
        if stroke.key.is_none() {
            pending = Some(stroke);
        } else {
            strokes.push(stroke);
        }
    }
    if let Some(pending) = pending {
        strokes.push(pending);
    }
    let has_modifier = strokes.iter().any(|s| !s.mods.is_empty());
    let f_key = strokes.len() == 1
        && strokes[0].key.as_deref().is_some_and(|k| {
            k.strip_prefix('f')
                .is_some_and(|rest| !rest.is_empty() && rest.len() <= 2 && rest.bytes().all(|b| b.is_ascii_digit()))
        });
    (has_modifier || f_key).then_some(strokes)
}

/// `bindingStroke` (model.ts:277-287): one normalized binding stroke as the
/// query grammar sees it. The stroke comes pre-normalized, so the modifier
/// tokens are the canonical words.
fn binding_stroke(stroke: &str) -> QueryStroke {
    let parts: Vec<&str> = stroke.split('+').collect();
    let last = parts[parts.len() - 1];
    let mut mods: HashSet<&'static str> = parts[..parts.len() - 1].iter().filter_map(|m| modifier_alias(m)).collect();
    if matches!(last, "Ctrl" | "Alt" | "Shift" | "Meta") {
        // Double-modifier gestures (`Shift Shift`, `Alt Alt+Up`) have a
        // stroke made of a bare modifier.
        if let Some(m) = modifier_alias(last) {
            mods.insert(m);
        }
        QueryStroke { mods, key: None }
    } else {
        QueryStroke { mods, key: Some(last.to_lowercase()) }
    }
}

/// `shortcutQueryMatches` (model.ts:294-305).
pub fn shortcut_query_matches(bindings: &[String], query: &[QueryStroke]) -> bool {
    bindings.iter().any(|binding| {
        let strokes: Vec<QueryStroke> = binding.split(' ').map(binding_stroke).collect();
        if query.len() > strokes.len() {
            return false;
        }
        query.iter().enumerate().all(|(i, q)| {
            let b = &strokes[i];
            let last = i == query.len() - 1;
            if q.key.is_none() && last {
                return q.mods.iter().all(|m| b.mods.contains(m));
            }
            let same_key = q.key.as_deref().is_some_and(|k| b.key.as_deref() == Some(k));
            same_key && q.mods.len() == b.mods.len() && q.mods.iter().all(|m| b.mods.contains(m))
        })
    })
}

/// `bindingMatches` (model.ts:194-198): the by-shortcut recorder filter.
/// The recorded `strokes` normalize before comparing.
pub fn binding_matches(bindings: &[String], strokes: &str) -> bool {
    if strokes.is_empty() {
        return true;
    }
    let Some(query) = normalize_binding(strokes) else {
        return false;
    };
    let prefix = format!("{query} ");
    bindings.iter().any(|b| b == &query || b.starts_with(&prefix))
}

// ---------------------------------------------------------------------------
// `when` overlap and conflicts (model.ts:77-191)

/// `MAX_COMBINATIONS` (model.ts:79).
const MAX_COMBINATIONS: usize = 4096;

/// The value kinds the overlap enumerator stores (model.ts:81-88's
/// `literal` plus the two sentinels the domain seeds).
#[derive(Clone, Debug, PartialEq)]
enum DomainValue {
    Str(String),
    Num(f64),
    Bool(bool),
    /// The `\u0000other` sentinel: the key can hold something not named.
    Other,
    /// `undefined`: the key may be missing entirely.
    Unset,
}

impl DomainValue {
    fn as_context(&self) -> Option<ContextValue> {
        match self {
            DomainValue::Str(s) => Some(ContextValue::Str(s.clone())),
            DomainValue::Num(n) => Some(ContextValue::Num(*n)),
            DomainValue::Bool(b) => Some(ContextValue::Bool(*b)),
            DomainValue::Other | DomainValue::Unset => None,
        }
    }
}

/// `literal` (model.ts:81-86) over a comparison literal the scan extracted.
fn literal(raw: &str) -> DomainValue {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('\'') && trimmed.ends_with('\''))
            || (trimmed.starts_with('"') && trimmed.ends_with('"')))
    {
        return DomainValue::Str(trimmed[1..trimmed.len() - 1].to_string());
    }
    match trimmed {
        "true" => return DomainValue::Bool(true),
        "false" => return DomainValue::Bool(false),
        _ => {}
    }
    // `Number.isFinite(+raw)`: a numeric literal becomes a number, anything
    // else stays the raw word.
    match trimmed.parse::<f64>() {
        Ok(n) if trimmed.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) => DomainValue::Num(n),
        _ => DomainValue::Str(trimmed.to_string()),
    }
}

/// The `COMPARISON` regex (model.ts:77): `key == 'lit'` / `key != lit`
/// pairs, removed from the ident scan that follows.
fn split_comparisons(src: &str) -> (Vec<(String, DomainValue)>, String) {
    let bytes = src.as_bytes();
    let mut comparisons = Vec::new();
    let mut rest = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let is_op = (bytes[i] == b'=' && bytes.get(i + 1) == Some(&b'='))
            || (bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'='));
        if is_op {
            let ident_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | ':' | '/');
            // Key before: the ident run ending at the operator.
            let key_start = src[..i]
                .char_indices()
                .rev()
                .find(|(_, c)| !ident_char(*c))
                .map(|(idx, _)| idx + src[idx..].chars().next().map(char::len_utf8).unwrap_or(0))
                .unwrap_or(0);
            let key = &src[key_start..i];
            // Literal after: a quoted run or an ident run.
            let after = &src[i + 2..];
            let lead_trim = after.len() - after.trim_start().len();
            let trimmed = after.trim_start();
            let (lit_len, raw) = if trimmed.starts_with('\'') || trimmed.starts_with('"') {
                let quote = trimmed.chars().next().unwrap();
                match trimmed[1..].find(quote) {
                    Some(end) => (1 + end + 1, &trimmed[..end + 2]),
                    None => (0, ""),
                }
            } else {
                let end =
                    trimmed.char_indices().find(|(_, c)| !ident_char(*c)).map(|(idx, _)| idx).unwrap_or(trimmed.len());
                (end, &trimmed[..end])
            };
            if !key.is_empty() && lit_len > 0 {
                comparisons.push((key.to_string(), literal(raw)));
                // The regex replaced the whole comparison with a space.
                rest.push(' ');
                i = (i + 2 + lead_trim + lit_len).max(i + 2);
                continue;
            }
        }
        let ch = src[i..].chars().next().unwrap();
        rest.push(ch);
        i += ch.len_utf8();
    }
    (comparisons, rest)
}

/// The one focus location the enumerator is currently modelling
/// (model.ts:116's `locations` array).
#[derive(Clone, PartialEq)]
enum Location {
    None,
    Editor,
    ToolWindow,
    View(String),
}

/// `whensOverlap` (model.ts:98-142): whether two `when` clauses can be true
/// at the same time, by enumerating the context keys they mention (true /
/// unset / each compared literal / other). `editor…Focus` keys only hold in
/// the editor, a view key (`projectViewFocus`, `terminalFocus`…) only in
/// that view, `toolWindowFocus` in any view. Too many keys, or an
/// unparsable clause, counts as overlapping.
pub fn whens_overlap(a: Option<&str>, b: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (a.map(str::trim).filter(|s| !s.is_empty()), b.map(str::trim).filter(|s| !s.is_empty()))
    else {
        return true;
    };
    if a == b {
        return true;
    }
    let mut domain: HashMap<String, Vec<DomainValue>> = HashMap::new();
    let mut add = |key: &str, value: Option<DomainValue>| {
        let entry = domain
            .entry(key.to_string())
            .or_insert_with(|| vec![DomainValue::Bool(true), DomainValue::Unset, DomainValue::Other]);
        if let Some(v) = value
            && !entry.contains(&v)
        {
            entry.push(v);
        }
    };
    for src in [a, b] {
        let (comparisons, rest) = split_comparisons(src);
        for (key, value) in comparisons {
            add(&key, Some(value));
        }
        // IDENT over what the comparison scan left: bare keys.
        let mut ident = String::new();
        for c in rest.chars() {
            if c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | ':' | '/') {
                ident.push(c);
            } else if !ident.is_empty() {
                add(&ident, None);
                ident.clear();
            }
        }
        if !ident.is_empty() {
            add(&ident, None);
        }
    }
    let keys: Vec<String> = domain.keys().cloned().collect();
    let focus: Vec<String> = keys.iter().filter(|k| k.ends_with("Focus")).cloned().collect();
    let editor_keys: Vec<String> = focus.iter().filter(|k| k.starts_with("editor")).cloned().collect();
    let view_keys: Vec<String> =
        focus.iter().filter(|k| !k.starts_with("editor") && k.as_str() != "toolWindowFocus").cloned().collect();
    // Free variables: everything except the derived view / tool-window keys.
    let free: Vec<String> =
        keys.iter().filter(|k| !view_keys.contains(k) && k.as_str() != "toolWindowFocus").cloned().collect();
    // `editor…Focus` keys hold [true, false] regardless of their domain.
    let value_sets: Vec<Vec<DomainValue>> = free
        .iter()
        .map(|k| {
            if editor_keys.contains(k) {
                vec![DomainValue::Bool(true), DomainValue::Bool(false)]
            } else {
                domain.get(k).unwrap().clone()
            }
        })
        .collect();
    let per_location: usize = value_sets.iter().map(|v| v.len()).product::<usize>().max(1);
    let locations: Vec<Location> = {
        let mut v = vec![Location::None, Location::Editor, Location::ToolWindow];
        v.extend(view_keys.iter().cloned().map(Location::View));
        v
    };
    if per_location.saturating_mul(locations.len()) > MAX_COMBINATIONS {
        return true;
    }
    // An unparsable clause counts as overlapping (the TS try/catch).
    let (Ok(expr_a), Ok(expr_b)) = (parse_when(a), parse_when(b)) else {
        return true;
    };
    for loc in &locations {
        for mask in 0..per_location {
            let mut ctx = ContextKeys::new();
            let mut rem = mask;
            for (k, values) in free.iter().zip(&value_sets) {
                let value = &values[rem % values.len()];
                rem /= values.len();
                if let Some(cv) = value.as_context() {
                    ctx.insert(k.clone(), cv);
                }
            }
            let is_editor = *loc == Location::Editor;
            for k in &editor_keys {
                if !is_editor {
                    ctx.insert(k.clone(), ContextValue::Bool(false));
                }
            }
            if let Location::View(name) = loc {
                for k in &view_keys {
                    ctx.insert(k.clone(), ContextValue::Bool(k == name));
                }
            } else {
                for k in &view_keys {
                    ctx.insert(k.clone(), ContextValue::Bool(false));
                }
            }
            let tool_window = *loc == Location::ToolWindow
                || view_keys.iter().any(|k| matches!(loc, Location::View(name) if name == k));
            ctx.insert("toolWindowFocus".to_string(), ContextValue::Bool(tool_window));
            if expr_a.evaluate(&ctx) && expr_b.evaluate(&ctx) {
                return true;
            }
        }
    }
    false
}

/// One conflict (Conflict, model.ts:147-154).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub action_id: String,
    pub title: String,
    pub category: Option<String>,
    pub binding: String,
    /// `same`: identical binding; `prefix`: one is the first stroke of the
    /// other's chord.
    pub kind: &'static str,
}

/// `effectiveKeyWhen` (model.ts:157-162).
fn effective_key_when(when: Option<&str>, key_when: Option<&str>) -> Option<String> {
    let when = when.map(str::trim).filter(|s| !s.is_empty());
    let key_when = key_when.map(str::trim).filter(|s| !s.is_empty());
    match (when, key_when) {
        (Some(w), Some(k)) => Some(format!("({w}) && ({k})")),
        (Some(w), None) => Some(w.to_string()),
        (None, Some(k)) => Some(k.to_string()),
        (None, None) => None,
    }
}

/// `findConflicts` (model.ts:165-184): other actions whose bindings clash
/// with `binding` in an overlapping `when`/`keyWhen` context.
pub fn find_conflicts(draft: &KeymapDraft, binding: &str, action_id: &str, actions: &[KeymapAction]) -> Vec<Conflict> {
    let binding = normalize_binding(binding).unwrap_or_else(|| binding.to_string());
    let self_when = actions
        .iter()
        .find(|a| a.id == action_id)
        .and_then(|a| effective_key_when(a.when.as_deref(), a.key_when.as_deref()));
    let mut out = Vec::new();
    for other in actions {
        if other.id == action_id {
            continue;
        }
        let other_when = effective_key_when(other.when.as_deref(), other.key_when.as_deref());
        for ob in resolve_bindings(draft, &other.id) {
            let kind = if ob == binding {
                "same"
            } else if ob.starts_with(&format!("{binding} ")) || binding.starts_with(&format!("{ob} ")) {
                "prefix"
            } else {
                continue;
            };
            if !whens_overlap(self_when.as_deref(), other_when.as_deref()) {
                continue;
            }
            out.push(Conflict {
                action_id: other.id.clone(),
                title: other.title.clone(),
                category: other.category.clone(),
                binding: ob,
                kind,
            });
        }
    }
    // same before prefix, then by title (model.ts:183).
    out.sort_by(|x, y| {
        (x.kind == "prefix")
            .cmp(&(y.kind == "prefix"))
            .then_with(|| x.title.to_lowercase().cmp(&y.title.to_lowercase()))
    });
    out
}

/// `removeConflicts` (model.ts:187-191): overrides with every conflicting
/// assignment removed.
pub fn remove_conflicts(draft: &KeymapDraft, conflicts: &[Conflict]) -> BTreeMap<String, Vec<String>> {
    let mut overrides = draft.overrides.clone();
    for c in conflicts {
        let step = KeymapDraft { preset: draft.preset.clone(), overrides };
        overrides = remove_binding(&step, &c.action_id, &c.binding);
    }
    overrides
}

// ---------------------------------------------------------------------------
// The action tree (KeymapPage.tsx:65-165 + groups.ts)

pub const MAIN_MENU: &str = "Main Menu";
pub const EDITOR_ACTIONS: &str = "Editor Actions";
pub const TOOL_WINDOWS: &str = "Tool Windows";
pub const OTHER: &str = "Other";
pub const PLUGINS: &str = "Plugins";

/// `ROOT_ORDER` (groups.ts:16).
pub const ROOT_ORDER: [&str; 5] = [MAIN_MENU, EDITOR_ACTIONS, TOOL_WINDOWS, OTHER, PLUGINS];

/// `MAIN_MENU_ORDER` (groups.ts:19-31).
pub const MAIN_MENU_ORDER: [&str; 11] =
    ["File", "Edit", "View", "Navigate", "Code", "Refactor", "Run", "Tools", "Git", "Window", "Help"];

/// `CATEGORY_PATHS` (groups.ts:34-60).
fn category_path(category: &str) -> Option<Vec<&'static str>> {
    Some(match category {
        "File" => vec![MAIN_MENU, "File"],
        "Edit" => vec![MAIN_MENU, "Edit"],
        "Find" => vec![MAIN_MENU, "Edit", "Find"],
        "View" => vec![MAIN_MENU, "View"],
        "Navigate" => vec![MAIN_MENU, "Navigate"],
        "Bookmarks" => vec![MAIN_MENU, "Navigate", "Bookmarks"],
        "Code" => vec![MAIN_MENU, "Code"],
        "Folding" => vec![MAIN_MENU, "Code", "Folding"],
        "Code Completion" => vec![MAIN_MENU, "Code", "Code Completion"],
        "Refactor" => vec![MAIN_MENU, "Refactor"],
        "Run" => vec![MAIN_MENU, "Run"],
        "Debug" => vec![MAIN_MENU, "Run", "Debugging Actions"],
        "Test" => vec![MAIN_MENU, "Run", "Testing"],
        "Tools" => vec![MAIN_MENU, "Tools"],
        "Git" => vec![MAIN_MENU, "Git"],
        "VCS" => vec![MAIN_MENU, "Git"],
        "Window" => vec![MAIN_MENU, "Window"],
        "Help" => vec![MAIN_MENU, "Help"],
        "Editor" => vec![EDITOR_ACTIONS],
        "Editor Actions" => vec![EDITOR_ACTIONS],
        "Tool Windows" => vec![TOOL_WINDOWS],
        // IDEA lists the bundled Terminal plugin's actions under Plugins.
        "Terminal" => vec![PLUGINS, "Terminal"],
        "Plugins" => vec![PLUGINS],
        "Project View" => vec![OTHER, "Project View Popup Menu"],
        _ => return None,
    })
}

/// `groupPath` (groups.ts:63-68).
pub fn group_path(id: &str, category: Option<&str>) -> Vec<String> {
    if id.starts_with("plugin.") {
        return vec![PLUGINS.to_string(), category.unwrap_or(OTHER).to_string()];
    }
    let Some(cat) = category.map(str::trim).filter(|c| !c.is_empty()) else {
        return if id.starts_with("editor.") { vec![EDITOR_ACTIONS.to_string()] } else { vec![OTHER.to_string()] };
    };
    category_path(cat)
        .map(|p| p.into_iter().map(String::from).collect())
        .unwrap_or_else(|| vec![OTHER.to_string(), cat.to_string()])
}

/// `groupRank` (groups.ts:71-80).
pub fn group_rank(parent_path: &[String], name: &str) -> usize {
    let order: &[&str] = if parent_path.is_empty() {
        &ROOT_ORDER
    } else if parent_path.len() == 1 && parent_path[0] == MAIN_MENU {
        &MAIN_MENU_ORDER
    } else {
        &[]
    };
    order.iter().position(|n| *n == name).unwrap_or(order.len())
}

/// One tree node (KNode, KeymapPage.tsx:65-67).
#[derive(Clone, Debug)]
pub enum KNode {
    Group { name: String, path: Vec<String>, children: Vec<KNode> },
    Action { id: String, title: String, bindings: Vec<String>, modified: bool },
}

impl KNode {
    pub fn key(&self) -> String {
        match self {
            KNode::Group { path, .. } => format!("grp:{}", path.join("/")),
            KNode::Action { id, .. } => id.clone(),
        }
    }
}

/// `wordMatch` (ui/match.ts:16-22): contiguous substring, then word /
/// camel-hump starts. Returns matched indices, `None` on no match.
pub fn word_match(text: &str, query: &str) -> Option<Vec<usize>> {
    if query.is_empty() {
        return Some(Vec::new());
    }
    // The TS indexes UTF-16 code units; the tree only highlights, and the
    // catalog titles are BMP-safe today, so char indices serve.
    let chars: Vec<char> = text.chars().collect();
    let lower_chars: Vec<char> = text.to_lowercase().chars().collect();
    let query_chars: Vec<char> = query.to_lowercase().chars().collect();
    if let Some(at) = find_substring(&lower_chars, &query_chars) {
        return Some((0..query_chars.len()).map(|i| at + i).collect());
    }
    hump_match(&chars, &lower_chars, &query_chars)
}

fn find_substring(text: &[char], query: &[char]) -> Option<usize> {
    if query.is_empty() || query.len() > text.len() {
        return None;
    }
    (0..=text.len() - query.len()).find(|&at| &text[at..at + query.len()] == query)
}

/// `isWordStart` (match.ts:24-30).
fn is_word_start(text: &[char], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let prev = text[i - 1];
    let c = text[i];
    if matches!(prev, ' ' | '\t' | '_' | '-' | '.' | '/' | '\\' | ':') {
        return true;
    }
    c != c.to_lowercase().next().unwrap_or(c) && prev == prev.to_lowercase().next().unwrap_or(prev)
}

/// `humpMatch` (match.ts:32-48).
fn hump_match(text: &[char], lower: &[char], query: &[char]) -> Option<Vec<usize>> {
    let mut out: Vec<usize> = Vec::new();
    let mut qi = 0;
    let mut i = 0;
    while qi < query.len() && i < lower.len() {
        let matched = lower[i] == query[qi]
            && (if qi == 0 {
                is_word_start(text, i)
            } else {
                out.last().is_some_and(|last| *last == i.wrapping_sub(1)) || is_word_start(text, i)
            });
        if matched {
            out.push(i);
            qi += 1;
        }
        i += 1;
    }
    (qi == query.len()).then_some(out)
}

/// `buildKeymapTree` (KeymapPage.tsx:103-155): groups actions into IDEA's
/// keymap tree, applying the name / shortcut filters; empty groups drop.
pub fn build_keymap_tree(actions: &[KeymapAction], draft: &KeymapDraft, query: &str, shortcut: &str) -> Vec<KNode> {
    let q = query.to_lowercase();
    let typed_shortcut = if query.is_empty() { None } else { parse_shortcut_query(query) };
    // A synthetic root collects everything; its children become the roots.
    let mut root = KNode::Group { name: String::new(), path: Vec::new(), children: Vec::new() };
    for action in actions {
        let bindings = resolve_bindings(draft, &action.id);
        if !is_keymap_action(action, draft) {
            continue;
        }
        if !query.is_empty() {
            let title_hit = word_match(&action.title, query).is_some();
            let id_hit = action.id.to_lowercase().contains(&q);
            let keyword_hit = action.keywords.iter().any(|k| k.to_lowercase().contains(&q));
            let shortcut_hit = typed_shortcut.as_ref().is_some_and(|s| shortcut_query_matches(&bindings, s));
            if !title_hit && !(id_hit || keyword_hit || shortcut_hit) {
                continue;
            }
        }
        if !shortcut.is_empty() && !binding_matches(&bindings, shortcut) {
            continue;
        }
        let leaf = KNode::Action {
            id: action.id.clone(),
            title: action.title.clone(),
            bindings,
            modified: is_modified(draft, &action.id),
        };
        let path = group_path(&action.id, action.category.as_deref());
        insert_leaf(&mut root, &path, leaf);
    }
    sort_group(&mut root);
    match root {
        KNode::Group { children, .. } => children,
        KNode::Action { .. } => Vec::new(),
    }
}

/// `groupAt` (KeymapPage.tsx:111-125): descends `root` along `path`,
/// creating each missing group; appends `leaf` at the end.
fn insert_leaf(root: &mut KNode, path: &[String], leaf: KNode) {
    let Some((first, rest)) = path.split_first() else {
        if let KNode::Group { children, .. } = root {
            children.push(leaf);
        }
        return;
    };
    let KNode::Group { path: group_path, children, .. } = root else { return };
    let pos =
        children.iter().position(|c| matches!(c, KNode::Group { name, .. } if name == first)).unwrap_or_else(|| {
            let mut full = group_path.clone();
            full.push(first.clone());
            children.push(KNode::Group { name: first.clone(), path: full, children: Vec::new() });
            children.len() - 1
        });
    insert_leaf(&mut children[pos], rest, leaf);
}

/// `sortGroup` (KeymapPage.tsx:90-100): actions by title, groups by rank
/// then name, actions before submenus, recursively.
fn sort_group(group: &mut KNode) {
    let KNode::Group { path, children, .. } = group else { return };
    let mut actions: Vec<KNode> = Vec::new();
    let mut groups: Vec<KNode> = Vec::new();
    for child in children.drain(..) {
        match child {
            KNode::Action { .. } => actions.push(child),
            KNode::Group { .. } => groups.push(child),
        }
    }
    actions.sort_by(|x, y| {
        let (KNode::Action { title: a, .. }, KNode::Action { title: b, .. }) = (x, y) else {
            return std::cmp::Ordering::Equal;
        };
        a.to_lowercase().cmp(&b.to_lowercase())
    });
    groups.sort_by(|x, y| {
        let (KNode::Group { name: a, .. }, KNode::Group { name: b, .. }) = (x, y) else {
            return std::cmp::Ordering::Equal;
        };
        group_rank(path, a).cmp(&group_rank(path, b)).then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
    });
    for g in &mut groups {
        sort_group(g);
    }
    // Like a menu: the group's own actions, then its submenus.
    actions.extend(groups);
    *children = actions;
}

/// `groupKeys` (KeymapPage.tsx:158-165): keys of every group node.
pub fn group_keys(nodes: &[KNode]) -> Vec<String> {
    let mut out = Vec::new();
    for node in nodes {
        if let KNode::Group { children, .. } = node {
            out.push(node.key());
            out.extend(group_keys(children));
        }
    }
    out
}

/// The effective editing state of a settings snapshot: `keymap` selects a
/// custom keymap (its own overrides apply), `keymapOverrides` are the
/// bundled ones.
pub fn draft_from_settings(settings: &Settings) -> KeymapDraft {
    active_draft(&settings.keymap, settings.keymap_overrides.clone(), &settings.custom_keymaps)
}

/// Parses `raw` strings into bindings, skipping (and reporting) invalid ones
/// (`applyKeymapSettings` validation, keymap.ts:243-262).
pub fn parse_bindings(raw: &[String]) -> (Vec<Binding>, Vec<String>) {
    let mut parsed = Vec::new();
    let mut errors = Vec::new();
    for s in raw {
        match parse_binding(s) {
            Ok(b) => parsed.push(b),
            Err(e) => errors.push(format!("{s}: {e}")),
        }
    }
    (parsed, errors)
}

/// The live table the dispatcher should hold for a draft: the preset's
/// bindings plus the draft's overrides (`BindingTable::from_preset` +
/// `with_overrides`, the preset_switch path).
pub fn binding_table(draft: &KeymapDraft) -> ide_gpui::platform::dispatch::BindingTable {
    let overrides = draft
        .overrides
        .iter()
        .map(|(id, raw)| {
            let (parsed, _) = parse_bindings(raw);
            (id.clone(), parsed)
        })
        .collect();
    ide_gpui::platform::dispatch::BindingTable::from_preset(&draft.preset).with_overrides(overrides)
}

// ---------------------------------------------------------------------------
// The page UI (KeymapPage.tsx + RecordShortcutDialog.tsx + StrokeRecorder.tsx)

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, px,
};
use ide_gpui::platform::keymap::format_binding;
use ide_gpui::platform::{i18n, key_adapter};

/// What the page asks the settings window (its host) to do: persist keymap
/// settings and rebuild the live table. The window owns the settings
/// connection; the page keeps only editing state, like the TS page's props.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapPageEvent {
    /// The keymap settings changed and were persisted: the host must apply
    /// the new live table (the same `set_table` swap `preset_switch` does).
    KeymapChanged,
}

/// One keymap-list option for the Select: display title plus the id it
/// commits. The kit Select confirms display titles, so the id rides along.
#[derive(Clone, Debug, PartialEq, Eq)]
struct KeymapOption {
    title: String,
    id: String,
}

impl SelectItem for KeymapOption {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.title.clone())
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }
}

/// The search field's state holder so the uitest verbs can type into it.
#[allow(dead_code)]
struct SearchField {
    input: gpui_kit::Entity<InputState>,
}

/// The editing state of the page (KeymapPage.tsx's props + local state):
/// the selected keymap id, its draft, the query / recorder filters, the
/// collapsed-group set, and the capture dialog when open.
pub struct KeymapPage {
    theme: crate::theme::IslandsTheme,
    /// The keymap id being edited (settings.keymap).
    selected: String,
    /// The draft being edited: preset + overrides.
    draft: KeymapDraft,
    /// The user's named keymaps, mirrored from settings (the draft edits
    /// land in them for a custom selection).
    customs: std::collections::BTreeMap<String, ide_core::settings::CustomKeymap>,
    /// The name-search query ("Search actions").
    query: String,
    /// The by-shortcut recorder's captured strokes so far.
    recorded: String,
    /// Whether the by-shortcut recorder is on.
    recording: bool,
    /// The selected action row (KeymapPage.tsx's selectedAction), the row
    /// the toolbar's Add Keyboard Shortcut records against.
    selected_action: Option<String>,
    /// Collapsed group keys (the expansion state of the TS tree).
    collapsed: std::collections::HashSet<String>,
    /// The id of the action whose shortcut-capture dialog is open, plus
    /// the recorded binding inside it and the remove-others checkbox.
    capture: Option<CaptureState>,
    /// The rename dialog's open state and text input.
    rename: Option<(String, gpui_kit::Entity<InputState>)>,
    /// The delete-confirm dialog for a custom keymap id.
    confirm_delete: Option<String>,
    /// The Select's state (keymap picker).
    keymap_select: gpui_kit::Entity<SelectState<Vec<KeymapOption>>>,
    search: gpui_kit::Entity<InputState>,
    focus_handle: FocusHandle,
    gear_focus: FocusHandle,
    recorder_focus: FocusHandle,
}

/// The shortcut-capture dialog (RecordShortcutDialog.tsx): strokes taken
/// with the dispatcher suspended, the conflicts they would create, and the
/// "remove other assignments" checkbox.
struct CaptureState {
    action_id: String,
    /// Strokes captured so far, as a canonical binding prefix.
    strokes: String,
    /// The completed binding when the user finished the chord, if any.
    binding: Option<String>,
    conflicts: Vec<Conflict>,
    remove_others: bool,
    /// The dispatcher suspension held while the dialog is open
    /// (StrokeRecorder.tsx:144); dropped on close.
    #[allow(dead_code)]
    suspend: Option<ide_gpui::platform::dispatch::SuspendGuard>,
}

/// The bundled-preset options first (PRESET_ORDER, titles from
/// `PRESET_TITLES`), then the custom keymaps by name (KeymapPage.tsx's
/// options).
fn keymap_options(customs: &std::collections::BTreeMap<String, ide_core::settings::CustomKeymap>) -> Vec<KeymapOption> {
    let mut options: Vec<KeymapOption> = ide_gpui::platform::keymaps::preset_names()
        .iter()
        .map(|id| KeymapOption { title: preset_title(id).unwrap_or(id).to_string(), id: (*id).to_string() })
        .collect();
    for (id, k) in customs {
        let title = if k.name.is_empty() { id.clone() } else { k.name.clone() };
        options.push(KeymapOption { title, id: id.clone() });
    }
    options
}

impl KeymapPage {
    /// Builds the page state from the settings the window already loaded;
    /// never reads the host itself (the window owns the connection).
    pub fn new(settings: &ide_core::settings::Settings, window: &mut Window, cx: &mut gpui_kit::Context<Self>) -> Self {
        let selected = settings.keymap.clone();
        let customs = settings.custom_keymaps.clone();
        let draft = draft_from_settings(settings);
        let options = keymap_options(&customs);
        let keymap_select = cx.new(|cx| {
            let mut state = SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(0)), window, cx);
            state.set_selected_value(&selected, window, cx);
            state
        });
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Search actions", &[])));
        cx.subscribe(&keymap_select, |this, _, event: &SelectEvent<Vec<KeymapOption>>, cx| {
            if let SelectEvent::Confirm(Some(id)) = event {
                this.select_keymap(id.clone(), cx);
            }
        })
        .detach();
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            selected,
            draft,
            customs,
            query: String::new(),
            recorded: String::new(),
            recording: false,
            selected_action: None,
            collapsed: std::collections::HashSet::new(),
            capture: None,
            rename: None,
            confirm_delete: None,
            keymap_select,
            search,
            focus_handle: cx.focus_handle(),
            gear_focus: cx.focus_handle(),
            recorder_focus: cx.focus_handle(),
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this.expand_all();
        this
    }

    /// The registry's actions as the tree's plain-data slice (allActions()).
    fn actions(cx: &gpui_kit::App) -> Vec<KeymapAction> {
        let registry = ide_gpui::platform::actions::registry(cx);
        registry.all_sorted(|a| KeymapAction {
            id: a.id.clone(),
            title: a.title(),
            category: a.category.clone(),
            keywords: a.keywords(),
            hidden: a.hidden,
            keymap: a.keymap,
            when: a.when.as_ref().map(|w| w.to_string()),
            key_when: a.key_when.as_ref().map(|w| w.to_string()),
        })
    }

    /// `allCollapsed`/`expandAll` (KeymapPage.tsx:174-180): the expansion
    /// state is the set of collapsed group keys over the unfiltered tree.
    fn expand_all(&mut self) {
        self.collapsed.clear();
    }

    /// Collapse All: every group of the unfiltered tree collapsed.
    pub fn collapse_all(&mut self, cx: &gpui_kit::App) {
        let tree = build_keymap_tree(&Self::actions(cx), &self.draft, "", "");
        self.collapsed = group_keys(&tree).into_iter().collect();
    }

    /// The current tree rows, filters applied (buildKeymapTree).
    fn tree(&self, cx: &gpui_kit::App) -> Vec<KNode> {
        build_keymap_tree(&Self::actions(cx), &self.draft, &self.query, &self.recorded)
    }

    /// Selecting another keymap in the picker (KeymapPage.tsx:212-224):
    /// bundled ids rebase the overrides (switchPreset), custom ones carry
    /// their own; the change commits immediately.
    fn select_keymap(&mut self, id: String, cx: &mut gpui_kit::Context<Self>) {
        if id == self.selected {
            return;
        }
        if is_preset(&id) {
            self.draft = switch_preset(&self.draft, &id);
        } else if let Some(custom) = self.customs.get(&id) {
            self.draft = active_draft(&id, std::collections::BTreeMap::new(), &self.customs);
            let _ = custom;
        } else {
            self.draft.preset = id.clone();
        }
        self.selected = id;
        self.expand_all();
        cx.emit(KeymapPageEvent::KeymapChanged);
        cx.notify();
    }

    /// The overrides that should be persisted for the current selection:
    /// `keymapOverrides` on a bundled preset, the custom keymap's own
    /// overrides otherwise (KeymapPage.tsx:170-172).
    fn effective_overrides(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        self.draft.overrides.clone()
    }

    /// What the host persists on KeymapChanged: the selected keymap id, its
    /// overrides (`keymapOverrides`, Global scope) and the user's named
    /// keymaps (`customKeymaps`).
    pub fn commit_values(
        &self,
    ) -> (
        String,
        std::collections::BTreeMap<String, Vec<String>>,
        std::collections::BTreeMap<String, ide_core::settings::CustomKeymap>,
    ) {
        (self.selected.clone(), self.effective_overrides(), self.customs.clone())
    }

    /// Applies an override edit to the draft (the withBindings step every
    /// row action shares), then persists through the window's commit path.
    fn apply_overrides(
        &mut self,
        overrides: std::collections::BTreeMap<String, Vec<String>>,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        if is_preset(&self.selected) {
            self.draft.overrides = overrides;
        } else {
            self.customs = with_custom_overrides(&self.customs, &self.selected, overrides);
            self.draft = active_draft(&self.selected, std::collections::BTreeMap::new(), &self.customs);
        }
        cx.emit(KeymapPageEvent::KeymapChanged);
        cx.notify();
    }

    /// Add Keyboard Shortcut (the row menu's lead item).
    pub fn add_binding(&mut self, action_id: &str, binding: &str, cx: &mut gpui_kit::Context<Self>) {
        let overrides = add_binding(&self.draft, action_id, binding);
        self.apply_overrides(overrides, cx);
    }

    /// Remove <binding> (the row menu's per-binding item).
    pub fn remove_binding(&mut self, action_id: &str, binding: &str, cx: &mut gpui_kit::Context<Self>) {
        let overrides = remove_binding(&self.draft, action_id, binding);
        self.apply_overrides(overrides, cx);
    }

    /// Reset Shortcuts (the row menu's reset).
    pub fn reset_action(&mut self, action_id: &str, cx: &mut gpui_kit::Context<Self>) {
        let overrides = reset_bindings(&self.draft, action_id);
        self.apply_overrides(overrides, cx);
    }

    /// Restore Defaults (the gear menu): every override of the keymap gone.
    pub fn restore_defaults(&mut self, cx: &mut gpui_kit::Context<Self>) {
        self.apply_overrides(std::collections::BTreeMap::new(), cx);
    }

    /// Duplicate… (the gear menu): a new custom keymap with the draft's
    /// state under a validated copy name (duplicateKeymap).
    pub fn duplicate(&mut self, cx: &mut gpui_kit::Context<Self>) {
        let name = copy_name(&keymap_name(&self.selected, &self.customs), &self.customs);
        let (id, customs) = duplicate_keymap(&self.draft, &self.customs, &name);
        self.customs = customs;
        self.selected = id;
        self.draft = active_draft(&self.selected, std::collections::BTreeMap::new(), &self.customs);
        cx.emit(KeymapPageEvent::KeymapChanged);
        cx.notify();
    }

    /// Rename… applies the dialog's text (renameKeymap) when valid.
    pub fn apply_rename(&mut self, name: &str, cx: &mut gpui_kit::Context<Self>) -> Result<(), &'static str> {
        let id = self.rename.as_ref().map(|(id, _)| id.clone()).unwrap_or_else(|| self.selected.clone());
        if let Some(err) = validate_keymap_name(name, &self.customs, Some(&id)) {
            return Err(err);
        }
        self.customs = rename_keymap(&self.customs, &id, name);
        self.rename = None;
        cx.emit(KeymapPageEvent::KeymapChanged);
        cx.notify();
        Ok(())
    }

    /// Delete (the gear menu) after the confirm dialog (deleteKeymap).
    pub fn delete_selected(&mut self, cx: &mut gpui_kit::Context<Self>) {
        let Some(id) = self.confirm_delete.take() else { return };
        let (customs, selected) = delete_keymap(&self.customs, &id);
        self.customs = customs;
        self.selected = selected;
        self.draft = active_draft(&self.selected, std::collections::BTreeMap::new(), &self.customs);
        cx.emit(KeymapPageEvent::KeymapChanged);
        cx.notify();
    }

    /// Opens the shortcut-capture dialog for an action (RecordShortcutDialog).
    pub fn open_capture(&mut self, action_id: &str, cx: &mut gpui_kit::Context<Self>) {
        // StrokeRecorder.tsx:144 suspends the dispatcher while recording; the
        // SuspendGuard drop on close resumes (suspendKeyboardDispatch,
        // keymap.ts:230-238, counts so suspensions nest).
        let suspend = key_adapter::with_dispatcher(cx, |d| d.suspend());
        self.capture = Some(CaptureState {
            action_id: action_id.to_string(),
            strokes: String::new(),
            binding: None,
            conflicts: Vec::new(),
            remove_others: false,
            suspend,
        });
        cx.notify();
    }

    /// One keydown inside the capture dialog (StrokeRecorder's onStroke):
    /// accumulate a chord, complete on the second stroke or a lone one.
    pub fn capture_key(&mut self, event: &KeyDownEvent, cx: &mut gpui_kit::Context<Self>) {
        let Some(capture) = &mut self.capture else { return };
        if event.keystroke.key == "escape" {
            self.cancel_capture(cx);
            return;
        }
        // strokeOf (keymap.ts:444-466): the platform keystroke to the
        // dispatcher's KeyInput spelling, bare modifiers skipped. IME keys
        // never count (the dispatcher's own gate, dispatch-behaviour D7).
        if ide_gpui::platform::key_adapter::is_ime_filtered(&event.keystroke) {
            return;
        }
        let input = ide_gpui::platform::key_adapter::key_input(&event.keystroke);
        let Some(stroke) = ide_gpui::platform::dispatch::stroke_of(&input) else {
            return;
        };
        let stroke_text =
            ide_gpui::platform::keymap::binding_string(&ide_gpui::platform::keymap::Binding::Sequence(vec![stroke]));
        let binding =
            if capture.strokes.is_empty() { stroke_text } else { format!("{} {stroke_text}", capture.strokes) };
        capture.strokes = normalize_binding(&binding).unwrap_or(binding);
        // A chord completes on its second stroke; a single stroke binding
        // completes when the key is not a chord opener of the preset. The
        // simplest honest rule, matching StrokeRecorder: complete when the
        // binding parses and is not a prefix of any binding (chord opener).
        let complete = if parse_binding(&capture.strokes).is_err() {
            false
        } else {
            let opens_chord = Self::actions(cx).iter().any(|a| {
                resolve_bindings(&self.draft, &a.id).iter().any(|b| b.starts_with(&format!("{} ", capture.strokes)))
            });
            !(opens_chord && capture.binding.is_none())
        };
        if complete {
            capture.binding = Some(capture.strokes.clone());
            capture.conflicts = find_conflicts(&self.draft, &capture.strokes, &capture.action_id, &Self::actions(cx));
            capture.strokes = String::new();
        }
        cx.notify();
    }

    /// Confirms the captured binding: remove conflicts when the checkbox is
    /// on, then add (RecordShortcutDialog's assign).
    pub fn confirm_capture(&mut self, cx: &mut gpui_kit::Context<Self>) {
        let Some(capture) = self.capture.take() else { return };
        let Some(binding) = capture.binding.clone() else {
            return;
        };
        if capture.remove_others {
            let overrides = remove_conflicts(&self.draft, &capture.conflicts);
            self.draft.overrides = overrides;
        }
        self.add_binding(&capture.action_id, &binding, cx);
        self.close_capture(cx);
    }

    /// Closes the capture dialog, resuming dispatch (the SuspendGuard drop).
    pub fn cancel_capture(&mut self, cx: &mut gpui_kit::Context<Self>) {
        self.close_capture(cx);
    }

    fn close_capture(&mut self, cx: &mut gpui_kit::Context<Self>) {
        // Dropping the state drops its SuspendGuard: dispatch resumes
        // (suspendKeyboardDispatch's symmetric decrement, keymap.ts:230-238).
        self.capture = None;
        cx.notify();
    }

    /// The uitest search verb types into the same field the user does.
    pub fn set_query(&mut self, query: &str, window: &mut Window, cx: &mut gpui_kit::Context<Self>) {
        self.search.update(cx, |state, cx| state.set_value(query.to_string(), window, cx));
        self.query = query.to_string();
        cx.notify();
    }

    /// The uitest row-select verb (KeymapPage.tsx's selectedAction): marks
    /// the action row selected, so Add Keyboard Shortcut from the toolbar
    /// records against it.
    pub fn select_action(&mut self, action_id: &str, cx: &mut gpui_kit::Context<Self>) {
        self.selected_action = Some(action_id.to_string());
        cx.notify();
    }

    /// The uitest recorder toggle.
    pub fn set_recording(&mut self, on: bool, cx: &mut gpui_kit::Context<Self>) {
        self.recording = on;
        if !on {
            self.recorded.clear();
        }
        cx.notify();
    }
}

impl gpui_kit::EventEmitter<KeymapPageEvent> for KeymapPage {}

impl gpui_kit::Render for KeymapPage {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let mac = true; // This port ships macOS hosts (defaultPreset note).
        let modified = self.draft.overrides.len();
        let is_custom = !is_preset(&self.selected);

        // Header: Keymap picker + gear menu + modified note (:386-409).
        let header = div()
            .id("keymap-header")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .child(
                Label::new(tx.tx("Keymap", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                div().id("keymap-select-wrap").w(px(200.0)).child(
                    Select::new(&self.keymap_select)
                        .id("keymap-select")
                        .accessibility_label(tx.tx("Keymap", &[]))
                        .appearance(true),
                ),
            )
            .child(
                div()
                    .id("keymap-gear")
                    .role(Role::Button)
                    .aria_label(tx.tx("Show Scheme Actions", &[]))
                    .track_focus(&self.gear_focus)
                    .tab_index(0)
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .context_menu({
                        let weak = cx.entity().downgrade();
                        let can_restore = modified > 0;
                        let confirm_needed = is_custom;
                        move |menu, _window, cx: &mut gpui_kit::Context<PopupMenu>| {
                            let tx = ide_gpui::platform::i18n::text_catalogs(cx);
                            let mut menu = menu.item(PopupMenuItem::new(tx.tx("Duplicate…", &[])).on_click({
                                let weak = weak.clone();
                                move |_, _, cx| {
                                    weak.update(cx, |page, cx| page.duplicate(cx)).ok();
                                }
                            }));
                            if is_custom {
                                menu = menu.item(PopupMenuItem::new(tx.tx("Rename…", &[])).on_click({
                                    let weak = weak.clone();
                                    move |_, window, cx| {
                                        weak.update(cx, |page, cx| {
                                            let input = cx.new(|cx| {
                                                let mut state = InputState::new(window, cx);
                                                state.set_value(keymap_name(&page.selected, &page.customs), window, cx);
                                                state
                                            });
                                            page.rename = Some((page.selected.clone(), input));
                                            cx.notify();
                                        })
                                        .ok();
                                    }
                                }));
                            }
                            menu = menu.item(
                                PopupMenuItem::new(tx.tx("Restore Defaults", &[])).disabled(!can_restore).on_click({
                                    let weak = weak.clone();
                                    move |_, _, cx| {
                                        weak.update(cx, |page, cx| page.restore_defaults(cx)).ok();
                                    }
                                }),
                            );
                            if confirm_needed {
                                menu = menu.item(PopupMenuItem::new(tx.tx("Delete", &[])).danger().on_click({
                                    let weak = weak.clone();
                                    move |_, _, cx| {
                                        weak.update(cx, |page, cx| {
                                            page.confirm_delete = Some(page.selected.clone());
                                            cx.notify();
                                        })
                                        .ok();
                                    }
                                }));
                            }
                            // Import IntelliJ XML / Export JSON: deferred
                            // (brief gaps); the menu hides them.
                            menu
                        }
                    })
                    .child(Label::new("⋯").font_family(typography.font_ui).text_size(px(typography.fs_ui))),
            )
            .child(
                Label::new(if modified == 1 {
                    tx.tx("{count} modified action", &[("count", "1")])
                } else {
                    tx.tx("{count} modified actions", &[("count", &modified.to_string())])
                })
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
            );

        // Toolbar (:412-472): expand/collapse, recorder toggle + field,
        // search, clear.
        let toolbar = div()
            .id("keymap-toolbar")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .child(
                div()
                    .id("keymap-expand")
                    .role(Role::Button)
                    .aria_label(tx.tx("Expand All", &[]))
                    .tab_index(0)
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.expand_all();
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx("Expand All", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(
                div()
                    .id("keymap-collapse")
                    .role(Role::Button)
                    .aria_label(tx.tx("Collapse All", &[]))
                    .tab_index(0)
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.collapse_all(cx);
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx("Collapse All", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(
                div()
                    .id("keymap-add-shortcut")
                    .role(Role::Button)
                    .aria_label(tx.tx("Add Keyboard Shortcut", &[]))
                    .tab_index(0)
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                    .text_color(theme.ink())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        // The lead action opens the recorder on the first
                        // visible action (KeymapPage.tsx:425-430 picks the
                        // selected row; with none, the recorder toggle is the
                        // honest equivalent).
                        if let Some(id) = this.selected_action.clone() {
                            this.open_capture(&id, cx);
                        } else {
                            this.recording = true;
                        }
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx("Add Keyboard Shortcut", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(
                div()
                    .id("keymap-recorder-toggle")
                    .role(Role::Button)
                    .aria_label(tx.tx("Press a shortcut to find actions", &[]))
                    .track_focus(&self.recorder_focus)
                    .tab_index(0)
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                    .text_color(if self.recording { theme.accent() } else { theme.ink_secondary() })
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.set_recording(!this.recording, cx);
                    }))
                    .child(
                        Label::new(tx.tx("By Shortcut", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            )
            .child(
                div().id("keymap-search").flex_1().max_w(px(260.0)).child(
                    Input::new(&self.search)
                        .id("keymap-search-input")
                        .h(px(24.0))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui)),
                ),
            )
            .child(
                div()
                    .id("keymap-clear")
                    .role(Role::Button)
                    .aria_label(tx.tx("Clear Filtering", &[]))
                    .tab_index(0)
                    .h(px(24.0))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.set_query("", window, cx);
                        this.recorded.clear();
                        this.recording = false;
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx("Clear Filtering", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );

        // The action tree (:474-539).
        let tree = self.tree(cx);
        let mut body = div().id("keymap-tree").flex().flex_col();
        if tree.is_empty() {
            body = body.child(
                div().id("keymap-empty").p(px(spacing.four)).child(
                    Label::new(tx.tx("Nothing to show", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                ),
            );
        } else {
            body = body.children(self.render_nodes(&tree, 0, cx.entity().downgrade()));
        }

        let mut page =
            div().id("keymap-page").flex().flex_col().gap(px(spacing.two)).child(header).child(toolbar).child(body);

        // The capture dialog, above the page (RecordShortcutDialog).
        if let Some(capture) = &self.capture {
            let capture_id = capture.action_id.clone();
            let title = Self::actions(cx)
                .iter()
                .find(|a| a.id == capture_id)
                .map(|a| a.title.clone())
                .unwrap_or_else(|| capture_id.clone());
            let strokes_label = if capture.strokes.is_empty() {
                tx.tx("Press a shortcut to find actions", &[])
            } else {
                format_binding(
                    &parse_binding(&capture.strokes).unwrap_or(ide_gpui::platform::keymap::Binding::Sequence(vec![])),
                    mac,
                )
            };
            let mut conflict_rows = Vec::new();
            for c in &capture.conflicts {
                let bound = format_binding(
                    &parse_binding(&c.binding).unwrap_or(ide_gpui::platform::keymap::Binding::Sequence(vec![])),
                    mac,
                );
                conflict_rows.push(
                    div()
                        .id(SharedString::from(format!("keymap-conflict-{}", c.action_id)))
                        .flex()
                        .gap(px(spacing.two))
                        .child(
                            Label::new(SharedString::from(c.title.clone()))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        )
                        .child(
                            Label::new(SharedString::from(bound))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                );
            }
            page = page.child(
                div()
                    .id("keymap-capture-overlay")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(px(80.0))
                    .bg(theme.frame().opacity(0.5))
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.capture_key(event, cx)))
                    .child(
                        div()
                            .id("keymap-capture-dialog")
                            .w(px(360.0))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.two))
                            .p(px(spacing.four))
                            .bg(theme.palette.bg_dialog)
                            .border_1()
                            .border_color(theme.hairline())
                            .rounded(px(crate::theme::IslandsTheme::RADIUS.island))
                            .child(
                                Label::new(tx.tx("Keyboard Shortcut: {action}", &[("action", title.as_str())]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                div()
                                    .id("keymap-capture-strokes")
                                    .h(px(32.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .border_1()
                                    .border_color(theme.hairline())
                                    .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                                    .child(
                                        Label::new(SharedString::from(strokes_label))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui))
                                            .text_color(theme.ink()),
                                    ),
                            )
                            .children(conflict_rows)
                            .child(
                                Checkbox::new("keymap-capture-remove-others")
                                    .checked(capture.remove_others)
                                    .label(tx.tx("Remove other assignments", &[]))
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        if let Some(capture) = &mut this.capture {
                                            capture.remove_others = *checked;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("keymap-capture-buttons")
                                    .flex()
                                    .justify_end()
                                    .gap(px(spacing.two))
                                    .child(
                                        div()
                                            .id("keymap-capture-cancel")
                                            .role(Role::Button)
                                            .aria_label(tx.tx("Cancel", &[]))
                                            .tab_index(0)
                                            .h(px(24.0))
                                            .px(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                                            .text_color(theme.ink_secondary())
                                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                            .on_click(
                                                cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_capture(cx)),
                                            )
                                            .child(
                                                Label::new(tx.tx("Cancel", &[]))
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("keymap-capture-confirm")
                                            .role(Role::Button)
                                            .aria_label(tx.tx("Assign", &[]))
                                            .tab_index(0)
                                            .h(px(24.0))
                                            .px(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                                            .text_color(theme.ink())
                                            .bg(theme.accent().opacity(0.12))
                                            .hover(|s| s.bg(theme.accent().opacity(0.2)))
                                            .on_click(
                                                cx.listener(|this, _: &ClickEvent, _, cx| this.confirm_capture(cx)),
                                            )
                                            .child(
                                                Label::new(tx.tx("Assign", &[]))
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small)),
                                            ),
                                    ),
                            ),
                    ),
            );
        }

        // The rename dialog (KeymapNameDialog).
        if let Some((id, input)) = &self.rename {
            let id = id.clone();
            let input = input.clone();
            page = page.child(
                div()
                    .id("keymap-rename-overlay")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme.frame().opacity(0.5))
                    .child(
                        div()
                            .id("keymap-rename-dialog")
                            .w(px(320.0))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.two))
                            .p(px(spacing.four))
                            .bg(theme.palette.bg_dialog)
                            .border_1()
                            .border_color(theme.hairline())
                            .rounded(px(crate::theme::IslandsTheme::RADIUS.island))
                            .child(
                                Label::new(tx.tx("Rename Keymap", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                Input::new(&input)
                                    .id("keymap-rename-input")
                                    .h(px(24.0))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            )
                            .child(
                                div()
                                    .id("keymap-rename-buttons")
                                    .flex()
                                    .justify_end()
                                    .gap(px(spacing.two))
                                    .child(
                                        div()
                                            .id("keymap-rename-cancel")
                                            .role(Role::Button)
                                            .aria_label(tx.tx("Cancel", &[]))
                                            .tab_index(0)
                                            .h(px(24.0))
                                            .px(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                                            .text_color(theme.ink_secondary())
                                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.rename = None;
                                                cx.notify();
                                            }))
                                            .child(Label::new(tx.tx("Cancel", &[])).font_family(typography.font_ui).text_size(px(typography.fs_small))),
                                    )
                                    .child(
                                        div()
                                            .id("keymap-rename-ok")
                                            .role(Role::Button)
                                            .aria_label(tx.tx("Rename", &[]))
                                            .tab_index(0)
                                            .h(px(24.0))
                                            .px(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                                            .text_color(theme.ink())
                                            .bg(theme.accent().opacity(0.12))
                                            .hover(|s| s.bg(theme.accent().opacity(0.2)))
                                            .on_click(cx.listener(move |this: &mut KeymapPage, _: &ClickEvent, _: &mut Window, cx: &mut gpui_kit::Context<KeymapPage>| {
                                                let name = input.read(cx).value().to_string();
                                                let _ = id;
                                                let _ = this.apply_rename(&name, cx);
                                            }))
                                            .child(Label::new(tx.tx("Rename", &[])).font_family(typography.font_ui).text_size(px(typography.fs_small))),
                                    ),
                            ),
                    ),
            );
        }

        // The delete confirm (KeymapDialogs).
        if let Some(id) = &self.confirm_delete {
            let name = keymap_name(id, &self.customs);
            page = page.child(
                div()
                    .id("keymap-delete-overlay")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme.frame().opacity(0.5))
                    .child(
                        div()
                            .id("keymap-delete-dialog")
                            .w(px(320.0))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.two))
                            .p(px(spacing.four))
                            .bg(theme.palette.bg_dialog)
                            .border_1()
                            .border_color(theme.hairline())
                            .rounded(px(crate::theme::IslandsTheme::RADIUS.island))
                            .child(
                                Label::new(tx.tx("Delete keymap '{name}'?", &[("name", name.as_str())]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                div()
                                    .id("keymap-delete-buttons")
                                    .flex()
                                    .justify_end()
                                    .gap(px(spacing.two))
                                    .child(
                                        div()
                                            .id("keymap-delete-cancel")
                                            .role(Role::Button)
                                            .aria_label(tx.tx("Cancel", &[]))
                                            .tab_index(0)
                                            .h(px(24.0))
                                            .px(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                                            .text_color(theme.ink_secondary())
                                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.confirm_delete = None;
                                                cx.notify();
                                            }))
                                            .child(
                                                Label::new(tx.tx("Cancel", &[]))
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("keymap-delete-confirm")
                                            .role(Role::Button)
                                            .aria_label(tx.tx("Delete", &[]))
                                            .tab_index(0)
                                            .h(px(24.0))
                                            .px(px(spacing.two))
                                            .flex()
                                            .items_center()
                                            .rounded(px(crate::theme::IslandsTheme::RADIUS.toolbar_button))
                                            .text_color(theme.danger())
                                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                            .on_click(
                                                cx.listener(|this, _: &ClickEvent, _, cx| this.delete_selected(cx)),
                                            )
                                            .child(
                                                Label::new(tx.tx("Delete", &[]))
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small)),
                                            ),
                                    ),
                            ),
                    ),
            );
        }

        page
    }
}

impl KeymapPage {
    /// The tree rows with the expansion and depth state applied; groups
    /// render their chevron + name, actions their title + bindings
    /// (KeymapPage.tsx:474-539's row shapes).
    fn render_nodes(
        &self,
        nodes: &[KNode],
        depth: usize,
        weak: gpui_kit::WeakEntity<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let mac = true;
        let mut out = Vec::new();
        for node in nodes {
            match node {
                KNode::Group { name, children, .. } => {
                    let key = node.key();
                    let collapsed = self.collapsed.contains(&key);
                    let weak_children = children.clone();
                    out.push(
                        div()
                            .id(SharedString::from(key.clone()))
                            .role(Role::Button)
                            .aria_label(SharedString::from(name.clone()))
                            .tab_index(0)
                            .h(px(24.0))
                            .pl(px(spacing.two + spacing.two * depth as f32))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .rounded(px(0.0))
                            .text_color(theme.ink())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click({
                                let weak = weak.clone();
                                let key = key.clone();
                                move |_, _, cx| {
                                    weak.update(cx, |page, cx| {
                                        if !page.collapsed.remove(&key) {
                                            page.collapsed.insert(key.clone());
                                        }
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            })
                            .child(
                                Label::new(if collapsed { "▸" } else { "▾" })
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                            .child(
                                Label::new(SharedString::from(name.clone()))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                            .into_any_element(),
                    );
                    if !collapsed {
                        out.extend(self.render_nodes(&weak_children, depth + 1, weak.clone()));
                    }
                }
                KNode::Action { id, title, bindings, modified } => {
                    let action_id = id.clone();
                    let binding_list: Vec<(String, String)> = bindings
                        .iter()
                        .map(|b| {
                            let display = parse_binding(b)
                                .map(|parsed| format_binding(&parsed, mac))
                                .unwrap_or_else(|_| b.clone());
                            (b.clone(), display)
                        })
                        .collect();
                    let mut row = div()
                        .id(SharedString::from(id.clone()))
                        .role(Role::TreeItem)
                        .aria_label(SharedString::from(title.clone()))
                        .tab_index(0)
                        .h(px(24.0))
                        .pl(px(spacing.two + spacing.two * depth as f32))
                        .pr(px(spacing.two))
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .rounded(px(0.0))
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .on_click({
                            let weak = weak.clone();
                            let id = id.clone();
                            move |_, _, cx| {
                                weak.update(cx, |page, cx| page.select_action(&id, cx)).ok();
                            }
                        })
                        .on_key_down({
                            let weak = weak.clone();
                            move |event: &KeyDownEvent, _, cx| {
                                if event.keystroke.key == "enter" {
                                    weak.update(cx, |page, cx| page.open_capture(&action_id.clone(), cx)).ok();
                                }
                            }
                        })
                        .context_menu({
                            let weak = weak.clone();
                            let action_id = id.clone();
                            let binding_list = binding_list.clone();
                            let modified = *modified;
                            move |menu, _window, cx: &mut gpui_kit::Context<PopupMenu>| {
                                let tx = ide_gpui::platform::i18n::text_catalogs(cx);
                                let mut menu =
                                    menu.item(PopupMenuItem::new(tx.tx("Add Keyboard Shortcut", &[])).on_click({
                                        let weak = weak.clone();
                                        let action_id = action_id.clone();
                                        move |_, _, cx| {
                                            weak.update(cx, |page, cx| page.open_capture(&action_id, cx)).ok();
                                        }
                                    }));
                                // Remove <binding>… per bound shortcut.
                                for (raw, display) in &binding_list {
                                    let raw = raw.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(tx.tx("Remove {name}", &[("name", display.as_str())]))
                                            .on_click({
                                                let weak = weak.clone();
                                                let action_id = action_id.clone();
                                                let raw = raw.clone();
                                                move |_, _, cx| {
                                                    weak.update(cx, |page, cx| {
                                                        page.remove_binding(&action_id, &raw, cx)
                                                    })
                                                    .ok();
                                                }
                                            }),
                                    );
                                }
                                menu.item(
                                    PopupMenuItem::new(tx.tx("Reset Shortcuts", &[])).disabled(!modified).on_click({
                                        let weak = weak.clone();
                                        let action_id = action_id.clone();
                                        move |_, _, cx| {
                                            weak.update(cx, |page, cx| page.reset_action(&action_id, cx)).ok();
                                        }
                                    }),
                                )
                            }
                        })
                        .child(
                            Label::new(SharedString::from(title.clone()))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(if *modified { theme.accent() } else { theme.ink() }),
                        );
                    row = row.child(
                        div()
                            .id(SharedString::from(format!("{id}-bindings")))
                            .ml_auto()
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .children(binding_list.iter().map(|(_, display)| {
                                div()
                                    .id(SharedString::from(format!("{id}-kbd-{display}")))
                                    .px(px(spacing.one))
                                    .h(px(18.0))
                                    .flex()
                                    .items_center()
                                    .border_1()
                                    .border_color(theme.hairline())
                                    .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
                                    .child(
                                        Label::new(SharedString::from(display.clone()))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_secondary()),
                                    )
                            })),
                    );
                    out.push(row.into_any_element());
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_gpui::platform::keymap::{Key, MouseAction, Stroke};

    fn draft() -> KeymapDraft {
        KeymapDraft { preset: "intellij-macos".into(), overrides: BTreeMap::new() }
    }

    fn action(id: &str, title: &str, category: Option<&str>) -> KeymapAction {
        KeymapAction {
            id: id.into(),
            title: title.into(),
            category: category.map(String::from),
            keywords: Vec::new(),
            hidden: false,
            keymap: false,
            when: None,
            key_when: None,
        }
    }

    fn with_when(mut a: KeymapAction, when: &str) -> KeymapAction {
        a.when = Some(when.into());
        a
    }

    #[test]
    fn preset_titles_cover_all_twelve() {
        for name in ide_gpui::platform::keymaps::preset_names() {
            assert!(preset_title(name).is_some(), "{name} lacks a title");
        }
        assert_eq!(preset_title("intellij-macos"), Some("macOS"));
        assert_eq!(preset_title("resharper-windows"), Some("ReSharper"));
        assert!(preset_title("custom.mine").is_none());
        assert!(is_preset("vscode-macos"));
        assert!(!is_preset("custom.mine"));
        assert_eq!(default_preset(), "intellij-macos");
    }

    #[test]
    fn normalize_binding_sorts_modifiers() {
        // `normalizeBinding`: `Meta+Shift+O` → `Shift+Meta+O` (Ctrl Alt
        // Shift Meta order), `meta+k   META+c` → `Meta+K Meta+C`.
        assert_eq!(normalize_binding("Meta+Shift+O").as_deref(), Some("Shift+Meta+O"));
        assert_eq!(normalize_binding("meta+k   META+c").as_deref(), Some("Meta+K Meta+C"));
        assert_eq!(normalize_binding("Shift Shift").as_deref(), Some("Shift Shift"));
        assert_eq!(normalize_binding("alt alt+up").as_deref(), Some("Alt Alt+up"));
        assert_eq!(normalize_binding("ctrl+wheeldown").as_deref(), Some("Ctrl+WheelDown"));
        assert!(normalize_binding("Meta+swipeleft").is_none(), "modifiers on a swipe never parse");
    }

    #[test]
    fn resolve_and_modify_bindings() {
        let d = draft();
        assert_eq!(resolve_bindings(&d, "navigate.gotoFile"), vec!["Shift+Meta+O".to_string()]);
        // addBinding appends to the resolved list.
        let added = add_binding(&d, "file.save", "Ctrl+S");
        let keys = added.get("file.save").unwrap();
        assert_eq!(keys, &vec!["Meta+S".to_string(), "Ctrl+S".to_string()]);
        // An override equal to the preset drops (with_bindings).
        assert!(with_bindings(&d, "file.save", vec!["Meta+S".into()]).is_empty());
        // A duplicate-equivalent binding does not create an override.
        assert!(add_binding(&d, "file.save", "meta+s").is_empty());
        // removeBinding unbinds to the empty list.
        let unbound = remove_binding(&d, "file.save", "Meta+S");
        assert_eq!(unbound.get("file.save").map(Vec::as_slice), Some(&[][..]));
        let d2 = KeymapDraft { preset: d.preset.clone(), overrides: unbound };
        assert_eq!(resolve_bindings(&d2, "file.save"), Vec::<String>::new());
        assert!(is_modified(&d2, "file.save"));
        // resetBindings clears the override.
        assert!(reset_bindings(&d2, "file.save").is_empty());
    }

    #[test]
    fn switch_preset_rebases_overrides() {
        let d = KeymapDraft {
            preset: "intellij-macos".into(),
            overrides: BTreeMap::from([
                ("file.save".to_string(), vec!["Meta+S".into(), "Ctrl+S".into()]),
                ("navigate.gotoFile".to_string(), vec!["Meta+P".into()]),
            ]),
        };
        let next = switch_preset(&d, "vscode-macos");
        assert_eq!(next.preset, "vscode-macos");
        // Meta+P is VS Code's own default for gotoFile: no longer an override.
        assert_eq!(next.overrides.keys().map(String::as_str).collect::<Vec<_>>(), vec!["file.save"]);
        assert_eq!(resolve_bindings(&next, "navigate.gotoFile"), vec!["Meta+P".to_string()]);
        assert_eq!(resolve_bindings(&next, "navigate.declaration"), vec!["F12".to_string()]);
    }

    #[test]
    fn whens_overlap_cases() {
        assert!(whens_overlap(None, Some("editorFocus")));
        assert!(whens_overlap(Some("editorFocus"), Some("editorFocus")));
        assert!(!whens_overlap(Some("editorFocus"), Some("!editorFocus")));
        assert!(!whens_overlap(Some("editorFocus"), Some("projectViewFocus")));
        assert!(!whens_overlap(Some("editorFocus && lang == 'rust'"), Some("lang == 'go'")));
        assert!(whens_overlap(Some("editorFocus || debug"), Some("debug && !editorFocus")));
        assert!(!whens_overlap(Some("a == 1"), Some("a != 1")));
        assert!(!whens_overlap(Some("editorFocus"), Some("terminalFocus")));
        assert!(whens_overlap(Some("editorFocus"), Some("editorTextFocus")));
        assert!(whens_overlap(Some("toolWindowFocus && !popupOpen"), Some("projectViewFocus")));
        assert!(!whens_overlap(Some("toolWindowFocus"), Some("editorFocus")));
        assert!(whens_overlap(Some("projectOpen"), Some("editorFocus")));
    }

    fn conflict_ids(c: &[Conflict]) -> Vec<&str> {
        c.iter().map(|x| x.action_id.as_str()).collect()
    }

    #[test]
    fn find_conflicts_same_prefix_and_scopes() {
        let actions = vec![
            with_when(action("code.duplicateLine", "Duplicate Line", Some("Code")), "editorFocus"),
            with_when(action("vcs.showDiff", "Show Diff", Some("VCS")), "changesViewFocus"),
            with_when(action("project.newFile", "New File", Some("Project")), "projectViewFocus"),
            with_when(action("code.generate", "Generate", Some("Code")), "editorFocus"),
            action("chord.one", "Chord", None),
            with_when(action("mine", "Mine", None), "editorFocus"),
        ];
        let d = KeymapDraft {
            preset: "intellij-macos".into(),
            overrides: BTreeMap::from([
                ("chord.one".to_string(), vec!["Meta+K Meta+C".into()]),
                ("mine".to_string(), vec![]),
            ]),
        };
        let ids = conflict_ids;
        assert_eq!(ids(&find_conflicts(&d, "Meta+D", "mine", &actions)), vec!["code.duplicateLine"]);
        assert_eq!(find_conflicts(&d, "Meta+D", "mine", &actions)[0].kind, "same");
        // Meta+N: New File (project view) and Generate (editor); only the
        // editor one overlaps mine's editorFocus.
        assert_eq!(ids(&find_conflicts(&d, "Meta+N", "mine", &actions)), vec!["code.generate"]);
        // Chord prefix.
        let prefix = find_conflicts(&d, "Meta+K", "mine", &actions);
        assert!(
            prefix.iter().any(|c| c.action_id == "chord.one" && c.kind == "prefix" && c.binding == "Meta+K Meta+C")
        );
        // removeConflicts unbinds the conflicting ones only.
        let c = find_conflicts(&d, "Meta+D", "mine", &actions);
        let overrides = remove_conflicts(&d, &c);
        assert_eq!(overrides.get("code.duplicateLine").map(Vec::as_slice), Some(&[][..]));
        assert!(!overrides.contains_key("vcs.showDiff"));
    }

    #[test]
    fn conflicts_respect_key_when() {
        let mut terminal_new = action("terminal.new", "New Terminal Tab", Some("Terminal"));
        terminal_new.when = Some("projectOpen".into());
        terminal_new.key_when = Some("terminalFocus".into());
        let mut terminal_new_in_editor = action("terminal.newInEditor", "New Terminal Tab in Editor", Some("Terminal"));
        terminal_new_in_editor.when = Some("projectOpen".into());
        terminal_new_in_editor.key_when = Some("!terminalFocus && activeToolWindow != 'terminal' && !popupOpen".into());
        let mut vcs_update = action("vcs.update", "Update Project…", Some("Git"));
        vcs_update.when = Some("vcsAvailable".into());
        let actions = vec![terminal_new, terminal_new_in_editor, vcs_update];
        let c = find_conflicts(&draft(), "Meta+T", "terminal.newInEditor", &actions);
        assert_eq!(c.iter().map(|x| x.action_id.as_str()).collect::<Vec<_>>(), vec!["vcs.update"]);
    }

    #[test]
    fn shortcut_query_parses_and_matches() {
        let m = |bindings: &[&str], query: &str| {
            let parsed = parse_shortcut_query(query)?;
            let owned: Vec<String> = bindings.iter().map(|s| s.to_string()).collect();
            Some(shortcut_query_matches(&owned, &parsed))
        };
        for q in ["ctrl+shift+n", "Ctrl+Shift+N", "shift+ctrl+n", "ctrl shift n", "Ctrl + Shift + N", "control+shift+n"]
        {
            assert_eq!(m(&["Ctrl+Shift+N"], q), Some(true), "{q}");
        }
        assert_eq!(m(&["Ctrl+N"], "ctrl+shift+n"), Some(false));
        assert_eq!(m(&["Ctrl+Shift+N"], "ctrl+n"), Some(false));
        assert_eq!(m(&["Ctrl+Shift+N"], "ctrl"), Some(true));
        assert_eq!(m(&["Ctrl+Shift+N"], "ctrl+shift"), Some(true));
        assert_eq!(m(&["Ctrl+Shift+N"], "ctrl+shift+"), Some(true));
        assert_eq!(m(&["Alt+N"], "ctrl"), Some(false));
        assert_eq!(m(&["Shift+Meta+O"], "⇧⌘O"), Some(true));
        assert_eq!(m(&["Shift+Meta+O"], "cmd+shift+o"), Some(true));
        assert_eq!(m(&["Meta+K Meta+C"], "Meta+K, Meta+C"), Some(true));
        assert_eq!(m(&["Meta+K Meta+C"], "cmd+k"), Some(true));
        assert_eq!(m(&["Meta+K Meta+C"], "cmd+k cmd+x"), Some(false));
        assert_eq!(m(&["Shift Shift"], "shift"), Some(true));
        assert_eq!(m(&["Ctrl+Escape"], "ctrl+esc"), Some(true));
        assert_eq!(m(&["Shift+F6"], "shift+f6"), Some(true));
        assert_eq!(m(&["F5"], "f5"), Some(true));
        // Plain words stay name searches.
        assert_eq!(parse_shortcut_query("save"), None);
        assert_eq!(parse_shortcut_query("go to file"), None);
        assert_eq!(parse_shortcut_query(""), None);
    }

    #[test]
    fn binding_matches_chord_prefixes() {
        // normalizeBinding runs on the recorded strokes first (model.ts:196).
        assert!(binding_matches(&["Meta+K Meta+C".into()], "Meta+K"));
        assert!(binding_matches(&["Shift+Meta+O".into()], "Meta+Shift+O"));
        assert!(!binding_matches(&["Meta+O".into()], "Meta+Shift+O"));
        assert!(binding_matches(&["Alt Alt+up".into()], "alt alt+up"));
        assert!(binding_matches(&[], ""));
        assert!(!binding_matches(&["Meta+O".into()], "Meta+"), "an unparsable recorded stroke matches nothing");
    }

    fn walk_keys(n: &KNode) -> Vec<String> {
        match n {
            KNode::Group { children, .. } => {
                let mut out = vec![n.key()];
                out.extend(children.iter().flat_map(walk_keys));
                out
            }
            KNode::Action { id, .. } => vec![id.clone()],
        }
    }

    fn leaf_ids(nodes: &[KNode]) -> Vec<String> {
        let mut out = Vec::new();
        for n in nodes {
            match n {
                KNode::Group { children, .. } => out.extend(leaf_ids(children)),
                KNode::Action { id, .. } => out.push(id.clone()),
            }
        }
        out
    }

    #[test]
    fn tree_groups_like_idea() {
        let actions = vec![
            action("find.inFile", "Find…", Some("Find")),
            action("edit.undo", "Undo", Some("Edit")),
            action("file.save", "Save All", Some("File")),
            action("debug.stepOver", "Step Over", Some("Debug")),
            action("toolwindow.project", "Project", Some("Tool Windows")),
            action("terminal.new", "New Terminal", Some("Terminal")),
            action("plugin.hello.say", "Say Hello", Some("Hello")),
            action("x.misc", "Misc", Some("Weird")),
            action("editor.showHint", "Show Hint", None),
        ];
        let tree = build_keymap_tree(&actions, &draft(), "", "");
        let keys = walk_keys;
        let root_keys: Vec<String> = tree.iter().map(|n| n.key()).collect();
        assert_eq!(
            root_keys,
            vec!["grp:Main Menu", "grp:Editor Actions", "grp:Tool Windows", "grp:Other", "grp:Plugins"]
        );
        assert_eq!(
            keys(&tree[0]),
            vec![
                "grp:Main Menu",
                "grp:Main Menu/File",
                "file.save",
                "grp:Main Menu/Edit",
                "edit.undo",
                "grp:Main Menu/Edit/Find",
                "find.inFile",
                "grp:Main Menu/Run",
                "grp:Main Menu/Run/Debugging Actions",
                "debug.stepOver",
            ]
        );
        assert_eq!(
            keys(&tree[4]),
            vec!["grp:Plugins", "grp:Plugins/Hello", "plugin.hello.say", "grp:Plugins/Terminal", "terminal.new",]
        );
        assert_eq!(group_path("x.misc", Some("Weird")), vec!["Other", "Weird"]);
    }

    #[test]
    fn tree_filters_by_name_and_shortcut() {
        let actions = vec![
            action("file.save", "Save All", Some("File")),
            action("navigate.gotoFile", "Go to File…", Some("Navigate")),
            action("internal.x", "Internal", None),
        ];
        let d = draft();
        // Hidden stays out; keymap-listed hidden actions stay in
        // (isKeymapAction, model.ts:35-42).
        let mut copy = action("edit.copy", "Copy", Some("Edit"));
        copy.hidden = true;
        copy.keymap = true;
        let with_copy = build_keymap_tree(&[actions.clone(), vec![copy]].concat(), &d, "copy", "");
        assert_eq!(leaf_ids(&with_copy), vec!["edit.copy"]);
        // Word-hump search.
        let by_name = build_keymap_tree(&actions, &d, "gofi", "");
        assert_eq!(leaf_ids(&by_name), vec!["navigate.gotoFile"]);
        // By recorded shortcut (model.ts:194-198 over preset bindings).
        let by_keys = build_keymap_tree(&actions, &d, "", "Meta+S");
        assert_eq!(leaf_ids(&by_keys), vec!["file.save"]);
        // Typed shortcut text in the name field (KeymapPage.tsx:127).
        let d2 = KeymapDraft {
            preset: "intellij-windows".into(),
            overrides: BTreeMap::from([
                ("a.one".to_string(), vec!["Ctrl+Shift+N".into()]),
                ("a.two".to_string(), vec!["Ctrl+N".into()]),
            ]),
        };
        let typed = vec![action("a.one", "Alpha", Some("File")), action("a.two", "Beta", Some("File"))];
        assert_eq!(leaf_ids(&build_keymap_tree(&typed, &d2, "ctrl+shift+n", "")), vec!["a.one"]);
        assert_eq!(leaf_ids(&build_keymap_tree(&typed, &d2, "ctrl+n", "")), vec!["a.two"]);
        assert_eq!(leaf_ids(&build_keymap_tree(&typed, &d2, "Ctrl", "")), vec!["a.one", "a.two"]);
    }

    #[test]
    fn custom_keymaps_duplicate_rename_delete() {
        let d = KeymapDraft {
            preset: "vscode-macos".into(),
            overrides: BTreeMap::from([("file.save".to_string(), vec!["Ctrl+S".into()])]),
        };
        let empty = BTreeMap::new();
        assert_eq!(copy_name("macOS", &empty), "macOS copy");
        let (id, customs) = duplicate_keymap(&d, &empty, "Mine");
        assert_eq!(id, "custom.mine");
        let mine = customs.get("custom.mine").unwrap();
        assert_eq!(mine.name, "Mine");
        assert_eq!(mine.parent, "vscode-macos");
        assert_eq!(mine.overrides.get("file.save").map(Vec::as_slice), Some(&["Ctrl+S".to_string()][..]));
        assert_eq!(copy_name("Mine", &customs), "Mine copy");
        assert!(validate_keymap_name("Mine", &customs, None).is_some_and(|e| e.contains("already exists")));
        assert!(validate_keymap_name("Mine", &customs, Some(&id)).is_none());
        assert!(validate_keymap_name("macOS", &empty, None).is_some_and(|e| e.contains("already exists")));
        assert!(validate_keymap_name("mine!", &empty, None).is_none(), "a name may repeat a preset id");
        assert_eq!(custom_keymap_id("mine!", &customs), "custom.mine-2");
        let renamed = rename_keymap(&customs, &id, "Ours");
        assert_eq!(keymap_name(&id, &renamed), "Ours");
        let (after, selected) = delete_keymap(&renamed, &id);
        assert!(after.is_empty());
        assert_eq!(selected, "vscode-macos");
        // withCustomOverrides stores edits on the custom keymap.
        let next = with_custom_overrides(&customs, &id, BTreeMap::new());
        assert!(next.get(&id).unwrap().overrides.is_empty());
    }

    #[test]
    fn active_draft_routes_custom_and_bundled() {
        let customs = BTreeMap::from([(
            "custom.mine".to_string(),
            CustomKeymap {
                name: "Mine".into(),
                parent: "vscode-macos".into(),
                overrides: BTreeMap::from([("file.save".to_string(), vec!["Ctrl+S".into()])]),
            },
        )]);
        let custom = active_draft("custom.mine", BTreeMap::from([("x.y".to_string(), vec![])]), &customs);
        assert_eq!(
            custom,
            KeymapDraft {
                preset: "vscode-macos".into(),
                overrides: BTreeMap::from([("file.save".to_string(), vec!["Ctrl+S".into()])]),
            }
        );
        let bundled = active_draft("intellij-macos", BTreeMap::from([("x.y".to_string(), vec![])]), &customs);
        assert_eq!(
            bundled,
            KeymapDraft { preset: "intellij-macos".into(), overrides: BTreeMap::from([("x.y".to_string(), vec![])]) }
        );
        assert_eq!(active_draft("custom.gone", BTreeMap::new(), &customs).preset, default_preset());
    }

    #[test]
    fn word_match_substring_and_humps() {
        assert_eq!(word_match("Go to File…", "file"), Some(vec![6, 7, 8, 9]));
        // Word-start initials: "gtf" matches Go, to, File.
        assert_eq!(word_match("Go to File…", "gtf"), Some(vec![0, 3, 6]));
        // Word-start humps: "Cycle Identifier Case" matches "cic".
        assert_eq!(word_match("Cycle Identifier Case", "cic"), Some(vec![0, 6, 17]));
        assert_eq!(word_match("Save All", ""), Some(Vec::new()));
    }

    #[test]
    fn group_keys_walks_groups() {
        let actions = vec![action("file.save", "Save All", Some("File")), action("edit.copy", "Copy", Some("Edit"))];
        let tree = build_keymap_tree(&actions, &draft(), "", "");
        assert_eq!(group_keys(&tree), vec!["grp:Main Menu", "grp:Main Menu/File", "grp:Main Menu/Edit"]);
    }

    #[test]
    fn parse_bindings_reports_errors() {
        let (parsed, errors) = parse_bindings(&["Meta+F12".to_string(), "Meta+".to_string()]);
        assert_eq!(parsed.len(), 1);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("Meta+"));
    }

    #[test]
    fn draft_from_settings_selects_custom_keymap() {
        let mut settings = Settings { keymap: "custom.mine".into(), ..Default::default() };
        settings.custom_keymaps.insert(
            "custom.mine".into(),
            CustomKeymap {
                name: "Mine".into(),
                parent: "vscode-macos".into(),
                overrides: BTreeMap::from([("file.save".to_string(), vec!["Ctrl+S".into()])]),
            },
        );
        let d = draft_from_settings(&settings);
        assert_eq!(d.preset, "vscode-macos");
        assert_eq!(d.overrides.get("file.save").map(Vec::as_slice), Some(&["Ctrl+S".to_string()][..]));
    }

    #[test]
    fn binding_table_applies_overrides_over_the_preset() {
        let d = KeymapDraft {
            preset: "intellij-macos".into(),
            overrides: BTreeMap::from([("file.save".to_string(), vec!["Ctrl+S".to_string()])]),
        };
        let table = binding_table(&d);
        let registry = ide_gpui::platform::actions::ActionRegistry::default();
        registry
            .register_with(
                None,
                ide_gpui::platform::actions::ActionSpec {
                    id: "file.save".into(),
                    title: "Save All".into(),
                    run: Some(Box::new(|_| {})),
                    ..Default::default()
                },
            )
            .unwrap();
        let ctx = ContextKeys::new();
        // The override wins: Ctrl+S resolves to file.save, and file.save's
        // preset binding (Meta+S) resolves nothing (replaced, not added).
        let ctrl_s = [Stroke::Key { mods: vec![ide_gpui::platform::keymap::Modifier::Ctrl], key: Key::Char('S') }];
        assert_eq!(table.resolve_strokes(&ctrl_s, &registry, &ctx), Some("file.save".to_string()));
        let meta_s = [Stroke::Key { mods: vec![ide_gpui::platform::keymap::Modifier::Meta], key: Key::Char('S') }];
        assert_eq!(table.resolve_strokes(&meta_s, &registry, &ctx), None);
    }

    #[test]
    fn mouse_bindings_survive_the_table() {
        // The editor's mouse-selection actions keep their preset bindings.
        let table = binding_table(&draft());
        let registry = ide_gpui::platform::actions::ActionRegistry::default();
        registry
            .register_with(
                None,
                ide_gpui::platform::actions::ActionSpec {
                    id: "editor.addOrRemoveCaret".into(),
                    title: "Add or Remove Caret".into(),
                    run: Some(Box::new(|_| {})),
                    ..Default::default()
                },
            )
            .unwrap();
        let ctx = ContextKeys::new();
        let alt_shift_click = [Stroke::Mouse {
            mods: vec![ide_gpui::platform::keymap::Modifier::Alt, ide_gpui::platform::keymap::Modifier::Shift],
            action: MouseAction::Button(1),
        }];
        assert_eq!(
            table.resolve_strokes(&alt_shift_click, &registry, &ctx),
            Some("editor.addOrRemoveCaret".to_string())
        );
    }
}
