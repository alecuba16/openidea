/**
 * The Git window's pure helpers: the commit menu, the details view's shaping and
 * the branch picker's rows. Kept out of `git.tsx` so each has a test, as the
 * other panels' `*Model` modules are.
 *
 * The menu copies the reference's commit menu (desktop `src/features/vcs/log/
 * commitMenu.ts` plus the `vcs.log.*` titles in `historyActions.tsx`), reduced
 * to what this port's backend commands cover. Everything else the reference
 * offers is refused in `git.tsx`'s header, with the reason.
 */
import type { ContextMenuItem } from "../ui/contextMenu";

/** What `vcs_log` answers for one commit, as `git.tsx` asks for it. */
export type LogCommit = {
  id: string;
  shortId: string;
  author: string;
  summary: string;
  message?: string;
  /** Decoration labels: short branch names, `origin/name`, `tag: v1`, `HEAD`. */
  refs?: string[];
};

/**
 * The log row the wire returns beyond what the row draws: the fields the
 * details pane and the parent navigation read, as the reference's `Commit`
 * carries them (src/bindings.ts `Commit_Serialize`).
 */
export type LogCommitMeta = {
  parents: string[];
  email: string | null;
  timeMs: number | null;
};

export type CommitPick =
  | "copy-revision"
  | "maximize-message"
  | "copy-message"
  | "create-patch"
  | "cherry-pick"
  | { kind: "checkout-branch"; name: string }
  | "checkout-revision"
  | "show-repository-at-revision"
  | "compare-with-local"
  | "create-branch"
  | "reset"
  | "revert"
  | "undo-commit"
  | "edit-message"
  | "new-tag"
  | "go-to-parent"
  | "go-to-child"
  | "view-in-browser";

/**
 * The local branches whose tip is this commit, for the Checkout submenu the
 * reference builds from the same data. `refs` labels are short names, and
 * `origin/name` or `tag: v1` are not local branches to check out.
 */
export function containingBranches(refs: string[] | undefined): string[] {
  return (refs ?? []).filter((ref) => ref !== "HEAD" && !ref.includes("/") && !ref.startsWith("tag: "));
}

/**
 * The commit menu, in the reference's order, named as the reference names the
 * actions. With no containing branch the single Checkout row takes the
 * reference's `Checkout Revision '<id>'` label. The entries this port runs sit
 * where `commitMenu.ts` puts them; the ones it cannot are absent, each refused
 * in `git.tsx`'s header with the reason.
 */
export function commitMenuItems(shortId: string, branches: string[]): Array<ContextMenuItem<CommitPick>> {
  const checkout: Array<ContextMenuItem<CommitPick>> = branches.length
    ? [
        {
          label: "Checkout",
          submenu: [
            ...branches.map((name): ContextMenuItem<CommitPick> => ({
              label: name,
              value: { kind: "checkout-branch", name },
            })),
            { label: `Revision '${shortId}'`, value: "checkout-revision" },
          ],
        } as ContextMenuItem<CommitPick>,
      ]
    : [{ label: `Checkout Revision '${shortId}'`, value: "checkout-revision" }];
  return [
    { value: "copy-revision", label: "Copy Revision Number" },
    { value: "maximize-message", label: "Maximize Commit Message" },
    { value: "copy-message", label: "Copy Commit Message" },
    { value: "create-patch", label: "Create Patch…" },
    { value: "cherry-pick", label: "Cherry-Pick" },
    { kind: "separator" },
    ...checkout,
    { value: "show-repository-at-revision", label: "Show Repository at Revision" },
    { value: "compare-with-local", label: "Compare with Local" },
    { kind: "separator" },
    { value: "reset", label: "Reset Current Branch to Here…" },
    { value: "revert", label: "Revert Commit" },
    { value: "undo-commit", label: "Undo Commit…" },
    { value: "edit-message", label: "Edit Commit Message…" },
    { kind: "separator" },
    { value: "create-branch", label: "New Branch…" },
    { value: "new-tag", label: "New Tag…" },
    { kind: "separator" },
    { value: "go-to-child", label: "Go to Child Commit" },
    { value: "go-to-parent", label: "Go to Parent Commit" },
    { kind: "separator" },
    { value: "view-in-browser", label: "View in Browser" },
  ];
}

/** What `vcs_log_details` answers. */
export type LogDetails = {
  message: string;
  containingBranches: string[];
  /** Git's verification code: G/U good, B bad, E error, N unsigned, X/Y expired, R revoked. */
  signature: string;
  signer: string;
  key: string;
  fingerprint: string;
};

/**
 * The signature code as the reference's `signatureLabel` words it
 * (src/features/vcs/log/CommitMessage.tsx:293).
 */
export function signatureLabel(code: string): string {
  return (
    (
      {
        G: "Verified",
        U: "Good signature with unknown trust",
        B: "Bad signature",
        E: "Could not verify",
        N: "Unsigned",
        X: "Expired signature",
        Y: "Expired signing key",
        R: "Revoked signing key",
      } as Record<string, string>
    )[code] ?? "Could not verify"
  );
}

/** The details pane's signature line, as `CommitMessage` words it: label, then the signer. */
export function signatureText(details: LogDetails): string {
  const label = signatureLabel(details.signature);
  return details.signer ? `${label} · ${details.signer}` : label;
}

/**
 * The tooltip of the signature line, as the reference's `signatureDescription`
 * words it: the label, the signer, then the fingerprint or the key.
 */
export function signatureDescription({ signature, signer, fingerprint, key }: LogDetails): string {
  return [
    signatureLabel(signature),
    signer && `Signed by ${signer}`,
    fingerprint ? `Key fingerprint ${fingerprint}` : key && `Signing key ${key}`,
  ]
    .filter(Boolean)
    .join("\n");
}

/** What `vcs_commit_files` answers. */
export type CommitFile = {
  path: string;
  kind: "added" | "modified" | "deleted" | "renamed" | "untracked" | "ignored" | "conflicted";
  oldPath: string | null;
};

/** The detail view of one commit, shaped from three commands' answers. */
export type CommitDetails = {
  commit: LogCommit & LogCommitMeta;
  message: string;
  branches: string[];
  files: CommitFile[];
  signature: string | null;
};

/** Collates the log row's commit with `vcs_log_details` and `vcs_commit_files`. */
export function commitDetails(
  commit: LogCommit & LogCommitMeta,
  details: LogDetails | null,
  files: CommitFile[],
): CommitDetails {
  return {
    commit,
    message: details?.message ?? commit.message ?? commit.summary,
    branches: details?.containingBranches ?? [],
    files,
    signature: details ? signatureText(details) : null,
  };
}

/** The letter badge a commit's changed file shows, as the change list does. */
export const FILE_BADGE: Record<CommitFile["kind"], string> = {
  added: "A",
  modified: "M",
  deleted: "D",
  renamed: "R",
  untracked: "U",
  ignored: "I",
  conflicted: "C",
};

/** What `vcs_branches` answers, as `git.tsx` asks for it. */
export type Branch = {
  name: string;
  remote: boolean;
  current: boolean;
  /** The upstream's full tracking name, `origin/main`; null when the branch tracks none. */
  upstream: string | null;
};

/** The picker rows for branch switching: local first, the current one marked. */
export function branchPickItems(branches: Branch[]) {
  return [...branches]
    .sort((a, b) => Number(a.remote) - Number(b.remote) || a.name.localeCompare(b.name))
    .map((b) => ({
      key: b.name,
      label: b.name,
      detail: b.current ? "current" : b.remote ? "remote" : undefined,
      value: b,
    }));
}

/**
 * The full ref of a branch, so a tag of the same name isn't taken instead
 * (`branchRef`, branchOps.ts:705).
 */
export function branchRef(name: string, remote: boolean): string {
  return remote ? `refs/remotes/${name}` : `refs/heads/${name}`;
}

/**
 * The branch rows' menu, in `branchMenu`'s order for a local branch the wire
 * can act on, named as the reference names them (src/features/vcs/branchMenu.ts).
 * `current` names the branch Compare with '<current>' reads.
 */
export type BranchPick =
  | "checkout"
  | { kind: "new-branch"; name: string }
  | "worktree"
  | "compare"
  | "show-diff"
  | "update"
  | "push"
  | "rename"
  | "copy-name"
  | "favorite"
  | "history"
  | "delete";

export function branchMenuItems(branch: Branch, current: string | null): Array<ContextMenuItem<BranchPick>> {
  const ref = branch.name;
  if (branch.current) {
    return [
      { label: `New Branch from '${ref}'…`, value: { kind: "new-branch", name: ref } },
      { value: "worktree", label: `New Worktree from '${ref}'…` },
      { kind: "separator" },
      { value: "show-diff", label: "Show Diff with Working Tree" },
      { kind: "separator" },
      { value: "update", label: "Update", disabled: !branch.upstream },
      { value: "push", label: "Push…" },
      { kind: "separator" },
      { value: "rename", label: "Rename…" },
      { value: "copy-name", label: "Copy Branch Name" },
      { value: "favorite", label: "Remove from Favorites" },
      { value: "history", label: "Show History" },
    ];
  }
  return [
    { value: "checkout", label: "Checkout" },
    { label: `New Branch from '${ref}'…`, value: { kind: "new-branch", name: ref } },
    { value: "worktree", label: `New Worktree from '${ref}'…` },
    { kind: "separator" },
    // The reference's `cur` falls back to HEAD; a missing current branch
    // leaves nothing to name, so the entry waits disabled.
    { value: "compare", label: `Compare with '${current ?? "HEAD"}'`, disabled: !current },
    { value: "show-diff", label: "Show Diff with Working Tree" },
    { value: "history", label: "Show History" },
    { kind: "separator" },
    { value: "update", label: "Update", disabled: !branch.upstream },
    { value: "push", label: "Push…" },
    { kind: "separator" },
    { value: "rename", label: "Rename…" },
    { value: "copy-name", label: "Copy Branch Name" },
    { value: "favorite", label: "Add to Favorites" },
    { value: "delete", label: "Delete" },
  ];
}

/**
 * The Date filter's presets, as the reference's `DATE_OPTIONS` label them
 * (src/features/vcs/log/FilterBar.tsx:44).
 */
export const DATE_OPTIONS: { label: string; days: number }[] = [
  { label: "Last 24 Hours", days: 1 },
  { label: "Last 7 Days", days: 7 },
  { label: "Last 30 Days", days: 30 },
  { label: "Last Year", days: 365 },
];

/** A day, as the Date filter's presets count it. */
export const DAY_MS = 86_400_000;

/**
 * The filter set the Recent Filters menu lists and reapplies, shaped as the
 * reference's `recentLogFilters` keeps it.
 */
export type RecentFilters = {
  text: string;
  author: string | null;
  branch: string | null;
  date: string | null;
  paths: string[];
};

/**
 * The Recent Filters row's label, as the reference's `FilterBar` joins the set
 * filters with " · " and words an empty set "All commits".
 */
export function recentFiltersLabel(f: RecentFilters): string {
  const parts = [f.branch, f.author, f.text, f.date, f.paths.join(", ")].filter(Boolean);
  return parts.join(" · ") || "All commits";
}
