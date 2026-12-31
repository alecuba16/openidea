/**
 * The shelf and stash trees of the Commit window's Shelf and Stash tabs,
 * ported from the reference's `ShelfPanel` tree (`src/features/vcs/shelf.tsx`)
 * and the stash review's changed-files tree (`src/features/vcs/StashChanges.tsx`):
 * each shelved change list and each stash is one root whose children are its
 * files, drawn flat with each file's directory behind its name, as the
 * reference's ungrouped tree shows them. The Commit tab's change rows and
 * their Group By Directory / Module shapes live here too, shaped as the
 * reference's `buildChangeTree` builds them (`changes.ts`).
 * Nothing here talks to the backend, so the shaping is testable on its own.
 */

/** A shelved change list's file, `vcs_shelves`' `ShelvedChangeList.files` entry. */
export type ShelfFile = { path: string; kind: string; oldPath: string | null };

/** One tree row: a change list's root or one of its files. */
export type StashNode = { id: string; label: string; path: string | null; kind: string | null };

/** The base name of a path, as the reference's `baseName` splits it. */
export function baseName(path: string): string {
  const p = path.replace(/\/+$/, "");
  const i = p.lastIndexOf("/");
  return i < 0 ? p : p.slice(i + 1);
}

/** The directory part of a path, "" at the root, as the reference's `dirName` splits it. */
export function dirName(path: string): string {
  const p = path.replace(/\/+$/, "");
  const i = p.lastIndexOf("/");
  return i < 0 ? "" : p.slice(0, i);
}

/**
 * The shelf tree's roots: one node per shelved change list (its id is the
 * shelf's), each carrying the files the shelf reports. The file ids carry the
 * shelf's id so the same path in two shelves is not one row.
 */
export function shelfNodes(
  shelves: readonly { id: string; name: string; files: readonly ShelfFile[] }[],
): StashNode[][] {
  return shelves.map((shelf) => [
    { id: shelf.id, label: shelf.name, path: null, kind: null },
    ...shelf.files.map((file) => ({
      id: `${shelf.id}\u0000${file.path}`,
      label: fileLabel(file.path),
      path: file.path,
      kind: file.kind,
    })),
  ]);
}

/**
 * The stash tree's roots: one node per stash (its id is the stash commit's),
 * its files the tracked changes `vcs_commit_files` reports for the stash's
 * commit, plus an `Untracked Files` group when the stash carries a third
 * parent, its untracked snapshot, as the reference's `stashFiles` splits them.
 */
export function stashNodes(
  stashes: readonly { id: string; index: number; untracked?: string | null }[],
  tracked: readonly (readonly ShelfFile[])[],
  untracked: readonly (readonly ShelfFile[])[],
): StashNode[][] {
  return stashes.map((stash, i) => {
    const root = { id: stash.id, label: `stash@{${stash.index}}`, path: null, kind: null };
    const files = tracked[i]?.map((file) => ({
      id: `${stash.id}\u0000${file.path}`,
      label: fileLabel(file.path),
      path: file.path,
      kind: file.kind,
    }));
    const added = untracked[i]?.map((file) => ({
      id: `${stash.id}\u0000untracked\u0000${file.path}`,
      label: fileLabel(file.path),
      path: `untracked\u0000${file.path}`,
      kind: file.kind,
    }));
    if (!added?.length) return [root, ...(files ?? [])];
    return [
      root,
      ...(files ?? []),
      { id: `${stash.id}\u0000untracked`, label: "Untracked Files", path: null, kind: null },
      ...added,
    ];
  });
}

/** A file row's label: its base name, with its directory behind it as a detail. */
export function fileLabel(path: string): string {
  return baseName(path);
}

/** The detail behind a file's name: its directory, when it has one. */
export function fileDetail(path: string): string {
  return dirName(path);
}

/** One changed file of the Commit tab, `vcs_status`'s `FileStatus`. */
export type ChangeFile = {
  path: string;
  relPath: string;
  staged: string | null;
  unstaged: string | null;
  renamedFrom: string | null;
  dir?: boolean;
};

/** One row of the Commit tab's tree: a group, a directory, a module or a file. */
export type ChangeRow =
  | { type: "group"; label: string; key: string }
  | { type: "dir"; label: string; key: string }
  | { type: "module"; label: string; key: string }
  | {
      type: "file";
      key: string;
      path: string;
      label: string;
      detail: string | null;
      side: "staged" | "unstaged";
      kind: string;
      renamedFrom: string | null;
    };

/** A module the change tree groups by: its path and display name. */
export type ChangeModule = { path: string; name: string };

/**
 * The innermost module holding `path`, or null when outside every one, as
 * the reference's `moduleOf` picks (changes.ts:252).
 */
export function moduleOf(path: string, modules: readonly ChangeModule[]): ChangeModule | null {
  let best: ChangeModule | null = null;
  for (const mod of modules) {
    if ((path === mod.path || path.startsWith(`${mod.path}/`)) && (!best || mod.path.length > best.path.length))
      best = mod;
  }
  return best;
}

/**
 * The module rows of one side's files, the reference's `moduleNodes`
 * (changes.ts:260): a row per module holding its own files (loose files
 * follow, ungrouped), each module's own files then grouped by directory when
 * `groupByDir` is on.
 */
function moduleRows(
  files: readonly ChangeFile[],
  modules: readonly ChangeModule[],
  scope: string,
  groupByDir: boolean,
): ChangeRow[] {
  const byMod = new Map<ChangeModule, ChangeFile[]>();
  const loose: ChangeFile[] = [];
  for (const f of files) {
    const mod = moduleOf(f.path, modules);
    if (!mod) {
      loose.push(f);
      continue;
    }
    const list = byMod.get(mod);
    if (list) list.push(f);
    else byMod.set(mod, [f]);
  }
  const grouped = [...byMod]
    .sort(([a], [b]) => a.name.localeCompare(b.name) || a.path.localeCompare(b.path))
    .flatMap(([mod, own]): ChangeRow[] => {
      // The module's files lie relative to its own root, as the reference's
      // `childNodes(own, mod.path, …)` walks them. The rows keep the side as
      // their key scope, so toggling modules moves rows without rewriting
      // their keys, the way a recycled cell follows its item.
      const ownRel = own.map((f) => ({ ...f, relPath: relWithin(f.path, mod.path) }));
      return [
        { type: "module", key: `${scope}:mod:${mod.path}`, label: mod.name },
        ...directoryRows(ownRel, scope, groupByDir),
      ];
    });
  return [...grouped, ...directoryRows(loose, scope, groupByDir)];
}

/** `relTo`: `path` relative to `base`, itself when it sits outside `base`. */
function relWithin(path: string, base: string): string {
  return path === base || path.startsWith(`${base}/`) ? path.slice(base.length + (path === base ? 0 : 1)) : path;
}

/**
 * The directory rows of one side's files, the reference's `childNodes` with
 * `groupByDir` on (changes.ts:217): one row per directory, chains of
 * single-directory folders compacted into one label (`src/main/kotlin`);
 * off, the files lie flat with their directory as a detail. Directory
 * entries the backend reports (`dir: true`, a Subversion folder with property
 * changes) stay rows of their own, as the reference's tree keeps them.
 */
function directoryRows(files: readonly ChangeFile[], scope: string, groupByDir: boolean): ChangeRow[] {
  const dirs: ChangeFile[] = files.filter((f) => f.dir);
  const proper = files.filter((f) => !f.dir);
  const dirRows: ChangeRow[] = dirs.map((f) => ({
    type: "dir",
    key: `${scope}:direntry:${f.path}`,
    label: f.relPath,
  }));
  if (!groupByDir) {
    return [
      ...dirRows,
      ...proper.map((f) => ({
        type: "file" as const,
        key: `${scope}:${f.path}`,
        path: f.path,
        label: baseName(f.path),
        detail: dirName(f.relPath) || null,
        side: scope === "staged" ? ("staged" as const) : ("unstaged" as const),
        kind: f.staged ?? f.unstaged ?? "modified",
        renamedFrom: f.renamedFrom,
      })),
    ];
  }
  const trie: { dirs: Map<string, Trie>; files: ChangeFile[] } = { dirs: new Map(), files: [] };
  for (const f of proper) {
    const parts = f.relPath.split("/");
    parts.pop();
    let t = trie;
    for (const p of parts) {
      let next = t.dirs.get(p);
      if (!next) t.dirs.set(p, (next = { dirs: new Map(), files: [] }));
      t = next;
    }
    t.files.push(f);
  }
  const out: ChangeRow[] = [...dirRows];
  const walk = (node: Trie, prefix: string): void => {
    for (const [name, sub] of [...node.dirs.entries()].sort(([a], [b]) => a.localeCompare(b))) {
      let label = name;
      let n = sub;
      let rel = prefix ? `${prefix}/${name}` : name;
      while (n.files.length === 0 && n.dirs.size === 1) {
        const [seg, s] = [...n.dirs.entries()][0]!;
        label += `/${seg}`;
        rel += `/${seg}`;
        n = s;
      }
      out.push({ type: "dir", key: `${scope}:dir:${rel}`, label });
      walk(n, rel);
    }
    for (const f of [...node.files].sort((a, b) => baseName(a.path).localeCompare(baseName(b.path)))) {
      out.push({
        type: "file",
        key: `${scope}:${f.path}`,
        path: f.path,
        label: baseName(f.path),
        detail: null,
        side: scope === "staged" ? "staged" : "unstaged",
        kind: f.staged ?? f.unstaged ?? "modified",
        renamedFrom: f.renamedFrom,
      });
    }
  };
  walk(trie, "");
  return out;
}

interface Trie {
  dirs: Map<string, Trie>;
  files: ChangeFile[];
}

/**
 * The Commit tab's rows, the reference's `buildChangeTree` with the staging
 * groups on (changes.ts:374): Staged Changes then Unstaged Changes, each
 * side's files grouped by module when `groupByModule` has modules, then by
 * directory when `groupByDir` is on. A partially staged file is listed
 * under both sides.
 */
export function changeRows(
  files: readonly ChangeFile[],
  groupByDir: boolean,
  modules: readonly ChangeModule[] = [],
  groupByModule = false,
): ChangeRow[] {
  const staged = files.filter((f) => f.staged && !f.dir);
  const unstaged = files.filter((f) => f.unstaged && !f.dir);
  const stagedDirs = files.filter((f) => f.staged && f.dir);
  const unstagedDirs = files.filter((f) => f.unstaged && f.dir);
  const rowsFor = (
    side: "staged" | "unstaged",
    own: readonly ChangeFile[],
    dirs: readonly ChangeFile[],
  ): ChangeRow[] => {
    const withDirs = [...dirs, ...own];
    return groupByModule && modules.length
      ? moduleRows(withDirs, modules, side, groupByDir)
      : directoryRows(withDirs, side, groupByDir);
  };
  const out: ChangeRow[] = [];
  const stagedRows = rowsFor("staged", staged, stagedDirs);
  if (stagedRows.length) out.push({ type: "group", label: "Staged Changes", key: "staged" }, ...stagedRows);
  const unstagedRows = rowsFor("unstaged", unstaged, unstagedDirs);
  if (unstagedRows.length) out.push({ type: "group", label: "Unstaged Changes", key: "unstaged" }, ...unstagedRows);
  return out;
}
