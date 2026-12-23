/**
 * The Endpoints tool window: send HTTP requests and read their responses,
 * over the same `.http` grammar the HTTP Client editor uses.
 *
 * The wire (`crates/ide-host/src/ops/http.rs` plus `web_server/commands.rs`,
 * which registers two more) carries requests as text, not files: there is no
 * `http_list_files` or `search_endpoints` on the web protocol, so this panel
 * does not list the project's `.http` files (the framework endpoints the
 * reference's Endpoints window shows live in `searchEndpoints`, a
 * workbench-contribution API this port has not built). Instead the request
 * text is typed here, and `http_requests` parses it into blocks as the
 * reference's gutter does.
 *
 * Ported: writing request text, parsing it into request blocks, picking one,
 * environments from `http_environments`, sending with `http_execute` and
 * cancelling with `cancel_request`, the response (status, headers, body,
 * timing, size) and its error states, history (`http_history`, replay,
 * `http_history_clear`) and the file's environments. Not ported, deliberately
 * rather than faked: the `.http` file list (no command lists files by
 * extension over this wire), framework endpoint rows (`searchEndpoints` is a
 * desktop-contribution API), per-variable navigation (`http_variable_definitions`
 * needs an editor surface), `run` expansion (`http_run_steps`), cURL
 * conversion (`http_curl`), environment file management
 * (`http_environment_file`), script results and redirects.
 */
import { effect, signal, Text, View } from "nsh";
import { Button, Input, Select } from "nsh/base";
import { call, invoke, nextRequestId, onEvent } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

/** One request of the text, as `http_requests` parses it (bindings.ts). */
type RequestBlock = {
  index: number;
  name: string | null;
  method: string;
  url: string;
  line: number;
};

/** `http_execute`'s answer, the fields this panel reads (bindings.ts). */
type HttpExchange = {
  entry: { id: string; method: string; url: string; status: number | null; error: string | null };
  request: { method: string; url: string };
  response: {
    status: number;
    statusText: string;
    headers: [string, string][];
    body: string | null;
    size: number | null;
    ttfbMs: number | null;
    totalMs: number | null;
    truncated: boolean;
  } | null;
};

/** One saved exchange, as `http_history` lists it (bindings.ts). */
type HistoryItem = { id: string; method: string; url: string; status: number | null; error: string | null };

const text = signal("GET https://example.com/\n");
const blocks = signal<readonly RequestBlock[]>([]);
const selectedIndex = signal(-1);
const environments = signal<readonly string[]>([]);
const env = signal("");
const exchange = signal<HttpExchange | null>(null);
const history = signal<readonly HistoryItem[]>([]);
const sending = signal(false);
const failure = signal("");

/** The request this panel may cancel; the backend keys cancellation by it. */
let request: number | null = null;
async function parse() {
  const result = await call(invoke<RequestBlock[]>("http_requests", { text: text() }));
  blocks.set(result);
  if (result.length === 0) selectedIndex.set(-1);
  else if (selectedIndex() < 0 || selectedIndex() >= result.length) selectedIndex.set(0);
}

async function loadEnvironments() {
  const result = await call(invoke<string[]>("http_environments", { path: null }));
  environments.set(result);
  if (!result.includes(env())) env.set(result[0] ?? "");
}

async function loadHistory() {
  history.set(await call(invoke<HistoryItem[]>("http_history")));
}

/** Where the selected request runs from; picking the row before writing text is a request of its own. */
function effectiveIndex(): number {
  return selectedIndex() >= 0 ? selectedIndex() : 0;
}

async function send() {
  if (sending()) return;
  if (blocks().length === 0) {
    failure.set("No request in the editor; write one first (GET https://…)");
    return;
  }
  if (request !== null) void invoke<null>("cancel_request", { id: request });
  const id = nextRequestId();
  request = id;
  sending.set(true);
  failure.set("");
  // `http_execute` takes no streaming argument; a plain `invoke` carries the
  // `RequestId`, so cancellation goes through `cancel_request` like any other.
  try {
    const result = await invoke<HttpExchange>("http_execute", {
      request: id,
      path: null,
      text: text(),
      index: effectiveIndex(),
      env: env() || null,
      env_path: null,
      overrides: [],
    });
    if (result.status === "error") {
      if (!cancelled(result.error.kind)) failure.set(result.error.message);
      exchange.set(null);
    } else {
      exchange.set(result.data);
    }
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) request = null;
    // Only the request that owns the flag may clear it: a Stop then Send
    // leaves the first one's finally running after the second started.
    if (request === null) sending.set(false);
    void loadHistory();
  }
}

/** The wire's own name for a cancelled request (`IdeError.kind`). */
function cancelled(kind: string): boolean {
  return kind === "cancelled" || kind === "Cancelled";
}

async function stop() {
  if (request === null) return;
  await invoke<null>("cancel_request", { id: request });
  request = null;
  sending.set(false);
}

async function replay(id: string) {
  try {
    exchange.set(await call(invoke<HttpExchange>("http_history_get", { id })));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function clearHistory() {
  try {
    await call(invoke<null>("http_history_clear"));
    history.set([]);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Status line of the shown exchange; `ok` colours it. */
function responseStatus(): { text: string; ok: boolean } {
  const e = exchange();
  if (!e) return { text: "", ok: true };
  const r = e.response;
  return r
    ? { text: `${String(r.status)} ${r.statusText}`.trim(), ok: true }
    : { text: e.entry.error ? "Request failed" : "No response", ok: false };
}

function requestLine(): string {
  const e = exchange();
  return e ? `${e.request.method} ${e.request.url}` : "";
}

function bytes(size: number | null): string {
  if (size === null) return "";
  return size >= 1024 ? `${(size / 1024).toFixed(1)} KB` : `${String(size)} B`;
}

function responseMeta(): string {
  const r = exchange()?.response;
  if (!r) return "";
  return `${bytes(r.size)}${r.truncated ? " (truncated)" : ""}${
    r.ttfbMs !== null ? ` · first byte ${String(r.ttfbMs)} ms` : ""
  }${r.totalMs !== null ? ` · total ${String(r.totalMs)} ms` : ""}`;
}

function responseHeaders(): string {
  const r = exchange()?.response;
  return r ? r.headers.map(([name, value]) => `${name}: ${value}`).join("  ") : "";
}

function responseBody(): string {
  return exchange()?.response?.body ?? "";
}

/** Reads `exchange` only inside JSX expressions: a signal read in the body of a
 * component runs once, so the pane would never appear after the first render. */
function ResponseView() {
  return (
    <If when={exchange()} else={null}>
      <View class="flex-1 border-t border-border px-2 py-1" accessibilityLabel="HTTP response">
        <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
          <Text
            class={responseStatus().ok ? "text-[12px] font-medium text-accent" : "text-[12px] font-medium text-danger"}
          >
            {responseStatus().text}
          </Text>
          <Text class="flex-1 truncate text-[11px] text-fg-secondary">{requestLine()}</Text>
        </View>
        <If when={!!exchange()?.response} else={null}>
          <View class="flex-1">
            <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
              <Text class="flex-1 truncate text-[11px] text-fg-secondary">{responseMeta()}</Text>
            </View>
            <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
              <Text class="flex-1 truncate text-[11px] text-fg-secondary">{responseHeaders()}</Text>
            </View>
            <Text class="flex-1 text-[11px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
              {responseBody()}
            </Text>
          </View>
        </If>
      </View>
    </If>
  );
}

function HistoryRow(props: { item: HistoryItem }) {
  return (
    <View
      class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 8 }}
      onPress={() => void replay(props.item.id)}
    >
      <Text
        class={props.item.error || props.item.status === null ? "text-[11px] text-danger" : "text-[11px] text-accent"}
        style={{ width: 34 }}
      >
        {props.item.status === null ? "err" : String(props.item.status)}
      </Text>
      <Text class="flex-1 text-[11px] text-fg truncate">{`${props.item.method} ${props.item.url}`}</Text>
    </View>
  );
}

function EndpointsPanel() {
  effect(() => {
    void parse();
  });
  effect(() => {
    void loadEnvironments();
    void loadHistory();
    return () => {
      if (request !== null) void invoke<null>("cancel_request", { id: request });
    };
  });
  effect(() => onEvent("httpEnvironmentChanged", () => void loadEnvironments()));
  return (
    <View class="flex-1">
      <View class="gap-2 px-2 py-1">
        <Input
          value={text()}
          multiline
          placeholder="GET https://example.com/"
          onChange={(e) => text.set(e.value)}
          accessibilityLabel="HTTP request text"
          class="bg-bg-field border border-border rounded-md px-2 py-1 text-[11px] text-fg"
          style={{ height: 88, fontFamily: "var(--font-mono)" }}
        />
        <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
          <Select
            items={blocks().map((b) => ({ title: `${b.method} ${b.name ?? b.url}`, value: String(b.index) }))}
            value={selectedIndex() >= 0 ? String(selectedIndex()) : ""}
            placeholder="Request"
            onChange={(e) => selectedIndex.set(Number(e.value))}
            disabled={blocks().length === 0}
            class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
          />
          <If when={environments().length > 0} else={null}>
            <Select
              items={environments().map((name) => ({ title: name, value: name }))}
              value={env()}
              placeholder="Environment"
              onChange={(e) => env.set(String(e.value))}
              class="bg-bg-field border border-border rounded-md px-2 py-1"
              style={{ width: 120 }}
            />
          </If>
          <If
            when={!sending()}
            else={
              <Button
                accessibilityLabel="Cancel request"
                onPress={() => void stop()}
                class="rounded-md bg-bg-control px-3 py-1"
              >
                <Text class="text-[12px] text-danger">Stop</Text>
              </Button>
            }
          >
            <Button
              accessibilityLabel="Send request"
              onPress={() => void send()}
              class="rounded-md bg-accent px-3 py-1"
            >
              <Text class="text-[12px] text-fg-on-accent">Send</Text>
            </Button>
          </If>
        </View>
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <ResponseView />
      <View class="border-t border-border px-2" style={{ maxHeight: 140 }}>
        <View class="flex-row items-center gap-2" style={{ height: metrics.row }}>
          <Text class="flex-1 text-[11px] text-fg-secondary">History</Text>
          <Button
            accessibilityLabel="Clear history"
            disabled={history().length === 0}
            onPress={() => void clearHistory()}
            class="rounded-md px-2 py-0.5 disabled:text-fg-secondary"
          >
            <Text class="text-[11px] text-fg-secondary">Clear</Text>
          </Button>
        </View>
        <Each of={history()} key={(h) => h.id}>
          {(item) => <HistoryRow item={item()} />}
        </Each>
      </View>
    </View>
  );
}

export const panel: Panel = {
  id: "endpoints",
  render: () => <EndpointsPanel />,
};
