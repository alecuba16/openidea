/**
 * The editor's zoom steps: the reference's key repeated must land on the same
 * sizes in both directions, and neither end may run past the table.
 */
import { expect, test } from "nsh/test";
import { editorFontSize, resetZoom, zoomIn, zoomOut } from "./zoom";

test("zooming in then out returns to where it started", () => {
  resetZoom();
  const start = editorFontSize();
  zoomIn();
  zoomIn();
  const grown = editorFontSize();
  expect(grown > start).toBe(true);
  zoomOut();
  zoomOut();
  expect(editorFontSize()).toBe(start);
});

test("zooming out stops at the smallest step, not below it", () => {
  resetZoom();
  for (let i = 0; i < 40; i += 1) zoomOut();
  const smallest = editorFontSize();
  expect(smallest > 0).toBe(true);
  zoomOut();
  expect(editorFontSize()).toBe(smallest);
  resetZoom();
});

test("zooming in stops at the largest step, not above it", () => {
  resetZoom();
  for (let i = 0; i < 40; i += 1) zoomIn();
  const largest = editorFontSize();
  zoomIn();
  expect(editorFontSize()).toBe(largest);
  resetZoom();
  expect(editorFontSize()).toBe(13);
});
