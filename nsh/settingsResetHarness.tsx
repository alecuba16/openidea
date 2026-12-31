/**
 * Test-only entry for `src/ui/settingsReset.test.tsx`: the per-leaf Reset
 * against a scripted backend over a fake WebSocket, the settingsPages
 * harness's shape. The tree carries one boolean leaf under `editor`, so the
 * page draws a Reset; every `settings_set` write is echoed as
 * `write <key> <value>` and every filed notification as
 * `note <text>`, because the test's world and the harness's world are
 * separate and only what the harness shows can be read.
 */
import { effect, mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { forceInPageSettings, openSettings, SettingsDialog } from "./src/ui/settingsDialog";
import { notifications } from "./src/platform/notifications";
import { connect } from "./src/platform/ipc";

forceInPageSettings(true);

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const tree: Record<string, unknown> = { editor: { showLineNumbers: true } };

const writes = signal<string[]>([]);
// The notifications the harness world filed, as text rows; one Reset must add
// exactly one.
const notes = signal<string[]>([]);

const socket = {
  onopen: null as ((event: unknown) => void) | null,
  onmessage: null as ((event: { data: string }) => void) | null,
  onerror: null,
  onclose: null,
  send(raw: string) {
    const frame = JSON.parse(raw) as Frame;
    if (frame.type === "hello") {
      socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
      return;
    }
    if (frame.type !== "invoke" || !frame.cmd) return;
    if (frame.cmd === "settings_set") {
      writes.set([...writes(), `write ${frame.args?.key} ${frame.args?.value}`]);
    }
    const data = frame.cmd.startsWith("settings_") ? { ...tree } : null;
    socket.onmessage?.({
      data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }),
    });
  },
  close() {},
};

const globals = globalThis as unknown as { WebSocket: unknown };
function FakeSocket() {
  queueMicrotask(() => socket.onopen?.({}));
  return socket;
}
globals.WebSocket = FakeSocket;
void connect("main");

effect(() => {
  notes.set(notifications().map((n) => n.text));
});

function Harness() {
  return (
    <View class="flex-1 bg-background gap-2 p-2">
      <Button
        accessibilityLabel="Open Settings"
        onPress={() => void openSettings("editor")}
        class="px-2 py-1 rounded-md"
      >
        <Text class="text-[12px] text-fg">Settings</Text>
      </Button>
      <SettingsDialog />
      <Each of={writes()} key="index">
        {(w: () => string, i: () => number) => (
          <Text testID={`write-${i()}`} class="text-[11px]">
            {w()}
          </Text>
        )}
      </Each>
      <Each of={notes()} key="index">
        {(t: () => string, i: () => number) => (
          <Text testID={`note-${i()}`} class="text-[11px]">
            {t()}
          </Text>
        )}
      </Each>
      <Text testID="settings-reset-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
