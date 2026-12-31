/**
 * The Compare window's deployed tab: the reference's `Local` and server sides
 * with their labels, drawn from the texts the preview already read. The pane is
 * mounted over a harness because `open()` runs a bundle of its own; the diff
 * rows come from `vcs_diff_hunks`, which the harness stubs as an empty hunk so
 * the pane draws its labels and counts without a backend.
 */
import { expect, open, test } from "nsh/test";

const WIDTH = 1200;
const HEIGHT = 800;

async function app() {
  const a = await open("../../deployedTabHarness.tsx", { width: WIDTH, height: HEIGHT });
  await a.waitFor("id:deployed-harness-ready");
  return a;
}

test("the deployed tab draws both sides' labels and its title", async () => {
  const a = await app();
  await a.press("label:Open deployed comparison");
  await a.waitFor("text:Local: src/lib.rs");
  expect(a.shows("text:Local: src/lib.rs")).toBe(true);
  expect(a.shows("text:Deploy: /srv/app/src/lib.rs")).toBe(true);
  expect(a.texts()).toContain("src/lib.rs");
});

test("Swap Sides turns the rows around", async () => {
  const a = await app();
  await a.press("label:Open deployed comparison");
  await a.waitFor("text:Local: src/lib.rs");
  // The remote-only line starts as an addition on the right.
  expect(a.texts("id:deployed-harness-rows")[0]).toContain("x:|2:let c = 4;:added");
  await a.press("label:Swap Sides");
  await a.wait(200);
  // The same line is now a deletion on the left, the modified pair's texts
  // traded places, and the drawn row shows the left side carrying it alone.
  const rows = a.texts("id:deployed-harness-rows")[0];
  expect(rows).toContain("2:let c = 4;|x::deleted");
  expect(rows).toContain("1:let b = 3;|1:let b = 2;:modified");
  expect(rows).not.toContain("1:let b = 2;|1:let b = 3;:modified");
});
