/**
 * The Run and Debug menus' session controls, ported from the reference's
 * `features/run` and `src/editor/debug` registrations.
 *
 * Every entry drives the Debug tool window's own machinery (`src/panels/debug`),
 * so the menu and the window cannot disagree: a step from the menu is the step
 * button's call, and a breakpoint from the menu is the gutter's flush.
 *
 * Left unregistered, because the panel has no surface for them:
 * `debug.attachToProcess` and `debug.evaluate` / `quickEvaluate` (the panel lists
 * attachable processes but has no chooser, and its Evaluate field belongs to a
 * frame this menu cannot name), `debug.runToCursor` / `forceRunToCursor` /
 * `forceStepInto` / `forceStepOver` / `smartStepInto` / `resetFrame` /
 * `showExecutionPoint` and the field/method/temporary breakpoint variants (DAP
 * request kinds the adapter here does not send), `debug.reloadChangedClasses`
 * (HotSwap, JVM only), `debug.viewBreakpoints` (no breakpoint list window), and
 * on the Run side `run.chooseConfig` / `run.chooseDebugConfig` /
 * `run.editConfigs` (configuration picker and editor dialogs), `run.runContext`
 * / `run.debugContext` (per-file context configurations), `run.updateApplication`
 * (HotSwap).
 */
import { registerActions, type Action } from "../platform/actions";
import { notify } from "../platform/notifications";
import { currentSession, pause, step, toggleBreakpointAtCaret } from "../panels/debug";
import { active, shown } from "../workbench/Workbench";
import { byId } from "../workbench/toolWindows";

/** Reveals a tool window, as the shell's other modules do. */
function showWindow(id: string) {
  const window = byId(id);
  if (!window) return;
  const anchor = window.anchor;
  active.update((a) => ({ ...a, [anchor]: id }));
  shown.update((s) => ({ ...s, [anchor]: true }));
}

/** Why a step did nothing, said rather than swallowed. */
function noSession() {
  notify({ kind: "info", text: "No debug session is paused" });
}

const actions: Action[] = [
  {
    id: "debug.resume",
    title: "Resume Program",
    run: async () => {
      if (!currentSession()) return noSession();
      await step("resume");
      showWindow("debug");
    },
  },
  {
    id: "debug.stepOver",
    title: "Step Over",
    run: async () => {
      if (!currentSession()) return noSession();
      await step("over");
    },
  },
  {
    id: "debug.stepInto",
    title: "Step Into",
    run: async () => {
      if (!currentSession()) return noSession();
      await step("into");
    },
  },
  {
    id: "debug.stepOut",
    title: "Step Out",
    run: async () => {
      if (!currentSession()) return noSession();
      await step("out");
    },
  },
  {
    id: "debug.pause",
    title: "Pause Program",
    run: async () => {
      await pause();
      showWindow("debug");
    },
  },
  {
    id: "debug.toggleBreakpoint",
    title: "Toggle Line Breakpoint",
    run: async () => {
      await toggleBreakpointAtCaret();
      showWindow("debug");
    },
  },
];

export function registerDebugActions(): () => void {
  return registerActions(actions);
}
