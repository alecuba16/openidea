import { expect, test } from "nsh/test";
import { toLensBlock, toLensRow } from "./codeLens";

// The mapping is the whole trick of the module: a lens becomes a block above
// its line, its row kept by id for the press that runs its command. Everything
// else is one backend command wrapped in a promise.

const command = { title: "Run test", command: "rust-analyzer.runSingle", arguments: ["{}"] };

test("a lens maps to a row above its line with its command", () => {
  const row = toLensRow({ range: { start: { line: 118, col: 4 }, end: { line: 118, col: 4 } }, command }, 2);
  expect(row).toEqual({ id: "lens-2", line: 118, title: "Run test", command });
  expect(toLensBlock(row!)).toEqual({ id: "lens-2", line: 118, placement: "above", height: 16 });
});

test("a lens the server could not name a command for keeps its text, pressless", () => {
  const commandless = { ...command, command: "" };
  const row = toLensRow({ range: { start: { line: 3, col: 0 }, end: { line: 3, col: 0 } }, command: commandless }, 0);
  expect(row).toEqual({ id: "lens-0", line: 3, title: "Run test", command: null });
});

test("a lens without a command at all is dropped", () => {
  expect(toLensRow({ range: { start: { line: 0, col: 0 }, end: { line: 0, col: 0 } }, command: null }, 1)).toBeNull();
});
