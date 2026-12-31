/**
 * The flame graph's pure shape: the reference's `flameLayout`,
 * `flameStep`, `matchingFrames` and `colorSlot` (`model.ts`), rectangles of a
 * tree layout with the focused node's ancestors shown full width above it.
 * Separate so the layout is testable without a backend.
 */
import type { Profile } from "./profilerTree";

export type FlameRect = {
  node: number;
  depth: number;
  /** 0..1 of the visible width. */
  x: number;
  width: number;
};

/**
 * Flame graph rectangles (root at depth 0, callees below their callers in
 * rows) for the subtree under `focus`, dropping those narrower than
 * `minWidth`. The focused node's ancestors are shown full width above it, as
 * in IDEA.
 */
export function flameLayout(profile: Profile, focus = 0, minWidth = 0.002): { rects: FlameRect[]; depth: number } {
  const nodes = profile.nodes;
  const rects: FlameRect[] = [];
  const parents = parentIndex(profile);
  const ancestors: number[] = [];
  for (let p = parents[focus]; p !== undefined && p >= 0; p = parents[p]) ancestors.unshift(p);
  ancestors.forEach((a, depth) => rects.push({ node: a, depth, x: 0, width: 1 }));
  const base = ancestors.length;
  const total = nodes[focus]?.total ?? 0;
  if (total <= 0) return { rects, depth: base };
  let maxDepth = base;
  const stack: Array<{ node: number; depth: number; x: number }> = [{ node: focus, depth: base, x: 0 }];
  while (stack.length) {
    const { node, depth, x } = stack.pop()!;
    const n = nodes[node]!;
    const width = (n.total ?? 0) / total;
    if (width < minWidth) continue;
    rects.push({ node, depth, x, width });
    maxDepth = Math.max(maxDepth, depth);
    let cx = x;
    for (const c of n.children) {
      stack.push({ node: c, depth: depth + 1, x: cx });
      cx += (nodes[c]!.total ?? 0) / total;
    }
  }
  return { rects, depth: maxDepth + 1 };
}

/**
 * Keyboard moves in the flame graph from the frame `node`: `deeper` to its
 * widest callee, `shallower` to its caller, `previous` / `next` to the
 * neighbouring frame on its row.
 */
export function flameStep(
  rects: readonly FlameRect[],
  node: number,
  move: "deeper" | "shallower" | "previous" | "next",
): number {
  const at = rects.find((r) => r.node === node);
  if (!at) return rects[0]?.node ?? node;
  switch (move) {
    case "deeper": {
      const inside = rects.filter((r) => r.depth === at.depth + 1 && r.x >= at.x && r.x < at.x + at.width);
      return inside.reduce<FlameRect | undefined>((a, r) => (!a || r.width > a.width ? r : a), undefined)?.node ?? node;
    }
    case "shallower":
      // A callee starts inside its caller's span.
      return rects.find((r) => r.depth === at.depth - 1 && r.x <= at.x && at.x < r.x + r.width)?.node ?? node;
    case "previous":
    case "next": {
      const row = rects.filter((r) => r.depth === at.depth).sort((a, b) => a.x - b.x);
      const i = row.indexOf(at) + (move === "next" ? 1 : -1);
      return row[i]?.node ?? node;
    }
  }
}

const parentCache = new WeakMap<Profile, Int32Array>();

/** Parent node of every node (-1 for the root). */
export function parentIndex(profile: Profile): Int32Array {
  let parents = parentCache.get(profile);
  if (parents) return parents;
  parents = new Int32Array(profile.nodes.length).fill(-1);
  profile.nodes.forEach((n, i) => n.children.forEach((c) => (parents![c] = i)));
  parentCache.set(profile, parents);
  return parents;
}

const lowerNamesCache = new WeakMap<Profile, string[]>();

/** Frame names lowercased once per profile; profiles are replaced, not mutated. */
function lowerFrameNames(profile: Profile): string[] {
  let names = lowerNamesCache.get(profile);
  if (!names) {
    names = profile.frames.map((f) => f.name.toLowerCase());
    lowerNamesCache.set(profile, names);
  }
  return names;
}

/** Frames whose name contains `query` (case-insensitive), or null when not searching. */
export function matchingFrames(profile: Profile, query: string): Set<number> | null {
  const q = query.trim().toLowerCase();
  if (!q) return null;
  const names = lowerFrameNames(profile);
  const out = new Set<number>();
  for (let i = 0; i < names.length; i++) {
    if (names[i]!.includes(q)) out.add(i);
  }
  return out;
}

/** Short file location of a frame: `index.js:12`. */
export function frameLocation(profile: Profile, frame: number): string | null {
  const f = profile.frames[frame];
  if (!f?.file) return null;
  const name = f.file.split(/[/\\]/).pop() ?? f.file;
  return f.line !== null ? `${name}:${f.line + 1}` : name;
}

/** Colour slot (1-4) of a frame name, stable across renders. */
export function colorSlot(name: string): number {
  let h = 0;
  for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) | 0;
  return (Math.abs(h) % 4) + 1;
}
