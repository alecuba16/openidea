/**
 * The Python Packages tool window, ported from `src/features/python-packages`:
 * the project interpreter's packages (`sdk_python_packages`), with pip install and
 * uninstall (`sdk_python_pip`, output streamed on `onOutput`) and a PyPI lookup
 * of a typed name (`pypi_package`).
 *
 * Backend commands used (verified in `ide-host/src/ops/` and `bindings.ts`):
 * `sdk_python_effective`, `sdk_python_packages`, `sdk_python_pip`,
 * `pypi_package`, `cancel_request`.
 *
 * Not ported, deliberately rather than faked: the outdated-versions check
 * (`sdk_python_packages` with `outdated: true`, which asks the index on its
 * own), PyPI name search (`pypi_search`), the package index check
 * (`sdk_python_package_index`), container interpreters, a details pane with
 * versions and description, install from VCS or disk, editable installs,
 * markdown rendering of a description, project links, and context menus. The
 * row's buttons do install and uninstall only: `sdk_python_pip` takes an
 * `upgrade` flag and it is sent as `false`, so an installed package cannot be
 * upgraded from here.
 */
import { computed, effect, signal, List, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { metrics } from "../ui/metrics";
let listSeq = 0;
let pypiSeq = 0;

import type { Panel } from "./types";

type PythonPackage = { name: string; version: string; latestVersion?: string | null };
type PypiPackage = {
  name: string;
  summary: string;
  latest: string;
  versions: string[];
  description: string;
  markdown: boolean;
  links: { label: string; url: string }[];
};

type Row =
  | { kind: "section"; key: string; label: string }
  | { kind: "installed"; key: string; name: string; version: string }
  | { kind: "pypi"; key: string; name: string; latest: string | null; summary: string | null };

/** How pip and PyPI compare names (PEP 503). */
const normalize = (name: string) => name.toLowerCase().replace(/[-_.]+/g, "-");

/** Whether `text` can be a distribution name, so it is worth asking PyPI for. */
const isPackageName = (text: string) => text.length <= 128 && /^[A-Za-z0-9]([A-Za-z0-9._-]*[A-Za-z0-9])?$/.test(text);

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

const python = signal<string | null>(null);
const resolved = signal(false);
const failure = signal("");
const query = signal("");
const installed = signal<readonly PythonPackage[]>([]);
const loading = signal(false);
const pypiFound = signal<PypiPackage | null>(null);
const pypiLoading = signal(false);
const pypiError = signal("");
/** The interpreter runs and the console use for the active file; None: the project root here. */
async function loadInterpreter() {
  failure.set("");
  try {
    const effective = await call<string | null>(invoke("sdk_python_effective", { near: null }));
    python.set(effective);
    if (!effective) {
      resolved.set(true);
      installed.set([]);
      return;
    }
    await loadPackages(effective);
  } catch (e) {
    resolved.set(true);
    failure.set(msg(e));
  }
}

/** The interpreter's packages; a newer run's answer replaces an older one's. */
async function loadPackages(interpreter: string) {
  const mine = nextRequestId();
  listSeq = mine;
  loading.set(true);
  failure.set("");
  try {
    const packages = await call(
      invoke<PythonPackage[]>("sdk_python_packages", { python: interpreter, outdated: false, request: mine }),
    );
    if (mine !== listSeq) return;
    installed.set(packages);
  } catch (e) {
    if (mine !== listSeq) return;
    installed.set([]);
    failure.set(msg(e));
  } finally {
    if (mine === listSeq) {
      loading.set(false);
      resolved.set(true);
    }
  }
}

/** The PyPI project named exactly `name`, as the reference's `usePypi`. */
async function loadPypi(name: string) {
  const mine = nextRequestId();
  pypiSeq = mine;
  pypiFound.set(null);
  pypiError.set("");
  pypiLoading.set(true);
  try {
    const found = await call(invoke<PypiPackage | null>("pypi_package", { name, request: 1000 + mine }));
    if (mine !== pypiSeq) return;
    pypiFound.set(found);
  } catch (e) {
    if (mine !== pypiSeq) return;
    pypiError.set(msg(e));
  } finally {
    if (mine === pypiSeq) pypiLoading.set(false);
  }
}

const searched = computed(() => {
  const name = query().trim();
  return name && isPackageName(name) ? name : null;
});

/** The rows: installed packages matching the query, then the PyPI project the query names. */
const rows = computed<Row[]>(() => {
  const q = normalize(query().trim());
  const out: Row[] = [];
  const matching = installed().filter((p) => !q || normalize(p.name).includes(q));
  if (matching.length) {
    out.push({ kind: "section", key: "section:installed", label: "Installed" });
    for (const p of matching)
      out.push({ kind: "installed", key: `installed:${p.name}`, name: p.name, version: p.version });
  }
  const found = pypiFound();
  if (found && !installed().some((p) => normalize(p.name) === normalize(found.name))) {
    out.push({ kind: "section", key: "section:pypi", label: "PyPI" });
    out.push({
      kind: "pypi",
      key: `pypi:${found.name}`,
      name: found.name,
      latest: found.latest,
      summary: found.summary || null,
    });
  }
  return out;
});

type Job = { op: "install" | "uninstall"; target: string };
const job = signal<Job | null>(null);
const log = signal<readonly string[]>([]);
const jobError = signal("");
let jobRequest: number | null = null;

/** Installs or removes a package, its pip output streaming into the log. */
async function run(op: Job["op"], requirement: string) {
  const interpreter = python();
  if (!interpreter || job()) return;
  listSeq = nextRequestId();
  jobRequest = listSeq;
  log.set([]);
  jobError.set("");
  job.set({ op, target: requirement });
  const result = await invokeStream<null>(
    "sdk_python_pip",
    {
      python: interpreter,
      requirement,
      uninstall: op === "uninstall",
      upgrade: false,
      editable: false,
      request: jobRequest,
    },
    "onOutput",
    (value) => {
      const line = value as string;
      if (typeof line === "string") log.update((all) => [...all.slice(-400), line]);
    },
  );
  job.set(null);
  jobRequest = null;
  if (result.status === "error") jobError.set(result.error.message);
  // A failed run can still have installed some of the packages.
  await loadPackages(interpreter);
}

function cancelJob() {
  if (jobRequest === null) return;
  void call(invoke("cancel_request", { id: jobRequest })).catch(() => {});
}

function RowView(props: { row: Row }) {
  const row = props.row;
  if (row.kind === "section")
    return (
      <View class="px-2 border-b border-border bg-bg-hover" style={{ height: metrics.row }}>
        <Text class="text-[11px] font-semibold text-fg-secondary">{row.label}</Text>
      </View>
    );
  return (
    <View class="flex-row items-center gap-1 px-2 border-b border-border" style={{ height: metrics.row }}>
      <Text class="text-[12px] text-fg truncate">{row.name}</Text>
      <If when={row.kind === "installed"}>
        <Text class="text-[11px] text-fg-secondary truncate">{row.kind === "installed" ? row.version : ""}</Text>
      </If>
      <View class="flex-1" />
      <If when={row.kind === "pypi" && !!row.summary}>
        <Text class="text-[11px] text-fg-muted truncate">{row.kind === "pypi" ? (row.summary ?? "") : ""}</Text>
      </If>
      <Button
        accessibilityLabel={row.kind === "installed" ? `Uninstall ${row.name}` : `Install ${row.name}`}
        disabled={!!job()}
        onPress={() => void run(row.kind === "installed" ? "uninstall" : "install", row.name)}
        class="h-5 rounded-md bg-bg-control px-2"
      >
        <Text class="text-[11px] text-fg">{row.kind === "installed" ? "Uninstall" : "Install"}</Text>
      </Button>
    </View>
  );
}

function NoInterpreter() {
  return (
    <View class="flex-1 items-center justify-center gap-2 px-4">
      <Text class="text-[12px] font-semibold text-fg">No Python interpreter</Text>
      <Text class="text-[12px] text-fg-secondary text-center">
        Select an interpreter for this project to manage its packages.
      </Text>
      <Button onPress={() => void loadInterpreter()} class="h-6 rounded-md bg-bg-control px-2">
        <Text class="text-[11px] text-fg">Retry</Text>
      </Button>
    </View>
  );
}

function PythonPackagesPanel() {
  effect(() => {
    void loadInterpreter();
  });
  const name = searched();
  // Ask PyPI for the typed exact name, as the reference's usePypi does after its delay.
  effect(() => {
    if (name) void loadPypi(name);
  });
  return (
    <View class="flex-1">
      <If when={resolved() && !python()} else={<PackagesBody name={name} />}>
        <NoInterpreter />
      </If>
    </View>
  );
}

function PackagesBody(props: { name: string | null }) {
  const emptyText = () =>
    loading()
      ? "Loading packages…"
      : props.name
        ? pypiLoading()
          ? "Searching PyPI…"
          : "No packages match"
        : "No packages installed";
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Input
          value={query()}
          placeholder="Search packages"
          onChange={(e) => query.set(e.value)}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        />
        <Button
          accessibilityLabel="Reload List of Packages"
          disabled={loading() || !!job()}
          onPress={() => python() && void loadPackages(python()!)}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Refresh</Text>
        </Button>
        <If when={!!python()}>
          <Text class="max-w-[200px] text-[11px] text-fg-secondary truncate">{python()}</Text>
        </If>
      </View>
      <If when={!!failure()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-danger truncate">{failure()}</Text>
        </View>
      </If>
      <If when={!!pypiError()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-danger truncate">
            Could not load package information from PyPI: {pypiError()}
          </Text>
        </View>
      </If>
      <List
        each={rows()}
        keyExtractor={(row) => row.key}
        estimatedItemSize={metrics.row}
        class="flex-1"
        accessibilityLabel="Python packages"
        empty={
          <View class="flex-1 items-center justify-center">
            <Text class="text-[12px] text-fg-secondary">{emptyText()}</Text>
          </View>
        }
      >
        {(row) => <RowView row={row()} />}
      </List>
      <If when={!!pypiLoading()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">Searching PyPI…</Text>
        </View>
      </If>
      <If when={!!job()}>
        <View class="flex-row items-center gap-2 px-2 border-t border-border" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">
            {job()?.op === "uninstall" ? "Uninstalling" : "Installing"} {job()?.target}…
          </Text>
          <View class="flex-1" />
          <Button accessibilityLabel="Cancel" onPress={cancelJob} class="h-5 rounded-md bg-bg-control px-2">
            <Text class="text-[11px] text-danger">Cancel</Text>
          </Button>
        </View>
      </If>
      <If when={!!jobError()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-danger">{jobError()}</Text>
        </View>
      </If>
      <If when={log().length > 0}>
        <View class="border-t border-border" style={{ maxHeight: 120 }}>
          <List
            each={log()}
            keyExtractor={(line) => line}
            estimatedItemSize={metrics.row}
            class="flex-1"
            accessibilityLabel="pip output"
          >
            {(line) => (
              <View class="px-2" style={{ minHeight: metrics.row }}>
                <Text class="text-[11px] text-fg-muted" style={{ fontFamily: "var(--font-mono)" }}>
                  {line()}
                </Text>
              </View>
            )}
          </List>
        </View>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "pythonPackages",
  render: () => <PythonPackagesPanel />,
};
