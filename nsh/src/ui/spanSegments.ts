/**
 * Splits a console line's styled spans at link boundaries for rendering,
 * ported from the reference's `src/ui/spanSegments.ts` (origin/main
 * de43714b98) without its find-match marks, which the shell's consoles do
 * not draw. The layout is the reference's: a segment carries the span's
 * style plus the link covering it, and adjacent same-style pieces of one
 * link merge.
 */
import { sameStyle, type Span, type SpanStyle } from "./ansi";

export interface SpanSegment<L extends { start: number; end: number }> {
  text: string;
  style: SpanStyle;
  link?: L;
}

export function segmentSpans<L extends { start: number; end: number }>(
  spans: readonly Span[],
  links: readonly L[],
): SpanSegment<L>[] {
  const out: SpanSegment<L>[] = [];
  let pos = 0;
  let li = 0;
  for (const span of spans) {
    const { text, ...style } = span;
    let offset = 0;
    while (offset < text.length) {
      const abs = pos + offset;
      while (li < links.length && links[li]!.end <= abs) li++;
      const link = links[li];
      let take = text.length - offset;
      let currentLink: L | undefined;
      if (link && link.start <= abs) {
        currentLink = link;
        take = Math.min(take, link.end - abs);
      } else if (link) {
        take = Math.min(take, link.start - abs);
      }
      const piece = text.slice(offset, offset + take);
      const prev = out[out.length - 1];
      if (prev && prev.link === currentLink && sameStyle(prev.style, style)) prev.text += piece;
      else out.push({ text: piece, style, ...(currentLink ? { link: currentLink } : {}) });
      offset += take;
    }
    pos += text.length;
  }
  return out;
}
