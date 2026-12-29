/**
 * The Profiler's menu ids the reference's `features/profiler/index.ts`
 * registers: `profiler.openSnapshot` ("Open Snapshot…"), which opens a
 * `.cpuprofile` / `.pstats` / `.pstat` / `.prof` / `.jfr` file as a snapshot,
 * and the hidden `profiler.openInProfiler`, which opens the paths it was
 * invoked with.
 *
 * The file choice is honest: this shell has no platform file picker, so the
 * action lists the project's snapshot files over `find_files` and offers them
 * in the shell's `pickOne`, then falls back to `promptText` for a path outside
 * the project (the reference's "All files" filter). The reference's
 * `profiler.showCpuProfiles` is not registered: it takes a debugger page's
 * recordings as its argument, and no ported feature passes them.
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke } from "../platform/ipc";
import { pickOne, type PickItem } from "../ui/pickOne";
import { promptText } from "../editor/promptText";
import { openSnapshotPaths, showProfiler, isSnapshotPath, SNAPSHOT_EXTENSIONS } from "../panels/profilerSnapshots";

type FileMatch = { path: string; relPath: string };

/** The project's snapshot files, one row each for the picker. */
async function projectSnapshotFiles(): Promise<Array<PickItem<string>>> {
  const found = await Promise.all(
    SNAPSHOT_EXTENSIONS.map((ext) =>
      call(invoke<FileMatch[]>("find_files", { query: `.${ext}`, limit: 200 })).catch(() => [] as FileMatch[]),
    ),
  );
  const seen = new Set<string>();
  return found
    .flat()
    .filter((m) => {
      if (seen.has(m.path)) return false;
      seen.add(m.path);
      return isSnapshotPath(m.path);
    })
    .map((m) => ({ key: m.path, label: m.relPath, detail: m.path, value: m.path }));
}

/**
 * The paths to open, the reference's `snapshotPaths`: the argument's when the
 * action carries one, else the picker's, else the typed one.
 */
async function snapshotPaths(arg: unknown): Promise<string[]> {
  if (typeof arg === "string") return [arg];
  if (Array.isArray(arg)) return arg.filter((p): p is string => typeof p === "string");
  const found = await projectSnapshotFiles();
  const picked = await pickOne({
    title: "Open Snapshot",
    items: found,
    empty: "No snapshot files in the project",
  });
  if (picked) return [picked];
  // The picker dismissed: a path can still be typed, as the reference's
  // "All files" filter opens a file the picker never listed.
  const result = await promptText({
    title: "Open Snapshot",
    description: "A .cpuprofile, .pstats, .prof or .jfr file, by its path",
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { placeholder: "/path/to/profile.cpuprofile", required: true },
  });
  if (result.action !== "ok") return [];
  const typed = result.value?.trim();
  return typed ? [typed] : [];
}

const actions: Action[] = [
  {
    id: "profiler.openSnapshot",
    title: "Open Snapshot…",
    run: async () => {
      const paths = await snapshotPaths(undefined);
      if (!paths.length) return;
      if (await openSnapshotPaths(paths)) showProfiler();
    },
  },
  {
    id: "profiler.openInProfiler",
    title: "Open in Profiler",
    run: async (ctx) => {
      const arg = ctx.arg;
      if (arg === undefined) return;
      const paths =
        typeof arg === "string"
          ? [arg]
          : Array.isArray(arg)
            ? arg.filter((p): p is string => typeof p === "string")
            : [];
      if (!paths.length) return;
      if (await openSnapshotPaths(paths)) showProfiler();
    },
  },
];

/** Registers this module's ids; the returned disposer removes them. */
export function registerProfilerActions(): () => void {
  return registerActions(actions);
}
