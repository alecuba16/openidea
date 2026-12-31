/**
 * The Data Source dialog (IDEA's Data Sources and Drivers page), ported from
 * the reference's `SourceDialog.tsx` reduced to what this shell's wire runs:
 * `db_save_sources` saves, `db_test` runs Test Connection, `db_set_password`
 * keeps the password when Save password is on, `db_test_tunnel` checks the
 * SSH tunnel alone, `db_set_ssh_secret` keeps its password / passphrase and
 * `db_trust_ssh_host` records a rejected host key.
 *
 * Kept from the reference: the 760-wide tabbed dialog (`width={760}`,
 * `SourceDialog.tsx:2623`) with tabs General / Options / SSH/SSL / Schemas /
 * Advanced in its order and wording (`SourceDialog.tsx:1267-1273`, where the
 * reference omits SSH/SSL for SQLite and Snowflake, and Schemas for SQLite,
 * because those drivers have nothing for the tab to do), the fields of the
 * General tab this port can honour, Test Connection in the footer's start
 * (`footerStart`, `SourceDialog.tsx:2624-2628`) with Cancel and OK at the
 * end, and the default name rule (the file's base for SQLite,
 * `<database or user>@<host>` for the rest).
 *
 * Each tab holds what the wire carries (`crates/ide-db/src/source.rs`
 * `DataSource`): Options edits `options` (Read-only `readOnly`, Transaction
 * control `options.transaction`, Startup script `options.startupScript`),
 * SSH/SSL the tunnel of `ssh` plus `ssl` / `sslCaFile` / `sslCertFile` /
 * `sslKeyFile`, Schemas the schema patterns of `introspection`, Advanced
 * the driver properties of `properties` (the reference's `PROPERTIES`
 * names, `SourceDialog.tsx:141-193`). Left out, named as such: the JDBC
 * profile picker, Snowflake warehouse / role / key-pair fields, DuckLake
 * and external tunnels, colours and comments, keep-alive and
 * auto-disconnect timers, the Load Names from Server button.
 *
 * Mount next to the other dialogs (`App.tsx`); `db.newDataSource` opens it
 * empty and the tree's Properties opens it on a source.
 */
import { computed, signal, Text, View, type JSX } from "nsh";
import { Button, Checkbox, Dialog, Input, Select, Tab, Tabs } from "nsh/base";
import { centreLeft } from "./dialogPlacement";
import { bindDialogEscape } from "./dialogEscape";
import { call, invoke } from "../platform/ipc";
import { refresh as refreshSources, type DataSource, type Driver } from "../panels/database";

/** The vendors the New menu offers, as the reference's `VENDORS` rows this port's wire can drive. */
const VENDORS: Array<{ id: string; label: string; driver: Driver; port: number | null }> = [
  { id: "sqlite", label: "SQLite", driver: "sqlite", port: null },
  { id: "postgres", label: "PostgreSQL", driver: "postgres", port: 5432 },
  { id: "mysql", label: "MySQL", driver: "mysql", port: 3306 },
  { id: "mariadb", label: "MariaDB", driver: "mysql", port: 3306 },
  { id: "sqlServer", label: "Microsoft SQL Server", driver: "sqlServer", port: 1433 },
  { id: "clickhouse", label: "ClickHouse", driver: "clickhouse", port: 8123 },
  { id: "oracle", label: "Oracle", driver: "oracle", port: 1521 },
  { id: "snowflake", label: "Snowflake", driver: "snowflake", port: 443 },
];

/** A new source's id, as the reference's `newSourceId` (model.ts:355-359). */
function newSourceId(): string {
  const rnd =
    typeof crypto !== "undefined" && "randomUUID" in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random()}`;
  return rnd.replace(/[^a-zA-Z0-9-]/g, "").slice(0, 36);
}

/** The reference's `PROPERTIES` names by driver (`SourceDialog.tsx:141-193`), for the drivers this port offers. */
const PROPERTY_NAMES: Partial<Record<Driver, string[]>> = {
  postgres: [
    "statement_timeout",
    "lock_timeout",
    "idle_in_transaction_session_timeout",
    "search_path",
    "work_mem",
    "application_name",
    "connect_timeout",
  ],
  mysql: ["sql_mode", "max_execution_time", "wait_timeout", "charset", "collation", "connect_timeout"],
  sqlite: ["foreign_keys", "busy_timeout", "cache_size", "journal_mode", "synchronous"],
  sqlServer: ["connect_timeout"],
  clickhouse: ["max_execution_time", "max_threads", "connect_timeout", "http_read_timeout"],
  oracle: ["NLS_DATE_FORMAT", "NLS_TIMESTAMP_FORMAT", "NLS_LANGUAGE", "connect_timeout"],
};

/** The wire's `DbSsh` (crates/ide-db/src/source.rs): what the SSH/SSL tab edits. */
type SshDraft = {
  enabled: boolean;
  host: string;
  port: number | null;
  user: string;
  auth: "openSsh" | "password" | "keyPair";
  keyFile: string;
  saveSecret: boolean;
};

/** The wire's `DbOptions` (crates/ide-db/src/source.rs): what the Options tab edits. */
type OptionsDraft = {
  transaction: "auto" | "manual";
  startupScript: string;
};

/** One driver property of the wire's `properties` (`DbProperty`). */
type Property = { name: string; value: string };

/** What the form edits: the wire's `DataSource` fields this dialog touches. */
export type SourceDraft = {
  id: string;
  name: string;
  driver: Driver;
  vendor: string;
  host: string;
  port: number | null;
  database: string;
  user: string;
  file: string | null;
  savePassword: boolean;
  readOnly: boolean;
  ssh: SshDraft | null;
  ssl: "disable" | "prefer" | "require" | "verifyCa" | "verifyFull";
  sslCaFile: string;
  sslCertFile: string;
  sslKeyFile: string;
  options: OptionsDraft;
  allSchemas: boolean;
  schemas: string[];
  properties: Property[];
};

const vendorOf = (id: string) => VENDORS.find((v) => v.id === id) ?? VENDORS[0]!;

const blankSsh = (): SshDraft => ({
  enabled: false,
  host: "",
  port: null,
  user: "",
  auth: "openSsh",
  keyFile: "",
  saveSecret: false,
});

/** The fields a new data source of type `v` starts with, as `vendorPreset`. */
function preset(id: string): SourceDraft {
  const v = vendorOf(id);
  const draft: SourceDraft = {
    id: "",
    name: "",
    driver: v.driver,
    vendor: v.id === v.driver ? "" : v.id,
    host: v.driver === "snowflake" ? "" : "localhost",
    port: v.port,
    database: "",
    user: "",
    file: null,
    savePassword: false,
    readOnly: false,
    ssh: null,
    ssl: "prefer",
    sslCaFile: "",
    sslCertFile: "",
    sslKeyFile: "",
    options: { transaction: "auto", startupScript: "" },
    allSchemas: true,
    schemas: [],
    properties: [],
  };
  if (v.id === "postgres") draft.database = "postgres";
  if (v.driver === "clickhouse") {
    draft.user = "default";
    draft.database = "default";
  }
  return draft;
}

/** `fileSourceName`: the file's base without its extension. */
const fileSourceName = (file: string) => {
  const base = file.split(/[\\/]/).pop() ?? file;
  return base.replace(/\.[^.]+$/, "") || base;
};

/** The default name, as `SourceDialog.tsx:679-687`. */
const defaultName = (d: SourceDraft): string =>
  d.name.trim() ||
  (d.driver === "sqlite" ? fileSourceName(d.file ?? "") : `${d.database || d.user || "db"}@${d.host || "localhost"}`);

const parsePort = (v: string) => {
  const n = parseInt(v, 10);
  return Number.isFinite(n) && n > 0 && n < 65536 ? n : null;
};

/** Whether the form can save, as the reference's `valid` for the fields kept here. */
const valid = (d: SourceDraft): boolean =>
  d.driver === "sqlite"
    ? !!d.file?.trim()
    : !!d.host.trim() && (!d.ssh?.enabled || (!!d.ssh.host.trim() && !!(d.ssh.port ?? 22)));

const open = signal(false);
const draft = signal<SourceDraft>(preset("postgres"));
/** The password field; null keeps whatever `db_set_password` stored before. */
const password = signal<string | null>(null);
/** The SSH password / passphrase; null keeps what `db_set_ssh_secret` stored before. */
const sshSecret = signal<string | null>(null);
const testing = signal(false);
const testingTunnel = signal(false);
const saving = signal(false);
const testResult = signal<{ ok: boolean; text: string; trust?: boolean } | null>(null);
const tab = signal<"general" | "options" | "ssh" | "schemas" | "advanced">("general");

/** The tabs of the current driver, as the reference's own rule (`SourceDialog.tsx:1267-1273`). */
const TABS: Array<{ id: "general" | "options" | "ssh" | "schemas" | "advanced"; label: string }> = [
  { id: "general", label: "General" },
  { id: "options", label: "Options" },
  { id: "ssh", label: "SSH/SSL" },
  { id: "schemas", label: "Schemas" },
  { id: "advanced", label: "Advanced" },
];

const tabsOf = (driver: Driver) =>
  driver === "sqlite"
    ? TABS.filter((t) => t.id !== "ssh" && t.id !== "schemas")
    : driver === "snowflake"
      ? TABS.filter((t) => t.id !== "ssh")
      : TABS;

/** `New Data Source`: the Tools menu and the tree's New submenu open this. */
export function openNewDataSourceDialog() {
  // The reference's `initialSource` defaults a new source to PostgreSQL (SourceDialog.tsx:322).
  draft.set(preset("postgres"));
  password.set(null);
  sshSecret.set(null);
  testResult.set(null);
  tab.set("general");
  open.set(true);
}

/** `Properties`: the tree's source context menu opens this on a source. */
export function openDataSourceDialog(source: DataSource) {
  const v = source.vendor && VENDORS.some((x) => x.id === source.vendor) ? source.vendor : source.driver;
  const wire = source as Record<string, unknown>;
  const ssh = (wire.ssh as Partial<SshDraft> | null | undefined) ?? null;
  const options = (wire.options as Partial<OptionsDraft> | undefined) ?? {};
  const ssl = (wire.ssl as SourceDraft["ssl"] | undefined) ?? "prefer";
  draft.set({
    id: source.id,
    name: source.name,
    driver: source.driver,
    vendor: v,
    host: source.host ?? "localhost",
    port: source.port ?? vendorOf(v).port,
    database: source.database,
    user: source.user ?? "",
    file: source.file,
    savePassword: !!source.savePassword,
    readOnly: !!(wire.readOnly as boolean | undefined),
    ssh: ssh ? { ...blankSsh(), ...ssh } : null,
    ssl,
    sslCaFile: (wire.sslCaFile as string | undefined) ?? "",
    sslCertFile: (wire.sslCertFile as string | undefined) ?? "",
    sslKeyFile: (wire.sslKeyFile as string | undefined) ?? "",
    options: {
      transaction: options.transaction === "manual" ? "manual" : "auto",
      startupScript: options.startupScript ?? "",
    },
    allSchemas: source.introspection?.allSchemas !== false,
    schemas: source.introspection?.schemas ?? [],
    properties: ((wire.properties as Property[] | undefined) ?? []).map((p) => ({ name: p.name, value: p.value })),
  });
  password.set(null);
  sshSecret.set(null);
  testResult.set(null);
  tab.set("general");
  open.set(true);
}

const busy = () => testing() || testingTunnel() || saving();

// Escape: the default keymap binds the key to `toolwindow.focusEditor`, so
// the dialog holds it itself while it is open (dialogEscape.ts says why).
// A test or save in flight keeps the dialog open, as its own close guard does.
bindDialogEscape(
  () => open(),
  () => {
    if (!busy()) open.set(false);
  },
);

/** Test Connection, as the reference's `runTest` (`SourceDialog.tsx:1174-1195`). */
async function runTest(tunnel = false) {
  const d = draft();
  if (busy() || !valid(d)) return;
  if (tunnel) testingTunnel.set(true);
  else testing.set(true);
  testResult.set(null);
  try {
    const source = toSource(d);
    if (tunnel) {
      const route = await call(invoke<string>("db_test_tunnel", { source, sshSecret: sshSecret() }));
      testResult.set({ ok: true, text: `SSH tunnel works: ${route}` });
    } else {
      const version = await call(
        invoke<string>("db_test", {
          source,
          password: password(),
          sshSecret: d.ssh?.enabled ? sshSecret() : null,
        }),
      );
      testResult.set({ ok: true, text: `Succeeded: ${version}` });
    }
  } catch (e) {
    const text = e instanceof Error ? e.message : String(e);
    testResult.set({ ok: false, text, trust: !tunnel && text.includes("Unknown SSH host key") });
  } finally {
    testing.set(false);
    testingTunnel.set(false);
  }
}

/** `Trust Host and Retry`, as the reference's `trustAndRetry` over `db_trust_ssh_host`. */
async function trustAndRetry() {
  const d = draft();
  if (busy()) return;
  try {
    await call(invoke("db_trust_ssh_host", { id: d.id || newSourceId() }));
    await runTest(false);
  } catch (e) {
    testResult.set({ ok: false, text: e instanceof Error ? e.message : String(e) });
  }
}

/** What the wire sends: the fields the saved file keeps, `DataSource_Serialize`. */
function toSource(d: SourceDraft) {
  const v = vendorOf(d.vendor);
  // A new source gets its id here, as the reference's `blank` does (SourceDialog.tsx:295).
  const id = d.id || newSourceId();
  const source: Record<string, unknown> = {
    id,
    name: defaultName(d),
    driver: d.driver,
    host: d.host,
    port: d.port,
    database: d.database,
    user: d.user,
    file: d.driver === "sqlite" ? d.file : null,
    savePassword: d.savePassword,
    vendor: d.vendor,
    readOnly: d.readOnly,
    ssl: d.driver === "sqlite" ? "disable" : d.ssl,
    sslCaFile: d.sslCaFile,
    sslCertFile: d.sslCertFile,
    sslKeyFile: d.sslKeyFile,
    ssh: d.ssh,
    options: { transaction: d.options.transaction, startupScript: d.options.startupScript },
    introspection: { allSchemas: d.allSchemas, schemas: d.schemas },
    properties: d.properties.filter((p) => p.name.trim()),
  };
  if (v.id === "postgres" && !d.database) source.database = "postgres";
  return source as DataSource;
}

/** OK: saves, as `saveSource` does (`db_save_sources`, then `db_set_password`). */
async function save() {
  if (busy() || !valid(draft())) return;
  saving.set(true);
  testResult.set(null);
  try {
    const source = toSource(draft());
    const sources = await call(invoke<DataSource[]>("db_sources"));
    const next = sources.some((s) => s.id === source.id)
      ? sources.map((s) => (s.id === source.id ? { ...s, ...source } : s))
      : [...sources, source];
    await call(invoke("db_save_sources", { sources: next }));
    if (password() !== null)
      await call(invoke("db_set_password", { id: source.id, password: password(), save: draft().savePassword }));
    const current = draft();
    const sshOn = !!current.ssh?.enabled && current.ssh?.auth !== "openSsh";
    if (sshOn && sshSecret() !== null && current.ssh)
      await call(invoke("db_set_ssh_secret", { id: source.id, secret: sshSecret(), save: current.ssh.saveSecret }));
    open.set(false);
    await refreshSources();
  } catch (e) {
    testResult.set({ ok: false, text: e instanceof Error ? e.message : String(e) });
  } finally {
    saving.set(false);
  }
}

function Row(props: { label: string; children: JSX.Element }) {
  return (
    <View class="gap-0.5">
      <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
      {props.children}
    </View>
  );
}

// `h-7` is the reference's --h-field (28, metrics.ts): the port's Input
// draws at its text's height (17) unless the call site states one.
const field = "bg-bg-field border border-border rounded-md px-2 py-1 h-7 text-[12px] text-fg";
const narrow = field + " w-[110px]";

function Section(props: { title: string }) {
  return <Text class="text-[11px] font-semibold text-fg pt-1">{props.title}</Text>;
}

function Hint(props: { children: string }) {
  return <Text class="text-[11px] text-fg-secondary">{props.children}</Text>;
}

/** One line of a checkbox with its label, as the reference's `Checkbox` rows. */
function Check(props: { label: string; checked: boolean; disabled?: boolean; onChange: (checked: boolean) => void }) {
  return (
    <View class="flex-row items-center gap-2">
      <Checkbox
        checked={props.checked}
        disabled={props.disabled || busy()}
        class="h-4 w-4"
        accessibilityLabel={props.label}
        onChange={(e: { checked: boolean }) => props.onChange(e.checked)}
      />
      <Text class="text-[11px] text-fg">{props.label}</Text>
    </View>
  );
}

function GeneralTab() {
  const d = () => draft();
  const sqlite = () => d().driver === "sqlite";
  const set = (patch: Partial<SourceDraft>) => draft.set({ ...d(), ...patch });
  return (
    <View class="gap-2">
      <Row label="Data source type:">
        <Select
          value={d().vendor}
          items={VENDORS.map((v) => ({ value: v.id, title: v.label }))}
          accessibilityLabel="Data source type"
          class={field}
          onChange={(e: { value: string | null }) => {
            if (!e.value) return;
            const next = preset(e.value);
            draft.set({ ...next, id: d().id, name: d().name });
          }}
        />
      </Row>
      <Row label="Name:">
        <Input
          value={d().name}
          accessibilityLabel="Name"
          placeholder={defaultName(d())}
          disabled={busy()}
          class={field}
          onChange={(e: { value: string }) => set({ name: e.value })}
        />
      </Row>
      <If when={sqlite()}>
        <Row label="File:">
          <Input
            value={d().file ?? ""}
            accessibilityLabel="File"
            placeholder="path/to/database.db (absolute or project-relative)"
            disabled={busy()}
            class={field}
            onChange={(e: { value: string }) => set({ file: e.value || null })}
          />
        </Row>
      </If>
      <If when={!sqlite()}>
        <View class="flex-row gap-2">
          <View class="flex-1 gap-0.5">
            <Text class="text-[11px] text-fg-secondary">Host:</Text>
            <Input
              value={d().host}
              accessibilityLabel="Host"
              disabled={busy()}
              class={field}
              onChange={(e: { value: string }) => set({ host: e.value })}
            />
          </View>
          <View class="gap-0.5" style={{ width: 90 }}>
            <Text class="text-[11px] text-fg-secondary">Port:</Text>
            <Input
              value={d().port === null ? "" : String(d().port)}
              accessibilityLabel="Port"
              disabled={busy()}
              class={field}
              onChange={(e: { value: string }) => set({ port: parsePort(e.value) })}
            />
          </View>
        </View>
        <Row label="User:">
          <Input
            value={d().user}
            accessibilityLabel="User"
            disabled={busy()}
            class={field}
            onChange={(e: { value: string }) => set({ user: e.value })}
          />
        </Row>
        <Row label="Password:">
          <Input
            value={password() ?? ""}
            accessibilityLabel="Password"
            disabled={busy()}
            class={field}
            onChange={(e: { value: string }) => password.set(e.value)}
          />
        </Row>
        <Check label="Save password" checked={d().savePassword} onChange={(savePassword) => set({ savePassword })} />
        <Row label="Database:">
          <Input
            value={d().database}
            accessibilityLabel="Database"
            disabled={busy()}
            class={field}
            onChange={(e: { value: string }) => set({ database: e.value })}
          />
        </Row>
      </If>
    </View>
  );
}

function OptionsTab() {
  const d = () => draft();
  const set = (patch: Partial<SourceDraft>) => draft.set({ ...d(), ...patch });
  return (
    <View class="gap-2">
      <Section title="Connection" />
      <Check label="Read-only" checked={d().readOnly} onChange={(readOnly) => set({ readOnly })} />
      <Row label="Transaction control:">
        <Select
          value={d().options.transaction}
          items={[
            { value: "auto", title: "Auto" },
            { value: "manual", title: "Manual" },
          ]}
          accessibilityLabel="Transaction control"
          class={narrow}
          onChange={(e: { value: string | null }) => {
            if (e.value === "auto" || e.value === "manual") set({ options: { ...d().options, transaction: e.value } });
          }}
        />
      </Row>
      <Row label="Startup script:">
        <Input
          value={d().options.startupScript}
          accessibilityLabel="Startup script"
          placeholder="SET statement_timeout = '30s';"
          disabled={busy()}
          class={field}
          onChange={(e: { value: string }) => set({ options: { ...d().options, startupScript: e.value } })}
        />
      </Row>
      <Hint>Runs on every new connection, before any other statement.</Hint>
    </View>
  );
}

function SshSslTab() {
  const d = () => draft();
  const sqlite = () => d().driver === "sqlite";
  const ssh = () => d().ssh ?? blankSsh();
  const setSsh = (patch: Partial<SshDraft>) => draft.set({ ...d(), ssh: { ...ssh(), ...patch } });
  const authLabel = () => (ssh().auth === "password" ? "Password:" : "Passphrase:");
  return (
    <View class="gap-2">
      <If when={!sqlite()}>
        <Check label="Use SSH tunnel" checked={ssh().enabled} onChange={(enabled) => setSsh({ enabled })} />
        <View class="flex-row gap-2">
          <View class="flex-1 gap-0.5">
            <Text class="text-[11px] text-fg-secondary">Host:</Text>
            <Input
              value={ssh().host}
              accessibilityLabel="SSH host"
              placeholder="bastion.example.com"
              disabled={!ssh().enabled || busy()}
              class={field}
              onChange={(e: { value: string }) => setSsh({ host: e.value })}
            />
          </View>
          <View class="gap-0.5" style={{ width: 90 }}>
            <Text class="text-[11px] text-fg-secondary">Port:</Text>
            <Input
              value={ssh().port === null ? "" : String(ssh().port)}
              accessibilityLabel="SSH port"
              placeholder="22"
              disabled={!ssh().enabled || busy()}
              class={field}
              onChange={(e: { value: string }) => setSsh({ port: parsePort(e.value) })}
            />
          </View>
        </View>
        <Row label="User:">
          <Input
            value={ssh().user}
            accessibilityLabel="SSH user"
            disabled={!ssh().enabled || busy()}
            class={field}
            onChange={(e: { value: string }) => setSsh({ user: e.value })}
          />
        </Row>
        <Row label="Authentication:">
          <Select
            value={ssh().auth}
            items={[
              { value: "openSsh", title: "OpenSSH config and authentication agent" },
              { value: "password", title: "Password" },
              { value: "keyPair", title: "Key pair" },
            ]}
            accessibilityLabel="SSH authentication type"
            disabled={!ssh().enabled || busy()}
            class={field}
            onChange={(e: { value: string | null }) => {
              if (e.value === "openSsh" || e.value === "password" || e.value === "keyPair") setSsh({ auth: e.value });
            }}
          />
        </Row>
        <If when={ssh().auth === "keyPair"}>
          <Row label="Private key:">
            <Input
              value={ssh().keyFile}
              accessibilityLabel="Private key"
              placeholder="~/.ssh/id_ed25519"
              disabled={!ssh().enabled || busy()}
              class={field}
              onChange={(e: { value: string }) => setSsh({ keyFile: e.value })}
            />
          </Row>
        </If>
        <If when={ssh().auth !== "openSsh"}>
          <Row label={authLabel()}>
            <Input
              value={sshSecret() ?? ""}
              accessibilityLabel={authLabel()}
              disabled={!ssh().enabled || busy()}
              class={field}
              onChange={(e: { value: string }) => sshSecret.set(e.value)}
            />
          </Row>
          <Check label="Save password" checked={ssh().saveSecret} onChange={(saveSecret) => setSsh({ saveSecret })} />
        </If>
        <View class="flex-row items-center gap-2">
          <Button
            accessibilityLabel="Test SSH Tunnel"
            disabled={busy() || !ssh().enabled || !ssh().host.trim()}
            onPress={() => void runTest(true)}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">{testingTunnel() ? "Testing…" : "Test SSH Tunnel"}</Text>
          </Button>
          <Hint>Logs in to the SSH host and checks that it reaches the database host and port.</Hint>
        </View>
      </If>
      <Section title="SSL" />
      <Row label="Mode:">
        <Select
          value={d().ssl}
          items={[
            { value: "disable", title: "Disable" },
            { value: "prefer", title: "Prefer" },
            { value: "require", title: "Require" },
            { value: "verifyCa", title: "Verify CA" },
            { value: "verifyFull", title: "Verify Full" },
          ]}
          accessibilityLabel="SSL mode"
          disabled={busy()}
          class={narrow}
          onChange={(e: { value: string | null }) => {
            const modes = ["disable", "prefer", "require", "verifyCa", "verifyFull"];
            if (e.value && modes.includes(e.value)) draft.set({ ...d(), ssl: e.value as SourceDraft["ssl"] });
          }}
        />
      </Row>
      <Row label="CA file:">
        <Input
          value={d().sslCaFile}
          accessibilityLabel="CA file"
          placeholder="System roots when empty"
          disabled={busy()}
          class={field}
          onChange={(e: { value: string }) => draft.set({ ...d(), sslCaFile: e.value })}
        />
      </Row>
      <Row label="Client certificate file:">
        <Input
          value={d().sslCertFile}
          accessibilityLabel="Client certificate file"
          disabled={busy()}
          class={field}
          onChange={(e: { value: string }) => draft.set({ ...d(), sslCertFile: e.value })}
        />
      </Row>
      <Row label="Client key file:">
        <Input
          value={d().sslKeyFile}
          accessibilityLabel="Client key file"
          disabled={busy()}
          class={field}
          onChange={(e: { value: string }) => draft.set({ ...d(), sslKeyFile: e.value })}
        />
      </Row>
    </View>
  );
}

function SchemasTab() {
  const d = () => draft();
  const pattern = signal("");
  const setSchemas = (schemas: string[]) => draft.set({ ...d(), schemas });
  return (
    <View class="gap-2">
      <Check
        label="All schemas"
        checked={d().allSchemas}
        onChange={(allSchemas) => draft.set({ ...d(), allSchemas })}
      />
      <If when={!d().allSchemas}>
        <View class="gap-1">
          <Each of={d().schemas}>
            {(name) => (
              <Check
                label={name()}
                checked={true}
                onChange={(on) => {
                  const rest = d().schemas.filter((s) => s !== name());
                  if (!on) setSchemas(rest);
                }}
              />
            )}
          </Each>
        </View>
        <View class="flex-row gap-2">
          <Input
            value={pattern()}
            accessibilityLabel="Add schemas pattern"
            placeholder="Name or pattern, e.g. app_*"
            disabled={busy()}
            class={field + " flex-1"}
            onChange={(e: { value: string }) => pattern.set(e.value)}
          />
          <Button
            accessibilityLabel="Add Pattern"
            disabled={!pattern().trim() || busy()}
            onPress={() => {
              const p = pattern().trim();
              if (p && !d().schemas.includes(p)) setSchemas([...d().schemas, p]);
              pattern.set("");
            }}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Add Pattern</Text>
          </Button>
        </View>
      </If>
      <Hint>The Database tree shows only the checked names and patterns (* and ?).</Hint>
    </View>
  );
}

function AdvancedTab() {
  const d = () => draft();
  const set = (patch: Partial<SourceDraft>) => draft.set({ ...d(), ...patch });
  const setProperty = (i: number, patch: Partial<Property>) =>
    set({ properties: d().properties.map((p, j) => (j === i ? { ...p, ...patch } : p)) });
  return (
    <View class="gap-2">
      <View class="flex-row gap-2">
        <Text class="flex-1 text-[11px] font-semibold text-fg-secondary">Name</Text>
        <Text class="flex-1 text-[11px] font-semibold text-fg-secondary">Value</Text>
      </View>
      <Each of={d().properties} key="index">
        {(p, i) => (
          <View class="flex-row gap-2">
            <Input
              value={p().name}
              accessibilityLabel="Property name"
              placeholder="<user defined>"
              disabled={busy()}
              class={field + " flex-1"}
              onChange={(e: { value: string }) => setProperty(i(), { name: e.value })}
            />
            <Input
              value={p().value}
              accessibilityLabel="Property value"
              placeholder="<value>"
              disabled={busy()}
              class={field + " flex-1"}
              onChange={(e: { value: string }) => setProperty(i(), { value: e.value })}
            />
            <Button
              accessibilityLabel={`Remove property ${i() + 1}`}
              disabled={busy()}
              onPress={() => set({ properties: d().properties.filter((_, j) => j !== i()) })}
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg-secondary">Remove</Text>
            </Button>
          </View>
        )}
      </Each>
      <View class="flex-row">
        <Button
          accessibilityLabel="Add Property"
          disabled={busy()}
          onPress={() => set({ properties: [...d().properties, { name: "", value: "" }] })}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">Add Property</Text>
        </Button>
      </View>
      <Hint>
        {PROPERTY_NAMES[d().driver]
          ? `Suggested: ${PROPERTY_NAMES[d().driver]!.join(", ")}.`
          : "Driver properties passed to the database when connecting."}
      </Hint>
    </View>
  );
}

function Body() {
  const d = () => draft();
  const test = () => testResult();
  const tabs = () => tabsOf(d().driver);
  const shown = () => (tabs().some((t) => t.id === tab()) ? tab() : "general");
  const testDisabled = () => busy() || !valid(d());
  return (
    <View class="gap-2 p-3" style={{ width: 760 }}>
      <Text class="text-[13px] font-semibold text-fg">{d().id ? `Data Source: ${d().name}` : "New Data Source"}</Text>
      <Tabs orientation="horizontal" accessibilityLabel="Data source settings">
        <View class="flex-row items-center gap-1">
          <Each of={tabs()} key={(t) => t.id}>
            {(t) => (
              <Tab selected={t().id === shown()} onPress={() => tab.set(t().id)} accessibilityLabel={t().label}>
                <Text
                  class={`px-2 py-1 rounded-md text-[11px] ${
                    t().id === shown() ? "bg-bg-selected text-fg" : "text-fg-secondary hover:bg-bg-hover"
                  }`}
                >
                  {t().label}
                </Text>
              </Tab>
            )}
          </Each>
        </View>
      </Tabs>
      <View class="pt-1" style={{ minHeight: 140 }}>
        <If when={shown() === "general"}>
          <GeneralTab />
        </If>
        <If when={shown() === "options"}>
          <OptionsTab />
        </If>
        <If when={shown() === "ssh"}>
          <SshSslTab />
        </If>
        <If when={shown() === "schemas"}>
          <SchemasTab />
        </If>
        <If when={shown() === "advanced"}>
          <AdvancedTab />
        </If>
      </View>
      <If when={!!test()}>
        <View class="flex-row items-center gap-2">
          <Text class={"text-[11px] " + (test()!.ok ? "text-fg-secondary" : "text-destructive")}>{test()!.text}</Text>
          <If when={!!test()!.trust}>
            <Button
              accessibilityLabel="Trust Host and Retry"
              disabled={busy()}
              onPress={() => void trustAndRetry()}
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg">Trust Host and Retry</Text>
            </Button>
          </If>
        </View>
      </If>
      <View class="flex-row gap-2 justify-end">
        <Button
          accessibilityLabel="Test Connection"
          disabled={testDisabled()}
          onPress={() => void runTest()}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">{testing() ? "Testing…" : "Test Connection"}</Text>
        </Button>
        <View class="flex-1" />
        <Button
          accessibilityLabel="Cancel"
          disabled={busy()}
          onPress={() => open.set(false)}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">Cancel</Text>
        </Button>
        <Button
          accessibilityLabel="OK"
          disabled={testDisabled()}
          onPress={() => void save()}
          class="px-2 py-1 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">{saving() ? "Saving…" : "OK"}</Text>
        </Button>
      </View>
    </View>
  );
}

export function DataSourceDialogs() {
  const shown = computed(() => open());
  return (
    <Dialog
      open={shown()}
      onOpenChange={(e: { open: boolean }) => {
        if (!e.open && !busy()) open.set(false);
      }}
      accessibilityLabel="Data source"
      class="bg-popover rounded-md border border-border"
      style={centreLeft(760)}
    >
      <Body />
    </Dialog>
  );
}
