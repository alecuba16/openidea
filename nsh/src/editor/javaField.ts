/**
 * The Java field declaration on a source line, named the way the java-debug
 * adapter expects it in a data breakpoint id (`pkg.Class#field`). Ported from
 * the reference's `fieldAt` (`src/features/debugger/breakpoints/symbols.ts`),
 * text-based (no PSI): good for ordinary declarations, which is what the
 * gutter toggle acts on. Fields are the only watchpoint source this port
 * names; the Variables-view path needs the paused frame's variables, which the
 * reference picks through its own debug state.
 */

interface LineState {
  block: boolean;
  textBlock: boolean;
}

/** Strips string/char literals, text blocks and comments so braces and keywords inside them don't count. */
function code(line: string, state: LineState): string {
  let out = "";
  for (let i = 0; i < line.length; i++) {
    const c = line[i]!;
    if (state.block) {
      if (c === "*" && line[i + 1] === "/") {
        state.block = false;
        i++;
      }
      continue;
    }
    if (state.textBlock) {
      if (c === "\\") i++;
      else if (line.startsWith('"""', i)) {
        state.textBlock = false;
        i += 2;
      }
      continue;
    }
    if (c === "/" && line[i + 1] === "/") break;
    if (c === "/" && line[i + 1] === "*") {
      state.block = true;
      i++;
      continue;
    }
    if (line.startsWith('"""', i)) {
      state.textBlock = true;
      out += '""';
      i += 2;
      continue;
    }
    if (c === '"' || c === "'") {
      const q = c;
      i++;
      while (i < line.length && line[i] !== q) i += line[i] === "\\" ? 2 : 1;
      out += q + q;
      continue;
    }
    out += c;
  }
  return out;
}

const CONTROL = new Set([
  "if",
  "for",
  "while",
  "switch",
  "catch",
  "return",
  "new",
  "throw",
  "else",
  "do",
  "try",
  "synchronized",
  "assert",
  "super",
  "this",
]);

/**
 * Enclosing types of `line` (outermost first), the package, and whether `line`
 * is directly in the body of a named type: not in a method, an anonymous class,
 * a comment or a text block.
 */
function javaContext(lines: readonly string[], line: number): { pkg: string; types: string[]; inTypeBody: boolean } {
  let pkg = "";
  const stack: Array<{ name: string | null; depth: number }> = [];
  let depth = 0;
  let pendingType: string | null = null;
  const state: LineState = { block: false, textBlock: false };
  for (let i = 0; i < line; i++) {
    const text = code(lines[i] ?? "", state);
    const p = /^\s*package\s+([\w.]+)/.exec(text);
    if (p) pkg = p[1]!;
    const t = /\b(?:class|interface|enum|record)\s+([A-Za-z_$][\w$]*)/.exec(text);
    if (t) pendingType = t[1]!;
    for (const c of text) {
      if (c === "{") {
        depth++;
        stack.push({ name: pendingType, depth });
        pendingType = null;
      } else if (c === "}") {
        while (stack.length && stack[stack.length - 1]!.depth >= depth) stack.pop();
        depth--;
      }
    }
  }
  // A type declared on the line itself (one-line `class A { void f() {} }`) is ignored.
  return {
    pkg,
    types: stack.filter((s) => s.name).map((s) => s.name!),
    inTypeBody: !state.block && !state.textBlock && stack.every((s) => s.name),
  };
}

function qualified(pkg: string, types: string[]): string | null {
  if (!types.length) return null;
  return (pkg ? `${pkg}.` : "") + types.join("$");
}

const JAVA_FIELD =
  /^\s*(?:@\w+(?:\([^)]*\))?\s+)*((?:(?:public|protected|private|static|final|volatile|transient)\s+)*)[\w<>,.?[\]\s]+?\s+([A-Za-z_$][\w$]*)\s*(?:=|;)/;

/** The field declared on `line` (0-based) as a persistent watchpoint id, or null; Java only. */
export function fieldAt(language: string, text: string, line: number): { dataId: string; label: string } | null {
  if (language !== "java") return null;
  const lines = text.split("\n");
  const stripped = code(lines[line] ?? "", { block: false, textBlock: false });
  if (stripped.includes("(") && !/=/.test(stripped.slice(0, stripped.indexOf("(")))) return null;
  const m = JAVA_FIELD.exec(stripped);
  if (!m) return null;
  const name = m[2]!;
  if (CONTROL.has(name) || /^\s*return\b/.test(stripped)) return null;
  const { pkg, types, inTypeBody } = javaContext(lines, line);
  const cls = qualified(pkg, types);
  // Only directly inside a type body (a local variable sits inside a method's braces).
  if (!cls || !inTypeBody) return null;
  return { dataId: `${cls}#${name}`, label: `${types[types.length - 1]}.${name}` };
}
