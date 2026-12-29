/**
 * New Workspace… (`workspace.create`), ported from the reference's
 * `features/app/WorkspaceDialog.tsx`: name a workspace, choose its location,
 * list the projects it links, then write it with `workspace_create`.
 *
 * The port has no platform folder picker, so the reference's browse buttons
 * have no honest form and stay out: the location and the project paths are
 * typed, and `workspace_discover_projects` (Add Projects) is what finds real
 * folders under a typed root. The discovery dialog the reference opens over
 * the found projects is kept: discovery that found projects only to ignore
 * them would be a browse in disguise.
 *
 * The reference also asks about trust for every added project and can replace
 * a workspace already stored at the location. This port has no trust prompt
 * surface, so both are kept on the wire's own answers: an untrusted project
 * fails the create with `Trust the project before attaching it`, and a stored
 * workspace is offered open or replace, the two choices the wire reports.
 */
import { call, invoke, nextRequestId, IpcError } from "../platform/ipc";

type WorkspaceCreated = { root: string; workspace: Workspace; open: boolean } | string;

export type Workspace = { version: number; name: string; projects: string[] };

export type DiscoveredProject = { path: string; root: string; relative_path: string };

export type ProjectDiscovery = { direct: string[]; projects: DiscoveredProject[]; truncated: boolean };

export type Draft = {
  name: string;
  path: string;
  projects: string[];
  adding: string;
};

export type Discovery = {
  found: ProjectDiscovery;
  /** Paths linked in the form, at discovery time: the rows cannot relink them. */
  linked: string[];
  selected: Set<string>;
};

/** The last segment of a path, which is how the reference's list shows one. */
export function pathBasename(path: string): string {
  const name = path.replace(/\/+$/, "").split("/").filter(Boolean).pop();
  return name ?? path;
}

/** The parent of a path, "" at the root; the location's default is its child. */
export function pathDirname(path: string): string {
  const parts = path.replace(/\/+$/, "").split("/").filter(Boolean);
  if (parts.length <= 1) return path.startsWith("/") ? "/" : "";
  return `${path.startsWith("/") ? "/" : ""}${parts.slice(0, -1).join("/")}`;
}

/**
 * The default form, as the reference's create mode fills it: the workspace
 * goes beside the open project, the open project is its first link, and
 * without a project the form starts empty rather than inventing a root.
 */
export function defaultDraft(root: string | null): Draft {
  return {
    name: "Workspace",
    path: root ? `${pathDirname(root)}/workspace` : "",
    projects: root ? [root] : [],
    adding: "",
  };
}

/** The typed projects of a draft: the Add field counts as entered, unquoted. */
export function includedProjects(draft: Draft): string[] {
  const typed = draft.adding.trim();
  return typed ? [...new Set([...draft.projects, typed])] : [...draft.projects];
}

/** The Add field clears and takes its path into the list, empty input is a no-op. */
export function addProject(draft: Draft): Draft {
  const path = draft.adding.trim();
  if (!path) return draft;
  return { ...draft, projects: [...new Set([...draft.projects, path])], adding: "" };
}

/** The discovery's initial selection: every found project not already linked. */
export function discoverySelection(discovery: ProjectDiscovery, linked: string[]): Set<string> {
  return new Set(discovery.projects.map((p) => p.path).filter((path) => !linked.includes(path)));
}

/** The chosen discovery rows join the form, and discovery ends. */
export function applyDiscovery(draft: Draft, discovery: Discovery): { draft: Draft; discovery: null } {
  return { draft: { ...draft, projects: [...new Set([...draft.projects, ...discovery.selected])] }, discovery: null };
}

/** One Add Projects scan, the reference's browse("project") over a typed root. */
export async function discoverProjects(folders: string[]): Promise<ProjectDiscovery> {
  return call(invoke<ProjectDiscovery>("workspace_discover_projects", { request: nextRequestId(), folders }));
}

/**
 * What to do about a workspace already stored at the location, from the wire's
 * answer: open it as it is, replace it with the draft's name and projects, or
 * back to the form. Restricted Mode has no replace, as in the reference.
 */
export type ExistsChoice = { kind: "open"; root: string } | { kind: "replace" } | { kind: "back" };

/** The names the exists question shows, cut at five plus a count, as the reference does. */
export function existsSummary(workspace: Workspace): string {
  const shown = workspace.projects.slice(0, 5).map(pathBasename).join(", ");
  const rest = workspace.projects.length - 5;
  if (!workspace.projects.length) return "It has no projects.";
  return rest > 0 ? `${shown} and ${rest} more` : shown;
}

/**
 * Writes the workspace: `workspace_create` with the draft's fields. A stored
 * workspace comes back as `Exists`, which the caller resolves before another
 * create passes `replace: true`.
 */
export async function createWorkspace(draft: Draft, projects: string[], replace = false): Promise<WorkspaceCreated> {
  return call(
    invoke<WorkspaceCreated>("workspace_create", {
      path: draft.path.trim(),
      name: draft.name.trim(),
      projects,
      ...(replace ? { replace: true } : {}),
    }),
  );
}

/** Whether an error is the wire's trust refusal, so the form can name the project. */
export function isTrustRefusal(e: unknown): boolean {
  return e instanceof IpcError && e.message === "Trust the project before attaching it";
}

/**
 * The full save: create, resolve a stored workspace, and create again with
 * replace when that was chosen. Returns the root to open, or null when the
 * form stays open (back to it, or a wire error the caller reports).
 */
export async function saveWorkspace(
  draft: Draft,
  chooseExists: (root: string, workspace: Workspace, open: boolean) => Promise<ExistsChoice>,
): Promise<string | null> {
  const projects = includedProjects(draft);
  let replace = false;
  for (;;) {
    // oxlint-disable-next-line no-await-in-loop -- the retry must see the answer of the create before it
    const result = await createWorkspace(draft, projects, replace);
    if (typeof result === "string") return result;
    // oxlint-disable-next-line no-await-in-loop -- the exists question is modal and blocks the retry
    const choice = await chooseExists(result.root, result.workspace, result.open);
    if (choice.kind === "open") return choice.root;
    if (choice.kind === "back") return null;
    replace = true;
  }
}
