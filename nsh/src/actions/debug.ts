/**
 * The Run and Debug menus' session controls, ported from the reference's
 * `features/run` and `src/editor/debug` registrations.
 *
 * Every entry drives the Debug tool window's own machinery (`src/panels/debug`),
 * so the menu and the window cannot disagree: a step from the menu is the step
 * button's call, and a breakpoint from the menu is the gutter's flush.
 *
 * The entries this module leaves to `debugExtra.ts` (the ones whose DAP
 * requests the server exposes as commands of their own) are registered there.
 *
 * Left unregistered, because the panel has no surface for them:
 * `debug.forceStepInto` (no host command; the desktop maps it to a plain step
 * into), `debug.toggleFieldWatchpoint` (the frame variable to watch cannot be
 * picked here), and on the Run side `run.runContext` / `run.debugContext`
 * (per-file context configurations the editor service derives);
 * `run.updateApplication` lives in `applicationUpdate.ts`.
 */
import { registerActions, type Action } from "../platform/actions";
import { notify } from "../platform/notifications";
import {
  currentSession,
  pause,
  step,
  toggleBreakpointAtCaret,
  toggleTemporaryBreakpointAtCaret,
} from "../panels/debug";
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
    id: "debug.forceStepInto",
    title: "Force Step Into",
    // DAP has no "ignore stepping filters" flag, so the reference itself steps
    // into what the adapter's launch options allow: the same step as Step Into.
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
  {
    id: "debug.toggleTemporaryBreakpoint",
    title: "Toggle Temporary Line Breakpoint",
    run: async () => {
      await toggleTemporaryBreakpointAtCaret();
      showWindow("debug");
    },
  },
];

export function registerDebugActions(): () => void {
  return registerActions(actions);
}
