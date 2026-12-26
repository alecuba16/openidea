/**
 * The editor's LSP bindings: diagnostics squiggles, hover, completion and the
 * definition link, on the backend commands the panels already use
 * (`lsp_hover`, `lsp_snapshot_completion`, `lsp_goto`).
 *
 * The editor's buffer runs ahead of the backend's between edits, so completion
 * asks against the editor's own text (`lsp_snapshot_completion` takes it),
 * while hover and goto answer from the backend's document: both positions can
 * be stale by unsaved lines and that is the same compromise the panels make.
 */
import { computed, signal, type Accessor } from "nsh";
import type { EditorCompletionItem, EditorCompletionKind, EditorDiagnostic, EditorRange } from "nsh/base";
import { call, invoke, onEvent } from "../platform/ipc";

type Pos = { line: number; col: number };
type Severity = "error" | "warning" | "info" | "hint";
type BackendDiagnostic = {
  range: { start: Pos; end: Pos };
  severity: Severity;
  message: string;
  source: string | null;
  code: string | null;
  unnecessary?: boolean;
  deprecated?: boolean;
};
type DiagnosticsEvent = { type: "diagnostics"; path: string; source: string; items: BackendDiagnostic[] };

/** path → source → diagnostics, replaced per (file, producer) event, as the Problems panel keeps them. */
const sources = signal<ReadonlyMap<string, ReadonlyMap<string, readonly BackendDiagnostic[]>>>(new Map());

export function applyDiagnosticsEvent(event: unknown) {
  if (!event || typeof event !== "object") return;
  const e = event as DiagnosticsEvent;
  if (typeof e.path !== "string" || typeof e.source !== "string" || !Array.isArray(e.items)) return;
  sources.update((map) => {
    const perSource = new Map(map.get(e.path) ?? []);
    if (e.items.length) perSource.set(e.source, e.items);
    else perSource.delete(e.source);
    const next = new Map(map);
    if (perSource.size) next.set(e.path, perSource);
    else next.delete(e.path);
    return next;
  });
}

/** Subscribes to backend diagnostics; call once from the component that owns the editor. */
export function watchDiagnostics(): () => void {
  return onEvent("diagnostics", applyDiagnosticsEvent);
}

/** Makes the language servers re-emit their diagnostics, for a client that mounted after they first arrived. */
export async function resendDiagnostics(): Promise<void> {
  try {
    await call(invoke<null>("lsp_resend_diagnostics"));
  } catch {
    // The command is a convenience; a server without it keeps its push path.
  }
}

/** The diagnostics of the file at `path`, deduped across sources, worst severity first, as EditorProps wants them. */
export function fileDiagnostics(path: Accessor<string>): Accessor<EditorDiagnostic[]> {
  const SEVERITY_ORDER: Record<Severity, number> = { error: 0, warning: 1, info: 2, hint: 3 };
  return computed(() => {
    const out: EditorDiagnostic[] = [];
    const perSource = sources().get(path());
    if (!perSource) return out;
    const seen = new Set<string>();
    for (const items of perSource.values()) {
      for (const d of items) {
        const key = `${d.range.start.line}:${d.range.start.col}:${d.severity}:${d.message}`;
        if (seen.has(key)) continue;
        seen.add(key);
        out.push(toEditorDiagnostic(d));
      }
    }
    return out.sort(
      (a, b) =>
        SEVERITY_ORDER[a.severity ?? "error"] - SEVERITY_ORDER[b.severity ?? "error"] ||
        a.range.start.line - b.range.start.line ||
        a.range.start.column - b.range.start.column,
    );
  });
}

/**
 * The problems whose range holds `at`, worst severity first, as Show Error
 * Description asks for: the reference's `diagnosticsAt` keeps the same set.
 */
export function problemsAt(list: readonly EditorDiagnostic[], at: { line: number; column: number }) {
  const before = (a: { line: number; column: number }, b: { line: number; column: number }) =>
    a.line < b.line || (a.line === b.line && a.column <= b.column);
  return list.filter((d) => before(d.range.start, at) && before(at, d.range.end));
}

/** The diagnostics of `path` right now, for an action that runs outside a component. */
export function diagnosticsOf(path: string): EditorDiagnostic[] {
  return fileDiagnostics(() => path)();
}

/** Maps a backend `Diagnostic` to the editor's shape: columns become UTF-16 positions, the flags become tags. */
export function toEditorDiagnostic(d: BackendDiagnostic): EditorDiagnostic {
  const tags: ("unnecessary" | "deprecated")[] = [];
  if (d.unnecessary) tags.push("unnecessary");
  if (d.deprecated) tags.push("deprecated");
  return {
    range: toEditorRange(d.range),
    severity: d.severity,
    message: d.message,
    source: d.source,
    code: d.code,
    tags: tags.length ? tags : undefined,
  };
}

export function toEditorRange(range: { start: Pos; end: Pos }): EditorRange {
  return {
    start: { line: range.start.line, column: range.start.col },
    end: { line: range.end.line, column: range.end.col },
  };
}

type Markup = { kind: string; value: string };
type BackendHover = { contents: Markup; range: { start: Pos; end: Pos } | null } | null;

/** The hover of the symbol at `pos`, as plain text (the popup renders no markup); null when the server has none. The caller owns `request` and cancels it when the pointer moves on. */
export async function hoverText(doc: number, pos: Pos, request: number): Promise<string | null> {
  const contents = await hoverContents(doc, pos, request);
  const value = contents?.value.trim();
  return value ? value : null;
}

/** The hover's markup with its kind, for callers that read a plaintext answer differently. */
export async function hoverContents(doc: number, pos: Pos, request: number): Promise<Markup | null> {
  try {
    const hover = await call(invoke<BackendHover>("lsp_hover", { request, doc, pos }));
    return hover?.contents ?? null;
  } catch {
    return null;
  }
}

type BackendCompletionItem = {
  label: string;
  labelDetail: string | null;
  labelDescription: string | null;
  detail: string | null;
  kind: EditorCompletionKind | null;
  documentation: Markup | null;
  sortText: string | null;
  filterText: string | null;
  insertText: string;
  replaceRange: { start: Pos; end: Pos } | null;
};

/**
 * Maps a backend `CompletionItem` to the editor's shape. `labelDetails` become
 * `detail` when the server sent no plain `detail` (JDT.LS puts the whole
 * signature in `detail` and the parts in `labelDetails`; the list shows either).
 */
export function toEditorCompletionItem(item: BackendCompletionItem): EditorCompletionItem {
  const detail = item.detail ?? item.labelDescription ?? item.labelDetail;
  const doc = item.documentation;
  return {
    label: item.label,
    kind: item.kind,
    detail,
    documentation: doc && doc.kind !== "markdown" ? doc.value : null,
    // Snippet syntax has no renderer here; the plain text form of `insertText` is what the editor can insert.
    insertText: item.insertText.replace(/\$\{?\w+\}?/g, ""),
    filterText: item.filterText,
    sortText: item.sortText,
    range: item.replaceRange ? toEditorRange(item.replaceRange) : null,
  };
}

/** The completions of the editor's own `text` at `pos`, so unsaved edits are what the server sees. The caller owns `request` and cancels it on the next keystroke. */
export async function completions(
  path: string,
  text: string,
  pos: Pos,
  request: number,
): Promise<EditorCompletionItem[]> {
  try {
    const items = await call(invoke<BackendCompletionItem[]>("lsp_snapshot_completion", { path, text, pos, request }));
    return items.map(toEditorCompletionItem);
  } catch {
    return [];
  }
}

/** One ghost-text suggestion, as the server returns it. */
type BackendInlineItem = { insert_text: string; range: { start: Pos; end: Pos } | null };

/**
 * The server's ghost text for the caret, or null when it offered none.
 *
 * `automatic` is the editor's own pause in typing rather than an explicit ask,
 * which the servers use to stay quiet unless the request is cheap. Only the
 * first suggestion is shown: nsh's editor takes one string, not a list.
 *
 * The answer is empty unless the server advertises `inlineCompletionProvider`
 * (`crates/ide-lsp/src/lib.rs:2697` filters on it). rust-analyzer's stable build
 * does not, so on this fixture the request is made and honestly answered with
 * nothing; the wire is what the port owes, the suggestion is the server's.
 */
export async function inlineCompletion(
  doc: number,
  pos: Pos,
  request: number,
  automatic: boolean,
): Promise<string | null> {
  try {
    const items = await call(invoke<BackendInlineItem[]>("lsp_inline_completion", { doc, pos, request, automatic }));
    const text = items[0]?.insert_text.trim();
    return text ? items[0].insert_text : null;
  } catch {
    return null;
  }
}

type Location = { path: string; range: { start: Pos; end: Pos } };

/** The definition of the symbol at `pos`, or null when the server found none. */
export async function definitionTarget(doc: number, pos: Pos): Promise<Location | null> {
  try {
    const targets = await call(invoke<Location[]>("lsp_goto", { doc, pos, kind: "definition", exact: null }));
    return targets[0] ?? null;
  } catch {
    return null;
  }
}

type BackendRange = { start: Pos; end: Pos };
type BackendTextEdit = { range: BackendRange; text: string };
type FileEdit =
  | { type: "edit"; path: string; edits: BackendTextEdit[]; version: number | null }
  | { type: "create"; path: string; overwrite: boolean }
  | { type: "rename"; from: string; to: string }
  | { type: "delete"; path: string };

export type Renamed = { preview: boolean; edit: { files: FileEdit[] } };

/** The text between `range`'s start and end (0-based lines, UTF-16 columns), as the backend counts positions. */
export function sliceRange(text: string, range: BackendRange): string {
  const lineStarts = [0];
  for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) lineStarts.push(i + 1);
  const offset = (pos: Pos): number => (lineStarts[pos.line] ?? text.length) + pos.col;
  const from = Math.min(offset(range.start), text.length);
  const to = Math.min(offset(range.end), text.length);
  return text.substring(from, Math.max(from, to));
}

/** The current name at `pos`, from the backend's document; null when the server says the position cannot be renamed. */
export async function prepareRename(doc: number, pos: Pos): Promise<string | null> {
  const range = await call(invoke<BackendRange | null>("lsp_prepare_rename", { doc, pos }));
  if (!range) return null;
  const text = await call(invoke<{ text: string }>("doc_snapshot", { doc }));
  return sliceRange(text.text, range);
}

/** The rename edit for `newName`, without applying it; throws the server's refusal (a symbol the index owns, or a file the server cannot edit). */
export async function rename(doc: number, pos: Pos, newName: string, request: number): Promise<Renamed> {
  return call(invoke<Renamed>("lsp_rename", { request, doc, pos, newName }));
}

type BackendSignature = {
  label: string;
  parameters: [number, number][];
};
type BackendSignatureHelp = {
  signatures: BackendSignature[];
  activeSignature: number;
  activeParameter: number;
};

export type SignatureHelpView = { label: string; activeStart: number; activeEnd: number };

/** The active parameter's slice of the active signature's label, in UTF-16 offsets; null when the server has no call here. */
export function toSignatureView(help: BackendSignatureHelp): SignatureHelpView | null {
  const signature = help.signatures[help.activeSignature] ?? help.signatures[0];
  if (!signature) return null;
  const span = signature.parameters[help.activeParameter];
  return {
    label: signature.label,
    activeStart: span?.[0] ?? -1,
    activeEnd: span?.[1] ?? -1,
  };
}

/** The signature help of the call at `pos`, or null when there is none; the caller owns `request` and cancels it when the caret moves on. */
export async function signatureHelp(doc: number, pos: Pos, request: number): Promise<SignatureHelpView | null> {
  try {
    const help = await call(invoke<BackendSignatureHelp | null>("lsp_signature_help", { request, doc, pos }));
    return help ? toSignatureView(help) : null;
  } catch {
    return null;
  }
}

/** The label cut around the active parameter's span: `[text, active]` parts, so the popup can render the span bold. */
export function signatureParts(help: SignatureHelpView | null): [string, boolean][] {
  if (!help) return [["", false]];
  if (help.activeStart < 0 || help.activeEnd < help.activeStart || help.activeEnd > help.label.length) {
    return [[help.label, false]];
  }
  return [
    [help.label.slice(0, help.activeStart), false],
    [help.label.slice(help.activeStart, help.activeEnd), true],
    [help.label.slice(help.activeEnd), false],
  ];
}
