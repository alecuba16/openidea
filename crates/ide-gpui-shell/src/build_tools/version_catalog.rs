//! Gradle version catalogs (`gradle/libs.versions.toml` and catalogs declared
//! in settings), the port of `src/features/build-tools/versionCatalog.ts`:
//! aliases parsed from the TOML with their positions, Gradle's accessor
//! generation rules, the settings scanners that find declared catalogs, the
//! hover text of an entry and the entry a build-script accessor names.
//!
//! The TS wires the lookups into CodeMirror's contributed hover/definition
//! extensions; the shell's editor-side extension machinery is a declared gap
//! (actions/mod.rs's versionCatalog note), so this module owns the pure
//! logic. The file-reading `readCatalogs` walk needs the backend commands
//! and stays unported with it.

use std::collections::{HashMap, HashSet};

/// The four catalog tables (versionCatalog.ts Section).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Versions,
    Libraries,
    Bundles,
    Plugins,
}

/// An inline table's fields in the order they are declared, like the TS
/// `Map` the origin reads them into.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Fields(Vec<(String, Value)>);

impl Fields {
    fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn entry(&mut self, key: &str) -> Option<&mut Value> {
        self.0.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn insert_new(&mut self, key: String, value: Value) {
        self.0.push((key, value));
    }

    fn iter(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0.iter().map(|(k, v)| (k, v))
    }
}

/// A parsed TOML value with the span of its source (versionCatalog.ts Value).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Scalar { text: String, from: usize, to: usize },
    Array { items: Vec<Value> },
    Table { fields: Fields },
}

/// One `[section] alias = value` declaration (versionCatalog.ts CatalogEntry).
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogEntry {
    pub section: Section,
    pub alias: String,
    /// 0-based line and UTF-16 column of the alias.
    pub line: usize,
    pub col: usize,
    pub end_col: usize,
    /// The declaration as written (joined with `\n` for spread-out keys).
    pub source: String,
    /// `None` when the value can't be read (a syntax error).
    pub value: Option<Value>,
}

/// A name in the catalog that stands for another entry; offsets include the
/// quotes (versionCatalog.ts CatalogReference).
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogReference {
    pub section: Section,
    pub name: String,
    pub from: usize,
    pub to: usize,
}

/// A parsed catalog file (versionCatalog.ts Catalog).
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// Accessor name in build scripts (`libs`).
    pub name: String,
    pub path: String,
    pub entries: Vec<CatalogEntry>,
    pub references: Vec<CatalogReference>,
    /// `section + "." + alias` with `-`/`_` as `.` (aliasKey).
    by_alias: HashMap<String, usize>,
}

/// versionCatalog.ts stringValue: decode escapes separately from the source
/// span, which keeps them. Multiline strips the fences and the first newline.
fn string_value(raw: &str, multiline: bool) -> String {
    let value = if multiline {
        let inner = raw.strip_prefix("\"\"\"").or_else(|| raw.strip_prefix("'''")).unwrap_or(raw);
        let inner = inner.strip_suffix("\"\"\"").or_else(|| inner.strip_suffix("'''")).unwrap_or(inner);
        let inner = inner.strip_prefix('\n').or_else(|| inner.strip_prefix("\r\n")).unwrap_or(inner);
        inner.replace("\r\n", "\n")
    } else {
        raw[1..raw.len() - 1].to_string()
    };
    if raw.starts_with('\'') {
        return value;
    }
    let mut decoded = String::with_capacity(value.len());
    let bytes: Vec<char> = value.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != '\\' {
            decoded.push(bytes[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i >= bytes.len() {
            decoded.push('\\');
            break;
        }
        match bytes[i] {
            'b' => decoded.push('\u{8}'),
            't' => decoded.push('\t'),
            'n' => decoded.push('\n'),
            'f' => decoded.push('\u{c}'),
            'r' => decoded.push('\r'),
            '"' => decoded.push('"'),
            '\\' => decoded.push('\\'),
            'u' | 'U' => {
                let wide = bytes[i] == 'U';
                let len = if wide { 8 } else { 4 };
                let hex: String = bytes[i + 1..(i + 1 + len).min(bytes.len())].iter().collect();
                if hex.len() == len
                    && hex.chars().all(|c| c.is_ascii_hexdigit())
                    && let Ok(code) = u32::from_str_radix(&hex, 16)
                    && code <= 0x10ffff
                {
                    decoded.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                }
                i += len;
            }
            c if c == '\n' || c == '\r' => {
                // A line-ending backslash: skip the newline and the indentation.
                while i < bytes.len() && (bytes[i] == '\n' || bytes[i] == '\r' || bytes[i] == ' ' || bytes[i] == '\t') {
                    i += 1;
                }
                continue;
            }
            c => decoded.push(c),
        }
        i += 1;
    }
    decoded
}

/// One dotted key part as written (versionCatalog.ts KeyPart): the text and
/// the span of the significant characters.
#[derive(Clone)]
struct KeyPart {
    text: String,
    from: usize,
    width: usize,
}

/// versionCatalog.ts propertyName: the name an accessor segment's generated
/// getter uses. `foo-Bar` → `getBar()` → `bar`, `foo-BOM` → `getBOM()` → `bom`.
fn property_name(segment: &str) -> String {
    let chars: Vec<char> = segment.chars().collect();
    let upper: String = chars.iter().take_while(|c| c.is_ascii_uppercase()).collect();
    if upper.is_empty() {
        return segment.to_string();
    }
    // An uppercase run that reaches the end lowercases entirely (`BOM` → `bom`);
    // one followed by a lowercase keeps its last capital (`BOx` → `bo` + `x`,
    // `Bar` → `bar`), as the origin's `^(?:[A-Z]+(?![a-z])|[A-Z])` does.
    if upper.len() == chars.len() {
        return upper.to_lowercase();
    }
    let keep = if upper.len() == 1 { 1 } else { upper.len() - 1 };
    let tail: String = chars.iter().skip(keep).collect();
    format!("{}{}", upper[..keep].to_lowercase(), tail)
}

/// Gradle's accessor for an alias: `-`, `_` and `.` all separate segments.
pub fn accessor_segments(alias: &str) -> Vec<String> {
    alias.split(['-', '_', '.']).filter(|s| !s.is_empty()).map(property_name).collect()
}

/// TOML references use alias identity, without getter capitalization.
fn alias_key(section: &str, alias: &str) -> String {
    format!("{}.{}", section, alias.replace(['-', '_'], "."))
}

fn field<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    match value? {
        Value::Table { fields } => fields.get(key),
        _ => None,
    }
}

fn scalar(value: Option<&Value>) -> Option<&str> {
    match value? {
        Value::Scalar { text, .. } => Some(text.as_str()),
        _ => None,
    }
}

/// A small cursor over the TOML text with the TS parser's helpers.
struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line_starts: Vec<usize>,
}

impl<'a> Parser<'a> {
    fn blank(&mut self, newlines: bool) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'#' => {
                    while self.pos + 1 < self.bytes.len() && self.bytes[self.pos + 1] != b'\n' {
                        self.pos += 1;
                    }
                }
                b' ' | b'\t' | b'\r' => {}
                b'\n' if newlines => {}
                _ => return,
            }
            self.pos += 1;
        }
    }

    fn eat(&mut self, ch: u8) -> bool {
        self.blank(false);
        if self.bytes.get(self.pos) == Some(&ch) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// The next match of `pred` starting at the cursor, advancing past it.
    fn take(&mut self, pred: impl Fn(&str) -> Option<usize>) -> Option<String> {
        self.blank(false);
        let rest = &self.text[self.pos..];
        let len = pred(rest)?;
        let taken = rest[..len].to_string();
        self.pos += len;
        Some(taken)
    }

    fn quoted(&mut self) -> Option<String> {
        self.take(|rest| {
            let b = rest.as_bytes();
            if b.first() == Some(&b'"') {
                let mut i = 1;
                while i < b.len() {
                    match b[i] {
                        b'\\' => i += 2,
                        b'\n' => return None,
                        b'"' => return Some(i + 1),
                        _ => i += 1,
                    }
                }
                None
            } else if b.first() == Some(&b'\'') {
                let end = b[1..].iter().position(|&c| c == b'\n' || c == b'\'')?;
                (b[end + 1] == b'\'').then_some(end + 2)
            } else {
                None
            }
        })
    }

    fn read_key(&mut self) -> Option<Vec<KeyPart>> {
        let mut parts = Vec::new();
        loop {
            self.blank(false);
            let from = self.pos;
            let str = self.quoted();
            let part = match &str {
                Some(s) => string_value(s, false),
                None => self.take(|rest| {
                    let len = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').count();
                    (len > 0).then_some(len)
                })?,
            };
            let width = match &str {
                Some(s) => s.len() - 2,
                None => part.len(),
            };
            let part_from = if str.is_some() { from + 1 } else { from };
            parts.push(KeyPart { text: part, from: part_from, width });
            if !self.eat(b'.') {
                return Some(parts);
            }
        }
    }
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

const MAX_DEPTH: usize = 32;

fn read_value(p: &mut Parser, depth: usize) -> Option<Value> {
    if depth > MAX_DEPTH {
        return None;
    }
    if p.eat(b'[') {
        let mut items = Vec::new();
        loop {
            p.blank(true);
            if p.eat(b']') {
                return Some(Value::Array { items });
            }
            let item = read_value(p, depth + 1)?;
            items.push(item);
            p.blank(true);
            if !p.eat(b',') && p.bytes.get(p.pos) != Some(&b']') {
                return None;
            }
        }
    }
    if p.eat(b'{') {
        let mut fields = Fields::default();
        loop {
            p.blank(true);
            if p.eat(b'}') {
                return Some(Value::Table { fields });
            }
            let key = p.read_key()?;
            if !p.eat(b'=') {
                return None;
            }
            let value = read_value(p, depth + 1)?;
            assign(&mut fields, &key, value);
            p.blank(true);
            if !p.eat(b',') && p.bytes.get(p.pos) != Some(&b'}') {
                return None;
            }
        }
    }
    let from = p.pos;
    let multiline = p.text[p.pos..].starts_with("\"\"\"") || p.text[p.pos..].starts_with("'''");
    let str = if multiline {
        p.take(|rest| {
            let b = rest.as_bytes();
            if b.starts_with(b"\"\"\"") {
                let mut i = 3;
                while i + 2 < b.len() {
                    if b[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b[i..].starts_with(b"\"\"\"") {
                        return Some((i + 3).min(b.len()));
                    }
                    i += 1;
                }
                Some(b.len())
            } else if b.starts_with(b"'''") {
                let end = b[3..].windows(3).position(|w| w == b"'''").map(|i| i + 6)?;
                Some(end)
            } else {
                None
            }
        })
    } else {
        p.quoted()
    };
    let scalar = match str {
        Some(s) => string_value(&s, multiline),
        None => p.take(|rest| {
            let len = rest.bytes().take_while(|&c| is_word(c) || matches!(c, b'-' | b'.' | b':' | b'+' | b'/')).count();
            (len > 0).then_some(len)
        })?,
    };
    Some(Value::Scalar { text: scalar, from, to: p.pos })
}

fn assign(fields: &mut Fields, key: &[KeyPart], value: Value) {
    let mut at = fields;
    for (i, part) in key.iter().enumerate() {
        let existing = at.entry(&part.text);
        if i == key.len() - 1 {
            if existing.is_none() {
                at.insert_new(part.text.clone(), value.clone());
            }
            return;
        }
        if existing.is_none() {
            at.insert_new(part.text.clone(), Value::Table { fields: Fields::default() });
        }
        let Some(Value::Table { fields }) = at.entry(&part.text) else { return };
        at = fields;
    }
}

fn line_end(text: &str, pos: usize) -> usize {
    text[pos..].find('\n').map(|i| pos + i).unwrap_or(text.len())
}

/// versionCatalog.ts references: the `version.ref` of each non-bundle entry
/// and each bundle member, with the span of the literal including quotes.
fn references(entries: &[CatalogEntry]) -> Vec<CatalogReference> {
    let mut refs = Vec::new();
    for entry in entries {
        let members: Vec<&Value> = match (&entry.section, entry.value.as_ref()) {
            (Section::Bundles, Some(Value::Array { items })) => items.iter().collect(),
            (Section::Bundles, _) => Vec::new(),
            (_, value) => field(field(value, "version"), "ref").into_iter().collect(),
        };
        for value in members {
            if let Value::Scalar { text, from, to } = value {
                let section = if matches!(value, Value::Scalar { .. }) && entry.section != Section::Bundles {
                    Section::Versions
                } else {
                    Section::Libraries
                };
                refs.push(CatalogReference { section, name: text.clone(), from: *from, to: *to });
            }
        }
    }
    refs
}

/// Entries of the catalog's four tables, with where they are declared
/// (versionCatalog.ts parseCatalog). A statement that can't be read is
/// skipped to its next line.
pub fn parse_catalog(name: &str, path: &str, text: &str) -> Catalog {
    let mut p = Parser { text, bytes: text.as_bytes(), pos: 0, line_starts: vec![0] };
    let mut i = 0;
    while let Some(at) = text[i..].find('\n') {
        p.line_starts.push(i + at + 1);
        i = i + at + 1;
    }
    let mut entries: Vec<CatalogEntry> = Vec::new();
    let mut by_alias: HashMap<String, usize> = HashMap::new();
    let mut line = 0usize;

    macro_rules! declare {
        ($key:expr, $value:expr, $header:expr, $source:expr) => {{
            'decl: {
                let key: &[KeyPart] = &$key;
                let (head, rest) = key.split_first().expect("read_key returns a part");
                let Some(alias) = rest.first() else {
                    break 'decl;
                };
                let section_ok = matches!(head.text.as_str(), "versions" | "libraries" | "bundles" | "plugins");
                if !section_ok {
                    break 'decl;
                }
                let section = match head.text.as_str() {
                    "versions" => Section::Versions,
                    "libraries" => Section::Libraries,
                    "bundles" => Section::Bundles,
                    _ => Section::Plugins,
                };
                let id = alias_key(&head.text, &alias.text);
                let table_value = rest.len() > 1 || $header;
                let index = if let Some(&index) = by_alias.get(&id) {
                    let entry = &mut entries[index];
                    if rest.len() > 1 {
                        entry.source.push('\n');
                        entry.source.push_str(&$source);
                    }
                    index
                } else {
                    while p.line_starts.get(line + 1).is_some_and(|start| *start <= alias.from) {
                        line += 1;
                    }
                    let value =
                        if table_value { Some(Value::Table { fields: Fields::default() }) } else { $value.clone() };
                    let col = alias.from - p.line_starts[line];
                    entries.push(CatalogEntry {
                        section,
                        alias: alias.text.clone(),
                        line,
                        col,
                        end_col: col + alias.width,
                        source: $source.clone(),
                        value,
                    });
                    by_alias.insert(id.clone(), entries.len() - 1);
                    entries.len() - 1
                };
                if rest.len() > 1 {
                    if let Some(v) = $value {
                        if let Some(Value::Table { fields }) = entries[index].value.as_mut() {
                            assign(fields, &rest[1..], v);
                        }
                    }
                }
            }
        }};
    }

    let mut table: Vec<KeyPart> = Vec::new();
    loop {
        p.blank(true);
        if p.pos >= text.len() {
            break;
        }
        let from = p.pos;
        let mut ok = false;
        if p.eat(b'[') {
            if let Some(key) = p.read_key() {
                ok = p.eat(b']');
                if ok {
                    let source = text[from..p.pos].to_string();
                    declare!(key, None::<Value>, true, source);
                    table = key;
                } else {
                    table = Vec::new();
                }
            } else {
                table = Vec::new();
            }
        } else if let Some(key) = p.read_key()
            && p.eat(b'=')
        {
            let value = read_value(&mut p, 0);
            ok = value.is_some();
            let end = if ok { p.pos } else { line_end(text, from) };
            let source = text[from..end].trim_end().to_string();
            let mut full = table.clone();
            full.extend(key.iter().cloned());
            declare!(full, value, false, source);
        }
        let resume = if ok { p.pos } else { from };
        p.pos = line_end(text, resume);
    }

    let refs = references(&entries);
    Catalog { name: name.to_string(), path: path.to_string(), entries, references: refs, by_alias }
}

impl Catalog {
    /// The entry `id` (aliasKey form) names, if it is still in the catalog.
    pub fn by_alias(&self, section: &str, alias: &str) -> Option<&CatalogEntry> {
        self.by_alias.get(&alias_key(section, alias)).map(|&i| &self.entries[i])
    }
}

/// What may follow an alias in a chain: members of the `Provider` an
/// accessor returns (versionCatalog.ts PROVIDER_MEMBERS).
fn provider_member(name: &str) -> bool {
    matches!(
        name,
        "asProvider"
            | "filter"
            | "flatMap"
            | "get"
            | "getOrElse"
            | "getOrNull"
            | "isPresent"
            | "map"
            | "orElse"
            | "orNull"
            | "present"
            | "zip"
    )
}

fn find_entry<'a>(catalog: &'a Catalog, section: Section, segments: &[String]) -> Option<&'a CatalogEntry> {
    let want = segments.iter().map(|s| property_name(s)).collect::<Vec<_>>().join(".");
    catalog.entries.iter().find(|e| e.section == section && accessor_segments(&e.alias).join(".") == want)
}

/// The entry `segments` (after the catalog name) refer to, and how many of
/// them name it (versionCatalog.ts catalogEntry).
pub fn catalog_entry<'a>(catalog: &'a Catalog, segments: &[&str]) -> Option<(&'a CatalogEntry, usize)> {
    let first = segments.first()?;
    let section = match *first {
        "versions" => Section::Versions,
        "bundles" => Section::Bundles,
        "plugins" => Section::Plugins,
        _ => Section::Libraries,
    };
    let skip = if section == Section::Libraries { 0 } else { 1 };
    let owned: Vec<String> = segments.iter().map(|s| s.to_string()).collect();
    for n in (skip + 1..=segments.len()).rev() {
        if let Some(entry) = find_entry(catalog, section, &owned[skip..n]) {
            if n == segments.len() || provider_member(segments[n]) {
                return Some((entry, n));
            }
            return None;
        }
    }
    None
}

/// The dotted accessor chain around `pos` in `line`
/// (versionCatalog.ts chainAt).
pub fn chain_at(line: &str, pos: usize) -> Option<(usize, usize, Vec<String>)> {
    let bytes = line.as_bytes();
    let mut from = pos.min(bytes.len());
    while from > 0 && (is_word(bytes[from - 1]) || (bytes[from - 1] == b'.' && from >= 2 && is_word(bytes[from - 2]))) {
        from -= 1;
    }
    let mut to = pos.min(bytes.len());
    while to < bytes.len()
        && (is_word(bytes[to]) || (bytes[to] == b'.' && bytes.get(to + 1).is_some_and(|&b| is_word(b))))
    {
        to += 1;
    }
    if to <= from || !bytes[from].is_ascii_alphabetic() && bytes[from] != b'_' {
        return None;
    }
    let segments: Vec<String> = line[from..to].split('.').map(|s| s.to_string()).collect();
    (segments.len() > 1).then_some((from, to, segments))
}

/// A catalog declared in settings (versionCatalog.ts DeclaredCatalog).
#[derive(Clone, Debug, PartialEq)]
pub enum DeclaredCatalog {
    File { name: String, file: String },
    Artifact { name: String, artifact: String },
}

/// versionCatalog.ts scanSettings: comments and string literals replaced by
/// `"0"`-style placeholders, the literals kept aside.
fn scan_settings(settings: &str) -> (String, Vec<String>) {
    let bytes = settings.as_bytes();
    let mut code = String::with_capacity(settings.len());
    let mut literals = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &settings[i..];
        let token_len = if rest.starts_with("//") {
            Some(rest.find('\n').unwrap_or(rest.len()))
        } else if let Some(after_comment) = rest.strip_prefix("/*") {
            Some(after_comment.find("*/").map(|at| at + 4).unwrap_or(rest.len()))
        } else if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
            let fence = &rest[..3];
            Some(rest[3..].find(fence).map(|at| at + 6).unwrap_or(rest.len()))
        } else if rest.starts_with('"') || rest.starts_with('\'') {
            let quote = bytes[i];
            let mut j = i + 1;
            let mut closed = false;
            while j < bytes.len() {
                if bytes[j] == b'\\' && quote == b'"' {
                    j += 2;
                    continue;
                }
                if bytes[j] == quote {
                    closed = true;
                    j += 1;
                    break;
                }
                if bytes[j] == b'\n' {
                    break;
                }
                j += 1;
            }
            if closed { Some(j - i) } else { Some(1) }
        } else {
            None
        };
        match token_len {
            Some(len) if rest.starts_with('/') => {
                code.push(' ');
                i += len;
            }
            Some(len) if len > 0 => {
                let token = &rest[..len];
                let width = if token.starts_with("\"\"\"") || token.starts_with("'''") { 3 } else { 1 };
                if token.len() < 2 * width || !token.ends_with(&token[..width]) {
                    code.push(' ');
                } else {
                    let value = &token[width..token.len() - width];
                    literals.push(if width == 3 {
                        value.to_string()
                    } else {
                        value.replace("\\\"", "\"").replace("\\\\", "\\")
                    });
                    code.push('"');
                    code.push_str(&(literals.len() - 1).to_string());
                    code.push('"');
                }
                i += len;
            }
            _ => {
                code.push(bytes[i] as char);
                i += 1;
            }
        }
    }
    (code, literals)
}

/// The text between the brace at `open` and the one closing it.
fn block(text: &str, open: usize) -> &str {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth == 0 {
                return &text[open + 1..i];
            }
        }
    }
    &text[open + 1..]
}

/// Ways to say "a file below the settings folder" around a literal path.
fn settings_path_word(word: &str) -> bool {
    matches!(
        word,
        "file"
            | "files"
            | "File"
            | "new"
            | "layout"
            | "rootDirectory"
            | "settingsDirectory"
            | "rootDir"
            | "settingsDir"
            | "rootProject"
            | "projectDir"
            | "resolve"
    )
}

fn literal_path(head: &str, literal: &str) -> Option<String> {
    if !head.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).all(settings_path_word) {
        return None;
    }
    let file = literal
        .strip_prefix("${rootDir}/")
        .or_else(|| literal.strip_prefix("${settingsDir}/"))
        .or_else(|| literal.strip_prefix("${rootProject.projectDir}/"))
        .or_else(|| literal.strip_prefix("$rootDir/"))
        .or_else(|| literal.strip_prefix("$settingsDir/"))
        .or_else(|| literal.strip_prefix("$rootProject.projectDir/"))
        .unwrap_or(literal);
    (!file.is_empty() && !file.contains('$')).then_some(file.to_string())
}

/// A settings file's declared catalogs, computed imports and the default
/// catalog's name (versionCatalog.ts catalogDeclarations).
fn catalog_declarations(code: &str, literals: &[String]) -> (Vec<DeclaredCatalog>, HashSet<String>, String) {
    let mut declared: Vec<DeclaredCatalog> = Vec::new();
    let mut computed: HashSet<String> = HashSet::new();

    let mut add = |name: Option<&str>, body: &str| {
        let Some(name) = name else { return };
        let valid = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
        if !valid {
            return;
        }
        // `\bfrom\b([^"{};]*)"(\d+)"(?!\s*[+,])`
        let bytes = body.as_bytes();
        let mut search = 0usize;
        while let Some(rel) = body[search..].find("from") {
            let at = search + rel;
            let word_before = at > 0 && is_word(bytes[at - 1]);
            let word_after = at + 4 < bytes.len() && is_word(bytes[at + 4]);
            search = at + 4;
            if word_before || word_after {
                continue;
            }
            let rest = &body[at + 4..];
            let Some(head_end) = rest.find('"') else { continue };
            let head = &rest[..head_end];
            if head.contains(['{', '}', ';']) {
                continue;
            }
            let digits: String = rest[head_end + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
            let Some(index) = digits.parse::<usize>().ok() else { continue };
            let following = rest[head_end + 1 + digits.len()..].trim_start();
            if following.starts_with('+') || following.starts_with(',') {
                continue;
            }
            let Some(literal) = literals.get(index) else { continue };
            let head = head.trim().trim_start_matches('(').trim();
            if head.is_empty() && literal.split(':').count() == 3 && !literal.contains('$') {
                declared.push(DeclaredCatalog::Artifact { name: name.to_string(), artifact: literal.clone() });
                return;
            }
            if let Some(file) = literal_path(head, literal) {
                declared.push(DeclaredCatalog::File { name: name.to_string(), file });
                return;
            }
        }
        computed.insert(name.to_string());
    };

    // `\bversionCatalogs\s*(?:\.\s*create\s*\(\s*"(\d+)"\s*\)\s*)?\{`
    let mut at = 0usize;
    while let Some(found) = find_word(code, at, "versionCatalogs") {
        let mut direct_name = None;
        // The direct `versionCatalogs.create("x") {` form.
        let after_dot = {
            let mut probe = found + "versionCatalogs".len();
            while probe < code.len() && (code.as_bytes()[probe] == b' ' || code.as_bytes()[probe] == b'\t') {
                probe += 1;
            }
            if probe < code.len() && code.as_bytes()[probe] == b'.' {
                probe += 1;
                while probe < code.len() && (code.as_bytes()[probe] == b' ' || code.as_bytes()[probe] == b'\t') {
                    probe += 1;
                }
                if code[probe..].starts_with("create") {
                    probe += "create".len();
                    while probe < code.len() && (code.as_bytes()[probe] == b' ' || code.as_bytes()[probe] == b'\t') {
                        probe += 1;
                    }
                    if probe < code.len() && code.as_bytes()[probe] == b'(' {
                        probe += 1;
                        while probe < code.len() && (code.as_bytes()[probe] == b' ' || code.as_bytes()[probe] == b'\t')
                        {
                            probe += 1;
                        }
                        let digits: String = code[probe..]
                            .strip_prefix('"')
                            .map(|q| q.chars().take_while(|c| c.is_ascii_digit()).collect())
                            .unwrap_or_default();
                        if let Ok(index) = digits.parse::<usize>() {
                            direct_name = literals.get(index).cloned();
                        }
                        // Skip to the closing paren of create(...).
                        while probe < code.len() && code.as_bytes()[probe] != b')' {
                            probe += 1;
                        }
                        if probe < code.len() {
                            probe += 1;
                        }
                    }
                }
                Some(probe)
            } else {
                Some(found + "versionCatalogs".len())
            }
        };
        let Some(after_dot) = after_dot else {
            at = found + "versionCatalogs".len();
            continue;
        };
        // Optional whitespace, then the `{` of the catalogs block.
        let mut probe = after_dot;
        while probe < code.len() && (code.as_bytes()[probe] == b' ' || code.as_bytes()[probe] == b'\t') {
            probe += 1;
        }
        let Some(brace) = code[probe..].find('{').map(|i| probe + i) else {
            at = found + "versionCatalogs".len();
            continue;
        };
        let open = brace;
        let catalogs = block(code, open);
        if let Some(name) = direct_name {
            add(Some(&name), catalogs);
        } else {
            // Child declarations: `create("x") {` or `name {`.
            let mut child_at = 0usize;
            while child_at < catalogs.len() {
                let b = catalogs.as_bytes();
                let child = find_word(catalogs, child_at, "create")
                    .or_else(|| find_word(catalogs, child_at, "register"))
                    .or_else(|| find_word(catalogs, child_at, "maybeCreate"))
                    .or_else(|| find_word(catalogs, child_at, "named"))
                    .or_else(|| find_word(catalogs, child_at, "getByName"))
                    .or_else(|| {
                        // The bare `name {` form.
                        let mut scan = child_at;
                        while scan < b.len() && !(b[scan].is_ascii_alphanumeric() || b[scan] == b'_') {
                            scan += 1;
                        }
                        (scan < b.len()).then_some(scan)
                    });
                let Some(child) = child else { break };
                let word: String = catalogs[child..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if word.is_empty() {
                    child_at = child + 1;
                    continue;
                }
                let create_family =
                    matches!(word.as_str(), "create" | "register" | "maybeCreate" | "named" | "getByName");
                if create_family {
                    let name = &catalogs[child + word.len()..];
                    let mut probe = 0usize;
                    let nb = name.as_bytes();
                    while probe < nb.len() && (nb[probe] == b' ' || nb[probe] == b'\t') {
                        probe += 1;
                    }
                    if probe < nb.len() && nb[probe] == b'(' {
                        probe += 1;
                        while probe < nb.len() && (nb[probe] == b' ' || nb[probe] == b'\t') {
                            probe += 1;
                        }
                        let digits: String = name[probe..]
                            .strip_prefix('"')
                            .map(|q| q.chars().take_while(|c| c.is_ascii_digit()).collect())
                            .unwrap_or_default();
                        if let (Ok(index), Some(brace)) = (digits.parse::<usize>(), name.find('{')) {
                            let body = block(catalogs, child + word.len() + brace);
                            if let Some(literal) = literals.get(index) {
                                add(Some(literal), body);
                            }
                            child_at = child + word.len() + brace + 1 + body.len();
                            continue;
                        }
                    }
                    // `create x {` without parens: treat the next word as the name.
                    let rest = &catalogs[child + word.len()..];
                    let mut probe = 0usize;
                    let rb = rest.as_bytes();
                    while probe < rb.len() && (rb[probe] == b' ' || rb[probe] == b'\t') {
                        probe += 1;
                    }
                    let next: String = rest[probe..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    if !next.is_empty()
                        && rest[probe + next.len()..].trim_start().starts_with('{')
                        && let Some(brace) = rest[probe + next.len()..].find('{')
                    {
                        let body = block(catalogs, child + word.len() + probe + next.len() + brace);
                        add(Some(&next), body);
                        child_at = child + word.len() + probe + next.len() + brace + 1 + body.len();
                        continue;
                    }
                    child_at = child + word.len();
                    continue;
                }
                // `name {` form.
                let rest = &catalogs[child + word.len()..];
                if rest.trim_start().starts_with('{')
                    && let Some(brace) = rest.find('{')
                {
                    let body = block(catalogs, child + word.len() + brace);
                    add(Some(&word), body);
                    child_at = child + word.len() + brace + 1 + body.len();
                    continue;
                }
                child_at = child + word.len();
            }
        }
        at = found + "versionCatalogs".len();
    }

    // `defaultLibrariesExtensionName` rename.
    let default = find_word(code, 0, "defaultLibrariesExtensionName").and_then(|at| {
        let rest = code[at + "defaultLibrariesExtensionName".len()..].trim_start();
        let rest = rest
            .strip_prefix('=')
            .map(|r| r.to_string())
            .or_else(|| rest.strip_prefix(".set(").map(|r| r.to_string()))?;
        let rest = rest.trim_start();
        let digits: String = rest.strip_prefix('"')?.chars().take_while(|c| c.is_ascii_digit()).collect();
        let index: usize = digits.parse().ok()?;
        let name = literals.get(index)?;
        (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')).then_some(name.clone())
    });

    (declared, computed, default.unwrap_or_else(|| "libs".to_string()))
}

/// A word boundary match of `word` from `from` on.
fn find_word(text: &str, from: usize, word: &str) -> Option<usize> {
    let start = from;
    let mut at = start;
    while let Some(found) = text[at..].find(word) {
        let hit = at + found;
        let bytes = text.as_bytes();
        let before_ok = hit == 0
            || !bytes[hit - 1].is_ascii_alphanumeric() && bytes[hit - 1] != b'_' && bytes[hit - 1] != b'.'
            || bytes[hit - 1] == b'{'
            || bytes[hit - 1] == b'('
            || bytes[hit - 1] == b' '
            || bytes[hit - 1] == b'\n';
        let after = hit + word.len();
        let after_ok = after >= bytes.len() || !bytes[after].is_ascii_alphanumeric() && bytes[after] != b'_';
        if before_ok && after_ok {
            return Some(hit);
        }
        at = hit + 1;
    }
    None
}

/// The catalogs a settings file declares (versionCatalog.ts declaredCatalogs).
pub fn declared_catalogs(settings: &str) -> Vec<DeclaredCatalog> {
    let (code, literals) = scan_settings(settings);
    catalog_declarations(&code, &literals).0
}

/// The default catalog's accessor name (versionCatalog.ts defaultCatalogName).
pub fn default_catalog_name(settings: &str) -> String {
    let (code, literals) = scan_settings(settings);
    catalog_declarations(&code, &literals).2
}

/// A version as declared: `1.2`, or a rich version's constraints
/// (versionCatalog.ts versionText).
fn version_text(catalog: &Catalog, value: Option<&Value>) -> Option<String> {
    let Value::Table { fields } = value? else {
        return scalar(value).map(|s| s.to_string());
    };
    if let Some(reference) = scalar(fields.get("ref")) {
        let version = catalog.by_alias("versions", reference).and_then(|e| e.value.as_ref());
        // `[versions]` entries can't refer to each other.
        if field(version, "ref").is_some() {
            return None;
        }
        return version_text(catalog, version);
    }
    let mut constraints = Vec::new();
    for (key, value) in fields.iter() {
        let text = match value {
            Value::Array { items } => items.iter().filter_map(|v| scalar(Some(v))).collect::<Vec<_>>().join(", "),
            _ => scalar(Some(value)).unwrap_or("").to_string(),
        };
        if !text.is_empty() {
            constraints.push(format!("{key} {text}"));
        }
    }
    if constraints.len() == 1 && constraints[0].starts_with("require ") {
        return Some(constraints[0]["require ".len()..].to_string());
    }
    (!constraints.is_empty()).then(|| constraints.join(", "))
}

/// `group:name` (a plugin's id) and version of an entry, or just the version
/// of a `[versions]` one (versionCatalog.ts describeEntry).
pub fn describe_entry(catalog: &Catalog, entry: &CatalogEntry) -> (Option<String>, Option<String>) {
    let value = entry.value.as_ref();
    match entry.section {
        Section::Bundles => (None, None),
        Section::Versions => (None, version_text(catalog, value)),
        section => {
            if let Some(short) = scalar(value) {
                let parts: Vec<&str> = short.split(':').map(|s| s.trim()).collect();
                let ids = if section == Section::Plugins { 1 } else { 2 };
                let id = parts[..parts.len().min(ids)].join(":");
                let version = parts.get(ids).map(|s| s.to_string());
                return (Some(id), version.filter(|v| !v.is_empty()));
            }
            let group = scalar(field(value, "group"));
            let name = scalar(field(value, "name"));
            let id = if section == Section::Plugins {
                scalar(field(value, "id")).map(|s| s.to_string())
            } else {
                scalar(field(value, "module")).map(|s| s.to_string()).or_else(|| match (group, name) {
                    (Some(g), Some(n)) => Some(format!("{g}:{n}")),
                    _ => None,
                })
            };
            (id, version_text(catalog, field(value, "version")))
        }
    }
}

/// The hover markdown of an entry (versionCatalog.ts hoverText).
pub fn hover_text(catalog: &Catalog, entry: &CatalogEntry) -> String {
    let summary = |e: &CatalogEntry| {
        let (id, version) = describe_entry(catalog, e);
        [id.filter(|s| !s.is_empty()), version]
            .into_iter()
            .flatten()
            .map(|s| format!("`{s}`"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut parts = Vec::new();
    match entry.section {
        Section::Bundles => {
            let members: &[Value] = match entry.value.as_ref() {
                Some(Value::Array { items }) => items,
                _ => &[],
            };
            let list: Vec<String> = members
                .iter()
                .filter_map(|v| scalar(Some(v)))
                .map(|name| {
                    let library = catalog.by_alias("libraries", name);
                    let described = library.map(summary).unwrap_or_default();
                    let text = if described.is_empty() { format!("`{name}`") } else { described };
                    format!("- {text}")
                })
                .collect();
            parts.push(list.join("\n"));
        }
        _ => parts.push(summary(entry)),
    }
    parts.push(format!("```toml\n{}\n```", entry.source));
    let file = catalog.path.rsplit('/').next().unwrap_or(&catalog.path);
    if !file.is_empty() {
        parts.push(file.to_string());
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = r#"[versions]
springBoot = "3.5.16"
kotlin = "2.2.0" # comment

[libraries]
spring-boot-starter = { module = "org.springframework.boot:spring-boot-starter", version.ref = "springBoot" }
"jackson_kotlin" = "com.fasterxml.jackson.module:jackson-module-kotlin:2.19.0"
groovy.module = "org.apache.groovy:groovy"

[bundles]
web = [
  "spring-boot-starter",
  "jackson_kotlin",
]

[plugins]
kotlin-jvm = { id = "org.jetbrains.kotlin.jvm", version.ref = "kotlin" }
"#;

    fn parse(text: &str) -> Catalog {
        parse_catalog("libs", "/p/gradle/libs.versions.toml", text)
    }

    fn alias_of(catalog: &Catalog, accessor: &str) -> Option<String> {
        let segments: Vec<&str> = accessor.split('.').collect();
        catalog_entry(catalog, &segments).map(|(e, _)| e.alias.clone())
    }

    #[test]
    fn reads_the_aliases_of_each_table_with_where_they_are_declared() {
        let catalog = parse(TOML);
        let rows: Vec<(Section, &str, usize, usize)> =
            catalog.entries.iter().map(|e| (e.section, e.alias.as_str(), e.line, e.col)).collect();
        assert_eq!(
            rows,
            vec![
                (Section::Versions, "springBoot", 1, 0),
                (Section::Versions, "kotlin", 2, 0),
                (Section::Libraries, "spring-boot-starter", 5, 0),
                (Section::Libraries, "jackson_kotlin", 6, 1),
                (Section::Libraries, "groovy", 7, 0),
                (Section::Bundles, "web", 10, 0),
                (Section::Plugins, "kotlin-jvm", 16, 0),
            ]
        );
        assert_eq!(catalog.entries[1].source, "kotlin = \"2.2.0\"");
    }

    #[test]
    fn maps_build_script_accessors_to_entries_the_way_gradle_generates_them() {
        let catalog = parse(TOML);
        assert_eq!(accessor_segments("spring-boot_starter.web"), vec!["spring", "boot", "starter", "web"]);
        assert_eq!(alias_of(&catalog, "spring.boot.starter").as_deref(), Some("spring-boot-starter"));
        assert_eq!(alias_of(&catalog, "jackson.kotlin").as_deref(), Some("jackson_kotlin"));
        assert_eq!(alias_of(&catalog, "versions.springBoot.get").as_deref(), Some("springBoot"));
        assert_eq!(alias_of(&catalog, "bundles.web").as_deref(), Some("web"));
        assert_eq!(alias_of(&catalog, "plugins.kotlin.jvm").as_deref(), Some("kotlin-jvm"));
        assert_eq!(alias_of(&catalog, "spring.web"), None);
        assert_eq!(alias_of(&catalog, "versions"), None);
    }

    #[test]
    fn treats_separators_and_capitals_as_the_generated_getter_does() {
        let c = parse(
            "[libraries]\na-b_c = \"g:1:1\"\n\"d.e\" = \"g:2:1\"\nfoo-Bar = \"g:3:1\"\nfoo-BOM = \"g:4:1\"\nfooBaz = \"g:5:1\"\n",
        );
        assert_eq!(alias_of(&c, "a.b.c").as_deref(), Some("a-b_c"));
        assert_eq!(alias_of(&c, "d.e").as_deref(), Some("d.e"));
        assert_eq!(alias_of(&c, "foo.bar").as_deref(), Some("foo-Bar"));
        assert_eq!(alias_of(&c, "foo.bom").as_deref(), Some("foo-BOM"));
        assert_eq!(alias_of(&c, "foo.BOM").as_deref(), Some("foo-BOM"));
        assert_eq!(alias_of(&c, "fooBaz").as_deref(), Some("fooBaz"));
        assert_eq!(alias_of(&c, "foobaz"), None);
        assert_eq!(alias_of(&c, "foo.baz"), None);
    }

    #[test]
    fn tells_an_alias_from_another_it_is_a_prefix_of() {
        let both = parse("[libraries]\nandroidx-core = \"a:core:1\"\nandroidx-core-ktx = \"a:core-ktx:1\"\n");
        assert_eq!(alias_of(&both, "androidx.core").as_deref(), Some("androidx-core"));
        assert_eq!(alias_of(&both, "androidx.core.ktx").as_deref(), Some("androidx-core-ktx"));
        assert_eq!(alias_of(&both, "androidx.core.asProvider").as_deref(), Some("androidx-core"));
        assert_eq!(alias_of(&both, "androidx"), None);
        assert_eq!(alias_of(&both, "androidx.core.testing"), None);
    }

    #[test]
    fn finds_the_accessor_chain_under_the_caret() {
        let line = "    implementation(libs.spring.boot.starter)";
        let hit = chain_at(line, line.find("boot").unwrap()).unwrap();
        assert_eq!(hit.0, line.find("libs").unwrap());
        assert_eq!(hit.1, line.find(')').unwrap());
        assert_eq!(hit.2, vec!["libs", "spring", "boot", "starter"]);
        assert!(chain_at(line, 6).is_none());
    }

    #[test]
    fn reads_coordinates_and_versions_in_every_notation() {
        let c = parse(
            "[versions]\nagp = \"8.7.0\"\nrich = { strictly = \"[1.7, 1.8[\", prefer = \"1.7.25\" }\nrequired = { require = \"4.2\" }\n\n[libraries]\nshort = \"g:short:1.0\"\nmodule = { module = \"g:module\", version = \"2.0\" }\nsplit = { group = \"g\", name = \"split\", version.ref = \"agp\" }\nnested = { module = \"g:nested\", version = { ref = \"agp\" } }\ninline-rich = { module = \"g:rich\", version = { strictly = \"3.0\", reject = [\"3.1\", \"3.2\"], rejectAll = true } }\nby-rich = { module = \"g:by-rich\", version.ref = \"rich\" }\nby-required = { module = \"g:by-required\", version.ref = \"required\" }\nbom-managed = { module = \"g:managed\" }\ndotted.module = \"g:dotted\"\ndotted.version.ref = \"agp\"\nmissing = { module = \"g:missing\", version.ref = \"nope\" }\nhash = \"g:hash:1.0 #1\" # a comment\n\n[libraries.table]\ngroup = \"g\"\nname = \"table\"\nversion = \"5.0\"\n\n[plugins]\napp = { id = \"com.android.application\", version.ref = \"agp\" }\nshort = \"org.example.plugin:1.2\"\n",
        );
        let described = |alias: &str| {
            let entry = c.entries.iter().find(|e| e.alias == alias).unwrap();
            let (id, version) = describe_entry(&c, entry);
            (id, version)
        };
        assert_eq!(described("short"), (Some("g:short".into()), Some("1.0".into())));
        assert_eq!(described("module"), (Some("g:module".into()), Some("2.0".into())));
        assert_eq!(described("split"), (Some("g:split".into()), Some("8.7.0".into())));
        assert_eq!(described("nested"), (Some("g:nested".into()), Some("8.7.0".into())));
        assert_eq!(
            described("inline-rich"),
            (Some("g:rich".into()), Some("strictly 3.0, reject 3.1, 3.2, rejectAll true".into()))
        );
        assert_eq!(described("by-rich"), (Some("g:by-rich".into()), Some("strictly [1.7, 1.8[, prefer 1.7.25".into())));
        assert_eq!(described("by-required"), (Some("g:by-required".into()), Some("4.2".into())));
        assert_eq!(described("bom-managed"), (Some("g:managed".into()), None));
        assert_eq!(described("dotted"), (Some("g:dotted".into()), Some("8.7.0".into())));
        assert_eq!(described("missing"), (Some("g:missing".into()), None));
        assert_eq!(described("hash"), (Some("g:hash".into()), Some("1.0 #1".into())));
        assert_eq!(described("table"), (Some("g:table".into()), Some("5.0".into())));
        let dotted = c.entries.iter().find(|e| e.alias == "dotted").unwrap();
        assert_eq!(dotted.source, "dotted.module = \"g:dotted\"\ndotted.version.ref = \"agp\"");
        let table = c.entries.iter().find(|e| e.alias == "table").unwrap();
        assert_eq!((table.line, table.col), (19, 11));
    }

    #[test]
    fn describes_an_entry_on_hover() {
        let catalog = parse(TOML);
        let hover = |accessor: &str| {
            let segments: Vec<&str> = accessor.split('.').collect();
            let (entry, _) = catalog_entry(&catalog, &segments).unwrap();
            hover_text(&catalog, entry)
        };
        assert_eq!(
            hover("spring.boot.starter"),
            [
                "`org.springframework.boot:spring-boot-starter` `3.5.16`",
                "```toml\nspring-boot-starter = { module = \"org.springframework.boot:spring-boot-starter\", version.ref = \"springBoot\" }\n```",
                "libs.versions.toml"
            ]
            .join("\n\n")
        );
        assert!(hover("versions.kotlin").contains("`2.2.0`\n"));
        assert!(hover("bundles.web").contains(
            "- `org.springframework.boot:spring-boot-starter` `3.5.16`\n- `com.fasterxml.jackson.module:jackson-module-kotlin` `2.19.0`"
        ));
        assert!(hover("plugins.kotlin.jvm").contains("`org.jetbrains.kotlin.jvm` `2.2.0`"));
    }

    #[test]
    fn normalizes_reference_separators_but_keeps_case() {
        let c = parse(
            "[versions]\ncore-Version = \"2\"\n[libraries]\ncore-Api = { module=\"g:api\", version.ref=\"core_Version\" }\nwrong = { module=\"g:other\", version.ref=\"core.version\" }\n[plugins]\napp = { id=\"g.app\", version.ref=\"core.Version\" }\n[bundles]\nall = [\"core_api\", \"core.Api\"]\n",
        );
        let (id, version) = describe_entry(&c, &c.entries[1]);
        assert_eq!((id, version), (Some("g:api".into()), Some("2".into())));
        let (_, version) = describe_entry(&c, &c.entries[2]);
        assert_eq!(version, None);
        let (_, version) = describe_entry(&c, &c.entries[3]);
        assert_eq!(version, Some("2".into()));
        assert!(hover_text(&c, &c.entries[4]).contains("- `core_api`"));
    }

    #[test]
    fn names_a_bundle_member_that_isnt_declared() {
        let c = parse("[bundles]\nweb = [\"gone\"]\n");
        assert!(hover_text(&c, &c.entries[0]).contains("- `gone`"));
    }

    #[test]
    fn goes_to_an_entry_whose_value_is_still_being_typed() {
        let c = parse("[versions]\nagp =\n");
        assert_eq!(c.entries.len(), 1);
        assert_eq!(c.entries[0].alias, "agp");
        assert_eq!((c.entries[0].line, c.entries[0].col), (1, 0));
        assert!(c.entries[0].value.is_none());
    }

    #[test]
    fn decodes_basic_strings_and_multiline_continuations_while_retaining_source_positions() {
        let source = [
            "[versions]",
            "core-version = \"\"\"",
            "2.\\",
            "  1\"\"\"",
            "[libraries]",
            "dep = {module=\"g:dep\", version.ref=\"core\\u002dversion\"}",
            "literal = 'g:a:\\u0031'",
            "other = '''\ng:other:2'''",
            "[bundles]",
            "all = [\"d\\U00000065p\"]",
        ]
        .join("\r\n");
        let c = parse(&source);
        assert_eq!(c.entries[1].line, 5);
        assert!(c.entries[1].source.contains("core\\u002dversion"));
        let described = |entry: &CatalogEntry| {
            let (id, version) = describe_entry(&c, entry);
            (id, version)
        };
        assert_eq!(described(&c.entries[1]), (Some("g:dep".into()), Some("2.1".into())));
        assert_eq!(described(&c.entries[2]).1, Some("\\u0031".into()));
        assert_eq!(described(&c.entries[3]), (Some("g:other".into()), Some("2".into())));
        let spans: Vec<(String, String)> =
            c.references.iter().map(|r| (r.name.clone(), source[r.from..r.to].to_string())).collect();
        assert_eq!(
            spans,
            vec![("core-version".into(), "\"core\\u002dversion\"".into()), ("dep".into(), "\"d\\U00000065p\"".into())]
        );
    }

    #[test]
    fn reads_crlf_files_and_empty_files_and_other_tables() {
        let c = parse("[versions]\r\na = \"1\"\r\nb = \"2\"\r\n");
        assert_eq!(c.entries.len(), 2);
        assert_eq!(c.entries[0].source, "a = \"1\"");
        assert_eq!(c.entries[1].line, 2);
        assert!(parse("").entries.is_empty());
        assert!(
            parse("[metadata]\nformat.version = \"1.1\"\n[other]\nx = \"1\"\n[[libraries]]\ny = \"2\"\n")
                .entries
                .is_empty()
        );
    }

    #[test]
    fn keeps_other_entries_usable_next_to_broken_ones() {
        for broken in [
            "broken = \"g:b:1".to_string(),
            "broken =".to_string(),
            "broken = { module = \"g:b\", version.ref = ".to_string(),
            "broken = [\n  \"a\",".to_string(),
            "broken".to_string(),
            "broken : \"x\"".to_string(),
            // "endless nesting": 5000 nested arrays, past MAX_DEPTH.
            format!("broken = {}", "[".repeat(5000)),
        ] {
            let c = parse(&format!(
                "[libraries]\nbefore = \"g:before:1\"\n{broken}\nafter = \"g:after:1\"\n\n[plugins]\np = \"x:1\"\n"
            ));
            let aliases: Vec<&str> = c.entries.iter().map(|e| e.alias.as_str()).collect();
            assert_eq!(
                aliases.into_iter().filter(|a| *a != "broken").collect::<Vec<_>>(),
                vec!["before", "after", "p"],
                "broken: {broken}"
            );
            let after = c.entries.iter().find(|e| e.alias == "after").unwrap();
            let (id, version) = describe_entry(&c, after);
            assert_eq!((id, version), (Some("g:after".into()), Some("1".into())));
        }
    }

    #[test]
    fn reads_kotlin_declarations() {
        let settings = "dependencyResolutionManagement {\n  versionCatalogs {\n    create(\"commonLibs\") { from(files(\"../shared/common.versions.toml\")) }\n    create('tools') {\n      from(files('gradle/tools.versions.toml'))\n    }\n    create(\"platformLibs\") { from(\"com.acme:platform-catalog:1.4.0\") }\n  }\n}";
        assert_eq!(
            declared_catalogs(settings),
            vec![
                DeclaredCatalog::File { name: "commonLibs".into(), file: "../shared/common.versions.toml".into() },
                DeclaredCatalog::File { name: "tools".into(), file: "gradle/tools.versions.toml".into() },
                DeclaredCatalog::Artifact {
                    name: "platformLibs".into(),
                    artifact: "com.acme:platform-catalog:1.4.0".into()
                },
            ]
        );
    }

    #[test]
    fn reads_direct_and_published_imports_alongside_blocks() {
        let settings = "dependencyResolutionManagement {\n  versionCatalogs.create(\"tools\") { from(files(\"gradle/deps.toml\")) }\n  versionCatalogs { common { from(files('gradle/common.toml')) } }\n  versionCatalogs . create('platformLibs') { from(\"com.acme:platform-catalog:1.4.0\") }\n}";
        assert_eq!(
            declared_catalogs(settings),
            vec![
                DeclaredCatalog::File { name: "tools".into(), file: "gradle/deps.toml".into() },
                DeclaredCatalog::File { name: "common".into(), file: "gradle/common.toml".into() },
                DeclaredCatalog::Artifact {
                    name: "platformLibs".into(),
                    artifact: "com.acme:platform-catalog:1.4.0".into()
                },
            ]
        );
    }

    #[test]
    fn ignores_imports_in_strings_comments_and_unrelated_containers() {
        let settings = "\n  println(\"\"\"versionCatalogs.create(\"fake\") { from(files(\"bad.toml\")) }\"\"\")\n  // versionCatalogs.create(\"commented\") { from(\"g:a:1\") }\n  /* versionCatalogs.create(\"hidden\") { from(files(\"other.toml\")) } */\n  configurations.create(\"other\") { from(files(\"bad.toml\")) }\n";
        assert!(declared_catalogs(settings).is_empty());
    }

    #[test]
    fn reads_groovy_declarations() {
        let settings = "dependencyResolutionManagement {\n  versionCatalogs {\n    tools {\n      from(files(\"gradle/tools.versions.toml\"))\n      version('x', '1')\n    }\n    testLibs { from files('gradle/test.versions.toml') }\n  }\n}";
        assert_eq!(
            declared_catalogs(settings),
            vec![
                DeclaredCatalog::File { name: "tools".into(), file: "gradle/tools.versions.toml".into() },
                DeclaredCatalog::File { name: "testLibs".into(), file: "gradle/test.versions.toml".into() },
            ]
        );
    }

    #[test]
    fn reads_literal_paths_below_the_settings_folder() {
        let from = |arg: &str| declared_catalogs(&format!("versionCatalogs {{ create(\"x\") {{ from({arg}) }} }}"));
        let file = vec![DeclaredCatalog::File { name: "x".into(), file: "gradle/x.versions.toml".into() }];
        assert_eq!(from("files(\"$rootDir/gradle/x.versions.toml\")"), file);
        assert_eq!(from("files(\"${rootDir}/gradle/x.versions.toml\")"), file);
        assert_eq!(from("files(rootDir.resolve(\"gradle/x.versions.toml\"))"), file);
        assert_eq!(from("files(File(rootDir, \"gradle/x.versions.toml\"))"), file);
        assert_eq!(from("layout.rootDirectory.files(\"gradle/x.versions.toml\")"), file);
    }

    #[test]
    fn leaves_out_computed_and_commented_declarations() {
        assert_eq!(
            declared_catalogs(
                "versionCatalogs {\n  create(\"a\") { from(files(path)) }\n  create(\"b\") { from(files(\"$dir/b.versions.toml\")) }\n  create(\"c\") { from(files(dir.resolve(\"c.versions.toml\"))) }\n  create(\"d\") { library(\"x\", \"g:a:1\") }\n  // create(\"e\") { from(files(\"e.versions.toml\")) }\n  /* create(\"f\") { from(files(\"f.versions.toml\")) } */\n  create(\"g\") { from(files(\"g.versions.toml\")) } // https://example.com\n}"
            ),
            vec![DeclaredCatalog::File { name: "g".into(), file: "g.versions.toml".into() }]
        );
        assert!(declared_catalogs("tools { from(files(\"a.versions.toml\")) }").is_empty());
    }

    #[test]
    fn skips_quoted_declarations_without_counting_literal_braces() {
        let settings = [
            "println(\"\"\"versionCatalogs { fake { from(files(\"bad.toml\")) } }\"\"\")",
            "println('defaultLibrariesExtensionName = \"wrong\"')",
            "versionCatalogs { tools { from(files(\"gradle/deps}.toml\")) } }",
            "/* unclosed /* versionCatalogs { fake { from(files(\"bad.toml\")) } }",
        ]
        .join("\n");
        assert_eq!(
            declared_catalogs(&settings),
            vec![DeclaredCatalog::File { name: "tools".into(), file: "gradle/deps}.toml".into() }]
        );
        assert_eq!(default_catalog_name(&settings), "libs");
    }

    #[test]
    fn reads_the_default_catalogs_name() {
        assert_eq!(default_catalog_name(""), "libs");
        assert_eq!(default_catalog_name("defaultLibrariesExtensionName = \"projectLibs\""), "projectLibs");
        assert_eq!(default_catalog_name("defaultLibrariesExtensionName.set('projectLibs')"), "projectLibs");
        assert_eq!(default_catalog_name("// defaultLibrariesExtensionName = \"old\""), "libs");
    }
}
