/** The Duplicates tree's pure shape: group > fragment, as the reference nests. */
import { expect, test } from "nsh/test";
import { duplicatesItems, fragmentId, groupId, summaryText } from "./duplicatesTree";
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
