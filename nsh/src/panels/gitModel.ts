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

export type CommitPick =
  | "copy-revision"
  | "copy-message"
  | "create-patch"
  | "cherry-pick"
  | { kind: "checkout-branch"; name: string }
  | "checkout-revision"
  | "create-branch"
  | "reset"
  | "revert"
  | "undo-commit"
  | "edit-message"
  | "new-tag";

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
 * reference's `Checkout Revision '<id>'` label.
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
    { value: "copy-message", label: "Copy Commit Message" },
    { value: "create-patch", label: "Create Patch" },
    { value: "cherry-pick", label: "Cherry-Pick" },
    { kind: "separator" },
    ...checkout,
    { kind: "separator" },
    { value: "reset", label: "Reset Current Branch to Here…" },
    { value: "revert", label: "Revert Commit" },
    { value: "undo-commit", label: "Undo Commit…" },
    { value: "edit-message", label: "Edit Commit Message…" },
    { kind: "separator" },
    { value: "create-branch", label: "New Branch…" },
    { value: "new-tag", label: "New Tag…" },
  ];
}

/** What `vcs_log_details` answers; only the fields this port shows. */
export type LogDetails = {
  message: string;
  containingBranches: string[];
};

/** What `vcs_commit_files` answers. */
export type CommitFile = {
  path: string;
  kind: "added" | "modified" | "deleted" | "renamed" | "untracked" | "ignored" | "conflicted";
  oldPath: string | null;
};

/** The detail view of one commit, shaped from three commands' answers. */
export type CommitDetails = {
  commit: LogCommit;
  message: string;
  branches: string[];
  files: CommitFile[];
};

/** Collates the log row's commit with `vcs_log_details` and `vcs_commit_files`. */
export function commitDetails(commit: LogCommit, details: LogDetails | null, files: CommitFile[]): CommitDetails {
  return {
    commit,
    message: details?.message ?? commit.message ?? commit.summary,
    branches: details?.containingBranches ?? [],
    files,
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
