/**
 * The open documents' tab list, ported from the reference's `model/tabs.ts` to
 * this shell's one pane: the ordered documents, the focused index, and the
 * rules for opening, closing and walking them.
 *
 * The state is signals, the way every pane here keeps its state, so the editor
 * area and the strip follow them without wiring of their own. The rules are
 * pure list work on top, tested in `tabs.test.ts` without a backend; the ipc
 * (opening from the backend, saving, releasing buffers) stays in
 * `EditorArea`, the client of this model.
 */
import { signal } from "nsh";

export type IndentInfo = { style: "space" | "tab"; size: number };

/** The page a page tab shows: the reference's editor tabs carry `kind`/`pageId` the same way. */
export type PageTabKind = "newTask";

/** The read-only viewer a binary or oversized file opens in, instead of a text buffer. */
export type ViewerKind = "image" | "hex" | "notebook";

/**
 * `file` is a document the backend holds a buffer for. A page tab carries its
 * kind and has empty file fields, so the list work below needs no branching;
 * `isPageTab` is the guard the ipc side uses before a file call.
 */
export type DocumentInfo = {
  /** The backend's handle for this buffer; every later call names it, not the path. */
  id: number;
  path: string;
  text: string;
  version: number;
  language: string;
  dirty: boolean;
  readOnly: boolean;
  /** Set for a tab that is a page rather than a file. */
  page?: PageTabKind;
  /** Set for a tab that is a viewer (image or hex), not a text buffer. */
  viewer?: ViewerKind;
  /** The buffer's encoding name, as `doc_open` reports it. */
  encoding?: string;
  /** Whether the buffer starts with a UTF-8 BOM, as `doc_open` reports it. */
  hasBom?: boolean;
  /** The buffer's line separator, serialized as `lf`, `crLf` or `cr`. */
  lineEnding?: string;
  /** The file's effective indentation from its editorconfig, when one applies. */
  indent?: IndentInfo | null;
  /** Pinned: the tab survives Close Others / Close All and its button unpins, as the reference's `pinned`. */
  pinned?: boolean;
};

/** Whether `doc` is a page tab: no backend buffer, so no save and no release. */
export function isPageTab(doc: DocumentInfo | null): boolean {
  return !!doc?.page;
}

/** Whether `doc` is a viewer tab: read-only, no buffer to save or release. */
export function isViewerDocument(doc: DocumentInfo | null): boolean {
  return !!doc?.viewer;
}

/** Below the file ids' range, so a page tab's id never collides with a buffer's. */
let lastPageId = -1;

/** A page tab of `page`, with the file fields empty. */
export function pageTab(page: PageTabKind): DocumentInfo {
  return { id: lastPageId--, path: "", text: "", version: 0, language: "", dirty: false, readOnly: false, page };
}

/** A viewer tab of `kind`, with the file fields empty: the file is read, never opened as text. */
export function viewerTab(path: string, viewer: ViewerKind): DocumentInfo {
  return {
    id: lastPageId--,
    path,
    text: "",
    version: 0,
    language: "",
    dirty: false,
    readOnly: true,
    viewer,
  };
}

/** The open documents, in tab order. */
export const openDocuments = signal<DocumentInfo[]>([]);
/** The focused tab's index. */
export const focusedIndex = signal(0);

/** The focused document, or null when none is open. */
export function focusedDocument(): DocumentInfo | null {
  return openDocuments()[focusedIndex()] ?? null;
}

/** The tab already open at `path`, or -1: an open reuses it instead of appending. */
export function indexOfPath(path: string): number {
  return openDocuments().findIndex((d) => d.path === path);
}

/** The page tab already open, or -1: New Task focuses its tab instead of opening a second. */
export function indexOfPage(page: PageTabKind): number {
  return openDocuments().findIndex((d) => d.page === page);
}

/** Appends `doc` as a new tab at the end and focuses it. */
export function appendAndFocus(doc: DocumentInfo) {
  openDocuments.update((docs) => [...docs, doc]);
  focusedIndex.set(openDocuments().length - 1);
}

/** Focuses tab `index`; out-of-range indices leave the focus where it is. */
export function focusTab(index: number) {
  if (index < 0 || index >= openDocuments().length) return;
  focusedIndex.set(index);
}

/**
 * Where focus goes after tab `index` closes: the tab after it, else the one
 * before it, as the reference's `removeTabs` picks from its MRU, collapsed to
 * a list's order.
 */
export function neighbourAfter(index: number): number {
  return openDocuments()[index + 1] ? index : Math.max(index - 1, 0);
}

/**
 * Closes tab `index`, moving the focus as `neighbourAfter` picks. Resolves
 * with the closed document, for the caller that releases its backend buffer,
 * or null when no tab sat at the index.
 */
export function closeAt(index: number): DocumentInfo | null {
  const doc = openDocuments()[index];
  if (!doc) return null;
  const to = neighbourAfter(index);
  openDocuments.update((all) => all.filter((d) => d.id !== doc.id));
  focusedIndex.set(Math.min(to, Math.max(openDocuments().length - 1, 0)));
  return doc;
}

/**
 * The tab the reference's `cycleTabs` lands on from the focused one, wrapping
 * at the strip's ends; null with fewer than two tabs, as its `canCycleTabs`.
 */
export function cycledIndex(dir: 1 | -1): number | null {
  const count = openDocuments().length;
  if (count < 2) return null;
  return (focusedIndex() + dir + count) % count;
}

/**
 * Flips tab `index`'s pin, as the reference's `togglePin` (`model/tabs.ts:266`)
 * does: the tab moves to the end of the pinned group while pinned, and just
 * before the first unpinned tab when unpinned. The focus follows the tab, so
 * the move does not change what is being edited. Returns the updated document,
 * or null when no tab sat at the index.
 */
export function togglePinAt(index: number): DocumentInfo | null {
  const doc = openDocuments()[index];
  if (!doc) return null;
  const updated = { ...doc, pinned: !doc.pinned };
  const focused = focusedDocument()?.id ?? null;
  openDocuments.update((all) => {
    const rest = all.filter((d) => d.id !== doc.id);
    const pins = rest.filter((d) => d.pinned).length;
    rest.splice(pins, 0, updated);
    return rest;
  });
  if (focused !== null) {
    const at = openDocuments().findIndex((d) => d.id === focused);
    if (at >= 0) focusedIndex.set(at);
  }
  return updated;
}

/** Closes the unpinned tabs, as the reference's `closeOthers` / `closeAll` do: a pinned tab stays. */
export function unpinnedIndices(exceptId?: number): number[] {
  return openDocuments().flatMap((d, i) => (d.pinned || d.id === exceptId ? [] : [i]));
}
