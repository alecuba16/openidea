//! VCS core-tail (slice 13): the git-extras ops that ride `vcs_remote`
//! (actions.tsx:729-744, ops.ts:185-196) plus the pure helpers the
//! show/view and core-palette ids share. Every op runs through the
//! RemoteOverlay's op machinery (remote.rs `start`), so the output
//! view, cancel seam and report fold are the existing ones.

use ide_host::ops::vcs::RemoteOp;

/// The extras' op kinds (REMOTE_TITLE's remaining entries, ops.ts:189-196):
/// progress text, done title.
pub fn extra_title(op: &ExtraOp) -> (&'static str, &'static str) {
    match op {
        ExtraOp::Unshallow => ("Fetching full Git history", "Fetch Full History"),
        ExtraOp::PullLfs => ("Pulling LFS objects", "Pull LFS Objects"),
        ExtraOp::InitSubmodules => ("Initializing submodules", "Initialize Submodules"),
        ExtraOp::SyncSubmodules => ("Syncing submodule URLs", "Sync Submodule URLs"),
    }
}

/// The one-shot `vcs_remote` ops this slice adds (actions.tsx runRemote
/// calls with no repo picker: the current repo root).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraOp {
    Unshallow,
    PullLfs,
    InitSubmodules,
    SyncSubmodules,
}

impl ExtraOp {
    /// The `vcs_remote` op argument (the RemoteOp variants the host maps
    /// to plain git runs, commands.rs:2111-2123).
    pub fn remote_op(self) -> RemoteOp {
        match self {
            ExtraOp::Unshallow => RemoteOp::Unshallow,
            ExtraOp::PullLfs => RemoteOp::PullLfs,
            ExtraOp::InitSubmodules => RemoteOp::InitSubmodules,
            ExtraOp::SyncSubmodules => RemoteOp::SyncSubmodules,
        }
    }
}

/// addToVcsTargets (changeOps.tsx:757): the untracked files under the
/// selected paths. `status` paths are repo-relative with a trailing
/// slash on directories; `selection` entries are absolute tree paths
/// and `root` is the repo root they sit under.
pub fn add_to_vcs_targets(root: &str, selection: &[String], status: &[String]) -> Vec<String> {
    let strip = |p: &str| p.trim_end_matches('/').to_string();
    let untracked: Vec<String> = status.iter().map(|f| strip(f)).collect();
    let mut out: Vec<String> = Vec::new();
    for raw in selection {
        let Some(rel) = rel_under(root, raw) else { continue };
        let rel = strip(&rel);
        for u in &untracked {
            if (*u == rel || u.starts_with(&format!("{rel}/"))) && !out.contains(u) {
                out.push(u.clone());
            }
        }
    }
    out
}

/// `path` relative to `root` when it is inside it (the tree-selection
/// → status-path fold; returns None outside the root).
fn rel_under(root: &str, path: &str) -> Option<String> {
    let root = root.trim_end_matches('/');
    if let Some(rest) = path.strip_prefix(&format!("{root}/")) {
        return Some(rest.to_string());
    }
    // The root itself selects the whole repo.
    if path == root {
        return Some(String::new());
    }
    None
}

/// checkoutRevision's label (branchOps.ts:603): the ref prefix TS strips.
pub fn revision_label(revision: &str) -> String {
    for prefix in ["refs/heads/", "refs/remotes/", "refs/tags/"] {
        if let Some(rest) = revision.strip_prefix(prefix) {
            return rest.to_string();
        }
    }
    revision.to_string()
}

/// performCheckout's target (branchOps.ts:629): the peel that makes
/// `vcs_checkout` accept a tag or plain revision.
pub fn checkout_target(revision: &str) -> String {
    format!("{revision}^{{commit}}")
}

/// pullRemoteBranch's splitTracked (branchOps.ts:1075): the first `/`
/// splits the remote from the branch on the tracking ref.
pub fn split_tracked(selected: &str, remotes: &[String]) -> Option<(String, String)> {
    let slash = selected.find('/')?;
    let (remote, branch) = selected.split_at(slash);
    if remotes.iter().any(|r| r == remote) { Some((remote.to_string(), branch[1..].to_string())) } else { None }
}

/// The repo root for extras: the innermost detected root, matching the
/// copy-remote lane's `root_of` rule (currentRepoRoot's fallback shape).
pub fn current_repo_root(roots: &[String]) -> Option<String> {
    roots.first().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_titles_match_the_reference_map() {
        assert_eq!(extra_title(&ExtraOp::Unshallow), ("Fetching full Git history", "Fetch Full History"));
        assert_eq!(extra_title(&ExtraOp::PullLfs), ("Pulling LFS objects", "Pull LFS Objects"));
        assert_eq!(extra_title(&ExtraOp::InitSubmodules), ("Initializing submodules", "Initialize Submodules"));
        assert_eq!(extra_title(&ExtraOp::SyncSubmodules), ("Syncing submodule URLs", "Sync Submodule URLs"));
    }

    #[test]
    fn extra_ops_map_to_their_remote_ops() {
        assert!(matches!(ExtraOp::Unshallow.remote_op(), RemoteOp::Unshallow));
        assert!(matches!(ExtraOp::PullLfs.remote_op(), RemoteOp::PullLfs));
        assert!(matches!(ExtraOp::InitSubmodules.remote_op(), RemoteOp::InitSubmodules));
        assert!(matches!(ExtraOp::SyncSubmodules.remote_op(), RemoteOp::SyncSubmodules));
    }

    #[test]
    fn add_targets_fold_untracked_under_selection() {
        let status = vec!["new.txt".into(), "dir/".into(), "dir/other.txt".into()];
        let sel = vec!["/repo/dir".into()];
        // The stripped directory row matches too (TS's u === p): git add
        // on the directory covers everything under it.
        assert_eq!(add_to_vcs_targets("/repo", &sel, &status), vec!["dir".to_string(), "dir/other.txt".to_string()]);
        // Rows are workspace-relative, so a bare repo-root selection
        // matches nothing in TS either: no relative row starts with "/repo/".
        let sel = vec!["/repo".into()];
        assert!(add_to_vcs_targets("/repo", &sel, &status).is_empty());
    }

    #[test]
    fn revision_label_strips_ref_prefixes() {
        assert_eq!(revision_label("refs/heads/main"), "main");
        assert_eq!(revision_label("refs/remotes/origin/x"), "origin/x");
        assert_eq!(revision_label("refs/tags/v1"), "v1");
        assert_eq!(revision_label("abc123"), "abc123");
    }

    #[test]
    fn checkout_target_peels_to_commit() {
        assert_eq!(checkout_target("refs/tags/v1"), "refs/tags/v1^{commit}");
    }

    #[test]
    fn split_tracked_needs_a_known_remote() {
        let remotes = vec!["origin".to_string()];
        assert_eq!(split_tracked("origin/feature", &remotes), Some(("origin".to_string(), "feature".to_string())));
        assert_eq!(split_tracked("feature", &remotes), None);
        assert_eq!(split_tracked("upstream/feature", &remotes), None);
    }
}
