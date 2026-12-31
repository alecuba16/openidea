/**
 * Documentation links, ported from the reference's
 * `src/editor/lsp/markdown.ts` (`sourceLink`) reduced to the two kinds this
 * shell's renderer draws: a `[label](href)` markdown link in the hover text.
 *
 * A source link (`file://…#L12,5`) points at a file and line of this project;
 * a web link (`https://…`) leaves the app. The reference also resolves
 * language-specific doc URLs (`docLinks/`) and virtual URIs (`jdt://…`):
 * both need the language servers' own metadata, which this shell's plain
 * hover text does not carry, so a link that is neither source nor web opens
 * nothing and the panel does not draw it as pressable.
 */
import { openUrl } from "nsh";

/** A documentation link to a source position, as the reference's `sourceLink` answers. */
export type DocTarget = { path: string; line: number; col: number } | { url: string };

/** One `[label](href)` found in a line of markup. */
export type DocLink = { label: string; href: string };

/** The markdown links of `text`, in order; images (`!` before the bracket) and bare URLs are not this shell's markup. */
export function markdownLinks(text: string): DocLink[] {
  const out: DocLink[] = [];
  const re = /\[([^\]]+)\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g;
  for (const m of text.matchAll(re))
    if ((m.index ?? 0) === 0 || text[m.index! - 1] !== "!") out.push({ label: m[1]!, href: m[2]! });
  return out;
}

/** Whether `path` lies on another macOS share than `root`, as the reference's `onOtherShare` refuses. */
function onOtherShare(path: string, root: string): boolean {
  const SHARE = /^\/(Volumes|mnt|media)\/([^/]+)/;
  const shareOf = (p: string) => SHARE.exec(p)?.[2] ?? null;
  if (!SHARE.test(path)) return false;
  const share = shareOf(path);
  return share === null || share !== shareOf(root);
}

/**
 * A link's target: a source position for a `file://` href (its line and
 * column from the `#L12,5` fragment), a web URL for `https:`, else null.
 * The reference decodes `%2C` too (typescript-language-server), as this does.
 */
export function docTarget(href: string, root: string): DocTarget | null {
  if (href.startsWith("file://")) {
    let url: URL;
    try {
      url = new URL(href);
    } catch {
      return null;
    }
    // The slash before a Windows drive belongs to the URL; decoded separators can be backslashes.
    const decoded = decodeURIComponent(url.pathname);
    const path = /^\/[a-z]:[\\/]/i.test(decoded) ? decoded.slice(1).replaceAll("\\", "/") : decoded;
    // Documentation is text someone else wrote.
    if (onOtherShare(path, root)) return null;
    const m = /^#?L?(\d+)(?:[,:](\d+))?/.exec(url.hash.slice(1).replace(/%2C/gi, ","));
    return { path, line: m ? Math.max(0, Number(m[1]) - 1) : 0, col: m?.[2] ? Math.max(0, Number(m[2]) - 1) : 0 };
  }
  if (/^https:\/\//i.test(href)) return { url: href };
  return null;
}

/** Opens a web link outside the app, as the reference's `openDocLink` does. */
export async function openWebLink(url: string): Promise<void> {
  try {
    await openUrl(url);
  } catch {
    // A scheme the capability does not grant is refused; nothing to do.
  }
}
