/**
 * Structure › Show Inherited: the members of each type's supertypes, ported
 * from the reference's `search/structure/inherited.ts` over the wire both
 * sides share (`lsp_type_hierarchy` "incoming" for the supertypes,
 * `doc_outline` of their files for the members). Python does not go through
 * either: its servers declare no `typeHierarchyProvider`, so the reference
 * answers from the IDE's inheritance graph (`inheritanceGraph.ts`), and this
 * port reads the same graph from `nav_inheritance`, one entry per project
 * class with its base names (`ClassInheritance`).
 *
 * Kept from the reference (`inherited.ts:81-146`): nearest supertypes first,
 * up to `depth` levels, a member hidden by a nearer declaration of the same
 * name, constructors skipped, and the declaring supertype named (`owner`) so
 * the row can show `↑owner` as the reference's `SymbolRow` does
 * (`StructureView.tsx:162`). Java's by-signature hiding is left out: this
 * shell's outline does not carry the record components it needs, and name
 * hiding is what languages without overloading do anyway. The graph's
 * import-binding resolution is reduced to the reference's `exact` rule (a
 * base declared in the same file, else a name only one project class has),
 * the cases its `resolve` answers without reading imports.
 */
import type { OutlineItem, Pos } from "./structureView";
import type { HierarchyItem } from "./hierarchy";

/** A class of the project's inheritance graph, the wire's `ClassInheritance`. */
export type PythonClass = {
  path: string;
  line: number;
  col: number;
  name: string;
  bases: string[];
};

/** A member a supertype declares: the row's symbol, and where it comes from. */
export interface InheritedMember {
  item: OutlineItem;
  /** File declaring the member, for navigation. */
  path: string;
  /** The supertype's name. */
  owner: string;
}

export interface InheritedDeps {
  supertypes: (path: string, pos: Pos) => Promise<HierarchyItem[]>;
  outline: (path: string) => Promise<OutlineItem[]>;
}

const SKIPPED = new Set(["constructor"]);

const TYPE_KINDS = new Set(["class", "interface", "struct", "enum", "trait", "typeAlias"]);

/** `baseName`: a symbol's name without its parameter list. */
const baseName = (name: string) => name.replace(/\s*[(<].*$/, "");

/** Key of a type in the current file: its identifier's position, as `typeKey`. */
export const typeKey = (item: OutlineItem) => `${item.selection_range.start.line}:${item.selection_range.start.col}`;

/** Every type declared in `items`, nested ones included, as `typesIn`. */
export function typesIn(items: readonly OutlineItem[], out: OutlineItem[] = []): OutlineItem[] {
  for (const i of items) {
    if (TYPE_KINDS.has(i.kind)) out.push(i);
    typesIn(i.children, out);
  }
  return out;
}

/*
 * Python's inheritance graph, the reference's `InheritanceIndex` reduced to
 * its name maps (inheritanceGraph.ts:283-300): classes by name, by path, and
 * the same-file-first `exact` lookup its `resolve` answers without imports.
 */
export interface PythonGraph {
  byName: Map<string, PythonClass[]>;
  byPath: Map<string, PythonClass[]>;
}

export function pythonGraph(classes: readonly PythonClass[]): PythonGraph {
  const byName = new Map<string, PythonClass[]>();
  const byPath = new Map<string, PythonClass[]>();
  for (const cls of classes) {
    let names = byName.get(cls.name);
    if (!names) byName.set(cls.name, (names = []));
    names.push(cls);
    let paths = byPath.get(cls.path);
    if (!paths) byPath.set(cls.path, (paths = []));
    paths.push(cls);
  }
  return { byName, byPath };
}

/** The graph's class declared on `pos`'s line in `path`, the reference's `classAt` (pythonHierarchy.ts:44-47). */
export function classAt(graph: PythonGraph, path: string, pos: Pos): PythonClass | null {
  const onLine = (graph.byPath.get(path) ?? []).filter((c) => c.line === pos.line);
  return onLine.find((c) => c.col === pos.col) ?? (onLine.length === 1 ? onLine[0]! : null);
}

/** A base name's declarations, the reference's `exact` rule plus its unique-name fallback (inheritanceGraph.ts:292-296, 428-433): same file first, else a name only one class has. */
function resolveBase(graph: PythonGraph, name: string, from: string): PythonClass[] {
  const found = graph.byName.get(name) ?? [];
  const exact =
    found.length <= 1
      ? found.filter((c) => c.path === from)
      : (graph.byPath.get(from) ?? []).filter((c) => c.name === name);
  if (exact.length) return exact;
  return found.length === 1 ? found : [];
}

/** A graph class as the hierarchy item the generic walk takes, the reference's `classItem` (pythonHierarchy.ts:51-60). */
function classItem(cls: PythonClass): HierarchyItem {
  const range = { start: { line: cls.line, col: cls.col }, end: { line: cls.line, col: cls.col + cls.name.length } };
  return {
    name: cls.name,
    kind: "class",
    detail: null,
    path: cls.path,
    range,
    selectionRange: range,
    fromRanges: [],
  };
}

/**
 * The supertypes of the type at `pos` in `path`, from the graph, as the
 * reference's `pythonSupertypeItems` (pythonHierarchy.ts:68-73) feeds the same
 * walk the language server's hierarchy does.
 */
export function pythonSupertypes(graph: PythonGraph, path: string, pos: Pos): HierarchyItem[] {
  const cls = classAt(graph, path, pos);
  if (!cls) return [];
  const out: HierarchyItem[] = [];
  for (const base of cls.bases) {
    for (const decl of resolveBase(graph, base, cls.path)) out.push(classItem(decl));
  }
  return out;
}

/** The type declared at `at` in `outline` (matched by its identifier's line), as `typeAt`. */
function typeAt(outline: readonly OutlineItem[], at: Pos): OutlineItem | null {
  for (const i of outline) {
    if (TYPE_KINDS.has(i.kind) && i.selection_range.start.line === at.line) return i;
    if (i.range.start.line <= at.line && at.line <= i.range.end.line) {
      const deeper = typeAt(i.children, at);
      if (deeper) return deeper;
    }
  }
  return null;
}

/**
 * Inherited members of `type` (declared in `path`), nearest supertypes first,
 * up to `depth` levels, as the reference's `inheritedMembers`.
 */
export async function inheritedMembers(
  path: string,
  type: OutlineItem,
  deps: InheritedDeps,
  depth = 6,
): Promise<InheritedMember[]> {
  const own = new Set(type.children.map((m) => baseName(m.name)));
  const out: InheritedMember[] = [];
  const seen = new Set<string>();
  const outlines = new Map<string, Promise<OutlineItem[]>>();
  const outlineOf = (p: string) => {
    let o = outlines.get(p);
    if (!o) outlines.set(p, (o = deps.outline(p).catch(() => [] as OutlineItem[])));
    return o;
  };
  let level: Array<{ path: string; pos: Pos }> = [{ path, pos: type.selection_range.start }];
  for (let d = 0; d < depth && level.length; d++) {
    const next: Array<{ path: string; pos: Pos }> = [];
    // oxlint-disable-next-line no-await-in-loop -- levels are sequential, as the reference walks them
    const supersLists = await Promise.all(
      level.map((t) => deps.supertypes(t.path, t.pos).catch(() => [] as HierarchyItem[])),
    );
    const toOutline: HierarchyItem[] = [];
    for (const supers of supersLists) {
      for (const s of supers) {
        const key = `${s.path}:${s.selectionRange.start.line}`;
        if (seen.has(key)) continue;
        seen.add(key);
        next.push({ path: s.path, pos: s.selectionRange.start });
        toOutline.push(s);
      }
    }
    // oxlint-disable-next-line no-await-in-loop -- outlines within a level are parallel
    const outlineLists = await Promise.all(toOutline.map((s) => outlineOf(s.path)));
    toOutline.forEach((s, i) => {
      const decl = typeAt(outlineLists[i]!, s.selectionRange.start);
      const declared: string[] = [];
      for (const m of decl?.children ?? []) {
        const k = baseName(m.name);
        if (SKIPPED.has(m.kind) || TYPE_KINDS.has(m.kind) || own.has(k)) continue;
        declared.push(k);
        out.push({ item: m, path: s.path, owner: baseName(s.name) });
      }
      declared.forEach((n) => own.add(n));
    });
    level = next;
  }
  return out;
}
