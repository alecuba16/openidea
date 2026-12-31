/**
 * The shelf and stash trees of the Commit window's Shelf and Stash tabs,
 * ported from the reference's `ShelfPanel` tree (`src/features/vcs/shelf.tsx`)
 * and the stash review's changed-files tree (`src/features/vcs/StashChanges.tsx`):
 * each shelved change list and each stash is one root whose children are its
 * files, drawn flat with each file's directory behind its name, as the
 * reference's ungrouped tree shows them (its Group By Directory and Module
 * view options stay unported with the settings surface that drives them).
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
