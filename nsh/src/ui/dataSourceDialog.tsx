/**
 * The Data Source dialog (IDEA's Data Sources and Drivers page), ported from
 * the reference's `SourceDialog.tsx` reduced to what this shell's wire runs:
 * `db_save_sources` saves, `db_test` runs Test Connection, `db_set_password`
 * keeps the password when Save password is on.
 *
 * Kept from the reference: the title ("New Data Source" or "Data Source: <name>",
 * `SourceDialog.tsx:2322`), the fields of the General tab this port can honour
 * (Data source type as the vendors list, Name, File for SQLite, Host / Port /
 * User / Password / Database for the rest, `SourceDialog.tsx:1125-1600`), Test
 * Connection in the footer beside Cancel and OK (`SourceDialog.tsx:2324-2331`),
 * and the default name rule (`SourceDialog.tsx:679-687`: the file's base for
 * SQLite, `user@host` for the rest).
 *
 * Left out, named as such: the Options / SSH/SSL / Schemas / Advanced tabs and
 * the JDBC profile picker (the wire has `db_set_ssh_secret` and
 * `db_trust_ssh_host` but this port draws no SSH form), Snowflake warehouse /
 * role / key-pair fields, DuckLake and external tunnels, colours and comments.
 *
 * Mount next to the other dialogs (`App.tsx`); `db.newDataSource` opens it
 * empty and the tree's Properties opens it on a source.
 */
import { computed, signal, Text, View, type JSX } from "nsh";
import { Button, Checkbox, Dialog, Input, Select } from "nsh/base";
import { centreLeft } from "./dialogPlacement";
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
};

const vendorOf = (id: string) => VENDORS.find((v) => v.id === id) ?? VENDORS[0]!;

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

/** Whether the form can save, as the reference's `valid` for the fields kept here. */
const valid = (d: SourceDraft): boolean => (d.driver === "sqlite" ? !!d.file?.trim() : !!d.host.trim());

const open = signal(false);
const draft = signal<SourceDraft>(preset("sqlite"));
/** The password field; null keeps whatever `db_set_password` stored before. */
const password = signal<string | null>(null);
const testing = signal(false);
const saving = signal(false);
const testResult = signal<{ ok: boolean; text: string } | null>(null);

/** `New Data Source`: the Tools menu and the tree's New submenu open this. */
export function openNewDataSourceDialog() {
  draft.set(preset("sqlite"));
  password.set(null);
  testResult.set(null);
  open.set(true);
}

/** `Properties`: the tree's source context menu opens this on a source. */
export function openDataSourceDialog(source: DataSource) {
  const v = source.vendor && VENDORS.some((x) => x.id === source.vendor) ? source.vendor : source.driver;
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
  });
  password.set(null);
  testResult.set(null);
  open.set(true);
}

const busy = () => testing() || saving();

/** Test Connection, as the reference's `runTest` without the tunnel half. */
async function runTest() {
  if (busy() || !valid(draft())) return;
  testing.set(true);
  testResult.set(null);
  try {
    const version = await call(
      invoke<string>("db_test", {
        source: toSource(draft()),
        password: password(),
        sshSecret: null,
      }),
    );
    testResult.set({ ok: true, text: `Succeeded: ${version}` });
  } catch (e) {
    testResult.set({ ok: false, text: e instanceof Error ? e.message : String(e) });
  } finally {
    testing.set(false);
  }
}

/** What the wire sends: the fields the saved file keeps, `DataSource_Serialize`. */
function toSource(d: SourceDraft) {
  const v = vendorOf(d.vendor);
  // A new source gets its id here, as the reference's `blank` does (SourceDialog.tsx:280).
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

const field = "bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg";

function Body() {
  const d = () => draft();
  const sqlite = () => d().driver === "sqlite";
  const set = (patch: Partial<SourceDraft>) => draft.set({ ...d(), ...patch });
  const test = () => testResult();
  return (
    <View class="gap-2 p-3" style={{ width: 520 }}>
      <Text class="text-[13px] font-semibold text-fg">{d().id ? `Data Source: ${d().name}` : "New Data Source"}</Text>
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
              onChange={(e: { value: string }) => {
                const n = parseInt(e.value, 10);
                set({ port: n > 0 && n < 65536 ? n : null });
              }}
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
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={d().savePassword}
            class="h-4 w-4"
            accessibilityLabel="Save password"
            onChange={(e: { checked: boolean }) => {
              if (!busy()) set({ savePassword: e.checked });
            }}
          />
          <Text class="text-[11px] text-fg">Save password</Text>
        </View>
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
      <If when={!!test()}>
        <Text class={"text-[11px] " + (test()!.ok ? "text-fg-secondary" : "text-destructive")}>{test()!.text}</Text>
      </If>
      <View class="flex-row gap-2 justify-end">
        <Button
          accessibilityLabel="Test Connection"
          disabled={busy() || !valid(d())}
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
          disabled={busy() || !valid(d())}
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
      style={centreLeft(520)}
    >
      <Body />
    </Dialog>
  );
}
