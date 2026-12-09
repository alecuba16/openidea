//! The GitHub lane (wave 6b B9/B10): PR tool window + list + checkout
//! first, then timeline editor + review mode. Data flows through gh_api
//! like the TS reference; see execution-plan-6b.md.

pub mod actions_window;
pub mod changes_tree;
pub mod create;
pub mod issues;
pub mod list;
pub mod model;
pub mod review;
pub mod timeline;
