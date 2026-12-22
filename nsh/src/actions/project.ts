/**
 * The Project view's own actions, ported from the reference's
 * `features/project-tree/actions.ts`, reduced to what this port's tree can act
 * on: the row the user selected, or the file in the editor.
 */
import { registerActions, type Action } from "../platform/actions";
import { notify } from "../platform/notifications";
import { openDocument } from "../editor/EditorArea";
import { copyEntry, projectRoot, selectedPath } from "../panels/project";

/** Copy… (F5): the tree's selected row, else the open file, copies beside itself. */
async function copyElement() {
  if (!projectRoot()) return void notify({ kind: "info", text: "No project is open" });
  const path = selectedPath() ?? openDocument()?.path ?? null;
  if (!path) return void notify({ kind: "info", text: "Select a file to copy" });
  await copyEntry(path);
}

const actions: Action[] = [
  {
    id: "project.copyElement",
    title: "Copy…",
    run: () => copyElement(),
  },
];

export function registerProjectActions(): () => void {
  return registerActions(actions);
}
