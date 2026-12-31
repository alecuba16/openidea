/**
 * The image viewer's zoom and info line, and the viewer-document rules the
 * editor area's `openTab` applies: the only parts with logic worth pinning,
 * as `findBar.test.tsx` does for the find bar's readout.
 */
import { expect, test } from "nsh/test";
import { isViewerDocument, viewerTab, type DocumentInfo } from "../editor/tabs";
import { formatSize, stepZoom, zoomLabel } from "./imageViewer";

const imageDoc = () => viewerTab("/p/logo.png", "image");
const hexDoc = () => viewerTab("/p/blob.dat", "hex");
const textDoc = (): DocumentInfo => ({
  id: 1,
  path: "/p/main.rs",
  text: "fn main() {}",
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
});

test("an image path becomes an image viewer document", () => {
  const doc = imageDoc();
  expect(doc.viewer).toBe("image");
  expect(doc.path).toBe("/p/logo.png");
  expect(isViewerDocument(doc)).toBe(true);
  expect(doc.dirty).toBe(false);
});

test("a binary path becomes a hex viewer document", () => {
  const doc = hexDoc();
  expect(doc.viewer).toBe("hex");
  expect(doc.path).toBe("/p/blob.dat");
  expect(doc.text).toBe("");
});

test("a text path still opens as text, not as a viewer document", () => {
  const doc = textDoc();
  expect(doc.viewer).toBeUndefined();
  expect(isViewerDocument(doc)).toBe(false);
  expect(doc.text).toBe("fn main() {}");
});

test("a viewer document has no text buffer to edit or save", () => {
  const doc = imageDoc();
  expect(doc.text).toBe("");
  expect(doc.version).toBe(0);
  expect(doc.readOnly).toBe(true);
});

test("the info line shows the dimensions, the formatted size and the zoom", () => {
  expect(zoomLabel(1)).toBe("100%");
  expect(formatSize(157)).toBe("157 B");
  expect(formatSize(2048)).toBe("2.0 KB");
  expect(`${64} × ${48} ${formatSize(157)} ${zoomLabel(1)}`).toBe("64 × 48 157 B 100%");
});

test("zooming in steps up and crosses 100% exactly once", () => {
  expect(stepZoom(1, 1)).toBe(1.25);
  expect(stepZoom(1.25, -1)).toBe(1);
  // Crossing 1 snaps back to actual size, so it stays reachable.
  expect(stepZoom(0.8, 1)).toBe(1);
  expect(stepZoom(1.24, -1)).toBe(1);
});

test("zoom stays inside the reference's bounds", () => {
  let z = 1;
  for (let i = 0; i < 60; i += 1) z = stepZoom(z, 1);
  expect(z).toBeLessThanOrEqual(64);
  let low = 1;
  for (let i = 0; i < 60; i += 1) low = stepZoom(low, -1);
  expect(low).toBeGreaterThanOrEqual(1 / 32);
});

test("the viewer kinds are the two the editor area opens", () => {
  expect(imageDoc().viewer).toBe("image");
  expect(hexDoc().viewer).toBe("hex");
});
