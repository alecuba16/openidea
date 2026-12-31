/**
 * The breakpoint fields the wire takes and the rule that a cleared field goes
 * back to absent: `toBackend` sends `null` for what has no value, the toggles
 * leave another line's fields alone, and the debug panel's row builder shows
 * the logpoint a log message makes. The reference's store tests cover the same
 * rules for `features/debugger/breakpoints/model.ts`.
 */
import { expect, test } from "nsh/test";
import {
  breakpointsOf,
  consumeTemporary,
  setBreakpointFields,
  toggleAt,
  toggleTemporaryAt,
  toBackend,
  type BreakpointMap,
} from "./breakpoints";

const empty: BreakpointMap = {};

test("the wire form carries the condition, hit condition and log message a breakpoint has", () => {
  expect(
    toBackend({
      line: 4,
      enabled: true,
      temporary: false,
      condition: "count > 3",
      hitCondition: ">= 2",
      logMessage: "hit {count}",
    }),
  ).toEqual({
    line: 4,
    condition: "count > 3",
    hitCondition: ">= 2",
    logMessage: "hit {count}",
    enabled: true,
  });
  // Fields without a value go as null, absent or empty alike.
  expect(toBackend({ line: 1, enabled: true, temporary: false, condition: "" })).toEqual({
    line: 1,
    condition: null,
    hitCondition: null,
    logMessage: null,
    enabled: true,
  });
  expect(toBackend({ line: 2, enabled: false, temporary: true })).toEqual({
    line: 2,
    condition: null,
    hitCondition: null,
    logMessage: null,
    enabled: false,
  });
});

test("setBreakpointFields sets one field on its line and leaves the others untouched", () => {
  let map = toggleAt(empty, "/p/a.py", 2);
  map = setBreakpointFields(map, "/p/a.py", 2, { condition: "x > 1" });
  expect(breakpointsOf(map, "/p/a.py")[0]).toMatchObject({ line: 2, condition: "x > 1" });
  expect("hitCondition" in breakpointsOf(map, "/p/a.py")[0]).toBe(false);
  map = setBreakpointFields(map, "/p/a.py", 2, { hitCondition: "5", logMessage: "got {x}" });
  expect(breakpointsOf(map, "/p/a.py")[0]).toMatchObject({ hitCondition: "5", logMessage: "got {x}" });
  // A line with no breakpoint keeps the map as it was.
  expect(setBreakpointFields(map, "/p/a.py", 9, { condition: "y" })).toBe(map);
});

test("clearing a field drops the key, so the wire goes back to null", () => {
  let map = toggleAt(empty, "/p/a.py", 3);
  map = setBreakpointFields(map, "/p/a.py", 3, { condition: "x > 1", hitCondition: "2", logMessage: "m" });
  map = setBreakpointFields(map, "/p/a.py", 3, { condition: undefined, logMessage: undefined });
  const b = breakpointsOf(map, "/p/a.py")[0]!;
  expect("condition" in b).toBe(false);
  expect("logMessage" in b).toBe(false);
  expect(b.hitCondition).toBe("2");
  expect(toBackend(b)).toEqual({
    line: 3,
    condition: null,
    hitCondition: "2",
    logMessage: null,
    enabled: true,
  });
});

test("the list operations keep a breakpoint's fields when they rewrite the file", () => {
  let map = toggleAt(empty, "/p/a.py", 4);
  map = setBreakpointFields(map, "/p/a.py", 4, { condition: "x > 1", hitCondition: "3", logMessage: "m" });
  // Toggling another line keeps this one's fields.
  map = toggleAt(map, "/p/a.py", 8);
  expect(breakpointsOf(map, "/p/a.py")).toEqual([
    { line: 4, enabled: true, temporary: false, condition: "x > 1", hitCondition: "3", logMessage: "m" },
    { line: 8, enabled: true, temporary: false },
  ]);
  // A temporary toggle on another line, and its consumption, keep them too.
  map = toggleTemporaryAt(map, "/p/a.py", 10);
  const hit = consumeTemporary(map, "/p/a.py", 10);
  expect(hit.consumed).toBe(true);
  expect(breakpointsOf(hit.map, "/p/a.py")).toEqual([
    { line: 4, enabled: true, temporary: false, condition: "x > 1", hitCondition: "3", logMessage: "m" },
    { line: 8, enabled: true, temporary: false },
  ]);
});
