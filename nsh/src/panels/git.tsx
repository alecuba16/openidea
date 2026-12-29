/**
 * The Git tool window: working-copy changes as the reference's change tree,
 * recent commits, a commit box, a commit detail view and the branch tree.
 *
 * Ported from the desktop app's VCS tool window: the changes draw as the
 * reference's `buildChangeTree` (Merge Conflicts, Staged Changes, Unstaged
 * Changes, Unversioned Files, Ignored Files, files under their directories) and
 * the branch tree as its `buildBranchTree` (HEAD, Local, Remote per remote,
 * Tags), both on the shell's Tree primitive with real nesting and expansion.
 * Data comes from `vcs_status` / `vcs_log` / `vcs_branches` / `vcs_tags`; the
 * backend's `vcsChanged` event refreshes them, so no polling.
 *
 * Pressing a log row opens that commit's details (`vcs_log_details` for the
 * message, `vcs_commit_files` for the changed files), as the reference's log
 * does in its details pane. The commit row's context menu copies the
 * reference's `commitMenu.ts` names, reduced to the commands this port's
 * backend answers; refused, because no command or dialog backs them here:
 * Maximize Commit Message, Show Repository at Revision, Compare with Local,
 * Compare Versions, Show in Git Log, Drop Commit, Squash/Fixup, Push All up to
 * Here, Interactive Rebase, Rebase Current Branch onto Selected Commit (the
 * reference runs it through a rebase plan dialog this port has no surface
 * for), Go to Child/Parent Commit (log graph navigation), Toggle Commit
 * Bookmark and View in Browser (no browser surface, no `vcs_web_url`
 * command). The `vcs.log.newBranch` and `vcs.log.newTag` actions exist in
 * `shell.ts` as `vcs.newBranch` / `vcs.newTag`, so the menu runs those action
 * ids instead of inventing new ones.
 *
 * The branch rows reduce the reference's branch menu to what this wire runs:
 * checkout (a double press, as the reference's double click), delete, copy
 * name, new branch from here. New Branch Here and the branch picker share
 * `vcs_create_branch` / `vcs_checkout`. The reference's Update Selected
 * (fetch + fast-forward), favorites (no `vcs_favorite_branches` command),
 * Rename Branch (`vcs_rename_branch` exists, no dialog surface wired for it
 * here) and its filter-to-log behaviour are left out.
 *
 * The window's header carries the reference's content tabs (`GitTabs` over
 * `gitTabs.ts`, here in `gitTabs.ts`): Local Changes, Log, Worktrees, in
 * IntelliJ's order. What the model leaves out and why is written there; the
 * Worktrees body is the reference's `WorktreesPanel` reduced to this wire's
 * `vcs_worktrees` / `vcs_add_worktree` / `vcs_remove_worktree` /
 * `vcs_move_worktree` / `vcs_set_worktree_locked` / `vcs_prune_worktrees`.
 * Open in New Window (one window is all this shell has) and the worktree
 * review column (no GitHub review surface) are left out.
 */
import { computed, effect, signal, Clipboard, Image, List, Text, token, View } from "nsh";
import { Button, Input, Tooltip, Tree, AlertDialog, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import { runAction } from "../platform/actions";
import { notify } from "../platform/notifications";
import { openFile } from "../editor/EditorArea";
import { promptText } from "../editor/promptText";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { pickOne } from "../ui/pickOne";
import { metrics } from "../ui/metrics";
import { iconFor } from "../workbench/icons";
import { deletePath } from "./project";
import { projectRoot } from "./projectRoot";
import { TabStrip } from "./panelTabs";
import { gitTabs, shownTab, worktreeName, type GitTab } from "./gitTabs";
import {
  branchPickItems,
  commitDetails,
  commitMenuItems,
  containingBranches,
  FILE_BADGE,
  type Branch,
  type CommitDetails,
  type CommitFile,
  type CommitPick,
  type LogDetails,
} from "./gitModel";
import {
  buildBranchTree,
  buildChangeTree,
  defaultExpandedKeys,
  type BranchTreeNode,
  type ChangeKind,
  type ChangeNode,
  type FileStatus,
} from "./gitTree";
import type { Panel } from "./types";

type Commit = {
  id: string;
  shortId: string;
  author: string;
  summary: string;
  message?: string;
  refs?: string[];
};

const KIND_BADGE: Record<ChangeKind, string> = {
  added: "A",
  modified: "M",
  deleted: "D",
  renamed: "R",
  untracked: "U",
  ignored: "I",
  conflicted: "C",
};

const KIND_CLASS: Record<ChangeKind, string> = {
  added: "text-vcs-added",
  modified: "text-vcs-modified",
  deleted: "text-vcs-deleted",
  renamed: "text-vcs-modified",
  untracked: "text-vcs-untracked",
  ignored: "text-vcs-ignored",
  conflicted: "text-vcs-conflict",
};

const files = signal<FileStatus[]>([]);
const commits = signal<Commit[]>([]);
const message = signal("");
const error = signal("");
const busy = signal(false);
/** The checked-out branch's name, null while detached or unknown. */
const currentBranch = signal<string | null>(null);

/** The commit whose details the panel shows, or null for the list. */
const detailsFor = signal<string | null>(null);
const details = signal<CommitDetails | null>(null);
const detailsLoading = signal(false);

/** The branch tree's data, loaded once the panel opens and on every refresh. */
const branches = signal<readonly Branch[]>([]);
const tags = signal<readonly string[]>([]);

/** A worktree of the repository, `vcs_worktrees`' `Worktree`. */
type Worktree = {
  path: string;
  head: string | null;
  branch: string | null;
  main: boolean;
  locked: boolean;
  prunable: boolean;
  submodule?: boolean;
};

/** The Worktrees tab's list, loaded when the panel opens and on every refresh. */
const worktrees = signal<readonly Worktree[]>([]);

/** The Worktrees tab's selected row, owned here as the keyboard moves. */
const worktreeSelected = signal<string | null>(null);

/** The content tab the window shows, as the reference's `useGitLog` store keeps it. */
const gitTab = signal<GitTab>("log");

/** Switches the window's content tab, as the reference's `selectGitTab` does. */
export function setGitTab(tab: GitTab) {
  gitTab.set(tab);
}

/** The content tab shown, for the header and the tests to read. */
export function currentGitTab(): GitTab {
  return shownTab(gitTab(), gitTabs()) as GitTab;
}

/**
 * The log filters, as the reference's FilterBar keeps them. Only the ones the
 * backend's `LogQuery` really has a field for; the reference's Date and Paths
 * filters are left out (no dialog to pick a range or a tree with) and its
 * Regex / Match Case toggles come with the message field once a control for
 * them exists. Kept lowercase-free: the backend matches as it is told.
 */
const logText = signal("");
const logAuthor = signal("");
const logBranch = signal<string | null>(null);

/** The `LogQuery` the log runs with, built from the filters above. */
export function logQuery(): {
  text: string | null;
  author: string | null;
  branch: string | null;
  skip: number;
  limit: number;
} {
  return {
    text: logText() || null,
    author: logAuthor() || null,
    branch: logBranch(),
    skip: 0,
    limit: 20,
  };
}

/** Sets the branch filter and reloads, as the reference's Branch picker does. */
export async function setLogBranchFilter(branch: string | null) {
  logBranch.set(branch);
  await refresh();
}

/** Sets the message or author filter and reloads, debounced as the reference's field does (300ms). */
let textFilterTimer: ReturnType<typeof setTimeout> | null = null;
export function setLogTextFilter(field: "text" | "author", value: string) {
  if (field === "text") logText.set(value);
  else logAuthor.set(value);
  if (textFilterTimer) clearTimeout(textFilterTimer);
  textFilterTimer = setTimeout(() => {
    textFilterTimer = null;
    void refresh();
  }, 300);
}

/** Deletes the row's file through the project tree's flow; the vcsChanged event reloads the status. */
async function deleteFile(path: string) {
  if (!(await deletePath(path))) return;
  await refresh();
}

async function refresh() {
  try {
    files.set(await call(invoke<FileStatus[]>("vcs_status")));
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
  try {
    const list = await call(invoke<Commit[]>("vcs_log", { repo: null, query: logQuery() }));
    commits.set(list);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
  try {
    const info = await call(invoke<{ head: string | null }>("vcs_branch_info", { repo: null }));
    currentBranch.set(info.head);
  } catch {
    // A project without git has no branch to name; the bar says so itself.
  }
  try {
    const list = await call(invoke<Branch[]>("vcs_branches", { repo: null }));
    branches.set(list);
  } catch {
    // The branch tree stays empty rather than guessing refs.
  }
  try {
    tags.set(await call(invoke<string[]>("vcs_tags", { repo: null })));
  } catch {
    // Tags are optional decoration of the branch tree.
  }
  try {
    worktrees.set(await call(invoke<Worktree[]>("vcs_worktrees", { repo: null })));
  } catch {
    // A project without git has no worktrees; the tab's own refresh reports errors.
  }
}

async function commit() {
  const text = message().trim();
  if (!text || busy()) return;
  busy.set(true);
  error.set("");
  try {
    await call(
      invoke("vcs_commit", {
        repo: null,
        message: text,
        options: { amend: false, signOff: false, author: null, runHooks: true },
        request: nextRequestId(),
      }),
    );
    message.set("");
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  } finally {
    busy.set(false);
  }
}

/** The FileStatus a change row stands for, looked up again at pick time so the row's data is fresh. */
function statusOf(path: string): FileStatus | undefined {
  return files().find((f) => f.path === path);
}

/** Stages or unstages the row's file, as the commit view's Stage / Unstage do. */
async function setStaged(path: string, staged: boolean) {
  try {
    await call(staged ? invoke("vcs_stage", { paths: [path] }) : invoke("vcs_unstage", { paths: [path] }));
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Discards the row's file's working-copy changes, behind the same confirmation as `vcs.rollback`. */
async function rollback(path: string) {
  const file = statusOf(path);
  const label = file?.relPath ?? path;
  const confirmed = await AlertDialog.show({
    title: "Rollback",
    description: `Discard the changes of ${label}? This cannot be undone.`,
    actions: [
      { id: "rollback", label: "Rollback", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "rollback") return;
  try {
    await call(invoke("vcs_restore_unstaged", { paths: [path] }));
    await call(invoke("vcs_unstage", { paths: [path] }));
    await call(invoke("vcs_discard", { paths: [path] }));
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

type ChangePick = "jump" | "stage" | "unstage" | "rollback" | "delete" | "copy-path" | "copy-name";

/** A changed file's menu, as the reference's commit view has, reduced to the commands nsh can run. */
function showChangeMenu(path: string, at: { x: number; y: number }) {
  const file = statusOf(path);
  // Untracked and ignored files have no working-copy changes to roll back.
  const rollbackable = file
    ? file.unstaged !== null && file.unstaged !== "untracked" && file.unstaged !== "ignored"
    : false;
  const items: Array<ContextMenuItem<ChangePick>> = [
    { value: "jump", label: "Jump to Source" },
    { kind: "separator" },
    { value: "stage", label: "Stage", disabled: !file?.unstaged },
    { value: "unstage", label: "Unstage", disabled: !file?.staged },
    { value: "rollback", label: "Rollback…", disabled: !rollbackable },
    { kind: "separator" },
    { value: "delete", label: "Delete…" },
    { value: "copy-path", label: "Copy Path" },
    { value: "copy-name", label: "Copy File Name" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "jump") void openFile(path);
    else if (picked === "stage") void setStaged(path, true);
    else if (picked === "unstage") void setStaged(path, false);
    else if (picked === "rollback") void rollback(path);
    else if (picked === "delete") void deleteFile(path);
    else if (picked === "copy-path") void Clipboard.writeText(path);
    else if (picked === "copy-name") {
      const file = statusOf(path);
      void Clipboard.writeText(file?.relPath.split("/").pop() ?? path);
    }
  });
}

/** The log row's commit, looked up again at press time so a stale row cannot open a gone commit. */
function commitOf(id: string): Commit | undefined {
  return commits().find((c) => c.id === id);
}

/** Opens one commit's details, as the reference's log details pane does. */
async function openDetails(id: string) {
  const commit = commitOf(id);
  if (!commit) return;
  detailsFor.set(id);
  details.set(null);
  detailsLoading.set(true);
  error.set("");
  try {
    const logDetails = await call(invoke<LogDetails | null>("vcs_log_details", { repo: null, revision: id }));
    const commitFiles = await call(invoke<CommitFile[]>("vcs_commit_files", { repo: null, commit: id }));
    if (detailsFor() !== id) return;
    details.set(commitDetails(commit, logDetails, commitFiles));
  } catch (e) {
    if (detailsFor() === id) error.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (detailsFor() === id) detailsLoading.set(false);
  }
}

function closeDetails() {
  detailsFor.set(null);
  details.set(null);
  detailsLoading.set(false);
}

/**
 * The absolute path of a repo-relative path, as `compare.tsx` resolves it: the
 * index answers the paths the document API accepts, and the project root is
 * not the repository root when one sits inside the other.
 */
async function absPath(repoRelative: string): Promise<string> {
  const name = repoRelative.split("/").pop() ?? repoRelative;
  const matches = await call(
    invoke<Array<{ path: string; relPath: string }>>("find_files", { query: name, limit: 200 }),
  );
  const exact =
    matches.find((m) => m.relPath === repoRelative) ?? matches.find((m) => m.path.endsWith(`/${repoRelative}`));
  return exact?.path ?? repoRelative;
}

/** Opens a commit's changed file, at its current working-tree state. */
async function openCommitFile(file: CommitFile) {
  try {
    await openFile(await absPath(file.path));
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Runs a `GitOperation` through the streaming `vcs_operation` command, as `shell.ts` does. */
async function runOperation(op: Record<string, unknown>, done: string) {
  try {
    await call(
      invokeStream<unknown>("vcs_operation", { request: nextRequestId(), repo: null, op }, "onOutput", () => {}),
    );
    notify({ kind: "info", text: done });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Asks for one line of text, as `shell.ts`'s dialogs do. */
async function askText(title: string, description: string, placeholder: string): Promise<string | null> {
  const result = await promptText({
    title,
    description,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { placeholder, required: true, selectTextOnFocus: true },
  });
  if (result.action !== "ok") return null;
  return result.value?.trim() || null;
}

/** Checks a branch out and reports the outcome the way `performCheckout` does. */
async function checkoutBranch(branch: string) {
  try {
    const outcome = await call(
      invoke<{ kind: string }>("vcs_checkout", {
        repo: null,
        branch,
        create: false,
        options: null,
        shelfBatch: null,
      }),
    );
    if (outcome.kind === "done") notify({ kind: "info", text: `Checked out ${branch}` });
    else if (outcome.kind === "localChanges" || outcome.kind === "conflicts")
      notify({ kind: "warn", text: `Checkout of ${branch} needs local changes resolved first` });
    else notify({ kind: "warn", text: `Checkout of ${branch}: ${outcome.kind}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Branch switching: pick a branch from `vcs_branches`, as the reference's branch picker does. */
async function switchBranch() {
  try {
    const list = await call(invoke<Branch[]>("vcs_branches", { repo: null }));
    if (!list.length) {
      notify({ kind: "info", text: "No branches" });
      return;
    }
    const picked = await pickOne({
      title: "Checkout Branch",
      items: branchPickItems(list),
      empty: "No branches",
    });
    if (picked) await checkoutBranch(picked.name);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Creates a branch starting at a commit and checks it out, as `vcs.log.newBranch` does. */
async function newBranchAt(commit: Commit) {
  const name = await askText("New Branch", `Starting at ${commit.shortId}`, "branch name");
  if (!name) return;
  try {
    await call(
      invoke("vcs_create_branch", {
        repo: null,
        name,
        start: commit.id,
        checkout: true,
        overwrite: null,
        expectedTip: null,
        options: null,
        shelfBatch: null,
      }),
    );
    notify({ kind: "info", text: `Branch ${name} checked out` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** A commit row's menu, as the reference's log has, reduced to the commands nsh can run. */
function showCommitMenu(id: string, at: { x: number; y: number }) {
  const commit = commitOf(id);
  if (!commit) return;
  const menuBranches = containingBranches(commit.refs);
  const items = commitMenuItems(commit.shortId, menuBranches);
  void showContextMenu<CommitPick>({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    // A branch row switches to its branch; only the revision row detaches.
    if (typeof picked === "object") {
      void checkoutBranch(picked.name);
      return;
    }
    if (picked === "copy-revision") void Clipboard.writeText(id);
    else if (picked === "copy-message") void Clipboard.writeText(commit.message ?? commit.summary);
    else if (picked === "create-patch") void createCommitPatch(id);
    else if (picked === "cherry-pick")
      void runOperation({ op: "cherryPick", commits: [id] }, `Cherry-picked ${commit.shortId}`);
    else if (picked === "checkout-revision") void checkoutRevision(commit);
    else if (picked === "create-branch") void newBranchAt(commit);
    else if (picked === "reset") void resetTo(commit, at);
    else if (picked === "revert") void runOperation({ op: "revert", commits: [id] }, `Reverted ${commit.shortId}`);
    else if (picked === "undo-commit") void undoCommit(commit);
    else if (picked === "edit-message") void editMessage(commit);
    else if (picked === "new-tag") void newTagAt(commit);
  });
}

/** Checks a revision out detached, as the reference's `checkoutDetached` does. */
async function checkoutRevision(commit: Commit) {
  try {
    const outcome = await call(
      invoke<{ kind: string }>("vcs_checkout", {
        repo: null,
        branch: `${commit.id}^{commit}`,
        create: false,
        options: null,
        shelfBatch: null,
      }),
    );
    if (outcome.kind === "done") notify({ kind: "info", text: `Checked out ${commit.shortId} (detached HEAD)` });
    else if (outcome.kind === "localChanges" || outcome.kind === "conflicts")
      notify({ kind: "warn", text: `Checkout of ${commit.shortId} needs local changes resolved first` });
    else notify({ kind: "warn", text: `Checkout of ${commit.shortId}: ${outcome.kind}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Reset Current Branch to Here, mode chosen at the press point as the reference's reset dialog offers. */
async function resetTo(commit: Commit, at: { x: number; y: number }) {
  const picked = await showContextMenu({
    x: at.x,
    y: at.y,
    items: [
      { value: "soft", label: "Soft" },
      { value: "mixed", label: "Mixed" },
      { value: "hard", label: "Hard" },
      { value: "keep", label: "Keep" },
    ],
  });
  if (picked === null) return;
  const confirmed = await AlertDialog.show({
    title: "Reset Current Branch to Here",
    description: `Reset the current branch to ${commit.shortId} (${picked})?`,
    actions: [
      { id: "reset", label: "Reset", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "reset") return;
  void runOperation({ op: "reset", commit: commit.id, mode: picked }, `Reset to ${commit.shortId}`);
}

/** Undo Commit, behind the same confirmation the reference asks for. */
async function undoCommit(commit: Commit) {
  const confirmed = await AlertDialog.show({
    title: "Undo Commit",
    description: `Undo ${commit.shortId}? Its changes stay staged.`,
    actions: [
      { id: "undo", label: "Undo Commit", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "undo") return;
  try {
    await call(invoke<string>("vcs_undo_commit", { repo: null, commit: commit.id }));
    notify({ kind: "info", text: `Undid ${commit.shortId}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Edit Commit Message, asked for as the reference's dialog does. */
async function editMessage(commit: Commit) {
  const text = await askText("Edit Commit Message", commit.shortId, commit.message ?? commit.summary);
  if (!text) return;
  try {
    await call(invoke("vcs_reword", { repo: null, commit: commit.id, message: text }));
    notify({ kind: "info", text: `Reworded ${commit.shortId}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** New Tag on a commit, as `vcs.log.newTag` targets it. */
async function newTagAt(commit: Commit) {
  const name = await askText("New Tag", `On ${commit.shortId}`, "tag name");
  if (!name) return;
  try {
    await call(invoke("vcs_create_tag", { repo: null, name, commit: commit.id, message: null, force: false }));
    notify({ kind: "info", text: `Tag ${name} created` });
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** The patch of one commit's changes, on the clipboard as `vcs.createPatch` puts it. */
async function createCommitPatch(id: string) {
  try {
    const patch = await call(
      invoke<string>("vcs_create_patch", {
        repo: null,
        source: { from: "commits", commits: [id], reverse: false },
        base: null,
      }),
    );
    await Clipboard.writeText(patch);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

// --- the panel's trees ------------------------------------------------------------

/** The change tree, rebuilt per status as the reference's `buildChangeTree` builds it. */
const changeRoots = computed(() => buildChangeTree(files()));

/** Every change node by key, for the row renderer's lookups. */
const changeById = computed(() => {
  const map = new Map<string, ChangeNode>();
  const walk = (nodes: readonly ChangeNode[]) => {
    for (const n of nodes) {
      map.set(n.key, n);
      if (n.children) walk(n.children);
    }
  };
  walk(changeRoots());
  return map;
});

/** The commits by tree id, one row per log entry under the Commits group. */
const commitById = computed(() => new Map(commits().map((c) => [`commit:${c.id}`, c])));

/** The change tree's items: the change roots, then the log as its Commits group. */
const changeItems = computed((): TreeItem[] => {
  const toItems = (nodes: readonly ChangeNode[]): TreeItem[] =>
    nodes.map((n) => ({ id: n.key, label: n.label, children: n.children ? toItems(n.children) : undefined }));
  const log: TreeItem[] = [
    {
      id: "group:commits",
      label: "Commits",
      children: commits().map((c) => ({ id: `commit:${c.id}`, label: c.summary })),
    },
  ];
  return [...toItems(changeRoots()), ...(commits().length ? log : [])];
});

/** The Log tab's items: the Commits group alone, the log pane the reference's Log tab is. */
const logItems = computed((): TreeItem[] => [
  {
    id: "group:commits",
    label: "Commits",
    children: commits().map((c) => ({ id: `commit:${c.id}`, label: c.summary })),
  },
]);

/** Every expandable key of the change tree plus the Commits group. */
function changeFolderKeys(): string[] {
  const keys: string[] = [];
  const walk = (nodes: readonly ChangeNode[]) => {
    for (const n of nodes) {
      if (n.children) {
        keys.push(n.key);
        walk(n.children);
      }
    }
  };
  walk(changeRoots());
  if (commits().length) keys.push("group:commits");
  return keys;
}

/**
 * The change folders the user collapsed; every group starts open, as the
 * reference's own tree does, and the Commits group follows the same rule.
 */
const changeCollapsed = signal<ReadonlySet<string>>(new Set());
const changeExpanded = computed(() => changeFolderKeys().filter((k) => !changeCollapsed().has(k)));

/** The change tree's selected row, owned here as the keyboard moves. */
const changeSelected = signal<string | null>(null);

/** Chevron for a folder row: the Tree draws none on macOS, so the row draws its own. */
function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function ChangeRowView(props: { row: TreeEntry }) {
  const node = () => changeById().get(props.row.id);
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}
      onContextMenu={(e) => {
        const current = node();
        // Only a file row carries a path; groups and directories have no menu.
        if (current?.path) showChangeMenu(current.path, e.pagePosition);
      }}
    >
      <If when={props.row.folder}>
        <Chevron open={changeExpanded().includes(props.row.id)} />
      </If>
      <If when={node()?.type === "group" || !node()}>
        <Text class="text-[11px] font-semibold text-fg-secondary">{props.row.label}</Text>
      </If>
      <If when={node()?.type === "dir"}>
        <Text class="text-[12px] text-fg-secondary">{`${props.row.label}/`}</Text>
      </If>
      <If when={node()?.type === "file"}>
        {() => {
          const file = node()!;
          const kind = file.kind ?? "modified";
          return (
            <>
              <Text class={`w-4 text-[12px] font-semibold ${KIND_CLASS[kind]}`}>{KIND_BADGE[kind]}</Text>
              <Text class="text-[12px] text-fg truncate">{props.row.label}</Text>
              <If when={!!file.origin}>
                <Text class="text-[11px] text-fg-secondary truncate">{file.origin}</Text>
              </If>
            </>
          );
        }}
      </If>
    </View>
  );
}

/** The branch tree, as the reference's `buildBranchTree` shapes it. */
const branchRoots = computed(() => buildBranchTree(branches(), null, tags()));

/** The branch rows, every id mapped back to its node for the row renderer. */
const branchById = computed(() => {
  const map = new Map<string, BranchTreeNode>();
  const walk = (nodes: readonly BranchTreeNode[]) => {
    for (const n of nodes) {
      map.set(n.key, n);
      if (n.children) walk(n.children);
    }
  };
  walk(branchRoots());
  return map;
});

/** The branch tree's items, nested as its nodes are. */
const branchItems = computed((): TreeItem[] => {
  const toItems = (nodes: readonly BranchTreeNode[]): TreeItem[] =>
    nodes.map((n) => ({ id: n.key, label: n.label, children: n.children ? toItems(n.children) : undefined }));
  return toItems(branchRoots());
});

/**
 * The branch groups the user collapsed; the defaults come from the reference's
 * expansion rules (every group but Tags, every folder on the way to the
 * current branch).
 */
const branchCollapsed = signal<ReadonlySet<string>>(new Set());
const branchExpanded = computed(() => {
  const collapsed = branchCollapsed();
  return defaultExpandedKeys(branchRoots(), currentBranch()).filter((k) => !collapsed.has(k));
});

/** The selected branch row, owned here as the keyboard moves. */
const branchSelected = signal<string | null>(null);

/** Delete Branch, behind the reference's confirmation on a branch not checked out. */
async function deleteBranchRow(node: BranchTreeNode) {
  if (!node.branch || node.branch.current) return;
  const confirmed = await AlertDialog.show({
    title: "Delete Branch",
    description: `Delete branch ${node.ref}?`,
    actions: [
      { id: "delete", label: "Delete", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "delete") return;
  try {
    await call(invoke("vcs_delete_branch", { repo: null, branch: node.ref }));
    notify({ kind: "info", text: `Deleted ${node.ref}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** New Branch starting at the selected branch, checked out as `vcs_create_branch` does. */
async function newBranchFrom(node: BranchTreeNode) {
  if (!node.ref) return;
  const name = await askText("New Branch", `Starting at ${node.ref}`, "branch name");
  if (!name) return;
  try {
    await call(
      invoke("vcs_create_branch", {
        repo: null,
        name,
        start: node.ref,
        checkout: true,
        overwrite: null,
        expectedTip: null,
        options: null,
        shelfBatch: null,
      }),
    );
    notify({ kind: "info", text: `Branch ${name} checked out` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

type BranchPick = "checkout" | "new-branch" | "delete" | "copy-name";

/** A branch row's menu, the reference's branch menu reduced to the commands this wire runs. */
function showBranchMenu(node: BranchTreeNode, at: { x: number; y: number }) {
  const items: Array<ContextMenuItem<BranchPick>> = [
    { value: "checkout", label: "Checkout", disabled: !node.branch || node.branch.current },
    { kind: "separator" },
    { value: "new-branch", label: "New Branch from…", disabled: !node.ref },
    { value: "delete", label: "Delete", disabled: !node.branch || node.branch.current },
    { kind: "separator" },
    { value: "copy-name", label: "Copy", disabled: !node.ref },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "checkout" && node.branch && !node.branch.current) void checkoutBranch(node.branch.name);
    else if (picked === "new-branch") void newBranchFrom(node);
    else if (picked === "delete") void deleteBranchRow(node);
    else if (picked === "copy-name" && node.ref) void Clipboard.writeText(node.ref);
  });
}

// --- the Worktrees tab ----------------------------------------------------------------

/** The worktrees by their path, the row renderer's lookup. */
const worktreeByPath = computed(() => new Map(worktrees().map((w) => [w.path, w])));

/** The Worktrees tree's items: one row per worktree, the reference's flat single-repository list. */
const worktreeItems = computed((): TreeItem[] => worktrees().map((w) => ({ id: w.path, label: worktreeName(w.path) })));

/** The project's root as a comparison key, path separators and case aside. */
function worktreePathKey(p: string): string {
  const s = p.replace(/\\/g, "/").replace(/(.)\/+$/, "$1");
  return s.toLowerCase();
}

/** Whether a worktree is the repository the window works in, as the reference's `isCurrentWorktree` reads it. */
function isCurrentWorktree(path: string): boolean {
  const root = projectRoot();
  return !!root && worktreePathKey(path) === worktreePathKey(root);
}

/** Whether deleting the worktree would also delete the window's project folder, as the reference guards it. */
function worktreeContainsProject(path: string): boolean {
  const root = projectRoot();
  if (!root) return false;
  const key = worktreePathKey(path);
  const rootKey = worktreePathKey(root);
  return key === rootKey || rootKey.startsWith(key.endsWith("/") ? key : `${key}/`);
}

/** Removes a worktree, the reference's confirmation and forced retry behind it. */
async function removeWorktree(w: Worktree) {
  const confirmed = await AlertDialog.show({
    title: "Remove Worktree",
    description: `Remove the worktree at ${w.path}? Its folder is deleted.`,
    actions: [
      { id: "remove", label: "Remove", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "remove") return;
  try {
    await call(invoke("vcs_remove_worktree", { repo: null, path: w.path, force: false }));
    notify({ kind: "info", text: `Removed ${worktreeName(w.path)}` });
    await refresh();
  } catch (e) {
    const reason = e instanceof Error ? e.message : String(e);
    // A dirty worktree goes only on the forced removal, as the reference's second confirmation does.
    const forced = await AlertDialog.show({
      title: "Remove Worktree",
      description: `${reason}\n\nRemove it anyway, discarding its changes?`,
      actions: [
        { id: "force", label: "Force Remove", role: "destructive" },
        { id: "cancel", label: "Cancel", role: "cancel" },
      ],
    });
    if (forced.action !== "force") return;
    try {
      await call(invoke("vcs_remove_worktree", { repo: null, path: w.path, force: true }));
      notify({ kind: "info", text: `Removed ${worktreeName(w.path)}` });
      await refresh();
    } catch (e2) {
      error.set(e2 instanceof Error ? e2.message : String(e2));
    }
  }
}

/** Moves a linked worktree, the destination asked for as the reference's dialog does. */
async function moveWorktree(w: Worktree) {
  const to = await askText("Move Worktree", `Move ${w.path} to`, "absolute path");
  if (!to) return;
  const confirmed = await AlertDialog.show({
    title: "Move Worktree",
    description: `Move the worktree at ${w.path} to ${to}?`,
    actions: [
      { id: "move", label: "Move", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "move") return;
  try {
    await call(invoke("vcs_move_worktree", { repo: null, path: w.path, to }));
    notify({ kind: "info", text: `Moved to ${to}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Locks or unlocks a worktree, as the reference's same-named menu entry flips it. */
async function toggleWorktreeLock(w: Worktree) {
  try {
    await call(invoke("vcs_set_worktree_locked", { repo: null, path: w.path, locked: !w.locked }));
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Prunes Git's records of missing worktrees, behind the reference's confirmation. */
async function pruneWorktrees() {
  const missing = worktrees().filter((w) => w.prunable);
  if (!missing.length) return;
  const confirmed = await AlertDialog.show({
    title: "Prune Worktrees",
    description: `Remove Git records for these missing worktrees?\n${missing.map((w) => w.path).join("\n")}`,
    actions: [
      { id: "prune", label: "Prune", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "prune") return;
  try {
    await call(invoke("vcs_prune_worktrees", { repo: null }));
    notify({ kind: "info", text: "Worktrees pruned" });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** New Worktree, the path and branch asked for as the reference's dialog does. */
async function newWorktree() {
  const path = await askText("New Worktree", "New worktree's absolute path", "absolute path");
  if (!path) return;
  const branch = await askText("New Worktree", "New branch name, empty for detached", "branch name");
  if (branch === null) return;
  try {
    await call(
      invoke("vcs_add_worktree", {
        repo: null,
        path,
        commitish: "HEAD",
        newBranch: branch || null,
        copyConfig: null,
        setup: null,
      }),
    );
    notify({ kind: "info", text: `Worktree added at ${path}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

type WorktreePick = "remove" | "move" | "lock" | "prune" | "copy-name" | "copy-branch" | "copy-path";

/** A worktree row's menu, the reference's reduced to the commands this wire runs. */
function showWorktreeMenu(w: Worktree, at: { x: number; y: number }) {
  const mutable = !w.main && !w.prunable && !worktreeContainsProject(w.path);
  const items: Array<ContextMenuItem<WorktreePick>> = [
    { value: "remove", label: "Remove Worktree…", disabled: !mutable },
    { value: "move", label: "Move Worktree…", disabled: !mutable || w.main },
    { kind: "separator" },
    { value: "lock", label: w.locked ? "Unlock Worktree" : "Lock Worktree", disabled: !mutable },
    { value: "prune", label: "Prune Worktrees…", disabled: !worktrees().some((x) => x.prunable) },
    { kind: "separator" },
    { value: "copy-name", label: "Copy Name" },
    { value: "copy-branch", label: "Copy Branch Name", disabled: !w.branch },
    { value: "copy-path", label: "Copy Path" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "remove") void removeWorktree(w);
    else if (picked === "move") void moveWorktree(w);
    else if (picked === "lock") void toggleWorktreeLock(w);
    else if (picked === "prune") void pruneWorktrees();
    else if (picked === "copy-name") void Clipboard.writeText(worktreeName(w.path));
    else if (picked === "copy-branch" && w.branch) void Clipboard.writeText(w.branch);
    else if (picked === "copy-path") void Clipboard.writeText(w.path);
  });
}

function WorktreeRowView(props: { row: TreeEntry }) {
  const w = () => worktreeByPath().get(props.row.id);
  const isCurrent = () => {
    const tree = w();
    return !!tree && isCurrentWorktree(tree.path);
  };
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}
      onContextMenu={(e) => {
        const tree = w();
        if (tree) showWorktreeMenu(tree, e.pagePosition);
      }}
    >
      <If when={!!w()}>
        {() => {
          const tree = w()!;
          const label = tree.branch ?? (tree.head ? tree.head.slice(0, 8) : tree.main ? "(bare)" : "");
          return (
            <>
              <Text class="flex-1 text-[12px] text-fg truncate" style={{ maxWidth: "45%" }}>
                {isCurrent() ? "› " : ""}
                {tree.main ? `${worktreeName(tree.path)} (main)` : worktreeName(tree.path)}
              </Text>
              <Text class="text-[11px] text-fg-secondary truncate">{label}</Text>
            </>
          );
        }}
      </If>
    </View>
  );
}

/** The Worktrees tab's toolbar, the reference's vertical one as a row of the header buttons. */
function WorktreesToolbar() {
  const selected = () => worktreeByPath().get(worktreeSelected() ?? "");
  const mutable = () => {
    const w = selected();
    return !!w && !w.main && !w.prunable && !worktreeContainsProject(w.path);
  };
  return (
    <View class="flex-row items-center gap-1">
      <HeaderButton label="Refresh" title="Refresh" onPress={() => void refresh()} />
      <HeaderButton label="New" title="New Worktree…" onPress={() => void newWorktree()} />
      <If when={mutable()}>
        <HeaderButton
          label="Remove"
          title="Remove Worktree…"
          onPress={() => selected() && void removeWorktree(selected()!)}
        />
        <HeaderButton
          label="Move"
          title="Move Worktree…"
          onPress={() => selected() && void moveWorktree(selected()!)}
        />
        <HeaderButton
          label={selected()?.locked ? "Unlock" : "Lock"}
          title={selected()?.locked ? "Unlock Worktree" : "Lock Worktree"}
          onPress={() => selected() && void toggleWorktreeLock(selected()!)}
        />
      </If>
      <HeaderButton label="Prune" title="Prune Worktrees…" onPress={() => void pruneWorktrees()} />
    </View>
  );
}

function WorktreesBody() {
  return (
    <View class="flex-1 gap-2">
      <WorktreesToolbar />
      <Tree
        class="flex-1"
        items={worktreeItems()}
        selected={worktreeSelected()}
        onSelectedChange={(e) => worktreeSelected.set(e.selected)}
        onItemPress={(e) => worktreeSelected.set(e.id)}
        accessibilityLabel="Worktrees"
        itemClass="rounded-sm hover:bg-bg-hover"
        renderItem={(row) => <WorktreeRowView row={row} />}
        empty={<Text class="px-2 py-1 text-[11px] text-fg-secondary">No worktrees</Text>}
      />
      <If when={!!error()}>
        <Text class="text-[11px] text-danger">{error()}</Text>
      </If>
    </View>
  );
}

function BranchRowView(props: { row: TreeEntry }) {
  const node = () => branchById().get(props.row.id);
  const icon = () => {
    const n = node();
    if (!n) return "branch";
    if (n.kind === "head") return "commit";
    if (n.kind === "tag") return "tag";
    if (n.kind === "group" || n.kind === "remote" || n.kind === "folder") return "folder";
    return n.branch?.current ? "current-branch" : "branch";
  };
  const isCurrent = () => node()?.branch?.current ?? false;
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}
      onContextMenu={(e) => {
        const n = node();
        if (n) showBranchMenu(n, e.pagePosition);
      }}
    >
      <If when={props.row.folder}>
        <Chevron open={branchExpanded().includes(props.row.id)} />
      </If>
      <Image src={iconFor(icon())} style={{ width: 13, height: 13, tintColor: token("fg-icon") }} />
      <Text class={`text-[12px] truncate ${isCurrent() ? "font-medium text-fg" : "text-fg"}`}>{props.row.label}</Text>
    </View>
  );
}

// --- commit log rows ----------------------------------------------------------------

function LogRowView(props: { row: TreeEntry }) {
  const commit = () => commitById().get(props.row.id);
  return (
    <View
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}
      onContextMenu={(e) => {
        const c = commit();
        if (c) showCommitMenu(c.id, e.pagePosition);
      }}
    >
      <If when={!!commit()}>
        {() => {
          const c = commit()!;
          return (
            <View class="flex-row items-center gap-2">
              <Text class="text-[12px] text-fg-secondary">{c.shortId}</Text>
              <Text class="flex-1 text-[12px] text-fg truncate">{c.summary}</Text>
              <Text class="text-[11px] text-fg-secondary truncate">{c.author}</Text>
            </View>
          );
        }}
      </If>
    </View>
  );
}

/** One changed file of the commit detail view. */
function CommitFileRow(props: { file: CommitFile }) {
  const file = props.file;
  const label = file.oldPath ? `${file.path} (from ${file.oldPath})` : file.path;
  return (
    <View
      role="button"
      accessibilityLabel={label}
      onPress={() => void openCommitFile(file)}
      class="flex-row items-center gap-2 px-2 hover:bg-bg-hover"
      style={{ height: metrics.row }}
    >
      <Text class="w-4 text-[12px] font-semibold text-vcs-modified">{FILE_BADGE[file.kind]}</Text>
      <Text class="flex-1 text-[12px] text-fg">{label}</Text>
    </View>
  );
}

/** The commit detail view: message, containing branches and changed files. */
function CommitDetailsView() {
  const shown = computed(() => details());
  const commit = () => shown()?.commit;
  return (
    <View class="flex-1 bg-card">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Button accessibilityLabel="Back to the log" onPress={closeDetails} class="px-2 rounded-md hover:bg-bg-hover">
          <Text class="text-[11px] text-fg-secondary">‹ Commits</Text>
        </Button>
        <Text class="flex-1 text-[12px] text-fg truncate">
          {commit() ? `${commit()?.shortId} ${commit()?.summary}` : ""}
        </Text>
      </View>
      <If
        when={detailsLoading()}
        else={
          <Text class="px-2 py-1 text-[11px] text-fg-secondary">{shown() ? "" : "No details for this commit"}</Text>
        }
      >
        <Text class="px-2 py-1 text-[11px] text-fg-secondary">Loading…</Text>
      </If>
      <If when={!!shown()}>
        <View class="gap-1 px-2 pb-2">
          <Text class="text-[11px] text-fg-secondary">{commit()?.author}</Text>
          <If when={!!shown()?.branches.length}>
            <Text class="text-[11px] text-fg-secondary">{`In ${shown()?.branches.join(", ")}`}</Text>
          </If>
          <Each of={(shown()?.message ?? "").split("\n")}>
            {(line: () => string) => <Text class="text-[12px] text-fg">{line() || " "}</Text>}
          </Each>
        </View>
        <View class="px-2 py-1">
          <Text class="text-[11px] font-semibold text-fg-secondary">{`${shown()?.files.length ?? 0} changed files`}</Text>
        </View>
        <List
          each={shown()?.files ?? []}
          keyExtractor={(file) => `${file.kind}:${file.path}`}
          estimatedItemSize={metrics.row}
          class="flex-1"
          accessibilityLabel="Changed files"
        >
          {(file) => <CommitFileRow file={file()} />}
        </List>
      </If>
    </View>
  );
}

function CommitBox() {
  const disabled = () => busy() || !message().trim();
  return (
    <View class="gap-2 border-t border-border pt-2">
      <Input
        value={message()}
        multiline
        placeholder="Commit message"
        onChange={(e) => message.set(e.value)}
        class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        style={{ height: 64 }}
      />
      <View class="flex-row items-center gap-2">
        <Button
          disabled={disabled()}
          onPress={() => void commit()}
          tooltip={
            busy() ? (
              <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
                <Text class="text-[11px] text-fg-tooltip">Committing…</Text>
              </Tooltip>
            ) : !message().trim() ? (
              <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
                <Text class="text-[11px] text-fg-tooltip">Type a commit message first</Text>
              </Tooltip>
            ) : undefined
          }
          class="h-6 rounded-md bg-bg-button-primary px-3 text-[12px] text-fg-button-primary hover:bg-bg-button-primary-hover disabled:bg-bg-control disabled:text-fg-secondary"
        >
          <Text class="text-[12px] text-fg-button-primary">Commit</Text>
        </Button>
        <If when={!!error()}>
          <Text class="flex-1 text-[11px] text-danger">{error()}</Text>
        </If>
      </View>
    </View>
  );
}

function HeaderButton(props: { label: string; title: string; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={props.label}
      onPress={props.onPress}
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.title}</Text>
        </Tooltip>
      }
      class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover disabled:text-fg-secondary"
    >
      <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
    </Button>
  );
}

/** The branch bar: the current branch, pressed to switch, as the reference's toolbar branch widget does. */
function BranchBar() {
  const label = () => currentBranch() ?? "Checkout Branch";
  return (
    <Button
      accessibilityLabel="Checkout Branch"
      onPress={() => void switchBranch()}
      class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
    >
      <Image src={iconFor("branch")} style={{ width: 13, height: 13, tintColor: token("fg-icon") }} />
      <Text class="text-[11px] text-fg-secondary">{label()}</Text>
    </Button>
  );
}

/** The header's content tabs, as the reference's `GitTabs`: the strip and the toolbar buttons beside it. */
function GitTabsHeader() {
  const tabs = gitTabs();
  return (
    <>
      <TabStrip
        testID="git-tabs"
        accessibilityLabel="Git tabs"
        items={tabs}
        activeId={shownTab(gitTab(), tabs)}
        onSelect={(id) => gitTab.set(id as GitTab)}
      />
      <HeaderButton label="Refresh" title="Refresh status and log" onPress={() => void refresh()} />
      <HeaderButton label="Fetch" title="Fetch" onPress={() => void runAction("vcs.fetch")} />
      <HeaderButton label="Pull" title="Pull" onPress={() => void runAction("vcs.pull")} />
      <HeaderButton label="Push" title="Push" onPress={() => void runAction("vcs.push")} />
    </>
  );
}

/** The branch bar's filter twin: picks the log's branch, as the reference's Branch filter does. */
async function pickLogBranch() {
  try {
    const list = await call(invoke<Branch[]>("vcs_branches", { repo: null }));
    if (!list.length) {
      notify({ kind: "info", text: "No branches" });
      return;
    }
    // "All" carries a sentinel, not null: a dismissed picker also resolves null.
    const ALL = "\u0000all";
    const picked = await pickOne<string>({
      title: "Filter by Branch",
      items: [
        { key: "all", label: "All", value: ALL },
        ...list.filter((b) => !b.name.endsWith("/HEAD")).map((b) => ({ key: b.name, label: b.name, value: b.name })),
      ],
      empty: "No branches",
    });
    if (picked === null) return;
    await setLogBranchFilter(picked === ALL ? null : picked);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** The log's filter row, as the reference's Log filters read: message and author fields, Branch pick, in that order. */
function LogFilters() {
  const branchLabel = () => logBranch() ?? "Branch";
  return (
    <View class="flex-row items-center gap-2">
      <Input
        value={logText()}
        placeholder="Filter by message"
        accessibilityLabel="Filter by message"
        onChange={(e) => void setLogTextFilter("text", e.value)}
        class="flex-1 bg-bg-field border border-border rounded-md px-2 text-[11px] text-fg"
        style={{ height: 22 }}
      />
      <Input
        value={logAuthor()}
        placeholder="User"
        accessibilityLabel="Filter by user"
        onChange={(e) => void setLogTextFilter("author", e.value)}
        class="w-24 bg-bg-field border border-border rounded-md px-2 text-[11px] text-fg"
        style={{ height: 22 }}
      />
      <Button
        accessibilityLabel="Filter by Branch"
        onPress={() => void pickLogBranch()}
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">{branchLabel()}</Text>
      </Button>
    </View>
  );
}

function GitPanel() {
  void refresh();
  effect(() => onEvent("vcsChanged", () => void refresh()));
  return (
    <View class="flex-1 gap-2 bg-card p-2">
      {/* The tab switch is a signal read in JSX, so each change re-renders the body; a component body runs once. */}
      {currentGitTab() === "changes" ? (
        <LocalChangesBody />
      ) : currentGitTab() === "worktrees" ? (
        <WorktreesBody />
      ) : (
        <LogBody />
      )}
    </View>
  );
}

/** The Log tab's body: the commits tree with the filters, the log pane the reference's Log tab is. */
function LogBody() {
  const renderItem = (row: TreeEntry) => {
    if (commitById().has(row.id)) return <LogRowView row={row} />;
    return <ChangeRowView row={row} />;
  };
  return (
    <>
      {detailsFor() ? (
        <CommitDetailsView />
      ) : (
        <Tree
          class="flex-1"
          items={logItems()}
          expanded={changeExpanded()}
          selected={changeSelected()}
          onSelectedChange={(e) => changeSelected.set(e.selected)}
          onExpandedChange={(e) =>
            changeCollapsed.set(new Set(changeFolderKeys().filter((k) => !e.expanded.includes(k))))
          }
          onItemPress={(e) => {
            if (e.clicks > 1) return;
            if (commitById().has(e.id)) void openDetails(e.id.slice("commit:".length));
          }}
          accessibilityLabel="Log"
          itemClass="rounded-sm hover:bg-bg-hover"
          renderItem={renderItem}
          empty={<Text class="px-2 py-1 text-[11px] text-fg-secondary">No commits</Text>}
        />
      )}
      {/* The Log tab owns the filters; the commit box stays with the local changes, as the reference's modal layout keeps it. */}
      <LogFilters />
    </>
  );
}

/**
 * The Local Changes tab: the layout the window had before the tabs, the staged
 * and unstaged change tree with the log under it beside the branches, and the
 * commit box kept here, as the reference's modal commit interface does.
 */
function LocalChangesBody() {
  const renderItem = (row: TreeEntry) => {
    if (branchById().has(row.id)) return <BranchRowView row={row} />;
    if (commitById().has(row.id)) return <LogRowView row={row} />;
    return <ChangeRowView row={row} />;
  };
  return (
    <>
      {detailsFor() ? (
        <CommitDetailsView />
      ) : (
        <View class="flex-1 flex-row gap-2">
          {/*
           * The branches pane sits beside the changes and the log, as the
           * reference's own horizontal split puts it (18%, 120 points at
           * least). Stacked in one column the two trees shared what was left
           * after the branch bar, the filters and the commit box, and at the
           * default 280 point island each got one row.
           */}
          <View class="min-w-0" style={{ width: 160 }}>
            <Tree
              class="flex-1"
              items={branchItems()}
              expanded={branchExpanded()}
              selected={branchSelected()}
              onSelectedChange={(e) => branchSelected.set(e.selected)}
              onExpandedChange={(e) =>
                branchCollapsed.set(
                  new Set(defaultExpandedKeys(branchRoots(), currentBranch()).filter((k) => !e.expanded.includes(k))),
                )
              }
              onAction={(e) => {
                const node = branchById().get(e.id);
                if (node?.branch && !node.branch.current) void checkoutBranch(node.branch.name);
              }}
              accessibilityLabel="Branches"
              itemClass="rounded-sm hover:bg-bg-hover"
              renderItem={renderItem}
              empty={<Text class="px-2 py-1 text-[11px] text-fg-secondary">No branches</Text>}
            />
          </View>
          <View class="flex-1">
            <Tree
              class="flex-1"
              items={changeItems()}
              expanded={changeExpanded()}
              selected={changeSelected()}
              onSelectedChange={(e) => changeSelected.set(e.selected)}
              onExpandedChange={(e) =>
                changeCollapsed.set(new Set(changeFolderKeys().filter((k) => !e.expanded.includes(k))))
              }
              onItemPress={(e) => {
                if (e.clicks > 1) return;
                const change = changeById().get(e.id);
                if (change?.path) void openFile(change.path);
                else if (commitById().has(e.id)) void openDetails(e.id.slice("commit:".length));
              }}
              accessibilityLabel="Changes"
              itemClass="rounded-sm hover:bg-bg-hover"
              renderItem={renderItem}
              empty={<Text class="px-2 py-1 text-[11px] text-fg-secondary">No changes</Text>}
            />
          </View>
        </View>
      )}
      <BranchBar />
      <LogFilters />
      <CommitBox />
    </>
  );
}

export const panel: Panel = {
  id: "git",
  render: () => <GitPanel />,
  header: () => <GitTabsHeader />,
};
