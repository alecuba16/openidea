/**
 * The Git tool window: working-copy changes, recent commits, a commit box and a
 * commit detail view.
 *
 * Ported from the desktop app's VCS tool window: staged rows before unstaged
 * ones, grouped by change kind with a letter badge, then the log's subjects.
 * Data comes from `vcs_status` / `vcs_log`; the backend's `vcsChanged` event
 * refreshes both, so no polling.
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
 */
import { computed, effect, signal, Clipboard, Image, List, Text, token, View } from "nsh";
import { Button, Input, Tooltip, AlertDialog } from "nsh/base";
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
import type { Panel } from "./types";

type ChangeKind = "added" | "modified" | "deleted" | "renamed" | "untracked" | "ignored" | "conflicted";

type FileStatus = {
  path: string;
  relPath: string;
  staged: ChangeKind | null;
  unstaged: ChangeKind | null;
  renamedFrom: string | null;
  dir?: boolean;
};

type Commit = {
  id: string;
  shortId: string;
  author: string;
  summary: string;
  message?: string;
  refs?: string[];
};

const KIND_LABEL: Record<ChangeKind, string> = {
  added: "Added",
  modified: "Modified",
  deleted: "Deleted",
  renamed: "Renamed",
  untracked: "Untracked",
  ignored: "Ignored",
  conflicted: "Conflicted",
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

type Row =
  | { type: "section"; label: string }
  | { type: "group"; label: string; key: string }
  | { type: "change"; badge: string; colorClass: string; label: string; path: string; key: string }
  | { type: "commit"; shortId: string; author: string; summary: string; key: string };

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
    commits.set(
      await call(
        invoke<Commit[]>("vcs_log", {
          repo: null,
          query: logQuery(),
        }),
      ),
    );
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
  try {
    const info = await call(invoke<{ head: string | null }>("vcs_branch_info", { repo: null }));
    currentBranch.set(info.head);
  } catch {
    // A project without git has no branch to name; the bar says so itself.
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

function groupRows(slot: "staged" | "unstaged"): Row[] {
  const groups = new Map<ChangeKind, FileStatus[]>();
  for (const file of files()) {
    const kind = file[slot];
    if (!kind) continue;
    const group = groups.get(kind);
    if (group) group.push(file);
    else groups.set(kind, [file]);
  }
  const rows: Row[] = [];
  for (const [kind, group] of groups) {
    rows.push({ type: "group", label: KIND_LABEL[kind], key: `${slot}-${kind}` });
    for (const file of group) {
      const label = file.renamedFrom ? `${file.relPath} (from ${file.renamedFrom})` : file.relPath;
      rows.push({
        type: "change",
        badge: KIND_BADGE[kind],
        colorClass: KIND_CLASS[kind],
        label,
        path: file.path,
        key: `${slot}-${file.path}`,
      });
    }
  }
  return rows;
}

const rows = computed<Row[]>(() => [
  { type: "section", label: "Changes" },
  ...groupRows("staged"),
  ...groupRows("unstaged"),
  { type: "section", label: "Commits" },
  ...commits().map((c) => ({
    type: "commit" as const,
    shortId: c.shortId,
    author: c.author,
    summary: c.summary,
    key: c.id,
  })),
]);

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
function showChangeMenu(path: string, relPath: string, at: { x: number; y: number }) {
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
    else if (picked === "copy-name") void Clipboard.writeText(relPath.split("/").pop() ?? relPath);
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
    const branches = await call(invoke<Branch[]>("vcs_branches", { repo: null }));
    if (!branches.length) {
      notify({ kind: "info", text: "No branches" });
      return;
    }
    const picked = await pickOne({
      title: "Checkout Branch",
      items: branchPickItems(branches),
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
  const branches = containingBranches(commit.refs);
  const items = commitMenuItems(commit.shortId, branches);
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

function RowView(props: { row: Row }) {
  const row = props.row;
  if (row.type === "section") {
    return <Text class="px-2 py-1 text-[11px] font-semibold text-fg-secondary">{row.label}</Text>;
  }
  if (row.type === "group") {
    return <Text class="px-2 text-[11px] text-fg-secondary">{row.label}</Text>;
  }
  if (row.type === "change") {
    return (
      <View
        role="button"
        accessibilityLabel={row.label}
        onPress={() => void openFile(row.path)}
        onContextMenu={(e) => showChangeMenu(row.path, row.label, e.pagePosition)}
        class="flex-row items-center gap-2 px-2 hover:bg-bg-hover"
        style={{ height: metrics.row }}
      >
        <Text class={`w-4 text-[12px] font-semibold ${row.colorClass}`}>{row.badge}</Text>
        <Text class="flex-1 text-[12px] text-fg">{row.label}</Text>
      </View>
    );
  }
  return (
    <View
      role="button"
      accessibilityLabel={`${row.shortId} ${row.summary}`}
      class="flex-row items-center gap-2 px-2 hover:bg-bg-hover"
      style={{ height: metrics.row }}
      onPress={() => void openDetails(row.key)}
      onContextMenu={(e) => showCommitMenu(row.key, e.pagePosition)}
    >
      <Text class="text-[12px] text-fg-secondary">{row.shortId}</Text>
      <Text class="flex-1 text-[12px] text-fg">{row.summary}</Text>
      <Text class="text-[11px] text-fg-secondary">{row.author}</Text>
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
          Commit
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
      {props.label}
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

function GitHeader() {
  return (
    <>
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
    const branches = await call(invoke<Branch[]>("vcs_branches", { repo: null }));
    if (!branches.length) {
      notify({ kind: "info", text: "No branches" });
      return;
    }
    // "All" carries a sentinel, not null: a dismissed picker also resolves null.
    const ALL = "\u0000all";
    const picked = await pickOne<string>({
      title: "Filter by Branch",
      items: [
        { key: "all", label: "All", value: ALL },
        ...branches
          .filter((b) => !b.name.endsWith("/HEAD"))
          .map((b) => ({ key: b.name, label: b.name, value: b.name })),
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
        {branchLabel()}
      </Button>
    </View>
  );
}

function GitPanel() {
  void refresh();
  effect(() => onEvent("vcsChanged", () => void refresh()));
  return (
    <View class="flex-1 gap-2 bg-card p-2">
      <BranchBar />
      <LogFilters />
      <If
        when={!!detailsFor()}
        else={
          <List
            each={rows()}
            keyExtractor={(row) => (row.type === "section" ? `section-${row.label}` : row.key)}
            estimatedItemSize={metrics.row}
            class="flex-1"
          >
            {(item) => <RowView row={item()} />}
          </List>
        }
      >
        <CommitDetailsView />
      </If>
      <CommitBox />
    </View>
  );
}

export const panel: Panel = {
  id: "git",
  render: () => <GitPanel />,
  header: () => <GitHeader />,
};
