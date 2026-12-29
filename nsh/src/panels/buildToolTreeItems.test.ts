/** The build panels' shared tree shape, as the shell `Tree`'s `items`. */
import { expect, test } from "nsh/test";
import { buildTreeItems } from "./buildToolTreeItems";

type Node = { key: string; label: string; kids?: Node[] };

const childrenOf = (n: Node) => n.kids ?? null;

test("buildTreeItems nests each node's children under it, whole levels deep", () => {
  const items = buildTreeItems(
    [
      {
        key: "profiles",
        label: "Profiles",
        kids: [
          { key: "p1", label: "dev" },
          { key: "p2", label: "prod" },
        ],
      },
      {
        key: "project",
        label: "app",
        kids: [{ key: "lifecycle", label: "Lifecycle", kids: [{ key: "phase", label: "compile" }] }],
      },
    ],
    childrenOf,
    (n) => n.key,
    (n) => n.label,
  );
  expect(items).toEqual([
    {
      id: "profiles",
      label: "Profiles",
      children: [
        { id: "p1", label: "dev" },
        { id: "p2", label: "prod" },
      ],
    },
    {
      id: "project",
      label: "app",
      children: [{ id: "lifecycle", label: "Lifecycle", children: [{ id: "phase", label: "compile" }] }],
    },
  ]);
});

test("buildTreeItems keeps a node with no children a plain leaf", () => {
  const items = buildTreeItems(
    [{ key: "phase", label: "test" }],
    childrenOf,
    (n) => n.key,
    (n) => n.label,
  );
  expect(items).toEqual([{ id: "phase", label: "test" }]);
  expect("children" in items[0]!).toBe(false);
});

// A lazy folder (the project tree's, whose level loads on expansion) stays
// expandable, so the Tree offers its arrow before the level has loaded.
test("buildTreeItems marks a childless node expandable when its walker says so", () => {
  const items = buildTreeItems(
    [
      { key: "src", label: "src" },
      { key: "main.rs", label: "main.rs" },
    ],
    childrenOf,
    (n) => n.key,
    (n) => n.label,
    (n) => n.key === "src",
  );
  expect(items).toEqual([
    { id: "src", label: "src", expandable: true },
    { id: "main.rs", label: "main.rs" },
  ]);
});
