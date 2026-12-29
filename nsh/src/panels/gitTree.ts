/**
 * The Git window's pure tree builders: the branches pane's ref tree and the
 * changes tree, both in the reference's own shapes (`log/branchTree.ts` and
 * `changes.ts`), kept here so each has a test.
 */
import type { Branch } from "./gitModel";

/** The change kinds the backend reports, as `vcs_status` answers them. */
export type ChangeKind = "added" | "modified" | "deleted" | "renamed" | "untracked" | "ignored" | "conflicted";

export type FileStatus = {
  path: string;
  relPath: string;
  staged: ChangeKind | null;
  unstaged: ChangeKind | null;
  renamedFrom: string | null;
  dir?: boolean;
};

export type BranchTreeNode = {
  key: string;
  label: string;
  kind: "head" | "group" | "remote" | "folder" | "branch" | "tag";
  /** Branch name for `branch` / `head`, tag name for `tag`. */
  ref: string | null;
  branch?: Branch;
  favorite?: boolean;
  children?: BranchTreeNode[];
};

const DEFAULT_FAVORITES = ["main", "master"];

/** `origin/feature/x` → `feature/x`. */
function shortRemoteName(name: string): string {
  const i = name.indexOf("/");
  return i < 0 ? name : name.slice(i + 1);
}

/**
 * Favorite branches (★): the user's list, or `main` / `master` until they edit
 * it, as the reference's `isFavoriteBranch` decides.
 */
function isFavoriteBranch(b: Branch, favorites: readonly string[] | null): boolean {
  if (favorites) return favorites.includes(b.name);
  return DEFAULT_FAVORITES.includes(b.remote ? shortRemoteName(b.name) : b.name);
}

/** Tags, newest version first, as `Intl.Collator` with `numeric: true` sorts them. */
const tagOrder = new Intl.Collator(undefined, { numeric: true });
const sortTags = (tags: readonly string[]) => [...tags].sort((a, b) => tagOrder.compare(b, a));

/**
 * Git Log Branches pane: HEAD, Local, Remote › <remote> and Tags. Names with
 * `/` group into folders (`feat/x` → feat › x); at each level the current
 * branch and favorites come first, then folders, then the other branches.
 */
export function buildBranchTree(
  branches: readonly Branch[],
  favorites: readonly string[] | null,
  tags: readonly string[] = [],
): BranchTreeNode[] {
  const local = branches.filter((b) => !b.remote);
  const localNames = new Set(local.map((b) => b.name));
  const level = (list: { b: Branch; rest: string }[], keyPrefix: string): BranchTreeNode[] => {
    const folders = new Map<string, { b: Branch; rest: string }[]>();
    const leaves: BranchTreeNode[] = [];
    for (const item of list) {
      const i = item.rest.indexOf("/");
      if (i > 0 && i < item.rest.length - 1) {
        const seg = item.rest.slice(0, i);
        const child = { b: item.b, rest: item.rest.slice(i + 1) };
        const entries = folders.get(seg);
        if (entries) entries.push(child);
        else folders.set(seg, [child]);
      } else {
        // Short-name filters keep addressing the local row when the two refs share a name.
        const prefix = item.b.remote && localNames.has(item.b.name) ? "b-remote" : "b";
        leaves.push({
          key: `${prefix}:${item.b.name}`,
          label: item.rest,
          kind: "branch",
          ref: item.b.name,
          branch: item.b,
          favorite: isFavoriteBranch(item.b, favorites),
        });
      }
    }
    const byName = (a: BranchTreeNode, b: BranchTreeNode) => a.label.localeCompare(b.label);
    const folderNodes = [...folders]
      .map(([seg, items]): BranchTreeNode => {
        const key = `${keyPrefix}/${seg}`;
        return { key, label: seg, kind: "folder", ref: null, children: level(items, key) };
      })
      .sort(byName);
    const rank = (n: BranchTreeNode) => (n.branch?.current ? 0 : n.favorite ? 1 : 2);
    const top = leaves.filter((n) => rank(n) < 2).sort((a, b) => rank(a) - rank(b) || byName(a, b));
    return [...top, ...folderNodes, ...leaves.filter((n) => rank(n) === 2).sort(byName)];
  };
  const byRemote = new Map<string, Branch[]>();
  for (const b of branches) {
    if (!b.remote || b.name.endsWith("/HEAD")) continue;
    const i = b.name.indexOf("/");
    const r = i > 0 ? b.name.slice(0, i) : b.name;
    const group = byRemote.get(r);
    if (group) group.push(b);
    else byRemote.set(r, [b]);
  }
  const out: BranchTreeNode[] = [{ key: "head", label: "HEAD (Current Branch)", kind: "head", ref: "HEAD" }];
  if (local.length)
    out.push({
      key: "g:local",
      label: "Local",
      kind: "group",
      ref: null,
      children: level(
        local.map((b) => ({ b, rest: b.name })),
        "f:local",
      ),
    });
  if (byRemote.size)
    out.push({
      key: "g:remote",
      label: "Remote",
      kind: "group",
      ref: null,
      children: [...byRemote].map(([r, list]) => ({
        key: `r:${r}`,
        label: r,
        kind: "remote",
        ref: null,
        children: level(
          list.map((b) => ({ b, rest: b.name.slice(r.length + 1) })),
          `f:r:${r}`,
        ),
      })),
    });
  if (tags.length)
    out.push({
      key: "g:tags",
      label: "Tags",
      kind: "group",
      ref: null,
      children: sortTags(tags).map((t): BranchTreeNode => ({ key: `t:${t}`, label: t, kind: "tag", ref: t })),
    });
  return out;
}

/** Keys of the nodes on the way to branch `name`, to reveal it. */
export function branchFolderKeys(nodes: readonly BranchTreeNode[], name: string): string[] {
  const walk = (list: readonly BranchTreeNode[]): string[] | null => {
    for (const n of list) {
      if (n.kind === "branch" && n.ref === name) return [];
      const inner = n.children ? walk(n.children) : null;
      if (inner) return [n.key, ...inner];
    }
    return null;
  };
  return walk(nodes) ?? [];
}

/** Keys of every expandable node. */
export function branchGroupKeys(nodes: readonly BranchTreeNode[]): string[] {
  return nodes.flatMap((n) => (n.children ? [n.key, ...branchGroupKeys(n.children)] : []));
}

/**
 * The groups open by default: every folder on the way to the current branch,
 * every remote (`r:`), and the Local and Remote groups; Tags stays closed.
 */
export function defaultExpandedKeys(nodes: readonly BranchTreeNode[], current: string | null): string[] {
  return [
    ...branchGroupKeys(nodes).filter((k) => k !== "g:tags" && !k.startsWith("g:tags:")),
    ...(current ? branchFolderKeys(nodes, current) : []),
  ];
}

/** `effectiveKind`, the reference's own reading of a file's two index sides. */
export function effectiveKind(fs: Pick<FileStatus, "staged" | "unstaged">): ChangeKind | null {
  const { staged, unstaged } = fs;
  if (staged === "conflicted" || unstaged === "conflicted") return "conflicted";
  if (unstaged === "untracked") return staged ? staged : "untracked";
  if (unstaged === "ignored") return "ignored";
  if (staged === "added") return unstaged === "deleted" ? null : "added";
  if (unstaged === "deleted" || staged === "deleted") return "deleted";
  if (staged === "renamed") return "renamed";
  if (staged || unstaged) return "modified";
  return null;
}

const GROUP_LABEL = {
  conflicts: "Merge Conflicts",
  changes: "Changes",
  unversioned: "Unversioned Files",
  staged: "Staged Changes",
  unstaged: "Unstaged Changes",
  ignored: "Ignored Files",
} as const;

export type GroupId = "conflicts" | "changes" | "unversioned" | "staged" | "unstaged" | "ignored";

export type ChangeNode = {
  key: string;
  type: "group" | "dir" | "file";
  label: string;
  group: GroupId;
  children?: ChangeNode[];
  kind?: ChangeKind;
  path?: string;
  /** A renamed file's origin, after its name. */
  origin?: string;
  /** The relative directory, shown when the row is cut off (flat mode only). */
  detail?: string;
};

const baseName = (path: string) => path.slice(path.lastIndexOf("/") + 1);
const dirName = (path: string) => {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
};

/** The reference's `renameFrom`: same directory renames read as renames, cross-directory ones as moves. */
function renameFrom(newPath: string, oldPath: string): string {
  if (dirName(oldPath) === dirName(newPath)) return `- renamed from ${baseName(oldPath)}`;
  // Relative to the new file's directory, as IDEA's RelativePathCalculator does.
  const from = oldPath.split("/");
  const to = newPath.split("/");
  let shared = 0;
  while (shared < from.length - 1 && shared < to.length - 1 && from[shared] === to[shared]) shared++;
  const up = "../".repeat(to.length - 1 - shared);
  return `- moved from ${up}${from.slice(shared).join("/")}`;
}

function fileNode(fs: FileStatus, group: GroupId, scope: string, flat: boolean): ChangeNode {
  const path = fs.path.endsWith("/") && fs.path.length > 1 ? fs.path.slice(0, -1) : fs.path;
  const side = group === "staged" ? fs.staged : group === "unstaged" ? fs.unstaged : null;
  const kind = effectiveKind(fs) ?? (side === "added" || side === "deleted" ? side : "modified");
  const rel = fs.relPath;
  return {
    key: `${scope}:${path}`,
    type: "file",
    label: baseName(path),
    group,
    kind,
    path,
    origin: fs.renamedFrom ? renameFrom(rel, fs.renamedFrom) : undefined,
    detail: flat ? dirName(rel) || undefined : undefined,
  };
}

interface Trie {
  dirs: Map<string, Trie>;
  files: FileStatus[];
}

function dirNodes(trie: Trie, prefix: string, group: GroupId, scope: string): ChangeNode[] {
  const out: ChangeNode[] = [];
  const dirs = [...trie.dirs.entries()].sort(([a], [b]) => a.localeCompare(b));
  for (const [name, sub] of dirs) {
    // Compact chains of directories that only contain one directory ("src/main/kotlin").
    let label = name;
    let node = sub;
    let rel = prefix ? `${prefix}/${name}` : name;
    while (node.files.length === 0 && node.dirs.size === 1) {
      const [n, s] = [...node.dirs.entries()][0]!;
      label += `/${n}`;
      rel += `/${n}`;
      node = s;
    }
    out.push({
      key: `${scope}:dir:${rel}`,
      type: "dir",
      label,
      group,
      children: dirNodes(node, rel, group, scope),
    });
  }
  const files = [...trie.files].sort((a, b) => baseName(a.path).localeCompare(baseName(b.path)));
  out.push(...files.map((f) => fileNode(f, group, scope, false)));
  return out;
}

function childNodes(files: readonly FileStatus[], group: GroupId, scope: string): ChangeNode[] {
  const trie: Trie = { dirs: new Map(), files: [] };
  for (const f of files) {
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
  return dirNodes(trie, "", group, scope);
}

/**
 * The change tree, as the reference's `buildChangeTree` builds it with the
 * staging groups on: Merge Conflicts, Staged Changes, Unstaged Changes,
 * Unversioned Files and Ignored Files, files grouped by directory. A partially
 * staged file is listed under both sides. Ignored files come out of the same
 * `vcs_status` list here: the reference's backend hands them over separately.
 */
export function buildChangeTree(status: readonly FileStatus[]): ChangeNode[] {
  const byGroup = new Map<GroupId, FileStatus[]>();
  const ignored: FileStatus[] = [];
  for (const fs of status) {
    const kind = effectiveKind(fs);
    if (!kind) continue;
    if (kind === "ignored") {
      ignored.push(fs);
      continue;
    }
    const g: GroupId = kind === "conflicted" ? "conflicts" : kind === "untracked" ? "unversioned" : "changes";
    const list = byGroup.get(g);
    if (list) list.push(fs);
    else byGroup.set(g, [fs]);
  }
  const roots: ChangeNode[] = [];
  const pushGroup = (g: GroupId, files: readonly FileStatus[]) => {
    if (!files.length) return;
    roots.push({
      key: `group:${g}`,
      type: "group",
      label: GROUP_LABEL[g],
      group: g,
      children: childNodes(files, g, g),
    });
  };
  pushGroup("conflicts", byGroup.get("conflicts") ?? []);
  const changes = byGroup.get("changes") ?? [];
  const stageable = changes.filter((f) => f.staged);
  const unstageable = changes.filter((f) => f.unstaged);
  pushGroup("staged", stageable);
  pushGroup("unstaged", unstageable);
  pushGroup("unversioned", byGroup.get("unversioned") ?? []);
  pushGroup("ignored", ignored);
  return roots;
}
