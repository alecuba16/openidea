/**
 * The Commit tool window: staged and unstaged changes, the commit message,
 * and the diff of the selected file.
 *
 * Ported from the desktop app's Commit window (`src/features/vcs/CommitView.tsx`
 * with the staging area on): changed files with a stage/unstage control per
 * row, the message editor, the Commit button, an Amend toggle, and the
 * unified diff of the selected file (`vcs_diff_text` with the file's side).
 * The backend's `vcsChanged` event refreshes the status; no polling.
 *
 * Not ported: AI commit message generation, hooks UI, partial-line staging,
 * shelving, change lists, commit checks, author/date override, multi-root
 * grouping, and the diff editor surface (the diff is plain text).
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Checkbox, Input } from "nsh/base";
import { call, invoke, onEvent } from "../platform/ipc";
import { metrics } from "../ui/metrics";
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
const diff = signal("");
const diffBusy = signal(false);
const message = signal("");
const amend = signal(false);
const error = signal("");
const busy = signal(false);

let nextRequest = 1;

async function refresh() {
  try {
    files.set(await call(invoke<FileStatus[]>("vcs_status")));
    if (selected() && !files().some((f) => f.path === selected())) selected.set(null);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  }
}

async function loadDiff() {
  const path = selected();
  diff.set("");
  if (!path) return;
  const file = files().find((f) => f.path === path);
  // A partially staged file still has unstaged changes: show those, else the staged side.
  const staged = file ? !!file.staged && !file.unstaged : false;
  diffBusy.set(true);
  try {
    diff.set(await call(invoke<string>("vcs_diff_text", { path, staged })));
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
  } finally {
    diffBusy.set(false);
  }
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
        request: nextRequest++,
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

function DiffView() {
  const lines = () => diff().split("\n");
  return (
    <View class="flex-1 bg-card rounded-lg border border-border overflow-hidden">
      <View class="flex-row items-center gap-2 px-2 bg-background" style={{ height: metrics.toolwindowHeader }}>
        <Text class="text-[11px] text-fg-secondary truncate">{selected() ?? "No file selected"}</Text>
      </View>
      <View class="flex-1 overflow-x-hidden">
        <Each of={lines()} key={(line, i) => String(i)}>
          {(line) => <DiffLine line={line()} />}
        </Each>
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

function DiffLine(props: { line: string }) {
  const line = props.line;
  let cls = "text-fg";
  if (line.startsWith("+")) cls = "bg-diff-inserted text-fg";
  else if (line.startsWith("-")) cls = "bg-diff-deleted text-fg";
  else if (line.startsWith("@@")) cls = "text-fg-secondary";
  else if (line.startsWith("diff ") || line.startsWith("index ")) cls = "text-fg-secondary";
  return <Text class={`px-2 text-[11px] font-mono leading-5 ${cls}`}>{line || " "}</Text>;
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

function CommitPanel() {
  void refresh();
  effect(() => onEvent("vcsChanged", () => void refresh()));
  return (
    <View class="flex-1 gap-2 bg-card p-2">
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
    </View>
  );
}

export const panel: Panel = {
  id: "commit",
  render: () => <CommitPanel />,
};
