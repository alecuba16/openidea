/**
 * The NuGet Packages tool window, ported from the desktop `dotnet` feature's
 * NuGet view: the solution's projects and their packages with versions.
 *
 * The desktop builds the .NET workspace model in the frontend
 * (`platform/dotnet.ts`): it walks repo dirs with `fs_read_dir`, follows the
 * projects each `.sln` lists, and evaluates each project with MSBuild through
 * `run_start`. MSBuild is not a wire the web target can assume, so this port
 * reads what the same evaluation reads from disk: each project's
 * `<PackageReference>` lines from its own `.*proj` file, plus the resolved
 * versions and transitive packages of `obj/project.assets.json` (the
 * `ProjectAssetsFile` MSBuild reports), which exist once the project is
 * restored. `fs_read_dir` / `fs_read_text` are the only commands used.
 *
 * Not ported, deliberately rather than faked: central package management
 * (`dotnet msbuild -getProperty -getItem`, MSBuild evaluation), sources
 * (`dotnet nuget list source` and its config hierarchy), per-project
 * framework / configuration selection (MSBuild evaluation), and
 * transitive-package pinning. Install / update / remove and search run the
 * same `dotnet package search|add|remove` the desktop runs through `run_start`
 * (`store.ts:338`, `store.ts:352`), each followed by a rescan of the project
 * the change touched, as the desktop re-evaluates it after its restore. The
 * audit (`audit.ts`'s `dotnet list package --vulnerable --deprecated`), the
 * project picker and Include prereleases are ported: the audit over the same
 * `--format json` the reference parses, one run per selected project.
 */
import { computed, effect, signal, Text, View } from "nsh";
import { Button, Checkbox, Input, Select, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { projectRoot } from "./project";
import { notify } from "../platform/notifications";
let scanSeq = 0;

import type { Panel } from "./types";

type EntryKind = "file" | "dir" | "symlink";

/** What `fs_read_dir` returns, matching `bindings.ts`' `FileEntry`. */
type FileEntry = {
  name: string;
  path: string;
  kind: EntryKind;
  size: number;
  mtimeMs: number | null;
  ignored: boolean;
  excluded: boolean;
  hidden: boolean;
  targetKind?: EntryKind | null;
};

type Package = { id: string; version: string; transitive: boolean };

/** A `dotnet package search --format json` answer, the reference's `searchPackages` (`store.ts:338`). */
type SearchJson = {
  problems?: Array<{ text?: string }>;
  searchResult?: Array<{ packages?: Array<{ id: string; latestVersion?: string; version?: string }> }>;
};

/** One search result, the reference's `found` entry: an id and its latest version. */
type FoundPackage = { id: string; versions: string[] };

/** A `dotnet list package --outdated --format:json` report, as `dotnet` writes it. */
type OutdatedJson = {
  projects: Array<{
    frameworks?: Array<{ topLevelPackages?: Array<{ id: string; latestVersion: string; resolvedVersion: string }> }>;
  }>;
};

/** The shell configuration `run_start` takes, the shape the Run window uses. */
type ShellConfig = {
  id: string;
  name: string;
  kind: string;
  command: string;
  args: string[];
  cwd: string;
  env: { [key: string]: string };
  detected: boolean;
  isTest: boolean;
  debugAdapter: string | null;
} & Record<string, unknown>;

type Project = {
  /** Absolute, `/`-separated path of the `.*proj` file. */
  path: string;
  name: string;
  packages: Package[];
};

/** A project's packages, nested under it, as the reference's project tree shows them. */
export function buildPackageTree(projects: readonly Project[]): TreeItem[] {
  return projects.map((project) => ({
    id: project.path,
    label: project.name,
    children: project.packages.map((pkg) => ({
      id: `${project.path}:${pkg.id}`,
      label: pkg.id,
    })),
  }));
}

const projects = signal<readonly Project[]>([]);
/** The project the picker selected, the reference's `selectedProject`; the first until one is picked. */
const selectedProjectPath = signal<string | null>(null);
/** The audit's last findings per project path, as the reference keeps them in `useAudit.results`. */
const auditResults = signal<Record<string, Audit>>({});
const auditing = signal(false);
/** The reference's `central.prerelease`, read by its update check. */
const prerelease = signal(false);
const loaded = signal(false);
const failure = signal("");
/** The expanded project paths. */
const expandedPaths = signal<ReadonlySet<string>>(new Set());
const selected = signal<string | null>(null);
const loading = signal(false);
/** Newest `latestVersion` per package, from the last update check. */
const outdated = signal<Record<string, string>>({});
const checking = signal(false);
const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

const LANGUAGE_PROJECT = /\.(?:cs|fs|vb)proj$/i;
const SOLUTION_PROJECT = /\.\w*proj$/i;
/** The dirs the desktop's workspace scan does not enter. */
const SKIP_DIR = /^(?:\.|bin$|obj$|node_modules$|target$|packages$)/;

/** Absolute `relative` resolved against `base`, `/`-separated. */
function absolutePath(base: string, relative: string): string {
  const path = relative.replace(/\\/g, "/");
  if (/^(?:[A-Za-z]:\/|\/)/.test(path)) return path;
  const parts = base.replace(/\\/g, "/").split("/");
  for (const part of path.split("/")) {
    if (part === "..") parts.pop();
    else if (part && part !== ".") parts.push(part);
  }
  return parts.join("/");
}

const baseName = (path: string) => path.replace(/\\/g, "/").split("/").pop() ?? path;
const dirName = (path: string) => {
  const parts = path.replace(/\\/g, "/").split("/");
  parts.pop();
  return parts.join("/");
};

/** The project files a `.sln`'s `Project("…") = "Name", "path", …` lines list. */
function solutionProjects(text: string, dir: string): string[] {
  const names = [...text.matchAll(/^Project\([^\r\n]+?=\s*"[^"]*",\s*"([^"]+)"/gm)].map((m) => m[1]!);
  return [...new Set(names.filter((p) => SOLUTION_PROJECT.test(p)).map((p) => absolutePath(dir, p)))];
}

/** The `<PackageReference Include Version>` items of an MSBuild project file. */
function projectReferences(text: string): Package[] {
  const out: Package[] = [];
  for (const m of text.matchAll(/<PackageReference\b[^>]*>/gis)) {
    const tag = m[0];
    const include = /\bInclude\s*=\s*"([^"]*)"/i.exec(tag)?.[1] ?? "";
    if (!include) continue;
    const version = /\bVersion\s*=\s*"([^"]*)"/i.exec(tag)?.[1] ?? "";
    if (out.some((p) => p.id === include)) continue;
    out.push({ id: include, version, transitive: false });
  }
  return out;
}

/**
 * The packages `obj/project.assets.json` resolved: direct ones at their
 * requested version, library ones NuGet pulled in. A project that was never
 * restored has no file, and its `.*proj` references stand alone.
 */
function assetsPackages(text: string, direct: readonly Package[]): Package[] {
  let assets: {
    libraries?: Record<string, unknown>;
    targets?: Record<string, Record<string, { dependencies?: Record<string, string> }>>;
  };
  try {
    assets = JSON.parse(text);
  } catch {
    return [...direct];
  }
  const libraryIds = new Set(Object.keys(assets.libraries ?? {}));
  const requested = new Map(direct.map((p) => [p.id.toLowerCase(), p]));
  const resolved = new Map<string, Package>();
  for (const framework of Object.keys(assets.targets ?? {}))
    for (const [key, entry] of Object.entries(assets.targets![framework]!)) {
      const [id, version] = key.split("/");
      if (!id || !version) continue;
      const lower = id.toLowerCase();
      const directHit = requested.get(lower);
      resolved.set(lower, {
        id: directHit?.id ?? id,
        version: directHit?.version || version,
        transitive: directHit ? false : libraryIds.has(key),
      });
      for (const dep of Object.keys(entry.dependencies ?? {}))
        if (!requested.has(dep.toLowerCase()) && !resolved.has(dep.toLowerCase()))
          resolved.set(dep.toLowerCase(), { id: dep, version: "", transitive: true });
    }
  // Keep the declared order of direct references; then the transitives.
  const out: Package[] = [];
  for (const p of direct) {
    const hit = resolved.get(p.id.toLowerCase());
    out.push({ id: p.id, version: hit?.version ?? p.version, transitive: false });
  }
  const seen = new Set(out.map((p) => p.id.toLowerCase()));
  for (const [lower, p] of resolved)
    if (!seen.has(lower)) {
      seen.add(lower);
      out.push(p);
    }
  return out;
}

/** Reads one project's packages: its `.*proj` file, then its restored assets. */
async function readProject(path: string): Promise<Project> {
  const name = baseName(path).replace(/\.\w+$/, "");
  const direct = projectReferences(await call(invoke<string>("fs_read_text", { path })));
  let packages = direct;
  try {
    const assets = await call(invoke<string>("fs_read_text", { path: `${dirName(path)}/obj/project.assets.json` }));
    packages = assetsPackages(assets, direct);
  } catch {
    /* Not restored yet: the declared references are all the disk has. */
  }
  return { path, name, packages };
}

/** Reads a dir's entries once per scan; a missing dir is empty, not an error. */
async function readDir(path: string): Promise<FileEntry[]> {
  try {
    return await call(invoke<FileEntry[]>("fs_read_dir", { path }));
  } catch {
    return [];
  }
}

/**
 * The projects of the workspace: the ones each solution lists, then the ones
 * the dir walk finds (the desktop's `dotnetWorkspace` order). `obj` is never
 * entered but its assets are read per project, as MSBuild reports them.
 */
async function scan(root: string): Promise<Project[]> {
  const byPath = new Map<string, Project>();
  const slnDirs = new Set<string>();
  const queue = [root];
  while (queue.length) {
    const dir = queue.shift()!;
    for (const entry of await readDir(dir)) {
      if (entry.kind === "dir" && !entry.excluded && !SKIP_DIR.test(entry.name)) queue.push(entry.path);
      else if (entry.kind !== "dir" && LANGUAGE_PROJECT.test(entry.name) && !byPath.has(entry.path))
        byPath.set(entry.path, await readProject(entry.path));
      else if (entry.kind !== "dir" && /\.slnx?$/i.test(entry.name)) {
        const text = await call(invoke<string>("fs_read_text", { path: entry.path }));
        slnDirs.add(dirName(entry.path));
        for (const path of solutionProjects(text, dirName(entry.path)))
          if (LANGUAGE_PROJECT.test(path) && !byPath.has(path)) byPath.set(path, await readProject(path));
      }
    }
  }
  return [...byPath.values()].sort((a, b) => {
    const aSln = slnDirs.has(dirName(a.path)) ? 0 : 1;
    const bSln = slnDirs.has(dirName(b.path)) ? 0 : 1;
    return aSln - bSln || a.path.localeCompare(b.path);
  });
}

/** A newer run's answer replaces an older one's. */
async function load() {
  const root = projectRoot();
  if (!root) {
    loaded.set(true);
    return;
  }
  const mine = nextRequestId();
  scanSeq = mine;
  loading.set(true);
  failure.set("");
  try {
    const found = await scan(root);
    if (mine !== scanSeq) return;
    projects.set(found);
    // The picker keeps a valid selection, the reference's select holding the first project until one is chosen.
    if (!found.some((p) => p.path === selectedProjectPath())) selectedProjectPath.set(found[0]?.path ?? null);
  } catch (e) {
    if (mine !== scanSeq) return;
    failure.set(msg(e));
  } finally {
    if (mine === scanSeq) {
      loading.set(false);
      loaded.set(true);
    }
  }
}

/** The tree: each project, its packages under it. */
const treeItems = computed(() => buildPackageTree(projects()));

/** The package of a row's id, and the project a row or package belongs to. */
const projectsByPath = computed(() => new Map(projects().map((p) => [p.path, p])));

/** The newest `latestVersion` per package id across all projects. */
function parseOutdated(json: string): Record<string, string> {
  let report: OutdatedJson;
  try {
    report = JSON.parse(json);
  } catch {
    return {};
  }
  const out: Record<string, string> = {};
  for (const project of report.projects ?? [])
    for (const framework of project.frameworks ?? [])
      for (const pkg of framework.topLevelPackages ?? []) {
        const prev = out[pkg.id];
        if (!prev || compareVersions(pkg.latestVersion, prev) > 0) out[pkg.id] = pkg.latestVersion;
      }
  return out;
}

/** Dot-separated numerics compared field by field; prerelease loses to its release. */
function compareVersions(a: string, b: string): number {
  const strip = (v: string) => v.split("-")[0]?.split(".") ?? [];
  const [ap, bp] = [strip(a), strip(b)];
  for (let i = 0; i < Math.max(ap.length, bp.length); i++) {
    const d = (Number(ap[i]) || 0) - (Number(bp[i]) || 0);
    if (d) return d;
  }
  return (a.includes("-") ? -1 : 0) - (b.includes("-") ? -1 : 0);
}

/** A `dotnet list package --vulnerable|--deprecated --format json` report, as `dotnet` writes it (audit.ts:58-64). */
export type ListJson = {
  projects?: Array<{
    frameworks?: Array<{
      topLevelPackages?: AuditPackageJson[];
      transitivePackages?: AuditPackageJson[];
    }>;
  }>;
};

interface AuditPackageJson {
  id: string;
  resolvedVersion?: string;
  requestedVersion?: string;
  vulnerabilities?: Array<{ severity?: string; advisoryurl?: string }>;
  deprecationReasons?: string[];
  alternativePackage?: { id: string };
}

/** One advisory of a vulnerable package (audit.ts:11-15). */
export interface Advisory {
  severity: string;
  url: string;
}

/** The audit's findings, keyed `id:version` lowercased (audit.ts:16-22). */
export interface Audit {
  vulnerable: Record<string, { id: string; version: string; transitive: boolean; advisories: Advisory[] }>;
  deprecated: Record<string, { id: string; version: string; reasons: string[]; alternative?: string }>;
}

/** `auditPackageKey` (audit.ts:72-74): findings are keyed by id and resolved version. */
export function auditPackageKey(id: string, version: string): string {
  return `${id.toLowerCase()}:${version}`;
}

/** Every package of a report, direct and transitive (audit.ts:66-70). */
function auditPackages(data: ListJson): Array<AuditPackageJson & { transitive: boolean }> {
  return (data.projects ?? []).flatMap((p) =>
    (p.frameworks ?? []).flatMap((f) => [
      ...(f.topLevelPackages ?? []).map((x) => ({ ...x, transitive: false })),
      ...(f.transitivePackages ?? []).map((x) => ({ ...x, transitive: true })),
    ]),
  );
}

/** `parseVulnerable` (audit.ts:91-110): findings by key, a package direct in one framework direct for the project. */
export function parseVulnerable(data: ListJson): Audit["vulnerable"] {
  const result: Audit["vulnerable"] = {};
  for (const p of auditPackages(data)) {
    if (!p.vulnerabilities?.length) continue;
    const version = p.resolvedVersion ?? p.requestedVersion ?? "";
    const key = auditPackageKey(p.id, version);
    const entry = (result[key] ??= {
      id: p.id,
      version,
      transitive: p.transitive,
      advisories: [],
    });
    entry.transitive &&= p.transitive;
    for (const v of p.vulnerabilities) {
      const advisory = { severity: v.severity ?? "Unknown", url: v.advisoryurl ?? "" };
      if (!entry.advisories.some((a) => a.url === advisory.url && a.severity === advisory.severity))
        entry.advisories.push(advisory);
    }
  }
  return result;
}

/** `parseDeprecated` (audit.ts:111-122). */
export function parseDeprecated(data: ListJson): Audit["deprecated"] {
  const result: Audit["deprecated"] = {};
  for (const p of auditPackages(data)) {
    if (!p.deprecationReasons?.length) continue;
    const version = p.resolvedVersion ?? p.requestedVersion ?? "";
    result[auditPackageKey(p.id, version)] = {
      id: p.id,
      version,
      reasons: p.deprecationReasons,
      alternative: p.alternativePackage?.id,
    };
  }
  return result;
}

/** Runs `dotnet list package --outdated` per project and records the newest latest per package. */
async function checkUpdates() {
  const root = projectRoot();
  if (!root || !projects().length || checking()) return;
  checking.set(true);
  failure.set("");
  try {
    const found: Record<string, string> = {};
    for (const project of projects()) {
      // One dotnet invocation per project, as the desktop's refresh does.
      // oxlint-disable-next-line no-await-in-loop -- invocations are sequential; each report is parsed before the next starts.
      const out = await runDotnet(
        [
          "list",
          dirName(project.path),
          "package",
          "--outdated",
          "--format:json",
          ...(prerelease() ? ["--include-prerelease"] : []),
        ],
        root,
      );
      for (const [id, version] of Object.entries(parseOutdated(out))) found[id] = version;
    }
    outdated.set(found);
  } catch (e) {
    failure.set(msg(e));
  } finally {
    checking.set(false);
  }
}

/**
 * `runAudit` (audit.ts:211-251) over the selected project: vulnerable
 * (transitive included) and deprecated packages from the same
 * `--format json` reports the reference parses.
 */
async function runAudit(): Promise<void> {
  const root = projectRoot();
  const project = projects().find((p) => p.path === selectedProjectPath()) ?? null;
  if (!root || !project || auditing()) return;
  auditing.set(true);
  failure.set("");
  try {
    const cwd = dirName(project.path);
    const list = async (flag: string, extra: string[] = []) => {
      const out = await runDotnet(["list", project.path, "package", flag, ...extra, "--format", "json"], cwd);
      return JSON.parse(jsonOutput(out)) as ListJson;
    };
    const audit: Audit = {
      vulnerable: parseVulnerable(await list("--vulnerable", ["--include-transitive"])),
      deprecated: parseDeprecated(await list("--deprecated")),
    };
    auditResults.set({ ...auditResults(), [project.path]: audit });
  } catch (e) {
    failure.set(msg(e));
  } finally {
    auditing.set(false);
  }
}

/** The request ids of the runs in flight, so Cancel can stop them as the reference's `cancel` does. */
let runningRequests: ReadonlySet<number> = new Set();

function cancelWork(): void {
  for (const id of runningRequests) void call(invoke<null>("cancel_request", { id })).catch(() => {});
  runningRequests = new Set();
}

async function runDotnet(args: string[], cwd: string): Promise<string> {
  const request = nextRequestId();
  const config: ShellConfig = {
    id: `nuget-outdated:${crypto.randomUUID()}`,
    name: `dotnet ${args[0]}`,
    kind: "shell",
    command: "dotnet",
    args,
    cwd,
    env: { DOTNET_CLI_UI_LANGUAGE: "en" },
    detected: true,
    isTest: false,
    debugAdapter: null,
  };
  let out = "";
  runningRequests = new Set([...runningRequests, request]);
  try {
    const result = await invokeStream<unknown>("run_start", { config, request }, "onOutput", (chunk) => {
      const c = chunk as { kind?: string; text?: string };
      // `--format:json` output only stays parseable without the run's own chatter.
      if (typeof c?.text === "string" && c.kind === "stdout") out += c.text;
    });
    if (result.status === "error") throw new Error(result.error.message);
    return out;
  } finally {
    runningRequests = new Set([...runningRequests].filter((id) => id !== request));
  }
}

/** The results of the last search, the reference's `found` (`store.ts:338`). */
const found = signal<readonly FoundPackage[]>([]);
const query = signal("");
/** The package id whose Versions lookup last ran, and what it answered. */
const versionsOf = signal<{ id: string; versions: string[] } | null>(null);
/** One package change at a time, as the reference's `task` aborts the running one. */
const changing = signal(false);

/** The project a package row belongs to. */
function projectOfPackage(rowId: string): { project: Project; pkg: Package } | null {
  for (const project of projects()) {
    if (rowId.startsWith(`${project.path}:`)) {
      const pkg = project.packages.find((p) => `${project.path}:${p.id}` === rowId);
      if (pkg) return { project, pkg };
    }
  }
  return null;
}

/** The `{`-to-`}` slice of `text`, the reference's `jsonOutput` (`platform/dotnet.ts:129`). */
function jsonOutput(text: string): string {
  const start = text.indexOf("{");
  const end = text.lastIndexOf("}");
  return start >= 0 && end > start ? text.slice(start, end + 1) : text;
}

/**
 * The id-and-version list of a `dotnet package search --format json` answer,
 * the flattening `searchPackages` does (`store.ts:338`): every source's
 * packages, one entry per id with the versions each source answered, and
 * an exact search reversed as the reference reverses it. A `problems` array
 * is an error, as the reference throws its JSON.
 */
export function parseSearch(out: string, exact = false): FoundPackage[] {
  const result = JSON.parse(jsonOutput(out)) as SearchJson;
  if (result.problems?.length) throw new Error(JSON.stringify(result.problems));
  const byId = new Map<string, string[]>();
  for (const source of result.searchResult ?? [])
    for (const pkg of source.packages ?? []) {
      const version = pkg.latestVersion ?? pkg.version ?? "";
      const versions = byId.get(pkg.id) ?? [];
      if (version && !versions.includes(version)) byId.set(pkg.id, [...versions, version]);
    }
  const list = [...byId.entries()].map(([id, versions]) => ({ id, versions }));
  return exact ? list.reverse() : list;
}

/**
 * `searchPackages` (`store.ts:338`): `dotnet package search --take 30`, its
 * sources' answers flattened into one id-and-version list. An exact search
 * is the Versions lookup of a row, one package's every published version.
 */
async function searchPackages(text: string, exact = false): Promise<FoundPackage[]> {
  const root = projectRoot();
  const project = projects()[0];
  if (!root || !project || !text.trim()) return [];
  const out = await runDotnet(
    ["package", "search", text.trim(), "--format", "json", "--take", "30", ...(exact ? ["--exact-match"] : [])],
    dirName(project.path),
  );
  return parseSearch(out, exact);
}

/** Runs the search and keeps its answer, disabling the button while it runs. */
async function runSearch(exact = false): Promise<void> {
  if (changing() || checking()) return;
  changing.set(true);
  failure.set("");
  try {
    const results = await searchPackages(query(), exact);
    if (exact) versionsOf.set(results[0] && results[0].id ? results[0] : null);
    else found.set(results);
  } catch (e) {
    failure.set(msg(e));
  } finally {
    changing.set(false);
  }
}

/** Rescans one project in place, as the desktop's `changePackage` re-evaluates it (`store.ts:352`). */
async function rescanProject(path: string): Promise<void> {
  const refreshed = await readProject(path);
  projects.set(projects().map((p) => (p.path === path ? refreshed : p)));
}

/**
 * `changePackage` (`store.ts:352`): `dotnet add` for an install or update,
 * `dotnet remove` for a removal, then the project's packages read back from
 * disk. A removed reference also restores, as the removal there does, so the
 * assets file follows.
 */
async function changePackage(projectPath: string, id: string, version: string | null): Promise<void> {
  if (changing()) return;
  changing.set(true);
  failure.set("");
  try {
    await runDotnet(
      version === null
        ? ["remove", projectPath, "package", id]
        : ["add", projectPath, "package", id, ...(version ? ["--version", version] : [])],
      dirName(projectPath),
    );
    if (version === null) await runDotnet(["restore", projectPath], dirName(projectPath));
    await rescanProject(projectPath);
    notify({
      kind: "info",
      text:
        version === null ? `Removed ${id} from ${baseName(projectPath)}` : `Updated ${id} to ${version || "latest"}`,
    });
  } catch (e) {
    failure.set(msg(e));
    notify({ kind: "error", text: `dotnet failed: ${msg(e)}` });
  } finally {
    changing.set(false);
  }
}

/** The row's context menu, the desktop's per-package buttons as menu entries. */
function showPackageMenu(rowId: string, at: { x: number; y: number }) {
  const hit = projectOfPackage(rowId);
  if (!hit || hit.pkg.transitive) return;
  const { project, pkg } = hit;
  const latest = outdated()[pkg.id.toLowerCase()] ?? null;
  const items: Array<ContextMenuItem<"update" | "versions" | "remove">> = [
    { value: "update", label: latest ? `Update to ${latest}` : "Update to latest" },
    { value: "versions", label: "Versions…" },
    { kind: "separator" },
    { value: "remove", label: "Remove Package" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === "update" && latest) void changePackage(project.path, pkg.id, latest);
    else if (picked === "update") void runVersions(pkg.id);
    else if (picked === "versions") void runVersions(pkg.id);
    else if (picked === "remove") void removePackage(project.path, pkg.id);
  });
}

/** The Versions lookup of one package: its exact search, shown under the tree. */
async function runVersions(id: string): Promise<void> {
  query.set(id);
  versionsOf.set(null);
  await runSearch(true);
}

/** Remove behind the same confirmation the desktop's window needs no dialog for, its button a deliberate press. */
async function removePackage(projectPath: string, id: string): Promise<void> {
  await changePackage(projectPath, id, null);
}

function Chevron(props: { open: boolean }) {
  return <Text class={"text-[10px] text-fg-icon" + (props.open ? " rotate-90" : "")}>›</Text>;
}

function RowView(props: { row: TreeEntry }) {
  const pkg = () => {
    const project = projects().find((p) => props.row.id.startsWith(`${p.path}:`));
    if (!project) return null;
    return project.packages.find((p) => `${project.path}:${p.id}` === props.row.id) ?? null;
  };
  const project = () => projectsByPath().get(props.row.id) ?? null;
  const open = () => expandedPaths().has(props.row.id);
  return (
    <View
      class={
        "flex-row items-center gap-1 rounded-sm px-2 hover:bg-bg-tree-hover " +
        (selected() === props.row.id ? "bg-bg-tree-selected" : "")
      }
      style={{ height: metrics.row, paddingLeft: 4 + 12 * props.row.depth }}
      onContextMenu={(e) => showPackageMenu(props.row.id, e.pagePosition)}
    >
      <If when={props.row.folder}>
        <Chevron open={open()} />
      </If>
      <If when={!!project()} else={<View class="w-[10px]" />}>
        <Text class="text-[12px] font-medium truncate text-fg">{project()!.name}</Text>
        <View class="flex-1" />
        <Text class="text-[11px] text-fg-secondary truncate">
          {`${project()!.packages.length} package${project()!.packages.length === 1 ? "" : "s"}`}
        </Text>
      </If>
      <If when={pkg()}>
        <Text class="text-[12px] truncate text-fg">{pkg()!.id}</Text>
        <View class="flex-1" />
        <If when={vulnerable()}>
          <Text class="text-[11px] text-danger truncate">{`Vulnerable (${topSeverity()})`}</Text>
        </If>
        <If when={deprecatedNote()}>
          <Text class="text-[11px] text-warning truncate">{deprecatedNote()}</Text>
        </If>
        <If when={!!pkg()!.version}>
          <Text class="text-[11px] text-fg-secondary truncate">{pkg()!.version}</Text>
        </If>
        <If when={!!latest()}>
          <Text class="text-[11px] text-warning truncate">{`→ ${latest()}`}</Text>
        </If>
        <If when={pkg()!.transitive}>
          <Text class="text-[11px] text-fg-muted">(transitive)</Text>
        </If>
      </If>
    </View>
  );

  function latest(): string | null {
    const p = pkg();
    return p ? (outdated()[p.id.toLowerCase()] ?? null) : null;
  }

  /** The audit's findings for the selected project, the reference's `findings` (`NugetView.tsx:31`). */
  function auditOfSelected() {
    return auditResults()[selectedProjectPath() ?? ""] ?? null;
  }

  function vulnerable() {
    const p = pkg();
    const audit = auditOfSelected();
    if (!p || !audit) return null;
    return audit.vulnerable[auditPackageKey(p.id, p.version)] ?? null;
  }

  /** The reference's sorted top advisory severity (`audit.ts:159`). */
  function topSeverity(): string {
    const v = vulnerable();
    if (!v) return "";
    const rank = ["low", "moderate", "high", "critical"];
    return (
      [...v.advisories].sort(
        (a, b) => rank.indexOf(b.severity.toLowerCase()) - rank.indexOf(a.severity.toLowerCase()),
      )[0]?.severity ?? ""
    );
  }

  /** The reference's deprecation note, its alternative named when there is one (`NugetView.tsx:39-45`). */
  function deprecatedNote(): string | null {
    const p = pkg();
    const audit = auditOfSelected();
    if (!p || !audit) return null;
    const d = audit.deprecated[auditPackageKey(p.id, p.version)];
    if (!d) return null;
    return d.alternative ? `Deprecated, use ${d.alternative}` : "Deprecated";
  }
}

function NugetPanel() {
  effect(() => {
    void projectRoot();
    void load();
  });
  const project = projects().find((p) => p.path === selectedProjectPath()) ?? null;
  const working = auditing() || changing() || checking();
  return (
    <View class="flex-1">
      {/* The reference's toolbar (`NugetView.tsx:66-86`): the four controls
          the panel owns, plus Cancel while a task runs. Buttons are the
          secondary primitive: 28 tall, 16px side padding, fs-ui 13px
          (Button.module.css:2-31, 44-49). */}
      <View class="flex-row flex-wrap items-center gap-2 p-3">
        <Button
          accessibilityLabel="Refresh packages"
          disabled={loading()}
          onPress={() => {
            expandedPaths.set(new Set());
            void load();
          }}
          class="h-7 min-w-18 rounded-md border border-border-button bg-bg-button px-4 hover:brightness-95 disabled:border-border disabled:bg-transparent"
        >
          <Text class={`text-[13px] ${loading() ? "text-fg-faint" : "text-fg-strong"}`}>Refresh packages</Text>
        </Button>
        <Button
          accessibilityLabel="Check for updates"
          disabled={working || !project}
          onPress={() => void checkUpdates()}
          class="h-7 min-w-18 rounded-md border border-border-button bg-bg-button px-4 hover:brightness-95 disabled:border-border disabled:bg-transparent"
        >
          <Text class={`text-[13px] ${working || !project ? "text-fg-faint" : "text-fg-strong"}`}>
            {checking() ? "Checking…" : "Check for updates"}
          </Text>
        </Button>
        <Checkbox
          checked={prerelease()}
          accessibilityLabel="Include prereleases"
          onChange={(e: { checked: boolean }) => prerelease.set(e.checked)}
          disabled={working}
          class="gap-1"
        >
          <Text class="text-[13px] text-fg">Include prereleases</Text>
        </Checkbox>
        <Button
          accessibilityLabel="Audit packages"
          disabled={working || !project}
          onPress={() => void runAudit()}
          class="h-7 min-w-18 rounded-md border border-border-button bg-bg-button px-4 hover:brightness-95 disabled:border-border disabled:bg-transparent"
        >
          <Text class={`text-[13px] ${working || !project ? "text-fg-faint" : "text-fg-strong"}`}>
            {auditing() ? "Auditing…" : "Audit packages"}
          </Text>
        </Button>
        <If when={working}>
          <Button
            accessibilityLabel="Cancel"
            onPress={() => cancelWork()}
            class="h-7 min-w-18 rounded-md border border-border-button bg-bg-button px-4 hover:brightness-95"
          >
            <Text class="text-[13px] text-fg-strong">Cancel</Text>
          </Button>
        </If>
      </View>
      <If when={!!failure()}>
        <Text class="px-3 pb-1 text-[13px] text-danger">{failure()}</Text>
      </If>
      {/* The reference's project label and select (`NugetView.tsx:106-119`):
          the label above, and a "Select a .NET project" entry while nothing
          is picked. */}
      <View class="flex-col gap-2 px-3">
        <Text class="text-[13px] text-fg">.NET project</Text>
        <Select
          items={[
            ...(selectedProjectPath() ? [] : [{ title: "Select a .NET project", value: "" }]),
            ...projects().map((p) => ({ title: p.name, value: p.path })),
          ]}
          value={selectedProjectPath()}
          placeholder="Select a .NET project"
          onChange={(e) => selectedProjectPath.set(e.value ? String(e.value) : null)}
          disabled={loading()}
          class="flex-1 rounded-md bg-bg-elev border border-border px-2 py-2"
          accessibilityLabel=".NET project"
          trigger={
            <View class="flex-1 flex-row items-center justify-between" style={{ height: 20 }}>
              <Text class="text-[13px] text-fg truncate">
                {projects().find((p) => p.path === selectedProjectPath())?.name ?? "Select a .NET project"}
              </Text>
              <Text class="text-[13px] text-fg-secondary">⌄</Text>
            </View>
          }
        />
      </View>
      <If when={project}>
        {/* The search row, only with a picked project (the reference draws it
            behind `project &&`, NugetView.tsx:120-136). */}
        <View class="flex-row items-center gap-2 px-3 pt-3">
          <Input
            accessibilityLabel="Search NuGet packages"
            value={query()}
            placeholder="Search NuGet packages"
            onChange={(e) => query.set(e.value)}
            onSubmit={() => void runSearch()}
            class="h-6 flex-1 rounded-md bg-bg-field border border-border px-2"
          />
          <Button
            accessibilityLabel="Search"
            disabled={changing() || !query().trim()}
            onPress={() => void runSearch()}
            class="h-7 min-w-18 rounded-md border border-border-button bg-bg-button px-4 hover:brightness-95 disabled:border-border disabled:bg-transparent"
          >
            <Text class={`text-[13px] ${changing() || !query().trim() ? "text-fg-faint" : "text-fg-strong"}`}>
              {changing() ? "Searching…" : "Search"}
            </Text>
          </Button>
        </View>
        <If when={!!found().length}>
          <View class="max-h-32 border-b border-border">
            <Each of={found()}>
              {(entry: () => FoundPackage) => (
                <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
                  <Text class="text-[11px] text-fg flex-1 truncate">{entry().id}</Text>
                  <Text class="text-[11px] text-fg-secondary truncate">{entry().versions[0] ?? ""}</Text>
                  <Button
                    accessibilityLabel={`Install ${entry().id}`}
                    disabled={changing() || !projects().length}
                    onPress={() => {
                      const project = projects()[0];
                      if (project) void changePackage(project.path, entry().id, entry().versions[0] || "");
                    }}
                    class="h-5 rounded-md bg-bg-control px-2"
                  >
                    <Text class="text-[11px] text-fg">Install / Update</Text>
                  </Button>
                </View>
              )}
            </Each>
          </View>
        </If>
        <If when={!!versionsOf()}>
          <View class="max-h-32 border-b border-border">
            <View class="flex-row items-center gap-2 px-2 pt-1">
              <Text class="text-[11px] text-fg-secondary">{`Versions of ${versionsOf()!.id}`}</Text>
              <View class="flex-1" />
              <Button
                accessibilityLabel="Close versions"
                onPress={() => versionsOf.set(null)}
                class="h-5 rounded-md px-2 hover:bg-bg-hover"
              >
                <Text class="text-[11px] text-fg-secondary">×</Text>
              </Button>
            </View>
            <Each of={versionsOf()!.versions.slice(0, 10)}>
              {(version: () => string) => (
                <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
                  <Text class="text-[11px] text-fg flex-1 truncate">{version()}</Text>
                  <Button
                    accessibilityLabel={`Install ${version()}`}
                    disabled={changing() || !projects().length}
                    onPress={() => {
                      const project = projects()[0];
                      if (project) void changePackage(project.path, versionsOf()!.id, version());
                    }}
                    class="h-5 rounded-md bg-bg-control px-2"
                  >
                    <Text class="text-[11px] text-fg">Install / Update</Text>
                  </Button>
                </View>
              )}
            </Each>
          </View>
        </If>
        <Tree
          class="flex-1"
          items={treeItems()}
          expanded={[...expandedPaths()]}
          onExpandedChange={(e) => expandedPaths.set(new Set(e.expanded))}
          selected={selected()}
          onSelectedChange={(e) => selected.set(e.selected)}
          renderItem={(row) => <RowView row={row} />}
          accessibilityLabel="NuGet packages"
          empty={
            <View class="flex-1 items-center justify-center px-4">
              <Text class="text-[13px] text-fg-muted text-center">{loading() ? "Loading…" : "No packages"}</Text>
            </View>
          }
        />
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "nuget",
  render: () => <NugetPanel />,
};
