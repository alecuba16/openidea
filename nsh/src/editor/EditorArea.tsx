/**
 * The editor surface: the ordered open documents and the focused one, rendered
 * by nsh's native `Editor`, as the desktop app's `model/tabs.ts` keeps them.
 *
 * The documents come from the backend (`doc_open` / `doc_save`), so buffers
 * stay authoritative there and this view is a client of them, as the desktop
 * app's CodeMirror editor is. Only the visible text is held here. The active
 * group's native `Editor` renders its focused document; a tab per document
 * sits above it, with the reference's `Tabs.tsx` gestures this shell's
 * primitives cover (press to focus, close button, middle-click close,
 * wheel-scrolling strip). The split ids' groups render around it from the
 * group model's layout tree (`editorGroups.ts`): each group draws its own
 * strip and its own native `Editor`, and a click activates it, which moves
 * its tabs into `tabs.ts`'s signals so every existing reader follows.
 *
 * Left out: no pointer-drag primitive exists here, so a splitter cannot be
 * dragged and sizes stay equal except maximize; a background group's editor
 * carries no completion, hover, signature, definition or gutter wiring (the
 * first click makes it active and the full editor takes over); one buffer
 * shown in two groups holds its text per group until save, and closing a
 * group with dirty tabs does not ask (the reference's guard is not ported),
 * the released files stay reachable through Reopen Closed Tab. No primitive
 * here can list the tabs that overflow the strip, so the reference's
 * overflow dropdown is not ported; the strip scrolls instead.
 */
import { AlertDialog, Editor, type EditorRef } from "nsh/base";
import { cleanup, computed, effect, Overlay, Scroll, signal, Text, View, type Bounds, type ViewRef } from "nsh";
import { Image, token } from "nsh";
import { call, invoke, nextRequestId, onEvent, status as connection } from "../platform/ipc";
import { setCaret, setStatusDocument } from "../workbench/statusBar";
import { metrics } from "../ui/metrics";
import { definitionSnippet } from "./definitionPeek";
import { selectionSize } from "./selectionSize";
import { takeSmartType, smartCompletions } from "./smartType";
import { presented } from "../platform/presentationAssistant";
import {
  completions,
  definitionTarget,
  fileDiagnostics,
  hoverContents,
  hoverText,
  inlineCompletion,
  resendDiagnostics,
  signatureHelp,
  signatureParts,
  watchDiagnostics,
  type SignatureHelpView,
} from "./lsp";
import { editorFontSize } from "./zoom";
import { clearCodeLens, lensBlocks, LensBlockView, refreshCodeLens } from "./codeLens";
import { clearInlayHints, inlayDecorations, refreshInlayHints } from "./inlayHints";
import { clearDocumentLinks, documentLinks, linkAt, openLink, refreshDocumentLinks } from "./documentLinks";
import { recordClosedTab } from "./closedTabs";
import { softWrap } from "./softWrap";
import { indentGuides, lineNumbers, whitespaceMarks } from "./localAppearance";
import { NewTaskPage } from "../ui/newTaskPage";
import { HexViewer } from "../ui/hexViewer";
import { ImageViewer } from "../ui/imageViewer";
import { NotebookEditor } from "../ui/notebookEditor";
import { editorSearch, FindBar, reportSearchResult, setFindTarget } from "./findBar";
import { applyTextChanges, patchDocument, type DocPatchedEvent } from "./docPatch";
import { fileIconFor, iconFor } from "../workbench/icons";
import { showContextMenu } from "../ui/contextMenu";
import { runAction } from "../platform/actions";
import { editorMenuItems } from "./editorMenu";
import { surfaceDecorations } from "./gutterMarks";
import { executionDecoration } from "./executionMark";
import { executionPoint } from "./executionPoint";
import { breakpoints as breakpointStore, toggleAt, writeBreakpoints } from "../panels/breakpoints";
import { inlineDecorations } from "../panels/dbInlineResults";
import { fileCoverageOf, isCoverageVisible } from "../panels/coverage";
import {
  appendAndFocus,
  closeAt,
  focusedIndex,
  focusTab,
  indexOfPage,
  indexOfPath,
  isPageTab,
  isViewerDocument,
  openDocuments,
  pageTab,
  togglePinAt,
  unpinnedIndices,
  viewerTab,
  type DocumentInfo,
  type IndentInfo,
  type PageTabKind,
  type ViewerKind,
} from "./tabs";
import { EditHistory, NavigationHistory, type Place } from "./navHistory";
import { extractTypeInfo } from "./typeInfo";
import { ids, type GroupState, type LayoutNode, type PaneId } from "./editorGroups";

export { focusTab };

/** The one pane the shell opens with, as the reference's workbench editor area does. */
const MAIN_PANE: PaneId = "main";

/** Pins or unpins the focused tab, as the reference's `togglePin` does; null with no tab open. */
export function toggleFocusedPin(): DocumentInfo | null {
  return togglePinAt(focusedIndex());
}

/** The focused document, or null when none is open; the callers' name for it. */
export const openDocument = computed<DocumentInfo | null>(() => openDocuments()[focusedIndex()] ?? null);

/** The wire's `editorconfig` indent fields, as far as they are set: no invented default, as the item shows nothing when empty. */
function withIndent(doc: DocumentInfo): DocumentInfo {
  const cfg = (
    doc as DocumentInfo & {
      editorconfig?: {
        indentStyle?: "space" | "tab" | null;
        indentSize?: number | null;
        tabWidth?: number | null;
      } | null;
    }
  ).editorconfig;
  const style = cfg?.indentStyle ?? null;
  const size = cfg?.indentSize ?? cfg?.tabWidth ?? null;
  const indent = style && size !== null ? ({ style, size } satisfies IndentInfo) : null;
  return indent ? { ...doc, indent } : doc;
}

/** What the position widget reports for one selection, over the focused text. */
function selectionFor(anchor: { line: number; column: number }, head: { line: number; column: number }) {
  return selectionSize(openDocument()?.text ?? "", anchor, head);
}

/**
 * The text the backend holds for the focused document. `openDocument().text` is
 * the editor's value and runs ahead of it while the user types, so an edit has
 * to be diffed against this, never against itself.
 */
let backendText = "";
/** The loading or error line under an empty editor area. */
const status = signal("");

/**
 * The editor groups, as the reference's group model keeps them: the active
 * pane's tabs live in `tabs.ts`'s signals (every existing reader follows them),
 * and the split state here holds the rest plus the layout. The actions run
 * over `groupView()`, which merges the two halves, and `commitGroups` writes a
 * changed state back. Sizes stay equal except maximize: this shell has no
 * pointer-drag primitive, so a splitter cannot be dragged.
 */
const splitState = signal<GroupState>({
  panes: { [MAIN_PANE]: { tabs: [], active: 0 } },
  layout: { kind: "pane", paneId: MAIN_PANE },
  activePane: MAIN_PANE,
});

/** The model view the split actions run over: the active pane's tabs are `tabs.ts`'s, not the copy taken when it last committed. */
function groupView(): GroupState {
  return {
    panes: { ...splitState().panes, [splitState().activePane]: { tabs: openDocuments(), active: focusedIndex() } },
    layout: splitState().layout,
    activePane: splitState().activePane,
  };
}

/**
 * The copy id a split mints is per tab, not per buffer: the backend holds one
 * buffer per open document, so a copy lands on the real buffer id when one
 * exists. Page and viewer tabs keep the minted id, whose range sits below the
 * buffer ids'.
 */
function rebindCopies(next: GroupState): GroupState {
  const real = new Map<string, number>();
  for (const pane of Object.values(next.panes))
    for (const t of pane.tabs) if (t.path && t.id >= 0 && !real.has(t.path)) real.set(t.path, t.id);
  const panes = Object.fromEntries(
    Object.entries(next.panes).map(([id, pane]) => [
      id,
      {
        tabs: pane.tabs.map((t) =>
          t.path && t.id < 0 && t.id <= -1_000_000 && real.has(t.path) ? { ...t, id: real.get(t.path)! } : t,
        ),
        active: pane.active,
      },
    ]),
  );
  return { ...next, panes };
}

/**
 * Releases the buffers of a pane a commit drops, when no remaining pane shows
 * the file. The reference asks about unsaved edits before closing a group;
 * this shell has no guard for a background group, so it closes without
 * asking, and the file keeps its place in Reopen Closed Tab's list.
 */
function releaseRemoved(before: GroupState, after: GroupState) {
  const remaining = new Set<string>();
  for (const pane of Object.values(after.panes)) for (const t of pane.tabs) if (t.path) remaining.add(t.path);
  const gone: DocumentInfo[] = [];
  for (const [id, pane] of Object.entries(before.panes)) {
    if (after.panes[id]) continue;
    for (const t of pane.tabs) {
      if (!t.path || isPageTab(t) || isViewerDocument(t) || remaining.has(t.path)) continue;
      if (gone.some((g) => g.path === t.path)) continue;
      gone.push(t);
    }
  }
  void release(gone);
}

/** Writes a changed group state back: `tabs.ts` keeps the active pane, `splitState` the rest and the layout. */
function commitGroups(next: GroupState) {
  const before = groupView();
  const merged = rebindCopies(next);
  releaseRemoved(before, merged);
  openDocuments.set(merged.panes[merged.activePane]!.tabs);
  focusedIndex.set(merged.panes[merged.activePane]!.active);
  splitState.set({
    panes: { ...merged.panes, [merged.activePane]: { tabs: openDocuments(), active: focusedIndex() } },
    layout: merged.layout,
    activePane: merged.activePane,
  });
  backendText = openDocument()?.text ?? "";
}

/**
 * Makes `paneId` the active pane: its tabs become `tabs.ts`'s, so every reader
 * of the open documents follows the switch. A commit first moves this pane's
 * own list away, so no tab is lost on the way.
 */
export function activateEditorPane(paneId: PaneId) {
  if (splitState().activePane === paneId || !splitState().panes[paneId]) return;
  splitState.update((s) => ({
    ...s,
    panes: { ...s.panes, [s.activePane]: { tabs: openDocuments(), active: focusedIndex() } },
  }));
  const pane = splitState().panes[paneId]!;
  openDocuments.set(pane.tabs);
  focusedIndex.set(pane.active);
  splitState.update((s) => ({ ...s, activePane: paneId }));
  backendText = openDocument()?.text ?? "";
}

/** The active pane's active tab, for the ids that move or copy a tab between groups. */
export function activePaneTab(): { paneId: PaneId; tabId: number } | null {
  const s = groupView();
  const group = s.panes[s.activePane];
  const tab = group?.tabs[group.active];
  return tab ? { paneId: s.activePane, tabId: tab.id } : null;
}

/** The group model's view for tests: the panes in visual order, the layout and the active pane. */
export function editorSplitView(): { paneIds: PaneId[]; layout: LayoutNode; activePane: PaneId } {
  const s = groupView();
  return { paneIds: ids(s), layout: s.layout, activePane: s.activePane };
}

/** The actions' seam over the group model, split off to `actions/editorSplits.ts` so the ids read one surface. */
export function forSplitActions(): {
  view: () => GroupState;
  commit: (next: GroupState) => void;
} {
  return { view: groupView, commit: commitGroups };
}

/** The one-group state again, for the tests that seed the tab list directly: the split state is this module's, so only it can reset it. */
export function resetEditorGroupsForTests() {
  splitState.set({
    panes: { [MAIN_PANE]: { tabs: openDocuments(), active: focusedIndex() } },
    layout: { kind: "pane", paneId: MAIN_PANE },
    activePane: MAIN_PANE,
  });
  backendText = openDocument()?.text ?? "";
}

/** The editor's ref, used to reveal a position when a panel opens a file. */
const editor = signal<EditorRef | null>(null);

/** Whether the editor holds the keyboard focus right now. */
let editorFocused = false;

/** Back / Forward places and the edits Last Edit Location walks, as the reference keeps them. */
export const navigation = new NavigationHistory();
export const edits = new EditHistory();

/** The caret the editor last reported, so an edit records where it actually happened. */
let lastCaret: { line: number; col: number } = { line: 0, col: 0 };

/** What the hover popup shows and where (the hovered word's box), or null when it is closed. */
const hover = signal<{ text: string | null; diagnostics: string[]; bounds: Bounds } | null>(null);
/** Later hover answers drop earlier ones: the pointer moved to another word in between. */
let hoverSeq = 0;
/** The in-flight hover request, cancelled when another word is hovered. */
let hoverRequest: number | null = null;
/** The inline-completion request in flight, so an older answer never lands. */
let inlineRequest: number | null = null;
/** The in-flight completion request, cancelled when the next keystroke asks again. */
let completionRequest: number | null = null;

/** What the signature-help popup shows and where (the caret's box, or the editor's box when the platform cannot place the caret), or null when it is closed. */
const signature = signal<(SignatureHelpView & { bounds: Bounds | null }) | null>(null);
/** Later signature answers drop earlier ones: the caret moved in between. */
let signatureSeq = 0;
/** The in-flight signature-help request, cancelled when the caret moves on. */
let signatureRequest: number | null = null;

function cancelSignatureHelp() {
  if (signatureRequest === null) return;
  const id = signatureRequest;
  signatureRequest = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

/** Closes the signature-help popup, as the reference's does on Escape or a caret move away from a call. */
export function closeSignatureHelp() {
  signatureSeq += 1;
  cancelSignatureHelp();
  signature.set(null);
}

/** The editor area's view, the signature popup's anchor when the caret has no box (the web editor answers none). */
const editorArea = signal<ViewRef | null>(null);

/** Asks the server for the call the caret is in and shows the answer under the caret; false when there is no call. */
async function presentSignatureHelp(): Promise<boolean> {
  const doc = openDocument();
  const ref = editor();
  if (!doc || !ref) return false;
  // The web editor's caretBounds resolves null; the popup then anchors on the editor itself.
  const box = await ref.caretBounds().catch(() => null);
  const pos = await caretPosition();
  const seq = ++signatureSeq;
  cancelSignatureHelp();
  const request = nextRequestId();
  signatureRequest = request;
  const help = await signatureHelp(doc.id, pos, request);
  if (seq !== signatureSeq) return false;
  signatureRequest = null;
  if (!help) {
    signature.set(null);
    return false;
  }
  signature.set({ ...help, bounds: box?.pageBounds ?? null });
  return true;
}

/**
 * Shows the signature help of the call at the caret, as the reference's
 * Parameter Info key does, and keeps it following the caret inside that call:
 * every selection change re-asks, and a move out of any call closes it.
 *
 * Returns whether there was anything to show, so the key can say nothing
 * rather than drawing an empty box.
 */
export async function showSignatureHelpAtCaret(): Promise<boolean> {
  const shown = await presentSignatureHelp();
  if (!shown) closeSignatureHelp();
  return shown;
}

/** Whether the signature-help popup is up, for the key that toggles it. */
export function signatureHelpShown(): boolean {
  return !!signature();
}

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

/** Whether the editor holds the keyboard focus; a prompt outside it must not take it. */
export function editorHasFocus(): boolean {
  return editorFocused;
}

/** Replaces one open document, for callers that hold `doc` and update it in place. */
export function setOpenDocument(doc: DocumentInfo) {
  openDocuments.update((docs) => docs.map((d) => (d.id === doc.id ? doc : d)));
}

/**
 * Applies the backend's own document edits, its `docPatched` events: a patch
 * whose base is the view's version lands in the open document's text, a base
 * the view has left behind is answered by a re-read of the server's buffer,
 * so the view cannot diverge from what the server holds. The baseline a save
 * diffs against moves with the patch, so the next save still replaces the
 * text the backend actually has.
 */
export function installDocPatch(): () => void {
  return onEvent("docPatched", (raw) => {
    const event = raw as DocPatchedEvent;
    const current = openDocuments().find((d) => d.id === event.doc);
    if (!current || isPageTab(current) || isViewerDocument(current)) return;
    // Typing here marks a document dirty without pushing it or moving its
    // version, so a matching base does not prove the patch was made against
    // this text; a dirty view re-reads instead of risking a corrupted apply.
    const outcome = current.dirty ? { kind: "reread" as const } : patchDocument(current, event);
    if (outcome.kind === "apply") {
      setOpenDocument(outcome.doc);
      if (openDocument()?.id === current.id) backendText = applyTextChanges(backendText, event.changes);
      return;
    }
    void call(invoke<DocumentInfo>("doc_snapshot", { doc: event.doc }))
      .then((snap) => {
        const stale = openDocuments().find((d) => d.id === event.doc);
        if (!stale) return;
        setOpenDocument({ ...stale, text: snap.text, version: snap.version, dirty: snap.dirty });
        if (openDocument()?.id === stale.id) backendText = snap.text;
      })
      .catch(() => {
        // A failed re-read leaves the view as it was; a later save's stale
        // base is rejected by the backend rather than corrupting it.
      });
  });
}

/** `bindings.ts`' `FileMove`: a path the edit renamed, from and to. */
type FileMove = { from: string; to: string };

/** The wire's `workspaceEditApplied` event. */
type WorkspaceEditAppliedEvent = { id: number; paths: string[]; moves: FileMove[] };

/** Whether `path` is `root` or inside it, as the reference's `isSameOrInside`. */
function isSameOrInside(path: string, root: string): boolean {
  return path === root || path.startsWith(`${root}/`);
}

/** The new path of `path` under `moves`, or itself when none moved it. */
export function movedPath(path: string, moves: readonly FileMove[]): string {
  for (const move of moves) if (isSameOrInside(path, move.from)) return `${move.to}${path.slice(move.from.length)}`;
  return path;
}

/**
 * Follows the moves of a workspace edit the backend applied, as the reference's
 * `editorsFollowAppliedMoves` (fileMoves.ts:90) does on `workspaceEditApplied`:
 * tabs open on a moved file reopen at its new path, before the file watcher
 * reports the old one gone and closes them. The buffer keeps its id, so only
 * the tab's path moves; nothing else about the document changes.
 */
export function installWorkspaceEditMoves(): () => void {
  return onEvent("workspaceEditApplied", (raw) => {
    const event = raw as WorkspaceEditAppliedEvent;
    if (!Array.isArray(event?.moves) || !event.moves.length) return;
    openDocuments.update((docs) =>
      docs.map((d) => {
        const next = movedPath(d.path, event.moves);
        return next === d.path ? d : { ...d, path: next };
      }),
    );
    const focused = openDocument();
    if (focused) backendText = focused.text;
  });
}

/**
 * Updates the backend's authoritative text after an edit this module made on
 * its behalf, so the next save diffs against what the backend holds.
 */
export function backendTextUpdated(text: string) {
  backendText = text;
}

/** Scrolls the open document to `line` (0-based) and puts the caret there. */
export function revealLine(line: number) {
  editor()?.goToLine(line);
}

/**
 * Puts the caret at `place` in the focused document, scrolling it into view.
 * The editor has no goToLineColumn, so a column goes through the selection.
 */
export function revealPlace(place: Place) {
  const ref = editor();
  if (!ref) return;
  if (place.col > 0) {
    const pos = { line: place.line, column: place.col };
    ref.setSelections([{ anchor: pos, head: pos }]);
  } else {
    ref.goToLine(place.line);
  }
}

/**
 * Moves to `place`, as a Back / Forward walk does. `back` and `forward` have
 * already moved `index` onto the entry, so this refreshes it in place instead
 * of recording a new one, which would drop the stack ahead of it.
 */
export async function goToPlace(place: Place) {
  await openTab(place.path);
  revealPlace(place);
  navigation.update(place);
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

/**
 * View > Expression Type Info: the hover's code block, reduced to the type, in
 * the same popup the pointer's hover uses. Returns whether there was a type.
 */
export async function showTypeInfoAtCaret(): Promise<boolean> {
  const doc = openDocument();
  const ref = editor();
  if (!doc || !ref) return false;
  const box = await ref.caretBounds();
  if (!box) return false;
  const pos = await caretPosition();
  const seq = ++hoverSeq;
  const request = nextRequestId();
  hoverRequest = request;
  const contents = await hoverContents(doc.id, pos, request);
  if (seq !== hoverSeq) return false;
  const info = extractTypeInfo(contents);
  if (!info) return false;
  hoverRequest = null;
  const fenced = info.language ? `\`\`\`${info.language}\n${info.text}\n\`\`\`` : `\`${info.text}\``;
  hover.set({ text: fenced, diagnostics: [], bounds: box.pageBounds });
  return true;
}

/**
 * Code > Quick Definition: the source of the symbol at the caret, the lines
 * around its definition, in the same popup the pointer's hover uses. The
 * reference peeks it in place from the server's resolved target; this reads the
 * target file's text, since the hover popup takes markdown rather than an editor
 * of its own. Returns whether there was anything to show.
 *
 * `kind` is the reference's Quick Type Definition: the type's declaration
 * (`lsp_goto` kind `typeDefinition`) rather than the value's.
 */
export async function showQuickDefinitionAtCaret(
  kind: "definition" | "typeDefinition" = "definition",
): Promise<boolean> {
  const doc = openDocument();
  const ref = editor();
  if (!doc || !ref) return false;
  const box = await ref.caretBounds();
  if (!box) return false;
  const pos = await caretPosition();
  // The kind's own wire call, as `navigate.typeDeclaration` makes it: the two
  // peek kinds differ only in what the server is asked for.
  type GotoTarget = NonNullable<Awaited<ReturnType<typeof definitionTarget>>>;
  let target: GotoTarget | null = null;
  try {
    const targets = await call(
      invoke<GotoTarget[]>("lsp_goto", {
        doc: doc.id,
        pos: { line: pos.line, col: pos.col },
        kind,
        exact: null,
      }),
    );
    target = targets[0] ?? null;
  } catch {
    target = null;
  }
  if (!target) return false;
  let text: string;
  try {
    text = await call(invoke<string>("fs_read_text", { path: target.path }));
  } catch {
    return false;
  }
  const snippet = definitionSnippet(text, target.range.start.line, target.range.end.line);
  if (!snippet.trim()) return false;
  const fenced = doc.language ? `\`\`\`${doc.language}\n${snippet}\n\`\`\`` : `\`${snippet}\``;
  hover.set({ text: fenced, diagnostics: [], bounds: box.pageBounds });
  return true;
}

/** The focused tab's index, for the actions that walk the strip. */
export function focusedTabIndex(): number {
  return focusedIndex();
}

/**
 * The layout node for `paneId`'s share of the split, as a sized view: the
 * model's sizes are percentages, which map to `flex` on the view, so the
 * pane grows by its share along whatever direction its parent split lays
 * out, and the active pane of a maximized split takes the whole split while
 * the others collapse, as the reference's maximize does. `flex` beats a
 * `width` / `height` percentage: a `flex-1` child would grow over it.
 * Components run once and signals re-render, so the share arrives as an
 * accessor: a prop read once would freeze the first layout the tree drew.
 */
function PaneSlot(props: { paneId: PaneId; share: () => number }) {
  const s = () => splitState();
  const active = () => s().activePane === props.paneId;
  const diag = fileDiagnostics(() => s().panes[props.paneId]?.tabs[s().panes[props.paneId]!.active]?.path ?? "");
  const paneDoc = () => {
    const pane = s().panes[props.paneId];
    return pane?.tabs[pane.active] ?? null;
  };
  const paneView = (
    <View
      testID={`editor-group-${props.paneId}`}
      style={{ flex: props.share() }}
      onPress={() => activateEditorPane(props.paneId)}
    >
      <If when={active()}>
        <ActivePaneBody />
      </If>
      <If when={!active()}>
        <View class="flex-1">
          <View testID={`tab-strip-${props.paneId}`} class="bg-background" style={{ height: metrics.tabStrip }}>
            <Scroll class="flex-1" horizontal bounces={false} style={{ height: metrics.tabStrip }}>
              <View class="flex-row items-center gap-1 px-1 py-1">
                <Each of={s().panes[props.paneId]?.tabs ?? []} key={(t) => t.id}>
                  {(_, i) => <BackgroundTab paneId={props.paneId} index={i()} />}
                </Each>
              </View>
            </Scroll>
          </View>
          <If when={!!paneDoc()?.page && paneDoc()?.page === "newTask"}>
            <NewTaskPage />
          </If>
          <If when={paneDoc()?.viewer === "image"}>
            <ImageViewer path={paneDoc()?.path ?? ""} />
          </If>
          <If when={paneDoc()?.viewer === "hex"}>
            <HexViewer path={paneDoc()?.path ?? ""} />
          </If>
          <If when={!paneDoc()?.page && !paneDoc()?.viewer}>
            <Editor
              value={paneDoc()?.text ?? ""}
              language={paneDoc()?.language}
              readOnly={paneDoc()?.readOnly}
              lineNumbers={lineNumbers()}
              showWhitespaces={whitespaceMarks()}
              indentGuides={indentGuides()}
              softWrap={softWrap()}
              fontSize={editorFontSize()}
              style={{ flex: 1 }}
              diagnostics={diag()}
              onFocus={() => activateEditorPane(props.paneId)}
              onChange={(e) => {
                const pane = s().panes[props.paneId];
                const current = pane?.tabs[pane.active];
                if (!current) return;
                // An inactive group's edit stays local to its copy: the shared
                // buffer's owner is the backend, and focus decides whose edit
                // the wire sees. Focus moves here first, so the edit belongs to
                // the group the user is working in.
                activateEditorPane(props.paneId);
                const doc = openDocuments()[focusedIndex()];
                if (doc) setOpenDocument({ ...doc, text: e.value, dirty: true });
                backendText = e.value;
              }}
            />
          </If>
        </View>
      </If>
    </View>
  );
  return paneView;
}

/**
 * One tab of an inactive group: the same visuals as the active strip's, but a
 * press first activates the group so every existing handler then works on
 * it, and a clean close removes the tab from that group's own list.
 */
function BackgroundTab(props: { paneId: PaneId; index: number }) {
  const s = () => splitState();
  const doc = () => s().panes[props.paneId]?.tabs[props.index];
  const name = () => (doc()?.page ? pageTabTitle(doc()!.page!) : tabTitle(doc()?.path ?? ""));
  const close = () => {
    const current = doc();
    if (!current) return;
    if (current.dirty) {
      // A dirty background tab needs the guarded close, which asks; focus
      // moves there first, as the reference's tab close on a background group.
      activateEditorPane(props.paneId);
      const at = openDocuments().findIndex((d) => d.id === current.id);
      if (at >= 0) void closeTabGuarded(at).then((d) => d && void release([d]));
      return;
    }
    // A clean tab goes without a dialog, as `closeAt` does on the active pane.
    const next = groupView();
    const pane = next.panes[props.paneId];
    if (!pane) return;
    const remaining = pane.tabs.filter((t) => t.id !== current.id);
    const active = Math.min(pane.active, Math.max(remaining.length - 1, 0));
    commitGroups({ ...next, panes: { ...next.panes, [props.paneId]: { tabs: remaining, active } } });
    recordClosedTab(current);
    const shownElsewhere = Object.values(groupView().panes).some((p) =>
      p.tabs.some((t) => t.path === current.path && t.path !== ""),
    );
    if (!shownElsewhere) {
      // No other group shows the file: the buffer goes back to the backend.
      void release([current]);
    }
  };
  return (
    <View class="flex-row items-center gap-1 shrink-0">
      <View
        class="flex-row items-center gap-1 shrink-0 hover:bg-bg-hover selected:bg-bg-stripe-selected"
        style={{ height: metrics.tab, paddingLeft: 8, paddingRight: 18, borderRadius: metrics.radiusTab }}
        role="tab"
        accessibilityLabel={doc()?.page ? name() : doc()?.path}
        onPress={() => activateEditorPane(props.paneId)}
        onAuxClick={(e) => {
          if (e.button === "middle") close();
        }}
      >
        <Image src={doc()?.page ? iconFor("agents") : fileIconFor(name())} style={{ width: 14, height: 14 }} />
        <Text class="text-[13px] text-fg-secondary selected:text-fg">{name()}</Text>
        <If when={doc()?.dirty}>
          <View class="rounded-full bg-accent" style={{ width: 6, height: 6 }} />
        </If>
      </View>
      <View
        class="items-center justify-center rounded-sm hover:bg-bg-hover"
        role="button"
        accessibilityLabel={`Close ${name()}`}
        style={{ width: 16, height: 16 }}
        onPress={close}
        onAuxClick={(e) => {
          if (e.button === "middle") close();
        }}
      >
        <Image src={iconFor("close")} style={{ width: 11, height: 11, tintColor: token("fg-icon") }} />
      </View>
    </View>
  );
}

/**
 * Switches to tab `index` as a user gesture (a click, Next / Previous Tab). The
 * reference counts a tab switch as a navigation, so the place left stays
 * reachable with Back; an internal focus change (closing a tab, saving a dirty
 * one) uses `focusTab` and records nothing.
 */
export function selectTab(index: number) {
  const doc = openDocuments()[index];
  if (!doc) return;
  focusTab(index);
  // The editor puts the caret of a freshly shown buffer at its start; an edit
  // before the first selection report must not record the previous file's.
  lastCaret = { line: 0, col: 0 };
  // A page tab has no place of its own to come back to, so it records nothing.
  if (!isPageTab(doc) && !isViewerDocument(doc)) navigation.update({ path: doc.path, line: 0, col: 0 }, true);
}

/** How many tabs are open, for the actions that walk the strip. */
export function openTabCount(): number {
  return openDocuments().length;
}

/**
 * Drops a tab without asking: the caller has already settled the buffer's
 * edits. Focus follows the reference's `removeTabs` with its MRU collapsed to
 * a list: the tab after the closed one, else the one before it, else none.
 */
export function closeTabAt(index: number): DocumentInfo | null {
  const closed = closeAt(index);
  // Every close path passes here, so Reopen Closed Tab sees them all.
  if (closed) recordClosedTab(closed);
  if (closed) backendText = openDocuments()[focusedIndex()]?.text ?? "";
  return closed;
}

/**
 * Closes the focused tab without asking, as the old single-document
 * `closeFile` did; the dirty guard below sits in front of the callers that
 * can drop edits, and the actions use it.
 */
export function closeFile() {
  closeTabAt(focusedIndex());
}

/**
 * Opens `path`, reusing its tab when it is already open, as the reference's
 * `openInput` dedupes by input: a repeated open only focuses, so the buffer
 * keeps its edits and its backend handle. A new tab lands at the end, focused.
 */
export async function openFile(path: string) {
  await openTab(path);
  // A file switch is a navigation, as the reference's `update` treats a tab
  // change: the place left behind stays reachable with Back.
  navigation.update({ path, line: 0, col: 0 }, true);
}

/**
 * Opens the page tab of `page`, focusing the open one rather than appending a
 * second, as the reference's home tab does. No backend buffer is involved.
 */
export function openPageTab(page: PageTabKind) {
  const open = indexOfPage(page);
  if (open !== -1) {
    focusTab(open);
    return;
  }
  appendAndFocus(pageTab(page));
}

/** The image extensions the reference's image viewer takes, case-insensitive. */
const IMAGE_EXTENSIONS = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg"]);

const isImagePath = (path: string) => {
  const ext = path.slice(path.lastIndexOf(".") + 1).toLowerCase();
  return path.includes(".") && IMAGE_EXTENSIONS.has(ext);
};

/** The notebook files the reference's notebook editor kind takes (index.ts:138). */
const isNotebookPath = (path: string) => /\.ipynb$/i.test(path);

/** Opens `path` without touching the navigation history; `openFile` records it. */
async function openTab(path: string) {
  const open = indexOfPath(path);
  if (open !== -1) {
    focusTab(open);
    lastCaret = { line: 0, col: 0 };
    return;
  }
  status.set("opening");
  try {
    // The reference opens .ipynb files in its notebook editor kind, never as text.
    if (isNotebookPath(path)) {
      const doc = viewerTab(path, "notebook");
      appendAndFocus(doc);
      backendText = "";
      status.set("");
      return;
    }
    // The reference opens binary and oversized files in viewers, not editors.
    const probe = await call(invoke<{ size: number; binary: boolean; tooLarge: boolean }>("fs_probe", { path }));
    if (probe.binary || probe.tooLarge) {
      const viewer: ViewerKind = isImagePath(path) ? "image" : "hex";
      const doc = viewerTab(path, viewer);
      appendAndFocus(doc);
      backendText = "";
      status.set("");
      return;
    }
    const doc = await call(invoke<DocumentInfo>("doc_open", { path }));
    appendAndFocus(withIndent(doc));
    backendText = doc.text;
    status.set("");
  } catch (e) {
    status.set(e instanceof Error ? e.message : String(e));
  }
}

/**
 * Saves the focused buffer, storing `text` first when the editor holds edits
 * the backend has not seen.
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
  // A page or viewer tab has no backend buffer to save into.
  if (!doc || isPageTab(doc) || isViewerDocument(doc)) return;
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
    if (saved && saved.id === doc.id) setOpenDocument({ ...saved, text, version, dirty: false });
    // What the servers deduced from the file before the save is stale now.
    void refreshInlayHints({ ...doc, text });
    void refreshCodeLens(doc);
  } catch (e) {
    status.set(e instanceof Error ? e.message : String(e));
  }
}

/**
 * Closes tab `index`, asking about unsaved edits first, as the reference's
 * `removeGuarded` asks for each document losing its last tab. Save uses
 * `saveFile`, which needs the focused tab, so a dirty unfocused tab is focused
 * before its save runs. Resolves with the closed document, for the caller that
 * releases its backend buffer, or null when the close did not happen.
 */
export async function closeTabGuarded(index: number): Promise<DocumentInfo | null> {
  const doc = openDocuments()[index];
  if (!doc) return null;
  if (doc.dirty) {
    focusTab(index);
    const result = await AlertDialog.show({
      title: "Unsaved Changes",
      description: `${tabTitle(doc.path)} has unsaved changes. Save before closing?`,
      actions: [
        { id: "discard", label: "Discard", role: "destructive" },
        { id: "save", label: "Save", role: "default" },
        { id: "cancel", label: "Cancel", role: "cancel" },
      ],
    });
    if (result.action === "cancel" || !result.action) return null;
    if (result.action === "save") await saveFile(doc.text);
  }
  return closeTabAt(index);
}

/** The focused tab, guarded against unsaved edits; for the menu's Close Tab. */
export async function closeFocusedTab(): Promise<DocumentInfo | null> {
  return closeTabGuarded(focusedIndex());
}

/**
 * Closes every tab but `index`, keeping the pinned ones, as the reference's
 * `closeOthers` does: a pinned tab is a keep, not a close, so it stays without
 * a refusal. The kept tab is focused at the end, as the close of the last
 * other would have left it.
 */
export async function closeOtherTabsGuarded(index: number): Promise<DocumentInfo[]> {
  const keep = openDocuments()[index];
  if (!keep) return [];
  const closed = await closeIndicesGuarded(unpinnedIndices(keep.id));
  focusTab(
    Math.max(
      openDocuments().findIndex((d) => d.id === keep.id),
      0,
    ),
  );
  return closed;
}

/** Closes the given indices one at a time, because a Cancel stops the ones after it. */
async function closeIndicesGuarded(indices: number[]): Promise<DocumentInfo[]> {
  const closed: DocumentInfo[] = [];
  // Highest first: each close keeps the later indices valid without recomputing them.
  for (const index of [...indices].sort((a, b) => b - a)) {
    // oxlint-disable-next-line no-await-in-loop -- a Cancel must stop the ones after it
    const gone = await closeTabGuarded(index);
    if (!gone) return closed;
    closed.unshift(gone);
  }
  return closed;
}

/**
 * Closes every tab, pinned ones included: the project switch's close, which
 * must leave nothing behind because `open_project` re-roots the backend. A
 * Cancel stops it with the rest untouched, which is what keeps the switch
 * itself from running.
 */
export async function closeAllTabsForce(): Promise<DocumentInfo[]> {
  return closeIndicesGuarded(openDocuments().map((_, i) => i));
}

/** Releases the backend buffers of the documents a close took, as the desktop's close does. */
export async function release(closed: DocumentInfo[]) {
  await Promise.all(
    closed
      // A page or viewer tab never had a buffer, so there is nothing to release.
      .filter((doc) => !isPageTab(doc) && !isViewerDocument(doc))
      .map((doc) => call(invoke("doc_close", { doc: doc.id })).catch(() => {})),
  );
}

/** One tab's file name, as the reference's tab titles read. */
function tabTitle(path: string) {
  return path.split("/").pop() ?? path;
}

/** A page tab's title: the reference titles its New Task page tab `New Agent Task` (measured). */
export function pageTabTitle(page: PageTabKind): string {
  return page === "newTask" ? "New Agent Task" : page;
}

/**
 * One tab: file icon, file name, the modified dot while the buffer holds
 * unsaved edits, a close button and middle-click close, as the reference's
 * `Tabs.tsx` draws them. A pinned tab swaps its close button for an unpin
 * one, as the reference's does, and its middle click unpins. The close button
 * is a sibling, not a child: a press has no `stopPropagation` here, so the
 * button must not sit inside the view that focuses the tab.
 */
function Tab(props: { index: number }) {
  const doc = () => openDocuments()[props.index];
  const focused = () => focusedIndex() === props.index;
  const pinned = () => !!doc()?.pinned;
  const name = () => {
    const d = doc();
    return d?.page ? pageTabTitle(d.page) : tabTitle(d?.path ?? "");
  };
  return (
    <View class="flex-row items-center gap-1 shrink-0">
      <View
        class="flex-row items-center gap-1 shrink-0 hover:bg-bg-hover selected:bg-bg-stripe-selected"
        style={{ height: metrics.tab, paddingLeft: 8, paddingRight: 18, borderRadius: metrics.radiusTab }}
        role="tab"
        accessibilityLabel={doc()?.page ? name() : doc()?.path}
        accessibilityState={{ selected: focused() }}
        onPress={() => selectTab(props.index)}
        onAuxClick={(e) => {
          if (e.button === "middle") void closeTabGuarded(props.index).then((d) => d && void release([d]));
        }}
        onContextMenu={(e) => void tabMenu(props.index, e.pagePosition)}
      >
        <Image src={doc()?.page ? iconFor("agents") : fileIconFor(name())} style={{ width: 14, height: 14 }} />
        <Text class="text-[13px] text-fg-secondary selected:text-fg">{name()}</Text>
        <If when={doc()?.dirty}>
          <View class="rounded-full bg-accent" style={{ width: 6, height: 6 }} />
        </If>
      </View>
      <View
        class="items-center justify-center rounded-sm hover:bg-bg-hover"
        role="button"
        accessibilityLabel={pinned() ? `Unpin ${name()}` : `Close ${name()}`}
        style={{ width: 16, height: 16 }}
        onPress={() =>
          pinned()
            ? void togglePinAt(props.index)
            : void closeTabGuarded(props.index).then((d) => d && void release([d]))
        }
        onAuxClick={(e) => {
          if (e.button === "middle") void closeTabGuarded(props.index).then((d) => d && void release([d]));
        }}
      >
        <Image
          src={iconFor(pinned() ? "pin" : "close")}
          style={{ width: 11, height: 11, tintColor: token("fg-icon") }}
        />
      </View>
    </View>
  );
}

/** The tab's context menu, as the reference's `contextMenus.ts` builds from the tab. */
function tabMenu(index: number, at: { x: number; y: number }) {
  const pinned = !!openDocuments()[index]?.pinned;
  return showContextMenu({
    x: at.x,
    y: at.y,
    items: [
      { value: "editor.closeTab", label: "Close Tab" },
      { value: "editor.closeOtherTabs", label: "Close Other Tabs" },
      { value: "editor.closeAllTabs", label: "Close All Tabs" },
      { kind: "separator" },
      { value: "editor.pinTab", label: pinned ? "Unpin Tab" : "Pin Tab" },
      { kind: "separator" },
      /* The reference's `bookmarks.bookmarkOpenTabs` entry, where the reference's tab menu carries it. */
      { value: "editor.bookmarkOpenTabs", label: "Bookmark Open Tabs…" },
    ],
  }).then(async (picked) => {
    if (!picked) return;
    if (picked === "editor.pinTab") {
      togglePinAt(index);
      return;
    }
    if (picked === "editor.bookmarkOpenTabs") {
      // Dynamic: bookmarks imports this module for the caret and open documents, so a static import would cycle.
      const { bookmarkOpenTabs } = await import("../panels/bookmarks");
      await bookmarkOpenTabs();
      return;
    }
    const closed =
      picked === "editor.closeTab"
        ? [await closeTabGuarded(index)].filter((doc): doc is DocumentInfo => !!doc)
        : picked === "editor.closeOtherTabs"
          ? await closeOtherTabsGuarded(index)
          : await closeAllTabsForce();
    await release(closed);
  });
}

/**
 * The tab strip: every open document as a tab, horizontally scrollable so many
 * tabs clip instead of squeezing the editor below. The wheel scrolls it, as
 * the reference's strip scrolls its own.
 */
function TabStrip() {
  return (
    <View testID="tab-strip" class="bg-background" style={{ height: metrics.tabStrip }}>
      <Scroll class="flex-1" horizontal bounces={false} style={{ height: metrics.tabStrip }}>
        <View class="flex-row items-center gap-1 px-1 py-1">
          <Each of={openDocuments()} key={(doc) => doc.id}>
            {(_, index) => <Tab index={index()} />}
          </Each>
        </View>
      </Scroll>
    </View>
  );
}

/** The document whose hints and lenses were last asked for, so an edit does not ask again: the save and the diagnostics effects do. */
const askedFor = signal<number | null>(null);

/**
 * The layout tree as views: a split lays its children out along its direction,
 * each taking its share of it, and a pane renders its group's surface. A
 * single-pane layout skips the split machinery and renders the active pane's
 * body alone, exactly as the one-group editor always did. The recursion goes
 * through `If` and `Each`, the reactive branch and list primitives, not
 * through a component reading a prop once: a component runs once, so a
 * prop-read tree would draw its first layout and never re-draw.
 */
function PaneTree(props: { node: () => LayoutNode; share: () => number }) {
  const pane = () => props.node() as Extract<LayoutNode, { kind: "pane" }>;
  return (
    <If when={props.node().kind === "pane"} else={<SplitBody node={props.node} share={props.share} />}>
      <PaneSlot paneId={pane().paneId} share={props.share} />
    </If>
  );
}

/** A split node's body: one `PaneTree` per child, keyed by the child itself so reordering re-keys. */
function SplitBody(props: { node: () => LayoutNode; share: () => number }) {
  const node = () => props.node() as Extract<LayoutNode, { kind: "split" }>;
  const row = () => node().dir === "row";
  return (
    // The nested split takes its own share of its parent, as a pane does: a
    // fixed `flex: 1` would overtake a sibling pane's percentage share. The
    // panes share the editor area's one island, separated by the reference's
    // 1px --border hairline (Splitter.module.css .handle), not two islands.
    <View class={row() ? "flex-row" : undefined} style={{ flex: props.share() }}>
      <Each of={node().children} key={(c) => JSON.stringify(c)}>
        {(child: () => LayoutNode, i: () => number) => (
          <>
            <If when={i() > 0}>
              <View class="bg-border" style={row() ? { width: 1 } : { height: 1 }} />
            </If>
            <PaneTree node={child} share={() => node().sizes[i()] ?? 100 / node().children.length} />
          </>
        )}
      </Each>
    </View>
  );
}

/**
 * The active pane's body: the strip, the editor or viewer, exactly as the
 * one-group editor drew them, so `editorRef()` keeps its meaning and every
 * popup keeps its anchor while the layout around it changes.
 */
function ActivePaneBody() {
  const doc = () => openDocument();
  const diagnostics = fileDiagnostics(() => doc()?.path ?? "");
  const gutterAndRuler = () => {
    const marks = surfaceDecorations({
      breakpoints: breakpointStore,
      path: () => doc()?.path ?? "",
      diagnostics,
      coverage: () => (isCoverageVisible() ? fileCoverageOf(doc()?.path ?? "") : null),
    })();
    const exec = executionPoint();
    return exec && exec.path === (doc()?.path ?? "") ? [executionDecoration(exec.line), ...marks] : marks;
  };
  return (
    <If when={!!doc()} else={<EmptyEditor status={status()} />}>
      <View class="flex-1">
        <TabStrip />
        {/* The find bar, in flow under the strip as the reference lays it
            (`.findContainer`), so opening it pushes the buffer down instead of
            floating over the text. */}
        <If when={!doc()?.page && !doc()?.viewer}>
          <FindBar />
        </If>
        {/* A page tab draws its page instead of a text editor: no buffer, no
            caret, no diagnostics. */}
        <If when={!!doc()?.page}>
          <If when={doc()?.page === "newTask"}>
            <NewTaskPage />
          </If>
        </If>
        <If when={doc()?.viewer === "image"}>
          <ImageViewer path={doc()?.path ?? ""} />
        </If>
        <If when={doc()?.viewer === "hex"}>
          <HexViewer path={doc()?.path ?? ""} />
        </If>
        <If when={doc()?.viewer === "notebook"}>
          <NotebookEditor path={doc()?.path ?? ""} />
        </If>
        <If when={!doc()?.page && !doc()?.viewer}>
          <View
            class="flex-1"
            ref={(node) => {
              editorArea.set(node);
            }}
          >
            <Editor
              ref={(node) => {
                editor.set(node);
                setFindTarget(node);
              }}
              value={doc()?.text ?? ""}
              language={doc()?.language}
              readOnly={doc()?.readOnly}
              lineNumbers={lineNumbers()}
              showWhitespaces={whitespaceMarks()}
              indentGuides={indentGuides()}
              softWrap={softWrap()}
              // Zoom is the editor's alone: nsh cannot scale a native surface.
              fontSize={editorFontSize()}
              search={editorSearch()}
              onSearchChange={(e) => reportSearchResult(e.result)}
              style={{ flex: 1 }}
              autoFocus
              onFocus={() => {
                editorFocused = true;
              }}
              onBlur={() => {
                editorFocused = false;
              }}
              diagnostics={diagnostics()}
              // The hints are the decorations; the diagnostics above are the
              // editor's own prop, so neither list replaces the other.
              decorations={[...inlayDecorations(), ...inlineDecorations(), ...gutterAndRuler()]}
              gutterDecorationsWidth={12}
              onLineNumberPress={(e) => {
                const path = doc()?.path;
                if (path) void writeBreakpoints(toggleAt(breakpointStore(), path, e.line), path);
              }}
              onContextMenu={(e) => {
                void (async () => {
                  // The reference asks whether the caret has a selection for its Cut,
                  // Copy and Find in Files rows, so the menu reads the editor's own.
                  const selections = (await editor()?.selections()) ?? [];
                  const hasSelection = selections.some(
                    (s) => s.anchor.line !== s.head.line || s.anchor.column !== s.head.column,
                  );
                  const picked = await showContextMenu({
                    x: e.x,
                    y: e.y,
                    // The reference's Source Definition row needs the file's language.
                    items: editorMenuItems(hasSelection, doc()?.language ?? null),
                  });
                  if (picked) void runAction(picked);
                })();
              }}
              blocks={lensBlocks()}
              renderBlock={(block) => <LensBlockView doc={doc()?.id ?? null} value={block} />}
              completion
              onChange={(e) => {
                const current = doc();
                if (current) setOpenDocument({ ...current, text: e.value, dirty: true });
                // A user edit is a Last Edit Location candidate, as the reference's
                // `onUserEdit` records: where the caret was when the text changed.
                if (current) edits.record({ path: current.path, ...lastCaret });
              }}
              onSelectionChange={(e) => {
                // The status bar's position widget reads this; the editor is the
                // only thing that knows where the caret is.
                const primary = e.selections[e.selections.length - 1];
                if (!primary) return setCaret(null);
                const { anchor, head } = primary;
                setCaret({
                  line: head.line,
                  col: head.column,
                  ...selectionFor(anchor, head),
                });
                lastCaret = { line: head.line, col: head.column };
                // A caret move keeps the current history entry up to date without
                // adding one: only jumps record entries, so typing fills nothing.
                const open = doc();
                if (open) navigation.update({ path: open.path, ...lastCaret });
                // While the popup is up it follows the caret inside the call;
                // outside any call the empty answer closes it.
                if (signature()) void presentSignatureHelp();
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
                // never answered against the last saved version. The smart
                // lookup runs its own request, over the raw items the resolve
                // needs (`data` / `server`), which the mapped items drop.
                const smart = takeSmartType();
                const answer = smart
                  ? smartCompletions(
                      current.id,
                      current.path,
                      current.text,
                      { line: e.position.line, col: e.position.column },
                      request,
                      e.query,
                      current.text[e.queryStart - 1] === ".",
                    )
                  : completions(
                      current.path,
                      current.text,
                      {
                        line: e.position.line,
                        col: e.position.column,
                      },
                      request,
                    );
                void answer.then((items) => {
                  completionRequest = null;
                  if (editor() !== ref) return;
                  ref.presentCompletions(e.id, items);
                });
              }}
              onInlineCompletionRequest={(e) => {
                const current = doc();
                const ref = editor();
                if (!current || !ref) return;
                // The editor asks after its own pause in typing, so one request
                // per ask and the stale answer dropped by request id.
                const request = nextRequestId();
                inlineRequest = request;
                const pos = { line: e.position.line, col: e.position.column };
                void inlineCompletion(current.id, pos, request, true).then((text) => {
                  if (inlineRequest !== request || editor() !== ref) return;
                  inlineRequest = null;
                  if (text) ref.presentInlineCompletion(e.id, text);
                  else ref.hideInlineCompletion();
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
                  if (target) {
                    void openFile(target.path);
                    revealLine(target.range.start.line);
                    return;
                  }
                  // No definition: a document link the server reported may
                  // still cover the word, as the reference's editor falls back
                  // to its links for the same press.
                  const link = linkAt(documentLinks(), pos);
                  if (link) void openLink(link, openFile, revealLine);
                });
              }}
            />
          </View>
        </If>
      </View>
    </If>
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
  effect(() => {
    // A reload may learn new values without a tab change, as the backend emits
    // `docEncoding`; the status items read them off the open documents.
    cleanup(
      onEvent("docEncoding", (raw) => {
        const event = raw as { doc: number; encoding: string; hasBom: boolean; lineEnding: string };
        const current = openDocuments().find((d) => d.id === event.doc);
        if (current)
          setOpenDocument({
            ...current,
            encoding: event.encoding,
            hasBom: event.hasBom,
            lineEnding: event.lineEnding,
          });
      }),
    );
  });
  effect(() => {
    // The backend's own edits (a refactoring, a formatter, the property
    // editor's argument write) reach the open documents' text; without this
    // only a re-open showed them.
    cleanup(installDocPatch());
  });
  effect(() => {
    // A workspace edit that moved or renamed files takes the open tabs with
    // it, as the reference's `workspaceEditApplied` handling does, before the
    // watcher reports the old paths gone.
    cleanup(installWorkspaceEditMoves());
  });
  effect(() => {
    // The focused document's own attributes fill the status bar's document
    // items; they change with the tab, not with the connection. A page tab has
    // no file, so the items empty out rather than describing one.
    const current = doc();
    setStatusDocument(
      current && !isPageTab(current) && !isViewerDocument(current)
        ? {
            lineEnding: current.lineEnding ?? "",
            encoding: current.encoding ?? "",
            hasBom: current.hasBom ?? false,
            indent: current.indent ?? null,
            readOnly: current.readOnly,
          }
        : null,
    );
  });
  effect(() => {
    // Hints and lenses belong to one document: ask when another is focused
    // (its text edits do not ask again, the save and the diagnostics below
    // do), and show none when the editor empties out. A page tab has no
    // buffer to ask about.
    const current = doc();
    if (!current || isPageTab(current) || isViewerDocument(current)) {
      askedFor.set(null);
      clearInlayHints();
      clearCodeLens();
      clearDocumentLinks();
      return;
    }
    const askedForDoc = askedFor();
    if (askedForDoc === current.id) return;
    askedFor.set(current.id);
    void refreshInlayHints(current);
    void refreshCodeLens(current);
    void refreshDocumentLinks(current);
  });
  effect(() => {
    // A diagnostic the servers emit means the text they saw changed: their
    // hints moved with it, so ask again while their answers are still fresh.
    if (!diagnostics()) return;
    const current = doc();
    if (current) void refreshInlayHints(current);
  });
  return (
    <View class="flex-1 bg-card rounded-lg">
      <PaneTree node={() => splitState().layout} share={() => 100} />
      <HoverPopup />
      <SignatureHelpPopup />
      <PresentationAssistantPopup />
    </View>
  );
}

/** The Presentation Assistant's popup: the run's title and shortcut, bottom-centred. */
function PresentationAssistantPopup() {
  const shown = () => presented();
  return (
    <If when={!!shown()}>
      <Overlay
        anchor={editorArea()}
        placement="bottom"
        align="center"
        offset={8}
        class="bg-popover rounded-md border border-border px-3 py-1.5"
        onCancel={() => presented.set(null)}
      >
        <View class="flex-row items-center gap-2">
          <Text class="text-[12px] text-fg font-semibold">{shown()?.title ?? ""}</Text>
          {shown()?.shortcut ? <Text class="text-[11px] text-fg-secondary">{shown()?.shortcut}</Text> : null}
        </View>
      </Overlay>
    </If>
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
        class="bg-popover rounded-md border border-border"
        style={{ maxWidth: 580, paddingTop: 10, paddingBottom: 10, paddingLeft: 14, paddingRight: 14 }}
        onCancel={close}
        onPressOutside={close}
      >
        <View class="gap-1">
          <Each of={shown()?.diagnostics ?? []}>
            {(message) => <Text class="text-[13px] text-fg-strong">{message()}</Text>}
          </Each>
          <If when={!!shown()?.text}>
            <Text class="text-[13px] text-fg-strong">{shown()?.text ?? ""}</Text>
          </If>
        </View>
      </Overlay>
    </If>
  );
}

function SignatureHelpPopup() {
  const shown = () => signature();
  return (
    <If when={!!shown()}>
      <Overlay
        anchor={shown()?.bounds ?? editorArea()}
        placement="bottom"
        align="start"
        offset={4}
        margin={8}
        class="bg-popover rounded-md border border-border px-3 py-2"
        style={{ maxWidth: 480 }}
        onCancel={closeSignatureHelp}
        onPressOutside={closeSignatureHelp}
      >
        {/* The active parameter is the part the caret is in; bold is how the
            reference's popup marks it, and a plain Text cannot style a span. */}
        <View class="flex-row flex-wrap">
          {signatureParts(shown()).map(([text, active]) => (
            <Text
              class={active ? "text-[12px] font-semibold text-fg" : "text-[12px] text-fg-secondary"}
              style={{ fontFamily: "var(--font-mono)" }}
            >
              {text}
            </Text>
          ))}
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
