//! Run tool window module: the run/output console entity, wired into the
//! shell's bottom dock (main.rs). React reference: src/features/run/
//! (ConsoleView.tsx, RunView.tsx, store.ts, console.ts).

pub mod console;
pub mod pane;
pub mod session;

pub use console::{ConsoleLine, ConsoleModel, LineKind, MAX_LINE_LENGTH, MAX_LINES, OutputQueue};
pub use pane::{RunPane, RunPaneEvent, run_pane};
pub use session::{RunSession, RunState, default_selection, start_run, stop_run};
