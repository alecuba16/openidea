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

/** The honest message for a refused read: the wire's own, never swallowed. */
export function browserError(e: unknown): string {
  if (e instanceof Error && e.message) return e.message;
  if (typeof e === "string" && e) return e;
  return "The folder could not be read";
}

function segments(path: string): string[] {
  return path.split("/").filter(Boolean);
}
