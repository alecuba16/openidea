/**
 * The Profiler's snapshot rules, the reference's `store.ts` and `cpuProfiles.ts`
 * as pure functions: which files open, what a snapshot's tab says, how the list
 * keeps the last few open, and the notices a profile's kind carries. Separate
 * so the rules are testable without a backend, as the other tabs modules are.
 */
import { signal } from "nsh";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { active, shown } from "../workbench/Workbench";
import { byId } from "../workbench/toolWindows";
import { projectRoot } from "../panels/projectRoot";
import type { Profile } from "./profilerTree";

/** The snapshots the Profiler keeps open at once, as the reference's store. */
export const MAX_SNAPSHOTS = 5;

/** `.pstat` is what PyCharm saves; the same extensions the reference offers. */
export const SNAPSHOT_EXTENSIONS = ["cpuprofile", "pstats", "pstat", "prof", "jfr"];

export type Snapshot = {
  id: string;
  /** The run configuration's name, or the file's base name. */
  name: string;
  createdAt: number;
  profile: Profile;
  /** Why the numbers may mislead; shown above the views. */
  notice: string | null;
  /** The file it was opened from; opening the file again replaces it. */
  path?: string;
};

/**
 * A file the Profiler opens: a V8 `.cpuprofile`, a cProfile `.pstats` / `.pstat`
 * / `.prof`, or a Java Flight Recorder `.jfr` recording.
 */
export const isSnapshotPath = (path: string) =>
  SNAPSHOT_EXTENSIONS.includes(path.split(".").pop()?.toLowerCase() ?? "");

/** The file's base name, the name the snapshot's tab carries. */
export const snapshotName = (path: string) => path.split(/[/\\]/).pop() ?? path;

/** What the profile counted, when it is not CPU samples; the tab appends it. */
export function modeLabel(profile: Profile): string | null {
  if (profile.mode === "allocations") return "Allocations";
  if (profile.mode === "liveObjects") return "Live Objects";
  return null;
}

/** The tab's label: the name, with the mode when the profile is not CPU samples. */
export function tabLabel(snapshot: Snapshot): string {
  const mode = modeLabel(snapshot.profile);
  return mode ? `${snapshot.name} · ${mode}` : snapshot.name;
}

/** The tab's tooltip: the profiler, the mode and when the snapshot was taken. */
export function tabTooltip(snapshot: Snapshot): string {
  const mode = modeLabel(snapshot.profile);
  return `${snapshot.profile.profiler}, ${mode ? `${mode}, ` : ""}${new Date(snapshot.createdAt).toLocaleTimeString()}`;
}

export type SnapshotList = {
  /** Newest first. */
  snapshots: Snapshot[];
  activeId: string | null;
  /** The ones beyond the maximum, closed by the insert. */
  dropped: Snapshot[];
};

/**
 * Adds a snapshot in front, as the reference's `addSnapshot` does: it becomes
 * the active one, a snapshot of the same file (`path`) is replaced instead of
 * duplicated, and the oldest beyond the maximum close.
 */
export function insertSnapshot(prev: readonly Snapshot[], next: Snapshot): SnapshotList {
  const same = next.path === undefined ? undefined : prev.find((x) => x.path === next.path);
  const snapshot = same ? { ...next, id: same.id } : next;
  const rest = prev.filter((x) => x !== same);
  return {
    snapshots: [snapshot, ...rest.slice(0, MAX_SNAPSHOTS - 1)],
    activeId: snapshot.id,
    dropped: rest.slice(MAX_SNAPSHOTS - 1),
  };
}

/** Closes a snapshot, as the reference's `closeSnapshot` picks what stays active. */
export function removeSnapshot(
  prev: readonly Snapshot[],
  closedId: string,
  activeId: string | null,
): { snapshots: Snapshot[]; activeId: string | null } {
  const snapshots = prev.filter((x) => x.id !== closedId);
  return { snapshots, activeId: closedId === activeId ? (snapshots[0]?.id ?? null) : activeId };
}

const ESTIMATED_TREE =
  "cProfile records callers and callees, not whole stacks: the flame graph and call tree are estimated from them. The method list is exact.";

const YAPPI_NOTICE =
  "yappi records callers and callees, not whole stacks: the flame graph and call tree are estimated from them. The method list is exact. Times are wall clock: a thread that waits counts as busy, and threads and coroutines overlap, so merged times can exceed the run's duration.";

/** The notice of a call-graph profile (cProfile, yappi): its call tree is an estimate. */
export function treeNotice(profile: Profile): string | null {
  if (profile.profiler === "yappi") return YAPPI_NOTICE;
  return profile.calls.length ? ESTIMATED_TREE : null;
}

/**
 * Whether the file has a second view to open, as the reference's
 * `allocationsOf` reads: only a JFR recording that opened with its CPU samples
 * (a second collect with `mode: "allocations"` shows what it allocated).
 */
export function opensAllocations(profile: Profile): boolean {
  return profile.profiler === "JFR" && profile.mode === "cpu";
}

/** The snapshots the panel keeps open, and which one its views show. */
export const snapshots = signal<Snapshot[]>([]);
export const activeSnapshotId = signal<string | null>(null);

let idSeq = 0;

/** Adds a profile as a snapshot, newest in front, as the reference's `addSnapshot`. */
export function addSnapshot(name: string, profile: Profile, notice: string | null, path?: string): void {
  const out = insertSnapshot(snapshots(), {
    id: `profile${++idSeq}`,
    name,
    createdAt: Date.now(),
    profile,
    notice,
    path,
  });
  snapshots.set(out.snapshots);
  activeSnapshotId.set(out.activeId);
  if (out.dropped.length) {
    const names = out.dropped.map((s) => s.name).join(", ");
    notify({ kind: "info", text: `The Profiler keeps the last ${MAX_SNAPSHOTS} snapshots open; closed ${names}` });
  }
}

/** Closes a snapshot, as the reference's `closeSnapshot`. */
export function closeSnapshot(id: string): void {
  const out = removeSnapshot(snapshots(), id, activeSnapshotId());
  snapshots.set(out.snapshots);
  activeSnapshotId.set(out.activeId);
}

/** The snapshot the panel's views show. */
export const activeSnapshot = () => snapshots().find((s) => s.id === activeSnapshotId()) ?? null;

/** The spec that opens `path`, the reference's `kind: "snapshotFile"` collect. */
function snapshotFileSpec(path: string, mode: "cpu" | "allocations" | null) {
  return { kind: "snapshotFile", path, root: projectRoot(), mode };
}

/**
 * Opens snapshot files, each as its own snapshot, as the reference's
 * `openSnapshotFiles`: `profiler_collect` per file, a JFR recording's
 * allocations as a second snapshot, and "Cannot open the profiler snapshot"
 * per failure. Returns whether any opened.
 */
export async function openSnapshotPaths(paths: readonly string[]): Promise<boolean> {
  let opened = false;
  for (const path of paths) {
    try {
      // oxlint-disable-next-line no-await-in-loop -- one snapshot per file, in the order given, as the reference opens them
      const profile = await call(invoke<Profile>("profiler_collect", { spec: snapshotFileSpec(path, null) }));
      if (opensAllocations(profile)) {
        // oxlint-disable-next-line no-await-in-loop -- the second view of the same file, after its CPU samples
        const allocations = await call(
          invoke<Profile>("profiler_collect", { spec: snapshotFileSpec(path, "allocations") }),
        ).catch(() => null);
        if (allocations) addSnapshot(snapshotName(path), allocations, null, `${path}#allocations`);
      }
      addSnapshot(snapshotName(path), profile, treeNotice(profile), path);
      opened = true;
    } catch (e) {
      notify({
        kind: "error",
        text: `Cannot open the profiler snapshot: ${e instanceof Error ? e.message : String(e)}`,
      });
    }
  }
  return opened;
}

/** Reveals the Profiler tool window, as the reference's `showProfiler` does. */
export function showProfiler(): void {
  const window = byId("profiler");
  if (!window) return;
  active.update((a) => ({ ...a, [window.anchor]: window.id }));
  shown.update((s) => ({ ...s, [window.anchor]: true }));
}
