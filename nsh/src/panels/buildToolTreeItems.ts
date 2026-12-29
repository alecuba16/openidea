/**
 * The build panels' shared tree shape: the same node graph the desktop
 * `build-tools` views walk, as the shell `Tree`'s `items`. Separate so the
 * nesting is testable without a backend.
 */
import type { TreeItem } from "nsh/base";

/**
 * The TreeItems of `roots`: each node's children nested under it, the whole
 * level in one place. A node the walker gives no children stays a plain leaf,
 * unless `expandableOf` marks it (a lazy folder, whose level loads on demand).
 */
export function buildTreeItems<Node>(
  roots: readonly Node[],
  childrenOf: (node: Node) => Node[] | null,
  keyOf: (node: Node) => string,
  labelOf: (node: Node) => string,
  expandableOf?: (node: Node) => boolean,
): TreeItem[] {
  const itemOf = (node: Node): TreeItem => {
    const kids = childrenOf(node);
    if (kids?.length) return { id: keyOf(node), label: labelOf(node), children: kids.map(itemOf) };
    return { id: keyOf(node), label: labelOf(node), ...(expandableOf?.(node) ? { expandable: true } : {}) };
  };
  return roots.map(itemOf);
}
