//! The GitHub lane (wave 6b B9/B10): PR tool window + list + checkout
//! first, then timeline editor + review mode. Data flows through gh_api
//! like the TS reference; see execution-plan-6b.md.
//!
//! Non-action ids that need no port action: `github.review` is a
//! registerDiffViewerProvider id (diff/index.ts:34), not a user action;
//! `github.timeline` / `github.issue` / `github.pullRequest` are diff-input
//! KIND constants (toolwindow/timelineInput.ts:11, issues/input.ts:6,
//! data/local.ts:110); `github.reviewMode` is an editor-contribution id
//! (reviewMode/index.ts:135); `github.reviewThreads` / `github.toggleViewed`
//! / `github.addReviewComment` / `github.addMultilineReviewComment` are
//! reviewDiff.tsx gutter menu-item ids whose actions already port as
//! `github.pullRequest.diff.*` and `github.pullRequest.toggleViewed`.

pub mod actions_window;
pub mod changes_tree;
pub mod create;
pub mod issues;
pub mod list;
pub mod model;
pub mod review;
pub mod timeline;
