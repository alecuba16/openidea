/**
 * The Commit tool window: the Commit tab plus the stash tabs the reference
 * keeps in its header (`CommitTabs` over `gitTabs.ts`'s `stashTabs`), switching
 * the body between them. Commit holds staged and unstaged changes, the commit
 * message and the diff of the selected file; Stash lists `vcs_stashes` with
 * Apply/Pop/Drop; Shelf lists `vcs_shelves` with Unshelve.
 *
 * Ported from the desktop app's Commit window (`src/features/vcs/CommitView.tsx`
 * with the staging area on): changed files with a stage/unstage control per
 * row, the message editor, the Commit button, an Amend toggle, and the
 * unified diff of the selected file with a Stage control per hunk
 * (`vcs_diff_hunks` over the index's and the working tree's texts, staged
 * through `vcs_stage_hunks`) and an Unstage control per staged hunk
 * (`vcs_staged_text` spliced through `commitHunks.ts`, saved through
 * `vcs_save_staged_text`), as the reference's diff editor stages and
 * unstages one chunk at a time. The backend's `vcsChanged` event refreshes
 * the status; no polling.
 *
 * The stash tabs' bodies are the reference's `StashesPanel` and `ShelfPanel`:
 * each entry expands to its files (the shelf over `vcs_shelves`' own
 * `files`, the stash over `vcs_commit_files` on the stash commit, its untracked
 * snapshot the same way), and selecting a file draws its diff in the panel's
 * own unified hunk rows: the shelved file over `vcs_shelf_diff`'s before and
 * after texts through `vcs_diff_hunks`, the stash file over `vcs_file_at` at
 * the stash commit and its base, as the reference's `shelfDiffs` and
 * `stashDiffData` build theirs. The shelf's patch dialog (Create Patch, import)
 * and the stash's unshelve-as changelist are not ported: they need the patch
 * editor and the changelist surfaces this shell has not built.
 *
 * The change rows carry the reference's Group By view options (its View
 * Options menu's Group By section, CommitView.tsx:1304): Group By Directory
 * (on by default, the reference's `groupByDir`) nests one row per directory
 * with single-directory chains compacted, off lists the files flat with
 * their directory as a detail; Group By Module (off by default) adds a row
 * per module above them, its modules the wire's `project_roots` detected
 * folders name plus the project root, as the reference's `useChangeModules`
 * resolves them. Both persist per project in this shell's `Storage`.
 *
 * Not ported: AI commit message generation (the reference runs it as an agent
 * task over the agent wire, `src/features/agents/commitMessage.ts`, which needs
 * the agent composer this panel has no surface for), hooks UI and author/date
 * override (`CommitOptions` on `vcs_commit`'s `options`, a dialog this panel
 * has not built), partial-line staging (`vcs_staging_line_hunks` needs the
 * editor's in-line markers), change lists (`vcs_changelists_load` and
 * `vcs_backend_changelists`, the per-file changelist grouping has no surface),
 * commit checks (`vcs_commit_crlf_paths` / `vcs_commit_large_files` /
 * `vcs_preview_partial_commit`, the pre-commit checklist has no dialog),
 * multi-root grouping (`vcs_stashes` takes a repo, this panel passes null),
 * and the diff editor surface (the diff is plain text). The reference's
 * "Combine stashes and shelves" workflow setting is editable in this shell's
 * schema-driven Settings dialog (`vcs.git.combineStashAndShelf`), but the two
 * tabs' bodies are separate panes there, so Shelf and Stash stay separate tabs.
 */
import { computed, effect, signal, Image, List, Storage, Text, View } from "nsh";
import { AlertDialog, Button, Checkbox, Input, Tab, Tabs, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, nextRequestId, onEvent } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { promptText } from "../editor/promptText";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { baseName } from "./commitTrees";
import { folderIcon, iconFor } from "../workbench/icons";
import { ToolWindowIconButton } from "./toolWindowChrome";
import { projectRoot } from "./projectRoot";
import { stashTabs, type CommitTab } from "./commitTabs";
import { unifiedLines, unstageEdit, type DiffHunk, type UnifiedLine } from "./commitHunks";
import {
  changeRows,
  fileDetail,
  shelfNodes,
  stashNodes,
  type ChangeModule,
  type ChangeRow,
  type StashNode,
} from "./commitTrees";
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

type Row = ChangeRow;

const files = signal<FileStatus[]>([]);
const selected = signal<string | null>(null);
/** The selected file's staged side: its unified lines and the hunks they came from. */
const stagedLines = signal<readonly UnifiedLine[]>([]);
const stagedHunks = signal<readonly DiffHunk[]>([]);
/** The selected file's unstaged side, laid the same way. */
const unstagedLines = signal<readonly UnifiedLine[]>([]);
const diffBusy = signal(false);
const message = signal("");
const amend = signal(false);
const error = signal("");
const busy = signal(false);

/** The selected content tab, as the reference's `useCommit` store keeps it. */
const tab = signal<CommitTab>("changes");

export function setCommitTab(next: CommitTab) {
  tab.set(next);
}

/** The selected content tab, for the header and the tests to read. */
export function currentCommitTab(): CommitTab {
  return tab();
}

/** The git stashes, the Stash tab's list (`vcs_stashes`). */
const stashes = signal<readonly Stash[]>([]);
/** The shelved change lists, the Shelf tab's list (`vcs_shelves`). */
const shelves = signal<readonly ShelfEntry[]>([]);
/** Each stash's tracked files, `vcs_commit_files` on the stash commit. */
const stashFiles = signal<readonly (readonly ChangedFile[])[]>([]);
/** Each stash's untracked files, the same command on its untracked parent. */
const stashUntracked = signal<readonly (readonly ChangedFile[])[]>([]);
/** The Shelf tab's selected shelf id and file path, as the reference's `selectedShelf` keys it. */
const shelfSelection = signal<string | null>(null);
/** The Stash tab's selected stash id and file path. */
const stashSelection = signal<string | null>(null);
/** The selected stash/shelf file's unified lines, laid like the Commit tab's diff. */
const stashDiffLines = signal<readonly UnifiedLine[]>([]);
const stashDiffBusy = signal(false);
const stashDiffError = signal("");

async function refreshStashes() {
  try {
    const list = await call(invoke<Stash[]>("vcs_stashes", { repo: null }));
    stashes.set(list);
    const lists = await Promise.all(
      list.map((stash) => call(invoke<ChangedFile[]>("vcs_commit_files", { repo: null, commit: stash.id }))),
    );
    const untrackedLists = await Promise.all(
      list.map((stash) =>
        stash.untracked
          ? call(invoke<ChangedFile[]>("vcs_commit_files", { repo: null, commit: stash.untracked }))
          : Promise.resolve([] as ChangedFile[]),
      ),
    );
    stashFiles.set(lists);
    stashUntracked.set(untrackedLists);
  } catch {
    // A project without git has no stashes; the tab's own refresh reports errors.
  }
}

async function refreshShelves() {
  try {
    shelves.set(await call(invoke<ShelfEntry[]>("vcs_shelves", {})));
  } catch {
    // Same as the stashes: an unavailable backend leaves the list empty.
  }
}

/** A changed file of a shelf or a stash, `ChangedFile` on the wire. */
type ChangedFile = { path: string; kind: string; oldPath: string | null; link: unknown };

/** One file of `vcs_shelf_diff`'s answer: its sides' texts and the patch they came from. */
type ShelfDiffFile = { path: string; patch: string; before: string | null; after: string | null };

/**
 * Draws a shelved or stashed file's diff, the reference's `shelfDiffs` and
 * `stashDiffData` reduced to the unified rows: the hunks `vcs_diff_hunks` finds
 * between the two texts, laid with `unifiedLines` the way the Commit tab's
 * own diff is. Stale answers for an earlier selection are dropped by key.
 */
async function loadListDiff(key: string, path: string | null, load: () => Promise<{ before: string; after: string }>) {
  if (!path) {
    stashDiffLines.set([]);
    return;
  }
  stashDiffBusy.set(true);
  stashDiffError.set("");
  try {
    const { before, after } = await load();
    if (shelfSelection() !== key && stashSelection() !== key) return;
    const hunks = await call(invoke<DiffHunk[]>("vcs_diff_hunks", { oldText: before, newText: after }));
    if (shelfSelection() !== key && stashSelection() !== key) return;
    stashDiffLines.set(unifiedLines(hunks, after.split("\n"), before.split("\n")));
  } catch (e) {
    if (shelfSelection() === key || stashSelection() === key)
      stashDiffError.set(e instanceof Error ? e.message : String(e));
  } finally {
    stashDiffBusy.set(false);
  }
}

/** A shelved file's diff, `vcs_shelf_diff` on the shelf's id, the file's own section. */
function loadShelfFileDiff(shelfId: string, path: string) {
  return loadListDiff(`${shelfId}\u0000${path}`, path, async () => {
    const files = await call(invoke<ShelfDiffFile[]>("vcs_shelf_diff", { id: shelfId }));
    const file = files.find((f) => f.path === path);
    if (!file || file.before === null || file.after === null) throw new Error("No diff available for this file");
    return { before: file.before, after: file.after };
  });
}

/** The separator that joins a stash/shelf id and its file path in one selection key. */
const KEY_SEP = "\u0000";

/**
 * A stash file's diff, the reference's default "local" target: the stash's
 * saved text against the base the stash was made on (`vcs_file_at` at the
 * stash commit and its first parent), the way `stashFileDiff` pairs them.
 * The untracked group's files have no base: their saved text reads as added.
 */
function loadStashFileDiff(stash: Stash, path: string, untracked: boolean) {
  return loadListDiff(`${stash.id}${KEY_SEP}${path}`, path, async () => {
    const root = projectRoot() ?? "";
    const rel = untracked ? path.slice(path.indexOf(KEY_SEP) + KEY_SEP.length) : path;
    const abs = `${root}/${rel}`;
    let before = "";
    if (!untracked && stash.base) {
      before = (await call(invoke<string | null>("vcs_file_at", { path: abs, rev: stash.base }))) ?? "";
    }
    const after = (await call(invoke<string | null>("vcs_file_at", { path: abs, rev: stash.id }))) ?? "";
    return { before, after };
  });
}

async function refresh() {
  try {
    files.set(await call(invoke<FileStatus[]>("vcs_status")));
    if (selected() && !files().some((f) => f.path === selected())) selected.set(null);
    // The first change is already selected when the panel opens, as the
    // reference's commit view opens its diff on arrival.
    if (!selected()) {
      const first = files().find((f) => !f.dir && (f.staged || f.unstaged));
      if (first) selected.set(first.path);
    }
    await loadDiff();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** The staged text the backend reports, `vcs_staged_text`'s answer. */
type StagedText = { text: string; version: string };

async function loadDiff() {
  const path = selected();
  stagedLines.set([]);
  stagedHunks.set([]);
  unstagedLines.set([]);
  if (!path) return;
  const file = files().find((f) => f.path === path && !f.dir);
  if (!file) return;
  diffBusy.set(true);
  try {
    if (file.staged) await loadStagedSide(path);
    if (file.unstaged) await loadUnstagedSide(path);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  } finally {
    diffBusy.set(false);
  }
}

/** The staged side: the hunks between `HEAD`'s text and the staged text. */
async function loadStagedSide(path: string) {
  let head = "";
  try {
    head = (await call(invoke<string | null>("vcs_file_at", { path, rev: "HEAD" }))) ?? "";
  } catch {
    // Before the first commit there is no HEAD: everything staged reads as new.
  }
  const staged = await call(invoke<StagedText | null>("vcs_staged_text", { path }));
  if (!staged) return;
  const hunks = await call(invoke<DiffHunk[]>("vcs_diff_hunks", { oldText: head, newText: staged.text }));
  stagedHunks.set(hunks);
  stagedLines.set(unifiedLines(hunks, staged.text.split("\n"), head.split("\n")));
}

/** The unstaged side: the hunks between the index's text and the working tree's. */
async function loadUnstagedSide(path: string) {
  let index = "";
  try {
    index = (await call(invoke<string | null>("vcs_file_at", { path, rev: ":0" }))) ?? "";
  } catch {
    // An untracked file has no index entry: the whole working file reads as new.
  }
  const work = await call(invoke<string>("fs_read_text", { path }));
  const hunks = await call(invoke<DiffHunk[]>("vcs_diff_hunks", { oldText: index, newText: work }));
  unstagedLines.set(unifiedLines(hunks, work.split("\n"), index.split("\n")));
}

async function stage(path: string) {
  try {
    await call(invoke("vcs_stage", { paths: [path] }));
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

async function unstage(path: string) {
  try {
    await call(invoke("vcs_unstage", { paths: [path] }));
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Stages one hunk of the selected file, as the reference's diff `stageChunk` does. */
async function stageHunk(path: string, hunk: number) {
  try {
    await call(invoke("vcs_stage_hunks", { path, hunks: [hunk] }));
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

/** Unstages one hunk: puts its old text back into the staged text and saves it. */
async function unstageHunk(path: string, hunk: number) {
  try {
    const staged = await call(invoke<StagedText | null>("vcs_staged_text", { path }));
    const entry = staged ? stagedHunks()[hunk] : null;
    if (!staged || !entry) return;
    const edit = unstageEdit(staged.text, entry);
    const text = staged.text.slice(0, edit.from) + edit.insert + staged.text.slice(edit.to);
    await call(invoke("vcs_save_staged_text", { path, version: staged.version, text }));
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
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
        options: { amend: amend(), signOff: false, author: null, runHooks: true },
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

/**
 * Group By Directory, the reference's `groupByDir` (commitStore.ts:127): on
 * by default, kept per project in this shell's `Storage` as the reference
 * keeps it in its own `localStorage`.
 */
const groupByDir = signal(true);
const groupByDirKey = () => `openidea.vcs.groupByDir:${projectRoot() ?? ""}`;

/** Group By Module, the reference's `groupByModule` (off by default). */
const groupByModule = signal(false);
const groupByModuleKey = () => `openidea.vcs.groupByModule:${projectRoot() ?? ""}`;

let viewOptionsLoaded = false;
async function loadViewOptions() {
  if (viewOptionsLoaded) return;
  viewOptionsLoaded = true;
  try {
    const dir = await Storage.getItem(groupByDirKey());
    if (dir !== null) groupByDir.set(dir !== "false");
    const mod = await Storage.getItem(groupByModuleKey());
    if (mod !== null) groupByModule.set(mod === "true");
  } catch {
    // The defaults hold for the session when storage refuses.
  }
}

async function setGroupByDir(value: boolean) {
  groupByDir.set(value);
  try {
    await Storage.setItem(groupByDirKey(), String(value));
  } catch {
    // The signal keeps the change for this session.
  }
}

async function setGroupByModule(value: boolean) {
  groupByModule.set(value);
  try {
    await Storage.setItem(groupByModuleKey(), String(value));
  } catch {
    // Same as above.
  }
}

/**
 * The project's modules, the reference's `useChangeModules` reduced to the
 * roots the wire reports: one per auto-detected root folder's module (its
 * `detectedFrom` directory), plus the project root itself, as the reference
 * adds it with the project's name. The root module holds every file, so the
 * reference's tree nests the directory rows under it, exactly as its own
 * root module does.
 */
const modules = signal<readonly ChangeModule[]>([]);

async function loadModules() {
  const root = projectRoot();
  if (!root) return;
  try {
    const roots = await call(invoke<{ detected: { path: string; detectedFrom: string | null }[] }>("project_roots"));
    const byPath = new Map<string, ChangeModule>();
    const add = (path: string, name?: string) => {
      if (!path || byPath.has(path)) return;
      byPath.set(path, { path, name: name ?? baseName(path) });
    };
    add(root);
    for (const folder of roots.detected) {
      if (!folder.detectedFrom) continue;
      const cut = folder.detectedFrom.lastIndexOf("/");
      const dir = cut < 0 ? "" : folder.detectedFrom.slice(0, cut);
      add(dir ? `${root}/${dir}` : root);
    }
    modules.set([...byPath.values()].sort((a, b) => a.path.localeCompare(b.path)));
  } catch {
    // Without roots the tree groups by directory alone.
  }
}

const rows = computed<Row[]>(() => changeRows(files(), groupByDir(), modules(), groupByModule()));

/** One changes row, drawn in place in the List's children: a cell reused for
 * another item must read the item it now holds, which a separate component's
 * one-shot props cannot do, so the branches live in the render function
 * itself, re-run per item as the List recycles cells. */
function renderRow(row: Row) {
  if (row.type === "group") {
    // A changelist title is a regular tree row: 13px, --fg-strong, semibold
    // only for the staging groups (CommitView.module.css:104-114; the row
    // itself inherits Tree's --fs-ui, Tree.module.css:303).
    return (
      <View class="flex-row items-center px-2" style={{ height: metrics.row }}>
        <Text class="text-[13px] font-semibold text-fg">{row.label}</Text>
      </View>
    );
  }
  if (row.type === "dir") {
    // Directory rows carry the reference's folder presentation: the base
    // name, the directory detail beside it (CommitView.tsx:1672).
    return (
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row, paddingLeft: 20 }}>
        <Image src={folderIcon()} style={{ width: 13, height: 13 }} />
        <Text class="text-[13px] text-fg">{row.label}</Text>
      </View>
    );
  }
  if (row.type === "module") {
    return (
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row, paddingLeft: 20 }}>
        <Image src={folderIcon()} style={{ width: 13, height: 13 }} />
        <Text class="text-[13px] font-semibold text-fg">{row.label}</Text>
      </View>
    );
  }
  const checked = row.side === "staged";
  const active = selected() === row.path;
  const label = row.renamedFrom ? `${row.label} (from ${row.renamedFrom})` : row.label;
  return (
    <View
      role="button"
      accessibilityLabel={label}
      accessibilityState={{ selected: active }}
      onPress={() => {
        selected.set(row.path);
        void loadDiff();
      }}
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover active:bg-bg-selected"
      style={{ height: metrics.row, paddingLeft: 20 }}
    >
      <Checkbox
        checked={checked}
        accessibilityLabel={`Stage ${label}`}
        onChange={() => void (checked ? unstage(row.path) : stage(row.path))}
        indicatorClass="border border-border rounded-sm"
      />
      <Text class={`w-3 text-[13px] font-semibold ${KIND_CLASS[row.kind as ChangeKind]}`}>
        {KIND_BADGE[row.kind as ChangeKind]}
      </Text>
      <Text class={`flex-1 text-[13px] truncate ${active ? "text-fg-strong" : "text-fg"}`}>{label}</Text>
      <If when={!!row.detail}>
        <Text class="text-[13px] text-fg-subtle truncate">{row.detail}</Text>
      </If>
    </View>
  );
}

/** One drawn diff line: the line's text, with the hunk control on its first line. */
function DiffRow(props: { line: UnifiedLine; side: "staged" | "unstaged" }) {
  const line = () => props.line;
  const path = () => selected() ?? "";
  const bg = () => (line().kind === "add" ? "bg-diff-inserted" : line().kind === "del" ? "bg-diff-deleted" : "");
  const control = () => {
    const lineHunk = line().hunk;
    if (!line().first || lineHunk === null) return null;
    const hunk = lineHunk;
    if (props.side === "unstaged") {
      return (
        <Button
          testID={`stage-hunk-${hunk + 1}`}
          accessibilityLabel={`Stage Change ${hunk + 1}`}
          onPress={() => void stageHunk(path(), hunk)}
          class="h-5 rounded-sm px-1 hover:bg-bg-hover"
        >
          <Text class="text-[10px] text-fg-secondary">Stage</Text>
        </Button>
      );
    }
    return (
      <Button
        testID={`unstage-hunk-${hunk + 1}`}
        accessibilityLabel={`Unstage Change ${hunk + 1}`}
        onPress={() => void unstageHunk(path(), hunk)}
        class="h-5 rounded-sm px-1 hover:bg-bg-hover"
      >
        <Text class="text-[10px] text-fg-secondary">Unstage</Text>
      </Button>
    );
  };
  return (
    <View class={`flex-row ${bg()}`}>
      <View class="w-14 shrink-0 items-center justify-center">{control()}</View>
      {/* Diff code lines: the reference renders them in the editor's --fs-code 13px
           monospace (cm.ts:404; tokens.css:393). */}
      <Text class="flex-1 px-2 text-[13px] font-mono leading-5 text-fg">{line().text || " "}</Text>
    </View>
  );
}

/** One side's lines under its heading, the reference's diff editor's split. */
function DiffSide(props: { lines: () => readonly UnifiedLine[]; side: "staged" | "unstaged" }) {
  return (
    <If when={props.lines().length > 0}>
      <Text class="px-2 pt-1 text-[13px] font-semibold text-fg-secondary">
        {props.side === "staged" ? "Staged" : "Unstaged"}
      </Text>
      <Each of={props.lines()} key={(line: UnifiedLine, i: number) => `${props.side}:${i}:${line.kind}:${line.text}`}>
        {(line: () => UnifiedLine) => <DiffRow line={line()} side={props.side} />}
      </Each>
    </If>
  );
}

function DiffView() {
  return (
    <View class="flex-1 bg-card rounded-lg border border-border overflow-hidden">
      <View class="flex-row items-center gap-2 px-2 bg-background" style={{ height: metrics.toolwindowHeader }}>
        <Text class="text-[13px] text-fg-muted truncate">{selected() ?? "No file selected"}</Text>
      </View>
      <View class="flex-1 overflow-x-hidden">
        <DiffSide lines={() => stagedLines()} side="staged" />
        <DiffSide lines={() => unstagedLines()} side="unstaged" />
        <If when={diffBusy()}>
          <Text class="px-2 py-1 text-[12px] text-fg-subtle">Loading diff…</Text>
        </If>
        <If when={!selected() && !diffBusy()}>
          <Text class="px-2 py-1 text-[12px] text-fg-subtle">Select a changed file to see its diff</Text>
        </If>
      </View>
    </View>
  );
}

function CommitBox() {
  const canCommit = () => !busy() && !!message().trim() && !!files().some((f) => f.staged);
  const disabledReason = () => {
    if (busy()) return "Committing…";
    if (!message().trim()) return "Type a commit message first";
    if (!files().some((f) => f.staged)) return "Nothing staged";
    return null;
  };
  return (
    <View class="gap-2 border-t border-border pt-2">
      <Input
        value={message()}
        multiline
        placeholder="Commit message"
        accessibilityLabel="Commit message"
        onChange={(e) => message.set(e.value)}
        class="bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
        style={{ height: 64 }}
      />
      <View class="flex-row items-center gap-3">
        {/* The reference's primary Button: 28px high, --fs-ui 13px
           (Button.module.css:2-14; --h-button 28, tokens.css:442). */}
        <Button
          disabled={!canCommit()}
          onPress={() => void commit()}
          tooltip={disabledReason() ? <Text class="text-[11px] text-fg-tooltip">{disabledReason()}</Text> : undefined}
          class="h-7 rounded-md bg-bg-button-primary px-3 text-[13px] text-fg-button-primary hover:bg-bg-button-primary-hover disabled:bg-bg-control disabled:text-fg-secondary"
        >
          {amend() ? "Amend Commit" : "Commit"}
        </Button>
        <Checkbox checked={amend()} onChange={(e) => amend.set(e.checked)} class="gap-1" accessibilityLabel="Amend">
          <Text class="text-[13px] text-fg">Amend</Text>
        </Checkbox>
        <If when={!!error()}>
          <Text class="flex-1 text-[12px] text-danger truncate">{error()}</Text>
        </If>
      </View>
    </View>
  );
}

function EmptyChanges() {
  return (
    <View class="flex-1 items-center justify-center px-4">
      {/* EmptyState: 13px --fg-muted title (Feedback.module.css:79-93). */}
      <Text class="text-[13px] text-fg-muted text-center">No changes</Text>
    </View>
  );
}

/** The stash tabs' counts, as the reference's `useStashTabCounts` reads them. */
const stashCount = computed(() => stashes().length);
const shelfCount = computed(() => shelves().length);

/** The tabs the header draws: Commit, then Shelf and Stash (`stashTabs`). */
function contentTabs(): { id: CommitTab; label: string; count?: number }[] {
  return [
    { id: "changes", label: "Commit" },
    ...stashTabs({ combine: false, shelfCount: shelfCount(), stashCount: stashCount(), tab: tab() }),
  ];
}

/** One header tab: the label and its trailing count, as the reference's compact header tabs read. */
function HeaderTab(props: { id: CommitTab; label: string; count?: number }) {
  return (
    <Tab
      selected={tab() === props.id}
      accessibilityLabel={props.label}
      onPress={() => setCommitTab(props.id)}
      class="h-6 rounded-md px-2 hover:bg-bg-hover selected:bg-bg-selected"
    >
      {/* The reference's header tabs carry --fs-chrome 13px (Tabs.module.css:21). */}
      <Text class="text-[13px] text-fg-strong">{props.label}</Text>
      <If when={!!props.count}>
        <Text class="text-[13px] text-fg-muted">{props.count}</Text>
      </If>
    </Tab>
  );
}

/** The header's tab strip, the reference's `CommitTabs`. */
function CommitTabs() {
  return (
    <Tabs orientation="horizontal" accessibilityLabel="Commit" class="flex-row items-center">
      <Each of={contentTabs()} key={(t) => t.id}>
        {(t) => <HeaderTab id={t().id} label={t().label} count={t().count} />}
      </Each>
    </Tabs>
  );
}

/** The View Options menu's items, the reference's Group By section (CommitView.tsx:1304). */
function viewOptionsItems(): Array<ContextMenuItem<string>> {
  const items: Array<ContextMenuItem<string>> = [{ value: "dir", label: "Directory", checked: groupByDir() }];
  // The reference offers Module once the project has modules to show.
  if (modules().length) items.push({ value: "module", label: "Module", checked: groupByModule() });
  return items;
}

/** Opens the View Options menu below its button, as the reference's `bottomLeft` places it. */
async function showViewOptions(at: { x: number; y: number }) {
  const picked = await showContextMenu<string>({ x: at.x, y: at.y, items: viewOptionsItems() });
  if (picked === "dir") await setGroupByDir(!groupByDir());
  else if (picked === "module") await setGroupByModule(!groupByModule());
}

function CommitPanel() {
  void refresh();
  void refreshStashes();
  void refreshShelves();
  void loadViewOptions();
  void loadModules();
  effect(() => onEvent("vcsChanged", () => void refresh()));
  return (
    <View class="flex-1 gap-2 bg-card p-2">
      <If when={tab() === "changes"} else={<StashContent />}>
        <View class="flex-none flex-row items-center gap-1">
          <ToolWindowIconButton
            label="View Options"
            icon={iconFor("eye")!}
            onPress={(at) => void showViewOptions(at)}
          />
        </View>
        <List
          each={rows()}
          keyExtractor={(row) => row.key}
          estimatedItemSize={metrics.row}
          class="flex-1"
          empty={<EmptyChanges />}
          accessibilityLabel="Changed files"
        >
          {(row) => renderRow(row())}
        </List>
        <CommitBox />
        <DiffView />
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "commit",
  render: () => <CommitPanel />,
  header: () => <CommitTabs />,
};

/** One git stash, `vcs_stashes`' `Stash`. */
type Stash = {
  index: number;
  message: string;
  timeMs: number;
  id: string;
  /** The commit the stash was made on, its base for the file diff. */
  base: string | null;
  /** The stash's third parent, when untracked files were included. */
  untracked?: string | null;
};

/** One shelved change list, `vcs_shelves`' `ShelvedChangeList`. */
type ShelfEntry = {
  id: string;
  name: string;
  timeMs: number;
  branch: string | null;
  files: { path: string; kind: string; oldPath: string | null }[];
};

/** The stash tree's roots, one per stash with its files under it. */
const stashTreeItems = computed((): TreeItem[] =>
  stashNodes(stashes(), stashFiles(), stashUntracked()).map((group) => ({
    id: group[0]!.id,
    label: group[0]!.label,
    children: group.slice(1).map((n) => ({ id: n.id, label: n.label })),
  })),
);

/** Every node of the stash tree, so a selection survives expansion changes. */
const stashNodeById = computed(() => {
  const map = new Map<string, StashNode>();
  stashNodes(stashes(), stashFiles(), stashUntracked()).forEach((group) => group.forEach((n) => map.set(n.id, n)));
  return map;
});

/** The shelf tree's roots, one per shelved change list with its files under it. */
const shelfTreeItems = computed((): TreeItem[] =>
  shelfNodes(shelves()).map((group) => ({
    id: group[0]!.id,
    label: group[0]!.label,
    children: group.slice(1).map((n) => ({ id: n.id, label: n.label })),
  })),
);

const shelfNodeById = computed(() => {
  const map = new Map<string, StashNode>();
  shelfNodes(shelves()).forEach((group) => group.forEach((n) => map.set(n.id, n)));
  return map;
});

/** The ids the trees keep open: every list root, as the reference opens them by default. */
const stashExpanded = signal<readonly string[]>([]);
const shelfExpanded = signal<readonly string[]>([]);

/** One tree row of the Shelf or Stash tab: a list root or one of its files. */
function ListTreeRow(props: {
  row: TreeEntry;
  node: StashNode | undefined;
  expanded: readonly string[];
  actions: (node: StashNode, at: { x: number; y: number }) => void;
}) {
  const node = props.node;
  const detail = node?.path && !node.path.startsWith("untracked\u0000") ? fileDetail(node.path) : "";
  const kind = node?.kind as ChangeKind | undefined;
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}
      onContextMenu={(e) => {
        if (node) props.actions(node, e.pagePosition);
      }}
    >
      <If when={props.row.folder}>
        <Chevron open={props.expanded.includes(props.row.id)} />
      </If>
      <If when={!!kind}>
        <Text class={`w-3 text-[13px] font-semibold ${KIND_CLASS[kind!]}`}>{KIND_BADGE[kind!]}</Text>
      </If>
      <Text class="text-[13px] text-fg truncate">{props.row.label}</Text>
      <If when={!!detail}>
        <Text class="text-[13px] text-fg-subtle truncate">{detail}</Text>
      </If>
    </View>
  );
}

/** Chevron for a list root, as the Tree draws none on macOS. */
function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

/** The tab bodies' shared preview pane: the selected file's unified diff rows. */
function ListDiffView() {
  const label = () => {
    const id = shelfSelection() ?? stashSelection();
    if (!id) return "No file selected";
    const node = shelfNodeById().get(id) ?? stashNodeById().get(id);
    return node?.path ? node.path.replace("untracked\u0000", "") : (node?.label ?? "No file selected");
  };
  return (
    <View class="flex-1 bg-card rounded-lg border border-border overflow-hidden" style={{ minHeight: 120 }}>
      <View class="flex-row items-center gap-2 px-2 bg-background" style={{ height: metrics.toolwindowHeader }}>
        <Text class="text-[13px] text-fg-muted truncate">{label()}</Text>
      </View>
      <View class="flex-1 overflow-x-hidden">
        <Each of={stashDiffLines()} key={(line: UnifiedLine, i: number) => `${i}:${line.kind}:${line.text}`}>
          {(line: () => UnifiedLine) => <StashDiffRow line={line()} />}
        </Each>
        <If when={stashDiffBusy()}>
          <Text class="px-2 py-1 text-[12px] text-fg-subtle">Loading diff…</Text>
        </If>
        <If when={!!stashDiffError()}>
          <Text class="px-2 py-1 text-[12px] text-danger">{stashDiffError()}</Text>
        </If>
        <If when={!stashDiffBusy() && !stashDiffLines().length && !stashDiffError()}>
          <Text class="px-2 py-1 text-[12px] text-fg-subtle">Select a file to preview its changes</Text>
        </If>
      </View>
    </View>
  );
}

/** One unified row of a stash or shelf diff, the same drawing as the Commit tab's. */
function StashDiffRow(props: { line: UnifiedLine }) {
  const line = () => props.line;
  const bg = () => (line().kind === "add" ? "bg-diff-inserted" : line().kind === "del" ? "bg-diff-deleted" : "");
  return (
    <View class={`flex-row ${bg()}`}>
      <Text class="flex-1 px-2 text-[13px] font-mono leading-5 text-fg">{line().text || " "}</Text>
    </View>
  );
}

/** The tab shown for `tab`, as the reference's `StashContent` switches. */
function StashContent() {
  return (
    <If when={tab() === "shelf"} else={<StashesBody />}>
      <ShelfBody />
    </If>
  );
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

/** The stash tree's open ids, every root until the user collapses one. */
const stashExpandedIds = computed((): string[] =>
  stashExpanded().length ? [...stashExpanded()] : stashTreeItems().map((n) => n.id),
);

/** The shelf tree's open ids, every root until the user collapses one. */
const shelfExpandedIds = computed((): string[] =>
  shelfExpanded().length ? [...shelfExpanded()] : shelfTreeItems().map((n) => n.id),
);

/** The stash list as a tree of stashes and their files, with its actions. */
function StashesBody() {
  const currentStash = () => {
    const id = stashSelection();
    if (!id) return null;
    const stash = stashes().find((s) => id === s.id || id.startsWith(`${s.id}\u0000`));
    return stash ?? null;
  };
  return (
    <View class="flex-1 gap-2">
      <View class="flex-row items-center gap-1">
        <Button
          accessibilityLabel="Refresh"
          onPress={() => void refreshStashes()}
          class="h-6 rounded-md px-2 hover:bg-bg-hover"
        >
          <Text class="text-[13px] text-fg-secondary">Refresh</Text>
        </Button>
        <Button
          accessibilityLabel="Stash Changes"
          onPress={() => void stashChanges()}
          class="h-6 rounded-md px-2 hover:bg-bg-hover"
        >
          <Text class="text-[13px] text-fg-secondary">Stash Changes…</Text>
        </Button>
        <If when={!!currentStash()}>
          <Button
            accessibilityLabel="Apply Stash"
            onPress={() => void applyStash(currentStash()!, false)}
            class="h-6 rounded-md px-2 hover:bg-bg-hover"
          >
            <Text class="text-[13px] text-fg-secondary">Apply</Text>
          </Button>
          <Button
            accessibilityLabel="Pop Stash"
            onPress={() => void applyStash(currentStash()!, true)}
            class="h-6 rounded-md px-2 hover:bg-bg-hover"
          >
            <Text class="text-[13px] text-fg-secondary">Pop</Text>
          </Button>
          <Button
            accessibilityLabel="Drop Stash"
            onPress={() => void dropStash(currentStash()!)}
            class="h-6 rounded-md px-2 hover:bg-bg-hover"
          >
            <Text class="text-[13px] text-fg-secondary">Drop</Text>
          </Button>
        </If>
      </View>
      <View class="flex-1 gap-2" style={{ minHeight: 0 }}>
        <Tree
          class="flex-1"
          items={stashTreeItems()}
          expanded={stashExpandedIds()}
          selected={stashSelection()}
          onExpandedChange={(e) => stashExpanded.set(e.expanded)}
          onSelectedChange={(e) => void stashSelected(e.selected)}
          renderItem={(row) => (
            <ListTreeRow
              row={row}
              node={stashNodeById().get(row.id)}
              expanded={stashExpandedIds()}
              actions={(n, at) => void stashNodeMenu(n, at)}
            />
          )}
          accessibilityLabel="Stashes"
          empty={<EmptyTab text="No stashes" />}
        />
        <ListDiffView />
      </View>
    </View>
  );
}

/** Selects a stash tree row: a list root selects the list, a file also loads its diff. */
async function stashSelected(id: string) {
  const node = stashNodeById().get(id);
  if (!node) return;
  stashSelection.set(id);
  stashDiffLines.set([]);
  if (!node.path) return;
  const stash = stashes().find((s) => node.id === s.id || node.id.startsWith(`${s.id}\u0000`));
  if (!stash) return;
  const untracked = node.path.startsWith("untracked\u0000");
  void loadStashFileDiff(stash, node.path, untracked);
}

/** The stash tree row's context menu, as the reference's tree serves its actions. */
async function stashNodeMenu(node: StashNode, at: { x: number; y: number }) {
  const stash = stashes().find((s) => node.id === s.id || node.id.startsWith(`${s.id}\u0000`));
  if (!stash) return;
  if (node.path) {
    stashSelection.set(node.id);
    const untracked = node.path.startsWith("untracked\u0000");
    await loadStashFileDiff(stash, node.path, untracked);
    return;
  }
  const picked = await showContextMenu<string>({
    x: at.x,
    y: at.y,
    items: [
      { value: "apply", label: "Apply Stash" },
      { value: "pop", label: "Pop Stash" },
      { kind: "separator" },
      { value: "drop", label: "Drop Stash" },
    ],
  });
  if (picked === "apply") void applyStash(stash, false);
  else if (picked === "pop") void applyStash(stash, true);
  else if (picked === "drop") void dropStash(stash);
}

async function stashChanges() {
  const paths = files()
    .filter((f) => f.staged || f.unstaged)
    .map((f) => f.path);
  if (!paths.length) {
    notify({ kind: "info", text: "No changes to stash" });
    return;
  }
  const message = await askText("Stash Changes", "Stash the local changes", "stash message");
  if (message === null) return;
  try {
    await call(
      invoke("vcs_stash_push", {
        repo: null,
        message: message || null,
        includeUntracked: false,
        keepIndex: false,
        paths: null,
      }),
    );
    notify({ kind: "info", text: "Changes stashed" });
    await Promise.all([refresh(), refreshStashes()]);
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

async function applyStash(stash: Stash, pop: boolean) {
  try {
    // The backend re-finds the entry by its commit id, message and time, so
    // the whole entry goes back, not a rebuilt one.
    await call(invoke("vcs_stash_apply", { repo: null, stash, pop, reinstateIndex: false, branch: null }));
    notify({ kind: "info", text: pop ? `Stash #${stash.index} popped` : `Stash #${stash.index} applied` });
    await Promise.all([refresh(), refreshStashes()]);
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

async function dropStash(stash: Stash) {
  const result = await AlertDialog.show({
    title: "Drop Stash",
    description: `Drop stash@{${stash.index}}? This cannot be undone.`,
    actions: [
      { id: "drop", label: "Drop", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (result.action !== "drop") return;
  try {
    await call(invoke("vcs_stash_drop", { repo: null, stash }));
    await refreshStashes();
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

/** The shelf list as a tree of shelves and their files, with Unshelve. */
function ShelfBody() {
  const currentShelf = () => {
    const id = shelfSelection();
    if (!id) return null;
    const entry = shelves().find((s) => id === s.id || id.startsWith(`${s.id}\u0000`));
    return entry ?? null;
  };
  return (
    <View class="flex-1 gap-2">
      <View class="flex-row items-center gap-1">
        <Button
          accessibilityLabel="Refresh"
          onPress={() => void refreshShelves()}
          class="h-6 rounded-md px-2 hover:bg-bg-hover"
        >
          <Text class="text-[13px] text-fg-secondary">Refresh</Text>
        </Button>
        <Button
          accessibilityLabel="Shelve Changes"
          onPress={() => void shelveChanges()}
          class="h-6 rounded-md px-2 hover:bg-bg-hover"
        >
          <Text class="text-[13px] text-fg-secondary">Shelve Changes…</Text>
        </Button>
        <If when={!!currentShelf()}>
          <Button
            accessibilityLabel="Unshelve"
            onPress={() => void unshelve(currentShelf()!)}
            class="h-6 rounded-md px-2 hover:bg-bg-hover"
          >
            <Text class="text-[13px] text-fg-secondary">Unshelve</Text>
          </Button>
          <Button
            accessibilityLabel="Delete"
            onPress={() => void deleteShelfEntry(currentShelf()!)}
            class="h-6 rounded-md px-2 hover:bg-bg-hover"
          >
            <Text class="text-[13px] text-fg-secondary">Delete</Text>
          </Button>
        </If>
      </View>
      <View class="flex-1 gap-2" style={{ minHeight: 0 }}>
        <Tree
          class="flex-1"
          items={shelfTreeItems()}
          expanded={shelfExpandedIds()}
          selected={shelfSelection()}
          onExpandedChange={(e) => shelfExpanded.set(e.expanded)}
          onSelectedChange={(e) => void shelfSelected(e.selected)}
          renderItem={(row) => (
            <ListTreeRow
              row={row}
              node={shelfNodeById().get(row.id)}
              expanded={shelfExpandedIds()}
              actions={(n, at) => void shelfNodeMenu(n, at)}
            />
          )}
          accessibilityLabel="Shelved changes"
          empty={<EmptyTab text="Nothing is shelved" />}
        />
        <ListDiffView />
      </View>
    </View>
  );
}

/** Selects a shelf tree row: a shelf root selects the list, a file also loads its diff. */
async function shelfSelected(id: string) {
  const node = shelfNodeById().get(id);
  if (!node) return;
  shelfSelection.set(id);
  if (!node.path) {
    stashDiffLines.set([]);
    return;
  }
  const shelfId = node.id.split("\u0000")[0]!;
  void loadShelfFileDiff(shelfId, node.path);
}

/** The shelf tree row's context menu, as the reference's shelf tree serves its own. */
async function shelfNodeMenu(node: StashNode, at: { x: number; y: number }) {
  const shelfId = node.id.split("\u0000")[0]!;
  const entry = shelves().find((s) => s.id === shelfId);
  if (!entry) return;
  if (node.path) {
    shelfSelection.set(node.id);
    await loadShelfFileDiff(shelfId, node.path);
    return;
  }
  const picked = await showContextMenu<string>({
    x: at.x,
    y: at.y,
    items: [{ value: "unshelve", label: "Unshelve…" }, { kind: "separator" }, { value: "delete", label: "Delete…" }],
  });
  if (picked === "unshelve") void unshelve(entry);
  else if (picked === "delete") void deleteShelfEntry(entry);
}

/** Deletes a shelved change list, as the reference's delete confirms first. */
async function deleteShelfEntry(entry: ShelfEntry) {
  const result = await AlertDialog.show({
    title: "Delete Shelved Changes",
    description: `Delete "${entry.name}" from the shelf? This cannot be undone.`,
    actions: [
      { id: "delete", label: "Delete", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (result.action !== "delete") return;
  try {
    await call(invoke("vcs_shelf_delete", { id: entry.id, path: null }));
    await refreshShelves();
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

async function shelveChanges() {
  const paths = files()
    .filter((f) => f.staged || f.unstaged)
    .map((f) => f.path);
  if (!paths.length) {
    notify({ kind: "info", text: "No changes to shelve" });
    return;
  }
  const name = await askText("Shelve Changes", "Shelve the local changes", "shelf name");
  if (!name) return;
  try {
    await call(invoke("vcs_shelve", { name, paths }));
    notify({ kind: "info", text: `Shelved ${paths.length} file(s) as ${name}` });
    await Promise.all([refresh(), refreshShelves()]);
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

async function unshelve(entry: ShelfEntry) {
  try {
    const outcome = await call(
      invoke<{ applied: string[]; conflicts: string[] }>("vcs_unshelve", {
        id: entry.id,
        remove: false,
        path: null,
      }),
    );
    if (outcome.conflicts.length)
      notify({ kind: "warn", text: `Unshelved with ${outcome.conflicts.length} conflict(s)` });
    else notify({ kind: "info", text: `Unshelved "${entry.name}"` });
    await Promise.all([refresh(), refreshShelves()]);
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

function EmptyTab(props: { text: string }) {
  return (
    <View class="flex-1 items-center justify-center px-4">
      {/* Empty states: fs-ui 13px fg-muted (Feedback.module.css EmptyState). */}
      <Text class="text-[13px] text-fg-muted text-center">{props.text}</Text>
    </View>
  );
}
