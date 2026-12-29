/**
 * The Profiler's snapshot rules: which files open, what a snapshot's tab says,
 * how the list keeps the last few, and the notices a profile's kind carries.
 */
import { expect, test } from "nsh/test";
import {
  insertSnapshot,
  isSnapshotPath,
  modeLabel,
  opensAllocations,
  removeSnapshot,
  snapshotName,
  tabLabel,
  tabTooltip,
  treeNotice,
  type Snapshot,
} from "./profilerSnapshots";

const profile = (profiler: string, mode: string, calls = 0) => ({
  profiler,
  mode,
  unit: "samples",
  total: 10,
  frames: [],
  nodes: [],
  methods: [],
  calls: new Array(calls),
});

let seq = 0;
function snapshot(over: Partial<Snapshot> = {}): Snapshot {
  return {
    id: `profile${++seq}`,
    name: "run",
    createdAt: 1_700_000_000_000,
    profile: profile("cProfile", "cpu"),
    notice: null,
    ...over,
  };
}

test("a snapshot file is told by its extension", () => {
  expect(isSnapshotPath("/tmp/out.cpuprofile")).toBe(true);
  expect(isSnapshotPath("C:\\tmp\\out.PSTATS")).toBe(true);
  expect(isSnapshotPath("dir/profile.pstats")).toBe(true);
  expect(isSnapshotPath("/tmp/recording.jfr")).toBe(true);
  expect(isSnapshotPath("/tmp/main.rs")).toBe(false);
  expect(isSnapshotPath("/tmp/no-extension")).toBe(false);
});

test("a snapshot's name is its file's base name", () => {
  expect(snapshotName("/tmp/out.cpuprofile")).toBe("out.cpuprofile");
  expect(snapshotName("C:\\tmp\\out.jfr")).toBe("out.jfr");
  expect(snapshotName("out.pstats")).toBe("out.pstats");
});

test("the mode label names what the profile counted", () => {
  expect(modeLabel(profile("JFR", "allocations"))).toBe("Allocations");
  expect(modeLabel(profile("async-profiler", "liveObjects"))).toBe("Live Objects");
  expect(modeLabel(profile("cProfile", "cpu"))).toBe(null);
});

test("a tab says the snapshot's name, with its mode when it is not CPU", () => {
  expect(tabLabel(snapshot({ name: "out.jfr", profile: profile("JFR", "allocations") }))).toBe("out.jfr · Allocations");
  expect(tabLabel(snapshot({ name: "run", profile: profile("cProfile", "cpu") }))).toBe("run");
});

test("a tab's tooltip names the profiler, the mode and when it was taken", () => {
  expect(tabTooltip(snapshot({ profile: profile("JFR", "allocations"), createdAt: 0 }))).toBe(
    "JFR, Allocations, 1:00:00 AM",
  );
  expect(tabTooltip(snapshot({ profile: profile("cProfile", "cpu"), createdAt: 0 }))).toBe("cProfile, 1:00:00 AM");
});

test("a new snapshot goes in front and becomes the active one", () => {
  const a = snapshot({ name: "a" });
  const b = snapshot({ name: "b" });
  const out = insertSnapshot([a], b);
  expect(out.snapshots.map((s) => s.name)).toEqual(["b", "a"]);
  expect(out.activeId).toBe(b.id);
  expect(out.dropped).toEqual([]);
});

test("opening the same file again replaces its snapshot instead of adding one", () => {
  const a = snapshot({ name: "a", path: "/tmp/a.cpuprofile" });
  const again = snapshot({ name: "a", path: "/tmp/a.cpuprofile" });
  const b = snapshot({ name: "b" });
  const out = insertSnapshot([a, b], again);
  // The reference keeps the replaced snapshot's id, so the tab stays where it was.
  expect(out.snapshots.map((s) => s.id)).toEqual([a.id, b.id]);
  expect(out.activeId).toBe(a.id);
});

test("beyond five snapshots the oldest close", () => {
  const list = ["a", "b", "c", "d", "e"].map((name) => snapshot({ name }));
  const out = insertSnapshot(list, snapshot({ name: "f" }));
  expect(out.snapshots.map((s) => s.name)).toEqual(["f", "a", "b", "c", "d"]);
  expect(out.dropped.map((s) => s.name)).toEqual(["e"]);
});

test("a snapshot without a path never replaces one", () => {
  const a = snapshot({ name: "a" });
  const b = snapshot({ name: "b" });
  const out = insertSnapshot([a], b);
  expect(out.snapshots.map((s) => s.name)).toEqual(["b", "a"]);
});

test("closing the active snapshot activates the newest remaining one", () => {
  const a = snapshot({ name: "a" });
  const b = snapshot({ name: "b" });
  const c = snapshot({ name: "c" });
  const out = removeSnapshot([c, b, a], b.id, b.id);
  expect(out.snapshots.map((s) => s.name)).toEqual(["c", "a"]);
  expect(out.activeId).toBe(c.id);
});

test("closing a background snapshot keeps the active one", () => {
  const a = snapshot({ name: "a" });
  const b = snapshot({ name: "b" });
  const out = removeSnapshot([b, a], a.id, b.id);
  expect(out.snapshots.map((s) => s.name)).toEqual(["b"]);
  expect(out.activeId).toBe(b.id);
});

test("closing the last snapshot leaves none active", () => {
  const a = snapshot({ name: "a" });
  const out = removeSnapshot([a], a.id, a.id);
  expect(out.snapshots).toEqual([]);
  expect(out.activeId).toBe(null);
});

test("a call-graph profile carries the estimated-tree notice", () => {
  expect(treeNotice(profile("cProfile", "cpu", 3))).toBe(
    "cProfile records callers and callees, not whole stacks: the flame graph and call tree are estimated from them. The method list is exact.",
  );
  expect(treeNotice(profile("V8", "cpu", 0))).toBe(null);
});

test("a yappi profile carries the wall-clock notice", () => {
  expect(treeNotice(profile("yappi", "cpu", 3))).toBe(
    "yappi records callers and callees, not whole stacks: the flame graph and call tree are estimated from them. The method list is exact. Times are wall clock: a thread that waits counts as busy, and threads and coroutines overlap, so merged times can exceed the run's duration.",
  );
});

test("only a JFR profile that opened with its CPU samples has an allocations view", () => {
  expect(opensAllocations(profile("JFR", "cpu"))).toBe(true);
  expect(opensAllocations(profile("JFR", "allocations"))).toBe(false);
  expect(opensAllocations(profile("cProfile", "cpu"))).toBe(false);
});
