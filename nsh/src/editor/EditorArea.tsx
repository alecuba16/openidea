/**
 * The editor surface: one open document, rendered by nsh's native `Editor`.
 *
 * The document comes from the backend (`doc_open` / `doc_save`), so the buffer
 * stays authoritative there and this view is a client of it, as the desktop
 * app's CodeMirror editor is. Only the visible text is held here.
 */
import { Editor, type EditorRef } from "nsh/base";
import { cleanup, effect, Overlay, signal, Text, View, type Bounds } from "nsh";
import { call, invoke, nextRequestId, status as connection } from "../platform/ipc";
import { setCaret } from "../workbench/statusBar";
import { metrics } from "../ui/metrics";
import { completions, definitionTarget, fileDiagnostics, hoverText, resendDiagnostics, watchDiagnostics } from "./lsp";
import { editorFontSize } from "./zoom";

type DocumentInfo = {
  /** The backend's handle for this buffer; every later call names it, not the path. */
  id: number;
  path: string;
  text: string;
  version: number;
  language: string;
  dirty: boolean;
  readOnly: boolean;
};

/** The document shown in the editor area, or null when none is open. */
export const openDocument = signal<DocumentInfo | null>(null);
/**
 * The text the backend holds for the open document. `openDocument().text` is the
 * editor's value and runs ahead of it while the user types, so an edit has to be
 * diffed against this, never against itself.
 */
let backendText = "";
/** The title bar's tab text. */
const status = signal("");

/** The editor's ref, used to reveal a position when a panel opens a file. */
const editor = signal<EditorRef | null>(null);

/** What the hover popup shows and where (the hovered word's box), or null when it is closed. */
const hover = signal<{ text: string | null; diagnostics: string[]; bounds: Bounds } | null>(null);
/** Later hover answers drop earlier ones: the pointer moved to another word in between. */
let hoverSeq = 0;
/** The in-flight hover request, cancelled when another word is hovered. */
let hoverRequest: number | null = null;
/** The in-flight completion request, cancelled when the next keystroke asks again. */
let completionRequest: number | null = null;

function cancelHover() {
  if (hoverRequest === null) return;
  const id = hoverRequest;
  hoverRequest = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

function cancelCompletion() {
  if (completionRequest === null) return;
  const id = completionRequest;
  completionRequest = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

/** The editor's ref, for callers that run editor commands on the open buffer. */
export function editorRef(): EditorRef | null {
  return editor();
}

/**
 * Updates the backend's authoritative text after an edit this module made on
 * its behalf, so the next save diffs against what the backend holds.
 */
export function backendTextUpdated(text: string) {
  backendText = text;
}

/** Scrolls the open document to `line` (0-based) and puts the caret there. */
/**
 * Shows the same popup the pointer's hover uses, for the symbol at the caret:
 * what the reference's Quick Documentation key does.
 *
 * Returns whether there was anything to show. The docs come from the server, so
 * an empty answer leaves the popup closed rather than drawing an empty box.
 */
export async function showHoverAtCaret(): Promise<boolean> {
  const doc = openDocument();
  const ref = editor();
  if (!doc || !ref) return false;
  const box = await ref.caretBounds();
  if (!box) return false;
  const pos = await caretPosition();
  const seq = ++hoverSeq;
  const request = nextRequestId();
  hoverRequest = request;
  const text = await hoverText(doc.id, pos, request);
  if (seq !== hoverSeq || !text) return false;
  hoverRequest = null;
  hover.set({ text, diagnostics: [], bounds: box.pageBounds });
  return true;
}

export function revealLine(line: number) {
  editor()?.goToLine(line);
}

/** The caret, 0-based line and column, or the top-left of the buffer with no selection. */
export async function caretPosition(): Promise<{ line: number; col: number }> {
  const selections = await editor()?.selections();
  const primary = selections?.[selections.length - 1];
  return { line: primary?.head.line ?? 0, col: primary?.head.column ?? 0 };
}

/** The line the caret is on, 0-based. */
export async function caretLine(): Promise<number> {
  return (await caretPosition()).line;
}

export async function openFile(path: string) {
  status.set("opening");
  try {
    const doc = await call(invoke<DocumentInfo>("doc_open", { path }));
    backendText = doc.text;
    openDocument.set(doc);
    status.set("");
  } catch (e) {
    status.set(e instanceof Error ? e.message : String(e));
  }
}

export function closeFile() {
  openDocument.set(null);
  backendText = "";
}

/**
 * Saves the open buffer, storing `text` first when the editor holds edits the
 * backend has not seen.
 *
 * `doc_edit` takes a `ChangeSet` in character offsets (UTF-16, as the protocol
 * counts everywhere) plus the version it applies to, and the backend rejects a
 * stale base rather than guessing. Replacing the whole buffer from the editor's
 * value is the honest mapping for a client that does not track incremental
 * changes: on a stale base the save reloads the document and reports it instead
 * of overwriting another window's edit.
 */
export async function saveFile(text: string) {
  const doc = openDocument();
  if (!doc) return;
  try {
    let version = doc.version;
    if (text !== backendText) {
      version = await call(
        invoke<number>("doc_edit", {
          doc: doc.id,
          baseVersion: doc.version,
          changes: { changes: [{ from: 0, to: backendText.length, insert: text }] },
        }),
      );
      backendText = text;
    }
    await call(invoke<number>("doc_save", { doc: doc.id }));
    const saved = openDocument();
    if (saved) openDocument.set({ ...saved, text, version, dirty: false });
  } catch (e) {
    status.set(e instanceof Error ? e.message : String(e));
  }
}

const title = () => {
  const path = openDocument()?.path;
  return path ? (path.split("/").pop() ?? path) : "";
};

function TabStrip() {
  return (
    <View class="flex-row items-center gap-2 px-2 bg-background" style={{ height: metrics.tabStrip }}>
      <Text class="text-[12px] text-fg">{title()}</Text>
      <If when={openDocument()?.dirty}>
        <Text class="text-[11px] text-fg-secondary">modified</Text>
      </If>
    </View>
  );
}

export function EditorArea() {
  const doc = () => openDocument();
  const diagnostics = fileDiagnostics(() => doc()?.path ?? "");
  effect(() => {
    cleanup(watchDiagnostics());
  });
  effect(() => {
    // Diagnostics that arrived before this client mounted never re-emit on
    // their own; the resend covers a reconnect or a late opening the same way
    // the Problems panel's does.
    if (connection() !== "connected") return;
    void resendDiagnostics();
  });
  return (
    <View class="flex-1 bg-card rounded-lg">
      <If when={!!doc()} else={<EmptyEditor status={status()} />}>
        <View class="flex-1">
          <TabStrip />
          <View class="flex-1">
            <Editor
              ref={(node) => editor.set(node)}
              value={doc()?.text ?? ""}
              language={doc()?.language}
              readOnly={doc()?.readOnly}
              lineNumbers
              softWrap={false}
              // Zoom is the editor's alone: nsh cannot scale a native surface.
              fontSize={editorFontSize()}
              style={{ flex: 1 }}
              autoFocus
              diagnostics={diagnostics()}
              completion
              onChange={(e) => {
                const current = doc();
                if (current) openDocument.set({ ...current, text: e.value, dirty: true });
              }}
              onSelectionChange={(e) => {
                // The status bar's position widget reads this; the editor is the
                // only thing that knows where the caret is.
                const primary = e.selections[e.selections.length - 1];
                if (!primary) return setCaret(null);
                const { anchor, head } = primary;
                const selected = anchor.line === head.line ? Math.abs(head.column - anchor.column) : 1;
                setCaret({ line: head.line, col: head.column, selected });
              }}
              onHover={(e) => {
                const current = doc();
                if (!current) return;
                const seq = ++hoverSeq;
                cancelHover();
                const request = nextRequestId();
                hoverRequest = request;
                const messages = e.diagnostics.map((d) => d.message);
                // The diagnostics in the event answer at once; the server's text follows.
                if (messages.length) hover.set({ text: null, diagnostics: messages, bounds: e.pageBounds });
                void hoverText(current.id, { line: e.position.line, col: e.position.column }, request).then((text) => {
                  if (seq !== hoverSeq) return;
                  hoverRequest = null;
                  if (!text && !messages.length) {
                    hover.set(null);
                    return;
                  }
                  hover.set({ text, diagnostics: messages, bounds: e.pageBounds });
                });
              }}
              onHoverEnd={() => {
                hoverSeq += 1;
                cancelHover();
                hover.set(null);
              }}
              onCompletionRequest={(e) => {
                const current = doc();
                const ref = editor();
                if (!current || !ref) return;
                cancelCompletion();
                const request = nextRequestId();
                completionRequest = request;
                // The snapshot command sees the editor's own text, so typing is
                // never answered against the last saved version.
                void completions(
                  current.path,
                  current.text,
                  { line: e.position.line, col: e.position.column },
                  request,
                ).then((items) => {
                  completionRequest = null;
                  if (editor() !== ref) return;
                  ref.presentCompletions(e.id, items);
                });
              }}
              onDefinitionRequest={(e) => {
                const current = doc();
                const ref = editor();
                if (!current || !ref) return;
                const pos = { line: e.position.line, col: e.position.column };
                if (e.trigger === "hover") {
                  // Mod held over a word: underline it when a definition exists.
                  void definitionTarget(current.id, pos).then((target) => {
                    if (!target || editor() !== ref) return;
                    ref.presentDefinitionLink(e.id, e.range);
                  });
                  return;
                }
                void definitionTarget(current.id, pos).then((target) => {
                  if (!target) return;
                  void openFile(target.path);
                  revealLine(target.range.start.line);
                });
              }}
            />
          </View>
        </View>
      </If>
      <HoverPopup />
    </View>
  );
}

function HoverPopup() {
  const shown = () => hover();
  const close = () => {
    hoverSeq += 1;
    cancelHover();
    hover.set(null);
  };
  return (
    <If when={!!shown()}>
      <Overlay
        anchor={shown()?.bounds ?? null}
        placement="top"
        offset={4}
        margin={8}
        class="bg-popover rounded-md border border-border px-3 py-2"
        style={{ maxWidth: 360 }}
        onCancel={close}
        onPressOutside={close}
      >
        <View class="gap-1">
          <Each of={shown()?.diagnostics ?? []}>
            {(message) => <Text class="text-[12px] text-fg">{message()}</Text>}
          </Each>
          <If when={!!shown()?.text}>
            <Text class="text-[12px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
              {shown()?.text ?? ""}
            </Text>
          </If>
        </View>
      </Overlay>
    </If>
  );
}

function EmptyEditor(props: { status: string }) {
  return (
    <View class="flex-1 items-center justify-center gap-2">
      <Text class="text-[13px] text-fg-secondary">No file open</Text>
      <If when={!!props.status}>
        <Text class="text-[12px] text-fg-secondary">{props.status}</Text>
      </If>
    </View>
  );
}
