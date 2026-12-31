/**
 * The project's breakpoint lists: the temporary toggle, the plain toggle and
 * the consumption a breakpoint stop does, as the reference's store tests them,
 * and the per-root persistence the reference's `localStorage` map is.
 */
import { Storage } from "nsh";
import { expect, test } from "nsh/test";
import { projectRoot } from "./projectRoot";
import {
  breakpoints,
  breakpointsForTests,
  breakpointsOf,
  consumeTemporary,
  setFile,
  toBackend,
  toggleAt,
  toggleTemporaryAt,
  writeBreakpoints,
  type BreakpointMap,
} from "./breakpoints";

/** The reference's own key prefix, as the store builds its `localStorage` keys. */
const KEY = (root: string) => `openidea.debugger.breakpoints:${root}`;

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

test("a write persists the project's breakpoints under the reference's key", async () => {
  const root = "/tmp/bp-persist";
  projectRoot.set(root);
  await Storage.removeItem(breakpointsForTests.storageKey());
  breakpoints.set({});
  await writeBreakpoints(toggleAt({}, "/p/a.py", 6), "/p/a.py").catch(() => {
    // The scripted backend is absent here; the write still persists.
  });
  const raw = await Storage.getItem(breakpointsForTests.storageKey());
  expect(JSON.parse(raw ?? "{}")).toEqual({
    files: { "/p/a.py": [{ line: 6, enabled: true }] },
  });
});

test("a load reads them back, spending nothing and sorting by line", async () => {
  const root = "/tmp/bp-persist-load";
  await Storage.setItem(
    KEY(root),
    JSON.stringify({
      files: {
        "/p/a.py": [
          { line: 10, enabled: false, condition: "x > 1" },
          { line: 2 },
          { line: 7, logMessage: "hit {x}" },
          { line: "not a line", enabled: true },
          "not an entry",
        ],
      },
    }),
  );
  breakpoints.set({});
  await breakpointsForTests.loadBreakpoints(root);
  expect(breakpointsOf(breakpoints(), "/p/a.py")).toEqual([
    { line: 2, enabled: true, temporary: false },
    { line: 7, enabled: true, temporary: false, logMessage: "hit {x}" },
    { line: 10, enabled: false, temporary: false, condition: "x > 1" },
  ]);
});
