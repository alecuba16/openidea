import { expect, test } from "nsh/test";
import { definitionSnippet } from "./definitionPeek";

const text = Array.from({ length: 20 }, (_, i) => `line ${i + 1}`).join("\n");

test("shows the definition's line with two lines around it", () => {
  const snippet = definitionSnippet(text, 9, 9);
  expect(snippet.split("\n")).toEqual(["line 8", "line 9", "line 10", "line 11", "line 12", "line 13", "line 14"]);
});

test("keeps the start inside the file near its top", () => {
  expect(definitionSnippet(text, 0, 0).split("\n")[0]).toBe("line 1");
});

test("keeps the end inside the file near its bottom", () => {
  const lines = definitionSnippet(text, 19, 19).split("\n");
  expect(lines[lines.length - 1]).toBe("line 20");
});

test("a range takes its own lines plus the surroundings", () => {
  const lines = definitionSnippet(text, 5, 8).split("\n");
  expect(lines[0]).toBe("line 4");
  expect(lines[lines.length - 1]).toBe("line 11");
});

test("an empty file shows nothing", () => {
  expect(definitionSnippet("", 0, 0)).toBe("");
});
