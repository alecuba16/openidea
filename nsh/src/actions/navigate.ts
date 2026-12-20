/**
 * The Navigate, Search and Macro menu entries, ported from the reference's
 * `features/search`, `features/code-insight` and `features/macros`
 * registrations, reduced to what this port has: a menu id either runs the
 * panel that already does the work, or stays unregistered rather than
 * pretending.
 *
 * The pickers the reference opens as overlays (Search Everywhere, Find Action,
 * Recent Locations), Replace in Files, structural search, type and method
 * hierarchies and the macro recorder have no nsh surface yet, so their ids are
 * left unregistered; the menu keeps warning about them until they are ported,
 * which is honest about what the app can do. Go to File / Class / Symbol are
 * registered below: they ask for the fragment, then the list picker shows the
 * index's own ranking.
 */
import { registerActions, type Action } from "../platform/actions";
import { pickOne } from "../ui/pickOne";
import { AlertDialog } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretLine, caretPosition, openDocument, openFile, revealLine } from "../editor/EditorArea";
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

/** Asks for one line of text; null on cancel. */
async function askText(title: string, placeholder: string): Promise<string | null> {
  const result = await AlertDialog.show({
    title,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { placeholder, required: true, selectTextOnFocus: true },
  });
  if (result.action !== "ok") return null;
  const text = result.value?.trim() ?? "";
  return text || null;
}

/** The picked path, or null when there was nothing to pick. */
async function pickPath(title: string, items: Array<{ key: string; label: string; value: string }>) {
  return pickOne({ title, items, empty: "No matching files" });
}

/** Why an action that needs the open buffer did nothing. */
function notifyNoFile() {
  notify({ kind: "info", text: "No file is open" });
}

type FileMatch = { path: string; relPath: string };
type Location = { path: string; range: { start: { line: number; col: number } } };
type SymbolMatch = {
  name: string;
  kind: string;
  container: string | null;
  path: string;
  relPath: string;
  range: { start: { line: number; col: number } };
};

/** Go to Declaration / Implementation / Type Declaration: one command, three kinds. */
async function goto(kind: "declaration" | "implementation" | "typeDefinition", title: string) {
  const doc = openDocument();
  if (!doc) return notifyNoFile();
  const pos = await caretPosition();
  const targets = await call(invoke<Location[]>("lsp_goto", { doc: doc.id, pos, kind, exact: null }));
  if (!targets.length) {
    notify({ kind: "info", text: "Nothing to jump to here" });
    return;
  }
  const target =
    targets.length === 1
      ? targets[0]
      : await pickOne<Location>({
          title,
          items: targets.map((t) => ({
            key: `${t.path}:${t.range.start.line}:${t.range.start.col}`,
            label: t.path.split("/").pop() ?? t.path,
            detail: `line ${t.range.start.line + 1}`,
            value: t,
          })),
        });
  if (!target) return;
  await openFile(target.path);
  revealLine(target.range.start.line);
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
  {
    id: "navigate.gotoFile",
    title: "Go to File",
    // A search field in the picker would be the reference's overlay; here the
    // action opens the matches the index already ranks for the typed path.
    run: async () => {
      const query = await askText("Go to File", "path fragment");
      if (!query) return;
      const matches = await call(invoke<FileMatch[]>("find_files", { query, limit: 50 }));
      const path = await pickPath(
        "Go to File",
        matches.map((m) => ({ key: m.path, label: m.relPath, value: m.path })),
      );
      if (path) await openFile(path);
    },
  },
  {
    id: "navigate.gotoClass",
    title: "Go to Class",
    run: async () => {
      const query = await askText("Go to Class", "class name");
      if (!query) return;
      await pickSymbol("Go to Class", query, "types");
    },
  },
  {
    id: "navigate.gotoSymbol",
    title: "Go to Symbol",
    run: async () => {
      const query = await askText("Go to Symbol", "symbol name");
      if (!query) return;
      await pickSymbol("Go to Symbol", query, "all");
    },
  },
  {
    id: "navigate.declaration",
    title: "Go to Declaration",
    // ⌘B, and the two sibling jumps the menu binds to the same command with a
    // different kind. The server answers with every target, so the picker
    // settles which one when a symbol has several.
    run: () => goto("declaration", "Go to Declaration"),
  },
  {
    id: "navigate.implementation",
    title: "Go to Implementation",
    run: () => goto("implementation", "Go to Implementation"),
  },
  {
    id: "navigate.typeDeclaration",
    title: "Go to Type Declaration",
    run: () => goto("typeDefinition", "Go to Type Declaration"),
  },
  {
    id: "find.inFile",
    title: "Find in Files",
    // ⌘F. There is no in-buffer find widget in this port; the Find tool window
    // is the search surface that exists, so the key opens it rather than doing
    // nothing at all.
    run: async () => {
      showWindow("find");
    },
  },
  {
    id: "find.replaceInFile",
    title: "Replace in Files",
    // ⌘R. Replace is not ported (see the Find panel's header); the key reveals
    // the search panel instead of silently falling through.
    run: () => {
      showWindow("find");
      notify({ kind: "info", text: "Replace is not ported yet; the Find window is open" });
    },
  },
  {
    id: "toolwindow.project",
    title: "Project",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("project"),
  },
  {
    id: "toolwindow.bookmarks",
    title: "Bookmarks",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("bookmarks"),
  },
  {
    id: "toolwindow.find",
    title: "Find",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("find"),
  },
  {
    id: "toolwindow.run",
    title: "Run",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("run"),
  },
  {
    id: "toolwindow.debug",
    title: "Debug",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("debug"),
  },
  {
    id: "toolwindow.problems",
    title: "Problems",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("problems"),
  },
  {
    id: "toolwindow.structure",
    title: "Structure",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("structure"),
  },
  {
    id: "toolwindow.services",
    title: "Services",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("services"),
  },
  {
    id: "toolwindow.git",
    title: "Git",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("git"),
  },
  {
    id: "toolwindow.commit",
    title: "Commit",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("commit"),
  },
  {
    id: "toolwindow.terminal",
    title: "Terminal",
    // The desktop's own shortcut for this window; the key was bound and did
    // nothing because no action answered it.
    run: () => showWindow("terminal"),
  },
];

/** The symbol a Go to Class / Symbol pick landed on, opened at its declaration. */
async function pickSymbol(title: string, query: string, filter: "all" | "types") {
  const matches = await call(invoke<SymbolMatch[]>("find_symbols", { query, filter, limit: 50 }));
  const picked = await pickOne({
    title,
    items: matches.map((m) => ({
      key: `${m.path}:${m.range.start.line}:${m.name}`,
      label: m.container ? `${m.container}.${m.name}` : m.name,
      detail: `${m.kind} — ${m.relPath}`,
      value: m,
    })),
  });
  if (!picked) return;
  await openFile(picked.path);
  revealLine(picked.range.start.line);
}

export function registerNavigateActions(): () => void {
  return registerActions(actions);
}
