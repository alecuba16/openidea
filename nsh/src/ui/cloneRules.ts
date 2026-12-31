/**
 * The pure rules of the clone dialog, ported from the reference's
 * `src/features/vcs/clone.tsx:50-89` (`cloneDirName`, `joinPath`,
 * `validateClone`) and its `model.ts:207` (`progressFraction`), with the
 * parent remembering of `cloneParent.ts` over nsh's `Storage` instead of
 * the browser's `localStorage`. Kept free of nsh imports beyond `Storage`
 * so the rules are testable on their own, as the svn dialogs' are.
 */
import { Storage } from "nsh";

/** The folder projects were last cloned into, as the reference's `cloneParent.ts`. */
const PARENT_KEY = "openidea.vcs.cloneParent";

/** The URLs clones ran from, as the reference's `clone.tsx:46` (`RECENT_URLS_KEY`). */
const RECENT_URLS_KEY = "openidea.vcs.cloneRecentUrls";

/** The reference's `MAX_RECENT_URLS` (`clone.tsx:47`): 10 URLs at most. */
const MAX_RECENT_URLS = 10;

/** Folder name git would pick for `url` (`https://h/o/repo.git` -> `repo`, `git@h:o/r` -> `r`). */
export function cloneDirName(url: string): string {
  let u = url.trim().replace(/[?#].*$/, "");
  u = u
    .replace(/[/\\]+$/, "")
    .replace(/\.git$/i, "")
    .replace(/[/\\]+$/, "");
  const name =
    u
      .split(/[/\\:]/)
      .filter(Boolean)
      .pop() ?? "";
  return name.replace(/[^\w.-]+/g, "-").replace(/^[.-]+/, "");
}

/** Joins a parent directory and a child name with one separator, as the reference's `joinPath`. */
export function destinationOf(parent: string, name: string): string {
  if (!parent) return name;
  return name ? `${parent.replace(/[/\\]+$/, "")}/${name}` : parent;
}

/** The directory above `path`, empty at the root, as the reference's `cloneParent.ts`. */
export function parentOf(path: string): string {
  return path.replace(/[/\\]+$/, "").replace(/[/\\][^/\\]*$/, "");
}

/** Whether `path` starts at the filesystem root, the port's one absolute-path rule. */
export function isAbsolutePath(path: string): boolean {
  return path.startsWith("/");
}

/** Validates the clone form; null when it can be submitted, the reference's own messages. */
export function validateClone(url: string, dir: string): string | null {
  const u = url.trim();
  if (!u) return "Enter a repository URL";
  if (/\s/.test(u)) return "The URL must not contain spaces";
  if (u.startsWith("-")) return "Invalid repository URL";
  if (!dir.trim()) return "Choose a directory";
  if (!isAbsolutePath(dir.trim())) return "The directory must be an absolute path";
  return null;
}

/** Parses a git progress line ("Receiving objects:  45% (9/20)") into a fraction. */
export function progressFraction(line: string): number | null {
  const m = /(\d{1,3})%/.exec(line);
  if (!m) return null;
  const n = Number(m[1] ?? "");
  return n >= 0 && n <= 100 ? n / 100 : null;
}

/** A valid `git clone --depth` value, or null while the field is invalid, the reference's `parseCloneDepth` (`clone.tsx:109`). */
export function parseCloneDepth(value: string): number | null {
  const text = value.trim();
  if (!/^\d+$/.test(text)) return null;
  const depth = Number(text);
  return Number.isSafeInteger(depth) && depth > 0 && depth <= 4_294_967_295 ? depth : null;
}

/** The folder the last clone was started from, "" until one has run. */
export async function rememberedParent(): Promise<string> {
  try {
    return (await Storage.getItem(PARENT_KEY)) ?? "";
  } catch {
    return "";
  }
}

/** Remembers the folder a clone ran into, as the reference's `writeParent`. */
export async function rememberParent(path: string): Promise<void> {
  try {
    await Storage.setItem(PARENT_KEY, path);
  } catch {
    // remembering the folder is a convenience only
  }
}

/** The URLs clones ran from, newest first, as the reference's `readRecentUrls` (`clone.tsx:116`). */
export async function readRecentUrls(): Promise<string[]> {
  try {
    const value = JSON.parse((await Storage.getItem(RECENT_URLS_KEY)) ?? "[]") as unknown;
    if (!Array.isArray(value)) return [];
    return value.filter((item): item is string => typeof item === "string").slice(0, MAX_RECENT_URLS);
  } catch {
    return [];
  }
}

/** Puts `url` at the head of the recent URLs, as the reference's `rememberUrl` (`clone.tsx:127`). */
export async function rememberUrl(url: string): Promise<void> {
  try {
    const urls = [url, ...(await readRecentUrls()).filter((item) => item !== url)].slice(0, MAX_RECENT_URLS);
    await Storage.setItem(RECENT_URLS_KEY, JSON.stringify(urls));
  } catch {
    // URL history is a convenience only
  }
}
