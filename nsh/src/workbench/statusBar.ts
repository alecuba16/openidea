/**
 * The status bar, as a registry of items rather than two strings.
 *
 * The reference's bar is 71 registered items (VCS branch, run configuration,
 * cursor position, encoding, line ending, inspections, memory, profile, zoom and
 * so on), each contributed by the feature that owns it. This is the same model
 * with the items this port can actually fill: a member declares its alignment
 * and priority, the bar sorts and draws them, and the workbench's two original
 * labels stay as items so nothing regresses while more land.
 *
 * An item returns text and an optional action id; pressing it runs that action
 * through the registry, which is how the reference's clickable widgets behave.
 */
import { computed, effect, signal } from "nsh";
import { registerAction, runAction } from "../platform/actions";
import { call, invoke, onEvent } from "../platform/ipc";
import type { IndentInfo } from "../editor/tabs";
import { focusedIndex, openDocuments } from "../editor/tabs";
import type { OutlineItem } from "../panels/structureView";
import { projectRoot } from "../panels/projectRoot";
import { navigationBarPosition } from "./navigationBar";
import { showContextMenu } from "../ui/contextMenu";

export type StatusAlign = "left" | "right";

export type StatusItem = {
  id: string;
  align: StatusAlign;
  /** Higher is further from the centre, as the reference orders its bar. */
  priority: number;
  /** What the item shows; an empty string hides it, as a widget with nothing to say does. */
  text: () => string;
  /** Tooltip, when the item has more to say than it shows. */
  hint?: () => string;
  /** Action to run when pressed. */
  action?: string;
  /**
   * A press that needs the click's own position, as an anchored menu does:
   * the reference's line-ending, encoding and indent items open pickers at
   * the item. Used instead of `action` when an item needs the anchor.
   */
  onPress?: (at: { x: number; y: number }) => void;
  /** Icon asset id from `icons.ts`, tinted like the stripe. */
  icon?: string;
};

const items = signal<readonly StatusItem[]>([
  // The two the shell already showed, kept first so the bar never looks emptier
  // than before this registry existed.
  { id: "workbench.branch", align: "left", priority: 10, text: () => branch(), icon: "branch" },
  // The editor's position, as IDEA shows it: line:column, with the selection's
  // size when there is one. 1-based for the user, 0-based on the wire.
  {
    id: "editor.position",
    align: "right",
    priority: 40,
    text: () => {
      const at = caret();
      if (!at) return "";
      const place = `${at.line + 1}:${at.col + 1}`;
      if (!at.selected) return place;
      const breaks = at.breaks ? `, ${at.breaks} line break${at.breaks > 1 ? "s" : ""}` : "";
      return `${place} (${at.selected} chars${breaks})`;
    },
  },
  // The reference's LineEndingStatus opens a picker anchored at the item
  // (`StatusItems.tsx:588-612`); the shell carries the three separator actions
  // (`actions/shell.ts` file.lineSeparators.*), so the picker runs them.
  {
    id: "editor.lineEnding",
    align: "right",
    priority: 30,
    text: () => eolLabel(),
    hint: () => "Line Separator",
    onPress: (at) => void lineEndingPicker(at),
  },
  {
    id: "editor.encoding",
    align: "right",
    priority: 20,
    text: () => encodingLabel(),
    hint: () => "File Encoding",
    onPress: (at) => void encodingPicker(at),
  },
  // The file's indentation, as the reference's IndentStatus labels it. The
  // wire has no indent write (crates/ide-host/src/ops/doc/commands.rs has no
  // such command; `doc_commands` lists only bom, encoding and line ending,
  // lines 350-368), so the item stays text, the reference's `setIndent`
  // being a local model override there (document.ts:848).
  {
    id: "editor.indent",
    align: "right",
    priority: 50,
    text: () => indentLabel(),
    hint: () => "Indentation",
  },
  // The reference's ReadOnlyStatus is a lock widget that toggles the writable
  // bit; the toggle is out of scope here, so this is the attribute as text.
  {
    id: "editor.readOnly",
    align: "right",
    priority: 55,
    text: () => (readOnly() ? "Read-only" : ""),
    hint: () => "Read-only Attribute",
  },
  { id: "workbench.info", align: "right", priority: 0, text: () => info(), icon: "info" },
  // The reference's Navigation Bar item: the focused file, then the symbols
  // around the caret. It speaks only while the position puts the chain here.
  {
    id: "editor.breadcrumbs",
    align: "left",
    priority: 5,
    text: () => (navigationBarPosition() === "statusBar" ? breadcrumbs() : ""),
    hint: () => "Navigation Bar",
  },
  // The reference's ServerStatus ("Language Services"): what `lsp_servers`
  // answers, worded as its `serversSummary`. No popover for the full list
  // here, so the hint carries it.
  {
    id: "code-insight.servers",
    align: "right",
    priority: 25,
    text: () => serversLabel(),
    hint: () => serversHint(),
  },
  // The reference's TaskStatus: the task the backend's `Task` events report.
  // No popup of all tasks here; the item hides when none is running.
  {
    id: "workbench.tasks",
    align: "right",
    priority: 0,
    text: () => tasksLabel(),
    hint: () => {
      const current = task();
      if (!current) return "";
      return current.cancellable ? "Cancel the background task" : "Background tasks";
    },
    action: "workbench.cancelTask",
  },
]);

/** The open document's line ending, encoding and indentation, and its read-only attribute, set by the editor when it opens one. */
const lineEnding = signal("");
const encoding = signal("");
const hasBom = signal(false);
const indent = signal<IndentInfo | null>(null);
const readOnly = signal(false);

export function setStatusDocument(
  document: {
    lineEnding?: string;
    encoding?: string;
    hasBom?: boolean;
    indent?: IndentInfo | null;
    readOnly?: boolean;
  } | null,
) {
  lineEnding.set(document?.lineEnding ?? "");
  encoding.set(document?.encoding ?? "");
  hasBom.set(document?.hasBom ?? false);
  indent.set(document?.indent ?? null);
  readOnly.set(document?.readOnly ?? false);
}

/** The reference's LineEndingStatus labels for the wire's serialized values. */
const EOL_LABEL: Record<string, string> = { lf: "LF", crLf: "CRLF", cr: "CR" };

/** The label the reference's LineEndingStatus shows; a value it does not map goes through as it is. */
function eolLabel() {
  const value = lineEnding();
  return value ? (EOL_LABEL[value] ?? value) : "";
}

/**
 * The reference's Line Separator menu (`StatusItems.tsx:582-586`): its own
 * labels, the current one checked, each entry running that separator's action.
 */
const EOL_CHOICES: Array<{ id: "crLf" | "lf" | "cr"; label: string; action: string }> = [
  { id: "crLf", label: "Windows (\\r\\n)", action: "file.lineSeparators.crLf" },
  { id: "lf", label: "Unix and macOS (\\n)", action: "file.lineSeparators.lf" },
  { id: "cr", label: "Classic Mac OS (\\r)", action: "file.lineSeparators.cr" },
];

/** Opens the Line Separator picker at the item, as the reference's menu does. */
async function lineEndingPicker(at: { x: number; y: number }) {
  const current = lineEnding();
  const picked = await showContextMenu({
    x: at.x,
    y: at.y,
    items: EOL_CHOICES.map((choice) => ({
      value: choice.action,
      label: choice.label,
      checked: current === choice.id,
    })),
  });
  if (picked) await runAction(picked);
}

/** The label the reference's IndentStatus shows: "4 spaces", or "Tab (2)". */
function indentLabel() {
  const at = indent();
  if (!at) return "";
  return at.style === "space" ? `${at.size} ${at.size === 1 ? "space" : "spaces"}` : `Tab (${at.size})`;
}

/**
 * The reference's ENCODING_CHOICES (`src/platform/editorSettings.ts:559-571`):
 * the WHATWG label the wire takes and the display name the picker shows.
 */
const ENCODINGS: Array<{ value: string; label: string }> = [
  { value: "utf-8", label: "UTF-8" },
  { value: "utf-16le", label: "UTF-16LE" },
  { value: "utf-16be", label: "UTF-16BE" },
  { value: "gbk", label: "GBK" },
  { value: "gb18030", label: "GB18030" },
  { value: "big5", label: "Big5" },
  { value: "shift_jis", label: "Shift_JIS" },
  { value: "euc-kr", label: "EUC-KR" },
  { value: "windows-1252", label: "windows-1252" },
  { value: "iso-8859-1", label: "ISO-8859-1" },
  { value: "iso-8859-15", label: "ISO-8859-15" },
  { value: "koi8-r", label: "KOI8-R" },
];

/**
 * The item's label, as the reference's EncodingPicker builds it: the choice's
 * display name, then " BOM" when the buffer carries one (`StatusItems.tsx:671,709`).
 */
function encodingLabel() {
  const value = encoding();
  if (!value) return "";
  const label = ENCODINGS.find((c) => c.value === value.toLowerCase())?.label ?? value;
  return hasBom() ? `${label} BOM` : label;
}

/**
 * Opens the encoding picker at the item: the reference's twelve choices with
 * the current one checked, then its "Add/Remove UTF-8 BOM" command
 * (`StatusItems.tsx:729-741`) while the buffer is UTF-8, as the wire's
 * `doc_set_bom` answers it.
 */
async function encodingPicker(at: { x: number; y: number }) {
  const current = encoding().toLowerCase();
  const picked = await showContextMenu({
    x: at.x,
    y: at.y,
    items: [
      ...ENCODINGS.map((choice) => ({
        value: `encoding:${choice.value}` as const,
        label: choice.label,
        checked: choice.value === current,
      })),
      { kind: "separator" as const },
      {
        value: "bom" as const,
        label: hasBom() ? "Remove UTF-8 BOM" : "Add UTF-8 BOM",
        disabled: current !== "utf-8" || readOnly(),
      },
    ],
  });
  if (picked === "bom") {
    await runAction("file.toggleUtf8Bom");
    return;
  }
  if (picked?.startsWith("encoding:")) await runAction("file.setEncoding", picked.slice("encoding:".length));
}

const branch = signal("");
const info = signal("");

/**
 * The caret and selection the editor reports, for the position widget.
 * Exported read-only for panels that follow the caret, like the structure
 * view's Autoscroll from Source.
 */
export const caret = signal<{ line: number; col: number; selected: number; breaks?: number } | null>(null);

/** The chain of crumbs the last outline answer resolved, outermost first. */
const crumbs = signal<string[]>([]);

/**
 * The Navigation Bar item: the focused file, then the outline's chain around
 * the caret, falling back to the file name, as the reference's first crumb
 * does. A page or viewer tab has no file and no buffer, so it says nothing.
 * Exported because the top row draws the same chain when the position moves
 * it out of the status bar.
 */
export function breadcrumbs() {
  const doc = openDocuments()[focusedIndex()];
  if (!doc || doc.page || doc.viewer) return "";
  return [fileName(doc.path), ...crumbs()].filter(Boolean).join(" › ");
}

// Each caret or tab move asks the outline for the chain around it, as the
// reference's bar does. The stale-answer check drops a slow reply for a tab
// the user already left.
effect(() => {
  const doc = openDocuments()[focusedIndex()];
  const at = caret();
  crumbs.set([]);
  if (!doc || doc.page || doc.viewer || !at) return;
  void (async () => {
    let outline: OutlineItem[] = [];
    try {
      outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
    } catch {
      // A backend error or a closed project hides the chain, never an error string.
      outline = [];
    }
    if (openDocuments()[focusedIndex()]?.id !== doc.id) return;
    // An answer that is not a list (a null the wire can send) hides the chain.
    crumbs.set(Array.isArray(outline) ? chainNames(outline, at.line, at.col) : []);
  })();
});

/** The outermost-first names enclosing `line:col`, as the reference's outline chain builds it. */
function chainNames(items: readonly OutlineItem[], line: number, col: number): string[] {
  const before = (a: { line: number; col: number }, b: { line: number; col: number }) =>
    a.line < b.line || (a.line === b.line && a.col <= b.col);
  const pos = { line, col };
  const out: string[] = [];
  let level: readonly OutlineItem[] = items;
  for (;;) {
    const hit = level.find((i) => before(i.range.start, pos) && before(pos, i.range.end));
    if (!hit) return out;
    out.push(hit.name.split("(")[0]!.trim());
    level = hit.children;
  }
}

/** The focused file's name, as the reference's first crumb is. */
const fileName = (path: string) => path.split("/").pop() ?? path;

/** Set by the editor as its selection moves; `selected` is UTF-16 units, `breaks` the line breaks in it. */
export function setCaret(at: { line: number; col: number; selected: number; breaks?: number } | null) {
  caret.set(at);
}

/** Sets the left-hand project/branch text, which the workbench owns. */
export function setStatusBranch(value: string) {
  branch.set(value);
}

/** Sets the right-hand connection text, which the workbench owns. */
export function setStatusInfo(value: string) {
  info.set(value);
}

/** The running task the backend's `Task` events report, or null when none is. */
const task = signal<{ id: number; title: string; fraction: number | null; cancellable: boolean } | null>(null);

/** The label the TaskStatus words: the title, then the fraction when there is one. */
function tasksLabel() {
  const current = task();
  if (!current) return "";
  return current.fraction === null ? current.title : `${current.title} ${Math.round(current.fraction * 100)}%`;
}

// Pressing the item stops the task, as the reference's widget does; the backend
// answers whether it stopped, and the next `Task` event says the rest.
registerAction({
  id: "workbench.cancelTask",
  title: "Cancel Background Task",
  run: () => {
    const current = task();
    if (!current?.cancellable) return;
    void call(invoke("cancel_task", { id: current.id })).catch(() => {
      // A task that ended between the event and the press needs no report.
    });
  },
});

/**
 * The backend's `Task` events, as the wire's `#[serde(tag = "type")]` names
 * them (`IdeEvent::Task`); `done` drops the task, so the item empties.
 */
function onTaskEvent(raw: unknown) {
  const e = raw as { id: number; title: string; fraction: number | null; done: boolean; cancellable: boolean };
  task.set(e.done ? null : { id: e.id, title: e.title, fraction: e.fraction, cancellable: e.cancellable });
}

/** The server list `lsp_servers` answered, as the reference's `ServerEntry` map holds it. */
const servers = signal<readonly ServerSummary[]>([]);

/**
 * The servers item's label, worded as the reference's `serversSummary`: one
 * name, or the first with how many more; `+N` because the hint names them all.
 */
function serversLabel() {
  const list = servers();
  if (!list.length) return "";
  return list.length === 1 ? list[0]!.name : `${list[0]!.name} +${list.length - 1}`;
}

/** The whole list, named, as the popover the port leaves out would show. */
function serversHint() {
  const list = servers();
  return list.length ? list.map((s) => s.name).join(", ") : "";
}

/** A `lsp_servers` answer, as the reference's summary filters it (stopped left out). */
function summarize(list: readonly ServerInfo[]): ServerSummary[] {
  const active = list.filter((s) => s.status !== "stopped");
  return [...new Set((active.length ? active : list).map((s) => s.label ?? s.name))].map((name) => ({ name }));
}

/**
 * Refreshes the servers whenever a project is open, as the reference does on
 * its `languageServer` events; this shell does not consume those events yet,
 * so the project's own events (`vcsChanged` among them) carry the refresh.
 */
function refreshServers() {
  void (async () => {
    let list: ServerInfo[] = [];
    try {
      list = await call(invoke<ServerInfo[]>("lsp_servers"));
    } catch {
      // A failed command or a closed project hides the item, never an error string.
      list = [];
    }
    servers.set(summarize(list));
  })();
}

// Opening a project answers the servers question; closing one empties it.
effect(() => {
  if (projectRoot()) refreshServers();
  else servers.set([]);
});

// Server state events are not consumed here yet, so the events that follow a
// project's life carry the refresh instead.
for (const type of ["languageServer", "languageServerRemoved", "projectRootsChanged", "indexState"])
  onEvent(type, () => {
    if (projectRoot()) refreshServers();
  });

/** A `lsp_servers` answer, as the wire's `ServerInfo` (camelCase) shapes it. */
type ServerInfo = { id: number; name: string; label: string | null; status: string };

/** What the servers item shows: one label per server, deduplicated as the reference's summary does. */
type ServerSummary = { name: string };

/** Adds an item; the returned disposer removes it, as the other registries do. */
export function addStatusItem(item: StatusItem): () => void {
  items.update((list) => [...list, item]);
  return () => items.update((list) => list.filter((entry) => entry.id !== item.id));
}

/** Replaces an item in place, for a feature that learns something new about its own. */
export function updateStatusItem(id: string, patch: Partial<Omit<StatusItem, "id">>) {
  items.update((list) => list.map((entry) => (entry.id === id ? { ...entry, ...patch } : entry)));
}

/** The items of one side, outermost last, as the reference draws them. */
export function statusItems(align: StatusAlign) {
  return computed(() =>
    items()
      .filter((item) => item.align === align)
      .sort((a, b) => a.priority - b.priority),
  );
}

/** What one item shows right now, or "" when it has nothing to say. */
export function statusText(item: StatusItem): string {
  try {
    return item.text() ?? "";
  } catch {
    // A feature whose backend went away must not take the bar down with it.
    return "";
  }
}

/**
 * Pressing an item runs its action, as a clickable widget does; an item that
 * anchors a picker gets the press's position instead.
 */
export function pressStatusItem(item: StatusItem, at?: { x: number; y: number }) {
  if (item.onPress) {
    if (at) item.onPress(at);
    return;
  }
  if (item.action) void runAction(item.action);
}

// The tasks item listens for the backend's `Task` events for the module's life.
onEvent("task", onTaskEvent);

export type { StatusItem as StatusItemType };
