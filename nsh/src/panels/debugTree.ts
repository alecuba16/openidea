/**
 * The Debug Variables tree's pure shape: the selected frame's variables as
 * roots, each expandable variable's children lazy below it, as the reference's
 * Variables pane nests. Children arrive only on expand, from
 * `debug_variables(reference)`, so the panel owns the loaded map and passes it
 * in; separate so the shape is testable without a backend.
 */
import type { TreeItem } from "nsh/base";

export type DebugVariable = {
  name: string;
  value: string;
  typeName: string | null;
  variablesReference: number;
  lazy?: boolean;
};

/** One variable's id: its place in the tree, as the reference's row keys. */
export function variableId(path: string): string {
  return `v:${path}`;
}

/** The path a child row's id carries: `0/1` is the second child of the first root. */
export function childPath(path: string, index: number): string {
  return `${path}/${index}`;
}

/**
 * The tree the pane draws: each variable a root or a child of its parent's
 * loaded children. A variable with children still to fetch is `expandable`,
 * which the Tree keeps expandable without rows yet.
 */
export function variableItems(
  roots: readonly DebugVariable[],
  childrenOf: (path: string) => readonly DebugVariable[] | undefined,
): TreeItem[] {
  const items = (vars: readonly DebugVariable[], path: string): TreeItem[] =>
    vars.map((v, index) => {
      const own = path ? `${path}/${index}` : `${index}`;
      const children = childrenOf(own);
      const fetched = children ? { children: items(children, own) } : {};
      const expandable = v.variablesReference > 0 ? { expandable: true } : {};
      return {
        id: variableId(own),
        label: v.name,
        ...fetched,
        ...expandable,
      };
    });
  return items(roots, "");
}

/** The path part of a row's id, as `childPath` built it: `/0/1` back to `0/1`. */
export function pathOf(id: string): string {
  return id.startsWith("v:") ? id.slice(2).replace(/^\//, "") : "";
}
