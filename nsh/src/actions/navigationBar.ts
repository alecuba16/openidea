/**
 * The View > Appearance > Navigation Bar picker, ported from the reference's
 * `navigationBarActions` (`src/features/settings/appearanceRuntime.ts:371`):
 * Top, Status Bar and Don't Show, each a radio row that writes its own
 * position to the `appearance.navigationBar` leaf. Registered here rather
 * than beside the other View appearance toggles because that file belongs to
 * another lane's wave; the ids and titles are the reference's own.
 */
import { registerActions, type Action } from "../platform/actions";
import { setNavigationBarPosition, type NavigationBarPosition } from "../workbench/navigationBar";

/** One position as a picker row, the shape `navigationBarAction` builds. */
function navigationBarAction(id: string, title: string, position: NavigationBarPosition): Action {
  return {
    id,
    title,
    // Awaited, so the workbench redraws on the settled position, not a raced one.
    run: async () => {
      await setNavigationBarPosition(position);
    },
  };
}

const actions: Action[] = [
  navigationBarAction("view.navigationBarTop", "Top", "top"),
  navigationBarAction("view.navigationBarStatusBar", "Status Bar", "statusBar"),
  navigationBarAction("view.navigationBarHidden", "Don't Show", "hidden"),
];

/** Registers this module's ids; the returned disposer removes them. */
export function registerNavigationBarActions(): () => void {
  return registerActions(actions);
}
