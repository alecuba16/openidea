/**
 * The Build, Run, Analyze and Code menus, as the desktop app's actions
 * (`src/features/{build,run,analysis,coverage,profiler,http-client,database}`,
 * `src/editor/core/actions.ts`, `src/editor/lsp/actions.ts`).
 *
 * An entry either drives the panel that already does the work (Build, Run,
 * Debug, Inspection, Duplicates, Coverage, Profiler all export their start
 * function) or calls the backend itself. The `code.*` editor entries map to
 * the native editor's commands, renamed as the reference maps them.
 *
 * Left unregistered, because nothing real can run them here:
 * `build.cmake` / `build.gradle` / `build.gradle.kts` / `build.sbt` /
 * `build.xcode` / `build.flutter` / `build.rs` (the Build tool window runs one
 * build at a time through `build_run`; these menu entries run their own kind,
 * which `BuildKind` does not carry),
 * `run.updateApplication` (HotSwap of a running JVM app) lives in
 * `applicationUpdate.ts`, the folding-level ids `code.expandToLevel1-5` / `code.expandAllToLevel1-5`
 * live in `folding.ts`, which `doc_folding` drives),
 * `code.smartTypeCompletion` (the native editor's `showCompletions`
 * takes no kind), `code.pasteFromHistory`
 * (clipboard history; `code.pasteAsPlainText` is in `editorSurface.ts`, as are
 * `code.generate` and the other code-action menus), `code.insertLiveTemplate` /
 * `code.saveAsLiveTemplate` /
 * `code.surroundWithLiveTemplate` (template pickers),
 * `code.parameterInfo` / `code.showIntentions` / `code.quickTypeDefinition`
 * (popup overlays; `code.quickDocumentation`, `code.quickDefinition` and
 * `code.expressionTypeInfo` are in `editorSurface.ts`), `code.expandDocComments` /
 * `code.collapseDocComments` (the fold kinds that mark doc-comment regions
 * are not exposed by the native editor), `code.rearrange` (the
 * `REARRANGE_LANGUAGES` reordering, which no ported server runs),
 * `db.newDataSource` / `db.openConsole` (properties dialog and query
 * console inputs), and the `deployment.*` entries that need the Deployment
 * dialog or a mapping editor.
 */
import { openUrl } from "nsh";
import type { EditorCommand } from "nsh/base";
import { registerActions } from "../platform/actions";
import { pickOne } from "../ui/pickOne";
import { call, invoke, invokeStream, nextRequestId, IpcError } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretPosition, openDocument, openFile, setOpenDocument } from "../editor/EditorArea";
import type { SyncEntry, SyncStep } from "../panels/deployedDiff";
import { openDocuments } from "../editor/tabs";
import { diagnosticsOf, problemsAt } from "../editor/lsp";
import { SMART_TYPE_LANGUAGES, armSmartType } from "../editor/smartType";
import { expandAt, type ExpandSession } from "../editor/wordCompletion";
import { applySurrounder, surroundersFor, type Surrounder } from "../editor/surround";
import { showToolWindowById } from "../workbench/Workbench";
import { buildProject, compileFile } from "../panels/build";
import { chooseConfig, reloadConfigs, selectedConfig, startSelected as startRun, startConfig } from "../panels/run";
import { openRunConfigEditor } from "../ui/runConfigDialog";
import { chooseDebugConfig, startSelected as startDebug, startConfigDebug } from "../panels/debug";
import { openStackTraceDialog } from "../panels/stackTrace";
import { projectRoot } from "../panels/project";
import { chooseContext, debuggable, type CargoTargetLookup, type ContextRunConfig } from "../editor/contextRun";
import { startSelected as startProfile } from "../panels/profiler";
import { inspectScope } from "../panels/inspection";
import { runFocusedCell, runFocusedNeighbours } from "../ui/notebookEditor";
import { locateDuplicates } from "../panels/duplicates";
import { runWithCoverage } from "../panels/coverage";

type Range = { start: { line: number; col: number }; end: { line: number; col: number } };
type CodeAction = {
  title: string;
  kind: string | null;
  isPreferred?: boolean;
  disabledReason?: string | null;
  server?: number;
} & Record<string, unknown>;

type RunInfo = { id: number; name: string; running: boolean } & Record<string, unknown>;

/** Shows a tool window by id, as `toolWindowService().show` does. */
function showWindow(id: string): boolean {
  return showToolWindowById(id);
}

function requireWindow(id: string): boolean {
  if (showWindow(id)) return true;
  notify({ kind: "warn", text: `The ${id} tool window is not available` });
  return false;
}

/**
 * Runs one editor command on the open buffer; without one there is nothing to run it on.
 */
async function editorRun(command: EditorCommand): Promise<void> {
  const { editorRef } = await import("../editor/EditorArea");
  const editor = editorRef();
  if (!editor) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  editor.run(command);
}

/** The word-expansion session of each document, so repeated presses cycle. */
const expandSessions = new Map<number, ExpandSession>();

/**
 * Cyclic Expand Word: the caret's word prefix completed from the open file's
 * own words (and the other open editors'), cycling on repeated presses. The
 * native editor has no hippie completion, so this runs it on the text it shows.
 */
async function expandWordAtCaret(direction: "backward" | "forward"): Promise<void> {
  const { editorRef } = await import("../editor/EditorArea");
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  const selections = await editor.selections();
  const primary = selections[selections.length - 1];
  if (!primary) return;
  const text = await editor.value();
  const caret = await editor.positionToOffset(primary.head);
  const others = openDocuments()
    .filter((d) => d.id !== doc.id)
    .map((d) => d.text);
  const next = expandAt(text, caret, direction, others, expandSessions.get(doc.id) ?? null);
  if (next.hint !== null) {
    expandSessions.delete(doc.id);
    notify({ kind: "info", text: next.hint });
    return;
  }
  expandSessions.set(doc.id, next.session);
  const [from, to] = await Promise.all([editor.offsetToPosition(next.from), editor.offsetToPosition(next.to)]);
  editor.edit([{ range: { start: from, end: to }, text: next.insert }]);
  const caretAfter = await editor.offsetToPosition(next.caret);
  editor.setSelections([{ anchor: caretAfter, head: caretAfter }]);
  // The backend's buffer takes the text at save, as the editor's own typing does.
  const saved = openDocument();
  if (saved && saved.id === doc.id) setOpenDocument({ ...saved, text: next.text, dirty: true });
}

/**
 * Surround With (Alt+Cmd+T), the reference's chooser of per-language wrappers
 * around the selection: statement ones for whole lines, expression ones for a
 * part of a line, both when the selection is both (a whole single line). The
 * variables of a picked body take their defaults; this shell has no
 * live-template fields, so the caret just lands where `$END$` was.
 */
async function surroundWithSelection(): Promise<void> {
  const { editorRef, backendTextUpdated } = await import("../editor/EditorArea");
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  const text = await editor.value();
  const selections = await editor.selections();
  const primary = selections[selections.length - 1];
  if (!primary) return;
  const [from, to] = await Promise.all([
    editor.positionToOffset(primary.head),
    editor.positionToOffset(primary.anchor),
  ]);
  const start = Math.min(from, to);
  const end = Math.max(from, to);
  if (end - start === 0) {
    notify({ kind: "info", text: "The selection is empty" });
    return;
  }
  const selected = text.slice(start, end);
  const firstLine = text.lastIndexOf("\n", start - 1) + 1;
  const indent = /^[ \t]*/.exec(text.slice(firstLine, start))![0];
  const selectedLines = text.slice(start, end).split("\n");
  const endLine = text.indexOf("\n", end);
  const lineEnd = endLine === -1 ? text.length : endLine;
  const inline = selectedLines.length === 1 && !!selected.trim();
  const lines = !inline || (start === firstLine + indent.length && !text.slice(end, lineEnd).trim());
  const surrounders = surroundersFor(doc.language, { lines, inline });
  if (!surrounders.length) {
    notify({ kind: "info", text: "Nothing to surround with here" });
    return;
  }
  const chosen =
    surrounders.length === 1
      ? surrounders[0]
      : await pickOne<Surrounder>({
          title: "Surround With",
          items: surrounders.map((s) => ({ key: s.id, label: s.description, value: s })),
        });
  if (!chosen) return;
  const out = applySurrounder(chosen, selected, start, indent);
  if (!out) return;
  const [rangeStart, rangeEnd] = await Promise.all([editor.offsetToPosition(start), editor.offsetToPosition(end)]);
  editor.edit([{ range: { start: rangeStart, end: rangeEnd }, text: out.text }]);
  const caret = await editor.offsetToPosition(out.caret);
  editor.setSelections([{ anchor: caret, head: caret }]);
  // The backend's buffer must follow the edit before any save, or it is lost.
  const after = await editor.value();
  const snap = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  const version = await call(
    invoke<number>("doc_edit", {
      doc: doc.id,
      baseVersion: snap.version,
      changes: { changes: [{ from: 0, to: snap.text.length, insert: after }] },
    }),
  );
  const saved = openDocument();
  if (saved?.id === doc.id) {
    setOpenDocument({ ...saved, text: after, version, dirty: true });
    backendTextUpdated(after);
  }
}

/**
 * The whole range of the open document, in the shape `lsp_code_actions`
 * takes: one range covering every line.
 */
function docRange(): Range | null {
  const doc = openDocument();
  if (!doc) return null;
  const lines = doc.text.split("\n");
  return { start: { line: 0, col: 0 }, end: { line: lines.length - 1, col: lines[lines.length - 1]?.length ?? 0 } };
}

/** Applies the server's `kind` action to the open buffer, silently, once per server. */
async function applyKind(kind: string): Promise<boolean> {
  const doc = openDocument();
  const range = docRange();
  if (!doc || !range) return false;
  const fetch = () => call(invoke<CodeAction[]>("lsp_code_actions", { doc: doc.id, range, only: [kind] }));
  let actions: CodeAction[];
  try {
    actions = await fetch();
  } catch {
    return false;
  }
  const usable = actions.filter((a) => a.kind?.startsWith(kind) && !a.disabledReason);
  const pick = (list: CodeAction[]) => list.find((a) => a.isPreferred) ?? list[0];
  const first = pick(usable);
  if (!first) return false;
  // fixAll runs once per server that offers it; each server's answer must be
  // fresh, the previous one's edit is already in the buffer (VS Code's
  // codeActionsOnSave).
  const servers = kind.startsWith("source.fixAll")
    ? [first.server, ...new Set(usable.map((a) => a.server).filter((s) => s !== first.server))]
    : [first.server];
  let applied = false;
  for (const [i, server] of servers.entries()) {
    let action = first;
    if (i > 0) {
      try {
        // oxlint-disable-next-line no-await-in-loop -- the previous server's edit changed the buffer; this answer must be fresh
        const fresh = await fetch();
        action = pick(fresh.filter((a) => a.kind?.startsWith(kind) && !a.disabledReason && a.server === server));
      } catch {
        continue;
      }
      if (!action) continue;
    }
    try {
      // oxlint-disable-next-line no-await-in-loop -- each server's edit is applied before the next server is queried
      await call(invoke("lsp_apply_code_action", { doc: doc.id, action }));
      applied = true;
    } catch {
      continue;
    }
  }
  return applied;
}

/** Re-reads the backend buffer the servers just edited, so the editor shows their edit. */
async function refreshDocument(): Promise<void> {
  const doc = openDocument();
  if (!doc) return;
  const fresh = await call(invoke<{ text: string; version: number }>("doc_snapshot", { doc: doc.id }));
  const { backendTextUpdated } = await import("../editor/EditorArea");
  setOpenDocument({ ...doc, text: fresh.text, version: fresh.version, dirty: true });
  backendTextUpdated(fresh.text);
}

/** Reformat, as the reference's `format` does: format the live text, then apply its edits. */
async function reformat(): Promise<void> {
  const { editorRef, backendTextUpdated } = await import("../editor/EditorArea");
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  const text = await editor.value();
  const settings = await call(invoke<{ editor: { tabSize: number; insertSpaces: boolean } }>("settings_get"));
  const options = {
    tabSize: settings.editor.tabSize,
    insertSpaces: settings.editor.insertSpaces,
    onSave: false,
  };
  const edits = await call(
    invoke<{ range: Range; new_text: string }[]>("lsp_format_text", { path: doc.path, text, options }),
  );
  if (!edits.length) return;
  // The backend's range is already the editor's line/column shape, which is
  // what `edit` takes; only the field name differs.
  const editorEdits = edits.map((e) => ({
    range: {
      start: { line: e.range.start.line, column: e.range.start.col },
      end: { line: e.range.end.line, column: e.range.end.col },
    },
    text: e.new_text,
  }));
  const before = text;
  editor.edit(editorEdits);
  const after = await editor.value();
  // The backend buffer must follow the edit before any save, or it is lost.
  if (after !== before) {
    await call(
      invoke<number>("doc_edit", {
        doc: doc.id,
        baseVersion: doc.version,
        changes: { changes: [{ from: 0, to: before.length, insert: after }] },
      }),
    );
    const saved = openDocument();
    if (saved) setOpenDocument({ ...saved, text: after, dirty: true });
    backendTextUpdated(after);
  }
}

/** Languages Rearrange Code arranges, the reference's `REARRANGE_LANGUAGES` list. */
const REARRANGE_LANGUAGES: readonly string[] = [
  "python",
  "typescript",
  "typescriptreact",
  "javascript",
  "javascriptreact",
];

/**
 * Rearrange Code, as the reference's `rearrange` does: class members in
 * arrangement order, as one undo step. The server answers the backend buffer,
 * so the editor's unsaved text reaches it first, and its edits come back the
 * same way the formatter's do.
 */
async function rearrange(): Promise<void> {
  const { editorRef, backendTextUpdated } = await import("../editor/EditorArea");
  const editor = editorRef();
  const doc = openDocument();
  if (!editor || !doc) return void notify({ kind: "info", text: "No file is open" });
  if (doc.readOnly) return void notify({ kind: "info", text: "The file is read-only" });
  if (!REARRANGE_LANGUAGES.includes(doc.language))
    return void notify({ kind: "info", text: `Rearrange Code does not support ${doc.language} files` });
  // The server answers the backend's buffer, so the editor's unsaved text
  // must reach it first, or the apply below discards the typing.
  const text = await editor.value();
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
  const edits = await call(invoke<{ range: Range; new_text: string }[]>("doc_rearrange", { doc: doc.id }));
  if (!edits.length)
    return void notify({
      kind: "info",
      text: "Nothing to rearrange: members are in order, or moving them could change the class",
    });
  // The backend's range is already the editor's line/column shape, which is
  // what `edit` takes; only the field name differs.
  editor.edit(
    edits.map((e) => ({
      range: {
        start: { line: e.range.start.line, column: e.range.start.col },
        end: { line: e.range.end.line, column: e.range.end.col },
      },
      text: e.new_text,
    })),
  );
  const after = await editor.value();
  if (after !== text) {
    await call(
      invoke<number>("doc_edit", {
        doc: doc.id,
        baseVersion: snap.version,
        changes: { changes: [{ from: 0, to: text.length, insert: after }] },
      }),
    );
    const saved = openDocument();
    if (saved) setOpenDocument({ ...saved, text: after, dirty: true });
    backendTextUpdated(after);
  }
}

/** Stops every running run, as IDEA's Stop with a list does. */
async function stopRuns(): Promise<void> {
  const live = (await call(invoke<RunInfo[]>("run_list"))).filter((r) => r.running);
  if (!live.length) {
    notify({ kind: "info", text: "No running processes" });
    return;
  }
  // One at a time: the reference's stop is ordered too, and a stop can fail.
  // oxlint-disable-next-line no-await-in-loop -- stops are ordered; a later stop must not race an earlier one's teardown
  for (const info of live) await call(invoke("run_stop", { id: info.id }));
}

/** Where the open document is deployed, per the project's deployment settings. */
type DeployedPath = { server: string; remotePath: string; webUrl: string | null };

type DeploymentServer = { id: string; name: string };
type DeploymentSettings = { servers: DeploymentServer[]; defaultServer?: string | null };
type TransferReport = { files: number; skipped: number; errors: unknown[] };
type Coverage = { server: string; paths: string[]; skipped: unknown[] };

/** The server's label, the reference's `serverLabel`: its name, else its id. */
function serverLabel(server: { id: string; name: string }): string {
  return server.name.trim() || server.id;
}

/** The configured server the settings name as default, as the reference's `resolveServer`. */
export function resolveDefaultServer(
  servers: DeploymentServer[],
  defaultServer: string | null,
): DeploymentServer | null {
  if (!defaultServer) return null;
  return servers.find((s) => s.id === defaultServer) ?? null;
}

/**
 * The changes to transfer and their coverage on `server`, as `pickTransferTarget`
 * gathers them; shared by the picker path and the default-server path.
 */
async function transferPaths(server: DeploymentServer): Promise<string[] | null> {
  const changes = await call(invoke<{ path: string }[]>("vcs_status", {}));
  if (!changes.length) {
    notify({ kind: "info", text: "No changed files to transfer" });
    return null;
  }
  const coverage = await call(invoke<Coverage[]>("deploy_coverage", { paths: changes.map((c) => c.path) }));
  const paths = coverage.find((c) => c.server === server.id)?.paths ?? [];
  if (!paths.length) {
    notify({ kind: "info", text: `None of the changed files is mapped on ${server.name}` });
    return null;
  }
  return paths;
}

/**
 * The server to transfer to and the files it covers.
 *
 * The reference gates a transfer on `deploy_coverage` before it calls one: a file
 * outside every mapping is reported as skipped instead of being sent, so this asks
 * for both in that order and refuses rather than sending a file nowhere.
 */
async function pickTransferTarget(title: string): Promise<{ server: DeploymentServer | null; paths: string[] }> {
  const settings = await call(invoke<{ deployment: DeploymentSettings }>("settings_get"));
  const servers = settings.deployment.servers;
  if (!servers.length) {
    notify({ kind: "info", text: "No deployment server is configured" });
    return { server: null, paths: [] };
  }
  const server =
    servers.length === 1
      ? servers[0]
      : await pickOne<DeploymentServer>({
          title,
          items: servers.map((s) => ({ key: s.id, label: s.name, value: s })),
        });
  if (!server) return { server: null, paths: [] };
  const paths = await transferPaths(server);
  return { server, paths: paths ?? [] };
}

function reportTransfer(report: TransferReport, done: string) {
  const failed = report.errors.length;
  notify(
    failed
      ? { kind: "warn", text: `${done}: ${report.files} file(s), ${failed} failed` }
      : { kind: "info", text: `${done}: ${report.files} file(s)` },
  );
}

async function transfer(direction: "upload" | "download") {
  const { server, paths } = await pickTransferTarget(
    direction === "upload" ? "Upload to which server" : "Download from which server",
  );
  if (!server) return;
  await runTransfer(direction, server, paths);
}

async function runTransfer(direction: "upload" | "download", server: DeploymentServer, paths: string[]) {
  const report = await call(
    invokeStream<TransferReport>(
      direction === "upload" ? "deploy_upload" : "deploy_download",
      { paths, server: server.id, request: nextRequestId() },
      "onOutput",
      () => {},
    ),
  );
  reportTransfer(report, `${direction === "upload" ? "Uploaded" : "Downloaded"} ${server.name}`);
}

/**
 * Upload / Download to Default Server: the server `settings.deployment.defaultServer`
 * names, without asking; a default that is unset or matches no configured server
 * falls back to the picker, as the reference's `resolveServer` + `pickServer`.
 */
async function transferToDefault(direction: "upload" | "download") {
  const settings = await call(invoke<{ deployment: DeploymentSettings }>("settings_get"));
  const servers = settings.deployment.servers;
  if (!servers.length) {
    notify({ kind: "info", text: "No deployment server is configured" });
    return;
  }
  const title = direction === "upload" ? "Upload to which server" : "Download from which server";
  const server = resolveDefaultServer(servers, settings.deployment.defaultServer ?? null);
  if (!server) {
    // No usable default: the reference asks, so the picker's own path runs.
    const picked = await pickTransferTarget(title);
    if (!picked.server) return;
    return runTransfer(direction, picked.server, picked.paths);
  }
  const paths = await transferPaths(server);
  if (!paths) return;
  await runTransfer(direction, server, paths);
}

/**
 * Compare with Deployed Version: the reference's `compareFile`, on one file the
 * selection gives (the open document when the action carries no target). The
 * server is the default for the plain id, the picker's answer for the `…` id,
 * and the comparison itself is `deployedCompare.ts`'s honest wire, its text
 * answer opened as the Compare window's deployed tab, its refusals kept as the
 * reference's own notices.
 */
async function compareDeployedFile(arg: unknown, chooseServer: boolean) {
  const root = projectRoot();
  const path = (typeof arg === "string" && arg ? arg : null) ?? openDocument()?.path ?? null;
  if (!root || !path || path === root) {
    notify({ kind: "info", text: "Select a file to compare its contents" });
    return;
  }
  try {
    await call(invoke("fs_probe", { path }));
  } catch (e) {
    notify({ kind: "error", text: `Cannot compare: ${errorText(e)}` });
    return;
  }
  const settings = await call(
    invoke<{ deployment: { servers: DeploymentServer[]; defaultServer?: string | null } }>("settings_get"),
  );
  const servers = settings.deployment.servers;
  if (!servers.length) {
    notify({ kind: "warn", text: "No deployment server configured" });
    return;
  }
  const pick = () =>
    pickOne<DeploymentServer>({
      title: "Compare with Deployed Version on…",
      items: servers.map((s) => ({ key: s.id, label: serverLabel(s), value: s })),
    });
  // The Default id resolves the default server and asks only without one, as
  // the reference's `resolveServer` + `pickServer`; the `…` id always asks.
  const server = chooseServer
    ? await pick()
    : (resolveDefaultServer(servers, settings.deployment.defaultServer ?? null) ?? (await pick()));
  if (!server) return;
  await openDeployedPreview(server, root, path);
}

/** The reference's `compareWithServer` + `openPreview`, with its notices. */
async function openDeployedPreview(server: DeploymentServer, root: string, path: string) {
  const { compareWithServer, deploymentConnection, deploymentSettings } = await import("../panels/deployedCompare");
  const settings = await deploymentSettings();
  const record = settings.servers.find((s) => s.id === server.id);
  if (!record || !deploymentConnection(record)) {
    notify({ kind: "warn", text: `No selected paths can be deployed to ${serverLabel(server)}` });
    return;
  }
  let preview;
  try {
    preview = await compareWithServer(record, root, path);
  } catch (e) {
    // A cancelled request is the user's own stop, not a failure to report.
    if (e instanceof IpcError && e.kind === "cancelled") return;
    notify({ kind: "error", text: `Cannot open comparison for ${serverLabel(server)}: ${errorText(e)}` });
    return;
  }
  if (preview.kind === "noCoverage" || preview.kind === "noConnection") {
    notify({ kind: "warn", text: `No selected paths can be deployed to ${serverLabel(server)}` });
    return;
  }
  if (preview.kind === "binary") {
    notify({ kind: "info", text: "Binary files cannot be shown as text" });
    return;
  }
  if (preview.kind === "tooLarge") {
    notify({ kind: "info", text: "This file is too large to compare." });
    return;
  }
  const { showDeployedComparison } = await import("../panels/compare");
  showDeployedComparison({
    local: preview.local,
    remote: preview.remote,
    localLabel: preview.localLabel,
    remoteLabel: preview.remoteLabel,
    title: preview.title,
  });
}

/** The reference's `errorText`, the message a notice appends after its title. */
function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * Sync with Deployed to: the reference's `openComparison` flow over the real
 * wire, `deploy_coverage` then `deploy_compare` then `deploy_sync`. The
 * reference's window lets the user edit each row's choice; this shell has no
 * such dialog, so the choices are the reference's own defaults and the picker
 * confirms the counts before anything is sent, which is the honest subset.
 */
async function syncWithServer(arg: unknown) {
  const root = projectRoot();
  const target = typeof arg === "string" && arg ? arg : root;
  if (!target) return;
  const settings = await call(
    invoke<{ deployment: { servers: DeploymentServer[]; defaultServer?: string | null } }>("settings_get"),
  );
  const servers = settings.deployment.servers;
  if (!servers.length) {
    notify({ kind: "warn", text: "No deployment server configured" });
    return;
  }
  const paths = [target];
  const coverage = await call(invoke<Coverage[]>("deploy_coverage", { paths }));
  const covering = servers.filter((s) => coverage.some((c) => c.server === s.id && c.paths.length));
  if (!covering.length) {
    notify({ kind: "warn", text: "No deployment server covers the selected paths" });
    return;
  }
  // The reference keeps the chooser visible even when only one server covers
  // the selection, so the picker always asks.
  const server = await pickOne<DeploymentServer>({
    title: "Sync with Deployed to",
    items: covering.map((s) => ({ key: s.id, label: serverLabel(s), value: s })),
  });
  if (!server) return;
  const covered = coverage.find((c) => c.server === server.id)?.paths ?? [];
  if (!covered.length) {
    notify({ kind: "warn", text: `No selected paths can be deployed to ${serverLabel(server)}` });
    return;
  }
  const { initialSyncChoices, syncSteps } = await import("../panels/deployedDiff");
  const request = nextRequestId();
  const entries: SyncEntry[] = [];
  for (const path of covered) {
    // The reference compares each covered path in order and appends the
    // entries, one `deploy_compare` per path.
    // oxlint-disable-next-line no-await-in-loop -- entries are appended in path order, as the reference's scan does
    entries.push(...(await call(invoke<SyncEntry[]>("deploy_compare", { path, server: server.id, request }))));
  }
  const deduped = [...new Map(entries.map((e) => [e.path, e])).values()];
  const choices = initialSyncChoices(deduped);
  const steps: SyncStep[] = syncSteps(choices);
  const uploading = steps.filter((s) => s.action === "upload").length;
  const downloading = steps.filter((s) => s.action === "download").length;
  const deleting = steps.filter((s) => s.action === "deleteRemote" || s.action === "deleteLocal").length;
  const confirmed = await pickOne<boolean>({
    title: `Synchronize ${deduped.length} file(s) with ${serverLabel(server)}`,
    items: [
      { key: "no", label: `Cancel (${uploading} up, ${downloading} down, ${deleting} delete)`, value: false },
      { key: "yes", label: "Synchronize", value: true },
    ],
  });
  if (!confirmed) return;
  const report = await call(
    invoke<TransferReport>("deploy_sync", { steps, server: server.id, request: nextRequestId() }),
  );
  reportTransfer(report, `Synchronized ${serverLabel(server)}`);
}

/**
 * Runs or debugs the open file's context configuration, as the reference's
 * `runContextAction` does. Only Cargo targets are derivable here, so any other
 * file has no configuration to offer.
 */
async function runContext(debug: boolean): Promise<void> {
  if (!requireWindow(debug ? "debug" : "run")) return;
  const doc = openDocument();
  if (!doc) {
    notify({ kind: "info", text: "No file is open" });
    return;
  }
  const root = projectRoot();
  if (!root || !/\.rs$/.test(doc.path)) {
    notify({ kind: "info", text: "No run configuration for this file" });
    return;
  }
  const lookup = await call(
    invoke<CargoTargetLookup | null>("run_cargo_targets", { file: doc.path, request: nextRequestId() }),
  );
  const offered = chooseContext(doc.path, root, lookup);
  // A bench has no debug adapter, so the reference's Debug menu hides it.
  const choice = debug ? debuggable(offered) : offered;
  if (choice.outcome === "none") {
    const text =
      debug && offered.outcome !== "none"
        ? "This target has no debugger"
        : lookup && !lookup.complete
          ? "Cargo targets could not be read"
          : "No run configuration for this file";
    notify({ kind: "info", text });
    return;
  }
  // A produced configuration is temporary here, not stored as one of `run_configs`; it is used directly.
  const config =
    choice.outcome === "single"
      ? choice.config
      : await pickOne<ContextRunConfig>({
          title: debug ? "Choose Configuration to Debug" : "Choose Configuration to Run",
          items: choice.items,
        });
  if (!config) return;
  if (debug) await startConfigDebug(config);
  // A run opens its own tab, so a start can only fail outright.
  else await startConfig(config);
}

/**
 * Registers the menu actions this module owns. The returned disposer removes
 * them, as `registerActions` builds it.
 */
export function registerTaskActions(): () => void {
  return registerActions([
    {
      id: "build.buildProject",
      title: "Build Project",
      run: () => {
        requireWindow("build");
        buildProject("build", null);
      },
    },
    {
      id: "build.buildModule",
      title: "Build Module",
      run: () => {
        // `build_run` takes the file of the module to build, which the desktop
        // resolves from the active file; the open document is this shell's file.
        const target = openDocument()?.path ?? null;
        if (!target) {
          notify({ kind: "info", text: "Open a file of the module to build" });
          return;
        }
        requireWindow("build");
        buildProject("build", target);
      },
    },
    {
      id: "build.rebuildProject",
      title: "Rebuild Project",
      run: () => {
        requireWindow("build");
        buildProject("rebuild", null);
      },
    },
    {
      id: "build.buildArtifacts",
      title: "Build Artifacts",
      run: () => {
        requireWindow("build");
        buildProject("artifacts", null);
      },
    },
    {
      id: "build.compileFile",
      title: "Recompile",
      run: () => {
        // The reference restricts this to Java files: javac on one file,
        // without building its module.
        const file = openDocument()?.path ?? null;
        if (!file) {
          notify({ kind: "info", text: "No file is open" });
          return;
        }
        if (!/\.java$/i.test(file)) {
          notify({ kind: "info", text: "Recompile works on Java files" });
          return;
        }
        requireWindow("build");
        compileFile(file);
      },
    },
    {
      id: "run.run",
      title: "Run",
      run: async () => {
        requireWindow("run");
        await startRun();
      },
    },
    {
      id: "run.debug",
      title: "Debug",
      run: async () => {
        requireWindow("debug");
        await startDebug();
      },
    },
    {
      id: "run.coverage",
      title: "Run with Coverage",
      run: async () => {
        requireWindow("coverage");
        await runWithCoverage();
      },
    },
    {
      id: "run.profile",
      title: "Profile",
      run: async () => {
        requireWindow("profiler");
        await startProfile();
      },
    },
    {
      id: "run.stop",
      title: "Stop",
      run: () => stopRuns(),
    },
    {
      id: "run.runContext",
      title: "Run Context Configuration",
      run: () => runContext(false),
    },
    {
      id: "run.debugContext",
      title: "Debug Context Configuration",
      run: () => runContext(true),
    },
    {
      id: "run.editConfigs",
      title: "Edit Configurations…",
      // Opens the configurations editor on the chosen configuration, or on the
      // run panel's selection when there is no argument.
      run: async (ctx) => {
        requireWindow("run");
        const id = typeof ctx.arg === "string" ? ctx.arg : selectedConfig()?.id;
        await openRunConfigEditor(id);
      },
    },
    {
      id: "run.reloadConfigs",
      title: "Reload Run Configurations",
      // The reference re-reads `run_configs`, so a configuration a build file
      // gained shows without a restart.
      run: async () => {
        requireWindow("run");
        await reloadConfigs();
      },
    },
    {
      id: "run.chooseConfig",
      title: "Choose Run Configuration",
      // Ctrl+Alt+R. The reference opens a picker over `run_configs`; this reuses
      // the run panel's own list and makes the pick its selection.
      run: async () => {
        requireWindow("run");
        if (!(await chooseConfig())) notify({ kind: "info", text: "No run configurations found" });
      },
    },
    {
      id: "run.chooseDebugConfig",
      title: "Choose Debug Configuration",
      run: async () => {
        requireWindow("debug");
        if (!(await chooseDebugConfig())) notify({ kind: "info", text: "No debug configurations found" });
      },
    },
    {
      id: "notebook.runCell",
      title: "Run Cell",
      // The reference's ids from features/notebook/runCell.ts, all on the focused
      // notebook tab's session.
      run: () => runFocusedCell(),
    },
    {
      id: "notebook.runCellSelectBelow",
      title: "Run Cell and Select Below",
      run: () => runFocusedCell("select"),
    },
    {
      id: "notebook.runCellInsertBelow",
      title: "Run Cell and Insert Below",
      run: () => runFocusedCell("insert"),
    },
    {
      id: "notebook.runAboveCells",
      title: "Run Above Cells",
      run: () => runFocusedNeighbours(true),
    },
    {
      id: "notebook.runCellAndBelow",
      title: "Run Cell and Below",
      run: () => runFocusedNeighbours(false),
    },
    {
      id: "analyze.inspectCode",
      title: "Inspect Code",
      run: () => {
        requireWindow("inspection");
        inspectScope({ kind: "project" });
      },
    },
    {
      id: "analyze.inspectFile",
      title: "Inspect Current File",
      run: () => {
        const path = openDocument()?.path;
        if (!path) {
          notify({ kind: "info", text: "No file is open" });
          return;
        }
        requireWindow("inspection");
        inspectScope({ kind: "files", paths: [path] });
      },
    },
    {
      id: "analyze.locateDuplicates",
      title: "Locate Duplicates",
      run: () => {
        requireWindow("duplicates");
        locateDuplicates();
      },
    },
    {
      id: "analyze.stackTrace",
      title: "Analyze Stack Trace or Thread Dump…",
      run: () => {
        requireWindow("run");
        void openStackTraceDialog();
      },
    },
    {
      id: "code.cleanup",
      title: "Code Cleanup",
      run: async () => {
        if (!openDocument()) {
          notify({ kind: "info", text: "No file is open" });
          return;
        }
        // The desktop's per-file pass: the servers' fix-all, then a reformat.
        const applied = await applyKind("source.fixAll");
        if (applied) await refreshDocument();
        await reformat();
        if (!applied) notify({ kind: "info", text: "Nothing to clean up" });
      },
    },
    {
      id: "code.reformat",
      title: "Reformat Code",
      run: () => reformat(),
    },
    {
      // Rearrange Code, as the reference's `rearrange` does: the server's
      // member reordering on the backend buffer, applied as one undo step.
      id: "code.rearrange",
      title: "Rearrange Code",
      run: () => rearrange(),
    },
    {
      id: "code.optimizeImports",
      title: "Optimize Imports",
      run: async () => {
        if (!openDocument()) {
          notify({ kind: "info", text: "No file is open" });
          return;
        }
        // The reference runs `source.organizeImports` (removing unused imports
        // where the server offers it); the fix-all kind is the backup, since
        // some servers publish the cleanup only in that group.
        const organized = await applyKind("source.organizeImports");
        const applied = organized || (await applyKind("source.fixAll"));
        if (applied) await refreshDocument();
        else notify({ kind: "info", text: "No import cleanup offered for this file" });
      },
    },
    {
      id: "code.commentLine",
      title: "Comment with Line Comment",
      run: () => editorRun("toggleComment"),
    },
    {
      id: "code.commentBlock",
      title: "Comment with Block Comment",
      run: () => editorRun("toggleBlockComment"),
    },
    {
      id: "code.moveLineUp",
      title: "Move Line Up",
      run: () => editorRun("moveLinesUp"),
    },
    {
      id: "code.moveLineDown",
      title: "Move Line Down",
      run: () => editorRun("moveLinesDown"),
    },
    {
      id: "code.duplicateLine",
      title: "Duplicate Line or Selection",
      run: () => editorRun("duplicateLinesUp"),
    },
    {
      id: "code.deleteLine",
      title: "Delete Line",
      run: () => editorRun("deleteLine"),
    },
    {
      id: "code.sortLines",
      title: "Sort Lines",
      run: () => editorRun("sortLinesAscending"),
    },
    {
      id: "code.reverseLines",
      title: "Reverse Lines",
      run: () => {
        // The native editor sorts but does not reverse; reverse the selected
        // lines in place, which is what the reference's `reverseLines` does.
        void (async () => {
          const { editorRef, backendTextUpdated } = await import("../editor/EditorArea");
          const editor = editorRef();
          const doc = openDocument();
          if (!editor || !doc) {
            notify({ kind: "info", text: "No file is open" });
            return;
          }
          const selections = await editor.selections();
          const selection = selections[selections.length - 1] ?? null;
          if (!selection) return;
          const text = await editor.value();
          const from = await editor.positionToOffset(selection.head);
          const to = await editor.positionToOffset(selection.anchor);
          const start = Math.min(from, to);
          const end = Math.max(from, to);
          const beforeStart = text.lastIndexOf("\n", start - 1) + 1;
          let afterEnd = text.indexOf("\n", end);
          if (afterEnd === -1) afterEnd = text.length;
          const block = text.slice(beforeStart, afterEnd);
          const reversed = block.split("\n").reverse().join("\n");
          if (reversed === block) return;
          const startLine = text.slice(0, beforeStart).split("\n").length - 1;
          const startCol = beforeStart - (text.lastIndexOf("\n", beforeStart - 1) + 1);
          const endLine = text.slice(0, afterEnd).split("\n").length - 1;
          // afterEnd sits on a newline or EOF; lastIndexOf would hit that newline itself.
          const endCol = afterEnd - (text.lastIndexOf("\n", afterEnd - 1) + 1);
          editor.edit([
            {
              range: {
                start: { line: startLine, column: startCol },
                end: { line: endLine, column: endCol },
              },
              text: reversed,
            },
          ]);
          const after = await editor.value();
          await call(
            invoke<number>("doc_edit", {
              doc: doc.id,
              baseVersion: doc.version,
              changes: { changes: [{ from: 0, to: text.length, insert: after }] },
            }),
          );
          const saved = openDocument();
          if (saved) setOpenDocument({ ...saved, text: after, dirty: true });
          backendTextUpdated(after);
        })();
      },
    },
    {
      id: "code.surroundWith",
      title: "Surround With…",
      run: () => surroundWithSelection(),
    },
    {
      id: "code.cyclicExpandWord",
      title: "Cyclic Expand Word",
      run: () => void expandWordAtCaret("backward"),
    },
    {
      id: "code.cyclicExpandWordBackward",
      title: "Cyclic Expand Word Backward",
      run: () => void expandWordAtCaret("forward"),
    },
    {
      id: "code.autoIndentLines",
      title: "Auto-Indent Lines",
      run: () => {
        // The reference re-indents the selected lines; `indent` is the native
        // editor's re-indent of the selection.
        void editorRun("indent");
      },
    },
    {
      id: "code.foldAll",
      title: "Collapse All",
      run: () => editorRun("foldAll"),
    },
    {
      id: "code.unfoldAll",
      title: "Expand All",
      run: () => editorRun("unfoldAll"),
    },
    {
      id: "code.foldToggle",
      title: "Toggle Fold",
      run: () => {
        // No native toggle: fold the caret's line, or unfold it if it is
        // already a fold head, as the reference's `toggleFold` does.
        void (async () => {
          const { editorRef } = await import("../editor/EditorArea");
          const editor = editorRef();
          if (!editor) {
            notify({ kind: "info", text: "No file is open" });
            return;
          }
          const line = (await caretPosition()).line;
          const folds = await editor.folds();
          const mine = folds.find((f) => f.startLine === line);
          if (mine) editor.unfold(line);
          else editor.fold(line);
        })();
      },
    },
    {
      id: "code.foldSelection",
      title: "Fold Selection / Remove Region",
      run: () => editorRun("foldSelection"),
    },
    {
      id: "code.collapseBlock",
      title: "Fold Code Block",
      run: () => {
        // The innermost fold around the caret, as `collapseBlock` finds it.
        void (async () => {
          const { editorRef } = await import("../editor/EditorArea");
          const editor = editorRef();
          if (!editor) {
            notify({ kind: "info", text: "No file is open" });
            return;
          }
          const line = (await caretPosition()).line;
          const folds = await editor.folds();
          // folds() lists only folded ranges; foldRecursive finds one around
          // the caret itself, so unfolded code still folds once.
          const inner = folds
            .filter((f) => f.startLine < line && line < f.endLine)
            .sort((a, b) => a.endLine - a.startLine - (b.endLine - b.startLine))[0];
          if (inner) editor.fold(inner.startLine);
          else editor.foldRecursive(line);
        })();
      },
    },
    {
      id: "code.completion",
      title: "Basic Completion",
      run: () => {
        // `showCompletions` asks the editor's own completion surface at the
        // caret (trigger `invoked`), which is the path typing already uses.
        void (async () => {
          const { editorRef } = await import("../editor/EditorArea");
          const editor = editorRef();
          if (!editor) {
            notify({ kind: "info", text: "No file is open" });
            return;
          }
          editor.showCompletions();
        })();
      },
    },
    {
      // The reference's Smart Type (Ctrl+Shift+Space): one press arms the
      // lookup, and the completion request it triggers is answered from the
      // expected type at the caret, as `smartCompletion.ts` filters it.
      id: "code.smartTypeCompletion",
      title: "Smart Type",
      run: () => {
        void (async () => {
          const { editorRef } = await import("../editor/EditorArea");
          const editor = editorRef();
          if (!editor) {
            notify({ kind: "info", text: "No file is open" });
            return;
          }
          const doc = openDocument();
          if (!doc || !SMART_TYPE_LANGUAGES.has(doc.language)) {
            notify({ kind: "info", text: "Smart Type Completion needs a Python file" });
            return;
          }
          armSmartType();
          editor.showCompletions();
        })();
      },
    },
    {
      id: "code.extendSelection",
      title: "Extend Selection",
      run: () => editorRun("expandSelection"),
    },
    {
      id: "code.shrinkSelection",
      title: "Shrink Selection",
      run: () => editorRun("shrinkSelection"),
    },
    {
      id: "code.moveStatementUp",
      title: "Move Statement Up",
      // The reference moves the whole statement by its syntax tree and falls
      // back to a line move when the language has no structural query; this
      // port has the line move only.
      run: () => editorRun("moveLinesUp"),
    },
    {
      id: "code.moveStatementDown",
      title: "Move Statement Down",
      run: () => editorRun("moveLinesDown"),
    },
    {
      id: "code.showErrorDescription",
      title: "Error Description",
      // Cmd+F1. The reference shows the problems at the caret; this asks the
      // diagnostics the editor already holds, so it needs no request of its own.
      run: async () => {
        const doc = openDocument();
        if (!doc) return notify({ kind: "info", text: "No file is open" });
        const pos = await caretPosition();
        const at = problemsAt(diagnosticsOf(doc.path), { line: pos.line, column: pos.col });
        if (!at.length) return notify({ kind: "info", text: "No problems at the caret" });
        const worst = at[0].severity ?? "error";
        notify({
          kind: worst === "error" ? "error" : worst === "warning" ? "warn" : "info",
          text: [...new Set(at.map((d) => d.message))].join("\n"),
        });
      },
    },
    {
      id: "http.showToolWindow",
      title: "HTTP Client",
      run: () => showWindow("endpoints"),
    },
    {
      id: "http.newRequest",
      title: "New HTTP Request",
      run: async () => {
        // The reference's flow: a scratch `requests[_n].http` file with an
        // example request, opened in the editor.
        const dir = await call(invoke<string>("fs_scratches_dir"));
        // fs_create_dir fails if it exists; the reference tolerates that kind only.
        try {
          await call(invoke<null>("fs_create_dir", { path: dir }));
        } catch (e) {
          if (!(e instanceof IpcError && e.kind === "alreadyExists")) throw e;
        }
        const names = new Set(
          (await call(invoke<{ name: string }[]>("fs_read_dir", { path: dir }))).map((e) => e.name.toLowerCase()),
        );
        let name = "requests.http";
        for (let i = 1; names.has(name); i++) name = `requests_${i}.http`;
        const path = `${dir}/${name}`;
        await call(invoke<null>("fs_create_file", { path }));
        await openFile(path);
        const { editorRef, backendTextUpdated } = await import("../editor/EditorArea");
        const editor = editorRef();
        const doc = openDocument();
        if (!editor || !doc) return;
        editor.insert(NEW_REQUEST_TEMPLATE);
        const text = await editor.value();
        const version = await call(
          invoke<number>("doc_edit", {
            doc: doc.id,
            baseVersion: doc.version,
            changes: { changes: [{ from: 0, to: 0, insert: text }] },
          }),
        );
        setOpenDocument({ ...doc, text, version, dirty: true });
        backendTextUpdated(text);
      },
    },
    {
      id: "db.newDataSource",
      title: "New Data Source…",
      run: () => {
        showWindow("database");
        void import("../ui/dataSourceDialog").then((m) => m.openNewDataSourceDialog());
      },
    },
    {
      id: "db.showToolWindow",
      title: "Database",
      run: () => showWindow("database"),
    },
    {
      id: "db.openConsole",
      title: "Query Console",
      // Cmd+Shift+L. One SQL field here, not a console tab per data source, so the
      // action reveals the Database window and puts the caret in that field.
      run: async () => {
        showWindow("database");
        const { openQueryConsole } = await import("../panels/database");
        if (!(await openQueryConsole())) notify({ kind: "info", text: "No data source selected" });
      },
    },
    {
      id: "deployment.uploadTo",
      title: "Upload to",
      run: () => transfer("upload"),
    },
    {
      id: "deployment.uploadToDefault",
      title: "Upload to Default Server",
      run: () => transferToDefault("upload"),
    },
    {
      id: "deployment.downloadFrom",
      title: "Download from",
      run: () => transfer("download"),
    },
    {
      id: "deployment.downloadFromDefault",
      title: "Download from Default Server",
      run: () => transferToDefault("download"),
    },
    {
      id: "deployment.deleteFromServer",
      title: "Delete from Server",
      run: async () => {
        const { server, paths } = await pickTransferTarget("Delete from which server");
        if (!server) return;
        const report = await call(invoke<TransferReport>("deploy_delete_remote", { paths, server: server.id }));
        reportTransfer(report, `Deleted from ${server.name}`);
      },
    },
    {
      id: "deployment.compareWithDefault",
      title: "Compare with Deployed Version",
      run: ({ arg }) => compareDeployedFile(arg, false),
    },
    {
      id: "deployment.compareWith",
      title: "Compare with Deployed Version on…",
      run: ({ arg }) => compareDeployedFile(arg, true),
    },
    {
      id: "deployment.syncWith",
      title: "Sync with Deployed to…",
      run: ({ arg }) => syncWithServer(arg),
    },
    {
      id: "deployment.browseRemoteHost",
      title: "Browse Remote Host",
      run: () => showWindow("remoteHost"),
    },
    {
      id: "deployment.openInBrowser",
      title: "Open in Browser",
      run: async () => {
        const doc = openDocument();
        const info = doc
          ? await call(invoke<DeployedPath | null>("deploy_info", { path: doc.path, server: null }))
          : null;
        if (!info?.webUrl) {
          notify({ kind: "info", text: "No deployed page for this file" });
          return;
        }
        await openUrl(info.webUrl);
      },
    },
    {
      id: "deployment.toggleAutoUpload",
      title: "Toggle Automatic Upload",
      run: async () => {
        const settings = await call(invoke<{ deployment: { autoUpload: string } }>("settings_get"));
        const next = settings.deployment.autoUpload === "always" ? "never" : "always";
        await call(
          invoke<null>("settings_set", {
            scope: "project",
            key: "deployment.autoUpload",
            value: JSON.stringify(next),
          }),
        );
        notify({ kind: "info", text: next === "always" ? "Automatic upload on" : "Automatic upload off" });
      },
    },
  ]);
}

const NEW_REQUEST_TEMPLATE = `### Example request
# Variables come from http-client.env.json / http-client.private.env.json
# next to this file or in the project root: {{host}}
GET https://example.com/
Accept: application/json

###
`;
