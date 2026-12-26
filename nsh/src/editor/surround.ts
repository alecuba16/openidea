/**
 * Surround With (Alt+Cmd+T), the pure half ported from the reference's
 * `features/templates/live/surrounders.ts` and its live-template expander:
 * the per-language wrappers around the selection. `$SELECTION$` takes the
 * selected text (dedented by its first line's indent, re-indented by the
 * body's own tabs), `$END$` is the final caret, every other `$VAR$` resolves
 * to its `defaultValue` the way the reference's expander does: a quoted
 * placeholder like `"Exception"` keeps its inner text, an undeclared
 * variable expands to nothing.
 *
 * Every key the reference's table answers is ported: java, kotlin, python,
 * go, zig, rust, the JavaScript / TypeScript family and the shared C-family
 * set (c, cpp, csharp, swift, scala, dart, php, objective-c). None are left
 * out.
 */

export interface TemplateVariable {
  name: string;
  /** The variable's plain text, a quoted placeholder unquoted. */
  defaultValue?: string;
}

export interface Surrounder {
  id: string;
  description: string;
  body: string;
  variables?: TemplateVariable[];
  kind: "statement" | "expression";
}

/** The selection's shape, as the reference's `surroundersFor` gates on it. */
export interface SurroundSelection {
  /** The text covers whole lines (or is the statement / line at a caret). */
  lines: boolean;
  /** The text is a non-empty part of a single line. */
  inline: boolean;
}

type Def = Omit<Surrounder, "id" | "kind"> & { kind?: Surrounder["kind"] };

const v = (name: string, defaultValue?: string): TemplateVariable => ({ name, defaultValue });

function set(key: string, defs: Def[]): Surrounder[] {
  return defs.map((d, i) => ({ ...d, kind: d.kind ?? "statement", id: `${key}.${i}` }));
}

const braceBlock = (head: string) => `${head} {\n\t$SELECTION$\n}$END$`;
const region = (comment: string): Def => ({
  description: `${comment}region...${comment}endregion Comments`,
  body: `${comment}region $DESC$\n$SELECTION$\n${comment}endregion$END$`,
  variables: [v("DESC", '"Description"')],
});
const spacedRegion = (comment: string): Def => ({
  description: `${comment} region...${comment} endregion Comments`,
  body: `${comment} region $DESC$\n$SELECTION$\n${comment} endregion$END$`,
  variables: [v("DESC", '"Description"')],
});
const parens: Def = { description: "(expr)", body: "($SELECTION$)$END$", kind: "expression" };
const notParens: Def = { description: "!(expr)", body: "!($SELECTION$)$END$", kind: "expression" };

const java = set("java", [
  { description: "if", body: braceBlock("if ($COND$)") },
  { description: "if / else", body: "if ($COND$) {\n\t$SELECTION$\n} else {\n\t$END$\n}" },
  { description: "while", body: braceBlock("while ($COND$)") },
  { description: "do / while", body: "do {\n\t$SELECTION$\n} while ($COND$);$END$" },
  { description: "for", body: braceBlock("for ($INIT$; $COND$; $UPDATE$)") },
  {
    description: "try / catch",
    body: "try {\n\t$SELECTION$\n} catch ($EXC$ e) {\n\t$END$\n}",
    variables: [v("EXC", '"Exception"')],
  },
  { description: "try / finally", body: "try {\n\t$SELECTION$\n} finally {\n\t$END$\n}" },
  {
    description: "try / catch / finally",
    body: "try {\n\t$SELECTION$\n} catch ($EXC$ e) {\n\t$END$\n} finally {\n}",
    variables: [v("EXC", '"Exception"')],
  },
  { description: "synchronized", body: braceBlock("synchronized ($LOCK$)"), variables: [v("LOCK", '"this"')] },
  {
    description: "Runnable",
    body: "Runnable $NAME$ = new Runnable() {\n\tpublic void run() {\n\t\t$SELECTION$\n\t}\n};$END$",
    variables: [v("NAME", '"runnable"')],
  },
  { description: "{ }", body: "{\n\t$SELECTION$\n}$END$" },
  region("//"),
  parens,
  { description: "((Type)expr)", body: "(($TYPE$) $SELECTION$)$END$", kind: "expression" },
  notParens,
]);

const kotlin = set("kotlin", [
  { description: "if", body: braceBlock("if ($COND$)") },
  { description: "if / else", body: "if ($COND$) {\n\t$SELECTION$\n} else {\n\t$END$\n}" },
  { description: "while", body: braceBlock("while ($COND$)") },
  { description: "do / while", body: "do {\n\t$SELECTION$\n} while ($COND$)$END$" },
  { description: "for", body: braceBlock("for ($ITEM$ in $ITER$)") },
  {
    description: "try / catch",
    body: "try {\n\t$SELECTION$\n} catch (e: $EXC$) {\n\t$END$\n}",
    variables: [v("EXC", '"Exception"')],
  },
  { description: "try / finally", body: "try {\n\t$SELECTION$\n} finally {\n\t$END$\n}" },
  {
    description: "try / catch / finally",
    body: "try {\n\t$SELECTION$\n} catch (e: $EXC$) {\n\t$END$\n} finally {\n}",
    variables: [v("EXC", '"Exception"')],
  },
  { description: "{ } (function literal)", body: "{\n\t$SELECTION$\n}$END$" },
  { description: "run { }", body: braceBlock("run") },
  region("//"),
  parens,
  notParens,
]);

const js = set("js", [
  { description: "if", body: braceBlock("if ($COND$)") },
  { description: "if / else", body: "if ($COND$) {\n\t$SELECTION$\n} else {\n\t$END$\n}" },
  { description: "while", body: braceBlock("while ($COND$)") },
  { description: "do / while", body: "do {\n\t$SELECTION$\n} while ($COND$);$END$" },
  { description: "for", body: braceBlock("for (let $I$ = 0; $I$ < $N$; $I$++)"), variables: [v("I", '"i"')] },
  { description: "for...in", body: braceBlock("for (const $KEY$ in $OBJ$)"), variables: [v("KEY", '"key"')] },
  { description: "for...of", body: braceBlock("for (const $ITEM$ of $ITER$)"), variables: [v("ITEM", '"item"')] },
  { description: "try / catch", body: "try {\n\t$SELECTION$\n} catch (e) {\n\t$END$\n}" },
  { description: "try / finally", body: "try {\n\t$SELECTION$\n} finally {\n\t$END$\n}" },
  { description: "try / catch / finally", body: "try {\n\t$SELECTION$\n} catch (e) {\n\t$END$\n} finally {\n}" },
  { description: "{ }", body: "{\n\t$SELECTION$\n}$END$" },
  { description: "function", body: braceBlock("function $NAME$()") },
  region("//"),
  parens,
  notParens,
]);

const python = set("python", [
  { description: "if", body: "if $COND$:\n\t$SELECTION$\n$END$" },
  { description: "if / else", body: "if $COND$:\n\t$SELECTION$\nelse:\n\t$END$" },
  { description: "while", body: "while $COND$:\n\t$SELECTION$\n$END$" },
  { description: "for", body: "for $ITEM$ in $ITER$:\n\t$SELECTION$\n$END$" },
  {
    description: "try / except",
    body: "try:\n\t$SELECTION$\nexcept $EXC$:\n\t$END$",
    variables: [v("EXC", '"Exception"')],
  },
  { description: "try / finally", body: "try:\n\t$SELECTION$\nfinally:\n\t$END$" },
  {
    description: "try / except / finally",
    body: "try:\n\t$SELECTION$\nexcept $EXC$:\n\t$END$\nfinally:\n\tpass",
    variables: [v("EXC", '"Exception"')],
  },
  { description: "with", body: "with $EXPR$:\n\t$SELECTION$\n$END$" },
  { description: "def", body: "def $NAME$():\n\t$SELECTION$\n$END$" },
  spacedRegion("#"),
  parens,
  { description: "not (expr)", body: "not ($SELECTION$)$END$", kind: "expression" },
]);

const go = set("go", [
  { description: "if", body: braceBlock("if $COND$") },
  { description: "if / else", body: "if $COND$ {\n\t$SELECTION$\n} else {\n\t$END$\n}" },
  { description: "for", body: braceBlock("for $COND$") },
  { description: "func", body: "func() {\n\t$SELECTION$\n}()$END$" },
  { description: "{ }", body: "{\n\t$SELECTION$\n}$END$" },
  spacedRegion("//"),
  parens,
  notParens,
]);

const zig = set("zig", [
  { description: "if", body: braceBlock("if ($COND$)") },
  { description: "if / else", body: "if ($COND$) {\n\t$SELECTION$\n} else {\n\t$END$\n}" },
  { description: "while", body: braceBlock("while ($COND$)") },
  { description: "for", body: braceBlock("for ($ITER$) |$ITEM$|"), variables: [v("ITEM", '"item"')] },
  { description: "defer", body: braceBlock("defer") },
  { description: "test", body: braceBlock('test "$NAME$"'), variables: [v("NAME", '"name"')] },
  { description: "{ }", body: "{\n\t$SELECTION$\n}$END$" },
  region("//"),
  parens,
  notParens,
]);

const rust = set("rust", [
  { description: "if", body: braceBlock("if $COND$") },
  { description: "if / else", body: "if $COND$ {\n\t$SELECTION$\n} else {\n\t$END$\n}" },
  { description: "if let", body: braceBlock("if let $PAT$ = $EXPR$") },
  { description: "while", body: braceBlock("while $COND$") },
  { description: "loop", body: braceBlock("loop") },
  { description: "for", body: braceBlock("for $ITEM$ in $ITER$") },
  { description: "{ }", body: "{\n\t$SELECTION$\n}$END$" },
  { description: "unsafe { }", body: braceBlock("unsafe") },
  spacedRegion("//"),
  parens,
  notParens,
]);

/** The C-family languages without a dedicated set. */
const cLike = set("c", [
  { description: "if", body: braceBlock("if ($COND$)") },
  { description: "if / else", body: "if ($COND$) {\n\t$SELECTION$\n} else {\n\t$END$\n}" },
  { description: "while", body: braceBlock("while ($COND$)") },
  { description: "do / while", body: "do {\n\t$SELECTION$\n} while ($COND$);$END$" },
  { description: "{ }", body: "{\n\t$SELECTION$\n}$END$" },
  parens,
  notParens,
]);

/** The reference's `TS_LANGS`: the set sharing the JavaScript table. */
const TS_LANGS = ["typescript", "typescriptreact", "javascript", "javascriptreact", "vue", "svelte"];
/** The reference's C-family keys: the set sharing the `c` table. */
const C_LIKE = ["c", "cpp", "csharp", "swift", "scala", "dart", "php", "objective-c"];

const BY_LANGUAGE: Record<string, readonly Surrounder[]> = {
  java,
  kotlin,
  python,
  go,
  zig,
  rust,
  ...Object.fromEntries(TS_LANGS.map((l) => [l, js])),
  ...Object.fromEntries(C_LIKE.map((l) => [l, cLike])),
};

/**
 * The surrounders offered for a selection in `language`: the statement ones
 * when it covers whole lines, the expression ones when it is a part of a
 * single line, both when it is both (a whole single line).
 */
export function surroundersFor(language: string, sel: SurroundSelection): Surrounder[] {
  const all = BY_LANGUAGE[language] ?? [];
  const statements = sel.lines || !sel.inline ? all.filter((s) => s.kind === "statement") : [];
  const expressions = sel.inline ? all.filter((s) => s.kind === "expression") : [];
  return [...statements, ...expressions];
}

type Segment = { t: "text"; v: string } | { t: "var"; name: string } | { t: "end" } | { t: "selection" };

const VAR_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;

function parseBody(body: string): Segment[] {
  const out: Segment[] = [];
  let text = "";
  const flush = () => {
    if (text) out.push({ t: "text", v: text });
    text = "";
  };
  let i = 0;
  while (i < body.length) {
    const c = body[i];
    if (c !== "$") {
      text += c;
      i++;
      continue;
    }
    if (body[i + 1] === "$") {
      text += "$";
      i += 2;
      continue;
    }
    const close = body.indexOf("$", i + 1);
    const name = close > 0 ? body.slice(i + 1, close) : "";
    if (!VAR_NAME.test(name)) {
      text += c;
      i++;
      continue;
    }
    flush();
    if (name === "END") out.push({ t: "end" });
    else if (name === "SELECTION") out.push({ t: "selection" });
    else out.push({ t: "var", name });
    i = close + 1;
  }
  flush();
  return out;
}

function commonPrefix(a: string, b: string): string {
  let i = 0;
  while (i < a.length && i < b.length && a[i] === b[i]) i++;
  return a.slice(0, i);
}

/**
 * `$SELECTION$`'s lines with their old indent stripped, as the reference's
 * expander dedents them: by `indent` when every later line carries it, else
 * by the later lines' common prefix.
 */
function dedentSelection(text: string, indent: string | undefined): string[] {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  if (lines.length > 1 && lines[lines.length - 1]!.trim() === "") lines.pop();
  const rest = lines.slice(1).filter((l) => l.trim());
  let strip = indent ?? null;
  if (strip === null || rest.some((l) => !l.startsWith(strip!))) {
    const common = rest.length ? rest.map((l) => /^[ \t]*/.exec(l)![0]).reduce(commonPrefix) : "";
    strip = strip !== null ? commonPrefix(strip, common) : common;
  }
  return lines.map((l, i) => (i === 0 ? l.trimStart() : l.startsWith(strip!) ? l.slice(strip!.length) : l.trimStart()));
}

/** A variable's plain value: its default with a quoted placeholder unquoted. */
function variableValue(variables: readonly TemplateVariable[] | undefined, name: string): string {
  const defaultValue = variables?.find((x) => x.name === name)?.defaultValue;
  return defaultValue ? defaultValue.replace(/^"|"$/g, "") : "";
}

/**
 * Expands a surrounder around `selection`, inserted at `caretOffset`: the
 * wrapped text, and the caret where `$END$` was (or at the end when the body
 * has none, as the reference appends its final stop). `selectionIndent` is
 * the first selected line's indent, which the wrapped lines are re-indented
 * from. Null when the body takes no selection at all.
 */
export function applySurrounder(
  surrounder: Pick<Surrounder, "body" | "variables">,
  selection: string,
  caretOffset: number,
  selectionIndent?: string,
): { text: string; caret: number } | null {
  const segments = parseBody(surrounder.body);
  if (!segments.some((s) => s.t === "selection")) return null;
  const values = new Map<string, string>();
  for (const s of segments)
    if (s.t === "var" && !values.has(s.name)) values.set(s.name, variableValue(surrounder.variables, s.name));
  let text = "";
  let caret: number | null = null;
  for (const s of segments) {
    if (s.t === "text") text += s.v;
    else if (s.t === "end") caret ??= caretOffset + text.length;
    else if (s.t === "selection") {
      const lineStart = text.lastIndexOf("\n") + 1;
      const tabs = /^\t*/.exec(text.slice(lineStart))![0];
      const lines = dedentSelection(selection, selectionIndent);
      text += lines.map((l, i) => (i === 0 ? l : tabs + l)).join("\n");
    } else text += values.get(s.name) ?? "";
  }
  if (caret === null) caret = caretOffset + text.length;
  return { text, caret };
}
