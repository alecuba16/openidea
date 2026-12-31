/**
 * The Diff actions this port's action registry holds, ported from the
 * reference's `registerCompareActions` (`src/features/vcs/compare.tsx:188`).
 *
 * `diff.compareWithClipboard` is the reference's own Compare with Clipboard:
 * it reads the clipboard's plain text and opens a diff of the file (or the
 * editor's selection of it) against that text, as a tab of the Compare window.
 * The same `vcs_diff_hunks(oldText, newText)` wire the revision comparisons
 * use diffs the two texts, so no git object is needed.
 */
import { registerActions, type Action } from "../platform/actions";
import { notify } from "../platform/notifications";
import { showClipboardComparison } from "../panels/compare";

const actions: Action[] = [
  {
    id: "diff.compareWithClipboard",
    title: "Compare with Clipboard",
    run: async ({ arg }) => {
      const result = await showClipboardComparison(arg);
      if (result === "noFile") notify({ kind: "info", text: "Open or select a file to compare with the clipboard" });
      else if (result === "noClipboard") notify({ kind: "info", text: "The clipboard could not be read" });
    },
  },
];

export function registerDiffActions(): () => void {
  return registerActions(actions);
}
