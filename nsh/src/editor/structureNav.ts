/**
 * Outline-based navigation: Next / Previous Method and Super Method, ported
 * from the reference's `editor/navigation/structureNav.ts`. The stops are the
 * outline's methods and types in document order, which `doc_outline` already
 * answers for the Structure window; Super Method walks the type hierarchy's
 * supertypes up to three levels looking for the caret's method.
 */
import type { OutlineItem, Pos } from "../panels/structureView";
import type { HierarchyItem } from "../panels/hierarchy";

const METHODS = new Set(["function", "method", "constructor"]);
const TYPES = new Set(["class", "interface", "struct", "enum", "trait", "module", "namespace"]);

/** Navigation stops of Next / Previous Method: methods and types, in document order. */
export function methodStops(outline: readonly OutlineItem[]): Pos[] {
  const out: Pos[] = [];
  const walk = (items: readonly OutlineItem[]) => {
    for (const i of items) {
      if (METHODS.has(i.kind) || TYPES.has(i.kind)) out.push(i.selection_range.start);
      walk(i.children);
    }
  };
  walk(outline);
  const key = (p: Pos) => p.line * 1e6 + p.col;
  return [...new Map(out.map((p) => [key(p), p])).values()].sort((a, b) => key(a) - key(b));
}

/** The next (dir 1) / previous (-1) stop from `caret`, comparing by line like IDEA. */
export function methodStop(outline: readonly OutlineItem[], caret: Pos, dir: 1 | -1): Pos | null {
  const stops = methodStops(outline);
  if (dir === 1) return stops.find((p) => p.line > caret.line) ?? null;
  for (let i = stops.length - 1; i >= 0; i--) {
    const p = stops[i]!;
    if (p.line < caret.line || (p.line === caret.line && p.col < caret.col)) return p;
  }
  return null;
}

const before = (a: Pos, b: Pos) => a.line < b.line || (a.line === b.line && a.col <= b.col);
const inside = (i: OutlineItem, p: Pos) => before(i.range.start, p) && before(p, i.range.end);

/** `beta(int)` (jdtls) and `beta` name the same method. */
export const baseName = (name: string) => name.replace(/\s*[(<].*$/, "");

/** The text between a signature's parentheses, respecting nested `()`, `<>` and `[]`. */
function parameterText(text: string): string | null {
  const open = text.indexOf("(");
  if (open < 0) return null;
  let depth = 0;
  let angle = 0;
  for (let i = open; i < text.length; i++) {
    const c = text[i]!;
    if (c === "<") angle++;
    else if (c === ">" && angle > 0) angle--;
    else if (angle > 0) continue;
    else if (c === "(") depth++;
    else if (c === ")" && --depth === 0) return text.slice(open + 1, i);
  }
  return null;
}

/** A parameter without its name (`String s` → `String`, `String args[]` → `String[]`). */
function parameterType(parameter: string): string {
  let text = parameter.replace(/\s+/g, " ").trim();
  if (!text) return "";
  text = text.replace(/^(?:(?:final|@[\w.]+(?:\([^)]*\))?)\s+)+/, "").trim();
  let angle = 0;
  let brackets = 0;
  let space = -1;
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (c === "<") angle++;
    else if (c === ">" && angle > 0) angle--;
    else if (c === "[") brackets++;
    else if (c === "]" && brackets > 0) brackets--;
    else if (c === " " && angle === 0 && brackets === 0) space = i;
  }
  if (space < 0) return text;
  const type = text.slice(0, space).trim();
  const name = text.slice(space + 1).trim();
  const dims = /^[\p{L}_$][\p{L}\p{N}_$]*(?:\[\])+$/u.exec(name)?.[0]?.replace(/^[\p{L}_$][\p{L}\p{N}_$]*/u, "");
  if (dims) return type + dims;
  return /^[\p{L}_$][\p{L}\p{N}_$]*$/u.test(name) ? type : text;
}

/** The parameter types of `text`, or null when it names no parameters. */
function parameterTypes(text: string): string[] | null {
  const raw = parameterText(text);
  if (raw === null) return null;
  const types: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i <= raw.length; i++) {
    const c = raw[i];
    if (i === raw.length || (c === "," && depth === 0)) {
      const type = parameterType(raw.slice(start, i));
      if (type) types.push(type);
      start = i + 1;
    } else if (c === "<" || c === "(" || c === "[") depth++;
    else if ((c === ">" || c === ")" || c === "]") && depth > 0) depth--;
  }
  return types;
}

/** How many parameters `signature` names; null when it names none. */
const parameterCount = (signature: string): number | null => parameterTypes(signature)?.length ?? null;

/**
 * The signature a server names a method with. jdtls writes it in the name
 * (`eat(String)`) and java-analyzer writes a bare name with the parameters in
 * `detail`; parameter names are dropped so both compare equal.
 */
export function methodSignature(name: string, detail?: string | null): string {
  const direct = parameterTypes(name);
  if (direct) return `${baseName(name)}(${direct.join(", ")})`;
  const fromDetail = detail?.trim().startsWith("(") ? parameterTypes(detail) : null;
  if (fromDetail) return `${baseName(name)}(${fromDetail.join(", ")})`;
  return name.replace(/\s*:.*$/, "").trim();
}

/** The signature of an outline method, from its `name` and the `detail` its server sends. */
export const outlineSignature = (item: OutlineItem): string => methodSignature(item.name, item.detail);

/** The outline node of the type declared at `item` (found by position). */
export function typeOf(outline: readonly OutlineItem[], item: HierarchyItem): OutlineItem | null {
  const at = item.selectionRange.start;
  const find = (items: readonly OutlineItem[]): OutlineItem | null => {
    for (const i of items) {
      if (TYPES.has(i.kind) && i.selection_range.start.line === at.line) return i;
      const deeper = inside(i, at) ? find(i.children) : null;
      if (deeper) return deeper;
    }
    return null;
  };
  return find(outline);
}

/**
 * Methods named `name` directly inside the type declared at `item`: the
 * overload with the same signature when the server names them with one, else
 * the overloads with the same parameter count (a generic base `save(T)` may
 * still be what `save(Order)` overrides).
 */
export function methodsInType(outline: readonly OutlineItem[], item: HierarchyItem, name: string): OutlineItem[] {
  const type = typeOf(outline, item);
  const bare = baseName(name);
  const named = type ? type.children.filter((c) => METHODS.has(c.kind) && baseName(c.name) === bare) : [];
  const exact = named.filter((c) => outlineSignature(c) === methodSignature(name));
  if (exact.length) return exact;
  const count = parameterCount(methodSignature(name));
  if (count === null) return named;
  return named.filter((c) => {
    const other = parameterCount(outlineSignature(c));
    return other === null || other === count;
  });
}

/**
 * Whether the type an item names declares `name`, or the outline cannot tell:
 * `null` when no type encloses it or the type lists no methods at all (Rust
 * nests methods under an `impl` block, which is no kind's child of the type).
 */
export function typeDefinesMethod(outline: readonly OutlineItem[], item: HierarchyItem, name: string): boolean | null {
  const type = typeOf(outline, item);
  if (!type) return null;
  if (!type.children.some((c) => METHODS.has(c.kind))) return null;
  return methodsInType(outline, item, name).length > 0;
}

/** What Super Method asks: the supertypes of a type, and an outline of a file. */
export interface SuperDeps {
  supertypes: (path: string, pos: Pos) => Promise<HierarchyItem[]>;
  outline: (path: string) => Promise<OutlineItem[]>;
}

export interface SuperMethod {
  location: { path: string; range: OutlineItem["selection_range"] };
  /** The supertype declaring it. */
  owner: HierarchyItem;
  method: OutlineItem;
}

/** Super methods of `method`, nearest level of supertypes first. */
export async function superMethodTargets(
  path: string,
  typePos: Pos,
  method: string,
  deps: SuperDeps,
  depth = 3,
): Promise<SuperMethod[]> {
  let level: Array<{ path: string; pos: Pos }> = [{ path, pos: typePos }];
  const seen = new Set<string>();
  for (let d = 0; d < depth && level.length; d++) {
    const next: Array<{ path: string; pos: Pos }> = [];
    const found: SuperMethod[] = [];
    // oxlint-disable-next-line no-await-in-loop -- levels are sequential; supertypes within a level parallel
    const allSupers = await Promise.all(
      level.map((t) =>
        deps.supertypes(t.path, t.pos).catch(() => {
          return [] as HierarchyItem[];
        }),
      ),
    );
    const pending: HierarchyItem[] = [];
    for (const supers of allSupers) {
      for (const s of supers) {
        const key = `${s.path}:${s.selectionRange.start.line}`;
        if (seen.has(key)) continue;
        seen.add(key);
        pending.push(s);
      }
    }
    // oxlint-disable-next-line no-await-in-loop -- levels are sequential; outlines within a level parallel
    const outlines = await Promise.all(pending.map((s) => deps.outline(s.path).catch(() => [] as OutlineItem[])));
    pending.forEach((s, i) => {
      const methods = methodsInType(outlines[i]!, s, method);
      if (methods.length)
        for (const m of methods)
          found.push({ location: { path: s.path, range: m.selection_range }, owner: s, method: m });
      else next.push({ path: s.path, pos: s.selectionRange.start });
    });
    if (found.length) return found;
    level = next;
  }
  return [];
}

/** The innermost method and type at the caret, for Super Method's root. */
export function memberAt(
  outline: readonly OutlineItem[],
  caret: Pos,
): { method: OutlineItem | null; type: OutlineItem | null } {
  let method: OutlineItem | null = null;
  let type: OutlineItem | null = null;
  let level: readonly OutlineItem[] = outline;
  for (;;) {
    const hit = level.find((i) => inside(i, caret));
    if (!hit) break;
    if (METHODS.has(hit.kind)) method = hit;
    else if (TYPES.has(hit.kind) && !method) type = hit;
    level = hit.children;
  }
  return { method, type };
}

/** Super methods of `method` as locations, for callers that only need where to jump. */
export async function superMethods(
  path: string,
  typePos: Pos,
  method: string,
  deps: SuperDeps,
  depth = 3,
): Promise<Array<{ path: string; range: OutlineItem["selection_range"] }>> {
  return (await superMethodTargets(path, typePos, method, deps, depth)).map((s) => s.location);
}
