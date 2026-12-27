/**
 * The Compare tool window: a revision against the working tree.
 *
 * `vcs_diff_with_worktree(repo, rev)` returns the files that differ between a
 * revision and what is on disk right now, which is what the reference's Compare
 * window shows when it is opened from the log (`src/features/vcs/compareTool.tsx`
 * → `showWorktreeComparison`). The revision to compare comes from the Git
 * window's log; this panel keeps its own selector so it works on its own too.
 *
 * Ported: choosing a revision, the list of changed files with their change kind,
 * the counts, and opening a file. Not ported yet: the side-by-side text diff and
 * the swapped/two-revision comparison, both of which need the diff surface this
 * port has not built.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { openDocument } from "../editor/EditorArea";
import { diffCounts, diffRows, type DiffHunk, type DiffRow } from "./diffView";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type ChangeKind = "added" | "modified" | "deleted" | "renamed" | "untracked" | "ignored" | "conflicted";

type ChangedFile = {
  path: string;
  kind: ChangeKind;
  oldPath: string | null;
};

type Commit = { id: string; shortId: string; author: string; summary: string };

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
const changed = signal<readonly ChangedFile[]>([]);
const loading = signal(false);
const failure = signal("");

/** The latest commits, offered as the comparison base. */
const recent = signal<readonly Commit[]>([]);

const sorted = computed(() => [...changed()].sort((a, b) => a.path.localeCompare(b.path)));

/** The file the diff pane shows, or null while the list is the whole panel. */
const openPath = signal<string | null>(null);
/** The file the pane diffs, absolute: `vcs_diff_text` resolves it against the repository. */
const openAbs = signal<string | null>(null);
const diffRowsState = signal<readonly DiffRow[]>([]);
const diffFailure = signal("");
const diffLoading = signal(false);

/**
 * Two texts to diff for one file: the revision's side from `vcs_diff_text` at
 * that revision, the working tree's from the backend's own read, and the hunks
 * `vcs_diff_hunks` computes between them. The backend does the diffing, so the
 * view only lays the answer out.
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
    const oldText = (await call(invoke<string | null>("vcs_file_at", { path: abs, rev: null }))) ?? "";
    const current = await workingText(abs, file.path);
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
  loading.set(true);
  failure.set("");
  try {
    changed.set(await call(invoke<ChangedFile[]>("vcs_diff_with_worktree", { repo: null, rev })));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    changed.set([]);
  } finally {
    loading.set(false);
  }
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
  const text = () => {
    if (loading()) return "Comparing…";
    if (!revision()) return "Enter a revision to compare with the working tree";
    return "No differences against the working tree";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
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
        <Text class="text-[11px] text-fg-secondary">{`${changed().length} files`}</Text>
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <If
        when={!!openPath()}
        else={
          <List
            class="flex-1"
            each={sorted()}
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
    </View>
  );
}

export const panel: Panel = {
  id: "compare",
  render: () => <ComparePanel />,
  header: () => (
    <Button
      accessibilityLabel="Refresh comparison"
      disabled={!revision().trim() || loading()}
      onPress={() => void compare()}
      class="h-6 rounded-md px-2 hover:bg-bg-hover"
    >
      <Text class="text-[11px] text-fg-secondary">Refresh</Text>
    </Button>
  ),
};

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
