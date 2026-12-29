/**
 * The Profiler call tree's pure shape: the reference's top-down tree of
 * `Profile.nodes`, heaviest child first, with the hottest path expanded on
 * open. Separate so the nesting is testable without a backend.
 */
import type { TreeItem } from "nsh/base";

export type ProfileFrame = { name: string; file: string | null; line: number | null; kind: string };

export type ProfileNode = {
  frame: number;
  total: number;
  selfWeight: number;
  children: number[];
};

export type Profile = {
  profiler: string;
  unit: string;
  mode: string;
  total: number | null;
  frames: ProfileFrame[];
  nodes: ProfileNode[];
  methods: unknown[];
  calls: unknown[];
};

/**
 * The call tree's items: the synthetic root's children as roots, each node's
 * children nested below it, as the reference's `CallTree` roots read.
 */
export function callTreeItems(profile: Profile): TreeItem[] {
  const roots = profile.nodes[0]?.children ?? [];
  const item = (node: number): TreeItem => {
    const n = profile.nodes[node];
    const frame = n ? profile.frames[n.frame] : undefined;
    return {
      id: `n:${node}`,
      label: frame?.name ?? "?",
      children: n && n.children.length ? n.children.map(item) : undefined,
    };
  };
  return roots.map(item);
}

/**
 * The node ids of the heaviest path from a node down, at most 30 deep: the
 * chain the reference expands when the tree opens.
 */
export function hottestPath(profile: Profile, start: number | undefined): string[] {
  const ids: string[] = [];
  let cur = start;
  for (let i = 0; cur !== undefined && i < 30; i++) {
    ids.push(`n:${cur}`);
    cur = profile.nodes[cur]?.children[0];
  }
  return ids;
}

/** The ids to expand when the tree opens: the first root's hottest path. */
export function initiallyExpanded(profile: Profile): string[] {
  const roots = profile.nodes[0]?.children ?? [];
  return hottestPath(profile, roots[0]);
}
