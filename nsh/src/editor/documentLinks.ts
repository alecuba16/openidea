/**
 * Document links of the open document (`textDocument/documentLink`: an HTML
 * `href`, a Markdown link, an `#include`), followed on Mod+press when the
 * language server has no definition there, as the reference's editor does.
 *
 * A `file:` target opens as a document (revealing the line its fragment
 * names when it names one); an `https:` one leaves the app through `openUrl`,
 * the capability `nsh.json` grants that scheme alone.
 */
import { signal } from "nsh";
import { openUrl } from "nsh";
import { call, invoke } from "../platform/ipc";

type Pos = { line: number; col: number };
export type BackendLink = {
  range: { start: Pos; end: Pos };
  path: string | null;
  fragment: string | null;
  url: string | null;
};

/** The links of the focused document, kept for the press that may follow one. */
export const documentLinks = signal<BackendLink[]>([]);

/** Later asks drop earlier answers: the document switched in between. */
let generation = 0;

/** Asks the server for the links of `doc`. */
export async function refreshDocumentLinks(doc: { id: number }): Promise<void> {
  const current = ++generation;
  try {
    const links = await call(invoke<BackendLink[]>("lsp_document_links", { doc: doc.id }));
    if (current !== generation) return;
    documentLinks.set(links);
  } catch {
    if (current !== generation) return;
    documentLinks.set([]);
  }
}

/** Drops the links of a document that closed or lost focus. */
export function clearDocumentLinks() {
  generation += 1;
  documentLinks.set([]);
}

/** The link covering `pos`, or null when none does. */
export function linkAt(links: readonly BackendLink[], pos: Pos): BackendLink | null {
  return (
    links.find(
      (l) =>
        (l.range.start.line < pos.line || (l.range.start.line === pos.line && l.range.start.col <= pos.col)) &&
        (l.range.end.line > pos.line || (l.range.end.line === pos.line && l.range.end.col > pos.col)),
    ) ?? null
  );
}

/** The line an `#L12` or `#L12,5` fragment names, 0-based; null when it names none. */
export function fragmentLine(fragment: string | null): number | null {
  if (!fragment) return null;
  const match = /^L(\d+)(?:,(\d+))?$/.exec(fragment);
  if (!match) return null;
  const line = Number(match[1]);
  return line > 0 ? line - 1 : null;
}

/** Follows a link: a file opens in the editor, a URL leaves the app. */
export async function openLink(
  link: BackendLink,
  openFile: (path: string) => Promise<void>,
  revealLine: (line: number) => void,
): Promise<void> {
  if (link.url) {
    try {
      await openUrl(link.url);
    } catch {
      // A scheme the capability does not grant is refused here; nothing to do.
    }
    return;
  }
  if (!link.path) return;
  await openFile(link.path);
  const line = fragmentLine(link.fragment);
  if (line !== null) revealLine(line);
}
