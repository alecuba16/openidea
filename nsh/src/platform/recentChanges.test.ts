import { expect, test } from "nsh/test";
import { recentChangeLabel, recentChanges, type RecentChange } from "./recentChanges";

function entry(partial: Partial<RecentChange>): RecentChange {
  return {
    id: "id",
    path: "/p/src/a.ts",
    timestampMs: 0,
    label: "",
    kind: "snapshot",
    ...partial,
  };
}

test("sorts newest first, with a null timestamp counted as oldest", () => {
  const rows = recentChanges([
    entry({ id: "null", timestampMs: null, path: "/p/n.ts" }),
    entry({ id: "old", timestampMs: 10, path: "/p/o.ts" }),
    entry({ id: "new", timestampMs: 20, path: "/p/src/a.ts" }),
  ]);
  expect(rows.map((e) => e.id).join(",")).toBe("new,old,null");
});

test("collapses consecutive same-label revisions of one file, and a label entry breaks the run", () => {
  const rows = recentChanges([
    entry({ id: "older", timestampMs: 10, label: "Saved" }),
    entry({ id: "newest", timestampMs: 20, label: "Saved" }),
    entry({ id: "mark", timestampMs: 15, kind: "label", path: "/p", label: "Checkpoint" }),
    entry({ id: "after", timestampMs: 12, label: "Saved" }),
  ]);
  expect(rows.map((e) => e.id).join(",")).toBe("newest,mark,after");
});

test("caps the list at 40 rows by default", () => {
  const many = Array.from({ length: 60 }, (_, i) => entry({ id: `e${i}`, path: `/p/f${i}.ts`, timestampMs: i }));
  expect(recentChanges(many)).toHaveLength(40);
  expect(recentChanges(many, 3)).toHaveLength(3);
});

test("labels a label entry by its label, a revision by its relative path and its label when it has one", () => {
  expect(recentChangeLabel(entry({ kind: "label", path: "/p", label: "Checkpoint" }), "/p")).toBe("Checkpoint");
  expect(recentChangeLabel(entry({ timestampMs: 1 }), "/p")).toBe("src/a.ts");
  expect(recentChangeLabel(entry({ timestampMs: 1, label: "Saved" }), "/p")).toBe("src/a.ts (Saved)");
  expect(recentChangeLabel(entry({ timestampMs: 1, path: "/elsewhere/a.ts" }), "/p")).toBe("/elsewhere/a.ts");
});
