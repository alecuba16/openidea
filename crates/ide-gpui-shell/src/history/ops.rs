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
