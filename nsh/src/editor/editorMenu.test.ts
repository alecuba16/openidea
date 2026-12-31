/**
 * The editor context menu's rows: the reference's order, labels and
 * separators for the ids this port registers, its own conditions (Cut, Copy
 * and Find in Files need a selection), and the drop of an unregistered id
 * rather than a dead row.
 */
import { expect, test } from "nsh/test";
import { registerAction, registerActions, type Action } from "../platform/actions";
import type { ContextMenuItem } from "../ui/contextMenu";
import { projectRoot } from "../panels/projectRoot";
import { editorMenuItems } from "./editorMenu";

/** Registers throwaway actions for the ids a test wants present. */
function withActions(ids: readonly string[], run: () => void) {
  const undo = registerActions(
    ids.map((id): Action => ({
      id,
      title: `Title of ${id}`,
      run: () => {},
    })),
  );
  try {
    run();
  } finally {
    undo();
  }
}

const ALL_IDS = [
  "code.showIntentions",
  "edit.cut",
  "edit.copy",
  "edit.paste",
  "editor.copyReference",
  "code.pasteAsPlainText",
  "find.inPath",
  "find.usages",
  "navigate.declaration",
  "navigate.implementation",
  "navigate.typeDeclaration",
  "navigate.sourceDefinition",
  "navigate.superMethod",
  "navigate.relatedSymbol",
  "navigate.gotoTest",
  "navigate.callHierarchy",
  "navigate.typeHierarchy",
  "navigate.methodHierarchy",
  "code.foldToggle",
  "code.foldAll",
  "code.unfoldAll",
  "code.foldSelection",
  "refactor.rename",
  "refactor.thisMenu",
  "refactor.move",
  "refactor.changeSignature",
  "refactor.extractVariable",
  "refactor.extractConstant",
  "refactor.extractField",
  "refactor.extractParameter",
  "refactor.extractMethod",
  "refactor.inline",
  "refactor.safeDelete",
  "code.generate",
  "editor.splitRight",
  "localHistory.recentChanges",
  "localHistory.putLabel",
  "vcs.commit",
  "vcs.addToVcs",
  "vcs.annotate",
  "vcs.showDiff",
  "vcs.compareWithBranch",
  "vcs.showHistory",
  "vcs.showHistoryForSelection",
  "vcs.rollback",
  "vcs.push",
  "vcs.pull",
  "vcs.fetch",
  "vcs.merge",
  "vcs.rebase",
  "vcs.branches",
  "vcs.newBranch",
  "vcs.newTag",
  "vcs.resetHead",
  "vcs.stash",
  "vcs.unstash",
  "diff.compareWithClipboard",
];

type Labeled = { kind?: string; label?: string; submenu?: Labeled[] };

/** Runs `run` with a project open, as Find in Files asks for one. */
function withProject(run: () => void) {
  const before = projectRoot();
  projectRoot.set("/tmp/project");
  try {
    run();
  } finally {
    projectRoot.set(before);
  }
}

/** The menu's rows as readable labels, a pipe for a separator. */
function rowLabels(items: ContextMenuItem<string>[]): string[] {
  return items.map((i) => ((i as Labeled).kind === "separator" ? "|" : ((i as Labeled).label ?? "")));
}

/** One submenu's rows by its label, as readable labels. */
function submenuLabels(items: ContextMenuItem<string>[], label: string): string[] {
  const entry = items.find((i) => (i as Labeled).label === label) as Labeled | undefined;
  return rowLabels((entry?.submenu ?? []) as ContextMenuItem<string>[]);
}

test("with a selection, the menu follows the reference's order, labels and separators", () => {
  withProject(() =>
    withActions(ALL_IDS, () => {
      const items = editorMenuItems(true);
      expect(rowLabels(items)).toEqual([
        "Show Context Actions",
        "|",
        "Cut",
        "Copy",
        "Paste",
        "Copy / Paste Special",
        "|",
        "Title of find.inPath",
        "Find Usages",
        "Go To",
        "|",
        "Folding",
        "|",
        "Rename…",
        "Refactor",
        "Generate…",
        "|",
        "Split Right",
        "Local History",
        "Git",
        "|",
        "Compare with Clipboard",
      ]);
      // The rows that rename the action keep the reference's own label.
      expect(items.find((i) => (i as Labeled).label === "Rename…")).toEqual({
        value: "refactor.rename",
        label: "Rename…",
      });
      expect(submenuLabels(items, "Go To")).toEqual([
        "Declaration or Usages",
        "Implementation(s)",
        "Type Declaration",
        "Super Method",
        "Related Symbol…",
        "Test",
        "|",
        "Call Hierarchy",
        "Type Hierarchy",
        "Method Hierarchy",
      ]);
      expect(submenuLabels(items, "Folding")).toEqual([
        "Toggle Fold",
        "Expand All",
        "Collapse All",
        "|",
        "Fold Selection / Remove Region",
      ]);
      expect(submenuLabels(items, "Copy / Paste Special")).toEqual([
        "Copy Reference",
        "Title of code.pasteAsPlainText",
      ]);
      expect(submenuLabels(items, "Git")).toEqual([
        "Commit File…",
        "Add",
        "|",
        "Annotate with Git Blame",
        "Show Diff",
        "Compare with Branch…",
        "Show History",
        "Show History for Selection",
        "Rollback…",
        "|",
        "Push…",
        "Pull…",
        "Fetch",
        "|",
        "Merge…",
        "Rebase…",
        "|",
        "Branches…",
        "New Branch…",
        "New Tag…",
        "Reset HEAD…",
        "|",
        "Stash Changes…",
        "Unstash Changes…",
      ]);
      // A separator never starts the menu nor repeats.
      expect(items[0]!.kind !== "separator").toBe(true);
      for (let i = 1; i < items.length; i++)
        expect(items[i]!.kind === "separator" && items[i - 1]!.kind === "separator").toBe(false);
    }),
  );
});

test("without a selection, Cut, Copy and Find in Files are not offered", () => {
  withProject(() =>
    withActions(ALL_IDS, () => {
      const labels = rowLabels(editorMenuItems(false));
      expect(labels).not.toContain("Cut");
      expect(labels).not.toContain("Copy");
      expect(labels).not.toContain("Title of find.inPath");
      // The rows after them keep their place and one separator between groups.
      expect(labels).toContain("Paste");
      expect(labels).toContain("Find Usages");
      expect(labels[labels.indexOf("Paste") - 1]).toBe("|");
    }),
  );
});

test("an unregistered id is dropped, its submenu row too, its whole group when empty", () => {
  // Everything but refactor.rename and the whole Git group; Split Right sits
  // right before Local History now, so it goes too, keeping the assertion
  // about the separator that survives a dropped group.
  const ids = ALL_IDS.filter((id) => id !== "refactor.rename" && id !== "editor.splitRight" && !id.startsWith("vcs."));
  withActions(ids, () => {
    const items = editorMenuItems(true);
    const labels = rowLabels(items);
    expect(labels).not.toContain("Rename…");
    expect(labels).not.toContain("Git");
    // The group that followed the dropped one keeps one separator before it.
    expect(labels[labels.indexOf("Local History") - 1]).toBe("|");
  });
});

test("a submenu with nothing registered disappears, the others stay", () => {
  const ids = ALL_IDS.filter((id) => !id.startsWith("vcs."));
  withActions(ids, () => {
    const labels = rowLabels(editorMenuItems(true));
    expect(labels).not.toContain("Git");
    expect(labels).toContain("Local History");
  });
});

test("with nothing registered, the menu is empty rather than a row of dead items", () => {
  expect(editorMenuItems(true)).toEqual([]);
});

test("an action registered after the first build shows the next time the menu is built", () => {
  expect(rowLabels(editorMenuItems(true))).not.toContain("Show Context Actions");
  const undo = registerAction({ id: "code.showIntentions", title: "Show Context Actions", run: () => {} });
  expect(rowLabels(editorMenuItems(true))).toContain("Show Context Actions");
  undo();
  expect(rowLabels(editorMenuItems(true))).not.toContain("Show Context Actions");
});

// The reference's Compare with Clipboard row: a top-level row beside Git.
test("Compare with Clipboard shows once the id is registered, and not before", () => {
  withActions(["diff.compareWithClipboard"], () => {
    expect(rowLabels(editorMenuItems(false))).toContain("Compare with Clipboard");
  });
  expect(rowLabels(editorMenuItems(false))).not.toContain("Compare with Clipboard");
});

// The reference's Source Definition row: JavaScript / TypeScript files only.
test("Source Definition shows in a TypeScript file and not in a Rust one", () => {
  withActions(["navigate.sourceDefinition", "navigate.declaration"], () => {
    expect(submenuLabels(editorMenuItems(true, "typescript"), "Go To")).toContain("Source Definition");
    expect(submenuLabels(editorMenuItems(true, "javascriptreact"), "Go To")).toContain("Source Definition");
    expect(submenuLabels(editorMenuItems(true, "rust"), "Go To")).not.toContain("Source Definition");
    expect(submenuLabels(editorMenuItems(true, null), "Go To")).not.toContain("Source Definition");
  });
});
