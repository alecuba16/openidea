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
import { computed, signal } from "nsh";
import { runAction } from "../platform/actions";
import type { IndentInfo } from "../editor/tabs";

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
  // The reference's LineEndingStatus opens a picker; this shell has none that
  // changes the separator, so it is text, like the indent item below.
  {
    id: "editor.lineEnding",
    align: "right",
    priority: 30,
    text: () => eolLabel(),
    hint: () => "Line Separator",
  },
  {
    id: "editor.encoding",
    align: "right",
    priority: 20,
    text: () => encoding(),
  },
  // The file's indentation, as the reference's IndentStatus labels it; no
  // action, because this shell has none that changes it.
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
]);

/** The open document's line ending, encoding and indentation, and its read-only attribute, set by the editor when it opens one. */
const lineEnding = signal("");
const encoding = signal("");
const indent = signal<IndentInfo | null>(null);
const readOnly = signal(false);

export function setStatusDocument(
  document: { lineEnding?: string; encoding?: string; indent?: IndentInfo | null; readOnly?: boolean } | null,
) {
  lineEnding.set(document?.lineEnding ?? "");
  encoding.set(document?.encoding ?? "");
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

/** The label the reference's IndentStatus shows: "4 spaces", or "Tab (2)". */
function indentLabel() {
  const at = indent();
  if (!at) return "";
  return at.style === "space" ? `${at.size} ${at.size === 1 ? "space" : "spaces"}` : `Tab (${at.size})`;
}

const branch = signal("");
const info = signal("");

/** The caret and selection the editor reports, for the position widget. */
const caret = signal<{ line: number; col: number; selected: number; breaks?: number } | null>(null);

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

/** Pressing an item runs its action, as a clickable widget does. */
export function pressStatusItem(item: StatusItem) {
  if (item.action) void runAction(item.action);
}

export type { StatusItem as StatusItemType };
