/**
 * The reference's own parameter cases (`src/features/database/sql/sql.test.ts`,
 * describe "params"): which names each dialect finds in a statement, how
 * values bind into the text, and how a range of the bound text maps back to
 * the text it bound. The Database Output window's Parameters dialog and its
 * binding must answer the same, so the folded `./dbSqlParams` runs the same
 * cases.
 */
import { expect, test } from "nsh/test";
import { bindParams, findParams, lex, unbindRange } from "./dbSqlParams";

test("binds whole ClickHouse typed parameters without treating their types as names", () => {
  const sql = "select {value:UInt64}, {label: Nullable(String)}, '{skip:String}'";
  const params = findParams(sql, "clickhouse");
  expect(params.map((p) => p.name)).toEqual(["{value:UInt64}", "{label: Nullable(String)}"]);
  expect(bindParams(sql, params, { "{value:UInt64}": "12", "{label: Nullable(String)}": "'test'" })).toBe(
    "select 12, 'test', '{skip:String}'",
  );
});

test("finds parameters per dialect and binds values", () => {
  const names = (sql: string, driver: "sqlite" | "postgres" | "mysql" = "sqlite", n = 0) =>
    findParams(sql, driver, n).map((p) => p.name);
  expect(names("select * from t where a = :id and b = ? and c = ?3 and d = @x and e = '?' -- ?")).toEqual([
    ":id",
    "?1",
    "?3",
    "@x",
  ]);
  expect(names("select * from t where a = ? and b = ?", "sqlite", 2)).toEqual(["?3", "?4"]);
  expect(names("select @x := 1, @@version, ? from t", "mysql")).toEqual(["?1"]);
  expect(names("select j ? 'k', $1, a::int from t where b = :name", "postgres")).toEqual(["$1", ":name"]);
  const sql = "update t set a = :v where id = :id and b = :v";
  expect(bindParams(sql, findParams(sql, "sqlite"), { ":v": "'x'", ":id": " 3 " })).toBe(
    "update t set a = 'x' where id = 3 and b = 'x'",
  );
  expect(bindParams("select ?", findParams("select ?", "sqlite"), {})).toBe("select NULL");
});

test("maps a range of the bound text back to the text it bound", () => {
  const sql = "delete from t where :a = :bb and 1 = 1";
  const params = findParams(sql, "sqlite");
  const values = { ":a": "'xyz'", ":bb": "2" };
  const bound = bindParams(sql, params, values);
  const back = (part: string) => {
    const from = bound.indexOf(part);
    const r = unbindRange(params, values, from, from + part.length);
    return r && sql.slice(r.from, r.to);
  };
  expect(back("delete from t")).toBe("delete from t");
  expect(back("'xyz' = 2") === null).toBe(true);
  expect(back("and 1 = 1")).toBe("and 1 = 1");
});

test("the lexer drops comments and keeps string literals whole", () => {
  const sql = "select 'a?b', \"c\" -- :x\n/* :y */ from [t]";
  const toks = lex(sql, "sqlite").tokens;
  expect(toks.map((t) => t.text)).toEqual(["select", "'a?b'", ",", '"c"', "from", "[t]"]);
  expect(findParams(sql, "sqlite")).toEqual([]);
  const pg = lex("select $tag$ ? $tag$, E'\\'' from t", "postgres");
  expect(pg.tokens.map((t) => t.text)).toEqual(["select", "$tag$ ? $tag$", ",", "E'\\''", "from", "t"]);
});
