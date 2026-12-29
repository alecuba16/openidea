/**
 * The two clone ids of the reference's `src/features/vcs/actions.tsx:615-626`:
 * `vcs.clone` "Get from Version Control…" and `vcs.cloneProject`
 * "Project from Version Control…" (File › New), both opening the port's
 * clone dialog (`cloneDialog.tsx`, the reference's `showCloneDialog`). The
 * reference passes the command palette's URL argument to the first; this
 * port does the same, as its actions carry `ctx.arg`.
 */
import { registerActions, type Action } from "../platform/actions";
import { showCloneDialog } from "../ui/cloneDialog";

const actions: Action[] = [
  {
    id: "vcs.clone",
    title: "Get from Version Control…",
    run: async (ctx) => {
      await showCloneDialog(typeof ctx.arg === "string" ? ctx.arg : "");
    },
  },
  {
    id: "vcs.cloneProject",
    title: "Project from Version Control…",
    run: async () => {
      await showCloneDialog("");
    },
  },
];

export function registerCloneActions(): () => void {
  return registerActions(actions);
}
