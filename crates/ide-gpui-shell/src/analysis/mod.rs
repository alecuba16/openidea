mod duplicates;
mod inspect;
mod panes;

pub use duplicates::{DEFAULT_DUPLICATE_OPTIONS, DuplicatesState, fragment_lines};
pub use inspect::{
    InspectedFileResult, InspectionSeverityGroup, InspectionState, ScopeChoice, group_inspection, kind_of, problem_id,
};
pub use panes::{DuplicatesPane, InspectionPane, InspectionPaneEvent};
