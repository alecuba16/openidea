/**
 * Breakpoints of the open project, ported from the reference's
 * `features/debugger/breakpoints/store.ts`, reduced to what this port has: a
 * per-file map with a line, an enabled flag and a `temporary` flag, mirrored to
 * the backend through `debug_set_breakpoints` for the file that changed.
 *
 * Persistence is left out on purpose: the reference keeps the list in
 * localStorage per project root so it survives a restart, while this port's
 * backend answers `debug_replace_breakpoints` for a whole window and
 * `debug_breakpoint_states`. A restart starts empty, which is stated in
 * docs/parity-status.md rather than hidden.
 */

export type BreakpointEntry = {
  /** Line, 0-based as the editor's lines are. */
  line: number;
  enabled: boolean;
  /** Removed when a suspend hits it, as IDEA's temporary breakpoint is. */
  temporary: boolean;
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

/** A breakpoint on the line the swap turns into, for the wire. */
export function toBackend(b: BreakpointEntry) {
  return {
    line: b.line,
    condition: null,
    hitCondition: null,
    logMessage: null,
    enabled: b.enabled,
  };
}
