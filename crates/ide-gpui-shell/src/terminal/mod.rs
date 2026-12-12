//! Terminal tool window: a VT grid on vte (grid.rs), the PTY session bridge
//! to ide-host's term ops (session.rs), and the GPUI pane that renders the
//! grid and forwards input (pane.rs).

mod editor;
mod grid;
mod links;
mod pane;
mod session;

pub use editor::{TerminalEditor, TerminalEditorEvent};
pub use grid::{AnsiSlot, Attrs, Bg, Cell, Fg, Grid, Row, SCROLLBACK_CAP};
pub use links::{find_url_spans, find_url_spans_in_row};
pub use pane::{TerminalPane, TerminalPaneEvent, terminal_pane};
pub use session::{
    OutputQueue, TerminalSession, TerminalSessionState, TerminalSpawnOutcome, kill_terminal, resize_terminal,
    spawn_terminal, write_terminal,
};
