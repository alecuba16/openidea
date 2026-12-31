/**
 * The Jupyter Variables tool window: the kernel variables of the notebook the
 * editor follows, ported from `src/features/notebook/VariablesView.tsx`.
 *
 * The follow rule is the reference's: a focused `.ipynb` tab names the notebook,
 * and a focused non-notebook tab (or none) keeps the last followed one, as its
 * `notebookSession` keeps the session active last. Before anything has ever
 * been followed this shell shows the project's `.ipynb` files to pick from, a
 * list the reference does not have (it shows "No notebook open" until a
 * notebook session exists, and offers no manual pick at all); the list is the
 * shell's stand-in for the session store it does not track, and opening one is
 * the same `notebook_open` join the follow uses. The backend shares one live
 * document per file (joining this window to an already open one, kernel
 * included), and `notebook_variables` answers from its kernel: `null` means
 * none is running, which the reference shows the same way. A list that settles
 * when the kernel reaches `idle` re-reads it, as the reference does on each
 * finished run; a busy kernel keeps the last list, and `unavailable` (the
 * backend's "notebook is running") is retried, not an error.
 *
 * Not ported, deliberately rather than faked: per-tab session tracking (a
 * second notebook tab's own session and kernel lifecycle; `notebook_open`
 * joins the shared live document instead), saved Jupyter servers
 * (`jupyter_servers` / `jupyter_server_add` / `jupyter_server_remove`, the
 * Connect dialog), and closing the notebook here (`notebook_close` would drop
 * the document the Notebook panel shares).
 */
import { cleanup, computed, effect, signal, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke, onEvent } from "../platform/ipc";
import { focusedDocument } from "../editor/tabs";
import { projectRoot } from "./project";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

/** What `fs_read_dir` returns, matching `bindings.ts`' `FileEntry`. */
type FileEntry = {
  name: string;
  path: string;
  kind: "file" | "dir" | "symlink";
  ignored: boolean;
  excluded: boolean;
  hidden: boolean;
};

/** `bindings.ts`' `NotebookSnapshot`; only the id matters to this panel. */
type Snapshot = { id: string; path: string; version: number; cells: unknown[] };

/** `bindings.ts`' `NotebookVariable`. */
type Variable = { name: string; type: string; value: string };

/**
 * The notebook the focus names, as the reference's `notebookSession` picks its
 * session: a focused `.ipynb` tab wins, whatever else was followed before,
 * and any other focus keeps `last`, the session active last there. `null` is
 * "nothing to follow", not a command to drop the follow.
 */
export function followedNotebook(focused: string | null, last: string | null): string | null {
  if (focused && /\.ipynb$/i.test(focused)) return focused;
  return last;
}

/** A notebook this panel opened, with the last list its kernel answered. */
type Loaded = { id: string; rows: Variable[] | null };

const notebooks = signal<string[]>([]);
const listing = signal(false);
const open = signal<Snapshot | null>(null);
const loaded = signal<Loaded | null>(null);
const kernelState = signal<string | null>(null);
const failure = signal("");
const busy = signal(false);
/** The last followed path; the keep-last rule's memory, the reference's `sessions` map end. */
const lastFollowed = signal<string | null>(null);

/** The notebook the focus names now, or the last one it named. */
const followed = computed(() => followedNotebook(focusedDocument()?.path ?? null, lastFollowed()));

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The project's `.ipynb` files, as the Notebook panel walks them. */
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
          if (!entry.name.startsWith(".")) await walk(entry.path, depth + 1);
        } else if (/\.ipynb$/i.test(entry.name)) found.push(entry.path);
      }
    };
    await walk(root, 0);
    notebooks.set(found);
  } catch (e) {
    failure.set(msg(e));
  } finally {
    listing.set(false);
  }
}

/** Joins the notebook's live document, kernel included, on the shared window. */
let joining: string | null = null;
async function openNotebook(path: string) {
  // `joining` is the in-flight guard: the follow's own `lastFollowed` write
  // re-runs the effect, and one focus move must be one join, not two.
  if (open()?.path === path || joining === path) return;
  joining = path;
  failure.set("");
  loaded.set(null);
  kernelState.set(null);
  lastFollowed.set(path);
  try {
    open.set(await call(invoke<Snapshot>("notebook_open", { path })));
    // The kernel may already be idle on join (this window opened after a run,
    // or the live document was shared in): no `notebookKernel` event follows,
    // so the reference's settle rule applies here too, read once up front.
    await loadVariables();
  } catch (e) {
    open.set(null);
    failure.set(msg(e));
  } finally {
    if (joining === path) joining = null;
  }
}

// The follow: the focus naming a notebook joins it, as the reference opens its
// session on the same event; a pick from the list is the same join by hand.
effect(() => {
  const path = followed();
  if (path) void openNotebook(path);
});

/** Reads the kernel's variables; `null` answers "no kernel running". */
async function loadVariables() {
  const snap = open();
  if (!snap || busy()) return;
  try {
    const rows = await call(invoke<Variable[] | null>("notebook_variables", { id: snap.id }));
    if (open()?.id === snap.id) loaded.set({ id: snap.id, rows });
  } catch (e) {
    // A busy kernel keeps the last list; the next settled run asks again.
    const kind = e instanceof Error && "kind" in e ? String((e as { kind: string }).kind) : "";
    if (kind !== "unavailable" && kind !== "cancelled" && open()?.id === snap.id) failure.set(msg(e));
  }
}

function VariablesPanel() {
  effect(() => {
    void projectRoot();
    void listNotebooks();
  });
  // The reference reads on mount when its session is settled; the events of a
  // run that finished before this window was opened are already gone, so the
  // mount asks once instead of waiting for the next `notebookKernel` idle.
  effect(() => {
    void loadVariables();
  });
  // The kernel's state arrives as the `notebookKernel` event; `idle` is when
  // the reference re-reads the list after a run, `dead` clears it.
  effect(() => {
    cleanup(
      onEvent("notebookKernel", (event) => {
        const e = event as { id: string; state: string };
        if (open()?.id !== e.id) return;
        kernelState.set(e.state);
        if (e.state === "idle") void loadVariables();
        if (e.state === "dead") loaded.set(null);
      }),
    );
  });

  const rows = () => {
    const snap = open();
    const got = loaded();
    return snap && got && got.id === snap.id ? (got.rows ?? null) : null;
  };

  function NotebookRow(props: { path: string }) {
    const name = () => props.path.split("/").pop() ?? props.path;
    return (
      <View
        class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row }}
        accessibilityState={{ selected: open()?.path === props.path }}
        onPress={() => void openNotebook(props.path)}
      >
        <Text class="flex-1 text-[12px] text-fg truncate" style={{ fontFamily: "var(--font-mono)" }}>
          {name()}
        </Text>
      </View>
    );
  }

  /** The project's notebooks, one row each; opening one joins its live kernel. */
  function NotebookList() {
    return (
      <List
        class="flex-1"
        each={notebooks()}
        keyExtractor={(p) => p}
        empty={
          <View class="flex-1 items-center justify-center px-4">
            <Text class="text-[13px] text-fg-muted text-center">
              {failure() ? failure() : listing() ? "Looking for notebooks…" : "No notebook open"}
            </Text>
          </View>
        }
        accessibilityLabel="Project notebooks"
      >
        {(p) => <NotebookRow path={p()} />}
      </List>
    );
  }

  function EmptyVariables() {
    const text = () =>
      failure()
        ? failure()
        : !open()
          ? "No notebook open"
          : kernelState() === "dead"
            ? "The kernel is not running"
            : rows() === null
              ? "No kernel running"
              : "No variables";
    return (
      <View class="flex-1 items-center justify-center px-4">
        <Text class="text-[13px] text-fg-muted text-center">{text()}</Text>
        {rows() === null && open() && kernelState() !== "dead" && (
          <Text class="text-[13px] text-fg-muted">Run a cell to start the kernel.</Text>
        )}
      </View>
    );
  }

  return (
    <View class="flex-1" accessibilityLabel="Jupyter variables">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel="Refresh Jupyter Variables"
          disabled={!open()}
          onPress={() => void loadVariables()}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg-secondary">Refresh</Text>
        </Button>
        <View class="flex-1" />
      </View>
      <If when={!!open()} else={<NotebookList />}>
        <View class="flex-1">
          <If when={kernelState() === "busy"}>
            <Text class="px-2 text-[11px] text-fg-secondary">The kernel is running…</Text>
          </If>
          <List
            class="flex-1"
            each={rows() ?? []}
            keyExtractor={(v) => v.name}
            empty={<EmptyVariables />}
            accessibilityLabel="Jupyter variables"
          >
            {(v) => (
              <View
                class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
                style={{ height: metrics.row }}
              >
                <Text class="flex-1 text-[13px] text-fg truncate" style={{ fontFamily: "var(--font-mono)" }}>
                  {v().name}
                </Text>
                <Text class="w-16 text-[13px] text-fg-muted truncate">{v().type}</Text>
                <Text class="flex-1 text-[13px] text-fg truncate">{v().value}</Text>
              </View>
            )}
          </List>
        </View>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "jupyterVariables",
  render: () => <VariablesPanel />,
};
