/**
 * GraphQL discovery's pure half, ported from `src/features/graphql/model.ts`:
 * which paths are schema files or graphql-config files, the definition
 * counts a schema's discovery summary reports, the config parsing that
 * groups files per config (and per project of a multi-project config),
 * and the request text query execution sends over the wire. The panel
 * reads the files; this module interprets them.
 */

/** The reference's `SCHEMA_EXTENSIONS`. */
const SCHEMA_EXTENSIONS = ["graphql", "graphqls", "gql"];

/** The reference's `CONFIG_NAMES`, graphql-config file names. */
export const CONFIG_NAMES = [
  "graphql.config.yml",
  "graphql.config.yaml",
  "graphql.config.json",
  "graphql.config.js",
  "graphql.config.ts",
  ".graphqlrc",
  ".graphqlrc.yml",
  ".graphqlrc.yaml",
  ".graphqlrc.json",
];

/** Definitions counted the way IDEA's "Schema discovery summary" reports them. */
export interface SchemaCounts {
  types: number;
  inputs: number;
  enums: number;
  directives: number;
}

/** The reference's `Endpoint` (`model.ts:43`): a name, its url and headers. */
export type Endpoint = { name: string; url: string; headers: Record<string, string> };

/** What a config declares for one schema, the reference's `ConfigScope`. */
type ConfigScope = {
  schema: string[];
  documents: string[];
  include: string[];
  exclude: string[];
  endpoints: Endpoint[];
};

/** The reference's `GraphQLConfig`, the part discovery reads. */
export type GraphQLConfig = ConfigScope & {
  projects: Array<ConfigScope & { name: string }>;
  dynamic: boolean;
};

/** One schema: the reference's `SchemaProject`, the fields this port reads. */
export type SchemaProject = {
  key: string;
  name: string | null;
  configPath: string | null;
  root: string;
  files: Array<{ path: string; relPath: string; counts: SchemaCounts | null }>;
  endpoints: Endpoint[];
  dynamic: boolean;
};

/** True for a file name the reference's `isSchemaFile` accepts. */
export function isSchemaFile(name: string): boolean {
  const dot = name.lastIndexOf(".");
  return dot > 0 && SCHEMA_EXTENSIONS.includes(name.slice(dot + 1).toLowerCase());
}

/** True for a graphql-config file name the reference's `isConfigFile` accepts. */
export function isConfigFile(name: string): boolean {
  return CONFIG_NAMES.includes(name);
}

/** Splits discovery's hits into schema files and config files, both relative and sorted. */
export function classifyGraphQLPaths(paths: readonly string[]): { schemaFiles: string[]; configFiles: string[] } {
  const seen = new Set(paths);
  const schemaFiles: string[] = [];
  const configFiles: string[] = [];
  for (const rel of seen) {
    const name = rel.split("/").pop() ?? rel;
    if (isConfigFile(name)) configFiles.push(rel);
    else if (isSchemaFile(name)) schemaFiles.push(rel);
  }
  return {
    schemaFiles: schemaFiles.sort((a, b) => a.localeCompare(b)),
    configFiles: configFiles.sort((a, b) => a.localeCompare(b)),
  };
}

/** Comments and strings blanked out, offsets kept (the reference's `codeOnly`). */
function codeOnly(text: string): string {
  const blank = (s: string) => s.replace(/[^\n]/g, " ");
  return text.replace(/"""[\s\S]*?"""|"(?:[^"\\\n]|\\.)*"|#[^\n]*/g, blank);
}

const DEFINITION =
  /\b(extend[ \t]+)?(type|interface|enum|input|union|scalar)[ \t]+([_A-Za-z]\w*)|\bdirective[ \t]+@([_A-Za-z]\w*)/g;

/**
 * A schema file's definition counts: type/interface/union/scalar as types,
 * input as inputs, enum as enums, directives separately, an `extend` never
 * counting twice, and none of it reading comments or strings.
 */
export function countDefinitions(text: string): SchemaCounts {
  const code = codeOnly(text);
  const counts: SchemaCounts = { types: 0, inputs: 0, enums: 0, directives: 0 };
  const defined = new Set<string>();
  for (const m of code.matchAll(DEFINITION)) {
    const [, extend, kind, name, directive] = m;
    if (directive) {
      counts.directives++;
      continue;
    }
    if (!kind || !name) continue;
    if (!extend && !defined.has(name)) {
      defined.add(name);
      if (kind === "input") counts.inputs++;
      else if (kind === "enum") counts.enums++;
      else counts.types++;
    }
  }
  return counts;
}

// --- config parsing (the reference's `parseYaml` / `parseConfig`) ------------------------------

type Value = string | Value[] | { [key: string]: Value };

/** The YAML a graphql-config uses: nested maps, `-` lists, scalars and flow lists. */
export function parseYaml(text: string): Value {
  const lines = text
    .split(/\r?\n/)
    .map((raw) => ({ indent: raw.search(/\S/), text: stripComment(raw).trim() }))
    .filter((l) => l.indent >= 0 && l.text && l.text !== "---");
  let i = 0;
  const isItem = (t: string) => t === "-" || t.startsWith("- ");

  function block(indent: number): Value {
    const line = lines[i];
    if (!line || line.indent < indent) return "";
    return isItem(line.text) ? list(line.indent) : map(line.indent);
  }

  function list(indent: number): Value[] {
    const out: Value[] = [];
    for (let line = lines[i]; line && line.indent === indent && isItem(line.text); line = lines[i]) {
      const rest = line.text.slice(1).trim();
      if (!rest) {
        i++;
        out.push(block(indent + 1));
      } else if (keyOf(rest)) {
        const inner = indent + line.text.length - rest.length;
        lines[i] = { indent: inner, text: rest };
        out.push(map(inner));
      } else {
        i++;
        out.push(scalar(rest));
      }
    }
    return out;
  }

  function map(indent: number): Value {
    const out: { [key: string]: Value } = {};
    for (let line = lines[i]; line && line.indent === indent; line = lines[i]) {
      const kv = keyOf(line.text);
      if (!kv) break;
      i++;
      const next = lines[i];
      const aligned = next?.indent === indent && isItem(next.text);
      out[kv.key] = kv.value ? scalar(kv.value) : aligned ? list(indent) : block(indent + 1);
    }
    return out;
  }

  return block(0);
}

function stripComment(line: string): string {
  let quote: string | null = null;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quote) {
      if (c === quote) quote = null;
    } else if (c === "'" || c === '"') quote = c;
    else if (c === "#" && (i === 0 || /\s/.test(line[i - 1] ?? ""))) return line.slice(0, i);
  }
  return line;
}

function keyOf(text: string): { key: string; value: string } | null {
  const m = /^("[^"]*"|'[^']*'|[^\s:'"](?:[^:]|:(?=\S))*?)\s*:(?:\s+(.*))?$/.exec(text);
  return m ? { key: unquote(m[1] ?? ""), value: m[2]?.trim() ?? "" } : null;
}

function scalar(text: string): Value {
  if (text.startsWith("[") && text.endsWith("]")) {
    const inner = text.slice(1, -1).trim();
    const items = inner.match(/(?:"[^"]*"|'[^']*'|\{[^}]*\}|[^,])+/g) ?? [];
    return items.map((s) => unquote(s.trim()));
  }
  return unquote(text);
}

function unquote(s: string): string {
  return s.length >= 2 && (s[0] === '"' || s[0] === "'") && s.at(-1) === s[0] ? s.slice(1, -1) : s;
}

function asStrings(v: unknown): string[] {
  if (typeof v === "string") return v ? [v] : [];
  if (Array.isArray(v)) return v.flatMap(asStrings);
  if (v && typeof v === "object") return Object.keys(v).filter((key, i) => i === 0 || !/^\w+$/.test(key));
  return [];
}

function asRecord(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}

function asHeaders(v: unknown): Record<string, string> {
  if (!v || typeof v !== "object" || Array.isArray(v)) return {};
  return Object.fromEntries(Object.entries(v).filter((e): e is [string, string] => typeof e[1] === "string"));
}

function asEndpoints(v: unknown): Endpoint[] {
  if (!v || typeof v !== "object" || Array.isArray(v)) return [];
  return Object.entries(v).flatMap(([name, e]): Endpoint[] => {
    if (typeof e === "string") return [{ name, url: e, headers: {} }];
    if (e && typeof e === "object" && !Array.isArray(e) && typeof (e as { url?: unknown }).url === "string") {
      const { url, headers } = e as { url: string; headers?: unknown };
      return [{ name, url, headers: asHeaders(headers) }];
    }
    return [];
  });
}

/** `raw`'s own settings; the schema and endpoints it leaves out come from `defaults`, as in IDEA. */
function configScope(raw: unknown, defaults?: ConfigScope): ConfigScope {
  const o = asRecord(raw);
  const globs = (...keys: string[]) => keys.flatMap((key) => asStrings(o[key]));
  const schema = globs("schema", "schemaPath");
  const { endpoints } = asRecord(o.extensions);
  return {
    schema: !schema.length && defaults ? defaults.schema : schema,
    documents: globs("documents"),
    include: globs("include", "includes"),
    exclude: globs("exclude", "excludes"),
    endpoints: !endpoints && defaults ? defaults.endpoints : asEndpoints(endpoints),
  };
}

const EMPTY_SCOPE: ConfigScope = { schema: [], documents: [], include: [], exclude: [], endpoints: [] };

/** Reads a graphql-config file (graphql-config v3+, and the legacy `schemaPath`). */
export function parseConfig(name: string, text: string): GraphQLConfig {
  if (/\.[cm]?[jt]s$/.test(name)) return { ...EMPTY_SCOPE, projects: [], dynamic: true };
  let data: unknown;
  try {
    data = name.endsWith(".json") || /^\s*\{/.test(text) ? JSON.parse(text) : parseYaml(text);
  } catch {
    return { ...EMPTY_SCOPE, projects: [], dynamic: false };
  }
  const top = configScope(data);
  const projects = Object.entries(asRecord(asRecord(data).projects));
  return {
    ...top,
    projects: projects.map(([project, raw]) => ({ ...configScope(raw, top), name: project })),
    dynamic: false,
  };
}

// --- grouping (the reference's `globToRegExp` / `discoverSchemas`) ------------------------------

/** `**`, `*`, `?` and `{a,b}` globs, matched against a `/`-separated relative path. */
export function globToRegExp(pattern: string): RegExp {
  const glob = pattern.replace(/^\.\//, "");
  let re = "";
  let braces = 0;
  for (let i = 0; i < glob.length; i++) {
    const c = glob.charAt(i);
    if (c === "*" && glob[i + 1] === "*") {
      i++;
      if (glob[i + 1] === "/") {
        i++;
        re += "(?:.*/)?";
      } else re += ".*";
    } else if (c === "*") re += "[^/]*";
    else if (c === "?") re += "[^/]";
    else if (c === "{" && glob.indexOf("}", i) > 0) {
      braces++;
      re += "(?:";
    } else if (c === "}" && braces) {
      braces--;
      re += ")";
    } else if (c === "," && braces) re += "|";
    else re += c.replace(/[.+^${}()|[\]\\]/g, "\\$&");
  }
  return new RegExp(`^${re}$`);
}

export function isUrl(pointer: string): boolean {
  return /^https?:\/\//i.test(pointer);
}

/** The schemas of a project, the reference's `discoverSchemas` (`model.ts:591-649`). */
export function discoverSchemas(
  root: string,
  configs: ReadonlyArray<{ relPath: string; config: GraphQLConfig }>,
  files: ReadonlyArray<{ path: string; relPath: string; counts: SchemaCounts | null }>,
): SchemaProject[] {
  if (!configs.length) {
    return [
      {
        key: "default",
        name: null,
        configPath: null,
        root,
        files: [...files].sort((a, b) => a.relPath.localeCompare(b.relPath)),
        endpoints: [],
        dynamic: false,
      },
    ];
  }
  return [...configs]
    .sort((a, b) => Number(a.config.dynamic) - Number(b.config.dynamic) || a.relPath.localeCompare(b.relPath))
    .flatMap(({ relPath, config }) => {
      const scopes = config.projects.length ? config.projects : [{ ...config, name: null }];
      return scopes.map((scope) => ({ relPath, config, scope }));
    })
    .map(({ relPath, config, scope }) => {
      const dir = relPath.includes("/") ? relPath.slice(0, relPath.lastIndexOf("/")) : "";
      const globs = scope.schema.filter((p) => !isUrl(p)).map(globToRegExp);
      return {
        key: scope.name === null ? relPath : `${relPath}:${scope.name}`,
        name: scope.name,
        configPath: `${root}/${relPath}`,
        root: dir ? `${root}/${dir}` : root,
        files: files
          .filter((f) => {
            const rel = dir ? (f.relPath.startsWith(`${dir}/`) ? f.relPath.slice(dir.length + 1) : null) : f.relPath;
            return rel !== null && globs.some((g) => g.test(rel));
          })
          .sort((a, b) => a.relPath.localeCompare(b.relPath)),
        endpoints: scope.endpoints,
        dynamic: config.dynamic,
      };
    });
}

// --- query execution (the reference's `httpRequestText` and result formatting) -------------------

/** A response size as IDEA's result header shows it: "286 bytes", "1.7 kb". */
export function formatSize(bytes: number): string {
  return bytes < 1024 ? `${bytes} bytes` : `${(bytes / 1024).toFixed(1)} kb`;
}

/** Errors in a GraphQL response body (`errors` array), 0 when it is not a GraphQL response. */
export function responseErrorCount(body: string | null): number {
  if (!body) return 0;
  try {
    const errors = (JSON.parse(body) as { errors?: unknown }).errors;
    return Array.isArray(errors) ? errors.length : 0;
  } catch {
    return 0;
  }
}

/** Pretty-prints a JSON body as the result pane shows it; other bodies are shown as received. */
export function formatBody(body: string | null): string {
  if (body === null) return "";
  try {
    return JSON.stringify(JSON.parse(body), null, 2);
  } catch {
    return body;
  }
}

/**
 * An `.http` request posting `query` to `endpoint`, the exact text the reference
 * sends through `http_execute` (`model.ts:832-841`, `store.ts:399`).
 */
export function httpRequestText(endpoint: Endpoint, query: string): string {
  const headers = { "Content-Type": "application/json", ...endpoint.headers };
  const body = JSON.stringify({ query }).replace(/"(?:[^"\\]|\\.)*"/g, (s) =>
    s.replace(/[{}]/g, (c) => (c === "{" ? "\\u007b" : "\\u007d")),
  );
  return [`POST ${endpoint.url}`, ...Object.entries(headers).map(([k, v]) => `${k}: ${v}`), "", body, ""].join("\n");
}
