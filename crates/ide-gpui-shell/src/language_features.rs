//! The activation surface of the seven small language-support features
//! (census BL23): cucumber, django, jinja, thymeleaf, jni, pytest and
//! rails. The TS reference is one `activate()` per feature
//! (`src/features/<name>/index.ts`); this module ports what each
//! registration does against the shell's existing surfaces and the
//! host's existing ops, with an honest gap named where the reference
//! needs a seam the port lacks.
//!
//! What is wired:
//! - pytest (pytest/index.ts): `request_goto_definition` on a Python
//!   document asks `nav_pytest_fixtures` first and jumps to the
//!   fixture's definition (the reference's registerNavigationProvider,
//!   index.ts:162); Find Usages on a `.py` document folds
//!   `nav_pytest_fixture_usages` into the tool window (index.ts:182);
//!   the Rename dialog on a Python caret renames through
//!   `nav_pytest_fixture_rename` and merges the language server's
//!   rename of the fixture's function on top (index.ts:124,
//!   mergeEdits + lspRename).
//! - django (django/index.ts:33): the `django.runManageTask` action
//!   gains its live body - locate the project's manage.py through
//!   `find_files_named`, notify "No manage.py in this project"
//!   without one, and open Run Anything prefilled with "manage.py "
//!   (index.ts:43-52).
//!
//! What the reference registers and this port has no seam for (the
//! per-feature gaps, named exactly):
//! - cucumber (index.ts:159): the `.feature` navigation provider, the
//!   undefined-steps check (`cucumber.undefinedSteps`, setFileDiagnostics
//!   + CUCUMBER_UNDEFINED_STEP_PRODUCER, index.ts:122) and the
//!     `cucumber.createStepDefinition` quick fix (index.ts:106) need a
//!     contributed navigation / diagnostics / intention seam; the
//!     port's goto path and diagnostics pipeline are host-owned single
//!     paths. The host has only the sources (`cucumber_sources`,
//!     ide-host ops/bdd.rs:82); nothing of steps.ts / stepIndex.ts
//!     exists host-side.
//! - django: `django.urlNames` / `django.lookups` completion extras
//!   (completion is the kit's LSP-driven provider, no contributor
//!   seam, editor/completion.rs:314), the `django.stubs` editor
//!   banner (editor/banner.rs carries only the large-file strips, no
//!   banner registry) and the `django.manage` Run Anything provider
//!   (the port's Run Anything has no provider registry,
//!   run_anything/mod.rs:9-12).
//! - jinja (index.ts:8): `jinja.templateNames` completion and the
//!   template navigation provider need the completion / navigation
//!   seams.
//! - thymeleaf (index.ts:149): `thymeleaf.unresolved` diagnostics and
//!   the fragment / message-bundle navigation need the diagnostics /
//!   navigation seams.
//! - jni (index.ts:100): `jni.navigation` is a CodeMirror language-data
//!   contributed definition plus a warm-up parse; the port's editor is
//!   gpui-kit's, no language-data seam.
//! - rails (index.ts:50): `registerRelatedProvider` (Navigate ›
//!   Related Symbol) and the routes navigation need a related-provider
//!   seam; navigate.relatedSymbol registers hidden-inert
//!   (actions/mod.rs:2785).

use ide_core::Location;
use ide_core::Pos;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::{Host, ops::nav};

/// pytest/index.ts:51 `where`: how a completion item shows the
/// fixture's file - below `site-packages/` for installed ones, else
/// project-relative. Pure.
pub fn pytest_where(path: &str, root: Option<&str>) -> String {
    if let Some(at) = path.rfind("/site-packages/") {
        return path[at + "/site-packages/".len()..].to_string();
    }
    match root {
        Some(root) if path.starts_with(&format!("{root}/")) => path[root.len() + 1..].to_string(),
        _ => path.to_string(),
    }
}

/// pytest/index.ts:90-100 `NAME` + `KEYWORDS`: a name a fixture may be
/// renamed to - an identifier that is not a keyword. Pure.
const PY_KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
    "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal",
    "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
];

pub fn valid_fixture_name(name: &str) -> bool {
    let identifier = !name.is_empty()
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    identifier && !PY_KEYWORDS.contains(&name)
}

/// pytest/index.ts:102 `sameRange`: two edits rename the same place
/// when their (UTF-16) ranges match. Pure.
fn same_range(a: &ide_core::TextEdit, b: &ide_core::TextEdit) -> bool {
    a.range.start == b.range.start && a.range.end == b.range.end
}

/// pytest/index.ts:112 `mergeEdits`: `own` with `other`'s text edits
/// added, one file edit per path - the fixture rename and the language
/// server's rename of the same function both rename the definition,
/// once. Pure.
pub fn merge_edits(own: ide_core::WorkspaceEdit, other: ide_core::WorkspaceEdit) -> ide_core::WorkspaceEdit {
    use ide_core::{FileEdit, WorkspaceEdit};
    let WorkspaceEdit { files: mut own_files, preconditions } = own;
    let mut preconditions = preconditions;
    for f in other.files {
        let FileEdit::Edit { path, edits, version } = f else { continue };
        let mine = own_files.iter_mut().find_map(|m| match m {
            FileEdit::Edit { path: p, edits, .. } if p == &path => Some(edits),
            _ => None,
        });
        match mine {
            Some(own) => {
                for e in edits {
                    if !own.iter().any(|m| same_range(m, &e)) {
                        own.push(e);
                    }
                }
            }
            None => own_files.push(FileEdit::Edit { path, edits, version }),
        }
    }
    preconditions.extend(other.preconditions);
    WorkspaceEdit { files: own_files, preconditions }
}

/// pytest/index.ts:162 registerNavigationProvider: the fixture the
/// caret names and the definition pytest uses for it. None when the
/// caret names no fixture (`at.reference`), or the fixture has no
/// definition (`request`, a fixture from a hook).
pub async fn pytest_fixture_definition(host: &Host, doc: ide_core::DocId, pos: Pos) -> Option<Location> {
    nav::nav_pytest_fixtures(host, WindowRegistry::MAIN, doc, pos).await.ok()?.reference?.definition
}

/// pytest/index.ts:182 registerUsageProvider: Find Usages of a
/// fixture, the `usages` Locations the tool window shows. None when
/// `pos` names no fixture, so the plain `lsp_references` search stays in
/// charge (the reference returns null the same way).
pub async fn pytest_fixture_usages(
    host: &Host,
    request: ide_core::RequestId,
    doc: ide_core::DocId,
    pos: Pos,
) -> Option<Vec<Location>> {
    nav::nav_pytest_fixture_usages(host, WindowRegistry::MAIN, doc, pos, request).await.ok()?.map(|found| found.usages)
}

/// pytest/index.ts:131 `navPytestFixtureTarget`: the fixture the caret
/// names, for Rename to decide what it renames before asking for the
/// new name.
pub async fn pytest_fixture_target(
    host: &Host,
    doc: ide_core::DocId,
    pos: Pos,
) -> Option<ide_host::ops::pytest_fixtures::PytestFixtureTarget> {
    nav::nav_pytest_fixture_target(host, WindowRegistry::MAIN, doc, pos).await.ok().flatten()
}

/// pytest/index.ts:134 `edit`: the fixture rename through
/// `nav_pytest_fixture_rename` - the clash the new name would produce,
/// else the edit. The merge with the language server's rename of the
/// fixture's function happens in the Rename dialog (main.rs's
/// rename-on-submit flow), through [`merge_edits`].
pub async fn pytest_fixture_rename(
    host: &Host,
    request: ide_core::RequestId,
    doc: ide_core::DocId,
    pos: Pos,
    new_name: &str,
) -> ide_core::IdeResult<ide_host::ops::pytest_fixtures::PytestFixtureRename> {
    nav::nav_pytest_fixture_rename(host, WindowRegistry::MAIN, doc, pos, new_name.to_string(), request).await
}

/// django/index.ts:43 `locateManage` through the index: the project's
/// `manage.py` files, the deepest one whose folder contains `near`,
/// else the shallowest (platform/django.ts pickManage). The INSTALLED
/// filter (site-packages, node_modules, virtualenvs) drops copies
/// inside installed packages. Pure over the listed paths.
pub fn pick_manage(paths: &[String], near: Option<&str>) -> Option<String> {
    let depth = |p: &str| p.matches('/').count();
    let own: Vec<&String> = paths
        .iter()
        .filter(|p| {
            !p.contains("/site-packages/")
                && !p.contains("/node_modules/")
                && !p.contains("/.venv/")
                && !p.contains("/venv/")
        })
        .collect();
    let containing: Vec<&String> = match near {
        Some(near) => own
            .iter()
            .copied()
            .filter(|p| {
                let dir = match p.rfind('/') {
                    Some(at) => &p[..=at],
                    None => p.as_str(),
                };
                near.starts_with(dir)
            })
            .collect(),
        None => Vec::new(),
    };
    let by_near = !containing.is_empty();
    let mut sorted = if by_near { containing } else { own };
    if sorted.is_empty() {
        return None;
    }
    if by_near {
        sorted.sort_by_key(|p| std::cmp::Reverse(depth(p)));
    } else {
        sorted.sort_by_key(|p| (depth(p), *p));
    }
    sorted.first().map(|p| (*p).clone())
}

/// django/index.ts:43-52: the action's probe - manage.py lookup through
/// `find_files_named` (platform/django.ts findManage over the index).
/// None when the project has no manage.py (or the index is still
/// building, when findFilesNamed answers nothing yet).
pub async fn find_manage(host: &Host, near: Option<&str>) -> Option<String> {
    let found = nav::find_files_named(host, WindowRegistry::MAIN, "manage.py".to_string()).await.ok()?;
    let paths: Vec<String> = found.iter().map(|p| p.display().to_string()).collect();
    pick_manage(&paths, near)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// pytest/index.test.ts's where cases: installed fixtures below
    /// site-packages, project files project-relative, outsiders as-is.
    #[test]
    fn where_shows_installed_below_site_packages() {
        assert_eq!(pytest_where("/usr/lib/python3/site-packages/pytest/fixtures.py", None), "pytest/fixtures.py");
        assert_eq!(pytest_where("/proj/tests/conftest.py", Some("/proj")), "tests/conftest.py");
        assert_eq!(pytest_where("/elsewhere/conftest.py", Some("/proj")), "/elsewhere/conftest.py");
        assert_eq!(pytest_where("/proj/tests/conftest.py", None), "/proj/tests/conftest.py");
    }

    /// validFixtureName: identifiers pass, keywords and non-identifiers
    /// do not (pytest/index.ts:100).
    #[test]
    fn valid_fixture_name_rejects_keywords() {
        assert!(valid_fixture_name("client"));
        assert!(valid_fixture_name("_x9"));
        assert!(!valid_fixture_name(""));
        assert!(!valid_fixture_name("class"));
        assert!(!valid_fixture_name("None"));
        assert!(!valid_fixture_name("9x"));
        assert!(!valid_fixture_name("a-b"));
    }

    /// mergeEdits (pytest/index.ts:112): same-range edits dedupe, new
    /// ranges append, other files join.
    #[test]
    fn merge_edits_dedupes_and_appends() {
        use ide_core::{FileEdit, Pos, Range, TextEdit, WorkspaceEdit};
        let edit = |line: u32| TextEdit {
            range: Range { start: Pos::new(line, 0), end: Pos::new(line, 1) },
            new_text: "n".into(),
        };
        let own = WorkspaceEdit {
            files: vec![FileEdit::Edit { path: "/t.py".into(), edits: vec![edit(0)], version: None }],
            preconditions: Vec::new(),
        };
        let other = WorkspaceEdit {
            files: vec![
                FileEdit::Edit { path: "/t.py".into(), edits: vec![edit(0), edit(5)], version: None },
                FileEdit::Edit { path: "/u.py".into(), edits: vec![edit(1)], version: None },
            ],
            preconditions: Vec::new(),
        };
        let merged = merge_edits(own, other);
        assert_eq!(merged.files.len(), 2);
        let FileEdit::Edit { path, edits, .. } = &merged.files[0] else { unreachable!() };
        assert_eq!(path.display().to_string(), "/t.py");
        assert_eq!(edits.len(), 2);
        let FileEdit::Edit { path, .. } = &merged.files[1] else { unreachable!() };
        assert_eq!(path.display().to_string(), "/u.py");
    }

    /// pickManage (platform/django.ts): the containing manage.py wins,
    /// shallowest without `near`, installed copies never count.
    #[test]
    fn pick_manage_prefers_containing_then_shallowest() {
        let paths = vec![
            "/proj/manage.py".to_string(),
            "/proj/app/manage.py".to_string(),
            "/venv/x/site-packages/django/manage.py".to_string(),
        ];
        assert_eq!(pick_manage(&paths, Some("/proj/app/models.py")).as_deref(), Some("/proj/app/manage.py"));
        assert_eq!(pick_manage(&paths, None).as_deref(), Some("/proj/manage.py"));
        assert_eq!(pick_manage(&paths, Some("/outside/x.py")).as_deref(), Some("/proj/manage.py"));
        assert_eq!(pick_manage(&[], None), None);
    }
}
