//! Host-op wrappers for the log-depth slice, the mod.rs `load_log` pattern:
//! every op hits tokio `spawn_blocking` inside, so it runs on the host
//! runtime, never a bare GPUI executor thread. `repo` is always the shell's
//! single-root `None` (remote.rs:9-11 multi-root non-goal).

use std::sync::Arc;

use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::{Channel, vcs};
use ide_vcs::LogQuery;

/// Runs `f` on the host runtime, the `load_log` shape (mod.rs:1511).
async fn on_host<T, F, Fut>(host: &Arc<ide_host::Host>, f: F) -> ide_core::IdeResult<T>
where
    T: Send + 'static,
    F: FnOnce(Arc<ide_host::Host>) -> Fut,
    Fut: std::future::Future<Output = ide_core::IdeResult<T>> + Send + 'static,
{
    let inner = host.clone();
    host.runtime.spawn(f(inner)).await.map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

/// `vcs_log_details` (commands.rs:1126): message, containing branches,
/// signature fields for the details pane.
pub async fn log_details(host: &Arc<ide_host::Host>, revision: String) -> ide_core::IdeResult<ide_vcs::LogDetails> {
    on_host(host, move |h| async move { vcs::vcs_log_details(&h, WindowRegistry::MAIN, None, revision).await }).await
}

/// `vcs_log_refs` (commands.rs:1091): commit id → refs (the refs column).
pub async fn log_refs(host: &Arc<ide_host::Host>) -> ide_core::IdeResult<std::collections::BTreeMap<String, String>> {
    on_host(host, move |h| async move { vcs::vcs_log_refs(&h, WindowRegistry::MAIN, None).await }).await
}

/// `vcs_log_users` (commands.rs:1101): every author of the history, the
/// Users pane's list (logUsers.ts fetchLogUsers).
pub async fn log_users(host: &Arc<ide_host::Host>) -> ide_core::IdeResult<Vec<String>> {
    on_host(host, move |h| async move { vcs::vcs_log_users(&h, WindowRegistry::MAIN, None).await }).await
}

/// `vcs_revision_children` (commands.rs:1174): direct children ids.
pub async fn revision_children(
    host: &Arc<ide_host::Host>,
    revision: String,
    directory: String,
) -> ide_core::IdeResult<Vec<String>> {
    on_host(host, move |h| async move {
        vcs::vcs_revision_children(&h, WindowRegistry::MAIN, None, revision, directory).await
    })
    .await
}

/// `vcs_not_cherry_picked` (commands.rs:1073), cancellable like TS
/// (logStore.ts:1004 passes a RequestId).
pub async fn not_cherry_picked(
    host: &Arc<ide_host::Host>,
    source: String,
    target: String,
    request: ide_core::RequestId,
) -> ide_core::IdeResult<Option<Vec<String>>> {
    on_host(host, move |h| async move {
        vcs::vcs_not_cherry_picked(&h, WindowRegistry::MAIN, None, source, target, request).await
    })
    .await
}

/// `vcs_branch_info` (commands.rs:743) — the reword/drop/squash guards
/// read it (rebase.tsx rangeFrom/canApplyRewrite both re-read it).
pub async fn branch_info(host: &Arc<ide_host::Host>) -> ide_core::IdeResult<ide_vcs::BranchInfo> {
    on_host(host, move |h| async move { vcs::vcs_branch_info(&h, WindowRegistry::MAIN, None).await }).await
}

/// `vcs_reword` (commands.rs:1657): editCommitMessage's op; the before/
/// after head pair is the undo receipt.
pub async fn reword(
    host: &Arc<ide_host::Host>,
    commit: String,
    message: String,
) -> ide_core::IdeResult<ide_vcs::HeadChange> {
    on_host(host, move |h| async move { vcs::vcs_reword(&h, WindowRegistry::MAIN, None, commit, message).await }).await
}

/// `vcs_undo_commit` (commands.rs:1648): undoCommit's op; returns the
/// undone commit's message.
pub async fn undo_commit(host: &Arc<ide_host::Host>, commit: String) -> ide_core::IdeResult<String> {
    on_host(host, move |h| async move { vcs::vcs_undo_commit(&h, WindowRegistry::MAIN, None, commit).await }).await
}

/// `vcs_operation` with a `GitOperation` arm — the merge.rs run_control
/// shape: cherry-pick, revert, reset and the interactive-rebase rewrites
/// (drop, squash) all flow through this one op (commands.rs:2590). The
/// op is cancellable; TS folds git output into a notice, so a sink
/// channel keeps the host's send honest.
pub async fn operation(
    host: &Arc<ide_host::Host>,
    op: ide_host::ops::vcs::GitOperation,
) -> ide_core::IdeResult<Option<ide_host::ops::vcs::GitOperationResult>> {
    on_host(host, move |h| async move {
        let request = ide_gpui::platform::ipc::next_request_id();
        let channel = Channel::new(|_line: String| {});
        vcs::vcs_operation(&h, WindowRegistry::MAIN, None, request, op, channel).await
    })
    .await
}

/// `vcs_rebase` (commands.rs:1834): rebaseOnto's op (branchOps.ts:771
/// ends in a plain rebase onto the ref).
pub async fn rebase_onto(host: &Arc<ide_host::Host>, onto: String) -> ide_core::IdeResult<()> {
    on_host(host, move |h| async move { vcs::vcs_rebase(&h, WindowRegistry::MAIN, None, onto, None).await }).await
}

/// `vcs_remote` with `RemoteOp::PushSelected` — pushUpToHere
/// (historyActions.tsx:589) runs `vcs.push` with `{ revision: commit }`;
/// remote.rs's dialog only sends branches, so the row action owns its
/// call. `target` = "HEAD" keeps the destination the same ref the
/// revision resolves to (TS PushSelection with revision, ui.ts).
pub async fn push_revision(
    host: &Arc<ide_host::Host>,
    revision: String,
    remote: String,
) -> ide_core::IdeResult<Option<ide_host::ops::vcs::RemoteOpReport>> {
    on_host(host, move |h| async move {
        let op = ide_host::ops::vcs::RemoteOp::PushSelected {
            selection: ide_vcs::PushSelection {
                branch: None,
                revision: Some(revision),
                remote,
                target: "HEAD".to_string(),
                special_ref: false,
            },
            force_with_lease: false,
            set_upstream: false,
            tags: None,
            no_verify: false,
            inspected: None,
        };
        let request = ide_gpui::platform::ipc::next_request_id();
        let channel = Channel::new(|_line: String| {});
        vcs::vcs_remote(&h, WindowRegistry::MAIN, None, request, op, channel, None).await
    })
    .await
}

/// The remotes for the push-up-to-here destination, remote.rs's
/// choices load (vcs_remotes, commands.rs:2810).
pub async fn remotes(host: &Arc<ide_host::Host>) -> ide_core::IdeResult<Vec<ide_vcs::Remote>> {
    on_host(host, move |h| async move { vcs::vcs_remotes(&h, WindowRegistry::MAIN, None).await }).await
}

/// `vcs_log` for the rewrite-range machinery (rewriteHistory,
/// rebase.tsx:165-173): a `base..tip` range via the range field, no page
/// limit (limit 0 = all of it, TS's shape).
pub async fn log_range(host: &Arc<ide_host::Host>, range: String) -> ide_core::IdeResult<Vec<ide_vcs::Commit>> {
    let query = LogQuery { range: Some(range), skip: 0, limit: 0, ..Default::default() };
    on_host(host, move |h| async move { vcs::vcs_log(&h, WindowRegistry::MAIN, None, query).await }).await
}

// ---------------------------------------------------------------------------
// Log-depth slice (slice 12, logdepth_actions.rs): the ops the pane's
// depth flows call. Same on_host pattern, single-root `None` repo.
// ---------------------------------------------------------------------------

/// `vcs_branches` (commands.rs:1308): the Branches pane's rows.
pub async fn branches(host: &Arc<ide_host::Host>) -> ide_core::IdeResult<Vec<ide_vcs::Branch>> {
    on_host(host, move |h| async move { vcs::vcs_branches(&h, WindowRegistry::MAIN, None).await }).await
}

/// `vcs_delete_branch` (commands.rs:1714): deleteBranches' local arm.
pub async fn delete_branch(host: &Arc<ide_host::Host>, branch: String) -> ide_core::IdeResult<ide_vcs::DeletedBranch> {
    on_host(host, move |h| async move { vcs::vcs_delete_branch(&h, WindowRegistry::MAIN, None, branch).await }).await
}

/// `vcs_checkout` (commands.rs:1516) as checkoutDetached (branchOps.ts:301):
/// the revision with no create, no options, no shelf.
pub async fn checkout_revision(
    host: &Arc<ide_host::Host>,
    revision: String,
) -> ide_core::IdeResult<ide_vcs::CheckoutOutcome> {
    on_host(host, move |h| async move {
        vcs::vcs_checkout(&h, WindowRegistry::MAIN, None, revision, false, None, None).await
    })
    .await
}

/// `vcs_create_patch` (commands.rs:3087) Commits source: one commit's patch
/// (showCreatePatchForCommits over a single row).
pub async fn commit_patch(host: &Arc<ide_host::Host>, commits: Vec<String>) -> ide_core::IdeResult<String> {
    on_host(host, move |h| async move {
        vcs::vcs_create_patch(
            &h,
            WindowRegistry::MAIN,
            None,
            ide_host::ops::vcs::PatchSource::Commits { commits, reverse: false },
            None,
        )
        .await
    })
    .await
}

/// `vcs_create_patch` (commands.rs:3087) Revisions source: one file's change
/// between two revisions (logPatchRanges' single range).
pub async fn revision_patch(
    host: &Arc<ide_host::Host>,
    before: String,
    after: String,
    path: String,
) -> ide_core::IdeResult<String> {
    on_host(host, move |h| async move {
        vcs::vcs_create_patch(
            &h,
            WindowRegistry::MAIN,
            None,
            ide_host::ops::vcs::PatchSource::Revisions { before, after, paths: vec![path.into()] },
            None,
        )
        .await
    })
    .await
}

/// `vcs_create_patch` Revisions + `vcs_apply_patch` (commands.rs:3299):
/// applySelectedChanges — the patch of the file's change applied to the
/// working tree; false when the patch is empty (runOp's "Nothing to apply").
pub async fn apply_revision_patch(
    host: &Arc<ide_host::Host>,
    before: String,
    after: String,
    path: String,
) -> ide_core::IdeResult<bool> {
    let patch = revision_patch(host, before, after, path).await?;
    if patch.trim().is_empty() {
        return Ok(false);
    }
    on_host(host, move |h| async move { vcs::vcs_apply_patch(&h, WindowRegistry::MAIN, None, patch, None).await })
        .await
        .map(|_| true)
}

/// `vcs_create_patch` Commits reversed + filterPatch + `vcs_apply_patch`:
/// revertSelectedChanges (logChanges.ts:434) — the reverse of the commit's
/// change filtered to the file's paths, applied to the working tree.
pub async fn revert_file_change(
    host: &Arc<ide_host::Host>,
    commit: String,
    paths: Vec<std::path::PathBuf>,
) -> ide_core::IdeResult<()> {
    let patch = on_host(host, {
        let commit = commit.clone();
        move |h| async move {
            vcs::vcs_create_patch(
                &h,
                WindowRegistry::MAIN,
                None,
                ide_host::ops::vcs::PatchSource::Commits { commits: vec![commit], reverse: true },
                None,
            )
            .await
        }
    })
    .await?;
    if patch.trim().is_empty() {
        return Err(ide_core::error::IdeError::internal("Nothing to revert"));
    }
    // filterPatch: keep the hunks whose paths are the file's pair. The
    // host applies with a paths filter (vcs_apply_patch's `paths`).
    let filters: Vec<String> = paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
    on_host(
        host,
        move |h| async move { vcs::vcs_apply_patch(&h, WindowRegistry::MAIN, None, patch, Some(filters)).await },
    )
    .await
    .map(|_| ())
}

/// getFilesFromRevision (logChanges.ts:396) single file: the working file
/// takes the revision content — read `vcs_file_at`, write
/// `fs_create_file_bytes`; a file the change deleted is removed with
/// `fs_delete` when it exists. Paths are joined to the project root by the
/// caller (this op takes absolute paths).
pub async fn get_file_from_revision(
    host: &Arc<ide_host::Host>,
    commit_id: String,
    path: std::path::PathBuf,
    deleted: bool,
) -> ide_core::IdeResult<()> {
    use ide_host::ops::fs;
    if deleted {
        // fs_delete fails on a missing file; kind first, like TS's
        // readWorkingText guard.
        let exists =
            fs::fs_entry_kind(host, path.clone()).await.map(|k| matches!(k, ide_vfs::EntryKind::File)).unwrap_or(false);
        if exists {
            fs::fs_delete(host, WindowRegistry::MAIN, path).await?;
        }
        return Ok(());
    }
    let text = vcs::vcs_file_at(host, WindowRegistry::MAIN, path.clone(), Some(commit_id)).await?.unwrap_or_default();
    let exists =
        fs::fs_entry_kind(host, path.clone()).await.map(|k| matches!(k, ide_vfs::EntryKind::File)).unwrap_or(false);
    if !exists {
        fs::fs_create_file_bytes(
            host,
            WindowRegistry::MAIN,
            path.clone(),
            ide_core::IpcBytes(text.clone().into_bytes()),
        )
        .await?;
    }
    fs::fs_create_file_bytes(host, WindowRegistry::MAIN, path, ide_core::IpcBytes(text.into_bytes())).await
}

/// The extract/drop rewrite over one file's changes
/// (extractSelectedChanges / dropSelectedChanges, rebase.tsx:378/415):
/// extract takes the dedicated `vcs_extract_commit_changes` op, drop the
/// `vcs_operation` DropCommitChanges arm (its only entry point); both with
/// the tip guard built from `vcs_branch_info` (`_parent` is kept for the
/// dialog's range display only).
pub async fn rewrite_file_changes(
    host: &Arc<ide_host::Host>,
    commit: String,
    _parent: Option<String>,
    paths: Vec<std::path::PathBuf>,
    message: String,
    extract: bool,
) -> ide_core::IdeResult<()> {
    let info = branch_info(host).await?;
    let expected_head = ide_vcs::HistoryTip { branch: info.head, commit: info.head_commit.clone().unwrap_or_default() };
    if extract {
        on_host(host, move |h| async move {
            vcs::vcs_extract_commit_changes(&h, WindowRegistry::MAIN, None, commit, expected_head, paths, message).await
        })
        .await
        .map(|_| ())
    } else {
        let op = ide_host::ops::vcs::GitOperation::DropCommitChanges { commit, expected_head, paths };
        operation(host, op).await.map(|_| ())
    }
}
