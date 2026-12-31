/**
 * The Navigate, Search and Macro menu entries, ported from the reference's
 * `features/search`, `features/code-insight` and `features/macros`
 * registrations, reduced to what this port has: a menu id either runs the
 * panel that already does the work, or stays unregistered rather than
 * pretending.
 *
 * The pickers the reference opens as overlays (Search Everywhere, Recent
 * Locations), Replace in Files, structural search, the method hierarchy and the
 * macro recorder have no nsh surface yet, so their ids are left unregistered;
 * the menu keeps warning about them until they are ported,
 * which is honest about what the app can do. Go to File / Class / Symbol are
 * registered below: they ask for the fragment, then the list picker shows the
 * index's own ranking. Go to Line:Column asks for `line[:column]` and moves the
 * caret there, as the reference's own dialog does, and Find Action searches the
 * action registry's own titles.
 */
import { registerActions, registeredActions, runAction, type Action } from "../platform/actions";
import { Clipboard } from "nsh";
import { pickOne, type PickItem, type PickScope } from "../ui/pickOne";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import {
  caretLine,
  caretPosition,
  edits,
  goToPlace,
  navigation,
  openDocument,
  openFile,
  revealLine,
  revealPlace,
} from "../editor/EditorArea";
import { showToolWindowById } from "../workbench/Workbench";
import { bookmarks, openBookmark, toggleAtCaret, toggleAtCaretWithMnemonic } from "../panels/bookmarks";
import { projectRoot, revealInTree } from "../panels/project";
import { setPattern } from "../panels/find";
import { showHierarchy, type HierarchyItem } from "../panels/hierarchy";
import { memberAt, methodSignature, methodStop, superMethodTargets } from "../editor/structureNav";
import { resolveGotoTest, rustTestModuleOffset, splitName } from "../editor/testNaming";
import { relatedItems } from "../editor/relatedFiles";
import { customRegions, type CustomRegion, type RegionCommentTokens } from "../editor/customRegion";
import type { OutlineItem } from "../panels/structureView";
import { promptText } from "../editor/promptText";

/** Reveals a tool window, as the reference's `activateToolWindow` does. */
function showWindow(id: string) {
  showToolWindowById(id);
}

/** Opens the Hierarchy window on the caret's symbol in `mode`, as the reference's `showHierarchy` does. */
async function showHierarchyAction(next: "call" | "type" | "method") {
  if (!openDocument()) return notifyNoFile();
  const pos = await caretPosition();
  showWindow("hierarchy");
  await showHierarchy(pos, next);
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

/** Why an action that needs the open buffer did nothing. */
function notifyNoFile() {
  notify({ kind: "info", text: "No file is open" });
}

/**
 * The reference's own `parseLineCol`: `line[:column]` or `line[,column]`, both
 * 1-based, and null when the text is anything else. The result is 0-based, the
 * shape the editor's positions take.
 */
export function parseLineCol(text: string): { line: number; col: number } | null {
  const m = /^\s*(\d+)\s*(?:[:,]\s*(\d+))?\s*$/.exec(text);
  if (!m) return null;
  const line = Number(m[1]);
  const col = m[2] ? Number(m[2]) : 1;
  if (line < 1 || col < 1) return null;
  return { line: line - 1, col: col - 1 };
}

/** Related Symbol: the open file's C-family counterpart, else a note that nothing relates. */
async function gotoRelated() {
  const doc = openDocument();
  if (!doc) return notifyNoFile();
  const items = await relatedItems(doc.path, (name) =>
    call(invoke<string[]>("find_files_named", { name: name.split("/").pop() ?? name })),
  );
  if (!items.length) return notify({ kind: "info", text: "No related file found" });
  const target =
    items.length === 1
      ? items[0]!
      : await pickOne<(typeof items)[number]>({
          title: "Related Symbol",
          items: items.map((it) => ({
            key: it.path,
            label: it.path.split("/").pop() ?? it.path,
            detail: it.group,
            value: it,
          })),
        });
  if (!target) return;
  await openFile(target.path);
}

/** Test / Test Subject (⇧⌘T), as the reference's `gotoTestOrSubject`, without its file templates and roots. */
async function gotoTest() {
  const doc = openDocument();
  if (!doc) return notifyNoFile();
  const name = doc.path.split("/").pop() ?? doc.path;
  const { stem } = splitName(name);
  const root = projectRoot();
  const relLabel = (p: string) => {
    // The folder, project-relative; as the reference's relLabel, an outside path stays absolute.
    const dir = p.includes("/") ? p.slice(0, p.lastIndexOf("/")) : "";
    return root && dir.startsWith(root + "/") ? dir.slice(root.length + 1) : dir;
  };
  const open = async (path: string, line?: number) => {
    await openFile(path);
    if (line !== undefined) revealPlace({ path, line, col: 0 });
  };
  const { lookFor, candidates } = await resolveGotoTest(doc.path, (n) =>
    call(invoke<string[]>("find_files_named", { name: n })),
  );
  if (lookFor === "subject") {
    if (!candidates.length) return notify({ kind: "info", text: "No test subject found" });
    const target =
      candidates.length === 1
        ? candidates[0]!
        : await pickOne<string>({
            title: `Choose Test Subject for ${stem} (${candidates.length} found)`,
            items: candidates.map((p) => ({
              key: p,
              label: p.split("/").pop() ?? p,
              detail: relLabel(p),
              value: p,
            })),
          });
    if (target) await open(target);
    return;
  }
  // Rust unit tests live in the file's own `#[cfg(test)]` module; the offset is a line by newline count.
  const mod = doc.path.endsWith(".rs") ? rustTestModuleOffset(doc.text) : null;
  const items: Array<{ path: string; line?: number; label: string; detail: string }> = candidates.map((p) => ({
    path: p,
    label: p.split("/").pop() ?? p,
    detail: relLabel(p),
  }));
  if (mod !== null)
    items.unshift({
      path: doc.path,
      line: doc.text.slice(0, mod).split("\n").length - 1,
      label: "mod tests",
      detail: `${name} (#[cfg(test)])`,
    });
  if (!items.length) return notify({ kind: "info", text: "No test found" });
  const target =
    items.length === 1
      ? items[0]!
      : await pickOne<(typeof items)[number]>({
          title: `Choose Test for ${stem} (${items.length} found)`,
          items: items.map((it) => ({
            key: `${it.path}:${it.line ?? ""}`,
            label: it.label,
            detail: it.detail,
            value: it,
          })),
        });
  if (target) await open(target.path, target.line);
}

type LanguageInfo = { id: string; lineComment: string | null; blockComment: [string, string] | null };

/** Fetched once; the language list is static while the app runs. */
let languageTokens: Promise<LanguageInfo[]> | null = null;

/** The open document's language's comment tokens, or none when unknown. */
async function commentTokens(language: string): Promise<RegionCommentTokens> {
  languageTokens ??= call(invoke<LanguageInfo[]>("languages", {})).catch(() => {
    languageTokens = null;
    return [] as LanguageInfo[];
  });
  const info = (await languageTokens).find((l) => l.id === language);
  if (!info) return {};
  return {
    line: info.lineComment ?? undefined,
    block: info.blockComment ? { open: info.blockComment[0], close: info.blockComment[1] } : undefined,
  };
}

/** Navigate › Custom Folding (⌥⌘.): the file's regions; picking one reveals its start line. */
async function gotoCustomRegion() {
  const doc = openDocument();
  if (!doc) return notifyNoFile();
  const tokens = await commentTokens(doc.language);
  const regions = customRegions(doc.text, tokens);
  if (!regions.length) return notify({ kind: "info", text: "No custom folding regions in this file" });
  const reveal = (r: CustomRegion) => revealLine(r.startLine - 1);
  if (regions.length === 1) return reveal(regions[0]!);
  const picked = await pickOne<CustomRegion>({
    title: "Custom Folding Regions",
    items: regions.map((r) => ({
      key: String(r.startLine),
      label: r.name || "(no description)",
      detail: `:${r.startLine}`,
      value: r,
    })),
  });
  if (picked) reveal(picked);
}

/** Next / Previous Method: the outline's methods and types, walked from the caret. */
async function gotoMethod(dir: 1 | -1) {
  const doc = openDocument();
  if (!doc) return notifyNoFile();
  const items = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
  const target = methodStop(items, await caretPosition(), dir);
  if (!target) return notify({ kind: "info", text: dir === 1 ? "No next method" : "No previous method" });
  revealLine(target.line);
}

type FileMatch = { path: string; relPath: string };
type Location = { path: string; range: { start: { line: number; col: number } } };

/**
 * A server document URI (jdt's library sources are `jdt://…`) rather than a
 * file on disk; a drive letter stays a path.
 */
export function isVirtualUri(path: string): boolean {
  const m = /^([a-zA-Z][a-zA-Z0-9+.-]+):/.exec(path);
  if (!m) return false;
  const scheme = m[1]!.toLowerCase();
  return scheme !== "file" || (!path.startsWith("jdt:") && !path.startsWith("plugin-diff:/") && /\.class$/i.test(path));
}

/**
 * Opens `path` as a backend document only for `fn`'s call, as the Hierarchy
 * window does. A virtual document (a library source the server provides, not a
 * file on disk) goes through `doc_open_virtual`.
 */
async function withDocument<T>(docId: number, docPath: string, path: string, fn: (doc: number) => Promise<T>) {
  if (path === docPath) return fn(docId);
  const doc = isVirtualUri(path)
    ? await call(invoke<{ id: number }>("doc_open_virtual", { uri: path }))
    : await call(invoke<{ id: number }>("doc_open", { path }));
  try {
    return await fn(doc.id);
  } finally {
    void call(invoke<null>("doc_close", { doc: doc.id })).catch(() => {});
  }
}

/**
 * Super Method (⌘U): the nearest supertype's declaration of the caret's
 * method, through the type hierarchy's supertypes and the files' outlines.
 */
async function superMethod() {
  const doc = openDocument();
  if (!doc) return notifyNoFile();
  const caret = await caretPosition();
  const outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
  const { method, type } = memberAt(outline, caret);
  if (!method) return notify({ kind: "info", text: "No method at the caret" });
  if (!type) return notify({ kind: "info", text: "No type around the method to find its supertypes" });
  const targets = await superMethodTargets(
    doc.path,
    type.selection_range.start,
    methodSignature(method.name, method.detail),
    {
      supertypes: (path, pos) =>
        withDocument(doc.id, doc.path, path, (id) =>
          call(
            invoke<HierarchyItem[]>("lsp_type_hierarchy", {
              request: nextRequestId(),
              doc: id,
              pos,
              direction: "incoming",
            }),
          ),
        ),
      outline: (path) =>
        withDocument(doc.id, doc.path, path, (id) => call(invoke<OutlineItem[]>("doc_outline", { doc: id }))),
    },
  );
  if (!targets.length) return notify({ kind: "info", text: "No super method found" });
  const target =
    targets.length === 1
      ? targets[0]!
      : await pickOne<(typeof targets)[number]>({
          title: "Super Method",
          items: targets.map((t) => ({
            key: `${t.location.path}:${t.location.range.start.line}`,
            label: `${t.owner.name}.${t.method.name}`,
            detail: t.location.path.split("/").pop() ?? t.location.path,
            value: t,
          })),
        });
  if (!target) return;
  if (isVirtualUri(target.location.path)) {
    return notify({ kind: "info", text: `${target.owner.name}.${target.method.name} lives outside the project` });
  }
  const at = target.location.range.start;
  await openFile(target.location.path);
  revealPlace({ path: target.location.path, line: at.line, col: at.col });
  navigation.update({ path: target.location.path, line: at.line, col: at.col }, true);
}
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
  // A jump is a navigation even inside one file, as the reference records it.
  navigation.update({ path: target.path, line: target.range.start.line, col: target.range.start.col }, true);
}

/**
 * Go to Source Definition: the library's JavaScript behind the symbol at the
 * caret instead of its `.d.ts`, as the reference's vtsls command does.
 * `lsp_source_definition` is its own command (`lsp_goto`'s kinds do not carry
 * it), so this is the goto flow over that request.
 */
async function gotoSourceDefinition() {
  const doc = openDocument();
  if (!doc) return notifyNoFile();
  const pos = await caretPosition();
  const targets = await call(
    invoke<Location[]>("lsp_source_definition", { request: nextRequestId(), doc: doc.id, pos }),
  );
  if (!targets.length) {
    notify({ kind: "info", text: "Nothing to jump to here" });
    return;
  }
  const target =
    targets.length === 1
      ? targets[0]
      : await pickOne<Location>({
          title: "Choose Source Definition",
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
  navigation.update({ path: target.path, line: target.range.start.line, col: target.range.start.col }, true);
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
    run: () => void showHierarchyAction("call"),
  },
  {
    id: "navigate.typeHierarchy",
    title: "Type Hierarchy",
    run: () => void showHierarchyAction("type"),
  },
  {
    id: "navigate.methodHierarchy",
    title: "Method Hierarchy",
    // ⌘⇧H. The class hierarchy of the method's class, each class marked by
    // whether it declares the method, as the reference's method mode does.
    run: () => void showHierarchyAction("method"),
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
  {
    id: "navigate.toggleBookmarkWithMnemonic",
    title: "Toggle Bookmark with Mnemonic",
    // The reference opens a chooser for one of the 36 mnemonics; this reuses the
    // Bookmarks window's table, so the pick and the allocation agree.
    run: () => void toggleAtCaretWithMnemonic(),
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
    id: "navigate.searchEverywhere",
    title: "Search Everywhere",
    // The reference's tabs (All/Classes/Files/Symbols/Endpoints/Actions/Text)
    // become one list; the row's kind is its detail line.
    run: () => void searchEverywhere(),
  },
  {
    id: "navigate.gotoFile",
    title: "Go to File",
    // The picker asks the index on every keystroke, which is the reference's
    // own overlay: it opens on the whole project and narrows as the user types,
    // with the scope tab row whose Files tab is the one the reference's own
    // Go to File preselects.
    run: async () => {
      // Go to File opens on Files, as the reference's does (se("files"),
      // src/features/search/index.ts:407): the same full tab row, with Files selected.
      const scopes = everywhereScopes;
      const picked = await pickOne<EverywhereRow>({
        title: "Go to File",
        empty: "No matching files",
        items: [],
        scopes,
        initialScope: "files",
      });
      if (!picked) return;
      if (picked.kind === "file") {
        await openFile(picked.path);
        return;
      }
      if (picked.kind === "symbol") {
        await openFile(picked.symbol.path);
        revealLine(picked.symbol.range.start.line);
        return;
      }
      if (picked.kind === "text") {
        await openFile(picked.path);
        revealLine(picked.line);
        return;
      }
      await runAction(picked.id);
    },
  },
  {
    id: "navigate.gotoClass",
    title: "Go to Class",
    run: () => void pickSymbol("Go to Class", "types"),
  },
  {
    id: "navigate.gotoTest",
    title: "Test",
    // ⇧⌘T. One match opens it; several ask; a Rust file offers its own #[cfg(test)] module too.
    run: () => gotoTest(),
  },
  {
    id: "navigate.customRegion",
    title: "Custom Folding…",
    // ⌥⌘. One region reveals directly; several go through the picker, as the
    // reference's own popup does.
    run: () => gotoCustomRegion(),
  },
  {
    id: "navigate.relatedSymbol",
    title: "Related Symbol",
    // The C family's other side (header ↔ source) through the index's own file
    // names; one hit opens, several ask, and nothing else is related here.
    run: () => void gotoRelated(),
  },
  {
    id: "navigate.gotoSymbol",
    title: "Go to Symbol",
    run: () => void pickSymbol("Go to Symbol", "all"),
  },
  {
    id: "navigate.findAction",
    title: "Find Action",
    // ⇧⌘A. The reference searches every registered action by title; this port's
    // registry holds its own titles, so the picker narrows locally over them.
    run: async () => {
      const rows = registeredActions()
        .filter((a) => a.title)
        .map((a) => ({ key: a.id, label: a.title ?? a.id, detail: a.id, value: a.id }))
        .sort((a, b) => a.label.localeCompare(b.label));
      const picked = await pickOne<string>({
        title: "Find Action",
        items: rows,
        empty: "No matching action",
      });
      if (picked) await runAction(picked);
    },
  },
  {
    id: "navigate.gotoLine",
    title: "Go to Line:Column",
    // ⌘L. The reference's parser takes `line[:column]`, both 1-based; the
    // native editor's `goToLine` takes a 0-based line and no column, so the
    // column goes through the selection.
    run: async () => {
      const doc = openDocument();
      if (!doc) return notifyNoFile();
      const line = await caretLine();
      const result = await promptText({
        title: "Go to Line:Column",
        actions: [
          { id: "ok", label: "OK", role: "default" },
          { id: "cancel", label: "Cancel", role: "cancel" },
        ],
        input: {
          placeholder: "line[:column]",
          required: true,
          selectTextOnFocus: true,
          defaultValue: `${line + 1}`,
        },
      });
      if (result.action !== "ok") return;
      const parsed = parseLineCol(result.value ?? "");
      if (!parsed) return notify({ kind: "warn", text: "Enter a line as 12 or 12:5" });
      const { editorRef } = await import("../editor/EditorArea");
      const editor = editorRef();
      if (!editor) return;
      const lines = doc.text.split("\n").length;
      const target = Math.min(parsed.line, lines - 1);
      if (parsed.col > 0) {
        const pos = { line: target, column: parsed.col };
        editor.setSelections([{ anchor: pos, head: pos }]);
      } else {
        revealLine(target);
      }
      // Go to Line is a jump, so the place it left stays reachable with Back.
      navigation.update({ path: doc.path, line: target, col: parsed.col }, true);
    },
  },
  {
    id: "navigate.nextMethod",
    title: "Next Method",
    // Ctrl+Shift+Down. The reference walks the document outline's methods and
    // types; `doc_outline` answers that outline here already.
    run: () => gotoMethod(1),
  },
  {
    id: "navigate.previousMethod",
    title: "Previous Method",
    run: () => gotoMethod(-1),
  },
  {
    id: "navigate.superMethod",
    title: "Super Method",
    run: () => superMethod(),
  },
  {
    id: "navigate.selectIn",
    title: "Select In…",
    // Alt+F1. The reference pops the Select In chooser; this port has two
    // destinations, so it skips the chooser and reveals the active file in the
    // Project tree, the target the reference's own path argument selects.
    run: async ({ arg }) => {
      const path = typeof arg === "string" ? arg : openDocument()?.path;
      if (!path) return notifyNoFile();
      showWindow("project");
      if (!(await revealInTree(path))) {
        notify({ kind: "info", text: "File is outside the project view" });
      }
    },
  },
  {
    id: "navigate.showFilePath",
    title: "File Path",
    // There is no reveal-in-file-manager command in this port; the path is the
    // useful part, so the action copies it.
    run: async ({ arg }) => {
      const path = typeof arg === "string" ? arg : openDocument()?.path;
      if (!path) return notifyNoFile();
      await Clipboard.writeText(path);
      notify({ kind: "info", text: path });
    },
  },
  {
    id: "navigate.back",
    title: "Back",
    // Cmd+[ / Cmd+Alt+Left. The reference's `back()` walks the same history
    // this port now records from file switches and Go to Line.
    run: async () => {
      const place = navigation.back();
      if (!place) return notify({ kind: "info", text: "No earlier location" });
      await goToPlace(place);
    },
  },
  {
    id: "navigate.forward",
    title: "Forward",
    run: async () => {
      const place = navigation.forward();
      if (!place) return notify({ kind: "info", text: "No later location" });
      await goToPlace(place);
    },
  },
  {
    id: "navigate.lastEditLocation",
    title: "Last Edit Location",
    // Cmd+Shift+Backspace, repeating walks back through older edits as the
    // reference does. The caret is where the walk starts from.
    run: async () => {
      const doc = openDocument();
      const caret = doc ? { path: doc.path, ...(await caretPosition()) } : null;
      const place = edits.back(caret);
      if (!place) return notify({ kind: "info", text: "No earlier edit" });
      await goToPlace(place);
    },
  },
  {
    id: "navigate.nextEditLocation",
    title: "Next Edit Location",
    run: async () => {
      const place = edits.forward();
      if (!place) return notify({ kind: "info", text: "No later edit" });
      await goToPlace(place);
    },
  },
  {
    id: "navigate.recentLocations",
    title: "Recent Locations",
    // Cmd+Shift+E. No recent-popup surface here, so the same history goes in the
    // picker, newest first.
    run: async () => {
      const entries = [...navigation.entries].reverse();
      if (!entries.length) return notify({ kind: "info", text: "No recent locations" });
      const picked = await pickOne<{ path: string; line: number; col: number }>({
        title: "Recent Locations",
        items: entries.map((place, i) => ({
          key: `${i}:${place.path}:${place.line}`,
          label: place.path.split("/").pop() ?? place.path,
          detail: `${place.path}:${place.line + 1}`,
          value: place,
        })),
      });
      if (!picked) return;
      navigation.update(picked, true);
      await goToPlace(picked);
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
    id: "navigate.sourceDefinition",
    title: "Go to Source Definition",
    // The vtsls command behind the reference's TypeScript-only row: the
    // implementation behind the declaration's `.d.ts`.
    run: () => gotoSourceDefinition(),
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

/** The index's files for a query, as picker rows. */
async function fileRows(query: string): Promise<Array<PickItem<string>>> {
  const matches = await call(invoke<FileMatch[]>("find_files", { query, limit: 200 }));
  return matches.map((m) => ({ key: m.path, label: m.relPath, value: m.path }));
}

/** The index's symbols for a query, as picker rows. */
async function symbolRows(query: string, filter: "all" | "types"): Promise<Array<PickItem<SymbolMatch>>> {
  const matches = await call(invoke<SymbolMatch[]>("find_symbols", { query, filter, limit: 200 }));
  return matches.map((m) => ({
    key: `${m.path}:${m.range.start.line}:${m.name}`,
    label: m.container ? `${m.container}.${m.name}` : m.name,
    detail: `${m.kind} ${m.relPath}`,
    value: m,
  }));
}

/** The action registry's own titles for a query, as the reference's Actions tab does. */
function actionRows(query: string): Array<PickItem<{ kind: "action"; id: string }>> {
  const needle = query.trim().toLowerCase();
  return registeredActions()
    .filter((a) => a.title && a.title.toLowerCase().includes(needle))
    .map((a) => ({
      key: `action:${a.id}`,
      label: a.title ?? a.id,
      detail: `Action ${a.id}`,
      value: { kind: "action", id: a.id } as const,
    }));
}

/** A Text tab row: the file's path with the matched line, as `search_start` finds it. */
type TextRow = { kind: "text"; path: string; line: number; text: string };

/** The project's text matches for a query, as the reference's Text tab does over `search_start`. */
async function textRows(query: string): Promise<Array<PickItem<TextRow>>> {
  const rows: Array<PickItem<TextRow>> = [];
  const request = nextRequestId();
  const result = await invokeStream<null>(
    "search_start",
    {
      request,
      query: {
        pattern: query,
        isRegex: false,
        caseSensitive: false,
        wholeWord: false,
        include: [],
        exclude: [],
        scope: { kind: "project" },
        maxMatches: 200,
        skipLargeFiles: true,
      },
    },
    "onEvent",
    (event) => {
      const e = event as {
        type: string;
        file?: { path: string; relPath: string; matches: Array<{ line: number; text: string }> };
      };
      if (e.type !== "file" || !e.file) return;
      for (const match of e.file.matches.slice(0, 5)) {
        rows.push({
          key: `${e.file.path}:${match.line}`,
          label: match.text.trim(),
          detail: `${e.file.relPath}:${match.line + 1}`,
          value: { kind: "text", path: e.file.path, line: match.line, text: match.text },
        });
      }
    },
  );
  if (result.status === "error") return [];
  return rows;
}

/**
 * The scope tab row the reference's Search Everywhere draws, in its own order
 * and with its own labels, reduced to the scopes this port's data can serve:
 * Endpoints has no index behind it (searchEndpoints is a desktop-contribution
 * API, nsh/src/panels/endpoints.tsx:30-31), so the tab is not drawn rather
 * than empty. A dead tab is worse than a missing one.
 */
const everywhereScopes: Array<PickScope> = [
  {
    id: "all",
    label: "All",
    search: async (query) => {
      const rows: Array<PickItem<EverywhereRow>> = [];
      if (!query.trim()) return rows;
      const [files, symbols] = await Promise.all([
        fileRows(query).catch(() => []),
        symbolRows(query, "all").catch(() => []),
      ]);
      for (const file of files) rows.push({ ...file, detail: "File", value: { kind: "file", path: file.value } });
      for (const symbol of symbols) {
        rows.push({ ...symbol, value: { kind: "symbol", symbol: symbol.value } });
      }
      for (const action of actionRows(query)) rows.push({ ...action, value: action.value });
      return rows;
    },
  },
  {
    id: "classes",
    label: "Classes",
    search: async (query) => {
      const symbols = await symbolRows(query, "types").catch(() => []);
      return symbols.map((s) => ({ ...s, value: { kind: "symbol", symbol: s.value } as EverywhereRow }));
    },
  },
  {
    id: "files",
    label: "Files",
    search: async (query) => {
      const files = await fileRows(query).catch(() => []);
      return files.map((f) => ({ ...f, value: { kind: "file", path: f.value } as EverywhereRow }));
    },
  },
  {
    id: "symbols",
    label: "Symbols",
    search: async (query) => {
      const symbols = await symbolRows(query, "all").catch(() => []);
      return symbols.map((s) => ({ ...s, value: { kind: "symbol", symbol: s.value } as EverywhereRow }));
    },
  },
  {
    id: "actions",
    label: "Actions",
    search: async (query) => actionRows(query).map((a) => ({ ...a, value: a.value as EverywhereRow })),
  },
  {
    id: "text",
    label: "Text",
    search: async (query) => {
      if (!query.trim()) return [];
      const rows = await textRows(query).catch(() => []);
      return rows.map((r) => ({ ...r, value: r.value as unknown as EverywhereRow }));
    },
  },
];

/** Go to Class / Symbol: the same overlay as Go to File, over the symbol index. */
async function pickSymbol(title: string, filter: "all" | "types") {
  const picked = await pickOne<SymbolMatch>({
    title,
    empty: "No matching symbols",
    items: [],
    search: (query) => symbolRows(query, filter),
    scopes: [
      {
        id: "symbols",
        label: filter === "types" ? "Classes" : "Symbols",
        search: async (query) => (await symbolRows(query, filter).catch(() => [])) as Array<PickItem<unknown>>,
      },
    ],
  });
  if (!picked) return;
  await openFile(picked.path);
  revealLine(picked.range.start.line);
}

/** One Search Everywhere row: a file, a symbol, a text line, or an action, as the reference mixes them. */
type EverywhereRow =
  | { kind: "file"; path: string }
  | { kind: "symbol"; symbol: SymbolMatch }
  | { kind: "text"; path: string; line: number }
  | { kind: "action"; id: string };

/** One query over the scope tab row, as the reference's All tab mixes its sources. */
async function searchEverywhere(): Promise<void> {
  const picked = await pickOne<EverywhereRow>({
    title: "Search Everywhere",
    empty: "Nothing found",
    items: [],
    scopes: everywhereScopes,
  });
  if (!picked) return;
  if (picked.kind === "file") {
    await openFile(picked.path);
    return;
  }
  if (picked.kind === "symbol") {
    await openFile(picked.symbol.path);
    revealLine(picked.symbol.range.start.line);
    return;
  }
  if (picked.kind === "text") {
    await openFile(picked.path);
    revealLine(picked.line);
    return;
  }
  await runAction(picked.id);
}

export function registerNavigateActions(): () => void {
  return registerActions(actions);
}
