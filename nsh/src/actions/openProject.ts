/**
 * `file.openProject` ("Open…") and `workspace.open` ("Open Workspace…"),
 * ported from the reference's `workbench/shellActions.ts:21-51` (the
 * "Open Folder" dialog) and `features/app/windows.ts:537-544` ("Open
 * Workspace"): both pick a folder, then switch the window to it.
 *
 * The reference applies its "Open project in" policy afterwards
 * (`file.openProjectPath`: new window / this window / ask); this shell has ONE
 * window, so the honest form is opening in this window, the `openProject(path)`
 * switch `platform/session` already owns, as `workspaceDialog.tsx` uses it. A
 * workspace xml the server refuses is reported by that switch, not swallowed.
 *
 * The folder picker is lane 0's `pickFolder` (`src/ui/folderPicker.tsx`),
 * the default here: App.tsx registers with no argument, and the tests script
 * the picker through the same parameter.
 */
import { registerActions, type Action } from "../platform/actions";
import { pickFolder } from "../ui/folderPicker";
import { openProject } from "../platform/session";
import { projectRoot } from "../panels/projectRoot";

/** Opens the folder picker; `start` is where browsing begins, null to cancel. */
export type FolderPicker = (title: string, start?: string) => Promise<string | null>;

/** Picks a folder beside the current project, then opens the picked one. */
async function pickAndOpen(title: string, pick: FolderPicker): Promise<void> {
  const root = projectRoot();
  const path = await pick(title, root ?? undefined);
  if (!path) return;
  await openProject(path);
}

/** Registers this module's ids; the returned disposer removes them. */
export function registerOpenProjectActions(pick: FolderPicker = pickFolder): () => void {
  const actions: Action[] = [
    {
      id: "file.openProject",
      title: "Open…",
      run: () => pickAndOpen("Open Folder", pick),
    },
    {
      id: "workspace.open",
      title: "Open Workspace…",
      run: () => pickAndOpen("Open Workspace", pick),
    },
  ];
  return registerActions(actions);
}
