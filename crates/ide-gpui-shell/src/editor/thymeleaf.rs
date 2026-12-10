//! thymeleaf.unresolved (thymeleaf/index.ts:150, the `unresolvedReferences`
//! contribution): warnings on Thymeleaf template and fragment references that
//! resolve to nothing, over `.html` files under `src/main/resources/templates`.
//! The pure reference scan ports references.ts; the pane (mod.rs
//! refresh_thymeleaf) runs it after edits and publishes under the TS producer
//! id `thymeleaf-references` (index.ts:84 SOURCE) through the
//! dependency-versions diagnostics path, so gutter marks, underlines and the
//! Problems pane all pick the warnings up.
//!
//! The reference's navigation half (index.ts:151 registerNavigationProvider:
//! go to the fragment's `th:fragment`, or the message key in each
//! `messages_*.properties`) stays a gap: the port's goto path has no
//! navigation-provider seam (language_features.rs header). The jinja
//! completion half of `jinja.templateNames` needs the kit's completion-provider
//! seam (editor/completion.rs:314 installs one LSP provider per document) and
//! stays a gap too; the jinja goto half rides in editor/jinja.rs.
//! The Inspections settings row (inspections.ts:328
//! `builtin:thymeleaf-references`) has no port settings surface: the
//! EditorInspections page renders `vec![]`, so the scan runs always-on,
//! matching the TS default; the toggle lands with a settings lane.

use ide_core::{Diagnostic, Pos, Range, Severity};

/// A byte span of the document (references.ts from/to pairs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
}

/// producer id: setFileDiagnostics(path, SOURCE) (thymeleaf/index.ts:84).
pub const PRODUCER: &str = "thymeleaf-references";

const SPRING_TEMPLATES: &str = "/src/main/resources/templates/";

/// attributes whose whole value may be a fragment expression without `~{…}`
/// (references.ts:15 FRAGMENT_ATTRIBUTES).
const FRAGMENT_ATTRIBUTES: [&str; 4] = ["replace", "insert", "include", "substituteby"];

/// extensions Thymeleaf's resolver adds no `.html` suffix to
/// (references.ts:159 RECOGNIZED_EXTENSION).
const RECOGNIZED_EXTENSIONS: [&str; 10] =
    [".html", ".htm", ".xhtml", ".xml", ".rss", ".atom", ".js", ".json", ".css", ".txt"];

/// One reference the scan found (references.ts:6-10 ThymeleafReference).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThymeleafReference {
    Template {
        template: String,
        from: usize,
        to: usize,
    },
    Fragment {
        template: String,
        fragment: String,
        from: usize,
        to: usize,
    },
    #[allow(dead_code)]
    Message {
        key: String,
        from: usize,
        to: usize,
    },
}

impl ThymeleafReference {
    /// UTF-8 byte span of the reference (references.ts from/to).
    pub fn span(&self) -> Span {
        let (from, to) = match self {
            Self::Template { from, to, .. } | Self::Fragment { from, to, .. } | Self::Message { from, to, .. } => {
                (*from, *to)
            }
        };
        Span { start: from, end: to }
    }

    /// The named template, "" for `this` (references.ts:45).
    fn template(&self) -> &str {
        match self {
            Self::Template { template, .. } | Self::Fragment { template, .. } => template,
            Self::Message { .. } => "",
        }
    }
}

/// escape for the built definition regexes (references.ts:83 escape).
fn re_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '-' | '.') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// One scanned value region (references.ts:24-28 Region): the text and the
/// byte offset its opening quote sits at (TS keeps `m.index + m[0].length -
/// value.length - 1`, the quote), plus whether the attribute takes bare
/// fragment expressions.
struct Region {
    text: String,
    from: usize,
    fragment: bool,
}

/// TS `\w` is ASCII-only (references.ts `[\w-]`, `[\w.-]`): the scan
/// chars below, never a Unicode identifier char.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// ATTRIBUTE (references.ts:13): a `th:` / `data-th-` attribute with a quoted
/// value at the head of `rest`. Returns the attribute name, the quote byte
/// and the value's byte offset. TS `\s*` around the `=` is any whitespace,
/// not only spaces; the `\b` prefix boundary holds because the caller walks
/// byte by byte, so a real prefix starts at a tag or a space, never inside
/// `xdata-th-`.
fn find_attr(rest: &str) -> Option<(String, char, usize)> {
    let prefix = if rest.starts_with("th:") {
        3
    } else if rest.starts_with("data-th-") {
        8
    } else {
        return None;
    };
    let after = &rest[prefix..];
    let name: String = after.chars().take_while(|c| is_word(*c) || *c == '-').collect();
    if name.is_empty() {
        return None;
    }
    let mut k = prefix + name.len();
    let rbytes = rest.as_bytes();
    while k < rbytes.len() && rbytes[k].is_ascii_whitespace() {
        k += 1;
    }
    if k >= rbytes.len() || rbytes[k] != b'=' {
        return None;
    }
    k += 1;
    while k < rbytes.len() && rbytes[k].is_ascii_whitespace() {
        k += 1;
    }
    let quote = match rbytes.get(k) {
        Some(b'"') => '"',
        Some(b'\'') => '\'',
        _ => return None,
    };
    Some((name, quote, k + 1))
}

/// regions (references.ts:31-40): attribute values then inline `[[…]]` /
/// `[(…)]` bodies. One pass each; byte offsets; pure.
fn regions(text: &str) -> Vec<Region> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < text.len() {
        // TS ATTRIBUTE's `\b`: `xdata-th-` never counts, so the char before
        // the prefix must not be a `\w` char (byte walk, tag or space before).
        let bounded = i == 0 || !is_word(text[..i].chars().next_back().unwrap());
        if bounded {
            if let Some((name, quote, value_start)) = find_attr(&text[i..]) {
                if let Some(close) = text[i + value_start..].find(quote) {
                    out.push(Region {
                        text: text[i + value_start..i + value_start + close].to_string(),
                        // `from` is the value's start, not the opening quote:
                        // reference spans inside are offsets into `text` itself.
                        from: i + value_start,
                        fragment: FRAGMENT_ATTRIBUTES.contains(&name.as_str()),
                    });
                    i = i + value_start + close + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    let mut j = 0usize;
    while j + 1 < text.len() {
        let close_ch = match &text[j..j + 2] {
            "[[" => ']',
            "[(" => ')',
            _ => {
                j += 1;
                continue;
            }
        };
        if let Some(close_at) = text[j + 2..].find(close_ch) {
            out.push(Region { text: text[j + 2..j + 2 + close_at].to_string(), from: j + 2, fragment: false });
            j += 2 + close_at + 2;
        } else {
            j += 1;
        }
    }
    out
}

/// TEMPLATE_NAME (references.ts:16).
fn template_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.split('/').all(|part| !part.is_empty() && part.chars().all(|c| is_word(c) || c == '-' || c == '.'))
}

/// The references of a fragment expression body at `from` (references.ts:42-60
/// fragmentReferences): the template name, then the first word after `::`.
fn fragment_references(body: &str, from: usize) -> Vec<ThymeleafReference> {
    let sep = body.find("::");
    let left = match sep {
        Some(s) => &body[..s],
        None => body,
    };
    let lead = left.len() - left.trim_start().len();
    let name = left.trim();
    let template = if name == "this" { String::new() } else { name.to_string() };
    if !template.is_empty() && !template_name_ok(&template) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if !template.is_empty() {
        out.push(ThymeleafReference::Template {
            template: template.clone(),
            from: from + lead,
            to: from + lead + name.len(),
        });
    }
    if let Some(s) = sep {
        let after = &body[s + 2..];
        let trimmed = after.trim_start();
        let fragment: String = trimmed.chars().take_while(|c| is_word(*c) || *c == '-').collect();
        if !fragment.is_empty() {
            let start = from + s + 2 + (after.len() - trimmed.len());
            out.push(ThymeleafReference::Fragment {
                template,
                fragment: fragment.clone(),
                from: start,
                to: start + fragment.len(),
            });
        }
    }
    out
}

/// The `#{key}` references of a region's text (references.ts:71-74).
fn message_references(region: &Region) -> Vec<ThymeleafReference> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(open) = region.text[i..].find("#{") {
        let rest = &region.text[i + open + 2..];
        let lead = rest.len() - rest.trim_start().len();
        let key: String = rest[lead..].chars().take_while(|c| is_word(*c) || *c == '-' || *c == '.').collect();
        if !key.is_empty() {
            let len = key.len();
            let start = region.from + i + open + 2 + lead;
            out.push(ThymeleafReference::Message { key, from: start, to: start + len });
        }
        i += open + 2;
    }
    out
}

/// Every reference in a template, in document order (references.ts:62-77
/// thymeleafReferences; `skip_fallbacks` drops wrapped expressions carrying a
/// `?:` fallback, references.ts:65-66).
pub fn thymeleaf_references(text: &str, skip_fallbacks: bool) -> Vec<ThymeleafReference> {
    let mut out = Vec::new();
    for region in regions(text) {
        let mut wrapped = false;
        let mut i = 0usize;
        while let Some(open) = region.text[i..].find("~{") {
            wrapped = true;
            let body_start = i + open + 2;
            let Some(close) = region.text[body_start..].find('}') else { break };
            let fallback = region.text[body_start + close + 1..].trim_start().starts_with("?:");
            if !(skip_fallbacks && fallback) {
                out.extend(fragment_references(&region.text[body_start..body_start + close], region.from + body_start));
            }
            i = body_start + close + 1;
        }
        let has_expression = ["${", "*{", "#{", "@{"].iter().any(|m| region.text.contains(m));
        if !wrapped && region.fragment && !has_expression {
            out.extend(fragment_references(&region.text, region.from));
        }
        out.extend(message_references(&region));
    }
    out.sort_by_key(|r| r.span().start);
    out
}

/// The offset of `name` inside the `th:fragment` (else the `id`) defining it,
/// or None (references.ts:86-91 fragmentDefinition).
pub fn fragment_definition(text: &str, name: &str) -> Option<usize> {
    let escaped = re_escape(name);
    let fragment =
        regex::Regex::new(&format!(r#"(?:th:|data-th-)fragment\s*=\s*["']\s*{}(?:\s*\(|["'])"#, escaped)).ok()?;
    if let Some(m) = fragment.find(text) {
        return Some(m.start() + text[m.start()..m.end()].rfind(name)?);
    }
    let id = regex::Regex::new(&format!(r#"\sid\s*=\s*["']{}["']"#, escaped)).ok()?;
    id.find(text).and_then(|m| Some(m.start() + text[m.start()..m.end()].rfind(name)?))
}

/// Whether `text` has a fragment `name` selects (references.ts:186-190
/// definesFragment): `th:fragment`, `th:ref`, `id` or an element named so.
fn defines_fragment(text: &str, name: &str) -> bool {
    if fragment_definition(text, name).is_some() {
        return true;
    }
    let escaped = re_escape(name);
    let th_ref = regex::Regex::new(&format!(r#"(?:th:|data-th-)ref\s*=\s*["']\s*{}\s*["']"#, escaped)).ok();
    if th_ref.is_some_and(|re| re.is_match(text)) {
        return true;
    }
    regex::Regex::new(&format!(r#"(?i)<{}[\s>/]"#, escaped)).is_ok_and(|re| re.is_match(text))
}

/// The file a template name resolves to under `root` (references.ts:163
/// templatePath).
pub fn template_path(root: &str, template: &str) -> String {
    let lower = template.to_lowercase();
    let suffix = if RECOGNIZED_EXTENSIONS.iter().any(|e| lower.ends_with(e)) { "" } else { ".html" };
    format!("{root}/{template}{suffix}")
}

/// Whether `spring.thymeleaf.prefix` / `suffix` is set in the application
/// config (references.ts:170-185 customTemplateLocation): a flat `.properties`
/// line, or a nested YAML `spring: thymeleaf:` pair within two parent levels.
fn custom_template_location(properties: &str, yaml: &[String]) -> bool {
    let flat = regex::Regex::new(r"^[ \t]*spring\.thymeleaf\.(?:prefix|suffix)(?:[ \t=:]|$)").ok();
    if flat.is_some_and(|re| re.is_match(properties)) {
        return true;
    }
    let key_re = regex::Regex::new(r"^([\w.-]+)[ \t]*:").unwrap();
    yaml.iter().any(|doc| {
        let mut parents: Vec<(usize, String)> = Vec::new();
        for raw in doc.split('\n') {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line == "---" || line.starts_with("--- #") {
                parents.clear();
                continue;
            }
            let indent = raw.len() - raw.trim_start().len();
            while parents.last().is_some_and(|(pi, _)| *pi >= indent) {
                parents.pop();
            }
            let key = key_re.captures(line).map(|c| c[1].to_string()).unwrap_or_default();
            if parents.len() <= 2 {
                let path = parents.iter().map(|(_, k)| k.clone()).chain([key.clone()]).collect::<Vec<_>>().join(".");
                if path == "spring.thymeleaf.prefix" || path == "spring.thymeleaf.suffix" {
                    return true;
                }
            }
            parents.push((indent, key));
        }
        false
    })
}

/// The comments of `text` (references.ts:190 COMMENT), for the filter below.
fn comments(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(open) = text[i..].find("<!--") {
        let start = i + open;
        let Some(close) = text[start + 4..].find("-->") else { break };
        let end = start + 4 + close + 3;
        out.push(Span { start, end });
        i = end;
    }
    out
}

/// What the pure scan of a template yields (references.ts:196-215): the
/// candidate references that passed the comment / `_` / dot filters and
/// the custom-location off switch, the templates folder root they resolve
/// against, and the target names the caller prefetches before
/// [`unresolved_references`].
pub struct Scan {
    pub root: String,
    pub refs: Vec<ThymeleafReference>,
    pub names: Vec<String>,
}

/// The scan gate of unresolvedThymeleafReferences (references.ts:196-215):
/// `path` must sit under `src/main/resources/templates`, the text must
/// carry template/fragment candidates outside comments, and the application
/// config must keep Spring Boot's default resolution (`spring.thymeleaf.prefix`/
/// `suffix` unset). None means the inspection stays quiet.
pub fn scan(path: &str, text: &str, properties: &str, yaml: &[String]) -> Option<Scan> {
    let spring = path.rfind(SPRING_TEMPLATES)?;
    let root = path[..spring + SPRING_TEMPLATES.len() - 1].to_string();
    let candidates: Vec<ThymeleafReference> = thymeleaf_references(text, true)
        .into_iter()
        .filter(|r| !matches!(r, ThymeleafReference::Message { .. }))
        .collect();
    if candidates.is_empty() || custom_template_location(properties, yaml) {
        return None;
    }
    let spans = comments(text);
    let refs: Vec<ThymeleafReference> = candidates
        .into_iter()
        .filter(|r| {
            r.template() != "_"
                && !r.template().split('/').any(|s| s == "." || s == "..")
                && !spans.iter().any(|s| s.start <= r.span().start && r.span().start < s.end)
        })
        .collect();
    let mut names: Vec<String> = refs.iter().map(|r| r.template().to_string()).filter(|n| !n.is_empty()).collect();
    names.sort();
    names.dedup();
    Some(Scan { root, refs, names })
}

/// The unresolved half (references.ts:216-226): a candidate naming no file
/// warns as a missing template (only in the project's own templates folder,
/// `own_module`), one whose template exists warns when the fragment is not
/// defined there. `bodies` carries each target's prefetched text, `None`
/// when the file does not exist (the TS `read` callback, index.ts:34-40);
/// the edited template itself is checked against its unsaved text.
pub fn unresolved_references(
    path: &str,
    text: &str,
    scan: Scan,
    own_module: bool,
    bodies: &std::collections::HashMap<String, Option<String>>,
) -> Vec<ThymeleafReference> {
    let mut bodies = bodies.clone();
    for name in &scan.names {
        // The edited template itself is checked against its unsaved text
        // (references.ts:219-220), the others against the prefetch.
        let target = template_path(&scan.root, name);
        let body = if target == path { Some(text.to_string()) } else { bodies.get(name).cloned().flatten() };
        bodies.insert(name.clone(), body);
    }
    bodies.insert(String::new(), Some(text.to_string()));
    scan.refs
        .into_iter()
        .filter(|r| match bodies.get(r.template()) {
            Some(None) => matches!(r, ThymeleafReference::Template { .. }) && own_module,
            Some(Some(body)) => match r {
                ThymeleafReference::Fragment { fragment, .. } => !defines_fragment(body, fragment),
                _ => false,
            },
            None => false,
        })
        .collect()
}

/// The unresolved references as diagnostics (index.ts:111-124): warning
/// severity, the TS messages, source "Thymeleaf".
pub fn diagnostics(
    text: &str,
    refs: &[ThymeleafReference],
    message: &dyn Fn(&str, &[(&str, &str)]) -> String,
) -> Vec<Diagnostic> {
    refs.iter()
        .filter_map(|r| {
            let (key, param, param_name) = match r {
                ThymeleafReference::Template { template, .. } => {
                    ("Cannot resolve template '{template}'", template.as_str(), "template")
                }
                ThymeleafReference::Fragment { fragment, .. } => {
                    ("Cannot resolve fragment '{fragment}'", fragment.as_str(), "fragment")
                }
                // Message references never reach unresolved (index.ts:114
                // filters them out upstream).
                ThymeleafReference::Message { .. } => return None,
            };
            Some(Diagnostic {
                range: byte_span_to_pos(text, r.span().start, r.span().end),
                severity: Severity::Warning,
                message: message(key, &[(param_name, param)]),
                source: Some("Thymeleaf".into()),
                server: None,
                code: None,
                unnecessary: false,
                deprecated: false,
            })
        })
        .collect()
}

/// Byte span -> Pos range, 0-based lines, UTF-16 columns (ide-core text
/// semantics; the diagnostic pipeline's coordinate rule).
fn byte_span_to_pos(text: &str, from: usize, to: usize) -> Range {
    let at = |offset: usize| {
        let mut line = 0u32;
        let mut col = 0u32;
        for (i, ch) in text.char_indices() {
            if i >= offset {
                break;
            }
            if ch == '\n' {
                line += 1;
                col = 0;
            } else {
                col += ch.len_utf16() as u32;
            }
        }
        Pos::new(line, col)
    };
    Range::new(at(from), at(to))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<String> {
        thymeleaf_references(text, false)
            .iter()
            .map(|r| match r {
                ThymeleafReference::Template { template, .. } => format!("t:{template}"),
                ThymeleafReference::Fragment { template, fragment, .. } => format!("f:{template}:{fragment}"),
                ThymeleafReference::Message { key, .. } => format!("m:{key}"),
            })
            .collect()
    }

    #[test]
    fn scan_reads_fragment_and_message_references() {
        assert_eq!(
            kinds(r#"<a th:replace="~{fragments/nav :: menu}">x</a>"#),
            vec!["t:fragments/nav".to_string(), "f:fragments/nav:menu".to_string()]
        );
        assert_eq!(
            kinds(r#"<a th:insert="fragments/nav :: menu">x</a>"#),
            vec!["t:fragments/nav".to_string(), "f:fragments/nav:menu".to_string()]
        );
        assert_eq!(kinds("<p>[[#{home.title}]]</p>"), vec!["m:home.title".to_string()]);
        // A `?:` fallback drops with skipFallbacks (references.ts:65).
        assert!(thymeleaf_references(r#"<a th:replace="~{frag :: m} ?: x">y</a>"#, true).is_empty());
        assert_eq!(kinds(r#"<a th:replace="~{frag :: m} ?: x">y</a>"#).len(), 2);
    }

    #[test]
    fn template_and_fragment_names_validate() {
        // TEMPLATE_NAME (references.ts:16).
        assert!(template_name_ok("fragments/nav.html"));
        assert!(!template_name_ok(""));
        assert!(!template_name_ok("a b"));
    }

    #[test]
    fn fragment_definition_finds_th_fragment_then_id() {
        // fragmentDefinition (references.ts:86): th:fragment wins, id next.
        let text = r#"<footer id="nav" th:fragment="menu"></footer>"#;
        assert_eq!(fragment_definition(text, "menu").map(|at| &text[at..at + 4]), Some("menu"));
        let id_only = r#"<footer id="nav"></footer>"#;
        assert_eq!(fragment_definition(id_only, "nav").map(|at| &id_only[at..at + 3]), Some("nav"));
        assert_eq!(fragment_definition(id_only, "missing"), None);
    }

    #[test]
    fn template_path_adds_html_only_without_recognized_extension() {
        // templatePath (references.ts:163).
        assert_eq!(template_path("/r/templates", "nav"), "/r/templates/nav.html");
        assert_eq!(template_path("/r/templates", "nav.xml"), "/r/templates/nav.xml");
    }

    #[test]
    fn custom_template_location_reads_properties_and_yaml() {
        // customTemplateLocation (references.ts:170): flat, nested YAML,
        // unrelated settings stay off (references.test.ts:147-148).
        assert!(custom_template_location("spring.thymeleaf.prefix=classpath:/views/", &[]));
        assert!(custom_template_location("", &["spring.thymeleaf:\n  prefix: classpath:/views/".to_string()]));
        assert!(!custom_template_location(
            "",
            &["acme:\n  thymeleaf: # private settings\n    prefix: local".to_string()]
        ));
        assert!(!custom_template_location("", &["acme:\n  spring.thymeleaf.prefix: local".to_string()]));
    }

    #[test]
    fn unresolved_reports_missing_template_and_missing_fragment() {
        // references.test.ts:183: a missing template warns in the project's
        // own templates folder; a present template lacking the fragment
        // warns on the fragment.
        let path = "/p/src/main/resources/templates/index.html";
        let text = r#"<a th:replace="~{missing :: m}"></a><b th:replace="~{nav :: absent}"></b>"#;
        let bodies: std::collections::HashMap<String, Option<String>> =
            [("nav".to_string(), Some(r#"<nav th:fragment="m"></nav>"#.to_string()))].into();
        let scan = crate::editor::thymeleaf::scan(path, text, "", &[]).unwrap();
        let refs = unresolved_references(path, text, scan, true, &bodies);
        let kinds: Vec<&str> = refs
            .iter()
            .map(|r| match r {
                ThymeleafReference::Template { .. } => "t",
                ThymeleafReference::Fragment { .. } => "f",
                _ => "m",
            })
            .collect();
        assert_eq!(kinds, vec!["t", "f"]);
        // A nested module (ownModule false) stays quiet on missing templates.
        let scan = crate::editor::thymeleaf::scan(path, text, "", &[]).unwrap();
        let nested = unresolved_references(path, text, scan, false, &bodies);
        assert_eq!(nested.len(), 1);
    }

    #[test]
    fn spans_point_at_the_named_reference() {
        // The from/to of a reference name the template and fragment words,
        // byte offsets into the document.
        let text = r#"<a th:replace="~{fragments/nav :: menu}">x</a>"#;
        let refs = thymeleaf_references(text, false);
        let template = refs
            .iter()
            .find_map(|r| match r {
                ThymeleafReference::Template { from, to, .. } => Some((*from, *to)),
                _ => None,
            })
            .unwrap();
        assert_eq!(&text[template.0..template.1], "fragments/nav");
        let fragment = refs
            .iter()
            .find_map(|r| match r {
                ThymeleafReference::Fragment { from, to, .. } => Some((*from, *to)),
                _ => None,
            })
            .unwrap();
        assert_eq!(&text[fragment.0..fragment.1], "menu");
    }

    #[test]
    fn diagnostics_carry_ts_messages_and_warning_severity() {
        let text = r#"<a th:replace="~{missing :: m}"></a>"#;
        let path = "/p/src/main/resources/templates/index.html";
        let scan = crate::editor::thymeleaf::scan(path, text, "", &[]).unwrap();
        let refs = unresolved_references(path, text, scan, true, &std::collections::HashMap::new());
        let items = diagnostics(text, &refs, &|key, params| {
            assert_eq!(key, "Cannot resolve template '{template}'");
            assert_eq!(params[0].1, "missing");
            "msg".to_string()
        });
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].severity, Severity::Warning);
        assert_eq!(items[0].message, "msg");
        assert_eq!(items[0].source.as_deref(), Some("Thymeleaf"));
    }
}
