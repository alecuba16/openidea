import { describe, expect, test } from "nsh/test";
import { customRegions, regionMarker } from "./customRegion";

const SLASHES = { line: "//" };
const HASH = {} as const;
const BLOCK = { block: { open: "/*", close: "*/" } };
const FOLDS = { line: "//", block: { open: "<!--", close: "-->" } };

describe("regionMarker", () => {
  test("line-comment start and end", () => {
    expect(regionMarker("//region Name", SLASHES)).toEqual({ start: true, name: "Name" });
    expect(regionMarker("//endregion", SLASHES)).toEqual({ start: false });
  });

  test("#region forms match without tokens (C#, Python)", () => {
    expect(regionMarker("#region Name", HASH)).toEqual({ start: true, name: "Name" });
    expect(regionMarker("#endregion", HASH)).toEqual({ start: false });
    expect(regionMarker("#region", HASH)).toEqual({ start: true, name: "" });
  });

  test("editor-fold with desc", () => {
    expect(regionMarker('// <editor-fold desc="X">', SLASHES)).toEqual({ start: true, name: "X" });
    expect(regionMarker("// </editor-fold>", SLASHES)).toEqual({ start: false });
  });

  test("block-comment form needs the close token", () => {
    expect(regionMarker("/* region Name */", BLOCK)).toEqual({ start: true, name: "Name" });
    expect(regionMarker("/* region Name", BLOCK)).toBe(null);
    expect(regionMarker("/** region Name */", BLOCK)).toEqual({ start: true, name: "Name" });
  });

  test("html fold comments go through the block tokens", () => {
    expect(regionMarker('<!-- <editor-fold desc="X"> -->', FOLDS)).toEqual({ start: true, name: "X" });
  });

  test("code that merely mentions region is not a marker", () => {
    expect(regionMarker("let region = 1;", SLASHES)).toBe(null);
    expect(regionMarker("// regions of the file", SLASHES)).toBe(null);
  });

  test("quoted region names lose their quotes", () => {
    expect(regionMarker('//region "My Region"', SLASHES)).toEqual({ start: true, name: "My Region" });
  });
});

describe("customRegions", () => {
  test("pairs start and end markers, 1-based lines", () => {
    const text = ["const a = 1;", "//region Name", "const b = 2;", "//endregion"].join("\n");
    expect(customRegions(text, SLASHES)).toEqual([{ name: "Name", startLine: 2, endLine: 4 }]);
  });

  test("unnamed region keeps an empty name", () => {
    const text = ["//region", "//endregion"].join("\n");
    expect(customRegions(text, SLASHES)).toEqual([{ name: "", startLine: 1, endLine: 2 }]);
  });

  test("unclosed start marker is dropped", () => {
    const text = ["//region A", "//region B", "//endregion"].join("\n");
    expect(customRegions(text, SLASHES)).toEqual([{ name: "B", startLine: 2, endLine: 3 }]);
  });

  test("end marker with no start is ignored", () => {
    const text = ["//endregion", "//region A", "//endregion"].join("\n");
    expect(customRegions(text, SLASHES)).toEqual([{ name: "A", startLine: 2, endLine: 3 }]);
  });

  test("nested pair closes inner first", () => {
    const text = ["//region Outer", "//region Inner", "//endregion", "//endregion"].join("\n");
    expect(customRegions(text, SLASHES)).toEqual([
      { name: "Outer", startLine: 1, endLine: 4 },
      { name: "Inner", startLine: 2, endLine: 3 },
    ]);
  });

  test("editor-fold pair and #region pair", () => {
    const folds = ['// <editor-fold desc="X">', "// </editor-fold>"].join("\n");
    expect(customRegions(folds, SLASHES)).toEqual([{ name: "X", startLine: 1, endLine: 2 }]);
    const hash = ["#region Preamble", "#endregion"].join("\n");
    expect(customRegions(hash, HASH)).toEqual([{ name: "Preamble", startLine: 1, endLine: 2 }]);
  });
});
