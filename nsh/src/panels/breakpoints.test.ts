/**
 * The project's breakpoint lists: the temporary toggle, the plain toggle and
 * the consumption a breakpoint stop does, as the reference's store tests them.
 */
import { expect, test } from "nsh/test";
import {
  breakpointsOf,
  consumeTemporary,
  setFile,
  toBackend,
  toggleAt,
  toggleTemporaryAt,
  type BreakpointMap,
} from "./breakpoints";

const empty: BreakpointMap = {};

test("a temporary toggle adds a temporary breakpoint and removes what is there", () => {
  const one = toggleTemporaryAt(empty, "/p/a.py", 6);
  expect(breakpointsOf(one, "/p/a.py")).toEqual([{ line: 6, enabled: true, temporary: true }]);
  // Toggling again removes it, whatever kind it is.
  expect(toggleTemporaryAt(one, "/p/a.py", 6)).toEqual({});
  const plain = toggleAt(empty, "/p/a.py", 6);
  expect(breakpointsOf(plain, "/p/a.py")[0]).toMatchObject({ temporary: false });
  expect(toggleTemporaryAt(plain, "/p/a.py", 6)).toEqual({});
});

test("lists are sorted by line and an emptied file leaves the map", () => {
  let map = toggleAt(empty, "/p/a.py", 10);
  map = toggleAt(map, "/p/a.py", 2);
  map = toggleTemporaryAt(map, "/p/a.py", 6);
  expect(breakpointsOf(map, "/p/a.py").map((b) => b.line)).toEqual([2, 6, 10]);
  expect(breakpointsOf(map, "/p/other.py")).toEqual([]);
  map = setFile(map, "/p/a.py", []);
  expect(map).toEqual({});
  expect("/p/a.py" in map).toBe(false);
});

test("a breakpoint stop spends a temporary breakpoint and leaves the rest", () => {
  let map = toggleAt(empty, "/p/a.py", 6);
  map = toggleTemporaryAt(map, "/p/a.py", 9);
  const hit = consumeTemporary(map, "/p/a.py", 9);
  expect(hit.consumed).toBe(true);
  expect(breakpointsOf(hit.map, "/p/a.py").map((b) => b.line)).toEqual([6]);
  // A plain breakpoint is not spent, and a line with nothing answers false.
  expect(consumeTemporary(hit.map, "/p/a.py", 6)).toEqual({ map: hit.map, consumed: false });
  expect(consumeTemporary(hit.map, "/p/a.py", 99).consumed).toBe(false);
  expect(consumeTemporary(hit.map, "/p/missing.py", 9).consumed).toBe(false);
});

test("the wire form carries the line and enabled flag the backend takes", () => {
  expect(toBackend({ line: 4, enabled: false, temporary: true })).toEqual({
    line: 4,
    condition: null,
    hitCondition: null,
    logMessage: null,
    enabled: false,
  });
});
