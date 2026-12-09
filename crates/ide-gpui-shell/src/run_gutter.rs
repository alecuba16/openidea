//! Run-gutter family: the port of the TS run gutter slice
//! (src/features/run/runGutter.ts + targets.ts). Runnable targets are
//! detected with cheap per-line regexes - `fn main`, `#[test]` functions,
//! `mod tests` suites, JS/TS test blocks, Python/PHP/Ruby test
//! declarations - and painted as gutter run icons (no code lenses, the
//! TS module's own header rule). Click asks the shell to run the target,
//! the right-click opens the Run/Debug popup, both through
//! EditorPaneEvent like every other gutter gesture (npmGutter's shape).
//!
//! The same detection feeds the runContext/debugContext/modifyContext
//! resolver (contextRun.ts): the active file's innermost target at the
//! caret maps to the project's matching run configuration template
//! (producers.ts produceContextChoices' first match wins; several match
//! equally -> the choice popup, choiceItems).

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use std::cell::RefCell;
use std::rc::Rc;

/// Above this size detection is skipped (targets.ts MAX_SCAN: generated
/// and minified files never carry honest declarations).
pub const MAX_SCAN: usize = 400_000;

/// The target kinds (targets.ts TargetKind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Main,
    Test,
    Suite,
    /// Go `//go:generate` lines (runGutter.ts "Run Go Generate").
    Generate,
}

/// One runnable declaration (targets.ts RunTarget, the fields the port
/// reads; JVM binary names and inherited-main resolution stay unported).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunTarget {
    /// 0-based declaration line.
    pub line: usize,
    pub kind: TargetKind,
    /// Display name (`adds_numbers`, `math > adds`).
    pub name: String,
}

/// The languages with gutter targets (targets.ts targetLanguage plus the
/// C family runGutter.ts adds for the hasGutterTargets test).
pub fn target_language(path: &str) -> Option<&'static str> {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".cs") {
        Some("csharp")
    } else if p.ends_with(".rs") {
        Some("rust")
    } else if p.ends_with(".js")
        || p.ends_with(".cjs")
        || p.ends_with(".mjs")
        || p.ends_with(".jsx")
        || p.ends_with(".ts")
        || p.ends_with(".cts")
        || p.ends_with(".mts")
        || p.ends_with(".tsx")
    {
        Some("js")
    } else if p.ends_with(".py") {
        Some("python")
    } else if p.ends_with(".php") {
        Some("php")
    } else if p.ends_with(".go") {
        Some("go")
    } else if p.ends_with(".java")
        || p.ends_with(".kt")
        || p.ends_with(".kts")
        || p.ends_with(".scala")
        || p.ends_with(".groovy")
    {
        Some("jvm")
    } else if p.ends_with(".rb") {
        Some("ruby")
    } else {
        None
    }
}

/// runGutter.ts hasGutterTargets: the gutter languages plus C/C++/Zig/Swift.
pub fn has_gutter_targets(path: &str) -> bool {
    target_language(path).is_some()
        || path.ends_with(".c")
        || path.ends_with(".cpp")
        || path.ends_with(".cc")
        || path.ends_with(".cxx")
        || path.ends_with(".zig")
        || path.ends_with(".swift")
}

fn code_only(line: &str) -> String {
    let no_comment = match line.find("//") {
        Some(i) => &line[..i],
        None => line,
    };
    let mut out = String::with_capacity(no_comment.len());
    let mut chars = no_comment.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            out.push('"');
            let mut escaped = false;
            for d in chars.by_ref() {
                if escaped {
                    escaped = false;
                } else if d == '\\' {
                    escaped = true;
                } else if d == '"' {
                    out.push('"');
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// One line's leading whitespace width, tabs counted as 4 (targets.ts).
fn line_indent(line: &str) -> usize {
    let mut w = 0;
    for c in line.chars() {
        match c {
            ' ' => w += 1,
            '\t' => w += 4,
            _ => break,
        }
    }
    w
}

/// A `fn name` / `mod name {` declaration a regex found on a line.
struct Decl<'a> {
    kind: &'static str,
    name: &'a str,
}

/// `fn name(` with pub/async/unsafe prefixes, the TS rustTargets regex.
fn rust_fn_or_mod(trimmed: &str) -> Option<Decl<'_>> {
    let rest = trimmed
        .strip_prefix("pub")
        .map(|r| r.strip_prefix('(').map(|r| r.split_once(')').map(|(_, r)| r).unwrap_or(r)).unwrap_or(r))
        .unwrap_or(trimmed)
        .trim_start();
    let rest = rest.strip_prefix("async").unwrap_or(rest).trim_start();
    let rest = rest.strip_prefix("unsafe").unwrap_or(rest).trim_start();
    if let Some(name) = rest.strip_prefix("fn ") {
        return Some(Decl {
            kind: "fn",
            name: name.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or(""),
        });
    }
    if let Some(rest) = rest.strip_prefix("mod ") {
        let name = rest.trim_start();
        return Some(Decl {
            kind: "mod",
            name: name.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or(""),
        });
    }
    None
}

/// Rust targets (targets.ts rustTargets): `#[test]` fns, `#[cfg(test)]`
/// / `tests` mod suites, `fn main` in main/bin/examples files; the
/// module-path bookkeeping only feeds names the port shows as-is.
fn rust_targets(lines: &[&str], rel_path: &str) -> Vec<RunTarget> {
    let mut out = Vec::new();
    let mut mods: Vec<(String, i32)> = Vec::new();
    let mut depth: i32 = 0;
    let mut pending_test = false;
    let mut pending_cfg_test = false;
    let main_file = rel_path.contains("src/main.rs")
        || rel_path.contains("src/bin/")
        || (rel_path.contains("examples/") && rel_path.ends_with(".rs"));
    for (i, raw) in lines.iter().enumerate() {
        let line = code_only(raw);
        let trimmed = line.trim();
        if trimmed.starts_with("#[test")
            || trimmed.starts_with("#[tokio")
            || trimmed.starts_with("#[async_std")
            || trimmed.starts_with("#[actix_rt")
            || trimmed.starts_with("#[rstest")
            || trimmed.starts_with("#[test_case")
        {
            pending_test = true;
        }
        if trimmed.starts_with("#[cfg(test)]") {
            pending_cfg_test = true;
        }
        let decl = rust_fn_or_mod(trimmed);
        if let Some(decl) = decl {
            match decl.kind {
                "fn" => {
                    if pending_test {
                        out.push(RunTarget { line: i, kind: TargetKind::Test, name: decl.name.to_string() });
                    } else if decl.name == "main" && depth == 0 && main_file {
                        out.push(RunTarget { line: i, kind: TargetKind::Main, name: "main".into() });
                    }
                    pending_test = false;
                    pending_cfg_test = false;
                }
                _ => {
                    if pending_cfg_test || decl.name == "tests" {
                        out.push(RunTarget { line: i, kind: TargetKind::Suite, name: decl.name.to_string() });
                    }
                    mods.push((decl.name.to_string(), depth));
                    pending_test = false;
                    pending_cfg_test = false;
                }
            }
        } else if !trimmed.is_empty()
            && !trimmed.starts_with("#[")
            && !trimmed.starts_with("//")
            && !trimmed.starts_with("///")
            && !trimmed.starts_with('#')
        {
            pending_test = false;
        }
        for ch in line.chars() {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                while mods.last().is_some_and(|(_, d)| *d >= depth) {
                    mods.pop();
                }
            }
        }
    }
    // A suite that contains no tests is noise (targets.ts's filter).
    let suites_with_tests: Vec<usize> = out
        .iter()
        .filter(|t| t.kind == TargetKind::Suite)
        .filter(|t| out.iter().any(|o| o.kind == TargetKind::Test && o.line > t.line))
        .map(|t| t.line)
        .collect();
    out.retain(|t| t.kind != TargetKind::Suite || suites_with_tests.contains(&t.line));
    out
}

/// JS/TS test blocks (targets.ts jsTargets over JS_RE): describe/test/
/// it/suite/context chains with `.only`/`.skip` modifiers and `.each`.
fn js_targets(lines: &[&str]) -> Vec<RunTarget> {
    let mut out = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let rest = {
            let mut found = None;
            for head in [
                "test.describe",
                "describe",
                "fdescribe",
                "xdescribe",
                "test",
                "fit",
                "xit",
                "it",
                "specify",
                "suite",
                "context",
            ] {
                if let Some(after) = trimmed.strip_prefix(head)
                    && (after.starts_with('.') || after.starts_with('('))
                {
                    found = Some((head, after));
                    break;
                }
            }
            found
        };
        let Some((head, mut after)) = rest else { continue };
        let suite = head.ends_with("describe") || head == "suite" || head == "context";
        while let Some(a) = after.strip_prefix('.') {
            if let Some((mod_, _)) = a.split_once('(').or_else(|| a.split_once('`'))
                && [
                    "only",
                    "skip",
                    "todo",
                    "concurrent",
                    "failing",
                    "sequential",
                    "fixme",
                    "fail",
                    "serial",
                    "parallel",
                    "each",
                ]
                .contains(&mod_.trim())
            {
                after = &a[mod_.trim().len()..];
                continue;
            }
            break;
        }
        let after = after.trim_start();
        // The name sits inside the call parens: describe(...), test.only(...).
        let after = after.strip_prefix('(').unwrap_or(after).trim_start();
        let quote = after.chars().next().filter(|c| *c == '\'' || *c == '"' || *c == '`');
        let Some(quote) = quote else { continue };
        let body = &after[1..];
        let Some(name) = body.split_once(quote).map(|(n, _)| n) else { continue };
        if name.is_empty() {
            continue;
        }
        let indent = line_indent(line);
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        let path: Vec<String> = stack.iter().map(|(_, n)| n.clone()).chain([name.to_string()]).collect();
        let display = path.join(" > ");
        out.push(RunTarget { line: i, kind: if suite { TargetKind::Suite } else { TargetKind::Test }, name: display });
        if suite {
            stack.push((indent, name.to_string()));
        }
    }
    out
}

/// Python targets (targets.ts pythonTargets): `Test*` / TestCase class
/// suites, `def test_*` methods inside test classes, the
/// `if __name__ == "__main__"` block's main.
fn python_targets(lines: &[&str]) -> Vec<RunTarget> {
    let mut out = Vec::new();
    let mut classes: Vec<(usize, bool)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line_indent(line);
        while classes.last().is_some_and(|(ci, _)| *ci >= indent) {
            classes.pop();
        }
        if let Some(rest) = trimmed.strip_prefix("class ") {
            let name = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
            let test = name.starts_with("Test") || trimmed.contains("TestCase");
            classes.push((indent, test));
            if test {
                out.push(RunTarget { line: i, kind: TargetKind::Suite, name: name.to_string() });
            }
        } else if let Some(rest) = trimmed.strip_prefix("async ").or(Some(trimmed)).and_then(|t| t.strip_prefix("def "))
        {
            let name = rest.split('(').next().unwrap_or("");
            if name.starts_with("test") && classes.iter().all(|(_, t)| *t) {
                out.push(RunTarget { line: i, kind: TargetKind::Test, name: name.to_string() });
            }
        } else if indent == 0 && trimmed.starts_with("if __name__ ==") {
            out.push(RunTarget { line: i, kind: TargetKind::Main, name: "main".into() });
        }
    }
    out
}

/// Go targets (runGutter.ts's go slice): `func TestX(t *testing.T)` tests
/// and `//go:generate` lines; `func main` keeps the Run icon.
pub fn go_targets(lines: &[&str]) -> Vec<RunTarget> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("func ") {
            let rest = rest.trim();
            if rest.starts_with("Test") && trimmed.contains("t *testing.T") {
                let name = rest.split('(').next().unwrap_or("");
                out.push(RunTarget { line: i, kind: TargetKind::Test, name: name.to_string() });
            } else if rest.starts_with("main") {
                out.push(RunTarget { line: i, kind: TargetKind::Main, name: "main".into() });
            }
        } else if trimmed.starts_with("//go:generate") {
            out.push(RunTarget { line: i, kind: TargetKind::Generate, name: "go:generate".into() });
        }
    }
    out
}

/// JVM line targets (targets.ts jvmTargets, the Scala/Groovy shape; the
/// Java/Kotlin parser scanJvmTargets stays a TS-side surface this round):
/// JUnit-annotated methods, a `fun main` / static `void main`.
fn jvm_targets(lines: &[&str]) -> Vec<RunTarget> {
    let mut out = Vec::new();
    let mut pending_test = false;
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("@Test")
            || trimmed.starts_with("@ParameterizedTest")
            || trimmed.starts_with("@RepeatedTest")
            || trimmed.starts_with("@TestFactory")
        {
            pending_test = true;
            if !trimmed.contains("fun ") && !trimmed.contains("void ") {
                continue;
            }
        }
        let method = if let Some((_, rest)) = trimmed.split_once("fun ") {
            rest.trim_start_matches('`')
                .split_once('`')
                .map(|(n, _)| n)
                .or_else(|| rest.split('(').next())
                .map(str::to_string)
        } else if let Some(rest) = trimmed.split_once("void ").map(|(_, r)| r) {
            rest.split('(').next().map(str::to_string)
        } else {
            None
        };
        if let Some(name) = method.filter(|n| !n.is_empty()) {
            if pending_test {
                out.push(RunTarget { line: i, kind: TargetKind::Test, name });
            } else if name == "main" {
                out.push(RunTarget { line: i, kind: TargetKind::Main, name: "main".into() });
            }
            pending_test = false;
        } else if !trimmed.is_empty() && !trimmed.starts_with('@') && !trimmed.starts_with("//") {
            pending_test = false;
        }
    }
    out
}

/// PHP targets (targets.ts phpTargets): `*Test`/TestCase classes and
/// their `test*` or `#[Test]`-marked methods.
fn php_targets(lines: &[&str]) -> Vec<RunTarget> {
    let mut out = Vec::new();
    let mut cls: Option<String> = None;
    let mut marked = false;
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed
            .strip_prefix("final ")
            .or(trimmed.strip_prefix("abstract "))
            .or(trimmed.strip_prefix("readonly "))
            .or(Some(trimmed))
            .and_then(|r| r.strip_prefix("class "))
        {
            let name = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
            let test = name.ends_with("Test") || name.ends_with("TestCase") || trimmed.contains("TestCase");
            cls = test.then(|| name.to_string());
            if let Some(c) = &cls {
                out.push(RunTarget { line: i, kind: TargetKind::Suite, name: c.clone() });
            }
            marked = false;
            continue;
        }
        let Some(c) = &cls else { continue };
        if trimmed.starts_with("#[Test") || trimmed.contains("@test") {
            marked = true;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("public ")
            .and_then(|r| r.strip_prefix("static "))
            .or(trimmed.strip_prefix("public "))
            .and_then(|r| r.strip_prefix("function "))
        {
            let name = rest.split('(').next().unwrap_or("");
            if (marked || name.starts_with("test")) && !name.is_empty() {
                out.push(RunTarget { line: i, kind: TargetKind::Test, name: format!("{c}::{name}") });
            }
            marked = false;
        }
    }
    out
}

/// Ruby targets (targets.ts rubyTargets): Minitest/Test::Unit test
/// classes and modules with `def test_*` methods.
fn ruby_targets(lines: &[&str]) -> Vec<RunTarget> {
    let mut out = Vec::new();
    let mut frames: Vec<(usize, String, bool)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line_indent(line);
        while frames.last().is_some_and(|(fi, _, _)| *fi >= indent) {
            frames.pop();
        }
        let decl =
            trimmed.strip_prefix("class ").map(|r| (r, true)).or(trimmed.strip_prefix("module ").map(|r| (r, false)));
        if let Some((rest, is_class)) = decl {
            let name = rest.split(|c: char| c.is_whitespace() || c == '<').next().unwrap_or("");
            let test = is_class
                && (name.ends_with("Test")
                    || name.ends_with("TestCase")
                    || name.ends_with("Spec")
                    || trimmed.contains("Test") && trimmed.contains('<'));
            let full =
                frames.iter().map(|(_, n, _)| n.clone()).chain([name.to_string()]).collect::<Vec<_>>().join("::");
            frames.push((indent, name.to_string(), test));
            out.push(RunTarget { line: i, kind: TargetKind::Suite, name: full });
            continue;
        }
        let Some((_, _, test)) = frames.last().map(|f| (f.0, f.1.clone(), f.2)) else { continue };
        if !test {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("def ") {
            let name =
                rest.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '?' && c != '!').next().unwrap_or("");
            if name.starts_with("test_") {
                let full = frames.iter().map(|(_, n, _)| n.clone()).collect::<Vec<_>>().join("::");
                out.push(RunTarget { line: i, kind: TargetKind::Test, name: format!("{full}#{name}") });
            }
        }
    }
    // A frame that holds no tests is noise (targets.ts's filter).
    let suites_with_tests: Vec<usize> = out
        .iter()
        .filter(|t| t.kind == TargetKind::Suite)
        .filter(|t| out.iter().any(|o| o.kind == TargetKind::Test && o.line > t.line))
        .map(|t| t.line)
        .collect();
    out.retain(|t| t.kind != TargetKind::Suite || suites_with_tests.contains(&t.line));
    out
}

/// Zig targets (targets.ts zigTargets): `pub fn main` and `test "name"`
/// blocks.
pub fn zig_targets(lines: &[&str]) -> Vec<RunTarget> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("pub fn main(") {
            out.push(RunTarget { line: i, kind: TargetKind::Main, name: "main".into() });
        } else if let Some(rest) = trimmed.strip_prefix("test ") {
            let name = rest.trim();
            let name = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')).unwrap_or(name);
            let name = name.trim_end_matches('{').trim();
            if !name.is_empty() {
                out.push(RunTarget { line: i, kind: TargetKind::Test, name: name.to_string() });
            }
        }
    }
    out
}

/// Swift targets (targets.ts swiftTargets, the `func test` slice):
/// `@Test` functions and `func test*()` in classes named after the file.
fn swift_targets(lines: &[&str], stem: &str) -> Vec<RunTarget> {
    let mut out = Vec::new();
    let mut pending_test = false;
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("@Test") {
            pending_test = true;
        }
        if let Some(rest) = trimmed.strip_prefix("func ") {
            let name = rest.split('(').next().unwrap_or("");
            if (pending_test || name.starts_with("test")) && !name.is_empty() {
                out.push(RunTarget { line: i, kind: TargetKind::Test, name: format!("{stem}.{name}") });
            }
            pending_test = false;
        } else if !trimmed.is_empty() && !trimmed.starts_with("@") && !trimmed.starts_with("//") {
            pending_test = false;
        }
    }
    out
}

/// C/C++ targets (runGutter.ts's C slice, a plain `int main(`): the
/// Run icon on the program's entry declaration.
fn c_targets(lines: &[&str]) -> Vec<RunTarget> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("int main("))
        .map(|(i, _)| RunTarget { line: i, kind: TargetKind::Main, name: "main".into() })
        .collect()
}

/// Run targets of a file (targets.ts detectRunTargets; the relative
/// path picks the language and the per-language file-name gates).
pub fn detect_run_targets(text: &str, rel_path: &str) -> Vec<RunTarget> {
    if text.len() > MAX_SCAN {
        return Vec::new();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let p = rel_path.to_ascii_lowercase();
    let stem = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let stem = stem.split('.').next().unwrap_or(stem).to_string();
    match target_language(rel_path) {
        Some("rust") => rust_targets(&lines, rel_path),
        Some("js") => {
            let test_file = p.ends_with(".test.js")
                || p.ends_with(".test.ts")
                || p.ends_with(".test.tsx")
                || p.ends_with(".test.jsx")
                || p.ends_with(".spec.js")
                || p.ends_with(".spec.ts")
                || p.ends_with(".spec.tsx")
                || p.ends_with(".spec.jsx")
                || p.ends_with(".cy.ts")
                || p.ends_with(".cy.tsx")
                || p.ends_with(".cy.js")
                || p.contains("/__tests__/")
                || p.contains("/test/");
            if test_file { js_targets(&lines) } else { Vec::new() }
        }
        Some("python") => {
            let test_file = p.ends_with("_test.py")
                || p.split('/').next_back().is_some_and(|f| f.starts_with("test_"))
                || p.contains("/tests/")
                || p.contains("/test/");
            python_targets(&lines).into_iter().filter(|t| t.kind == TargetKind::Main || test_file).collect()
        }
        Some("php") => {
            if p.ends_with("test.php") || p.contains("/tests/") || p.contains("/test/") {
                php_targets(&lines)
            } else {
                Vec::new()
            }
        }
        Some("go") => {
            go_targets(&lines).into_iter().filter(|t| t.kind != TargetKind::Test || p.ends_with("_test.go")).collect()
        }
        Some("jvm") => {
            if p.ends_with(".java") || p.ends_with(".kt") || p.ends_with(".kts") {
                jvm_targets(&lines)
            } else {
                Vec::new()
            }
        }
        Some("ruby") => {
            if p.contains("/test_") || p.ends_with("_test.rb") || p.contains("/tests/") || p.contains("/test/") {
                ruby_targets(&lines)
            } else {
                Vec::new()
            }
        }
        Some("csharp") => Vec::new(),
        _ => {
            if p.ends_with(".zig") {
                zig_targets(&lines)
            } else if p.ends_with(".swift") {
                swift_targets(&lines, &stem)
            } else if p.ends_with(".c") || p.ends_with(".cpp") || p.ends_with(".cc") || p.ends_with(".cxx") {
                c_targets(&lines)
            } else {
                Vec::new()
            }
        }
    }
}

/// runGutter.ts label: `Class.main()` for JVM mains, `main` for plain
/// ones, the target's name otherwise.
pub fn target_label(t: &RunTarget) -> String {
    t.name.clone()
}

/// runGutter.ts targetTitle: the marker tooltip's verb.
pub fn target_title(t: &RunTarget) -> &'static str {
    match t.kind {
        TargetKind::Generate => "Run Go Generate",
        TargetKind::Main => "Run",
        TargetKind::Suite => "Run tests",
        TargetKind::Test => "Run test",
    }
}

/// The innermost target at `line` (contextRun.ts's editorInput slice):
/// the last target whose declaration line is at or above the caret.
pub fn target_at(targets: &[RunTarget], line: usize) -> Option<&RunTarget> {
    targets.iter().filter(|t| t.line <= line).max_by_key(|t| t.line).or_else(|| targets.first())
}

/// One gutter mark: the target plus its 0-based buffer row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunGutterMark {
    pub row: usize,
    pub kind: TargetKind,
    pub name: String,
}

impl RunGutterMark {
    /// The pure half of the decoration: the run glyph on the target's row
    /// (runGutter.ts RunMarker, suite icons not distinguished this slice).
    pub fn decoration(&self, theme: &IslandsTheme) -> LineDecoration {
        LineDecoration::new(self.row).with_gutter_icon("icons/circle-play.svg", theme.success())
    }
}

/// The run-gutter provider (npmGutter's provider shape over the pane's
/// marks vector; the pane re-detects after every edit).
pub struct RunGutterLineDecorations {
    marks: Rc<RefCell<Vec<RunGutterMark>>>,
}

impl RunGutterLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<RunGutterMark>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for RunGutterLineDecorations {
    fn line_decorations(&self, rows: std::ops::Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        self.marks.borrow().iter().filter(|mark| rows.contains(&mark.row)).map(|mark| mark.decoration(theme)).collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// The marks the pane swaps in for a document (runGutter.ts's detector:
/// one pass, no debounce needed - the npm provider re-parses on edit too).
pub fn run_gutter_marks(text: &str, rel_path: &str) -> Vec<RunGutterMark> {
    if !has_gutter_targets(rel_path) {
        return Vec::new();
    }
    detect_run_targets(text, rel_path)
        .into_iter()
        .map(|t| RunGutterMark { row: t.line, kind: t.kind, name: target_label(&t) })
        .collect()
}

/// runContext.ts's configuration template for a target: the config kinds
/// whose family the file's language tests with, keyed like the TS
/// produceContextChoices' first choice. The name is the target's label
/// (choiceItems' `p.name`), the detail the template's kind chip.
pub fn context_config_template(path: &str, target: &RunTarget) -> Option<ide_run::RunConfig> {
    let p = path.to_ascii_lowercase();
    let (kind, command, args): (&str, &str, Vec<String>) = match target_language(path) {
        Some("rust") => ("cargo", "cargo", {
            let mut a = vec!["test".to_string()];
            if target.kind == TargetKind::Main {
                a = vec!["run".to_string()];
            }
            a
        }),
        Some("js") => ("npm", "npm", vec!["test".into()]),
        Some("python") => ("pytest", "pytest", Vec::new()),
        Some("php") => ("phpunit", "phpunit", Vec::new()),
        Some("go") => ("go", "go", {
            let mut a = vec!["test".to_string(), "./...".to_string()];
            if target.kind == TargetKind::Main {
                a = vec!["run".to_string(), ".".to_string()];
            }
            a
        }),
        Some("jvm") => ("maven", "mvn", vec!["test".into()]),
        Some("ruby") => ("ruby", "ruby", Vec::new()),
        _ if p.ends_with(".zig") => ("zig", "zig", vec!["build".into(), "test".into()]),
        _ if p.ends_with(".swift") => ("swift", "swift", vec!["test".into()]),
        _ => return None,
    };
    Some(ide_run::RunConfig {
        id: format!("context:target:{kind}:{}", target.name),
        name: target_label(target),
        kind: kind.into(),
        command: command.into(),
        args,
        cwd: None,
        env: BTreeMap::new(),
        detected: true,
        is_test: target.kind != TargetKind::Main,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    })
}

use std::collections::BTreeMap;

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(text: &str, path: &str) -> Vec<RunGutterMark> {
        run_gutter_marks(text, path)
    }

    #[test]
    fn rust_test_and_main_and_suite() {
        let text = "mod tests {\n    #[test]\n    fn adds() {}\n}\nfn main() {}\nfn helper() {}\n";
        let out = detect_run_targets(text, "src/main.rs");
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], RunTarget { line: 0, kind: TargetKind::Suite, name: "tests".into() });
        assert_eq!(out[1], RunTarget { line: 2, kind: TargetKind::Test, name: "adds".into() });
        assert_eq!(out[2], RunTarget { line: 4, kind: TargetKind::Main, name: "main".into() });
    }

    #[test]
    fn rust_ignored_test_macro() {
        let text = "#[test]\nfn a() {}\n#[tokio::test]\nasync fn b() {}\n";
        let out = detect_run_targets(text, "src/lib.rs");
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|t| t.kind == TargetKind::Test));
    }

    #[test]
    fn rust_lib_has_no_main_target() {
        let out = detect_run_targets("fn main() {}\n", "src/lib.rs");
        assert!(out.is_empty(), "main outside bin paths stays unpainted");
    }

    #[test]
    fn js_describe_chain() {
        let text = "describe('math', () => {\n  it('adds', () => {});\n  test.only('subs', () => {});\n});\n";
        let out = detect_run_targets(text, "src/math.test.ts");
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].name, "math");
        assert_eq!(out[1].name, "math > adds");
        assert_eq!(out[2].name, "math > subs");
        assert_eq!(out[0].kind, TargetKind::Suite);
    }

    #[test]
    fn js_non_test_file_has_no_targets() {
        assert!(detect_run_targets("test('a', () => {})\n", "src/app.ts").is_empty());
    }

    #[test]
    fn python_classes_and_main() {
        let text = "class TestMath:\n    def test_adds(self):\n        pass\n\ndef helper():\n    pass\n\nif __name__ == '__main__':\n    pass\n";
        let out = detect_run_targets(text, "tests/test_math.py");
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].name, "TestMath");
        assert_eq!(out[1].name, "test_adds");
        assert_eq!(out[2].kind, TargetKind::Main);
    }

    #[test]
    fn python_non_test_file_keeps_main_only() {
        let out = detect_run_targets("def test_a():\n    pass\n", "run.py");
        assert!(out.is_empty());
    }

    #[test]
    fn go_tests_and_generate() {
        let text = "func TestAdd(t *testing.T) {}\nfunc main() {}\n//go:generate stringer\n";
        let out = detect_run_targets(text, "main.go");
        // The test drops out of a non-_test.go file; main and generate stay.
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].kind, TargetKind::Main);
        assert_eq!(out[1].kind, TargetKind::Generate);
        let test_file = detect_run_targets(text, "main_test.go");
        assert_eq!(test_file[0].kind, TargetKind::Test);
    }

    #[test]
    fn jvm_kotlin_annotated_test() {
        let out = detect_run_targets("@Test\nfun `adds numbers`() {}\n", "CalcTest.kt");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "adds numbers");
    }

    #[test]
    fn php_test_class_and_methods() {
        let text = "class CalcTest extends TestCase {\n    public function testAdds() {}\n    public function helper() {}\n}\n";
        let out = detect_run_targets(text, "tests/CalcTest.php");
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].name, "CalcTest::testAdds");
    }

    #[test]
    fn ruby_minitest() {
        let text = "class CalcTest < Minitest::Test\n  def test_adds\n  end\nend\n";
        let out = detect_run_targets(text, "test/calc_test.rb");
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].name, "CalcTest#test_adds");
    }

    #[test]
    fn zig_and_c_and_swift() {
        assert_eq!(detect_run_targets("pub fn main() {}\ntest \"adds\" {}\n", "main.zig").len(), 2);
        assert_eq!(detect_run_targets("int main() { return 0; }\n", "main.c").len(), 1);
        assert_eq!(detect_run_targets("@Test\nfunc adds() {}\n", "CalcTest.swift").len(), 1);
    }

    #[test]
    fn marks_skip_oversized_and_unknown_files() {
        let big = "x".repeat(MAX_SCAN + 1);
        assert!(marks(&big, "a.rs").is_empty());
        assert!(marks("fn main() {}", "a.txt").is_empty());
    }

    #[test]
    fn target_at_picks_innermost() {
        let targets = vec![
            RunTarget { line: 0, kind: TargetKind::Suite, name: "s".into() },
            RunTarget { line: 2, kind: TargetKind::Test, name: "t".into() },
        ];
        assert_eq!(target_at(&targets, 1).unwrap().name, "s");
        assert_eq!(target_at(&targets, 5).unwrap().name, "t");
    }

    #[test]
    fn context_template_maps_language_and_kind() {
        let t = RunTarget { line: 0, kind: TargetKind::Test, name: "adds".into() };
        let cfg = context_config_template("src/lib.rs", &t).unwrap();
        assert_eq!(cfg.kind, "cargo");
        assert_eq!(cfg.args, ["test".to_string()]);
        assert!(cfg.is_test);
        let main = RunTarget { line: 0, kind: TargetKind::Main, name: "main".into() };
        let cfg = context_config_template("src/main.rs", &main).unwrap();
        assert_eq!(cfg.args, ["run".to_string()]);
        assert!(!cfg.is_test);
        assert!(context_config_template("readme.md", &t).is_none());
    }

    #[test]
    fn target_titles_follow_the_reference() {
        assert_eq!(target_title(&RunTarget { line: 0, kind: TargetKind::Main, name: "m".into() }), "Run");
        assert_eq!(target_title(&RunTarget { line: 0, kind: TargetKind::Suite, name: "s".into() }), "Run tests");
        assert_eq!(
            target_title(&RunTarget { line: 0, kind: TargetKind::Generate, name: "g".into() }),
            "Run Go Generate"
        );
    }
}
