/**
 * Test-only entry for `src/workbench/navigationBar.test.ts`: the workbench
 * with the Navigation Bar picker's ids registered, against a scripted
 * settings tree that answers `settings_get_global` and takes `settings_set`,
 * so each position walks the same settings write path the app walks. The
 * buttons below run the registered ids, because the test context cannot
 * reach this bundle's registry.
 */
import { mount, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { installNavigationBarSync } from "./src/workbench/navigationBar";
import { registerDocumentActions, registerEditorActions, runAction } from "./src/platform/actions";
import { registerNavigationBarActions } from "./src/actions/navigationBar";
import { setStatusDocument } from "./src/workbench/statusBar";
import { openDocuments, focusedIndex } from "./src/editor/tabs";
import { setCaret } from "./src/workbench/statusBar";
import { Workbench } from "./src/workbench/Workbench";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerNavigationBarActions();

const tree: Record<string, unknown> = { appearance: {} };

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
    if (frame.cmd === "settings_set") {
      const [group, leaf] = String(frame.args?.key).split(".");
      tree[group] = { ...((tree[group] as object) ?? {}), [leaf]: JSON.parse(String(frame.args?.value)) };
    }
    const data = frame.cmd === "settings_get_global" || frame.cmd === "settings_set" ? tree : null;
    socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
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
void connect("main");
installNavigationBarSync();

// One open file, so the chain has something to say in both places it can sit.
openDocuments.set([
  { id: 7, path: "/p/a.rs", text: "fn main() {}", version: 1, language: "rust", dirty: false, readOnly: false },
]);
focusedIndex.set(0);
setStatusDocument({ lineEnding: "lf" });
setCaret({ line: 0, col: 0, selected: 0 });

function pick(label: string, id: string) {
  return (
    <Button accessibilityLabel={label} onPress={() => void runAction(id)} class="px-2 py-1 rounded-md">
      <Text class="text-[12px] text-fg">{label}</Text>
    </Button>
  );
}

function Harness() {
  return (
    <View class="flex-1 bg-background">
      {/* Above the workbench: a flex-1 workbench would push these off-window. */}
      <View class="flex-row gap-1">
        {pick("Nav Top", "view.navigationBarTop")}
        {pick("Nav Status Bar", "view.navigationBarStatusBar")}
        {pick("Nav Hidden", "view.navigationBarHidden")}
      </View>
      <Workbench project="fixture" branch="main" info="connected" />
      <Text testID="harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
