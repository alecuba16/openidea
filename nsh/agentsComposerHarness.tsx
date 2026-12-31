/**
 * Test-only entry for `src/panels/agentsComposer.test.tsx`: the Agents panel
 * against a scripted `openidea-server` over a fake WebSocket, the remote host
 * harness's shape. The server answers one installed provider, its models and
 * its slash commands, one session's entries with a pending permission request
 * and an asynchronous question, then echoes every `agent_*` write as
 * `cmd <name> <json>`, because the headless engine runs this harness in its
 * own world and the driven tests can only read what it shows. The rename and
 * attach prompts are scripted through the panel's test seams, since a
 * headless `AlertDialog` input cannot be typed into.
 */
import { mount, signal, Text, View } from "nsh";
import { connect } from "./src/platform/ipc";
import { setAskRenameForTests, setCommandPickersForTests } from "./src/panels/agents";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { FilePickerDialog } from "./src/ui/folderPicker";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { projectRoot } from "./src/panels/projectRoot";
import "./src/panels";

const TASK = {
  id: "one",
  title: " scripted session",
  provider: "codex",
  model: "gpt",
  status: "needsInput",
  isolation: "local",
  branch: null,
  error: null,
  usage: { used: 10, size: 100 },
  config: [],
};

const PERMISSION = {
  type: "permission",
  id: 7,
  title: "Allow this?",
  command: "cargo build",
  options: [
    { id: "allow-once", name: "Allow once", kind: "allow_once" },
    { id: "reject-once", name: "Decline", kind: "reject_once" },
  ],
  questions: [],
  form: null,
  urlElicitation: null,
  chosen: null,
};

const QUESTION = {
  type: "question",
  id: "q1",
  title: "Which database?",
  questions: [{ question: "Which database?", answerKey: "db", multiSelect: false, options: [{ label: "Postgres" }] }],
  chosen: null,
};

const COMMANDS = [
  { name: "skills", description: "Manage skills", hint: "[list|info|remove]", source: "command" },
  { name: "triage", description: "Triage issues", hint: null, source: "command" },
  { name: "compact", description: "Compact the transcript", hint: null, source: "command" },
];

const rows = signal<readonly string[]>([]);

const answers: Record<string, () => { data?: unknown }> = {
  agent_providers: () => ({
    data: [{ id: "codex", name: "Codex", installed: true, config: [] }],
  }),
  agent_commands: () => ({ data: COMMANDS }),
  agent_subscribe: () => ({ data: [TASK] }),
  agent_entries: () => ({ data: [PERMISSION, QUESTION] }),
  agent_respond: () => ({ data: null }),
  agent_prompt: () => ({ data: null }),
  agent_create: () => ({ data: TASK }),
  agent_answer_question: () => ({ data: null }),
  agent_rename: () => ({ data: null }),
  agent_archive: () => ({ data: null }),
  agent_mark_read: () => ({ data: null }),
  settings_get: () => ({ data: {} }),
};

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
    // Only the panel's own commands are echoed: a boot command's echo would
    // re-run the workbench's effects until the engine's JS budget dies.
    if (frame.cmd.startsWith("agent_")) {
      rows.update((all) => [...all, `cmd ${frame.cmd} ${JSON.stringify(frame.args ?? {})}`]);
    }
    // A real socket never answers inside `send`: the synchronous answer
    // re-enters awaiting effects within the same tick and the engine spins.
    queueMicrotask(() => {
      const answer = answers[frame.cmd ?? ""];
      if (!answer) {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "unavailable", message: `no scripted answer for ${frame.cmd}` },
          }),
        });
        return;
      }
      socket.onmessage?.({
        data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: answer().data ?? null }),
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

projectRoot.set("/work/repo");
active.update((a) => ({ ...a, right: "agents" }));
shown.update((s) => ({ ...s, right: true }));

// The seams, scripted as the remote host harness scripts its prompts: a
// headless run cannot type an AlertDialog's input or open a native picker.
setAskRenameForTests(async () => "renamed session");
setCommandPickersForTests({ attachFiles: async () => ["/work/repo/src/main.rs"] });

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <FilePickerDialog />
      <Each of={rows()} key={(row: string) => row}>
        {(row: () => string) => <Text testID={`sent-${row().split(" ")[1]}`}>{row()}</Text>}
      </Each>
      <Text testID="agents-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
