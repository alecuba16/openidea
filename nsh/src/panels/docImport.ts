/**
 * The import statement row of a Python documentation page, ported from the
 * reference's `src/editor/lsp/semantic/python/importStatement.ts`: the module
 * this file already imports the symbol from, else the project module that
 * declares it. The reference builds it only for Python documents whose
 * declaration resolves (`docEntry` in `src/editor/lsp/hover.ts:563`), as this
 * port does; other languages' hover text carries no import to copy.
 */
import { call, invoke } from "../platform/ipc";

/** A declaration of the documentation entry's symbol: its file and range, as `lsp_goto` answers positions. */
type Declaration = { path: string; range: { start: { line: number; col: number } } };

const DECLARATION =
  /^(\s*)(?:((?:async\s+)?def\s+|class\s+|type\s+)([\p{L}_][\p{L}\p{N}_]*)|([\p{L}_][\p{L}\p{N}_]*)\s*(?::|=(?!=)))/u;
/** Blocks whose names are still the module's; the `__name__` one doesn't run on import. */
const MODULE_BLOCK = /^\s*(?:if(?!.*\b__name__\b)|elif|else|try|except|finally|with)\b/;

/** The name declared at `line`:`col`, if other modules can import it: not a member, a local or a parameter. */
export function importableNameAt(lines: readonly string[], line: number, col: number): string | null {
  const m = DECLARATION.exec(lines[line] ?? "");
  if (!m) return null;
  let indent = m[1]!.length;
  if (col < indent || col > indent + (m[2]?.length ?? 0)) return null;
  for (let i = line - 1; indent > 0 && i >= 0; i--) {
    const text = lines[i]!;
    const at = text.search(/[^\s]/);
    if (at < 0 || at >= indent || text[at] === "#") continue;
    if (!MODULE_BLOCK.test(text)) return null;
    indent = at;
  }
  return indent === 0 ? (m[3] ?? m[4]!) : null;
}

/** Every name an import binds with what it stands for, in order; relative ones keep their dots. */
export function pythonImports(source: string): [name: string, target: string][] {
  const out: [name: string, target: string][] = [];
  const lines = source.split(/\r\n?|\n/);
  for (let i = 0; i < lines.length; i++) {
    let text = lines[i]!;
    if (!/^\s*(?:from|import)\s/.test(text)) continue;
    // `from m import a, \` + `b` and `import os, \` + `sys`: one statement.
    while (text.trimEnd().endsWith("\\") && i + 1 < lines.length)
      text = text.trimEnd().slice(0, -1) + " " + lines[++i]!;
    text = text.replace(/#.*$/, "").trim();
    const from = /^from\s+(\S+)\s+import\s+([\s\S]*)$/.exec(text);
    if (from) {
      const module = from[1]!;
      let names = from[2]!;
      // `from m import (a,\n    b)`.
      if (names.includes("(")) {
        while (!names.includes(")") && i + 1 < lines.length) names += " " + lines[++i]!.replace(/#.*$/, "");
      }
      for (const part of names.replace(/[()]/g, "").split(",")) {
        const m = /^\s*(\w+)(?:\s+as\s+(\w+))?\s*$/.exec(part);
        if (!m || m[1] === "*") continue;
        out.push([m[2] ?? m[1]!, `${module}.${m[1]!}`]);
      }
      continue;
    }
    const imp = /^import\s+([\s\S]*)$/.exec(text);
    if (!imp) continue;
    for (const part of imp[1]!.split(",")) {
      const m = /^\s*([\w.]+)(?:\s+as\s+(\w+))?\s*$/.exec(part);
      if (!m) continue;
      const module = m[1]!;
      if (m[2]) out.push([m[2], module]);
      else {
        const root = module.split(".")[0]!;
        out.push([root, root]);
      }
    }
  }
  return out;
}

/** The dotted identifier chain ending at the token under `pos` (`np.array` from `np.array(...)`). */
export function pythonDottedChainAt(source: string, pos: number): string | null {
  if (pos < 0 || pos > source.length) return null;
  const isPart = (ch: string | undefined) => ch !== undefined && /[A-Za-z0-9_]/.test(ch);
  const isDigit = (ch: string | undefined) => ch !== undefined && /[0-9]/.test(ch);
  let at = -1;
  if (pos > 0 && isPart(source[pos - 1])) at = pos - 1;
  else if (pos < source.length && isPart(source[pos])) at = pos;
  if (at < 0) return null;
  let start = at;
  let end = at + 1;
  while (start > 0 && isPart(source[start - 1])) start--;
  while (end < source.length && isPart(source[end])) end++;
  if (isDigit(source[start])) return null;
  // Include the preceding segments of a member expression, up to the caret's segment.
  while (start > 0 && source[start - 1] === ".") {
    const p = start - 1;
    let s = p;
    while (s > 0 && isPart(source[s - 1])) s--;
    if (s === p || isDigit(source[s])) break;
    start = s;
  }
  const chain = source.slice(start, end);
  return /^[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)*$/.test(chain) ? chain : null;
}

/** The text between `range`'s start and end (0-based lines, UTF-16 columns), as the backend counts positions. */
function sliceRange(
  text: string,
  range: { start: { line: number; col: number }; end: { line: number; col: number } },
): string {
  const lineStarts = [0];
  for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) lineStarts.push(i + 1);
  const offset = (pos: { line: number; col: number }): number => (lineStarts[pos.line] ?? text.length) + pos.col;
  const from = Math.min(offset(range.start), text.length);
  const to = Math.min(offset(range.end), text.length);
  return text.substring(from, Math.max(from, to));
}

/**
 * `from pkg.mod import name` for the symbol at `pos` of `file`, declared at
 * `declaration`; null when it can't be imported by name. The declaration and
 * the file's text are asked lazily, as the reference resolves both only when
 * the row is shown.
 */
export async function pythonImportStatement(
  file: string,
  source: string,
  pos: number,
  declaration: () => Promise<Declaration | null>,
  readLines: (path: string) => Promise<string[] | null>,
  pythonModule: (path: string) => Promise<string | null>,
): Promise<string | null> {
  const chain = pythonDottedChainAt(source, pos);
  const loc = chain && (await declaration());
  const lines = loc && (await readLines(loc.path));
  const name = lines && importableNameAt(lines, loc.range.start.line, loc.range.start.col);
  if (!name) return null;
  const head = chain.split(".")[0]!;
  // A declaration of this file is not what an import of the same name binds.
  const imports = loc.path === file ? [] : pythonImports(source).filter(([local]) => local === head);
  const targets = [...new Set(imports.map(([, target]) => target + chain.slice(head.length)))];
  // Another name at the declaration: the symbol is a module, or its module renames an import.
  const names = targets.length ? targets.filter((t) => t.includes(".")) : [chain];
  if (!names.some((t) => t.slice(t.lastIndexOf(".") + 1) === name)) return null;
  const [target] = targets;
  // Imported from one of several modules, or by a relative import: where it is declared tells.
  const module =
    target && targets.length === 1 && !target.startsWith(".")
      ? target.slice(0, target.lastIndexOf("."))
      : await pythonModule(loc.path);
  return module ? `from ${module} import ${name}` : null;
}

/** The lines of `path`, as the backend reads it; null when it cannot be read. */
export async function readFileLines(path: string): Promise<string[] | null> {
  try {
    const text = await call(invoke<string>("fs_read_text", { path }));
    return text.split(/\r\n?|\n/);
  } catch {
    return null;
  }
}

/** The module of a Python file, as `nav_python_module` answers it. */
export async function navPythonModule(path: string): Promise<string | null> {
  try {
    return await call(invoke<string | null>("nav_python_module", { path }));
  } catch {
    return null;
  }
}

/** Slices a range of the source text, for the caret offset a caller passes. */
export const textAt = sliceRange;
