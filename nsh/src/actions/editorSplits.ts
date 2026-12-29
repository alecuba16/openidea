/**
 * The ten split editor ids, ported from the reference's
 * `src/editor/core/actions.ts` (splitRight / splitDown / unsplit / unsplitAll /
 * changeSplitOrientation / maximizeInSplit / nextSplitter / prevSplitter /
 * moveToOppositeGroup / openInOppositeGroup), over the pure group model
 * `editor/editorGroups.ts` and the state `EditorArea` owns.
 *
 * The rules are the reference controller's: a split copies the active tab into
 * the new group (the copy lands on the real buffer id, as the backend holds
 * one buffer per document), `moveToOppositeGroup` moves the tab and its focus
 * to the opposite group (a split on the right when no neighbour exists), and
 * `openInOppositeGroup` keeps the source tab and opens a copy in the target,
 * focusing the tab already there when the path is. Every id that needs more
 * than one group is a silent no-op on one, as the reference's `when` clauses
 * hide those rows rather than making them fail.
 *
 * Left out, with the model's own list: splitter drag resize (no pointer-drag
 * primitive here, sizes stay equal except maximize), the reference's dirty
 * guard before a group closes, and the `editor.splitAndMove*` ids.
 */
import { registerActions, type Action } from "../platform/actions";
import { forSplitActions } from "../editor/EditorArea";
import {
  changeSplitOrientation,
  maximizeInSplit,
  moveTabTo,
  nextPane,
  opposite,
  prevPane,
  removePane,
  splitPane,
  unsplitAll,
} from "../editor/editorGroups";

/** The seam to the state the ids run over, as `EditorArea` owns it. */
const { view, commit } = forSplitActions();

/** Splits the active pane in `dir`, as the reference's split ids do: nothing to copy with no tab open. */
function split(dir: "row" | "column") {
  const s = view();
  if (!s.panes[s.activePane]?.tabs.length) return;
  const made = splitPane(s, s.activePane, dir);
  if (made) commit(made.state);
}

/** The active pane's tab id, or null with no tab open. */
function activeTabId(): number | null {
  const s = view();
  const tab = s.panes[s.activePane]?.tabs[s.panes[s.activePane]?.active ?? 0];
  return tab ? tab.id : null;
}

const actions: Action[] = [
  {
    id: "editor.splitRight",
    title: "Split Right",
    run: () => split("row"),
  },
  {
    id: "editor.splitDown",
    title: "Split Down",
    run: () => split("column"),
  },
  {
    id: "editor.unsplit",
    title: "Unsplit",
    run: () => {
      const s = view();
      commit(removePane(s, s.activePane));
    },
  },
  {
    id: "editor.unsplitAll",
    title: "Unsplit All",
    run: () => {
      const s = view();
      commit(unsplitAll(s, s.activePane));
    },
  },
  {
    id: "editor.changeSplitOrientation",
    title: "Change Splitter Orientation",
    run: () => {
      const s = view();
      commit(changeSplitOrientation(s, s.activePane));
    },
  },
  {
    id: "editor.maximizeInSplit",
    title: "Maximize Editor / Normalize Splits",
    run: () => {
      const s = view();
      commit({ ...s, layout: maximizeInSplit(s.layout, s.activePane) });
    },
  },
  {
    id: "editor.nextSplitter",
    title: "Go to Next Splitter",
    run: () => {
      const s = view();
      const next = nextPane(s, 1);
      if (next) commit({ ...s, activePane: next });
    },
  },
  {
    id: "editor.prevSplitter",
    title: "Go to Previous Splitter",
    run: () => {
      const s = view();
      const prev = prevPane(s, 1);
      if (prev) commit({ ...s, activePane: prev });
    },
  },
  {
    id: "editor.moveToOppositeGroup",
    title: "Move to Opposite Group",
    run: () => {
      const s = view();
      const tabId = activeTabId();
      if (tabId === null) return;
      const target = opposite(s, s.activePane);
      if (target) {
        commit(moveTabTo(s, s.activePane, tabId, target));
        return;
      }
      // No neighbour: the reference moves the tab into a split made on its right.
      const made = splitPane(s, s.activePane, "row");
      if (made) commit(moveTabTo(made.state, s.activePane, tabId, made.paneId));
    },
  },
  {
    id: "editor.openInOppositeGroup",
    title: "Open in Opposite Group",
    run: () => {
      const s = view();
      const tabId = activeTabId();
      if (tabId === null) return;
      const target = opposite(s, s.activePane);
      if (target) {
        // The source keeps its tab: the target takes a copy, or just the focus
        // when it already shows the path, as the reference's open does.
        const tab = s.panes[s.activePane]?.tabs.find((t) => t.id === tabId);
        const dst = s.panes[target];
        const dup = tab ? dst?.tabs.findIndex((t) => t.path === tab.path) : -1;
        if (!tab || !dst) return;
        if (dup >= 0) {
          commit({ ...s, panes: { ...s.panes, [target]: { ...dst, active: dup } }, activePane: target });
          return;
        }
        const tabs = [...dst.tabs, { ...tab, id: -Date.now() }];
        commit({
          ...s,
          panes: { ...s.panes, [target]: { tabs, active: tabs.length - 1 } },
          activePane: target,
        });
        return;
      }
      // No neighbour: the tab stays active and a split right opens its copy.
      const made = splitPane(s, s.activePane, "row");
      if (made) commit(made.state);
    },
  },
];

/** Registers the ten split ids, over the group state the editor area owns. */
export function registerEditorSplitActions(): () => void {
  return registerActions(actions);
}
