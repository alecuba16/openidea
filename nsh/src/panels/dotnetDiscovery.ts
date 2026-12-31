/**
 * The .NET discovery tree's pure shape, as `runTree.ts` is the reports tree's:
 * the projects to discover, out of `run_configs`, and the tree a
 * `run_dotnet_discover_tests` answer draws under a project, namespace ›
 * class › test › case. Separate so both rules are testable with no backend;
 * `unitTests.tsx` wires them.
 */
import type { TreeItem } from "nsh/base";

/** A detected configuration, the flat slice of the panel's `RunConfig` the filter reads. */
export type DiscoveryConfig = {
  id: string;
  name: string;
  kind: string;
  detected: boolean;
  params?: Record<string, unknown>;
};

/** A discovered test, as `DotnetTestDiscovery` reports it (camelCase serde). */
export type DiscoveredTest = {
  className: string;
  method: string;
  case?: string | null;
  file?: string | null;
  line?: number | null;
};

export type DotnetTestDiscovery = {
  targetPath: string;
  error?: string | null;
  tests: DiscoveredTest[];
};

/** A project to discover: one deduped `dotnet-test` configuration per project file. */
export type DiscoveryProject = {
  config: DiscoveryConfig;
  /** The `project` param, relative to the root as detection writes it. */
  project: string;
  /** The config's file name without its extension, as the reference's `projectName`. */
  name: string;
  /** The config's `framework` param, `""` when it has none. */
  framework: string;
};

function projectOf(config: DiscoveryConfig): string | null {
  const project = config.params?.project;
  return typeof project === "string" ? project : null;
}

function projectName(config: DiscoveryConfig): string {
  const file = (projectOf(config) ?? "").split(/[\\/]/).at(-1) ?? "";
  return file.replace(/\.(?:cs|fs|vb)proj$/i, "") || config.name;
}

/**
 * The projects to discover, the reference's rule: detected `dotnet-test`
 * configurations whose `project` param names a .NET project file, one per
 * project, sorted by project name.
 */
export function discoveryProjects(configs: readonly DiscoveryConfig[]): DiscoveryProject[] {
  const seen = new Set<string>();
  return configs
    .filter((c) => {
      const project = projectOf(c) ?? "";
      if (c.kind !== "dotnet-test" || !c.detected || !/\.(?:cs|fs|vb)proj$/i.test(project) || seen.has(project))
        return false;
      seen.add(project);
      return true;
    })
    .map((config) => {
      const framework = config.params?.framework;
      return {
        config,
        project: projectOf(config)!,
        name: projectName(config),
        framework: typeof framework === "string" ? framework : "",
      };
    })
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** `Ns.Outer+Inner` → `["Ns", "Outer", "Inner"]`; no namespace level for the global namespace. */
export function classPath(className: string): string[] {
  const nested = className.indexOf("+");
  const outer = nested < 0 ? className : className.slice(0, nested);
  const dot = outer.lastIndexOf(".");
  const classes = className.slice(dot + 1).split("+");
  return dot < 0 ? classes : [outer.slice(0, dot), ...classes];
}

type TestStatus = "passed" | "failed" | "skipped";

/** The last result of one test, from the reports of the run that named it. */
export type StatusOf = (className: string, method: string, testCase?: string | null) => TestStatus | null;

/** A row of the tree: the item the `Tree` draws, its status, and its children's rows. */
export type DiscoveryRow = { item: TreeItem; status: TestStatus | null; children: DiscoveryRow[] };

/** The item tree the `Tree` component takes: the rows' items, nested as the rows are. */
export function rowItem(row: DiscoveryRow): TreeItem {
  return { ...row.item, ...(row.children.length ? { children: row.children.map(rowItem) } : {}) };
}

/** Every row's status by its item id, including the folded class and namespace ones. */
export function rowStatuses(row: DiscoveryRow): Map<string, TestStatus | null> {
  const out = new Map<string, TestStatus | null>();
  const walk = (r: DiscoveryRow) => {
    out.set(r.item.id, r.status);
    r.children.forEach(walk);
  };
  walk(row);
  return out;
}

/** Folds statuses as the reference's class status does: failed beats passed beats skipped. */
function fold(statuses: readonly (TestStatus | null)[]): TestStatus | null {
  if (statuses.some((s) => s === "failed")) return "failed";
  if (statuses.some((s) => s === "passed")) return "passed";
  if (statuses.some((s) => s === "skipped")) return "skipped";
  return null;
}

/**
 * The rows under one project's node: namespace › class › test › case, the
 * reference's grouping. A discovery error is one row carrying it, as the
 * reference's project node does; never a fake empty tree.
 */
export function discoveryTree(project: DiscoveryProject, found: DotnetTestDiscovery, statusOf: StatusOf): DiscoveryRow {
  if (found.error)
    return { item: { id: `d:${project.project}:error`, label: found.error }, status: null, children: [] };
  return {
    item: { id: `d:${project.project}:root`, label: project.name },
    status: null,
    children: namespaceTrees(project.project, found.tests, statusOf),
  };
}

/** The namespace › class › test › case rows, statuses beside their items. */
function namespaceTrees(project: string, tests: readonly DiscoveredTest[], statusOf: StatusOf): DiscoveryRow[] {
  const sorted = [...tests].sort(
    (a, b) =>
      a.className.localeCompare(b.className) ||
      a.method.localeCompare(b.method) ||
      (a.case ?? "").localeCompare(b.case ?? "", undefined, { numeric: true }),
  );
  // namespace → class → method → its discovered rows, insertion-sorted by the sort above.
  const namespaces = new Map<string, Map<string, Map<string, DiscoveredTest[]>>>();
  for (const t of sorted) {
    const path = classPath(t.className);
    const namespace = path.length > 1 ? path[0]! : "";
    const className = path.length > 1 ? path.slice(1).join("+") : path[0]!;
    const classes = namespaces.get(namespace) ?? new Map<string, Map<string, DiscoveredTest[]>>();
    namespaces.set(namespace, classes);
    const methods = classes.get(className) ?? new Map<string, DiscoveredTest[]>();
    classes.set(className, methods);
    const cases = methods.get(t.method) ?? [];
    cases.push(t);
    methods.set(t.method, cases);
  }
  const out: DiscoveryRow[] = [];
  for (const [namespace, classes] of namespaces) {
    const fq = (className: string) => `${namespace ? `${namespace}.` : ""}${className}`;
    const classRows = [...classes.entries()].map(([className, methods]) => {
      const methodRows = [...methods.entries()].map(([method, rows]) => {
        // A case a run named carries its own status; a case named as its method is the method row itself.
        const caseRows = rows
          .filter((r) => r.case && r.case !== method)
          .map((r) => ({
            item: { id: `d:${project}:case:${namespace}:${className}:${method}:${r.case}`, label: r.case! },
            status: statusOf(fq(className), method, r.case),
            children: [],
          }));
        const status = statusOf(fq(className), method, null) ?? fold(caseRows.map((c) => c.status));
        return {
          item: { id: `d:${project}:test:${namespace}:${className}:${method}`, label: method },
          status,
          children: caseRows,
        };
      });
      return {
        item: { id: `d:${project}:class:${namespace}:${className}`, label: className },
        status: fold(methodRows.map((m) => m.status)),
        children: methodRows,
      };
    });
    // The global namespace has no level of its own, as the reference's classPath.
    if (!namespace) out.push(...classRows);
    else
      out.push({
        item: { id: `d:${project}:ns:${namespace}`, label: namespace },
        status: fold(classRows.map((c) => c.status)),
        children: classRows,
      });
  }
  return out;
}
