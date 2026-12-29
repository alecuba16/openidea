/**
 * The editor's text context menu, ported from the reference's
 * `editor/core/contextMenus.ts`: its order, its separators and its labels,
 * over only the ids this port's action registry really holds, as the
 * reference's own submenu() drops unregistered actions the same way.
 *
 * Left out, all for the same reason (no registered action can run them here):
 * `Copy / Paste Special`'s path copies (`editor.copyPathReference` and the
 * absolute-with-line variants), `Send to Agent` (no agent surface beyond
 * agents.newTask, which is the toolbar's own), `Column Selection Mode`
 * (editor.toggleColumnSelection: one caret, no column mode), `Open In` (only
 * navigate.selectIn, which is the Project tree's own reveal, plus the
 * platform's Finder rows this port has no actions for), and `Compare With…`
 * (`diff.compareWith` needs a picker this shell has not built). `Compare with
 * Clipboard` shows now that the id answers it. `Split Right` shows now that
 * editor.splitRight answers it, in the reference's place after the Generate
 * row.
 * `Source Definition` shows now that navigate.sourceDefinition answers it, in
 * the TypeScript files the reference's own condition keeps it to.
 *
 * Refactor also drops `extractInterface`, `extractTypeAlias`, `pullMembersUp`,
 * `pushMembersDown` and `invertBoolean`, which the port registers no action
 * for, and adds the port's own `extractField` and `extractParameter` beside
 * the two extract rows the reference draws, since they are registered here.
 * Folding shows `code.foldToggle` where the reference has `code.fold` and
 * `code.unfold`, which this port does not register; Local History shows
 * `localHistory.recentChanges` where the reference has `vcs.localHistory`.
 *
 * Cut and Copy follow the reference's own `hasSel` condition, and Find in
 * Files its `hasSel` and open project, so a caret without a selection offers
 * neither.
 */
import { type ContextMenuItem } from "../ui/contextMenu";
import { getAction } from "../platform/actions";
import { projectRoot } from "../panels/projectRoot";

/** What the menu's conditional rows read: the caret's selection, the project, the file's language. */
export type MenuState = { hasSelection: boolean; hasProject: boolean; language: string | null };

/** One row of a submenu: an action of the registry, or a separator. */
type Row = { kind: "action"; id: string; label?: string; when?: (state: MenuState) => boolean } | { kind: "separator" };

/** One top-level entry: an action, a submenu, or a separator. */
type MenuEntry =
  | { kind: "separator" }
  | { kind: "action"; id: string; label?: string; when?: (state: MenuState) => boolean }
  | { kind: "submenu"; label: string; rows: Row[]; when?: (state: MenuState) => boolean };

const sep: Row = { kind: "separator" };
const row = (id: string, label?: string): Row => ({ kind: "action", id, label });

/** The languages the reference's Source Definition row appears for, as its own condition takes them. */
const SOURCE_DEFINITION_LANGUAGES = /^(java|type)script(react)?$/;

/**
 * The reference's editor popup, in its order. `when` copies the reference's
 * own conditions (its `hasSel` and project spreads); labels are the
 * reference's where it renames the action for this menu.
 */
const ENTRIES: readonly MenuEntry[] = [
  { kind: "action", id: "code.showIntentions", label: "Show Context Actions" },
  { kind: "separator" },
  { kind: "action", id: "edit.cut", label: "Cut", when: (s) => s.hasSelection },
  { kind: "action", id: "edit.copy", label: "Copy", when: (s) => s.hasSelection },
  { kind: "action", id: "edit.paste", label: "Paste" },
  {
    kind: "submenu",
    label: "Copy / Paste Special",
    rows: [row("editor.copyReference", "Copy Reference"), row("code.pasteAsPlainText")],
  },
  { kind: "separator" },
  { kind: "action", id: "find.inPath", when: (s) => s.hasSelection && s.hasProject },
  { kind: "action", id: "find.usages", label: "Find Usages" },
  {
    kind: "submenu",
    label: "Go To",
    rows: [
      row("navigate.declaration", "Declaration or Usages"),
      row("navigate.implementation", "Implementation(s)"),
      row("navigate.typeDeclaration", "Type Declaration"),
      // The reference draws this row in JavaScript / TypeScript files only.
      {
        kind: "action",
        id: "navigate.sourceDefinition",
        label: "Source Definition",
        when: (s) => SOURCE_DEFINITION_LANGUAGES.test(s.language ?? ""),
      },
      row("navigate.superMethod", "Super Method"),
      row("navigate.relatedSymbol", "Related Symbol…"),
      row("navigate.gotoTest", "Test"),
      sep,
      row("navigate.callHierarchy", "Call Hierarchy"),
      row("navigate.typeHierarchy", "Type Hierarchy"),
      row("navigate.methodHierarchy", "Method Hierarchy"),
    ],
  },
  { kind: "separator" },
  {
    kind: "submenu",
    label: "Folding",
    rows: [
      row("code.foldToggle", "Toggle Fold"),
      row("code.unfoldAll", "Expand All"),
      row("code.foldAll", "Collapse All"),
      sep,
      row("code.foldSelection", "Fold Selection / Remove Region"),
    ],
  },
  { kind: "separator" },
  { kind: "action", id: "refactor.rename", label: "Rename…" },
  {
    kind: "submenu",
    label: "Refactor",
    rows: [
      row("refactor.thisMenu", "Refactor This…"),
      sep,
      row("refactor.move"),
      row("refactor.changeSignature"),
      row("refactor.extractVariable"),
      row("refactor.extractConstant"),
      row("refactor.extractField"),
      row("refactor.extractParameter"),
      row("refactor.extractMethod"),
      row("refactor.inline"),
      sep,
      row("refactor.safeDelete"),
    ],
  },
  { kind: "action", id: "code.generate", label: "Generate…" },
  { kind: "separator" },
  { kind: "action", id: "editor.splitRight", label: "Split Right" },
  {
    kind: "submenu",
    label: "Local History",
    rows: [row("localHistory.recentChanges"), row("localHistory.putLabel")],
  },
  {
    kind: "submenu",
    label: "Git",
    rows: [
      row("vcs.commit", "Commit File…"),
      row("vcs.addToVcs", "Add"),
      sep,
      row("vcs.annotate", "Annotate with Git Blame"),
      row("vcs.showDiff", "Show Diff"),
      row("vcs.compareWithBranch", "Compare with Branch…"),
      row("vcs.showHistory", "Show History"),
      row("vcs.showHistoryForSelection", "Show History for Selection"),
      row("vcs.rollback", "Rollback…"),
      sep,
      row("vcs.push", "Push…"),
      row("vcs.pull", "Pull…"),
      row("vcs.fetch", "Fetch"),
      sep,
      row("vcs.merge", "Merge…"),
      row("vcs.rebase", "Rebase…"),
      sep,
      row("vcs.branches", "Branches…"),
      row("vcs.newBranch", "New Branch…"),
      row("vcs.newTag", "New Tag…"),
      row("vcs.resetHead", "Reset HEAD…"),
      sep,
      row("vcs.stash", "Stash Changes…"),
      row("vcs.unstash", "Unstash Changes…"),
    ],
  },
  { kind: "separator" },
  // The reference has both compare rows here; `diff.compareWith` (two files or a
  // revision against the disk) needs a picker this shell has not built.
  { kind: "action", id: "diff.compareWithClipboard", label: "Compare with Clipboard" },
];

/** The rows of one submenu: registered ids only, separators collapsed. */
function submenuRows(rows: readonly Row[], state: MenuState): ContextMenuItem<string>[] {
  const out: ContextMenuItem<string>[] = [];
  for (const r of rows) {
    if (r.kind === "separator") {
      if (out.length && out[out.length - 1]!.kind !== "separator") out.push({ kind: "separator" });
      continue;
    }
    if (r.when && !r.when(state)) continue;
    const action = getAction(r.id);
    if (action) out.push({ value: r.id, label: r.label ?? action.title ?? r.id });
  }
  if (out.length && out[out.length - 1]!.kind === "separator") out.pop();
  return out;
}

/** One top-level entry's rows, or none when it has nothing the registry holds. */
function entryItems(entry: MenuEntry, state: MenuState): ContextMenuItem<string>[] {
  if (entry.kind === "separator") return [{ kind: "separator" }];
  if (entry.when && !entry.when(state)) return [];
  if (entry.kind === "action") {
    const action = getAction(entry.id);
    if (!action) return [];
    return [{ value: entry.id, label: entry.label ?? action.title ?? entry.id }];
  }
  const rows = submenuRows(entry.rows, state);
  return rows.length ? [{ value: entry.label, label: entry.label, submenu: rows }] : [];
}

/**
 * The menu's rows, the reference's order, labels and separators, with an
 * unregistered id dropped rather than drawn dead and a separator collapsed
 * where its neighbours dropped, as the reference's empty groups are.
 */
export function editorMenuItems(hasSelection = false, language: string | null = null): ContextMenuItem<string>[] {
  const state: MenuState = { hasSelection, hasProject: projectRoot() !== null, language };
  const out: ContextMenuItem<string>[] = [];
  for (const entry of ENTRIES) {
    for (const item of entryItems(entry, state)) {
      if (item.kind === "separator" && (!out.length || out[out.length - 1]!.kind === "separator")) continue;
      out.push(item);
    }
  }
  if (out.length && out[out.length - 1]!.kind === "separator") out.pop();
  return out;
}
