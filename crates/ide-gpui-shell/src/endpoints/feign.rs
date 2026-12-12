//! Source-only Feign relationships (spring/feign.ts + restCalls.ts).
//! Request generation's default GET is not a server constraint:
//! unconstrained controller mappings accept every method.
//!
//! GAP vs TS (feignNavigation.ts 411 lines): the editor seam. TS wires
//! these shapes into the editor's navigation providers (gutter markers,
//! modifier-click URL links, the `http.goToFeignEndpoint` /
//! `http.findFeignClients` actions, per-project route indexes with
//! invalidation). The shell's editor has no navigation-provider
//! extension point yet, so this module exposes the pure shape readers
//! (feignMethods / controllerMethods / restCalls and the matchers) for
//! whoever builds that seam; the wiring is what's missing.

use super::spring_source::{Annotation, Method, SourceFile, Tok, TokKind, all_classes, parse_source};

const WEB: &str = "org.springframework.web.bind.annotation";
const FEIGN: &str = "org.springframework.cloud.openfeign.FeignClient";
pub(crate) const MAX_NAVIGATION_SOURCE: usize = 128 * 1024;
const TARGET_LIMIT: usize = 256;

const VERBS: [&str; 8] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "TRACE"];
const SHORTCUTS: [(&str, &str); 5] = [
    ("GetMapping", "GET"),
    ("PostMapping", "POST"),
    ("PutMapping", "PUT"),
    ("PatchMapping", "PATCH"),
    ("DeleteMapping", "DELETE"),
];

fn shortcut_of(name: &str) -> Option<&'static str> {
    SHORTCUTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

fn is_verb(name: &str) -> bool {
    VERBS.contains(&name)
}

/// An HTTP shape: paths and methods (feign.ts HttpShape).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HttpShape {
    pub paths: Vec<String>,
    pub methods: Vec<String>,
}

/// A controller or Feign method with a mapping (feign.ts MappedMethod).
#[derive(Clone, Debug)]
pub(crate) struct MappedMethod {
    pub shape: HttpShape,
    pub name: String,
    /// Whole declaration, including its annotations: byte offsets.
    pub from: usize,
    pub to: usize,
    pub name_from: usize,
    pub name_to: usize,
}

/// A Feign client method (feign.ts FeignMethod).
#[derive(Clone, Debug)]
pub(crate) struct FeignMethod {
    pub mapped: MappedMethod,
    /// Literal URL spans, excluding quotes, for modifier-click navigation.
    pub links: Vec<(usize, usize)>,
    pub service: Option<String>,
}

/// A RestTemplate / WebClient call (restCalls.ts RestCall).
#[derive(Clone, Debug)]
pub(crate) struct RestCall {
    pub shape: HttpShape,
    /// The URL literal, excluding quotes: byte offsets.
    pub from: usize,
    pub to: usize,
    pub service: Option<String>,
}

/// The limit TS puts on the target list (feignNavigation.ts
/// TARGET_LIMIT).
pub(crate) const TARGET_LIMIT_PUB: usize = TARGET_LIMIT;

fn declaration(owner: &str, method: &Method) -> MappedMethod {
    MappedMethod {
        shape: HttpShape::default(),
        name: format!("{owner}.{}", method.name),
        from: method.start,
        to: method.end,
        name_from: method.name_start,
        name_to: method.name_start + method.name.len(),
    }
}

/// An annotation belongs to the qualified name: its own name resolves to it
/// through the imports (feign.ts owned).
fn owned(a: &Annotation, file: &SourceFile, qualified: &str) -> bool {
    if a.duplicate_args {
        return false;
    }
    if let Some(qn) = &a.qualified_name {
        return qn == qualified;
    }
    let simple = qualified.rsplit('.').next().unwrap_or(qualified);
    if a.name != simple {
        return false;
    }
    // A same-named class of the file shadows the annotation.
    if all_classes(file).iter().any(|c| c.name == a.name) {
        return false;
    }
    let explicit: Vec<&String> = file.imports.iter().filter(|i| i.ends_with(&format!(".{}", a.name))).collect();
    if !explicit.is_empty() {
        return explicit.iter().all(|i| i.as_str() == qualified);
    }
    let package = &qualified[..qualified.rfind('.').unwrap_or(0)];
    file.imports.iter().any(|i| i.as_str() == format!("{package}.*"))
}

/// A plain string literal's contents (feign.ts literal): no escapes
/// decoded beyond what tokenize did, no interpolation.
fn literal(t: Option<&Tok>) -> Option<String> {
    let t = t?;
    if t.kind != TokKind::Str {
        return None;
    }
    if !(t.text.starts_with('"') && t.text.ends_with('"') && t.text.len() >= 2) {
        return None;
    }
    if t.text[1..t.text.len() - 1].contains(['"', '\\', '\r', '\n']) {
        return None;
    }
    if t.value.as_deref().is_some_and(|v| v.contains('$')) {
        return None;
    }
    t.value.clone()
}

/// The strings of an annotation argument expression (feign.ts strings):
/// `{a, b}`, `[a, b]`, `arrayOf(a, b)` arrays, or a single literal. None
/// when the expression is anything else.
#[allow(clippy::type_complexity)]
fn strings(expr: Option<&[Tok]>) -> Option<(Vec<String>, Vec<(usize, usize)>)> {
    let Some(expr) = expr else { return Some((vec![String::new()], Vec::new())) };
    if expr.is_empty() {
        return Some((vec![String::new()], Vec::new()));
    }
    let mut tokens = expr;
    let wrap = |t: &Tok| t.kind == TokKind::P;
    if wrap(&expr[0])
        && wrap(expr.last().unwrap())
        && ["{", "["].contains(&expr[0].text.as_str())
        && ["]", "}"].contains(&expr.last().unwrap().text.as_str())
    {
        tokens = &expr[1..expr.len() - 1];
    } else if expr.len() >= 3 && expr[0].text == "arrayOf" && expr[1].text == "(" && expr.last().unwrap().text == ")" {
        tokens = &expr[2..expr.len() - 1];
    }
    let mut values = Vec::new();
    let mut links = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        if i % 2 == 1 {
            if !(t.kind == TokKind::P && t.text == ",") {
                return None;
            }
            continue;
        }
        let value = literal(Some(t))?;
        if values.len() == 64 {
            return None;
        }
        values.push(value);
        if t.end > t.start + 2 {
            links.push((t.start + 1, t.end - 1));
        }
    }
    if values.is_empty() { Some((vec![String::new()], Vec::new())) } else { Some((values, links)) }
}

/// A single-string annotation argument: "" absent, None not a literal
/// (feign.ts single).
fn single(a: &Annotation, key: &str) -> Option<String> {
    match a.arg(key) {
        None => Some(String::new()),
        Some(expr) if expr.len() == 1 => literal(expr.first()),
        Some(_) => None,
    }
}

/// A Feign client's service id (feign.ts service): a `name` / `value`
/// literal, no `url`.
fn service(a: &Annotation) -> Option<String> {
    if single(a, "url").as_deref() != Some("") {
        return None;
    }
    let name = single(a, "name")?;
    let value = single(a, "value")?;
    if !name.is_empty() && !value.is_empty() && name != value {
        return None;
    }
    let selected = if !name.is_empty() { name } else { value };
    let ok = !selected.is_empty()
        && selected.len() <= 255
        && selected.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-');
    ok.then_some(selected)
}

/// The one mapping annotation of a declaration (feign.ts mapping).
fn mapping<'a>(annotations: &'a [Annotation], file: &SourceFile) -> Option<&'a Annotation> {
    let mut found = None;
    let mut count = 0;
    for a in annotations {
        if (a.name == "RequestMapping" || shortcut_of(&a.name).is_some())
            && owned(a, file, &format!("{WEB}.{}", a.name))
        {
            count += 1;
            if found.is_none() {
                found = Some(a);
            }
        }
    }
    (count == 1).then_some(found?)
}

/// The paths of a mapping annotation (feign.ts paths).
#[allow(clippy::type_complexity)]
fn paths(a: Option<&Annotation>) -> Option<(Vec<String>, Vec<(usize, usize)>)> {
    let Some(a) = a else { return Some((vec![String::new()], Vec::new())) };
    let value = strings(a.arg("value").map(|v| v.as_slice()))?;
    let path = strings(a.arg("path").map(|v| v.as_slice()))?;
    if a.has_arg("value") && a.has_arg("path") && value.0 != path.0 {
        return None;
    }
    if a.has_arg("path") { Some(path) } else { Some(value) }
}

/// The HTTP methods of a mapping annotation (feign.ts methods).
#[allow(clippy::if_same_then_else)]
fn methods(a: Option<&Annotation>, file: &SourceFile) -> Option<Vec<String>> {
    let Some(a) = a else { return Some(vec!["*".to_string()]) };
    if let Some(shortcut) = shortcut_of(&a.name) {
        return Some(vec![shortcut.to_string()]);
    }
    let Some(expr) = a.arg("method") else { return Some(vec!["*".to_string()]) };
    let written: String = expr.iter().map(|t| t.text.as_str()).collect();
    let trimmed = written
        .strip_prefix('{')
        .or_else(|| written.strip_prefix('['))
        .and_then(|t| t.strip_suffix('}').or_else(|| t.strip_suffix(']')))
        .unwrap_or(&written);
    if trimmed.is_empty() {
        return Some(vec!["*".to_string()]);
    }
    let mut names = Vec::new();
    for name in trimmed.split(',') {
        if name.is_empty() {
            continue;
        }
        let verb = name.rsplit('.').next().unwrap_or(name);
        if !is_verb(verb) {
            return None;
        }
        if name == format!("{WEB}.RequestMethod.{verb}")
            || (name == format!("RequestMethod.{verb}")
                && (file.imports.iter().any(|i| i.as_str() == format!("{WEB}.RequestMethod"))
                    || file.imports.iter().any(|i| i.as_str() == format!("{WEB}.*"))))
        {
            names.push(verb.to_string());
        } else if name == verb
            && (file.imports.iter().any(|i| i.as_str() == format!("{WEB}.RequestMethod.{verb}"))
                || file.imports.iter().any(|i| i.as_str() == format!("{WEB}.RequestMethod.*")))
        {
            names.push(verb.to_string());
        } else {
            return None;
        }
    }
    Some(names)
}

/// spring/endpoints.ts joinPaths.
pub(crate) fn join_paths(base: &str, path: &str) -> String {
    let joined = format!("/{base}/{path}");
    let mut collapsed = String::new();
    let mut in_slash = false;
    for c in joined.chars() {
        if c == '/' {
            if !in_slash {
                collapsed.push(c);
            }
            in_slash = true;
        } else {
            collapsed.push(c);
            in_slash = false;
        }
    }
    if collapsed.len() > 1 { collapsed.trim_end_matches('/').to_string() } else { collapsed }
}

fn combine(base: &[String], own: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for b in base {
        for p in own {
            out.push(join_paths(b, p));
        }
    }
    out.truncate(256);
    out
}

/// The Feign client methods of a source (feign.ts feignMethods).
pub(crate) fn feign_methods(text: &str) -> Vec<FeignMethod> {
    if text.len() > MAX_NAVIGATION_SOURCE || !text.contains("FeignClient") {
        return Vec::new();
    }
    let file = parse_source(text);
    let mut result = Vec::new();
    for cls in all_classes(&file) {
        let feign = cls.annotations.iter().find(|a| owned(a, &file, FEIGN));
        let Some(feign) = feign else { continue };
        if cls.kind != "interface" {
            continue;
        }
        let Some(prefix) = single(feign, "path") else { continue };
        for method in &cls.methods {
            if method.has_body {
                continue;
            }
            let Some(annotation) = mapping(&method.annotations, &file) else { continue };
            let Some((urls, links)) = paths(Some(annotation)) else { continue };
            let Some(verbs) = methods(Some(annotation), &file) else { continue };
            let mut mapped = declaration(&cls.name, method);
            mapped.shape = HttpShape {
                paths: combine(std::slice::from_ref(&prefix), &urls),
                methods: verbs.into_iter().map(|v| if v == "*" { "GET".to_string() } else { v }).collect(),
            };
            result.push(FeignMethod { mapped, links, service: service(feign) });
        }
    }
    result
}

/// The mapping-annotated controller methods of a source (feign.ts
/// controllerMethods).
pub(crate) fn controller_methods(text: &str, file: Option<&SourceFile>) -> Vec<MappedMethod> {
    if text.len() > MAX_NAVIGATION_SOURCE || !text.contains("Controller") {
        return Vec::new();
    }
    let owned_file;
    let file = match file {
        Some(f) => f,
        None => {
            owned_file = parse_source(text);
            &owned_file
        }
    };
    let mut result = Vec::new();
    for cls in all_classes(file) {
        let is_controller = cls.annotations.iter().any(|a| {
            (a.name == "Controller" && owned(a, file, "org.springframework.stereotype.Controller"))
                || (a.name == "RestController" && owned(a, file, &format!("{WEB}.RestController")))
        });
        if !is_controller {
            continue;
        }
        let class_mapping = mapping(&cls.annotations, file);
        if class_mapping.is_none() && cls.annotations.iter().any(|a| a.name == "RequestMapping") {
            continue;
        }
        let Some((base, _)) = paths(class_mapping) else { continue };
        let Some(class_methods) = methods(class_mapping, file) else { continue };
        for method in &cls.methods {
            let Some(annotation) = mapping(&method.annotations, file) else { continue };
            let Some((own, _)) = paths(Some(annotation)) else { continue };
            let Some(verbs) = methods(Some(annotation), file) else { continue };
            let mut mapped = declaration(&cls.name, method);
            mapped.shape = HttpShape {
                paths: combine(&base, &own),
                methods: if verbs.contains(&"*".to_string()) {
                    class_methods.clone()
                } else if class_methods.contains(&"*".to_string()) {
                    verbs.clone()
                } else {
                    let mut merged = class_methods.clone();
                    for v in &verbs {
                        if !merged.contains(v) {
                            merged.push(v.clone());
                        }
                    }
                    merged
                },
            };
            result.push(mapped);
        }
    }
    result
}

/// Literal segments or whole `{variable}` segments; Ant/regex paths remain
/// unresolved (feign.ts sameHttpPath).
pub(crate) fn same_http_path(a: &str, b: &str) -> bool {
    fn segments(s: &str) -> Vec<&str> {
        s.split('/').filter(|p| !p.is_empty()).collect()
    }
    let x = segments(a);
    let y = segments(b);
    let variable = |s: &str| {
        s.len() > 1
            && s.starts_with('{')
            && s.ends_with('}')
            && s[1..s.len() - 1].chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
    };
    let supported = |s: &str| variable(s) || !s.contains(['{', '}', '*', '$', '?']);
    x.len() == y.len()
        && x.iter().chain(y.iter()).all(|s| supported(s))
        && x.iter().zip(y.iter()).all(|(a, b)| a == b || variable(a) || variable(b))
}

/// Whether a client shape calls a server shape (feign.ts callsEndpoint).
pub(crate) fn calls_endpoint(client: &HttpShape, server: &HttpShape) -> bool {
    client.methods.iter().any(|m| {
        server.methods.iter().any(|s| s == "*" || s == m)
            || (m == "HEAD" && server.methods.contains(&"GET".to_string()))
    }) && client.paths.iter().any(|p| server.paths.iter().any(|s| same_http_path(p, s)))
}

// ------------------------------------------------------------- rest calls

/// RestTemplate's typed methods (restCalls.ts TEMPLATE).
fn template_verb(name: &str) -> Option<&'static str> {
    match name {
        "getForObject" | "getForEntity" => Some("GET"),
        "headForHeaders" => Some("HEAD"),
        "postForObject" | "postForEntity" | "postForLocation" => Some("POST"),
        "patchForObject" => Some("PATCH"),
        "put" => Some("PUT"),
        "delete" => Some("DELETE"),
        "optionsForAllow" => Some("OPTIONS"),
        _ => None,
    }
}

/// `HttpMethod.X` written from `from` up to the next `,` or `)`, and that
/// index (restCalls.ts verb).
fn verb(toks: &[Tok], from: usize) -> (Option<String>, usize) {
    let mut written = String::new();
    let mut i = from;
    while i < toks.len() && i < from + 12 && !matches!(toks[i].text.as_str(), "," | ")") {
        written.push_str(&toks[i].text);
        i += 1;
    }
    let name = written
        .strip_prefix("org.springframework.http.")
        .and_then(|r| r.strip_prefix("HttpMethod."))
        .map(str::to_string)
        .or_else(|| written.strip_prefix("HttpMethod.").map(str::to_string));
    let verb = name.filter(|n| is_verb(n));
    (verb, i)
}

/// Index after Kotlin's explicit type arguments
/// (`getForObject<List<User>>`), else `at`; None when unbalanced
/// (restCalls.ts afterTypeArgs).
fn after_type_args(toks: &[Tok], at: usize) -> Option<usize> {
    if toks.get(at).is_none_or(|t| t.text != "<") {
        return Some(at);
    }
    let mut depth = 0i32;
    for (i, t) in toks.iter().enumerate().take((at + 32).min(toks.len())).skip(at) {
        if t.text == "<" {
            depth += 1;
        } else if t.text == ">" {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
        }
    }
    None
}

/// A literal sole or first argument at `toks[at]`, as a matchable call
/// (restCalls.ts call).
fn call(toks: &[Tok], at: usize, method: Option<&str>) -> Option<RestCall> {
    let t = toks.get(at)?;
    let value = literal(Some(t))?;
    let method = method?;
    if !matches!(toks.get(at + 1).map(|t| t.text.as_str()), Some(",") | Some(")")) {
        return None;
    }
    // A URL literal: an optional host, a path, an optional query/fragment.
    let rest = value.strip_prefix("http://").or_else(|| value.strip_prefix("https://")).unwrap_or(&value);
    let (host, path) = match rest.find('/') {
        Some(at) => (Some(&rest[..at]), &rest[at..]),
        None => (Some(rest), ""),
    };
    let host = host.filter(|h| !h.is_empty());
    let path = path.split(['?', '#']).next().unwrap_or(path);
    if host.is_none() && path.is_empty() {
        return None;
    }
    // A bare host is a load-balanced service id; real hosts can be any
    // service.
    let service = host
        .filter(|h| h.len() <= 63 && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && *h != "localhost")
        .map(str::to_string);
    Some(RestCall {
        shape: HttpShape {
            paths: vec![if path.is_empty() { "/".to_string() } else { path.to_string() }],
            methods: vec![method.to_string()],
        },
        from: t.start + 1,
        to: t.end - 1,
        service,
    })
}

/// RestTemplate / WebClient calls whose URL is one string literal; URLs
/// built from variables or concatenation need dataflow and are not
/// followed (restCalls.ts restCalls).
pub(crate) fn rest_calls(text: &str) -> Vec<RestCall> {
    if text.len() > MAX_NAVIGATION_SOURCE
        || !(text.contains("RestTemplate") || text.contains("WebClient") || text.contains("RestClient"))
    {
        return Vec::new();
    }
    let toks = super::spring_source::tokenize(text);
    let mut result = Vec::new();
    for i in 1..toks.len() {
        let name = &toks[i].text;
        if toks[i].kind != TokKind::Id || toks[i - 1].text != "." {
            continue;
        }
        let mut found = None;
        // Fluent: `.get().uri("…")` or `.method(HttpMethod.X).uri("…")`.
        let (fluent, close) = if name == "method" {
            verb(&toks, i + 2)
        } else if is_verb(&name.to_uppercase()) && name.chars().all(|c| c.is_ascii_lowercase()) {
            (Some(name.to_uppercase()), i + 2)
        } else {
            (None, i + 2)
        };
        let fluent_shape: Vec<&str> =
            toks[close.min(toks.len())..(close + 4).min(toks.len())].iter().map(|t| t.text.as_str()).collect();
        if fluent.is_some() && toks.get(i + 1).is_some_and(|t| t.text == "(") && fluent_shape.join("") == ").uri(" {
            found = call(&toks, close + 4, fluent.as_deref());
        } else {
            let Some(open) = after_type_args(&toks, i + 1) else { continue };
            let exchange = if name == "exchange" && toks.get(open + 2).is_some_and(|t| t.text == ",") {
                verb(&toks, open + 3).0
            } else {
                None
            };
            let method = template_verb(name).map(str::to_string).or(exchange);
            if toks.get(open).is_some_and(|t| t.text == "(") {
                found = call(&toks, open + 1, method.as_deref());
            }
        }
        if let Some(found) = found {
            result.push(found);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feign client methods: paths under the client's prefix, verbs from
    /// the mapping, with the imports TS tests use (feign.test.ts).
    #[test]
    fn feign_methods_read_prefix_paths_and_verbs() {
        let text = "import org.springframework.cloud.openfeign.FeignClient;\nimport org.springframework.web.bind.annotation.*;\n@FeignClient(name = \"users\", path = \"/api\")\ninterface Client { @GetMapping(\"/users/{id}\") String find(); }";
        let methods = feign_methods(text);
        assert_eq!(methods.len(), 1);
        assert_eq!(methods[0].mapped.shape.paths, ["/api/users/{id}"]);
        assert_eq!(methods[0].mapped.shape.methods, ["GET"]);
        assert_eq!(methods[0].mapped.name, "Client.find");
        assert_eq!(methods[0].service.as_deref(), Some("users"));
        let _ = text.find("\"/users/{id}\"");
        assert_eq!(&text[methods[0].links[0].0..methods[0].links[0].1], "/users/{id}");
        assert_eq!(&text[methods[0].mapped.name_from..methods[0].mapped.name_from + 4], "find");
    }

    /// Controller methods: class prefix joined with the method's paths,
    /// verbs merged (feign.test.ts).
    #[test]
    fn controller_methods_join_class_prefix() {
        let text = "import org.springframework.web.bind.annotation.*;\n@RestController @RequestMapping(\"/api/users\") class Users { @GetMapping(\"/{user}\") String get() { return \"\"; } }";
        let methods = controller_methods(text, None);
        assert_eq!(methods.len(), 1);
        assert_eq!(methods[0].shape.paths, ["/api/users/{user}"]);
        assert_eq!(methods[0].shape.methods, ["GET"]);
        assert_eq!(methods[0].name, "Users.get");
    }

    /// `*` verbs: a shortcut mapping wins over the class's `*`
    /// (callsEndpoint's HEAD case).
    #[test]
    fn calls_endpoint_matches_paths_and_methods() {
        let server = HttpShape { paths: vec!["/users/{id}".into()], methods: vec!["GET".into()] };
        let client = HttpShape { paths: vec!["/users/7".into()], methods: vec!["HEAD".into()] };
        assert!(calls_endpoint(&client, &server));
        let client = HttpShape { paths: vec!["/users".into()], methods: vec!["POST".into()] };
        assert!(!calls_endpoint(&client, &server));
    }

    /// RestTemplate calls: typed methods and fluent WebClient
    /// (restCalls.test.ts).
    #[test]
    fn rest_calls_read_typed_and_fluent() {
        let text = "class C { void run(RestTemplate t, WebClient w) {\n  t.getForObject(\"http://users/api/x\", String.class);\n  w.get().uri(\"/api/y\").retrieve();\n} }";
        let calls = rest_calls(text);
        let paths: Vec<&str> = calls.iter().map(|c| c.shape.paths[0].as_str()).collect();
        assert_eq!(paths, ["/api/x", "/api/y"]);
        assert_eq!(calls[0].shape.methods, ["GET"]);
        assert_eq!(calls[0].service.as_deref(), Some("users"));
        assert_eq!(calls[1].service, None);
    }

    /// joinPaths (endpoints.ts): doubles collapse, trailing `/` trimmed.
    #[test]
    fn join_paths_collapses_and_trims() {
        assert_eq!(join_paths("/api", "/users"), "/api/users");
        assert_eq!(join_paths("", ""), "/");
        assert_eq!(join_paths("/a/", "/b/"), "/a/b");
    }

    /// URLs built from variables are not followed (restCalls.ts).
    #[test]
    fn non_literal_urls_are_left_out() {
        let text = "class C { void run(RestTemplate t) { t.getForObject(url, String.class); } }";
        assert!(rest_calls(text).is_empty());
    }
}
