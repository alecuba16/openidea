/**
 * The workspace menu ids, ported from the reference's `features/app/windows.ts`:
 * `workspace.create` (New Workspace…) opens this port's dialog, which writes
 * through `workspace_create` and switches to the created root.
 *
 * `workspace.open` and `workspace.manage` stay unregistered (see `shell.ts`):
 * the first needs a platform folder picker this port does not have, the
 * second manages an open workspace, which no surface of this port shows.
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
