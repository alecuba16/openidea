/** The Git window's pure helpers: the commit menu, the details shaping, the picker rows. */
import { expect, test } from "nsh/test";
import {
  branchMenuItems,
  branchPickItems,
  commitDetails,
  commitMenuItems,
  containingBranches,
  DATE_OPTIONS,
  recentFiltersLabel,
  signatureText,
  type Branch,
  type CommitFile,
  type LogCommit,
  type LogCommitMeta,
  type LogDetails,
} from "./gitModel";

const meta: LogCommitMeta = { parents: ["fedcba0"], email: "ada@example", timeMs: 1_700_000_000_000 };
const commit: LogCommit & LogCommitMeta = {
  id: "0123456789abcdef",
  shortId: "0123456",
  author: "Ada",
  summary: "Add inventory",
  message: "Add inventory\n\nCo-authored-by: Linus <linus@example>",
  refs: ["HEAD", "main", "origin/main", "tag: v1"],
  ...meta,
};

const branch = (name: string, remote = false, current = false, upstream: string | null = null): Branch => ({
  name,
  remote,
  current,
  upstream,
});

const logDetails = (over: Partial<LogDetails> = {}): LogDetails => ({
  message: "full message",
  containingBranches: ["main"],
  signature: "G",
  signer: "",
  key: "",
  fingerprint: "",
  ...over,
});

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
    "Maximize Commit Message",
    "Copy Commit Message",
    "Create Patch…",
    "Cherry-Pick",
    "Checkout",
    "main",
    "Revision '0123456'",
    "Show Repository at Revision",
    "Compare with Local",
    "Reset Current Branch to Here…",
    "Revert Commit",
    "Undo Commit…",
    "Edit Commit Message…",
    "New Branch…",
    "New Tag…",
    "Go to Child Commit",
    "Go to Parent Commit",
    "View in Browser",
  ]);
  expect(items.filter((item) => item.kind === "separator")).toHaveLength(5);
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
  expect(commitDetails(commit, logDetails(), files).message).toBe("full message");
  expect(commitDetails(commit, logDetails(), files).files).toBe(files);
  expect(commitDetails(commit, null, files).message).toBe(commit.message);
  const bare: LogCommit & LogCommitMeta = { ...commit, message: undefined, summary: "summary only" };
  expect(commitDetails(bare, null, []).message).toBe("summary only");
  expect(commitDetails(bare, null, []).branches).toEqual([]);
});

test("commitDetails words the signature line and drops it without details", () => {
  const files: CommitFile[] = [];
  expect(commitDetails(commit, logDetails({ signature: "G", signer: "Ada" }), files).signature).toBe("Verified · Ada");
  expect(commitDetails(commit, logDetails({ signature: "N" }), files).signature).toBe("Unsigned");
  expect(commitDetails(commit, logDetails({ signature: "?" }), files).signature).toBe("Could not verify");
  expect(commitDetails(commit, null, files).signature).toBeNull();
});

test("signatureText words each of Git's verification codes as the reference does", () => {
  expect(signatureText(logDetails({ signature: "U", signer: "Ada" }))).toBe("Good signature with unknown trust · Ada");
  expect(signatureText(logDetails({ signature: "B" }))).toBe("Bad signature");
  expect(signatureText(logDetails({ signature: "E" }))).toBe("Could not verify");
  expect(signatureText(logDetails({ signature: "X" }))).toBe("Expired signature");
  expect(signatureText(logDetails({ signature: "Y" }))).toBe("Expired signing key");
  expect(signatureText(logDetails({ signature: "R" }))).toBe("Revoked signing key");
});

test("branchPickItems sorts local first and marks the current branch", () => {
  const rows = branchPickItems([branch("origin/main", true), branch("feature"), branch("main", false, true)]);
  expect(rows.map((row) => row.key)).toEqual(["feature", "main", "origin/main"]);
  expect(rows.find((row) => row.key === "main")?.detail).toBe("current");
  expect(rows.find((row) => row.key === "origin/main")?.detail).toBe("remote");
  expect(rows.find((row) => row.key === "feature")?.detail).toBeUndefined();
});

test("branchMenuItems for another branch follows the reference's order", () => {
  const labels = branchMenuItems(branch("feature", false, false, "origin/feature"), "main").flatMap((item) =>
    item.kind === "separator" ? [] : [item.label],
  );
  expect(labels).toEqual([
    "Checkout",
    "New Branch from 'feature'…",
    "New Worktree from 'feature'…",
    "Compare with 'main'",
    "Show Diff with Working Tree",
    "Show History",
    "Update",
    "Push…",
    "Rename…",
    "Copy Branch Name",
    "Add to Favorites",
    "Delete",
  ]);
});

test("branchMenuItems compares against the named current branch and waits without one", () => {
  const items = branchMenuItems(branch("feature"), "release/2x");
  const compare = items.find((item) => "value" in item && item.value === "compare") as {
    label?: string;
    disabled?: boolean;
  };
  expect(compare.label).toBe("Compare with 'release/2x'");
  const none = branchMenuItems(branch("feature"), null).find((item) => "value" in item && item.value === "compare") as {
    disabled?: boolean;
  };
  expect(none.disabled).toBe(true);
});

test("branchMenuItems for the current branch drops Checkout and Delete, and removes a favorite", () => {
  const labels = branchMenuItems(branch("main", false, true), "main").flatMap((item) =>
    item.kind === "separator" ? [] : [item.label],
  );
  expect(labels).toEqual([
    "New Branch from 'main'…",
    "New Worktree from 'main'…",
    "Show Diff with Working Tree",
    "Update",
    "Push…",
    "Rename…",
    "Copy Branch Name",
    "Remove from Favorites",
    "Show History",
  ]);
  const items = branchMenuItems(branch("main", false, true), "main");
  const update = items.find((item) => "value" in item && item.value === "update") as { disabled?: boolean };
  expect(update.disabled).toBe(true);
});

test("branchMenuItems disables Update without an upstream", () => {
  const items = branchMenuItems(branch("feature"), "main");
  const update = items.find((item) => "value" in item && item.value === "update") as { disabled?: boolean };
  expect(update.disabled).toBe(true);
});

test("DATE_OPTIONS carries the reference's presets", () => {
  expect(DATE_OPTIONS).toEqual([
    { label: "Last 24 Hours", days: 1 },
    { label: "Last 7 Days", days: 7 },
    { label: "Last 30 Days", days: 30 },
    { label: "Last Year", days: 365 },
  ]);
});

test("recentFiltersLabel joins the set filters and words an empty set", () => {
  expect(recentFiltersLabel({ text: "fix", author: "Ada", branch: "main", date: "Last 7 Days", paths: ["src"] })).toBe(
    "main · Ada · fix · Last 7 Days · src",
  );
  expect(recentFiltersLabel({ text: "", author: null, branch: null, date: null, paths: [] })).toBe("All commits");
});
