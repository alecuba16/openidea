/** GraphQL discovery's pure half: file classification and definition counts. */
import { expect, test } from "nsh/test";
import { classifyGraphQLPaths, countDefinitions } from "./graphqlModel";

test("classifyGraphQLPaths splits schema files from config files and sorts both", () => {
  const out = classifyGraphQLPaths([
    "src/schema.graphql",
    "graphql.config.yml",
    "src/queries.graphql",
    "src/other.gql",
    ".graphqlrc",
    "src/main.rs",
    "README.graphqls",
    "src/schema.graphql",
  ]);
  expect(out.schemaFiles).toEqual(["README.graphqls", "src/other.gql", "src/queries.graphql", "src/schema.graphql"]);
  expect(out.configFiles).toEqual([".graphqlrc", "graphql.config.yml"]);
});

test("countDefinitions counts types, inputs, enums and directives", () => {
  const counts = countDefinitions(`
    # type Query in a comment: not counted
    type Query { hero: Character }
    type Character { name: String }
    input CharacterInput { name: String }
    enum Episode { NEWHOPE }
    directive @auth(role: String!) on FIELD_DEFINITION
    extend type Query { droid: Droid }
    scalar Time
    union Search = Character | Droid
  `);
  expect(counts).toEqual({ types: 4, inputs: 1, enums: 1, directives: 1 });
});

test("countDefinitions reads none of a schema wrapped in a block string", () => {
  const counts = countDefinitions('"""type Hidden { id: ID }""" type Real { id: ID }');
  expect(counts).toEqual({ types: 1, inputs: 0, enums: 0, directives: 0 });
});

test("countDefinitions counts an extension only once, not again as a definition", () => {
  const counts = countDefinitions("type Query { a: Int }\nextend type Query { b: Int }");
  expect(counts.types).toBe(1);
});

test("countDefinitions counts a redefinition of the same name once", () => {
  const counts = countDefinitions("type Query { a: Int }\ntype Query { b: Int }");
  expect(counts.types).toBe(1);
});
