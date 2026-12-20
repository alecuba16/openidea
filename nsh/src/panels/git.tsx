/**
 * The Git tool window: working-copy changes, recent commits and a commit box.
 *
 * Ported from the desktop app's VCS tool window: staged rows before unstaged
 * ones, grouped by change kind with a letter badge, then the log's subjects.
 * Data comes from `vcs_status` / `vcs_log`; the backend's `vcsChanged` event
 * refreshes both, so no polling.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Input, Tooltip } from "nsh/base";
import { call, invoke, onEvent } from "../platform/ipc";
import { runAction } from "../platform/actions";
import { openFile } from "../editor/EditorArea";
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

type Commit = {
  id: string;
  shortId: string;
  author: string;
  summary: string;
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

let nextRequest = 1;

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
          query: { branch: null, path: null, author: null, text: null, skip: 0, limit: 20 },
        }),
      ),
    );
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
        options: { amend: false, signOff: false, author: null, runHooks: true },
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
        class="flex-row items-center gap-2 px-2 hover:bg-bg-hover"
        style={{ height: metrics.row }}
      >
        <Text class={`w-4 text-[12px] font-semibold ${row.colorClass}`}>{row.badge}</Text>
        <Text class="flex-1 text-[12px] text-fg">{row.label}</Text>
      </View>
    );
  }
  return (
    <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
      <Text class="text-[12px] text-fg-secondary">{row.shortId}</Text>
      <Text class="flex-1 text-[12px] text-fg">{row.summary}</Text>
      <Text class="text-[11px] text-fg-secondary">{row.author}</Text>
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

function GitPanel() {
  void refresh();
  effect(() => onEvent("vcsChanged", () => void refresh()));
  return (
    <View class="flex-1 gap-2 bg-card p-2">
      <List
        each={rows()}
        keyExtractor={(row) => (row.type === "section" ? `section-${row.label}` : row.key)}
        estimatedItemSize={metrics.row}
        class="flex-1"
      >
        {(item) => <RowView row={item()} />}
      </List>
      <CommitBox />
    </View>
  );
}

export const panel: Panel = {
  id: "git",
  render: () => <GitPanel />,
  header: () => <GitHeader />,
};
