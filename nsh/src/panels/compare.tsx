/**
 * The Compare tool window: one closable tab per comparison, as the reference's
 * `compareTool.tsx` keeps them. A tab is a revision against the working tree
 * (`vcs_diff_with_worktree(repo, rev)`) or one revision against another
 * (`vcs_diff_revisions(repo, from, to)`), titled after what is compared.
 *
 * `vcs_diff_with_worktree(repo, rev)` returns the files that differ between a
 * revision and what is on disk right now, which is what the reference's Compare
 * window shows when it is opened from the log (`showWorktreeComparison`). The
 * revision to compare comes from the Git window's log or this panel's own
 * selector, which stays for a comparison without one.
 *
 * The two-revision tab is the reference's Compare Versions (`showCompareVersions`):
 * the panel offers both revisions, prefilled with the selected commit's first
 * parent and the commit itself, as the reference stands the parent beside the
 * commit. The list comes from `vcs_diff_revisions`, and opening a file reads
 * each side at its own revision through `vcs_file_at`.
 *
 * A second tab kind compares the clipboard against a file (or the editor's
 * selection of it), as the reference's `diff.compareWithClipboard` opens: the
 * same `diffRows` layout over `vcs_diff_hunks(oldText, newText)`, which needs
 * no revision, so `clipboardDiff.ts` carries that tab's own naming and reads.
 *
 * A third tab kind compares one local file with its copy on a deployment
 * server, the reference's `deployment.compareWith[Default]` (its `openPreview`
 * over `deploy_compare`): `deployedDiff.ts` owns the pure rules and
 * `deployedCompare.ts` the reads, the tab here draws the same `diffRows`.
 * The reference opens this in its diff viewer; this port has no editor diff
 * surface, so the Compare window's tab is where its own diff kinds live.
 *
 * Ported: the header's closable comparison tabs with the reference's titles,
 * choosing a revision, the list of changed files with their change kind,
 * the counts, opening a file, the two-revision comparison, the clipboard
 * comparison, and the deployed comparison. A fourth tab kind carries a pull
 * request's two revisions, fetched by the Pull Requests window through
 * `gh_pr_prepare_diff`, which also answers the changed files so the tab needs
 * no second wire call. Not ported yet: the side-by-side
 * text diff beyond the two rows this port already draws, and the swapped
 * sides the reference's diff surface turns, which these rows cannot express.
 */
import { computed, effect, signal, Image, List, Text, token, View } from "nsh";
import { Button, Input, Tab, Tabs } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { openDocument } from "../editor/EditorArea";
import { showToolWindowById } from "../workbench/Workbench";
import { iconFor } from "../workbench/icons";
import { diffCounts, diffRows, type DiffHunk, type DiffRow } from "./diffView";
import { comparisonTitle, nextActiveAfterClose, prefillRevisions, revisionLabel, revisionsTitle } from "./compareTabs";
import { CLIPBOARD_LABEL, clipboardFileText, clipboardRightLabel, gatherClipboardComparison } from "./clipboardDiff";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type ChangeKind = "added" | "modified" | "deleted" | "renamed" | "untracked" | "ignored" | "conflicted";

type ChangedFile = {
  path: string;
  kind: ChangeKind;
  oldPath: string | null;
};

type Commit = { id: string; shortId: string; author: string; summary: string; parents?: readonly string[] };

const KIND_BADGE: Record<ChangeKind, string> = {
  added: "A",
  modified: "M",
  deleted: "D",
  renamed: "R",
  untracked: "U",
  ignored: "I",
  conflicted: "!",
};

const revision = signal("");

/** The two revisions a two-revision comparison runs between, as the reference's Compare Versions fields. */
const fromRevision = signal("");
const toRevision = signal("");

/** The latest commits, offered as the comparison base. */
const recent = signal<readonly Commit[]>([]);

/** One comparison open as a tab: IDEA's closable tab of the VCS changes view. */
type ComparisonTab = {
  id: number;
  title: string;
  rev: string;
  files: readonly ChangedFile[];
  error: string;
  loading: boolean;
  /** The clipboard comparison this tab is, or null for a revision one. */
  clipboard: ClipboardTab | null;
  /** The deployed comparison this tab is, or null for a revision one. */
  deployed: DeployedTab | null;
  /** The two revisions this tab compares, or null for a worktree one. */
  revisions: RevisionsTab | null;
  /** The pull request this tab compares, or null for a revision one. */
  pr: PrTab | null;
};

/** The two-revision tab's own state: both revisions and their labels. */
export type RevisionsTab = {
  fromRev: string;
  fromLabel: string;
  toRev: string;
  toLabel: string;
};

/** The clipboard tab's own state: the two sides' texts, already gathered. */
type ClipboardTab = {
  path: string;
  selection: string | null;
  clipboard: string;
  fileText: string;
};

/** The deployed tab's own state: the two sides' texts and labels, already read. */
export type DeployedTab = {
  local: string;
  remote: string;
  localLabel: string;
  remoteLabel: string;
};

/** A pull request tab's own state: the two revisions `gh_pr_prepare_diff` answered. */
export type PrTab = {
  fromRev: string;
  fromLabel: string;
  toRev: string;
  toLabel: string;
  /** The pull request's number, so the tab reuses the PR's files when reloaded. */
  number: number;
  /** The changed files the same fetch answered, so no second call loads the tab. */
  files: readonly ChangedFile[];
};

/** The open comparisons and which one is active, as the reference's `useCompareTool` keeps them. */
const tabs = signal<ComparisonTab[]>([]);
const activeId = signal<number | null>(null);

/** The next comparison's id, as the reference's `show` numbers them. */
let nextTabId = 1;

export function comparisonTabs(): readonly ComparisonTab[] {
  return tabs();
}

export function activeComparisonId(): number | null {
  return activeId();
}

/** The file the diff pane shows, or null while the list is the whole panel. */
const openPath = signal<string | null>(null);
/** The file the pane diffs, absolute: `vcs_diff_text` resolves it against the repository. */
const openAbs = signal<string | null>(null);
const diffRowsState = signal<readonly DiffRow[]>([]);
const diffFailure = signal("");
const diffLoading = signal(false);

/** Reveals the Compare tool window, as the reference's `ensureCompareWindow` does. */
function showCompareWindow() {
  showToolWindowById("compare");
}

/**
 * Opens the worktree comparison of `rev` as a tab, as the reference's
 * `showWorktreeComparison` does, and loads its file list. The comparison runs
 * for the tab whatever the panel showed before.
 */
export function showWorktreeComparison(rev: string, label: string) {
  const id = nextTabId++;
  tabs.update((list) => [
    ...list,
    {
      id,
      title: comparisonTitle(label),
      rev,
      files: [],
      error: "",
      loading: true,
      clipboard: null,
      deployed: null,
      revisions: null,
      pr: null,
    },
  ]);
  activateComparison(id);
  showCompareWindow();
  void loadComparison(id);
}

/**
 * Opens the two-revision comparison of `commit` as a tab, as the reference's
 * Compare Versions (`showCompareVersions`) does: the commit's first parent
 * against the commit, and loads its file list.
 */
export function showParentComparison(commit: Commit) {
  const { from, to } = prefillRevisions(commit);
  if (!from) return;
  // The title carries the parent's short id, which the log knows; the slice
  // stands in for a parent the panel has not seen.
  const parent = recent().find((c) => c.id === from);
  showRevisionsComparison(from, parent?.shortId ?? revisionLabel(from), to, commit.shortId);
}

/**
 * Opens the comparison of two revisions as a tab, as the reference's
 * `showCompareRevisions` does, and loads its file list over
 * `vcs_diff_revisions`.
 */
export function showRevisionsComparison(from: string, fromLabel: string, to: string, toLabel: string) {
  const id = nextTabId++;
  const revisions: RevisionsTab = { fromRev: from, fromLabel, toRev: to, toLabel };
  tabs.update((list) => [
    ...list,
    {
      id,
      title: revisionsTitle(fromLabel, toLabel),
      rev: "",
      files: [],
      error: "",
      loading: true,
      clipboard: null,
      deployed: null,
      revisions,
      pr: null,
    },
  ]);
  activateComparison(id);
  showCompareWindow();
  void loadRevisionsComparison(id);
}

/**
 * Opens the clipboard comparison as a tab, as the reference's
 * `diff.compareWithClipboard` does: the file (or its editor selection) against
 * the clipboard's text, drawn with the same `diffRows` the revision tab's pane
 * uses. Returns the notice the action reports when it cannot run.
 */
export async function showClipboardComparison(arg?: unknown): Promise<"noFile" | "noClipboard" | null> {
  const gathered = await gatherClipboardComparison(arg);
  if (gathered.kind !== "ok") return gathered.kind;
  const { path, selection, clipboard, title } = gathered;
  let fileText = "";
  let error = "";
  try {
    fileText = await clipboardFileText(path);
  } catch (e) {
    error = e instanceof Error ? e.message : String(e);
  }
  const id = nextTabId++;
  const clip: ClipboardTab = { path, selection, clipboard, fileText };
  tabs.update((list) => [
    ...list,
    {
      id,
      title,
      rev: "",
      files: [],
      error,
      loading: false,
      clipboard: clip,
      deployed: null,
      revisions: null,
      pr: null,
    },
  ]);
  activateComparison(id);
  showCompareWindow();
  return null;
}

/**
 * Opens the deployed comparison `preview` gathered its texts for, as the
 * reference's `openPreview` opens its answer in the diff viewer: this port's
 * diff surface is the Compare window, so the tab here carries the texts and
 * labels the preview already resolved, and no call inside re-reads them.
 */
export function showDeployedComparison(preview: {
  local: string;
  remote: string;
  localLabel: string;
  remoteLabel: string;
  title: string;
}) {
  const id = nextTabId++;
  const tab: DeployedTab = {
    local: preview.local,
    remote: preview.remote,
    localLabel: preview.localLabel,
    remoteLabel: preview.remoteLabel,
  };
  tabs.update((list) => [
    ...list,
    {
      id,
      title: preview.title,
      rev: "",
      files: [],
      error: "",
      loading: false,
      clipboard: null,
      deployed: tab,
      revisions: null,
      pr: null,
    },
  ]);
  activateComparison(id);
  showCompareWindow();
  void loadDeployedDiff(tab);
}

/**
 * Opens a pull request's comparison as a tab, for the Pull Requests window's
 * Show Diff: `gh_pr_prepare_diff` already fetched what the repository lacked
 * and answered the two revisions and the changed files, so the tab carries
 * both and no call inside re-reads them. The title names the pull request,
 * as the reference's review diff names the PR it reviews.
 */
export function showPrRevisionsComparison(
  base: string,
  baseLabel: string,
  head: string,
  headLabel: string,
  number: number,
  files: readonly ChangedFile[],
) {
  const existing = tabs().find((t) => t.pr?.number === number);
  if (existing) {
    activateComparison(existing.id);
    return;
  }
  const id = nextTabId++;
  const pr: PrTab = { fromRev: base, fromLabel: baseLabel, toRev: head, toLabel: headLabel, number, files };
  tabs.update((list) => [
    ...list,
    {
      id,
      title: `Pull Request #${number}`,
      rev: "",
      files,
      error: "",
      loading: false,
      clipboard: null,
      deployed: null,
      revisions: null,
      pr,
    },
  ]);
  activateComparison(id);
  showCompareWindow();
}

/** Activates a tab, as the reference's `activate`: the selection belongs to the shown list. */
export function activateComparison(id: number) {
  if (activeId() === id) return;
  activeId.set(id);
  openPath.set(null);
  openAbs.set(null);
  diffRowsState.set([]);
  diffFailure.set("");
  const tab = tabs().find((t) => t.id === id);
  // A clipboard tab carries its texts already; only a revision tab loads a list.
  // A pull request tab carries its files from the same fetch that fetched the
  // revisions, so there is nothing left to load for it.
  if (tab?.clipboard && !tab.error) void loadClipboardDiff(tab.clipboard);
  else if (tab?.deployed && !tab.error) void loadDeployedDiff(tab.deployed);
  else if (tab?.pr) return;
  else if (tab?.revisions) {
    if (!tab.loading && !tab.files.length && !tab.error) void loadRevisionsComparison(id);
  } else if (tab && !tab.clipboard && !tab.deployed && !tab.loading && !tab.files.length && !tab.error)
    void loadComparison(id);
}

/** Closes a comparison tab, as the reference's `closeTab` picks the next active one. */
export function closeComparison(id: number) {
  const activeNow = activeId();
  tabs.update((list) => list.filter((t) => t.id !== id));
  activeId.set(
    nextActiveAfterClose(
      tabs().map((t) => t.id),
      activeNow,
      id,
    ),
  );
  openPath.set(null);
  openAbs.set(null);
  diffRowsState.set([]);
}

/** Loads the comparison's file list into its tab, for a refresh or a reopen. */
async function loadComparison(id: number) {
  const tab = tabs().find((t) => t.id === id);
  if (!tab) return;
  updateTab(id, { loading: true, error: "" });
  try {
    const files = await call(invoke<ChangedFile[]>("vcs_diff_with_worktree", { repo: null, rev: tab.rev }));
    updateTab(id, { files, loading: false });
  } catch (e) {
    updateTab(id, { files: [], error: e instanceof Error ? e.message : String(e), loading: false });
  }
}

/** Loads the two-revision comparison's file list, as the worktree one loads its own. */
async function loadRevisionsComparison(id: number) {
  const tab = tabs().find((t) => t.id === id);
  if (!tab?.revisions) return;
  updateTab(id, { loading: true, error: "" });
  try {
    const files = await call(
      invoke<ChangedFile[]>("vcs_diff_revisions", { repo: null, from: tab.revisions.fromRev, to: tab.revisions.toRev }),
    );
    updateTab(id, { files, loading: false });
  } catch (e) {
    updateTab(id, { files: [], error: e instanceof Error ? e.message : String(e), loading: false });
  }
}

/** Closes every comparison, as the reference's project switch resets the tool. */
export function resetComparisons() {
  tabs.set([]);
  activeId.set(null);
  openPath.set(null);
  openAbs.set(null);
  diffRowsState.set([]);
  diffFailure.set("");
}

function updateTab(id: number, over: Partial<ComparisonTab>) {
  tabs.update((list) => list.map((t) => (t.id === id ? { ...t, ...over } : t)));
}

/** The active comparison, or null with no tab open. */
function activeTab(): ComparisonTab | null {
  return tabs().find((t) => t.id === activeId()) ?? null;
}

/** The active tab's file list, sorted, as the panel's rows read it. */
const activeSorted = computed(() => {
  const tab = activeTab();
  return [...(tab?.files ?? [])].sort((a, b) => a.path.localeCompare(b.path));
});

/**
 * Two texts to diff for one file: the worktree comparison reads the revision's
 * side from `vcs_file_at` and the working tree's from the backend's own read; a
 * two-revision comparison reads each side at its own revision. The hunks
 * `vcs_diff_hunks` computes between them, and the backend does the diffing, so
 * the view only lays the answer out.
 */
async function openDiff(file: ChangedFile) {
  openPath.set(file.path);
  openAbs.set(null);
  diffLoading.set(true);
  diffFailure.set("");
  diffRowsState.set([]);
  try {
    // The index answers the absolute path the document API accepts, which the
    // changed-file list does not carry: it is relative to the git repository,
    // and the project root is not the repository root when one sits inside the
    // other. `find_files` is the same call Go to File relies on.
    const abs = await absPath(file.path);
    const revs = activeTab()?.revisions ?? activeTab()?.pr ?? null;
    const oldRev = revs?.fromRev ?? null;
    const oldText = (await call(invoke<string | null>("vcs_file_at", { path: abs, rev: oldRev }))) ?? "";
    const current = revs
      ? ((await call(invoke<string | null>("vcs_file_at", { path: abs, rev: revs.toRev }))) ?? "")
      : await workingText(abs, file.path);
    const hunks = await call(invoke<DiffHunk[]>("vcs_diff_hunks", { oldText, newText: current }));
    const currentLines = current.split("\n");
    diffRowsState.set(diffRows(hunks, currentLines, oldText.split("\n")));
  } catch (e) {
    // A deleted or binary file has no text to show; the pane says which.
    diffFailure.set(e instanceof Error ? e.message : String(e));
  } finally {
    diffLoading.set(false);
  }
}

/**
 * The working-tree text of a file: the open buffer when it is open, so an
 * unsaved edit shows, else what the file reader returns for its absolute path.
 */
async function workingText(abs: string, listed: string): Promise<string> {
  const doc = openDocument();
  if (doc && (doc.path === abs || doc.path === listed)) return doc.text;
  try {
    return await call(invoke<string>("fs_read_text", { path: abs }));
  } catch {
    // A file the index has not seen yet (a fresh edit elsewhere) still reads by
    // the path the list printed, which the project resolves itself.
    const opened = await call(invoke<{ text: string }>("doc_open", { path: listed }));
    return opened.text;
  }
}

function closeDiff() {
  openPath.set(null);
  openAbs.set(null);
  diffRowsState.set([]);
  diffFailure.set("");
}

const DIFF_INK: Record<DiffRow["kind"], string> = {
  same: "text-fg-secondary",
  added: "text-success",
  deleted: "text-destructive",
  modified: "text-warning",
};

/** One row of the side-by-side diff: the revision's line on the left, the working tree's on the right. */
function DiffRowView(props: { row: DiffRow }) {
  const ink = () => DIFF_INK[props.row.kind];
  // The theme's own diff backgrounds: the reference paints these rows with
  // --diff-inserted / --diff-deleted / --diff-modified, not a leftover success
  // or warning tint.
  const bg = () =>
    props.row.kind === "added"
      ? "bg-diff-inserted"
      : props.row.kind === "deleted"
        ? "bg-diff-deleted"
        : props.row.kind === "modified"
          ? "bg-diff-modified"
          : "";
  return (
    <View class={`flex-row ${bg()}`} style={{ minHeight: metrics.row }}>
      <Text class="text-[10px] text-fg-secondary text-right px-1" style={{ width: 34 }}>
        {props.row.left === null ? "" : String(props.row.left + 1)}
      </Text>
      <Text class={`text-[11px] ${ink()} px-1 truncate`} style={{ width: "44%" }}>
        {props.row.leftText}
      </Text>
      <Text class="text-[10px] text-fg-secondary text-right px-1" style={{ width: 34 }}>
        {props.row.right === null ? "" : String(props.row.right + 1)}
      </Text>
      <Text class={`flex-1 text-[11px] ${ink()} px-1 truncate`}>{props.row.rightText}</Text>
    </View>
  );
}

function DiffPane() {
  const counts = computed(() => diffCounts(diffRowsState()));
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Button
          accessibilityLabel="Back to the file list"
          onPress={closeDiff}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">‹ Files</Text>
        </Button>
        <Text class="flex-1 text-[12px] text-fg truncate">{openPath() ?? ""}</Text>
        <Text class="text-[11px] text-success">{`+${counts().added}`}</Text>
        <Text class="text-[11px] text-destructive">{`-${counts().removed}`}</Text>
      </View>
      <If when={!!diffFailure()}>
        <View class="px-2 py-1">
          <Text class="text-[11px] text-destructive">{diffFailure()}</Text>
        </View>
      </If>
      <If when={diffLoading()}>
        <View class="px-2 py-1">
          <Text class="text-[11px] text-fg-secondary">Diffing…</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={diffRowsState()}
        keyExtractor={(row) => `${row.left ?? "x"}:${row.right ?? "x"}:${row.kind}`}
        empty={
          <View class="px-2 py-1">
            <Text class="text-[11px] text-fg-secondary">No text to compare</Text>
          </View>
        }
        accessibilityLabel="Side by side diff"
      >
        {(row) => <DiffRowView row={row()} />}
      </List>
    </View>
  );
}

async function loadRecent() {
  try {
    recent.set(
      await call(
        invoke<Commit[]>("vcs_log", {
          repo: null,
          query: { branch: null, path: null, author: null, text: null, skip: 0, limit: 20 },
        }),
      ),
    );
    const first = recent()[0];
    if (first && !revision()) revision.set(first.id);
  } catch {
    // A project without git simply has nothing to compare against; the panel
    // says so through the empty state rather than an error banner.
  }
}

async function compare() {
  const rev = revision().trim();
  if (!rev) return;
  // The reference reuses a comparison of the same revision, keyed by its input.
  const existing = tabs().find((t) => t.rev === rev);
  if (existing) {
    activateComparison(existing.id);
    void loadComparison(existing.id);
    return;
  }
  showWorktreeComparison(rev, rev);
  revision.set("");
}

/** Compares the typed revision pair, as the reference's Compare Versions fields do. */
function compareTwoRevisions() {
  const from = fromRevision().trim();
  const to = toRevision().trim();
  if (!from || !to) return;
  // The same pair opens one tab, as the worktree kind reuses its revision.
  const existing = tabs().find((t) => t.revisions?.fromRev === from && t.revisions?.toRev === to);
  if (existing) {
    activateComparison(existing.id);
    void loadRevisionsComparison(existing.id);
    return;
  }
  showRevisionsComparison(from, from, to, to);
}

function RowView(props: { file: ChangedFile }) {
  const name = () => props.file.path.split("/").pop() ?? props.file.path;
  const dir = () => props.file.path.slice(0, Math.max(0, props.file.path.length - name().length - 1));
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row }}
      onPress={() => void openDiff(props.file)}
    >
      <Text class="text-[11px] font-medium text-fg-secondary" style={{ width: 12 }}>
        {KIND_BADGE[props.file.kind]}
      </Text>
      <Text class="text-[12px] text-fg" style={{ width: 160 }}>
        {name()}
      </Text>
      <Text class="flex-1 text-[11px] text-fg-secondary truncate">{dir()}</Text>
      <If when={!!props.file.oldPath}>
        <Text class="text-[10px] text-fg-secondary truncate" style={{ width: 150 }}>
          {`from ${props.file.oldPath ?? ""}`}
        </Text>
      </If>
    </View>
  );
}

function EmptyCompare() {
  const tab = () => activeTab();
  const text = () => {
    if (!tab()) return "Enter a revision to compare with the working tree";
    if (tab()!.loading) return "Comparing…";
    if (tab()!.error) return tab()!.error;
    return tab()!.revisions || tab()!.pr
      ? "No differences between the two revisions"
      : "No differences against the working tree";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

/** The clipboard comparison's diff rows: `vcs_diff_hunks` between the two
 * texts the tab carries, laid out with the same `diffRows` the revision pane uses. */
async function loadClipboardDiff(tab: ClipboardTab) {
  diffLoading.set(true);
  diffFailure.set("");
  diffRowsState.set([]);
  try {
    const newText = tab.selection ?? tab.fileText;
    const hunks = await call(invoke<DiffHunk[]>("vcs_diff_hunks", { oldText: tab.clipboard, newText }));
    diffRowsState.set(diffRows(hunks, newText.split("\n"), tab.clipboard.split("\n")));
  } catch (e) {
    diffFailure.set(e instanceof Error ? e.message : String(e));
  } finally {
    diffLoading.set(false);
  }
}

/** The deployed comparison's diff rows: the same `vcs_diff_hunks` over the
 * two texts the tab carries, the local side left, the remote copy right, as the
 * reference's preview sides stand. */
async function loadDeployedDiff(tab: DeployedTab) {
  diffLoading.set(true);
  diffFailure.set("");
  diffRowsState.set([]);
  try {
    const hunks = await call(invoke<DiffHunk[]>("vcs_diff_hunks", { oldText: tab.local, newText: tab.remote }));
    diffRowsState.set(diffRows(hunks, tab.remote.split("\n"), tab.local.split("\n")));
  } catch (e) {
    diffFailure.set(e instanceof Error ? e.message : String(e));
  } finally {
    diffLoading.set(false);
  }
}

/** The clipboard comparison's pane: the reference's `Clipboard ↔ file` view, this
 * port's rows over the same `diffRows` the revision pane draws. */
function ClipboardPane() {
  const tab = () => activeTab()?.clipboard;
  const counts = computed(() => diffCounts(diffRowsState()));
  const rightLabel = () => (tab() ? clipboardRightLabel(tab()!.path, tab()!.selection) : "");
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] text-fg-secondary truncate" style={{ maxWidth: 180 }}>
          {CLIPBOARD_LABEL}
        </Text>
        <Text class="flex-1 text-[12px] text-fg truncate text-right">{rightLabel()}</Text>
        <Text class="text-[11px] text-success">{`+${counts().added}`}</Text>
        <Text class="text-[11px] text-destructive">{`-${counts().removed}`}</Text>
      </View>
      <If when={!!activeTab()?.error}>
        <View class="px-2 py-1">
          <Text class="text-[11px] text-destructive">{activeTab()?.error ?? ""}</Text>
        </View>
      </If>
      <If when={diffLoading()}>
        <View class="px-2 py-1">
          <Text class="text-[11px] text-fg-secondary">Diffing…</Text>
        </View>
      </If>
      <If when={!!diffFailure()}>
        <View class="px-2 py-1">
          <Text class="text-[11px] text-destructive">{diffFailure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={diffRowsState()}
        keyExtractor={(row) => `${row.left ?? "x"}:${row.right ?? "x"}:${row.kind}`}
        empty={
          <View class="px-2 py-1">
            <Text class="text-[11px] text-fg-secondary">No text to compare</Text>
          </View>
        }
        accessibilityLabel="Clipboard comparison"
      >
        {(row) => <DiffRowView row={row()} />}
      </List>
    </View>
  );
}

/** The deployed comparison's pane: the reference's `Local ↔ server` preview,
 * the tab's own side labels, the same rows the clipboard pane draws. */
function DeployedPane() {
  const tab = () => activeTab()?.deployed;
  const counts = computed(() => diffCounts(diffRowsState()));
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] text-fg-secondary truncate" style={{ maxWidth: 180 }}>
          {tab()?.localLabel ?? ""}
        </Text>
        <Text class="flex-1 text-[12px] text-fg truncate text-right">{tab()?.remoteLabel ?? ""}</Text>
        <Text class="text-[11px] text-success">{`+${counts().added}`}</Text>
        <Text class="text-[11px] text-destructive">{`-${counts().removed}`}</Text>
      </View>
      <If when={!!activeTab()?.error}>
        <View class="px-2 py-1">
          <Text class="text-[11px] text-destructive">{activeTab()?.error ?? ""}</Text>
        </View>
      </If>
      <If when={diffLoading()}>
        <View class="px-2 py-1">
          <Text class="text-[11px] text-fg-secondary">Diffing…</Text>
        </View>
      </If>
      <If when={!!diffFailure()}>
        <View class="px-2 py-1">
          <Text class="text-[11px] text-destructive">{diffFailure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={diffRowsState()}
        keyExtractor={(row) => `${row.left ?? "x"}:${row.right ?? "x"}:${row.kind}`}
        empty={
          <View class="px-2 py-1">
            <Text class="text-[11px] text-fg-secondary">No text to compare</Text>
          </View>
        }
        accessibilityLabel="Deployed comparison"
      >
        {(row) => <DiffRowView row={row()} />}
      </List>
    </View>
  );
}

function ComparePanel() {
  effect(() => {
    void loadRecent();
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Input
          value={revision()}
          placeholder="Revision (commit, branch, HEAD~1)"
          onChange={(e) => revision.set(e.value)}
          onSubmit={() => void compare()}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        />
        <Button
          accessibilityLabel="Compare with the working tree"
          onPress={() => void compare()}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg">Compare</Text>
        </Button>
      </View>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Input
          value={fromRevision()}
          placeholder="From revision"
          accessibilityLabel="From revision"
          onChange={(e) => fromRevision.set(e.value)}
          onSubmit={() => void compareTwoRevisions()}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        />
        <Input
          value={toRevision()}
          placeholder="To revision"
          accessibilityLabel="To revision"
          onChange={(e) => toRevision.set(e.value)}
          onSubmit={() => void compareTwoRevisions()}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        />
        <Button
          accessibilityLabel="Compare two revisions"
          disabled={!fromRevision().trim() || !toRevision().trim()}
          onPress={() => void compareTwoRevisions()}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg">Compare</Text>
        </Button>
      </View>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Each of={recent().slice(0, 2)} key={(commit) => `with-parent-${commit.id}`}>
          {(commit) =>
            commit().parents?.length ? (
              <Button
                accessibilityLabel={`Compare ${commit().shortId} with its parent`}
                onPress={() => showParentComparison(commit())}
                class="px-2 rounded-md hover:bg-bg-hover"
              >
                <Text class="text-[11px] text-fg-secondary">{`${commit().shortId}↵`}</Text>
              </Button>
            ) : (
              <></>
            )
          }
        </Each>
        <View class="flex-1" />
      </View>
      <If when={!!activeTab()}>
        <If when={!activeTab()?.clipboard}>
          <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
            <Each of={recent().slice(0, 4)} key={(commit) => commit.id}>
              {(commit) => (
                <Button
                  accessibilityLabel={`Compare with ${commit().shortId}`}
                  onPress={() => {
                    revision.set(commit().id);
                    void compare();
                  }}
                  class="px-2 rounded-md hover:bg-bg-hover"
                >
                  <Text class="text-[11px] text-fg-secondary">{commit().shortId}</Text>
                </Button>
              )}
            </Each>
            <View class="flex-1" />
            <Text class="text-[11px] text-fg-secondary">{`${activeTab()?.files.length ?? 0} files`}</Text>
          </View>
        </If>
        <If when={!!activeTab()?.clipboard}>
          <ClipboardPane />
        </If>
        <If when={!!activeTab()?.deployed}>
          <DeployedPane />
        </If>
        <If when={!activeTab()?.clipboard && !activeTab()?.deployed}>
          <If
            when={!!openPath()}
            else={
              <List
                class="flex-1"
                each={activeSorted()}
                keyExtractor={(file) => `${file.kind}:${file.path}`}
                empty={<EmptyCompare />}
                accessibilityLabel="Compared files"
              >
                {(file) => <RowView file={file()} />}
              </List>
            }
          >
            <DiffPane />
          </If>
        </If>
      </If>
      <If when={!activeTab()}>
        <View class="flex-1 items-center justify-center px-4">
          <Text class="text-[12px] text-fg-secondary text-center">No comparisons</Text>
        </View>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "compare",
  render: () => <ComparePanel />,
  header: () => (
    <View class="flex-row items-center gap-1">
      <CompareHeaderTabs />
      <Button
        accessibilityLabel="Refresh comparison"
        disabled={!activeTab() || !!activeTab()!.loading}
        onPress={() => {
          const tab = activeTab();
          if (tab?.clipboard) void loadClipboardDiff(tab.clipboard);
          else if (tab?.deployed) void loadDeployedDiff(tab.deployed);
          else if (tab?.revisions) void loadRevisionsComparison(tab.id);
          else if (tab?.pr) return;
          else if (tab) void loadComparison(tab.id);
        }}
        class="h-6 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Refresh</Text>
      </Button>
    </View>
  ),
};

/**
 * The header's closable comparison tabs, the reference's `CompareTabs`: the
 * active tab's title on each, a press activates it, the close button closes
 * it. The reference's context menu (Close Other Tabs, Close All Tabs) needs a
 * menu surface over the header row this shell has not opened there yet.
 */
function CompareHeaderTabs() {
  // The Workbench's header row already scrolls what the panel contributes, so
  // the strip itself lays the tabs out and clips nothing.
  return (
    <Tabs orientation="horizontal" accessibilityLabel="Comparisons" class="flex-row items-center">
      <Each of={tabs()} key={(t) => t.id}>
        {(entry) => <HeaderTab tab={entry()} />}
      </Each>
    </Tabs>
  );
}

function HeaderTab(props: { tab: ComparisonTab }) {
  const tab = () => props.tab;
  const focused = () => activeId() === tab().id;
  return (
    <View class="flex-row items-center gap-1 shrink-0">
      <Tab
        selected={focused()}
        accessibilityLabel={tab().title}
        onPress={() => activateComparison(tab().id)}
        class="h-6 rounded-md px-2 hover:bg-bg-hover selected:bg-bg-selected"
      >
        <Text class="text-[11px] text-fg-secondary truncate" style={{ maxWidth: 160 }}>
          {tab().title}
        </Text>
      </Tab>
      <View
        role="button"
        accessibilityLabel={`Close ${tab().title}`}
        class="items-center justify-center rounded-sm hover:bg-bg-hover"
        style={{ width: 16, height: 16 }}
        onPress={() => closeComparison(tab().id)}
      >
        <Image src={iconFor("close")} style={{ width: 11, height: 11, tintColor: token("fg-icon") }} />
      </View>
    </View>
  );
}

/**
 * The absolute path of a file the changed-file list named relative to the git
 * repository. The index is the authority: it answers the paths the document API
 * accepts, and its `relPath` is the one in the list.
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
