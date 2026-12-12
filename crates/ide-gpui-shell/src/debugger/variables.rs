//! Debug variables: the scopes/frames tree the Debug tool window paints,
//! plus the evaluate and step fetches that drive it. React reference:
//! src/features/debugger/ui/VariablesView.tsx (`VarRoot`/`VarNode`:36-80),
//! src/features/debugger/frames.ts (`FrameItem`/`groupFrames`:40) and
//! src/features/debugger/values.ts (`classifyValue`:16, `sortVariables`:67,
//! `shownValue`:81, `inlineValue`:51).
//!
//! Model-first like breakpoints.rs: the pure half (row shape, frame
//! grouping, value classification, variable sorting) is built and
//! unit-tested here; the host fetches follow the editor provider idioms
//! (hover.rs / completion.rs: `Arc<Host>` + a tokio `Handle`, the op on the
//! host runtime never on the GPUI executor thread). The tree's paint and
//! the Debug tool window registration are rhino-applied (report C7 specs).
//!
//! Session ownership: every fetch needs the live session's id and the
//! current frame/thread. C6 owns that state (debugger/session.rs); this
//! module takes it as plain parameters and names the C6 assumption in the
//! doc comment of [`VariablesFetcher`] — rhino arbitrates the
//! exact accessor once C6 lands.
//!
//! Frames/variables come 0-based line from DAP; `FrameRow` carries the
//! 1-based number the tree shows (frames.ts `frameLabel`:49).

use ide_core::{DebugSessionId, IdeResult};
use ide_dap::{Scope, StackFrame, StepKind, Variable};
use ide_host::Host;
use ide_host::ops::debug::{
    debug_evaluate_in, debug_resolve_variable, debug_scopes, debug_set_variable, debug_stack_trace, debug_step,
    debug_variables,
};
use std::sync::Arc;
use tokio::runtime::Handle;

/// Reference cap: valueText.ts `inlineValue` default max 60 characters.
pub const INLINE_MAX: usize = 60;

/// How a value string reads in the tree: the colour class the reference
/// paints (values.ts `ValueKind`:4) plus the plain/keyword split the pane
/// needs for token lookup. The pane maps the kind to a text token, never a
/// literal colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    Number,
    String,
    Keyword,
    Object,
    Plain,
}

/// The keyword set values.ts `KEYWORDS`:8 keeps (null-ish literals across
/// the languages DAP serves).
const KEYWORDS: &[&str] = &[
    "null",
    "nil",
    "None",
    "undefined",
    "true",
    "false",
    "True",
    "False",
    "NaN",
    "Infinity",
    "-Infinity",
    "nullptr",
    "<nil>",
];

/// Values.ts `classifyValue`:16 — numbers, quoted strings, keywords and
/// `{…}`/`[…]`-shaped objects get their class, type names refine strings.
/// The regex-free port keeps each test one comparison, no lookbehind needed.
pub fn classify_value(value: &str, type_name: Option<&str>) -> ValueKind {
    let v = value.trim();
    if v.is_empty() {
        return ValueKind::Plain;
    }
    if KEYWORDS.contains(&v) {
        return ValueKind::Keyword;
    }
    if is_quoted_string(v) {
        return ValueKind::String;
    }
    if is_number(v) {
        return ValueKind::Number;
    }
    if v.starts_with(['{', '[', '(']) || v.starts_with('<') && v.ends_with('>') || is_object_header(v) {
        return ValueKind::Object;
    }
    if let Some(t) = type_name {
        let t = t.to_ascii_lowercase();
        if t.contains("str") || t.contains("string") || t.contains("char") {
            return ValueKind::String;
        }
    }
    ValueKind::Plain
}

/// `^(['"\`]).*\1$` or a raw/byte-string prefix before a quote ending in a
/// quote (values.ts:25-26).
fn is_quoted_string(v: &str) -> bool {
    let ends_quote = v.ends_with('"') || v.ends_with('\'');
    let Some(first) = v.chars().next() else { return false };
    if (first == '"' || first == '\'') && ends_quote && v.len() >= 2 {
        return true;
    }
    let after_prefix = match first {
        'b' | 'r' | 'u' => &v[1..],
        _ => return false,
    };
    let rest = after_prefix.trim_start_matches(['b', 'r', 'u']);
    (rest.starts_with('"') || rest.starts_with('\'')) && ends_quote
}

/// Values.ts `NUMBER`:14 — optional sign, hex/binary/octal, decimal with
/// optional exponent and a trailing type suffix (Rust `1u32`).
fn is_number(v: &str) -> bool {
    let s = v.strip_prefix(['-', '+']).unwrap_or(v);
    if s.is_empty() {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        return !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit() || c == '_');
    }
    if let Some(bin) = lower.strip_prefix("0b") {
        return !bin.is_empty() && bin.chars().all(|c| c == '0' || c == '1' || c == '_');
    }
    if let Some(oct) = lower.strip_prefix("0o") {
        return !oct.is_empty() && oct.chars().all(|c| ('0'..='7').contains(&c) || c == '_');
    }
    let mut end = 0;
    let bytes = s.as_bytes();
    let mut seen_digit = false;
    let mut seen_dot = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'0'..=b'9' => {
                seen_digit = true;
                end = i + 1;
            }
            b'.' if !seen_dot => {
                seen_dot = true;
                end = i + 1;
            }
            b'_' => {}
            b'e' if seen_digit => {
                // exponent with optional sign, then digits
                let tail = &s[i + 1..];
                let tail = tail.strip_prefix(['-', '+']).unwrap_or(tail);
                let tail_digits = tail.trim_end_matches(|c: char| c.is_ascii_alphabetic());
                return !tail_digits.is_empty() && tail_digits.chars().all(|c| c.is_ascii_digit() || c == '_');
            }
            _ => break,
        }
    }
    if !seen_digit {
        return false;
    }
    let suffix = &s[end..];
    // TS NUMBER's trailing `(?:[a-z]\w*)?` type suffix: a letter, then
    // word chars (letters, digits, underscore).
    suffix.is_empty()
        || suffix.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && suffix.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Values.ts:28's second object branch: `name {…}` / `Type::new(…)` shapes.
fn is_object_header(v: &str) -> bool {
    let Some(open) = v.find(['{', '(', '@']) else { return false };
    let head = &v[..open];
    !head.is_empty()
        && head.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | ':' | '<' | '>' | ' '))
        && head.ends_with(|c: char| c.is_whitespace() || c == ':' || c == '<')
}

/// Values.ts `oneLine`:44 — a multi-line rendering joined with spaces.
pub fn one_line(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut pending_ws = false;
    for c in value.chars() {
        if c == '\n' || c == '\r' || (c.is_whitespace() && c != ' ') {
            pending_ws = true;
        } else {
            if pending_ws && !out.is_empty() {
                out.push(' ');
            }
            pending_ws = false;
            out.push(c);
        }
    }
    out
}

/// Values.ts `inlineValue`:51 — single-line, length-limited for the tree
/// column; the ellipsis is the reference's own.
pub fn inline_value(value: &str, max: usize) -> String {
    let flat = one_line(value);
    if flat.chars().count() <= max {
        flat
    } else {
        let cut: String = flat.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}\u{2026}")
    }
}

/// Values.ts `sortVariables`:67 — children by name, numbers inside names
/// compared numerically (`item2` before `item10`); array/list elements
/// (all-index names) keep their index order.
pub fn sort_variables(mut vars: Vec<Variable>) -> Vec<Variable> {
    if vars.iter().all(is_index_name) {
        return vars;
    }
    vars.sort_by(|a, b| nat_cmp(&a.name, &b.name));
    vars
}

fn is_index_name(v: &Variable) -> bool {
    let s = v.name.as_str();
    let inner = s.strip_prefix('[').unwrap_or(s);
    let inner = inner.strip_suffix(']').unwrap_or(inner);
    !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit())
}

/// localeCompare with numeric:true: digits inside a name compare as
/// numbers, case-insensitive, base letters only.
fn nat_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.char_indices().peekable();
    let mut bi = b.char_indices().peekable();
    loop {
        match (ai.peek(), bi.peek()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some((ia, ca)), Some((ib, cb))) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let na = number_at(a, *ia);
                    let nb = number_at(b, *ib);
                    if na != nb {
                        return na.cmp(&nb);
                    }
                    // skip both runs
                    while ai.peek().is_some_and(|(_, c)| c.is_ascii_digit()) {
                        ai.next();
                    }
                    while bi.peek().is_some_and(|(_, c)| c.is_ascii_digit()) {
                        bi.next();
                    }
                } else {
                    let (la, lb) = (ca.to_ascii_lowercase(), cb.to_ascii_lowercase());
                    match la.cmp(&lb) {
                        std::cmp::Ordering::Equal => {
                            ai.next();
                            bi.next();
                        }
                        other => return other,
                    }
                }
            }
        }
    }
}

fn number_at(s: &str, start: usize) -> u64 {
    let mut n: u64 = 0;
    for c in s[start..].chars() {
        if let Some(d) = c.to_digit(10) {
            n = n.saturating_mul(10).saturating_add(d as u64);
        } else {
            break;
        }
    }
    n
}

/// How a variable's value reads in a row, values.ts `shownValue`:81 — the
/// braced `{type}` label before the value, JVM map entries as
/// `key -> value`, strings without their type label.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShownValue {
    /// `{Type}` / `{HashMap@10}` — None shows the value bare.
    pub label: Option<String>,
    /// The value text itself, already inline.
    pub text: String,
    /// A map entry: the row shows `key -> value` alone.
    pub entry: bool,
}

/// Values.ts `shownValue`:81. The JVM-object split (`HashMap@10 size=1`)
/// applies when the type matches the value's own header.
pub fn shown_value(value: &str, type_name: Option<&str>) -> ShownValue {
    let plain = || ShownValue {
        label: type_name.map(|t| format!("{{{t}}}")),
        text: inline_value(value, INLINE_MAX),
        entry: false,
    };
    let Some(t) = type_name else { return plain() };
    if t == "String" && is_quoted_string(value.trim()) {
        return ShownValue { label: None, text: inline_value(value, INLINE_MAX), entry: false };
    }
    plain()
}

/// One node of the variables tree the tool window paints. The row shape is
/// the pure half of VariablesView.tsx `VarNode`:36-80: name, value (inline
/// already, `inlineValue`'s cap), the class the value paints with, and the
/// reference for lazy children (`variables_reference > 0`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariableRow {
    /// Stable within one fetch (scope + parent path).
    pub key: String,
    pub name: String,
    pub value: String,
    /// The colour class of `value`.
    pub kind: ValueKind,
    /// DAP `variablesReference`; > 0 means expandable.
    pub reference: i64,
    /// `variablesReference` of the parent container, for Set Value.
    pub container: i64,
    /// DAP `evaluateName`, the expression Set Value falls back to
    /// (`setExpression`) when the adapter has no container-based set.
    pub evaluate_name: Option<String>,
    /// The value's DAP type; the pane maps it into shownValue's label.
    pub type_name: Option<String>,
    pub lazy: bool,
}

impl VariableRow {
    /// VariablesView.tsx `fromVariable`:69 with `inlineValue` applied and
    /// `shownValue`'s label folded into the text (`{Type} value` reads as one
    /// column in the port's tree).
    pub fn from_variable(key: &str, v: &Variable, container: i64) -> Self {
        let shown = shown_value(&v.value, v.type_name.as_deref());
        let text = match shown.label {
            Some(label) => format!("{label} {}", shown.text),
            None => shown.text,
        };
        let kind = classify_value(&v.value, v.type_name.as_deref());
        Self {
            key: key.to_string(),
            name: v.name.clone(),
            value: text,
            kind,
            reference: v.variables_reference,
            container,
            evaluate_name: v.evaluate_name.clone(),
            type_name: v.type_name.clone(),
            lazy: v.lazy,
        }
    }

    /// VariablesView.tsx `editable`:328 — Set Value needs a container to
    /// set into or an evaluate name to set the expression on. Message and
    /// scope rows never qualify.
    pub fn editable(&self) -> bool {
        self.container > 0 || self.evaluate_name.is_some()
    }

    /// A Set Value typed back verbatim changes nothing
    /// (VariablesView.tsx `commitEdit`:331-339 keeps the row).
    pub fn value_unchanged(&self, typed: &str) -> bool {
        typed == self.value
    }
}

/// One scope root of the tree: VariablesView.tsx `VarRoot` kind "scope"
/// (:39) — a name and the reference its children fetch under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeRow {
    pub name: String,
    pub expensive: bool,
    pub reference: i64,
}

impl ScopeRow {
    pub fn from_scope(s: &Scope) -> Self {
        Self { name: s.name.clone(), expensive: s.expensive, reference: s.variables_reference }
    }
}

/// One frame row, frames.ts `FrameItem`:14 plus the label the tree shows.
/// Library frames carry the flag; grouping into hidden runs is
/// [`group_frames`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameRow {
    /// 1-based, the number `frameLabel` shows (frames.ts:49).
    pub display_line: u64,
    pub label: String,
    pub name: String,
    /// 0-based DAP line.
    pub line: u32,
    pub path: Option<String>,
    pub id: i64,
    pub library: bool,
}

impl FrameRow {
    pub fn from_frame(f: &StackFrame, library: bool) -> Self {
        let display_line = (f.line as u64).saturating_add(1);
        let label = if f.path.is_some() { format!("{}:{display_line}", f.name) } else { f.name.clone() };
        Self {
            display_line,
            label,
            name: f.name.clone(),
            line: f.line,
            path: f.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            id: f.id,
            library,
        }
    }
}

/// A frame-list presentation item: a shown frame, or a hidden run of
/// library frames collapsed into one row (frames.ts `FrameItem`:14).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameItem {
    Frame(FrameRow),
    Hidden { count: usize },
}

/// Frames.ts `isLibraryFrame`:6 — subtle/deemphasize hints, no path, or a
/// path inside a dependency root (node_modules, site-packages, the cargo
/// registry, maven, gradle, system dirs).
pub fn is_library_frame(frame: &StackFrame, root: Option<&str>) -> bool {
    if matches!(frame.presentation_hint.as_deref(), Some("subtle" | "deemphasize")) {
        return true;
    }
    let Some(path) = frame.path.as_ref() else { return true };
    let path = path.to_string_lossy();
    for marker in [
        "/node_modules/",
        "/site-packages/",
        "/dist-packages/",
        "/.cargo/registry/",
        "/.rustup/",
        "/.m2/repository/",
        "/.gradle/caches/",
        "/go/pkg/mod/",
    ] {
        if path.contains(marker) {
            return true;
        }
    }
    if path.starts_with("/usr/") || path.starts_with("/opt/") || path.starts_with("/Library/") {
        return true;
    }
    // rustc/ hex dir: a rust std frame
    if let Some(i) = path.find("/rustc/") {
        let tail = &path[i + 7..];
        if tail.chars().take_while(|c| c.is_ascii_hexdigit()).count() >= 8 {
            return true;
        }
    }
    if path.starts_with("<node_internals>") {
        return true;
    }
    if let Some(r) = root
        && !path.starts_with(r)
        && !path.starts_with(&format!("{r}/"))
    {
        return true;
    }
    false
}

/// Frames.ts `groupFrames`:40 — runs of library frames collapse into one
/// `Hidden` row; the first frame and the selected one always show.
pub fn group_frames(
    frames: &[StackFrame],
    root: Option<&str>,
    selected: Option<i64>,
    show_all: bool,
) -> Vec<FrameItem> {
    let mut out: Vec<FrameItem> = Vec::new();
    let mut run: Vec<StackFrame> = Vec::new();
    let flush = |out: &mut Vec<FrameItem>, run: &mut Vec<StackFrame>| {
        match run.len() {
            0 => {}
            1 => out.push(FrameItem::Frame(FrameRow::from_frame(&run[0], true))),
            n => out.push(FrameItem::Hidden { count: n }),
        }
        run.clear();
    };
    for (i, f) in frames.iter().enumerate() {
        let library = is_library_frame(f, root);
        let pinned = i == 0 || Some(f.id) == selected;
        if !library || show_all || pinned {
            flush(&mut out, &mut run);
            out.push(FrameItem::Frame(FrameRow::from_frame(f, library)));
        } else {
            run.push(f.clone());
        }
    }
    flush(&mut out, &mut run);
    out
}

/// The pane's result/error console lines for a REPL evaluate
/// (DebugConsole.tsx `submit`:341-367): the value as one line, the
/// error's message as one line. Values keep their multi-line shape in
/// the dialog surfaces; the console flattens them (`oneLine`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalLine {
    pub text: String,
    pub error: bool,
}

/// `evaluate_line`: a successful evaluation renders the value; a failed
/// one renders the error the host returned. DebugConsole.tsx:360-364.
pub fn eval_line(result: &IdeResult<Variable>) -> EvalLine {
    match result {
        Ok(v) => EvalLine { text: v.value.clone(), error: false },
        Err(e) => EvalLine { text: e.message.clone(), error: true },
    }
}

/// A scoped variable row for the pane's tree (`VarRoot` kind "var",
/// VariablesView.tsx:37-38): the first non-expensive scope is the
/// locals' container (`frameLocals`, DebugToolWindow.tsx:775).
pub fn scope_container(scopes: &[ScopeRow]) -> i64 {
    scopes.iter().find(|s| !s.expensive).map(|s| s.reference).unwrap_or(0)
}

/// The fetch-side half. Pure data plus the host fetches, the
/// hover.rs/completion.rs provider idiom: the ops run on the host runtime
/// through a `Handle`, never on the GPUI executor thread (the editor
/// mod.rs request_save note; completion.rs:92-98).
///
/// C6 assumption: the caller supplies the live session id and the current
/// frame/thread ids; a `session.paused_current_frame()`-shaped accessor on
/// C6's session state is what the tool-window drain will read — rhino
/// arbitrates the exact name once session.rs lands.
pub struct VariablesFetcher {
    host: Arc<Host>,
    runtime: Handle,
    session: DebugSessionId,
}

impl VariablesFetcher {
    pub fn new(host: Arc<Host>, runtime: Handle, session: DebugSessionId) -> Self {
        Self { host, runtime, session }
    }

    /// Ops :529 `debug_scopes` — the scope roots of a frame.
    pub async fn scopes(&self, frame_id: i64) -> IdeResult<Vec<ScopeRow>> {
        let host = self.host.clone();
        let session = self.session;
        self.runtime
            .spawn(async move {
                debug_scopes(&host, session, frame_id)
                    .await
                    .map(|scopes| scopes.iter().map(ScopeRow::from_scope).collect())
            })
            .await
            .map_err(never)?
    }

    /// Ops :534 `debug_variables` — one reference's children, sorted the way
    /// the reference sorts them (values.ts `sortVariables`:67).
    pub async fn variables(&self, reference: i64) -> IdeResult<Vec<VariableRow>> {
        let host = self.host.clone();
        let session = self.session;
        self.runtime
            .spawn(async move {
                debug_variables(&host, session, reference).await.map(|vars| {
                    sort_variables(vars)
                        .into_iter()
                        .enumerate()
                        .map(|(i, v)| VariableRow::from_variable(&format!("{reference}:{i}"), &v, reference))
                        .collect()
                })
            })
            .await
            .map_err(never)?
    }

    /// Ops :544 route via `debug_evaluate_in` (ops/debug.rs, the `repl`
    /// context overload) with `frame_id`; the console and watches share it.
    pub async fn evaluate(&self, frame_id: Option<i64>, expression: &str, context: &str) -> IdeResult<Variable> {
        let host = self.host.clone();
        let session = self.session;
        let expression = expression.to_string();
        let context = context.to_string();
        self.runtime
            .spawn(async move { debug_evaluate_in(&host, session, frame_id, expression, Some(context)).await })
            .await
            .map_err(never)?
    }

    /// Ops :724 `debug_set_variable` — Set Value (F2 in the tree,
    /// state.ts `setVariableValue`:1612): set in `container`, or as the
    /// expression `evaluate_name` names when the adapter prefers it. The
    /// fresh Variable comes back for the row's repaint.
    pub async fn set_value(
        &self,
        container: i64,
        name: &str,
        evaluate_name: Option<&str>,
        frame_id: Option<i64>,
        value: &str,
    ) -> IdeResult<Variable> {
        let host = self.host.clone();
        let session = self.session;
        let name = name.to_string();
        let evaluate_name = evaluate_name.map(str::to_string);
        let value = value.to_string();
        self.runtime
            .spawn(async move {
                debug_set_variable(&host, session, container, name, evaluate_name, frame_id, value).await
            })
            .await
            .map_err(never)?
    }

    /// Ops :545 `debug_resolve_variable` — a lazy row's value (the tree's
    /// `(…)` Compute button, VariablesView.tsx `computeLazy`:190-197): the
    /// single variable the row's own reference holds. A result still
    /// flagged lazy means the adapter gave no single value; the row then
    /// opens as an ordinary one.
    pub async fn resolve_lazy(&self, variable: &Variable) -> IdeResult<Variable> {
        let host = self.host.clone();
        let session = self.session;
        let variable = variable.clone();
        self.runtime
            .spawn(async move { debug_resolve_variable(&host, session, variable).await })
            .await
            .map_err(never)?
    }

    /// Ops :578 `debug_step` — one Step Over/Into/Out request on the
    /// session's thread; the tree re-fetches on the next stopped event.
    pub async fn step(&self, thread_id: i64, kind: StepKind) -> IdeResult<()> {
        let host = self.host.clone();
        let session = self.session;
        self.runtime.spawn(async move { debug_step(&host, session, thread_id, kind).await }).await.map_err(never)?
    }

    /// Ops :521 `debug_stack_trace` — the frames the Frames list paints,
    /// grouped with library runs collapsed.
    pub async fn frames(&self, thread_id: i64, root: Option<String>) -> IdeResult<Vec<FrameItem>> {
        let host = self.host.clone();
        let session = self.session;
        self.runtime
            .spawn(async move {
                debug_stack_trace(&host, session, thread_id)
                    .await
                    .map(|frames| group_frames(&frames, root.as_deref(), None, false))
            })
            .await
            .map_err(never)?
    }
}

/// A spawned JoinHandle never yields a JoinError here in the honest cases
/// (no cancellation, no panic expected); converting keeps IdeResult.
fn never(e: tokio::task::JoinError) -> ide_core::IdeError {
    ide_core::IdeError::internal(format!("debug fetch task failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, value: &str, type_name: Option<&str>, reference: i64) -> Variable {
        Variable {
            name: name.into(),
            value: value.into(),
            type_name: type_name.map(str::to_string),
            variables_reference: reference,
            evaluate_name: None,
            lazy: false,
            memory_reference: None,
        }
    }

    fn frame(id: i64, name: &str, path: Option<&str>, line: u32, hint: Option<&str>) -> StackFrame {
        StackFrame {
            id,
            name: name.into(),
            path: path.map(|p| ide_core::IpcPath(p.into())),
            line,
            column: 0,
            presentation_hint: hint.map(str::to_string),
            instruction_pointer_reference: None,
            decompiled: false,
            source_url: None,
            missing_source: None,
            module: None,
        }
    }

    #[test]
    fn classify_value_splits_the_reference_classes() {
        assert_eq!(classify_value("42", None), ValueKind::Number);
        assert_eq!(classify_value("-1.5e3", None), ValueKind::Number);
        assert_eq!(classify_value("0x1f", None), ValueKind::Number);
        assert_eq!(classify_value("1u32", None), ValueKind::Number);
        assert_eq!(classify_value("\"hi\"", None), ValueKind::String);
        assert_eq!(classify_value("'hi'", None), ValueKind::String);
        assert_eq!(classify_value("None", None), ValueKind::Keyword);
        assert_eq!(classify_value("true", None), ValueKind::Keyword);
        assert_eq!(classify_value("{a=1}", None), ValueKind::Object);
        assert_eq!(classify_value("[1, 2]", None), ValueKind::Object);
        assert_eq!(classify_value("Point { x=1 }", None), ValueKind::Object);
        assert_eq!(classify_value("some_word", None), ValueKind::Plain);
        assert_eq!(classify_value("hello", Some("String")), ValueKind::String);
        assert_eq!(classify_value("hello", Some("&str")), ValueKind::String);
        assert_eq!(classify_value("", None), ValueKind::Plain);
    }

    #[test]
    fn inline_value_flattens_and_caps() {
        assert_eq!(inline_value("a\nb", 60), "a b");
        let long = "x".repeat(80);
        let cut = inline_value(&long, 60);
        assert_eq!(cut.chars().count(), 60);
        assert!(cut.ends_with('\u{2026}'));
        assert_eq!(inline_value("short", 60), "short");
    }

    #[test]
    fn sort_variables_keeps_index_order_and_sorts_names_numerically() {
        let indexes = vec![var("[1]", "b", None, 0), var("[10]", "c", None, 0), var("[2]", "a", None, 0)];
        let sorted = sort_variables(indexes);
        let names: Vec<&str> = sorted.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, vec!["[1]", "[10]", "[2]"], "all-index keeps DAP order");

        let named = vec![var("item10", "", None, 0), var("item2", "", None, 0), var("Apple", "", None, 0)];
        let sorted = sort_variables(named);
        let names: Vec<&str> = sorted.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, vec!["Apple", "item2", "item10"], "numeric, case-insensitive");
    }

    #[test]
    fn variable_row_folds_type_label_into_the_text() {
        let v = var("s", "\"abc\"", Some("String"), 0);
        let row = VariableRow::from_variable("0:1", &v, 7);
        assert_eq!(row.value, "\"abc\"", "String shows bare, values.ts shownValue");

        let o = var("m", "HashMap@10 size=1", Some("java.util.HashMap"), 3);
        let row = VariableRow::from_variable("0:2", &o, 7);
        assert!(row.value.contains("java.util.HashMap"));
        assert_eq!(row.reference, 3);
        assert_eq!(row.container, 7);
        assert_eq!(row.evaluate_name, o.evaluate_name);
    }

    #[test]
    fn set_value_needs_a_container_or_an_evaluate_name() {
        let with_container = VariableRow::from_variable("0:1", &var("x", "1", None, 0), 5);
        assert!(with_container.editable(), "VariablesView.tsx:328 container > 0");

        let named = VariableRow { evaluate_name: Some("this.x".into()), container: 0, ..with_container.clone() };
        assert!(named.editable(), "an evaluate name carries Set Value alone");

        let bare = VariableRow::from_variable("0:1", &var("x", "1", None, 0), 0);
        assert!(!bare.editable());
        assert!(bare.value_unchanged("1"));
        assert!(!bare.value_unchanged("2"));
    }

    #[test]
    fn eval_lines_render_value_or_error() {
        let ok: IdeResult<Variable> = Ok(var("r", "42", None, 0));
        assert_eq!(eval_line(&ok).text, "42");
        assert!(!eval_line(&ok).error);

        let err = eval_line(&Err(ide_core::IdeError::internal("no stack")));
        assert!(err.error);
        assert_eq!(err.text, "no stack");
    }

    #[test]
    fn first_non_expensive_scope_holds_the_locals() {
        let scopes = vec![
            ScopeRow { name: "Registers".into(), expensive: true, reference: 2 },
            ScopeRow { name: "Locals".into(), expensive: false, reference: 1 },
        ];
        assert_eq!(scope_container(&scopes), 1);
        assert_eq!(scope_container(&[]), 0, "no scope: no container to set into");
    }

    #[test]
    fn frame_rows_show_one_based_labels() {
        let f = frame(1, "main", Some("/p/src/main.rs"), 4, None);
        let row = FrameRow::from_frame(&f, false);
        assert_eq!(row.label, "main:5");
        assert_eq!(row.line, 4);
        assert!(!row.library);
    }

    #[test]
    fn library_frames_group_into_hidden_runs() {
        let app = frame(1, "main", Some("/p/src/main.rs"), 0, None);
        let lib1 = frame(2, "alloc", Some("/x/.cargo/registry/a.rs"), 0, None);
        let lib2 = frame(3, "core", Some("/usr/lib/core.rs"), 0, None);
        let app2 = frame(4, "handler", Some("/p/src/h.rs"), 0, None);
        let items = group_frames(&[app.clone(), lib1, lib2, app2], Some("/p"), None, false);
        match items.as_slice() {
            [FrameItem::Frame(a), FrameItem::Hidden { count }, FrameItem::Frame(b)] => {
                assert!(!a.library);
                assert_eq!(*count, 2);
                assert!(!b.library);
            }
            other => panic!("unexpected grouping: {other:?}"),
        }
    }

    #[test]
    fn subtle_hint_marks_a_library_frame_even_in_the_project() {
        let f = frame(9, "synthetic", Some("/p/gen.rs"), 0, Some("subtle"));
        assert!(is_library_frame(&f, Some("/p")));
    }

    #[test]
    fn selected_frame_stays_visible_inside_a_hidden_run() {
        let app = frame(1, "main", Some("/p/main.rs"), 0, None);
        let lib = frame(2, "alloc", Some("/p/.cargo/x.rs"), 0, None);
        let items = group_frames(&[app, lib.clone()], None, Some(2), false);
        assert!(matches!(items[0], FrameItem::Frame(_)));
        assert!(matches!(items[1], FrameItem::Frame(_)), "the selected frame shows");
    }
}
