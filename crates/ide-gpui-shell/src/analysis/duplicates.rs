//! Locate Duplicates: runs the backend clone detector over a scope, the
//! port of src/features/analysis/duplicates.ts. The options persistence
//! (localStorage OPTIONS_KEY) is deferred: the pane holds them.

use ide_analysis::duplicates::{DuplicateOptions, DuplicatesReport};

/// duplicates.ts:13 DEFAULT_DUPLICATE_OPTIONS.
pub const DEFAULT_DUPLICATE_OPTIONS: DuplicateOptions =
    DuplicateOptions { min_tokens: 60, anonymize_identifiers: true, anonymize_literals: true };

/// duplicates.ts:113 fragmentLines: source lines of a fragment with their
/// 1-based numbers (the text starts at its first line).
pub fn fragment_lines(text: &str, first_line: u32) -> Vec<(u32, String)> {
    text.split("\r\n")
        .flat_map(|part| part.split('\n'))
        .enumerate()
        .map(|(i, line)| (first_line + i as u32 + 1, line.to_string()))
        .collect()
}

/// The duplicates run's folded state (duplicates.ts DuplicatesState).
#[derive(Default)]
pub struct DuplicatesState {
    pub running: bool,
    pub report: Option<DuplicatesReport>,
    pub scope_label: Option<String>,
    pub error: Option<String>,
    /// Index of the group shown in the preview.
    pub selected: Option<usize>,
    /// The last run's input, for Rerun.
    pub last: Option<crate::analysis::inspect::ScopeChoice>,
}

impl DuplicatesState {
    /// The selected group, if any.
    pub fn selected_group(&self) -> Option<&ide_analysis::duplicates::DuplicateGroup> {
        self.selected.and_then(|i| self.report.as_ref()?.groups.get(i))
    }

    /// The summary line under the toolbar (DuplicatesView.tsx).
    pub fn summary_text(&self) -> String {
        let Some(report) = &self.report else { return String::new() };
        let groups = report.groups.len();
        let s = if groups == 1 { "" } else { "s" };
        format!("{groups} duplicate group{s} in {} files", report.files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_options_match_the_reference() {
        const { assert!(DEFAULT_DUPLICATE_OPTIONS.min_tokens == 60) };
        const { assert!(DEFAULT_DUPLICATE_OPTIONS.anonymize_identifiers && DEFAULT_DUPLICATE_OPTIONS.anonymize_literals) };
    }

    #[test]
    fn fragment_lines_number_from_one_at_first_line() {
        let lines = fragment_lines("let a = 1;\nlet b = 2;", 9);
        assert_eq!(lines, vec![(10, "let a = 1;".to_string()), (11, "let b = 2;".to_string())]);
        assert_eq!(fragment_lines("x", 0), vec![(1, "x".to_string())]);
    }

    #[test]
    fn fragment_lines_split_crlf_too() {
        assert_eq!(fragment_lines("a\r\nb", 0), vec![(1, "a".to_string()), (2, "b".to_string())]);
    }

    #[test]
    fn state_summary_counts_groups() {
        let mut state = DuplicatesState::default();
        assert_eq!(state.summary_text(), "");
        state.report = Some(DuplicatesReport {
            groups: Vec::new(),
            files: 3,
            tokens: 0,
            truncated: false,
            cancelled: false,
            elapsed_ms: 0,
        });
        assert_eq!(state.summary_text(), "0 duplicate groups in 3 files");
    }
}
