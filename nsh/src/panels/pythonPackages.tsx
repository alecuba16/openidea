/**
 * The Python Packages tool window, ported from `src/features/python-packages`:
 * the project interpreter's packages (`sdk_python_packages`), with pip install,
 * upgrade and uninstall (`sdk_python_pip`, output streamed on `onOutput`) and a
 * PyPI lookup of a typed name (`pypi_package`). After the list lands a second
 * `sdk_python_packages` asks the index for outdated packages, so an installed
 * row with a newer release offers `Upgrade to <latest>`, as the reference's
 * `usePythonPackages` does. The projects whose name contains the typed text
 * arrive from `pypi_search` (the reference's `useNames`: the first search
 * downloads PyPI's name list, which takes a while), and the details pane
 * under the list shows the chosen package's PyPI information (summary,
 * versions with a picker, description as plain text, project links), asking
 * PyPI for an installed package only when its Show PyPI Details is pressed,
 * as the reference's `Details` does. A package index other than PyPI
 * (`sdk_python_package_index`) keeps names on this machine until Search PyPI
 * is pressed. Install from Version Control or Disk opens the reference's own
 * dialog; only a local directory can be editable.
 *
 * Backend commands used (verified in `ide-host/src/ops/` and `bindings.ts`):
 * `sdk_python_effective`, `sdk_python_packages`, `sdk_python_pip`,
 * `pypi_package`, `pypi_search`, `sdk_python_package_index`, `cancel_request`.
 *
 * Not ported, deliberately rather than faked: container interpreters (the
 * desktop's container snapshot is a desktop surface), markdown rendering of a
 * description (plain text instead) and images in it, and the dialog's Browse
 * button (nsh has no OS directory picker).
 */
import { computed, effect, openUrl, signal, List, Text, View } from "nsh";
import { Button, Checkbox, Dialog, Input, Select } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { showContextMenu } from "../ui/contextMenu";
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
  | { kind: "installed"; key: string; name: string; version: string; latest: string | null }
  | { kind: "pypi"; key: string; name: string; latest: string | null; summary: string | null };

/** How pip and PyPI compare names (PEP 503). */
const normalize = (name: string) => name.toLowerCase().replace(/[-_.]+/g, "-");

/** Whether `text` can be a distribution name, so it is worth asking PyPI for. */
const isPackageName = (text: string) => text.length <= 128 && /^[A-Za-z0-9]([A-Za-z0-9._-]*[A-Za-z0-9])?$/.test(text);

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** PyPI matches listed; the backend sends one more, to tell when there are others. */
const SHOWN_NAMES = 50;

/**
 * What pip installs for a repository URL (the reference's `vcsRequirement`,
 * model.ts): `vcs+` forms as they are, a plain URL and scp-like `git@host:path`
 * as Git.
 */
export function vcsRequirement(url: string) {
  const text = url.trim();
  if (/^(https?|ssh|git):\/\//i.test(text)) return `git+${text}`;
  const scp = /^([\w.-]+@[\w.-]+):(?!\/\/)(.+)$/.exec(text);
  return scp ? `git+ssh://${scp[1]}/${scp[2]}` : text;
}

/** Whether `url` is a VCS URL pip can install (the reference's `isVcsUrl`, model.ts). */
export const isVcsUrl = (url: string) =>
  /^([A-Za-z0-9][\w.-]*(\[[^\]]*\])?\s*@\s*)?((git|hg|svn|bzr)\+[a-z]+:\/\/|bzr\+lp:)\S+$/i.test(url);

/**
 * A path typed for Install from Disk, made explicit so pip never reads it as
 * a PyPI name (the reference's `diskRequirement`, model.ts).
 */
export function diskRequirement(path: string) {
  const text = path.trim();
  return /^([./\\~]|[A-Za-z]:[\\/])/.test(text) ? text : `./${text}`;
}

/** A wheel or source archive, which pip can install but not in editable mode (the reference's `isArchive`). */
export const isArchive = (path: string) => /\.(whl|zip|tar\.gz|tgz|tar\.bz2|tar\.xz)$/i.test(path.trim());

/** The newest release by name, as the reference's `newer` map; a missing latest falls back to the version. */
export function newerMap(outdated: readonly PythonPackage[]): Map<string, string> {
  return new Map(outdated.map((p) => [p.name, p.latestVersion ?? p.version]));
}

/** The release an installed package can upgrade to, as the reference's `listRows`: newer only. */
export function rowLatest(
  p: { name: string; version: string },
  newer: ReadonlyMap<string, string> | null,
): string | null {
  const latest = newer?.get(p.name);
  return latest && latest !== p.version ? latest : null;
}

const python = signal<string | null>(null);
const resolved = signal(false);
const failure = signal("");
const query = signal("");
const installed = signal<readonly PythonPackage[]>([]);
const loading = signal(false);
const pypiFound = signal<PypiPackage | null>(null);
const pypiLoading = signal(false);
const pypiError = signal("");
/** PyPI projects looked up this session, by normalised name; `null` when PyPI has none. */
const pypiCache = new Map<string, PypiPackage | null>();
/** The names the search found: the query they answer to, or none while it runs. */
const names = signal<{ query: string; list: string[]; failed: boolean; downloading: boolean } | null>(null);
let namesSeq = 0;
let namesRequest: number | null = null;
/** The package index the interpreter's pip or uv uses; `undefined` until known, `null` for PyPI itself. */
const customIndex = signal<string | null | undefined>(undefined);
let indexSeq = 0;
/** The name whose Search PyPI the user pressed, so only that query goes out. */
const asked = signal<string | null>(null);
/** The selected row's normalised name; the details pane shows its package. */
const selected = signal<string | null>(null);
/** The installed package whose Show PyPI Details was pressed (the reference's `detailsOf`). */
const detailsAsked = signal<string | null>(null);
/** The version chosen in the details pane's picker. */
const chosenVersion = signal<string | null>(null);
/** The Install-from dialog open: "vcs" or "disk", else closed. */
const installFrom = signal<"vcs" | "disk" | null>(null);
/** The dialog's typed text and its editable checkbox. */
const installValue = signal("");
const installEditable = signal(false);
/** Newer releases by name, null while the check runs or after it failed. */
const newer = signal<ReadonlyMap<string, string> | null>(null);
/** The check failed: no upgrade offers, the panel says so instead of failing. */
const checkFailed = signal(false);
let checkSeq = 0;
let checkRequest: number | null = null;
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
  // A new list supersedes the check that followed the old one.
  checkSeq = mine;
  cancelCheck();
  loading.set(true);
  failure.set("");
  newer.set(null);
  checkFailed.set(false);
  try {
    const packages = await call(
      invoke<PythonPackage[]>("sdk_python_packages", { python: interpreter, outdated: false, request: mine }),
    );
    if (mine !== listSeq) return;
    installed.set(packages);
    // The list shows first: the check asks the package index, which can take a while.
    void checkNewer(interpreter);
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

/** Asks the index for outdated packages; a failed check hides upgrades, it does not fail the panel. */
async function checkNewer(interpreter: string) {
  const mine = nextRequestId();
  checkSeq = mine;
  checkRequest = mine;
  try {
    const outdated = await call(
      invoke<PythonPackage[]>("sdk_python_packages", { python: interpreter, outdated: true, request: mine }),
    );
    if (mine !== checkSeq) return;
    newer.set(newerMap(outdated));
  } catch {
    if (mine !== checkSeq) return;
    newer.set(null);
    checkFailed.set(true);
  } finally {
    if (mine === checkSeq) checkRequest = null;
  }
}

/** Cancels the outdated check, as `cancelJob` cancels the pip run. */
function cancelCheck() {
  if (checkRequest === null) return;
  void call(invoke("cancel_request", { id: checkRequest })).catch(() => {});
}

/** The PyPI project named exactly `name`, cached as the reference's `pypiCache`. */
async function loadPypi(name: string) {
  const key = normalize(name);
  if (pypiCache.has(key)) {
    pypiFound.set(pypiCache.get(key) ?? null);
    return;
  }
  const mine = nextRequestId();
  pypiSeq = mine;
  pypiFound.set(null);
  pypiError.set("");
  pypiLoading.set(true);
  try {
    const found = await call(invoke<PypiPackage | null>("pypi_package", { name, request: 1000 + mine }));
    if (mine !== pypiSeq) return;
    pypiCache.set(key, found);
    pypiFound.set(found);
  } catch (e) {
    if (mine !== pypiSeq) return;
    pypiError.set(msg(e));
  } finally {
    if (mine === pypiSeq) pypiLoading.set(false);
  }
}

/** Cancels a running PyPI lookup, as the search's cancel does. */
function cancelPypi() {
  if (pypiLoading()) void call(invoke("cancel_request", { id: 1000 + pypiSeq })).catch(() => {});
}

/**
 * PyPI project names containing `query`, as the reference's `useNames`: asked
 * 300 ms after the query settles, with a 1800 ms slow timer that tells the
 * first search (PyPI's name list downloads) from the rest.
 */
const timers = new Map<number, ReturnType<typeof setTimeout>[]>();

async function searchNames(name: string) {
  cancelNames();
  const mine = nextRequestId();
  namesSeq = mine;
  names.set(null);
  const timer = setTimeout(() => {
    namesRequest = mine;
    call(invoke<string[]>("pypi_search", { query: name, request: mine }))
      .then((list) => {
        if (namesSeq !== mine) return;
        names.set({ query: name, list, failed: false, downloading: false });
      })
      .catch(() => {
        if (namesSeq !== mine) return;
        names.set({ query: name, list: [], failed: true, downloading: false });
      });
  }, 300);
  const slow = setTimeout(() => {
    if (namesSeq === mine)
      names.update((n) =>
        n ? { ...n, downloading: true } : { query: name, list: [], failed: false, downloading: true },
      );
  }, 1800);
  timers.set(mine, [timer, slow]);
}

/** Cancels a pending or running name search. */
function cancelNames() {
  for (const list of timers.values()) for (const t of list) clearTimeout(t);
  timers.clear();
  if (namesRequest !== null) {
    void call(invoke("cancel_request", { id: namesRequest })).catch(() => {});
    namesRequest = null;
  }
}

/**
 * The package index the interpreter's pip or uv uses, as the reference's
 * `useCustomIndex`: `null` for PyPI itself; a failed read counts as custom,
 * so names stay on this machine.
 */
async function loadIndex(interpreter: string) {
  const mine = nextRequestId();
  indexSeq = mine;
  try {
    const index = await call(invoke<string | null>("sdk_python_package_index", { python: interpreter, request: mine }));
    if (indexSeq !== mine) return;
    customIndex.set(index);
  } catch {
    if (indexSeq !== mine) return;
    customIndex.set("");
  }
}

const searched = computed(() => {
  const name = query().trim();
  // With another package index names go to PyPI only when asked for.
  if (name && isPackageName(name)) {
    const auto = customIndex() === null;
    return auto || asked() === name ? name : null;
  }
  return null;
});

/** Whether the query is worth sending to the name search: at least two characters, same index rule. */
const searchedNames = computed(() => {
  const name = query().trim();
  if (name.length < 2) return null;
  const auto = customIndex() === null;
  return auto || asked() === name ? name : null;
});

/**
 * The rows: installed packages matching the query, then the PyPI projects that
 * are not installed (the found one first, then the search's names), as the
 * reference's `listRows`.
 */
const rows = computed<Row[]>(() => {
  const q = normalize(query().trim());
  const out: Row[] = [];
  const versions = newer();
  const matching = installed().filter((p) => !q || normalize(p.name).includes(q));
  if (matching.length) {
    out.push({ kind: "section", key: "section:installed", label: "Installed" });
    for (const p of matching)
      out.push({
        kind: "installed",
        key: `installed:${p.name}`,
        name: p.name,
        version: p.version,
        latest: rowLatest(p, versions),
      });
  }
  const listed = new Set(installed().map((p) => normalize(p.name)));
  const found = pypiFound();
  const foundName = found ? normalize(found.name) : null;
  const searchNames = names()?.query === query().trim() ? (names()?.list ?? []) : [];
  const pypi: Row[] = [];
  if (found && foundName && !listed.has(foundName)) {
    listed.add(foundName);
    pypi.push({
      kind: "pypi",
      key: `pypi:${found.name}`,
      name: found.name,
      latest: found.latest,
      summary: found.summary || null,
    });
  }
  for (const name of searchNames.slice(0, SHOWN_NAMES)) {
    const key = normalize(name);
    if (listed.has(key)) continue;
    listed.add(key);
    pypi.push({ kind: "pypi", key: `pypi:${name}`, name, latest: null, summary: null });
  }
  if (pypi.length) {
    out.push({ kind: "section", key: "section:pypi", label: "PyPI" });
    out.push(...pypi);
  }
  return out;
});

type Job = { op: "install" | "uninstall" | "upgrade"; target: string };
const job = signal<Job | null>(null);
const log = signal<readonly string[]>([]);
const jobError = signal("");
let jobRequest: number | null = null;

/** `name==version`, or the bare name for the newest release (the reference's `requirementOf`). */
const requirementOf = (name: string, version: string | null) => (version ? `${name}==${version}` : name);

/** Installs, upgrades or removes a package, its pip output streaming into the log. */
async function run(op: Job["op"], requirement: string, editable = false) {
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
      upgrade: op === "upgrade",
      editable,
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

/** The row's context menu, the reference's own (PackagesView.tsx:409-434): upgrade and uninstall for an
 * installed row, install for a PyPI one. */
async function rowContextMenu(
  row: Extract<Row, { kind: "installed" | "pypi" }>,
  e: { pagePosition: { x: number; y: number } },
) {
  const busy = !!job() || loading();
  const items: Array<{ kind: "item"; value: string; label: string }> = [];
  if (row.kind === "installed") {
    if (row.latest) items.push({ kind: "item", value: "upgrade", label: `Upgrade to ${row.latest}` });
    items.push({ kind: "item", value: "uninstall", label: "Uninstall" });
  } else items.push({ kind: "item", value: "install", label: "Install" });
  const picked = await showContextMenu<string>({
    x: e.pagePosition.x,
    y: e.pagePosition.y,
    items: items as never,
  });
  if (busy) return;
  if (picked === "upgrade" && row.kind === "installed") void run("upgrade", row.name);
  else if (picked === "uninstall" && row.kind === "installed") void run("uninstall", row.name);
  else if (picked === "install" && row.kind === "pypi") void run("install", row.name);
}

function RowView(props: { row: Row }) {
  const row = props.row;
  if (row.kind === "section")
    return (
      <View class="px-2 border-b border-border bg-bg-hover" style={{ height: metrics.row }}>
        <Text class="text-[11px] font-semibold text-fg-secondary">{row.label}</Text>
      </View>
    );
  const highlighted = selected() === normalize(row.name);
  return (
    <View
      class={`flex-row items-center gap-1 px-2 border-b border-border hover:bg-bg-tree-hover${highlighted ? " bg-bg-selected" : ""}`}
      style={{ height: metrics.row }}
      onPress={() => {
        selected.set(normalize(row.name));
        chosenVersion.set(null);
      }}
      onContextMenu={(e) => {
        selected.set(normalize(row.name));
        void rowContextMenu(row, e);
      }}
    >
      <Text class="text-[12px] text-fg truncate">{row.name}</Text>
      <If when={row.kind === "installed"}>
        <Text class="text-[11px] text-fg-secondary truncate">{row.kind === "installed" ? row.version : ""}</Text>
      </If>
      <View class="flex-1" />
      <If when={row.kind === "pypi" && !!row.summary}>
        <Text class="text-[11px] text-fg-muted truncate">{row.kind === "pypi" ? (row.summary ?? "") : ""}</Text>
      </If>
      <If when={row.kind === "installed" && !!row.latest}>
        <Button
          accessibilityLabel={`Upgrade ${row.name} to ${row.kind === "installed" ? (row.latest ?? "") : ""}`}
          disabled={!!job()}
          onPress={() => row.kind === "installed" && void run("upgrade", row.name)}
          class="h-5 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Upgrade to {row.kind === "installed" ? (row.latest ?? "") : ""}</Text>
        </Button>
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

/** Whether the index note shows: a searchable name, a known other index, not asked yet (the reference's rule). */
const searchableNote = computed(() => {
  const name = query().trim();
  return !!name && isPackageName(name) && customIndex() !== null && customIndex() !== undefined && asked() !== name;
});

/** The Install button's menu (PackagesView.tsx:332-341): which source the dialog asks for. */
async function installFromMenu(at: { x: number; y: number }) {
  const picked = await showContextMenu<string>({
    x: at.x,
    y: at.y,
    items: [
      { kind: "item", value: "vcs", label: "Install from Version Control…" },
      { kind: "item", value: "disk", label: "Install from Disk…" },
    ] as never,
  });
  if (picked === "vcs" || picked === "disk") {
    installValue.set("");
    installEditable.set(false);
    installFrom.set(picked);
  }
}

/** The toolbar's last mouse position, where the Install menu opens. */
const toolbarMouse = signal({ x: 0, y: 0 });

/**
 * The chosen row's details, the reference's `Details` reduced to this port:
 * the versions PyPI knows with a picker and the reference's own action
 * buttons, the summary, the description as plain text and the project links.
 * An installed package is asked about only when Show PyPI Details is pressed.
 */
function DetailsPane() {
  const picked = computed(
    () =>
      rows().find((r) => r.kind !== "section" && normalize(r.name) === selected()) as
        | { kind: "installed"; name: string; version: string; latest: string | null }
        | { kind: "pypi"; name: string; latest: string | null; summary: string | null }
        | undefined,
  );
  const row = picked();
  if (!row) return null;
  // The search already asked PyPI about the package it found.
  const fromSearch = !!pypiFound() && normalize(pypiFound()!.name) === normalize(row.name);
  const wanted = row.kind === "pypi" || detailsAsked() === normalize(row.name);
  const askedPypi = fromSearch || wanted;
  const info = pypiFound();
  const busy = !!job() || loading();
  const installedVersion = row.kind === "installed" ? row.version : null;
  const versions = info?.versions ?? [];
  const preset = chosenVersion() ?? installedVersion ?? info?.latest ?? versions[0] ?? null;
  const choice = chosenVersion();
  return (
    <View class="border-t border-border px-2 py-1 gap-1">
      <View class="flex-row items-center gap-2">
        <Text class="text-[12px] font-semibold text-fg truncate">{row.name}</Text>
        <Text class="text-[11px] text-fg-secondary truncate">{installedVersion ?? "Not installed"}</Text>
      </View>
      <If when={!!info?.summary}>
        <Text class="text-[11px] text-fg-secondary">{info?.summary}</Text>
      </If>
      {!askedPypi && (
        <Button
          accessibilityLabel={`Show PyPI Details for ${row.name}`}
          onPress={() => detailsAsked.set(normalize(row.name))}
          class="self-start h-5 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Show PyPI Details</Text>
        </Button>
      )}
      {askedPypi && pypiLoading() && (
        <Text class="text-[11px] text-fg-secondary">Loading package information from PyPI…</Text>
      )}
      {askedPypi && !!pypiError() && (
        <View class="flex-row items-center gap-2">
          <Text class="text-[11px] text-danger truncate">Could not load package information from PyPI.</Text>
          <Button
            accessibilityLabel="Retry loading package information"
            onPress={() => {
              pypiCache.delete(normalize(row.name));
              void loadPypi(row.name);
            }}
            class="h-5 rounded-md hover:bg-bg-hover px-2"
          >
            <Text class="text-[11px] text-fg">Retry</Text>
          </Button>
        </View>
      )}
      {askedPypi && !pypiLoading() && !pypiError() && !info && (
        <Text class="text-[11px] text-fg-secondary">This package is not on PyPI.</Text>
      )}
      <View class="flex-row items-center gap-2 flex-wrap">
        <If when={versions.length > 0 && !!preset}>
          <Select
            items={versions.map((v) => ({ value: v, title: v }))}
            value={preset}
            onChange={(e) => chosenVersion.set(e.value)}
            disabled={busy}
            accessibilityLabel="Version"
            class="h-6 rounded-md bg-bg-field border border-border px-2 text-[11px] text-fg"
          />
        </If>
        {installedVersion === null ? (
          <Button
            accessibilityLabel={`Install ${row.name}`}
            disabled={busy || pypiLoading()}
            onPress={() => void run("install", requirementOf(row.name, choice))}
            class="h-5 rounded-md bg-accent px-2"
          >
            <Text class="text-[11px] text-fg-on-accent">Install</Text>
          </Button>
        ) : (
          <>
            <Button
              accessibilityLabel={`Install version of ${row.name}`}
              disabled={busy || !choice || choice === installedVersion}
              onPress={() => void run("install", requirementOf(row.name, choice))}
              class="h-5 rounded-md bg-bg-control px-2"
            >
              <Text class="text-[11px] text-fg">Install Version</Text>
            </Button>
            <If when={!!row.latest}>
              <Button
                accessibilityLabel={`Upgrade ${row.name} to ${row.latest ?? ""}`}
                disabled={busy}
                onPress={() => void run("upgrade", row.name)}
                class="h-5 rounded-md bg-bg-control px-2"
              >
                <Text class="text-[11px] text-fg">Upgrade to {row.latest}</Text>
              </Button>
            </If>
            <Button
              accessibilityLabel={`Uninstall ${row.name}`}
              disabled={busy}
              onPress={() => void run("uninstall", row.name)}
              class="h-5 rounded-md bg-bg-control px-2"
            >
              <Text class="text-[11px] text-fg">Uninstall</Text>
            </Button>
          </>
        )}
      </View>
      <If when={askedPypi && !!info}>
        <View class="flex-row flex-wrap gap-2">
          <Button
            accessibilityLabel="Open PyPI project page"
            onPress={() => void openLink(`https://pypi.org/project/${info!.name}/`)}
            class="h-5 rounded-md hover:bg-bg-hover px-2"
          >
            <Text class="text-[11px] text-fg-secondary">PyPI</Text>
          </Button>
          <Each of={info!.links.filter((l) => !isPypiPage(l.url, info!.name))}>
            {(link) => (
              <Button
                accessibilityLabel={`Open ${link().label}`}
                onPress={() => void openLink(link().url)}
                class="h-5 rounded-md hover:bg-bg-hover px-2"
              >
                <Text class="text-[11px] text-fg-secondary">{link().label}</Text>
              </Button>
            )}
          </Each>
        </View>
      </If>
      <If when={askedPypi && !!info?.description.trim()}>
        <Text class="text-[11px] text-fg-muted" style={{ fontFamily: "var(--font-mono)" }}>
          {info?.description}
        </Text>
      </If>
    </View>
  );
}

/** Whether `url` is the PyPI page of project `name` (the reference's `isPypiPage`, model.ts). */
function isPypiPage(url: string, name: string) {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return false;
  }
  const project = /^\/project\/([^/]+)\/?$/.exec(u.pathname)?.[1];
  return (
    /^(www\.)?pypi\.org$/i.test(u.hostname) &&
    !u.search &&
    !u.hash &&
    !!project &&
    normalize(decodeURIComponent(project)) === normalize(name)
  );
}

/** Opens a link in the system browser; a relative one has nothing to open. */
async function openLink(url: string) {
  if (/^https?:\/\//i.test(url)) void openUrl(url).catch(() => {});
}

/**
 * The reference's Advanced Package Install dialog (PackagesView.tsx:526-579):
 * a repository URL or a local directory or archive, editable only for a
 * directory. The reference's Browse needs an OS directory picker nsh lacks.
 */
function InstallFromDialog() {
  const source = installFrom();
  if (!source) return null;
  const text = computed(() => installValue().trim());
  const requirement = computed(() => (source === "vcs" ? vcsRequirement(text()) : diskRequirement(text())));
  const valid = computed(() => !!text() && !text().startsWith("-") && (source === "disk" || isVcsUrl(requirement())));
  const canEdit = computed(() => source === "disk" && !isArchive(text()));
  const install = () => {
    if (!valid()) return;
    installFrom.set(null);
    void run("install", requirement(), canEdit() && installEditable());
  };
  return (
    <Dialog
      open
      onClose={() => installFrom.set(null)}
      onCancel={() => installFrom.set(null)}
      accessibilityLabel={source === "vcs" ? "Install from Version Control" : "Install from Disk"}
      class="w-[420px] p-3 gap-2 bg-popover rounded-lg border border-border"
    >
      <Text class="text-[13px] font-semibold text-fg">
        {source === "vcs" ? "Install from Version Control" : "Install from Disk"}
      </Text>
      <Input
        value={installValue()}
        placeholder={source === "vcs" ? "git+https://github.com/owner/project.git" : "Project directory or archive"}
        accessibilityLabel={source === "vcs" ? "Repository URL" : "Path"}
        onChange={(e) => {
          installValue.set(e.value);
          // An archive can't be editable; a directory typed after it starts unticked.
          if (isArchive(e.value)) installEditable.set(false);
        }}
        onKeyPress={(e) => {
          if (e.key === "Enter") install();
        }}
        class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
      />
      {source === "disk" && (
        <Checkbox
          checked={installEditable()}
          disabled={!canEdit()}
          onChange={() => installEditable.set(!installEditable())}
          accessibilityLabel="Install as editable (-e)"
        >
          <Text class="text-[12px] text-fg">Install as editable (-e)</Text>
        </Checkbox>
      )}
      <View class="flex-row justify-end gap-2">
        <Button
          accessibilityLabel="Cancel"
          onPress={() => installFrom.set(null)}
          class="h-6 rounded-md hover:bg-bg-hover px-3"
        >
          <Text class="text-[11px] text-fg">Cancel</Text>
        </Button>
        <Button
          accessibilityLabel="Install"
          disabled={!valid()}
          onPress={install}
          class="h-6 rounded-md bg-accent px-3"
        >
          <Text class="text-[11px] text-fg-on-accent">Install</Text>
        </Button>
      </View>
    </Dialog>
  );
}

function PythonPackagesPanel() {
  effect(() => {
    void loadInterpreter();
  });
  // The index check follows the interpreter, as the reference's useCustomIndex does.
  effect(() => {
    const interpreter = python();
    if (interpreter) void loadIndex(interpreter);
  });
  const name = searched();
  // Ask PyPI for the typed exact name, as the reference's usePypi does after its delay.
  effect(() => {
    if (name) void loadPypi(name);
    else cancelPypi();
    if (!name) {
      pypiFound.set(null);
      pypiError.set("");
    }
  });
  const searchName = searchedNames();
  effect(() => {
    if (searchName) void searchNames(searchName);
    else cancelNames();
  });
  return (
    <View class="flex-1">
      <If when={resolved() && !python()} else={<PackagesBody name={name} />}>
        <NoInterpreter />
      </If>
      <If when={!!installFrom()}>
        <InstallFromDialog />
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
      <View
        class="flex-row items-center gap-2 px-2"
        style={{ height: metrics.toolwindowHeader }}
        onMouseMove={(e) => {
          toolbarMouse.set({ x: e.pagePosition.x, y: e.pagePosition.y });
        }}
      >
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
        <Button
          accessibilityLabel="Install from Version Control or Disk"
          disabled={!python() || !!job()}
          onPress={() => {
            void installFromMenu(toolbarMouse());
          }}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Install</Text>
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
      <If when={newer() === null && !checkFailed() && installed().length > 0 && !loading()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">Checking for newer versions…</Text>
        </View>
      </If>
      <If when={checkFailed()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">
            Could not check for newer versions of the packages.
          </Text>
        </View>
      </If>
      <If when={searchableNote()}>
        <View class="px-2 py-0.5">
          <Text class="text-[11px] text-fg-secondary">
            Installing uses another package index, so names are not sent to PyPI on their own.
          </Text>
          <Button
            accessibilityLabel={`Search PyPI for ${query().trim()}`}
            onPress={() => asked.set(query().trim())}
            class="h-5 rounded-md hover:bg-bg-hover px-2"
          >
            <Text class="text-[11px] text-fg">Search PyPI for {query().trim()}</Text>
          </Button>
        </View>
      </If>
      <If when={names()?.downloading}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">Downloading the list of PyPI package names…</Text>
        </View>
      </If>
      <If when={names()?.failed}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">
            Could not load the list of PyPI package names. Type a package's exact name to look it up.
          </Text>
        </View>
      </If>
      <If when={(names()?.list.length ?? 0) > SHOWN_NAMES}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">
            Only the first {SHOWN_NAMES} PyPI matches are listed. Type more of the name to narrow them.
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
      <DetailsPane />
      <If when={!!pypiLoading()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">Searching PyPI…</Text>
        </View>
      </If>
      <If when={!!job()}>
        <View class="flex-row items-center gap-2 px-2 border-t border-border" style={{ height: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">
            {job()?.op === "uninstall" ? "Uninstalling" : job()?.op === "upgrade" ? "Upgrading" : "Installing"}{" "}
            {job()?.target}…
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
