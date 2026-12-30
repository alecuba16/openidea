/**
 * The Plots panel's header actions and viewer, tested without the backend:
 * the harness seeds a figure the way the `plotAdded` event does, so the four
 * reference buttons and their disabled rules and the image viewer draw without
 * a server. What the buttons then ask the backend (`fs_read_image`,
 * `fs_replace_file_bytes`, the clipboard) stays untested here: a real
 * `openidea-server` owns those, as the smoke tests prove.
 */
import { expect, open, test } from "nsh/test";
import { addPlot, clearPlots, plots, removePlot, selected } from "./plots";

const WIDTH = 1200;
const HEIGHT = 800;

async function app() {
  const a = await open("../../plotsHarness.tsx", { width: WIDTH, height: HEIGHT });
  await a.waitFor("id:plots-harness-ready");
  return a;
}

test("the header offers the reference's four actions and the selection rules disable them", async () => {
  const a = await app();
  // No figure: the three selection actions and Delete All are all disabled.
  let node = a.accessibility("label:Save as PNG");
  expect(node?.disabled).toBe(true);
  node = a.accessibility("label:Copy to Clipboard");
  expect(node?.disabled).toBe(true);
  node = a.accessibility("label:Delete Plot");
  expect(node?.disabled).toBe(true);
  node = a.accessibility("label:Delete All Plots");
  expect(node?.disabled).toBe(true);

  // One figure selects itself, so all four enable.
  await a.press("label:Add a plot");
  await a.waitFor("text:figure-1.png");
  for (const label of ["Save as PNG", "Copy to Clipboard", "Delete Plot", "Delete All Plots"]) {
    expect(a.accessibility(`label:${label}`)?.disabled).toBe(false);
  }
  expect(a.texts()).toContain("1 plot");
});

test("the selected figure draws the image viewer's own toolbar, the empty panel its hint", async () => {
  const a = await app();
  await a.press("label:Add a plot");
  // The viewer's toolbar (zoom, fit, ...) sits beside the thumbnail column.
  await a.waitFor("label:Zoom In");
  expect(a.shows("label:Zoom Out")).toBe(true);
  expect(a.shows("label:Fit Zoom to Window")).toBe(true);
  expect(a.shows("label:Reload from Disk")).toBe(true);

  // No figure: the hint, no viewer toolbar.
  await a.press("label:Delete All Plots");
  await a.waitFor("text:Figures that Python code shows with plt.show() appear here.");
  expect(a.shows("label:Zoom In")).toBe(false);
});

test("addPlot keeps one copy per path and selects the new figure", () => {
  clearPlots();
  expect(addPlot("/tmp/plots/figure-1.png")).toBe(true);
  expect(addPlot("/tmp/plots/figure-1.png")).toBe(false);
  expect(addPlot("/tmp/plots/figure-2.png")).toBe(true);
  expect(plots()).toEqual(["/tmp/plots/figure-1.png", "/tmp/plots/figure-2.png"]);
  expect(selected()).toBe("/tmp/plots/figure-2.png");
  clearPlots();
});

test("Delete Plot removes the figure and empties the panel", () => {
  clearPlots();
  addPlot("/tmp/plots/figure-1.png");
  removePlot("/tmp/plots/figure-1.png");
  expect(plots()).toEqual([]);
  expect(selected()).toBe(null);
});
