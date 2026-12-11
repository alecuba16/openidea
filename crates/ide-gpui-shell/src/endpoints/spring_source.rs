//! A declaration-level reader for Java and Kotlin sources
//! (spring/source.ts): classes, methods, fields and their annotations with
//! unevaluated argument expressions. Enough to read Spring Web mappings (no
//! types, no statements); comments, strings and bracket nesting are handled
//! exactly, the rest is skipped.

/// One token (source.ts Tok). Offsets are byte offsets into the source
/// text; `nl` marks a line break before the token.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tok {
    pub kind: TokKind,
    pub text: String,
    /// String literals: the contents (escapes decoded).
    pub value: Option<String>,
    pub start: usize,
    pub end: usize,
    pub nl: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokKind {
    Id,
    Str,
    Num,
    P,
}

/// Unevaluated expression: its tokens (source.ts Expr).
pub(crate) type Expr = Vec<Tok>;

/// One annotation: simple name (`GetMapping` of
/// `@org.springframework…GetMapping`), arguments by name (a positional
/// argument is `value`) (source.ts Annotation).
#[derive(Clone, Debug, Default)]
pub(crate) struct Annotation {
    pub name: String,
    pub qualified_name: Option<String>,
    pub duplicate_args: bool,
    /// Insertion order kept: the first `value` wins, like the TS Map's set.
    pub args: Vec<(String, Expr)>,
}

impl Annotation {
    pub(crate) fn arg(&self, key: &str) -> Option<&Expr> {
        self.args.iter().find(|(k, _)| k == key).map(|(_, e)| e)
    }
    pub(crate) fn has_arg(&self, key: &str) -> bool {
        self.args.iter().any(|(k, _)| k == key)
    }
    fn set_arg(&mut self, key: &str, expr: Expr) {
        if !self.has_arg(key) {
            self.args.push((key.to_string(), expr));
        }
    }
}

/// One parameter of a method or constructor (source.ts Param).
#[derive(Clone, Debug)]
pub(crate) struct Param {
    pub name: String,
    /// Type as written, without spaces (`List<String>`); "" when unknown.
    pub type_: String,
    pub annotations: Vec<Annotation>,
}

/// One field or top-level property (source.ts Field).
#[derive(Clone, Debug)]
pub(crate) struct Field {
    pub name: String,
    pub type_: String,
    pub is_static: bool,
    pub init: Option<Expr>,
}

/// One method (source.ts Method).
#[derive(Clone, Debug)]
pub(crate) struct Method {
    pub name: String,
    pub has_body: bool,
    pub annotations: Vec<Annotation>,
    pub params: Vec<Param>,
    /// Offset of the name.
    pub name_start: usize,
    /// Whole declaration, annotations included.
    pub start: usize,
    pub end: usize,
}

/// One class declaration (source.ts ClassDecl).
#[derive(Clone, Debug)]
pub(crate) struct ClassDecl {
    pub name: String,
    pub kind: String,
    pub annotations: Vec<Annotation>,
    pub name_start: usize,
    pub start: usize,
    pub end: usize,
    /// Kotlin `object` / companion: its properties are static.
    pub is_object: bool,
    pub methods: Vec<Method>,
    pub fields: Vec<Field>,
    /// Java record components / Kotlin primary constructor parameters.
    pub ctor_params: Vec<Param>,
    pub classes: Vec<ClassDecl>,
    /// The class it extends (`extends Base<T>` / Kotlin `: Base()`), as written.
    pub superclass: Option<String>,
    /// Every supertype it names, without type arguments.
    pub supertypes: Vec<String>,
}

/// One parsed source (source.ts SourceFile).
#[derive(Clone, Debug, Default)]
pub(crate) struct SourceFile {
    pub package_name: String,
    pub imports: Vec<String>,
    pub classes: Vec<ClassDecl>,
    /// Top-level properties (Kotlin).
    pub fields: Vec<Field>,
}

/// The tokens of `text` (source.ts tokenize). Operates on chars so the
/// offsets survive multi-byte characters.
pub(crate) fn tokenize(text: &str) -> Vec<Tok> {
    let src: Vec<char> = text.chars().collect();
    let byte_at = |at: usize| text.char_indices().nth(at).map(|(b, _)| b).unwrap_or(text.len());
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut nl = false;
    let n = src.len();
    while i < n {
        let c = src[i];
        if c == '\n' {
            nl = true;
            i += 1;
            continue;
        }
        if c == ' ' || c == '\t' || c == '\r' || c == '\u{c}' {
            i += 1;
            continue;
        }
        if c == '/' && src.get(i + 1) == Some(&'/') {
            while i < n && src[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && src.get(i + 1) == Some(&'*') {
            let close = find_chars(&src, "*/", i + 2);
            let end = close.map(|at| at + 2).unwrap_or(n);
            if src[i..end].contains(&'\n') {
                nl = true;
            }
            i = end;
            continue;
        }
        let start = i;
        if c == '"' && starts_with_chars(&src, i, "\"\"\"") {
            let close = find_chars(&src, "\"\"\"", i + 3);
            let end = close.map(|at| at + 3).unwrap_or(n);
            let body: String = src[i + 3..close.unwrap_or(n)].iter().collect();
            // Java text blocks start after a line break; Kotlin raw strings
            // keep it.
            let value = body
                .trim_start_matches([' ', '\t'])
                .strip_prefix('\r')
                .map(str::to_string)
                .or_else(|| body.trim_start_matches([' ', '\t']).strip_prefix('\n').map(str::to_string))
                .unwrap_or(body);
            out.push(Tok {
                kind: TokKind::Str,
                text: src[i..end].iter().collect(),
                value: Some(value),
                start: byte_at(start),
                end: byte_at(end),
                nl,
            });
            i = end;
        } else if c == '"' || c == '\'' {
            let mut j = i + 1;
            let mut value = String::new();
            while j < n && src[j] != c && src[j] != '\n' {
                if src[j] == '\\' && j + 1 < n {
                    let e = src[j + 1];
                    value.push(match e {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                    j += 2;
                } else {
                    value.push(src[j]);
                    j += 1;
                }
            }
            let end = (j + 1).min(n);
            out.push(Tok {
                kind: TokKind::Str,
                text: src[i..end].iter().collect(),
                value: Some(value),
                start: byte_at(start),
                end: byte_at(end),
                nl,
            });
            i = end;
        } else if c == '`' {
            let close = find_chars(&src, "`", i + 1);
            let end = match close {
                Some(at) if !src[i..at].contains(&'\n') => at + 1,
                _ => i + 1,
            };
            out.push(Tok {
                kind: TokKind::Id,
                text: if end > i + 1 { src[i + 1..end - 1].iter().collect() } else { "`".to_string() },
                value: None,
                start: byte_at(start),
                end: byte_at(end),
                nl,
            });
            i = end;
        } else if c.is_ascii_alphabetic() || c == '_' || c == '$' {
            let mut j = i + 1;
            while j < n && (src[j].is_ascii_alphanumeric() || src[j] == '_' || src[j] == '$') {
                j += 1;
            }
            out.push(Tok {
                kind: TokKind::Id,
                text: src[i..j].iter().collect(),
                value: None,
                start: byte_at(start),
                end: byte_at(j),
                nl,
            });
            i = j;
        } else if c.is_ascii_digit() {
            let mut j = i + 1;
            while j < n && (src[j].is_ascii_alphanumeric() || src[j] == '.' || src[j] == '_' || src[j] == '$') {
                j += 1;
            }
            out.push(Tok {
                kind: TokKind::Num,
                text: src[i..j].iter().collect(),
                value: None,
                start: byte_at(start),
                end: byte_at(j),
                nl,
            });
            i = j;
        } else {
            out.push(Tok {
                kind: TokKind::P,
                text: c.to_string(),
                value: None,
                start: byte_at(start),
                end: byte_at(i + 1),
                nl,
            });
            i += 1;
        }
        nl = false;
    }
    out
}

fn find_chars(src: &[char], needle: &str, from: usize) -> Option<usize> {
    let needle: Vec<char> = needle.chars().collect();
    if needle.is_empty() || src.len() < needle.len() {
        return None;
    }
    (from..=src.len().saturating_sub(needle.len())).find(|&i| (0..needle.len()).all(|k| src[i + k] == needle[k]))
}

fn starts_with_chars(src: &[char], at: usize, prefix: &str) -> bool {
    let prefix: Vec<char> = prefix.chars().collect();
    src.len() >= at + prefix.len() && (0..prefix.len()).all(|k| src[at + k] == prefix[k])
}

fn open_of(text: &str) -> Option<char> {
    match text {
        "(" => Some(')'),
        "[" => Some(']'),
        "{" => Some('}'),
        _ => None,
    }
}

/// Index of the matching closing bracket for every opening one (unbalanced:
/// the end) (source.ts matchBrackets).
fn match_brackets(toks: &[Tok]) -> Vec<usize> {
    let mut matched = vec![usize::MAX; toks.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.kind != TokKind::P {
            continue;
        }
        if open_of(&t.text).is_some() {
            stack.push(i);
        } else if t.text == ")" || t.text == "]" || t.text == "}" {
            // Pop to the matching opener (unclosed ones inside end here
            // too); stray closers are ignored.
            for k in (0..stack.len()).rev() {
                if open_of(&toks[stack[k]].text) == Some(t.text.chars().next().unwrap()) {
                    for o in stack.split_off(k) {
                        matched[o] = i;
                    }
                    break;
                }
            }
        }
    }
    for o in stack {
        matched[o] = toks.len();
    }
    matched
}

const CLASS_KW: [&str; 5] = ["class", "interface", "enum", "record", "object"];
const NOT_METHOD: [&str; 9] = ["if", "for", "while", "switch", "catch", "synchronized", "return", "new", "throw"];

fn is_modifier(text: &str) -> bool {
    [
        "public",
        "private",
        "protected",
        "internal",
        "static",
        "final",
        "abstract",
        "open",
        "override",
        "const",
        "data",
        "sealed",
        "inline",
        "suspend",
        "lateinit",
        "default",
        "synchronized",
        "native",
        "transient",
        "volatile",
        "strictfp",
        "operator",
        "infix",
        "external",
        "annotation",
        "inner",
        "value",
        "companion",
        "fun",
        "val",
        "var",
    ]
    .contains(&text)
}

/// The declaration reader over a token slice (source.ts Reader).
struct Reader<'a> {
    toks: &'a [Tok],
    match_: Vec<usize>,
}

impl<'a> Reader<'a> {
    fn new(toks: &'a [Tok]) -> Self {
        let match_ = match_brackets(toks);
        Self { toks, match_ }
    }

    fn is(&self, i: usize, text: &str) -> bool {
        self.toks.get(i).is_some_and(|t| t.text == text && (t.kind == TokKind::P || t.kind == TokKind::Id))
    }

    /// A type name at `i` (`a.b.Base<T>`): its text and the index after it
    /// (source.ts typeName).
    fn type_name(&self, i: usize, to: usize) -> Option<(String, usize)> {
        let mut j = i;
        while j < to && self.toks.get(j).is_some_and(|t| t.kind == TokKind::Id) && (j == i || self.is(j - 1, ".")) {
            j += 1;
            if !self.is(j, ".") || self.toks.get(j + 1).is_none_or(|t| t.kind != TokKind::Id) {
                break;
            }
            j += 1;
        }
        if j == i {
            return None;
        }
        if self.is(j, "<") {
            let mut depth = 0;
            while j < to {
                if self.is(j, "<") {
                    depth += 1;
                } else if self.is(j, ">") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j += 1;
            }
            j += 1;
        }
        Some((joined(&self.toks[i..j.min(self.toks.len())]), j))
    }

    /// Kotlin: a token on a new line that starts a member ends the previous
    /// one (source.ts startsMember).
    fn starts_member(&self, i: usize) -> bool {
        let Some(t) = self.toks.get(i) else { return false };
        if !t.nl {
            return false;
        }
        t.text == "@"
            || t.text == "}"
            || (t.kind == TokKind::Id && (is_modifier(&t.text) || CLASS_KW.contains(&t.text.as_str())))
    }

    /// `@Name(args)` at `i` (the `@`): the annotation and the next index
    /// (source.ts annotation).
    fn annotation(&self, i: usize) -> Option<(Annotation, usize)> {
        if !self.is(i, "@") || self.toks.get(i + 1).is_none_or(|t| t.kind != TokKind::Id) || self.is(i + 1, "interface")
        {
            return None;
        }
        let mut j = i + 1;
        let mut name = self.toks[j].text.clone();
        let mut qualified_name = name.clone();
        // Kotlin use-site targets: `@field:JsonProperty`.
        if self.is(j + 1, ":") && self.toks.get(j + 2).is_some_and(|t| t.kind == TokKind::Id) {
            j += 2;
            name = self.toks[j].text.clone();
            qualified_name = name.clone();
        }
        while self.is(j + 1, ".") && self.toks.get(j + 2).is_some_and(|t| t.kind == TokKind::Id) {
            j += 2;
            name = self.toks[j].text.clone();
            qualified_name.push('.');
            qualified_name.push_str(&name);
        }
        j += 1;
        let mut args: Vec<(String, Expr)> = Vec::new();
        let mut duplicate_args = false;
        if self.is(j, "(") && !self.toks[j].nl {
            let close = self.match_[j];
            let mut positional: Vec<Expr> = Vec::new();
            for part in self.split(j + 1, close) {
                if part.is_empty() {
                    continue;
                }
                if part[0].kind == TokKind::Id
                    && part.get(1).is_some_and(|t| t.text == "=" && t.kind == TokKind::P)
                    && part.get(2).is_none_or(|t| t.text != "=")
                {
                    duplicate_args |= args.iter().any(|(k, _)| k == &part[0].text);
                    args.push((part[0].text.clone(), part[2..].to_vec()));
                } else {
                    positional.push(part);
                }
            }
            // Kotlin `vararg value`: `@GetMapping("/a", "/b")` is an array.
            if !positional.is_empty() {
                duplicate_args |= args.iter().any(|(k, _)| k == "value");
            }
            if positional.len() == 1 {
                args.push(("value".to_string(), positional.remove(0)));
            } else if positional.len() > 1 {
                let first = positional[0][0].clone();
                let mut expr: Expr = vec![Tok {
                    kind: TokKind::P,
                    text: "[".to_string(),
                    value: None,
                    start: first.start,
                    end: first.start,
                    nl: false,
                }];
                for (k, x) in positional.iter().enumerate() {
                    if k > 0 {
                        expr.push(Tok {
                            kind: TokKind::P,
                            text: ",".to_string(),
                            value: None,
                            start: x[0].start,
                            end: x[0].start,
                            nl: false,
                        });
                    }
                    expr.extend(x.iter().cloned());
                }
                expr.push(Tok {
                    kind: TokKind::P,
                    text: "]".to_string(),
                    value: None,
                    start: first.start,
                    end: first.start,
                    nl: false,
                });
                args.push(("value".to_string(), expr));
            }
            j = close + 1;
        }
        let qualified = (qualified_name != name).then_some(qualified_name);
        let args = dedup_args(args);
        Some((Annotation { name, qualified_name: qualified, duplicate_args, args }, j))
    }

    /// Splits `[from, to)` at top-level commas (brackets and generics nest)
    /// (source.ts split).
    fn split(&self, from: usize, to: usize) -> Vec<Expr> {
        let mut parts: Vec<Expr> = Vec::new();
        let mut cur: Expr = Vec::new();
        let mut angle = 0i32;
        let mut i = from;
        while i < to {
            let t = &self.toks[i];
            if t.kind == TokKind::P && open_of(&t.text).is_some() {
                let close = self.match_[i].min(to.saturating_sub(1));
                for t in self.toks.iter().take(close + 1).skip(i) {
                    cur.push(t.clone());
                }
                i = close;
                i += 1;
                continue;
            }
            if t.kind == TokKind::P && t.text == "<" {
                angle += 1;
            }
            if t.kind == TokKind::P && t.text == ">" && angle > 0 {
                angle -= 1;
            }
            if t.kind == TokKind::P && t.text == "," && angle == 0 {
                parts.push(std::mem::take(&mut cur));
                i += 1;
                continue;
            }
            cur.push(t.clone());
            i += 1;
        }
        parts.push(cur);
        let last = parts.len() - 1;
        parts.into_iter().enumerate().filter(|(idx, p)| !p.is_empty() || *idx < last).map(|(_, p)| p).collect()
    }

    /// The parameters of the list whose `(` is at `open` (source.ts params).
    fn params(&self, open: usize) -> Vec<Param> {
        let close = self.match_[open];
        let mut out = Vec::new();
        for part in self.split(open + 1, close) {
            let mut annotations = Vec::new();
            let mut rest: Expr = Vec::new();
            let sub = Reader::new(&part);
            let mut i = 0;
            while i < part.len() {
                if let Some((a, next)) = sub.annotation(i) {
                    annotations.push(a);
                    i = next;
                } else {
                    rest.push(part[i].clone());
                    i += 1;
                }
            }
            let colon = rest.iter().position(|t| t.kind == TokKind::P && t.text == ":");
            if let Some(colon) = colon {
                // Kotlin `name: Type = default`.
                let head: Vec<&Tok> = rest[..colon]
                    .iter()
                    .filter(|t| t.kind == TokKind::Id && !is_modifier(&t.text) && t.text != "vararg")
                    .collect();
                let eq = rest.iter().position(|t| t.kind == TokKind::P && t.text == "=").filter(|k| *k > colon);
                let Some(name) = head.last().map(|t| t.text.clone()) else { continue };
                let type_end = eq.unwrap_or(rest.len());
                out.push(Param { name, type_: joined(&rest[colon + 1..type_end]), annotations });
            } else {
                let toks: Vec<&Tok> = rest.iter().filter(|t| !(t.kind == TokKind::Id && t.text == "final")).collect();
                let Some(last) = toks.last() else { continue };
                if last.kind != TokKind::Id {
                    continue;
                }
                if toks.len() < 2 {
                    continue;
                }
                let type_toks: Vec<Tok> = toks[..toks.len() - 1].iter().map(|t| (*t).clone()).collect();
                out.push(Param { name: last.text.clone(), type_: joined(&type_toks), annotations });
            }
        }
        out
    }

    /// Members of a body `[from, to)`; nested declarations recurse
    /// (source.ts body).
    fn body(&self, from: usize, to: usize, into: &mut ClassDecl) {
        let mut annotations: Vec<Annotation> = Vec::new();
        let mut header: Expr = Vec::new();
        let mut decl_start: Option<usize> = None;
        macro_rules! reset {
            () => {{
                annotations = Vec::new();
                header = Vec::new();
                decl_start = None;
            }};
        }
        let flush_field = |header: &Expr, init: Option<Expr>, into: &mut ClassDecl| {
            let ids: Vec<&Tok> = header.iter().filter(|t| t.kind == TokKind::Id).collect();
            let kw = header.iter().position(|t| t.kind == TokKind::Id && (t.text == "val" || t.text == "var"));
            let is_static = into.is_object || ids.iter().any(|t| t.text == "static" || t.text == "const");
            if let Some(kw) = kw {
                let name = header.get(kw + 1);
                let colon = header.iter().position(|t| t.kind == TokKind::P && t.text == ":").filter(|k| *k > kw);
                if let Some(name) = name.filter(|t| t.kind == TokKind::Id) {
                    into.fields.push(Field {
                        name: name.text.clone(),
                        type_: colon.map(|c| joined(&header[c + 1..])).unwrap_or_default(),
                        is_static,
                        init,
                    });
                }
            } else {
                let type_toks: Vec<&Tok> =
                    header.iter().filter(|t| !(t.kind == TokKind::Id && is_modifier(&t.text))).collect();
                let Some(name) = type_toks.last().copied() else { return };
                if name.kind == TokKind::Id && type_toks.len() >= 2 {
                    let type_joined: Vec<Tok> = type_toks[..type_toks.len() - 1].iter().map(|t| (*t).clone()).collect();
                    into.fields.push(Field { name: name.text.clone(), type_: joined(&type_joined), is_static, init });
                }
            }
        };
        let mut i = from;
        while i < to {
            let t = &self.toks[i];
            if !header.is_empty() && self.starts_member(i) && !self.is(i, "}") {
                flush_field(&header, None, into);
                reset!();
            }
            if let Some((a, next)) = self.annotation(i) {
                if decl_start.is_none() {
                    decl_start = Some(t.start);
                }
                annotations.push(a);
                i = next;
                continue;
            }
            if t.kind == TokKind::P && t.text == ";" {
                flush_field(&header, None, into);
                reset!();
                i += 1;
                continue;
            }
            if decl_start.is_none() {
                decl_start = Some(t.start);
            }
            let companion = t.kind == TokKind::Id && t.text == "object" && self.is(i + 1, "{");
            if t.kind == TokKind::Id
                && CLASS_KW.contains(&t.text.as_str())
                && (self.toks.get(i + 1).is_some_and(|next| next.kind == TokKind::Id) || companion)
            {
                let (name_tok, name_start) = if companion {
                    (t.clone(), t.start)
                } else {
                    let name = self.toks[i + 1].clone();
                    let start = name.start;
                    (name, start)
                };
                let mut cls = ClassDecl {
                    name: if companion { "Companion".to_string() } else { name_tok.text.clone() },
                    kind: t.text.clone(),
                    annotations: std::mem::take(&mut annotations),
                    name_start,
                    start: decl_start.unwrap_or(t.start),
                    end: name_tok.end,
                    is_object: t.text == "object",
                    methods: Vec::new(),
                    fields: Vec::new(),
                    ctor_params: Vec::new(),
                    classes: Vec::new(),
                    superclass: None,
                    supertypes: Vec::new(),
                };
                let mut j = if companion { i + 1 } else { i + 2 };
                if self.is(j, "<") {
                    let mut depth = 0;
                    while j < to {
                        if self.is(j, "<") {
                            depth += 1;
                        } else if self.is(j, ">") {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        j += 1;
                    }
                    j += 1;
                }
                // Kotlin `class A @Inject constructor(…)`.
                while j < to
                    && (self.is(j, "@") || self.toks.get(j).is_some_and(|t| t.kind == TokKind::Id))
                    && !self.toks[j].nl
                {
                    if let Some((_, next)) = self.annotation(j) {
                        j = next;
                    } else if self.toks[j].kind == TokKind::Id
                        && (is_modifier(&self.toks[j].text) || self.is(j, "constructor"))
                    {
                        j += 1;
                    } else {
                        break;
                    }
                }
                if self.is(j, "(") {
                    cls.ctor_params = self.params(j);
                    j = self.match_[j] + 1;
                }
                let mut in_supertypes = false;
                let mut generics = 0i32;
                while j < to {
                    if self.is(j, "{") || self.is(j, ";") || self.starts_member(j) {
                        break;
                    }
                    // Java `extends Base`; Kotlin `: Base(…)` (a supertype
                    // called with arguments is the class).
                    let java_super = self.toks[j].kind == TokKind::Id && self.toks[j].text == "extends";
                    if cls.superclass.is_none()
                        && (java_super || self.is(j, ":") || self.is(j, ","))
                        && let Some((name, end)) = self.type_name(j + 1, to)
                        && (java_super || self.is(end, "("))
                    {
                        cls.superclass = Some(name);
                    }
                    if self.is(j, "<") {
                        generics += 1;
                    } else if self.is(j, ">") {
                        generics = (generics - 1).max(0);
                    }
                    let opens = java_super
                        || (self.toks[j].kind == TokKind::Id && self.toks[j].text == "implements")
                        || self.is(j, ":");
                    if opens {
                        in_supertypes = true;
                    }
                    if in_supertypes
                        && generics == 0
                        && (opens || self.is(j, ","))
                        && let Some((name, _)) = self.type_name(j + 1, to)
                    {
                        let bare = name.split('<').next().unwrap_or(&name).to_string();
                        cls.supertypes.push(bare);
                    }
                    if self.toks[j].kind == TokKind::P && open_of(&self.toks[j].text).is_some() {
                        j = self.match_[j];
                    }
                    j += 1;
                }
                if self.is(j, "{") {
                    let close = self.match_[j].min(to);
                    self.body(j + 1, close, &mut cls);
                    cls.end = self.toks.get(close).map(|t| t.end).unwrap_or(self.toks[to - 1].end);
                    j = close + 1;
                } else {
                    cls.end = self.toks[j - 1].end;
                }
                into.classes.push(cls);
                reset!();
                i = j;
                continue;
            }
            if t.kind == TokKind::Id
                && self.is(i + 1, "(")
                && !NOT_METHOD.contains(&t.text.as_str())
                && !header.iter().any(|h| h.kind == TokKind::P && (h.text == "=" || h.text == "."))
            {
                let params = self.params(i + 1);
                let mut j = self.match_[i + 1] + 1;
                let mut has_body = false;
                while j < to {
                    if self.is(j, "{") {
                        has_body = true;
                        j = self.match_[j] + 1;
                        break;
                    }
                    if self.is(j, ";") {
                        j += 1;
                        break;
                    }
                    if self.starts_member(j) {
                        break;
                    }
                    if self.is(j, "=") {
                        has_body = true;
                    }
                    if self.toks[j].kind == TokKind::P && open_of(&self.toks[j].text).is_some() {
                        j = self.match_[j];
                    }
                    j += 1;
                }
                let end = self
                    .toks
                    .get(j.min(self.toks.len()))
                    .map(|_| self.toks[j.saturating_sub(1).min(self.toks.len().saturating_sub(1))].end)
                    .unwrap_or(t.end);
                into.methods.push(Method {
                    name: t.text.clone(),
                    has_body,
                    annotations: std::mem::take(&mut annotations),
                    params,
                    name_start: t.start,
                    start: decl_start.unwrap_or(t.start),
                    end,
                });
                reset!();
                i = j;
                continue;
            }
            if t.kind == TokKind::P && t.text == "=" {
                let mut init: Expr = Vec::new();
                let mut j = i + 1;
                while j < to {
                    if self.is(j, ";") || self.is(j, "}") {
                        break;
                    }
                    let prev = &self.toks[j - 1];
                    let operand = prev.kind == TokKind::P && ["+", "(", ",", "="].contains(&prev.text.as_str());
                    if j > i + 1 && self.starts_member(j) && !operand {
                        break;
                    }
                    if j > i + 1 && self.toks[j].nl && !operand && !matches!(self.toks[j].text.as_str(), "+" | ".") {
                        break;
                    }
                    let tok = &self.toks[j];
                    if tok.kind == TokKind::P && open_of(&tok.text).is_some() {
                        let close = self.match_[j].min(to.saturating_sub(1));
                        for t in self.toks.iter().take(close + 1).skip(j) {
                            init.push(t.clone());
                        }
                        j = close;
                    } else {
                        init.push(tok.clone());
                    }
                    j += 1;
                }
                flush_field(&header, Some(init), into);
                reset!();
                i = if self.is(j, ";") { j + 1 } else { j };
                continue;
            }
            if t.kind == TokKind::P && open_of(&t.text).is_some() {
                // Initializer blocks, enum constant arguments…
                i = self.match_[i] + 1;
                if t.text == "{" {
                    reset!();
                }
                continue;
            }
            if t.kind == TokKind::P && t.text == "," {
                // Enum constants / `int a, b;`.
                reset!();
                i += 1;
                continue;
            }
            header.push(t.clone());
            i += 1;
        }
        if !header.is_empty() {
            flush_field(&header, None, into);
        }
    }
}

/// Keeps the first occurrence of each named argument, like the TS Map's set
/// while `duplicateArgs` stays flagged.
fn dedup_args(args: Vec<(String, Expr)>) -> Vec<(String, Expr)> {
    let mut out: Vec<(String, Expr)> = Vec::new();
    for (k, v) in args {
        if !out.iter().any(|(k2, _)| k2 == &k) {
            out.push((k, v));
        }
    }
    out
}

fn joined(toks: &[Tok]) -> String {
    toks.iter().map(|t| t.text.as_str()).collect()
}

/// Parses a source (source.ts parseSource).
pub(crate) fn parse_source(text: &str) -> SourceFile {
    let toks = tokenize(text);
    let r = Reader::new(&toks);
    let mut package_name = String::new();
    let mut imports: Vec<String> = Vec::new();
    let mut i = 0usize;
    // `package a.b;` / `import a.b.C;` (Kotlin: no semicolons; `import
    // a.b.C as D`).
    while let Some(t) = toks.get(i) {
        if t.kind != TokKind::Id || (t.text != "package" && t.text != "import") {
            if r.is(i, "@")
                && toks.get(i + 1).is_some_and(|t| t.text == "file")
                && let Some((_, next)) = r.annotation(i)
            {
                i = next;
                continue;
            }
            break;
        }
        let mut j = i + 1;
        let mut name = String::new();
        while j < toks.len() && !toks[j].nl && !r.is(j, ";") {
            if toks[j].kind == TokKind::Id && toks[j].text == "as" {
                break;
            }
            name.push_str(&toks[j].text);
            j += 1;
        }
        while j < toks.len() && !toks[j].nl && !r.is(j, ";") {
            j += 1;
        }
        if r.is(j, ";") {
            j += 1;
        }
        if t.text == "package" {
            package_name = name;
        } else {
            imports.push(name.strip_prefix("static").unwrap_or(&name).to_string());
        }
        i = j;
    }
    let mut root = ClassDecl {
        name: String::new(),
        kind: String::new(),
        annotations: Vec::new(),
        name_start: 0,
        start: 0,
        end: text.len(),
        is_object: true,
        methods: Vec::new(),
        fields: Vec::new(),
        ctor_params: Vec::new(),
        classes: Vec::new(),
        superclass: None,
        supertypes: Vec::new(),
    };
    r.body(i, toks.len(), &mut root);
    SourceFile { package_name, imports, classes: root.classes, fields: root.fields }
}

/// Every class of the file, nested ones included (source.ts allClasses).
pub(crate) fn all_classes(file: &SourceFile) -> Vec<&ClassDecl> {
    let mut out = Vec::new();
    fn walk<'a>(cs: &'a [ClassDecl], out: &mut Vec<&'a ClassDecl>) {
        for c in cs {
            out.push(c);
            walk(&c.classes, out);
        }
    }
    walk(&file.classes, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tokenize: strings, ids, comments (source.ts tokenize).
    #[test]
    fn tokenize_skips_comments_and_reads_strings() {
        let toks = tokenize("// hi\nval a = \"x\\n\" /* c */ 1.2;");
        let texts: Vec<&str> = toks.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["val", "a", "=", "\"x\\n\"", "1.2", ";"]);
        assert_eq!(toks[3].value.as_deref(), Some("x\n"));
        assert!(toks[0].nl);
        assert!(!toks[1].nl);
    }

    /// parseSource reads the package, imports, classes and methods
    /// (source.ts parseSource).
    #[test]
    fn parses_package_imports_classes_and_methods() {
        let file = parse_source(
            "package com.example;\nimport java.util.List;\n@RestController\nclass A {\n  @GetMapping(\"/a\")\n  List<String> all() { return null; }\n}\n",
        );
        assert_eq!(file.package_name, "com.example");
        assert_eq!(file.imports, ["java.util.List"]);
        assert_eq!(file.classes.len(), 1);
        let cls = &file.classes[0];
        assert_eq!(cls.name, "A");
        assert_eq!(cls.annotations[0].name, "RestController");
        assert_eq!(cls.methods.len(), 1);
        let m = &cls.methods[0];
        assert_eq!(m.name, "all");
        assert!(m.has_body);
        assert_eq!(m.annotations[0].name, "GetMapping");
        assert_eq!(m.annotations[0].arg("value").unwrap()[0].value.as_deref(), Some("/a"));
    }

    /// Annotation arguments: named, positional `value`, arrays
    /// (source.ts annotation).
    #[test]
    fn annotation_args_named_positional_and_arrays() {
        let file = parse_source("@GetMapping(path = \"/a\") class A {}");
        let a = &file.classes[0].annotations[0];
        assert_eq!(a.arg("path").unwrap()[0].value.as_deref(), Some("/a"));
        let file = parse_source("@GetMapping(\"/a\") class A {}");
        let a = &file.classes[0].annotations[0];
        assert_eq!(a.arg("value").unwrap()[0].value.as_deref(), Some("/a"));
        let file = parse_source("@GetMapping(\"/a\", \"/b\") class A {}");
        let a = &file.classes[0].annotations[0];
        let value = a.arg("value").unwrap();
        assert_eq!(value.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["[", "\"/a\"", ",", "\"/b\"", "]"]);
    }

    /// Kotlin properties and nested classes (source.ts body).
    #[test]
    fn kotlin_properties_and_nested_classes() {
        let file = parse_source("class A {\n  val name: String = \"x\"\n  companion object { const val K = \"k\" }\n}");
        let cls = &file.classes[0];
        assert_eq!(cls.fields.len(), 1);
        assert_eq!(cls.fields[0].name, "name");
        assert_eq!(cls.fields[0].type_, "String");
        assert_eq!(cls.classes.len(), 1);
        assert!(cls.classes[0].is_object);
        assert_eq!(cls.classes[0].fields[0].name, "K");
        assert!(cls.classes[0].fields[0].is_static);
    }

    /// Java supertypes: `extends` and `implements` (source.ts body).
    #[test]
    fn java_supertypes() {
        let file = parse_source("class A extends Base<String> implements I, J {}");
        let cls = &file.classes[0];
        assert_eq!(cls.superclass.as_deref(), Some("Base<String>"));
        // `extends` opens the supertype list too, so the base is included
        // (source.ts body).
        assert_eq!(cls.supertypes, ["Base", "I", "J"]);
    }
}
