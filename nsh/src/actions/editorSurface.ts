/**
 * Editor keys the port answers with a surface of its own, where the reference's
 * key had nothing behind it before: quick documentation at the caret, the
 * server's context actions, and the editor's zoom.
 *
 * Only what is on a real wire is here. The reference's `code.quickDefinition`
 * (a peek popup), the refactor dialogs and the selection-expansion family stay
 * unregistered and listed in `keymap.test.ts`, because nsh has no popup that
 * peeks a definition in place and no refactor command.
 */
import { registerActions, type Action } from "../platform/actions";
import { notify } from "../platform/notifications";
import { call, invoke } from "../platform/ipc";
import {
  caretPosition,
  caretLine,
  closeSignatureHelp,
  openDocument,
  revealLine,
  showHoverAtCaret,
  showSignatureHelpAtCaret,
  signatureHelpShown,
  setOpenDocument,
} from "../editor/EditorArea";
import { resetZoom, zoomIn, zoomOut } from "../editor/zoom";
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

type CodeAction = {
  title: string;
  kind: string | null;
  disabledReason: string | null;
  isPreferred: boolean;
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
    const doc = openDocument();
    if (!doc) return void notify({ kind: "info", text: "No file is open" });
    const pos = await caretPosition();
    const range = { start: pos, end: pos };
    // `only` is a Rust Vec<String>: a null argument fails deserialisation
    // ("expected a sequence"), so the empty list means every kind.
    const actions = await call(invoke<CodeAction[]>("lsp_code_actions", { doc: doc.id, range, only: [] }));
    const usable = actions.filter((a) => !a.disabledReason);
    if (!usable.length) return void notify({ kind: "info", text: "No actions here" });
    const picked = await pickOne<CodeAction>({
      title: "Context Actions",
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
  showIntentions,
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
