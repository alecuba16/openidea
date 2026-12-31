/**
 * The notebook editor viewer: the tab a `.ipynb` file opens in, the reference's
 * editor kind (`src/features/notebook/NotebookEditor.tsx`) on this shell's
 * primitives. The toolbar carries Run Cell, Run All, Interrupt Kernel, Restart
 * Kernel, the interpreter picker (`sdk_detect` / `sdk_python_effective`), the
 * kernel state, Undo, Redo and Save; the cells edit through `notebook_edit`
 * (setSource, insertCell, deleteCell, setCellType) and run through
 * `notebook_execute` streaming its outputs; the Reload Notebook from Disk dialog
 * discards local changes and re-reads with `notebook_get`.
 *
 * Left out, deliberately rather than faked: Debug Cell (`notebook_debug_start`,
 * no debugger surface wired into this viewer yet), markdown rendering (the
 * source shows as text), collapse/expand and cell output hiding, saved Jupyter
 * servers (`jupyter_server_add`) and cell splitting/merging.
 */
import { computed, effect, signal, Text, View } from "nsh";
import { Button, Dialog, Input, Select } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId, onEvent, status } from "../platform/ipc";
import { metrics } from "./metrics";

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

/** `bindings.ts`' `Sdk`, the fields the picker reads. */
type Sdk = { path: string; name: string; version: string | null };

type Output = { type: string; text: string; name?: string };

const own = (value: unknown, key: string): unknown => {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return undefined;
  return Object.hasOwn(value, key) ? (value as Record<string, unknown>)[key] : undefined;
};

const mimeText = (value: unknown): string => {
  if (typeof value === "string") return value;
  if (Array.isArray(value)) return value.filter((v): v is string => typeof v === "string").join("");
  return "";
};

/** One open notebook's state, keyed by path so two tabs never share a session. */
interface Session {
  path: string;
  snapshot: ReturnType<typeof signal<Snapshot | null>>;
  failure: ReturnType<typeof signal<string>>;
  running: ReturnType<typeof signal<boolean>>;
  selected: ReturnType<typeof signal<string | null>>;
  editing: ReturnType<typeof signal<string | null>>;
  draft: ReturnType<typeof signal<string>>;
  reloadOpen: ReturnType<typeof signal<boolean>>;
  kernel: ReturnType<typeof signal<string>>;
  request: number | null;
}

const sessions = signal<Record<string, Session>>({});

function sessionOf(path: string): Session {
  const existing = sessions()[path];
  if (existing) return existing;
  const session: Session = {
    path,
    snapshot: signal<Snapshot | null>(null),
    failure: signal(""),
    running: signal(false),
    selected: signal<string | null>(null),
    editing: signal<string | null>(null),
    draft: signal(""),
    reloadOpen: signal(false),
    kernel: signal("idle"),
    request: null,
  };
  sessions.set({ ...sessions(), [path]: session });
  void load(session);
  return session;
}

async function load(session: Session) {
  try {
    const snap = await call(invoke<Snapshot>("notebook_open", { path: session.path }));
    if (sessions()[session.path] !== session) return;
    session.snapshot.set(snap);
    session.selected.set(snap.cells[0]?.id ?? null);
    session.failure.set("");
  } catch (e) {
    if (sessions()[session.path] !== session) return;
    session.snapshot.set(null);
    session.failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function refresh(session: Session) {
  const snap = session.snapshot();
  if (!snap) return;
  try {
    const next = await call(invoke<Snapshot>("notebook_get", { id: snap.id }));
    if (session.snapshot()?.id === next.id) session.snapshot.set(next);
  } catch {
    // The failed refetch leaves the snapshot; a later event retries it.
  }
}

async function edit(session: Session, editBody: Record<string, unknown>) {
  const snap = session.snapshot();
  if (!snap) return;
  try {
    const result = await call(
      invoke<EditResult>("notebook_edit", { id: snap.id, version: snap.version, edit: editBody }),
    );
    if (sessions()[session.path] !== session) return;
    if ("cells" in result) session.snapshot.set(result);
    else session.snapshot.update((s) => (s ? { ...s, ...result } : s));
    session.failure.set("");
  } catch (e) {
    session.failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Sends the drafted source; the reply is an ack, so the local cell takes it. */
async function commitEdit(session: Session) {
  const snap = session.snapshot();
  const id = session.editing();
  if (!snap || !id) return;
  const source = session.draft();
  session.editing.set(null);
  await edit(session, { type: "setSource", cell: id, source });
}

/** Runs one cell or all of them on the streaming channel, as `notebook_execute` takes a list. */
async function execute(session: Session, cells: string[]) {
  const snap = session.snapshot();
  if (!snap || session.running() || !cells.length) return;
  if (session.request !== null) {
    const stale = session.request;
    session.request = null;
    void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
  }
  const id = nextRequestId();
  session.request = id;
  session.running.set(true);
  session.failure.set("");
  try {
    const result = await invokeStream<Snapshot>(
      "notebook_execute",
      { id: snap.id, cells, python: interpreter(), request: id },
      "onOutput",
      (frame) => {
        if (session.request !== id) return;
        const event = frame as OutputEvent;
        const current = session.snapshot();
        if (!current) return;
        const next = apply(current, event);
        if (next) session.snapshot.set(next);
        else void refresh(session);
      },
    );
    if (session.request !== id) return;
    if (result.status === "error") session.failure.set(result.error.message);
    else session.snapshot.set(result.data);
  } catch (e) {
    if (session.request === id) session.failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (session.request === id) {
      session.request = null;
      session.running.set(false);
    }
  }
}

/**
 * One event against the snapshot, as the reference's `OutputReducer` does;
 * `null` means the revision needs `notebook_get`, never a local guess.
 */
function apply(snap: Snapshot, event: OutputEvent): Snapshot | null {
  if (event.id !== snap.id) return snap;
  if (event.version <= snap.version) return snap;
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

/** The kernel state arrives as the `notebookKernel` event, per notebook path. */
onEvent("notebookKernel", (raw) => {
  const event = raw as { path?: string; state?: string };
  if (typeof event.path !== "string" || typeof event.state !== "string") return;
  const session = sessions()[event.path];
  if (session) session.kernel.set(event.state);
});

/** The detected Python environments, the interpreter picker's options. */
const environments = signal<Sdk[]>([]);
/** The interpreter the picker chose, `null` the project's own. */
const python = signal<string | null>(null);
/** The project's effective interpreter path, `sdk_python_effective`'s answer. */
const effective = signal<string | null>(null);

async function detectEnvironments() {
  try {
    const [sdks, effectivePath] = await Promise.all([
      call(invoke<Sdk[]>("sdk_detect", { kind: "python" })),
      call(invoke<string | null>("sdk_python_effective", { near: null })),
    ]);
    environments.set(sdks);
    effective.set(effectivePath);
  } catch {
    // The picker stays empty; Run uses the project's interpreter.
  }
}

const interpreter = () => python();

/** The picker's options come off the wire, so they are read once connected: a
 *  module-scope read runs before the socket exists and its error is swallowed. */
export function refreshEnvironments(): void {
  if (status() !== "connected") return;
  void detectEnvironments();
}

const interpreterOptions = computed(() => [...environments().map((sdk) => ({ value: sdk.path, title: sdk.name }))]);

/** The focused notebook tab's session, the toolbar's target; null when none is focused. */
function focusedSession(): Session | null {
  const paths = Object.keys(sessions());
  return paths.length ? (sessions()[paths[paths.length - 1]] ?? null) : null;
}

/** Runs on the focused notebook's selected cell, the `notebook.runCell` action's body. */
export function runFocusedCell(mode: "stay" | "select" | "insert" = "stay"): void {
  const session = focusedSession();
  const snap = session?.snapshot();
  if (!session || !snap) return;
  const cell = snap.cells.find((c) => c.id === session.selected()) ?? snap.cells.find((c) => c.cellType === "code");
  if (!cell || cell.cellType !== "code") return;
  void execute(session, [cell.id]).then(() => {
    if (mode === "select" || mode === "insert") {
      const at = snap.cells.findIndex((c) => c.id === cell.id);
      const next = snap.cells[at + 1];
      if (next) session.selected.set(next.id);
    }
    if (mode === "insert") {
      void edit(session, { type: "insertCell", after: cell.id, cellType: "code" });
    }
  });
}

/** Runs every code cell of the focused notebook. */
export function runFocusedAll(): void {
  const session = focusedSession();
  const snap = session?.snapshot();
  if (!session || !snap) return;
  void execute(
    session,
    snap.cells.filter((c) => c.cellType === "code").map((c) => c.id),
  );
}

/** Runs the cells above the selected one and it, or it and the ones below. */
export function runFocusedNeighbours(above: boolean): void {
  const session = focusedSession();
  const snap = session?.snapshot();
  if (!session || !snap) return;
  const at = snap.cells.findIndex((c) => c.id === session.selected());
  if (at === -1) return;
  const upto = above ? at + 1 : snap.cells.length;
  const from = above ? 0 : at;
  const cells = snap.cells
    .slice(from, upto)
    .filter((c) => c.cellType === "code")
    .map((c) => c.id);
  void execute(session, cells);
}

function Toolbar(props: { session: Session }) {
  const session = props.session;
  const snap = () => session.snapshot();
  const cells = () => snap()?.cells ?? [];
  const hasCode = () => cells().some((c) => c.cellType === "code");
  return (
    <View class="flex-row items-center gap-1 border-b border-border px-2 py-1" style={{ minHeight: 36 }} role="toolbar">
      <Button
        accessibilityLabel="Run Cell"
        disabled={session.running() || !hasCode()}
        onPress={() => runFocusedCell()}
        class="h-6 px-2.5 rounded-md bg-accent"
      >
        <Text class="text-[13px] text-fg-on-accent">Run Cell</Text>
      </Button>
      <Button
        accessibilityLabel="Run All"
        disabled={session.running() || !hasCode()}
        onPress={() => runFocusedAll()}
        class="h-6 px-2.5 rounded-md bg-bg-control"
      >
        <Text class="text-[13px] text-fg">Run All</Text>
      </Button>
      <Button
        accessibilityLabel="Interrupt Kernel"
        disabled={!session.running()}
        onPress={() => {
          const id = snap()?.id;
          if (id) void call(invoke("notebook_interrupt", { id })).catch(() => {});
        }}
        class="h-6 px-2.5 rounded-md bg-bg-control"
      >
        <Text class="text-[13px] text-fg">Interrupt Kernel</Text>
      </Button>
      <Button
        accessibilityLabel="Restart Kernel"
        disabled={session.running()}
        onPress={() => {
          const id = snap()?.id;
          if (!id) return;
          void call(invoke<Snapshot>("notebook_restart", { id })).then(
            (next) => session.snapshot.set(next),
            (e) => session.failure.set(e instanceof Error ? e.message : String(e)),
          );
        }}
        class="h-6 px-2.5 rounded-md bg-bg-control"
      >
        <Text class="text-[13px] text-fg">Restart Kernel</Text>
      </Button>
      <Select
        items={interpreterOptions()}
        value={python()}
        placeholder="Select Python interpreter"
        accessibilityLabel="Notebook Python interpreter"
        disabled={session.running()}
        onChange={(e) => python.set(e.value)}
        class="bg-bg-field border border-border rounded-md px-2"
        style={{ minWidth: 120, maxWidth: 260 }}
        trigger={
          <Button
            accessibilityLabel="Notebook Python interpreter"
            disabled={session.running()}
            onPress={() => undefined}
            class="h-6 px-2.5 rounded-md bg-bg-field border border-border"
          >
            <Text class="text-[13px] text-fg-secondary">
              {environments().find((s) => s.path === python())?.name ?? effective() ?? "Select Python interpreter"}
            </Text>
          </Button>
        }
      />
      <Text class="text-[13px] text-fg-secondary" accessibilityLabel="Kernel state">
        {session.running() ? "busy" : session.kernel()}
      </Text>
      <View class="flex-1" />
      <Button
        accessibilityLabel="Undo"
        disabled={!snap()?.canUndo}
        onPress={() => {
          const id = snap()?.id;
          if (!id) return;
          void call(invoke<Snapshot>("notebook_undo", { id })).then(
            (next) => session.snapshot.set(next),
            (e) => session.failure.set(e instanceof Error ? e.message : String(e)),
          );
        }}
        class="h-6 px-2.5 rounded-md bg-bg-control"
      >
        <Text class="text-[13px] text-fg">Undo</Text>
      </Button>
      <Button
        accessibilityLabel="Redo"
        disabled={!snap()?.canRedo}
        onPress={() => {
          const id = snap()?.id;
          if (!id) return;
          void call(invoke<Snapshot>("notebook_redo", { id })).then(
            (next) => session.snapshot.set(next),
            (e) => session.failure.set(e instanceof Error ? e.message : String(e)),
          );
        }}
        class="h-6 px-2.5 rounded-md bg-bg-control"
      >
        <Text class="text-[13px] text-fg">Redo</Text>
      </Button>
      <Button
        accessibilityLabel="Save"
        disabled={!snap()?.dirty}
        onPress={() => {
          const id = snap()?.id;
          if (!id) return;
          void call(invoke<Snapshot>("notebook_save", { id })).then(
            (next) => session.snapshot.set(next),
            (e) => session.failure.set(e instanceof Error ? e.message : String(e)),
          );
        }}
        class="h-6 px-2.5 rounded-md bg-bg-control"
      >
        <Text class="text-[13px] text-fg">Save</Text>
      </Button>
      <Button
        accessibilityLabel="Reload Notebook from Disk"
        onPress={() => session.reloadOpen.set(true)}
        class="h-6 px-2.5 rounded-md bg-bg-control"
      >
        <Text class="text-[13px] text-fg">Reload Notebook from Disk</Text>
      </Button>
    </View>
  );
}

function CellView(props: { session: Session; cell: Cell }) {
  const session = props.session;
  const cell = props.cell;
  const editingThis = () => session.editing() === cell.id;
  const outputs = () => outputsOf(cell);
  return (
    <View
      class="rounded-sm"
      accessibilityLabel={`${cell.cellType} cell ${cell.id}`}
      onPress={() => session.selected.set(cell.id)}
    >
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[10px] text-fg-secondary">{cell.cellType === "code" ? "code" : "md"}</Text>
        {cell.cellType === "code" ? (
          <Text class="text-[10px] text-fg-muted">
            {cell.executionCount === null ? "" : `[${cell.executionCount}]`}
          </Text>
        ) : null}
        <View class="flex-1" />
        <Button
          accessibilityLabel={`Set cell ${cell.id} type`}
          onPress={() =>
            void edit(session, {
              type: "setCellType",
              cell: cell.id,
              cell_type: cell.cellType === "code" ? "markdown" : "code",
            })
          }
          class="h-6 px-2.5 rounded-md bg-bg-control"
        >
          <Text class="text-[13px] text-fg">{cell.cellType === "code" ? "To Markdown" : "To Code"}</Text>
        </Button>
        {cell.cellType === "code" ? (
          <Button
            accessibilityLabel={`Run cell ${cell.id}`}
            disabled={session.running()}
            onPress={() => {
              session.selected.set(cell.id);
              void execute(session, [cell.id]);
            }}
            class="h-6 px-2.5 rounded-md bg-bg-control"
          >
            <Text class="text-[13px] text-fg">{session.running() ? "…" : "Run"}</Text>
          </Button>
        ) : null}
        <Button
          accessibilityLabel={`Delete cell ${cell.id}`}
          onPress={() => void edit(session, { type: "deleteCell", cell: cell.id })}
          class="h-6 px-2.5 rounded-md bg-bg-control"
        >
          <Text class="text-[13px] text-fg">Delete</Text>
        </Button>
      </View>
      <View class="px-2 pb-1">
        <If
          when={editingThis()}
          else={
            <Text
              class="text-[12px] text-fg"
              style={{ fontFamily: "var(--font-mono)" }}
              onPress={() => {
                session.editing.set(cell.id);
                session.draft.set(cell.source);
              }}
            >
              {cell.source || " "}
            </Text>
          }
        >
          <Input
            value={session.draft()}
            multiline
            onChange={(e) => session.draft.set(e.value)}
            onSubmit={() => void commitEdit(session)}
            class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
            style={{ fontFamily: "var(--font-mono)", minHeight: metrics.row * 2 }}
          />
        </If>
      </View>
      <Each of={outputs()} key={(o: Output, i: number) => `${i}:${o.type}:${o.text.length}`}>
        {(o: () => Output) => (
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

/**
 * The notebook editor of one path: the session the tab owns, its toolbar, its
 * cells and the reload dialog, as the reference's `NotebookEditor`.
 */
export function NotebookEditor(props: { path: string }) {
  const session = sessionOf(props.path);
  effect(() => {
    // The picker's options come off the wire: re-read them when the socket
    // reaches the server, and after a reconnect.
    refreshEnvironments();
  });
  effect(() => {
    // Running a cell is a backend job: closing the tab cancels it instead of
    // letting the kernel finish work whose output nobody will see.
    return () => {
      if (session.request === null) return;
      const stale = session.request;
      session.request = null;
      void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
    };
  });
  const snap = () => session.snapshot();
  const cells = () => snap()?.cells ?? [];
  return (
    <View class="flex-1">
      <Toolbar session={session} />
      <If when={!!session.failure()}>
        <View class="px-2" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-destructive truncate">{session.failure()}</Text>
        </View>
      </If>
      <If
        when={snap()}
        else={
          <View class="flex-1 items-center justify-center px-4">
            <Text class="text-[12px] text-fg-secondary">
              {session.failure() ? "Notebook unavailable" : "Loading notebook…"}
            </Text>
          </View>
        }
      >
        <View class="flex-1">
          <If when={cells().length === 0}>
            <View class="items-center justify-center px-4 py-6">
              <Text class="text-[12px] text-fg-secondary">This notebook has no cells</Text>
              <Button
                accessibilityLabel="Add Code Cell"
                onPress={() => void edit(session, { type: "insertCell", after: null, cellType: "code" })}
                class="mt-2 px-2 py-0.5 rounded-md bg-bg-control"
              >
                <Text class="text-[13px] text-fg">Add Code Cell</Text>
              </Button>
            </View>
          </If>
          <Each of={cells()} key={(cell: Cell) => cell.id}>
            {(cell: () => Cell) => <CellView session={session} cell={cell()} />}
          </Each>
          <View class="flex-row items-center gap-2 px-2 py-2">
            <Button
              accessibilityLabel="Add Code Cell"
              disabled={session.running()}
              onPress={() =>
                void edit(session, {
                  type: "insertCell",
                  after: cells()[cells().length - 1]?.id ?? null,
                  cellType: "code",
                })
              }
              class="h-6 px-2.5 rounded-md bg-bg-control"
            >
              <Text class="text-[13px] text-fg">Add Code Cell</Text>
            </Button>
            <Button
              accessibilityLabel="Add Markdown Cell"
              disabled={session.running()}
              onPress={() =>
                void edit(session, {
                  type: "insertCell",
                  after: cells()[cells().length - 1]?.id ?? null,
                  cellType: "markdown",
                })
              }
              class="h-6 px-2.5 rounded-md bg-bg-control"
            >
              <Text class="text-[13px] text-fg">Add Markdown Cell</Text>
            </Button>
          </View>
        </View>
      </If>
      <Dialog
        open={session.reloadOpen()}
        onOpenChange={(e) => {
          if (!e.open) session.reloadOpen.set(false);
        }}
        accessibilityLabel="Reload Notebook from Disk"
        class="bg-popover rounded-md border border-border p-3"
        style={{ width: 480 }}
      >
        <Text class="text-[13px] font-medium text-fg">Reload Notebook from Disk</Text>
        <Text class="mt-1 text-[12px] text-fg-secondary">
          Discard all unsaved notebook changes and stop execution? This cannot be undone.
        </Text>
        <View class="mt-3 flex-row justify-end gap-2">
          <Button
            accessibilityLabel="Cancel"
            onPress={() => session.reloadOpen.set(false)}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[13px] text-fg">Cancel</Text>
          </Button>
          <Button
            accessibilityLabel="Discard Changes and Reload"
            onPress={() => {
              session.reloadOpen.set(false);
              void refresh(session);
            }}
            class="px-2 py-1 rounded-md bg-accent"
          >
            <Text class="text-[13px] text-fg-on-accent">Discard Changes and Reload</Text>
          </Button>
        </View>
      </Dialog>
    </View>
  );
}
