/**
 * The Duplicates tool window: clone groups the backend's detector reports.
 *
 * `analysis_locate_duplicates(request, scope, options)` is a plain command, not
 * a Channel one: the whole `DuplicatesReport` comes back in one reply, and the
 * panel cancels it with `cancel_request` while it runs. The options and their
 * defaults mirror the reference dialog in `src/features/analysis` (minTokens 60,
 * both anonymizations on). The scope is the reference's own picker (its
 * `ScopeFields` radio group, `src/features/analysis/dialogs.tsx:33-138`, minus
 * the custom-scope choice, which needs the custom-scope storage no command on
 * this wire answers): the wire's `scope` is a full `SearchScope`
 * (`crates/ide-search/src/lib.rs:145-163`), so Whole project, a directory, the
 * current file and the uncommitted files (`vcs_status`) all run.
 *
 * The reference's group context menu (`DuplicatesView.tsx:176-188`) has one
 * action, "Show Diff", which compares a group's fragment with its first one
 * (`diffPair`, `src/features/analysis/duplicates.ts:183-189`): this port has no
 * editor diff viewer, so it opens the two fragments as a Compare window tab,
 * the surface the reference's `diff.compareTexts` action serves. The
 * reference's side-by-side fragment preview and its `Exclude` (an
 * InspectionView action, not a duplicates one) stay out. Fragments open
 * their file at the fragment's line, the same revealLine the reference's
 * `openFragment` scrolls to.
 */
import { effect, signal, computed, cleanup, Text, View } from "nsh";
import { Button, Checkbox, Input, Select, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { openDocument, openFile, revealLine } from "../editor/EditorArea";
import { showTextsComparison } from "./compare";
import { showContextMenu } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { projectRoot } from "./projectRoot";
import {
  describeScope,
  duplicatesItems,
  fragmentId,
  groupId,
  scopeOf,
  SCOPE_LABELS,
  summaryText,
  type DuplicateGroup,
  type DuplicatesReport,
  type Fragment,
  type ScopeKind,
} from "./duplicatesTree";
import type { Panel } from "./types";

const DEFAULT_MIN_TOKENS = 60;

const minTokens = signal(String(DEFAULT_MIN_TOKENS));
const anonymizeIdentifiers = signal(true);
const anonymizeLiterals = signal(true);
const report = signal<DuplicatesReport | null>(null);
const running = signal(false);
const failure = signal("");
/** The chosen scope kind, the reference dialog's radio group. */
const scopeChoice = signal<ScopeKind>("project");
/** The directory the `directory` choice scans, the reference's default: the open file's folder, else the project root. */
const scopeDirectory = signal("");
/** The uncommitted paths `vcs_status` listed, once read, so a rerun keeps the same scope. */
let changedPaths: string[] | null = null;
/** The scope label of the last run, the reference's `scopeLabel` state. */
const scopeLabel = signal<string | null>(null);
let request: number | null = null;

/** The scope the current choice resolves to, or null when there is nothing to scan yet. */
async function resolveScope(): Promise<
  { kind: "project" } | { kind: "directory"; path: string } | { kind: "files"; paths: string[] } | null
> {
  const file = openDocument()?.path ?? null;
  if (scopeChoice() === "directory" && !scopeDirectory()) {
    // The reference's `defaultScope` pre-fills the open file's folder, else the project root.
    const doc = openDocument();
    const root = projectRoot();
    scopeDirectory.set(doc ? dirname(doc.path) : (root ?? ""));
  }
  if (scopeChoice() === "changed" && changedPaths === null) {
    try {
      const status = await call<
        Array<{ path: string; unstaged: string | null; staged: string | null; renamedFrom: string | null }>
      >(invoke("vcs_status"));
      // The reference's `changedFiles` drops deletions: a gone file has no text to compare.
      changedPaths = status.filter((s) => s.unstaged !== "deleted" && s.staged !== "deleted").map((s) => s.path);
    } catch {
      changedPaths = [];
    }
  }
  return scopeOf(scopeChoice(), {
    directory: scopeDirectory(),
    file: scopeChoice() === "file" ? file : null,
    changed: changedPaths ?? [],
  });
}

/** The reference's `dirname`: the folder of a path, the root for a top-level one. */
function dirname(path: string): string {
  const i = path.lastIndexOf("/");
  return i > 0 ? path.slice(0, i) : "/";
}

function stop() {
  if (request === null) return;
  const id = request;
  request = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
  running.set(false);
}

/** The menu's Locate Duplicates entry point, with the panel's current options. */
export function locateDuplicates(): void {
  void run();
}

async function run() {
  const min = Number(minTokens());
  if (!Number.isInteger(min) || min < 10 || min > 10000) {
    failure.set("Minimum size must be an integer between 10 and 10000 tokens");
    return;
  }
  const scope = await resolveScope();
  if (!scope) {
    const why = scopeChoice() === "changed" ? "There are no uncommitted files" : "Choose a directory";
    failure.set(why);
    return;
  }
  stop();
  report.set(null);
  failure.set("");
  const choice = scopeChoice();
  scopeLabel.set(
    choice === "project" || scope.kind === "project" ? "Project" : describeScope(choice, scope, projectRoot()),
  );
  running.set(true);
  const id = nextRequestId();
  request = id;
  try {
    const result = await invoke<DuplicatesReport>("analysis_locate_duplicates", {
      request: id,
      scope,
      options: {
        minTokens: min,
        anonymizeIdentifiers: anonymizeIdentifiers(),
        anonymizeLiterals: anonymizeLiterals(),
      },
    });
    if (request !== id) return;
    request = null;
    if (result.status === "error") {
      failure.set(result.error.message);
      running.set(false);
      return;
    }
    report.set(result.data);
    running.set(false);
  } catch (e) {
    if (request === id) {
      request = null;
      failure.set(e instanceof Error ? e.message : String(e));
      running.set(false);
    }
  }
}

function Summary() {
  const text = () => {
    if (running()) return `Looking for duplicates in ${scopeLabel() ?? ""}…`;
    const r = report();
    if (!r) return "Not run yet";
    return `${scopeLabel() ?? "Project"}: ${summaryText(r)}`;
  };
  return <Text class="text-[11px] text-fg-secondary">{text()}</Text>;
}

function basename(path: string) {
  return path.split("/").pop() ?? path;
}

/** The tree: group > fragment, as the reference's `DuplicatesView` nests. */
const items = computed(() => duplicatesItems(report()?.groups ?? []));

/** Every fragment by id, so a row can open its own file. */
const fragmentsById = computed(() => {
  const rows = new Map<string, Fragment>();
  report()?.groups.forEach((group, index) => {
    group.fragments.forEach((fragment, at) => rows.set(fragmentId(index, at), fragment));
  });
  return rows;
});

/** Every group by id, so the renderer can read its numbers. */
const groupsById = computed(() => {
  const rows = new Map<string, DuplicateGroup>();
  report()?.groups.forEach((group, index) => rows.set(groupId(index), group));
  return rows;
});

/** The ids the user expanded; groups start open, as the reference's tree. */
const expanded = signal<ReadonlySet<string>>(new Set());
const expandedIds = computed(() =>
  items()
    .map((item) => item.id)
    .concat([...expanded()]),
);

/** The selected row, owned here and set as the keyboard moves. */
const selected = signal<string | null>(null);

/** What the reference's `diffPair` compares: the fragment at `at` with the group's first one, else the group's first two. */
function diffPair(group: DuplicateGroup | undefined, at: number | null): [Fragment, Fragment] | null {
  const [first, second] = group?.fragments ?? [];
  if (!first || !second) return null;
  if (at === null) return [first, second];
  const other = group!.fragments[at];
  return other ? [first, other] : null;
}

/**
 * The group row's context menu, the reference's own (`DuplicatesView.tsx:176-188`):
 * one action, "Show Diff", comparing the right-clicked row's pair. This
 * port's diff surface is a Compare window tab, as `diff.compareTexts` opens.
 */
function showRowMenu(row: TreeEntry, position: { x: number; y: number }): void {
  const match = /^f:(\d+):(\d+)$/.exec(row.id);
  const group = groupsById().get(groupId(match ? Number(match[1]) : Number(row.id.slice(2))));
  if (!group) return;
  const pair = diffPair(group, match ? Number(match[2]) : null);
  if (!pair) return;
  void showContextMenu({
    x: position.x,
    y: position.y,
    items: [{ label: "Show Diff", value: "showDiff", disabled: false }],
  }).then((picked) => {
    if (picked === "showDiff") showGroupDiff(pair);
  });
}

/** Opens the pair as the reference's `showDuplicatesDiff` does: each side labelled with its file and start line. */
function showGroupDiff([left, right]: [Fragment, Fragment]): void {
  showTextsComparison({
    left: left.text,
    right: right.text,
    leftLabel: `${left.relPath}:${String(left.range.start.line + 1)}`,
    rightLabel: `${right.relPath}:${String(right.range.start.line + 1)}`,
    title: `${left.relPath}:${String(left.range.start.line + 1)} ↔ ${right.relPath}:${String(right.range.start.line + 1)}`,
  });
}

/** Opens a fragment's file at the fragment's line, as the reference's `openFragment` does. */
function openFragment(f: Fragment) {
  void openFile(f.path).then(() => revealLine(f.range.start.line));
}

function RowView(props: { row: TreeEntry }) {
  const pad = { paddingLeft: 4 + 12 * props.row.depth };
  const group = groupsById().get(props.row.id);
  if (group) {
    return (
      <View
        class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row, ...pad }}
        onContextMenu={(e) => showRowMenu(props.row, e.pagePosition)}
      >
        <Text class="text-[12px] font-medium text-fg">{`${group.fragments.length} occurrences · ${group.lines} lines`}</Text>
        <Text class="text-[11px] text-fg-secondary">{`${group.tokens} tokens`}</Text>
        <Text class="text-[11px] text-fg-secondary">{group.language}</Text>
      </View>
    );
  }
  const f = fragmentsById().get(props.row.id);
  if (!f) return null;
  return (
    <View
      class="rounded-sm hover:bg-bg-tree-hover"
      style={pad}
      onPress={() => openFragment(f)}
      onContextMenu={(e) => showRowMenu(props.row, e.pagePosition)}
    >
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[12px] font-medium text-fg truncate">{basename(f.path)}</Text>
        <Text class="text-[11px] text-fg-secondary">{`:${f.range.start.line + 1}`}</Text>
        <Text class="text-[11px] text-fg-secondary truncate">{f.relPath}</Text>
      </View>
      <Text class="text-[11px] text-fg truncate px-2 pb-1" style={{ fontFamily: "var(--font-mono)", paddingLeft: 28 }}>
        {f.text.split("\n")[0]}
      </Text>
    </View>
  );
}

function EmptyDuplicates() {
  const text = () => {
    if (running()) return "Looking for duplicates…";
    if (failure()) return "";
    const r = report();
    if (!r) return "Run to find duplicated code in the project";
    return "No duplicates found";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function DuplicatesPanel() {
  // A search the panel started must not outlive it: the backend keeps working
  // until it is told otherwise.
  effect(() => {
    cleanup(stop);
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel="Run"
          disabled={running()}
          onPress={() => void run()}
          class="px-2 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">Run</Text>
        </Button>
        <If when={running()}>
          <Button accessibilityLabel="Stop" onPress={() => stop()} class="px-2 rounded-md bg-bg-field">
            <Text class="text-[11px] text-danger">Stop</Text>
          </Button>
        </If>
        <Input
          value={minTokens()}
          keyboardType="numbers-and-punctuation"
          placeholder="Min tokens"
          onChange={(e) => minTokens.set(e.value)}
          onSubmit={() => void run()}
          accessibilityLabel="Minimum duplicate size in tokens"
          class="w-20 bg-bg-field border border-border rounded-md px-2 py-1 text-[11px] text-fg"
        />
        <Checkbox
          checked={anonymizeIdentifiers()}
          onChange={(e) => anonymizeIdentifiers.set(e.checked)}
          class="gap-1"
          accessibilityLabel="Anonymize variables, fields, methods and types"
        >
          <Text class="text-[11px] text-fg-secondary">Identifiers</Text>
        </Checkbox>
        <Checkbox
          checked={anonymizeLiterals()}
          onChange={(e) => anonymizeLiterals.set(e.checked)}
          class="gap-1"
          accessibilityLabel="Anonymize literals"
        >
          <Text class="text-[11px] text-fg-secondary">Literals</Text>
        </Checkbox>
        <Select
          items={(Object.keys(SCOPE_LABELS) as ScopeKind[]).map((kind) => ({
            value: kind,
            title:
              // The reference names the open file when there is one.
              kind === "file" && openDocument()
                ? `File '${openDocument()!.path.split("/").pop() ?? ""}'`
                : SCOPE_LABELS[kind],
            disabled: kind === "file" && !openDocument(),
          }))}
          value={scopeChoice()}
          onChange={(e) => {
            scopeChoice.set((e.value ?? "project") as ScopeKind);
            if (e.value === "changed") changedPaths = null;
          }}
          accessibilityLabel="Scope"
          class="bg-bg-field border border-border rounded-md px-2 py-1"
        />
        <If when={scopeChoice() === "directory"}>
          <Input
            value={scopeDirectory()}
            placeholder="Directory"
            onChange={(e) => scopeDirectory.set(e.value)}
            onSubmit={() => void run()}
            accessibilityLabel="Directory"
            class="w-40 bg-bg-field border border-border rounded-md px-2 py-1 text-[11px] text-fg"
          />
        </If>
        <View class="flex-1" />
        <Summary />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <Tree
        class="flex-1"
        items={items()}
        expanded={expandedIds()}
        selected={selected()}
        onSelectedChange={(e) => selected.set(e.selected)}
        onExpandedChange={(e) => expanded.set(new Set(e.expanded.filter((id) => !id.startsWith("g:"))))}
        // A fragment's row opens its file at its line; groups expand instead.
        onAction={(e) => {
          const f = fragmentsById().get(e.id);
          if (f) openFragment(f);
        }}
        accessibilityLabel="Duplicate groups"
        itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
        renderItem={(row) => <RowView row={row} />}
        empty={<EmptyDuplicates />}
      />
    </View>
  );
}

export const panel: Panel = {
  id: "duplicates",
  render: () => <DuplicatesPanel />,
};
