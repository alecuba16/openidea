/** The Profiler call tree's pure shape: nodes nested, hottest path expanded. */
import { expect, test } from "nsh/test";
import { callTreeItems, hottestPath, initiallyExpanded } from "./profilerTree";
import type { Profile, ProfileNode } from "./profilerTree";

const frame = (name: string, file: string | null = null) => ({ name, file, line: null, kind: "code" });
const node = (frame: number, children: number[] = []): ProfileNode => ({
  frame,
  total: 0,
  selfWeight: 0,
  children,
});

/** Node 0 is the synthetic root; 1 and 2 call 3, which calls nothing. */
const profile: Profile = {
  profiler: "cProfile",
  unit: "ms",
  mode: "cpu",
  total: 100,
  frames: [frame("all"), frame("main"), frame("helper"), frame("leaf")],
  nodes: [node(0, [1, 2]), node(1, [3]), node(2), node(3)],
  methods: [],
  calls: [],
};

test("callTreeItems roots the tree at the synthetic root's children", () => {
  const items = callTreeItems(profile);
  expect(items.map((i) => i.label)).toEqual(["main", "helper"]);
  expect(items[0]!.children!.map((c) => c.label)).toEqual(["leaf"]);
  expect(items[1]!.children).toBeUndefined();
});

test("callTreeItems ids carry the node index, as the reference's keys do", () => {
  const items = callTreeItems(profile);
  expect(items[0]!.id).toBe("n:1");
  expect(items[0]!.children![0]!.id).toBe("n:3");
});

test("hottestPath follows the heaviest child, capped at 30", () => {
  expect(hottestPath(profile, 0)).toEqual(["n:0", "n:1", "n:3"]);
  const deep: Profile = {
    ...profile,
    nodes: Array.from({ length: 40 }, (_, i) => node(0, i < 39 ? [i + 1] : [])),
  };
  expect(hottestPath(deep, 0)).toHaveLength(30);
});

test("initiallyExpanded opens the first root's hottest path", () => {
  expect(initiallyExpanded(profile)).toEqual(["n:1", "n:3"]);
});
