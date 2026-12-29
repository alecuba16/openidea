/**
 * The fold tree the folding-level menus walk: `doc_folding` answers every
 * foldable range of the open buffer, and IDEA's "Expand to Level N" /
 * "Expand All to Level N" set the folded state by nesting level over it.
 */
export type FoldRange = { startLine: number; endLine: number };

const same = (a: FoldRange, b: FoldRange) => a.startLine === b.startLine && a.endLine === b.endLine;

/**
 * The innermost foldable range around `line` in `tree`, as the reference's
 * `expandToLevelEffects` picks the smallest region around the caret.
 */
function rootAround(tree: readonly FoldRange[], line: number): FoldRange | null {
  let root: FoldRange | null = null;
  for (const f of tree) {
    if (f.startLine < line && line <= f.endLine) {
      if (!root || f.endLine - f.startLine < root.endLine - root.startLine) root = f;
    }
  }
  return root;
}

/**
 * The folds that must stand after "Expand to Level N": every in-scope range at
 * depth 1..N expanded, every deeper one folded, as the reference's
 * `expandToLevelEffects` computes. `all` scopes the whole file; else only the
 * region around `line` counts. Folds outside the scope, a manual fold
 * selection among them, keep standing untouched.
 */
export function foldsAfterExpandToLevel(
  folded: readonly FoldRange[],
  tree: readonly FoldRange[],
  level: number,
  all: boolean,
  line: number,
): FoldRange[] {
  let scope: readonly FoldRange[];
  if (all) {
    scope = tree;
  } else {
    const root = rootAround(tree, line);
    // No region around the caret: nothing changes, the reference returns no effect.
    if (!root) return [...folded];
    scope = tree.filter((f) => f.startLine >= root.startLine && f.endLine <= root.endLine);
  }
  const keep = folded.filter((f) => !scope.some((r) => same(r, f)));
  const add = scope.filter((f) => {
    const depth = scope.filter((o) => o !== f && o.startLine <= f.startLine && f.endLine <= o.endLine).length + 1;
    return depth > level;
  });
  return [...keep, ...add].sort((a, b) => a.startLine - b.startLine || a.endLine - b.endLine);
}
