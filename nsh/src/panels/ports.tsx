/**
 * The Ports tool window: ports of an SSH host, forwarded by the server and
 * served to this client through its `/api/port/<port>/` proxy. A served client
 * has no remote session of its own, so unlike the reference's
 * `PortsView.tsx` the panel picks the SSH configuration itself
 * (`Tools › SSH Configurations`, read through `settings_get`) and forwards from
 * wherever `openidea-server` runs. `open in browser` opens the proxy URL of
 * the page's own origin: the server streams it to the tunnel.
 *
 * The forwarded ports are remembered per SSH configuration, as the reference
 * remembers them per host and folder (`savedPorts`,
 * `src/features/remote-dev/ports.ts:13-51`, its key the session's
 * `config:root`): a served client has no session, so the configuration stands
 * for it, and the ports are re-forwarded through `ports_forward` when the
 * panel opens, as the reference's `restorePorts` re-forwards them on
 * reconnect (ports.ts:95-104). nsh's `Storage` is the same persistent
 * key-value store the reference's `localStorage` is. Not ported, deliberately
 * rather than faked: the dev-container `forwardPorts` of the reference, which
 * belongs to its own container sessions.
 */
import { cleanup, Clipboard, computed, effect, List, openUrl, signal, Storage, Text, View } from "nsh";
import { Button, Input, Select } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

/** A forwarded port, as the wire carries it (`ports_forwarded`, camelCase). */
type ForwardedPort = { config: string; remotePort: number; localPort: number };

type SshConfiguration = { id: string; name: string; host: string };

type Settings = { ssh: { configs: SshConfiguration[] } | undefined };

/** The reference's own key prefix (`SAVED_KEY`, ports.ts:13), the configuration standing for its `config:root`. */
const SAVED_KEY = "openidea.remote.ports:";

/** The ports remembered for `config`, as the reference's `savedPorts` reads them (ports.ts:29-38). */
async function savedPorts(config: string): Promise<number[]> {
  if (!config) return [];
  try {
    const raw = await Storage.getItem(SAVED_KEY + config);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((p): p is number => Number.isInteger(p) && p > 0 && p < 65536) : [];
  } catch {
    return [];
  }
}

/**
 * Remembers the ports the configuration itself forwards, as the reference's
 * `save` does (ports.ts:40-51): every port of this config, an empty list
 * removing the entry.
 */
async function rememberPorts(config: string, ports: readonly ForwardedPort[]): Promise<void> {
  if (!config) return;
  const own = ports.filter((p) => p.config === config).map((p) => p.remotePort);
  try {
    if (own.length) await Storage.setItem(SAVED_KEY + config, JSON.stringify(own));
    else await Storage.removeItem(SAVED_KEY + config);
  } catch {
    /* storage unavailable; this session still forwards */
  }
}

const configs = signal<readonly SshConfiguration[]>([]);
const configId = signal("");
const ports = signal<readonly ForwardedPort[]>([]);
const input = signal("");
const forwarding = signal(false);
const failure = signal("");
/** Bumped when the panel goes away, so a late answer writes nothing. */
let seq = 0;

/** A port number typed by the user, or null when it is not one. */
function parsePort(text: string): number | null {
  const t = text.trim();
  if (!/^\d+$/.test(t)) return null;
  const n = Number(t);
  return n >= 1 && n <= 65535 ? n : null;
}

const port = computed(() => parsePort(input()));
const invalid = computed(() => input().trim() !== "" && port() === null);

/** The names of the configs the rows may cite, so a row says which host it forwards. */
const nameOf = computed(() => {
  const map = new Map<string, string>();
  for (const c of configs()) map.set(c.id, c.name || c.id);
  return (id: string) => map.get(id) ?? id;
});

const showConfig = computed(() => new Set(ports().map((p) => p.config)).size > 1);

/**
 * Where the browser reaches a forwarded port: the server proxies
 * `/api/port/<remote_port>/<rest>` to the tunnel, so the URL is the page's own
 * origin, not a fixed host. Same discovery as `platform/ipc`'s `webOrigin`:
 * the app runs in a sandboxed iframe whose `location` is opaque, and
 * `document.baseURI` still names the server.
 */
function proxyUrl(remotePort: number): string {
  const doc = (globalThis as { document?: { baseURI?: string } }).document;
  const origin = doc?.baseURI ? new URL(doc.baseURI).origin : "";
  return `${origin}/api/port/${String(remotePort)}/`;
}

async function refresh(remember = false): Promise<void> {
  const mine = seq;
  try {
    const list = await call(invoke<ForwardedPort[]>("ports_forwarded", {}));
    if (mine === seq) ports.set(list);
    if (remember) await rememberPorts(configId(), list);
  } catch (e) {
    if (mine === seq) failure.set(e instanceof Error ? e.message : String(e));
  }
}

async function forward(): Promise<void> {
  const remote = port();
  if (remote === null || forwarding()) return;
  forwarding.set(true);
  failure.set("");
  try {
    await call(invoke<ForwardedPort>("ports_forward", { config: configId(), remotePort: remote }));
    input.set("");
    await refresh(true);
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    forwarding.set(false);
  }
}

async function stop(remotePort: number): Promise<void> {
  const mine = seq;
  failure.set("");
  try {
    await call(invoke<null>("ports_stop", { remotePort }));
    if (mine === seq) await refresh(true);
  } catch (e) {
    if (mine === seq) failure.set(e instanceof Error ? e.message : String(e));
  }
}

function openInBrowser(p: ForwardedPort): void {
  const url = proxyUrl(p.remotePort);
  // A refused open (the `openUrl` capability, no browser target) is worth
  // saying out loud: the row otherwise looks inert.
  openUrl(url).catch((e) => {
    notify({ kind: "error", text: `Cannot open ${url}: ${e instanceof Error ? e.message : String(e)}` });
  });
}

function RowView(props: { p: ForwardedPort }) {
  const p = props.p;
  const addr = `localhost:${String(p.localPort)}`;
  return (
    <View class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover" style={{ height: metrics.row }}>
      <Text
        class="text-[13px] text-fg shrink-0"
        style={{ fontFamily: "var(--font-mono)" }}
      >{`${String(p.remotePort)} → ${addr}`}</Text>
      <If when={showConfig()}>
        <Text class="flex-1 text-[13px] text-fg-muted truncate">{nameOf()(p.config)}</Text>
      </If>
      <View class="flex-row items-center gap-1">
        <Button
          accessibilityLabel={`Open localhost:${String(p.localPort)} in Browser`}
          onPress={() => openInBrowser(p)}
          class="rounded-md px-2 py-0.5 bg-bg-control"
        >
          <Text class="text-[13px] text-fg">Open</Text>
        </Button>
        <Button
          accessibilityLabel={`Copy localhost:${String(p.localPort)}`}
          onPress={() => {
            void Clipboard.writeText(addr);
          }}
          class="rounded-md px-2 py-0.5 bg-bg-control"
        >
          <Text class="text-[13px] text-fg">Copy</Text>
        </Button>
        <Button
          accessibilityLabel={`Stop Forwarding Port ${String(p.remotePort)}`}
          onPress={() => void stop(p.remotePort)}
          class="rounded-md px-2 py-0.5 bg-bg-control"
        >
          <Text class="text-[13px] text-fg">Stop</Text>
        </Button>
      </View>
    </View>
  );
}

function EmptyView() {
  return (
    <View class="flex-1 items-center justify-center px-3" accessibilityLabel="No forwarded ports">
      <Text class="text-[13px] text-fg-muted">No forwarded ports</Text>
      <Text class="text-[13px] text-fg-muted text-center">
        Forward a port of the SSH host to reach it from this machine, e.g. a web server in a browser.
      </Text>
    </View>
  );
}

function PortsPanel() {
  effect(() => {
    const mine = seq;
    void (async () => {
      try {
        const settings = await call(invoke<Settings>("settings_get"));
        const list = settings.ssh?.configs ?? [];
        if (mine !== seq) return;
        configs.set(list);
        if (!list.some((c) => c.id === configId())) configId.set(list[0]?.id ?? "");
        await refresh();
        // The ports remembered for this configuration are forwarded again, as
        // the reference's `restorePorts` re-forwards its saved list on
        // reconnect (ports.ts:95-104); a port the server already forwards
        // just answers with the tunnel it has.
        const config = configId();
        for (const port of await savedPorts(config)) {
          if (mine !== seq) return;
          await call(invoke<ForwardedPort>("ports_forward", { config, remotePort: port })).catch(() => null);
        }
        if (mine === seq) await refresh();
      } catch (e) {
        if (mine === seq) failure.set(e instanceof Error ? e.message : String(e));
      }
    })();
    cleanup(() => {
      seq++;
    });
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2 py-1">
        <Select
          items={configs().map((c) => ({ title: c.name || c.id, value: c.id }))}
          value={configId() || null}
          placeholder={configs().length > 0 ? "SSH configuration" : "No SSH configuration"}
          onChange={(e) => {
            configId.set(String(e.value));
            // Switching the host refreshes and re-remembers under it, as the
            // reference's session key moves with the host it watches.
            void refresh(true);
          }}
          disabled={configs().length === 0}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1"
          accessibilityLabel="SSH configuration"
        />
      </View>
      <View class="flex-row items-center gap-2 px-2 pb-1">
        <Input
          value={input()}
          placeholder="Remote port, e.g. 3000"
          keyboardType="numeric"
          accessibilityLabel="Remote port"
          class={
            "flex-1 bg-bg-field border rounded-md px-2 py-1 text-[12px] text-fg " +
            (invalid() ? "border-danger" : "border-border")
          }
          onChange={(e) => input.set(e.value)}
          onSubmit={() => void forward()}
        />
        <Button
          accessibilityLabel="Forward Port"
          disabled={port() === null || forwarding() || !configId()}
          onPress={() => void forward()}
          class="rounded-md bg-accent px-3 py-1"
        >
          <Text class="text-[12px] text-fg-on-accent">{forwarding() ? "Forwarding…" : "Forward Port"}</Text>
        </Button>
      </View>
      <If when={!!failure()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        each={ports()}
        keyExtractor={(p) => `${p.config}:${String(p.remotePort)}`}
        estimatedItemSize={metrics.row}
        class="flex-1"
        contentClass="py-1"
        accessibilityLabel="Forwarded ports"
        empty={<EmptyView />}
      >
        {(p) => <RowView p={p()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "remote.ports",
  render: () => <PortsPanel />,
};
