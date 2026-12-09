//! The `diff.*` navigator + dialog family (compare.tsx:163-428) and the
//! vcs compare trio (actions.tsx:990-1030): ids, TS titles, and the
//! DiffView/Shell flows they dispatch to. Pure pieces here for unit
//! tests; the ops live in mod.rs and the shell's dispatch.

use super::DiffInput;

/// One diff.* / vcs compare action. The navigator family targets the
/// focused diff view (focusedDiffNavigator, compare.tsx:152-158); the
/// dialog family opens pickers or text diffs; the vcs trio compares a
/// selection against a revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffAction {
    NextDifference,
    PrevDifference,
    NextFile,
    PrevFile,
    FocusOppositePane,
    CloseEditor,
    ShowSettings,
    JumpToSource,
    SwapSides,
    ApplyLeftSide,
    ApplyRightSide,
    ShowInExternalTool,
    CompareWith,
    CompareDirectories,
    CompareFiles,
    CompareFileWithEditor,
    CompareWithClipboard,
    CompareTexts,
    OpenBlankDiff,
    VcsCompareWithBranch,
    VcsCompareWithRevision,
    VcsDiffWithWorkingTree,
}

/// The id each action registers under, the TS literal
/// (compare.tsx:163-428 / actions.tsx:990-1030).
pub fn action_id(action: DiffAction) -> &'static str {
    use DiffAction::*;
    match action {
        NextDifference => "diff.nextDifference",
        PrevDifference => "diff.prevDifference",
        NextFile => "diff.nextFile",
        PrevFile => "diff.prevFile",
        FocusOppositePane => "diff.focusOppositePane",
        CloseEditor => "diff.closeEditor",
        ShowSettings => "diff.showSettings",
        JumpToSource => "diff.jumpToSource",
        SwapSides => "diff.swapSides",
        ApplyLeftSide => "diff.applyLeftSide",
        ApplyRightSide => "diff.applyRightSide",
        ShowInExternalTool => "diff.showInExternalTool",
        CompareWith => "diff.compareWith",
        CompareDirectories => "diff.compareDirectories",
        CompareFiles => "diff.compareFiles",
        CompareFileWithEditor => "diff.compareFileWithEditor",
        CompareWithClipboard => "diff.compareWithClipboard",
        CompareTexts => "diff.compareTexts",
        OpenBlankDiff => "diff.openBlankDiff",
        VcsCompareWithBranch => "vcs.compareWithBranch",
        VcsCompareWithRevision => "vcs.compareWithRevision",
        VcsDiffWithWorkingTree => "vcs.diffWithWorkingTree",
    }
}

/// The TS title of one action, the palette literal.
pub fn action_title(cx: &gpui_kit::gpui::App, action: DiffAction) -> String {
    use ide_gpui::platform::i18n::text_catalogs;
    let t = text_catalogs(cx);
    let s = match action {
        DiffAction::NextDifference => t.tx("Next Difference", &[]),
        DiffAction::PrevDifference => t.tx("Previous Difference", &[]),
        DiffAction::NextFile => t.tx("Compare Next File", &[]),
        DiffAction::PrevFile => t.tx("Compare Previous File", &[]),
        DiffAction::FocusOppositePane => t.tx("Select Opposite Diff Pane", &[]),
        DiffAction::CloseEditor => t.tx("Close Diff Editor", &[]),
        DiffAction::ShowSettings => t.tx("Diff Settings", &[]),
        DiffAction::JumpToSource => t.tx("Jump to Source", &[]),
        DiffAction::SwapSides => t.tx("Swap Sides", &[]),
        DiffAction::ApplyLeftSide => t.tx("Accept Left Side", &[]),
        DiffAction::ApplyRightSide => t.tx("Accept Right Side", &[]),
        DiffAction::ShowInExternalTool => t.tx("Show Diff in External Tool", &[]),
        DiffAction::CompareWith => t.tx("Compare With…", &[]),
        DiffAction::CompareDirectories => t.tx("Compare Directories", &[]),
        DiffAction::CompareFiles => t.tx("Compare Files", &[]),
        DiffAction::CompareFileWithEditor => t.tx("Compare File with Editor", &[]),
        DiffAction::CompareWithClipboard => t.tx("Compare with Clipboard", &[]),
        DiffAction::CompareTexts => t.tx("Compare Texts", &[]),
        DiffAction::OpenBlankDiff => t.tx("Open Blank Diff Window", &[]),
        DiffAction::VcsCompareWithBranch => t.tx("Compare with Branch or Revision…", &[]),
        DiffAction::VcsCompareWithRevision => t.tx("Compare with Revision…", &[]),
        DiffAction::VcsDiffWithWorkingTree => t.tx("Show Diff with Working Tree", &[]),
    };
    s.clone()
}

/// Swap Sides over a compare pair (DiffEditor.tsx:1609-1617: only diffs
/// whose two sides the user picked — blank, clipboard, Compare Files;
/// `swappable`). Git diffs never swap (their sides are HEAD/index vs
/// worktree, the labels are load-bearing). Pure data, unit-testable.
pub fn swapped_input(input: &DiffInput) -> Option<DiffInput> {
    match input {
        DiffInput::CompareTexts { before, after, initial_line, title, left_label, right_label } => {
            Some(DiffInput::CompareTexts {
                before: after.clone(),
                after: before.clone(),
                initial_line: *initial_line,
                title: title.clone(),
                left_label: right_label.clone(),
                right_label: left_label.clone(),
            })
        }
        DiffInput::Source(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_the_ts_literals() {
        assert_eq!(action_id(DiffAction::NextDifference), "diff.nextDifference");
        assert_eq!(action_id(DiffAction::ApplyRightSide), "diff.applyRightSide");
        assert_eq!(action_id(DiffAction::VcsDiffWithWorkingTree), "vcs.diffWithWorkingTree");
        assert_eq!(action_id(DiffAction::OpenBlankDiff), "diff.openBlankDiff");
    }

    #[test]
    fn a_picked_pair_swaps_its_sides() {
        let input = DiffInput::compare_texts_titled("left".into(), "right".into(), Some(3), "Pair".into());
        let swapped = swapped_input(&input).unwrap();
        assert_eq!(
            swapped,
            DiffInput::CompareTexts {
                before: "right".into(),
                after: "left".into(),
                initial_line: Some(3),
                title: Some("Pair".into()),
                left_label: None,
                right_label: None,
            }
        );
    }

    #[test]
    fn the_replace_preview_pair_carries_ts_labels_and_swaps_them() {
        let input = DiffInput::compare_texts_replace_preview(
            "a".into(),
            "b".into(),
            Some(1),
            "Replace Preview".into(),
            "Original".into(),
            "After Replace".into(),
        );
        assert_eq!(input.title_parts().0, "Replace Preview");
        assert_eq!(input.side_labels(), Some(("Original".into(), "After Replace".into())));
        let swapped = swapped_input(&input).unwrap();
        assert_eq!(swapped.side_labels(), Some(("After Replace".into(), "Original".into())));
    }

    #[test]
    fn a_git_diff_never_swaps() {
        let input = DiffInput::Source(super::super::DiffSource { path: "/p/a.rs".into(), staged: false });
        assert!(swapped_input(&input).is_none());
    }
}
