/** The Git window's pure helpers: the commit menu, the details shaping, the picker rows. */
import { expect, test } from "nsh/test";
import {
  branchPickItems,
  commitDetails,
  commitMenuItems,
  containingBranches,
  type CommitFile,
  type LogCommit,
  type LogDetails,
} from "./gitModel";

const commit: LogCommit = {
  id: "0123456789abcdef",
  shortId: "0123456",
  author: "Ada",
  summary: "Add inventory",
  message: "Add inventory\n\nCo-authored-by: Linus <linus@example>",
  refs: ["HEAD", "main", "origin/main", "tag: v1"],
};

test("containingBranches keeps plain local names only", () => {
  expect(containingBranches(commit.refs)).toEqual(["main"]);
  expect(containingBranches(undefined)).toEqual([]);
  expect(containingBranches(["HEAD"])).toEqual([]);
});

test("commitMenuItems follows the reference's names and order", () => {
  const items = commitMenuItems("0123456", ["main"]);
  const labels = items.flatMap((item) =>
    item.kind === "separator"
      ? []
      : item.submenu
        ? [item.label, ...item.submenu.flatMap((s) => (s.kind === "separator" ? [] : [s.label]))]
        : [item.label],
  );
  expect(labels).toEqual([
    "Copy Revision Number",
    "Copy Commit Message",
    "Create Patch",
    "Cherry-Pick",
    "Checkout",
    "main",
    "Revision '0123456'",
    "Reset Current Branch to Here…",
    "Revert Commit",
    "Undo Commit…",
    "Edit Commit Message…",
    "New Branch…",
    "New Tag…",
  ]);
  expect(items.filter((item) => item.kind === "separator")).toHaveLength(3);
});

test("commitMenuItems offers a single Checkout Revision row without containing branches", () => {
  const items = commitMenuItems("0123456", []);
  const flat = items.flatMap((item) => (item.kind === "separator" ? [] : item.submenu ? item.submenu : [item]));
  const checkout = flat.find((item) => "label" in item && item.label.startsWith("Checkout"));
  expect(checkout).toEqual({ label: "Checkout Revision '0123456'", value: "checkout-revision" });
});

test("the Checkout submenu keeps each branch, distinct from the detached revision row", () => {
  const items = commitMenuItems("0123456", ["main", "feature"]);
  const flat = items.flatMap((item) => (item.kind === "separator" ? [] : item.submenu ? item.submenu : [item]));
  const branchRows = flat.filter((item) => "value" in item && typeof item.value === "object");
  expect(branchRows).toEqual([
    { label: "main", value: { kind: "checkout-branch", name: "main" } },
    { label: "feature", value: { kind: "checkout-branch", name: "feature" } },
  ]);
  const revisionRow = flat.find((item) => "value" in item && item.value === "checkout-revision") as
    | { label: string }
    | undefined;
  expect(revisionRow?.label).toBe("Revision '0123456'");
});

test("commitDetails prefers the log details message, else the log row's, else the summary", () => {
  const files: CommitFile[] = [{ path: "src/main.rs", kind: "modified", oldPath: null }];
  const details: LogDetails = { message: "full message", containingBranches: ["main"] };
  expect(commitDetails(commit, details, files).message).toBe("full message");
  expect(commitDetails(commit, details, files).files).toBe(files);
  expect(commitDetails(commit, null, files).message).toBe(commit.message);
  const bare: LogCommit = { ...commit, message: undefined, summary: "summary only" };
  expect(commitDetails(bare, null, []).message).toBe("summary only");
  expect(commitDetails(bare, null, []).branches).toEqual([]);
});

test("branchPickItems sorts local first and marks the current branch", () => {
  const rows = branchPickItems([
    { name: "origin/main", remote: true, current: false },
    { name: "feature", remote: false, current: false },
    { name: "main", remote: false, current: true },
  ]);
  expect(rows.map((row) => row.key)).toEqual(["feature", "main", "origin/main"]);
  expect(rows.find((row) => row.key === "main")?.detail).toBe("current");
  expect(rows.find((row) => row.key === "origin/main")?.detail).toBe("remote");
  expect(rows.find((row) => row.key === "feature")?.detail).toBeUndefined();
});
