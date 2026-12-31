/**
 * The Shelf and Stash tabs' tree shaping, tested pure: the shelf tree's rows
 * over `vcs_shelves`' own files, the stash tree's rows over `vcs_commit_files`
 * on the stash commit and its untracked parent, and the labels and directory
 * details the rows draw.
 */
import { expect, test } from "nsh/test";
import { baseName, dirName, fileDetail, fileLabel, shelfNodes, stashNodes } from "./commitTrees";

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
