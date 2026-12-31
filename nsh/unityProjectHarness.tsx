/**
 * Test-only entry for `src/panels/unityProject.test.tsx`: the Unity Project
 * panel against a scripted backend over a fake WebSocket, the clone harness's
 * shape. `open()` runs a bundle of its own, so the panel mounts from inside
 * this entry, as the GitHub Issues harness mounts only its panel. The
 * scripted `project_current` answers a Unity project and `unity_project_model`
 * a small model, so both tabs draw from the same data the real server sends.
 * Commands without a scripted answer get an error.
 */
import { mount, Text, View } from "nsh";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { connect } from "./src/platform/ipc";
import { panel as unityProject } from "./src/panels/unityProject";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const MODEL = {
  editorVersion: "2022.3.10f1",
  packageSource: "lockfile",
  packages: [{ name: "com.unity.collections", version: "1.5.1", source: "lockfile", depth: 0 }],
  assemblies: [
    {
      name: "Game.Core",
      rootNamespace: "Game.Core",
      path: "Assets/Core/Game.Core.asmdef",
      guid: "1000000000000000c0ffee0000000001",
      references: [
        {
          reference: "UnityEngine.CoreModule",
          kind: "name",
          resolved: true,
          path: null,
          assembly: "UnityEngine.CoreModule",
          guid: null,
        },
        {
          reference: "0000000000000000f00d00000000000f",
          kind: "guid",
          resolved: false,
          path: null,
          assembly: null,
          guid: null,
        },
      ],
      includePlatforms: ["Editor"],
      excludePlatforms: [],
      autoReferenced: true,
    },
  ],
  asmrefs: [
    {
      path: "Assets/Tests/Game.Core.Tests.asmref",
      guid: "2000000000000000c0ffee0000000002",
      reference: {
        reference: "Game.Core",
        kind: "name",
        resolved: true,
        path: "Assets/Core/Game.Core.asmdef",
        assembly: "Game.Core",
        guid: "1000000000000000c0ffee0000000001",
      },
    },
  ],
  diagnostics: [],
};

const answers: Record<string, { data?: unknown; error?: { kind: string; message: string } }> = {
  project_current: {
    data: {
      root: "/work/unity-app",
      unity: { editorVersion: "2022.3.10f1", solutions: [], projects: [], package: "" },
    },
  },
  unity_project_model: { data: MODEL },
  unity_pipeline_state: { data: { kind: "notConnected" } },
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

function Harness() {
  return (
    <View class="flex-1 bg-background">
      {unityProject.render()}
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="unity-project-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
