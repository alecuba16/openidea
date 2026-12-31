/** The Duplicates tree's pure shape: group > fragment, as the reference nests. */
import { expect, test } from "nsh/test";
import { describeScope, duplicatesItems, fragmentId, groupId, scopeOf, summaryText } from "./duplicatesTree";
import type { DuplicateGroup, DuplicatesReport } from "./duplicatesTree";

const range = (line: number) => ({ start: { line, col: 0 }, end: { line, col: 0 } });
const fragment = (path: string, line: number) => ({
  path: `/a/${path}`,
  relPath: path,
  range: range(line),
  text: "let x = 1;",
});
const group = (tokens: number, fragments: ReturnType<typeof fragment>[]): DuplicateGroup => ({
  tokens,
  lines: 3,
  language: "Rust",
  fragments,
});

test("groupId and fragmentId stay unique across groups and fragments", () => {
  expect(groupId(0)).not.toBe(groupId(1));
  expect(fragmentId(0, 0)).not.toBe(fragmentId(0, 1));
  expect(fragmentId(0, 0)).not.toBe(fragmentId(1, 0));
});

test("duplicatesItems nests group > fragment with the reference's labels", () => {
  const items = duplicatesItems([group(60, [fragment("lib.rs", 12), fragment("main.rs", 30)])]);
  expect(items).toHaveLength(1);
  expect(items[0]!.id).toBe("g:0");
  expect(items[0]!.label).toBe("2 occurrences · 3 lines");
  expect(items[0]!.children!.map((c) => c.label)).toEqual(["lib.rs:13", "main.rs:31"]);
});

test("summaryText pluralises and flags stopped and truncated runs", () => {
  const base: DuplicatesReport = {
    groups: [],
    files: 0,
    tokens: 0,
    truncated: false,
    cancelled: false,
    elapsedMs: 0,
  };
  expect(summaryText({ ...base, groups: [group(1, [])], files: 1, tokens: 60 })).toBe(
    "1 duplicate group in 1 files (60 tokens)",
  );
  expect(summaryText({ ...base, groups: [group(1, [])], files: 1, tokens: 60, truncated: true })).toBe(
    "1+ duplicate group in 1 files (60 tokens) (truncated)",
  );
  expect(summaryText({ ...base, groups: [group(1, [])], files: 1, tokens: 60, cancelled: true })).toBe(
    "1 duplicate group in 1 files (60 tokens) (stopped)",
  );
});

test("scopeOf builds the wire's SearchScope from each choice, as the reference's resolveScope", () => {
  expect(scopeOf("project", { directory: "", file: null, changed: [] })).toEqual({ kind: "project" });
  expect(scopeOf("directory", { directory: "/proj/src", file: null, changed: [] })).toEqual({
    kind: "directory",
    path: "/proj/src",
  });
  // A blank directory is nothing to scan, the reference's "Choose a directory".
  expect(scopeOf("directory", { directory: "   ", file: null, changed: [] })).toBeNull();
  expect(scopeOf("file", { directory: "", file: "/proj/a.rs", changed: [] })).toEqual({
    kind: "files",
    paths: ["/proj/a.rs"],
  });
  expect(scopeOf("file", { directory: "", file: null, changed: [] })).toBeNull();
  expect(scopeOf("changed", { directory: "", file: null, changed: ["/proj/a.rs", "/proj/b.rs"] })).toEqual({
    kind: "files",
    paths: ["/proj/a.rs", "/proj/b.rs"],
  });
  // No uncommitted files is nothing to scan, the reference's message.
  expect(scopeOf("changed", { directory: "", file: null, changed: [] })).toBeNull();
});

test("describeScope names each scope as the reference's status line reads it", () => {
  const root = "/proj";
  expect(describeScope("directory", { kind: "directory", path: "/proj/src/app" }, root)).toBe("Directory src/app");
  expect(describeScope("directory", { kind: "directory", path: "/elsewhere/x" }, root)).toBe("Directory /elsewhere/x");
  expect(describeScope("file", { kind: "files", paths: ["/proj/src/a.rs"] }, root)).toBe("File src/a.rs");
  expect(describeScope("changed", { kind: "files", paths: ["/proj/a.rs"] }, root)).toBe("1 uncommitted file");
  expect(describeScope("changed", { kind: "files", paths: ["/proj/a.rs", "/proj/b.rs"] }, root)).toBe(
    "2 uncommitted files",
  );
});
