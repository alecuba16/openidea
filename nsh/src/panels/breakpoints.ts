/**
 * Breakpoints of the open project, ported from the reference's
 * `features/debugger/breakpoints/store.ts`: pure map operations, the per-file
 * map as a signal, and the mirroring to the backend through
 * `debug_set_breakpoints` for the file that changed. The store lives here, not
 * in the Debug panel, so the editor can read it without importing the panel.
 *
 * Breakpoints persist per project root through the shell's `Storage`, as the
 * reference's `localStorage` map does (`openidea.debugger.breakpoints:<root>`),
 * and load pushes the whole map to the backend through
 * `debug_replace_breakpoints`, the op the reference's `loadBreakpoints` ends
 * with, so a restart starts where the last one left off.
 */
import { effect, signal, Storage } from "nsh";
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "./projectRoot";

export type BreakpointEntry = {
  /** Line, 0-based as the editor's lines are. */
  line: number;
  enabled: boolean;
  /** Removed when a suspend hits it, as IDEA's temporary breakpoint is. */
  temporary: boolean;
  /** IDEA's Condition: suspends only when it holds. Absent when none. */
  condition?: string;
  /** IDEA's Hit count (`5`, `>= 3`), as the adapter reads it. Absent when none. */
  hitCondition?: string;
  /** A logpoint message with `{expression}` placeholders; logs instead of suspending. Absent when none. */
  logMessage?: string;
};

/** The breakpoints by file path, each list sorted by line. */
export type BreakpointMap = Readonly<Record<string, readonly BreakpointEntry[]>>;

const sortByLine = (list: readonly BreakpointEntry[]): BreakpointEntry[] => [...list].sort((a, b) => a.line - b.line);

/** The list of `path` in `map`, or none. */
export function breakpointsOf(map: BreakpointMap, path: string): readonly BreakpointEntry[] {
  return map[path] ?? [];
}

/**
 * Toggles a temporary breakpoint on `line`: an existing breakpoint there is
 * removed whatever its kind, and a line with none gets a temporary one, as the
 * reference's `toggleTemporaryBreakpoint` does.
 */
export function toggleTemporaryAt(map: BreakpointMap, path: string, line: number): BreakpointMap {
  const list = breakpointsOf(map, path);
  if (list.some((b) => b.line === line))
    return setFile(
      map,
      path,
      list.filter((b) => b.line !== line),
    );
  return setFile(map, path, [...list, { line, enabled: true, temporary: true }]);
}

/** Toggles a plain line breakpoint, removing whatever is on the line. */
export function toggleAt(map: BreakpointMap, path: string, line: number): BreakpointMap {
  const list = breakpointsOf(map, path);
  if (list.some((b) => b.line === line))
    return setFile(
      map,
      path,
      list.filter((b) => b.line !== line),
    );
  return setFile(map, path, [...list, { line, enabled: true, temporary: false }]);
}

export type BreakpointFields = Partial<Pick<BreakpointEntry, "condition" | "hitCondition" | "logMessage">>;

/**
 * Sets `fields` on the breakpoint of `line`: an explicit `undefined` clears
 * one, dropping its key, so the wire sends null again. A line with no
 * breakpoint keeps the map unchanged.
 */
export function setBreakpointFields(
  map: BreakpointMap,
  path: string,
  line: number,
  fields: BreakpointFields,
): BreakpointMap {
  const list = breakpointsOf(map, path);
  if (!list.some((b) => b.line === line)) return map;
  return setFile(
    map,
    path,
    list.map((b) => {
      if (b.line !== line) return b;
      const next: BreakpointEntry = { ...b };
      for (const key of ["condition", "hitCondition", "logMessage"] as const) {
        if (!(key in fields)) continue;
        const value = fields[key];
        if (value === undefined || !value.trim()) delete next[key];
        else next[key] = value;
      }
      return next;
    }),
  );
}

/** Replaces one file's list, dropping the key when it empties and sorting otherwise. */
export function setFile(map: BreakpointMap, path: string, list: readonly BreakpointEntry[]): BreakpointMap {
  const next = { ...map };
  if (!list.length) delete next[path];
  else next[path] = sortByLine(list);
  return next;
}

/**
 * A suspend at `path:line` hit a temporary breakpoint there: remove it. Returns
 * the new map, so the caller can push it, and whether one was removed.
 */
export function consumeTemporary(
  map: BreakpointMap,
  path: string,
  line: number,
): { map: BreakpointMap; consumed: boolean } {
  const hit = breakpointsOf(map, path).find((b) => b.temporary && b.line === line && b.enabled);
  if (!hit) return { map, consumed: false };
  return {
    map: setFile(
      map,
      path,
      breakpointsOf(map, path).filter((b) => b.line !== line),
    ),
    consumed: true,
  };
}

/** A breakpoint's last verification by the server: what `debug_set_breakpoints` answers. */
export type BreakpointState = { line: number; verified: boolean; message: string | null };

/** The map as the store holds it; accessors here keep reactivity in the callers. */
export const breakpoints = signal<BreakpointMap>({});

/** Each file's last verification states, indexed by path. */
export const breakpointStates = signal<Readonly<Record<string, BreakpointState[]>>>({});

/** Per-file syncs in flight, so lists reach the server in the order they were set. */
const syncChains = new Map<string, Promise<void>>();

/**
 * Pushes one file's list to the backend and records its verification states.
 * `debug_set_breakpoints` replaces the file's list, so the whole file goes each
 * time, as the desktop flushes a window's list.
 */
async function syncFile(path: string, list: readonly BreakpointEntry[]) {
  const before = syncChains.get(path) ?? Promise.resolve();
  const run = before.then(async () => {
    try {
      const states = await call(
        invoke<BreakpointState[]>("debug_set_breakpoints", { path, breakpoints: list.map(toBackend) }),
      );
      breakpointStates.update((all) => ({ ...all, [path]: states }));
    } catch (e) {
      // The server kept its old list, so the states of this one no longer apply.
      breakpointStates.update((all) => ({ ...all, [path]: [] }));
      throw e;
    }
  });
  syncChains.set(path, run);
  await run;
  if (syncChains.get(path) === run) syncChains.delete(path);
}

/** Applies `next` to the store and syncs the file it changed. */
export async function writeBreakpoints(next: BreakpointMap, path: string) {
  breakpoints.set(next);
  persistBreakpoints();
  await syncFile(path, breakpointsOf(next, path));
}

/** A breakpoint on the line the swap turns into, for the wire. */
export function toBackend(b: BreakpointEntry) {
  return {
    line: b.line,
    condition: b.condition?.trim() || null,
    hitCondition: b.hitCondition?.trim() || null,
    logMessage: b.logMessage?.trim() || null,
    enabled: b.enabled,
  };
}

// --- persistence -------------------------------------------------------------

/** The reference's own key prefix (`STORAGE_PREFIX`, store.ts:41). */
const STORAGE_PREFIX = "openidea.debugger.breakpoints:";

/** The persisted shape, kept to what this store holds: the files' lists. */
type Persisted = { files?: Record<string, unknown> };

/** The project's own storage key, as the reference's `localStorage` one is. */
function storageKey(): string {
  return STORAGE_PREFIX + (projectRoot() ?? "");
}

/** Whether the stored breakpoints were loaded for this root already. */
let loadedRoot: string | null | undefined;

function persistBreakpoints() {
  const root = projectRoot();
  if (root == null) return;
  const files: Record<
    string,
    { line: number; enabled: boolean; condition?: string; hitCondition?: string; logMessage?: string }[]
  > = {};
  for (const [path, list] of Object.entries(breakpoints())) {
    const kept = list.filter((b) => !b.temporary);
    if (kept.length)
      files[path] = kept.map((b) => ({
        line: b.line,
        enabled: b.enabled,
        ...(b.condition ? { condition: b.condition } : {}),
        ...(b.hitCondition ? { hitCondition: b.hitCondition } : {}),
        ...(b.logMessage ? { logMessage: b.logMessage } : {}),
      }));
  }
  void Storage.setItem(STORAGE_PREFIX + root, JSON.stringify({ files })).catch(() => {
    // Storage full or unavailable: the breakpoints last for the session only.
  });
}

/** The reference's own `sanitize`, kept to the fields this store holds. */
function sanitizeList(raw: unknown): BreakpointEntry[] {
  if (!Array.isArray(raw)) return [];
  return sortByLine(
    raw
      .filter((b): b is Record<string, unknown> => !!b && typeof b === "object" && Number.isInteger(b.line))
      .map((b) => ({
        line: b.line as number,
        enabled: b.enabled !== false,
        temporary: false,
        ...(typeof b.condition === "string" && b.condition ? { condition: b.condition } : {}),
        ...(typeof b.hitCondition === "string" && b.hitCondition ? { hitCondition: b.hitCondition } : {}),
        ...(typeof b.logMessage === "string" && b.logMessage ? { logMessage: b.logMessage } : {}),
      })),
  );
}

/**
 * Loads the project's stored breakpoints and pushes the whole map to the
 * backend, as the reference's `loadBreakpoints` does: `debug_replace_breakpoints`
 * followed by a per-file sync. Runs once per project root; the effect on
 * `projectRoot` calls it, and a test may pass the root to read it directly.
 */
async function loadBreakpoints(rootArg?: string) {
  const root = rootArg ?? projectRoot();
  if (loadedRoot === root) return;
  loadedRoot = root;
  let files: Record<string, BreakpointEntry[]> = {};
  if (root != null) {
    try {
      const raw = await Storage.getItem(STORAGE_PREFIX + root);
      const data = raw ? (JSON.parse(raw) as Persisted) : {};
      const lists = Object.entries(data.files ?? {})
        .map(([path, list]) => [path, sanitizeList(list)] as const)
        .filter(([, list]) => list.length);
      files = Object.fromEntries(lists);
    } catch {
      files = {};
    }
  }
  if (!Object.keys(files).length) return;
  breakpoints.set(files);
  try {
    await call(invoke<null>("debug_replace_breakpoints", { files }));
  } catch {
    // The backend keeps its own list; the store still shows the stored one.
  }
  await Promise.all(Object.keys(files).map((path) => syncFile(path, breakpointsOf(breakpoints(), path)))).catch(() => {
    // Without a backend the store still holds the stored list; the states
    // stay empty as they do when the server is unreachable.
  });
}

/** The persistence block, for tests that drive it without a backend. */
export const breakpointsForTests = { storageKey, loadBreakpoints, persistBreakpoints };

effect(() => {
  void projectRoot();
  void loadBreakpoints();
});
