/**
 * The doc-comment fold computation behind "Collapse Doc Comments" /
 * "Expand Doc Comments": the comment-kind folds minus the file header,
 * folded or unfolded over the current folded set.
 */
import { expect, test } from "nsh/test";
import { docCommentFolds, foldsAfterDocCommentFold, type KindedFoldRange } from "./docComments";

const C = (startLine: number, endLine: number, kind: KindedFoldRange["kind"] = "comment"): KindedFoldRange => ({
  startLine,
  endLine,
  kind,
});

test("collapse folds every doc comment and keeps the other folded ranges", () => {
  const doc = [C(0, 2), C(5, 7)];
  const folded = [{ startLine: 10, endLine: 20 }];
  expect(foldsAfterDocCommentFold(folded, doc, true)).toEqual([
    { startLine: 0, endLine: 2 },
    { startLine: 5, endLine: 7 },
    { startLine: 10, endLine: 20 },
  ]);
});

test("collapse does not duplicate a doc comment that is folded already", () => {
  const doc = [C(0, 2)];
  expect(foldsAfterDocCommentFold([C(0, 2)], doc, true)).toEqual([{ startLine: 0, endLine: 2 }]);
});

test("expand unfolds only the doc comments", () => {
  const doc = [C(0, 2), C(5, 7)];
  const folded = [C(0, 2), C(5, 7), { startLine: 10, endLine: 20 }];
  expect(foldsAfterDocCommentFold(folded, doc, false)).toEqual([{ startLine: 10, endLine: 20 }]);
});

test("the file header comment is not a doc fold", () => {
  const lines = ["// the header", "", "fn main() {}"];
  const folds = [C(0, 0), C(3, 5)];
  const out = docCommentFolds(folds, lines, { line: "//", block: ["/*", "*/"] });
  expect(out).toEqual([{ startLine: 3, endLine: 5 }]);
});

test("a comment the first code line does not outrank stays a doc fold", () => {
  const lines = ["fn main() {}", "// trailing doc", "// second line"];
  const folds = [C(1, 2)];
  const out = docCommentFolds(folds, lines, { line: "//", block: ["/*", "*/"] });
  expect(out).toEqual([{ startLine: 1, endLine: 2 }]);
});

test("a shebang keeps the header comment a header", () => {
  const lines = ["#!/bin/sh", "# the header", "echo hi"];
  const folds = [C(1, 1)];
  const out = docCommentFolds(folds, lines, { line: "#", block: null });
  expect(out).toEqual([]);
});

test("a docstring opening the file is a doc fold, not a header", () => {
  const lines = ['"""Module doc."""', "x = 1"];
  const folds = [C(0, 0)];
  const out = docCommentFolds(folds, lines, { line: "#", block: null });
  expect(out).toEqual([{ startLine: 0, endLine: 0 }]);
});

test("only comment-kind folds count", () => {
  const lines = ["fn main() {}"];
  const folds = [C(0, 0, "region"), C(1, 2, "imports"), C(3, 4)];
  const out = docCommentFolds(folds, lines, { line: "//", block: ["/*", "*/"] });
  expect(out).toEqual([{ startLine: 3, endLine: 4 }]);
});
