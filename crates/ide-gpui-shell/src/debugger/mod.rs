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
pub mod console;
pub mod frames;
pub mod pane;
pub mod session;
pub mod special;
pub mod variables;
pub mod watches;

use std::path::{Path, PathBuf};

/// The debugger lane's shell-side state: the project's breakpoint store
/// and the running flag its gutter looks read.
pub struct DebuggerState {
    pub breakpoints: breakpoints::BreakpointStore,
    /// Whether any debug session is live; C6 owns the real session list,
    /// the looks only need the boolean (breakpointGutter.ts:44).
    running: bool,
}

impl DebuggerState {
    pub fn new() -> Self {
        Self { breakpoints: breakpoints::BreakpointStore::new(), running: false }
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
}
