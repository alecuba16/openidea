/** GraphQL discovery's pure half: config parsing, grouping, and execution helpers. */
import { expect, test } from "nsh/test";
import {
  classifyGraphQLPaths,
  countDefinitions,
  discoverSchemas,
  formatBody,
  formatSize,
  globToRegExp,
  httpRequestText,
  parseConfig,
  responseErrorCount,
} from "./graphqlModel";

test("parseYaml reads the config grammar graphql-config uses", () => {
  const config = parseConfig(
    "graphql.config.yml",
    `
schema: schemas/*.graphql
documents: '**/*.graphql'
extensions:
  endpoints:
    default:
      url: http://localhost:4000/graphql
      headers:
        Authorization: Bearer tok
    bare: http://localhost:4001
`,
  );
  expect(config.schema).toEqual(["schemas/*.graphql"]);
  expect(config.documents).toEqual(["**/*.graphql"]);
  expect(config.endpoints).toEqual([
    { name: "default", url: "http://localhost:4000/graphql", headers: { Authorization: "Bearer tok" } },
    { name: "bare", url: "http://localhost:4001", headers: {} },
  ]);
});

test("parseConfig reads a multi-project config and its named projects", () => {
  const config = parseConfig(
    ".graphqlrc",
    `
projects:
  web:
    schema: web/schema.graphql
    extensions:
      endpoints:
        web: http://localhost:3000/graphql
  api:
    schema: api/schema.graphql
`,
  );
  expect(config.projects.map((p) => p.name)).toEqual(["web", "api"]);
  expect(config.projects[0].endpoints).toEqual([{ name: "web", url: "http://localhost:3000/graphql", headers: {} }]);
  expect(config.projects[1].endpoints).toEqual([]);
});

test("parseConfig reads a json config and marks a code config dynamic", () => {
  const json = parseConfig(
    "graphql.config.json",
    `{"schema": "schema.graphql", "extensions": {"endpoints": {"a": "http://x/graphql"}}}`,
  );
  expect(json.schema).toEqual(["schema.graphql"]);
  expect(json.endpoints[0].name).toBe("a");
  const code = parseConfig("graphql.config.js", "module.exports = {}");
  expect(code.dynamic).toBe(true);
});

test("globToRegExp matches the globs graphql-config accepts", () => {
  expect(globToRegExp("schemas/*.graphql").test("schemas/a.graphql")).toBe(true);
  expect(globToRegExp("schemas/*.graphql").test("schemas/sub/a.graphql")).toBe(false);
  expect(globToRegExp("**/*.graphql").test("deep/nest/a.graphql")).toBe(true);
  expect(globToRegExp("**/*.graphql").test("a.graphql")).toBe(true);
  expect(globToRegExp("{a,b}.graphql").test("b.graphql")).toBe(true);
});

test("discoverSchemas groups files per config, and defaults without one", () => {
  const files = [
    {
      path: "/p/schemas/one.graphql",
      relPath: "schemas/one.graphql",
      counts: { types: 1, inputs: 0, enums: 0, directives: 0 },
    },
    { path: "/p/other.graphql", relPath: "other.graphql", counts: { types: 2, inputs: 0, enums: 0, directives: 0 } },
  ];
  const withConfig = discoverSchemas(
    "/p",
    [{ relPath: "graphql.config.yml", config: parseConfig("graphql.config.yml", "schema: schemas/*.graphql") }],
    files,
  );
  expect(withConfig.length).toBe(1);
  expect(withConfig[0].configPath).toBe("/p/graphql.config.yml");
  expect(withConfig[0].files.map((f) => f.relPath)).toEqual(["schemas/one.graphql"]);

  const none = discoverSchemas("/p", [], files);
  expect(none.length).toBe(1);
  expect(none[0].name).toBe(null);
  expect(none[0].configPath).toBe(null);
  expect(none[0].files.map((f) => f.relPath)).toEqual(["other.graphql", "schemas/one.graphql"]);
});

test("httpRequestText writes the .http request the reference sends", () => {
  const text = httpRequestText(
    { name: "default", url: "http://localhost:4000/graphql", headers: { Authorization: "Bearer tok" } },
    "query { hero { name } }",
  );
  expect(text).toBe(
    [
      "POST http://localhost:4000/graphql",
      "Content-Type: application/json",
      "Authorization: Bearer tok",
      "",
      '{"query":"query \\u007b hero \\u007b name \\u007d \\u007d"}',
      "",
    ].join("\n"),
  );
});

test("responseErrorCount and formatBody read a GraphQL response", () => {
  expect(responseErrorCount('{"errors":[{"message":"nope"}]}')).toBe(1);
  expect(responseErrorCount('{"data":{}}')).toBe(0);
  expect(responseErrorCount("not json")).toBe(0);
  expect(formatBody('{"data":{"a":1}}')).toBe('{\n  "data": {\n    "a": 1\n  }\n}');
  expect(formatBody("not json")).toBe("not json");
  expect(formatSize(512)).toBe("512 bytes");
  expect(formatSize(2048)).toBe("2.0 kb");
});

test("classifyGraphQLPaths and countDefinitions stay as they were", () => {
  const out = classifyGraphQLPaths(["a.graphql", "graphql.config.yml", "main.rs"]);
  expect(out.schemaFiles).toEqual(["a.graphql"]);
  expect(out.configFiles).toEqual(["graphql.config.yml"]);
  expect(countDefinitions("type Query { hero: Character } input I { x: Int }")).toEqual({
    types: 1,
    inputs: 1,
    enums: 0,
    directives: 0,
  });
});
