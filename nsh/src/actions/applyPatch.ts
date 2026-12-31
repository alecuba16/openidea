/**
 * `vcs.applyPatch` ("Apply Patch…"), ported from the reference's
 * `showApplyPatch("file")` (`src/features/vcs/patches.tsx:488`): pick a file
 * with the reference's `Patch` filter, read it over `vcs_read_patch`, then
 * apply. The apply is the clipboard variant's wire and notifications
 * (`vcs.applyPatchFromClipboard`, `src/actions/shell.ts:925`):
 * `vcs_apply_patch { repo: null, patch, paths: null }`, then `Applied to N
 * file(s)` or `Applied, with N conflicting file(s)`.
 *
 * The filter names `patch` and `diff` but a chosen file with another
 * extension is still read and applied: the reference's native panel may let
 * any file through, and the backend judges the text, not the name.
 *
 * Not ported from the reference's ApplyPatchDialog (`patches.tsx:726`), one
 * clause each: the file list with per-file include toggles, because this
 * port has no staging surface to exclude against; the repository choice,
 * because the clipboard variant already applies to the project's own
 * repository (`repo: null`); the changelist field, because the port has no
 * changelist store to assign; the path mappings, because nothing here maps
 * between trees; and the preview pane, because the patch text is applied
 * whole and reporting the outcome is what this shell can do honestly.
 *
 * The picker is injected (`registerApplyPatchActions(pick)`), as
 * `openProject.ts` injects the folder picker, with lane A's `pickFile`
 * (`src/ui/folderPicker.tsx`) as the default: the tests script the picker
 * through the same parameter.
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { projectRoot } from "../panels/projectRoot";
import { parentOf } from "../ui/folderBrowse";
import { pickFile } from "../ui/folderPicker";
import { openDocument } from "../editor/EditorArea";

/** Picks a file; `start` is where browsing begins, null to cancel. */
export type PatchPicker = (title: string, start?: string, extensions?: string[]) => Promise<string | null>;

/** The action's title, the reference's own string (`historyActions.tsx:898`). */
export const APPLY_PATCH_TITLE = "Apply Patch…";

/** The reference's `Patch` filter: what the picker offers first. */
export const PATCH_EXTENSIONS = ["patch", "diff"];

type ApplyOutcome = { applied: string[]; conflicts: string[] };

/** Where browsing begins: the focused file's directory, else the project root. */
export function applyPatchStart(root: string | null, focused: string | null): string | undefined {
  const dir = focused ? parentOf(focused) : null;
  return dir || root || undefined;
}

/**
 * Picks the patch file, reads it, then applies it. Cancel picks nothing, an
 * unreadable file reports the wire's own refusal, and an empty file says so
 * without calling apply, as the reference's own empty check does.
 */
async function pickReadAndApply(pick: PatchPicker): Promise<void> {
  const focused = openDocument();
  const path = await pick(APPLY_PATCH_TITLE, applyPatchStart(projectRoot(), focused?.path ?? null), PATCH_EXTENSIONS);
  if (!path) return;
  let patch: string;
  try {
    patch = await call(invoke<string>("vcs_read_patch", { path }));
  } catch (e) {
    // The reference reports "Cannot read the patch"; runAction would only
    // log, so this notification is what the user sees.
    notify({ kind: "error", text: e instanceof Error ? e.message : "Cannot read the patch" });
    return;
  }
  if (!patch.trim()) {
    notify({ kind: "info", text: "The patch file is empty" });
    return;
  }
  const outcome = await call(invoke<ApplyOutcome>("vcs_apply_patch", { repo: null, patch, paths: null }));
  notify(
    outcome.conflicts.length
      ? { kind: "warn", text: `Applied, with ${outcome.conflicts.length} conflicting file(s)` }
      : { kind: "info", text: `Applied to ${outcome.applied.length} file(s)` },
  );
}

/** Registers this module's ids; the returned disposer removes them. */
export function registerApplyPatchActions(pick: PatchPicker = pickFile): () => void {
  const actions: Action[] = [
    {
      id: "vcs.applyPatch",
      title: APPLY_PATCH_TITLE,
      run: () => pickReadAndApply(pick),
    },
  ];
  return registerActions(actions);
}
