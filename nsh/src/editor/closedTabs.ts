/**
 * The closed-tab history the reopen action replays, ported from the reference's
 * editor controller stack, kept here because the tab list itself stays owned
 * by `tabs.ts` and records no history of what it removed.
 *
 * File tabs only: a page tab (New Task) or a viewer (image, hex) has no file
 * behind it, so there is nothing `openFile` could reopen.
 */
import type { DocumentInfo } from "./tabs";
import { isPageTab, isViewerDocument } from "./tabs";

type ClosedTab = { path: string };

/** The reference keeps a fixed number; five is this shell's honest bound. */
const MAX_ENTRIES = 5;

let closed: ClosedTab[] = [];

/**
 * Records a closed document, newest first. The caller is the close path; the
 * reopen action pops from the front.
 */
export function recordClosedTab(doc: DocumentInfo): void {
  if (isPageTab(doc) || isViewerDocument(doc)) return;
  closed = [{ path: doc.path }, ...closed.filter((t) => t.path !== doc.path)].slice(0, MAX_ENTRIES);
}

/** The recorded paths, newest first, for the reopen order's tests. */
export function recordedTabs(): string[] {
  return closed.map((t) => t.path);
}

/** Pops the most recently closed path, or null when nothing was recorded. */
export function takeLastClosed(): string | null {
  const [first, ...rest] = closed;
  closed = rest;
  return first?.path ?? null;
}

/** Clears the history, so a test starts from no recorded closes. */
export function resetClosedTabs(): void {
  closed = [];
}
