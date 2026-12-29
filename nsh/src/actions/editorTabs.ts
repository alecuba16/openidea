/**
 * The Editor Tabs menu's ids, ported from `src/editor/core/actions.ts`
 * (`closeOtherTabs`, `closeAllTabs`, `nextTab`, `prevTab`), which the tab
 * strip's context menu and the reference's keymap share.
 *
 * `editor.closeTab` stays in `editor.ts`, which owns the Editor menu's ids and
 * already registers it; the strip's context menu finds it there. `editor.close`
 * is not registered under that name: the reference has no such id (its close
 * is `editor.closeTab`, and the `editor.close` the agents tests mock is an
 * editorService function, not an action id), and no id is invented here.
 */
import { registerActions, type Action } from "../platform/actions";
import { recordClosedTab } from "../editor/closedTabs";
import type { DocumentInfo } from "../editor/tabs";
import {
  closeOtherTabsGuarded,
  closeUnpinnedTabsGuarded,
  focusedTabIndex,
  openTabCount,
  PINNED_REFUSAL,
  release,
  selectTab,
} from "../editor/EditorArea";
import { notify } from "../platform/notifications";

/** Releases the buffers of the closed documents; the close path records them for Reopen Closed Tab. */
async function closeAndRecord(closed: DocumentInfo[]) {
  for (const doc of closed) recordClosedTab(doc);
  await release(closed);
}

const actions: Action[] = [
  {
    id: "editor.closeOtherTabs",
    title: "Close Other Tabs",
    run: async () => {
      const docs = await closeOtherTabsGuarded(focusedTabIndex());
      await closeAndRecord(docs);
    },
  },
  {
    id: "editor.closeAllTabs",
    title: "Close All Tabs",
    // A pinned tab survives the close, as the reference's `closeAll` keeps it;
    // the notification says so, instead of a close that silently kept one.
    run: async () => {
      const { closed, pinnedStayed } = await closeUnpinnedTabsGuarded();
      await closeAndRecord(closed);
      if (pinnedStayed) notify({ kind: "info", text: `${PINNED_REFUSAL}: pinned tabs stay open` });
    },
  },
  {
    id: "editor.nextTab",
    title: "Select Next Tab",
    // The reference's `cycleTabs` wraps at the strip's ends.
    run: () => {
      const count = openTabCount();
      if (count < 2) return;
      selectTab((focusedTabIndex() + 1) % count);
    },
  },
  {
    id: "editor.prevTab",
    title: "Select Previous Tab",
    run: () => {
      const count = openTabCount();
      if (count < 2) return;
      selectTab((focusedTabIndex() - 1 + count) % count);
    },
  },
  {
    id: "editor.pinTab",
    title: "Pin / Unpin Tab",
    // The focused tab's pin, as the reference's `ctrl.togglePin`; the strip's
    // menu and unpin button run the same flip through `togglePinAt` directly.
    run: async () => {
      const { toggleFocusedPin } = await import("../editor/EditorArea");
      if (!toggleFocusedPin()) notify({ kind: "info", text: "No file is open" });
    },
  },
];

/**
 * Registers the ids this module owns, reading the same tab list the editor
 * shows, so the actions run against whatever the strip has open.
 */
export function registerEditorTabActions(): () => void {
  return registerActions(actions);
}
