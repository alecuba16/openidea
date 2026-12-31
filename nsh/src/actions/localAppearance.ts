/**
 * The reference's editor-local appearance switches
 * (`localAppearanceSwitch`, `src/editor/core/actions.ts:978`): the three
 * `editor.toggleLocal*` ids the Editor menu serves, each flipping one flag of
 * `editor/localAppearance.ts`, which EditorArea reads into the `Editor`'s
 * props. `editor.toggleLocalGutterIcons` stays unregistered: this shell draws
 * no per-view gutter icon strip of its own to hide, so registering it would
 * be a fake toggle (see `actions/editor.ts`).
 */
import { registerActions, type Action } from "../platform/actions";
import { toggleIndentGuides, toggleLineNumbers, toggleWhitespaceMarks } from "../editor/localAppearance";

const actions: Action[] = [
  { id: "editor.toggleLocalLineNumbers", title: "Show Line Numbers", run: toggleLineNumbers },
  { id: "editor.toggleLocalWhitespaces", title: "Show Whitespaces", run: toggleWhitespaceMarks },
  { id: "editor.toggleLocalIndentGuides", title: "Show Indent Guides", run: toggleIndentGuides },
];

/** Registers this module's ids; the returned disposer removes them. */
export function registerLocalAppearanceActions(): () => void {
  return registerActions(actions);
}
