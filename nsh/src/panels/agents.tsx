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
 * A permission request arrives as a `permission` entry and is answered through
 * `agent_respond(task, permission, option)` with the option ids the request
 * carries, `null` cancelling it. Requests that ask questions, a form or a URL
 * open answer in a pinned card above the composer, like the reference: the
 * questions one with `agent_respond` and a JSON of answers, the form the same
 * way, the URL with `accept`/`decline` after `openUrl`; an asynchronous
 * `question` entry answers with `agent_answer_question`. Nothing is invented:
 * the backend's own option ids and reply words (`accept`, `decline`) are what
 * goes back. A session that asks is never left silent: the pending request is
 * pinned until answered, and every button reports a failure inline.
 *
 * Agent and thought entries render through `TextView`'s markdown, with its
 * `streaming` option: the primitive is built for AI replies, so no parser is
 * hand-rolled here.
 * The session list is a real tree, as the reference's status-grouped task
 * list: `GROUPS` in its attention order, `Archived` collapsed at first.
 * Still not ported, deliberately rather than faked: image attachments and
 * image previews, queued and steering messages, subagent transcripts, forks
 * and rollbacks, batch/parallel comparison, swarm views, mode and thought
 * pickers, `!` shell commands, entry editing, unread badges, recovery of
 * interrupted turns, and the settings, MCP, skills, memory and automations
 * pages. Pinned and user-made groups have no command on this wire (the
 * desktop keeps them in its own organize store). The transcript is a flat list
 * of blocks, not a scrolling editor:
 * entry selection, links and diff previews are not built.
 */
import { computed, effect, openUrl, signal, List, Text, View } from "nsh";
import { Button, Checkbox, Input, Radio, TextView, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, status } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { pickOne } from "../ui/pickOne";
import {
  answersComplete,
  asksInCard,
  commandPrefix,
  formComplete,
  formReply,
  modelConfig,
  modelOptionOf,
  permissionDetails,
  permissionOption,
  permissionResult,
  questionReply,
  type AgentStatus,
  type AgentTask,
  type ConfigOption,
  type FormField,
  type PermissionEntry,
  type QuestionDraft,
  type QuestionEntry,
} from "./agentsModel";
import { buildSessionTree } from "./agentsTree";
import type { Panel } from "./types";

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
  | { type: "plan"; items: { content: string; status: string }[] }
  | { type: "subagent"; title: string | null }
  | { type: "message"; incoming: boolean; text: string }
  | { type: "error"; message: string; warning?: boolean }
  | (PermissionEntry | QuestionEntry);

type AgentChange = { relPath: string; kind: string; added: number; removed: number };

type Provider = { id: string; name: string; installed: boolean; config: ConfigOption[] };
export type AgentProvider = Provider;

/** What `agent_refresh_models` returns and `modelCatalog` events carry. */
type ModelCatalog = { provider: string; config: ConfigOption[]; refreshing: boolean; error: string | null };

const catalogs = signal<Record<string, ModelCatalog>>({});

type AgentEvent =
  | { type: "task"; task: AgentTask }
  | { type: "removed"; id: string }
  | { type: "truncated"; task: string; length: number }
  | { type: "entry"; task: string; subagent: string | null; index: number; entry: AgentEntry }
  | { type: "append"; task: string; subagent: string | null; index: number; from: number; text: string }
  | { type: "toolOutput"; task: string; subagent: string | null; index: number; from: number; text: string }
  | { type: "modelCatalog"; catalog: ModelCatalog }
  | { type: "providers" };

const tasks = signal<readonly AgentTask[]>([]);
const entries = signal<readonly AgentEntry[]>([]);
const selectedId = signal<string | null>(null);
const draft = signal("");
const failure = signal("");
const changes = signal<readonly AgentChange[]>([]);
const providers = signal<readonly Provider[]>([]);
/** The provider and model the next session starts with, picked through `pickOne`. */
const newProviderId = signal<string | null>(null);
const newModel = signal<string | null>(null);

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

/** The config a new session starts with: the picked provider's options, the picked model in the model option's place. */
function createConfig(provider: Provider): { id: string; value: string }[] {
  return modelConfig(providerConfig(provider.id), newModel());
}

/** Answers a permission request; `option: null` cancels it. */
async function respond(task: string, permission: number, option: string | null) {
  try {
    await call(invoke("agent_respond", { task, permission, option }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Answers an asynchronous question with the JSON of its answers, or skips it. */
async function answerQuestion(task: string, question: string, answer: string | null) {
  try {
    await call(invoke("agent_answer_question", { task, question, answer }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function send() {
  const text = draft().trim();
  if (!text) return;
  await startTask(text);
}

/**
 * Starts a new session on `text` with the picked provider and model, focusing it
 * when it lands. Shared by the Agents panel's composer and the New Task page
 * (`src/ui/newTaskPage.tsx`), so both start a session the same way.
 */
export async function startTask(text: string): Promise<void> {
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
      const chosenId = newProviderId() ?? providers().find((p) => p.installed)?.id;
      const provider = providers().find((p) => p.id === chosenId);
      if (!provider) {
        failure.set("No agent provider is installed");
        return;
      }
      const task = await call(
        invoke<AgentTask>("agent_create", {
          request: {
            prompt: { text, files: [], images: [] },
            provider: provider.id,
            config: createConfig(provider),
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

/**
 * The session list as the reference's task tree (`buildSessionTree`), with
 * `Archived` collapsed by default as the reference's
 * `useState(() => new Set(["g:archived"]))` has it.
 */
const treeItems = computed((): TreeItem[] => buildSessionTree(tasks()));

/** The group keys the user collapsed; every other group starts open. */
const collapsedGroups = signal<ReadonlySet<string>>(new Set(["g:archived"]));
const expandedIds = computed(() =>
  treeItems()
    .map((g) => g.id)
    .filter((id) => !collapsedGroups().has(id)),
);

function variantClass(variant: "primary" | "secondary" | "ghost"): string {
  return variant === "primary"
    ? "bg-accent text-fg-on-accent"
    : variant === "ghost"
      ? "bg-bg-control text-fg-secondary"
      : "bg-bg-control text-fg";
}

/** The provider's own display name, as the reference's `providerName` reads it. */
function providerName(id: string): string {
  const provider = providers().find((p) => p.id === id);
  return provider?.name || id;
}

/** A provider's model options: the refreshed catalog's if the backend sent one, else its snapshot's. */
function providerConfig(id: string): ConfigOption[] {
  return catalogs()[id]?.config ?? providers().find((p) => p.id === id)?.config ?? [];
}

/** The catalog for `provider`, refreshed first like the reference does before a picker opens. */
async function refreshedCatalog(provider: string): Promise<ModelCatalog | null> {
  const cached = catalogs()[provider];
  if (cached && !cached.refreshing && !cached.error) return cached;
  try {
    const catalog = await call(invoke<ModelCatalog>("agent_refresh_models", { provider, force: false, model: null }));
    catalogs.update((all) => ({ ...all, [provider]: catalog }));
    return catalog;
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    return cached ?? null;
  }
}

/** Asks for the provider the next session runs on, among the installed ones. */
async function pickProvider() {
  const installed = providers().filter((p) => p.installed);
  if (!installed.length) {
    failure.set("No agent provider is installed");
    return;
  }
  const picked = await pickOne<string>({
    title: "Start with which agent?",
    items: installed.map((p) => ({ key: p.id, label: p.name, detail: p.id, value: p.id })),
    empty: "No agent provider is installed",
  });
  if (picked) {
    newProviderId.set(picked);
    // Each provider offers its own models; a stale pick must not leak into it.
    newModel.set(null);
  }
}

/** Asks for the model the next session runs on, from the chosen provider's refreshed options. */
async function pickNewModel() {
  const providerId = newProviderId() ?? providers().find((q) => q.installed)?.id;
  if (!providerId) {
    failure.set("No agent provider is installed");
    return;
  }
  const catalog = await refreshedCatalog(providerId);
  const option = catalog ? modelOptionOf(catalog.config) : null;
  if (!option) {
    failure.set("This agent does not report models");
    return;
  }
  const picked = await pickOne<string>({
    title: "Start on which model?",
    items: option.values.map((v) => ({ key: v.value, label: v.name, detail: v.value, value: v.value })),
    empty: "No models reported",
  });
  newModel.set(picked);
}

/** Asks for the open session's next model and applies it through `agent_set_config`. */
async function pickSessionModel(task: AgentTask) {
  const option = modelOptionOf(task.config);
  if (!option) {
    failure.set("This agent does not report models");
    return;
  }
  const picked = await pickOne<string>({
    title: "Switch to which model?",
    items: option.values.map((v) => ({ key: v.value, label: v.name, detail: v.value, value: v.value })),
    empty: "No models reported",
  });
  if (!picked) return;
  try {
    await call(invoke("agent_set_config", { task: task.id, option: option.id, value: picked }));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function reloadProviders() {
  try {
    providers.set(await call(invoke<Provider[]>("agent_providers")));
  } catch {
    // The list stays as it is; the composer reports an empty one instead of guessing.
  }
}

function TaskRow(props: { task: () => AgentTask }) {
  return (
    <View
      class={
        "flex-row items-center gap-2 rounded-sm px-1 flex-1 hover:bg-bg-tree-hover " +
        (selectedId() === props.task().id ? "bg-bg-tree-selected" : "")
      }
      style={{ height: metrics.row }}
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

/** A group header of the session tree, as the reference's `GroupRow` reads: its label and its count. */
function GroupRow(props: { label: string; count: number }) {
  return (
    <>
      <Text class="text-[12px] font-medium text-fg">{props.label}</Text>
      <Text class="text-[11px] text-fg-secondary">{String(props.count)}</Text>
    </>
  );
}

/** The row of the session tree: a group header, or a session of the group it sits under. */
function SessionRow(props: { row: TreeEntry }) {
  const group = () => treeItems().find((g) => g.id === props.row.id);
  const task = () => tasks().find((t) => t.id === props.row.id);
  const chevronOpen = () => expandedIds().includes(props.row.id);
  return (
    <View class="flex-row items-center gap-2" style={{ paddingLeft: 4 + 12 * props.row.depth, height: metrics.row }}>
      <If when={!!group()}>
        <Text class={"text-[10px] text-fg-icon" + (chevronOpen() ? " rotate-90" : "")}>›</Text>
        <GroupRow label={group()!.label} count={(group()!.children ?? []).length} />
      </If>
      <If when={task()}>{(t) => <TaskRow task={t} />}</If>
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
  if (entry.type === "permission") return entry.title;
  if (entry.type === "error") return entry.message;
  return entry.text;
}

function entryTone(entry: AgentEntry): string {
  if (entry.type === "user") return "text-fg";
  if (entry.type === "thought") return "text-fg-muted";
  if (entry.type === "error") return entry.warning ? "text-fg-muted" : "text-destructive";
  if (entry.type === "tool" || entry.type === "subagent" || entry.type === "question" || entry.type === "permission")
    return "text-fg-secondary";
  return "text-fg";
}

function EntryView(props: { entry: () => AgentEntry }) {
  const entry = () => props.entry();
  const tone = () => entryTone(entry());
  const markdown = () => {
    const e = entry();
    return e.type === "agent" || e.type === "thought" || e.type === "error";
  };
  return (
    <View class="px-2 py-1">
      <If when={markdown()}>
        {/* `streaming`: the text is still arriving while the turn runs. */}
        <TextView
          markdown={entryText(entry())}
          options={{ streaming: true }}
          class="text-[12px]"
          classes={{ root: tone() }}
        />
      </If>
      <If when={!markdown()}>
        <Each of={entryText(entry()).split("\n")}>
          {(line: () => string) => <Text class={"text-[12px] " + tone()}>{line() || " "}</Text>}
        </Each>
      </If>
      {(() => {
        const e = entry();
        // A settled request records what was chosen, in the request's own words.
        if (e.type !== "permission") return null;
        const result = permissionResult(e);
        return result.label ? <Text class="text-[11px] text-fg-muted">{result.label}</Text> : null;
      })()}
      {(() => {
        const e = entry();
        return e.type === "tool" && e.output ? (
          <Text class="text-[11px] text-fg-muted" style={{ fontFamily: "var(--font-mono)" }}>
            {e.output}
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
  const model = () => props.task()?.model;
  return (
    <>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="flex-1 text-[11px] text-fg truncate">{title()}</Text>
        <Text class={"text-[10px] " + statusColor(status())}>{statusLabel(status())}</Text>
        <Text class="text-[10px] text-fg-secondary">{`${usagePercent(props.task()!)}% context`}</Text>
        <Button
          accessibilityLabel="Switch model"
          onPress={() => void pickSessionModel(props.task()!)}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg truncate" style={{ maxWidth: 120 }}>
            {model() ?? "Model"}
          </Text>
        </Button>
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

/** The pending permission of the open session, answered above the composer like the reference's `PendingPermission`. */
function PermissionCard(props: { task: () => AgentTask | null }) {
  const task = () => props.task();
  const pending = () => {
    const t = task();
    if (!t) return null;
    return entries().find((entry): entry is PermissionEntry => entry.type === "permission" && !entry.chosen) ?? null;
  };
  const entry = pending;
  if (!entry()) return null;
  return <PendingPermission task={task} entry={entry} />;
}

/** A permission request the agent waits on, drawn once an answer can be given. */
function PendingPermission(props: { task: () => AgentTask | null; entry: () => PermissionEntry | null }) {
  const entry = () => props.entry();
  const e = entry();
  const task = props.task();
  if (!e || !task) return null;
  const details = permissionDetails(e, providerName(task.provider));
  const card = asksInCard(e);
  // The card header shows the command's first word unless the questions name one.
  const header = e.questions.length && details.command ? commandPrefix(details.command) : null;
  return (
    <View
      class="flex-col gap-1 mx-2 my-1 px-2 py-2 rounded-md border border-border bg-bg-control"
      accessibilityLabel={details.title}
    >
      <View class="flex-row items-center gap-2">
        <Text class="text-[11px] text-fg truncate">{header ?? details.title}</Text>
      </View>
      {details.command ? (
        <Text class="text-[11px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
          {details.command}
        </Text>
      ) : (
        <Text class="text-[11px] text-fg-secondary">{details.detail}</Text>
      )}
      <If when={e.questions.length > 0}>
        <QuestionsCard task={task} entry={e} />
      </If>
      <If when={!e.questions.length && !!e.form}>
        <FormCard task={task} entry={e} />
      </If>
      <If when={!e.questions.length && !e.form && !!e.urlElicitation}>
        <UrlCard task={task} entry={e} />
      </If>
      <If when={!card}>
        <Each of={e.options}>
          {(option: () => PermissionEntry["options"][number]) => {
            const { label, variant } = permissionOption(option(), !!details.command);
            return (
              <Button
                accessibilityLabel={`Answer ${label}`}
                onPress={() => void respond(task.id, e.id, option().id)}
                class={"px-2 py-1 rounded-md " + variantClass(variant)}
              >
                <Text class="text-[11px]">{label}</Text>
              </Button>
            );
          }}
        </Each>
        <If when={!e.options.length}>
          {/* A request without options can still be cancelled, so the agent doesn't wait for an answer it can't get. */}
          <Button
            accessibilityLabel="Cancel permission request"
            onPress={() => void respond(task.id, e.id, null)}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg-secondary">Cancel</Text>
          </Button>
        </If>
      </If>
    </View>
  );
}

/** The questions of a permission request, or an asynchronous question entry: options to pick, text to type. */
function QuestionsCard(props: { task: AgentTask; entry: PermissionEntry | QuestionEntry }) {
  const questions = props.entry.questions;
  const busy = signal(false);
  const drafts = signal<QuestionDraft[]>(
    questions.map((question) => ({ picked: [], other: question.options.length ? null : "" })),
  );
  const complete = () => answersComplete(questions, drafts());
  // A question entry answers with `agent_answer_question`; a permission's questions are its reply.
  const send = async (reply: string | null) => {
    if (busy()) return;
    busy.set(true);
    if (props.entry.type === "question") await answerQuestion(props.task.id, props.entry.id, reply);
    else await respond(props.task.id, props.entry.id, reply);
    busy.set(false);
  };
  const submit = () => {
    if (!complete()) return;
    return send(questionReply(questions, drafts()));
  };
  const skip = () => send(props.entry.type === "question" ? null : "decline");
  return (
    <View class="flex-col gap-2" accessibilityLabel={props.entry.title}>
      <Each of={questions}>
        {(question: () => (typeof questions)[number], index: () => number) => (
          <View class="flex-col gap-1">
            <Text class="text-[11px] text-fg">{question().question}</Text>
            <Each of={question().options}>
              {(choice: () => (typeof questions)[number]["options"][number]) => {
                const q = question();
                const at = index();
                const picked = () => drafts()[at].picked.includes(choice().label);
                const toggle = (checked: boolean) => {
                  busy.set(false);
                  drafts.update((list) => {
                    const current = list[at] ?? { picked: [], other: null };
                    const pickedNow = checked
                      ? q.multiSelect
                        ? [...current.picked, choice().label]
                        : [choice().label]
                      : current.picked.filter((label) => label !== choice().label);
                    const next = [...list];
                    next[at] = { picked: pickedNow, other: q.multiSelect ? current.other : null };
                    return next;
                  });
                };
                return (
                  <Checkbox
                    checked={picked()}
                    accessibilityLabel={choice().label}
                    onChange={(e: { checked: boolean }) => toggle(e.checked)}
                    class="px-1"
                  />
                );
              }}
            </Each>
            {(() => {
              const q = question();
              const at = index();
              const current = drafts()[at];
              // No options offered: the answer is typed. "Other" is typed too, with picks beside it.
              const typing = !q.options.length || current.other !== null;
              return (
                <If when={typing}>
                  <Input
                    value={current.other ?? ""}
                    placeholder="Your answer"
                    accessibilityLabel={q.question}
                    onChange={(e: { value: string }) =>
                      drafts.update((list) => {
                        const next = [...list];
                        next[at] = { picked: list[at]?.picked ?? [], other: e.value };
                        return next;
                      })
                    }
                    onSubmit={() => void submit()}
                    class="bg-bg-field border border-border rounded-md px-2 py-1 text-[11px] text-fg"
                  />
                </If>
              );
            })()}
          </View>
        )}
      </Each>
      <View class="flex-row gap-2">
        <Button
          accessibilityLabel="Submit answers"
          disabled={busy() || !complete()}
          onPress={() => void submit()}
          class="px-2 py-1 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">Submit</Text>
        </Button>
        <Button
          accessibilityLabel={props.entry.type === "question" ? "Skip question" : "Decline request"}
          disabled={busy()}
          onPress={() => void skip()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg-secondary">{props.entry.type === "question" ? "Skip" : "Decline"}</Text>
        </Button>
      </View>
    </View>
  );
}

/** An ACP form elicitation: fields by their kind, answered as a JSON object. */
function FormCard(props: { task: AgentTask; entry: PermissionEntry }) {
  const fields = props.entry.form?.fields ?? [];
  const busy = signal(false);
  const values = signal<Record<string, string[]>>(
    Object.fromEntries(
      fields.map((field) => [
        field.name,
        field.kind === "boolean" ? [String(field.default?.[0] === "true")] : (field.default ?? []),
      ]),
    ),
  );
  const complete = () => formComplete(fields, values());
  const send = async (reply: string | null) => {
    if (busy()) return;
    busy.set(true);
    await respond(props.task.id, props.entry.id, reply);
    busy.set(false);
  };
  const set = (field: FormField, value: string[]) => {
    busy.set(false);
    values.update((current) => ({ ...current, [field.name]: value }));
  };
  return (
    <View class="flex-col gap-2" accessibilityLabel={props.entry.title}>
      <Each of={fields}>
        {(field: () => FormField) => {
          const f = field();
          const current = () => values()[f.name] ?? [];
          return (
            <View class="flex-col gap-1">
              <Text class="text-[11px] text-fg">{f.title}</Text>
              {(() => {
                if (f.kind === "boolean") {
                  return (
                    <Checkbox
                      checked={current()[0] === "true"}
                      accessibilityLabel={f.title}
                      onChange={(e: { checked: boolean }) => set(f, [String(e.checked)])}
                      class="px-1"
                    />
                  );
                }
                if (f.kind === "choice") {
                  return (
                    <Each of={f.options}>
                      {(choice: () => (typeof f.options)[number]) => {
                        const checked = () => current()[0] === choice().value;
                        return (
                          <Radio
                            checked={checked()}
                            accessibilityLabel={choice().label}
                            onChange={() => set(f, [choice().value])}
                            class="px-1"
                          />
                        );
                      }}
                    </Each>
                  );
                }
                if (f.kind === "choices") {
                  return (
                    <Each of={f.options}>
                      {(choice: () => (typeof f.options)[number]) => {
                        const checked = () => current().includes(choice().value);
                        return (
                          <Checkbox
                            checked={checked()}
                            accessibilityLabel={choice().label}
                            onChange={(e: { checked: boolean }) =>
                              set(
                                f,
                                e.checked
                                  ? [...current(), choice().value]
                                  : current().filter((value) => value !== choice().value),
                              )
                            }
                            class="px-1"
                          />
                        );
                      }}
                    </Each>
                  );
                }
                return (
                  <Input
                    value={current()[0] ?? ""}
                    placeholder={f.description || f.title}
                    accessibilityLabel={f.title}
                    onChange={(e: { value: string }) => set(f, [e.value])}
                    onSubmit={() => void send(formReply(values()))}
                    class="bg-bg-field border border-border rounded-md px-2 py-1 text-[11px] text-fg"
                  />
                );
              })()}
            </View>
          );
        }}
      </Each>
      <View class="flex-row gap-2">
        <Button
          accessibilityLabel="Submit form"
          disabled={busy() || !complete()}
          onPress={() => void send(formReply(values()))}
          class="px-2 py-1 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">Submit</Text>
        </Button>
        <Button
          accessibilityLabel="Decline form"
          disabled={busy()}
          onPress={() => void send("decline")}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg-secondary">Decline</Text>
        </Button>
        <Button
          accessibilityLabel="Cancel form"
          disabled={busy()}
          onPress={() => void send(null)}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg-secondary">Cancel</Text>
        </Button>
      </View>
    </View>
  );
}

/** A URL the agent asks the user to open out of band, accepted once it opens. */
function UrlCard(props: { task: AgentTask; entry: PermissionEntry }) {
  const url = props.entry.urlElicitation?.url ?? "";
  const busy = signal(false);
  const send = async (reply: string | null) => {
    if (busy()) return;
    busy.set(true);
    await respond(props.task.id, props.entry.id, reply);
    busy.set(false);
  };
  const accept = async () => {
    if (busy()) return;
    busy.set(true);
    try {
      const result = await openUrl(url);
      if (result.opened) await respond(props.task.id, props.entry.id, "accept");
    } catch (e) {
      failure.set(e instanceof Error ? e.message : String(e));
    }
    busy.set(false);
  };
  return (
    <View class="flex-col gap-1" accessibilityLabel={props.entry.title}>
      <Text class="text-[11px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
        {url}
      </Text>
      <View class="flex-row gap-2">
        <Button
          accessibilityLabel="Open link"
          disabled={busy()}
          onPress={() => void accept()}
          class="px-2 py-1 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">Open</Text>
        </Button>
        <Button
          accessibilityLabel="Decline link"
          disabled={busy()}
          onPress={() => void send("decline")}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg-secondary">Decline</Text>
        </Button>
        <Button
          accessibilityLabel="Cancel request"
          disabled={busy()}
          onPress={() => void send(null)}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg-secondary">Cancel</Text>
        </Button>
      </View>
    </View>
  );
}

/** An asynchronous question, answered without stopping the turn. */
function PendingQuestion(props: { task: () => AgentTask | null }) {
  const task = () => props.task();
  const entry = () => {
    const t = task();
    if (!t) return null;
    return entries().find((entry): entry is QuestionEntry => entry.type === "question" && !entry.chosen) ?? null;
  };
  const e = entry();
  if (!e || !task()) return null;
  return <QuestionsCard task={task()!} entry={e} />;
}

let subscribed = false;

async function subscribe() {
  if (subscribed) return;
  subscribed = true;
  try {
    const list = await call(invoke<Provider[]>("agent_providers"));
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
    if (event.type === "modelCatalog") {
      catalogs.update((all) => ({ ...all, [event.catalog.provider]: event.catalog }));
      return;
    }
    if (event.type === "providers") {
      void reloadProviders();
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
  const startHint = () => {
    const provider = providers().find((p) => p.id === (newProviderId() ?? providers().find((q) => q.installed)?.id));
    const model = newModel();
    if (provider && model) return `${provider.name} / ${model}`;
    if (provider) return provider.name;
    return selected() ? "" : "Start a new session";
  };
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
        <Tree
          class="flex-1"
          items={treeItems()}
          expanded={expandedIds()}
          selected={selectedId()}
          onSelectedChange={(e) => selectedId.set(e.selected)}
          onExpandedChange={(e) =>
            collapsedGroups.set(
              new Set(
                treeItems()
                  .map((g) => g.id)
                  .filter((id) => !e.expanded.includes(id)),
              ),
            )
          }
          onAction={(e) => {
            const task = tasks().find((t) => t.id === e.id);
            if (task) void openTask(task.id);
          }}
          renderItem={(row) => <SessionRow row={row} />}
          accessibilityLabel="Agent sessions"
          empty={<EmptySessions />}
        />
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
        <If when={!!selected()}>
          <PermissionCard task={selected} />
          <PendingQuestion task={selected} />
        </If>
        <View class="flex-row items-center gap-2 px-2 py-2 border-t border-border">
          <If when={!selected()}>
            <Button
              accessibilityLabel="Choose agent provider"
              onPress={() => void pickProvider()}
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg">{providers().length ? "Agent" : "No provider"}</Text>
            </Button>
            <Button
              accessibilityLabel="Choose model"
              onPress={() => void pickNewModel()}
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg">{newModel() ?? "Model"}</Text>
            </Button>
          </If>
          <Input
            value={draft()}
            placeholder={startHint()}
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

/**
 * The title bar's New Task entry reads and writes the same state the panel does:
 * the providers the next session can start on, and which one it will use.
 */
export const agentChoices = {
  providers,
  selected: newProviderId,
  /** The composer's text, shared with the New Task page's message box. */
  draft,
  setDraft(text: string) {
    draft.set(text);
  },
  /** The model the next session starts with, or null when the provider reports none. */
  model: newModel,
  /** Sets the provider the next session starts on, as the panel's own picker does. */
  choose(id: string) {
    newProviderId.set(id);
    // Each provider offers its own models; a stale pick must not leak into it.
    newModel.set(null);
  },
};

/**
 * Reads the providers once the socket is up, so the title bar's Choose Agent
 * menu is populated before the Agents panel has ever been opened.
 */
export function installAgentProviders(): void {
  effect(() => {
    if (status() !== "connected") return;
    void reloadProviders();
  });
}
