/**
 * The Shelf and Stash tabs' tree shaping, tested pure: the shelf tree's rows
 * over `vcs_shelves`' own files, the stash tree's rows over `vcs_commit_files`
 * on the stash commit and its untracked parent, and the labels and directory
 * details the rows draw.
 */
import { expect, test } from "nsh/test";
import {
  baseName,
  changeRows,
  dirName,
  fileDetail,
  fileLabel,
  moduleOf,
  shelfNodes,
  stashNodes,
  type ChangeFile,
} from "./commitTrees";

test("baseName and dirName split a path as the reference's model does", () => {
  expect(baseName("a.txt")).toBe("a.txt");
  expect(baseName("src/lib/a.ts")).toBe("a.ts");
  expect(dirName("a.txt")).toBe("");
  expect(dirName("src/lib/a.ts")).toBe("src/lib");
});

test("shelfNodes roots each shelf with its files, keyed by shelf id", () => {
  const groups = shelfNodes([
    { id: "fix", name: "fix", files: [{ path: "a.txt", kind: "modified", oldPath: null }] },
    {
      id: "feat",
      name: "feat",
      files: [
        { path: "src/lib/a.ts", kind: "added", oldPath: null },
        { path: "b.txt", kind: "deleted", oldPath: null },
      ],
    },
  ]);
  expect(groups.length).toBe(2);
  const [fix, feat] = groups;
  expect(fix![0]).toEqual({ id: "fix", label: "fix", path: null, kind: null });
  expect(fix![1]).toEqual({ id: "fix\u0000a.txt", label: "a.txt", path: "a.txt", kind: "modified" });
  expect(feat![1]).toEqual({ id: "feat\u0000src/lib/a.ts", label: "a.ts", path: "src/lib/a.ts", kind: "added" });
  // The same path in two shelves is two rows, not one.
  expect(fix![1]!.id).not.toBe(feat![2]!.id);
});

test("fileLabel and fileDetail carry the base name and its directory", () => {
  expect(fileLabel("src/lib/a.ts")).toBe("a.ts");
  expect(fileDetail("src/lib/a.ts")).toBe("src/lib");
  expect(fileDetail("a.txt")).toBe("");
});

test("stashNodes roots each stash with its tracked files and an untracked group", () => {
  const groups = stashNodes(
    [
      { id: "s1", index: 0, untracked: null },
      { id: "s2", index: 1, untracked: "u2" },
    ],
    [[{ path: "a.txt", kind: "modified", oldPath: null }], [{ path: "b.txt", kind: "modified", oldPath: null }]],
    [[], [{ path: "new.txt", kind: "added", oldPath: null }]],
  );
  expect(groups.length).toBe(2);
  const [plain, withUntracked] = groups;
  expect(plain!.length).toBe(2);
  expect(plain![0]).toEqual({ id: "s1", label: "stash@{0}", path: null, kind: null });
  expect(plain![1]).toEqual({ id: "s1\u0000a.txt", label: "a.txt", path: "a.txt", kind: "modified" });
  expect(withUntracked!.length).toBe(4);
  expect(withUntracked![2]).toEqual({ id: "s2\u0000untracked", label: "Untracked Files", path: null, kind: null });
  expect(withUntracked![3]).toEqual({
    id: "s2\u0000untracked\u0000new.txt",
    label: "new.txt",
    path: "untracked\u0000new.txt",
    kind: "added",
  });
});

const file = (over: Partial<ChangeFile> = {}): ChangeFile => ({
  path: "/p/a.txt",
  relPath: "a.txt",
  staged: null,
  unstaged: null,
  renamedFrom: null,
  ...over,
});

test("changeRows groups each side by directory, compacting single-directory chains", () => {
  const rows = changeRows(
    [
      file({ path: "/p/src/lib/a.ts", relPath: "src/lib/a.ts", staged: "modified" }),
      file({ path: "/p/src/main.rs", relPath: "src/main.rs", staged: "modified" }),
      file({ path: "/p/x/y/z.ts", relPath: "x/y/z.ts", staged: "modified" }),
      file({ path: "/p/b.txt", relPath: "b.txt", unstaged: "modified" }),
    ],
    true,
  );
  const labels = rows.flatMap((r) => (r.type === "group" || r.type === "dir" ? [r.label] : []));
  expect(labels).toEqual(["Staged Changes", "src", "lib", "x/y", "Unstaged Changes"]);
  const b = rows.find((r) => r.type === "file" && r.label === "b.txt");
  expect(b && b.type === "file" ? b.side : null).toBe("unstaged");
});

test("changeRows lists flat files with their directory as detail when grouping is off", () => {
  const rows = changeRows([file({ path: "/p/src/lib/a.ts", relPath: "src/lib/a.ts", staged: "modified" })], false);
  const staged = rows.find((r) => r.type === "file");
  expect(staged && staged.type === "file" ? staged.detail : null).toBe("src/lib");
  expect(staged && staged.type === "file" ? staged.label : null).toBe("a.ts");
});

test("changeRows lists a partially staged file under both sides", () => {
  const rows = changeRows(
    [file({ path: "/p/a.txt", relPath: "a.txt", staged: "modified", unstaged: "modified" })],
    true,
  );
  const files = rows.filter((r) => r.type === "file");
  expect(files.length).toBe(2);
  expect(files.some((f) => f.type === "file" && f.side === "staged")).toBe(true);
  expect(files.some((f) => f.type === "file" && f.side === "unstaged")).toBe(true);
});

test("changeRows nests one row per module above the directory rows, loose files after", () => {
  const modules = [
    { path: "/p", name: "project" },
    { path: "/p/core", name: "core" },
  ];
  const rows = changeRows(
    [
      file({ path: "/p/core/src/a.ts", relPath: "core/src/a.ts", staged: "modified" }),
      file({ path: "/p/outside.txt", relPath: "outside.txt", staged: "modified" }),
    ],
    true,
    modules,
    true,
  );
  const labels = rows.map((r) => (r.type === "file" ? `f:${r.label}` : r.label));
  expect(labels).toEqual(["Staged Changes", "core", "src", "f:a.ts", "project", "f:outside.txt"]);
});

test("moduleOf picks the innermost module holding the path", () => {
  const modules = [
    { path: "/p", name: "project" },
    { path: "/p/core", name: "core" },
  ];
  expect(moduleOf("/p/core/src/a.ts", modules)?.name).toBe("core");
  expect(moduleOf("/p/outside.txt", modules)?.name).toBe("project");
  expect(moduleOf("/elsewhere/a.ts", modules)).toBe(null);
});
