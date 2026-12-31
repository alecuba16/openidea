/**
 * The flame graph's pure shape: the layout's rectangles cover the tree under
 * the focus with the ancestors full width above it, the keyboard moves walk
 * caller, widest callee and row neighbours, and the colour slot is stable.
 */
import { expect, test } from "nsh/test";
import { colorSlot, flameLayout, flameStep, matchingFrames } from "./flame";
import type { Profile } from "./profilerTree";

const profile: Profile = {
  profiler: "cProfile",
  unit: "samples",
  mode: "cpu",
  total: 100,
  frames: [
    { name: "main", file: null, line: null, kind: "function" },
    { name: "work", file: "w.py", line: 3, kind: "function" },
    { name: "helper", file: "h.py", line: 7, kind: "function" },
  ],
  nodes: [
    { frame: 0, total: 100, selfWeight: 10, children: [1, 2] },
    { frame: 1, total: 60, selfWeight: 60, children: [] },
    { frame: 2, total: 40, selfWeight: 40, children: [] },
  ],
  methods: [],
  calls: [],
};

test("flameLayout covers the root at full width and each child its share", () => {
  const { rects, depth } = flameLayout(profile);
  expect(depth).toBe(2);
  expect(rects.length).toBe(3);
  const root = rects.find((r) => r.node === 0)!;
  expect(root.x).toBe(0);
  expect(root.width).toBe(1);
  expect(root.depth).toBe(0);
  const work = rects.find((r) => r.node === 1)!;
  expect(work.x).toBe(0);
  expect(work.width).toBeCloseTo(0.6);
  const helper = rects.find((r) => r.node === 2)!;
  expect(helper.x).toBeCloseTo(0.6);
  expect(helper.width).toBeCloseTo(0.4);
});

test("flameLayout drops frames narrower than minWidth and shows focused ancestors full width", () => {
  // helper is 40% of the root, under a 50% minimum, so only the root and work stay.
  const wide = flameLayout(profile, 0, 0.5);
  expect(wide.rects.map((r) => r.node)).toEqual([0, 1]);
  // Focusing node 1 puts the root above it at full width.
  const focused = flameLayout(profile, 1);
  const ancestor = focused.rects.find((r) => r.node === 0)!;
  expect(ancestor.depth).toBe(0);
  expect(ancestor.width).toBe(1);
  expect(focused.rects.find((r) => r.node === 1)!.depth).toBe(1);
});

test("flameStep moves shallower, deeper and along the row", () => {
  const { rects } = flameLayout(profile);
  expect(flameStep(rects, 1, "shallower")).toBe(0);
  expect(flameStep(rects, 0, "deeper")).toBe(1);
  expect(flameStep(rects, 1, "next")).toBe(2);
  expect(flameStep(rects, 2, "previous")).toBe(1);
  // No neighbour beyond the row's end keeps the current frame.
  expect(flameStep(rects, 2, "next")).toBe(2);
});

test("matchingFrames finds case-insensitive substrings, null when not searching", () => {
  expect(matchingFrames(profile, "")).toBe(null);
  expect(matchingFrames(profile, "MAIN")).toEqual(new Set([0]));
  expect(matchingFrames(profile, "hel")).toEqual(new Set([2]));
});

test("colorSlot is stable and stays in 1..4", () => {
  expect(colorSlot("main")).toBe(colorSlot("main"));
  for (const name of ["main", "work", "helper", "a", "b", "c"]) {
    const slot = colorSlot(name);
    expect(slot).toBeGreaterThanOrEqual(1);
    expect(slot).toBeLessThanOrEqual(4);
  }
});
