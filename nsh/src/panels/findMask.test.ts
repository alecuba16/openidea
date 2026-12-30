/**
 * The file mask's share of the query the panel sends (`searchQuery` in
 * `find.tsx`, the reference's `buildQuery` in `store.ts:245`): the enabled,
 * non-empty mask goes into `include` as its one trimmed entry, everything
 * else sends none. Pure mapping, so the test needs no backend.
 */
import { expect, test } from "nsh/test";
import { maskInclude } from "./find";

test("an enabled non-empty mask becomes the query's single include entry", () => {
  expect(maskInclude({ maskEnabled: true, mask: "  *.rs  " })).toEqual(["*.rs"]);
});

test("a disabled or empty mask sends no include masks", () => {
  expect(maskInclude({ maskEnabled: false, mask: "*.rs" })).toEqual([]);
  expect(maskInclude({ maskEnabled: true, mask: "   " })).toEqual([]);
});
