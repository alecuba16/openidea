/**
 * The text Quick Definition shows: the definition's own lines with a couple of
 * lines around them, as the reference's peek does. The reference shows a
 * CodeMirror editor of the target's range; this shell's hover popup takes
 * markdown, so the snippet is cut to a fixed window and fenced by the caller.
 */

/** The lines of `text` around the range `startLine..endLine`, both 0-based, inclusive. */
export function definitionSnippet(
  text: string,
  startLine: number,
  endLine: number,
  /** Lines shown before the range's start. */
  before = 2,
  /** Lines shown after the range's end. */
  after = 2,
  /** The window's floor, so a one-line definition still shows its surroundings. */
  minLines = 7,
): string {
  const lines = text.split("\n");
  if (!lines.length) return "";
  const start = Math.max(startLine - before, 0);
  const end = Math.min(Math.max(endLine + after, start + minLines - 1), lines.length - 1);
  return lines.slice(start, end + 1).join("\n");
}
