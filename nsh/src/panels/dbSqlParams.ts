/**
 * Query parameters of console statements (`:id`, `?`, `?1`, `@name`, `$1`),
 * filled in before execution as IDEA does: each value is inserted as SQL
 * text, so strings carry their quotes. Folded from the reference's
 * `src/features/database/sql/params.ts` and its `lexer.ts` (dialect-aware
 * UTF-16 tokens: MySQL backticks and `#` comments, PostgreSQL dollar
 * quoting and nested comments, SQL Server and SQLite `[names]`, Snowflake
 * stages and `$$` strings, ClickHouse typed `{name: Type}` parameters), so
 * the Database Output window finds and binds the same parameters the
 * reference's console does, driver for driver.
 */
export type DbDriver =
  | "sqlite"
  | "postgres"
  | "mysql"
  | "sqlServer"
  | "clickhouse"
  | "snowflake"
  | "oracle"
  | "jdbc"
  | "duckdb";

export type TokenKind = "word" | "quoted" | "string" | "number" | "param" | "punct";

export interface Token {
  kind: TokenKind;
  /** Source text (quotes included for `quoted` / `string`). */
  text: string;
  from: number;
  to: number;
}

export interface Lexed {
  tokens: Token[];
  /** Comments; a caret at `to` is still inside line comments and unterminated block comments. */
  comments: Array<{ from: number; to: number; open: boolean }>;
}

const WORD_START = /[\p{L}_]/u;
const WORD_PART = /[\p{L}\p{N}_$]/u;
const STAGE_START = /[\p{L}_~%"]/u;
const STAGE_END = /[\s(),;']/;
const PATH_OWNER = /[\p{L}\p{N}_$)\]"']/u;
const TWO_CHAR = new Set(["::", "<=", ">=", "<>", "!=", "||", "->", "=>", ":="]);
const POSTGRES_TWO_CHAR = new Set(["&&", "@>", "<@", "?|", "?&"]);
const ORACLE_QUOTE_PAIRS: Record<string, string> = { "[": "]", "(": ")", "{": "}", "<": ">" };

function blockCommentEnd(text: string, from: number, nested: boolean): number {
  const end = text.indexOf("*/", from);
  if (!nested || end < 0) return end;
  const inner = text.indexOf("/*", from);
  if (inner < 0 || inner >= end) return end;
  let depth = 2;
  for (let i = inner + 2; i + 1 < text.length; i++) {
    if (text.startsWith("/*", i)) {
      depth++;
      i++;
    } else if (text.startsWith("*/", i)) {
      if (--depth === 0) return i;
      i++;
    }
  }
  return -1;
}

/** What must follow `--` for MySQL to read a comment. */
const blankOrControl = (c: string | undefined) => c === undefined || c <= " " || c === "\x7f";

export function lex(text: string, driver: DbDriver = "sqlite"): Lexed {
  const mysql = driver === "mysql";
  const clickhouse = driver === "clickhouse";
  const snowflake = driver === "snowflake";
  const duckdb = driver === "duckdb";
  const postgres = driver === "postgres";
  const sqlite = driver === "sqlite";
  const sqlServer = driver === "sqlServer";
  const tokens: Token[] = [];
  const comments: Lexed["comments"] = [];
  const n = text.length;
  let i = 0;
  const push = (kind: TokenKind, from: number, to: number) => {
    tokens.push({ kind, text: text.slice(from, to), from, to });
  };
  /** End of a quoted run starting at `i` (closing char doubled = escaped). */
  const quoted = (start: number, close: string, backslash: boolean): number => {
    let j = start + 1;
    while (j < n) {
      const c = text[j]!;
      if (backslash && c === "\\") j += 2;
      else if (c === close) {
        if (text[j + 1] === close) j += 2;
        else return j + 1;
      } else j++;
    }
    return n;
  };
  while (i < n) {
    const c = text[i]!;
    const next = text[i + 1];
    if (c === " " || c === "\t" || c === "\n" || c === "\r") {
      i++;
    } else if (
      (c === "-" && next === "-" && (!mysql || blankOrControl(text[i + 2]))) ||
      (c === "#" && mysql) ||
      (c === "/" && next === "/" && snowflake)
    ) {
      const end = text.indexOf("\n", i);
      const to = end < 0 ? n : end;
      comments.push({ from: i, to, open: true });
      i = to;
    } else if (c === "/" && next === "*") {
      const end = blockCommentEnd(text, i + 2, postgres || sqlServer || duckdb);
      const to = end < 0 ? n : end + 2;
      comments.push({ from: i, to, open: end < 0 });
      i = to;
    } else if ((postgres || duckdb) && (c === "E" || c === "e") && next === "'") {
      const to = quoted(i + 1, "'", true);
      push("string", i, to);
      i = to;
    } else if (c === "'") {
      const to = quoted(i, "'", mysql || clickhouse || snowflake);
      push("string", i, to);
      i = to;
    } else if (c === '"') {
      const to = quoted(i, '"', mysql || clickhouse);
      push(mysql ? "string" : "quoted", i, to);
      i = to;
    } else if (c === "`" && (mysql || clickhouse || sqlite)) {
      const to = quoted(i, "`", clickhouse);
      push("quoted", i, to);
      i = to;
    } else if (c === "[" && (sqlite || sqlServer) && text.includes("]", i)) {
      // An unclosed bracket (a name being typed) must not swallow the rest of the text.
      const to = sqlServer ? quoted(i, "]", false) : text.indexOf("]", i) + 1;
      push("quoted", i, to);
      i = to;
    } else if (c === "$" && (postgres || duckdb)) {
      const m = /^\$([\p{L}_][\p{L}\p{N}_]*)?\$/u.exec(text.slice(i, i + 64));
      if (m) {
        const tag = m[0];
        const close = text.indexOf(tag, i + tag.length);
        const to = close < 0 ? n : close + tag.length;
        push("string", i, to);
        i = to;
      } else {
        // `$1` (positional) and, in DuckDB, `$name` (named) parameters.
        let j = i + 1;
        while (j < n && (/\d/.test(text[j]!) || (duckdb && WORD_PART.test(text[j]!)))) j++;
        push("param", i, j);
        i = j;
      }
    } else if (c === "$" && snowflake) {
      if (next === "$") {
        const close = text.indexOf("$$", i + 2);
        const to = close < 0 ? n : close + 2;
        push("string", i, to);
        i = to;
      } else {
        // `$1` (positional column) / `$name` (session variable).
        let j = i + 1;
        while (j < n && WORD_PART.test(text[j]!)) j++;
        push(j > i + 1 ? "param" : "punct", i, j);
        i = j;
      }
    } else if (c === "@" && snowflake && next !== undefined && STAGE_START.test(next)) {
      // A stage reference with its path: `@stage/dir/file.csv`, `@~/x`, `@%table`.
      let j = i + 1;
      while (j < n && !STAGE_END.test(text[j]!)) j++;
      push("param", i, j);
      i = j;
    } else if (/\d/.test(c) || (c === "." && next !== undefined && /\d/.test(next))) {
      let j = i + 1;
      while (j < n && /[\d.eE_xXa-fA-F]/.test(text[j]!)) j++;
      push("number", i, j);
      i = j;
    } else if (WORD_START.test(c)) {
      let j = i + 1;
      while (j < n && WORD_PART.test(text[j]!)) j++;
      const delim = text[j + 1];
      if (driver === "oracle" && text[j] === "'" && delim && !/\s/.test(delim) && /^n?q$/i.test(text.slice(i, j))) {
        const close = text.indexOf((ORACLE_QUOTE_PAIRS[delim] ?? delim) + "'", j + 2);
        j = close < 0 ? n : close + 2;
        push("string", i, j);
      } else if (snowflake && text.startsWith("://", j)) {
        // A location of PUT / GET (`file:///tmp/data.csv`): one token, and its `//` no comment.
        while (j < n && !STAGE_END.test(text[j]!)) j++;
        push("param", i, j);
      } else push("word", i, j);
      i = j;
    } else if (
      (c === "?" || c === ":" || c === "@") &&
      next !== undefined &&
      WORD_START.test(next) &&
      !(c === ":" && text[i - 1] === ":") &&
      // Snowflake `col:path` (also after `)`, `]` and quotes) reads a VARIANT.
      !(c === ":" && snowflake && i > 0 && PATH_OWNER.test(text[i - 1]!))
    ) {
      let j = i + 1;
      while (j < n && WORD_PART.test(text[j]!)) j++;
      push("param", i, j);
      i = j;
    } else {
      const two = text.slice(i, i + 2);
      const pair = TWO_CHAR.has(two) || (postgres && POSTGRES_TWO_CHAR.has(two)) || (duckdb && two === "//");
      const len = two === "->" && text[i + 2] === ">" ? 3 : pair ? 2 : 1;
      push("punct", i, i + len);
      i += len;
    }
  }
  return { tokens, comments };
}

export interface SqlParam {
  /** Shown in the dialog and the key of its value (`:id`, `?2`). */
  name: string;
  from: number;
  to: number;
  /** A bare `?`, numbered in order. */
  positional?: boolean;
}

/** Parameters of `text`; bare `?` are numbered from `numbered + 1` (earlier statements' count). */
export function findParams(text: string, driver: DbDriver, numbered = 0): SqlParam[] {
  const toks = lex(text, driver).tokens;
  const out: SqlParam[] = [];
  let positional = numbered;
  let typedEnd = -1;
  toks.forEach((t, i) => {
    if (t.from < typedEnd) return;
    if (driver === "clickhouse" && t.kind === "punct" && t.text === "{") {
      const end = toks.slice(i + 1).find((candidate) => candidate.kind === "punct" && candidate.text === "}");
      const name = end ? text.slice(t.from, end.to) : "";
      if (end && /^\{[A-Za-z_][A-Za-z0-9_]*\s*:\s*[^{}]+\}$/.test(name)) {
        out.push({ name, from: t.from, to: end.to });
        typedEnd = end.to;
        return;
      }
    }
    if (t.kind === "param") {
      // MySQL `@var` / `@@var` are session variables.
      if (driver === "mysql" && t.text.startsWith("@")) return;
      // T-SQL variables: the script's own locals, `@@` functions and the named
      // arguments of an `EXEC` are not parameters to fill in.
      if (driver === "sqlServer" && t.text.startsWith("@")) return;
      // Snowflake `@stage` references, `$1` columns, `$name` session variables and `file://` locations.
      if (driver === "snowflake" && /^[@$]|^\w+:\/\//.test(t.text)) return;
      // PostgreSQL's only `@` is the absolute-value operator; Oracle's `@` names a
      // database link. Neither dialect has `@name` parameters.
      if ((driver === "postgres" || driver === "oracle") && t.text.startsWith("@")) return;
      if (toks[i - 1]?.text === "@") return;
      out.push({ name: t.text, from: t.from, to: t.to });
    } else if (t.kind === "punct" && t.text === "?" && driver !== "postgres") {
      // PostgreSQL's `?` is a jsonb operator; its parameters are `$1`.
      const nx = toks[i + 1];
      if (nx?.kind === "number" && nx.from === t.to) out.push({ name: `?${nx.text}`, from: t.from, to: nx.to });
      else out.push({ name: `?${++positional}`, from: t.from, to: t.to, positional: true });
    }
  });
  return out;
}

/** `text` with each parameter replaced by its value (empty: `NULL`). */
export function bindParams(
  text: string,
  params: readonly SqlParam[],
  values: Readonly<Record<string, string>>,
): string {
  let out = "";
  let at = 0;
  for (const p of params) {
    out += text.slice(at, p.from) + boundValue(p, values);
    at = p.to;
  }
  return out + text.slice(at);
}

const boundValue = (p: SqlParam, values: Readonly<Record<string, string>>) => values[p.name]?.trim() || "NULL";

/**
 * The range `from..to` of `bindParams`' output in the text it bound, for
 * marking it in the editor; `null` when it overlaps a bound value.
 */
export function unbindRange(
  params: readonly SqlParam[],
  values: Readonly<Record<string, string>>,
  from: number,
  to: number,
): { from: number; to: number } | null {
  /** Bound offset minus unbound offset, past the parameters seen so far. */
  let shift = 0;
  let start: number | undefined;
  for (const p of params) {
    const boundFrom = p.from + shift;
    const boundTo = boundFrom + boundValue(p, values).length;
    if (from < boundTo && to > boundFrom) return null;
    if (start === undefined && from <= boundFrom) start = from - shift;
    if (to <= boundFrom) return { from: start!, to: to - shift };
    shift = boundTo - p.to;
  }
  return { from: start ?? from - shift, to: to - shift };
}
