/**
 * The endpoints tree, as `buildEndpointTree` nests it: the project module
 * (the reference's fallback), a file node per `.http` file, a request node
 * per parsed block.
 */
import { expect, test } from "nsh/test";
import { buildEndpointTree, type HttpFile, type RequestBlock } from "./endpoints";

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
