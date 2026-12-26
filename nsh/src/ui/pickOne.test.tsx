/**
 * The list picker: the dialog the refused menu ids need.
 *
 * What is worth pinning is the release rule, because a picker kept in a signal
 * invites the bug where the caller whose dialog was replaced waits forever.
 * The last picker of a test stays open by design: nothing in a headless run can
 * press a button, so awaiting it would hang and that is correct behaviour, not
 * a failure.
 */
import { expect, test } from "nsh/test";
import { matchingRows, pickOne } from "./pickOne";

const items = [
  { key: "main", label: "main", value: "main" },
  { key: "dev", label: "dev", detail: "3 commits ahead", value: "dev" },
];

test("a replaced picker releases its caller with null", async () => {
  let settled: string = "pending";
  const first = pickOne({ title: "Merge which branch?", items });
  void first.then((picked) => (settled = picked === null ? "null" : "value"));
  // No user can press anything here, so only the replacement can release it.
  pickOne({ title: "Rebase onto which branch?", items });
  await new Promise((r) => setTimeout(r, 50));
  expect(settled).toBe("null");
});

test("the query narrows the rows in any word order", () => {
  const rows = [
    { key: "a", label: "src/lib.rs", value: "a" },
    { key: "b", label: "src/main.rs", value: "b" },
    { key: "c", label: "Cargo.toml", value: "c" },
  ];
  expect(matchingRows(rows, "").length).toBe(3);
  expect(matchingRows(rows, "main").map((r) => r.key)).toEqual(["b"]);
  expect(matchingRows(rows, "rs src").map((r) => r.key)).toEqual(["a", "b"]);
  expect(matchingRows(rows, "MAIN").map((r) => r.key)).toEqual(["b"]);
  expect(matchingRows(rows, "nothing").length).toBe(0);
});

test("a row's detail is searchable too", () => {
  const rows = [
    { key: "main", label: "main", value: "main" },
    { key: "dev", label: "dev", detail: "3 commits ahead", value: "dev" },
  ];
  expect(matchingRows(rows, "ahead").map((r) => r.key)).toEqual(["dev"]);
});

test("an empty picker is still a real picker", async () => {
  let settled = false;
  const empty = pickOne({ title: "No branches", items: [], empty: "No branches yet" });
  void empty.then(() => (settled = true));
  pickOne({ title: "replace", items });
  await new Promise((r) => setTimeout(r, 50));
  expect(settled).toBeTruthy();
});
