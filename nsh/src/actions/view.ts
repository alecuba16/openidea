/**
 * The View > Appearance toggles, ported from the reference's
 * `appearanceToggle` (`src/features/settings/appearanceRuntime.ts:321`):
 * Status Bar, Toolbar and Tool Window Bars, each flipping one boolean leaf of
 * the backend's `AppearanceSettings` and redrawing the workbench through the
 * signals `workbench/appearance.ts` holds.
 *
 * The same file registers the three editor ids this wave's dead-menu list
 * still carried, all pure frontend over state the port already holds:
 * `editor.toggleSoftWrap` (the wrap signal EditorArea passes to the native
 * `Editor`), `file.toggleReadOnly` (the
 * focused tab's read-only attribute, through the editor's own `setOpenDocument`)
 * and `editor.resetFontSize` (the zoom reset `view.resetZoom` already runs).
 */
import { registerActions, type Action } from "../platform/actions";
import { appearanceFlag, setAppearanceFlag } from "../workbench/appearance";
import { notify } from "../platform/notifications";
import { softWrap, toggleSoftWrap } from "../editor/softWrap";
import { openDocument, setOpenDocument } from "../editor/EditorArea";
import { resetZoom } from "../editor/zoom";

/** One appearance flag as a menu toggle, the shape `appearanceToggle` builds. */
function appearanceToggle(id: string, title: string, key: Parameters<typeof appearanceFlag>[0]): Action {
  return {
    id,
    title,
    // Awaited, so the workbench redraws on the settled flag, not a raced one.
    run: async () => {
      await setAppearanceFlag(key, !appearanceFlag(key));
    },
  };
}

const actions: Action[] = [
  appearanceToggle("view.toggleStatusBar", "Status Bar", "showStatusBar"),
  appearanceToggle("view.toggleToolbar", "Toolbar", "showMainToolbar"),
  appearanceToggle("view.toggleToolWindowBars", "Tool Window Bars", "showToolWindowBars"),
  {
    id: "editor.toggleSoftWrap",
    title: "Soft-Wrap",
    run: () => {
      toggleSoftWrap();
      notify({
        kind: "info",
        text: softWrap() ? "Soft-wrap on" : "Soft-wrap off",
      });
    },
  },
  {
    id: "file.toggleReadOnly",
    title: "Toggle Read-only Attribute",
    // The reference flips the active document's model flag; the port's
    // `readOnly` travels on the focused tab, and the editor binds its own
    // `readOnly` prop to it, so replacing the tab flips the editor too.
    run: () => {
      const doc = openDocument();
      if (!doc || doc.page || doc.viewer) {
        notify({ kind: "info", text: "No file is open" });
        return;
      }
      setOpenDocument({ ...doc, readOnly: !doc.readOnly });
    },
  },
  // The same reset `view.resetZoom` runs: one editor, so the per-editor and
  // the global reset are one body here, as `layout.restoreCurrent` pairs its
  // own default-layout id.
  { id: "editor.resetFontSize", title: "Reset Font Size", run: resetZoom },
  {
    // The reference's Presentation Assistant toggle: the settings leaf the
    // overlay reads (`appearance.presentationAssistant.enabled`), flipped.
    id: "view.togglePresentationAssistant",
    title: "Presentation Assistant",
    run: async () => {
      const { assistantEnabled, setAssistantEnabled } = await import("../platform/presentationAssistant");
      await setAssistantEnabled(!assistantEnabled());
    },
  },
];

/** Registers this module's ids; the returned disposer removes them. */
export function registerViewActions(): () => void {
  return registerActions(actions);
}
