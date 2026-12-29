/**
 * `project.attach` ("Attach Project…"), ported from the reference's
 * `features/app/windows.ts:480` (title `t("app.action.attachProject")`, en
 * string "Attach Project…" at `src/platform/locales/en.json:120`, `when:
 * "projectLocal && !projectOpenAsk"`): a picked folder goes over
 * `workspace_attach` (`always` / `project_host`, src-tauri/tests/commands.snap:1317),
 * then the shell re-reads the project through `project_current`, as the
 * reference's `attachProject` (windows.ts:262) does after the same wire call.
 *
 * Honest limit, stated here and in the notify after a successful attach: this
 * shell's project tree draws one root (`panels/project.tsx` lists
 * `fs_read_dir` over `projectRoot()` only, no attached-member list), so an
 * attached folder outside the primary root has no row in the tree. The attach
 * is real on the server (the workspace file records the member); the tree
 * does not pretend to draw it. A folder inside the primary root does reveal,
 * through the tree's own `revealInTree`.
 *
 * The reference's trust prompt is kept on the wire's own answer: an untrusted
 * folder fails the attach with `Trust the project before attaching it`, and a
 * light window with `Open a project before attaching a folder`, both reported
 * as notifications, never swallowed. The reference's `project.reveal` of the
 * attached path and its drop handlers (`project.attachFolder`,
 * `project.attachDroppedFolders`) stay out: the first has no row to reveal
 * outside the root, the second needs OS file drops this shell has no surface
 * for.
 *
 * The picker is injected, as lane 1's `openProject.ts` does: App.tsx owns the
 * import of `pickFolder` (`ui/folderPicker.tsx`) and passes it here, so the
 * registration hook is one line and the tests script the picker.
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { applyProjectInfo } from "../platform/session";
import { projectRoot } from "../panels/projectRoot";
import { revealInTree } from "../panels/project";

/** What `project_current` answers, as `platform/session`'s own `ProjectInfo`. */
type ProjectInfo = {
  root: string;
  name?: string;
  displayName?: string;
};

/** Opens the folder picker; `start` is where browsing begins, null to cancel. */
export type FolderPicker = (title: string, start?: string) => Promise<string | null>;

/** The reference's own title for the action. */
const TITLE = "Attach Project…";

/**
 * Whether `path` is worth attaching to `root`: a path is attachable when it is
 * non-empty and not the primary root itself (the wire answers that case
 * unchanged, and no list would show a difference).
 */
export function attachable(path: string | null, root: string | null): boolean {
  if (!path || !root) return false;
  return path.replace(/\/+$/, "") !== root.replace(/\/+$/, "");
}

/** The notice for an attach the tree cannot draw, the module header's caveat. */
export function attachNotice(path: string): string {
  return `Attached ${path}. This shell's project tree shows only the primary project, so the attached folder is not drawn.`;
}

/** Attaches `path`: the wire call, the project re-read, the honest notice. */
export async function attachProject(path: string): Promise<void> {
  try {
    await call(invoke("workspace_attach", { path }));
    const info = await call(invoke<ProjectInfo | null>("project_current", {}));
    if (info) applyProjectInfo(info);
    if (await revealInTree(path)) return;
    notify({ kind: "info", text: attachNotice(path) });
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

/** Registers this module's ids; the returned disposer removes them. */
export function registerAttachProjectActions(pick: FolderPicker): () => void {
  const actions: Action[] = [
    {
      id: "project.attach",
      title: TITLE,
      run: async () => {
        const root = projectRoot();
        if (!root) {
          // The `when` clause's spirit: without a project there is nothing to
          // attach to, so the picker never opens.
          notify({ kind: "info", text: "No project open" });
          return;
        }
        const path = await pick(TITLE, root);
        if (!path || !attachable(path, projectRoot())) return;
        await attachProject(path);
      },
    },
  ];
  return registerActions(actions);
}
