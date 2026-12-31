/**
 * Test-only entry for `src/actions/view.test.tsx`: the workbench with this
 * wave's View menu actions registered, against a scripted settings tree. The
 * tree answers `settings_get_global` and takes `settings_set`, so a toggle
 * walks the same settings write path the app walks, and the buttons below run
 * the registered ids, because the test context cannot reach this bundle's
 * registry.
 */
import { mount, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { installAppearanceSync } from "./src/workbench/appearance";
import { registerDocumentActions, registerEditorActions } from "./src/platform/actions";
import { runAction } from "./src/platform/actions";
import { registerViewActions } from "./src/actions/view";
import { Workbench } from "./src/workbench/Workbench";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerViewActions();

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
installAppearanceSync();

function toggle(label: string, id: string) {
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
        {toggle("Toggle Status Bar", "view.toggleStatusBar")}
        {toggle("Toggle Toolbar", "view.toggleToolbar")}
        {toggle("Toggle Tool Window Bars", "view.toggleToolWindowBars")}
      </View>
      <Workbench project="fixture" branch="main" info="connected" />
      <Text testID="harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
