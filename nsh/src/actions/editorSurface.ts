/**
 * Editor keys the port answers with a surface of its own, where the reference's
 * key had nothing behind it before: quick documentation at the caret, the
 * server's context actions, the two narrower member menus, the refactor family
 * and the editor's zoom.
 *
 * Only what is on a real wire is here. Quick Definition peeks the target's
 * source in the hover popup rather than the reference's own definition editor,
 * and the refactor pickers work off code actions the server answers; the
 * selection-expansion family stays unregistered and listed in `keymap.test.ts`.
 */
import { Clipboard } from "nsh";
import { registerActions, type Action } from "../platform/actions";
import { notify } from "../platform/notifications";
import { call, invoke } from "../platform/ipc";
import {
  caretPosition,
  caretLine,
  editorRef,
  closeSignatureHelp,
  openDocument,
  revealLine,
  showHoverAtCaret,
  showQuickDefinitionAtCaret,
  showTypeInfoAtCaret,
  showSignatureHelpAtCaret,
  signatureHelpShown,
  setOpenDocument,
} from "../editor/EditorArea";
import { resetZoom, zoomIn, zoomOut } from "../editor/zoom";
import {
  cannotPerform,
  classifyAction,
  REFACTORINGS,
  refactoring,
  type RefactoringId,
} from "../editor/refactorCatalog";
import { pickOne } from "../ui/pickOne";

/**
 * The reference's `code.quickDocumentation`: the docs for the symbol at the
 * caret, in the same popup the pointer's hover uses.
 */
const quickDocumentation: Action = {
  id: "code.quickDocumentation",
  title: "Quick Documentation",
  run: async () => {
    const doc = openDocument();
    if (!doc) return void notify({ kind: "info", text: "No file is open" });
    const shown = await showHoverAtCaret();
    if (!shown) notify({ kind: "info", text: "Nothing to document here" });
  },
};

/**
 * The reference's `code.quickDefinition`: the definition's source at the caret
 * in a peek popup. This port shows it in the hover popup, which takes markdown
 * rather than an editor of its own.
 */
const quickDefinition: Action = {
  id: "code.quickDefinition",
  title: "Quick Definition",
  run: async () => {
    const doc = openDocument();
    if (!doc) return void notify({ kind: "info", text: "No file is open" });
    const shown = await showQuickDefinitionAtCaret();
    if (!shown) notify({ kind: "info", text: "No definition found" });
  },
};

/**
 * The reference's `code.quickTypeDefinition`: the same peek at the type's
 * declaration (`lsp_goto` kind `typeDefinition`) rather than the value's.
 */
const quickTypeDefinition: Action = {
  id: "code.quickTypeDefinition",
  title: "Quick Type Definition",
  run: async () => {
    const doc = openDocument();
    if (!doc) return void notify({ kind: "info", text: "No file is open" });
    const shown = await showQuickDefinitionAtCaret("typeDefinition");
    if (!shown) notify({ kind: "info", text: "No type definition found" });
  },
};

type CodeAction = {
  title: string;
  kind: string | null;
  disabledReason: string | null;
  isPreferred: boolean;
  /** The server's own payload, where java-analyzer names its `implement_methods` assist. */
  data?: unknown;
};

/**
 * Runs the server's code actions for `range`, keeping the ones `keep` accepts and
 * showing the rest as a picker. Shared by Show Context Actions and the two
 * narrower menus, as the reference's `runKindAction` narrows the same list.
 */
async function runCodeActions(
  range: { start: { line: number; col: number }; end: { line: number; col: number } },
  keep: (action: CodeAction) => boolean,
  title: string,
  none: string,
) {
  const doc = openDocument();
  if (!doc) return void notify({ kind: "info", text: "No file is open" });
  // The server answers the backend's buffer, so the editor's unsaved text
  // must reach it first, or the apply below discards the typing.
  const editor = editorRef();
  const text = editor ? await editor.value() : doc.text;
  const snap = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  if (snap.text !== text) {
    await call(
      invoke<number>("doc_edit", {
        doc: doc.id,
        baseVersion: snap.version,
        changes: { changes: [{ from: 0, to: snap.text.length, insert: text }] },
      }),
    );
  }
  // `only` is a Rust Vec<String>: a null argument fails deserialisation
  // ("expected a sequence"), so the empty list means every kind.
  const actions = await call(invoke<CodeAction[]>("lsp_code_actions", { doc: doc.id, range, only: [] }));
  const usable = actions.filter((a) => !a.disabledReason && keep(a));
  if (!usable.length) return void notify({ kind: "info", text: none });
  const picked = await pickOne<CodeAction>({
    title,
    items: usable.map((a) => ({
      key: a.title,
      label: a.title,
      detail: a.kind ?? undefined,
      value: a,
    })),
  });
  if (!picked) return;
  await call(invoke("lsp_apply_code_action", { doc: doc.id, action: picked })).catch(() =>
    notify({ kind: "error", text: "The server could not apply that action" }),
  );
  // The server edited the backend buffer, so the editor has to re-read it.
  const fresh = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  const { backendTextUpdated } = await import("../editor/EditorArea");
  setOpenDocument({ ...doc, text: fresh.text, version: fresh.version, dirty: true });
  backendTextUpdated(fresh.text);
}

/** The reference's `IMPLEMENT_TITLE`: servers word the same assist differently. */
export const IMPLEMENT_TITLE =
  /\bimplement\b|\b(add|generate) (missing|unimplemented|all missing)\b|missing (members|methods|trait items)/i;
/** The reference's `OVERRIDE_TITLE`. */
export const OVERRIDE_TITLE = /\boverride\b/i;
/** The reference's `GENERATE_TITLE`: the same assist is worded by language and server. */
export const GENERATE_TITLE =
  /^(generate|implement|override|declare missing methods\b|declare implicit (copy|move)\b|add (test for\b|methods to .+ implement\b|missing|derive|impl|getter|setter|constructor)|create (constructor|getter|setter))/i;
/** The reference's `GENERATE_KIND`: kinds say it whatever the language of the title. */
export const GENERATE_KIND = /^source\.(addTest$|generate(\.|$))/;

/** java-analyzer's localized assist names itself in `data.id`. */
export function hasImplementMethodsId(action: { data?: unknown }): boolean {
  const data = action.data;
  return typeof data === "object" && data !== null && (data as { id?: unknown }).id === "implement_methods";
}

/** The reference's `isGenerateAction`: the kind, the Java assist's data id, or the title. */
export function isGenerateAction(action: { title: string; kind?: string | null; data?: unknown }): boolean {
  return GENERATE_KIND.test(action.kind ?? "") || hasImplementMethodsId(action) || GENERATE_TITLE.test(action.title);
}

const generate: Action = {
  id: "code.generate",
  title: "Generate…",
  // The reference narrows the server's code actions to the generate family and
  // falls back to its per-language generate entries; this port has no such
  // grammar-driven generator, so the server's actions are the whole list.
  run: async () => {
    const pos = await caretPosition();
    await runCodeActions({ start: pos, end: pos }, isGenerateAction, "Generate", "Nothing to generate here");
  },
};

const implementMethods: Action = {
  id: "code.implementMethods",
  title: "Implement Methods…",
  run: async () => {
    const pos = await caretPosition();
    await runCodeActions(
      { start: pos, end: pos },
      (a) => hasImplementMethodsId(a) || IMPLEMENT_TITLE.test(a.title),
      "Implement Members",
      "Nothing to implement",
    );
  },
};

const overrideMethods: Action = {
  id: "code.overrideMethods",
  title: "Override Methods…",
  run: async () => {
    const pos = await caretPosition();
    await runCodeActions(
      { start: pos, end: pos },
      (a) => OVERRIDE_TITLE.test(a.title),
      "Override Members",
      "Nothing to override",
    );
  },
};

/**
 * One IDEA refactoring, narrowed from the server's code actions by
 * `classifyAction`. The reference's Refactor menu keeps a picker per family and
 * asks the server with the kind that family declares; this does the same through
 * the shared code-action runner.
 */
function refactorAction(id: RefactoringId): Action {
  const r = refactoring(id)!;
  return {
    id: r.action,
    title: r.label,
    run: async () => {
      const doc = openDocument();
      if (!doc) return void notify({ kind: "info", text: "No file is open" });
      if (doc.readOnly) {
        return void notify({ kind: "info", text: cannotPerform("The file is read-only") });
      }
      const pos = await caretPosition();
      await runCodeActions(
        { start: pos, end: pos },
        (action) => classifyAction(action) === id,
        r.label.replace(/…$/, ""),
        cannotPerform(r.reason(false)),
      );
    },
  };
}

/**
 * Refactor This (Ctrl+T): the whole refactor family as one picker over the
 * server's actions, each row saying which IDEA refactoring it is.
 */
const refactorThis: Action = {
  id: "refactor.thisMenu",
  title: "Refactor This…",
  run: async () => {
    const pos = await caretPosition();
    await runCodeActions(
      { start: pos, end: pos },
      (action) => classifyAction(action) !== null,
      "Refactor This",
      "Nothing to refactor here",
    );
  },
};

/**
 * The reference's `code.showIntentions`: the server's fixes and refactors for
 * the caret, as a picker, applied through the same command the save-time path
 * uses. No action id is invented: the list and the apply both go through
 * `lsp_code_actions` / `lsp_apply_code_action`.
 */
const showIntentions: Action = {
  id: "code.showIntentions",
  title: "Show Context Actions",
  run: async () => {
    const pos = await caretPosition();
    await runCodeActions({ start: pos, end: pos }, () => true, "Context Actions", "No actions here");
  },
};

/**
 * Paste as Plain Text: the clipboard's text as it is, without the platform's
 * rich paste. The native editor's `insert` types it at the caret, which is the
 * plain-paste path this port has.
 */
const pasteAsPlainText: Action = {
  id: "code.pasteAsPlainText",
  title: "Paste as Plain Text",
  run: async () => {
    const doc = openDocument();
    const ref = editorRef();
    if (!doc || !ref) return void notify({ kind: "info", text: "No file is open" });
    if (doc.readOnly) return void notify({ kind: "info", text: "The file is read-only" });
    const text = await Clipboard.readText();
    if (!text) return void notify({ kind: "info", text: "The clipboard holds no text" });
    ref.insert(text);
  },
};

/**
 * Expression Type Info (Ctrl+Shift+P): the hover's code block reduced to the
 * type of the symbol at the caret, in the hover popup this port already has.
 */
const expressionTypeInfo: Action = {
  id: "code.expressionTypeInfo",
  title: "Expression Type Info",
  run: async () => {
    const doc = openDocument();
    if (!doc) return void notify({ kind: "info", text: "No file is open" });
    const shown = await showTypeInfoAtCaret();
    if (!shown) notify({ kind: "info", text: "No type information found" });
  },
};

/**
 * The reference's `code.parameterInfo`: the signature of the call the caret is
 * in, in a small popup under the caret that follows it inside the call and
 * closes on Escape or a move out of any call. A second press closes it, as the
 * reference's toggle does.
 */
const parameterInfo: Action = {
  id: "code.parameterInfo",
  title: "Parameter Info",
  run: async () => {
    const doc = openDocument();
    if (!doc) return void notify({ kind: "info", text: "No file is open" });
    // A press while the popup is up closes it, as the reference's toggle does.
    if (signatureHelpShown()) return closeSignatureHelp();
    const shown = await showSignatureHelpAtCaret();
    if (!shown) notify({ kind: "info", text: "No call at the caret" });
  },
};

/** The reference's error navigation: caret to the next line holding a diagnostic. */
function stepDiagnostic(dir: 1 | -1): Action["run"] {
  return async () => {
    const doc = openDocument();
    if (!doc) return void notify({ kind: "info", text: "No file is open" });
    const { files } = await import("../panels/problems");
    const here = await caretLine();
    // One entry per file, so the lines for this buffer come from its own entry.
    const entry = files().find((f) => f.path === doc.path);
    const forFile = (entry?.items ?? []).map((d) => d.range.start.line).sort((a, b) => a - b);
    if (!forFile.length) return void notify({ kind: "info", text: "No problems in this file" });
    const next =
      dir === 1
        ? (forFile.find((line) => line > here) ?? forFile[0])
        : ([...forFile].reverse().find((line) => line < here) ?? forFile[forFile.length - 1]);
    revealLine(next);
  };
}

const actions: Action[] = [
  quickDocumentation,
  quickDefinition,
  quickTypeDefinition,
  showIntentions,
  generate,
  implementMethods,
  overrideMethods,
  pasteAsPlainText,
  expressionTypeInfo,
  refactorThis,
  ...REFACTORINGS.map((r) => refactorAction(r.id)),
  parameterInfo,
  { id: "view.zoomIn", title: "Zoom In", run: zoomIn },
  { id: "view.zoomOut", title: "Zoom Out", run: zoomOut },
  { id: "view.resetZoom", title: "Reset Zoom", run: resetZoom },
  { id: "navigate.nextError", title: "Next Problem", run: stepDiagnostic(1) },
  { id: "navigate.prevError", title: "Previous Problem", run: stepDiagnostic(-1) },
];

export function registerEditorSurfaceActions(): () => void {
  return registerActions(actions);
}
