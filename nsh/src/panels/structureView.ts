/**
 * The Structure view's pure helpers: the sort menu, the view filters and the
 * query narrow-down, as the reference's `search/structure/outline.ts` has them.
 *
 * `doc_outline` borrows `visibility` from the syntax tree, so the visibility
 * options are offered only when some symbol carries one, as the reference
 * decides with the same helpers.
 */
export type Pos = { line: number; col: number };
export type Range = { start: Pos; end: Pos };
export type Visibility = "public" | "protected" | "package" | "private";

export type OutlineItem = {
  name: string;
  detail: string | null;
  kind: string;
  range: Range;
  selection_range: Range;
  children: OutlineItem[];
  /** Unknown for language-server symbols of languages without the notion. */
  visibility?: Visibility | null;
};

export type SortMode = "source" | "name" | "kind" | "visibility";

const VISIBILITY_RANK: Record<Visibility, number> = { public: 0, protected: 1, package: 2, private: 3 };

/** Rank for "Sort by Visibility": unknown counts as public, as the reference does. */
export const visibilityRank = (item: OutlineItem) => (item.visibility ? VISIBILITY_RANK[item.visibility] : 0);

/** Kinds the "Sort by Kind" menu groups together; the rest follow alphabetically. */
const KIND_ORDER = [
  "struct",
  "class",
  "interface",
  "trait",
  "enum",
  "typeAlias",
  "module",
  "namespace",
  "field",
  "property",
  "method",
  "function",
  "constructor",
  "constant",
  "variable",
  "enumMember",
  "typeParameter",
  "macro",
];

const kindRank = (kind: string) => {
  const at = KIND_ORDER.indexOf(kind);
  return at < 0 ? KIND_ORDER.length : at;
};

const compareNames = (a: OutlineItem, b: OutlineItem) =>
  a.name.localeCompare(b.name, undefined, { sensitivity: "base" });

/** Sorts every level; "source" leaves the outline as the server returned it. */
export function sortOutline(items: readonly OutlineItem[], mode: SortMode): OutlineItem[] {
  if (mode === "source") return items as OutlineItem[];
  const cmp =
    mode === "name"
      ? compareNames
      : mode === "kind"
        ? (a: OutlineItem, b: OutlineItem) =>
            kindRank(a.kind) - kindRank(b.kind) || a.kind.localeCompare(b.kind) || compareNames(a, b)
        : (a: OutlineItem, b: OutlineItem) => visibilityRank(a) - visibilityRank(b) || compareNames(a, b);
  return [...items].sort(cmp).map((item) => ({ ...item, children: sortOutline(item.children, mode) }));
}

const FIELD_KINDS = new Set(["field", "property"]);

export interface ViewFilter {
  /** IDEA's "Show Fields": fields and properties. */
  fields: boolean;
  /** IDEA's "Show Non-Public": private / protected / package symbols. */
  nonPublic: boolean;
}

/** Whether any symbol is a field or property. */
export function hasFields(items: readonly OutlineItem[]): boolean {
  return items.some((i) => FIELD_KINDS.has(i.kind) || hasFields(i.children));
}

/** Whether any symbol carries visibility (else the visibility options would do nothing). */
export function hasVisibility(items: readonly OutlineItem[]): boolean {
  return items.some((i) => !!i.visibility || hasVisibility(i.children));
}

/** Hides filtered-out symbols together with their members. */
export function applyViewFilter(items: readonly OutlineItem[], f: ViewFilter): OutlineItem[] {
  if (f.fields && f.nonPublic) return items as OutlineItem[];
  const out: OutlineItem[] = [];
  for (const item of items) {
    if (!f.fields && FIELD_KINDS.has(item.kind)) continue;
    if (!f.nonPublic && item.visibility && item.visibility !== "public") continue;
    out.push({ ...item, children: applyViewFilter(item.children, f) });
  }
  return out;
}

/**
 * The rows a query narrows to: a matching symbol with all its children, and a
 * non-matching one only for the matches among its descendants, as the
 * reference's narrow-down mode keeps the ancestors that lead to a match.
 */
export function narrowOutline(items: readonly OutlineItem[], query: string): OutlineItem[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return items as OutlineItem[];
  const walk = (list: readonly OutlineItem[]): OutlineItem[] => {
    const out: OutlineItem[] = [];
    for (const item of list) {
      const name = item.name.toLowerCase();
      if (words.every((word) => name.includes(word))) out.push(item);
      else {
        const children = walk(item.children);
        if (children.length) out.push({ ...item, children });
      }
    }
    return out;
  };
  return walk(items);
}
