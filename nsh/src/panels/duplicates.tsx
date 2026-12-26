/**
 * The Duplicates tool window: clone groups the backend's detector reports.
 *
 * `analysis_locate_duplicates(request, scope, options)` is a plain command, not
 * a Channel one: the whole `DuplicatesReport` comes back in one reply, and the
 * panel cancels it with `cancel_request` while it runs. The options and their
 * defaults mirror the reference dialog in `src/features/analysis` (minTokens 60,
 * both anonymizations on).
 *
 * Gaps, deliberately rather than faked: the reference's scope picker (only the
 * project scope is offered), its selected-group side-by-side preview and its
 * context-menu actions (compare, exclude) are not ported; fragments open their
 * file at the top rather than at the fragment's line, because `openFile` takes
 * no line yet.
 */
import { effect, signal, computed, cleanup, Text, View, List } from "nsh";
import { Button, Checkbox, Input } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { openFile } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type Pos = { line: number; col: number };
type Range = { start: Pos; end: Pos };

type Fragment = { path: string; relPath: string; range: Range; text: string };
type DuplicateGroup = { tokens: number; lines: number; language: string; fragments: Fragment[] };
type DuplicatesReport = {
  groups: DuplicateGroup[];
  files: number;
  tokens: number;
  truncated: boolean;
  cancelled: boolean;
  elapsedMs: number;
};

const DEFAULT_MIN_TOKENS = 60;

const minTokens = signal(String(DEFAULT_MIN_TOKENS));
const anonymizeIdentifiers = signal(true);
const anonymizeLiterals = signal(true);
const report = signal<DuplicatesReport | null>(null);
const running = signal(false);
const failure = signal("");
let request: number | null = null;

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
  stop();
  report.set(null);
  failure.set("");
  running.set(true);
  const id = nextRequestId();
  request = id;
  try {
    const result = await invoke<DuplicatesReport>("analysis_locate_duplicates", {
      request: id,
      scope: { kind: "project" },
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
    if (running()) return "Looking for duplicates…";
    const r = report();
    if (!r) return "Not run yet";
    const groups = `${r.groups.length}${r.truncated ? "+" : ""} duplicate group${r.groups.length === 1 ? "" : "s"} in ${r.files} files (${r.tokens} tokens)`;
    const extra = `${r.cancelled ? " (stopped)" : ""}${r.truncated && !r.cancelled ? " (truncated)" : ""}`;
    return groups + extra;
  };
  return <Text class="text-[11px] text-fg-secondary">{text()}</Text>;
}

function basename(path: string) {
  return path.split("/").pop() ?? path;
}

/** A group header followed by its fragments, in display order. */
const rows = computed(() => {
  const out: { group: DuplicateGroup; fragment: Fragment | null; at: number }[] = [];
  let at = 0;
  for (const group of report()?.groups ?? []) {
    out.push({ group, fragment: null, at: at++ });
    for (const fragment of group.fragments) out.push({ group, fragment, at: at++ });
  }
  return out;
});

function GroupHeader(props: { group: DuplicateGroup }) {
  const g = props.group;
  return (
    <View class="flex-row items-center gap-2 px-2 rounded-sm bg-bg-tree-hover" style={{ height: metrics.row }}>
      <Text class="text-[12px] font-medium text-fg">{`${g.fragments.length} occurrences`}</Text>
      <Text class="text-[11px] text-fg-secondary">{`${g.lines} lines`}</Text>
      <Text class="text-[11px] text-fg-secondary">{`${g.tokens} tokens`}</Text>
      <Text class="text-[11px] text-fg-secondary">{g.language}</Text>
    </View>
  );
}

function FragmentRow(props: { fragment: Fragment }) {
  const f = props.fragment;
  const name = () => basename(f.path);
  return (
    <View class="rounded-sm hover:bg-bg-tree-hover" style={{ paddingLeft: 20 }} onPress={() => void openFile(f.path)}>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[12px] font-medium text-fg truncate">{name()}</Text>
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
        <View class="flex-1" />
        <Summary />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={rows()}
        keyExtractor={(row) => `${row.at}`}
        empty={<EmptyDuplicates />}
        accessibilityLabel="Duplicate groups"
      >
        {(row) => {
          const f = row().fragment;
          return f ? <FragmentRow fragment={f} /> : <GroupHeader group={row().group} />;
        }}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "duplicates",
  render: () => <DuplicatesPanel />,
};
