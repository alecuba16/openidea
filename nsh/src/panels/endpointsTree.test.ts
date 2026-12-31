/**
 * The endpoints tree, as `buildEndpointTree` nests it: the project module
 * (the reference's fallback), a file node per `.http` file, a request node
 * per parsed block.
 */
import { expect, test } from "nsh/test";
import { buildEndpointTree, filterBlocks, type HttpFile, type RequestBlock } from "./endpoints";

function block(index: number, name: string | null, method: string, url: string): RequestBlock {
  return { index, name, method, url, line: index };
}

function file(relPath: string, blocks: readonly RequestBlock[]): HttpFile {
  return { path: `/proj/${relPath}`, relPath, blocks };
}

const files = [
  file("api/login.http", [
    block(0, "Login", "POST", "https://example.com/login"),
    block(1, null, "GET", "https://example.com/me"),
  ]),
  file("api/health.http", [block(0, "Health", "GET", "https://example.com/health")]),
];

test("buildEndpointTree nests files under the project module and requests under each file", () => {
  const tree = buildEndpointTree(files, "/home/dev/proj");
  expect(tree.length).toBe(1);
  const [module] = tree;
  expect(module?.id).toBe("module:project");
  expect(module?.label).toBe("proj");
  expect(module?.children?.map((f) => f.id)).toEqual(["file:api/login.http", "file:api/health.http"]);
  expect(module?.children?.[0]?.label).toBe("login.http");
  expect(module?.children?.[0]?.children?.map((r) => r.id)).toEqual(["req:api/login.http:0", "req:api/login.http:1"]);
  // A named request shows its name, an unnamed one the reference's `path method` label.
  expect(module?.children?.[0]?.children?.[0]?.label).toBe("Login");
  expect(module?.children?.[0]?.children?.[1]?.label).toBe("GET https://example.com/me");
});

test("buildEndpointTree falls back to Project when no root is known, and shows nothing with no files", () => {
  expect(buildEndpointTree(files, null)[0]?.label).toBe("Project");
  expect(buildEndpointTree([], "/home/dev/proj")).toEqual([]);
});

test("filterBlocks matches every whitespace-separated word against the method, the url and the name", () => {
  const all = [...files[0]!.blocks, ...files[1]!.blocks];
  // The reference's `filterEndpoints` (model.ts:51-58): a word matches the
  // method, the path, the target or the handler; every word must.
  expect(filterBlocks(all, "")).toHaveLength(3);
  expect(filterBlocks(all, "login").map((b) => b.name)).toEqual(["Login"]);
  expect(filterBlocks(all, "GET").map((b) => b.url)).toEqual(["https://example.com/me", "https://example.com/health"]);
  expect(filterBlocks(all, "post login").map((b) => b.name)).toEqual(["Login"]);
  expect(filterBlocks(all, "post health")).toEqual([]);
});

test("filterBlocks keeps a file whose blocks all match, and drops it when none do", () => {
  const kept = filterBlocks(
    files.flatMap((f) => [...f.blocks]),
    "login",
  );
  expect(kept.map((b) => b.name ?? `${b.method} ${b.url}`)).toEqual(["Login"]);
  expect(
    filterBlocks(
      files.flatMap((f) => [...f.blocks]),
      "nothing-matches",
    ),
  ).toEqual([]);
});

test("the search filters the files a tree holds, keeping only the matching requests", () => {
  const visible = files
    .map((f) => ({ ...f, blocks: filterBlocks(f.blocks, "login") }))
    .filter((f) => f.blocks.length > 0);
  expect(visible.map((f) => f.relPath)).toEqual(["api/login.http"]);
  const tree = buildEndpointTree(visible, "/home/dev/proj");
  expect(tree[0]?.children).toHaveLength(1);
  expect(tree[0]?.children?.[0]?.children).toHaveLength(1);
});
