/** The Git window's pure tree builders, in the reference's own shapes. */
import { expect, test } from "nsh/test";
import {
  branchFolderKeys,
  branchGroupKeys,
  buildBranchTree,
  buildChangeTree,
  defaultExpandedKeys,
  effectiveKind,
  type ChangeKind,
} from "./gitTree";

const b = (name: string, remote = false, current = false) => ({ name, remote, current, upstream: null });

test("buildBranchTree draws HEAD, Local folders and Remote per remote, as the reference does", () => {
  const nodes = buildBranchTree(
    [b("main", false, true), b("feat/ui"), b("origin/main", true), b("origin/HEAD", true)],
    null,
  );
  expect(nodes.map((n) => n.key)).toEqual(["head", "g:local", "g:remote"]);
  expect(nodes[1]!.label).toBe("Local");
  const local = nodes[1]!.children!;
  // IDEA's order: the current branch, then folders, then the rest.
  expect(local.map((n) => n.key)).toEqual(["b:main", "f:local/feat"]);
  expect(local[1]!.label).toBe("feat");
  const featChild = local[1]!.children![0]!;
  expect(featChild.key).toBe("b:feat/ui");
  expect(featChild.label).toBe("ui");
  const remote = nodes[2]!.children!;
  expect(remote.map((n) => n.key)).toEqual(["r:origin"]);
  const originMain = remote[0]!.children![0]!;
  expect(originMain.key).toBe("b:origin/main");
  expect(originMain.label).toBe("main");
});

test("favorites come after the current branch and before the rest", () => {
  const nodes = buildBranchTree([b("dev"), b("master")], null);
  const local = nodes[1]!.children!;
  expect(local.map((n) => n.key)).toEqual(["b:master", "b:dev"]);
  expect(local[0]!.favorite).toBe(true);
  expect(local[1]!.favorite).toBe(false);
});

test("tags sort newest version first", () => {
  const nodes = buildBranchTree([], null, ["v1", "v10", "v2"]);
  const tags = nodes[1]!.children!;
  expect(tags.map((n) => n.key)).toEqual(["t:v10", "t:v2", "t:v1"]);
});

test("branchFolderKeys walks the folders above a branch and defaultExpandedKeys keeps tags closed", () => {
  const nodes = buildBranchTree([b("feat/ui/login", false, true), b("dev"), b("origin/main", true)], null, ["v1"]);
  expect(branchFolderKeys(nodes, "feat/ui/login")).toEqual(["g:local", "f:local/feat", "f:local/feat/ui"]);
  expect(branchGroupKeys(nodes)).toEqual([
    "g:local",
    "f:local/feat",
    "f:local/feat/ui",
    "g:remote",
    "r:origin",
    "g:tags",
  ]);
  const expanded = defaultExpandedKeys(nodes, "feat/ui/login");
  expect(expanded).toContain("f:local/feat/ui");
  expect(expanded).toContain("r:origin");
  expect(expanded).not.toContain("g:tags");
});

test("effectiveKind reads the same rules as the reference's model", () => {
  expect(effectiveKind({ staged: "added", unstaged: "modified" })).toBe("added");
  expect(effectiveKind({ staged: null, unstaged: "untracked" })).toBe("untracked");
  expect(effectiveKind({ staged: null, unstaged: "ignored" })).toBe("ignored");
  expect(effectiveKind({ staged: null, unstaged: "conflicted" })).toBe("conflicted");
  expect(effectiveKind({ staged: "added", unstaged: "deleted" })).toBe(null);
  expect(effectiveKind({ staged: "renamed", unstaged: null })).toBe("renamed");
  expect(effectiveKind({ staged: "deleted", unstaged: null })).toBe("deleted");
});

const f = (
  path: string,
  relPath: string,
  staged: ChangeKind | null,
  unstaged: ChangeKind | null,
  renamedFrom: string | null = null,
) => ({ path, relPath, staged, unstaged, renamedFrom });

test("buildChangeTree lists conflicts, staged, unstaged, unversioned and ignored in the reference's order", () => {
  const nodes = buildChangeTree([
    f("/r/src/main.rs", "src/main.rs", "modified", "modified"),
    f("/r/new.rs", "new.rs", null, "untracked"),
    f("/r/README.md", "README.md", null, "ignored"),
    f("/r/merge.rs", "merge.rs", null, "conflicted"),
  ]);
  expect(nodes.map((n) => n.key)).toEqual([
    "group:conflicts",
    "group:staged",
    "group:unstaged",
    "group:unversioned",
    "group:ignored",
  ]);
  expect(nodes.map((n) => n.label)).toEqual([
    "Merge Conflicts",
    "Staged Changes",
    "Unstaged Changes",
    "Unversioned Files",
    "Ignored Files",
  ]);
  const staged = nodes[1]!.children!;
  expect(staged.map((n) => n.type)).toEqual(["dir"]);
  expect(staged[0]!.key).toBe("staged:dir:src");
  const srcMain = staged[0]!.children![0]!;
  expect(srcMain.key).toBe("staged:/r/src/main.rs");
  expect(srcMain.label).toBe("main.rs");
  expect(srcMain.kind).toBe("modified");
  const unversioned = nodes[3]!.children![0]!;
  expect(unversioned.kind).toBe("untracked");
});

test("a partially staged file is listed under both sides, each with its own kind", () => {
  const nodes = buildChangeTree([f("/r/a.rs", "a.rs", "added", "modified")]);
  const staged = nodes.find((n) => n.key === "group:staged")!.children![0]!;
  const unstaged = nodes.find((n) => n.key === "group:unstaged")!.children![0]!;
  expect(staged.kind).toBe("added");
  // The unstaged side of a partially staged file shows the working copy's kind.
  expect(unstaged.kind).toBe("added");
});

test("directory chains compact and renamed origins read as the reference's", () => {
  const nodes = buildChangeTree([f("/r/a/b/c/x.rs", "a/b/c/x.rs", "modified", "modified")]);
  const dir = nodes[0]!.children![0]!;
  expect(dir.label).toBe("a/b/c");
  expect(dir.children![0]!.label).toBe("x.rs");
  const renamed = buildChangeTree([f("/r/x.rs", "x.rs", "renamed", null, "old.rs")]);
  expect(renamed[0]!.children![0]!.origin).toBe("- renamed from old.rs");
  const moved = buildChangeTree([f("/r/d2/y.rs", "d2/y.rs", "renamed", null, "d1/y.rs")]);
  const d2 = moved[0]!.children!.find((n) => n.key === "staged:dir:d2")!;
  expect(d2.children![0]!.origin).toBe("- moved from ../d1/y.rs");
});
