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
import { openFile } from "../editor/EditorArea";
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
      onPress={() => void openFile(props.file.path)}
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
      <List
        class="flex-1"
        each={sorted()}
        keyExtractor={(file) => `${file.kind}:${file.path}`}
        empty={<EmptyCompare />}
        accessibilityLabel="Compared files"
      >
        {(file) => <RowView file={file()} />}
      </List>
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
