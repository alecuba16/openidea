//! The GraphQL tool window (features/graphql, IDEA's GraphQL plugin
//! scoped; store.ts:38 TOOL_WINDOW "graphql", anchor bottom, order 49):
//! "Schemas and Project Structure" lists each discovered schema with its
//! discovery summary, errors and endpoints; "Query Result" shows the last
//! query's response. Query execution rides the HTTP client's `http_execute`
//! over an `.http` request text (model.ts:647 httpRequestText). Schema
//! completion stays out of the port (graphql-lsp owns editing).

use crate::notifications;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::App;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::collections::HashSet;
use std::sync::Arc;

/// Row height, GraphQL.module.css .row.
const ROW_HEIGHT: f32 = 26.0;
/// The tree row icon, the module's 16px glyph.
const ICON_SIZE: f32 = 16.0;

/// graphql-config file names, most specific first (model.ts:16).
pub const CONFIG_NAMES: [&str; 9] = [
    "graphql.config.yml",
    "graphql.config.yaml",
    "graphql.config.json",
    "graphql.config.js",
    "graphql.config.ts",
    ".graphqlrc",
    ".graphqlrc.yml",
    ".graphqlrc.yaml",
    ".graphqlrc.json",
];

/// graphql-config's environment variables: `${NAME}` or `${NAME:default}`
/// (model.ts:231).
fn env_variables(text: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'$' && bytes[i + 1] == b'{' {
            let start = i + 2;
            let mut j = start;
            while j < bytes.len() && bytes[j] != b'}' {
                j += 1;
            }
            if j < bytes.len() {
                let inner = &text[start..j];
                let (name, fallback) = match inner.find(':') {
                    Some(c) => (inner[..c].to_string(), Some(inner[c + 1..].to_string())),
                    None => (inner.to_string(), None),
                };
                out.push((name, fallback));
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Whether a file name is a schema file (model.ts:93 isSchemaFile).
pub fn is_schema_file(name: &str) -> bool {
    let Some(dot) = name.rfind('.') else { return false };
    dot > 0 && matches!(name[dot + 1..].to_ascii_lowercase().as_str(), "graphql" | "graphqls" | "gql")
}

/// Whether a file name is a graphql-config file (model.ts:99).
pub fn is_config_file(name: &str) -> bool {
    CONFIG_NAMES.contains(&name)
}

/// An endpoint a config declares (model.ts:33).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Endpoint {
    pub name: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
}

/// A parsed graphql-config (model.ts:39).
#[derive(Clone, Debug, Default)]
pub struct GraphQLConfig {
    pub schema: Vec<String>,
    pub endpoints: Vec<Endpoint>,
    /// A JS/TS config: its contents are code and are not evaluated.
    pub dynamic: bool,
    pub variables: Vec<String>,
}

/// The YAML a graphql-config uses, the subset model.ts:107 parseYaml reads:
/// nested maps, `-` lists, scalars and flow lists, quotes and comments.
#[derive(Clone, Debug, PartialEq)]
pub enum Yaml {
    Str(String),
    List(Vec<Yaml>),
    Map(Vec<(String, Yaml)>),
}

impl Yaml {
    pub fn get(&self, key: &str) -> Option<&Yaml> {
        match self {
            Yaml::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// asStrings (model.ts:183): a string is itself, a list flattens, a map
    /// contributes its keys.
    pub fn as_strings(&self) -> Vec<String> {
        match self {
            Yaml::Str(s) => (!s.is_empty()).then(|| s.clone()).into_iter().collect(),
            Yaml::List(items) => items.iter().flat_map(|i| i.as_strings()).collect(),
            Yaml::Map(entries) => entries.iter().map(|(k, _)| k.clone()).collect(),
        }
    }
}

/// Comments blanked from a line, quotes respected (model.ts:154 stripComment).
fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut quote: Option<u8> = None;
    for (i, &c) in bytes.iter().enumerate() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if c == b'\'' || c == b'"' {
            quote = Some(c);
        } else if c == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            return &line[..i];
        }
    }
    line
}

/// One unindented non-empty line of a config.
struct YamlLine {
    indent: usize,
    text: String,
}

impl Clone for YamlLine {
    fn clone(&self) -> Self {
        YamlLine { indent: self.indent, text: self.text.clone() }
    }
}

fn yaml_lines(text: &str) -> Vec<YamlLine> {
    text.lines()
        .map(|raw| {
            let stripped = strip_comment(raw);
            let indent = stripped.len() - stripped.trim_start().len();
            YamlLine { indent, text: stripped.trim().to_string() }
        })
        .filter(|l| !l.text.is_empty() && l.text != "---")
        .collect()
}

fn unquote(s: &str) -> &str {
    let b = s.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] { &s[1..s.len() - 1] } else { s }
}

/// `"key: value"` split, quotes respected (model.ts:166 keyOf).
fn key_of(text: &str) -> Option<(String, String)> {
    let mut quote: Option<char> = None;
    for (i, c) in text.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if c == ':' {
            let key = unquote(text[..i].trim()).to_string();
            let value = text[i + 1..].trim().to_string();
            return Some((key, value));
        }
    }
    None
}

/// A scalar or flow list (model.ts:171).
fn scalar(text: &str) -> Yaml {
    if text.starts_with('[') && text.ends_with(']') {
        let inner = text[1..text.len() - 1].trim();
        if inner.is_empty() {
            return Yaml::List(Vec::new());
        }
        return Yaml::List(
            inner
                .split(',')
                .filter(|s| !s.trim().is_empty())
                .map(|s| Yaml::Str(unquote(s.trim()).to_string()))
                .collect(),
        );
    }
    Yaml::Str(unquote(text).to_string())
}

fn parse_yaml_block(lines: &[YamlLine], i: &mut usize, indent: usize) -> Yaml {
    if *i >= lines.len() || lines[*i].indent < indent {
        return Yaml::Str(String::new());
    }
    let line = &lines[*i];
    let is_item = line.text == "-" || line.text.starts_with("- ");
    if is_item { parse_yaml_list(lines, i, line.indent) } else { parse_yaml_map(lines, i, line.indent) }
}

fn parse_yaml_list(lines: &[YamlLine], i: &mut usize, indent: usize) -> Yaml {
    let mut out = Vec::new();
    while *i < lines.len() && lines[*i].indent == indent {
        let text = lines[*i].text.strip_prefix('-').unwrap_or("").trim().to_string();
        if text.is_empty() {
            *i += 1;
            out.push(parse_yaml_block(lines, i, indent + 1));
        } else if key_of(&text).is_some() {
            // "- key: value" opens a map whose further keys sit past the
            // dash; reindent the block to the map's own column.
            let mut j = *i;
            let mut one = vec![YamlLine { indent: indent + 2, text }];
            j += 1;
            while j < lines.len() && lines[j].indent > indent {
                one.push(lines[j].clone());
                j += 1;
            }
            let base = one[0].indent;
            let normalized: Vec<YamlLine> = one
                .iter()
                .map(|l| {
                    let rel = l.indent.saturating_sub(indent + 2);
                    YamlLine { indent: base + rel, text: l.text.clone() }
                })
                .collect();
            let mut k = 0;
            let map = parse_yaml_map(&normalized, &mut k, base);
            *i = j;
            out.push(map);
        } else {
            *i += 1;
            out.push(scalar(&text));
        }
    }
    Yaml::List(out)
}

fn parse_yaml_map(lines: &[YamlLine], i: &mut usize, indent: usize) -> Yaml {
    let mut out: Vec<(String, Yaml)> = Vec::new();
    while *i < lines.len() && lines[*i].indent == indent {
        let Some((key, value)) = key_of(&lines[*i].text) else { break };
        *i += 1;
        let entry = if value.is_empty() { parse_yaml_block(lines, i, indent + 1) } else { scalar(&value) };
        out.push((key, entry));
    }
    Yaml::Map(out)
}

/// Reads a graphql-config file (model.ts:209 parseConfig): YAML or JSON,
/// `schema`/`schemaPath` pointers, `extensions.endpoints`, the legacy
/// `schemaPath`, and the `${NAME}` variables its text uses.
pub fn parse_config(name: &str, text: &str) -> GraphQLConfig {
    let mut variables: Vec<String> = Vec::new();
    for (n, _) in env_variables(text) {
        if !variables.contains(&n) {
            variables.push(n);
        }
    }
    let mut config = GraphQLConfig { variables, ..Default::default() };
    if name.ends_with(".js") || name.ends_with(".ts") {
        config.dynamic = true;
        return config;
    }
    let trimmed = text.trim_start();
    let data = if name.ends_with(".json") || trimmed.starts_with('{') {
        serde_json::from_str::<serde_json::Value>(text).ok()
    } else {
        let lines = yaml_lines(text);
        let mut i = 0;
        let parsed = parse_yaml_block(&lines, &mut i, 0);
        serde_json::to_value(parsed_to_json(&parsed)).ok()
    };
    let Some(serde_json::Value::Object(o)) = data else { return config };
    if let Some(schema) = o.get("schema").and_then(json_as_strings) {
        config.schema = schema;
    }
    for extra in o.get("schemaPath").and_then(json_as_strings).unwrap_or_default() {
        config.schema.push(extra);
    }
    if let Some(serde_json::Value::Object(extensions)) = o.get("extensions") {
        config.endpoints = extensions.get("endpoints").map(json_as_endpoints).unwrap_or_default();
    }
    config
}

fn parsed_to_json(y: &Yaml) -> serde_json::Value {
    match y {
        Yaml::Str(s) => serde_json::Value::String(s.clone()),
        Yaml::List(items) => serde_json::Value::Array(items.iter().map(parsed_to_json).collect()),
        Yaml::Map(entries) => {
            serde_json::Value::Object(entries.iter().map(|(k, v)| (k.clone(), parsed_to_json(v))).collect())
        }
    }
}

/// asStrings over a JSON value (model.ts:183).
fn json_as_strings(v: &serde_json::Value) -> Option<Vec<String>> {
    match v {
        serde_json::Value::String(s) => Some(vec![s.clone()]),
        serde_json::Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                if let Some(mut part) = json_as_strings(item) {
                    out.append(&mut part);
                }
            }
            Some(out)
        }
        serde_json::Value::Object(map) => Some(map.keys().cloned().collect()),
        _ => None,
    }
}

/// asEndpoints over a JSON value (model.ts:196).
fn json_as_endpoints(v: &serde_json::Value) -> Vec<Endpoint> {
    let serde_json::Value::Object(map) = v else { return Vec::new() };
    map.iter()
        .filter_map(|(name, e)| match e {
            serde_json::Value::String(url) => {
                Some(Endpoint { name: name.clone(), url: url.clone(), headers: Vec::new() })
            }
            serde_json::Value::Object(o) => {
                let url = o.get("url")?.as_str()?.to_string();
                let headers = match o.get("headers") {
                    Some(serde_json::Value::Object(h)) => {
                        h.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()
                    }
                    _ => Vec::new(),
                };
                Some(Endpoint { name: name.clone(), url, headers })
            }
            _ => None,
        })
        .collect()
}

/// `text` with its `${NAME}` / `${NAME:default}` replaced (model.ts:234).
pub fn expand_variables(text: &str, values: &std::collections::HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let before = &rest[..start];
        let inner_start = start + 2;
        let Some(close) = rest[inner_start..].find('}') else {
            out.push_str(rest);
            return out;
        };
        let inner = &rest[inner_start..inner_start + close];
        let (name, fallback) = match inner.find(':') {
            Some(c) => (&inner[..c], Some(&inner[c + 1..])),
            None => (inner, None),
        };
        let value = values.get(name).cloned().or_else(|| fallback.map(|f| f.to_string())).unwrap_or_default();
        out.push_str(before);
        out.push_str(&value);
        rest = &rest[inner_start + close + 1..];
    }
    out.push_str(rest);
    out
}

/// A response size as the result header shows it (model.ts:248 formatSize).
pub fn format_size(bytes: f64) -> String {
    if bytes < 1024.0 { format!("{} bytes", bytes as u64) } else { format!("{:.1} kb", bytes / 1024.0) }
}

/// Errors in a GraphQL response body (model.ts:636 responseErrorCount).
pub fn response_error_count(body: Option<&str>) -> usize {
    let Some(body) = body else { return 0 };
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("errors").and_then(|e| e.as_array()).map(|a| a.len()))
        .unwrap_or(0)
}

/// Pretty-prints a JSON body (model.ts:685 formatBody); other bodies show
/// as received.
pub fn format_body(body: Option<&str>) -> String {
    let Some(body) = body else { return String::new() };
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| body.to_string())
}

/// Definitions counted like IDEA's summary (model.ts:50 SchemaStats).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchemaStats {
    pub types: usize,
    pub inputs: usize,
    pub enums: usize,
    pub directives: usize,
}

/// A named type a definition refers to (model.ts:58).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeReference {
    pub name: String,
    pub owner: String,
    pub line: usize,
    pub col: usize,
}

/// A schema file's light analysis (model.ts:67).
#[derive(Clone, Debug, Default)]
pub struct SchemaFile {
    pub path: String,
    pub stats: SchemaStats,
    pub defined: Vec<String>,
    pub references: Vec<TypeReference>,
}

/// One schema: a config file's, or the project-wide default (model.ts:75).
#[derive(Clone, Debug, Default)]
pub struct SchemaProject {
    pub key: String,
    pub config_path: Option<String>,
    pub root: String,
    pub pointers: Vec<String>,
    pub files: Vec<SchemaFile>,
    /// Schema pointers that are URLs.
    pub remote: Vec<String>,
    pub endpoints: Vec<Endpoint>,
    pub dynamic: bool,
    pub variables: Vec<String>,
}

/// Comments and strings blanked out, offsets kept (model.ts:318 codeOnly).
fn code_only(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find(['"', '#']) {
        let before = &rest[..open];
        if rest[open..].starts_with("\"\"\"") {
            let after = &rest[open + 3..];
            let Some(close) = after.find("\"\"\"") else {
                out.push_str(before);
                out.push_str(&" ".repeat(rest[open..].len()));
                return out;
            };
            out.push_str(before);
            out.push_str(&" ".repeat(3 + close + 3));
            let consumed = &rest[open..open + 3 + close + 3];
            out.push_str(&"\n".repeat(consumed.matches('\n').count()));
            rest = consumed;
        } else if rest[open..].starts_with('#') {
            let line_end = rest[open..].find('\n').map(|i| open + i).unwrap_or(rest.len());
            out.push_str(before);
            out.push_str(&" ".repeat(line_end - open));
            rest = &rest[line_end..];
        } else {
            let after = &rest[open + 1..];
            let Some(close) = after.find('"') else {
                out.push_str(before);
                out.push_str(&" ".repeat(rest[open..].len()));
                return out;
            };
            out.push_str(before);
            out.push_str(&" ".repeat(2 + close));
            rest = &rest[open + 2 + close..];
        }
    }
    out.push_str(rest);
    out
}

/// Is `c` a GraphQL name character ([_A-Za-z][_0-9A-Za-z]*).
fn is_name_start(c: char) -> bool {
    c == '_' || c.is_ascii_alphabetic()
}

fn is_name_char(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric()
}

/// The next identifier at or after `at` (matchAll's per-position scan).
fn next_ident(code: &str, at: usize) -> Option<(String, usize)> {
    let bytes = code.as_bytes();
    let mut i = at;
    while i < bytes.len() {
        let c = code[i..].chars().next()?;
        if is_name_start(c) {
            let start = i;
            let mut end = i + c.len_utf8();
            while end < bytes.len() {
                let c2 = code[end..].chars().next().unwrap();
                if !is_name_char(c2) {
                    break;
                }
                end += c2.len_utf8();
            }
            return Some((code[start..end].to_string(), start));
        }
        i += c.len_utf8();
    }
    None
}

const BUILTIN_TYPES: [&str; 5] = ["String", "Int", "Float", "Boolean", "ID"];

/// Definitions and type references of a schema file (model.ts:330
/// analyzeSchema): a light parse, enough for discovery.
pub fn analyze_schema(text: &str) -> SchemaStatsDef {
    let code = code_only(text);
    let mut line_starts = vec![0usize];
    for (i, b) in code.bytes().enumerate() {
        if b == b'\n' {
            line_starts.push(i + 1);
        }
    }
    let position = |offset: usize| -> (usize, usize) {
        let mut line = 0;
        while line + 1 < line_starts.len() && line_starts[line + 1] <= offset {
            line += 1;
        }
        (line, offset - line_starts[line])
    };
    let mut stats = SchemaStats::default();
    let mut defined: Vec<String> = Vec::new();
    let mut references: Vec<TypeReference> = Vec::new();

    // Walk every definition keyword with its header block, as the TS regex
    // DEFINITION (model.ts:314) plus headerEnd scanning does.
    let keywords = ["type", "interface", "enum", "input", "union", "scalar"];
    let mut i = 0;
    while let Some((word, at)) = next_ident(&code, i) {
        i = at + word.len();
        if !keywords.contains(&word.as_str()) {
            continue;
        }
        // directive @Name: counted, no body read.
        let extend = code[..at].trim_end().ends_with("extend");
        let Some((name, _)) = next_ident(&code, i) else { continue };
        if !defined.contains(&name) && !extend {
            defined.push(name.clone());
            match word.as_str() {
                "input" => stats.inputs += 1,
                "enum" => stats.enums += 1,
                _ => stats.types += 1,
            }
        }
        // The header runs to the next definition keyword line or this block's
        // open brace.
        let after = at + word.len();
        let brace = code[after..].find('{').map(|b| after + b);
        // Scan forward for a line starting with a definition keyword.
        let mut header_end = code.len();
        let mut scan = after;
        if let Some(nl) = code[scan..].find('\n') {
            scan += nl;
        } else {
            scan = code.len();
        }
        loop {
            if scan >= code.len() {
                break;
            }
            let line_end = code[scan + 1..].find('\n').map(|i| scan + 1 + i).unwrap_or(code.len());

            let kw_hit = ["extend", "directive", "schema"].into_iter().chain(keywords).any(|kw| {
                let Some(rest) = code.get(scan + 1..) else { return false };
                rest.trim_start()
                    .strip_prefix(kw)
                    .is_some_and(|after_kw| after_kw.starts_with(char::is_whitespace) || after_kw.is_empty())
            });
            if kw_hit {
                header_end = scan + 1;
                break;
            }
            scan = line_end;
            if scan >= code.len() {
                break;
            }
        }
        let brace_hit = brace.filter(|b| *b < header_end);
        let header = code[after..header_end].to_string();
        // Union members / implements list.
        if word == "union" || header_after(&header, &name).contains("implements") {
            let list = if word == "union" {
                header.split_once('=').map(|(_, r)| r.to_string()).unwrap_or_default()
            } else {
                let idx = header.find("implements").unwrap_or(0);
                header[idx + "implements".len()..].to_string()
            };
            let base = after + header.len() - list.len();
            let mut j = 0;
            while let Some((r, at2)) = next_ident(&list, j) {
                j = at2 + r.len();
                let (line, col) = position(base + at2);
                references.push(TypeReference { name: r, owner: name.clone(), line, col });
            }
        }
        if matches!(word.as_str(), "enum" | "scalar" | "union") {
            continue;
        }
        let Some(open) = brace_hit else { continue };
        let Some(close_rel) = code[open..].find('}') else { continue };
        let body_start = open + 1;
        let body = &code[body_start..open + close_rel];
        let mut k = 0;
        while let Some(colon) = body[k..].find(':') {
            let at2 = k + colon;
            let after_colon = &body[at2 + 1..];
            let mut m = 0;
            while m < after_colon.len() && after_colon[m..].starts_with(|c: char| c.is_whitespace() || c == '[') {
                m += 1;
            }
            if let Some((type_name, name_at)) = next_ident(after_colon, m) {
                references.push(TypeReference {
                    name: type_name.clone(),
                    owner: name.clone(),
                    line: position(body_start + at2 + 1 + name_at).0,
                    col: position(body_start + at2 + 1 + name_at).1,
                });
            }
            k = at2 + 1;
        }
    }
    SchemaStatsDef { stats, defined, references }
}

fn header_after<'a>(header: &'a str, _name: &str) -> &'a str {
    header
}

/// analyzeSchema's return shape (model.ts:330 Pick<SchemaFile,...>).
pub struct SchemaStatsDef {
    pub stats: SchemaStats,
    pub defined: Vec<String>,
    pub references: Vec<TypeReference>,
}

/// Named types used but defined nowhere (model.ts:386 unresolvedTypes).
pub fn unresolved_types(project: &SchemaProject) -> Vec<(String, String, usize, usize, String, String)> {
    let mut known: HashSet<&str> = BUILTIN_TYPES.iter().copied().collect();
    for f in &project.files {
        for d in &f.defined {
            known.insert(d.as_str());
        }
    }
    let mut out = Vec::new();
    for f in &project.files {
        for r in &f.references {
            if !known.contains(r.name.as_str()) {
                out.push((
                    f.path.clone(),
                    r.name.clone(),
                    r.line,
                    r.col,
                    r.owner.clone(),
                    format!("The field type '{}' is not present when resolving type '{}'", r.name, r.owner),
                ));
            }
        }
    }
    out
}

/// `**`, `*`, `?` and `{a,b}` globs, matched against a `/`-separated
/// relative path (model.ts:279 globToRegExp).
pub fn glob_matches(pattern: &str, rel: &str) -> bool {
    fn inner(p: &[char], s: &[char]) -> bool {
        if p.is_empty() {
            return s.is_empty();
        }
        match p[0] {
            '*' if p.len() > 1 && p[1] == '*' => {
                if p.len() > 2 && p[2] == '/' {
                    let rest = &p[3..];
                    for i in 0..=s.len() {
                        if inner(rest, &s[i..]) {
                            return true;
                        }
                        if i < s.len() && s[i] == '/' {
                            continue;
                        }
                    }
                    // `**/` also matches zero directories.
                    return inner(&p[2..], s) || rest.is_empty() && s.is_empty();
                }
                for i in 0..=s.len() {
                    if inner(&p[1..], &s[i..]) {
                        return true;
                    }
                }
                false
            }
            '*' => {
                for i in 0..=s.len() {
                    if i > 0 && s[i - 1] == '/' {
                        break;
                    }
                    if inner(&p[1..], &s[i..]) {
                        return true;
                    }
                }
                false
            }
            '?' => !s.is_empty() && s[0] != '/' && inner(&p[1..], &s[1..]),
            '{' => {
                let Some(end) = p.iter().position(|c| *c == '}') else { return inner(&p[1..], s) };
                for alt in p[1..end].split(|c| *c == ',') {
                    let mut joined: Vec<char> = alt.to_vec();
                    joined.extend_from_slice(&p[end + 1..]);
                    if inner(&joined, s) {
                        return true;
                    }
                }
                false
            }
            c => !s.is_empty() && s[0] == c && inner(&p[1..], &s[1..]),
        }
    }
    let pattern = pattern.strip_prefix("./").unwrap_or(pattern);
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = rel.chars().collect();
    inner(&p, &s)
}

fn is_url(pointer: &str) -> bool {
    let lower = pointer.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// The schemas of a project (model.ts:424 discoverSchemas): one per config
/// file, its `schema` globs picking files under the config's folder; with
/// no config, every GraphQL file is the default schema.
pub fn discover_schemas(root: &str, configs: &[(String, GraphQLConfig)], files: &[SchemaFile]) -> Vec<SchemaProject> {
    if configs.is_empty() {
        let mut default = SchemaProject {
            key: "default".to_string(),
            config_path: None,
            root: root.to_string(),
            ..Default::default()
        };
        default.files = files.to_vec();
        default.files.sort_by(|a, b| a.path.cmp(&b.path));
        return vec![default];
    }
    let mut sorted: Vec<(String, GraphQLConfig)> = configs.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    sorted
        .into_iter()
        .map(|(path, config)| {
            let dir = match path.rfind('/') {
                Some(i) => path[..i].to_string(),
                None => "/".to_string(),
            };
            let local: Vec<String> = config.schema.iter().filter(|p| !is_url(p)).cloned().collect();
            let mut project = SchemaProject {
                key: path.clone(),
                config_path: Some(path),
                root: dir.clone(),
                pointers: local,
                remote: config.schema.iter().filter(|p| is_url(p)).cloned().collect(),
                endpoints: config.endpoints.clone(),
                dynamic: config.dynamic,
                variables: config.variables.clone(),
                files: Vec::new(),
            };
            project.files = files
                .iter()
                .filter(|f| {
                    relative_to(&dir, &f.path)
                        .map(|rel| project.pointers.iter().any(|g| glob_matches(g, &rel)))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            project.files.sort_by(|a, b| a.path.cmp(&b.path));
            project
        })
        .collect()
}

fn relative_to(root: &str, path: &str) -> Option<String> {
    if root == "/" {
        return Some(path.trim_start_matches('/').to_string());
    }
    let prefix = format!("{root}/");
    path.strip_prefix(&prefix).map(|p| p.to_string())
}

/// The last query's response (store.ts:42 QueryResult).
#[derive(Clone, Debug, Default)]
pub struct QueryResult {
    pub path: String,
    pub endpoint: Endpoint,
    pub status: Option<u16>,
    pub total_ms: Option<f64>,
    pub body: Option<String>,
    pub size: Option<f64>,
    pub error: Option<String>,
}

/// An `.http` request posting `query` to `endpoint` (model.ts:647
/// httpRequestText), for the HTTP client's http_execute to run.
pub fn http_request_text(endpoint: &Endpoint, query: &str, variables: Option<&str>) -> String {
    let mut headers: Vec<(String, String)> = vec![("Content-Type".to_string(), "application/json".to_string())];
    for (k, v) in &endpoint.headers {
        headers.retain(|(hk, _)| hk != k);
        headers.push((k.clone(), v.clone()));
    }
    let body = match variables {
        Some(v) => format!("{{\"query\":{},\"variables\":{}}}", json_string(query), v),
        None => format!("{{\"query\":{}}}", json_string(query)),
    };
    let mut out = format!("POST {}\n", endpoint.url);
    for (k, v) in headers {
        out.push_str(&format!("{k}: {v}\n"));
    }
    out.push('\n');
    out.push_str(&body);
    out.push('\n');
    out
}

/// A JSON string literal (jsonWithoutTemplates keeps `{`/`}` inside strings
/// escaped so the HTTP client's `{{name}}` templates leave them alone).
fn json_string(text: &str) -> String {
    let escaped: String = serde_json::to_string(text).unwrap_or_default();
    escaped.replace('{', "\\u007b").replace('}', "\\u007d")
}

/// Variables editor text parsed (model.ts:670 parseVariables): empty is no
/// variables, a JSON object passes, anything else is the error message.
pub fn parse_variables(text: &str) -> Result<Option<String>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: serde_json::Value = serde_json::from_str(trimmed).map_err(|e| e.to_string())?;
    if !value.is_object() {
        return Err("Variables must be a JSON object".to_string());
    }
    Ok(Some(trimmed.to_string()))
}

/// What Execute GraphQL sends (model.ts:588 queryContext, the schema-less
/// approximation): the selection, else the whole document. The TS also picks
/// the operation around the caret; the shell has no caret here yet, so the
/// whole document goes.
pub fn query_text(doc: &str, selection: Option<(usize, usize)>) -> String {
    match selection {
        Some((from, to)) if to > from => doc[from..to].trim().to_string(),
        _ => doc.trim().to_string(),
    }
}

/// What the pane tells the shell about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphQLPaneEvent {
    /// A row asked to open a file (a project's config, a schema file, an
    /// error's location).
    OpenFile(String),
}

impl EventEmitter<GraphQLPaneEvent> for GraphQLPane {}

/// The GraphQL tool window pane.
pub struct GraphQLPane {
    theme: IslandsTheme,
    host: Arc<Host>,
    tab: GraphQLTab,
    /// None until the first discovery of the open project (store.ts:57).
    projects: Option<Vec<SchemaProject>>,
    discovering: bool,
    /// Expanded tree row keys; None: the default expansion.
    expanded: Option<HashSet<String>>,
    result: Option<QueryResult>,
    running: Option<ide_core::RequestId>,
    focus_handle: FocusHandle,
    pending: Option<Task<()>>,
}

/// The window's two tabs (store.ts:40 GraphQLTab).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GraphQLTab {
    Schemas,
    Result,
}

impl GraphQLPane {
    pub fn new(host: Arc<Host>, cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            tab: GraphQLTab::Schemas,
            projects: None,
            discovering: false,
            expanded: None,
            result: None,
            running: None,
            focus_handle: cx.focus_handle(),
            pending: None,
        };
        pane.discover(cx);
        pane
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// The tab bar's selection (GraphQLView's Tabs).
    pub fn select_tab(&mut self, tab: GraphQLTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    /// The default expansion (GraphQLView.tsx:94): every schema with its
    /// errors and endpoints sections open.
    fn default_expanded(&self) -> HashSet<String> {
        let mut out = HashSet::new();
        if let Some(projects) = &self.projects {
            for p in projects {
                out.insert(p.key.clone());
                out.insert(format!("{}#errors", p.key));
                out.insert(format!("{}#endpoints", p.key));
            }
        }
        out
    }

    /// store.ts:202 discoverSchemasNow: the file index's fuzzy queries, the
    /// schema files read and analyzed, configs parsed, discovery applied.
    pub fn discover(&mut self, cx: &mut Context<Self>) {
        if self.discovering {
            return;
        }
        self.discovering = true;
        cx.notify();
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let queries = [".graphql", ".gql", "graphqlrc", "graphql.config"];
        self.pending = Some(cx.spawn(async move |this, cx| {
            let found = runtime
                .spawn(async move {
                    let mut paths: Vec<String> = Vec::new();
                    for q in queries {
                        if let Ok(hits) =
                            ide_host::ops::nav::find_files(&host, WindowRegistry::MAIN, q.to_string(), 10000).await
                        {
                            for m in hits {
                                let p = m.path.to_string_lossy().into_owned();
                                if !paths.contains(&p) {
                                    paths.push(p);
                                }
                            }
                        }
                    }
                    let mut schema_files: Vec<SchemaFile> = Vec::new();
                    let mut configs: Vec<(String, GraphQLConfig)> = Vec::new();
                    for (i, path) in paths.iter().enumerate() {
                        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
                        let readable = (is_schema_file(name) && i < 500) || is_config_file(name);
                        let text = if readable {
                            ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.into()).await.ok()
                        } else {
                            None
                        };
                        if is_schema_file(name) {
                            let analysis = analyze_schema(text.as_deref().unwrap_or(""));
                            schema_files.push(SchemaFile {
                                path: path.clone(),
                                stats: analysis.stats,
                                defined: analysis.defined,
                                references: analysis.references,
                            });
                        } else if is_config_file(name) {
                            configs.push((path.clone(), parse_config(name, text.as_deref().unwrap_or(""))));
                        }
                    }
                    (schema_files, configs)
                })
                .await;
            let _ = this.update(cx, |pane, cx| {
                pane.discovering = false;
                pane.pending = None;
                if let Ok((files, configs)) = found {
                    // The project root is the host's main window project.
                    let root = pane
                        .host
                        .project(WindowRegistry::MAIN)
                        .map(|p| p.root.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    pane.projects = Some(discover_schemas(&root, &configs, &files));
                }
                cx.notify();
            });
        }));
    }

    /// store.ts:355 runQuery (the slice without the variables editor and
    /// environment dialog, reported honestly): the whole document posts to
    /// the schema's first endpoint, the result lands in the Query Result
    /// tab.
    pub fn run_query(&mut self, path: &str, query: &str, cx: &mut Context<Self>) {
        if query.is_empty() || self.running.is_some() {
            return;
        }
        let Some(projects) = self.projects.clone() else { return };
        let schema = schema_of(&projects, path);
        let Some(schema) = schema else { return };
        let endpoint = schema.endpoints.first().cloned();
        let Some(endpoint) = endpoint else {
            let tx = i18n::text_catalogs(cx);
            notifications::notify(
                notifications::NotificationLevel::Info,
                &tx.tx("No GraphQL endpoint", &[]),
                Some(tx.tx("Declare one under extensions.endpoints in graphql.config.yml.", &[]).to_string()),
            );
            cx.notify();
            return;
        };
        let request = ipc::next_request_id();
        self.running = Some(request);
        let text = http_request_text(&endpoint, query, None);
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let path = path.to_string();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let exchange = runtime
                .spawn(async move {
                    ide_host::ops::http::http_execute(&host, WindowRegistry::MAIN, request, None, text, 0, None).await
                })
                .await;
            let _ = this.update(cx, |pane, cx| {
                pane.running = None;
                match exchange {
                    Ok(Ok(ex)) => {
                        pane.result = Some(QueryResult {
                            path: path.clone(),
                            endpoint,
                            status: ex.response.as_ref().map(|r| r.status),
                            total_ms: ex.response.as_ref().map(|r| r.total_ms).or(ex.entry.total_ms),
                            body: ex.response.as_ref().and_then(|r| r.body.clone()),
                            size: ex.response.as_ref().map(|r| r.size),
                            error: ex.entry.error.clone(),
                        });
                    }
                    Ok(Err(e)) => {
                        pane.result = Some(QueryResult {
                            path: path.clone(),
                            endpoint,
                            error: Some(e.message.clone()),
                            ..Default::default()
                        });
                    }
                    Err(_) => {}
                }
                pane.tab = GraphQLTab::Result;
                cx.notify();
            });
        })
        .detach();
    }

    /// A row's click (GraphQLView's onActivate): config, schema file or an
    /// error's location open in the editor.
    fn activate_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(projects) = self.projects.clone() else { return };
        // A project row opens its config; file rows their file; error rows
        // their location. Keys carry the row kind from the render pass.
        for p in &projects {
            if p.key == key {
                if let Some(config) = &p.config_path {
                    cx.emit(GraphQLPaneEvent::OpenFile(config.clone()));
                }
                return;
            }
        }
        // `key` after '#': a section or leaf row. File rows carry the path.
        if let Some(path) = key.strip_prefix("file:") {
            cx.emit(GraphQLPaneEvent::OpenFile(path.to_string()));
        }
    }

    /// Whether a tree row is expanded.
    fn is_expanded(&self, key: &str) -> bool {
        let default = self.default_expanded();
        let expanded = self.expanded.as_ref().unwrap_or(&default);
        expanded.contains(key)
    }

    /// Toggle a row's expansion (Tree's onExpandedChange).
    fn toggle_expanded(&mut self, key: &str, cx: &mut Context<Self>) {
        let mut set = self.expanded.clone().unwrap_or_else(|| self.default_expanded());
        if !set.remove(key) {
            set.insert(key.to_string());
        }
        self.expanded = Some(set);
        cx.notify();
    }
}

/// The schema `path` belongs to (store.ts:273 schemaOf): one listing it,
/// else the closest config folder above it.
pub fn schema_of(projects: &[SchemaProject], path: &str) -> Option<SchemaProject> {
    if let Some(p) = projects.iter().find(|p| p.files.iter().any(|f| f.path == path)) {
        return Some(p.clone());
    }
    let dir = match path.rfind('/') {
        Some(i) => path[..i].to_string(),
        None => String::new(),
    };
    let mut best: Option<&SchemaProject> = None;
    for p in projects {
        let under = dir == p.root || dir.starts_with(&format!("{}/", p.root));
        if under && best.map(|b| p.root.len() > b.root.len()).unwrap_or(true) {
            best = Some(p);
        }
    }
    best.cloned()
}

const GLOBE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>"#;
const FILE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>"#;
const FOLDER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;
const ERROR_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/></svg>"#;
const CHECK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;

impl Render for GraphQLPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let weak = cx.weak_entity();
        let weak_tab = weak.clone();

        // GraphQLTabs: the two compact tabs (GraphQLView.tsx:30).
        let tabs = div()
            .id("graphql-tabs")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .h(px(ROW_HEIGHT))
            .border_b_1()
            .border_color(theme.hairline())
            .child({
                let active = self.tab == GraphQLTab::Schemas;
                div()
                    .id("graphql-tab-schemas")
                    .flex()
                    .items_center()
                    .h(px(ROW_HEIGHT))
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(active, |s| s.bg(theme.palette.bg_tree_hover))
                    .text_color(if active { theme.ink() } else { theme.ink_muted() })
                    .on_click(move |_: &ClickEvent, _, cx| {
                        let _ = weak_tab.update(cx, |pane, cx| pane.select_tab(GraphQLTab::Schemas, cx));
                    })
                    .child(Label::new(tx.tx("Schemas and Project Structure", &[])).text_size(px(typography.fs_small)))
            })
            .child({
                let active = self.tab == GraphQLTab::Result;
                let weak2 = weak.clone();
                div()
                    .id("graphql-tab-result")
                    .flex()
                    .items_center()
                    .h(px(ROW_HEIGHT))
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(active, |s| s.bg(theme.palette.bg_tree_hover))
                    .text_color(if active { theme.ink() } else { theme.ink_muted() })
                    .on_click(move |_: &ClickEvent, _, cx| {
                        let _ = weak2.update(cx, |pane, cx| pane.select_tab(GraphQLTab::Result, cx));
                    })
                    .child(Label::new(tx.tx("Query Result", &[])).text_size(px(typography.fs_small)))
            });

        let body: gpui_kit::gpui::AnyElement = match self.tab {
            GraphQLTab::Result => self.render_result(&theme, &typography, tx),
            GraphQLTab::Schemas => self.render_schemas(&theme, &typography, tx, &weak),
        };

        let focus = self.focus_handle.clone();
        div().id("graphql-view").track_focus(&focus).flex_1().flex_col().min_h_0().child(tabs).child(body)
    }
}

impl GraphQLPane {
    /// SchemasView (GraphQLView.tsx:77): the discovery tree.
    fn render_schemas(
        &mut self,
        theme: &IslandsTheme,
        typography: &crate::theme::Typography,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
        weak: &gpui_kit::WeakEntity<Self>,
    ) -> gpui_kit::gpui::AnyElement {
        let spacing = IslandsTheme::SPACING;
        let Some(projects) = self.projects.clone() else {
            // The Discovering status row (GraphQLView.tsx:273).
            return div()
                .id("graphql-discovering")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Label::new(tx.tx("Discovering GraphQL schemas", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element();
        };
        let mut rows: Vec<gpui_kit::gpui::AnyElement> = Vec::new();
        let is_expanded = |pane: &GraphQLPane, key: &str| pane.is_expanded(key);
        for project in &projects {
            let key = project.key.clone();
            let label = match &project.config_path {
                Some(_) => basename(&project.root),
                None => tx.tx("Default project-wide schema", &[]).to_string(),
            };
            let detail = project.root.clone();
            let click_key = key.clone();
            let weak2 = weak.clone();
            rows.push(
                div()
                    .id(gpui_kit::gpui::SharedString::from(format!("graphql-project-{}", key)))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .h(px(ROW_HEIGHT))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(move |_: &ClickEvent, _, cx| {
                        let _ = weak2.update(cx, |pane, cx| pane.activate_key(&click_key, cx));
                    })
                    .child(Self::row_icon(FILE_SVG, theme))
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(detail)
                            .flex_1()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .into_any_element(),
            );
            if !is_expanded(self, &key) {
                continue;
            }
            // Summary section.
            let skey = format!("{key}#summary");
            let weak3 = weak.clone();
            let toggle_key = skey.clone();
            rows.push(Self::section_row(
                "summary",
                &skey,
                tx.tx("Schema discovery summary", &[]).to_string().as_str(),
                &summary_detail(project, tx),
                FOLDER_SVG,
                theme,
                typography,
                is_expanded(self, &skey),
                Box::new({
                    let weak = weak.clone();
                    move |cx| {
                        let _ = weak.update(cx, |pane, cx| pane.toggle_expanded(&toggle_key, cx));
                    }
                }),
            ));
            let _ = weak3;
            if is_expanded(self, &skey) {
                for file in &project.files {
                    let fkey = format!("file:{}", file.path);
                    let weak4 = weak.clone();
                    let click_key = fkey.clone();
                    rows.push(
                        div()
                            .id(gpui_kit::gpui::SharedString::from(format!("graphql-file-{}", file.path)))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.two + spacing.two))
                            .h(px(ROW_HEIGHT))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(move |_: &ClickEvent, _, cx| {
                                let _ = weak4.update(cx, |pane, cx| pane.activate_key(&click_key, cx));
                            })
                            .child(Self::row_icon(FILE_SVG, theme))
                            .child(
                                Label::new(basename(&file.path))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            )
                            .into_any_element(),
                    );
                }
                for url in &project.remote {
                    rows.push(
                        div()
                            .id(gpui_kit::gpui::SharedString::from(format!("graphql-remote-{}", url)))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.two + spacing.two))
                            .h(px(ROW_HEIGHT))
                            .child(Self::row_icon(GLOBE_SVG, theme))
                            .child(
                                Label::new(url.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            )
                            .into_any_element(),
                    );
                }
            }
            // Errors section.
            let ekey = format!("{key}#errors");
            let errors = unresolved_types(project);
            let count_label = if errors.is_empty() { String::new() } else { errors.len().to_string() };
            rows.push(Self::section_row(
                "errors",
                &ekey,
                tx.tx("Schema errors", &[]).to_string().as_str(),
                &count_label,
                FOLDER_SVG,
                theme,
                typography,
                is_expanded(self, &ekey),
                Box::new({
                    let weak = weak.clone();
                    let ekey = ekey.clone();
                    move |cx| {
                        let _ = weak.update(cx, |pane, cx| pane.toggle_expanded(&ekey, cx));
                    }
                }),
            ));
            if is_expanded(self, &ekey) {
                if errors.is_empty() {
                    rows.push(
                        div()
                            .id("graphql-no-errors")
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.two + spacing.two))
                            .h(px(ROW_HEIGHT))
                            .child(Self::row_icon(CHECK_SVG, theme))
                            .child(
                                Label::new(tx.tx("No errors found", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                            .into_any_element(),
                    );
                } else {
                    for (path, name, _line, _col, _owner, message) in &errors {
                        let _ = name;
                        rows.push(
                            div()
                                .id(gpui_kit::gpui::SharedString::from(format!(
                                    "graphql-error-{}-{}",
                                    basename(path),
                                    message
                                )))
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .px(px(spacing.two + spacing.two))
                                .h(px(ROW_HEIGHT))
                                .child(Self::row_icon(ERROR_SVG, theme))
                                .child(
                                    Label::new(message.clone())
                                        .flex_1()
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                )
                                .child(
                                    Label::new(basename(path))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                )
                                .into_any_element(),
                        );
                    }
                }
            }
            // Endpoints section.
            let nkey = format!("{key}#endpoints");
            let nkey2 = nkey.clone();
            rows.push(Self::section_row(
                "endpoints",
                &nkey,
                tx.tx("Endpoints", &[]).to_string().as_str(),
                "",
                FOLDER_SVG,
                theme,
                typography,
                is_expanded(self, &nkey),
                Box::new({
                    let weak = weak.clone();
                    move |cx| {
                        let _ = weak.update(cx, |pane, cx| pane.toggle_expanded(&nkey2, cx));
                    }
                }),
            ));
            if is_expanded(self, &nkey) {
                if project.endpoints.is_empty() {
                    rows.push(
                        div()
                            .id("graphql-no-endpoints")
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.two + spacing.two))
                            .h(px(ROW_HEIGHT))
                            .child(
                                Label::new(if project.config_path.is_some() {
                                    tx.tx("No endpoints available in this schema", &[]).to_string()
                                } else {
                                    tx.tx("No endpoints available in the default schema", &[]).to_string()
                                })
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                            )
                            .into_any_element(),
                    );
                } else {
                    for endpoint in &project.endpoints {
                        rows.push(
                            div()
                                .id(gpui_kit::gpui::SharedString::from(format!("graphql-endpoint-{}", endpoint.name)))
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .px(px(spacing.two + spacing.two))
                                .h(px(ROW_HEIGHT))
                                .child(
                                    Label::new(endpoint.name.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                )
                                .child(
                                    Label::new(endpoint.url.clone())
                                        .flex_1()
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                )
                                .into_any_element(),
                        );
                    }
                }
            }
        }
        div().id("graphql-schemas").flex_1().flex_col().overflow_y_scroll().children(rows).into_any_element()
    }

    /// QueryResultView (GraphQLView.tsx:304): the header line and the body.
    fn render_result(
        &mut self,
        theme: &IslandsTheme,
        typography: &crate::theme::Typography,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
    ) -> gpui_kit::gpui::AnyElement {
        let spacing = IslandsTheme::SPACING;
        let Some(result) = self.result.clone() else {
            return div()
                .id("graphql-result-empty")
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(spacing.one))
                .child(
                    Label::new(tx.tx("No query results", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(tx.tx("Run a query with Execute GraphQL in the toolbar of a GraphQL file.", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element();
        };
        let errors = response_error_count(result.body.as_deref());
        let failed = result.error.is_some() || errors > 0 || result.status.is_some_and(|s| s >= 400);
        let ms = result.total_ms.map(|m| format!("{}", m.round() as u64)).unwrap_or_else(|| "?".to_string());
        let size = format_size(result.size.unwrap_or_else(|| result.body.as_ref().map_or(0.0, |b| b.len() as f64)));
        let header = if let Some(error) = &result.error {
            tx.tx("{name}: {error}", &[("name", &basename(&result.path)), ("error", error)]).to_string()
        } else {
            let base = tx.tx(
                "{file}: {ms} ms execution time, {size} response",
                &[("file", &basename(&result.path)), ("ms", &ms), ("size", &size)],
            );
            let extra = if errors == 1 {
                tx.tx(", 1 error", &[]).to_string()
            } else if errors > 1 {
                tx.tx(", {count} errors", &[("count", &errors.to_string())]).to_string()
            } else {
                String::new()
            };
            format!("{base}{extra}")
        };
        let body = result.error.clone().unwrap_or_else(|| format_body(result.body.as_deref()));
        let lines: Vec<&str> = body.lines().collect();
        div()
            .id("graphql-result")
            .flex_1()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .id("graphql-result-header")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .h(px(ROW_HEIGHT))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(Self::row_icon(if failed { ERROR_SVG } else { CHECK_SVG }, theme))
                    .child(
                        Label::new(header)
                            .flex_1()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    ),
            )
            .child(div().id("graphql-result-body").flex_1().flex_col().min_h_0().overflow_y_scroll().children(
                lines.iter().map(|line| {
                    div().flex().flex_none().child(
                        Label::new(line.to_string())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.palette.fg_strong),
                    )
                }),
            ))
            .into_any_element()
    }

    fn row_icon(glyph: &'static [u8], theme: &IslandsTheme) -> gpui_kit::component::Icon {
        gpui_kit::component::Icon::default().data(glyph).size(px(ICON_SIZE)).text_color(theme.ink_muted())
    }

    /// A section row (summary / errors / endpoints), expansion on click.
    #[allow(clippy::too_many_arguments)]
    fn section_row(
        id: &'static str,
        _key: &str,
        label: &str,
        detail: &str,
        glyph: &'static [u8],
        theme: &IslandsTheme,
        typography: &crate::theme::Typography,
        _expanded: bool,
        toggle: Box<dyn Fn(&mut App) + 'static>,
    ) -> gpui_kit::gpui::AnyElement {
        let spacing = IslandsTheme::SPACING;
        let theme = theme.clone();
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two + spacing.one))
            .h(px(ROW_HEIGHT))
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(move |_: &ClickEvent, _window, cx| {
                toggle(cx);
            })
            .child(Self::row_icon(glyph, &theme))
            .child(
                Label::new(label.to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(detail.to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }
}

/// summary_detail (GraphQLView.tsx:112): dynamic configs say their code is
/// not evaluated, empty schemas say so, the rest reports the counts.
fn summary_detail(project: &SchemaProject, tx: &ide_gpui::platform::i18n::TextCatalogs) -> String {
    if project.dynamic {
        return tx.tx("the configuration is code and is not evaluated", &[]).to_string();
    }
    if project.files.is_empty() && project.remote.is_empty() {
        return tx.tx("schema is empty", &[]).to_string();
    }
    let mut total = SchemaStats::default();
    for f in &project.files {
        total.types += f.stats.types;
        total.inputs += f.stats.inputs;
        total.enums += f.stats.enums;
        total.directives += f.stats.directives;
    }
    tx.tx(
        "{types} types, {inputs} inputs, {enums} enums, {directives} directives",
        &[
            ("types", &total.types.to_string()),
            ("inputs", &total.inputs.to_string()),
            ("enums", &total.enums.to_string()),
            ("directives", &total.directives.to_string()),
        ],
    )
    .to_string()
}

fn basename(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_and_config_file_names() {
        assert!(is_schema_file("schema.graphql"));
        assert!(is_schema_file("a.GQL"));
        assert!(!is_schema_file("graph.txt"));
        assert!(is_config_file(".graphqlrc"));
        assert!(is_config_file("graphql.config.yml"));
        assert!(!is_config_file("graphql.configx"));
    }

    #[test]
    fn env_variables_and_expansion() {
        let text = "url: ${API}/gql\nkey: ${TOKEN:def}";
        let vars: Vec<String> = env_variables(text).into_iter().map(|(n, _)| n).collect();
        assert_eq!(vars, ["API", "TOKEN"]);
        let mut values = std::collections::HashMap::new();
        values.insert("API".to_string(), "http://x".to_string());
        assert_eq!(expand_variables(text, &values), "url: http://x/gql\nkey: def");
    }

    #[test]
    fn parse_config_yaml_endpoints() {
        let text = "schema: schema.graphql\nextensions:\n  endpoints:\n    default:\n      url: http://localhost:4000\n      headers:\n        Authorization: Bearer x\n";
        let config = parse_config("graphql.config.yml", text);
        assert_eq!(config.schema, ["schema.graphql"]);
        assert_eq!(config.endpoints.len(), 1);
        assert_eq!(config.endpoints[0].name, "default");
        assert_eq!(config.endpoints[0].url, "http://localhost:4000");
        assert_eq!(config.endpoints[0].headers, [("Authorization".to_string(), "Bearer x".to_string())]);
    }

    #[test]
    fn parse_config_flow_list_schema() {
        let text = "schema: [a.graphql, \"modules/*.graphql\"]\n";
        let config = parse_config("graphql.config.yaml", text);
        assert_eq!(config.schema, ["a.graphql", "modules/*.graphql"]);
    }

    #[test]
    fn parse_config_json() {
        let text =
            r#"{"schema": "schema.graphql", "extensions": {"endpoints": {"dev": "http://localhost:3000/graphql"}}}"#;
        let config = parse_config("graphql.config.json", text);
        assert_eq!(config.schema, ["schema.graphql"]);
        assert_eq!(config.endpoints[0].url, "http://localhost:3000/graphql");
        assert!(!config.dynamic);
    }

    #[test]
    fn parse_config_dynamic_js() {
        let config = parse_config("graphql.config.ts", "export default {}");
        assert!(config.dynamic);
        assert!(config.endpoints.is_empty());
    }

    #[test]
    fn discover_groups_config_files() {
        let files = vec![
            SchemaFile { path: "/p/schema.graphql".into(), ..Default::default() },
            SchemaFile { path: "/p/modules/user.graphql".into(), ..Default::default() },
        ];
        let config = GraphQLConfig {
            schema: vec!["schema.graphql".into(), "modules/*.graphql".into()],
            endpoints: vec![],
            dynamic: false,
            variables: vec![],
        };
        let projects = discover_schemas("/p", &[("/p/graphql.config.yml".into(), config)], &files);
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].files.len(), 2);
        assert_eq!(projects[0].root, "/p");
    }

    #[test]
    fn discover_default_without_config() {
        let files = vec![SchemaFile { path: "/p/a.graphql".into(), ..Default::default() }];
        let projects = discover_schemas("/p", &[], &files);
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].key, "default");
        assert!(projects[0].config_path.is_none());
        assert_eq!(projects[0].files.len(), 1);
    }

    #[test]
    fn glob_matching() {
        assert!(glob_matches("*.graphql", "a.graphql"));
        assert!(!glob_matches("*.graphql", "d/a.graphql"));
        assert!(glob_matches("**/*.graphql", "d/e/a.graphql"));
        assert!(glob_matches("**/*.graphql", "a.graphql"));
        assert!(glob_matches("{a,b}.graphql", "b.graphql"));
        assert!(!glob_matches("{a,b}.graphql", "c.graphql"));
        assert!(glob_matches("modules/*.graphql", "modules/user.graphql"));
    }

    #[test]
    fn analyze_counts_and_unresolved() {
        let text = "type Query { user(id: ID!): User }\nenum Color { RED }\n";
        let analysis = analyze_schema(text);
        assert_eq!(analysis.stats.types, 1);
        assert_eq!(analysis.stats.enums, 1);
        assert!(analysis.defined.contains(&"Query".to_string()));
        assert!(analysis.references.iter().any(|r| r.name == "User"));
        let project = SchemaProject {
            key: "default".into(),
            root: "/p".into(),
            files: vec![SchemaFile {
                path: "/p/schema.graphql".into(),
                stats: analysis.stats,
                defined: analysis.defined,
                references: analysis.references,
            }],
            ..Default::default()
        };
        let errors = unresolved_types(&project);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].1, "User");
    }

    #[test]
    fn http_request_text_shape() {
        let endpoint = Endpoint {
            name: "default".into(),
            url: "http://localhost:4000".into(),
            headers: vec![("Authorization".into(), "Bearer x".into())],
        };
        let text = http_request_text(&endpoint, "{ a { b } }", None);
        assert!(text.starts_with("POST http://localhost:4000\n"));
        assert!(text.contains("Content-Type: application/json\n"));
        assert!(text.contains("Authorization: Bearer x\n"));
        // Braces inside the query stay escaped so the HTTP client's
        // {{name}} templates leave them alone.
        assert!(text.contains("\\u007b"));
    }

    #[test]
    fn variables_parse() {
        assert_eq!(parse_variables(""), Ok(None));
        assert!(parse_variables("{").is_err());
        assert!(parse_variables("[1]").is_err());
        assert_eq!(parse_variables("{\"a\": 1}"), Ok(Some("{\"a\": 1}".to_string())));
    }

    #[test]
    fn sizes_and_error_counts() {
        assert_eq!(format_size(286.0), "286 bytes");
        assert_eq!(format_size(1740.0), "1.7 kb");
        assert_eq!(response_error_count(Some(r#"{"errors":[{"m":1}]}"#)), 1);
        assert_eq!(response_error_count(Some("not json")), 0);
        assert_eq!(response_error_count(None), 0);
    }

    #[test]
    fn schema_of_picks_listing_then_closest() {
        let projects = vec![
            SchemaProject { key: "default".into(), root: "/p".into(), ..Default::default() },
            SchemaProject {
                key: "/p/services/graphql.config.yml".into(),
                config_path: Some("/p/services/graphql.config.yml".into()),
                root: "/p/services".into(),
                ..Default::default()
            },
        ];
        assert_eq!(schema_of(&projects, "/p/services/x.graphql").map(|p| p.root), Some("/p/services".into()));
        assert_eq!(schema_of(&projects, "/p/a.graphql").map(|p| p.root), Some("/p".into()));
    }
}
