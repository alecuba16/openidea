/**
 * `docFontZoom`'s wheel gate: the reference reads `editor.general.wheelZoom`
 * (`src/platform/editorSettings.ts:196`), never a flat `editor.wheelZoom`, so
 * the dialog's Ctrl/Command+wheel zoom must follow that path and not a
 * top-level key. The defect this pins: the gate once read `editor.wheelZoom`,
 * which the settings tree never carries, so a user who turned the option on
 * still got no zoom.
 */
import { expect, test } from "nsh/test";
import { wheelZoomFrom } from "./docFontZoom";

test("reads the reference's editor.general.wheelZoom path", () => {
  expect(wheelZoomFrom({ editor: { general: { wheelZoom: true } } })).toBe(true);
  expect(wheelZoomFrom({ editor: { general: { wheelZoom: false } } })).toBe(false);
});

test("a flat editor.wheelZoom key does not turn it on", () => {
  expect(wheelZoomFrom({ editor: { wheelZoom: true } })).toBe(false);
});

test("a missing or malformed tree keeps the default off", () => {
  expect(wheelZoomFrom(null)).toBe(false);
  expect(wheelZoomFrom({})).toBe(false);
  expect(wheelZoomFrom({ editor: null })).toBe(false);
  expect(wheelZoomFrom({ editor: { general: { wheelZoom: "true" } } })).toBe(false);
});
