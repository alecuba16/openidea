/**
 * The Build window's finish balloon and Show Warnings filter, driven over the
 * harness's scripted backend: a build that ends with one warning raises the
 * reference's balloon with Show Build beside it, and the tree keeps the
 * warning only while Show Warnings is on.
 */
import { expect, open, test } from "nsh/test";

async function app() {
  const a = await open("../../buildNotifyHarness.tsx", { width: 1200, height: 800 });
  await a.waitFor("text:Build");
  return a;
}

test("a finished build with warnings raises the balloon with Show Build", async () => {
  const a = await app();
  await a.press("label:Run build");
  await a.waitUntil(() => a.texts("id:build-harness-notifications")[0] !== "");
  const note = a.texts("id:build-harness-notifications")[0];
  expect(note).toContain("warn:");
  expect(note).toContain("Build completed successfully with 1 warning");
  expect(note).toContain("Show Build");
});

test("Show Warnings keeps the warning in the tree until it is turned off", async () => {
  const a = await app();
  await a.press("label:Run build");
  await a.waitUntil(() => a.texts("id:build-harness-notifications")[0] !== "");
  await a.waitUntil(() => a.texts().some((t) => t.includes("unused variable")));
  await a.press("label:Show Warnings");
  await a.waitUntil(() => !a.texts().some((t) => t.includes("unused variable")));
  // The summary line stays: only the warning rows are filtered.
  expect(a.texts().some((t) => t.includes("Build completed successfully with 1 warning"))).toBe(true);
});

test("Build Module runs the build over the open document's file", async () => {
  const a = await app();
  // The action resolves the module from the focused document, as the
  // reference's Build › Build Module does (`moduleTarget`'s active path),
  // and `build_run` takes that file as its module target argument.
  await a.press("label:Run build module");
  await a.waitUntil(() => a.texts("id:build-harness-file")[0] !== "");
  expect(a.texts("id:build-harness-file")).toEqual(["/tmp/rust-app/src/main.rs"]);
});
