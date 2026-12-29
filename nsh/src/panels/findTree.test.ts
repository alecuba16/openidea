/** The Find tree builder, as the reference's `findTree.ts` shapes it (flat mode). */
import { expect, test } from "nsh/test";
import { buildFindTree, type FileMatches } from "./findTree";

const lm = (line: number, text: string, ranges: [number, number][], textOffset = 0) => ({
  line,
  text,
  ranges,
  textOffset,
});

test("buildFindTree groups matches under files sorted by relative path", () => {
  const nodes = buildFindTree([
    { path: "/r/b.rs", relPath: "src/b.rs", matches: [lm(3, "let x = f();", [[7, 8]])] },
    { path: "/r/a.rs", relPath: "a.rs", matches: [lm(0, "  a()", [[2, 3]], 2)] },
  ]);
  expect(nodes.map((n) => n.key)).toEqual(["f:/r/a.rs", "f:/r/b.rs"]);
  const a = nodes[0]!;
  if (a.kind !== "file") throw new Error("expected a file node");
  expect(a.name).toBe("a.rs");
  expect(a.dir).toBe("");
  expect(a.count).toBe(1);
  const m = a.children[0]!;
  if (m.kind !== "match") throw new Error("expected a match node");
  // Leading whitespace is trimmed off the shown text and the ranges move with it.
  expect(m.text).toBe("a()");
  expect(m.ranges).toEqual([[0, 1]]);
  expect(m.key).toBe("m:/r/a.rs:0:4");
  const bb = nodes[1]!;
  if (bb.kind !== "file") throw new Error("expected a file node");
  expect(bb.name).toBe("b.rs");
  expect(bb.dir).toBe("src");
});

test("a file's count is its matches, not its lines", () => {
  const files: FileMatches[] = [
    {
      path: "/r/a.rs",
      relPath: "a.rs",
      matches: [
        lm(1, "x", [
          [0, 1],
          [4, 5],
        ]),
        lm(2, "y", [[0, 1]]),
      ],
    },
  ];
  const nodes = buildFindTree(files);
  const a = nodes[0]!;
  if (a.kind !== "file") throw new Error("expected a file node");
  expect(a.count).toBe(3);
});
