/**
 * Test-only entry for `src/panels/databaseOutput.test.tsx`: the Database
 * Output panel against a scripted backend over a fake WebSocket, the unity
 * harness's shape. `db_sources` answers one data source and `db_consoles`
 * two consoles, so the Select draws from the same list the real server
 * sends; `db_execute_stream` streams two statements' outcomes over the
 * request's own channel, the way the real server does, and the Tx commands
 * record what the panel asked for. No harness mounts an editor area, so the
 * tab model's own signals carry the documents and the buttons move the
 * focus the follow reads; the run and Tx buttons take the panel's own
 * exported hands, which a headless run cannot drive through the Select's
 * popup or the stream itself.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { connect } from "./src/platform/ipc";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { appendAndFocus, focusTab, indexOfPath, openDocuments, type DocumentInfo } from "./src/editor/tabs";
import { panel as databaseOutput, pickConsole, selectedConsole, testHooks } from "./src/panels/databaseOutput";
import "./src/panels";

type Frame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

/** What the Tx commands were last called with, as the readouts report. */
const txCalls = signal("");

const answers: Record<string, { data?: unknown; error?: { kind: string; message: string } }> = {
  db_sources: { data: [{ id: "db:shop", name: "shop", driver: "sqlite" }] },
  db_consoles: { data: ["/proj/consoles/db/shop/console.sql", "/proj/scratch/notes.sql"] },
  db_connected: { data: [] },
  db_set_console_manual_commit: { data: null },
  db_finish_console_transaction: {
    data: null,
  },
};

/** Splits SQL text as `db_statements` does, so the console document's own
 * statements answer the re-anchor In-Editor Results asks for. */
function splitSql(text: string) {
  const out: { from: number; to: number; text: string }[] = [];
  let at = 0;
  for (const part of text.split(";")) {
    const start = at + (part.length - part.trimStart().length);
    const trimmed = part.trim();
    at += part.length + 1;
    if (trimmed) out.push({ from: start, to: start + trimmed.length, text: trimmed });
  }
  return out;
}

/** The outcome `db_execute_stream` streams for statement `i` of what the panel
 * sent: the first statement answers two rows, anything else writes one, both
 * carrying the bound text the run sent (so the test sees the parameter in). */
function outcomeOf(i: number, text: string) {
  return i === 0
    ? {
        statement: { from: 0, to: text.length, text },
        result: {
          statement: text,
          columns: [
            { name: "id", typeName: "INTEGER" },
            { name: "name", typeName: "TEXT" },
          ],
          rows: [
            ["1", "mug"],
            ["2", "plate"],
          ],
          affected: null,
          hasMore: false,
          elapsedMs: 1,
          executionMs: 1,
        },
        error: null,
      }
    : {
        statement: { from: 0, to: text.length, text },
        result: {
          statement: text,
          columns: [],
          rows: [],
          affected: 1,
          hasMore: false,
          elapsedMs: 1,
          executionMs: 1,
        },
        error: null,
      };
}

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
    if (frame.cmd === "db_statements") {
      const id = frame.id!;
      const text = String(frame.args?.text ?? "");
      queueMicrotask(() => {
        socket.onmessage?.({
          data: JSON.stringify({ type: "response", id, ok: true, data: splitSql(text) }),
        });
      });
      return;
    }
    if (frame.cmd === "db_execute_stream") {
      const channelId = (frame.args?.onProgress as { $channel?: number } | undefined)?.$channel;
      const id = frame.id!;
      const statements = (frame.args?.statements as { text: string }[] | undefined) ?? [];
      queueMicrotask(() => {
        socket.onmessage?.({ data: JSON.stringify({ type: "prepared", total: statements.length }) });
        for (const [i, st] of statements.entries())
          socket.onmessage?.({
            data: JSON.stringify({
              type: "channel",
              id: channelId,
              data: { type: "completed", index: i, outcome: outcomeOf(i, st.text) },
            }),
          });
        socket.onmessage?.({ data: JSON.stringify({ type: "response", id, ok: true, data: null }) });
      });
      return;
    }
    if (frame.cmd === "db_set_console_manual_commit" || frame.cmd === "db_finish_console_transaction") {
      txCalls.set(`${frame.cmd} manual=${frame.args?.manual} commit=${frame.args?.commit}`);
    }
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

function doc(id: number, path: string, language: string, text = ""): DocumentInfo {
  return { id, path, text, version: 1, language, dirty: false, readOnly: false };
}

/** The console document's own text, the run's statements as the editor holds them. */
const CONSOLE_TEXT = "select * from items where id = :id; update items set name = 'x' where id = :id";

const FOCUSED: DocumentInfo[] = [
  doc(1, "/proj/consoles/db/shop/console.sql", "sql", CONSOLE_TEXT),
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
        <Button
          accessibilityLabel="Edit console doc"
          onPress={() => {
            // Deletes the update statement, as a user's edit does.
            openDocuments.update((docs) =>
              docs.map((d) => (d.id === 1 ? { ...d, text: "select * from items where id = :id" } : d)),
            );
            last.set("edited");
          }}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">Edit</Text>
        </Button>
        <Button
          accessibilityLabel="Run query"
          onPress={() => {
            testHooks.setQuery("select * from items where id = :id; update items set name = 'x' where id = :id");
            void testHooks.runConsole();
          }}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">Run</Text>
        </Button>
        <Button
          accessibilityLabel="Set manual tx"
          onPress={() => void testHooks.setConsoleMode(true)}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">Tx manual</Text>
        </Button>
        <Button
          accessibilityLabel="Set auto tx"
          onPress={() => void testHooks.setConsoleMode(false)}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">Tx auto</Text>
        </Button>
        <Button
          accessibilityLabel="Commit tx"
          onPress={() => void testHooks.finishTransaction(true)}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg-secondary">Commit</Text>
        </Button>
      </View>
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="database-output-harness-ready">ready</Text>
      <Text testID="database-output-harness-focused">{last()}</Text>
      {/* The Select is a native component, so its trigger text is not on screen; the console it shows is. */}
      <Text testID="database-output-harness-selected">{selectedConsole() ?? "none"}</Text>
      <Text testID="database-output-harness-results">
        {testHooks
          .results()
          .map((r) => `${r.id}:${r.title}${r.pinned ? "*" : ""}`)
          .join(" ")}
      </Text>
      <Text testID="database-output-harness-active">{String(testHooks.activeResult())}</Text>
      <Text testID="database-output-harness-tx">
        {testHooks.consoleModes().size > 0 ? "manual" : "auto"}/
        {testHooks.consolePendingTx().size > 0 ? "pending" : "clear"}
      </Text>
      <Text testID="database-output-harness-txcalls">{txCalls()}</Text>
      <Text testID="database-output-harness-output">
        {testHooks
          .outputLines()
          .map((l) => l.text)
          .join(" | ")}
      </Text>
      <Text testID="database-output-harness-inline">
        {testHooks
          .inlineDecorations()
          .map((d) => `${d.range.start.line}:${d.range.start.column}:${d.label ?? ""}`)
          .join(" | ")}
      </Text>
    </View>
  );
}

mount(Harness);
