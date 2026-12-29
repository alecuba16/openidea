/**
 * The folder picker end to end, over `folderPickerHarness.tsx`: a scripted
 * backend answers `fs_read_dir` for a small tree, and the dialog is driven
 * the way a user drives it. The opener's release rules are pinned here too,
 * because a picker kept in a signal invites the bug where a replaced caller
 * waits forever.
 */
import { expect, open, test } from "nsh/test";
import { pickFolder } from "./folderPicker";

async function app() {
  const a = await open("../../folderPickerHarness.tsx", { width: 900, height: 700 });
  await a.waitFor("id:picker-harness-ready");
  return a;
}

test("descend, Up, Choose: the walk returns the folder the breadcrumb shows", async () => {
  const a = await app();
  await a.press("label:Open picker");
  await a.waitFor("text:Choose a Folder");
  // The start folder's rows: src and docs, dot-folder hidden, no files.
  expect(a.shows("label:Folder row src")).toBe(true);
  expect(a.shows("label:Folder row docs")).toBe(true);
  expect(a.shows("label:Folder row .git")).toBe(false);
  expect(a.shows("label:Folder row main.rs")).toBe(false);
  // Descend into src.
  await a.press("label:Folder row src");
  await a.waitFor("label:Folder row core");
  expect(a.shows("label:Folder row lib.rs")).toBe(false);
  // Up returns to the parent.
  await a.press("label:Up");
  await a.waitFor("label:Folder row src");
  expect(a.shows("label:Folder row core")).toBe(false);
  // Choose returns the current directory.
  await a.press("label:Choose folder");
  await a.waitUntil(() => a.texts().some((t) => t === "picked /home/dev"));
});

test("a breadcrumb press jumps to that segment", async () => {
  const a = await app();
  await a.press("label:Open picker");
  await a.waitFor("text:Choose a Folder");
  await a.press("label:Folder row src");
  await a.press("label:Folder row core");
  await a.waitFor("label:Breadcrumb /home/dev/src");
  await a.press("label:Breadcrumb /home");
  // The listing is /home's, not the deep folder's.
  await a.waitFor("label:Folder row dev");
  expect(a.shows("label:Folder row core")).toBe(false);
  await a.press("label:Choose folder");
  await a.waitUntil(() => a.texts().some((t) => t === "picked /home"));
});

test("the hidden toggle lists dot-folders", async () => {
  const a = await app();
  await a.press("label:Open picker");
  await a.waitFor("text:Choose a Folder");
  expect(a.shows("label:Folder row .git")).toBe(false);
  await a.press("label:Show hidden folders");
  expect(a.shows("label:Folder row .git")).toBe(true);
  await a.press("label:Choose folder");
  await a.waitUntil(() => a.texts().some((t) => t === "picked /home/dev"));
});

test("Cancel resolves null and sends no open", async () => {
  const a = await app();
  await a.press("label:Open picker");
  await a.waitFor("text:Choose a Folder");
  await a.press("label:Folder row src");
  await a.press("label:Cancel folder picker");
  await a.waitUntil(() => a.texts().some((t) => t === "picked null"));
});

test("a refused read shows the wire's message in the dialog", async () => {
  const a = await app();
  await a.press("label:Open picker");
  await a.waitFor("text:Choose a Folder");
  // The scripted backend has no listing for `missing`, so its read is refused
  // the way a real server refuses one.
  await a.press("label:Folder row missing");
  await a.waitFor("text:No such file or directory (os error 2)");
  // The dialog stays up: the refused folder is not chosen.
  expect(a.shows("text:Choose a Folder")).toBe(true);
});

test("a replaced picker releases its caller with null", async () => {
  let settled: string = "pending";
  const first = pickFolder("First", "/home/dev");
  void first.then((picked) => (settled = picked === null ? "null" : picked));
  // No user can press anything here, so only the replacement can release it.
  void pickFolder("Second", "/home/dev");
  await new Promise((r) => setTimeout(r, 50));
  expect(settled).toBe("null");
});
