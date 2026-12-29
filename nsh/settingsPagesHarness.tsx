/**
 * Test-only entry for `src/ui/settingsPages.test.tsx`: the Settings fallback
 * dialog against a scripted backend, so the enriched pages can be proven to
 * draw their rows from the `lsp_servers` / `languages` / `tools_list` answers
 * and to write through the same `settings_set` path the generic fields use.
 *
 * Storage key `settings-harness-mode` picks the script: `full` answers the
 * three commands, `refuse` answers them with an error (the fallback case).
 * Every `settings_set` write is echoed on screen as `write <key> <value>`,
 * because the headless engine runs the harness in its own world and the
 * test can only read what it shows.
 */
import { effect, mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { Storage } from "nsh";
import { openSettings, SettingsDialog, forceInPageSettings } from "./src/ui/settingsDialog";
import { connect } from "./src/platform/ipc";

forceInPageSettings(true);

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const tree: Record<string, unknown> = {
  languageServers: {},
  tools: {},
  externalTools: [],
  jsonSchemas: [],
  quickLists: [],
  runTargets: [],
  scopes: [],
  toolchains: [],
  ssh: { configs: [] },
  appearance: { theme: "islands-light" },
};

const answers: Record<string, unknown> = {
  languages: [
    { id: "rust", name: "Rust", languageServers: ["rust-analyzer"] },
    { id: "python", name: "Python", languageServers: ["ruff", "basedpyright"] },
  ],
  lsp_servers: [{ name: "rust-analyzer", label: null, languages: ["rust"], status: "ready" }],
  tools_list: [
    {
      name: "rust-analyzer",
      displayName: "rust-analyzer",
      command: "rust-analyzer",
      languages: ["rust"],
      status: "onPath",
    },
  ],
};

const writes = signal<string[]>([]);

let mode = "full";
const modeLoaded = signal(false);
const settingsCmds = new Set(["settings_get", "settings_get_global", "settings_set"]);
const listingCmds = new Set(["languages", "lsp_servers", "tools_list"]);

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
    const refuse = mode === "refuse" && listingCmds.has(frame.cmd);
    const data = refuse ? null : settingsCmds.has(frame.cmd) ? { ...tree } : (answers[frame.cmd] ?? null);
    socket.onmessage?.({
      data: JSON.stringify({
        type: "response",
        id: frame.id,
        ok: !refuse,
        data,
        error: refuse ? { kind: "settings", message: "the listing refused" } : undefined,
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
void connect("main");

function Harness() {
  effect(() => {
    void Storage.getItem("settings-harness-mode").then((m) => {
      if (m) mode = m;
      modeLoaded.set(true);
    });
  });
  return (
    <View class="flex-1 bg-background gap-2 p-2">
      <Button accessibilityLabel="Open Settings" onPress={() => void openSettings()} class="px-2 py-1 rounded-md">
        <Text class="text-[12px] text-fg">Settings</Text>
      </Button>
      <SettingsDialog />
      <Each of={writes()} key="index">
        {(w: () => string, i: () => number) => <Text testID={`write-${i()}`}>{w()}</Text>}
      </Each>
      <If when={modeLoaded()}>
        <Text testID="settings-harness-ready">ready</Text>
      </If>
    </View>
  );
}

mount(Harness);
