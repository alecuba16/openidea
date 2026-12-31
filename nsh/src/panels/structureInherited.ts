/**
 * Structure › Show Inherited: the members of each type's supertypes, ported
 * from the reference's `search/structure/inherited.ts` over the wire both
 * sides share (`lsp_type_hierarchy` "incoming" for the supertypes,
 * `doc_outline` of their files for the members).
 *
 * Kept from the reference (`inherited.ts:81-146`): nearest supertypes first,
 * up to `depth` levels, a member hidden by a nearer declaration of the same
 * name, constructors skipped, and the declaring supertype named (`owner`) so
 * the row can show `↑owner` as the reference's `SymbolRow` does
 * (`StructureView.tsx:162`). Java's by-signature hiding is left out: this
 * shell's outline does not carry the record components it needs, and name
 * hiding is what languages without overloading do anyway.
 */
import type { OutlineItem, Pos } from "./structureView";
import type { HierarchyItem } from "./hierarchy";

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
