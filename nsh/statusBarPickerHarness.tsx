/**
 * Test-only entry for `src/workbench/statusBarPicker.test.tsx`: the workbench
 * with a document whose separator and encoding are known, the separator and
 * encoding actions registered and a context-menu host mounted, so the status
 * bar's Line Separator and File Encoding items can be pressed and their menus
 * read the way the app draws them. The frames the app sends are drawn as text
 * rows the tests read back, as `compareRevisionsHarness.tsx` does, so a pick
 * can assert the wire call it made.
 */
import { mount, signal, Text, View } from "nsh";
import { registerDocumentActions, registerEditorActions } from "./src/platform/actions";
import { registerShellMenuActions } from "./src/actions/shell";
import { connect } from "./src/platform/ipc";
import { setStatusDocument } from "./src/workbench/statusBar";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { Workbench } from "./src/workbench/Workbench";
import { focusedIndex, openDocuments } from "./src/editor/tabs";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerShellMenuActions();

/** The frames the app sent, drawn as text rows the test reads back. */
const rows = signal<readonly string[]>([]);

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
    rows.update((all) => [...all, `${frame.cmd} ${JSON.stringify(frame.args ?? {})}`]);
    const data =
      frame.cmd === "doc_set_encoding"
        ? { encoding: (frame.args?.encoding as string) ?? "utf-8", hasBom: false }
        : frame.cmd === "doc_set_bom"
          ? { encoding: "utf-8", hasBom: frame.args?.hasBom === true }
          : null;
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

openDocuments.set([
  {
    id: 3,
    path: "/fixture/src/main.rs",
    text: "fn main() {}\n",
    version: 1,
    language: "rust",
    dirty: false,
    readOnly: false,
    lineEnding: "lf",
    encoding: "utf-8",
    hasBom: false,
  },
]);
focusedIndex.set(0);
setStatusDocument({ lineEnding: "lf", encoding: "utf-8", hasBom: false, readOnly: false });

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <ContextMenuHost />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[0]}`}>{row()}</Text>}
      </Each>
      <Text testID="picker-ready">ready</Text>
    </View>
  );
}

mount(Harness);
