/**
 * The window's project identity, and the one place that switches it:
 * `open_project` re-roots the backend but sends no event, so the UI only
 * follows when this module moves its signals. Limits of the switch: the open
 * tabs close first (a cancelled save leaves the project as it was), a run or
 * debug session from the old project keeps running, and diagnostics and
 * other per-path caches from it are not purged.
 */
import { computed, signal } from "nsh";
import { call, invoke } from "./ipc";
import { notify } from "./notifications";
import { projectRoot } from "../panels/project";
import { closeAllTabsForce, release } from "../editor/EditorArea";
import { openDocuments } from "../editor/tabs";

type ProjectInfo = {
  root: string;
  /** The server's own name for the project, as `project_rename` set it. */
  name?: string;
  /** The workspace-aware title the reference's window shows. */
  displayName?: string;
};

/** The open project's root path; null until a launch or a switch sets it. */
export const projectPath = signal<string | null>(null);

/** The server's name for the open project, overriding the folder's. */
export const projectNameOverride = signal<string | null>(null);

/** The project's name, as the shell's header reads it. */
export const projectName = computed(() => projectNameOverride() || nameForPath(projectPath()));

/** The last path segment, or "" when there is no project. */
export function nameForPath(path: string | null): string {
  if (!path) return "";
  return path.split("/").filter(Boolean).pop() ?? path;
}

/** Paths as the pickers and menus spell them: a trailing slash is not a different folder. */
export function sameRoot(a: string | null, b: string | null): boolean {
  if (!a || !b) return false;
  return a.replace(/\/+$/, "") === b.replace(/\/+$/, "");
}

/**
 * Switches the window's project. The tabs close first because `open_project`
 * re-roots the backend the moment it answers: a cancelled save must leave
 * the whole shell on the old project, not half of it.
 */
export async function openProject(path: string, notifySwitch = true): Promise<void> {
  // The current project is kept warm by the backend; closing its tabs first would gain nothing.
  if (sameRoot(path, projectRoot())) {
    if (notifySwitch) notify({ kind: "info", text: "Project is already open" });
    return;
  }
  // The switch must leave nothing behind, so this close takes pinned tabs
  // too, unlike the menu's Close All Tabs.
  const closed = await closeAllTabsForce();
  await release(closed);
  // A Cancel leaves the remaining tabs open: no switch, backend untouched.
  if (openDocuments().length > 0) return;
  let info: ProjectInfo;
  try {
    info = await call(invoke<ProjectInfo>("open_project", { path }));
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
    return;
  }
  if (info.root === projectRoot()) return;
  projectRoot.set(info.root);
  projectPath.set(info.root);
  applyProjectInfo(info);
  if (notifySwitch) notify({ kind: "info", text: "Project switched" });
}

/**
 * Adopts the server's own naming, as `open_project` and `project_rename`
 * answer it: the display name wins, then the plain name, and a project the
 * server names by its folder (an empty override) keeps the path-derived
 * name the header already shows.
 */
export function applyProjectInfo(info: ProjectInfo): void {
  const override = info.displayName || info.name || "";
  projectNameOverride.set(override === nameForPath(info.root) ? null : override || null);
}

/** `file.openRecentProject`'s body: the menu passes the path as `arg`. */
export async function openRecentProject(arg: unknown): Promise<void> {
  if (typeof arg !== "string") {
    notify({ kind: "error", text: "No project path passed" });
    return;
  }
  await openProject(arg);
}
