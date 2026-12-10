//! jinja.templateNames (jinja/index.ts:20 + templates.ts), the goto half:
//! cmd+b on a template name inside a Jinja2 `extends` / `include` / `import` /
//! `from` tag, or a Flask / FastAPI / Django rendering call, resolves against
//! the project's `templates` folders through `find_files` and navigates.
//! The pane's request_goto_definition (mod.rs) asks this first, ahead of the
//! language server, like the pytest fixture hook.
//!
//! The completion half (templateCompletionExtension, templates.ts:132) stays
//! a gap: the port's completion is the kit's single LSP provider per document
//! (editor/completion.rs:314 installs one, no contributor seam for a
//! frontend-provided source).

use ide_core::Location;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::{Host, ops::nav};

/// How far back a tag or call may begin before its string (templates.ts:14).
const LOOKBACK: usize = 400;
/// More files than this under `templates` folders are not offered
/// (templates.ts:16 LIMIT).
const LIMIT: u32 = 5000;
/// Installed packages' folders the loaders never see (templates.ts:85).
const EXCLUDED: [&str; 4] = ["site-packages", "node_modules", ".venv", "venv"];

/// isTemplateSource (templates.ts:24): jinja, jinja-html and python files.
pub fn is_template_source(language: &str) -> bool {
    matches!(language, "jinja" | "jinja-html" | "python")
}

/// namesTemplate (templates.ts:28-29): whether the string opening right
/// after `before` names a template. Python gates on CALL, jinja on a tag
/// head. CALL has no direct port (backreferences), so both arms are small
/// structural scans over the same shapes the TS regexes accept.
fn names_template(language: &str, before: &str) -> bool {
    let window = &before[before.len().saturating_sub(LOOKBACK)..];
    if language == "python" {
        return is_call(window);
    }
    // `{%[-+]? KEYWORD ...` unterminated, the tail between the keyword and
    // the caret string being only what TAG allows: nothing, a list/paren
    // prefix of quoted elements, or anything up to an `else` (templates.ts:20).
    let Some(open) = window.rfind("{%") else { return false };
    if window[open..].contains("%}") {
        return false;
    }
    let head = window[open + 2..].trim_start();
    let head = head.strip_prefix('-').or_else(|| head.strip_prefix('+')).unwrap_or(head).trim_start();
    let (is_import, seg) = if let Some(rest) = head.strip_prefix("extends") {
        (false, rest)
    } else if let Some(rest) = head.strip_prefix("include") {
        (false, rest)
    } else if let Some(rest) = head.strip_prefix("import") {
        (true, rest)
    } else if let Some(rest) = head.strip_prefix("from") {
        (true, rest)
    } else {
        return false;
    };
    // import/from: only whitespace may follow before the string.
    if is_import {
        return seg.trim_start().is_empty();
    }
    let mut seg = seg.trim_start();
    if seg.is_empty() {
        return true;
    }
    // extends/include list prefix: `[`/`(` then quoted elements and commas.
    if seg.starts_with('[') || seg.starts_with('(') {
        seg = seg[1..].trim_start();
        loop {
            let quote = seg.chars().next().filter(|c| *c == '"' || *c == '\'');
            if let Some(quote) = quote {
                let Some(close) = seg[1..].find(quote) else { return false };
                if seg[1..1 + close].contains('\n') {
                    return false;
                }
                seg = seg[close + 2..].trim_start();
            }
            if seg.is_empty() {
                return true;
            }
            if seg.starts_with(',') {
                seg = seg[1..].trim_start();
                continue;
            }
            break;
        }
    }
    // The conditional's `else`: anything (no `%}` above) up to `else `.
    let bytes = seg.as_bytes();
    let mut i = 0usize;
    while let Some(found) = seg[i..].find("else") {
        let at = i + found;
        let before_ok = at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        let after = &seg[at + 4..];
        if before_ok && after.starts_with(char::is_whitespace) {
            return true;
        }
        i = at + 4;
    }
    false
}

/// CALL (templates.ts:21-22), the Python rendering-call heads, as a
/// structural scan: the TS regex leans on `\1`/`\2` backreferences for its
/// quoted list prefixes, which the plain regex crate does not support, so
/// the tail after each head is matched by walking it (whitespace, optional
/// `template_name`/`template_name_or_list` `=`, optional list prefix
/// of quoted elements and commas, then the string). Covers exactly the
/// cases the TS regex does, no more.
fn is_call(before: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let tail = |mut seg: &str| -> bool {
        seg = seg.trim_start();
        // `template_name` / `template_name_or_list` keyword argument.
        for keyword in ["template_name_or_list", "template_name"] {
            if let Some(rest) = seg.strip_prefix(keyword) {
                let rest = rest.trim_start();
                if let Some(after_eq) = rest.strip_prefix('=') {
                    seg = after_eq.trim_start();
                }
                break;
            }
        }
        // A list prefix of quoted elements: `["a.html", "b.html", `
        // (the TS `(?:\s*(["])...\1\s*,)*` - any element up to the unclosed
        // tail, commas between, newlines allowed as separators).
        if seg.starts_with('[') {
            seg = seg[1..].trim_start();
            loop {
                let quote = seg.chars().next().filter(|c| *c == '"' || *c == '\'');
                if let Some(quote) = quote {
                    let Some(close) = seg[1..].find(quote) else { return false };
                    if seg[1..1 + close].contains('\n') {
                        return false;
                    }
                    seg = seg[close + 2..].trim_start();
                }
                if seg.is_empty() {
                    return true;
                }
                if seg.starts_with(',') {
                    seg = seg[1..].trim_start();
                    continue;
                }
                break;
            }
        }
        seg.is_empty()
    };
    // `head(` anywhere in `before` (the TS regex is unanchored at the left,
    // `$` at the right), with the tail from the head to the end matching
    // exactly what TS allows. Not part of a longer word (`\b`, so a `.`
    // before it is fine).
    for head in [
        "render_template(",
        "stream_template(",
        "get_template(",
        "get_or_select_template(",
        "select_template(",
        "render_to_string(",
    ] {
        let mut from = 0;
        while let Some(rel) = before[from..].find(head) {
            let at = from + rel;
            from = at + 1;
            let char_before = before[..at].chars().next_back();
            if char_before.is_some_and(word) {
                continue;
            }
            if tail(&before[at + head.len()..]) {
                return true;
            }
        }
    }
    // `TemplateResponse(` (templates.ts:22 second alternative): `name=`
    // alone, `request,` then optionally `name=`, or `request=x, name=`.
    {
        let head = "TemplateResponse(";
        let mut from = 0;
        while let Some(rel) = before[from..].find(head) {
            let at = from + rel;
            from = at + 1;
            let char_before = before[..at].chars().next_back();
            if char_before.is_some_and(word) {
                continue;
            }
            let after = before[at + head.len()..].trim_start();
            if after.is_empty()
                || after.starts_with("name=")
                || after.strip_prefix("request").is_some_and(|r| {
                    let r = r.trim_start();
                    r.is_empty()
                        || r.starts_with(',')
                        || (r.starts_with('=') && {
                            let r = r[1..].trim_start();
                            let arg = r.chars().take_while(|c| word(*c)).count();
                            let r = r[arg..].trim_start();
                            r.starts_with(',') && r[1..].trim_start().starts_with("name=")
                        })
                })
            {
                return true;
            }
        }
    }
    // `render(` after a non-word char or `shortcuts.` (never `self.render`,
    // `prerender`): first argument then `template_name=` or a list
    // (templates.ts:22 third alternative).
    {
        let head = "render(";
        let mut from = 0;
        while let Some(rel) = before[from..].find(head) {
            let at = from + rel;
            from = at + 1;
            let char_before = before[..at].chars().next_back();
            let bounded = match char_before {
                // TS alternative `(?:^|[^\w.]|\bshortcuts\.)render\(`: `^`
                // allows the very start of the window.
                None => true,
                Some('.') => before[..at].ends_with("shortcuts."),
                Some(c) => !word(c),
            };
            if !bounded {
                continue;
            }
            let mut rest = before[at + head.len()..].trim_start();
            let first_len = rest.chars().take_while(|c| word(*c) || *c == '.').count();
            if first_len == 0 {
                continue;
            }
            rest = rest[first_len..].trim_start();
            if let Some(after_comma) = rest.strip_prefix(',') {
                if tail(after_comma.trim_start()) {
                    return true;
                }
            }
        }
    }
    // A bare `template_name =` (class attribute, `as_view` keyword).
    {
        let head = "template_name";
        let mut from = 0;
        while let Some(rel) = before[from..].find(head) {
            let at = from + rel;
            from = at + head.len();
            let char_before = before[..at].chars().next_back();
            if char_before.is_some_and(word) {
                continue;
            }
            let after = before[at + head.len()..].trim_start();
            if after.starts_with('=') {
                return true;
            }
        }
    }
    false
}

/// templateNameAt (templates.ts:31-46): the template name string around
/// `offset` of `text`, byte offsets. The line's quoted strings only.
pub fn template_name_at(language: &str, text: &str, offset: usize) -> Option<(String, usize, usize)> {
    let start = text[..offset].rfind('\n').map(|at| at + 1).unwrap_or(0);
    let end = text[offset..].find('\n').map(|at| offset + at).unwrap_or(text.len());
    let line = &text[start..end];
    let mut i = 0usize;
    while i < line.len() {
        let quote = match line.as_bytes().get(i) {
            Some(b'"') => '"',
            Some(b'\'') => '\'',
            _ => {
                i += 1;
                continue;
            }
        };
        let rest = &line[i + 1..];
        let Some(close) = rest.find(|c: char| c == quote || c == '\n') else {
            i += 1;
            continue;
        };
        let name = &rest[..close];
        let from = start + i + 1;
        let to = from + name.len();
        if offset >= from && offset <= to && names_template(language, &text[..from - 1]) {
            return Some((name.to_string(), from, to));
        }
        i = from + close - start + 1;
    }
    None
}

/// templateName (templates.ts:51-54): the name a loader of its `templates`
/// folder knows the file at `path` by.
pub fn template_name(path: &str) -> Option<String> {
    let at = path.rfind("/templates/")?;
    Some(path[at + "/templates/".len()..].to_string())
}

/// resolveTemplate (templates.ts:60-75): the files `name` means from the
/// file at `from`: the one in its own `templates` folder first, else the
/// closest folders'.
pub fn resolve_template(name: &str, from: &str, files: &[String]) -> Vec<String> {
    if name.is_empty() || name.starts_with('/') || name.split('/').any(|s| s == "..") {
        return Vec::new();
    }
    let suffix = format!("/templates/{name}");
    let found: Vec<&String> = files.iter().filter(|f| f.ends_with(&suffix)).collect();
    let folder = |path: &str| path[..path.rfind('/').unwrap_or(0)].to_string();
    let own = from.rfind("/templates/").map(|at| format!("{}/templates/{name}", &from[..at]));
    if let Some(own) = own.as_ref().filter(|own| found.iter().any(|f| f.as_str() == own.as_str())) {
        return vec![own.clone()];
    }
    let dirs: Vec<String> = folder(from).split('/').map(|s| s.to_string()).collect();
    let shared = |path: &str| {
        let other: Vec<&str> = path.split('/').collect();
        dirs.iter().zip(other.iter()).take_while(|(a, b)| a.as_str() == **b).count()
    };
    let best = found.iter().map(|f| shared(f)).max().unwrap_or(0);
    found.into_iter().filter(|f| shared(f) == best).cloned().collect()
}

/// templateFiles (templates.ts:80-91): every file under a `templates`
/// folder of the project, installed packages left out. Nothing found (the
/// index may still be building) answers empty, and the caller asks again
/// next time; the TS cache/invalidations stay out (each goto reads fresh).
pub async fn template_files(host: &Host) -> Vec<String> {
    let Ok(matches) = nav::find_files(host, WindowRegistry::MAIN, "templates/".to_string(), LIMIT).await else {
        return Vec::new();
    };
    matches
        .iter()
        .map(|m| m.path.to_string_lossy().to_string())
        .filter(|p| p.contains("/templates/") && !EXCLUDED.iter().any(|e| p.contains(&format!("/{e}/"))))
        .collect()
}

/// templateNavigation (templates.ts:98-112): the targets a caret's template
/// name resolves to. Zero targets means no match: the plain language-server
/// goto stays in charge.
pub async fn jinja_template_targets(
    host: &Host,
    language: &str,
    path: &str,
    text: &str,
    offset: usize,
) -> Option<Vec<Location>> {
    let (name, _from, _to) = template_name_at(language, text, offset)?;
    let files = template_files(host).await;
    let targets = resolve_template(&name, path, &files)
        .into_iter()
        .map(|target| Location {
            path: target.clone().into(),
            range: ide_core::Range::new(ide_core::Pos::new(0, 0), ide_core::Pos::new(0, 0)),
            uri: None,
        })
        .collect::<Vec<_>>();
    (!targets.is_empty()).then_some(targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` marks the caret inside the string (templates.test.ts:15).
    fn at(language: &str, marked: &str) -> Option<String> {
        let caret = marked.find('|').unwrap();
        template_name_at(language, &marked.replace('|', ""), caret).map(|(name, ..)| name)
    }

    #[test]
    fn reads_the_tag_forms() {
        // templates.test.ts:19-28: extends, include with a list and a
        // conditional's else, import, from.
        for text in [
            r#"{% extends "ba|se.html" %}"#,
            r#"{%- extends 'ba|se.html' -%}"#,
            r#"{% include "ba|se.html" ignore missing %}"#,
            r#"{% include ["a.html", "ba|se.html"] %}"#,
            r#"{% include narrow if small else "ba|se.html" %}"#,
            r#"{% import "ba|se.html" as forms %}"#,
            r#"{% from "ba|se.html" import field %}"#,
            "{% include [\n  \"a.html\",\n  \"ba|se.html\",\n] %}",
        ] {
            assert_eq!(at("jinja-html", text).as_deref(), Some("base.html"), "{text}");
        }
    }

    #[test]
    fn reads_the_call_forms() {
        // templates.test.ts:30-47: the Flask / FastAPI / Django call heads.
        for text in [
            r#"render_template("ba|se.html", title="x")"#,
            "flask.render_template(\n    'ba|se.html',\n)",
            r#"stream_template("ba|se.html")"#,
            r#"render_template(["a.html", "ba|se.html"])"#,
            r#"env.get_template("ba|se.html")"#,
            r#"templates.TemplateResponse("ba|se.html", {"request": request})"#,
            r#"templates.TemplateResponse(request, "ba|se.html")"#,
            r#"templates.TemplateResponse(request=request, name="ba|se.html")"#,
            r#"return render(request, "ba|se.html", {"products": products})"#,
            r#"shortcuts.render(self.request, template_name="ba|se.html")"#,
            r#"django.shortcuts.render(request, "ba|se.html")"#,
            r#"render(request, ["a.html", "ba|se.html"])"#,
            r#"render_to_string("ba|se.html", {"order": order})"#,
            r#"loader.render_to_string(template_name="ba|se.html")"#,
            "class ProductList(ListView):\n    template_name = \"ba|se.html\"",
            r#"path("", TemplateView.as_view(template_name="ba|se.html"))"#,
        ] {
            assert_eq!(at("python", text).as_deref(), Some("base.html"), "{text}");
        }
    }

    #[test]
    fn leaves_other_strings_alone() {
        // templates.test.ts:49-63.
        for (language, text) in [
            ("jinja-html", r#"<a href="ba|se.html">"#),
            ("jinja-html", r#"{{ "ba|se.html" }}"#),
            ("jinja-html", r#"{% set page = "ba|se.html" %}"#),
            ("jinja-html", r#"{% include "a.html" if kind == "ba|se.html" %}"#),
            ("jinja-html", r#"{% extends "a.html" %} <p title="ba|se.html">"#),
            ("jinja-html", r#"{% from "a.html" import "ba|se.html" %}"#),
            ("python", r#"render_template("a.html", title="ba|se.html")"#),
            ("python", r#"my_render_template("ba|se.html")"#),
            ("python", r#"print("ba|se.html")"#),
            ("python", r#"render("ba|se.html")"#),
            ("python", r#"render(request, "a.html", {"page": "ba|se.html"})"#),
            ("python", r#"self.render(request, "ba|se.html")"#),
            ("python", r#"prerender(request, "ba|se.html")"#),
        ] {
            assert_eq!(at(language, text), None, "{language} {text}");
        }
    }

    #[test]
    fn resolves_own_folder_first_then_closest() {
        // templates.test.ts:65-82.
        let files = [
            "/p/app/templates/base.html".to_string(),
            "/p/app/templates/shop/item.html".to_string(),
            "/p/app/shop/templates/base.html".to_string(),
            "/p/other/templates/base.html".to_string(),
            "/p/other/templates/only.html".to_string(),
        ];
        assert_eq!(resolve_template("base.html", "/p/app/templates/shop/item.html", &files), vec![files[0].clone()]);
        assert_eq!(resolve_template("base.html", "/p/app/shop/templates/x.html", &files), vec![files[2].clone()]);
        assert_eq!(resolve_template("base.html", "/p/other/views.py", &files), vec![files[3].clone()]);
        assert_eq!(resolve_template("base.html", "/p/app/views.py", &files), vec![files[0].clone(), files[2].clone()]);
        assert_eq!(resolve_template("only.html", "/p/app/views.py", &files), vec![files[4].clone()]);
        assert_eq!(resolve_template("shop/item.html", "/p/app/views.py", &files), vec![files[1].clone()]);
        for name in ["", "item.html", "/base.html", "../templates/base.html", "missing.html"] {
            assert!(resolve_template(name, "/p/app/views.py", &files).is_empty(), "{name}");
        }
    }

    #[test]
    fn template_name_strips_the_templates_folder() {
        assert_eq!(template_name("/p/app/templates/shop/item.html").as_deref(), Some("shop/item.html"));
        assert_eq!(template_name("/p/app/views.py"), None);
    }
}
