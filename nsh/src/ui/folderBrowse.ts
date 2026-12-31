/**
 * The folder browser's rules, pure: the path algebra (a parent, a joined
 * child, breadcrumb segments), the rows the picker lists, and the message a
 * refused read shows. No nsh imports and no wire here, so the view and its
 * mounted test stay the only places that need an engine.
 */

/** What `fs_read_dir` returns, matching `bindings.ts`' `FileEntry`. */
export type FolderEntry = {
  name: string;
  path: string;
  kind: string;
};

/** The directory above `path`, the root staying the root. */
export function parentOf(path: string): string {
  const parts = segments(path);
  parts.pop();
  return parts.length === 0 ? "/" : `/${parts.join("/")}`;
}

/** The child of `dir` named `name`, with no doubled slash. */
export function joinPath(dir: string, name: string): string {
  const base = dir === "/" ? "" : dir.endsWith("/") ? dir.slice(0, -1) : dir;
  return `${base}/${name}`;
}

/** The breadcrumb segments of `path`, clickable from the root down. */
export function breadcrumb(path: string): Array<{ label: string; path: string }> {
  const parts = segments(path);
  const rows: Array<{ label: string; path: string }> = [{ label: "/", path: "/" }];
  let current = "";
  for (const part of parts) rows.push({ label: part, path: (current = joinPath(current || "/", part)) });
  return rows;
}

/**
 * The folders a listing offers as rows: directories only, sorted by name
 * case-insensitively, dot-folders hidden unless `showHidden`, and never `..`
 * (the Up button is the way up).
 */
export function visibleFolders(entries: FolderEntry[], showHidden: boolean): FolderEntry[] {
  return entries
    .filter((entry) => entry.kind === "dir")
    .filter((entry) => entry.name !== ".." && (showHidden || !entry.name.startsWith(".")))
    .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
}

/**
 * The rows a file listing offers: directories and files together,
 * directories first, each side sorted by name case-insensitively, dot entries
 * hidden unless `showHidden`, never `..`, and the files narrowed to
 * `extensions` when given (`undefined` or empty filters nothing, as a native
 * open panel lists every file until told otherwise).
 */
export function visibleEntries(entries: FolderEntry[], showHidden: boolean, extensions?: string[]): FolderEntry[] {
  const dirs: FolderEntry[] = [];
  const files: FolderEntry[] = [];
  for (const entry of entries) {
    if (entry.name === ".." || (!showHidden && entry.name.startsWith("."))) continue;
    if (entry.kind === "dir") dirs.push(entry);
    else if (hasExtension(entry.name, extensions)) files.push(entry);
  }
  const byName = (a: FolderEntry, b: FolderEntry) => a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  return [...dirs.sort(byName), ...files.sort(byName)];
}

/** Whether `name`'s suffix matches one of `extensions`, no filter matching all. */
export function hasExtension(name: string, extensions?: string[]): boolean {
  if (!extensions || extensions.length === 0) return true;
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return false;
  const suffix = name.slice(dot + 1).toLowerCase();
  return extensions.some((extension) => extension.toLowerCase() === suffix);
}

/** The honest message for a refused read: the wire's own, never swallowed. */
export function browserError(e: unknown): string {
  if (e instanceof Error && e.message) return e.message;
  if (typeof e === "string" && e) return e;
  return "The folder could not be read";
}

function segments(path: string): string[] {
  return path.split("/").filter(Boolean);
}
