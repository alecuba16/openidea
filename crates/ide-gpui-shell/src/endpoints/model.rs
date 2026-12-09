//! The endpoints model: framework-neutral rows over the project's HTTP
//! routes, the EndpointsView model.ts slice plus the parsers the reference
//! keeps in the TS http-client feature (spring/endpoints.ts,
//! python/routes.ts, php/routes.ts). Pure text scans, no language servers.

use std::collections::HashMap;
use std::path::Path;

/// One route as the shared endpoint model reports it (contributions.ts
/// EndpointEntry); path/line/col are the declaration site, IPC convention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndpointEntry {
    /// `GET`, `POST`, …; `*` means any method.
    pub method: String,
    /// Provider's framework name (`Spring`, `Flask`, …).
    pub framework: String,
    /// What handles it, short (`PhotosController.show`).
    pub handler: Option<String>,
    /// Path with `{var}` kept as the framework writes it.
    pub url: String,
    /// Controller / class, the row's right column.
    pub controller: String,
    pub path: String,
    /// 0-based line / UTF-16 column of the declaration.
    pub line: u32,
    pub col: u32,
    /// Module (workspace member) the endpoint belongs to; project name
    /// when no member folder holds it.
    pub module: String,
}

/// The model's lifecycle, EndpointsState (store.ts): NotLoaded at boot,
/// Loading while the providers answer, Loaded with the rows (empty is not
/// an error), Failed with the provider error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndpointState {
    NotLoaded,
    Loading,
    Loaded(Vec<EndpointEntry>),
    Failed(String),
}

/// The three filter menus' kinds, FilterBar's labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Module,
    Type,
    Framework,
}

impl FilterKind {
    /// The filter's fixed catalog key (Module / Type / Framework).
    pub fn label_key(self) -> &'static str {
        match self {
            FilterKind::Module => "Module",
            FilterKind::Type => "Type",
            FilterKind::Framework => "Framework",
        }
    }
}

/// The row the window renders, model.ts EndpointRow over one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndpointRow {
    /// Stable within one refresh, model.ts's id shape.
    pub id: String,
    pub method: String,
    pub path: String,
    /// Handler or controller, the row's secondary column.
    pub target: String,
    /// Controller class or framework, the row's right column.
    pub target_class: String,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub module: String,
    pub framework: String,
    /// Endpoint type; the current model is HTTP-only, model.ts's "HTTP".
    pub kind: String,
}

/// model.ts endpointRow: entry -> row, id stable within one refresh.
pub fn endpoint_row(e: &EndpointEntry, index: usize) -> EndpointRow {
    EndpointRow {
        id: format!("{}:{}:{}:{}:{}:{}", e.path, e.line, e.col, e.method, e.url, index),
        method: e.method.clone(),
        path: e.url.clone(),
        target: e.handler.clone().unwrap_or_else(|| e.controller.clone()),
        target_class: if e.controller.is_empty() { e.framework.clone() } else { e.controller.clone() },
        file: e.path.clone(),
        line: e.line,
        col: e.col,
        module: e.module.clone(),
        framework: e.framework.clone(),
        kind: "HTTP".to_string(),
    }
}

/// model.ts endpointRow over every entry.
pub fn endpoint_rows(entries: &[EndpointEntry]) -> Vec<EndpointRow> {
    entries.iter().enumerate().map(|(index, e)| endpoint_row(e, index)).collect()
}

/// model.ts filterEndpoints: every whitespace-separated word of `query`
/// case-insensitively against method, path, target and target class.
pub fn filter_endpoints(rows: &[EndpointRow], query: &str) -> Vec<EndpointRow> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return rows.to_vec();
    }
    rows.iter()
        .filter(|row| {
            let text = format!("{} {} {} {}", row.method, row.path, row.target, row.target_class).to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .cloned()
        .collect()
}

/// EndpointsView's useVisibleEndpoints: the filter menus drop the hidden
/// values, then the query narrows what is left.
pub fn visible_endpoints(
    rows: &[EndpointRow],
    query: &str,
    hidden_modules: &dyn Fn(&str) -> bool,
    hidden_types: &dyn Fn(&str) -> bool,
    hidden_frameworks: &dyn Fn(&str) -> bool,
) -> Vec<EndpointRow> {
    let kept: Vec<EndpointRow> = rows
        .iter()
        .filter(|row| !hidden_modules(&row.module) && !hidden_types(&row.kind) && !hidden_frameworks(&row.framework))
        .cloned()
        .collect();
    filter_endpoints(&kept, query)
}

/// model.ts distinct: values in first-use order.
pub fn distinct(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        if !out.contains(v) {
            out.push(v.clone());
        }
    }
    out
}

/// FilterBar's modules list: the project name first, then the rows' modules.
pub fn all_modules(rows: &[EndpointRow], project: &str) -> Vec<String> {
    let mut values = vec![project.to_string()];
    values.extend(rows.iter().map(|r| r.module.clone()));
    distinct(&values).into_iter().filter(|v| !v.is_empty()).collect()
}

/// The distinct values of one filter kind, the menu's entries.
pub fn filter_values(rows: &[EndpointRow], kind: FilterKind) -> Vec<String> {
    let values: Vec<String> = rows
        .iter()
        .map(|row| match kind {
            FilterKind::Module => row.module.clone(),
            FilterKind::Type => row.kind.clone(),
            FilterKind::Framework => row.framework.clone(),
        })
        .collect();
    distinct(&values)
}

/// model.ts groupBy: rows per module, in first-use order.
pub fn group_by_module(rows: &[EndpointRow]) -> Vec<(String, Vec<EndpointRow>)> {
    let mut groups: Vec<(String, Vec<EndpointRow>)> = Vec::new();
    for row in rows {
        match groups.iter_mut().find(|(key, _)| *key == row.module) {
            Some((_, list)) => list.push(row.clone()),
            None => groups.push((row.module.clone(), vec![row.clone()])),
        }
    }
    groups
}

/// model.ts relativeTo: `path` without the `root/` prefix when inside it.
pub fn relative_to(root: &str, path: &str) -> String {
    let trimmed = root.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return path.to_string();
    }
    let norm = format!("{}/", trimmed.replace('\\', "/"));
    if path.replace('\\', "/").starts_with(&norm) {
        let bytes = trimmed.len() + 1;
        path.get(bytes..).map(|rest| rest.replace('\\', "/")).unwrap_or_else(|| path.to_string())
    } else {
        path.to_string()
    }
}

/// endpoints.ts renderEndpoint: the HTTP Client request block, `{var}` as
/// `{{var}}`, `*` method read as GET, the dev host per framework.
pub fn render_endpoint(e: &EndpointEntry, host: &str) -> String {
    let title = e.handler.clone().unwrap_or_else(|| format!("{} {}", e.method, e.url));
    let method = if e.method == "*" { "GET" } else { e.method.as_str() };
    format!("### {title}\n{method} {host}{}\n", endpoint_url(&e.url))
}

/// endpoints.ts endpointUrl: `{var}` -> `{{var}}`, `{{…}}` left alone.
pub fn endpoint_url(path: &str) -> String {
    let chars: Vec<char> = path.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' && chars.get(i + 1) == Some(&'{') {
            out.push_str("{{");
            i += 2;
            continue;
        }
        if chars[i] == '{' && chars.get(i + 1).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_alphanumeric() || matches!(chars[j], '.' | '-' | '_')) {
                j += 1;
            }
            if chars.get(j) == Some(&'}') {
                out.push_str("{{");
                out.extend(&chars[i + 1..j]);
                out.push_str("}}");
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The development servers' default addresses (endpoints.ts DEFAULT_HOSTS);
/// a Spring mapping keeps `http://localhost:8080`, the renderEndpoint default.
pub fn default_host(framework: &str) -> &'static str {
    match framework {
        "Flask" => "http://127.0.0.1:5000",
        "FastAPI" => "http://127.0.0.1:8000",
        "Laravel" => "http://127.0.0.1:8000",
        "Symfony" => "http://127.0.0.1:8000",
        _ => "http://localhost:8080",
    }
}

/// The module (workspace member) that holds `path`, `projectFolder`'s name
/// half: the nearest ancestor directory with a build file, else the project.
pub fn module_of(root: &Path, path: &Path, project_name: &str) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let mut current = rel.parent();
    while let Some(dir) = current {
        for build in ["pom.xml", "build.gradle", "build.gradle.kts", "package.json", "pyproject.toml", "setup.py"] {
            if root.join(dir).join(build).exists() {
                return dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            }
        }
        current = dir.parent();
    }
    project_name.to_string()
}

// ---------------------------------------------------------------- the scans

/// Reads the route-source texts the backend hands out (ops/routes.rs) into
/// entries: Spring first (Java/Kotlin), then Flask / FastAPI, then Laravel /
/// Symfony, then ASP.NET Core. Each source's module comes from its path.
/// Plain data over texts, unit-testable without a host.
pub fn scan_endpoints(
    root: &Path,
    project_name: &str,
    spring: &[(String, String)],
    python: &[(String, String)],
    php: &[(String, String)],
    aspnet: &[(String, String)],
) -> Vec<EndpointEntry> {
    let mut out = Vec::new();
    for (path, text) in spring {
        let module = module_of(root, Path::new(path), project_name);
        for route in spring_routes(text) {
            out.push(endpoint_entry(path, &module, route));
        }
    }
    for (path, text) in python {
        let module = module_of(root, Path::new(path), project_name);
        for route in python_routes(path, text) {
            out.push(endpoint_entry(path, &module, route));
        }
    }
    for (path, text) in php {
        let module = module_of(root, Path::new(path), project_name);
        for route in php_routes(path, text) {
            out.push(endpoint_entry(path, &module, route));
        }
    }
    // ASP.NET Core routes cross files (a controller's template, a group's
    // prefix, conventional patterns), so the whole project parses at once.
    let files: Vec<super::aspnet::AspnetFile> = aspnet
        .iter()
        .enumerate()
        .map(|(i, (path, text))| {
            let rel =
                Path::new(path).strip_prefix(root).map(|r| r.display().to_string()).unwrap_or_else(|_| path.clone());
            super::aspnet::parse_aspnet(i, path, &rel, text)
        })
        .collect();
    for route in super::aspnet::aspnet_routes(&files) {
        let module = module_of(root, Path::new(&route.path), project_name);
        out.push(EndpointEntry {
            method: route.method,
            framework: "ASP.NET Core".to_string(),
            handler: Some(route.handler),
            url: route.url,
            controller: route.controller,
            path: route.path,
            line: route.line,
            col: route.col,
            module: module.to_string(),
        });
    }
    out.sort_by(|a, b| (&a.url, &a.method, &a.controller).cmp(&(&b.url, &b.method, &b.controller)));
    out
}

fn endpoint_entry(path: &str, module: &str, route: Route) -> EndpointEntry {
    EndpointEntry {
        method: route.method,
        framework: route.framework,
        handler: route.handler,
        url: route.url,
        controller: route.controller,
        path: path.to_string(),
        line: route.line,
        col: route.col,
        module: module.to_string(),
    }
}

/// One parsed route, framework-neutral (spring endpoints.ts Endpoint,
/// python routes.ts PythonRoute, php routes.ts PhpRoute narrowed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub method: String,
    pub framework: String,
    pub handler: Option<String>,
    pub url: String,
    pub controller: String,
    pub line: u32,
    pub col: u32,
}

/// The 0-based line and UTF-16 column of the byte offset `at` in `text`.
fn line_col(text: &str, at: usize) -> (u32, u32) {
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

/// The index of the `)` closing the `(` at `open`, strings skipped; the end
/// of the text when unclosed.
fn paren_close(text: &str, open: usize) -> usize {
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => i = skip_string(text, i),
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return i - 1;
                }
            }
            _ => i += 1,
        }
    }
    bytes.len()
}

fn skip_string(text: &str, at: usize) -> usize {
    let bytes = text.as_bytes();
    let quote = bytes[at];
    let mut i = at + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

// ---------------------------------------------------------------- spring

/// spring/endpoints.ts joinPaths: `/`-joined, doubled slashes collapsed, a
/// single trailing one removed.
fn join_paths(base: &str, path: &str) -> String {
    let joined = format!("/{base}/{path}");
    let mut out = String::new();
    let mut prev_slash = false;
    for ch in joined.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push('/');
            }
            prev_slash = true;
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    if out.len() > 1 { out.trim_end_matches('/').to_string() } else { out }
}

const SPRING_SHORTCUTS: &[(&str, &str)] = &[
    ("GetMapping", "GET"),
    ("PostMapping", "POST"),
    ("PutMapping", "PUT"),
    ("DeleteMapping", "DELETE"),
    ("PatchMapping", "PATCH"),
];

/// The annotation names whose methods are routes, ops/routes.rs SPRING.words.
const SPRING_MAPPINGS: &[&str] =
    &["RequestMapping", "GetMapping", "PostMapping", "PutMapping", "DeleteMapping", "PatchMapping"];

/// spring/endpoints.ts springControllers: the controllers of one Java /
/// Kotlin source. A text scan: mapping annotations on methods of classes
/// annotated `@RestController` / `@Controller`, the class-level
/// `@RequestMapping` joined in, string constants resolved within the file.
/// Inherited interface mappings (mappedInterfaces) are the reference's
/// cross-file pass and stay a later slice; the common shapes parse standalone.
pub fn spring_routes(text: &str) -> Vec<Route> {
    if !SPRING_MAPPINGS.iter().any(|w| text.contains(w)) || !text.contains("Controller") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut class_start = 0usize;
    while let Some((class_name, class_at, class_body_at)) = next_class(text, class_start) {
        let class_end = brace_close(text, class_body_at - 1).unwrap_or(text.len());
        let class_annotations = annotations_before(text, class_at);
        let class_mapping = class_annotations.iter().rev().find(|a| a.name == "RequestMapping");
        let is_controller = class_annotations.iter().any(|a| a.name == "RestController" || a.name == "Controller");
        let class_method =
            class_mapping.and_then(|a| annotation_string(text, a, &["method"])).map(|m| m.to_uppercase());
        let class_paths = class_mapping.map(|a| annotation_strings(text, a, &["path", "value"])).unwrap_or_default();
        if is_controller {
            let mut method_start = class_body_at;
            while let Some((method_name, method_at, method_body_at)) = next_method(text, method_start) {
                let method_annotations = annotations_before(text, method_at);
                if let Some((method, url)) =
                    method_route(text, &method_annotations, &class_paths, class_method.as_deref())
                {
                    let (line, col) = line_col(text, method_at);
                    out.push(Route {
                        method,
                        framework: "Spring".to_string(),
                        handler: Some(format!("{class_name}.{method_name}")),
                        url,
                        controller: class_name.clone(),
                        line,
                        col,
                    });
                }
                method_start = method_body_at;
            }
        }
        class_start = class_end + 1;
    }
    out
}

/// The offset of the `}` closing the `{` at `open`.
fn brace_close(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => i = skip_string(text, i),
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..].find("*/").map(|at| i + 2 + at + 2).unwrap_or(bytes.len());
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                let at = i;
                i += 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// One `@Name(args)` annotation: name and the args' raw text.
struct Annotation {
    name: String,
    args: String,
}

/// The annotations stacked before the declaration at `at` (`@A @B(…) class C`):
/// each ends in `)`, so the walk back reads annotation arguments.
fn annotations_before(text: &str, at: usize) -> Vec<Annotation> {
    let mut out = Vec::new();
    let mut i = at;
    loop {
        let bytes = text.as_bytes();
        while i > 0 && bytes[i - 1].is_ascii_whitespace() {
            i -= 1;
        }
        // the declaration head (`List<Owner> list` of `list()`) is not part
        // of any annotation: skip identifier words and the generic/type
        // punctuation between them until an annotation boundary appears
        if i > 0
            && (bytes[i - 1].is_ascii_alphanumeric()
                || bytes[i - 1] == b'_'
                || matches!(bytes[i - 1], b'<' | b'>' | b',' | b'.' | b'?' | b'&' | b'[' | b']'))
        {
            let mut j = i;
            while j > 0 {
                let c = bytes[j - 1];
                if c.is_ascii_alphanumeric()
                    || c == b'_'
                    || matches!(c, b'<' | b'>' | b',' | b'.' | b'?' | b'&' | b'[' | b']')
                    || c.is_ascii_whitespace()
                {
                    j -= 1;
                    continue;
                }
                break;
            }
            if j < i {
                let boundary = j == 0 || bytes[j - 1] == b')';
                if boundary {
                    i = j;
                    continue;
                }
            }
        }
        // `@Name` without arguments (annotations need no parens)
        if i > 0 && bytes[i - 1] != b')' {
            let Some(at_sign) = text[..i].rfind('@') else { break };
            let name = &text[at_sign + 1..i];
            let valid = !name.is_empty()
                && !name.contains(char::is_whitespace)
                && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.');
            if !valid || !(at_sign == 0 || bytes[at_sign - 1].is_ascii_whitespace()) {
                break;
            }
            out.push(Annotation { name: name.to_string(), args: String::new() });
            i = at_sign;
            continue;
        }
        if i == 0 {
            break;
        }
        // the annotation's '(' is the one whose `)` ends here
        let Some(open) = (0..i).rev().find(|&j| text.as_bytes()[j] == b'(' && paren_close(text, j) == i - 1) else {
            break;
        };
        // the `@Name` before `(`: scan back to '@'
        let Some(at_sign) = text[..open].rfind('@') else { break };
        let name = text[at_sign + 1..open].trim();
        // a previous word between '@' and '(' (not this annotation) breaks it
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            break;
        }
        let close = i - 1;
        out.push(Annotation { name: name.to_string(), args: text[open + 1..close].to_string() });
        i = at_sign;
    }
    out.reverse();
    out
}

/// The next top-level `(class|interface|enum) Name` after `from`: its name,
/// the offset of the kind keyword and the offset just inside the body brace.
fn next_class(text: &str, from: usize) -> Option<(String, usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => i = skip_string(text, i),
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..].find("*/").map(|at| i + 2 + at + 2).unwrap_or(bytes.len());
            }
            b'{' => return None,
            _ => {
                if bytes[i].is_ascii_alphabetic() {
                    let word_end = i + text[i..].find(|c: char| !c.is_alphanumeric() && c != '_')?;
                    let word = &text[i..word_end];
                    if word == "class" || word == "interface" || word == "enum" {
                        let rest = &text[word_end..];
                        let name = rest.trim_start().split(|c: char| !c.is_alphanumeric() && c != '_').next()?;
                        if !name.is_empty() {
                            let open = rest.find('{')?;
                            return Some((name.to_string(), i, word_end + open + 1));
                        }
                    }
                    i = word_end;
                } else {
                    i += 1;
                }
            }
        }
    }
    None
}

/// The next method-looking declaration inside a class body after `from`:
/// name, the offset just before the parameter `(`, and the offset just
/// inside the body brace. Field initializers with braces (`{…}`) end a
/// method's scan span so the next call starts fresh.
fn next_method(text: &str, from: usize) -> Option<(String, usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => i = skip_string(text, i),
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..].find("*/").map(|at| i + 2 + at + 2).unwrap_or(bytes.len());
            }
            b'{' if i > from => {
                let before = &text[from..i];
                let open_paren = before.rfind('(')?;
                let head = before[..open_paren].trim_end();
                let name = head.rsplit(|c: char| !c.is_alphanumeric() && c != '_').next()?;
                if name.is_empty() {
                    return None;
                }
                // the token before the name must end the parameter list: '(' matched
                let name_at = head.len() - name.len();
                return Some((name.to_string(), from + name_at, i + 1));
            }
            _ => i += 1,
        }
    }
    None
}

/// One route from a mapped method (endpoints.ts endpoint narrowed): the
/// HTTP method and the first joined path. Shortcut annotations carry their
/// method; `method =` reads uppercase (enum names as written); the class
/// paths join in.
fn method_route(
    text: &str,
    method_annotations: &[Annotation],
    class_paths: &[String],
    class_method: Option<&str>,
) -> Option<(String, String)> {
    let shortcut = method_annotations
        .iter()
        .rev()
        .find_map(|a| SPRING_SHORTCUTS.iter().find(|(n, _)| *n == a.name).map(|(_, m)| (a, *m)));
    let (ann, method) = match shortcut {
        Some((ann, m)) => (ann, m.to_string()),
        None => {
            let ann = method_annotations.iter().rev().find(|a| a.name == "RequestMapping")?;
            let m = annotation_string(text, ann, &["method"]).map(|s| s.to_uppercase());
            (ann, m.or_else(|| class_method.map(str::to_string)).unwrap_or_else(|| "GET".to_string()))
        }
    };
    let own = annotation_strings(text, ann, &["path", "value"]);
    let base = class_paths.first().map(String::as_str).unwrap_or("");
    let path = own.first().map(String::as_str).unwrap_or("");
    Some((method, join_paths(base, path)))
}

/// The string arguments of `key =` (or the first positional) in one
/// annotation, endpoints.ts mappingPaths: quoted literals and string
/// constants of the file, arrays split at the top level.
fn annotation_strings(text: &str, ann: &Annotation, keys: &[&str]) -> Vec<String> {
    raw_arg(ann, keys).map(|arg| literal_list(text, arg)).unwrap_or_default()
}

fn annotation_string(text: &str, ann: &Annotation, keys: &[&str]) -> Option<String> {
    raw_arg(ann, keys).and_then(|arg| literal_list(text, arg).into_iter().next())
}

/// The raw text of the named argument (`key =` / `key=`), else the first
/// positional one.
fn raw_arg<'a>(ann: &'a Annotation, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        for form in [format!("{key} ="), format!("{key}=")] {
            if let Some(at) = ann.args.find(&form) {
                return Some(first_arg_span(&ann.args[at + form.len()..]));
            }
        }
    }
    Some(first_arg_span(&ann.args))
}

/// The first top-level argument: up to a comma or the closing bracket.
fn first_arg_span(rest: &str) -> &str {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut quote = '"';
    for (i, c) in rest.char_indices() {
        if in_string {
            if c == quote {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                in_string = true;
                quote = c;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                if depth == 0 {
                    return rest[..i].trim();
                }
                depth -= 1;
            }
            ',' if depth == 0 => return rest[..i].trim(),
            _ => {}
        }
    }
    rest.trim()
}

/// The quoted literals and file constants of one argument list
/// (`{"/a", PATHS.B}`, `"path"`, `BASE + "/x"`), endpoints.ts
/// Constants.strings narrowed: quoted literals and `CONST` names resolved
/// through the file's `String CONST = "…"` / `val CONST = "…"` fields.
fn literal_list(text: &str, arg: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in split_top(arg) {
        if let Some(lit) = quoted_literal(&part) {
            out.push(lit);
        } else if let Some(name) = constant_name(&part) {
            if let Some(value) = file_constant(text, &name) {
                out.push(value);
            }
        } else {
            // `CONST + "/suffix"` (endpoints.ts's concat): the constant
            // head and each quoted tail join into one path.
            let concat: Vec<String> = split_concat(&part)
                .into_iter()
                .filter_map(|piece| {
                    quoted_literal(&piece).or_else(|| constant_name(&piece).and_then(|name| file_constant(text, &name)))
                })
                .collect();
            if !concat.is_empty() {
                out.push(concat.concat());
            }
        }
    }
    out
}

/// The `+`-separated pieces of a constant concatenation, top level only.
fn split_concat(part: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    let mut in_string = false;
    let mut quote = '"';
    for (i, c) in part.char_indices() {
        if in_string {
            if c == quote {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                in_string = true;
                quote = c;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '+' if depth == 0 => {
                pieces.push(part[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    pieces.push(part[start..].trim().to_string());
    pieces
}

fn split_top(arg: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    let mut in_string = false;
    let mut quote = '"';
    for (i, c) in arg.char_indices() {
        if in_string {
            if c == quote && arg.as_bytes().get(i.wrapping_sub(1)) != Some(&b'\\') {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                in_string = true;
                quote = c;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(arg[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = arg[start..].trim().to_string();
    if !last.is_empty() {
        parts.push(last);
    }
    parts
}

/// `"…"` / `'…'` with escapes read; anything else in the part is not one.
fn quoted_literal(part: &str) -> Option<String> {
    let trimmed = part.trim();
    let bytes = trimmed.as_bytes();
    let quote = match bytes.first() {
        Some(b'"') => b'"',
        Some(b'\'') => b'\'',
        _ => return None,
    };
    let mut out = String::new();
    let mut rest = &trimmed[1..];
    loop {
        match rest.as_bytes().first() {
            None => return None,
            Some(&b) if b == quote => {
                return if rest[1..].trim().is_empty() { Some(out) } else { None };
            }
            Some(&b'\\') if rest.len() > 1 => {
                let mut chars = rest[1..].chars();
                out.push(chars.next()?);
                rest = &rest[1 + chars.next().map(|c| c.len_utf8()).unwrap_or(rest[1..].len())..];
            }
            _ => {
                let ch = rest.chars().next()?;
                out.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
        }
    }
}

/// `NAME` / `Paths.NAME`: the last identifier, when it starts uppercase.
/// An all-uppercase enum constant (`RequestMethod.POST`) is the value
/// itself, endpoints.ts Constants' shortcut for enum members.
fn constant_name(part: &str) -> Option<String> {
    let trimmed = part.trim();
    if trimmed.starts_with('"') || trimmed.starts_with('\'') {
        return None;
    }
    let name = trimmed.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '.').next_back()?;
    // `Qualifier.NAME`: the member decides, endpoints.ts Constants
    let name = name.rsplit('.').next()?;
    if name.is_empty() || !name.chars().next().is_some_and(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
        return None;
    }
    Some(name.to_string())
}

/// `String NAME = "value"` (Java) or `val NAME = "…"` (Kotlin) anywhere in
/// the file, first match; an enum constant (`POST`) resolves to itself.
fn file_constant(text: &str, name: &str) -> Option<String> {
    let needle = format!("String {name} =");
    let alt = format!("val {name} =");
    if let Some(at) = text.find(&needle).or_else(|| text.find(&alt)) {
        let eq = at + text[at..].find('=')?;
        let line_end = text[eq + 1..].find('\n').map(|e| eq + 1 + e).unwrap_or(text.len());
        return quoted_literal(&text[eq + 1..line_end]);
    }
    // an enum constant (`POST`) resolves to itself
    if name.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
        return Some(name.to_string());
    }
    None
}

// ---------------------------------------------------------------- python

/// python/routes.ts pythonRoutes narrowed to one file: `@app.get("/p")`
/// style decorators on Flask / FastAPI apps, blueprints and routers. The
/// reference's cross-module prefixes (`include_router`, `register_blueprint`)
/// are its whole-project pass and stay a later slice; per file the
/// decorator's own path and the receiver's constructor prefix apply. Routes
/// whose path is an f-string are left out rather than shown under a wrong URL.
pub fn python_routes(path: &str, text: &str) -> Vec<Route> {
    let masked = mask_python(text);
    let code = &masked.code;
    let mut out = Vec::new();
    let verbs = ["get", "post", "put", "patch", "delete", "head", "options", "trace"];
    let mut search = 0;
    while let Some(at) = code[search..].find('@') {
        let at = search + at;
        let rest = &code[at + 1..];
        let Some((receiver, verb_name, open_rel)) = decorator_head(rest) else {
            search = at + 1;
            continue;
        };
        let open = at + 1 + open_rel;
        let close = paren_close(code, open);
        let args_from = open + 1;
        let (route_path, methods): (Option<String>, Vec<String>) = if verbs.contains(&verb_name.as_str()) {
            (call_literal(code, args_from, close, &masked), vec![verb_name.to_uppercase()])
        } else if verb_name == "route" {
            let methods = call_kwarg_literals(code, args_from, close, &masked, "methods")
                .map(|names| names.iter().map(|n| n.to_uppercase()).collect::<Vec<String>>())
                .unwrap_or_else(|| vec!["GET".to_string()]);
            (call_literal(code, args_from, close, &masked), methods)
        } else {
            search = close + 1;
            continue;
        };
        let framework = receiver_kind(code, &receiver);
        if let Some(url) = route_path {
            // the def name after the decorator's closing line
            let tail = &code[close..];
            let handler = tail
                .find("def ")
                .map(|d| close + d + 4)
                .map(|d| code[d..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>())
                .unwrap_or_default();
            let (line, col) = line_col(text, at);
            let module = python_module(path);
            // the receiver's constructor prefix applies when present
            let prefixed = match constructor_prefix(code, &receiver, &masked) {
                Some(prefix) => join_php_paths(&[&prefix, &url]),
                None => join_php_paths(&[&url]),
            };
            for method in methods {
                out.push(Route {
                    method,
                    framework: framework.clone(),
                    handler: (!handler.is_empty()).then_some(handler.clone()),
                    url: prefixed.clone(),
                    controller: module.clone(),
                    line,
                    col,
                });
            }
        }
        search = close + 1;
    }
    out
}

/// `NAME.verb` at the start of a decorator, with the verb and the offset of
/// its `(` relative to the receiver's start.
fn decorator_head(rest: &str) -> Option<(String, String, usize)> {
    let receiver: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    if receiver.is_empty() {
        return None;
    }
    let after_receiver = rest.len() - receiver.len();
    let rest = &rest[receiver.len()..];
    let dot = rest.find('.')?;
    let after = &rest[dot + 1..];
    let verb: String = after.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    if verb.is_empty() {
        return None;
    }
    let paren = after.find('(')?;
    let _ = after_receiver;
    Some((receiver, verb, dot + 1 + paren))
}

fn python_module(path: &str) -> String {
    path.trim_end_matches(".py").trim_end_matches("/__init__").replace('/', ".")
}

/// `text` with comments and string contents blanked (offsets and newlines
/// kept), python/routes.ts maskPython: each literal's opening-quote offset
/// maps to its value, `None` for an f-string.
struct Masked {
    code: String,
    strings: HashMap<usize, Option<String>>,
}

fn mask_python(text: &str) -> Masked {
    let bytes = text.as_bytes();
    let mut code = String::with_capacity(text.len());
    let mut strings = HashMap::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                code.push(' ');
                i += 1;
            }
            continue;
        }
        if c == b'"' || c == b'\'' {
            let quote = c;
            let triple = bytes.get(i + 1) == Some(&quote) && bytes.get(i + 2) == Some(&quote);
            let qlen = if triple { 3 } else { 1 };
            let start = i;
            i += qlen;
            let mut value = String::new();
            // a prefix letter right before decides f-strings
            let is_fstring =
                code.chars().last().is_some_and(|prev| prev.is_ascii_alphabetic() && prev.eq_ignore_ascii_case(&'f'));
            let mut closed = false;
            while i < bytes.len() {
                if triple && bytes[i] == quote && bytes.get(i + 1) == Some(&quote) && bytes.get(i + 2) == Some(&quote) {
                    i += 3;
                    closed = true;
                    break;
                }
                if !triple && bytes[i] == quote {
                    i += 1;
                    closed = true;
                    break;
                }
                if !triple && bytes[i] == b'\n' {
                    break;
                }
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    value.push(bytes[i + 1] as char);
                    i += 2;
                    continue;
                }
                value.push(bytes[i] as char);
                i += 1;
            }
            strings.insert(start, if is_fstring { None } else { Some(value) });
            code.push(quote as char);
            let body = if closed { i - start - 2 * qlen } else { i - start - qlen };
            for _ in 0..body {
                code.push(' ');
            }
            if closed {
                for _ in 0..qlen {
                    code.push(quote as char);
                }
            }
            continue;
        }
        code.push(c as char);
        i += 1;
    }
    Masked { code, strings }
}

/// The first positional argument of the call whose args span
/// `from..to` as a string literal.
fn call_literal(code: &str, from: usize, to: usize, masked: &Masked) -> Option<String> {
    let args = &code[from..to];
    let first = first_arg_span(args);
    let quote_at = args.find(first)? + from + first.find(['"', '\''])?;
    masked.strings.get(&quote_at).cloned().flatten()
}

/// The `key=[…]` list's string literals of the call whose args span `from..to`.
fn call_kwarg_literals(code: &str, from: usize, to: usize, masked: &Masked, key: &str) -> Option<Vec<String>> {
    let args = &code[from..to];
    let form = format!("{key}=");
    let at = args.find(&form)?;
    let rest = &args[at + form.len()..];
    let mut out = Vec::new();
    let mut rel = 0usize;
    while let Some(qpos) = rest[rel..].find(['"', '\'']) {
        let abs = from + at + form.len() + rel + qpos;
        if let Some(Some(value)) = masked.strings.get(&abs) {
            out.push(value.clone());
        }
        rel += qpos + 1;
    }
    (!out.is_empty()).then_some(out)
}

/// Flask / FastAPI by the receiver's constructor call in the same masked
/// code, python/routes.ts Kind.
fn receiver_kind(code: &str, receiver: &str) -> String {
    let assign = format!("{receiver} = ");
    if let Some(at) = code.find(&assign)
        && let rest = code[at + assign.len()..].trim_start()
    {
        for (word, kind) in
            [("Flask", "Flask"), ("FastAPI", "FastAPI"), ("Blueprint", "Flask"), ("APIRouter", "FastAPI")]
        {
            if rest.starts_with(word) {
                return kind.to_string();
            }
        }
    }
    if code.contains("from flask import") {
        "Flask".to_string()
    } else if code.contains("from fastapi import") {
        "FastAPI".to_string()
    } else {
        "Flask".to_string()
    }
}

/// The receiver's `url_prefix=` / `prefix=` constructor argument, when a
/// plain literal.
fn constructor_prefix(code: &str, receiver: &str, masked: &Masked) -> Option<String> {
    let assign = format!("{receiver} = ");
    let at = code.find(&assign)?;
    let open = at + code[at..].find('(')?;
    let close = paren_close(code, open);
    call_kwarg_literals(code, open + 1, close, masked, "url_prefix")
        .or_else(|| call_kwarg_literals(code, open + 1, close, masked, "prefix"))?
        .into_iter()
        .next()
}

// ---------------------------------------------------------------- php

/// php/routes.ts parsePhpRoutes narrowed to one source: Laravel facade
/// chains, Symfony attributes and `@Route` docblock annotations. YAML route
/// files (Symfony's `config/routes.yaml`) parse per entry.
pub fn php_routes(path: &str, text: &str) -> Vec<Route> {
    let rel = path.replace('\\', "/");
    if rel.ends_with(".yaml") || rel.ends_with(".yml") {
        return yaml_routes(text);
    }
    let code = blank_php_comments(text);
    let mut out = laravel_routes(&rel, &code, text);
    out.extend(symfony_routes(&code, text));
    out
}

/// routes.ts yamlRoutes: each top-level entry's path / controller / methods.
fn yaml_routes(text: &str) -> Vec<Route> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    for (i, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim_end();
        if raw.starts_with(' ') || !trimmed.ends_with(':') || trimmed.contains(' ') {
            continue;
        }
        let mut entry: HashMap<String, String> = HashMap::new();
        let mut methods: Vec<String> = Vec::new();
        let mut in_methods = false;
        for line in lines.iter().skip(i + 1) {
            if !line.starts_with(' ') && !line.trim().is_empty() {
                break;
            }
            let t = line.trim();
            if let Some((key, value)) = t.split_once(':') {
                if key == "methods" && value.trim().is_empty() {
                    in_methods = true;
                    continue;
                }
                in_methods = false;
                entry.insert(key.trim().to_string(), yaml_scalar(value.trim()));
            } else if in_methods && let Some(item) = t.strip_prefix("- ") {
                methods.push(yaml_scalar(item.trim()));
            }
        }
        let Some(path) = entry.get("path").cloned() else { continue };
        let Some(controller) = entry.get("controller").cloned() else { continue };
        if entry.contains_key("resource") {
            continue;
        }
        let (class, handler) = match controller.split_once("::") {
            Some((c, h)) => (c.rsplit('\\').next().unwrap_or(c).to_string(), h.to_string()),
            None => (controller.rsplit('\\').next().unwrap_or(&controller).to_string(), "__invoke".to_string()),
        };
        let listed: Vec<String> = if methods.is_empty() {
            entry
                .get("methods")
                .map(|m| {
                    m.split(|c: char| !c.is_ascii_alphabetic())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_uppercase())
                        .collect::<Vec<String>>()
                })
                .unwrap_or_default()
        } else {
            methods.iter().map(|m| m.to_uppercase()).collect()
        };
        for method in if listed.is_empty() { vec!["*".to_string()] } else { listed } {
            out.push(Route {
                method,
                framework: "Symfony".to_string(),
                handler: Some(handler.clone()),
                url: path.clone(),
                controller: class.clone(),
                line: i as u32,
                col: 0,
            });
        }
    }
    out
}

fn yaml_scalar(value: &str) -> String {
    let no_comment = value.split(" #").next().unwrap_or(value).trim();
    let bytes = no_comment.as_bytes();
    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') && bytes[bytes.len() - 1] == bytes[0] {
        no_comment[1..no_comment.len() - 1].to_string()
    } else {
        no_comment.to_string()
    }
}

/// `text` with comments blanked, `#[` attributes kept (php/routes.ts blankComments).
fn blank_php_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let next = bytes.get(i + 1);
        if c == b'\'' || c == b'"' {
            let end = skip_string(text, i);
            out.push_str(&text[i..end]);
            i = end;
        } else if c == b'/' && next == Some(&b'*') {
            let end = text[i + 2..].find("*/").map(|at| i + 2 + at + 2).unwrap_or(text.len());
            push_blank(&mut out, &text[i..end]);
            i = end;
        } else if (c == b'/' && next == Some(&b'/')) || (c == b'#' && next != Some(&b'[')) {
            let end = text[i..].find('\n').map(|at| i + at).unwrap_or(text.len());
            push_blank(&mut out, &text[i..end]);
            i = end;
        } else {
            out.push(c as char);
            i += 1;
        }
    }
    out
}

fn push_blank(out: &mut String, span: &str) {
    for ch in span.chars() {
        out.push(if ch == '\n' { '\n' } else { ' ' });
    }
}

const LARAVEL_VERBS: &[(&str, &str)] = &[
    ("get", "GET"),
    ("post", "POST"),
    ("put", "PUT"),
    ("patch", "PATCH"),
    ("delete", "DELETE"),
    ("options", "OPTIONS"),
];

/// Laravel facade chains (routes.ts laravelRoutes): `Route::get('/u', …)`
/// verb calls. The reference chains full call groups with prefixes; the
/// narrow scan reads the direct verb calls and the routes-file `/api` prefix.
fn laravel_routes(rel: &str, code: &str, text: &str) -> Vec<Route> {
    let routes_file = rel.contains("routes/");
    if !routes_file && !code.contains("Illuminate\\Support\\Facades\\Route") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let file_prefix = if rel.ends_with("routes/api.php") { "api" } else { "" };
    let mut search = 0;
    while let Some(at) = find_route_facade(code, search) {
        let verb: String = code[at..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let Some(open) = code[at..].find('(').map(|o| at + o) else { break };
        let close = paren_close(code, open);
        if let Some((_, verb_name)) = LARAVEL_VERBS.iter().find(|(v, _)| *v == verb) {
            let args = &code[open + 1..close];
            if let Some(uri) = php_first_literal(args) {
                let action = top_level_args(args).get(1).cloned().unwrap_or_default();
                let action = action.trim_matches(|c| c == '\'' || c == '"').trim().to_string();
                let controller = action
                    .split('@')
                    .next()
                    .map(|c| c.rsplit('\\').next().unwrap_or(c).to_string())
                    .unwrap_or_default();
                let handler = action.split('@').nth(1).map(|h| h.to_string());
                let (line, col) = line_col(text, at);
                out.push(Route {
                    method: verb_name.to_string(),
                    framework: "Laravel".to_string(),
                    handler,
                    url: join_php_paths(&[file_prefix, &uri]),
                    controller,
                    line,
                    col,
                });
            }
        }
        search = close + 1;
    }
    out
}

fn find_route_facade(code: &str, from: usize) -> Option<usize> {
    let at = from + code[from..].find("Route::")?;
    let before_ok = at == 0
        || code
            .as_bytes()
            .get(at - 1)
            .is_some_and(|b| !(b.is_ascii_alphanumeric() || matches!(*b, b'\\' | b'$' | b'>' | b':')));
    if before_ok { Some(at + "Route::".len()) } else { find_route_facade(code, at + 1) }
}

fn php_first_literal(args: &str) -> Option<String> {
    let first = top_level_args(args).into_iter().next()?;
    let trimmed = first.trim();
    let bytes = trimmed.as_bytes();
    let quote = *bytes.first()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    Some(trimmed[1..].trim_end_matches(quote as char).to_string())
}

fn top_level_args(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    let mut in_string = false;
    let mut quote = '"';
    for (i, c) in args.char_indices() {
        if in_string {
            if c == quote {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                in_string = true;
                quote = c;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(args[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(args[start..].trim().to_string());
    out.retain(|a| !a.is_empty());
    out
}

fn join_php_paths(parts: &[&str]) -> String {
    let trimmed: Vec<String> =
        parts.iter().map(|p| p.trim_matches('/').to_string()).filter(|p| !p.is_empty()).collect();
    if trimmed.is_empty() { "/".to_string() } else { format!("/{}", trimmed.join("/")) }
}

/// Symfony `#[Route('/p', methods: ['GET'])]` attributes and `@Route(…)`
/// docblock annotations (routes.ts attributeRoutes + annotationRoutes +
/// symfonyRoutes narrowed): a class attribute prefixes its methods'.
fn symfony_routes(code: &str, text: &str) -> Vec<Route> {
    let mut mappings: Vec<(usize, Option<String>, Vec<String>)> = Vec::new();
    let mut search = 0;
    while let Some(at) = code[search..].find("#[") {
        let at = search + at;
        let end = attr_close(code, at + 1).unwrap_or(code.len());
        let segment = &code[at + 2..end];
        if let Some(r) = segment.find("Route")
            && let call = &segment[r + "Route".len()..]
            && let Some(open) = call.find('(')
        {
            let close = attr_close(call, open).unwrap_or(call.len());
            let args = &call[open + 1..close];
            mappings.push((at, php_route_path(args), php_methods_list(args)));
        }
        search = end;
    }
    let mut search = 0;
    while let Some(at) = text[search..].find("@Route") {
        let at = search + at;
        if code.get(at..at + 6) == Some("@Route") {
            search = at + 6;
            continue;
        }
        let Some(open) = text[at + 6..].find('(').map(|o| at + 6 + o) else {
            search = at + 6;
            continue;
        };
        let close = paren_close(text, open);
        let args = &text[open + 1..close];
        mappings.push((at, php_route_path(args), php_methods_list(args)));
        search = close;
    }
    if mappings.is_empty() {
        return Vec::new();
    }
    let classes: Vec<(String, usize)> = code
        .match_indices("class ")
        .filter_map(|(at, _)| {
            let name: String = code[at + 6..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            (!name.is_empty()).then_some((name, at))
        })
        .collect();
    let functions: Vec<(String, usize)> = code
        .match_indices("function ")
        .filter_map(|(at, _)| {
            let name: String = code[at + 9..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            (!name.is_empty()).then_some((name, at))
        })
        .collect();
    let mut class_routes: Vec<(String, Option<String>, Vec<String>)> = Vec::new();
    let mut method_routes: Vec<(String, Option<String>, Vec<String>, usize)> = Vec::new();
    for (at, path, methods) in mappings {
        let next_class = classes.iter().find(|(_, cat)| *cat > at);
        let next_function = functions.iter().find(|(_, mat)| *mat > at);
        let prev_function = functions.iter().rev().find(|(_, mat)| *mat < at);
        let class_of = |mat: usize| classes.iter().rev().find(|(_, cat)| *cat < mat).map(|(n, _)| n.clone());
        match (next_function, next_class) {
            (Some((name, mat)), Some((_, cat))) if mat < cat && class_of(*mat) == class_of(at) => {
                method_routes.push((name.clone(), path, methods, *mat));
            }
            (Some((name, mat)), None) if prev_function.is_none() => {
                method_routes.push((name.clone(), path, methods, *mat));
            }
            _ => {
                if let Some((name, _)) = next_class {
                    class_routes.push((name.clone(), path, methods));
                }
            }
        }
    }
    let mut out = Vec::new();
    for (name, path, methods, mat) in method_routes {
        let Some(path) = path else { continue };
        let class = classes.iter().rev().find(|(_, cat)| *cat < mat).map(|(n, _)| n.clone()).unwrap_or_default();
        let prefix = class_routes.iter().rev().find(|(n, _, _)| *n == class).map(|(_, p, m)| (p.clone(), m.clone()));
        let (prefix_path, prefix_methods) = prefix.unwrap_or((None, Vec::new()));
        let url = match prefix_path {
            Some(p) => join_php_paths(&[&p, &path]),
            None => join_php_paths(&[&path]),
        };
        let mut verbs = if !methods.is_empty() { methods } else { prefix_methods };
        if verbs.is_empty() {
            verbs.push("*".to_string());
        }
        for verb in verbs {
            out.push(Route {
                method: verb,
                framework: "Symfony".to_string(),
                handler: Some(name.clone()),
                url: url.clone(),
                controller: class.clone(),
                line: 0,
                col: 0,
            });
        }
    }
    out
}

fn attr_close(code: &str, open: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    match *bytes.get(open)? {
        b'(' | b'[' => {}
        _ => return None,
    }
    let mut depth = 0i32;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' => i = skip_string(code, i),
            b'(' | b'[' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' => {
                depth -= 1;
                let at = i;
                i += 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// `path: '…'` or the first positional literal of a Route call's args.
fn php_route_path(args: &str) -> Option<String> {
    if let Some(at) = args.find("path:") {
        return php_first_literal(first_arg_span(&args[at + "path:".len()..]));
    }
    php_first_literal(args)
}

fn php_methods_list(args: &str) -> Vec<String> {
    let Some(at) = args.find("methods:") else { return Vec::new() };
    let rest = &args[at + "methods:".len()..];
    let Some(open) = rest.find(['[', '{']) else { return Vec::new() };
    let Some(rel) = rest[open + 1..].find([']', '}']) else { return Vec::new() };
    rest[open + 1..open + 1 + rel]
        .split(',')
        .map(|s| yaml_scalar(s.trim()).to_uppercase())
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_every_word_case_insensitively() {
        let row = endpoint_row(
            &EndpointEntry {
                method: "GET".into(),
                framework: "Spring".into(),
                handler: Some("PhotosController.show".into()),
                url: "/photos/{id}".into(),
                controller: "PhotosController".into(),
                path: "/p/src/A.java".into(),
                line: 3,
                col: 4,
                module: "demo".into(),
            },
            0,
        );
        let rows = vec![row];
        assert_eq!(filter_endpoints(&rows, "photos").len(), 1);
        assert_eq!(filter_endpoints(&rows, "GET show").len(), 1);
        assert!(filter_endpoints(&rows, "POST").is_empty());
        assert_eq!(filter_endpoints(&rows, "").len(), 1);
    }

    #[test]
    fn visible_endpoints_applies_menus_then_query() {
        let rows = endpoint_rows(&[
            EndpointEntry {
                method: "GET".into(),
                framework: "Spring".into(),
                handler: None,
                url: "/a".into(),
                controller: "C".into(),
                path: "/p/C.java".into(),
                line: 0,
                col: 0,
                module: "one".into(),
            },
            EndpointEntry {
                method: "GET".into(),
                framework: "Flask".into(),
                handler: None,
                url: "/b".into(),
                controller: "app".into(),
                path: "/p/app.py".into(),
                line: 0,
                col: 0,
                module: "two".into(),
            },
        ]);
        let hidden = |v: &str| v == "one";
        let none = |_: &str| false;
        let visible = visible_endpoints(&rows, "", &hidden, &none, &none);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].module, "two");
        assert!(visible_endpoints(&rows, "nomatch", &none, &none, &none).is_empty());
    }

    #[test]
    fn group_by_module_keeps_first_use_order() {
        let entry = |module: &str| EndpointEntry {
            method: "GET".into(),
            framework: "Spring".into(),
            handler: None,
            url: "/a".into(),
            controller: "C".into(),
            path: "/p/C.java".into(),
            line: 0,
            col: 0,
            module: module.into(),
        };
        let rows = endpoint_rows(&[entry("b"), entry("a"), entry("b")]);
        let groups = group_by_module(&rows);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "b");
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(groups[1].0, "a");
    }

    #[test]
    fn endpoint_url_wraps_path_variables() {
        assert_eq!(endpoint_url("/photos/{id}"), "/photos/{{id}}");
        assert_eq!(endpoint_url("/x/{{var}}"), "/x/{{var}}");
        assert_eq!(endpoint_url("/plain"), "/plain");
    }

    #[test]
    fn render_endpoint_uses_the_dev_host_and_gets_any_method() {
        let e = EndpointEntry {
            method: "*".into(),
            framework: "Spring".into(),
            handler: None,
            url: "/owners".into(),
            controller: "OwnersApi".into(),
            path: "/p/O.java".into(),
            line: 0,
            col: 0,
            module: "p".into(),
        };
        assert_eq!(render_endpoint(&e, "http://localhost:8080"), "### * /owners\nGET http://localhost:8080/owners\n");
    }

    #[test]
    fn join_paths_collapses_and_trims() {
        assert_eq!(join_paths("/api", "/owners"), "/api/owners");
        assert_eq!(join_paths("", "/owners"), "/owners");
        assert_eq!(join_paths("/api/", "owners"), "/api/owners");
    }

    #[test]
    fn spring_reads_shortcut_and_class_mappings() {
        let text = "\n@RestController\n@RequestMapping(\"/api\")\nclass OwnerController {\n    @GetMapping(\"/owners\")\n    List<Owner> list() {}\n\n    @PostMapping(\"/owners\")\n    Owner create(@RequestBody Owner o) {}\n}\n";
        let routes = spring_routes(text);
        let urls: Vec<&str> = routes.iter().map(|r| r.url.as_str()).collect();
        assert_eq!(urls, ["/api/owners", "/api/owners"]);
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[1].method, "POST");
        assert_eq!(routes[0].handler.as_deref(), Some("OwnerController.list"));
        // the method name's 0-based line, routeIndex.ts lineCol(endpoint.offset)
        assert_eq!(routes[0].line, 5);
        assert_eq!(routes[0].col, 16);
    }

    #[test]
    fn spring_reads_request_mapping_method() {
        let text = "\n@Controller\nclass LegacyController {\n    @RequestMapping(value = \"/legacy\", method = RequestMethod.POST)\n    void legacy() {}\n}\n";
        let routes = spring_routes(text);
        assert_eq!(routes.len(), 1, "{routes:?}");
        assert_eq!(routes[0].method, "POST");
        assert_eq!(routes[0].url, "/legacy");
    }

    #[test]
    fn spring_reads_constants_and_skips_plain_classes() {
        let text = "\nclass Plain {\n    @GetMapping(\"/x\")\n    void x() {}\n}\nconst val BASE = \"/base\"\n@RestController\nclass Api {\n    @GetMapping(BASE + \"/items\")\n    fun items() {}\n}\n";
        let routes = spring_routes(text);
        assert_eq!(routes.len(), 1, "{routes:?}");
        assert_eq!(routes[0].url, "/base/items");
        assert_eq!(routes[0].controller, "Api");
    }

    #[test]
    fn python_reads_decorator_routes() {
        let text = "\nfrom flask import Flask\napp = Flask(__name__)\n\n@app.get(\"/hello\")\ndef hello():\n    return \"hi\"\n\n@app.route(\"/legacy\", methods=[\"POST\", \"PUT\"])\ndef legacy():\n    return \"l\"\n";
        let routes = python_routes("/p/app.py", text);
        assert_eq!(routes.len(), 3, "{routes:?}");
        assert_eq!(routes[0].url, "/hello");
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].framework, "Flask");
        assert_eq!(routes[1].method, "POST");
        assert_eq!(routes[2].method, "PUT");
        assert_eq!(routes[0].handler.as_deref(), Some("hello"));
    }

    #[test]
    fn python_reads_fastapi_routers_with_prefix() {
        let text = "\nfrom fastapi import APIRouter\nrouter = APIRouter(prefix=\"/api\")\n\n@router.post(\"/items\")\ndef create_item():\n    pass\n";
        let routes = python_routes("/p/routers/items.py", text);
        assert_eq!(routes.len(), 1, "{routes:?}");
        assert_eq!(routes[0].framework, "FastAPI");
        assert_eq!(routes[0].method, "POST");
        assert_eq!(routes[0].url, "/api/items");
    }

    #[test]
    fn laravel_reads_facade_chains() {
        let code = "\nRoute::get('/home', 'HomeController@home');\nRoute::post('/photos', 'PhotosController@store');\nRoute::match(['get', 'post'], '/both', 'BothController@both');\n";
        let routes = laravel_routes("routes/web.php", code, code);
        assert_eq!(routes.len(), 2, "{routes:?}");
        assert_eq!(routes[0].url, "/home");
        assert_eq!(routes[0].controller, "HomeController");
        assert_eq!(routes[0].handler.as_deref(), Some("home"));
        assert_eq!(routes[1].method, "POST");
    }

    #[test]
    fn symfony_reads_attributes() {
        let code = "\n#[Route('/blog', methods: ['GET'])]\nclass BlogController {\n    #[Route('/list', methods: ['GET', 'POST'])]\n    public function list(): Response {}\n}\n";
        let routes = symfony_routes(code, code);
        assert_eq!(routes.len(), 2, "{routes:?}");
        assert_eq!(routes[0].url, "/blog/list");
        assert!(routes.iter().any(|r| r.method == "POST"));
    }

    #[test]
    fn yaml_route_files_parse() {
        let text = "home:\n  path: /\n  controller: App\\Controller\\Home::index\nblog:\n  path: /blog\n  controller: App\\Controller\\Blog::list\n  methods: [GET, POST]\n";
        let routes = yaml_routes(text);
        assert_eq!(routes.len(), 3, "{routes:?}");
        assert_eq!(routes[0].controller, "Home");
        assert_eq!(routes[0].handler.as_deref(), Some("index"));
        assert_eq!(routes[1].url, "/blog");
    }

    #[test]
    fn relative_to_strips_the_root() {
        assert_eq!(relative_to("/p/demo", "/p/demo/src/A.java"), "src/A.java");
        assert_eq!(relative_to("/p/demo", "/elsewhere/A.java"), "/elsewhere/A.java");
        assert_eq!(relative_to("", "/x"), "/x");
    }

    #[test]
    fn default_hosts_per_framework() {
        assert_eq!(default_host("Flask"), "http://127.0.0.1:5000");
        assert_eq!(default_host("Spring"), "http://localhost:8080");
    }
}
