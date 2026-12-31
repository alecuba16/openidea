/**
 * The pure half of In-Editor Results (`placeInline`): an outcome's label
 * goes under the last line of the statement of its own text, an outcome
 * whose statement is no longer in the document drops, and two outcomes of
 * the same statement text claim the statements in order.
 */
import { expect, test } from "nsh/test";
import { placeInline } from "./dbInlineResults";

type Statement = { from: number; to: number; text: string };

const SQL = "select * from items where id = :id; update items set name = 'x' where id = :id";

test("each outcome's label sits at the end of its statement, on the same line", () => {
  const statements: Statement[] = [
    { from: 0, to: 34, text: "select * from items where id = :id" },
    { from: 36, to: 78, text: "update items set name = 'x' where id = :id" },
  ];
  const out = placeInline(statements, [{ statement: statements[0]!.text, text: "2 rows retrieved" }], SQL);
  expect(out).toEqual([
    {
      range: { start: { line: 0, column: 34 }, end: { line: 0, column: 34 } },
      label: "2 rows retrieved",
      labelClass: "text-fg-secondary",
    },
  ]);
});

test("a multiline statement's label sits under its last line", () => {
  const text = "select 1;\nselect 2\nunion select 3";
  const statements: Statement[] = [
    { from: 0, to: 9, text: "select 1" },
    { from: 10, to: 34, text: "select 2\nunion select 3" },
  ];
  const out = placeInline(statements, [{ statement: "select 2\nunion select 3", text: "1 row" }], text);
  // The statement's own end is a newline, so the label sits at the end of
  // the text before it, the last line the statement covers.
  expect(out[0]?.range).toEqual({ start: { line: 2, column: 14 }, end: { line: 2, column: 14 } });
  expect(out[0]?.label).toBe("1 row");
});

test("an outcome whose statement is no longer in the document drops", () => {
  const statements: Statement[] = [{ from: 0, to: 9, text: "select 1" }];
  const out = placeInline(
    statements,
    [
      { statement: "select 1", text: "1 row" },
      { statement: "select gone", text: "2 rows" },
    ],
    "select 1;",
  );
  expect(out).toHaveLength(1);
  expect(out[0]?.label).toBe("1 row");
});

test("two outcomes of the same statement text claim the statements in order", () => {
  const text = "select 1; select 1";
  const statements: Statement[] = [
    { from: 0, to: 8, text: "select 1" },
    { from: 10, to: 18, text: "select 1" },
  ];
  const out = placeInline(
    statements,
    [
      { statement: "select 1", text: "first" },
      { statement: "select 1", text: "second" },
    ],
    text,
  );
  expect(out.map((d) => d.label)).toEqual(["first", "second"]);
  expect(out.map((d) => d.range.start.column)).toEqual([8, 18]);
  expect(out.map((d) => d.range.start.line)).toEqual([0, 0]);
});
