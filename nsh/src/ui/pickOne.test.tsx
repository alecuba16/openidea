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
import { pickOne } from "./pickOne";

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

test("an empty picker is still a real picker", async () => {
  let settled = false;
  const empty = pickOne({ title: "No branches", items: [], empty: "No branches yet" });
  void empty.then(() => (settled = true));
  pickOne({ title: "replace", items });
  await new Promise((r) => setTimeout(r, 50));
  expect(settled).toBeTruthy();
});
