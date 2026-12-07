//! Context keys and `when` clauses, ported from `src/platform/context.ts`
//! (lines cited below). Components publish facts (`editorFocus`,
//! `toolWindow.project.active`, `debugSession.paused`…); actions and
//! keybindings are enabled by a `when` expression over those facts.
//!
//! Grammar (context.ts:6-8):
//! `expr := or ; or := and ("||" and)* ; and := unary ("&&" unary)* ;
//!  unary := "!" unary | "(" expr ")" | cmp ; cmp := key (("==" | "!=") value)?`
//!
//! An empty or whitespace-only clause is always true (`compileWhen`,
//! context.ts:70-71).

use std::collections::HashMap;
use std::fmt;

/// The value kinds of `ContextValue` in context.ts:12 (`string | number |
/// boolean | null | undefined`). A missing key is `undefined`, modelled by
/// `Option` on lookup, not by a variant.
#[derive(Clone, Debug, PartialEq)]
pub enum ContextValue {
    Bool(bool),
    Num(f64),
    Str(String),
    /// `null`: present but carrying no value. `!!null` is false
    /// (truthiness, see [`ContextValue::truthy`]).
    Null,
}

impl ContextValue {
    /// JS truthiness as `compileWhen`'s bare-key test uses it
    /// (`!!c[key]`, context.ts:125): `false`, `0`, `NaN`, `""` and
    /// `null`/missing are false, everything else true.
    pub fn truthy(&self) -> bool {
        match self {
            ContextValue::Bool(b) => *b,
            ContextValue::Num(n) => !n.is_nan() && *n != 0.0,
            ContextValue::Str(s) => !s.is_empty(),
            ContextValue::Null => false,
        }
    }
}

pub type ContextKeys = HashMap<String, ContextValue>;

/// `setContext` (context.ts:17-19), without the store-change guard: Rust
/// callers do not need the no-op-on-equal dance zustand requires.
pub fn set_context(keys: &mut ContextKeys, key: &str, value: ContextValue) {
    keys.insert(key.to_string(), value);
}

/// `getContext()[key]`: `None` is TS's `undefined` (missing key).
pub fn get_context<'a>(keys: &'a ContextKeys, key: &str) -> Option<&'a ContextValue> {
    keys.get(key)
}

/// `clearContext` (context.ts:21-26): a no-op when the key is missing.
pub fn clear_context(keys: &mut ContextKeys, key: &str) {
    keys.remove(key);
}

/// A parsed `when` clause. Built once at registration; the TS compiles the
/// source string into a predicate and caches it (context.ts:67-131).
#[derive(Clone, Debug, PartialEq)]
pub enum WhenExpr {
    /// An empty clause (`compileWhen`, context.ts:70-71).
    Always,
    Or(Box<WhenExpr>, Box<WhenExpr>),
    And(Box<WhenExpr>, Box<WhenExpr>),
    Not(Box<WhenExpr>),
    /// Bare key: JS truthiness of its value; a missing key is false
    /// (context.ts:125).
    Key(String),
    /// `key == value` / `key != value`. Comparison is JS strict equality
    /// (`c[key] === lit`, context.ts:123): a missing key (or a value of a
    /// different kind) never equals the literal; `!=` is its negation.
    Cmp {
        key: String,
        negate: bool,
        lit: ContextValue,
    },
}

impl fmt::Display for WhenExpr {
    /// Renders the clause back to source form (the keymap editor's conflict
    /// check re-parses rendered clauses, so this must round-trip through
    /// `parse_when`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WhenExpr::Always => write!(f, ""),
            WhenExpr::Or(a, b) => write!(f, "({a}) || ({b})"),
            WhenExpr::And(a, b) => write!(f, "({a}) && ({b})"),
            WhenExpr::Not(a) => write!(f, "!({a})"),
            WhenExpr::Key(k) => write!(f, "{k}"),
            WhenExpr::Cmp { key, negate, lit } => {
                let op = if *negate { "!=" } else { "==" };
                match lit {
                    ContextValue::Str(s) => write!(f, "{key} {op} '{s}'"),
                    ContextValue::Num(n) => write!(f, "{key} {op} {n}"),
                    ContextValue::Bool(b) => write!(f, "{key} {op} {b}"),
                    ContextValue::Null => write!(f, "{key} {op} null"),
                }
            }
        }
    }
}

/// A parse failure. Parse errors are developer errors: a bad clause fails at
/// registration, never at evaluation time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhenError {
    pub message: String,
    pub src: String,
}

impl fmt::Display for WhenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (when clause: {})", self.message, self.src)
    }
}

impl std::error::Error for WhenError {}

enum Tok {
    Id(String),
    Str(String),
    Op(&'static str),
}

/// `tokenize` (context.ts:34-65): ids match `[\w.\-:/]+` (ASCII `\w`),
/// strings are `'single'` or `"double"` quoted, operators are `&& || == !=`
/// and `! ( )`.
fn tokenize(src: &str) -> Result<Vec<Tok>, WhenError> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let is_id = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | ':' | '/');
    while i < chars.len() {
        let c = chars[i];
        let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
        if c.is_whitespace() {
            i += 1;
        } else if two == "&&" || two == "||" || two == "==" || two == "!=" {
            out.push(Tok::Op(match two.as_str() {
                "&&" => "&&",
                "||" => "||",
                "==" => "==",
                _ => "!=",
            }));
            i += 2;
        } else if matches!(c, '!' | '(' | ')') {
            out.push(Tok::Op(match c {
                '!' => "!",
                '(' => "(",
                _ => ")",
            }));
            i += 1;
        } else if c == '\'' || c == '"' {
            let Some(rel) = chars[i + 1..].iter().position(|&e| e == c) else {
                return Err(WhenError {
                    message: "unterminated string in when clause".to_string(),
                    src: src.to_string(),
                });
            };
            let end = i + 1 + rel;
            out.push(Tok::Str(chars[i + 1..end].iter().collect()));
            i = end + 1;
        } else if is_id(c) {
            let start = i;
            while i < chars.len() && is_id(chars[i]) {
                i += 1;
            }
            out.push(Tok::Id(chars[start..i].iter().collect()));
        } else {
            return Err(WhenError { message: format!("unexpected '{c}' in when clause"), src: src.to_string() });
        }
    }
    Ok(out)
}

/// The literal coercion of `parseUnary` (context.ts:121-122): quoted strings
/// stay strings, `true`/`false` become booleans, anything `isFinite(+raw)`
/// becomes a number, the rest stays a string.
fn literal(raw: &str) -> ContextValue {
    if raw == "true" {
        ContextValue::Bool(true)
    } else if raw == "false" {
        ContextValue::Bool(false)
    } else {
        match raw.parse::<f64>() {
            // `isFinite(+raw)`: `Infinity`/`NaN` sources stay strings.
            Ok(n) if n.is_finite() => ContextValue::Num(n),
            _ => ContextValue::Str(raw.to_string()),
        }
    }
}

struct Parser<'a> {
    toks: Vec<Tok>,
    p: usize,
    src: &'a str,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'static str> {
        match self.toks.get(self.p) {
            Some(Tok::Op(v)) => Some(v),
            _ => None,
        }
    }

    fn eat(&mut self, v: &str) -> bool {
        if self.peek() == Some(v) {
            self.p += 1;
            true
        } else {
            false
        }
    }

    fn err(&self, message: &str) -> WhenError {
        WhenError { message: format!("{message} in when clause"), src: self.src.to_string() }
    }

    /// `parseOr` (context.ts:85-93): lowest precedence, left-assoc.
    fn parse_or(&mut self) -> Result<WhenExpr, WhenError> {
        let mut left = self.parse_and()?;
        while self.eat("||") {
            let right = self.parse_and()?;
            left = WhenExpr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    /// `parseAnd` (context.ts:94-102): binds tighter than `||`, left-assoc.
    fn parse_and(&mut self) -> Result<WhenExpr, WhenError> {
        let mut left = self.parse_unary()?;
        while self.eat("&&") {
            let right = self.parse_unary()?;
            left = WhenExpr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    /// `parseUnary` (context.ts:103-126). Note the grammar's limits, kept
    /// identical to the TS: only a bare key may take `==`/`!=`, so
    /// `!(a == b)` parses as `!(a == b)` (the inner unary consumes the
    /// comparison, context.ts:116-123), but `(a == b) == c` is a
    /// trailing-token error and `! == a` fails with "expected key".
    fn parse_unary(&mut self) -> Result<WhenExpr, WhenError> {
        if self.eat("!") {
            return Ok(WhenExpr::Not(Box::new(self.parse_unary()?)));
        }
        if self.eat("(") {
            let inner = self.parse_or()?;
            if !self.eat(")") {
                return Err(self.err("missing ')'"));
            }
            return Ok(inner);
        }
        // Both id and string tokens may name a key (context.ts:114 only
        // rejects operator tokens).
        let key = match self.toks.get(self.p) {
            Some(Tok::Id(v)) | Some(Tok::Str(v)) => v.clone(),
            Some(Tok::Op(_)) => return Err(self.err("expected key")),
            None => return Err(self.err("expected key")),
        };
        self.p += 1;
        if matches!(self.peek(), Some("==") | Some("!=")) {
            let negate = self.op_at(self.p) == "!=";
            self.p += 1;
            let val = match self.toks.get(self.p) {
                Some(Tok::Id(v)) => literal(v),
                Some(Tok::Str(v)) => ContextValue::Str(v.clone()),
                Some(Tok::Op(_)) | None => return Err(self.err("expected value")),
            };
            self.p += 1;
            return Ok(WhenExpr::Cmp { key, negate, lit: val });
        }
        Ok(WhenExpr::Key(key))
    }
}

// Extracts the operator text of a token the caller already peeked as an operator.
impl Parser<'_> {
    fn op_at(&self, p: usize) -> &'static str {
        match &self.toks[p] {
            Tok::Op(v) => v,
            _ => unreachable!(),
        }
    }
}

impl Parser<'_> {
    fn parse(mut self) -> Result<WhenExpr, WhenError> {
        let expr = self.parse_or()?;
        if self.p != self.toks.len() {
            return Err(self.err("unexpected trailing tokens"));
        }
        Ok(expr)
    }
}

/// `compileWhen` (context.ts:70-131): parse a clause source once. Empty or
/// whitespace-only source yields [`WhenExpr::Always`].
pub fn parse_when(src: &str) -> Result<WhenExpr, WhenError> {
    if src.trim().is_empty() {
        return Ok(WhenExpr::Always);
    }
    Parser { toks: tokenize(src)?, p: 0, src }.parse()
}

impl WhenExpr {
    /// Evaluate against context keys. Missing keys behave as in the TS:
    /// false for a bare key, never equal to a comparison literal.
    pub fn evaluate(&self, ctx: &ContextKeys) -> bool {
        match self {
            WhenExpr::Always => true,
            WhenExpr::Or(l, r) => l.evaluate(ctx) || r.evaluate(ctx),
            WhenExpr::And(l, r) => l.evaluate(ctx) && r.evaluate(ctx),
            WhenExpr::Not(inner) => !inner.evaluate(ctx),
            WhenExpr::Key(key) => ctx.get(key).is_some_and(|v| v.truthy()),
            WhenExpr::Cmp { key, negate, lit } => (ctx.get(key) == Some(lit)) != *negate,
        }
    }
}

/// `evaluateWhen` (context.ts:133-135), for a pre-parsed expression.
/// `None` (no clause) is always true, as in the TS.
pub fn evaluate_when(expr: Option<&WhenExpr>, ctx: &ContextKeys) -> bool {
    expr.is_none_or(|e| e.evaluate(ctx))
}

/// The live context keys of a window: what `useContextKeys` (context.ts:15)
/// holds in the TS. The shell publishes facts into it (the editor sets
/// `editorTextFocus` on focus, the find strip `findBarOpen` on open); actions
/// and bindings evaluate their `when` clauses against a snapshot.
#[derive(Default)]
pub struct LiveContext {
    keys: parking_lot::RwLock<ContextKeys>,
}

impl LiveContext {
    /// `setContext` (context.ts:17-19): skipped when the value is unchanged,
    /// as the zustand guard does, so subscribers (arriving later) never see
    /// no-op churn.
    pub fn set(&self, key: &str, value: ContextValue) {
        let mut keys = self.keys.write();
        if keys.get(key) != Some(&value) {
            keys.insert(key.to_string(), value);
        }
    }

    /// `clearContext` (context.ts:21-26).
    pub fn clear(&self, key: &str) {
        self.keys.write().remove(key);
    }

    /// `getContext` (context.ts:28-30): a snapshot for `when` evaluation.
    pub fn snapshot(&self) -> ContextKeys {
        self.keys.read().clone()
    }

    /// The find-bar keys the strip publishes (FindBar.tsx:429-432 open,
    /// :649-656 focus, :440-446 results): one call per fact, so callers keep
    /// TS line provenance at their own site.
    pub fn find_bar(&self, open: bool, focus: bool, has_results: bool) {
        self.set("findBarOpen", ContextValue::Bool(open));
        self.set("findBarFocus", ContextValue::Bool(focus));
        self.set("findBarHasResults", ContextValue::Bool(has_results));
    }

    /// The editor focus gate `vcs.showDiff` and `find.inFile` carry in the TS
    /// (actions.tsx:886, actions.ts:1713) and the shell inlines today
    /// (main.rs:1728, editor/mod.rs).
    pub fn editor_text_focus(&self, focus: bool) {
        self.set("editorTextFocus", ContextValue::Bool(focus));
    }

    /// The diff view's focus gate: the diff.* navigator family's `when`
    /// clause (compare.tsx:173-334). DiffView publishes it on focus
    /// transitions, the editorTextFocus shape (editor/mod.rs:3797-3812).
    pub fn diff_editor_focus(&self, focus: bool) {
        self.set("diffEditorFocus", ContextValue::Bool(focus));
    }

    /// The project-open gate (`file.settings` and friends run on the welcome
    /// screen too, so `projectOpen` is what project-scoped actions test).
    pub fn project_open(&self, open: bool) {
        self.set("projectOpen", ContextValue::Bool(open));
    }

    /// A pane/tool-window focus gate, the shape of the inline `is_focused`
    /// checks the shell root chain uses (main.rs:1728, :1741).
    pub fn pane_focus(&self, pane: &str, focus: bool) {
        self.set(&format!("focus.{pane}"), ContextValue::Bool(focus));
    }

    /// The plain-input gate (D3/D4, keymap.ts:696-702 `isPlainTextField`):
    /// the port's text inputs publish it on focus in/out, standing in for
    /// TS's DOM check — `true` means a plain input owns focus, so printable
    /// keystrokes route to it and `when` clauses see the editor off.
    pub fn plain_input_focus(&self, focus: bool) {
        self.set("plainInputFocus", ContextValue::Bool(focus));
    }

    /// The popup-layer count gate (ui/popupState.ts:20 `popupOpen`).
    pub fn popup_open(&self, open: bool) {
        self.set("popupOpen", ContextValue::Bool(open));
    }

    /// The per-key focus adjustment of `whenContextForKey` (keymap.ts:706-712,
    /// D4): with focus in a plain input (or a popup up while focus is outside
    /// the editor), a key belongs to the focused control, so `when` clauses
    /// evaluate as if the editor did not have focus; `keyWhen` still sees the
    /// raw context (keymap.ts:716). Returns the adjusted snapshot when the
    /// overlay applies, else the context unchanged (the TS `closest
    /// ".cm-editor"` early return: focus in the editor keeps the facts).
    pub fn when_context_for_key(&self, editor_text_focus: bool) -> ContextKeys {
        let ctx = self.snapshot();
        let plain = get_context(&ctx, "plainInputFocus").is_some_and(|v| v.truthy());
        let popup = get_context(&ctx, "popupOpen").is_some_and(|v| v.truthy());
        if editor_text_focus || (!plain && !popup) {
            return ctx;
        }
        let mut adjusted = ctx.clone();
        set_context(&mut adjusted, "editorTextFocus", ContextValue::Bool(false));
        set_context(&mut adjusted, "diffEditorFocus", ContextValue::Bool(false));
        set_context(&mut adjusted, "suspendEditorKeys", ContextValue::Bool(true));
        adjusted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(src: &str, ctx: &[(&str, ContextValue)]) -> bool {
        parse_when(src).unwrap().evaluate(&ctx_from(ctx))
    }

    fn ctx_from(pairs: &[(&str, ContextValue)]) -> ContextKeys {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn t() -> ContextValue {
        ContextValue::Bool(true)
    }
    fn f() -> ContextValue {
        ContextValue::Bool(false)
    }

    #[test]
    fn empty_clause_is_always_true() {
        assert_eq!(parse_when("").unwrap(), WhenExpr::Always);
        assert_eq!(parse_when("   ").unwrap(), WhenExpr::Always);
        assert!(evaluate_when(None, &ContextKeys::new()));
        assert!(parse_when("").unwrap().evaluate(&ContextKeys::new()));
    }

    #[test]
    fn bare_key_truthiness() {
        assert!(eval("editorFocus", &[("editorFocus", t())]));
        assert!(!eval("editorFocus", &[("editorFocus", f())]));
        assert!(!eval("editorFocus", &[]));
        assert!(!eval("editorFocus", &[("editorFocus", ContextValue::Num(0.0))]));
        assert!(!eval("editorFocus", &[("editorFocus", ContextValue::Str(String::new()))]));
        assert!(eval("editorFocus", &[("editorFocus", ContextValue::Num(0.5))]));
        assert!(eval("editorFocus", &[("editorFocus", ContextValue::Str("x".into()))]));
        assert!(!eval("editorFocus", &[("editorFocus", ContextValue::Null)]));
    }

    #[test]
    fn not_operator() {
        assert!(eval("!editorFocus", &[("editorFocus", f())]));
        assert!(!eval("!editorFocus", &[("editorFocus", t())]));
        assert!(eval("!editorFocus", &[]));
        assert!(eval("!!editorFocus", &[("editorFocus", t())]));
    }

    #[test]
    fn comparisons_with_booleans() {
        assert!(eval("a == true", &[("a", t())]));
        assert!(!eval("a == true", &[("a", f())]));
        assert!(!eval("a == true", &[]));
        assert!(eval("a != true", &[]));
        assert!(eval("a == false", &[("a", f())]));
    }

    #[test]
    fn comparisons_with_numbers() {
        assert!(eval("count == 3", &[("count", ContextValue::Num(3.0))]));
        assert!(eval("count == 3.5", &[("count", ContextValue::Num(3.5))]));
        assert!(eval("count == -2", &[("count", ContextValue::Num(-2.0))]));
        // Strict equality: a string "3" is not the number 3 (context.ts:123).
        assert!(!eval("count == 3", &[("count", ContextValue::Str("3".into()))]));
        // NaN literal is not finite, so it compares as the string "NaN".
        assert!(eval("x == NaN", &[("x", ContextValue::Str("NaN".into()))]));
    }

    #[test]
    fn comparisons_with_strings() {
        assert!(eval("mode == 'insert'", &[("mode", ContextValue::Str("insert".into()))]));
        assert!(eval(r#"mode == "insert""#, &[("mode", ContextValue::Str("insert".into()))]));
        assert!(!eval("mode == 'normal'", &[("mode", ContextValue::Str("insert".into()))]));
        // Unquoted non-numeric text stays a string (context.ts:121-122).
        assert!(eval("vcs == git", &[("vcs", ContextValue::Str("git".into()))]));
        // A quoted literal never matches a boolean context value.
        assert!(!eval("a == 'true'", &[("a", t())]));
        // Strict equality: the number 5 is not the string "5".
        assert!(!eval("a == '5'", &[("a", ContextValue::Num(5.0))]));
    }

    #[test]
    fn and_or_precedence() {
        let ctx = ctx_from(&[("a", t()), ("b", f()), ("c", t())]);
        // `a || b && c` binds as `a || (b && c)` (context.ts:85-102).
        let expr = parse_when("a || b && c").unwrap();
        assert_eq!(
            expr,
            WhenExpr::Or(
                Box::new(WhenExpr::Key("a".into())),
                Box::new(WhenExpr::And(Box::new(WhenExpr::Key("b".into())), Box::new(WhenExpr::Key("c".into()))))
            )
        );
        assert!(expr.evaluate(&ctx));
        // (a || b) && c would also be true here; check with a=false, b=true.
        let ctx2 = ctx_from(&[("a", f()), ("b", t()), ("c", f())]);
        assert!(!expr.evaluate(&ctx2));
        assert!(!parse_when("(a || b) && c").unwrap().evaluate(&ctx2));
    }

    #[test]
    fn left_associativity() {
        // `a || b || c` groups as `(a || b) || c`: the left branch nests.
        let expr = parse_when("a || b || c").unwrap();
        let WhenExpr::Or(left, right) = expr else { panic!("expected Or") };
        assert!(matches!(*left, WhenExpr::Or(_, _)));
        assert!(matches!(*right, WhenExpr::Key(_)));
        let expr = parse_when("a && b && c").unwrap();
        let WhenExpr::And(left, right) = expr else { panic!("expected And") };
        assert!(matches!(*left, WhenExpr::And(_, _)));
        assert!(matches!(*right, WhenExpr::Key(_)));
    }

    #[test]
    fn nested_parentheses() {
        assert!(eval("((a))", &[("a", t())]));
        assert!(!eval("((a || b) && c)", &[("a", f()), ("b", t()), ("c", f())]));
        assert!(eval("!(a && b)", &[("a", t()), ("b", f())]));
        assert!(eval("!(a == 1)", &[("a", ContextValue::Num(2.0))]));
    }

    #[test]
    fn missing_key_in_comparison() {
        // Missing (undefined) never equals a literal; != flips it.
        assert!(!eval("a == 'x'", &[]));
        assert!(eval("a != 'x'", &[]));
        // Present null also never equals a literal.
        assert!(!eval("a == 'x'", &[("a", ContextValue::Null)]));
    }

    #[test]
    fn whitespace_between_tokens() {
        assert!(eval("  a   ==   1  ", &[("a", ContextValue::Num(1.0))]));
        assert!(eval("a&&b", &[("a", t()), ("b", t())]));
    }

    #[test]
    fn key_chars_match_ts_regex() {
        // Ids allow [\w.\-:/] (context.ts:58).
        assert!(eval("toolWindow.project.active", &[("toolWindow.project.active", t())]));
        assert!(eval("debug:session/paused", &[("debug:session/paused", t())]));
    }

    #[test]
    fn parse_errors() {
        assert!(parse_when("a ==").is_err());
        assert!(parse_when("== a").is_err());
        assert!(parse_when("(a").is_err());
        assert!(parse_when("a b").is_err());
        assert!(parse_when("a &&").is_err());
        assert!(parse_when("'unterminated").is_err());
        assert!(parse_when("a $").is_err());
        assert!(parse_when("(a == b) == c").is_err());
    }

    #[test]
    fn not_binds_over_the_comparison() {
        // TS parses `!a == b` as `!(a == b)`: the inner unary consumes the
        // comparison (context.ts:116-123).
        assert_eq!(
            parse_when("!a == b").unwrap(),
            WhenExpr::Not(Box::new(WhenExpr::Cmp {
                key: "a".into(),
                negate: false,
                lit: ContextValue::Str("b".into())
            }))
        );
        // So `!a == b` with a != b is `!(false)` = true.
        assert!(eval("!a == b", &[("a", ContextValue::Str("x".into()))]));
    }

    #[test]
    fn error_carries_source_and_message() {
        let err = parse_when("(a").unwrap_err();
        assert_eq!(err.src, "(a");
        assert!(err.message.contains("missing ')'"));
        assert!(err.to_string().contains("(a"));
    }

    #[test]
    fn set_get_clear_keys() {
        let mut keys = ContextKeys::new();
        assert_eq!(get_context(&keys, "a"), None);
        set_context(&mut keys, "a", t());
        assert_eq!(get_context(&keys, "a"), Some(&t()));
        set_context(&mut keys, "a", ContextValue::Num(2.0));
        assert_eq!(get_context(&keys, "a"), Some(&ContextValue::Num(2.0)));
        clear_context(&mut keys, "a");
        assert_eq!(get_context(&keys, "a"), None);
        // clear on a missing key is a no-op.
        clear_context(&mut keys, "a");
    }

    #[test]
    fn live_context_publishes_and_snapshots() {
        let live = LiveContext::default();
        assert!(get_context(&live.snapshot(), "editorTextFocus").is_none());
        live.editor_text_focus(true);
        live.find_bar(true, false, false);
        live.project_open(true);
        live.pane_focus("run", true);
        let keys = live.snapshot();
        assert_eq!(get_context(&keys, "editorTextFocus"), Some(&ContextValue::Bool(true)));
        assert_eq!(get_context(&keys, "findBarOpen"), Some(&ContextValue::Bool(true)));
        assert_eq!(get_context(&keys, "findBarFocus"), Some(&ContextValue::Bool(false)));
        assert_eq!(get_context(&keys, "findBarHasResults"), Some(&ContextValue::Bool(false)));
        assert_eq!(get_context(&keys, "projectOpen"), Some(&ContextValue::Bool(true)));
        assert_eq!(get_context(&keys, "focus.run"), Some(&ContextValue::Bool(true)));
        live.clear("findBarOpen");
        assert!(get_context(&live.snapshot(), "findBarOpen").is_none());
    }

    #[test]
    fn publishers_expose_the_plain_input_and_popup_gates() {
        let live = LiveContext::default();
        live.plain_input_focus(true);
        live.popup_open(true);
        let keys = live.snapshot();
        assert_eq!(get_context(&keys, "plainInputFocus"), Some(&ContextValue::Bool(true)));
        assert_eq!(get_context(&keys, "popupOpen"), Some(&ContextValue::Bool(true)));
    }

    #[test]
    fn when_context_stays_raw_with_editor_focus_or_no_overlay_trigger() {
        // keymap.ts:708-709: the editor's own keys keep the facts, and a key
        // with neither a plain input nor a popup keeps them too.
        let live = LiveContext::default();
        live.set("editorTextFocus", ContextValue::Bool(true));
        live.popup_open(true);
        assert_eq!(live.when_context_for_key(true).get("editorTextFocus"), Some(&ContextValue::Bool(true)));
        live.clear("editorTextFocus");
        live.clear("popupOpen");
        assert!(!live.when_context_for_key(false).contains_key("suspendEditorKeys"));
    }

    #[test]
    fn when_context_overlays_the_editor_keys_off_for_plain_inputs_and_popups() {
        // keymap.ts:710-712: with a plain input focused or a popup up, `when`
        // clauses see the editor off and keys suspended; the raw snapshot
        // the caller already holds stays untouched.
        let live = LiveContext::default();
        live.set("editorTextFocus", ContextValue::Bool(true));
        live.set("diffEditorFocus", ContextValue::Bool(true));
        live.plain_input_focus(true);
        let ctx = live.when_context_for_key(false);
        assert_eq!(ctx.get("editorTextFocus"), Some(&ContextValue::Bool(false)));
        assert_eq!(ctx.get("diffEditorFocus"), Some(&ContextValue::Bool(false)));
        assert_eq!(ctx.get("suspendEditorKeys"), Some(&ContextValue::Bool(true)));
        live.clear("plainInputFocus");
        live.popup_open(true);
        let ctx = live.when_context_for_key(false);
        assert_eq!(ctx.get("editorTextFocus"), Some(&ContextValue::Bool(false)));
        // The live keys themselves are unchanged (the TS spreads `{ ...ctx }`).
        assert_eq!(get_context(&live.snapshot(), "editorTextFocus"), Some(&ContextValue::Bool(true)));
    }
}
