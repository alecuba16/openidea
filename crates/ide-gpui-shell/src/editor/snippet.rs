//! LSP snippet syntax expanded to plain text, shell-local (plan §0 ruling).
//! Grammar mirrors the TS parser in `src/editor/lsp/snippet.ts`: `$1`,
//! `${1}`, `${1:default}` (nestable), `${1|a,b|}`, `$0`, transforms
//! `${1/re/fmt/}` (skipped), `$VAR`, `${VAR:default}` and the backslash
//! escapes for `$ } \ , |`. Tab stops are DROPPED: every field contributes
//! its default text and the result is plain text the kit inserts verbatim.
//! Linked tab-stop editing is parked for wave-7.

#[derive(Debug, PartialEq)]
enum Node {
    Text(String),
    Tab { children: Option<Vec<Node>> },
    Choice { options: Vec<String> },
    Var { name: String, children: Option<Vec<Node>> },
}

struct Parser<'a> {
    src: &'a [u8],
    text: &'a str,
    i: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self { src: text.as_bytes(), text, i: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.i).copied()
    }

    fn read_int(&mut self) -> Option<u32> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.i == start {
            return None;
        }
        self.text[start..self.i].parse().ok()
    }

    fn read_name(&mut self) -> Option<&'a str> {
        let start = self.i;
        let ok = |c: Option<u8>| c.is_some_and(|c| c == b'_' || c.is_ascii_alphabetic());
        let cont = |c: Option<u8>| c.is_some_and(|c| c == b'_' || c.is_ascii_alphanumeric());
        if !ok(self.peek()) {
            return None;
        }
        while cont(self.peek()) {
            self.i += 1;
        }
        Some(&self.text[start..self.i])
    }

    /// Skips a `/regex/format/options}` transform, leaving `i` after the
    /// closing brace. Port of the TS `skipTransform`.
    fn skip_transform(&mut self) -> bool {
        self.i += 1; // leading slash
        let mut segment = 0u8; // 0 regex, 1 format, 2 options
        let mut depth = 0usize;
        while let Some(c) = self.peek() {
            match c {
                b'\\' => self.i += 2,
                b'/' if segment < 2 && depth == 0 => {
                    segment += 1;
                    self.i += 1;
                }
                b'{' if segment == 1 => {
                    depth += 1;
                    self.i += 1;
                }
                b'}' if segment == 1 && depth > 0 => {
                    depth -= 1;
                    self.i += 1;
                }
                b'}' if segment == 2 => {
                    self.i += 1;
                    return true;
                }
                _ => self.i += 1,
            }
        }
        false
    }

    fn parse_dollar(&mut self) -> Option<Node> {
        let start = self.i;
        self.i += 1; // $
        if self.peek() != Some(b'{') {
            if self.read_int().is_some() {
                return Some(Node::Tab { children: None });
            }
            if let Some(name) = self.read_name() {
                return Some(Node::Var { name: name.into(), children: None });
            }
            self.i = start;
            return None;
        }
        self.i += 1; // {
        let fail = |p: &mut Self| {
            p.i = start;
            None
        };
        if self.read_int().is_some() {
            return match self.peek() {
                Some(b'}') => {
                    self.i += 1;
                    Some(Node::Tab { children: None })
                }
                Some(b':') => {
                    self.i += 1;
                    let children = self.parse_seq(true);
                    if self.peek() != Some(b'}') {
                        return fail(self);
                    }
                    self.i += 1;
                    Some(Node::Tab { children: Some(children) })
                }
                Some(b'|') => {
                    self.i += 1;
                    let Some(options) = self.read_choices() else {
                        return fail(self);
                    };
                    Some(Node::Choice { options })
                }
                Some(b'/') if self.skip_transform() => Some(Node::Tab { children: None }),
                _ => fail(self),
            };
        }
        let Some(name) = self.read_name() else {
            return fail(self);
        };
        let name = name.into();
        match self.peek() {
            Some(b'}') => {
                self.i += 1;
                Some(Node::Var { name, children: None })
            }
            Some(b':') => {
                self.i += 1;
                let children = self.parse_seq(true);
                if self.peek() != Some(b'}') {
                    return fail(self);
                }
                self.i += 1;
                Some(Node::Var { name, children: Some(children) })
            }
            Some(b'/') if self.skip_transform() => Some(Node::Var { name, children: None }),
            _ => fail(self),
        }
    }

    /// `${n|a,b|}` options, `i` left after `|}`. Escapes for `$ } \ , |`.
    fn read_choices(&mut self) -> Option<Vec<String>> {
        let mut options = Vec::new();
        let mut cur = String::new();
        while let Some(c) = self.peek() {
            match c {
                b'\\' => {
                    let esc = self.src.get(self.i + 1).copied()?;
                    if b"$}\\,|".contains(&esc) {
                        cur.push(esc as char);
                        self.i += 2;
                    } else {
                        cur.push('\\');
                        self.i += 1;
                    }
                }
                b',' => {
                    options.push(std::mem::take(&mut cur));
                    self.i += 1;
                }
                b'|' if self.src.get(self.i + 1) == Some(&b'}') => {
                    options.push(cur);
                    self.i += 2;
                    return Some(options);
                }
                _ => {
                    // UTF-8 safe: copy the whole char.
                    let ch = self.text[self.i..].chars().next()?;
                    cur.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
        None
    }

    fn parse_seq(&mut self, inside: bool) -> Vec<Node> {
        let mut out = Vec::new();
        let mut text = String::new();
        while self.i < self.src.len() {
            let c = self.src[self.i];
            if c == b'\\' {
                if matches!(self.src.get(self.i + 1).copied(), Some(e) if b"$}\\".contains(&e)) {
                    text.push(self.src[self.i + 1] as char);
                    self.i += 2;
                    continue;
                }
            }
            if inside && c == b'}' {
                break;
            }
            if c == b'$' {
                if let Some(node) = self.parse_dollar() {
                    if !text.is_empty() {
                        out.push(Node::Text(std::mem::take(&mut text)));
                    }
                    out.push(node);
                    continue;
                }
            }
            // UTF-8 safe: copy the whole char.
            let ch = self.text[self.i..].chars().next().unwrap();
            text.push(ch);
            self.i += ch.len_utf8();
        }
        if !text.is_empty() {
            out.push(Node::Text(text));
        }
        out
    }
}

fn parse(src: &str) -> Vec<Node> {
    Parser::new(src).parse_seq(false)
}

/// Plain text of nodes: nested fields contribute their default text, a
/// choice its first option, an unset variable its children or its name.
fn flatten(nodes: &[Node], vars: &SnippetVariables) -> String {
    let mut out = String::new();
    for n in nodes {
        match n {
            Node::Text(v) => out.push_str(v),
            Node::Tab { children, .. } => {
                if let Some(children) = children {
                    out.push_str(&flatten(children, vars));
                }
            }
            Node::Choice { options, .. } => {
                if let Some(first) = options.first() {
                    out.push_str(first);
                }
            }
            Node::Var { name, children } => {
                if let Some(v) = vars.get(name) {
                    out.push_str(v);
                } else if let Some(children) = children {
                    out.push_str(&flatten(children, vars));
                } else {
                    out.push_str(name);
                }
            }
        }
    }
    out
}

/// Variable values for snippet expansion (`$TM_FILENAME` and friends).
/// TS source: `snippetVariables` in `src/editor/lsp/snippet.ts`.
pub struct SnippetVariables {
    values: Vec<(String, String)>,
}

impl SnippetVariables {
    pub fn new() -> Self {
        Self { values: Vec::new() }
    }

    pub fn insert(&mut self, name: &str, value: impl Into<String>) {
        self.values.push((name.into(), value.into()));
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.values.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

impl Default for SnippetVariables {
    fn default() -> Self {
        Self::new()
    }
}

/// Expands an LSP snippet to plain text: tab stops drop to their default
/// (empty when bare), a choice keeps its first option, transforms are
/// skipped, escapes resolve to their literal. TS reference:
/// `lspSnippetToPlain` in `src/editor/lsp/snippet.ts`.
pub fn expand_snippet(src: &str) -> String {
    expand_snippet_with_vars(src, &SnippetVariables::new())
}

/// `expand_snippet` with variable values; an unset variable with no default
/// inserts its own name.
pub fn expand_snippet_with_vars(src: &str, vars: &SnippetVariables) -> String {
    flatten(&parse(src), vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cases lifted from `src/editor/lsp/snippet.test.ts` (the vitest suite)
    /// and re-derived against the TS expansion semantics; newlines and tabs
    /// stay as written, the `\t` -> spaces change is CodeMirror's, not the
    /// parser's, so the plain-text expectations keep `\t`.
    #[test]
    fn tab_stops_placeholders_and_final_position() {
        // lspSnippetToPlain("foo(${1:a}, ${2|x,y|})$0") == "foo(a, x)"
        assert_eq!(expand_snippet("foo($1, ${2:bar})$0"), "foo(, bar)");
        assert_eq!(expand_snippet("foo(${1:a}, ${2|x,y|})$0"), "foo(a, x)");
    }

    #[test]
    fn braces_need_no_escaping_in_plain_text() {
        // the CM template escapes them, plain text keeps them
        assert_eq!(expand_snippet("fn main() {\n\t$0\n}"), "fn main() {\n\t\n}");
    }

    #[test]
    fn lsp_escapes() {
        assert_eq!(expand_snippet("cost \\$5 \\} \\\\"), "cost $5 } \\");
        assert_eq!(expand_snippet("a \\${1}"), "a ${1}");
        assert_eq!(expand_snippet("\\${1}"), "${1}");
        assert_eq!(expand_snippet("cost \\$5"), "cost $5");
    }

    #[test]
    fn nested_placeholders_flatten_to_defaults() {
        // lspSnippetToCm("${1:foo(${2:bar})}") flattens inner to "bar"
        assert_eq!(expand_snippet("${1:foo(${2:bar})}"), "foo(bar)");
    }

    #[test]
    fn first_choice_wins() {
        assert_eq!(expand_snippet("${1|public,private|} x"), "public x");
        assert_eq!(expand_snippet("${1|a\\,b,c|}"), "a,b");
        assert_eq!(expand_snippet("${1||}"), "");
    }

    #[test]
    fn variables_defaults_and_unknown_names() {
        let mut vars = SnippetVariables::new();
        vars.insert("TM_FILENAME_BASE", "Main");
        assert_eq!(expand_snippet_with_vars("class $TM_FILENAME_BASE", &vars), "class Main");
        assert_eq!(expand_snippet("${NOPE:dflt}"), "dflt");
        // unknown variable without default: LSP inserts its name
        assert_eq!(expand_snippet("$NOPE"), "NOPE");
        assert_eq!(expand_snippet("$NOPE after"), "NOPE after");
        assert_eq!(expand_snippet("${TM_FILENAME_BASE}"), "TM_FILENAME_BASE");
    }

    #[test]
    fn transforms_are_ignored() {
        // skipTransform leaves the field bare: it drops to ""
        assert_eq!(expand_snippet("${1/(.*)/${1:/upcase}/}x"), "x");
    }

    #[test]
    fn lone_dollar_is_text() {
        assert_eq!(expand_snippet("$ x $"), "$ x $");
        assert_eq!(expand_snippet("$"), "$");
        assert_eq!(expand_snippet("${}"), "${}");
        assert_eq!(expand_snippet("${1"), "${1");
    }

    #[test]
    fn plain_text_passes_through_verbatim() {
        assert_eq!(expand_snippet("val"), "val");
        assert_eq!(expand_snippet("first\n\tlast"), "first\n\tlast");
        assert_eq!(expand_snippet("/* 😀 */ val"), "/* 😀 */ val");
        assert_eq!(expand_snippet("call(${1:arg}, $2)$0"), "call(arg, )");
    }

    #[test]
    fn bare_tab_stop_drops_to_empty() {
        // selection-preserving cases from the TS suite, caret dropped here
        assert_eq!(expand_snippet("before$0after"), "beforeafter");
        assert_eq!(expand_snippet("${1:arg}after"), "argafter");
        assert_eq!(expand_snippet("${1|val,other|}after"), "valafter");
    }
}