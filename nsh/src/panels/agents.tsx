/**
 * The Agents tool window: the agent session list, a session's transcript and
 * the composer, ported from `src/features/agents`, reduced to its core loop.
 *
 * `agent_subscribe` returns every task and then streams `AgentEvent`s on its
 * `on_event` channel (camelCase on the wire) over the shared socket
 * (`invokeStream`), so the list stays current; `task` events carry the whole `AgentTask`, `removed` drops one, and
 * `entry`/`append` keep the open session's transcript live while a turn runs.
 * A session opens with `agent_entries`, messages go through `agent_prompt`
 * (or `agent_create` for the first one), `agent_cancel` stops a running turn
 * and `agent_archive` tidies the list. A worktree task's `agent_changes` lists
 * the files it changed and `agent_accept_changes` copies them into the local
 * checkout; context use comes from the task's `usage` field.
 *
 * Not ported yet, deliberately rather than faked: markdown and syntax
 * highlighting (transcript text renders plain), image attachments and image
 * previews, questions and permission prompts (`agent_respond`,
 * `agent_answer_question`), queued and steering messages, subagent
 * transcripts, forks and rollbacks, batch/parallel comparison, swarm
 * views, provider/model/mode pickers (`agent_create` runs with the configured
 * default provider and empty config), `!` shell commands, entry editing,
 * unread badges, recovery of interrupted turns, and the settings, MCP, skills,
 * memory and automations pages. The transcript is a flat list of texts, not a
 * scrolling editor: entry selection, links and diff previews are not built.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { call, invoke, invokeStream, status } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type AgentStatus = "starting" | "running" | "needsInput" | "ready" | "failed" | "limited" | "archived";
type Isolation = "worktree" | "local";

type AgentTask = {
  id: string;
  title: string;
  provider: string;
  model: string | null;
  status: AgentStatus;
  isolation: Isolation;
  branch: string | null;
  error: string | null;
  /** Context window use, when the agent reports it. */
  usage: { used: number; size: number } | null;
  unread?: boolean;
} & Record<string, unknown>;

/** One transcript entry, as `agent_entries` returns them. Only the kinds this view draws. */
type AgentEntry =
  | { type: "user"; text: string; steered?: boolean }
  | { type: "agent"; text: string }
  | { type: "thought"; text: string }
  | {
      type: "tool";
      title: string;
      kind: string;
      status: "pending" | "running" | "completed" | "failed";
      output: string | null;
    }
  | { type: "question"; title: string }
  | { type: "plan"; items: { content: string; status: string }[] }
  | { type: "subagent"; title: string | null };

type AgentChange = { relPath: string; kind: string; added: number; removed: number };

type AgentEvent =
  | { type: "task"; task: AgentTask }
  | { type: "removed"; id: string }
  | { type: "truncated"; task: string; length: number }
  | { type: "entry"; task: string; subagent: string | null; index: number; entry: AgentEntry }
  | { type: "append"; task: string; subagent: string | null; index: number; from: number; text: string }
  | { type: "toolOutput"; task: string; subagent: string | null; index: number; from: number; text: string };

const tasks = signal<readonly AgentTask[]>([]);
const entries = signal<readonly AgentEntry[]>([]);
const selectedId = signal<string | null>(null);
const draft = signal("");
const failure = signal("");
const changes = signal<readonly AgentChange[]>([]);
const providers = signal<readonly { id: string; name: string; installed: boolean }[]>([]);

/** Appends to a transcript entry's text in place, as `append` events do. */
function applyAppend(event: Extract<AgentEvent, { type: "append" | "toolOutput" }>) {
  const list = entries();
  const at = event.index;
  if (at < 0 || at >= list.length) return;
  const entry = list[at];
  const next = [...list];
  if (event.type === "append") {
    if (entry.type === "agent" || entry.type === "thought" || entry.type === "user") {
      next[at] = { ...entry, text: entry.text.slice(0, event.from) + event.text } as AgentEntry;
      entries.set(next);
    }
  } else if (entry.type === "tool") {
    next[at] = { ...entry, output: ((entry.output ?? "") + event.text).slice(-2000) };
    entries.set(next);
  }
}

function upsert(task: AgentTask) {
  const list = tasks();
  const at = list.findIndex((t) => t.id === task.id);
  const next = at === -1 ? [...list, task] : list.map((t, i) => (i === at ? task : t));
  next.sort((a, b) => (a.status === "archived" ? 1 : 0) - (b.status === "archived" ? 1 : 0));
  tasks.set(next);
}

async function loadChanges(task: string) {
  changes.set([]);
  try {
    changes.set(await call(invoke<AgentChange[]>("agent_changes", { task, view: null })));
  } catch {
    // A local task has nothing to accept; changes stay empty rather than faked.
  }
}

async function openTask(task: string) {
  selectedId.set(task);
  entries.set([]);
  failure.set("");
  try {
    entries.set(await call(invoke<AgentEntry[]>("agent_entries", { task, subagent: null })));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
  const t = tasks().find((x) => x.id === task);
  if (t?.isolation === "worktree") void loadChanges(task);
  void call(invoke("agent_mark_read", { task })).catch(() => {});
}

async function send() {
  const text = draft().trim();
  if (!text) return;
  const open = selectedId();
  failure.set("");
  try {
    if (open) {
      await call(
        invoke("agent_prompt", {
          task: open,
          prompt: { text, files: [], images: [] },
          now: false,
        }),
      );
    } else {
      const provider = providers().find((p) => p.installed) ?? providers()[0];
      if (!provider) {
        failure.set("No agent provider is installed");
        return;
      }
      const task = await call(
        invoke<AgentTask>("agent_create", {
          request: {
            prompt: { text, files: [], images: [] },
            provider: provider.id,
            config: [],
            isolation: "local",
            base: null,
          },
        }),
      );
      upsert(task);
      void openTask(task.id);
    }
    draft.set("");
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function cancel() {
  const open = selectedId();
  if (!open) return;
  try {
    await call(invoke("agent_cancel", { task: open, subagent: null }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function archive() {
  const open = selectedId();
  if (!open) return;
  try {
    await call(invoke("agent_archive", { task: open }));
    selectedId.set(null);
    entries.set([]);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function accept() {
  const open = selectedId();
  if (!open) return;
  try {
    await call(invoke("agent_accept_changes", { task: open, paths: null }));
    void loadChanges(open);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** The reference's `statusLabel`, same words. */
function statusLabel(s: AgentStatus): string {
  switch (s) {
    case "starting":
      return "Starting";
    case "running":
      return "Running";
    case "needsInput":
      return "Needs input";
    case "ready":
      return "Ready";
    case "failed":
      return "Failed";
    case "limited":
      return "Usage limit";
    case "archived":
      return "Archived";
  }
}

function statusColor(s: AgentStatus): string {
  return s === "running"
    ? "text-accent"
    : s === "failed"
      ? "text-destructive"
      : s === "archived"
        ? "text-fg-muted"
        : "text-fg-secondary";
}

const selected = computed(() => tasks().find((t) => t.id === selectedId()) ?? null);

function TaskRow(props: { task: () => AgentTask }) {
  return (
    <View
      class={
        "flex-row items-center gap-2 rounded-sm px-2 hover:bg-bg-tree-hover " +
        (selectedId() === props.task().id ? "bg-bg-tree-selected" : "")
      }
      style={{ height: metrics.row }}
      onPress={() => void openTask(props.task().id)}
    >
      <Text
        class={"text-[10px] " + (props.task().status === "running" ? "text-accent" : "text-fg-muted")}
        style={{ height: 6, width: 6, borderRadius: 3, backgroundColor: "currentColor" }}
      />
      <Text class="flex-1 text-[12px] text-fg truncate">{props.task().title || "New task"}</Text>
      <Text class={"text-[10px] " + statusColor(props.task().status)}>{statusLabel(props.task().status)}</Text>
    </View>
  );
}

function EmptySessions() {
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">
        {providers().length ? "No agent sessions; send a message to start one" : "No agent provider is installed"}
      </Text>
    </View>
  );
}

function entryText(entry: AgentEntry): string {
  if (entry.type === "tool") return entry.title || entry.kind;
  if (entry.type === "plan") return entry.items.map((item) => `- ${item.content}`).join("\n");
  if (entry.type === "subagent") return entry.title ?? "Subagent";
  if (entry.type === "question") return entry.title;
  return entry.text;
}

function EntryView(props: { entry: () => AgentEntry }) {
  const text = () => entryText(props.entry());
  const tone = () => {
    const entry = props.entry();
    return entry.type === "user"
      ? "text-fg"
      : entry.type === "thought"
        ? "text-fg-muted"
        : entry.type === "tool" || entry.type === "question" || entry.type === "subagent"
          ? "text-fg-secondary"
          : "text-fg";
  };
  return (
    <View class="px-2 py-1">
      <Each of={text().split("\n")}>
        {(line: () => string) => <Text class={"text-[12px] " + tone()}>{line() || " "}</Text>}
      </Each>
      {(() => {
        const entry = props.entry();
        return entry.type === "tool" && entry.output ? (
          <Text class="text-[11px] text-fg-muted" style={{ fontFamily: "var(--font-mono)" }}>
            {entry.output}
          </Text>
        ) : null;
      })()}
    </View>
  );
}

function EmptyTranscript() {
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">
        {selected() ? "Nothing said yet" : "Pick a session, or send a message to start one"}
      </Text>
    </View>
  );
}

/** Context use as a percent of the window the agent reported. */
function usagePercent(task: AgentTask): number {
  const usage = task.usage;
  if (!usage || !usage.size) return 0;
  return Math.min(100, Math.round((usage.used / usage.size) * 100));
}

/** Reads the open task where it is drawn: a component body runs once, so a
 * captured task would freeze at whatever was open when it rendered. */
function SessionHeader(props: { task: () => AgentTask | null }) {
  const title = () => props.task()?.title || "New task";
  const status = () => props.task()?.status ?? "ready";
  return (
    <>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="flex-1 text-[11px] text-fg truncate">{title()}</Text>
        <Text class={"text-[10px] " + statusColor(status())}>{statusLabel(status())}</Text>
        <Text class="text-[10px] text-fg-secondary">{`${usagePercent(props.task()!)}% context`}</Text>
        <Button
          accessibilityLabel="Cancel agent"
          onPress={() => void cancel()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-danger">Cancel</Text>
        </Button>
        <Button
          accessibilityLabel="Archive session"
          onPress={() => void archive()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg-secondary">Archive</Text>
        </Button>
      </View>
      <If when={changes().length > 0}>
        <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
          <Text class="flex-1 text-[11px] text-fg-secondary truncate">
            {`${changes().length} changed ${changes().length === 1 ? "file" : "files"}`}
          </Text>
          <Button
            accessibilityLabel="Accept changes"
            onPress={() => void accept()}
            class="px-2 py-1 rounded-md bg-accent"
          >
            <Text class="text-[11px] text-fg-on-accent">Accept</Text>
          </Button>
        </View>
      </If>
    </>
  );
}

let subscribed = false;

async function subscribe() {
  if (subscribed) return;
  subscribed = true;
  try {
    const list = await call(invoke<{ id: string; name: string; installed: boolean }[]>("agent_providers"));
    providers.set(list);
  } catch {
    // The list stays empty; the composer reports it instead of guessing a provider.
  }
  const result = await invokeStream<AgentTask[]>("agent_subscribe", { subscriber: "main" }, "onEvent", (raw) => {
    const event = raw as AgentEvent;
    if (event.type === "task") {
      upsert(event.task);
      return;
    }
    if (event.type === "removed") {
      if (selectedId() === event.id) {
        selectedId.set(null);
        entries.set([]);
      }
      tasks.update((list) => list.filter((t) => t.id !== event.id));
      return;
    }
    const open = selectedId();
    if (!open || event.task !== open) return;
    if (event.type === "truncated") {
      entries.update((list) => list.slice(0, event.length));
    } else if (event.type === "entry") {
      entries.update((list) => {
        const next = [...list];
        const at = event.index;
        while (next.length < at) next.push({ type: "agent", text: "" });
        if (at < next.length) next[at] = event.entry;
        else next.push(event.entry);
        return next;
      });
    } else if (event.type === "append" || event.type === "toolOutput") {
      applyAppend(event);
    }
  });
  if (result.status === "error") {
    // A failed or dropped subscription must be retryable: the stream dies with
    // the socket, and one error here used to disable the panel for the session.
    subscribed = false;
    failure.set(result.error.message);
    return;
  }
  tasks.set(result.data);
}

function AgentsPanel() {
  // The panel mounts before the socket is up; the `status` read re-runs this
  // effect once `connect()` finishes, and `subscribed` keeps it to one call.
  effect(() => {
    if (status() !== "connected") return;
    void subscribe();
    // The subscription outlives a channel: the backend keeps the sink until it is
    // unsubscribed, so leaving the window must release it or events keep arriving
    // for the rest of the session.
    return () => {
      subscribed = false;
      void call(invoke("agent_unsubscribe", { subscriber: "main" })).catch(() => {});
    };
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] text-fg-secondary truncate">
          {tasks().length ? `${tasks().length} sessions` : "No sessions"}
        </Text>
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive truncate">{failure()}</Text>
        </View>
      </If>
      <View class="flex-row" style={{ height: "40%" }}>
        <List
          class="flex-1"
          each={tasks()}
          keyExtractor={(t) => t.id}
          estimatedItemSize={metrics.row}
          empty={<EmptySessions />}
          accessibilityLabel="Agent sessions"
        >
          {(t) => <TaskRow task={t} />}
        </List>
      </View>
      <View class="flex-1 flex-col">
        <If when={!!selected()}>
          <SessionHeader task={selected} />
        </If>
        <List
          class="flex-1"
          each={entries()}
          keyExtractor={(entry, i) => `${i}:${entry.type}`}
          estimatedItemSize={metrics.row}
          empty={<EmptyTranscript />}
          accessibilityLabel="Agent transcript"
        >
          {(entry) => <EntryView entry={entry} />}
        </List>
        <View class="flex-row items-center gap-2 px-2 py-2 border-t border-border">
          <Input
            value={draft()}
            placeholder={selected() ? "Message the agent" : "Start a new session"}
            onChange={(e) => draft.set(e.value)}
            onSubmit={() => void send()}
            class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
          />
          <Button accessibilityLabel="Send message" onPress={() => void send()} class="px-2 py-1 rounded-md bg-accent">
            <Text class="text-[11px] text-fg-on-accent">Send</Text>
          </Button>
        </View>
      </View>
    </View>
  );
}

export const panel: Panel = {
  id: "agents",
  render: () => <AgentsPanel />,
};
