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
 * The stash tabs' bodies are the reference's `StashesPanel` and `ShelfPanel`
 * reduced to what the backend answers: the stash list with its per-row actions
 * (`vcs_stash_apply` / `vcs_stash_drop`), the shelf list with Unshelve
 * (`vcs_unshelve`). A stash's file tree and preview, the shelf's file picker
 * and patch dialog have no command this shell exposes a list for yet
 * (`vcs_shelf_diff` needs a diff surface), so each body lists its entries only.
 *
 * Not ported: AI commit message generation, hooks UI, partial-line staging,
 * change lists, commit checks, author/date override, multi-root grouping,
 * and the diff editor surface (the diff is plain text). The reference's
 * "Combine stashes and shelves" workflow setting has no settings surface in
 * this shell, so Shelf and Stash stay separate tabs.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { AlertDialog, Button, Checkbox, Input, Tab, Tabs } from "nsh/base";
import { call, invoke, nextRequestId, onEvent } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { promptText } from "../editor/promptText";
import { showContextMenu } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { stashLabel, stashTabs, type CommitTab } from "./commitTabs";
import { unifiedLines, unstageEdit, type DiffHunk, type UnifiedLine } from "./commitHunks";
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

type Row =
  | { type: "section"; label: string; key: string }
  | { type: "file"; file: FileStatus; side: "staged" | "unstaged"; kind: ChangeKind; key: string };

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

async function refreshStashes() {
  try {
    stashes.set(await call(invoke<Stash[]>("vcs_stashes", { repo: null })));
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

async function stage(file: FileStatus) {
  try {
    await call(invoke("vcs_stage", { paths: [file.path] }));
    await refresh();
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

async function unstage(file: FileStatus) {
  try {
    await call(invoke("vcs_unstage", { paths: [file.path] }));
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

function fileRow(file: FileStatus, side: "staged" | "unstaged"): Row | null {
  const kind = file[side];
  if (!kind || file.dir) return null;
  return { type: "file", file, side, kind, key: `${side}:${file.path}` };
}

const rows = computed<Row[]>(() => {
  const out: Row[] = [];
  const staged = files()
    .map((f) => fileRow(f, "staged"))
    .filter((r): r is Row & { type: "file" } => !!r);
  const unstaged = files()
    .map((f) => fileRow(f, "unstaged"))
    .filter((r): r is Row & { type: "file" } => !!r);
  out.push({ type: "section", label: "Staged Changes", key: "staged" });
  out.push(...staged);
  out.push({ type: "section", label: "Unstaged Changes", key: "unstaged" });
  out.push(...unstaged);
  return out;
});

function RowView(props: { row: Row }) {
  const row = props.row;
  if (row.type === "section") {
    return <Text class="px-2 pt-1 text-[11px] font-semibold text-fg-secondary">{row.label}</Text>;
  }
  const checked = () => row.side === "staged";
  const active = () => selected() === row.file.path;
  const label = row.file.renamedFrom ? `${row.file.relPath} (from ${row.file.renamedFrom})` : row.file.relPath;
  return (
    <View
      role="button"
      accessibilityLabel={label}
      accessibilityState={{ selected: active() }}
      onPress={() => {
        selected.set(row.file.path);
        void loadDiff();
      }}
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover active:bg-bg-selected"
      style={{ height: metrics.row }}
    >
      <Checkbox
        checked={checked()}
        accessibilityLabel={`Stage ${label}`}
        onChange={() => void (checked() ? unstage(row.file) : stage(row.file))}
        indicatorClass="border border-border rounded-sm"
      />
      <Text class={`w-3 text-[11px] font-semibold ${KIND_CLASS[row.kind]}`}>{KIND_BADGE[row.kind]}</Text>
      <Text class={`flex-1 text-[12px] truncate ${active() ? "text-fg-strong" : "text-fg"}`}>{label}</Text>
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
      <Text class="flex-1 px-2 text-[11px] font-mono leading-5 text-fg">{line().text || " "}</Text>
    </View>
  );
}

/** One side's lines under its heading, the reference's diff editor's split. */
function DiffSide(props: { lines: () => readonly UnifiedLine[]; side: "staged" | "unstaged" }) {
  return (
    <If when={props.lines().length > 0}>
      <Text class="px-2 pt-1 text-[11px] font-semibold text-fg-secondary">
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
        <Text class="text-[11px] text-fg-secondary truncate">{selected() ?? "No file selected"}</Text>
      </View>
      <View class="flex-1 overflow-x-hidden">
        <DiffSide lines={() => stagedLines()} side="staged" />
        <DiffSide lines={() => unstagedLines()} side="unstaged" />
        <If when={diffBusy()}>
          <Text class="px-2 py-1 text-[11px] text-fg-secondary">Loading diff…</Text>
        </If>
        <If when={!selected() && !diffBusy()}>
          <Text class="px-2 py-1 text-[11px] text-fg-secondary">Select a changed file to see its diff</Text>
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
        class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        style={{ height: 64 }}
      />
      <View class="flex-row items-center gap-3">
        <Button
          disabled={!canCommit()}
          onPress={() => void commit()}
          tooltip={disabledReason() ? <Text class="text-[11px] text-fg-tooltip">{disabledReason()}</Text> : undefined}
          class="h-6 rounded-md bg-bg-button-primary px-3 text-[12px] text-fg-button-primary hover:bg-bg-button-primary-hover disabled:bg-bg-control disabled:text-fg-secondary"
        >
          {amend() ? "Amend Commit" : "Commit"}
        </Button>
        <Checkbox checked={amend()} onChange={(e) => amend.set(e.checked)} class="gap-1" accessibilityLabel="Amend">
          <Text class="text-[11px] text-fg-secondary">Amend</Text>
        </Checkbox>
        <If when={!!error()}>
          <Text class="flex-1 text-[11px] text-danger truncate">{error()}</Text>
        </If>
      </View>
    </View>
  );
}

function EmptyChanges() {
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">No changes</Text>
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
      <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
      <If when={!!props.count}>
        <Text class="text-[11px] text-fg-muted">{props.count}</Text>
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

function CommitPanel() {
  void refresh();
  void refreshStashes();
  void refreshShelves();
  effect(() => onEvent("vcsChanged", () => void refresh()));
  return (
    <View class="flex-1 gap-2 bg-card p-2">
      <If when={tab() === "changes"} else={<StashContent />}>
        <List
          each={rows()}
          keyExtractor={(row) => row.key}
          estimatedItemSize={metrics.row}
          class="flex-1"
          empty={<EmptyChanges />}
          accessibilityLabel="Changed files"
        >
          {(row) => <RowView row={row()} />}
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
};

/** One shelved change list, `vcs_shelves`' `ShelvedChangeList`. */
type ShelfEntry = {
  id: string;
  name: string;
  timeMs: number;
  branch: string | null;
  files: { path: string }[];
};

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

/** The stash list with its actions, the reference's `StashesPanel` reduced. */
function StashesBody() {
  return (
    <View class="flex-1 gap-2">
      <View class="flex-row items-center gap-1">
        <Button
          accessibilityLabel="Refresh"
          onPress={() => void refreshStashes()}
          class="h-6 rounded-md px-2 hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Refresh</Text>
        </Button>
        <Button
          accessibilityLabel="Stash Changes"
          onPress={() => void stashChanges()}
          class="h-6 rounded-md px-2 hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Stash Changes…</Text>
        </Button>
      </View>
      <List
        class="flex-1"
        each={stashes()}
        keyExtractor={(s) => `${s.index}:${s.id}`}
        empty={<EmptyTab text="No stashes" />}
        accessibilityLabel="Stashes"
      >
        {(stash) => <StashRow stash={stash()} />}
      </List>
    </View>
  );
}

/** One stash row: the message as the reference's `stashLabel` splits it, with Apply, Pop and Drop. */
function StashRow(props: { stash: Stash }) {
  const stash = () => props.stash;
  const label = () => stashLabel(stash().message);
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row }}
      onContextMenu={(e) => void stashMenu(stash(), e.pagePosition)}
    >
      <Text class="w-8 text-[11px] text-fg-secondary">{`stash@{${stash().index}}`}</Text>
      <Text class="flex-1 text-[12px] text-fg truncate">{label().text}</Text>
      <If when={!!label().branch}>
        <Text class="text-[11px] text-fg-secondary truncate">{label().branch ?? ""}</Text>
      </If>
      <Button
        accessibilityLabel={`Apply stash@{${stash().index}}`}
        onPress={() => void applyStash(stash(), false)}
        class="h-5 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Apply</Text>
      </Button>
      <Button
        accessibilityLabel={`Pop stash@{${stash().index}}`}
        onPress={() => void applyStash(stash(), true)}
        class="h-5 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Pop</Text>
      </Button>
      <Button
        accessibilityLabel={`Drop stash@{${stash().index}}`}
        onPress={() => void dropStash(stash())}
        class="h-5 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Drop</Text>
      </Button>
    </View>
  );
}

/** The stash row's context menu, as the reference's tree serves its actions. */
async function stashMenu(stash: Stash, at: { x: number; y: number }) {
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

/** The shelf list with Unshelve, the reference's `ShelfPanel` reduced. */
function ShelfBody() {
  return (
    <View class="flex-1 gap-2">
      <View class="flex-row items-center gap-1">
        <Button
          accessibilityLabel="Refresh"
          onPress={() => void refreshShelves()}
          class="h-6 rounded-md px-2 hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Refresh</Text>
        </Button>
        <Button
          accessibilityLabel="Shelve Changes"
          onPress={() => void shelveChanges()}
          class="h-6 rounded-md px-2 hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Shelve Changes…</Text>
        </Button>
      </View>
      <List
        class="flex-1"
        each={shelves()}
        keyExtractor={(s) => s.id}
        empty={<EmptyTab text="Nothing is shelved" />}
        accessibilityLabel="Shelved changes"
      >
        {(entry) => <ShelfRow entry={entry()} />}
      </List>
    </View>
  );
}

/** One shelved change list row, with its file count and Unshelve. */
function ShelfRow(props: { entry: ShelfEntry }) {
  const entry = () => props.entry;
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row }}
      onContextMenu={(e) => void shelfMenu(entry(), e.pagePosition)}
    >
      <Text class="flex-1 text-[12px] text-fg truncate">{entry().name}</Text>
      <Text class="text-[11px] text-fg-secondary">{`${entry().files.length} file(s)`}</Text>
      <Button
        accessibilityLabel={`Unshelve ${entry().name}`}
        onPress={() => void unshelve(entry())}
        class="h-5 rounded-md px-2 hover:bg-bg-hover"
      >
        <Text class="text-[11px] text-fg-secondary">Unshelve</Text>
      </Button>
    </View>
  );
}

/** The shelf row's context menu, as the reference's shelf tree serves its own. */
async function shelfMenu(entry: ShelfEntry, at: { x: number; y: number }) {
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
      <Text class="text-[12px] text-fg-secondary text-center">{props.text}</Text>
    </View>
  );
}
