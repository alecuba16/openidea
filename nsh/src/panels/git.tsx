/**
 * The Git tool window: working-copy changes as the reference's change tree,
 * the log with its Branches pane, filters, commit details, and the worktrees.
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
 * message, signature and containing branches, `vcs_commit_files` for the changed
 * files), as the reference's log does in its details pane: the message with the
 * author, date, parent and signature line, the containing branches as links,
 * beside a tree of the changed files grouped by directory. The commit row's
 * context menu copies the reference's `commitMenu.ts` names, reduced to the
 * commands this port's backend answers; refused, because no command or dialog
 * backs them here: Compare Versions (no multi-selection and no two-commit
 * compare entry point on the log row; the details pane's files open the
 * reference's own diff instead), Show in Git Log (the Log tab is the only log
 * this port has, `gitTabs.ts` header), Drop Commits (the reference runs it
 * through a rebase plan editor; `vcs_operation`'s dropCommitChanges needs an
 * expected history tip this port does not track), Squash/Fixup (they prepare a
 * `fixup!` commit of the working changes, which needs the Commit window's flow),
 * Interactively Rebase from Here and Rebase Current Branch onto Selected Commit
 * (the reference runs them through a rebase plan dialog; `vcs_rebase_with_editor`
 * needs a streaming editor surface this port has no surface for), Push All up to
 * Here (the reference's push dialog resolves the branch and remote from the
 * commit; `vcs_remote`'s pushBranch needs an explicit target), Toggle Commit
 * Bookmark and its filter (the Bookmarks window this port has keeps line
 * bookmarks of open files only, `bookmarks.tsx`, with no path-shaped
 * `git-log:<repo>#<id>` entry and no way to jump one back into the log). The
 * `vcs.log.newBranch` and `vcs.log.newTag` actions exist in `shell.ts` as
 * `vcs.newBranch` / `vcs.newTag`, so the menu runs those action ids instead of
 * inventing new ones.
 *
 * The branch rows copy the reference's `branchMenu.ts` for a local branch:
 * Checkout, New Branch from '<name>'…, Show Diff with Working Tree, Show
 * History, Update (fetch and fast-forward through `vcs_update_branches`), Push…
 * (the current branch, through the same `vcs_remote` push the window header's
 * Push runs), Rename…, Copy Branch Name, Add to / Remove from Favorites and
 * Delete. Favorites are kept in this shell's own `Storage` key, as the
 * reference keeps its own in `localStorage` (branchOps.ts:1902) rather than a
 * wire command. Not ported: the reference's Checkout and Update, Checkout and
 * Rebase, Rebase / Merge into current (the reference confirms each with a
 * dialog this port has no surface for; the actions are destructive and the
 * reference's `vcs_merge_with` / `vcs_rebase` accept them but the
 * confirmation flow is part of the surface), remote branch rows (Pull into
 * '<current>' entries need a pull dialog; the wire's `vcs_remote` pullFrom
 * needs an explicit remote and branch), tracked branch and multi-selection
 * entries (single-row selection only). New Worktree from '<name>'… runs the
 * Worktrees tab's own New Worktree flow with the branch's ref as its source;
 * Compare with '<current>' opens the Compare window's two-revision tab over
 * `vcs_diff_revisions`, current first, where the reference opens its branch
 * comparison editor. Show History switches to the Log tab with that
 * branch's filter set, as the reference's `vcs.showLog` opens the branch's
 * log.
 *
 * The Log tab carries the reference's Branches pane (`BranchesPanel.tsx`):
 * the branch tree beside the commits with its own toolbar (Hide Branches, New
 * Branch…, Update Selected, Delete Branch, Navigate Log to Selected Branch, Add
 * to Favorites, Fetch, Refresh, Expand All, Collapse All) and the branch or tag
 * filter field, as the reference's 18%-wide pane. Not ported from its toolbar:
 * Group by Repository and Group by Directory (this port lists the one
 * repository's branches in the reference's fixed groups), the pane's
 * multi-selection (single-row selection only), and its per-row sync markers.
 *
 * The Log tab's filter bar copies the reference's `FilterBar.tsx`: the Text or
 * hash field with the Regex and Match Case toggles (the `LogQuery` wire carries
 * `textRegex` and `textMatchCase`, src/bindings.ts:16527), the Branch, User,
 * Date and Paths filter buttons with their clear buttons, Bookmarked Commits
 * (absent when this port has no commit bookmarks, so the button is not drawn
 * either), Open Another Log Tab (the Log tab is the one log this port has,
 * `gitTabs.ts` header), Recent Filters, Refresh, and Go to Hash/Branch/Tag.
 * Not ported: the Date filter's custom range dialog (the presets are kept;
 * the reference's `chooseDateRange` has no counterpart here) and the paths
 * filter's tree picker (Paths offers the reference's Select… text editor flow).
 * The Cherry-Pick toolbar button sits after Refresh as the reference's does,
 * gated on the selected commit (`canApplyCommits`: no merge commit) and
 * running the same `vcs_operation` cherry-pick the commit menu's entry runs;
 * Graph Options and View Options stay out: they need option stores (graph
 * drawing, columns, highlighting) this port has no surface for.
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
import {
  computed,
  effect,
  signal,
  Clipboard,
  Image,
  List,
  Text,
  token,
  View,
  Storage,
  openUrl,
  type ImageAsset,
} from "nsh";
import { Button, Dialog, Input, Tooltip, Tree, AlertDialog, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent } from "../platform/ipc";
import { runAction } from "../platform/actions";
import { notify } from "../platform/notifications";
import { openFile } from "../editor/EditorArea";
import { promptText } from "../editor/promptText";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { pickOne } from "../ui/pickOne";
import { metrics } from "../ui/metrics";
import { fileIconFor, folderIcon, iconFor } from "../workbench/icons";
import arrowLeft from "../../assets/icons/arrow-left.svg";
import downloadIcon from "../../assets/icons/download.svg";
import locateIcon from "../../assets/icons/locate.svg";
import pinIcon from "../../assets/icons/pin.svg";
import gitIcon from "../../assets/icons/git.svg";
import gitFetchIcon from "../../assets/icons/git-fetch.svg";
import gitPullIcon from "../../assets/icons/git-pull.svg";
import gitPushIcon from "../../assets/icons/git-push.svg";
import expandAllIcon from "../../assets/icons/expandAll.svg";
import collapseAllIcon from "../../assets/icons/collapseAll.svg";
import refreshIcon from "../../assets/icons/refresh.svg";
import removeIcon from "../../assets/icons/remove.svg";
import exportIcon from "../../assets/icons/export.svg";
import lockedIcon from "../../assets/icons/locked.svg";
import unlockedIcon from "../../assets/icons/unlocked.svg";
import { ToolWindowIconButton } from "./toolWindowChrome";
import { centreMargin } from "../ui/dialogPlacement";
import { deletePath } from "./project";
import { projectRoot } from "./projectRoot";
import { TabStrip } from "./panelTabs";
import { gitTabs, shownTab, worktreeName, type GitTab } from "./gitTabs";
import {
  branchMenuItems,
  branchPickItems,
  commitDetails,
  commitMenuItems,
  containingBranches,
  DATE_OPTIONS,
  DAY_MS,
  FILE_BADGE,
  recentFiltersLabel,
  signatureText,
  branchRef,
  type Branch,
  type BranchPick,
  type CommitDetails,
  type CommitFile,
  type CommitPick,
  type LogCommit,
  type LogCommitMeta,
  type LogDetails,
  type RecentFilters,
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

/** One commit of the log, the row's fields plus the wire's metadata fields. */
type Commit = LogCommit & LogCommitMeta;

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

/** Whether the Log tab shows its Branches pane, as the reference's `showBranches` option. */
const logShowBranches = signal(true);

/** The Branches pane's own filter, as the reference's SearchField keeps it. */
const branchQuery = signal("");

/**
 * The branch or tag names this port keeps as favorites, in the reference's own
 * spirit (`localStorage`, branchOps.ts:1902) but this shell's `Storage`, per
 * project root so two projects keep their own.
 */
const favoriteBranches = signal<ReadonlySet<string>>(new Set());
const favoritesKey = () => `openidea.vcs.favoriteBranches:${projectRoot() ?? ""}`;

let favoritesLoaded = false;
async function loadFavorites() {
  if (favoritesLoaded) return;
  favoritesLoaded = true;
  try {
    const raw = await Storage.getItem(favoritesKey());
    const list: unknown = raw ? JSON.parse(raw) : [];
    if (Array.isArray(list)) favoriteBranches.set(new Set(list.filter((x): x is string => typeof x === "string")));
  } catch {
    // Favorites last for the session only when storage refuses.
  }
}

async function toggleFavorite(name: string) {
  const next = new Set(favoriteBranches());
  if (next.has(name)) next.delete(name);
  else next.add(name);
  favoriteBranches.set(next);
  try {
    await Storage.setItem(favoritesKey(), JSON.stringify([...next]));
  } catch {
    // The signal keeps the change for this session.
  }
}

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
 * The log filters, as the reference's FilterBar keeps them. The message field
 * carries the Regex and Match Case toggles (the wire's `textRegex` /
 * `textMatchCase`), the Date filter one of the reference's presets or a custom
 * range, and Paths a list of repository-relative paths.
 */
const logText = signal("");
const logRegex = signal(false);
const logMatchCase = signal(false);
const logAuthor = signal<string | null>(null);
const logBranch = signal<string | null>(null);
const logDate = signal<{ label: string; sinceMs: number; untilMs: number | null } | null>(null);
const logPaths = signal<readonly string[]>([]);

/** The recent filter sets, as the reference's `recentLogFilters` remembers them. */
const recentFilters = signal<readonly RecentFilters[]>([]);
const RECENT_FILTERS_MAX = 10;
const recentFiltersKey = () => `openidea.vcs.recentLogFilters:${projectRoot() ?? ""}`;

let recentLoaded = false;
async function loadRecentFilters() {
  if (recentLoaded) return;
  recentLoaded = true;
  try {
    const raw = await Storage.getItem(recentFiltersKey());
    const list: unknown = raw ? JSON.parse(raw) : [];
    if (Array.isArray(list)) {
      recentFilters.set(
        list.filter(
          (x): x is RecentFilters => !!x && typeof x === "object" && typeof (x as RecentFilters).text === "string",
        ),
      );
    }
  } catch {
    // Recent filters last for the session only when storage refuses.
  }
}

function snapshotFilters(): RecentFilters {
  return {
    text: logText(),
    author: logAuthor(),
    branch: logBranch(),
    date: logDate()?.label ?? null,
    paths: [...logPaths()],
  };
}

function sameFilters(a: RecentFilters, b: RecentFilters): boolean {
  return (
    a.text === b.text &&
    a.author === b.author &&
    a.branch === b.branch &&
    a.date === b.date &&
    a.paths.length === b.paths.length &&
    a.paths.every((p, i) => p === b.paths[i])
  );
}

async function rememberFilters() {
  const next = snapshotFilters();
  if (recentFilters().some((f) => sameFilters(f, next))) return;
  recentFilters.set([next, ...recentFilters()].slice(0, RECENT_FILTERS_MAX));
  try {
    await Storage.setItem(recentFiltersKey(), JSON.stringify(recentFilters()));
  } catch {
    // The signal keeps the change for this session.
  }
}

/** The `LogQuery` the log runs with, built from the filters above. */
export function logQuery(): {
  text: string | null;
  textRegex?: boolean;
  textMatchCase?: boolean;
  author: string | null;
  branch: string | null;
  paths?: string[];
  sinceMs?: number | null;
  untilMs?: number | null;
  skip: number;
  limit: number;
} {
  const date = logDate();
  return {
    text: logText() || null,
    textRegex: logRegex() || undefined,
    textMatchCase: logMatchCase() || undefined,
    author: logAuthor(),
    branch: logBranch(),
    paths: logPaths().length ? [...logPaths()] : undefined,
    sinceMs: date?.sinceMs ?? undefined,
    untilMs: date?.untilMs ?? undefined,
    skip: 0,
    limit: 20,
  };
}

/** Sets the branch filter and reloads, as the reference's Branch picker does. */
export async function setLogBranchFilter(branch: string | null) {
  logBranch.set(branch);
  await rememberFilters();
  await refresh();
}

/** Sets the message or author filter and reloads, debounced as the reference's field does (300ms). */
let textFilterTimer: ReturnType<typeof setTimeout> | null = null;
export function setLogTextFilter(field: "text" | "author", value: string) {
  if (field === "text") logText.set(value);
  else logAuthor.set(value || null);
  if (textFilterTimer) clearTimeout(textFilterTimer);
  textFilterTimer = setTimeout(() => {
    textFilterTimer = null;
    void rememberFilters();
    void refresh();
  }, 300);
}

/** Toggles Regex or Match Case and reloads, as the reference's SearchField toggles do. */
export async function setLogTextOption(option: "regex" | "matchCase", on: boolean) {
  if (option === "regex") logRegex.set(on);
  else logMatchCase.set(on);
  await refresh();
}

/** Sets the Date filter from one of the reference's presets and reloads. */
export async function setLogDateFilter(days: number | null) {
  if (days === null) logDate.set(null);
  else {
    const label = DATE_OPTIONS.find((o) => o.days === days)?.label ?? "Date";
    logDate.set({ label, sinceMs: Date.now() - days * DAY_MS, untilMs: null });
  }
  await rememberFilters();
  await refresh();
}

/** Sets the Paths filter and reloads, as the reference's Paths filter does. */
export async function setLogPathsFilter(paths: readonly string[]) {
  logPaths.set(paths);
  await rememberFilters();
  await refresh();
}

/** Re-applies a remembered filter set, as the reference's Recent Filters menu does. */
export async function applyRecentFilters(f: RecentFilters) {
  logText.set(f.text);
  logRegex.set(false);
  logMatchCase.set(false);
  logAuthor.set(f.author);
  logBranch.set(f.branch);
  logPaths.set(f.paths);
  const preset = f.date ? DATE_OPTIONS.find((o) => o.label === f.date) : undefined;
  logDate.set(preset ? { label: preset.label, sinceMs: Date.now() - preset.days * DAY_MS, untilMs: null } : null);
  await refresh();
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

/**
 * Creates a branch starting at a branch's tip and checks it out, as the
 * reference's New Branch from '<name>'… does.
 */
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

/**
 * Show Repository at Revision, as the reference's `browseRepositoryAt` does:
 * the repository's file tree at the commit, over `vcs_revision_children` with
 * lazy directory loading and `vcs_file_at` for the selected file's content.
 */
async function showRepositoryAt(commit: Commit) {
  await openRevisionBrowser(commit.id, commit.shortId);
}

/**
 * Compare with Local, as the reference's `showCompareWithLocal` does: the
 * commit against the working tree, a tab of the Compare window.
 */
async function compareWithLocal(commit: Commit) {
  const { showWorktreeComparison } = await import("./compare");
  showWorktreeComparison(commit.id, commit.shortId);
}

/** The commit's first parent, or null when it has none. */
function parentOf(commit: Commit): string | null {
  return commit.parents[0] ?? null;
}

/**
 * Go to Parent Commit: opens the parent's details when the log holds it, else
 * asks the wire whether it exists and opens it by id, as the reference's
 * `goToParent` selects it in the log.
 */
async function goToParent(commit: Commit) {
  const parent = parentOf(commit);
  if (!parent) return;
  await goToRevision(parent);
}

/** Go to Child Commit: the nearest newer loaded commit having `commit` as a parent. */
async function goToChild(commit: Commit) {
  const children = commits().filter((c) => c.parents.includes(commit.id));
  if (!children.length) {
    notify({ kind: "info", text: "No loaded commit has this one as a parent" });
    return;
  }
  const chosen =
    children.length > 1
      ? await pickOne({
          title: "Select Child Commit",
          items: children.map((c) => ({ key: c.id, label: `${c.shortId} ${c.summary}`, value: c })),
          empty: "No child commits",
        })
      : children[0]!;
  if (chosen) await openDetails(chosen.id);
}

/**
 * Opens a revision's details when the log holds it; otherwise asks the wire
 * (`vcs_has_commit`) and builds a details view from `vcs_log_details` alone,
 * as the reference's `goToRef` pages the log until the commit is loaded.
 */
async function goToRevision(id: string) {
  const known = commitOf(id);
  if (known) {
    await openDetails(id);
    return;
  }
  let exists = false;
  try {
    exists = await call(invoke<boolean>("vcs_has_commit", { repo: null, revision: id }));
  } catch {
    exists = false;
  }
  if (!exists) {
    notify({ kind: "info", text: `'${id}' was not found in the log` });
    return;
  }
  const shortId = id.slice(0, 7);
  detailsFor.set(id);
  details.set(null);
  detailsLoading.set(true);
  try {
    const logDetails = await call(invoke<LogDetails | null>("vcs_log_details", { repo: null, revision: id }));
    let commitFiles: CommitFile[] = [];
    try {
      commitFiles = await call(invoke<CommitFile[]>("vcs_commit_files", { repo: null, commit: id }));
    } catch {
      // A root commit's files still load; a missing pair leaves the tree empty.
    }
    if (detailsFor() !== id) return;
    const fallback: Commit = {
      id,
      shortId,
      author: "",
      summary: logDetails?.message.split("\n")[0] ?? "",
      message: logDetails?.message,
      parents: [],
      email: null,
      timeMs: null,
    };
    details.set({
      commit: fallback,
      message: logDetails?.message ?? "",
      branches: logDetails?.containingBranches ?? [],
      files: commitFiles,
      signature: logDetails ? signatureText(logDetails) : null,
    });
  } catch (e) {
    if (detailsFor() === id) error.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (detailsFor() === id) detailsLoading.set(false);
  }
}

/** Go to Hash/Branch/Tag: asks for a revision and goes to it, as the reference's `vcs.log.goToRef` does. */
async function goToRef() {
  const value = await askText("Go to Hash/Branch/Tag", "A hash, branch or tag name", "revision");
  if (!value) return;
  await goToRevision(value);
}

/**
 * View in Browser, as the reference's `openCommitInBrowser` does: the commit
 * page of the web UI of the current branch's remote, or `origin`, opened with
 * the shell's own `openUrl`. The URL is built from the remote's fetch URL the
 * same way the reference builds it (`remoteWebUrl`, model.ts:239); there is no
 * wire command for it, and none is needed.
 */
async function viewInBrowser(commit: Commit) {
  try {
    const remotes = await call(
      invoke<Array<{ name: string; url: string; resolvedUrl?: string | null }>>("vcs_remotes", { repo: null }),
    );
    const branch = branches().find((b) => b.current);
    const upstream = branch?.upstream;
    const remoteName = upstream ? upstream.slice(0, upstream.indexOf("/")) : "origin";
    const remote = remotes.find((r) => r.name === remoteName) ?? remotes.find((r) => r.name === "origin");
    const url = remote ? (remote.resolvedUrl ?? remote.url) : null;
    const page = url ? commitWebUrl(url, commit.id) : null;
    if (!page) {
      notify({ kind: "warn", text: `No web URL for remote '${remoteName}'` });
      return;
    }
    const result = await openUrl(page);
    if (!result.opened) notify({ kind: "warn", text: `No app handles ${page}` });
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Hosts that serve `git@host:/o/r.git` as the repository `o/r`; elsewhere it is a folder of the server. */
const SERVICE_HOST = /(?:^|\.)(?:github|gitlab|gitee|gitcode|bitbucket)\./i;

/** SSH front hosts that serve the same service as the web host in the value, as the reference's aliases. */
const WEB_HOST_ALIASES: Record<string, string> = {
  "ssh.bitbucket.org": "bitbucket.org",
  "ssh.github.com": "github.com",
  "altssh.gitlab.com": "gitlab.com",
};

/**
 * Web page of a git remote URL, as the reference's `remoteWebUrl` builds it
 * (src/features/vcs/model.ts:239): an http(s) remote keeps its scheme and
 * port, an ssh or git one opens on https without its port; null for folders.
 */
function remoteWebUrl(url: string): string | null {
  const u = url
    .trim()
    .replace(/\/+$/, "")
    .replace(/\.git$/, "");
  let scheme = "https";
  let host: string;
  let port = "";
  let path: string;
  const scp = /^(?:[^@/]+@)?([^:/]+):(?!\/\/)(.+)$/.exec(u);
  const full = /^(ssh|git|https?):\/\/(?:[^@/]+@)?([^/:]+)(:\d+)?\/(.+)$/.exec(u);
  if (full) {
    [, , host, , path] = full as unknown as [string, string, string, string, string];
    if (full[1]!.startsWith("http")) [scheme, port] = [full[1]!, full[3] ?? ""];
  } else if (scp) {
    [, host, path] = scp as unknown as [string, string, string];
    if (/^[\\/]/.test(path) && !SERVICE_HOST.test(host)) return null;
  } else return null;
  host = WEB_HOST_ALIASES[host.toLowerCase()] ?? host;
  return `${scheme}://${host}${port}/${path.replace(/^\/+/, "")}`;
}

/** Commit page on the remote's web UI (Bitbucket uses `/commits/`), as the reference's `commitWebUrl`. */
function commitWebUrl(remoteUrl: string, sha: string): string | null {
  const base = remoteWebUrl(remoteUrl);
  if (!base) return null;
  return `${base}/${/bitbucket\.org\//.test(base) ? "commits" : "commit"}/${sha}`;
}

// --- the revision browser --------------------------------------------------------

/** The revision the browser shows, and the lazily loaded directories' children. */
const browserFor = signal<string | null>(null);
const browserShortId = signal("");
const browserDirs = signal<Readonly<Record<string, string[]>>>({});
const browserQuery = signal("");
const browserSelected = signal<string | null>(null);
const browserFile = signal<{ path: string; text: string } | null>(null);
const browserLoading = signal(false);
const browserError = signal("");

/** Opens the repository browser at a revision, as the reference's `browseRepositoryAt` does. */
async function openRevisionBrowser(id: string, shortId: string) {
  browserFor.set(id);
  browserShortId.set(shortId);
  browserDirs.set({});
  browserQuery.set("");
  browserSelected.set(null);
  browserFile.set(null);
  browserError.set("");
  browserLoading.set(true);
  try {
    const roots = await call(invoke<string[]>("vcs_revision_children", { repo: null, revision: id, directory: "" }));
    browserDirs.set({ "": roots });
  } catch (e) {
    browserError.set(e instanceof Error ? e.message : String(e));
  } finally {
    browserLoading.set(false);
  }
}

/** Loads a directory's children, as the reference's browser does on expand. */
async function loadBrowserDir(path: string) {
  const revision = browserFor();
  if (!revision) return;
  try {
    const children = await call(
      invoke<string[]>("vcs_revision_children", {
        repo: null,
        revision,
        directory: path.replace(/\/$/, ""),
      }),
    );
    browserDirs.set({ ...browserDirs(), [path]: children });
  } catch (e) {
    browserError.set(e instanceof Error ? e.message : String(e));
  }
}

/** The repository version of a file at the revision, as the reference's browser previews it. */
async function openBrowserFile(path: string) {
  const revision = browserFor();
  if (!revision) return;
  browserSelected.set(path);
  browserFile.set(null);
  try {
    const abs = await absPath(path);
    const text = await call(invoke<string | null>("vcs_file_at", { path: abs, rev: revision }));
    browserFile.set({ path, text: text ?? "" });
  } catch (e) {
    browserError.set(e instanceof Error ? e.message : String(e));
  }
}

/** The browser's tree items: the loaded directories, filtered by the query. */
const browserItems = computed((): TreeItem[] => {
  const dirs = browserDirs();
  const query = browserQuery().trim().toLowerCase();
  const matches = (path: string) => !query || path.toLowerCase().includes(query);
  const build = (dir: string): TreeItem[] =>
    (dirs[dir] ?? [])
      .filter((child) => !query || subtreeMatches(child, dirs))
      .map((child) => ({
        id: child,
        label: child.replace(/\/$/, "").split("/").at(-1) ?? child,
        children: dirs[child] ? build(child) : undefined,
      }));
  const subtreeMatches = (path: string, all: Readonly<Record<string, string[]>>): boolean => {
    if (matches(path)) return true;
    return (all[path] ?? []).some((child) => subtreeMatches(child, all));
  };
  return build("");
});

/** Every directory key of the browser's loaded tree. */
function browserFolderKeys(): string[] {
  const keys: string[] = [];
  const walk = (dir: string) => {
    for (const child of browserDirs()[dir] ?? []) {
      if (child.endsWith("/")) {
        keys.push(child);
        if (browserDirs()[child]) walk(child);
      }
    }
  };
  walk("");
  return keys;
}

const browserCollapsed = signal<ReadonlySet<string>>(new Set());
const browserExpanded = computed(() => browserFolderKeys().filter((k) => !browserCollapsed().has(k)));

/** The revision browser dialog, the reference's `RevisionBrowser` reduced to this port's primitives. */
function RevisionBrowserDialog() {
  const width = 720;
  const height = 480;
  return (
    <Dialog
      open={browserFor() !== null}
      onOpenChange={(e) => {
        if (!e.open) browserFor.set(null);
      }}
      accessibilityLabel="Repository at Revision"
      class="bg-popover rounded-md border border-border"
      style={{ width, height, ...centreMargin(width, height) }}
    >
      <View class="flex-1 gap-2 p-3">
        <View class="flex-row items-center gap-2">
          <Text class="text-[13px] font-medium text-fg">{`Repository at ${browserShortId()}`}</Text>
          <Button
            accessibilityLabel="Close"
            onPress={() => browserFor.set(null)}
            class="ml-auto h-6 rounded-md px-2 hover:bg-bg-hover"
          >
            <Text class="text-[13px] text-fg-secondary">Close</Text>
          </Button>
        </View>
        <Input
          value={browserQuery()}
          placeholder="Search repository files"
          accessibilityLabel="Search repository files"
          onChange={(e) => browserQuery.set(e.value)}
          class="bg-bg-field border border-border rounded-md px-2 text-[13px] text-fg"
          style={{ height: 28 }}
        />
        <If when={browserLoading()}>
          <Text class="text-[13px] text-fg-muted">Loading…</Text>
        </If>
        <If when={!!browserError()}>
          <Text class="text-[13px] text-danger">{browserError()}</Text>
        </If>
        <View class="flex-1 flex-row gap-2 min-h-0">
          <View class="min-w-0" style={{ width: 240 }}>
            <Tree
              class="flex-1"
              items={browserItems()}
              expanded={browserExpanded()}
              onExpandedChange={(e) =>
                browserCollapsed.set(new Set(browserFolderKeys().filter((k) => !e.expanded.includes(k))))
              }
              onExpand={(e) => {
                if (!browserDirs()[e.id]) void loadBrowserDir(e.id);
              }}
              onItemPress={(e) => {
                if (!e.id.endsWith("/")) void openBrowserFile(e.id);
              }}
              accessibilityLabel="Repository files"
              itemClass="rounded-sm hover:bg-bg-hover"
              renderItem={(row) => <BrowserRowView row={row} />}
              empty={<Text class="px-2 py-1 text-[13px] text-fg-subtle">No files</Text>}
            />
          </View>
          <View class="flex-1 border-l border-border pl-2 min-w-0">
            <If
              when={!!browserFile()}
              else={<Text class="text-[13px] text-fg-muted">Select a file to view its repository version</Text>}
            >
              <Text class="text-[13px] text-fg-muted pb-1">{browserFile()?.path}</Text>
              {/* Repository file view: the reference shows source previews in --fs-code 13px
                   monospace (SourcePreview.module.css:12-16). */}
              <Each of={(browserFile()?.text ?? "").split("\n")}>
                {(line: () => string) => <Text class="text-[13px] font-mono leading-5 text-fg">{line() || " "}</Text>}
              </Each>
            </If>
          </View>
        </View>
      </View>
    </Dialog>
  );
}

function BrowserRowView(props: { row: TreeEntry }) {
  const isFolder = () => props.row.id.endsWith("/");
  const iconSrc = () => (isFolder() ? folderIcon() : fileIconFor(props.row.label));
  return (
    <View class="flex-row items-center gap-2" style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}>
      <If when={isFolder()}>
        <Chevron open={browserExpanded().includes(props.row.id)} />
      </If>
      <Image src={iconSrc()} style={{ width: 13, height: 13, tintColor: token("fg-icon") }} />
      <Text class="text-[13px] text-fg truncate">{props.row.label}</Text>
    </View>
  );
}

// --- the commit context menu ------------------------------------------------------

/**
 * The commits the log's selection holds, in the log's own order, as the
 * reference's `commitsArg` reads its selection. The tree keeps one row,
 * so the selection is the one commit its details pane holds, else none.
 */
function selectedCommits(): Commit[] {
  const id = detailsFor();
  const commit = id ? commitOf(id) : undefined;
  return commit ? [commit] : [];
}

/** `canApplyCommits`: at least one commit, none a merge commit (multiRoot.ts:17). */
function canApplyCommits(list: readonly Commit[]): boolean {
  return list.length > 0 && !list.some((c) => c.parents.length > 1);
}

/** The Cherry-Pick toolbar button's gate, the FilterBar's `canCherryPick`. */
function canCherryPick(): boolean {
  return canApplyCommits(selectedCommits());
}

/**
 * Cherry-Pick of the selection, as the reference's `vcs.log.cherryPick`
 * runs it: `vcs_operation` cherry-pick, commits oldest first
 * (`applyCommitSelection` reverses its newest-first selection).
 */
async function cherryPickSelection() {
  const selection = selectedCommits();
  if (!canApplyCommits(selection)) return;
  for (const commit of [...selection].reverse()) {
    await runOperation({ op: "cherryPick", commits: [commit.id] }, `Cherry-picked ${commit.shortId}`);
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
    else if (picked === "maximize-message") void maximizeMessage(commit);
    else if (picked === "copy-message") void Clipboard.writeText(commit.message ?? commit.summary);
    else if (picked === "create-patch") void createCommitPatch(id);
    else if (picked === "cherry-pick")
      void runOperation({ op: "cherryPick", commits: [id] }, `Cherry-picked ${commit.shortId}`);
    else if (picked === "checkout-revision") void checkoutRevision(commit);
    else if (picked === "show-repository-at-revision") void showRepositoryAt(commit);
    else if (picked === "compare-with-local") void compareWithLocal(commit);
    else if (picked === "create-branch") void newBranchAt(commit);
    else if (picked === "reset") void resetTo(commit, at);
    else if (picked === "revert") void runOperation({ op: "revert", commits: [id] }, `Reverted ${commit.shortId}`);
    else if (picked === "undo-commit") void undoCommit(commit);
    else if (picked === "edit-message") void editMessage(commit);
    else if (picked === "new-tag") void newTagAt(commit);
    else if (picked === "go-to-parent") void goToParent(commit);
    else if (picked === "go-to-child") void goToChild(commit);
    else if (picked === "view-in-browser") void viewInBrowser(commit);
  });
}

/**
 * Maximize Commit Message, as the reference's `openCommitMessages` does: the
 * full message in a dialog, here the shell's own AlertDialog-shaped prompt
 * with no input, the closest surface this port has to the reference's dialog.
 */
async function maximizeMessage(commit: Commit) {
  const detailsOf = detailsFor() === commit.id ? details() : null;
  const text = detailsOf?.message ?? commit.message ?? commit.summary;
  await AlertDialog.show({
    title: commit.parents.length > 1 ? "Commit Messages" : "Commit Message",
    description: `${commit.shortId} ${commit.author}\n\n${text}`,
    actions: [{ id: "close", label: "Close", role: "cancel" }],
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

// --- the change tree ------------------------------------------------------------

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
      {/* Tree rows are --fs-ui 13px (Tree.module.css:303, tokens.css:390); a
         group label is a regular row in --fg-strong, only the staging groups
         go semibold (CommitView.module.css:110-114). */}
      <If when={node()?.type === "group" || !node()}>
        <Text class="text-[13px] font-semibold text-fg">{props.row.label}</Text>
      </If>
      <If when={node()?.type === "dir"}>
        <Text class="text-[13px] text-fg">{`${props.row.label}/`}</Text>
      </If>
      <If when={node()?.type === "file"}>
        {() => {
          const file = node()!;
          const kind = file.kind ?? "modified";
          return (
            <>
              <Text class={`w-4 text-[13px] font-semibold ${KIND_CLASS[kind]}`}>{KIND_BADGE[kind]}</Text>
              <Text class="text-[13px] text-fg truncate">{props.row.label}</Text>
              <If when={!!file.origin}>
                <Text class="text-[13px] text-fg-subtle truncate">{file.origin}</Text>
              </If>
            </>
          );
        }}
      </If>
    </View>
  );
}

// --- the branch tree ------------------------------------------------------------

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
 * The branch tree filtered by the Branches pane's own filter, as the
 * reference's `filterBranchTree` narrows its pane.
 */
const filteredBranchRoots = computed(() => {
  const query = branchQuery().trim().toLowerCase();
  if (!query) return branchRoots();
  const matches = (n: BranchTreeNode): BranchTreeNode | null => {
    const hit = (n.label ?? "").toLowerCase().includes(query) || (n.ref ?? "").toLowerCase().includes(query);
    const children = (n.children ?? []).map(matches).filter((c): c is BranchTreeNode => c !== null);
    if (hit || children.length) return { ...n, children: children.length ? children : n.children };
    return null;
  };
  return branchRoots()
    .map(matches)
    .filter((n): n is BranchTreeNode => n !== null);
});

const filteredBranchItems = computed((): TreeItem[] => {
  const toItems = (nodes: readonly BranchTreeNode[]): TreeItem[] =>
    nodes.map((n) => ({ id: n.key, label: n.label, children: n.children ? toItems(n.children) : undefined }));
  return toItems(filteredBranchRoots());
});

const filteredBranchById = computed(() => {
  const map = new Map<string, BranchTreeNode>();
  const walk = (nodes: readonly BranchTreeNode[]) => {
    for (const n of nodes) {
      map.set(n.key, n);
      if (n.children) walk(n.children);
    }
  };
  walk(filteredBranchRoots());
  return map;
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

/**
 * Update, as the reference's `updateSelection` runs it: fetch and fast-forward
 * the branch through `vcs_update_branches`.
 */
async function updateBranchRow(name: string) {
  try {
    await call(
      invokeStream<unknown>(
        "vcs_update_branches",
        { request: nextRequestId(), repo: null, branches: [name], shelfBatch: null },
        "onOutput",
        () => {},
      ),
    );
    notify({ kind: "info", text: `Updated ${name}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Push…, as the reference's Push pushes the branch to its upstream. */
async function pushBranchRow(name: string) {
  try {
    await call(
      invokeStream<unknown>(
        "vcs_remote",
        {
          request: nextRequestId(),
          repo: null,
          op: { op: "pushBranch", branch: name, revision: null, force_with_lease: false, set_upstream: false },
          shelfBatch: null,
        },
        "onOutput",
        () => {},
      ),
    );
    notify({ kind: "info", text: `Pushed ${name}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Rename…, the new name asked for as the reference's rename dialog does. */
async function renameBranchRow(node: BranchTreeNode) {
  if (!node.branch) return;
  const to = await askText("Rename Branch", `Rename ${node.ref} to`, "branch name");
  if (!to || to === node.ref) return;
  try {
    await call(invoke("vcs_rename_branch", { repo: null, from: node.ref, to, unsetUpstream: false }));
    notify({ kind: "info", text: `Renamed ${node.ref} to ${to}` });
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Show History, as the reference's `vcs.showLog` opens the branch's log. */
async function showBranchHistory(node: BranchTreeNode) {
  if (!node.ref) return;
  await setLogBranchFilter(node.ref);
  setGitTab("log");
}

/**
 * A branch row's menu, the reference's `branchMenu` for a local branch,
 * reduced to the commands this wire runs.
 */
function showBranchMenu(node: BranchTreeNode, at: { x: number; y: number }) {
  if (!node.branch) return;
  const items = branchMenuItems(node.branch, currentBranch());
  void showContextMenu<BranchPick>({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "checkout" && node.branch && !node.branch.current) void checkoutBranch(node.branch.name);
    else if (typeof picked === "object") void newBranchFrom(node);
    else if (picked === "worktree" && node.branch) void newWorktree(branchRef(node.branch.name, node.branch.remote));
    else if (picked === "compare") compareBranchWith(node);
    else if (picked === "show-diff" && node.ref) {
      void import("./compare").then(({ showWorktreeComparison }) => showWorktreeComparison(node.ref!, node.ref!));
    } else if (picked === "update" && node.branch?.upstream) void updateBranchRow(node.branch.name);
    else if (picked === "push" && node.branch) void pushBranchRow(node.branch.name);
    else if (picked === "rename") void renameBranchRow(node);
    else if (picked === "copy-name" && node.ref) void Clipboard.writeText(node.ref);
    else if (picked === "favorite" && node.ref) void toggleFavorite(node.ref);
    else if (picked === "history") void showBranchHistory(node);
    else if (picked === "delete") void deleteBranchRow(node);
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

/**
 * New Worktree, the path and branch asked for as the reference's dialog does.
 * `source` names the ref the worktree checks out, as the branch menu's New
 * Worktree from '<name>'… passes its `branchRef`; the tab's own button
 * starts at HEAD, as the toolbar's New Worktree… does.
 */
async function newWorktree(source = "HEAD") {
  const path = await askText("New Worktree", "New worktree's absolute path", "absolute path");
  if (!path) return;
  const branch = await askText("New Worktree", "New branch name, empty for detached", "branch name");
  if (branch === null) return;
  try {
    await call(
      invoke("vcs_add_worktree", {
        repo: null,
        path,
        commitish: source,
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

/**
 * Compare with '<current>', as the reference's `vcs.log.compareBranches`
 * does: the branch against the current branch, a revisions tab of the
 * Compare window over `vcs_diff_revisions` (the reference opens a branch
 * comparison editor; this shell's Compare tab draws the same two-revision
 * diff, current first as the reference's `showCompareRevisions` passes it).
 */
function compareBranchWith(branch: BranchTreeNode) {
  if (!branch.branch) return;
  void import("./compare").then(({ showRevisionsComparison }) =>
    showRevisionsComparison(
      currentBranch() ?? "",
      currentBranch() ?? "",
      branchRef(branch.branch!.name, branch.branch!.remote),
      branch.branch!.name,
    ),
  );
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
              <Text class="flex-1 text-[13px] text-fg truncate" style={{ maxWidth: "45%" }}>
                {isCurrent() ? "› " : ""}
                {tree.main ? `${worktreeName(tree.path)} (main)` : worktreeName(tree.path)}
              </Text>
              <Text class="text-[13px] text-fg-subtle truncate">{label}</Text>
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
      {/* The reference's worktrees toolbar: 20x20 icon buttons
         (WorktreesPanel.tsx:355-408). */}
      <HeaderButton title="Refresh" icon={refreshIcon} onPress={() => void refresh()} />
      <HeaderButton title="New Worktree…" icon={iconFor("plus")!} onPress={() => void newWorktree()} />
      <If when={mutable()}>
        <HeaderButton
          title="Remove Worktree…"
          icon={removeIcon}
          onPress={() => selected() && void removeWorktree(selected()!)}
        />
        <HeaderButton
          title="Move Worktree…"
          icon={exportIcon}
          onPress={() => selected() && void moveWorktree(selected()!)}
        />
        <HeaderButton
          title={selected()?.locked ? "Unlock Worktree" : "Lock Worktree"}
          icon={selected()?.locked ? unlockedIcon : lockedIcon}
          onPress={() => selected() && void toggleWorktreeLock(selected()!)}
        />
      </If>
      <HeaderButton title="Prune Worktrees…" icon={iconFor("trash")!} onPress={() => void pruneWorktrees()} />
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
        empty={<Text class="px-2 py-1 text-[13px] text-fg-subtle">No worktrees</Text>}
      />
      <If when={!!error()}>
        <Text class="text-[12px] text-danger">{error()}</Text>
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
    // No tag asset exists; the reference's tag rows carry the label's shape.
    if (n.kind === "tag") return "history";
    if (n.kind === "group" || n.kind === "remote" || n.kind === "folder") return "folder";
    return "branch";
  };
  const isCurrent = () => node()?.branch?.current ?? false;
  const isFavorite = () => !!node()?.ref && favoriteBranches().has(node()!.ref!);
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
      <Text class={`text-[13px] truncate ${isCurrent() ? "font-medium text-fg" : "text-fg"}`}>{props.row.label}</Text>
      <If when={isFavorite()}>
        <Text class="text-[10px] text-fg-secondary">★</Text>
      </If>
    </View>
  );
}

// --- commit log rows ----------------------------------------------------------------

function LogRowView(props: { row: TreeEntry }) {
  const commit = () => commitById().get(props.row.id);
  // The Log table's own rows are 26px tall at --fs-ui 13px
  // (GitLog.module.css:252-263), taller than the tree's --h-list-row 24.
  return (
    <View
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: 26 }}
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
              {/* The reference's `.hash`: mono, inheriting the row's 13px
                   fs-ui (GitLog.module.css:780). */}
              <Text class="text-[13px] text-fg-secondary" style={{ fontFamily: "var(--font-mono)" }}>
                {c.shortId}
              </Text>
              <Text class="flex-1 text-[13px] text-fg truncate">{c.summary}</Text>
              <Text class="text-[13px] text-fg-secondary truncate">{c.author}</Text>
            </View>
          );
        }}
      </If>
    </View>
  );
}

/** The date of a commit, as the reference's details pane words it. */
function commitDate(commit: Commit): string {
  return commit.timeMs ? new Date(commit.timeMs).toLocaleString() : "";
}

/** The author line, as the reference's details pane words it: name, email and date. */
function commitAuthorLine(commit: Commit): string {
  const date = commitDate(commit);
  const who = commit.email ? `${commit.author} <${commit.email}>` : commit.author;
  return date ? `${who}, ${date}` : who;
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
      <Text class="w-4 text-[13px] font-semibold text-vcs-modified">{FILE_BADGE[file.kind]}</Text>
      <Text class="flex-1 text-[13px] text-fg">{label}</Text>
    </View>
  );
}

/** The commit detail view: message, author, parent, branches, signature, changed files. */
function CommitDetailsView() {
  const shown = computed(() => details());
  const commit = () => shown()?.commit;
  const fileCount = () => shown()?.files.length ?? 0;
  return (
    <View class="flex-1 bg-card">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Button accessibilityLabel="Back to the log" onPress={closeDetails} class="px-2 rounded-md hover:bg-bg-hover">
          <Text class="text-[13px] text-fg-secondary">‹ Commits</Text>
        </Button>
        <Text class="flex-1 text-[13px] text-fg truncate">
          {commit() ? `${commit()?.shortId} ${commit()?.summary}` : ""}
        </Text>
      </View>
      <If
        when={detailsLoading()}
        else={<Text class="px-2 py-1 text-[12px] text-fg-subtle">{shown() ? "" : "No details for this commit"}</Text>}
      >
        <Text class="px-2 py-1 text-[12px] text-fg-subtle">Loading…</Text>
      </If>
      <If when={!!shown()}>
        <View class="gap-1 px-2 pb-2">
          <Text class="text-[13px] text-fg-secondary">{commitAuthorLine(commit()!)}</Text>
          <If when={!!commit()?.parents.length}>
            <View class="flex-row items-center gap-1">
              <Text class="text-[12px] text-fg-subtle">{commit()!.parents.length > 1 ? "Merge of" : "Parent"}</Text>
              <Each of={commit()!.parents}>
                {(parent: () => string) => (
                  <Button
                    accessibilityLabel={`Go to ${parent().slice(0, 8)}`}
                    onPress={() => void goToRevision(parent())}
                    class="rounded-sm hover:bg-bg-hover"
                  >
                    <Text class="text-[12px] text-fg">{parent().slice(0, 8)}</Text>
                  </Button>
                )}
              </Each>
            </View>
          </If>
          <If when={!!shown()?.branches.length}>
            <View class="flex-row items-center gap-1 flex-wrap">
              <Text class="text-[12px] text-fg-subtle">{`Containing branches (${shown()?.branches.length}):`}</Text>
              <Each of={shown()?.branches ?? []}>
                {(branch: () => string) => (
                  <Button
                    accessibilityLabel={`Filter to ${branch()}`}
                    onPress={() => void setLogBranchFilter(branch())}
                    class="rounded-sm hover:bg-bg-hover"
                  >
                    <Text class="text-[12px] text-fg">{branch()}</Text>
                  </Button>
                )}
              </Each>
            </View>
          </If>
          <If when={!!shown()?.signature}>
            <Text class="text-[12px] text-fg-subtle">{`Signature: ${shown()?.signature}`}</Text>
          </If>
          <Each of={(shown()?.message ?? "").split("\n")}>
            {/* The commit message box is --fs-ui 13px (GitLog.module.css:663-670). */}
            {(line: () => string) => <Text class="text-[13px] text-fg">{line() || " "}</Text>}
          </Each>
        </View>
        <View class="px-2 py-1">
          <Text class="text-[12px] font-semibold text-fg-secondary">{`${fileCount()} ${
            fileCount() === 1 ? "file" : "files"
          }`}</Text>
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
        class="bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
        style={{ height: 64 }}
      />
      <View class="flex-row items-center gap-2">
        {/* The reference's primary Button: 28px high, --fs-ui 13px
           (Button.module.css:2-14; --h-button 28, tokens.css:442). */}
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
          class="h-7 rounded-md bg-bg-button-primary px-3 text-[13px] text-fg-button-primary hover:bg-bg-button-primary-hover disabled:bg-bg-control disabled:text-fg-secondary"
        >
          <Text class="text-[13px] text-fg-button-primary">Commit</Text>
        </Button>
        <If when={!!error()}>
          <Text class="flex-1 text-[12px] text-danger">{error()}</Text>
        </If>
      </View>
    </View>
  );
}

/**
 * The header's own button: the base `Button` drops the press position, so the
 * menus (the Date filter, Recent Filters) need this shape instead, as
 * `project.tsx`'s `HeaderIconButton` is for the same reason.
 */
/** The header's action buttons, the reference's `IconButton size="small"`:
 * 20x20, 16px glyph, --fg-muted (Button.module.css:76-118; the tool window
 * header carries Git's fetch and the log refresh). */
function HeaderButton(
  props:
    | { title: string; icon: ImageAsset; onPress: (at: { x: number; y: number }) => void }
    | { label: string; title: string; onPress: (e: { x: number; y: number }) => void | Promise<unknown> },
) {
  if ("icon" in props) return <ToolWindowIconButton label={props.title} icon={props.icon} onPress={props.onPress} />;
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      onPress={(e: { pagePosition: { x: number; y: number } }) => {
        void props.onPress(e.pagePosition);
      }}
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.title}</Text>
        </Tooltip>
      }
      class="flex-row items-center justify-center rounded-md px-2 hover:bg-bg-hover"
      style={{ height: metrics.toolwindowHeader - 8 }}
    >
      <Text class="text-[13px] text-fg-secondary">{props.title}</Text>
    </View>
  );
}

/** The branch bar: the current branch, pressed to switch, as the reference's toolbar branch widget does. */
function BranchBar() {
  const label = () => currentBranch() ?? "Checkout Branch";
  return (
    <Button
      accessibilityLabel="Checkout Branch"
      onPress={() => void switchBranch()}
      class="h-6 rounded-md px-2 text-[13px] text-fg-strong hover:bg-bg-hover"
    >
      <Image src={iconFor("branch")} style={{ width: 13, height: 13, tintColor: token("fg-icon") }} />
      <Text class="text-[13px] text-fg-strong">{label()}</Text>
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
      <HeaderButton title="Refresh" icon={refreshIcon} onPress={() => void refresh()} />
      <HeaderButton title="Fetch" icon={gitFetchIcon} onPress={() => void runAction("vcs.fetch")} />
      <HeaderButton title="Pull" icon={gitPullIcon} onPress={() => void runAction("vcs.pull")} />
      <HeaderButton title="Push" icon={gitPushIcon} onPress={() => void runAction("vcs.push")} />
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

/** The Date filter's menu, the reference's presets and All, at the press point. */
async function pickLogDate(at: { x: number; y: number }) {
  const ALL = "\u0000all";
  const picked = await showContextMenu<string>({
    x: at.x,
    y: at.y,
    items: [
      { value: ALL, label: "All", checked: logDate() === null },
      ...DATE_OPTIONS.map((o) => ({
        value: String(o.days),
        label: o.label,
        checked: logDate()?.label === o.label,
      })),
    ],
  });
  if (picked === null) return;
  await setLogDateFilter(picked === ALL ? null : Number(picked));
}

/** The Paths filter's editor, the reference's Select… flow over a text field. */
async function editLogPaths() {
  const result = await promptText({
    title: "Paths",
    description: "Repository-relative paths, comma-separated",
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: {
      placeholder: "src, docs",
      selectTextOnFocus: true,
      ...(logPaths().length ? { defaultValue: logPaths().join(", ") } : {}),
    },
  });
  if (result.action !== "ok") return;
  const raw = result.value ?? "";
  const paths = raw
    .split(",")
    .map((p) => p.trim())
    .filter(Boolean);
  await setLogPathsFilter(paths);
}

/** The Recent Filters menu, the remembered sets at the press point. */
async function pickRecentFilters(at: { x: number; y: number }) {
  await loadRecentFilters();
  const list = recentFilters();
  if (!list.length) {
    notify({ kind: "info", text: "No recent filters" });
    return;
  }
  const picked = await showContextMenu<RecentFilters>({
    x: at.x,
    y: at.y,
    items: list.map((f) => ({ value: f, label: recentFiltersLabel(f) })),
  });
  if (picked) await applyRecentFilters(picked);
}

/** One filter button of the log's filter row, as the reference's `FilterButton` reads. */
function FilterButton(props: {
  label: string;
  value: string | null;
  onOpen: (at: { x: number; y: number }) => void;
  onClear: () => void;
}) {
  return (
    <View class="flex-row items-center">
      {/* The reference's FilterButton: 24px high, --fs-ui 13px, --fg at rest
         and the value in --fg-strong (GitLog.module.css:159-189). */}
      <View
        role="button"
        accessibilityLabel={props.label}
        onPress={(e: { pagePosition: { x: number; y: number } }) => props.onOpen(e.pagePosition)}
        class={`flex-row items-center justify-center rounded-md px-2 hover:bg-bg-hover ${
          props.value ? "text-fg" : "text-fg-secondary"
        }`}
        style={{ height: metrics.control }}
      >
        <Text class="text-[13px] text-fg-secondary">
          {props.value ? `${props.label}: ` : props.label}
          {props.value ? <Text class="text-fg">{props.value}</Text> : null}
        </Text>
        <If when={!props.value}>
          <Text class="text-[10px] text-fg-secondary">▾</Text>
        </If>
      </View>
      <If when={!!props.value}>
        <Button
          accessibilityLabel={`Clear ${props.label} filter`}
          onPress={props.onClear}
          class="h-6 rounded-md px-1 hover:bg-bg-hover"
        >
          <Text class="text-[13px] text-fg-secondary">✕</Text>
        </Button>
      </If>
    </View>
  );
}

/**
 * The log's filter row, as the reference's FilterBar reads: the Text or hash
 * field with its Regex and Match Case toggles, the Branch, User, Date and
 * Paths filter buttons, then Recent Filters, Refresh and Go to
 * Hash/Branch/Tag.
 */
function LogFilters() {
  const dateLabel = () => logDate()?.label ?? null;
  const pathsLabel = () => (logPaths().length ? logPaths().join(", ") : null);
  return (
    <View class="flex-row items-center gap-2 flex-wrap">
      <View class="flex-row items-center gap-1">
        {/* The reference's filter field: 28px high, --fs-ui 13px
           (SearchField, Input.module.css:64-85). */}
        <Input
          value={logText()}
          placeholder="Text or hash"
          accessibilityLabel="Filter by message"
          onChange={(e) => void setLogTextFilter("text", e.value)}
          class="bg-bg-field border border-border rounded-md px-2 text-[13px] text-fg"
          style={{ height: 28, width: 140 }}
        />
        <Button
          accessibilityLabel="Regex"
          onPress={() => void setLogTextOption("regex", !logRegex())}
          class={`h-6 rounded-md px-2 text-[13px] hover:bg-bg-hover ${logRegex() ? "text-fg" : "text-fg-secondary"}`}
        >
          <Text class="text-[13px]">.*</Text>
        </Button>
        <Button
          accessibilityLabel="Match Case"
          onPress={() => void setLogTextOption("matchCase", !logMatchCase())}
          class={`h-6 rounded-md px-2 text-[13px] hover:bg-bg-hover ${
            logMatchCase() ? "text-fg" : "text-fg-secondary"
          }`}
        >
          <Text class="text-[13px]">Cc</Text>
        </Button>
      </View>
      <FilterButton
        label="Branch"
        value={logBranch()}
        onOpen={() => void pickLogBranch()}
        onClear={() => void setLogBranchFilter(null)}
      />
      <FilterButton
        label="User"
        value={logAuthor()}
        onOpen={() => void pickLogUser()}
        onClear={() => void setLogAuthorFilter(null)}
      />
      <FilterButton
        label="Date"
        value={dateLabel()}
        onOpen={(at) => void pickLogDate(at)}
        onClear={() => void setLogDateFilter(null)}
      />
      <FilterButton
        label="Paths"
        value={pathsLabel()}
        onOpen={() => void editLogPaths()}
        onClear={() => void setLogPathsFilter([])}
      />
      <HeaderButton label="Recent Filters" title="Recent Filters" onPress={(e) => void pickRecentFilters(e)} />
      <HeaderButton label="Refresh" title="Refresh" onPress={() => void refresh()} />
      {/* The reference's cherry-pick toolbar button: enabled while the
         selection holds commits it can apply (`canApplyCommits`: at least
         one, none a merge commit), as the FilterBar's own gate recomputes
         the commit menu's rule per selection. */}
      <ToolWindowIconButton
        label="Cherry-Pick"
        icon={iconFor("cherry-pick")!}
        disabled={!canCherryPick()}
        onPress={() => void cherryPickSelection()}
      />
      <HeaderButton label="Go to Hash/Branch/Tag" title="Go to Hash/Branch/Tag" onPress={() => void goToRef()} />
    </View>
  );
}

/** The User filter's menu, as the reference's openUser offers the log's authors. */
async function pickLogUser() {
  try {
    const users = await call(invoke<string[]>("vcs_log_users", { repo: null }));
    const picked = await pickOne<string>({
      title: "Filter by User",
      items: users.map((u) => ({ key: u, label: u, value: u })),
      empty: "No users",
    });
    if (picked === null) return;
    await setLogAuthorFilter(picked);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Sets the author filter and reloads, as the reference's User filter does. */
export async function setLogAuthorFilter(author: string | null) {
  logAuthor.set(author);
  await rememberFilters();
  await refresh();
}

function GitPanel() {
  void refresh();
  void loadFavorites();
  void loadRecentFilters();
  effect(() => onEvent("vcsChanged", () => void refresh()));
  return (
    <View class="flex-1 gap-2 bg-card p-2">
      {/* The revision browser is the Git window's own dialog, mounted once as the reference mounts it. */}
      <RevisionBrowserDialog />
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

/**
 * The Branches pane of the Log tab, the reference's `BranchesPanel` reduced to
 * this port's tree: its vertical tool rail (the reference's `branchesTools`,
 * a `toolWindowRail` column), its own filter bar and the branch tree.
 */
function BranchRailButton(props: { title: string; icon: ImageAsset; onPress: () => void }) {
  return (
    <View
      role="button"
      accessibilityLabel={props.title}
      onPress={() => props.onPress()}
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.title}</Text>
        </Tooltip>
      }
      class="items-center justify-center rounded-md hover:bg-bg-hover"
      style={{ width: 24, height: 24 }}
    >
      <Image src={props.icon} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
    </View>
  );
}

function LogBranchesPane() {
  const selected = () => filteredBranchById().get(branchSelected() ?? "");
  return (
    <View class="flex-row flex-1 min-h-0 min-w-0" style={{ width: 220 }}>
      {/*
       * The tool rail on the pane's left edge, as the reference's own
       * `branchesTools` stands its `toolWindowRail` column of icon buttons.
       */}
      <View
        class="flex-col items-center gap-0.5 py-1 border-r border-border"
        style={{ width: 32 }}
        accessibilityLabel="Branches"
      >
        <BranchRailButton title="Hide Branches" icon={arrowLeft} onPress={() => logShowBranches.set(false)} />
        <BranchRailButton title="New Branch…" icon={iconFor("plus")!} onPress={() => void newBranchAtSelected()} />
        <BranchRailButton
          title="Update Selected"
          icon={downloadIcon}
          onPress={() => {
            const name = selected()?.branch?.name;
            if (name) void updateBranchRow(name);
          }}
        />
        <BranchRailButton
          title="Delete Branch"
          icon={iconFor("trash")!}
          onPress={() => {
            const node = selected();
            if (node) void deleteBranchRow(node);
          }}
        />
        <BranchRailButton
          title="Navigate Log to Selected Branch"
          icon={locateIcon}
          onPress={() => {
            const node = selected();
            if (node) void showBranchHistory(node);
          }}
        />
        <BranchRailButton
          title={
            selected()?.ref && favoriteBranches().has(selected()!.ref!) ? "Remove from Favorites" : "Add to Favorites"
          }
          icon={pinIcon}
          onPress={() => {
            const ref = selected()?.ref;
            if (ref) void toggleFavorite(ref);
          }}
        />
        <BranchRailButton title="Fetch" icon={gitIcon} onPress={() => void runAction("vcs.fetch")} />
        <BranchRailButton title="Refresh" icon={iconFor("refresh")!} onPress={() => void refresh()} />
        <BranchRailButton title="Expand All" icon={expandAllIcon} onPress={() => branchCollapsed.set(new Set())} />
        <BranchRailButton
          title="Collapse All"
          icon={collapseAllIcon}
          onPress={() => branchCollapsed.set(new Set(defaultExpandedKeys(branchRoots(), currentBranch())))}
        />
      </View>
      <View class="flex-col flex-1 min-w-0">
        <View class="flex-none flex-row items-center px-1.5" style={{ height: 32 }}>
          <Input
            value={branchQuery()}
            placeholder="Branch or tag"
            accessibilityLabel="Filter branches and tags"
            onChange={(e) => branchQuery.set(e.value)}
            class="flex-1 bg-bg-field border border-border rounded-md px-2 text-[13px] text-fg"
            style={{ height: 28 }}
          />
        </View>
        <Tree
          class="flex-1"
          items={filteredBranchItems()}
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
          accessibilityLabel="Branch tree"
          itemClass="rounded-sm hover:bg-bg-hover"
          renderItem={(row) => <BranchRowView row={row} />}
          empty={<Text class="px-2 py-1 text-[13px] text-fg-subtle">No matching branches</Text>}
        />
      </View>
    </View>
  );
}

/** New Branch… of the Branches pane, starting at the selected branch's tip. */
async function newBranchAtSelected() {
  const node = filteredBranchById().get(branchSelected() ?? "");
  if (node?.ref) await newBranchFrom(node);
  else {
    // No selection: the reference's action starts at HEAD.
    const head = commits()[0];
    if (head) await newBranchAt(head);
  }
}

/** The Log tab's body: the Branches pane beside the commits, with the filters. */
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
        <View class="flex-1 flex-row gap-2 min-h-0">
          {/*
           * The branches pane sits beside the commits and can be hidden, as
           * the reference's own horizontal split holds it (18%, 120 points at
           * least) behind its Hide Branches / Show Branches toggle.
           */}
          {logShowBranches() ? <LogBranchesPane /> : null}
          <View class="flex-1 min-w-0">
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
              empty={<Text class="px-2 py-1 text-[13px] text-fg-subtle">No commits</Text>}
            />
          </View>
          <If when={!logShowBranches()}>
            <HeaderButton label="Show" title="Show Branches" onPress={() => logShowBranches.set(true)} />
          </If>
        </View>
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
              empty={<Text class="px-2 py-1 text-[13px] text-fg-subtle">No branches</Text>}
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
              empty={<Text class="px-2 py-1 text-[13px] text-fg-subtle">No changes</Text>}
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
