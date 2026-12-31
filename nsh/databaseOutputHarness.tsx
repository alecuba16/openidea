/**
 * Test-only entry for `src/panels/databaseOutput.test.tsx`: the Database
 * Output panel against a scripted backend over a fake WebSocket, the unity
 * harness's shape. `db_sources` answers one data source and `db_consoles`
 * two consoles, so the Select draws from the same list the real server
 * sends. No harness mounts an editor area, so the tab model's own signals
 * carry the documents and the buttons move the focus the follow reads; the
 * pick button takes the Select's own `onChange` hand, which a headless run
 * cannot reach through the popup itself.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { appendAndFocus, focusTab, indexOfPath, type DocumentInfo } from "./src/editor/tabs";
import { panel as databaseOutput, pickConsole, selectedConsole } from "./src/panels/databaseOutput";
import "./src/panels";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const answers: Record<string, { data?: unknown; error?: { kind: string; message: string } }> = {
  db_sources: { data: [{ id: "db:shop", name: "shop", driver: "sqlite" }] },
  db_consoles: { data: ["/proj/consoles/db/shop/console.sql", "/proj/scratch/notes.sql"] },
};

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
    const answer = answers[frame.cmd];
    queueMicrotask(() => {
      socket.onmessage?.({
        data: JSON.stringify({
          type: "response",
          id: frame.id,
          ok: !answer?.error,
          data: answer?.data ?? null,
          error: answer?.error ?? { kind: "unavailable", message: `no scripted answer for ${frame.cmd}` },
        }),
      });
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

function doc(id: number, path: string, language: string): DocumentInfo {
  return { id, path, text: "", version: 1, language, dirty: false, readOnly: false };
}

const FOCUSED: DocumentInfo[] = [
  doc(1, "/proj/consoles/db/shop/console.sql", "sql"),
  doc(2, "/proj/scratch/notes.sql", "sql"),
  doc(3, "/proj/other/query.sql", "sql"),
  doc(4, "/proj/main.rs", "rust"),
];
for (const d of FOCUSED) appendAndFocus(d);

const last = signal("");

/** A focus button for a document: moves the tab model's focus to it. */
function focusButton(d: DocumentInfo) {
  const name = d.path.split("/").pop() ?? d.path;
  return (
    <Button
      accessibilityLabel={`Focus ${name}`}
      onPress={() => {
        focusTab(indexOfPath(d.path));
        last.set(name);
      }}
      class="h-6 rounded-md bg-bg-control px-2"
    >
      <Text class="text-[11px] text-fg-secondary">{name}</Text>
    </Button>
  );
}

function Harness() {
  return (
    <View class="flex-1 bg-background">
      {databaseOutput.render()}
      <View class="flex-row gap-2 p-2">
        {focusButton(FOCUSED[0]!)}
        {focusButton(FOCUSED[1]!)}
        {focusButton(FOCUSED[2]!)}
        {focusButton(FOCUSED[3]!)}
        <Button
          accessibilityLabel="Pick console.sql"
          onPress={() => pickConsole("/proj/consoles/db/shop/console.sql")}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">Pick</Text>
        </Button>
      </View>
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="database-output-harness-ready">ready</Text>
      <Text testID="database-output-harness-focused">{last()}</Text>
      {/* The Select is a native component, so its trigger text is not on screen; the console it shows is. */}
      <Text testID="database-output-harness-selected">{selectedConsole() ?? "none"}</Text>
    </View>
  );
}

mount(Harness);
