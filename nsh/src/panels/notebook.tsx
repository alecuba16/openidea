/**
 * The Notebook tool window: the project's `.ipynb` files, each one openable
 * in full as an editor tab (the notebook editor kind, `src/ui/notebookEditor.tsx`).
 *
 * This panel carries the project-level flow a tool window can: listing the
 * project's `.ipynb` files, `notebook_open`, the cell list with each cell's
 * type, `notebook_edit` for a cell's source, and `notebook_execute` streaming
 * `NotebookOutputEvent`s on its `onOutput` channel. A run allocates its
 * `RequestId` itself, so a new run cancels the one before it through
 * `cancel_request`, as the protocol intends.
 *
 * Output events apply to the snapshot the same way the reference's reducer
 * does (`src/features/notebook/outputs.ts`), on the kinds that reach a plain
 * text view: `stream` appends to the last stream of the same name,
 * `execute_result` and `error` add a row, `execute_input` sets the cell's
 * execution count. `display_data` arrives as rows too, its `text/plain` data;
 * a revision gap or a cross-cell change refetches with `notebook_get`, never
 * a local guess, exactly as the reference flags those events.
 *
 * Not ported here, deliberately rather than faked: the panel keeps a read-most
 * cell list without markdown rendering, cell insertion and deletion, undo/redo
 * or save; those live in the notebook editor tab a `.ipynb` opens through the
 * editor's own flow (`src/editor/EditorArea.tsx`). Debug Cell, the Jupyter
 * Variables window and saved Jupyter servers are left out of the shell.
 */
import { effect, signal, Text, View, List } from "nsh";
import { Button, Input } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { projectRoot } from "./project";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

/** What `fs_read_dir` returns, matching `bindings.ts`' `FileEntry`. */
type FileEntry = {
  name: string;
  path: string;
  kind: "file" | "dir" | "symlink";
  size: number;
  mtimeMs: number | null;
  ignored: boolean;
  excluded: boolean;
  hidden: boolean;
  targetKind?: "file" | "dir" | "symlink" | null;
};

/** `bindings.ts`' `NotebookCell`; `outputs` stays `unknown[]`, as the wire carries it. */
type Cell = {
  id: string;
  cellType: string;
  source: string;
  metadata: unknown;
  outputs: unknown[];
  executionCount: number | null;
  attachments: unknown;
};

/** `bindings.ts`' `NotebookSnapshot`. */
type Snapshot = {
  id: string;
  path: string;
  version: number;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  nbformat: number;
  nbformatMinor: number;
  metadata: unknown;
  cells: Cell[];
};

/** `bindings.ts`' `NotebookEditResult`: an ack for `setSource`, a snapshot otherwise. */
type EditResult = { version: number; dirty: boolean; canUndo: boolean; canRedo: boolean } | Snapshot;

/** `bindings.ts`' `NotebookOutputEvent`. */
type OutputEvent = {
  id: string;
  path: string;
  cell: string;
  msgId: string;
  kind: string;
  content: unknown;
  version: number;
  dirty: boolean;
  changedCells: string[];
};

type Output = { type: string; text: string; name?: string };

const notebooks = signal<string[]>([]);
const listing = signal(false);
const snapshot = signal<Snapshot | null>(null);
const failure = signal("");
const editing = signal<string | null>(null);
const draft = signal("");
const selectedCell = signal<string | null>(null);
const running = signal(false);

/** Monotonic request ids: the backend keys cancellation and replies by them. */
let request: number | null = null;

const own = (value: unknown, key: string): unknown => {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return undefined;
  return Object.hasOwn(value, key) ? (value as Record<string, unknown>)[key] : undefined;
};

/** The text of a MIME bundle member, as the reference's `mimeText` reads it. */
const mimeText = (value: unknown): string => {
  if (typeof value === "string") return value;
  if (Array.isArray(value)) return value.filter((v): v is string => typeof v === "string").join("");
  return "";
};

async function listNotebooks() {
  const root = projectRoot();
  if (!root) return;
  listing.set(true);
  try {
    const found: string[] = [];
    const walk = async (path: string, depth: number) => {
      if (depth > 3) return;
      const entries = await call(invoke<FileEntry[]>("fs_read_dir", { path }));
      for (const entry of entries) {
        if (entry.kind === "dir") {
          // A venv holds no notebooks; walking it costs thousands of entries.
          if (!entry.name.startsWith(".")) await walk(entry.path, depth + 1);
        } else if (/\.ipynb$/i.test(entry.name)) found.push(entry.path);
      }
    };
    await walk(root, 0);
    notebooks.set(found);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    listing.set(false);
  }
}

async function openNotebook(path: string) {
  failure.set("");
  editing.set(null);
  try {
    const snap = await call(invoke<Snapshot>("notebook_open", { path }));
    snapshot.set(snap);
    selectedCell.set(snap.cells[0]?.id ?? null);
  } catch (e) {
    snapshot.set(null);
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function closeNotebook() {
  const snap = snapshot();
  if (!snap) return;
  snapshot.set(null);
  editing.set(null);
  try {
    await call(invoke("notebook_close", { id: snap.id }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** A cell's outputs as rows of text, from the wire's MIME bundles or a streamed row. */
function outputsOf(cell: Cell): Output[] {
  const rows: Output[] = [];
  for (const output of cell.outputs) {
    const type = own(output, "output_type");
    if (typeof type !== "string") continue;
    const name = own(output, "name");
    const bundle = own(output, "data") ?? output;
    let text = mimeText(own(bundle, "text/plain")) || mimeText(own(output, "text"));
    if (!text && type === "error") {
      const ename = own(output, "ename");
      const evalue = own(output, "evalue");
      text = `${typeof ename === "string" ? ename : ""}: ${typeof evalue === "string" ? evalue : ""}`;
    }
    if (text) rows.push({ type, text, name: typeof name === "string" ? name : undefined });
  }
  return rows;
}

function startEdit(cell: Cell) {
  editing.set(cell.id);
  draft.set(cell.source);
}

/** Sends the drafted source; the reply is an ack, so the local cell takes it. */
async function commitEdit() {
  const snap = snapshot();
  const id = editing();
  if (!snap || !id) return;
  const source = draft();
  editing.set(null);
  try {
    const result = await call(
      invoke<EditResult>("notebook_edit", {
        id: snap.id,
        version: snap.version,
        edit: { type: "setSource", cell: id, source },
      }),
    );
    if ("cells" in result) snapshot.set(result);
    else {
      snapshot.update((s) =>
        s
          ? {
              ...s,
              version: result.version,
              dirty: result.dirty,
              cells: s.cells.map((c) => (c.id === id ? { ...c, source } : c)),
            }
          : s,
      );
    }
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/**
 * One event against the snapshot, as the reference's `OutputReducer` does;
 * `null` means the revision needs `notebook_get`, never a local guess.
 */
function apply(snap: Snapshot, event: OutputEvent): Snapshot | null {
  if (event.id !== snap.id) return snap;
  if (event.version <= snap.version) return snap;
  // These kinds change metadata or wait-state the backend reconciles itself.
  if (["execution_timing", "clear_output", "update_display_data"].includes(event.kind)) return null;
  if (event.changedCells.some((id) => id !== event.cell)) return null;
  const content = event.content;
  const cells = snap.cells.map((cell): Cell => {
    if (cell.id !== event.cell) return cell;
    if (event.kind === "execute_input") {
      const count = own(content, "execution_count");
      return { ...cell, executionCount: typeof count === "number" ? count : cell.executionCount };
    }
    if (event.kind === "stream") {
      const text = mimeText(own(content, "text"));
      if (!text) return cell;
      const name = own(content, "name");
      const last = cell.outputs[cell.outputs.length - 1];
      if (own(last, "output_type") === "stream" && own(last, "name") === name) {
        const merged = { ...(last as object), text: mimeText(own(last, "text")) + text };
        return { ...cell, outputs: [...cell.outputs.slice(0, -1), merged] };
      }
      return { ...cell, outputs: [...cell.outputs, { output_type: "stream", name, text }] };
    }
    if (event.kind === "execute_result" || event.kind === "display_data") {
      // The payload is a MIME bundle; only its `text/plain` reaches this view.
      const data = own(content, "data");
      const text = mimeText(data === null || typeof data !== "object" ? undefined : own(data, "text/plain"));
      if (!text) return cell;
      return { ...cell, outputs: [...cell.outputs, { output_type: event.kind, text }] };
    }
    if (event.kind === "error") {
      const ename = own(content, "ename");
      const evalue = own(content, "evalue");
      const text = `${typeof ename === "string" ? ename : ""}: ${typeof evalue === "string" ? evalue : ""}`;
      return { ...cell, outputs: [...cell.outputs, { output_type: "error", text }] };
    }
    return cell;
  });
  return { ...snap, cells, version: event.version, dirty: event.dirty };
}

async function refresh() {
  const snap = snapshot();
  if (!snap) return;
  try {
    const next = await call(invoke<Snapshot>("notebook_get", { id: snap.id }));
    if (snapshot()?.id === next.id) snapshot.set(next);
  } catch {
    // The failed refetch leaves the snapshot; a later event retries it.
  }
}

/** Runs the selected cell (or the first code cell) on the streaming channel. */
async function runCell() {
  const snap = snapshot();
  if (!snap || running()) return;
  const cells = snap.cells;
  const cell = cells.find((c) => c.id === selectedCell()) ?? cells.find((c) => c.cellType === "code");
  if (!cell || cell.cellType !== "code") {
    failure.set("Select a code cell to run it");
    return;
  }
  if (request !== null) {
    const stale = request;
    request = null;
    void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
  }
  const id = nextRequestId();
  request = id;
  running.set(true);
  failure.set("");
  try {
    const result = await invokeStream<Snapshot>(
      "notebook_execute",
      { id: snap.id, cells: [cell.id], python: null, request: id },
      "onOutput",
      (frame) => {
        if (request !== id) return;
        const event = frame as OutputEvent;
        const current = snapshot();
        if (!current) return;
        const next = apply(current, event);
        if (next) snapshot.set(next);
        else void refresh();
      },
    );
    if (request !== id) return;
    if (result.status === "error") failure.set(result.error.message);
    else snapshot.set(result.data);
  } catch (e) {
    if (request === id) failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) {
      request = null;
      running.set(false);
    }
  }
}

const fileName = (path: string) => path.split("/").pop() ?? path;

function NotebookList() {
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="text-[11px] text-fg-secondary truncate">
          {listing() ? "Finding notebooks…" : notebooks().length ? `${notebooks().length} notebooks` : "No notebooks"}
        </Text>
      </View>
      <List
        class="flex-1"
        each={notebooks()}
        keyExtractor={(path) => path}
        accessibilityLabel="Notebooks"
        empty={
          <View class="flex-1 items-center justify-center px-4">
            <Text class="text-[12px] text-fg-secondary text-center">
              {listing() ? "" : "The project has no .ipynb files"}
            </Text>
          </View>
        }
      >
        {(path) => (
          <View
            class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
            style={{ height: metrics.row, paddingLeft: 20 }}
            onPress={() => void openNotebook(path())}
          >
            <Text class="flex-1 text-[12px] text-fg truncate">{fileName(path())}</Text>
          </View>
        )}
      </List>
    </View>
  );
}

function CellView(props: { cell: Cell }) {
  const cell = props.cell;
  const editingThis = () => editing() === cell.id;
  const outputs = () => outputsOf(cell);
  return (
    <View
      class="rounded-sm"
      accessibilityLabel={`${cell.cellType} cell ${cell.id}`}
      onPress={() => selectedCell.set(cell.id)}
    >
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[10px] text-fg-secondary">{cell.cellType === "code" ? "code" : "md"}</Text>
        {cell.cellType === "code" ? (
          <Text class="text-[10px] text-fg-muted">
            {cell.executionCount === null ? "" : `[${cell.executionCount}]`}
          </Text>
        ) : null}
        <View class="flex-1" />
        {cell.cellType === "code" ? (
          <Button
            accessibilityLabel={`Run cell ${cell.id}`}
            disabled={running()}
            onPress={() => {
              selectedCell.set(cell.id);
              void runCell();
            }}
            class="px-2 py-0.5 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">{running() ? "…" : "Run"}</Text>
          </Button>
        ) : null}
        <Button
          accessibilityLabel={`Edit cell ${cell.id}`}
          onPress={() => (editingThis() ? void commitEdit() : startEdit(cell))}
          class="px-2 py-0.5 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">{editingThis() ? "Done" : "Edit"}</Text>
        </Button>
      </View>
      <View class="px-2 pb-1">
        <If
          when={editingThis()}
          else={
            <Text class="text-[12px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
              {cell.source || " "}
            </Text>
          }
        >
          <Input
            value={draft()}
            multiline
            onChange={(e) => draft.set(e.value)}
            class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
            style={{ fontFamily: "var(--font-mono)", minHeight: metrics.row * 2 }}
          />
        </If>
      </View>
      <Each of={outputs()} key={(o, i) => `${i}:${o.type}:${o.text.length}`}>
        {(o) => (
          <View class="px-2 pb-1" style={{ paddingLeft: 20 }}>
            <Text
              class={
                "text-[12px] " +
                (o().type === "error" ? "text-danger" : o().type === "stream" ? "text-fg-secondary" : "text-fg")
              }
              style={{ fontFamily: "var(--font-mono)" }}
            >
              {o().text}
            </Text>
          </View>
        )}
      </Each>
    </View>
  );
}

function NotebookPanel() {
  const snap = snapshot();
  if (!snap) return <NotebookList />;
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="flex-1 text-[12px] font-semibold text-fg truncate">{fileName(snap.path)}</Text>
        <Button
          accessibilityLabel="Close notebook"
          onPress={() => void closeNotebook()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">Close</Text>
        </Button>
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List class="flex-1" each={snap.cells} keyExtractor={(cell) => cell.id} accessibilityLabel="Notebook cells">
        {(cell) => <CellView cell={cell()} />}
      </List>
    </View>
  );
}

function Notebook() {
  effect(() => {
    void projectRoot();
    void listNotebooks();
    // Running a cell is a backend job: leaving the window cancels it instead of
    // letting the kernel finish work whose output nobody will see.
    return () => {
      if (request === null) return;
      const stale = request;
      request = null;
      void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
    };
  });
  return (
    <View class="flex-1">
      <Each of={[snapshot()]} key={(s) => s?.id ?? "none"}>
        {() => <NotebookPanel />}
      </Each>
    </View>
  );
}

export const panel: Panel = {
  id: "notebook",
  render: () => <Notebook />,
};
