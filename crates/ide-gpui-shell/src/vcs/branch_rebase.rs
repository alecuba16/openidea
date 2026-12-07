//! Rebase-onto (`vcs.rebaseOntoBranch`, branchRebase.ts) and checkout-and-
//! rebase (`vcs.checkoutAndRebase`, branchOps.ts:1320): the plan build and
//! problem guards as pure data; the popup runs the plans through
//! `vcs_operation` (merge.rs's task-slot precedent) and rolls back with
//! `vcs_restore_head`.

use ide_gpui::platform::i18n::TextCatalogs;

/// A catalog problem: the message key and its placeholder params.
pub type Problem = (&'static str, Vec<(&'static str, String)>);

/// branchRebase.ts:19 `branchRebaseProblem`, the menu hint and guard:
/// rebasing needs a checked-out branch and a non-current target.
pub fn rebase_problem(branch: &str, remote: bool, head: Option<&str>) -> Option<Problem> {
    let head = head?;
    if !remote && head == branch {
        return Some(("Branch '{branchName}' is already the current branch", vec![("branchName", branch.to_string())]));
    }
    None
}

/// rebaseOntoBranch's head guard (branchRebase.ts:20): rebasing needs a
/// checked-out branch.
pub fn head_problem(head: Option<&str>) -> Option<&'static str> {
    head.is_none().then_some("Rebase requires a checked-out branch")
}

/// The planned rebase entry (PlannedRebase, branchRebase.ts:25): the
/// operation the popup runs and the state a rollback restores to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedRebase {
    /// The `rebaseBranch` operation's plan (BranchRebasePlan).
    pub plan: ide_vcs::BranchRebasePlan,
    /// The state recorded for the rollback (`RebaseState`).
    pub state: ide_vcs::RebaseState,
}

/// rebaseOntoBranch's plan build (branchRebase.ts:73-91) for one repo:
/// the guards first (no head / already current / operation in progress /
/// missing commit / branch gone), then the plan over the target's tip.
/// `head` is the repo's `vcs_branch_info`, `branch_tip` the matching row's
/// commit from `vcs_branches`. Returns the catalog key + params of the
/// first problem.
pub fn plan_rebase_onto(
    branch: &str,
    remote: bool,
    head: &ide_vcs::BranchInfo,
    branch_tip: Option<&str>,
) -> Result<PlannedRebase, Problem> {
    if let Some(problem) = head_problem(head.head.as_deref()) {
        return Err((problem, Vec::new()));
    }
    if let Some(problem) = rebase_problem(branch, remote, head.head.as_deref()) {
        return Err(problem);
    }
    if head.operation.is_some() {
        return Err(("Finish the Git operation in {root} before rebasing", vec![("root", String::new())]));
    }
    let Some(head_commit) = head.head_commit.clone() else {
        return Err(("Rebase requires an existing commit", Vec::new()));
    };
    let Some(onto) = branch_tip.map(str::to_string) else {
        return Err(("Branch '{name}' is no longer available", vec![("name", branch.to_string())]));
    };
    let original = ide_vcs::HistoryTip { branch: head.head.clone(), commit: head_commit };
    let target = branch_ref(branch, remote);
    Ok(PlannedRebase {
        plan: ide_vcs::BranchRebasePlan { head: original.clone(), target, onto: onto.clone() },
        state: ide_vcs::RebaseState { original, onto },
    })
}

/// branchOps.ts:672 `branchRef`: the refspec the rebase targets.
pub fn branch_ref(name: &str, remote: bool) -> String {
    if remote { format!("refs/remotes/{name}") } else { format!("refs/heads/{name}") }
}

/// The rollback question's body (runBranchRebases' ask, branchRebase.ts:233):
/// "Roll back the rebase in {repositories}?" over the completed roots.
pub fn rollback_question(repositories: &[String]) -> (String, Vec<(&'static str, String)>) {
    ("Roll back the rebase in {repositories}?".to_string(), vec![("repositories", repositories.join(", "))])
}

/// runBranchRebases' record rule (branchRebase.ts:113-118): a checkout
/// rebase always records, a plain rebase only when the commit moved.
pub fn records_rollback(plan: &ide_vcs::BranchRebasePlan, after: &ide_vcs::HistoryTip) -> bool {
    after.commit != plan.head.commit
}

/// The failure message for a stopped rebase (the onError path that does
/// not pause): conflicts fall through to the stopped-operation banner.
pub fn problem_text(key: &str, params: &[(&'static str, String)], t: &TextCatalogs) -> String {
    let owned: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
    t.tx(key, &owned)
}

/// branchOps.ts:211 `shortRemoteName`: the branch name without the
/// remote prefix, the local name a remote row checks out as.
pub fn short_remote_name(name: &str) -> String {
    name.split_once('/').map(|(_, rest)| rest.to_string()).unwrap_or_else(|| name.to_string())
}

/// checkoutAndRebase's prepared input (branchOps.ts:1328-1338): the row
/// and the repo state the plan builds from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckoutRebaseInput {
    pub branch: String,
    pub remote: bool,
    /// The row's tip (the row's `sourceTip`).
    pub source_tip: String,
    /// The local branch with the same short name, its tip when it exists
    /// (the `branchTip` of branchOps.ts:1370).
    pub branch_tip: Option<String>,
}

/// checkoutAndRebase's prepared plan (branchOps.ts:1394-1410): the
/// `checkoutRebase` operation's plan plus the state the run records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedCheckoutRebase {
    pub plan: ide_vcs::CheckoutRebasePlan,
    pub state: ide_vcs::RebaseState,
}

/// checkoutAndRebase's guard chain over the prepared input
/// (branchOps.ts:1330-1367): operation in progress, no HEAD commit, the
/// row gone, and the short name already checked out. The name-conflict
/// rename prompt (an existing local branch with a different upstream)
/// is the shell's declared deviation: the local name is kept.
pub fn checkout_rebase_problem(
    head: &ide_vcs::BranchInfo,
    input: &CheckoutRebaseInput,
    branch_name: &str,
) -> Option<Problem> {
    if head.operation.is_some() {
        return Some(("Finish the Git operation in {root} before rebasing", vec![("root", String::new())]));
    }
    if head.head_commit.is_none() {
        return Some(("Checkout and Rebase requires an existing commit", Vec::new()));
    }
    // The row's tip is the input's precondition (sourceTip, branchOps.ts:1335).
    if head.head.as_deref() == Some(branch_name) {
        return Some((
            "Branch '{branchName}' is already the current branch",
            vec![("branchName", branch_name.to_string())],
        ));
    }
    let _ = input;
    None
}

/// checkoutAndRebase's divergence (branchOps.ts:1370-1377): a remote
/// row whose local branch tip differs from the source tip and is not
/// its ancestor (merge-base is not the local tip). Pure over the
/// pre-fetched merge-base.
pub fn diverged_local(branch_tip: Option<&str>, source_tip: &str, merge_base: Option<&str>) -> bool {
    branch_tip.is_some_and(|tip| tip != source_tip && merge_base != Some(tip))
}

/// checkoutAndRebase's plan build (branchOps.ts:1394-1409) over the
/// prepared input and the drop decision: the remote's name and tip ride
/// CheckoutRebaseRemote (dropLocalCommits only on the divergent path),
/// the recorded state's commit is the surviving tip.
pub fn plan_checkout_rebase(
    head: &ide_vcs::BranchInfo,
    input: &CheckoutRebaseInput,
    branch_name: &str,
    divergent: bool,
    drop_local_commits: bool,
) -> PlannedCheckoutRebase {
    let base = ide_vcs::HistoryTip { branch: head.head.clone(), commit: head.head_commit.clone().expect("guarded") };
    let drop = drop_local_commits && divergent;
    let original_commit = if drop {
        input.source_tip.clone()
    } else {
        input.branch_tip.clone().unwrap_or_else(|| input.source_tip.clone())
    };
    PlannedCheckoutRebase {
        plan: ide_vcs::CheckoutRebasePlan {
            base,
            branch: branch_name.to_string(),
            branch_tip: input.branch_tip.clone(),
            remote: input.remote.then_some(ide_vcs::CheckoutRebaseRemote {
                name: input.branch.clone(),
                commit: input.source_tip.clone(),
                drop_local_commits: drop,
            }),
        },
        state: ide_vcs::RebaseState {
            original: ide_vcs::HistoryTip { branch: Some(branch_name.to_string()), commit: original_commit },
            onto: head.head_commit.clone().expect("guarded"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(head: Option<&str>, head_commit: Option<&str>, operation: Option<&str>) -> ide_vcs::BranchInfo {
        ide_vcs::BranchInfo {
            head: head.map(Into::into),
            head_commit: head_commit.map(Into::into),
            upstream: None,
            upstream_tracking: None,
            tracked_tip: None,
            ahead: 0,
            behind: 0,
            outgoing: None,
            operation: operation.map(Into::into),
            rebase: None,
        }
    }

    #[test]
    fn rebase_problem_requires_head_and_rejects_current_local() {
        // branchRebaseProblem: no head, and a local target equal to the
        // current branch, are the two refusals.
        assert_eq!(head_problem(None), Some("Rebase requires a checked-out branch"));
        assert_eq!(head_problem(Some("main")), None);
        assert_eq!(
            rebase_problem("main", false, Some("main")).map(|(k, _)| k),
            Some("Branch '{branchName}' is already the current branch")
        );
        assert_eq!(
            rebase_problem("main", true, Some("main")),
            None,
            "a remote named like the head is not the current branch"
        );
        assert_eq!(rebase_problem("dev", false, Some("main")), None);
    }

    #[test]
    fn plan_rebase_onto_guards_then_builds_the_plan() {
        // rebaseOntoBranch's per-root plan: each guard in order, then the
        // BranchRebasePlan over the row's tip with branchRef's refspec.
        let onto = plan_rebase_onto("feature", false, &info(Some("main"), Some("c1"), None), Some("c9"));
        let planned = onto.expect("a clean repo plans");
        assert_eq!(planned.plan.target, "refs/heads/feature");
        assert_eq!(planned.plan.onto, "c9");
        assert_eq!(planned.plan.head.commit, "c1");
        assert_eq!(planned.state.original.branch.as_deref(), Some("main"));

        let remote = plan_rebase_onto("origin/feature", true, &info(Some("main"), Some("c1"), None), Some("c9"));
        assert_eq!(remote.expect("remote rows target refs/remotes").plan.target, "refs/remotes/origin/feature");

        assert_eq!(
            plan_rebase_onto("main", false, &info(Some("main"), Some("c1"), None), Some("c9")).err().map(|(k, _)| k),
            Some("Branch '{branchName}' is already the current branch")
        );
        assert_eq!(
            plan_rebase_onto("feature", false, &info(Some("main"), Some("c1"), Some("merge")), Some("c9"))
                .err()
                .map(|(k, _)| k),
            Some("Finish the Git operation in {root} before rebasing")
        );
        assert_eq!(
            plan_rebase_onto("feature", false, &info(Some("main"), None, None), Some("c9")).err().map(|(k, _)| k),
            Some("Rebase requires an existing commit")
        );
        assert_eq!(
            plan_rebase_onto("feature", false, &info(Some("main"), Some("c1"), None), None).err().map(|(k, _)| k),
            Some("Branch '{name}' is no longer available")
        );
    }

    #[test]
    fn rollback_records_only_when_the_commit_moved() {
        // runBranchRebases' record rule: an unchanged commit means
        // nothing to roll back.
        let head = ide_vcs::HistoryTip { branch: Some("main".into()), commit: "c1".into() };
        let plan = ide_vcs::BranchRebasePlan { head: head.clone(), target: "refs/heads/x".into(), onto: "c2".into() };
        assert!(records_rollback(&plan, &ide_vcs::HistoryTip { branch: None, commit: "c5".into() }));
        assert!(!records_rollback(&plan, &head));
    }

    #[test]
    fn short_remote_name_strips_the_remote_prefix() {
        // branchOps.ts:211: one slash, the rest is the local name.
        assert_eq!(short_remote_name("origin/feature"), "feature");
        assert_eq!(short_remote_name("feature"), "feature");
        assert_eq!(short_remote_name("upstream/a/b"), "a/b");
    }

    #[test]
    fn checkout_rebase_problem_guards_mirror_branchops() {
        // branchOps.ts:1330-1367: operation first, then the missing HEAD
        // commit, then the already-checked-out short name.
        let input = |branch_tip: Option<&str>| CheckoutRebaseInput {
            branch: "origin/feature".into(),
            remote: true,
            source_tip: "c9".into(),
            branch_tip: branch_tip.map(Into::into),
        };
        assert_eq!(
            checkout_rebase_problem(&info(Some("main"), Some("c1"), Some("rebase")), &input(None), "feature")
                .map(|(k, _)| k),
            Some("Finish the Git operation in {root} before rebasing")
        );
        assert_eq!(
            checkout_rebase_problem(&info(Some("main"), None, None), &input(None), "feature").map(|(k, _)| k),
            Some("Checkout and Rebase requires an existing commit")
        );
        assert_eq!(
            checkout_rebase_problem(&info(Some("feature"), Some("c1"), None), &input(None), "feature").map(|(k, _)| k),
            Some("Branch '{branchName}' is already the current branch")
        );
        assert_eq!(checkout_rebase_problem(&info(Some("main"), Some("c1"), None), &input(None), "feature"), None);
    }

    #[test]
    fn diverged_local_needs_a_differing_tip_that_is_not_the_merge_base() {
        // branchOps.ts:1370-1377: only a remote row with a local branch
        // whose tip is neither the source tip nor its own ancestor.
        assert!(diverged_local(Some("c2"), "c9", Some("c1")));
        assert!(!diverged_local(Some("c9"), "c9", Some("c1")), "the local tip is the source tip");
        assert!(!diverged_local(Some("c2"), "c9", Some("c2")), "merge-base equals the tip: not divergent");
        assert!(!diverged_local(None, "c9", None));
    }

    #[test]
    fn plan_checkout_rebase_rides_the_remote_and_the_drop_decision() {
        // branchOps.ts:1394-1409: the remote keeps its name and tip, the
        // drop decision rides CheckoutRebaseRemote and the recorded
        // state's commit is the surviving tip.
        let head = info(Some("main"), Some("c1"), None);
        let input = CheckoutRebaseInput {
            branch: "origin/feature".into(),
            remote: true,
            source_tip: "c9".into(),
            branch_tip: Some("c3".into()),
        };
        let keep = plan_checkout_rebase(&head, &input, "feature", true, false);
        assert_eq!(keep.plan.base.commit, "c1");
        assert_eq!(keep.plan.branch, "feature");
        assert_eq!(keep.plan.branch_tip.as_deref(), Some("c3"));
        let remote = keep.plan.remote.as_ref().unwrap();
        assert_eq!(remote.name, "origin/feature");
        assert_eq!(remote.commit, "c9");
        assert!(!remote.drop_local_commits);
        assert_eq!(keep.state.original.commit, "c3", "Use Local Branch records the local tip");
        let drop = plan_checkout_rebase(&head, &input, "feature", true, true);
        assert!(drop.plan.remote.as_ref().unwrap().drop_local_commits);
        assert_eq!(drop.state.original.commit, "c9", "Drop Local Commits records the remote tip");
        let local_input = CheckoutRebaseInput { branch: "feature".into(), remote: false, ..input };
        let local = plan_checkout_rebase(&head, &local_input, "feature", false, true);
        assert_eq!(local.plan.remote, None, "a local row carries no remote");
    }
}
