//! Run tool window module: the run/output console entity, wired into the
//! shell's bottom dock (main.rs). React reference: src/features/run/
//! (ConsoleView.tsx, RunView.tsx, store.ts, console.ts).

pub mod aspire;
pub mod cargo_targets;
pub mod chooser;
pub mod config_types;
pub mod console;
pub mod dialogs;
pub mod docker;
pub mod docker_log;
pub mod edit_dialog;
pub mod edit_dialog_ui;
pub mod pane;
pub mod service_import;
pub mod services;
pub mod session;
pub mod template_types;

pub use console::{ConsoleLine, ConsoleModel, LineKind, MAX_LINE_LENGTH, MAX_LINES, OutputQueue};
pub use pane::{RunPane, RunPaneEvent, run_pane};
pub use services::{ServicesPane, ServicesPaneEvent};
pub use session::{RunSession, RunState, close_stdin, default_selection, send_stdin, start_run, stop_run};
