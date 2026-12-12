//! Inspect Code: batch language-server diagnostics over a scope, grouped
//! like IDEA's Inspection Results (severity → inspection → file →
//! problem), the port of src/features/analysis/inspect.ts.
//!
//! Deferred, honestly: inspection profiles (applyProfileMixed /
//! profileOverrides), excluding problems (⌫) and the changed-files /
//! custom-scope choices (project, directory and file scopes resolve).

use ide_core::text::Diagnostic;
use ide_host::ops::analysis::{InspectEvent, InspectSummary};
use ide_search::SearchScope;
use std::collections::BTreeMap;

/// inspect.ts:20 SeverityKey.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SeverityKey {
    Error,
    Warning,
    Info,
}

impl SeverityKey {
    pub fn of(d: &Diagnostic) -> Self {
        match d.severity {
            ide_core::text::Severity::Error => SeverityKey::Error,
            ide_core::text::Severity::Warning => SeverityKey::Warning,
            _ => SeverityKey::Info,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SeverityKey::Error => "error",
            SeverityKey::Warning => "warning",
            SeverityKey::Info => "info",
        }
    }
}

/// inspect.ts:26 InspectionProblem.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectionProblem {
    pub path: String,
    pub rel_path: String,
    pub d: Diagnostic,
}

/// inspect.ts:33 InspectionFileGroup.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectionFileGroup {
    pub path: String,
    pub rel_path: String,
    pub problems: Vec<InspectionProblem>,
}

/// inspect.ts:41 InspectionKindGroup.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectionKindGroup {
    /// `source` or `source(code)`, e.g. `eslint(no-unused-vars)`.
    pub kind: String,
    pub count: usize,
    pub files: Vec<InspectionFileGroup>,
}

/// inspect.ts:49 InspectionSeverityGroup.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectionSeverityGroup {
    pub severity: SeverityKey,
    pub count: usize,
    pub kinds: Vec<InspectionKindGroup>,
}

/// One file's server results (inspect.ts:58 InspectedFileResult).
#[derive(Clone, Debug, PartialEq)]
pub struct InspectedFileResult {
    pub path: String,
    pub rel_path: String,
    pub diagnostics: Vec<Diagnostic>,
}

/// inspect.ts:72 kindOf.
pub fn kind_of(d: &Diagnostic) -> String {
    let source = d.source.as_deref().unwrap_or("Language server");
    match &d.code {
        Some(code) => format!("{source}({code})"),
        None => source.to_string(),
    }
}

/// inspect.ts:79 groupInspection: groups results by severity, then
/// inspection kind, then file (all sorted).
pub fn group_inspection(files: &[InspectedFileResult]) -> Vec<InspectionSeverityGroup> {
    let mut tree: BTreeMap<SeverityKey, BTreeMap<String, BTreeMap<String, InspectionFileGroup>>> = BTreeMap::new();
    for file in files {
        for d in &file.diagnostics {
            let severity = SeverityKey::of(d);
            let kind = kind_of(d);
            let group =
                tree.entry(severity).or_default().entry(kind).or_default().entry(file.path.clone()).or_insert_with(
                    || InspectionFileGroup {
                        path: file.path.clone(),
                        rel_path: file.rel_path.clone(),
                        problems: Vec::new(),
                    },
                );
            group.problems.push(InspectionProblem {
                path: file.path.clone(),
                rel_path: file.rel_path.clone(),
                d: d.clone(),
            });
        }
    }
    let mut severities: Vec<InspectionSeverityGroup> = Vec::new();
    for (severity, kinds) in tree {
        let mut kind_groups: Vec<InspectionKindGroup> = kinds
            .into_iter()
            .map(|(kind, by_file)| {
                let mut files: Vec<InspectionFileGroup> = by_file.into_values().collect();
                for group in &mut files {
                    group.problems.sort_by_key(|p| (p.d.range.start.line, p.d.range.start.col));
                }
                files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
                let count = files.iter().map(|g| g.problems.len()).sum();
                InspectionKindGroup { kind, count, files }
            })
            .collect();
        kind_groups.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.kind.cmp(&b.kind)));
        let count = kind_groups.iter().map(|k| k.count).sum();
        severities.push(InspectionSeverityGroup { severity, count, kinds: kind_groups });
    }
    severities
}

/// inspect.ts:145 problemId: stable identity of a problem across
/// regroupings.
pub fn problem_id(p: &InspectionProblem) -> String {
    format!("{}\0{}:{}\0{}\0{}", p.path, p.d.range.start.line, p.d.range.start.col, kind_of(&p.d), p.d.message)
}

/// scope.ts ScopeChoice, the choices the shell's analyses offer. The
/// `changed` / `custom` kinds resolve to `Files` / `Pattern` before a
/// `ScopeChoice` is built (they need host calls the panes don't do).
#[derive(Clone, Debug, PartialEq)]
pub enum ScopeChoice {
    Project,
    Directory {
        directory: String,
    },
    File {
        file: Option<String>,
    },
    /// scope.ts `changed` after changedFiles(): the paths with uncommitted
    /// changes, deletions skipped.
    Files {
        paths: Vec<String>,
    },
    /// scope.ts `custom` with the named scope's pattern.
    Pattern {
        pattern: String,
    },
}

impl ScopeChoice {
    /// scope.ts resolveScope: a backend scope, or a message why there is
    /// none.
    pub fn resolve(&self, current_file: Option<&str>) -> Result<SearchScope, String> {
        match self {
            ScopeChoice::Project => Ok(SearchScope::Project),
            ScopeChoice::Directory { directory } => {
                let trimmed = directory.trim();
                if trimmed.is_empty() {
                    Err("Choose a directory".to_string())
                } else {
                    Ok(SearchScope::Directory { path: ide_core::IpcPath::from(trimmed) })
                }
            }
            ScopeChoice::File { file } => {
                let file = file.as_deref().or(current_file);
                file.map(|f| SearchScope::Files { paths: vec![ide_core::IpcPath::from(f)] })
                    .ok_or_else(|| "No file is open".to_string())
            }
            ScopeChoice::Files { paths } => {
                if paths.is_empty() {
                    Err("There are no uncommitted files".to_string())
                } else {
                    Ok(SearchScope::Files {
                        paths: paths.iter().map(|p| ide_core::IpcPath::from(p.as_str())).collect(),
                    })
                }
            }
            ScopeChoice::Pattern { pattern } => Ok(SearchScope::Pattern { pattern: pattern.clone() }),
        }
    }

    /// scope.ts describeScope.
    pub fn describe(&self, scope: &SearchScope, root: &str, current_file: Option<&str>) -> String {
        let rel = |p: &str| -> String {
            if !root.is_empty() && p.starts_with(&format!("{root}/")) {
                p[root.len() + 1..].to_string()
            } else {
                p.to_string()
            }
        };
        match self {
            ScopeChoice::Project => "Project".to_string(),
            ScopeChoice::Directory { directory } => format!("Directory {}", rel(directory.trim())),
            ScopeChoice::File { file } => {
                let shown = file.as_deref().or(current_file).unwrap_or("");
                if let SearchScope::Files { paths } = scope {
                    let path = paths.first().map(|p| p.display().to_string()).unwrap_or_default();
                    format!("File {}", rel(&path))
                } else {
                    format!("File {}", rel(shown))
                }
            }
            ScopeChoice::Files { paths } => format!("Uncommitted files ({})", paths.len()),
            ScopeChoice::Pattern { pattern } => format!("Scope {}", rel(pattern)),
        }
    }
}

/// The inspection run's folded state (inspect.ts InspectState).
#[derive(Default)]
pub struct InspectionState {
    pub running: bool,
    pub total: u32,
    pub done: u32,
    pub files: Vec<InspectedFileResult>,
    pub summary: Option<InspectSummary>,
    pub scope_label: Option<String>,
    pub error: Option<String>,
    /// Scope of the last run (Rerun).
    pub last: Option<ScopeChoice>,
}

impl InspectionState {
    /// The results grouped for the tree (groupInspection over files).
    pub fn groups(&self) -> Vec<InspectionSeverityGroup> {
        group_inspection(&self.files)
    }

    /// Folds one streamed event (inspect.ts channel.onmessage); the
    /// caller owns the debounced publish.
    pub fn apply(&mut self, event: &InspectEvent) {
        match event {
            InspectEvent::Started { total } => self.total = *total,
            InspectEvent::File { file, done } => {
                let result = InspectedFileResult {
                    path: file.path.display().to_string(),
                    rel_path: file.rel_path.clone(),
                    diagnostics: file.diagnostics.clone(),
                };
                match self.files.iter_mut().find(|f| f.path == result.path) {
                    Some(existing) => *existing = result,
                    None => self.files.push(result),
                }
                self.done = *done;
            }
            InspectEvent::Done { summary } => {
                self.running = false;
                self.summary = Some(summary.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::text::{Diagnostic, Pos, Range, Severity};

    fn d(line: u32, message: &str, severity: Severity, code: Option<&str>) -> Diagnostic {
        Diagnostic {
            range: Range { start: Pos { line, col: 0 }, end: Pos { line, col: 2 } },
            severity,
            message: message.into(),
            source: Some("rust-analyzer".into()),
            code: code.map(Into::into),
            unnecessary: false,
            deprecated: false,
            server: None,
        }
    }

    fn file(path: &str, diagnostics: Vec<Diagnostic>) -> InspectedFileResult {
        InspectedFileResult { path: path.into(), rel_path: path.trim_start_matches("/").into(), diagnostics }
    }

    #[test]
    fn kind_is_source_or_source_code() {
        assert_eq!(kind_of(&d(0, "m", Severity::Error, Some("E0001"))), "rust-analyzer(E0001)");
        assert_eq!(kind_of(&d(0, "m", Severity::Error, None)), "rust-analyzer");
        let mut bare = d(0, "m", Severity::Error, None);
        bare.source = None;
        assert_eq!(kind_of(&bare), "Language server");
    }

    #[test]
    fn severity_key_folds_hints_into_info() {
        assert_eq!(SeverityKey::of(&d(0, "m", Severity::Hint, None)), SeverityKey::Info);
        assert_eq!(SeverityKey::of(&d(0, "m", Severity::Warning, None)), SeverityKey::Warning);
    }

    #[test]
    fn groups_are_severity_kind_file_sorted() {
        let files = vec![
            file(
                "/a.rs",
                vec![
                    d(3, "e2", Severity::Error, Some("E1")),
                    d(1, "e1", Severity::Error, Some("E1")),
                    d(0, "w", Severity::Warning, None),
                ],
            ),
            file("/b.rs", vec![d(0, "e", Severity::Error, Some("E1"))]),
            file("/c.rs", vec![d(0, "w", Severity::Warning, None)]),
        ];
        let groups = group_inspection(&files);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].severity, SeverityKey::Error);
        assert_eq!(groups[0].count, 3);
        let kinds = &groups[0].kinds;
        assert_eq!(kinds.len(), 1);
        assert_eq!(kinds[0].kind, "rust-analyzer(E1)");
        // Files by rel path, problems by position.
        assert_eq!(kinds[0].files[0].rel_path, "a.rs");
        assert_eq!(kinds[0].files[0].problems[0].d.message, "e1");
        assert_eq!(groups[1].severity, SeverityKey::Warning);
        assert_eq!(groups[1].count, 2);
    }

    #[test]
    fn problem_id_is_stable_per_problem() {
        let a =
            InspectionProblem { path: "/a.rs".into(), rel_path: "a.rs".into(), d: d(1, "m", Severity::Error, None) };
        let b =
            InspectionProblem { path: "/a.rs".into(), rel_path: "a.rs".into(), d: d(2, "m", Severity::Error, None) };
        assert_ne!(problem_id(&a), problem_id(&b));
    }

    #[test]
    fn scope_resolves_and_describes() {
        assert!(matches!(ScopeChoice::Project.resolve(None), Ok(SearchScope::Project)));
        assert_eq!(ScopeChoice::Directory { directory: "  ".into() }.resolve(None).unwrap_err(), "Choose a directory");
        assert_eq!(ScopeChoice::File { file: None }.resolve(None).unwrap_err(), "No file is open");
        assert!(matches!(
            ScopeChoice::File { file: Some("/a.rs".into()) }.resolve(None),
            Ok(SearchScope::Files { .. })
        ));
        assert_eq!(ScopeChoice::Project.describe(&SearchScope::Project, "", None), "Project");
        assert_eq!(
            ScopeChoice::Directory { directory: "/proj/src".into() }.describe(&SearchScope::Project, "/proj", None),
            "Directory src"
        );
    }

    #[test]
    fn state_folds_the_stream() {
        let mut state = InspectionState::default();
        state.apply(&InspectEvent::Started { total: 3 });
        assert_eq!(state.total, 3);
        state.apply(&InspectEvent::File {
            file: ide_host::ops::analysis::InspectedFile {
                path: ide_core::IpcPath::from("/a.rs"),
                rel_path: "a.rs".into(),
                diagnostics: vec![d(0, "m", Severity::Error, None)],
            },
            done: 1,
        });
        assert_eq!(state.done, 1);
        assert_eq!(state.files.len(), 1);
        assert_eq!(state.groups().len(), 1);
        state.apply(&InspectEvent::Done {
            summary: InspectSummary { files: 1, problems: 1, skipped: 0, failed: 0, cancelled: false, elapsed_ms: 5 },
        });
        assert!(!state.running);
        assert_eq!(state.summary.as_ref().unwrap().problems, 1);
    }
}
