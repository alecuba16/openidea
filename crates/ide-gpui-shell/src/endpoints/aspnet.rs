//! ASP.NET Core routes read from the project's sources (aspnet/routes.ts):
//! controllers' attribute routes (`[Route]`, `[HttpGet("…")]`, … with the
//! `[controller]` / `[action]` / `[area]` tokens), conventionally routed
//! controllers through the app's `MapControllerRoute` patterns, Minimal APIs
//! (`MapGet`, …, under the prefixes of `MapGroup`) and Razor Pages' `@page`.
//! A text scan, not a C# parser: comments and the contents of string
//! literals are blanked first so brackets and keywords inside them don't
//! count. A template may be a `const string` (or a `+` of literals and
//! constants); a route whose template is only known at runtime (an
//! interpolated string, a computed value) is left out rather than shown
//! under a wrong URL.

use std::collections::HashMap;
use std::collections::HashSet;

/// One parsed ASP.NET route (AspnetRoute): the declaration site is IPC
/// convention, 0-based line and UTF-16 column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AspnetRoute {
    pub method: String,
    pub url: String,
    pub controller: String,
    /// The action, a Minimal API's method group; empty for a lambda or a page.
    pub handler: String,
    /// Path relative to its project folder, `/`-separated.
    pub rel: String,
    /// The absolute path the window reads for the entry.
    pub path: String,
    pub line: u32,
    pub col: u32,
}

/// A masked span in the code: byte offsets into the masked text (all
/// offsets below are byte offsets of the masked code, which keeps the
/// original's offsets because masking only replaces characters 1:1).
type Span = (usize, usize);

/// One attribute section member: `[HttpGet("x")]`, its name and arguments,
/// with the file it was read from.
#[derive(Clone, Debug)]
struct Attribute {
    name: String,
    positional: Vec<Span>,
    named: HashMap<String, Span>,
    file: usize,
}

/// One method of a class body, with the file it was read from.
#[derive(Clone, Debug)]
struct Method {
    name: String,
    modifiers: HashSet<String>,
    generic: bool,
    attributes: Vec<Attribute>,
    /// Offset of the head (`public` and what follows).
    offset: usize,
    file: usize,
}

/// One class declaration of a source.
#[derive(Clone, Debug)]
struct ClassDecl {
    name: String,
    modifiers: HashSet<String>,
    generic: bool,
    base: Option<String>,
    attributes: Vec<Attribute>,
    methods: Vec<Method>,
    /// The body, `{` to `}`.
    body: Span,
}

/// A `const string` / `static readonly string` field: `Class.Name` and the
/// value expression.
#[derive(Clone, Debug)]
struct Constant {
    cls: String,
    name: String,
    value: Span,
}

/// One parsed source (AspnetFile).
#[derive(Clone, Debug, Default)]
pub(crate) struct AspnetFile {
    /// The absolute path the window reads for the entry.
    path: String,
    /// Index into the files slice the project was built from (identity for
    /// the maps the project keeps).
    index: usize,
    rel: String,
    code: String,
    /// Each string literal by its first character: its end, and its value
    /// (None: interpolated).
    strings: HashMap<usize, StringLit>,
    classes: Vec<ClassDecl>,
    constants: Vec<Constant>,
    /// `@page` of a Razor Page: the template ("" without one) and the offset.
    page: Option<(String, usize, String)>,
    /// A `.csproj`: its folder is a project's.
    csproj: bool,
}

#[derive(Clone, Debug)]
struct StringLit {
    end: usize,
    value: Option<String>,
}

/// The words the backend picks route sources by: a file with none of them
/// declares no route (mentionsRoutes, routes.ts:57). Kept for reference;
/// the host op already filtered.
const MODIFIERS: [&str; 15] = [
    "public",
    "internal",
    "private",
    "protected",
    "sealed",
    "abstract",
    "static",
    "partial",
    "unsafe",
    "new",
    "file",
    "virtual",
    "override",
    "async",
    "extern",
];

fn is_modifier(word: &str) -> bool {
    MODIFIERS.contains(&word)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r' || c == '\n'
}

/// The 0-based line and UTF-16 column of the byte offset `at` in `text`
/// (position, routes.ts:602). The mask keeps the text's characters 1:1, so
/// a masked-code offset is the text's offset.
fn position(text: &str, at: usize) -> (u32, u32) {
    let mut line = 0u32;
    let mut col = 0u32;
    for (i, ch) in text.char_indices() {
        if i >= at {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += ch.len_utf16() as u32;
        }
    }
    (line, col)
}

/// The offset of the end of the line holding `from`.
fn eol(text: &str, from: usize) -> usize {
    text[from..].find('\n').map(|at| from + at).unwrap_or(text.len())
}

/// `text` with comments, preprocessor lines and the contents of string and
/// character literals as spaces (newlines and offsets kept), and each
/// string literal's value (maskCSharp, routes.ts:106). Operates on chars;
/// a UTF-8 multi-byte character blanks byte-for-byte the same way because
/// every non-newline byte becomes a space.
fn mask_csharp(text: &str) -> (String, HashMap<usize, StringLit>) {
    let src: Vec<char> = text.chars().collect();
    // byte offset of each char index, so the mask can be written back by char.
    let mut out: Vec<char> = src.clone();
    let mut strings = HashMap::new();
    let blank = |out: &mut Vec<char>, from: usize, to: usize| {
        for k in from..to {
            if out[k] != '\n' {
                out[k] = ' ';
            }
        }
    };
    let mut i = 0usize;
    let mut line_start = true;
    while i < src.len() {
        let c = src[i];
        if c == '\n' {
            line_start = true;
            i += 1;
            continue;
        }
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            continue;
        }
        let was_line_start = line_start;
        line_start = false;
        if c == '#' && was_line_start {
            let end = eol_chars(&src, i);
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        if c == '/' && src.get(i + 1) == Some(&'/') {
            let end = eol_chars(&src, i);
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        if c == '/' && src.get(i + 1) == Some(&'*') {
            let end = find_chars(&src, "*/", i + 2).map(|at| at + 2).unwrap_or(src.len());
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        if c == '\'' {
            let mut k = i + 1;
            while k < src.len() && src[k] != '\'' && src[k] != '\n' {
                k += if src[k] == '\\' { 2 } else { 1 };
            }
            blank(&mut out, i + 1, k.min(src.len()));
            i = (k + 1).min(src.len());
            continue;
        }
        if c == '"' {
            if let Some((dollar_a, verbatim, dollar_b, lit_len)) = string_literal_prefix(&src, i) {
                let interpolated = dollar_a || dollar_b;
                let quote = i + lit_len - 1;
                let fence = fence_len(&src, quote);
                let end = string_end(&src, quote, fence, verbatim, interpolated);
                let raw = fence >= 3;
                let mut value: Option<String> = None;
                if !interpolated {
                    let body = if raw { fence_len(&src, quote) } else { 1 };
                    let inner: String = src[quote + body..end.saturating_sub(body)].iter().collect();
                    value = Some(if raw {
                        if inner.contains('\n') { None } else { Some(inner.clone()) }.unwrap_or_default().into()
                    } else if verbatim {
                        inner.replace("\"\"", "\"")
                    } else {
                        unescape(&inner)
                    });
                    if raw && inner.contains('\n') {
                        value = None;
                    }
                }
                strings.insert(chars_byte_at(text, i), StringLit { end: chars_byte_at(text, end), value });
                blank(&mut out, quote + 1, end.saturating_sub(1));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    (out.iter().collect(), strings)
}

fn eol_chars(src: &[char], from: usize) -> usize {
    let mut i = from;
    while i < src.len() && src[i] != '\n' {
        i += 1;
    }
    i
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

/// The `^(\$*)(@?)(\$*)"` literal prefix at `i`: whether it is interpolated,
/// verbatim, and the prefix's length (routes.ts:159).
fn string_literal_prefix(src: &[char], i: usize) -> Option<(bool, bool, bool, usize)> {
    let mut at = i;
    let mut dollar_a = false;
    let mut verbatim = false;
    let mut dollar_b = false;
    if src.get(at) == Some(&'$') {
        dollar_a = true;
        at += 1;
    }
    if src.get(at) == Some(&'@') {
        verbatim = true;
        at += 1;
    }
    if src.get(at) == Some(&'$') {
        dollar_b = true;
        at += 1;
    }
    if src.get(at) == Some(&'"') { Some((dollar_a, verbatim, dollar_b, at + 1 - i)) } else { None }
}

/// The number of `"` in the fence at `quote` (a raw literal's `"""`).
fn fence_len(src: &[char], quote: usize) -> usize {
    let mut n = 0;
    while quote + n < src.len() && src[quote + n] == '"' {
        n += 1;
    }
    n
}

/// The offset after the string literal whose (first) `"` is at `quote`
/// (stringEnd, routes.ts:194). Char offsets.
fn string_end(src: &[char], quote: usize, fence: usize, verbatim: bool, interpolated: bool) -> usize {
    if fence >= 3 {
        let close = find_chars(src, "\"\"\"", quote + fence).map(|at| at + 3).unwrap_or(src.len());
        return close;
    }
    let mut depth = 0;
    let mut k = quote + 1;
    while k < src.len() {
        let ch = src[k];
        if interpolated && ch == '{' {
            if src.get(k + 1) == Some(&'{') && depth == 0 {
                k += 1;
            } else {
                depth += 1;
            }
        } else if interpolated && ch == '}' && depth > 0 {
            depth -= 1;
        } else if depth > 0 {
            // inside an interpolation
        } else if !verbatim && ch == '\\' {
            k += 1;
        } else if ch == '"' {
            if verbatim && src.get(k + 1) == Some(&'"') {
                k += 1;
            } else {
                return k + 1;
            }
        } else if !verbatim && ch == '\n' {
            return k;
        }
        k += 1;
    }
    src.len()
}

/// The `\x` escapes of a regular string literal, unescaped.
fn unescape(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The byte offset of the char index `at` in the text the chars came from.
/// The mask's offsets must be byte offsets into the source text (the route
/// positions read them); chars() gives us char indices, so this converts.
fn chars_byte_at(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map(|(b, _)| b).unwrap_or(text.len())
}

/// Index of the bracket closing the one at `open` in masked code, or the
/// end of the code (closing, routes.ts:218). Byte offsets over ASCII-bracket
/// scanning; the code is a String, so indexing is bytes.
fn closing(code: &str, open: usize) -> usize {
    let bytes = code.as_bytes();
    let mut depth = 0i32;
    for i in open..bytes.len() {
        let c = bytes[i];
        if c == b'(' || c == b'[' || c == b'{' {
            depth += 1;
        } else if c == b')' || c == b']' || c == b'}' {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
    }
    bytes.len()
}

/// The top-level arguments between the brackets at `open` and `close`:
/// positional, and named (`name:` / `Name =`) (args, routes.ts:232).
fn args(code: &str, open: usize, close: usize) -> (Vec<Span>, HashMap<String, Span>) {
    let mut positional = Vec::new();
    let mut named = HashMap::new();
    let mut depth = 0i32;
    let mut from = open + 1;
    let bytes = code.as_bytes();
    let take = |to: usize, from: &mut usize, positional: &mut Vec<Span>, named: &mut HashMap<String, Span>| {
        let mut a = *from;
        while a < to && is_space(bytes[a] as char) {
            a += 1;
        }
        let mut b = to;
        while b > a && is_space(bytes[b - 1] as char) {
            b -= 1;
        }
        if a >= b {
            return;
        }
        let slice = &code[a..b];
        if let Some(name) = arg_name(slice) {
            // The value starts after `name:` / `Name =`.
            let mut v = a + slice.find(&name).unwrap_or(0) + name.len();
            while v < b && is_space(bytes[v] as char) {
                v += 1;
            }
            v += 1; // the `:` or `=` arg_name matched
            while v < b && is_space(bytes[v] as char) {
                v += 1;
            }
            named.insert(name.to_string(), (v, b));
        } else {
            positional.push((a, b));
        }
    };
    for i in open + 1..close {
        let c = bytes[i];
        if c == b'(' || c == b'[' || c == b'{' {
            depth += 1;
        } else if c == b')' || c == b']' || c == b'}' {
            depth -= 1;
        } else if c == b',' && depth == 0 {
            take(i, &mut from, &mut positional, &mut named);
            from = i + 1;
        }
    }
    take(close, &mut from, &mut positional, &mut named);
    (positional, named)
}

/// The `name:` / `Name =` an argument starts with (args' regex), and the
/// rest of the slice after it.
fn arg_name(slice: &str) -> Option<&str> {
    let mut at = 0;
    let bytes = slice.as_bytes();
    while at < bytes.len() && is_space(bytes[at] as char) {
        at += 1;
    }
    let mut end = at;
    while end < bytes.len() && is_word(bytes[end] as char) {
        end += 1;
    }
    if end == at {
        return None;
    }
    let mut k = end;
    while k < bytes.len() && is_space(bytes[k] as char) {
        k += 1;
    }
    if k < bytes.len() && bytes[k] == b':' && bytes.get(k + 1) != Some(&b':') {
        return Some(&slice[at..end]);
    }
    if k < bytes.len() && bytes[k] == b'=' && bytes.get(k + 1) != Some(&b'=') && bytes.get(k + 1) != Some(&b'>') {
        return Some(&slice[at..end]);
    }
    None
}

/// The attributes of the `[…]` sections at `from` (whitespace allowed
/// between), and the offset after them (attributesAt, routes.ts:261).
fn attributes_at(code: &str, from: usize, file: usize) -> (Vec<Attribute>, usize) {
    let mut attributes = Vec::new();
    let mut i = from;
    let bytes = code.as_bytes();
    loop {
        while i < bytes.len() && is_space(bytes[i] as char) {
            i += 1;
        }
        if bytes.get(i) != Some(&b'[') {
            return (attributes, i);
        }
        let close = closing(code, i);
        let section = &code[i + 1..close.min(code.len())];
        // `[return: …]`, `[assembly: …]`: not the declaration's own.
        if !section_target(section) {
            let (positional, _) = args(code, i, close);
            for (a, b) in positional {
                let Some((name, open_off)) = attribute_name(code, a, b) else { continue };
                let (inner_pos, inner_named) = if open_off {
                    let open = a + attribute_call_offset(code, a, b).unwrap_or(0);
                    args(code, open, closing(code, open))
                } else {
                    (Vec::new(), HashMap::new())
                };
                attributes.push(Attribute { name, positional: inner_pos, named: inner_named, file });
            }
        }
        i = close + 1;
    }
}

/// Whether an attribute section carries a `target:` prefix.
fn section_target(section: &str) -> bool {
    let mut at = 0;
    let bytes = section.as_bytes();
    while at < bytes.len() && is_space(bytes[at] as char) {
        at += 1;
    }
    let mut end = at;
    while end < bytes.len() && is_word(bytes[end] as char) {
        end += 1;
    }
    end > at && bytes.get(end) == Some(&b':') && bytes.get(end + 1) != Some(&b':')
}

/// The attribute's `Name` (its last dotted part, `Attribute` dropped) and
/// whether it takes arguments (attributeName with the call open offset).
fn attribute_name(code: &str, a: usize, b: usize) -> Option<(String, bool)> {
    let slice = &code[a..b];
    let mut end = 0;
    let bytes = slice.as_bytes();
    while end < bytes.len() && (is_word(bytes[end] as char) || bytes[end] == b'.') {
        end += 1;
    }
    if end == 0 {
        return None;
    }
    let mut name = slice[..end].to_string();
    let mut open = false;
    let mut k = end;
    while k < bytes.len() && is_space(bytes[k] as char) {
        k += 1;
    }
    // Generic arguments, then the call.
    if bytes.get(k) == Some(&b'<') {
        while k < bytes.len() && bytes[k] != b'>' {
            k += 1;
        }
        k += 1;
        while k < bytes.len() && is_space(bytes[k] as char) {
            k += 1;
        }
    }
    if bytes.get(k) == Some(&b'(') {
        open = true;
    }
    if let Some(at) = name.rfind('.') {
        name = name[at + 1..].to_string();
    }
    if let Some(stripped) = name.strip_suffix("Attribute") {
        name = stripped.to_string();
    }
    Some((name, open))
}

/// The offset of the attribute's `(` inside the positional span, relative
/// to `a`.
fn attribute_call_offset(code: &str, a: usize, b: usize) -> Option<usize> {
    let slice = &code[a..b];
    slice.find('(')
}

/// The attributes and modifiers in front of the declaration keyword at `at`
/// (declarationPrefix, routes.ts:307).
fn declaration_prefix(code: &str, at: usize, file: usize) -> (Vec<Attribute>, HashSet<String>) {
    let mut modifiers = HashSet::new();
    let mut i = at;
    loop {
        let Some(before) = word_before(code, i) else { break };
        if !is_modifier(&before.0) {
            break;
        }
        modifiers.insert(before.0);
        i = before.1;
    }
    // The `[…]` sections right before, walked back to the first of them.
    let mut start = i;
    loop {
        let mut k = start as isize - 1;
        let bytes = code.as_bytes();
        while k >= 0 && is_space(bytes[k as usize] as char) {
            k -= 1;
        }
        if k < 0 || bytes[k as usize] != b']' {
            break;
        }
        let mut depth = 0i32;
        while k >= 0 {
            let c = bytes[k as usize];
            if c == b']' {
                depth += 1;
            } else if c == b'[' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            k -= 1;
        }
        if k < 0 {
            break;
        }
        start = k as usize;
    }
    let (attributes, _) = attributes_at(code, start, file);
    (attributes, modifiers)
}

/// The word ending at `at`, and its start (declarationPrefix's regex).
fn word_before(code: &str, at: usize) -> Option<(String, usize)> {
    let from = at.saturating_sub(40);
    let slice = &code[from..at];
    let mut start = slice.len();
    let bytes = slice.as_bytes();
    while start > 0 && is_word(bytes[start - 1] as char) {
        start -= 1;
    }
    if start == slice.len() {
        return None;
    }
    let word = &slice[start..];
    let mut end = word.len();
    let wb = word.as_bytes();
    while end > 0 && is_space(wb[end - 1] as char) {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    Some((word[..end].to_string(), from + start))
}

/// The members of a class body: its methods, not those of nested types
/// (methodsOf, routes.ts:334).
fn methods_of(code: &str, body: Span, file: usize) -> Vec<Method> {
    let mut methods = Vec::new();
    let mut depth = 0i32;
    let mut from = body.0 + 1;
    let bytes = code.as_bytes();
    let member = |from: usize, to: usize, methods: &mut Vec<Method>| {
        let (attributes, end) = attributes_at(code, from, file);
        let text = &code[end.min(code.len())..to.min(code.len())];
        let tb = text.as_bytes();
        let mut h = 0usize;
        loop {
            let Some(stop) = text[h..].find(['(', '{', '=', ';']) else { return };
            h += stop;
            // A tuple return type: `(int, string) Pair(`.
            let before = text[..h].trim();
            if tb.get(h) == Some(&b'(')
                && before.split_whitespace().all(|w| w.is_empty() || is_modifier(w))
                && h + 1 < text.len()
            {
                h = closing(text, h) + 1;
                continue;
            }
            break;
        }
        let head = &text[..h];
        if tb.get(h) != Some(&b'(') || is_type_keyword_head(head) {
            return;
        }
        let Some(m) = head_name(head) else { return };
        let words: Vec<&str> = head[..m.1].trim().split_whitespace().filter(|w| !w.is_empty()).collect();
        let mut modifiers = HashSet::new();
        for w in &words {
            if is_modifier(w) {
                modifiers.insert(w.to_string());
            }
        }
        // A constructor has no return type.
        if words.len() == modifiers.len() {
            return;
        }
        // The head's first non-space offset: where TS's head regex match
        // starts (`end + m.index`).
        let head_start = head.len() - head.trim_start().len();
        methods.push(Method { name: m.0, modifiers, generic: m.2, attributes, offset: end + head_start, file });
    };
    for i in body.0 + 1..body.1.min(bytes.len()) {
        let c = bytes[i];
        if c == b'{' || c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b'}' || c == b')' || c == b']' {
            depth -= 1;
            if c == b'}' && depth == 0 {
                member(from, i, &mut methods);
                from = i + 1;
            }
        } else if c == b';' && depth == 0 {
            member(from, i, &mut methods);
            from = i + 1;
        }
    }
    methods
}

/// Whether a member head names a type declaration (methodsOf's regex).
fn is_type_keyword_head(head: &str) -> bool {
    ["class", "struct", "interface", "record", "enum", "delegate", "event", "operator"]
        .iter()
        .any(|kw| head.split(|c: char| !is_word(c)).any(|w| w == *kw))
}

/// The method's name at the head's end: `Name<…>?`, with the name's offset
/// and whether it is generic (methodsOf's regex).
fn head_name(head: &str) -> Option<(String, usize, bool)> {
    let bytes = head.as_bytes();
    let mut end = head.len();
    while end > 0 && is_space(bytes[end - 1] as char) {
        end -= 1;
    }
    let mut generic = false;
    if end > 0 && bytes[end - 1] == b'>' {
        // A single nesting level of generic arguments.
        let mut depth = 0i32;
        while end > 0 {
            end -= 1;
            if bytes[end] == b'>' {
                depth += 1;
            } else if bytes[end] == b'<' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
        }
        generic = true;
    }
    let mut start = end;
    while start > 0 && (is_word(bytes[start - 1] as char) || bytes[start - 1] == b'.') {
        start -= 1;
    }
    if start == end {
        return None;
    }
    Some((head[start..end].to_string(), start, generic))
}

/// All class declarations of the code (parseClasses, routes.ts:381).
fn parse_classes(code: &str, index: usize) -> Vec<ClassDecl> {
    let mut classes = Vec::new();
    let bytes = code.as_bytes();
    let mut at = 0usize;
    while let Some(kw) = find_word(bytes, b" class ", at) {
        at = kw + 1;
        let mut i = kw + 6;
        while i < bytes.len() && is_space(bytes[i] as char) {
            i += 1;
        }
        let mut name_start = i;
        while name_start < bytes.len() && is_word(bytes[name_start] as char) {
            name_start += 1;
        }
        if name_start == i {
            continue;
        }
        let name = code[i..name_start].to_string();
        // `where T : class`: a constraint, not a declaration.
        let before = &code[kw.saturating_sub(20)..kw];
        if before.ends_with(':') || before.ends_with(", ") {
            continue;
        }
        let Some(open_rel) = code[name_start..].find('{') else { continue };
        let open = name_start + open_rel;
        let mut header = code[name_start..open].to_string();
        if header.contains(';') {
            continue;
        }
        // A primary constructor's parameters.
        if header.trim_start().starts_with('(') {
            let at_paren = name_start + code[name_start..].find('(').unwrap();
            header = code[closing(code, at_paren) + 1..open].to_string();
        }
        let base = header_base(&header);
        let (attributes, modifiers) = declaration_prefix(code, kw.saturating_sub(1), index);
        let body = (open, closing(code, open));
        let methods = methods_of(code, body, index);
        classes.push(ClassDecl { name, modifiers, generic: header.contains('<'), base, attributes, methods, body });
    }
    classes
}

/// The `where`-trimmed header's first base type, its last dotted part
/// (parseClasses' base regex).
fn header_base(header: &str) -> Option<String> {
    let before_where = header.split("where").next().unwrap_or(header);
    let trimmed = before_where.trim_start();
    let rest = trimmed.strip_prefix(':')?;
    let bytes = rest.as_bytes();
    let mut end = 1;
    while end < bytes.len() && (is_word(bytes[end] as char) || bytes[end] == b'.') {
        end += 1;
    }
    let name = rest[1..end].trim().to_string();
    if name.is_empty() {
        return None;
    }
    Some(name.rsplit('.').next().unwrap_or(&name).to_string())
}

/// The ` class ` keyword at or after `from`, as a byte offset of its start.
fn find_word(bytes: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    (from.max(1)..bytes.len().saturating_sub(needle.len() - 1)).find(|&i| &bytes[i - 1..i + needle.len() - 1] == needle)
}

/// The innermost class whose body holds `offset` (enclosing, routes.ts:430).
fn enclosing<'a>(classes: &'a [ClassDecl], offset: usize) -> Option<&'a ClassDecl> {
    let mut best: Option<&ClassDecl> = None;
    for c in classes {
        if c.body.0 < offset && offset < c.body.1 {
            if best.is_none_or(|b| c.body.0 > b.body.0) {
                best = Some(c);
            }
        }
    }
    best
}

/// Parses one source (parseAspnet, routes.ts:408). `rel` is the path
/// relative to its project folder, `/`-separated; the caller owns the
/// absolute path.
pub(crate) fn parse_aspnet(index: usize, path: &str, rel: &str, text: &str) -> AspnetFile {
    if rel.to_ascii_lowercase().ends_with(".csproj") {
        return AspnetFile { index, path: path.to_string(), rel: rel.to_string(), csproj: true, ..Default::default() };
    }
    if rel.to_ascii_lowercase().ends_with(".cshtml") {
        let page = page_directive(text);
        let model = model_directive(text);
        return AspnetFile {
            index,
            path: path.to_string(),
            rel: rel.to_string(),
            code: text.to_string(),
            page: page.map(|(template, offset)| (template, offset, model)),
            ..Default::default()
        };
    }
    let (code, strings) = mask_csharp(text);
    let classes = parse_classes(&code, index);
    let mut constants = Vec::new();
    let mut at = 0usize;
    while let Some(found) = find_constant(&code, at) {
        let value_end = found.value_start + found.value_len;
        constants.push(Constant {
            cls: enclosing(&classes, found.at).map(|c| c.name.clone()).unwrap_or_default(),
            name: found.name,
            value: (found.value_start, value_end),
        });
        at = value_end + 1;
    }
    AspnetFile {
        index,
        path: path.to_string(),
        rel: rel.to_string(),
        code,
        strings,
        classes,
        constants,
        page: None,
        csproj: false,
    }
}

/// A found `const string X = …;` (parseAspnet's regex).
struct FoundConstant {
    at: usize,
    name: String,
    value_start: usize,
    value_len: usize,
}

fn find_constant(code: &str, from: usize) -> Option<FoundConstant> {
    let bytes = code.as_bytes();
    let mut at = from;
    while at < bytes.len() {
        // Both ` const ` and ` static ` are 7 bytes; the keyword's offset
        // plus 6 lands after the trailing space.
        let Some(kw) = find_word(bytes, b" const ", at).or_else(|| {
            let kw = find_word(bytes, b" static ", at)?;
            find_word(bytes, b" readonly ", kw + 7).map(|_| kw)
        }) else {
            break;
        };
        let mut i = kw + 6;
        while i < bytes.len() && is_space(bytes[i] as char) {
            i += 1;
        }
        if !code[i..].starts_with("string") {
            at = kw + 7;
            continue;
        }
        let mut j = i + 6;
        while j < bytes.len() && is_space(bytes[j] as char) {
            j += 1;
        }
        let mut name_end = j;
        while name_end < bytes.len() && is_word(bytes[name_end] as char) {
            name_end += 1;
        }
        if name_end == j {
            at = kw + 7;
            continue;
        }
        let mut k = name_end;
        while k < bytes.len() && is_space(bytes[k] as char) {
            k += 1;
        }
        if bytes.get(k) != Some(&b'=') {
            at = name_end;
            continue;
        }
        k += 1;
        while k < bytes.len() && is_space(bytes[k] as char) {
            k += 1;
        }
        let Some(semi) = code[k..].find(';') else {
            at = name_end;
            continue;
        };
        return Some(FoundConstant { at: kw, name: code[j..name_end].to_string(), value_start: k, value_len: semi });
    }
    None
}

/// The `@page` directive of a Razor Page: its template ("" without one) and
/// the offset of the `@` (parseAspnet's regex).
fn page_directive(text: &str) -> Option<(String, usize)> {
    for line in text.split('\n') {
        let trimmed = line.trim_start_matches([' ', '\t']);
        let rest = trimmed.strip_prefix("@page")?;
        let rest = rest.trim_start_matches([' ', '\t']);
        let template = rest.strip_prefix('"').and_then(|r| r.split('"').next()).map(str::to_string).unwrap_or_default();
        let offset = text.find(line)? + (line.len() - trimmed.len());
        return Some((template, offset));
    }
    None
}

/// The `@model` directive's type, its last dotted part.
fn model_directive(text: &str) -> String {
    let Some(at) = text.find("@model") else { return String::new() };
    let rest = &text[at + 6..];
    let mut end = 0;
    let bytes = rest.as_bytes();
    while end < bytes.len() && (is_word(bytes[end] as char) || bytes[end] == b'.') {
        end += 1;
    }
    let name = rest[..end].trim();
    name.rsplit('.').next().unwrap_or(name).to_string()
}

// ------------------------------------------------------------------ values

/// The project the routes read from (Project, routes.ts:436): classes
/// merged per partial, the file each attribute and method was read from,
/// and memoized prefix lookups.
struct AspnetProject<'a> {
    files: &'a [AspnetFile],
    /// Each class by name, the parts of a partial class merged.
    classes: HashMap<String, usize>,
    /// Every class once (a partial class merged), with its project scope.
    declared: Vec<(String, ClassDecl)>,
    /// The file index each attribute and method was read from, by its
    /// owning class's path: attributes and methods are cloned into merged
    /// decls, so identity is (class index, member index, is_method).
    file_of: HashMap<(usize, usize, bool), usize>,
    scopes: Vec<String>,
}

impl<'a> AspnetProject<'a> {
    fn new(files: &'a [AspnetFile]) -> Self {
        let mut scopes: Vec<String> = files.iter().filter(|f| f.csproj).map(|f| parent_folder(&f.rel)).collect();
        scopes.sort_by_key(|s| std::cmp::Reverse(s.len()));
        let mut classes: HashMap<String, usize> = HashMap::new();
        let mut declared: Vec<(String, ClassDecl)> = Vec::new();
        let mut file_of: HashMap<(usize, usize, bool), usize> = HashMap::new();
        let mut partials: HashMap<String, usize> = HashMap::new();
        for (file_index, file) in files.iter().enumerate() {
            let scope = scope_of(&scopes, &file.rel);
            for (decl_at, decl) in file.classes.iter().enumerate() {
                for (m_at, method) in decl.methods.iter().enumerate() {
                    file_of.insert((decl_at, m_at, true), file_index);
                    for _ in &method.attributes {}
                }
                for _ in &decl.attributes {}
                let key = format!("{scope}\0{}", decl.name);
                if decl.modifiers.contains("partial") {
                    if let Some(at) = partials.get(&key).copied() {
                        let merged = &mut declared[at].1;
                        for m in &decl.modifiers {
                            merged.modifiers.insert(m.clone());
                        }
                        merged.attributes.extend(decl.attributes.iter().cloned());
                        merged.methods.extend(decl.methods.iter().cloned());
                        if merged.base.is_none() {
                            merged.base = decl.base.clone();
                        }
                        merged.generic |= decl.generic;
                        continue;
                    }
                }
                let mut copy = decl.clone();
                if decl.modifiers.contains("partial") {
                    partials.insert(key, declared.len());
                }
                // The members keep their file: their source indices were
                // recorded above; the copy re-uses the same indices.
                let _ = &mut copy;
                declared.push((scope.clone(), copy));
                classes.insert(decl.name.clone(), declared.len() - 1);
            }
        }
        // The file index of a merged decl's own members: the class's index
        // maps every original member of the first part; later parts' members
        // were appended, and their (decl_at, m_at) refers to the source file
        // the clone came from, so the map holds them per source decl index.
        // A later part's members were pushed with their source indices; the
        // map above only covers each file's own decls, which is exactly the
        // lookup the route reader makes (the attribute's file, in the
        // cloned member).
        Self { files, classes, declared, file_of, scopes }
    }

    /// The file a cloned attribute of decl `class_at`, member `member_at`
    /// was read from.
    fn file_of_member(&self, class_at: usize, member_at: usize) -> usize {
        self.file_of.get(&(class_at, member_at, true)).copied().unwrap_or(0)
    }

    /// The string an expression is: a literal, a constant, or a `+` of
    /// them; None when only known at runtime (Project.value, routes.ts:504).
    fn value(&self, file_index: usize, span: Span, depth: usize) -> Option<String> {
        if depth > 8 {
            return None;
        }
        let file = &self.files[file_index];
        let (a, b) = span;
        let mut parts: Vec<Span> = Vec::new();
        let mut from = a;
        let mut nest = 0i32;
        let bytes = file.code.as_bytes();
        for i in a..b {
            let c = bytes[i];
            if c == b'(' || c == b'[' {
                nest += 1;
            } else if c == b')' || c == b']' {
                nest -= 1;
            } else if c == b'+' && nest == 0 {
                parts.push((from, i));
                from = i + 1;
            }
        }
        parts.push((from, b));
        let mut out = String::new();
        for (mut x, mut y) in parts {
            while x < y && is_space(bytes[x] as char) {
                x += 1;
            }
            while y > x && is_space(bytes[y - 1] as char) {
                y -= 1;
            }
            if let Some(literal) = file.strings.get(&x) {
                if literal.end != y || literal.value.is_none() {
                    return None;
                }
                out += literal.value.as_deref().unwrap_or_default();
                continue;
            }
            let Some((cls, name)) = qualified_name(&file.code[x..y]) else { return None };
            let found = self.constant(file_index, x, cls.as_deref(), &name);
            let Some((f, value)) = found else { return None };
            let value = self.value(f, value, depth + 1)?;
            out += &value;
        }
        Some(out)
    }

    /// A `Class.Name` or `Name` constant: the class's own first, then the
    /// project's, any class when the exact class isn't found
    /// (Project.constant, routes.ts:538).
    fn constant(&self, file_index: usize, at: usize, cls: Option<&str>, name: &str) -> Option<(usize, Span)> {
        let file = &self.files[file_index];
        let own = cls
            .map(str::to_string)
            .or_else(|| enclosing(&file.classes, at).map(|c| c.name.clone()))
            .unwrap_or_default();
        for offset in 0..self.files.len() {
            if let Some(c) = self.files[offset].constants.iter().find(|k| k.name == name && k.cls == own) {
                return Some((offset, c.value));
            }
        }
        // Any class: the project's own constant.
        for offset in 0..self.files.len() {
            if let Some(c) = self.files[offset].constants.iter().find(|k| k.name == name) {
                return Some((offset, c.value));
            }
        }
        None
    }

    /// The class `decl` and its bases among the project's sources, nearest
    /// first (lineage, routes.ts:548): the indices of the project's
    /// declared classes.
    fn lineage(&self, decl: &ClassDecl) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, (_, d)) in self.declared.iter().enumerate() {
            if std::ptr::eq(d, decl) {
                out.push(i);
                break;
            }
        }
        if out.is_empty() {
            return out;
        }
        let mut base = decl.base.clone();
        while let Some(name) = base {
            if out.len() >= 16 {
                break;
            }
            let Some(at) = self.classes.get(&name).copied() else { break };
            if out.contains(&at) {
                break;
            }
            base = self.declared[at].1.base.clone();
            out.push(at);
        }
        out
    }
}

/// The folder of a `/`-separated path.
fn parent_folder(path: &str) -> String {
    match path.rfind('/') {
        Some(at) => path[..at].to_string(),
        None => String::new(),
    }
}

/// The `.csproj` folder a file belongs to; "" when the sources name none
/// (Project.scope).
fn scope_of(scopes: &[String], rel: &str) -> String {
    let normalized = rel.trim_end_matches('/');
    scopes.iter().find(|dir| dir.is_empty() || normalized.starts_with(&format!("{dir}/"))).cloned().unwrap_or_default()
}

/// A `Class.Name` or `Name` expression (Project.value's regex).
fn qualified_name(slice: &str) -> Option<(Option<String>, String)> {
    let trimmed = slice.trim();
    let bytes = trimmed.as_bytes();
    let mut end = 0;
    while end < bytes.len() && (is_word(bytes[end] as char) || bytes[end] == b'.') {
        end += 1;
    }
    if end != trimmed.len() || end == 0 {
        return None;
    }
    let name = trimmed;
    match name.rfind('.') {
        Some(at) => Some((Some(name[..at].to_string()), name[at + 1..].to_string())),
        None => Some((None, name.to_string())),
    }
}

/// Route parameters as `{name}`: `{id:int}`, `{id?}`, `{id=5}`, `{*path}`
/// and `{**path}` become `{id}` / `{path}` (normalizeTemplate, routes.ts:561).
pub fn normalize_template(path: &str) -> String {
    let prefixed = format!("/{path}");
    let mut out = String::new();
    let bytes = prefixed.as_bytes();
    let mut i = 0;
    while i < prefixed.len() {
        if bytes[i] == b'{' && prefixed[i..].starts_with("{{") {
            out.push_str("{{");
            i += 2;
            continue;
        }
        if bytes[i] == b'{' {
            // find matching close, honoring {{ }} escapes loosely
            let mut depth = 1;
            let mut j = i + 1;
            while j < prefixed.len() {
                if prefixed[j..].starts_with("{{") {
                    j += 2;
                    continue;
                }
                if prefixed[j..].starts_with("}}") {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'{' {
                    depth += 1;
                } else if bytes[j] == b'}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j += 1;
            }
            let inner = &prefixed[i + 1..j.min(prefixed.len())];
            let name = inner_param(inner);
            match name {
                Some(n) => {
                    out.push('{');
                    out.push_str(&n);
                    out.push('}');
                }
                None => out.push_str(&prefixed[i..j + 1]),
            }
            i = j + 1;
            continue;
        }
        out.push(prefixed[i..].chars().next().unwrap_or_default());
        i += prefixed[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    // `//` collapse and a trailing `/` after a non-slash.
    while out.contains("//") {
        out = out.replace("//", "/");
    }
    if out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// A parameter's name inside its braces: after `*`/`**`, up to a
/// non-word character.
fn inner_param(inner: &str) -> Option<String> {
    let rest = inner.trim_start_matches('*');
    let mut end = 0;
    let bytes = rest.as_bytes();
    while end < bytes.len() && is_word(bytes[end] as char) {
        end += 1;
    }
    if end == 0 {
        return None;
    }
    Some(rest[..end].to_string())
}

/// A template under a prefix; one starting with `/` or `~/` replaces it
/// (combine, routes.ts:571).
fn combine(prefix: &str, template: &str) -> String {
    if template.starts_with('/') || template.starts_with("~/") {
        return template.trim_start_matches('~').to_string();
    }
    let prefix = prefix.trim_start_matches('~');
    if template.is_empty() {
        return prefix.to_string();
    }
    format!("{}/{template}", prefix.trim_end_matches('/'))
}

/// A group's prefix and a template under it: one `/` between them (join).
fn join(prefix: &str, template: &str) -> String {
    if template.is_empty() {
        return prefix.to_string();
    }
    format!("{}/{}", prefix.trim_end_matches('/'), template.trim_start_matches('/'))
}

const VERBS: [(&str, &str); 7] = [
    ("HttpGet", "GET"),
    ("HttpPost", "POST"),
    ("HttpPut", "PUT"),
    ("HttpDelete", "DELETE"),
    ("HttpPatch", "PATCH"),
    ("HttpHead", "HEAD"),
    ("HttpOptions", "OPTIONS"),
];

fn verb_of(name: &str) -> Option<&'static str> {
    VERBS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// The verbs a `MapMethods` / `[AcceptVerbs]` argument names: string
/// literals, `HttpMethods.Get` (verbsIn, routes.ts:595).
fn verbs_in(file: &AspnetFile, span: Span) -> Vec<String> {
    let mut out = Vec::new();
    for (at, lit) in &file.strings {
        if *at >= span.0 && lit.end <= span.1 {
            if let Some(v) = &lit.value {
                out.push(v.to_uppercase());
            }
        }
    }
    let slice = &file.code[span.0..span.1];
    let mut at = 0;
    while let Some(found) = slice[at..].find("HttpMethods.") {
        let rest = &slice[at + found + "HttpMethods.".len()..];
        let mut end = 0;
        let bytes = rest.as_bytes();
        while end < bytes.len() && is_word(bytes[end] as char) {
            end += 1;
        }
        if end > 0 {
            out.push(rest[..end].to_uppercase());
        }
        at += found + "HttpMethods.".len();
    }
    out
}

/// The string properties of an anonymous object: `new { controller =
/// "Blog", action = "Article" }` (anonymousValues, routes.ts:630).
fn anonymous_values(file: &AspnetFile, span: Span) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let slice = &file.code[span.0..span.1];
    let bytes = slice.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let mut start = i;
        while start < bytes.len() && is_word(bytes[start] as char) {
            start += 1;
        }
        if start > i {
            let mut k = start;
            while k < bytes.len() && is_space(bytes[k] as char) {
                k += 1;
            }
            if bytes.get(k) == Some(&b'=') {
                k += 1;
                while k < bytes.len() && is_space(bytes[k] as char) {
                    k += 1;
                }
                if let Some(lit) = file.strings.get(&(span.0 + k)) {
                    if let Some(v) = &lit.value {
                        out.insert(slice[i..start].to_lowercase(), v.clone());
                    }
                }
            }
        }
        i = start.max(i + 1);
    }
    out
}

/// The app's conventional routes: `MapControllerRoute`,
/// `MapAreaControllerRoute`, `MapDefaultControllerRoute`
/// (conventionalRoutes, routes.ts:640).
struct Conventional {
    pattern: String,
    area: Option<String>,
    /// The project folder whose controllers it routes.
    scope: String,
    defaults: HashMap<String, String>,
}

fn conventional_routes(project: &AspnetProject) -> Vec<Conventional> {
    let mut out = Vec::new();
    for file in project.files {
        let scope = scope_of(&project.scopes, &file.rel);
        for name in ["MapControllerRoute", "MapAreaControllerRoute", "MapDefaultControllerRoute"] {
            let mut at = 0;
            while let Some(found) = find_call(&file.code, name, at) {
                at = found.1;
                if name == "MapDefaultControllerRoute" {
                    out.push(Conventional {
                        pattern: "{controller=Home}/{action=Index}/{id?}".to_string(),
                        area: None,
                        scope: scope.clone(),
                        defaults: HashMap::new(),
                    });
                    continue;
                }
                let area = name == "MapAreaControllerRoute";
                let (positional, named) = args(&file.code, found.0, closing(&file.code, found.0));
                let pattern_arg =
                    named.get("pattern").cloned().or_else(|| positional.get(if area { 2 } else { 1 }).copied());
                let pattern = pattern_arg.and_then(|s| project.value(file.index, s, 0));
                let area_name = if area {
                    let arg = named.get("areaName").cloned().or_else(|| positional.first().copied());
                    arg.and_then(|s| project.value(file.index, s, 0))
                } else {
                    None
                };
                let defaults_arg =
                    named.get("defaults").cloned().or_else(|| positional.get(if area { 3 } else { 2 }).copied());
                let defaults = defaults_arg.map(|s| anonymous_values(file, s)).unwrap_or_default();
                if pattern.is_some() && (!area || area_name.is_some()) {
                    out.push(Conventional {
                        pattern: pattern.unwrap(),
                        area: area_name,
                        scope: scope.clone(),
                        defaults,
                    });
                }
            }
        }
    }
    out
}

/// A `.Name(` call site: the open bracket's offset, and the offset after
/// the name (for the next search).
fn find_call(code: &str, name: &str, from: usize) -> Option<(usize, usize)> {
    let needle = format!(".{name}");
    let mut at = from;
    while let Some(found) = code[at..].find(&needle) {
        let dot = at + found;
        let mut i = dot + needle.len();
        let bytes = code.as_bytes();
        while i < bytes.len() && is_space(bytes[i] as char) {
            i += 1;
        }
        // Generic arguments, then the bracket.
        if bytes.get(i) == Some(&b'<') {
            let mut depth = 0i32;
            while i < bytes.len() {
                if bytes[i] == b'<' {
                    depth += 1;
                } else if bytes[i] == b'>' {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                }
                i += 1;
            }
            while i < bytes.len() && is_space(bytes[i] as char) {
                i += 1;
            }
        }
        if bytes.get(i) == Some(&b'(') {
            return Some((i, dot + 1));
        }
        at = dot + 1;
    }
    None
}

/// Whether a conventional route reaches an action: its project, its area,
/// its controller and action named or defaulted (reaches, routes.ts:666).
fn reaches(c: &Conventional, scope: &str, area: Option<&str>, controller: &str, action: &str) -> bool {
    if c.scope != scope {
        return false;
    }
    let names = |key: &str| pattern_param(&c.pattern, key);
    let same = |a: Option<&String>, b: &str| a.is_some_and(|v| v.eq_ignore_ascii_case(b));
    let area_ok = match area {
        None => c.area.is_none() && !names("area") && !c.defaults.contains_key("area"),
        Some(area) => {
            c.area.as_deref() == Some(area)
                || (c.area.is_none() && (names("area") || same(c.defaults.get("area"), area)))
        }
    };
    area_ok
        && (names("controller") || same(c.defaults.get("controller"), controller))
        && (names("action") || same(c.defaults.get("action"), action))
}

/// Whether a pattern names a `{key…}` parameter (reaches' regex).
fn pattern_param(pattern: &str, key: &str) -> bool {
    let mut at = 0;
    while let Some(found) = pattern[at..].find('{') {
        let rest = &pattern[at + found + 1..];
        let mut k = 0;
        for c in rest.chars() {
            if c == '}' {
                break;
            }
            k += c.len_utf8();
        }
        let inner = &rest[..k];
        let trimmed = inner.trim_start_matches('*');
        if trimmed.len() >= key.len() && trimmed[..key.len()].eq_ignore_ascii_case(key) {
            let after = &trimmed[key.len()..];
            if after.is_empty() || !is_word(after.chars().next().unwrap_or('_')) {
                return true;
            }
        }
        at += found + 1;
    }
    false
}

/// A conventional pattern filled in for one action; None when the pattern
/// doesn't reach it (fillPattern, routes.ts:682).
fn fill_pattern(pattern: &str, values: &HashMap<String, String>) -> Option<String> {
    let mut missing = false;
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = pattern[at..].find('{') {
        let start = at + found;
        out.push_str(&pattern[at..start]);
        let rest = &pattern[start + 1..];
        let close = rest.find('}')?;
        let inner = &rest[..close];
        let name = inner_param(inner).unwrap_or_default().to_lowercase();
        if let Some(v) = values.get(&name) {
            out.push_str(v);
        } else {
            if name == "area" {
                missing = true;
            }
            // An optional, defaulted or catch-all parameter is left out of
            // the URL.
            let leave_out = inner.contains('?') || inner.contains('=') || inner.starts_with('*');
            if !leave_out {
                out.push('{');
                out.push_str(inner);
                out.push('}');
            }
        }
        at = start + close + 2;
    }
    out.push_str(&pattern[at.min(pattern.len())..]);
    (!missing).then_some(out)
}

fn controller_routes(project: &AspnetProject) -> Vec<AspnetRoute> {
    let conventional = conventional_routes(project);
    let mut out = Vec::new();
    for (scope, decl) in &project.declared {
        let lineage_idx = project.lineage(decl);
        let lineage: Vec<&ClassDecl> = lineage_idx.iter().map(|&i| &project.declared[i].1).collect();
        let attrs = |name: &str| -> Vec<&Attribute> {
            for l in &lineage {
                let found: Vec<&Attribute> = l.attributes.iter().filter(|a| a.name == name).collect();
                if !found.is_empty() {
                    return found;
                }
            }
            Vec::new()
        };
        let is_controller = decl.modifiers.contains("public")
            && !decl.modifiers.contains("abstract")
            && !decl.modifiers.contains("static")
            && !decl.generic
            // `[NonController]` is inherited.
            && !lineage.iter().any(|l| l.attributes.iter().any(|a| a.name == "NonController"))
            && (decl.name.ends_with("Controller")
                || lineage.iter().any(|l| {
                    matches!(l.base.as_deref(), Some("Controller") | Some("ControllerBase"))
                        || l.attributes.iter().any(|a| a.name == "ApiController" || a.name == "Controller")
                }));
        if !is_controller {
            continue;
        }
        let controller = decl.name.strip_suffix("Controller").unwrap_or(&decl.name).to_string();
        let value_of = |a: &Attribute, span: Span| project.value(a.file, span, 0);
        let area = attrs("Area")
            .first()
            .and_then(|a| a.positional.first().map(|s| (a.file, *s)))
            .and_then(|(f, s)| project.value(f, s, 0));
        let area_ref = area.as_deref();
        let mut prefixes: Vec<Option<String>> = Vec::new();
        for route in attrs("Route") {
            let arg = route.positional.first().cloned().or_else(|| route.named.get("template").copied());
            prefixes.push(arg.map(|s| value_of(route, s)).unwrap_or(Some(String::new())));
        }
        if prefixes.iter().any(|p| p.is_none()) {
            continue;
        }
        let prefixes: Vec<String> = prefixes.into_iter().map(|p| p.unwrap()).collect();
        // Actions: the public methods of the class and of its bases, an
        // override once.
        let own: HashSet<&str> = decl.methods.iter().map(|m| m.name.as_str()).collect();
        for cls in &lineage {
            for method in &cls.methods {
                if !method.modifiers.contains("public")
                    || method.modifiers.contains("static")
                    || method.modifiers.contains("abstract")
                    || method.generic
                    || method.name == "Dispose"
                    || method.attributes.iter().any(|a| a.name == "NonAction")
                {
                    continue;
                }
                if !std::ptr::eq(*cls, decl) && own.contains(method.name.as_str()) {
                    continue;
                }
                // An override without route attributes keeps those of the
                // method it overrides.
                let routed = |m: &Method| {
                    m.attributes
                        .iter()
                        .any(|a| verb_of(&a.name).is_some() || a.name == "Route" || a.name == "AcceptVerbs")
                };
                let attributes: &[Attribute] = if method.modifiers.contains("override") && !routed(method) {
                    let after = lineage.iter().position(|l| std::ptr::eq(*l, *cls)).map(|at| &lineage[at + 1..]);
                    after
                        .and_then(|rest| {
                            rest.iter()
                                .flat_map(|l| l.methods.iter())
                                .find(|m| m.name == method.name && routed(m))
                                .map(|m| m.attributes.as_slice())
                        })
                        .unwrap_or(method.attributes.as_slice())
                } else {
                    method.attributes.as_slice()
                };
                let action_name_arg = attributes.iter().find(|a| a.name == "ActionName");
                let action = action_name_arg
                    .and_then(|a| a.positional.first().map(|s| (a.file, *s)))
                    .and_then(|(f, s)| project.value(f, s, 0))
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| method.name.trim_end_matches("Async").to_string());
                let tokens = |t: &str| -> String {
                    let mut out = t.to_string();
                    out = replace_ci(&out, "[controller]", &controller);
                    out = replace_ci(&out, "[action]", &action);
                    out = replace_ci(&out, "[area]", area_ref.unwrap_or(""));
                    out.replace("[[", "[").replace("]]", "]")
                };
                // Templates of the action, each with its verbs; verbs of
                // template-less attributes apply to the rest.
                let mut templated: Vec<(String, Option<Vec<String>>)> = Vec::new();
                let mut bare: Vec<String> = Vec::new();
                let mut unknown = false;
                for a in attributes {
                    let verb = verb_of(&a.name);
                    let template_arg = if a.name == "AcceptVerbs" {
                        a.named.get("Route").copied()
                    } else if verb.is_some() || a.name == "Route" {
                        a.positional.first().cloned().or_else(|| a.named.get("template").copied())
                    } else {
                        None
                    };
                    let verbs: Option<Option<Vec<String>>> = if a.name == "AcceptVerbs" {
                        let vs: Vec<String> =
                            a.positional.iter().flat_map(|s| verbs_in(&project.files[a.file], *s)).collect();
                        Some(Some(vs))
                    } else if let Some(v) = verb {
                        Some(Some(vec![v.to_string()]))
                    } else if a.name == "Route" {
                        Some(None)
                    } else {
                        None
                    };
                    let Some(verbs) = verbs else { continue };
                    let Some(template_arg) = template_arg else {
                        bare.extend(verbs.unwrap_or_default());
                        continue;
                    };
                    match value_of(a, template_arg) {
                        None => unknown = true,
                        Some(template) => templated.push((template, verbs)),
                    }
                }
                // `[HttpGet("a")] [HttpPost]`: the template-less verb routes
                // the class's template.
                if !templated.is_empty()
                    && !bare.is_empty()
                    && !prefixes.is_empty()
                    && !templated.iter().any(|t| t.1.is_none())
                {
                    templated.push((String::new(), Some(bare.clone())));
                }
                let methods = |verbs: &Option<Vec<String>>| -> Vec<String> {
                    match verbs {
                        Some(vs) if !vs.is_empty() => vs.clone(),
                        _ => {
                            if bare.is_empty() {
                                vec!["*".to_string()]
                            } else {
                                bare.clone()
                            }
                        }
                    }
                };
                if unknown {
                    continue;
                }
                let mut urls: Vec<(String, Vec<String>)> = Vec::new();
                if !templated.is_empty() || !prefixes.is_empty() {
                    let entries: Vec<(String, Option<Vec<String>>)> =
                        if templated.is_empty() { vec![(String::new(), None)] } else { templated.clone() };
                    for (template, verbs) in entries {
                        let empty = String::new();
                        let list: Vec<&String> =
                            if prefixes.is_empty() { vec![&empty] } else { prefixes.iter().collect() };
                        for prefix in list {
                            urls.push((tokens(&combine(prefix, &template)), methods(&verbs)));
                        }
                    }
                } else {
                    // The first of the project's patterns that reaches the
                    // action.
                    let route = conventional.iter().find(|c| reaches(c, scope, area_ref, &controller, &action));
                    let mut values = HashMap::new();
                    values.insert("controller".to_string(), controller.clone());
                    values.insert("action".to_string(), action.clone());
                    if let Some(area) = &area {
                        values.insert("area".to_string(), area.clone());
                    }
                    if let Some(filled) = route.and_then(|r| fill_pattern(&r.pattern, &values)) {
                        urls.push((filled, methods(&None)));
                    }
                }
                let (line, col) = position(&project.files[method.file].code, method.offset);
                for (url, verbs) in urls {
                    for verb in verbs {
                        out.push(AspnetRoute {
                            method: verb,
                            url: normalize_template(&url),
                            controller: decl.name.clone(),
                            handler: method.name.clone(),
                            rel: project.files[method.file].rel.clone(),
                            path: project.files[method.file].path.clone(),
                            line,
                            col,
                        });
                    }
                }
            }
        }
    }
    out
}

/// Case-insensitive literal replace (the tokens' `/gi` replaces).
fn replace_ci(text: &str, from: &str, to: &str) -> String {
    let lower = text.to_lowercase();
    let from_lower = from.to_lowercase();
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = lower[at..].find(&from_lower) {
        out.push_str(&text[at..at + found]);
        out.push_str(to);
        at += found + from.len();
    }
    out.push_str(&text[at..]);
    out
}

const MAP_VERBS: [(&str, &str); 5] =
    [("MapGet", "GET"), ("MapPost", "POST"), ("MapPut", "PUT"), ("MapDelete", "DELETE"), ("MapPatch", "PATCH")];

/// The receiver of the member access whose `.` is at `dot`
/// (receiverStart, routes.ts:848): the start offset, or None when it is
/// not a plain chain.
fn receiver_start(code: &str, dot: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    let mut i = dot as isize;
    loop {
        let mut k = i - 1;
        if k >= 0 && bytes[k as usize] == b'?' {
            k -= 1;
        }
        while k >= 0 && is_space(bytes[k as usize] as char) {
            k -= 1;
        }
        // A call's or an indexer's arguments, then generic arguments, then
        // the name.
        while k >= 0 && matches!(bytes[k as usize], b')' | b']' | b'!') {
            if bytes[k as usize] == b'!' {
                k -= 1;
                continue;
            }
            let close = if bytes[k as usize] == b')' { b'(' } else { b'[' };
            let mut depth = 0i32;
            while k >= 0 {
                let c = bytes[k as usize];
                if c == b')' || c == b']' {
                    depth += 1;
                } else if c == b'(' || c == b'[' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                k -= 1;
            }
            if k < 0 || bytes[k as usize] != close {
                return None;
            }
            k -= 1;
            while k >= 0 && is_space(bytes[k as usize] as char) {
                k -= 1;
            }
        }
        if k >= 0 && bytes[k as usize] == b'>' {
            let open = code[..k as usize].rfind('<')?;
            k = open as isize - 1;
        }
        let mut start = k + 1;
        while start > 0 && is_word(bytes[start as usize - 1] as char) {
            start -= 1;
        }
        if start as isize > k {
            return None;
        }
        let mut before = start as isize - 1;
        while before >= 0 && is_space(bytes[before as usize] as char) {
            before -= 1;
        }
        if before < 0 || bytes[before as usize] != b'.' {
            return Some(start as usize);
        }
        i = before;
    }
}

/// The calls of a chain `root.A(…).B(…)`: its root name, and each call's
/// name and argument span (chain, routes.ts:886).
fn chain(code: &str, span: Span) -> Option<(String, Vec<(String, usize)>)> {
    let slice = &code[span.0..span.1];
    let trimmed = slice.trim_start();
    let root_end = trimmed.find(|c: char| !is_word(c)).unwrap_or(trimmed.len());
    let root = trimmed[..root_end].to_string();
    let mut calls = Vec::new();
    let mut i = span.0 + (slice.len() - trimmed.len()) + root_end;
    let bytes = code.as_bytes();
    while i < span.1 {
        while i < span.1 && (is_space(bytes[i] as char) || bytes[i] == b'!') {
            i += 1;
        }
        if i >= span.1 {
            break;
        }
        // `.Name<…>?(`
        if bytes[i] != b'.' {
            return None;
        }
        let Some(after) = step_call(code, i, span.1) else { return None };
        if let Some((name, open)) = after {
            calls.push((name, open));
            i = closing(code, open) + 1;
        } else {
            i += 1;
        }
    }
    Some((root, calls))
}

/// The `.Name<…>?(` at `i`: the call's name and open offset when it takes
/// arguments, else the step's length.
fn step_call(code: &str, i: usize, end: usize) -> Option<Option<(String, usize)>> {
    let bytes = code.as_bytes();
    let mut at = i + 1;
    if at < end && bytes[at] == b'?' {
        at += 1;
    }
    while at < end && is_space(bytes[at] as char) {
        at += 1;
    }
    let mut name_end = at;
    while name_end < end && is_word(bytes[name_end] as char) {
        name_end += 1;
    }
    if name_end == at {
        return None;
    }
    let name = code[at..name_end].to_string();
    let mut k = name_end;
    while k < end && is_space(bytes[k] as char) {
        k += 1;
    }
    if k < end && bytes[k] == b'<' {
        let mut depth = 0i32;
        while k < end {
            if bytes[k] == b'<' {
                depth += 1;
            } else if bytes[k] == b'>' {
                depth -= 1;
                if depth == 0 {
                    k += 1;
                    break;
                }
            }
            k += 1;
        }
        while k < end && is_space(bytes[k] as char) {
            k += 1;
        }
    }
    if k < end && bytes[k] == b'(' { Some(Some((name, k))) } else { Some(None) }
}

/// The route prefixes of a builder expression (prefixesOf,
/// routes.ts:913): each `MapGroup` of the chain under the root's own
/// prefixes. None entries are prefixes only known at runtime.
fn prefixes_of(
    project: &AspnetProject,
    file_index: usize,
    span: Span,
    depth: usize,
    before: usize,
    memo: &mut HashMap<String, Vec<Option<String>>>,
) -> Vec<Option<String>> {
    let key = format!("{file_index}\0{}\0{}\0{before}", span.0, span.1);
    if let Some(found) = memo.get(&key) {
        return found.clone();
    }
    let file = &project.files[file_index];
    let parsed = chain(&file.code, span);
    let mut prefixes: Vec<Option<String>> = vec![None];
    if let Some((root, calls)) = parsed {
        if depth <= 8 {
            prefixes = root_prefixes(project, file_index, &root, before, depth, memo);
            for (name, open) in calls {
                if name != "MapGroup" {
                    continue;
                }
                let (positional, _) = args(&file.code, open, closing(&file.code, open));
                let value = positional.first().and_then(|s| project.value(file_index, *s, 0));
                prefixes = prefixes
                    .into_iter()
                    .map(|p| match (p, &value) {
                        (Some(p), Some(v)) => Some(join(&p, v)),
                        _ => None,
                    })
                    .collect();
            }
        }
    }
    memo.insert(key, prefixes.clone());
    prefixes
}

const STATEMENTS: [&str; 11] =
    ["if", "while", "for", "foreach", "switch", "using", "lock", "catch", "fixed", "return", "when"];

/// The root's own prefixes: the latest assignment before `before`, or the
/// argument a method's callers pass for the parameter it is
/// (rootPrefixes, routes.ts:946).
fn root_prefixes(
    project: &AspnetProject,
    file_index: usize,
    root: &str,
    before: usize,
    depth: usize,
    memo: &mut HashMap<String, Vec<Option<String>>>,
) -> Vec<Option<String>> {
    let file = &project.files[file_index];
    let code = &file.code;
    let bytes = code.as_bytes();
    // The latest assignment before `before`.
    let mut assignment: Option<(usize, usize)> = None;
    let mut at = 0usize;
    while let Some(found) = code[at..].find(root) {
        let word_at = at + found;
        at = word_at + 1;
        if word_at >= before {
            break;
        }
        let is_word_before = word_at > 0 && is_word(bytes[word_at - 1] as char);
        if is_word_before {
            continue;
        }
        let mut k = word_at + root.len();
        while k < bytes.len() && is_space(bytes[k] as char) {
            k += 1;
        }
        if bytes.get(k) != Some(&b'=') || bytes.get(k + 1) == Some(&b'=') || bytes.get(k + 1) == Some(&b'>') {
            continue;
        }
        k += 1;
        while k < bytes.len() && is_space(bytes[k] as char) {
            k += 1;
        }
        assignment = Some((word_at, k));
    }
    if let Some((assign_at, from)) = assignment {
        let mut end = from;
        let mut nest = 0i32;
        while end < bytes.len() {
            let c = bytes[end];
            if c == b'(' || c == b'[' || c == b'{' {
                nest += 1;
            } else if c == b')' || c == b']' || c == b'}' {
                nest -= 1;
            } else if c == b';' && nest == 0 {
                break;
            }
            if nest < 0 {
                break;
            }
            end += 1;
        }
        return prefixes_of(project, file_index, (from, end), depth + 1, assign_at, memo);
    }
    // A parameter of the latest method declared before: what its callers
    // pass for it.
    let mut declared: Option<(String, usize, usize, String, bool)> = None;
    let mut at = 0usize;
    while let Some((name, params_at, open, close, brace_at)) = next_declaration(code, at) {
        at = brace_at.max(open + 1);
        if brace_at >= before || STATEMENTS.contains(&name.as_str()) {
            continue;
        }
        let params = &code[params_at..close];
        let split: Vec<&str> = params.split(',').map(|p| p.split('=').next().unwrap_or(p).trim()).collect();
        let Some(index) = split.iter().position(|p| {
            p.ends_with(root) && (p.len() == root.len() || is_space(p.as_bytes()[p.len() - root.len() - 1] as char))
        }) else {
            continue;
        };
        let param = split[index].to_string();
        let extension = param.starts_with("this ");
        declared = Some((name, index, brace_at, param, extension));
    }
    let Some((name, index, declared_at, param, extension)) = declared else { return vec![Some(String::new())] };
    let mut out: Vec<Option<String>> = Vec::new();
    for (other_index, other) in project.files.iter().enumerate() {
        let mut at = 0usize;
        while let Some((call_name, open)) = find_method_call(&other.code, &name, at) {
            at = open + 1;
            let _ = call_name;
            if other_index == file_index && open == declared_at {
                continue;
            }
            if extension {
                // `receiver.Name(…)`: the receiver is the `this` argument.
                let mut dot = open as isize - 1;
                let bytes = other.code.as_bytes();
                while dot >= 0 && is_space(bytes[dot as usize] as char) {
                    dot -= 1;
                }
                if dot < 0 || bytes[dot as usize] != b'.' {
                    continue;
                }
                if let Some(start) = receiver_start(&other.code, dot as usize) {
                    out.extend(prefixes_of(project, other_index, (start, dot as usize), depth + 1, start, memo));
                }
            } else {
                let (positional, _) = args(&other.code, open, closing(&other.code, open));
                if let Some(arg) = positional.get(index) {
                    out.extend(prefixes_of(project, other_index, *arg, depth + 1, arg.0, memo));
                }
            }
        }
    }
    if !out.is_empty() {
        out.sort();
        out.dedup();
        return out;
    }
    // Not called from the sources: the framework passes the app
    // (`Configure(WebApplication app)`), not a group.
    if param.contains("RouteGroupBuilder") { vec![None] } else { vec![Some(String::new())] }
}

/// The next `Name(…) {` / `Name(…) =>` / `Name(…) where` declaration after
/// `from`: the name, the parameters' span, and the offset the caller
/// resumes from.
fn next_declaration(code: &str, from: usize) -> Option<(String, usize, usize, usize, usize)> {
    let bytes = code.as_bytes();
    let mut at = from;
    while at < bytes.len() {
        let Some(open_rel) = code[at..].find('(') else { break };
        let open = at + open_rel;
        let close = closing(code, open);
        // The word right before the bracket.
        let mut name_end = open;
        while name_end > 0 && is_space(bytes[name_end - 1] as char) {
            name_end -= 1;
        }
        let mut name_start = name_end;
        while name_start > 0 && is_word(bytes[name_start - 1] as char) {
            name_start -= 1;
        }
        if name_start < name_end {
            let name = code[name_start..name_end].to_string();
            // Generic arguments between the name and the bracket.
            if code[name_end..open].contains('<') {
                // keep it: the declaration regex allows `<…>` before `(`
            }
            let after = close + 1;
            let rest = &code[after..];
            let trimmed = rest.trim_start();
            if trimmed.starts_with('{') || trimmed.starts_with("=>") || trimmed.starts_with("where") {
                let brace_at = after + (rest.len() - trimmed.len());
                return Some((name, open + 1, open, close, brace_at));
            }
        }
        at = close + 1;
    }
    None
}

/// A `name(` call site in the code (Project.calls' regex): the open
/// bracket's offset.
fn find_method_call(code: &str, name: &str, from: usize) -> Option<(String, usize)> {
    let bytes = code.as_bytes();
    let mut at = from;
    while let Some(found) = code[at..].find(name) {
        let word_at = at + found;
        at = word_at + 1;
        if word_at > 0 && is_word(bytes[word_at - 1] as char) {
            continue;
        }
        let mut k = word_at + name.len();
        while k < bytes.len() && is_space(bytes[k] as char) {
            k += 1;
        }
        if k < bytes.len() && bytes[k] == b'<' {
            let mut depth = 0i32;
            while k < bytes.len() {
                if bytes[k] == b'<' {
                    depth += 1;
                } else if bytes[k] == b'>' {
                    depth -= 1;
                    if depth == 0 {
                        k += 1;
                        break;
                    }
                }
                k += 1;
            }
            while k < bytes.len() && is_space(bytes[k] as char) {
                k += 1;
            }
        }
        if k < bytes.len() && bytes[k] == b'(' {
            return Some((name.to_string(), k));
        }
    }
    None
}

fn minimal_api_routes(
    project: &AspnetProject,
    file_index: usize,
    memo: &mut HashMap<String, Vec<Option<String>>>,
) -> Vec<AspnetRoute> {
    let file = &project.files[file_index];
    let code = &file.code;
    let mut out = Vec::new();
    for (map_name, map_verb) in MAP_VERBS {
        let mut at = 0usize;
        while let Some((open, after_name)) = find_call(code, map_name, at) {
            at = after_name;
            let name_at = open.saturating_sub(map_name.len() + 1);
            let (positional, named) = args(code, open, closing(code, open));
            let pattern_arg = named.get("pattern").cloned().or_else(|| positional.first().copied());
            let Some(pattern) = pattern_arg.and_then(|s| project.value(file_index, s, 0)) else { continue };
            let handler_arg = named.get("handler").cloned().or_else(|| positional.get(1).copied());
            let group = handler_arg.and_then(|s| qualified_name(&code[s.0..s.1]));
            let start = receiver_start(code, open.saturating_sub(map_name.len() + 1));
            let prefixes: Vec<Option<String>> = match start {
                Some(start) => prefixes_of(project, file_index, (start, name_at), 0, start, memo),
                None => vec![Some(String::new())],
            };
            let (line, col) = position(&project.files[file_index].code, name_at + 1);
            for prefix in prefixes {
                let Some(prefix) = prefix else { continue };
                out.push(AspnetRoute {
                    method: map_verb.to_string(),
                    url: normalize_template(&join(&prefix, &pattern)),
                    controller: group
                        .as_ref()
                        .and_then(|(c, _)| {
                            c.as_deref().and_then(|c| Some(c.rsplit('.').next().unwrap_or(c).to_string()))
                        })
                        .or_else(|| enclosing(&file.classes, open).map(|c| c.name.clone()))
                        .unwrap_or_else(|| "Program".to_string()),
                    handler: group.as_ref().map(|(_, n)| n.clone()).unwrap_or_default(),
                    rel: file.rel.clone(),
                    path: file.path.clone(),
                    line,
                    col,
                });
            }
        }
    }
    // MapMethods: its verbs read from the second argument.
    let mut at = 0usize;
    while let Some((open, after_name)) = find_call(code, "MapMethods", at) {
        at = after_name;
        let (positional, named) = args(code, open, closing(code, open));
        let pattern_arg = named.get("pattern").cloned().or_else(|| positional.first().copied());
        let Some(pattern) = pattern_arg.and_then(|s| project.value(file_index, s, 0)) else { continue };
        let verbs_arg = named.get("httpMethods").cloned().or_else(|| positional.get(1).copied());
        let verbs: Vec<String> = verbs_arg.map(|s| verbs_in(file, s)).unwrap_or_default();
        let handler_arg = named.get("handler").cloned().or_else(|| positional.get(2).copied());
        let group = handler_arg.and_then(|s| qualified_name(&code[s.0..s.1]));
        let start = receiver_start(code, open.saturating_sub("MapMethods".len() + 1));
        let prefixes: Vec<Option<String>> = match start {
            Some(start) => {
                prefixes_of(project, file_index, (start, open.saturating_sub("MapMethods".len() + 1)), 0, start, memo)
            }
            None => vec![Some(String::new())],
        };
        let (line, col) = position(&project.files[file_index].code, open.saturating_sub("MapMethods".len() + 1));
        for prefix in prefixes {
            let Some(prefix) = prefix else { continue };
            for verb in &verbs {
                out.push(AspnetRoute {
                    method: verb.clone(),
                    url: normalize_template(&join(&prefix, &pattern)),
                    controller: group
                        .as_ref()
                        .and_then(|(c, _)| {
                            c.as_deref().and_then(|c| Some(c.rsplit('.').next().unwrap_or(c).to_string()))
                        })
                        .or_else(|| enclosing(&file.classes, open).map(|c| c.name.clone()))
                        .unwrap_or_else(|| "Program".to_string()),
                    handler: group.as_ref().map(|(_, n)| n.clone()).unwrap_or_default(),
                    rel: file.rel.clone(),
                    path: file.path.clone(),
                    line,
                    col,
                });
            }
        }
    }
    out
}

/// A Razor Page's route (pageRoutes, routes.ts:1042): its path under
/// `Pages` (under `/area` in `Areas/<area>/Pages`), `Index` its folder's.
fn page_routes(file: &AspnetFile) -> Vec<AspnetRoute> {
    let Some((template, offset, model)) = &file.page else { return Vec::new() };
    let rel = file.rel.replace('\\', "/");
    let lower = rel.to_lowercase();
    let Some(pages_at) = find_folder(&lower, "pages/") else { return Vec::new() };
    let area = (pages_at > 0)
        .then(|| lower[..pages_at - 1].rsplit('/').next().map(str::to_string))
        .flatten()
        .filter(|_| lower[..pages_at].starts_with("areas/"));
    let after = &rel[pages_at + "pages/".len()..rel.len() - ".cshtml".len()];
    if after.is_empty() || after.split('/').any(|part| part.starts_with('_')) {
        return Vec::new();
    }
    let mut base = String::new();
    if let Some(area) = &area {
        base.push('/');
        base.push_str(area);
    }
    base.push('/');
    base.push_str(after);
    let base_trimmed = base.trim_end_matches("/Index").to_string();
    let base = if base_trimmed.is_empty() { "/".to_string() } else { base_trimmed };
    let name = after.rsplit('/').next().unwrap_or(after);
    let (line, col) = position(&file.code, *offset);
    vec![AspnetRoute {
        method: "GET".to_string(),
        url: normalize_template(&combine(&base, template)),
        controller: if model.is_empty() { format!("{name}Model") } else { model.clone() },
        handler: String::new(),
        rel: file.rel.clone(),
        path: file.path.clone(),
        line,
        col,
    }]
}

/// The offset of `folder/` in the lower-cased rel path.
fn find_folder(lower: &str, folder: &str) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = lower[at..].find(folder) {
        let start = at + found;
        if start == 0 || lower.as_bytes()[start - 1] == b'/' {
            return Some(start);
        }
        at = start + 1;
    }
    None
}

/// Every ASP.NET Core route of the sources (aspnetRoutes, routes.ts:611).
/// `parse_aspnet` made the files; each carries its own masked code.
pub(crate) fn aspnet_routes(files: &[AspnetFile]) -> Vec<AspnetRoute> {
    let mut memo = HashMap::new();
    let project = AspnetProject::new(files);
    let mut out = controller_routes(&project);
    for file_index in 0..files.len() {
        out.extend(minimal_api_routes(&project, file_index, &mut memo));
        out.extend(page_routes(&files[file_index]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routes_of(rels: &[(&str, &str)]) -> Vec<AspnetRoute> {
        let files: Vec<AspnetFile> =
            rels.iter().enumerate().map(|(i, (rel, text))| parse_aspnet(i, rel, rel, text)).collect();
        aspnet_routes(&files)
    }

    /// A controller's attribute route with the `[controller]` token
    /// (aspnet.test.ts's controller cases).
    #[test]
    fn attribute_route_with_controller_token() {
        let routes = routes_of(&[(
            "Controllers/TodoController.cs",
            "[ApiController]\n[Route(\"api/[controller]\")]\npublic class TodoController {\n  [HttpGet]\n  public IActionResult List() => Ok();\n}",
        )]);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].url, "/api/Todo");
        assert_eq!(routes[0].controller, "TodoController");
        assert_eq!(routes[0].handler, "List");
        assert_eq!((routes[0].line, routes[0].col), (4, 2));
    }

    /// A Minimal API with a MapGroup prefix chain.
    #[test]
    fn minimal_api_under_map_group() {
        let routes = routes_of(&[(
            "Program.cs",
            "var api = app.MapGroup(\"/api\");\napi.MapGet(\"/users\", GetUsers);\nstatic string[] GetUsers() => [];\n",
        )]);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].url, "/api/users");
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].controller, "Program");
        assert_eq!(routes[0].handler, "GetUsers");
    }

    /// A Razor Page's route: its folder path, `Index` the folder's.
    #[test]
    fn razor_page_route() {
        let routes = routes_of(&[("Pages/Admin/Index.cshtml", "@page\n@model IndexModel\n<h1>Home</h1>")]);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].url, "/Admin");
        assert_eq!(routes[0].controller, "IndexModel");
        assert_eq!(routes[0].handler, "");
    }

    /// A conventionally routed controller: the app's
    /// `MapControllerRoute` pattern filled in.
    #[test]
    fn conventional_route_pattern_fills() {
        let routes = routes_of(&[
            (
                "Program.cs",
                "app.MapControllerRoute(name: \"default\", pattern: \"{controller=Home}/{action=Index}/{id?}\");\n",
            ),
            (
                "Controllers/HomeController.cs",
                "public class HomeController : Controller {\n  public IActionResult Index() => Ok();\n}",
            ),
        ]);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].url, "/Home/Index");
        assert_eq!(routes[0].method, "*");
        assert_eq!(routes[0].handler, "Index");
    }

    /// Route parameters normalize: `{id:int}`, `{id?}`, `{*path}`.
    #[test]
    fn template_parameters_normalize() {
        assert_eq!(normalize_template("api/{id:int}"), "/api/{id}");
        assert_eq!(normalize_template("api/{id?}"), "/api/{id}");
        assert_eq!(normalize_template("files/{*path}"), "/files/{path}");
        assert_eq!(normalize_template("a//b/"), "/a/b");
    }

    /// A route only known at runtime (an interpolated template) is left
    /// out.
    #[test]
    fn interpolated_template_left_out() {
        let routes = routes_of(&[(
            "Controllers/DynController.cs",
            "[ApiController]\n[Route($\"api/{name}\")]\npublic class DynController {\n  [HttpGet(\"x\")]\n  public IActionResult X() => Ok();\n}",
        )]);
        assert!(routes.is_empty());
    }

    /// A template of literals and constants, `+`-joined.
    #[test]
    fn constant_template_parts_join() {
        let routes = routes_of(&[(
            "Controllers/CtlController.cs",
            "public class Base { const string V1 = \"/v1\"; }\npublic class CtlController : Base {\n  [HttpGet(V1 + \"/items\")]\n  public IActionResult Items() => Ok();\n}",
        )]);
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].url, "/v1/items");
    }

    /// The mask blanks comments so brackets inside them don't count.
    #[test]
    fn comments_and_strings_are_masked() {
        let routes = routes_of(&[(
            "Controllers/CController.cs",
            "// [HttpGet]\npublic class CController {\n  public IActionResult Index() => Ok();\n}",
        )]);
        assert!(routes.is_empty());
    }
}
