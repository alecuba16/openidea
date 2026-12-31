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
 * `pypi_package`, `pypi_search`, `sdk_python_package_index`,
 * `sdk_container_python`, `settings_get`, `cancel_request`.
 *
 * Container interpreters (`target:<id>` in `languages.python.interpreter`, the
 * reference's `useInterpreter` gate) list their snapshot's packages read-only
 * through `sdk_container_python`, polled while a snapshot is being taken, as
 * the reference polls its 2 s timer. A description that PyPI says is Markdown
 * renders through `TextView`'s markdown; the reference holds its images back
 * until Load Images, and `TextView` loads none, so the button has no work left.
 * The dialog's Browse button opens the in-app folder picker (`pickFolder`),
 * the same surface the reference's remote chooser is.
 */
import { computed, effect, openUrl, signal, List, Text, View } from "nsh";
import { Button, Checkbox, Dialog, Input, Select, TextView } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { showContextMenu } from "../ui/contextMenu";
import { pickFolder } from "../ui/folderPicker";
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

/** A run target named by the interpreter setting (`target:<id>`), as the reference's `run_target` (ide-core/src/settings.rs:2511). */
export function runTargetOf(interpreter: string | null | undefined): string | null {
  const id = (interpreter ?? "").trim().startsWith("target:")
    ? (interpreter ?? "").trim().slice("target:".length).trim()
    : "";
  return id || null;
}

/** `sdk_container_python`'s answer, as `bindings.ts` serialises it. */
export type ContainerPython = {
  target: string;
  name: string;
  version: string | null;
  image: string | null;
  executable: string | null;
  folders: string[];
  packages: PythonPackage[];
  stubsPython: string | null;
  updating: boolean;
} | null;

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
/** The container snapshot's answer while the interpreter names a run target, else null. */
const container = signal<ContainerPython>(null);
/** A container snapshot read that failed, so the panel says so; the reference's `snapshot.error`. */
const containerError = signal("");
/** A container read in flight, so a superseding one drops its timer, as the reference's `live` flag. */
let containerGeneration = 0;
/** Whether the project interpreter names a run target; `null` until the setting is read. */
const targetInterpreter = signal<string | null | undefined>(undefined);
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
  containerError.set("");
  try {
    // The project's interpreter setting first: a run target (`target:<id>`) is
    // read-only, its packages come from the snapshot, as the reference's
    // `useInterpreter` reads `settings.languages.python.interpreter`.
    const settings = await call(
      invoke<{ languages?: { python?: { interpreter?: unknown } } }>("settings_get", { scope: "project" }),
    );
    const setting = settings?.languages?.python?.interpreter;
    const target = typeof setting === "string" ? runTargetOf(setting) : null;
    targetInterpreter.set(target);
    if (target !== null) {
      python.set(null);
      await loadContainer();
      return;
    }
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

/**
 * The container's package snapshot (`sdk_container_python`), polled every 2 s
 * while one is being taken, as the reference's `load` reschedules itself on
 * `info?.updating`.
 */
async function loadContainer() {
  const mine = ++containerGeneration;
  try {
    const info = await call(invoke<ContainerPython>("sdk_container_python"));
    if (mine !== containerGeneration) return;
    container.set(info);
    containerError.set("");
    resolved.set(true);
    if (info?.updating) {
      setTimeout(() => {
        if (mine === containerGeneration) void loadContainer();
      }, 2000);
    }
  } catch (e) {
    if (mine !== containerGeneration) return;
    container.set(null);
    containerError.set(msg(e));
    resolved.set(true);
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
        names.set({ query: name, list: list ?? [], failed: false, downloading: false });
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
  // A container's packages are local and read-only: nothing goes to PyPI, as the reference's `searchable` gate.
  if (typeof targetInterpreter() === "string") return null;
  // With another package index names go to PyPI only when asked for.
  if (name && isPackageName(name)) {
    const auto = customIndex() === null;
    return auto || asked() === name ? name : null;
  }
  return null;
});

/** Whether the query is worth sending to the name search: at least two characters, same index rule, no container. */
const searchedNames = computed(() => {
  if (typeof targetInterpreter() === "string") return null;
  const name = query().trim();
  if (name.length < 2) return null;
  const auto = customIndex() === null;
  return auto || asked() === name ? name : null;
});

/**
 * The rows: the packages matching the query (the container's when the
 * interpreter names a run target, read-only), then the PyPI projects that
 * are not installed (the found one first, then the search's names), as the
 * reference's `listRows`.
 */
const rows = computed<Row[]>(() => {
  const isContainer = typeof targetInterpreter() === "string";
  const all = isContainer ? (container()?.packages ?? []) : installed();
  const q = normalize(query().trim());
  const out: Row[] = [];
  const versions = isContainer ? null : newer();
  const matching = all.filter((p) => !q || normalize(p.name).includes(q));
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
  const listed = new Set(all.map((p) => normalize(p.name)));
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
 * installed row, install for a PyPI one. A container's rows offer none, as the reference's `container` gate. */
async function rowContextMenu(
  row: Extract<Row, { kind: "installed" | "pypi" }>,
  e: { pagePosition: { x: number; y: number } },
) {
  if (typeof targetInterpreter() === "string") return;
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

/** A section row, its label fixed by its key, so a recycled cell needs no accessor. */
function SectionRowView(props: { row: Row }) {
  const row = props.row;
  return (
    <View class="px-2 border-b border-border bg-bg-hover" style={{ height: metrics.row }}>
      <Text class="text-[11px] font-semibold text-fg-secondary">{row.kind === "section" ? row.label : ""}</Text>
    </View>
  );
}

/** The package half of `Row`, what a pip-acted row holds. */
function packOf(
  row: Row,
): {
  kind: "installed" | "pypi";
  key: string;
  name: string;
  latest: string | null;
  version?: string;
  summary?: string | null;
} | null {
  return row.kind === "installed" || row.kind === "pypi" ? row : null;
}

function RowView(props: { row: () => Exclude<Row, { kind: "section" }> }) {
  // The row comes as an accessor: a recycled cell is reused for another row and
  // a component body runs once, so the row is read where it is drawn, as
  // database.tsx's SchemaRow reads its `node`.
  const pack = () => packOf(props.row());
  const name = () => pack()?.name ?? "";
  const version = () => (pack()?.kind === "installed" ? (pack()?.version ?? "") : "");
  const summary = () => (pack()?.kind === "pypi" ? (pack()?.summary ?? "") : "");
  const isInstalled = () => pack()?.kind === "installed";
  const isPypi = () => pack()?.kind === "pypi";
  const latest = () => pack()?.latest ?? null;
  const highlighted = () => pack() !== null && selected() === normalize(pack()!.name);
  // Read-only rows (a container's) draw no pip action, as the reference's `readOnly`.
  const readOnly = () => typeof targetInterpreter() === "string";
  return (
    <View
      class={`flex-row items-center gap-1 px-2 border-b border-border hover:bg-bg-tree-hover${highlighted() ? " bg-bg-selected" : ""}`}
      style={{ height: metrics.row }}
      onPress={() => {
        const p = pack();
        if (!p) return;
        selected.set(normalize(p.name));
        chosenVersion.set(null);
      }}
      onContextMenu={(e) => {
        const row = props.row();
        selected.set(normalize(row.name));
        void rowContextMenu(row, e);
      }}
    >
      <Text class="text-[12px] text-fg truncate">{name()}</Text>
      <If when={isInstalled()}>
        <Text class="text-[11px] text-fg-secondary truncate">{version()}</Text>
      </If>
      <View class="flex-1" />
      <If when={isPypi() && !!summary()}>
        <Text class="text-[11px] text-fg-muted truncate">{summary()}</Text>
      </If>
      <If when={isInstalled() && !!latest() && !readOnly()}>
        <Button
          accessibilityLabel={`Upgrade ${name()} to ${latest() ?? ""}`}
          disabled={!!job()}
          onPress={() => isInstalled() && void run("upgrade", name())}
          class="h-5 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Upgrade to {latest()}</Text>
        </Button>
      </If>
      <If when={!readOnly()}>
        <Button
          accessibilityLabel={isInstalled() ? `Uninstall ${name()}` : `Install ${name()}`}
          disabled={!!job()}
          onPress={() => void run(isInstalled() ? "uninstall" : "install", name())}
          class="h-5 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">{isInstalled() ? "Uninstall" : "Install"}</Text>
        </Button>
      </If>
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
 * The chosen row's details, the reference's `Details`: the versions PyPI
 * knows with a picker and the reference's own action buttons, the summary,
 * the description (Markdown rendered through `TextView`, else plain text) and
 * the project links. An installed package is asked about only when Show PyPI
 * Details is pressed. A container's rows are read-only: no ask, no actions.
 */
/** The row the details pane shows: the selected package, as the reference's `selectedRow`. */
const pickedRow = computed(
  () =>
    rows().find((r) => r.kind !== "section" && normalize(r.name) === selected()) as
      | { kind: "installed"; name: string; version: string; latest: string | null }
      | { kind: "pypi"; name: string; latest: string | null; summary: string | null }
      | undefined,
);

function DetailsPane(props: { row: () => NonNullable<ReturnType<typeof pickedRow>> }) {
  // A container's rows are read-only: no ask, no actions.
  const readOnly = computed(() => typeof targetInterpreter() === "string");
  // The search already asked PyPI about the package it found.
  const fromSearch = computed(() => !!pypiFound() && normalize(pypiFound()!.name) === normalize(props.row().name));
  const wanted = computed(() => props.row().kind === "pypi" || detailsAsked() === normalize(props.row().name));
  const askedPypi = computed(() => fromSearch() || wanted());
  const busy = computed(() => !!job() || loading());
  const installedVersion = computed(() => {
    const row = props.row();
    return row.kind === "installed" ? row.version : null;
  });
  const versions = computed(() => pypiFound()?.versions ?? []);
  const preset = computed(() => chosenVersion() ?? installedVersion() ?? pypiFound()?.latest ?? versions()[0] ?? null);
  return (
    <View class="border-t border-border px-2 py-1 gap-1">
      <View class="flex-row items-center gap-2">
        <Text class="text-[12px] font-semibold text-fg truncate">{props.row().name}</Text>
        <Text class="text-[11px] text-fg-secondary truncate">{installedVersion() ?? "Not installed"}</Text>
      </View>
      <If when={!!pypiFound()?.summary}>
        <Text class="text-[11px] text-fg-secondary">{pypiFound()?.summary}</Text>
      </If>
      {!readOnly() && !askedPypi() && (
        <Button
          accessibilityLabel={`Show PyPI Details for ${props.row().name}`}
          onPress={() => detailsAsked.set(normalize(props.row().name))}
          class="self-start h-5 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Show PyPI Details</Text>
        </Button>
      )}
      {askedPypi() && pypiLoading() && (
        <Text class="text-[11px] text-fg-secondary">Loading package information from PyPI…</Text>
      )}
      {askedPypi() && !!pypiError() && (
        <View class="flex-row items-center gap-2">
          <Text class="text-[11px] text-danger truncate">Could not load package information from PyPI.</Text>
          <Button
            accessibilityLabel="Retry loading package information"
            onPress={() => {
              pypiCache.delete(normalize(props.row().name));
              void loadPypi(props.row().name);
            }}
            class="h-5 rounded-md hover:bg-bg-hover px-2"
          >
            <Text class="text-[11px] text-fg">Retry</Text>
          </Button>
        </View>
      )}
      {askedPypi() && !pypiLoading() && !pypiError() && !pypiFound() && !readOnly() && (
        <Text class="text-[11px] text-fg-secondary">This package is not on PyPI.</Text>
      )}
      <View class="flex-row items-center gap-2 flex-wrap">
        {!readOnly() && (
          <>
            <If when={versions().length > 0 && !!preset()}>
              <Select
                items={versions().map((v) => ({ value: v, title: v }))}
                value={preset()}
                onChange={(e) => chosenVersion.set(e.value)}
                disabled={busy()}
                accessibilityLabel="Version"
                class="h-6 rounded-md bg-bg-field border border-border px-2 text-[11px] text-fg"
              />
            </If>
            {installedVersion() === null ? (
              <Button
                accessibilityLabel={`Install ${props.row().name}`}
                disabled={busy() || pypiLoading()}
                onPress={() => void run("install", requirementOf(props.row().name, chosenVersion()))}
                class="h-5 rounded-md bg-accent px-2"
              >
                <Text class="text-[11px] text-fg-on-accent">Install</Text>
              </Button>
            ) : (
              <>
                <Button
                  accessibilityLabel={`Install version of ${props.row().name}`}
                  disabled={busy() || !chosenVersion() || chosenVersion() === installedVersion()}
                  onPress={() => void run("install", requirementOf(props.row().name, chosenVersion()))}
                  class="h-5 rounded-md bg-bg-control px-2"
                >
                  <Text class="text-[11px] text-fg">Install Version</Text>
                </Button>
                <If when={!!props.row().latest}>
                  <Button
                    accessibilityLabel={`Upgrade ${props.row().name} to ${props.row().latest ?? ""}`}
                    disabled={busy()}
                    onPress={() => void run("upgrade", props.row().name)}
                    class="h-5 rounded-md bg-bg-control px-2"
                  >
                    <Text class="text-[11px] text-fg">Upgrade to {props.row().latest}</Text>
                  </Button>
                </If>
                <Button
                  accessibilityLabel={`Uninstall ${props.row().name}`}
                  disabled={busy()}
                  onPress={() => void run("uninstall", props.row().name)}
                  class="h-5 rounded-md bg-bg-control px-2"
                >
                  <Text class="text-[11px] text-fg">Uninstall</Text>
                </Button>
              </>
            )}
          </>
        )}
      </View>
      <If when={askedPypi() && !!pypiFound()}>
        <View class="flex-row flex-wrap gap-2">
          <Button
            accessibilityLabel="Open PyPI project page"
            onPress={() => void openLink(`https://pypi.org/project/${pypiFound()!.name}/`)}
            class="h-5 rounded-md hover:bg-bg-hover px-2"
          >
            <Text class="text-[11px] text-fg-secondary">PyPI</Text>
          </Button>
          <Each of={pypiFound()!.links.filter((l) => !isPypiPage(l.url, pypiFound()!.name))}>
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
      {askedPypi() &&
        !!pypiFound()?.description.trim() &&
        (pypiFound()?.markdown ? (
          <TextView markdown={pypiFound()!.description} class="text-[11px]" accessibilityLabel="Package description" />
        ) : (
          <Text class="text-[11px] text-fg-muted" style={{ fontFamily: "var(--font-mono)" }}>
            {pypiFound()?.description}
          </Text>
        ))}
      {readOnly() && (
        <Text class="text-[11px] text-fg-secondary">
          Packages come from the container image and are read-only here.
        </Text>
      )}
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
 * directory. Browse opens the in-app folder picker (`pickFolder`), the
 * surface the reference's remote chooser is, titled as its dialog is.
 */
function InstallFromDialog() {
  const source = installFrom();
  if (!source) return null;
  const text = computed(() => installValue().trim());
  const requirement = computed(() => (source === "vcs" ? vcsRequirement(text()) : diskRequirement(text())));
  const valid = computed(() => !!text() && !text().startsWith("-") && (source === "disk" || isVcsUrl(requirement())));
  const canEdit = computed(() => source === "disk" && !isArchive(text()));
  const browse = () => {
    void pickFolder("Project Directory").then((path) => {
      if (path) {
        installValue.set(path);
        if (isArchive(path)) installEditable.set(false);
      }
    });
  };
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
      <View class="flex-row items-center gap-2">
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
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        />
        {source === "disk" && (
          <Button accessibilityLabel="Browse" onPress={browse} class="h-7 rounded-md bg-bg-control px-3">
            <Text class="text-[12px] text-fg">Browse</Text>
          </Button>
        )}
      </View>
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
  // Ask PyPI for the typed exact name, as the reference's usePypi does after its delay.
  effect(() => {
    const name = searched();
    if (name) void loadPypi(name);
    else cancelPypi();
    if (!name) {
      pypiFound.set(null);
      pypiError.set("");
    }
  });
  effect(() => {
    const searchName = searchedNames();
    if (searchName) void searchNames(searchName);
    else cancelNames();
  });
  return (
    <View class="flex-1">
      <If when={resolved() && !python() && targetInterpreter() === null} else={<PackagesBody />}>
        <NoInterpreter />
      </If>
      <If when={!!installFrom()}>
        <InstallFromDialog />
      </If>
    </View>
  );
}

function PackagesBody() {
  // Live: `undefined` is the not-yet-read setting, not the absence of a target,
  // so only a read setting decides, as it changes after the first answer.
  const isContainer = computed(() => typeof targetInterpreter() === "string");
  const emptyText = () =>
    loading() || (isContainer() && !resolved())
      ? "Loading packages…"
      : isContainer() && container()?.updating
        ? "Taking the container's package snapshot…"
        : searched()
          ? pypiLoading()
            ? "Searching PyPI…"
            : "No packages match"
          : "No packages installed";
  const reload = () => {
    if (isContainer()) void loadContainer();
    else if (python()) void loadPackages(python()!);
  };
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
          accessibilityLabel="Search packages"
          onChange={(e) => query.set(e.value)}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        />
        <Button
          accessibilityLabel="Reload List of Packages"
          disabled={loading() || !!job() || (isContainer() && !resolved())}
          onPress={reload}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Refresh</Text>
        </Button>
        {!isContainer() && (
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
        )}
        <If when={!!python()}>
          <Text class="max-w-[200px] text-[11px] text-fg-secondary truncate">{python()}</Text>
        </If>
        <If when={isContainer()}>
          <Text class="max-w-[200px] text-[11px] text-fg-secondary truncate">
            {container()?.name || `target:${targetInterpreter()}`}
          </Text>
        </If>
      </View>
      <If when={isContainer() && !!container()?.updating}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-fg-secondary truncate">Taking the container's package snapshot…</Text>
        </View>
      </If>
      <If when={isContainer() && !!containerError()}>
        <View class="px-2" style={{ minHeight: metrics.row }}>
          <Text class="text-[11px] text-danger truncate">{containerError()}</Text>
        </View>
      </If>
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
      <If when={(names()?.list?.length ?? 0) > SHOWN_NAMES}>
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
        {(row) =>
          row().kind === "section" ? (
            <SectionRowView row={row()} />
          ) : (
            <RowView row={row as () => Exclude<Row, { kind: "section" }>} />
          )
        }
      </List>
      <If when={pickedRow()}>{(row) => <DetailsPane row={row} />}</If>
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
