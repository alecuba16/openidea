//! Subversion surface: `core.rs` (pure helpers), `dialogs.rs` (the
//! svn.* overlays: update, cleanup, lock, properties, relocate, merge,
//! browser, export, switch, compare, configure), `panels.rs` (the
//! working-copies tool window).

pub mod checkout;
pub mod core;
pub mod dialogs;
pub mod merge_from;
pub mod panels;

pub use checkout::{
    CHECKOUT_DEPTH_KEYS, SvnCheckoutPlan, checkout_relative_path, checkout_targets, valid_repository_url,
};
pub use core::{
    DEPTH_KEYS, IgnoreGroup, MERGE_WHITESPACE_KEYS, branch_choices, depth_of, escape_ignore_literal,
    format_merge_revision_flags, format_version, group_ignore_ops, group_ignore_targets, ignore_patterns_for_path,
    join_url, newer_formats, normalize_url, older_format, parent_url, property_changes, revision_error,
    split_ignore_path, svn_available,
};
