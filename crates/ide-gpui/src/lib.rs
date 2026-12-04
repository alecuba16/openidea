pub mod platform;
pub mod ui;
pub mod workbench;

pub use ide_core as core;
pub use ide_host as host;

// GPUI macro output (derive(Action), gpui_kit::test) references `gpui::…`
// paths; aliasing the kit as `gpui` resolves them through it.
extern crate gpui_kit as gpui;
