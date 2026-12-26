/**
 * Custom folding regions, from the reference's
 * `editor/core/cm/regions.ts`: `//region Name` … `//endregion`, `#region`
 * (C#, Python), `<editor-fold desc="Name">` … `</editor-fold>`, in the
 * language's configured line or block comment tokens.
 *
 * The caller picks the caret placement; `customRegions` returns 1-based
 * lines, and `navigate.customRegion` puts the caret on the line itself
 * (`revealLine`), the reference adds the first non-space column on top.
 */
export type RegionMarker = { start: true; name: string } | { start: false };

export interface RegionCommentTokens {
  line?: string;
  block?: { open: string; close: string };
}

const START = /^#?region\b\s*(.*)$/i;
const END = /^(?:#?endregion\b|<\/editor-fold\s*>$)/i;
const FOLD = /^<editor-fold\b([^>]*)>/i;
const DESC = /\bdesc\s*=\s*"([^"]*)"/i;

/** The region marker on a line of text, if it is one. */
export function regionMarker(line: string, tokens: RegionCommentTokens): RegionMarker | null {
  if (!/region|editor-fold/i.test(line)) return null;
  const text = line.trim();
  let body: string;
  if (/^#(?:end)?region\b/i.test(text)) {
    body = text;
  } else if (tokens.block && text.startsWith(tokens.block.open)) {
    body = text.slice(tokens.block.open.length).trimEnd();
    if (!body.endsWith(tokens.block.close)) return null;
    body = body.slice(0, -tokens.block.close.length);
    if (tokens.block.open === "/*") body = body.replace(/^\*+/, "");
  } else if (tokens.line && text.startsWith(tokens.line)) {
    body = text.slice(tokens.line.length);
    if (tokens.line === "//") body = body.replace(/^\/+/, "");
    if (tokens.line === ";") body = body.replace(/^;+/, "");
  } else {
    return null;
  }
  body = body.trim();
  if (/[\r\n]/.test(body)) return null;
  if (END.test(body)) return { start: false };
  const fold = FOLD.exec(body);
  if (fold) return { start: true, name: DESC.exec(fold[1]!)?.[1]?.trim() ?? "" };
  const region = START.exec(body);
  if (!region) return null;
  const name = region[1]!
    .trim()
    .replace(/^"(.*)"$/, "$1")
    .trim();
  return { start: true, name };
}

export interface CustomRegion {
  name: string;
  /** 1-based lines of the start and end markers. */
  startLine: number;
  endLine: number;
}

/** Every matched region, in document order of its start marker. */
export function customRegions(text: string, tokens: RegionCommentTokens): CustomRegion[] {
  const lines = text.split(/\r\n|\r|\n/);
  const out: CustomRegion[] = [];
  const open: { name: string; line: number; index: number }[] = [];
  for (let n = 1; n <= lines.length; n++) {
    const m = regionMarker(lines[n - 1]!, tokens);
    if (!m) continue;
    if (m.start) {
      open.push({ name: m.name, line: n, index: out.length });
      out.push({ name: m.name, startLine: n, endLine: -1 });
    } else {
      const s = open.pop();
      if (s) out[s.index]!.endLine = n;
    }
  }
  return out.filter((r) => r.endLine > 0);
}
