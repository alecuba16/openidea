/**
 * The Run and Debug menus' remaining session actions, the ones whose DAP
 * requests the server exposes as commands of its own: `debug_run_to` (Run to
 * Cursor, plain and forced), `debug_force_step_over`, `debug_step_in_targets`
 * (Smart Step Into), `debug_restart_frame` (Reset Frame), `debug_evaluate`
 * (Evaluate), `debug_redefine_classes` (HotSwap) and `debug_set_function_breakpoints`
 * (Method Breakpoints), plus Attach to Process through the attach configuration
 * the Debug tool window builds for a picked process.
 *
 * The entries drive the same session the Debug window shows
 * (`currentSession`) rather than a second session table of this module's own.
 * `debug.forceStepInto` is in `debug.ts` beside the other steps: DAP has no
 * "ignore stepping filters" flag, so the reference itself maps it to a step in.
 *
 * Left unregistered, because nothing real can run them here:
 * `debug.toggleFieldWatchpoint`
 * (needs the frame's variable to watch, which this shell cannot pick),
 * and the macro.* ids (no macro recorder); `run.updateApplication` (HotSwap
 * of a running JVM app through the run window) lives in
 * `applicationUpdate.ts`.
 */
import { registerActions, type Action } from "../platform/actions";
import { pickOne } from "../ui/pickOne";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretLine, caretPosition, editorRef, openDocument } from "../editor/EditorArea";
import { fieldAt } from "../editor/javaField";
import { expressionAt } from "../editor/expressionAt";
import { promptText } from "../editor/promptText";
import { currentSession, evaluate, showExecutionPoint } from "../panels/debug";
import { projectRoot } from "../panels/project";
import { active, shown } from "../workbench/Workbench";
import { byId } from "../workbench/toolWindows";

type AttachableProcess = {
  pid: number;
  name: string;
  commandLine: string;
  kind: string;
  adapter: string;
  host: string | null;
  port: number | null;
};

type OutlineItem = {
  name: string;
  kind: string;
  children: OutlineItem[];
};

/** Asks for one line of text, as the other modules' dialogs do; null on cancel. */
async function askText(title: string, placeholder: string): Promise<string | null> {
  const result = await promptText({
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

/** The selection, else the expression at the caret, as Quick Evaluate seeds it. */
async function quickEvaluateSeed(): Promise<string> {
  const ref = editorRef();
  if (!ref) return "";
  const selected = (await ref.selectedText()).trim();
  if (selected) return selected;
  const pos = await caretPosition();
  const line = (await ref.value()).split("\n")[pos.line] ?? "";
  return expressionAt(line, pos.col, true)?.text ?? "";
}

/** Why an action did nothing, said rather than swallowed. */
function noPausedSession(): boolean {
  const s = currentSession();
  if (s && s.status === "paused") return false;
  notify({ kind: "info", text: "No debug session is paused" });
  return true;
}

/** The paused session's thread to step, as the window's own buttons take it. */
function pausedThread(): { session: number; thread: number } | null {
  const s = currentSession();
  if (!s || s.status !== "paused") return null;
  const thread = s.selectedThread ?? s.stoppedThread;
  return thread != null ? { session: s.id, thread } : null;
}

/** Run to the caret, forced or not; `debug_run_to` is the server's temporary-breakpoint-and-continue. */
async function runToCursor(force: boolean) {
  const t = pausedThread();
  if (!t) return void notify({ kind: "info", text: "No debug session is paused" });
  const doc = openDocument();
  if (!doc) return void notify({ kind: "info", text: "No file is open, so there is no line to run to" });
  const line = await caretLine();
  await call(invoke("debug_run_to", { session: t.session, threadId: t.thread, path: doc.path, line, force }));
}

/**
 * Toggle a method breakpoint: the reference picks the method under the caret;
 * this shell picks from the open file's outline. The wire stores the list on
 * the server but has no getter command for it, so the toggle keeps the names
 * it has set itself; a name it did not set is added rather than toggled off.
 */
async function toggleMethodBreakpoint() {
  const doc = openDocument();
  if (!doc) return void notify({ kind: "info", text: "No file is open, so there is no method to break on" });
  const outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));

  // The outline's method-like symbols, in order, nested ones included.
  const names: string[] = [];
  const collect = (items: OutlineItem[]) => {
    for (const item of items) {
      if (["function", "method", "constructor"].includes(item.kind) && !names.includes(item.name))
        names.push(item.name);
      collect(item.children);
    }
  };
  collect(outline);
  if (!names.length) return void notify({ kind: "info", text: "No methods found in this file" });

  const existing = methodBreakpoints.filter((name) => names.includes(name));
  const picked = await pickOne({
    title: "Toggle Method Breakpoint",
    items: names.map((name) => ({
      key: name,
      label: name,
      detail: existing.includes(name) ? "breakpoint set" : undefined,
      value: name,
    })),
  });
  if (!picked) return;
  const removing = existing.includes(picked);
  methodBreakpoints = removing ? methodBreakpoints.filter((n) => n !== picked) : [...methodBreakpoints, picked];
  await call(
    invoke("debug_set_function_breakpoints", {
      window: "main",
      breakpoints: methodBreakpoints.map((name) => ({ name, condition: null, hitCondition: null, enabled: true })),
    }),
  );
  notify({
    kind: "info",
    text: removing ? `Method breakpoint removed: ${picked}` : `Method breakpoint set: ${picked}`,
  });
}

/** The method breakpoints this module has set; the server's copy has no getter on the wire. */
let methodBreakpoints: string[] = [];

/**
 * Toggle a field watchpoint, as the reference's `toggleFieldAt` does: the
 * field declared on the caret's line, watched for writes (`accessType
 * "write"`), by the caret line so a second press on the same line removes it.
 * The wire stores the list on the server but has no getter command for it,
 * so the toggle keeps the ids it has set itself.
 */
async function toggleFieldWatchpoint() {
  const doc = openDocument();
  if (!doc) return void notify({ kind: "info", text: "No file is open, so there is no field to watch" });
  const ref = editorRef();
  if (!ref) return void notify({ kind: "info", text: "No file is open, so there is no field to watch" });
  const line = await caretLine();
  const text = await ref.value();
  const existing = fieldWatchpoints.find((f) => f.path === doc.path && f.line === line);
  const field = existing ? { dataId: existing.dataId, label: existing.label } : fieldAt(doc.language, text, line);
  if (!existing && !field) {
    return void notify({
      kind: "info",
      text: "No field declaration on this line; Field watchpoints can be set on Java field declarations",
    });
  }
  if (existing) {
    fieldWatchpoints = fieldWatchpoints.filter((f) => f !== existing);
    await call(
      invoke("debug_set_data_breakpoints", {
        window: "main",
        breakpoints: fieldWatchpoints.map((f) => ({
          dataId: f.dataId,
          accessType: "write",
          condition: null,
          hitCondition: null,
          enabled: true,
        })),
      }),
    );
    notify({ kind: "info", text: `Field watchpoint removed: ${existing.label}` });
    return;
  }
  const watch = { path: doc.path, line, dataId: field!.dataId, label: field!.label };
  fieldWatchpoints = [...fieldWatchpoints, watch];
  await call(
    invoke("debug_set_data_breakpoints", {
      window: "main",
      breakpoints: fieldWatchpoints.map((f) => ({
        dataId: f.dataId,
        accessType: "write",
        condition: null,
        hitCondition: null,
        enabled: true,
      })),
    }),
  );
  notify({ kind: "info", text: `Field watchpoint set: ${field!.label} (write)` });
}

/** The field watchpoints this module has set, keyed by file and line; the server's copy has no getter on the wire. */
let fieldWatchpoints: { path: string; line: number; dataId: string; label: string }[] = [];

/**
 * Attach to Process: the attachable processes the server lists, picked in the
 * list picker, then started with the attach configuration the reference's
 * `attach.ts` builds for the process's kind. The session shows up in the Debug
 * window, which adopts it from the server's own `debug` events.
 */
async function attachToProcess() {
  const processes = await call(invoke<AttachableProcess[]>("debug_attachable_processes"));
  if (!processes.length) return void notify({ kind: "info", text: "No processes to attach to" });
  const picked = await pickOne({
    title: "Attach to Process",
    empty: "No processes to attach to",
    items: processes.map((p) => ({
      key: `${p.pid}`,
      label: `${p.name} (${p.pid})`,
      detail: p.commandLine,
      value: p,
    })),
  });
  if (!picked) return;
  const root = projectRoot() ?? ".";
  const config = attachConfigFor(picked, root);
  await call(invoke("debug_start", { window: "main", config }));
}

/** The attach request for a process, as the reference's `attach.ts` builds it per kind. */
function attachConfigFor(p: AttachableProcess, root: string) {
  const extra = (() => {
    switch (p.kind) {
      case "java":
        return JSON.stringify({ hostName: p.host ?? "localhost", port: p.port, timeout: 30000 });
      case "node":
        return JSON.stringify({
          type: "pwa-node",
          ...(p.port != null ? { address: p.host ?? "localhost", port: p.port } : { processId: String(p.pid) }),
          skipFiles: [],
          continueOnAttach: true,
        });
      case "python":
        return JSON.stringify(
          p.port != null ? { debugServer: p.port, justMyCode: false } : { processId: p.pid, justMyCode: false },
        );
      case "dotnet":
        return JSON.stringify({ processId: p.pid, justMyCode: false });
      case "go":
        return JSON.stringify({ mode: "local", processId: p.pid });
      default:
        return JSON.stringify({ pid: p.pid });
    }
  })();
  return {
    name: `${p.name} (${p.pid})`,
    adapter: p.adapter,
    request: "attach",
    program: null,
    args: [],
    cwd: root,
    env: {},
    extraJson: extra,
  };
}

/** HotSwap (Reload Changed Classes) in a java-debug session. */
async function reloadChangedClasses() {
  const s = currentSession();
  if (!s) return void notify({ kind: "info", text: "No debug session" });
  const result = await call(
    invoke<{ changedClasses: string[]; errorMessage: string | null }>("debug_redefine_classes", {
      session: s.id,
      outputDirs: null,
      classFiles: null,
    }),
  );
  if (result.errorMessage) return void notify({ kind: "error", text: result.errorMessage });
  const n = result.changedClasses.length;
  notify({ kind: "info", text: n ? `Reloaded ${n} class${n === 1 ? "" : "es"}` : "No classes had changed" });
}

const actions: Action[] = [
  {
    id: "debug.runToCursor",
    title: "Run to Cursor",
    run: () => runToCursor(false),
  },
  {
    id: "debug.forceRunToCursor",
    title: "Force Run to Cursor",
    run: () => runToCursor(true),
  },
  {
    id: "debug.forceStepOver",
    title: "Force Step Over",
    run: async () => {
      const t = pausedThread();
      if (!t) return void notify({ kind: "info", text: "No debug session is paused" });
      await call(invoke("debug_force_step_over", { session: t.session, threadId: t.thread }));
    },
  },
  {
    id: "debug.smartStepInto",
    title: "Smart Step Into",
    run: async () => {
      const t = pausedThread();
      if (!t) return void notify({ kind: "info", text: "No debug session is paused" });
      const s = currentSession();
      const frameId = s?.selectedFrame;
      if (frameId == null) return void notify({ kind: "info", text: "No frame is selected" });
      const targets = await call(
        invoke<{ id: number; label: string; line: number | null }[]>("debug_step_in_targets", {
          session: t.session,
          frameId,
        }),
      );
      if (!targets.length) {
        // No calls to choose: a plain step into, as the reference falls back.
        await call(invoke("debug_step", { session: t.session, threadId: t.thread, kind: "into" }));
        return;
      }
      const picked = await pickOne({
        title: "Smart Step Into",
        items: targets.map((target) => ({
          key: `${target.id}`,
          label: target.label,
          detail: target.line != null ? `line ${target.line + 1}` : undefined,
          value: target.id,
        })),
      });
      if (picked == null) return;
      await call(invoke("debug_step_in_target", { session: t.session, threadId: t.thread, targetId: picked }));
    },
  },
  {
    id: "debug.resetFrame",
    title: "Reset Frame",
    run: async () => {
      const s = currentSession();
      if (!s || s.status !== "paused") return void notify({ kind: "info", text: "No debug session is paused" });
      if (s.selectedFrame == null) return void notify({ kind: "info", text: "No frame is selected" });
      await call(invoke("debug_restart_frame", { session: s.id, frameId: s.selectedFrame }));
    },
  },
  {
    id: "debug.evaluate",
    title: "Evaluate Expression",
    run: async () => {
      if (noPausedSession()) return;
      const expression = await askText("Evaluate Expression", "expression");
      if (!expression) return;
      const result = await evaluate(expression);
      notify({ kind: "info", text: result.value, timeoutMs: 8000 });
    },
  },
  {
    id: "debug.quickEvaluate",
    title: "Quick Evaluate Expression",
    run: async () => {
      if (noPausedSession()) return;
      const expression = await quickEvaluateSeed();
      if (!expression) return void notify({ kind: "info", text: "Nothing to evaluate at the caret" });
      // "watch" allows the call the caret names; the reference evaluates the same way.
      const result = await evaluate(expression, "watch");
      notify({ kind: "info", text: result.value, timeoutMs: 8000 });
    },
  },
  {
    id: "debug.attachToProcess",
    title: "Attach to Process",
    run: () => attachToProcess(),
  },
  {
    id: "debug.showExecutionPoint",
    title: "Show Execution Point",
    // Alt+F10. The reference selects the stopped thread's top frame and reveals
    // its source; the Debug window here held frames without ever opening one.
    run: async () => {
      showWindow("debug");
      if (!(await showExecutionPoint())) {
        notify({ kind: "info", text: "No paused session with source frames" });
      }
    },
  },
  {
    id: "debug.viewBreakpoints",
    title: "View Breakpoints",
    run: () => {
      // The Debug tool window's own breakpoint list is this shell's surface
      // for breakpoints; the reference's dialog has no port here.
      showWindow("debug");
    },
  },
  {
    id: "debug.toggleMethodBreakpoint",
    title: "Toggle Method Breakpoint",
    run: () => toggleMethodBreakpoint(),
  },
  {
    id: "debug.toggleFieldWatchpoint",
    title: "Toggle Field Watchpoint",
    run: () => toggleFieldWatchpoint(),
  },
  {
    id: "debug.reloadChangedClasses",
    title: "Reload Changed Classes",
    run: () => reloadChangedClasses(),
  },
];

/** Reveals a tool window, as the shell's other action modules do. */
function showWindow(id: string) {
  const window = byId(id);
  if (!window) return;
  const anchor = window.anchor;
  active.update((a) => ({ ...a, [anchor]: id }));
  shown.update((s) => ({ ...s, [anchor]: true }));
}

export function registerDebugExtraActions(): () => void {
  return registerActions(actions);
}
