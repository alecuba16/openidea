/**
 * The Logcat line model the panel filters with, ported from the reference's
 * `src/features/logcat/model.ts` (its `LEVELS` order and `filterLines`), over
 * the query language `logcatQuery.ts` carries.
 */
import { compileQuery as compileQueryFor, withMine, mineUse } from "./logcatQuery";

/** A logcat level, as `android_logcat`'s `onLines` batches carry it (camelCase over the wire). */
export type LogcatLevel = "verbose" | "debug" | "info" | "warn" | "error" | "fatal" | "unknown";

/** One streamed log line, as `android_logcat`'s `onLines` batches carry it. */
export type LogcatLine = {
  time: string;
  pid: number;
  tid: number;
  level: LogcatLevel;
  tag: string;
  message: string;
  processName?: string | null;
};

/** Severity order, least severe first; `unknown` last so it is never hidden. */
export const LEVELS: readonly LogcatLevel[] = ["verbose", "debug", "info", "warn", "error", "fatal", "unknown"];

/**
 * Lines at or above `min`, then only those the query accepts (see
 * `logcatQuery.ts`); `mine` is `package:mine`, and `age:` counts back from `at`.
 */
export function filterLines(
  lines: readonly LogcatLine[],
  min: LogcatLevel,
  query: string,
  mine: readonly string[] = [],
  at = Date.now(),
): LogcatLine[] {
  const floor = LEVELS.indexOf(min);
  const filter = compileQueryFor(query, mine);
  if (floor === 0 && !query.trim()) return [...lines];
  const kept: LogcatLine[] = [];
  for (const line of lines) {
    if (LEVELS.indexOf(line.level) >= floor && filter.test(line, at)) kept.push(line);
  }
  return kept;
}
export { compileQueryFor as compileQuery, withMine, mineUse };
