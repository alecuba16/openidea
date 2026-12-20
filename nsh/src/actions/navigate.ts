/**
 * The Navigate, Search and Macro menu entries, ported from the reference's
 * `features/search`, `features/code-insight` and `features/macros`
 * registrations, reduced to what this port has: a menu id either runs the
 * panel that already does the work, or stays unregistered rather than
 * pretending.
 *
 * The pickers the reference opens as overlays (Go to File / Class / Symbol,
 * Search Everywhere, Find Action, Recent Locations), Replace in Files,
 * structural search, type and method hierarchies and the macro recorder have
 * no nsh surface yet, so their ids are left unregistered; the menu keeps
 * warning about them until they are ported, which is honest about what the
 * app can do.
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretLine, openDocument } from "../editor/EditorArea";
import { active, shown } from "../workbench/Workbench";
import { byId } from "../workbench/toolWindows";
import { bookmarks, openBookmark, toggleAtCaret } from "../panels/bookmarks";
import { setPattern } from "../panels/find";

/** Reveals a tool window, as the reference's `activateToolWindow` does. */
function showWindow(id: string) {
  const window = byId(id);
  if (!window) return;
  const anchor = window.anchor;
  active.update((a) => ({ ...a, [anchor]: id }));
  shown.update((s) => ({ ...s, [anchor]: true }));
}

/** Next / previous bookmark, ordered as the reference's `jumpBookmark` orders them. */
async function jumpBookmark(dir: 1 | -1) {
  const doc = openDocument();
  const line = await caretLine();
  const key = (b: { path: string; line: number }) => `${b.path}\u0000${String(b.line).padStart(9, "0")}`;
  const sorted = [...bookmarks()].sort((a, b) => (key(a) < key(b) ? -1 : 1));
  if (!sorted.length) return;
  const current = `${doc?.path ?? ""}\u0000${String(line).padStart(9, "0")}`;
  const next =
    dir === 1
      ? (sorted.find((b) => key(b) > current) ?? sorted[0])
      : ([...sorted].reverse().find((b) => key(b) < current) ?? sorted[sorted.length - 1]);
  if (next) await openBookmark(next);
}

const actions: Action[] = [
  {
    id: "navigate.fileStructure",
    title: "File Structure",
    run: () => showWindow("structure"),
  },
  {
    id: "navigate.callHierarchy",
    title: "Call Hierarchy",
    run: () => showWindow("hierarchy"),
  },
  {
    id: "navigate.showBookmarks",
    title: "Show Bookmarks",
    run: () => showWindow("bookmarks"),
  },
  {
    id: "navigate.toggleBookmark",
    title: "Toggle Bookmark",
    run: ({ arg }) => {
      const a = (arg ?? {}) as { path?: unknown; line?: unknown };
      // The gutter / preview form: the bookmarked line it names is what the
      // Bookmarks window would reveal, so it goes there rather than the caret.
      if (typeof a.path === "string" && typeof a.line === "number") {
        const bookmark = bookmarks().find((b) => b.path === a.path && b.line === a.line);
        if (bookmark) void openBookmark(bookmark);
        return;
      }
      void toggleAtCaret();
    },
  },
  { id: "navigate.nextBookmark", title: "Next Bookmark", run: () => void jumpBookmark(1) },
  { id: "navigate.prevBookmark", title: "Previous Bookmark", run: () => void jumpBookmark(-1) },
  {
    id: "navigate.recentFiles",
    title: "Recent Files",
    // No switcher popup in this port: the newest recent file is what ⌘E lands
    // on in the reference when the user does not type.
    run: async () => {
      const paths = await call(invoke<{ path: string }[]>("recent_files", {}));
      const first = paths[0]?.path;
      if (!first) {
        notify({ kind: "info", text: "No recently opened files" });
        return;
      }
      const { openFile } = await import("../editor/EditorArea");
      await openFile(first);
    },
  },
  {
    id: "find.usages",
    title: "Find Usages",
    run: () => showWindow("usages"),
  },
  {
    id: "find.showUsages",
    title: "Show Usages",
    run: () => showWindow("usages"),
  },
  {
    id: "find.inPath",
    title: "Find in Files",
    run: ({ arg }) => {
      const query = (arg as { query?: unknown } | undefined)?.query;
      showWindow("find");
      if (typeof query === "string" && query.trim()) setPattern(query);
    },
  },
];

export function registerNavigateActions(): () => void {
  return registerActions(actions);
}
