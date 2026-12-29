/**
 * The Keymap Reference's registration: `help.keymapReference` opens the dialog
 * the ui module draws, the id the Help menu already serves.
 */
import { registerActions, type Action } from "../platform/actions";
import { openKeymapReference } from "../ui/keymapReference";

const actions: Action[] = [
  {
    id: "help.keymapReference",
    title: "Keymap Reference",
    run: () => openKeymapReference(),
  },
];

/** Registers this module's ids; the returned disposer removes them. */
export function registerKeymapReferenceActions(): () => void {
  return registerActions(actions);
}
