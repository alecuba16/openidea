/** The Build tree's pure shape: root > file > message, as the reference nests. */
import { expect, test } from "nsh/test";
import { buildItems, fileGroups, messageId, ROOT_ID } from "./buildTree";
import type { BuildMessage } from "./buildTree";

const range = (line: number) => ({ start: { line, col: 0 }, end: { line, col: 0 } });
const m = (text: string, severity: BuildMessage["severity"], path: string | null, line = 1): BuildMessage => ({
  severity,
  text,
  path,
  range: path ? range(line) : null,
  code: null,
});

test("fileGroups groups by path, worst file first, messages by position", () => {
  const groups = fileGroups([
    m("w", "warning", "/a/warn.rs", 2),
    m("e", "error", "/a/err.rs", 1),
    m("e2", "error", "/a/err.rs", 5),
    m("no path", "error", null),
  ]);
  expect(groups.map((g) => g.path)).toEqual(["/a/err.rs", "/a/warn.rs"]);
  expect(groups[0]!.messages.map((x) => x.text)).toEqual(["e", "e2"]);
});

test("buildItems nests root > file > message and hangs build-level messages on the root", () => {
  const items = buildItems("Build", [m("e", "error", "/a/err.rs"), m("no path", "error", null)]);
  expect(items).toHaveLength(1);
  expect(items[0]!.id).toBe(ROOT_ID);
  expect(items[0]!.label).toBe("Build");
  const file = items[0]!.children![0]!;
  expect(file.label).toBe("err.rs");
  expect(file.children![0]!.label).toBe("e");
  const general = items[0]!.children![1]!;
  expect(general.label).toBe("no path");
  expect(general.children).toBeUndefined();
});

test("messageId keeps two messages in one file apart", () => {
  expect(messageId("/a.rs", 0)).not.toBe(messageId("/a.rs", 1));
  expect(messageId("/a.rs", 0)).not.toBe(messageId("/b.rs", 0));
});
