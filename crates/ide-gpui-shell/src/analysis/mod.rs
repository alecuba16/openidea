mod cleanup;
mod dialogs;
mod duplicates;
mod inspect;
mod panes;

pub use cleanup::{
    CONFIRM_ABOVE, CleanupOutcome, CleanupRun, RunSummary, changed_files, cleanup_file, cleanup_files, known_text_file,
    mask_matches, reformat_targets, resolve_search_scope, root_of, server_extensions, walk_files,
};
pub use dialogs::{
    AnalysisDialog, AnalysisDialogEvent, AnalysisScope, CLEANUP_SCOPE_KINDS, DialogKind, ReformatOptions,
    ReformatTarget, SCOPE_KINDS, SCOPE_LABELS, build_replace_edit, match_key, match_locations, structural_symbol,
};
pub use duplicates::{DEFAULT_DUPLICATE_OPTIONS, DuplicatesState, fragment_lines};
pub use inspect::{
    InspectedFileResult, InspectionSeverityGroup, InspectionState, ScopeChoice, group_inspection, kind_of, problem_id,
};
pub use panes::{DuplicatesPane, InspectionPane, InspectionPaneEvent};
