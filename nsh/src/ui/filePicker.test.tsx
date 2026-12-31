/**
 * The file picker end to end, over `filePickerHarness.tsx`: a scripted backend
 * answers `fs_read_dir` for a small tree, and the dialog is driven the way a
 * user drives it. The opener's release rules and the folder mode's
 * byte-identical labels are pinned alongside, because a picker kept in a
 * signal invites the bug where a replaced caller waits forever and the wave 26
 * live checks depend on the folder dialog's exact strings.
 */
import { expect, open, test } from "nsh/test";
import { pickFile } from "./folderPicker";

async function app() {
  const a = await open("../../filePickerHarness.tsx", { width: 900, height: 700 });
  await a.waitFor("id:picker-harness-ready");
  return a;
}

test("pickFile draws, navigates a directory row and resolves the file's absolute path", async () => {
  const a = await app();
  await a.press("label:Open file picker");
  await a.waitFor("text:Choose a File");
  // Dirs first, then files, dot-entries hidden; dir rows navigate, file rows select.
  expect(a.shows("label:File row src")).toBe(true);
  expect(a.shows("label:File row main.rs")).toBe(true);
  expect(a.shows("label:File row .git")).toBe(false);
  await a.press("label:File row src");
  await a.waitFor("label:File row lib.rs");
  expect(a.shows("label:File row core")).toBe(true);
  // Selecting a file row arms the confirm; the absolute path is what resolves.
  await a.press("label:File row lib.rs");
  await a.waitFor("label:Choose file");
  await a.press("label:Choose file");
  await a.waitUntil(() => a.texts().some((t) => t === "picked /home/dev/src/lib.rs"));
});

test("pickFile resolves null on cancel with nothing selected", async () => {
  const a = await app();
  await a.press("label:Open file picker");
  await a.waitFor("text:Choose a File");
  await a.press("label:File row main.rs");
  await a.press("label:Cancel file picker");
  await a.waitUntil(() => a.texts().some((t) => t === "picked null"));
});

test("pickFile with extensions lists only the matching files, dirs kept", async () => {
  const a = await app();
  // The harness's patch variant passes extensions: ["patch"].
  await a.press("label:Open patch picker");
  await a.waitFor("text:Choose Files");
  expect(a.shows("label:File row src")).toBe(true);
  expect(a.shows("label:File row fix.patch")).toBe(true);
  expect(a.shows("label:File row main.rs")).toBe(false);
  expect(a.shows("label:File row notes.txt")).toBe(false);
});

test("pickFiles keeps a set of picked rows and Open returns them in order", async () => {
  const a = await app();
  await a.press("label:Open multi file picker");
  await a.waitFor("text:Choose Files");
  await a.press("label:File row notes.txt");
  await a.press("label:File row main.rs");
  await a.waitFor("label:Open chosen files");
  // A second press unselects, as a multi panel toggles its rows.
  await a.press("label:File row notes.txt");
  await a.press("label:Open chosen files");
  await a.waitUntil(() => a.texts().some((t) => t === "picked [/home/dev/main.rs]"));
});

test("pickFiles resolves [] on cancel", async () => {
  const a = await app();
  await a.press("label:Open multi file picker");
  await a.waitFor("text:Choose Files");
  await a.press("label:File row main.rs");
  await a.press("label:Cancel file picker");
  await a.waitUntil(() => a.texts().some((t) => t === "picked []"));
});

test("a replaced file picker releases its caller with null", async () => {
  let settled: string = "pending";
  const first = pickFile("First", "/home/dev");
  void first.then((picked) => (settled = picked === null ? "null" : picked));
  // No user can press anything here, so only the replacement can release it.
  void pickFile("Second", "/home/dev");
  await new Promise((r) => setTimeout(r, 50));
  expect(settled).toBe("null");
});
