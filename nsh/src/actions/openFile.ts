/**
 * `file.openFile` ("Open File…"), ported from the reference's
 * `features/app/windows.ts:699-709`: `openFiles(await pickFiles(...))`, where
 * the reference's native panel picks PATHS and `openFiles` opens each as a
 * buffer. This shell's equivalent is the wave 28 file picker followed by
 * `openFile(path)` per picked path, in order; an already-open path only
 * focuses its tab, as the reference's dedupe by input does.
 *
 * The picker is injected (`registerOpenFileActions(pick)`), as
 * `openProject.ts` injects the folder picker: lane A's `pickFiles` lands in
 * its own module, so the tests script the picker and this suite runs before
 * that file exists.
 *
 * The reference's `openFiles` keeps opening after a path it could not open
 * (each open is independent); here `openFile` reports its own failure on the
 * status line, so a failure must not stop the rest and needs no second
 * notice.
 */
import { registerActions, type Action } from "../platform/actions";
import { openFile, openDocument } from "../editor/EditorArea";
import { projectRoot } from "../panels/projectRoot";
import { parentOf } from "../ui/folderBrowse";

/** Opens the file picker; `start` is where browsing begins, `[]` to cancel. */
export type FilePicker = (title: string, start?: string, extensions?: string[]) => Promise<string[]>;

/** The dialog title, the reference's `app.action.openFile` / `pickFileTitle`. */
export const OPEN_FILE_TITLE = "Open File…";

/** Where browsing begins: the focused file's directory, else the project root. */
export function openFileStart(root: string | null, focused: string | null): string | undefined {
  const dir = focused ? parentOf(focused) : null;
  return dir || root || undefined;
}

/** Picks files, then opens each picked path as a tab, in the picked order. */
async function pickAndOpen(pick: FilePicker): Promise<void> {
  const focused = openDocument();
  const paths = await pick(OPEN_FILE_TITLE, openFileStart(projectRoot(), focused?.path ?? null));
  for (const path of paths) {
    // oxlint-disable-next-line no-await-in-loop -- opens are sequential: the picked order is the tab order, and a failed open must not stop the rest
    await openFile(path);
  }
}

/** Registers this module's ids; the returned disposer removes them. */
export function registerOpenFileActions(pick: FilePicker): () => void {
  const actions: Action[] = [
    {
      id: "file.openFile",
      title: OPEN_FILE_TITLE,
      run: () => pickAndOpen(pick),
    },
  ];
  return registerActions(actions);
}
