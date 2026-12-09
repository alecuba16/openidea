//! The viewer surface, the port of `src/features/viewers` (index.ts:150-213
//! registrations): images open in an image viewer, audio and video in a
//! media player, binary and very large files in a read-only hex view, all
//! decided by the same `fs_probe` classification the TS `wantsHexView` /
//! provider orders (viewers.image 10, viewers.media 20, viewers.hex 50)
//! encode. The layout-mode family (Editor / Editor and Preview / Preview
//! Only) of Markdown, SVG and reStructuredText keeps its registered action
//! rows; Markdown now mounts its split-preview surface (viewers/markdown.rs,
//! the native TextView render), SVG and RST stay editor-only with the gap
//! stated at each registration site.

pub mod hex;
pub mod image;
pub mod kinds;
pub mod markdown;
pub mod rst;

pub use kinds::*;
