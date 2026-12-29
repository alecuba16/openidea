/**
 * The six menu ids this wave ported from the reference's dead-menu list:
 * the three View > Appearance toggles (Status Bar, Toolbar, Tool Window Bars),
 * Soft-Wrap, Toggle Read-only Attribute and Reset Font Size, each proven
 * registered with the reference's title and doing what its title says, plus
 * the workbench drawing each chrome piece per its setting, both ways.
 *
 * The appearance cases run against the app through `appearanceHarness.tsx`,
 * because the flags live in the settings tree: the socket answers the reads
 * and writes from a tree the test seeds, so a toggle walks the same
 * `settings_get_global` / `settings_set` path the app walks.
 */
import { expect, open, test } from "nsh/test";
import { getAction, runAction, onActionExecuted } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { appendAndFocus, openDocuments, type DocumentInfo } from "../editor/tabs";
import { editorFontSize } from "../editor/zoom";
import { softWrap } from "../editor/softWrap";
import { appearanceFlag, refreshAppearance, setAppearanceFlag } from "../workbench/appearance";
import {
  assistantEnabled,
  installPresentationAssistant,
  presented,
  refreshAssistant,
} from "../platform/presentationAssistant";
import { registerViewActions } from "./view";

const doc = (readOnly: boolean): DocumentInfo => ({
  id: 3,
  path: "/p/a.rs",
  text: "",
  version: 1,
  language: "rust",
  dirty: false,
  readOnly,
});

test("registers the six ids with the reference's titles", () => {
  const undo = registerViewActions();
  const titles: Record<string, string> = {
    "view.toggleStatusBar": "Status Bar",
    "view.toggleToolbar": "Toolbar",
    "view.toggleToolWindowBars": "Tool Window Bars",
    "editor.toggleSoftWrap": "Soft-Wrap",
    "file.toggleReadOnly": "Toggle Read-only Attribute",
    "editor.resetFontSize": "Reset Font Size",
    "view.togglePresentationAssistant": "Presentation Assistant",
  };
  for (const [id, title] of Object.entries(titles)) {
    expect(getAction(id)?.id).toBe(id);
    expect(getAction(id)?.title).toBe(title);
  }
  undo();
  for (const id of Object.keys(titles)) expect(getAction(id)).toBeUndefined();
});

test("Soft-Wrap flips the wrap state both ways", async () => {
  const undo = registerViewActions();
  softWrap.set(false);
  await runAction("editor.toggleSoftWrap");
  expect(softWrap()).toBe(true);
  await runAction("editor.toggleSoftWrap");
  expect(softWrap()).toBe(false);
  undo();
});

test("Toggle Read-only Attribute flips the focused tab's attribute", async () => {
  const undo = registerViewActions();
  openDocuments.set([]);
  appendAndFocus(doc(true));
  await runAction("file.toggleReadOnly");
  expect(openDocuments()[0]?.readOnly).toBe(false);
  await runAction("file.toggleReadOnly");
  expect(openDocuments()[0]?.readOnly).toBe(true);
  undo();
  openDocuments.set([]);
});

test("Toggle Read-only Attribute reports when no file is open", async () => {
  const undo = registerViewActions();
  openDocuments.set([]);
  clearNotifications();
  await runAction("file.toggleReadOnly");
  expect(notifications()[0]?.text).toBe("No file is open");
  undo();
});

test("Reset Font Size puts the zoom back to the default", async () => {
  const undo = registerViewActions();
  const size = editorFontSize();
  editorFontSize.set(28);
  await runAction("editor.resetFontSize");
  expect(editorFontSize()).toBe(size);
  undo();
  editorFontSize.set(size);
});

/**
 * A scripted settings tree: `settings_get_global` answers it, `settings_set`
 * applies a written leaf, and each write lands in `writes` for the assertions.
 */
let tree: Record<string, unknown> = {};
const writes: Array<{ key: string; value: string }> = [];
let wired = false;

/** Whether the fake store refuses the next `settings_set`, for the failure case. */
let refuseWrites = false;

function fakeSettingsSocket() {
  const socket = {
    onopen: null as ((event: unknown) => void) | null,
    onmessage: null as ((event: { data: string }) => void) | null,
    onerror: null,
    onclose: null,
    send(raw: string) {
      const frame = JSON.parse(raw) as { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };
      if (frame.type === "hello") {
        socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
        return;
      }
      if (frame.type !== "invoke" || !frame.cmd) return;
      const ok = !(frame.cmd === "settings_set" && refuseWrites);
      if (ok && frame.cmd === "settings_set") {
        writes.push({ key: String(frame.args?.key), value: String(frame.args?.value) });
        const parts = String(frame.args?.key).split(".");
        const leaf = parts.pop()!;
        let branch: Record<string, unknown> = tree;
        for (const part of parts) {
          branch[part] = { ...((branch[part] as object) ?? {}) };
          branch = branch[part] as Record<string, unknown>;
        }
        branch[leaf] = JSON.parse(String(frame.args?.value));
      }
      const data = ok && (frame.cmd === "settings_get_global" || frame.cmd === "settings_set") ? { ...tree } : null;
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok,
          data,
          error: ok ? undefined : { kind: "settings", message: "the store refused the write" },
        }),
      });
    },
    close() {},
  };
  const globals = globalThis as unknown as { WebSocket: unknown };
  // `connect` constructs the socket, so the fake stands in as the constructor.
  function FakeSocket() {
    // The shell wires its handlers after the constructor returns.
    queueMicrotask(() => socket.onopen?.({}));
    return socket;
  }
  globals.WebSocket = FakeSocket;
}

async function ensureWire() {
  if (wired) return;
  fakeSettingsSocket();
  const { connect } = await import("../platform/ipc");
  await connect("main");
  wired = true;
}

test("the appearance toggles write their leaf through settings_set", async () => {
  await ensureWire();
  writes.length = 0;
  tree = {};
  await refreshAppearance();
  expect(appearanceFlag("showStatusBar")).toBe(true);
  const undo = registerViewActions();
  await runAction("view.toggleStatusBar");
  expect(writes).toEqual([{ key: "appearance.showStatusBar", value: "false" }]);
  expect(appearanceFlag("showStatusBar")).toBe(false);
  await runAction("view.toggleStatusBar");
  expect(writes[1]).toEqual({ key: "appearance.showStatusBar", value: "true" });
  expect(appearanceFlag("showStatusBar")).toBe(true);
  // Sequential on purpose: each toggle reads the flag the previous one settled.
  for (const id of ["view.toggleToolbar", "view.toggleToolWindowBars"]) {
    // oxlint-disable-next-line no-await-in-loop -- order matters: a parallel pair would race the reads
    await runAction(id);
  }
  expect(writes[2]).toEqual({ key: "appearance.showMainToolbar", value: "false" });
  expect(writes[3]).toEqual({ key: "appearance.showToolWindowBars", value: "false" });
  undo();
});

test("a refused settings write rolls the flag back and does not throw", async () => {
  await ensureWire();
  refuseWrites = true;
  clearNotifications();
  // The write path answers an error, as a locked store does, so the toggle
  // must put the flag back rather than show a state nothing holds.
  const before = appearanceFlag("showStatusBar");
  const wrote = await setAppearanceFlag("showStatusBar", !before);
  expect(wrote).toBe(false);
  expect(appearanceFlag("showStatusBar")).toBe(before);
  expect(notifications().some((n) => n.text === "the store refused the write")).toBe(true);
  refuseWrites = false;
});

test("the Presentation Assistant toggle writes its leaf and the flag follows the tree", async () => {
  await ensureWire();
  writes.length = 0;
  tree = {};
  await refreshAssistant();
  expect(assistantEnabled()).toBe(false);
  const undo = registerViewActions();
  await runAction("view.togglePresentationAssistant");
  expect(writes).toEqual([{ key: "appearance.presentationAssistant.enabled", value: "true" }]);
  expect(assistantEnabled()).toBe(true);
  await runAction("view.togglePresentationAssistant");
  expect(writes[1]).toEqual({ key: "appearance.presentationAssistant.enabled", value: "false" });
  expect(assistantEnabled()).toBe(false);
  undo();
});

test("the assistant shows a run only while it is enabled, then dismisses it", async () => {
  await ensureWire();
  writes.length = 0;
  tree = {};
  await refreshAssistant();
  installPresentationAssistant();
  clearNotifications();
  openDocuments.set([]);
  appendAndFocus(doc(false));
  const undo = registerViewActions();
  // Off: the run happens, the popup shows nothing.
  await runAction("file.toggleReadOnly");
  expect(presented()).toBe(null);
  // On: the run's title shows; no default binding, so no shortcut either.
  await runAction("view.togglePresentationAssistant");
  await runAction("file.toggleReadOnly");
  expect(presented()).toEqual({ title: "Toggle Read-only Attribute", shortcut: null });
  // Off again: what was on screen goes.
  await runAction("view.togglePresentationAssistant");
  expect(presented()).toBe(null);
  undo();
  openDocuments.set([]);
});

test("a run with no title shows nothing", async () => {
  await ensureWire();
  writes.length = 0;
  tree = {};
  await refreshAssistant();
  installPresentationAssistant();
  const seen: (string | null)[] = [];
  const off = onActionExecuted(() => {
    seen.push(presented()?.title ?? null);
  });
  assistantEnabled.set(true);
  const { registerActions } = await import("../platform/actions");
  const undoTitled = registerActions([{ id: "test.untitled", run: () => {} } as never]);
  await runAction("test.untitled");
  expect(seen).toEqual([null]);
  expect(presented()).toBe(null);
  undoTitled();
  assistantEnabled.set(false);
  off();
});

test("the workbench draws the status bar, toolbar and stripes per their settings", async () => {
  const app = await open("../../appearanceHarness.tsx", { width: 1000, height: 600 });
  await app.waitFor("id:harness-ready");
  await app.waitFor("label:Project");
  // Status bar: the branch item goes, then comes back.
  await app.press("label:Toggle Status Bar");
  await app.waitUntil(() => !app.shows("id:statusbar"));
  await app.press("label:Toggle Status Bar");
  await app.waitUntil(() => app.shows("id:statusbar"));
  // Tool window bars: the left stripe's buttons go, then come back.
  await app.press("label:Toggle Tool Window Bars");
  await app.waitUntil(() => !app.shows("id:stripe-left"));
  await app.press("label:Toggle Tool Window Bars");
  await app.waitUntil(() => app.shows("label:Project"));
  // Toolbar: the title bar's widgets go, then come back.
  await app.press("label:Toggle Toolbar");
  await app.waitUntil(() => !app.shows("label:Search Everywhere"));
  await app.press("label:Toggle Toolbar");
  await app.waitUntil(() => app.shows("label:Search Everywhere"));
});
