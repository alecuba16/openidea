/**
 * Opens file locations printed in run and Python console output, resolving
 * relative and bare names, ported from the reference's
 * `src/features/run/navigate.ts` (origin/main de43714b98). The pieces the
 * shell has no surface for are left out: the JVM logger class hover, Ruby and
 * Python test-by-name lookups, container path mapping and the in-browser
 * debug action; `find_files` replaces the reference's `find_files_named`
 * module scoping (`indexedNamedPaths`, src/features/run/navigate.ts:41-55),
 * which needs the build model.
 */
import { openUrl } from "nsh";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { projectRoot } from "../panels/projectRoot";
import { openFile, revealLine } from "../editor/EditorArea";
import { joinPath, type FileTarget, type OutputLink } from "./outputLinks";

type DirEntry = { name: string; kind: string };

async function exists(path: string): Promise<boolean> {
  const slash = path.lastIndexOf("/");
  const dir = path.slice(0, slash) || "/";
  const name = path.slice(slash + 1);
  try {
    const entries = await call(invoke<DirEntry[]>("fs_read_dir", { path: dir }));
    return entries.some((e) => e.name === name && e.kind !== "dir");
  } catch {
    return false;
  }
}

const isAbsolutePath = (path: string) => path.startsWith("/") || /^[A-Za-z]:[\\/]/.test(path);

/** The tail count two paths share, for picking the best of several same-named files. */
function sharedTail(a: string, b: string): number {
  const x = a.split("/").reverse();
  const y = b.split("/").reverse();
  let n = 0;
  while (n < x.length && x[n] === y[n]) n++;
  return n;
}

/** The project's files named like the target: those under the printed path (a JVM frame's package directory), and the others. */
async function namedHits(target: FileTarget): Promise<{ exact: string[]; rest: string[] }> {
  const name = target.path.split("/").pop() ?? target.path;
  const hits = (await call(invoke<Array<{ path: string; relPath: string }>>("find_files", { query: name, limit: 200 })))
    .filter((m) => m.relPath.split("/").pop() === name)
    .map((m) => m.path);
  const tail = target.path.replace(/^\.?\//, "");
  const isExact = (path: string) => path === tail || path.endsWith(`/${tail}`);
  return { exact: hits.filter(isExact), rest: hits.filter((path) => !isExact(path)) };
}

/**
 * The file a bare-name target is, as the reference's `findByName`
 * (src/features/run/navigate.ts:226-242) without its package-declaration
 * check: without the workspace model the frame's class name only orders the
 * same-named files, `className` or not.
 */
async function findByName(target: FileTarget): Promise<string | null> {
  try {
    const { exact, rest } = await namedHits(target);
    if (exact.length) return exact[0]!;
    // A path of another machine (a CI job's report): the file most of its folders match.
    const shared = (path: string) => sharedTail(path, target.path);
    return rest.reduce<string | null>((a, b) => (a !== null && shared(a) >= shared(b) ? a : b), null);
  } catch {
    return null;
  }
}

/** Absolute run directory of a config (`cwd` is relative to the project root), as the reference's `runDirectory`. */
export function runDirectory(cwd: string | null | undefined): string {
  const root = projectRoot() ?? "/";
  return cwd ? joinPath(root, cwd) : root;
}

/** Try the run directory first, then the project root (e.g. Cargo in a workspace member). */
async function exactPath(path: string, cwd: string): Promise<string | null> {
  const candidate = joinPath(cwd, path);
  if (await exists(candidate)) return candidate;
  const root = projectRoot();
  if (!root || isAbsolutePath(path)) return null;
  const fromRoot = joinPath(root, path);
  return fromRoot !== candidate && (await exists(fromRoot)) ? fromRoot : null;
}

/**
 * `cwd` resolves relative paths, as the reference's `resolveTarget`
 * (src/features/run/navigate.ts:308-337) with the shell's two resolutions.
 */
export async function resolveTarget(target: FileTarget, cwd: string): Promise<string | null> {
  if (target.resolve === "path") {
    const found = await exactPath(target.path, cwd);
    if (found) return found;
    // A message can look like a directory with spaces. Try the original token before a name search.
    if (target.fallbackPath) {
      const path = target.fallbackPath;
      return (await exactPath(path, cwd)) ?? findByName({ ...target, path });
    }
  }
  return findByName(target);
}

/** Opens a console link's target: a file at its printed line, when the project has it. */
export async function openTarget(target: FileTarget, cwd: string): Promise<void> {
  const path = await resolveTarget(target, cwd);
  if (!path) {
    if (!target.className) notify({ kind: "warn", text: `File not found: ${target.path}` });
    return;
  }
  await openFile(path);
  const line = target.line;
  if (line) revealLine(line - 1);
}

/** Opens a link the console drew: a URL leaves the app, a file opens at its line. */
export async function openOutputLink(link: OutputLink, cwd: string): Promise<void> {
  if (link.kind === "url") {
    try {
      await openUrl(link.url);
    } catch (e) {
      notify({ kind: "error", text: `Cannot open link: ${String(e)}` });
    }
    return;
  }
  await openTarget(link.target, cwd);
}
