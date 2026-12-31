/**
 * Test-only entry for `src/panels/logcatPause.test.tsx`: the Logcat panel's
 * Pause against a scripted `openidea-server` over a fake WebSocket (the run
 * rerun harness's shape). One device is scripted, `android_logcat` streams
 * two lines after the first poll, and every write wire is echoed as
 * `cmd <name> <json>` rows. The driven test pauses the console between the
 * two batches, as the reference's `setPaused` holds the second in `pending`
 * until resume (store.ts:91-100).
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const rows = signal<readonly string[]>([]);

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
    const args = frame.args ?? {};
    rows.update((all) => [...all, `cmd ${frame.cmd} ${JSON.stringify(args)}`]);
    const reply = (data: unknown) =>
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
    if (frame.cmd === "android_devices") return reply([{ serial: "emulator-5554", model: "Pixel 9", state: "device" }]);
    if (frame.cmd === "android_modules") return reply(["com.example.app"]);
    if (frame.cmd === "android_logcat") {
      const channel = (args.onLines as { $channel?: number } | undefined)?.$channel;
      const line = (tag: string, message: string) => ({
        time: "12-31 10:00:00.000",
        level: "info",
        pid: 1,
        tid: 1,
        tag,
        message,
        process: "",
      });
      socket.onmessage?.({
        data: JSON.stringify({ type: "channel", id: channel, data: [line("one", "first")] }),
      });
      socket.onmessage?.({
        data: JSON.stringify({ type: "channel", id: channel, data: [line("two", "second")] }),
      });
      socket.onmessage?.({ data: JSON.stringify({ type: "channelEnd", id: channel }) });
      return reply(null);
    }
    return reply(null);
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

active.update((a) => ({ ...a, bottom: "logcat" }));
shown.update((s) => ({ ...s, bottom: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => (
          <Text testID={`sent-${row().split(" ")[1]}-${row().split(" ")[3] ?? ""}`}>{row()}</Text>
        )}
      </Each>
      <Text testID="logcat-pause-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
