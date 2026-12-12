//! The query console's SQL helpers, ported from the TS `sql/` folder:
//! the dialect-aware lexer (lexer.ts), Reformat Code for SQL (format.ts)
//! and IDEA's unsafe-query check (unsafe.ts). Offsets are UTF-16, like
//! the editor's; the local [`u16`] helpers bridge Rust's char indices to
//! the TS model. Completion and caret analysis stayed in `ide-host`'s
//! `db_completion` / `db_statements` (analyze.ts's landed surface); only
//! what the console model needs lives here.

use std::collections::HashMap;

use super::console::{SqlDriver, is_reserved};

/// lexer.ts:12-29 `TokenKind` / `Token`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    /// Source text; quotes included for quoted / string.
    pub text: String,
    pub from: u32,
    pub to: u32,
    /// Upper-cased text of words, for keyword checks (lexer.ts:30 `upper`).
    pub upper: String,
    /// lexer.ts:158: ClickHouse quoted identifiers also carry their value.
    pub value: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Word,
    Quoted,
    String,
    Number,
    Param,
    Punct,
}

/// lexer.ts:34 `Lexed`.
#[derive(Clone, Debug, Default)]
pub struct Lexed {
    pub tokens: Vec<Token>,
    /// Comments; a caret at `to` is still inside line comments and unterminated block comments.
    pub comments: Vec<Comment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub from: u32,
    pub to: u32,
    pub open: bool,
}

// The lexer walks UTF-16 units: this module's private str view.
mod u16 {
    pub fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// The Rust char index of UTF-16 `at`; the length when `at` is past the end.
    pub fn char_at(s: &str, at: u32) -> usize {
        let mut i = 0u32;
        for (j, c) in s.char_indices() {
            if i == at {
                return j;
            }
            i += c.len_utf16() as u32;
            if i > at {
                return j + c.len_utf8();
            }
        }
        s.len()
    }
}

// Character classes the lexer tests, mirroring lexer.ts's regexes on chars.
fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}
fn is_word_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}
fn is_stage_start(c: char) -> bool {
    c.is_alphabetic() || matches!(c, '_' | '~' | '%' | '"')
}
fn is_stage_end(c: char) -> bool {
    c.is_ascii_whitespace() || matches!(c, '(' | ')' | ',' | ';' | '\'')
}
fn is_path_owner(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | ')' | ']' | '"' | '\'')
}
const TWO_CHAR: [&str; 9] = ["::", "<=", ">=", "<>", "!=", "||", "->", "=>", ":="];

/// lexer.ts:37-50 `blockCommentEnd`: the index of the `*/` closing a block
/// comment, following nested `/*` when the dialect nests them; `None` when open.
fn block_comment_end(u: &[u16], from: usize, nested: bool) -> Option<usize> {
    let end = find(u, from, "*/")?;
    if !nested {
        return Some(end);
    }
    let inner = find(u, from, "/*");
    if inner.is_none_or(|i| i >= end) {
        return Some(end);
    }
    // lexer.ts:45-53: each side of a nesting marker moves by its two chars.
    let mut depth = 2usize;
    let mut i = inner.unwrap() + 2;
    while i + 1 < u.len() {
        if starts_with(u, i, "/*") {
            depth += 1;
            i += 1;
        } else if starts_with(u, i, "*/") {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
            i += 1;
        }
        i += 1;
    }
    None
}

fn find(u: &[u16], from: usize, pat: &str) -> Option<usize> {
    let p: Vec<u16> = pat.encode_utf16().collect();
    (from..u.len().saturating_sub(p.len() - 1)).find(|&i| u[i..].starts_with(&p))
}

fn starts_with(u: &[u16], at: usize, pat: &str) -> bool {
    let p: Vec<u16> = pat.encode_utf16().collect();
    at + p.len() <= u.len() && u[at..].starts_with(&p)
}

fn char_at(u: &[u16], at: usize) -> Option<char> {
    let first = *u.get(at)?;
    if (0xD800..0xDC00).contains(&first) {
        let second = *u.get(at + 1)?;
        char::from_u32(0x10000 + ((first as u32 - 0xD800) << 10) + (second as u32 - 0xDC00))
    } else {
        char::from_u32(first as u32)
    }
}

/// lexer.ts:59-66: end of a quoted run starting at `start` (closing char doubled = escaped).
fn quoted_end(u: &[u16], start: usize, close: char, backslash: bool) -> u32 {
    let n = u.len();
    let mut j = start + 1;
    while j < n {
        let c = char_at(u, j).unwrap_or('\0');
        if backslash && c == '\\' {
            j += 2;
        } else if c == close {
            if char_at(u, j + 1) == Some(close) {
                j += 2;
            } else {
                return (j + 1) as u32;
            }
        } else {
            j += 1;
        }
    }
    n as u32
}

/// lexer.ts:58 `blankOrControl`: what must follow `--` for MySQL to read a comment.
fn blank_or_control(c: Option<char>) -> bool {
    c.is_none_or(|c| c <= ' ' || c == '\x7f')
}

/// lexer.ts:68 `lex`.
pub fn lex(text: &str, driver: SqlDriver) -> Lexed {
    let mysql = driver == SqlDriver::Mysql;
    let clickhouse = driver == SqlDriver::Clickhouse;
    let snowflake = driver == SqlDriver::Snowflake;
    let duckdb = driver == SqlDriver::Duckdb;
    let postgres = driver == SqlDriver::Postgres;
    let sqlite = driver == SqlDriver::Sqlite;
    let sql_server = driver == SqlDriver::SqlServer;
    let u = u16::units(text);
    let n = u.len();
    let mut tokens: Vec<Token> = Vec::new();
    let mut comments: Vec<Comment> = Vec::new();

    let push = |kind: TokenKind, from: u32, to: u32, tokens: &mut Vec<Token>| {
        let t = &text[u16::char_at(text, from)..u16::char_at(text, to)];
        let value = if kind == TokenKind::Quoted && clickhouse { Some(clickhouse_value(t)) } else { None };
        tokens.push(Token {
            kind,
            text: t.to_string(),
            from,
            to,
            upper: if kind == TokenKind::Word { driver.word_upper(t) } else { t.to_string() },
            value,
        });
    };

    // lexer.ts:154-156: ClickHouse unescapes backslash-escaped quotes in `value`.
    fn clickhouse_value(t: &str) -> String {
        let first = t.chars().next().unwrap_or('"');
        let end = if t.chars().count() > 1 && t.ends_with(first) { t.len() - first.len_utf8() } else { t.len() };
        let mut out = String::new();
        let mut chars = t[first.len_utf8()..end].chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some(x @ ('\\' | '\'' | '"' | '`')) => out.push(x),
                    Some(x) => {
                        out.push(c);
                        out.push(x);
                    }
                    None => out.push(c),
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    let mut i = 0usize;
    while i < n {
        let c = char_at(&u, i).unwrap_or('\0');
        let next = char_at(&u, i + 1);
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            i += 1;
        } else if (c == '-' && next == Some('-') && (!mysql || blank_or_control(char_at(&u, i + 2))))
            || (c == '#' && mysql)
            || (c == '/' && next == Some('/') && snowflake)
        {
            let to = find(&u, i, "\n").map_or(n as u32, |e| e as u32);
            comments.push(Comment { from: i as u32, to, open: true });
            i = to as usize;
        } else if c == '/' && next == Some('*') {
            let end = block_comment_end(&u, i + 2, postgres || sql_server || duckdb);
            let to = end.map_or(n as u32, |e| e as u32 + 2);
            comments.push(Comment { from: i as u32, to, open: end.is_none() });
            i = to as usize;
        } else if (postgres || duckdb) && matches!(c, 'E' | 'e') && next == Some('\'') {
            let to = quoted_end(&u, i + 1, '\'', true);
            push(TokenKind::String, i as u32, to, &mut tokens);
            i = to as usize;
        } else if c == '\'' {
            let to = quoted_end(&u, i, '\'', mysql || clickhouse || snowflake);
            push(TokenKind::String, i as u32, to, &mut tokens);
            i = to as usize;
        } else if c == '"' {
            let to = quoted_end(&u, i, '"', mysql || clickhouse);
            push(if mysql { TokenKind::String } else { TokenKind::Quoted }, i as u32, to, &mut tokens);
            i = to as usize;
        } else if c == '`' && (mysql || clickhouse || sqlite) {
            let to = quoted_end(&u, i, '`', clickhouse);
            push(TokenKind::Quoted, i as u32, to, &mut tokens);
            i = to as usize;
        } else if c == '[' && (sqlite || sql_server) && find(&u, i, "]").is_some() {
            // lexer.ts:133: an unclosed bracket (a name being typed) must not swallow the rest of the text.
            let to = if sql_server { quoted_end(&u, i, ']', false) } else { find(&u, i, "]").unwrap() as u32 + 1 };
            push(TokenKind::Quoted, i as u32, to, &mut tokens);
            i = to as usize;
        } else if c == '$' && (postgres || duckdb) {
            // lexer.ts:136: `$tag$ … $tag$`, or `$1` when no tag follows.
            if let Some(tag) = dollar_tag(&u, i) {
                let close = find(&u, i + tag.len(), &tag);
                let to = close.map_or(n as u32, |e| e as u32 + tag.len() as u32);
                push(TokenKind::String, i as u32, to, &mut tokens);
                i = to as usize;
            } else {
                let mut j = i + 1;
                while j < n && char_at(&u, j).is_some_and(|x| x.is_ascii_digit()) {
                    j += 1;
                }
                push(TokenKind::Param, i as u32, j as u32, &mut tokens);
                i = j;
            }
        } else if c == '$' && snowflake {
            if next == Some('$') {
                let close = find(&u, i + 2, "$$");
                let to = close.map_or(n as u32, |e| e as u32 + 2);
                push(TokenKind::String, i as u32, to, &mut tokens);
                i = to as usize;
            } else {
                // lexer.ts:156: `$1` (positional column) / `$name` (session variable).
                let mut j = i + 1;
                while j < n && char_at(&u, j).is_some_and(is_word_part) {
                    j += 1;
                }
                push(if j > i + 1 { TokenKind::Param } else { TokenKind::Punct }, i as u32, j as u32, &mut tokens);
                i = j;
            }
        } else if c == '@' && snowflake && next.is_some_and(is_stage_start) {
            // lexer.ts:161: a stage reference with its path: `@stage/dir/file.csv`, `@~/x`, `@%table`.
            let mut j = i + 1;
            while j < n && char_at(&u, j).is_some_and(|x| !is_stage_end(x)) {
                j += 1;
            }
            push(TokenKind::Param, i as u32, j as u32, &mut tokens);
            i = j;
        } else if c.is_ascii_digit() || (c == '.' && next.is_some_and(|x| x.is_ascii_digit())) {
            let mut j = i + 1;
            while j < n && char_at(&u, j).is_some_and(|x| "0123456789.eExXaAbBcCdDfF_".contains(x)) {
                j += 1;
            }
            push(TokenKind::Number, i as u32, j as u32, &mut tokens);
            i = j;
        } else if is_word_start(c) {
            let mut j = i + 1;
            while j < n && char_at(&u, j).is_some_and(is_word_part) {
                j += 1;
            }
            if snowflake && starts_with(&u, j, "://") {
                // lexer.ts:176: a location of PUT / GET (`file:///tmp/data.csv`): one token, its `//` no comment.
                while j < n && char_at(&u, j).is_some_and(|x| !is_stage_end(x)) {
                    j += 1;
                }
                push(TokenKind::Param, i as u32, j as u32, &mut tokens);
            } else {
                push(TokenKind::Word, i as u32, j as u32, &mut tokens);
            }
            i = j;
        } else if matches!(c, '?' | ':' | '@')
            && next.is_some_and(is_word_start)
            && !(c == ':' && (i == 0 || char_at(&u, i - 1) == Some(':')))
            // lexer.ts:183: Snowflake `col:path` (also after `)`, `]` and quotes) reads a VARIANT.
            && !(c == ':' && snowflake && i > 0 && char_at(&u, i - 1).is_some_and(is_path_owner))
        {
            let mut j = i + 1;
            while j < n && char_at(&u, j).is_some_and(is_word_part) {
                j += 1;
            }
            push(TokenKind::Param, i as u32, j as u32, &mut tokens);
            i = j;
        } else {
            let two = if c.is_ascii() && next.is_some_and(|x| x.is_ascii()) {
                format!("{c}{}", next.unwrap())
            } else {
                c.to_string()
            };
            let len = if two == "->" && char_at(&u, i + 2) == Some('>') {
                3
            } else if TWO_CHAR.contains(&two.as_str()) || (duckdb && two == "//") {
                2
            } else {
                1
            };
            push(TokenKind::Punct, i as u32, (i + len) as u32, &mut tokens);
            i += len;
        }
    }
    Lexed { tokens, comments }
}

/// lexer.ts:136-138: `$tag$` with its optional name, within the 64-unit
/// window of the TS lookahead (past it, `$1` reads a parameter).
fn dollar_tag(u: &[u16], at: usize) -> Option<String> {
    let limit = (at + 64).min(u.len());
    let mut j = at + 1;
    if j < limit {
        let first = char_at(u, j)?;
        if first.is_alphabetic() || first == '_' {
            j += 1;
            while j < limit {
                let c = char_at(u, j)?;
                if !(c.is_alphanumeric() || c == '_') {
                    break;
                }
                j += 1;
            }
        }
    }
    if j < limit && u[j] == '$' as u16 { Some(utf16_to_string(&u[at..j + 1])) } else { None }
}

fn utf16_to_string(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}
/// lexer.ts:196-201 `inLiteral`: whether `pos` lies inside a string literal,
/// quoted identifier or comment (not at its edge). Not inside `[name]`:
/// names are completed there.
pub fn in_literal(lexed: &Lexed, pos: u32) -> Option<LiteralKind> {
    for c in &lexed.comments {
        if pos > c.from && (pos < c.to || (c.open && pos == c.to)) {
            return Some(LiteralKind::Comment);
        }
    }
    for t in &lexed.tokens {
        if t.from >= pos {
            break;
        }
        if t.text.starts_with('[') {
            continue;
        }
        if matches!(t.kind, TokenKind::String | TokenKind::Quoted) && pos > t.from && (pos < t.to || !closed(t)) {
            return Some(if t.kind == TokenKind::String { LiteralKind::String } else { LiteralKind::Quoted });
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiteralKind {
    String,
    Quoted,
    Comment,
}

/// lexer.ts:206-214 `closed`: whether a quoted token has its closing quote.
fn closed(t: &Token) -> bool {
    if t.text.chars().count() < 2 {
        return false;
    }
    let open = t.text.chars().next().unwrap();
    if matches!(open, 'E' | 'e') && t.text[1..].starts_with('\'') {
        return t.text.chars().count() > 2 && t.text.ends_with('\'');
    }
    if open == '$' {
        // lexer.ts:210-211: `$tag$` with its optional name (bare `$$` as the fallback).
        let name: String = t.text[1..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let tag = format!("${name}$");
        return t.text.chars().count() >= tag.chars().count() * 2 && t.text.ends_with(&tag);
    }
    t.text.ends_with(open)
}

/// lexer.ts:217-223 `identName`: the identifier a word / quoted token names
/// (quotes removed, doubled quotes collapsed).
pub fn ident_name(t: &Token) -> String {
    if t.kind != TokenKind::Quoted {
        return t.text.clone();
    }
    if let Some(v) = &t.value {
        return v.clone();
    }
    let q = if t.text.starts_with('[') { ']' } else { t.text.chars().next().unwrap_or('"') };
    let chars: Vec<char> = t.text.chars().collect();
    let body: String = if chars.len() > 1 && chars.last() == Some(&q) {
        chars[1..chars.len() - 1].iter().collect()
    } else {
        chars[1..].iter().collect()
    };
    let doubled: String = [q, q].iter().collect();
    body.replace(&doubled, &q.to_string())
}

// unsafe.ts: IDEA's unsafe-query check: statements that wipe a whole table
// or more. Conditions are evaluated compositionally; anything uncertain
// counts as not constant, so the check never warns about a statement it
// cannot prove unsafe. The one exception is a column compared with itself
// (`id = id`), true on every row but those where it is NULL, which a key
// never is (unsafe.ts:1-17).

/// unsafe.ts:29-36 `UnsafeStatement`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnsafeStatement {
    pub kind: UnsafeKind,
    pub reason: UnsafeReason,
    /// What to mark, UTF-16 offsets into the statement text: the condition,
    /// else the whole statement.
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsafeKind {
    Delete,
    Update,
    MergeDelete,
    MergeUpdate,
    Truncate,
    Drop,
    Alter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsafeReason {
    NoWhere,
    AlwaysTrue,
    ClearsTable,
    DropsTable,
    DropsDatabase,
    DropsSchema,
    DropsColumn,
    DropsPartition,
    ClearsPartition,
    DropsHistory,
}

/// unsafe.ts:36-41: words ending a DELETE / UPDATE condition.
const AFTER_WHERE: [&str; 6] = ["RETURNING", "ORDER", "LIMIT", "OFFSET", "OPTION", "SETTINGS"];
const STATEMENT_WORDS: [&str; 7] = ["DELETE", "UPDATE", "SELECT", "INSERT", "MERGE", "VALUES", "TABLE"];
/// unsafe.ts:46-50: what `DROP <word>` removes, by the object word (after TEMPORARY / TEMP).
fn dropped(word: &str) -> Option<UnsafeReason> {
    match word {
        "TABLE" => Some(UnsafeReason::DropsTable),
        "DATABASE" => Some(UnsafeReason::DropsDatabase),
        "SCHEMA" => Some(UnsafeReason::DropsSchema),
        _ => None,
    }
}
/// unsafe.ts:51-67: `ALTER TABLE … DROP <word>` forms that remove no data.
const DROP_NOT_COLUMN: [&str; 17] = [
    "CONSTRAINT",
    "INDEX",
    "KEY",
    "PRIMARY",
    "FOREIGN",
    "UNIQUE",
    "CHECK",
    "DEFAULT",
    "NOT",
    "IDENTITY",
    "EXPRESSION",
    "STORED",
    "PERIOD",
    "TRIGGER",
    "RULE",
    "PROJECTION",
    "STATISTICS",
];
/// unsafe.ts:68-74: `ALTER TABLE … DROP <word>` forms that remove data other than a column.
fn drop_data(word: &str) -> Option<UnsafeReason> {
    match word {
        "PARTITION" | "SUBPARTITION" => Some(UnsafeReason::DropsPartition),
        // MariaDB's `DROP SYSTEM VERSIONING` deletes the row history.
        "SYSTEM" => Some(UnsafeReason::DropsHistory),
        _ => None,
    }
}
/// unsafe.ts:75-77: `EXPLAIN` options before the statement; ANALYZE runs it.
const EXPLAIN_OPTIONS: [&str; 3] = ["ANALYZE", "ANALYSE", "VERBOSE"];

/// unsafe.ts:86 `unsafeStatement`.
pub fn unsafe_statement(text: &str, driver: SqlDriver) -> Option<UnsafeStatement> {
    let tokens: Vec<Token> = lex(text, driver).tokens.into_iter().filter(|t| t.text != ";").collect();
    check(&tokens)
}

/// unsafe.ts:80-85: depth of each token in parentheses (a token's own `(` / `)` counts outside).
fn depths(tokens: &[Token]) -> Vec<i32> {
    let mut depth = 0i32;
    tokens
        .iter()
        .map(|t| {
            if t.text == ")" {
                depth = (depth - 1).max(0);
            }
            let d = depth;
            if t.text == "(" {
                depth += 1;
            }
            d
        })
        .collect()
}

fn is_word(t: Option<&Token>, word: &str) -> bool {
    t.is_some_and(|t| t.kind == TokenKind::Word && t.upper == word)
}

/// unsafe.ts:95-100 `closing`: index of the `)` closing the `(` at `open`, or None.
fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, t) in tokens.iter().enumerate().skip(open) {
        if t.text == "(" {
            depth += 1;
        } else if t.text == ")" {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// unsafe.ts:113-158 `parts`: the statement `tokens` runs, read past
/// parentheses (`(DELETE FROM t)`) and `EXPLAIN ANALYZE` (which runs it).
fn parts(tokens: &[Token]) -> Option<Parts> {
    if tokens.is_empty() {
        return None;
    }
    if wrapped(tokens) {
        return parts(&tokens[1..tokens.len() - 1]);
    }
    if is_word(tokens.first(), "EXPLAIN") {
        return parts(&explained(tokens)?);
    }
    let depth = depths(tokens);
    if !is_word(tokens.first(), "WITH") {
        return Some(Parts { tokens: tokens.to_vec(), depth, verb: 0, queries: Vec::new() });
    }
    // unsafe.ts:127: the statement's own verb, the first word at depth 0 after the WITH clause.
    let verb = tokens.iter().enumerate().position(|(i, t)| {
        i > 0 && depth[i] == 0 && t.kind == TokenKind::Word && STATEMENT_WORDS.contains(&t.upper.as_str())
    });
    // unsafe.ts:130-141: a query of the WITH clause can modify data itself.
    let mut queries: Vec<Vec<Token>> = Vec::new();
    let limit = verb.unwrap_or(tokens.len());
    let mut i = 1;
    while i < limit {
        if tokens[i].text != "(" || depth[i] != 0 {
            i += 1;
            continue;
        }
        let Some(close) = closing(tokens, i) else { break };
        // unsafe.ts:138: a query follows AS [[NOT] MATERIALIZED]; other parentheses list the columns.
        if is_word(tokens.get(i - 1), "AS") || is_word(tokens.get(i - 1), "MATERIALIZED") {
            queries.push(tokens[i + 1..close].to_vec());
        }
        i = close;
    }
    verb.map(|verb| Parts { tokens: tokens.to_vec(), depth, verb, queries })
}

struct Parts {
    tokens: Vec<Token>,
    depth: Vec<i32>,
    verb: usize,
    queries: Vec<Vec<Token>>,
}

/// unsafe.ts:164-190 `explained`: the statement an EXPLAIN runs;
/// `EXPLAIN ANALYZE …` / `EXPLAIN (ANALYZE, …)` execute it, a plain EXPLAIN
/// (or `EXPLAIN (ANALYZE false)`) only plans it.
fn explained(tokens: &[Token]) -> Option<Vec<Token>> {
    let mut i = 1;
    let mut analyze = false;
    if tokens.get(1).is_some_and(|t| t.text == "(") {
        let close = closing(tokens, 1)?;
        for option in comma_list(&tokens[2..close]) {
            let mut it = option.iter();
            let name = it.next();
            let setting = it.next();
            if !is_word(name, "ANALYZE") && !is_word(name, "ANALYSE") {
                continue;
            }
            analyze = setting.is_none_or(|s| !matches!(s.upper.as_str(), "FALSE" | "OFF" | "0"));
        }
        i = close + 1;
    }
    while tokens.get(i).is_some_and(|t| t.kind == TokenKind::Word && EXPLAIN_OPTIONS.contains(&t.upper.as_str())) {
        if tokens[i].upper != "VERBOSE" {
            analyze = true;
        }
        i += 1;
    }
    analyze.then(|| tokens[i..].to_vec())
}

/// unsafe.ts:163-251 `check`.
fn check(all: &[Token]) -> Option<UnsafeStatement> {
    let p = parts(all)?;
    for q in &p.queries.clone() {
        if let Some(found) = check(q) {
            return Some(found);
        }
    }
    let tokens = &p.tokens;
    let depth = &p.depth;
    let verb = p.verb;
    let last = tokens.last()?;
    let whole =
        |kind: UnsafeKind, reason: UnsafeReason| UnsafeStatement { kind, reason, from: tokens[0].from, to: last.to };
    let v = if tokens[verb].kind == TokenKind::Word { tokens[verb].upper.as_str() } else { "" };
    if v == "TRUNCATE" {
        return Some(whole(UnsafeKind::Truncate, UnsafeReason::ClearsTable));
    }
    if v == "DROP" {
        let mut i = verb + 1;
        if is_word(tokens.get(i), "TEMPORARY") || is_word(tokens.get(i), "TEMP") {
            i += 1;
        }
        return tokens
            .get(i)
            .filter(|t| t.kind == TokenKind::Word)
            .and_then(|t| dropped(&t.upper))
            .map(|r| whole(UnsafeKind::Drop, r));
    }
    if v == "ALTER" {
        let reason = if is_word(tokens.get(verb + 1), "TABLE") { alter_loses(tokens, depth) } else { None };
        return reason.map(|r| whole(UnsafeKind::Alter, r));
    }
    if v == "MERGE" {
        return merged(tokens, depth);
    }
    if v != "DELETE" && v != "UPDATE" {
        return None;
    }
    let kind = if v == "DELETE" { UnsafeKind::Delete } else { UnsafeKind::Update };
    let Some(where_at) = tokens
        .iter()
        .enumerate()
        .position(|(i, t)| i > verb && depth[i] == 0 && t.kind == TokenKind::Word && t.upper == "WHERE")
    else {
        return Some(whole(kind, UnsafeReason::NoWhere));
    };
    let end = tokens
        .iter()
        .enumerate()
        .position(|(i, t)| {
            i > where_at && depth[i] == 0 && t.kind == TokenKind::Word && AFTER_WHERE.contains(&t.upper.as_str())
        })
        .unwrap_or(tokens.len());
    if end == where_at + 1 {
        return None;
    }
    let condition = &tokens[where_at + 1..end];
    if evaluate(condition) != Some(true) {
        return None;
    }
    Some(UnsafeStatement {
        kind,
        reason: UnsafeReason::AlwaysTrue,
        from: condition[0].from,
        to: condition.last().unwrap().to,
    })
}

/// unsafe.ts:258-279 `merged`: a MERGE that deletes or updates every row of
/// its target: its ON is always true and a `WHEN MATCHED [AND <always true>]
/// THEN DELETE / UPDATE` applies.
fn merged(tokens: &[Token], depth: &[i32]) -> Option<UnsafeStatement> {
    let on = tokens.iter().enumerate().position(|(i, t)| depth[i] == 0 && is_word(Some(t), "ON"))?;
    let whens: Vec<usize> =
        tokens.iter().enumerate().filter(|(i, t)| depth[*i] == 0 && is_word(Some(t), "WHEN")).map(|(i, _)| i).collect();
    if whens.first()? <= &(on + 1) {
        return None;
    }
    let condition = &tokens[on + 1..whens[0]];
    if evaluate(condition) != Some(true) {
        return None;
    }
    let mut kind: Option<UnsafeKind> = None;
    for (n, &w) in whens.iter().enumerate() {
        let upto = whens.get(n + 1).copied().unwrap_or(tokens.len());
        let clause = &tokens[w + 1..upto];
        if !is_word(clause.first(), "MATCHED") {
            continue;
        }
        let Some(then) = clause.iter().position(|t| is_word(Some(t), "THEN")) else { continue };
        // unsafe.ts:224: `WHEN MATCHED AND <cond>` narrows the rows unless <cond> is always true too.
        if then > 1 && !(is_word(clause.get(1), "AND") && evaluate(&clause[2..then]) == Some(true)) {
            continue;
        }
        let verb = clause.get(then + 1).map(|t| t.upper.as_str());
        if verb == Some("DELETE") {
            kind = Some(UnsafeKind::MergeDelete);
        } else if verb == Some("UPDATE") && kind.is_none() {
            kind = Some(UnsafeKind::MergeUpdate);
        }
    }
    kind.map(|kind| UnsafeStatement {
        kind,
        reason: UnsafeReason::AlwaysTrue,
        from: condition[0].from,
        to: condition.last().unwrap().to,
    })
}

/// unsafe.ts:288-302 `alterLoses`: what an ALTER TABLE loses; `None` for
/// drops of constraints, defaults, indexes, ….
fn alter_loses(tokens: &[Token], depth: &[i32]) -> Option<UnsafeReason> {
    for i in 0..tokens.len() - 1 {
        if depth[i] != 0 {
            continue;
        }
        let next = &tokens[i + 1];
        let word = if next.kind == TokenKind::Word { next.upper.as_str() } else { "" };
        if is_word(tokens.get(i), "TRUNCATE") && (word == "PARTITION" || word == "SUBPARTITION") {
            return Some(UnsafeReason::ClearsPartition);
        }
        if !is_word(tokens.get(i), "DROP") {
            continue;
        }
        if word == "COLUMN" {
            return Some(UnsafeReason::DropsColumn);
        }
        if let Some(r) = drop_data(word) {
            return Some(r);
        }
        if !DROP_NOT_COLUMN.contains(&word) {
            return Some(UnsafeReason::DropsColumn);
        }
    }
    None
}

/// unsafe.ts:310-322 `unsafeMessage`: the banner's text for `u`.
pub fn unsafe_message(u: UnsafeStatement) -> String {
    match u.reason {
        UnsafeReason::ClearsTable => "Unsafe query: 'Truncate' statement clears all data in the table".to_string(),
        UnsafeReason::DropsTable => "Unsafe query: 'Drop' statement deletes the table with all its data".to_string(),
        UnsafeReason::DropsDatabase => "Unsafe query: 'Drop' statement deletes the database with all its data".to_string(),
        UnsafeReason::DropsSchema => "Unsafe query: 'Drop' statement deletes the schema with all its objects".to_string(),
        UnsafeReason::DropsColumn => "Unsafe query: 'Alter' statement drops a column with all its data".to_string(),
        UnsafeReason::DropsPartition => "Unsafe query: 'Alter' statement drops a partition with all its data".to_string(),
        UnsafeReason::ClearsPartition => "Unsafe query: 'Alter' statement clears all data in a partition".to_string(),
        UnsafeReason::DropsHistory => "Unsafe query: 'Alter' statement deletes the history of all rows".to_string(),
        UnsafeReason::AlwaysTrue | UnsafeReason::NoWhere => match u.kind {
            UnsafeKind::MergeDelete => {
                "Unsafe query: 'Merge' statement deletes all rows in the table because 'on' condition is always true".to_string()
            }
            UnsafeKind::MergeUpdate => {
                "Unsafe query: 'Merge' statement updates all rows in the table because 'on' condition is always true".to_string()
            }
            UnsafeKind::Delete if u.reason == UnsafeReason::NoWhere => {
                "Unsafe query: 'Delete' statement without 'where' clears all data in the table".to_string()
            }
            UnsafeKind::Delete => {
                "Unsafe query: 'Delete' statement clears all data in the table because 'where' condition is always true".to_string()
            }
            _ if u.reason == UnsafeReason::NoWhere => {
                "Unsafe query: 'Update' statement without 'where' updates all rows in the table".to_string()
            }
            _ => {
                "Unsafe query: 'Update' statement updates all rows in the table because 'where' condition is always true".to_string()
            }
        },
    }
}

/// unsafe.ts:330-347 `split`: splits at depth-0 words `word` (an AND closing a BETWEEN stays inside its term).
fn split<'a>(tokens: &'a [Token], word: &str) -> Vec<&'a [Token]> {
    let depth = depths(tokens);
    let mut parts: Vec<&[Token]> = Vec::new();
    let mut start = 0usize;
    let mut between = false;
    for (i, t) in tokens.iter().enumerate() {
        if depth[i] == 0 && t.kind == TokenKind::Word {
            if t.upper == "BETWEEN" {
                between = true;
            } else if t.upper == word && !(word == "AND" && between) {
                parts.push(&tokens[start..i]);
                start = i + 1;
            } else if word == "AND" && t.upper == "AND" {
                between = false;
            }
        }
    }
    parts.push(&tokens[start..]);
    parts
}

/// unsafe.ts:350-357 `commaList`: splits at depth-0 commas.
fn comma_list(tokens: &[Token]) -> Vec<&[Token]> {
    let depth = depths(tokens);
    let mut parts: Vec<&[Token]> = Vec::new();
    let mut start = 0usize;
    for (i, t) in tokens.iter().enumerate() {
        if depth[i] == 0 && t.text == "," {
            parts.push(&tokens[start..i]);
            start = i + 1;
        }
    }
    parts.push(&tokens[start..]);
    parts
}

/// unsafe.ts:326: a constant expression's value: SQL NULL as `Null`,
/// `Undefined` when it is not a constant.
#[derive(Clone, Debug, PartialEq)]
enum Value {
    Num(f64),
    Str(String),
    Bool(bool),
    Null,
    Undefined,
}

/// unsafe.ts:366-378 `wrapped`: whether one pair of parentheses encloses all of `tokens`.
fn wrapped(tokens: &[Token]) -> bool {
    if tokens.len() < 2 || tokens[0].text != "(" || tokens.last().unwrap().text != ")" {
        return false;
    }
    depths(tokens)[1..tokens.len() - 1].iter().all(|d| *d > 0)
}

/// unsafe.ts:366-378 `evaluate`: the constant truth of a condition; `None`
/// when it depends on the rows.
fn evaluate(tokens: &[Token]) -> Option<bool> {
    let branches = split(tokens, "OR");
    if covers_null(&branches) {
        return Some(true);
    }
    let ors: Vec<Option<bool>> = branches
        .iter()
        .map(|b| {
            let ands: Vec<Option<bool>> = split(b, "AND").iter().map(|t| term(t)).collect();
            if ands.iter().copied().any(|a| a == Some(false)) {
                return Some(false);
            }
            if ands.iter().copied().all(|a| a == Some(true)) { Some(true) } else { None }
        })
        .collect();
    if ors.iter().copied().any(|o| o == Some(true)) {
        return Some(true);
    }
    if ors.iter().copied().all(|o| o == Some(false)) { Some(false) } else { None }
}

fn key(tokens: &[Token]) -> String {
    tokens.iter().map(|t| t.upper.as_str()).collect::<Vec<_>>().join(" ")
}

/// unsafe.ts:387-399 `sameOperand`: whether two operands are the same column
/// expression, so `a = b` holds on every row where it is not NULL (a primary
/// key never is). Function calls and subqueries may differ between copies,
/// so they never count.
fn same_operand(a: &[Token], b: &[Token]) -> bool {
    if a.is_empty() || a.len() != b.len() || key(a) != key(b) {
        return false;
    }
    // unsafe.ts:392: constants compare by value (`NULL = NULL` is unknown).
    if value(a) != Value::Undefined {
        return false;
    }
    !a.iter()
        .enumerate()
        .any(|(i, t)| (t.text == "(" && i > 0 && a[i - 1].kind == TokenKind::Word) || is_word(Some(t), "SELECT"))
}

/// unsafe.ts:402-412 `coversNull`: `e IS NULL OR e IS NOT NULL` (any order,
/// among other branches): true for every row.
fn covers_null(branches: &[&[Token]]) -> bool {
    let mut is_null: Vec<String> = Vec::new();
    let mut not_null: Vec<String> = Vec::new();
    for b in branches {
        let n = b.len();
        if n < 3 || !is_word(b.get(n - 1), "NULL") {
            continue;
        }
        if is_word(b.get(n - 2), "NOT") && is_word(b.get(n - 3), "IS") && n > 3 {
            not_null.push(key(&b[..n - 3]));
        } else if is_word(b.get(n - 2), "IS") {
            is_null.push(key(&b[..n - 2]));
        }
    }
    is_null.iter().any(|k| not_null.contains(k))
}

/// unsafe.ts:415-420 `endsOperand`: whether `t` ends an operand (so a
/// following `-` / `+` is binary).
fn ends_operand(t: Option<&Token>) -> bool {
    t.is_some_and(|t| {
        t.text == ")" || matches!(t.kind, TokenKind::Number | TokenKind::String | TokenKind::Quoted | TokenKind::Word)
    })
}

/// unsafe.ts:423-431 `numberLiteral`: a number SQL and JS read alike: no hex
/// (a MySQL string), no integer past 2^53, no decimal that would round.
fn number_literal(text: &str) -> Option<f64> {
    if !is_simple_number(text) {
        return None;
    }
    let n: f64 = text.parse().ok()?;
    if !n.is_finite() || (n.fract() == 0.0 && !is_safe_int(n)) {
        return None;
    }
    // unsafe.ts:428: `0.1000000000000000001` would round to `0.1`.
    let digits: String = {
        let mut s: String = text.trim_start_matches(['0', '.']).to_string();
        if let Some(e) = s.find(['e', 'E']) {
            s.truncate(e);
        }
        s.chars().filter(|c| *c != '.').collect()
    };
    (digits.len() <= 15).then_some(n)
}

fn is_safe_int(n: f64) -> bool {
    n.fract() == 0.0 && n.abs() <= 9007199254740991.0
}

/// unsafe.ts:423's `/^(\d+(\.\d*)?|\.\d+)([eE]\d+)?$/`.
fn is_simple_number(text: &str) -> bool {
    let t = text;
    let body = t.split(['e', 'E']).next().unwrap_or("");
    let exp_ok = match t.find(['e', 'E']) {
        Some(i) => t[i + 1..].chars().all(|c| c.is_ascii_digit()) && !t[i + 1..].is_empty(),
        None => true,
    };
    let ok = if let Some(dot) = body.find('.') {
        let int = &body[..dot];
        let frac = &body[dot + 1..];
        !int.is_empty() && int.chars().all(|c| c.is_ascii_digit()) && frac.chars().all(|c| c.is_ascii_digit())
    } else {
        !body.is_empty() && body.chars().all(|c| c.is_ascii_digit())
    };
    ok && exp_ok
}

/// unsafe.ts:438-444 `arithmetic`: integer arithmetic only; SQL's exact
/// decimals differ from floating point.
fn arithmetic(op: &str, a: f64, b: f64) -> Option<f64> {
    if !is_safe_int(a) || !is_safe_int(b) {
        return None;
    }
    let (ai, bi) = (a as i64, b as i64);
    let r = match op {
        "+" => ai.checked_add(bi)?,
        "-" => ai.checked_sub(bi)?,
        "*" => ai.checked_mul(bi)?,
        // unsafe.ts:465: integer division truncates in some dialects: only exact quotients are certain.
        "/" if bi != 0 && ai % bi == 0 => ai / bi,
        "%" if bi != 0 => ai % bi,
        _ => return None,
    };
    let rf = r as f64;
    rf.is_finite().then_some(rf)
}

const INTEGER_TYPES: [&str; 13] = [
    "INT",
    "INTEGER",
    "INT2",
    "INT4",
    "INT8",
    "SMALLINT",
    "BIGINT",
    "TINYINT",
    "MEDIUMINT",
    "SIGNED",
    "NUMERIC",
    "DECIMAL",
    "DEC",
];
const TEXT_TYPES: [&str; 4] = ["TEXT", "VARCHAR", "NVARCHAR", "STRING"];
const BOOLEAN_TYPES: [&str; 2] = ["BOOLEAN", "BOOL"];

/// unsafe.ts:470-493 `cast`: `v` cast to the type `type` names, when the cast
/// keeps it as it is; others (`1.5::int` rounds, `'ab'::varchar(1)`
/// truncates, `'1'::int` parses) are not certain.
fn cast(v: Value, type_: &[Token]) -> Value {
    if v == Value::Undefined || v == Value::Null {
        return v;
    }
    if type_.len() != 1 || type_[0].kind != TokenKind::Word {
        return Value::Undefined;
    }
    let name = type_[0].upper.as_str();
    match v {
        Value::Num(n) if n.fract() == 0.0 && INTEGER_TYPES.contains(&name) => v,
        Value::Str(_) if TEXT_TYPES.contains(&name) => v,
        Value::Bool(_) if BOOLEAN_TYPES.contains(&name) => v,
        _ => Value::Undefined,
    }
}

/// unsafe.ts:496-502 `nullSafeEqual`: `a IS NOT DISTINCT FROM b` / MySQL's `a <=> b`.
fn null_safe_equal(a: Value, b: Value) -> Option<bool> {
    if a == Value::Undefined || b == Value::Undefined {
        return None;
    }
    if a == Value::Null || b == Value::Null {
        return Some(a == b);
    }
    compare(a, b, true).map(|c| c == Ordering::Equal)
}

/// unsafe.ts:505-553 `value`: the value of a constant expression: literals
/// (`N'…'` too), NULL, TRUE / FALSE, parentheses, `+ - * / %` and casts that
/// keep the value.
fn value(tokens: &[Token]) -> Value {
    if tokens.is_empty() {
        return Value::Undefined;
    }
    if wrapped(tokens) {
        return value(&tokens[1..tokens.len() - 1]);
    }
    // unsafe.ts:510: `N'a'` (national).
    if tokens.len() == 2
        && tokens[0].kind == TokenKind::Word
        && tokens[1].kind == TokenKind::String
        && tokens[0].to == tokens[1].from
    {
        return if tokens[0].upper == "N" { value(&tokens[1..2]) } else { Value::Undefined };
    }
    if tokens.len() == 1 {
        let t = &tokens[0];
        if t.kind == TokenKind::Number {
            return number_literal(&t.text).map_or(Value::Undefined, Value::Num);
        }
        // unsafe.ts:516: `E'a'` (escapes: only without any).
        let text = if t.kind == TokenKind::String && !t.text.contains('\\') {
            t.text.trim_start_matches(['E', 'e']).to_string()
        } else {
            t.text.clone()
        };
        if t.kind == TokenKind::String && text.starts_with('\'') && text.ends_with('\'') && text.len() > 1 {
            let inner = &text[1..text.len() - 1];
            return Value::Str(inner.replace("''", "'"));
        }
        if t.kind == TokenKind::Word {
            return match t.upper.as_str() {
                "NULL" => Value::Null,
                "TRUE" => Value::Bool(true),
                "FALSE" => Value::Bool(false),
                _ => Value::Undefined,
            };
        }
        return Value::Undefined;
    }
    let depth = depths(tokens);
    // unsafe.ts:526-537: the rightmost operator splits first: left-associative.
    for ops in [vec!["+", "-"], vec!["*", "/", "%"]] {
        for i in (1..tokens.len()).rev() {
            let t = &tokens[i];
            if depth[i] != 0
                || t.kind != TokenKind::Punct
                || !ops.contains(&t.text.as_str())
                || !ends_operand(tokens.get(i - 1))
            {
                continue;
            }
            let a = value(&tokens[..i]);
            let b = value(&tokens[i + 1..]);
            if a == Value::Undefined || b == Value::Undefined {
                return Value::Undefined;
            }
            if a == Value::Null || b == Value::Null {
                return Value::Null;
            }
            return match (a, b) {
                (Value::Num(x), Value::Num(y)) => arithmetic(&t.text, x, y).map_or(Value::Undefined, Value::Num),
                _ => Value::Undefined,
            };
        }
    }
    // unsafe.ts:538-544: `CAST(<expr> AS <type>)`.
    if is_word(tokens.first(), "CAST") && wrapped(&tokens[1..]) {
        let inner = &tokens[2..tokens.len() - 1];
        let d = depths(inner);
        let as_at = inner.iter().enumerate().position(|(i, t)| d[i] == 0 && is_word(Some(t), "AS"));
        return match as_at {
            Some(a) if a > 0 => cast(value(&inner[..a]), &inner[a + 1..]),
            _ => Value::Undefined,
        };
    }
    // unsafe.ts:545-548: `<expr>::<type>`, binding tighter than a sign (`-1::int`).
    for i in (1..tokens.len()).rev() {
        if depth[i] == 0 && tokens[i].text == "::" {
            return cast(value(&tokens[..i]), &tokens[i + 1..]);
        }
    }
    let sign = &tokens[0].text;
    if sign == "-" || sign == "+" {
        let v = value(&tokens[1..]);
        if v == Value::Null {
            return Value::Null;
        }
        return match v {
            Value::Num(n) => Value::Num(if sign == "-" { -n } else { n }),
            _ => Value::Undefined,
        };
    }
    Value::Undefined
}

/// unsafe.ts:557-568 `compare`: order of two constants; `None` when they are
/// not comparable for certain (different types, or strings a collation may
/// order or equate differently).
fn compare(a: Value, b: Value, equality_only: bool) -> Option<Ordering> {
    if a == Value::Undefined || b == Value::Undefined || a == Value::Null || b == Value::Null {
        return None;
    }
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => {
            if x == y {
                return Some(Ordering::Equal);
            }
            // unsafe.ts:564: case-insensitive collations (MySQL's default) equate these.
            if x.to_lowercase() == y.to_lowercase() || !equality_only {
                return None;
            }
            Some(Ordering::Greater)
        }
        (Value::Num(x), Value::Num(y)) => x.partial_cmp(&y).map(core_ordering),
        (Value::Bool(x), Value::Bool(y)) => Some(core_ordering(x.cmp(&y))),
        _ => None,
    }
}

fn core_ordering(o: std::cmp::Ordering) -> Ordering {
    match o {
        std::cmp::Ordering::Less => Ordering::Less,
        std::cmp::Ordering::Equal => Ordering::Equal,
        std::cmp::Ordering::Greater => Ordering::Greater,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ordering {
    Less,
    Equal,
    Greater,
}

/// unsafe.ts:570-579 `COMPARE`.
fn compare_op(symbol: &str, c: Ordering) -> Option<bool> {
    Some(match symbol {
        "=" => c == Ordering::Equal,
        "<>" | "!=" => c != Ordering::Equal,
        "<" => c == Ordering::Less,
        ">" => c == Ordering::Greater,
        "<=" => c != Ordering::Greater,
        ">=" => c != Ordering::Less,
        _ => return None,
    })
}

/// unsafe.ts:582-588 `likePattern`: a LIKE pattern matched by hand (`%` any
/// run, `_` one character); `insensitive` folds both sides first.
fn like_match(pattern: &str, text: &str, insensitive: bool) -> bool {
    fn go(p: &[char], t: &[char], memo: &mut HashMap<(usize, usize), bool>) -> bool {
        let k = (p.len(), t.len());
        if let Some(&v) = memo.get(&k) {
            return v;
        }
        let v = match p.first() {
            None => t.is_empty(),
            Some('%') => go(&p[1..], t, memo) || (!t.is_empty() && go(p, &t[1..], memo)),
            Some('_') => !t.is_empty() && go(&p[1..], &t[1..], memo),
            Some(&c) => t.first() == Some(&c) && go(&p[1..], &t[1..], memo),
        };
        memo.insert(k, v);
        v
    }
    let fold = |s: &str| {
        if insensitive { s.to_lowercase().chars().collect::<Vec<char>>() } else { s.chars().collect::<Vec<char>>() }
    };
    let mut memo = HashMap::new();
    go(&fold(pattern), &fold(text), &mut memo)
}

/// unsafe.ts:591-601: words of a sub-SELECT that make its result depend on data.
const SELECT_SOURCES: [&str; 9] = ["FROM", "WHERE", "HAVING", "LIMIT", "OFFSET", "FETCH", "GROUP", "UNION", "EXCEPT"];

/// unsafe.ts:603-689 `term`.
fn term(tokens: &[Token]) -> Option<bool> {
    if tokens.is_empty() {
        return None;
    }
    let first = &tokens[0];
    if is_word(Some(first), "NOT") {
        return term(&tokens[1..]).map(|inner| !inner);
    }
    if wrapped(tokens) {
        return evaluate(&tokens[1..tokens.len() - 1]);
    }
    // unsafe.ts:613: `EXISTS (SELECT 1)`: a SELECT without a source always has a row.
    if is_word(Some(first), "EXISTS") && wrapped(&tokens[1..]) {
        let inner = &tokens[2..tokens.len() - 1];
        let d = depths(inner);
        let constant = is_word(inner.first(), "SELECT")
            && !inner
                .iter()
                .enumerate()
                .any(|(i, t)| d[i] == 0 && t.kind == TokenKind::Word && SELECT_SOURCES.contains(&t.upper.as_str()));
        return constant.then_some(true);
    }
    let depth = depths(tokens);
    let at = |word: &str| tokens.iter().enumerate().position(|(i, t)| i > 0 && depth[i] == 0 && is_word(Some(t), word));
    // unsafe.ts:622: whether NOT precedes the operator word at `i`.
    let negated = |i: usize| is_word(tokens.get(i.wrapping_sub(1)), "NOT");

    // unsafe.ts:625-646: `<expr> IS [NOT] NULL / TRUE / FALSE / UNKNOWN / DISTINCT FROM <expr>`.
    if let Some(is) = at("IS").filter(|&i| i > 0) {
        let not = is_word(tokens.get(is + 1), "NOT");
        let rest = &tokens[is + if not { 2 } else { 1 }..];
        let left = &tokens[..is];
        if is_word(rest.first(), "DISTINCT") && is_word(rest.get(1), "FROM") {
            let right = &rest[2..];
            // unsafe.ts:633: NULL is not distinct from NULL: `x IS NOT DISTINCT FROM x` holds on every row.
            let same = if same_operand(left, right) { Some(true) } else { null_safe_equal(value(left), value(right)) };
            return same.map(|s| s == not);
        }
        if rest.len() != 1 || rest[0].kind != TokenKind::Word {
            return None;
        }
        let what = rest[0].upper.as_str();
        if what == "NULL" {
            let v = value(left);
            return v.ne(&Value::Undefined).then_some((v == Value::Null) != not);
        }
        if what != "TRUE" && what != "FALSE" && what != "UNKNOWN" {
            return None;
        }
        // unsafe.ts:641: an unknown left side (`NULL IS UNKNOWN`) counts as not constant.
        let truth = term(left)?;
        return Some((what != "UNKNOWN" && truth == (what == "TRUE")) != not);
    }

    // unsafe.ts:648-667: `<expr> [NOT] BETWEEN <expr> AND <expr>`.
    if let Some(between) = at("BETWEEN").filter(|&i| i > 0) {
        let not = negated(between);
        let and =
            tokens.iter().enumerate().position(|(i, t)| i > between && depth[i] == 0 && is_word(Some(t), "AND"))?;
        let operand = &tokens[..if not { between - 1 } else { between }];
        let low = &tokens[between + 1..and];
        let high = &tokens[and + 1..];
        // unsafe.ts:657: `x BETWEEN x AND x`, like `x = x`.
        if same_operand(operand, low) && same_operand(operand, high) {
            return Some(!not);
        }
        let v = value(operand);
        let lo = compare(v.clone(), value(low), false)?;
        let hi = compare(v, value(high), false)?;
        return Some(if lo != Ordering::Less && hi != Ordering::Greater { !not } else { not });
    }

    // unsafe.ts:669-683: `<expr> [NOT] IN (<expr>, …)`.
    if let Some(in_at) = at("IN").filter(|&i| i > 0) {
        let not = negated(in_at);
        let list = &tokens[in_at + 1..];
        if !wrapped(list) || is_word(list.get(1), "SELECT") {
            return None;
        }
        let v = value(&tokens[..if not { in_at - 1 } else { in_at }]);
        if v == Value::Undefined || v == Value::Null {
            return None;
        }
        let items: Vec<Value> = comma_list(&list[1..list.len() - 1]).iter().map(|i| value(i)).collect();
        if items.contains(&Value::Undefined) {
            return None;
        }
        let order: Vec<Option<Ordering>> = items.iter().map(|i| compare(v.clone(), i.clone(), true)).collect();
        if order.contains(&Some(Ordering::Equal)) {
            return Some(!not);
        }
        // unsafe.ts:680: a NULL item (or an uncertain comparison) leaves a miss unknown.
        if items.contains(&Value::Null) || order.contains(&None) {
            return None;
        }
        return Some(not);
    }

    // unsafe.ts:685-697: `<expr> [NOT] LIKE / ILIKE <pattern>`.
    let like = [at("LIKE"), at("ILIKE")].into_iter().flatten().max();
    if let Some(like) = like.filter(|&i| i > 0) {
        if at("ESCAPE").is_some_and(|i| i > 0) {
            return None;
        }
        let not = negated(like);
        let v = value(&tokens[..if not { like - 1 } else { like }]);
        let p = value(&tokens[like + 1..]);
        let (Value::Str(v), Value::Str(p)) = (v, p) else {
            return None;
        };
        let insensitive = like_match(&p, &v, true);
        // unsafe.ts:694: LIKE's case sensitivity is the collation's: only agreeing answers are certain.
        let matches = if is_word(tokens.get(like), "ILIKE") { insensitive } else { like_match(&p, &v, false) };
        if matches != insensitive {
            return None;
        }
        return Some(matches != not);
    }

    // unsafe.ts:699-710: `<expr> <op> <expr>`.
    let op = tokens.iter().enumerate().position(|(i, t)| {
        i > 0
            && depth[i] == 0
            && t.kind == TokenKind::Punct
            && matches!(t.text.as_str(), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=")
    });
    if let Some(op) = op.filter(|&i| i > 0) {
        // unsafe.ts:702: MySQL's null-safe `<=>` lexes as `<=` `>`.
        let next = tokens.get(op + 1);
        if tokens[op].text == "<=" && next.is_some_and(|n| n.text == ">") && next.unwrap().from == tokens[op].to {
            if same_operand(&tokens[..op], &tokens[op + 2..]) {
                return Some(true);
            }
            return null_safe_equal(value(&tokens[..op]), value(&tokens[op + 2..]));
        }
        let left = &tokens[..op];
        let right = &tokens[op + 1..];
        let symbol = tokens[op].text.as_str();
        let equality = matches!(symbol, "=" | "<>" | "!=");
        if let Some(c) = compare(value(left), value(right), equality) {
            return compare_op(symbol, c);
        }
        // unsafe.ts:708: `id = id` is true (`id <> id` false) on every row where id is not NULL.
        return same_operand(left, right).then_some(compare_op(symbol, Ordering::Equal).unwrap_or(false));
    }

    // unsafe.ts:712-716: a bare constant: numbers are true unless 0 (MySQL,
    // SQLite). NULL is unknown, not false.
    let v = value(tokens);
    match v {
        Value::Num(n) => Some(n != 0.0),
        Value::Bool(b) => Some(b),
        _ => None,
    }
}

// format.ts: Reformat Code for SQL, laid out like IDEA's default SQL code
// style: clauses on their own lines, select / set / values items one per
// line aligned after their keyword, joins indented under FROM, AND / OR of
// WHERE right-aligned, subqueries aligned after their parenthesis, CREATE
// TABLE bodies one definition per line. Client commands (SQL Server's GO,
// SQL*Plus's /, MySQL's DELIMITER) stay as written and end the statement
// before them (format.ts:1-18).

/// format.ts:23-26 `SqlEdit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlEdit {
    pub from: u32,
    pub to: u32,
    pub insert: String,
}

/// format.ts:36-43: a token or a comment, one stream of items.
#[derive(Clone, Debug)]
struct Item {
    kind: ItemKind,
    text: String,
    upper: String,
    from: u32,
    to: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ItemKind {
    Word,
    Quoted,
    String,
    Number,
    Param,
    Punct,
    Comment,
}

impl ItemKind {
    fn of(t: &Token) -> Self {
        match t.kind {
            TokenKind::Word => ItemKind::Word,
            TokenKind::Quoted => ItemKind::Quoted,
            TokenKind::String => ItemKind::String,
            TokenKind::Number => ItemKind::Number,
            TokenKind::Param => ItemKind::Param,
            TokenKind::Punct => ItemKind::Punct,
        }
    }
}

/// format.ts:70 `SqlCaseStyle`, the Code Style > SQL > Case settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SqlCaseStyle {
    pub keywords: SqlWordCase,
    pub identifiers: SqlWordCase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqlWordCase {
    Keep,
    Upper,
    Lower,
}

#[cfg(test)]
const KEEP_CASE: SqlCaseStyle = SqlCaseStyle { keywords: SqlWordCase::Keep, identifiers: SqlWordCase::Keep };

fn apply_case(text: &str, case: SqlWordCase) -> String {
    match case {
        SqlWordCase::Upper => text.to_uppercase(),
        SqlWordCase::Lower => text.to_lowercase(),
        SqlWordCase::Keep => text.to_string(),
    }
}

/// format.ts:55-58: edits formatting every statement (or those overlapping `range`).
pub fn format_sql(text: &str, driver: SqlDriver, range: Option<(u32, u32)>, word_case: SqlCaseStyle) -> Vec<SqlEdit> {
    let lexed = lex(text, driver);
    let mut items: Vec<Item> = lexed
        .tokens
        .iter()
        .map(|t| Item { kind: ItemKind::of(t), text: t.text.clone(), upper: t.upper.clone(), from: t.from, to: t.to })
        .collect();
    for c in &lexed.comments {
        items.push(Item {
            kind: ItemKind::Comment,
            text: text[u16::char_at(text, c.from)..u16::char_at(text, c.to)].to_string(),
            upper: String::new(),
            from: c.from,
            to: c.to,
        });
    }
    items.sort_by_key(|i| i.from);

    let mut edits: Vec<SqlEdit> = Vec::new();
    let mut statement: Vec<Item> = Vec::new();
    let mut depth = 0i32;
    let mut delimiter = ";".to_string();
    let mut i = 0usize;
    while i < items.len() {
        let it = &items[i];
        if let Some(after) = separator_end(text, &items, i, driver) {
            flush(text, &mut statement, driver, word_case, range, &mut edits);
            depth = 0;
            i = after;
            continue;
        }
        // format.ts:87-91: MySQL's DELIMITER as the mysql client reads it,
        // first on its line at the start of a statement.
        let command = if driver == SqlDriver::Mysql && statement.iter().all(|s| s.kind == ItemKind::Comment) {
            delimiter_command(text, &items, i)
        } else {
            None
        };
        if let Some((new_delimiter, next)) = command {
            statement.clear();
            delimiter = new_delimiter;
            i = next;
            continue;
        }
        if delimiter != ";" && it.kind != ItemKind::Comment {
            // format.ts:94-108: one statement up to the delimiter, `;` of a
            // routine body included; the delimiter stays as written.
            let end = delimiter_at(text, &items, i, &delimiter);
            let mut j = i;
            while j < items.len() && items[j].to <= end {
                statement.push(items[j].clone());
                j += 1;
            }
            // format.ts:99: `end$$`: the delimiter ends a word.
            if j < items.len() && items[j].from < end {
                statement.push(part(&items[j], items[j].from, end, text, driver));
            }
            flush(text, &mut statement, driver, word_case, range, &mut edits);
            let resume = end + delimiter.chars().count() as u32;
            while j < items.len() && items[j].to <= resume {
                j += 1;
            }
            if j < items.len() && items[j].from < resume {
                items[j] = part(&items[j], resume, items[j].to, text, driver);
            }
            i = j;
            continue;
        }
        let it = it.clone();
        let is_punct = it.kind == ItemKind::Punct;
        statement.push(it.clone());
        if is_punct {
            let t = it.text.as_str();
            if t == "(" {
                depth += 1;
            } else if t == ")" {
                depth = (depth - 1).max(0);
            } else if t == ";" && depth == 0 {
                flush(text, &mut statement, driver, word_case, range, &mut edits);
            }
        }
        i += 1;
    }
    flush(text, &mut statement, driver, word_case, range, &mut edits);
    edits
}

/// format.ts:59-76: format `statement`'s items as one edit.
fn flush(
    text: &str,
    statement: &mut Vec<Item>,
    driver: SqlDriver,
    word_case: SqlCaseStyle,
    range: Option<(u32, u32)>,
    edits: &mut Vec<SqlEdit>,
) {
    let done = std::mem::take(statement);
    // format.ts:70: comments before a statement stay where they are.
    let Some(a) = done.iter().position(|it| it.kind != ItemKind::Comment) else { return };
    let first_from = done[a].from;
    let last_to = done.last().unwrap().to;
    if let Some((from, to)) = range
        && (last_to < from || first_from > to)
    {
        return;
    }
    // format.ts:73: the line's own indentation, when it is only blanks.
    let first_char = u16::char_at(text, first_from);
    let line_start = text[..first_char].rfind('\n').map_or(0, |p| p + 1);
    let lead = text[line_start..first_char].to_string();
    let indent = if lead.chars().all(|c| c == ' ' || c == '\t') { lead } else { String::new() };
    edits.push(SqlEdit {
        from: first_from,
        to: last_to,
        insert: format_statement(&done[a..], &indent, driver, word_case),
    });
}

/// format.ts:113 `lineEnd`, in char indices.
fn line_end(text: &str, at: usize) -> usize {
    match text[at..].find('\n') {
        Some(i) => at + i,
        None => text.len(),
    }
}

/// `text.indexOf(pat, from)` in UTF-16 coordinates.
fn u16_find(text: &str, from: u32, pat: &str) -> Option<u32> {
    let p: Vec<u16> = pat.encode_utf16().collect();
    let u: Vec<u16> = text.encode_utf16().collect();
    let from16 = (from as usize).min(u.len());
    (from16..=u.len().saturating_sub(p.len())).find(|&i| u[i..].starts_with(&p)).map(|i| i as u32)
}

fn u16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// format.ts:121-138 `separatorEnd`: after a client's separator line, the
/// index of the next item; SQL Server's `GO [count]` alone on its line
/// (comments aside); SQL*Plus's `/` alone on its line.
fn separator_end(text: &str, items: &[Item], i: usize, driver: SqlDriver) -> Option<usize> {
    let it = items.get(i)?;
    let go = driver == SqlDriver::SqlServer && it.kind == ItemKind::Word && it.upper == "GO";
    let slash = driver == SqlDriver::Oracle && is_p(it, "/");
    let line_start = text[..u16::char_at(text, it.from)].rfind('\n').map_or(0, |p| p + 1);
    if (!go && !slash) || !text[line_start..u16::char_at(text, it.from)].trim().is_empty() {
        return None;
    }
    let end = line_end(text, u16::char_at(text, it.to));
    if slash {
        let rest = &text[u16::char_at(text, it.to)..end];
        return rest.trim().is_empty().then_some(i + 1);
    }
    let mut next = i + 1;
    if let Some(count) = items.get(next)
        && count.kind == ItemKind::Number
        && (count.from as usize) < end
        && count.text.chars().all(|c| c.is_ascii_digit())
    {
        next += 1;
    }
    let mut k = next;
    while k < items.len() && (items[k].from as usize) < end {
        if items[k].kind != ItemKind::Comment {
            return None;
        }
        k += 1;
    }
    Some(next)
}

/// format.ts:145-170 `delimiterCommand`: MySQL's `DELIMITER x` as the mysql
/// client reads it; the delimiter it sets (unquoted up to a blank, or
/// quoted) and the index after its line.
fn delimiter_command(text: &str, items: &[Item], i: usize) -> Option<(String, usize)> {
    let it = items.get(i)?;
    if it.kind != ItemKind::Word || it.upper != "DELIMITER" {
        return None;
    }
    let line_start16 = text[..u16::char_at(text, it.from)].rfind('\n').map_or(0, |p| p + 1);
    let from16 = u16_len(&text[..line_start16]);
    for k in (0..i).rev() {
        if items[k].to <= from16 {
            break;
        }
        if items[k].kind != ItemKind::Comment {
            return None;
        }
    }
    let end = line_end(text, u16::char_at(text, it.to));
    let rest = &text[u16::char_at(text, it.to)..end];
    let arg = rest.trim();
    let quote = arg.chars().next().filter(|c| matches!(c, '\'' | '"' | '`'));
    let delimiter = match quote {
        Some(q) => {
            let close = arg[q.len_utf8()..].find(q).map(|p| p + q.len_utf8());
            arg[1..close.filter(|c| *c >= 1).unwrap_or(1)].to_string()
        }
        None => arg.split([' ', '\t']).next().unwrap_or("").to_string(),
    };
    if !rest.starts_with([' ', '\t']) || delimiter.is_empty() {
        return None;
    }
    let mut next = i + 1;
    while next < items.len() && (items[next].from as usize) < end {
        next += 1;
    }
    Some((delimiter, next))
}

/// format.ts:175-190 `delimiterAt`: where the next `delimiter` from item `i`
/// on starts outside strings, quoted names and comments; else the end.
fn delimiter_at(text: &str, items: &[Item], i: usize, delimiter: &str) -> u32 {
    let mut k = i;
    let mut at = u16_find(text, items[i].from, delimiter);
    while let Some(a) = at {
        while k < items.len() && items[k].to <= a {
            k += 1;
        }
        let mut opaque = None;
        let mut m = k;
        while m < items.len() && items[m].from < a + u16_len(delimiter) && opaque.is_none() {
            if matches!(items[m].kind, ItemKind::String | ItemKind::Quoted | ItemKind::Comment) {
                opaque = Some(items[m].to);
            }
            m += 1;
        }
        match opaque {
            Some(to) => at = u16_find(text, to, delimiter),
            None => return a,
        }
    }
    u16_len(text)
}

/// format.ts:193-198 `part`: the part of `it` from `from` to `to`.
fn part(it: &Item, from: u32, to: u32, text: &str, driver: SqlDriver) -> Item {
    let t = &text[u16::char_at(text, from)..u16::char_at(text, to)];
    Item {
        kind: it.kind,
        text: t.to_string(),
        upper: if it.kind == ItemKind::Word { driver.word_upper(t) } else { t.to_string() },
        from,
        to,
    }
}

/// format.ts:200-216: the clause words written on their own lines.
const NEWLINE_CLAUSES: [&str; 15] = [
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP",
    "HAVING",
    "ORDER",
    "LIMIT",
    "OFFSET",
    "WINDOW",
    "RETURNING",
    "VALUES",
    "SET",
    "UNION",
    "INTERSECT",
    "EXCEPT",
];
const JOIN_START: [&str; 8] = ["JOIN", "LEFT", "RIGHT", "FULL", "INNER", "CROSS", "NATURAL", "STRAIGHT_JOIN"];
const JOIN_MODIFIERS: [&str; 6] = ["LEFT", "RIGHT", "FULL", "INNER", "CROSS", "NATURAL"];
/// format.ts:224: clauses whose AND / OR start a line.
const AND_OR_CLAUSES: [&str; 3] = ["WHERE", "HAVING", "QUALIFY"];
/// format.ts:226: where a list item continues: the width of `select `, `from `, `set `, `values `.
fn item_column(clause: &str) -> Option<usize> {
    match clause {
        "SELECT" => Some(7),
        "FROM" => Some(5),
        "SET" => Some(4),
        "VALUES" => Some(7),
        _ => None,
    }
}
/// format.ts:228: keywords written like functions: `cast(x as int)`.
const CALL_KEYWORDS: [&str; 1] = ["CAST"];

#[derive(Clone, Copy, PartialEq)]
enum FrameKind {
    Query,
    Create,
    Plain,
}

struct Frame {
    kind: FrameKind,
    indent: usize,
    clause: Option<String>,
    count: usize,
    between: bool,
}

/// format.ts:242-244: words outside the reserved list that read as keywords
/// wherever they are not a qualified name.
const MORE_KEYWORDS: [&str; 35] = [
    "ADD",
    "ALTER",
    "AUTO_INCREMENT",
    "AUTOINCREMENT",
    "BEGIN",
    "CASCADE",
    "COMMIT",
    "CONFLICT",
    "DATABASE",
    "DO",
    "DISTINCT",
    "DROP",
    "ESCAPE",
    "EXPLAIN",
    "IF",
    "IGNORE",
    "INDEX",
    "KEY",
    "LIMIT",
    "MERGE",
    "NOTHING",
    "NULLS",
    "OFFSET",
    "OVER",
    "PARTITION",
    "RECURSIVE",
    "RENAME",
    "REPLACE",
    "RESTRICT",
    "RETURNING",
    "ROLLBACK",
    "SCHEMA",
    "TEMPORARY",
    "TRUNCATE",
    "VIEW",
];

/// format.ts:261 `CLAUSE_WORDS` (dialect.ts:73-79).
const CLAUSE_WORDS: [&str; 52] = [
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP",
    "ORDER",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "JOIN",
    "INNER",
    "LEFT",
    "RIGHT",
    "FULL",
    "CROSS",
    "NATURAL",
    "OUTER",
    "ON",
    "USING",
    "SET",
    "VALUES",
    "RETURNING",
    "INTO",
    "WINDOW",
    "FETCH",
    "FOR",
    "LATERAL",
    "AS",
    "WITH",
    "UPDATE",
    "DELETE",
    "INSERT",
    "AND",
    "OR",
    "NOT",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "CASE",
    "BY",
    "ASC",
    "DESC",
    "IS",
    "IN",
    "LIKE",
    "ILIKE",
    "BETWEEN",
    "EXISTS",
    "NULL",
];

/// format.ts:246-259 `keywordsOf`: the words Reformat Code treats as keywords.
fn is_format_keyword(upper: &str, driver: SqlDriver) -> bool {
    if !upper.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
        return false;
    }
    let phrase_word = |list: &[String]| list.iter().any(|p| p.split(' ').any(|w| w == upper));
    CLAUSE_WORDS.contains(&upper)
        || MORE_KEYWORDS.contains(&upper)
        || phrase_word(&driver.statement_starters().iter().map(|s| s.to_string()).collect::<Vec<_>>())
        || phrase_word(&driver.join_keywords())
        || phrase_word(&driver.predicate_keywords())
}

/// format.ts:268-291 `casedWord`: `it`'s text in the configured case; a
/// keyword (not part of a qualified name such as `t.key`) takes the keyword
/// case, any other unquoted name the identifier case, except on ClickHouse
/// (case-sensitive names), for bind parameters and Snowflake paths.
fn cased_word(
    it: &Item,
    prev: Option<&Item>,
    next: Option<&Item>,
    driver: SqlDriver,
    word_case: SqlCaseStyle,
) -> String {
    if it.kind != ItemKind::Word
        || (word_case.keywords == SqlWordCase::Keep && word_case.identifiers == SqlWordCase::Keep)
    {
        return it.text.clone();
    }
    if is_p_opt(prev, ":") || is_p_opt(prev, "@") || is_p_opt(prev, "$") {
        return it.text.clone();
    }
    let qualified = is_p_opt(prev, ".") || is_p_opt(next, ".") || is_p_opt(prev, "::");
    let keyword = !qualified && (is_reserved(&it.text, driver) || is_format_keyword(&it.upper, driver));
    if keyword {
        return apply_case(&it.text, word_case.keywords);
    }
    if !(it.text.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && it.text.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$'))
    {
        return it.text.clone();
    }
    if driver == SqlDriver::Clickhouse {
        return it.text.clone();
    }
    if driver == SqlDriver::Duckdb {
        // format.ts:286: DuckDB folds each letter run of a name.
        return fold_runs(&it.text, word_case.identifiers);
    }
    apply_case(&it.text, word_case.identifiers)
}

fn fold_runs(text: &str, case: SqlWordCase) -> String {
    let mut out = String::new();
    let mut run = String::new();
    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            run.push(c);
        } else {
            if !run.is_empty() {
                out.push_str(&apply_case(&run, case));
                run.clear();
            }
            out.push(c);
        }
    }
    if !run.is_empty() {
        out.push_str(&apply_case(&run, case));
    }
    out
}

fn is_p(t: &Item, p: &str) -> bool {
    t.kind == ItemKind::Punct && t.text == p
}

fn is_p_opt(t: Option<&Item>, p: &str) -> bool {
    t.is_some_and(|t| is_p(t, p))
}

/// format.ts:294-414 `formatStatement`.
fn format_statement(items: &[Item], base: &str, driver: SqlDriver, word_case: SqlCaseStyle) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    macro_rules! newline {
        ($column:expr) => {{
            lines.push(line.trim_end().to_string());
            line = " ".repeat($column);
        }};
    }
    let at_line_start = |line: &str| line.trim().is_empty();
    let create = is_create_table(items);
    let mut frames: Vec<Frame> =
        vec![Frame { kind: FrameKind::Query, indent: 0, clause: None, count: 0, between: false }];
    let mut prev: Option<Item> = None;
    let mut unary = false;
    // format.ts:305: the last token was a `;` inside the statement: the next
    // statement of a routine body starts a line.
    let mut ended = false;
    let is_clause = |word: &str| -> bool {
        NEWLINE_CLAUSES.contains(&word)
            || ((driver == SqlDriver::Snowflake || driver == SqlDriver::Duckdb) && word == "QUALIFY")
    };

    for (i, it) in items.iter().enumerate() {
        let frame_idx = frames.len() - 1;
        let word = if it.kind == ItemKind::Word { it.upper.as_str() } else { "" };
        let is_query = frames[frame_idx].kind == FrameKind::Query;

        // format.ts:308-317: line breaks before the token.
        let after_line_comment = prev.as_ref().is_some_and(|p| {
            p.kind == ItemKind::Comment
                && (p.text.starts_with("--") || p.text.starts_with('#') || p.text.starts_with("//"))
        });
        let clause_static = |w: &str| -> Option<String> { Some(w.to_string()) };
        if after_line_comment {
            let column = if is_query {
                frames[frame_idx]
                    .clause
                    .as_deref()
                    .and_then(item_column)
                    .map(|c| frames[frame_idx].indent + c)
                    .unwrap_or(frames[frame_idx].indent)
            } else {
                frames[frame_idx].indent
            };
            newline!(column);
        } else if ended && it.kind != ItemKind::Comment {
            newline!(frames[frame_idx].indent);
        } else if it.kind == ItemKind::Punct && it.text == ")" && frames[frame_idx].kind == FrameKind::Create {
            newline!(frames[frame_idx - 1].indent);
        } else if is_query && !word.is_empty() && frames[frame_idx].count > 0 {
            if is_clause(word) {
                if !at_line_start(&line) {
                    newline!(frames[frame_idx].indent);
                }
            } else if word == "ON" && frames[frame_idx].clause.as_deref() == Some("VALUES") {
                newline!(frames[frame_idx].indent);
            } else if JOIN_START.contains(&word)
                && !JOIN_MODIFIERS.contains(&prev.as_ref().map(|p| p.upper.as_str()).unwrap_or(""))
                && frames[frame_idx].clause.as_deref() == Some("FROM")
            {
                newline!(frames[frame_idx].indent + 9);
            } else if (word == "AND" || word == "OR")
                && frames[frame_idx].clause.as_deref().is_some_and(|c| AND_OR_CLAUSES.contains(&c))
            {
                if word == "AND" && frames[frame_idx].between {
                    frames[frame_idx].between = false;
                } else {
                    newline!(frames[frame_idx].indent + if word == "AND" { 2 } else { 3 });
                }
            } else if (word == "INSERT" || word == "UPDATE" || word == "DELETE") && is_p_opt(prev.as_ref(), ")") {
                // format.ts:315: the statement after `with x as (...)`.
                newline!(frames[frame_idx].indent);
            }
        }

        // format.ts:319-325: the token itself; a comma after a line comment
        // moves before it (`a, -- why`).
        if after_line_comment && is_p(it, ",") {
            if let Some(p) = prev.as_ref()
                && let Some(last) = lines.last_mut()
                && let Some(at) = last.rfind(&p.text)
            {
                let moved = format!("{}, {}", last[..at].trim_end(), &last[at..]);
                *last = moved;
            }
        } else {
            if !at_line_start(&line)
                && !(driver == SqlDriver::Snowflake && is_tight_path(prev.as_ref(), it))
                && space_before(prev.as_ref(), it, i.checked_sub(2).and_then(|k| items.get(k)), unary, driver)
            {
                line.push(' ');
            }
            line.push_str(&cased_word(it, prev.as_ref(), items.get(i + 1), driver, word_case));
        }
        unary = it.kind == ItemKind::Punct
            && (it.text == "-" || it.text == "+")
            && prev.as_ref().is_none_or(|p| is_operator_like(p, driver));

        // format.ts:329-350: bookkeeping and breaks after the token.
        frames[frame_idx].count += 1;
        if it.kind != ItemKind::Comment {
            ended = is_p(it, ";") && frames.len() == 1;
        }
        if ended {
            frames[frame_idx].clause = None;
            frames[frame_idx].between = false;
        }
        if is_query && !word.is_empty() {
            if is_clause(word) {
                frames[frame_idx].clause = clause_static(word);
            } else if word == "ON" && frames[frame_idx].clause.as_deref() == Some("VALUES") {
                frames[frame_idx].clause = Some("CONFLICT".into());
            }
            if word == "BETWEEN" {
                frames[frame_idx].between = true;
            }
        }
        if it.kind == ItemKind::Punct && it.text == "(" {
            let next = items.get(i + 1);
            if create && frames.len() == 1 && is_create_body_paren(items, i) {
                // format.ts:337-341: `create table t`, body one definition per line.
                line = line[..line.chars().count().saturating_sub(1)].trim_end().to_string();
                newline!(frames[frame_idx].indent);
                line.push('(');
                let indent = frames[frame_idx].indent + 4;
                frames.push(Frame { kind: FrameKind::Create, indent, clause: None, count: 0, between: false });
                newline!(indent);
            } else if next.is_some_and(|n| {
                n.kind == ItemKind::Word
                    && (n.upper == "SELECT" || n.upper == "WITH" || (driver == SqlDriver::Duckdb && n.upper == "FROM"))
            }) {
                frames.push(Frame {
                    kind: FrameKind::Query,
                    indent: line.chars().count(),
                    clause: None,
                    count: 0,
                    between: false,
                });
            } else {
                frames.push(Frame {
                    kind: FrameKind::Plain,
                    indent: frames[frame_idx].indent,
                    clause: None,
                    count: 0,
                    between: false,
                });
            }
        } else if it.kind == ItemKind::Punct && it.text == ")" && frames.len() > 1 {
            frames.pop();
        } else if it.kind == ItemKind::Punct && it.text == "," {
            if at_line_start(&line) {
                // format.ts:352: already broken after a line comment.
            } else if frames[frame_idx].kind == FrameKind::Create {
                newline!(frames[frame_idx].indent);
            } else if frames[frame_idx].kind == FrameKind::Query
                && let Some(c) = frames[frame_idx].clause.as_deref().and_then(item_column)
            {
                newline!(frames[frame_idx].indent + c);
            }
        }
        prev = Some(it.clone());
    }
    lines.push(line.trim_end().to_string());
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                l.trim_start().to_string()
            } else if l.is_empty() {
                l.clone()
            } else {
                format!("{base}{l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// format.ts:418-420 `isOperatorLike`.
fn is_operator_like(t: &Item, driver: SqlDriver) -> bool {
    if t.kind == ItemKind::Punct {
        return t.text != ")";
    }
    t.kind == ItemKind::Word && is_reserved(&t.text, driver)
}

/// format.ts:423-431 `isTightPath`: Snowflake `col:key` / `col['key']`: a
/// colon or bracket written without spaces stays so.
fn is_tight_path(prev: Option<&Item>, it: &Item) -> bool {
    prev.is_some_and(|p| {
        p.to == it.from
            && (is_p(it, ":")
                || is_p(p, ":")
                || is_p(it, "[")
                || is_p(p, "[")
                || is_p(it, "]")
                || is_p(it, "!")
                || is_p(p, "!"))
    })
}

/// format.ts:433-448 `spaceBefore`.
fn space_before(prev: Option<&Item>, it: &Item, before_prev: Option<&Item>, unary: bool, driver: SqlDriver) -> bool {
    let Some(prev) = prev else { return false };
    if unary {
        return false;
    }
    if it.kind == ItemKind::Comment || prev.kind == ItemKind::Comment {
        return true;
    }
    if it.kind == ItemKind::Punct && matches!(it.text.as_str(), "," | ";" | ")" | "." | "::") {
        return false;
    }
    if prev.kind == ItemKind::Punct && matches!(prev.text.as_str(), "(" | "." | "::") {
        return false;
    }
    if it.kind == ItemKind::Punct && it.text == "(" {
        if prev.kind == ItemKind::Word && CALL_KEYWORDS.contains(&prev.upper.as_str()) {
            return false;
        }
        if prev.kind == ItemKind::Word && !is_reserved(&prev.text, driver) {
            return is_insert_target(before_prev);
        }
        if prev.kind == ItemKind::Quoted {
            return is_insert_target(before_prev);
        }
        return true;
    }
    !(it.kind == ItemKind::Punct && it.text == "*" && prev.kind == ItemKind::Punct && prev.text == ".")
}

/// format.ts:451-455 `isInsertTarget`: `into users (` - a column list,
/// written with a space.
fn is_insert_target(before_prev: Option<&Item>) -> bool {
    before_prev
        .is_some_and(|b| b.kind == ItemKind::Word && (b.upper == "INTO" || b.upper == "TABLE" || b.upper == "EXISTS"))
}

/// format.ts:458-462 `isCreateTable`.
fn is_create_table(items: &[Item]) -> bool {
    let words: Vec<&str> =
        items.iter().filter(|t| t.kind == ItemKind::Word).take(3).map(|t| t.upper.as_str()).collect();
    words.first() == Some(&"CREATE") && words.contains(&"TABLE")
}

/// format.ts:465-470 `isCreateBodyParen`: the first top-level `(` of
/// `CREATE TABLE name (`, not `AS (select...)`.
fn is_create_body_paren(items: &[Item], i: usize) -> bool {
    if items[..i].iter().any(|t| is_p(t, "(")) {
        return false;
    }
    items
        .get(i.wrapping_sub(1))
        .is_some_and(|p| (p.kind == ItemKind::Word || p.kind == ItemKind::Quoted) && p.upper != "AS")
}

/// format.ts:473-477 `formatted`: `text` with every statement formatted.
pub fn formatted(text: &str, driver: SqlDriver, word_case: SqlCaseStyle) -> String {
    let mut out = text.to_string();
    for e in format_sql(text, driver, None, word_case).iter().rev() {
        out = format!("{}{}{}", &out[..u16::char_at(&out, e.from)], e.insert, &out[u16::char_at(&out, e.to)..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(l: &Lexed) -> Vec<String> {
        l.tokens.iter().map(|t| t.text.clone()).collect()
    }

    #[test]
    fn lexer_clickhouse_quotes_and_escapes() {
        // sql.test.ts:213-219.
        let sql = r#"select "a\\b\"c", `my column`, 'it\'s ?; text', ?"#;
        let tokens = lex(sql, SqlDriver::Clickhouse).tokens;
        assert_eq!(ident_name(&tokens[1]), r#"a\b"c"#);
        let quoted: Vec<String> = tokens.iter().filter(|t| t.kind == TokenKind::Quoted).map(ident_name).collect();
        assert_eq!(quoted, [r#"a\b"c"#.to_string(), "my column".to_string()]);
    }

    #[test]
    fn lexer_skips_comments_and_knows_literals() {
        // sql.test.ts:221-236.
        let l = lex("select 'a;b', \"Col\" -- c\nfrom t /* x */ where a::int = $1", SqlDriver::Postgres);
        assert_eq!(
            texts(&l),
            ["select", "'a;b'", ",", "\"Col\"", "from", "t", "where", "a", "::", "int", "=", "$1"]
                .map(|s| s.to_string())
                .to_vec()
        );
        assert_eq!(in_literal(&l, 9), Some(LiteralKind::String));
        assert_eq!(in_literal(&l, 23), Some(LiteralKind::Comment));
        assert_eq!(in_literal(&l, 0), None);
    }

    #[test]
    fn lexer_dialect_quoting() {
        // sql.test.ts:238-242.
        assert_eq!(
            lex("select `a b` # c\n", SqlDriver::Mysql).tokens.iter().map(|t| t.kind).collect::<Vec<_>>(),
            [TokenKind::Word, TokenKind::Quoted]
        );
        assert_eq!(
            lex("do $x$ begin; end $x$", SqlDriver::Postgres).tokens.iter().map(|t| t.kind).collect::<Vec<_>>(),
            [TokenKind::Word, TokenKind::String]
        );
        assert_eq!(in_literal(&lex("select 'abc", SqlDriver::Sqlite), 11), Some(LiteralKind::String));
    }

    #[test]
    fn lexer_escapes_and_brackets() {
        // sql.test.ts:244-257.
        for (driver, text, kind) in [
            (SqlDriver::Postgres, r#"E'it\'s; --'"#, TokenKind::String),
            (SqlDriver::Postgres, r"e'a\\'", TokenKind::String),
            (SqlDriver::Mysql, r#""say \"hi; -- \"""#, TokenKind::String),
            (SqlDriver::SqlServer, "[a]];'b]", TokenKind::Quoted),
            (SqlDriver::Sqlite, "[it's; --]", TokenKind::Quoted),
            (SqlDriver::Sqlite, "`a``;'b`", TokenKind::Quoted),
        ] {
            let tokens = lex(&format!("select {text}, x"), driver).tokens;
            assert_eq!(
                texts(&Lexed { tokens: tokens.clone(), comments: vec![] }),
                ["select".to_string(), text.to_string(), ",".to_string(), "x".to_string()]
            );
            assert_eq!(tokens[1].kind, kind);
        }
    }

    #[test]
    fn lexer_bracketed_names() {
        // sql.test.ts:259-262.
        let names = |sql: &str, driver: SqlDriver| lex(sql, driver).tokens.iter().map(ident_name).collect::<Vec<_>>();
        assert_eq!(names("[Order]] Id]", SqlDriver::SqlServer), ["Order] Id".to_string()]);
        assert_eq!(names("[a[b] `c``d`", SqlDriver::Sqlite), ["a[b".to_string(), "c`d".to_string()]);
    }

    #[test]
    fn lexer_brackets_as_punctuation() {
        // sql.test.ts:264-267.
        assert_eq!(texts(&lex("a[1]", SqlDriver::Postgres)), ["a", "[", "1", "]"]);
        assert_eq!(texts(&lex("select [na from t", SqlDriver::SqlServer)), ["select", "[", "na", "from", "t"]);
    }

    #[test]
    fn lexer_nests_sql_server_comments() {
        // sql.test.ts:269-272.
        let l = lex("/* a /* b */ c */ select 1", SqlDriver::SqlServer);
        assert_eq!(texts(&l), ["select", "1"]);
        assert_eq!(l.comments.len(), 1);
    }

    #[test]
    fn lexer_mysql_double_dash() {
        // sql.test.ts:274-285.
        assert_eq!(texts(&lex("select 5--1", SqlDriver::Mysql)), ["select", "5", "-", "-", "1"]);
        for comment in ["-- a", "--\ta", "--\n", "--"] {
            assert_eq!(texts(&lex(&format!("select 5 {comment}"), SqlDriver::Mysql)), ["select", "5"], "{comment}");
        }
        assert_eq!(lex("select 5--1", SqlDriver::Postgres).comments.len(), 1);
    }

    #[test]
    fn lexer_snowflake_strings_paths_and_stages() {
        // sql.test.ts:295-323.
        let l = lex("select $$ it's; -- $$ // c ' \n, 'a\\'b' /* d */ -- e", SqlDriver::Snowflake);
        assert_eq!(
            l.tokens.iter().map(|t| t.kind).collect::<Vec<_>>(),
            [TokenKind::Word, TokenKind::String, TokenKind::Punct, TokenKind::String]
        );
        assert_eq!(l.tokens[3].text, r"'a\'b'");
        assert_eq!(l.comments.len(), 3);
        assert_eq!(in_literal(&lex("select $$ open", SqlDriver::Snowflake), 14), Some(LiteralKind::String));
        assert_eq!(
            texts(&lex("select src:a.b::string, \"V\":k, f(x):y, a[0]:z, $1, $var", SqlDriver::Snowflake)),
            [
                "select", "src", ":", "a", ".", "b", "::", "string", ",", "\"V\"", ":", "k", ",", "f", "(", "x", ")",
                ":", "y", ",", "a", "[", "0", "]", ":", "z", ",", "$1", ",", "$var"
            ]
        );
        assert_eq!(
            texts(&lex("from @db.sch.stg/dir/f.csv, @~/x, @%t (pattern => '.*') where a = :id", SqlDriver::Snowflake)),
            [
                "from",
                "@db.sch.stg/dir/f.csv",
                ",",
                "@~/x",
                ",",
                "@%t",
                "(",
                "pattern",
                "=>",
                "'.*'",
                ")",
                "where",
                "a",
                "=",
                ":id"
            ]
        );
        // sql.test.ts:321: only Snowflake reads `//` as a comment.
        assert_eq!(lex("select 1 // 2", SqlDriver::Postgres).comments.len(), 0);
    }

    const UPPER: SqlCaseStyle = SqlCaseStyle { keywords: SqlWordCase::Upper, identifiers: SqlWordCase::Keep };
    const LOWER: SqlCaseStyle = SqlCaseStyle { keywords: SqlWordCase::Lower, identifiers: SqlWordCase::Lower };
    const BOTH_UPPER: SqlCaseStyle = SqlCaseStyle { keywords: SqlWordCase::Upper, identifiers: SqlWordCase::Upper };

    fn apply(text: &str, driver: SqlDriver) -> String {
        let mut out = text.to_string();
        for e in format_sql(text, driver, None, KEEP_CASE).iter().rev() {
            out = format!("{}{}{}", &out[..u16::char_at(&out, e.from)], e.insert, &out[u16::char_at(&out, e.to)..]);
        }
        out
    }

    #[test]
    fn format_lays_out_a_query_like_idea() {
        // format.test.ts:10-36.
        assert_eq!(
            apply(
                "SELECT u.id,u.name , count( * ) AS n FROM users u LEFT JOIN orders o ON o.user_id=u.id WHERE u.id>1 AND o.total BETWEEN 1 AND 5 OR o.status='x' GROUP BY u.id ORDER BY n DESC LIMIT 10;",
                SqlDriver::Sqlite
            ),
            [
                "SELECT u.id,",
                "       u.name,",
                "       count(*) AS n",
                "FROM users u",
                "         LEFT JOIN orders o ON o.user_id = u.id",
                "WHERE u.id > 1",
                "  AND o.total BETWEEN 1 AND 5",
                "   OR o.status = 'x'",
                "GROUP BY u.id",
                "ORDER BY n DESC",
                "LIMIT 10;",
            ]
            .join("\n")
        );
    }

    #[test]
    fn format_aligns_subqueries_and_ctes() {
        // format.test.ts:38-56.
        assert_eq!(
            apply(
                "with big as (select user_id, total from orders where total > 10) select * from big where exists (select 1 from users u where u.id = big.user_id);",
                SqlDriver::Sqlite
            ),
            [
                "with big as (select user_id,",
                "                    total",
                "             from orders",
                "             where total > 10)",
                "select *",
                "from big",
                "where exists (select 1",
                "              from users u",
                "              where u.id = big.user_id);",
            ]
            .join("\n")
        );
    }

    #[test]
    fn format_dml_and_ddl() {
        // format.test.ts:58-67.
        assert_eq!(
            apply("insert into users(email,name) values('a', -1),('b',cast(2 as text));", SqlDriver::Sqlite),
            "insert into users (email, name)\nvalues ('a', -1),\n       ('b', cast(2 as text));"
        );
        assert_eq!(
            apply("update users set name='x', email = 'y' where id=1;", SqlDriver::Sqlite),
            "update users\nset name = 'x',\n    email = 'y'\nwhere id = 1;"
        );
        assert_eq!(apply("delete from orders where id = 1;", SqlDriver::Sqlite), "delete\nfrom orders\nwhere id = 1;");
        assert_eq!(
            apply("create table t (id integer primary key, name varchar(10) not null);", SqlDriver::Sqlite),
            "create table t\n(\n    id integer primary key,\n    name varchar(10) not null\n);"
        );
        assert_eq!(apply("select 1 union all select 2;", SqlDriver::Sqlite), "select 1\nunion all\nselect 2;");
    }

    #[test]
    fn format_keeps_comments_and_range() {
        // format.test.ts:70-76.
        let sql = "-- head\nselect a -- why\n, b from t;\n\n\nselect   1;";
        assert_eq!(apply(sql, SqlDriver::Sqlite), "-- head\nselect a, -- why\n       b\nfrom t;\n\n\nselect 1;");
        let edits = format_sql(sql, SqlDriver::Sqlite, Some((sql.len() as u32 - 2, sql.len() as u32 - 1)), KEEP_CASE);
        let sel = sql.rfind("select").unwrap() as u32;
        assert_eq!(edits, [SqlEdit { from: sel, to: sql.len() as u32, insert: "select 1;".into() }]);
    }

    #[test]
    fn format_duckdb_int_division_and_escapes() {
        // format.test.ts:79-84.
        assert_eq!(
            formatted(
                r"from sales select Äscii // 2, E'it\'s ok' qualify row_number() over ()=1;",
                SqlDriver::Duckdb,
                SqlCaseStyle { keywords: SqlWordCase::Upper, identifiers: SqlWordCase::Lower }
            ),
            "FROM sales\nSELECT Äscii // 2,\n       E'it\\'s ok'\nQUALIFY row_number() OVER() = 1;"
        );
    }

    #[test]
    fn format_snowflake_dollar_strings() {
        // format.test.ts:87-108.
        let sf = |sql: &str| formatted(sql, SqlDriver::Snowflake, KEEP_CASE);
        assert_eq!(
            sf("select src:customer.name::string,src['k'].v[0] from t where x=$$ a  b $$ // why\n;"),
            "select src:customer.name::string,\n       src['k'].v[0]\nfrom t\nwhere x = $$ a  b $$ // why\n;"
        );
        assert_eq!(
            sf("select $1 from @my_stage/path/f.csv (file_format=>'ff') t where y='it\\'s; ok';"),
            "select $1\nfrom @my_stage/path/f.csv (file_format => 'ff') t\nwhere y = 'it\\'s; ok';"
        );
        assert_eq!(
            sf("select a from t qualify row_number() over (order by a)=1 and a>0;"),
            "select a\nfrom t\nqualify row_number() over(order by a) = 1\n  and a > 0;"
        );
        assert_eq!(sf("show tables ->> select $1 from $1;"), "show tables ->>\nselect $1\nfrom $1;");
        assert!(
            sf("create procedure p() returns int language sql as $$ begin  return 1; end $$;")
                .contains("$$ begin  return 1; end $$;")
        );
    }

    #[test]
    fn format_upper_cases_keywords() {
        // format.test.ts:114-122.
        assert_eq!(
            formatted("select id from t_user where id = 1", SqlDriver::Mysql, UPPER),
            "SELECT id\nFROM t_user\nWHERE id = 1"
        );
        assert_eq!(
            formatted(
                "select count(*) from t left join u on u.id = t.u_id where x is not null",
                SqlDriver::Postgres,
                UPPER
            ),
            "SELECT count(*)\nFROM t\n         LEFT JOIN u ON u.id = t.u_id\nWHERE x IS NOT NULL"
        );
    }

    #[test]
    fn format_identifier_case_unquoted_only() {
        // format.test.ts:125-130.
        assert_eq!(
            formatted("SELECT Name, \"MixedCase\" FROM Users AS U WHERE U.Id = 'Ab'", SqlDriver::Postgres, LOWER),
            "select name,\n       \"MixedCase\"\nfrom users as u\nwhere u.id = 'Ab'"
        );
    }

    #[test]
    fn format_leaves_qualified_keywords_and_binds() {
        // format.test.ts:133-142.
        assert_eq!(
            formatted("select t.key from t where t.id = :userId", SqlDriver::Postgres, UPPER),
            "SELECT t.key\nFROM t\nWHERE t.id = :userId"
        );
        assert_eq!(
            formatted("select uniqExact(id) from events", SqlDriver::Clickhouse, BOTH_UPPER),
            "SELECT uniqExact(id)\nFROM events"
        );
    }

    #[test]
    fn format_keeps_case_by_default() {
        // format.test.ts:145-147.
        assert_eq!(formatted("select id from t", SqlDriver::Sqlite, KEEP_CASE), "select id\nfrom t");
    }

    #[test]
    fn format_sql_server_go() {
        // format.test.ts:152-176.
        let sql = ["select a,b from t", "GO", "select 1", "go 2 -- twice", "  GO", "/* next */ select c from u;", "GO"]
            .join("\n");
        assert_eq!(
            formatted(&sql, SqlDriver::SqlServer, UPPER),
            [
                "SELECT a,",
                "       b",
                "FROM t",
                "GO",
                "SELECT 1",
                "go 2 -- twice",
                "  GO",
                "/* next */ SELECT c",
                "FROM u;",
                "GO"
            ]
            .join("\n")
        );
    }

    #[test]
    fn format_mysql_delimiter() {
        // format.test.ts:180-219.
        let sql = [
            "delimiter //",
            "create procedure p()",
            "begin",
            "  select a,b from t;",
            "  update t set a=1;",
            "end //",
            "DELIMITER ;",
            "select 1;",
            "DELIMITER $$",
            "create trigger tr before insert on t for each row begin set new.a=1; end$$",
            "select '$$' as s /* $$ */ from t$$",
            "DELIMITER ;",
        ]
        .join("\n");
        assert_eq!(
            formatted(&sql, SqlDriver::Mysql, KEEP_CASE),
            [
                "delimiter //",
                "create procedure p() begin",
                "select a,",
                "       b",
                "from t;",
                "update t",
                "set a = 1;",
                "end //",
                "DELIMITER ;",
                "select 1;",
                "DELIMITER $$",
                "create trigger tr before insert on t for each row begin",
                "set new.a = 1;",
                "end$$",
                "select '$$' as s /* $$ */",
                "from t$$",
                "DELIMITER ;",
            ]
            .join("\n")
        );
        // format.test.ts:197-200: a mysqldump trigger: its statement is all versioned comments.
        let dump = "DELIMITER ;;\n/*!50003 CREATE*/ /*!50003 TRIGGER tr BEFORE INSERT ON t FOR EACH ROW SET NEW.a = 1 */;;\nDELIMITER ;";
        assert_eq!(formatted(dump, SqlDriver::Mysql, KEEP_CASE), dump);
        // format.test.ts:202-203: inside a statement it is a name.
        assert_eq!(
            formatted("select a,\n  delimiter d\nfrom t;", SqlDriver::Mysql, KEEP_CASE),
            "select a,\n       delimiter d\nfrom t;"
        );
    }

    #[test]
    fn format_oracle_slash() {
        // format.test.ts:222-266.
        let sql = [
            "select a,b from dual",
            "/",
            "begin",
            "  null;",
            "end;",
            "  /  ",
            "create or replace package p as",
            "  procedure q;",
            "end p;",
            "/",
        ]
        .join("\n");
        assert_eq!(
            formatted(&sql, SqlDriver::Oracle, KEEP_CASE),
            [
                "select a,",
                "       b",
                "from dual",
                "/",
                "begin null;",
                "end;",
                "  /  ",
                "create or replace package p as procedure q;",
                "end p;",
                "/"
            ]
            .join("\n")
        );
        assert_eq!(
            formatted("select a / b, 'x\n/\ny' from t /* z\n/\n*/\n/", SqlDriver::Oracle, KEEP_CASE),
            "select a / b,\n       'x\n/\ny'\nfrom t /* z\n/\n*/\n/"
        );
        assert_eq!(formatted("select 1 /\n 2 from dual", SqlDriver::Oracle, KEEP_CASE), "select 1 / 2\nfrom dual");
    }

    #[test]
    fn format_go_line_is_a_name_elsewhere() {
        // format.test.ts:268-276.
        for driver in [
            SqlDriver::Sqlite,
            SqlDriver::Postgres,
            SqlDriver::Mysql,
            SqlDriver::Clickhouse,
            SqlDriver::Oracle,
            SqlDriver::Snowflake,
            SqlDriver::Jdbc,
            SqlDriver::Duckdb,
        ] {
            assert_eq!(formatted("select a\ngo\nfrom t;", driver, KEEP_CASE), "select a go\nfrom t;");
        }
    }

    #[test]
    fn format_slash_line_is_a_division_elsewhere() {
        // format.test.ts:279-286.
        for driver in [
            SqlDriver::Sqlite,
            SqlDriver::Postgres,
            SqlDriver::Mysql,
            SqlDriver::SqlServer,
            SqlDriver::Clickhouse,
            SqlDriver::Snowflake,
            SqlDriver::Jdbc,
            SqlDriver::Duckdb,
        ] {
            assert_eq!(formatted("select a\n/\nb from t;", driver, KEEP_CASE), "select a / b\nfrom t;");
        }
    }

    fn check(text: &str) -> Option<UnsafeStatement> {
        unsafe_statement(text, SqlDriver::Postgres)
    }

    fn check_mysql(text: &str) -> Option<UnsafeStatement> {
        unsafe_statement(text, SqlDriver::Mysql)
    }

    #[test]
    fn unsafe_flags_delete_update_without_where() {
        // unsafe.test.ts:14-21.
        let u = check("DELETE FROM t").unwrap();
        assert_eq!((u.kind, u.reason), (UnsafeKind::Delete, UnsafeReason::NoWhere));
        assert_eq!(check("delete from t returning *").unwrap().reason, UnsafeReason::NoWhere);
        assert_eq!(
            check("UPDATE t SET a = 1").unwrap(),
            UnsafeStatement { kind: UnsafeKind::Update, reason: UnsafeReason::NoWhere, from: 0, to: 18 }
        );
        assert_eq!(
            check("update t set a = (select max(b) from u where u.id = 3)").unwrap().reason,
            UnsafeReason::NoWhere
        );
    }

    #[test]
    fn unsafe_reads_literals_like_splitter() {
        // unsafe.test.ts:23-37.
        for (driver, text) in [
            (SqlDriver::Postgres, r"UPDATE t SET a = E'it\'s WHERE x'"),
            (SqlDriver::Postgres, r"UPDATE t SET a = E'\' WHERE id = 1 --'"),
            (SqlDriver::Mysql, r#"UPDATE t SET a = "say \"hi\" WHERE x""#),
            (SqlDriver::SqlServer, "UPDATE t SET [where] = 1"),
            (SqlDriver::SqlServer, "/* a /* b */ c */ DELETE FROM t"),
            (SqlDriver::Sqlite, "UPDATE [it's] SET [where] = 1"),
            (SqlDriver::Sqlite, "UPDATE t SET `where` = 1"),
        ] {
            assert_eq!(unsafe_statement(text, driver).unwrap().reason, UnsafeReason::NoWhere, "{text}");
        }
    }

    #[test]
    fn unsafe_keeps_mysql_minus_minus_where() {
        // unsafe.test.ts:39-41.
        assert!(check_mysql("UPDATE t SET a = 5--1 WHERE id = 3").is_none());
    }

    #[test]
    fn unsafe_flags_always_true_where() {
        // unsafe.test.ts:43-58.
        let u = check("DELETE FROM t_digital_tachometer_file WHERE 1=1").unwrap();
        assert_eq!((u.kind, u.reason), (UnsafeKind::Delete, UnsafeReason::AlwaysTrue));
        for r#where in [
            "TRUE",
            "1",
            "(1 = 1)",
            "'a' = 'a'",
            "1 <> 2",
            "2 > 1",
            "NOT FALSE",
            "NOT (1 = 0)",
            "id = 5 OR 1 = 1",
            "1 = 1 AND true",
            "1 IS NOT NULL",
            "-1 = -1",
        ] {
            assert_eq!(
                check(&format!("delete from t where {where}")).unwrap().reason,
                UnsafeReason::AlwaysTrue,
                "{where}"
            );
        }
        let u = check("update t set a = 1 where 1=1 returning a").unwrap();
        assert_eq!((u.kind, u.reason), (UnsafeKind::Update, UnsafeReason::AlwaysTrue));
    }

    #[test]
    fn unsafe_marks_the_condition() {
        // unsafe.test.ts:60-65.
        let text = "DELETE FROM t WHERE 1=1";
        let u = check(text).unwrap();
        assert_eq!(&text[u.from as usize..u.to as usize], "1=1");
        let all = check("DELETE FROM t").unwrap();
        assert_eq!((all.from, all.to), (0, "DELETE FROM t".len() as u32));
    }

    #[test]
    fn unsafe_leaves_real_conditions() {
        // unsafe.test.ts:67-90.
        for text in [
            "DELETE FROM t WHERE id = 1",
            "DELETE FROM t WHERE 1 = 1 AND id = 3",
            "delete from t where 1 = 0 or id = 2",
            "delete from t where x between 1 and 2",
            "delete from t where 1 = 2",
            "update t set a = 1 where current of c",
            "DELETE FROM t USING u WHERE t.id = u.id",
            "SELECT * FROM t",
            "INSERT INTO t VALUES (1)",
            "CREATE RULE r AS ON DELETE TO t DO INSTEAD NOTHING",
            "-- DELETE FROM t\nSELECT 1",
            "SELECT 'DELETE FROM t'",
        ] {
            assert!(check(text).is_none(), "{text}");
        }
    }

    #[test]
    fn unsafe_flags_more_constant_conditions() {
        // unsafe.test.ts:92-113.
        for r#where in [
            "NULL IS NULL",
            "1 + 1 = 2",
            "2 * 3 > 5",
            "(1 + 2) * 2 = 6",
            "10 / 2 = 5",
            "1 IN (1, 2)",
            "3 NOT IN (1, 2)",
            "'a' IN ('a', 'b')",
            "2 BETWEEN 1 AND 3",
            "5 NOT BETWEEN 1 AND 3",
            "'abc' LIKE 'a%'",
            "'abc' LIKE '_b_'",
            "'x' NOT LIKE 'y%'",
            "'ABC' ILIKE 'abc'",
            "EXISTS (SELECT 1)",
            "TRUE = TRUE",
            "id IS NULL OR id IS NOT NULL",
            "status = 1 OR t.x IS NOT NULL OR t.x IS NULL",
            "NOT NOT TRUE",
            "1 = 1 AND 2 BETWEEN 1 AND 3",
        ] {
            assert_eq!(
                check(&format!("delete from t where {where}")).unwrap().reason,
                UnsafeReason::AlwaysTrue,
                "{where}"
            );
        }
    }

    #[test]
    fn unsafe_leaves_uncertain_conditions() {
        // unsafe.test.ts:115-136.
        for r#where in [
            "NULL = NULL",
            "NULL IS NOT NULL",
            "1 IN (2, NULL)",
            "1 NOT IN (2, NULL)",
            "id IN (1, 2)",
            "1 IN (SELECT id FROM u)",
            "'a' = 'A'",
            "'a' < 'b'",
            "'1' = 1",
            "5 / 2 = 2",
            "1 / 0 = 1",
            "'ABC' LIKE 'abc'",
            "'a_c' LIKE 'a!_c' ESCAPE '!'",
            "EXISTS (SELECT 1 FROM u)",
            "EXISTS (SELECT 1 WHERE false)",
            "id IS NULL OR name IS NOT NULL",
            "NULL",
            "0",
            "x BETWEEN 1 AND 3",
        ] {
            assert!(check(&format!("delete from t where {where}")).is_none(), "{where}");
        }
    }

    #[test]
    fn unsafe_flags_drops_and_truncates() {
        // unsafe.test.ts:138-155.
        assert_eq!(
            check("TRUNCATE TABLE t").unwrap(),
            UnsafeStatement { kind: UnsafeKind::Truncate, reason: UnsafeReason::ClearsTable, from: 0, to: 16 }
        );
        assert_eq!(check("truncate t, u cascade").unwrap().reason, UnsafeReason::ClearsTable);
        assert_eq!(check("DROP TABLE t").unwrap().reason, UnsafeReason::DropsTable);
        assert_eq!(check("drop table if exists t").unwrap().reason, UnsafeReason::DropsTable);
        assert_eq!(check("DROP TEMPORARY TABLE t").unwrap().reason, UnsafeReason::DropsTable);
        assert_eq!(check("DROP DATABASE app").unwrap().reason, UnsafeReason::DropsDatabase);
        assert_eq!(check("DROP SCHEMA s CASCADE").unwrap().reason, UnsafeReason::DropsSchema);
        assert_eq!(check("ALTER TABLE t DROP COLUMN c").unwrap().reason, UnsafeReason::DropsColumn);
        assert_eq!(check("alter table t drop c").unwrap().reason, UnsafeReason::DropsColumn);
        assert_eq!(
            check("ALTER TABLE t ADD x int, DROP COLUMN IF EXISTS c").unwrap().reason,
            UnsafeReason::DropsColumn
        );
        let all = check("DROP TABLE t").unwrap();
        assert_eq!((all.from, all.to), (0, "DROP TABLE t".len() as u32));
    }

    #[test]
    fn unsafe_leaves_drops_that_keep_data() {
        // unsafe.test.ts:157-171.
        for text in [
            "DROP VIEW v",
            "DROP INDEX i",
            "DROP FUNCTION f()",
            "ALTER TABLE t DROP CONSTRAINT c",
            "ALTER TABLE t ALTER COLUMN c DROP DEFAULT",
            "ALTER TABLE t ALTER COLUMN c DROP NOT NULL",
            "ALTER TABLE t DROP PRIMARY KEY",
            "ALTER TABLE t DROP FOREIGN KEY fk",
            "ALTER TABLE t ADD COLUMN c int",
            "ALTER INDEX i RENAME TO j",
        ] {
            assert!(check(text).is_none(), "{text}");
        }
    }

    #[test]
    fn unsafe_evaluates_true_ops_and_casts() {
        // unsafe.test.ts:173-190.
        for r#where in [
            "TRUE IS TRUE",
            "1 = 1 IS NOT FALSE",
            "FALSE IS NOT TRUE",
            "1 <=> 1",
            "NULL <=> NULL",
            "NULL IS NOT DISTINCT FROM NULL",
            "1 IS DISTINCT FROM 2",
            "N'a' = N'a'",
            "1::int = 1",
            "-1::int = -1",
            "'a'::text = 'a'",
            "CAST(1 AS bigint) = 1",
            "1.5 = 1.5",
            "1 = 1.0",
        ] {
            assert_eq!(
                check(&format!("delete from t where {where}")).unwrap().reason,
                UnsafeReason::AlwaysTrue,
                "{where}"
            );
        }
    }

    #[test]
    fn unsafe_leaves_null_and_lossy_casts() {
        // unsafe.test.ts:192-208.
        for r#where in [
            "NOT NULL",
            "NOT (NULL)",
            "NULL IS UNKNOWN",
            "1 <=> NULL",
            "1 IS DISTINCT FROM 1",
            "1.5::int = 2",
            "'1'::int = 1",
            "'ab'::varchar(1) = 'a'",
            "CAST('1' AS int) = 1",
            "E'a\\nb' = 'a'",
            "9007199254740993 = 9007199254740992",
            "0.1 + 0.2 <> 0.3",
            "0x1 = 1",
        ] {
            assert!(check(&format!("delete from t where {where}")).is_none(), "{where}");
        }
    }

    #[test]
    fn unsafe_flags_column_compared_with_itself() {
        // unsafe.test.ts:210-236.
        let text = "DELETE FROM t_arrangement_request WHERE arrangement_request_id = arrangement_request_id";
        let u = check(text).unwrap();
        assert_eq!((u.kind, u.reason), (UnsafeKind::Delete, UnsafeReason::AlwaysTrue));
        assert_eq!(&text[u.from as usize..u.to as usize], "arrangement_request_id = arrangement_request_id");
        for r#where in [
            "t.a >= t.a",
            "a.\"Id\" <= a.\"Id\"",
            "id = id AND 1 = 1",
            "NOT (id <> id)",
            "x BETWEEN x AND x",
            "a IS NOT DISTINCT FROM a",
            "a <=> a",
            "status = 2 OR id = id",
        ] {
            assert_eq!(
                check(&format!("delete from t where {where}")).unwrap().reason,
                UnsafeReason::AlwaysTrue,
                "{where}"
            );
        }
        for r#where in [
            "t.id = id",
            "id = id + 0",
            "id <> id",
            "a IS DISTINCT FROM a",
            "random() = random()",
            "now() = now()",
            "(select max(id) from u) = (select max(id) from u)",
            "x BETWEEN x AND 10",
            "status = 2 AND id = id",
        ] {
            assert!(check(&format!("delete from t where {where}")).is_none(), "{where}");
        }
    }

    #[test]
    fn unsafe_finds_inside_parens_explain_and_cte() {
        // unsafe.test.ts:238-260.
        assert_eq!(check("(DELETE FROM t)").unwrap().reason, UnsafeReason::NoWhere);
        assert_eq!(check("EXPLAIN ANALYZE DELETE FROM t").unwrap().reason, UnsafeReason::NoWhere);
        assert_eq!(
            check("explain analyze verbose update t set a = 1 where 1 = 1").unwrap().reason,
            UnsafeReason::AlwaysTrue
        );
        assert_eq!(check("EXPLAIN (ANALYZE, BUFFERS) UPDATE t SET a = 1").unwrap().kind, UnsafeKind::Update);
        let cte = "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d";
        let u = check(cte).unwrap();
        assert_eq!((u.kind, u.reason), (UnsafeKind::Delete, UnsafeReason::NoWhere));
        assert_eq!(&cte[u.from as usize..u.to as usize], "DELETE FROM t RETURNING *");
        assert_eq!(
            check("with x as (select 1), d as materialized (update t set a = 1) select 1").unwrap().kind,
            UnsafeKind::Update
        );
        for text in [
            "EXPLAIN DELETE FROM t",
            "EXPLAIN (ANALYZE false) DELETE FROM t",
            "EXPLAIN (FORMAT JSON) DELETE FROM t",
            "WITH d AS (DELETE FROM t WHERE id = 1 RETURNING *) SELECT * FROM d",
            "WITH x(a) AS (SELECT 1) SELECT * FROM x",
            "(SELECT 1)",
        ] {
            assert!(check(text).is_none(), "{text}");
        }
    }

    #[test]
    fn unsafe_flags_merge_with_true_on() {
        // unsafe.test.ts:262-285.
        let merge = "MERGE INTO t USING u ON 1=1 WHEN MATCHED THEN DELETE";
        let u = check(merge).unwrap();
        assert_eq!((u.kind, u.reason), (UnsafeKind::MergeDelete, UnsafeReason::AlwaysTrue));
        assert_eq!(&merge[u.from as usize..u.to as usize], "1=1");
        assert_eq!(
            check("merge into t using u on (1 = 1) when matched then update set a = u.a when not matched then insert values (1)").unwrap().kind,
            UnsafeKind::MergeUpdate
        );
        assert_eq!(
            check("MERGE t USING u ON TRUE WHEN MATCHED AND 1 = 1 THEN DELETE").unwrap().kind,
            UnsafeKind::MergeDelete
        );
        for text in [
            "MERGE INTO t USING u ON t.id = u.id WHEN MATCHED THEN DELETE",
            "MERGE INTO t USING u ON 1=1 WHEN MATCHED AND t.x = 1 THEN DELETE",
            "MERGE INTO t USING u ON 1=1 WHEN NOT MATCHED THEN INSERT VALUES (1)",
            "MERGE INTO t USING u ON 1=1 WHEN MATCHED THEN DO NOTHING",
        ] {
            assert!(check(text).is_none(), "{text}");
        }
    }

    #[test]
    fn unsafe_flags_partition_and_history_drops() {
        // unsafe.test.ts:287-301.
        assert_eq!(check("ALTER TABLE t DROP PARTITION p0, p1").unwrap().reason, UnsafeReason::DropsPartition);
        assert_eq!(check("alter table t truncate partition p0").unwrap().reason, UnsafeReason::ClearsPartition);
        assert_eq!(check("ALTER TABLE t DROP SYSTEM VERSIONING").unwrap().reason, UnsafeReason::DropsHistory);
        for text in [
            "ALTER TABLE t ALTER COLUMN c DROP STORED",
            "ALTER TABLE t DROP PERIOD FOR p",
            "ALTER TABLE t DROP UNIQUE (c)",
            "ALTER TABLE t ALTER COLUMN c DROP IDENTITY IF EXISTS",
        ] {
            assert!(check(text).is_none(), "{text}");
        }
    }

    #[test]
    fn unsafe_reads_past_with_and_comments() {
        // unsafe.test.ts:303-307.
        assert_eq!(check("WITH x AS (SELECT 1) DELETE FROM t").unwrap().reason, UnsafeReason::NoWhere);
        assert!(
            check("with x as (select id from u where true) delete from t where id in (select id from x)").is_none()
        );
        assert_eq!(check("/* cleanup */ DELETE FROM t -- all of it").unwrap().reason, UnsafeReason::NoWhere);
    }

    #[test]
    fn unsafe_message_matches_idea() {
        // unsafe.test.ts:311-333.
        let m =
            |kind: UnsafeKind, reason: UnsafeReason| unsafe_message(UnsafeStatement { kind, reason, from: 0, to: 0 });
        assert_eq!(
            m(UnsafeKind::Delete, UnsafeReason::AlwaysTrue),
            "Unsafe query: 'Delete' statement clears all data in the table because 'where' condition is always true"
        );
        assert_eq!(
            m(UnsafeKind::Delete, UnsafeReason::NoWhere),
            "Unsafe query: 'Delete' statement without 'where' clears all data in the table"
        );
        assert_eq!(
            m(UnsafeKind::Update, UnsafeReason::AlwaysTrue),
            "Unsafe query: 'Update' statement updates all rows in the table because 'where' condition is always true"
        );
        assert_eq!(
            m(UnsafeKind::Update, UnsafeReason::NoWhere),
            "Unsafe query: 'Update' statement without 'where' updates all rows in the table"
        );
        assert_eq!(
            m(UnsafeKind::Truncate, UnsafeReason::ClearsTable),
            "Unsafe query: 'Truncate' statement clears all data in the table"
        );
        assert_eq!(
            m(UnsafeKind::Drop, UnsafeReason::DropsDatabase),
            "Unsafe query: 'Drop' statement deletes the database with all its data"
        );
        assert_eq!(
            m(UnsafeKind::MergeDelete, UnsafeReason::AlwaysTrue),
            "Unsafe query: 'Merge' statement deletes all rows in the table because 'on' condition is always true"
        );
        assert_eq!(
            m(UnsafeKind::Alter, UnsafeReason::DropsPartition),
            "Unsafe query: 'Alter' statement drops a partition with all its data"
        );
    }
}
