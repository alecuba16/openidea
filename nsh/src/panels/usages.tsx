/**
 * The Find Usages tool window: references of the symbol at the caret.
 *
 * `lsp_references(request, doc, pos, includeDeclaration, projectWide, libraries)`
 * streams the references found so far on its `onPartial` channel and answers
 * with them all; each frame carries the whole list so far, so the last one
 * wins. The panel allocates the `RequestId` itself, so a re-run cancels the
 * previous search through `cancel_request`, as the protocol intends.
 *
 * Results are grouped by file with a count, and a row opens its file at the
 * line. Not ported yet, deliberately rather than faked: occurrence highlighting
 * in the editor, a preview pane, the line's own text (the command returns
 * locations, not their content) and the reference's search options (include
 * declaration, scope, libraries).
 */
import { effect, signal, Clipboard, List, Text, View } from "nsh";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { caretPosition, openDocument, openFile, revealLine } from "../editor/EditorArea";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type Pos = { line: number; col: number };
type Range = { start: Pos; end: Pos };

type Location = {
  /** File path, or the URI itself for a virtual document. */
  path: string;
  range: Range;
  /** Set for non-`file:` targets, e.g. `jdt://contents/…`. */
  uri?: string | null;
};

type References = {
  locations: Location[];
  /** Why the search may have missed usages, when the server reports it. */
  incomplete: string | null;
};

/** One result row: a file header, or one usage inside it. */
type Row = { kind: "file"; path: string; count: number } | { kind: "usage"; path: string; location: Location };

const locations = signal<readonly Location[]>([]);
const incomplete = signal<string | null>(null);
const searched = signal(false);
const loading = signal(false);
const failure = signal("");

/** Monotonic request ids: the backend keys cancellation and replies by them. */
let request: number | null = null;

async function load() {
  const doc = openDocument();
  if (!doc) {
    locations.set([]);
    incomplete.set(null);
    searched.set(false);
    return;
  }
  if (request !== null) {
    const stale = request;
    request = null;
    void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
  }
  const id = nextRequestId();
  request = id;
  loading.set(true);
  failure.set("");
  try {
    const pos = await caretPosition();
    const result = await invokeStream<References>(
      "lsp_references",
      { request: id, doc: doc.id, pos, includeDeclaration: false, projectWide: true, libraries: false },
      "onPartial",
      (frame) => {
        if (request !== id) return;
        const refs = frame as References;
        locations.set(refs.locations);
      },
    );
    if (request !== id) return;
    if (result.status === "error") {
      failure.set(result.error.message);
      locations.set([]);
      searched.set(true);
    } else {
      locations.set(result.data.locations);
      incomplete.set(result.data.incomplete);
      searched.set(true);
    }
  } catch (e) {
    if (request !== id) return;
    failure.set(e instanceof Error ? e.message : String(e));
    locations.set([]);
    searched.set(true);
  } finally {
    if (request === id) {
      request = null;
      loading.set(false);
    }
  }
}

/** Rows in display order: each file header followed by its usages. */
function rows(): Row[] {
  const out: Row[] = [];
  const byFile = new Map<string, Location[]>();
  for (const location of locations()) {
    const list = byFile.get(location.path);
    if (list) list.push(location);
    else byFile.set(location.path, [location]);
  }
  for (const [path, list] of byFile) {
    out.push({ kind: "file", path, count: list.length });
    for (const location of list) out.push({ kind: "usage", path, location });
  }
  return out;
}

const fileName = (path: string) => path.split("/").pop() ?? path;

async function openUsage(row: Extract<Row, { kind: "usage" }>) {
  const { uri, path } = row.location;
  if (uri && !uri.startsWith("file:")) {
    // A library class or a virtual document: no file to open in this client.
    failure.set(`This usage lives outside the project (${uri})`);
    return;
  }
  if (openDocument()?.path !== path) await openFile(path);
  revealLine(row.location.range.start.line);
}

function Summary() {
  const text = () => {
    if (loading()) return "Finding usages…";
    if (!searched()) return "";
    const list = locations();
    if (list.length === 0) return "";
    const files = new Set(list.map((l) => l.path)).size;
    const usages = list.length === 1 ? "1 usage" : `${list.length} usages`;
    const inFiles = files === 1 ? "1 file" : `${files} files`;
    return `${usages} in ${inFiles}${incomplete() ? " (may be incomplete)" : ""}`;
  };
  return <Text class="text-[11px] text-fg-secondary truncate">{text()}</Text>;
}

/*
 * The row's menu, as the reference's usages view has. Exclude is left out:
 * this port keeps no excluded-usage marks to toggle.
 */
function showUsageMenu(row: Row, at: { x: number; y: number }) {
  const jump = row.kind === "file" ? () => void openFile(row.path) : () => void openUsage(row);
  const items: Array<ContextMenuItem<"jump" | "copy-path">> = [
    { value: "jump", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "jump") jump();
    else void Clipboard.writeText(row.path);
  });
}

function RowView(props: { row: Row }) {
  if (props.row.kind === "file") {
    return (
      <View
        class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row }}
        onPress={() => void openFile(props.row.path)}
        onContextMenu={(e) => showUsageMenu(props.row, e.pagePosition)}
      >
        <Text class="text-[12px] font-medium text-fg truncate">{fileName(props.row.path)}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(props.row.count)}</Text>
      </View>
    );
  }
  const at = props.row.location.range.start;
  return (
    <View
      class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 20 }}
      onPress={() => props.row.kind === "usage" && void openUsage(props.row)}
      onContextMenu={(e) => showUsageMenu(props.row, e.pagePosition)}
    >
      <Text class="text-[11px] text-fg-secondary" style={{ width: 44 }}>
        {`${at.line + 1}:${at.col + 1}`}
      </Text>
      <Text class="flex-1 text-[12px] text-fg truncate">{props.row.path}</Text>
    </View>
  );
}

function EmptyUsages() {
  const text = () => {
    if (loading()) return "Finding usages…";
    if (!openDocument()) return "No file is open, so there is no symbol to find usages of";
    if (failure()) return "The search failed; the message above says why";
    return searched() ? "No usages of the symbol at the caret" : "";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function UsagesPanel() {
  // Follows the editor: another document shown means another symbol at the caret.
  effect(() => {
    const doc = openDocument();
    void doc;
    void load();
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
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
        keyExtractor={(row) =>
          row.kind === "file"
            ? `f:${row.path}`
            : `u:${row.location.path}:${row.location.range.start.line}:${row.location.range.start.col}`
        }
        empty={<EmptyUsages />}
        accessibilityLabel="Usages"
      >
        {(row) => <RowView row={row()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "usages",
  render: () => <UsagesPanel />,
};
