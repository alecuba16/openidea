/**
 * The Editor menu's window entries and the Window menu's tool-window ids,
 * ported from `src/editor/core/actions.ts` (tabs, splits, Copy Reference,
 * Context Info, Distraction Free) and `src/workbench/toolwindows/actions.ts`.
 *
 * This shell's editor is one buffer in one editor (`EditorArea`), and its
 * tool windows are the workbench's three anchors; every id below either does
 * what its panel and signals can really do, or stays unregistered, never a
 * fake.
 *
 * Left unregistered, because nothing real can run them here:
 * `editor.closeUnmodifiedTabs` /
 * `closeAllButPinned` /
 * `closeTabsToLeft` / `closeTabsToRight` / `closeReadOnlyTabs` (the same
 * variants with no surface the strip's menu has), `editor.goToTab1`…
 * `goToTab10` / `goToLastTab` (the strip has no numbers and no picker for
 * them), `editor.resetFontSizeAll` (one editor, so no per-window "all
 * editors" surface to reset; the per-editor `editor.resetFontSize` lives in
 * `actions/view.ts`), `editor.toggleColumnSelection` (its selection is
 * caret-shaped, no column mode), `editor.toggleLocalGutterIcons` (the native
 * editor draws the decoration strip itself; this shell draws no per-view
 * icons of its own to hide), `editor.toggleRenderedDocs`. The other three
 * local appearance ids (`toggleLocalLineNumbers` / `toggleLocalWhitespaces` /
 * `toggleLocalIndentGuides`) now live in `actions/localAppearance.ts`, over
 * `editor/localAppearance.ts`, the flags EditorArea reads into the `Editor`'s
 * `lineNumbers`, `showWhitespaces` and `indentGuides` props. `editor.toggleSoftWrap` lives in
 * `actions/view.ts` too, over `editor/softWrap.ts`.
 *
 * The ten split ids (`editor.splitRight` / `splitDown` / `unsplit` /
 * `unsplitAll` / `changeSplitOrientation` / `maximizeInSplit` /
 * `nextSplitter` / `prevSplitter` / `moveToOppositeGroup` /
 * `openInOppositeGroup`) now live in `actions/editorSplits.ts`, over the
 * group model `editor/editorGroups.ts`, now that the editor area keeps more
 * than one group.
 *
 * The tab ids themselves live in `editorTabs.ts`: this module's one buffer
 * became the document list, so closing, walking and focusing tabs is a
 * different surface from the menu entries here.
 */
import { effect, windowSize, Clipboard } from "nsh";
import type { EditorCommand } from "nsh/base";
import { registerAction, registerActions, type Action } from "../platform/actions";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretPosition, openDocument, editorRef } from "../editor/EditorArea";
import { resetZoom } from "../editor/zoom";
import { recordClosedTab, takeLastClosed } from "../editor/closedTabs";
import {
  showToolWindowById,
  active,
  shown,
  sizes,
  splitActive,
  splitShown,
  anchorShown,
  hideAnchor,
  hideSlot,
  activeInSlot,
  slotIsShown,
  slotOf,
} from "../workbench/Workbench";
import {
  layoutNameIssue,
  layoutNames,
  restoreCurrentLayout,
  restoreDefaultLayout,
  saveCurrentLayout,
  saveLayout,
  toolWindowLayouts,
} from "../workbench/toolWindowLayouts";
import { promptText } from "../editor/promptText";
import { byId, toggleMoreSide, type Anchor } from "../workbench/toolWindows";
import { projectRoot } from "../panels/project";

type Pos = { line: number; col: number };
type Range = { start: Pos; end: Pos };

/** Runs one native editor command, the mechanism the Edit menu's six ids map to. */
async function editorRun(command: EditorCommand): Promise<void> {
  const editor = editorRef();
  if (!editor) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  editor.run(command);
}

type OutlineItem = {
  name: string;
  detail: string | null;
  kind: string;
  range: Range;
  selection_range: Range;
  children: OutlineItem[];
};

const before = (a: Pos, b: Pos) => a.line < b.line || (a.line === b.line && a.col <= b.col);

/** Outline items enclosing (line, col), outermost first, as the reference's outline builds it. */
function symbolChain(items: readonly OutlineItem[], line: number, col: number): OutlineItem[] {
  const pos = { line, col };
  const out: OutlineItem[] = [];
  let level: readonly OutlineItem[] = items;
  for (;;) {
    const hit = level.find((i) => before(i.range.start, pos) && before(pos, i.range.end));
    if (!hit) return out;
    out.push(hit);
    level = hit.children;
  }
}

/**
 * The tool window used last, tracked from the signals the stripes write, as the
 * reference's `lastUsedToolWindow` does from its store.
 */
const lastUsed = (() => {
  let value: string | null = null;
  effect(() => {
    for (const anchor of ["left", "right", "bottom"] as const) {
      const id = active()[anchor];
      if (id && shown()[anchor]) value = id;
      if (anchor !== "bottom") {
        const split = splitActive()[anchor];
        if (split && splitShown()[anchor]) value = split;
      }
    }
  });
  return () => value;
})();

/** Reveals a tool window, as `navigate.ts` does for its menu ids. */
function showWindow(id: string): boolean {
  return showToolWindowById(id);
}

/** The anchor whose panel is showing; the last used one's, as the reference's resize does. */
function activeAnchor(): Anchor | null {
  const id = lastUsed();
  const window = id ? byId(id) : undefined;
  return window && anchorShown(window.anchor) ? window.anchor : null;
}

/** Moves a shown anchor's size by `delta`, clamped to the window and the reference's floor. */
function resizeAnchor(anchor: Anchor, delta: number): boolean {
  if (!anchorShown(anchor)) return false;
  const room = anchor === "bottom" ? windowSize().height : windowSize().width;
  const next = Math.min(Math.max(room - 160, 120), sizes()[anchor] + delta);
  if (next === sizes()[anchor]) return false;
  sizes.update((s) => ({ ...s, [anchor]: next }));
  return true;
}

/** One resize step of the shown anchor, as the reference's `RESIZE_STEP` does. */
function resize(dir: "left" | "right" | "up" | "down") {
  const anchor = activeAnchor();
  if (!anchor) {
    notify({ kind: "info", text: "No tool window is showing" });
    return;
  }
  const grow = { left: "right", right: "left", bottom: "up" }[anchor];
  const shrink = { left: "left", right: "right", bottom: "down" }[anchor];
  resizeAnchor(anchor, dir === grow ? 24 : dir === shrink ? -24 : 0);
}

const relative = (path: string, root: string | null) =>
  root && path.startsWith(`${root}/`) ? path.slice(root.length + 1) : path;

/**
 * Copy Reference (⌥⇧⌘C), as the reference's `copyReference.ts` builds it: the
 * declaration chain around the caret from `doc_outline`, joined by the
 * language's own separators; `path:line` off every name, as IDEA's fallback.
 */
async function resolveReference(): Promise<string | null> {
  const doc = openDocument();
  if (!doc) return null;
  const caret = await caretPosition();
  let outline: OutlineItem[] = [];
  try {
    outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
  } catch {
    return null;
  }
  const pos = { line: caret.line, col: caret.col };
  const chain = symbolChain(outline, caret.line, caret.col);
  const named = chain.findLastIndex((i) => before(i.selection_range.start, pos) && before(pos, i.selection_range.end));
  const names = chain.slice(0, named + 1).map((i) => i.name.split("(")[0]!.trim());
  if (!names.length) return `${relative(doc.path, projectRoot())}:${caret.line + 1}`;
  const root = projectRoot();
  const declared = (re: RegExp) => re.exec(doc.text)?.[1] ?? null;
  switch (doc.language) {
    case "java":
    case "groovy":
    case "kotlin":
    case "scala": {
      const pkg = declared(/^\s*package\s+([\w.]+)/m);
      const [type, ...rest] = names;
      const typePath = [pkg, type].filter(Boolean).join(".");
      return rest.length ? `${[typePath, ...rest.slice(0, -1)].join(".")}#${rest[rest.length - 1]}` : typePath;
    }
    case "rust": {
      const src = doc.path.lastIndexOf("/src/");
      const parts = (src >= 0 ? doc.path.slice(src + 5) : doc.path.slice(doc.path.lastIndexOf("/") + 1))
        .replace(/\.rs$/, "")
        .split("/");
      const last = parts[parts.length - 1];
      if (last === "mod" || ((last === "lib" || last === "main") && parts.length === 1)) parts.pop();
      const type = (n: string) => n.replace(/^impl\b.*?\s+for\s+/, "").replace(/<.*$/, "");
      return ["crate", ...parts, ...names.map(type)].join("::");
    }
    case "python": {
      const parts = relative(doc.path, root)
        .replace(/\.pyi?$/, "")
        .split("/");
      const src = parts.lastIndexOf("src");
      if (src >= 0 && src < parts.length - 1) parts.splice(0, src + 1);
      if (parts[parts.length - 1] === "__init__") parts.pop();
      return [...parts, ...names].join(".");
    }
    case "go": {
      const pkg = declared(/^\s*package\s+(\w+)/m) ?? doc.path.split("/").pop()?.replace(/\.go$/, "") ?? "";
      return [pkg, ...names].join(".");
    }
    case "cpp":
    case "c":
    case "objective-cpp":
      return names.join("::");
    case "php": {
      const namespace = declared(/^\s*namespace\s+([\w\\]+)\s*[;{]/m);
      const first = `\\${[namespace?.replace(/^\\+|\\+$/g, ""), names[0]].filter(Boolean).join("\\")}`;
      return names.length > 1 ? [first, ...names.slice(1)].join("::") : first;
    }
    case "yaml":
      return names.join(".");
    default:
      return `${relative(doc.path, root)}:${names.join(".")}`;
  }
}

/** The layout `hideAll` hid, as the reference's restorable state, for its second press. */
let hiddenLayout: { left: boolean; right: boolean; bottom: boolean; splits: Record<"left" | "right", boolean> } | null =
  null;

/** Whether Zen Mode is on: the flag behind its entry's mode-following title. */
let zenOn = false;
/** The re-registered Zen Mode entry's disposer, so the next flip replaces only it. */
let zenReregistered: (() => void) | null = null;

/** Runs the Zen Mode toggle, retitling its entry as the mode flips, as the reference's `action(active)` does. */
function runZen() {
  hideAll();
  zenOn = !zenOn;
  zenReregistered?.();
  zenReregistered = registerAction({
    id: "view.toggleZenMode",
    title: zenOn ? "Exit Zen Mode" : "Enter Zen Mode",
    run: runZen,
  });
}

/** Hides every panel, or restores the layout the previous press hid, as the reference's Hide All does. */
function hideAll() {
  const current = shown();
  const splits = splitShown();
  if (current.left || current.right || current.bottom || splits.left || splits.right) {
    hiddenLayout = { left: current.left, right: current.right, bottom: current.bottom, splits: { ...splits } };
    shown.update(() => ({ left: false, right: false, bottom: false }));
    splitShown.update(() => ({ left: false, right: false }));
    return false;
  }
  if (hiddenLayout) {
    const hidden = hiddenLayout;
    shown.update(() => ({ left: hidden.left, right: hidden.right, bottom: hidden.bottom }));
    splitShown.update(() => ({ ...hidden.splits }));
    hiddenLayout = null;
  }
  return true;
}

const actions: Action[] = [
  {
    id: "edit.undo",
    title: "Undo",
    run: () => void editorRun("undo"),
  },
  {
    id: "edit.redo",
    title: "Redo",
    run: () => void editorRun("redo"),
  },
  {
    id: "edit.cut",
    title: "Cut",
    run: () => void editorRun("cut"),
  },
  {
    id: "edit.copy",
    title: "Copy",
    run: () => void editorRun("copy"),
  },
  {
    // The editor's own paste, not the plain-text route `code.pasteAsPlainText` takes.
    id: "edit.paste",
    title: "Paste",
    run: () => void editorRun("paste"),
  },
  {
    id: "edit.selectAll",
    title: "Select All",
    run: () => void editorRun("selectAll"),
  },
  {
    id: "editor.copyPath",
    title: "Absolute Path",
    run: async () => {
      const doc = openDocument();
      if (!doc) {
        notify({ kind: "info", text: "No file is open" });
        return;
      }
      await Clipboard.writeText(doc.path);
      notify({ kind: "info", text: `Copied ${doc.path}` });
    },
  },
  {
    id: "editor.copyReference",
    title: "Copy Reference",
    run: async () => {
      const doc = openDocument();
      if (!doc) {
        notify({ kind: "info", text: "No file is open" });
        return;
      }
      const reference = await resolveReference();
      if (!reference) {
        notify({ kind: "info", text: "No reference at the caret" });
        return;
      }
      await Clipboard.writeText(reference);
      notify({ kind: "info", text: `Copied ${reference}` });
    },
  },
  {
    id: "editor.contextInfo",
    title: "Context Info",
    // No hint overlay here; the notification is the surface this shell has for
    // the reference's `editor.showHint`.
    run: async () => {
      const doc = openDocument();
      if (!doc) {
        notify({ kind: "info", text: "No file is open" });
        return;
      }
      const caret = await caretPosition();
      let outline: OutlineItem[] = [];
      try {
        outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
      } catch {
        // Without an outline there is no declaration to name.
      }
      const chain = symbolChain(outline, caret.line, caret.col);
      const text = chain.map((i) => i.name).join(" › ");
      notify({ kind: "info", text: text || "No context information here" });
    },
  },
  {
    id: "editor.closeTab",
    title: "Close Tab",
    // The focused tab, guarded against unsaved edits and against its pin, then
    // released on the backend with `doc_close`, as the desktop's close does.
    // The closed path feeds `closedTabs`, so Reopen Closed Tab has something to
    // reopen.
    run: async () => {
      const doc = openDocument();
      if (!doc) {
        notify({ kind: "info", text: "No file is open" });
        return;
      }
      const { closeFocusedTab } = await import("../editor/EditorArea");
      const closed = await closeFocusedTab();
      if (closed) {
        recordClosedTab(closed);
        await call(invoke("doc_close", { doc: closed.id }));
      }
    },
  },
  {
    id: "editor.reopenClosedTab",
    title: "Reopen Closed Tab",
    // The reference reopens through its editor controller; this port replays
    // the recorded closes through the same `openFile` every open takes.
    run: async () => {
      const path = takeLastClosed();
      if (!path) return;
      const { openFile } = await import("../editor/EditorArea");
      await openFile(path);
    },
  },
  {
    id: "editor.toggleZen",
    title: "Distraction Free Mode",
    // The reference's mode hides tool windows and keeps stripes for the way
    // back; this shell hides the panels and leaves the stripes, so the same
    // action also leaves the mode.
    run: () => {
      const restored = hideAll();
      notify({
        kind: "info",
        text: restored ? "Distraction free mode off" : "Distraction free mode; the stripes bring the panels back",
      });
    },
  },
  {
    id: "view.toggleZenMode",
    title: zenOn ? "Exit Zen Mode" : "Enter Zen Mode",
    // The reference's Zen Mode: distraction free and full screen together; this
    // shell has no full-screen surface, so the panels' hide is the whole mode.
    // The title follows the mode, as the reference's `zenModeTitle` does.
    run: runZen,
  },
  {
    id: "toolwindow.hideAll",
    title: "Hide All Tool Windows",
    run: () => hideAll(),
  },
  {
    id: "toolwindow.moveMore",
    title: "Move More Tool Windows Button",
    run: () => toggleMoreSide(),
  },
  {
    id: "toolwindow.hideSide",
    title: "Hide Side Tool Windows",
    // The reference hides the side the active window is docked on; without a
    // focused window both sides go, which is what its state collapses to here.
    run: () => {
      const anchor = activeAnchor();
      if (anchor && anchor !== "bottom") {
        hideAnchor(anchor);
        return;
      }
      hideAnchor("left");
      hideAnchor("right");
    },
  },
  {
    id: "toolwindow.hideActive",
    title: "Hide Active Tool Window",
    run: () => {
      const anchor = activeAnchor();
      if (!anchor) {
        notify({ kind: "info", text: "No tool window is showing" });
        return;
      }
      hideAnchor(anchor);
    },
  },
  {
    id: "toolwindow.jumpToLast",
    title: "Jump to Last Tool Window",
    run: () => {
      const id = lastUsed() ?? "project";
      if (!showWindow(id)) notify({ kind: "info", text: "No tool window to jump to" });
    },
  },
  {
    id: "toolwindow.focusEditor",
    title: "Focus Editor",
    run: () => {
      const editor = editorRef();
      if (!editor) {
        notify({ kind: "info", text: "No file is open" });
        return;
      }
      editor.focus();
    },
  },
  {
    id: "toolwindow.closeContent",
    title: "Close Tool Window Tab",
    // No closable content tabs exist in this port, so it hides the window, as
    // the reference does when the selected tab is not closable: only the
    // focused window's own slot, never its whole anchor's.
    run: () => {
      const id = lastUsed();
      const window = id ? byId(id) : undefined;
      if (!window) return;
      if (activeInSlot(window.anchor, slotOf(window)) !== window.id || !slotIsShown(window.anchor, slotOf(window)))
        return;
      hideSlot(window.anchor, slotOf(window));
    },
  },
  {
    id: "toolwindow.maximize",
    title: "Maximize Tool Window",
    // No stored layout to restore; the size before maximizing is kept here.
    run: () => {
      const anchor = activeAnchor();
      if (!anchor) {
        notify({ kind: "info", text: "No tool window is showing" });
        return;
      }
      const room = anchor === "bottom" ? windowSize().height : windowSize().width;
      if (maximized.anchor === anchor) {
        maximized.anchor = null;
        sizes.update((s) => ({ ...s, [anchor]: restoreSize.get(anchor) ?? room - 160 }));
        return;
      }
      restoreSize.set(anchor, sizes()[anchor]);
      maximized.anchor = anchor;
      sizes.update((s) => ({ ...s, [anchor]: Math.max(room - 160, 120) }));
    },
  },
  {
    id: "toolwindow.resizeLeft",
    title: "Stretch to Left",
    run: () => resize("left"),
  },
  {
    id: "toolwindow.resizeRight",
    title: "Stretch to Right",
    run: () => resize("right"),
  },
  {
    id: "toolwindow.resizeUp",
    title: "Stretch to Top",
    run: () => resize("up"),
  },
  {
    id: "toolwindow.resizeDown",
    title: "Stretch to Bottom",
    run: () => resize("down"),
  },
  {
    id: "layout.save",
    title: "Save Current Layout as…",
    // The port's Action has no `when`, so the reference's projectOpen gate
    // holds only in the run: these ids need nothing open beyond the layout's
    // own signals, which exist without a project.
    run: async () => {
      const current = toolWindowLayouts().active;
      const result = await promptText({
        title: "Save Current Layout as",
        actions: [
          { id: "save", label: "Save", role: "default" },
          { id: "cancel", label: "Cancel", role: "cancel" },
        ],
        input: {
          defaultValue: current ?? "",
          placeholder: "Layout name",
          required: true,
          selectTextOnFocus: true,
        },
      });
      if (result.action !== "save") return;
      const issue = layoutNameIssue(layoutNames(), result.value ?? "");
      if (issue) {
        notify({ kind: "info", text: issue });
        return;
      }
      await saveLayout(result.value ?? "");
    },
  },
  {
    id: "layout.saveCurrent",
    title: "Save Changes in Current Layout",
    // The reference gates this on `toolWindowLayoutActive`; the port has no
    // `when`, so the run itself does nothing without an active layout, as
    // `saveCurrentLayout` returns false and the menu entry stays inert.
    run: async ({ arg }) => {
      if (typeof arg === "string" && arg !== toolWindowLayouts().active) return;
      if (!(await saveCurrentLayout())) notify({ kind: "info", text: "No layout is active" });
    },
  },
  {
    id: "layout.restoreCurrent",
    title: "Restore Current Layout",
    // Shift+F12. The reference restores the active saved layout, else the
    // default one; the store carries the same rule, and the transient state
    // the reset always cleared goes with it.
    run: async () => {
      hiddenLayout = null;
      maximized.anchor = null;
      restoreSize.clear();
      await restoreCurrentLayout();
    },
  },
  {
    id: "layout.restoreDefault",
    title: "Restore Default Layout",
    // The reference's reset: the default layout, and no layout active.
    run: async () => {
      hiddenLayout = null;
      maximized.anchor = null;
      restoreSize.clear();
      await restoreDefaultLayout();
    },
  },
  {
    // The reference's Reset Font Size in All Editors: every editor's zoom
    // reset. One editor, so the same body the per-editor reset runs; the
    // per-editor `editor.resetFontSize` lives in `actions/view.ts`.
    id: "editor.resetFontSizeAll",
    title: "Reset Font Size in All Editors",
    run: () => resetZoom(),
  },
];

/** The anchor the maximize toggle holds, and the size it replaces. */
const maximized: { anchor: Anchor | null } = { anchor: null };
const restoreSize = new Map<Anchor, number>();

/**
 * Registers the ids this module owns. The returned disposer removes them, as
 * `registerActions` builds it, and the Zen Mode entry a run re-registered too.
 */
export function registerEditorActions2(): () => void {
  const dispose = registerActions(actions);
  return () => {
    zenReregistered?.();
    zenReregistered = null;
    dispose();
  };
}
