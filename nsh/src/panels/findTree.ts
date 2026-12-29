/**
 * The Find tree builder, as the reference's `findTree.ts` shapes it: file roots
 * flat and sorted by path (IDEA's default), each holding its match children.
 * The reference's incremental builder and Group By Directory mode are left
 * out: the panel rebuilds per search, and no toolbar switch exists to ask for
 * the grouped mode.
 */
export type LineMatch = { line: number; text: string; ranges: [number, number][]; textOffset: number };
export type FileMatches = { path: string; relPath: string; matches: LineMatch[] };

export type Node =
  | FileNode
  | {
      kind: "match";
      key: string;
      path: string;
      line: number;
      /** The line's text, leading whitespace trimmed. */
      text: string;
      /** The first range's column in the real line. */
      col: number;
      /** The match ranges, on the trimmed text. */
      ranges: Array<[number, number]>;
    };

export type FileNode = {
  kind: "file";
  key: string;
  path: string;
  relPath: string;
  name: string;
  dir: string;
  count: number;
  children: Node[];
};

const baseName = (path: string) => path.slice(path.lastIndexOf("/") + 1);
const dirOf = (rel: string) => {
  const i = rel.lastIndexOf("/");
  return i < 0 ? "" : rel.slice(0, i);
};

function fileNode(f: FileMatches): FileNode {
  const children: Node[] = f.matches.map((m) => {
    const lead = m.text.length - m.text.trimStart().length;
    const text = m.text.slice(lead).trimEnd();
    const first = m.ranges[0] ?? [0, 0];
    return {
      kind: "match",
      key: `m:${f.path}:${m.line}:${first[0] + m.textOffset}`,
      path: f.path,
      line: m.line,
      col: first[0] + m.textOffset,
      text,
      ranges: m.ranges
        .map(([s, e]) => [Math.max(0, s - lead), Math.min(text.length, e - lead)] as [number, number])
        .filter(([s, e]) => e > s),
    };
  });
  return {
    kind: "file",
    key: `f:${f.path}`,
    path: f.path,
    relPath: f.relPath,
    name: baseName(f.relPath),
    dir: dirOf(f.relPath),
    count: f.matches.reduce((n, m) => n + m.ranges.length, 0),
    children,
  };
}

/** The streamed files as file roots with match children, sorted by relative path. */
export function buildFindTree(files: readonly FileMatches[]): FileNode[] {
  return [...files].sort((a, b) => a.relPath.localeCompare(b.relPath)).map(fileNode);
}
