/**
 * The workspace menu ids, ported from the reference's `features/app/windows.ts`:
 * `workspace.create` (New Workspace…) opens this port's dialog, which writes
 * through `workspace_create` and switches to the created root.
 *
 * `workspace.open` (Open Workspace…) is registered in `openProject.ts`, over
 * the wave 26 folder picker; `workspace.manage` stays unregistered (see
 * `shell.ts`): it manages an open workspace, which no surface of this port
 * shows.
 */
import { registerActions, type Action } from "../platform/actions";
import { openWorkspaceDialog } from "../ui/workspaceDialog";

const actions: Action[] = [
  {
    id: "workspace.create",
    title: "New Workspace…",
    run: () => openWorkspaceDialog(),
  },
];

/** Registers this module's ids; the returned disposer removes them. */
export function registerWorkspaceActions(): () => void {
  return registerActions(actions);
}
