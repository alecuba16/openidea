/**
 * The remote file tree, as `buildFileTree` nests it: the root listing, the
 * expanded folders' children under them, an unloaded folder a lazy folder.
 */
import { expect, test } from "nsh/test";
import { buildFileTree, type RemoteEntry } from "./remoteHost";

function entry(name: string, path: string, isDir: boolean): RemoteEntry {
  return { name, path, isDir, isSymlink: false, size: 0, mtime: null, permissions: "" };
}

const listings = {
  "/": [entry("src", "/src", true), entry("README.md", "/README.md", false), entry("Cargo.toml", "/Cargo.toml", false)],
  "/src": [entry("main.rs", "/src/main.rs", false), entry("lib", "/src/lib", true)],
} as Record<string, readonly RemoteEntry[]>;

test("buildFileTree nests an expanded folder's children under it", () => {
  const tree = buildFileTree(listings, new Set(["/src"]), "/");
  expect(tree.map((i) => i.id)).toEqual(["/src", "/README.md", "/Cargo.toml"]);
  const src = tree[0];
  expect(src?.children?.map((i) => i.id)).toEqual(["/src/main.rs", "/src/lib"]);
  // A folder whose listing is not loaded stays a lazy folder, with no children.
  expect(src?.children?.[1]).toEqual({ id: "/src/lib", label: "lib", expandable: true });
});

test("buildFileTree keeps a collapsed folder expandable with no children", () => {
  const tree = buildFileTree(listings, new Set(), "/");
  expect(tree[0]).toEqual({ id: "/src", label: "src", expandable: true });
  expect(tree.find((i) => i.id === "/README.md")?.children).toBeUndefined();
});
