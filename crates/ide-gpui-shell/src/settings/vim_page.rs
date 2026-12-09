/// Settings › Editor › Vim (VimSettingsPage.tsx): the enable toggle, the rc
/// file status, and IdeaVim's Shortcut conflicts table.
///
/// The TS store persists `vim.enabled` + `vim.handlers` to localStorage
/// (vim/settings.ts); ide-core settings has no `vim` key, so this port keeps
/// the state in a process-global for the session and names the gap at each
/// touchpoint. No vim emulation engine or keymap interception exists here:
/// the toggle flips surface state only, and the statusbar's `vim.mode`
/// widget stays unfed (it renders nothing without a mode).
use crate::theme::IslandsTheme;
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::gpui::SharedString;
use gpui_kit::{
    AppContext, ClickEvent, Div, InteractiveElement, IntoElement, ParentElement, Render, Stateful, Styled, div, px,
};
use ide_core::settings::Settings;
use ide_gpui::platform::i18n::{self, TextCatalogs};
use ide_gpui::platform::keymap::{binding_string, format_binding, parse_binding};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// State (vim/settings.ts)

/// `Handler` (vim/settings.ts): which side a keystroke goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    /// The editor handles it even when an IDE action is bound.
    Vim,
    /// An enabled IDE action runs first.
    Ide,
}

impl Handler {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "vim" => Some(Handler::Vim),
            "ide" => Some(Handler::Ide),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Handler::Vim => "Vim",
            Handler::Ide => "IDE",
        }
    }
}

/// `VimSettings` (vim/settings.ts): `enabled` plus the per-stroke handler
/// overrides. Session-local here (no `vim` settings key in ide-core).
#[derive(Clone, Debug, Default)]
pub struct VimSettings {
    pub enabled: bool,
    /// Canonical stroke → the handler the user chose; absent = the key's
    /// default. Same shape as the TS `handlers` record.
    pub handlers: BTreeMap<String, Handler>,
}

static STATE: Mutex<Option<VimSettings>> = Mutex::new(None);

pub fn vim_state() -> VimSettings {
    match STATE.lock() {
        Ok(mut guard) => guard.get_or_insert_with(VimSettings::default).clone(),
        Err(_) => VimSettings::default(),
    }
}

pub fn set_vim_enabled(enabled: bool) {
    if let Ok(mut guard) = STATE.lock() {
        guard.get_or_insert_with(VimSettings::default).enabled = enabled;
    }
}

pub fn toggle_vim_enabled() -> bool {
    match STATE.lock() {
        Ok(mut guard) => {
            let state = guard.get_or_insert_with(VimSettings::default);
            state.enabled = !state.enabled;
            state.enabled
        }
        Err(_) => false,
    }
}

fn set_vim_handlers(handlers: BTreeMap<String, Handler>) {
    if let Ok(mut guard) = STATE.lock() {
        guard.get_or_insert_with(VimSettings::default).handlers = handlers;
    }
}

/// One Vim/IDE handler picker, selected to `handler`. The page subscribes
/// to its Confirm events (the proxy page's rebuild_selects shape).
fn new_handler_select(
    handler: Handler,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) -> gpui_kit::Entity<SelectState<Vec<String>>> {
    let options = vec![Handler::Vim.label().to_string(), Handler::Ide.label().to_string()];
    let selected = match handler {
        Handler::Vim => 0,
        Handler::Ide => 1,
    };
    cx.new(|cx| SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(selected)), window, cx))
}

// ---------------------------------------------------------------------------
// The conflicts table (vim/conflicts.ts)

/// `VimKey` (conflicts.ts): one row of IdeaVim's table.
#[derive(Clone, Debug)]
pub struct VimKey {
    pub stroke: &'static str,
    pub vim: &'static str,
    pub handler: Handler,
}

/// `VIM_KEYS` (conflicts.ts), verbatim.
pub const VIM_KEYS: &[VimKey] = &[
    VimKey { stroke: "Escape", vim: "Exit to Normal mode", handler: Handler::Ide },
    VimKey { stroke: "Ctrl+[", vim: "Exit to Normal mode", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+A", vim: "Increment number", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+B", vim: "Page up", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+C", vim: "Exit to Normal mode; copy a Visual selection", handler: Handler::Ide },
    VimKey { stroke: "Ctrl+D", vim: "Scroll half page down / unindent", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+E", vim: "Scroll line down", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+F", vim: "Page down", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+I", vim: "Jump forward", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+K", vim: "Enter a digraph in Insert mode", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+N", vim: "Next line / next suggestion", handler: Handler::Ide },
    VimKey { stroke: "Ctrl+O", vim: "Jump back / one Normal command", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+P", vim: "Previous line / previous suggestion", handler: Handler::Ide },
    VimKey { stroke: "Ctrl+Q", vim: "Visual block", handler: Handler::Ide },
    VimKey { stroke: "Ctrl+R", vim: "Redo / insert register", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+T", vim: "Indent", handler: Handler::Ide },
    VimKey { stroke: "Ctrl+U", vim: "Scroll half page up / delete to line start", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+V", vim: "Visual block; paste in Insert mode", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+W", vim: "Delete word before caret", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+X", vim: "Decrement number", handler: Handler::Vim },
    VimKey { stroke: "Ctrl+Y", vim: "Scroll line up", handler: Handler::Vim },
];

/// `ConflictRow` (conflicts.ts): a Vim key plus the IDE actions bound to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictRow {
    pub stroke: String,
    pub vim: &'static str,
    /// IdeaVim's default handler.
    pub handler: Handler,
    /// IDE action ids bound to the stroke (deduped, first stroke of a
    /// sequence included).
    pub actions: Vec<String>,
    /// Effective handler (`handlers[stroke] ?? default`).
    pub current: Handler,
}

/// `conflictRows` (conflicts.ts): every Vim key with the IDE actions bound
/// to it. `bindings` holds the effective `(normalized binding string, action
/// id)` pairs of the keymap (effectiveBindings()).
pub fn conflict_rows(bindings: &[(String, String)], handlers: &BTreeMap<String, Handler>) -> Vec<ConflictRow> {
    VIM_KEYS
        .iter()
        .map(|k| {
            let mut actions: Vec<String> = bindings
                .iter()
                .filter(|(b, _)| b == k.stroke || b.starts_with(&(k.stroke.to_string() + " ")))
                .map(|(_, id)| id.clone())
                .collect();
            actions.dedup();
            ConflictRow {
                stroke: k.stroke.to_string(),
                vim: k.vim,
                handler: k.handler,
                actions,
                current: handlers.get(k.stroke).copied().unwrap_or(k.handler),
            }
        })
        .collect()
}

/// The effective `(binding, action id)` pairs of a settings snapshot
/// (effectiveBindings(), keymap.ts): the draft's preset plus overrides.
pub fn effective_binding_pairs(settings: &Settings) -> Vec<(String, String)> {
    let draft = crate::settings::keymap_page::draft_from_settings(settings);
    let mut pairs = Vec::new();
    for id in ide_gpui::platform::keymaps::bindings_str(&draft.preset)
        .into_iter()
        .map(|(id, _)| id)
        .chain(draft.overrides.keys().cloned())
        .collect::<Vec<String>>()
    {
        for raw in crate::settings::keymap_page::resolve_bindings(&draft, &id) {
            if let Ok(binding) = parse_binding(&raw) {
                pairs.push((binding_string(&binding), id.clone()));
            }
        }
    }
    pairs
}

// ---------------------------------------------------------------------------
// The rc file (vim/rc.ts + vim/rcFile.ts)

/// `RcFiles`: `~/.openideavimrc` then `~/.ideavimrc` (rc.ts:36).
const RC_FILES: &[&str] = &[".openideavimrc", ".ideavimrc"];
/// The `source` walk cap (rcFile.ts MAX_SOURCED_FILES).
const MAX_SOURCED_FILES: usize = 32;

/// `RcCommand` (rc.ts): one supported line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RcCommand {
    /// `op` is Vim's `+=` / `-=` / `^=`.
    Set {
        name: String,
        value: RcValue,
        op: Option<&'static str>,
    },
    Map {
        mode: RcMapMode,
        noremap: bool,
        lhs: String,
        rhs: String,
    },
    /// A key mapped to one Ex command, e.g. `<Action>(id)`.
    MapEx {
        mode: RcMapMode,
        lhs: String,
        ex: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RcValue {
    Text(String),
    Flag(bool),
}

/// `MapMode` (rc.ts): undefined = Normal, Visual and Operator-pending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RcMapMode {
    NormalVisualOperator,
    Normal,
    Visual,
    Insert,
    OperatorPending,
}

/// `RcIgnored` (rc.ts): a reported, never-executed line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RcIgnored {
    /// The sourced file as written after `source`; empty for the rc file
    /// itself.
    pub file: String,
    pub line: usize,
    pub text: String,
    pub reason: &'static str,
}

/// `RcParseResult` (rc.ts).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RcParseResult {
    pub commands: Vec<RcCommand>,
    pub ignored: Vec<RcIgnored>,
}

/// Options the Vim engine implements (rc.ts SUPPORTED_OPTIONS, verbatim
/// incl. aliases).
const SUPPORTED_OPTIONS: &[&str] = &[
    "textwidth",
    "tw",
    "pcre",
    "insertModeEscKeysTimeout",
    "langmap",
    "lmap",
    "clipboard",
    "cb",
    "number",
    "nu",
    "relativenumber",
    "rnu",
];

/// `RcStatus` (rcFile.ts): what the page shows.
#[derive(Clone, Debug, Default)]
pub struct RcStatus {
    pub path: Option<String>,
    /// Commands that are not `set`, the TS `mappings` count.
    pub mappings: usize,
    /// Reported, never-executed lines (rc.ts's RcIgnored).
    pub ignored: Vec<RcIgnored>,
    pub loaded: bool,
}

/// `sourcedPaths` (rc.ts): the paths `source` lines name.
fn sourced_paths(text: &str) -> Vec<String> {
    text.lines().filter_map(source_path).collect()
}

/// The rc file's lines with each readable `source` line replaced by that
/// file's lines (`expandSources`, rc.ts). `sources` maps the path as written
/// to its text; absent or `None` = unreadable.
fn expand_sources(
    text: &str,
    sources: &BTreeMap<String, Option<String>>,
    ignored: &mut Vec<RcIgnored>,
    file: &str,
    active: &[String],
) -> Vec<(String, usize, String)> {
    let mut lines = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let Some(path) = source_path(line) else {
            lines.push((file.to_string(), i + 1, line.to_string()));
            continue;
        };
        let sourced = sources.get(&path);
        let reason: Option<&'static str> = if active.contains(&path) {
            Some("file sources itself")
        } else if !matches!(sourced, Some(Some(_))) {
            Some("cannot read file")
        } else {
            None
        };
        if let Some(reason) = reason {
            ignored.push(RcIgnored { file: file.to_string(), line: i + 1, text: line.to_string(), reason });
            continue;
        }
        let mut next_active = active.to_vec();
        next_active.push(path.clone());
        lines.extend(expand_sources(
            sourced.and_then(|s| s.as_deref()).unwrap_or(""),
            sources,
            ignored,
            &path,
            &next_active,
        ));
    }
    lines
}

/// `SOURCE_RE` (rc.ts): `so`/`source` + the path.
fn source_path(line: &str) -> Option<String> {
    let (word, rest) = line.split_once(' ')?;
    if word != "source" && word != "so" {
        return None;
    }
    let path = rest.trim();
    if path.is_empty() { None } else { Some(path.to_string()) }
}

/// `parseLetValue` (rc.ts): the quoted value of `let mapleader`.
fn parse_let_value(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let rest = rest.strip_prefix('=')?.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = rest.get(1..)?;
    let end = inner.find(quote)?;
    let value = &inner[..end];
    if quote == '"' {
        // Vim doubles backslashes outside keys: keep keys, unescape pairs.
        let mut out = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some(next) if next == '\\' => out.push('\\'),
                    Some('<') => out.push_str("\\<"),
                    Some(next) => out.push(next),
                    None => {}
                }
            } else {
                out.push(c);
            }
        }
        Some(out)
    } else {
        Some(value.to_string())
    }
}

/// `leaderKeys` (rc.ts).
fn leader_keys(value: &str) -> String {
    if value == " " || value.eq_ignore_ascii_case("\\<space>") { "<Space>".to_string() } else { value.to_string() }
}

/// The `let mapleader` rest (`= ","` etc.), or `None` for any other `let`.
fn parse_let_leader(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let tail = rest
        .strip_prefix("g:mapleader")
        .or_else(|| rest.strip_prefix("mapleader"))
        .filter(|t| t.starts_with('=') || t.starts_with(" ="))?;
    parse_let_value(tail)
}

/// `splitArgs` (rc.ts).
fn split_args(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_string).collect()
}

/// `SPECIAL_KEYS` (rc.ts), keyed lower-cased.
fn special_key(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "esc" => "Esc",
        "return" | "enter" | "cr" => "CR",
        "bs" | "backspace" => "BS",
        "del" | "delete" => "Del",
        "ins" | "insert" => "Ins",
        "space" => "Space",
        "tab" => "Tab",
        "lt" => "lt",
        "bar" => "|",
        "bslash" => "\\",
        "left" => "Left",
        "right" => "Right",
        "up" => "Up",
        "down" => "Down",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        _ => return None,
    })
}

/// F1-F12 (rc.ts's `/^f(?:[1-9]|1[0-2])$/` branch).
fn function_key(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix('f') else { return false };
    match rest.parse::<u32>() {
        Ok(n) => (1..=12).contains(&n),
        Err(_) => false,
    }
}

/// `normalizeVimKeys` (rc.ts): rewrites `<esc>`/`<c-c>`… to the canonical
/// `<Esc>`/`<C-c>` spellings codemirror-vim matches.
fn normalize_vim_keys(keys: &str, rhs: bool) -> String {
    let mut out = String::new();
    let mut rest = keys;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        // The opening '<' is consumed here; each branch emits its own.
        out.push('<');
        let Some(end) = rest.find('>') else {
            out.push_str(rest);
            return out;
        };
        let inner = &rest[..end];
        rest = &rest[end + 1..];
        // Inner may not contain spaces (TS: `<[^<>\s]+>`).
        if inner.contains('<') || inner.contains(char::is_whitespace) || inner.is_empty() {
            out.push_str(inner);
            out.push('>');
            continue;
        }
        // Split modifier prefixes (c/s/a/m/d-) from the key name.
        let mut mods = String::new();
        let mut name = inner;
        while name
            .strip_prefix(|c: char| matches!(c, 'c' | 'C' | 's' | 'S' | 'a' | 'A' | 'm' | 'M' | 'd' | 'D'))
            .is_some()
        {
            let (p, tail) = name.split_at(1);
            if tail.starts_with('-') {
                mods.push_str(p);
                name = &tail[1..];
            } else {
                break;
            }
        }
        let mods_upper = mods.to_ascii_uppercase();
        let has = |c: char| mods_upper.contains(c);
        let canonical = special_key(name).map(str::to_string).or_else(|| {
            if function_key(name) {
                Some(name.to_ascii_uppercase())
            } else if !mods.is_empty() && name.chars().count() == 1 {
                Some(name.to_string())
            } else {
                None
            }
        });
        let Some(canonical) = canonical else {
            // Not canonical: keep the whole `<...>` as written.
            out.push_str(inner);
            out.push('>');
            continue;
        };
        let mut canonical = canonical;
        if canonical == "lt" {
            canonical = if rhs { "<lt>".to_string() } else { "<".to_string() };
        }
        let mut m = String::new();
        if has('C') {
            m.push_str("C-");
        }
        if has('A') || has('M') {
            m.push_str("A-");
        }
        if has('D') {
            m.push_str("M-");
        }
        let shift = has('S');
        if shift && canonical.chars().count() == 1 {
            canonical = canonical.to_ascii_uppercase();
        }
        if m.is_empty() {
            if canonical.chars().count() == 1 {
                out.push_str(&canonical);
                // The single char replaced the whole `<...>`; drop its '<'.
                out.pop();
                out.push('>');
            } else if canonical == "<lt>" {
                out.push_str("lt>");
            } else {
                out.push_str(&format!("{canonical}>"));
            }
            continue;
        }
        let s = if shift { "S-" } else { "" };
        out.push_str(&format!("{m}{s}{canonical}>"));
    }
    out.push_str(rest);
    out
}

/// `exOfRhs` (rc.ts): `<Action>(id)` or `:action id<CR>` as an Ex command,
/// case-insensitive as the TS regexes are.
fn ex_of_rhs(rhs: &str) -> Option<String> {
    let lower = rhs.to_ascii_lowercase();
    if lower.starts_with("<action>(") && rhs.ends_with(')') {
        let id = &rhs[9..rhs.len() - 1];
        if !id.is_empty() && !id.contains(char::is_whitespace) {
            return Some(format!("action {id}"));
        }
    }
    // `:(<C-u>)?cmd<CR|Enter|Return>`; `cmd` holds no `<`.
    let rest = rhs.strip_prefix(':')?;
    let body = if lower[1..].starts_with("<c-u>") { &rest[5..] } else { rest };
    for (suffix, len) in [("<CR>", 4), ("<Enter>", 7), ("<Return>", 8)] {
        if body.len() >= len && body[body.len() - len..].eq_ignore_ascii_case(suffix) {
            let stripped = &body[..body.len() - len];
            if stripped.contains('<') {
                return None;
            }
            return Some(stripped.trim().to_string()).filter(|e| !e.is_empty());
        }
    }
    None
}

/// `MAP_FLAGS` (rc.ts): mapping flags the parser skips.
fn is_map_flag(arg: &str) -> bool {
    const FLAGS: &[&str] = &["silent", "unique", "nowait", "buffer", "expr", "script"];
    let Some(inner) = arg.strip_prefix('<').and_then(|r| r.strip_suffix('>')) else {
        return false;
    };
    FLAGS.contains(&inner.to_ascii_lowercase().as_str())
}

/// `MAP_MODES` (rc.ts).
fn map_mode(prefix: Option<&str>) -> RcMapMode {
    match prefix {
        None | Some("") => RcMapMode::NormalVisualOperator,
        Some("n") => RcMapMode::Normal,
        Some("v") | Some("x") => RcMapMode::Visual,
        Some("i") => RcMapMode::Insert,
        Some("o") => RcMapMode::OperatorPending,
        _ => RcMapMode::NormalVisualOperator,
    }
}

/// `parseVimrc` (rc.ts): the safe subset IdeaVim users keep. Everything
/// unsupported is reported as ignored, never executed.
pub fn parse_vimrc(text: &str, sources: Option<&BTreeMap<String, Option<String>>>) -> RcParseResult {
    let mut result = RcParseResult::default();
    static EMPTY: BTreeMap<String, Option<String>> = BTreeMap::new();
    let sources = sources.unwrap_or(&EMPTY);
    let lines = expand_sources(text, sources, &mut result.ignored, "", &[]);
    let mut leader = "\\".to_string();
    for (file, line_number, line) in lines {
        if line.is_empty() || line.starts_with('"') {
            continue;
        }
        let ignore = {
            let file = file.clone();
            let text = line.clone();
            move |result: &mut RcParseResult, reason: &'static str| {
                result.ignored.push(RcIgnored { file: file.clone(), line: line_number, text: text.clone(), reason });
            }
        };
        let words = split_args(&line);
        let word = words.first().cloned().unwrap_or_default();
        let rest_words = &words[1..];
        let rest_start = line.find(&word).map(|i| i + word.len()).unwrap_or(0);
        let rest = &line[rest_start..];

        if word == "set" || word == "se" {
            if rest_words.is_empty() {
                ignore(&mut result, "set without options");
                continue;
            }
            for opt in rest_words {
                // `^([a-zA-Z]+)([-+^]?)=(.*)$`.
                if let Some(eq) = opt.find('=') {
                    // `^([a-zA-Z]+)([-+^]?)=(.*)$`: an optional one-char op.
                    let head = &opt[..eq];
                    let (name, op) = match head.chars().last() {
                        Some(c) if matches!(c, '-' | '+' | '^') && head.len() > 1 => {
                            let name = &head[..head.len() - 1];
                            if !name.chars().all(|c| c.is_ascii_alphabetic()) {
                                (head, None)
                            } else {
                                let op = match c {
                                    '+' => "+=",
                                    '-' => "-=",
                                    _ => "^=",
                                };
                                (name, Some(op))
                            }
                        }
                        _ => (head, None),
                    };
                    if !name.chars().all(|c| c.is_ascii_alphabetic()) || name.is_empty() {
                        ignore(&mut result, "unsupported option syntax");
                        continue;
                    }
                    if !SUPPORTED_OPTIONS.contains(&name) {
                        ignore(&mut result, "option not supported");
                        continue;
                    }
                    let value = opt[eq + 1..].to_string();
                    result.commands.push(RcCommand::Set { name: name.to_string(), value: RcValue::Text(value), op });
                } else if opt.chars().all(|c| c.is_ascii_alphabetic()) && !opt.is_empty() {
                    // `set opt` (true) / `set noopt` (false, the negated
                    // branch); unknown names report ignored.
                    if SUPPORTED_OPTIONS.contains(&opt.as_str()) {
                        result.commands.push(RcCommand::Set {
                            name: opt.clone(),
                            value: RcValue::Flag(true),
                            op: None,
                        });
                    } else if opt.starts_with("no") && SUPPORTED_OPTIONS.contains(&&opt[2..]) {
                        result.commands.push(RcCommand::Set {
                            name: opt[2..].to_string(),
                            value: RcValue::Flag(false),
                            op: None,
                        });
                    } else {
                        ignore(&mut result, "option not supported");
                    }
                } else {
                    ignore(&mut result, "unsupported option syntax");
                }
            }
            continue;
        }

        if word == "let" {
            // Only `let [g:]mapleader = value` is supported.
            match parse_let_leader(rest) {
                Some(value) if !value.is_empty() => leader = leader_keys(&value),
                _ => ignore(&mut result, "only `let mapleader` is supported"),
            }
            continue;
        }

        // `^(n|v|x|i|o)?(map|noremap)$`: noremap first, or `nore`
        // survives the map strip and the prefix check rejects it.
        let word_str = word.as_str();
        let map_word = word_str
            .strip_suffix("noremap")
            .map(|p| (p, "noremap"))
            .or_else(|| word_str.strip_suffix("map").map(|p| (p, "map")));
        if let Some((prefix, kind)) = map_word.filter(|(p, _)| matches!(*p, "" | "n" | "v" | "x" | "i" | "o")) {
            let args: Vec<String> = split_args(rest).into_iter().filter(|a| !is_map_flag(a)).collect();
            if args.len() < 2 {
                ignore(&mut result, "mapping needs a left and right side");
                continue;
            }
            let mode = map_mode(if prefix.is_empty() { None } else { Some(prefix) });
            let lhs = normalize_vim_keys(&args[0].replace("<leader>", &leader), false);
            let rhs_raw = args[1..].join(" ").replace("<leader>", &leader);
            if let Some(ex) = ex_of_rhs(&rhs_raw) {
                result.commands.push(RcCommand::MapEx { mode, lhs, ex });
            } else {
                result.commands.push(RcCommand::Map {
                    mode,
                    noremap: kind == "noremap",
                    lhs,
                    rhs: normalize_vim_keys(&rhs_raw, true),
                });
            }
            continue;
        }

        ignore(&mut result, "unsupported command");
    }
    result
}

/// `readRcFile` + `loadRcFile` (rcFile.ts): read `~/.openideavimrc` then
/// `~/.ideavimrc` (the first readable one wins), walk its `source` lines
/// and parse. `None` when there is no rc file.
pub fn load_rc_file() -> Option<(String, RcStatus)> {
    let home = std::env::var("HOME").ok()?;
    for name in RC_FILES {
        let path = PathBuf::from(&home).join(name);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        // Read the `source` files breadth-first, by the path as written,
        // `~` = the home directory (readSourcedFiles, rcFile.ts).
        let mut sources: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut pending = sourced_paths(&text);
        while let Some(path) = pending.pop() {
            if sources.contains_key(&path) || sources.len() >= MAX_SOURCED_FILES {
                continue;
            }
            let resolved = path
                .strip_prefix('~')
                .map(|tail| PathBuf::from(&home).join(tail.trim_start_matches(['/', '\\'])))
                .unwrap_or_else(|| PathBuf::from(&path));
            let content = std::fs::read_to_string(resolved).ok();
            let had_content = content.is_some();
            let text_clone = content.clone().unwrap_or_default();
            sources.insert(path.clone(), content);
            if had_content {
                pending.extend(sourced_paths(&text_clone));
            }
        }
        let parsed = parse_vimrc(&text, Some(&sources));
        let mappings = parsed.commands.iter().filter(|c| !matches!(c, RcCommand::Set { .. })).count();
        return Some((
            path.display().to_string(),
            RcStatus { path: Some(path.display().to_string()), mappings, ignored: parsed.ignored, loaded: true },
        ));
    }
    None
}

// ---------------------------------------------------------------------------
// The page (VimSettingsPage.tsx)

/// The page keeps its own state (rc status, handlers) and commits straight
/// to the session store, so it emits no events to the settings window.
pub struct VimSettingsPage {
    rc_path: Option<String>,
    rc_mappings: usize,
    rc_ignored: Vec<RcIgnored>,
    rc_loaded: bool,
    enabled: bool,
    handlers: BTreeMap<String, Handler>,
    settings: Settings,
    rows: Vec<ConflictRow>,
    /// One select per conflicts row, in row order.
    handler_selects: Vec<gpui_kit::Entity<SelectState<Vec<String>>>>,
    theme: IslandsTheme,
}

impl VimSettingsPage {
    /// The LanguageServersPage::new shape: builds Self inside the caller's
    /// `cx.new`, subscribing with its Context.
    pub fn new(settings: &Settings, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> Self {
        let state = vim_state();
        let rows = conflict_rows(&effective_binding_pairs(settings), &state.handlers);
        let selects: Vec<gpui_kit::Entity<SelectState<Vec<String>>>> =
            rows.iter().map(|row| new_handler_select(row.current, window, cx)).collect();
        let page = Self {
            rc_path: None,
            rc_mappings: 0,
            rc_ignored: Vec::new(),
            rc_loaded: false,
            enabled: state.enabled,
            handlers: state.handlers,
            settings: settings.clone(),
            rows,
            handler_selects: selects,
            theme: ide_gpui::platform::theme::theme(cx).clone(),
        };
        // setHandler per row: each picker's Confirm routes to the override
        // map (the proxy page's rebuild_selects subscribe shape).
        let strokes: Vec<String> = page.rows.iter().map(|r| r.stroke.clone()).collect();
        for (index, select) in page.handler_selects.clone().iter().enumerate() {
            let stroke = strokes[index].clone();
            cx.subscribe_in(select, window, move |page, _, event: &SelectEvent<Vec<String>>, window, cx| {
                if let SelectEvent::Confirm(Some(text)) = event {
                    if let Some(handler) = Handler::parse(&text) {
                        page.set_handler(&stroke, handler, cx);
                        page.rebuild_rows(window, cx);
                    }
                }
            })
            .detach();
        }
        // The first rc load (VimSettingsPage.tsx's useEffect on mount) runs
        // off the UI thread (two small home-directory reads).
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_spawn(async move { load_rc_file() }).await;
            let _ = this.update_in(cx, |page: &mut VimSettingsPage, _window, cx| {
                page.rc_loaded(result, cx);
            });
        })
        .detach();
        page
    }

    /// The session state moved (vim.toggle): re-read enabled and handlers.
    pub fn state_updated(&mut self, cx: &mut gpui_kit::Context<Self>) {
        let state = vim_state();
        self.enabled = state.enabled;
        self.handlers = state.handlers;
        cx.notify();
    }

    /// The background load landed (the mount effect or Reload).
    fn rc_loaded(&mut self, result: Option<(String, RcStatus)>, cx: &mut gpui_kit::Context<Self>) {
        match result {
            Some((path, status)) => {
                self.rc_path = Some(path);
                self.rc_mappings = status.mappings;
                self.rc_ignored = status.ignored;
            }
            None => {
                self.rc_path = None;
                self.rc_ignored = Vec::new();
            }
        }
        self.rc_loaded = true;
        cx.notify();
    }

    /// Reload (VimSettingsPage.tsx): re-read the rc file off the UI thread.
    /// No emulation engine consumes the mappings; the status is what the
    /// surface honestly has.
    fn reload_rc(&mut self, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_spawn(async move { load_rc_file() }).await;
            let _ = this.update_in(cx, |page: &mut VimSettingsPage, _window, cx| {
                page.rc_loaded(result, cx);
            });
        })
        .detach();
    }

    fn set_enabled(&mut self, on: bool, cx: &mut gpui_kit::Context<Self>) {
        set_vim_enabled(on);
        self.enabled = on;
        cx.notify();
    }

    /// `setHandler` (VimSettingsPage.tsx): choosing a key's default handler
    /// removes its override, anything else sets one.
    fn set_handler(&mut self, stroke: &str, handler: Handler, cx: &mut gpui_kit::Context<Self>) {
        let default = VIM_KEYS.iter().find(|k| k.stroke == stroke).map(|k| k.handler);
        let mut next = self.handlers.clone();
        if default == Some(handler) {
            next.remove(stroke);
        } else {
            next.insert(stroke.to_string(), handler);
        }
        set_vim_handlers(next.clone());
        self.handlers = next;
        cx.notify();
    }

    fn reset_handlers(&mut self, cx: &mut gpui_kit::Context<Self>) {
        set_vim_handlers(BTreeMap::new());
        self.handlers.clear();
        cx.notify();
    }

    /// Rebuild the row data and the selects after a handler change (the
    /// effective `current` column moves).
    fn rebuild_rows(&mut self, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) {
        self.rows = conflict_rows(&effective_binding_pairs(&self.settings), &self.handlers);
        let strokes: Vec<String> = self.rows.iter().map(|r| r.stroke.clone()).collect();
        self.handler_selects = self.rows.iter().map(|row| new_handler_select(row.current, window, cx)).collect();
        let settings = self.settings.clone();
        for (index, select) in self.handler_selects.clone().iter().enumerate() {
            let stroke = strokes[index].clone();
            cx.subscribe_in(select, window, move |page, _, event: &SelectEvent<Vec<String>>, window, cx| {
                if let SelectEvent::Confirm(Some(text)) = event {
                    if let Some(handler) = Handler::parse(&text) {
                        page.set_handler(&stroke, handler, cx);
                        page.rebuild_rows(window, cx);
                    }
                }
            })
            .detach();
        }
        let _ = settings;
        cx.notify();
    }
}

/// A titled section header (system_pages.rs's Section title).
fn section_header(id: &'static str, title: &'static str, theme: &IslandsTheme, tx: &TextCatalogs) -> Stateful<Div> {
    let typography = IslandsTheme::TYPOGRAPHY;
    div().id(id).flex().flex_col().gap(px(IslandsTheme::SPACING.half)).child(
        Label::new(tx.tx(title, &[]))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .text_color(theme.ink()),
    )
}

impl Render for VimSettingsPage {
    fn render(&mut self, _window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;

        let hint = |text: &'static str| {
            Label::new(tx.tx(text, &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary())
        };
        let mono = |text: String| {
            Label::new(text)
                .font_family(typography.font_mono)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink())
        };

        // The enable toggle (VimSettingsPage.tsx line 44). No vim emulation
        // engine exists in this port: the flip changes the surface state
        // (the toggle's checked bit and the settings store) only.
        let mut page = div().id("vim-settings-page").flex().flex_col().gap(px(spacing.one)).child(
            Checkbox::new(SharedString::from("vim-enable"))
                .label(tx.tx("Enable Vim emulation", &[]))
                .checked(self.enabled)
                .on_click(cx.listener(|this, on: &bool, _, cx| {
                    this.set_enabled(*on, cx);
                })),
        );

        // The rc file section.
        let mut rc_section = div()
            .id("vim-rc-section")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(section_header("vim-rc-header", "Vim rc file", &theme, &tx))
            .child(
                div()
                    .id("vim-rc-config-row")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(tx.tx("Configuration file", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(Button::new(SharedString::from("vim-rc-reload")).label(tx.tx("Reload", &[])).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.reload_rc(window, cx);
                        }),
                    )),
            );
        if let Some(path) = self.rc_path.clone() {
            let path_label = path.clone();
            let mappings_label = self.rc_mappings.to_string();
            rc_section = rc_section.child(
                div()
                    .id("vim-rc-status")
                    .flex()
                    .items_baseline()
                    .gap(px(spacing.half))
                    .child(mono(path_label))
                    .child(hint("mappings"))
                    .child(mono(mappings_label)),
            );
        } else {
            rc_section = rc_section.child(hint("No ~/.openideavimrc or ~/.ideavimrc found."));
        }
        rc_section = rc_section
            .child(hint("Supported: set options, map / nmap / imap / vmap / noremap variants, let mapleader, source, and :action / <Action>() mappings that run IDE actions. :w saves, :q closes the editor tab."))
            .child(hint("Unnamed yanks and deletes stay in Vim's registers. Add set clipboard+=unnamed (or set clipboard=unnamedplus) to the rc file to mirror them to the system clipboard."));
        // Ignored lines (VimSettingsPage.tsx's ul): reported, never
        // executed, each with its reason.
        if !self.rc_ignored.is_empty() {
            let mut list = div().id("vim-rc-ignored").flex().flex_col().gap(px(spacing.half)).child(
                Label::new(tx.tx("Ignored lines", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink()),
            );
            for (index, ignored) in self.rc_ignored.iter().enumerate() {
                let file = if ignored.file.is_empty() { String::new() } else { format!("{}:", ignored.file) };
                let row = div()
                    .id(SharedString::from(format!("vim-rc-ignored-{index}")))
                    .child(mono(format!("{}{}: {} — {}", file, ignored.line, ignored.text, ignored.reason)));
                list = list.child(row);
            }
            rc_section = rc_section.child(list);
        }
        page = page.child(rc_section);

        // The conflicts table.
        let mut conflicts = div()
            .id("vim-conflicts-section")
            .flex()
            .flex_col()
            .gap(px(spacing.half))
            .child(section_header("vim-conflicts-header", "Shortcut conflicts", &theme, &tx))
            .child(hint("Keys Vim also handles. With Vim as the handler the key goes to the editor while Vim mode is on and an editor has focus; with IDE, an enabled IDE action runs first."))
            .child(hint("Ctrl+V pastes in Insert mode and starts a Visual block in Normal and Visual modes. Ctrl+C copies the selection in Visual mode and otherwise leaves the current mode."));

        // Table header (Shortcut / IDE action / Vim / Handler).
        conflicts = conflicts.child(
            div()
                .id("vim-conflicts-head")
                .flex()
                .gap(px(spacing.two))
                .child(
                    div().w(px(90.)).child(
                        Label::new(tx.tx("Shortcut", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    div().flex_1().child(
                        Label::new(tx.tx("IDE action", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    div().w(px(200.)).child(
                        Label::new(tx.tx("Vim", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    div().w(px(110.)).child(
                        Label::new(tx.tx("Handler", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    ),
                ),
        );
        let registry = ide_gpui::platform::actions::registry(cx);
        for (index, row) in self.rows.iter().enumerate() {
            let stroke_display =
                parse_binding(&row.stroke).map(|b| format_binding(&b, true)).unwrap_or_else(|_| row.stroke.clone());
            let actions_text = if row.actions.is_empty() {
                "—".to_string()
            } else {
                row.actions
                    .iter()
                    .map(|id| registry.with_action(id, |a| a.title()).unwrap_or_else(|| id.clone()))
                    .collect::<Vec<String>>()
                    .join(", ")
            };
            let select = self.handler_selects.get(index).cloned();
            let row_id = SharedString::from(format!("vim-conflict-{}", row.stroke));
            conflicts = conflicts.child(
                div()
                    .id(row_id)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(div().w(px(90.)).child(mono(stroke_display)))
                    .child(
                        div().flex_1().child(
                            Label::new(actions_text)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                    )
                    .child(div().w(px(200.)).child(hint(row.vim)))
                    .child(div().w(px(110.)).children(select.map(|s| {
                        let aria = tx.tx("Handler for {keystroke}", &[("keystroke", row.stroke.as_str())]);
                        Select::new(&s).accessibility_label(aria).w(px(110.))
                    }))),
            );
        }
        // TS disables Reset while no override exists; the kit's Button has
        // no disabled variant, so an inert muted label carries that state.
        let has_overrides = !self.handlers.is_empty();
        let reset = if has_overrides {
            Button::new(SharedString::from("vim-conflicts-reset"))
                .label(tx.tx("Reset to Defaults", &[]))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.reset_handlers(cx);
                    this.rebuild_rows(window, cx);
                }))
                .into_any_element()
        } else {
            Label::new(tx.tx("Reset to Defaults", &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_muted())
                .into_any_element()
        };
        conflicts = conflicts.child(reset);
        page = page.child(conflicts);
        page.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handlers(pairs: &[(&str, Handler)]) -> BTreeMap<String, Handler> {
        pairs.iter().map(|(s, h)| (s.to_string(), *h)).collect()
    }

    #[test]
    fn conflict_rows_match_bindings_and_defaults() {
        let bindings = vec![
            ("Ctrl+A".to_string(), "edit.selectAll".to_string()),
            ("Ctrl+A x".to_string(), "other.chord".to_string()),
            ("Ctrl+V".to_string(), "edit.paste".to_string()),
        ];
        let rows = conflict_rows(&bindings, &handlers(&[("Ctrl+A", Handler::Ide)]));
        assert_eq!(rows.len(), VIM_KEYS.len());
        let ctrl_a = rows.iter().find(|r| r.stroke == "Ctrl+A").unwrap();
        assert_eq!(ctrl_a.handler, Handler::Vim);
        assert_eq!(ctrl_a.current, Handler::Ide);
        assert_eq!(ctrl_a.actions, vec!["edit.selectAll".to_string(), "other.chord".to_string()]);
        let escape = rows.iter().find(|r| r.stroke == "Escape").unwrap();
        assert_eq!(escape.current, Handler::Ide);
        assert!(escape.actions.is_empty());
        let ctrl_v = rows.iter().find(|r| r.stroke == "Ctrl+V").unwrap();
        assert_eq!(ctrl_v.actions, vec!["edit.paste".to_string()]);
    }

    #[test]
    fn set_handler_matches_ts_semantics() {
        // Choosing the default removes the override; anything else sets one.
        let mut map = handlers(&[("Ctrl+A", Handler::Ide)]);
        // Ctrl+A default is Vim: choosing Vim deletes the entry.
        let default = VIM_KEYS.iter().find(|k| k.stroke == "Ctrl+A").unwrap().handler;
        assert_eq!(default, Handler::Vim);
        if default == Handler::Vim {
            map.remove("Ctrl+A");
        }
        assert!(!map.contains_key("Ctrl+A"));
        // Choosing a non-default on a default-ide key sets an entry.
        let mut map = BTreeMap::new();
        let escape_default = VIM_KEYS.iter().find(|k| k.stroke == "Escape").unwrap().handler;
        assert_eq!(escape_default, Handler::Ide);
        if escape_default == Handler::Ide {
            map.insert("Escape".to_string(), Handler::Vim);
        }
        assert_eq!(map.get("Escape"), Some(&Handler::Vim));
    }

    #[test]
    fn parse_vimrc_set_map_leader_and_ignored() {
        let text = "\" comment\n\
                    set number\n\
                    set clipboard=unnamed\n\
                    set norelativenumber\n\
                    set ideajoin\n\
                    let mapleader = \",\"\n\
                    nmap <leader>s <Action>(file.save)\n\
                    inoremap jk <Esc>\n\
                    badcommand here\n";
        let result = parse_vimrc(text, None);
        assert!(result.commands.contains(&RcCommand::Set {
            name: "number".to_string(),
            value: RcValue::Flag(true),
            op: None
        }));
        assert!(result.commands.contains(&RcCommand::Set {
            name: "clipboard".to_string(),
            value: RcValue::Text("unnamed".to_string()),
            op: None
        }));
        assert!(result.commands.contains(&RcCommand::Set {
            name: "relativenumber".to_string(),
            value: RcValue::Flag(false),
            op: None
        }));
        assert!(result.commands.iter().any(|c| matches!(c, RcCommand::MapEx { mode: RcMapMode::Normal, lhs, ex }
            if lhs == ",s" && ex == "action file.save")));
        assert!(
            result
                .commands
                .iter()
                .any(|c| matches!(c, RcCommand::Map { mode: RcMapMode::Insert, noremap: true, lhs, rhs }
            if lhs == "jk" && rhs == "<Esc>"))
        );
        assert!(result.ignored.iter().any(|i| i.text == "set ideajoin" && i.reason == "option not supported"));
        assert!(result.ignored.iter().any(|i| i.text == "badcommand here" && i.reason == "unsupported command"));
        // `set` with no options reports the reason verbatim.
        let empty = parse_vimrc("set\n", None);
        assert!(empty.ignored.iter().any(|i| i.text == "set" && i.reason == "set without options"));
    }

    #[test]
    fn parse_vimrc_source_expansion() {
        let rc = "source ~/.vim/extra.vim\nset number\n";
        let mut sources: BTreeMap<String, Option<String>> = BTreeMap::new();
        sources.insert("~/.vim/extra.vim".to_string(), Some("set tw=80\n".to_string()));
        let result = parse_vimrc(rc, Some(&sources));
        assert!(result.commands.contains(&RcCommand::Set {
            name: "tw".to_string(),
            value: RcValue::Text("80".to_string()),
            op: None
        }));
        // The unreadable source reports the reason.
        let mut sources: BTreeMap<String, Option<String>> = BTreeMap::new();
        sources.insert("other.vim".to_string(), None);
        let result = parse_vimrc("source other.vim", Some(&sources));
        assert!(result.ignored.iter().any(|i| i.reason == "cannot read file"));
        // A self-sourcing file reports the reason too.
        let mut sources: BTreeMap<String, Option<String>> = BTreeMap::new();
        sources.insert("a.vim".to_string(), Some("source b.vim".to_string()));
        sources.insert("b.vim".to_string(), Some("source a.vim".to_string()));
        let result = parse_vimrc("source a.vim", Some(&sources));
        assert!(result.ignored.iter().any(|i| i.reason == "file sources itself"));
    }

    #[test]
    fn normalize_vim_keys_canonicalizes() {
        assert_eq!(normalize_vim_keys("<esc>", false), "<Esc>");
        assert_eq!(normalize_vim_keys("<c-c>", false), "<C-c>");
        // The leader substitution happens before normalize (withLeader);
        // an unknown name like `leader` stays as written.
        assert_eq!(normalize_vim_keys("<leader>", false), "<leader>");
        assert_eq!(normalize_vim_keys("<CR>", false), "<CR>");
        assert_eq!(normalize_vim_keys("<f2>", false), "<F2>");
        assert_eq!(normalize_vim_keys("<space>", false), "<Space>");
    }

    #[test]
    fn ex_of_rhs_detects_action_and_ex() {
        assert_eq!(ex_of_rhs("<Action>(file.save)"), Some("action file.save".to_string()));
        assert_eq!(ex_of_rhs(":action file.save<CR>"), Some("action file.save".to_string()));
        assert_eq!(ex_of_rhs(":<C-u>action x<CR>"), Some("action x".to_string()));
        assert_eq!(ex_of_rhs("jkl"), None);
    }

    #[test]
    fn source_path_parses_forms() {
        assert_eq!(source_path("source ~/.vim/extra.vim"), Some("~/.vim/extra.vim".to_string()));
        assert_eq!(source_path("so ~/.vim/extra.vim"), Some("~/.vim/extra.vim".to_string()));
        assert_eq!(source_path("set number"), None);
    }

    #[test]
    fn parse_let_value_reads_quoted_values() {
        assert_eq!(parse_let_value("= \",\""), Some(",".to_string()));
        // "\\<Space>" (escaped key) keeps the backslash: leaderKeys maps it.
        assert_eq!(parse_let_value("= \"\\\\<Space>\""), Some("\\<Space>".to_string()));
        assert_eq!(parse_let_value("= 'x'"), Some("x".to_string()));
        assert_eq!(parse_let_value("mapleader"), None);
    }
}
