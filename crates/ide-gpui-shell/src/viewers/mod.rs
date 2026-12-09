//! The viewer surface, the port of `src/features/viewers` (index.ts:150-213
//! registrations): images open in an image viewer, audio and video in a
//! media player, binary and very large files in a read-only hex view, all
//! decided by the same `fs_probe` classification the TS `wantsHexView` /
//! provider orders (viewers.image 10, viewers.media 20, viewers.hex 50)
//! encode. The layout-mode family (Editor / Editor and Preview / Preview
//! Only) of Markdown, SVG and reStructuredText mounts its split-preview
//! surface: Markdown renders the document natively (viewers/markdown.rs),
//! RST keeps its honest HTML-as-text pane (viewers/rst.rs) and SVG states
//! its missing renderer the same way (viewers/svg.rs); the three kinds
//! keep per-tab layout modes (viewers/layout.rs) riding the existing
//! markdown.* action ids.

pub mod hex;
pub mod image;
pub mod kinds;
pub mod layout;
pub mod markdown;
pub mod rst;
pub mod svg;

pub use kinds::*;
pub use layout::{LayoutMode, LayoutModes};
