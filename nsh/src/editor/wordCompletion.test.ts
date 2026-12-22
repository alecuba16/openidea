import { expect, test } from "nsh/test";
import { expandAt, expandCandidates, prefixStart, type ExpandSession } from "./wordCompletion";

test("finds the prefix", () => {
  const text = "alphaOne x alphaTwo y al| alphaThree alphaOne";
  const caret = text.indexOf("|");
  const clean = text.replace("|", "");
  expect(prefixStart(clean, caret)).toBe(caret - 2);
  expect(prefixStart("a.b", 2)).toBe(2);
});

test("orders nearest first in the search direction, then other editors", () => {
  const text = "alphaOne x alphaTwo y al| alphaThree alphaOne";
  const caret = text.indexOf("|");
  const clean = text.replace("|", "");
  expect(expandCandidates(clean, caret - 2, caret, "backward", ["alphaZed"])).toEqual([
    "alphaTwo",
    "alphaOne",
    "alphaThree",
    "alphaZed",
  ]);
  expect(expandCandidates(clean, caret - 2, caret, "forward")).toEqual(["alphaThree", "alphaOne", "alphaTwo"]);
  expect(expandCandidates(clean, caret, caret, "backward")).toEqual([]);
});

test("cycles through candidates and back to the prefix", () => {
  let text = "foo fooBar fooBaz\nfo";
  let caret = 20;
  let session: ExpandSession | null = null;
  const words: string[] = [];
  for (let i = 0; i < 4; i++) {
    const next = expandAt(text, caret, "backward", [], session);
    expect(next.hint).toBeNull();
    if (next.hint !== null) return;
    text = next.text;
    caret = next.caret;
    session = next.session;
    words.push(text.split("\n")[1]!);
  }
  expect(words).toEqual(["fooBaz", "fooBar", "foo", "fo"]);
});

test("starts a fresh session when the text changed under the prefix", () => {
  const first = expandAt("foo fooBar\nfo", 14, "backward", [], null);
  expect(first.hint).toBeNull();
  if (first.hint !== null) return;
  expect(first.text.split("\n")[1]).toBe("fooBar");
  // Another edit ends the session: the press behaves as a first one does.
  const edited = first.text.replace("fooBar", "fooQux");
  const fresh = expandAt(edited, first.caret, "backward", [], null);
  expect(expandAt(edited, first.caret, "backward", [], first.session)).toEqual(fresh);
  expect(fresh).toEqual({ hint: "No suitable completions found" });
});

test("reports when nothing matches", () => {
  expect(expandAt("zzz q", 5, "backward", [], null)).toEqual({ hint: "No suitable completions found" });
  expect(expandAt("zzz q", 4, "backward", [], null)).toEqual({ hint: "No word to expand at the caret" });
});

test("completes a word prefix from a second open editor", () => {
  const next = expandAt("al", 2, "backward", ["alphaZed"], null);
  expect(next.hint).toBeNull();
  if (next.hint !== null) return;
  expect(next.text).toBe("alphaZed");
});
