/**
 * `welcome.recentProjects` ("Manage Projects…"), ported from the reference's
 * `features/welcome/index.ts:28-36`: File › Open Recent, a chooser over
 * `recent_projects` that opens the picked project. The reference draws a
 * popup (`RecentProjectsPopup.tsx`, header "Recent Projects", the open
 * project hidden by its `exclude`); this port has the same chooser-plus-open
 * shape `workspaceDialog.tsx` and `pickOne` give every list choice: the
 * picker offers the rows, `openProject` switches through `open_project`.
 *
 * Left out, because no surface here owns them: the popup's per-row context
 * menu (remove, copy path, new window, groups), the branch avatar colours and
 * the relative "opened when" column; the branch rides the row's detail line
 * instead. A missing project keeps its row with the reference's own
 * unavailable wording, and opening it reports what the backend answers.
 */
import { call, invoke } from "../platform/ipc";
import { registerActions, type Action } from "../platform/actions";
import { notify } from "../platform/notifications";
import { pickOne, type PickItem } from "../ui/pickOne";
import { openProject, sameRoot } from "../platform/session";
import { projectRoot } from "../panels/projectRoot";

/** A recent project as `recent_projects` lists it (the wire's camelCase). */
export type RecentProject = {
  path: string;
  name: string;
  openedAtMs: number | null;
  branch: string | null;
  missing?: boolean;
};

/** One chooser row: the project's own name, its path (and branch) beside it. */
export function recentRows(projects: RecentProject[], open: string | null): Array<PickItem<string>> {
  return projects
    .filter((p) => !sameRoot(p.path, open))
    .map((p) => ({
      key: p.path,
      label: p.name,
      detail: p.missing ? `${p.path} (unavailable)` : p.branch ? `${p.path} (${p.branch})` : p.path,
      value: p.path,
    }));
}

/** File › Open Recent: the reference's popup as this port's picker. */
async function chooseRecentProject(): Promise<void> {
  let projects: RecentProject[];
  try {
    projects = await call(invoke<RecentProject[]>("recent_projects"));
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
    return;
  }
  const rows = recentRows(projects, projectRoot());
  if (!rows.length) {
    notify({ kind: "info", text: "No recent projects" });
    return;
  }
  const picked = await pickOne({ title: "Recent Projects", items: rows, empty: "No recent projects" });
  if (picked) await openProject(picked);
}

const actions: Action[] = [
  {
    id: "welcome.recentProjects",
    title: "Manage Projects…",
    run: () => chooseRecentProject(),
  },
];

/** Registers this module's ids; the returned disposer removes them. */
export function registerWelcomeActions(): () => void {
  return registerActions(actions);
}
