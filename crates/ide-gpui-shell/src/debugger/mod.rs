//! The debugger lane: line breakpoints (C5) and the session machine
//! (launch, pause/continue, threads, stack, scopes — C6, session.rs +
//! pane.rs).
//!
//! React reference: src/features/debugger (breakpoint store in
//! breakpoints/store.ts, session state in state.ts).
//!
//! The lane's shell-side state is deliberately thin: the breakpoint store
//! plus the one flag it needs from the session side (whether a session is
//! running, the `sessionsRunning` read the gutter looks consult,
//! breakpointGutter.ts:44's `running` param). The sessions themselves live
//! in the Debug pane (pane.rs), whose event drain flips the flag here so
//! the editor gutter looks follow without reading the pane.

pub mod attach;
pub mod breakpoint_dialog;
pub mod breakpoints;
pub mod breakpoints_dialog;
pub mod console;
pub mod frames;
pub mod memory;
pub mod pane;
pub mod session;
pub mod special;
pub mod variables;
pub mod view;
pub mod watches;

use std::path::{Path, PathBuf};

/// The debugger lane's shell-side state: the project's breakpoint store
/// and the running flag its gutter looks read.
pub struct DebuggerState {
    pub breakpoints: breakpoints::BreakpointStore,
    /// The project's special breakpoints: methods, watchpoints, exception
    /// filters and classes (special.ts's store).
    pub special: special::SpecialStore,
    /// Whether any debug session is live; C6 owns the real session list,
    /// the looks only need the boolean (breakpointGutter.ts:44).
    running: bool,
}

impl DebuggerState {
    pub fn new() -> Self {
        Self { breakpoints: breakpoints::BreakpointStore::new(), special: special::SpecialStore::new(), running: false }
    }

    /// The dialog's full store snapshot, built in one place (Overlays.tsx
    /// opens the BreakpointsDialog off the stores, :508-530). The shell
    /// calls it under the store lock; the host sync stays in the shell.
    pub fn dialog_snapshot(&self) -> breakpoints_dialog::DialogSnapshot {
        breakpoints_dialog::DialogSnapshot {
            rows: breakpoints_dialog::build_rows(
                &self.breakpoints.by_file_snapshot(),
                self.special.methods(),
                self.special.fields(),
                self.special.classes(),
            ),
            line_status: self.breakpoints.statuses(),
            special_status: self.special.statuses(),
            muted: self.breakpoints.muted(),
            exception_groups: self.special.exception_groups(),
            exception_conditions: self.special.exception_conditions().clone(),
        }
    }

    /// The gutter paint data for a file, the hookpoint H1 render read.
    pub fn gutter_marks(&self, path: &Path) -> Vec<breakpoints::BreakpointMark> {
        self.breakpoints.gutter_marks(path, self.running)
    }

    /// C6 flips this when the first session starts and the last one ends.
    pub fn set_running(&mut self, running: bool) {
        self.running = running;
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Gutter click (hookpoint H2): toggle and tell the caller what to
    /// sync. `Some(true)` added, `Some(false)` removed, `None` nothing.
    pub fn toggle_breakpoint(&mut self, path: &Path, line: u32) -> Option<bool> {
        Some(self.breakpoints.toggle(path, line))
    }

    /// The `BreakpointsChanged` drain arm (hookpoint H3): re-read a file's
    /// verification states.
    pub fn refresh_breakpoint_states(&mut self, host: &ide_host::Host, path: PathBuf) -> ide_core::IdeResult<()> {
        self.breakpoints.refresh_states(host, &path)
    }
}

impl Default for DebuggerState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gutter_marks_flow_through_the_lane_state() {
        let mut state = DebuggerState::new();
        let path = Path::new("/p/a.rs");
        assert_eq!(state.toggle_breakpoint(path, 1), Some(true));
        assert_eq!(state.gutter_marks(path).len(), 1);
        assert_eq!(state.toggle_breakpoint(path, 1), Some(false));
        assert!(state.gutter_marks(path).is_empty());
    }

    #[test]
    fn running_flag_round_trips() {
        let mut state = DebuggerState::new();
        assert!(!state.is_running());
        state.set_running(true);
        assert!(state.is_running());
    }

    #[test]
    fn dialog_snapshot_lists_rows_in_ts_order() {
        let mut state = DebuggerState::new();
        state.toggle_breakpoint(Path::new("/p/b.rs"), 1);
        state.toggle_breakpoint(Path::new("/p/a.rs"), 2);
        let method_id = state.special.add_method_blank();
        let snapshot = state.dialog_snapshot();
        let labels: Vec<&str> = snapshot
            .rows
            .iter()
            .filter_map(|r| match r {
                breakpoints_dialog::DialogRow::Section { label } => Some(*label),
                _ => None,
            })
            .collect();
        assert_eq!(
            labels,
            vec!["Line Breakpoints", "Method Breakpoints", "Java Exception Breakpoints"],
            "empty sections hide, the java one always shows"
        );
        // Paths sort: a.rs's row precedes b.rs's.
        let line_keys: Vec<u64> = snapshot
            .rows
            .iter()
            .filter_map(|r| match r {
                breakpoints_dialog::DialogRow::Line { key, path, .. } if path.ends_with("a.rs") => Some(*key),
                _ => None,
            })
            .collect();
        assert_eq!(line_keys.len(), 1);
        let keys: Vec<String> = snapshot.rows.iter().map(breakpoints_dialog::row_key).map(|k| k.to_string()).collect();
        assert!(keys.contains(&method_id.to_string()), "the blank method is selectable");
        assert!(!snapshot.muted);
    }

    #[test]
    fn dialog_snapshot_carries_status_mute_and_groups() {
        let mut state = DebuggerState::new();
        let path = Path::new("/p/a.rs");
        state.toggle_breakpoint(path, 3);
        state.breakpoints.set_muted(true);
        // A verification state rides the snapshot once a session reports one.
        state.breakpoints.apply_states(path, vec![ide_dap::BreakpointState { line: 3, verified: true, message: None }]);
        let class_id = state.special.add_class_blank();
        let snapshot = state.dialog_snapshot();
        assert!(snapshot.muted);
        assert_eq!(snapshot.line_status.len(), 1);
        assert!(snapshot.exception_groups.iter().any(|g| g.adapter == super::special::ANY_EXCEPTION_ADAPTER));
        assert!(snapshot.rows.iter().any(|r| matches!(
            r,
            breakpoints_dialog::DialogRow::ExceptionClass { key, .. } if *key == class_id
        )));
    }
}
