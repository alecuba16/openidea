/**
 * GraphQL discovery's pure half, ported from `src/features/graphql/model.ts`:
 * which paths are schema files or graphql-config files, and the definition
 * counts a schema's discovery summary reports. The panel reads the files;
 * this module interprets them.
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
